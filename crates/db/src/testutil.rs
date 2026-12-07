//! Per-test-process database isolation (BL4841).
//!
//! nextest runs every test in its own process, in parallel, against one shared
//! Postgres database. Tests that only used `CREATE TABLE IF NOT EXISTS` plus
//! advisory-locked DDL still interfered with each other through shared table
//! state (rows left behind by earlier tests, concurrent TRUNCATE/DELETEs,
//! unique-index collisions across crates using the same table names).
//!
//! `test_pool()` gives every test process its own schema: a fresh
//! `test_<uuid>` schema, created and registered under an advisory lock, with
//! the pool's `search_path` pointed at it via `after_connect` so every
//! unqualified `CREATE TABLE` / `INSERT` / `SELECT` lands inside the schema.
//! Each test also already draws fresh tenant UUIDs, so cross-tenant state
//! cannot collide either.
//!
//! Stale schemas are reclaimed by any later test run: schemas registered
//! more than two hours ago are dropped under the same advisory lock.

use sqlx::postgres::PgPool;
use uuid::Uuid;

/// Advisory lock serialising schema registration and stale-schema cleanup
/// across all nextest test processes.
const REGISTRY_LOCK_KEY: i64 = 84520441;

/// Schemas older than this are dropped by the next test that calls
/// [`test_pool`]. Two hours comfortably exceeds the CI test job budget.
const SCHEMA_TTL_HOURS: i64 = 2;

fn test_database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://sankasi:sankasi@localhost:5432/sankasi_test".into())
}

/// A connection pool scoped to a private, per-process Postgres schema.
///
/// Every DB test should build its pool through this function instead of
/// connecting to the shared database directly.
pub async fn test_pool() -> PgPool {
    let schema = format!("test_{}", Uuid::new_v4().simple());
    let url = test_database_url();

    let admin = PgPool::connect(&url)
        .await
        .expect("connect to test database (admin)");

    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(REGISTRY_LOCK_KEY)
        .execute(&admin)
        .await
        .expect("advisory lock");
    let registered = register_and_cleanup(&admin, &schema).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(REGISTRY_LOCK_KEY)
        .execute(&admin)
        .await
        .expect("advisory unlock");
    registered.expect("register test schema");

    // The admin pool is no longer needed; close it so tests do not hold
    // two pools' worth of connections each.
    admin.close().await;

    // Point the pool's connections at the private schema through the
    // connection-string `options` parameter instead of an `after_connect`
    // hook: the hook's async closure hits sqlx's higher-ranked `Executor`
    // lifetime error, while the server-side option applies to every
    // connection in the pool with no per-connection code at all.
    let scoped_url = if url.contains('?') {
        format!("{url}&options=-csearch_path%3D{schema}%2Cpublic")
    } else {
        format!("{url}?options=-csearch_path%3D{schema}%2Cpublic")
    };
    PgPool::connect(&scoped_url)
        .await
        .expect("connect to isolated test schema pool")
}

async fn register_and_cleanup(admin: &PgPool, schema: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS public.test_schema_registry (
             schema_name TEXT PRIMARY KEY,
             created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
         )",
    )
    .execute(admin)
    .await?;

    // Drop schemas whose owning test finished long ago (or whose run was
    // killed before it could clean up).
    let stale: Vec<(String,)> = sqlx::query_as(
        "SELECT schema_name FROM public.test_schema_registry
          WHERE created_at < now() - make_interval(hours => $1::int)",
    )
    .bind(SCHEMA_TTL_HOURS)
    .fetch_all(admin)
    .await?;
    for (name,) in stale {
        // Registry rows are written only by this module; the name is always
        // `test_<uuid-simple>` (36 hex chars, no punctuation), so it is safe
        // to interpolate. Re-check the shape anyway.
        if name.starts_with("test_") && name[5..].bytes().all(|b| b.is_ascii_hexdigit()) {
            sqlx::raw_sql(&format!("DROP SCHEMA IF EXISTS {} CASCADE", name))
                .execute(admin)
                .await?;
        }
        sqlx::query("DELETE FROM public.test_schema_registry WHERE schema_name = $1")
            .bind(&name)
            .execute(admin)
            .await?;
    }

    sqlx::raw_sql(&format!("CREATE SCHEMA {}", schema))
        .execute(admin)
        .await?;
    sqlx::query("INSERT INTO public.test_schema_registry (schema_name) VALUES ($1)")
        .bind(schema)
        .execute(admin)
        .await?;
    Ok(())
}
