# BL4628: Recruiting — Spec

**Status:** draft · **Milestone:** M5 · **Engine:** HR  
**Covers:** SuccessFactors Recruiting equivalent — requisitions, job postings on the portal, applicants and resumes (file storage), interview stages and scorecards through the flow engine, offers, and hire-to-employee conversion. Consent and retention follow EEO (US) and DPDP (India) through the country packs.

---

## 1. Overview

The recruiting crate (`sankasi-recruiting`) manages the full talent-acquisition lifecycle on top of the HR core objects (Employee, Position, Department) and the platform's flow engine, portal framework, and file storage. It is tenant-scoped via RLS and delegates compliance rules to country packs.

### Core entities

- **Requisition** — an approved request to fill a position (linked to Position/Department, with headcount, priority, hiring manager)
- **JobPosting** — a public-facing advertisement derived from a requisition, published to the portal or external boards
- **Applicant** — a candidate who applied to a posting; links to a Party record for deduplication
- **Resume** — file-storage reference for an applicant's CV/portfolio (stored via the platform file service)
- **InterviewStage** — configurable pipeline stages (screen, phone, onsite, panel, etc.) per requisition
- **Scorecard** — structured interviewer feedback tied to a stage and competency rubric
- **Offer** — compensation and start-date proposal sent to an applicant, with approval via the flow engine
- **ConsentRecord** — GDPR/DPDP/EEO consent capture with expiry and withdrawal tracking

### Integration points

| System | Purpose |
|--------|---------|
| `sankasi-hr` (hr-core) | Position lookup, Employee creation on hire, EmploymentHistory event |
| `platform_flow` (flow-engine) | Requisition approval, offer approval, stage advancement triggers |
| Portal framework | Public job-posting page, applicant self-service application form |
| File storage service | Resume and document persistence (tenant-isolated blobs) |
| Country packs | EEO voluntary self-ID fields (US), DPDP consent language (IN), retention schedules |
| `platform_approval_request` | Offer and requisition approval workflows |

---

## 2. Data Model

All tables include `tenant_id` with RLS policies enforced via `app.tenant_id`. UUID primary keys throughout.

### 2.1 Requisition

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `requisition_number` | varchar(40) | Yes | Tenant-unique identifier (e.g. "REQ-2026-0142") |
| `position_id` | uuid | Yes | FK → hr_core.position |
| `department_id` | uuid | Yes | FK → hr_core.department |
| `hiring_manager_id` | uuid | Yes | FK → hr_core.employee |
| `recruiter_id` | uuid | No | FK → hr_core.employee; assigned recruiter |
| `headcount` | integer | Yes | Number of openings (default 1) |
| `priority` | varchar(20) | Yes | low, medium, high, critical |
| `status` | varchar(30) | Yes | draft, pending_approval, approved, open, on_hold, filled, cancelled |
| `target_start_date` | date | No | Desired start date |
| `compensation_min` | numeric(18,2) | No | Minimum salary/rate |
| `compensation_max` | numeric(18,2) | No | Maximum salary/rate |
| `compensation_currency` | varchar(3) | No | ISO 4217 currency code |
| `job_description` | text | No | Internal description (not public) |
| `requirements` | text | No | Qualifications and skills |
| `approval_flow_run_id` | uuid | No | FK → platform_flow_run; requisition approval |
| `created_by` | uuid | Yes | FK → platform_user |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

Unique constraint: `(tenant_id, requisition_number)`.

### 2.2 Job Posting

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `requisition_id` | uuid | Yes | FK → requisition |
| `title` | varchar(300) | Yes | Public job title |
| `description` | text | Yes | Public-facing job description |
| `location` | varchar(255) | No | Office location or "Remote" |
| `employment_type` | varchar(30) | Yes | full_time, part_time, contract, internship |
| `is_published` | boolean | Yes | Whether visible on the portal |
| `published_at` | timestamptz | No | When first published |
| `expires_at` | timestamptz | No | Auto-unpublish date |
| `portal_page_id` | uuid | No | FK → portal page layout for this posting |
| `external_board_urls` | jsonb | No | Array of URLs posted to external boards |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

Index: `(tenant_id, is_published)` for portal listing queries.

### 2.3 Applicant

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `job_posting_id` | uuid | Yes | FK → job_posting |
| `party_id` | uuid | No | FK → party; linked after deduplication |
| `first_name` | varchar(255) | Yes | |
| `last_name` | varchar(255) | Yes | |
| `email` | varchar(255) | Yes | Contact email |
| `phone` | varchar(50) | No | |
| `source` | varchar(100) | Yes | portal, referral, linkedin, indeed, agency, internal |
| `referral_employee_id` | uuid | No | FK → hr_core.employee; if source = referral |
| `status` | varchar(30) | Yes | applied, screening, interviewing, offered, accepted, declined, withdrawn, rejected |
| `current_stage_id` | uuid | No | FK → interview_stage; current pipeline stage |
| `applied_at` | timestamptz | Yes | |
| `dispositioned_at` | timestamptz | No | When final decision was made |
| `disposition_reason` | text | No | Why rejected/withdrawn |
| `consent_record_id` | uuid | No | FK → consent_record |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

Unique constraint: `(tenant_id, job_posting_id, email)` — one application per person per posting.

### 2.4 Resume

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `applicant_id` | uuid | Yes | FK → applicant |
| `file_storage_key` | varchar(500) | Yes | Platform file-service object key |
| `file_name` | varchar(255) | Yes | Original filename |
| `mime_type` | varchar(100) | Yes | e.g. application/pdf |
| `size_bytes` | bigint | Yes | |
| `uploaded_at` | timestamptz | Yes | |
| `parsed_text` | text | No | Extracted text for search (optional) |

### 2.5 Interview Stage

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `requisition_id` | uuid | Yes | FK → requisition |
| `name` | varchar(100) | Yes | e.g. "Phone Screen", "Technical Onsite" |
| `sequence_order` | integer | Yes | Pipeline ordering (1-based) |
| `stage_type` | varchar(30) | Yes | screen, phone, video, onsite, panel, assessment, reference_check |
| `duration_minutes` | integer | No | Expected duration |
| `instructions` | text | No | Guidance for interviewers |
| `scorecard_template_id` | uuid | No | FK → scorecard_template; default rubric |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

Unique constraint: `(requisition_id, sequence_order)`.

### 2.6 Scorecard Template

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `name` | varchar(200) | Yes | e.g. "Engineering Onsite Rubric" |
| `competencies` | jsonb | Yes | Array of `{name, description, weight, scale_min, scale_max}` |
| `pass_threshold` | numeric(5,2) | No | Minimum weighted score to advance |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

### 2.7 Scorecard

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `applicant_id` | uuid | Yes | FK → applicant |
| `stage_id` | uuid | Yes | FK → interview_stage |
| `interviewer_id` | uuid | Yes | FK → hr_core.employee |
| `scores` | jsonb | Yes | Array of `{competency_name, score, notes}` matching template |
| `overall_rating` | varchar(20) | Yes | strong_yes, yes, lean_yes, no, strong_no |
| `recommendation` | text | No | Free-form summary |
| `submitted_at` | timestamptz | Yes | |
| `flow_run_id` | uuid | No | FK → platform_flow_run; stage-advancement trigger |

Unique constraint: `(applicant_id, stage_id, interviewer_id)` — one scorecard per interviewer per stage.

### 2.8 Offer

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `applicant_id` | uuid | Yes | FK → applicant |
| `requisition_id` | uuid | Yes | FK → requisition |
| `proposed_title` | varchar(300) | Yes | |
| `proposed_department_id` | uuid | Yes | FK → hr_core.department |
| `proposed_position_id` | uuid | No | FK → hr_core.position |
| `base_salary` | numeric(18,2) | Yes | |
| `currency` | varchar(3) | Yes | ISO 4217 |
| `bonus_target` | numeric(18,2) | No | Annual bonus target |
| `equity_grant` | text | No | Equity description |
| `start_date` | date | Yes | Proposed start date |
| `status` | varchar(30) | Yes | draft, pending_approval, approved, extended, accepted, declined, expired, rescinded |
| `approval_flow_run_id` | uuid | No | FK → platform_flow_run; offer approval |
| `extended_at` | timestamptz | No | When sent to candidate |
| `expires_at` | timestamptz | No | Offer expiry |
| `accepted_at` | timestamptz | No | |
| `declined_at` | timestamptz | No | |
| `decline_reason` | text | No | |
| `created_by` | uuid | Yes | FK → platform_user |
| `created_at` | timestamptz | Yes | |
| `updated_at` | timestamptz | Yes | |

### 2.9 Consent Record

| Column | Type | Required | Description |
|--------|------|----------|-------------|
| `id` | uuid | PK | |
| `tenant_id` | uuid | Yes | FK → tenant, RLS |
| `applicant_id` | uuid | Yes | FK → applicant |
| `consent_type` | varchar(50) | Yes | data_processing, eeo_self_id, background_check, reference_check |
| `country_pack` | varchar(10) | Yes | US, IN, GB, etc. |
| `consented_at` | timestamptz | Yes | |
| `expires_at` | timestamptz | No | Retention expiry per country-pack rules |
| `withdrawn_at` | timestamptz | No | If consent was revoked |
| `consent_text_version` | varchar(40) | Yes | Hash of the consent language shown |
| `ip_address` | varchar(45) | No | Captured at consent time |
| `user_agent` | text | No | Browser fingerprint for audit |

Index: `(tenant_id, applicant_id, consent_type)` for quick consent lookups.

---

## 3. API Surface

All endpoints are tenant-scoped via the session's `app.tenant_id`. Authentication uses the platform's standard bearer-token middleware. Portal endpoints use portal-session authentication instead.

### 3.1 Requisitions

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/requisitions` | Create a requisition (status = draft) |
| GET | `/api/v1/requisitions` | List requisitions (filterable by status, department, hiring_manager) |
| GET | `/api/v1/requisitions/:id` | Get requisition detail |
| PATCH | `/api/v1/requisitions/:id` | Update requisition fields |
| POST | `/api/v1/requisitions/:id/submit-approval` | Trigger approval flow via flow engine |
| POST | `/api/v1/requisitions/:id/cancel` | Cancel a requisition |

### 3.2 Job Postings

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/job-postings` | Create a posting from a requisition |
| GET | `/api/v1/job-postings` | List postings (internal view, all statuses) |
| GET | `/api/v1/job-postings/:id` | Get posting detail |
| PATCH | `/api/v1/job-postings/:id` | Update posting content |
| POST | `/api/v1/job-postings/:id/publish` | Set is_published = true, record published_at |
| POST | `/api/v1/job-postings/:id/unpublish` | Set is_published = false |
| GET | `/portal/v1/jobs` | **Portal:** list published, non-expired postings |
| GET | `/portal/v1/jobs/:id` | **Portal:** get published posting detail |

### 3.3 Applicants

| Method | Path | Description |
|--------|------|-------------|
| POST | `/portal/v1/jobs/:posting_id/apply` | **Portal:** submit application + resume upload |
| GET | `/api/v1/applicants` | List applicants (filterable by posting, status, stage) |
| GET | `/api/v1/applicants/:id` | Get applicant detail with resume metadata |
| PATCH | `/api/v1/applicants/:id` | Update status, stage, disposition |
| POST | `/api/v1/applicants/:id/advance-stage` | Move to next interview stage (triggers flow) |
| POST | `/api/v1/applicants/:id/disposition` | Set final status with reason |
| POST | `/api/v1/applicants/:id/resumes` | Upload additional resume/document |
| GET | `/api/v1/applicants/:id/resumes/:resume_id/download` | Download resume via file service |

### 3.4 Scorecards

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/scorecard-templates` | List templates |
| POST | `/api/v1/scorecard-templates` | Create a template |
| POST | `/api/v1/applicants/:id/stages/:stage_id/scorecards` | Submit scorecard |
| GET | `/api/v1/applicants/:id/stages/:stage_id/scorecards` | List scorecards for a stage |
| GET | `/api/v1/applicants/:id/stages/:stage_id/scorecards/:sc_id` | Get scorecard detail |

### 3.5 Offers

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/offers` | Create an offer (status = draft) |
| GET | `/api/v1/offers` | List offers (filterable by status, requisition) |
| GET | `/api/v1/offers/:id` | Get offer detail |
| PATCH | `/api/v1/offers/:id` | Update offer terms |
| POST | `/api/v1/offers/:id/submit-approval` | Trigger offer-approval flow |
| POST | `/api/v1/offers/:id/extend` | Send offer to candidate (sets extended_at) |
| POST | `/api/v1/offers/:id/accept` | Record acceptance |
| POST | `/api/v1/offers/:id/decline` | Record decline with reason |
| POST | `/api/v1/offers/:id/rescind` | Rescind an extended offer |

### 3.6 Hire Conversion

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/offers/:id/convert-to-employee` | Create Employee record in hr-core, link party, write EmploymentHistory(hired), update applicant status |

This endpoint is the bridge between recruiting and HR core. It:
1. Creates or links a Party record for the applicant
2. Creates an Employee record with hire_date = offer.start_date
3. Writes an EmploymentHistory event (event_type = hired)
4. Updates the applicant status to "accepted"
5. Marks the requisition headcount as filled (decrements open count)

### 3.7 Consent

| Method | Path | Description |
|--------|------|-------------|
| POST | `/portal/v1/consent` | **Portal:** record applicant consent |
| GET | `/api/v1/applicants/:id/consents` | List consent records |
| POST | `/api/v1/applicants/:id/consents/:consent_id/withdraw` | Withdraw consent |
| GET | `/api/v1/consent-retention-schedule` | Country-pack retention rules for admin view |

---

## 4. Business Logic

### 4.1 Requisition Approval Flow

When `submit-approval` is called, the crate creates a `platform_flow_run` referencing the requisition's approval flow definition. The flow engine handles routing to the hiring manager's manager and/or finance approver based on compensation thresholds. The requisition status transitions to `pending_approval` immediately and to `approved` when the flow completes successfully. A failed or rejected flow sets status back to `draft`.

### 4.2 Applicant Pipeline Advancement

Each `advance-stage` call validates that:
- The applicant's current stage matches the expected predecessor
- All required scorecards for the current stage have been submitted
- The average scorecard rating meets the stage's pass_threshold (if configured)

If validation passes, the applicant moves to the next stage and a record-triggered flow fires (e.g., scheduling notifications, calendar invites). If the applicant is at the final stage, advancement requires an offer to be created instead.

### 4.3 Offer Approval

Similar to requisition approval, offer approval triggers a flow engine run. Approvers typically include the hiring manager, department head, and compensation committee (for amounts above band). The offer cannot be extended until approval completes.

### 4.4 Hire-to-Employee Conversion

The `convert-to-employee` endpoint is idempotent: calling it twice on the same offer returns the existing Employee record. It runs inside a transaction that spans both the recruiting and hr-core schemas. If the Employee creation fails, the entire conversion rolls back and the offer remains in `accepted` status for retry.

### 4.5 Consent and Retention

Country packs provide retention schedules:
- **US (EEO):** Voluntary self-ID data retained for 2 years post-disposition; destroyed automatically via scheduled flow
- **IN (DPDP):** Applicant PII retained for 6 months post-disposition unless explicit consent extends it; consent withdrawal triggers immediate PII redaction
- **Default:** 12-month retention from disposition date

The `consent_text_version` field ensures auditability: if the consent language changes, new consents reference the new version while old ones remain valid under their original terms.

### 4.6 Portal Application Form

The portal endpoint `/portal/v1/jobs/:posting_id/apply` accepts multipart form data (JSON fields + resume file). It:
1. Validates the posting is published and not expired
2. Checks for duplicate applications (same email + posting)
3. Creates the Applicant record
4. Uploads the resume to file storage with tenant isolation
5. Records data-processing consent (required for all applications)
6. Optionally records EEO self-ID (US postings only, always voluntary)
7. Sets applicant status to `applied` and current_stage to the first interview stage

---

## 5. Test Plan

### 5.1 Unit Tests

| Test | Validates |
|------|-----------|
| `test_requisition_lifecycle` | Draft → submit approval → approved → open → filled state transitions |
| `test_job_posting_publish_unpublish` | Published postings appear in portal listing; unpublished do not |
| `test_applicant_duplicate_prevention` | Same email applying twice to same posting returns conflict |
| `test_stage_advancement_requires_scorecards` | Cannot advance without all required scorecards submitted |
| `test_scorecard_weighted_average` | Weighted score calculation against template competencies |
| `test_offer_cannot_extend_without_approval` | Extend before approval completion returns error |
| `test_hire_conversion_creates_employee` | Employee record created with correct hire_date, department, position |
| `test_hire_conversion_idempotent` | Second call returns same employee, no duplicate |
| `test_consent_withdrawal_redacts_pii` | PII fields cleared after consent withdrawal (DPDP) |
| `test_retention_schedule_expiry` | Records past retention date are flagged for purge |

### 5.2 Integration Tests

| Test | Validates |
|------|-----------|
| `test_full_recruiting_pipeline` | Requisition → posting → application → stages → scorecards → offer → hire end-to-end |
| `test_portal_application_upload` | Multipart resume upload via portal endpoint, file retrievable |
| `test_approval_flow_integration` | Requisition approval triggers real flow engine run, status updates on completion |
| `test_cross_tenant_isolation` | Tenant A cannot see Tenant B's requisitions, applicants, or offers |
| `test_country_pack_consent_rules` | US EEO fields present on US postings; IN DPDP consent language on IN postings |

### 5.3 Compliance Tests

| Test | Validates |
|------|-----------|
| `test_eeo_voluntary_only` | EEO self-ID is never required; application succeeds without it |
| `test_dpdp_consent_required` | IN applications fail without data-processing consent |
| `test_retention_purge_scheduled` | Scheduled flow fires at retention expiry, marks records for deletion |
| `test_consent_version_audit` | Each consent records the exact version of text shown |

---

## 6. Coverage

| Row | Feature Area | Object(s) | Section |
|-----|-------------|-----------|---------|
| 290 | Recruitment management (requisitions, postings, ATS) | Requisition, JobPosting, Applicant | §2.1–2.3, §3.1–3.3 |
| 291 | Candidate experience (career site, application, status) | JobPosting, Applicant, Resume | §3.2–3.3, §4.6 |
| 292 | Interview management (scheduling, scorecards, feedback) | InterviewStage, Scorecard, ScorecardTemplate | §2.5–2.7, §3.4, §4.2 |
| 293 | Offer management (creation, approval, extension) | Offer | §2.8, §3.5, §4.3 |
| 294 | Onboarding integration (hire-to-employee conversion) | Offer → Employee | §3.6, §4.4 |
| 295 | Recruiting compliance (EEO, DPDP, consent, retention) | ConsentRecord | §2.9, §3.7, §4.5 |
| 296 | Recruiting analytics (pipeline, source, time-to-fill) | All objects | Derived from §2 tables |
| 73 | Employee portal (job postings, application self-service) | JobPosting, Applicant | §3.2–3.3 (portal endpoints) |
| 286 | Personnel administration (hire event) | EmploymentHistory | §3.6, §4.4 |
| 297 | Employee central (new hire record creation) | Employee | §3.6, §4.4 |