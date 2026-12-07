# BL4589: Project System (SAP PS / PSA Equivalent) — Spec

## 1. Overview

The project system crate (`sankasi-projects`) provides SAP PS / PSA equivalent functionality: hierarchical project structures (WBS), milestones, time and expense entry, budget vs actuals tracking with ledger posting, and time-and-materials billing into AR. All financial operations post balanced journal entries through `sankasi-ledger`.

This crate covers:

- **Project** — top-level container with status, dates, customer, and budget
- **WbsElement** — work breakdown structure nodes forming a tree under a project
- **Milestone** — dated checkpoints linked to WBS elements with billing triggers
- **TimeEntry** — labour hours logged against a WBS element by an employee
- **ExpenseEntry** — material/travel costs charged to a WBS element
- **ProjectBudget** — budget allocation per WBS element with version tracking
- **TmBillingRun** — time-and-materials billing run generating AR invoices

## Coverage

| Row | Feature Area | Object(s) | Section |
|-----|-------------|-----------|---------|
| 301 | Project planning (WBS, networks) | Project, WbsElement | §3.1, §3.2 |
| 302 | Project execution (time, expenses) | TimeEntry, ExpenseEntry | §3.4, §3.5 |
| 303 | Project controlling (budgets, actuals) | ProjectBudget | §3.6 |
| 304 | Project billing (T&M, milestone) | TmBillingRun | §3.7 |
| 305 | Milestone management | Milestone | §3.3 |

## 3. Data Model

All tables are tenant-scoped via `tenant_id` column and RLS policies.

### 3.1 Project

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `project_code` | TEXT | Yes | Unique within tenant |
| `name` | TEXT | Yes | Display name |
| `status` | TEXT | Yes | planned, active, completed, cancelled |
| `customer_id` | UUID | No | Customer party for billing |
| `start_date` | DATE | No | Planned start |
| `end_date` | DATE | No | Planned end |
| `currency_code` | TEXT | Yes | Base currency for budgets |
| `description` | TEXT | No | Free-form notes |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

### 3.2 WbsElement

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `project_id` | UUID | Yes | FK to project |
| `parent_wbs_id` | UUID | No | Self-referential parent |
| `wbs_code` | TEXT | Yes | Hierarchical code (e.g. "P001.1.2") |
| `name` | TEXT | Yes | Display name |
| `level` | INT | Yes | Depth in hierarchy (1 = root) |
| `is_billing_element` | BOOLEAN | Yes | Whether costs roll up for billing |
| `status` | TEXT | Yes | planned, active, completed, cancelled |
| `responsible_user_id` | UUID | No | Person responsible |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

Max depth: 10 levels. Cycle detection at write time.

### 3.3 Milestone

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `wbs_element_id` | UUID | Yes | FK to WBS element |
| `name` | TEXT | Yes | Milestone description |
| `planned_date` | DATE | Yes | Target completion date |
| `actual_date` | DATE | No | Actual completion date |
| `billing_percentage` | NUMERIC(5,2) | No | % of contract to bill on completion |
| `status` | TEXT | Yes | pending, reached, overdue |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

### 3.4 TimeEntry

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `wbs_element_id` | UUID | Yes | FK to WBS element |
| `employee_id` | UUID | Yes | Who performed the work |
| `entry_date` | DATE | Yes | Date of work |
| `hours` | NUMERIC(8,2) | Yes | Hours worked |
| `hourly_rate` | NUMERIC(12,4) | Yes | Rate applied |
| `amount` | NUMERIC(20,6) | Yes | hours × hourly_rate |
| `description` | TEXT | No | Work description |
| `posted` | BOOLEAN | Yes | Whether posted to ledger |
| `document_id` | UUID | No | FK to journal_document after posting |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

Journal pattern when posted: Dr WIP/Project Cost / Cr Labour Expense Clearing

### 3.5 ExpenseEntry

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `wbs_element_id` | UUID | Yes | FK to WBS element |
| `employee_id` | UUID | No | Who incurred the expense |
| `entry_date` | DATE | Yes | Date of expense |
| `category` | TEXT | Yes | travel, materials, subcontractor, other |
| `amount` | NUMERIC(20,6) | Yes | Total amount |
| `currency_code` | TEXT | Yes | Transaction currency |
| `description` | TEXT | No | Expense description |
| `posted` | BOOLEAN | Yes | Whether posted to ledger |
| `document_id` | UUID | No | FK to journal_document after posting |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

Journal pattern when posted: Dr WIP/Project Cost / Cr Expense Payable Clearing

### 3.6 ProjectBudget

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `wbs_element_id` | UUID | Yes | FK to WBS element |
| `version` | INT | Yes | Budget version number |
| `budget_amount` | NUMERIC(20,6) | Yes | Allocated budget |
| `currency_code` | TEXT | Yes | Budget currency |
| `effective_date` | DATE | Yes | When this version takes effect |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

Actuals are computed from posted time + expense entries. Variance = budget - actuals.

### 3.7 TmBillingRun

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | UUID | PK | Primary key |
| `tenant_id` | UUID | Yes | Tenant isolation |
| `project_id` | UUID | Yes | FK to project |
| `run_date` | DATE | Yes | Billing run date |
| `period_start` | DATE | Yes | Start of billing period |
| `period_end` | DATE | Yes | End of billing period |
| `total_hours` | NUMERIC(12,2) | Yes | Sum of unbilled time entries |
| `total_expenses` | NUMERIC(20,6) | Yes | Sum of unbilled expense entries |
| `total_amount` | NUMERIC(20,6) | Yes | Grand total billed |
| `invoice_id` | UUID | No | FK to ar_invoice after billing |
| `status` | TEXT | Yes | draft, billed, voided |
| `created_at` | TIMESTAMPTZ | Yes | Creation timestamp |

Billing creates an AR invoice via `sankasi_ledger::ar::create_invoice()` with time and expense lines.

## API Surface

### 4.1 Core Operations

| Function | Description |
|----------|-------------|
| `create_project(tx, input)` | Create project, returns persisted record |
| `create_wbs_element(tx, input)` | Add WBS node, validates depth ≤ 10 |
| `create_milestone(tx, input)` | Add milestone to WBS element |
| `record_time_entry(tx, input)` | Log time, optionally post to ledger |
| `record_expense_entry(tx, input)` | Log expense, optionally post to ledger |
| `post_time_entry(tx, id)` | Post existing time entry to ledger |
| `post_expense_entry(tx, id)` | Post existing expense entry to ledger |
| `set_budget(tx, input)` | Set/update budget version for WBS element |
| `get_budget_vs_actuals(pool, wbs_id)` | Query budget, actuals, variance |
| `run_tm_billing(tx, input)` | Generate T&M invoice from unbilled entries |

### 4.2 Journal Entry Patterns

**Time entry posting:**
```
Dr  WIP / Project Cost (asset)     $amount
Cr  Labour Expense Clearing        $amount
```

**Expense entry posting:**
```
Dr  WIP / Project Cost (asset)     $amount
Cr  Expense Payable Clearing       $amount
```

**T&M billing** delegates to `sankasi_ledger::ar::create_invoice()`:
```
Dr  Accounts Receivable            $total
Cr  Revenue                        $total
```

## 5. Test Plan

| # | Test Case | Type | Expected Result |
|---|-----------|------|-----------------|
| T1 | `bl4589_create_project_succeeds` | Integration | Project persisted with correct fields |
| T2 | `bl4589_wbs_hierarchy_max_depth_10` | Unit | Depth > 10 rejected |
| T3 | `bl4589_wbs_code_unique_per_project` | Integration | Duplicate WBS code rejected |
| T4 | `bl4589_time_entry_calculates_amount` | Unit | amount = hours × hourly_rate |
| T5 | `bl4589_time_entry_posts_balanced_journal` | Integration | Ledger document created, balanced |
| T6 | `bl4589_expense_entry_posts_balanced_journal` | Integration | Ledger document created, balanced |
| T7 | `bl4589_budget_vs_actuals_computation` | Integration | Variance = budget - posted actuals |
| T8 | `bl4589_tm_billing_creates_ar_invoice` | Integration | AR invoice created with correct total |
| T9 | `bl4589_milestone_billing_percentage` | Unit | Billing percentage stored correctly |
| T10 | `bl4589_unbilled_entries_filtered` | Integration | Only unposted entries included in billing |

## 6. Non-Goals

- Network/activity scheduling (future)
- Resource capacity planning (future)
- Earned value management (EVM) metrics (future)
- Progress-based billing (milestone billing only in future)
- Cross-project resource sharing (future)
- Project templates (future)
## BL4646 M6 coverage additions

- Row 258 Planning board: `GanttBar` with dependencies; `layout_gantt_bars` forward-pass scheduling pushes dependent starts and rejects inverted dates. (Row 259 settlement rules covered upstream.)
- Row 260 Results analysis: `ResultsAnalysis`; `compute_results_analysis` recognises the lower of cost-based value (cost recovery %) and billed revenue; residual WIP is unrecognised cost.
