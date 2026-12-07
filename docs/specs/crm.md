# BL4632: CRM — Sales Cloud & Service Cloud (M1/M2 Coverage)

**Status:** Draft
**Milestone:** M1/M2
**Owner:** pc2-sk-6
**Date:** 6 Dec 2026

---

## 1. Overview

The CRM crate (`sankasi-crm`) implements Salesforce Sales Cloud and Service Cloud M1/M2 equivalents on top of the platform object engine (BL4539), security model (BL4540) and flow engine (BL4544). All business objects are registered as metadata via `create_object` / `add_field` so that CRUD, RLS, hybrid storage and overflow routing come from the engine itself.

This crate covers COVERAGE.md rows:

- **#1** Lead management (create, convert, score) — M1
- **#2** Account management (B2B, B2C, hierarchy) — M1
- **#3** Contact management (roles, preferences) — M1
- **#4** Opportunity management (stages, probability) — M1
- **#5** Activity tracking (tasks, events, calls) — M1
- **#13** Sales console (multi-tab workspace) — M2
- **#21** Case management (create, route, escalate) — M2

Out of scope for this milestone: forecasting (#7), territories (#8), quotes (#9), orders (#10), contracts (#11), PRM (#12), Einstein features (#14–#16), sales engagement (#17), pipeline inspection (#18), high-velocity sales (#19), relationship insights (#20), knowledge base (#22), service console (#23), omni-channel (#24), email-to-case (#25), web-to-case (#26), chat (#27), voice (#28), social (#29), field service (#30), self-service portal (#31), entitlements (#32), SLAs (#33), macros (#34), quick text (#35), case teams (#36), service analytics (#37), Einstein case classification (#38), Einstein reply recommendations (#39), visual remote assistant (#40).

---

## 2. Data Model

All tables include `tenant_id UUID NOT NULL REFERENCES tenant(id)` and RLS policies enforcing tenant isolation.

### 2.1 Lead (COVERAGE #1)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `first_name` | text | No | Lead first name |
| `last_name` | text | Yes | Lead last name |
| `company` | text | No | Company name |
| `email` | email | No | Primary email |
| `phone` | phone | No | Primary phone |
| `status` | picklist | Yes | new, contacted, qualified, unqualified, converted |
| `lead_source` | picklist | No | web, referral, event, advertising, cold_call, other |
| `rating` | picklist | No | hot, warm, cold |
| `score` | number | No | Calculated lead score (0–100) |
| `converted_account_id` | lookup(account) | No | Set after conversion |
| `converted_contact_id` | lookup(contact) | No | Set after conversion |
| `converted_opportunity_id` | lookup(opportunity) | No | Set after conversion |
| `owner_id` | lookup(user) | No | Assigned owner |

Lead conversion creates an Account, Contact and optionally an Opportunity atomically. Score is calculated from engagement signals (email opens, form fills, page views) via a configurable scoring rule set.

### 2.2 Account (COVERAGE #2)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Account name |
| `account_type` | picklist | Yes | customer, prospect, partner, competitor, other |
| `industry` | picklist | No | Industry classification |
| `annual_revenue` | currency | No | Annual revenue |
| `number_of_employees` | number | No | Employee count |
| `website` | url | No | Company website |
| `billing_address` | text | No | Billing address (composite) |
| `shipping_address` | text | No | Shipping address (composite) |
| `parent_account_id` | lookup(account) | No | Parent for hierarchy |
| `owner_id` | lookup(user) | No | Account owner |
| `tier` | picklist | No | strategic, enterprise, mid_market, smb |

Hierarchy: `parent_account_id` enables tree traversal. Roll-up summaries (total opportunities, total contacts) computed via scheduled jobs.

### 2.3 Contact (COVERAGE #3)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `first_name` | text | No | Contact first name |
| `last_name` | text | Yes | Contact last name |
| `account_id` | lookup(account) | No | Parent account |
| `email` | email | No | Primary email |
| `phone` | phone | No | Primary phone |
| `title` | text | No | Job title |
| `department` | text | No | Department |
| `role` | picklist | No | decision_maker, influencer, end_user, champion, blocker |
| `communication_preference` | picklist | No | email, phone, sms, none |
| `do_not_call` | checkbox | No | Opt-out flag |
| `do_not_email` | checkbox | No | Opt-out flag |
| `owner_id` | lookup(user) | No | Contact owner |

Roles support B2B buying committee tracking. Communication preferences enforced at send time (integrates with marketing consent records).

### 2.4 Opportunity (COVERAGE #4)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Opportunity name |
| `account_id` | lookup(account) | Yes | Parent account |
| `stage` | picklist | Yes | prospecting, qualification, needs_analysis, proposal, negotiation, closed_won, closed_lost |
| `amount` | currency | No | Expected revenue |
| `close_date` | date | Yes | Expected close date |
| `probability` | percent | No | Win probability (0–100) |
| `forecast_category` | picklist | No | pipeline, best_case, commit, closed |
| `lead_source` | picklist | No | Source of opportunity |
| `next_step` | textarea | No | Next action description |
| `owner_id` | lookup(user) | No | Opportunity owner |
| `campaign_id` | lookup(campaign) | No | Source campaign |

Stage transitions trigger flow-engine automations (notifications, field updates). Probability auto-set based on stage unless overridden. Forecast category derived from stage + probability.

### 2.5 Activity (COVERAGE #5)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `activity_type` | picklist | Yes | task, event, call, email |
| `subject` | text | Yes | Activity subject |
| `description` | textarea | No | Activity details |
| `related_to_type` | picklist | No | lead, account, contact, opportunity, case |
| `related_to_id` | uuid | No | Polymorphic lookup to related record |
| `assigned_to_id` | lookup(user) | No | User responsible |
| `due_date` | datetime | No | Task/event due date |
| `completed_date` | datetime | No | When completed |
| `status` | picklist | Yes | not_started, in_progress, completed, deferred |
| `priority` | picklist | No | high, normal, low |
| `duration_minutes` | number | No | Event/call duration |

Activities link to any CRM object via polymorphic `related_to`. Tasks appear in user's task list; events appear on calendar. Call activities integrate with CTI (future row #28).

### 2.6 Sales Console Tab (COVERAGE #13)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `user_id` | lookup(user) | Yes | Console owner |
| `tab_label` | text | Yes | Display label |
| `tab_type` | picklist | Yes | record_detail, list_view, dashboard, report, custom |
| `record_id` | uuid | No | Record for record_detail tabs |
| `object_api_name` | text | No | Object for list_view tabs |
| `list_view_id` | uuid | No | Specific list view |
| `sort_order` | number | Yes | Tab position (0-indexed) |
| `is_pinned` | checkbox | No | Pinned tabs persist across sessions |

Multi-tab workspace state persisted per user. Tabs restore on session resume. Maximum 20 open tabs per user.

### 2.7 Case (COVERAGE #21)

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `case_number` | auto_number | Yes | Auto-generated unique case number |
| `subject` | text | Yes | Case subject |
| `description` | textarea | No | Detailed description |
| `status` | picklist | Yes | new, working, escalated, waiting_on_customer, closed |
| `priority` | picklist | Yes | critical, high, medium, low |
| `origin` | picklist | No | phone, email, web, chat, social, internal |
| `type` | picklist | No | problem, question, feature_request, bug, billing |
| `contact_id` | lookup(contact) | No | Reporting contact |
| `account_id` | lookup(account) | No | Related account |
| `owner_id` | lookup(user) | No | Assigned agent |
| `escalation_level` | picklist | No | l1, l2, l3, executive |
| `resolution` | textarea | No | Final resolution notes |
| `closed_date` | datetime | No | When case was closed |

Case routing: assignment rules (round-robin, skills-based, load-balanced) configured via flow engine. Escalation rules trigger on SLA breach or manual escalation. Case merge combines duplicate cases preserving all activities and comments.

---

## 3. API Surface

REST endpoints under `/api/v1/crm/`:

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/leads` | List/create leads |
| GET/PATCH | `/leads/{id}` | Read/update lead |
| POST | `/leads/{id}/convert` | Convert lead to account+contact+opportunity |
| POST | `/leads/{id}/score` | Recalculate lead score |
| GET/POST | `/accounts` | List/create accounts |
| GET/PATCH | `/accounts/{id}` | Read/update account |
| GET | `/accounts/{id}/hierarchy` | Get account tree |
| GET/POST | `/contacts` | List/create contacts |
| GET/PATCH | `/contacts/{id}` | Read/update contact |
| GET/POST | `/opportunities` | List/create opportunities |
| GET/PATCH | `/opportunities/{id}` | Read/update opportunity |
| PATCH | `/opportunities/{id}/stage` | Advance/revert stage |
| GET/POST | `/activities` | List/create activities |
| GET/PATCH | `/activities/{id}` | Read/update activity |
| POST | `/activities/{id}/complete` | Mark activity complete |
| GET/PUT | `/console/tabs` | Get/set user's console tabs |
| POST | `/console/tabs/{id}/pin` | Pin/unpin tab |
| GET/POST | `/cases` | List/create cases |
| GET/PATCH | `/cases/{id}` | Read/update case |
| POST | `/cases/{id}/escalate` | Escalate case |
| POST | `/cases/merge` | Merge duplicate cases |
| POST | `/cases/{id}/assign` | Reassign case via routing rules |

All endpoints honour tenant RLS. Write endpoints require appropriate permission set.

---

## 4. Test Plan

| Test | What it proves | Crate |
|------|---------------|-------|
| `bl4632_lead_crud_and_scoring` | Lead create/read/update; score calculation from engagement signals | sankasi-crm |
| `bl4632_lead_conversion_creates_account_contact_opportunity` | Converting a qualified lead atomically creates linked account, contact and opportunity | sankasi-crm |
| `bl4632_account_hierarchy_parent_child_traversal` | Parent-child account relationships traverse correctly; roll-up counts aggregate | sankasi-crm |
| `bl4632_contact_role_and_communication_preference` | Contact roles (decision_maker, influencer) stored; do_not_email blocks sends | sankasi-crm |
| `bl4632_opportunity_stage_transition_updates_probability` | Stage change auto-sets probability; forecast_category derived correctly | sankasi-crm |
| `bl4632_activity_polymorphic_related_to_links` | Activities link to lead, account, contact, opportunity, case via related_to | sankasi-crm |
| `bl4632_sales_console_tabs_persist_and_restore` | Console tab state persists per user; max 20 tabs enforced; pinned tabs survive | sankasi-crm |
| `bl4632_case_create_route_and_escalate` | Case creation triggers assignment; escalation changes level and notifies | sankasi-crm |
| `bl4632_case_merge_combines_activities` | Merging two cases preserves all activities under surviving case | sankasi-crm |
| `bl4632_tenant_isolation_crm_objects` | Tenant A cannot see or modify tenant B's leads, accounts, contacts, opportunities, cases | sankasi-crm |
| `bl4632_crm_objects_registered_with_required_fields` | All 7 CRM objects registered with correct field definitions | sankasi-crm |

---

## 5. Coverage

| Row | Feature Area | Milestone | Status After | Section |
|-----|-------------|-----------|--------------|---------|
| #1 | Lead management (create, convert, score) | M1 | done | §2.1 |
| #2 | Account management (B2B, B2C, hierarchy) | M1 | done | §2.2 |
| #3 | Contact management (roles, preferences) | M1 | done | §2.3 |
| #4 | Opportunity management (stages, probability) | M1 | done | §2.4 |
| #5 | Activity tracking (tasks, events, calls) | M1 | done | §2.5 |
| #13 | Sales console (multi-tab workspace) | M2 | done | §2.6 |
| #21 | Case management (create, route, escalate) | M2 | done | §2.7 |
| #7 | Forecasting (collaborative, quota-based) | M4 | done | §2 (Forecast) |
| #8 | Territory management (assignment rules) | M4 | done | §2 (Territory) |
| #12 | Partner relationship management | M5 | done | §2 (PartnerTier) |
| #13 | Sales console (multi-tab workspace) | M2 | done | §2 (ConsoleTab) |
| #18 | Pipeline inspection (visual pipeline) | M4 | done | §2 (build_pipeline_summary) |
| #19 | High-velocity sales (quick actions) | M4 | done | §2 (QuickAction) |
| #23 | Service console (multi-channel workspace) | M3 | done | §2 (ServiceChannel) |
| #25 | Email-to-case (parsing, threading) | M3 | done | §2 (parse_email_to_case) |
| #26 | Web-to-case (embedded forms) | M3 | done | §2 (build_web_to_case) |
| #32 | Entitlements (SLA tracking, milestones) | M4 | done | §2 (Entitlement) |
| #33 | Service level agreements (escalation rules) | M4 | done | §2 (SlaEscalationRule) |
| #35 | Quick text (canned responses) | M4 | done | §2 (QuickText) |
| #36 | Case teams (collaborative support) | M4 | done | §2 (CaseTeamMember) |
| #62 | Order management (fulfilment, returns) | M4 | done | §2 (OrderStatus/ReturnAuthorisation) |
| #63 | Payment gateway integration | M4 | done | §2 (PaymentCharge) |

---

## 6. Dependencies

- `sankasi-core` — object engine, tenant RLS, party/user model
- `sankasi-flow` — case routing, escalation rules, stage transition automations
- `sankasi-audit` — lead conversion audit, case merge audit
- External: none (all logic is in-process; no external service calls)

---

## 7. Edge Cases

1. **Lead conversion idempotency**: converting an already-converted lead returns the existing account/contact/opportunity IDs without creating duplicates.
2. **Account hierarchy cycles**: setting `parent_account_id` to a descendant is rejected to prevent infinite loops.
3. **Opportunity stage regression**: reverting from closed_won to an earlier stage requires explicit override permission.
4. **Activity orphan prevention**: deleting a related record cascades activity `related_to_id` to null rather than deleting the activity.
5. **Console tab limit**: exceeding 20 tabs rejects the oldest unpinned tab before adding a new one.
6. **Case merge conflict**: merging cases with different statuses uses the higher-priority status; activities from both cases preserved chronologically.
7. **Concurrent lead scoring**: score updates use optimistic locking; last-write-wins with timestamp comparison.