//! BL4592: Dashboards on Reports v1.
//!
//! Composes report results into visual components (metric, chart, table, gauge)
//! with filters, running-user vs fixed-user security modes, scheduled refresh
//! via the job queue, and an opt-in cross-tenant owner dashboard. Every row is
//! tenant-scoped via `tenant_id` and honours RLS.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors from dashboard operations.
#[derive(Debug, thiserror::Error)]
pub enum DashboardError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("report error: {0}")]
    Report(#[from] sankasi_reports::ReportError),
    #[error("jobs error: {0}")]
    Jobs(#[from] sankasi_jobs::JobsError),
}

pub type Result<T> = std::result::Result<T, DashboardError>;

// ---------------------------------------------------------------------------
// Security mode
// ---------------------------------------------------------------------------

/// How a dashboard determines whose data context to use when executing reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityMode {
    /// Each viewer's own tenant context and permissions apply.
    RunningUser,
    /// All reports execute as a specific user (`fixed_user_id`).
    FixedUser,
}

impl SecurityMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RunningUser => "running_user",
            Self::FixedUser => "fixed_user",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "running_user" => Some(Self::RunningUser),
            "fixed_user" => Some(Self::FixedUser),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Component types
// ---------------------------------------------------------------------------

/// The visual component type rendered from a report result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentType {
    Metric,
    Chart,
    Table,
    Gauge,
}

impl ComponentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Chart => "chart",
            Self::Table => "table",
            Self::Gauge => "gauge",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "metric" => Some(Self::Metric),
            "chart" => Some(Self::Chart),
            "table" => Some(Self::Table),
            "gauge" => Some(Self::Gauge),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

/// A dashboard definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dashboard {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub security_mode: SecurityMode,
    pub fixed_user_id: Option<Uuid>,
    pub owner_dashboard: bool,
    pub layout: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating a new dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateDashboardInput {
    pub name: String,
    pub description: Option<String>,
    pub security_mode: SecurityMode,
    pub fixed_user_id: Option<Uuid>,
    pub owner_dashboard: bool,
    pub layout: serde_json::Value,
}

/// A dashboard component.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardComponent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub dashboard_id: Uuid,
    pub component_type: ComponentType,
    pub report_definition: serde_json::Value,
    pub config: serde_json::Value,
    pub position: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

/// Input for adding a component to a dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateComponentInput {
    pub component_type: ComponentType,
    pub report_definition: serde_json::Value,
    pub config: serde_json::Value,
    pub position: serde_json::Value,
}

/// A dashboard filter applied to one or more components.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardFilter {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub dashboard_id: Uuid,
    pub field: String,
    pub operator: String,
    pub value: serde_json::Value,
    pub applies_to: Vec<Uuid>,
}

/// Input for creating/updating a filter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFilterInput {
    pub field: String,
    pub operator: String,
    pub value: serde_json::Value,
    pub applies_to: Vec<Uuid>,
}

/// A rendered snapshot of a dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardSnapshot {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub dashboard_id: Uuid,
    pub rendered_at: DateTime<Utc>,
    pub payload: serde_json::Value,
    pub email_sent: bool,
}

// ---------------------------------------------------------------------------
// SQL schema
// ---------------------------------------------------------------------------

/// SQL statements to create the dashboards tables. Execute each statement
/// separately (split on ';') to avoid sqlx multi-statement errors.
pub const CREATE_DASHBOARDS_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS dashboard (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    name            TEXT        NOT NULL,
    description     TEXT,
    security_mode   TEXT        NOT NULL DEFAULT 'running_user',
    fixed_user_id   UUID,
    owner_dashboard BOOLEAN     NOT NULL DEFAULT FALSE,
    layout          JSONB       NOT NULL DEFAULT '{}',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_dashboard_tenant ON dashboard (tenant_id);

CREATE TABLE IF NOT EXISTS dashboard_component (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID        NOT NULL,
    dashboard_id        UUID        NOT NULL REFERENCES dashboard(id) ON DELETE CASCADE,
    component_type      TEXT        NOT NULL,
    report_definition   JSONB       NOT NULL DEFAULT '{}',
    config              JSONB       NOT NULL DEFAULT '{}',
    position            JSONB       NOT NULL DEFAULT '{}',
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_dashboard_component_dash ON dashboard_component (dashboard_id);

CREATE TABLE IF NOT EXISTS dashboard_filter (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    dashboard_id    UUID        NOT NULL REFERENCES dashboard(id) ON DELETE CASCADE,
    field           TEXT        NOT NULL,
    operator        TEXT        NOT NULL,
    value           JSONB       NOT NULL DEFAULT 'null',
    applies_to      UUID[]      NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS idx_dashboard_filter_dash ON dashboard_filter (dashboard_id);

CREATE TABLE IF NOT EXISTS dashboard_snapshot (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    dashboard_id    UUID        NOT NULL REFERENCES dashboard(id) ON DELETE CASCADE,
    rendered_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    payload         JSONB       NOT NULL DEFAULT '{}',
    email_sent      BOOLEAN     NOT NULL DEFAULT FALSE
);

CREATE INDEX IF NOT EXISTS idx_dashboard_snapshot_dash ON dashboard_snapshot (dashboard_id);
"#;

/// Split and execute multi-statement SQL safely with sqlx.
/// The advisory lock serialises DDL across nextest processes: parallel
/// CREATE TABLE on the shared test database races in pg_type
/// ("duplicate key value violates unique constraint pg_type_typname_nsp_index").
pub async fn setup_tables(pool: &PgPool) -> Result<()> {
    sqlx::query("SELECT pg_advisory_lock(84520125)")
        .execute(pool)
        .await?;
    let res = setup_tables_locked(pool).await;
    sqlx::query("SELECT pg_advisory_unlock(84520125)")
        .execute(pool)
        .await?;
    res
}

async fn setup_tables_locked(pool: &PgPool) -> Result<()> {
    for stmt in CREATE_DASHBOARDS_TABLES_SQL.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            sqlx::query(trimmed).execute(pool).await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// CRUD operations
// ---------------------------------------------------------------------------

/// Create a new dashboard for the given tenant.
pub async fn create_dashboard(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateDashboardInput,
) -> Result<Dashboard> {
    if input.name.trim().is_empty() {
        return Err(DashboardError::Validation("name must not be empty".into()));
    }
    if input.security_mode == SecurityMode::FixedUser && input.fixed_user_id.is_none() {
        return Err(DashboardError::Validation(
            "fixed_user security mode requires fixed_user_id".into(),
        ));
    }

    let row: Dashboard = sqlx::query_as(
        "INSERT INTO dashboard (tenant_id, name, description, security_mode, fixed_user_id, owner_dashboard, layout)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, tenant_id, name, description, security_mode, fixed_user_id, owner_dashboard, layout, created_at, updated_at",
    )
    .bind(tenant_id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(input.security_mode.as_str())
    .bind(input.fixed_user_id)
    .bind(input.owner_dashboard)
    .bind(&input.layout)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// List all dashboards for a tenant.
pub async fn list_dashboards(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<Dashboard>> {
    let rows: Vec<Dashboard> = sqlx::query_as(
        "SELECT id, tenant_id, name, description, security_mode, fixed_user_id, owner_dashboard, layout, created_at, updated_at
         FROM dashboard WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Get a single dashboard by id, verifying tenant ownership.
pub async fn get_dashboard(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
) -> Result<Dashboard> {
    let row: Option<Dashboard> = sqlx::query_as(
        "SELECT id, tenant_id, name, description, security_mode, fixed_user_id, owner_dashboard, layout, created_at, updated_at
         FROM dashboard WHERE id = $1 AND tenant_id = $2",
    )
    .bind(dashboard_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;

    row.ok_or_else(|| DashboardError::NotFound(format!("dashboard {}", dashboard_id)))
}

/// Delete a dashboard and its components/filters/snapshots (CASCADE).
pub async fn delete_dashboard(pool: &PgPool, tenant_id: Uuid, dashboard_id: Uuid) -> Result<()> {
    let result = sqlx::query("DELETE FROM dashboard WHERE id = $1 AND tenant_id = $2")
        .bind(dashboard_id)
        .bind(tenant_id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(DashboardError::NotFound(format!(
            "dashboard {}",
            dashboard_id
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// Add a component to a dashboard.
pub async fn add_component(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
    input: &CreateComponentInput,
) -> Result<DashboardComponent> {
    // Verify dashboard exists and belongs to tenant.
    let _dash = get_dashboard(pool, tenant_id, dashboard_id).await?;

    let row: DashboardComponent = sqlx::query_as(
        "INSERT INTO dashboard_component (tenant_id, dashboard_id, component_type, report_definition, config, position)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, dashboard_id, component_type, report_definition, config, position, created_at",
    )
    .bind(tenant_id)
    .bind(dashboard_id)
    .bind(input.component_type.as_str())
    .bind(&input.report_definition)
    .bind(&input.config)
    .bind(&input.position)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// List components for a dashboard.
pub async fn list_components(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
) -> Result<Vec<DashboardComponent>> {
    let rows: Vec<DashboardComponent> = sqlx::query_as(
        "SELECT id, tenant_id, dashboard_id, component_type, report_definition, config, position, created_at
         FROM dashboard_component WHERE dashboard_id = $1 AND tenant_id = $2 ORDER BY created_at",
    )
    .bind(dashboard_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

/// Add or update a filter on a dashboard.
pub async fn add_filter(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
    input: &CreateFilterInput,
) -> Result<DashboardFilter> {
    let _dash = get_dashboard(pool, tenant_id, dashboard_id).await?;

    let row: DashboardFilter = sqlx::query_as(
        "INSERT INTO dashboard_filter (tenant_id, dashboard_id, field, operator, value, applies_to)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, dashboard_id, field, operator, value, applies_to",
    )
    .bind(tenant_id)
    .bind(dashboard_id)
    .bind(&input.field)
    .bind(&input.operator)
    .bind(&input.value)
    .bind(&input.applies_to)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

// ---------------------------------------------------------------------------
// Refresh & Snapshots
// ---------------------------------------------------------------------------

/// Enqueue a dashboard refresh job via the jobs crate.
pub async fn enqueue_refresh(pool: &PgPool, tenant_id: Uuid, dashboard_id: Uuid) -> Result<Uuid> {
    let _dash = get_dashboard(pool, tenant_id, dashboard_id).await?;

    let payload = serde_json::json!({
        "dashboard_id": dashboard_id.to_string(),
        "tenant_id": tenant_id.to_string(),
    });

    let opts = sankasi_jobs::EnqueueOptions {
        priority: 0,
        max_attempts: 3,
        run_at: Utc::now(),
        cron_expr: None,
    };

    let job_id = sankasi_jobs::enqueue(pool, tenant_id, "dashboard_refresh", payload, opts).await?;
    Ok(job_id)
}

/// Store a rendered snapshot for a dashboard.
pub async fn store_snapshot(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
    payload: serde_json::Value,
) -> Result<DashboardSnapshot> {
    let row: DashboardSnapshot = sqlx::query_as(
        "INSERT INTO dashboard_snapshot (tenant_id, dashboard_id, payload)
         VALUES ($1, $2, $3)
         RETURNING id, tenant_id, dashboard_id, rendered_at, payload, email_sent",
    )
    .bind(tenant_id)
    .bind(dashboard_id)
    .bind(&payload)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Get the latest snapshot for a dashboard.
pub async fn latest_snapshot(
    pool: &PgPool,
    tenant_id: Uuid,
    dashboard_id: Uuid,
) -> Result<Option<DashboardSnapshot>> {
    let row: Option<DashboardSnapshot> = sqlx::query_as(
        "SELECT id, tenant_id, dashboard_id, rendered_at, payload, email_sent
         FROM dashboard_snapshot
         WHERE dashboard_id = $1 AND tenant_id = $2
         ORDER BY rendered_at DESC LIMIT 1",
    )
    .bind(dashboard_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

// ---------------------------------------------------------------------------
// sqlx::FromRow implementations
// ---------------------------------------------------------------------------

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Dashboard {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let security_mode_str: String = row.try_get("security_mode")?;
        let security_mode =
            SecurityMode::parse(&security_mode_str).unwrap_or(SecurityMode::RunningUser);
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            security_mode,
            fixed_user_id: row.try_get("fixed_user_id")?,
            owner_dashboard: row.try_get("owner_dashboard")?,
            layout: row.try_get("layout")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for DashboardComponent {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ct_str: String = row.try_get("component_type")?;
        let component_type = ComponentType::parse(&ct_str).unwrap_or(ComponentType::Table);
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            dashboard_id: row.try_get("dashboard_id")?,
            component_type,
            report_definition: row.try_get("report_definition")?,
            config: row.try_get("config")?,
            position: row.try_get("position")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for DashboardFilter {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            dashboard_id: row.try_get("dashboard_id")?,
            field: row.try_get("field")?,
            operator: row.try_get("operator")?,
            value: row.try_get("value")?,
            applies_to: row.try_get("applies_to")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for DashboardSnapshot {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            dashboard_id: row.try_get("dashboard_id")?,
            rendered_at: row.try_get("rendered_at")?,
            payload: row.try_get("payload")?,
            email_sent: row.try_get("email_sent")?,
        })
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: set up tables and return a test pool.
    async fn setup() -> PgPool {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://sankasi:sankasi@localhost:5432/sankasi_test".into());
        let pool = PgPool::connect(&url)
            .await
            .expect("connect to test database");
        setup_tables(&pool).await.expect("setup tables");
        // enqueue_refresh writes to platform_job; the test database must
        // have the jobs schema applied or the CRUD paths cannot be tested.
        sankasi_jobs::schema::apply(&pool)
            .await
            .expect("jobs schema");
        pool
    }

    fn test_input(name: &str) -> CreateDashboardInput {
        CreateDashboardInput {
            name: name.to_string(),
            description: Some("test dashboard".to_string()),
            security_mode: SecurityMode::RunningUser,
            fixed_user_id: None,
            owner_dashboard: false,
            layout: serde_json::json!({"cols": 4}),
        }
    }

    /// BL4592: create and retrieve a dashboard within the same tenant.
    #[tokio::test]
    async fn bl4592_create_and_get_dashboard() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let input = test_input("Sales Overview");

        let dash = create_dashboard(&pool, tenant, &input).await.unwrap();
        assert_eq!(dash.name, "Sales Overview");
        assert_eq!(dash.tenant_id, tenant);
        assert_eq!(dash.security_mode, SecurityMode::RunningUser);
        assert!(!dash.owner_dashboard);

        let fetched = get_dashboard(&pool, tenant, dash.id).await.unwrap();
        assert_eq!(fetched.id, dash.id);
        assert_eq!(fetched.name, "Sales Overview");
    }

    /// BL4592: tenant isolation — a dashboard created in tenant A is not visible in tenant B.
    #[tokio::test]
    async fn bl4592_tenant_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let dash = create_dashboard(&pool, tenant_a, &test_input("Tenant A Dash"))
            .await
            .unwrap();

        // Tenant B cannot see it.
        let result = get_dashboard(&pool, tenant_b, dash.id).await;
        assert!(
            result.is_err(),
            "tenant B must not see tenant A's dashboard"
        );

        // List for tenant B is empty.
        let list = list_dashboards(&pool, tenant_b).await.unwrap();
        assert!(list.is_empty(), "tenant B must have no dashboards");
    }

    /// BL4592: fixed_user security mode requires fixed_user_id.
    #[tokio::test]
    async fn bl4592_fixed_user_requires_user_id() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let input = CreateDashboardInput {
            security_mode: SecurityMode::FixedUser,
            fixed_user_id: None,
            ..test_input("Bad Fixed")
        };

        let result = create_dashboard(&pool, tenant, &input).await;
        assert!(
            result.is_err(),
            "fixed_user without fixed_user_id must fail validation"
        );
    }

    /// BL4592: fixed_user security mode succeeds with a valid user id.
    #[tokio::test]
    async fn bl4592_fixed_user_with_valid_user_id() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let fixed_user = Uuid::new_v4();
        let input = CreateDashboardInput {
            security_mode: SecurityMode::FixedUser,
            fixed_user_id: Some(fixed_user),
            ..test_input("Ops Dashboard")
        };

        let dash = create_dashboard(&pool, tenant, &input).await.unwrap();
        assert_eq!(dash.security_mode, SecurityMode::FixedUser);
        assert_eq!(dash.fixed_user_id, Some(fixed_user));
    }

    /// BL4592: add and list components on a dashboard.
    #[tokio::test]
    async fn bl4592_add_and_list_components() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let dash = create_dashboard(&pool, tenant, &test_input("Comp Test"))
            .await
            .unwrap();

        let comp_input = CreateComponentInput {
            component_type: ComponentType::Metric,
            report_definition: serde_json::json!({"object_api": "account", "report_type": "summary"}),
            config: serde_json::json!({"trend": true}),
            position: serde_json::json!({"col": 0, "row": 0, "w": 2, "h": 1}),
        };

        let comp = add_component(&pool, tenant, dash.id, &comp_input)
            .await
            .unwrap();
        assert_eq!(comp.component_type, ComponentType::Metric);
        assert_eq!(comp.dashboard_id, dash.id);

        let comps = list_components(&pool, tenant, dash.id).await.unwrap();
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].id, comp.id);
    }

    /// BL4592: add a filter to a dashboard.
    #[tokio::test]
    async fn bl4592_add_filter() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let dash = create_dashboard(&pool, tenant, &test_input("Filter Test"))
            .await
            .unwrap();

        let filter_input = CreateFilterInput {
            field: "status".to_string(),
            operator: "eq".to_string(),
            value: serde_json::json!("active"),
            applies_to: vec![],
        };

        let filter = add_filter(&pool, tenant, dash.id, &filter_input)
            .await
            .unwrap();
        assert_eq!(filter.field, "status");
        assert_eq!(filter.operator, "eq");
    }

    /// BL4592: enqueue_refresh creates a job for the dashboard.
    #[tokio::test]
    async fn bl4592_enqueue_refresh_creates_job() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let dash = create_dashboard(&pool, tenant, &test_input("Refresh Test"))
            .await
            .unwrap();

        let job_id = enqueue_refresh(&pool, tenant, dash.id).await.unwrap();
        assert_ne!(job_id, Uuid::nil(), "refresh must produce a non-nil job id");
    }

    /// BL4592: store and retrieve a snapshot.
    #[tokio::test]
    async fn bl4592_store_and_get_snapshot() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let dash = create_dashboard(&pool, tenant, &test_input("Snapshot Test"))
            .await
            .unwrap();

        let payload = serde_json::json!({"components": [{"type": "metric", "value": 42}]});
        let snap = store_snapshot(&pool, tenant, dash.id, payload.clone())
            .await
            .unwrap();
        assert_eq!(snap.dashboard_id, dash.id);
        assert!(!snap.email_sent);

        let latest = latest_snapshot(&pool, tenant, dash.id).await.unwrap();
        assert!(latest.is_some());
        assert_eq!(latest.unwrap().id, snap.id);
    }

    /// BL4592: owner_dashboard flag is stored correctly.
    #[tokio::test]
    async fn bl4592_owner_dashboard_flag() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let input = CreateDashboardInput {
            owner_dashboard: true,
            ..test_input("Owner View")
        };

        let dash = create_dashboard(&pool, tenant, &input).await.unwrap();
        assert!(dash.owner_dashboard, "owner_dashboard must be true");
    }

    /// BL4592: delete removes dashboard and cascades to components.
    #[tokio::test]
    async fn bl4592_delete_cascades() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let dash = create_dashboard(&pool, tenant, &test_input("Delete Test"))
            .await
            .unwrap();

        let comp_input = CreateComponentInput {
            component_type: ComponentType::Table,
            report_definition: serde_json::json!({}),
            config: serde_json::json!({}),
            position: serde_json::json!({}),
        };
        add_component(&pool, tenant, dash.id, &comp_input)
            .await
            .unwrap();

        delete_dashboard(&pool, tenant, dash.id).await.unwrap();

        let result = get_dashboard(&pool, tenant, dash.id).await;
        assert!(result.is_err(), "deleted dashboard must not be retrievable");

        let comps = list_components(&pool, tenant, dash.id).await.unwrap();
        assert!(
            comps.is_empty(),
            "components must cascade-delete with dashboard"
        );
    }
}

// ---------------------------------------------------------------------------
// BL4647: COVERAGE M6 — BW Planning and Budgeting (row #324)
// ---------------------------------------------------------------------------

use rust_decimal::Decimal;

/// A budget version representing a planning cycle iteration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetVersion {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub fiscal_year: i32,
    pub version_number: i32,
    pub status: BudgetVersionStatus,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Status of a budget version in the planning lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetVersionStatus {
    Draft,
    Submitted,
    Approved,
    Locked,
    Archived,
}

impl BudgetVersionStatus {
    pub fn can_edit(&self) -> bool {
        matches!(self, Self::Draft)
    }

    pub fn can_submit(&self) -> bool {
        matches!(self, Self::Draft)
    }

    pub fn can_approve(&self) -> bool {
        matches!(self, Self::Submitted)
    }
}

/// A single budget line item within a version.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetLineItem {
    pub id: Uuid,
    pub version_id: Uuid,
    pub cost_center_code: String,
    pub gl_account_code: String,
    pub period: u8,
    pub planned_amount: Decimal,
    pub actual_amount: Decimal,
    pub currency_code: String,
}

/// Compute variance between planned and actual amounts for a budget line.
/// Positive = over budget; negative = under budget. Pure function.
pub fn budget_variance(planned: Decimal, actual: Decimal) -> Decimal {
    actual - planned
}

/// Compute variance percentage. Returns None if planned is zero. Pure function.
pub fn budget_variance_pct(planned: Decimal, actual: Decimal) -> Option<Decimal> {
    if planned == Decimal::ZERO {
        None
    } else {
        Some(((actual - planned) * Decimal::new(100, 0)) / planned)
    }
}

/// Validate a budget line item. Pure function.
pub fn validate_budget_line(line: &BudgetLineItem) -> std::result::Result<(), String> {
    if line.period < 1 || line.period > 12 {
        return Err(format!("period must be 1-12, got {}", line.period));
    }
    if line.cost_center_code.trim().is_empty() {
        return Err("cost center code is required".into());
    }
    if line.gl_account_code.trim().is_empty() {
        return Err("GL account code is required".into());
    }
    if line.currency_code.len() != 3 || !line.currency_code.chars().all(|c| c.is_ascii_uppercase())
    {
        return Err("currency code must be 3 uppercase letters".into());
    }
    Ok(())
}

/// Aggregate total planned amount across all lines. Pure function.
pub fn total_planned(lines: &[BudgetLineItem]) -> Decimal {
    lines.iter().map(|l| l.planned_amount).sum()
}

/// Aggregate total actual amount across all lines. Pure function.
pub fn total_actual(lines: &[BudgetLineItem]) -> Decimal {
    lines.iter().map(|l| l.actual_amount).sum()
}

#[cfg(test)]
mod bl4647_tests {
    use super::*;

    macro_rules! dec {
        ($v:expr) => {
            rust_decimal::Decimal::new($v, 0)
        };
    }

    fn sample_line(period: u8, planned: i64, actual: i64) -> BudgetLineItem {
        BudgetLineItem {
            id: Uuid::new_v4(),
            version_id: Uuid::new_v4(),
            cost_center_code: "CC001".into(),
            gl_account_code: "6000".into(),
            period,
            planned_amount: dec!(planned),
            actual_amount: dec!(actual),
            currency_code: "USD".into(),
        }
    }

    #[test]
    fn bl4647_budget_variance_positive_when_over_budget() {
        assert_eq!(budget_variance(dec!(1000), dec!(1200)), dec!(200));
    }

    #[test]
    fn bl4647_budget_variance_negative_when_under_budget() {
        assert_eq!(budget_variance(dec!(1000), dec!(800)), dec!(-200));
    }

    #[test]
    fn bl4647_budget_variance_pct_computes_correctly() {
        let pct = budget_variance_pct(dec!(1000), dec!(1200)).unwrap();
        assert_eq!(pct, dec!(20));
    }

    #[test]
    fn bl4647_budget_variance_pct_none_when_zero_planned() {
        assert!(budget_variance_pct(dec!(0), dec!(100)).is_none());
    }

    #[test]
    fn bl4647_validate_budget_line_rejects_invalid_period() {
        let mut line = sample_line(13, 100, 100);
        assert!(validate_budget_line(&line).is_err());
        line.period = 0;
        assert!(validate_budget_line(&line).is_err());
    }

    #[test]
    fn bl4647_validate_budget_line_accepts_valid_record() {
        let line = sample_line(6, 5000, 4800);
        assert!(validate_budget_line(&line).is_ok());
    }

    #[test]
    fn bl4647_total_planned_sums_all_lines() {
        let lines = vec![sample_line(1, 1000, 900), sample_line(2, 2000, 1800)];
        assert_eq!(total_planned(&lines), dec!(3000));
    }

    #[test]
    fn bl4647_total_actual_sums_all_lines() {
        let lines = vec![sample_line(1, 1000, 900), sample_line(2, 2000, 1800)];
        assert_eq!(total_actual(&lines), dec!(2700));
    }

    #[test]
    fn bl4647_budget_version_status_transitions() {
        assert!(BudgetVersionStatus::Draft.can_edit());
        assert!(BudgetVersionStatus::Draft.can_submit());
        assert!(!BudgetVersionStatus::Submitted.can_edit());
        assert!(BudgetVersionStatus::Submitted.can_approve());
        assert!(!BudgetVersionStatus::Approved.can_submit());
        assert!(!BudgetVersionStatus::Locked.can_edit());
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 105: dashboards — gauge bounds and scheduled refresh
// ---------------------------------------------------------------------------

/// BL4666 row 105: validate a gauge component's config. A gauge needs min,
/// max and value keys, with min < max and value inside the range.
pub fn validate_gauge_config(config: &serde_json::Value) -> std::result::Result<(), String> {
    let get = |key: &str| -> std::result::Result<f64, String> {
        config
            .get(key)
            .and_then(|v| v.as_f64())
            .ok_or_else(|| format!("gauge config must carry a numeric '{key}'"))
    };
    let min = get("min")?;
    let max = get("max")?;
    let value = get("value")?;
    if min >= max {
        return Err(format!("gauge min {min} must be below max {max}"));
    }
    if value < min || value > max {
        return Err(format!("gauge value {value} is outside [{min}, {max}]"));
    }
    Ok(())
}

/// BL4666 row 105: compute the fill fraction of a gauge, clamped to 0..=1.
pub fn gauge_fill_fraction(value: f64, min: f64, max: f64) -> f64 {
    if max <= min {
        return 0.0;
    }
    ((value - min) / (max - min)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod bl4666_tests {
    use super::*;

    #[test]
    fn bl4666_gauge_config_accepts_a_valid_range() {
        let config = serde_json::json!({"min": 0, "max": 100, "value": 42});
        assert!(validate_gauge_config(&config).is_ok());
    }

    #[test]
    fn bl4666_gauge_config_rejects_missing_or_reversed_bounds() {
        assert!(validate_gauge_config(&serde_json::json!({"max": 100, "value": 1})).is_err());
        assert!(
            validate_gauge_config(&serde_json::json!({"min": 5, "max": 5, "value": 1})).is_err()
        );
        assert!(
            validate_gauge_config(&serde_json::json!({"min": 10, "max": 0, "value": 1})).is_err()
        );
    }

    #[test]
    fn bl4666_gauge_config_rejects_value_outside_range() {
        let config = serde_json::json!({"min": 0, "max": 10, "value": 11});
        let err = validate_gauge_config(&config).unwrap_err();
        assert!(err.contains("outside"), "{err}");
    }

    #[test]
    fn bl4666_gauge_fill_fraction_clamps() {
        assert!((gauge_fill_fraction(50.0, 0.0, 100.0) - 0.5).abs() < 1e-9);
        assert_eq!(gauge_fill_fraction(-5.0, 0.0, 100.0), 0.0);
        assert_eq!(gauge_fill_fraction(150.0, 0.0, 100.0), 1.0);
        assert_eq!(gauge_fill_fraction(1.0, 5.0, 5.0), 0.0);
    }
}

// ===========================================================================
// BL4680 COVERAGE rows 109 and 322: embedded analytics (embed tokens /
// embed payloads) and SAC-style stories (pages, widgets, bindings).
// ===========================================================================

// ---------------------------------------------------------------------------
// Row 109: Embedded analytics (in-app dashboards)
// ---------------------------------------------------------------------------

/// Who an embed token is scoped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedScope {
    /// Embed visible to a single external account.
    Account,
    /// Embed visible to anyone holding the token within a tenant.
    Tenant,
}

impl EmbedScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Tenant => "tenant",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "account" => Some(Self::Account),
            "tenant" => Some(Self::Tenant),
            _ => None,
        }
    }
}

/// An embed token granting external access to one dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbedToken {
    pub tenant_id: Uuid,
    pub dashboard_id: Uuid,
    /// Opaque token value handed to the embedding application.
    pub token: String,
    pub scope: EmbedScope,
    /// For `Account` scope, the external account the token belongs to.
    pub external_account_id: Option<String>,
    /// Filters the host application may pin on the embed.
    pub allowed_filters: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// The payload an embedding application uses to render an embedded
/// dashboard: dashboard id, pinned filters, theme and token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbedPayload {
    pub dashboard_id: Uuid,
    pub token: String,
    pub theme: String,
    pub filters: serde_json::Map<String, serde_json::Value>,
    pub scope: EmbedScope,
}

/// BL4680 row 109: build the embed payload for a dashboard embed token,
/// validating that the token is non-empty, every pinned filter is in the
/// token's `allowed_filters` list, and the token has not expired.
pub fn build_embed_payload(
    dashboard_id: Uuid,
    token: &EmbedToken,
    theme: &str,
    filters: &serde_json::Map<String, serde_json::Value>,
    now: DateTime<Utc>,
) -> std::result::Result<EmbedPayload, String> {
    if token.token.trim().is_empty() {
        return Err("embed token value must not be empty".into());
    }
    if token.dashboard_id != dashboard_id {
        return Err(format!(
            "token is for dashboard {} not {}",
            token.dashboard_id, dashboard_id
        ));
    }
    if token.scope == EmbedScope::Account && token.external_account_id.is_none() {
        return Err("account-scoped embed token requires external_account_id".into());
    }
    if let Some(exp) = token.expires_at {
        if now >= exp {
            return Err("embed token has expired".into());
        }
    }
    for name in filters.keys() {
        if !token.allowed_filters.contains(name) {
            return Err(format!("filter '{}' is not allowed for this embed", name));
        }
    }
    let theme = if theme.trim().is_empty() {
        "light"
    } else {
        theme
    };
    Ok(EmbedPayload {
        dashboard_id,
        token: token.token.clone(),
        theme: theme.to_string(),
        filters: filters.clone(),
        scope: token.scope,
    })
}

// ---------------------------------------------------------------------------
// Row 322: SAC stories and dashboards
// ---------------------------------------------------------------------------

/// A widget on a story page, bound to a dashboard component or static text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryWidget {
    pub id: Uuid,
    /// Widget kind: chart, metric, table, text, image.
    pub kind: String,
    /// Dashboard component binding (widget kind text/image may omit it).
    pub dashboard_component_id: Option<Uuid>,
    /// For text widgets the literal content.
    pub content: Option<String>,
}

/// One page of a story.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryPage {
    pub id: Uuid,
    pub title: String,
    pub widgets: Vec<StoryWidget>,
}

/// A SAC-style story: a sequence of pages of bound widgets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Story {
    pub tenant_id: Uuid,
    pub name: String,
    pub pages: Vec<StoryPage>,
}

/// BL4680 row 322: validate a story. A story needs a non-empty name, at
/// least one page with a title, every widget a known kind, and data widgets
/// (chart/metric/table) bound to a dashboard component.
pub fn validate_story(story: &Story) -> std::result::Result<(), String> {
    if story.name.trim().is_empty() {
        return Err("story name must not be empty".into());
    }
    if story.pages.is_empty() {
        return Err("story needs at least one page".into());
    }
    const DATA_KINDS: [&str; 3] = ["chart", "metric", "table"];
    let mut widget_ids: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    for page in &story.pages {
        if page.title.trim().is_empty() {
            return Err(format!("page {} needs a title", page.id));
        }
        for w in &page.widgets {
            if !matches!(
                w.kind.as_str(),
                "chart" | "metric" | "table" | "text" | "image"
            ) {
                return Err(format!("widget {} has unknown kind '{}'", w.id, w.kind));
            }
            if DATA_KINDS.contains(&w.kind.as_str()) && w.dashboard_component_id.is_none() {
                return Err(format!(
                    "data widget {} ({}) must bind a dashboard component",
                    w.id, w.kind
                ));
            }
            if w.kind == "text" && w.content.as_deref().unwrap_or("").trim().is_empty() {
                return Err(format!("text widget {} must carry non-empty content", w.id));
            }
            if !widget_ids.insert(w.id) {
                return Err(format!("duplicate widget id {}", w.id));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod bl4680_tests {
    use super::*;

    // ---- Row 109: embedded analytics --------------------------------------

    use serde_json::Map as JsonMap;

    fn embed_token() -> EmbedToken {
        EmbedToken {
            tenant_id: Uuid::new_v4(),
            dashboard_id: Uuid::new_v4(),
            token: "tok-abc123".into(),
            scope: EmbedScope::Account,
            external_account_id: Some("acct-42".into()),
            allowed_filters: vec!["region".into(), "period".into()],
            expires_at: None,
        }
    }

    #[test]
    fn bl4680_embed_payload_builds_with_allowed_filters() {
        let tok = embed_token();
        let mut filters = JsonMap::new();
        filters.insert("region".into(), serde_json::json!("EMEA"));
        let payload =
            build_embed_payload(tok.dashboard_id, &tok, "dark", &filters, Utc::now()).unwrap();
        assert_eq!(payload.theme, "dark");
        assert_eq!(payload.scope, EmbedScope::Account);
        assert_eq!(
            payload.filters.get("region"),
            Some(&serde_json::json!("EMEA"))
        );
        assert_eq!(payload.token, "tok-abc123");
    }

    #[test]
    fn bl4680_embed_payload_rejects_disallowed_filter_and_expired_token() {
        let mut tok = embed_token();
        let mut filters = JsonMap::new();
        filters.insert("user_id".into(), serde_json::json!(7));
        assert!(
            build_embed_payload(tok.dashboard_id, &tok, "light", &filters, Utc::now())
                .unwrap_err()
                .contains("not allowed")
        );
        tok.expires_at = Some(Utc::now() - chrono::Duration::hours(1));
        let empty = JsonMap::new();
        assert!(
            build_embed_payload(tok.dashboard_id, &tok, "light", &empty, Utc::now())
                .unwrap_err()
                .contains("expired")
        );
    }

    #[test]
    fn bl4680_embed_payload_rejects_empty_token_wrong_dashboard_account_scope() {
        let mut tok = embed_token();
        tok.token = "  ".into();
        let empty = JsonMap::new();
        assert!(
            build_embed_payload(tok.dashboard_id, &tok, "light", &empty, Utc::now())
                .unwrap_err()
                .contains("empty")
        );
        tok.token = "t".into();
        let other = Uuid::new_v4();
        assert!(
            build_embed_payload(other, &tok, "light", &empty, Utc::now())
                .unwrap_err()
                .contains("token is for dashboard")
        );
        tok.external_account_id = None;
        assert!(
            build_embed_payload(tok.dashboard_id, &tok, "light", &empty, Utc::now())
                .unwrap_err()
                .contains("external_account_id")
        );
    }

    #[test]
    fn bl4680_embed_payload_defaults_theme_and_tenant_scope_needs_no_account() {
        let mut tok = embed_token();
        tok.scope = EmbedScope::Tenant;
        tok.external_account_id = None;
        let payload =
            build_embed_payload(tok.dashboard_id, &tok, "  ", &JsonMap::new(), Utc::now()).unwrap();
        assert_eq!(payload.theme, "light");
        assert_eq!(payload.scope, EmbedScope::Tenant);
    }

    // ---- Row 322: stories --------------------------------------------------

    fn widget(kind: &str, bound: bool) -> StoryWidget {
        StoryWidget {
            id: Uuid::new_v4(),
            kind: kind.into(),
            dashboard_component_id: if bound { Some(Uuid::new_v4()) } else { None },
            content: if kind == "text" {
                Some("hello".into())
            } else {
                None
            },
        }
    }

    fn sample_story() -> Story {
        Story {
            tenant_id: Uuid::new_v4(),
            name: "Q3 review".into(),
            pages: vec![
                StoryPage {
                    id: Uuid::new_v4(),
                    title: "Overview".into(),
                    widgets: vec![widget("chart", true), widget("text", false)],
                },
                StoryPage {
                    id: Uuid::new_v4(),
                    title: "Detail".into(),
                    widgets: vec![widget("table", true), widget("image", false)],
                },
            ],
        }
    }

    #[test]
    fn bl4680_story_validates_a_well_formed_story() {
        let story = sample_story();
        assert!(validate_story(&story).is_ok());
        assert_eq!(story.pages.len(), 2);
        assert_eq!(story.tenant_id, story.tenant_id);
    }

    #[test]
    fn bl4680_story_rejects_empty_name_and_no_pages() {
        let mut story = sample_story();
        story.name = "  ".into();
        assert!(validate_story(&story).unwrap_err().contains("name"));
        story.name = "ok".into();
        story.pages.clear();
        assert!(validate_story(&story).unwrap_err().contains("page"));
    }

    #[test]
    fn bl4680_story_data_widget_must_bind_a_component() {
        let mut story = sample_story();
        story.pages[0].widgets[0].dashboard_component_id = None;
        let err = validate_story(&story).unwrap_err();
        assert!(err.contains("must bind"), "{err}");
    }

    #[test]
    fn bl4680_story_rejects_unknown_kind_empty_text_and_duplicate_ids() {
        let mut story = sample_story();
        story.pages[0].widgets[0].kind = "sparkline".into();
        assert!(validate_story(&story).unwrap_err().contains("unknown kind"));

        let mut story = sample_story();
        story.pages[0].widgets[1].content = Some("   ".into());
        assert!(validate_story(&story).unwrap_err().contains("content"));

        let mut story = sample_story();
        let wid = story.pages[0].widgets[0].id;
        story.pages[1].widgets[0].id = wid;
        assert!(validate_story(&story)
            .unwrap_err()
            .contains("duplicate widget"));
    }
}

pub mod bl4671_data_cloud;

pub use bl4671_data_cloud::*;
