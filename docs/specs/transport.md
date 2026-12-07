# Transport Spec (BL4609)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP 
**Covers:** SAP TM equivalent — shipments from sales orders and deliveries, carriers and rates, load planning (weight and volume), freight cost posting to the ledger, and tracking events.

---

## 1. Scope and non-goals

This spec defines the **transport management** subsystem that plans and executes freight: creating shipments from sales orders/deliveries, selecting carriers with rate tables, planning loads by weight and volume capacity, posting freight costs to the accounting ledger (`sankasi-ledger`), and tracking shipment events through their lifecycle.

**In scope:** shipment header and lines (from sales orders and deliveries), carrier master with rate tables (zone-based, weight-based, flat), load planning (consolidation by weight/volume capacity), freight cost calculation and ledger posting, tracking events (picked up, in-transit, delivered, exception), shipment status state machine.

**Out of scope:** route optimisation algorithms, real-time GPS integration, customs/export documentation (see trade-compliance), fleet maintenance, driver management, third-party carrier API integrations (future). These reference transport tables but have their own specs.

---

## 2. Data Model

### 2.1 Carrier

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `code` | text | Unique within tenant |
| `name` | text | Human-readable carrier name |
| `carrier_type` | enum | `road`, `air`, `sea`, `rail`, `courier` |
| `is_active` | bool | Inactive carriers excluded from selection |
| `contact_email` | text? | For notifications |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 Carrier Rate

Zone/weight-based pricing per carrier.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `carrier_id` | uuid | FK → tm_carrier |
| `origin_zone` | text | Origin zone code |
| `destination_zone` | text | Destination zone code |
| `min_weight_kg` | numeric(12,3) | Lower bound of weight bracket |
| `max_weight_kg` | numeric(12,3)? | Upper bound; null = unlimited |
| `rate_per_kg` | numeric(18,4) | Cost per kilogram |
| `flat_rate` | numeric(18,2)? | Flat charge applied regardless of weight |
| `currency` | text | ISO 4217 currency code |
| `effective_from` | date | |
| `effective_to` | date? | null = current |
| `created_at` | timestamptz | |

### 2.3 Shipment Header

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `shipment_number` | text | Tenant-unique sequential number |
| `source_document` | text? | Sales order or delivery number |
| `source_type` | enum | `sales_order`, `delivery`, `manual` |
| `carrier_id` | uuid? | FK → tm_carrier; null until assigned |
| `status` | enum | `planned`, `carrier_assigned`, `picked_up`, `in_transit`, `out_for_delivery`, `delivered`, `exception`, `cancelled` |
| `origin_address` | jsonb | Structured origin address |
| `destination_address` | jsonb | Structured destination address |
| `origin_zone` | text? | Zone code for rate lookup |
| `destination_zone` | text? | Zone code for rate lookup |
| `total_weight_kg` | numeric(12,3) | Sum of line weights |
| `total_volume_m3` | numeric(12,6) | Sum of line volumes |
| `freight_cost` | numeric(18,2) | Calculated freight cost |
| `currency` | text | ISO 4217 |
| `ledger_doc_id` | uuid? | FK → journal_document after cost posting |
| `planned_pickup` | timestamptz? | |
| `planned_delivery` | timestamptz? | |
| `actual_pickup` | timestamptz? | |
| `actual_delivery` | timestamptz? | |
| `created_by` | uuid? | FK → user |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.4 Shipment Line

Individual items/packages within a shipment.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `shipment_id` | uuid | FK → tm_shipment |
| `line_number` | int | Sequence within shipment |
| `item_id` | uuid? | FK → inv_item; null for non-inventory items |
| `description` | text | |
| `quantity` | numeric(18,6) | |
| `uom` | text | |
| `weight_kg` | numeric(12,3) | Weight of this line |
| `volume_m3` | numeric(12,6) | Volume of this line |
| `sales_order_line_id` | uuid? | Source SO line reference |
| `delivery_line_id` | uuid? | Source delivery line reference |

### 2.5 Tracking Event

Immutable event log for shipment lifecycle.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `shipment_id` | uuid | FK → tm_shipment |
| `event_type` | enum | `created`, `carrier_assigned`, `picked_up`, `in_transit`, `out_for_delivery`, `delivered`, `exception`, `cancelled` |
| `event_time` | timestamptz | When the event occurred |
| `location` | text? | Location description or geocode |
| `notes` | text? | Free-text notes |
| `created_by` | uuid? | FK → user |
| `created_at` | timestamptz | Immutable |

---

## 3. Load Planning

### 3.1 Capacity Constraints

Load planning consolidates shipment lines into vehicles/containers respecting:
- **Weight capacity**: total weight_kg ≤ vehicle max payload
- **Volume capacity**: total volume_m3 ≤ vehicle max volume

### 3.2 Consolidation Algorithm

1. Group planned shipments by origin zone, destination zone, and planned pickup date
2. Sort by priority (earliest planned delivery first)
3. Bin-pack into available vehicle capacities
4. Return load plan with assigned shipments per vehicle

---

## 4. Freight Cost Calculation

### 4.1 Rate Lookup

For a given carrier, origin zone, destination zone, and weight:
1. Find matching `tm_carrier_rate` where origin_zone, destination_zone match and weight falls within [min_weight_kg, max_weight_kg]
2. If flat_rate is set, use it
3. Otherwise: cost = weight_kg × rate_per_kg
4. If no matching rate found, return error

### 4.2 Ledger Posting

When freight cost is confirmed on a shipment:
- Dr Freight Expense (or COGS if directly attributable)
- Cr Accounts Payable (carrier liability)

The posting uses the tenant's chart of accounts via `sankasi-ledger::post_document`.

---

## 5. Shipment Status State Machine

Valid transitions:
- `planned` → `carrier_assigned`, `cancelled`
- `carrier_assigned` → `picked_up`, `cancelled`
- `picked_up` → `in_transit`, `exception`
- `in_transit` → `out_for_delivery`, `exception`
- `out_for_delivery` → `delivered`, `exception`
- `exception` → `in_transit` (resolved), `cancelled`
- Terminal states: `delivered`, `cancelled`

---

## API Surface

All functions take `&mut sqlx::Transaction<'_, Postgres>` and enforce tenant isolation via RLS.

```rust
pub async fn create_carrier(tx, tenant_id, input) -> Result<Uuid>;
pub async fn add_carrier_rate(tx, carrier_id, input) -> Result<Uuid>;
pub async fn create_shipment_from_sales_order(tx, tenant_id, so_number) -> Result<Uuid>;
pub async fn create_shipment_from_delivery(tx, tenant_id, delivery_number) -> Result<Uuid>;
pub async fn assign_carrier(tx, shipment_id, carrier_id) -> Result<()>;
pub async fn calculate_freight_cost(tx, shipment_id) -> Result<Decimal>;
pub async fn post_freight_to_ledger(tx, shipment_id) -> Result<Uuid>;
pub async fn record_tracking_event(tx, shipment_id, input) -> Result<Uuid>;
pub async fn transition_shipment_status(tx, shipment_id, new_status) -> Result<()>;
pub async fn plan_loads(tx, tenant_id, constraints) -> Result<Vec<LoadPlan>>;
pub fn compute_freight_cost(weight_kg, rate) -> Decimal;
pub fn can_transition(from, to) -> bool;
```

---

## Test Plan

### 7.1 Unit Tests (no database)

- `bl4609_freight_cost_weight_times_rate`: 100 kg × ₹50/kg = ₹5000
- `bl4609_freight_cost_flat_rate_override`: flat rate used when present
- `bl4609_freight_cost_no_matching_rate_returns_none`: no rate for zone pair
- `bl4609_load_planning_respects_weight_capacity`: exceeds capacity → split
- `bl4609_load_planning_respects_volume_capacity`: exceeds volume → split
- `bl4609_status_transition_valid`: planned → carrier_assigned allowed
- `bl4609_status_transition_invalid`: delivered → planned rejected
- `bl4609_status_terminal_states`: delivered and cancelled are terminal
- `bl4609_shipment_total_weight_is_sum_of_lines`: aggregation correct
- `bl4609_tracking_event_immutable_timestamp`: event time preserved

### 7.2 Integration Tests (require DATABASE_URL)

- `bl4609_create_shipment_from_sales_order_creates_lines`: SO → shipment with lines
- `bl4609_assign_carrier_updates_shipment`: carrier assignment persisted
- `bl4609_post_freight_creates_ledger_entry`: balanced journal entry created
- `bl4609_tenant_isolation_on_shipments`: tenant B cannot see tenant A's shipments

---

## Coverage Rows

| Row | Description | Test |
|-----|-------------|------|
| BL4609-COV-01 | Freight cost = weight × rate | `bl4609_freight_cost_weight_times_rate` |
| BL4609-COV-02 | Flat rate override | `bl4609_freight_cost_flat_rate_override` |
| BL4609-COV-03 | No matching rate returns none | `bl4609_freight_cost_no_matching_rate_returns_none` |
| BL4609-COV-04 | Load planning respects weight | `bl4609_load_planning_respects_weight_capacity` |
| BL4609-COV-05 | Load planning respects volume | `bl4609_load_planning_respects_volume_capacity` |
| BL4609-COV-06 | Valid status transition | `bl4609_status_transition_valid` |
| BL4609-COV-07 | Invalid status transition rejected | `bl4609_status_transition_invalid` |
| BL4609-COV-08 | Terminal states enforced | `bl4609_status_terminal_states` |
| BL4609-COV-09 | Shipment weight aggregation | `bl4609_shipment_total_weight_is_sum_of_lines` |
| BL4609-COV-10 | Tracking event timestamp | `bl4609_tracking_event_immutable_timestamp` |
| BL4609-COV-11 | Shipment from sales order | `bl4609_create_shipment_from_sales_order_creates_lines` |
| BL4609-COV-12 | Carrier assignment persisted | `bl4609_assign_carrier_updates_shipment` |
| BL4609-COV-13 | Freight posts to ledger | `bl4609_post_freight_creates_ledger_entry` |
| BL4609-COV-14 | Tenant isolation | `bl4609_tenant_isolation_on_shipments` |

---

## 9. SQL Schema

Complete DDL is embedded in `crates/transport/src/lib.rs` as `TRANSPORT_SCHEMA_SQL`. All tables use `IF NOT EXISTS`, include `tenant_id` with RLS, and are idempotent.