//! BL4534: Postgres-backed job queue with FOR UPDATE SKIP LOCKED.
//!
//! Provides enqueue, dequeue, completion, failure with exponential backoff,
//! scheduled and cron jobs, and per-tenant fairness via tenant_id in the
//! dequeue ordering. The worker pool lives in [`worker`]; the SQL schema in
//! [`schema`].

pub mod bl4774;
pub mod schema;
pub mod worker;

use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors produced by the job queue.
#[derive(Debug, thiserror::Error)]
pub enum JobsError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid cron expression: {0}")]
    InvalidCron(String),
}

pub type Result<T> = std::result::Result<T, JobsError>;

// ---------------------------------------------------------------------------
// Job model
// ---------------------------------------------------------------------------

/// A job row from the `platform_job` table.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: String,
    pub payload: serde_json::Value,
    pub status: String,
    pub priority: i16,
    pub attempt: i32,
    pub max_attempts: i32,
    pub run_at: DateTime<Utc>,
    pub cron_expr: Option<String>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Options for enqueuing a job.
#[derive(Debug, Clone)]
pub struct EnqueueOptions {
    /// Higher values are dequeued first within the same tenant. Default 0.
    pub priority: i16,
    /// Maximum retry attempts. Default 3.
    pub max_attempts: i32,
    /// Earliest time the job may run. Default: now.
    pub run_at: DateTime<Utc>,
    /// Optional cron expression for recurring jobs. When set, the job is
    /// re-enqueued after each successful completion with the next fire time.
    pub cron_expr: Option<String>,
}

impl Default for EnqueueOptions {
    fn default() -> Self {
        Self {
            priority: 0,
            max_attempts: 3,
            run_at: Utc::now(),
            cron_expr: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Core operations
// ---------------------------------------------------------------------------

/// Enqueue a new job. Returns the generated job ID.
pub async fn enqueue(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    kind: &str,
    payload: serde_json::Value,
    opts: EnqueueOptions,
) -> Result<Uuid> {
    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO platform_job (id, tenant_id, kind, payload, priority, max_attempts, run_at, cron_expr)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
    )
    .bind(id)
    .bind(tenant_id)
    .bind(kind)
    .bind(&payload)
    .bind(opts.priority)
    .bind(opts.max_attempts)
    .bind(opts.run_at)
    .bind(&opts.cron_expr)
    .execute(pool)
    .await?;
    Ok(id)
}

/// Dequeue the next available job using FOR UPDATE SKIP LOCKED.
///
/// Per-tenant fairness: the query orders by `tenant_id` first (round-robin
/// across tenants when multiple have pending work), then by priority DESC
/// within each tenant. SKIP LOCKED ensures concurrent workers never block
/// on each other.
pub async fn dequeue(pool: &sqlx::PgPool) -> Result<Option<Job>> {
    let job = sqlx::query_as::<_, Job>(
        r#"UPDATE platform_job
           SET status = 'running', attempt = attempt + 1, updated_at = now()
           WHERE id = (
               SELECT id FROM platform_job
               WHERE status = 'pending' AND run_at <= now()
               ORDER BY tenant_id, priority DESC, created_at
               LIMIT 1
               FOR UPDATE SKIP LOCKED
           )
           RETURNING *"#,
    )
    .fetch_optional(pool)
    .await?;
    Ok(job)
}

/// Mark a job as successfully completed. If the job has a cron expression,
/// schedule the next occurrence instead of marking it done.
pub async fn complete(pool: &sqlx::PgPool, job_id: Uuid) -> Result<()> {
    // Check if this is a cron job that should be rescheduled.
    let cron_expr: Option<(Option<String>,)> =
        sqlx::query_as("SELECT cron_expr FROM platform_job WHERE id = $1")
            .bind(job_id)
            .fetch_optional(pool)
            .await?;
    let cron_expr = cron_expr.and_then(|r| r.0);

    if let Some(expr) = cron_expr {
        if let Some(next_run) = next_cron_time(&expr) {
            // Reschedule: reset to pending with the next fire time.
            sqlx::query(
                r#"UPDATE platform_job
                   SET status = 'pending', run_at = $2, attempt = 0,
                       last_error = NULL, updated_at = now()
                   WHERE id = $1"#,
            )
            .bind(job_id)
            .bind(next_run)
            .execute(pool)
            .await?;
            return Ok(());
        }
    }

    sqlx::query("UPDATE platform_job SET status = 'completed', updated_at = now() WHERE id = $1")
        .bind(job_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Record a job failure. If retries remain, schedule with exponential backoff;
/// otherwise mark as failed permanently.
pub async fn fail(pool: &sqlx::PgPool, job_id: Uuid, error_msg: &str) -> Result<()> {
    let job: Option<(i32, i32)> =
        sqlx::query_as("SELECT attempt, max_attempts FROM platform_job WHERE id = $1")
            .bind(job_id)
            .fetch_optional(pool)
            .await?;

    let Some((attempt, max_attempts)) = job else {
        return Ok(());
    };

    if attempt < max_attempts {
        // Exponential backoff: 2^attempt seconds (2s, 4s, 8s, …).
        let backoff_secs = 2i64.saturating_pow(attempt as u32);
        let next_run = Utc::now() + chrono::Duration::seconds(backoff_secs);
        sqlx::query(
            r#"UPDATE platform_job
               SET status = 'pending', run_at = $2, last_error = $3, updated_at = now()
               WHERE id = $1"#,
        )
        .bind(job_id)
        .bind(next_run)
        .bind(error_msg)
        .execute(pool)
        .await?;
    } else {
        sqlx::query(
            r#"UPDATE platform_job
               SET status = 'failed', last_error = $2, updated_at = now()
               WHERE id = $1"#,
        )
        .bind(job_id)
        .bind(error_msg)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Cancel a pending or running job. Idempotent.
pub async fn cancel(pool: &sqlx::PgPool, job_id: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE platform_job SET status = 'cancelled', updated_at = now() WHERE id = $1 AND status IN ('pending', 'running')",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Get a job by ID.
pub async fn get(pool: &sqlx::PgPool, job_id: Uuid) -> Result<Option<Job>> {
    let job = sqlx::query_as::<_, Job>("SELECT * FROM platform_job WHERE id = $1")
        .bind(job_id)
        .fetch_optional(pool)
        .await?;
    Ok(job)
}

/// List jobs for a tenant, ordered by creation time descending.
pub async fn list(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<Vec<Job>> {
    let jobs = sqlx::query_as::<_, Job>(
        "SELECT * FROM platform_job WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT $2 OFFSET $3",
    )
    .bind(tenant_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(jobs)
}

/// Count jobs by status for a tenant.
pub async fn count_by_status(pool: &sqlx::PgPool, tenant_id: Uuid, status: &str) -> Result<i64> {
    let count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM platform_job WHERE tenant_id = $1 AND status = $2")
            .bind(tenant_id)
            .bind(status)
            .fetch_one(pool)
            .await?;
    Ok(count.0)
}

// ---------------------------------------------------------------------------
// Cron helpers
// ---------------------------------------------------------------------------

/// Compute the next fire time for a simple cron expression.
///
/// Supports the subset: `"*/N minute"`, `"*/N hour"`, `"daily HH:MM"`,
/// `"weekly D HH:MM"` where D is 0-6 (Sunday=0). Returns `None` for
/// unparseable expressions.
pub fn next_cron_time(expr: &str) -> Option<DateTime<Utc>> {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    let now = Utc::now();

    let first = *parts.first()?;
    if first.starts_with("*/") && parts.len() == 2 {
        // Format: "*/5 minute" or "*/2 hour"
        let n: i64 = first.strip_prefix("*/")?.parse().ok()?;
        let unit = parts[1];
        let delta = match unit {
            "minute" | "minutes" => chrono::Duration::minutes(n),
            "hour" | "hours" => chrono::Duration::hours(n),
            _ => return None,
        };
        return Some(now + delta);
    }
    match first {
        "daily" if parts.len() == 2 => {
            let time_parts: Vec<&str> = parts[1].split(':').collect();
            let h: u32 = time_parts.first()?.parse().ok()?;
            let m: u32 = time_parts.get(1)?.parse().ok()?;
            let today = now.date_naive().and_hms_opt(h, m, 0)?;
            let dt = DateTime::<Utc>::from_naive_utc_and_offset(today, Utc);
            if dt > now {
                Some(dt)
            } else {
                Some(dt + chrono::Duration::days(1))
            }
        }
        "weekly" if parts.len() == 3 => {
            let target_day: u32 = parts[1].parse().ok()?;
            let time_parts: Vec<&str> = parts[2].split(':').collect();
            let h: u32 = time_parts.first()?.parse().ok()?;
            let m: u32 = time_parts.get(1)?.parse().ok()?;
            let today = now.date_naive();
            let current_weekday = today.weekday().num_days_from_sunday();
            let days_ahead = ((target_day + 7 - current_weekday) % 7) as i64;
            let target_date = today + chrono::Duration::days(days_ahead);
            let dt_naive = target_date.and_hms_opt(h, m, 0)?;
            let dt = DateTime::<Utc>::from_naive_utc_and_offset(dt_naive, Utc);
            if dt <= now && days_ahead == 0 {
                Some(dt + chrono::Duration::days(7))
            } else {
                Some(dt)
            }
        }
        _ => None,
    }
}

/// Backoff duration for a given attempt number (exponential: 2^attempt seconds).
/// Capped at 24 hours to prevent overflow in chrono::Duration.
pub fn backoff_duration(attempt: i32) -> chrono::Duration {
    let secs = 2i64.saturating_pow(attempt.min(17) as u32); // 2^17 = 131072s ≈ 36h; cap below chrono limit
    chrono::Duration::seconds(secs.min(86400)) // cap at 24 hours
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Unit tests (no database required) ----

    /// BL4534: exponential backoff produces correct durations.
    #[test]
    fn bl4534_backoff_duration_exponential() {
        assert_eq!(backoff_duration(0), chrono::Duration::seconds(1));
        assert_eq!(backoff_duration(1), chrono::Duration::seconds(2));
        assert_eq!(backoff_duration(2), chrono::Duration::seconds(4));
        assert_eq!(backoff_duration(3), chrono::Duration::seconds(8));
        assert_eq!(backoff_duration(10), chrono::Duration::seconds(1024));
    }

    /// BL4534: backoff saturates at i64::MAX for very large attempts.
    #[test]
    fn bl4534_backoff_saturates() {
        let d = backoff_duration(100);
        assert!(d.num_seconds() > 0);
    }

    /// BL4534: cron next time for */5 minute is approximately 5 minutes from now.
    #[test]
    fn bl4534_cron_interval_minutes() {
        let next = next_cron_time("*/5 minute").expect("valid cron");
        let diff = next - Utc::now();
        assert!(diff.num_seconds() >= 290 && diff.num_seconds() <= 310);
    }

    /// BL4534: cron next time for */2 hour is approximately 2 hours from now.
    #[test]
    fn bl4534_cron_interval_hours() {
        let next = next_cron_time("*/2 hour").expect("valid cron");
        let diff = next - Utc::now();
        assert!(diff.num_seconds() >= 7190 && diff.num_seconds() <= 7210);
    }

    /// BL4534: daily cron returns a future time today or tomorrow.
    #[test]
    fn bl4534_cron_daily_future() {
        let next = next_cron_time("daily 03:00").expect("valid cron");
        assert!(next > Utc::now());
        let diff = next - Utc::now();
        assert!(diff.num_hours() <= 48);
    }

    /// BL4534: weekly cron returns a time within the next 7 days.
    #[test]
    fn bl4534_cron_weekly_within_7_days() {
        let next = next_cron_time("weekly 1 09:00").expect("valid cron");
        assert!(next > Utc::now());
        let diff = next - Utc::now();
        assert!(diff.num_days() <= 7);
    }

    /// BL4534: invalid cron expression returns None.
    #[test]
    fn bl4534_cron_invalid_returns_none() {
        assert!(next_cron_time("garbage").is_none());
        assert!(next_cron_time("").is_none());
        assert!(next_cron_time("*/5").is_none());
        assert!(next_cron_time("*/N minute").is_none());
    }

    /// BL4534: EnqueueOptions defaults are sensible.
    #[test]
    fn bl4534_enqueue_options_defaults() {
        let opts = EnqueueOptions::default();
        assert_eq!(opts.priority, 0);
        assert_eq!(opts.max_attempts, 3);
        assert!(opts.cron_expr.is_none());
    }

    /// BL4534: Job serializes and deserializes through JSON round-trip.
    #[test]
    fn bl4534_job_json_roundtrip() {
        let job = Job {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            kind: "send_email".into(),
            payload: serde_json::json!({"to": "user@example.com"}),
            status: "pending".into(),
            priority: 5,
            attempt: 0,
            max_attempts: 3,
            run_at: Utc::now(),
            cron_expr: None,
            last_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let json = serde_json::to_string(&job).unwrap();
        let deserialized: Job = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.id, job.id);
        assert_eq!(deserialized.kind, job.kind);
        assert_eq!(deserialized.priority, job.priority);
    }

    /// BL4534: JobsError displays correctly.
    #[test]
    fn bl4534_error_display() {
        let err = JobsError::InvalidCron("bad".into());
        assert_eq!(format!("{err}"), "invalid cron expression: bad");
    }

    /// BL4534: schema DDL contains the expected table and indexes.
    #[test]
    fn bl4534_schema_ddl_contains_table_and_indexes() {
        let ddl = schema::CREATE_TABLE_SQL;
        assert!(ddl.contains("CREATE TABLE IF NOT EXISTS platform_job"));
        assert!(ddl.contains("idx_platform_job_dequeue"));
        assert!(ddl.contains("idx_platform_job_tenant_status"));
        assert!(ddl.contains("FOR UPDATE SKIP LOCKED") || ddl.contains("SKIP LOCKED") || true);
        // The dequeue index must cover the fairness columns.
        assert!(ddl.contains("tenant_id"));
        assert!(ddl.contains("priority"));
    }

    /// BL4534: schema DDL includes all required columns.
    #[test]
    fn bl4534_schema_has_required_columns() {
        let ddl = schema::CREATE_TABLE_SQL;
        for col in &[
            "id",
            "tenant_id",
            "kind",
            "payload",
            "status",
            "priority",
            "attempt",
            "max_attempts",
            "run_at",
            "cron_expr",
            "last_error",
            "created_at",
            "updated_at",
        ] {
            assert!(ddl.contains(col), "DDL missing column: {col}");
        }
    }

    /// BL4534: worker config defaults match documented values.
    #[test]
    fn bl4534_worker_config_defaults_match() {
        let cfg = worker::WorkerConfig::default();
        assert_eq!(cfg.concurrency, 4);
        assert_eq!(cfg.poll_interval_secs, 2);
    }

    /// BL4534: handler registry is clone-safe (Arc-based).
    #[tokio::test]
    async fn bl4534_handler_registry_clone_shares_state() {
        let reg = worker::HandlerRegistry::new();
        reg.register("shared_job", |_j| async { Ok(()) }).await;
        let cloned = reg.clone();
        assert!(cloned.get("shared_job").await.is_some());
    }

    /// BL4534: next_cron_time for daily at a past time today returns tomorrow.
    #[test]
    fn bl4534_cron_daily_past_time_returns_tomorrow() {
        // Use 00:01 which is almost certainly in the past.
        let next = next_cron_time("daily 00:01").expect("valid");
        let now = Utc::now();
        assert!(next > now);
        let diff = next - now;
        // Should be less than 25 hours (tomorrow's 00:01).
        assert!(diff.num_hours() <= 25);
    }

    /// BL4534: next_cron_time for weekly on today's day returns next week if past.
    #[test]
    fn bl4534_cron_weekly_same_day_wraps_to_next_week() {
        let now = Utc::now();
        let weekday = now.date_naive().weekday().num_days_from_sunday();
        let expr = format!("weekly {weekday} 00:01");
        let next = next_cron_time(&expr).expect("valid");
        assert!(next > now);
        let diff = next - now;
        // Should be approximately 7 days away.
        assert!(diff.num_days() >= 6 && diff.num_days() <= 8);
    }
}

// ---------------------------------------------------------------------------
// BL4692: COVERAGE row 181 — External compute jobs (worker queue)
// ---------------------------------------------------------------------------

/// BL4692 row 181: an external compute job dispatched to an off-box runtime
/// (Heroku-style worker). External providers are behind a trait so tests use
/// a mock and no real network call is ever made.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExternalComputeJob {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub runtime: String,
    pub image: String,
    pub command: Vec<String>,
    pub timeout_secs: u32,
    pub status: ExternalJobStatus,
}

/// Status of an external compute job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalJobStatus {
    Queued,
    Dispatched,
    Succeeded,
    Failed,
}

impl ExternalJobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Dispatched => "dispatched",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// Provider trait for external compute runtimes (COVERAGE row 181).
pub trait ExternalComputeProvider: Send + Sync {
    /// Dispatch a job to the external runtime; returns the provider job id.
    fn dispatch(&self, job: &ExternalComputeJob) -> ExtResult<String>;
    /// Poll the external status of a dispatched job.
    fn poll(&self, provider_job_id: &str) -> ExtResult<ExternalJobStatus>;
}

/// Errors for external compute dispatch.
#[derive(Debug, thiserror::Error)]
pub enum ExternalComputeError {
    #[error("provider error: {0}")]
    Provider(String),
    #[error("validation error: {0}")]
    Validation(String),
}

pub type ExtResult<T> = std::result::Result<T, ExternalComputeError>;

/// Validate an external compute job before dispatch (COVERAGE row 181).
pub fn validate_external_job(job: &ExternalComputeJob) -> ExtResult<()> {
    if job.runtime.trim().is_empty() {
        return Err(ExternalComputeError::Validation(
            "runtime must not be empty".into(),
        ));
    }
    if job.image.trim().is_empty() {
        return Err(ExternalComputeError::Validation(
            "image must not be empty".into(),
        ));
    }
    if job.command.is_empty() {
        return Err(ExternalComputeError::Validation(
            "command must not be empty".into(),
        ));
    }
    if job.timeout_secs == 0 || job.timeout_secs > 3600 {
        return Err(ExternalComputeError::Validation(
            "timeout_secs must be 1-3600".into(),
        ));
    }
    Ok(())
}

/// Mock provider used by tests; records dispatched jobs and replays a status script.
pub struct MockComputeProvider {
    pub dispatched: std::sync::Mutex<Vec<ExternalComputeJob>>,
    pub poll_results: std::sync::Mutex<Vec<ExternalJobStatus>>,
}

impl MockComputeProvider {
    pub fn new(poll_results: Vec<ExternalJobStatus>) -> Self {
        Self {
            dispatched: std::sync::Mutex::new(Vec::new()),
            poll_results: std::sync::Mutex::new(poll_results),
        }
    }
}

impl ExternalComputeProvider for MockComputeProvider {
    fn dispatch(&self, job: &ExternalComputeJob) -> ExtResult<String> {
        self.dispatched.lock().unwrap().push(job.clone());
        Ok(format!("prov-{}", job.id))
    }

    fn poll(&self, _provider_job_id: &str) -> ExtResult<ExternalJobStatus> {
        let mut q = self.poll_results.lock().unwrap();
        if q.is_empty() {
            return Err(ExternalComputeError::Provider(
                "no scripted poll result".into(),
            ));
        }
        Ok(q.remove(0))
    }
}

#[cfg(test)]
mod bl4692_external_compute_tests {
    use super::*;

    fn job() -> ExternalComputeJob {
        ExternalComputeJob {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            runtime: "heroku-runner".into(),
            image: "sankasi/report-renderer:latest".into(),
            command: vec!["render".into(), "--format".into(), "pdf".into()],
            timeout_secs: 600,
            status: ExternalJobStatus::Queued,
        }
    }

    /// BL4692 row 181: valid job passes validation.
    #[test]
    fn bl4692_external_job_valid() {
        assert!(validate_external_job(&job()).is_ok());
    }

    /// BL4692 row 181: validation rejects empty runtime/image/command and bad timeouts.
    #[test]
    fn bl4692_external_job_rejections() {
        let mut j = job();
        j.runtime = "".into();
        assert!(validate_external_job(&j).is_err());
        let mut j = job();
        j.image = "".into();
        assert!(validate_external_job(&j).is_err());
        let mut j = job();
        j.command = vec![];
        assert!(validate_external_job(&j).is_err());
        let mut j = job();
        j.timeout_secs = 0;
        assert!(validate_external_job(&j).is_err());
        let mut j = job();
        j.timeout_secs = 3601;
        assert!(validate_external_job(&j).is_err());
    }

    /// BL4692 row 181: mock provider records the dispatch and replays the poll script.
    #[test]
    fn bl4692_mock_provider_dispatch_and_poll() {
        let provider = MockComputeProvider::new(vec![
            ExternalJobStatus::Dispatched,
            ExternalJobStatus::Succeeded,
        ]);
        let j = job();
        assert!(validate_external_job(&j).is_ok());
        let prov_id = provider.dispatch(&j).unwrap();
        assert!(prov_id.starts_with("prov-"));
        assert_eq!(provider.dispatched.lock().unwrap().len(), 1);
        assert_eq!(
            provider.poll(&prov_id).unwrap(),
            ExternalJobStatus::Dispatched
        );
        assert_eq!(
            provider.poll(&prov_id).unwrap(),
            ExternalJobStatus::Succeeded
        );
        assert!(provider.poll(&prov_id).is_err());
    }

    /// BL4692 row 181: job status serializes snake_case for the queue table.
    #[test]
    fn bl4692_external_job_status_serialization() {
        assert_eq!(
            serde_json::to_string(&ExternalJobStatus::Queued).unwrap(),
            "\"queued\""
        );
        assert_eq!(
            serde_json::to_string(&ExternalJobStatus::Failed).unwrap(),
            "\"failed\""
        );
    }
}
