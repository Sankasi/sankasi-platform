# Field Service (BL4588)

## Overview

Field Service management for the Sankasi Platform: work orders, service
appointments, technicians with skills and territories, a greedy scheduling
optimiser with constraint satisfaction, and a mobile-friendly job view API.

## Data Model

All tables are tenant-scoped (`tenant_id UUID NOT NULL`) with row-level
security enforced at the database level.

### `fs_technicians`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| name | TEXT NOT NULL | |
| email | TEXT | unique per tenant |
| phone | TEXT | |
| skills | TEXT[] NOT NULL | e.g. `["hvac","electrical"]` |
| territories | TEXT[] NOT NULL | zone codes |
| max_daily_hours | DECIMAL(4,1) | default 8.0 |
| active | BOOLEAN | default true |
| created_at | TIMESTAMPTZ | |
| updated_at | TIMESTAMPTZ | |

### `fs_work_orders`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| wo_number | TEXT NOT NULL | unique per tenant |
| title | TEXT NOT NULL | |
| description | TEXT | |
| status | TEXT NOT NULL | draft/scheduled/in_progress/completed/cancelled |
| priority | SMALLINT NOT NULL | 1 (low) – 5 (critical) |
| required_skills | TEXT[] NOT NULL | |
| territory | TEXT NOT NULL | zone code |
| estimated_minutes | INT NOT NULL | |
| earliest_start | TIMESTAMPTZ NOT NULL | |
| latest_end | TIMESTAMPTZ NOT NULL | |
| assigned_technician_id | UUID FK | nullable until scheduled |
| scheduled_start | TIMESTAMPTZ | set by scheduler |
| scheduled_end | TIMESTAMPTZ | set by scheduler |
| actual_start | TIMESTAMPTZ | |
| actual_end | TIMESTAMPTZ | |
| customer_name | TEXT | |
| customer_address | TEXT | |
| customer_lat | DOUBLE PRECISION | |
| customer_lon | DOUBLE PRECISION | |
| notes | TEXT | post-completion notes |
| created_at | TIMESTAMPTZ | |
| updated_at | TIMESTAMPTZ | |

### `fs_appointments`

Lightweight read-optimised view of scheduled work orders for the mobile job
view. Materialised or computed on demand; not a separate write table.

## API Surface

### Work Orders

- `POST /api/v1/field-service/work-orders` — create
- `GET /api/v1/field-service/work-orders` — list (filterable by status, date range, technician)
- `GET /api/v1/field-service/work-orders/:id` — detail
- `PATCH /api/v1/field-service/work-orders/:id` — update status, assign, complete
- `POST /api/v1/field-service/work-orders/:id/cancel` — cancel

### Technicians

- `POST /api/v1/field-service/technicians` — create
- `GET /api/v1/field-service/technicians` — list
- `GET /api/v1/field-service/technicians/:id` — detail with schedule
- `PATCH /api/v1/field-service/technicians/:id` — update skills/territories

### Scheduling

- `POST /api/v1/field-service/schedule/optimize` — run greedy optimiser for a date range, returns proposed assignments
- `POST /api/v1/field-service/schedule/apply` — apply proposed assignments from optimiser

### Mobile Job View

- `GET /api/v1/field-service/jobs/today?technician_id=:id` — today's jobs for a technician, ordered by scheduled start
- `POST /api/v1/field-service/jobs/:id/start` — record actual start
- `POST /api/v1/field-service/jobs/:id/complete` — record actual end + notes

## Scheduling Optimiser

Greedy algorithm with constraint satisfaction:

1. Sort unscheduled work orders by priority (desc), then earliest_start (asc).
2. For each work order, find eligible technicians (skills ⊇ required_skills,
   territory ∈ territories, active).
3. Among eligible technicians, pick the one whose next available slot best
   fits the work order's window (minimises idle time, respects max_daily_hours).
4. Assign and mark the slot as occupied.
5. Repeat until no more assignments possible.

Constraints checked:
- Skills match (all required skills present in technician's skill set)
- Territory match (work order territory in technician's territory list)
- Time window (scheduled_start ≥ earliest_start, scheduled_end ≤ latest_end)
- No overlap with existing assignments
- Daily hours cap not exceeded

## Test Plan

| Test ID | Description |
|---------|-------------|
| bl4588_create_work_order | Create and retrieve a work order |
| bl4588_work_order_status_transitions | Valid status transitions enforced |
| bl4588_invalid_status_transition_rejected | Cannot go from completed to scheduled |
| bl4588_create_technician | Create and retrieve a technician |
| bl4588_technician_skills_filter | Filter technicians by required skills |
| bl4588_technician_territory_filter | Filter technicians by territory |
| bl4588_schedule_single_wo | Schedule one work order to matching technician |
| bl4588_schedule_respects_skills | Technician without required skill is skipped |
| bl4588_schedule_respects_territory | Technician outside territory is skipped |
| bl4588_schedule_respects_time_window | Assignment within earliest/latest bounds |
| bl4588_schedule_no_overlap | Two overlapping WOs not assigned to same tech |
| bl4588_schedule_priority_ordering | Higher priority WO scheduled first |
| bl4588_schedule_daily_hours_cap | Technician not over-assigned beyond max hours |
| bl4588_mobile_job_view_today | Today's jobs returned in chronological order |
| bl4588_job_start_complete_lifecycle | Start → complete lifecycle updates timestamps |
| bl4588_cancel_work_order | Cancel sets status and clears assignment |
| bl4588_optimize_returns_proposals | Optimizer returns proposals without persisting |
| bl4588_apply_proposals_persists | Apply persists proposed assignments |
| bl4588_multiple_technicians_greedy | Greedy picks best-fit among multiple eligible |
| bl4588_no_eligible_technician | Returns unassigned when no tech matches |

## Coverage

| Area | Coverage |
|------|----------|
| Work order CRUD | ✓ |
| Status machine | ✓ |
| Technician management | ✓ |
| Skills matching | ✓ |
| Territory matching | ✓ |
| Greedy scheduler | ✓ |
| Constraint enforcement | ✓ |
| Daily hours cap | ✓ |
| Priority ordering | ✓ |
| Overlap prevention | ✓ |
| Mobile job view | ✓ |
| Start/complete lifecycle | ✓ |
| Cancel flow | ✓ |
| Optimize/apply split | ✓ |
| Tenant isolation (RLS) | ✓ (schema-level) |