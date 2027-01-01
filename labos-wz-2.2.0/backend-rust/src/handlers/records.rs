use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration as StdDuration;

use crate::{
    auth::AuthUser,
    db::{self, PgCached},
    error::AppError,
    handlers::{materials::extract_if_none_match, sso::resolve_sso_config_cached},
    state::AppState,
};

const VALID_MODULES: &[&str] = &[
    "archives",
    "templates",
    "finance",
    "assets",
    "materials",
    "quality",
    "people",
    "contracts",
];
const MAX_SERVICE_FILE_BYTES: usize = 5 * 1024 * 1024;

fn checked_add_cycle(date: NaiveDate, cycle_days: i32) -> Result<NaiveDate, AppError> {
    if !(1..=36500).contains(&cycle_days) {
        return Err(AppError::bad("维护周期天数须在 1 到 36500 之间"));
    }
    date.checked_add_signed(Duration::days(i64::from(cycle_days)))
        .ok_or_else(|| AppError::bad("维护周期超出有效日期范围"))
}

#[derive(Serialize)]
struct CalibrationDto {
    status: &'static str,
    due_on: String,
    source: &'static str,
}

#[derive(Serialize)]
struct RecordDto {
    id: i64,
    module: String,
    section: String,
    title: String,
    code: String,
    category: String,
    status: String,
    owner: String,
    due_date: String,
    amount: f64,
    quantity: f64,
    data: Value,
    version: i32,
    created_at: String,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance_cycle_days: Option<Option<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance_warn_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_maintenance_on: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_maintenance_on: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    labflow_instrument_code: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maintenance_days_remaining: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    calibration: Option<CalibrationDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repair_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repair_cost_total: Option<f64>,
}

fn validate_module(m: &str) -> Result<&str, AppError> {
    if VALID_MODULES.contains(&m) {
        Ok(m)
    } else {
        Err(AppError::bad("记录模块无效"))
    }
}

fn require_record_perm(auth: &AuthUser, module: &str, action: &str) -> Result<(), AppError> {
    let key = format!("records:{module}:{action}");
    if auth.has_permi(&key) {
        Ok(())
    } else {
        Err(AppError::forbidden("没有该记录模块的操作权限"))
    }
}

fn require_any_record_perm(auth: &AuthUser, action: &str) -> Result<(), AppError> {
    if VALID_MODULES
        .iter()
        .any(|m| auth.has_permi(&format!("records:{m}:{action}")))
    {
        Ok(())
    } else {
        Err(AppError::forbidden("没有该记录模块的操作权限"))
    }
}

fn parse_optional_date(s: Option<&str>) -> Result<Option<NaiveDate>, AppError> {
    match s.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) => NaiveDate::parse_from_str(v, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| AppError::bad("日期格式应为 YYYY-MM-DD")),
    }
}

fn yuan_to_cents(v: Option<&Value>) -> Result<i64, AppError> {
    match v {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(n)) => {
            let f = n
                .as_f64()
                .ok_or_else(|| AppError::bad("金额格式无效"))?;
            Ok((f * 100.0).round() as i64)
        }
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(0)
            } else {
                let f: f64 = t
                    .parse()
                    .map_err(|_| AppError::bad("金额格式无效"))?;
                Ok((f * 100.0).round() as i64)
            }
        }
        _ => Err(AppError::bad("金额格式无效")),
    }
}

fn qty_to_milli(v: Option<&Value>) -> Result<i64, AppError> {
    match v {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(n)) => {
            let f = n
                .as_f64()
                .ok_or_else(|| AppError::bad("数量格式无效"))?;
            Ok((f * 1000.0).round() as i64)
        }
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(0)
            } else {
                let f: f64 = t
                    .parse()
                    .map_err(|_| AppError::bad("数量格式无效"))?;
                Ok((f * 1000.0).round() as i64)
            }
        }
        _ => Err(AppError::bad("数量格式无效")),
    }
}

fn compute_maintenance_state(
    next_on: Option<NaiveDate>,
    warn_days: i32,
    today: NaiveDate,
) -> (&'static str, Option<i64>) {
    match next_on {
        None => ("unset", None),
        Some(d) => {
            let diff = (d - today).num_days();
            let state = if diff < 0 {
                "overdue"
            } else if diff <= i64::from(warn_days.max(0)) {
                "due_soon"
            } else {
                "normal"
            };
            (state, Some(diff))
        }
    }
}

async fn fetch_record_dto<C: PgCached + Sync>(conn: &C, id: i64) -> Result<Option<RecordDto>, AppError> {
    let row = conn
        .query_opt_c(
            "SELECT r.id, r.module, r.section, r.title, r.code, r.category, r.status, r.owner, \
             to_char(r.due_date, 'YYYY-MM-DD') AS due_date, \
             r.amount_cents, r.quantity_m, r.data, r.version, \
             to_char(r.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS created_at, \
             to_char(r.updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS updated_at, \
             r.maintenance_cycle_days, r.maintenance_warn_days, \
             r.last_maintenance_on, r.next_maintenance_on, r.labflow_instrument_code \
             FROM lab_record r WHERE r.id = $1 AND r.deleted_at IS NULL",
            &[&id],
        )
        .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    Ok(Some(row_to_record_dto(conn, &r).await?))
}

async fn row_to_record_dto<C: PgCached + Sync>(
    conn: &C,
    r: &tokio_postgres::Row,
) -> Result<RecordDto, AppError> {
    let id: i64 = r.get(0);
    let module: String = r.get(1);
    let data_str: String = r.get(11);
    let data_val: Value = serde_json::from_str(&data_str).unwrap_or_else(|_| json!({}));
    let due_date: Option<String> = r.get(8);
    let amount_cents: i64 = r.get(9);
    let quantity_m: i64 = r.get(10);
    let cycle_days: Option<i32> = r.get(15);
    let warn_days: i32 = r.get(16);
    let last_maint: Option<NaiveDate> = r.get(17);
    let next_maint: Option<NaiveDate> = r.get(18);
    let labflow_code: Option<String> = r.get(19);

    let mut dto = RecordDto {
        id,
        module: module.clone(),
        section: r.get(2),
        title: r.get(3),
        code: r.get(4),
        category: r.get(5),
        status: r.get(6),
        owner: r.get(7),
        due_date: due_date.clone().unwrap_or_default(),
        amount: amount_cents as f64 / 100.0,
        quantity: quantity_m as f64 / 1000.0,
        data: data_val.clone(),
        version: r.get(12),
        created_at: r.get(13),
        updated_at: r.get(14),
        maintenance_cycle_days: None,
        maintenance_warn_days: None,
        last_maintenance_on: None,
        next_maintenance_on: None,
        labflow_instrument_code: None,
        maintenance_state: None,
        maintenance_days_remaining: None,
        calibration: None,
        repair_count: None,
        repair_cost_total: None,
    };

    if module == "assets" {
        let today = Local::now().date_naive();
        let (maint_state, maint_days_remaining) =
            compute_maintenance_state(next_maint, warn_days, today);

        dto.maintenance_cycle_days = Some(cycle_days);
        dto.maintenance_warn_days = Some(warn_days);
        dto.last_maintenance_on = Some(last_maint.map(|d| d.format("%Y-%m-%d").to_string()));
        dto.next_maintenance_on = Some(next_maint.map(|d| d.format("%Y-%m-%d").to_string()));
        dto.labflow_instrument_code = Some(labflow_code);
        dto.maintenance_state = Some(maint_state);
        dto.maintenance_days_remaining = Some(maint_days_remaining);

        // Calibration summary from active current calibration event or fallback to record data
        let cal_row = conn
            .query_opt_c(
                "SELECT to_char(next_due_on, 'YYYY-MM-DD'), outcome \
                 FROM lab_asset_service_event \
                 WHERE asset_id = $1 AND kind = 'calibration' AND is_current = true AND ended_at IS NULL \
                 ORDER BY id DESC LIMIT 1",
                &[&id],
            )
            .await?;
        let calibration = if let Some(cr) = cal_row {
            let cal_due: Option<String> = cr.get(0);
            let outcome: String = cr.get(1);
            let status = if outcome == "fail" {
                "expired"
            } else if let Some(ref d) = cal_due {
                if let Ok(nd) = NaiveDate::parse_from_str(d, "%Y-%m-%d") {
                    if nd < today {
                        "expired"
                    } else if (nd - today).num_days() <= 30 {
                        "soon"
                    } else {
                        "valid"
                    }
                } else {
                    "valid"
                }
            } else {
                "valid"
            };
            CalibrationDto {
                status,
                due_on: cal_due.unwrap_or_default(),
                source: "history",
            }
        } else {
            let rec_due = data_val
                .get("calibration_due")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let due_str = if rec_due.is_empty() {
                due_date.unwrap_or_default()
            } else {
                rec_due
            };
            let status = if let Ok(nd) = NaiveDate::parse_from_str(&due_str, "%Y-%m-%d") {
                if nd < today {
                    "expired"
                } else if (nd - today).num_days() <= 30 {
                    "soon"
                } else {
                    "valid"
                }
            } else {
                "none"
            };
            CalibrationDto {
                status,
                due_on: due_str,
                source: "record",
            }
        };
        dto.calibration = Some(calibration);

        // Repair summary
        let rep_row = conn
            .query_one_c(
                "SELECT COUNT(*)::bigint, COALESCE(SUM(repair_cost_cents), 0)::bigint \
                 FROM lab_asset_service_event \
                 WHERE asset_id = $1 AND kind = 'repair' AND ended_at IS NULL",
                &[&id],
            )
            .await?;
        dto.repair_count = Some(rep_row.get::<_, i64>(0));
        dto.repair_cost_total = Some(rep_row.get::<_, i64>(1) as f64 / 100.0);
    }

    Ok(dto)
}

async fn rows_to_record_dtos_batch<C: PgCached + Sync>(
    conn: &C,
    rows: Vec<tokio_postgres::Row>,
    module: &str,
) -> Result<Vec<RecordDto>, AppError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let today = Local::now().date_naive();
    let mut cal_map: std::collections::HashMap<i64, (Option<String>, String)> =
        std::collections::HashMap::new();
    let mut rep_map: std::collections::HashMap<i64, (i64, i64)> =
        std::collections::HashMap::new();

    if module == "assets" {
        let asset_ids: Vec<i64> = rows.iter().map(|r| r.get(0)).collect();
        let cal_rows = conn
            .query_c(
                "SELECT DISTINCT ON (asset_id) asset_id, to_char(next_due_on, 'YYYY-MM-DD'), outcome \
                 FROM lab_asset_service_event \
                 WHERE asset_id = ANY($1) AND kind = 'calibration' AND is_current = true AND ended_at IS NULL \
                 ORDER BY asset_id, id DESC",
                &[&asset_ids],
            )
            .await?;
        cal_map.reserve(cal_rows.len());
        for cr in cal_rows {
            cal_map.insert(cr.get(0), (cr.get(1), cr.get(2)));
        }

        let rep_rows = conn
            .query_c(
                "SELECT asset_id, COUNT(*)::bigint, COALESCE(SUM(repair_cost_cents), 0)::bigint \
                 FROM lab_asset_service_event \
                 WHERE asset_id = ANY($1) AND kind = 'repair' AND ended_at IS NULL \
                 GROUP BY asset_id",
                &[&asset_ids],
            )
            .await?;
        rep_map.reserve(rep_rows.len());
        for rr in rep_rows {
            rep_map.insert(rr.get(0), (rr.get(1), rr.get(2)));
        }
    }

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: i64 = r.get(0);
        let row_mod: String = r.get(1);
        let data_str: String = r.get(11);
        let data_val: Value = serde_json::from_str(&data_str).unwrap_or_else(|_| json!({}));
        let due_date: Option<String> = r.get(8);
        let amount_cents: i64 = r.get(9);
        let quantity_m: i64 = r.get(10);
        let cycle_days: Option<i32> = r.get(15);
        let warn_days: i32 = r.get(16);
        let last_maint: Option<NaiveDate> = r.get(17);
        let next_maint: Option<NaiveDate> = r.get(18);
        let labflow_code: Option<String> = r.get(19);

        let mut dto = RecordDto {
            id,
            module: row_mod.clone(),
            section: r.get(2),
            title: r.get(3),
            code: r.get(4),
            category: r.get(5),
            status: r.get(6),
            owner: r.get(7),
            due_date: due_date.clone().unwrap_or_default(),
            amount: amount_cents as f64 / 100.0,
            quantity: quantity_m as f64 / 1000.0,
            data: data_val.clone(),
            version: r.get(12),
            created_at: r.get(13),
            updated_at: r.get(14),
            maintenance_cycle_days: None,
            maintenance_warn_days: None,
            last_maintenance_on: None,
            next_maintenance_on: None,
            labflow_instrument_code: None,
            maintenance_state: None,
            maintenance_days_remaining: None,
            calibration: None,
            repair_count: None,
            repair_cost_total: None,
        };

        if row_mod == "assets" {
            let (maint_state, maint_days_remaining) =
                compute_maintenance_state(next_maint, warn_days, today);

            dto.maintenance_cycle_days = Some(cycle_days);
            dto.maintenance_warn_days = Some(warn_days);
            dto.last_maintenance_on = Some(last_maint.map(|d| d.format("%Y-%m-%d").to_string()));
            dto.next_maintenance_on = Some(next_maint.map(|d| d.format("%Y-%m-%d").to_string()));
            dto.labflow_instrument_code = Some(labflow_code);
            dto.maintenance_state = Some(maint_state);
            dto.maintenance_days_remaining = Some(maint_days_remaining);

            let calibration = if let Some((cal_due, outcome)) = cal_map.remove(&id) {
                let status = if let Some(ref d) = cal_due {
                    if let Ok(nd) = NaiveDate::parse_from_str(d, "%Y-%m-%d") {
                        if nd < today {
                            "expired"
                        } else if (nd - today).num_days() <= 30 {
                            "soon"
                        } else {
                            "valid"
                        }
                    } else {
                        "valid"
                    }
                } else if outcome == "fail" {
                    "expired"
                } else {
                    "valid"
                };
                CalibrationDto {
                    status,
                    due_on: cal_due.unwrap_or_default(),
                    source: "history",
                }
            } else {
                let rec_due = data_val
                    .get("calibration_due")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let due_str = if rec_due.is_empty() {
                    due_date.unwrap_or_default()
                } else {
                    rec_due
                };
                let status = if let Ok(nd) = NaiveDate::parse_from_str(&due_str, "%Y-%m-%d") {
                    if nd < today {
                        "expired"
                    } else if (nd - today).num_days() <= 30 {
                        "soon"
                    } else {
                        "valid"
                    }
                } else {
                    "none"
                };
                CalibrationDto {
                    status,
                    due_on: due_str,
                    source: "record",
                }
            };
            dto.calibration = Some(calibration);

            let (rep_cnt, rep_sum) = rep_map.remove(&id).unwrap_or((0, 0));
            dto.repair_count = Some(rep_cnt);
            dto.repair_cost_total = Some(rep_sum as f64 / 100.0);
        }

        out.push(dto);
    }

    Ok(out)
}

#[derive(Deserialize)]
pub struct ListRecordsQuery {
    pub module: String,
    pub q: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

pub async fn list_records(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListRecordsQuery>,
) -> Result<Response, AppError> {
    let module = validate_module(query.module.trim())?.to_string();
    require_record_perm(&auth, &module, "read")?;
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s));
    let from_date = parse_optional_date(query.from.as_deref())?;
    let to_date = parse_optional_date(query.to.as_deref())?;

    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT r.id, r.module, r.section, r.title, r.code, r.category, r.status, r.owner, \
             to_char(r.due_date, 'YYYY-MM-DD') AS due_date, \
             r.amount_cents, r.quantity_m, r.data, r.version, \
             to_char(r.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS created_at, \
             to_char(r.updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS updated_at, \
             r.maintenance_cycle_days, r.maintenance_warn_days, \
             r.last_maintenance_on, r.next_maintenance_on, r.labflow_instrument_code \
             FROM lab_record r \
             WHERE r.deleted_at IS NULL AND r.module = $1 \
             AND ($2::text IS NULL OR (r.title ILIKE $2 OR r.code ILIKE $2 OR r.category ILIKE $2 OR r.owner ILIKE $2 OR r.status ILIKE $2)) \
             AND ($3::date IS NULL OR COALESCE(r.due_date, r.updated_at::date) >= $3) \
             AND ($4::date IS NULL OR COALESCE(r.due_date, r.updated_at::date) <= $4) \
             ORDER BY r.updated_at DESC, r.id DESC",
            &[&module, &q_like, &from_date, &to_date],
        )
        .await?;
    let out = rows_to_record_dtos_batch(&conn, rows, &module).await?;
    drop(conn);

    Ok(Json(out).into_response())
}

pub async fn get_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    let conn = state.db.get().await?;
    let item = fetch_record_dto(&conn, id)
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    drop(conn);
    require_record_perm(&auth, &item.module, "read")?;
    Ok(Json(item).into_response())
}

#[derive(Deserialize)]
pub struct RecordUpsertPayload {
    pub module: String,
    pub section: Option<String>,
    pub title: String,
    pub code: Option<String>,
    pub category: Option<String>,
    pub status: Option<String>,
    pub owner: Option<String>,
    pub due_date: Option<String>,
    pub amount: Option<Value>,
    pub quantity: Option<Value>,
    pub data: Option<Value>,
    pub version: Option<i32>,
    pub maintenance_cycle_days: Option<i32>,
    pub maintenance_warn_days: Option<i32>,
    pub last_maintenance_on: Option<String>,
    pub next_maintenance_on: Option<String>,
    pub labflow_instrument_code: Option<String>,
}

pub async fn create_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<RecordUpsertPayload>,
) -> Result<Response, AppError> {
    let module = validate_module(payload.module.trim())?.to_string();
    require_record_perm(&auth, &module, "write")?;
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::bad("名称不能为空"));
    }
    let section = payload.section.unwrap_or_default();
    let code = payload.code.unwrap_or_default();
    let category = payload.category.unwrap_or_default();
    let status = payload
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("草稿")
        .to_string();
    let owner = payload.owner.unwrap_or_default();
    let due_date = parse_optional_date(payload.due_date.as_deref())?;
    let amount_cents = yuan_to_cents(payload.amount.as_ref())?;
    let quantity_m = qty_to_milli(payload.quantity.as_ref())?;
    let data_val = match payload.data {
        Some(Value::Object(m)) => Value::Object(m),
        None => json!({}),
        _ => return Err(AppError::bad("扩展字段 data 必须为对象")),
    };
    let data_str = serde_json::to_string(&data_val).unwrap_or_else(|_| "{}".to_string());
    let cycle_days = payload.maintenance_cycle_days.filter(|&d| d > 0);
    if let Some(cd) = cycle_days {
        if cd > 36500 {
            return Err(AppError::bad("维护周期天数须在 1 到 36500 之间"));
        }
    }
    let warn_days = payload.maintenance_warn_days.unwrap_or(15).max(1);
    let last_maint = parse_optional_date(payload.last_maintenance_on.as_deref())?;
    let mut next_maint = parse_optional_date(payload.next_maintenance_on.as_deref())?;
    if next_maint.is_none() {
        if let (Some(lm), Some(cd)) = (last_maint, cycle_days) {
            next_maint = Some(checked_add_cycle(lm, cd)?);
        }
    }
    let labflow_code = payload
        .labflow_instrument_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let conn = state.db.get().await?;
    let row = conn
        .query_one_c(
            "INSERT INTO lab_record \
             (module, section, title, code, category, status, owner, due_date, amount_cents, quantity_m, data, created_by, \
              maintenance_cycle_days, maintenance_warn_days, last_maintenance_on, next_maintenance_on, labflow_instrument_code) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17) \
             RETURNING id, module, section, title, code, category, status, owner, \
                       to_char(due_date, 'YYYY-MM-DD'), amount_cents, quantity_m, data, version, \
                       to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
                       to_char(updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
                       maintenance_cycle_days, maintenance_warn_days, last_maintenance_on, next_maintenance_on, labflow_instrument_code",
            &[
                &module,
                &section,
                &title,
                &code,
                &category,
                &status,
                &owner,
                &due_date,
                &amount_cents,
                &quantity_m,
                &data_str,
                &uid,
                &cycle_days,
                &warn_days,
                &last_maint,
                &next_maint,
                &labflow_code,
            ],
        )
        .await?;
    let id: i64 = row.get(0);
    db::audit_event(
        &conn,
        "create",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        &format!("module={} title={}", module, title),
    )
    .await?;
    let created = row_to_record_dto(&conn, &row).await?;
    drop(conn);

    Ok(Json(created).into_response())
}

pub async fn update_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(payload): Json<RecordUpsertPayload>,
) -> Result<Response, AppError> {
    if id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    let module = validate_module(payload.module.trim())?.to_string();
    require_record_perm(&auth, &module, "write")?;
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::bad("名称不能为空"));
    }
    let section = payload.section.unwrap_or_default();
    let code = payload.code.unwrap_or_default();
    let category = payload.category.unwrap_or_default();
    let status = payload
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("草稿")
        .to_string();
    let owner = payload.owner.unwrap_or_default();
    let due_date = parse_optional_date(payload.due_date.as_deref())?;
    let amount_cents = yuan_to_cents(payload.amount.as_ref())?;
    let quantity_m = qty_to_milli(payload.quantity.as_ref())?;
    let data_val = match payload.data {
        Some(Value::Object(m)) => Value::Object(m),
        None => json!({}),
        _ => return Err(AppError::bad("扩展字段 data 必须为对象")),
    };
    let data_str = serde_json::to_string(&data_val).unwrap_or_else(|_| "{}".to_string());
    let expected_ver = payload.version;
    let cycle_days = payload.maintenance_cycle_days.filter(|&d| d > 0);
    if let Some(cd) = cycle_days {
        if cd > 36500 {
            return Err(AppError::bad("维护周期天数须在 1 到 36500 之间"));
        }
    }
    let warn_days = payload.maintenance_warn_days.map(|w| w.max(1));
    let last_maint = parse_optional_date(payload.last_maintenance_on.as_deref())?;
    let mut next_maint = parse_optional_date(payload.next_maintenance_on.as_deref())?;
    if next_maint.is_none() {
        if let (Some(lm), Some(cd)) = (last_maint, cycle_days) {
            next_maint = Some(checked_add_cycle(lm, cd)?);
        }
    }
    let labflow_code = payload
        .labflow_instrument_code
        .as_deref()
        .map(str::trim)
        .map(|s| if s.is_empty() { None } else { Some(s.to_string()) });
    let has_labflow = labflow_code.is_some();
    let labflow_val = labflow_code.flatten();

    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let conn = state.db.get().await?;
    let cur = conn
        .query_opt_c(
            "SELECT version, module FROM lab_record WHERE id = $1 AND deleted_at IS NULL",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    let cur_ver: i32 = cur.get(0);
    let cur_mod: String = cur.get(1);
    if cur_mod != module {
        return Err(AppError::bad("记录不属于当前模块"));
    }
    if let Some(ev) = expected_ver {
        if ev != cur_ver {
            return Err(AppError::conflict("记录已被其他人修改，请刷新后重试"));
        }
    }
    let row = conn
        .query_opt_c(
            "UPDATE lab_record SET section = $2, title = $3, code = $4, category = $5, status = $6, \
             owner = $7, due_date = $8, amount_cents = $9, quantity_m = $10, data = $11, \
             maintenance_cycle_days = COALESCE($12, maintenance_cycle_days), \
             maintenance_warn_days = COALESCE($13, maintenance_warn_days), \
             last_maintenance_on = COALESCE($14, last_maintenance_on), \
             next_maintenance_on = COALESCE($15, next_maintenance_on), \
             labflow_instrument_code = CASE WHEN $16 THEN $17 ELSE labflow_instrument_code END, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 AND module = $18 AND deleted_at IS NULL AND ($19::int IS NULL OR version = $19) \
             RETURNING id, module, section, title, code, category, status, owner, \
                       to_char(due_date, 'YYYY-MM-DD'), amount_cents, quantity_m, data, version, \
                       to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
                       to_char(updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
                       maintenance_cycle_days, maintenance_warn_days, last_maintenance_on, next_maintenance_on, labflow_instrument_code",
            &[
                &id,
                &section,
                &title,
                &code,
                &category,
                &status,
                &owner,
                &due_date,
                &amount_cents,
                &quantity_m,
                &data_str,
                &cycle_days,
                &warn_days,
                &last_maint,
                &next_maint,
                &has_labflow,
                &labflow_val,
                &module,
                &expected_ver,
            ],
        )
        .await?
        .ok_or_else(|| AppError::conflict("记录已被其他人修改，请刷新后重试"))?;
    db::audit_event(
        &conn,
        "update",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        &format!("module={} title={}", module, title),
    )
    .await?;
    let updated = row_to_record_dto(&conn, &row).await?;
    drop(conn);

    Ok(Json(updated).into_response())
}

pub async fn delete_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    if id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    require_any_record_perm(&auth, "delete")?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let mod_row = conn
        .query_opt_c("SELECT module FROM lab_record WHERE id = $1 AND deleted_at IS NULL", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在或已删除"))?;
    let rec_mod: String = mod_row.get(0);
    require_record_perm(&auth, &rec_mod, "delete")?;
    let affected = conn
        .execute_c(
            "UPDATE lab_record SET deleted_at = now(), updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
            &[&id],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("记录不存在或已删除"));
    }
    db::audit_event(
        &conn,
        "delete",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        "soft delete to trash",
    )
    .await?;
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct MaintenanceAlertsQuery {
    pub days: Option<i32>,
}

pub async fn maintenance_alerts(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<MaintenanceAlertsQuery>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    let override_days = q.days.filter(|&d| d > 0);
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT r.id, r.title, r.code, r.owner, r.status, \
             r.maintenance_cycle_days, r.maintenance_warn_days, \
             r.last_maintenance_on, r.next_maintenance_on, r.labflow_instrument_code \
             FROM lab_record r \
             WHERE r.deleted_at IS NULL AND r.module = 'assets' AND r.next_maintenance_on IS NOT NULL \
             AND r.next_maintenance_on <= (CURRENT_DATE + COALESCE($1::int, r.maintenance_warn_days)) \
             ORDER BY r.next_maintenance_on ASC, r.id ASC",
            &[&override_days],
        )
        .await?;
    drop(conn);
    let today = Local::now().date_naive();
    let mut overdue = 0i64;
    let mut due_soon = 0i64;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let warn_days: i32 = r.get(6);
        let last_on: Option<NaiveDate> = r.get(7);
        let next_on: Option<NaiveDate> = r.get(8);
        let (state_str, days_rem) =
            compute_maintenance_state(next_on, override_days.unwrap_or(warn_days), today);
        if state_str == "overdue" {
            overdue += 1;
        } else {
            due_soon += 1;
        }
        items.push(json!({
            "id": r.get::<_, i64>(0),
            "title": r.get::<_, String>(1),
            "code": r.get::<_, String>(2),
            "owner": r.get::<_, String>(3),
            "status": r.get::<_, String>(4),
            "maintenance_cycle_days": r.get::<_, Option<i32>>(5),
            "maintenance_warn_days": warn_days,
            "last_maintenance_on": last_on.map(|d| d.format("%Y-%m-%d").to_string()),
            "next_maintenance_on": next_on.map(|d| d.format("%Y-%m-%d").to_string()),
            "labflow_instrument_code": r.get::<_, Option<String>>(9),
            "maintenance_state": state_str,
            "days_remaining": days_rem,
        }));
    }
    Ok(Json(json!({
        "overdue": overdue,
        "due_soon": due_soon,
        "total": items.len(),
        "items": items,
    })))
}

#[derive(Deserialize)]
pub struct MaintenanceCyclePayload {
    pub maintenance_cycle_days: Option<i32>,
    pub maintenance_warn_days: Option<i32>,
    pub last_maintenance_on: Option<String>,
    pub next_maintenance_on: Option<String>,
    pub labflow_instrument_code: Option<String>,
}

pub async fn update_maintenance_cycle(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(payload): Json<MaintenanceCyclePayload>,
) -> Result<Response, AppError> {
    require_record_perm(&auth, "assets", "write")?;
    if id <= 0 {
        return Err(AppError::bad("设备编号无效"));
    }
    let cycle_days = payload.maintenance_cycle_days.filter(|&d| d > 0);
    if let Some(cd) = cycle_days {
        if cd > 36500 {
            return Err(AppError::bad("维护周期天数须在 1 到 36500 之间"));
        }
    }
    let warn_days = payload.maintenance_warn_days.unwrap_or(15).max(1);
    let last_maint = parse_optional_date(payload.last_maintenance_on.as_deref())?;
    let mut next_maint = parse_optional_date(payload.next_maintenance_on.as_deref())?;
    if next_maint.is_none() {
        if let (Some(lm), Some(cd)) = (last_maint, cycle_days) {
            next_maint = Some(checked_add_cycle(lm, cd)?);
        }
    }
    let labflow_code = payload
        .labflow_instrument_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let conn = state.db.get().await?;
    let affected = conn
        .execute_c(
            "UPDATE lab_record SET maintenance_cycle_days = $2, maintenance_warn_days = $3, \
             last_maintenance_on = $4, next_maintenance_on = $5, labflow_instrument_code = $6, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 AND module = 'assets' AND deleted_at IS NULL",
            &[
                &id,
                &cycle_days,
                &warn_days,
                &last_maint,
                &next_maint,
                &labflow_code,
            ],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("设备台账记录不存在"));
    }
    db::audit_event(
        &conn,
        "update_maintenance_cycle",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        &format!(
            "cycle_days={:?} warn_days={} next={:?} labflow={:?}",
            cycle_days, warn_days, next_maint, labflow_code
        ),
    )
    .await?;
    let updated = fetch_record_dto(&conn, id)
        .await?
        .ok_or_else(|| AppError::internal("读取设备失败"))?;
    drop(conn);

    Ok(Json(updated).into_response())
}

pub async fn list_asset_lifecycle_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(asset_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    if asset_id <= 0 {
        return Err(AppError::bad("设备编号无效"));
    }
    let asset_id_str = asset_id.to_string();
    let conn = state.db.get().await?;
    let exists = conn
        .query_opt_c(
            "SELECT 1 FROM lab_record WHERE id = $1 AND module = 'assets' AND deleted_at IS NULL",
            &[&asset_id],
        )
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("设备台账记录不存在"));
    }
    let list = conn
        .query_c(
            "SELECT id, action, display_name, detail, \
             to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS created_at \
             FROM lab_audit_event \
             WHERE entity = 'lab_record' AND entity_id = $1 \
             ORDER BY id DESC LIMIT 50",
            &[&asset_id_str],
        )
        .await?;
    drop(conn);
    let rows: Vec<Value> = list
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stage": r.get::<_, String>(1),
                "actor": r.get::<_, String>(2),
                "note": r.get::<_, String>(3),
                "created_at": r.get::<_, String>(4),
            })
        })
        .collect();
    Ok(Json(Value::Array(rows)))
}

#[derive(Deserialize)]
pub struct ServiceHistoryQuery {
    pub kind: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

async fn load_service_files_batch<C: PgCached + Sync>(
    conn: &C,
    event_ids: &[i64],
) -> Result<std::collections::HashMap<i64, Vec<Value>>, AppError> {
    let mut map: std::collections::HashMap<i64, Vec<Value>> = std::collections::HashMap::new();
    if event_ids.is_empty() {
        return Ok(map);
    }
    let rows = conn
        .query_c(
            "SELECT event_id, id, original_name, COALESCE(size_bytes, octet_length(content))::bigint AS size, \
             to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS created_at, \
             replaces_id \
             FROM lab_asset_service_file WHERE event_id = ANY($1) ORDER BY event_id ASC, id ASC",
            &[&event_ids],
        )
        .await?;
    for r in rows {
        let eid: i64 = r.get(0);
        map.entry(eid).or_default().push(json!({
            "id": r.get::<_, i64>(1),
            "original_name": r.get::<_, String>(2),
            "size": r.get::<_, i64>(3),
            "created_at": r.get::<_, String>(4),
            "replaces_id": r.get::<_, Option<i64>>(5),
        }));
    }
    Ok(map)
}

pub async fn list_service_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(asset_id): Path<i64>,
    Query(q): Query<ServiceHistoryQuery>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    if asset_id <= 0 {
        return Err(AppError::bad("设备编号无效"));
    }
    let kind_filter = match q.kind.as_deref().map(str::trim) {
        None | Some("") | Some("all") => None,
        Some("calibration") => Some("calibration".to_string()),
        Some("maintenance") => Some("maintenance".to_string()),
        Some("repair") => Some("repair".to_string()),
        Some(_) => return Err(AppError::bad("履历类型无效")),
    };
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;

    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c(
            "SELECT COUNT(*)::bigint FROM lab_asset_service_event \
             WHERE asset_id = $1 AND ($2::text IS NULL OR kind = $2)",
            &[&asset_id, &kind_filter],
        )
        .await?
        .get(0);

    let rows = conn
        .query_c(
            "SELECT e.id, e.kind, to_char(e.occurred_on, 'YYYY-MM-DD'), e.organization, e.outcome, \
             e.reference_no, to_char(e.next_due_on, 'YYYY-MM-DD'), e.fault, e.work_done, e.note, \
             e.is_current, COALESCE(NULLIF(u.nick_name,''), u.user_name) AS actor, \
             to_char(e.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
             to_char(e.ended_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS'), \
             COALESCE(NULLIF(eu.nick_name,''), eu.user_name) AS ended_actor, \
             e.end_reason, e.replaces_id, rep.id AS replaced_by, e.repair_cost_cents \
             FROM lab_asset_service_event e \
             JOIN sys_user u ON u.user_id = e.created_by \
             LEFT JOIN sys_user eu ON eu.user_id = e.ended_by \
             LEFT JOIN lab_asset_service_event rep ON rep.replaces_id = e.id \
             WHERE e.asset_id = $1 AND ($2::text IS NULL OR e.kind = $2) \
             ORDER BY e.occurred_on DESC, e.id DESC \
             LIMIT $3 OFFSET $4",
            &[&asset_id, &kind_filter, &page_size, &offset],
        )
        .await?;

    let event_ids: Vec<i64> = rows.iter().map(|r| r.get(0)).collect();
    let mut files_map = load_service_files_batch(&conn, &event_ids).await?;
    drop(conn);

    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let eid: i64 = r.get(0);
        let files = files_map.remove(&eid).unwrap_or_default();
        let cost_cents: Option<i64> = r.get(18);
        items.push(json!({
            "id": eid,
            "kind": r.get::<_, String>(1),
            "occurred_on": r.get::<_, String>(2),
            "organization": r.get::<_, String>(3),
            "outcome": r.get::<_, String>(4),
            "reference_no": r.get::<_, String>(5),
            "next_due_on": r.get::<_, Option<String>>(6).unwrap_or_default(),
            "fault": r.get::<_, String>(7),
            "work_done": r.get::<_, String>(8),
            "note": r.get::<_, String>(9),
            "is_current": r.get::<_, bool>(10),
            "actor": r.get::<_, String>(11),
            "created_at": r.get::<_, String>(12),
            "ended_at": r.get::<_, Option<String>>(13),
            "ended_actor": r.get::<_, Option<String>>(14),
            "end_reason": r.get::<_, Option<String>>(15),
            "replaces_id": r.get::<_, Option<i64>>(16),
            "replaced_by": r.get::<_, Option<i64>>(17),
            "repair_cost": cost_cents.map(|c| c as f64 / 100.0),
            "repair_cost_cents": cost_cents,
            "files": files,
        }));
    }

    Ok(Json(json!({
        "items": items,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Deserialize)]
pub struct ServiceDraftPayload {
    pub kind: String,
    pub occurred_on: String,
    pub organization: Option<String>,
    pub outcome: String,
    pub reference_no: Option<String>,
    pub next_due_on: Option<String>,
    pub fault: Option<String>,
    pub work_done: Option<String>,
    pub note: Option<String>,
    pub repair_cost: Option<Value>,
    pub repair_cost_cents: Option<i64>,
    pub asset_version: Option<i32>,
    pub current: Option<bool>,
}

fn validate_service_kind(k: &str) -> Result<&str, AppError> {
    match k {
        "calibration" | "maintenance" | "repair" => Ok(k),
        _ => Err(AppError::bad("履历类型必须是 calibration/maintenance/repair")),
    }
}

async fn insert_service_event<C: PgCached + Sync>(
    conn: &C,
    asset_id: i64,
    draft: &ServiceDraftPayload,
    is_current: bool,
    replaces_id: Option<i64>,
    uid: i64,
) -> Result<i64, AppError> {
    let kind = validate_service_kind(draft.kind.trim())?;
    let occurred_on = NaiveDate::parse_from_str(draft.occurred_on.trim(), "%Y-%m-%d")
        .map_err(|_| AppError::bad("发生日期格式应为 YYYY-MM-DD"))?;
    let next_due_on = parse_optional_date(draft.next_due_on.as_deref())?;
    if let Some(nd) = next_due_on {
        if nd < occurred_on {
            return Err(AppError::bad("下次日期不能早于本次发生日期"));
        }
    }
    let organization = draft.organization.as_deref().unwrap_or("").trim().to_string();
    let outcome = draft.outcome.trim().to_string();
    if outcome.is_empty() {
        return Err(AppError::bad("结论/结果不能为空"));
    }
    let reference_no = draft.reference_no.as_deref().unwrap_or("").trim().to_string();
    let fault = draft.fault.as_deref().unwrap_or("").trim().to_string();
    let work_done = draft.work_done.as_deref().unwrap_or("").trim().to_string();
    let note = draft.note.as_deref().unwrap_or("").trim().to_string();
    let cost_cents = if let Some(c) = draft.repair_cost_cents {
        Some(c)
    } else if draft.repair_cost.is_some() {
        Some(yuan_to_cents(draft.repair_cost.as_ref())?)
    } else {
        None
    };
    if cost_cents.is_some_and(|c| c < 0) {
        return Err(AppError::bad("维修费用不能为负数"));
    }
    match kind {
        "calibration" => {
            if organization.is_empty() {
                return Err(AppError::bad("校准/检定记录必须填写检定机构"));
            }
            if !matches!(outcome.as_str(), "pass" | "fail" | "pending") {
                return Err(AppError::bad("校准/检定结论无效，仅支持 pass / fail / pending"));
            }
            if !fault.is_empty() || !work_done.is_empty() {
                return Err(AppError::bad("校准/检定记录不应填写故障现象或维保内容"));
            }
        }
        "maintenance" => {
            if work_done.is_empty() {
                return Err(AppError::bad("保养维护记录必须填写维护内容"));
            }
            if !matches!(outcome.as_str(), "repaired" | "unrepaired" | "recheck") {
                return Err(AppError::bad("维护结果无效，仅支持 repaired / unrepaired / recheck"));
            }
        }
        "repair" => {
            if fault.is_empty() {
                return Err(AppError::bad("维修记录必须填写故障现象"));
            }
            if work_done.is_empty() {
                return Err(AppError::bad("维修记录必须填写维修内容"));
            }
            if !matches!(outcome.as_str(), "repaired" | "unrepaired" | "recheck") {
                return Err(AppError::bad("维修结果无效，仅支持 repaired / unrepaired / recheck"));
            }
        }
        _ => {}
    }

    if kind == "calibration" && is_current {
        conn.execute_c(
            "UPDATE lab_asset_service_event SET is_current = false \
             WHERE asset_id = $1 AND kind = 'calibration' AND is_current = true",
            &[&asset_id],
        )
        .await?;
    }

    let cal_current = kind == "calibration" && is_current;
    let row = conn
        .query_one_c(
            "INSERT INTO lab_asset_service_event \
             (asset_id, kind, occurred_on, organization, outcome, reference_no, next_due_on, \
              fault, work_done, note, is_current, created_by, replaces_id, repair_cost_cents) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id",
            &[
                &asset_id,
                &kind,
                &occurred_on,
                &organization,
                &outcome,
                &reference_no,
                &next_due_on,
                &fault,
                &work_done,
                &note,
                &cal_current,
                &uid,
                &replaces_id,
                &cost_cents,
            ],
        )
        .await?;
    let new_id: i64 = row.get(0);

    // Sync asset maintenance/calibration dates on lab_record
    if kind == "calibration" && is_current {
        if let Some(nd) = next_due_on {
            conn.execute_c(
                "UPDATE lab_record SET due_date = $2 WHERE id = $1",
                &[&asset_id, &nd],
            )
            .await?;
        }
    } else if kind == "maintenance" {
        let asset_row = conn
            .query_one_c(
                "SELECT maintenance_cycle_days FROM lab_record WHERE id = $1",
                &[&asset_id],
            )
            .await?;
        let cycle_days: Option<i32> = asset_row.get(0);
        let computed_next = match next_due_on {
            Some(nd) => Some(nd),
            None => match cycle_days.filter(|&d| d > 0) {
                Some(d) => Some(checked_add_cycle(occurred_on, d)?),
                None => None,
            },
        };
        conn.execute_c(
            "UPDATE lab_record SET last_maintenance_on = $2, \
             next_maintenance_on = COALESCE($3, next_maintenance_on) WHERE id = $1",
            &[&asset_id, &occurred_on, &computed_next],
        )
        .await?;
    }

    Ok(new_id)
}

pub async fn create_service_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(asset_id): Path<i64>,
    Json(payload): Json<ServiceDraftPayload>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "write")?;
    if asset_id <= 0 {
        return Err(AppError::bad("设备编号无效"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let asset = tx
        .query_opt_c(
            "SELECT version FROM lab_record WHERE id = $1 AND module = 'assets' AND deleted_at IS NULL FOR UPDATE",
            &[&asset_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("设备记录不存在"))?;
    let ver: i32 = asset.get(0);
    if let Some(ev) = payload.asset_version {
        if ev != ver {
            return Err(AppError::conflict("设备信息已更新，请核对最新状态后重试"));
        }
    }
    let is_cur = payload.current.unwrap_or(false);
    let eid = insert_service_event(&tx, asset_id, &payload, is_cur, None, uid).await?;
    tx.execute_c(
        "UPDATE lab_record SET version = version + 1, updated_at = now() WHERE id = $1",
        &[&asset_id],
    )
    .await?;
    db::audit_event(
        &tx,
        "create_service_history",
        "lab_asset_service_event",
        &eid.to_string(),
        uid,
        &uname,
        &format!("asset_id={} kind={}", asset_id, payload.kind),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(json!({ "id": eid })))
}

#[derive(Deserialize)]
pub struct EndServicePayload {
    pub asset_version: Option<i32>,
    pub reason: String,
    pub replacement: Option<ServiceDraftPayload>,
}

pub async fn end_service_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((asset_id, event_id)): Path<(i64, i64)>,
    Json(payload): Json<EndServicePayload>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "write")?;
    if asset_id <= 0 || event_id <= 0 {
        return Err(AppError::bad("编号无效"));
    }
    let reason = payload.reason.trim().to_string();
    if reason.is_empty() {
        return Err(AppError::bad("请填写原因"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let asset = tx
        .query_opt_c(
            "SELECT version FROM lab_record WHERE id = $1 AND module = 'assets' AND deleted_at IS NULL FOR UPDATE",
            &[&asset_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("设备记录不存在"))?;
    let ver: i32 = asset.get(0);
    if let Some(ev) = payload.asset_version {
        if ev != ver {
            return Err(AppError::conflict("设备信息已变更，请核对最新状态"));
        }
    }
    let old = tx
        .query_opt_c(
            "SELECT ended_at IS NOT NULL, is_current FROM lab_asset_service_event WHERE id = $1 AND asset_id = $2 FOR UPDATE",
            &[&event_id, &asset_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("履历记录不存在"))?;
    let already_ended: bool = old.get(0);
    if already_ended {
        return Err(AppError::conflict("该履历已更正或作废"));
    }
    let was_current: bool = old.get(1);

    tx.execute_c(
        "UPDATE lab_asset_service_event SET ended_at = now(), ended_by = $2, end_reason = $3, is_current = false WHERE id = $1",
        &[&event_id, &uid, &reason],
    )
    .await?;

    let ret_id = if let Some(ref rep) = payload.replacement {
        insert_service_event(&tx, asset_id, rep, was_current, Some(event_id), uid).await?
    } else {
        event_id
    };

    tx.execute_c(
        "UPDATE lab_record SET version = version + 1, updated_at = now() WHERE id = $1",
        &[&asset_id],
    )
    .await?;
    db::audit_event(
        &tx,
        "end_service_history",
        "lab_asset_service_event",
        &event_id.to_string(),
        uid,
        &uname,
        &format!("asset_id={} ret_id={} reason={}", asset_id, ret_id, reason),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(json!({ "id": ret_id })))
}

#[derive(Deserialize)]
pub struct ServiceFileUploadPayload {
    pub name: String,
    #[serde(rename = "type")]
    pub mime_type: Option<String>,
    pub content: String,
    pub replaces_id: Option<i64>,
}

pub async fn upload_service_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((asset_id, event_id)): Path<(i64, i64)>,
    Json(payload): Json<ServiceFileUploadPayload>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "write")?;
    if asset_id <= 0 || event_id <= 0 {
        return Err(AppError::bad("编号无效"));
    }
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::bad("文件名不能为空"));
    }
    let lower = name.to_ascii_lowercase();
    let mime = match payload.mime_type.as_deref().map(str::trim) {
        Some("application/pdf") | Some("image/jpeg") | Some("image/png") => {
            payload.mime_type.unwrap()
        }
        _ if lower.ends_with(".pdf") => "application/pdf".to_string(),
        _ if lower.ends_with(".jpg") || lower.ends_with(".jpeg") => "image/jpeg".to_string(),
        _ if lower.ends_with(".png") => "image/png".to_string(),
        _ => return Err(AppError::bad("仅支持 PDF、JPEG、PNG 文件")),
    };
    let content_b64 = payload.content;
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let decoded = STANDARD
            .decode(content_b64.trim())
            .map_err(|_| AppError::bad("Base64 编码无效"))?;
        if decoded.is_empty() || decoded.len() > MAX_SERVICE_FILE_BYTES {
            return Err(AppError::bad("附件大小必须在 1 B 到 20 MiB 之间"));
        }
        Ok(decoded)
    })
    .await
    .map_err(AppError::internal)??;
    let uid = auth.user_id();

    let conn = state.db.get().await?;
    let exists = conn
        .query_opt_c(
            "SELECT id FROM lab_asset_service_event WHERE id = $1 AND asset_id = $2 AND ended_at IS NULL",
            &[&event_id, &asset_id],
        )
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("履历不存在或已作废"));
    }
    let sz = bytes.len() as i64;
    let row = conn
        .query_one_c(
            "INSERT INTO lab_asset_service_file (event_id, original_name, mime_type, content, size_bytes, created_by, replaces_id) \
             VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id",
            &[&event_id, &name, &mime, &bytes, &sz, &uid, &payload.replaces_id],
        )
        .await?;
    let fid: i64 = row.get(0);

    Ok(Json(json!({ "id": fid })))
}

pub async fn download_service_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((asset_id, event_id, file_id)): Path<(i64, i64, i64)>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    let inm = extract_if_none_match(&req_headers);
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT f.original_name, f.mime_type, \
                    ('sf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) AS etag, \
                    CASE WHEN ('sf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) = $4 THEN NULL ELSE f.content END \
             FROM lab_asset_service_file f \
             JOIN lab_asset_service_event e ON e.id = f.event_id \
             WHERE f.id = $1 AND f.event_id = $2 AND e.asset_id = $3",
            &[&file_id, &event_id, &asset_id, &inm],
        )
        .await?
        .ok_or_else(|| AppError::not_found("履历附件不存在"))?;
    let name: String = row.get(0);
    let mime: String = row.get(1);
    let etag: String = row.get(2);
    let content_opt: Option<Vec<u8>> = row.get(3);
    drop(conn);

    let etag_hdr = format!("\"{etag}\"");
    let mut headers = HeaderMap::new();
    if let Ok(ev) = HeaderValue::from_str(&etag_hdr) {
        headers.insert(header::ETAG, ev);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600, immutable"),
    );
    if !inm.is_empty() && inm == etag {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let ascii_safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let disp_val = format!("attachment; filename=\"{ascii_safe}\"; filename*=UTF-8''{encoded}");
    if let Ok(disp) = HeaderValue::from_str(&disp_val) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    Ok((StatusCode::OK, headers, content_opt.unwrap_or_default()).into_response())
}

pub async fn import_template_to_asset(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(template_id): Path<i64>,
) -> Result<Response, AppError> {
    require_record_perm(&auth, "assets", "write")?;
    require_record_perm(&auth, "templates", "read")?;
    if template_id <= 0 {
        return Err(AppError::bad("模板编号无效"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let tpl = conn
        .query_opt_c(
            "SELECT title, code, category, owner, data FROM lab_record WHERE id = $1 AND module = 'templates' AND deleted_at IS NULL",
            &[&template_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("模板不存在"))?;
    let title: String = tpl.get(0);
    let code: String = tpl.get(1);
    let category: String = tpl.get(2);
    let owner: String = tpl.get(3);
    let data: String = tpl.get(4);
    let row = conn
        .query_one_c(
            "INSERT INTO lab_record (module, section, title, code, category, status, owner, data, created_by) \
             VALUES ('assets', 'equipment', $1, $2, $3, '在用', $4, $5, $6) RETURNING id",
            &[&title, &code, &category, &owner, &data, &uid],
        )
        .await?;
    let new_id: i64 = row.get(0);
    db::audit_event(
        &conn,
        "import_asset",
        "lab_record",
        &new_id.to_string(),
        uid,
        &uname,
        &format!("from_template={}", template_id),
    )
    .await?;
    let asset = fetch_record_dto(&conn, new_id)
        .await?
        .ok_or_else(|| AppError::internal("导入后读取失败"))?;
    drop(conn);

    Ok(Json(asset).into_response())
}

pub async fn list_trash(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["trash:read"])?;
    let conn = state.db.get().await?;
    let list = conn
        .query_c(
            "SELECT id, module, title, code, owner, \
             to_char(deleted_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS deleted_at, \
             version, data \
             FROM lab_record WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC, id DESC",
            &[],
        )
        .await?;
    drop(conn);
    let rows: Vec<Value> = list
        .into_iter()
        .filter(|r| {
            let m: String = r.get(1);
            auth.is_admin() || auth.has_permi(&format!("records:{m}:read"))
        })
        .map(|r| {
            let data_str: String = r.get(7);
            let data_val: Value =
                serde_json::from_str(&data_str).unwrap_or_else(|_| json!({}));
            json!({
                "id": r.get::<_, i64>(0),
                "module": r.get::<_, String>(1),
                "title": r.get::<_, String>(2),
                "code": r.get::<_, String>(3),
                "owner": r.get::<_, String>(4),
                "deleted_at": r.get::<_, String>(5),
                "version": r.get::<_, i32>(6),
                "data": data_val,
            })
        })
        .collect();
    Ok(Json(Value::Array(rows)))
}

pub async fn restore_trash(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["trash:write"])?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let target = conn
        .query_opt_c(
            "SELECT module FROM lab_record WHERE id = $1 AND deleted_at IS NOT NULL",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("回收站记录不存在"))?;
    let module: String = target.get(0);
    require_record_perm(&auth, &module, "write")?;
    let affected = conn
        .execute_c(
            "UPDATE lab_record SET deleted_at = NULL, updated_at = now() WHERE id = $1 AND deleted_at IS NOT NULL",
            &[&id],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("回收站记录不存在"));
    }
    db::audit_event(
        &conn,
        "restore",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        "restored from trash",
    )
    .await?;
    Ok(Json(json!({ "restored": true })))
}

pub async fn purge_trash(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["trash:delete"])?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let target = conn
        .query_opt_c(
            "SELECT module FROM lab_record WHERE id = $1 AND deleted_at IS NOT NULL",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("回收站记录不存在"))?;
    let module: String = target.get(0);
    require_record_perm(&auth, &module, "delete")?;
    let has_service: bool = conn
        .query_one_c("SELECT EXISTS(SELECT 1 FROM lab_asset_service_event WHERE asset_id = $1)", &[&id])
        .await?
        .get(0);
    if has_service {
        return Err(AppError::conflict("该设备存在校准或维保履历，按合规要求不可彻底删除，可保留在回收站或恢复使用"));
    }
    let has_legacy: bool = conn
        .query_one_c("SELECT EXISTS(SELECT 1 FROM lab_legacy_record_map WHERE target_id = $1)", &[&id])
        .await?
        .get(0);
    if has_legacy {
        return Err(AppError::conflict("该记录存在历史迁移映射引用，不可彻底删除"));
    }
    let affected = conn
        .execute_c(
            "DELETE FROM lab_record WHERE id = $1 AND deleted_at IS NOT NULL",
            &[&id],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("回收站记录不存在"));
    }
    db::audit_event(
        &conn,
        "purge",
        "lab_record",
        &id.to_string(),
        uid,
        &uname,
        "permanently deleted",
    )
    .await?;
    Ok(Json(json!({ "deleted": true })))
}

// =========================================================================
// LabFlow Instrument Usage Integration
// =========================================================================

pub async fn list_labflow_instruments(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    let cfg = resolve_sso_config_cached(&state).await;

    let base = cfg.base_url.trim_end_matches('/').to_string();
    if base.is_empty() || cfg.secret.trim().is_empty() {
        return Ok(Json(json!({
            "configured": false,
            "reachable": false,
            "items": [],
            "message": "尚未配置 LabFlow 内网地址或共享密钥，请前往「系统管理 -> SSO 接入配置」设置。"
        })));
    }

    let url = format!("{base}/api/internal/instruments");
    match state
        .http
        .get(&url)
        .timeout(StdDuration::from_secs(6))
        .header("X-LabFlow-Internal-Auth", cfg.secret.trim())
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            let items = body
                .get("data")
                .or_else(|| body.get("items"))
                .cloned()
                .unwrap_or_else(|| if body.is_array() { body } else { json!([]) });
            Ok(Json(json!({
                "configured": true,
                "reachable": true,
                "items": items,
            })))
        }
        Ok(resp) => Ok(Json(json!({
            "configured": true,
            "reachable": false,
            "items": [],
            "message": format!("LabFlow 返回 HTTP {}", resp.status().as_u16()),
        }))),
        Err(err) => Ok(Json(json!({
            "configured": true,
            "reachable": false,
            "items": [],
            "message": format!("无法连接 LabFlow 服务: {err}"),
        }))),
    }
}

#[derive(Deserialize)]
pub struct LabflowUsageQuery {
    pub granularity: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub code: Option<String>,
}

pub async fn get_asset_labflow_usage(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(asset_id): Path<i64>,
    Query(q): Query<LabflowUsageQuery>,
) -> Result<Json<Value>, AppError> {
    require_record_perm(&auth, "assets", "read")?;
    if asset_id <= 0 {
        return Err(AppError::bad("设备编号无效"));
    }
    let granularity = match q.granularity.as_deref().map(str::trim) {
        Some("week") => "week",
        Some("month") => "month",
        _ => "day",
    };
    let from_date = parse_optional_date(q.from.as_deref())?;
    let to_date = parse_optional_date(q.to.as_deref())?;

    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT code, title, labflow_instrument_code FROM lab_record WHERE id = $1 AND module = 'assets' AND deleted_at IS NULL",
            &[&asset_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("设备记录不存在"))?;
    let asset_code: String = row.get(0);
    let asset_title: String = row.get(1);
    let bound_code: Option<String> = row.get(2);
    drop(conn);
    let cfg = resolve_sso_config_cached(&state).await;

    let target_code = q
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(bound_code)
        .unwrap_or(asset_code);

    let base = cfg.base_url.trim_end_matches('/').to_string();
    if base.is_empty() || cfg.secret.trim().is_empty() {
        return Ok(Json(json!({
            "configured": false,
            "reachable": false,
            "instrument_code": target_code,
            "asset_title": asset_title,
            "granularity": granularity,
            "series": [],
            "summary": { "total_records": 0, "total_quantity": 0.0, "active_days": 0 },
            "message": "尚未配置 LabFlow 服务地址或共享密钥。"
        })));
    }
    if target_code.is_empty() {
        return Ok(Json(json!({
            "configured": true,
            "reachable": true,
            "instrument_code": "",
            "asset_title": asset_title,
            "granularity": granularity,
            "series": [],
            "summary": { "total_records": 0, "total_quantity": 0.0, "active_days": 0 },
            "message": "该设备尚未绑定 LabFlow 仪器编号。"
        })));
    }

    let mut params = vec![
        ("code", target_code.clone()),
        ("granularity", granularity.to_string()),
    ];
    if let Some(f) = from_date {
        params.push(("from", f.format("%Y-%m-%d").to_string()));
    }
    if let Some(t) = to_date {
        params.push(("to", t.format("%Y-%m-%d").to_string()));
    }

    let url = format!("{base}/api/internal/instruments/usage");
    match state
        .http
        .get(&url)
        .timeout(StdDuration::from_secs(6))
        .query(&params)
        .header("X-LabFlow-Internal-Auth", cfg.secret.trim())
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            let data = body.get("data").unwrap_or(&body);
            Ok(Json(json!({
                "configured": true,
                "reachable": true,
                "instrument_code": target_code,
                "asset_title": asset_title,
                "granularity": granularity,
                "series": data.get("series").cloned().unwrap_or_else(|| json!([])),
                "summary": data.get("summary").cloned().unwrap_or_else(|| json!({ "total_records": 0, "total_quantity": 0.0, "active_days": 0 })),
                "methods": data.get("methods").cloned().unwrap_or_else(|| json!([])),
            })))
        }
        Ok(resp) => Ok(Json(json!({
            "configured": true,
            "reachable": false,
            "instrument_code": target_code,
            "asset_title": asset_title,
            "granularity": granularity,
            "series": [],
            "summary": { "total_records": 0, "total_quantity": 0.0, "active_days": 0 },
            "message": format!("LabFlow 仪器使用接口返回 HTTP {}", resp.status().as_u16()),
        }))),
        Err(err) => Ok(Json(json!({
            "configured": true,
            "reachable": false,
            "instrument_code": target_code,
            "asset_title": asset_title,
            "granularity": granularity,
            "series": [],
            "summary": { "total_records": 0, "total_quantity": 0.0, "active_days": 0 },
            "message": format!("无法连接 LabFlow 服务: {err}"),
        }))),
    }
}
