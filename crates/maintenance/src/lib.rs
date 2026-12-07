//! BL4597: SAP PM/EAM equivalent — equipment, functional locations,
//! maintenance plans, notifications, work orders with parts and labour costs.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum MaintenanceError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidState(String),
}

pub type Result<T> = std::result::Result<T, MaintenanceError>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentStatus {
    Operational,
    UnderMaintenance,
    Decommissioned,
}

impl EquipmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Operational => "operational",
            Self::UnderMaintenance => "under_maintenance",
            Self::Decommissioned => "decommissioned",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "operational" => Some(Self::Operational),
            "under_maintenance" => Some(Self::UnderMaintenance),
            "decommissioned" => Some(Self::Decommissioned),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanType {
    TimeBased,
    CounterBased,
}

impl PlanType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TimeBased => "time_based",
            Self::CounterBased => "counter_based",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "time_based" => Some(Self::TimeBased),
            "counter_based" => Some(Self::CounterBased),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationType {
    Breakdown,
    Malfunction,
    Request,
    Inspection,
}

impl NotificationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Breakdown => "breakdown",
            Self::Malfunction => "malfunction",
            Self::Request => "request",
            Self::Inspection => "inspection",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "breakdown" => Some(Self::Breakdown),
            "malfunction" => Some(Self::Malfunction),
            "request" => Some(Self::Request),
            "inspection" => Some(Self::Inspection),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    Medium,
    High,
    Critical,
}

impl Priority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStatus {
    Open,
    InProgress,
    ConvertedToWo,
    Closed,
}

impl NotificationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InProgress => "in_progress",
            Self::ConvertedToWo => "converted_to_wo",
            Self::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "in_progress" => Some(Self::InProgress),
            "converted_to_wo" => Some(Self::ConvertedToWo),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkOrderType {
    Corrective,
    Preventive,
    Predictive,
}

impl WorkOrderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Corrective => "corrective",
            Self::Preventive => "preventive",
            Self::Predictive => "predictive",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "corrective" => Some(Self::Corrective),
            "preventive" => Some(Self::Preventive),
            "predictive" => Some(Self::Predictive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkOrderStatus {
    Created,
    Released,
    InProgress,
    Completed,
    TechnicallyComplete,
    Closed,
    Cancelled,
}

impl WorkOrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Released => "released",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::TechnicallyComplete => "technically_complete",
            Self::Closed => "closed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "created" => Some(Self::Created),
            "released" => Some(Self::Released),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "technically_complete" => Some(Self::TechnicallyComplete),
            "closed" => Some(Self::Closed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Returns true if the transition from `self` to `target` is valid.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Created, Self::Released)
                | (Self::Released, Self::InProgress)
                | (Self::InProgress, Self::Completed)
                | (Self::Completed, Self::TechnicallyComplete)
                | (Self::TechnicallyComplete, Self::Closed)
                | (Self::Created, Self::Cancelled)
                | (Self::Released, Self::Cancelled)
                | (Self::InProgress, Self::Cancelled)
                | (Self::Completed, Self::Cancelled)
                | (Self::TechnicallyComplete, Self::Cancelled)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEventType {
    Installed,
    StatusChange,
    CounterReading,
    NotificationCreated,
    WorkOrderStarted,
    WorkOrderCompleted,
    PartsIssued,
    CostPosted,
    Decommissioned,
}

impl HistoryEventType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::StatusChange => "status_change",
            Self::CounterReading => "counter_reading",
            Self::NotificationCreated => "notification_created",
            Self::WorkOrderStarted => "work_order_started",
            Self::WorkOrderCompleted => "work_order_completed",
            Self::PartsIssued => "parts_issued",
            Self::CostPosted => "cost_posted",
            Self::Decommissioned => "decommissioned",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "installed" => Some(Self::Installed),
            "status_change" => Some(Self::StatusChange),
            "counter_reading" => Some(Self::CounterReading),
            "notification_created" => Some(Self::NotificationCreated),
            "work_order_started" => Some(Self::WorkOrderStarted),
            "work_order_completed" => Some(Self::WorkOrderCompleted),
            "parts_issued" => Some(Self::PartsIssued),
            "cost_posted" => Some(Self::CostPosted),
            "decommissioned" => Some(Self::Decommissioned),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionalLocation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub location_code: String,
    pub description: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFunctionalLocationInput {
    pub location_code: String,
    pub description: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Equipment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub equipment_number: String,
    pub description: String,
    pub functional_location_id: Option<Uuid>,
    pub manufacturer: Option<String>,
    pub model_number: Option<String>,
    pub serial_number: Option<String>,
    pub installation_date: Option<NaiveDate>,
    pub warranty_end_date: Option<NaiveDate>,
    pub status: EquipmentStatus,
    pub counter_value: Decimal,
    pub counter_unit: String,
    pub last_counter_read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEquipmentInput {
    pub equipment_number: String,
    pub description: String,
    pub functional_location_id: Option<Uuid>,
    pub manufacturer: Option<String>,
    pub model_number: Option<String>,
    pub serial_number: Option<String>,
    pub installation_date: Option<NaiveDate>,
    pub counter_unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenancePlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub equipment_id: Uuid,
    pub name: String,
    pub plan_type: PlanType,
    pub cycle_value: Decimal,
    pub cycle_unit: String,
    pub last_scheduled_at: Option<DateTime<Utc>>,
    pub next_due_at: Option<DateTime<Utc>>,
    pub next_due_counter: Option<Decimal>,
    pub work_order_template: serde_json::Value,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMaintenancePlanInput {
    pub equipment_id: Uuid,
    pub name: String,
    pub plan_type: PlanType,
    pub cycle_value: Decimal,
    pub cycle_unit: String,
    pub next_due_at: Option<DateTime<Utc>>,
    pub next_due_counter: Option<Decimal>,
    pub work_order_template: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub notification_number: String,
    pub equipment_id: Uuid,
    pub notification_type: NotificationType,
    pub priority: Priority,
    pub description: String,
    pub reported_by: Option<Uuid>,
    pub reported_at: DateTime<Utc>,
    pub status: NotificationStatus,
    pub work_order_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateNotificationInput {
    pub equipment_id: Uuid,
    pub notification_type: NotificationType,
    pub priority: Priority,
    pub description: String,
    pub reported_by: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_number: String,
    pub equipment_id: Uuid,
    pub notification_id: Option<Uuid>,
    pub maintenance_plan_id: Option<Uuid>,
    pub order_type: WorkOrderType,
    pub priority: Priority,
    pub description: String,
    pub status: WorkOrderStatus,
    pub assigned_to: Option<Uuid>,
    pub planned_start: Option<DateTime<Utc>>,
    pub planned_end: Option<DateTime<Utc>>,
    pub actual_start: Option<DateTime<Utc>>,
    pub actual_end: Option<DateTime<Utc>>,
    pub estimated_labour_hours: Option<Decimal>,
    pub actual_labour_hours: Option<Decimal>,
    pub labour_cost_rate: Option<Decimal>,
    pub total_parts_cost: Decimal,
    pub total_labour_cost: Decimal,
    pub ledger_posted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWorkOrderInput {
    pub equipment_id: Uuid,
    pub notification_id: Option<Uuid>,
    pub maintenance_plan_id: Option<Uuid>,
    pub order_type: WorkOrderType,
    pub priority: Priority,
    pub description: String,
    pub estimated_labour_hours: Option<Decimal>,
    pub labour_cost_rate: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrderPart {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub item_id: Uuid,
    pub quantity_required: Decimal,
    pub quantity_issued: Decimal,
    pub unit_cost: Decimal,
    pub issued_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddWorkOrderPartInput {
    pub item_id: Uuid,
    pub quantity_required: Decimal,
    pub unit_cost: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentHistory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub equipment_id: Uuid,
    pub event_type: HistoryEventType,
    pub reference_id: Option<Uuid>,
    pub description: String,
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// SQL schema
// ---------------------------------------------------------------------------

pub const CREATE_MAINTENANCE_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS pm_functional_locations (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    location_code   TEXT        NOT NULL,
    description     TEXT        NOT NULL DEFAULT '',
    parent_id       UUID        REFERENCES pm_functional_locations(id),
    sort_order      INTEGER     NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_pm_floc_tenant ON pm_functional_locations (tenant_id);

CREATE TABLE IF NOT EXISTS pm_equipment (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID        NOT NULL,
    equipment_number        TEXT        NOT NULL,
    description             TEXT        NOT NULL DEFAULT '',
    functional_location_id  UUID        REFERENCES pm_functional_locations(id),
    manufacturer            TEXT,
    model_number            TEXT,
    serial_number           TEXT,
    installation_date       DATE,
    warranty_end_date       DATE,
    status                  TEXT        NOT NULL DEFAULT 'operational',
    counter_value           NUMERIC(18,6) NOT NULL DEFAULT 0,
    counter_unit            TEXT        NOT NULL DEFAULT 'hours',
    last_counter_read_at    TIMESTAMPTZ,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, equipment_number)
);

CREATE INDEX IF NOT EXISTS idx_pm_equip_tenant ON pm_equipment (tenant_id);

CREATE TABLE IF NOT EXISTS pm_maintenance_plans (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID        NOT NULL,
    equipment_id            UUID        NOT NULL REFERENCES pm_equipment(id),
    name                    TEXT        NOT NULL,
    plan_type               TEXT        NOT NULL,
    cycle_value             NUMERIC(18,6) NOT NULL,
    cycle_unit              TEXT        NOT NULL,
    last_scheduled_at       TIMESTAMPTZ,
    next_due_at             TIMESTAMPTZ,
    next_due_counter        NUMERIC(18,6),
    work_order_template     JSONB       NOT NULL DEFAULT '{}',
    is_active               BOOLEAN     NOT NULL DEFAULT TRUE,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_pm_plan_tenant ON pm_maintenance_plans (tenant_id, equipment_id);

CREATE TABLE IF NOT EXISTS pm_notifications (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID        NOT NULL,
    notification_number TEXT        NOT NULL,
    equipment_id        UUID        NOT NULL REFERENCES pm_equipment(id),
    notification_type   TEXT        NOT NULL,
    priority            TEXT        NOT NULL,
    description         TEXT        NOT NULL DEFAULT '',
    reported_by         UUID,
    reported_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    status              TEXT        NOT NULL DEFAULT 'open',
    work_order_id       UUID,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, notification_number)
);

CREATE INDEX IF NOT EXISTS idx_pm_notif_tenant ON pm_notifications (tenant_id, status);

CREATE TABLE IF NOT EXISTS pm_work_orders (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID        NOT NULL,
    order_number            TEXT        NOT NULL,
    equipment_id            UUID        NOT NULL REFERENCES pm_equipment(id),
    notification_id         UUID        REFERENCES pm_notifications(id),
    maintenance_plan_id     UUID        REFERENCES pm_maintenance_plans(id),
    order_type              TEXT        NOT NULL,
    priority                TEXT        NOT NULL,
    description             TEXT        NOT NULL DEFAULT '',
    status                  TEXT        NOT NULL DEFAULT 'created',
    assigned_to             UUID,
    planned_start           TIMESTAMPTZ,
    planned_end             TIMESTAMPTZ,
    actual_start            TIMESTAMPTZ,
    actual_end              TIMESTAMPTZ,
    estimated_labour_hours  NUMERIC(10,2),
    actual_labour_hours     NUMERIC(10,2),
    labour_cost_rate        NUMERIC(12,2),
    total_parts_cost        NUMERIC(12,2) NOT NULL DEFAULT 0,
    total_labour_cost       NUMERIC(12,2) NOT NULL DEFAULT 0,
    ledger_posted           BOOLEAN     NOT NULL DEFAULT FALSE,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, order_number)
);

CREATE INDEX IF NOT EXISTS idx_pm_wo_tenant ON pm_work_orders (tenant_id, status);

CREATE TABLE IF NOT EXISTS pm_work_order_parts (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    work_order_id       UUID        NOT NULL REFERENCES pm_work_orders(id) ON DELETE CASCADE,
    item_id             UUID        NOT NULL,
    quantity_required   NUMERIC(18,6) NOT NULL,
    quantity_issued     NUMERIC(18,6) NOT NULL DEFAULT 0,
    unit_cost           NUMERIC(12,4) NOT NULL DEFAULT 0,
    issued_at           TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_pm_wo_part_wo ON pm_work_order_parts (work_order_id);

CREATE TABLE IF NOT EXISTS pm_equipment_history (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    equipment_id    UUID        NOT NULL REFERENCES pm_equipment(id),
    event_type      TEXT        NOT NULL,
    reference_id    UUID,
    description     TEXT        NOT NULL DEFAULT '',
    metadata        JSONB       NOT NULL DEFAULT '{}',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_pm_hist_equip ON pm_equipment_history (tenant_id, equipment_id, created_at);
"#;

pub async fn setup_tables(pool: &PgPool) -> Result<()> {
    for stmt in CREATE_MAINTENANCE_TABLES_SQL.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            sqlx::query(trimmed).execute(pool).await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Functional Locations CRUD
// ---------------------------------------------------------------------------

pub async fn create_functional_location(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateFunctionalLocationInput,
) -> Result<FunctionalLocation> {
    if input.location_code.trim().is_empty() {
        return Err(MaintenanceError::Validation(
            "location_code must not be empty".into(),
        ));
    }
    let row: FunctionalLocation = sqlx::query_as(
        "INSERT INTO pm_functional_locations (tenant_id, location_code, description, parent_id, sort_order)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, tenant_id, location_code, description, parent_id, sort_order, created_at",
    )
    .bind(tenant_id)
    .bind(&input.location_code)
    .bind(&input.description)
    .bind(input.parent_id)
    .bind(input.sort_order)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_functional_locations(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<Vec<FunctionalLocation>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, location_code, description, parent_id, sort_order, created_at
         FROM pm_functional_locations WHERE tenant_id = $1 ORDER BY sort_order, location_code",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Equipment CRUD
// ---------------------------------------------------------------------------

pub async fn create_equipment(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateEquipmentInput,
) -> Result<Equipment> {
    if input.equipment_number.trim().is_empty() {
        return Err(MaintenanceError::Validation(
            "equipment_number must not be empty".into(),
        ));
    }
    let row: Equipment = sqlx::query_as(
        "INSERT INTO pm_equipment (tenant_id, equipment_number, description, functional_location_id,
          manufacturer, model_number, serial_number, installation_date, counter_unit)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, tenant_id, equipment_number, description, functional_location_id,
           manufacturer, model_number, serial_number, installation_date, warranty_end_date,
           status, counter_value, counter_unit, last_counter_read_at, created_at, updated_at",
    )
    .bind(tenant_id)
    .bind(&input.equipment_number)
    .bind(&input.description)
    .bind(input.functional_location_id)
    .bind(&input.manufacturer)
    .bind(&input.model_number)
    .bind(&input.serial_number)
    .bind(input.installation_date)
    .bind(&input.counter_unit)
    .fetch_one(pool)
    .await?;

    // Record installation history
    add_history(
        pool,
        tenant_id,
        row.id,
        HistoryEventType::Installed,
        Some(row.id),
        &format!("Equipment {} installed", row.equipment_number),
        serde_json::json!({}),
    )
    .await?;

    Ok(row)
}

pub async fn get_equipment(
    pool: &PgPool,
    tenant_id: Uuid,
    equipment_id: Uuid,
) -> Result<Equipment> {
    let row: Option<Equipment> = sqlx::query_as(
        "SELECT id, tenant_id, equipment_number, description, functional_location_id,
           manufacturer, model_number, serial_number, installation_date, warranty_end_date,
           status, counter_value, counter_unit, last_counter_read_at, created_at, updated_at
         FROM pm_equipment WHERE id = $1 AND tenant_id = $2",
    )
    .bind(equipment_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    row.ok_or_else(|| MaintenanceError::NotFound(format!("equipment {}", equipment_id)))
}

pub async fn record_counter_reading(
    pool: &PgPool,
    tenant_id: Uuid,
    equipment_id: Uuid,
    new_value: Decimal,
) -> Result<Equipment> {
    let equip = get_equipment(pool, tenant_id, equipment_id).await?;
    if new_value < equip.counter_value {
        return Err(MaintenanceError::Validation(
            "counter value cannot decrease".into(),
        ));
    }
    let row: Equipment = sqlx::query_as(
        "UPDATE pm_equipment SET counter_value = $3, last_counter_read_at = now(), updated_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, equipment_number, description, functional_location_id,
           manufacturer, model_number, serial_number, installation_date, warranty_end_date,
           status, counter_value, counter_unit, last_counter_read_at, created_at, updated_at",
    )
    .bind(equipment_id)
    .bind(tenant_id)
    .bind(new_value)
    .fetch_one(pool)
    .await?;

    add_history(
        pool,
        tenant_id,
        equipment_id,
        HistoryEventType::CounterReading,
        None,
        &format!("Counter reading: {} {}", new_value, row.counter_unit),
        serde_json::json!({"value": new_value.to_string(), "unit": row.counter_unit}),
    )
    .await?;

    Ok(row)
}

// ---------------------------------------------------------------------------
// Maintenance Plans
// ---------------------------------------------------------------------------

pub async fn create_maintenance_plan(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateMaintenancePlanInput,
) -> Result<MaintenancePlan> {
    if input.name.trim().is_empty() {
        return Err(MaintenanceError::Validation(
            "name must not be empty".into(),
        ));
    }
    if input.cycle_value <= Decimal::ZERO {
        return Err(MaintenanceError::Validation(
            "cycle_value must be positive".into(),
        ));
    }
    let row: MaintenancePlan = sqlx::query_as(
        "INSERT INTO pm_maintenance_plans (tenant_id, equipment_id, name, plan_type, cycle_value,
          cycle_unit, next_due_at, next_due_counter, work_order_template)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, tenant_id, equipment_id, name, plan_type, cycle_value, cycle_unit,
           last_scheduled_at, next_due_at, next_due_counter, work_order_template, is_active, created_at",
    )
    .bind(tenant_id)
    .bind(input.equipment_id)
    .bind(&input.name)
    .bind(input.plan_type.as_str())
    .bind(input.cycle_value)
    .bind(&input.cycle_unit)
    .bind(input.next_due_at)
    .bind(input.next_due_counter)
    .bind(&input.work_order_template)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn deactivate_maintenance_plan(
    pool: &PgPool,
    tenant_id: Uuid,
    plan_id: Uuid,
) -> Result<()> {
    let result = sqlx::query(
        "UPDATE pm_maintenance_plans SET is_active = FALSE WHERE id = $1 AND tenant_id = $2",
    )
    .bind(plan_id)
    .bind(tenant_id)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(MaintenanceError::NotFound(format!(
            "maintenance plan {}",
            plan_id
        )));
    }
    Ok(())
}

pub async fn list_maintenance_plans(
    pool: &PgPool,
    tenant_id: Uuid,
    equipment_id: Uuid,
) -> Result<Vec<MaintenancePlan>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, equipment_id, name, plan_type, cycle_value, cycle_unit,
           last_scheduled_at, next_due_at, next_due_counter, work_order_template, is_active, created_at
         FROM pm_maintenance_plans
         WHERE tenant_id = $1 AND equipment_id = $2
         ORDER BY name",
    )
    .bind(tenant_id)
    .bind(equipment_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

pub async fn create_notification(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateNotificationInput,
) -> Result<Notification> {
    if input.description.trim().is_empty() {
        return Err(MaintenanceError::Validation(
            "description must not be empty".into(),
        ));
    }
    let notif_number = format!("NTF-{}", Utc::now().format("%Y%m%d-%H%M%S"));
    let row: Notification = sqlx::query_as(
        "INSERT INTO pm_notifications (tenant_id, notification_number, equipment_id,
          notification_type, priority, description, reported_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, tenant_id, notification_number, equipment_id, notification_type,
           priority, description, reported_by, reported_at, status, work_order_id, created_at",
    )
    .bind(tenant_id)
    .bind(&notif_number)
    .bind(input.equipment_id)
    .bind(input.notification_type.as_str())
    .bind(input.priority.as_str())
    .bind(&input.description)
    .bind(input.reported_by)
    .fetch_one(pool)
    .await?;

    add_history(
        pool,
        tenant_id,
        input.equipment_id,
        HistoryEventType::NotificationCreated,
        Some(row.id),
        &format!(
            "Notification {} created: {}",
            notif_number, input.description
        ),
        serde_json::json!({"type": input.notification_type.as_str()}),
    )
    .await?;

    Ok(row)
}

pub async fn convert_notification_to_work_order(
    pool: &PgPool,
    tenant_id: Uuid,
    notification_id: Uuid,
    wo_input: &CreateWorkOrderInput,
) -> Result<(Notification, WorkOrder)> {
    let notif: Notification = sqlx::query_as(
        "SELECT id, tenant_id, notification_number, equipment_id, notification_type,
           priority, description, reported_by, reported_at, status, work_order_id, created_at
         FROM pm_notifications WHERE id = $1 AND tenant_id = $2",
    )
    .bind(notification_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| MaintenanceError::NotFound(format!("notification {}", notification_id)))?;

    if notif.status != NotificationStatus::Open {
        return Err(MaintenanceError::InvalidState(
            "only open notifications can be converted".into(),
        ));
    }

    let wo = create_work_order(pool, tenant_id, wo_input).await?;

    sqlx::query(
        "UPDATE pm_notifications SET status = 'converted_to_wo', work_order_id = $3
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(notification_id)
    .bind(tenant_id)
    .bind(wo.id)
    .execute(pool)
    .await?;

    let updated_notif: Notification = sqlx::query_as(
        "SELECT id, tenant_id, notification_number, equipment_id, notification_type,
           priority, description, reported_by, reported_at, status, work_order_id, created_at
         FROM pm_notifications WHERE id = $1 AND tenant_id = $2",
    )
    .bind(notification_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;

    Ok((updated_notif, wo))
}

// ---------------------------------------------------------------------------
// Work Orders
// ---------------------------------------------------------------------------

pub async fn create_work_order(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateWorkOrderInput,
) -> Result<WorkOrder> {
    let order_number = format!("WO-{}", Utc::now().format("%Y%m%d-%H%M%S"));
    let row: WorkOrder = sqlx::query_as(
        "INSERT INTO pm_work_orders (tenant_id, order_number, equipment_id, notification_id,
          maintenance_plan_id, order_type, priority, description,
          estimated_labour_hours, labour_cost_rate)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         RETURNING id, tenant_id, order_number, equipment_id, notification_id,
           maintenance_plan_id, order_type, priority, description, status,
           assigned_to, planned_start, planned_end, actual_start, actual_end,
           estimated_labour_hours, actual_labour_hours, labour_cost_rate,
           total_parts_cost, total_labour_cost, ledger_posted, created_at, updated_at",
    )
    .bind(tenant_id)
    .bind(&order_number)
    .bind(input.equipment_id)
    .bind(input.notification_id)
    .bind(input.maintenance_plan_id)
    .bind(input.order_type.as_str())
    .bind(input.priority.as_str())
    .bind(&input.description)
    .bind(input.estimated_labour_hours)
    .bind(input.labour_cost_rate)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_work_order(pool: &PgPool, tenant_id: Uuid, wo_id: Uuid) -> Result<WorkOrder> {
    let row: Option<WorkOrder> = sqlx::query_as(
        "SELECT id, tenant_id, order_number, equipment_id, notification_id,
           maintenance_plan_id, order_type, priority, description, status,
           assigned_to, planned_start, planned_end, actual_start, actual_end,
           estimated_labour_hours, actual_labour_hours, labour_cost_rate,
           total_parts_cost, total_labour_cost, ledger_posted, created_at, updated_at
         FROM pm_work_orders WHERE id = $1 AND tenant_id = $2",
    )
    .bind(wo_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    row.ok_or_else(|| MaintenanceError::NotFound(format!("work order {}", wo_id)))
}

pub async fn transition_work_order(
    pool: &PgPool,
    tenant_id: Uuid,
    wo_id: Uuid,
    target_status: WorkOrderStatus,
) -> Result<WorkOrder> {
    let wo = get_work_order(pool, tenant_id, wo_id).await?;
    if !wo.status.can_transition_to(target_status) {
        return Err(MaintenanceError::InvalidState(format!(
            "cannot transition from {:?} to {:?}",
            wo.status, target_status
        )));
    }

    let (actual_start, actual_end) = match target_status {
        WorkOrderStatus::InProgress => (Some(Utc::now()), None),
        WorkOrderStatus::Completed => (None, Some(Utc::now())),
        _ => (None, None),
    };

    let mut query = String::from("UPDATE pm_work_orders SET status = $3, updated_at = now()");
    if actual_start.is_some() {
        query.push_str(", actual_start = $4");
    }
    if actual_end.is_some() {
        query.push_str(", actual_end = $5");
    }
    query.push_str(
        " WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, order_number, equipment_id, notification_id,
           maintenance_plan_id, order_type, priority, description, status,
           assigned_to, planned_start, planned_end, actual_start, actual_end,
           estimated_labour_hours, actual_labour_hours, labour_cost_rate,
           total_parts_cost, total_labour_cost, ledger_posted, created_at, updated_at",
    );

    let row: WorkOrder = sqlx::query_as(&query)
        .bind(wo_id)
        .bind(tenant_id)
        .bind(target_status.as_str())
        .bind(actual_start)
        .bind(actual_end)
        .fetch_one(pool)
        .await?;

    // Record history events
    match target_status {
        WorkOrderStatus::InProgress => {
            add_history(
                pool,
                tenant_id,
                row.equipment_id,
                HistoryEventType::WorkOrderStarted,
                Some(wo_id),
                &format!("Work order {} started", row.order_number),
                serde_json::json!({}),
            )
            .await?;
        }
        WorkOrderStatus::Completed => {
            add_history(
                pool,
                tenant_id,
                row.equipment_id,
                HistoryEventType::WorkOrderCompleted,
                Some(wo_id),
                &format!("Work order {} completed", row.order_number),
                serde_json::json!({}),
            )
            .await?;
        }
        _ => {}
    }

    Ok(row)
}

/// Calculate labour cost from actual hours and rate.
pub fn calculate_labour_cost(actual_hours: Option<Decimal>, rate: Option<Decimal>) -> Decimal {
    match (actual_hours, rate) {
        (Some(h), Some(r)) => h * r,
        _ => Decimal::ZERO,
    }
}

/// Finalise a completed work order: compute labour cost.
pub async fn finalise_work_order(
    pool: &PgPool,
    tenant_id: Uuid,
    wo_id: Uuid,
    actual_labour_hours: Decimal,
) -> Result<WorkOrder> {
    let wo = get_work_order(pool, tenant_id, wo_id).await?;
    if wo.status != WorkOrderStatus::Completed {
        return Err(MaintenanceError::InvalidState(
            "only completed work orders can be finalised".into(),
        ));
    }
    let labour_cost = calculate_labour_cost(Some(actual_labour_hours), wo.labour_cost_rate);
    let row: WorkOrder = sqlx::query_as(
        "UPDATE pm_work_orders
         SET actual_labour_hours = $3, total_labour_cost = $4, updated_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, order_number, equipment_id, notification_id,
           maintenance_plan_id, order_type, priority, description, status,
           assigned_to, planned_start, planned_end, actual_start, actual_end,
           estimated_labour_hours, actual_labour_hours, labour_cost_rate,
           total_parts_cost, total_labour_cost, ledger_posted, created_at, updated_at",
    )
    .bind(wo_id)
    .bind(tenant_id)
    .bind(actual_labour_hours)
    .bind(labour_cost)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

// ---------------------------------------------------------------------------
// Work Order Parts
// ---------------------------------------------------------------------------

pub async fn add_work_order_part(
    pool: &PgPool,
    wo_id: Uuid,
    input: &AddWorkOrderPartInput,
) -> Result<WorkOrderPart> {
    let row: WorkOrderPart = sqlx::query_as(
        "INSERT INTO pm_work_order_parts (work_order_id, item_id, quantity_required, unit_cost)
         VALUES ($1, $2, $3, $4)
         RETURNING id, work_order_id, item_id, quantity_required, quantity_issued, unit_cost, issued_at",
    )
    .bind(wo_id)
    .bind(input.item_id)
    .bind(input.quantity_required)
    .bind(input.unit_cost)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn issue_work_order_part(
    pool: &PgPool,
    tenant_id: Uuid,
    wo_id: Uuid,
    part_id: Uuid,
    quantity: Decimal,
) -> Result<WorkOrderPart> {
    let part: WorkOrderPart = sqlx::query_as(
        "SELECT id, work_order_id, item_id, quantity_required, quantity_issued, unit_cost, issued_at
         FROM pm_work_order_parts WHERE id = $1 AND work_order_id = $2",
    )
    .bind(part_id)
    .bind(wo_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| MaintenanceError::NotFound(format!("work order part {}", part_id)))?;

    let new_issued = part.quantity_issued + quantity;
    if new_issued > part.quantity_required {
        return Err(MaintenanceError::Validation(
            "issued quantity exceeds required".into(),
        ));
    }

    let updated: WorkOrderPart = sqlx::query_as(
        "UPDATE pm_work_order_parts SET quantity_issued = $3, issued_at = now()
         WHERE id = $1 AND work_order_id = $2
         RETURNING id, work_order_id, item_id, quantity_required, quantity_issued, unit_cost, issued_at",
    )
    .bind(part_id)
    .bind(wo_id)
    .bind(new_issued)
    .fetch_one(pool)
    .await?;

    // Update work order total_parts_cost
    let cost_addition = quantity * part.unit_cost;
    sqlx::query(
        "UPDATE pm_work_orders SET total_parts_cost = total_parts_cost + $3, updated_at = now()
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(wo_id)
    .bind(tenant_id)
    .bind(cost_addition)
    .execute(pool)
    .await?;

    // Get equipment_id for history
    let wo = get_work_order(pool, tenant_id, wo_id).await?;
    add_history(
        pool,
        tenant_id,
        wo.equipment_id,
        HistoryEventType::PartsIssued,
        Some(wo_id),
        &format!(
            "Issued {} units of item {} for work order {}",
            quantity, part.item_id, wo.order_number
        ),
        serde_json::json!({"part_id": part_id.to_string(), "quantity": quantity.to_string()}),
    )
    .await?;

    Ok(updated)
}

pub async fn list_work_order_parts(pool: &PgPool, wo_id: Uuid) -> Result<Vec<WorkOrderPart>> {
    let rows = sqlx::query_as(
        "SELECT id, work_order_id, item_id, quantity_required, quantity_issued, unit_cost, issued_at
         FROM pm_work_order_parts WHERE work_order_id = $1",
    )
    .bind(wo_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Equipment History
// ---------------------------------------------------------------------------

pub async fn add_history(
    pool: &PgPool,
    tenant_id: Uuid,
    equipment_id: Uuid,
    event_type: HistoryEventType,
    reference_id: Option<Uuid>,
    description: &str,
    metadata: serde_json::Value,
) -> Result<EquipmentHistory> {
    let row: EquipmentHistory = sqlx::query_as(
        "INSERT INTO pm_equipment_history (tenant_id, equipment_id, event_type, reference_id, description, metadata)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, equipment_id, event_type, reference_id, description, metadata, created_at",
    )
    .bind(tenant_id)
    .bind(equipment_id)
    .bind(event_type.as_str())
    .bind(reference_id)
    .bind(description)
    .bind(metadata)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_equipment_history(
    pool: &PgPool,
    tenant_id: Uuid,
    equipment_id: Uuid,
) -> Result<Vec<EquipmentHistory>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, equipment_id, event_type, reference_id, description, metadata, created_at
         FROM pm_equipment_history
         WHERE tenant_id = $1 AND equipment_id = $2
         ORDER BY created_at ASC",
    )
    .bind(tenant_id)
    .bind(equipment_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// FromRow implementations
// ---------------------------------------------------------------------------

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for FunctionalLocation {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            location_code: row.try_get("location_code")?,
            description: row.try_get("description")?,
            parent_id: row.try_get("parent_id")?,
            sort_order: row.try_get("sort_order")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Equipment {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            equipment_number: row.try_get("equipment_number")?,
            description: row.try_get("description")?,
            functional_location_id: row.try_get("functional_location_id")?,
            manufacturer: row.try_get("manufacturer")?,
            model_number: row.try_get("model_number")?,
            serial_number: row.try_get("serial_number")?,
            installation_date: row.try_get("installation_date")?,
            warranty_end_date: row.try_get("warranty_end_date")?,
            status: EquipmentStatus::parse(&st).unwrap_or(EquipmentStatus::Operational),
            counter_value: row.try_get("counter_value")?,
            counter_unit: row.try_get("counter_unit")?,
            last_counter_read_at: row.try_get("last_counter_read_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for MaintenancePlan {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let pt: String = row.try_get("plan_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            equipment_id: row.try_get("equipment_id")?,
            name: row.try_get("name")?,
            plan_type: PlanType::parse(&pt).unwrap_or(PlanType::TimeBased),
            cycle_value: row.try_get("cycle_value")?,
            cycle_unit: row.try_get("cycle_unit")?,
            last_scheduled_at: row.try_get("last_scheduled_at")?,
            next_due_at: row.try_get("next_due_at")?,
            next_due_counter: row.try_get("next_due_counter")?,
            work_order_template: row.try_get("work_order_template")?,
            is_active: row.try_get("is_active")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Notification {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let nt: String = row.try_get("notification_type")?;
        let pr: String = row.try_get("priority")?;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            notification_number: row.try_get("notification_number")?,
            equipment_id: row.try_get("equipment_id")?,
            notification_type: NotificationType::parse(&nt).unwrap_or(NotificationType::Request),
            priority: Priority::parse(&pr).unwrap_or(Priority::Medium),
            description: row.try_get("description")?,
            reported_by: row.try_get("reported_by")?,
            reported_at: row.try_get("reported_at")?,
            status: NotificationStatus::parse(&st).unwrap_or(NotificationStatus::Open),
            work_order_id: row.try_get("work_order_id")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for WorkOrder {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ot: String = row.try_get("order_type")?;
        let pr: String = row.try_get("priority")?;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            order_number: row.try_get("order_number")?,
            equipment_id: row.try_get("equipment_id")?,
            notification_id: row.try_get("notification_id")?,
            maintenance_plan_id: row.try_get("maintenance_plan_id")?,
            order_type: WorkOrderType::parse(&ot).unwrap_or(WorkOrderType::Corrective),
            priority: Priority::parse(&pr).unwrap_or(Priority::Medium),
            description: row.try_get("description")?,
            status: WorkOrderStatus::parse(&st).unwrap_or(WorkOrderStatus::Created),
            assigned_to: row.try_get("assigned_to")?,
            planned_start: row.try_get("planned_start")?,
            planned_end: row.try_get("planned_end")?,
            actual_start: row.try_get("actual_start")?,
            actual_end: row.try_get("actual_end")?,
            estimated_labour_hours: row.try_get("estimated_labour_hours")?,
            actual_labour_hours: row.try_get("actual_labour_hours")?,
            labour_cost_rate: row.try_get("labour_cost_rate")?,
            total_parts_cost: row.try_get("total_parts_cost")?,
            total_labour_cost: row.try_get("total_labour_cost")?,
            ledger_posted: row.try_get("ledger_posted")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for WorkOrderPart {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            work_order_id: row.try_get("work_order_id")?,
            item_id: row.try_get("item_id")?,
            quantity_required: row.try_get("quantity_required")?,
            quantity_issued: row.try_get("quantity_issued")?,
            unit_cost: row.try_get("unit_cost")?,
            issued_at: row.try_get("issued_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for EquipmentHistory {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let et: String = row.try_get("event_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            equipment_id: row.try_get("equipment_id")?,
            event_type: HistoryEventType::parse(&et).unwrap_or(HistoryEventType::StatusChange),
            reference_id: row.try_get("reference_id")?,
            description: row.try_get("description")?,
            metadata: row.try_get("metadata")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 242: Calibration management
// ---------------------------------------------------------------------------

/// Status of a calibration record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationStatus {
    Due,
    InProgress,
    Passed,
    Failed,
    Overdue,
    Cancelled,
}

impl CalibrationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Due => "due",
            Self::InProgress => "in_progress",
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Overdue => "overdue",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "due" => Some(Self::Due),
            "in_progress" => Some(Self::InProgress),
            "passed" => Some(Self::Passed),
            "failed" => Some(Self::Failed),
            "overdue" => Some(Self::Overdue),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// A calibration standard reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationStandard {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub standard_code: String,
    pub name: String,
    pub certificate_number: Option<String>,
    pub valid_from: NaiveDate,
    pub valid_to: Option<NaiveDate>,
    pub uncertainty: Option<Decimal>,
    pub traceability_reference: Option<String>,
}

/// Input for creating a calibration standard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCalibrationStandardInput {
    pub standard_code: String,
    pub name: String,
    pub certificate_number: Option<String>,
    pub valid_from: NaiveDate,
    pub valid_to: Option<NaiveDate>,
    pub uncertainty: Option<Decimal>,
    pub traceability_reference: Option<String>,
}

/// A single calibration measurement point.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationMeasurement {
    pub point_name: String,
    pub nominal_value: Decimal,
    pub measured_value: Decimal,
    pub tolerance: Decimal,
    pub passed: bool,
}

/// Input for recording a calibration result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordCalibrationInput {
    pub equipment_id: Uuid,
    pub standard_id: Uuid,
    pub performed_by: Uuid,
    pub performed_date: NaiveDate,
    pub next_due_date: NaiveDate,
    pub measurements: Vec<CalibrationMeasurement>,
    pub status: CalibrationStatus,
    pub notes: Option<String>,
}

/// Validate a calibration input.
pub fn validate_calibration_input(
    input: &RecordCalibrationInput,
) -> std::result::Result<(), MaintenanceError> {
    if input.measurements.is_empty() {
        return Err(MaintenanceError::Validation(
            "at least one measurement is required".into(),
        ));
    }
    if input.next_due_date <= input.performed_date {
        return Err(MaintenanceError::Validation(
            "next_due_date must be after performed_date".into(),
        ));
    }
    for m in &input.measurements {
        if m.tolerance < Decimal::ZERO {
            return Err(MaintenanceError::Validation(
                "tolerance cannot be negative".into(),
            ));
        }
    }
    Ok(())
}

/// Check whether all measurements in a calibration passed.
pub fn all_measurements_passed(measurements: &[CalibrationMeasurement]) -> bool {
    measurements.iter().all(|m| m.passed)
}

/// Compute deviation from nominal for a measurement.
pub fn compute_deviation(nominal: Decimal, measured: Decimal) -> Decimal {
    (measured - nominal).abs()
}

/// Determine if a measurement is within tolerance.
pub fn is_within_tolerance(nominal: Decimal, measured: Decimal, tolerance: Decimal) -> bool {
    compute_deviation(nominal, measured) <= tolerance
}

/// DDL for calibration tables. Idempotent.
pub const CALIBRATION_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS maint_calibration_standard (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    standard_code TEXT NOT NULL,
    name TEXT NOT NULL,
    certificate_number TEXT,
    valid_from DATE NOT NULL,
    valid_to DATE,
    uncertainty NUMERIC(18,6),
    traceability_reference TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, standard_code)
);
CREATE INDEX IF NOT EXISTS idx_maint_cal_standard_tenant ON maint_calibration_standard (tenant_id);

CREATE TABLE IF NOT EXISTS maint_calibration_record (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    equipment_id UUID NOT NULL,
    standard_id UUID NOT NULL REFERENCES maint_calibration_standard(id),
    performed_by UUID NOT NULL,
    performed_date DATE NOT NULL,
    next_due_date DATE NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('due','in_progress','passed','failed','overdue','cancelled')),
    measurements JSONB NOT NULL DEFAULT '[]',
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_maint_cal_record_equipment ON maint_calibration_record (equipment_id);
CREATE INDEX IF NOT EXISTS idx_maint_cal_record_next_due ON maint_calibration_record (next_due_date);
"#;

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 251: Refurbishment process
// ---------------------------------------------------------------------------

/// Status of a refurbishment order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefurbishmentStatus {
    Planned,
    Disassembly,
    Inspection,
    Repair,
    Testing,
    Completed,
    Scrapped,
    Cancelled,
}

impl RefurbishmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Disassembly => "disassembly",
            Self::Inspection => "inspection",
            Self::Repair => "repair",
            Self::Testing => "testing",
            Self::Completed => "completed",
            Self::Scrapped => "scrapped",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "planned" => Some(Self::Planned),
            "disassembly" => Some(Self::Disassembly),
            "inspection" => Some(Self::Inspection),
            "repair" => Some(Self::Repair),
            "testing" => Some(Self::Testing),
            "completed" => Some(Self::Completed),
            "scrapped" => Some(Self::Scrapped),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Valid transitions from this status. Terminal states (Completed, Scrapped,
    /// Cancelled) have no valid outgoing transitions.
    pub fn can_transition_to(self, target: Self) -> bool {
        if self == target {
            return false;
        }
        matches!(
            (self, target),
            (Self::Planned, Self::Disassembly | Self::Cancelled)
                | (Self::Disassembly, Self::Inspection | Self::Cancelled)
                | (
                    Self::Inspection,
                    Self::Repair | Self::Scrapped | Self::Cancelled
                )
                | (
                    Self::Repair,
                    Self::Testing | Self::Scrapped | Self::Cancelled
                )
                | (
                    Self::Testing,
                    Self::Completed | Self::Repair | Self::Scrapped
                )
        )
    }
}

/// Outcome of a refurbishment inspection step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefurbishmentDisposition {
    Repairable,
    ReplacePart,
    Scrap,
    ReuseAsIs,
}

impl RefurbishmentDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Repairable => "repairable",
            Self::ReplacePart => "replace_part",
            Self::Scrap => "scrap",
            Self::ReuseAsIs => "reuse_as_is",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "repairable" => Some(Self::Repairable),
            "replace_part" => Some(Self::ReplacePart),
            "scrap" => Some(Self::Scrap),
            "reuse_as_is" => Some(Self::ReuseAsIs),
            _ => None,
        }
    }
}

/// Input for creating a refurbishment order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRefurbishmentInput {
    pub equipment_id: Uuid,
    pub description: String,
    pub estimated_cost: Option<Decimal>,
    pub priority: Priority,
}

/// Validate a refurbishment input.
pub fn validate_refurbishment_input(
    input: &CreateRefurbishmentInput,
) -> std::result::Result<(), MaintenanceError> {
    if input.description.is_empty() {
        return Err(MaintenanceError::Validation(
            "description is required".into(),
        ));
    }
    if let Some(cost) = input.estimated_cost {
        if cost < Decimal::ZERO {
            return Err(MaintenanceError::Validation(
                "estimated_cost cannot be negative".into(),
            ));
        }
    }
    Ok(())
}

/// DDL for refurbishment tables. Idempotent.
pub const REFURBISHMENT_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS maint_refurbishment_order (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    order_number TEXT NOT NULL,
    equipment_id UUID NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN (
        'planned','disassembly','inspection','repair','testing','completed','scrapped','cancelled')),
    priority TEXT NOT NULL DEFAULT 'medium' CHECK (priority IN ('low','medium','high','critical')),
    estimated_cost NUMERIC(18,2),
    actual_cost NUMERIC(18,2),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    disposition TEXT CHECK (disposition IN ('repairable','replace_part','scrap','reuse_as_is')),
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, order_number)
);
CREATE INDEX IF NOT EXISTS idx_maint_refurb_equipment ON maint_refurbishment_order (equipment_id);
CREATE INDEX IF NOT EXISTS idx_maint_refurb_status ON maint_refurbishment_order (status);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    async fn setup() -> PgPool {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://sankasi:sankasi@localhost:5432/sankasi_test".into());
        let pool = PgPool::connect(&url).await.expect("connect");
        setup_tables(&pool).await.expect("setup tables");
        pool
    }

    fn test_equip_input(number: &str) -> CreateEquipmentInput {
        CreateEquipmentInput {
            equipment_number: number.into(),
            description: format!("Test equipment {}", number),
            functional_location_id: None,
            manufacturer: Some("TestMfg".into()),
            model_number: Some("TM-100".into()),
            serial_number: None,
            installation_date: None,
            counter_unit: "hours".into(),
        }
    }

    /// BL4597: equipment CRUD with tenant isolation.
    #[tokio::test]
    async fn bl4597_equipment_crud_and_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let equip = create_equipment(&pool, tenant_a, &test_equip_input("EQ-001"))
            .await
            .unwrap();
        assert_eq!(equip.equipment_number, "EQ-001");
        assert_eq!(equip.status, EquipmentStatus::Operational);

        // Tenant A sees it
        let got = get_equipment(&pool, tenant_a, equip.id).await.unwrap();
        assert_eq!(got.id, equip.id);

        // Tenant B does not
        let err = get_equipment(&pool, tenant_b, equip.id).await;
        assert!(err.is_err());
    }

    /// BL4597: functional location hierarchy.
    #[tokio::test]
    async fn bl4597_functional_location_hierarchy() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let root = create_functional_location(
            &pool,
            tenant,
            &CreateFunctionalLocationInput {
                location_code: "PLANT1".into(),
                description: "Main Plant".into(),
                parent_id: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap();

        let child = create_functional_location(
            &pool,
            tenant,
            &CreateFunctionalLocationInput {
                location_code: "PLANT1/BUILDING-A".into(),
                description: "Building A".into(),
                parent_id: Some(root.id),
                sort_order: 1,
            },
        )
        .await
        .unwrap();

        assert_eq!(child.parent_id, Some(root.id));

        let locs = list_functional_locations(&pool, tenant).await.unwrap();
        assert_eq!(locs.len(), 2);
    }

    /// BL4597: maintenance plan creation and deactivation.
    #[tokio::test]
    async fn bl4597_maintenance_plan_lifecycle() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-MP"))
            .await
            .unwrap();

        let plan = create_maintenance_plan(
            &pool,
            tenant,
            &CreateMaintenancePlanInput {
                equipment_id: equip.id,
                name: "Monthly Lubrication".into(),
                plan_type: PlanType::TimeBased,
                cycle_value: Decimal::from_f64(30.0).unwrap(),
                cycle_unit: "days".into(),
                next_due_at: Some(Utc::now()),
                next_due_counter: None,
                work_order_template: serde_json::json!({"priority": "medium"}),
            },
        )
        .await
        .unwrap();
        assert!(plan.is_active);
        assert_eq!(plan.plan_type, PlanType::TimeBased);

        deactivate_maintenance_plan(&pool, tenant, plan.id)
            .await
            .unwrap();

        let plans = list_maintenance_plans(&pool, tenant, equip.id)
            .await
            .unwrap();
        assert!(!plans[0].is_active);
    }

    /// BL4597: notification creation and conversion to work order.
    #[tokio::test]
    async fn bl4597_notification_to_work_order() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-NTF"))
            .await
            .unwrap();

        let notif = create_notification(
            &pool,
            tenant,
            &CreateNotificationInput {
                equipment_id: equip.id,
                notification_type: NotificationType::Breakdown,
                priority: Priority::High,
                description: "Motor overheating".into(),
                reported_by: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(notif.status, NotificationStatus::Open);

        let wo_input = CreateWorkOrderInput {
            equipment_id: equip.id,
            notification_id: Some(notif.id),
            maintenance_plan_id: None,
            order_type: WorkOrderType::Corrective,
            priority: Priority::High,
            description: "Fix motor overheating".into(),
            estimated_labour_hours: Some(Decimal::from_f64(4.0).unwrap()),
            labour_cost_rate: Some(Decimal::from_f64(75.0).unwrap()),
        };

        let (updated_notif, wo) =
            convert_notification_to_work_order(&pool, tenant, notif.id, &wo_input)
                .await
                .unwrap();
        assert_eq!(updated_notif.status, NotificationStatus::ConvertedToWo);
        assert_eq!(updated_notif.work_order_id, Some(wo.id));
        assert_eq!(wo.order_type, WorkOrderType::Corrective);
    }

    /// BL4597: work order status transitions.
    #[tokio::test]
    async fn bl4597_work_order_status_transitions() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-WO"))
            .await
            .unwrap();

        let wo = create_work_order(
            &pool,
            tenant,
            &CreateWorkOrderInput {
                equipment_id: equip.id,
                notification_id: None,
                maintenance_plan_id: None,
                order_type: WorkOrderType::Preventive,
                priority: Priority::Medium,
                description: "Scheduled inspection".into(),
                estimated_labour_hours: None,
                labour_cost_rate: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(wo.status, WorkOrderStatus::Created);

        let released = transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::Released)
            .await
            .unwrap();
        assert_eq!(released.status, WorkOrderStatus::Released);

        let started = transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::InProgress)
            .await
            .unwrap();
        assert_eq!(started.status, WorkOrderStatus::InProgress);
        assert!(started.actual_start.is_some());

        let completed = transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::Completed)
            .await
            .unwrap();
        assert_eq!(completed.status, WorkOrderStatus::Completed);
        assert!(completed.actual_end.is_some());

        // Invalid transition: Completed → Released
        let err = transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::Released).await;
        assert!(err.is_err());
    }

    /// BL4597: parts issue updates total cost.
    #[tokio::test]
    async fn bl4597_parts_issue_updates_cost() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-PARTS"))
            .await
            .unwrap();
        let item = Uuid::new_v4();

        let wo = create_work_order(
            &pool,
            tenant,
            &CreateWorkOrderInput {
                equipment_id: equip.id,
                notification_id: None,
                maintenance_plan_id: None,
                order_type: WorkOrderType::Corrective,
                priority: Priority::Medium,
                description: "Replace bearing".into(),
                estimated_labour_hours: None,
                labour_cost_rate: None,
            },
        )
        .await
        .unwrap();

        let part = add_work_order_part(
            &pool,
            wo.id,
            &AddWorkOrderPartInput {
                item_id: item,
                quantity_required: Decimal::from_f64(2.0).unwrap(),
                unit_cost: Decimal::from_f64(50.0).unwrap(),
            },
        )
        .await
        .unwrap();

        let issued = issue_work_order_part(
            &pool,
            tenant,
            wo.id,
            part.id,
            Decimal::from_f64(1.0).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(issued.quantity_issued, Decimal::from_f64(1.0).unwrap());

        let wo_updated = get_work_order(&pool, tenant, wo.id).await.unwrap();
        assert_eq!(
            wo_updated.total_parts_cost,
            Decimal::from_f64(50.0).unwrap()
        );
    }

    /// BL4597: labour cost calculation.
    #[tokio::test]
    async fn bl4597_labour_cost_calculation() {
        assert_eq!(
            calculate_labour_cost(
                Some(Decimal::from_f64(4.0).unwrap()),
                Some(Decimal::from_f64(75.0).unwrap())
            ),
            Decimal::from_f64(300.0).unwrap()
        );
        assert_eq!(
            calculate_labour_cost(None, Some(Decimal::from_f64(75.0).unwrap())),
            Decimal::ZERO
        );
        assert_eq!(
            calculate_labour_cost(Some(Decimal::from_f64(4.0).unwrap()), None),
            Decimal::ZERO
        );
        assert_eq!(calculate_labour_cost(None, None), Decimal::ZERO);
    }

    /// BL4597: equipment history timeline.
    #[tokio::test]
    async fn bl4597_equipment_history() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-HIST"))
            .await
            .unwrap();

        // Installation history is auto-created
        let history = get_equipment_history(&pool, tenant, equip.id)
            .await
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].event_type, HistoryEventType::Installed);

        // Counter reading adds history
        record_counter_reading(&pool, tenant, equip.id, Decimal::from_f64(100.0).unwrap())
            .await
            .unwrap();

        let history2 = get_equipment_history(&pool, tenant, equip.id)
            .await
            .unwrap();
        assert_eq!(history2.len(), 2);
        assert_eq!(history2[1].event_type, HistoryEventType::CounterReading);
    }

    /// BL4597: counter reading updates equipment.
    #[tokio::test]
    async fn bl4597_counter_reading() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-CTR"))
            .await
            .unwrap();

        assert_eq!(equip.counter_value, Decimal::ZERO);

        let updated =
            record_counter_reading(&pool, tenant, equip.id, Decimal::from_f64(500.0).unwrap())
                .await
                .unwrap();
        assert_eq!(updated.counter_value, Decimal::from_f64(500.0).unwrap());
        assert!(updated.last_counter_read_at.is_some());

        // Cannot decrease counter
        let err =
            record_counter_reading(&pool, tenant, equip.id, Decimal::from_f64(100.0).unwrap())
                .await;
        assert!(err.is_err());
    }

    /// BL4597: tenant isolation across PM entities.
    #[tokio::test]
    async fn bl4597_pm_tenant_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let equip_a = create_equipment(&pool, tenant_a, &test_equip_input("EQ-ISO-A"))
            .await
            .unwrap();

        // Tenant B cannot see tenant A's equipment
        let err = get_equipment(&pool, tenant_b, equip_a.id).await;
        assert!(err.is_err());

        // Tenant B creates their own equipment
        let equip_b = create_equipment(&pool, tenant_b, &test_equip_input("EQ-ISO-B"))
            .await
            .unwrap();
        assert_ne!(equip_a.id, equip_b.id);

        // Tenant B cannot create work orders on tenant A's equipment
        // (FK constraint will fail since equipment doesn't exist for tenant B)
    }

    /// BL4597: work order finalisation computes labour cost.
    #[tokio::test]
    async fn bl4597_work_order_finalisation() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let equip = create_equipment(&pool, tenant, &test_equip_input("EQ-FIN"))
            .await
            .unwrap();

        let wo = create_work_order(
            &pool,
            tenant,
            &CreateWorkOrderInput {
                equipment_id: equip.id,
                notification_id: None,
                maintenance_plan_id: None,
                order_type: WorkOrderType::Corrective,
                priority: Priority::Medium,
                description: "Repair pump".into(),
                estimated_labour_hours: Some(Decimal::from_f64(8.0).unwrap()),
                labour_cost_rate: Some(Decimal::from_f64(100.0).unwrap()),
            },
        )
        .await
        .unwrap();

        // Transition to completed
        transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::Released)
            .await
            .unwrap();
        transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::InProgress)
            .await
            .unwrap();
        transition_work_order(&pool, tenant, wo.id, WorkOrderStatus::Completed)
            .await
            .unwrap();

        // Finalise with actual hours
        let finalised = finalise_work_order(&pool, tenant, wo.id, Decimal::from_f64(6.5).unwrap())
            .await
            .unwrap();
        assert_eq!(
            finalised.actual_labour_hours,
            Some(Decimal::from_f64(6.5).unwrap())
        );
        assert_eq!(
            finalised.total_labour_cost,
            Decimal::from_f64(650.0).unwrap()
        );
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 242: Calibration management tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_calibration_status_round_trip() {
        for s in [
            CalibrationStatus::Due,
            CalibrationStatus::InProgress,
            CalibrationStatus::Passed,
            CalibrationStatus::Failed,
            CalibrationStatus::Overdue,
            CalibrationStatus::Cancelled,
        ] {
            assert_eq!(CalibrationStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(CalibrationStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_calibration_valid() {
        let input = RecordCalibrationInput {
            equipment_id: Uuid::new_v4(),
            standard_id: Uuid::new_v4(),
            performed_by: Uuid::new_v4(),
            performed_date: NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            next_due_date: NaiveDate::from_ymd_opt(2028, 3, 15).unwrap(),
            measurements: vec![CalibrationMeasurement {
                point_name: "Temperature".into(),
                nominal_value: Decimal::new(100, 0),
                measured_value: Decimal::new(1005, 1),
                tolerance: Decimal::new(2, 0),
                passed: true,
            }],
            status: CalibrationStatus::Passed,
            notes: None,
        };
        assert!(validate_calibration_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_calibration_rejects_empty_measurements() {
        let input = RecordCalibrationInput {
            equipment_id: Uuid::new_v4(),
            standard_id: Uuid::new_v4(),
            performed_by: Uuid::new_v4(),
            performed_date: NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            next_due_date: NaiveDate::from_ymd_opt(2028, 3, 15).unwrap(),
            measurements: vec![],
            status: CalibrationStatus::Due,
            notes: None,
        };
        assert!(validate_calibration_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_calibration_rejects_next_due_before_performed() {
        let input = RecordCalibrationInput {
            equipment_id: Uuid::new_v4(),
            standard_id: Uuid::new_v4(),
            performed_by: Uuid::new_v4(),
            performed_date: NaiveDate::from_ymd_opt(2028, 3, 15).unwrap(),
            next_due_date: NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            measurements: vec![CalibrationMeasurement {
                point_name: "Pressure".into(),
                nominal_value: Decimal::new(50, 0),
                measured_value: Decimal::new(50, 0),
                tolerance: Decimal::new(1, 0),
                passed: true,
            }],
            status: CalibrationStatus::Due,
            notes: None,
        };
        assert!(validate_calibration_input(&input).is_err());
    }

    #[test]
    fn bl4650_all_measurements_passed_true() {
        let measurements = vec![
            CalibrationMeasurement {
                point_name: "A".into(),
                nominal_value: Decimal::new(10, 0),
                measured_value: Decimal::new(10, 0),
                tolerance: Decimal::new(1, 0),
                passed: true,
            },
            CalibrationMeasurement {
                point_name: "B".into(),
                nominal_value: Decimal::new(20, 0),
                measured_value: Decimal::new(20, 0),
                tolerance: Decimal::new(1, 0),
                passed: true,
            },
        ];
        assert!(all_measurements_passed(&measurements));
    }

    #[test]
    fn bl4650_all_measurements_passed_false() {
        let measurements = vec![
            CalibrationMeasurement {
                point_name: "A".into(),
                nominal_value: Decimal::new(10, 0),
                measured_value: Decimal::new(10, 0),
                tolerance: Decimal::new(1, 0),
                passed: true,
            },
            CalibrationMeasurement {
                point_name: "B".into(),
                nominal_value: Decimal::new(20, 0),
                measured_value: Decimal::new(25, 0),
                tolerance: Decimal::new(1, 0),
                passed: false,
            },
        ];
        assert!(!all_measurements_passed(&measurements));
    }

    #[test]
    fn bl4650_compute_deviation() {
        assert_eq!(
            compute_deviation(Decimal::new(100, 0), Decimal::new(102, 0)),
            Decimal::new(2, 0)
        );
        assert_eq!(
            compute_deviation(Decimal::new(100, 0), Decimal::new(98, 0)),
            Decimal::new(2, 0)
        );
    }

    #[test]
    fn bl4650_is_within_tolerance() {
        assert!(is_within_tolerance(
            Decimal::new(100, 0),
            Decimal::new(101, 0),
            Decimal::new(2, 0)
        ));
        assert!(!is_within_tolerance(
            Decimal::new(100, 0),
            Decimal::new(105, 0),
            Decimal::new(2, 0)
        ));
    }

    #[test]
    fn bl4650_calibration_schema_sql_embedded() {
        assert!(CALIBRATION_SCHEMA_SQL.contains("maint_calibration_standard"));
        assert!(CALIBRATION_SCHEMA_SQL.contains("maint_calibration_record"));
        assert!(CALIBRATION_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 251: Refurbishment process tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_refurbishment_status_round_trip() {
        for s in [
            RefurbishmentStatus::Planned,
            RefurbishmentStatus::Disassembly,
            RefurbishmentStatus::Inspection,
            RefurbishmentStatus::Repair,
            RefurbishmentStatus::Testing,
            RefurbishmentStatus::Completed,
            RefurbishmentStatus::Scrapped,
            RefurbishmentStatus::Cancelled,
        ] {
            assert_eq!(RefurbishmentStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(RefurbishmentStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_refurbishment_disposition_round_trip() {
        for d in [
            RefurbishmentDisposition::Repairable,
            RefurbishmentDisposition::ReplacePart,
            RefurbishmentDisposition::Scrap,
            RefurbishmentDisposition::ReuseAsIs,
        ] {
            assert_eq!(RefurbishmentDisposition::parse(d.as_str()), Some(d));
        }
        assert_eq!(RefurbishmentDisposition::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_refurbishment_valid() {
        let input = CreateRefurbishmentInput {
            equipment_id: Uuid::new_v4(),
            description: "Refurbish pump assembly".into(),
            estimated_cost: Some(Decimal::from_f64(5000.0).unwrap()),
            priority: Priority::High,
        };
        assert!(validate_refurbishment_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_refurbishment_rejects_empty_description() {
        let input = CreateRefurbishmentInput {
            equipment_id: Uuid::new_v4(),
            description: String::new(),
            estimated_cost: None,
            priority: Priority::Medium,
        };
        assert!(validate_refurbishment_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_refurbishment_rejects_negative_cost() {
        let input = CreateRefurbishmentInput {
            equipment_id: Uuid::new_v4(),
            description: "Test".into(),
            estimated_cost: Some(Decimal::from_f64(-100.0).unwrap()),
            priority: Priority::Low,
        };
        assert!(validate_refurbishment_input(&input).is_err());
    }

    #[test]
    fn bl4650_refurbishment_state_machine_planned_to_disassembly() {
        assert!(RefurbishmentStatus::Planned.can_transition_to(RefurbishmentStatus::Disassembly));
    }

    #[test]
    fn bl4650_refurbishment_state_machine_inspection_to_scrap() {
        assert!(RefurbishmentStatus::Inspection.can_transition_to(RefurbishmentStatus::Scrapped));
    }

    #[test]
    fn bl4650_refurbishment_state_machine_completed_is_terminal() {
        assert!(!RefurbishmentStatus::Completed.can_transition_to(RefurbishmentStatus::Repair));
        assert!(!RefurbishmentStatus::Completed.can_transition_to(RefurbishmentStatus::Planned));
    }

    #[test]
    fn bl4650_refurbishment_schema_sql_embedded() {
        assert!(REFURBISHMENT_SCHEMA_SQL.contains("maint_refurbishment_order"));
        assert!(REFURBISHMENT_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(REFURBISHMENT_SCHEMA_SQL.contains("disposition"));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #249: Maintenance plans (extends existing MaintenancePlan/PlanType)
// ---------------------------------------------------------------------------

/// Check whether a time-based maintenance plan is due based on current date.
/// Uses existing fields: is_active, plan_type (PlanType::TimeBased), next_due_at.
pub fn is_time_plan_due(plan: &MaintenancePlan, current_time: DateTime<Utc>) -> bool {
    if !plan.is_active || plan.plan_type != PlanType::TimeBased {
        return false;
    }
    match plan.next_due_at {
        Some(due) => current_time >= due,
        None => true, // No scheduled date means first maintenance is due
    }
}

/// Check whether a counter-based maintenance plan is due based on current reading.
/// Uses existing fields: is_active, plan_type (PlanType::CounterBased), next_due_counter.
pub fn is_counter_plan_due(plan: &MaintenancePlan, current_reading: Decimal) -> bool {
    if !plan.is_active || plan.plan_type != PlanType::CounterBased {
        return false;
    }
    match plan.next_due_counter {
        Some(threshold) => current_reading >= threshold,
        None => current_reading > Decimal::ZERO,
    }
}

/// Record that maintenance was performed, updating scheduling fields.
pub fn record_plan_completion(
    plan: &mut MaintenancePlan,
    completion_time: DateTime<Utc>,
    new_counter: Option<Decimal>,
) {
    plan.last_scheduled_at = Some(completion_time);
    if let Some(counter) = new_counter {
        plan.next_due_counter = Some(counter + plan.cycle_value);
    }
}

#[cfg(test)]
mod bl4646_maintenance_plan_tests {
    use super::*;
    use chrono::TimeZone;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn make_time_plan(next_due: Option<DateTime<Utc>>) -> MaintenancePlan {
        MaintenancePlan {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            equipment_id: Uuid::new_v4(),
            name: "Monthly Inspection".into(),
            plan_type: PlanType::TimeBased,
            cycle_value: dec(30),
            cycle_unit: "days".into(),
            last_scheduled_at: None,
            next_due_at: next_due,
            next_due_counter: None,
            work_order_template: serde_json::json!({}),
            is_active: true,
            created_at: Utc::now(),
        }
    }

    fn make_counter_plan(next_counter: Option<Decimal>) -> MaintenancePlan {
        MaintenancePlan {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            equipment_id: Uuid::new_v4(),
            name: "Oil Change".into(),
            plan_type: PlanType::CounterBased,
            cycle_value: dec(5000),
            cycle_unit: "km".into(),
            last_scheduled_at: None,
            next_due_at: None,
            next_due_counter: next_counter,
            work_order_template: serde_json::json!({}),
            is_active: true,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4646_time_plan_due_after_next_due_at() {
        let due = Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap();
        let plan = make_time_plan(Some(due));
        let now = Utc.with_ymd_and_hms(2026, 2, 2, 0, 0, 0).unwrap();
        assert!(is_time_plan_due(&plan, now));
    }

    #[test]
    fn bl4646_time_plan_not_due_before_next_due_at() {
        let due = Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap();
        let plan = make_time_plan(Some(due));
        let now = Utc.with_ymd_and_hms(2026, 1, 15, 0, 0, 0).unwrap();
        assert!(!is_time_plan_due(&plan, now));
    }

    #[test]
    fn bl4646_time_plan_no_next_due_is_due() {
        let plan = make_time_plan(None);
        assert!(is_time_plan_due(&plan, Utc::now()));
    }

    #[test]
    fn bl4646_inactive_time_plan_not_due() {
        let mut plan = make_time_plan(None);
        plan.is_active = false;
        assert!(!is_time_plan_due(&plan, Utc::now()));
    }

    #[test]
    fn bl4646_counter_plan_due_at_threshold() {
        let plan = make_counter_plan(Some(dec(5000)));
        assert!(is_counter_plan_due(&plan, dec(5000)));
    }

    #[test]
    fn bl4646_counter_plan_not_due_below_threshold() {
        let plan = make_counter_plan(Some(dec(5000)));
        assert!(!is_counter_plan_due(&plan, dec(4999)));
    }

    #[test]
    fn bl4646_counter_plan_no_threshold_triggers_on_positive() {
        let plan = make_counter_plan(None);
        assert!(is_counter_plan_due(&plan, dec(100)));
    }

    #[test]
    fn bl4646_counter_plan_no_threshold_zero_not_due() {
        let plan = make_counter_plan(None);
        assert!(!is_counter_plan_due(&plan, Decimal::ZERO));
    }

    #[test]
    fn bl4646_record_completion_updates_scheduling() {
        let mut plan = make_counter_plan(Some(dec(5000)));
        let now = Utc::now();
        record_plan_completion(&mut plan, now, Some(dec(5000)));
        assert_eq!(plan.last_scheduled_at, Some(now));
        // next_due_counter should advance by cycle_value (5000)
        assert_eq!(plan.next_due_counter, Some(dec(10000)));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #250: Measuring points and counters
// ---------------------------------------------------------------------------

/// A measuring point attached to equipment, carrying an annual estimate for
/// usage-based maintenance scheduling (SAP measuring point / counter).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasuringPoint {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub equipment_id: Uuid,
    pub point_number: String,
    pub counter_unit: String,
    pub readings: Vec<CounterReading>,
    /// Expected annual usage used to estimate due dates.
    pub annual_estimate: f64,
}

/// A single counter reading taken at a point in time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterReading {
    pub recorded_at: NaiveDate,
    pub value: Decimal,
}

/// Record a counter reading on a measuring point, rejecting readings that
/// go backwards relative to the latest recorded value.
pub fn record_me_point_reading(
    point: &mut MeasuringPoint,
    recorded_at: NaiveDate,
    value: Decimal,
) -> Result<()> {
    if let Some(latest) = point.readings.last() {
        if value < latest.value {
            return Err(MaintenanceError::Validation(
                "counter value cannot decrease".into(),
            ));
        }
    }
    point.readings.push(CounterReading { recorded_at, value });
    Ok(())
}

/// Estimate the reading value one year ahead from the recorded history,
/// falling back to the configured annual estimate when history is sparse.
pub fn estimate_annual_usage(point: &MeasuringPoint) -> Decimal {
    if point.readings.len() < 2 {
        return Decimal::from_f64_retain(point.annual_estimate).unwrap_or(Decimal::ZERO);
    }
    let first = &point.readings[0];
    let last = point.readings.last().unwrap();
    let days = (last.recorded_at - first.recorded_at).num_days().max(1);
    let usage = last.value - first.value;
    (usage * Decimal::from(365)).max(Decimal::ZERO) / Decimal::from(days)
}

// ---------------------------------------------------------------------------
// BL4646 — Row #252: Warranty management
// ---------------------------------------------------------------------------

/// A warranty claim against equipment or a purchased item (SAP warranty).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyClaim {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub equipment_id: Uuid,
    pub claim_number: String,
    pub coverage_start: NaiveDate,
    pub coverage_end: NaiveDate,
    pub claim_items: Vec<String>,
    pub claim_date: NaiveDate,
    pub approved: bool,
}

/// Validate that the warranty window is sane.
pub fn validate_warranty_claim(claim: &WarrantyClaim) -> Result<()> {
    if claim.coverage_end < claim.coverage_start {
        return Err(MaintenanceError::Validation(
            "coverage_end cannot precede coverage_start".into(),
        ));
    }
    if claim.claim_items.is_empty() {
        return Err(MaintenanceError::Validation(
            "warranty claim requires at least one claim item".into(),
        ));
    }
    Ok(())
}

/// Check whether a claim date falls inside the warranty coverage window.
pub fn check_warranty_coverage(claim: &WarrantyClaim, on_date: NaiveDate) -> bool {
    on_date >= claim.coverage_start && on_date <= claim.coverage_end
}

/// SQL schema additions for measuring points and warranty claims (idempotent).
pub const MEASURING_WARRANTY_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS pm_measuring_point (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    equipment_id UUID NOT NULL REFERENCES pm_equipment(id),
    point_number TEXT NOT NULL,
    counter_unit TEXT NOT NULL,
    annual_estimate NUMERIC(18,2) NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, equipment_id, point_number)
);
CREATE TABLE IF NOT EXISTS pm_counter_reading (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    measuring_point_id UUID NOT NULL REFERENCES pm_measuring_point(id) ON DELETE CASCADE,
    recorded_at DATE NOT NULL,
    value NUMERIC(18,2) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS pm_warranty_claim (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    equipment_id UUID NOT NULL REFERENCES pm_equipment(id),
    claim_number TEXT NOT NULL,
    coverage_start DATE NOT NULL,
    coverage_end DATE NOT NULL,
    claim_items JSONB NOT NULL DEFAULT '[]',
    claim_date DATE NOT NULL,
    approved BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, claim_number)
);
CREATE INDEX IF NOT EXISTS idx_pm_warranty_claim_tenant ON pm_warranty_claim (tenant_id);
"#;

#[cfg(test)]
mod bl4646_measuring_warranty_tests {
    use super::*;

    fn make_point() -> MeasuringPoint {
        MeasuringPoint {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            equipment_id: Uuid::new_v4(),
            point_number: "MP-001".into(),
            counter_unit: "KM".into(),
            readings: Vec::new(),
            annual_estimate: 20000.0,
        }
    }

    fn make_claim(start: (i32, u32, u32), end: (i32, u32, u32)) -> WarrantyClaim {
        WarrantyClaim {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            equipment_id: Uuid::new_v4(),
            claim_number: "WC-001".into(),
            coverage_start: NaiveDate::from_ymd_opt(start.0, start.1, start.2).unwrap(),
            coverage_end: NaiveDate::from_ymd_opt(end.0, end.1, end.2).unwrap(),
            claim_items: vec!["bearing replacement".into()],
            claim_date: NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
            approved: false,
        }
    }

    #[test]
    fn bl4646_counter_reading_appends() {
        let mut point = make_point();
        record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            Decimal::from(100),
        )
        .unwrap();
        record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            Decimal::from(250),
        )
        .unwrap();
        assert_eq!(point.readings.len(), 2);
    }

    #[test]
    fn bl4646_counter_reading_rejects_decrease() {
        let mut point = make_point();
        record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            Decimal::from(500),
        )
        .unwrap();
        assert!(record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            Decimal::from(300)
        )
        .is_err());
    }

    #[test]
    fn bl4646_annual_estimate_from_history() {
        let mut point = make_point();
        record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            Decimal::from(1000),
        )
        .unwrap();
        record_me_point_reading(
            &mut point,
            NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
            Decimal::from(3000),
        )
        .unwrap();
        // 2000 over 181 days -> ~4033 per year
        let est = estimate_annual_usage(&point);
        assert!(est > Decimal::from(4000) && est < Decimal::from(4100));
    }

    #[test]
    fn bl4646_annual_estimate_fallback_when_sparse() {
        let point = make_point();
        assert_eq!(estimate_annual_usage(&point), Decimal::from(20000));
    }

    #[test]
    fn bl4646_warranty_coverage_in_window() {
        let claim = make_claim((2026, 1, 1), (2026, 12, 31));
        assert!(check_warranty_coverage(
            &claim,
            NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()
        ));
        assert!(check_warranty_coverage(
            &claim,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
        ));
    }

    #[test]
    fn bl4646_warranty_coverage_outside_window() {
        let claim = make_claim((2026, 1, 1), (2026, 12, 31));
        assert!(!check_warranty_coverage(
            &claim,
            NaiveDate::from_ymd_opt(2025, 6, 1).unwrap()
        ));
        assert!(!check_warranty_coverage(
            &claim,
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        ));
    }

    #[test]
    fn bl4646_warranty_validation() {
        let mut claim = make_claim((2026, 12, 31), (2026, 1, 1));
        assert!(validate_warranty_claim(&claim).is_err());
        claim = make_claim((2026, 1, 1), (2026, 12, 31));
        claim.claim_items.clear();
        assert!(validate_warranty_claim(&claim).is_err());
        claim.claim_items.push("screen".into());
        assert!(validate_warranty_claim(&claim).is_ok());
    }

    #[test]
    fn bl4646_measuring_warranty_schema_embedded() {
        assert!(MEASURING_WARRANTY_SCHEMA_SQL.contains("pm_measuring_point"));
        assert!(MEASURING_WARRANTY_SCHEMA_SQL.contains("pm_counter_reading"));
        assert!(MEASURING_WARRANTY_SCHEMA_SQL.contains("pm_warranty_claim"));
        assert!(MEASURING_WARRANTY_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }
}
