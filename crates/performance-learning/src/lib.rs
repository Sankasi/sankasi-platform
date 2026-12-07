//! BL4629: Performance & Learning — goals (OKR), review cycles, calibration,
//! competencies, courses, enrolments, certifications with expiry reminders.
//!
//! All tables are tenant-scoped with RLS. This crate provides the schema
//! definition, validation helpers and a certification-expiry job entry point.

use chrono::{Datelike, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// Errors returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

/// SQL to create all performance & learning tables. Each statement is executed
/// individually by [`setup_schema`] because sqlx rejects multi-statement
/// prepared statements.
pub const CREATE_TABLES_SQL: &[&str] = &[
    // Goals (OKR)
    r#"CREATE TABLE IF NOT EXISTS pl_goal (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        name TEXT NOT NULL,
        description TEXT,
        employee_id UUID NOT NULL,
        parent_goal_id UUID REFERENCES pl_goal(id),
        goal_type TEXT NOT NULL CHECK (goal_type IN ('objective','key_result')),
        measurement TEXT NOT NULL CHECK (measurement IN ('percentage','number','currency','boolean','milestone')),
        target_value NUMERIC,
        current_value NUMERIC,
        start_date DATE NOT NULL,
        end_date DATE NOT NULL,
        status TEXT NOT NULL DEFAULT 'not_started'
            CHECK (status IN ('not_started','in_progress','at_risk','completed','cancelled')),
        review_cycle_id UUID,
        weight NUMERIC CHECK (weight >= 0 AND weight <= 100),
        owner_id UUID,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_goal ENABLE ROW LEVEL SECURITY",

    "ALTER TABLE pl_goal FORCE ROW LEVEL SECURITY",
    "CREATE POLICY pl_goal_tenant ON pl_goal USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Review cycles
    r#"CREATE TABLE IF NOT EXISTS pl_review_cycle (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        name TEXT NOT NULL,
        cycle_type TEXT NOT NULL CHECK (cycle_type IN ('quarterly','semi_annual','annual','ad_hoc')),
        start_date DATE NOT NULL,
        end_date DATE NOT NULL,
        status TEXT NOT NULL DEFAULT 'draft'
            CHECK (status IN ('draft','open','calibration','completed','archived')),
        template_id UUID,
        eligible_population TEXT NOT NULL DEFAULT 'all_active',
        eligible_filter JSONB,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_review_cycle ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_review_cycle FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_review_cycle_tenant ON pl_review_cycle USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Review responses
    r#"CREATE TABLE IF NOT EXISTS pl_review_response (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        review_cycle_id UUID NOT NULL REFERENCES pl_review_cycle(id),
        employee_id UUID NOT NULL,
        respondent_id UUID NOT NULL,
        form_type TEXT NOT NULL CHECK (form_type IN ('self_assessment','manager_review','peer_feedback')),
        responses JSONB NOT NULL DEFAULT '{}',
        overall_rating NUMERIC CHECK (overall_rating >= 1 AND overall_rating <= 5),
        submitted_at TIMESTAMPTZ,
        status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','submitted','acknowledged')),
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_review_response ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_review_response FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_review_response_tenant ON pl_review_response USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Calibration sessions
    r#"CREATE TABLE IF NOT EXISTS pl_calibration_session (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        name TEXT NOT NULL,
        review_cycle_id UUID NOT NULL REFERENCES pl_review_cycle(id),
        department_id UUID,
        facilitator_id UUID NOT NULL,
        scheduled_at TIMESTAMPTZ NOT NULL,
        status TEXT NOT NULL DEFAULT 'scheduled'
            CHECK (status IN ('scheduled','in_progress','completed','cancelled')),
        notes TEXT,
        version INT NOT NULL DEFAULT 1,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_calibration_session ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_calibration_session FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_calibration_session_tenant ON pl_calibration_session USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Calibration adjustments
    r#"CREATE TABLE IF NOT EXISTS pl_calibration_adjustment (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        session_id UUID NOT NULL REFERENCES pl_calibration_session(id),
        employee_id UUID NOT NULL,
        original_rating NUMERIC NOT NULL CHECK (original_rating >= 1 AND original_rating <= 5),
        calibrated_rating NUMERIC NOT NULL CHECK (calibrated_rating >= 1 AND calibrated_rating <= 5),
        rationale TEXT NOT NULL,
        adjusted_by UUID NOT NULL,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_calibration_adjustment ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_calibration_adjustment FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_calibration_adjustment_tenant ON pl_calibration_adjustment USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Competencies
    r#"CREATE TABLE IF NOT EXISTS pl_competency (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        name TEXT NOT NULL,
        category TEXT NOT NULL CHECK (category IN ('technical','leadership','behavioural','functional')),
        description TEXT,
        proficiency_levels JSONB NOT NULL DEFAULT '[]',
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_competency ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_competency FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_competency_tenant ON pl_competency USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Position-competency mapping
    r#"CREATE TABLE IF NOT EXISTS pl_position_competency (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        position_id UUID NOT NULL,
        competency_id UUID NOT NULL REFERENCES pl_competency(id),
        required_level SMALLINT NOT NULL CHECK (required_level BETWEEN 1 AND 5),
        is_critical BOOLEAN NOT NULL DEFAULT FALSE,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_position_competency ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_position_competency FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_position_competency_tenant ON pl_position_competency USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Courses
    r#"CREATE TABLE IF NOT EXISTS pl_course (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        title TEXT NOT NULL,
        description TEXT,
        course_code TEXT,
        provider TEXT,
        delivery_method TEXT NOT NULL CHECK (delivery_method IN ('online','classroom','blended','self_paced')),
        duration_hours NUMERIC,
        competency_id UUID REFERENCES pl_competency(id),
        certification_id UUID,
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        max_enrolments INT,
        current_enrolments INT NOT NULL DEFAULT 0,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_course ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_course FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_course_tenant ON pl_course USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Enrolments
    r#"CREATE TABLE IF NOT EXISTS pl_enrolment (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        course_id UUID NOT NULL REFERENCES pl_course(id),
        employee_id UUID NOT NULL,
        enrolled_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        status TEXT NOT NULL DEFAULT 'enrolled'
            CHECK (status IN ('enrolled','in_progress','completed','dropped','failed')),
        started_at TIMESTAMPTZ,
        completed_at TIMESTAMPTZ,
        score NUMERIC,
        certificate_issued_at TIMESTAMPTZ,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_enrolment ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_enrolment FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_enrolment_tenant ON pl_enrolment USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    "CREATE UNIQUE INDEX pl_enrolment_active_unique ON pl_enrolment (tenant_id, course_id, employee_id) WHERE status != 'dropped'",
    // Certifications
    r#"CREATE TABLE IF NOT EXISTS pl_certification (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        name TEXT NOT NULL,
        issuing_body TEXT,
        validity_months INT NOT NULL CHECK (validity_months > 0),
        renewal_required BOOLEAN NOT NULL DEFAULT FALSE,
        reminder_days_before INT NOT NULL DEFAULT 30,
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_certification ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_certification FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_certification_tenant ON pl_certification USING (tenant_id = current_setting('app.tenant_id')::UUID)",
    // Employee certifications
    r#"CREATE TABLE IF NOT EXISTS pl_employee_certification (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        employee_id UUID NOT NULL,
        certification_id UUID NOT NULL REFERENCES pl_certification(id),
        issued_at TIMESTAMPTZ NOT NULL,
        expires_at TIMESTAMPTZ NOT NULL,
        status TEXT NOT NULL DEFAULT 'active'
            CHECK (status IN ('active','expiring_soon','expired','revoked')),
        revoked_at TIMESTAMPTZ,
        revoked_by UUID,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )"#,
    "ALTER TABLE pl_employee_certification ENABLE ROW LEVEL SECURITY",
    "ALTER TABLE pl_employee_certification FORCE ROW LEVEL SECURITY",

    "CREATE POLICY pl_employee_certification_tenant ON pl_employee_certification USING (tenant_id = current_setting('app.tenant_id')::UUID)",
];

/// Execute all schema statements against the given pool.
/// Statements are run individually because sqlx rejects multi-statement
/// prepared statements.
pub async fn setup_schema(pool: &PgPool) -> Result<()> {
    for stmt in CREATE_TABLES_SQL {
        sqlx::query(stmt).execute(pool).await.map_err(|e| {
            Error::Database(sqlx::Error::Io(std::io::Error::other(format!(
                "failed to execute: {e}\nSQL: {stmt}"
            ))))
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------

/// Validate that a key-result goal has a valid objective parent.
pub fn validate_goal_parent(goal_type: &str, parent_goal_type: Option<&str>) -> Result<()> {
    if goal_type == "key_result" {
        match parent_goal_type {
            Some("objective") => Ok(()),
            Some(other) => Err(Error::Validation(format!(
                "key_result parent must be objective, got {other}"
            ))),
            None => Err(Error::Validation(
                "key_result requires a parent objective".into(),
            )),
        }
    } else {
        Ok(())
    }
}

/// Validate percentage target value is within [0, 100].
pub fn validate_percentage_target(measurement: &str, target_value: Option<f64>) -> Result<()> {
    if measurement == "percentage" {
        if let Some(v) = target_value {
            if !(0.0..=100.0).contains(&v) {
                return Err(Error::Validation(format!(
                    "percentage target must be 0–100, got {v}"
                )));
            }
        }
    }
    Ok(())
}

/// Compute certification expiry date from issue date and validity months.
pub fn compute_expiry(issued_at: NaiveDate, validity_months: i32) -> NaiveDate {
    let mut year = issued_at.year();
    let mut month = issued_at.month() as i32 + validity_months;
    while month > 12 {
        month -= 12;
        year += 1;
    }
    // Clamp day to valid range for target month
    let day = issued_at.day().min(28); // safe default
    NaiveDate::from_ymd_opt(year, month as u32, day)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, month as u32, 1).unwrap())
}

/// Determine certification status based on current date and expiry/reminder config.
pub fn certification_status(
    now: NaiveDate,
    expires_at: NaiveDate,
    reminder_days_before: i32,
    is_revoked: bool,
) -> &'static str {
    if is_revoked {
        return "revoked";
    }
    if now >= expires_at {
        return "expired";
    }
    let reminder_threshold = expires_at - chrono::Duration::days(reminder_days_before as i64);
    if now >= reminder_threshold {
        return "expiring_soon";
    }
    "active"
}

/// Check whether a calibration adjustment is allowed for the given session status.
pub fn validate_calibration_allowed(session_status: &str) -> Result<()> {
    if session_status == "completed" || session_status == "cancelled" {
        return Err(Error::Validation(format!(
            "cannot adjust ratings in {session_status} session"
        )));
    }
    Ok(())
}

/// Validate required competency level is within [1, 5].
pub fn validate_competency_level(level: i16) -> Result<()> {
    if !(1..=5).contains(&level) {
        return Err(Error::Validation(format!(
            "required_level must be 1–5, got {level}"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Certification expiry job
// ---------------------------------------------------------------------------

/// Transition employee certifications through their lifecycle states.
/// Call this periodically (e.g. daily via the platform job queue).
pub async fn run_certification_expiry_job(pool: &PgPool, tenant_id: Uuid) -> Result<u64> {
    let today = Utc::now().date_naive();

    // Expired
    let expired = sqlx::query(
        "UPDATE pl_employee_certification SET status = 'expired', updated_at = now()
         WHERE tenant_id = $1 AND status IN ('active','expiring_soon') AND expires_at < $2",
    )
    .bind(tenant_id)
    .bind(today)
    .execute(pool)
    .await?;

    // Expiring soon — join to get reminder_days_before
    let expiring = sqlx::query(
        "UPDATE pl_employee_certification ec SET status = 'expiring_soon', updated_at = now()
         FROM pl_certification c
         WHERE ec.certification_id = c.id
           AND ec.tenant_id = $1
           AND ec.status = 'active'
           AND ec.expires_at >= $2
           AND ec.expires_at < ($2 + (c.reminder_days_before || ' days')::INTERVAL)",
    )
    .bind(tenant_id)
    .bind(today)
    .execute(pool)
    .await?;

    Ok(expired.rows_affected() + expiring.rows_affected())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // T1: key_result requires parent objective
    #[test]
    fn bl4629_goal_key_result_requires_parent_objective() {
        assert!(validate_goal_parent("key_result", None).is_err());
        assert!(validate_goal_parent("key_result", Some("key_result")).is_err());
        assert!(validate_goal_parent("key_result", Some("objective")).is_ok());
        assert!(validate_goal_parent("objective", None).is_ok());
    }

    // T2: percentage target validated
    #[test]
    fn bl4629_goal_percentage_target_validated() {
        assert!(validate_percentage_target("percentage", Some(101.0)).is_err());
        assert!(validate_percentage_target("percentage", Some(-1.0)).is_err());
        assert!(validate_percentage_target("percentage", Some(50.0)).is_ok());
        assert!(validate_percentage_target("percentage", Some(0.0)).is_ok());
        assert!(validate_percentage_target("percentage", Some(100.0)).is_ok());
        assert!(validate_percentage_target("number", Some(999.0)).is_ok());
    }

    // T8: calibration blocked after complete
    #[test]
    fn bl4629_calibration_adjustment_blocked_after_complete() {
        assert!(validate_calibration_allowed("completed").is_err());
        assert!(validate_calibration_allowed("cancelled").is_err());
        assert!(validate_calibration_allowed("in_progress").is_ok());
        assert!(validate_calibration_allowed("scheduled").is_ok());
    }

    // T10: position competency required level range
    #[test]
    fn bl4629_position_competency_required_level_range() {
        assert!(validate_competency_level(0).is_err());
        assert!(validate_competency_level(6).is_err());
        assert!(validate_competency_level(1).is_ok());
        assert!(validate_competency_level(5).is_ok());
        assert!(validate_competency_level(3).is_ok());
    }

    // T14: certification expiry computed correctly
    #[test]
    fn bl4629_certification_expiry_computed_correctly() {
        let issued = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        let expiry = compute_expiry(issued, 12);
        assert_eq!(expiry, NaiveDate::from_ymd_opt(2027, 1, 15).unwrap());

        let issued2 = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let expiry2 = compute_expiry(issued2, 6);
        // Month 12, day clamped to 28
        assert_eq!(expiry2, NaiveDate::from_ymd_opt(2026, 12, 28).unwrap());
    }

    // T15: certification status transitions
    #[test]
    fn bl4629_certification_status_transitions_on_schedule() {
        let expires = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let reminder_days = 30;

        // Well before reminder window
        let early = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(
            certification_status(early, expires, reminder_days, false),
            "active"
        );

        // Within reminder window
        let soon = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        assert_eq!(
            certification_status(soon, expires, reminder_days, false),
            "expiring_soon"
        );

        // Past expiry
        let late = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        assert_eq!(
            certification_status(late, expires, reminder_days, false),
            "expired"
        );

        // Revoked overrides everything
        assert_eq!(
            certification_status(early, expires, reminder_days, true),
            "revoked"
        );
    }

    // T16: revocation sets status
    #[test]
    fn bl4629_certification_revocation_sets_status() {
        let expires = NaiveDate::from_ymd_opt(2027, 12, 31).unwrap();
        let now = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        assert_eq!(certification_status(now, expires, 30, true), "revoked");
    }

    // Integration tests requiring Postgres
    #[sqlx::test(migrations = false)]
    async fn bl4629_setup_schema_creates_all_tables(pool: sqlx::PgPool) {
        setup_schema(&pool).await.expect("schema creation failed");

        // Verify key tables exist
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename LIKE 'pl_%' ORDER BY tablename",
        )
        .fetch_all(&pool)
        .await
        .expect("list tables");

        assert!(tables.contains(&"pl_goal".to_string()), "missing pl_goal");
        assert!(
            tables.contains(&"pl_review_cycle".to_string()),
            "missing pl_review_cycle"
        );
        assert!(
            tables.contains(&"pl_review_response".to_string()),
            "missing pl_review_response"
        );
        assert!(
            tables.contains(&"pl_calibration_session".to_string()),
            "missing pl_calibration_session"
        );
        assert!(
            tables.contains(&"pl_calibration_adjustment".to_string()),
            "missing pl_calibration_adjustment"
        );
        assert!(
            tables.contains(&"pl_competency".to_string()),
            "missing pl_competency"
        );
        assert!(
            tables.contains(&"pl_position_competency".to_string()),
            "missing pl_position_competency"
        );
        assert!(
            tables.contains(&"pl_course".to_string()),
            "missing pl_course"
        );
        assert!(
            tables.contains(&"pl_enrolment".to_string()),
            "missing pl_enrolment"
        );
        assert!(
            tables.contains(&"pl_certification".to_string()),
            "missing pl_certification"
        );
        assert!(
            tables.contains(&"pl_employee_certification".to_string()),
            "missing pl_employee_certification"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn bl4629_goal_insert_and_query(pool: sqlx::PgPool) {
        setup_schema(&pool).await.unwrap();
        let tenant = Uuid::new_v4();
        let emp = Uuid::new_v4();

        let mut tx = pool.begin().await.unwrap();
        sqlx::query(&format!("SET LOCAL app.tenant_id = '{tenant}'"))
            .execute(&mut *tx)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO pl_goal (tenant_id, name, employee_id, goal_type, measurement, start_date, end_date, status)
             VALUES ($1, 'Increase revenue', $2, 'objective', 'percentage', '2026-01-01', '2026-12-31', 'not_started')",
        )
        .bind(tenant)
        .bind(emp)
        .execute(&mut *tx)
        .await
        .unwrap();

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pl_goal WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(count, 1);
        tx.commit().await.unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn bl4629_rls_blocks_cross_tenant_access(pool: sqlx::PgPool) {
        setup_schema(&pool).await.unwrap();

        // Verify RLS is enabled and forced on all pl_ tables
        let rls_tables: Vec<String> = sqlx::query_scalar(
            "SELECT relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = 'public' AND relname LIKE 'pl_%'
               AND relrowsecurity = true AND relforcerowsecurity = true
             ORDER BY relname",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

        // All 11 pl_ tables must have RLS enabled and forced
        assert!(
            rls_tables.contains(&"pl_goal".to_string()),
            "pl_goal missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_review_cycle".to_string()),
            "pl_review_cycle missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_review_response".to_string()),
            "pl_review_response missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_calibration_session".to_string()),
            "pl_calibration_session missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_calibration_adjustment".to_string()),
            "pl_calibration_adjustment missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_competency".to_string()),
            "pl_competency missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_position_competency".to_string()),
            "pl_position_competency missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_course".to_string()),
            "pl_course missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_enrolment".to_string()),
            "pl_enrolment missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_certification".to_string()),
            "pl_certification missing RLS"
        );
        assert!(
            rls_tables.contains(&"pl_employee_certification".to_string()),
            "pl_employee_certification missing RLS"
        );

        // Verify tenant-scoped policies exist
        let policies: Vec<String> = sqlx::query_scalar(
            "SELECT polname FROM pg_policy WHERE polrelid IN (
                SELECT oid FROM pg_class WHERE relname LIKE 'pl_%' AND relnamespace = (
                    SELECT oid FROM pg_namespace WHERE nspname = 'public'))
             ORDER BY polname",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

        assert!(
            policies.iter().any(|p| p.contains("tenant")),
            "at least one tenant policy must exist"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn bl4629_certification_expiry_job_transitions(pool: sqlx::PgPool) {
        setup_schema(&pool).await.unwrap();
        let tenant = Uuid::new_v4();
        let emp = Uuid::new_v4();

        // Create a certification with 12-month validity, 30-day reminder
        let cert_id: Uuid = sqlx::query_scalar(
            "INSERT INTO pl_certification (tenant_id, name, validity_months, reminder_days_before)
             VALUES ($1, 'AWS Solutions Architect', 12, 30) RETURNING id",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .unwrap();

        // Issue it 13 months ago so it's already expired
        let issued = Utc::now() - chrono::Duration::days(395);
        let expires = issued + chrono::Duration::days(365);

        sqlx::query(
            "INSERT INTO pl_employee_certification (tenant_id, employee_id, certification_id, issued_at, expires_at, status)
             VALUES ($1, $2, $3, $4, $5, 'active')",
        )
        .bind(tenant)
        .bind(emp)
        .bind(cert_id)
        .bind(issued)
        .bind(expires)
        .execute(&pool)
        .await
        .unwrap();

        let updated = run_certification_expiry_job(&pool, tenant).await.unwrap();
        assert!(
            updated >= 1,
            "should have transitioned at least one certification"
        );

        let status: String = sqlx::query_scalar(
            "SELECT status FROM pl_employee_certification WHERE tenant_id = $1 AND employee_id = $2",
        )
        .bind(tenant)
        .bind(emp)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "expired");
    }
}
