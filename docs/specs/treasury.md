# Treasury Spec (BL4605)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP
**Covers:** SAP Treasury equivalent — bank accounts, statement import (CAMT.053, BAI2, Indian bank CSV), auto-reconciliation rules against AR/AP open items, cash position and 13-week forecast, FX exposure.

---

## 1. Scope and non-goals

This spec defines the **treasury** subsystem that manages bank accounts, imports bank statements in multiple formats, automatically reconciles transactions against AR/AP open items, computes cash positions and 13-week forecasts, and tracks FX exposure.

**In scope:** bank account master data, statement import (CAMT.053 XML, BAI2 text, Indian bank CSV), auto-reconciliation engine with configurable rules, cash position aggregation, 13-week rolling cash forecast, FX exposure by currency pair.

**Out of scope:** payment initiation, bank connectivity (SWIFT/host-to-host), hedge accounting, intercompany netting, cash pooling, investment management. These reference treasury tables but have their own specs.

---

## 2. Data Model

### 2.1 Bank Account

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `account_number` | text | IBAN or local account number |
| `bank_name` | text | |
| `currency` | text | ISO 4217 |
| `balance` | numeric(18,2) | Last known balance |
| `is_active` | bool | |
| `created_at` | timestamptz | |

### 2.2 Bank Statement

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `bank_account_id` | uuid | FK → tr_bank_account |
| `statement_date` | date | |
| `format` | text | camt053, bai2, indian_csv |
| `imported_at` | timestamptz | |
| `line_count` | int | Number of statement lines |

### 2.3 Statement Line

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `statement_id` | uuid | FK → tr_bank_statement |
| `line_number` | int | Sequence within statement |
| `transaction_date` | date | |
| `amount` | numeric(18,2) | Positive = credit, negative = debit |
| `currency` | text | ISO 4217 |
| `reference` | text? | Transaction reference |
| `description` | text? | |
| `counterparty` | text? | |
| `reconciled` | bool | Default false |

### 2.4 Reconciliation Rule

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | text | |
| `match_field` | text | CHECK IN ('amount','reference','date') |
| `tolerance_days` | int | Default 0 |
| `tolerance_amount` | numeric(18,2) | Default 0 |
| `is_active` | bool | Default true |

### 2.5 Reconciliation Match

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `statement_line_id` | uuid | FK → tr_statement_line |
| `open_item_id` | uuid | Matched AR/AP item |
| `matched_amount` | numeric(18,2) | |
| `confidence_score` | numeric(5,2) | 0-100 |
| `matched_at` | timestamptz | Default now() |

### 2.6 Cash Forecast Week

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `week_start` | date | Monday of forecast week |
| `projected_inflow` | numeric(18,2) | |
| `projected_outflow` | numeric(18,2) | |
| `net_position` | numeric(18,2) | inflow - outflow |
| `cumulative_balance` | numeric(18,2) | Running balance |

### 2.7 FX Exposure

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `base_currency` | text | ISO 4217 |
| `foreign_currency` | text | ISO 4217 |
| `net_open_position` | numeric(18,2) | |
| `rate` | numeric(18,6) | Exchange rate |
| `calculated_at` | timestamptz | Default now() |

---

## 3. Statement Import Formats

### 3.1 CAMT.053 (XML)
ISO 20022 Bank-to-Customer Statement. Parse `<Ntry>` elements extracting `<Amt>`, `<CdtDbtInd>`, `<BookgDt>`, `<AddtlNtryInf>`.

### 3.2 BAI2 (Text)
Bank Administration Institute format. Records 02/03 contain transactions with fields separated by `/`.

### 3.3 Indian Bank CSV
CSV with headers: Date, Description, Debit, Credit, Balance, Reference. Debit/Credit are separate columns; amount = Credit - Debit.

---

## 4. Auto-Reconciliation

Rules-based matching engine:
1. For each unreconciled statement line, evaluate active rules in priority order
2. Amount match: exact or within tolerance_amount
3. Reference match: substring match on reference field
4. Date match: within tolerance_days of due date
5. Confidence score: 100 for exact amount+reference, decreasing for partial matches
6. Create reconciliation match record; mark statement line as reconciled

---

## 5. Cash Position & Forecast

**Cash position**: sum of all active bank account balances.

**13-week forecast**: starting from current cash position, project weekly inflows and outflows from AR/AP schedules plus manual entries. Each week shows projected inflow, outflow, net position, and cumulative balance.

---

## 7. API Surface

- `POST /api/v1/treasury/bank-accounts` — create bank account
- `GET /api/v1/treasury/bank-accounts` — list accounts
- `POST /api/v1/treasury/statements/import` — upload statement file (CAMT.053, BAI2, Indian CSV)
- `GET /api/v1/treasury/cash-position` — current cash position per currency
- `GET /api/v1/treasury/forecast` — 13-week rolling forecast
- `GET /api/v1/treasury/fx-exposure` — unrealised gain/loss per currency pair
- `POST /api/v1/treasury/reconciliation/run` — trigger auto-reconciliation on unmatched lines

All endpoints respect tenant RLS and require authenticated sessions.

---

## 6. FX Exposure

Aggregate net open positions per currency pair from AR/AP items denominated in foreign currencies. Apply current exchange rates to compute base-currency equivalent exposure.

---

## 8. Test Plan

### Unit Tests (no database)
- bl4605_parse_camt053_valid_xml
- bl4605_parse_camt053_empty_entries
- bl4605_parse_bai2_valid
- bl4605_parse_bai2_empty
- bl4605_parse_indian_bank_csv_valid
- bl4605_parse_indian_bank_csv_empty
- bl4605_auto_reconcile_amount_match
- bl4605_auto_reconcile_no_match
- bl4605_auto_reconcile_reference_match
- bl4605_compute_cash_position_single
- bl4605_compute_cash_position_multiple
- bl4605_compute_13_week_forecast_basic
- bl4605_compute_fx_exposure_single_pair
- bl4605_statement_format_round_trip
- bl4605_schema_sql_is_embedded
- bl4605_reconciliation_tolerance

### Integration Tests (require DATABASE_URL)
- bl4605_import_statement_and_reconcile
- bl4605_tenant_isolation_on_accounts

---

## 9. Coverage

| Row | Description | Test |
|-----|-------------|------|
| BL4605-COV-01 | CAMT.053 parsing | bl4605_parse_camt053_valid_xml |
| BL4605-COV-02 | BAI2 parsing | bl4605_parse_bai2_valid |
| BL4605-COV-03 | Indian bank CSV parsing | bl4605_parse_indian_bank_csv_valid |
| BL4605-COV-04 | Auto-reconciliation amount match | bl4605_auto_reconcile_amount_match |
| BL4605-COV-05 | Cash position computation | bl4605_compute_cash_position_multiple |
| BL4605-COV-06 | 13-week forecast | bl4605_compute_13_week_forecast_basic |
| BL4605-COV-07 | FX exposure aggregation | bl4605_compute_fx_exposure_single_pair |
| BL4605-COV-08 | Reconciliation with tolerance | bl4605_reconciliation_tolerance |

---

## 10. SQL Schema

Complete DDL is embedded in `crates/treasury/src/lib.rs` as `TREASURY_SCHEMA_SQL`. All tables use `IF NOT EXISTS`, include `tenant_id` with RLS, and are idempotent.