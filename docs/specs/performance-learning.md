# BL4629: Performance & Learning — Spec

## 1. Overview

The performance and learning crate (`sankasi-performance-learning`) provides goal management (OKRs), review cycles with self/manager/peer forms, calibration sessions, competency frameworks, course catalogues, enrolments, completions and certifications with expiry reminders. All objects are tenant-scoped metadata on the platform object engine; this crate registers them via `create_object` / `add_field` so CRUD, RLS, hybrid storage and overflow routing come from the engine itself.

This crate covers two domains that share the employee as the central actor:

- **Performance Management** — goals (individual and team OKRs), review cycles (self-assessment, manager review, peer feedback), calibration sessions for rating normalisation, and competency/skill frameworks linked to positions.
- **Learning Management** — course catalogue, enrolments, completion tracking, certification issuance with configurable expiry and automated reminder jobs.

Both domains integrate with the HCM core (BL4578) for employee, position and department lookups, and with the platform's job queue for scheduled reminders and certification expiry notifications.

## 2. Data Model

All objects are tenant-scoped via the object engine's RLS. Fields use standard types: text, lookup, date, datetime, number, picklist, checkbox, textarea, long-textarea.

### 2.1 Goal

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Goal title |
| `description` | textarea | No | Detailed description and success criteria |
| `employee_id` | lookup(employee) | Yes | Owner of the goal |
| `parent_goal_id` | lookup(goal) | No | Parent goal for cascading OKRs |
| `goal_type` | picklist | Yes | objective, key_result |
| `measurement` | picklist | Yes | percentage, number, currency, boolean, milestone |
| `target_value` | number | No | Numeric target (for percentage/number/currency) |
| `current_value` | number | No | Current progress value |
| `start_date` | date | Yes | When the goal period begins |
| `end_date` | date | Yes | When the goal period ends |
| `status` | picklist | Yes | not_started, in_progress, at_risk, completed, cancelled |
| `review_cycle_id` | lookup(review_cycle) | No | Associated review cycle |
| `weight` | number | No | Weighting within parent objective (sums to 100%) |
| `owner_id` | lookup(user) | No | User who created or last modified |

Validation: if `goal_type = 'key_result'`, then `parent_goal_id` must reference a goal with `goal_type = 'objective'`. If `measurement = 'percentage'`, then `target_value` must be between 0 and 100.

### 2.2 ReviewCycle

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Cycle name (e.g. "Q3 2026 Performance Review") |
| `cycle_type` | picklist | Yes | quarterly, semi_annual, annual, ad_hoc |
| `start_date` | date | Yes | Cycle start |
| `end_date` | date | Yes | Cycle end |
| `status` | picklist | Yes | draft, open, calibration, completed, archived |
| `template_id` | lookup(review_template) | No | Default form template |
| `eligible_population` | picklist | Yes | all_active, by_department, by_position, custom_query |
| `eligible_filter` | textarea | No | JSON filter when eligible_population is by_department/by_position/custom_query |

### 2.3 ReviewTemplate

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Template name |
| `form_type` | picklist | Yes | self_assessment, manager_review, peer_feedback, combined |
| `sections` | long-textarea | Yes | JSON array of section definitions (questions, rating scales, free-text prompts) |
| `is_active` | checkbox | No | Whether available for new cycles |

### 2.4 ReviewResponse

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `review_cycle_id` | lookup(review_cycle) | Yes | The cycle this response belongs to |
| `employee_id` | lookup(employee) | Yes | Employee being reviewed |
| `respondent_id` | lookup(employee) | Yes | Person filling out the form |
| `form_type` | picklist | Yes | self_assessment, manager_review, peer_feedback |
| `responses` | long-textarea | Yes | JSON map of question_id → answer |
| `overall_rating` | number | No | Summary rating (1–5 scale) |
| `submitted_at` | datetime | No | When submitted (null = draft) |
| `status` | picklist | Yes | draft, submitted, acknowledged |

RLS note: respondents can only see their own drafts; managers can see responses for their direct reports; HR admins can see all.

### 2.5 CalibrationSession

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Session name |
| `review_cycle_id` | lookup(review_cycle) | Yes | Associated review cycle |
| `department_id` | lookup(department) | No | Scope to a department |
| `facilitator_id` | lookup(user) | Yes | HR or senior leader running the session |
| `scheduled_at` | datetime | Yes | Meeting time |
| `status` | picklist | Yes | scheduled, in_progress, completed, cancelled |
| `notes` | long-textarea | No | Facilitator notes |

### 2.6 CalibrationAdjustment

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `session_id` | lookup(calibration_session) | Yes | Parent session |
| `employee_id` | lookup(employee) | Yes | Employee whose rating is adjusted |
| `original_rating` | number | Yes | Pre-calibration rating |
| `calibrated_rating` | number | Yes | Post-calibration rating |
| `rationale` | textarea | Yes | Justification for adjustment |
| `adjusted_by` | lookup(user) | Yes | User who made the adjustment |

Immutability: once the session status is `completed`, no further adjustments are allowed.

### 2.7 Competency

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Competency name (e.g. "Strategic Thinking") |
| `category` | picklist | Yes | technical, leadership, behavioural, functional |
| `description` | textarea | No | Definition and behavioural indicators |
| `proficiency_levels` | long-textarea | Yes | JSON array of level definitions (1–5 with descriptions) |
| `is_active` | checkbox | No | Whether available for assignment |

### 2.8 PositionCompetency

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `position_id` | lookup(position) | Yes | Position requiring this competency |
| `competency_id` | lookup(competency) | Yes | Required competency |
| `required_level` | number | Yes | Minimum proficiency level (1–5) |
| `is_critical` | checkbox | No | Whether gap triggers development plan |

### 2.9 Course

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `title` | text | Yes | Course title |
| `description` | long-textarea | No | Full course description |
| `course_code` | text | No | Tenant-unique code |
| `provider` | text | No | Training provider or internal department |
| `delivery_method` | picklist | Yes | online, classroom, blended, self_paced |
| `duration_hours` | number | No | Estimated completion time |
| `competency_id` | lookup(competency) | No | Competency this course develops |
| `certification_id` | lookup(certification) | No | Certification awarded on completion |
| `is_active` | checkbox | No | Whether open for enrolment |
| `max_enrolments` | number | No | Capacity limit (null = unlimited) |

### 2.10 Enrolment

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `course_id` | lookup(course) | Yes | Course enrolled in |
| `employee_id` | lookup(employee) | Yes | Enrolled employee |
| `enrolled_at` | datetime | Yes | Enrolment timestamp |
| `status` | picklist | Yes | enrolled, in_progress, completed, dropped, failed |
| `started_at` | datetime | No | When learning began |
| `completed_at` | datetime | No | When completed |
| `score` | number | No | Assessment score (if applicable) |
| `certificate_issued_at` | datetime | No | When certification was issued |

Duplicate rule: `(tenant_id, course_id, employee_id)` where status is not `dropped` must be unique.

### 2.11 Certification

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Certification name |
| `issuing_body` | text | No | External certifying authority |
| `validity_months` | number | Yes | How many months before expiry |
| `renewal_required` | checkbox | No | Whether re-certification is needed |
| `reminder_days_before` | number | No | Days before expiry to send reminder (default 30) |
| `is_active` | checkbox | No | Whether currently issued |

### 2.12 EmployeeCertification

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `employee_id` | lookup(employee) | Yes | Certified employee |
| `certification_id` | lookup(certification) | Yes | Certification held |
| `issued_at` | datetime | Yes | Issue date |
| `expires_at` | datetime | Yes | Computed as issued_at + validity_months |
| `status` | picklist | Yes | active, expiring_soon, expired, revoked |
| `revoked_at` | datetime | No | If revoked, when |
| `revoked_by` | lookup(user) | No | Who revoked it |

Status transitions: `active` → `expiring_soon` (when within reminder_days_before of expires_at) → `expired` (after expires_at). Revocation sets status to `revoked` immediately.

## 3. API Surface

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/goals` | List goals for current user or filtered by employee/cycle |
| POST | `/api/v1/goals` | Create a goal |
| PATCH | `/api/v1/goals/{id}` | Update goal progress or status |
| DELETE | `/api/v1/goals/{id}` | Cancel a goal (soft delete) |
| GET | `/api/v1/review-cycles` | List review cycles |
| POST | `/api/v1/review-cycles` | Create a review cycle |
| PATCH | `/api/v1/review-cycles/{id}/open` | Open cycle for responses |
| PATCH | `/api/v1/review-cycles/{id}/close` | Close cycle and move to calibration |
| GET | `/api/v1/review-responses` | List responses for a cycle/employee |
| POST | `/api/v1/review-responses` | Submit a review response |
| PATCH | `/api/v1/review-responses/{id}` | Update draft response |
| GET | `/api/v1/calibration-sessions` | List calibration sessions |
| POST | `/api/v1/calibration-sessions` | Schedule a calibration session |
| POST | `/api/v1/calibration-sessions/{id}/adjustments` | Record a calibration adjustment |
| PATCH | `/api/v1/calibration-sessions/{id}/complete` | Finalise session |
| GET | `/api/v1/competencies` | List competency framework |
| POST | `/api/v1/competencies` | Create a competency |
| GET | `/api/v1/positions/{id}/competencies` | Get required competencies for a position |
| PUT | `/api/v1/positions/{id}/competencies` | Set required competencies for a position |
| GET | `/api/v1/courses` | List available courses |
| POST | `/api/v1/courses` | Create a course |
| POST | `/api/v1/enrolments` | Enrol an employee in a course |
| PATCH | `/api/v1/enrolments/{id}/complete` | Mark enrolment as completed |
| GET | `/api/v1/certifications` | List certification definitions |
| GET | `/api/v1/employees/{id}/certifications` | List employee certifications |
| GET | `/api/v1/certifications/expiring` | List certifications expiring within N days |

All endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Error responses follow RFC 7807 Problem Details format.

## 4. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `goal_key_result_requires_parent_objective` | Unit | Creating a key_result without a valid objective parent returns validation error |
| T2 | `goal_percentage_target_validated` | Unit | Target value > 100 for percentage measurement rejected |
| T3 | `goal_cascade_weight_sums_to_100` | Unit | Key results under an objective must sum weight to 100 (±tolerance) |
| T4 | `review_cycle_open_allows_responses` | Integration | Responses can be submitted only when cycle status is open |
| T5 | `review_response_draft_not_visible_to_others` | Security | Draft self-assessment not returned for other employees |
| T6 | `review_response_manager_sees_direct_reports` | Security | Manager can list responses for their direct reports only |
| T7 | `review_response_submitted_immutable` | Unit | Submitted response cannot be edited |
| T8 | `calibration_adjustment_blocked_after_complete` | Unit | Adjustment rejected when session status is completed |
| T9 | `calibration_adjustment_records_original_and_new` | Integration | Both original_rating and calibrated_rating stored with rationale |
| T10 | `position_competency_required_level_range` | Unit | Required level outside 1–5 rejected |
| T11 | `course_enrolment_duplicate_rejected` | Unit | Second active enrolment for same employee+course rejected |
| T12 | `course_enrolment_capacity_enforced` | Integration | Enrolment rejected when max_enrolments reached |
| T13 | `enrolment_completion_issues_certificate` | Integration | Completing an enrolment linked to a certification creates EmployeeCertification |
| T14 | `certification_expiry_computed_correctly` | Unit | expires_at = issued_at + validity_months |
| T15 | `certification_status_transitions_on_schedule` | Integration | Job transitions active → expiring_soon → expired based on dates |
| T16 | `certification_revocation_sets_status` | Unit | Revoking sets status to revoked and records revoked_at/by |
| T17 | `rls_blocks_cross_tenant_access` | Security | Tenant A cannot read/write tenant B's performance or learning data |
| T18 | `goal_progress_update_triggers_audit` | Integration | Updating current_value creates audit_event entry |

## 5. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 292 | Learning management (courses, certifications) |
| 293 | Performance and goals (reviews, OKRs) |

## 6. Edge Cases

- **Concurrent calibration adjustments**: Two facilitators adjusting the same employee simultaneously — resolved via optimistic locking on the session version.
- **Goal deletion mid-cycle**: Cancelling a goal after review responses reference it — responses retain the snapshot; the goal is soft-deleted with status `cancelled`.
- **Certification expiry during leave**: Expiry reminders pause for employees on approved leave; the reminder resumes on return.
- **Peer feedback anonymity**: Peer responses store respondent_id but the API strips it when returning to the reviewed employee; only HR admins see the identity.
- **Course capacity race**: Two employees enrolling simultaneously when one seat remains — resolved via `FOR UPDATE SKIP LOCKED` on the course row.
- **Review cycle timezone**: Cycle dates are stored in UTC but displayed in the tenant's configured timezone; deadline enforcement uses UTC.

## 7. Non-Goals

- E-learning content delivery (SCORM/xAPI) — integration with external LMS providers instead.
- Compensation planning tied to review ratings — covered by a separate compensation crate.
- Succession planning and talent pools — future milestone.
- External certification body API integrations — manual entry for now.