# Manufacturing Spec (BL4590)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP 
**Covers:** SAP PP equivalent — bills of materials, routings and work centres, MRP (net requirements from sales orders and stock), production orders, material issue and goods receipt through inventory, and costing to the ledger.

---

## 1. Scope and non-goals

This spec defines the **manufacturing** subsystem that plans and executes production: defining what to make (BOM), how to make it (routing + work centres), when to make it (MRP), tracking execution (production orders), consuming/producing stock via inventory, and posting costs to the ledger.

**In scope:** bill of materials (single-level and multi-level), routing operations, work centres with capacity and cost rates, MRP net-requirements calculation, production order lifecycle (planned → released → in-progress → completed/closed), material issue to production, goods receipt from production, standard costing, ledger integration.

**Out of scope:** shop-floor data collection (machine IoT), quality inspection, maintenance/plant maintenance, capacity levelling beyond basic work-centre hours, subcontracting, co-products/by-products, repetitive manufacturing. These reference manufacturing tables but have their own specs.

---

## 2. Data Model

### 2.1 Bill of Materials (BOM) Header

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → inv_item (the finished good) |
| `version` | text | BOM version identifier |
| `is_active` | bool | Only active BOMs are used by MRP |
| `effective_from` | date | |
| `effective_to` | date? | null = current |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 BOM Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `bom_id` | uuid | FK → mfg_bom |
| `component_item_id` | uuid | FK → inv_item |
| `quantity` | numeric(18,6) | Quantity per unit of parent |
| `uom` | text | Unit of measure |
| `scrap_pct` | numeric(5,2) | Scrap percentage (0–100) |
| `sort_order` | int | Display order |

### 2.3 Work Centre

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `code` | text | Unique within tenant |
| `name` | text | |
| `capacity_hours_per_day` | numeric(8,2) | Available hours per day |
| `labour_rate` | numeric(18,2) | Cost per hour |
| `overhead_rate` | numeric(18,2) | Overhead cost per hour |
| `is_active` | bool | |
| `created_at` | timestamptz | |

### 2.4 Routing Header

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → inv_item |
| `version` | text | |
| `is_active` | bool | |
| `created_at` | timestamptz | |

### 2.5 Routing Operation

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `routing_id` | uuid | FK → mfg_routing |
| `operation_seq` | int | Sequence number |
| `work_centre_id` | uuid | FK → mfg_work_centre |
| `description` | text | |
| `setup_hours` | numeric(8,2) | Setup time |
| `run_hours_per_unit` | numeric(8,4) | Run time per unit produced |
| `sort_order` | int | |

### 2.6 Production Order

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `order_number` | text | Tenant-unique sequential number |
| `item_id` | uuid | FK → inv_item (finished good) |
| `bom_id` | uuid | FK → mfg_bom |
| `routing_id` | uuid | FK → mfg_routing |
| `quantity_ordered` | numeric(18,6) | Planned production quantity |
| `quantity_completed` | numeric(18,6) | Actual output |
| `status` | enum | `planned`, `released`, `in_progress`, `completed`, `closed`, `cancelled` |
| `planned_start` | date | |
| `planned_end` | date | |
| `actual_start` | timestamptz? | |
| `actual_end` | timestamptz? | |
| `warehouse_id` | uuid | FK → inv_warehouse (production warehouse) |
| `ledger_doc_id` | uuid? | FK → journal_document after costing |
| `created_by` | uuid? | FK → user |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.7 Material Transaction

Records each issue or receipt against a production order.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `production_order_id` | uuid | FK → mfg_production_order |
| `transaction_type` | enum | `issue`, `receipt` |
| `item_id` | uuid | FK → inv_item |
| `quantity` | numeric(18,6) | Always positive |
| `uom` | text | |
| `unit_cost` | numeric(18,2) | Cost at time of transaction |
| `total_cost` | numeric(18,2) | quantity × unit_cost |
| `inventory_movement_id` | uuid? | FK → inv_stock_movement |
| `created_at` | timestamptz | Immutable |

---

## 3. MRP (Material Requirements Planning)

### 3.1 Net Requirements Calculation

For each item with an active BOM:
1. **Gross requirements** = sum of dependent demand from production orders + independent demand from sales orders
2. **Scheduled receipts** = open purchase orders + open production orders not yet completed
3. **Projected on-hand** = current stock + scheduled receipts − gross requirements
4. **Net requirements** = max(0, gross requirements − scheduled receipts − on-hand)
5. **Planned order** = if net requirements > 0, create a planned production order for the lot size

### 3.2 MRP Output

Returns a list of `MrpResult` records per item:
- Item ID and SKU
- Gross requirement quantity
- On-hand quantity
- Net requirement quantity
- Recommended action: `produce`, `purchase`, or `none`
- Planned quantity

---

## 4. Production Order Lifecycle

1. **Create** (status `planned`): from MRP or manual entry
2. **Release** (status `released`): validates BOM/routing exist, reserves components
3. **Start** (status `in_progress`): sets actual_start
4. **Issue materials**: posts material issues through inventory (decrements component stock)
5. **Receive finished goods**: posts goods receipt through inventory (increments finished good stock)
6. **Complete** (status `completed`): sets actual_end, computes actual cost
7. **Close** (status `closed`): posts variance to ledger (standard vs actual cost)
8. **Cancel** (status `cancelled`): releases reservations, no financial posting

---

## 5. Costing

### 5.1 Standard Cost

Computed from BOM + routing:
- **Material cost** = Σ (component quantity × component standard cost)
- **Labour cost** = Σ (operation run_hours × work_centre labour_rate)
- **Overhead cost** = Σ (operation run_hours × work_centre overhead_rate)
- **Total standard cost** = material + labour + overhead

### 5.2 Ledger Posting on Close

When a production order is closed:
- Dr WIP (Work in Progress) for actual costs incurred during production
- Cr Inventory Asset for finished goods received at standard cost
- Dr/Cr Variance account for difference between actual and standard

---

## API Surface

```rust
pub async fn create_bom(pool, tenant_id, input) -> Result<Uuid>;
pub async fn add_bom_line(pool, bom_id, input) -> Result<Uuid>;
pub async fn create_work_centre(pool, tenant_id, input) -> Result<Uuid>;
pub async fn create_routing(pool, tenant_id, input) -> Result<Uuid>;
pub async fn add_routing_operation(pool, routing_id, input) -> Result<Uuid>;
pub async fn create_production_order(pool, tenant_id, input) -> Result<Uuid>;
pub async fn release_production_order(pool, order_id) -> Result<()>;
pub async fn issue_material(pool, order_id, input) -> Result<Uuid>;
pub async fn receive_finished_goods(pool, order_id, input) -> Result<Uuid>;
pub async fn complete_production_order(pool, order_id) -> Result<()>;
pub async fn close_production_order(pool, order_id) -> Result<Uuid>; // returns ledger doc id
pub async fn run_mrp(pool, tenant_id) -> Result<Vec<MrpResult>>;
pub async fn compute_standard_cost(pool, tenant_id, item_id) -> Result<StandardCost>;
```

---

## Test Plan

### 7.1 Unit Tests (no database)

- `bl4590_bom_material_cost_calculation`: sum of component qty × cost
- `bl4590_routing_labour_cost`: sum of operation hours × labour rate
- `bl4590_routing_overhead_cost`: sum of operation hours × overhead rate
- `bl4590_standard_cost_total`: material + labour + overhead
- `bl4590_mrp_net_requirements_basic`: gross − on-hand = net when no scheduled receipts
- `bl4590_mrp_net_requirements_with_receipts`: gross − on-hand − receipts = net
- `bl4590_mrp_no_action_when_sufficient`: net = 0 when on-hand ≥ gross
- `bl4590_scrap_adjustment`: effective qty = qty × (1 + scrap_pct/100)
- `bl4590_variance_calculation`: actual − standard = variance
- `bl4590_production_order_status_transitions`: valid state machine transitions
- `bl4590_material_transaction_cost`: qty × unit_cost = total_cost

### 7.2 Integration Tests (require DATABASE_URL)

- `bl4590_full_production_cycle`: create BOM → routing → order → issue → receive → complete → close
- `bl4590_mrp_creates_planned_orders`: MRP run generates planned orders for net requirements
- `bl4590_close_posts_to_ledger`: closing order creates balanced journal entry
- `bl4590_tenant_isolation_on_orders`: tenant B cannot see tenant A's production orders

---

## Coverage Rows

| Row | Description | Test |
|-----|-------------|------|
| BL4590-COV-01 | BOM material cost calculated correctly | `bl4590_bom_material_cost_calculation` |
| BL4590-COV-02 | Routing labour cost calculated | `bl4590_routing_labour_cost` |
| BL4590-COV-03 | Routing overhead cost calculated | `bl4590_routing_overhead_cost` |
| BL4590-COV-04 | Standard cost = material + labour + overhead | `bl4590_standard_cost_total` |
| BL4590-COV-05 | MRP net requirements without receipts | `bl4590_mrp_net_requirements_basic` |
| BL4590-COV-06 | MRP net requirements with receipts | `bl4590_mrp_net_requirements_with_receipts` |
| BL4590-COV-07 | MRP no action when sufficient stock | `bl4590_mrp_no_action_when_sufficient` |
| BL4590-COV-08 | Scrap percentage applied | `bl4590_scrap_adjustment` |
| BL4590-COV-09 | Variance = actual − standard | `bl4590_variance_calculation` |
| BL4590-COV-10 | Production order status transitions valid | `bl4590_production_order_status_transitions` |
| BL4590-COV-11 | Material transaction cost correct | `bl4590_material_transaction_cost` |
| BL4590-COV-12 | Full production cycle end-to-end | `bl4590_full_production_cycle` |
| BL4590-COV-13 | MRP creates planned orders | `bl4590_mrp_creates_planned_orders` |
| BL4590-COV-14 | Close posts to ledger | `bl4590_close_posts_to_ledger` |
| BL4590-COV-15 | Tenant isolation enforced | `bl4590_tenant_isolation_on_orders` |

---

## 9. SQL Schema

Complete DDL is embedded in `crates/manufacturing/src/lib.rs` as `MANUFACTURING_SCHEMA_SQL`. All tables use `IF NOT EXISTS`, include `tenant_id` with RLS, and are idempotent.
## BL4646 M6 coverage additions

- Row 225 Subcontracting: `SubcontractingOrder`/`ComponentProvision`; `build_subcontracting_order` validates quantity, components and charges; `return_components` flags component return. Tests: `bl4646_subcontracting_consignment_tests`.
- Row 226 Consignment stock: `ConsignmentStock`; `move_to_consignment` validates quantity against available stock. Same test module.
