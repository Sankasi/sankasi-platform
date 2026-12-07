# Purchasing Spec (BL4577)

**Status:** draft · **Milestone:** M3 · **Engine:** ERP  
**Covers:** SAP MM Purchasing equivalent — requisitions, approval workflows, purchase orders, goods receipts, three-way match feeding AP (BL4575), vendor price lists.

---

## 1. Scope and non-goals

This spec defines the **purchasing subsystem** that manages the procure-to-pay cycle from requisition through goods receipt, feeding into Accounts Payable (BL4575) for bill processing and three-way matching.

**In scope:** purchase requisitions, multi-step approvals via the flow engine (BL4539/BL4555), purchase orders, goods receipts, vendor price lists, integration with AP three-way match.

**Out of scope:** RFQ/bidding (M4), contract management (M4), source determination (M4), QM in procurement/source inspection (M6, COVERAGE row #244), purchase order collaboration/Ariba (M5, COVERAGE row #302), policy enforcement/spend limits beyond approval thresholds (M5, COVERAGE row #309). These reference purchasing tables but have their own specs.

---

## 2. Data Model

### 2.1 Purchase Requisition

A **requisition** (`purchase_requisition`) is an internal request to purchase goods or services. It must be approved before a purchase order can be created.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `req_number` | text | Unique auto-generated reference per tenant |
| `requester_id` | uuid | FK → user who created the requisition |
| `department_id` | uuid? | FK → department/cost centre |
| `status` | enum | `draft`, `pending_approval`, `approved`, `rejected`, `cancelled`, `converted` |
| `priority` | enum | `low`, `medium`, `high`, `urgent` |
| `requested_date` | date | When goods/services are needed |
| `description` | text | Free-form justification |
| `total_amount` | decimal | Sum of line amounts |
| `currency_code` | text | ISO 4217 currency code |
| `approval_process_id` | text? | FK → flow engine approval process |
| `created_at` | timestamptz | Immutable after creation |
| `updated_at` | timestamptz | Last modification timestamp |

### 2.2 Requisition Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `requisition_id` | uuid | FK → purchase_requisition |
| `line_number` | int | Sequential within requisition |
| `item_description` | text | What is being requested |
| `quantity` | decimal | Requested quantity |
| `unit_price` | decimal | Estimated unit price (from vendor price list if available) |
| `amount` | decimal | quantity × unit_price |
| `vendor_id` | uuid? | Suggested vendor (optional at requisition stage) |
| `gl_account_code` | text? | Expense account to charge |
| `cost_centre_id` | uuid? | Cost centre override |

### 2.3 Purchase Order

A **purchase order** (`purchase_order`) is a legally binding commitment to a vendor, created from an approved requisition.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `po_number` | text | Unique auto-generated PO reference |
| `requisition_id` | uuid? | FK → purchase_requisition (nullable for direct POs) |
| `vendor_id` | uuid | FK → vendor/account |
| `buyer_id` | uuid | FK → user who created the PO |
| `status` | enum | `draft`, `sent`, `acknowledged`, `partially_received`, `received`, `closed`, `cancelled` |
| `order_date` | date | Date PO was issued |
| `expected_delivery_date` | date? | Vendor-promised delivery date |
| `currency_code` | text | ISO 4217 |
| `total_amount` | decimal | Sum of line amounts |
| `tax_amount` | decimal | Total tax (computed by country pack) |
| `grand_total` | decimal | total_amount + tax_amount |
| `payment_terms` | text? | e.g. "Net 30" |
| `shipping_address_id` | uuid? | FK → address |
| `notes` | text? | Internal notes |
| `created_at` | timestamptz | Immutable after creation |
| `updated_at` | timestamptz | Last modification |

### 2.4 Purchase Order Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `purchase_order_id` | uuid | FK → purchase_order |
| `line_number` | int | Sequential within PO |
| `requisition_line_id` | uuid? | FK → requisition_line (traceability) |
| `item_description` | text | Goods/services description |
| `quantity_ordered` | decimal | Ordered quantity |
| `quantity_received` | decimal | Cumulative received (updated by goods receipts) |
| `unit_price` | decimal | Agreed price per unit |
| `amount` | decimal | quantity_ordered × unit_price |
| `tax_rate` | decimal | Tax rate applied (from country pack) |
| `tax_amount` | decimal | Line tax amount |
| `gl_account_code` | text | Expense/inventory account |
| `vendor_item_code` | text? | Vendor's own SKU |
| `delivery_date` | date? | Expected delivery for this line |

### 2.5 Goods Receipt

A **goods receipt** (`goods_receipt`) records physical receipt of goods against a PO. Multiple partial receipts are supported.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `grn_number` | text | Unique auto-generated GRN reference |
| `purchase_order_id` | uuid | FK → purchase_order |
| `received_by` | uuid | FK → user who recorded receipt |
| `receipt_date` | date | Physical receipt date |
| `warehouse_id` | uuid? | Receiving location |
| `notes` | text? | Damage notes, discrepancies |
| `created_at` | timestamptz | Immutable |

### 2.6 Goods Receipt Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `goods_receipt_id` | uuid | FK → goods_receipt |
| `po_line_id` | uuid | FK → purchase_order_line |
| `quantity_received` | decimal | Quantity received in this receipt |
| `quantity_accepted` | decimal | Quantity accepted (may differ if QC rejects some) |
| `batch_number` | text? | Batch/lot tracking |

### 2.7 Vendor Price List

A **vendor price list** (`vendor_price_list`) stores pre-negotiated prices for items from specific vendors, used to auto-populate requisition and PO line prices.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `vendor_id` | uuid | FK → vendor/account |
| `item_code` | text | Item/SKU identifier |
| `item_description` | text | Human-readable item name |
| `unit_price` | decimal | Negotiated price per unit |
| `currency_code` | text | Price currency |
| `min_quantity` | decimal | Minimum order quantity for this price (volume discount threshold) |
| `valid_from` | date | Price effective date |
| `valid_to` | date? | Price expiry date (null = indefinite) |
| `is_active` | bool | Can be deactivated without deletion |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

---

## 3. Approval Workflows

Requisitions use the **flow engine** (BL4539) with the **approval state machine** (BL4555) for multi-step approval.

### 3.1 Approval trigger

When a requisition transitions from `draft` to `pending_approval`, the purchasing crate creates an `ApprovalRequest` via the flow engine's `ApprovalProcess::new()` API. The approver list is determined by:

1. Department-level approvers (from org hierarchy)
2. Amount-threshold approvers (configurable per tenant)
3. Explicit approvers specified on the requisition

### 3.2 State transitions

```
draft → pending_approval → approved → converted (to PO)
                          → rejected → draft (revision allowed)
pending_approval → cancelled
```

The flow engine callback updates the requisition status when all approvers have decided. A rejected requisition may be revised and resubmitted.

### 3.3 Integration contract

The purchasing crate implements `RecordStore` from the flow interpreter to allow approval flows to read requisition data. It does **not** implement `ApprovalJobAdapter` directly; that bridge lives in the jobs crate.

---

## 4. Three-Way Match Integration

The purchasing crate produces the `PurchaseOrder` and `GoodsReceipt` data structures consumed by `sankasi-ap::three_way_match()` (BL4575). The integration contract:

1. When a vendor bill arrives in AP, it references a PO number and optionally a GRN number.
2. AP calls `purchasing::get_po_for_match(po_number)` to retrieve the PO with its lines.
3. AP calls `purchasing::get_receipt_for_match(grn_number)` to retrieve the goods receipt with its lines.
4. AP passes both to `sankasi_ap::three_way_match()` which validates quantities and prices.

The purchasing crate owns the PO and GRN data; AP owns the bill and the match decision.

---

## 5. Vendor Price List Lookup

### 5.1 Resolution order

When creating a requisition or PO line, the system resolves the unit price:

1. Active vendor price list entry for the vendor + item code within valid date range
2. If multiple entries match (volume tiers), select the one whose `min_quantity` ≤ ordered quantity, picking the highest applicable tier
3. If no vendor price list entry exists, fall back to the item master price (if any)
4. If neither exists, the user must enter a manual price

### 5.2 Pure function

Price resolution is a pure function: `resolve_vendor_price(vendor_id, item_code, quantity, date, price_lists) -> Option<Decimal>`. No database access; callers fetch the relevant price list rows and pass them in. This makes it trivially testable.

---

## API Surface

### 6.1 Requisition CRUD

- `create_requisition(pool, tenant_id, input) -> Result<Uuid>`
- `get_requisition(pool, tenant_id, id) -> Result<PurchaseRequisition>`
- `list_requisitions(pool, tenant_id, filter) -> Result<Vec<PurchaseRequisition>>`
- `submit_for_approval(pool, tenant_id, id, approvers) -> Result<()>` — transitions to `pending_approval`, creates flow engine approval process
- `cancel_requisition(pool, tenant_id, id) -> Result<()>`

### 6.2 Purchase Order CRUD

- `create_purchase_order(pool, tenant_id, input) -> Result<Uuid>` — validates requisition is approved (if linked)
- `get_purchase_order(pool, tenant_id, id) -> Result<PurchaseOrder>`
- `list_purchase_orders(pool, tenant_id, filter) -> Result<Vec<PurchaseOrder>>`
- `get_po_for_match(pool, tenant_id, po_number) -> Result<sankasi_ap::PurchaseOrder>` — returns AP-compatible struct

### 6.3 Goods Receipt CRUD

- `record_goods_receipt(pool, tenant_id, input) -> Result<Uuid>` — updates PO line `quantity_received`
- `get_goods_receipt(pool, tenant_id, id) -> Result<GoodsReceipt>`
- `get_receipt_for_match(pool, tenant_id, grn_number) -> Result<sankasi_ap::GoodsReceipt>` — returns AP-compatible struct

### 6.4 Vendor Price List

- `upsert_vendor_price(pool, tenant_id, entry) -> Result<Uuid>`
- `list_vendor_prices(pool, tenant_id, vendor_id) -> Result<Vec<VendorPriceList>>`
- `resolve_vendor_price(vendor_id, item_code, quantity, date, price_lists) -> Option<Decimal>` — pure function

---

## Test Plan

### 7.1 Unit tests (no database)

| Test | Validates |
|------|-----------|
| `bl4577_resolve_price_exact_match` | Returns correct price for vendor+item+date |
| `bl4577_resolve_price_volume_tier` | Selects highest applicable tier |
| `bl4577_resolve_price_expired_excluded` | Skips entries past valid_to |
| `bl4577_resolve_price_no_match_returns_none` | Returns None when no entry matches |
| `bl4577_requisition_status_transitions` | Valid transitions succeed, invalid ones fail |
| `bl4577_po_requires_approved_requisition` | PO creation rejects unapproved requisition |
| `bl4577_gr_updates_po_quantity_received` | Goods receipt accumulates on PO line |
| `bl4577_three_way_match_integration` | PO+GR structs convert correctly to AP types |

### 7.2 Integration tests (require Postgres)

| Test | Validates |
|------|-----------|
| `bl4577_full_procure_to_pay_cycle` | Requisition → approval → PO → GR → bill → three-way match passes |
| `bl4577_partial_receipt_accumulation` | Multiple GRs accumulate quantity_received correctly |
| `bl4577_price_list_crud` | Upsert, list, deactivate vendor prices |

---

## Coverage

| COVERAGE Row | Feature | Purchasing Component |
|-------------|---------|---------------------|
| #216 | Purchasing (PO, requisitions, RFQ) | Requisition + PO models, CRUD APIs |
| #219 | Goods receipt / goods issue | GoodsReceipt model, PO line accumulation |
| #223 | Release strategy (approval workflows) | Flow engine integration, approval triggers |
| #121 | Approval processes | ApprovalProcess usage for requisitions |
| #188 | Accounts payable (vendor invoices, payments) | Three-way match integration via AP crate |

---

## 9. Crate Structure

```
crates/purchasing/
├── Cargo.toml
└── src/
    └── lib.rs          # Models, pure functions, DB operations, tests
```

Dependencies: `sankasi-ledger`, `sankasi-ap`, `sankasi-flow`, `sqlx`, `uuid`, `serde`, `chrono`, `rust_decimal`, `thiserror`, `tracing`.
## BL4646 M6 coverage additions

- Row 306 Guided buying: `GuidedBuyingRule`/`evaluate_guided_buying` (threshold, hard limit, commodity filter; most-restrictive-wins) — upstream commit 106bfd4.
