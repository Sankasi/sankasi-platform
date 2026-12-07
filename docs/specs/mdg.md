# MDG — Master Data Governance

## 1. Data Model

The `mdg` crate governs master data (SAP MDG equivalent) across three
domains — Material (row 326), Business Partner (row 327) and Finance
Master (row 328) — with workflow-based change requests (row 330) and
data quality rules (row 329).

Tables (see `MDG_SCHEMA_SQL` in `crates/mdg/src/lib.rs`, tenant-isolated
via RLS on `tenant_id`):

- `mdg_governed_object` — a registered master object: `object_api_name`,
  `label`, `is_active`, `duplicate_rule_ids`, `approval_flow_id`.
- `mdg_change_request` — create/update/deactivate requests over a
  governed object with status machine `draft → submitted → in_review →
  approved → applied` (or `rejected`/`failed`), `proposed_data` and
  `original_data` JSONB.
- `mdg_change_request_delta` — per-field deltas with optional
  `field_owner_role` and `ownership_violation`.
- `mdg_duplicate_rule` / `mdg_duplicate_match` — exact/fuzzy/phonetic
  duplicate detection rules and matches per change request.
- `mdg_field_ownership` — field-level ownership per role.

Domain types (BL4667): `GovernedObjectType` (Material,
BusinessPartner, FinanceMaster) with per-type `key_fields()`;
`DataQualityRule` with checks `NotNull`, `MinLength`, `MaxLength`,
`OneOf` and severity Error/Warning; `ApprovalRoute`
(SingleApprover/TwoStep/Committee).

## 2. API Surface

Pure functions (no database):

- `validate_governed_record(object_type, data)` — a governed record
  must carry every key field of its domain, non-empty; finance master
  additionally constrains `account_number` to 1-10 digits.
- `evaluate_quality_rule(rule, record)` / `run_data_quality_checks(
  rules, object, record)` — evaluate active quality rules for one
  object and return violation messages; rules bound to other objects
  or inactive never fire.
- `route_change_request(fields_touched, touches_finance_master)` —
  up to 2 non-finance fields take a single approver, up to 5 fields or
  any finance touch two steps, more takes committee review.

Database functions: `setup_mdg_schema`, `register_governed_object`,
`create_change_request`, `submit/approve/reject_change_request`,
`create_duplicate_rule`, `set_field_ownership`,
`compute_field_deltas`, `check_exact_duplicates`.

## 3. Test Plan

`cargo test -p sankasi-mdg` (BL4607 suite plus BL4667):

- BL4667 `governed_object_type_round_trip_and_key_fields` — parse/
  as_str round trip and non-empty key fields per domain.
- BL4667 `validate_governed_record_requires_key_fields` — missing or
  empty key fields are rejected.
- BL4667 `finance_master_account_number_is_digits` — account numbers
  must be 1-10 ASCII digits.
- BL4667 `data_quality_rules_evaluate_and_filter` — active rules fire
  per object, inactive rules never fire, other-object rules skipped.
- BL4667 `change_request_routing_by_scope_and_finance` — routing
  thresholds including the finance-master override.
- BL4607 suite: status transitions, deltas, ownership violations,
  duplicates, schema completeness.

## 4. Coverage

COVERAGE.md rows completed by this spec:

| Row | Feature |
|-----|---------|
| 326 | Material master governance |
| 327 | Business partner governance |
| 328 | Finance master data governance |
| 329 | Data quality rules and checks |
| 330 | Workflow-based change requests |

## BL4683 Coverage (Transport / git deploy row 348 — implemented in `sankasi-core`)

- `MetadataTransport` / `TransportObject`: transport request model (request id, target, target branch, released flag, metadata objects) with `validate` (non-empty ids, unique api names, at least one object).
- `plan_git_deploy(transport, existing_paths)`: pure deploy planner — one commit per object at `metadata/<kind>/<api_name>.json`, marks modifies-existing paths, summary annotation commit; rejects unreleased/invalid transports.
- Tests: `bl4683_transport_plan_produces_per_object_commits`, `bl4683_transport_flags_modifications_and_pretty_content`, `bl4683_transport_rejects_unreleased_or_invalid`, `bl4683_transport_validate_and_serialise`.
