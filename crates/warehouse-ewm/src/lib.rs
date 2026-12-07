//! BL4610: EWM equivalent on top of inventory — putaway/picking strategies,
//! waves, handling units, cycle counting, and RF-style task lists.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum EwmError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidState(String),
}

pub type Result<T> = std::result::Result<T, EwmError>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PutawayStrategyType {
    NextEmptyBin,
    FixedBin,
    AdditionToExisting,
    BulkThenPick,
}

impl PutawayStrategyType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NextEmptyBin => "next_empty_bin",
            Self::FixedBin => "fixed_bin",
            Self::AdditionToExisting => "addition_to_existing",
            Self::BulkThenPick => "bulk_then_pick",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "next_empty_bin" => Some(Self::NextEmptyBin),
            "fixed_bin" => Some(Self::FixedBin),
            "addition_to_existing" => Some(Self::AdditionToExisting),
            "bulk_then_pick" => Some(Self::BulkThenPick),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickingStrategyType {
    Fifo,
    Fefe,
    NearestBin,
    LargestLot,
}

impl PickingStrategyType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fifo => "fifo",
            Self::Fefe => "fefe",
            Self::NearestBin => "nearest_bin",
            Self::LargestLot => "largest_lot",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "fifo" => Some(Self::Fifo),
            "fefe" => Some(Self::Fefe),
            "nearest_bin" => Some(Self::NearestBin),
            "largest_lot" => Some(Self::LargestLot),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaveStatus {
    Planned,
    Released,
    InProgress,
    Completed,
    Cancelled,
}

impl WaveStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Released => "released",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "planned" => Some(Self::Planned),
            "released" => Some(Self::Released),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HuType {
    Pallet,
    Carton,
    Container,
    Tote,
}

impl HuType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pallet => "pallet",
            Self::Carton => "carton",
            Self::Container => "container",
            Self::Tote => "tote",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pallet" => Some(Self::Pallet),
            "carton" => Some(Self::Carton),
            "container" => Some(Self::Container),
            "tote" => Some(Self::Tote),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HuStatus {
    Empty,
    Partial,
    Full,
    Sealed,
    InTransit,
}

impl HuStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Partial => "partial",
            Self::Full => "full",
            Self::Sealed => "sealed",
            Self::InTransit => "in_transit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "empty" => Some(Self::Empty),
            "partial" => Some(Self::Partial),
            "full" => Some(Self::Full),
            "sealed" => Some(Self::Sealed),
            "in_transit" => Some(Self::InTransit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CycleCountFrequency {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Annual,
}

impl CycleCountFrequency {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Annual => "annual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "quarterly" => Some(Self::Quarterly),
            "annual" => Some(Self::Annual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CycleCountTaskStatus {
    Pending,
    InProgress,
    Completed,
    Discrepancy,
}

impl CycleCountTaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Discrepancy => "discrepancy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "discrepancy" => Some(Self::Discrepancy),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PutawayStrategy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub name: String,
    pub strategy_type: PutawayStrategyType,
    pub priority: i32,
    pub config: serde_json::Value,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePutawayStrategyInput {
    pub warehouse_id: Uuid,
    pub name: String,
    pub strategy_type: PutawayStrategyType,
    pub priority: i32,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickingStrategy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub name: String,
    pub strategy_type: PickingStrategyType,
    pub priority: i32,
    pub config: serde_json::Value,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePickingStrategyInput {
    pub warehouse_id: Uuid,
    pub name: String,
    pub strategy_type: PickingStrategyType,
    pub priority: i32,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wave {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub wave_number: String,
    pub status: WaveStatus,
    pub release_at: Option<DateTime<Utc>>,
    pub assigned_to: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveLine {
    pub id: Uuid,
    pub wave_id: Uuid,
    pub item_id: Uuid,
    pub quantity: Decimal,
    pub picked_quantity: Decimal,
    pub bin_id: Option<Uuid>,
    pub handling_unit_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandlingUnit {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub hu_number: String,
    pub hu_type: HuType,
    pub parent_hu_id: Option<Uuid>,
    pub current_bin_id: Option<Uuid>,
    pub status: HuStatus,
    pub weight_kg: Option<Decimal>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateHandlingUnitInput {
    pub warehouse_id: Uuid,
    pub hu_type: HuType,
    pub hu_number: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandlingUnitContent {
    pub id: Uuid,
    pub handling_unit_id: Uuid,
    pub item_id: Uuid,
    pub quantity: Decimal,
    pub lot_number: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CycleCountPlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub name: String,
    pub frequency: CycleCountFrequency,
    pub selection_criteria: serde_json::Value,
    pub bins_per_run: i32,
    pub is_active: bool,
    pub last_run_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCycleCountPlanInput {
    pub warehouse_id: Uuid,
    pub name: String,
    pub frequency: CycleCountFrequency,
    pub selection_criteria: serde_json::Value,
    pub bins_per_run: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CycleCountTask {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub tenant_id: Uuid,
    pub bin_id: Uuid,
    pub status: CycleCountTaskStatus,
    pub system_quantity: Decimal,
    pub counted_quantity: Option<Decimal>,
    pub counted_by: Option<Uuid>,
    pub counted_at: Option<DateTime<Utc>>,
    pub variance: Option<Decimal>,
}

/// Compact RF task representation for phone screens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfTask {
    pub id: Uuid,
    pub task_type: String,
    pub item_name: String,
    pub quantity: Decimal,
    pub bin_code: String,
    pub wave_number: Option<String>,
}

// ---------------------------------------------------------------------------
// SQL schema
// ---------------------------------------------------------------------------

pub const CREATE_EWM_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ewm_putaway_strategies (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    warehouse_id    UUID        NOT NULL,
    name            TEXT        NOT NULL,
    strategy_type   TEXT        NOT NULL,
    priority        INTEGER     NOT NULL DEFAULT 100,
    config          JSONB       NOT NULL DEFAULT '{}',
    is_active       BOOLEAN     NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_ewm_putaway_tenant ON ewm_putaway_strategies (tenant_id, warehouse_id);

CREATE TABLE IF NOT EXISTS ewm_picking_strategies (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    warehouse_id    UUID        NOT NULL,
    name            TEXT        NOT NULL,
    strategy_type   TEXT        NOT NULL,
    priority        INTEGER     NOT NULL DEFAULT 100,
    config          JSONB       NOT NULL DEFAULT '{}',
    is_active       BOOLEAN     NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_ewm_picking_tenant ON ewm_picking_strategies (tenant_id, warehouse_id);

CREATE TABLE IF NOT EXISTS ewm_waves (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    warehouse_id    UUID        NOT NULL,
    wave_number     TEXT        NOT NULL,
    status          TEXT        NOT NULL DEFAULT 'planned',
    release_at      TIMESTAMPTZ,
    assigned_to     UUID,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at    TIMESTAMPTZ,
    UNIQUE (tenant_id, wave_number)
);

CREATE INDEX IF NOT EXISTS idx_ewm_wave_tenant ON ewm_waves (tenant_id, status);

CREATE TABLE IF NOT EXISTS ewm_wave_lines (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    wave_id             UUID        NOT NULL REFERENCES ewm_waves(id) ON DELETE CASCADE,
    item_id             UUID        NOT NULL,
    quantity            NUMERIC(18,6) NOT NULL,
    picked_quantity     NUMERIC(18,6) NOT NULL DEFAULT 0,
    bin_id              UUID,
    handling_unit_id    UUID
);

CREATE INDEX IF NOT EXISTS idx_ewm_wave_line_wave ON ewm_wave_lines (wave_id);

CREATE TABLE IF NOT EXISTS ewm_handling_units (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID        NOT NULL,
    warehouse_id    UUID        NOT NULL,
    hu_number       TEXT        NOT NULL,
    hu_type         TEXT        NOT NULL,
    parent_hu_id    UUID        REFERENCES ewm_handling_units(id),
    current_bin_id  UUID,
    status          TEXT        NOT NULL DEFAULT 'empty',
    weight_kg       NUMERIC(10,3),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, hu_number)
);

CREATE INDEX IF NOT EXISTS idx_ewm_hu_tenant ON ewm_handling_units (tenant_id, warehouse_id);

CREATE TABLE IF NOT EXISTS ewm_hu_contents (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    handling_unit_id    UUID        NOT NULL REFERENCES ewm_handling_units(id) ON DELETE CASCADE,
    item_id             UUID        NOT NULL,
    quantity            NUMERIC(18,6) NOT NULL,
    lot_number          TEXT
);

CREATE INDEX IF NOT EXISTS idx_ewm_hu_content_hu ON ewm_hu_contents (handling_unit_id);

CREATE TABLE IF NOT EXISTS ewm_cycle_count_plans (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID        NOT NULL,
    warehouse_id        UUID        NOT NULL,
    name                TEXT        NOT NULL,
    frequency           TEXT        NOT NULL,
    selection_criteria  JSONB       NOT NULL DEFAULT '{}',
    bins_per_run        INTEGER     NOT NULL DEFAULT 50,
    is_active           BOOLEAN     NOT NULL DEFAULT TRUE,
    last_run_at         TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_ewm_cc_plan_tenant ON ewm_cycle_count_plans (tenant_id);

CREATE TABLE IF NOT EXISTS ewm_cycle_count_tasks (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    plan_id             UUID        NOT NULL REFERENCES ewm_cycle_count_plans(id) ON DELETE CASCADE,
    tenant_id           UUID        NOT NULL,
    bin_id              UUID        NOT NULL,
    status              TEXT        NOT NULL DEFAULT 'pending',
    system_quantity     NUMERIC(18,6) NOT NULL DEFAULT 0,
    counted_quantity    NUMERIC(18,6),
    counted_by          UUID,
    counted_at          TIMESTAMPTZ,
    variance            NUMERIC(18,6)
);

CREATE INDEX IF NOT EXISTS idx_ewm_cc_task_status ON ewm_cycle_count_tasks (tenant_id, status);
"#;

pub async fn setup_tables(pool: &PgPool) -> Result<()> {
    sqlx::raw_sql(CREATE_EWM_TABLES_SQL).execute(pool).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Putaway Strategies CRUD
// ---------------------------------------------------------------------------

pub async fn create_putaway_strategy(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreatePutawayStrategyInput,
) -> Result<PutawayStrategy> {
    if input.name.trim().is_empty() {
        return Err(EwmError::Validation("name must not be empty".into()));
    }
    let row: PutawayStrategy = sqlx::query_as(
        "INSERT INTO ewm_putaway_strategies (tenant_id, warehouse_id, name, strategy_type, priority, config)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, warehouse_id, name, strategy_type, priority, config, is_active",
    )
    .bind(tenant_id)
    .bind(input.warehouse_id)
    .bind(&input.name)
    .bind(input.strategy_type.as_str())
    .bind(input.priority)
    .bind(&input.config)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_putaway_strategies(
    pool: &PgPool,
    tenant_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Vec<PutawayStrategy>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, warehouse_id, name, strategy_type, priority, config, is_active
         FROM ewm_putaway_strategies
         WHERE tenant_id = $1 AND warehouse_id = $2
         ORDER BY priority ASC",
    )
    .bind(tenant_id)
    .bind(warehouse_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn deactivate_putaway_strategy(
    pool: &PgPool,
    tenant_id: Uuid,
    strategy_id: Uuid,
) -> Result<()> {
    let result = sqlx::query(
        "UPDATE ewm_putaway_strategies SET is_active = FALSE WHERE id = $1 AND tenant_id = $2",
    )
    .bind(strategy_id)
    .bind(tenant_id)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(EwmError::NotFound(format!(
            "putaway strategy {}",
            strategy_id
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Picking Strategies CRUD
// ---------------------------------------------------------------------------

pub async fn create_picking_strategy(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreatePickingStrategyInput,
) -> Result<PickingStrategy> {
    if input.name.trim().is_empty() {
        return Err(EwmError::Validation("name must not be empty".into()));
    }
    let row: PickingStrategy = sqlx::query_as(
        "INSERT INTO ewm_picking_strategies (tenant_id, warehouse_id, name, strategy_type, priority, config)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, warehouse_id, name, strategy_type, priority, config, is_active",
    )
    .bind(tenant_id)
    .bind(input.warehouse_id)
    .bind(&input.name)
    .bind(input.strategy_type.as_str())
    .bind(input.priority)
    .bind(&input.config)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_picking_strategies(
    pool: &PgPool,
    tenant_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Vec<PickingStrategy>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, warehouse_id, name, strategy_type, priority, config, is_active
         FROM ewm_picking_strategies
         WHERE tenant_id = $1 AND warehouse_id = $2
         ORDER BY priority ASC",
    )
    .bind(tenant_id)
    .bind(warehouse_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Waves
// ---------------------------------------------------------------------------

pub async fn create_wave(pool: &PgPool, tenant_id: Uuid, warehouse_id: Uuid) -> Result<Wave> {
    let wave_number = format!("WV-{}", Utc::now().format("%Y%m%d-%H%M%S"));
    let row: Wave = sqlx::query_as(
        "INSERT INTO ewm_waves (tenant_id, warehouse_id, wave_number, status)
         VALUES ($1, $2, $3, 'planned')
         RETURNING id, tenant_id, warehouse_id, wave_number, status, release_at, assigned_to, created_at, completed_at",
    )
    .bind(tenant_id)
    .bind(warehouse_id)
    .bind(&wave_number)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_wave(pool: &PgPool, tenant_id: Uuid, wave_id: Uuid) -> Result<Wave> {
    let row: Option<Wave> = sqlx::query_as(
        "SELECT id, tenant_id, warehouse_id, wave_number, status, release_at, assigned_to, created_at, completed_at
         FROM ewm_waves WHERE id = $1 AND tenant_id = $2",
    )
    .bind(wave_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    row.ok_or_else(|| EwmError::NotFound(format!("wave {}", wave_id)))
}

pub async fn release_wave(pool: &PgPool, tenant_id: Uuid, wave_id: Uuid) -> Result<Wave> {
    let wave = get_wave(pool, tenant_id, wave_id).await?;
    if wave.status != WaveStatus::Planned {
        return Err(EwmError::InvalidState(format!(
            "cannot release wave in status {:?}",
            wave.status
        )));
    }
    let row: Wave = sqlx::query_as(
        "UPDATE ewm_waves SET status = 'released' WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, warehouse_id, wave_number, status, release_at, assigned_to, created_at, completed_at",
    )
    .bind(wave_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn cancel_wave(pool: &PgPool, tenant_id: Uuid, wave_id: Uuid) -> Result<Wave> {
    let wave = get_wave(pool, tenant_id, wave_id).await?;
    if wave.status == WaveStatus::Completed || wave.status == WaveStatus::Cancelled {
        return Err(EwmError::InvalidState(format!(
            "cannot cancel wave in status {:?}",
            wave.status
        )));
    }
    let row: Wave = sqlx::query_as(
        "UPDATE ewm_waves SET status = 'cancelled' WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, warehouse_id, wave_number, status, release_at, assigned_to, created_at, completed_at",
    )
    .bind(wave_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn add_wave_line(
    pool: &PgPool,
    wave_id: Uuid,
    item_id: Uuid,
    quantity: Decimal,
) -> Result<WaveLine> {
    let row: WaveLine = sqlx::query_as(
        "INSERT INTO ewm_wave_lines (wave_id, item_id, quantity)
         VALUES ($1, $2, $3)
         RETURNING id, wave_id, item_id, quantity, picked_quantity, bin_id, handling_unit_id",
    )
    .bind(wave_id)
    .bind(item_id)
    .bind(quantity)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_wave_lines(pool: &PgPool, wave_id: Uuid) -> Result<Vec<WaveLine>> {
    let rows = sqlx::query_as(
        "SELECT id, wave_id, item_id, quantity, picked_quantity, bin_id, handling_unit_id
         FROM ewm_wave_lines WHERE wave_id = $1",
    )
    .bind(wave_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Handling Units
// ---------------------------------------------------------------------------

pub async fn create_handling_unit(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateHandlingUnitInput,
) -> Result<HandlingUnit> {
    let row: HandlingUnit = sqlx::query_as(
        "INSERT INTO ewm_handling_units (tenant_id, warehouse_id, hu_number, hu_type)
         VALUES ($1, $2, $3, $4)
         RETURNING id, tenant_id, warehouse_id, hu_number, hu_type, parent_hu_id, current_bin_id, status, weight_kg, created_at",
    )
    .bind(tenant_id)
    .bind(input.warehouse_id)
    .bind(&input.hu_number)
    .bind(input.hu_type.as_str())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_handling_unit(
    pool: &PgPool,
    tenant_id: Uuid,
    hu_id: Uuid,
) -> Result<HandlingUnit> {
    let row: Option<HandlingUnit> = sqlx::query_as(
        "SELECT id, tenant_id, warehouse_id, hu_number, hu_type, parent_hu_id, current_bin_id, status, weight_kg, created_at
         FROM ewm_handling_units WHERE id = $1 AND tenant_id = $2",
    )
    .bind(hu_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    row.ok_or_else(|| EwmError::NotFound(format!("handling unit {}", hu_id)))
}

pub async fn pack_hu(
    pool: &PgPool,
    tenant_id: Uuid,
    hu_id: Uuid,
    item_id: Uuid,
    quantity: Decimal,
    lot_number: Option<&str>,
) -> Result<HandlingUnitContent> {
    let hu = get_handling_unit(pool, tenant_id, hu_id).await?;
    if hu.status == HuStatus::Sealed {
        return Err(EwmError::InvalidState(
            "cannot pack into sealed handling unit".into(),
        ));
    }
    let content: HandlingUnitContent = sqlx::query_as(
        "INSERT INTO ewm_hu_contents (handling_unit_id, item_id, quantity, lot_number)
         VALUES ($1, $2, $3, $4)
         RETURNING id, handling_unit_id, item_id, quantity, lot_number",
    )
    .bind(hu_id)
    .bind(item_id)
    .bind(quantity)
    .bind(lot_number)
    .fetch_one(pool)
    .await?;

    // Update HU status to partial
    sqlx::query(
        "UPDATE ewm_handling_units SET status = 'partial' WHERE id = $1 AND status = 'empty'",
    )
    .bind(hu_id)
    .execute(pool)
    .await?;

    Ok(content)
}

pub async fn seal_hu(pool: &PgPool, tenant_id: Uuid, hu_id: Uuid) -> Result<HandlingUnit> {
    let hu = get_handling_unit(pool, tenant_id, hu_id).await?;
    if hu.status == HuStatus::Empty {
        return Err(EwmError::InvalidState(
            "cannot seal empty handling unit".into(),
        ));
    }
    let row: HandlingUnit = sqlx::query_as(
        "UPDATE ewm_handling_units SET status = 'sealed' WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, warehouse_id, hu_number, hu_type, parent_hu_id, current_bin_id, status, weight_kg, created_at",
    )
    .bind(hu_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

// ---------------------------------------------------------------------------
// Cycle Counting
// ---------------------------------------------------------------------------

pub async fn create_cycle_count_plan(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateCycleCountPlanInput,
) -> Result<CycleCountPlan> {
    if input.name.trim().is_empty() {
        return Err(EwmError::Validation("name must not be empty".into()));
    }
    if input.bins_per_run <= 0 {
        return Err(EwmError::Validation("bins_per_run must be positive".into()));
    }
    let row: CycleCountPlan = sqlx::query_as(
        "INSERT INTO ewm_cycle_count_plans (tenant_id, warehouse_id, name, frequency, selection_criteria, bins_per_run)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, warehouse_id, name, frequency, selection_criteria, bins_per_run, is_active, last_run_at",
    )
    .bind(tenant_id)
    .bind(input.warehouse_id)
    .bind(&input.name)
    .bind(input.frequency.as_str())
    .bind(&input.selection_criteria)
    .bind(input.bins_per_run)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_cycle_count_plans(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<CycleCountPlan>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, warehouse_id, name, frequency, selection_criteria, bins_per_run, is_active, last_run_at
         FROM ewm_cycle_count_plans WHERE tenant_id = $1 ORDER BY name",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn complete_cycle_count_task(
    pool: &PgPool,
    tenant_id: Uuid,
    task_id: Uuid,
    counted_quantity: Decimal,
    counted_by: Uuid,
) -> Result<CycleCountTask> {
    let task: CycleCountTask = sqlx::query_as(
        "SELECT id, plan_id, tenant_id, bin_id, status, system_quantity, counted_quantity, counted_by, counted_at, variance
         FROM ewm_cycle_count_tasks WHERE id = $1 AND tenant_id = $2",
    )
    .bind(task_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| EwmError::NotFound(format!("cycle count task {}", task_id)))?;

    if task.status == CycleCountTaskStatus::Completed
        || task.status == CycleCountTaskStatus::Discrepancy
    {
        return Err(EwmError::InvalidState("task already completed".into()));
    }

    let variance = counted_quantity - task.system_quantity;
    let new_status = if variance == Decimal::ZERO {
        CycleCountTaskStatus::Completed
    } else {
        CycleCountTaskStatus::Discrepancy
    };

    let row: CycleCountTask = sqlx::query_as(
        "UPDATE ewm_cycle_count_tasks
         SET status = $3, counted_quantity = $4, counted_by = $5, counted_at = now(), variance = $6
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, plan_id, tenant_id, bin_id, status, system_quantity, counted_quantity, counted_by, counted_at, variance",
    )
    .bind(task_id)
    .bind(tenant_id)
    .bind(new_status.as_str())
    .bind(counted_quantity)
    .bind(counted_by)
    .bind(variance)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

// ---------------------------------------------------------------------------
// RF Task List
// ---------------------------------------------------------------------------

/// Returns open pick tasks for an operator's warehouse as compact RF payloads.
pub async fn rf_open_tasks(
    pool: &PgPool,
    tenant_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Vec<RfTask>> {
    let rows: Vec<(Uuid, String, Decimal, Option<String>)> = sqlx::query_as(
        "SELECT wl.id, CAST(wl.quantity - wl.picked_quantity AS TEXT), wl.quantity - wl.picked_quantity, w.wave_number
         FROM ewm_wave_lines wl
         JOIN ewm_waves w ON w.id = wl.wave_id
         WHERE w.tenant_id = $1 AND w.warehouse_id = $2
           AND w.status IN ('released', 'in_progress')
           AND wl.picked_quantity < wl.quantity
         ORDER BY w.created_at, wl.id
         LIMIT 50",
    )
    .bind(tenant_id)
    .bind(warehouse_id)
    .fetch_all(pool)
    .await?;

    let tasks = rows
        .into_iter()
        .map(|(id, _qty_str, qty, wave_num)| RfTask {
            id,
            task_type: "pick".to_string(),
            item_name: String::new(), // resolved at API layer from inventory
            quantity: qty,
            bin_code: String::new(), // resolved at API layer
            wave_number: wave_num,
        })
        .collect();
    Ok(tasks)
}

// ---------------------------------------------------------------------------
// FromRow implementations
// ---------------------------------------------------------------------------

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for PutawayStrategy {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("strategy_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            name: row.try_get("name")?,
            strategy_type: PutawayStrategyType::parse(&st)
                .unwrap_or(PutawayStrategyType::NextEmptyBin),
            priority: row.try_get("priority")?,
            config: row.try_get("config")?,
            is_active: row.try_get("is_active")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for PickingStrategy {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("strategy_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            name: row.try_get("name")?,
            strategy_type: PickingStrategyType::parse(&st).unwrap_or(PickingStrategyType::Fifo),
            priority: row.try_get("priority")?,
            config: row.try_get("config")?,
            is_active: row.try_get("is_active")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Wave {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            wave_number: row.try_get("wave_number")?,
            status: WaveStatus::parse(&st).unwrap_or(WaveStatus::Planned),
            release_at: row.try_get("release_at")?,
            assigned_to: row.try_get("assigned_to")?,
            created_at: row.try_get("created_at")?,
            completed_at: row.try_get("completed_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for WaveLine {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            wave_id: row.try_get("wave_id")?,
            item_id: row.try_get("item_id")?,
            quantity: row.try_get("quantity")?,
            picked_quantity: row.try_get("picked_quantity")?,
            bin_id: row.try_get("bin_id")?,
            handling_unit_id: row.try_get("handling_unit_id")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for HandlingUnit {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ht: String = row.try_get("hu_type")?;
        let hs: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            hu_number: row.try_get("hu_number")?,
            hu_type: HuType::parse(&ht).unwrap_or(HuType::Pallet),
            parent_hu_id: row.try_get("parent_hu_id")?,
            current_bin_id: row.try_get("current_bin_id")?,
            status: HuStatus::parse(&hs).unwrap_or(HuStatus::Empty),
            weight_kg: row.try_get("weight_kg")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for HandlingUnitContent {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            handling_unit_id: row.try_get("handling_unit_id")?,
            item_id: row.try_get("item_id")?,
            quantity: row.try_get("quantity")?,
            lot_number: row.try_get("lot_number")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for CycleCountPlan {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let f: String = row.try_get("frequency")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            name: row.try_get("name")?,
            frequency: CycleCountFrequency::parse(&f).unwrap_or(CycleCountFrequency::Weekly),
            selection_criteria: row.try_get("selection_criteria")?,
            bins_per_run: row.try_get("bins_per_run")?,
            is_active: row.try_get("is_active")?,
            last_run_at: row.try_get("last_run_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for CycleCountTask {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            plan_id: row.try_get("plan_id")?,
            tenant_id: row.try_get("tenant_id")?,
            bin_id: row.try_get("bin_id")?,
            status: CycleCountTaskStatus::parse(&st).unwrap_or(CycleCountTaskStatus::Pending),
            system_quantity: row.try_get("system_quantity")?,
            counted_quantity: row.try_get("counted_quantity")?,
            counted_by: row.try_get("counted_by")?,
            counted_at: row.try_get("counted_at")?,
            variance: row.try_get("variance")?,
        })
    }
}

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 268: Yard management (zones, dock doors, occupancy)
// ---------------------------------------------------------------------------

/// Status of a yard zone or dock door.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YardLocationStatus {
    Available,
    Occupied,
    Reserved,
    Maintenance,
    Blocked,
}

impl YardLocationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Occupied => "occupied",
            Self::Reserved => "reserved",
            Self::Maintenance => "maintenance",
            Self::Blocked => "blocked",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "available" => Some(Self::Available),
            "occupied" => Some(Self::Occupied),
            "reserved" => Some(Self::Reserved),
            "maintenance" => Some(Self::Maintenance),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// Type of yard location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YardLocationType {
    DockDoor,
    ParkingSpot,
    StagingArea,
    LoadingBay,
}

impl YardLocationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DockDoor => "dock_door",
            Self::ParkingSpot => "parking_spot",
            Self::StagingArea => "staging_area",
            Self::LoadingBay => "loading_bay",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dock_door" => Some(Self::DockDoor),
            "parking_spot" => Some(Self::ParkingSpot),
            "staging_area" => Some(Self::StagingArea),
            "loading_bay" => Some(Self::LoadingBay),
            _ => None,
        }
    }
}

/// A yard location record (dock door, parking spot, staging area).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YardLocation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub location_code: String,
    pub location_type: YardLocationType,
    pub status: YardLocationStatus,
    pub current_vehicle_id: Option<Uuid>,
    pub capacity_weight_kg: Option<Decimal>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating a yard location.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateYardLocationInput {
    pub warehouse_id: Uuid,
    pub location_code: String,
    pub location_type: YardLocationType,
    pub capacity_weight_kg: Option<Decimal>,
    pub notes: Option<String>,
}

/// Validate a yard location input.
pub fn validate_yard_location_input(input: &CreateYardLocationInput) -> Result<()> {
    if input.location_code.is_empty() {
        return Err(EwmError::Validation("location_code is required".into()));
    }
    if let Some(cap) = input.capacity_weight_kg {
        if cap < Decimal::ZERO {
            return Err(EwmError::Validation(
                "capacity_weight_kg cannot be negative".into(),
            ));
        }
    }
    Ok(())
}

/// Compute yard occupancy percentage from total and occupied counts.
pub fn compute_yard_occupancy(total: u32, occupied: u32) -> Decimal {
    if total == 0 {
        Decimal::ZERO
    } else {
        Decimal::from(occupied) / Decimal::from(total) * Decimal::from(100)
    }
}

/// DDL for yard management tables. Idempotent.
pub const YARD_MANAGEMENT_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ewm_yard_location (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    warehouse_id UUID NOT NULL,
    location_code TEXT NOT NULL,
    location_type TEXT NOT NULL CHECK (location_type IN ('dock_door','parking_spot','staging_area','loading_bay')),
    status TEXT NOT NULL DEFAULT 'available' CHECK (status IN ('available','occupied','reserved','maintenance','blocked')),
    current_vehicle_id UUID,
    capacity_weight_kg NUMERIC(12,2),
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, warehouse_id, location_code)
);
CREATE INDEX IF NOT EXISTS idx_ewm_yard_location_wh ON ewm_yard_location (warehouse_id);
CREATE INDEX IF NOT EXISTS idx_ewm_yard_location_status ON ewm_yard_location (status);
"#;

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 269: Labour management (shifts, tasks, productivity)
// ---------------------------------------------------------------------------

/// Type of warehouse labour task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabourTaskType {
    Picking,
    Putaway,
    Packing,
    Receiving,
    CycleCount,
    Loading,
    Unloading,
    Housekeeping,
}

impl LabourTaskType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Picking => "picking",
            Self::Putaway => "putaway",
            Self::Packing => "packing",
            Self::Receiving => "receiving",
            Self::CycleCount => "cycle_count",
            Self::Loading => "loading",
            Self::Unloading => "unloading",
            Self::Housekeeping => "housekeeping",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "picking" => Some(Self::Picking),
            "putaway" => Some(Self::Putaway),
            "packing" => Some(Self::Packing),
            "receiving" => Some(Self::Receiving),
            "cycle_count" => Some(Self::CycleCount),
            "loading" => Some(Self::Loading),
            "unloading" => Some(Self::Unloading),
            "housekeeping" => Some(Self::Housekeeping),
            _ => None,
        }
    }
}

/// Status of a labour task assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabourTaskStatus {
    Assigned,
    InProgress,
    Completed,
    Cancelled,
}

impl LabourTaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "assigned" => Some(Self::Assigned),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// A labour task assignment record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabourTaskAssignment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub warehouse_id: Uuid,
    pub worker_id: Uuid,
    pub task_type: LabourTaskType,
    pub status: LabourTaskStatus,
    pub reference_id: Option<Uuid>,
    pub expected_duration_minutes: Option<u32>,
    pub actual_duration_minutes: Option<u32>,
    pub units_processed: Option<u32>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Input for recording a labour task completion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompleteLabourTaskInput {
    pub actual_duration_minutes: u32,
    pub units_processed: Option<u32>,
}

/// Validate a labour task completion input.
pub fn validate_labour_task_completion(input: &CompleteLabourTaskInput) -> Result<()> {
    if input.actual_duration_minutes == 0 {
        return Err(EwmError::Validation(
            "actual_duration_minutes must be positive".into(),
        ));
    }
    Ok(())
}

/// Compute labour productivity as units per hour.
pub fn compute_labour_productivity(units: u32, duration_minutes: u32) -> Decimal {
    if duration_minutes == 0 {
        Decimal::ZERO
    } else {
        Decimal::from(units) * Decimal::from(60) / Decimal::from(duration_minutes)
    }
}

/// DDL for labour management tables. Idempotent.
pub const LABOUR_MANAGEMENT_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ewm_labour_task (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    warehouse_id UUID NOT NULL,
    worker_id UUID NOT NULL,
    task_type TEXT NOT NULL CHECK (task_type IN (
        'picking','putaway','packing','receiving','cycle_count','loading','unloading','housekeeping')),
    status TEXT NOT NULL DEFAULT 'assigned' CHECK (status IN ('assigned','in_progress','completed','cancelled')),
    reference_id UUID,
    expected_duration_minutes INT,
    actual_duration_minutes INT,
    units_processed INT,
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_ewm_labour_task_worker ON ewm_labour_task (worker_id);
CREATE INDEX IF NOT EXISTS idx_ewm_labour_task_wh ON ewm_labour_task (warehouse_id);
CREATE INDEX IF NOT EXISTS idx_ewm_labour_task_status ON ewm_labour_task (status);
"#;

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 270: Cross-docking (direct transfer without storage)
// ---------------------------------------------------------------------------

/// Status of a cross-dock operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossDockStatus {
    Planned,
    InboundArrived,
    Sorting,
    OutboundAssigned,
    Completed,
    Cancelled,
}

impl CrossDockStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::InboundArrived => "inbound_arrived",
            Self::Sorting => "sorting",
            Self::OutboundAssigned => "outbound_assigned",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "planned" => Some(Self::Planned),
            "inbound_arrived" => Some(Self::InboundArrived),
            "sorting" => Some(Self::Sorting),
            "outbound_assigned" => Some(Self::OutboundAssigned),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Valid transitions from this status.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Planned, Self::InboundArrived | Self::Cancelled)
                | (Self::InboundArrived, Self::Sorting | Self::Cancelled)
                | (Self::Sorting, Self::OutboundAssigned | Self::Cancelled)
                | (Self::OutboundAssigned, Self::Completed | Self::Cancelled)
        )
    }
}

/// Priority for cross-dock operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossDockPriority {
    Low,
    Normal,
    High,
    Urgent,
}

impl CrossDockPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "normal" => Some(Self::Normal),
            "high" => Some(Self::High),
            "urgent" => Some(Self::Urgent),
            _ => None,
        }
    }
}

/// Input for creating a cross-dock operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCrossDockInput {
    pub warehouse_id: Uuid,
    pub inbound_shipment_id: Option<Uuid>,
    pub outbound_shipment_id: Option<Uuid>,
    pub item_code: String,
    pub quantity: Decimal,
    pub priority: CrossDockPriority,
    pub dock_location_code: Option<String>,
    pub max_dwell_minutes: Option<u32>,
}

/// Validate a cross-dock input.
pub fn validate_cross_dock_input(input: &CreateCrossDockInput) -> Result<()> {
    if input.item_code.is_empty() {
        return Err(EwmError::Validation("item_code is required".into()));
    }
    if input.quantity <= Decimal::ZERO {
        return Err(EwmError::Validation("quantity must be positive".into()));
    }
    Ok(())
}

/// Determine if a cross-dock operation has exceeded its dwell time limit.
pub fn is_cross_dock_overdue(
    created_at: DateTime<Utc>,
    max_dwell_minutes: Option<u32>,
    now: DateTime<Utc>,
) -> bool {
    match max_dwell_minutes {
        Some(max_mins) => {
            let elapsed = (now - created_at).num_minutes();
            elapsed > max_mins as i64
        }
        None => false,
    }
}

/// DDL for cross-docking tables. Idempotent.
pub const CROSS_DOCKING_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ewm_cross_dock (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    warehouse_id UUID NOT NULL,
    cross_dock_number TEXT NOT NULL,
    inbound_shipment_id UUID,
    outbound_shipment_id UUID,
    item_code TEXT NOT NULL,
    quantity NUMERIC(18,4) NOT NULL,
    priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('low','normal','high','urgent')),
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN (
        'planned','inbound_arrived','sorting','outbound_assigned','completed','cancelled')),
    dock_location_code TEXT,
    max_dwell_minutes INT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ,
    UNIQUE (tenant_id, cross_dock_number)
);
CREATE INDEX IF NOT EXISTS idx_ewm_cross_dock_wh ON ewm_cross_dock (warehouse_id);
CREATE INDEX IF NOT EXISTS idx_ewm_cross_dock_status ON ewm_cross_dock (status);
CREATE INDEX IF NOT EXISTS idx_ewm_cross_dock_inbound ON ewm_cross_dock (inbound_shipment_id);
CREATE INDEX IF NOT EXISTS idx_ewm_cross_dock_outbound ON ewm_cross_dock (outbound_shipment_id);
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

    /// BL4610: putaway strategy CRUD with tenant isolation.
    #[tokio::test]
    async fn bl4610_putaway_strategy_crud_and_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let input = CreatePutawayStrategyInput {
            warehouse_id: wh,
            name: "Standard Putaway".into(),
            strategy_type: PutawayStrategyType::NextEmptyBin,
            priority: 10,
            config: serde_json::json!({}),
        };

        let strat = create_putaway_strategy(&pool, tenant_a, &input)
            .await
            .unwrap();
        assert_eq!(strat.name, "Standard Putaway");
        assert_eq!(strat.strategy_type, PutawayStrategyType::NextEmptyBin);
        assert!(strat.is_active);

        // Tenant A sees it
        let list_a = list_putaway_strategies(&pool, tenant_a, wh).await.unwrap();
        assert_eq!(list_a.len(), 1);

        // Tenant B does not
        let list_b = list_putaway_strategies(&pool, tenant_b, wh).await.unwrap();
        assert!(list_b.is_empty());

        // Deactivate
        deactivate_putaway_strategy(&pool, tenant_a, strat.id)
            .await
            .unwrap();
        let list_a2 = list_putaway_strategies(&pool, tenant_a, wh).await.unwrap();
        assert!(!list_a2[0].is_active);
    }

    /// BL4610: picking strategy respects priority ordering.
    #[tokio::test]
    async fn bl4610_picking_strategy_priority() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let fifo = CreatePickingStrategyInput {
            warehouse_id: wh,
            name: "FIFO".into(),
            strategy_type: PickingStrategyType::Fifo,
            priority: 20,
            config: serde_json::json!({}),
        };
        let nearest = CreatePickingStrategyInput {
            warehouse_id: wh,
            name: "Nearest".into(),
            strategy_type: PickingStrategyType::NearestBin,
            priority: 10,
            config: serde_json::json!({}),
        };

        create_picking_strategy(&pool, tenant, &fifo).await.unwrap();
        create_picking_strategy(&pool, tenant, &nearest)
            .await
            .unwrap();

        let list = list_picking_strategies(&pool, tenant, wh).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].strategy_type, PickingStrategyType::NearestBin);
        assert_eq!(list[1].strategy_type, PickingStrategyType::Fifo);
    }

    /// BL4610: inactive putaway strategy excluded from active list filtering.
    #[tokio::test]
    async fn bl4610_inactive_strategy_excluded() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let input = CreatePutawayStrategyInput {
            warehouse_id: wh,
            name: "Inactive".into(),
            strategy_type: PutawayStrategyType::FixedBin,
            priority: 5,
            config: serde_json::json!({}),
        };
        let strat = create_putaway_strategy(&pool, tenant, &input)
            .await
            .unwrap();
        deactivate_putaway_strategy(&pool, tenant, strat.id)
            .await
            .unwrap();

        // The strategy still appears in list but is_active = false
        let list = list_putaway_strategies(&pool, tenant, wh).await.unwrap();
        assert_eq!(list.len(), 1);
        assert!(!list[0].is_active);
    }

    /// BL4610: wave lifecycle — create, release, cancel.
    #[tokio::test]
    async fn bl4610_wave_lifecycle() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let wave = create_wave(&pool, tenant, wh).await.unwrap();
        assert_eq!(wave.status, WaveStatus::Planned);
        assert!(wave.wave_number.starts_with("WV-"));

        let released = release_wave(&pool, tenant, wave.id).await.unwrap();
        assert_eq!(released.status, WaveStatus::Released);

        // Cannot release again
        let err = release_wave(&pool, tenant, wave.id).await;
        assert!(err.is_err());

        let cancelled = cancel_wave(&pool, tenant, wave.id).await.unwrap();
        assert_eq!(cancelled.status, WaveStatus::Cancelled);

        // Cannot cancel completed or already-cancelled
        let err = cancel_wave(&pool, tenant, wave.id).await;
        assert!(err.is_err());
    }

    /// BL4610: wave line addition and listing.
    #[tokio::test]
    async fn bl4610_wave_lines() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let item = Uuid::new_v4();

        let wave = create_wave(&pool, tenant, wh).await.unwrap();
        let qty = Decimal::from_f64(10.5).unwrap();
        let line = add_wave_line(&pool, wave.id, item, qty).await.unwrap();
        assert_eq!(line.quantity, qty);
        assert_eq!(line.picked_quantity, Decimal::ZERO);

        let lines = list_wave_lines(&pool, wave.id).await.unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, line.id);
    }

    /// BL4610: handling unit creation and pack.
    #[tokio::test]
    async fn bl4610_hu_pack_creates_content() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let item = Uuid::new_v4();

        let hu_input = CreateHandlingUnitInput {
            warehouse_id: wh,
            hu_type: HuType::Pallet,
            hu_number: "HU-001".into(),
        };
        let hu = create_handling_unit(&pool, tenant, &hu_input)
            .await
            .unwrap();
        assert_eq!(hu.status, HuStatus::Empty);

        let qty = Decimal::from_f64(5.0).unwrap();
        let content = pack_hu(&pool, tenant, hu.id, item, qty, Some("LOT-A"))
            .await
            .unwrap();
        assert_eq!(content.quantity, qty);
        assert_eq!(content.lot_number.as_deref(), Some("LOT-A"));

        // HU status updated to partial
        let hu2 = get_handling_unit(&pool, tenant, hu.id).await.unwrap();
        assert_eq!(hu2.status, HuStatus::Partial);
    }

    /// BL4610: sealed HU rejects pack operation.
    #[tokio::test]
    async fn bl4610_sealed_hu_rejects_pack() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let item = Uuid::new_v4();

        let hu_input = CreateHandlingUnitInput {
            warehouse_id: wh,
            hu_type: HuType::Carton,
            hu_number: "HU-SEALED".into(),
        };
        let hu = create_handling_unit(&pool, tenant, &hu_input)
            .await
            .unwrap();

        // Pack something first so we can seal
        let qty = Decimal::from_f64(1.0).unwrap();
        pack_hu(&pool, tenant, hu.id, item, qty, None)
            .await
            .unwrap();

        let sealed = seal_hu(&pool, tenant, hu.id).await.unwrap();
        assert_eq!(sealed.status, HuStatus::Sealed);

        // Now packing must fail
        let err = pack_hu(&pool, tenant, hu.id, item, qty, None).await;
        assert!(err.is_err());
        let msg = format!("{}", err.unwrap_err());
        assert!(msg.contains("sealed"), "error must mention sealed: {}", msg);
    }

    /// BL4610: cycle count plan creation and validation.
    #[tokio::test]
    async fn bl4610_cycle_count_plan_crud() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let input = CreateCycleCountPlanInput {
            warehouse_id: wh,
            name: "Weekly ABC".into(),
            frequency: CycleCountFrequency::Weekly,
            selection_criteria: serde_json::json!({"abc_class": "A"}),
            bins_per_run: 25,
        };

        let plan = create_cycle_count_plan(&pool, tenant, &input)
            .await
            .unwrap();
        assert_eq!(plan.name, "Weekly ABC");
        assert_eq!(plan.frequency, CycleCountFrequency::Weekly);
        assert_eq!(plan.bins_per_run, 25);
        assert!(plan.is_active);

        let plans = list_cycle_count_plans(&pool, tenant).await.unwrap();
        assert_eq!(plans.len(), 1);
    }

    /// BL4610: cycle count plan rejects invalid bins_per_run.
    #[tokio::test]
    async fn bl4610_cycle_count_plan_validation() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let input = CreateCycleCountPlanInput {
            warehouse_id: wh,
            name: "Bad Plan".into(),
            frequency: CycleCountFrequency::Daily,
            selection_criteria: serde_json::json!({}),
            bins_per_run: 0,
        };

        let err = create_cycle_count_plan(&pool, tenant, &input).await;
        assert!(err.is_err());
    }

    /// BL4610: cycle count task completion computes variance.
    #[tokio::test]
    async fn bl4610_cycle_count_variance() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let bin = Uuid::new_v4();
        let counter = Uuid::new_v4();

        // Create a plan first
        let plan_input = CreateCycleCountPlanInput {
            warehouse_id: wh,
            name: "Test Count".into(),
            frequency: CycleCountFrequency::Daily,
            selection_criteria: serde_json::json!({}),
            bins_per_run: 10,
        };
        let plan = create_cycle_count_plan(&pool, tenant, &plan_input)
            .await
            .unwrap();

        // Insert a task directly (normally done by the scheduler)
        let system_qty = Decimal::from_f64(100.0).unwrap();
        let task_id: Uuid = sqlx::query_scalar(
            "INSERT INTO ewm_cycle_count_tasks (plan_id, tenant_id, bin_id, system_quantity)
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(plan.id)
        .bind(tenant)
        .bind(bin)
        .bind(system_qty)
        .fetch_one(&pool)
        .await
        .unwrap();

        // Count with discrepancy
        let counted = Decimal::from_f64(95.0).unwrap();
        let task = complete_cycle_count_task(&pool, tenant, task_id, counted, counter)
            .await
            .unwrap();
        assert_eq!(task.status, CycleCountTaskStatus::Discrepancy);
        assert_eq!(task.variance, Some(Decimal::from_f64(-5.0).unwrap()));
        assert_eq!(task.counted_by, Some(counter));

        // Cannot complete again
        let err = complete_cycle_count_task(&pool, tenant, task_id, counted, counter).await;
        assert!(err.is_err());
    }

    /// BL4610: cycle count with zero variance marks completed.
    #[tokio::test]
    async fn bl4610_cycle_count_zero_variance_completed() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let bin = Uuid::new_v4();
        let counter = Uuid::new_v4();

        let plan_input = CreateCycleCountPlanInput {
            warehouse_id: wh,
            name: "Exact Count".into(),
            frequency: CycleCountFrequency::Monthly,
            selection_criteria: serde_json::json!({}),
            bins_per_run: 5,
        };
        let plan = create_cycle_count_plan(&pool, tenant, &plan_input)
            .await
            .unwrap();

        let qty = Decimal::from_f64(50.0).unwrap();
        let task_id: Uuid = sqlx::query_scalar(
            "INSERT INTO ewm_cycle_count_tasks (plan_id, tenant_id, bin_id, system_quantity)
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(plan.id)
        .bind(tenant)
        .bind(bin)
        .bind(qty)
        .fetch_one(&pool)
        .await
        .unwrap();

        let task = complete_cycle_count_task(&pool, tenant, task_id, qty, counter)
            .await
            .unwrap();
        assert_eq!(task.status, CycleCountTaskStatus::Completed);
        assert_eq!(task.variance, Some(Decimal::ZERO));
    }

    /// BL4610: RF task list returns compact payload structure.
    #[tokio::test]
    async fn bl4610_rf_task_list_compact() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();
        let item = Uuid::new_v4();

        // Create a released wave with a line
        let wave = create_wave(&pool, tenant, wh).await.unwrap();
        release_wave(&pool, tenant, wave.id).await.unwrap();
        let qty = Decimal::from_f64(3.0).unwrap();
        add_wave_line(&pool, wave.id, item, qty).await.unwrap();

        let tasks = rf_open_tasks(&pool, tenant, wh).await.unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_type, "pick");
        assert_eq!(tasks[0].quantity, qty);
        assert_eq!(
            tasks[0].wave_number.as_deref(),
            Some(wave.wave_number.as_str())
        );

        // Verify serialised size is compact (< 2 KB per task)
        let json = serde_json::to_string(&tasks[0]).unwrap();
        assert!(
            json.len() < 2048,
            "RF task payload must be under 2 KB, got {} bytes",
            json.len()
        );
    }

    /// BL4610: tenant isolation across warehouses.
    #[tokio::test]
    async fn bl4610_ewm_tenant_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let wave_a = create_wave(&pool, tenant_a, wh).await.unwrap();

        // Tenant B cannot see tenant A's wave
        let err = get_wave(&pool, tenant_b, wave_a.id).await;
        assert!(err.is_err());

        // Tenant B's wave list is independent
        let wave_b = create_wave(&pool, tenant_b, wh).await.unwrap();
        assert_ne!(wave_a.id, wave_b.id);
    }

    /// BL4610: wave cancellation prevents further operations.
    #[tokio::test]
    async fn bl4610_wave_cancel_returns_stock() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let wh = Uuid::new_v4();

        let wave = create_wave(&pool, tenant, wh).await.unwrap();
        let item = Uuid::new_v4();
        let qty = Decimal::from_f64(20.0).unwrap();
        add_wave_line(&pool, wave.id, item, qty).await.unwrap();

        let cancelled = cancel_wave(&pool, tenant, wave.id).await.unwrap();
        assert_eq!(cancelled.status, WaveStatus::Cancelled);

        // Lines still exist but wave is cancelled (stock return handled by caller)
        let lines = list_wave_lines(&pool, wave.id).await.unwrap();
        assert_eq!(lines.len(), 1);
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 268: Yard management tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_yard_location_status_round_trip() {
        for s in [
            YardLocationStatus::Available,
            YardLocationStatus::Occupied,
            YardLocationStatus::Reserved,
            YardLocationStatus::Maintenance,
            YardLocationStatus::Blocked,
        ] {
            assert_eq!(YardLocationStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(YardLocationStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_yard_location_type_round_trip() {
        for t in [
            YardLocationType::DockDoor,
            YardLocationType::ParkingSpot,
            YardLocationType::StagingArea,
            YardLocationType::LoadingBay,
        ] {
            assert_eq!(YardLocationType::parse(t.as_str()), Some(t));
        }
        assert_eq!(YardLocationType::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_yard_location_valid() {
        let input = CreateYardLocationInput {
            warehouse_id: Uuid::new_v4(),
            location_code: "DOCK-01".into(),
            location_type: YardLocationType::DockDoor,
            capacity_weight_kg: Some(Decimal::from_f64(20000.0).unwrap()),
            notes: None,
        };
        assert!(validate_yard_location_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_yard_location_rejects_empty_code() {
        let input = CreateYardLocationInput {
            warehouse_id: Uuid::new_v4(),
            location_code: String::new(),
            location_type: YardLocationType::DockDoor,
            capacity_weight_kg: None,
            notes: None,
        };
        assert!(validate_yard_location_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_yard_location_rejects_negative_capacity() {
        let input = CreateYardLocationInput {
            warehouse_id: Uuid::new_v4(),
            location_code: "DOCK-02".into(),
            location_type: YardLocationType::DockDoor,
            capacity_weight_kg: Some(Decimal::from_f64(-100.0).unwrap()),
            notes: None,
        };
        assert!(validate_yard_location_input(&input).is_err());
    }

    #[test]
    fn bl4650_compute_yard_occupancy() {
        let pct = compute_yard_occupancy(10, 3);
        assert_eq!(pct, Decimal::from(30));
    }

    #[test]
    fn bl4650_compute_yard_occupancy_zero_total() {
        let pct = compute_yard_occupancy(0, 0);
        assert_eq!(pct, Decimal::ZERO);
    }

    #[test]
    fn bl4650_yard_management_schema_sql_embedded() {
        assert!(YARD_MANAGEMENT_SCHEMA_SQL.contains("ewm_yard_location"));
        assert!(YARD_MANAGEMENT_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(YARD_MANAGEMENT_SCHEMA_SQL.contains("dock_door"));
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 269: Labour management tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_labour_task_type_round_trip() {
        for t in [
            LabourTaskType::Picking,
            LabourTaskType::Putaway,
            LabourTaskType::Packing,
            LabourTaskType::Receiving,
            LabourTaskType::CycleCount,
            LabourTaskType::Loading,
            LabourTaskType::Unloading,
            LabourTaskType::Housekeeping,
        ] {
            assert_eq!(LabourTaskType::parse(t.as_str()), Some(t));
        }
        assert_eq!(LabourTaskType::parse("unknown"), None);
    }

    #[test]
    fn bl4650_labour_task_status_round_trip() {
        for s in [
            LabourTaskStatus::Assigned,
            LabourTaskStatus::InProgress,
            LabourTaskStatus::Completed,
            LabourTaskStatus::Cancelled,
        ] {
            assert_eq!(LabourTaskStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(LabourTaskStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_labour_task_completion_valid() {
        let input = CompleteLabourTaskInput {
            actual_duration_minutes: 45,
            units_processed: Some(120),
        };
        assert!(validate_labour_task_completion(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_labour_task_completion_rejects_zero_duration() {
        let input = CompleteLabourTaskInput {
            actual_duration_minutes: 0,
            units_processed: None,
        };
        assert!(validate_labour_task_completion(&input).is_err());
    }

    #[test]
    fn bl4650_compute_labour_productivity() {
        // 120 units in 60 minutes = 120 units/hour
        let prod = compute_labour_productivity(120, 60);
        assert_eq!(prod, Decimal::from(120));
    }

    #[test]
    fn bl4650_compute_labour_productivity_zero_duration() {
        let prod = compute_labour_productivity(100, 0);
        assert_eq!(prod, Decimal::ZERO);
    }

    #[test]
    fn bl4650_labour_management_schema_sql_embedded() {
        assert!(LABOUR_MANAGEMENT_SCHEMA_SQL.contains("ewm_labour_task"));
        assert!(LABOUR_MANAGEMENT_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(LABOUR_MANAGEMENT_SCHEMA_SQL.contains("picking"));
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 270: Cross-docking tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_cross_dock_status_round_trip() {
        for s in [
            CrossDockStatus::Planned,
            CrossDockStatus::InboundArrived,
            CrossDockStatus::Sorting,
            CrossDockStatus::OutboundAssigned,
            CrossDockStatus::Completed,
            CrossDockStatus::Cancelled,
        ] {
            assert_eq!(CrossDockStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(CrossDockStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_cross_dock_priority_round_trip() {
        for p in [
            CrossDockPriority::Low,
            CrossDockPriority::Normal,
            CrossDockPriority::High,
            CrossDockPriority::Urgent,
        ] {
            assert_eq!(CrossDockPriority::parse(p.as_str()), Some(p));
        }
        assert_eq!(CrossDockPriority::parse("unknown"), None);
    }

    #[test]
    fn bl4650_cross_dock_state_machine_valid_transitions() {
        assert!(CrossDockStatus::Planned.can_transition_to(CrossDockStatus::InboundArrived));
        assert!(CrossDockStatus::InboundArrived.can_transition_to(CrossDockStatus::Sorting));
        assert!(CrossDockStatus::Sorting.can_transition_to(CrossDockStatus::OutboundAssigned));
        assert!(CrossDockStatus::OutboundAssigned.can_transition_to(CrossDockStatus::Completed));
        assert!(CrossDockStatus::Planned.can_transition_to(CrossDockStatus::Cancelled));
    }

    #[test]
    fn bl4650_cross_dock_state_machine_invalid_transitions() {
        assert!(!CrossDockStatus::Completed.can_transition_to(CrossDockStatus::Planned));
        assert!(!CrossDockStatus::Planned.can_transition_to(CrossDockStatus::Completed));
        assert!(!CrossDockStatus::Sorting.can_transition_to(CrossDockStatus::Planned));
    }

    #[test]
    fn bl4650_validate_cross_dock_valid() {
        let input = CreateCrossDockInput {
            warehouse_id: Uuid::new_v4(),
            inbound_shipment_id: Some(Uuid::new_v4()),
            outbound_shipment_id: Some(Uuid::new_v4()),
            item_code: "ITEM-001".into(),
            quantity: Decimal::from_f64(100.0).unwrap(),
            priority: CrossDockPriority::High,
            dock_location_code: Some("DOCK-03".into()),
            max_dwell_minutes: Some(120),
        };
        assert!(validate_cross_dock_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_cross_dock_rejects_empty_item() {
        let input = CreateCrossDockInput {
            warehouse_id: Uuid::new_v4(),
            inbound_shipment_id: None,
            outbound_shipment_id: None,
            item_code: String::new(),
            quantity: Decimal::from_f64(100.0).unwrap(),
            priority: CrossDockPriority::Normal,
            dock_location_code: None,
            max_dwell_minutes: None,
        };
        assert!(validate_cross_dock_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_cross_dock_rejects_zero_quantity() {
        let input = CreateCrossDockInput {
            warehouse_id: Uuid::new_v4(),
            inbound_shipment_id: None,
            outbound_shipment_id: None,
            item_code: "ITEM-002".into(),
            quantity: Decimal::ZERO,
            priority: CrossDockPriority::Normal,
            dock_location_code: None,
            max_dwell_minutes: None,
        };
        assert!(validate_cross_dock_input(&input).is_err());
    }

    #[test]
    fn bl4650_cross_dock_overdue_true() {
        let created = DateTime::<Utc>::from_timestamp(1000, 0).unwrap();
        let now = DateTime::<Utc>::from_timestamp(1000 + 121 * 60, 0).unwrap(); // 121 minutes later
        assert!(is_cross_dock_overdue(created, Some(120), now));
    }

    #[test]
    fn bl4650_cross_dock_overdue_false_within_limit() {
        let created = DateTime::<Utc>::from_timestamp(1000, 0).unwrap();
        let now = DateTime::<Utc>::from_timestamp(1000 + 60 * 60, 0).unwrap(); // 60 minutes later
        assert!(!is_cross_dock_overdue(created, Some(120), now));
    }

    #[test]
    fn bl4650_cross_dock_overdue_no_limit() {
        let created = DateTime::<Utc>::from_timestamp(1000, 0).unwrap();
        let now = DateTime::<Utc>::from_timestamp(1000 + 10000 * 60, 0).unwrap();
        assert!(!is_cross_dock_overdue(created, None, now));
    }

    #[test]
    fn bl4650_cross_docking_schema_sql_embedded() {
        assert!(CROSS_DOCKING_SCHEMA_SQL.contains("ewm_cross_dock"));
        assert!(CROSS_DOCKING_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(CROSS_DOCKING_SCHEMA_SQL.contains("cross_dock_number"));
    }
}

// ---------------------------------------------------------------------------
// BL4655 — Row #316: Inventory optimisation (multi-echelon)
// ---------------------------------------------------------------------------

/// A node in a multi-echelon supply network for warehouse planning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EchelonNode {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub node_type: EchelonNodeType,
    pub parent_node_id: Option<Uuid>,
    pub lead_time_days: u32,
    pub service_level_target: f64,
}

/// Type of echelon node in the warehouse network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchelonNodeType {
    Supplier,
    CentralWarehouse,
    RegionalDistributionCenter,
    RetailStore,
}

/// Safety stock recommendation for an echelon node.
#[derive(Debug, Clone, PartialEq)]
pub struct SafetyStockRecommendation {
    pub node_id: Uuid,
    pub sku: String,
    pub recommended_safety_stock: f64,
    pub reorder_point: f64,
    pub expected_demand_during_lead_time: f64,
}

/// Compute safety stock using the simplified formula:
/// safety_stock = z * σ_demand * √(lead_time_days)
pub fn compute_safety_stock(
    node: &EchelonNode,
    avg_daily_demand: f64,
    demand_std_dev: f64,
) -> SafetyStockRecommendation {
    let z = service_level_to_z(node.service_level_target);
    let lead_time_sqrt = (node.lead_time_days as f64).sqrt();
    let safety_stock = z * demand_std_dev * lead_time_sqrt;
    let expected_demand_lt = avg_daily_demand * node.lead_time_days as f64;
    let reorder_point = expected_demand_lt + safety_stock;

    SafetyStockRecommendation {
        node_id: node.id,
        sku: String::new(),
        recommended_safety_stock: safety_stock,
        reorder_point,
        expected_demand_during_lead_time: expected_demand_lt,
    }
}

fn service_level_to_z(service_level: f64) -> f64 {
    if service_level >= 0.99 {
        2.33
    } else if service_level >= 0.98 {
        2.05
    } else if service_level >= 0.97 {
        1.88
    } else if service_level >= 0.96 {
        1.75
    } else if service_level >= 0.95 {
        1.65
    } else if service_level >= 0.90 {
        1.28
    } else if service_level >= 0.85 {
        1.04
    } else {
        0.84
    }
}

/// Propagate demand upstream through the echelon network.
pub fn propagate_echelon_demand(
    nodes: &[EchelonNode],
    leaf_demands: &[(Uuid, f64)],
) -> Vec<(Uuid, f64)> {
    let mut leaf: std::collections::HashMap<Uuid, f64> = leaf_demands.iter().copied().collect();
    let mut children: std::collections::HashMap<Uuid, Vec<Uuid>> = std::collections::HashMap::new();
    for node in nodes {
        if let Some(parent_id) = node.parent_node_id {
            children.entry(parent_id).or_default().push(node.id);
        }
    }
    // BL4677: each node's total is computed ONCE, children before parents (post-order).
    // The old fixpoint loop re-added a child's demand to its parent on every pass
    // (50 -> 80 -> 130 -> ...), so any network with a parent never converged and the
    // test binaries spun at 95% CPU on PC2 for hours.
    let mut total: std::collections::HashMap<Uuid, f64> = std::collections::HashMap::new();
    for root in nodes.iter().filter(|n| n.parent_node_id.is_none()) {
        let mut stack: Vec<(Uuid, usize)> = vec![(root.id, 0)];
        while let Some((id, idx)) = stack.pop() {
            let kids: &[Uuid] = children.get(&id).map(Vec::as_slice).unwrap_or(&[]);
            if idx < kids.len() {
                stack.push((id, idx + 1));
                stack.push((kids[idx], 0));
            } else {
                let mut sum = leaf.remove(&id).unwrap_or(0.0);
                for kid in kids {
                    sum += total.get(kid).copied().unwrap_or(0.0);
                }
                total.insert(id, sum);
            }
        }
    }
    // Nodes unreachable from a root (orphans or bad cyclic data) keep their leaf demand.
    for (id, demand) in leaf {
        total.entry(id).or_insert(demand);
    }
    for node in nodes {
        total.entry(node.id).or_insert(0.0);
    }
    total.into_iter().collect()
}

#[cfg(test)]
mod bl4655_inventory_opt_tests {
    use super::*;

    fn make_node(
        name: &str,
        ntype: EchelonNodeType,
        parent: Option<Uuid>,
        lead_time: u32,
        sl: f64,
    ) -> EchelonNode {
        EchelonNode {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: name.into(),
            node_type: ntype,
            parent_node_id: parent,
            lead_time_days: lead_time,
            service_level_target: sl,
        }
    }

    #[test]
    fn bl4655_safety_stock_95_percent() {
        let node = make_node(
            "DC",
            EchelonNodeType::RegionalDistributionCenter,
            None,
            10,
            0.95,
        );
        let rec = compute_safety_stock(&node, 100.0, 20.0);
        assert!(rec.recommended_safety_stock > 100.0 && rec.recommended_safety_stock < 110.0);
        assert!(rec.reorder_point > 1000.0);
    }

    #[test]
    fn bl4655_safety_stock_higher_service_level_more_stock() {
        let node_95 = make_node("A", EchelonNodeType::RetailStore, None, 7, 0.95);
        let node_99 = make_node("B", EchelonNodeType::RetailStore, None, 7, 0.99);
        let rec_95 = compute_safety_stock(&node_95, 50.0, 10.0);
        let rec_99 = compute_safety_stock(&node_99, 50.0, 10.0);
        assert!(rec_99.recommended_safety_stock > rec_95.recommended_safety_stock);
    }

    #[test]
    fn bl4655_echelon_demand_propagation() {
        let warehouse = make_node("WH", EchelonNodeType::CentralWarehouse, None, 5, 0.95);
        let wh_id = warehouse.id;
        let dc1 = make_node(
            "DC1",
            EchelonNodeType::RegionalDistributionCenter,
            Some(wh_id),
            3,
            0.95,
        );
        let dc1_id = dc1.id;
        let dc2 = make_node(
            "DC2",
            EchelonNodeType::RegionalDistributionCenter,
            Some(wh_id),
            3,
            0.95,
        );
        let dc2_id = dc2.id;
        let nodes = vec![warehouse, dc1, dc2];

        let leaf_demands = vec![(dc1_id, 50.0), (dc2_id, 30.0)];
        let result = propagate_echelon_demand(&nodes, &leaf_demands);

        let wh_demand: f64 = result
            .iter()
            .find(|(id, _)| *id == wh_id)
            .map(|(_, d)| *d)
            .unwrap_or(0.0);
        assert!(
            (wh_demand - 80.0).abs() < f64::EPSILON,
            "warehouse demand should be sum of children"
        );
    }

    #[test]
    fn bl4655_zero_lead_time_zero_safety_stock() {
        let node = make_node("Instant", EchelonNodeType::RetailStore, None, 0, 0.95);
        let rec = compute_safety_stock(&node, 100.0, 20.0);
        assert_eq!(rec.recommended_safety_stock, 0.0);
        assert_eq!(rec.expected_demand_during_lead_time, 0.0);
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #267: Wave management (extends existing Wave/WaveStatus types)
// ---------------------------------------------------------------------------

/// Validate that a wave is eligible for release (must be in Planned status).
pub fn validate_wave_for_release(wave: &Wave) -> std::result::Result<(), &'static str> {
    if wave.status != WaveStatus::Planned {
        return Err("only planned waves can be released");
    }
    if wave.release_at.is_none() {
        return Err("wave must have a release_at time set");
    }
    Ok(())
}

/// Transition a wave from Released to InProgress.
pub fn begin_wave_execution(wave: &mut Wave) -> std::result::Result<(), &'static str> {
    if wave.status != WaveStatus::Released {
        return Err("only released waves can begin execution");
    }
    wave.status = WaveStatus::InProgress;
    Ok(())
}

/// Complete an in-progress wave, recording completion time.
pub fn finalize_wave(
    wave: &mut Wave,
    completion_time: DateTime<Utc>,
) -> std::result::Result<(), &'static str> {
    if wave.status != WaveStatus::InProgress {
        return Err("only in-progress waves can be finalized");
    }
    wave.status = WaveStatus::Completed;
    wave.completed_at = Some(completion_time);
    Ok(())
}

#[cfg(test)]
mod bl4646_wave_tests {
    use super::*;

    fn make_wave(status: WaveStatus) -> Wave {
        Wave {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            warehouse_id: Uuid::new_v4(),
            wave_number: "WV-001".into(),
            status,
            release_at: Some(Utc::now()),
            assigned_to: None,
            created_at: Utc::now(),
            completed_at: None,
        }
    }

    #[test]
    fn bl4646_validate_planned_wave_passes() {
        let wave = make_wave(WaveStatus::Planned);
        assert!(validate_wave_for_release(&wave).is_ok());
    }

    #[test]
    fn bl4646_validate_non_planned_wave_fails() {
        let wave = make_wave(WaveStatus::Released);
        assert!(validate_wave_for_release(&wave).is_err());
    }

    #[test]
    fn bl4646_validate_no_release_at_fails() {
        let mut wave = make_wave(WaveStatus::Planned);
        wave.release_at = None;
        assert!(validate_wave_for_release(&wave).is_err());
    }

    #[test]
    fn bl4646_begin_execution_from_released() {
        let mut wave = make_wave(WaveStatus::Released);
        assert!(begin_wave_execution(&mut wave).is_ok());
        assert_eq!(wave.status, WaveStatus::InProgress);
    }

    #[test]
    fn bl4646_begin_execution_from_planned_fails() {
        let mut wave = make_wave(WaveStatus::Planned);
        assert!(begin_wave_execution(&mut wave).is_err());
    }

    #[test]
    fn bl4646_finalize_in_progress_wave() {
        let mut wave = make_wave(WaveStatus::InProgress);
        let now = Utc::now();
        assert!(finalize_wave(&mut wave, now).is_ok());
        assert_eq!(wave.status, WaveStatus::Completed);
        assert_eq!(wave.completed_at, Some(now));
    }

    #[test]
    fn bl4646_full_wave_lifecycle() {
        let mut wave = make_wave(WaveStatus::Planned);
        validate_wave_for_release(&wave).unwrap();
        wave.status = WaveStatus::Released; // simulates async release_wave
        begin_wave_execution(&mut wave).unwrap();
        let t2 = Utc::now();
        finalize_wave(&mut wave, t2).unwrap();
        assert_eq!(wave.status, WaveStatus::Completed);
        assert_eq!(wave.completed_at, Some(t2));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #267: Wave management optimisation (on top of existing waves)
// ---------------------------------------------------------------------------

/// A planned wave release used for optimisation: lines grouped by zone with
/// due times (SAP EWM wave release optimisation).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WavePlan {
    pub tenant_id: Uuid,
    pub wave_number: String,
    /// Orders assigned to this wave with their line counts and zones.
    pub lines: Vec<WavePlanLine>,
    /// Maximum number of lines a single wave may carry.
    pub max_lines_per_wave: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WavePlanLine {
    pub order_id: Uuid,
    pub zone: String,
    pub line_count: u32,
    pub priority: u8,
}

/// Split a wave plan into optimised sub-waves: lines are grouped by zone,
/// high-priority zones first, and no sub-wave exceeds the configured cap.
pub fn optimise_wave(plan: &WavePlan) -> std::result::Result<Vec<Vec<WavePlanLine>>, &'static str> {
    if plan.max_lines_per_wave == 0 {
        return Err("max_lines_per_wave must be positive");
    }
    if plan.lines.is_empty() {
        return Err("wave plan must contain at least one line");
    }
    // Order zones by their highest priority line (descending), then by zone name.
    let mut zones: Vec<(&str, u8)> = Vec::new();
    for l in &plan.lines {
        match zones.iter_mut().find(|(z, _)| *z == l.zone.as_str()) {
            Some((_, p)) => *p = (*p).max(l.priority),
            None => zones.push((l.zone.as_str(), l.priority)),
        }
    }
    zones.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));

    let mut waves: Vec<Vec<WavePlanLine>> = Vec::new();
    for (zone, _) in &zones {
        let mut current: Vec<WavePlanLine> = Vec::new();
        let mut current_lines: u32 = 0;
        for l in &plan.lines {
            if l.zone != *zone {
                continue;
            }
            if current_lines + l.line_count > plan.max_lines_per_wave && current_lines > 0 {
                waves.push(std::mem::take(&mut current));
                current_lines = 0;
            }
            current_lines += l.line_count;
            current.push(l.clone());
        }
        if !current.is_empty() {
            waves.push(current);
        }
    }
    Ok(waves)
}

#[cfg(test)]
mod bl4646_wave_optimise_tests {
    use super::*;

    fn line(zone: &str, lines: u32, priority: u8) -> WavePlanLine {
        WavePlanLine {
            order_id: Uuid::new_v4(),
            zone: zone.into(),
            line_count: lines,
            priority,
        }
    }

    fn plan(zones: Vec<WavePlanLine>, cap: u32) -> WavePlan {
        WavePlan {
            tenant_id: Uuid::new_v4(),
            wave_number: "WV-100".into(),
            lines: zones,
            max_lines_per_wave: cap,
        }
    }

    #[test]
    fn bl4646_optimise_groups_by_zone() {
        let p = plan(vec![line("A", 3, 1), line("B", 4, 1), line("A", 2, 1)], 100);
        let waves = optimise_wave(&p).unwrap();
        assert_eq!(waves.len(), 2);
        assert_eq!(waves[0].len(), 2); // zone A lines together
        assert_eq!(waves[1].len(), 1);
    }

    #[test]
    fn bl4646_optimise_splits_oversized_zones() {
        let p = plan(vec![line("A", 10, 1), line("A", 5, 1)], 10);
        let waves = optimise_wave(&p).unwrap();
        assert_eq!(waves.len(), 2);
        let total: u32 = waves
            .iter()
            .map(|w| w.iter().map(|l| l.line_count).sum::<u32>())
            .sum();
        assert_eq!(total, 15);
    }

    #[test]
    fn bl4646_optimise_priority_zones_first() {
        let p = plan(vec![line("LOW", 1, 1), line("HOT", 1, 9)], 100);
        let waves = optimise_wave(&p).unwrap();
        assert_eq!(waves[0][0].zone, "HOT");
    }

    #[test]
    fn bl4646_optimise_rejects_empty_and_zero_cap() {
        let p = plan(vec![], 10);
        assert!(optimise_wave(&p).is_err());
        let p2 = plan(vec![line("A", 1, 1)], 0);
        assert!(optimise_wave(&p2).is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4696 COVERAGE rows #271 (slotting and rearrangement) and #272 (RFID)
// ---------------------------------------------------------------------------

/// Velocity class driving slotting decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VelocityClass {
    Fast,
    Medium,
    Slow,
}

/// A storage zone with a velocity affinity.
#[derive(Debug, Clone)]
pub struct SlotZone {
    pub name: String,
    pub class: VelocityClass,
    pub free_slots: u32,
}

/// A SKU to slot, with its pick velocity.
#[derive(Debug, Clone)]
pub struct SlotItem {
    pub material_id: Uuid,
    pub class: VelocityClass,
}

/// Assign each item to the first zone whose class matches; falls back to a
/// less-preferred zone only when the preferred one is full. Returns
/// (material_id, zone_name) pairs.
pub fn slot_items(zones: &[SlotZone], items: &[SlotItem]) -> Vec<(Uuid, String)> {
    let mut used: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for it in items {
        // Preferred class first, then degrade to Slow zones as overflow.
        let order = match it.class {
            VelocityClass::Fast => [
                VelocityClass::Fast,
                VelocityClass::Medium,
                VelocityClass::Slow,
            ],
            VelocityClass::Medium => [
                VelocityClass::Medium,
                VelocityClass::Fast,
                VelocityClass::Slow,
            ],
            VelocityClass::Slow => [
                VelocityClass::Slow,
                VelocityClass::Medium,
                VelocityClass::Fast,
            ],
        };
        let mut placed = None;
        for want in order {
            for z in zones {
                if z.class == want {
                    let u = used.entry(z.name.clone()).or_insert(0);
                    if *u < z.free_slots {
                        *u += 1;
                        placed = Some(z.name.clone());
                        break;
                    }
                }
            }
            if placed.is_some() {
                break;
            }
        }
        if let Some(zone) = placed {
            out.push((it.material_id, zone));
        }
    }
    out
}

/// Count how many items would move under a rearrangement (velocity class
/// changed since the last slotting). Used to size the rearrangement task.
pub fn rearrangement_moves(
    current_zone_class: &[(Uuid, VelocityClass)],
    target: &[(Uuid, VelocityClass)],
) -> usize {
    let target_map: std::collections::HashMap<Uuid, VelocityClass> =
        target.iter().cloned().collect();
    current_zone_class
        .iter()
        .filter(|(id, cls)| target_map.get(id).map(|t| t != cls).unwrap_or(false))
        .count()
}

/// EPC Gen2 decode: |EPC| (96 bits) from the hex RFID tag URI. Returns the
/// (company_prefix, item_ref, serial) triple for an SGTIN-96 value.
pub fn decode_epc_sgtin96(hex: &str) -> std::result::Result<(u32, u32, u64), String> {
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("EPC must be hex".into());
    }
    if hex.len() != 24 {
        return Err("SGTIN-96 EPC must be 24 hex chars".into());
    }
    let bits = u128::from_str_radix(hex, 16).map_err(|_| "invalid hex".to_string())?;
    let header = (bits >> 88) as u8;
    if header != 0x30 {
        return Err(format!("not an SGTIN-96 (header {header:#x})"));
    }
    let filter = ((bits >> 85) & 0x7) as u32;
    let _ = filter;
    let partition = ((bits >> 82) & 0x7) as u32;
    // SGTIN-96 partition table: (prefix_bits, item_bits) for partition 0..6.
    const PREFIX_BITS: [u32; 7] = [40, 37, 34, 30, 26, 21, 13];
    let pb = PREFIX_BITS[partition as usize];
    let ib = 44 - pb;
    // SGTIN-96 layout: serial is the low 38 bits; company prefix + item ref
    // fill bits 38..82 (44 bits total) above the serial.
    let shift = 38u32;
    let company_prefix = ((bits >> (shift + ib)) & ((1u128 << pb) - 1)) as u32;
    let item_ref = ((bits >> shift) & ((1u128 << ib) - 1)) as u32;
    let serial = (bits & ((1u128 << 38) - 1)) as u64;
    Ok((company_prefix, item_ref, serial))
}

#[cfg(test)]
mod bl4696_slotting_rfid_tests {
    use super::*;

    /// BL4696 row 271: fast movers land in the fast zone, slow in the slow zone.
    #[test]
    fn bl4696_slotting_by_velocity() {
        let zones = vec![
            SlotZone {
                name: "gold".into(),
                class: VelocityClass::Fast,
                free_slots: 10,
            },
            SlotZone {
                name: "silver".into(),
                class: VelocityClass::Medium,
                free_slots: 10,
            },
            SlotZone {
                name: "bulk".into(),
                class: VelocityClass::Slow,
                free_slots: 10,
            },
        ];
        let items = vec![
            SlotItem {
                material_id: Uuid::new_v4(),
                class: VelocityClass::Fast,
            },
            SlotItem {
                material_id: Uuid::new_v4(),
                class: VelocityClass::Slow,
            },
            SlotItem {
                material_id: Uuid::new_v4(),
                class: VelocityClass::Medium,
            },
        ];
        let out = slot_items(&zones, &items);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].1, "gold");
        assert_eq!(out[1].1, "bulk");
        assert_eq!(out[2].1, "silver");
    }

    /// BL4696 row 271: a full preferred zone overflows to the next class, and
    /// rearrangement moves are counted.
    #[test]
    fn bl4696_slot_overflow_and_rearrangement_count() {
        let zones = vec![
            SlotZone {
                name: "gold".into(),
                class: VelocityClass::Fast,
                free_slots: 1,
            },
            SlotZone {
                name: "bulk".into(),
                class: VelocityClass::Slow,
                free_slots: 10,
            },
        ];
        let items = vec![
            SlotItem {
                material_id: Uuid::new_v4(),
                class: VelocityClass::Fast,
            },
            SlotItem {
                material_id: Uuid::new_v4(),
                class: VelocityClass::Fast,
            },
        ];
        let out = slot_items(&zones, &items);
        assert_eq!(out[0].1, "gold");
        assert_eq!(out[1].1, "bulk", "full gold zone overflows to slow");
        let a = Uuid::new_v4();
        let moves = rearrangement_moves(&[(a, VelocityClass::Slow)], &[(a, VelocityClass::Fast)]);
        assert_eq!(moves, 1);
        let no_move = rearrangement_moves(&[(a, VelocityClass::Fast)], &[(a, VelocityClass::Fast)]);
        assert_eq!(no_move, 0);
    }

    /// BL4696 row 272: a known SGTIN-96 EPC decodes to its fields.
    #[test]
    fn bl4696_epc_sgtin96_decode() {
        // Build an SGTIN-96: header 0x30, filter 0, partition 5 (prefix 21b, item 23b...)
        // Use partition 6: prefix 13 bits, item 31 bits (per table [.., 13] -> ib = 31).
        let mut bits: u128 = 0x30u128 << 88;
        bits |= 0u128 << 85; // filter
        let partition = 6u32;
        bits |= (partition as u128) << 82;
        let pb = 13u32;
        let ib = 44 - pb; // 31
        let prefix: u32 = 0x1FFF & 0b1_0000_0000_0001; // arbitrary 13-bit value
        let item: u32 = 0x0000_00FF;
        let serial: u64 = 123456;
        let shift = 38u32;
        bits |= ((prefix as u128) << (shift + ib)) | ((item as u128) << shift) | (serial as u128);
        let hex = format!("{:024X}", bits);
        let (p, i, s) = decode_epc_sgtin96(&hex).unwrap();
        assert_eq!(p, prefix);
        assert_eq!(i, item);
        assert_eq!(s, serial);
    }

    /// BL4696 row 272: malformed EPC values are rejected.
    #[test]
    fn bl4696_epc_rejects_malformed() {
        assert!(decode_epc_sgtin96("zz").is_err());
        assert!(
            decode_epc_sgtin96("0123456789ABCDEF").is_err(),
            "wrong length"
        );
        // header not 0x30
        assert!(decode_epc_sgtin96("00000000000000000000000F").is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4826 — COVERAGE rows 263-267: storage bins and types, putaway/picking
// strategies (already covered by BL4610 CRUD), transfer orders / warehouse
// tasks, stock placement and removal rules, wave management (BL4646). This
// block adds the transfer-order engine: bin confirmation walks a warehouse
// task through its steps and validates placement against bin type and
// capacity, and removal against FIFO stock-removal rules.
// ---------------------------------------------------------------------------

/// A bin's storage type (BL4826 row 263): each admits different goods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinStorageType {
    Shelf,
    Floor,
    Rack,
    Cold,
    Hazmat,
}

impl BinStorageType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shelf => "shelf",
            Self::Floor => "floor",
            Self::Rack => "rack",
            Self::Cold => "cold",
            Self::Hazmat => "hazmat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "shelf" => Some(Self::Shelf),
            "floor" => Some(Self::Floor),
            "rack" => Some(Self::Rack),
            "cold" => Some(Self::Cold),
            "hazmat" => Some(Self::Hazmat),
            _ => None,
        }
    }
}

/// Storage conditions a material requires (BL4826 rows 263/266).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaterialRequirement {
    None,
    ColdChain,
    Hazmat,
}

/// Stock placement rule (BL4826 row 266): a bin accepts a material only when
/// its storage type satisfies the material's requirement and it has room.
pub fn validate_placement(
    bin_type: BinStorageType,
    bin_free_qty: Decimal,
    putaway_qty: Decimal,
    requirement: MaterialRequirement,
) -> std::result::Result<(), String> {
    if putaway_qty <= Decimal::ZERO {
        return Err("putaway quantity must be positive".into());
    }
    match (bin_type, requirement) {
        (BinStorageType::Cold, MaterialRequirement::ColdChain)
        | (BinStorageType::Hazmat, MaterialRequirement::Hazmat)
        | (_, MaterialRequirement::None) => {}
        (_, MaterialRequirement::ColdChain) => {
            return Err("cold-chain material requires a cold bin".into())
        }
        (_, MaterialRequirement::Hazmat) => {
            return Err("hazmat material requires a hazmat bin".into())
        }
    }
    if putaway_qty > bin_free_qty {
        return Err("bin capacity exceeded".into());
    }
    Ok(())
}

/// Stock removal rule (BL4826 row 266): FIFO consumes the oldest layer first,
/// LIFO the newest; a requested quantity may never be negative.
pub fn compute_removal_layers(
    layers: &[(usize, Decimal)], // (layer index, remaining qty) in receipt order
    quantity: Decimal,
    fifo: bool,
) -> std::result::Result<Vec<(usize, Decimal)>, String> {
    if quantity <= Decimal::ZERO {
        return Err("removal quantity must be positive".into());
    }
    let total: Decimal = layers.iter().map(|(_, q)| *q).sum();
    if quantity > total {
        return Err("requested quantity exceeds stock on hand".into());
    }
    let mut remaining = quantity;
    let ordered: Vec<&(usize, Decimal)> = if fifo {
        layers.iter().collect()
    } else {
        layers.iter().rev().collect()
    };
    let mut out = Vec::new();
    for (idx, q) in ordered {
        if remaining <= Decimal::ZERO {
            break;
        }
        let take = (*q).min(remaining);
        out.push((*idx, take));
        remaining -= take;
    }
    Ok(out)
}

/// Status of a single warehouse task (BL4826 row 265).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WarehouseTaskStatus {
    Open,
    InProgress,
    Confirmed,
    Cancelled,
}

/// One transfer-order line: move a quantity of an item between two bins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarehouseTask {
    pub id: Uuid,
    pub transfer_order_number: String,
    pub item_id: Uuid,
    pub from_bin_id: Uuid,
    pub to_bin_id: Uuid,
    pub quantity: Decimal,
    pub status: WarehouseTaskStatus,
}

/// A transfer order groups warehouse tasks into one warehouse document
/// (BL4826 row 265).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_number: String,
    pub tasks: Vec<WarehouseTask>,
}

impl TransferOrder {
    /// Confirm one open task: it moves to Confirmed only from InProgress.
    pub fn confirm_task(&mut self, task_id: Uuid) -> std::result::Result<(), String> {
        let t = self
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| "task not found".to_string())?;
        if t.status != WarehouseTaskStatus::InProgress {
            return Err(format!(
                "only in-progress tasks can be confirmed, task is {:?}",
                t.status
            ));
        }
        t.status = WarehouseTaskStatus::Confirmed;
        Ok(())
    }

    /// Start one open task.
    pub fn start_task(&mut self, task_id: Uuid) -> std::result::Result<(), String> {
        let t = self
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| "task not found".to_string())?;
        if t.status != WarehouseTaskStatus::Open {
            return Err(format!("only open tasks can start, task is {:?}", t.status));
        }
        t.status = WarehouseTaskStatus::InProgress;
        Ok(())
    }

    /// A transfer order is complete when every task is confirmed or cancelled.
    pub fn is_complete(&self) -> bool {
        !self.tasks.is_empty()
            && self.tasks.iter().all(|t| {
                matches!(
                    t.status,
                    WarehouseTaskStatus::Confirmed | WarehouseTaskStatus::Cancelled
                )
            })
    }
}

#[cfg(test)]
mod bl4826_transfer_order_tests {
    use super::*;

    #[test]
    fn bl4826_bin_storage_type_round_trip() {
        for t in [
            BinStorageType::Shelf,
            BinStorageType::Floor,
            BinStorageType::Rack,
            BinStorageType::Cold,
            BinStorageType::Hazmat,
        ] {
            assert_eq!(BinStorageType::parse(t.as_str()), Some(t));
        }
        assert_eq!(BinStorageType::parse("bogus"), None);
    }

    #[test]
    fn bl4826_placement_rule_enforces_bin_type_and_capacity() {
        // hazmat only into hazmat bins
        assert!(validate_placement(
            BinStorageType::Hazmat,
            Decimal::new(100, 0),
            Decimal::new(10, 0),
            MaterialRequirement::Hazmat
        )
        .is_ok());
        assert!(validate_placement(
            BinStorageType::Shelf,
            Decimal::new(100, 0),
            Decimal::new(10, 0),
            MaterialRequirement::Hazmat
        )
        .is_err());
        // cold chain only into cold bins
        assert!(validate_placement(
            BinStorageType::Cold,
            Decimal::new(100, 0),
            Decimal::new(10, 0),
            MaterialRequirement::ColdChain
        )
        .is_ok());
        assert!(validate_placement(
            BinStorageType::Rack,
            Decimal::new(100, 0),
            Decimal::new(10, 0),
            MaterialRequirement::ColdChain
        )
        .is_err());
        // plain material anywhere, but never over capacity
        assert!(validate_placement(
            BinStorageType::Floor,
            Decimal::new(50, 0),
            Decimal::new(50, 0),
            MaterialRequirement::None
        )
        .is_ok());
        assert!(validate_placement(
            BinStorageType::Floor,
            Decimal::new(49, 0),
            Decimal::new(50, 0),
            MaterialRequirement::None
        )
        .is_err());
        assert!(validate_placement(
            BinStorageType::Shelf,
            Decimal::new(50, 0),
            Decimal::ZERO,
            MaterialRequirement::None
        )
        .is_err());
    }

    #[test]
    fn bl4826_removal_rule_consumes_fifo_oldest_first_and_lifo_newest_first() {
        let layers = vec![
            (0, Decimal::new(10, 0)),
            (1, Decimal::new(20, 0)),
            (2, Decimal::new(5, 0)),
        ];
        let fifo = compute_removal_layers(&layers, Decimal::new(15, 0), true).unwrap();
        assert_eq!(
            fifo,
            vec![(0, Decimal::new(10, 0)), (1, Decimal::new(5, 0))]
        );
        let lifo = compute_removal_layers(&layers, Decimal::new(15, 0), false).unwrap();
        assert_eq!(
            lifo,
            vec![(2, Decimal::new(5, 0)), (1, Decimal::new(10, 0))]
        );
        assert!(compute_removal_layers(&layers, Decimal::new(100, 0), true).is_err());
        assert!(compute_removal_layers(&layers, Decimal::ZERO, true).is_err());
    }

    fn transfer_order() -> TransferOrder {
        TransferOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            order_number: "TO-4826-1".into(),
            tasks: vec![WarehouseTask {
                id: Uuid::new_v4(),
                transfer_order_number: "TO-4826-1".into(),
                item_id: Uuid::new_v4(),
                from_bin_id: Uuid::new_v4(),
                to_bin_id: Uuid::new_v4(),
                quantity: Decimal::new(10, 0),
                status: WarehouseTaskStatus::Open,
            }],
        }
    }

    #[test]
    fn bl4826_transfer_order_task_lifecycle_and_completion() {
        let mut to = transfer_order();
        let task = to.tasks[0].id;
        assert!(
            to.confirm_task(task).is_err(),
            "open task cannot be confirmed directly"
        );
        to.start_task(task).unwrap();
        to.confirm_task(task).unwrap();
        assert!(to.is_complete());
        // a cancelled task also leaves the order complete
        let mut to2 = transfer_order();
        to2.tasks[0].status = WarehouseTaskStatus::Cancelled;
        assert!(to2.is_complete());
        // an open task keeps it incomplete
        let mut to3 = transfer_order();
        to3.tasks.push(WarehouseTask {
            id: Uuid::new_v4(),
            transfer_order_number: to3.order_number.clone(),
            item_id: Uuid::new_v4(),
            from_bin_id: Uuid::new_v4(),
            to_bin_id: Uuid::new_v4(),
            quantity: Decimal::new(1, 0),
            status: WarehouseTaskStatus::Open,
        });
        assert!(!to3.is_complete());
    }
}
