use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub port: u16,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub token_secret: String,
    pub token_expire_minutes: i64,
    pub admin_password: String,
    pub labflow_sso_secret: String,
    pub labflow_base_url: String,
    pub upload_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub pg_bin_dir: String,
    pub ai_enabled: bool,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key: String,
    pub ai_timeout_ms: i32,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let port = env::var("LABOS_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8080);

        let (db_host, db_port, db_name) = parse_jdbc_url(
            env::var("LABOS_DB_URL")
                .unwrap_or_else(|_| "jdbc:postgresql://127.0.0.1:55433/labos".into()),
        );

        let db_user = env::var("LABOS_DB_USER").unwrap_or_else(|_| "labos_app".into());
        let db_password = env::var("LABOS_DB_PASSWORD").unwrap_or_default();
        let token_secret = env::var("LABOS_TOKEN_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "labos-wz-default-jwt-secret-change-in-prod-2026".into());
        let admin_password = env::var("LABOS_ADMIN_PASSWORD").unwrap_or_default();

        let labflow_sso_secret = env::var("LABFLOW_MATERIALS_SSO_SECRET")
            .unwrap_or_default()
            .trim()
            .to_string();

        let labflow_base_url = env::var("LABFLOW_INTERNAL_URL")
            .or_else(|_| env::var("LABFLOW_API_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:8000".into())
            .trim()
            .trim_end_matches('/')
            .to_string();

        let data_dir = env::var("LABOS_DATA_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("data"));
        let upload_dir = env::var("LABOS_UPLOAD_PATH")
            .or_else(|_| env::var("LABOS_UPLOAD_DIR"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("uploads"));
        let backup_dir = env::var("LABOS_BACKUP_PATH")
            .or_else(|_| env::var("LABOS_BACKUP_DIR"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("backups"));
        let pg_bin_dir = env::var("LABOS_PG_BIN")
            .unwrap_or_default()
            .trim()
            .to_string();

        let ai_enabled = env::var("LABOS_AI_ENABLED")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        let ai_base_url = env::var("LABOS_AI_BASE_URL")
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/')
            .to_string();
        let ai_model = env::var("LABOS_AI_MODEL").unwrap_or_default().trim().to_string();
        let ai_api_key = env::var("LABOS_AI_API_KEY").unwrap_or_default().trim().to_string();
        let ai_timeout_ms = env::var("LABOS_AI_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .map(|v| v.clamp(1000, 30000))
            .unwrap_or(8000);

        Self {
            port,
            db_host,
            db_port,
            db_name,
            db_user,
            db_password,
            token_secret,
            token_expire_minutes: 30,
            admin_password,
            labflow_sso_secret,
            labflow_base_url: if labflow_base_url.is_empty() {
                "http://127.0.0.1:8000".into()
            } else {
                labflow_base_url
            },
            upload_dir,
            backup_dir,
            pg_bin_dir,
            ai_enabled,
            ai_base_url,
            ai_model,
            ai_api_key,
            ai_timeout_ms,
        }
    }
}

fn parse_jdbc_url(url: String) -> (String, u16, String) {
    let trimmed = url.strip_prefix("jdbc:postgresql://").unwrap_or(&url);
    let (host_port, db_part) = trimmed.split_once('/').unwrap_or((trimmed, "labos"));
    let db_name = db_part.split('?').next().unwrap_or("labos").to_string();
    let (host, port) = if let Some((h, p)) = host_port.split_once(':') {
        (h.to_string(), p.parse().unwrap_or(5432))
    } else {
        (host_port.to_string(), 5432)
    };
    (
        if host.is_empty() { "127.0.0.1".into() } else { host },
        port,
        if db_name.is_empty() { "labos".into() } else { db_name },
    )
}
