use crate::auth::AuthUser;
use crate::config::AppConfig;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::{like_contains_lower, parse_page_params, require_positive_id};
use crate::state::AppState;
use axum::{
    extract::{Multipart, Path, Query, State},
    response::IntoResponse,
    Json,
};
use calamine::{open_workbook_auto_from_rs, DataType, Reader};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::time::{Duration, Instant};

// ============================================================================
// Standard option metadata (UI display constants only; NOT DB seed rows)
// ============================================================================

const PHYSICAL_STATES: &[(&str, &str)] = &[
    ("liquid", "液体"),
    ("solid", "固体"),
    ("gas", "气体"),
    ("any", "不限"),
];

const NODE_KINDS: &[(&str, &str)] = &[
    ("unspecified", "未分类"),
    ("room", "房间"),
    ("cabinet", "试剂柜"),
    ("shelf", "层位"),
    ("zone", "分区/格位"),
];

const HAZARD_TAGS: &[(&str, &str)] = &[
    ("flammable", "易燃"),
    ("corrosive_acid", "酸性腐蚀"),
    ("corrosive_base", "碱性腐蚀"),
    ("oxidizer", "氧化性"),
    ("reducer", "还原性"),
    ("water_reactive", "遇湿危险/活泼金属"),
    ("toxic", "有毒"),
    ("highly_toxic", "高毒/剧毒"),
    ("carcinogen", "致癌/致畸/致突变"),
    ("explosive_precursor", "易制爆"),
    ("precursor_drug", "易制毒"),
    ("compressed_gas", "压缩气体"),
    ("volatile_irritant", "挥发刺激"),
    ("sublimable", "易升华/防串味"),
    ("indicator", "指示剂/染色剂"),
    ("desiccant", "干燥剂"),
    ("inert", "低危惰性"),
    ("unknown", "未知待核查"),
];

const CONTROLLED_TAGS: &[(&str, &str)] = &[
    ("explosive_precursor", "易制爆"),
    ("highly_toxic", "剧毒/高毒"),
    ("precursor_drug", "易制毒"),
    ("regulated_other", "其他管控"),
];

const STORAGE_FLAGS: &[(&str, &str)] = &[
    ("light_sensitive", "避光"),
    ("moisture_sensitive", "防潮干燥"),
    ("secondary_tray", "防漏托盘"),
    ("sealed_box", "独立密封盒"),
    ("locked_dual", "双人双锁"),
    ("heavy_bottom", "重物底层"),
    ("ventilated", "通风"),
    ("cold_storage", "低温冷存"),
    ("quarantine", "隔离暂存"),
];

fn valid_hazard_set() -> HashSet<&'static str> {
    HAZARD_TAGS.iter().map(|(k, _)| *k).collect()
}

fn valid_controlled_set() -> HashSet<&'static str> {
    CONTROLLED_TAGS.iter().map(|(k, _)| *k).collect()
}

fn valid_flag_set() -> HashSet<&'static str> {
    STORAGE_FLAGS.iter().map(|(k, _)| *k).collect()
}

fn hazard_label(code: &str) -> &str {
    HAZARD_TAGS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, l)| *l)
        .unwrap_or(code)
}

fn controlled_label(code: &str) -> &str {
    CONTROLLED_TAGS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, l)| *l)
        .unwrap_or(code)
}

fn flag_label(code: &str) -> &str {
    STORAGE_FLAGS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, l)| *l)
        .unwrap_or(code)
}

fn state_label(code: &str) -> &str {
    match code {
        "unknown" => "未知",
        _ => PHYSICAL_STATES
            .iter()
            .find(|(k, _)| *k == code)
            .map(|(_, l)| *l)
            .unwrap_or(code),
    }
}

fn node_kind_label(code: &str) -> &str {
    NODE_KINDS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, l)| *l)
        .unwrap_or(code)
}

fn severity_label(code: &str) -> &str {
    match code {
        "block" => "推荐剔除",
        "warn" => "黄色提醒",
        _ => code,
    }
}

fn source_label(code: &str) -> &str {
    match code {
        "manual" => "手动录入",
        "import" => "Excel导入",
        "dict" | "chemical_dict" => "本地字典",
        "material_attr" => "物资主档",
        "spec_rule" => "规格推断",
        "ai_assisted" => "AI辅助",
        "ai_confirmed" => "AI确认",
        "database" => "数据库配置",
        "environment" => "环境变量",
        "unconfigured" => "未配置",
        "unknown" => "未知",
        _ => code,
    }
}

fn confidence_label(code: &str) -> &str {
    match code {
        "high" => "高置信",
        "medium" => "中置信",
        "low" => "参考",
        _ => code,
    }
}

fn ai_status_label(code: &str) -> &str {
    match code {
        "ok" => "已识别",
        "skipped" => "未触发",
        "degraded" => "已回落本地",
        "disabled" => "未启用",
        _ => code,
    }
}

fn canonical_hazard_code(raw: &str) -> Option<&'static str> {
    let t = raw.trim();
    if let Some((k, _)) = HAZARD_TAGS.iter().find(|(k, l)| *k == t || *l == t) {
        return Some(*k);
    }
    match t {
        "致癌/致畸/CMR" | "致癌" | "致畸" | "致突变" | "CMR" => Some("carcinogen"),
        "强酸" | "酸性" | "酸" => Some("corrosive_acid"),
        "强碱" | "碱性" | "碱" => Some("corrosive_base"),
        "氧化剂" => Some("oxidizer"),
        "还原剂" => Some("reducer"),
        "遇湿危险" | "活泼金属" | "遇水放热" => Some("water_reactive"),
        "高毒" | "剧毒" => Some("highly_toxic"),
        "易升华" | "防串味" => Some("sublimable"),
        "挥发" | "刺激" | "易挥发" => Some("volatile_irritant"),
        "指示剂" | "染色剂" => Some("indicator"),
        "惰性" | "低危" | "普通" => Some("inert"),
        "未知" | "待核查" => Some("unknown"),
        _ => None,
    }
}

fn canonical_controlled_code(raw: &str) -> Option<&'static str> {
    let t = raw.trim();
    if let Some((k, _)) = CONTROLLED_TAGS.iter().find(|(k, l)| *k == t || *l == t) {
        return Some(*k);
    }
    match t {
        "高毒/剧毒" | "剧毒" | "高毒" => Some("highly_toxic"),
        "其他" | "管控" => Some("regulated_other"),
        _ => None,
    }
}

fn canonical_flag_code(raw: &str) -> Option<&'static str> {
    let t = raw.trim();
    if let Some((k, _)) = STORAGE_FLAGS.iter().find(|(k, l)| *k == t || *l == t) {
        return Some(*k);
    }
    match t {
        "PP防漏托盘" | "pp防漏托盘" | "耐腐防漏托盘" | "防漏" | "托盘" => Some("secondary_tray"),
        "防潮" | "干燥" | "避潮" => Some("moisture_sensitive"),
        "密封" | "密封盒" => Some("sealed_box"),
        "双锁" | "双人锁" | "专柜双锁" => Some("locked_dual"),
        "重物" | "底层" => Some("heavy_bottom"),
        "低温" | "冷藏" | "冷冻" | "冷存" => Some("cold_storage"),
        "暂存" | "隔离" => Some("quarantine"),
        "避光保存" => Some("light_sensitive"),
        _ => None,
    }
}

fn labels_json_vec(arr: &Value, label_fn: fn(&str) -> &str) -> Value {
    let items: Vec<Value> = json_str_vec(arr)
        .into_iter()
        .map(|c| json!({ "code": c, "label": label_fn(&c) }))
        .collect();
    Value::Array(items)
}

fn sanitize_code_list(v: Option<&Value>, mapper: fn(&str) -> Option<&'static str>, max_len: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(Value::Array(arr)) = v {
        for item in arr {
            if let Some(s) = item.as_str() {
                if let Some(code) = mapper(s) {
                    if seen.insert(code) {
                        out.push(code.to_string());
                        if out.len() >= max_len {
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

fn sanitize_string_list(v: Option<&Value>, allowed: Option<&HashSet<&str>>, max_len: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(Value::Array(arr)) = v {
        for item in arr {
            if let Some(s) = item.as_str() {
                let t = s.trim();
                if t.is_empty() || t.chars().count() > 60 {
                    continue;
                }
                if let Some(allow) = allowed {
                    if !allow.contains(t) {
                        continue;
                    }
                }
                if seen.insert(t.to_string()) {
                    out.push(t.to_string());
                    if out.len() >= max_len {
                        break;
                    }
                }
            }
        }
    }
    out
}

fn json_str_vec(v: &Value) -> Vec<String> {
    match v {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_opt_f64(v: Option<&Value>) -> Result<Option<f64>, AppError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|f| f.is_finite())
            .map(Some)
            .ok_or_else(|| AppError::bad("数值无效")),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else {
                t.parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .map(Some)
                    .ok_or_else(|| AppError::bad("数值格式无效"))
            }
        }
        _ => Err(AppError::bad("数值格式无效")),
    }
}

fn normalize_location_path(raw: &str) -> String {
    raw.split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
        .to_lowercase()
}

fn validate_physical_state(raw: &str, allow_any: bool) -> Result<String, AppError> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(if allow_any { "any".into() } else { "unknown".into() });
    }
    let mapped = match s {
        "liquid" | "液" | "液体" => "liquid",
        "solid" | "固" | "固体" => "solid",
        "gas" | "气" | "气体" => "gas",
        "any" | "不限" => "any",
        "unknown" | "未知" => "unknown",
        _ => return Err(AppError::bad("物态无效，请填写液体、固体、气体或不限")),
    };
    let ok = match mapped {
        "liquid" | "solid" | "gas" => true,
        "any" => allow_any,
        "unknown" => !allow_any,
        _ => false,
    };
    if !ok {
        return Err(AppError::bad("物态无效"));
    }
    Ok(mapped.to_string())
}

fn validate_node_kind(raw: &str) -> Result<String, AppError> {
    let s = raw.trim();
    let v = match s {
        "" | "unspecified" | "未分类" => "unspecified",
        "room" | "房间" => "room",
        "cabinet" | "试剂柜" | "柜" => "cabinet",
        "shelf" | "层位" | "层" => "shelf",
        "zone" | "分区/格位" | "分区" | "格位" => "zone",
        _ => return Err(AppError::bad("库位节点类型无效")),
    };
    Ok(v.to_string())
}

fn validate_http_url(raw: &str, field: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AppError::bad(format!("{field} 须以 http:// 或 https:// 开头")));
    }
    let rest = trimmed.split_once("://").map(|x| x.1).unwrap_or("");
    let host_part = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_part.is_empty()
        || rest.contains('#')
        || rest.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(AppError::bad(format!("{field} 格式无效")));
    }
    let host_only = host_part.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host_only == "169.254.169.254" || host_only == "metadata.google.internal" {
        return Err(AppError::bad(format!("{field} 不允许指向云元数据地址")));
    }
    Ok(trimmed)
}

fn mask_secret(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "••••".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••••••{tail}")
}

fn is_unique_violation(e: &tokio_postgres::Error) -> bool {
    e.as_db_error()
        .map(|d| d.code().code() == "23505")
        .unwrap_or(false)
}

fn sorted_pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Optional helper called by `arrivals.rs` / `stock.rs` to silently resolve an exact enabled
/// `lab_storage_place` path without rejecting free-text locations.
pub async fn resolve_place_id_by_path<C: PgCached + Sync>(conn: &C, location: &str) -> Option<i64> {
    let norm = normalize_location_path(location);
    if norm.is_empty() {
        return None;
    }
    let rows = conn
        .query_c("SELECT id, name, parent_id, active FROM lab_storage_place", &[])
        .await
        .ok()?;
    let mut by_id: HashMap<i64, (String, Option<i64>, bool)> = HashMap::with_capacity(rows.len());
    for r in rows {
        by_id.insert(r.get(0), (r.get(1), r.get(2), r.get(3)));
    }
    let mut matched: Option<i64> = None;
    for (&id, (name, parent_id, active)) in &by_id {
        if !*active {
            continue;
        }
        let mut parts = vec![name.as_str()];
        let mut cur = *parent_id;
        let mut depth = 0;
        let mut effective = true;
        while let Some(pid) = cur {
            depth += 1;
            if depth > 16 {
                break;
            }
            if let Some((pname, pparent, pactive)) = by_id.get(&pid) {
                if !*pactive {
                    effective = false;
                }
                parts.push(pname.as_str());
                cur = *pparent;
            } else {
                break;
            }
        }
        if !effective {
            continue;
        }
        parts.reverse();
        if normalize_location_path(&parts.join(" / ")) == norm {
            if matched.is_some() {
                return None; // ambiguous
            }
            matched = Some(id);
        }
    }
    matched
}

// ============================================================================
// AI config (mirrors handlers/sso.rs pattern: DB primary + env fallback)
// ============================================================================

#[derive(Clone, Debug)]
pub struct EffectiveAiConfig {
    pub enabled: bool,
    pub primary_label: String,
    pub primary_base_url: String,
    pub primary_model: String,
    pub primary_api_key: String,
    pub fallback_enabled: bool,
    pub fallback_label: String,
    pub fallback_base_url: String,
    pub fallback_model: String,
    pub fallback_api_key: String,
    pub timeout_ms: i32,
    pub source: &'static str,
    pub updated_by: String,
    pub updated_at: String,
}

pub async fn resolve_ai_config<C: PgCached + Sync>(app_cfg: &AppConfig, conn: &C) -> EffectiveAiConfig {
    if let Ok(Some(row)) = conn
        .query_opt_c(
            "SELECT enabled, primary_label, primary_base_url, primary_model, primary_api_key, \
             fallback_enabled, fallback_label, fallback_base_url, fallback_model, fallback_api_key, \
             timeout_ms, updated_by, updated_at FROM lab_ai_config WHERE id = 1",
            &[],
        )
        .await
    {
        let updated_dt: Option<DateTime<Utc>> = row.get(12);
        return EffectiveAiConfig {
            enabled: row.get(0),
            primary_label: row.get(1),
            primary_base_url: row.get::<_, String>(2).trim().trim_end_matches('/').to_string(),
            primary_model: row.get::<_, String>(3).trim().to_string(),
            primary_api_key: row.get::<_, String>(4).trim().to_string(),
            fallback_enabled: row.get(5),
            fallback_label: row.get(6),
            fallback_base_url: row.get::<_, String>(7).trim().trim_end_matches('/').to_string(),
            fallback_model: row.get::<_, String>(8).trim().to_string(),
            fallback_api_key: row.get::<_, String>(9).trim().to_string(),
            timeout_ms: row.get::<_, i32>(10).clamp(1000, 30000),
            source: "database",
            updated_by: row.get(11),
            updated_at: updated_dt.map(|d| d.to_rfc3339()).unwrap_or_default(),
        };
    }

    let env_ready = app_cfg.ai_enabled && !app_cfg.ai_base_url.is_empty() && !app_cfg.ai_model.is_empty();
    EffectiveAiConfig {
        enabled: env_ready,
        primary_label: "局域网模型".into(),
        primary_base_url: app_cfg.ai_base_url.clone(),
        primary_model: app_cfg.ai_model.clone(),
        primary_api_key: app_cfg.ai_api_key.clone(),
        fallback_enabled: false,
        fallback_label: "外网备用模型".into(),
        fallback_base_url: String::new(),
        fallback_model: String::new(),
        fallback_api_key: String::new(),
        timeout_ms: app_cfg.ai_timeout_ms.clamp(1000, 30000),
        source: if env_ready { "environment" } else { "unconfigured" },
        updated_by: String::new(),
        updated_at: String::new(),
    }
}

pub async fn resolve_ai_config_cached(state: &AppState) -> std::sync::Arc<EffectiveAiConfig> {
    if let Some(cfg) = state.read_cache.get_ai_config() {
        return cfg;
    }
    let cfg = match state.db.get().await {
        Ok(conn) => resolve_ai_config(&state.config, &conn).await,
        Err(_) => {
            let env_ready = state.config.ai_enabled
                && !state.config.ai_base_url.is_empty()
                && !state.config.ai_model.is_empty();
            return std::sync::Arc::new(EffectiveAiConfig {
                enabled: env_ready,
                primary_label: "局域网模型".into(),
                primary_base_url: state.config.ai_base_url.clone(),
                primary_model: state.config.ai_model.clone(),
                primary_api_key: state.config.ai_api_key.clone(),
                fallback_enabled: false,
                fallback_label: "外网备用模型".into(),
                fallback_base_url: String::new(),
                fallback_model: String::new(),
                fallback_api_key: String::new(),
                timeout_ms: state.config.ai_timeout_ms.clamp(1000, 30000),
                source: if env_ready { "environment" } else { "unconfigured" },
                updated_by: String::new(),
                updated_at: String::new(),
            });
        }
    };
    state.read_cache.put_ai_config(cfg)
}

fn ai_config_view(cfg: &EffectiveAiConfig) -> Value {
    json!({
        "enabled": cfg.enabled,
        "primaryLabel": cfg.primary_label,
        "primaryBaseUrl": cfg.primary_base_url,
        "primaryModel": cfg.primary_model,
        "primaryApiKeyConfigured": !cfg.primary_api_key.is_empty(),
        "primaryApiKeyMasked": mask_secret(&cfg.primary_api_key),
        "fallbackEnabled": cfg.fallback_enabled,
        "fallbackLabel": cfg.fallback_label,
        "fallbackBaseUrl": cfg.fallback_base_url,
        "fallbackModel": cfg.fallback_model,
        "fallbackApiKeyConfigured": !cfg.fallback_api_key.is_empty(),
        "fallbackApiKeyMasked": mask_secret(&cfg.fallback_api_key),
        "timeoutMs": cfg.timeout_ms,
        "source": cfg.source,
        "sourceLabel": source_label(cfg.source),
        "updatedBy": cfg.updated_by,
        "updatedAt": cfg.updated_at,
    })
}

pub async fn get_ai_config(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let cfg = resolve_ai_config_cached(&state).await;
    Ok(ajax_ok(ai_config_view(&cfg)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigInput {
    #[serde(default)]
    pub enabled: bool,
    pub primary_label: Option<String>,
    pub primary_base_url: Option<String>,
    pub primary_model: Option<String>,
    pub primary_api_key: Option<String>,
    #[serde(default)]
    pub clear_primary_key: bool,
    #[serde(default)]
    pub fallback_enabled: bool,
    pub fallback_label: Option<String>,
    pub fallback_base_url: Option<String>,
    pub fallback_model: Option<String>,
    pub fallback_api_key: Option<String>,
    #[serde(default)]
    pub clear_fallback_key: bool,
    pub timeout_ms: Option<i32>,
}

pub async fn update_ai_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<AiConfigInput>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let primary_url = validate_http_url(body.primary_base_url.as_deref().unwrap_or(""), "主模型地址")?;
    let primary_model = body.primary_model.unwrap_or_default().trim().to_string();
    let primary_label = body
        .primary_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("局域网模型")
        .chars()
        .take(60)
        .collect::<String>();

    let fallback_url = validate_http_url(body.fallback_base_url.as_deref().unwrap_or(""), "备用模型地址")?;
    let fallback_model = body.fallback_model.unwrap_or_default().trim().to_string();
    let fallback_label = body
        .fallback_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("外网备用模型")
        .chars()
        .take(60)
        .collect::<String>();

    let timeout_ms = body.timeout_ms.unwrap_or(8000).clamp(1000, 30000);
    if body.enabled && (primary_url.is_empty() || primary_model.is_empty()) {
        return Err(AppError::bad("启用 AI 辅助识别前，请填写主模型地址和模型名称"));
    }
    if body.fallback_enabled && (fallback_url.is_empty() || fallback_model.is_empty()) {
        return Err(AppError::bad("启用备用模型前，请填写备用模型地址和模型名称"));
    }

    let op_name = auth.username().to_string();
    let op_uid = auth.user_id();
    let conn = state.db.get().await?;
    let current = resolve_ai_config(&state.config, &conn).await;

    let final_primary_key = if body.clear_primary_key {
        String::new()
    } else if let Some(k) = body.primary_api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        k.to_string()
    } else {
        current.primary_api_key.clone()
    };

    let final_fallback_key = if body.clear_fallback_key {
        String::new()
    } else if let Some(k) = body.fallback_api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        k.to_string()
    } else {
        current.fallback_api_key.clone()
    };

    conn.execute_c(
        "INSERT INTO lab_ai_config(id, enabled, primary_label, primary_base_url, primary_model, primary_api_key, \
         fallback_enabled, fallback_label, fallback_base_url, fallback_model, fallback_api_key, timeout_ms, updated_by, updated_at) \
         VALUES (1, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now()) \
         ON CONFLICT (id) DO UPDATE SET \
         enabled = EXCLUDED.enabled, primary_label = EXCLUDED.primary_label, primary_base_url = EXCLUDED.primary_base_url, \
         primary_model = EXCLUDED.primary_model, primary_api_key = EXCLUDED.primary_api_key, \
         fallback_enabled = EXCLUDED.fallback_enabled, fallback_label = EXCLUDED.fallback_label, \
         fallback_base_url = EXCLUDED.fallback_base_url, fallback_model = EXCLUDED.fallback_model, \
         fallback_api_key = EXCLUDED.fallback_api_key, timeout_ms = EXCLUDED.timeout_ms, \
         updated_by = EXCLUDED.updated_by, updated_at = now()",
        &[
            &body.enabled,
            &primary_label,
            &primary_url,
            &primary_model,
            &final_primary_key,
            &body.fallback_enabled,
            &fallback_label,
            &fallback_url,
            &fallback_model,
            &final_fallback_key,
            &timeout_ms,
            &op_name,
        ],
    )
    .await?;

    let detail = format!(
        "更新 AI 存放推荐模型配置（启用={}，主模型={}，备用={}）",
        if body.enabled { "是" } else { "否" },
        primary_model,
        if body.fallback_enabled { "是" } else { "否" }
    );
    let _ = audit_event(&conn, "UPDATE", "ai_config", "1", op_uid, &op_name, &detail).await;
    let updated = resolve_ai_config(&state.config, &conn).await;
    drop(conn);
    state.read_cache.invalidate_ai_config();
    state.read_cache.put_ai_config(updated.clone());
    Ok(ajax_ok(ai_config_view(&updated)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTestInput {
    pub target: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub timeout_ms: Option<i32>,
}

fn chat_completions_url(base_url: &str) -> String {
    let b = base_url.trim().trim_end_matches('/');
    if b.ends_with("/chat/completions") {
        b.to_string()
    } else if b.ends_with("/v1") {
        format!("{b}/chat/completions")
    } else {
        format!("{b}/v1/chat/completions")
    }
}

fn extract_json_object(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }
    let stripped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim);
    if let Some(s) = stripped {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            if v.is_object() {
                return Some(v);
            }
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            if let Ok(v) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
                if v.is_object() {
                    return Some(v);
                }
            }
        }
    }
    None
}

async fn call_openai_compatible(
    base_url: &str,
    model: &str,
    api_key: &str,
    timeout_ms: i32,
    system_prompt: &str,
    user_content: &str,
) -> Result<(String, u64), String> {
    let endpoint = chat_completions_url(base_url);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(timeout_ms.clamp(1000, 30000) as u64))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("构造 HTTP 客户端失败：{e}"))?;

    let mut req = client.post(&endpoint).json(&json!({
        "model": model,
        "temperature": 0.0,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_content }
        ]
    }));
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let started = Instant::now();
    let resp = req.send().await.map_err(|e| format!("连接 {endpoint} 失败：{e}"))?;
    let latency = started.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();
    if status < 200 || status >= 300 {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(200).collect();
        return Err(format!("模型接口返回 HTTP {status}：{snippet}"));
    }
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析模型响应 JSON 失败：{e}"))?;
    let content = payload
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if content.trim().is_empty() {
        return Err("模型返回内容为空".into());
    }
    Ok((content, latency))
}

pub async fn test_ai_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<AiTestInput>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let cfg = resolve_ai_config_cached(&state).await;
    let use_fallback = body.target.as_deref() == Some("fallback");
    let base_url = match body.base_url.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => validate_http_url(s, "模型地址")?,
        _ if use_fallback => cfg.fallback_base_url.clone(),
        _ => cfg.primary_base_url.clone(),
    };
    let model = match body.model.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ if use_fallback => cfg.fallback_model.clone(),
        _ => cfg.primary_model.clone(),
    };
    let saved_base_url = if use_fallback {
        &cfg.fallback_base_url
    } else {
        &cfg.primary_base_url
    };
    let api_key = match body.api_key.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ if base_url == *saved_base_url => {
            if use_fallback { cfg.fallback_api_key.clone() } else { cfg.primary_api_key.clone() }
        }
        _ => String::new(),
    };
    let timeout_ms = body.timeout_ms.unwrap_or(cfg.timeout_ms).clamp(1000, 30000);
    if base_url.is_empty() || model.is_empty() {
        return Err(AppError::bad("请先填写模型地址和模型名称"));
    }

    match call_openai_compatible(
        &base_url,
        &model,
        &api_key,
        timeout_ms,
        "你是测试助手，请仅返回 JSON：{\"ok\":true}",
        "{\"ping\":true}",
    )
    .await
    {
        Ok((content, latency_ms)) => {
            let parsed_ok = extract_json_object(&content).is_some();
            Ok(ajax_ok(json!({
                "reachable": true,
                "jsonValid": parsed_ok,
                "latencyMs": latency_ms,
                "endpoint": chat_completions_url(&base_url),
                "message": if parsed_ok {
                    format!("连通正常且结构化格式（JSON）有效（耗时 {latency_ms} 毫秒）")
                } else {
                    format!("已连通（耗时 {latency_ms} 毫秒），但输出非标准结构化格式，实际识别时将尝试提取")
                },
            })))
        }
        Err(msg) => Ok(ajax_ok(json!({
            "reachable": false,
            "jsonValid": false,
            "endpoint": chat_completions_url(&base_url),
            "message": msg,
        }))),
    }
}

// ============================================================================
// Option metadata endpoint
// ============================================================================

pub async fn storage_options(auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let to_arr = |items: &[(&str, &str)]| -> Value {
        Value::Array(
            items
                .iter()
                .map(|(k, l)| json!({ "code": k, "label": l }))
                .collect(),
        )
    };
    Ok(ajax_ok(json!({
        "physicalStates": to_arr(PHYSICAL_STATES),
        "nodeKinds": to_arr(NODE_KINDS),
        "hazardTags": to_arr(HAZARD_TAGS),
        "controlledTags": to_arr(CONTROLLED_TAGS),
        "storageFlags": to_arr(STORAGE_FLAGS),
    })))
}

// ============================================================================
// Custom Cabinet Types CRUD
// ============================================================================

fn validate_shelf_templates(v: Option<&Value>) -> Result<Value, AppError> {
    let Some(val) = v else {
        return Ok(json!([]));
    };
    let arr = val
        .as_array()
        .ok_or_else(|| AppError::bad("层模板须为数组"))?;
    if arr.len() > 20 {
        return Err(AppError::bad("单个柜型最多定义 20 层模板"));
    }
    let hazards = valid_hazard_set();
    let flags = valid_flag_set();
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let name = item
            .get("name")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("第{}层", idx + 1));
        if name.chars().count() > 60 {
            return Err(AppError::bad("层名称不能超过 60 字符"));
        }
        let state = validate_physical_state(
            item.get("physicalState").and_then(|x| x.as_str()).unwrap_or("any"),
            true,
        )?;
        let allowed = sanitize_code_list(item.get("allowedHazards"), canonical_hazard_code, 20);
        let forbidden = sanitize_code_list(item.get("forbiddenHazards"), canonical_hazard_code, 20);
        let sflags = sanitize_code_list(item.get("specialFlags"), canonical_flag_code, 20);
        let min_w = parse_opt_f64(item.get("minWeightG"))?;
        let max_w = parse_opt_f64(item.get("maxWeightG"))?;
        if let (Some(a), Some(b)) = (min_w, max_w) {
            if a > b || a < 0.0 {
                return Err(AppError::bad("层模板重量范围无效"));
            }
        }
        let cap = match item.get("capacityLimit") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) => {
                let v = n.as_i64().ok_or_else(|| AppError::bad("层模板容量须为正整数"))?;
                if v < 1 || v > 10000 {
                    return Err(AppError::bad("层模板容量须在 1~10000 之间"));
                }
                Some(v)
            }
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => {
                let v = s.trim().parse::<i64>().map_err(|_| AppError::bad("层模板容量须为正整数"))?;
                if v < 1 || v > 10000 {
                    return Err(AppError::bad("层模板容量须在 1~10000 之间"));
                }
                Some(v)
            }
            _ => return Err(AppError::bad("层模板容量须为正整数")),
        };
        let restricted = item.get("isRestricted").and_then(|x| x.as_bool()).unwrap_or(false);
        let quarantine = item.get("isQuarantine").and_then(|x| x.as_bool()).unwrap_or(false);
        let priority = item
            .get("priority")
            .and_then(|x| x.as_i64())
            .unwrap_or(100)
            .clamp(1, 9999);
        let note = item
            .get("note")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .chars()
            .take(300)
            .collect::<String>();
        out.push(json!({
            "name": name,
            "physicalState": state,
            "allowedHazards": allowed,
            "forbiddenHazards": forbidden,
            "specialFlags": sflags,
            "minWeightG": min_w,
            "maxWeightG": max_w,
            "capacityLimit": cap,
            "isRestricted": restricted,
            "isQuarantine": quarantine,
            "priority": priority,
            "note": note,
        }));
    }
    let _ = (&hazards, &flags);
    Ok(Value::Array(out))
}

fn enrich_shelf_templates(v: Value) -> Value {
    match v {
        Value::Array(arr) => Value::Array(
            arr.into_iter()
                .map(|mut item| {
                    if let Some(obj) = item.as_object_mut() {
                        let st = obj.get("physicalState").and_then(|x| x.as_str()).unwrap_or("any").to_string();
                        obj.insert("physicalStateLabel".into(), Value::String(state_label(&st).into()));
                        let al = obj.get("allowedHazards").cloned().unwrap_or_else(|| json!([]));
                        let fb = obj.get("forbiddenHazards").cloned().unwrap_or_else(|| json!([]));
                        let sf = obj.get("specialFlags").cloned().unwrap_or_else(|| json!([]));
                        obj.insert("allowedHazardLabels".into(), labels_json_vec(&al, hazard_label));
                        obj.insert("forbiddenHazardLabels".into(), labels_json_vec(&fb, hazard_label));
                        obj.insert("specialFlagLabels".into(), labels_json_vec(&sf, flag_label));
                    }
                    item
                })
                .collect(),
        ),
        other => other,
    }
}

fn cabinet_type_row_to_json(r: &tokio_postgres::Row) -> Value {
    let default_state: String = r.get(3);
    json!({
        "id": r.get::<_, i64>(0),
        "code": r.get::<_, String>(1),
        "name": r.get::<_, String>(2),
        "defaultState": default_state,
        "defaultStateLabel": state_label(&default_state),
        "isRestricted": r.get::<_, bool>(4),
        "isQuarantine": r.get::<_, bool>(5),
        "tempMinC": r.get::<_, Option<f64>>(6),
        "tempMaxC": r.get::<_, Option<f64>>(7),
        "humidityMin": r.get::<_, Option<f64>>(8),
        "humidityMax": r.get::<_, Option<f64>>(9),
        "shelfTemplates": enrich_shelf_templates(r.get::<_, Value>(10)),
        "color": r.get::<_, String>(11),
        "remark": r.get::<_, String>(12),
        "active": r.get::<_, bool>(13),
        "version": r.get::<_, i32>(14),
    })
}

const CABINET_TYPE_SELECT: &str = "id, code, name, default_state, is_restricted, is_quarantine, \
    temp_min_c::float8, temp_max_c::float8, humidity_min::float8, humidity_max::float8, \
    shelf_templates, color, remark, active, version";

pub async fn list_cabinet_types(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let active_filter = q.get("active").map(String::as_str).unwrap_or("true");
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let conn = state.db.get().await?;
    let active_cond = match active_filter {
        "true" => " AND active = true",
        "false" => " AND active = false",
        "all" => "",
        _ => return Err(AppError::bad("启用筛选无效")),
    };
    let rows = if kw.is_empty() {
        conn.query_c(
            &format!("SELECT {CABINET_TYPE_SELECT} FROM lab_cabinet_type WHERE true{active_cond} ORDER BY id DESC"),
            &[],
        )
        .await?
    } else {
        let like = like_contains_lower(&kw);
        conn.query_c(
            &format!("SELECT {CABINET_TYPE_SELECT} FROM lab_cabinet_type WHERE (lower(name) LIKE $1 ESCAPE '\\' OR lower(code) LIKE $1 ESCAPE '\\'){active_cond} ORDER BY id DESC"),
            &[&like],
        )
        .await?
    };
    let items: Vec<Value> = rows.iter().map(cabinet_type_row_to_json).collect();
    let total = items.len();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

fn auto_cabinet_code(name: &str) -> String {
    let mut base: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(20)
        .collect();
    if base.is_empty() {
        base = "CT".into();
    }
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..6];
    format!("{}_{}", base.to_ascii_uppercase(), suffix.to_ascii_uppercase())
}

pub async fn create_cabinet_type(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 80)
        .ok_or_else(|| AppError::bad("柜型名称不能为空且不超过 80 字符"))?
        .to_string();
    let code = body
        .get("code")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(40).collect::<String>())
        .unwrap_or_else(|| auto_cabinet_code(&name));
    let default_state = validate_physical_state(
        body.get("defaultState").and_then(|v| v.as_str()).unwrap_or("any"),
        true,
    )?;
    let is_restricted = body.get("isRestricted").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_quarantine = body.get("isQuarantine").and_then(|v| v.as_bool()).unwrap_or(false);
    let temp_min = parse_opt_f64(body.get("tempMinC"))?;
    let temp_max = parse_opt_f64(body.get("tempMaxC"))?;
    let hum_min = parse_opt_f64(body.get("humidityMin"))?;
    let hum_max = parse_opt_f64(body.get("humidityMax"))?;
    if let (Some(a), Some(b)) = (temp_min, temp_max) {
        if a > b {
            return Err(AppError::bad("最低温度不能高于最高温度"));
        }
    }
    if let (Some(a), Some(b)) = (hum_min, hum_max) {
        if a > b || a < 0.0 || b > 100.0 {
            return Err(AppError::bad("湿度限值须在 0~100 之间且下限不高于上限"));
        }
    }
    let shelf_templates = validate_shelf_templates(body.get("shelfTemplates"))?;
    let color = body
        .get("color")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 16)
        .unwrap_or("#409EFF")
        .to_string();
    let remark = body
        .get("remark")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(300)
        .collect::<String>();
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let existing = tx
        .query_c(
            "SELECT id, active FROM lab_cabinet_type WHERE code = $1 OR name = $2",
            &[&code, &name],
        )
        .await?;
    if existing.iter().any(|r| r.get::<_, bool>(1)) {
        return Err(AppError::conflict("柜型名称或编码已存在"));
    }
    if existing.len() > 1 {
        return Err(AppError::conflict("编码与名称分别匹配到不同已停用柜型，请更换名称或编码"));
    }
    let row = if let Some(old) = existing.first() {
        let old_id: i64 = old.get(0);
        tx.query_one_c(
            &format!(
                "UPDATE lab_cabinet_type SET code = $1, name = $2, default_state = $3, is_restricted = $4, \
                 is_quarantine = $5, temp_min_c = $6::float8::numeric, temp_max_c = $7::float8::numeric, \
                 humidity_min = $8::float8::numeric, humidity_max = $9::float8::numeric, \
                 shelf_templates = $10, color = $11, remark = $12, active = true, version = version + 1, \
                 created_by = $13, updated_at = now() \
                 WHERE id = $14 \
                 RETURNING {CABINET_TYPE_SELECT}"
            ),
            &[
                &code, &name, &default_state, &is_restricted, &is_quarantine,
                &temp_min, &temp_max, &hum_min, &hum_max, &shelf_templates, &color, &remark, &actor, &old_id,
            ],
        )
        .await?
    } else {
        tx.query_one_c(
            &format!(
                "INSERT INTO lab_cabinet_type(code, name, default_state, is_restricted, is_quarantine, \
                 temp_min_c, temp_max_c, humidity_min, humidity_max, shelf_templates, color, remark, active, created_by) \
                 VALUES($1, $2, $3, $4, $5, $6::float8::numeric, $7::float8::numeric, $8::float8::numeric, $9::float8::numeric, $10, $11, $12, true, $13) \
                 RETURNING {CABINET_TYPE_SELECT}"
            ),
            &[
                &code, &name, &default_state, &is_restricted, &is_quarantine,
                &temp_min, &temp_max, &hum_min, &hum_max, &shelf_templates, &color, &remark, &actor,
            ],
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::conflict("柜型名称或编码已存在")
            } else {
                AppError::from(e)
            }
        })?
    };
    let item = cabinet_type_row_to_json(&row);
    let new_id: i64 = row.get(0);
    let _ = audit_event(&tx, "CREATE", "cabinet_types", &new_id.to_string(), actor, &actor_name, &name).await;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(item))
}

pub async fn patch_cabinet_type(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "柜型")?;
    let conn = state.db.get().await?;
    let existing = conn
        .query_opt_c(
            &format!("SELECT {CABINET_TYPE_SELECT} FROM lab_cabinet_type WHERE id = $1"),
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("柜型不存在"))?;

    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect::<String>())
        .unwrap_or_else(|| existing.get(2));
    let default_state = match body.get("defaultState").and_then(|v| v.as_str()) {
        Some(s) => validate_physical_state(s, true)?,
        None => existing.get(3),
    };
    let is_restricted = body
        .get("isRestricted")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| existing.get(4));
    let is_quarantine = body
        .get("isQuarantine")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| existing.get(5));
    let temp_min = if body.get("tempMinC").is_some() {
        parse_opt_f64(body.get("tempMinC"))?
    } else {
        existing.get(6)
    };
    let temp_max = if body.get("tempMaxC").is_some() {
        parse_opt_f64(body.get("tempMaxC"))?
    } else {
        existing.get(7)
    };
    let hum_min = if body.get("humidityMin").is_some() {
        parse_opt_f64(body.get("humidityMin"))?
    } else {
        existing.get(8)
    };
    let hum_max = if body.get("humidityMax").is_some() {
        parse_opt_f64(body.get("humidityMax"))?
    } else {
        existing.get(9)
    };
    if let (Some(a), Some(b)) = (temp_min, temp_max) {
        if a > b {
            return Err(AppError::bad("最低温度不能高于最高温度"));
        }
    }
    if let (Some(a), Some(b)) = (hum_min, hum_max) {
        if a > b || a < 0.0 || b > 100.0 {
            return Err(AppError::bad("湿度限值须在 0~100 之间且下限不高于上限"));
        }
    }
    let shelf_templates = if body.get("shelfTemplates").is_some() {
        validate_shelf_templates(body.get("shelfTemplates"))?
    } else {
        existing.get(10)
    };
    let color = body
        .get("color")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 16)
        .map(str::to_string)
        .unwrap_or_else(|| existing.get(11));
    let remark = if body.get("remark").is_some() {
        body.get("remark")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .chars()
            .take(300)
            .collect::<String>()
    } else {
        existing.get(12)
    };
    let active = body
        .get("active")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| existing.get(13));
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();

    let updated = conn
        .query_one_c(
            &format!(
                "UPDATE lab_cabinet_type SET name = $1, default_state = $2, is_restricted = $3, is_quarantine = $4, \
                 temp_min_c = $5::float8::numeric, temp_max_c = $6::float8::numeric, \
                 humidity_min = $7::float8::numeric, humidity_max = $8::float8::numeric, \
                 shelf_templates = $9, color = $10, remark = $11, active = $12, version = version + 1, updated_at = now() \
                 WHERE id = $13 RETURNING {CABINET_TYPE_SELECT}"
            ),
            &[
                &name, &default_state, &is_restricted, &is_quarantine,
                &temp_min, &temp_max, &hum_min, &hum_max, &shelf_templates, &color, &remark, &active, &id,
            ],
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::conflict("柜型名称已存在")
            } else {
                AppError::from(e)
            }
        })?;
    let _ = audit_event(&conn, "UPDATE", "cabinet_types", &id.to_string(), actor, &actor_name, &name).await;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(cabinet_type_row_to_json(&updated)))
}

pub async fn delete_cabinet_type(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "柜型")?;
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    let conn = state.db.get().await?;
    let affected = conn
        .execute_c("UPDATE lab_cabinet_type SET active = false, version = version + 1, updated_at = now() WHERE id = $1", &[&id])
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("柜型不存在"));
    }
    let _ = audit_event(&conn, "DELETE", "cabinet_types", &id.to_string(), actor, &actor_name, "停用柜型").await;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "ok": true })))
}

// ============================================================================
// Create Cabinet + Shelves + Rules From Custom Cabinet Type
// ============================================================================

pub async fn create_cabinet_from_template(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 60)
        .ok_or_else(|| AppError::bad("请填写试剂柜名称（不超过 60 字符）"))?
        .to_string();
    let cabinet_type_id = body
        .get("cabinetTypeId")
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad("请选择自定义柜型"))?;
    let parent_id = body.get("parentId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let default_region_id = body.get("defaultRegionId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let layer_count_override = body
        .get("layerCount")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok())))
        .filter(|n| *n > 0);
    if let Some(n) = layer_count_override {
        if n > 20 {
            return Err(AppError::bad("单个试剂柜最多自动生成 20 层"));
        }
    }

    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;

    let ct_row = tx
        .query_opt_c(
            &format!("SELECT {CABINET_TYPE_SELECT} FROM lab_cabinet_type WHERE id = $1 AND active = true"),
            &[&cabinet_type_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("所选柜型不存在或已停用"))?;

    if let Some(pid) = parent_id {
        let ok = tx
            .query_opt_c("SELECT id FROM lab_storage_place WHERE id = $1 AND active = true", &[&pid])
            .await?;
        if ok.is_none() {
            return Err(AppError::bad("所选房间/上级库位不存在或已停用"));
        }
    }
    if let Some(rid) = default_region_id {
        let ok = tx
            .query_opt_c("SELECT id FROM lab_material_region WHERE id = $1 AND active = true", &[&rid])
            .await?;
        if ok.is_none() {
            return Err(AppError::bad("所选就近区域不存在或已停用"));
        }
    }

    let default_state: String = ct_row.get(3);
    let ct_restricted: bool = ct_row.get(4);
    let ct_quarantine: bool = ct_row.get(5);
    let t_min: Option<f64> = ct_row.get(6);
    let t_max: Option<f64> = ct_row.get(7);
    let h_min: Option<f64> = ct_row.get(8);
    let h_max: Option<f64> = ct_row.get(9);
    let templates_val: Value = ct_row.get(10);
    let templates = templates_val.as_array().cloned().unwrap_or_default();

    let cabinet_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_storage_place(name, parent_id, active, node_kind, cabinet_type_id, default_region_id, created_by) \
             VALUES($1, $2, true, 'cabinet', $3, $4, $5) RETURNING id",
            &[&name, &parent_id, &cabinet_type_id, &default_region_id, &actor],
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::conflict("同一房间下已存在同名试剂柜")
            } else {
                AppError::from(e)
            }
        })?
        .get(0);

    if t_min.is_some() || t_max.is_some() || h_min.is_some() || h_max.is_some() {
        tx.execute_c(
            "INSERT INTO lab_storage_environment(place_id, temperature_min, temperature_max, humidity_min, humidity_max, version, updated_by) \
             VALUES($1, $2::float8::numeric, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric, 1, $6) \
             ON CONFLICT (place_id) DO UPDATE SET \
             temperature_min = EXCLUDED.temperature_min, temperature_max = EXCLUDED.temperature_max, \
             humidity_min = EXCLUDED.humidity_min, humidity_max = EXCLUDED.humidity_max, \
             version = lab_storage_environment.version + 1, updated_by = EXCLUDED.updated_by, updated_at = now()",
            &[&cabinet_id, &t_min, &t_max, &h_min, &h_max, &actor],
        )
        .await?;
    }

    let mut created_shelves = Vec::new();
    let count = layer_count_override.map(|v| v as usize).unwrap_or(templates.len());
    for i in 0..count {
        let tpl = templates.get(i);
        let sname = tpl
            .and_then(|t| t.get("name").and_then(|x| x.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(60).collect::<String>())
            .unwrap_or_else(|| format!("第{}层", i + 1));
        let shelf_id: i64 = tx
            .query_one_c(
                "INSERT INTO lab_storage_place(name, parent_id, active, node_kind, cabinet_type_id, default_region_id, created_by) \
                 VALUES($1, $2, true, 'shelf', $3, $4, $5) RETURNING id",
                &[&sname, &cabinet_id, &cabinet_type_id, &default_region_id, &actor],
            )
            .await
            .map_err(|e| {
                if is_unique_violation(&e) {
                    AppError::conflict(format!("层位名称重复：{sname}"))
                } else {
                    AppError::from(e)
                }
            })?
            .get(0);

        let p_state = tpl
            .and_then(|t| t.get("physicalState").and_then(|x| x.as_str()))
            .filter(|s| matches!(*s, "liquid" | "solid" | "gas" | "any"))
            .unwrap_or(&default_state)
            .to_string();
        let allowed = tpl.and_then(|t| t.get("allowedHazards")).cloned().unwrap_or_else(|| json!([]));
        let forbidden = tpl.and_then(|t| t.get("forbiddenHazards")).cloned().unwrap_or_else(|| json!([]));
        let sflags = tpl.and_then(|t| t.get("specialFlags")).cloned().unwrap_or_else(|| json!([]));
        let min_w = parse_opt_f64(tpl.and_then(|t| t.get("minWeightG")))?;
        let max_w = parse_opt_f64(tpl.and_then(|t| t.get("maxWeightG")))?;
        let cap = tpl.and_then(|t| t.get("capacityLimit").and_then(|x| x.as_i64())).map(|n| n as i32);
        let restricted = tpl.and_then(|t| t.get("isRestricted").and_then(|x| x.as_bool())).unwrap_or(ct_restricted);
        let quarantine = tpl.and_then(|t| t.get("isQuarantine").and_then(|x| x.as_bool())).unwrap_or(ct_quarantine);
        let priority = tpl.and_then(|t| t.get("priority").and_then(|x| x.as_i64())).unwrap_or(100) as i32;
        let note = tpl.and_then(|t| t.get("note").and_then(|x| x.as_str())).unwrap_or("").to_string();

        tx.execute_c(
            "INSERT INTO lab_storage_place_rule(place_id, physical_state, allowed_hazards, forbidden_hazards, special_flags, \
             min_weight_g, max_weight_g, capacity_limit, is_restricted, is_quarantine, priority, note, updated_by, updated_at) \
             VALUES($1, $2, $3, $4, $5, $6::float8::numeric, $7::float8::numeric, $8, $9, $10, $11, $12, $13, now())",
            &[
                &shelf_id, &p_state, &allowed, &forbidden, &sflags,
                &min_w, &max_w, &cap, &restricted, &quarantine, &priority, &note, &actor,
            ],
        )
        .await?;
        created_shelves.push(json!({ "id": shelf_id, "name": sname }));
    }

    // If no shelves were generated, still attach a cabinet-level default rule when cabinet type carries rules.
    if created_shelves.is_empty() && (default_state != "any" || ct_restricted || ct_quarantine) {
        let empty = json!([]);
        tx.execute_c(
            "INSERT INTO lab_storage_place_rule(place_id, physical_state, allowed_hazards, forbidden_hazards, special_flags, \
             is_restricted, is_quarantine, priority, note, updated_by, updated_at) \
             VALUES($1, $2, $3, $3, $3, $4, $5, 100, '', $6, now())",
            &[&cabinet_id, &default_state, &empty, &ct_restricted, &ct_quarantine, &actor],
        )
        .await?;
    }

    let detail = format!("按柜型新建试剂柜「{name}」（共 {} 层）", created_shelves.len());
    tx.execute_c(
        "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
         VALUES('CREATE', 'storage_places', $1, $2, $3, $4)",
        &[&cabinet_id.to_string(), &actor, &actor_name, &detail],
    )
    .await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "id": cabinet_id, "name": name, "shelves": created_shelves })))
}

// ============================================================================
// Per-place rule CRUD
// ============================================================================

pub async fn get_place_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let id = require_positive_id(&id_raw, "库位")?;
    let conn = state.db.get().await?;
    let prow = conn
        .query_opt_c(
            "SELECT id, name, node_kind, cabinet_type_id, default_region_id FROM lab_storage_place WHERE id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("库位不存在"))?;
    let rrow = conn
        .query_opt_c(
            "SELECT physical_state, allowed_hazards, forbidden_hazards, special_flags, \
             min_weight_g::float8, max_weight_g::float8, capacity_limit, is_restricted, is_quarantine, priority, note \
             FROM lab_storage_place_rule WHERE place_id = $1",
            &[&id],
        )
        .await?;
    let rule = match rrow {
        Some(r) => {
            let ps: String = r.get(0);
            let allowed: Value = r.get(1);
            let forbidden: Value = r.get(2);
            let sflags: Value = r.get(3);
            json!({
                "configured": true,
                "physicalState": ps,
                "physicalStateLabel": state_label(&ps),
                "allowedHazards": allowed,
                "allowedHazardLabels": labels_json_vec(&allowed, hazard_label),
                "forbiddenHazards": forbidden,
                "forbiddenHazardLabels": labels_json_vec(&forbidden, hazard_label),
                "specialFlags": sflags,
                "specialFlagLabels": labels_json_vec(&sflags, flag_label),
                "minWeightG": r.get::<_, Option<f64>>(4),
                "maxWeightG": r.get::<_, Option<f64>>(5),
                "capacityLimit": r.get::<_, Option<i32>>(6),
                "isRestricted": r.get::<_, bool>(7),
                "isQuarantine": r.get::<_, bool>(8),
                "priority": r.get::<_, i32>(9),
                "note": r.get::<_, String>(10),
            })
        }
        None => json!({
            "configured": false,
            "physicalState": "any",
            "physicalStateLabel": state_label("any"),
            "allowedHazards": [],
            "allowedHazardLabels": [],
            "forbiddenHazards": [],
            "forbiddenHazardLabels": [],
            "specialFlags": [],
            "specialFlagLabels": [],
            "minWeightG": null,
            "maxWeightG": null,
            "capacityLimit": null,
            "isRestricted": false,
            "isQuarantine": false,
            "priority": 100,
            "note": "",
        }),
    };
    let nk: String = prow.get(2);
    Ok(ajax_ok(json!({
        "placeId": prow.get::<_, i64>(0),
        "name": prow.get::<_, String>(1),
        "nodeKind": nk,
        "nodeKindLabel": node_kind_label(&nk),
        "cabinetTypeId": prow.get::<_, Option<i64>>(3),
        "defaultRegionId": prow.get::<_, Option<i64>>(4),
        "rule": rule,
    })))
}

pub async fn put_place_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "库位")?;
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();

    let hazards = valid_hazard_set();
    let flags = valid_flag_set();
    let physical_state = validate_physical_state(
        body.get("physicalState").and_then(|v| v.as_str()).unwrap_or("any"),
        true,
    )?;
    let _ = (&hazards, &flags);
    let allowed = Value::Array(
        sanitize_code_list(body.get("allowedHazards"), canonical_hazard_code, 20)
            .into_iter()
            .map(Value::String)
            .collect(),
    );
    let forbidden = Value::Array(
        sanitize_code_list(body.get("forbiddenHazards"), canonical_hazard_code, 20)
            .into_iter()
            .map(Value::String)
            .collect(),
    );
    let sflags = Value::Array(
        sanitize_code_list(body.get("specialFlags"), canonical_flag_code, 20)
            .into_iter()
            .map(Value::String)
            .collect(),
    );
    let min_w = parse_opt_f64(body.get("minWeightG"))?;
    let max_w = parse_opt_f64(body.get("maxWeightG"))?;
    if let (Some(a), Some(b)) = (min_w, max_w) {
        if a > b || a < 0.0 {
            return Err(AppError::bad("重量范围无效"));
        }
    }
    let cap: Option<i32> = match body.get("capacityLimit") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => {
            let v = n.as_i64().ok_or_else(|| AppError::bad("容量上限须为 1~10000 的整数"))?;
            if v < 1 || v > 10000 {
                return Err(AppError::bad("容量上限须为 1~10000 的整数"));
            }
            Some(v as i32)
        }
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => {
            let v = s.trim().parse::<i64>().map_err(|_| AppError::bad("容量上限须为 1~10000 的整数"))?;
            if v < 1 || v > 10000 {
                return Err(AppError::bad("容量上限须为 1~10000 的整数"));
            }
            Some(v as i32)
        }
        _ => return Err(AppError::bad("容量上限须为 1~10000 的整数")),
    };
    let is_restricted = body.get("isRestricted").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_quarantine = body.get("isQuarantine").and_then(|v| v.as_bool()).unwrap_or(false);
    let priority = body.get("priority").and_then(|v| v.as_i64()).unwrap_or(100).clamp(1, 9999) as i32;
    let note = body
        .get("note")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(300)
        .collect::<String>();

    let has_node_kind = body.get("nodeKind").is_some();
    let node_kind = if has_node_kind {
        Some(validate_node_kind(body.get("nodeKind").and_then(|v| v.as_str()).unwrap_or(""))?)
    } else {
        None
    };
    let has_ct = body.get("cabinetTypeId").is_some();
    let ct_id = body.get("cabinetTypeId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let has_region = body.get("defaultRegionId").is_some();
    let reg_id = body.get("defaultRegionId").and_then(|v| v.as_i64()).filter(|v| *v > 0);

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let exists = tx
        .query_opt_c("SELECT name FROM lab_storage_place WHERE id = $1", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("库位不存在"))?;
    let pname: String = exists.get(0);

    if has_node_kind {
        tx.execute_c(
            "UPDATE lab_storage_place SET node_kind = $1, version = version + 1 WHERE id = $2",
            &[&node_kind.unwrap(), &id],
        )
        .await?;
    }
    if has_ct {
        if let Some(cid) = ct_id {
            let ok = tx
                .query_opt_c("SELECT id FROM lab_cabinet_type WHERE id = $1", &[&cid])
                .await?;
            if ok.is_none() {
                return Err(AppError::bad("关联的自定义柜型不存在"));
            }
        }
        tx.execute_c("UPDATE lab_storage_place SET cabinet_type_id = $1 WHERE id = $2", &[&ct_id, &id]).await?;
    }
    if has_region {
        if let Some(rid) = reg_id {
            let ok = tx
                .query_opt_c("SELECT id FROM lab_material_region WHERE id = $1", &[&rid])
                .await?;
            if ok.is_none() {
                return Err(AppError::bad("所选就近区域不存在"));
            }
        }
        tx.execute_c("UPDATE lab_storage_place SET default_region_id = $1 WHERE id = $2", &[&reg_id, &id]).await?;
    }

    tx.execute_c(
        "INSERT INTO lab_storage_place_rule(place_id, physical_state, allowed_hazards, forbidden_hazards, special_flags, \
         min_weight_g, max_weight_g, capacity_limit, is_restricted, is_quarantine, priority, note, updated_by, updated_at) \
         VALUES($1, $2, $3, $4, $5, $6::float8::numeric, $7::float8::numeric, $8, $9, $10, $11, $12, $13, now()) \
         ON CONFLICT (place_id) DO UPDATE SET \
         physical_state = EXCLUDED.physical_state, allowed_hazards = EXCLUDED.allowed_hazards, \
         forbidden_hazards = EXCLUDED.forbidden_hazards, special_flags = EXCLUDED.special_flags, \
         min_weight_g = EXCLUDED.min_weight_g, max_weight_g = EXCLUDED.max_weight_g, \
         capacity_limit = EXCLUDED.capacity_limit, is_restricted = EXCLUDED.is_restricted, \
         is_quarantine = EXCLUDED.is_quarantine, priority = EXCLUDED.priority, \
         note = EXCLUDED.note, updated_by = EXCLUDED.updated_by, updated_at = now()",
        &[
            &id, &physical_state, &allowed, &forbidden, &sflags,
            &min_w, &max_w, &cap, &is_restricted, &is_quarantine, &priority, &note, &actor,
        ],
    )
    .await?;

    let detail = format!(
        "更新库位存放规则「{pname}」（物态={}，专柜={}，暂存={}）",
        state_label(&physical_state),
        if is_restricted { "是" } else { "否" },
        if is_quarantine { "是" } else { "否" }
    );
    tx.execute_c(
        "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
         VALUES('UPDATE', 'storage_place_rules', $1, $2, $3, $4)",
        &[&id.to_string(), &actor, &actor_name, &detail],
    )
    .await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "ok": true, "placeId": id })))
}

// ============================================================================
// Hazard incompatibility matrix CRUD (empty by default; user-configurable)
// ============================================================================

pub async fn list_incompatibilities(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, hazard_a, hazard_b, severity, reason, active FROM lab_hazard_incompatibility ORDER BY id DESC",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let a: String = r.get(1);
            let b: String = r.get(2);
            let sev: String = r.get(3);
            json!({
                "id": r.get::<_, i64>(0),
                "hazardA": a,
                "hazardALabel": hazard_label(&a),
                "hazardB": b,
                "hazardBLabel": hazard_label(&b),
                "severity": sev,
                "severityLabel": severity_label(&sev),
                "reason": r.get::<_, String>(4),
                "active": r.get::<_, bool>(5),
            })
        })
        .collect();
    let total = items.len();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

pub async fn upsert_incompatibility(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let hazards = valid_hazard_set();
    let raw_a = body.get("hazardA").and_then(|v| v.as_str()).unwrap_or("").trim();
    let raw_b = body.get("hazardB").and_then(|v| v.as_str()).unwrap_or("").trim();
    let code_a = canonical_hazard_code(raw_a).ok_or_else(|| AppError::bad("危险标签无效"))?;
    let code_b = canonical_hazard_code(raw_b).ok_or_else(|| AppError::bad("危险标签无效"))?;
    let _ = hazards;
    let (ha, hb) = sorted_pair(code_a, code_b);
    let severity = match body.get("severity").and_then(|v| v.as_str()).unwrap_or("warn").trim() {
        "block" | "推荐剔除" | "禁止" | "阻断" => "block",
        "warn" | "黄色提醒" | "警告" | "提醒" => "warn",
        _ => return Err(AppError::bad("严重级别须为黄色提醒或推荐剔除")),
    };
    let reason = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(300)
        .collect::<String>();
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_hazard_incompatibility(hazard_a, hazard_b, severity, reason, active, updated_by, updated_at) \
             VALUES($1, $2, $3, $4, $5, $6, now()) \
             ON CONFLICT (hazard_a, hazard_b) DO UPDATE SET \
             severity = EXCLUDED.severity, reason = EXCLUDED.reason, active = EXCLUDED.active, \
             updated_by = EXCLUDED.updated_by, updated_at = now() RETURNING id",
            &[&ha, &hb, &severity, &reason, &active, &actor],
        )
        .await?
        .get(0);
    let _ = audit_event(
        &conn,
        "UPDATE",
        "hazard_incompatibility",
        &id.to_string(),
        actor,
        &actor_name,
        &format!("{} × {}（{}）", hazard_label(&ha), hazard_label(&hb), severity_label(severity)),
    )
    .await;
    Ok(ajax_ok(json!({
        "id": id,
        "hazardA": ha,
        "hazardALabel": hazard_label(&ha),
        "hazardB": hb,
        "hazardBLabel": hazard_label(&hb),
        "severity": severity,
        "severityLabel": severity_label(severity),
        "reason": reason,
        "active": active,
    })))
}

pub async fn delete_incompatibility(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "冲突规则")?;
    let conn = state.db.get().await?;
    let affected = conn
        .execute_c("DELETE FROM lab_hazard_incompatibility WHERE id = $1", &[&id])
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("冲突规则不存在"));
    }
    Ok(ajax_ok(json!({ "ok": true })))
}

// ============================================================================
// Chemical profile dictionary CRUD + XLSX import (empty by default)
// ============================================================================

fn chem_dict_row_to_json(r: &tokio_postgres::Row) -> Value {
    let p_state: String = r.get(4);
    let h_tags: Value = r.get(6);
    let c_tags: Value = r.get(7);
    let s_flags: Value = r.get(8);
    let src: String = r.get(11);
    json!({
        "id": r.get::<_, i64>(0),
        "casNumber": r.get::<_, Option<String>>(1).unwrap_or_default(),
        "canonicalName": r.get::<_, String>(2),
        "aliases": r.get::<_, Value>(3),
        "physicalState": p_state,
        "physicalStateLabel": state_label(&p_state),
        "meltingPointC": r.get::<_, Option<f64>>(5),
        "hazardTags": h_tags,
        "hazardTagLabels": labels_json_vec(&h_tags, hazard_label),
        "controlledTags": c_tags,
        "controlledTagLabels": labels_json_vec(&c_tags, controlled_label),
        "storageFlags": s_flags,
        "storageFlagLabels": labels_json_vec(&s_flags, flag_label),
        "tempMinC": r.get::<_, Option<f64>>(9),
        "tempMaxC": r.get::<_, Option<f64>>(10),
        "source": src,
        "sourceLabel": source_label(&src),
        "remark": r.get::<_, String>(12),
        "active": r.get::<_, bool>(13),
    })
}

const CHEM_DICT_SELECT: &str = "id, cas_number, canonical_name, aliases, physical_state, \
    melting_point_c::float8, hazard_tags, controlled_tags, storage_flags, \
    temp_min_c::float8, temp_max_c::float8, source, remark, active";

pub async fn list_chemical_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let conn = state.db.get().await?;
    let (rows, total) = if kw.is_empty() {
        let total: i64 = conn.query_one_c("SELECT count(*) FROM lab_chemical_profile_dict WHERE active = true", &[]).await?.get(0);
        let rows = conn
            .query_c(
                &format!("SELECT {CHEM_DICT_SELECT} FROM lab_chemical_profile_dict WHERE active = true ORDER BY id DESC LIMIT $1 OFFSET $2"),
                &[&size, &offset],
            )
            .await?;
        (rows, total)
    } else {
        let like = like_contains_lower(&kw);
        let total: i64 = conn
            .query_one_c(
                "SELECT count(*) FROM lab_chemical_profile_dict WHERE active = true \
                 AND (lower(canonical_name) LIKE $1 ESCAPE '\\' OR lower(COALESCE(cas_number,'')) LIKE $1 ESCAPE '\\' OR lower(aliases::text) LIKE $1 ESCAPE '\\')",
                &[&like],
            )
            .await?
            .get(0);
        let rows = conn
            .query_c(
                &format!(
                    "SELECT {CHEM_DICT_SELECT} FROM lab_chemical_profile_dict WHERE active = true \
                     AND (lower(canonical_name) LIKE $1 ESCAPE '\\' OR lower(COALESCE(cas_number,'')) LIKE $1 ESCAPE '\\' OR lower(aliases::text) LIKE $1 ESCAPE '\\') \
                     ORDER BY id DESC LIMIT $2 OFFSET $3"
                ),
                &[&like, &size, &offset],
            )
            .await?;
        (rows, total)
    };
    let items: Vec<Value> = rows.iter().map(chem_dict_row_to_json).collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn create_chemical_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let name = body
        .get("canonicalName")
        .or_else(|| body.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 120)
        .ok_or_else(|| AppError::bad("试剂名称不能为空且不超过 120 字符"))?
        .to_string();
    let cas: Option<String> = body
        .get("casNumber")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 32)
        .map(str::to_string);
    let aliases = Value::Array(sanitize_string_list(body.get("aliases"), None, 30).into_iter().map(Value::String).collect());
    let p_state = validate_physical_state(
        body.get("physicalState").and_then(|v| v.as_str()).unwrap_or("unknown"),
        false,
    )?;
    let mp = parse_opt_f64(body.get("meltingPointC"))?;
    let hazards_set = valid_hazard_set();
    let ctrl_set = valid_controlled_set();
    let flag_set = valid_flag_set();
    let _ = (hazards_set, ctrl_set, flag_set);
    let h_tags = Value::Array(sanitize_code_list(body.get("hazardTags"), canonical_hazard_code, 20).into_iter().map(Value::String).collect());
    let c_tags = Value::Array(sanitize_code_list(body.get("controlledTags"), canonical_controlled_code, 10).into_iter().map(Value::String).collect());
    let s_flags = Value::Array(sanitize_code_list(body.get("storageFlags"), canonical_flag_code, 20).into_iter().map(Value::String).collect());
    let t_min = parse_opt_f64(body.get("tempMinC"))?;
    let t_max = parse_opt_f64(body.get("tempMaxC"))?;
    if let (Some(a), Some(b)) = (t_min, t_max) {
        if a > b {
            return Err(AppError::bad("最低温度不能高于最高温度"));
        }
    }
    let remark = body.get("remark").and_then(|v| v.as_str()).unwrap_or("").trim().chars().take(300).collect::<String>();
    let actor = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let reactivate_id: Option<i64> = if let Some(ref c) = cas {
        if let Some(old) = tx
            .query_opt_c(
                "SELECT id, active FROM lab_chemical_profile_dict WHERE lower(cas_number) = lower($1)",
                &[c],
            )
            .await?
        {
            if old.get::<_, bool>(1) {
                return Err(AppError::conflict("该 CAS 号已存在于字典中"));
            }
            Some(old.get(0))
        } else {
            None
        }
    } else {
        None
    };
    let row = if let Some(old_id) = reactivate_id {
        tx.query_one_c(
            &format!(
                "UPDATE lab_chemical_profile_dict SET cas_number = $1, canonical_name = $2, aliases = $3, \
                 physical_state = $4, melting_point_c = $5::float8::numeric, hazard_tags = $6, controlled_tags = $7, \
                 storage_flags = $8, temp_min_c = $9::float8::numeric, temp_max_c = $10::float8::numeric, \
                 source = 'manual', remark = $11, active = true, updated_by = $12, updated_at = now() \
                 WHERE id = $13 \
                 RETURNING {CHEM_DICT_SELECT}"
            ),
            &[&cas, &name, &aliases, &p_state, &mp, &h_tags, &c_tags, &s_flags, &t_min, &t_max, &remark, &actor, &old_id],
        )
        .await?
    } else {
        tx.query_one_c(
            &format!(
                "INSERT INTO lab_chemical_profile_dict(cas_number, canonical_name, aliases, physical_state, melting_point_c, \
                 hazard_tags, controlled_tags, storage_flags, temp_min_c, temp_max_c, source, remark, active, updated_by, updated_at) \
                 VALUES($1, $2, $3, $4, $5::float8::numeric, $6, $7, $8, $9::float8::numeric, $10::float8::numeric, 'manual', $11, true, $12, now()) \
                 RETURNING {CHEM_DICT_SELECT}"
            ),
            &[&cas, &name, &aliases, &p_state, &mp, &h_tags, &c_tags, &s_flags, &t_min, &t_max, &remark, &actor],
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::conflict("该 CAS 号已存在于字典中")
            } else {
                AppError::from(e)
            }
        })?
    };
    tx.commit().await?;
    Ok(ajax_ok(chem_dict_row_to_json(&row)))
}

pub async fn patch_chemical_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "字典记录")?;
    let conn = state.db.get().await?;
    let existing = conn
        .query_opt_c(&format!("SELECT {CHEM_DICT_SELECT} FROM lab_chemical_profile_dict WHERE id = $1"), &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("字典记录不存在"))?;
    let cas = if body.get("casNumber").is_some() {
        body.get("casNumber").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= 32).map(str::to_string)
    } else {
        existing.get(1)
    };
    let name = body
        .get("canonicalName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>())
        .unwrap_or_else(|| existing.get(2));
    let aliases = if body.get("aliases").is_some() {
        Value::Array(sanitize_string_list(body.get("aliases"), None, 30).into_iter().map(Value::String).collect())
    } else {
        existing.get(3)
    };
    let p_state = if let Some(s) = body.get("physicalState").and_then(|v| v.as_str()) {
        validate_physical_state(s, false)?
    } else {
        existing.get(4)
    };
    let mp = if body.get("meltingPointC").is_some() { parse_opt_f64(body.get("meltingPointC"))? } else { existing.get(5) };
    let hazards_set = valid_hazard_set();
    let ctrl_set = valid_controlled_set();
    let flag_set = valid_flag_set();
    let _ = (hazards_set, ctrl_set, flag_set);
    let h_tags = if body.get("hazardTags").is_some() {
        Value::Array(sanitize_code_list(body.get("hazardTags"), canonical_hazard_code, 20).into_iter().map(Value::String).collect())
    } else { existing.get(6) };
    let c_tags = if body.get("controlledTags").is_some() {
        Value::Array(sanitize_code_list(body.get("controlledTags"), canonical_controlled_code, 10).into_iter().map(Value::String).collect())
    } else { existing.get(7) };
    let s_flags = if body.get("storageFlags").is_some() {
        Value::Array(sanitize_code_list(body.get("storageFlags"), canonical_flag_code, 20).into_iter().map(Value::String).collect())
    } else { existing.get(8) };
    let t_min = if body.get("tempMinC").is_some() { parse_opt_f64(body.get("tempMinC"))? } else { existing.get(9) };
    let t_max = if body.get("tempMaxC").is_some() { parse_opt_f64(body.get("tempMaxC"))? } else { existing.get(10) };
    if let (Some(a), Some(b)) = (t_min, t_max) {
        if a > b {
            return Err(AppError::bad("最低温度不能高于最高温度"));
        }
    }
    let remark = if body.get("remark").is_some() {
        body.get("remark").and_then(|v| v.as_str()).unwrap_or("").trim().chars().take(300).collect::<String>()
    } else { existing.get(12) };
    let actor = auth.user_id();
    let row = conn
        .query_one_c(
            &format!(
                "UPDATE lab_chemical_profile_dict SET cas_number = $1, canonical_name = $2, aliases = $3, physical_state = $4, \
                 melting_point_c = $5::float8::numeric, hazard_tags = $6, controlled_tags = $7, storage_flags = $8, \
                 temp_min_c = $9::float8::numeric, temp_max_c = $10::float8::numeric, remark = $11, updated_by = $12, updated_at = now() \
                 WHERE id = $13 RETURNING {CHEM_DICT_SELECT}"
            ),
            &[&cas, &name, &aliases, &p_state, &mp, &h_tags, &c_tags, &s_flags, &t_min, &t_max, &remark, &actor, &id],
        )
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::conflict("该 CAS 号已存在于字典中")
            } else {
                AppError::from(e)
            }
        })?;
    Ok(ajax_ok(chem_dict_row_to_json(&row)))
}

pub async fn delete_chemical_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let id = require_positive_id(&id_raw, "字典记录")?;
    let conn = state.db.get().await?;
    let n = conn
        .execute_c("UPDATE lab_chemical_profile_dict SET active = false, updated_at = now() WHERE id = $1", &[&id])
        .await?;
    if n == 0 {
        return Err(AppError::not_found("字典记录不存在"));
    }
    Ok(ajax_ok(json!({ "ok": true })))
}

fn split_csv_codes(raw: &str, mapper: fn(&str) -> Option<&'static str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in raw.split(|c: char| matches!(c, ',' | '，' | ';' | '；' | '|' | '、' | '/')) {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        // Try exact label/code first, then slash-containing labels won't have been split if matched above.
        if let Some(code) = mapper(t) {
            if seen.insert(code) {
                out.push(code.to_string());
            }
        }
    }
    out
}

fn split_csv_codes_preserving_slash(raw: &str, mapper: fn(&str) -> Option<&'static str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in raw.split(|c: char| matches!(c, ',' | '，' | ';' | '；' | '|' | '、')) {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(code) = mapper(t) {
            if seen.insert(code) {
                out.push(code.to_string());
            }
            continue;
        }
        for sub in split_csv_codes(t, mapper) {
            if let Some(code) = mapper(&sub) {
                if seen.insert(code) {
                    out.push(code.to_string());
                }
            }
        }
    }
    out
}

pub async fn export_chemical_dict_template_xlsx(
    auth: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    use axum::http::{header, StatusCode};
    use rust_xlsxwriter::{Format, Workbook};

    auth.require_any_permi(&["materials:read"])?;
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();

    let ws = wb.add_worksheet();
    ws.set_name("化学属性字典").map_err(AppError::internal)?;
    let headers = ["CAS号", "试剂名称", "别名", "物态", "危险标签", "管控类别", "存储条件", "备注"];
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, &bold).map_err(AppError::internal)?;
    }
    let widths = [16.0, 24.0, 22.0, 10.0, 30.0, 18.0, 28.0, 28.0];
    for (col, w) in widths.iter().enumerate() {
        ws.set_column_width(col as u16, *w).map_err(AppError::internal)?;
    }

    let help = wb.add_worksheet();
    help.set_name("填写说明").map_err(AppError::internal)?;
    help.write_string_with_format(0, 0, "字段", &bold).map_err(AppError::internal)?;
    help.write_string_with_format(0, 1, "可选中文值（多值用逗号或顿号分隔）", &bold).map_err(AppError::internal)?;
    let states: Vec<&str> = ["液体", "固体", "气体", "未知"].to_vec();
    let hazards: Vec<&str> = HAZARD_TAGS.iter().map(|(_, l)| *l).collect();
    let ctrls: Vec<&str> = CONTROLLED_TAGS.iter().map(|(_, l)| *l).collect();
    let flags: Vec<&str> = STORAGE_FLAGS.iter().map(|(_, l)| *l).collect();
    let rows = [
        ("物态", states.join("、")),
        ("危险标签", hazards.join("、")),
        ("管控类别", ctrls.join("、")),
        ("存储条件", flags.join("、")),
        ("说明", "请直接填写中文名称，多个标签用顿号「、」或逗号「，」分隔。CAS号可留空，留空时按试剂名称去重更新。".to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        help.write_string((i + 1) as u32, 0, *k).map_err(AppError::internal)?;
        help.write_string((i + 1) as u32, 1, v).map_err(AppError::internal)?;
    }
    help.set_column_width(0, 14.0).map_err(AppError::internal)?;
    help.set_column_width(1, 90.0).map_err(AppError::internal)?;

    let buf = wb.save_to_buffer().map_err(AppError::internal)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"chemical-dict-template.xlsx\"; filename*=UTF-8''%E5%8C%96%E5%AD%A6%E5%B1%9E%E6%80%A7%E5%AD%97%E5%85%B8%E6%A8%A1%E6%9D%BF.xlsx".to_string()),
        ],
        buf,
    ))
}

fn is_summary_row_name(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() {
        return true;
    }
    if matches!(t, "合计" | "总计" | "小计") {
        return true;
    }
    t.starts_with('共') && (t.ends_with("条记录") || t.ends_with("条")) && t.chars().any(|c| c.is_ascii_digit())
}

fn cell_string(c: Option<&DataType>) -> String {
    match c {
        Some(DataType::String(s)) => s.trim().to_string(),
        Some(DataType::Float(f)) => format!("{f}"),
        Some(DataType::Int(i)) => i.to_string(),
        _ => String::new(),
    }
}

pub async fn import_chemical_dict_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let mut file_bytes: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|_| AppError::bad("读取上传文件失败"))? {
        if field.name() == Some("file") {
            let bytes = field.bytes().await.map_err(|_| AppError::bad("读取上传内容失败"))?;
            if bytes.len() > 10 * 1024 * 1024 {
                return Err(AppError::bad("文件不能超过 10MB"));
            }
            file_bytes = Some(bytes.to_vec());
            break;
        }
    }
    let bytes = file_bytes.ok_or_else(|| AppError::bad("请上传 Excel 文件（字段名 file）"))?;
    let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|_| AppError::bad("无法识别 Excel 文件格式"))?;
    let sheet_name = wb.sheet_names().first().cloned().ok_or_else(|| AppError::bad("Excel 无工作表"))?;
    let range = wb.worksheet_range(&sheet_name).map_err(|_| AppError::bad("无法读取工作表"))?;
    let mut rows = range.rows();
    let header = rows.next().ok_or_else(|| AppError::bad("Excel 缺少表头"))?;
    let col_idx = |keys: &[&str]| -> Option<usize> {
        header.iter().position(|cell| {
            let s = cell_string(Some(cell)).to_lowercase();
            keys.iter().any(|k| s.contains(k))
        })
    };
    let i_name = col_idx(&["试剂名称", "名称", "name"]).ok_or_else(|| AppError::bad("表头缺少「试剂名称/name」列"))?;
    let i_cas = col_idx(&["cas"]);
    let i_alias = col_idx(&["别名", "alias"]);
    let i_state = col_idx(&["物态", "state"]);
    let i_haz = col_idx(&["危险", "hazard"]);
    let i_ctrl = col_idx(&["管控", "controlled"]);
    let i_flag = col_idx(&["条件", "flag"]);
    let i_remark = col_idx(&["备注", "remark"]);

    let haz_set = valid_hazard_set();
    let ctrl_set = valid_controlled_set();
    let flag_set = valid_flag_set();
    let _ = (haz_set, ctrl_set, flag_set);
    let actor = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let mut imported = 0i64;
    let mut skipped = 0i64;
    for r in rows.take(5000) {
        let name = cell_string(r.get(i_name));
        if is_summary_row_name(&name) {
            skipped += 1;
            continue;
        }
        let cas = i_cas.map(|i| cell_string(r.get(i))).filter(|s| !s.is_empty());
        let aliases = Value::Array(
            i_alias
                .map(|i| {
                    cell_string(r.get(i))
                        .split(|c: char| matches!(c, ',' | '，' | ';' | '；' | '|' | '、'))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| Value::String(s.to_string()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        );
        let raw_state = i_state.map(|i| cell_string(r.get(i))).unwrap_or_default();
        let p_state = match raw_state.as_str() {
            "液" | "液体" | "liquid" => "liquid",
            "固" | "固体" | "solid" => "solid",
            "气" | "气体" | "gas" => "gas",
            _ => "unknown",
        };
        let h_tags = Value::Array(
            i_haz.map(|i| split_csv_codes_preserving_slash(&cell_string(r.get(i)), canonical_hazard_code)).unwrap_or_default().into_iter().map(Value::String).collect(),
        );
        let c_tags = Value::Array(
            i_ctrl.map(|i| split_csv_codes_preserving_slash(&cell_string(r.get(i)), canonical_controlled_code)).unwrap_or_default().into_iter().map(Value::String).collect(),
        );
        let s_flags = Value::Array(
            i_flag.map(|i| split_csv_codes_preserving_slash(&cell_string(r.get(i)), canonical_flag_code)).unwrap_or_default().into_iter().map(Value::String).collect(),
        );
        let remark: String = i_remark.map(|i| cell_string(r.get(i))).unwrap_or_default().chars().take(300).collect();

        if let Some(ref c) = cas {
            let exists = tx
                .query_opt_c("SELECT id FROM lab_chemical_profile_dict WHERE lower(cas_number) = lower($1)", &[c])
                .await?;
            if let Some(row) = exists {
                let id: i64 = row.get(0);
                tx.execute_c(
                    "UPDATE lab_chemical_profile_dict SET canonical_name = $1, aliases = $2, physical_state = $3, \
                     hazard_tags = $4, controlled_tags = $5, storage_flags = $6, remark = $7, active = true, \
                     source = 'import', updated_by = $8, updated_at = now() WHERE id = $9",
                    &[&name, &aliases, &p_state, &h_tags, &c_tags, &s_flags, &remark, &actor, &id],
                )
                .await?;
                imported += 1;
                continue;
            }
        } else {
            let exists = tx
                .query_opt_c(
                    "SELECT id FROM lab_chemical_profile_dict \
                     WHERE (cas_number IS NULL OR cas_number = '') AND lower(canonical_name) = lower($1) \
                     ORDER BY id ASC LIMIT 1",
                    &[&name],
                )
                .await?;
            if let Some(row) = exists {
                let id: i64 = row.get(0);
                tx.execute_c(
                    "UPDATE lab_chemical_profile_dict SET aliases = $1, physical_state = $2, \
                     hazard_tags = $3, controlled_tags = $4, storage_flags = $5, remark = $6, active = true, \
                     source = 'import', updated_by = $7, updated_at = now() WHERE id = $8",
                    &[&aliases, &p_state, &h_tags, &c_tags, &s_flags, &remark, &actor, &id],
                )
                .await?;
                imported += 1;
                continue;
            }
        }
        tx.execute_c(
            "INSERT INTO lab_chemical_profile_dict(cas_number, canonical_name, aliases, physical_state, \
             hazard_tags, controlled_tags, storage_flags, source, remark, active, updated_by, updated_at) \
             VALUES($1, $2, $3, $4, $5, $6, $7, 'import', $8, true, $9, now())",
            &[&cas, &name, &aliases, &p_state, &h_tags, &c_tags, &s_flags, &remark, &actor],
        )
        .await?;
        imported += 1;
    }
    tx.commit().await?;
    Ok(ajax_ok(json!({ "imported": imported, "skipped": skipped })))
}

// ============================================================================
// Pure deterministic property parsing & recommendation scoring core
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChemicalProfile {
    pub physical_state: String,
    pub hazard_tags: Vec<String>,
    pub controlled_tags: Vec<String>,
    pub storage_flags: Vec<String>,
    pub temp_min_c: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub unit_weight_g: Option<f64>,
    pub confidence: String,
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug)]
struct PlaceCandidate {
    id: i64,
    room_id: Option<i64>,
    path: String,
    norm_path: String,
    default_region_id: Option<i64>,
    cabinet_type_name: String,
    physical_state: String,
    allowed_hazards: Vec<String>,
    forbidden_hazards: Vec<String>,
    special_flags: Vec<String>,
    min_weight_g: Option<f64>,
    max_weight_g: Option<f64>,
    capacity_limit: Option<i32>,
    is_restricted: bool,
    is_quarantine: bool,
    has_rule: bool,
    priority: i32,
    temp_min_c: Option<f64>,
    temp_max_c: Option<f64>,
    // Dynamic live occupancy computed from active lab_stock
    active_batches: usize,
    active_material_ids: HashSet<i64>,
    active_cas: HashSet<String>,
    active_hazards: HashSet<String>,
    active_item_hazards: Vec<(i64, String, HashSet<String>)>,
}

impl PlaceCandidate {
    fn other_active_hazards(&self, self_catalog_id: Option<i64>, self_cas_lower: &str) -> HashSet<String> {
        if self.active_item_hazards.is_empty() {
            return self.active_hazards.clone();
        }
        let mut out = HashSet::new();
        for (mid, cas, tags) in &self.active_item_hazards {
            let same_mat = self_catalog_id.map(|id| id == *mid).unwrap_or(false);
            let same_cas = !self_cas_lower.is_empty() && cas == self_cas_lower;
            if same_mat || same_cas {
                continue;
            }
            out.extend(tags.iter().cloned());
        }
        out
    }
}

#[derive(Clone, Debug)]
struct IncompatRule {
    hazard_a: String,
    hazard_b: String,
    severity: String,
    reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecommendedPlace {
    place_id: i64,
    path: String,
    cabinet_type_name: String,
    score: f64,
    is_restricted: bool,
    is_quarantine: bool,
    cross_room_hint: bool,
    occupancy: usize,
    capacity_limit: Option<i32>,
    reasons: Vec<String>,
    warnings: Vec<String>,
}

fn parse_unit_spec(spec: &str, unit: &str) -> (Option<f64>, Option<&'static str>) {
    let s = spec.trim().to_lowercase();
    if !s.is_empty() {
        // Extract first number + unit token using UTF-8 byte offsets from char_indices.
        let mut iter = s.char_indices().peekable();
        while let Some((start, ch)) = iter.next() {
            if ch.is_ascii_digit() || ch == '.' {
                let mut end = start + ch.len_utf8();
                while let Some(&(idx, c)) = iter.peek() {
                    if c.is_ascii_digit() || c == '.' {
                        end = idx + c.len_utf8();
                        iter.next();
                    } else {
                        break;
                    }
                }
                if let Ok(num) = s[start..end].parse::<f64>() {
                    while let Some(&(_, c)) = iter.peek() {
                        if c.is_whitespace() {
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    let u_start = iter.peek().map(|&(idx, _)| idx).unwrap_or(end);
                    let mut u_end = u_start;
                    while let Some(&(idx, c)) = iter.peek() {
                        if c.is_ascii_alphabetic() || c == 'μ' || c == 'µ' {
                            u_end = idx + c.len_utf8();
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    let u = &s[u_start..u_end];
                    match u {
                        "ml" => return (Some(num), Some("liquid")),
                        "l" => return (Some(num * 1000.0), Some("liquid")),
                        "ul" | "μl" | "µl" => return (Some(num * 0.001), Some("liquid")),
                        "kg" => return (Some(num * 1000.0), Some("solid")),
                        "g" => return (Some(num), Some("solid")),
                        "mg" => return (Some(num * 0.001), Some("solid")),
                        _ => {}
                    }
                }
            }
        }
    }
    let ul = unit.trim().to_lowercase();
    if matches!(ul.as_str(), "ml" | "l" | "毫升" | "升") {
        (None, Some("liquid"))
    } else if matches!(ul.as_str(), "g" | "kg" | "克" | "千克" | "桶") {
        (None, Some("solid"))
    } else {
        (None, None)
    }
}

fn parse_storage_conditions_text(text: &str) -> (Option<f64>, Option<f64>, Vec<String>) {
    let t = text.trim();
    let lower = t.to_lowercase();
    let mut flags = Vec::new();
    if lower.contains("避光") || lower.contains("棕色") || lower.contains("light") {
        flags.push("light_sensitive".to_string());
    }
    if lower.contains("防潮") || lower.contains("干燥") || lower.contains("hygroscopic") || lower.contains("dry") {
        flags.push("moisture_sensitive".to_string());
    }
    if lower.contains("密封") || lower.contains("sealed") {
        flags.push("sealed_box".to_string());
    }
    if lower.contains("通风") || lower.contains("ventilat") {
        flags.push("ventilated".to_string());
    }
    let (mut t_min, mut t_max) = (None, None);
    if lower.contains("-20") || lower.contains("冷冻") {
        t_min = Some(-25.0);
        t_max = Some(-15.0);
        flags.push("cold_storage".to_string());
    } else if lower.contains("2-8") || lower.contains("2~8") || lower.contains("2–8") || lower.contains("冷藏") {
        t_min = Some(2.0);
        t_max = Some(8.0);
        flags.push("cold_storage".to_string());
    } else if lower.contains("-80") || lower.contains("超低温") {
        t_min = Some(-85.0);
        t_max = Some(-70.0);
        flags.push("cold_storage".to_string());
    }
    (t_min, t_max, flags)
}

fn requires_restricted(profile: &ChemicalProfile) -> bool {
    !profile.controlled_tags.is_empty()
        || profile
            .hazard_tags
            .iter()
            .any(|t| matches!(t.as_str(), "highly_toxic" | "explosive_precursor"))
}

fn temp_ranges_compatible(
    item_min: Option<f64>,
    item_max: Option<f64>,
    place_min: Option<f64>,
    place_max: Option<f64>,
) -> bool {
    match ((item_min, item_max), (place_min, place_max)) {
        ((None, None), _) => true,
        (_, (None, None)) => {
            // If item explicitly requires cold storage (< 15C), reject un-temperatured ambient places
            if let Some(mx) = item_max {
                mx >= 15.0
            } else {
                true
            }
        }
        ((imin, imax), (pmin, pmax)) => {
            let ambient_in_cold = imin.map(|lo| lo >= 10.0).unwrap_or(false)
                && pmax.map(|hi| hi <= 10.0).unwrap_or(false);
            if ambient_in_cold {
                return false;
            }
            let lo_ok = match (imin, pmin) {
                (Some(req_lo), Some(env_lo)) => env_lo >= req_lo - 5.0,
                _ => true,
            };
            let hi_ok = match (imax, pmax) {
                (Some(req_hi), Some(env_hi)) => env_hi <= req_hi + 2.0,
                _ => true,
            };
            lo_ok && hi_ok
        }
    }
}

fn check_incompatibility(
    item_hazards: &[String],
    existing_hazards: &HashSet<String>,
    rules: &[IncompatRule],
) -> (bool, Vec<String>) {
    let mut blocked = false;
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    for rule in rules {
        let hit_ab = item_hazards.iter().any(|h| h == &rule.hazard_a) && existing_hazards.contains(&rule.hazard_b);
        let hit_ba = item_hazards.iter().any(|h| h == &rule.hazard_b) && existing_hazards.contains(&rule.hazard_a);
        if hit_ab || hit_ba {
            let key = format!("{}:{}", rule.hazard_a, rule.hazard_b);
            if seen.insert(key) {
                if rule.severity == "block" {
                    blocked = true;
                }
                let msg = if rule.reason.is_empty() {
                    format!(
                        "{} 与该层现有 {} 不相容",
                        hazard_label(&rule.hazard_a),
                        hazard_label(&rule.hazard_b)
                    )
                } else {
                    rule.reason.clone()
                };
                warnings.push(msg);
            }
        }
    }
    (blocked, warnings)
}

fn merge_unique(dst: &mut Vec<String>, extra: &[String]) {
    for item in extra {
        if !dst.contains(item) {
            dst.push(item.clone());
        }
    }
}

fn evaluate_candidates(
    profile: &ChemicalProfile,
    catalog_id: Option<i64>,
    cas_lower: &str,
    preferred_region_id: Option<i64>,
    preferred_room_id: Option<i64>,
    candidates: &[PlaceCandidate],
    incompats: &[IncompatRule],
    top_n: usize,
) -> (Vec<RecommendedPlace>, bool, usize) {
    let need_restricted = requires_restricted(profile);
    let is_unknown = profile.physical_state == "unknown" && profile.hazard_tags.is_empty() && profile.controlled_tags.is_empty();
    let mut restricted_available = false;
    let mut skipped_conflict = 0usize;
    let mut scored: Vec<RecommendedPlace> = Vec::new();

    for c in candidates {
        if c.is_restricted {
            restricted_available = true;
        }
        // Unknown items only target quarantine places when available
        if is_unknown && !c.is_quarantine {
            continue;
        }
        if !is_unknown && c.is_quarantine {
            continue;
        }
        // Physical state hard filter
        if !is_unknown && profile.physical_state != "unknown" && c.physical_state != "any" && c.physical_state != profile.physical_state {
            continue;
        }
        // Restricted hard filter
        if need_restricted && !c.is_restricted {
            continue;
        }
        // Temperature hard filter
        if !temp_ranges_compatible(profile.temp_min_c, profile.temp_max_c, c.temp_min_c, c.temp_max_c) {
            continue;
        }
        // Static forbidden hazards filter
        if profile.hazard_tags.iter().any(|h| c.forbidden_hazards.contains(h)) {
            skipped_conflict += 1;
            continue;
        }
        // Dynamic real-stock incompatibility check (avoid self-conflict on multi-hazard reagents)
        let mut item_all_haz = profile.hazard_tags.clone();
        merge_unique(&mut item_all_haz, &profile.controlled_tags);
        let neighbor_hazards = c.other_active_hazards(catalog_id, cas_lower);
        let (blocked, warnings) = check_incompatibility(&item_all_haz, &neighbor_hazards, incompats);
        if blocked {
            skipped_conflict += 1;
            continue;
        }
        let has_incompat_warn = !warnings.is_empty();
        // Capacity hard filter
        if let Some(cap) = c.capacity_limit {
            if c.active_batches >= cap as usize {
                continue;
            }
        }

        let mut score = 0.0f64;
        let mut reasons = Vec::new();

        // 1. Target room / request region affinity (strictly beats cross-region same-item stock)
        let has_preferred = preferred_room_id.is_some() || preferred_region_id.is_some();
        let room_match = preferred_room_id.map(|rid| c.room_id == Some(rid) || c.id == rid).unwrap_or(false);
        let region_match = preferred_region_id.map(|rid| c.default_region_id == Some(rid)).unwrap_or(false);
        let in_preferred_scope = room_match || region_match;
        let cross_room_hint = has_preferred && !in_preferred_scope;
        if room_match {
            score += 120.0;
            reasons.push("符合指定房间".into());
        } else if region_match {
            score += 110.0;
            reasons.push("符合申报所属区域".into());
        }

        // 2. Same catalog or CAS already stored on this shelf (full weight within target scope / unscoped)
        let same_mat = catalog_id.map(|id| c.active_material_ids.contains(&id)).unwrap_or(false);
        let same_cas = !cas_lower.is_empty() && c.active_cas.contains(cas_lower);
        if same_mat || same_cas {
            if !has_preferred || in_preferred_scope {
                score += 100.0;
                reasons.push(if same_mat { "该层已有同品库存".into() } else { "该层已有同CAS库存".into() });
            } else {
                score += 25.0;
                reasons.push(if same_mat { "其他区域已有同品（备选）".into() } else { "其他区域已有同CAS（备选）".into() });
            }
        }

        // 3. Allowed hazard match
        if !c.allowed_hazards.is_empty() && !is_unknown {
            if profile.hazard_tags.is_empty() {
                continue; // shelf explicitly restricts allowed_hazards; untagged items should not land here
            }
            let hits = profile.hazard_tags.iter().filter(|h| c.allowed_hazards.contains(h)).count();
            if hits == profile.hazard_tags.len() {
                score += 35.0;
                reasons.push("危险分类完全匹配".into());
            } else if hits > 0 {
                score += 15.0;
                reasons.push("危险分类部分匹配".into());
            } else {
                continue; // shelf explicitly restricts allowed_hazards and item doesn't match any
            }
        } else if c.allowed_hazards.is_empty() && !is_unknown {
            score += 5.0;
        }

        // 4. Weight range match
        if let Some(w) = profile.unit_weight_g {
            let min_ok = c.min_weight_g.map(|lo| w >= lo).unwrap_or(true);
            let max_ok = c.max_weight_g.map(|hi| w <= hi).unwrap_or(true);
            if min_ok && max_ok && (c.min_weight_g.is_some() || c.max_weight_g.is_some()) {
                score += 20.0;
                reasons.push("单瓶重量/规格匹配该层承重".into());
            } else if !min_ok || !max_ok {
                score -= 15.0;
            }
        }

        // 5. Special flags overlap
        let flag_hits = profile.storage_flags.iter().filter(|f| c.special_flags.contains(f)).count();
        if flag_hits > 0 {
            score += (flag_hits as f64 * 5.0).min(15.0);
            reasons.push("存储条件匹配".into());
        }

        // 6. Capacity balance
        if let Some(cap) = c.capacity_limit {
            let free_ratio = ((cap as usize).saturating_sub(c.active_batches) as f64) / (cap as f64);
            score += (free_ratio * 15.0).round();
        } else {
            score += 5.0;
        }

        // 7. Warn-level incompatibility penalty
        if has_incompat_warn {
            score -= 25.0;
        }

        // 8. Admin priority tie-break
        score -= (c.priority as f64) * 0.05;

        if c.physical_state == profile.physical_state && profile.physical_state != "unknown" {
            reasons.push(format!("物态匹配（{}）", state_label(&profile.physical_state)));
        }
        if need_restricted && c.is_restricted {
            reasons.push("管控专柜".into());
        }
        if c.is_quarantine {
            reasons.push("未知试剂隔离暂存".into());
        }

        scored.push(RecommendedPlace {
            place_id: c.id,
            path: c.path.clone(),
            cabinet_type_name: c.cabinet_type_name.clone(),
            score: (score * 10.0).round() / 10.0,
            is_restricted: c.is_restricted,
            is_quarantine: c.is_quarantine,
            cross_room_hint,
            occupancy: c.active_batches,
            capacity_limit: c.capacity_limit,
            reasons,
            warnings,
        });
    }

    // Cross-region/room warning: report "no compliant shelf" only when zero candidates matched the requested scope
    let any_in_preferred = scored.iter().any(|r| !r.cross_room_hint);
    for r in &mut scored {
        if r.cross_room_hint {
            let msg = if any_in_preferred {
                "非申报所属区域（跨区域备选）"
            } else if need_restricted {
                "当前区域/房间无合规专柜，已跨区域匹配"
            } else {
                "当前区域/房间暂无合规库位，已跨区域推荐"
            };
            r.warnings.push(msg.into());
        }
    }

    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.place_id.cmp(&b.place_id))
    });
    scored.truncate(top_n.clamp(1, 10));
    let restricted_missing = need_restricted && !restricted_available;
    (scored, restricted_missing, skipped_conflict)
}

fn whitelist_ai_json(v: &Value) -> ChemicalProfile {
    let raw_state = v
        .get("物态")
        .or_else(|| v.get("physicalState"))
        .and_then(|x| x.as_str())
        .unwrap_or("未知")
        .trim();
    let p_state = match raw_state {
        "liquid" | "液" | "液体" => "liquid",
        "solid" | "固" | "固体" => "solid",
        "gas" | "气" | "气体" => "gas",
        _ => "unknown",
    }
    .to_string();
    let hazard_tags = sanitize_code_list(
        v.get("危险标签")
            .or_else(|| v.get("hazards"))
            .or_else(|| v.get("hazardTags")),
        canonical_hazard_code,
        12,
    );
    let controlled_tags = sanitize_code_list(
        v.get("管控类别")
            .or_else(|| v.get("controlled"))
            .or_else(|| v.get("controlledTags")),
        canonical_controlled_code,
        6,
    );
    let storage_flags = sanitize_code_list(
        v.get("存储条件")
            .or_else(|| v.get("storageHints"))
            .or_else(|| v.get("storageFlags")),
        canonical_flag_code,
        10,
    );
    let temp_min_c = parse_opt_f64(v.get("最低温度").or_else(|| v.get("tempMinC"))).ok().flatten();
    let temp_max_c = parse_opt_f64(v.get("最高温度").or_else(|| v.get("tempMaxC"))).ok().flatten();
    let raw_conf = v
        .get("置信度")
        .or_else(|| v.get("confidence"))
        .and_then(|x| x.as_str())
        .unwrap_or("低")
        .trim();
    let confidence = match raw_conf {
        "high" | "高" | "高置信" => "medium", // AI output always caps at medium until human confirms
        "medium" | "中" | "中置信" => "medium",
        _ => "low",
    }
    .to_string();
    let reason = v
        .get("依据")
        .or_else(|| v.get("reason"))
        .and_then(|x| x.as_str())
        .unwrap_or("AI 辅助提取，请核对瓶身标签/安全技术说明书")
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    ChemicalProfile {
        physical_state: p_state,
        hazard_tags,
        controlled_tags,
        storage_flags,
        temp_min_c,
        temp_max_c,
        unit_weight_g: None,
        confidence,
        source: "ai_assisted".into(),
        reason,
    }
}

fn profile_to_chinese_json(profile: &ChemicalProfile) -> Value {
    json!({
        "物态": state_label(&profile.physical_state),
        "危险标签": profile.hazard_tags.iter().map(|c| hazard_label(c)).collect::<Vec<_>>(),
        "管控类别": profile.controlled_tags.iter().map(|c| controlled_label(c)).collect::<Vec<_>>(),
        "存储条件": profile.storage_flags.iter().map(|c| flag_label(c)).collect::<Vec<_>>(),
        "最低温度": profile.temp_min_c,
        "最高温度": profile.temp_max_c,
        "置信度": confidence_label(&profile.confidence),
        "依据": profile.reason,
    })
}

async fn run_ai_extract(
    cfg: &EffectiveAiConfig,
    name: &str,
    spec: &str,
    unit: &str,
    cas: &str,
    storage_conditions: &str,
    sds_snippet: &str,
) -> (Option<ChemicalProfile>, Option<Value>, String, Option<u64>, Option<String>) {
    let haz_list = HAZARD_TAGS.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("、");
    let ctrl_list = CONTROLLED_TAGS.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("、");
    let flag_list = STORAGE_FLAGS.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("、");
    let system_prompt = format!(
        "你是实验室化学品安全信息提取助手。仅根据输入的化学品信息返回严格 JSON（不要输出解释文字或 markdown），全部使用中文取值，字段固定为：\
{{\"物态\":\"液体|固体|气体|未知\",\"危险标签\":[...],\"管控类别\":[...],\"存储条件\":[...],\"最低温度\":null,\"最高温度\":null,\"置信度\":\"高|中|低\",\"依据\":\"简短中文依据\"}}。\
危险标签只能从：{haz_list}。\
管控类别只能从：{ctrl_list}。\
存储条件只能从：{flag_list}。\
不确定时请保守返回「未知」与「低」。"
    );
    let user_payload = json!({
        "试剂名称": name.chars().take(120).collect::<String>(),
        "规格": spec.chars().take(120).collect::<String>(),
        "单位": unit.chars().take(30).collect::<String>(),
        "CAS号": cas.chars().take(40).collect::<String>(),
        "储存条件": storage_conditions.chars().take(300).collect::<String>(),
        "说明摘要": sds_snippet.chars().take(1500).collect::<String>(),
    })
    .to_string();

    let mut targets: Vec<(&str, &str, &str, &str)> = Vec::new();
    if !cfg.primary_base_url.is_empty() && !cfg.primary_model.is_empty() {
        targets.push((&cfg.primary_label, &cfg.primary_base_url, &cfg.primary_model, &cfg.primary_api_key));
    }
    if cfg.fallback_enabled && !cfg.fallback_base_url.is_empty() && !cfg.fallback_model.is_empty() {
        targets.push((&cfg.fallback_label, &cfg.fallback_base_url, &cfg.fallback_model, &cfg.fallback_api_key));
    }
    let mut last_err = None;
    for (label, url, model, key) in targets {
        match call_openai_compatible(url, model, key, cfg.timeout_ms, &system_prompt, &user_payload).await {
            Ok((content, latency_ms)) => {
                if let Some(parsed) = extract_json_object(&content) {
                    let profile = whitelist_ai_json(&parsed);
                    let display = profile_to_chinese_json(&profile);
                    return (Some(profile), Some(display), label.to_string(), Some(latency_ms), None);
                }
                last_err = Some(format!("{label} 返回非 JSON 内容"));
            }
            Err(err) => {
                last_err = Some(format!("{label}：{err}"));
            }
        }
    }
    (None, None, String::new(), None, last_err)
}

async fn load_candidates_and_incompats<C: PgCached + Sync>(
    conn: &C,
) -> Result<(Vec<PlaceCandidate>, Vec<IncompatRule>, HashMap<i64, String>), AppError> {
    load_candidates_and_incompats_ex(conn, false).await
}

async fn load_candidates_and_incompats_ex<C: PgCached + Sync>(
    conn: &C,
    include_unruled: bool,
) -> Result<(Vec<PlaceCandidate>, Vec<IncompatRule>, HashMap<i64, String>), AppError> {
    let place_rows = conn
        .query_c(
            "SELECT p.id, p.name, p.parent_id, p.active, p.node_kind, p.default_region_id, \
             COALESCE(ct.name, ''), \
             e.temperature_min::float8, e.temperature_max::float8, \
             r.physical_state, r.allowed_hazards, r.forbidden_hazards, r.special_flags, \
             r.min_weight_g::float8, r.max_weight_g::float8, r.capacity_limit, \
             r.is_restricted, r.is_quarantine, r.priority \
             FROM lab_storage_place p \
             LEFT JOIN lab_cabinet_type ct ON ct.id = p.cabinet_type_id \
             LEFT JOIN lab_storage_environment e ON e.place_id = p.id \
             LEFT JOIN lab_storage_place_rule r ON r.place_id = p.id \
             ORDER BY p.parent_id NULLS FIRST, p.id",
            &[],
        )
        .await?;

    struct RawPlace {
        name: String,
        parent_id: Option<i64>,
        active: bool,
        node_kind: String,
        default_region_id: Option<i64>,
        ct_name: String,
        t_min: Option<f64>,
        t_max: Option<f64>,
        has_rule: bool,
        p_state: String,
        allowed: Vec<String>,
        forbidden: Vec<String>,
        flags: Vec<String>,
        min_w: Option<f64>,
        max_w: Option<f64>,
        cap: Option<i32>,
        restricted: bool,
        quarantine: bool,
        priority: i32,
    }

    let mut by_id: HashMap<i64, RawPlace> = HashMap::with_capacity(place_rows.len());
    let mut order = Vec::with_capacity(place_rows.len());
    for row in place_rows {
        let id: i64 = row.get(0);
        let p_state_opt: Option<String> = row.get(9);
        let has_rule = p_state_opt.is_some();
        let allowed_val: Option<Value> = row.get(10);
        let forbidden_val: Option<Value> = row.get(11);
        let flags_val: Option<Value> = row.get(12);
        order.push(id);
        by_id.insert(
            id,
            RawPlace {
                name: row.get(1),
                parent_id: row.get(2),
                active: row.get(3),
                node_kind: row.get(4),
                default_region_id: row.get(5),
                ct_name: row.get(6),
                t_min: row.get(7),
                t_max: row.get(8),
                has_rule,
                p_state: p_state_opt.unwrap_or_else(|| "any".into()),
                allowed: allowed_val.as_ref().map(json_str_vec).unwrap_or_default(),
                forbidden: forbidden_val.as_ref().map(json_str_vec).unwrap_or_default(),
                flags: flags_val.as_ref().map(json_str_vec).unwrap_or_default(),
                min_w: row.get(13),
                max_w: row.get(14),
                cap: row.get(15),
                restricted: row.get::<_, Option<bool>>(16).unwrap_or(false),
                quarantine: row.get::<_, Option<bool>>(17).unwrap_or(false),
                priority: row.get::<_, Option<i32>>(18).unwrap_or(100),
            },
        );
    }

    let mut norm_to_id: HashMap<String, i64> = HashMap::new();
    let mut id_to_path: HashMap<i64, String> = HashMap::new();
    let mut candidates: Vec<PlaceCandidate> = Vec::new();
    let mut cand_idx_by_id: HashMap<i64, usize> = HashMap::new();

    for id in order {
        let rp = &by_id[&id];
        let mut parts = vec![rp.name.clone()];
        let mut effective = rp.active;
        let mut room_id = if rp.node_kind == "room" { Some(id) } else { None };
        let mut eff_tmin = rp.t_min;
        let mut eff_tmax = rp.t_max;
        let mut eff_region = rp.default_region_id;
        let mut ct_name = rp.ct_name.clone();
        let mut cur = rp.parent_id;
        let mut depth = 0;
        while let Some(pid) = cur {
            depth += 1;
            if depth > 16 {
                break;
            }
            if let Some(par) = by_id.get(&pid) {
                parts.push(par.name.clone());
                if !par.active {
                    effective = false;
                }
                if room_id.is_none() && (par.node_kind == "room" || par.parent_id.is_none()) {
                    room_id = Some(pid);
                }
                if eff_tmin.is_none() && eff_tmax.is_none() {
                    eff_tmin = par.t_min;
                    eff_tmax = par.t_max;
                }
                if eff_region.is_none() {
                    eff_region = par.default_region_id;
                }
                if ct_name.is_empty() && !par.ct_name.is_empty() {
                    ct_name = par.ct_name.clone();
                }
                cur = par.parent_id;
            } else {
                break;
            }
        }
        parts.reverse();
        let path = parts.join(" / ");
        let norm = normalize_location_path(&path);
        id_to_path.insert(id, path.clone());
        if effective {
            norm_to_id.insert(norm.clone(), id);
            if rp.has_rule || rp.quarantine || include_unruled {
                let idx = candidates.len();
                cand_idx_by_id.insert(id, idx);
                candidates.push(PlaceCandidate {
                    id,
                    room_id,
                    path,
                    norm_path: norm,
                    default_region_id: eff_region,
                    cabinet_type_name: ct_name,
                    physical_state: rp.p_state.clone(),
                    allowed_hazards: rp.allowed.clone(),
                    forbidden_hazards: rp.forbidden.clone(),
                    special_flags: rp.flags.clone(),
                    min_weight_g: rp.min_w,
                    max_weight_g: rp.max_w,
                    capacity_limit: rp.cap,
                    is_restricted: rp.restricted,
                    is_quarantine: rp.quarantine,
                    has_rule: rp.has_rule,
                    priority: rp.priority,
                    temp_min_c: eff_tmin,
                    temp_max_c: eff_tmax,
                    active_batches: 0,
                    active_material_ids: HashSet::new(),
                    active_cas: HashSet::new(),
                    active_hazards: HashSet::new(),
                    active_item_hazards: Vec::new(),
                });
            }
        }
    }

    // Dynamic occupancy & active hazards from live lab_stock (enriched from lab_chemical_profile_dict!)
    let stock_rows = conn
        .query_c(
            "SELECT s.material_id, s.storage_place_id, COALESCE(s.location, ''), \
             COALESCE(m.cas_number, ''), m.hazard_tags, m.controlled_tags, \
             COALESCE(d.hazard_tags, '[]'::jsonb), COALESCE(d.controlled_tags, '[]'::jsonb) \
             FROM lab_stock s \
             JOIN lab_material m ON m.id = s.material_id \
             LEFT JOIN LATERAL ( \
                 SELECT hazard_tags, controlled_tags FROM lab_chemical_profile_dict \
                 WHERE active = true AND ( \
                     (COALESCE(m.cas_number, '') <> '' AND lower(cas_number) = lower(m.cas_number)) \
                     OR lower(canonical_name) = lower(btrim(m.name)) \
                 ) \
                 ORDER BY (COALESCE(m.cas_number, '') <> '' AND lower(cas_number) = lower(m.cas_number)) DESC, id DESC \
                 LIMIT 1 \
             ) d ON true \
             WHERE s.qty_m > 0",
            &[],
        )
        .await?;
    for row in stock_rows {
        let mat_id: i64 = row.get(0);
        let pid_opt: Option<i64> = row.get(1);
        let loc_str: String = row.get(2);
        let cas: String = row.get(3);
        let h_val: Value = row.get(4);
        let c_val: Value = row.get(5);
        let dh_val: Value = row.get(6);
        let dc_val: Value = row.get(7);
        let resolved_pid = pid_opt.or_else(|| {
            if loc_str.trim().is_empty() {
                None
            } else {
                norm_to_id.get(&normalize_location_path(&loc_str)).copied()
            }
        });
        if let Some(pid) = resolved_pid {
            if let Some(&idx) = cand_idx_by_id.get(&pid) {
                let c = &mut candidates[idx];
                c.active_batches += 1;
                c.active_material_ids.insert(mat_id);
                let cas_l = cas.trim().to_lowercase();
                if !cas_l.is_empty() {
                    c.active_cas.insert(cas_l.clone());
                }
                let mut item_tags = HashSet::new();
                for h in json_str_vec(&h_val) {
                    c.active_hazards.insert(h.clone());
                    item_tags.insert(h);
                }
                for ct in json_str_vec(&c_val) {
                    c.active_hazards.insert(ct.clone());
                    item_tags.insert(ct);
                }
                for h in json_str_vec(&dh_val) {
                    c.active_hazards.insert(h.clone());
                    item_tags.insert(h);
                }
                for ct in json_str_vec(&dc_val) {
                    c.active_hazards.insert(ct.clone());
                    item_tags.insert(ct);
                }
                if !item_tags.is_empty() {
                    c.active_item_hazards.push((mat_id, cas_l, item_tags));
                }
            }
        }
    }

    let incompat_rows = conn
        .query_c(
            "SELECT hazard_a, hazard_b, severity, reason FROM lab_hazard_incompatibility WHERE active = true",
            &[],
        )
        .await?;
    let incompats = incompat_rows
        .into_iter()
        .map(|r| IncompatRule {
            hazard_a: r.get(0),
            hazard_b: r.get(1),
            severity: r.get(2),
            reason: r.get(3),
        })
        .collect();

    Ok((candidates, incompats, id_to_path))
}

async fn resolve_local_profile<C: PgCached + Sync>(
    conn: &C,
    catalog_id: Option<i64>,
    name: &str,
    spec: &str,
    unit: &str,
    cas_in: &str,
    storage_cond_in: &str,
    explicit_state: &str,
    explicit_hazards: &[String],
    explicit_controlled: &[String],
    explicit_flags: &[String],
    explicit_tmin: Option<f64>,
    explicit_tmax: Option<f64>,
    explicit_weight: Option<f64>,
) -> Result<(ChemicalProfile, String), AppError> {
    let mut cas = cas_in.trim().to_string();
    let mut storage_cond = storage_cond_in.trim().to_string();
    let mut profile = ChemicalProfile {
        physical_state: "unknown".into(),
        confidence: "low".into(),
        source: "unknown".into(),
        ..Default::default()
    };

    // 1. Existing confirmed lab_material attributes
    if let Some(mid) = catalog_id {
        if let Some(r) = conn
            .query_opt_c(
                "SELECT COALESCE(cas_number,''), COALESCE(storage_conditions,''), physical_state, \
                 hazard_tags, controlled_tags, storage_flags, temp_min_c::float8, temp_max_c::float8, \
                 unit_weight_g::float8, COALESCE(attr_source,'') \
                 FROM lab_material WHERE id = $1",
                &[&mid],
            )
            .await?
        {
            let m_cas: String = r.get(0);
            let m_cond: String = r.get(1);
            let m_state: Option<String> = r.get(2);
            let m_haz = json_str_vec(&r.get::<_, Value>(3));
            let m_ctrl = json_str_vec(&r.get::<_, Value>(4));
            let m_flags = json_str_vec(&r.get::<_, Value>(5));
            let m_tmin: Option<f64> = r.get(6);
            let m_tmax: Option<f64> = r.get(7);
            let m_weight: Option<f64> = r.get(8);
            let m_src: String = r.get(9);
            if cas.is_empty() {
                cas = m_cas;
            }
            if storage_cond.is_empty() {
                storage_cond = m_cond;
            }
            if !m_src.is_empty() || m_state.is_some() || !m_haz.is_empty() || !m_ctrl.is_empty() {
                profile.physical_state = m_state.unwrap_or_else(|| "unknown".into());
                profile.hazard_tags = m_haz;
                profile.controlled_tags = m_ctrl;
                profile.storage_flags = m_flags;
                profile.temp_min_c = m_tmin;
                profile.temp_max_c = m_tmax;
                profile.unit_weight_g = m_weight;
                profile.confidence = "high".into();
                profile.source = "material_attr".into();
                profile.reason = "命中物资主档已确认存储属性".into();
            }
        }
    }

    // 2. User-managed offline chemical profile dictionary (exact CAS, then name/alias)
    let dict_row = if !cas.is_empty() {
        conn.query_opt_c(
            &format!("SELECT {CHEM_DICT_SELECT} FROM lab_chemical_profile_dict WHERE active = true AND lower(cas_number) = lower($1) LIMIT 1"),
            &[&cas],
        )
        .await?
    } else {
        None
    };
    let dict_row = match dict_row {
        Some(r) => Some(r),
        None if !name.trim().is_empty() => {
            let nl = name.trim().to_lowercase();
            conn.query_opt_c(
                &format!(
                    "SELECT {CHEM_DICT_SELECT} FROM lab_chemical_profile_dict WHERE active = true \
                     AND (lower(canonical_name) = $1 OR EXISTS (SELECT 1 FROM jsonb_array_elements_text(aliases) a WHERE lower(a) = $1)) \
                     ORDER BY (lower(canonical_name) = $1) DESC, id DESC \
                     LIMIT 1"
                ),
                &[&nl],
            )
            .await?
        }
        None => None,
    };

    if let Some(d) = dict_row {
        let d_state: String = d.get(4);
        let d_haz = json_str_vec(&d.get::<_, Value>(6));
        let d_ctrl = json_str_vec(&d.get::<_, Value>(7));
        let d_flags = json_str_vec(&d.get::<_, Value>(8));
        let d_tmin: Option<f64> = d.get(9);
        let d_tmax: Option<f64> = d.get(10);
        // Always overlay regulated/dict tags so safety constraints cannot be dropped
        if profile.physical_state == "unknown" && d_state != "unknown" {
            profile.physical_state = d_state;
        }
        merge_unique(&mut profile.hazard_tags, &d_haz);
        merge_unique(&mut profile.controlled_tags, &d_ctrl);
        merge_unique(&mut profile.storage_flags, &d_flags);
        if profile.temp_min_c.is_none() {
            profile.temp_min_c = d_tmin;
        }
        if profile.temp_max_c.is_none() {
            profile.temp_max_c = d_tmax;
        }
        if profile.source != "material_attr" {
            profile.source = "chemical_dict".into();
            profile.confidence = "high".into();
            profile.reason = format!("命中本地化学属性字典：{}", d.get::<_, String>(2));
        }
    }

    // 3. Stateless spec/unit & storageConditions parser
    let (parsed_w, parsed_state) = parse_unit_spec(spec, unit);
    if profile.unit_weight_g.is_none() {
        profile.unit_weight_g = parsed_w;
    }
    if profile.physical_state == "unknown" {
        if let Some(st) = parsed_state {
            profile.physical_state = st.to_string();
            if profile.source == "unknown" {
                profile.source = "spec_rule".into();
                profile.confidence = "low".into();
                profile.reason = format!("按规格/单位推断为{}，请核对标签/SDS", state_label(st));
            }
        }
    }
    let (c_tmin, c_tmax, c_flags) = parse_storage_conditions_text(&storage_cond);
    if profile.temp_min_c.is_none() {
        profile.temp_min_c = c_tmin;
    }
    if profile.temp_max_c.is_none() {
        profile.temp_max_c = c_tmax;
    }
    merge_unique(&mut profile.storage_flags, &c_flags);

    // 4. Overlay explicit caller-supplied values (e.g. user edited tags before clicking recommend)
    if !explicit_state.is_empty() && explicit_state != "unknown" {
        profile.physical_state = explicit_state.to_string();
    }
    if !explicit_hazards.is_empty() {
        merge_unique(&mut profile.hazard_tags, explicit_hazards);
    }
    if !explicit_controlled.is_empty() {
        merge_unique(&mut profile.controlled_tags, explicit_controlled);
    }
    if !explicit_flags.is_empty() {
        merge_unique(&mut profile.storage_flags, explicit_flags);
    }
    if explicit_tmin.is_some() {
        profile.temp_min_c = explicit_tmin;
    }
    if explicit_tmax.is_some() {
        profile.temp_max_c = explicit_tmax;
    }
    if explicit_weight.is_some() {
        profile.unit_weight_g = explicit_weight;
    }

    Ok((profile, cas))
}

pub async fn recommend_storage(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let use_ai = body.get("useAi").and_then(|v| v.as_bool()).unwrap_or(false);
    let top_n = body.get("topN").and_then(|v| v.as_u64()).unwrap_or(3).clamp(1, 10) as usize;
    let items = body
        .get("items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| AppError::bad("缺少 items 数组"))?;
    if items.len() > 50 {
        return Err(AppError::bad("单次最多推荐 50 条明细"));
    }

    let ai_cfg = if use_ai {
        Some(resolve_ai_config_cached(&state).await)
    } else {
        None
    };

    let conn = state.db.get().await?;
    let (candidates, incompats, _id_to_path) = load_candidates_and_incompats(&conn).await?;
    let rules_configured = !candidates.is_empty();

    // Phase 1: resolve all local DB profiles first so DB connection is dropped BEFORE any external AI HTTP call!
    struct PendingRec {
        item_id: Option<i64>,
        catalog_id: Option<i64>,
        name: String,
        spec: String,
        unit: String,
        storage_cond: String,
        sds_snippet: String,
        region_id: Option<i64>,
        preferred_room_id: Option<i64>,
        profile: ChemicalProfile,
        cas: String,
    }
    let mut pending = Vec::with_capacity(items.len());
    for entry in items {
        let item_id = entry.get("itemId").and_then(|v| v.as_i64());
        let catalog_id = entry
            .get("catalogId")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
            .filter(|v| *v > 0);
        let name = entry.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let spec = entry.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let unit = entry.get("unit").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let cas_in = entry.get("casNumber").and_then(|v| v.as_str()).unwrap_or("").trim();
        let storage_cond = entry.get("storageConditions").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let sds_snippet = entry.get("sdsSnippet").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let region_id = entry
            .get("regionId")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
            .filter(|v| *v > 0);
        let preferred_room_id = entry
            .get("preferredRoomId")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
            .filter(|v| *v > 0);
        let explicit_state_raw = entry.get("physicalState").and_then(|v| v.as_str()).unwrap_or("").trim();
        let explicit_state = if explicit_state_raw.is_empty() {
            String::new()
        } else {
            validate_physical_state(explicit_state_raw, false)?
        };
        let explicit_haz = sanitize_code_list(entry.get("hazardTags"), canonical_hazard_code, 20);
        let explicit_ctrl = sanitize_code_list(entry.get("controlledTags"), canonical_controlled_code, 10);
        let explicit_flags = sanitize_code_list(entry.get("storageFlags"), canonical_flag_code, 20);
        let explicit_tmin = parse_opt_f64(entry.get("tempMinC"))?;
        let explicit_tmax = parse_opt_f64(entry.get("tempMaxC"))?;
        let explicit_weight = parse_opt_f64(entry.get("unitWeightG"))?;

        let (profile, cas) = resolve_local_profile(
            &conn,
            catalog_id,
            &name,
            &spec,
            &unit,
            cas_in,
            &storage_cond,
            &explicit_state,
            &explicit_haz,
            &explicit_ctrl,
            &explicit_flags,
            explicit_tmin,
            explicit_tmax,
            explicit_weight,
        )
        .await?;
        pending.push(PendingRec {
            item_id,
            catalog_id,
            name,
            spec,
            unit,
            storage_cond,
            sds_snippet,
            region_id,
            preferred_room_id,
            profile,
            cas,
        });
    }
    drop(conn);

    // Phase 2: optional external AI enrichment (only for non-high-confidence local items; zero DB conn held!)
    let mut results = Vec::with_capacity(pending.len());
    for mut p in pending {
        let mut ai_status = "skipped".to_string();
        let mut ai_provider = String::new();
        let mut ai_latency_ms: Option<u64> = None;
        let mut ai_error: Option<String> = None;
        let mut ai_raw: Option<Value> = None;

        if let Some(ref cfg) = ai_cfg {
            let local_high = p.profile.source == "material_attr" || p.profile.source == "chemical_dict";
            if !cfg.enabled {
                ai_status = "disabled".into();
            } else if !local_high {
                let (ai_prof_opt, raw_opt, prov, lat, err) =
                    run_ai_extract(cfg, &p.name, &p.spec, &p.unit, &p.cas, &p.storage_cond, &p.sds_snippet).await;
                ai_provider = prov;
                ai_latency_ms = lat;
                ai_raw = raw_opt;
                if let Some(ai_prof) = ai_prof_opt {
                    ai_status = "ok".into();
                    if p.profile.physical_state == "unknown" && ai_prof.physical_state != "unknown" {
                        p.profile.physical_state = ai_prof.physical_state;
                    }
                    merge_unique(&mut p.profile.hazard_tags, &ai_prof.hazard_tags);
                    merge_unique(&mut p.profile.controlled_tags, &ai_prof.controlled_tags);
                    merge_unique(&mut p.profile.storage_flags, &ai_prof.storage_flags);
                    if p.profile.temp_min_c.is_none() {
                        p.profile.temp_min_c = ai_prof.temp_min_c;
                    }
                    if p.profile.temp_max_c.is_none() {
                        p.profile.temp_max_c = ai_prof.temp_max_c;
                    }
                    p.profile.source = "ai_assisted".into();
                    p.profile.confidence = ai_prof.confidence;
                    p.profile.reason = format!("AI 辅助识别（请核对标签/SDS）：{}", ai_prof.reason);
                } else {
                    ai_status = "degraded".into();
                    ai_error = err;
                }
            }
        }

        let item_id = p.item_id;
        let catalog_id = p.catalog_id;
        let region_id = p.region_id;
        let preferred_room_id = p.preferred_room_id;
        let profile = p.profile;
        let cas_l = p.cas.trim().to_lowercase();
        let (recs, restricted_missing, skipped_conflict) = evaluate_candidates(
            &profile,
            catalog_id,
            &cas_l,
            region_id,
            preferred_room_id,
            &candidates,
            &incompats,
            top_n,
        );

        let mut global_warnings: Vec<String> = Vec::new();
        if !rules_configured {
            global_warnings.push("尚未配置库位规则，请继续手动选择或前往「库位管理」配置".into());
        } else if restricted_missing {
            global_warnings.push("该试剂属管控/高毒/易制爆类，当前未找到已启用的管控专柜，请人工确认专柜或双人双锁隔离存放".into());
        } else if recs.is_empty() && skipped_conflict > 0 {
            global_warnings.push("现有已配置库位均与该试剂存在混放禁忌或禁放限制，请人工核对并单独隔离存放".into());
        } else if recs.is_empty() {
            global_warnings.push("暂无满足条件的已配置库位，请手动选择或先补充隔离暂存区规则".into());
        }

        let hazard_labels: Vec<Value> = profile
            .hazard_tags
            .iter()
            .map(|c| json!({ "code": c, "label": hazard_label(c) }))
            .collect();
        let ctrl_labels: Vec<Value> = profile
            .controlled_tags
            .iter()
            .map(|c| json!({ "code": c, "label": controlled_label(c) }))
            .collect();
        let flag_labels: Vec<Value> = profile
            .storage_flags
            .iter()
            .map(|c| json!({ "code": c, "label": flag_label(c) }))
            .collect();

        results.push(json!({
            "itemId": item_id,
            "catalogId": catalog_id,
            "rulesConfigured": rules_configured,
            "profile": profile,
            "physicalStateLabel": state_label(&profile.physical_state),
            "confidenceLabel": confidence_label(&profile.confidence),
            "sourceLabel": source_label(&profile.source),
            "hazardTagLabels": hazard_labels,
            "controlledTagLabels": ctrl_labels,
            "storageFlagLabels": flag_labels,
            "recommendations": recs,
            "warnings": global_warnings,
            "aiStatus": ai_status,
            "aiStatusLabel": ai_status_label(&ai_status),
            "aiProvider": ai_provider,
            "aiLatencyMs": ai_latency_ms,
            "aiError": ai_error,
            "aiRawAttrs": ai_raw,
        }));
    }

    Ok(ajax_ok(json!({
        "rulesConfigured": rules_configured,
        "items": results,
    })))
}

// ============================================================================
// Live conflict check when user manually picks/changes a location
// ============================================================================

pub async fn check_location_conflict(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim();
    if location.is_empty() {
        return Ok(ajax_ok(json!({ "matchedPlace": false, "status": "ok", "warnings": [] })));
    }
    let norm = normalize_location_path(location);
    let catalog_id = body.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    let spec = body.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim();
    let unit = body.get("unit").and_then(|v| v.as_str()).unwrap_or("").trim();
    let cas_in = body.get("casNumber").and_then(|v| v.as_str()).unwrap_or("").trim();
    let storage_cond = body.get("storageConditions").and_then(|v| v.as_str()).unwrap_or("").trim();
    let haz_set = valid_hazard_set();
    let ctrl_set = valid_controlled_set();
    let flag_set = valid_flag_set();
    let _ = (&haz_set, &ctrl_set, &flag_set);
    let explicit_state_raw = body.get("physicalState").and_then(|v| v.as_str()).unwrap_or("").trim();
    let explicit_state = if explicit_state_raw.is_empty() {
        String::new()
    } else {
        validate_physical_state(explicit_state_raw, false)?
    };
    let explicit_haz = sanitize_code_list(body.get("hazardTags"), canonical_hazard_code, 20);
    let explicit_ctrl = sanitize_code_list(body.get("controlledTags"), canonical_controlled_code, 10);
    let explicit_flags = sanitize_code_list(body.get("storageFlags"), canonical_flag_code, 20);
    let explicit_tmin = parse_opt_f64(body.get("tempMinC"))?;
    let explicit_tmax = parse_opt_f64(body.get("tempMaxC"))?;
    let explicit_weight = parse_opt_f64(body.get("unitWeightG"))?;

    let conn = state.db.get().await?;
    let (candidates, incompats, _id_to_path) = load_candidates_and_incompats_ex(&conn, true).await?;
    let Some(c) = candidates.iter().find(|c| c.norm_path == norm) else {
        return Ok(ajax_ok(json!({ "matchedPlace": false, "status": "ok", "warnings": [] })));
    };
    let (profile, cas) = resolve_local_profile(
        &conn,
        catalog_id,
        name,
        spec,
        unit,
        cas_in,
        storage_cond,
        &explicit_state,
        &explicit_haz,
        &explicit_ctrl,
        &explicit_flags,
        explicit_tmin,
        explicit_tmax,
        explicit_weight,
    )
    .await?;

    let mut status = "ok";
    let mut warnings = Vec::new();
    if c.has_rule && profile.physical_state != "unknown" && c.physical_state != "any" && c.physical_state != profile.physical_state {
        status = "warn";
        warnings.push(format!(
            "物态不匹配：试剂为{}，该层设置为{}",
            state_label(&profile.physical_state),
            state_label(&c.physical_state)
        ));
    }
    if requires_restricted(&profile) && !c.is_restricted {
        status = "warn";
        warnings.push("该试剂属管控/高毒/易制爆类，所选位置未标记为管控专柜".into());
    }
    if !temp_ranges_compatible(profile.temp_min_c, profile.temp_max_c, c.temp_min_c, c.temp_max_c) {
        status = "warn";
        warnings.push("所选位置温湿度范围与该试剂储存温度要求不匹配".into());
    }
    if c.has_rule {
        for h in &profile.hazard_tags {
            if c.forbidden_hazards.contains(h) {
                status = "block";
                warnings.push(format!("所选位置禁放「{}」", hazard_label(h)));
            }
        }
        if !c.allowed_hazards.is_empty() && !profile.hazard_tags.iter().any(|h| c.allowed_hazards.contains(h)) {
            if status == "ok" {
                status = "warn";
            }
            let allowed_labels: Vec<&str> = c.allowed_hazards.iter().map(|h| hazard_label(h)).collect();
            warnings.push(format!("所选位置限定存放：{}", allowed_labels.join("、")));
        }
    }
    let mut item_all_haz = profile.hazard_tags.clone();
    merge_unique(&mut item_all_haz, &profile.controlled_tags);
    let neighbor_hazards = c.other_active_hazards(catalog_id, &cas.trim().to_lowercase());
    let (dyn_block, dyn_warns) = check_incompatibility(&item_all_haz, &neighbor_hazards, &incompats);
    if dyn_block {
        status = "block";
    } else if !dyn_warns.is_empty() && status == "ok" {
        status = "warn";
    }
    warnings.extend(dyn_warns);
    if let Some(cap) = c.capacity_limit {
        if c.active_batches >= cap as usize {
            if status == "ok" {
                status = "warn";
            }
            warnings.push(format!("该层当前在库 {} 批，已达设定容量上限 {cap}", c.active_batches));
        }
    }

    Ok(ajax_ok(json!({
        "matchedPlace": true,
        "placeId": c.id,
        "path": c.path,
        "status": status,
        "warnings": warnings,
        "occupancy": c.active_batches,
        "capacityLimit": c.capacity_limit,
    })))
}

// Optional helper used by arrivals.rs to persist confirmed material attributes when provided.
pub async fn maybe_persist_material_attrs<C: PgCached + Sync>(
    tx: &C,
    material_id: i64,
    attrs: &Value,
    actor: i64,
) -> Result<(), AppError> {
    let haz_set = valid_hazard_set();
    let ctrl_set = valid_controlled_set();
    let flag_set = valid_flag_set();
    let _ = (&haz_set, &ctrl_set, &flag_set);
    let p_state = match attrs.get("physicalState").and_then(|v| v.as_str()).unwrap_or("").trim() {
        "liquid" | "液" | "液体" => Some("liquid".to_string()),
        "solid" | "固" | "固体" => Some("solid".to_string()),
        "gas" | "气" | "气体" => Some("gas".to_string()),
        "unknown" | "未知" => Some("unknown".to_string()),
        _ => None,
    };
    let h_tags = sanitize_code_list(attrs.get("hazardTags"), canonical_hazard_code, 20);
    let c_tags = sanitize_code_list(attrs.get("controlledTags"), canonical_controlled_code, 10);
    let s_flags = sanitize_code_list(attrs.get("storageFlags"), canonical_flag_code, 20);
    let t_min = parse_opt_f64(attrs.get("tempMinC"))?;
    let t_max = parse_opt_f64(attrs.get("tempMaxC"))?;
    let unit_w = parse_opt_f64(attrs.get("unitWeightG"))?;
    let source = match attrs.get("source").and_then(|v| v.as_str()).unwrap_or("manual").trim() {
        "ai_confirmed" => "ai_confirmed",
        "dict" => "dict",
        _ => "manual",
    };
    if p_state.is_none() && h_tags.is_empty() && c_tags.is_empty() && s_flags.is_empty() && t_min.is_none() && t_max.is_none() && unit_w.is_none() {
        return Ok(());
    }
    let h_json = Value::Array(h_tags.into_iter().map(Value::String).collect());
    let c_json = Value::Array(c_tags.into_iter().map(Value::String).collect());
    let s_json = Value::Array(s_flags.into_iter().map(Value::String).collect());
    tx.execute_c(
        "UPDATE lab_material SET \
         physical_state = COALESCE($1, physical_state), \
         hazard_tags = CASE WHEN jsonb_array_length($2) > 0 THEN $2 ELSE hazard_tags END, \
         controlled_tags = CASE WHEN jsonb_array_length($3) > 0 THEN $3 ELSE controlled_tags END, \
         storage_flags = CASE WHEN jsonb_array_length($4) > 0 THEN $4 ELSE storage_flags END, \
         temp_min_c = COALESCE($5::float8::numeric, temp_min_c), \
         temp_max_c = COALESCE($6::float8::numeric, temp_max_c), \
         unit_weight_g = COALESCE($7::float8::numeric, unit_weight_g), \
         attr_source = $8, attr_verified_by = $9, attr_verified_at = now() \
         WHERE id = $10",
        &[&p_state, &h_json, &c_json, &s_json, &t_min, &t_max, &unit_w, &source, &actor, &material_id],
    )
    .await?;
    Ok(())
}

// ============================================================================
// Unit tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_candidate(id: i64, room_id: i64, path: &str, state: &str) -> PlaceCandidate {
        PlaceCandidate {
            id,
            room_id: Some(room_id),
            path: path.into(),
            norm_path: normalize_location_path(path),
            default_region_id: None,
            cabinet_type_name: "测试柜".into(),
            physical_state: state.into(),
            allowed_hazards: vec![],
            forbidden_hazards: vec![],
            special_flags: vec![],
            min_weight_g: None,
            max_weight_g: None,
            capacity_limit: None,
            is_restricted: false,
            is_quarantine: false,
            has_rule: true,
            priority: 100,
            temp_min_c: None,
            temp_max_c: None,
            active_batches: 0,
            active_material_ids: HashSet::new(),
            active_cas: HashSet::new(),
            active_hazards: HashSet::new(),
            active_item_hazards: Vec::new(),
        }
    }

    #[test]
    fn normalizes_paths_consistently() {
        assert_eq!(normalize_location_path("301室/液体柜A / 第3层 "), "301室 / 液体柜a / 第3层");
        assert!(is_summary_row_name("共 145 条记录"));
        assert!(is_summary_row_name("合计"));
        assert!(!is_summary_row_name("氯化钠"));
    }

    #[test]
    fn accepts_chinese_tags_and_preserves_slash_labels() {
        assert_eq!(
            split_csv_codes_preserving_slash("易燃、致癌/致畸/致突变、未知标签", canonical_hazard_code),
            vec!["flammable", "carcinogen"]
        );
        assert_eq!(
            split_csv_codes_preserving_slash("易制爆，高毒/剧毒", canonical_controlled_code),
            vec!["explosive_precursor", "highly_toxic"]
        );
        assert_eq!(
            split_csv_codes_preserving_slash("避光、PP防漏托盘、防漏托盘、通风", canonical_flag_code),
            vec!["light_sensitive", "secondary_tray", "ventilated"]
        );
        assert_eq!(validate_physical_state("液体", false).unwrap(), "liquid");
        assert_eq!(validate_physical_state("不限", true).unwrap(), "any");
        assert_eq!(validate_node_kind("试剂柜").unwrap(), "cabinet");
    }

    #[test]
    fn parses_chinese_ai_json_and_outputs_chinese_display() {
        let raw = json!({
            "物态": "液体",
            "危险标签": ["易燃", "挥发刺激", "非法标签"],
            "管控类别": ["易制爆"],
            "存储条件": ["避光", "防漏托盘", "通风"],
            "置信度": "高",
            "依据": "乙醇类挥发液体"
        });
        let p = whitelist_ai_json(&raw);
        assert_eq!(p.physical_state, "liquid");
        assert_eq!(p.hazard_tags, vec!["flammable", "volatile_irritant"]);
        assert_eq!(p.controlled_tags, vec!["explosive_precursor"]);
        assert_eq!(p.storage_flags, vec!["light_sensitive", "secondary_tray", "ventilated"]);
        assert_eq!(p.confidence, "medium");
        let disp = profile_to_chinese_json(&p);
        assert_eq!(disp["物态"], "液体");
        assert_eq!(disp["危险标签"], json!(["易燃", "挥发刺激"]));
        assert_eq!(disp["存储条件"], json!(["避光", "防漏托盘", "通风"]));
        assert_eq!(disp["置信度"], "中置信");
    }

    #[test]
    fn parses_spec_and_storage_conditions() {
        assert_eq!(parse_unit_spec("500mL", "瓶"), (Some(500.0), Some("liquid")));
        assert_eq!(parse_unit_spec("2.5kg", "桶"), (Some(2500.0), Some("solid")));
        let (tmin, tmax, flags) = parse_storage_conditions_text("2-8℃ 避光 密封防潮");
        assert_eq!((tmin, tmax), (Some(2.0), Some(8.0)));
        assert!(flags.contains(&"light_sensitive".to_string()));
        assert!(flags.contains(&"moisture_sensitive".to_string()));
        assert!(flags.contains(&"sealed_box".to_string()));
    }

    #[test]
    fn ai_whitelist_drops_invalid_tags_and_caps_confidence() {
        let raw = json!({
            "physicalState": "liquid",
            "hazards": ["flammable", "made_up_tag"],
            "controlled": ["explosive_precursor", "fake"],
            "storageHints": ["light_sensitive", "bad_hint"],
            "confidence": "high",
            "reason": "test"
        });
        let p = whitelist_ai_json(&raw);
        assert_eq!(p.physical_state, "liquid");
        assert_eq!(p.hazard_tags, vec!["flammable"]);
        assert_eq!(p.controlled_tags, vec!["explosive_precursor"]);
        assert_eq!(p.storage_flags, vec!["light_sensitive"]);
        assert_eq!(p.confidence, "medium");
    }

    #[test]
    fn dynamic_incompatibility_blocks_and_prefers_safe_shelf() {
        let mut s_acid = mk_candidate(10, 1, "301室 / 柜A / 第1层", "liquid");
        s_acid.active_hazards.insert("corrosive_acid".into());
        let s_safe = mk_candidate(11, 1, "301室 / 柜A / 第2层", "liquid");
        let incompats = vec![IncompatRule {
            hazard_a: "corrosive_acid".into(),
            hazard_b: "corrosive_base".into(),
            severity: "block".into(),
            reason: "酸碱禁混".into(),
        }];
        let base_prof = ChemicalProfile {
            physical_state: "liquid".into(),
            hazard_tags: vec!["corrosive_base".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (recs, restricted_missing, skipped) =
            evaluate_candidates(&base_prof, None, "", None, Some(1), &[s_acid, s_safe], &incompats, 3);
        assert!(!restricted_missing);
        assert_eq!(skipped, 1);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].place_id, 11);
    }

    #[test]
    fn controlled_item_reports_missing_restricted_cabinet() {
        let ordinary = mk_candidate(20, 1, "301室 / 普通固柜 / 第1层", "solid");
        let prof = ChemicalProfile {
            physical_state: "solid".into(),
            hazard_tags: vec!["highly_toxic".into()],
            controlled_tags: vec!["highly_toxic".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (recs, restricted_missing, _) =
            evaluate_candidates(&prof, None, "", None, None, &[ordinary], &[], 3);
        assert!(recs.is_empty());
        assert!(restricted_missing);
    }

    #[test]
    fn unknown_item_uses_quarantine_place_only() {
        let ordinary = mk_candidate(30, 1, "301室 / 普通柜 / 第1层", "any");
        let mut quar = mk_candidate(31, 1, "301室 / 暂存区", "any");
        quar.is_quarantine = true;
        let prof = ChemicalProfile {
            physical_state: "unknown".into(),
            confidence: "low".into(),
            source: "unknown".into(),
            ..Default::default()
        };
        let (recs, _, _) = evaluate_candidates(&prof, None, "", None, None, &[ordinary, quar], &[], 3);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].place_id, 31);
    }

    #[test]
    fn allowed_hazards_excludes_untagged_item_and_matches_tagged() {
        let mut ox_shelf = mk_candidate(40, 1, "301室 / 固体柜 / 第2层", "solid");
        ox_shelf.allowed_hazards = vec!["oxidizer".into()];
        let general_shelf = mk_candidate(41, 1, "301室 / 固体柜 / 第3层", "solid");

        let untagged_solid = ChemicalProfile {
            physical_state: "solid".into(),
            confidence: "low".into(),
            source: "spec_rule".into(),
            ..Default::default()
        };
        let (recs, _, _) = evaluate_candidates(&untagged_solid, None, "", None, None, &[ox_shelf.clone(), general_shelf.clone()], &[], 3);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].place_id, 41);

        let ox_solid = ChemicalProfile {
            physical_state: "solid".into(),
            hazard_tags: vec!["oxidizer".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (recs2, _, _) = evaluate_candidates(&ox_solid, None, "", None, None, &[ox_shelf, general_shelf], &[], 3);
        assert_eq!(recs2[0].place_id, 40);
    }

    #[test]
    fn cross_room_incompat_warn_still_applies_penalty() {
        let mut s_warn = mk_candidate(50, 2, "302室 / 柜B / 第1层", "liquid");
        s_warn.active_hazards.insert("corrosive_acid".into());
        let s_clean = mk_candidate(51, 2, "302室 / 柜B / 第2层", "liquid");
        let incompats = vec![IncompatRule {
            hazard_a: "corrosive_acid".into(),
            hazard_b: "flammable".into(),
            severity: "warn".into(),
            reason: "建议分置".into(),
        }];
        let prof = ChemicalProfile {
            physical_state: "liquid".into(),
            hazard_tags: vec!["flammable".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (recs, _, _) = evaluate_candidates(&prof, None, "", None, Some(1), &[s_warn, s_clean], &incompats, 3);
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].place_id, 51);
        assert!(recs[1].score < recs[0].score - 20.0);
    }

    #[test]
    fn self_incompatibility_excluded_for_same_material_or_cas() {
        let mut s = mk_candidate(60, 1, "301室 / 综合柜 / 第1层", "liquid");
        let mut self_tags = HashSet::new();
        self_tags.insert("flammable".into());
        self_tags.insert("oxidizer".into());
        s.active_hazards = self_tags.clone();
        s.active_item_hazards.push((101, "64-17-5".into(), self_tags));
        let incompats = vec![IncompatRule {
            hazard_a: "flammable".into(),
            hazard_b: "oxidizer".into(),
            severity: "block".into(),
            reason: "易燃与氧化禁混".into(),
        }];
        let prof = ChemicalProfile {
            physical_state: "liquid".into(),
            hazard_tags: vec!["flammable".into(), "oxidizer".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (same_recs, _, _) =
            evaluate_candidates(&prof, Some(101), "64-17-5", None, None, &[s.clone()], &incompats, 3);
        assert_eq!(same_recs.len(), 1);
        let (other_recs, _, skipped) =
            evaluate_candidates(&prof, Some(202), "67-56-1", None, None, &[s], &incompats, 3);
        assert!(other_recs.is_empty());
        assert_eq!(skipped, 1);
    }

    #[test]
    fn request_region_beats_other_room_same_item_and_prefers_same_item_inside_region() {
        let mut ldx = mk_candidate(60, 7, "流动相配置室 / 碱柜 / 第1层", "liquid");
        ldx.default_region_id = Some(5);
        ldx.active_material_ids.insert(38);
        let mut lh_empty = mk_candidate(61, 5, "理化室 / LH-2 / 碱舱", "liquid");
        lh_empty.default_region_id = Some(1);
        let mut lh_same = mk_candidate(62, 5, "理化室 / LH-2 / 碱舱2", "liquid");
        lh_same.default_region_id = Some(1);
        lh_same.active_material_ids.insert(38);
        let prof = ChemicalProfile {
            physical_state: "liquid".into(),
            hazard_tags: vec!["corrosive_base".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };

        // 1) Target region 1 has an empty compliant shelf -> beats region 5's existing same item
        let (recs, _, _) = evaluate_candidates(&prof, Some(38), "", Some(1), None, &[ldx.clone(), lh_empty.clone()], &[], 3);
        assert_eq!(recs[0].place_id, 61);
        assert!(!recs[0].cross_room_hint);
        assert!(recs[1].cross_room_hint);
        assert!(recs[1].warnings.iter().any(|w| w.contains("跨区域备选")));

        // 2) Inside target region 1, same-item shelf beats empty compliant shelf
        let (recs2, _, _) = evaluate_candidates(&prof, Some(38), "", Some(1), None, &[ldx, lh_empty, lh_same], &[], 3);
        assert_eq!(recs2[0].place_id, 62);
        assert_eq!(recs2[1].place_id, 61);
        assert_eq!(recs2[2].place_id, 60);

        // 3) No compliant restricted shelf in target region 1 -> warns missing in region
        let mut restricted_other = mk_candidate(63, 9, "危化库 / 专柜 / 第1层", "solid");
        restricted_other.default_region_id = Some(5);
        restricted_other.is_restricted = true;
        let ctrl_prof = ChemicalProfile {
            physical_state: "solid".into(),
            hazard_tags: vec!["highly_toxic".into()],
            controlled_tags: vec!["highly_toxic".into()],
            confidence: "high".into(),
            source: "chemical_dict".into(),
            ..Default::default()
        };
        let (recs3, _, _) = evaluate_candidates(&ctrl_prof, None, "", Some(1), None, &[restricted_other], &[], 3);
        assert_eq!(recs3.len(), 1);
        assert!(recs3[0].cross_room_hint);
        assert!(recs3[0].warnings.iter().any(|w| w.contains("无合规专柜")));
    }

    #[test]
    fn validates_ai_urls_and_extracts_json_variants() {
        assert_eq!(chat_completions_url("http://127.0.0.1:11434/"), "http://127.0.0.1:11434/v1/chat/completions");
        assert_eq!(chat_completions_url("http://127.0.0.1:11434/v1"), "http://127.0.0.1:11434/v1/chat/completions");
        assert_eq!(
            chat_completions_url("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1/chat/completions"
        );
        assert!(validate_http_url("ftp://example.com", "地址").is_err());
        assert!(validate_http_url("http://", "地址").is_err());
        assert!(validate_http_url("http://bad host/v1", "地址").is_err());
        assert_eq!(validate_http_url("http://192.168.1.50:11434/v1/", "地址").unwrap(), "http://192.168.1.50:11434/v1");

        assert!(extract_json_object("{\"ok\":true}").is_some());
        assert!(extract_json_object("```json\n{\"physicalState\":\"solid\"}\n```").is_some());
        assert!(extract_json_object("结果如下：{\"physicalState\":\"liquid\"} 以上").is_some());
        assert!(extract_json_object("no json here").is_none());
    }

    async fn spawn_mock_openai(status: u16, body: String) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{addr}/v1"), handle)
    }

    #[tokio::test]
    async fn ai_extract_falls_back_from_failing_primary_and_sanitizes_output() {
        let (bad_url, h1) = spawn_mock_openai(500, r#"{"error":"boom"}"#.into()).await;
        let ok_body = json!({
            "choices": [{
                "message": {
                    "content": "```json\n{\"physicalState\":\"solid\",\"hazards\":[\"oxidizer\",\"bogus\"],\"controlled\":[\"explosive_precursor\"],\"storageHints\":[\"dry_invalid\",\"moisture_sensitive\"],\"confidence\":\"high\",\"reason\":\"mock fallback\"}\n```"
                }
            }]
        })
        .to_string();
        let (good_url, h2) = spawn_mock_openai(200, ok_body).await;

        let cfg = EffectiveAiConfig {
            enabled: true,
            primary_label: "局域网主模型".into(),
            primary_base_url: bad_url,
            primary_model: "local-test".into(),
            primary_api_key: String::new(),
            fallback_enabled: true,
            fallback_label: "外网备用".into(),
            fallback_base_url: good_url,
            fallback_model: "cloud-test".into(),
            fallback_api_key: "sk-test-key".into(),
            timeout_ms: 3000,
            source: "database",
            updated_by: String::new(),
            updated_at: String::new(),
        };

        let (prof_opt, _raw, provider, latency, err) =
            run_ai_extract(&cfg, "高锰酸钾", "500g", "瓶", "7722-64-7", "", "").await;
        let _ = h1.await;
        let _ = h2.await;

        assert!(err.is_none(), "unexpected err: {err:?}");
        assert_eq!(provider, "外网备用");
        assert!(latency.is_some());
        let p = prof_opt.unwrap();
        assert_eq!(p.physical_state, "solid");
        assert_eq!(p.hazard_tags, vec!["oxidizer"]);
        assert_eq!(p.controlled_tags, vec!["explosive_precursor"]);
        assert_eq!(p.storage_flags, vec!["moisture_sensitive"]);
        assert_eq!(p.confidence, "medium");
        assert_eq!(p.source, "ai_assisted");
    }

    #[test]
    fn parse_unit_spec_handles_utf8_and_micro() {
        assert_eq!(parse_unit_spec("分析纯 500mL", "瓶"), (Some(500.0), Some("liquid")));
        assert_eq!(parse_unit_spec("优级纯500g", "瓶"), (Some(500.0), Some("solid")));
        assert_eq!(parse_unit_spec("500μL", "瓶"), (Some(0.5), Some("liquid")));
        assert_eq!(parse_unit_spec("10支/盒 500mL", "盒"), (Some(500.0), Some("liquid")));
        assert_eq!(parse_unit_spec("2.5 kg", "桶"), (Some(2500.0), Some("solid")));
    }
}
