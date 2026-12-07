# Maintenance Spec (BL4597)

**Status:** draft · **Milestone:** M3 · **Engine:** ERP
**Covers:** SAP PM/EAM equivalent — equipment and functional locations, maintenance plans (time and counter based), notifications, work orders with parts from inventory and labour costs to the ledger, and an equipment history.

---

## 1. Scope and non-goals

This spec defines the **Plant Maintenance / Enterprise Asset Management (PM/EAM)** subsystem that manages physical assets, their maintenance schedules, corrective and preventive work orders, spare parts consumption from inventory, labour cost posting to the ledger, and a full equipment history timeline.

**In scope:** equipment master data, functional location hierarchy, time-based and counter-based maintenance plans, maintenance notifications (breakdown, malfunction, request), work order lifecycle with status management, parts reservation and issue from `sankasi-inventory`, labour and material cost posting to `sankasi-ledger`, equipment history log.

**Out of scope:** calibration management, fleet management, linear asset management, permit-to-work, reliability-centred maintenance analytics. These reference PM tables but have their own specs.

---

## 2. Data Model

All tables carry `tenant_id UUID NOT NULL` and are protected by RLS policies that read `current_setting('app.tenant_id')`.

### 2.1 Functional Location

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `location_code` | text | Hierarchical code e.g. "PLANT1/BUILDING-A/FLOOR-2" |
| `description` | text | |
| `parent_id` | uuid? | FK → self; null = root |
| `sort_order` | integer | Display ordering within parent |
| `created_at` | timestamptz | |

### 2.2 Equipment

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `equipment_number` | text | Unique within tenant |
| `description` | text | |
| `functional_location_id` | uuid? | FK → functional_location |
| `manufacturer` | text? | |
| `model_number` | text? | |
| `serial_number` | text? | |
| `installation_date` | date? | |
| `warranty_end_date` | date? | |
| `status` | enum | `operational`, `under_maintenance`, `decommissioned` |
| `counter_value` | numeric(18,6) | Usage counter (hours, cycles, km) |
| `counter_unit` | text | 'hours', 'cycles', 'km', etc. |
| `last_counter_read_at` | timestamptz? | |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.3 Maintenance Plan

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `equipment_id` | uuid | FK → equipment |
| `name` | text | e.g. "Monthly Lubrication" |
| `plan_type` | enum | `time_based`, `counter_based` |
| `cycle_value` | numeric(18,6) | Interval value |
| `cycle_unit` | text | 'days', 'weeks', 'months', 'hours', 'cycles' |
| `last_scheduled_at` | timestamptz? | Last scheduled date or counter reading |
| `next_due_at` | timestamptz? | Next due date (time-based) |
| `next_due_counter` | numeric(18,6)? | Next due counter (counter-based) |
| `work_order_template` | jsonb | Pre-filled WO fields (priority, description, estimated hours) |
| `is_active` | bool | Inactive plans skip scheduling |
| `created_at` | timestamptz | |

### 2.4 Maintenance Notification

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `notification_number` | text | Unique within tenant; auto-generated |
| `equipment_id` | uuid | FK → equipment |
| `notification_type` | enum | `breakdown`, `malfunction`, `request`, `inspection` |
| `priority` | enum | `low`, `medium`, `high`, `critical` |
| `description` | text | Problem description |
| `reported_by` | uuid? | FK → user |
| `reported_at` | timestamptz | |
| `status` | enum | `open`, `in_progress`, `converted_to_wo`, `closed` |
| `work_order_id` | uuid? | FK → work_order; set when converted |
| `created_at` | timestamptz | |

### 2.5 Work Order

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `order_number` | text | Unique within tenant; auto-generated |
| `equipment_id` | uuid | FK → equipment |
| `notification_id` | uuid? | FK → notification; nullable for planned WOs |
| `maintenance_plan_id` | uuid? | FK → maintenance_plan; nullable for corrective WOs |
| `order_type` | enum | `corrective`, `preventive`, `predictive` |
| `priority` | enum | `low`, `medium`, `high`, `critical` |
| `description` | text | |
| `status` | enum | `created`, `released`, `in_progress`, `completed`, `technically_complete`, `closed`, `cancelled` |
| `assigned_to` | uuid? | FK → user (technician) |
| `planned_start` | timestamptz? | |
| `planned_end` | timestamptz? | |
| `actual_start` | timestamptz? | |
| `actual_end` | timestamptz? | |
| `estimated_labour_hours` | numeric(10,2)? | |
| `actual_labour_hours` | numeric(10,2)? | |
| `labour_cost_rate` | numeric(12,2)? | Cost per hour |
| `total_parts_cost` | numeric(12,2) | Sum of issued parts; default 0 |
| `total_labour_cost` | numeric(12,2) | actual_labour_hours × rate; default 0 |
| `ledger_posted` | bool | True after costs posted to ledger |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.6 Work Order Part

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `work_order_id` | uuid | FK → work_order ON DELETE CASCADE |
| `item_id` | uuid | FK → inventory.item |
| `quantity_required` | numeric(18,6) | Planned quantity |
| `quantity_issued` | numeric(18,6) | Actually issued from inventory |
| `unit_cost` | numeric(12,4) | Cost at time of issue |
| `issued_at` | timestamptz? | When issued from stock |

### 2.7 Equipment History

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `equipment_id` | uuid | FK → equipment |
| `event_type` | enum | `installed`, `status_change`, `counter_reading`, `notification_created`, `work_order_started`, `work_order_completed`, `parts_issued`, `cost_posted`, `decommissioned` |
| `reference_id` | uuid? | FK to notification, work_order, etc. |
| `description` | text | Human-readable event description |
| `metadata` | jsonb | Additional structured data |
| `created_at` | timestamptz | Event timestamp |

---

## 3. Row-Level Security

All tables include `tenant_id` and enforce RLS via `sankasi-core` policies. Every query filters by the authenticated user's tenant. Cross-tenant access is impossible at the database level.

```sql
ALTER TABLE pm_equipment ENABLE ROW LEVEL SECURITY;
CREATE POLICY pm_equipment_tenant ON pm_equipment
 USING (tenant_id = current_setting('app.tenant_id')::uuid);
-- Same pattern for all PM tables.
```

---

## 4. Business Logic

### 4.1 Maintenance Plan Scheduling

A scheduled job (kind = `maintenance_plan_check`) runs daily and evaluates all active plans:

- **Time-based**: if `now() >= next_due_at`, create a preventive work order and advance `next_due_at` by `cycle_value`.
- **Counter-based**: if `equipment.counter_value >= next_due_counter`, create a preventive work order and advance `next_due_counter` by `cycle_value`.

### 4.2 Work Order Status Transitions

Valid transitions:
- `created` → `released` → `in_progress` → `completed` → `technically_complete` → `closed`
- Any non-closed status → `cancelled`
- `completed` triggers automatic cost calculation and optional ledger posting.

### 4.3 Parts Issue from Inventory

When parts are issued against a work order:
1. Create an inventory movement (type = `issue`) via `sankasi-inventory`.
2. Record the unit cost at time of issue in `work_order_part`.
3. Update `work_order.total_parts_cost`.
4. Log an `equipment_history` entry.

### 4.4 Labour Cost Posting to Ledger

When a work order reaches `technically_complete`:
1. Calculate `total_labour_cost = actual_labour_hours × labour_cost_rate`.
2. Post a journal entry to `sankasi-ledger`: debit maintenance expense account, credit labour liability account.
3. Set `ledger_posted = true`.
4. Log a `cost_posted` equipment history entry.

### 4.5 Equipment History

Every significant event creates an immutable history entry. The history is append-only and provides a complete audit trail for regulatory compliance and root cause analysis.

---

## 5. Integration Points

| System | Direction | Purpose |
|--------|-----------|---------|
| `sankasi-inventory` | outbound | Parts reservation and issue movements |
| `sankasi-ledger` | outbound | Labour and material cost journal entries |
| `sankasi-jobs` | inbound | Scheduled plan evaluation job |
| `sankasi-audit` | outbound | All status changes and cost postings logged |

---

## 6. API Surface

### 6.1 Equipment

- `POST /api/v1/pm/equipment` — create equipment
- `GET /api/v1/pm/equipment` — list (filterable by status, functional location)
- `GET /api/v1/pm/equipment/:id` — get with current counter
- `PUT /api/v1/pm/equipment/:id` — update
- `POST /api/v1/pm/equipment/:id/counter` — record counter reading
- `GET /api/v1/pm/equipment/:id/history` — equipment history timeline

### 6.2 Functional Locations

- `POST /api/v1/pm/functional-locations` — create
- `GET /api/v1/pm/functional-locations` — list (tree or flat)
- `PUT /api/v1/pm/functional-locations/:id` — update
- `DELETE /api/v1/pm/functional-locations/:id` — delete (only if no equipment assigned)

### 6.3 Maintenance Plans

- `POST /api/v1/pm/maintenance-plans` — create
- `GET /api/v1/pm/maintenance-plans` — list by equipment
- `PUT /api/v1/pm/maintenance-plans/:id` — update
- `DELETE /api/v1/pm/maintenance-plans/:id` — deactivate

### 6.4 Notifications

- `POST /api/v1/pm/notifications` — create
- `GET /api/v1/pm/notifications` — list (filterable by status, equipment)
- `POST /api/v1/pm/notifications/:id/convert` — convert to work order

### 6.5 Work Orders

- `POST /api/v1/pm/work-orders` — create
- `GET /api/v1/pm/work-orders` — list (filterable by status, equipment, assignee)
- `GET /api/v1/pm/work-orders/:id` — get with parts and costs
- `POST /api/v1/pm/work-orders/:id/release` — release
- `POST /api/v1/pm/work-orders/:id/start` — start (sets actual_start)
- `POST /api/v1/pm/work-orders/:id/complete` — complete (sets actual_end, calculates costs)
- `POST /api/v1/pm/work-orders/:id/post-costs` — post to ledger
- `POST /api/v1/pm/work-orders/:id/parts` — add part requirement
- `POST /api/v1/pm/work-orders/:id/parts/:part_id/issue` — issue part from inventory

---

## 7. Test Plan

### 7.1 Unit Tests (no database)

- Work order status transition validation rejects invalid transitions.
- Counter-based plan scheduling triggers when counter exceeds threshold.
- Time-based plan scheduling advances next_due_at correctly.
- Labour cost calculation handles zero hours and null rate.
- Equipment history event types cover all lifecycle events.

### 7.2 Integration Tests (require DATABASE_URL)

- Equipment CRUD with tenant isolation.
- Functional location hierarchy with parent-child relationships.
- Maintenance plan creation and deactivation.
- Notification creation and conversion to work order.
- Work order full lifecycle: create → release → start → complete → post costs.
- Parts issue updates work order total_parts_cost.
- Equipment history records all events in chronological order.
- Tenant isolation across all PM entities.

---

## 8. Coverage

| Row | Description | Test |
|-----|-------------|------|
| PM-COV-01 | Equipment CRUD with tenant isolation | test_equipment_crud_and_isolation |
| PM-COV-02 | Functional location hierarchy | test_functional_location_hierarchy |
| PM-COV-03 | Maintenance plan creation and deactivation | test_maintenance_plan_lifecycle |
| PM-COV-04 | Notification creation and WO conversion | test_notification_to_work_order |
| PM-COV-05 | Work order status transitions | test_work_order_status_transitions |
| PM-COV-06 | Parts issue updates total cost | test_parts_issue_updates_cost |
| PM-COV-07 | Labour cost calculation | test_labour_cost_calculation |
| PM-COV-08 | Equipment history timeline | test_equipment_history |
| PM-COV-09 | Counter reading updates equipment | test_counter_reading |
| PM-COV-10 | Tenant isolation across PM entities | test_pm_tenant_isolation |
## BL4646 M6 coverage additions

- Row 250 Measuring points and counters: `MeasuringPoint`/`CounterReading`; `record_me_point_reading` (monotonic counter) and `estimate_annual_usage` (extrapolates from history, falls back to annual_estimate); schema `pm_measuring_point`, `pm_counter_reading`.
- Row 252 Warranty management: `WarrantyClaim`; `validate_warranty_claim` and `check_warranty_coverage`; schema `pm_warranty_claim`. (Row 249 maintenance plans covered upstream by `is_time_plan_due`.)
