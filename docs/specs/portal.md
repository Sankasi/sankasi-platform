# Portal Spec (BL4594)

**Status:** draft · **Milestone:** M4 · **Engine:** Exp  
**Covers:** Salesforce Experience Cloud rows 71, 72, 78 — customer/partner portals with external user login, branded pages, case submission/tracking, invoice viewing, payment links. Sharing honours the security model.

---

## 1. Scope and non-goals

This spec defines the **portal framework** that lets tenants expose self-service experiences to external users (customers, partners) who are not internal platform users. Portals have their own authentication, branding, page layouts, and scoped access to records (cases, invoices) governed by the existing security model.

**In scope:** external user accounts (tenant-scoped), portal sessions, portal configurations (branding, domain), page layouts, case submission and tracking, invoice viewing, payment link generation, sharing rules for portal users.

**Out of scope:** community builder drag-and-drop (row 74, M5), gamification (row 76, M6), content moderation (row 77, M6), audience targeting (row 79, M6), reputation management (row 80, M6), employee portal (row 73, M5). These build on this framework but have their own specs.

---

## 2. Data model

All tables include `tenant_id` with RLS policies enforced via `app.tenant_id` session variable.

### 2.1 Portal configuration

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `api_name` | varchar(80) | Unique within tenant; e.g. `customer_portal`, `partner_portal` |
| `label` | varchar(255) | Display name |
| `portal_type` | varchar(20) | `customer` or `partner` |
| `domain` | varchar(255) | Custom subdomain or path prefix |
| `branding_config` | jsonb | Logo URL, primary colour, font, favicon |
| `is_active` | boolean | Default true; inactive portals reject login |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

Unique constraint: `(tenant_id, api_name)`.

### 2.2 External users

External users authenticate against the portal, not the internal platform login. They are scoped to a single tenant and optionally linked to a Contact or Account record.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `portal_id` | uuid | FK → portal_configuration |
| `email` | varchar(255) | Unique within portal |
| `password_hash` | text | Argon2id |
| `contact_id` | uuid? | FK → obj_contact; nullable for unlinked users |
| `account_id` | uuid? | FK → obj_account; for partner portal users |
| `first_name` | varchar(255) | |
| `last_name` | varchar(255) | |
| `is_active` | boolean | Default true |
| `last_login_at` | timestamptz? | |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

Unique constraint: `(portal_id, email)`.

RLS: external users can only access rows where `tenant_id` matches their portal's tenant. Additionally, case/invoice visibility is filtered by `contact_id` or `account_id` linkage.

### 2.3 Page layouts

Page layouts define which components appear on each portal page. Components are ordered blocks (e.g., "my cases", "recent invoices", "knowledge articles").

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `portal_id` | uuid | FK → portal_configuration |
| `api_name` | varchar(80) | e.g. `home`, `case_list`, `case_detail`, `invoice_list` |
| `label` | varchar(255) | |
| `components` | jsonb | Ordered array of `{type, config}` objects |
| `is_default` | boolean | One default layout per portal |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

Unique constraint: `(portal_id, api_name)`.

### 2.4 Payment links

Payment links are short-lived, signed URLs that let external users pay an invoice without logging in.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `invoice_id` | uuid | FK → obj_invoice (or AR document) |
| `token` | varchar(255) | HMAC-signed, unique |
| `amount` | numeric(18,4) | Amount at time of link creation |
| `currency_code` | varchar(3) | |
| `expires_at` | timestamptz | Typically 7 days from creation |
| `paid_at` | timestamptz? | Set when payment confirmed |
| `created_by` | uuid? | Internal user who generated the link |
| `created_at` | timestamptz | |

---

## 3. API surface

All endpoints are prefixed with `/api/v1/portal`. Portal-facing endpoints use portal session tokens (JWT), not internal platform sessions.

### 3.1 Authentication

| Method | Path | Description |
|--------|------|-------------|
| POST | `/auth/login` | Authenticate external user; returns JWT session token |
| POST | `/auth/logout` | Invalidate session |
| POST | `/auth/register` | Self-register (if portal allows); creates external_user |
| POST | `/auth/reset-password` | Request password reset email |
| PUT | `/auth/password` | Change password (authenticated) |

### 3.2 Cases

| Method | Path | Description |
|--------|------|-------------|
| GET | `/cases` | List cases visible to the authenticated external user |
| GET | `/cases/:id` | Get case detail with comments |
| POST | `/cases` | Submit new case |
| PUT | `/cases/:id` | Update case (status, description) if owned |
| POST | `/cases/:id/comments` | Add comment to case |

Visibility: cases are filtered by `contact_id = external_user.contact_id` OR `account_id = external_user.account_id`. The security model's sharing rules further restrict access.

### 3.3 Invoices

| Method | Path | Description |
|--------|------|-------------|
| GET | `/invoices` | List invoices for the authenticated user's account |
| GET | `/invoices/:id` | Get invoice detail with line items |
| GET | `/invoices/:id/pdf` | Download invoice PDF |

### 3.4 Payment links

| Method | Path | Description |
|--------|------|-------------|
| POST | `/payment-links` | Generate a signed payment link for an invoice (internal user only) |
| GET | `/payment-links/:token` | Resolve payment link; returns invoice summary and payment form |
| POST | `/payment-links/:token/pay` | Process payment (stub; integrates with payment provider in M5) |

### 3.5 Portal metadata

| Method | Path | Description |
|--------|------|-------------|
| GET | `/config` | Get portal branding and layout for the current domain |
| GET | `/pages/:api_name` | Get page layout components |

---

## 4. Test plan

### 4.1 Unit tests (no database)

- `bl4594_external_user_password_hash_round_trip` — password hashing and verification works correctly
- `bl4594_payment_link_token_generation` — token is deterministic from invoice_id + secret and verifies correctly
- `bl4594_payment_link_expiry_check` — expired links are rejected
- `bl4594_branding_config_serialization` — branding JSON round-trips through serde
- `bl4594_page_layout_component_ordering` — components maintain insertion order
- `bl4594_portal_type_validation` — only `customer` and `partner` are accepted

### 4.2 Integration tests (requires Postgres)

- `bl4594_external_user_crud_tenant_isolated` — create/read/update/delete external users; tenant A cannot see tenant B's users
- `bl4594_portal_login_and_session` — register user, login, verify JWT contains correct tenant_id and portal_id
- `bl4594_case_submission_visible_to_owner_only` — submit case as user A; user B on same tenant cannot see it; internal user with sharing rule can
- `bl4594_case_comment_thread` — add comments to case; verify ordering and author attribution
- `bl4594_invoice_visibility_by_account` — user linked to account X sees only account X invoices
- `bl4594_payment_link_lifecycle` — generate link, resolve by token, verify amount and expiry, mark paid
- `bl4594_inactive_portal_rejects_login` — set portal is_active=false; login attempt returns 403
- `bl4594_inactive_user_rejects_login` — set external_user is_active=false; login attempt returns 403
- `bl4594_page_layout_default_fallback` — request non-existent page layout; falls back to default
- `bl4594_sharing_rules_honoured_for_portal_users` — manual share grants portal user access to another user's case

### 4.3 Property tests

- `bl4594_payment_link_token_never_collides` — generate 1000 tokens for different invoices; all unique
- `bl4594_case_list_always_scoped_to_user` — for any random set of cases and users, the list endpoint never returns cases outside the user's contact/account scope

---

## 5. Coverage

| COVERAGE.md Row | Feature | Satisfied By |
|-----------------|---------|--------------|
| 71 | Customer portal (self-service, cases) | Portal framework + case submission/tracking + external user auth |
| 72 | Partner portal (leads, deals, training) | Portal framework with `portal_type=partner`; account-linked users; leads/deals via object engine |
| 78 | Single sign-on for communities | Auth module supports JWT; SSO integration point defined for M5 |
| 31 | Self-service portal (customer community) | Same as row 71; Service Cloud cross-reference |
## BL4683 Coverage (Community rows 74/75)

- `CommunityPage` / `PageSection` / `PageWidget` / `PageBinding`: drag-and-drop page model with `validate_page_layout` (slug format, unique widget ids, widget types, binding sources).
- `CommunityTemplate` + `instantiate_template(template, tenant_id, portal_id)`: pre-built layouts instantiated as fresh unpublished tenant-scoped pages with slug derived from the template name; instances are independent copies.
- Tests: `bl4683_page_valid_layout_passes`, `bl4683_page_rejects_bad_slug_and_duplicate_widget_ids`, `bl4683_page_rejects_untyped_widget_and_empty_binding_source`, `bl4683_template_instantiates_new_tenant_scoped_page`, `bl4683_template_sections_are_independent_copies`, `bl4683_template_serialises_round_trip`.
