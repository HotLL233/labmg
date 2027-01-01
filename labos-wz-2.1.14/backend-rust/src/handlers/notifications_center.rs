use axum::{
    extract::{Path, Query, State},
    Json,
};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::{HashMap, HashSet};

use crate::{
    auth::AuthUser,
    db::DbPool,
    error::{ajax_ok, AppError},
    state::AppState,
};

const MAX_ATTEMPTS: i32 = 3;

#[derive(Clone, Debug)]
struct MatchedRule {
    id: i64,
    channel_id: Option<i64>,
    recipient_user_ids: Vec<i64>,
    mention_user_ids: Vec<i64>,
    follow_recipients: bool,
    is_default: bool,
    priority: i32,
}

fn redact_secret(raw: &str) -> String {
    let mut out = raw.to_string();
    for key in ["access_token=", "sign=", "secret="] {
        if let Some(pos) = out.find(key) {
            let start = pos + key.len();
            let end = out[start..]
                .find('&')
                .map(|i| start + i)
                .unwrap_or(out.len());
            out.replace_range(start..end, "***");
        }
    }
    out
}

pub fn enqueue_event_on_conn<C: postgres::GenericClient>(
    conn: &mut C,
    event_type: &str,
    resource_type: &str,
    resource_id: &str,
    dedupe_key: &str,
    payload: &Value,
) -> Result<bool, AppError> {
    let n = conn.execute(
        "INSERT INTO notification_events (event_type, resource_type, resource_id, dedupe_key, payload_json, status, next_attempt_at)
         VALUES ($1, $2, $3, $4, $5, 'pending', now())
         ON CONFLICT (dedupe_key) DO NOTHING",
        &[&event_type, &resource_type, &resource_id, &dedupe_key, payload],
    )?;
    Ok(n > 0)
}

fn parse_i64_array(val: &Value) -> Vec<i64> {
    val.as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect())
        .unwrap_or_default()
}

fn rule_priority(warehouse_scope: &str, region_id: i64, is_default: bool) -> i32 {
    if is_default {
        return 5;
    }
    match (!warehouse_scope.is_empty(), region_id > 0) {
        (true, true) => 1,
        (true, false) => 2,
        (false, true) => 3,
        (false, false) => 4,
    }
}

fn scope_matches(rule_scope: &str, ledger_type: &str, warehouse: &str) -> bool {
    let rs = rule_scope.trim();
    if rs.is_empty() {
        return true;
    }
    let lt = ledger_type.trim();
    let wh = warehouse.trim();
    if rs.eq_ignore_ascii_case("REAGENT_CONSUMABLE") {
        return lt.eq_ignore_ascii_case("reagent_consumable")
            || (lt.is_empty()
                && !wh.is_empty()
                && matches!(wh.to_ascii_uppercase().as_str(), "MAIN" | "REAGENT" | "CONSUMABLE"));
    }
    if rs.eq_ignore_ascii_case("OFFICE") {
        return lt.eq_ignore_ascii_case("office")
            || (lt.is_empty() && wh.eq_ignore_ascii_case("OFFICE"));
    }
    (!wh.is_empty() && rs.eq_ignore_ascii_case(wh))
        || (!lt.is_empty() && rs.eq_ignore_ascii_case(lt))
}

fn match_rules(
    conn: &mut postgres::Client,
    event_type: &str,
    ledger_type: &str,
    warehouse: &str,
    region_id: i64,
) -> Result<Vec<MatchedRule>, AppError> {
    let rows = conn.query(
        "SELECT id, warehouse_scope, region_id, channel_id, recipient_user_ids, dingtalk_mention_user_ids, dingtalk_follow_recipients, is_default
         FROM notification_rules
         WHERE event_type = $1 AND is_active = true",
        &[&event_type],
    )?;
    let mut matched = Vec::new();
    for r in rows {
        let w_scope: String = r.get(1);
        let r_id: i64 = r.get(2);
        let is_default: bool = r.get(7);
        if !is_default {
            if !scope_matches(&w_scope, ledger_type, warehouse) {
                continue;
            }
            if r_id > 0 && r_id != region_id {
                continue;
            }
        }
        let prio = rule_priority(&w_scope, r_id, is_default);
        matched.push(MatchedRule {
            id: r.get(0),
            channel_id: r.get(3),
            recipient_user_ids: parse_i64_array(&r.get::<_, Value>(4)),
            mention_user_ids: parse_i64_array(&r.get::<_, Value>(5)),
            follow_recipients: r.get(6),
            is_default,
            priority: prio,
        });
    }
    if let Some(min_prio) = matched.iter().map(|m| m.priority).min() {
        matched.retain(|m| m.priority == min_prio);
    }
    Ok(matched)
}

fn render_template_text(
    conn: &mut postgres::Client,
    event_type: &str,
    payload: &Value,
    public_base_url: &str,
) -> Result<(String, String, String), AppError> {
    let tpl_row = conn.query_opt(
        "SELECT title, footer, field_config_json, is_active FROM notification_templates WHERE event_key = $1",
        &[&event_type],
    )?;
    let target_url = payload
        .get("targetUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("/materials/notifications")
        .to_string();

    let (mut title, footer, fields_val) = if let Some(r) = tpl_row {
        (
            r.get::<_, String>(0),
            r.get::<_, String>(1),
            r.get::<_, Value>(2),
        )
    } else {
        (
            format!("【通知】{event_type}"),
            String::new(),
            json!([]),
        )
    };

    let placeholder_map = [
        ("{{单号}}", "no"),
        ("{{申报人}}", "creatorName"),
        ("{{申请人}}", "creatorName"),
        ("{{物资名称}}", "materialName"),
        ("{{状态}}", "statusLabel"),
        ("{{月份}}", "month"),
        ("{{总数}}", "total"),
    ];
    for (ph, key) in placeholder_map {
        if title.contains(ph) {
            let v = payload
                .get(key)
                .map(|x| match x {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            title = title.replace(ph, &v);
        }
    }

    let mut fields: Vec<Value> = fields_val.as_array().cloned().unwrap_or_default();
    fields.sort_by_key(|f| f.get("sortOrder").and_then(|v| v.as_i64()).unwrap_or(999));

    let mut lines = Vec::new();
    for f in fields {
        if !f.get("visible").and_then(|v| v.as_bool()).unwrap_or(true) {
            continue;
        }
        let key = f.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let label = f.get("label").and_then(|v| v.as_str()).unwrap_or(key);
        let bold = f.get("bold").and_then(|v| v.as_bool()).unwrap_or(false);
        let val_str = payload
            .get(key)
            .map(|x| match x {
                Value::String(s) => s.clone(),
                Value::Null => "—".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "—".to_string());
        if bold {
            lines.push(format!("- **{label}**：**{val_str}**"));
        } else {
            lines.push(format!("- {label}：{val_str}"));
        }
    }
    if !footer.trim().is_empty() {
        lines.push(format!("\n> {footer}"));
    }
    let base = public_base_url.trim().trim_end_matches('/');
    if !base.is_empty() && !target_url.is_empty() {
        lines.push(format!("\n[点击查看详情]({base}/#{target_url})"));
    }
    Ok((title, lines.join("\n"), target_url))
}

async fn send_dingtalk_markdown(
    webhook: &str,
    secret: &str,
    title: &str,
    markdown: &str,
    at_mobiles: &[String],
) -> Result<String, String> {
    let mut url = webhook.trim().to_string();
    if !secret.trim().is_empty() {
        let ts = chrono::Utc::now().timestamp_millis();
        let to_sign = format!("{ts}\n{}", secret.trim());
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.trim().as_bytes())
            .map_err(|_| "签名密钥无效".to_string())?;
        mac.update(to_sign.as_bytes());
        let b64 = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        let encoded: String = b64
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let sep = if url.contains('?') { '&' } else { '?' };
        url = format!("{url}{sep}timestamp={ts}&sign={encoded}");
    }
    let mut text = markdown.to_string();
    if !at_mobiles.is_empty() {
        let tags: Vec<String> = at_mobiles.iter().map(|m| format!("@{m}")).collect();
        text.push_str(&format!("\n\n提醒：{}", tags.join(" ")));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| format!("HTTP 客户端失败: {e}"))?;
    let payload = json!({
        "msgtype": "markdown",
        "markdown": { "title": title, "text": text },
        "at": { "atMobiles": at_mobiles, "isAtAll": false }
    });
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| redact_secret(&format!("钉钉请求失败: {e}")))?;
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if body.get("errcode").and_then(|v| v.as_i64()).unwrap_or(-1) != 0 {
        let msg = body.get("errmsg").and_then(|v| v.as_str()).unwrap_or("未知错误");
        return Err(redact_secret(&format!("钉钉返回错误: {msg}")));
    }
    Ok("ok".to_string())
}

pub async fn process_pending(db: &DbPool, limit: i64) -> Result<usize, AppError> {
    let token = uuid::Uuid::new_v4().to_string();
    let tok_clone = token.clone();
    let claimed_ids: Vec<(i64, String, Value)> = db
        .run(move |conn| {
            // Reclaim stale processing events (> 5 min)
            conn.execute(
                "UPDATE notification_events
                 SET status = 'retry', processing_token = NULL, next_attempt_at = now()
                 WHERE status = 'processing' AND processing_started_at < now() - interval '5 minutes'",
                &[],
            )?;
            let rows = conn.query(
                "WITH picked AS (
                    SELECT id FROM notification_events
                    WHERE status IN ('pending', 'retry') AND next_attempt_at <= now()
                    ORDER BY id ASC LIMIT $1
                    FOR UPDATE SKIP LOCKED
                 )
                 UPDATE notification_events e
                 SET status = 'processing', processing_token = $2, processing_started_at = now(), updated_at = now()
                 FROM picked
                 WHERE e.id = picked.id
                 RETURNING e.id, e.event_type, e.payload_json",
                &[&limit, &tok_clone],
            )?;
            Ok(rows
                .into_iter()
                .map(|r| (r.get(0), r.get(1), r.get(2)))
                .collect())
        })
        .await?;

    let count = claimed_ids.len();
    for (event_id, event_type, payload) in claimed_ids {
        let ledger_type = payload
            .get("ledgerType")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let warehouse = payload
            .get("warehouse")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let region_id = payload
            .get("regionId")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let creator_uid = payload
            .get("creatorUserId")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        let plan = db
            .run(move |conn| {
                let public_base: String = conn
                    .query_opt(
                        "SELECT COALESCE(public_base_url, '') FROM notification_settings WHERE id = 1",
                        &[],
                    )?
                    .map(|r| r.get(0))
                    .unwrap_or_default();
                let rules = match_rules(conn, &event_type, &ledger_type, &warehouse, region_id)?;
                let is_reject_or_result = matches!(
                    event_type.as_str(),
                    "request_rejected" | "issue_processed"
                );
                if rules.is_empty() && !is_reject_or_result {
                    conn.execute(
                        "UPDATE notification_events SET status = 'skipped', status_reason = '未命中启用规则', processing_token = NULL, updated_at = now() WHERE id = $1",
                        &[&event_id],
                    )?;
                    return Ok(None);
                }

                // Active personal/staff users in sys_user
                let active_users: HashSet<i64> = conn
                    .query("SELECT user_id FROM sys_user WHERE status = '0' AND del_flag = '0'", &[])?
                    .into_iter()
                    .map(|r| r.get(0))
                    .collect();

                let mut recipients: HashSet<i64> = HashSet::new();
                let mut channel_mentions: HashMap<i64, HashSet<i64>> = HashMap::new();
                for rule in &rules {
                    let mut rule_recips: Vec<i64> = rule
                        .recipient_user_ids
                        .iter()
                        .copied()
                        .filter(|uid| active_users.contains(uid))
                        .collect();
                    if rule_recips.is_empty() {
                        if is_reject_or_result && creator_uid > 0 && active_users.contains(&creator_uid) {
                            rule_recips.push(creator_uid);
                        } else if rule.is_default {
                            // Default fallback: active admin / managers
                            let mgrs = conn.query(
                                "SELECT DISTINCT ur.user_id FROM sys_user_role ur
                                 JOIN sys_role r ON r.role_id = ur.role_id
                                 WHERE r.status = '0' AND r.del_flag = '0'
                                   AND r.role_key IN ('admin', 'materials_admin', 'materials_stock', 'materials_request')",
                                &[],
                            )?;
                            for mr in mgrs {
                                let uid: i64 = mr.get(0);
                                if active_users.contains(&uid) {
                                    rule_recips.push(uid);
                                }
                            }
                        }
                    }
                    for uid in &rule_recips {
                        recipients.insert(*uid);
                    }
                    if let Some(cid) = rule.channel_id {
                        let set = channel_mentions.entry(cid).or_default();
                        for uid in &rule.mention_user_ids {
                            if active_users.contains(uid) {
                                set.insert(*uid);
                            }
                        }
                        if rule.follow_recipients {
                            for uid in &rule_recips {
                                set.insert(*uid);
                            }
                        }
                    }
                }
                if is_reject_or_result && creator_uid > 0 && active_users.contains(&creator_uid) {
                    recipients.insert(creator_uid);
                }

                let (title, body, target_url) =
                    render_template_text(conn, &event_type, &payload, &public_base)?;

                for uid in &recipients {
                    conn.execute(
                        "INSERT INTO in_app_notifications (event_id, user_id, title, body, target_url)
                         VALUES ($1, $2, $3, $4, $5)
                         ON CONFLICT (event_id, user_id) DO NOTHING",
                        &[&event_id, uid, &title, &body, &target_url],
                    )?;
                }

                // Resolve channel details & mobile mentions
                let mut channels_to_send = Vec::new();
                for (cid, mention_uids) in channel_mentions {
                    let already_sent: bool = conn
                        .query_opt(
                            "SELECT status FROM notification_deliveries WHERE event_id = $1 AND channel_id = $2",
                            &[&event_id, &cid],
                        )?
                        .map(|r| r.get::<_, String>(0) == "sent")
                        .unwrap_or(false);
                    if already_sent {
                        continue;
                    }
                    if let Some(crow) = conn.query_opt(
                        "SELECT webhook_url, secret, is_active FROM notification_channels WHERE id = $1",
                        &[&cid],
                    )? {
                        let is_active: bool = crow.get(2);
                        let webhook: String = crow.get(0);
                        let secret: String = crow.get(1);
                        if !is_active || webhook.trim().is_empty() {
                            continue;
                        }
                        let mut mobiles = Vec::new();
                        if !mention_uids.is_empty() {
                            let uid_vec: Vec<i64> = mention_uids.into_iter().collect();
                            let mrows = conn.query(
                                "SELECT mobile FROM notification_dingtalk_mentions WHERE user_id = ANY($1) AND mobile <> ''",
                                &[&uid_vec],
                            )?;
                            for mr in mrows {
                                mobiles.push(mr.get::<_, String>(0));
                            }
                        }
                        channels_to_send.push((cid, webhook, secret, mobiles));
                    }
                }
                Ok(Some((title, body, recipients.len(), channels_to_send)))
            })
            .await?;

        let Some((title, body, recip_count, channels_to_send)) = plan else {
            continue;
        };

        let mut any_failed = false;
        let mut any_retry = false;
        let mut any_sent = recip_count > 0;
        for (cid, webhook, secret, mobiles) in channels_to_send {
            let res = send_dingtalk_markdown(&webhook, &secret, &title, &body, &mobiles).await;
            let (ok, msg) = match res {
                Ok(s) => {
                    any_sent = true;
                    (true, s)
                }
                Err(e) => (false, e),
            };
            db.run(move |conn| {
                let prev_attempts: i32 = conn
                    .query_opt(
                        "SELECT attempts FROM notification_deliveries WHERE event_id = $1 AND channel_id = $2",
                        &[&event_id, &cid],
                    )?
                    .map(|r| r.get(0))
                    .unwrap_or(0);
                let next_attempts = prev_attempts + 1;
                if ok {
                    conn.execute(
                        "INSERT INTO notification_deliveries (event_id, channel_id, status, attempts, response_summary, last_error, sent_at, updated_at)
                         VALUES ($1, $2, 'sent', $3, $4, '', now(), now())
                         ON CONFLICT (event_id, channel_id) DO UPDATE
                         SET status = 'sent', attempts = $3, response_summary = $4, last_error = '', sent_at = now(), updated_at = now()",
                        &[&event_id, &cid, &next_attempts, &msg],
                    )?;
                } else {
                    let backoff_mins = if next_attempts == 1 { 1 } else { 5 };
                    let status = if next_attempts >= MAX_ATTEMPTS { "failed" } else { "pending" };
                    conn.execute(
                        "INSERT INTO notification_deliveries (event_id, channel_id, status, attempts, last_error, next_attempt_at, updated_at)
                         VALUES ($1, $2, $3, $4, $5, now() + ($6 || ' minutes')::interval, now())
                         ON CONFLICT (event_id, channel_id) DO UPDATE
                         SET status = $3, attempts = $4, last_error = $5, next_attempt_at = now() + ($6 || ' minutes')::interval, updated_at = now()",
                        &[&event_id, &cid, &status, &next_attempts, &msg, &backoff_mins.to_string()],
                    )?;
                }
                Ok(())
            })
            .await?;
            if !ok {
                let is_exhausted = db
                    .run(move |conn| {
                        let att: i32 = conn
                            .query_one(
                                "SELECT attempts FROM notification_deliveries WHERE event_id = $1 AND channel_id = $2",
                                &[&event_id, &cid],
                            )?
                            .get(0);
                        Ok(att >= MAX_ATTEMPTS)
                    })
                    .await?;
                if is_exhausted {
                    any_failed = true;
                } else {
                    any_retry = true;
                }
            }
        }

        let final_status = if any_retry {
            "retry"
        } else if any_failed && any_sent {
            "partial"
        } else if any_failed {
            "failed"
        } else if any_sent {
            "sent"
        } else {
            "skipped"
        };
        db.run(move |conn| {
            let reason = if final_status == "retry" {
                "部分渠道投递失败，等待退避重试"
            } else if final_status == "partial" {
                "站内信或部分渠道已送达，存在失败渠道"
            } else if final_status == "failed" {
                "外部渠道投递达到最大重试次数"
            } else if final_status == "skipped" {
                "无有效接收人或启用渠道"
            } else {
                ""
            };
            let next_delay = if final_status == "retry" { "1 minute" } else { "0 seconds" };
            conn.execute(
                "UPDATE notification_events
                 SET status = $2, status_reason = $3, processing_token = NULL,
                     processing_failures = CASE WHEN $2 IN ('retry', 'failed') THEN processing_failures + 1 ELSE processing_failures END,
                     next_attempt_at = now() + $4::interval, updated_at = now()
                 WHERE id = $1",
                &[&event_id, &final_status, &reason, &next_delay],
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(count)
}

fn require_manage_notifications(auth: &AuthUser) -> Result<(), AppError> {
    if auth.is_admin() || auth.has_any_permi(&["manage:notifications", "materials:watch", "materials:write"]) {
        Ok(())
    } else {
        Err(AppError::forbidden("无权管理通知中心配置"))
    }
}

/// GET /notifications/summary
pub async fn summary(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let data = state.db.run(|conn| {
        let mut counts = json!({ "pending": 0, "retry": 0, "sent": 0, "partial": 0, "failed": 0, "skipped": 0 });
        for r in conn.query("SELECT status, count(*) FROM notification_events GROUP BY status", &[])? {
            let st: String = r.get(0);
            let c: i64 = r.get(1);
            counts[st] = json!(c);
        }
        let channels: i64 = conn.query_one("SELECT count(*) FROM notification_channels", &[])?.get(0);
        let rules: i64 = conn.query_one("SELECT count(*) FROM notification_rules", &[])?.get(0);
        let public_base_url: String = conn
            .query_opt("SELECT COALESCE(public_base_url, '') FROM notification_settings WHERE id = 1", &[])?
            .map(|r| r.get(0))
            .unwrap_or_default();
        Ok(json!({ "counts": counts, "channels": channels, "rules": rules, "publicBaseUrl": public_base_url }))
    }).await?;
    Ok(ajax_ok(data))
}

/// PUT /notifications/link-settings
pub async fn save_link_settings(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let url = body.get("publicBaseUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    state.db.run(move |conn| {
        conn.execute("UPDATE notification_settings SET public_base_url = $1, updated_at = now() WHERE id = 1", &[&url])?;
        Ok(json!({ "publicBaseUrl": url }))
    }).await.map(ajax_ok)
}

/// GET/POST /notifications/channels
pub async fn list_channels(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(|conn| {
        let rows = conn.query(
            "SELECT id, name, channel_type, (webhook_url <> '') AS configured, (secret <> '') AS has_secret, is_active, updated_at::text
             FROM notification_channels ORDER BY id ASC",
            &[],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "id": r.get::<_, i64>(0),
            "name": r.get::<_, String>(1),
            "channelType": r.get::<_, String>(2),
            "configured": r.get::<_, bool>(3),
            "hasSecret": r.get::<_, bool>(4),
            "isActive": r.get::<_, bool>(5),
            "updatedAt": r.get::<_, String>(6),
        })).collect();
        Ok(json!(items))
    }).await.map(ajax_ok)
}

pub async fn create_channel(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let webhook = body.get("webhookUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let secret = body.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let is_active = body.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true);
    if name.is_empty() || webhook.is_empty() {
        return Err(AppError::bad("渠道名称与 Webhook 地址必填"));
    }
    state.db.run(move |conn| {
        let id: i64 = conn.query_one(
            "INSERT INTO notification_channels (name, channel_type, webhook_url, secret, is_active) VALUES ($1, 'dingtalk_robot', $2, $3, $4) RETURNING id",
            &[&name, &webhook, &secret, &is_active],
        )?.get(0);
        Ok(json!({ "id": id }))
    }).await.map(ajax_ok)
}

pub async fn update_channel(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let webhook = body.get("webhookUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let secret = body.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let is_active = body.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true);
    if name.is_empty() {
        return Err(AppError::bad("渠道名称不能为空"));
    }
    state.db.run(move |conn| {
        conn.execute(
            "UPDATE notification_channels
             SET name = $2, is_active = $3,
                 webhook_url = CASE WHEN $4 <> '' THEN $4 ELSE webhook_url END,
                 secret = CASE WHEN $5 <> '' THEN $5 ELSE secret END,
                 updated_at = now()
             WHERE id = $1",
            &[&id, &name, &is_active, &webhook, &secret],
        )?;
        Ok(json!({ "id": id }))
    }).await.map(ajax_ok)
}

pub async fn delete_channel(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(move |conn| {
        conn.execute("DELETE FROM notification_channels WHERE id = $1", &[&id])?;
        Ok(json!({ "ok": true }))
    }).await.map(ajax_ok)
}

pub async fn test_channel_by_id(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let (name, webhook, secret) = state.db.run(move |conn| {
        let r = conn.query_opt("SELECT name, webhook_url, secret FROM notification_channels WHERE id = $1", &[&id])?
            .ok_or_else(|| AppError::not_found("通知渠道不存在"))?;
        Ok((r.get::<_, String>(0), r.get::<_, String>(1), r.get::<_, String>(2)))
    }).await?;
    if webhook.trim().is_empty() {
        return Err(AppError::bad("Webhook 地址为空"));
    }
    send_dingtalk_markdown(
        &webhook,
        &secret,
        "LabOS 物资管理渠道测试",
        &format!("### LabOS 通知中心渠道测试\n- 渠道：**{name}**\n- 状态：连接正常"),
        &[],
    ).await.map_err(AppError::bad)?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET/POST /notifications/rules
pub async fn list_rules(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(|conn| {
        let rows = conn.query(
            "SELECT r.id, r.name, r.event_type, r.warehouse_scope, r.region_id, r.channel_id,
                    COALESCE(c.name, ''), r.recipient_user_ids, r.dingtalk_mention_user_ids,
                    r.dingtalk_follow_recipients, r.is_default, r.is_active
             FROM notification_rules r
             LEFT JOIN notification_channels c ON c.id = r.channel_id
             ORDER BY r.is_default ASC, r.id ASC",
            &[],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| {
            let scope: String = r.get(3);
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "eventType": r.get::<_, String>(2),
                "warehouseScope": scope,
                "ledgerScope": scope,
                "regionId": r.get::<_, i64>(4),
                "channelId": r.get::<_, Option<i64>>(5),
                "channelName": r.get::<_, String>(6),
                "recipientUserIds": r.get::<_, Value>(7),
                "dingtalkMentionUserIds": r.get::<_, Value>(8),
                "dingtalkFollowRecipients": r.get::<_, bool>(9),
                "isDefault": r.get::<_, bool>(10),
                "isActive": r.get::<_, bool>(11),
            })
        }).collect();
        Ok(json!(items))
    }).await.map(ajax_ok)
}

pub async fn create_rule(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let event_type = body.get("eventType").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if name.is_empty() || event_type.is_empty() {
        return Err(AppError::bad("规则名称与事件类型必填"));
    }
    let warehouse_scope = body
        .get("ledgerScope")
        .or_else(|| body.get("warehouseScope"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let region_id = body.get("regionId").and_then(|v| v.as_i64()).unwrap_or(0);
    let channel_id = body.get("channelId").and_then(|v| v.as_i64());
    let recips = body.get("recipientUserIds").cloned().unwrap_or_else(|| json!([]));
    let mentions = body.get("dingtalkMentionUserIds").cloned().unwrap_or_else(|| json!([]));
    let follow = body.get("dingtalkFollowRecipients").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_default = body.get("isDefault").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_active = body.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true);
    state.db.run(move |conn| {
        let id: i64 = conn.query_one(
            "INSERT INTO notification_rules (name, event_type, warehouse_scope, region_id, channel_id, recipient_user_ids, dingtalk_mention_user_ids, dingtalk_follow_recipients, is_default, is_active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
            &[&name, &event_type, &warehouse_scope, &region_id, &channel_id, &recips, &mentions, &follow, &is_default, &is_active],
        )?.get(0);
        Ok(json!({ "id": id }))
    }).await.map(ajax_ok)
}

pub async fn update_rule(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let event_type = body.get("eventType").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if name.is_empty() || event_type.is_empty() {
        return Err(AppError::bad("规则名称与事件类型必填"));
    }
    let warehouse_scope = body
        .get("ledgerScope")
        .or_else(|| body.get("warehouseScope"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let region_id = body.get("regionId").and_then(|v| v.as_i64()).unwrap_or(0);
    let channel_id = body.get("channelId").and_then(|v| v.as_i64());
    let recips = body.get("recipientUserIds").cloned().unwrap_or_else(|| json!([]));
    let mentions = body.get("dingtalkMentionUserIds").cloned().unwrap_or_else(|| json!([]));
    let follow = body.get("dingtalkFollowRecipients").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_default = body.get("isDefault").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_active = body.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true);
    state.db.run(move |conn| {
        conn.execute(
            "UPDATE notification_rules
             SET name = $2, event_type = $3, warehouse_scope = $4, region_id = $5, channel_id = $6,
                 recipient_user_ids = $7, dingtalk_mention_user_ids = $8, dingtalk_follow_recipients = $9,
                 is_default = $10, is_active = $11, updated_at = now()
             WHERE id = $1",
            &[&id, &name, &event_type, &warehouse_scope, &region_id, &channel_id, &recips, &mentions, &follow, &is_default, &is_active],
        )?;
        Ok(json!({ "id": id }))
    }).await.map(ajax_ok)
}

pub async fn delete_rule(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(move |conn| {
        conn.execute("DELETE FROM notification_rules WHERE id = $1", &[&id])?;
        Ok(json!({ "ok": true }))
    }).await.map(ajax_ok)
}

/// GET /notifications/business-templates
pub async fn list_templates(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(|conn| {
        let rows = conn.query(
            "SELECT event_key, name, title, footer, field_config_json, is_active FROM notification_templates ORDER BY event_key ASC",
            &[],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "eventKey": r.get::<_, String>(0),
            "name": r.get::<_, String>(1),
            "title": r.get::<_, String>(2),
            "footer": r.get::<_, String>(3),
            "fieldConfig": r.get::<_, Value>(4),
            "isActive": r.get::<_, bool>(5),
        })).collect();
        Ok(json!(items))
    }).await.map(ajax_ok)
}

pub async fn update_template(State(state): State<AppState>, auth: AuthUser, Path(key): Path<String>, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let footer = body.get("footer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let fields = body.get("fieldConfig").cloned().unwrap_or_else(|| json!([]));
    let is_active = body.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true);
    if title.is_empty() {
        return Err(AppError::bad("模板标题不能为空"));
    }
    state.db.run(move |conn| {
        conn.execute(
            "UPDATE notification_templates SET title = $2, footer = $3, field_config_json = $4, is_active = $5, updated_at = now() WHERE event_key = $1",
            &[&key, &title, &footer, &fields, &is_active],
        )?;
        Ok(json!({ "eventKey": key }))
    }).await.map(ajax_ok)
}

/// GET /notifications/recipients & /notifications/dingtalk-contacts
pub async fn list_recipients(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    state.db.run(|conn| {
        let rows = conn.query(
            "SELECT u.user_id, u.user_name, u.nick_name, COALESCE(m.mobile, ''), COALESCE(m.dingtalk_user_id, '')
             FROM sys_user u
             LEFT JOIN notification_dingtalk_mentions m ON m.user_id = u.user_id
             WHERE u.status = '0' AND u.del_flag = '0'
             ORDER BY u.user_id ASC",
            &[],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "userId": r.get::<_, i64>(0),
            "userName": r.get::<_, String>(1),
            "nickName": r.get::<_, String>(2),
            "mobile": r.get::<_, String>(3),
            "dingtalkUserId": r.get::<_, String>(4),
        })).collect();
        Ok(json!(items))
    }).await.map(ajax_ok)
}

pub async fn save_dingtalk_contacts(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    state.db.run(move |conn| {
        for item in items {
            let uid = item.get("userId").and_then(|v| v.as_i64()).unwrap_or(0);
            if uid <= 0 { continue; }
            let mobile = item.get("mobile").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let d_uid = item.get("dingtalkUserId").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            conn.execute(
                "INSERT INTO notification_dingtalk_mentions (user_id, mobile, dingtalk_user_id, updated_at)
                 VALUES ($1, $2, $3, now())
                 ON CONFLICT (user_id) DO UPDATE SET mobile = $2, dingtalk_user_id = $3, updated_at = now()",
                &[&uid, &mobile, &d_uid],
            )?;
        }
        Ok(json!({ "ok": true }))
    }).await.map(ajax_ok)
}

/// GET /notifications/events
pub async fn list_events(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let status = q.get("status").cloned().unwrap_or_default();
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    state.db.run(move |conn| {
        let total: i64 = conn.query_one(
            "SELECT count(*) FROM notification_events WHERE ($1 = '' OR status = $1)",
            &[&status],
        )?.get(0);
        let rows = conn.query(
            "SELECT id, event_type, resource_type, resource_id, dedupe_key, status, processing_failures, status_reason, created_at::text, updated_at::text
             FROM notification_events
             WHERE ($1 = '' OR status = $1)
             ORDER BY id DESC LIMIT $2 OFFSET $3",
            &[&status, &page_size, &offset],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "id": r.get::<_, i64>(0),
            "eventType": r.get::<_, String>(1),
            "resourceType": r.get::<_, String>(2),
            "resourceId": r.get::<_, String>(3),
            "dedupeKey": r.get::<_, String>(4),
            "status": r.get::<_, String>(5),
            "failures": r.get::<_, i32>(6),
            "statusReason": r.get::<_, String>(7),
            "createdAt": r.get::<_, String>(8),
            "updatedAt": r.get::<_, String>(9),
        })).collect();
        Ok(json!({ "items": items, "total": total }))
    }).await.map(ajax_ok)
}

/// POST /notifications/events/:id/retry
pub async fn retry_event(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(AppError::bad("补发原因必填且不超过 500 字"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    state.db.run(move |conn| {
        let updated = conn.execute(
            "UPDATE notification_events SET status = 'retry', next_attempt_at = now(), status_reason = $2, updated_at = now()
             WHERE id = $1 AND status IN ('failed', 'partial', 'skipped')",
            &[&id, &reason],
        )?;
        if updated == 0 {
            return Err(AppError::bad("仅 failed / partial / skipped 状态事件支持补发"));
        }
        conn.execute(
            "UPDATE notification_deliveries SET status = 'pending', attempts = 0, next_attempt_at = now() WHERE event_id = $1 AND status <> 'sent'",
            &[&id],
        )?;
        conn.execute(
            "INSERT INTO notification_retry_audit (event_id, operator_id, operator_name, reason) VALUES ($1, $2, $3, $4)",
            &[&id, &uid, &uname, &reason],
        )?;
        Ok(())
    }).await?;
    let processed = process_pending(&state.db, 20).await?;
    Ok(ajax_ok(json!({ "ok": true, "processed": processed })))
}

/// POST /notifications/process
pub async fn process_now(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let processed = process_pending(&state.db, 50).await?;
    Ok(ajax_ok(json!({ "processed": processed })))
}

/// GET /notifications/deliveries/page
pub async fn list_deliveries(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    state.db.run(move |conn| {
        let total: i64 = conn.query_one("SELECT count(*) FROM notification_deliveries", &[])?.get(0);
        let rows = conn.query(
            "SELECT d.id, d.event_id, e.event_type, c.name, d.status, d.attempts, d.response_summary, d.last_error, COALESCE(d.sent_at::text, ''), d.updated_at::text
             FROM notification_deliveries d
             JOIN notification_events e ON e.id = d.event_id
             JOIN notification_channels c ON c.id = d.channel_id
             ORDER BY d.id DESC LIMIT $1 OFFSET $2",
            &[&page_size, &offset],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "id": r.get::<_, i64>(0),
            "eventId": r.get::<_, i64>(1),
            "eventType": r.get::<_, String>(2),
            "channelName": r.get::<_, String>(3),
            "status": r.get::<_, String>(4),
            "attempts": r.get::<_, i32>(5),
            "responseSummary": r.get::<_, String>(6),
            "lastError": r.get::<_, String>(7),
            "sentAt": r.get::<_, String>(8),
            "updatedAt": r.get::<_, String>(9),
        })).collect();
        Ok(json!({ "items": items, "total": total }))
    }).await.map(ajax_ok)
}

/// GET /notifications/inbox/page
pub async fn inbox_page(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    let unread_only = q.get("unreadOnly").map(|v| v == "true" || v == "1").unwrap_or(false);
    let keyword = q.get("q").cloned().unwrap_or_default().trim().to_string();
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    state.db.run(move |conn| {
        let total: i64 = conn.query_one(
            "SELECT count(*) FROM in_app_notifications
             WHERE user_id = $1 AND (NOT $2 OR is_read = false)
               AND ($3 = '' OR title ILIKE '%' || $3 || '%' OR body ILIKE '%' || $3 || '%')",
            &[&uid, &unread_only, &keyword],
        )?.get(0);
        let rows = conn.query(
            "SELECT id, event_id, title, body, target_url, is_read, created_at::text
             FROM in_app_notifications
             WHERE user_id = $1 AND (NOT $2 OR is_read = false)
               AND ($3 = '' OR title ILIKE '%' || $3 || '%' OR body ILIKE '%' || $3 || '%')
             ORDER BY is_read ASC, id DESC LIMIT $4 OFFSET $5",
            &[&uid, &unread_only, &keyword, &page_size, &offset],
        )?;
        let items: Vec<Value> = rows.into_iter().map(|r| json!({
            "id": r.get::<_, i64>(0),
            "eventId": r.get::<_, i64>(1),
            "title": r.get::<_, String>(2),
            "body": r.get::<_, String>(3),
            "targetUrl": r.get::<_, String>(4),
            "isRead": r.get::<_, bool>(5),
            "createdAt": r.get::<_, String>(6),
        })).collect();
        Ok(json!({ "items": items, "total": total }))
    }).await.map(ajax_ok)
}

/// GET /notifications/inbox/unread-count
pub async fn inbox_unread_count(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    state.db.run(move |conn| {
        let count: i64 = conn.query_one(
            "SELECT count(*) FROM in_app_notifications WHERE user_id = $1 AND is_read = false",
            &[&uid],
        )?.get(0);
        Ok(json!({ "count": count }))
    }).await.map(ajax_ok)
}

/// PUT /notifications/inbox/:id/read
pub async fn inbox_mark_read(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    state.db.run(move |conn| {
        conn.execute(
            "UPDATE in_app_notifications SET is_read = true, read_at = now() WHERE id = $1 AND user_id = $2",
            &[&id, &uid],
        )?;
        Ok(json!({ "ok": true }))
    }).await.map(ajax_ok)
}

/// PUT /notifications/inbox/read-all
pub async fn inbox_read_all(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    state.db.run(move |conn| {
        conn.execute(
            "UPDATE in_app_notifications SET is_read = true, read_at = now() WHERE user_id = $1 AND is_read = false",
            &[&uid],
        )?;
        Ok(json!({ "ok": true }))
    }).await.map(ajax_ok)
}
