use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use base64::Engine as _;
use bytes::Bytes;
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::{
    auth::AuthUser,
    db::PgCached,
    error::{ajax_ok, json_bytes_response, AppError},
    state::AppState,
};

const MAX_ATTEMPTS: i32 = 3;

#[derive(Clone, Debug)]
struct MatchedRule {
    #[allow(dead_code)]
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

pub async fn enqueue_event_on_conn<C: PgCached + Sync>(
    conn: &C,
    event_type: &str,
    resource_type: &str,
    resource_id: &str,
    dedupe_key: &str,
    payload: &Value,
) -> Result<bool, AppError> {
    let n = conn
        .execute_c(
            "INSERT INTO notification_events (event_type, resource_type, resource_id, dedupe_key, payload_json, status, next_attempt_at)
             VALUES ($1, $2, $3, $4, $5, 'pending', now())
             ON CONFLICT (dedupe_key) DO NOTHING",
            &[&event_type, &resource_type, &resource_id, &dedupe_key, payload],
        )
        .await?;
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

#[derive(Clone, Debug)]
struct RuleRow {
    event_type: String,
    warehouse_scope: String,
    region_id: i64,
    channel_id: Option<i64>,
    recipient_user_ids: Vec<i64>,
    mention_user_ids: Vec<i64>,
    follow_recipients: bool,
    is_default: bool,
}

#[derive(Clone, Debug)]
struct TemplateRow {
    title: String,
    footer: String,
    fields: Value,
}

fn match_rules_mem(
    all_rules: &[RuleRow],
    event_type: &str,
    ledger_type: &str,
    warehouse: &str,
    region_id: i64,
) -> Vec<MatchedRule> {
    let mut matched = Vec::new();
    for r in all_rules {
        if r.event_type != event_type {
            continue;
        }
        if !r.is_default {
            if !scope_matches(&r.warehouse_scope, ledger_type, warehouse) {
                continue;
            }
            if r.region_id > 0 && r.region_id != region_id {
                continue;
            }
        }
        let prio = rule_priority(&r.warehouse_scope, r.region_id, r.is_default);
        matched.push(MatchedRule {
            id: 0,
            channel_id: r.channel_id,
            recipient_user_ids: r.recipient_user_ids.clone(),
            mention_user_ids: r.mention_user_ids.clone(),
            follow_recipients: r.follow_recipients,
            is_default: r.is_default,
            priority: prio,
        });
    }
    if let Some(min_prio) = matched.iter().map(|m| m.priority).min() {
        matched.retain(|m| m.priority == min_prio);
    }
    matched
}

fn render_template_mem(
    tpl: Option<&TemplateRow>,
    event_type: &str,
    payload: &Value,
    public_base_url: &str,
) -> (String, String, String) {
    let target_url = payload
        .get("targetUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("/materials/notifications")
        .to_string();

    let (mut title, footer, fields_val) = if let Some(t) = tpl {
        (t.title.clone(), t.footer.as_str(), &t.fields)
    } else {
        (
            format!("【通知】{event_type}"),
            "",
            &Value::Null,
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

    let mut fields: Vec<&Value> = fields_val
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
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
    (title, lines.join("\n"), target_url)
}

fn is_disallowed_webhook_host(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".local") || h == "metadata.google.internal" {
        return true;
    }
    if let Ok(ip) = h.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || v6.is_unique_local()
                    || v6.is_unicast_link_local()
            }
        };
    }
    false
}

fn validate_webhook_url(raw: &str) -> Result<String, AppError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(AppError::bad("Webhook 地址不能为空"));
    }
    if s.contains('#') || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::bad("Webhook 地址包含非法字符"));
    }
    let Some(rest) = s.strip_prefix("https://") else {
        return Err(AppError::bad("Webhook 地址须以 https:// 开头"));
    };
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(AppError::bad("Webhook 地址格式无效"));
    }
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .map(|x| x.trim_start_matches('['))
            .unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if is_disallowed_webhook_host(host) {
        return Err(AppError::bad("Webhook 地址不允许指向本机、内网或元数据服务"));
    }
    Ok(s.to_string())
}

async fn send_dingtalk_markdown(
    http: &reqwest::Client,
    webhook: &str,
    secret: &str,
    title: &str,
    markdown: &str,
    at_mobiles: &[String],
) -> Result<String, String> {
    let mut url = validate_webhook_url(webhook).map_err(|e| e.msg)?;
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
    let payload = json!({
        "msgtype": "markdown",
        "markdown": { "title": title, "text": text },
        "at": { "atMobiles": at_mobiles, "isAtAll": false }
    });
    let resp = http
        .post(&url)
        .timeout(Duration::from_secs(8))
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

pub async fn process_pending(state: &AppState, limit: i64) -> Result<usize, AppError> {
    let token = uuid::Uuid::new_v4().to_string();
    let conn = state.db.get().await?;
    // Reclaim stale processing events (> 5 min)
    conn.execute_c(
        "UPDATE notification_events
         SET status = 'retry', processing_token = NULL, next_attempt_at = now()
         WHERE status = 'processing' AND processing_started_at < now() - interval '5 minutes'",
        &[],
    )
    .await?;
    let rows = conn
        .query_c(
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
            &[&limit, &token],
        )
        .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let claimed_ids: Vec<(i64, String, Value)> = rows
        .into_iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect();
    let count = claimed_ids.len();

    // Stage 1: Bulk load settings, rules, templates, users, channels, deliveries, mentions
    let mut ev_ids: Vec<i64> = Vec::with_capacity(count);
    let mut ev_types: Vec<String> = Vec::with_capacity(count);
    for (eid, et, _) in &claimed_ids {
        ev_ids.push(*eid);
        ev_types.push(et.clone());
    }
    ev_types.sort();
    ev_types.dedup();

    let public_base: String = conn
        .query_opt_c("SELECT COALESCE(public_base_url, '') FROM notification_settings WHERE id = 1", &[])
        .await?
        .map(|r| r.get(0))
        .unwrap_or_default();

    let rule_rows = conn
        .query_c(
            "SELECT event_type, warehouse_scope, region_id, channel_id, recipient_user_ids, \
                    dingtalk_mention_user_ids, dingtalk_follow_recipients, is_default \
             FROM notification_rules WHERE event_type = ANY($1) AND is_active = true",
            &[&ev_types],
        )
        .await?;
    let mut has_default_rule = false;
    let mut ref_channel_ids: Vec<i64> = Vec::new();
    let all_rules: Vec<RuleRow> = rule_rows
        .into_iter()
        .map(|r| {
            let is_default: bool = r.get(7);
            if is_default {
                has_default_rule = true;
            }
            let channel_id: Option<i64> = r.get(3);
            if let Some(cid) = channel_id {
                ref_channel_ids.push(cid);
            }
            RuleRow {
                event_type: r.get(0),
                warehouse_scope: r.get(1),
                region_id: r.get(2),
                channel_id,
                recipient_user_ids: parse_i64_array(&r.get::<_, Value>(4)),
                mention_user_ids: parse_i64_array(&r.get::<_, Value>(5)),
                follow_recipients: r.get(6),
                is_default,
            }
        })
        .collect();
    ref_channel_ids.sort_unstable();
    ref_channel_ids.dedup();

    let active_users: HashSet<i64> = conn
        .query_c("SELECT user_id FROM sys_user WHERE status = '0' AND del_flag = '0'", &[])
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();

    let default_mgrs: Vec<i64> = if has_default_rule {
        conn.query_c(
            "SELECT DISTINCT ur.user_id FROM sys_user_role ur
             JOIN sys_role r ON r.role_id = ur.role_id
             WHERE r.status = '0' AND r.del_flag = '0'
               AND r.role_key IN ('admin', 'LAB_MANAGER', 'MATERIAL')",
            &[],
        )
        .await?
        .into_iter()
        .map(|r| r.get::<_, i64>(0))
        .filter(|uid| active_users.contains(uid))
        .collect()
    } else {
        Vec::new()
    };

    let tpl_rows = conn
        .query_c(
            "SELECT event_key, title, footer, field_config_json FROM notification_templates WHERE event_key = ANY($1)",
            &[&ev_types],
        )
        .await?;
    let mut tpl_map: HashMap<String, TemplateRow> = HashMap::with_capacity(tpl_rows.len());
    for tr in tpl_rows {
        tpl_map.insert(
            tr.get(0),
            TemplateRow {
                title: tr.get(1),
                footer: tr.get(2),
                fields: tr.get(3),
            },
        );
    }

    let mut ch_map: HashMap<i64, (String, String)> = HashMap::new();
    let mut delivery_map: HashMap<(i64, i64), (String, i32)> = HashMap::new();
    if !ref_channel_ids.is_empty() {
        let crows = conn
            .query_c(
                "SELECT id, webhook_url, secret FROM notification_channels WHERE id = ANY($1) AND is_active = true",
                &[&ref_channel_ids],
            )
            .await?;
        for cr in crows {
            let webhook: String = cr.get(1);
            if !webhook.trim().is_empty() {
                ch_map.insert(cr.get(0), (webhook, cr.get(2)));
            }
        }
        let drows = conn
            .query_c(
                "SELECT event_id, channel_id, status, attempts FROM notification_deliveries WHERE event_id = ANY($1)",
                &[&ev_ids],
            )
            .await?;
        for dr in drows {
            delivery_map.insert((dr.get(0), dr.get(1)), (dr.get(2), dr.get(3)));
        }
    }

    // Resolve recipients, in-app notifications, and pending HTTP sends in memory
    struct EventPlan {
        event_id: i64,
        recip_count: usize,
        pending_sends: usize,
        any_failed: bool,
        any_retry: bool,
        any_sent: bool,
        min_retry_backoff_mins: Option<i32>,
    }
    struct SendTask {
        ev_idx: usize,
        event_id: i64,
        channel_id: i64,
        prev_attempts: i32,
        webhook: String,
        secret: String,
        title: String,
        body: String,
        mobiles: Vec<String>,
    }

    let mut skipped_ids: Vec<i64> = Vec::new();
    let mut inapp_eids: Vec<i64> = Vec::new();
    let mut inapp_uids: Vec<i64> = Vec::new();
    let mut inapp_titles: Vec<String> = Vec::new();
    let mut inapp_bodies: Vec<String> = Vec::new();
    let mut inapp_urls: Vec<String> = Vec::new();
    let mut plans: Vec<EventPlan> = Vec::with_capacity(count);
    let mut raw_sends: Vec<(usize, i64, i64, i32, String, String, String, String, HashSet<i64>)> = Vec::new();
    let mut all_mention_uids: Vec<i64> = Vec::new();

    for (event_id, event_type, payload) in claimed_ids {
        let ledger_type = payload.get("ledgerType").and_then(|v| v.as_str()).unwrap_or("");
        let warehouse = payload.get("warehouse").and_then(|v| v.as_str()).unwrap_or("");
        let region_id = payload.get("regionId").and_then(|v| v.as_i64()).unwrap_or(0);
        let creator_uid = payload.get("creatorUserId").and_then(|v| v.as_i64()).unwrap_or(0);

        let rules = match_rules_mem(&all_rules, &event_type, ledger_type, warehouse, region_id);
        let is_reject_or_result = matches!(event_type.as_str(), "request_rejected" | "issue_processed");
        if rules.is_empty() && !is_reject_or_result {
            skipped_ids.push(event_id);
            continue;
        }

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
                    rule_recips.extend_from_slice(&default_mgrs);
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
            render_template_mem(tpl_map.get(&event_type), &event_type, &payload, &public_base);
        let recip_count = recipients.len();
        for uid in recipients {
            inapp_eids.push(event_id);
            inapp_uids.push(uid);
            inapp_titles.push(title.clone());
            inapp_bodies.push(body.clone());
            inapp_urls.push(target_url.clone());
        }

        let ev_idx = plans.len();
        let mut pending_sends = 0usize;
        for (cid, mention_uids) in channel_mentions {
            let (st_opt, prev_attempts) = delivery_map
                .get(&(event_id, cid))
                .map(|(s, a)| (s.as_str(), *a))
                .unwrap_or(("", 0));
            if matches!(st_opt, "sent" | "failed") {
                continue;
            }
            if let Some((webhook, secret)) = ch_map.get(&cid) {
                for &mu in &mention_uids {
                    all_mention_uids.push(mu);
                }
                raw_sends.push((
                    ev_idx,
                    event_id,
                    cid,
                    prev_attempts,
                    webhook.clone(),
                    secret.clone(),
                    title.clone(),
                    body.clone(),
                    mention_uids,
                ));
                pending_sends += 1;
            }
        }
        plans.push(EventPlan {
            event_id,
            recip_count,
            pending_sends,
            any_failed: false,
            any_retry: false,
            any_sent: recip_count > 0,
            min_retry_backoff_mins: None,
        });
    }

    let mut mobile_map: HashMap<i64, String> = HashMap::new();
    if !all_mention_uids.is_empty() {
        all_mention_uids.sort_unstable();
        all_mention_uids.dedup();
        let mrows = conn
            .query_c(
                "SELECT user_id, mobile FROM notification_dingtalk_mentions WHERE user_id = ANY($1) AND mobile <> ''",
                &[&all_mention_uids],
            )
            .await?;
        for mr in mrows {
            mobile_map.insert(mr.get(0), mr.get(1));
        }
    }

    if !inapp_eids.is_empty() {
        conn.execute_c(
            "INSERT INTO in_app_notifications (event_id, user_id, title, body, target_url) \
             SELECT u.eid, u.uid, u.title, u.body, u.url \
             FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[]) \
                  AS u(eid, uid, title, body, url) \
             ON CONFLICT (event_id, user_id) DO NOTHING",
            &[&inapp_eids, &inapp_uids, &inapp_titles, &inapp_bodies, &inapp_urls],
        )
        .await?;
    }
    if !skipped_ids.is_empty() {
        conn.execute_c(
            "UPDATE notification_events SET status = 'skipped', status_reason = '未命中启用规则', processing_token = NULL, updated_at = now() WHERE id = ANY($1)",
            &[&skipped_ids],
        )
        .await?;
    }
    // Release DB connection BEFORE any external HTTP call
    drop(conn);

    // Stage 2: Bounded 8-way concurrent DingTalk HTTP dispatch
    let tasks: Vec<SendTask> = raw_sends
        .into_iter()
        .map(|(ev_idx, event_id, channel_id, prev_attempts, webhook, secret, title, body, mention_uids)| {
            let mobiles: Vec<String> = mention_uids
                .into_iter()
                .filter_map(|uid| mobile_map.get(&uid).cloned())
                .collect();
            SendTask {
                ev_idx,
                event_id,
                channel_id,
                prev_attempts,
                webhook,
                secret,
                title,
                body,
                mobiles,
            }
        })
        .collect();

    let mut del_eids: Vec<i64> = Vec::with_capacity(tasks.len());
    let mut del_cids: Vec<i64> = Vec::with_capacity(tasks.len());
    let mut del_status: Vec<&'static str> = Vec::with_capacity(tasks.len());
    let mut del_attempts: Vec<i32> = Vec::with_capacity(tasks.len());
    let mut del_resp: Vec<String> = Vec::with_capacity(tasks.len());
    let mut del_err: Vec<String> = Vec::with_capacity(tasks.len());
    let mut del_backoff: Vec<i32> = Vec::with_capacity(tasks.len());

    if !tasks.is_empty() {
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
        let mut set = tokio::task::JoinSet::new();
        for t in tasks {
            let http = state.http.clone();
            let permit = sem.clone();
            set.spawn(async move {
                let _p = permit.acquire_owned().await;
                let res = send_dingtalk_markdown(&http, &t.webhook, &t.secret, &t.title, &t.body, &t.mobiles).await;
                (t.ev_idx, t.event_id, t.channel_id, t.prev_attempts, res)
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((ev_idx, event_id, cid, prev_attempts, res)) = joined {
                let next_attempts = prev_attempts + 1;
                match res {
                    Ok(msg) => {
                        plans[ev_idx].any_sent = true;
                        del_eids.push(event_id);
                        del_cids.push(cid);
                        del_status.push("sent");
                        del_attempts.push(next_attempts);
                        del_resp.push(msg);
                        del_err.push(String::new());
                        del_backoff.push(0);
                    }
                    Err(msg) => {
                        let backoff_mins = if next_attempts == 1 { 1 } else { 5 };
                        let status = if next_attempts >= MAX_ATTEMPTS {
                            plans[ev_idx].any_failed = true;
                            "failed"
                        } else {
                            plans[ev_idx].any_retry = true;
                            plans[ev_idx].min_retry_backoff_mins = Some(
                                plans[ev_idx]
                                    .min_retry_backoff_mins
                                    .map_or(backoff_mins, |cur| cur.min(backoff_mins)),
                            );
                            "pending"
                        };
                        del_eids.push(event_id);
                        del_cids.push(cid);
                        del_status.push(status);
                        del_attempts.push(next_attempts);
                        del_resp.push(String::new());
                        del_err.push(msg);
                        del_backoff.push(backoff_mins);
                    }
                }
            }
        }
    }

    // Stage 3: Single DB checkout for bulk delivery & event status writeback
    let mut fin_ids: Vec<i64> = Vec::with_capacity(plans.len());
    let mut fin_status: Vec<&'static str> = Vec::with_capacity(plans.len());
    let mut fin_reason: Vec<&'static str> = Vec::with_capacity(plans.len());
    let mut fin_delay: Vec<&'static str> = Vec::with_capacity(plans.len());
    for p in plans {
        let _ = (p.recip_count, p.pending_sends);
        let final_status = if p.any_retry {
            "retry"
        } else if p.any_failed && p.any_sent {
            "partial"
        } else if p.any_failed {
            "failed"
        } else if p.any_sent {
            "sent"
        } else {
            "skipped"
        };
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
        let next_delay = if final_status == "retry" {
            if p.min_retry_backoff_mins.unwrap_or(1) >= 5 {
                "5 minutes"
            } else {
                "1 minute"
            }
        } else {
            "0 seconds"
        };
        fin_ids.push(p.event_id);
        fin_status.push(final_status);
        fin_reason.push(reason);
        fin_delay.push(next_delay);
    }

    if !del_eids.is_empty() || !fin_ids.is_empty() {
        let conn = state.db.get().await?;
        if !del_eids.is_empty() {
            conn.execute_c(
                "INSERT INTO notification_deliveries (event_id, channel_id, status, attempts, response_summary, last_error, next_attempt_at, sent_at, updated_at) \
                 SELECT u.eid, u.cid, u.st, u.att, u.resp, u.err, \
                        CASE WHEN u.st = 'sent' THEN now() ELSE now() + (u.backoff::text || ' minutes')::interval END, \
                        CASE WHEN u.st = 'sent' THEN now() ELSE NULL END, \
                        now() \
                 FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::int[], $5::text[], $6::text[], $7::int[]) \
                      AS u(eid, cid, st, att, resp, err, backoff) \
                 ON CONFLICT (event_id, channel_id) DO UPDATE SET \
                     status = EXCLUDED.status, \
                     attempts = EXCLUDED.attempts, \
                     response_summary = CASE WHEN EXCLUDED.status = 'sent' THEN EXCLUDED.response_summary ELSE notification_deliveries.response_summary END, \
                     last_error = EXCLUDED.last_error, \
                     next_attempt_at = CASE WHEN EXCLUDED.status = 'sent' THEN notification_deliveries.next_attempt_at ELSE EXCLUDED.next_attempt_at END, \
                     sent_at = CASE WHEN EXCLUDED.status = 'sent' THEN now() ELSE notification_deliveries.sent_at END, \
                     updated_at = now()",
                &[&del_eids, &del_cids, &del_status, &del_attempts, &del_resp, &del_err, &del_backoff],
            )
            .await?;
        }
        if !fin_ids.is_empty() {
            conn.execute_c(
                "UPDATE notification_events e \
                 SET status = u.st::varchar, \
                     status_reason = u.reason, \
                     processing_token = NULL, \
                     processing_failures = CASE WHEN u.st IN ('retry', 'failed') THEN e.processing_failures + 1 ELSE e.processing_failures END, \
                     next_attempt_at = now() + u.delay::interval, \
                     updated_at = now() \
                 FROM UNNEST($1::bigint[], $2::text[], $3::text[], $4::text[]) AS u(id, st, reason, delay) \
                 WHERE e.id = u.id",
                &[&fin_ids, &fin_status, &fin_reason, &fin_delay],
            )
            .await?;
        }
    }
    Ok(count)
}

fn require_manage_notifications(auth: &AuthUser) -> Result<(), AppError> {
    if auth.is_admin() || auth.has_any_permi(&["manage:notifications"]) {
        Ok(())
    } else {
        Err(AppError::forbidden("无权管理通知中心配置"))
    }
}

/// GET /notifications/summary
pub async fn summary(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    let mut counts = json!({ "pending": 0, "retry": 0, "sent": 0, "partial": 0, "failed": 0, "skipped": 0 });
    for r in conn.query_c("SELECT status, count(*) FROM notification_events GROUP BY status", &[]).await? {
        let st: String = r.get(0);
        let c: i64 = r.get(1);
        counts[st] = json!(c);
    }
    let channels: i64 = conn.query_one_c("SELECT count(*) FROM notification_channels", &[]).await?.get(0);
    let rules: i64 = conn.query_one_c("SELECT count(*) FROM notification_rules", &[]).await?.get(0);
    let public_base_url: String = conn
        .query_opt_c("SELECT COALESCE(public_base_url, '') FROM notification_settings WHERE id = 1", &[])
        .await?
        .map(|r| r.get(0))
        .unwrap_or_default();
    Ok(ajax_ok(json!({ "counts": counts, "channels": channels, "rules": rules, "publicBaseUrl": public_base_url })))
}

/// PUT /notifications/link-settings
pub async fn save_link_settings(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let url = body.get("publicBaseUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let conn = state.db.get().await?;
    conn.execute_c("UPDATE notification_settings SET public_base_url = $1, updated_at = now() WHERE id = 1", &[&url]).await?;
    Ok(ajax_ok(json!({ "publicBaseUrl": url })))
}

/// GET/POST /notifications/channels
pub async fn list_channels(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, name, channel_type, (webhook_url <> '') AS configured, (secret <> '') AS has_secret, is_active, updated_at::text
             FROM notification_channels ORDER BY id ASC",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "channelType": r.get::<_, String>(2),
                "configured": r.get::<_, bool>(3),
                "hasSecret": r.get::<_, bool>(4),
                "isActive": r.get::<_, bool>(5),
                "updatedAt": r.get::<_, String>(6),
            })
        })
        .collect();
    Ok(ajax_ok(json!(items)))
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
    let webhook = validate_webhook_url(&webhook)?;
    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO notification_channels (name, channel_type, webhook_url, secret, is_active) VALUES ($1, 'dingtalk_robot', $2, $3, $4) RETURNING id",
            &[&name, &webhook, &secret, &is_active],
        )
        .await?
        .get(0);
    Ok(ajax_ok(json!({ "id": id })))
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
    let webhook = if webhook.is_empty() {
        String::new()
    } else {
        validate_webhook_url(&webhook)?
    };
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE notification_channels
         SET name = $2, is_active = $3,
             webhook_url = CASE WHEN $4 <> '' THEN $4 ELSE webhook_url END,
             secret = CASE WHEN $5 <> '' THEN $5 ELSE secret END,
             updated_at = now()
         WHERE id = $1",
        &[&id, &name, &is_active, &webhook, &secret],
    )
    .await?;
    Ok(ajax_ok(json!({ "id": id })))
}

pub async fn delete_channel(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM notification_channels WHERE id = $1", &[&id]).await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn test_channel_by_id(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    let r = conn
        .query_opt_c("SELECT name, webhook_url, secret FROM notification_channels WHERE id = $1", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("通知渠道不存在"))?;
    let name: String = r.get(0);
    let webhook: String = r.get(1);
    let secret: String = r.get(2);
    drop(conn);
    if webhook.trim().is_empty() {
        return Err(AppError::bad("Webhook 地址为空"));
    }
    let webhook = validate_webhook_url(&webhook)?;
    send_dingtalk_markdown(
        &state.http,
        &webhook,
        &secret,
        "LabOS 物资管理渠道测试",
        &format!("### LabOS 通知中心渠道测试\n- 渠道：**{name}**\n- 状态：连接正常"),
        &[],
    )
    .await
    .map_err(AppError::bad)?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET/POST /notifications/rules
pub async fn list_rules(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT r.id, r.name, r.event_type, r.warehouse_scope, r.region_id, r.channel_id,
                    COALESCE(c.name, ''), r.recipient_user_ids, r.dingtalk_mention_user_ids,
                    r.dingtalk_follow_recipients, r.is_default, r.is_active
             FROM notification_rules r
             LEFT JOIN notification_channels c ON c.id = r.channel_id
             ORDER BY r.is_default ASC, r.id ASC",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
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
        })
        .collect();
    Ok(ajax_ok(json!(items)))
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
    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO notification_rules (name, event_type, warehouse_scope, region_id, channel_id, recipient_user_ids, dingtalk_mention_user_ids, dingtalk_follow_recipients, is_default, is_active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
            &[&name, &event_type, &warehouse_scope, &region_id, &channel_id, &recips, &mentions, &follow, &is_default, &is_active],
        )
        .await?
        .get(0);
    Ok(ajax_ok(json!({ "id": id })))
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
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE notification_rules
         SET name = $2, event_type = $3, warehouse_scope = $4, region_id = $5, channel_id = $6,
             recipient_user_ids = $7, dingtalk_mention_user_ids = $8, dingtalk_follow_recipients = $9,
             is_default = $10, is_active = $11, updated_at = now()
         WHERE id = $1",
        &[&id, &name, &event_type, &warehouse_scope, &region_id, &channel_id, &recips, &mentions, &follow, &is_default, &is_active],
    )
    .await?;
    Ok(ajax_ok(json!({ "id": id })))
}

pub async fn delete_rule(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM notification_rules WHERE id = $1", &[&id]).await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /notifications/business-templates
pub async fn list_templates(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT event_key, name, title, footer, field_config_json, is_active FROM notification_templates ORDER BY event_key ASC",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "eventKey": r.get::<_, String>(0),
                "name": r.get::<_, String>(1),
                "title": r.get::<_, String>(2),
                "footer": r.get::<_, String>(3),
                "fieldConfig": r.get::<_, Value>(4),
                "isActive": r.get::<_, bool>(5),
            })
        })
        .collect();
    Ok(ajax_ok(json!(items)))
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
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE notification_templates SET title = $2, footer = $3, field_config_json = $4, is_active = $5, updated_at = now() WHERE event_key = $1",
        &[&key, &title, &footer, &fields, &is_active],
    )
    .await?;
    Ok(ajax_ok(json!({ "eventKey": key })))
}

/// GET /notifications/recipients & /notifications/dingtalk-contacts
pub async fn list_recipients(State(state): State<AppState>, auth: AuthUser) -> Result<Response, AppError> {
    require_manage_notifications(&auth)?;
    if let Some(cached) = state.read_cache.get_recipients() {
        return Ok(json_bytes_response(cached));
    }
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT u.user_id, u.user_name, u.nick_name, COALESCE(m.mobile, ''), COALESCE(m.dingtalk_user_id, '')
             FROM sys_user u
             LEFT JOIN notification_dingtalk_mentions m ON m.user_id = u.user_id
             WHERE u.status = '0' AND u.del_flag = '0'
             ORDER BY u.user_id ASC",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "userId": r.get::<_, i64>(0),
                "userName": r.get::<_, String>(1),
                "nickName": r.get::<_, String>(2),
                "mobile": r.get::<_, String>(3),
                "dingtalkUserId": r.get::<_, String>(4),
            })
        })
        .collect();
    let payload = json!({ "code": 200, "msg": "操作成功", "data": items });
    let bytes = Bytes::from(serde_json::to_vec(&payload).map_err(AppError::internal)?);
    state.read_cache.put_recipients(bytes.clone());
    Ok(json_bytes_response(bytes))
}

pub async fn save_dingtalk_contacts(State(state): State<AppState>, auth: AuthUser, Json(body): Json<Value>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut uid_map: HashMap<i64, (String, String)> = HashMap::new();
    for item in items {
        let uid = item.get("userId").and_then(|v| v.as_i64()).unwrap_or(0);
        if uid <= 0 {
            continue;
        }
        let mobile = item.get("mobile").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let d_uid = item.get("dingtalkUserId").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        uid_map.insert(uid, (mobile, d_uid));
    }
    if !uid_map.is_empty() {
        let mut uids: Vec<i64> = Vec::with_capacity(uid_map.len());
        let mut mobiles: Vec<String> = Vec::with_capacity(uid_map.len());
        let mut d_uids: Vec<String> = Vec::with_capacity(uid_map.len());
        for (uid, (m, d)) in uid_map {
            uids.push(uid);
            mobiles.push(m);
            d_uids.push(d);
        }
        let conn = state.db.get().await?;
        conn.execute_c(
            "INSERT INTO notification_dingtalk_mentions (user_id, mobile, dingtalk_user_id, updated_at) \
             SELECT u.uid, u.mobile, u.duid, now() \
             FROM UNNEST($1::bigint[], $2::text[], $3::text[]) AS u(uid, mobile, duid) \
             ON CONFLICT (user_id) DO UPDATE SET mobile = EXCLUDED.mobile, dingtalk_user_id = EXCLUDED.dingtalk_user_id, updated_at = now()",
            &[&uids, &mobiles, &d_uids],
        )
        .await?;
    }
    state.read_cache.invalidate_recipients();
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /notifications/events
pub async fn list_events(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let status = q.get("status").cloned().unwrap_or_default();
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c(
            "SELECT count(*) FROM notification_events WHERE ($1 = '' OR status = $1)",
            &[&status],
        )
        .await?
        .get(0);
    let rows = conn
        .query_c(
            "SELECT id, event_type, resource_type, resource_id, dedupe_key, status, processing_failures, status_reason, created_at::text, updated_at::text
             FROM notification_events
             WHERE ($1 = '' OR status = $1)
             ORDER BY id DESC LIMIT $2 OFFSET $3",
            &[&status, &page_size, &offset],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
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
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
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
    let conn = state.db.get().await?;
    let updated = conn
        .execute_c(
            "UPDATE notification_events SET status = 'retry', next_attempt_at = now(), status_reason = $2, updated_at = now()
             WHERE id = $1 AND status IN ('failed', 'partial', 'skipped')",
            &[&id, &reason],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::bad("仅 failed / partial / skipped 状态事件支持补发"));
    }
    conn.execute_c(
        "UPDATE notification_deliveries SET status = 'pending', attempts = 0, next_attempt_at = now() WHERE event_id = $1 AND status <> 'sent'",
        &[&id],
    )
    .await?;
    conn.execute_c(
        "INSERT INTO notification_retry_audit (event_id, operator_id, operator_name, reason) VALUES ($1, $2, $3, $4)",
        &[&id, &uid, &uname, &reason],
    )
    .await?;
    drop(conn);
    let processed = process_pending(&state, 20).await?;
    Ok(ajax_ok(json!({ "ok": true, "processed": processed })))
}

/// POST /notifications/process
pub async fn process_now(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let processed = process_pending(&state, 50).await?;
    Ok(ajax_ok(json!({ "processed": processed })))
}

/// GET /notifications/deliveries/page
pub async fn list_deliveries(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    require_manage_notifications(&auth)?;
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let conn = state.db.get().await?;
    let total: i64 = conn.query_one_c("SELECT count(*) FROM notification_deliveries", &[]).await?.get(0);
    let rows = conn
        .query_c(
            "SELECT d.id, d.event_id, e.event_type, c.name, d.status, d.attempts, d.response_summary, d.last_error, COALESCE(d.sent_at::text, ''), d.updated_at::text
             FROM notification_deliveries d
             JOIN notification_events e ON e.id = d.event_id
             JOIN notification_channels c ON c.id = d.channel_id
             ORDER BY d.id DESC LIMIT $1 OFFSET $2",
            &[&page_size, &offset],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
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
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

/// GET /notifications/inbox/page
pub async fn inbox_page(State(state): State<AppState>, auth: AuthUser, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "permissions:read"])?;
    let uid = auth.user_id();
    let unread_only = q.get("unreadOnly").map(|v| v == "true" || v == "1").unwrap_or(false);
    let keyword = q.get("q").cloned().unwrap_or_default().trim().to_string();
    let page = q.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let page_size = q.get("pageSize").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let conn = state.db.get().await?;
    let (total, rows) = if keyword.is_empty() {
        let total: i64 = if unread_only {
            conn.query_one_c(
                "SELECT count(*) FROM in_app_notifications WHERE user_id = $1 AND is_read = false",
                &[&uid],
            )
            .await?
            .get(0)
        } else {
            conn.query_one_c(
                "SELECT count(*) FROM in_app_notifications WHERE user_id = $1",
                &[&uid],
            )
            .await?
            .get(0)
        };
        let rows = if unread_only {
            conn.query_c(
                "SELECT id, event_id, title, body, target_url, is_read, created_at::text
                 FROM in_app_notifications
                 WHERE user_id = $1 AND is_read = false
                 ORDER BY id DESC LIMIT $2 OFFSET $3",
                &[&uid, &page_size, &offset],
            )
            .await?
        } else {
            conn.query_c(
                "SELECT id, event_id, title, body, target_url, is_read, created_at::text
                 FROM in_app_notifications
                 WHERE user_id = $1
                 ORDER BY is_read ASC, id DESC LIMIT $2 OFFSET $3",
                &[&uid, &page_size, &offset],
            )
            .await?
        };
        (total, rows)
    } else {
        let kw_like = crate::handlers::materials::like_contains_lower(&keyword);
        let total: i64 = conn
            .query_one_c(
                "SELECT count(*) FROM in_app_notifications
                 WHERE user_id = $1 AND (NOT $2 OR is_read = false)
                   AND lower(title || ' ' || body) LIKE $3 ESCAPE '\\'
                   AND (lower(title) LIKE $3 ESCAPE '\\' OR lower(body) LIKE $3 ESCAPE '\\')",
                &[&uid, &unread_only, &kw_like],
            )
            .await?
            .get(0);
        let rows = conn
            .query_c(
                "SELECT id, event_id, title, body, target_url, is_read, created_at::text
                 FROM in_app_notifications
                 WHERE user_id = $1 AND (NOT $2 OR is_read = false)
                   AND lower(title || ' ' || body) LIKE $3 ESCAPE '\\'
                   AND (lower(title) LIKE $3 ESCAPE '\\' OR lower(body) LIKE $3 ESCAPE '\\')
                 ORDER BY is_read ASC, id DESC LIMIT $4 OFFSET $5",
                &[&uid, &unread_only, &kw_like, &page_size, &offset],
            )
            .await?;
        (total, rows)
    };
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "eventId": r.get::<_, i64>(1),
                "title": r.get::<_, String>(2),
                "body": r.get::<_, String>(3),
                "targetUrl": r.get::<_, String>(4),
                "isRead": r.get::<_, bool>(5),
                "createdAt": r.get::<_, String>(6),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

/// GET /notifications/inbox/unread-count
pub async fn inbox_unread_count(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "permissions:read"])?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let count: i64 = conn
        .query_one_c(
            "SELECT count(*) FROM in_app_notifications WHERE user_id = $1 AND is_read = false",
            &[&uid],
        )
        .await?
        .get(0);
    Ok(ajax_ok(json!({ "count": count })))
}

/// PUT /notifications/inbox/:id/read
pub async fn inbox_mark_read(State(state): State<AppState>, auth: AuthUser, Path(id): Path<i64>) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "permissions:read"])?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE in_app_notifications SET is_read = true, read_at = now() WHERE id = $1 AND user_id = $2",
        &[&id, &uid],
    )
    .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// PUT /notifications/inbox/read-all
pub async fn inbox_read_all(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "permissions:read"])?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE in_app_notifications SET is_read = true, read_at = now() WHERE user_id = $1 AND is_read = false",
        &[&uid],
    )
    .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}
