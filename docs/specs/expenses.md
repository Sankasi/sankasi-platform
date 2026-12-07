# Expenses Spec (BL4630)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP  
**Covers:** Concur equivalent — expense reports with receipts (photo upload, OCR hook only), per-diem and mileage rules per country pack, approvals, policy violations, corporate-card import, reimbursement through AP payment files posted to the ledger; plus travel requests.

---

## 1. Scope and non-goals

This spec defines the **expenses** module for Sankasi ERP. It covers employee expense reporting, receipt capture, policy enforcement, approval workflows, corporate card reconciliation, and reimbursement posting to the accounting core. Travel requests (pre-trip authorisation) are included as a linked workflow.

**In scope:** expense reports, expense line items, receipts (image upload + OCR hook), per-diem and mileage rate tables by country pack, policy rules and violation flagging, multi-level approval chains, corporate card transaction import and matching, reimbursement via AP payment files posted to the ledger, travel request authorisation.

**Out of scope:** actual OCR processing (hook interface only; vendor integration is a country-pack or add-on concern), live bank feeds for corporate cards (import file only), travel booking (flights/hotels/car hire — separate travel-booking module), tax reclaim automation (country-pack concern).

---

## 2. Data Model

### 2.1 Expense Report

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `report_number` | text | Tenant-unique sequential number |
| `employee_id` | uuid | FK → hr.employee |
| `title` | text | Human-readable description |
| `currency_code` | text | ISO 4217; defaults to tenant base currency |
| `status` | enum | `draft`, `submitted`, `approved`, `rejected`, `paid`, `cancelled` |
| `submitted_at` | timestamptz? | When submitted for approval |
| `approved_at` | timestamptz? | When fully approved |
| `paid_at` | timestamptz? | When reimbursement posted |
| `total_amount` | numeric(18,4) | Sum of line amounts in report currency |
| `reimbursable_amount` | numeric(18,4) | Amount eligible for reimbursement (after policy adjustments) |
| `travel_request_id` | uuid? | FK → travel_request; nullable for ad-hoc expenses |
| `cost_centre_id` | uuid? | FK → accounting.cost_centre |
| `created_by` | uuid | FK → user |
| `created_at` | timestamptz | Immutable after creation |
| `updated_at` | timestamptz | Last modification |

### 2.2 Expense Line Item

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `report_id` | uuid | FK → expense_report |
| `expense_type` | text | Category code (e.g. `meals`, `transport`, `accommodation`, `mileage`, `per_diem`) |
| `description` | text | Free-text description |
| `expense_date` | date | Date the expense was incurred |
| `amount` | numeric(18,4) | Amount in report currency |
| `tax_amount` | numeric(18,4) | Tax component (for VAT/GST reclaim) |
| `merchant_name` | text? | Vendor/merchant name |
| `location` | text? | City/location for per-diem/mileage |
| `distance_km` | numeric(10,2)? | For mileage lines only |
| `rate_applied` | numeric(10,4)? | Per-diem or mileage rate applied |
| `receipt_id` | uuid? | FK → receipt; nullable for per-diem/mileage |
| `corporate_card_txn_id` | uuid? | FK → corp_card_transaction; matched card charge |
| `policy_violations` | jsonb | Array of violation codes flagged at submission |
| `is_reimbursable` | bool | False if company-paid directly or non-reimbursable type |
| `gl_account_id` | uuid? | FK → accounting.account; override default mapping |
| `project_id` | uuid? | FK → projects.project |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.3 Receipt

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `file_path` | text | Object storage path (S3/minio) |
| `mime_type` | text | `image/jpeg`, `image/png`, `application/pdf` |
| `file_size_bytes` | bigint | |
| `ocr_status` | enum | `pending`, `processing`, `complete`, `failed` |
| `ocr_result` | jsonb? | Extracted fields: `{merchant, date, amount, currency}` |
| `ocr_confidence` | numeric(5,4)? | 0.0–1.0 overall confidence score |
| `uploaded_by` | uuid | FK → user |
| `uploaded_at` | timestamptz | |

### 2.4 Corporate Card Transaction

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `card_last_four` | text | Last 4 digits for display |
| `cardholder_employee_id` | uuid? | FK → hr.employee; null if unassigned |
| `transaction_date` | date | |
| `post_date` | date? | When the bank posted it |
| `amount` | numeric(18,4) | Negative = charge, positive = refund |
| `currency_code` | text | |
| `merchant_name` | text | |
| `merchant_category_code` | text? | MCC code from card network |
| `description` | text | Bank statement description |
| `matched_expense_line_id` | uuid? | FK → expense_line_item; null if unmatched |
| `import_batch_id` | uuid | Groups transactions from one import file |
| `raw_data` | jsonb | Original parsed record from import file |
| `imported_at` | timestamptz | |

### 2.5 Policy Rule

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | text | Human-readable rule name |
| `rule_type` | enum | `max_amount`, `max_daily`, `receipt_required`, `advance_days`, `category_limit`, `mileage_rate`, `per_diem_rate` |
| `conditions` | jsonb | `{expense_types: [...], max_amount: N, currency: "..."}` |
| `action` | enum | `warn`, `block`, `require_receipt`, `flag_for_approval` |
| `is_active` | bool | |
| `priority` | int | Lower = evaluated first |
| `country_pack` | text? | Null = global; `"IN"`, `"US"` etc. for country-specific |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.6 Approval Chain

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | text | e.g. "Standard Expense Approval" |
| `steps` | jsonb | Ordered array: `[{step: 1, approver_role: "manager"}, {step: 2, approver_role: "finance", condition: "amount > 5000"}]` |
| `applies_to` | jsonb? | Filter: `{departments: [...], max_amount: N}`; null = default chain |
| `is_active` | bool | |
| `created_at` | timestamptz | |

### 2.7 Approval Instance

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `report_id` | uuid | FK → expense_report |
| `chain_id` | uuid | FK → approval_chain |
| `current_step` | int | Which step is pending |
| `status` | enum | `pending`, `approved`, `rejected`, `escalated` |
| `decisions` | jsonb | Array: `[{step: 1, approver_id: uuid, decision: "approved", comment: "...", decided_at: ts}]` |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.8 Travel Request

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `request_number` | text | Tenant-unique sequential number |
| `employee_id` | uuid | FK → hr.employee |
| `purpose` | text | Business justification |
| `destination` | text | City/country |
| `start_date` | date | |
| `end_date` | date | |
| `estimated_cost` | numeric(18,4) | Pre-trip estimate |
| `currency_code` | text | |
| `status` | enum | `draft`, `submitted`, `approved`, `rejected`, `completed`, `cancelled` |
| `approved_at` | timestamptz? | |
| `expense_report_id` | uuid? | FK → expense_report; linked post-trip report |
| `created_by` | uuid | FK → user |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.9 Reimbursement Record

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `report_id` | uuid | FK → expense_report |
| `payment_file_id` | uuid | FK → ap.payment_file |
| `amount` | numeric(18,4) | Reimbursement amount |
| `currency_code` | text | |
| `bank_account_id` | uuid | FK → employee bank account |
| `ledger_document_id` | uuid? | FK → accounting.journal_document; posted on payment |
| `status` | enum | `queued`, `included_in_payment`, `paid`, `failed` |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

---

## 3. API Surface

### 3.1 Expense Reports

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/expense-reports` | Create a new draft report |
| `GET` | `/api/v1/expense-reports` | List reports (filterable by status, employee, date range) |
| `GET` | `/api/v1/expense-reports/:id` | Get report with lines and receipts |
| `PATCH` | `/api/v1/expense-reports/:id` | Update draft report (add/remove lines, change metadata) |
| `POST` | `/api/v1/expense-reports/:id/submit` | Submit for approval; triggers policy evaluation |
| `DELETE` | `/api/v1/expense-reports/:id` | Cancel a draft or rejected report |

### 3.2 Expense Lines

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/expense-reports/:id/lines` | Add a line item to a draft report |
| `PATCH` | `/api/v1/expense-lines/:id` | Update a line item |
| `DELETE` | `/api/v1/expense-lines/:id` | Remove a line item from a draft report |

### 3.3 Receipts

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/receipts` | Upload receipt image/PDF; returns receipt id, queues OCR hook |
| `GET` | `/api/v1/receipts/:id` | Get receipt metadata and OCR result |
| `POST` | `/api/v1/receipts/:id/ocr-callback` | OCR vendor callback with extracted fields |
| `POST` | `/api/v1/expense-lines/:id/attach-receipt` | Link a receipt to an expense line |

### 3.4 Corporate Card Import

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/corp-card/import` | Upload CSV/OFX statement file; parses and stores transactions |
| `GET` | `/api/v1/corp-card/transactions` | List imported transactions (filterable by date, card, match status) |
| `POST` | `/api/v1/corp-card/transactions/:id/match` | Match a transaction to an expense line |
| `POST` | `/api/v1/corp-card/transactions/:id/unmatch` | Unmatch a previously matched transaction |

### 3.5 Policy

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/api/v1/policy/rules` | List active policy rules |
| `POST` | `/api/v1/policy/rules` | Create a policy rule |
| `PATCH` | `/api/v1/policy/rules/:id` | Update a policy rule |
| `POST` | `/api/v1/policy/evaluate` | Evaluate a report against all applicable rules; returns violations |

### 3.6 Approvals

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/api/v1/approvals/pending` | List reports pending current user's approval |
| `POST` | `/api/v1/approvals/:report-id/approve` | Approve current step |
| `POST` | `/api/v1/approvals/:report-id/reject` | Reject with reason |
| `GET` | `/api/v1/approval-chains` | List approval chain configurations |
| `POST` | `/api/v1/approval-chains` | Create an approval chain |

### 3.7 Travel Requests

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/travel-requests` | Create a travel request |
| `GET` | `/api/v1/travel-requests` | List travel requests |
| `GET` | `/api/v1/travel-requests/:id` | Get travel request details |
| `PATCH` | `/api/v1/travel-requests/:id` | Update a draft travel request |
| `POST` | `/api/v1/travel-requests/:id/submit` | Submit for approval |
| `POST` | `/api/v1/travel-requests/:id/approve` | Approve travel request |
| `POST` | `/api/v1/travel-requests/:id/link-expense-report` | Link an expense report to this travel request |

### 3.8 Reimbursement

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/api/v1/reimbursements/generate-payment-file` | Generate AP payment file for all approved reports |
| `GET` | `/api/v1/reimbursements` | List reimbursement records |
| `POST` | `/api/v1/reimbursements/:id/post-to-ledger` | Post reimbursement journal entry to accounting core |

---

## 4. Key Workflows

### 4.1 Expense Submission and Policy Evaluation

1. Employee creates draft report, adds line items, attaches receipts.
2. On submit, the system evaluates all active policy rules against each line.
3. Violations with action `block` prevent submission; `warn` and `flag_for_approval` allow submission but annotate the report.
4. The appropriate approval chain is selected based on report amount, department, and employee.
5. Approvers receive notifications; each step must approve before advancing.
6. On final approval, status changes to `approved`.

### 4.2 Corporate Card Matching

1. Finance imports a bank statement file (CSV/OFX format).
2. Transactions are parsed and stored as `corp_card_transaction` records.
3. Employees or finance match transactions to expense lines by amount, date, and merchant.
4. Matched lines are marked as company-paid (`is_reimbursable = false`).
5. Unmatched transactions appear in a reconciliation queue.

### 4.3 Reimbursement

1. Finance generates a payment file containing all approved reports not yet paid.
2. The payment file is created via the AP crate's payment file API.
3. On successful bank transfer confirmation, each reimbursement record is marked `paid`.
4. A journal document is posted to the accounting core: debit expense accounts, credit bank account.

### 4.4 OCR Hook

1. Receipt upload stores the file in object storage and sets `ocr_status = pending`.
2. An async job invokes the OCR hook (trait-based; country packs provide implementations).
3. On callback, extracted fields populate `ocr_result` and `ocr_status = complete`.
4. Expense lines can auto-populate merchant, date, and amount from OCR results.

---

## 5. Test Plan

### 5.1 Unit Tests

- **Policy evaluation**: verify each rule type (`max_amount`, `receipt_required`, `category_limit`, `mileage_rate`, `per_diem_rate`) produces correct violations.
- **Approval chain selection**: verify correct chain is chosen based on amount thresholds and department filters.
- **Corporate card parsing**: verify CSV and OFX parsers produce correct transaction records.
- **Per-diem calculation**: verify daily rates applied correctly for partial days and multi-city trips.
- **Mileage calculation**: verify distance × rate with country-specific rate tables.
- **Receipt validation**: verify file size limits, MIME type checks, and duplicate detection.

### 5.2 Integration Tests

- **Full submission flow**: create report → add lines → attach receipts → submit → verify policy violations → approve through chain → verify status transitions.
- **Card import and match**: import CSV → list transactions → match to expense line → verify reimbursable flag updated.
- **Reimbursement posting**: approve report → generate payment file → post to ledger → verify journal document created with correct debits/credits.
- **Travel request linking**: create travel request → approve → create expense report → link → verify estimated vs actual cost comparison.
- **OCR callback**: upload receipt → simulate OCR callback → verify fields populated on linked expense line.

### 5.3 Edge Cases

- Report with zero lines rejects submission.
- Duplicate receipt upload returns existing receipt id.
- Approval chain with no matching steps falls back to default chain.
- Currency conversion for multi-currency reports uses tenant exchange rate table.
- Policy rule with `country_pack = "IN"` only applies to Indian employees.
- Corporate card transaction already matched cannot be re-matched without unmatching first.

---

## 6. Coverage

| Requirement | Spec Section | Test Section | Status |
|-------------|-------------|--------------|--------|
| Expense reports with receipts | §2.1, §2.2, §2.3 | §5.1, §5.2 | Planned |
| Photo upload | §2.3, §3.3 | §5.1, §5.2 | Planned |
| OCR hook only | §2.3, §4.4 | §5.2 | Planned |
| Per-diem rules per country pack | §2.2, §2.5 | §5.1 | Planned |
| Mileage rules per country pack | §2.2, §2.5 | §5.1 | Planned |
| Approvals | §2.6, §2.7, §3.6 | §5.2 | Planned |
| Policy violations | §2.5, §3.5, §4.1 | §5.1, §5.2 | Planned |
| Corporate card import | §2.4, §3.4, §4.2 | §5.1, §5.2 | Planned |
| Reimbursement via AP payment files | §2.9, §3.8, §4.3 | §5.2 | Planned |
| Posted to ledger | §2.9, §4.3 | §5.2 | Planned |
| Travel requests | §2.8, §3.7 | §5.2 | Planned |
## BL4646 M6 coverage additions

- Row 310 Corporate card reconciliation: `CorpCardTransaction`, `reconcile_card_transactions` (match by amount+merchant; ambiguous/already-matched handling) — upstream commit 106bfd4.
- Row 312 Cash advance management: `CashAdvance` with status lifecycle, `validate_cash_advance`, `cash_advance_balance` — upstream commit 106bfd4.
