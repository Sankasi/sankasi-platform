# BL4578: HCM Core — Spec

## 1. Overview

The HCM core crate (`sankasi-hr`) defines the foundational human-capital-management objects as metadata on the platform object engine. These are **not** hand-written tables — they are registered via `create_object` / `add_field` so that all record CRUD, RLS, hybrid storage and overflow routing come from the engine itself.

This crate covers:

- **Employee** — a party role linking a person to employment records
- **Position** — a job slot within a department (title, grade, compensation band)
- **Department** — organisational unit with optional parent hierarchy
- **EmploymentHistory** — immutable audit trail of hire, transfer, promotion, termination events
- **LeaveType** — configurable leave categories (annual, sick, parental, etc.)
- **LeaveBalance** — per-employee accrual tracking by leave type and period
- **HolidayCalendar** — country-pack-specific public holidays

## Coverage

| Row | Feature Area | Object(s) | Section |
|-----|-------------|-----------|---------|
| 285 | Organizational management (org units, positions) | Department, Position | §3.3, §3.4 |
| 286 | Personnel administration (hire, transfer, terminate) | Employee, EmploymentHistory | §3.1, §3.5 |
| 297 | Employee central (core HRIS, self-service) | All objects | §3 |
| 73 | Employee portal (HR, onboarding) | Employee, LeaveBalance | §3.1, §3.7 |

Rows 287–296 (payroll, time mgmt, benefits, recruitment, learning, performance, compensation, succession, workforce planning, people analytics) are out of scope for this milestone; they build on these foundations.

## 3. Data Model

All objects are tenant-scoped via the object engine's RLS. Fields use standard types: text, lookup, date, datetime, number, currency, picklist, checkbox, textarea.

### 3.1 Employee

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `party_id` | lookup(party) | Yes | Links to the core party record |
| `employee_number` | text | Yes | Tenant-unique employee identifier |
| `first_name` | text | Yes | Given name |
| `last_name` | text | Yes | Family name |
| `email` | email | No | Work email address |
| `phone` | phone | No | Work phone number |
| `department_id` | lookup(department) | No | Current department assignment |
| `position_id` | lookup(position) | No | Current position assignment |
| `manager_id` | lookup(employee) | No | Direct manager (self-referential) |
| `hire_date` | date | Yes | Date employment began |
| `termination_date` | date | No | Date employment ended (null = active) |
| `employment_status` | picklist | Yes | active, terminated, suspended, on_leave |
| `job_title` | text | No | Display title (may differ from position) |
| `work_location` | text | No | Office or remote location descriptor |
| `owner_id` | lookup(user) | No | HR representative responsible |
| `description` | textarea | No | Free-form notes |

Duplicate rule: `(tenant_id, employee_number)` must be unique.

### 3.2 Position

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Position title (e.g. "Senior Engineer") |
| `department_id` | lookup(department) | Yes | Department this position belongs to |
| `grade` | text | No | Compensation grade or level |
| `compensation_band_min` | currency | No | Minimum salary for this band |
| `compensation_band_max` | currency | No | Maximum salary for this band |
| `is_active` | checkbox | No | Whether position is open for assignment |
| `description` | textarea | No | Role description and responsibilities |

### 3.3 Department

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Department name |
| `parent_department_id` | lookup(department) | No | Parent unit for org chart hierarchy |
| `department_code` | text | No | Short code (e.g. "ENG", "HR") |
| `manager_id` | lookup(employee) | No | Department head |
| `is_active` | checkbox | No | Whether department is operational |
| `description` | textarea | No | Purpose and scope |

Org chart traversal: recursive CTE on `parent_department_id`. Cycle detection at write time prevents circular references.

### 3.4 EmploymentHistory

Immutable append-only record of employment state changes.

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `employee_id` | lookup(employee) | Yes | The employee affected |
| `event_type` | picklist | Yes | hired, transferred, promoted, demoted, terminated, reinstated, leave_start, leave_end |
| `effective_date` | date | Yes | When the change took effect |
| `from_department_id` | lookup(department) | No | Previous department (for transfers) |
| `to_department_id` | lookup(department) | No | New department (for transfers) |
| `from_position_id` | lookup(position) | No | Previous position |
| `to_position_id` | lookup(position) | No | New position |
| `reason` | text | No | Human-readable reason |
| `changed_by` | lookup(user) | No | User who recorded the event |
| `notes` | textarea | No | Additional context |

### 3.5 LeaveType

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Display name (e.g. "Annual Leave") |
| `code` | text | Yes | Machine-readable code (e.g. "ANNUAL") |
| `default_annual_days` | number | No | Default annual entitlement in days |
| `accrual_method` | picklist | No | monthly, quarterly, annually, none |
| `carry_over_allowed` | checkbox | No | Whether unused days carry to next period |
| `max_carry_over_days` | number | No | Cap on carried-over days |
| `requires_approval` | checkbox | No | Whether requests need manager approval |
| `is_paid` | checkbox | No | Whether leave is paid |
| `country_pack` | text | No | Country pack this type applies to (null = all) |
| `description` | textarea | No | Policy details |

### 3.6 LeaveBalance

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `employee_id` | lookup(employee) | Yes | Employee whose balance this tracks |
| `leave_type_id` | lookup(leave_type) | Yes | Which leave category |
| `period_start` | date | Yes | Start of the accrual period |
| `period_end` | date | Yes | End of the accrual period |
| `entitled_days` | number | Yes | Total days entitled for this period |
| `used_days` | number | No | Days already taken |
| `pending_days` | number | No | Days requested but not yet approved |
| `carried_over_days` | number | No | Days carried from previous period |

Computed field: `available_days = entitled_days + carried_over_days - used_days - pending_days` (formula field).

### 3.7 HolidayCalendar

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Calendar name (e.g. "US Federal Holidays 2026") |
| `country_pack` | text | Yes | Country pack code (e.g. "us", "in") |
| `year` | number | Yes | Calendar year |
| `holidays_json` | textarea | Yes | JSON array of `{date, name, half_day}` entries |
| `is_active` | checkbox | No | Whether this calendar is in use |

Example `holidays_json`:
```json
[
  {"date": "2026-01-01", "name": "New Year's Day", "half_day": false},
  {"date": "2026-07-04", "name": "Independence Day", "half_day": false},
  {"date": "2026-11-26", "name": "Thanksgiving", "half_day": false}
]
```

## API Surface

The org chart is derived from Department and Employee relationships. Two read-only endpoints:

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/hr/org-chart/departments` | Tree of departments rooted at top-level units |
| GET | `/api/v1/hr/org-chart/employees?department_id=X` | Reporting tree under a department head |

Both return nested JSON trees. Depth is capped at 20 levels to prevent runaway recursion.

## 5. Country Pack Integration

Holiday calendars are seeded per country pack. The `HrSeedConfig` trait allows packs to provide default leave types and holiday calendars:

```rust
pub trait HrSeedConfig {
    fn default_leave_types(&self) -> Vec<LeaveTypeInput>;
    fn holiday_calendar(&self, year: i32) -> Option<HolidayCalendarInput>;
}
```

The US pack provides federal holidays and standard leave types (annual, sick, FMLA). The India pack provides statutory holidays and leave types (casual, sick, earned, maternity/paternity per Factories Act).

## 6. Test Plan

| # | Test Case | Type | Expected Result |
|---|-----------|------|-----------------|
| T1 | `bl4578_employee_required_fields` | Unit | name, party_id, employee_number, hire_date, status present and required |
| T2 | `bl4578_employee_has_manager_lookup` | Unit | Self-referential manager_id lookup exists |
| T3 | `bl4578_position_links_to_department` | Unit | department_id lookup required on position |
| T4 | `bl4578_department_parent_hierarchy` | Unit | parent_department_id self-lookup exists |
| T5 | `bl4578_employment_history_event_types` | Unit | All 8 event_type picklist values present |
| T6 | `bl4578_employment_history_immutable_fields` | Unit | employee_id, event_type, effective_date required |
| T7 | `bl4578_leave_type_accrual_methods` | Unit | monthly, quarterly, annually, none in picklist |
| T8 | `bl4578_leave_balance_computed_available` | Unit | available_days formula field exists |
| T9 | `bl4578_holiday_calendar_json_structure` | Unit | holidays_json field exists with correct type |
| T10 | `bl4578_no_duplicate_field_api_names` | Unit | All field api_names unique within each object |
| T11 | `bl4578_standard_object_names_returns_all` | Unit | 7 objects registered |
| T12 | `bl4578_duplicate_rules_valid` | Unit | Duplicate rules reference valid fields |
| T13 | `bl4578_seed_is_idempotent` | Integration | Calling seed twice succeeds without error |
| T14 | `bl4578_org_chart_depth_limit` | Unit | Depth > 20 rejected |
| T15 | `bl4578_leave_balance_period_validation` | Unit | period_end >= period_start enforced |

## 7. Non-Goals

- Payroll calculation (BL4579+)
- Time and attendance tracking (BL4580+)
- Benefits enrollment (future)
- Recruitment pipeline (future)
- Performance reviews (future)
- Real-time org chart visualisation (UI layer concern)