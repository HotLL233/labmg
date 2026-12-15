use std::env;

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
    pub labflow_sso_secret: String,
    pub labflow_base_url: String,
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

        Self {
            port,
            db_host,
            db_port,
            db_name,
            db_user,
            db_password,
            token_secret,
            token_expire_minutes: 30,
            labflow_sso_secret,
            labflow_base_url: if labflow_base_url.is_empty() {
                "http://127.0.0.1:8000".into()
            } else {
                labflow_base_url
            },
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
