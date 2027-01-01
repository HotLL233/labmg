use crate::cache::now_epoch_secs;
use crate::db::{DbPool, PgCached};
use crate::error::AppError;
use crate::handlers::materials::storage_recommend::EffectiveAiConfig;
use crate::handlers::sso::EffectiveSsoConfig;
use arc_swap::ArcSwap;
use bytes::Bytes;
use dashmap::DashMap;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseCatalogItemDto {
    pub code: String,
    pub name: String,
    pub spec: String,
    pub unit: String,
    pub category_code: String,
    pub category_name: String,
    pub purchasable: bool,
}

#[derive(Debug)]
pub struct PurchaseCatalogEntry {
    pub item: PurchaseCatalogItemDto,
    pub name_lower_trim: String,
    pub code_lower_trim: String,
    pub haystack_lower: String,
    pub name_trim_chars: usize,
}

#[derive(Debug)]
pub struct PurchaseCatalogIndex {
    /// Pre-sorted in PostgreSQL's exact `(purchasable DESC, code ASC)` collation order.
    pub entries: Vec<PurchaseCatalogEntry>,
}

impl PurchaseCatalogIndex {
    pub fn from_rows(rows: Vec<tokio_postgres::Row>) -> Self {
        let mut entries = Vec::with_capacity(rows.len());
        for r in rows {
            let code: String = r.get(0);
            let name: String = r.get(1);
            let spec: String = r.get(2);
            let unit: String = r.get(3);
            let category_code: String = r.get(4);
            let category_name: String = r.get(5);
            let purchasable: bool = r.get(6);

            let name_trim = name.trim();
            let name_trim_chars = name_trim.chars().count();
            let name_lower_trim = name_trim.to_lowercase();
            let code_lower_trim = code.trim().to_lowercase();
            let haystack_lower =
                format!("{code} {name} {spec} {category_name}").to_lowercase();

            entries.push(PurchaseCatalogEntry {
                item: PurchaseCatalogItemDto {
                    code,
                    name,
                    spec,
                    unit,
                    category_code,
                    category_name,
                    purchasable,
                },
                name_lower_trim,
                code_lower_trim,
                haystack_lower,
                name_trim_chars,
            });
        }
        Self { entries }
    }

    /// Exact semantic match to `purchase_catalog::list` SQL query & 5-level `keyword_order_expr`.
    pub fn search(&self, kw_trimmed: &str, page: i64, page_size: usize) -> (Vec<PurchaseCatalogItemDto>, usize) {
        let offset = ((page.max(1) - 1) as usize).saturating_mul(page_size);
        if kw_trimmed.is_empty() {
            let total = self.entries.len();
            if offset >= total {
                return (Vec::new(), total);
            }
            let end = (offset + page_size).min(total);
            let items = self.entries[offset..end]
                .iter()
                .map(|e| e.item.clone())
                .collect();
            return (items, total);
        }

        let kw_l = kw_trimmed.to_lowercase();
        let mut hits: Vec<(u8, usize, usize)> = Vec::new();
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.haystack_lower.contains(&kw_l) {
                continue;
            }
            let rank = if e.name_lower_trim == kw_l || e.code_lower_trim == kw_l {
                0u8
            } else if e.name_lower_trim.starts_with(&kw_l) || e.code_lower_trim.starts_with(&kw_l) {
                1u8
            } else if e.name_lower_trim.contains(&kw_l) {
                2u8
            } else {
                3u8
            };
            hits.push((rank, e.name_trim_chars, idx));
        }

        let total = hits.len();
        if offset >= total {
            return (Vec::new(), total);
        }
        let end = (offset + page_size).min(total);
        if end < total {
            hits.select_nth_unstable(end);
            hits[..end].sort_unstable();
        } else {
            hits.sort_unstable();
        }
        let items = hits[offset..end]
            .iter()
            .map(|&(_, _, idx)| self.entries[idx].item.clone())
            .collect();
        (items, total)
    }
}

#[derive(Clone, Debug)]
pub struct ViewerScope {
    pub empty: bool,
    pub mode: String,
    pub region_ids: Vec<i64>,
    pub warehouses: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MetaBase {
    pub opening_closed: bool,
    pub categories: Vec<Value>,
    pub regions: Vec<Value>,
    pub viewer_regions: Vec<Value>,
    pub units: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct WatchScheduleCache {
    pub push_enabled: bool,
    pub push_day: i32,
    pub push_time: String,
    pub last_checked_month: Option<String>,
    pub already_pushed_month: Option<String>,
}

#[derive(Clone)]
pub struct ReadCache {
    // 1. PurchaseCatalogIndex (ArcSwap + single-flight loader)
    purchase_catalog: Arc<ArcSwap<Option<Arc<PurchaseCatalogIndex>>>>,
    purchase_catalog_load_lock: Arc<Mutex<()>>,

    // 2. RolePermCache
    role_perms: Arc<DashMap<i64, Arc<(HashSet<String>, HashSet<String>)>>>,
    viewer_scope: Arc<ArcSwap<Option<Arc<ViewerScope>>>>,

    // 3. DictMetaCache
    meta_base: Arc<ArcSwap<Option<Arc<MetaBase>>>>,
    storage_places: Arc<DashMap<String, Bytes>>,
    numbering_rules: Arc<ArcSwap<Option<Bytes>>>,
    unit_label_rule: Arc<ArcSwap<Option<Bytes>>>,
    watch_settings: Arc<ArcSwap<Option<Bytes>>>,
    watch_schedule: Arc<ArcSwap<Option<Arc<WatchScheduleCache>>>>,

    // 4. UiConfigCache (pre-serialized full JSON envelope Bytes)
    ui_config_bytes: Arc<DashMap<String, Bytes>>,

    // 5. SysAndSsoConfigCache
    captcha_enabled: Arc<ArcSwap<Option<(bool, u64)>>>,
    sso_config: Arc<ArcSwap<Option<Arc<EffectiveSsoConfig>>>>,
    ai_config: Arc<ArcSwap<Option<Arc<EffectiveAiConfig>>>>,
    integration_tokens: Arc<DashMap<String, (bool, bool)>>,
    recipients_bytes: Arc<ArcSwap<Option<Bytes>>>,

    // 6. StaticBytesCache
    pub openings_template_xlsx: Arc<OnceLock<Bytes>>,
    catalog_template_xlsx: Arc<ArcSwap<Option<Bytes>>>,
    pub integration_manifest: Arc<OnceLock<Bytes>>,
}

impl Default for ReadCache {
    fn default() -> Self {
        Self {
            purchase_catalog: Arc::new(ArcSwap::from_pointee(None)),
            purchase_catalog_load_lock: Arc::new(Mutex::new(())),
            role_perms: Arc::new(DashMap::new()),
            viewer_scope: Arc::new(ArcSwap::from_pointee(None)),
            meta_base: Arc::new(ArcSwap::from_pointee(None)),
            storage_places: Arc::new(DashMap::new()),
            numbering_rules: Arc::new(ArcSwap::from_pointee(None)),
            unit_label_rule: Arc::new(ArcSwap::from_pointee(None)),
            watch_settings: Arc::new(ArcSwap::from_pointee(None)),
            watch_schedule: Arc::new(ArcSwap::from_pointee(None)),
            ui_config_bytes: Arc::new(DashMap::new()),
            captcha_enabled: Arc::new(ArcSwap::from_pointee(None)),
            sso_config: Arc::new(ArcSwap::from_pointee(None)),
            ai_config: Arc::new(ArcSwap::from_pointee(None)),
            integration_tokens: Arc::new(DashMap::new()),
            recipients_bytes: Arc::new(ArcSwap::from_pointee(None)),
            openings_template_xlsx: Arc::new(OnceLock::new()),
            catalog_template_xlsx: Arc::new(ArcSwap::from_pointee(None)),
            integration_manifest: Arc::new(OnceLock::new()),
        }
    }
}

impl ReadCache {
    // --- PurchaseCatalogIndex ---
    pub async fn get_or_load_purchase_catalog(
        &self,
        db: &DbPool,
    ) -> Result<Arc<PurchaseCatalogIndex>, AppError> {
        if let Some(idx) = self.purchase_catalog.load_full().as_ref() {
            return Ok(Arc::clone(idx));
        }
        let _guard = self.purchase_catalog_load_lock.lock().await;
        if let Some(idx) = self.purchase_catalog.load_full().as_ref() {
            return Ok(Arc::clone(idx));
        }
        let conn = db.get().await?;
        let rows = conn
            .query_c(
                "SELECT code, name, specification, unit, category_code, category_name, purchasable \
                 FROM lab_purchase_catalog ORDER BY purchasable DESC, code ASC",
                &[],
            )
            .await?;
        drop(conn);
        let idx = tokio::task::spawn_blocking(move || Arc::new(PurchaseCatalogIndex::from_rows(rows)))
            .await
            .map_err(AppError::internal)?;
        self.purchase_catalog.store(Arc::new(Some(Arc::clone(&idx))));
        Ok(idx)
    }

    pub fn set_purchase_catalog(&self, idx: Arc<PurchaseCatalogIndex>) {
        self.purchase_catalog.store(Arc::new(Some(idx)));
    }

    pub fn invalidate_purchase_catalog(&self) {
        self.purchase_catalog.store(Arc::new(None));
    }

    // --- RolePermCache ---
    pub fn get_role_perms(&self, user_id: i64) -> Option<Arc<(HashSet<String>, HashSet<String>)>> {
        self.role_perms.get(&user_id).map(|e| Arc::clone(e.value()))
    }

    pub fn put_role_perms(&self, user_id: i64, roles: HashSet<String>, perms: HashSet<String>) -> Arc<(HashSet<String>, HashSet<String>)> {
        let arc = Arc::new((roles, perms));
        self.role_perms.insert(user_id, Arc::clone(&arc));
        arc
    }

    pub fn invalidate_user_perms(&self, user_id: i64) {
        self.role_perms.remove(&user_id);
        self.recipients_bytes.store(Arc::new(None));
    }

    pub fn invalidate_all_role_perms(&self) {
        self.role_perms.clear();
        self.viewer_scope.store(Arc::new(None));
        self.recipients_bytes.store(Arc::new(None));
    }

    pub fn get_viewer_scope(&self) -> Option<Arc<ViewerScope>> {
        self.viewer_scope.load_full().as_ref().clone()
    }

    pub fn put_viewer_scope(&self, scope: ViewerScope) -> Arc<ViewerScope> {
        let arc = Arc::new(scope);
        self.viewer_scope.store(Arc::new(Some(Arc::clone(&arc))));
        arc
    }

    // --- DictMetaCache ---
    pub fn get_meta_base(&self) -> Option<Arc<MetaBase>> {
        self.meta_base.load_full().as_ref().clone()
    }

    pub fn put_meta_base(&self, base: MetaBase) -> Arc<MetaBase> {
        let arc = Arc::new(base);
        self.meta_base.store(Arc::new(Some(Arc::clone(&arc))));
        arc
    }

    pub fn invalidate_meta_and_dicts(&self) {
        self.meta_base.store(Arc::new(None));
        self.storage_places.clear();
        self.catalog_template_xlsx.store(Arc::new(None));
    }

    pub fn get_storage_places(&self, active_filter: &str) -> Option<Bytes> {
        self.storage_places.get(active_filter).map(|e| e.value().clone())
    }

    pub fn put_storage_places(&self, active_filter: String, bytes: Bytes) {
        self.storage_places.insert(active_filter, bytes);
    }

    pub fn invalidate_storage_places(&self) {
        self.storage_places.clear();
    }

    pub fn get_numbering_rules(&self) -> Option<Bytes> {
        self.numbering_rules.load_full().as_ref().clone()
    }

    pub fn put_numbering_rules(&self, bytes: Bytes) {
        self.numbering_rules.store(Arc::new(Some(bytes)));
    }

    pub fn get_unit_label_rule(&self) -> Option<Bytes> {
        self.unit_label_rule.load_full().as_ref().clone()
    }

    pub fn put_unit_label_rule(&self, bytes: Bytes) {
        self.unit_label_rule.store(Arc::new(Some(bytes)));
    }

    pub fn invalidate_numbering_rules(&self) {
        self.numbering_rules.store(Arc::new(None));
        self.unit_label_rule.store(Arc::new(None));
    }

    pub fn get_watch_settings(&self) -> Option<Bytes> {
        self.watch_settings.load_full().as_ref().clone()
    }

    pub fn put_watch_settings(&self, bytes: Bytes) {
        self.watch_settings.store(Arc::new(Some(bytes)));
    }

    pub fn get_watch_schedule(&self) -> Option<Arc<WatchScheduleCache>> {
        self.watch_schedule.load_full().as_ref().clone()
    }

    pub fn put_watch_schedule(&self, sched: WatchScheduleCache) {
        self.watch_schedule.store(Arc::new(Some(Arc::new(sched))));
    }

    pub fn invalidate_watch_settings(&self) {
        self.watch_settings.store(Arc::new(None));
        self.watch_schedule.store(Arc::new(None));
    }

    // --- UiConfigCache ---
    pub fn get_ui_config(&self, panel: &str) -> Option<Bytes> {
        self.ui_config_bytes.get(panel).map(|e| e.value().clone())
    }

    pub fn put_ui_config(&self, panel: String, bytes: Bytes) {
        self.ui_config_bytes.insert(panel, bytes);
    }

    pub fn invalidate_ui_config(&self, panel: &str) {
        self.ui_config_bytes.remove(panel);
    }

    // --- SysAndSsoConfigCache ---
    /// 10-second TTL so external SQL updates in tests/ops take effect cleanly while eliminating per-login DB queries.
    pub fn get_captcha_enabled(&self) -> Option<bool> {
        let now = now_epoch_secs();
        if let Some((enabled, exp)) = *self.captcha_enabled.load_full() {
            if exp > now {
                return Some(enabled);
            }
        }
        None
    }

    pub fn put_captcha_enabled(&self, enabled: bool) {
        self.captcha_enabled
            .store(Arc::new(Some((enabled, now_epoch_secs() + 10))));
    }

    pub fn get_sso_config(&self) -> Option<Arc<EffectiveSsoConfig>> {
        self.sso_config.load_full().as_ref().clone()
    }

    pub fn put_sso_config(&self, cfg: EffectiveSsoConfig) -> Arc<EffectiveSsoConfig> {
        let arc = Arc::new(cfg);
        self.sso_config.store(Arc::new(Some(Arc::clone(&arc))));
        arc
    }

    pub fn invalidate_sso_config(&self) {
        self.sso_config.store(Arc::new(None));
    }

    pub fn get_ai_config(&self) -> Option<Arc<EffectiveAiConfig>> {
        self.ai_config.load_full().as_ref().clone()
    }

    pub fn put_ai_config(&self, cfg: EffectiveAiConfig) -> Arc<EffectiveAiConfig> {
        let arc = Arc::new(cfg);
        self.ai_config.store(Arc::new(Some(Arc::clone(&arc))));
        arc
    }

    pub fn invalidate_ai_config(&self) {
        self.ai_config.store(Arc::new(None));
    }

    pub fn get_integration_token(&self, sha256_hex: &str) -> Option<(bool, bool)> {
        self.integration_tokens.get(sha256_hex).map(|e| *e.value())
    }

    pub fn put_integration_token(&self, sha256_hex: String, val: (bool, bool)) {
        self.integration_tokens.insert(sha256_hex, val);
    }

    pub fn invalidate_integration_tokens(&self) {
        self.integration_tokens.clear();
    }

    pub fn get_recipients(&self) -> Option<Bytes> {
        self.recipients_bytes.load_full().as_ref().clone()
    }

    pub fn put_recipients(&self, bytes: Bytes) {
        self.recipients_bytes.store(Arc::new(Some(bytes)));
    }

    pub fn invalidate_recipients(&self) {
        self.recipients_bytes.store(Arc::new(None));
    }

    // --- StaticBytesCache ---
    pub fn get_catalog_template_xlsx(&self) -> Option<Bytes> {
        self.catalog_template_xlsx.load_full().as_ref().clone()
    }

    pub fn put_catalog_template_xlsx(&self, bytes: Bytes) {
        self.catalog_template_xlsx.store(Arc::new(Some(bytes)));
    }

    pub fn invalidate_catalog_template_xlsx(&self) {
        self.catalog_template_xlsx.store(Arc::new(None));
    }

    pub fn invalidate_all_after_restore(&self) {
        self.invalidate_purchase_catalog();
        self.invalidate_all_role_perms();
        self.invalidate_meta_and_dicts();
        self.invalidate_numbering_rules();
        self.invalidate_watch_settings();
        self.ui_config_bytes.clear();
        self.invalidate_sso_config();
        self.invalidate_ai_config();
        self.invalidate_integration_tokens();
        self.captcha_enabled.store(Arc::new(None));
    }
}
