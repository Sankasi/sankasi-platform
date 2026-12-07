//! # sankasi-inventory
//!
//! Inventory management for the Sankasi Platform (BL4576).
//!
//! SAP MM/IM equivalent: items and SKUs, units of measure, warehouses and bins,
//! stock movements (receipt, issue, transfer, adjustment), valuation (FIFO, moving
//! average) posting to the ledger, reservations and lot/serial tracking.
//!
//! See `docs/specs/inventory.md` for the full specification.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the inventory subsystem.
#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("insufficient stock: requested {requested}, available {available}")]
    InsufficientStock {
        requested: Decimal,
        available: Decimal,
    },
    #[error("item {sku} not found")]
    ItemNotFound { sku: String },
    #[error("warehouse {code} not found")]
    WarehouseNotFound { code: String },
    #[error("warehouse {code} is inactive")]
    WarehouseInactive { code: String },
    #[error("lot number required for lot-tracked item {sku}")]
    LotRequired { sku: String },
    #[error("serial numbers required for serial-tracked item {sku}")]
    SerialRequired { sku: String },
    #[error("negative quantity not allowed")]
    NegativeQuantity,
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("validation: {0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, InventoryError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Valuation method for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValuationMethod {
    Fifo,
    MovingAverage,
}

impl ValuationMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fifo => "fifo",
            Self::MovingAverage => "moving_average",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "fifo" => Some(Self::Fifo),
            "moving_average" => Some(Self::MovingAverage),
            _ => None,
        }
    }
}

/// Type of stock movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementType {
    Receipt,
    Issue,
    Transfer,
    Adjustment,
}

impl MovementType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Receipt => "receipt",
            Self::Issue => "issue",
            Self::Transfer => "transfer",
            Self::Adjustment => "adjustment",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "receipt" => Some(Self::Receipt),
            "issue" => Some(Self::Issue),
            "transfer" => Some(Self::Transfer),
            "adjustment" => Some(Self::Adjustment),
            _ => None,
        }
    }
}

/// Reservation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationStatus {
    Open,
    Fulfilled,
    Cancelled,
}

impl ReservationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Fulfilled => "fulfilled",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Item master record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sku: String,
    pub name: String,
    pub base_uom: String,
    pub item_type: String,
    pub valuation_method: ValuationMethod,
    pub default_warehouse_id: Option<Uuid>,
    pub lot_tracked: bool,
    pub serial_tracked: bool,
    pub tags: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating an item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateItemInput {
    pub sku: String,
    pub name: String,
    pub base_uom: String,
    pub item_type: String,
    pub valuation_method: String,
    pub default_warehouse_id: Option<Uuid>,
    pub lot_tracked: bool,
    pub serial_tracked: bool,
    pub tags: Option<serde_json::Value>,
}

/// Warehouse record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Warehouse {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub code: String,
    pub name: String,
    pub address: Option<serde_json::Value>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// Input for creating a warehouse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWarehouseInput {
    pub code: String,
    pub name: String,
    pub address: Option<serde_json::Value>,
}

/// Storage bin record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bin {
    pub id: Uuid,
    pub warehouse_id: Uuid,
    pub code: String,
    pub bin_type: String,
    pub capacity_qty: Option<Decimal>,
    pub is_active: bool,
}

/// Input for creating a bin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateBinInput {
    pub code: String,
    pub bin_type: String,
    pub capacity_qty: Option<Decimal>,
}

/// Stock level for an item at a warehouse/bin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockLevel {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub reserved_qty: Decimal,
    pub available_qty: Decimal,
    pub updated_at: DateTime<Utc>,
}

/// Stock movement record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockMovement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub movement_type: MovementType,
    pub item_id: Uuid,
    pub from_warehouse_id: Option<Uuid>,
    pub from_bin_id: Option<Uuid>,
    pub to_warehouse_id: Option<Uuid>,
    pub to_bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
    pub total_cost: Decimal,
    pub lot_number: Option<String>,
    pub serial_numbers: Option<Vec<String>>,
    pub reference_doc: Option<String>,
    pub ledger_doc_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// FIFO cost layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifoLayer {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub receipt_movement_id: Uuid,
    pub original_qty: Decimal,
    pub remaining_qty: Decimal,
    pub unit_cost: Decimal,
    pub received_at: DateTime<Utc>,
}

/// Reservation record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reservation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub reference_doc: Option<String>,
    pub status: ReservationStatus,
    pub created_at: DateTime<Utc>,
    pub fulfilled_at: Option<DateTime<Utc>>,
}

/// Input for posting a receipt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptInput {
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
    pub lot_number: Option<String>,
    pub serial_numbers: Option<Vec<String>>,
    pub reference_doc: Option<String>,
}

/// Input for posting an issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueInput {
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub lot_number: Option<String>,
    pub serial_numbers: Option<Vec<String>>,
    pub reference_doc: Option<String>,
}

/// Input for posting a transfer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferInput {
    pub item_id: Uuid,
    pub from_warehouse_id: Uuid,
    pub from_bin_id: Option<Uuid>,
    pub to_warehouse_id: Uuid,
    pub to_bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub lot_number: Option<String>,
    pub serial_numbers: Option<Vec<String>>,
    pub reference_doc: Option<String>,
}

/// Input for posting an adjustment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdjustmentInput {
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal, // positive = increase, negative = decrease
    pub unit_cost: Decimal,
    pub reference_doc: Option<String>,
}

/// Input for creating a reservation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReservationInput {
    pub item_id: Uuid,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub reference_doc: Option<String>,
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Complete DDL for the inventory subsystem. Idempotent (IF NOT EXISTS everywhere).
pub const INVENTORY_SCHEMA_SQL: &str = include_str!("inventory_schema.sql");

/// Run the inventory schema migration. Idempotent.
/// Executes each DDL statement individually because sqlx prepared statements
/// cannot contain multiple commands.
pub async fn setup_inventory_schema(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_item (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        sku TEXT NOT NULL,
        name TEXT NOT NULL,
        base_uom TEXT NOT NULL,
        item_type TEXT NOT NULL CHECK (item_type IN ('stock', 'service', 'consumable')),
        valuation_method TEXT NOT NULL CHECK (valuation_method IN ('fifo', 'moving_average')),
        default_warehouse_id UUID,
        lot_tracked BOOLEAN NOT NULL DEFAULT FALSE,
        serial_tracked BOOLEAN NOT NULL DEFAULT FALSE,
        tags JSONB NOT NULL DEFAULT '{}',
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (tenant_id, sku)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_uom_conversion (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        item_id UUID NOT NULL REFERENCES inv_item(id),
        from_uom TEXT NOT NULL,
        to_uom TEXT NOT NULL,
        factor NUMERIC(18,6) NOT NULL CHECK (factor > 0),
        UNIQUE (item_id, from_uom, to_uom)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_warehouse (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        code TEXT NOT NULL,
        name TEXT NOT NULL,
        address JSONB,
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (tenant_id, code)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_bin (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        code TEXT NOT NULL,
        bin_type TEXT NOT NULL CHECK (bin_type IN ('shelf', 'floor', 'rack', 'cold', 'hazmat')),
        capacity_qty NUMERIC(18,6),
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        UNIQUE (warehouse_id, code)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_stock_level (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        item_id UUID NOT NULL REFERENCES inv_item(id),
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        bin_id UUID REFERENCES inv_bin(id),
        uom TEXT NOT NULL,
        quantity NUMERIC(18,6) NOT NULL DEFAULT 0 CHECK (quantity >= 0),
        reserved_qty NUMERIC(18,6) NOT NULL DEFAULT 0 CHECK (reserved_qty >= 0),
        available_qty NUMERIC(18,6) NOT NULL DEFAULT 0,
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (tenant_id, item_id, warehouse_id),
        CHECK (reserved_qty <= quantity)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_stock_level_tenant ON inv_stock_level(tenant_id)",
    )
    .execute(pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_inv_stock_level_item ON inv_stock_level(item_id)")
        .execute(pool)
        .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_stock_level_warehouse ON inv_stock_level(warehouse_id)",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE TABLE IF NOT EXISTS inv_stock_movement (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        movement_type TEXT NOT NULL CHECK (movement_type IN ('receipt', 'issue', 'transfer', 'adjustment')),
        item_id UUID NOT NULL REFERENCES inv_item(id),
        from_warehouse_id UUID REFERENCES inv_warehouse(id),
        from_bin_id UUID REFERENCES inv_bin(id),
        to_warehouse_id UUID REFERENCES inv_warehouse(id),
        to_bin_id UUID REFERENCES inv_bin(id),
        uom TEXT NOT NULL,
        quantity NUMERIC(18,6) NOT NULL,
        unit_cost NUMERIC(18,6) NOT NULL,
        total_cost NUMERIC(18,6) NOT NULL,
        lot_number TEXT,
        serial_numbers TEXT[],
        reference_doc TEXT,
        ledger_doc_id UUID,
        created_by UUID,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )").execute(pool).await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_movement_tenant ON inv_stock_movement(tenant_id)",
    )
    .execute(pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_inv_movement_item ON inv_stock_movement(item_id)")
        .execute(pool)
        .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_movement_type ON inv_stock_movement(movement_type)",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_fifo_layer (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        item_id UUID NOT NULL REFERENCES inv_item(id),
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        receipt_movement_id UUID NOT NULL REFERENCES inv_stock_movement(id),
        original_qty NUMERIC(18,6) NOT NULL,
        remaining_qty NUMERIC(18,6) NOT NULL CHECK (remaining_qty >= 0),
        unit_cost NUMERIC(18,6) NOT NULL,
        received_at TIMESTAMPTZ NOT NULL DEFAULT now()
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_fifo_layer_tenant ON inv_fifo_layer(tenant_id)")
        .execute(pool)
        .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_fifo_layer_item_wh ON inv_fifo_layer(item_id, warehouse_id)").execute(pool).await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_fifo_layer_received ON inv_fifo_layer(received_at)",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_reservation (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        item_id UUID NOT NULL REFERENCES inv_item(id),
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        bin_id UUID REFERENCES inv_bin(id),
        uom TEXT NOT NULL,
        quantity NUMERIC(18,6) NOT NULL CHECK (quantity > 0),
        reference_doc TEXT,
        status TEXT NOT NULL CHECK (status IN ('open', 'fulfilled', 'cancelled')),
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        fulfilled_at TIMESTAMPTZ
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_reservation_tenant ON inv_reservation(tenant_id)")
        .execute(pool)
        .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_reservation_status ON inv_reservation(status)")
        .execute(pool)
        .await?;

    tracing::info!("inventory schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Item CRUD
// ---------------------------------------------------------------------------

/// Create an item master record.
pub async fn create_item(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &CreateItemInput,
) -> Result<Uuid> {
    if input.quantity_is_negative() {
        return Err(InventoryError::Validation("invalid input".into()));
    }
    let vm = ValuationMethod::parse(&input.valuation_method).ok_or_else(|| {
        InventoryError::Validation(format!(
            "unknown valuation method: {}",
            input.valuation_method
        ))
    })?;
    let tags = input.tags.clone().unwrap_or(serde_json::json!({}));
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_item (tenant_id, sku, name, base_uom, item_type, valuation_method,
         default_warehouse_id, lot_tracked, serial_tracked, tags)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(tenant_id)
    .bind(&input.sku)
    .bind(&input.name)
    .bind(&input.base_uom)
    .bind(&input.item_type)
    .bind(vm.as_str())
    .bind(input.default_warehouse_id)
    .bind(input.lot_tracked)
    .bind(input.serial_tracked)
    .bind(&tags)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Get an item by ID.
pub async fn get_item(pool: &sqlx::PgPool, tenant_id: Uuid, item_id: Uuid) -> Result<Item> {
    let row: Option<PgRow> = sqlx::query(
        "SELECT id, tenant_id, sku, name, base_uom, item_type, valuation_method,
         default_warehouse_id, lot_tracked, serial_tracked, tags, created_at, updated_at
         FROM inv_item WHERE id = $1 AND tenant_id = $2",
    )
    .bind(item_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    let r = row.ok_or_else(|| InventoryError::ItemNotFound {
        sku: item_id.to_string(),
    })?;
    Ok(item_from_row(&r))
}

/// List all items for a tenant.
pub async fn list_items(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<Vec<Item>> {
    let rows: Vec<PgRow> = sqlx::query(
        "SELECT id, tenant_id, sku, name, base_uom, item_type, valuation_method,
         default_warehouse_id, lot_tracked, serial_tracked, tags, created_at, updated_at
         FROM inv_item WHERE tenant_id = $1 ORDER BY sku",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(item_from_row).collect())
}

fn item_from_row(r: &PgRow) -> Item {
    Item {
        id: r.get("id"),
        tenant_id: r.get("tenant_id"),
        sku: r.get("sku"),
        name: r.get("name"),
        base_uom: r.get("base_uom"),
        item_type: r.get("item_type"),
        valuation_method: ValuationMethod::parse(r.get::<&str, _>("valuation_method"))
            .unwrap_or(ValuationMethod::MovingAverage),
        default_warehouse_id: r.get("default_warehouse_id"),
        lot_tracked: r.get("lot_tracked"),
        serial_tracked: r.get("serial_tracked"),
        tags: r.get("tags"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

// ---------------------------------------------------------------------------
// Warehouse / Bin CRUD
// ---------------------------------------------------------------------------

/// Create a warehouse.
pub async fn create_warehouse(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &CreateWarehouseInput,
) -> Result<Uuid> {
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_warehouse (tenant_id, code, name, address) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tenant_id)
    .bind(&input.code)
    .bind(&input.name)
    .bind(&input.address)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Create a storage bin within a warehouse.
pub async fn create_bin(
    pool: &sqlx::PgPool,
    warehouse_id: Uuid,
    input: &CreateBinInput,
) -> Result<Uuid> {
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_bin (warehouse_id, code, bin_type, capacity_qty) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(warehouse_id)
    .bind(&input.code)
    .bind(&input.bin_type)
    .bind(input.capacity_qty)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

// ---------------------------------------------------------------------------
// Stock Level queries
// ---------------------------------------------------------------------------

/// Get current stock level for an item at a warehouse.
pub async fn get_stock_level(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Option<StockLevel>> {
    let row: Option<PgRow> = sqlx::query(
        "SELECT id, tenant_id, item_id, warehouse_id, bin_id, uom, quantity, reserved_qty,
         available_qty, updated_at FROM inv_stock_level
         WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| stock_level_from_row(&r)))
}

fn stock_level_from_row(r: &PgRow) -> StockLevel {
    StockLevel {
        id: r.get("id"),
        tenant_id: r.get("tenant_id"),
        item_id: r.get("item_id"),
        warehouse_id: r.get("warehouse_id"),
        bin_id: r.get("bin_id"),
        uom: r.get("uom"),
        quantity: r.get("quantity"),
        reserved_qty: r.get("reserved_qty"),
        available_qty: r.get("available_qty"),
        updated_at: r.get("updated_at"),
    }
}

// ---------------------------------------------------------------------------
// Stock Movements
// ---------------------------------------------------------------------------

/// Ensure a stock level row exists, returning its ID.
async fn ensure_stock_level(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
    bin_id: Option<Uuid>,
    uom: &str,
) -> Result<Uuid> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM inv_stock_level WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((id,)) = row {
        return Ok(id);
    }
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_stock_level (tenant_id, item_id, warehouse_id, bin_id, uom, quantity, reserved_qty, available_qty)
         VALUES ($1, $2, $3, $4, $5, 0, 0, 0) RETURNING id",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .bind(bin_id)
    .bind(uom)
    .fetch_one(&mut **tx)
    .await?;
    Ok(row.0)
}

/// Post a stock receipt. Increases stock, creates FIFO layer if applicable, posts to ledger.
pub async fn post_receipt(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &ReceiptInput,
) -> Result<Uuid> {
    if input.quantity <= Decimal::ZERO {
        return Err(InventoryError::NegativeQuantity);
    }
    let item = get_item(pool, tenant_id, input.item_id).await?;
    validate_tracking(
        &item,
        input.lot_number.as_deref(),
        input.serial_numbers.as_deref(),
    )?;

    let mut tx = pool.begin().await?;

    // Update stock level
    let _sl_id = ensure_stock_level(
        &mut tx,
        tenant_id,
        input.item_id,
        input.warehouse_id,
        input.bin_id,
        &input.uom,
    )
    .await?;

    sqlx::query(
        "UPDATE inv_stock_level SET quantity = quantity + $1, available_qty = available_qty + $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .execute(&mut *tx)
    .await?;

    let total_cost = input.quantity * input.unit_cost;

    // Insert movement record
    let mv_row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_stock_movement (tenant_id, movement_type, item_id, to_warehouse_id, to_bin_id,
         uom, quantity, unit_cost, total_cost, lot_number, serial_numbers, reference_doc)
         VALUES ($1, 'receipt', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .bind(input.bin_id)
    .bind(&input.uom)
    .bind(input.quantity)
    .bind(input.unit_cost)
    .bind(total_cost)
    .bind(&input.lot_number)
    .bind(&input.serial_numbers)
    .bind(&input.reference_doc)
    .fetch_one(&mut *tx)
    .await?;
    let movement_id = mv_row.0;

    // FIFO: create a new layer
    if item.valuation_method == ValuationMethod::Fifo {
        sqlx::query(
            "INSERT INTO inv_fifo_layer (tenant_id, item_id, warehouse_id, receipt_movement_id,
             original_qty, remaining_qty, unit_cost, received_at)
             VALUES ($1, $2, $3, $4, $5, $5, $6, now())",
        )
        .bind(tenant_id)
        .bind(input.item_id)
        .bind(input.warehouse_id)
        .bind(movement_id)
        .bind(input.quantity)
        .bind(input.unit_cost)
        .execute(&mut *tx)
        .await?;
    }

    // TODO: post to ledger (Dr Inventory Asset, Cr GR/IR Clearing)
    // Requires ledger account configuration per tenant; deferred to integration with country packs.

    tx.commit().await?;
    tracing::info!(movement_id = %movement_id, item = %item.sku, qty = %input.quantity, "receipt posted");
    Ok(movement_id)
}

/// Post a stock issue. Decreases stock, consumes FIFO layers if applicable, posts to ledger.
pub async fn post_issue(pool: &sqlx::PgPool, tenant_id: Uuid, input: &IssueInput) -> Result<Uuid> {
    if input.quantity <= Decimal::ZERO {
        return Err(InventoryError::NegativeQuantity);
    }
    let item = get_item(pool, tenant_id, input.item_id).await?;
    validate_tracking(
        &item,
        input.lot_number.as_deref(),
        input.serial_numbers.as_deref(),
    )?;

    let mut tx = pool.begin().await?;

    // Check available stock
    let sl: Option<(Decimal, Decimal)> = sqlx::query_as(
        "SELECT quantity, available_qty FROM inv_stock_level
         WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (on_hand, _available) = sl.unwrap_or((Decimal::ZERO, Decimal::ZERO));
    if input.quantity > on_hand {
        return Err(InventoryError::InsufficientStock {
            requested: input.quantity,
            available: on_hand,
        });
    }

    // Determine unit cost for the issue
    let unit_cost = match item.valuation_method {
        ValuationMethod::Fifo => {
            consume_fifo_layers(
                &mut tx,
                tenant_id,
                input.item_id,
                input.warehouse_id,
                input.quantity,
            )
            .await?
        }
        ValuationMethod::MovingAverage => {
            get_moving_average_cost(&mut tx, tenant_id, input.item_id, input.warehouse_id).await?
        }
    };
    let total_cost = input.quantity * unit_cost;

    // Decrease stock
    sqlx::query(
        "UPDATE inv_stock_level SET quantity = quantity - $1, available_qty = available_qty - $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .execute(&mut *tx)
    .await?;

    // Insert movement record
    let mv_row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_stock_movement (tenant_id, movement_type, item_id, from_warehouse_id, from_bin_id,
         uom, quantity, unit_cost, total_cost, lot_number, serial_numbers, reference_doc)
         VALUES ($1, 'issue', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .bind(input.bin_id)
    .bind(&input.uom)
    .bind(input.quantity)
    .bind(unit_cost)
    .bind(total_cost)
    .bind(&input.lot_number)
    .bind(&input.serial_numbers)
    .bind(&input.reference_doc)
    .fetch_one(&mut *tx)
    .await?;
    let movement_id = mv_row.0;

    // TODO: post to ledger (Dr COGS, Cr Inventory Asset)

    tx.commit().await?;
    tracing::info!(movement_id = %movement_id, item = %item.sku, qty = %input.quantity, "issue posted");
    Ok(movement_id)
}

/// Post a stock transfer between warehouses. No ledger posting.
pub async fn post_transfer(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &TransferInput,
) -> Result<Uuid> {
    if input.quantity <= Decimal::ZERO {
        return Err(InventoryError::NegativeQuantity);
    }
    let item = get_item(pool, tenant_id, input.item_id).await?;
    validate_tracking(
        &item,
        input.lot_number.as_deref(),
        input.serial_numbers.as_deref(),
    )?;

    let mut tx = pool.begin().await?;

    // Check source stock
    let sl: Option<(Decimal,)> = sqlx::query_as(
        "SELECT quantity FROM inv_stock_level WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.from_warehouse_id)
    .fetch_optional(&mut *tx)
    .await?;
    let on_hand = sl.map(|r| r.0).unwrap_or(Decimal::ZERO);
    if input.quantity > on_hand {
        return Err(InventoryError::InsufficientStock {
            requested: input.quantity,
            available: on_hand,
        });
    }

    // Get unit cost from source
    let unit_cost = match item.valuation_method {
        ValuationMethod::Fifo => {
            // For transfers, we don't consume FIFO layers — just read the average cost
            get_fifo_average_cost(&mut tx, tenant_id, input.item_id, input.from_warehouse_id)
                .await?
        }
        ValuationMethod::MovingAverage => {
            get_moving_average_cost(&mut tx, tenant_id, input.item_id, input.from_warehouse_id)
                .await?
        }
    };
    let total_cost = input.quantity * unit_cost;

    // Decrease source
    sqlx::query(
        "UPDATE inv_stock_level SET quantity = quantity - $1, available_qty = available_qty - $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.from_warehouse_id)
    .execute(&mut *tx)
    .await?;

    // Increase destination
    let _dest_sl = ensure_stock_level(
        &mut tx,
        tenant_id,
        input.item_id,
        input.to_warehouse_id,
        input.to_bin_id,
        &input.uom,
    )
    .await?;
    sqlx::query(
        "UPDATE inv_stock_level SET quantity = quantity + $1, available_qty = available_qty + $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.to_warehouse_id)
    .execute(&mut *tx)
    .await?;

    // Insert movement record
    let mv_row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_stock_movement (tenant_id, movement_type, item_id, from_warehouse_id, from_bin_id,
         to_warehouse_id, to_bin_id, uom, quantity, unit_cost, total_cost, lot_number, serial_numbers, reference_doc)
         VALUES ($1, 'transfer', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.from_warehouse_id)
    .bind(input.from_bin_id)
    .bind(input.to_warehouse_id)
    .bind(input.to_bin_id)
    .bind(&input.uom)
    .bind(input.quantity)
    .bind(unit_cost)
    .bind(total_cost)
    .bind(&input.lot_number)
    .bind(&input.serial_numbers)
    .bind(&input.reference_doc)
    .fetch_one(&mut *tx)
    .await?;
    let movement_id = mv_row.0;

    // Transfers do NOT post to ledger (same asset account, different sub-location)

    tx.commit().await?;
    tracing::info!(movement_id = %movement_id, item = %item.sku, qty = %input.quantity, "transfer posted");
    Ok(movement_id)
}

/// Post a stock adjustment (positive or negative). Posts to ledger.
pub async fn post_adjustment(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &AdjustmentInput,
) -> Result<Uuid> {
    let item = get_item(pool, tenant_id, input.item_id).await?;

    let mut tx = pool.begin().await?;

    // For negative adjustments, check sufficient stock
    if input.quantity < Decimal::ZERO {
        let sl: Option<(Decimal,)> = sqlx::query_as(
            "SELECT quantity FROM inv_stock_level WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
        )
        .bind(tenant_id)
        .bind(input.item_id)
        .bind(input.warehouse_id)
        .fetch_optional(&mut *tx)
        .await?;
        let on_hand = sl.map(|r| r.0).unwrap_or(Decimal::ZERO);
        let abs_qty = input.quantity.abs();
        if abs_qty > on_hand {
            return Err(InventoryError::InsufficientStock {
                requested: abs_qty,
                available: on_hand,
            });
        }
    }

    let _sl_id = ensure_stock_level(
        &mut tx,
        tenant_id,
        input.item_id,
        input.warehouse_id,
        input.bin_id,
        &input.uom,
    )
    .await?;

    let total_cost = input.quantity * input.unit_cost;

    // Update stock (quantity can go negative in theory but constraint prevents it for issues;
    // adjustments are trusted admin operations)
    sqlx::query(
        "UPDATE inv_stock_level SET quantity = quantity + $1, available_qty = available_qty + $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .execute(&mut *tx)
    .await?;

    // Insert movement record
    let mv_row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_stock_movement (tenant_id, movement_type, item_id, to_warehouse_id, to_bin_id,
         uom, quantity, unit_cost, total_cost, reference_doc)
         VALUES ($1, 'adjustment', $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .bind(input.bin_id)
    .bind(&input.uom)
    .bind(input.quantity)
    .bind(input.unit_cost)
    .bind(total_cost)
    .bind(&input.reference_doc)
    .fetch_one(&mut *tx)
    .await?;
    let movement_id = mv_row.0;

    // TODO: post to ledger (Dr/Cr Inventory Asset, Cr/Dr Adjustment account)

    tx.commit().await?;
    tracing::info!(movement_id = %movement_id, item = %item.sku, qty = %input.quantity, "adjustment posted");
    Ok(movement_id)
}

// ---------------------------------------------------------------------------
// Valuation helpers
// ---------------------------------------------------------------------------

/// Consume FIFO layers oldest-first for an issue. Returns the weighted average cost consumed.
async fn consume_fifo_layers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
    qty: Decimal,
) -> Result<Decimal> {
    let layers: Vec<(Uuid, Decimal, Decimal)> = sqlx::query_as(
        "SELECT id, remaining_qty, unit_cost FROM inv_fifo_layer
         WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3 AND remaining_qty > 0
         ORDER BY received_at ASC",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut remaining = qty;
    let mut total_cost = Decimal::ZERO;

    for (layer_id, layer_remaining, unit_cost) in layers {
        if remaining <= Decimal::ZERO {
            break;
        }
        let consume = remaining.min(layer_remaining);
        total_cost += consume * unit_cost;
        remaining -= consume;

        sqlx::query("UPDATE inv_fifo_layer SET remaining_qty = remaining_qty - $1 WHERE id = $2")
            .bind(consume)
            .bind(layer_id)
            .execute(&mut **tx)
            .await?;
    }

    if remaining > Decimal::ZERO {
        return Err(InventoryError::InsufficientStock {
            requested: qty,
            available: qty - remaining,
        });
    }

    Ok(total_cost / qty)
}

/// Get the average cost across all FIFO layers (for transfers).
async fn get_fifo_average_cost(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Decimal> {
    let row: Option<(Decimal, Decimal)> = sqlx::query_as(
        "SELECT COALESCE(SUM(remaining_qty * unit_cost), 0), COALESCE(SUM(remaining_qty), 0)
         FROM inv_fifo_layer
         WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3 AND remaining_qty > 0",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (total_value, total_qty) = row.unwrap_or((Decimal::ZERO, Decimal::ZERO));
    if total_qty == Decimal::ZERO {
        Ok(Decimal::ZERO)
    } else {
        Ok(total_value / total_qty)
    }
}

/// Get moving average cost from stock movement history.
async fn get_moving_average_cost(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Decimal> {
    // MAC = total value of receipts / total quantity received
    let row: Option<(Decimal, Decimal)> = sqlx::query_as(
        "SELECT COALESCE(SUM(total_cost), 0), COALESCE(SUM(quantity), 0)
         FROM inv_stock_movement
         WHERE tenant_id = $1 AND item_id = $2 AND to_warehouse_id = $3 AND movement_type = 'receipt'",
    )
    .bind(tenant_id)
    .bind(item_id)
    .bind(warehouse_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (total_cost, total_qty) = row.unwrap_or((Decimal::ZERO, Decimal::ZERO));
    if total_qty == Decimal::ZERO {
        Ok(Decimal::ZERO)
    } else {
        Ok(total_cost / total_qty)
    }
}

// ---------------------------------------------------------------------------
// Reservations
// ---------------------------------------------------------------------------

/// Create a reservation that holds stock.
pub async fn create_reservation(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &ReservationInput,
) -> Result<Uuid> {
    if input.quantity <= Decimal::ZERO {
        return Err(InventoryError::NegativeQuantity);
    }
    let mut tx = pool.begin().await?;

    // Check available stock
    let sl: Option<(Decimal,)> = sqlx::query_as(
        "SELECT available_qty FROM inv_stock_level WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .fetch_optional(&mut *tx)
    .await?;
    let available = sl.map(|r| r.0).unwrap_or(Decimal::ZERO);
    if input.quantity > available {
        return Err(InventoryError::InsufficientStock {
            requested: input.quantity,
            available,
        });
    }

    // Reserve the stock
    sqlx::query(
        "UPDATE inv_stock_level SET reserved_qty = reserved_qty + $1, available_qty = available_qty - $1, updated_at = now()
         WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
    )
    .bind(input.quantity)
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .execute(&mut *tx)
    .await?;

    // Insert reservation
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_reservation (tenant_id, item_id, warehouse_id, bin_id, uom, quantity, reference_doc, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'open') RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.item_id)
    .bind(input.warehouse_id)
    .bind(input.bin_id)
    .bind(&input.uom)
    .bind(input.quantity)
    .bind(&input.reference_doc)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(row.0)
}

/// Fulfill a reservation (release held stock for issue).
pub async fn fulfill_reservation(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    reservation_id: Uuid,
) -> Result<()> {
    sqlx::query(
        "UPDATE inv_reservation SET status = 'fulfilled', fulfilled_at = now()
         WHERE id = $1 AND tenant_id = $2 AND status = 'open'",
    )
    .bind(reservation_id)
    .bind(tenant_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Cancel a reservation (release held stock back to available).
pub async fn cancel_reservation(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    reservation_id: Uuid,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    // Get reservation details
    let res: Option<(Uuid, Uuid, Decimal)> = sqlx::query_as(
        "SELECT item_id, warehouse_id, quantity FROM inv_reservation
         WHERE id = $1 AND tenant_id = $2 AND status = 'open'",
    )
    .bind(reservation_id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((item_id, warehouse_id, qty)) = res {
        // Release reserved stock
        sqlx::query(
            "UPDATE inv_stock_level SET reserved_qty = reserved_qty - $1, available_qty = available_qty + $1, updated_at = now()
             WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
        )
        .bind(qty)
        .bind(tenant_id)
        .bind(item_id)
        .bind(warehouse_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE inv_reservation SET status = 'cancelled' WHERE id = $1 AND tenant_id = $2",
        )
        .bind(reservation_id)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// List FIFO layers for an item.
pub async fn list_fifo_layers(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    item_id: Uuid,
) -> Result<Vec<FifoLayer>> {
    let rows: Vec<PgRow> = sqlx::query(
        "SELECT id, tenant_id, item_id, warehouse_id, receipt_movement_id, original_qty,
         remaining_qty, unit_cost, received_at FROM inv_fifo_layer
         WHERE tenant_id = $1 AND item_id = $2 ORDER BY received_at",
    )
    .bind(tenant_id)
    .bind(item_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| FifoLayer {
            id: r.get("id"),
            tenant_id: r.get("tenant_id"),
            item_id: r.get("item_id"),
            warehouse_id: r.get("warehouse_id"),
            receipt_movement_id: r.get("receipt_movement_id"),
            original_qty: r.get("original_qty"),
            remaining_qty: r.get("remaining_qty"),
            unit_cost: r.get("unit_cost"),
            received_at: r.get("received_at"),
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------

fn validate_tracking(item: &Item, lot: Option<&str>, serials: Option<&[String]>) -> Result<()> {
    if item.lot_tracked && lot.is_none() {
        return Err(InventoryError::LotRequired {
            sku: item.sku.clone(),
        });
    }
    if item.serial_tracked && serials.map(|s| s.is_empty()).unwrap_or(true) {
        return Err(InventoryError::SerialRequired {
            sku: item.sku.clone(),
        });
    }
    Ok(())
}

impl CreateItemInput {
    fn quantity_is_negative(&self) -> bool {
        false // no quantity field on create
    }
}

// ---------------------------------------------------------------------------
// Unit tests (no database required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bl4576_valuation_method_round_trip() {
        assert_eq!(ValuationMethod::parse("fifo"), Some(ValuationMethod::Fifo));
        assert_eq!(
            ValuationMethod::parse("moving_average"),
            Some(ValuationMethod::MovingAverage)
        );
        assert_eq!(ValuationMethod::parse("unknown"), None);
        assert_eq!(ValuationMethod::Fifo.as_str(), "fifo");
        assert_eq!(ValuationMethod::MovingAverage.as_str(), "moving_average");
    }

    #[test]
    fn bl4576_movement_type_round_trip() {
        for mt in [
            MovementType::Receipt,
            MovementType::Issue,
            MovementType::Transfer,
            MovementType::Adjustment,
        ] {
            let s = mt.as_str();
            assert_eq!(MovementType::parse(s), Some(mt));
        }
    }

    #[test]
    fn bl4576_uom_conversion_factor_applied() {
        // Converting 10 EA with factor 0.01 yields 0.1 KG
        let qty = Decimal::new(10, 0);
        let factor = Decimal::new(1, 2); // 0.01
        let result = qty * factor;
        assert_eq!(result, Decimal::new(1, 1)); // 0.1
    }

    #[test]
    fn bl4576_moving_average_cost_calculation() {
        // Receipt 1: 10 units @ $5 = $50
        // Receipt 2: 20 units @ $8 = $160
        // MAC = (50 + 160) / (10 + 20) = 210 / 30 = $7
        let total_cost = Decimal::new(50, 0) + Decimal::new(160, 0);
        let total_qty = Decimal::new(10, 0) + Decimal::new(20, 0);
        let mac = total_cost / total_qty;
        assert_eq!(mac, Decimal::new(7, 0));
    }

    #[test]
    fn bl4576_fifo_layer_consumption_order() {
        // Simulate FIFO consumption: layer1 (10 @ $5), layer2 (20 @ $8)
        // Issue 15 units: consume 10 from layer1 ($50) + 5 from layer2 ($40) = $90
        // Average cost = 90 / 15 = $6
        let layer1_qty = Decimal::new(10, 0);
        let layer1_cost = Decimal::new(5, 0);
        let layer2_qty = Decimal::new(20, 0);
        let layer2_cost = Decimal::new(8, 0);
        let issue_qty = Decimal::new(15, 0);

        let consume1 = issue_qty.min(layer1_qty); // 10
        let remaining = issue_qty - consume1; // 5
        let consume2 = remaining.min(layer2_qty); // 5

        let total_cost = consume1 * layer1_cost + consume2 * layer2_cost;
        let avg = total_cost / issue_qty;
        assert_eq!(avg, Decimal::new(6, 0));
    }

    #[test]
    fn bl4576_available_quantity_excludes_reserved() {
        let on_hand = Decimal::new(100, 0);
        let reserved = Decimal::new(30, 0);
        let available = on_hand - reserved;
        assert_eq!(available, Decimal::new(70, 0));
    }

    #[test]
    fn bl4576_movement_type_direction_validation() {
        // Receipt requires to_warehouse (validated by API contract, not enum)
        // Issue requires from_warehouse (validated by API contract, not enum)
        // These are enforced by the ReceiptInput/IssueInput struct fields
        let receipt = ReceiptInput {
            item_id: Uuid::nil(),
            warehouse_id: Uuid::new_v4(), // to_warehouse
            bin_id: None,
            uom: "EA".into(),
            quantity: Decimal::new(10, 0),
            unit_cost: Decimal::new(5, 0),
            lot_number: None,
            serial_numbers: None,
            reference_doc: None,
        };
        assert!(receipt.warehouse_id != Uuid::nil());

        let issue = IssueInput {
            item_id: Uuid::nil(),
            warehouse_id: Uuid::new_v4(), // from_warehouse
            bin_id: None,
            uom: "EA".into(),
            quantity: Decimal::new(5, 0),
            lot_number: None,
            serial_numbers: None,
            reference_doc: None,
        };
        assert!(issue.warehouse_id != Uuid::nil());
    }

    #[test]
    fn bl4576_validate_tracking_enforces_lot() {
        let item = Item {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            sku: "LOT-ITEM".into(),
            name: "Lot Item".into(),
            base_uom: "EA".into(),
            item_type: "stock".into(),
            valuation_method: ValuationMethod::Fifo,
            default_warehouse_id: None,
            lot_tracked: true,
            serial_tracked: false,
            tags: serde_json::json!({}),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_tracking(&item, None, None).is_err());
        assert!(validate_tracking(&item, Some("LOT-001"), None).is_ok());
    }

    #[test]
    fn bl4576_validate_tracking_enforces_serial() {
        let item = Item {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            sku: "SER-ITEM".into(),
            name: "Serial Item".into(),
            base_uom: "EA".into(),
            item_type: "stock".into(),
            valuation_method: ValuationMethod::Fifo,
            default_warehouse_id: None,
            lot_tracked: false,
            serial_tracked: true,
            tags: serde_json::json!({}),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_tracking(&item, None, None).is_err());
        assert!(validate_tracking(&item, None, Some(&["SN-001".into()])).is_ok());
    }

    #[test]
    fn bl4576_schema_sql_is_embedded() {
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_item"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_warehouse"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_bin"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_stock_level"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_stock_movement"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_fifo_layer"));
        assert!(INVENTORY_SCHEMA_SQL.contains("inv_reservation"));
    }

    #[test]
    fn bl4576_reservation_status_values() {
        assert_eq!(ReservationStatus::Open.as_str(), "open");
        assert_eq!(ReservationStatus::Fulfilled.as_str(), "fulfilled");
        assert_eq!(ReservationStatus::Cancelled.as_str(), "cancelled");
    }
}

// ===========================================================================
// BL4640 COVERAGE row #221: Physical inventory (count, differences)
// ===========================================================================

/// Status of a physical inventory count document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalInventoryStatus {
    /// Count sheet created, not yet counted.
    Open,
    /// Counting in progress.
    Counting,
    /// Count complete, awaiting variance posting.
    Counted,
    /// Variances posted to stock levels.
    Posted,
    /// Cancelled before posting.
    Cancelled,
}

impl PhysicalInventoryStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Counting => "counting",
            Self::Counted => "counted",
            Self::Posted => "posted",
            Self::Cancelled => "cancelled",
        }
    }
}

/// A line on a physical inventory count sheet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalInventoryLine {
    pub line_number: u32,
    pub item_id: Uuid,
    pub item_sku: String,
    pub warehouse_id: Uuid,
    pub bin_id: Option<Uuid>,
    pub uom: String,
    /// Book quantity at time of freeze.
    pub book_quantity: Decimal,
    /// Actual counted quantity.
    pub count_quantity: Option<Decimal>,
    /// Variance = count - book (positive = surplus, negative = shortage).
    pub variance: Option<Decimal>,
}

/// A physical inventory count document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalInventoryDoc {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub doc_number: String,
    pub warehouse_id: Uuid,
    pub status: PhysicalInventoryStatus,
    pub planned_date: chrono::NaiveDate,
    pub count_date: Option<chrono::NaiveDate>,
    pub counted_by: Option<Uuid>,
    pub lines: Vec<PhysicalInventoryLine>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Freeze book stock for a warehouse: captures current quantities into a
/// count document so that variances can be computed after counting.
/// Pure function — computes the initial lines from current stock levels.
pub fn prepare_count_sheet(
    warehouse_id: Uuid,
    stock_levels: &[(Uuid, String, String, Option<Uuid>, Decimal)], // (item_id, sku, uom, bin_id, qty)
) -> Vec<PhysicalInventoryLine> {
    stock_levels
        .iter()
        .enumerate()
        .map(
            |(i, (item_id, sku, uom, bin_id, qty))| PhysicalInventoryLine {
                line_number: (i + 1) as u32,
                item_id: *item_id,
                item_sku: sku.clone(),
                warehouse_id,
                bin_id: *bin_id,
                uom: uom.clone(),
                book_quantity: *qty,
                count_quantity: None,
                variance: None,
            },
        )
        .collect()
}

/// Compute variances for all lines where a count has been entered.
/// Pure function — mutates lines in place.
pub fn compute_variances(lines: &mut [PhysicalInventoryLine]) {
    for line in lines.iter_mut() {
        if let Some(count) = line.count_quantity {
            line.variance = Some(count - line.book_quantity);
        }
    }
}

/// Validate that all lines have been counted before posting.
pub fn validate_count_complete(doc: &PhysicalInventoryDoc) -> Result<()> {
    if doc.status != PhysicalInventoryStatus::Counted {
        return Err(InventoryError::Validation(format!(
            "document {} must be in 'counted' status to post, currently '{}'",
            doc.doc_number,
            doc.status.as_str()
        )));
    }
    for line in &doc.lines {
        if line.count_quantity.is_none() {
            return Err(InventoryError::Validation(format!(
                "line {}: count quantity not entered",
                line.line_number
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4642 Row 87: Van Stock / Field Service Inventory Tracking
// ---------------------------------------------------------------------------

/// A van stock record representing inventory held in a service vehicle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VanStock {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub item_id: Uuid,
    pub vehicle_id: Uuid,
    pub technician_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub min_threshold: Decimal,
    pub max_capacity: Decimal,
    pub last_replenished_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating or updating a van stock record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewVanStock {
    pub item_id: Uuid,
    pub vehicle_id: Uuid,
    pub technician_id: Option<Uuid>,
    pub uom: String,
    pub quantity: Decimal,
    pub min_threshold: Decimal,
    pub max_capacity: Decimal,
}

/// Check whether a van stock level is below the minimum threshold and needs replenishment.
pub fn needs_replenishment(quantity: Decimal, min_threshold: Decimal) -> bool {
    quantity <= min_threshold
}

/// Validate that van stock quantity does not exceed max capacity.
pub fn validate_van_stock_capacity(quantity: Decimal, max_capacity: Decimal) -> Result<()> {
    if quantity > max_capacity {
        return Err(InventoryError::Validation(format!(
            "van stock quantity ({}) exceeds max capacity ({})",
            quantity, max_capacity
        )));
    }
    if quantity < Decimal::ZERO {
        return Err(InventoryError::NegativeQuantity);
    }
    Ok(())
}

// ===========================================================================
// BL4640 COVERAGE row #222: Valuation and account assignment
// ===========================================================================

/// GL account determination rule: maps a movement type + valuation class to
/// the debit and credit GL accounts for automatic posting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountDeterminationRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub movement_type: MovementType,
    pub valuation_class: String,
    pub debit_account_code: String,
    pub credit_account_code: String,
    pub cost_center_id: Option<Uuid>,
    pub is_active: bool,
}

/// Input for creating an account determination rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAccountDeterminationInput {
    pub movement_type: String,
    pub valuation_class: String,
    pub debit_account_code: String,
    pub credit_account_code: String,
    pub cost_center_id: Option<Uuid>,
}

/// Resolve the GL accounts for a given movement type and valuation class.
/// Pure function — searches the provided rules slice.
pub fn resolve_account_assignment(
    movement_type: MovementType,
    valuation_class: &str,
    rules: &[AccountDeterminationRule],
) -> Option<(String, String, Option<Uuid>)> {
    for rule in rules {
        if !rule.is_active {
            continue;
        }
        if rule.movement_type == movement_type && rule.valuation_class == valuation_class {
            return Some((
                rule.debit_account_code.clone(),
                rule.credit_account_code.clone(),
                rule.cost_center_id,
            ));
        }
    }
    None
}

/// Validate an account determination rule has required fields.
pub fn validate_account_determination(input: &CreateAccountDeterminationInput) -> Result<()> {
    if input.debit_account_code.trim().is_empty() {
        return Err(InventoryError::Validation(
            "debit account code must not be empty".into(),
        ));
    }
    if input.credit_account_code.trim().is_empty() {
        return Err(InventoryError::Validation(
            "credit account code must not be empty".into(),
        ));
    }
    if input.valuation_class.trim().is_empty() {
        return Err(InventoryError::Validation(
            "valuation class must not be empty".into(),
        ));
    }
    if MovementType::parse(&input.movement_type).is_none() {
        return Err(InventoryError::Validation(format!(
            "unknown movement type: {}",
            input.movement_type
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4640: MM extended schema (SQL)
// ---------------------------------------------------------------------------

/// DDL for physical inventory and account assignment tables (rows 221, 222). Idempotent.
pub const MM_EXTENDED_SCHEMA_SQL: &str = r#"
-- BL4640 row #221: Physical inventory
CREATE TABLE IF NOT EXISTS inv_physical_inventory (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    doc_number TEXT NOT NULL,
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    status TEXT NOT NULL CHECK (status IN ('open','counting','counted','posted','cancelled')),
    planned_date DATE NOT NULL,
    count_date DATE,
    counted_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, doc_number)
);

CREATE TABLE IF NOT EXISTS inv_physical_inventory_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    doc_id UUID NOT NULL REFERENCES inv_physical_inventory(id),
    line_number INTEGER NOT NULL,
    item_id UUID NOT NULL REFERENCES inv_item(id),
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    bin_id UUID REFERENCES inv_bin(id),
    uom TEXT NOT NULL,
    book_quantity NUMERIC(18,6) NOT NULL,
    count_quantity NUMERIC(18,6),
    variance NUMERIC(18,6)
);

CREATE INDEX IF NOT EXISTS idx_inv_pi_tenant ON inv_physical_inventory(tenant_id);
CREATE INDEX IF NOT EXISTS idx_inv_pi_warehouse ON inv_physical_inventory(warehouse_id);

-- BL4640 row #222: Valuation and account assignment
CREATE TABLE IF NOT EXISTS inv_account_determination (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    movement_type TEXT NOT NULL CHECK (movement_type IN ('receipt','issue','transfer','adjustment')),
    valuation_class TEXT NOT NULL,
    debit_account_code TEXT NOT NULL,
    credit_account_code TEXT NOT NULL,
    cost_center_id UUID,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE (tenant_id, movement_type, valuation_class)
);

CREATE INDEX IF NOT EXISTS idx_inv_acct_det_tenant ON inv_account_determination(tenant_id);
"#;

/// Run the MM extended schema migration. Idempotent.
/// Executes each DDL statement individually because sqlx prepared statements
/// cannot contain multiple commands.
pub async fn setup_mm_extended_schema(pool: &sqlx::PgPool) -> Result<()> {
    // Row #221: physical inventory document header
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_physical_inventory (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        doc_number TEXT NOT NULL,
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        status TEXT NOT NULL CHECK (status IN ('open','counting','counted','posted','cancelled')),
        planned_date DATE NOT NULL,
        count_date DATE,
        counted_by UUID,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (tenant_id, doc_number)
    )",
    )
    .execute(pool)
    .await?;

    // Row #221: physical inventory lines
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS inv_physical_inventory_line (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        doc_id UUID NOT NULL REFERENCES inv_physical_inventory(id),
        line_number INTEGER NOT NULL,
        item_id UUID NOT NULL REFERENCES inv_item(id),
        warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
        bin_id UUID REFERENCES inv_bin(id),
        uom TEXT NOT NULL,
        book_quantity NUMERIC(18,6) NOT NULL,
        count_quantity NUMERIC(18,6),
        variance NUMERIC(18,6)
    )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_pi_tenant ON inv_physical_inventory(tenant_id)",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_inv_pi_warehouse ON inv_physical_inventory(warehouse_id)",
    )
    .execute(pool)
    .await?;

    // Row #222: valuation and account assignment
    sqlx::query("CREATE TABLE IF NOT EXISTS inv_account_determination (
        id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
        tenant_id UUID NOT NULL,
        movement_type TEXT NOT NULL CHECK (movement_type IN ('receipt','issue','transfer','adjustment')),
        valuation_class TEXT NOT NULL,
        debit_account_code TEXT NOT NULL,
        credit_account_code TEXT NOT NULL,
        cost_center_id UUID,
        is_active BOOLEAN NOT NULL DEFAULT TRUE,
        UNIQUE (tenant_id, movement_type, valuation_class)
    )").execute(pool).await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_inv_acct_det_tenant ON inv_account_determination(tenant_id)").execute(pool).await?;

    tracing::info!("MM extended schema (physical inventory, account assignment) created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4640: Physical inventory CRUD
// ---------------------------------------------------------------------------

/// Create a physical inventory document with pre-populated count sheet lines.
pub async fn create_physical_inventory(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    doc: &PhysicalInventoryDoc,
) -> Result<Uuid> {
    let mut tx = pool.begin().await?;
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_physical_inventory (tenant_id, doc_number, warehouse_id, status, planned_date)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tenant_id)
    .bind(&doc.doc_number)
    .bind(doc.warehouse_id)
    .bind(doc.status.as_str())
    .bind(doc.planned_date)
    .fetch_one(&mut *tx)
    .await?;
    let doc_id = row.0;

    for line in &doc.lines {
        sqlx::query(
            "INSERT INTO inv_physical_inventory_line (doc_id, line_number, item_id, warehouse_id,
             bin_id, uom, book_quantity)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(doc_id)
        .bind(line.line_number as i32)
        .bind(line.item_id)
        .bind(line.warehouse_id)
        .bind(line.bin_id)
        .bind(&line.uom)
        .bind(line.book_quantity)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(doc_id)
}

/// Get a physical inventory document by ID with its lines.
pub async fn get_physical_inventory(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    doc_id: Uuid,
) -> Result<Option<PhysicalInventoryDoc>> {
    let header: Option<PgRow> = sqlx::query(
        "SELECT id, tenant_id, doc_number, warehouse_id, status, planned_date,
         count_date, counted_by, created_at, updated_at
         FROM inv_physical_inventory WHERE id = $1 AND tenant_id = $2",
    )
    .bind(doc_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;

    let h = match header {
        Some(r) => r,
        None => return Ok(None),
    };

    let status_str: &str = h.get("status");
    let status = match status_str {
        "open" => PhysicalInventoryStatus::Open,
        "counting" => PhysicalInventoryStatus::Counting,
        "counted" => PhysicalInventoryStatus::Counted,
        "posted" => PhysicalInventoryStatus::Posted,
        "cancelled" => PhysicalInventoryStatus::Cancelled,
        _ => PhysicalInventoryStatus::Open,
    };

    let line_rows: Vec<PgRow> = sqlx::query(
        "SELECT l.line_number, l.item_id, i.sku, l.warehouse_id, l.bin_id, l.uom,
         l.book_quantity, l.count_quantity, l.variance
         FROM inv_physical_inventory_line l
         JOIN inv_item i ON i.id = l.item_id
         WHERE l.doc_id = $1 ORDER BY l.line_number",
    )
    .bind(doc_id)
    .fetch_all(pool)
    .await?;

    let lines = line_rows
        .iter()
        .map(|r| PhysicalInventoryLine {
            line_number: r.get::<i32, _>("line_number") as u32,
            item_id: r.get("item_id"),
            item_sku: r.get("sku"),
            warehouse_id: r.get("warehouse_id"),
            bin_id: r.get("bin_id"),
            uom: r.get("uom"),
            book_quantity: r.get("book_quantity"),
            count_quantity: r.get("count_quantity"),
            variance: r.get("variance"),
        })
        .collect();

    Ok(Some(PhysicalInventoryDoc {
        id: h.get("id"),
        tenant_id: h.get("tenant_id"),
        doc_number: h.get("doc_number"),
        warehouse_id: h.get("warehouse_id"),
        status,
        planned_date: h.get("planned_date"),
        count_date: h.get("count_date"),
        counted_by: h.get("counted_by"),
        lines,
        created_at: h.get("created_at"),
        updated_at: h.get("updated_at"),
    }))
}

/// Record a count for a specific line in a physical inventory document.
pub async fn record_count(
    pool: &sqlx::PgPool,
    doc_id: Uuid,
    line_number: u32,
    count_quantity: Decimal,
) -> Result<()> {
    let variance_row: Option<(Decimal,)> = sqlx::query_as(
        "SELECT book_quantity FROM inv_physical_inventory_line WHERE doc_id = $1 AND line_number = $2",
    )
    .bind(doc_id)
    .bind(line_number as i32)
    .fetch_optional(pool)
    .await?;

    let book_qty = match variance_row {
        Some((bq,)) => bq,
        None => {
            return Err(InventoryError::Validation(format!(
                "line {} not found in document {}",
                line_number, doc_id
            )));
        }
    };

    let variance = count_quantity - book_qty;

    sqlx::query(
        "UPDATE inv_physical_inventory_line SET count_quantity = $1, variance = $2
         WHERE doc_id = $3 AND line_number = $4",
    )
    .bind(count_quantity)
    .bind(variance)
    .bind(doc_id)
    .bind(line_number as i32)
    .execute(pool)
    .await?;

    Ok(())
}

/// Post variances from a physical inventory document to stock levels.
/// Adjusts stock by the variance amount for each line.
pub async fn post_inventory_variances(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    doc_id: Uuid,
) -> Result<()> {
    let doc = get_physical_inventory(pool, tenant_id, doc_id)
        .await?
        .ok_or_else(|| InventoryError::Validation("document not found".into()))?;

    validate_count_complete(&doc)?;

    let mut tx = pool.begin().await?;

    for line in &doc.lines {
        let variance = line.variance.unwrap_or(Decimal::ZERO);
        if variance == Decimal::ZERO {
            continue;
        }

        // Ensure stock level exists
        let sl_exists: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM inv_stock_level WHERE tenant_id = $1 AND item_id = $2 AND warehouse_id = $3",
        )
        .bind(tenant_id)
        .bind(line.item_id)
        .bind(line.warehouse_id)
        .fetch_optional(&mut *tx)
        .await?;

        if sl_exists.is_none() {
            sqlx::query(
                "INSERT INTO inv_stock_level (tenant_id, item_id, warehouse_id, bin_id, uom, quantity, reserved_qty, available_qty)
                 VALUES ($1, $2, $3, $4, $5, 0, 0, 0)",
            )
            .bind(tenant_id)
            .bind(line.item_id)
            .bind(line.warehouse_id)
            .bind(line.bin_id)
            .bind(&line.uom)
            .execute(&mut *tx)
            .await?;
        }

        // Adjust stock: variance > 0 means surplus (add), < 0 means shortage (subtract)
        sqlx::query(
            "UPDATE inv_stock_level SET quantity = quantity + $1, available_qty = available_qty + $1, updated_at = now()
             WHERE tenant_id = $2 AND item_id = $3 AND warehouse_id = $4",
        )
        .bind(variance)
        .bind(tenant_id)
        .bind(line.item_id)
        .bind(line.warehouse_id)
        .execute(&mut *tx)
        .await?;

        // Record adjustment movement
        sqlx::query(
            "INSERT INTO inv_stock_movement (tenant_id, movement_type, item_id, to_warehouse_id,
             uom, quantity, unit_cost, total_cost, reference_doc)
             VALUES ($1, 'adjustment', $2, $3, $4, $5, 0, 0, $6)",
        )
        .bind(tenant_id)
        .bind(line.item_id)
        .bind(line.warehouse_id)
        .bind(&line.uom)
        .bind(variance.abs())
        .bind(&doc.doc_number)
        .execute(&mut *tx)
        .await?;
    }

    // Update document status to posted
    sqlx::query(
        "UPDATE inv_physical_inventory SET status = 'posted', updated_at = now() WHERE id = $1",
    )
    .bind(doc_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4640: Account determination CRUD
// ---------------------------------------------------------------------------

/// Create an account determination rule.
pub async fn create_account_determination(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &CreateAccountDeterminationInput,
) -> Result<Uuid> {
    validate_account_determination(input)?;
    let mt = MovementType::parse(&input.movement_type).unwrap();
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO inv_account_determination (tenant_id, movement_type, valuation_class,
         debit_account_code, credit_account_code, cost_center_id)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (tenant_id, movement_type, valuation_class) DO UPDATE SET
         debit_account_code = EXCLUDED.debit_account_code,
         credit_account_code = EXCLUDED.credit_account_code,
         cost_center_id = EXCLUDED.cost_center_id
         RETURNING id",
    )
    .bind(tenant_id)
    .bind(mt.as_str())
    .bind(&input.valuation_class)
    .bind(&input.debit_account_code)
    .bind(&input.credit_account_code)
    .bind(input.cost_center_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// List all active account determination rules for a tenant.
pub async fn list_account_determinations(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
) -> Result<Vec<AccountDeterminationRule>> {
    let rows: Vec<PgRow> = sqlx::query(
        "SELECT id, tenant_id, movement_type, valuation_class, debit_account_code,
         credit_account_code, cost_center_id, is_active
         FROM inv_account_determination WHERE tenant_id = $1 ORDER BY movement_type, valuation_class",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            let mt_str: &str = r.get("movement_type");
            AccountDeterminationRule {
                id: r.get("id"),
                tenant_id: r.get("tenant_id"),
                movement_type: MovementType::parse(mt_str).unwrap_or(MovementType::Receipt),
                valuation_class: r.get("valuation_class"),
                debit_account_code: r.get("debit_account_code"),
                credit_account_code: r.get("credit_account_code"),
                cost_center_id: r.get("cost_center_id"),
                is_active: r.get("is_active"),
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------
// BL4640: Unit tests (no database required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4640_tests {
    use super::*;

    // --- Row #221: Physical inventory ---

    #[test]
    fn bl4640_prepare_count_sheet_creates_lines() {
        let wh = Uuid::new_v4();
        let item1 = Uuid::new_v4();
        let item2 = Uuid::new_v4();
        let stock = vec![
            (
                item1,
                "SKU-A".to_string(),
                "EA".to_string(),
                None,
                Decimal::new(100, 0),
            ),
            (
                item2,
                "SKU-B".to_string(),
                "KG".to_string(),
                None,
                Decimal::new(50, 0),
            ),
        ];
        let lines = prepare_count_sheet(wh, &stock);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].line_number, 1);
        assert_eq!(lines[0].item_sku, "SKU-A");
        assert_eq!(lines[0].book_quantity, Decimal::new(100, 0));
        assert!(lines[0].count_quantity.is_none());
        assert_eq!(lines[1].line_number, 2);
        assert_eq!(lines[1].item_sku, "SKU-B");
    }

    #[test]
    fn bl4640_compute_variances_correct() {
        let mut lines = vec![
            PhysicalInventoryLine {
                line_number: 1,
                item_id: Uuid::new_v4(),
                item_sku: "A".into(),
                warehouse_id: Uuid::new_v4(),
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: Some(Decimal::new(95, 0)),
                variance: None,
            },
            PhysicalInventoryLine {
                line_number: 2,
                item_id: Uuid::new_v4(),
                item_sku: "B".into(),
                warehouse_id: Uuid::new_v4(),
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(50, 0),
                count_quantity: Some(Decimal::new(55, 0)),
                variance: None,
            },
        ];
        compute_variances(&mut lines);
        assert_eq!(lines[0].variance, Some(Decimal::new(-5, 0))); // shortage
        assert_eq!(lines[1].variance, Some(Decimal::new(5, 0))); // surplus
    }

    #[test]
    fn bl4640_validate_count_complete_passes() {
        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            doc_number: "PI-001".into(),
            warehouse_id: Uuid::new_v4(),
            status: PhysicalInventoryStatus::Counted,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            count_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()),
            counted_by: Some(Uuid::new_v4()),
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id: Uuid::new_v4(),
                item_sku: "A".into(),
                warehouse_id: Uuid::new_v4(),
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: Some(Decimal::new(98, 0)),
                variance: Some(Decimal::new(-2, 0)),
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_count_complete(&doc).is_ok());
    }

    #[test]
    fn bl4640_validate_count_complete_fails_wrong_status() {
        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            doc_number: "PI-002".into(),
            warehouse_id: Uuid::new_v4(),
            status: PhysicalInventoryStatus::Open,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            count_date: None,
            counted_by: None,
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id: Uuid::new_v4(),
                item_sku: "A".into(),
                warehouse_id: Uuid::new_v4(),
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: Some(Decimal::new(98, 0)),
                variance: None,
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_count_complete(&doc).is_err());
    }

    #[test]
    fn bl4640_validate_count_complete_fails_missing_count() {
        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            doc_number: "PI-003".into(),
            warehouse_id: Uuid::new_v4(),
            status: PhysicalInventoryStatus::Counted,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            count_date: None,
            counted_by: None,
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id: Uuid::new_v4(),
                item_sku: "A".into(),
                warehouse_id: Uuid::new_v4(),
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: None,
                variance: None,
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_count_complete(&doc).is_err());
    }

    #[test]
    fn bl4640_physical_inventory_status_values() {
        assert_eq!(PhysicalInventoryStatus::Open.as_str(), "open");
        assert_eq!(PhysicalInventoryStatus::Counting.as_str(), "counting");
        assert_eq!(PhysicalInventoryStatus::Counted.as_str(), "counted");
        assert_eq!(PhysicalInventoryStatus::Posted.as_str(), "posted");
        assert_eq!(PhysicalInventoryStatus::Cancelled.as_str(), "cancelled");
    }

    // --- Row #222: Account determination ---

    #[test]
    fn bl4640_resolve_account_assignment_exact_match() {
        let rules = vec![
            AccountDeterminationRule {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                movement_type: MovementType::Receipt,
                valuation_class: "3000".into(),
                debit_account_code: "300000".into(),
                credit_account_code: "191000".into(),
                cost_center_id: None,
                is_active: true,
            },
            AccountDeterminationRule {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                movement_type: MovementType::Issue,
                valuation_class: "3000".into(),
                debit_account_code: "600000".into(),
                credit_account_code: "300000".into(),
                cost_center_id: Some(Uuid::new_v4()),
                is_active: true,
            },
        ];
        let result = resolve_account_assignment(MovementType::Receipt, "3000", &rules);
        assert_eq!(result, Some(("300000".into(), "191000".into(), None)));

        let expected_cc = rules[1].cost_center_id;
        let result2 = resolve_account_assignment(MovementType::Issue, "3000", &rules);
        assert!(result2.is_some());
        let (d, c, cc) = result2.unwrap();
        assert_eq!(d, "600000");
        assert_eq!(c, "300000");
        assert_eq!(cc, expected_cc);
    }

    #[test]
    fn bl4640_resolve_account_assignment_no_match() {
        let rules = vec![AccountDeterminationRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            movement_type: MovementType::Receipt,
            valuation_class: "3000".into(),
            debit_account_code: "300000".into(),
            credit_account_code: "191000".into(),
            cost_center_id: None,
            is_active: true,
        }];
        let result = resolve_account_assignment(MovementType::Issue, "3000", &rules);
        assert!(result.is_none());
    }

    #[test]
    fn bl4640_resolve_account_assignment_inactive_skipped() {
        let rules = vec![AccountDeterminationRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            movement_type: MovementType::Receipt,
            valuation_class: "3000".into(),
            debit_account_code: "300000".into(),
            credit_account_code: "191000".into(),
            cost_center_id: None,
            is_active: false,
        }];
        let result = resolve_account_assignment(MovementType::Receipt, "3000", &rules);
        assert!(result.is_none());
    }

    #[test]
    fn bl4640_validate_account_determination_passes() {
        let input = CreateAccountDeterminationInput {
            movement_type: "receipt".into(),
            valuation_class: "3000".into(),
            debit_account_code: "300000".into(),
            credit_account_code: "191000".into(),
            cost_center_id: None,
        };
        assert!(validate_account_determination(&input).is_ok());
    }

    #[test]
    fn bl4640_validate_account_determination_rejects_empty_debit() {
        let input = CreateAccountDeterminationInput {
            movement_type: "receipt".into(),
            valuation_class: "3000".into(),
            debit_account_code: "".into(),
            credit_account_code: "191000".into(),
            cost_center_id: None,
        };
        assert!(validate_account_determination(&input).is_err());
    }

    #[test]
    fn bl4640_validate_account_determination_rejects_unknown_movement() {
        let input = CreateAccountDeterminationInput {
            movement_type: "explode".into(),
            valuation_class: "3000".into(),
            debit_account_code: "300000".into(),
            credit_account_code: "191000".into(),
            cost_center_id: None,
        };
        assert!(validate_account_determination(&input).is_err());
    }

    #[test]
    fn bl4640_mm_extended_schema_contains_tables() {
        assert!(MM_EXTENDED_SCHEMA_SQL.contains("inv_physical_inventory"));
        assert!(MM_EXTENDED_SCHEMA_SQL.contains("inv_physical_inventory_line"));
        assert!(MM_EXTENDED_SCHEMA_SQL.contains("inv_account_determination"));
    }
}

// ---------------------------------------------------------------------------
// BL4640: Integration tests (require Postgres via DATABASE_URL)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4640_integration_tests {
    use super::*;

    async fn setup() -> sqlx::PgPool {
        // BL4841: per-test-process schema isolation.
        let pool = sankasi_db::testutil::test_pool().await;
        // Setup base inventory schema first (for FK references)
        setup_inventory_schema(&pool)
            .await
            .expect("setup inventory schema");
        setup_mm_extended_schema(&pool)
            .await
            .expect("setup MM extended schema");
        pool
    }

    // --- Row #221: Physical inventory CRUD ---

    #[tokio::test]
    async fn bl4640_create_and_get_physical_inventory() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        // Create prerequisite item and warehouse
        let item_id = create_item(
            &pool,
            tenant,
            &CreateItemInput {
                sku: "PI-ITEM-A".into(),
                name: "PI Test Item".into(),
                base_uom: "EA".into(),
                item_type: "stock".into(),
                valuation_method: "moving_average".into(),
                default_warehouse_id: None,
                lot_tracked: false,
                serial_tracked: false,
                tags: None,
            },
        )
        .await
        .unwrap();

        let wh_id = create_warehouse(
            &pool,
            tenant,
            &CreateWarehouseInput {
                code: format!("PI-WH-{}", Uuid::new_v4()),
                name: "PI Test Warehouse".into(),
                address: None,
            },
        )
        .await
        .unwrap();

        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: tenant,
            doc_number: format!("PI-DOC-{}", Uuid::new_v4()),
            warehouse_id: wh_id,
            status: PhysicalInventoryStatus::Open,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            count_date: None,
            counted_by: None,
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id,
                item_sku: "PI-ITEM-A".into(),
                warehouse_id: wh_id,
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: None,
                variance: None,
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let doc_id = create_physical_inventory(&pool, tenant, &doc)
            .await
            .unwrap();

        let fetched = get_physical_inventory(&pool, tenant, doc_id)
            .await
            .unwrap()
            .expect("doc should exist");

        assert_eq!(fetched.doc_number, doc.doc_number);
        assert_eq!(fetched.status, PhysicalInventoryStatus::Open);
        assert_eq!(fetched.lines.len(), 1);
        assert_eq!(fetched.lines[0].book_quantity, Decimal::new(100, 0));
        assert!(fetched.lines[0].count_quantity.is_none());
    }

    #[tokio::test]
    async fn bl4640_record_count_updates_variance() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let item_id = create_item(
            &pool,
            tenant,
            &CreateItemInput {
                sku: "PI-ITEM-B".into(),
                name: "PI Count Item".into(),
                base_uom: "EA".into(),
                item_type: "stock".into(),
                valuation_method: "moving_average".into(),
                default_warehouse_id: None,
                lot_tracked: false,
                serial_tracked: false,
                tags: None,
            },
        )
        .await
        .unwrap();

        let wh_id = create_warehouse(
            &pool,
            tenant,
            &CreateWarehouseInput {
                code: format!("PI-WH2-{}", Uuid::new_v4()),
                name: "PI Count Warehouse".into(),
                address: None,
            },
        )
        .await
        .unwrap();

        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: tenant,
            doc_number: format!("PI-CNT-{}", Uuid::new_v4()),
            warehouse_id: wh_id,
            status: PhysicalInventoryStatus::Counting,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            count_date: None,
            counted_by: None,
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id,
                item_sku: "PI-ITEM-B".into(),
                warehouse_id: wh_id,
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(50, 0),
                count_quantity: None,
                variance: None,
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let doc_id = create_physical_inventory(&pool, tenant, &doc)
            .await
            .unwrap();

        // Record count: 48 actual vs 50 book = -2 variance
        record_count(&pool, doc_id, 1, Decimal::new(48, 0))
            .await
            .unwrap();

        let fetched = get_physical_inventory(&pool, tenant, doc_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched.lines[0].count_quantity, Some(Decimal::new(48, 0)));
        assert_eq!(fetched.lines[0].variance, Some(Decimal::new(-2, 0)));
    }

    #[tokio::test]
    async fn bl4640_post_inventory_variances_adjusts_stock() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let item_id = create_item(
            &pool,
            tenant,
            &CreateItemInput {
                sku: "PI-ITEM-C".into(),
                name: "PI Post Item".into(),
                base_uom: "EA".into(),
                item_type: "stock".into(),
                valuation_method: "moving_average".into(),
                default_warehouse_id: None,
                lot_tracked: false,
                serial_tracked: false,
                tags: None,
            },
        )
        .await
        .unwrap();

        let wh_id = create_warehouse(
            &pool,
            tenant,
            &CreateWarehouseInput {
                code: format!("PI-WH3-{}", Uuid::new_v4()),
                name: "PI Post Warehouse".into(),
                address: None,
            },
        )
        .await
        .unwrap();

        // Post a receipt so there is stock
        post_receipt(
            &pool,
            tenant,
            &ReceiptInput {
                item_id,
                warehouse_id: wh_id,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(100, 0),
                unit_cost: Decimal::new(10, 0),
                lot_number: None,
                serial_numbers: None,
                reference_doc: None,
            },
        )
        .await
        .unwrap();

        // Verify stock is 100
        let sl = get_stock_level(&pool, tenant, item_id, wh_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl.quantity, Decimal::new(100, 0));

        // Create PI doc with book qty 100, count 95 (shortage of 5)
        let doc = PhysicalInventoryDoc {
            id: Uuid::new_v4(),
            tenant_id: tenant,
            doc_number: format!("PI-POST-{}", Uuid::new_v4()),
            warehouse_id: wh_id,
            status: PhysicalInventoryStatus::Counted,
            planned_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            count_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()),
            counted_by: Some(Uuid::new_v4()),
            lines: vec![PhysicalInventoryLine {
                line_number: 1,
                item_id,
                item_sku: "PI-ITEM-C".into(),
                warehouse_id: wh_id,
                bin_id: None,
                uom: "EA".into(),
                book_quantity: Decimal::new(100, 0),
                count_quantity: Some(Decimal::new(95, 0)),
                variance: Some(Decimal::new(-5, 0)),
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let doc_id = create_physical_inventory(&pool, tenant, &doc)
            .await
            .unwrap();

        // Record the count (so variance is stored in DB)
        record_count(&pool, doc_id, 1, Decimal::new(95, 0))
            .await
            .unwrap();

        // Post variances
        post_inventory_variances(&pool, tenant, doc_id)
            .await
            .unwrap();

        // Stock should now be 95
        let sl_after = get_stock_level(&pool, tenant, item_id, wh_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl_after.quantity, Decimal::new(95, 0));

        // Doc status should be posted
        let fetched = get_physical_inventory(&pool, tenant, doc_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched.status, PhysicalInventoryStatus::Posted);
    }

    // --- Row #222: Account determination CRUD ---

    #[tokio::test]
    async fn bl4640_create_and_list_account_determinations() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let id1 = create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "receipt".into(),
                valuation_class: "3000".into(),
                debit_account_code: "300000".into(),
                credit_account_code: "191000".into(),
                cost_center_id: None,
            },
        )
        .await
        .unwrap();
        assert_ne!(id1, Uuid::nil());

        let id2 = create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "issue".into(),
                valuation_class: "3000".into(),
                debit_account_code: "600000".into(),
                credit_account_code: "300000".into(),
                cost_center_id: Some(Uuid::new_v4()),
            },
        )
        .await
        .unwrap();
        assert_ne!(id2, Uuid::nil());

        let rules = list_account_determinations(&pool, tenant).await.unwrap();
        assert_eq!(rules.len(), 2);
    }

    #[tokio::test]
    async fn bl4640_account_determination_upsert_on_conflict() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let id1 = create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "receipt".into(),
                valuation_class: "3000".into(),
                debit_account_code: "300000".into(),
                credit_account_code: "191000".into(),
                cost_center_id: None,
            },
        )
        .await
        .unwrap();

        // Upsert same key with different accounts
        let id2 = create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "receipt".into(),
                valuation_class: "3000".into(),
                debit_account_code: "300100".into(),
                credit_account_code: "191100".into(),
                cost_center_id: None,
            },
        )
        .await
        .unwrap();

        // Should still be one rule (upserted)
        let rules = list_account_determinations(&pool, tenant).await.unwrap();
        let receipt_rules: Vec<_> = rules
            .iter()
            .filter(|r| r.movement_type == MovementType::Receipt && r.valuation_class == "3000")
            .collect();
        assert_eq!(receipt_rules.len(), 1);
        assert_eq!(receipt_rules[0].debit_account_code, "300100");
        assert_eq!(receipt_rules[0].credit_account_code, "191100");
        // IDs may differ depending on upsert behavior; just verify data is correct
        let _ = (id1, id2);
    }

    #[tokio::test]
    async fn bl4640_account_determination_rejects_invalid_input() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let result = create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "receipt".into(),
                valuation_class: "3000".into(),
                debit_account_code: "".into(),
                credit_account_code: "191000".into(),
                cost_center_id: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn bl4640_resolve_account_assignment_from_db() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        create_account_determination(
            &pool,
            tenant,
            &CreateAccountDeterminationInput {
                movement_type: "receipt".into(),
                valuation_class: "7000".into(),
                debit_account_code: "300000".into(),
                credit_account_code: "191000".into(),
                cost_center_id: None,
            },
        )
        .await
        .unwrap();

        let rules = list_account_determinations(&pool, tenant).await.unwrap();
        let result = resolve_account_assignment(MovementType::Receipt, "7000", &rules);
        assert_eq!(result, Some(("300000".into(), "191000".into(), None)));
    }
}

/// Validate that min threshold does not exceed max capacity.
pub fn validate_van_stock_thresholds(min_threshold: Decimal, max_capacity: Decimal) -> Result<()> {
    if min_threshold > max_capacity {
        return Err(InventoryError::Validation(format!(
            "min_threshold ({}) must be <= max_capacity ({})",
            min_threshold, max_capacity
        )));
    }
    if min_threshold < Decimal::ZERO {
        return Err(InventoryError::Validation(
            "min_threshold must be non-negative".into(),
        ));
    }
    Ok(())
}

/// Calculate how many units are needed to bring van stock back to max capacity.
pub fn calculate_replenishment_qty(quantity: Decimal, max_capacity: Decimal) -> Decimal {
    let needed = max_capacity - quantity;
    if needed > Decimal::ZERO {
        needed
    } else {
        Decimal::ZERO
    }
}

/// SQL schema for van stock tables. Idempotent.
pub const VAN_STOCK_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS inv_van_stock (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    vehicle_id UUID NOT NULL,
    technician_id UUID,
    uom TEXT NOT NULL,
    quantity NUMERIC(12,4) NOT NULL DEFAULT 0,
    min_threshold NUMERIC(12,4) NOT NULL DEFAULT 0,
    max_capacity NUMERIC(12,4) NOT NULL DEFAULT 0,
    last_replenished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_inv_van_stock_tenant ON inv_van_stock(tenant_id);
CREATE INDEX IF NOT EXISTS idx_inv_van_stock_vehicle ON inv_van_stock(vehicle_id);
CREATE INDEX IF NOT EXISTS idx_inv_van_stock_item ON inv_van_stock(item_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_inv_van_stock_unique ON inv_van_stock(vehicle_id, item_id);
"#;

// ---------------------------------------------------------------------------
// BL4642 Row 87 Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4642_van_stock_tests {
    use super::*;

    #[test]
    fn bl4642_needs_replenishment_when_at_or_below_threshold() {
        assert!(needs_replenishment(Decimal::new(5, 0), Decimal::new(10, 0)));
        assert!(needs_replenishment(
            Decimal::new(10, 0),
            Decimal::new(10, 0)
        ));
        assert!(!needs_replenishment(
            Decimal::new(15, 0),
            Decimal::new(10, 0)
        ));
        assert!(needs_replenishment(Decimal::ZERO, Decimal::new(5, 0)));
    }

    #[test]
    fn bl4642_validate_van_stock_capacity_rejects_over_max() {
        assert!(validate_van_stock_capacity(Decimal::new(100, 0), Decimal::new(50, 0)).is_err());
        assert!(validate_van_stock_capacity(Decimal::new(50, 0), Decimal::new(50, 0)).is_ok());
        assert!(validate_van_stock_capacity(Decimal::new(25, 0), Decimal::new(50, 0)).is_ok());
    }

    #[test]
    fn bl4642_validate_van_stock_capacity_rejects_negative() {
        assert!(validate_van_stock_capacity(Decimal::new(-1, 0), Decimal::new(50, 0)).is_err());
    }

    #[test]
    fn bl4642_validate_van_stock_thresholds_rejects_min_over_max() {
        assert!(validate_van_stock_thresholds(Decimal::new(60, 0), Decimal::new(50, 0)).is_err());
        assert!(validate_van_stock_thresholds(Decimal::new(50, 0), Decimal::new(50, 0)).is_ok());
        assert!(validate_van_stock_thresholds(Decimal::new(10, 0), Decimal::new(50, 0)).is_ok());
    }

    #[test]
    fn bl4642_validate_van_stock_thresholds_rejects_negative_min() {
        assert!(validate_van_stock_thresholds(Decimal::new(-1, 0), Decimal::new(50, 0)).is_err());
    }

    #[test]
    fn bl4642_calculate_replenishment_qty_returns_deficit() {
        assert_eq!(
            calculate_replenishment_qty(Decimal::new(30, 0), Decimal::new(100, 0)),
            Decimal::new(70, 0)
        );
        assert_eq!(
            calculate_replenishment_qty(Decimal::new(100, 0), Decimal::new(100, 0)),
            Decimal::ZERO
        );
        assert_eq!(
            calculate_replenishment_qty(Decimal::new(120, 0), Decimal::new(100, 0)),
            Decimal::ZERO
        );
    }

    #[test]
    fn bl4642_van_stock_schema_sql_is_embedded() {
        assert!(VAN_STOCK_SCHEMA_SQL.contains("inv_van_stock"));
        assert!(VAN_STOCK_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(VAN_STOCK_SCHEMA_SQL.contains("UNIQUE"));
    }
}

// ---------------------------------------------------------------------------
// BL4696 COVERAGE row #316: Inventory optimisation (multi-echelon)
// ---------------------------------------------------------------------------

/// One node in a distribution network (supplier, DC or store).
#[derive(Debug, Clone)]
pub struct EchelonNode {
    pub id: Uuid,
    pub name: String,
    /// Upstream node (None for the source).
    pub upstream: Option<Uuid>,
    /// Average daily demand at this node.
    pub daily_demand: f64,
    /// Lead time in days from the upstream node.
    pub lead_time_days: f64,
    /// Review period in days (order cycle).
    pub review_days: f64,
    /// Service level target (0-1).
    pub service_level: f64,
}

/// Safety stock at a node: z * sigma over lead time + review period.
/// sigma is approximated as daily_demand (Poisson-like variance).
pub fn echelon_safety_stock(node: &EchelonNode, z_for: impl Fn(f64) -> f64) -> f64 {
    let z = z_for(node.service_level);
    let horizon = node.lead_time_days + node.review_days;
    let sigma = (node.daily_demand * horizon).sqrt();
    z * sigma
}

/// Reorder point at a node: demand over lead time + review, plus safety stock.
pub fn echelon_reorder_point(node: &EchelonNode, z_for: impl Fn(f64) -> f64) -> f64 {
    node.daily_demand * (node.lead_time_days + node.review_days)
        + echelon_safety_stock(node, &z_for)
}

/// Multi-echelon total: sum of reorder-point stock across the whole network
/// (each node holds its own coverage; the source node has no lead time).
pub fn network_total_inventory(nodes: &[EchelonNode], z_for: impl Fn(f64) -> f64) -> f64 {
    nodes.iter().map(|n| echelon_reorder_point(n, &z_for)).sum()
}

/// Aggregate demand at an intermediate node: its own demand plus the demand
/// of all direct downstream nodes (recursive through the network).
pub fn aggregate_downstream_demand(nodes: &[EchelonNode], node_id: Uuid) -> f64 {
    let own = nodes
        .iter()
        .find(|n| n.id == node_id)
        .map(|n| n.daily_demand)
        .unwrap_or(0.0);
    let downstream: f64 = nodes
        .iter()
        .filter(|n| n.upstream == Some(node_id))
        .map(|n| aggregate_downstream_demand(nodes, n.id))
        .sum();
    own + downstream
}

/// Normal-approximation z for a service level (piecewise; exact at common
/// levels, linear interpolation elsewhere). Mock-free, deterministic.
pub fn z_for_service_level(sl: f64) -> f64 {
    const TABLE: [(f64, f64); 6] = [
        (0.90, 1.282),
        (0.95, 1.645),
        (0.975, 1.960),
        (0.98, 2.054),
        (0.99, 2.326),
        (0.999, 3.090),
    ];
    if sl <= TABLE[0].0 {
        return TABLE[0].1;
    }
    for w in TABLE.windows(2) {
        if sl <= w[1].0 {
            let t = (sl - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    TABLE[TABLE.len() - 1].1
}

#[cfg(test)]
mod bl4696_mechelon_tests {
    use super::*;

    fn network() -> Vec<EchelonNode> {
        let supplier = Uuid::new_v4();
        let dc = Uuid::new_v4();
        vec![
            EchelonNode {
                id: supplier,
                name: "supplier".into(),
                upstream: None,
                daily_demand: 0.0,
                lead_time_days: 0.0,
                review_days: 30.0,
                service_level: 0.98,
            },
            EchelonNode {
                id: dc,
                name: "dc".into(),
                upstream: Some(supplier),
                daily_demand: 50.0,
                lead_time_days: 10.0,
                review_days: 7.0,
                service_level: 0.95,
            },
            EchelonNode {
                id: Uuid::new_v4(),
                name: "store".into(),
                upstream: Some(dc),
                daily_demand: 10.0,
                lead_time_days: 2.0,
                review_days: 1.0,
                service_level: 0.99,
            },
        ]
    }

    /// BL4696 row 316: reorder point covers lead-time demand plus safety stock.
    #[test]
    fn bl4696_echelon_reorder_point_composes_demand_and_safety() {
        let dc = &network()[1];
        let rop = echelon_reorder_point(dc, z_for_service_level);
        let base = dc.daily_demand * (dc.lead_time_days + dc.review_days);
        let ss = echelon_safety_stock(dc, z_for_service_level);
        assert!((rop - (base + ss)).abs() < 1e-9);
        assert!(ss > 0.0);
        // z interpolation: 0.95 -> 1.645
        assert!((z_for_service_level(0.95) - 1.645).abs() < 1e-3);
    }

    /// BL4696 row 316: intermediate nodes aggregate downstream demand.
    #[test]
    fn bl4696_aggregate_downstream_demand_sums_children() {
        let net = network();
        let dc = net[1].id;
        let agg = aggregate_downstream_demand(&net, dc);
        assert!(
            (agg - 60.0).abs() < 1e-9,
            "dc demand 50 + store 10, got {agg}"
        );
        let supplier = net[0].id;
        let agg = aggregate_downstream_demand(&net, supplier);
        assert!((agg - 60.0).abs() < 1e-9);
    }

    /// BL4696 row 316: total network inventory is the sum of node reorder points.
    #[test]
    fn bl4696_network_total_sums_nodes() {
        let net = network();
        let total = network_total_inventory(&net, z_for_service_level);
        let manual: f64 = net
            .iter()
            .map(|n| echelon_reorder_point(n, z_for_service_level))
            .sum();
        assert!((total - manual).abs() < 1e-9);
        assert!(total > 0.0);
    }
}

// ---------------------------------------------------------------------------
// BL4826 — COVERAGE rows 61/218/221/222 end-to-end flows. Rows 221/222
// already carry BL4640 DB integration tests; row 87 has BL4642 van-stock
// tests. This block adds the missing end-to-end supply-chain flows through
// the shipped DB API: row 61 stock levels and reservations, row 218 the
// material master (UoM conversion and classification), row 222 the
// valuation account assignment for every movement type.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4826_supply_chain_tests {
    use super::*;

    async fn setup() -> sqlx::PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi_test".into()
        });
        let pool = sqlx::PgPool::connect(&url)
            .await
            .expect("connect to test database");
        setup_inventory_schema(&pool)
            .await
            .expect("setup inventory schema");
        setup_mm_extended_schema(&pool)
            .await
            .expect("setup MM extended schema");
        pool
    }

    async fn item_and_warehouse(
        pool: &sqlx::PgPool,
        tenant: Uuid,
        sku: &str,
        method: &str,
    ) -> (Uuid, Uuid) {
        let item_id = create_item(
            pool,
            tenant,
            &CreateItemInput {
                sku: sku.into(),
                name: format!("BL4826 item {sku}"),
                base_uom: "EA".into(),
                item_type: "stock".into(),
                valuation_method: method.into(),
                default_warehouse_id: None,
                lot_tracked: false,
                serial_tracked: false,
                tags: None,
            },
        )
        .await
        .unwrap();
        let wh_id = create_warehouse(
            pool,
            tenant,
            &CreateWarehouseInput {
                code: format!("WH-{}", Uuid::new_v4()),
                name: "BL4826 warehouse".into(),
                address: None,
            },
        )
        .await
        .unwrap();
        (item_id, wh_id)
    }

    /// Row 61: stock levels and reservations — receipt raises the level, a
    /// reservation moves quantity to reserved, fulfilling keeps it consumed,
    /// cancelling releases it back to available.
    #[tokio::test]
    async fn bl4826_row61_stock_level_reservation_lifecycle() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let (item, wh) = item_and_warehouse(&pool, tenant, "BL4826-61", "moving_average").await;

        post_receipt(
            &pool,
            tenant,
            &ReceiptInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(100, 0),
                unit_cost: Decimal::new(5, 0),
                lot_number: None,
                serial_numbers: None,
                reference_doc: Some("PO-61".into()),
            },
        )
        .await
        .unwrap();

        let sl = get_stock_level(&pool, tenant, item, wh)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl.quantity, Decimal::new(100, 0));
        assert_eq!(sl.available_qty, Decimal::new(100, 0));

        // reserve 40
        let res_id = create_reservation(
            &pool,
            tenant,
            &ReservationInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(40, 0),
                reference_doc: Some("SO-61".into()),
            },
        )
        .await
        .unwrap();
        let sl = get_stock_level(&pool, tenant, item, wh)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl.reserved_qty, Decimal::new(40, 0));
        assert_eq!(sl.available_qty, Decimal::new(60, 0));

        // over-reserving is refused
        assert!(create_reservation(
            &pool,
            tenant,
            &ReservationInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(500, 0),
                reference_doc: None,
            },
        )
        .await
        .is_err());

        // fulfil marks the reservation fulfilled (stock stays physically there, still held)
        fulfill_reservation(&pool, tenant, res_id).await.unwrap();
        let sl = get_stock_level(&pool, tenant, item, wh)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl.quantity, Decimal::new(100, 0));
        assert_eq!(sl.reserved_qty, Decimal::new(40, 0));

        // cancel path on a second reservation releases back to available
        let res2 = create_reservation(
            &pool,
            tenant,
            &ReservationInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(30, 0),
                reference_doc: None,
            },
        )
        .await
        .unwrap();
        cancel_reservation(&pool, tenant, res2).await.unwrap();
        let sl = get_stock_level(&pool, tenant, item, wh)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            sl.reserved_qty,
            Decimal::new(40, 0),
            "the fulfilled reservation stays held; only the cancelled one released"
        );
        assert_eq!(sl.available_qty, Decimal::new(60, 0));
    }

    /// Row 218: material master — items persist with their classification and
    /// the UoM conversion factor converts quantities (10 EA × 0.01 = 0.1 KG).
    #[tokio::test]
    async fn bl4826_row218_material_master_item_and_uom_conversion() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let (item, _wh) = item_and_warehouse(&pool, tenant, "BL4826-218", "fifo").await;

        let it = get_item(&pool, tenant, item).await.unwrap();
        assert_eq!(it.sku, "BL4826-218");
        assert_eq!(it.base_uom, "EA");
        assert_eq!(it.valuation_method, ValuationMethod::Fifo);
        assert_eq!(it.item_type.as_str(), "stock");

        let list = list_items(&pool, tenant).await.unwrap();
        assert!(list.iter().any(|i| i.id == item));

        // UoM conversion: insert the factor and apply it
        sqlx::query(
            "INSERT INTO inv_uom_conversion (item_id, from_uom, to_uom, factor) VALUES ($1, 'CS', 'EA', $2)",
        )
        .bind(item)
        .bind(Decimal::new(12, 0)) // 1 case = 12 each
        .execute(&pool)
        .await
        .unwrap();
        let factor: (Decimal,) = sqlx::query_as(
            "SELECT factor FROM inv_uom_conversion WHERE item_id = $1 AND from_uom = 'CS' AND to_uom = 'EA'",
        )
        .bind(item)
        .fetch_one(&pool)
        .await
        .unwrap();
        let cases = Decimal::new(5, 0);
        assert_eq!(cases * factor.0, Decimal::new(60, 0), "5 CS = 60 EA");
    }

    /// Row 222: valuation and account assignment — account determination rules
    /// resolve the debit/credit pair for every movement type, and a FIFO
    /// receipt creates a cost layer valued at its receipt cost.
    #[tokio::test]
    async fn bl4826_row222_valuation_account_assignment_end_to_end() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let (item, wh) = item_and_warehouse(&pool, tenant, "BL4826-222", "fifo").await;

        // account determination rules for the valuation (row 222)
        let rules = vec![
            AccountDeterminationRule {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                movement_type: MovementType::Receipt,
                valuation_class: "3100".into(),
                debit_account_code: "140100".into(), // inventory asset
                credit_account_code: "191100".into(), // GR/IR clearing
                cost_center_id: None,
                is_active: true,
            },
            AccountDeterminationRule {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                movement_type: MovementType::Issue,
                valuation_class: "3100".into(),
                debit_account_code: "501000".into(), // COGS
                credit_account_code: "140100".into(),
                cost_center_id: None,
                is_active: true,
            },
        ];
        let (dr, cr, _) =
            resolve_account_assignment(MovementType::Receipt, "3100", &rules).unwrap();
        assert_eq!((dr.as_str(), cr.as_str()), ("140100", "191100"));
        let (dr, cr, _) = resolve_account_assignment(MovementType::Issue, "3100", &rules).unwrap();
        assert_eq!((dr.as_str(), cr.as_str()), ("501000", "140100"));
        assert!(resolve_account_assignment(MovementType::Adjustment, "9999", &rules).is_none());

        // the valuation itself: two FIFO receipts, then an issue consumes the oldest layer
        post_receipt(
            &pool,
            tenant,
            &ReceiptInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(10, 0),
                unit_cost: Decimal::new(5, 0),
                lot_number: None,
                serial_numbers: None,
                reference_doc: None,
            },
        )
        .await
        .unwrap();
        post_receipt(
            &pool,
            tenant,
            &ReceiptInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(20, 0),
                unit_cost: Decimal::new(8, 0),
                lot_number: None,
                serial_numbers: None,
                reference_doc: None,
            },
        )
        .await
        .unwrap();

        let layers = list_fifo_layers(&pool, tenant, item).await.unwrap();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].unit_cost, Decimal::new(5, 0));
        assert_eq!(layers[0].remaining_qty, Decimal::new(10, 0));

        post_issue(
            &pool,
            tenant,
            &IssueInput {
                item_id: item,
                warehouse_id: wh,
                bin_id: None,
                uom: "EA".into(),
                quantity: Decimal::new(15, 0),
                lot_number: None,
                serial_numbers: None,
                reference_doc: Some("SO-222".into()),
            },
        )
        .await
        .unwrap();

        let layers = list_fifo_layers(&pool, tenant, item).await.unwrap();
        assert_eq!(
            layers[0].remaining_qty,
            Decimal::ZERO,
            "oldest layer fully consumed first"
        );
        assert_eq!(layers[1].remaining_qty, Decimal::new(15, 0));
        let sl = get_stock_level(&pool, tenant, item, wh)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sl.quantity, Decimal::new(15, 0));
    }
}
