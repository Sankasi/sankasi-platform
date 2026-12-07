//! # sankasi-db
//!
//! Database layer for the Sankasi Platform. Provides:
//! - **Tenancy / RLS framework** (`tenancy` module): migration helper that adds `tenant_id`,
//!   an index and a row-level-security policy to any tenant-scoped table; a request-scoped
//!   context setter that issues `SET LOCAL app.tenant_id` inside a transaction so RLS
//!   policies filter automatically.
//! - Future: connection pool factory, migration runner, health checks.

pub mod tenancy;
pub mod testutil;
