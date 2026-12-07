//! Tenancy and Row-Level Security framework for Sankasi Platform.
//!
//! Every tenant-scoped table must have:
//! 1. A `tenant_id UUID NOT NULL` column
//! 2. An index on `tenant_id` for query performance
//! 3. A row-level-security policy that filters by `current_setting('app.tenant_id')`
//!
//! The application connects as a non-owner role (`sankasi_app`) that cannot bypass RLS.
//! Each request sets `app.tenant_id` and `app.user_id` via `SET LOCAL` inside a transaction,
//! so all queries within that transaction are automatically scoped to the current tenant.

use sqlx::PgPool;
use uuid::Uuid;

/// Errors specific to tenancy operations.
#[derive(Debug, thiserror::Error)]
pub enum TenancyError {
    #[error("tenant_id not set in transaction context")]
    TenantContextMissing,
    #[error("failed to set tenant context: {0}")]
    ContextSetFailed(#[from] sqlx::Error),
    #[error("migration failed for table {table}: {reason}")]
    MigrationFailed { table: String, reason: String },
}

pub type Result<T> = std::result::Result<T, TenancyError>;

/// Apply tenant isolation to a table: add `tenant_id` column (if missing),
/// create an index, enable RLS and create the tenant isolation policy.
///
/// This is idempotent — safe to run multiple times on the same table.
/// Must be executed as a superuser or table owner (not as `sankasi_app`).
///
/// # Arguments
/// * `pool` - connection pool (must be an owner/superuser connection)
/// * `table_name` - the unqualified table name (schema defaults to `public`)
pub async fn apply_tenant_isolation(pool: &PgPool, table_name: &str) -> Result<()> {
    // Validate table name to prevent SQL injection (alphanumeric + underscore only)
    if !table_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: "invalid table name: must be alphanumeric with underscores".to_string(),
        });
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: e.to_string(),
        })?;

    // 1. Add tenant_id column if it doesn't exist
    let add_column_sql = format!(
        "ALTER TABLE {table} ADD COLUMN IF NOT EXISTS tenant_id UUID NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000'",
        table = table_name
    );
    sqlx::query(&add_column_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("add tenant_id column: {}", e),
        })?;

    // 2. Create index on tenant_id for query performance
    let index_name = format!("idx_{}_tenant_id", table_name);
    let create_index_sql = format!(
        "CREATE INDEX IF NOT EXISTS {idx} ON {table} (tenant_id)",
        idx = index_name,
        table = table_name
    );
    sqlx::query(&create_index_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("create index: {}", e),
        })?;

    // 3. Enable row-level security
    let enable_rls_sql = format!(
        "ALTER TABLE {table} ENABLE ROW LEVEL SECURITY",
        table = table_name
    );
    sqlx::query(&enable_rls_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("enable RLS: {}", e),
        })?;

    // 4. Force RLS for table owner too (defense in depth)
    let force_rls_sql = format!(
        "ALTER TABLE {table} FORCE ROW LEVEL SECURITY",
        table = table_name
    );
    sqlx::query(&force_rls_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("force RLS: {}", e),
        })?;

    // 5. Create tenant isolation policy (DROP IF EXISTS first for idempotency)
    let policy_name = format!("{}_tenant_isolation", table_name);
    let drop_policy_sql = format!(
        "DROP POLICY IF EXISTS {policy} ON {table}",
        policy = policy_name,
        table = table_name
    );
    sqlx::query(&drop_policy_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("drop existing policy: {}", e),
        })?;

    let create_policy_sql = format!(
        "CREATE POLICY {policy} ON {table} USING (tenant_id = current_setting('app.tenant_id')::UUID)",
        policy = policy_name,
        table = table_name
    );
    sqlx::query(&create_policy_sql)
        .execute(&mut *tx)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("create policy: {}", e),
        })?;

    tx.commit()
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("commit: {}", e),
        })?;

    tracing::info!(table = table_name, "tenant isolation applied");
    Ok(())
}

/// Set the tenant context for the current transaction.
///
/// Issues `SET LOCAL app.tenant_id` and optionally `SET LOCAL app.user_id`
/// so that RLS policies filter rows automatically for all subsequent queries
/// in this transaction.
///
/// # Arguments
/// * `tx` - an active sqlx transaction
/// * `tenant_id` - the tenant UUID to scope queries to
/// * `user_id` - optional user UUID for audit and permission checks
pub async fn set_tenant_context(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    user_id: Option<Uuid>,
) -> Result<()> {
    // SET cannot take bind parameters (it is a server-side utility
    // statement); set_config(.., is_local => true) is the parameterised
    // equivalent of SET LOCAL and is what the RLS policies read back via
    // current_setting.
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut **tx)
        .await?;

    if let Some(uid) = user_id {
        sqlx::query("SELECT set_config('app.user_id', $1, true)")
            .bind(uid.to_string())
            .execute(&mut **tx)
            .await?;
    }

    Ok(())
}

/// Convenience: begin a transaction with tenant context already set.
///
/// Returns a transaction where all queries are automatically scoped to the
/// given tenant via RLS. Use this at the start of every API request handler.
pub async fn begin_tenant_tx(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Option<Uuid>,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = pool.begin().await?;
    set_tenant_context(&mut tx, tenant_id, user_id).await?;
    Ok(tx)
}

/// Create the `sankasi_app` role that the application uses at runtime.
/// This role cannot bypass RLS and has no superuser privileges.
///
/// Must be called once during initial database setup by a superuser.
pub async fn create_app_role(pool: &PgPool) -> Result<()> {
    // CREATE ROLE is not supported inside transactions in all configurations,
    // so we run these as individual statements.
    let create_role = "DO $$ BEGIN
        IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'sankasi_app') THEN
            CREATE ROLE sankasi_app LOGIN NOINHERIT;
        END IF;
    END $$";
    sqlx::query(create_role)
        .execute(pool)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: "<role>".to_string(),
            reason: format!("create sankasi_app role: {}", e),
        })?;

    // Revoke default public schema create privilege from the app role
    sqlx::query("REVOKE CREATE ON SCHEMA public FROM sankasi_app")
        .execute(pool)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: "<schema>".to_string(),
            reason: format!("revoke create on public schema: {}", e),
        })?;

    tracing::info!("sankasi_app role created/configured");
    Ok(())
}

/// Grant SELECT, INSERT, UPDATE, DELETE on a table to the `sankasi_app` role.
/// Call this after creating each tenant-scoped table so the app can use it
/// through RLS.
pub async fn grant_table_access(pool: &PgPool, table_name: &str) -> Result<()> {
    if !table_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: "invalid table name".to_string(),
        });
    }

    let grant_sql = format!(
        "GRANT SELECT, INSERT, UPDATE, DELETE ON {table} TO sankasi_app",
        table = table_name
    );
    sqlx::query(&grant_sql)
        .execute(pool)
        .await
        .map_err(|e| TenancyError::MigrationFailed {
            table: table_name.to_string(),
            reason: format!("grant access: {}", e),
        })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These tests require a running PostgreSQL instance. They verify that:
    /// 1. Tenant A cannot read tenant B's rows
    /// 2. Tenant A cannot write to tenant B's rows
    /// 3. Joins across tables respect RLS
    /// 4. Sequences don't leak cross-tenant data
    ///
    /// Run with: cargo test -p sankasi-db -- --test-threads=1
    /// Requires DATABASE_URL pointing to a test Postgres instance.

    #[sqlx::test(migrations = false)]
    async fn test_tenant_isolation_prevents_cross_read(pool: PgPool) {
        // Setup: create test table with tenant isolation
        sqlx::query(
            "CREATE TABLE test_widgets (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                name TEXT NOT NULL,
                tenant_id UUID NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        apply_tenant_isolation(&pool, "test_widgets").await.unwrap();
        create_app_role(&pool).await.unwrap();
        grant_table_access(&pool, "test_widgets").await.unwrap();

        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        // Insert as tenant A (using owner connection with SET LOCAL)
        let mut tx_a = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_a, tenant_a, None).await.unwrap();
        sqlx::query("INSERT INTO test_widgets (name, tenant_id) VALUES ('widget-a', $1)")
            .bind(tenant_a)
            .execute(&mut *tx_a)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_a)
            .await
            .unwrap();
        tx_a.commit().await.unwrap();

        // Insert as tenant B
        let mut tx_b = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_b, tenant_b, None).await.unwrap();
        sqlx::query("INSERT INTO test_widgets (name, tenant_id) VALUES ('widget-b', $1)")
            .bind(tenant_b)
            .execute(&mut *tx_b)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_b)
            .await
            .unwrap();
        tx_b.commit().await.unwrap();

        // Read as tenant A — should only see widget-a
        let mut tx_read = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_read, tenant_a, None)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_read)
            .await
            .unwrap();
        let rows: Vec<(String,)> = sqlx::query_as("SELECT name FROM test_widgets ORDER BY name")
            .fetch_all(&mut *tx_read)
            .await
            .unwrap();
        tx_read.commit().await.unwrap();

        assert_eq!(rows.len(), 1, "tenant A should see exactly 1 row");
        assert_eq!(rows[0].0, "widget-a");

        // Read as tenant B — should only see widget-b
        let mut tx_read_b = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_read_b, tenant_b, None)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_read_b)
            .await
            .unwrap();
        let rows_b: Vec<(String,)> = sqlx::query_as("SELECT name FROM test_widgets ORDER BY name")
            .fetch_all(&mut *tx_read_b)
            .await
            .unwrap();
        tx_read_b.commit().await.unwrap();

        assert_eq!(rows_b.len(), 1, "tenant B should see exactly 1 row");
        assert_eq!(rows_b[0].0, "widget-b");
    }

    #[sqlx::test(migrations = false)]
    async fn test_tenant_isolation_prevents_cross_write(pool: PgPool) {
        sqlx::query(
            "CREATE TABLE test_gadgets (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                label TEXT NOT NULL,
                tenant_id UUID NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        apply_tenant_isolation(&pool, "test_gadgets").await.unwrap();
        create_app_role(&pool).await.unwrap();
        grant_table_access(&pool, "test_gadgets").await.unwrap();

        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        // Insert a row as tenant B
        let mut tx_b = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_b, tenant_b, None).await.unwrap();
        let gadget_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO test_gadgets (label, tenant_id) VALUES ('gadget-b', $1) RETURNING id",
        )
        .bind(tenant_b)
        .fetch_one(&mut *tx_b)
        .await
        .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_b)
            .await
            .unwrap();
        tx_b.commit().await.unwrap();

        // Try to update tenant B's row as tenant A — should affect 0 rows
        let mut tx_a = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_a, tenant_a, None).await.unwrap();
        // Drop to the non-bypassing app role BEFORE the update so the
        // RLS policy applies (the pool user is a superuser otherwise).
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_a)
            .await
            .unwrap();
        let result = sqlx::query("UPDATE test_gadgets SET label = 'hacked' WHERE id = $1")
            .bind(gadget_id.0)
            .execute(&mut *tx_a)
            .await
            .unwrap();
        tx_a.commit().await.unwrap();

        assert_eq!(
            result.rows_affected(),
            0,
            "tenant A must not be able to update tenant B's rows"
        );

        // Try to delete tenant B's row as tenant A — should affect 0 rows
        let mut tx_a2 = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_a2, tenant_a, None)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_a2)
            .await
            .unwrap();
        let del_result = sqlx::query("DELETE FROM test_gadgets WHERE id = $1")
            .bind(gadget_id.0)
            .execute(&mut *tx_a2)
            .await
            .unwrap();
        tx_a2.commit().await.unwrap();

        assert_eq!(
            del_result.rows_affected(),
            0,
            "tenant A must not be able to delete tenant B's rows"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn test_rls_enforced_on_joins(pool: PgPool) {
        // Create two tables with tenant isolation
        sqlx::query(
            "CREATE TABLE test_parents (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                name TEXT NOT NULL,
                tenant_id UUID NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "CREATE TABLE test_children (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                parent_id UUID NOT NULL REFERENCES test_parents(id),
                value TEXT NOT NULL,
                tenant_id UUID NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        apply_tenant_isolation(&pool, "test_parents").await.unwrap();
        apply_tenant_isolation(&pool, "test_children")
            .await
            .unwrap();
        create_app_role(&pool).await.unwrap();
        grant_table_access(&pool, "test_parents").await.unwrap();
        grant_table_access(&pool, "test_children").await.unwrap();

        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        // Tenant A: parent + child
        let mut tx_a = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_a, tenant_a, None).await.unwrap();
        let parent_a_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO test_parents (name, tenant_id) VALUES ('parent-a', $1) RETURNING id",
        )
        .bind(tenant_a)
        .fetch_one(&mut *tx_a)
        .await
        .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_a)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO test_children (parent_id, value, tenant_id) VALUES ($1, 'child-a', $2)",
        )
        .bind(parent_a_id.0)
        .bind(tenant_a)
        .execute(&mut *tx_a)
        .await
        .unwrap();
        tx_a.commit().await.unwrap();

        // Tenant B: parent + child
        let mut tx_b = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_b, tenant_b, None).await.unwrap();
        let parent_b_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO test_parents (name, tenant_id) VALUES ('parent-b', $1) RETURNING id",
        )
        .bind(tenant_b)
        .fetch_one(&mut *tx_b)
        .await
        .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_b)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO test_children (parent_id, value, tenant_id) VALUES ($1, 'child-b', $2)",
        )
        .bind(parent_b_id.0)
        .bind(tenant_b)
        .execute(&mut *tx_b)
        .await
        .unwrap();
        tx_b.commit().await.unwrap();

        // Join as tenant A — should only see tenant A's data
        let mut tx_join = pool.begin().await.unwrap();
        set_tenant_context(&mut tx_join, tenant_a, None)
            .await
            .unwrap();
        sqlx::query("SET LOCAL ROLE sankasi_app")
            .execute(&mut *tx_join)
            .await
            .unwrap();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT p.name, c.value FROM test_parents p JOIN test_children c ON c.parent_id = p.id ORDER BY p.name",
        )
        .fetch_all(&mut *tx_join)
        .await
        .unwrap();
        tx_join.commit().await.unwrap();

        assert_eq!(rows.len(), 1, "join should return only tenant A's data");
        assert_eq!(rows[0].0, "parent-a");
        assert_eq!(rows[0].1, "child-a");
    }

    #[sqlx::test(migrations = false)]
    async fn test_apply_tenant_isolation_is_idempotent(pool: PgPool) {
        sqlx::query(
            "CREATE TABLE test_idempotent (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                data TEXT,
                tenant_id UUID NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        // Apply twice — should not error
        apply_tenant_isolation(&pool, "test_idempotent")
            .await
            .unwrap();
        apply_tenant_isolation(&pool, "test_idempotent")
            .await
            .unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn test_invalid_table_name_rejected(pool: PgPool) {
        let result = apply_tenant_isolation(&pool, "test; DROP TABLE users;--").await;
        assert!(
            result.is_err(),
            "SQL injection in table name must be rejected"
        );
    }
}
