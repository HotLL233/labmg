use crate::cache::MemoryCache;
use crate::config::AppConfig;
use crate::db::DbPool;
use crate::read_cache::ReadCache;
use jsonwebtoken::{DecodingKey, EncodingKey, Validation};
use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: DbPool,
    pub cache: MemoryCache,
    pub read_cache: ReadCache,
    pub http: Client,
    pub jwt_decoding_key: Arc<DecodingKey>,
    pub jwt_encoding_key: Arc<EncodingKey>,
    pub jwt_validation: Arc<Validation>,
    pub jwt_validation_no_exp: Arc<Validation>,
}

impl AppState {
    pub fn new(config: AppConfig, db: DbPool) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(16)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client");
        let secret_bytes = config.token_secret.as_bytes();
        let jwt_decoding_key = Arc::new(DecodingKey::from_secret(secret_bytes));
        let jwt_encoding_key = Arc::new(EncodingKey::from_secret(secret_bytes));
        let mut jwt_validation = Validation::default();
        jwt_validation.validate_exp = true;
        let mut jwt_validation_no_exp = Validation::default();
        jwt_validation_no_exp.validate_exp = false;
        Self {
            config,
            db,
            cache: MemoryCache::default(),
            read_cache: ReadCache::default(),
            http,
            jwt_decoding_key,
            jwt_encoding_key,
            jwt_validation: Arc::new(jwt_validation),
            jwt_validation_no_exp: Arc::new(jwt_validation_no_exp),
        }
    }
}
