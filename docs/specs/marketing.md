# BL4586: Marketing — Spec

## 1. Overview

The Marketing crate (`sankasi-marketing`) implements Salesforce Marketing Cloud and Pardot (Account Engagement) equivalents on top of the platform object engine, jobs crate and flow engine. All business objects are registered as metadata via `create_object` / `add_field` so that CRUD, RLS, hybrid storage and overflow routing come from the engine itself.

This crate covers:

- **Campaign** — a marketing initiative with start/end dates, budget, expected revenue and members
- **CampaignMember** — links any party (lead or contact) to a campaign with status tracking
- **List** — static or dynamic list of records for targeting
- **Segment** — rule-based audience filter over any object (AND/OR criteria on fields)
- **EmailTemplate** — HTML/text templates with merge-field placeholders (`{{contact.first_name}}`)
- **EmailSend** — queued send record linking template + segment/list + campaign; processed by jobs crate SMTP adapter
- **ConsentRecord** — per-party opt-in/opt-out state per channel (email, sms) with timestamp and source
- **UnsubscribeLog** — immutable audit trail of unsubscribe events (CAN-SPAM, DPDP India compliance)
- **Journey** — basic multi-step automation on the flow engine (trigger → wait → send → decision)

No live SMTP sends occur in tests; the SMTP adapter is trait-based with a mock implementation for test harnesses.

## 2. COVERAGE.md Mapping

| Row | Feature Area | Object(s) | Section |
|-----|-------------|-----------|---------|
| 6 | Campaign management (members, ROI) | Campaign, CampaignMember | §3.1, §3.2 |
| 41 | Email marketing (templates, sends, bounces) | EmailTemplate, EmailSend | §3.5, §3.6 |
| 42 | Journey builder (multi-step automation) | Journey | §3.9 |
| 43 | Audience segmentation (filters, lists) | List, Segment | §3.3, §3.4 |
| 50 | Pardot / Account Engagement (B2B nurture) | Campaign, Journey, ConsentRecord | §3.1, §3.7, §3.9 |
| 156 | Email templates (merge fields, HTML) | EmailTemplate | §3.5 |

Rows 44–49, 51–55 (A/B testing, SMS, push, advertising, social, analytics, Datorama, Interaction Studio, loyalty, referral, event marketing) are out of scope for this milestone.

## 3. Data Model

All objects are tenant-scoped via the object engine's RLS. Fields use standard types: text, lookup, date, datetime, number, currency, picklist, checkbox, textarea, email, url.

### 3.1 Campaign

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Campaign name |
| `campaign_type` | picklist | Yes | email, webinar, event, social, advertising, direct_mail, other |
| `status` | picklist | Yes | planned, in_progress, completed, cancelled |
| `start_date` | date | No | Campaign start date |
| `end_date` | date | No | Campaign end date |
| `budget` | currency | No | Allocated budget |
| `actual_cost` | currency | No | Actual spend to date |
| `expected_revenue` | currency | No | Projected revenue from campaign |
| `description` | textarea | No | Campaign description and goals |
| `owner_id` | lookup(user) | No | Responsible user |
| `parent_campaign_id` | lookup(campaign) | No | Parent for hierarchical campaigns |

ROI calculation: `(sum of won opportunity amounts linked via CampaignMember) - actual_cost`. Computed via roll-up summary field or view.

### 3.2 CampaignMember

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `campaign_id` | lookup(campaign) | Yes | The campaign |
| `party_id` | lookup(party) | Yes | Lead or contact party |
| `status` | picklist | Yes | sent, opened, clicked, responded, converted, declined |
| `responded_date` | datetime | No | When the member took action |
| `first_responded_date` | datetime | No | First response timestamp |
| `has_responded` | checkbox | No | Auto-set when status changes to responded+ |

Duplicate rule: `(tenant_id, campaign_id, party_id)` must be unique.

### 3.3 List

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | List name |
| `list_type` | picklist | Yes | static, dynamic |
| `source_object` | text | No | Object API name for dynamic lists (e.g. "lead", "contact") |
| `filter_criteria` | textarea | No | JSON-encoded filter rules for dynamic lists |
| `member_count` | number | No | Cached count (refreshed on query) |
| `description` | textarea | No | Purpose and notes |
| `owner_id` | lookup(user) | No | List owner |

Static lists store explicit party IDs in a junction object `ListMember(list_id, party_id)`. Dynamic lists evaluate `filter_criteria` at query time against the source object.

### 3.4 Segment

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Segment name |
| `source_object` | text | Yes | Object API name to filter |
| `criteria` | textarea | Yes | JSON-encoded AND/OR tree of field conditions |
| `is_active` | checkbox | No | Whether segment is available for sends |
| `last_evaluated_at` | datetime | No | Last time member set was refreshed |
| `description` | textarea | No | Segment purpose |

Criteria format: `{"op": "and", "conditions": [{"field": "email_opt_in", "op": "=", "value": true}, {"field": "country", "op": "in", "value": ["US", "IN"]}]}`. Evaluated server-side; results cached with TTL.

### 3.5 EmailTemplate

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Template name |
| `subject` | text | Yes | Subject line (supports merge fields) |
| `html_body` | textarea | Yes | HTML content with merge-field placeholders |
| `text_body` | textarea | No | Plain-text fallback |
| `from_name` | text | No | Sender display name |
| `from_email` | email | No | Sender address (defaults to tenant config) |
| `reply_to` | email | No | Reply-to address |
| `is_active` | checkbox | No | Available for sends |
| `description` | textarea | No | Template purpose |

Merge fields: `{{object.field_name}}` syntax. Resolved at send time against each recipient record. Supported objects: contact, lead, account, campaign, custom objects. Unresolvable fields render as empty string (never expose raw placeholder).

### 3.6 EmailSend

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `template_id` | lookup(email_template) | Yes | Template to send |
| `segment_id` | lookup(segment) | No | Target segment (mutually exclusive with list_id) |
| `list_id` | lookup(list) | No | Target list (mutually exclusive with segment_id) |
| `campaign_id` | lookup(campaign) | No | Associated campaign for tracking |
| `status` | picklist | Yes | queued, sending, completed, failed, cancelled |
| `scheduled_at` | datetime | No | Future send time (null = immediate on queue) |
| `sent_count` | number | No | Successfully delivered count |
| `failed_count` | number | No | Delivery failure count |
| `opened_count` | number | No | Unique opens tracked |
| `clicked_count` | number | No | Unique clicks tracked |
| `created_by` | lookup(user) | No | User who scheduled the send |

Processing: on create with status=queued, a job is enqueued via the jobs crate. The SMTP adapter trait (`SmtpSender`) handles delivery; tests use `MockSmtpSender` that records calls without network I/O. Each recipient generates an `EmailSendEvent` child record (sent, bounced, opened, clicked, unsubscribed).

### 3.7 ConsentRecord

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `party_id` | lookup(party) | Yes | The person |
| `channel` | picklist | Yes | email, sms, phone, post |
| `consent_status` | picklist | Yes | opted_in, opted_out, unknown |
| `consented_at` | datetime | Yes | When consent was recorded |
| `consent_source` | picklist | Yes | form, import, api, manual, preference_center |
| `consent_text` | textarea | No | Exact wording presented to user |
| `ip_address` | text | No | IP at time of consent (audit) |
| `expires_at` | datetime | No | Consent expiry (GDPR/DPDP reconfirmation) |

Enforcement: `EmailSend` processing checks `ConsentRecord` for each recipient. If `consent_status != opted_in` for channel=email, the send is skipped and logged. This satisfies CAN-SPAM §7704(a)(3) and DPDP India §6(1) consent requirements.

### 3.8 UnsubscribeLog

Immutable append-only audit trail.

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `party_id` | lookup(party) | Yes | Who unsubscribed |
| `channel` | picklist | Yes | email, sms |
| `unsubscribed_at` | datetime | Yes | Timestamp |
| `source` | picklist | Yes | link_click, preference_center, complaint, manual |
| `campaign_id` | lookup(campaign) | No | Campaign that triggered unsubscribe |
| `email_send_id` | lookup(email_send) | No | Specific send that triggered it |
| `reason` | text | No | Optional reason provided |

On insert, automatically sets matching `ConsentRecord.consent_status = opted_out`. Every outbound email must include an unsubscribe link (CAN-SPAM §7704(a)(3)(B)); the link routes to a preference-center endpoint that creates this record.

### 3.9 Journey

Basic multi-step automation built on the flow engine (BL4544).

| Field API Name | Type | Required | Description |
|---------------|------|----------|-------------|
| `name` | text | Yes | Journey name |
| `entry_segment_id` | lookup(segment) | Yes | Audience entering the journey |
| `flow_definition_id` | lookup(flow_definition) | Yes | Flow engine definition driving steps |
| `status` | picklist | Yes | draft, active, paused, completed |
| `entry_count` | number | No | Total entrants |
| `completion_count` | number | No | Completed all steps |
| `created_by` | lookup(user) | No | Journey designer |
| `description` | textarea | No | Journey purpose and notes |

Steps are defined in the referenced `flow_definition`: entry trigger → wait duration → email send → decision split (based on open/click/no-response) → next step. Journey runner polls for eligible entrants and advances them through flow nodes. Consent is checked at each send step.

## 4. API Surface

REST endpoints under `/api/v1/marketing/`:

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/campaigns` | List/create campaigns |
| GET/PATCH | `/campaigns/{id}` | Read/update campaign |
| POST | `/campaigns/{id}/members` | Add members to campaign |
| GET/POST | `/lists` | List/create lists |
| POST | `/lists/{id}/evaluate` | Refresh dynamic list members |
| GET/POST | `/segments` | List/create segments |
| POST | `/segments/{id}/evaluate` | Evaluate segment, return matching party IDs |
| GET/POST | `/email-templates` | List/create templates |
| POST | `/email-templates/{id}/preview` | Render template with sample record |
| POST | `/email-sends` | Queue a send (creates job) |
| GET | `/email-sends/{id}/events` | Delivery/open/click/unsubscribe events |
| GET/POST | `/consent` | Query/record consent |
| POST | `/unsubscribe` | Record unsubscribe (public endpoint) |
| GET/POST | `/journeys` | List/create journeys |
| POST | `/journeys/{id}/activate` | Activate journey |

All endpoints honour tenant RLS. Write endpoints require appropriate permission set.

## 5. Edge Cases

1. **Double opt-in**: when `consent_source = form`, optionally send confirmation email before setting `opted_in`. Configurable per tenant.
2. **Suppression lists**: global blocklist (hard bounces, spam complaints) checked before every send, independent of consent.
3. **Time-zone-aware scheduling**: `EmailSend.scheduled_at` stored as UTC; delivery respects recipient's timezone if known, else tenant default.
4. **Merge field resolution failure**: unresolvable fields render as empty string; never expose `{{...}}` raw. Logged as warning on `EmailSendEvent`.
5. **Concurrent consent updates**: last-write-wins with timestamp comparison; both writes create `UnsubscribeLog` entries for audit.
6. **Journey re-entry**: configurable per journey (allow once, allow always, deny). Default: deny.
7. **Large segment evaluation**: segments > 10k members evaluated in batches via jobs crate to avoid request timeouts.
8. **SMTP adapter isolation**: production uses real SMTP; tests inject `MockSmtpSender` via dependency injection. No network I/O in test suite.

## 6. Test Plan

| Test | What it proves | Crate |
|------|---------------|-------|
| `bl4586_campaign_crud_tenant_isolated` | Campaign CRUD works; tenant A cannot see tenant B's campaigns | sankasi-marketing |
| `bl4586_campaign_member_duplicate_rejected` | Same party cannot be added twice to same campaign | sankasi-marketing |
| `bl4586_segment_evaluation_filters_correctly` | Segment criteria match expected parties | sankasi-marketing |
| `bl4586_email_template_merge_fields_resolved` | Merge fields replaced with record values; missing fields → empty | sankasi-marketing |
| `bl4586_email_send_enqueues_job` | Creating EmailSend with status=queued enqueues a job | sankasi-marketing |
| `bl4586_smtp_adapter_mock_records_sends` | MockSmtpSender captures sends without network I/O | sankasi-marketing |
| `bl4586_consent_blocks_send_when_opted_out` | EmailSend skips recipients with consent_status=opted_out | sankasi-marketing |
| `bl4586_unsubscribe_sets_opted_out` | UnsubscribeLog insert flips ConsentRecord to opted_out | sankasi-marketing |
| `bl4586_unsubscribe_link_present_in_html` | Every rendered email contains unsubscribe URL | sankasi-marketing |
| `bl4586_journey_activates_and_tracks_entrants` | Journey activation starts flow; entry/completion counts update | sankasi-marketing |
| `bl4586_list_static_members_persist` | Static list add/remove members persists across queries | sankasi-marketing |
| `bl4586_can_spam_compliance_headers` | Sent emails include List-Unsubscribe header and physical address | sankasi-marketing |

## 7. SQL Sketch (RLS Policies)

```sql
-- All marketing tables include tenant_id column.
-- RLS policies follow the platform pattern:
ALTER TABLE marketing_campaign ENABLE ROW LEVEL SECURITY;
CREATE POLICY marketing_campaign_tenant_isolation ON marketing_campaign
  USING (tenant_id = current_setting('app.tenant_id')::uuid);

-- Same pattern for: marketing_campaign_member, marketing_list,
-- marketing_list_member, marketing_segment, marketing_email_template,
-- marketing_email_send, marketing_email_send_event, marketing_consent_record,
-- marketing_unsubscribe_log, marketing_journey.
```

## 8. Dependencies

- `sankasi-core` — object engine, party model, tenant RLS
- `sankasi-jobs` — email send queue, segment batch evaluation
- `sankasi-flow` — journey step execution
- `sankasi-audit` — unsubscribe and consent change logging
- External: SMTP relay (production only; mocked in tests)