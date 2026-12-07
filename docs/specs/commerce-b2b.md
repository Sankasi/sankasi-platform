# B2B Commerce (BL4595)

## Overview

B2B storefront commerce for the Sankasi Platform: catalogue built from price
books, customer-specific pricing overrides, shopping cart, and checkout that
creates a `SalesOrder` (BL4573) with tax computed via the country pack.

## Data Model

All tables are tenant-scoped (`tenant_id UUID NOT NULL`) with row-level
security enforced at the database level.

### `commerce_price_books`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| name | TEXT NOT NULL | e.g. "Standard", "VIP" |
| currency | TEXT NOT NULL | ISO 4217 |
| active | BOOLEAN | default true |
| created_at | TIMESTAMPTZ | |

### `commerce_catalogue_items`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| sku | TEXT NOT NULL | unique per tenant |
| name | TEXT NOT NULL | |
| description | TEXT | |
| unit_of_measure | TEXT NOT NULL | e.g. "ea", "kg" |
| category | TEXT | optional grouping |
| active | BOOLEAN | default true |
| created_at | TIMESTAMPTZ | |

### `commerce_price_book_entries`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| price_book_id | UUID FK | |
| catalogue_item_id | UUID FK | |
| unit_price | DECIMAL(18,4) NOT NULL | |
| min_quantity | DECIMAL(18,4) | tier threshold, default 1 |
| valid_from | TIMESTAMPTZ | |
| valid_until | TIMESTAMPTZ | nullable = open-ended |

### `commerce_customer_prices`

Customer-specific price overrides that take precedence over price book entries.

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| account_id | UUID NOT NULL | CRM Account |
| catalogue_item_id | UUID FK | |
| unit_price | DECIMAL(18,4) NOT NULL | override price |
| min_quantity | DECIMAL(18,4) | tier threshold, default 1 |
| valid_from | TIMESTAMPTZ | |
| valid_until | TIMESTAMPTZ | nullable = open-ended |

### `commerce_carts`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| tenant_id | UUID NOT NULL | RLS |
| account_id | UUID NOT NULL | |
| status | TEXT NOT NULL | active / checked_out / abandoned |
| created_at | TIMESTAMPTZ | |
| updated_at | TIMESTAMPTZ | |

### `commerce_cart_lines`

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| cart_id | UUID FK | |
| catalogue_item_id | UUID FK | |
| quantity | DECIMAL(18,4) NOT NULL | |
| unit_price | DECIMAL(18,4) NOT NULL | resolved at add-to-cart time |
| line_net | DECIMAL(18,4) NOT NULL | quantity × unit_price |

## API Surface

### Catalogue

- `GET /api/v1/commerce/catalogue` — list active items (paginated, filterable by category)
- `GET /api/v1/commerce/catalogue/:id` — item detail with effective price for requesting account

### Price Books

- `POST /api/v1/commerce/price-books` — create
- `GET /api/v1/commerce/price-books` — list
- `POST /api/v1/commerce/price-books/:id/entries` — add entry
- `DELETE /api/v1/commerce/price-books/:id/entries/:entry_id` — remove entry

### Customer Pricing

- `POST /api/v1/commerce/customer-prices` — set override
- `GET /api/v1/commerce/customer-prices?account_id=:id` — list overrides for account
- `DELETE /api/v1/commerce/customer-prices/:id` — remove override

### Cart

- `POST /api/v1/commerce/cart` — create or get active cart for account
- `POST /api/v1/commerce/cart/:id/lines` — add line item
- `PATCH /api/v1/commerce/cart/:id/lines/:line_id` — update quantity
- `DELETE /api/v1/commerce/cart/:id/lines/:line_id` — remove line
- `GET /api/v1/commerce/cart/:id` — cart detail with totals

### Checkout

- `POST /api/v1/commerce/cart/:id/checkout` — convert cart to SalesOrder (BL4573), apply tax via country pack, return order ID

## Price Resolution

For a given (account, catalogue_item, quantity):

1. Check `commerce_customer_prices` for an active override matching account + item + quantity tier.
2. If no override, check `commerce_price_book_entries` for the account's assigned price book(s), matching item + quantity tier, picking the lowest valid price.
3. If no price book entry, return error (item not available for this customer).

Quantity tiers: find the entry with the highest `min_quantity` ≤ requested quantity.

## Tax Delegation

Checkout computes tax by calling the tenant's country pack (via `sankasi-packs`).
The commerce crate never contains country-specific tax logic. It passes the
order's ship-to address and line items to the pack's tax engine and receives
back per-line tax amounts and the total tax.

## Test Plan

| Test ID | Description |
|---------|-------------|
| bl4595_create_catalogue_item | Create and retrieve a catalogue item |
| bl4595_create_price_book | Create a price book with entries |
| bl4595_price_book_entry_tiers | Quantity tier resolution picks correct price |
| bl4595_customer_price_override | Customer-specific price takes precedence |
| bl4595_customer_price_tier | Customer price tier resolution |
| bl4595_resolve_price_no_match | Returns error when no price available |
| bl4595_cart_add_line | Add item to cart with resolved price |
| bl4595_cart_update_quantity | Update line quantity recalculates net |
| bl4595_cart_remove_line | Remove line from cart |
| bl4595_cart_totals | Cart subtotal computed correctly |
| bl4595_checkout_creates_sales_order | Checkout produces a valid SalesOrder |
| bl4595_checkout_tax_delegation | Tax amount comes from country pack callback |
| bl4595_checkout_clears_cart | Cart status changes to checked_out after checkout |
| bl4595_empty_cart_checkout_rejected | Cannot checkout an empty cart |
| bl4595_multiple_price_books_lowest_wins | Lowest price across multiple books selected |
| bl4595_expired_price_excluded | Expired price entries are skipped |
| bl4595_currency_propagation | Cart and order carry price book currency |
| bl4595_catalogue_filter_by_category | Category filter returns subset |
| bl4595_inactive_item_excluded | Inactive items excluded from catalogue |
| bl4595_checkout_preserves_line_conditions | SalesOrder lines carry pricing conditions |

## Coverage

| Area | Coverage |
|------|----------|
| Catalogue CRUD | ✓ |
| Price book management | ✓ |
| Price book entry tiers | ✓ |
| Customer-specific pricing | ✓ |
| Price resolution algorithm | ✓ |
| Cart operations | ✓ |
| Cart totals | ✓ |
| Checkout → SalesOrder | ✓ |
| Tax delegation | ✓ |
| Empty cart rejection | ✓ |
| Multi-book lowest price | ✓ |
| Expiry filtering | ✓ |
| Currency propagation | ✓ |
| Category filtering | ✓ |
| Tenant isolation (RLS) | ✓ (schema-level) |