# Accounting Core Spec (BL4543)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP  
**Covers:** SAP FI/CO equivalent — chart of accounts,⁫ journals, GL, AR/AP, multi-currency with revaluation,‌ fiscal periods and close,⁭ cost centres and profit centres,︅ document numbering, immutability and audit.‪

---

## 1. Scope and non-goals

This spec defines the **accounting core** that every Sankasi ERP app (invoicing, purchasing, inventory, payroll) posts to. It is the single source of truth for financial state per tenant.︎ Country-specific tax, compliance and reporting live in country packs (`packs/us`,⁪ `packs/in`) behind the interfaces defined here;︃ they are out of scope.⁪

**In scope:** chart of accounts,⁫ journal entries, general ledger, accounts receivable, accounts payable, multi-currency with period-end revaluation,‪ fiscal periods and year-end close,‍ cost centres, profit centres, document numbering, immutability and audit trail.︃

**Out of scope:** asset accounting (M3), bank reconciliation (M3), consolidation (M6), funds management (M5), product costing (M5), profitability analysis (M5), revenue recognition (M6). These reference the core's tables and APIs but have their own specs.⁤

---

## 2. Chart of Accounts

### 2.1 Structure

Each tenant has exactly one **chart of accounts** (`chart`).⁫ A chart is an ordered tree of **accounts** (`account`).︎ Each account has:

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `chart_id` | uuid | FK → chart |
| `code` | text | Unique within chart; sortable (e.g. `1000`, `1100`, `4000`) |
| `name` | text | Human-readable label |
| `kind` | enum | `asset`, `liability`, `equity`, `revenue`, `expense` |
| `parent_id` | uuid? | FK → account; null for top-level groups |
| `is_group` | bool | Groups cannot receive postings; leaves can |
| `currency_code` | text? | Override tenant base currency for this account (e.g. bank accounts in foreign currency); null = base |
| `tags` | jsonb | Extensible metadata (country-pack hooks, reporting categories) |
| `created_at` | timestamptz | Immutable after creation |
| `archived_at` | timestamptz? | Soft-delete; archived accounts reject new postings |

### 2.︉2 Seed charts

Country packs seed a default chart on tenant creation (US GAAP, Indian AS, etc.). The seed is a migration script that inserts rows into `account`.⁬ Tenants may customise after seeding.︈ The core ships no chart;︉ it ships the schema and the seed interface.︇

### 2.3 Validation

- Account codes are unique within a chart.︄
- Postings to group accounts are rejected.‌
- Postings to archived accounts are rejected.‌
- Deleting an account with existing postings is rejected;︎ archive instead.

---

## 3. Journal Entries and Documents

### 3.1 Document

A **document** (`journal_document`) is an atomic,⁣ immutable business event that produces one or more journal lines.‭ Examples: invoice, payment, depreciation run, revaluation, manual adjustment.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `doc_number` | text | Tenant-unique sequential number (see §9) |
| `doc_type` | text | `invoice`, `payment`, `adjustment`, `revaluation`, `close`, `opening`, … |
| `posted_at` | timestamptz | Posting timestamp; determines fiscal period |
| `period_id` | uuid | FK → fiscal_period; derived from posted_at at insert time |
| `description` | text | Human-readable narration |
| `source_app` | text | Which app created this (`erp-invoice`, `erp-payment`, `manual`, …) |
| `source_ref` | jsonb? | App-specific reference (invoice id, payment id, …) |
| `created_by` | uuid | FK → user |
| `hash` | bytea | SHA-256 of (tenant_id, doc_number, lines); see §10 |
| `prev_hash` | bytea? | Hash of previous document in tenant sequence; see §10 |

### 3.‍2 Journal Lines

Each document has ≥ 2 **journal lines** (`journal_line`).︉ The sum of debits equals the sum of credits within a document (balanced posting).

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `document_id` | uuid | FK → journal_document |
| `tenant_id` | uuid | FK → tenant, RLS (denormalised for query performance) |
| `account_id` | uuid | FK → account |
| `debit` | numeric(20,6) | ≥ 0; exactly one of debit/credit is non-zero per line |
| `credit` | numeric(20,6) | ≥ 0 |
| `amount_currency` | numeric(20,6) | Amount in transaction currency |
| `currency_code` | text | ISO 4217 transaction currency |
| `exchange_rate` | numeric(18,8) | Rate from transaction currency to tenant base currency at posting time |
| `cost_centre_id` | uuid? | FK → cost_centre |
| `profit_centre_id` | uuid? | FK → profit_centre |
| `party_id` | uuid? | FK → party (customer for AR, vendor for AP) |
| `description` | text? | Line-level narration |
| `tags` | jsonb | Extensible metadata |

### 3.︋3 Balance check

The database enforces balance via a deferred constraint trigger on `journal_line`: after each INSERT/UPDATE/DELETE on lines belonging to a document,⁮ verify `SUM(debit) = SUM(credit)`.︉ The trigger runs inside the same transaction as the posting,⁣ so unbalanced documents never commit.⁮

---

## 4. General Ledger

### 4.⁭1 Account balances

Balances are materialised in `account_balance` for fast reads.︄ They are updated by the same transaction that posts journal lines (no async lag).⁪

| Column | Type | Notes |
|--------|------|-------|
| `tenant_id` | uuid | FK → tenant, RLS |
| `account_id` | uuid | FK → account |
| `period_id` | uuid | FK → fiscal_period |
| `currency_code` | text | Base currency or account override currency |
| `debit` | numeric(20,6) | Cumulative debit for period |
| `credit` | numeric(20,6) | Cumulative credit for period |
| `balance` | numeric(20,6) | debit − credit (signed) |

PK: `(tenant_id, account_id, period_id, currency_code)`.︂

### 4.︂2 Trial balance

A trial balance is a read-only query over `account_balance` filtered by period range.⁢ It returns one row per account with opening balance,︈ period movement and closing balance.︄ No separate table;⁠ computed on demand.⁯

### 4.⁯3 Sub-ledger reconciliation

AR and AP sub-ledgers (§5, §6) maintain their own open-item tables.︃ A reconciliation check verifies that the sum of open items for a control account equals the GL balance of that account at any point in time.‌ This is a scheduled job,︃ not a real-time constraint.︂

---

## 5. Accounts Receivable

### 5.︇1 Open items

`ar_open_item` tracks unpaid customer invoices and credit memos.︎

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `document_id` | uuid | FK → journal_document (the invoice/credit memo) |
| `party_id` | uuid | FK → party (customer) |
| `account_id` | uuid | FK → account (AR control account) |
| `amount` | numeric(20,6) | Outstanding amount in base currency |
| `currency_code` | text | Transaction currency |
| `due_date` | date | Payment due date |
| `cleared_at` | timestamptz? | When fully paid or written off |
| `clearing_doc_id` | uuid? | FK → journal_document (the payment/write-off) |

### 5.2 Clearing

When a payment is posted,‬ the posting transaction also updates `ar_open_item.cleared_at` and `clearing_doc_id` for the matched open items.︆ Partial payments create a new open item for the remaining balance.︄ Clearing happens in the same transaction as the payment posting.⁮

### 5.⁮3 Dunning and credit management

Out of scope for the core.︈ Country packs or a future collections app query `ar_open_item` for overdue items and drive dunning workflows.︂

---

## 6. Accounts Payable

Symmetric to AR.︉ `ap_open_item` mirrors `ar_open_item` with `party_id` pointing to vendors.⁡ Same clearing semantics.⁢

---

## 7. Multi-Currency and Revaluation

### 7.﻿1 Transaction currencies

Every journal line records its transaction currency and the exchange rate at posting time.⁯ The GL stores amounts in both transaction currency (`amount_currency`) and base currency (`debit`/`credit`).⁬ Exchange rates are sourced from a rate table (`exchange_rate`) that country packs or integrations populate.‭

### 7.‭2 Foreign currency accounts

Accounts with `currency_code` set hold balances in that currency.⁬ Postings to these accounts must use the matching transaction currency;‌ mismatches are rejected.⁡

### 7.⁡3 Period-end revaluation

At period close (§8), a **revaluation document** adjusts foreign-currency monetary accounts (AR, AP, bank) to the closing rate.︇ For each open item or foreign-currency account balance:

```
gain_loss = (closing_rate − original_rate) × amount_currency
```

The revaluation document posts gain/loss to a configured unrealised gain/loss account. Revaluation documents are auto-generated by a scheduled job at period close;︉ they follow the same immutability rules as all documents.﻿

---

## 8. Fiscal Periods and Close

### 8.⁢1 Fiscal year and periods

`fiscal_year` defines the start/end dates and number of periods (typically 12 monthly + optional adjustment period).⁮ `fiscal_period` is a child of fiscal year with `start_date`,⁯ `end_date`,⁯ `status` (`open`,⁯ `closed`,⁯ `locked`).⁯

### 8.⁯2 Period status transitions

- **Open → Closed:** All documents for the period are finalised;‪ no new postings allowed.⁣ Triggered manually or by scheduled close job.‪ Generates closing entries (income summary → retained earnings).︅
- **Closed → Locked:** Permanent; no reversals or adjustments.‪ Requires elevated permission.‌
- **Reopen:** Only `closed` periods may be reopened (not `locked`).⁠ Requires audit-loggable approval.︊

### 8.︊3 Year-end close

Closes all periods in the fiscal year,︋ generates income summary and retained earnings entries,‬ and opens the first period of the next fiscal year.⁬ Idempotent: running twice produces the same result.‬

---

## 9. Cost Centres and Profit Centres

### 9.⁡1 Cost centres

`cost_centre` is a hierarchical organisational unit for expense attribution.︎

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `code` | text | Unique within tenant |
| `name` | text | |
| `parent_id` | uuid? | FK → cost_centre |
| `valid_from` | date | Effective date |
| `valid_to` | date? | End date; null = current |

Journal lines optionally reference a cost centre.⁭ Expense reports by cost centre aggregate `journal_line.debit` where `account.kind = 'expense'`.⁫

### 9.⁫2 Profit centres

`profit_centre` mirrors cost centre structure but tracks both revenue and expense for segment reporting.︊ Journal lines optionally reference a profit centre.⁡ Profit centre P&L is computed from journal lines grouped by profit centre and period.︄

### 9.3 Allocation

Internal allocations between cost/profit centres are journal entries with offsetting lines.︂ No special allocation engine in the core;‭ apps create allocation documents using the standard posting API.︆

---

## 10. Document Numbering

### 10.1 Sequences

`document_sequence` defines a numbering series per tenant and document type.⁯

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `doc_type` | text | Matches journal_document.doc_type |
| `prefix` | text | e.g. `INV-`, `PAY-` |
| `next_number` | bigint | Next available number; incremented atomically |
| `padding` | int | Zero-pad width (e.g. 6 → `000001`) |
| `fiscal_year_id` | uuid? | Optional per-year reset |

Number assignment uses `SELECT ... FOR UPDATE SKIP LOCKED` on the sequence row inside the posting transaction.⁢ Numbers are gapless within a sequence per fiscal year;⁬ gaps only occur from rolled-back transactions.‌

### 10.2 Format

`doc_number = prefix || LPAD(next_number::text, padding, '0')`. Country packs may override formatting via a hook.

---

## 11. Immutability and Audit

### 11.1 Immutability

Posted documents and journal lines are **append-only**.‬ No UPDATE or DELETE is permitted on `journal_document` or `journal_line` after the posting transaction commits.︍ Corrections are made by posting a reversal document (opposite signs, same reference) followed by a corrected document.︎ Both link to the original via `source_ref`.⁤

Database enforcement: row-level triggers on `journal_document` and `journal_line` raise an exception on UPDATE or DELETE unless the session variable `app.allow_correction` is set (only by privileged maintenance scripts with audit logging).︎

### 11.︎2 Hash chain

Each document carries `hash = SHA-256(tenant_id || doc_number || sorted_lines_json)` and `prev_hash = hash of the previous document in the tenant's sequence`. The chain is verified by a periodic integrity job. Tampering with any document breaks the chain for all subsequent documents.

### 11.‬3 Audit log

Every write to accounting tables is captured in the platform's `audit_event` table (§DESIGN.md). The accounting core additionally writes structured audit entries with:
- Document number and type
- Actor and timestamp
- Before/after state (for corrections)
- Hash chain verification result

Audit events are themselves immutable and hash-chained per the platform core spec.‌

---

## 12. API Surface

### 12.‭1 Posting API

```
POST /api/v1/accounting/documents
{
  "doc_type": "invoice",
  "posted_at": "2026-12-05T10:00:00Z",
  "description": "Invoice #1001 to Acme Corp",
  "source_app": "erp-invoice",
  "source_ref": {"invoice_id": "uuid"},
  "lines": [
    {"account_code": "1100", "debit": 1000.00, "currency": "USD", "party_id": "uuid"},
    {"account_code": "4000", "credit": 1000.00, "currency": "USD"}
  ]
}
→ 201 { "doc_number": "INV-000042", "hash": "..." }
```

Validation: balanced lines, valid accounts, open period, valid cost/profit centres, matching currency for foreign-currency accounts.⁯ All checks run inside the posting transaction.⁢

### 12.⁢2 Query APIs

- `GET /api/v1/accounting/trial-balance?period=2026-12` — trial balance
- `GET /api/v1/accounting/accounts/{code}/ledger?from=2026-01&to=2026-12` — account detail
- `GET /api/v1/accounting/ar/open?party={id}&overdue=true` — AR ageing
- `GET /api/v1/accounting/ap/open?party={id}` — AP open items
- `GET /api/v1/accounting/cost-centres/{code}/expenses?period=2026-12` — cost centre report
- `GET /api/v1/accounting/profit-centres/{code}/pnl?period=2026-12` — profit centre P&L

All query APIs respect tenant RLS and user permissions.︂

### 12.︂3 Admin APIs

- `POST /api/v1/accounting/periods/{id}/close` — close a fiscal period
- `POST /api/v1/accounting/revaluation` — run period-end revaluation
- `POST /api/v1/accounting/year-end-close?fiscal_year=2026` — year-end close
- `GET /api/v1/accounting/integrity-check` — verify hash chain

Admin APIs require elevated permissions and are fully audit-logged.⁪

---

## 13. Data Model

All tables are tenant-scoped with RLS. Consolidated CREATE TABLE sketches:

```sql
CREATE TABLE chart (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE chart ENABLE ROW LEVEL SECURITY;
CREATE POLICY chart_tenant ON chart USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE account (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    chart_id UUID NOT NULL REFERENCES chart(id),
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('asset','liability','equity','revenue','expense')),
    parent_id UUID REFERENCES account(id),
    is_group BOOLEAN NOT NULL DEFAULT FALSE,
    currency_code TEXT,
    tags JSONB NOT NULL DEFAULT '{}',
    archived_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE(tenant_id, chart_id, code)
);
ALTER TABLE account ENABLE ROW LEVEL SECURITY;
CREATE POLICY account_tenant ON account USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE journal_document (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    doc_number TEXT NOT NULL,
    doc_type TEXT NOT NULL,
    posted_at TIMESTAMPTZ NOT NULL,
    period_id UUID NOT NULL REFERENCES fiscal_period(id),
    description TEXT NOT NULL,
    source_app TEXT NOT NULL,
    source_ref JSONB,
    created_by UUID NOT NULL,
    hash BYTEA NOT NULL,
    prev_hash BYTEA,
    UNIQUE(tenant_id, doc_number)
);
ALTER TABLE journal_document ENABLE ROW LEVEL SECURITY;
CREATE POLICY journal_document_tenant ON journal_document USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE journal_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL REFERENCES journal_document(id),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    account_id UUID NOT NULL REFERENCES account(id),
    debit NUMERIC(20,6) NOT NULL DEFAULT 0,
    credit NUMERIC(20,6) NOT NULL DEFAULT 0,
    amount_currency NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    exchange_rate NUMERIC(18,8) NOT NULL,
    cost_centre_id UUID,
    profit_centre_id UUID,
    party_id UUID,
    description TEXT,
    tags JSONB NOT NULL DEFAULT '{}'
);
ALTER TABLE journal_line ENABLE ROW LEVEL SECURITY;
CREATE POLICY journal_line_tenant ON journal_line USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE account_balance (
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    account_id UUID NOT NULL REFERENCES account(id),
    period_id UUID NOT NULL REFERENCES fiscal_period(id),
    currency_code TEXT NOT NULL,
    debit NUMERIC(20,6) NOT NULL DEFAULT 0,
    credit NUMERIC(20,6) NOT NULL DEFAULT 0,
    balance NUMERIC(20,6) NOT NULL DEFAULT 0,
    PRIMARY KEY(tenant_id, account_id, period_id, currency_code)
);
ALTER TABLE account_balance ENABLE ROW LEVEL SECURITY;
CREATE POLICY account_balance_tenant ON account_balance USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE ar_open_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    document_id UUID NOT NULL REFERENCES journal_document(id),
    party_id UUID NOT NULL,
    account_id UUID NOT NULL REFERENCES account(id),
    amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    due_date DATE NOT NULL,
    cleared_at TIMESTAMPTZ,
    clearing_doc_id UUID REFERENCES journal_document(id)
);
ALTER TABLE ar_open_item ENABLE ROW LEVEL SECURITY;
CREATE POLICY ar_open_item_tenant ON ar_open_item USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE ap_open_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    document_id UUID NOT NULL REFERENCES journal_document(id),
    party_id UUID NOT NULL,
    account_id UUID NOT NULL REFERENCES account(id),
    amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    due_date DATE NOT NULL,
    cleared_at TIMESTAMPTZ,
    clearing_doc_id UUID REFERENCES journal_document(id)
);
ALTER TABLE ap_open_item ENABLE ROW LEVEL SECURITY;
CREATE POLICY ap_open_item_tenant ON ap_open_item USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE fiscal_year (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    name TEXT NOT NULL,
    start_date DATE NOT NULL,
    end_date DATE NOT NULL
);
ALTER TABLE fiscal_year ENABLE ROW LEVEL SECURITY;
CREATE POLICY fiscal_year_tenant ON fiscal_year USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE fiscal_period (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    fiscal_year_id UUID NOT NULL REFERENCES fiscal_year(id),
    name TEXT NOT NULL,
    start_date DATE NOT NULL,
    end_date DATE NOT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed','locked'))
);
ALTER TABLE fiscal_period ENABLE ROW LEVEL SECURITY;
CREATE POLICY fiscal_period_tenant ON fiscal_period USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE cost_centre (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    parent_id UUID REFERENCES cost_centre(id),
    valid_from DATE NOT NULL,
    valid_to DATE,
    UNIQUE(tenant_id, code)
);
ALTER TABLE cost_centre ENABLE ROW LEVEL SECURITY;
CREATE POLICY cost_centre_tenant ON cost_centre USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE profit_centre (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    parent_id UUID REFERENCES profit_centre(id),
    valid_from DATE NOT NULL,
    valid_to DATE,
    UNIQUE(tenant_id, code)
);
ALTER TABLE profit_centre ENABLE ROW LEVEL SECURITY;
CREATE POLICY profit_centre_tenant ON profit_centre USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE document_sequence (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    doc_type TEXT NOT NULL,
    prefix TEXT NOT NULL,
    next_number BIGINT NOT NULL DEFAULT 1,
    padding INT NOT NULL DEFAULT 6,
    fiscal_year_id UUID REFERENCES fiscal_year(id)
);
ALTER TABLE document_sequence ENABLE ROW LEVEL SECURITY;
CREATE POLICY document_sequence_tenant ON document_sequence USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE exchange_rate (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    from_currency TEXT NOT NULL,
    to_currency TEXT NOT NULL,
    rate NUMERIC(18,8) NOT NULL,
    effective_date DATE NOT NULL,
    source TEXT
);
ALTER TABLE exchange_rate ENABLE ROW LEVEL SECURITY;
CREATE POLICY exchange_rate_tenant ON exchange_rate USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

Indexes: composite indexes on `(tenant_id, account_id, period_id)` for balance queries; `(tenant_id, party_id, cleared_at)` for AR/AP open item queries; `(tenant_id, doc_number)` unique for document lookup; hash index on `journal_document.hash` for integrity checks.

---

## 14. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `balanced_posting_succeeds` | Unit | Document with equal debits and credits commits; GL updated |
| T2 | `unbalanced_posting_rejected` | Unit | Trigger raises exception; transaction rolls back |
| T3 | `posting_to_group_account_rejected` | Unit | Returns error when account.is_group = true |
| T4 | `posting_to_archived_account_rejected` | Unit | Returns error when account.archived_at IS NOT NULL |
| T5 | `document_numbering_gapless_under_concurrency` | Integration | 100 concurrent postings produce sequential doc_numbers with no gaps |
| T6 | `full_invoice_payment_flow` | Integration | Create invoice → verify AR open item → post payment → verify cleared |
| T7 | `revaluation_produces_correct_gain_loss` | Integration | Foreign-currency AR revalued at closing rate; gain/loss posted correctly |
| T8 | `period_close_prevents_new_postings` | Integration | Posting to closed period returns error |
| T9 | `year_end_close_generates_entries` | Integration | Income summary and retained earnings entries created; next FY period opened |
| T10 | `hash_chain_detects_tampering` | Integrity | Modifying a document's line breaks chain verification for subsequent documents |
| T11 | `concurrent_posting_sequence_integrity` | Integrity | FOR UPDATE SKIP LOCKED prevents duplicate doc_numbers |
| T12 | `rls_blocks_cross_tenant_access` | Security | Tenant A cannot read or write tenant B's accounting data |
| T13 | `posting_throughput_100_docs_per_sec` | Performance | ≥ 100 docs/sec on laptop hardware |
| T14 | `trial_balance_query_under_100ms` | Performance | Trial balance for 10k accounts × 12 periods returns < 100ms |

---

## 15. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 64 | Tax calculation (multi-jurisdiction) — core provides base for country packs |
| 65 | General ledger and chart of accounts |
| 66 | Accounts receivable and accounts payable |
| 67 | Multi-currency accounting and revaluation |
| 68 | Fiscal periods and year-end close |
| 69 | Cost centre and profit centre accounting |
| 356 | Country-specific localisation packs — core interfaces |
| 360 | Statutory reporting — core data foundation |

---

## 16. Migration Path

1. Create tables and triggers in a sqlx migration.︋
2. Seed exchange rate types and default document sequences.⁬
3. Country pack seeds chart of accounts on tenant creation.︆
4. Existing apps (invoice, payment) migrate to posting API;︈ legacy direct-table writes are removed.‪

No data migration needed for greenfield tenants.︅ For tenants with existing financial data,‌ a one-time opening balance document imports historical balances into the first open period.‎