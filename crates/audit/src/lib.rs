//! # sankasi-audit
//!
//! Append-only, hash-chained audit log for the Sankasi Platform (BL4532).
//!
//! Every write to tenant-scoped data must record an `audit_event` row **in the same
//! transaction** as the change itself. Each event carries:
//! - `tenant_id`, `actor_id` (user), `action` (e.g. "create", "update", "delete"),
//!   `entity` (table or domain name), `entity_id` (row PK),
//! - `before_json` / `after_json` snapshots of the affected row,
//! - `prev_hash` — the SHA-256 hex digest of the previous event in this tenant's chain
//!   (all zeros for the first event),
//! - `hash` — SHA-256 hex digest over `(tenant_id, actor_id, action, entity, entity_id,
//!   before_json, after_json, prev_hash, created_at)`.
//!
//! The chain is verified by recomputing each row's hash from its stored fields and
//! checking that it matches the next row's `prev_hash`. A mismatch or missing link
//! means the log has been tampered with.
//!
//! ## Usage
//! ```ignore
//! let mut tx = pool.begin().await?;
//! // ... perform the business write inside `tx` ...
//! sankasi_audit::append(&mut tx, &event).await?;
//! tx.commit().await?;
//! ```

pub mod bl4774;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Errors returned by the audit subsystem.
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("chain broken at seq {seq}: expected prev_hash {expected}, got {actual}")]
    ChainBroken {
        seq: i64,
        expected: String,
        actual: String,
    },
    #[error("hash mismatch at seq {seq}: stored {stored}, computed {computed}")]
    HashMismatch {
        seq: i64,
        stored: String,
        computed: String,
    },
}

pub type Result<T> = std::result::Result<T, AuditError>;

/// The zero hash used as `prev_hash` for the first event in a tenant's chain.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// SQL to create the `audit_event` table. Idempotent (IF NOT EXISTS).
/// Must be executed by a superuser or table owner before any audit writes.
pub const CREATE_AUDIT_TABLE_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS audit_event (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID        NOT NULL,
    seq         BIGSERIAL   NOT NULL,
    actor_id    UUID        NOT NULL,
    action      TEXT        NOT NULL,
    entity      TEXT        NOT NULL,
    entity_id   TEXT,
    before_json JSONB,
    after_json  JSONB,
    prev_hash   TEXT        NOT NULL,
    hash        TEXT        NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_audit_event_tenant_seq
    ON audit_event (tenant_id, seq);
"#;

/// Grant the `sankasi_app` role INSERT + SELECT on `audit_event`.
/// Call once during setup after creating the table.
pub const GRANT_AUDIT_ACCESS_SQL: &str = "GRANT SELECT, INSERT ON audit_event TO sankasi_app";

/// A single audit event ready to be appended.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEventInput {
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub action: String,
    pub entity: String,
    pub entity_id: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
}

/// A persisted audit event read back from the database.
#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub seq: i64,
    pub actor_id: Uuid,
    pub action: String,
    pub entity: String,
    pub entity_id: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
    pub prev_hash: String,
    pub hash: String,
    pub created_at: DateTime<Utc>,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for AuditEvent {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let before: Option<sqlx::types::Json<serde_json::Value>> = row.try_get("before_json")?;
        let after: Option<sqlx::types::Json<serde_json::Value>> = row.try_get("after_json")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            seq: row.try_get("seq")?,
            actor_id: row.try_get("actor_id")?,
            action: row.try_get("action")?,
            entity: row.try_get("entity")?,
            entity_id: row.try_get("entity_id")?,
            before_json: before.map(|j| j.0),
            after_json: after.map(|j| j.0),
            prev_hash: row.try_get("prev_hash")?,
            hash: row.try_get("hash")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

/// Compute the SHA-256 hash for an audit event row.
///
/// The hash covers every field that constitutes the event's identity so that
/// any post-hoc edit to actor, action, payload, timestamp or linkage is detected.
#[allow(clippy::too_many_arguments)]
fn compute_hash(
    tenant_id: Uuid,
    actor_id: Uuid,
    action: &str,
    entity: &str,
    entity_id: Option<&str>,
    before_json: Option<&serde_json::Value>,
    after_json: Option<&serde_json::Value>,
    prev_hash: &str,
    created_at: DateTime<Utc>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(tenant_id.as_bytes());
    hasher.update(actor_id.as_bytes());
    hasher.update(action.as_bytes());
    hasher.update(entity.as_bytes());
    hasher.update(entity_id.unwrap_or("").as_bytes());
    hasher.update(
        before_json
            .map(|v| v.to_string())
            .unwrap_or_default()
            .as_bytes(),
    );
    hasher.update(
        after_json
            .map(|v| v.to_string())
            .unwrap_or_default()
            .as_bytes(),
    );
    hasher.update(prev_hash.as_bytes());
    hasher.update(created_at.to_rfc3339().as_bytes());
    hex::encode(hasher.finalize())
}

/// Append an audit event inside an existing transaction.
///
/// This **must** be called within the same transaction as the business write
/// it records, so the audit row and the data change commit or roll back together.
/// The function:
/// 1. Looks up the latest `hash` for this tenant (or uses `GENESIS_HASH`).
/// 2. Captures `now()` as `created_at`.
/// 3. Computes the event's `hash`.
/// 4. Inserts the row and returns the generated `id` and `seq`.
pub async fn append(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &AuditEventInput,
) -> Result<(Uuid, i64)> {
    // Fetch the latest hash for this tenant within the same transaction.
    let prev_hash: Option<(String,)> = sqlx::query_as(
        "SELECT hash FROM audit_event WHERE tenant_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(input.tenant_id)
    .fetch_optional(&mut **tx)
    .await?;

    let prev_hash = prev_hash
        .map(|r| r.0)
        .unwrap_or_else(|| GENESIS_HASH.to_string());

    // BL4532 fix: truncate to microseconds so the hash computed here matches
    // what verify() recomputes after Postgres round-trips the TIMESTAMPTZ column
    // (Postgres stores microsecond precision; Rust DateTime has nanoseconds).
    let now = Utc::now();
    let created_at = chrono::DateTime::from_timestamp_micros(now.timestamp_micros()).unwrap_or(now);

    let hash = compute_hash(
        input.tenant_id,
        input.actor_id,
        &input.action,
        &input.entity,
        input.entity_id.as_deref(),
        input.before_json.as_ref(),
        input.after_json.as_ref(),
        &prev_hash,
        created_at,
    );

    let row: (Uuid, i64) = sqlx::query_as(
        "INSERT INTO audit_event
             (tenant_id, actor_id, action, entity, entity_id,
              before_json, after_json, prev_hash, hash, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         RETURNING id, seq",
    )
    .bind(input.tenant_id)
    .bind(input.actor_id)
    .bind(&input.action)
    .bind(&input.entity)
    .bind(&input.entity_id)
    .bind(&input.before_json)
    .bind(&input.after_json)
    .bind(&prev_hash)
    .bind(&hash)
    .bind(created_at)
    .fetch_one(&mut **tx)
    .await?;

    tracing::debug!(
        tenant = %input.tenant_id,
        seq = row.1,
        action = %input.action,
        entity = %input.entity,
        "audit event appended"
    );

    Ok(row)
}

/// Verify the integrity of a tenant's audit chain.
///
/// Reads every event for the given tenant ordered by `seq` and checks:
/// 1. Each row's stored `hash` matches the recomputed hash from its fields.
/// 2. Each row's `prev_hash` equals the previous row's `hash` (or `GENESIS_HASH`
///    for the first row).
///
/// Returns `Ok(event_count)` on success, or the first `AuditError` found.
pub async fn verify(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<u64> {
    let rows: Vec<AuditEvent> = sqlx::query_as(
        "SELECT id, tenant_id, seq, actor_id, action, entity, entity_id,
                before_json, after_json, prev_hash, hash, created_at
         FROM audit_event
         WHERE tenant_id = $1
         ORDER BY seq ASC",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    let mut expected_prev = GENESIS_HASH.to_string();
    let mut count = 0u64;

    for ev in &rows {
        // Check linkage.
        if ev.prev_hash != expected_prev {
            return Err(AuditError::ChainBroken {
                seq: ev.seq,
                expected: expected_prev,
                actual: ev.prev_hash.clone(),
            });
        }

        // Recompute and check the row's own hash.
        let computed = compute_hash(
            ev.tenant_id,
            ev.actor_id,
            &ev.action,
            &ev.entity,
            ev.entity_id.as_deref(),
            ev.before_json.as_ref(),
            ev.after_json.as_ref(),
            &ev.prev_hash,
            ev.created_at,
        );

        if computed != ev.hash {
            return Err(AuditError::HashMismatch {
                seq: ev.seq,
                stored: ev.hash.clone(),
                computed,
            });
        }

        expected_prev = ev.hash.clone();
        count += 1;
    }

    tracing::info!(tenant = %tenant_id, events = count, "audit chain verified");
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BL4532 fix: split multi-statement SQL and execute each statement separately
    /// to avoid sqlx "cannot insert multiple commands into a prepared statement".
    async fn setup_audit_table(pool: &sqlx::PgPool) {
        for stmt in CREATE_AUDIT_TABLE_SQL.split(';') {
            let trimmed = stmt.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed).execute(pool).await.unwrap();
            }
        }
    }

    /// Helper: build a minimal AuditEventInput for testing.
    fn test_input(tenant: Uuid, actor: Uuid, action: &str, entity: &str) -> AuditEventInput {
        AuditEventInput {
            tenant_id: tenant,
            actor_id: actor,
            action: action.to_string(),
            entity: entity.to_string(),
            entity_id: Some("row-1".to_string()),
            before_json: None,
            after_json: Some(serde_json::json!({"name": "test"})),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4532_append_creates_genesis_then_chains(pool: sqlx::PgPool) {
        // Create the audit table.
        setup_audit_table(&pool).await;

        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();

        // First event: prev_hash must be GENESIS_HASH.
        let mut tx = pool.begin().await.unwrap();
        let input1 = test_input(tenant, actor, "create", "widget");
        let (_id1, seq1) = append(&mut tx, &input1).await.unwrap();
        tx.commit().await.unwrap();

        assert_eq!(seq1, 1, "first event must have seq 1");

        // Read back and verify prev_hash is genesis.
        let ev1: AuditEvent = sqlx::query_as(
            "SELECT id, tenant_id, seq, actor_id, action, entity, entity_id,
                    before_json, after_json, prev_hash, hash, created_at
             FROM audit_event WHERE tenant_id = $1 AND seq = 1",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(ev1.prev_hash, GENESIS_HASH);
        assert_eq!(ev1.action, "create");

        // Second event: prev_hash must equal first event's hash.
        let mut tx2 = pool.begin().await.unwrap();
        let input2 = test_input(tenant, actor, "update", "widget");
        let (_id2, seq2) = append(&mut tx2, &input2).await.unwrap();
        tx2.commit().await.unwrap();

        assert_eq!(seq2, 2);

        let ev2: AuditEvent = sqlx::query_as(
            "SELECT id, tenant_id, seq, actor_id, action, entity, entity_id,
                    before_json, after_json, prev_hash, hash, created_at
             FROM audit_event WHERE tenant_id = $1 AND seq = 2",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(ev2.prev_hash, ev1.hash, "second event must chain to first");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4532_verify_passes_on_intact_chain(pool: sqlx::PgPool) {
        setup_audit_table(&pool).await;

        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();

        // Append three events.
        for action in ["create", "update", "delete"] {
            let mut tx = pool.begin().await.unwrap();
            let input = test_input(tenant, actor, action, "order");
            append(&mut tx, &input).await.unwrap();
            tx.commit().await.unwrap();
        }

        // Verify must succeed and report 3 events.
        let count = verify(&pool, tenant).await.unwrap();
        assert_eq!(count, 3);
    }

    #[sqlx::test(migrations = false)]
    async fn bl4532_verify_detects_tampered_hash(pool: sqlx::PgPool) {
        setup_audit_table(&pool).await;

        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();

        let mut tx = pool.begin().await.unwrap();
        let input = test_input(tenant, actor, "create", "invoice");
        append(&mut tx, &input).await.unwrap();
        tx.commit().await.unwrap();

        // Tamper: overwrite the stored hash with garbage.
        sqlx::query("UPDATE audit_event SET hash = 'deadbeef' WHERE tenant_id = $1")
            .bind(tenant)
            .execute(&pool)
            .await
            .unwrap();

        let err = verify(&pool, tenant).await.unwrap_err();
        match err {
            AuditError::HashMismatch { seq, .. } => assert_eq!(seq, 1),
            other => panic!("expected HashMismatch, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4532_verify_detects_broken_chain_linkage(pool: sqlx::PgPool) {
        setup_audit_table(&pool).await;

        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();

        // Two events forming a valid chain.
        for action in ["create", "update"] {
            let mut tx = pool.begin().await.unwrap();
            let input = test_input(tenant, actor, action, "customer");
            append(&mut tx, &input).await.unwrap();
            tx.commit().await.unwrap();
        }

        // Tamper: break the second event's prev_hash so it no longer points to the first.
        sqlx::query("UPDATE audit_event SET prev_hash = 'aaaa' WHERE tenant_id = $1 AND seq = 2")
            .bind(tenant)
            .execute(&pool)
            .await
            .unwrap();

        let err = verify(&pool, tenant).await.unwrap_err();
        match err {
            AuditError::ChainBroken { seq, .. } => assert_eq!(seq, 2),
            other => panic!("expected ChainBroken, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4532_tenants_have_independent_chains(pool: sqlx::PgPool) {
        setup_audit_table(&pool).await;

        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let actor = Uuid::new_v4();

        // One event per tenant.
        for tid in [tenant_a, tenant_b] {
            let mut tx = pool.begin().await.unwrap();
            let input = test_input(tid, actor, "create", "product");
            append(&mut tx, &input).await.unwrap();
            tx.commit().await.unwrap();
        }

        // Both chains must independently start at genesis.
        let ev_a: AuditEvent = sqlx::query_as(
            "SELECT id, tenant_id, seq, actor_id, action, entity, entity_id,
                    before_json, after_json, prev_hash, hash, created_at
             FROM audit_event WHERE tenant_id = $1 ORDER BY seq LIMIT 1",
        )
        .bind(tenant_a)
        .fetch_one(&pool)
        .await
        .unwrap();

        let ev_b: AuditEvent = sqlx::query_as(
            "SELECT id, tenant_id, seq, actor_id, action, entity, entity_id,
                    before_json, after_json, prev_hash, hash, created_at
             FROM audit_event WHERE tenant_id = $1 ORDER BY seq LIMIT 1",
        )
        .bind(tenant_b)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(ev_a.prev_hash, GENESIS_HASH);
        assert_eq!(ev_b.prev_hash, GENESIS_HASH);
        assert_ne!(
            ev_a.hash, ev_b.hash,
            "different tenants produce different hashes"
        );

        // Verify both independently.
        assert_eq!(verify(&pool, tenant_a).await.unwrap(), 1);
        assert_eq!(verify(&pool, tenant_b).await.unwrap(), 1);
    }

    #[test]
    fn bl4532_compute_hash_is_deterministic() {
        let tenant = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
        let actor = Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap();
        let ts = DateTime::parse_from_rfc3339("2026-12-06T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let after = serde_json::json!({"x": 1});

        let h1 = compute_hash(
            tenant,
            actor,
            "create",
            "item",
            Some("r1"),
            None,
            Some(&after),
            GENESIS_HASH,
            ts,
        );
        let h2 = compute_hash(
            tenant,
            actor,
            "create",
            "item",
            Some("r1"),
            None,
            Some(&after),
            GENESIS_HASH,
            ts,
        );
        assert_eq!(h1, h2, "same inputs must produce the same hash");
        assert_eq!(h1.len(), 64, "SHA-256 hex digest must be 64 chars");
    }
}

// ---------------------------------------------------------------------------
// BL4624: Multiline log row expansion
// ---------------------------------------------------------------------------

/// A single line extracted from a multiline audit event payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    /// Zero-based line index within the source field.
    pub index: usize,
    /// The line content (trimmed of leading/trailing whitespace).
    pub content: String,
    /// Whether this line was truncated due to max_line_length.
    pub truncated: bool,
}

/// Options controlling how multiline log content is expanded.
#[derive(Debug, Clone)]
pub struct ExpandOptions {
    /// Maximum number of lines to return. 0 means unlimited.
    pub max_lines: usize,
    /// Maximum character length per line. Lines exceeding this are truncated.
    /// 0 means unlimited.
    pub max_line_length: usize,
    /// Which JSON field to extract lines from: "before_json" or "after_json".
    pub source_field: ExpandSource,
}

impl Default for ExpandOptions {
    fn default() -> Self {
        Self {
            max_lines: 100,
            max_line_length: 1000,
            source_field: ExpandSource::AfterJson,
        }
    }
}

/// Which snapshot field to expand into lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandSource {
    BeforeJson,
    AfterJson,
}

/// Extract lines from a multiline string value inside an audit event's JSON payload.
///
/// This is a pure function — no database access required. It enables the UI to
/// display expanding log rows where each line of a stack trace, error message,
/// or multi-line description is rendered as a separate clickable row.
///
/// # Arguments
/// * `event` - The audit event whose JSON payload contains multiline content.
/// * `json_path` - Dot-separated path into the JSON to find the multiline string
///   (e.g. `"error.stack_trace"` or `"description"`).
/// * `opts` - Expansion options controlling line count and length limits.
///
/// # Returns
/// A vector of `LogLine` structs, or an empty vec if the path doesn't resolve
/// to a string value.
pub fn expand_log_lines(event: &AuditEvent, json_path: &str, opts: &ExpandOptions) -> Vec<LogLine> {
    let json = match opts.source_field {
        ExpandSource::BeforeJson => event.before_json.as_ref(),
        ExpandSource::AfterJson => event.after_json.as_ref(),
    };

    let json = match json {
        Some(j) => j,
        None => return Vec::new(),
    };

    // Navigate the dot-separated path.
    let mut current = json;
    for segment in json_path.split('.') {
        current = match current.get(segment) {
            Some(v) => v,
            None => return Vec::new(),
        };
    }

    let text = match current.as_str() {
        Some(s) => s,
        None => return Vec::new(),
    };

    let mut lines = Vec::new();
    for (index, raw_line) in text.lines().enumerate() {
        if opts.max_lines > 0 && lines.len() >= opts.max_lines {
            break;
        }

        let trimmed = raw_line.trim();
        let (content, truncated) =
            if opts.max_line_length > 0 && trimmed.len() > opts.max_line_length {
                (trimmed[..opts.max_line_length].to_string(), true)
            } else {
                (trimmed.to_string(), false)
            };

        lines.push(LogLine {
            index,
            content,
            truncated,
        });
    }

    lines
}

/// Check whether an audit event contains multiline content at the given path.
///
/// Used by the UI to decide whether to show the expand affordance on a log row.
pub fn has_multiline_content(event: &AuditEvent, json_path: &str, source: ExpandSource) -> bool {
    let json = match source {
        ExpandSource::BeforeJson => event.before_json.as_ref(),
        ExpandSource::AfterJson => event.after_json.as_ref(),
    };

    let json = match json {
        Some(j) => j,
        None => return false,
    };

    let mut current = json;
    for segment in json_path.split('.') {
        current = match current.get(segment) {
            Some(v) => v,
            None => return false,
        };
    }

    match current.as_str() {
        Some(s) => s.contains('\n'),
        None => false,
    }
}

#[cfg(test)]
mod bl4624_tests {
    use super::*;

    /// Helper: build an AuditEvent with after_json containing a multiline field.
    fn event_with_multiline(path_key: &str, value: &str) -> AuditEvent {
        let json = serde_json::json!({ path_key: value });
        AuditEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            seq: 1,
            actor_id: Uuid::new_v4(),
            action: "create".to_string(),
            entity: "test".to_string(),
            entity_id: Some("row-1".to_string()),
            before_json: None,
            after_json: Some(json),
            prev_hash: GENESIS_HASH.to_string(),
            hash: "abc".to_string(),
            created_at: Utc::now(),
        }
    }

    /// Helper: build an AuditEvent with nested multiline content.
    fn event_with_nested_multiline() -> AuditEvent {
        let json = serde_json::json!({
            "error": {
                "stack_trace": "line1\nline2\nline3\nline4\nline5"
            }
        });
        AuditEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            seq: 1,
            actor_id: Uuid::new_v4(),
            action: "update".to_string(),
            entity: "order".to_string(),
            entity_id: Some("o-1".to_string()),
            before_json: None,
            after_json: Some(json),
            prev_hash: GENESIS_HASH.to_string(),
            hash: "def".to_string(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4624_expand_basic_multiline() {
        let ev = event_with_multiline("description", "first line\nsecond line\nthird line");
        let opts = ExpandOptions::default();
        let lines = expand_log_lines(&ev, "description", &opts);

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].content, "first line");
        assert_eq!(lines[0].index, 0);
        assert!(!lines[0].truncated);
        assert_eq!(lines[1].content, "second line");
        assert_eq!(lines[2].content, "third line");
    }

    #[test]
    fn bl4624_expand_nested_path() {
        let ev = event_with_nested_multiline();
        let opts = ExpandOptions::default();
        let lines = expand_log_lines(&ev, "error.stack_trace", &opts);

        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].content, "line1");
        assert_eq!(lines[4].content, "line5");
    }

    #[test]
    fn bl4624_expand_max_lines_limit() {
        let ev = event_with_nested_multiline();
        let opts = ExpandOptions {
            max_lines: 2,
            ..ExpandOptions::default()
        };
        let lines = expand_log_lines(&ev, "error.stack_trace", &opts);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].content, "line1");
        assert_eq!(lines[1].content, "line2");
    }

    #[test]
    fn bl4624_expand_max_line_length_truncation() {
        let long_line = "a".repeat(2000);
        let ev = event_with_multiline("msg", &long_line);
        let opts = ExpandOptions {
            max_line_length: 100,
            ..ExpandOptions::default()
        };
        let lines = expand_log_lines(&ev, "msg", &opts);

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].content.len(), 100);
        assert!(lines[0].truncated);
    }

    #[test]
    fn bl4624_expand_missing_path_returns_empty() {
        let ev = event_with_multiline("description", "hello");
        let opts = ExpandOptions::default();
        let lines = expand_log_lines(&ev, "nonexistent.path", &opts);

        assert!(lines.is_empty());
    }

    #[test]
    fn bl4624_expand_non_string_value_returns_empty() {
        let json = serde_json::json!({"count": 42});
        let ev = AuditEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            seq: 1,
            actor_id: Uuid::new_v4(),
            action: "update".to_string(),
            entity: "test".to_string(),
            entity_id: None,
            before_json: None,
            after_json: Some(json),
            prev_hash: GENESIS_HASH.to_string(),
            hash: "x".to_string(),
            created_at: Utc::now(),
        };
        let opts = ExpandOptions::default();
        let lines = expand_log_lines(&ev, "count", &opts);

        assert!(lines.is_empty());
    }

    #[test]
    fn bl4624_expand_before_json_source() {
        let json = serde_json::json!({"notes": "old line1\nold line2"});
        let ev = AuditEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            seq: 1,
            actor_id: Uuid::new_v4(),
            action: "update".to_string(),
            entity: "test".to_string(),
            entity_id: None,
            before_json: Some(json),
            after_json: None,
            prev_hash: GENESIS_HASH.to_string(),
            hash: "y".to_string(),
            created_at: Utc::now(),
        };
        let opts = ExpandOptions {
            source_field: ExpandSource::BeforeJson,
            ..ExpandOptions::default()
        };
        let lines = expand_log_lines(&ev, "notes", &opts);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].content, "old line1");
    }

    #[test]
    fn bl4624_has_multiline_content_true() {
        let ev = event_with_multiline("desc", "line1\nline2");
        assert!(has_multiline_content(&ev, "desc", ExpandSource::AfterJson));
    }

    #[test]
    fn bl4624_has_multiline_content_false_single_line() {
        let ev = event_with_multiline("desc", "single line only");
        assert!(!has_multiline_content(&ev, "desc", ExpandSource::AfterJson));
    }

    #[test]
    fn bl4624_has_multiline_content_false_missing_path() {
        let ev = event_with_multiline("desc", "line1\nline2");
        assert!(!has_multiline_content(
            &ev,
            "missing",
            ExpandSource::AfterJson
        ));
    }

    #[test]
    fn bl4624_expand_unlimited_lines_and_length() {
        let many_lines: Vec<&str> = (0..200).map(|_| "x").collect();
        let text = many_lines.join("\n");
        let ev = event_with_multiline("data", &text);
        let opts = ExpandOptions {
            max_lines: 0,
            max_line_length: 0,
            ..ExpandOptions::default()
        };
        let lines = expand_log_lines(&ev, "data", &opts);

        assert_eq!(lines.len(), 200);
        assert!(!lines.iter().any(|l| l.truncated));
    }

    #[test]
    fn bl4624_expand_whitespace_trimmed() {
        let ev = event_with_multiline("msg", "  indented line  \n\ttabbed\t");
        let opts = ExpandOptions::default();
        let lines = expand_log_lines(&ev, "msg", &opts);

        assert_eq!(lines[0].content, "indented line");
        assert_eq!(lines[1].content, "tabbed");
    }
}
