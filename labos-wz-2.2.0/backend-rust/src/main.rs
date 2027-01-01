#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod auth;
mod cache;
mod config;
mod db;
mod error;
mod handlers;
mod read_cache;
mod state;

use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
    Router,
};
use config::AppConfig;
use db::PgCached;
use state::AppState;
use std::net::SocketAddr;
use std::time::Duration;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = AppConfig::from_env();
    let port = cfg.port;
    if cfg.token_secret == "labos-wz-default-jwt-secret-change-in-prod-2026" {
        tracing::warn!("LABOS_TOKEN_SECRET is unset; using fallback development JWT secret");
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to build Tokio runtime");

    rt.block_on(async move {
        let pool = db::init_pool(&cfg)
            .await
            .expect("Failed to initialize PostgreSQL pool");
        if let Ok(conn) = pool.get().await {
            if let Ok(Some(arow)) = conn
                .query_opt_c(
                    "SELECT password, status FROM sys_user WHERE user_id = 1 AND del_flag = '0'",
                    &[],
                )
                .await
            {
                let cur_pw: String = arow.get(0);
                let cur_st: String = arow.get(1);
                if cur_pw.is_empty() && cur_st == "1" {
                    let init_pw = cfg.admin_password.clone();
                    let char_len = init_pw.chars().count();
                    if !init_pw.trim().is_empty()
                        && (5..=64).contains(&char_len)
                        && init_pw.len() <= 72
                    {
                        match tokio::task::spawn_blocking(move || bcrypt::hash(&init_pw, 10)).await {
                            Ok(Ok(hash)) => {
                                let res = conn
                                    .execute_c(
                                        "UPDATE sys_user SET password = $1, status = '0', pwd_update_date = now(), \
                                         update_by = 'bootstrap', update_time = now(), remark = '首次启动已初始化口令' \
                                         WHERE user_id = 1 AND password = '' AND status = '1'",
                                        &[&hash],
                                    )
                                    .await;
                                if let Err(e) = res {
                                    tracing::error!("Failed to bootstrap admin password: {}", e);
                                } else {
                                    tracing::info!("Initialized admin account from LABOS_ADMIN_PASSWORD");
                                }
                            }
                            _ => tracing::error!("Failed to hash LABOS_ADMIN_PASSWORD"),
                        }
                    } else {
                        tracing::warn!("Admin account is disabled with empty password; set LABOS_ADMIN_PASSWORD (5-64 chars) to initialize");
                    }
                }
            }
            let missing_col = |table: &'static str, col: &'static str| {
                let c = &conn;
                async move {
                    c.query_opt_c(
                        "SELECT 1 FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2",
                        &[&table, &col],
                    )
                    .await
                    .ok()
                    .flatten()
                    .is_none()
                }
            };
            if missing_col("lab_request", "collaborative_open").await {
                let _ = conn
                    .batch_execute(
                        "ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS collaborative_open BOOLEAN NOT NULL DEFAULT FALSE;",
                    )
                    .await;
            }
            if missing_col("lab_issue", "batch_no").await {
                let _ = conn
                    .batch_execute(
                        "ALTER TABLE lab_issue ADD COLUMN IF NOT EXISTS batch_no TEXT NOT NULL DEFAULT '';",
                    )
                    .await;
            }
            if missing_col("lab_material_opening_log", "remaining_note").await {
                let _ = conn
                    .batch_execute(
                        "ALTER TABLE lab_material_opening_log ADD COLUMN IF NOT EXISTS remaining_note TEXT NOT NULL DEFAULT '';",
                    )
                    .await;
            }
            if missing_col("lab_material_category", "ledger_type").await {
                let _ = conn
                    .batch_execute(
                        "ALTER TABLE lab_material_category ADD COLUMN IF NOT EXISTS ledger_type varchar(32) NOT NULL DEFAULT 'reagent_consumable' CHECK (ledger_type IN ('reagent_consumable', 'office'));
                         UPDATE lab_material_category SET ledger_type = 'office' WHERE name ~ '办公|劳保';",
                    )
                    .await;
            }
        }
        let state = AppState::new(cfg, pool);
        let auth_routes = Router::new()
            .route("/captchaImage", get(handlers::login::captcha_image))
            .route("/login", post(handlers::login::login))
            .route("/getInfo", get(handlers::login::get_info))
            .route("/logout", post(handlers::login::logout));

        let lab_routes = Router::new()
            .route("/sso/login", post(handlers::sso::sso_login))
            .route(
                "/sso/config",
                get(handlers::sso::get_sso_config).put(handlers::sso::update_sso_config),
            )
            .route("/sso/config/test", post(handlers::sso::test_sso_connection))
            .route(
                "/ui-config/nav",
                get(handlers::ui_config::list_nav).post(handlers::ui_config::add_nav),
            )
            .route("/ui-config/dashboard", get(handlers::ui_config::list_dashboard))
            .route("/ui-config/:panel", get(handlers::ui_config::list_panel))
            .route("/ui-config/:panel/reset", post(handlers::ui_config::reset_panel))
            .route(
                "/ui-config/:panel/:key",
                put(handlers::ui_config::save_nav_or_dashboard),
            )
            .route("/ui-config/nav/:key", delete(handlers::ui_config::delete_nav))
            .route(
                "/users",
                get(handlers::users::list_users).post(handlers::users::add_user),
            )
            .route("/users/me/password", put(handlers::users::change_own_password))
            .route("/users/:id/password", put(handlers::users::reset_user_password))
            .route("/users/export", get(handlers::users::export_users))
            .route("/users/import", post(handlers::materials::batch5::import_users))
            .route(
                "/users/:id",
                put(handlers::users::update_user).delete(handlers::users::delete_user),
            )
            .route("/permissions", get(handlers::perms::index))
            .route(
                "/permissions/roles",
                get(handlers::perms::index)
                    .post(handlers::materials::batch6::fixed_roles_forbidden)
                    .delete(handlers::materials::batch6::fixed_roles_forbidden),
            )
            .route(
                "/permissions/roles/:role",
                put(handlers::perms::save_role)
                    .delete(handlers::materials::batch6::fixed_roles_forbidden),
            )
            // Audit
            .route(
                "/audit",
                get(handlers::audit::list_events).delete(handlers::materials::batch6::clear_audit_events),
            )
            .route("/audit/:id", delete(handlers::materials::batch5::delete_audit_event))
            .route("/audit/operations", get(handlers::audit::list_operations))
            .route("/audit/logins", get(handlers::audit::list_logins))
            // Materials (Phase 2A: Dict, Stock, Catalog, PurchaseCatalog)
            .route("/materials/meta", get(handlers::materials::dict::meta))
            .route(
                "/materials/categories",
                get(handlers::materials::dict::list_categories).post(handlers::materials::dict::create_category),
            )
            .route(
                "/materials/categories/:id",
                axum::routing::patch(handlers::materials::dict::patch_category)
                    .delete(handlers::materials::batch6::retire_category),
            )
            .route(
                "/materials/regions",
                get(handlers::materials::dict::list_regions).post(handlers::materials::dict::create_region),
            )
            .route(
                "/materials/regions/:id",
                axum::routing::patch(handlers::materials::dict::patch_region)
                    .delete(handlers::materials::batch6::retire_region),
            )
            .route(
                "/materials/suppliers",
                get(handlers::materials::dict::list_suppliers).post(handlers::materials::dict::create_supplier),
            )
            .route(
                "/materials/suppliers/:id",
                axum::routing::patch(handlers::materials::dict::patch_supplier)
                    .delete(handlers::materials::batch6::retire_supplier),
            )
            .route(
                "/materials/storage-places",
                get(handlers::materials::dict::list_places).post(handlers::materials::batch6::create_storage_place),
            )
            .route(
                "/materials/storage-places/from-template",
                post(handlers::materials::storage_recommend::create_cabinet_from_template),
            )
            .route(
                "/materials/storage-places/:id/rule",
                get(handlers::materials::storage_recommend::get_place_rule)
                    .put(handlers::materials::storage_recommend::put_place_rule),
            )
            .route(
                "/materials/storage-options",
                get(handlers::materials::storage_recommend::storage_options),
            )
            .route(
                "/materials/cabinet-types",
                get(handlers::materials::storage_recommend::list_cabinet_types)
                    .post(handlers::materials::storage_recommend::create_cabinet_type),
            )
            .route(
                "/materials/cabinet-types/:id",
                axum::routing::patch(handlers::materials::storage_recommend::patch_cabinet_type)
                    .delete(handlers::materials::storage_recommend::delete_cabinet_type),
            )
            .route(
                "/materials/hazard-incompatibilities",
                get(handlers::materials::storage_recommend::list_incompatibilities)
                    .post(handlers::materials::storage_recommend::upsert_incompatibility),
            )
            .route(
                "/materials/hazard-incompatibilities/:id",
                delete(handlers::materials::storage_recommend::delete_incompatibility),
            )
            .route(
                "/materials/chemical-dict",
                get(handlers::materials::storage_recommend::list_chemical_dict)
                    .post(handlers::materials::storage_recommend::create_chemical_dict),
            )
            .route(
                "/materials/chemical-dict/import",
                post(handlers::materials::storage_recommend::import_chemical_dict_xlsx),
            )
            .route(
                "/materials/chemical-dict/template",
                get(handlers::materials::storage_recommend::export_chemical_dict_template_xlsx),
            )
            .route(
                "/materials/chemical-dict/:id",
                axum::routing::patch(handlers::materials::storage_recommend::patch_chemical_dict)
                    .delete(handlers::materials::storage_recommend::delete_chemical_dict),
            )
            .route(
                "/materials/storage-recommend",
                post(handlers::materials::storage_recommend::recommend_storage),
            )
            .route(
                "/materials/storage-recommend/check-conflict",
                post(handlers::materials::storage_recommend::check_location_conflict),
            )
            .route(
                "/materials/ai-config",
                get(handlers::materials::storage_recommend::get_ai_config)
                    .put(handlers::materials::storage_recommend::update_ai_config),
            )
            .route(
                "/materials/ai-config/test",
                post(handlers::materials::storage_recommend::test_ai_config),
            )
            .route("/materials/stock/batches", get(handlers::materials::stock::batches))
            .route("/materials/stock/specifications", get(handlers::materials::stock::specifications))
            .route("/materials/stock/summary", get(handlers::materials::stock::summary))
            .route("/materials/stock/movements", get(handlers::materials::stock::movements))
            .route("/materials/stock/position", get(handlers::materials::stock::position))
            .route("/materials/stock/units", get(handlers::materials::stock::units))
            .route("/materials/stock/units/:id/movements", get(handlers::materials::stock::unit_movements))
            .route(
                "/materials/stock/:scope/:id/opening",
                get(handlers::materials::batch4::get_stock_opening)
                    .put(handlers::materials::batch4::update_stock_opening),
            )
            .route("/materials/stock/location", put(handlers::materials::stock::put_location))
            .route(
                "/materials/catalog",
                get(handlers::materials::catalog::list).post(handlers::materials::catalog::create),
            )
            .route("/materials/catalog/template", get(handlers::materials::exports::catalog_template_xlsx))
            .route(
                "/materials/catalog/:id",
                get(handlers::materials::catalog::detail)
                    .patch(handlers::materials::batch6::edit_catalog_item)
                    .delete(handlers::materials::batch6::delete_catalog_item),
            )
            .route("/materials/numbering-rules", get(handlers::materials::catalog::numbering_rules))
            .route("/materials/numbering-rules/:kind", put(handlers::materials::extras::update_numbering_rule))
            .route("/materials/purchase-catalog", get(handlers::materials::purchase_catalog::list))
            .merge(
                Router::new()
                    .route(
                        "/materials/purchase-catalog/import",
                        post(handlers::materials::purchase_catalog::import_xls),
                    )
                    .layer(DefaultBodyLimit::disable()),
            )
            // Materials (Phase 2B: Requests, Arrivals, Issues, Openings, Counts, Watch, Exports, Integration)
            .route(
                "/materials/requests",
                get(handlers::materials::requests::list).post(handlers::materials::requests::create_draft),
            )
            .route(
                "/materials/requests/batch-draft",
                post(handlers::materials::requests::batch_draft),
            )
            .route(
                "/materials/requests/:id",
                get(handlers::materials::requests::detail)
                    .patch(handlers::materials::batch6::update_request_header)
                    .delete(handlers::materials::requests::delete_request),
            )
            .route("/materials/requests/:id/reopen", post(handlers::materials::requests::reopen_request))
            .route("/materials/requests/:id/items", post(handlers::materials::requests::add_item))
            .route(
                "/materials/requests/:id/items/:item",
                axum::routing::patch(handlers::materials::requests::update_item)
                    .delete(handlers::materials::requests::delete_item),
            )
            .route(
                "/materials/requests/:id/items/:item/catalog",
                post(handlers::materials::requests::link_item_catalog),
            )
            .route("/materials/requests/:id/submit", post(handlers::materials::requests::submit))
            .route("/materials/requests/:id/review/:action", post(handlers::materials::requests::review_action))
            .route("/materials/requests/:id/cancel", post(handlers::materials::requests::cancel_request))
            .route("/materials/requests/:id/items/:item/close", post(handlers::materials::arrivals::close_line))
            .route("/materials/requests/:id/arrivals", get(handlers::materials::arrivals::request_arrivals))
            .route("/materials/requests/:id/receipts/confirm", post(handlers::materials::arrivals::confirm_receipts))
            .route("/materials/requests/:id/receipts/batch", post(handlers::materials::arrivals::batch_arrival))
            .route("/materials/arrivals/:id/:action", post(handlers::materials::arrivals::arrival_action))
            .route(
                "/materials/arrivals/:id/documents",
                get(handlers::materials::arrivals::list_arrival_documents)
                    .post(handlers::materials::arrivals::upload_arrival_documents),
            )
            .route("/materials/receipts/:id/:action", post(handlers::materials::arrivals::receipt_action))
            .route("/materials/requests/:id/revisions", get(handlers::materials::extras::list_request_revisions))
            .route("/materials/requests/:id/snapshot", get(handlers::materials::extras::get_request_snapshot))
            .route("/materials/requests/:id/snapshot/export.xlsx", get(handlers::materials::extras::export_request_snapshot_xlsx))
            .route("/materials/requests/:id/summary.xlsx", get(handlers::materials::extras::export_request_summary_xlsx))
            .route("/materials/requests/:id/paper", get(handlers::materials::extras::get_request_paper))
            .route("/materials/requests/:id/paper.xlsx", get(handlers::materials::extras::export_request_paper_xlsx))
            .route(
                "/materials/:kind/:id/attachments",
                get(handlers::materials::extras::list_attachments)
                    .post(handlers::materials::extras::upload_attachments),
            )
            .route("/materials/attachments/:id/download", get(handlers::materials::extras::download_attachment))
            .route("/materials/attachments/:id", delete(handlers::materials::extras::delete_attachment))
            .route("/materials/acceptance", get(handlers::materials::arrivals::acceptance))
            .route("/materials/arrivals", get(handlers::materials::arrivals::list_arrivals))
            .route("/materials/arrivals/recipients", get(handlers::materials::arrivals::list_recipients))
            .route("/materials/receipts", get(handlers::materials::arrivals::list_receipts))
            .route(
                "/materials/issues",
                get(handlers::materials::issues::list_issues).post(handlers::materials::issues::create_issue),
            )
            .route("/materials/issues/batch", post(handlers::materials::issues::create_issue_batch))
            .route("/materials/issues/batch/:batch_no/:action", post(handlers::materials::issues::batch_issue_action))
            .route("/materials/issues/recipients", get(handlers::materials::arrivals::list_recipients))
            .route("/materials/issues/:id", get(handlers::materials::issues::get_issue))
            .route("/materials/issues/:id/return", post(handlers::materials::issues::return_issue))
            .route("/materials/issues/:id/return-borrow", post(handlers::materials::issues::return_issue))
            .route("/materials/issues/:id/:action", post(handlers::materials::issues::issue_action))
            .route("/materials/scan/resolve", post(handlers::materials::issues::scan_resolve))
            .route(
                "/materials/openings",
                get(handlers::materials::opening_counts::list_openings)
                    .post(handlers::materials::batch6::create_opening),
            )
            .route("/materials/openings/quick", post(handlers::materials::opening_counts::quick_opening))
            .route(
                "/materials/openings/:id",
                get(handlers::materials::extras::get_opening)
                    .patch(handlers::materials::batch6::update_opening_header)
                    .delete(handlers::materials::batch6::delete_opening_draft),
            )
            .route("/materials/openings/:id/import", post(handlers::materials::batch6::import_opening_rows))
            .route("/materials/openings/:id/items", post(handlers::materials::batch4::add_opening_item))
            .route(
                "/materials/openings/:id/items/:item",
                put(handlers::materials::batch4::update_opening_item)
                    .delete(handlers::materials::batch4::delete_opening_item),
            )
            .route("/materials/openings/:id/post", post(handlers::materials::batch4::post_opening))
            .route("/materials/stock/opening/close", post(handlers::materials::batch4::close_opening_state))
            .route("/materials/stock/opening/reopen", post(handlers::materials::batch4::reopen_opening_state))
            .route("/materials/stock/location/history", get(handlers::materials::batch4::stock_location_history))
            .route("/materials/stock/adjustments", post(handlers::materials::batch4::create_stock_adjustment))
            .route("/materials/catalog/:id/tracking-mode", put(handlers::materials::batch4::update_tracking_mode))
            .route("/materials/barcodes/:id", delete(handlers::materials::batch4::delete_barcode))
            .route("/materials/scan/labels/:kind/:code", get(handlers::materials::batch4::get_scan_label))
            .route("/materials/categories/:id/profile", axum::routing::patch(handlers::materials::batch4::patch_category_profile))
            .route(
                "/materials/storage-places/:id",
                axum::routing::patch(handlers::materials::batch4::patch_storage_place)
                    .delete(handlers::materials::batch4::delete_storage_place),
            )
            .route("/materials/guest-borrows/labels/prepare", post(handlers::materials::batch4::prepare_guest_label))
            .route("/materials/guest-borrows/labels/revoke", post(handlers::materials::batch4::revoke_guest_label))
            .route("/materials/guest-borrows/:id/:action", post(handlers::materials::batch4::guest_borrow_action))
            .route("/public-borrow/items/:kind/:code", get(handlers::materials::batch4::public_borrow_item))
            .route("/public-borrow/items/:kind/:code/requests", post(handlers::materials::batch4::public_borrow_request))
            .route("/public-borrow/claim", post(handlers::materials::batch4::public_borrow_claim))
            .route("/public-borrow/return", post(handlers::materials::batch4::public_borrow_return))
            .route(
                "/materials/inventory-counts",
                get(handlers::materials::opening_counts::list_counts)
                    .post(handlers::materials::extras::create_inventory_count),
            )
            .route("/materials/watch", get(handlers::materials::opening_counts::watch_warnings))
            .route("/materials/watch/history/:stock", get(handlers::materials::opening_counts::watch_history))
            .route("/materials/inbound", get(handlers::materials::extras::list_inbound))
            .route("/materials/prices", get(handlers::materials::batch6::list_prices))
            .route(
                "/materials/receipts/:id/price",
                get(handlers::materials::extras::get_receipt_price)
                    .post(handlers::materials::extras::update_receipt_price),
            )
            .route(
                "/materials/receipts/:id/price/preview",
                post(handlers::materials::extras::preview_price),
            )
            .route("/materials/receipts/:id/price/returns", get(handlers::materials::extras::receipt_price_returns))
            .route(
                "/materials/opening-items/:id/price",
                get(handlers::materials::extras::get_opening_item_price)
                    .post(handlers::materials::extras::update_opening_item_price),
            )
            .route(
                "/materials/opening-items/:id/price/preview",
                post(handlers::materials::extras::preview_price),
            )
            .route("/materials/inventory/families", get(handlers::materials::extras::list_inventory_families))
            .route(
                "/materials/families",
                get(handlers::materials::extras::list_families)
                    .post(handlers::materials::extras::create_family),
            )
            .route("/materials/families/:id", put(handlers::materials::extras::rename_family))
            .route("/materials/families/membership", post(handlers::materials::extras::update_family_membership))
            .route("/materials/incidents", get(handlers::materials::extras::list_incidents))
            .route("/materials/incidents/stocks/:id", get(handlers::materials::extras::get_stock_incidents))
            .route("/materials/incidents/stock/report", post(handlers::materials::extras::report_stock_incident))
            .route("/materials/incidents/issues/:issue", get(handlers::materials::extras::get_issue_incidents))
            .route("/materials/incidents/issues/:issue/report", post(handlers::materials::extras::report_issue_incident))
            .route("/materials/incidents/issues/:issue/reports/:report/resolve", post(handlers::materials::extras::resolve_issue_incident))
            .route("/materials/inventory-counts/:id", get(handlers::materials::extras::get_inventory_count))
            .route("/materials/inventory-counts/:id/cancel", post(handlers::materials::extras::cancel_inventory_count))
            .route("/materials/inventory-counts/:id/lines", post(handlers::materials::extras::add_count_line))
            .route("/materials/inventory-counts/:id/lines/:lineId", put(handlers::materials::extras::update_count_line))
            .route("/materials/inventory-counts/:id/lines/:lineId/remove", post(handlers::materials::extras::remove_count_line))
            .route("/materials/inventory-counts/:id/lines/:lineId/refresh", post(handlers::materials::extras::refresh_count_line))
            .route("/materials/inventory-counts/:id/submit", post(handlers::materials::extras::submit_count))
            .route(
                "/materials/unit-label-rule",
                get(handlers::materials::extras::get_unit_label_rule)
                    .put(handlers::materials::extras::update_unit_label_rule),
            )
            .route("/materials/catalog/:id/opening-items", get(handlers::materials::extras::catalog_opening_items))
            .route(
                "/materials/catalog/:id/thresholds",
                get(handlers::materials::extras::get_catalog_thresholds)
                    .put(handlers::materials::batch6::set_catalog_thresholds),
            )
            .route(
                "/materials/:scope/:id/environment",
                get(handlers::materials::extras::get_environment)
                    .put(handlers::materials::batch6::set_environment),
            )
            .route("/materials/guest-borrows", get(handlers::materials::extras::list_guest_borrows))
            .route("/materials/legacy-archives", get(handlers::materials::extras::list_legacy_archives))
            .route("/materials/legacy-archives/issues", get(handlers::materials::batch5::legacy_empty_list))
            .route("/materials/legacy-archives/issues/:issueId", get(handlers::materials::batch5::legacy_detail_empty))
            .route("/materials/legacy-archives/requests", get(handlers::materials::batch5::legacy_empty_list))
            .route("/materials/legacy-archives/requests/:requestId/workbench", get(handlers::materials::batch5::legacy_detail_empty))
            .route("/materials/legacy-archives/requests/:requestId/carry", post(handlers::materials::batch5::legacy_carry_ok))
            .route("/materials/legacy-archives/:id", get(handlers::materials::extras::list_legacy_archive_kind))
            .route("/materials/legacy-archives/:id/issues/:issueId", get(handlers::materials::batch5::legacy_detail_empty))
            .route("/materials/legacy-archives/:id/issues/:issueId/carry", post(handlers::materials::batch5::legacy_carry_ok))
            .route("/materials/legacy-archives/:id/requests/:requestId/carry", post(handlers::materials::batch5::legacy_carry_ok))
            .route("/materials/legacy-archives/:id/tables", get(handlers::materials::batch5::legacy_detail_empty))
            .route("/materials/legacy-archives/:id/tables/:table", get(handlers::materials::batch5::legacy_empty_list))
            .route("/materials/legacy-archives/:id/requests/:requestId/snapshot", get(handlers::materials::batch5::legacy_detail_empty))
            .route("/materials/legacy-archives/:id/requests/:requestId/snapshot/export.xlsx", get(handlers::materials::batch6::legacy_snapshot_export_xlsx))
            .route("/materials/legacy-archives/:id/requests/:requestId/attachments/:file/download", get(handlers::materials::batch6::legacy_request_file_download))
            .route("/materials/legacy-archives/:id/attachments/:file/download", get(handlers::materials::batch6::legacy_archive_file_download))
            .route(
                "/materials/images",
                get(handlers::materials::material_images::list_images)
                    .post(handlers::materials::material_images::upload_image),
            )
            .route(
                "/materials/images/batch-summary",
                post(handlers::materials::material_images::batch_image_summary),
            )
            .route(
                "/materials/images/:id",
                axum::routing::patch(handlers::materials::material_images::patch_image)
                    .delete(handlers::materials::material_images::delete_image),
            )
            .route("/materials/images/:id/thumb", get(handlers::materials::material_images::get_image_thumb))
            .route("/materials/images/:id/raw", get(handlers::materials::material_images::get_image_raw))
            .route("/materials/backup", get(handlers::materials::backup_engine::export_backup_legacy))
            .route("/materials/backup/status", get(handlers::materials::backup_engine::get_backup_status))
            .route(
                "/materials/backup/config",
                get(handlers::materials::backup_engine::get_backup_status)
                    .put(handlers::materials::backup_engine::update_backup_config),
            )
            .route(
                "/materials/backup/targets",
                get(handlers::materials::backup_engine::list_backup_targets)
                    .post(handlers::materials::backup_engine::save_backup_target),
            )
            .route(
                "/materials/backup/targets/:id",
                delete(handlers::materials::backup_engine::delete_backup_target),
            )
            .route(
                "/materials/backup/targets/:id/test",
                post(handlers::materials::backup_engine::test_backup_target),
            )
            .route("/materials/backups", get(handlers::materials::backup_engine::list_backups))
            .route("/materials/backups/run", post(handlers::materials::backup_engine::run_backup_handler))
            .route("/materials/backups/:id/download", get(handlers::materials::backup_engine::download_backup_by_id))
            .route("/materials/backups/:id/push", post(handlers::materials::backup_engine::push_backup_by_id))
            .route("/materials/backups/:id/restore", post(handlers::materials::backup_engine::restore_from_record))
            .route("/materials/backups/:id", delete(handlers::materials::backup_engine::delete_backup_by_id))
            .merge(
                Router::new()
                    .route(
                        "/materials/backup/preflight-zip",
                        post(handlers::materials::backup_engine::preflight_backup_file),
                    )
                    .route(
                        "/materials/backup/restore-zip",
                        post(handlers::materials::backup_engine::restore_from_uploaded_zip),
                    )
                    .layer(DefaultBodyLimit::disable()),
            )
            .route("/materials/backup/preflight", post(handlers::materials::batch5::backup_preflight))
            .route("/materials/restore", post(handlers::materials::batch5::restore_backup))
            .route("/materials/catalog/import", post(handlers::materials::batch5::import_catalog))
            .route("/materials/openings/template.xlsx", get(handlers::materials::batch5::openings_template_xlsx))
            .route("/materials/openings/:id/export.xlsx", get(handlers::materials::batch5::export_opening_xlsx))
            .route(
                "/materials/watch/settings",
                get(handlers::materials::extras::get_watch_settings)
                    .put(handlers::materials::opening_counts::save_watch_settings),
            )
            .route("/materials/watch/rules/:kind/:target", put(handlers::materials::opening_counts::save_watch_rule))
            .route("/materials/watch/deferred", get(handlers::materials::extras::list_watch_deferred))
            .route("/materials/watch/reference-price/:id", get(handlers::materials::extras::get_reference_price))
            .route("/materials/watch/:key", get(handlers::materials::opening_counts::get_watch_item))
            .route("/materials/watch/:key/actions", post(handlers::materials::opening_counts::watch_action))
            .route(
                "/materials/catalog/:id/barcodes",
                get(handlers::materials::extras::list_catalog_barcodes)
                    .post(handlers::materials::batch4::add_catalog_barcode),
            )
            .route("/notifications", get(handlers::materials::opening_counts::notifications_inbox))
            .route(
                "/notifications/channel",
                get(handlers::materials::opening_counts::get_notification_channel)
                    .put(handlers::materials::opening_counts::save_notification_channel),
            )
            .route("/notifications/channel/test", post(handlers::materials::opening_counts::test_notification_channel))
            .route("/notifications/push-now", post(handlers::materials::opening_counts::push_watch_now))
            .route("/notifications/:month/read", post(handlers::materials::opening_counts::mark_notification_read))
            // Outbox Notification Center (LabFlow-aligned)
            .route("/notifications/summary", get(handlers::notifications_center::summary))
            .route("/notifications/link-settings", put(handlers::notifications_center::save_link_settings))
            .route("/notifications/channels", get(handlers::notifications_center::list_channels).post(handlers::notifications_center::create_channel))
            .route("/notifications/channels/:id", put(handlers::notifications_center::update_channel).delete(handlers::notifications_center::delete_channel))
            .route("/notifications/channels/:id/test", post(handlers::notifications_center::test_channel_by_id))
            .route("/notifications/rules", get(handlers::notifications_center::list_rules).post(handlers::notifications_center::create_rule))
            .route("/notifications/rules/:id", put(handlers::notifications_center::update_rule).delete(handlers::notifications_center::delete_rule))
            .route("/notifications/business-templates", get(handlers::notifications_center::list_templates))
            .route("/notifications/business-templates/:key", put(handlers::notifications_center::update_template))
            .route("/notifications/recipients", get(handlers::notifications_center::list_recipients))
            .route("/notifications/dingtalk-contacts", get(handlers::notifications_center::list_recipients).put(handlers::notifications_center::save_dingtalk_contacts))
            .route("/notifications/events", get(handlers::notifications_center::list_events))
            .route("/notifications/events/:id/retry", post(handlers::notifications_center::retry_event))
            .route("/notifications/process", post(handlers::notifications_center::process_now))
            .route("/notifications/deliveries/page", get(handlers::notifications_center::list_deliveries))
            .route("/notifications/inbox/page", get(handlers::notifications_center::inbox_page))
            .route("/notifications/inbox/unread-count", get(handlers::notifications_center::inbox_unread_count))
            .route("/notifications/inbox/read-all", put(handlers::notifications_center::inbox_read_all))
            .route("/notifications/inbox/:id/read", put(handlers::notifications_center::inbox_mark_read))
            .route("/materials/export.xlsx", get(handlers::materials::exports::export_stock_xlsx))
            .route("/materials/catalog/export.xlsx", get(handlers::materials::exports::catalog_export_xlsx))
            .route("/integration/v1/manifest", get(handlers::materials::exports::integration_manifest))
            .route(
                "/integration/v1/connections",
                get(handlers::materials::exports::list_connections).post(handlers::materials::exports::create_connection),
            )
            .route(
                "/integration/v1/connections/:id",
                axum::routing::patch(handlers::materials::batch5::patch_connection)
                    .delete(handlers::materials::exports::delete_connection),
            )
            .route("/integration/v1/connections/:id/rotate", post(handlers::materials::batch5::rotate_connection))
            .route("/integration/v1/material-expenses", get(handlers::materials::batch5::integration_material_expenses))
            .route("/integration/v1/material-outbound", get(handlers::materials::batch5::integration_material_outbound))
            .route("/integration/v1/material-ledger", get(handlers::materials::batch5::integration_inventory))
            .route("/integration/v1/inventory", get(handlers::materials::batch5::integration_inventory))
            .route("/integration/v1/datasets/:name", get(handlers::materials::batch5::integration_dataset))
            // Records, Asset Ledger, Maintenance Alerts, Service History, LabFlow Usage, Trash, Files
            .route("/records/maintenance-alerts", get(handlers::records::maintenance_alerts))
            .route("/records/labflow-instruments", get(handlers::records::list_labflow_instruments))
            .route(
                "/records",
                get(handlers::records::list_records).post(handlers::records::create_record),
            )
            .route(
                "/records/:id",
                get(handlers::records::get_record)
                    .put(handlers::records::update_record)
                    .delete(handlers::records::delete_record),
            )
            .route(
                "/records/:id/maintenance-cycle",
                put(handlers::records::update_maintenance_cycle),
            )
            .route(
                "/records/:id/history",
                get(handlers::records::list_asset_lifecycle_history),
            )
            .route(
                "/records/:id/service-history",
                get(handlers::records::list_service_history)
                    .post(handlers::records::create_service_history),
            )
            .route(
                "/records/:id/service-history/:eventId/end",
                post(handlers::records::end_service_history),
            )
            .route(
                "/records/:id/service-history/:eventId/files",
                post(handlers::records::upload_service_file),
            )
            .route(
                "/records/:id/service-history/:eventId/files/:fileId/download",
                get(handlers::records::download_service_file),
            )
            .route(
                "/records/:id/labflow-usage",
                get(handlers::records::get_asset_labflow_usage),
            )
            .route(
                "/templates/:id/import-asset",
                post(handlers::records::import_template_to_asset),
            )
            .route("/trash", get(handlers::records::list_trash))
            .route("/trash/:id/restore", post(handlers::records::restore_trash))
            .route("/trash/:id", delete(handlers::records::purge_trash))
            .route(
                "/files",
                get(handlers::files::list_files).post(handlers::files::upload_file),
            )
            .route("/files/:id/download", get(handlers::files::download_file))
            .route("/files/:id", delete(handlers::files::delete_file));

        let sweep_cache = state.cache.clone();
        let watch_state = state.clone();
        let notif_state = state.clone();
        let backup_state = state.clone();
        let app = Router::new()
            .merge(auth_routes.clone())
            .merge(lab_routes.clone())
            .nest("/api", auth_routes.merge(lab_routes.clone()))
            .nest("/api/lab", lab_routes)
            .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
            .layer(
                TraceLayer::new_for_http()
                    .on_request(())
                    .on_response(|res: &axum::http::Response<_>, latency: Duration, _span: &tracing::Span| {
                        let status = res.status().as_u16();
                        if status >= 400 || latency > Duration::from_millis(200) {
                            tracing::info!(status, latency_ms = latency.as_millis() as u64, "http");
                        }
                    }),
            )
            .with_state(state);

        // Background expired session/captcha/jti/lockout sweeper (keeps request paths O(1))
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(300));
            loop {
                ticker.tick().await;
                sweep_cache.sweep_expired();
            }
        });

        // Split watch push and notification outbox into independent tasks so slow HTTP calls never block each other
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            loop {
                ticker.tick().await;
                if let Err(e) = handlers::materials::opening_counts::run_watch_push_cycle(&watch_state, false).await {
                    tracing::warn!("watch push scheduler error: {:?}", e);
                }
            }
        });

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            loop {
                ticker.tick().await;
                if let Err(e) = handlers::notifications_center::process_pending(&notif_state, 50).await {
                    tracing::warn!("notification outbox scheduler error: {:?}", e);
                }
            }
        });

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            loop {
                ticker.tick().await;
                if let Err(e) = handlers::materials::backup_engine::run_auto_backup_tick(&backup_state).await {
                    tracing::warn!("auto backup scheduler error: {:?}", e);
                }
            }
        });

        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        tracing::info!("LabOS-WZ Rust backend ({}) listening on {}", env!("CARGO_PKG_VERSION"), addr);
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .expect("Failed to bind port");
        axum::serve(listener, app).await.expect("Server failed");
    });
}
