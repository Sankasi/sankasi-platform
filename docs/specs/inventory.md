# Inventory Spec (BL4576)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP  
**Covers:** SAP MM/IM equivalent — items and SKUs, units of measure, warehouses and bins, stock movements (receipt, issue, transfer, adjustment), valuation (FIFO, moving average) posting to the ledger, reservations and lot/serial tracking.

---

## 1. Scope and non-goals

This spec defines the **inventory management** subsystem that tracks physical goods across warehouses and bins, values stock using FIFO or moving-average cost, and posts valuation entries to the accounting ledger (`sankasi-ledger`). It integrates with purchasing (receipts), sales (issues), and manufacturing (transfers/consumption).

**In scope:** item master, SKUs, units of measure (UoM) conversion, warehouses, storage bins, stock levels, stock movements (receipt, issue, transfer, adjustment), valuation methods (FIFO, moving average), ledger integration, reservations, lot/batch tracking, serial number tracking.

**Out of scope:** warehouse task management (pick/pack/put-away optimisation), shipping/logistics, production planning (MRP), quality inspection, returns management, consignment stock. These reference inventory tables but have their own specs.

---

## 2. Data Model

### 2.1 Item Master

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `sku` | text | Unique within tenant; human-readable stock-keeping unit |
| `name` | text | Human-readable description |
| `base_uom` | text | Base unit of measure (e.g. `EA`, `KG`, `L`) |
| `item_type` | enum | `stock`, `service`, `consumable`; only `stock` items track quantities |
| `valuation_method` | enum | `fifo`, `moving_average`; determines cost flow assumption |
| `default_warehouse_id` | uuid? | FK → warehouse; default location for receipts |
| `lot_tracked` | bool | Whether lot/batch numbers are required |
| `serial_tracked` | bool | Whether individual serial numbers are required |
| `tags` | jsonb | Extensible metadata |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 Unit of Measure Conversion

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `item_id` | uuid | FK → item |
| `from_uom` | text | Source UoM |
| `to_uom` | text | Target UoM |
| `factor` | numeric(18,6) | Multiplication factor: `qty_to = qty_from × factor` |

### 2.3 Warehouse

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `code` | text | Unique within tenant |
| `name` | text | |
| `address` | jsonb? | Structured address |
| `is_active` | bool | Inactive warehouses reject movements |
| `created_at` | timestamptz | |

### 2.4 Storage Bin

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `warehouse_id` | uuid | FK → warehouse |
| `code` | text | Unique within warehouse |
| `bin_type` | enum | `shelf`, `floor`, `rack`, `cold`, `hazmat` |
| `capacity_qty` | numeric(18,6)? | Max quantity this bin can hold |
| `is_active` | bool | |

### 2.5 Stock Level

Current on-hand quantity per item/warehouse/bin/UoM. Updated atomically by movements.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → item |
| `warehouse_id` | uuid | FK → warehouse |
| `bin_id` | uuid? | FK → bin; null = unassigned |
| `uom` | text | Unit of measure |
| `quantity` | numeric(18,6) | Current on-hand quantity ≥ 0 |
| `reserved_qty` | numeric(18,6) | Quantity reserved by open reservations ≥ 0 |
| `available_qty` | numeric(18,6) | Computed: `quantity - reserved_qty` |
| `updated_at` | timestamptz | |

**Constraint:** `quantity >= 0`, `reserved_qty >= 0`, `reserved_qty <= quantity`.

### 2.6 Stock Movement

Immutable record of every stock change. Each movement updates `stock_level` and optionally posts to the ledger.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `movement_type` | enum | `receipt`, `issue`, `transfer`, `adjustment` |
| `item_id` | uuid | FK → item |
| `from_warehouse_id` | uuid? | FK → warehouse; null for receipts |
| `from_bin_id` | uuid? | FK → bin |
| `to_warehouse_id` | uuid? | FK → warehouse; null for issues |
| `to_bin_id` | uuid? | FK → bin |
| `uom` | text | |
| `quantity` | numeric(18,6) | Always positive; direction determined by movement_type + from/to |
| `unit_cost` | numeric(18,6) | Cost per unit at time of movement |
| `total_cost` | numeric(18,6) | `quantity × unit_cost` |
| `lot_number` | text? | Batch/lot identifier |
| `serial_numbers` | text[]? | Individual serial numbers |
| `reference_doc` | text? | Source document (PO number, SO number, etc.) |
| `ledger_doc_id` | uuid? | FK → journal_document; null if no financial posting |
| `created_by` | uuid? | FK → user |
| `created_at` | timestamptz | Immutable |

### 2.7 FIFO Layer

For FIFO-valued items, tracks cost layers consumed in order.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → item |
| `warehouse_id` | uuid | FK → warehouse |
| `receipt_movement_id` | uuid | FK → stock_movement (the receipt that created this layer) |
| `original_qty` | numeric(18,6) | Original received quantity |
| `remaining_qty` | numeric(18,6) | Unconsumed quantity ≥ 0 |
| `unit_cost` | numeric(18,6) | Cost per unit at receipt time |
| `received_at` | timestamptz | For FIFO ordering |

### 2.8 Reservation

Holds stock for a future issue (sales order, production order).

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → item |
| `warehouse_id` | uuid | FK → warehouse |
| `bin_id` | uuid? | FK → bin |
| `uom` | text | |
| `quantity` | numeric(18,6) | Reserved quantity > 0 |
| `reference_doc` | text? | SO number, production order, etc. |
| `status` | enum | `open`, `fulfilled`, `cancelled` |
| `created_at` | timestamptz | |
| `fulfilled_at` | timestamptz? | |

---

## 3. Valuation Methods

### 3.1 Moving Average Cost (MAC)

On each receipt: `new_avg = (existing_qty × existing_avg + receipt_qty × receipt_cost) / (existing_qty + receipt_qty)`.  
On each issue: cost of goods issued = `issue_qty × current_avg`.  
Stock level carries the current average cost.

### 3.2 FIFO

On each receipt: create a new FIFO layer with the receipt cost.  
On each issue: consume layers oldest-first. Cost of goods issued = sum of consumed layer costs.  
Layers with `remaining_qty = 0` are fully consumed but retained for audit.

### 3.3 Ledger Posting

Every stock movement that changes valuation posts to the ledger via `sankasi-ledger::post_document`:
- **Receipt:** Dr Inventory Asset, Cr GR/IR Clearing (or AP)
- **Issue:** Dr COGS, Cr Inventory Asset
- **Adjustment:** Dr/Cr Inventory Asset, Cr/Dr Adjustment account
- **Transfer:** No financial posting (same asset account, different sub-location)

The posting uses the tenant's chart of accounts. Account codes for inventory, COGS, GR/IR, and adjustments are configured per tenant (defaults seeded by country packs).

---

## API Surface

All functions take `&mut sqlx::Transaction<'_, Postgres>` and enforce tenant isolation via RLS.

### 4.1 Item CRUD

```rust
pub async fn create_item(tx: &mut Tx, tenant_id: Uuid, input: &CreateItemInput) -> Result<Uuid>;
pub async fn get_item(tx: &mut Tx, tenant_id: Uuid, item_id: Uuid) -> Result<Item>;
pub async fn list_items(tx: &mut Tx, tenant_id: Uuid) -> Result<Vec<Item>>;
```

### 4.2 Warehouse/Bin CRUD

```rust
pub async fn create_warehouse(tx: &mut Tx, tenant_id: Uuid, input: &CreateWarehouseInput) -> Result<Uuid>;
pub async fn create_bin(tx: &mut Tx, warehouse_id: Uuid, input: &CreateBinInput) -> Result<Uuid>;
```

### 4.3 Stock Movements

```rust
pub async fn post_receipt(tx: &mut Tx, tenant_id: Uuid, input: &ReceiptInput) -> Result<Uuid>;
pub async fn post_issue(tx: &mut Tx, tenant_id: Uuid, input: &IssueInput) -> Result<Uuid>;
pub async fn post_transfer(tx: &mut Tx, tenant_id: Uuid, input: &TransferInput) -> Result<Uuid>;
pub async fn post_adjustment(tx: &mut Tx, tenant_id: Uuid, input: &AdjustmentInput) -> Result<Uuid>;
```

Each movement function:
1. Validates sufficient stock (for issues/transfers)
2. Updates `stock_level` atomically
3. Creates `stock_movement` record
4. For FIFO items: creates/consumes FIFO layers
5. Posts to ledger (except transfers)
6. Returns movement ID

### 4.4 Reservations

```rust
pub async fn create_reservation(tx: &mut Tx, tenant_id: Uuid, input: &ReservationInput) -> Result<Uuid>;
pub async fn fulfill_reservation(tx: &mut Tx, tenant_id: Uuid, reservation_id: Uuid) -> Result<()>;
pub async fn cancel_reservation(tx: &mut Tx, tenant_id: Uuid, reservation_id: Uuid) -> Result<()>;
```

### 4.5 Queries

```rust
pub async fn get_stock_level(tx: &mut Tx, tenant_id: Uuid, item_id: Uuid, warehouse_id: Uuid) -> Result<StockLevel>;
pub async fn list_fifo_layers(tx: &mut Tx, tenant_id: Uuid, item_id: Uuid) -> Result<Vec<FifoLayer>>;
```

---

## Test Plan

### 5.1 Unit Tests (no database)

- `bl4576_uom_conversion_factor_applied`: converting 10 EA with factor 0.01 yields 0.1 KG
- `bl4576_moving_average_cost_calculation`: MAC after two receipts at different costs
- `bl4576_fifo_layer_consumption_order`: oldest layer consumed first
- `bl4576_available_quantity_excludes_reserved`: available = on_hand - reserved
- `bl4576_movement_type_direction_validation`: receipt requires to_warehouse, issue requires from_warehouse

### 5.2 Integration Tests (require DATABASE_URL)

- `bl4576_receipt_creates_stock_and_fifo_layer`: receipt increases stock, creates FIFO layer
- `bl4576_issue_reduces_stock_and_consumes_fifo`: issue decreases stock, consumes oldest FIFO layer
- `bl4576_transfer_moves_stock_between_warehouses`: source decreases, destination increases, no ledger posting
- `bl4576_adjustment_updates_stock_with_ledger_post`: positive/negative adjustment posts to ledger
- `bl4576_reservation_holds_stock_and_blocks_overissue`: reserved qty reduces available, over-issue rejected
- `bl4576_negative_stock_rejected`: issue exceeding on-hand fails
- `bl4576_lot_serial_tracking_enforced`: lot-tracked item requires lot_number, serial-tracked requires serial_numbers
- `bl4576_tenant_isolation_on_stock_queries`: tenant B cannot see tenant A's stock levels

---

## Coverage Rows

| Row | Description | Test |
|-----|-------------|------|
| BL4576-COV-01 | Receipt creates stock level and FIFO layer | `bl4576_receipt_creates_stock_and_fifo_layer` |
| BL4576-COV-02 | Issue reduces stock and consumes FIFO layers in order | `bl4576_issue_reduces_stock_and_consumes_fifo` |
| BL4576-COV-03 | Transfer moves stock without ledger posting | `bl4576_transfer_moves_stock_between_warehouses` |
| BL4576-COV-04 | Adjustment posts to ledger | `bl4576_adjustment_updates_stock_with_ledger_post` |
| BL4576-COV-05 | Reservation prevents over-issue | `bl4576_reservation_holds_stock_and_blocks_overissue` |
| BL4576-COV-06 | Negative stock rejected | `bl4576_negative_stock_rejected` |
| BL4576-COV-07 | Lot/serial tracking enforced | `bl4576_lot_serial_tracking_enforced` |
| BL4576-COV-08 | Tenant isolation on stock queries | `bl4576_tenant_isolation_on_stock_queries` |
| BL4576-COV-09 | Moving average cost calculated correctly | `bl4576_moving_average_cost_calculation` |
| BL4576-COV-10 | UoM conversion applied | `bl4576_uom_conversion_factor_applied` |

---

## 7. SQL Schema

Complete DDL is embedded in `crates/inventory/src/lib.rs` as `INVENTORY_SCHEMA_SQL`. All tables use `IF NOT EXISTS`, include `tenant_id` with RLS, and are idempotent.