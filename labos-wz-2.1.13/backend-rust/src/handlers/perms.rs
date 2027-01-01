use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

struct GrantMeta {
    key: &'static str,
    label: &'static str,
    role: &'static str,
    requires: &'static [&'static str],
}

fn groups_meta() -> Vec<(&'static str, Vec<GrantMeta>)> {
    vec![
        (
            "物资查询与报表",
            vec![
                GrantMeta { key: "materials.read", label: "查看完整物资台账", role: "", requires: &[] },
                GrantMeta { key: "materials.amount.read", label: "查看物资金额", role: "", requires: &["materials.read"] },
                GrantMeta { key: "materials.export", label: "导出物资报表", role: "", requires: &["materials.read"] },
                GrantMeta { key: "materials.apply", label: "承接本人旧申报与领用记录", role: "", requires: &["materials.read"] },
            ],
        ),
        (
            "物资申报与验收",
            vec![
                GrantMeta { key: "materials.request.review", label: "审核及退回申报", role: "LAB_MANAGER", requires: &["materials.read"] },
                GrantMeta { key: "materials.request.submit", label: "汇总及正式提交申报", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.request.edit_submitted", label: "修订及作废已提交申报", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.receive", label: "登记到货及验收", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.receipt.review", label: "复核到货及确认入库", role: "MATERIAL", requires: &["materials.receive"] },
                GrantMeta { key: "materials.receipt.reject", label: "登记验收拒收", role: "MATERIAL", requires: &["materials.receive"] },
                GrantMeta { key: "materials.receipt.close", label: "采购差缺结案", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.receipt.withdraw", label: "撤销本次验收", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.receipt.reverse", label: "冲正已入库验收", role: "MATERIAL", requires: &["materials.read"] },
            ],
        ),
        (
            "库存与物资维护",
            vec![
                GrantMeta { key: "materials.issue", label: "领用发放及归还办理", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.issue.review", label: "复核领用发放", role: "MATERIAL", requires: &["materials.issue"] },
                GrantMeta { key: "materials.stock.initialize", label: "期初登记及入库", role: "MATERIAL", requires: &["materials.amount.read"] },
                GrantMeta { key: "materials.stock.adjust", label: "库存盘点及调整", role: "MATERIAL", requires: &["materials.amount.read"] },
                GrantMeta { key: "materials.stock.location", label: "维护库位和存放位置", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.opening.write", label: "登记试剂开封资料", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.catalog", label: "维护物资档案、编号与标签", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.categories.write", label: "维护物资分类", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.regions.write", label: "维护库存区域", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.suppliers.write", label: "维护供应商", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.environment.write", label: "维护仓储环境限值", role: "MATERIAL", requires: &["materials.read"] },
                GrantMeta { key: "materials.thresholds.write", label: "维护库存预警阈值", role: "MATERIAL", requires: &["materials.read"] },
            ],
        ),
        (
            "设备管理",
            vec![
                GrantMeta { key: "records.assets.read", label: "查看设备台账和附件", role: "", requires: &[] },
                GrantMeta { key: "records.assets.write", label: "新建、编辑设备及上传附件", role: "", requires: &["records.assets.read"] },
                GrantMeta { key: "records.templates.read", label: "查看电子模板及引用建档", role: "", requires: &["records.assets.read"] },
                GrantMeta { key: "records.assets.delete", label: "将设备记录移入回收站", role: "", requires: &["records.assets.read"] },
                GrantMeta { key: "trash.read", label: "查看回收站", role: "", requires: &["records.assets.read"] },
                GrantMeta { key: "trash.write", label: "恢复设备记录", role: "", requires: &["records.assets.write", "trash.read"] },
            ],
        ),
        (
            "审计与备份",
            vec![
                GrantMeta { key: "audit.read", label: "查看业务、操作与登录日志", role: "", requires: &[] },
                GrantMeta { key: "export.read", label: "导出可见的设备清单及审计日志", role: "", requires: &[] },
                GrantMeta { key: "backup.read", label: "下载物资完整备份", role: "", requires: &["materials.amount.read"] },
            ],
        ),
    ]
}

const WAREHOUSES: &[(&str, &str)] = &[
    ("MAIN", "默认仓库"),
    ("REAGENT", "试剂库"),
    ("CONSUMABLE", "耗材库"),
    ("OFFICE", "办公库"),
    ("SPARE", "备用库"),
];

fn assigned_perms(conn: &mut postgres::Client, role_id: i64) -> Result<Vec<String>, postgres::Error> {
    let rows = conn.query(
        "SELECT DISTINCT replace(m.perms, ':', '.') FROM sys_role_menu rm \
         JOIN sys_menu m ON m.menu_id = rm.menu_id \
         WHERE rm.role_id = $1 AND m.status = '0' AND COALESCE(m.perms, '') <> '' ORDER BY 1",
        &[&role_id],
    )?;
    Ok(rows.into_iter().map(|r| r.get(0)).collect())
}

pub async fn index(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let data = state
        .db
        .run(move |conn| {
            let role_rows = conn.query(
                "SELECT role_id, role_key, role_name, wz_permission_version, COALESCE(wz_inventory_scope::text, '{\"mode\":\"none\",\"regionIds\":[],\"warehouses\":[]}') \
                 FROM sys_role WHERE del_flag = '0' AND status = '0' \
                 AND role_key IN ('admin', 'LAB_MANAGER', 'MATERIAL', 'common', 'INVENTORY_VIEWER') \
                 ORDER BY role_sort, role_id",
                &[],
            )?;

            let mut role_names = BTreeMap::new();
            let mut roles = Vec::new();
            for r in role_rows {
                let rid: i64 = r.get(0);
                let rkey: String = r.get(1);
                let rname: String = r.get(2);
                let ver: i32 = r.get(3);
                let scope_str: String = r.get(4);
                role_names.insert(rkey.clone(), rname);

                if rkey == "INVENTORY_VIEWER" {
                    let scope_val: Value = serde_json::from_str(&scope_str)
                        .unwrap_or_else(|_| json!({ "mode": "none", "regionIds": [], "warehouses": [] }));
                    roles.push(json!({
                        "role": rkey,
                        "permissions": ["materials.stock.view"],
                        "assignable": true,
                        "version": ver,
                        "inventoryScope": scope_val,
                    }));
                } else {
                    let editable = matches!(rkey.as_str(), "MATERIAL" | "LAB_MANAGER" | "common");
                    let perms = if editable {
                        assigned_perms(conn, rid)?
                    } else {
                        vec!["*".to_string()]
                    };
                    roles.push(json!({
                        "role": rkey,
                        "permissions": perms,
                        "assignable": editable,
                        "version": ver,
                    }));
                }
            }

            let groups: Vec<Value> = groups_meta()
                .into_iter()
                .map(|(label, grants)| {
                    let g: Vec<Value> = grants
                        .into_iter()
                        .map(|item| {
                            json!({
                                "key": item.key,
                                "label": item.label,
                                "role": item.role,
                                "requires": item.requires,
                            })
                        })
                        .collect();
                    json!({ "label": label, "grants": g })
                })
                .collect();

            let regions: Vec<Value> = conn
                .query("SELECT id, name FROM lab_material_region WHERE active ORDER BY name, id", &[])?
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1) }))
                .collect();

            let warehouses: Vec<Value> = WAREHOUSES
                .iter()
                .map(|(c, n)| json!({ "code": c, "name": n }))
                .collect();

            Ok(json!({
                "roles": roles,
                "roleNames": role_names,
                "groups": groups,
                "inventoryRegions": regions,
                "inventoryWarehouses": warehouses,
            }))
        })
        .await?;

    Ok(ajax_ok(data))
}

pub async fn save_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(role_key): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if role_key.eq_ignore_ascii_case("admin") {
        return Err(AppError::forbidden("只有系统管理员可配置业务角色，系统管理员权限固定"));
    }
    if !matches!(role_key.as_str(), "MATERIAL" | "LAB_MANAGER" | "common" | "INVENTORY_VIEWER") {
        return Err(AppError::not_found("业务角色不存在"));
    }

    let actor_uid = auth.user_id();
    let actor_name = auth.username().to_string();
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let role_row = tx
                .query_opt(
                    "SELECT role_id, role_name, wz_permission_version FROM sys_role \
                     WHERE role_key = $1 AND status = '0' AND del_flag = '0' FOR UPDATE",
                    &[&role_key],
                )?
                .ok_or_else(|| AppError::not_found("业务角色不存在或已停用"))?;

            let role_id: i64 = role_row.get(0);
            let role_name: String = role_row.get(1);
            let current_ver: i32 = role_row.get(2);
            let incoming_ver = body
                .get("version")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| AppError::bad("请提供角色权限版本"))?;
            if incoming_ver != current_ver as i64 {
                return Err(AppError::conflict("角色权限已被修改，请刷新后重试"));
            }

            if role_key == "INVENTORY_VIEWER" {
                let scope = body.get("inventoryScope").ok_or_else(|| AppError::bad("库存查看范围无效"))?;
                let mode = scope.get("mode").and_then(|v| v.as_str()).unwrap_or("");
                if !matches!(mode, "none" | "all" | "selected") {
                    return Err(AppError::bad("库存查看范围无效"));
                }
                let mut regions = BTreeSet::new();
                let mut warehouses = BTreeSet::new();
                if mode == "selected" {
                    if let Some(arr) = scope.get("regionIds").and_then(|v| v.as_array()) {
                        for item in arr {
                            let rid = item.as_i64().filter(|x| *x > 0).ok_or_else(|| AppError::bad("库存区域无效"))?;
                            regions.insert(rid);
                        }
                    }
                    if let Some(arr) = scope.get("warehouses").and_then(|v| v.as_array()) {
                        for item in arr {
                            let code = item.as_str().unwrap_or("");
                            if !WAREHOUSES.iter().any(|(c, _)| *c == code) {
                                return Err(AppError::bad("仓库无效"));
                            }
                            warehouses.insert(code.to_string());
                        }
                    }
                    if regions.is_empty() && warehouses.is_empty() {
                        return Err(AppError::bad("请至少选择一个库存区域或仓库"));
                    }
                }
                let scope_json = json!({ "mode": mode, "regionIds": regions, "warehouses": warehouses });
                let scope_str = scope_json.to_string();
                tx.execute(
                    "UPDATE sys_role SET wz_inventory_scope = $1::jsonb, wz_permission_version = wz_permission_version + 1 WHERE role_id = $2",
                    &[&scope_str, &role_id],
                )?;
                tx.execute(
                    "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
                     VALUES ('UPDATE', 'role_permissions', $1, $2, $3, $4)",
                    &[&role_id.to_string(), &actor_uid, &actor_name, &format!("库存只读查看范围 {scope_str}")],
                )?;
                tx.commit()?;
                return Ok(json!({
                    "role": role_key,
                    "permissions": ["materials.stock.view"],
                    "assignable": true,
                    "version": current_ver + 1,
                    "inventoryScope": scope_json,
                }));
            }

            let mut catalog: HashMap<&str, GrantMeta> = HashMap::new();
            for (_, grants) in groups_meta() {
                for g in grants {
                    catalog.insert(g.key, g);
                }
            }

            let arr = body
                .get("permissions")
                .and_then(|v| v.as_array())
                .ok_or_else(|| AppError::bad("请选择有效的业务权限"))?;
            let mut wanted = HashSet::new();
            for item in arr {
                let key = item.as_str().ok_or_else(|| AppError::bad("请求包含未知或不可配置的权限"))?;
                let meta = catalog.get(key).ok_or_else(|| AppError::bad("请求包含未知或不可配置的权限"))?;
                if !meta.role.is_empty() && meta.role != role_key {
                    return Err(AppError::forbidden(format!("当前角色不能取得“{}”权限", meta.label)));
                }
                wanted.insert(key.to_string());
            }
            for key in &wanted {
                let meta = &catalog[key.as_str()];
                for req in meta.requires {
                    if !wanted.contains(*req) {
                        let req_label = catalog[req].label;
                        return Err(AppError::bad(format!("“{}”需要“{}”", meta.label, req_label)));
                    }
                }
            }

            let mut managed: Vec<String> = catalog.keys().map(|k| k.replace('.', ":")).collect();
            let mut effective: HashSet<String> = wanted.iter().map(|k| k.replace('.', ":")).collect();
            for action in ["read", "write", "delete"] {
                managed.push(format!("records:{action}"));
                if wanted.contains(&format!("records.assets.{action}")) {
                    effective.insert(format!("records:{action}"));
                }
            }

            tx.execute(
                "DELETE FROM sys_role_menu rm USING sys_menu m \
                 WHERE rm.menu_id = m.menu_id AND rm.role_id = $1 AND m.perms = ANY($2)",
                &[&role_id, &managed],
            )?;
            for perm in &effective {
                tx.execute(
                    "INSERT INTO sys_role_menu(role_id, menu_id) \
                     SELECT $1, menu_id FROM sys_menu WHERE perms = $2 AND status = '0'",
                    &[&role_id, perm],
                )?;
            }
            tx.execute(
                "UPDATE sys_role SET wz_permission_version = wz_permission_version + 1 WHERE role_id = $1",
                &[&role_id],
            )?;
            tx.execute(
                "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
                 VALUES ('UPDATE', 'role_permissions', $1, $2, $3, $4)",
                &[
                    &role_id.to_string(),
                    &actor_uid,
                    &actor_name,
                    &format!("{role_name} 权限已更新（{} 项）", wanted.len()),
                ],
            )?;
            tx.commit()?;

            let mut sorted: Vec<String> = wanted.into_iter().collect();
            sorted.sort();
            Ok(json!({
                "role": role_key,
                "permissions": sorted,
                "assignable": true,
                "version": current_ver + 1,
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}
