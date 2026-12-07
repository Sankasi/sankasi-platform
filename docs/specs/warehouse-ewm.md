# Warehouse EWM Spec (BL4610)

**Status:** draft · **Milestone:** M3 · **Engine:** ERP
**Covers:** SAP EWM equivalent on top of `sankasi-inventory` — putaway and picking strategies, waves, handling units, cycle counting, and RF-style task lists for a phone screen.

---

## 1. Scope and non-goals

This spec defines the **Extended Warehouse Management (EWM)** subsystem that sits on top of `sankasi-inventory` and provides advanced warehouse operations: putaway strategies (next-empty-bin, fixed-bin, addition-to-existing-stock), picking strategies (FIFO, FEFO, nearest-bin), wave management for batching picks, handling unit tracking (pallets, containers, cartons), cycle counting programmes, and an RF-style task list API optimised for phone-sized screens used by warehouse operators.

**In scope:** putaway strategy resolution, picking strategy resolution, wave creation and release, handling unit lifecycle (create, pack, unpack, move), cycle count scheduling and reconciliation, RF task list queries (open tasks, confirm pick, confirm putaway).

**Out of scope:** yard management, cross-docking orchestration, labour management, slotting optimisation, robotics integration. These reference EWM tables but have their own specs.

---

## 2. Data Model

All tables carry `tenant_id UUID NOT NULL` and are protected by RLS policies that read `current_setting('app.tenant_id')`.

### 2.1 Putaway Strategy

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `warehouse_id` | uuid | FK → inventory.warehouse |
| `name` | text | e.g. "Standard Putaway" |
| `strategy_type` | enum | `next_empty_bin`, `fixed_bin`, `addition_to_existing`, `bulk_then_pick` |
| `priority` | integer | Lower = evaluated first; multiple strategies per warehouse |
| `config` | jsonb | Strategy-specific parameters (zone preferences, bin type filters) |
| `is_active` | bool | Inactive strategies are skipped during resolution |

### 2.2 Picking Strategy

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `warehouse_id` | uuid | FK → inventory.warehouse |
| `name` | text | e.g. "FIFO Pick" |
| `strategy_type` | enum | `fifo`, `fefe`, `nearest_bin`, `largest_lot` |
| `priority` | integer | Lower = evaluated first |
| `config` | jsonb | Strategy-specific parameters (zone order, lot attribute filters) |
| `is_active` | bool | |

### 2.3 Wave

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `warehouse_id` | uuid | FK → inventory.warehouse |
| `wave_number` | text | Unique within tenant; auto-generated `WV-{YYYYMMDD}-{seq}` |
| `status` | enum | `planned`, `released`, `in_progress`, `completed`, `cancelled` |
| `release_at` | timestamptz? | Scheduled release time; null = manual release |
| `assigned_to` | uuid? | FK → user (picker) |
| `created_at` | timestamptz | |
| `completed_at` | timestamptz? | |

### 2.4 Wave Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `wave_id` | uuid | FK → wave |
| `source_document_type` | enum | `sales_order`, `transfer_order`, `production_order` |
| `source_document_id` | uuid | FK to the originating document line |
| `item_id` | uuid | FK → inventory.item |
| `quantity` | numeric(18,6) | Quantity to pick |
| `picked_quantity` | numeric(18,6) | Confirmed picked quantity |
| `bin_id` | uuid? | FK → inventory.bin; resolved at release time |
| `handling_unit_id` | uuid? | FK → handling_unit; assigned during pick confirmation |

### 2.5 Handling Unit

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `warehouse_id` | uuid | FK → inventory.warehouse |
| `hu_number` | text | Unique within tenant; barcode-scannable identifier |
| `hu_type` | enum | `pallet`, `carton`, `container`, `tote` |
| `parent_hu_id` | uuid? | FK → self; nested handling units |
| `current_bin_id` | uuid? | FK → inventory.bin; current location |
| `status` | enum | `empty`, `partial`, `full`, `sealed`, `in_transit` |
| `weight_kg` | numeric(10,3)? | Gross weight |
| `created_at` | timestamptz | |

### 2.6 Handling Unit Content

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `handling_unit_id` | uuid | FK → handling_unit |
| `item_id` | uuid | FK → inventory.item |
| `quantity` | numeric(18,6) | Quantity of this item in the HU |
| `lot_number` | text? | Batch/lot identifier |

### 2.7 Cycle Count Plan

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `warehouse_id` | uuid | FK → inventory.warehouse |
| `name` | text | e.g. "Weekly ABC Count" |
| `frequency` | enum | `daily`, `weekly`, `monthly`, `quarterly`, `annual` |
| `selection_criteria` | jsonb | Bin zones, ABC class, last-counted-before filter |
| `bins_per_run` | integer | Max bins per cycle count execution |
| `is_active` | bool | |
| `last_run_at` | timestamptz? | |

### 2.8 Cycle Count Task

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `plan_id` | uuid | FK → cycle_count_plan |
| `tenant_id` | uuid | FK → tenant, RLS |
| `bin_id` | uuid | FK → inventory.bin |
| `status` | enum | `pending`, `in_progress`, `completed`, `discrepancy` |
| `system_quantity` | numeric(18,6) | Snapshot at task creation |
| `counted_quantity` | numeric(18,6)? | Entered by operator |
| `counted_by` | uuid? | FK → user |
| `counted_at` | timestamptz? | |
| `variance` | numeric(18,6)? | counted - system; computed on completion |

---

## 3. Row-Level Security

All tables include `tenant_id` and enforce RLS via `sankasi-core` policies. Every query filters by the authenticated user's tenant. Cross-tenant access is impossible at the database level.

```sql
ALTER TABLE ewm_putaway_strategies ENABLE ROW LEVEL SECURITY;
CREATE POLICY ewm_putaway_tenant ON ewm_putaway_strategies
  USING (tenant_id = current_setting('app.tenant_id')::uuid);
-- Same pattern for all EWM tables.
```

---

## 4. Business Logic

### 4.1 Putaway Strategy Resolution

When stock arrives at a warehouse (goods receipt or internal transfer), the system evaluates active putaway strategies in priority order:

1. **fixed_bin**: if the item has a designated fixed bin and it has capacity, use it.
2. **addition_to_existing**: find a bin already containing this item with remaining capacity.
3. **next_empty_bin**: find the nearest empty bin in the preferred zone.
4. **bulk_then_pick**: store in bulk storage; create a replenishment task to a pick face.

The first strategy that returns a valid bin wins. If none match, the stock goes to a default receiving area and a manual putaway task is created.

### 4.2 Picking Strategy Resolution

When a wave line needs a source bin, active picking strategies are evaluated in priority order:

1. **fifo**: oldest stock layer first (by receipt date).
2. **fefe**: earliest expiry date first (requires lot expiry data).
3. **nearest_bin**: bin closest to the picker's current position (requires RF location ping).
4. **largest_lot**: minimise partial picks by choosing the lot closest to the required quantity.

### 4.3 Wave Lifecycle

1. **Planned**: wave lines are grouped from released source documents.
2. **Released**: picking strategies resolve bins; tasks become visible on RF devices.
3. **In Progress**: at least one line has been partially picked.
4. **Completed**: all lines fully picked and confirmed.
5. **Cancelled**: wave abandoned; quantities returned to available stock.

### 4.4 Handling Unit Operations

- **Create**: allocate an empty HU of a given type in a warehouse.
- **Pack**: add item quantity to an HU; updates status to `partial` or `full`.
- **Unpack**: remove item quantity; may split into child HUs.
- **Move**: transfer an HU from one bin to another; creates an inventory movement.
- **Seal**: mark as `sealed`; prevents further pack/unpack until unsealed.

### 4.5 Cycle Counting

A scheduled job (kind = `cycle_count`) runs active plans at their configured frequency. Each run:
1. Selects bins matching the plan's criteria, up to `bins_per_run`.
2. Creates `CycleCountTask` rows with `system_quantity` snapshots.
3. Operators complete tasks via the RF task list API.
4. On completion, variance is computed; discrepancies create adjustment movements via `sankasi-inventory`.

### 4.6 RF Task List API

Optimised for phone screens with minimal payload sizes:
- `GET /ewm/rf/tasks?warehouse_id=&operator_id=` — open pick and putaway tasks for the operator.
- `POST /ewm/rf/tasks/:id/confirm` — confirm a pick or putaway with scanned barcode and quantity.
- `POST /ewm/rf/handling-units` — create or scan an HU.
- `POST /ewm/rf/handling-units/:id/pack` — pack items into an HU.

Responses are compact JSON with no nested objects deeper than two levels.

---

## 5. Integration Points

| System | Direction | Purpose |
|--------|-----------|---------|
| `sankasi-inventory` | bidirectional | Stock movements on putaway/pick/HU move; bin capacity queries |
| `sankasi-manufacturing` | inbound | Production order completions trigger putaway |
| `sankasi-purchasing` | inbound | Goods receipts trigger putaway |
| `sankasi-sales` | inbound | Sales order releases create wave lines |
| `sankasi-jobs` | outbound | Cycle count scheduling; wave auto-release |
| `sankasi-audit` | outbound | All confirmations and adjustments logged |

---

## 6. API Surface

### 6.1 Putaway Strategies

- `POST /api/v1/ewm/putaway-strategies` — create strategy
- `GET /api/v1/ewm/putaway-strategies` — list by warehouse
- `PUT /api/v1/ewm/putaway-strategies/:id` — update
- `DELETE /api/v1/ewm/putaway-strategies/:id` — deactivate

### 6.2 Picking Strategies

- `POST /api/v1/ewm/picking-strategies` — create strategy
- `GET /api/v1/ewm/picking-strategies` — list by warehouse
- `PUT /api/v1/ewm/picking-strategies/:id` — update
- `DELETE /api/v1/ewm/picking-strategies/:id` — deactivate

### 6.3 Waves

- `POST /api/v1/ewm/waves` — create wave with lines
- `GET /api/v1/ewm/waves` — list (filterable by status, warehouse)
- `POST /api/v1/ewm/waves/:id/release` — release wave (resolves bins)
- `POST /api/v1/ewm/waves/:id/cancel` — cancel wave

### 6.4 Handling Units

- `POST /api/v1/ewm/handling-units` — create HU
- `GET /api/v1/ewm/handling-units/:id` — get HU with contents
- `POST /api/v1/ewm/handling-units/:id/pack` — pack items
- `POST /api/v1/ewm/handling-units/:id/unpack` — unpack items
- `POST /api/v1/ewm/handling-units/:id/move` — move to bin

### 6.5 Cycle Counting

- `POST /api/v1/ewm/cycle-count-plans` — create plan
- `GET /api/v1/ewm/cycle-count-plans` — list
- `POST /api/v1/ewm/cycle-count-plans/:id/run` — manually trigger a count run
- `GET /api/v1/ewm/cycle-count-tasks` — list tasks (filterable by status, bin)
- `POST /api/v1/ewm/cycle-count-tasks/:id/complete` — submit count result

### 6.6 RF Task List

- `GET /api/v1/ewm/rf/tasks` — open tasks for operator
- `POST /api/v1/ewm/rf/tasks/:id/confirm` — confirm pick/putaway
- `POST /api/v1/ewm/rf/handling-units` — create/scan HU
- `POST /api/v1/ewm/rf/handling-units/:id/pack` — pack into HU

---

## 7. Test Plan

### 7.1 Unit Tests (no database)

- Putaway strategy resolution selects correct bin for each strategy type.
- Picking strategy resolution respects priority ordering.
- Wave number generation produces unique sequential numbers.
- HU status transitions enforce valid state machine (e.g. cannot pack into sealed HU).
- Cycle count variance calculation handles zero system quantity.
- RF task list response serialises to compact JSON under 2 KB per task.

### 7.2 Integration Tests (require DATABASE_URL)

- Putaway strategy CRUD with tenant isolation.
- Wave creation, release, and completion lifecycle.
- HU pack/unpack creates correct inventory movements.
- Cycle count plan execution creates tasks and reconciles discrepancies.
- RF task confirmation updates wave line picked_quantity.
- Inactive strategies are excluded from resolution.

---

## 8. Coverage

| Row | Description | Test |
|-----|-------------|------|
| EWM-COV-01 | Putaway strategy resolution selects correct bin | test_putaway_strategy_resolution |
| EWM-COV-02 | Picking strategy resolution respects priority | test_picking_strategy_priority |
| EWM-COV-03 | Wave lifecycle: create, release, complete | test_wave_lifecycle |
| EWM-COV-04 | HU pack creates inventory movement | test_hu_pack_movement |
| EWM-COV-05 | Cycle count creates tasks and computes variance | test_cycle_count_variance |
| EWM-COV-06 | RF task list returns compact payload | test_rf_task_list_compact |
| EWM-COV-07 | Sealed HU rejects pack operation | test_sealed_hu_rejects_pack |
| EWM-COV-08 | Tenant isolation across warehouses | test_ewm_tenant_isolation |
| EWM-COV-09 | Inactive strategy excluded from resolution | test_inactive_strategy_excluded |
| EWM-COV-10 | Wave cancellation returns quantities | test_wave_cancel_returns_stock |
## BL4646 M6 coverage additions

- Row 267 Wave management: `WavePlan`/`WavePlanLine` with `optimise_wave` — groups lines by zone, priority zones first, splits oversized zones at the per-wave line cap. (Wave release/start/complete covered upstream.)
