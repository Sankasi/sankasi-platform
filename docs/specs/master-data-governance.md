# Master Data Governance Spec (BL4607)

**Status:** draft · **Milestone:** M3 · **Engine:** ERP  
**Covers:** SAP MDG / Oracle MDM equivalent — change requests with approval for customer, vendor, material and GL account master data, duplicate checks, field-level ownership, and full history through the audit log.

---

## 1. Scope and non-goals

This spec defines the **master data governance (MDG)** framework that ensures changes to critical master data (customers, vendors, materials, GL accounts) go through an approval workflow, are checked for duplicates, track field-level ownership, and produce a complete audit trail.

**In scope:** change request lifecycle (draft → submitted → approved/rejected → applied), approval routing via the flow engine, duplicate detection rules, field-level ownership metadata, integration with the existing audit log (`crates/audit`), and seed configuration for the four governed object types.

**Out of scope:** master data distribution to external systems (M5), data quality scoring (M5), automated merge/purge (M6), cross-tenant master data sharing. These build on this framework but have their own specs.

---

## 2. Data Model

All tables include `tenant_id` with RLS policies enforced via `app.tenant_id` session variable.

### 2.1 Governed Object Registry

Defines which objects are subject to MDG and their configuration.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `object_api_name` | varchar(80) | e.g. `account`, `vendor`, `material`, `gl_account` |
| `label` | varchar(255) | Display name |
| `is_active` | boolean | Default true; inactive objects bypass MDG |
| `duplicate_rule_ids` | uuid[] | FK → mdg_duplicate_rule; ordered list of rules to apply |
| `approval_flow_id` | uuid? | FK → flow_definition; null = auto-approve |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

Unique constraint: `(tenant_id, object_api_name)`.

### 2.2 Change Requests

A change request captures a proposed create, update, or deactivate of a master data record.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `governed_object_id` | uuid | FK → mdg_governed_object |
| `target_record_id` | uuid? | Null for creates; existing record id for updates/deactivations |
| `change_type` | varchar(20) | `create`, `update`, `deactivate` |
| `status` | varchar(20) | `draft`, `submitted`, `in_review`, `approved`, `rejected`, `applied`, `failed` |
| `proposed_data` | jsonb | Full proposed record as JSON (all fields) |
| `original_data` | jsonb? | Snapshot of current record at submission time (null for creates) |
| `submitted_by` | uuid | FK → platform_user |
| `submitted_at` | timestamptz? | Set when status transitions to `submitted` |
| `reviewed_by` | uuid? | FK → platform_user |
| `reviewed_at` | timestamptz? | |
| `review_comment` | text? | Rejection reason or approval note |
| `flow_instance_id` | uuid? | FK → flow_instance; links to approval workflow |
| `applied_at` | timestamptz? | Set when change is written to the target table |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.3 Change Request Field Deltas

Tracks which fields changed and who owns each field, enabling field-level ownership enforcement.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `change_request_id` | uuid | FK → mdg_change_request ON DELETE CASCADE |
| `field_api_name` | varchar(80) | The field that changed |
| `old_value` | jsonb? | Previous value (null for creates) |
| `new_value` | jsonb? | Proposed new value (null for deactivations) |
| `field_owner_role` | varchar(80)? | Role that owns this field; only that role can change it |
| `ownership_violation` | boolean | True if submitter lacks ownership of this field |

### 2.4 Duplicate Rules

Configurable rules for detecting potential duplicates before a change request is approved.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | varchar(255) | Human-readable rule name |
| `object_api_name` | varchar(80) | Which object this rule applies to |
| `match_fields` | varchar(80)[] | Fields to compare (e.g. `["name", "city"]`) |
| `match_type` | varchar(20) | `exact`, `fuzzy`, `phonetic` |
| `threshold` | numeric(5,4)? | Similarity threshold for fuzzy/phonetic (0.0–1.0) |
| `is_active` | boolean | Default true |
| `created_at` | timestamptz | |

### 2.5 Duplicate Check Results

Stores results of duplicate checks run against a change request.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `change_request_id` | uuid | FK → mdg_change_request ON DELETE CASCADE |
| `duplicate_rule_id` | uuid | FK → mdg_duplicate_rule |
| `matched_record_id` | uuid | ID of the existing record that matched |
| `match_score` | numeric(5,4) | 1.0 for exact; similarity score for fuzzy |
| `matched_fields` | jsonb | `{field: {old, new}}` showing what matched |
| `checked_at` | timestamptz | |

### 2.6 Field Ownership Configuration

Defines which roles own which fields on governed objects.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `object_api_name` | varchar(80) | |
| `field_api_name` | varchar(80) | |
| `owner_role_api_name` | varchar(80) | Role that has exclusive write access to this field |
| `created_at` | timestamptz | |

Unique constraint: `(tenant_id, object_api_name, field_api_name)`.

---

## 3. API Surface

All endpoints are prefixed with `/api/v1/mdg`. Requires authenticated internal user with appropriate permissions.

### 3.1 Governed Objects

| Method | Path | Description |
|--------|------|-------------|
| GET | `/governed-objects` | List governed objects for the tenant |
| POST | `/governed-objects` | Register a new governed object |
| PUT | `/governed-objects/:id` | Update governed object config |

### 3.2 Change Requests

| Method | Path | Description |
|--------|------|-------------|
| GET | `/change-requests` | List change requests (filterable by status, object, submitter) |
| GET | `/change-requests/:id` | Get change request detail with field deltas and duplicate results |
| POST | `/change-requests` | Create a new change request (status = draft) |
| PUT | `/change-requests/:id` | Update a draft change request |
| POST | `/change-requests/:id/submit` | Submit for approval; triggers duplicate check and starts flow |
| POST | `/change-requests/:id/approve` | Approve (reviewer only); queues application |
| POST | `/change-requests/:id/reject` | Reject with comment (reviewer only) |
| GET | `/change-requests/:id/duplicates` | Get duplicate check results |
| GET | `/change-requests/:id/history` | Get full audit trail from audit log |

### 3.3 Duplicate Rules

| Method | Path | Description |
|--------|------|-------------|
| GET | `/duplicate-rules` | List duplicate rules |
| POST | `/duplicate-rules` | Create a new duplicate rule |
| PUT | `/duplicate-rules/:id` | Update a duplicate rule |
| DELETE | `/duplicate-rules/:id` | Deactivate a duplicate rule |

### 3.4 Field Ownership

| Method | Path | Description |
|--------|------|-------------|
| GET | `/field-ownership/:object_api_name` | Get field ownership config for an object |
| PUT | `/field-ownership/:object_api_name` | Set field ownership (bulk replace) |

### 3.5 Audit Integration

Change request events are written to the existing `audit_log` table via `crates/audit`. Events: `mdg.change_request.created`, `mdg.change_request.submitted`, `mdg.change_request.approved`, `mdg.change_request.rejected`, `mdg.change_request.applied`, `mdg.duplicate_check.run`.

---

## 4. Test Plan

### 4.1 Unit tests (no database)

- `bl4607_change_request_status_transitions` — valid transitions: draft→submitted→in_review→approved→applied; draft→submitted→in_review→rejected; invalid transitions rejected
- `bl4607_field_delta_computation` — given original and proposed JSON, compute correct deltas with old/new values
- `bl4607_ownership_violation_detection` — submitter without field owner role produces `ownership_violation=true` on delta
- `bl4607_duplicate_exact_match` — exact match rule finds duplicate when all match fields equal
- `bl4607_duplicate_no_match` — exact match rule returns empty when any field differs
- `bl4607_change_type_validation` — only `create`, `update`, `deactivate` accepted
- `bl4607_proposed_data_serialization` — proposed_data JSON round-trips through serde
- `bl4607_match_score_threshold` — fuzzy match below threshold excluded; at/above included

### 4.2 Integration tests (requires Postgres)

- `bl4607_create_change_request_lifecycle` — create draft, submit, approve, verify applied to target table
- `bl4607_reject_change_request_preserves_original` — reject after submit; target table unchanged
- `bl4607_duplicate_check_blocks_approval` — submit with duplicate found; approval blocked until reviewer overrides
- `bl4607_field_ownership_enforcement` — submitter without ownership gets ownership_violation flag; reviewer can still approve
- `bl4607_audit_log_entries_created` — verify audit_log has entries for each status transition
- `bl4607_deactivate_change_request` — deactivate type sets target record is_active=false
- `bl4607_tenant_isolation` — tenant A cannot see or modify tenant B's change requests
- `bl4607_governed_object_seed` — seed creates governed objects for account, vendor, material, gl_account
- `bl4607_concurrent_submissions` — two concurrent submits for same record don't corrupt state
- `bl4607_flow_engine_integration` — submit triggers flow instance; flow completion auto-approves

### 4.3 Property tests

- `bl4607_field_deltas_always_subset_of_proposed` — every delta field exists in proposed_data
- `bl4607_applied_data_matches_approved_proposal` — after apply, target record matches approved proposed_data exactly
- `bl4607_audit_trail_complete` — for any change request, audit log contains at least one entry per status transition

---

## 5. Coverage

| COVERAGE.md Row | Feature | Satisfied By |
|-----------------|---------|--------------|
| — | Master data governance (SAP MDG equivalent) | Change request lifecycle, approval via flow engine, duplicate checks, field ownership, audit integration |
| — | Customer master data governance | Governed object `account` with duplicate rules on name/email/tax_id |
| — | Vendor master data governance | Governed object `vendor` with duplicate rules on name/tax_id/bank_account |
| — | Material master data governance | Governed object `material` with duplicate rules on sku/name |
| — | GL account master data governance | Governed object `gl_account` with duplicate rules on code/name |