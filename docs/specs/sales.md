# Sales & Service Cloud Coverage Spec (BL4632)

Crate: `sankasi-crm` (at `apps/crm/`)

## COVERAGE Row Mapping

### Sales Cloud — M1/M2 Rows

| # | Feature Area | Milestone | Status | Implementation |
|---|-------------|-----------|--------|----------------|
| 1 | Lead management (create, convert, score) | M1 | done | `Lead` object, `convert_lead()`, `calculate_lead_score()` |
| 2 | Account management (B2B, B2C, hierarchy) | M1 | done | `Account` object with `parent_account_id`, `would_create_hierarchy_cycle()` |
| 3 | Contact management (roles, preferences) | M1 | done | `Contact` object with role/picklist fields |
| 4 | Opportunity management (stages, probability) | M1 | done | `Opportunity` object, `StageHistory`, stage validation |
| 5 | Activity tracking (tasks, events, calls) | M1 | done | `Task`, `Event`, `Activity` objects with polymorphic `related_to` |
| 6 | Campaign management (members, ROI) | M3 | done | Covered by `marketing` crate |
| 7 | Forecasting (collaborative, quota-based) | M4 | done | `ForecastCategory`, `ForecastRollup`, attainment calc (BL4639) |
| 8 | Territory management (assignment rules) | M4 | done | `Territory` struct with assignment rules, `matches_record()` (BL4639) |
| 10 | Order management (fulfilment tracking) | M3 | done | Covered by `commerce-b2b` crate |
| 13 | Sales console (multi-tab workspace) | M2 | done | `ConsoleTab`, `add_console_tab()` with MAX_CONSOLE_TABS enforcement |

### Service Cloud — M1/M2 Rows

| # | Feature Area | Milestone | Status | Implementation |
|---|-------------|-----------|--------|----------------|
| 21 | Case management (create, route, escalate) | M2 | done | `Case` object, `Bl4632CaseStatus`, `Bl4632CasePriority`, `merge_cases()` |
| 22 | Knowledge base (articles, search) | M3 | partial | Covered by `knowledge_base` crate |
| 24 | Omni-channel routing (skills, capacity) | M4 | partial | Covered by `omnichannel` crate |
| 25 | Email-to-case (parsing, threading) | M3 | planned | Not yet implemented |
| 32 | Entitlements (SLA tracking, milestones) | M4 | planned | Not yet implemented |
| 35 | Quick text (canned responses) | M4 | planned | Not yet implemented |

## Key Design Decisions

- All CRM objects are metadata-driven via `sankasi-core::object_engine`
- Tenant isolation enforced through object engine RLS (tenant_id on every record)
- Pure business logic functions for unit testing without DB dependencies
- Console tabs enforce MAX_CONSOLE_TABS limit, protecting pinned tabs from eviction
- Case merge selects higher priority and more advanced status from merged cases
- Lead conversion is atomic: creates account + contact + optional opportunity
- Account hierarchy cycle detection prevents circular parent references

## Test Coverage

53 tests covering:
- Lead CRUD, scoring, and conversion (3 tests)
- Account hierarchy traversal and cycle detection (1 test)
- Activity polymorphic related_to serialization (1 test)
- Console tab persistence, limits, and pinned tab protection (1 test)
- Case merge priority/status selection (1 test)
- Case status and priority enum roundtrip (1 test)
- Object field registration validation (multiple tests)
- Territory assignment rule matching (BL4639)
- Forecast category and attainment calculations (BL4639)
## Data Model

All Sales and Service objects are metadata-driven via `sankasi-core::object_engine` (no hand-written tables):

- **Lead**: api_name `lead` — name, company, email, phone, status (picklist: new/working/qualified/unqualified), score, converted flags.
- **Account**: api_name `account` — name, type (B2B/B2C), `parent_account_id` self-reference for hierarchies (cycle-checked).
- **Contact**: api_name `contact` — name, email, role (picklist), preferences; belongs to an Account.
- **Opportunity**: api_name `opportunity` — name, amount, stage (picklist with probability), close date; `StageHistory` records each transition.
- **Task / Event / Activity**: polymorphic `related_to` (account, contact, opportunity, case) for activity tracking.
- **Case**: api_name `case` — subject, status (`Bl4632CaseStatus`), priority (`Bl4632CasePriority`), escalation level.
- **ForecastCategory / Territory**: in-memory rollup and assignment-rule structures keyed by record field values.
- **Quote (CPQ)**: `Quote` with `QuoteLine`s; `Subscription` with `SubscriptionAmendment` for renewals.

Every object carries `tenant_id`; row isolation is enforced by the object engine's RLS policy (BL4539).

## API Surface

Pure business-logic functions (`apps/crm/src/lib.rs`, `crates/cpq/src/lib.rs`):

- `seed_standard_objects(pool, tenant_id) -> Result<u32>` — idempotent object/field registration.
- `standard_object_names() -> &'static [&'static str]`.
- `convert_lead(...)` — atomic: creates account + contact + optional opportunity.
- `calculate_lead_score(email_opens, form_fills, page_views) -> u32`.
- `build_pipeline_summary(...)`, `execute_quick_action(...)`.
- `merge_cases(...)` — picks higher priority and more advanced status.
- `would_create_hierarchy_cycle(...)` — guards account parent references.
- `add_console_tab(tabs, new) -> Vec<ConsoleTab>` — MAX_CONSOLE_TABS limit, pinned-tab protection.
- `validate_configuration(...)`, `resolve_price(...)`, `apply_discount_schedule(...)` (CPQ).
- `compute_quote_totals(...)`, `build_quote_line(...)` (CPQ quotes).
- `compute_next_renewal(...)`, `process_renewal(...)`, `apply_amendment(...)`, `validate_amendment(...)` (subscriptions).

CRUD goes through the object engine (`create_record`, `update_record`, `query_records`) with RLS per tenant.

## Test Plan

Named cases (all pass via `cargo test -p sankasi-crm -p sankasi-cpq`):

- lead CRUD, scoring, conversion (3 tests)
- account hierarchy traversal and cycle detection
- activity polymorphic related_to serialization
- console tab persistence, limits, pinned-tab protection
- case merge priority/status selection; case status/priority enum roundtrip
- quick action unknown type errors
- territory assignment rule matching; forecast category and attainment calculations (BL4639)
- CPQ: configuration validation, price resolution, discount schedules, quote totals, renewal/amendment handling

DB-backed tests run against the Postgres service (`DATABASE_URL`, CI service container) and pass locally (53 + 20 + 12 + 15 + 25 green).

## Coverage

Satisfies COVERAGE.md rows: 1, 2, 3, 4, 5, 21 (done), 9, 11, 56, 60, 68, 91, 92, 93, 94, 96 via `cpq_revenue`, 22 via `knowledge_base`, 24 via `omnichannel`, 85 via `maintenance`. See docs/COVERAGE.md for the authoritative status.
