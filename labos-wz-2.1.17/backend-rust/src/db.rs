use crate::config::AppConfig;
use crate::error::AppError;
use deadpool_postgres::{
    Client as PooledClient, Config as PoolConfig, ManagerConfig, Pool, RecyclingMethod, Runtime,
    Transaction,
};
use tokio_postgres::{types::ToSql, NoTls, Row};

#[derive(Clone)]
pub struct DbPool(Pool);

impl DbPool {
    pub async fn get(&self) -> Result<PooledClient, AppError> {
        self.0.get().await.map_err(AppError::from)
    }

    #[allow(dead_code)]
    pub fn inner(&self) -> &Pool {
        &self.0
    }
}

/// Extension trait adding `prepare_cached` convenience helpers for both pooled clients and transactions.
/// Only pass static / low-cardinality SQL strings to `*_c` methods to keep the per-connection statement cache bounded.
#[axum::async_trait]
pub trait PgCached {
    async fn query_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error>;

    async fn query_one_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Row, tokio_postgres::Error>;

    async fn query_opt_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Option<Row>, tokio_postgres::Error>;

    async fn execute_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error>;
}

#[axum::async_trait]
impl PgCached for PooledClient {
    async fn query_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query(&stmt, params).await
    }

    async fn query_one_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Row, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query_one(&stmt, params).await
    }

    async fn query_opt_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Option<Row>, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query_opt(&stmt, params).await
    }

    async fn execute_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.execute(&stmt, params).await
    }
}

#[axum::async_trait]
impl<'a> PgCached for Transaction<'a> {
    async fn query_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<Row>, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query(&stmt, params).await
    }

    async fn query_one_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Row, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query_one(&stmt, params).await
    }

    async fn query_opt_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Option<Row>, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.query_opt(&stmt, params).await
    }

    async fn execute_c(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<u64, tokio_postgres::Error> {
        let stmt = self.prepare_cached(sql).await?;
        self.execute(&stmt, params).await
    }
}

pub async fn init_pool(cfg: &AppConfig) -> Result<DbPool, String> {
    let mut pc = PoolConfig::new();
    pc.host = Some(cfg.db_host.clone());
    pc.port = Some(cfg.db_port);
    pc.dbname = Some(cfg.db_name.clone());
    pc.user = Some(cfg.db_user.clone());
    if !cfg.db_password.is_empty() {
        pc.password = Some(cfg.db_password.clone());
    }
    pc.manager = Some(ManagerConfig {
        recycling_method: RecyclingMethod::Fast,
    });
    pc.pool = Some(deadpool_postgres::PoolConfig::new(32));

    let pool = pc
        .create_pool(Some(Runtime::Tokio1), NoTls)
        .map_err(|e| format!("Failed to create PostgreSQL pool: {e}"))?;

    let mut warmed = Vec::with_capacity(12);
    for _ in 0..12 {
        match pool.get().await {
            Ok(c) => warmed.push(c),
            Err(e) => {
                if warmed.is_empty() {
                    return Err(format!("Failed to connect to PostgreSQL: {e}"));
                }
                tracing::warn!("Pool pre-warm stopped early: {e}");
                break;
            }
        }
    }
    drop(warmed);

    Ok(DbPool(pool))
}

pub async fn audit_event<C: PgCached + Sync>(
    conn: &C,
    action: &str,
    entity: &str,
    entity_id: &str,
    user_id: i64,
    display_name: &str,
    detail: &str,
) -> Result<(), tokio_postgres::Error> {
    conn.execute_c(
        "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) VALUES ($1, $2, $3, $4, $5, $6)",
        &[&action, &entity, &entity_id, &user_id, &display_name, &detail],
    )
    .await?;
    Ok(())
}
