# US Country Pack Specification (BL4544)

**Status:** draft  
**Milestone:** M2 (Accounting core), M4 (Payroll, Banking, Compliance)  
**Scope:** United States federal and state business compliance for Sankasi Platform  

This spec defines the interfaces, data models and behaviour that the `packs/us` module must expose to the platform core. No country logic lives in the core; every rule here is behind a stable trait or configuration surface so that other packs (IN, GB, …) can coexist.

---

## 1. Sales Tax

### 1.1 Nexus determination

A tenant has sales-tax nexus in a jurisdiction when any of the following are true:

| Nexus type | Trigger | Evidence source |
|------------|---------|-----------------|
| Physical presence | Office, warehouse, employee or agent located in the jurisdiction | Tenant `addresses`, HR `employees.location` |
| Economic nexus | Gross revenue ≥ $100 000 **or** ≥ 200 transactions into the jurisdiction in the prior or current calendar year | ERP `invoices` roll-up by ship-to state |
| Marketplace facilitator | Tenant sells through a marketplace that collects on its behalf | Integration flag on the sales channel |
| Affiliate / click-through | In-state affiliate generates > $10 000 referrals | CRM `partners.referral_revenue` |

The pack exposes `fn nexus(tenant_id, as_of: Date) -> Vec<Jurisdiction>` returning every jurisdiction where nexus exists and the reason(s). The result is cached per day and invalidated when addresses, employees or invoice totals change.

### 1.2 Rate lookup

Rates are stored in a normalised table `us_tax_rates`:

```sql
CREATE TABLE us_tax_rates (
  id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  jurisdiction  TEXT NOT NULL,          -- e.g. "US-CA-073" (state-county)
  rate_type     TEXT NOT NULL CHECK (rate_type IN ('state','county','city','district','special')),
  rate          NUMERIC(9,6) NOT NULL,  -- 0.0825 = 8.25 %
  effective_from DATE NOT NULL,
  effective_to   DATE,
  authority      TEXT NOT NULL,         -- sourcing agency name
  updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON us_tax_rates (jurisdiction, effective_from DESC);
```

The pack ships a monthly sync job (`us_tax_rate_sync`) that pulls rates from a configurable provider hook (default: Avalara AvaTax REST API; alternative: Vertex, TaxJar, or a static CSV for offline tenants). The sync writes to a staging table and swaps via `UPDATE … WHERE effective_from <= today AND (effective_to IS NULL OR effective_to >= today)`.

Lookup interface:

```rust
trait UsSalesTax {
    fn rate(&self, ship_to: &Address, line_items: &[TaxableLine], as_of: Date) -> Result<TaxBreakdown>;
    fn file_return(&self, tenant_id: TenantId, period: TaxPeriod) -> Result<FiledReturn>;
}
```

`TaxBreakdown` returns per-jurisdiction amounts so the invoice can show "CA state 6.00 %, CA county 1.25 %, CA district 1.00 %".

### 1.3 Exemptions

Exemption certificates are stored in `us_tax_exemptions`:

| Column | Type | Notes |
|--------|------|-------|
| id | UUID PK | |
| customer_id | FK party | |
| exemption_type | ENUM | resale, government, nonprofit, agricultural, manufacturing, direct-pay, tribal |
| certificate_number | TEXT | State-issued ID |
| jurisdiction | TEXT | State code or "ALL" |
| valid_from / valid_to | DATE | |
| document_ref | TEXT | Pointer to Files attachment |
| verified_at | TIMESTAMPTZ | Last time the certificate was validated against the issuing authority |

The pack validates resale certificates against each state's online verification API where available (e.g., California BOE, Texas Comptroller). When no API exists, it marks the certificate as `manual_review_required` and surfaces it in the compliance dashboard.

### 1.4 Provider hooks

The pack defines a trait `SalesTaxProvider` with methods `lookup_rate`, `validate_certificate`, `file_return`, and `get_filing_calendar`. Three implementations ship:

1. **Avalara AvaTax** (default) – REST, sandbox + production endpoints.
2. **Vertex O Series** – SOAP/REST hybrid.
3. **StaticCsv** – reads `data/us_tax_rates.csv` bundled in the pack; no filing support, suitable for demos and offline tenants.

Tenant configuration selects the provider via `tenant.country_pack_config.us_sales_tax_provider`.

---

## 2. Information Returns (1099 / W-9)

### 2.1 W-9 collection

Every vendor (`party` with role `vendor`) must have a valid W-9 on file before a payment is issued. The pack adds:

- `us_w9` table: TIN (encrypted), legal name, entity classification, signature date, PDF attachment ref.
- Validation: TIN format check (SSN `NNN-NN-NNNN` or EIN `NN-NNNNNNN`), name/TIN match via IRS TIN Matching Program (batch, weekly).
- Expiry: W-9 is considered stale after 3 years or on name/entity change; the system blocks payments and notifies AP.

### 2.2 1099 generation

Forms generated:

| Form | Threshold | Recipient type |
|------|-----------|----------------|
| 1099-NEC | ≥ $600 non-employee compensation | Individuals, single-member LLCs, partnerships |
| 1099-MISC | ≥ $600 rents, prizes, medical; ≥ $10 royalties | Same as NEC |
| 1099-INT | ≥ $10 interest | Any payee |
| 1099-DIV | ≥ $10 dividends | Any payee |
| 1099-K | ≥ $600 merchant card/third-party network (2024+ threshold) | Merchants |

Generation pipeline:

1. Aggregate qualifying payments from `erp_payments` by payee and form type for the calendar year.
2. Exclude corporations (except attorneys), tax-exempt organisations, and payees with missing/invalid TIN.
3. Produce PDF via the IRS-approved layout (Fire Modernized e-File schema for electronic filing).
4. File electronically via IRS FIRE system (requires TCC; stored encrypted in `us_irs_credentials`).
5. Deliver recipient copies via email (if opted-in) or postal mail queue.

Interface: `fn generate_1099s(tenant_id, tax_year) -> Vec<GeneratedForm>` with status tracking (draft, reviewed, filed, accepted, rejected).

---

## 3. Payroll Taxes

### 3.1 Federal taxes

| Tax | Rate / Rule | Deposit schedule | Filing |
|-----|-------------|------------------|--------|
| Federal income tax withholding | IRS Publication 15-T tables (percentage or wage-bracket method) | Semi-weekly ($50k+ liability) or monthly | Form 941 quarterly, 940 annually |
| Social Security (FICA-OASDI) | 6.2 % employee + 6.2 % employer, wage base $168 600 (2024) | With income tax | Form 941 |
| Medicare (FICA-HI) | 1.45 % + 1.45 %, no cap; Additional Medicare 0.9 % employee-only over $200k | With income tax | Form 941 |
| FUTA | 6.0 % on first $7 000, credit up to 5.4 % for timely state UI | Quarterly if > $500 | Form 940 annually |

The pack implements the IRS percentage-method withholding algorithm from Pub 15-T, including pre-tax deductions (401k, HSA, FSA, commuter benefits) reducing taxable wages.

### 3.2 State taxes

State unemployment insurance (SUI/SUTA):

- Each state has its own wage base, rate schedule and experience-rating mechanism.
- The pack ships a `us_state_ui_rates` table seeded annually from state workforce agency publications.
- Tenants enter their assigned SUI rate and wage base in `tenant_payroll_config.us_sui`; the pack recalculates quarterly.

State income tax withholding:

- 41 states + DC levy income tax; 9 do not (AK, FL, NV, NH, SD, TN, TX, WA, WY). NH taxes only interest/dividends.
- The pack includes per-state withholding formulae in `data/state_withholding/*.json`, loaded at startup.
- Local income taxes (e.g., NYC, Yonkers, Philadelphia, Indiana counties) are modelled as overlays keyed by work-location ZIP+4.

### 3.3 Payroll provider integration

The pack does **not** run payroll; it provides tax-calculation services to a payroll app (HR/Payroll engine in M4). Interface:

```rust
trait UsPayrollTax {
    fn calculate_withholdings(&self, pay_period: PayPeriod, employee: EmployeeRecord) -> Result<WithholdingResult>;
    fn deposit_schedule(&self, tenant_id, quarter_end: Date) -> DepositSchedule;
    fn prepare_filings(&self, tenant_id, period: TaxPeriod) -> Vec<Filing>;
}
```

### 3.4 Year-end forms

W-2 and W-3 generation follows SSA specifications. Electronic filing via BSO (Business Services Online) using EFW2 format. The pack produces both PDF (for paper distribution) and EFW2 text files.

---

## 4. Banking: ACH / NACHA

### 4.1 NACHA file generation

The pack generates NACHA-formatted ACH files for:

- Vendor payments (PPD debit/credit)
- Payroll direct deposits (PPD credit)
- Customer collections (WEB, TEL, CCD with authorisation records)
- Tax deposits (CTX with addenda)

File structure follows NACHA Operating Rules:

```
File Header Record (1)
  Batch Header (5)
    Entry Detail (6)
      Addenda (7) — optional, for CTX/CCD
    Batch Control (8)
  ...
File Control Record (9)
```

Key validations:

- Routing number checksum (mod-10)
- Account number length ≤ 17
- Transaction codes valid for entry class
- Dollar amounts sum to batch/file totals
- No duplicate trace numbers within file

### 4.2 Bank account registry

`us_bank_accounts` stores originator accounts:

| Column | Purpose |
|--------|---------|
| routing_number | 9-digit ABA RTN |
| account_number | Encrypted |
| account_type | checking, savings |
| company_identification | 10-digit company ID for ACH |
| odfi_name | Originating Depository Financial Institution |
| prenote_verified_at | Last successful prenote confirmation |

Prenotes are required for new accounts; the pack tracks prenote status and blocks live entries until confirmed.

### 4.3 Return and NOC handling

The pack parses incoming ACH return files (ACK/ATX) and maps return codes to actions:

| Code | Meaning | Action |
|------|---------|--------|
| R01 | Account closed | Notify AP/payroll, request new account |
| R02 | Account invalid | Same as R01 |
| R03 | No account/unable to locate | Verify account details |
| R04 | Invalid account number | Correct and retry |
| R05 | Improper debit to consumer | Review authorisation |
| R10 | Customer advises not authorised | Reverse, investigate fraud |
| C01-C05 | Notification of Change | Update bank account record automatically |

Returns create audit events and block future entries to the same account until resolved.

---

## 5. Address and Phone Formats

### 5.1 Postal address

USPS Publication 28 standard:

```
{delivery_address_line}
{secondary_address_line}           // Apt, Ste, Unit, PO Box
{city}, {state_abbreviation} {zip5}-{zip4}
```

Validation rules:

- State: 2-letter USPS abbreviation (50 states + DC + territories)
- ZIP: 5 digits or ZIP+4 (9 digits with hyphen)
- City: matched against USPS City-State file to detect misspellings
- Street suffixes normalised (STREET → ST, AVENUE → AVE, etc.)
- Secondary unit designators validated (APT, STE, UNIT, #, RM)

The pack exposes `fn validate_us_address(addr: &mut Address) -> ValidationResult` that corrects casing, expands/abbreviates per USPS standards, and flags undeliverable addresses.

### 5.2 Phone number

NANP format: `(NXX) NXX-XXXX` where N = 2–9, X = 0–9.

Storage: E.164 (`+1XXXXXXXXXX`) in the database; display formatted per user preference.

Validation: area code and exchange validity against NANPA assignments; toll-free (800, 888, 877, 866, 855, 844, 833) recognised separately.

---

## 6. Fiscal Conventions

### 6.1 Fiscal year

Default: calendar year (Jan 1 – Dec 31). Tenants may elect a fiscal year ending on the last day of any month (IRS §441). Stored in `tenant.fiscal_year_end_month` (1–12).

Quarter boundaries derive from the fiscal year end:

| Fiscal year end | Q1 | Q2 | Q3 | Q4 |
|-----------------|----|----|----|-----|
| December | Jan-Mar | Apr-Jun | Jul-Sep | Oct-Dec |
| March | Apr-Jun | Jul-Sep | Oct-Dec | Jan-Mar |
| June | Jul-Sep | Oct-Dec | Jan-Mar | Apr-Jun |
| September | Oct-Dec | Jan-Mar | Apr-Jun | Jul-Sep |

All tax-period calculations use the tenant's fiscal calendar.

### 6.2 Currency and number formats

- Currency: USD (`$`), symbol before amount, comma thousands separator, period decimal: `$1,234,567.89`
- Negative amounts: parentheses in financial statements `($1,234.56)`, minus sign elsewhere
- Percentage: one decimal place unless whole: `6.25 %`, `8 %`
- Dates: ISO 8601 internally (`2026-12-05`); display `MM/DD/YYYY` per US convention

### 6.3 Accounting conventions

- GAAP (ASC) as default accounting framework
- Revenue recognition: ASC 606 five-step model
- Lease accounting: ASC 842
- Inventory: FIFO, LIFO or weighted average (tenant election stored in `tenant.accounting_policy`)
- Depreciation: MACRS (GDS/ADS) for tax; straight-line or declining balance for book

---

## 7. Compliance Reports

### 7.1 Scheduled reports

| Report | Frequency | Audience | Content |
|--------|-----------|----------|---------|
| Sales tax liability summary | Monthly | Finance | Nexus jurisdictions, taxable sales, tax collected, remit-by dates |
| 1099 filing status | January | Finance/AP | Forms generated, filed, accepted/rejected, missing TINs |
| Payroll tax deposit reconciliation | Per deposit cycle | Payroll | Calculated vs deposited, variance, penalty risk |
| Quarterly 941 preview | 15 days before due | Payroll | Projected liability, deposit history, estimated balance due |
| Annual W-2/W-3 register | January | Payroll/HR | Employee wage/tax summary, SSA submission status |
| ACH return ageing | Weekly | Treasury | Open returns > 5 days, unresolved NOCs |
| Exemption certificate expiry | Monthly | Sales/Finance | Certificates expiring within 60 days, missing for active customers |

### 7.2 On-demand reports

- **Audit trail export**: all tax-related transactions for a period, hash-chained, exportable as CSV/PDF.
- **Nexus analysis**: revenue and transaction counts by jurisdiction with economic-nexus threshold comparison.
- **Vendor TIN validation report**: W-9 status, TIN match results, blocked payments.
- **Bank account health**: prenote status, recent returns, dormant accounts.

### 7.3 Regulatory filing calendar

The pack maintains a `us_filing_deadlines` table populated annually from IRS, SSA and state agency publications. Deadlines auto-adjust for weekends and federal holidays. Alerts fire 30, 14 and 3 days before each deadline via the platform notification system.

---

## 8. Data Privacy and Security

- TINs, bank account numbers and W-9 documents are encrypted at rest using the platform vault service (AES-256-GCM, key rotation per tenant).
- Access to PII requires the `us_pii_read` permission set; modifications require `us_pii_write` and produce an audit event.
- ACH files are generated in a temporary encrypted workspace and deleted after transmission; never persisted in plaintext.
- IRS e-file credentials (TCC, PIN) are stored exclusively in the vault; no logging of credential values.

---

## 9. Test Plan

Each section above has corresponding acceptance tests in `packs/us/tests/`:

| Module | Test coverage |
|--------|---------------|
| Sales tax | Nexus detection across all four types; rate lookup with overlapping effective dates; exemption validation against mock state APIs; provider hook contract tests for all three implementations |
| 1099/W-9 | W-9 validation (valid, stale, missing); 1099 threshold aggregation; FIRE file format validation against IRS schema |
| Payroll | Fed withholding against IRS Pub 15-T test vectors; FICA wage-base capping; SUI rate application; W-2 EFW2 format |
| ACH/NACHA | File generation for each entry class; routing number checksum; return code parsing; NOC auto-update |
| Address/Phone | USPS CASS-equivalent validation suite; NANP edge cases |
| Fiscal | Quarter boundary calculation for all 12 fiscal-year-end months; holiday-adjusted deadline computation |
| Compliance | Report output snapshot tests; filing-calendar completeness against known 2026 deadlines |

Integration tests run against a Postgres test container with the full platform core loaded, verifying RLS isolation between tenants.

---

## 10. Open Questions

1. **Sales-tax provider selection**: owner to confirm default provider (Avalara vs Vertex) and whether a free-tier option is needed for small tenants.
2. **State UI rate sourcing**: some states publish rates only via PDF; determine whether OCR or manual entry is acceptable for M2.
3. **IRS e-file enrolment**: the owner must obtain a TCC and transmitter key; timeline affects 1099/W-2 electronic filing availability.
4. **Local income tax granularity**: ZIP+4 overlay covers most cases but some localities use non-standard boundaries; evaluate GeoAPI vs static mapping.
5. **ACH same-day entries**: NACHA same-day ACH has separate windows and limits; defer to M5 unless early adopters require it.

---

*Spec version: 0.1 · Author: pc2-sk-5 · Date: 2026-12-05 · Row: BL4544*
---

## 11. Data Model (Consolidated)

All tables include `tenant_id` and are protected by RLS. The canonical CREATE TABLE sketches below consolidate definitions from §§1–7.

```sql
CREATE TABLE us_tax_rates (
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    jurisdiction_code TEXT NOT NULL,
    jurisdiction_type TEXT NOT NULL CHECK (jurisdiction_type IN ('state','county','city','special')),
    tax_type TEXT NOT NULL DEFAULT 'sales',
    rate NUMERIC(8,5) NOT NULL,
    effective_from DATE NOT NULL,
    effective_to DATE,
    provider TEXT NOT NULL DEFAULT 'avalara',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE us_tax_rates ENABLE ROW LEVEL SECURITY;
CREATE POLICY us_tax_rates_tenant ON us_tax_rates USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE us_tax_exemption (
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    party_id UUID NOT NULL,
    state_code TEXT NOT NULL,
    exemption_type TEXT NOT NULL,
    certificate_number TEXT,
    issued_date DATE NOT NULL,
    expiry_date DATE,
    verification_status TEXT NOT NULL DEFAULT 'pending' CHECK (verification_status IN ('pending','verified','manual_review_required','expired')),
    verified_at TIMESTAMPTZ
);
ALTER TABLE us_tax_exemption ENABLE ROW LEVEL SECURITY;
CREATE POLICY us_tax_exemption_tenant ON us_tax_exemption USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE us_w9 (
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    vendor_id UUID NOT NULL,
    tin_type TEXT NOT NULL CHECK (tin_type IN ('ein','ssn')),
    tin_hash BYTEA NOT NULL,
    legal_name TEXT NOT NULL,
    business_type TEXT,
    received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    is_stale BOOLEAN GENERATED ALWAYS AS (received_at < now() - INTERVAL '3 years') STORED
);
ALTER TABLE us_w9 ENABLE ROW LEVEL SECURITY;
CREATE POLICY us_w9_tenant ON us_w9 USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE us_bank_account (
    tenant_id UUID NOT NULL REFERENCES tenant(id),
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    label TEXT NOT NULL,
    routing_number TEXT NOT NULL,
    account_number_encrypted BYTEA NOT NULL,
    account_type TEXT NOT NULL CHECK (account_type IN ('checking','savings')),
    bank_name TEXT NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE
);
ALTER TABLE us_bank_account ENABLE ROW LEVEL SECURITY;
CREATE POLICY us_bank_account_tenant ON us_bank_account USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

---

## 12. API Surface

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/us/tax/nexus` | List jurisdictions where tenant has nexus |
| GET | `/api/v1/us/tax/rates` | Lookup sales tax rate for address |
| POST | `/api/v1/us/tax/exemptions` | Upload exemption certificate |
| GET | `/api/v1/us/tax/exemptions` | List exemptions (filterable by party, state, status) |
| POST | `/api/v1/us/w9` | Submit W-9 for vendor |
| GET | `/api/v1/us/w9/{vendor_id}` | Get current W-9 status |
| POST | `/api/v1/us/1099/generate` | Generate 1099 forms for tax year |
| POST | `/api/v1/us/1099/file` | Submit 1099s to IRS FIRE system |
| POST | `/api/v1/us/payroll/calculate` | Calculate federal + state withholding for pay period |
| POST | `/api/v1/us/ach/generate` | Generate NACHA file for batch payment |
| POST | `/api/v1/us/ach/parse-return` | Parse ACH return/NOC file |
| GET | `/api/v1/us/compliance/calendar` | Upcoming filing deadlines |
| GET | `/api/v1/us/compliance/reports` | List available compliance reports |
| POST | `/api/v1/us/compliance/reports/{type}/generate` | Generate specific compliance report |

All endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Error responses follow RFC 7807 Problem Details format.

---

## 13. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 64 | Tax calculation (multi-jurisdiction) |
| 356 | Country-specific localisation packs |
| 357 | Electronic invoicing (PEPPOL, GST e-invoice) — US e-file subset |
| 358 | Banking formats (SEPA, NACHA, ISO 20022) — NACHA portion |
| 359 | Tax engine integration (Avalara, Vertex hooks) |
| 360 | Statutory reporting (country-specific filings) |
