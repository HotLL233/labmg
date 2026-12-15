use crate::config::AppConfig;
use crate::error::AppError;
use postgres::{Client, Config as PgConfig, GenericClient, NoTls};
use r2d2::{ManageConnection, Pool};

#[derive(Clone)]
pub struct PgManager {
    host: String,
    port: u16,
    dbname: String,
    user: String,
    password: String,
}

impl PgManager {
    pub fn new(cfg: &AppConfig) -> Self {
        Self {
            host: cfg.db_host.clone(),
            port: cfg.db_port,
            dbname: cfg.db_name.clone(),
            user: cfg.db_user.clone(),
            password: cfg.db_password.clone(),
        }
    }

    fn build_pg_config(&self) -> PgConfig {
        let mut c = PgConfig::new();
        c.host(&self.host)
            .port(self.port)
            .dbname(&self.dbname)
            .user(&self.user);
        if !self.password.is_empty() {
            c.password(&self.password);
        }
        c
    }
}

impl ManageConnection for PgManager {
    type Connection = Client;
    type Error = postgres::Error;

    fn connect(&self) -> Result<Self::Connection, Self::Error> {
        self.build_pg_config().connect(NoTls)
    }

    fn is_valid(&self, conn: &mut Self::Connection) -> Result<(), Self::Error> {
        conn.simple_query("SELECT 1").map(|_| ())
    }

    fn has_broken(&self, conn: &mut Self::Connection) -> bool {
        conn.is_closed()
    }
}

#[derive(Clone)]
pub struct DbPool(Pool<PgManager>);

impl DbPool {
    pub fn get(&self) -> Result<r2d2::PooledConnection<PgManager>, r2d2::Error> {
        self.0.get()
    }

    pub async fn run<F, R>(&self, f: F) -> Result<R, AppError>
    where
        F: FnOnce(&mut Client) -> Result<R, AppError> + Send + 'static,
        R: Send + 'static,
    {
        let pool = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get()?;
            f(&mut conn)
        })
        .await
        .map_err(AppError::internal)?
    }
}

pub fn init_pool(cfg: &AppConfig) -> Result<DbPool, r2d2::Error> {
    let pool = Pool::builder()
        .max_size(16)
        .min_idle(Some(2))
        .build(PgManager::new(cfg))?;
    Ok(DbPool(pool))
}

pub fn audit_event<C: GenericClient>(
    conn: &mut C,
    action: &str,
    entity: &str,
    entity_id: &str,
    user_id: i64,
    display_name: &str,
    detail: &str,
) -> Result<(), postgres::Error> {
    conn.execute(
        "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) VALUES ($1, $2, $3, $4, $5, $6)",
        &[&action, &entity, &entity_id, &user_id, &display_name, &detail],
    )?;
    Ok(())
}
