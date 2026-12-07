# BL4592: Dashboards on Reports v1

## Overview

Dashboards compose report results (BL4565) into visual components with filters,
scheduled refresh via the job queue (BL4534), and an optional cross-tenant owner
dashboard for multi-business owners. Every dashboard and component is tenant-scoped
via `tenant_id` and honours RLS.

## Data Model

All tables carry `tenant_id UUID NOT NULL` and are protected by RLS policies that
read `current_setting('app.tenant_id')`.

### `dashboard`

| Column          | Type         | Notes                                          |
|-----------------|--------------|------------------------------------------------|
| id              | UUID PK      | gen_random_uuid()                              |
| tenant_id       | UUID NOT NULL| RLS                                            |
| name            | TEXT NOT NULL|                                                |
| description     | TEXT         | nullable                                       |
| security_mode   | TEXT NOT NULL| 'running_user' or 'fixed_user'                 |
| fixed_user_id   | UUID         | required when security_mode = 'fixed_user'     |
| owner_dashboard | BOOLEAN      | default false; opt-in cross-tenant aggregation |
| layout          | JSONB        | grid positions of components                   |
| created_at      | TIMESTAMPTZ  | default now()                                  |
| updated_at      | TIMESTAMPTZ  | default now()                                  |

### `dashboard_component`

| Column           | Type         | Notes                                         |
|------------------|--------------|-----------------------------------------------|
| id               | UUID PK      | gen_random_uuid()                             |
| tenant_id        | UUID NOT NULL| RLS                                           |
| dashboard_id     | UUID FK      | references dashboard(id) ON DELETE CASCADE    |
| component_type   | TEXT NOT NULL| 'metric', 'chart', 'table', 'gauge'           |
| report_id        | UUID         | nullable; references a saved report definition|
| report_definition| JSONB        | inline ReportDefinition when report_id is null|
| config           | JSONB        | type-specific rendering config                |
| position         | JSONB        | {col, row, w, h} in the dashboard grid        |
| created_at       | TIMESTAMPTZ  | default now()                                 |

### `dashboard_filter`

| Column       | Type         | Notes                                      |
|--------------|--------------|--------------------------------------------|
| id           | UUID PK      | gen_random_uuid()                          |
| tenant_id    | UUID NOT NULL| RLS                                        |
| dashboard_id | UUID FK      | references dashboard(id) ON DELETE CASCADE |
| field        | TEXT NOT NULL| filter field name                          |
| operator     | TEXT NOT NULL| eq, ne, gt, gte, lt, lte, like, in         |
| value        | JSONB        | filter value                               |
| applies_to   | UUID[]       | component ids this filter applies to (empty = all) |

### `dashboard_snapshot`

| Column       | Type         | Notes                                      |
|--------------|--------------|--------------------------------------------|
| id           | UUID PK      | gen_random_uuid()                          |
| tenant_id    | UUID NOT NULL| RLS                                        |
| dashboard_id | UUID FK      | references dashboard(id) ON DELETE CASCADE |
| rendered_at  | TIMESTAMPTZ  | when the snapshot was generated            |
| payload      | JSONB        | serialised component results               |
| email_sent   | BOOLEAN      | default false                              |

## Security Modes

- **running_user** (default): each viewer's own tenant context and permissions
  apply. Components execute reports as the viewing user.
- **fixed_user**: the dashboard executes all reports as a specific user
  (`fixed_user_id`). Used for shared operational dashboards where the data
  scope should not vary by viewer. The fixed user must belong to the same
  tenant.

## Owner Dashboard (Cross-Tenant)

When `owner_dashboard = true`, the dashboard aggregates across all tenants the
viewing user has membership in. Currency values are converted to the owner's
preferred base currency using the exchange rates table. This is opt-in per
dashboard and requires the viewer to have the `owner` role.

## Scheduled Refresh & Email Snapshots

Dashboard refresh is enqueued as a job (kind = `dashboard_refresh`) via the
jobs crate (BL4534). The job payload contains `{dashboard_id, tenant_id}`.
On completion the worker:
1. Executes each component's report definition.
2. Stores the result in `dashboard_snapshot`.
3. If email notification is configured, sends the snapshot as an attachment.

Cron expressions on the job control the refresh schedule.

## Component Types

- **metric**: single aggregate value with optional trend indicator.
- **chart**: bar, line, pie or area chart from a summary/matrix report.
- **table**: paginated tabular report result.
- **gauge**: progress toward a target value (0–100%).

## API Surface

- `GET /dashboards` — list dashboards for current tenant
- `POST /dashboards` — create dashboard
- `GET /dashboards/:id` — get dashboard with components
- `PUT /dashboards/:id` — update dashboard metadata and layout
- `DELETE /dashboards/:id` — delete dashboard
- `POST /dashboards/:id/components` — add component
- `PUT /dashboards/:id/components/:cid` — update component
- `DELETE /dashboards/:id/components/:cid` — remove component
- `POST /dashboards/:id/filters` — add/update filter
- `POST /dashboards/:id/refresh` — enqueue immediate refresh job
- `GET /dashboards/:id/snapshot` — latest snapshot

## Test Plan

- CRUD operations respect tenant isolation.
- Running-user mode returns only the viewer's tenant data.
- Fixed-user mode executes as the specified user.
- Owner dashboard aggregates across tenants with currency conversion.
- Scheduled refresh creates a job and produces a snapshot.
- Each component type renders from a valid ReportDefinition.
## Coverage

| Row | Description | Test |
|-----|-------------|------|
| DASH-COV-01 | Dashboard CRUD with components | test_dashboard_crud |
| DASH-COV-02 | Filter application across components | test_filter_application |
| DASH-COV-03 | Scheduled snapshot generation | test_scheduled_snapshot |
| DASH-COV-04 | Owner dashboard cross-tenant access | test_owner_dashboard_access |

## BL4680 Coverage (Analytics M5)

Added pure business-logic layer over the existing dashboard models:

- Row 109 Embedded analytics: `EmbedToken` / `EmbedPayload` (account vs tenant scope, allowed filters, expiry) + `build_embed_payload()` validating scope, allowed filters and token expiry.
- Row 322 SAC stories: `Story` / `StoryPage` / `StoryWidget` (data bindings) + `validate_story()` enforcing non-empty names, known widget kinds, component bindings for data widgets and unique widget ids.

Tests (unit, no DB): `bl4680_embed_payload_builds_with_allowed_filters`, `bl4680_embed_payload_rejects_disallowed_filter_and_expired_token`, `bl4680_embed_payload_rejects_empty_token_wrong_dashboard_account_scope`, `bl4680_embed_payload_defaults_theme_and_tenant_scope_needs_no_account`, `bl4680_story_validates_a_well_formed_story`, `bl4680_story_rejects_empty_name_and_no_pages`, `bl4680_story_data_widget_must_bind_a_component`, `bl4680_story_rejects_unknown_kind_empty_text_and_duplicate_ids`.
