use crate::auth::{extract_token_id, issue_session, load_roles_and_perms_cached, AuthUser};
use crate::db::PgCached;
use crate::error::AppError;
use crate::handlers::sso::{resolve_sso_config_cached, verify_and_login_via_labflow};
use crate::state::AppState;
use axum::{
    extract::State,
    http::{header::AUTHORIZATION, HeaderMap},
    Json,
};
use base64::{engine::general_purpose::STANDARD as B64_STD, Engine};
use image::{ImageFormat, Rgb, RgbImage};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Cursor;
use std::time::Duration;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginBody {
    pub username: Option<String>,
    pub password: Option<String>,
    pub code: Option<String>,
    pub uuid: Option<String>,
    #[serde(default)]
    pub remember_session: bool,
}

async fn is_captcha_enabled(state: &AppState) -> bool {
    if let Some(enabled) = state.read_cache.get_captcha_enabled() {
        return enabled;
    }
    let enabled = match state.db.get().await {
        Ok(conn) => conn
            .query_opt_c(
                "SELECT config_value FROM sys_config WHERE config_key = 'sys.account.captchaEnabled' LIMIT 1",
                &[],
            )
            .await
            .ok()
            .flatten()
            .map(|r| {
                let v: String = r.get(0);
                v.trim().eq_ignore_ascii_case("true")
            })
            .unwrap_or(true),
        Err(_) => true,
    };
    state.read_cache.put_captcha_enabled(enabled);
    enabled
}

async fn record_login_log<C: PgCached + Sync>(conn: &C, username: &str, status: &str, msg: &str) {
    let _ = conn
        .execute_c(
            "INSERT INTO sys_logininfor(user_name, ipaddr, login_location, browser, os, status, msg, login_time) \
             VALUES ($1, '127.0.0.1', '内网IP', 'Web', 'LabOS', $2, $3, now())",
            &[&username, &status, &msg],
        )
        .await;
}

fn spawn_login_log(state: &AppState, username: String, status: &'static str, msg: &'static str) {
    let db = state.db.clone();
    tokio::spawn(async move {
        if let Ok(conn) = db.get().await {
            record_login_log(&conn, &username, status, msg).await;
        }
    });
}

// 5x7 bitmap digits '0'-'9' for lightweight PNG captcha without external font files
const DIGITS: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111], // 2
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
    [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110], // 9
];

fn render_captcha_png(code: &str) -> Result<String, AppError> {
    let w = 120u32;
    let h = 42u32;
    let mut img = RgbImage::from_pixel(w, h, Rgb([246, 248, 252]));
    let mut rng = rand::thread_rng();

    for _ in 0..80 {
        let x = rng.gen_range(0..w);
        let y = rng.gen_range(0..h);
        img.put_pixel(x, y, Rgb([200, 210, 225]));
    }

    let scale = 3u32;
    for (idx, ch) in code.chars().enumerate() {
        let d = ch.to_digit(10).unwrap_or(0) as usize;
        let ox = 14 + (idx as u32) * 24;
        let oy = 10 + rng.gen_range(0..=3);
        let color = Rgb([
            rng.gen_range(25..95),
            rng.gen_range(55..135),
            rng.gen_range(120..205),
        ]);
        for row in 0..7u32 {
            let bits = DIGITS[d][row as usize];
            for col in 0..5u32 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = ox + col * scale + dx;
                            let py = oy + row * scale + dy;
                            if px < w && py < h {
                                img.put_pixel(px, py, color);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(AppError::internal)?;
    Ok(B64_STD.encode(buf))
}

pub async fn captcha_image(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let enabled = is_captcha_enabled(&state).await;
    if !enabled {
        return Ok(Json(json!({
            "code": 200,
            "msg": "操作成功",
            "captchaEnabled": false
        })));
    }

    let code: String = {
        let mut rng = rand::thread_rng();
        (0..4).map(|_| rng.gen_range(0..10).to_string()).collect()
    };
    let uuid = Uuid::new_v4().simple().to_string();
    let code_for_img = code.clone();
    let img_b64 = tokio::task::spawn_blocking(move || render_captcha_png(&code_for_img))
        .await
        .map_err(AppError::internal)??;
    state.cache.set_captcha(uuid.clone(), code, Duration::from_secs(120));

    Ok(Json(json!({
        "code": 200,
        "msg": "操作成功",
        "captchaEnabled": true,
        "uuid": uuid,
        "img": img_b64
    })))
}

pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginBody>,
) -> Result<Json<Value>, AppError> {
    let username = body.username.unwrap_or_default().trim().to_string();
    let password = body.password.unwrap_or_default();

    let captcha_enabled = is_captcha_enabled(&state).await;
    let captcha_required = captcha_enabled && state.cache.check_pwd_locked(&username, 1);

    if captcha_required {
        let uuid = body.uuid.unwrap_or_default();
        let code = body.code.unwrap_or_default();
        let expected = state.cache.take_captcha(uuid.trim());
        if expected.as_deref() != Some(code.trim()) || code.trim().is_empty() {
            spawn_login_log(&state, username, "1", "验证码错误或已过期");
            return Err(AppError {
                code: 400,
                msg: "登录失败，请检查账号、密码并填写图片中的数字。".into(),
                extra: Some(json!({ "captchaRequired": true })),
            });
        }
    }

    if username.is_empty() || password.is_empty() {
        return Err(AppError {
            code: 400,
            msg: format!(
                "登录失败，请检查账号、密码{}",
                if captcha_required { "并填写图片中的数字。" } else { "。" }
            ),
            extra: Some(json!({ "captchaRequired": captcha_required })),
        });
    }

    if state.cache.check_pwd_locked(&username, 5) {
        return Err(AppError {
            code: 400,
            msg: "密码错误次数过多，请 10 分钟后再试".into(),
            extra: Some(json!({ "captchaRequired": captcha_required })),
        });
    }

    // 1. Lookup local sys_user and immediately release DB connection before bcrypt::verify
    let local_user: Option<(i64, String, String, String)> = {
        let conn = state.db.get().await?;
        conn.query_opt_c(
            "SELECT user_id, user_name, password, status \
             FROM sys_user WHERE lower(user_name) = lower($1) AND del_flag = '0' LIMIT 1",
            &[&username],
        )
        .await?
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
    };

    if let Some((user_id, db_username, hash, status)) = local_user {
        let pw_check = password.clone();
        let verified = tokio::task::spawn_blocking(move || {
            bcrypt::verify(&pw_check, &hash).unwrap_or(false)
        })
        .await
        .map_err(AppError::internal)?;

        if verified {
            if status != "0" {
                spawn_login_log(&state, db_username, "1", "账号已被停用");
                return Err(AppError::forbidden("账号已被停用，请联系管理员"));
            }
            state.cache.clear_pwd_error(&username);
            let conn = state.db.get().await?;
            let token = issue_session(&state, &conn, user_id, body.remember_session).await?;
            let _ = conn
                .execute_c(
                    "UPDATE sys_user SET login_ip = '127.0.0.1', login_date = now() WHERE user_id = $1",
                    &[&user_id],
                )
                .await;
            record_login_log(&conn, &db_username, "0", "登录成功").await;
            return Ok(Json(json!({
                "code": 200,
                "msg": "操作成功",
                "token": token
            })));
        }
    }

    // 2. Fallback to LabFlow shared credentials when enabled (cached SSO config)
    let sso_cfg = resolve_sso_config_cached(&state).await;
    if sso_cfg.enabled && sso_cfg.secret.len() >= 16 {
        if let Some(token) =
            verify_and_login_via_labflow(&state, &sso_cfg, &username, &password, body.remember_session)
                .await?
        {
            return Ok(Json(json!({
                "code": 200,
                "msg": "操作成功",
                "token": token
            })));
        }
    }

    let errs = state
        .cache
        .record_pwd_error(&username, Duration::from_secs(10 * 60));
    let next_captcha_required = captcha_enabled && errs >= 1;
    spawn_login_log(&state, username, "1", "用户不存在/密码错误");
    Err(AppError {
        code: 400,
        msg: format!(
            "登录失败，请检查账号、密码{}",
            if next_captcha_required { "并填写图片中的数字。" } else { "。" }
        ),
        extra: Some(json!({ "captchaRequired": next_captcha_required })),
    })
}

pub async fn get_info(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    let rp = load_roles_and_perms_cached(&state, auth.user_id()).await?;
    let (ref roles, ref permissions) = *rp;

    if *roles != auth.0.roles || *permissions != auth.0.permissions {
        let updated = auth.0.with_roles_perms(roles.clone(), permissions.clone());
        state.cache.put_session(updated);
    }

    let role_list: Vec<&str> = roles.iter().map(String::as_str).collect();
    let perm_list: Vec<&str> = permissions.iter().map(String::as_str).collect();

    Ok(Json(json!({
        "code": 200,
        "msg": "操作成功",
        "user": {
            "userId": auth.0.user_id,
            "userName": auth.0.username,
            "nickName": auth.0.nick_name,
            "email": auth.0.email,
        },
        "roles": role_list,
        "permissions": perm_list
    })))
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, AppError> {
    if let Some(auth_val) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(tid) = extract_token_id(&state, auth_val) {
            if let Some(s) = state.cache.get_session(&tid) {
                spawn_login_log(&state, s.username.clone(), "0", "退出成功");
            }
            state.cache.remove_session(&tid);
        }
    }
    Ok(Json(json!({
        "code": 200,
        "msg": "退出成功"
    })))
}
