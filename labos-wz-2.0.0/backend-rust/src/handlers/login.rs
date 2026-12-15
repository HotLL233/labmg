use crate::auth::{extract_token_id, issue_session, load_roles_and_perms, AuthUser};
use crate::error::AppError;
use crate::handlers::sso::{resolve_sso_config, verify_and_login_via_labflow};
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

fn is_captcha_enabled(conn: &mut postgres::Client) -> bool {
    conn.query_opt(
        "SELECT config_value FROM sys_config WHERE config_key = 'sys.account.captchaEnabled' LIMIT 1",
        &[],
    )
    .ok()
    .flatten()
    .map(|r| {
        let v: String = r.get(0);
        v.trim().eq_ignore_ascii_case("true")
    })
    .unwrap_or(true)
}

fn record_login_log(conn: &mut postgres::Client, username: &str, status: &str, msg: &str) {
    let _ = conn.execute(
        "INSERT INTO sys_logininfor(user_name, ipaddr, login_location, browser, os, status, msg, login_time) \
         VALUES ($1, '127.0.0.1', '内网IP', 'Web', 'LabOS', $2, $3, now())",
        &[&username, &status, &msg],
    );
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
    let enabled = state.db.run(|conn| Ok(is_captcha_enabled(conn))).await?;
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
    let img_b64 = render_captcha_png(&code)?;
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

    let captcha_enabled = state.db.run(|conn| Ok(is_captcha_enabled(conn))).await?;
    let captcha_required = captcha_enabled && state.cache.check_pwd_locked(&username, 1);

    if captcha_required {
        let uuid = body.uuid.unwrap_or_default();
        let code = body.code.unwrap_or_default();
        let expected = state.cache.take_captcha(uuid.trim());
        if expected.as_deref() != Some(code.trim()) || code.trim().is_empty() {
            let uname = username.clone();
            let _ = state
                .db
                .run(move |conn| {
                    record_login_log(conn, &uname, "1", "验证码错误或已过期");
                    Ok(())
                })
                .await;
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

    // 1. Try local sys_user
    let uname_q = username.clone();
    let local_user: Option<(i64, String, String, String)> = state
        .db
        .run(move |conn| {
            Ok(conn
                .query_opt(
                    "SELECT user_id, user_name, password, status \
                     FROM sys_user WHERE lower(user_name) = lower($1) AND del_flag = '0' LIMIT 1",
                    &[&uname_q],
                )?
                .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3))))
        })
        .await?;

    if let Some((user_id, db_username, hash, status)) = local_user {
        if bcrypt::verify(&password, &hash).unwrap_or(false) {
            if status != "0" {
                let name_log = db_username.clone();
                let _ = state
                    .db
                    .run(move |conn| {
                        record_login_log(conn, &name_log, "1", "账号已被停用");
                        Ok(())
                    })
                    .await;
                return Err(AppError::forbidden("账号已被停用，请联系管理员"));
            }
            state.cache.clear_pwd_error(&username);
            let st_clone = state.clone();
            let remember = body.remember_session;
            let token = state
                .db
                .run(move |conn| {
                    let _ = conn.execute(
                        "UPDATE sys_user SET login_ip = '127.0.0.1', login_date = now() WHERE user_id = $1",
                        &[&user_id],
                    );
                    record_login_log(conn, &db_username, "0", "登录成功");
                    issue_session(&st_clone, conn, user_id, remember)
                })
                .await?;
            return Ok(Json(json!({
                "code": 200,
                "msg": "操作成功",
                "token": token
            })));
        }
    }

    // 2. Fallback to LabFlow shared credentials when enabled
    let app_cfg = state.config.clone();
    let sso_cfg = state
        .db
        .run(move |conn| Ok(resolve_sso_config(&app_cfg, conn)))
        .await?;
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

    state
        .cache
        .record_pwd_error(&username, Duration::from_secs(10 * 60));
    let uname_fail = username.clone();
    let _ = state
        .db
        .run(move |conn| {
            record_login_log(conn, &uname_fail, "1", "用户不存在/密码错误");
            Ok(())
        })
        .await;
    Err(AppError {
        code: 400,
        msg: format!(
            "登录失败，请检查账号、密码{}",
            if captcha_required { "并填写图片中的数字。" } else { "。" }
        ),
        extra: Some(json!({ "captchaRequired": captcha_required })),
    })
}

pub async fn get_info(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    let (roles, permissions) = state
        .db
        .run(move |conn| Ok(load_roles_and_perms(conn, uid)?))
        .await?;

    let mut updated = auth.0.clone();
    updated.roles = roles.clone();
    updated.permissions = permissions.clone();
    state.cache.put_session(updated);

    let role_list: Vec<String> = roles.into_iter().collect();
    let perm_list: Vec<String> = permissions.into_iter().collect();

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
        if let Some(tid) = extract_token_id(auth_val, &state.config.token_secret) {
            if let Some(s) = state.cache.get_session(&tid) {
                let uname = s.username.clone();
                let _ = state
                    .db
                    .run(move |conn| {
                        record_login_log(conn, &uname, "0", "退出成功");
                        Ok(())
                    })
                    .await;
            }
            state.cache.remove_session(&tid);
        }
    }
    Ok(Json(json!({
        "code": 200,
        "msg": "退出成功"
    })))
}
