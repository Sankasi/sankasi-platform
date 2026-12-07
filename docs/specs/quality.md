# Quality Management Spec (BL4596)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP
**Covers:** SAP QM equivalent — inspection plans, inspection lots on goods receipt and production, results recording, usage decisions that release or block stock in inventory, and quality notifications.

---

## 1. Scope and non-goals

This spec defines the **quality management** subsystem that enforces quality inspections at goods receipt and production completion, records inspection results against predefined plans, makes usage decisions that release or block stock in inventory (`sankasi-inventory`), and tracks quality notifications for non-conformances.

**In scope:** inspection plans (characteristics, sampling procedures, tolerances), inspection lots (triggered by goods receipt or production order completion), results recording (quantitative and qualitative), usage decisions (release, block, scrap, rework), quality notifications (complaints, defects, corrective actions), integration with inventory stock status.

**Out of scope:** calibration management, audit management, supplier evaluation scoring, certificate of analysis generation, statistical process control (SPC) charts. These reference quality tables but have their own specs.

---

## 2. Data Model

### 2.1 Inspection Plan

A reusable template defining what to inspect, how, and what constitutes pass/fail.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `plan_code` | text | Unique within tenant; human-readable identifier |
| `name` | text | Descriptive name |
| `item_id` | uuid? | FK → item; if set, plan applies only to this item |
| `inspection_type` | enum | `goods_receipt`, `production`, `in_process`, `final` |
| `sampling_procedure` | enum | `fixed`, `percentage`, `aql`; determines lot sample size |
| `sample_size` | integer | For fixed sampling; ignored when procedure is percentage/aql |
| `sample_percent` | numeric(5,2) | For percentage sampling |
| `is_active` | bool | Inactive plans cannot be assigned to new lots |
| `version` | integer | Plan version for audit trail |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 Inspection Characteristic

One measurable attribute within an inspection plan.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `plan_id` | uuid | FK → inspection_plan |
| `sequence` | integer | Display and execution order within the plan |
| `name` | text | e.g. "Tensile Strength", "Color Match" |
| `characteristic_type` | enum | `quantitative`, `qualitative`, `attribute` |
| `uom` | text? | Unit of measure for quantitative characteristics |
| `lower_limit` | numeric(18,6)? | Minimum acceptable value (quantitative) |
| `upper_limit` | numeric(18,6)? | Maximum acceptable value (quantitative) |
| `target_value` | numeric(18,6)? | Nominal/target value |
| `acceptable_values` | jsonb? | Array of acceptable strings for qualitative/attribute |
| `is_critical` | bool | Critical characteristics fail the entire lot on any defect |
| `required` | bool | Must be recorded before usage decision |

### 2.3 Inspection Lot

One instance of an inspection triggered by a business event.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `lot_number` | text | Unique within tenant; auto-generated sequential |
| `plan_id` | uuid | FK → inspection_plan |
| `trigger_type` | enum | `goods_receipt`, `production_order`, `manual` |
| `trigger_reference_id` | uuid? | FK to purchase_order_line or production_order |
| `item_id` | uuid | FK → item being inspected |
| `warehouse_id` | uuid? | FK → warehouse where stock is held pending decision |
| `lot_quantity` | numeric(18,6) | Total quantity in the lot |
| `sample_quantity` | numeric(18,6) | Quantity sampled for inspection |
| `status` | enum | `created`, `in_progress`, `results_recorded`, `decided`, `cancelled` |
| `inspector_id` | uuid? | FK → user who performed the inspection |
| `created_at` | timestamptz | |
| `completed_at` | timestamptz? | When usage decision was made |

### 2.4 Inspection Result

Recorded measurement or observation for one characteristic on one lot.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `lot_id` | uuid | FK → inspection_lot |
| `characteristic_id` | uuid | FK → inspection_characteristic |
| `measured_value` | numeric(18,6)? | For quantitative characteristics |
| `qualitative_value` | text? | For qualitative/attribute characteristics |
| `defect_count` | integer | Number of defective units found in sample |
| `is_conforming` | bool | Computed: within limits or matches acceptable values |
| `recorded_by` | uuid | FK → user |
| `recorded_at` | timestamptz | |
| `notes` | text? | Free-text observations |

### 2.5 Usage Decision

The disposition decision that releases or blocks stock.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `lot_id` | uuid | FK → inspection_lot; unique per lot |
| `decision` | enum | `release`, `block`, `scrap`, `rework`, `conditional_release` |
| `released_quantity` | numeric(18,6) | Quantity released to unrestricted stock |
| `blocked_quantity` | numeric(18,6) | Quantity moved to blocked/QA stock |
| `scrapped_quantity` | numeric(18,6) | Quantity written off |
| `decided_by` | uuid | FK → user |
| `decided_at` | timestamptz | |
| `reason` | text? | Justification for the decision |
| `inventory_movement_id` | uuid? | FK → inventory movement created by this decision |

### 2.6 Quality Notification

A non-conformance report linked to a lot, item, or supplier.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `notification_number` | text | Unique within tenant |
| `notification_type` | enum | `complaint`, `defect`, `corrective_action`, `preventive_action` |
| `lot_id` | uuid? | FK → inspection_lot; optional link |
| `item_id` | uuid? | FK → item |
| `supplier_id` | uuid? | FK → supplier (from purchasing) |
| `severity` | enum | `minor`, `major`, `critical` |
| `status` | enum | `open`, `in_progress`, `resolved`, `closed` |
| `description` | text | What went wrong |
| `root_cause` | text? | Analysis result |
| `corrective_action` | text? | What was done to fix/prevent recurrence |
| `assigned_to` | uuid? | FK → user responsible for resolution |
| `due_date` | date? | Target resolution date |
| `created_at` | timestamptz | |
| `resolved_at` | timestamptz? | |

---

## 3. Row-Level Security

All tables include `tenant_id` and enforce RLS via `sankasi-core` policies. Every query filters by the authenticated user's tenant. Cross-tenant access is impossible at the database level.

```sql
ALTER TABLE quality_inspection_plans ENABLE ROW LEVEL SECURITY;
CREATE POLICY quality_plans_tenant_isolation ON quality_inspection_plans
    USING (tenant_id = current_setting('app.tenant_id')::uuid);
-- Same pattern for all quality tables.
```

---

## API Surface

### 4.1 Inspection Plans

- `POST /api/v1/quality/plans` — create a plan with characteristics
- `GET /api/v1/quality/plans` — list plans (filterable by item_id, inspection_type)
- `GET /api/v1/quality/plans/:id` — get plan with characteristics
- `PUT /api/v1/quality/plans/:id` — update plan (creates new version)
- `DELETE /api/v1/quality/plans/:id` — deactivate plan (soft delete)

### 4.2 Inspection Lots

- `POST /api/v1/quality/lots` — create lot manually or via trigger
- `GET /api/v1/quality/lots` — list lots (filterable by status, item_id, trigger_type)
- `GET /api/v1/quality/lots/:id` — get lot with results
- `POST /api/v1/quality/lots/:id/results` — record results for one or more characteristics
- `POST /api/v1/quality/lots/:id/decision` — make usage decision (creates inventory movement)

### 4.3 Quality Notifications

- `POST /api/v1/quality/notifications` — create notification
- `GET /api/v1/quality/notifications` — list (filterable by type, status, severity)
- `PUT /api/v1/quality/notifications/:id` — update (add root cause, corrective action)
- `POST /api/v1/quality/notifications/:id/resolve` — mark resolved

---

## 5. Business Logic

### 5.1 Lot Creation on Goods Receipt

When `sankasi-inventory` records a goods receipt movement, it checks for an active inspection plan matching the item and `inspection_type = 'goods_receipt'`. If found, it creates an inspection lot with status `created` and moves the received quantity to QA-blocked stock. The stock remains blocked until a usage decision is made.

### 5.2 Lot Creation on Production Completion

When `sankasi-manufacturing` completes a production order, it checks for an active plan with `inspection_type = 'production'`. If found, it creates a lot and holds the finished goods in QA status.

### 5.3 Results Validation

Recording results validates:
- All required characteristics must be recorded before a usage decision can be made.
- Quantitative values are checked against lower/upper limits.
- Qualitative values are checked against acceptable_values array.
- Critical characteristics that fail immediately mark the lot as non-conforming.

### 5.4 Usage Decision → Inventory Movement

A usage decision creates an `sankasi-inventory` stock movement:
- `release`: moves quantity from QA-blocked to unrestricted stock.
- `block`: keeps quantity in blocked stock (no movement needed).
- `scrap`: issues quantity from QA-blocked stock with reason "scrap".
- `rework`: transfers quantity to a rework location or production order.
- `conditional_release`: releases with a linked quality notification.

### 5.5 Auto-Lot Numbering

Lot numbers are generated as `QL-{YYYYMMDD}-{sequence}` within each tenant, using a sequence table to guarantee uniqueness under concurrent inserts.

---

## 6. Integration Points

| System | Direction | Purpose |
|--------|-----------|---------|
| `sankasi-inventory` | bidirectional | Lot creation on receipt; stock movements on decision |
| `sankasi-manufacturing` | inbound | Lot creation on production completion |
| `sankasi-purchasing` | inbound | Supplier reference on notifications |
| `sankasi-ledger` | outbound | Scrap write-off posts to ledger via inventory |
| `sankasi-audit` | outbound | All decisions and results logged to audit trail |

---

## Test Plan

### 7.1 Unit Tests

- Plan creation with characteristics validates sequence ordering and limit consistency.
- Results recording validates against characteristic limits and acceptable values.
- Usage decision rejects incomplete lots (missing required characteristics).
- Lot number generation is unique under concurrent creation.
- Critical characteristic failure marks lot non-conforming regardless of other results.

### 7.2 Integration Tests

- Goods receipt with matching plan creates lot and blocks stock.
- Usage decision `release` creates inventory movement and unblocks stock.
- Usage decision `scrap` creates issue movement and posts to ledger.
- Quality notification links to lot and updates lot status.
- Inactive plan is not selected for automatic lot creation.

## Coverage

| Row | Description | Test |
|-----|-------------|------|
| QM-COV-01 | Plan with quantitative characteristics saves and retrieves correctly | `test_plan_crud_quantitative` |
| QM-COV-02 | Plan with qualitative characteristics saves and retrieves correctly | `test_plan_crud_qualitative` |
| QM-COV-03 | Lot creation on goods receipt blocks stock | `test_gr_creates_lot_blocks_stock` |
| QM-COV-04 | Results recording validates limits | `test_results_validation_limits` |
| QM-COV-05 | Usage decision release creates inventory movement | `test_decision_release_movement` |
| QM-COV-06 | Usage decision scrap posts to ledger | `test_decision_scrap_ledger` |
| QM-COV-07 | Critical failure marks lot non-conforming | `test_critical_failure_nonconforming` |
| QM-COV-08 | Notification creation and resolution lifecycle | `test_notification_lifecycle` |
| QM-COV-09 | Inactive plan excluded from auto-lot creation | `test_inactive_plan_excluded` |
| QM-COV-10 | Concurrent lot numbering produces unique numbers | `test_concurrent_lot_numbers` |

---

## 8. Non-functional Requirements

- All writes are idempotent where possible (lot creation uses trigger_reference_id dedup).
- Results recording is append-only; corrections create new result rows with supersession.
- Usage decisions are immutable once made; corrections require a new lot.
- Audit trail captures every state transition via `sankasi-audit`.
- RLS enforced at database level; no application-level bypass.