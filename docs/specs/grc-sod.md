# BL4606: GRC — Segregation of Duties (SAP GRC Equivalent)

**Status:** Draft
**Milestone:** M3 Governance
**Owner:** pc2-sk-6
**Date:** 5 Dec 2026

---

## 1. Overview

The GRC/SOD crate (`sankasi-grc-sod`) implements SAP GRC Access Control equivalents on top of the platform security model (BL4540), object engine (BL4539), flow engine (BL4544) and audit log. It is the seed of the Identity Governance & Administration (IGA) suite.

This crate covers:

- **SOD Rule** — a pair (or set) of permission sets that must not be held by the same user (e.g. "create vendor" + "pay vendor")
- **SOD Violation** — detected when a user holds conflicting permission sets; blocks assignment or flags for review
- **Risk Analysis** — per-user and per-role risk scoring based on SOD violations, sensitive permissions and data access scope
- **Mitigating Control** — documented compensating control that allows an otherwise-violating assignment under approval workflow
- **Access Review Campaign** — periodic certification cycle driven by the flow engine where managers review and approve/revoke user access

All objects are tenant-scoped via RLS. SOD checks run at permission-set assignment time (preventive) and on-demand (detective). The flow engine drives access-review campaigns as multi-step automations.

---

## 2. Data Model

All tables include `tenant_id UUID NOT NULL REFERENCES tenant(id)` and RLS policies enforcing tenant isolation.

### 2.1 SOD Rule

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Rule name (e.g. "Procurement SOD") |
| `description` | textarea | No | Business rationale |
| `risk_level` | picklist | Yes | low, medium, high, critical |
| `is_active` | checkbox | Yes | Whether rule is enforced |
| `rule_type` | picklist | Yes | preventive, detective |
| `created_by` | lookup(user) | No | Rule author |

### 2.2 SOD Rule Member

Links a rule to its conflicting permission sets. A rule has 2+ members.

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `sod_rule_id` | lookup(sod_rule) | Yes | Parent rule |
| `permission_set_id` | lookup(permission_set) | Yes | One conflicting permission set |

Unique constraint: `(tenant_id, sod_rule_id, permission_set_id)`.

### 2.3 SOD Violation

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `sod_rule_id` | lookup(sod_rule) | Yes | The violated rule |
| `user_id` | lookup(user) | Yes | User holding conflicting permissions |
| `status` | picklist | Yes | open, mitigated, accepted, remediated |
| `detected_at` | datetime | Yes | When violation was detected |
| `source` | picklist | Yes | assignment_check, scheduled_scan, manual |
| `mitigating_control_id` | lookup(mitigating_control) | No | Approved mitigation |

### 2.4 Mitigating Control

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Control name |
| `description` | textarea | Yes | How the control compensates |
| `control_type` | picklist | Yes | automated, manual_review, dual_approval, monitoring |
| `owner_id` | lookup(user) | Yes | Control owner responsible for execution |
| `review_frequency` | picklist | Yes | weekly, monthly, quarterly, annually |
| `last_reviewed_at` | datetime | No | Last review date |
| `is_effective` | checkbox | No | Whether last review confirmed effectiveness |

### 2.5 Risk Score

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `entity_type` | picklist | Yes | user, role, permission_set |
| `entity_id` | uuid | Yes | The entity being scored |
| `score` | number | Yes | Composite risk score (0–100) |
| `violation_count` | number | Yes | Active SOD violations |
| `sensitive_permission_count` | number | Yes | Permissions flagged as sensitive |
| `calculated_at` | datetime | Yes | Calculation timestamp |
| `calculator_version` | text | Yes | Version of scoring algorithm |

### 2.6 Access Review Campaign

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Campaign name (e.g. "Q4 2026 Access Review") |
| `status` | picklist | Yes | draft, active, completed, cancelled |
| `flow_definition_id` | lookup(flow_definition) | Yes | Flow engine definition driving review steps |
| `scope_segment_id` | lookup(segment) | No | Segment defining which users to review |
| `start_date` | date | Yes | Campaign start |
| `due_date` | date | Yes | Certification deadline |
| `completed_count` | number | No | Reviews completed |
| `total_count` | number | No | Total reviews required |
| `created_by` | lookup(user) | No | Campaign initiator |

### 2.7 Access Review Item

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `campaign_id` | lookup(access_review_campaign) | Yes | Parent campaign |
| `user_id` | lookup(user) | Yes | User being reviewed |
| `reviewer_id` | lookup(user) | Yes | Manager/certifier |
| `status` | picklist | Yes | pending, approved, revoked, escalated |
| `decision_at` | datetime | No | When decision was made |
| `notes` | textarea | No | Reviewer comments |

---

## 3. API Surface

REST endpoints under `/api/v1/grc/`:

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/sod-rules` | List/create SOD rules |
| GET/PATCH | `/sod-rules/{id}` | Read/update SOD rule |
| POST | `/sod-rules/{id}/members` | Add permission set to rule |
| DELETE | `/sod-rules/{id}/members/{member_id}` | Remove member from rule |
| POST | `/sod-check` | Check a user for SOD violations (returns list) |
| POST | `/sod-check/pre-assignment` | Pre-flight check before assigning permission set |
| GET | `/violations` | List SOD violations (filterable by user, rule, status) |
| PATCH | `/violations/{id}` | Update violation status (mitigate, accept, remediate) |
| GET/POST | `/mitigating-controls` | List/create mitigating controls |
| PATCH | `/mitigating-controls/{id}` | Update control (mark effective/ineffective) |
| POST | `/risk-analysis/users/{id}` | Calculate risk score for a user |
| POST | `/risk-analysis/roles/{id}` | Calculate risk score for a role |
| GET | `/risk-scores` | List risk scores (filterable by entity type) |
| GET/POST | `/access-review-campaigns` | List/create campaigns |
| POST | `/access-review-campaigns/{id}/activate` | Activate campaign (starts flow) |
| GET | `/access-review-campaigns/{id}/items` | List review items for a campaign |
| PATCH | `/access-review-items/{id}` | Submit review decision (approve/revoke/escalate) |

All endpoints honour tenant RLS. Write endpoints require appropriate permission set. SOD pre-assignment check is called by the security model's permission-set assignment endpoint to enforce preventive controls.

---

## 4. Test Plan

| Test | What it proves | Crate |
|------|---------------|-------|
| `bl4606_sod_rule_crud_with_members` | SOD rule create/read/update with 2+ permission set members | sankasi-grc-sod |
| `bl4606_preventive_sod_blocks_conflicting_assignment` | Assigning permission set B to user who already holds A (where A+B is a preventive SOD rule) returns error | sankasi-grc-sod |
| `bl4606_detective_sod_flags_but_allows_assignment` | Detective SOD rule allows assignment but creates violation record | sankasi-grc-sod |
| `bl4606_risk_analysis_scores_user_with_violations` | User with 2 violations and 5 sensitive permissions gets expected composite score | sankasi-grc-sod |
| `bl4606_mitigating_control_resolves_violation` | Linking approved mitigating control changes violation status to mitigated | sankasi-grc-sod |
| `bl4606_access_review_campaign_creates_items_per_user` | Activating campaign with 10-user segment creates 10 review items | sankasi-grc-sod |
| `bl4606_review_decision_updates_item_status` | Approving/revoking a review item updates status and timestamps | sankasi-grc-sod |
| `bl4606_tenant_isolation_sod_rules` | Tenant A cannot see or modify tenant B's SOD rules | sankasi-grc-sod |
| `bl4606_sod_rule_requires_minimum_two_members` | Creating a rule with fewer than 2 members is rejected | sankasi-grc-sod |
| `bl4606_risk_score_recalculates_on_violation_change` | Resolving a violation reduces user risk score on next calculation | sankasi-grc-sod |

---

## 5. Coverage

| Row | Feature Area | Object(s) | Section |
|-----|-------------|-----------|---------|
| BL4606 | GRC/SOD — segregation of duties, risk analysis, mitigating controls, access review | SOD Rule, SOD Violation, Mitigating Control, Risk Score, Access Review Campaign, Access Review Item | §2, §3, §4 |

This crate is the seed of the IGA suite. Future rows extend with entitlement management, access request workflows, joiner/mover/leaver automation and policy-as-code.

---

## 6. Dependencies

- `sankasi-core` — object engine, tenant RLS, party/user model
- `sankasi-security` (BL4540) — permission sets, profiles, permission cache
- `sankasi-flow` (BL4544) — access review campaign orchestration
- `sankasi-audit` — violation and review decision logging
- External: none (all logic is in-process; no external service calls)

---

## 7. Edge Cases

1. **Transitive conflicts**: if PS-A conflicts with PS-B, and PS-B conflicts with PS-C, assigning all three triggers two separate violations (A+B and B+C), not a single three-way violation. Each SOD rule is evaluated independently.
2. **Mitigating control expiry**: controls with `review_frequency` past due are treated as ineffective; violations revert to open status on next scan.
3. **Campaign overlap**: a user can appear in multiple active campaigns simultaneously; each generates independent review items.
4. **Permission set group expansion**: SOD checks expand permission set groups to their constituent sets before evaluation. A conflict between any member set and another assigned set triggers the violation.
5. **Self-review prohibition**: a reviewer cannot certify their own access; the system auto-escalates to the next manager in the role hierarchy.
6. **Bulk assignment**: batch permission-set assignments run SOD checks per-user; partial failures report which users were blocked and why.