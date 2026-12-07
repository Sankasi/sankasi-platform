# CPQ / Revenue Spec (BL4587)

**Status:** draft · **Milestone:** M5 · **Engine:** ERP  
**Covers:** Salesforce CPQ / Revenue Cloud equivalent — product configurator rules (bundles, options, constraints), price rules and discount schedules, approval of discounts through the flow engine, quote documents (PDF rendering), and subscriptions with renewals.

---

## 1. Scope and non-goals

This spec defines the **CPQ (Configure-Price-Quote) and Revenue** subsystem that manages product configuration, pricing, quoting, and subscription lifecycle.

**In scope:** product catalog with bundles/options/constraints, price rules (tiered, volume, contractual), discount schedules, discount approval via flow engine, quote generation with line items, subscription management with renewals and amendments.

**Out of scope:** revenue recognition (M6), billing/invoicing (handled by ledger AR), payment processing, e-commerce storefront, partner portal. These reference CPQ tables but have their own specs.

---

## 2. Data Model

All tables carry `tenant_id` (uuid) with Postgres RLS. Every write is audited via the audit crate.

### 2.1 Product

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `product_code` | text | Unique SKU per tenant |
| `name` | text | Display name |
| `description` | text? | Long description |
| `family` | text? | Product family grouping |
| `is_active` | bool | Can be deactivated without deletion |
| `is_bundle` | bool | True if this product contains child options |
| `subscription_term_months` | int? | Default subscription term (null = one-time) |
| `sort_order` | int | Display ordering within family |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 Product Option

A child product that can be included in a bundle parent.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `parent_product_id` | uuid | FK → product (the bundle) |
| `child_product_id` | uuid | FK → product (the option) |
| `min_quantity` | decimal | Minimum required (0 = optional) |
| `max_quantity` | decimal? | Maximum allowed (null = unlimited) |
| `default_quantity` | decimal | Pre-selected quantity |
| `is_required` | bool | Must be included in configuration |
| `sort_order` | int | Display order within bundle |

### 2.3 Product Constraint

Rules that validate or restrict product configurations.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `constraint_type` | enum | `requires`, `excludes`, `quantity_range` |
| `source_product_id` | uuid | FK → product |
| `target_product_id` | uuid? | FK → product (null for quantity_range on source) |
| `min_qty` | decimal? | For quantity_range |
| `max_qty` | decimal? | For quantity_range |
| `error_message` | text | User-facing validation message |

### 2.4 Price Rule

Determines unit price based on conditions.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `product_id` | uuid | FK → product |
| `rule_type` | enum | `flat`, `tiered`, `volume`, `contractual` |
| `currency_code` | text | ISO 4217 |
| `base_price` | decimal | Flat price (for rule_type=flat) |
| `tiers` | jsonb | Array of {min_qty, max_qty?, unit_price} for tiered/volume |
| `valid_from` | date | Effective date |
| `valid_to` | date? | Expiry (null = indefinite) |
| `is_active` | bool | |
| `priority` | int | Higher priority wins when multiple match |

### 2.5 Discount Schedule

Pre-defined discount percentages by quantity or amount thresholds.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `name` | text | e.g. "Standard Volume Discount" |
| `discount_type` | enum | `percent`, `amount` |
| `thresholds` | jsonb | Array of {min_value, discount_value} |
| `applies_to` | enum | `quantity`, `amount` |
| `product_family` | text? | Null = applies to all products |
| `is_active` | bool | |

### 2.6 Quote

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `quote_number` | text | Unique auto-generated reference |
| `account_id` | uuid | FK → account (CRM object) |
| `contact_id` | uuid? | FK → contact |
| `status` | enum | `draft`, `pending_approval`, `approved`, `rejected`, `sent`, `accepted`, `expired` |
| `currency_code` | text | ISO 4217 |
| `subtotal` | decimal | Sum of line net amounts |
| `total_discount` | decimal | Sum of line discounts |
| `tax_amount` | decimal | Computed by country pack |
| `grand_total` | decimal | subtotal - total_discount + tax_amount |
| `valid_until` | date | Quote expiry date |
| `approval_process_id` | text? | FK → flow engine approval |
| `notes` | text? | Internal notes |
| `created_by` | uuid | FK → user |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.7 Quote Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `quote_id` | uuid | FK → quote |
| `product_id` | uuid | FK → product |
| `line_number` | int | Sequential |
| `quantity` | decimal | |
| `unit_price` | decimal | Resolved from price rules |
| `list_price` | decimal | Before discount |
| `discount_percent` | decimal | Applied discount % |
| `discount_amount` | decimal | list_price × qty × discount_percent |
| `net_amount` | decimal | (list_price × qty) - discount_amount |
| `subscription_term_months` | int? | Override product default |
| `configuration` | jsonb | Selected options for bundles |
| `description` | text? | Line-level override |

### 2.8 Subscription

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `subscription_number` | text | Unique reference |
| `account_id` | uuid | FK → account |
| `quote_id` | uuid? | FK → originating quote |
| `status` | enum | `active`, `paused`, `cancelled`, `expired`, `renewed` |
| `start_date` | date | |
| `end_date` | date? | Null = open-ended |
| `next_renewal_date` | date? | Auto-computed from term |
| `term_months` | int | Subscription period |
| `auto_renew` | bool | |
| `currency_code` | text | |
| `recurring_amount` | decimal | Per-period charge |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

---

## 3. Configuration Engine

### 3.1 Validation

Pure function: `validate_configuration(product_id, selected_options, constraints) -> Vec<ConstraintViolation>`.

Checks:
1. All required options are present
2. No excluded combinations exist
3. Quantity ranges respected
4. Min/max quantities on options honored

### 3.2 Price Resolution

Pure function: `resolve_price(product_id, quantity, date, price_rules) -> Decimal`.

Resolution order:
1. Active contractual price (highest priority)
2. Volume/tiered price matching quantity
3. Flat base price
4. Returns error if no active rule matches

### 3.3 Discount Application

Pure function: `apply_discount_schedule(line_amount, quantity, schedule) -> (Decimal, Decimal)` returning (discount_amount, effective_percent).

Selects the highest threshold where min_value ≤ applicable metric (quantity or amount).

---

## 4. Approval Integration

Quotes with discounts exceeding configurable thresholds trigger approval via the flow engine (BL4555):

1. When a quote transitions to `pending_approval`, create an `ApprovalRequest` via `ApprovalProcess::new()`
2. Approvers determined by discount percentage tiers (configurable per tenant)
3. Flow engine callback updates quote status on decision
4. Rejected quotes return to `draft` for revision

---

## 5. Quote PDF Rendering

`render_quote_pdf(quote, lines, account) -> Vec<u8>` produces a branded PDF. Uses the reports crate for layout. Includes: header with logo/date/number, account details, line item table, subtotal/discount/tax/total, terms and conditions, validity period.

---

## 6. Subscription Renewals

When `next_renewal_date` arrives:
1. If `auto_renew`: create new subscription record with status `active`, link to original
2. If not auto-renew: set status to `expired`, notify account owner
3. Amendments: create amendment quote linked to subscription, apply changes on acceptance

---

## API Surface

- `create_product(pool, tenant_id, input) -> Result<Uuid>`
- `add_product_option(pool, tenant_id, parent_id, child_id, config) -> Result<Uuid>`
- `add_constraint(pool, tenant_id, constraint) -> Result<Uuid>`
- `validate_configuration(product_id, options, constraints) -> Vec<ConstraintViolation>`
- `upsert_price_rule(pool, tenant_id, rule) -> Result<Uuid>`
- `resolve_price(product_id, quantity, date, rules) -> Result<Decimal>`
- `create_quote(pool, tenant_id, input) -> Result<Uuid>`
- `add_quote_line(pool, tenant_id, quote_id, line) -> Result<Uuid>`
- `submit_quote_for_approval(pool, tenant_id, quote_id, approvers) -> Result<()>`
- `render_quote_pdf(quote, lines, account) -> Result<Vec<u8>>`
- `create_subscription(pool, tenant_id, input) -> Result<Uuid>`
- `process_renewal(pool, tenant_id, subscription_id) -> Result<Uuid>`

---

## Test Plan

### Unit (no database)

| Test | Validates |
|------|-----------|
| `bl4587_validate_config_required_option_missing` | Returns violation when required option absent |
| `bl4587_validate_config_excluded_pair` | Returns violation for excluded combination |
| `bl4587_validate_config_quantity_range` | Enforces min/max on option quantity |
| `bl4587_resolve_price_flat` | Returns base price for flat rule |
| `bl4587_resolve_price_tiered` | Selects correct tier by quantity |
| `bl4587_resolve_price_expired_excluded` | Skips expired rules |
| `bl4587_apply_discount_percent` | Correct percent discount at threshold |
| `bl4587_apply_discount_amount` | Correct fixed-amount discount |
| `bl4587_quote_totals_arithmetic` | Subtotal, discount, grand total consistent |
| `bl4587_subscription_renewal_date` | next_renewal computed correctly from start + term |

### Integration (require Postgres)

| Test | Validates |
|------|-----------|
| `bl4587_full_quote_lifecycle` | Create → add lines → submit → approve → render PDF |
| `bl4587_bundle_configuration_round_trip` | Configure bundle → validate → persist → reload |
| `bl4587_subscription_create_and_renew` | Create subscription → process renewal → verify new record |

---

## Coverage

| Row | Feature | CPQ Component |
|-----|---------|---------------|
| #9 | Quote generation | Quote + QuoteLine models, PDF rendering |
| #11 | Contract management | Subscription model, renewal logic |
| #56 | Product catalogue | Product, ProductOption models |
| #60 | Promotions engine | DiscountSchedule, price rules |
| #68 | Subscription commerce | Subscription model, auto-renew |
| #91 | Product configuration | Constraint engine, bundle options |
| #92 | Price rules | PriceRule model, resolve_price() |
| #93 | Quote templates | render_quote_pdf() |
| #94 | Approval workflows | Flow engine integration for discount approval |
| #96 | Subscription management | Subscription amendments, renewals |

---

## 10. Crate Structure

```
crates/cpq/
├── Cargo.toml
└── src/
    └── lib.rs   # Models, pure functions, DB operations, tests
```

Dependencies: `sankasi-flow`, `sankasi-ledger`, `sqlx`, `uuid`, `serde`, `chrono`, `rust_decimal`, `thiserror`, `tracing`.