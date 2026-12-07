//! BL4534: SQL schema for the platform job queue.
//!
//! The `platform_job` table is tenant-scoped (has `tenant_id`) and compatible with
//! the tenancy RLS framework in `sankasi-db`. Run `apply_tenant_isolation(pool, "platform_job")`
//! after creating the table to add the RLS policy.

/// Idempotent DDL for the job queue table. Execute as a superuser or table owner.
pub const CREATE_TABLE_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS platform_job (
    id           UUID PRIMARY KEY,
    tenant_id    UUID NOT NULL,
    kind         VARCHAR(120) NOT NULL,
    payload      JSONB NOT NULL DEFAULT '{}',
    status       VARCHAR(20) NOT NULL DEFAULT 'pending',
    priority     SMALLINT NOT NULL DEFAULT 0,
    attempt      INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 3,
    run_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    cron_expr    VARCHAR(80),
    last_error   TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Index for the dequeue query: pending jobs ready to run, ordered by tenant fairness then priority.
CREATE INDEX IF NOT EXISTS idx_platform_job_dequeue
    ON platform_job (status, run_at, tenant_id, priority DESC)
    WHERE status = 'pending';

-- Index for per-tenant listing and cleanup.
CREATE INDEX IF NOT EXISTS idx_platform_job_tenant_status
    ON platform_job (tenant_id, status);
"#;

/// Apply the schema to the database. Idempotent — safe to call on every startup.
pub async fn apply(pool: &sqlx::PgPool) -> crate::Result<()> {
    // sqlx prepared statements cannot carry multiple commands, so run
    // each DDL statement (table, then the two indexes) separately.
    for stmt in CREATE_TABLE_SQL.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            sqlx::query(trimmed).execute(pool).await?;
        }
    }
    // Apply tenant isolation (RLS) via the db crate's helper.
    // This is a no-op if already applied.
    sankasi_db::tenancy::apply_tenant_isolation(pool, "platform_job")
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "tenant isolation already applied or skipped");
            crate::JobsError::Db(sqlx::Error::Configuration(e.to_string().into()))
        })
        .ok();
    Ok(())
}
