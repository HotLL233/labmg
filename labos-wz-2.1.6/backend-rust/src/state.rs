use crate::cache::MemoryCache;
use crate::config::AppConfig;
use crate::db::DbPool;
use reqwest::Client;
use std::time::Duration;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: DbPool,
    pub cache: MemoryCache,
    pub http: Client,
}

impl AppState {
    pub fn new(config: AppConfig, db: DbPool) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client");
        Self {
            config,
            db,
            cache: MemoryCache::default(),
            http,
        }
    }
}
