# India Country Pack Specification (BL4545)

**Status:** draft  
**Milestone:** M2 (Accounting core), M4 (Payroll, Banking, Compliance)  
**Scope:** Indian federal and state business compliance for Sankasi Platform  

This spec defines the interfaces, data models and behaviour that the `packs/in` module must expose to the platform core. No country logic lives in the core; every rule here is behind a stable trait or configuration surface so that other packs (US, GB, …) can coexist. The India pack covers GST, TDS/TCS, PAN/GSTIN validation, payroll statutory deductions, Indian numbering conventions, UPI/NEFT banking, and the April–March fiscal year.

---

## 1. Goods and Services Tax (GST)

### 1.1 GST structure

India's GST is a dual-rate consumption tax with three components determined by the **place of supply**:

| Component | Applies when | Rate relationship |
|-----------|-------------|-------------------|
| CGST (Central GST) | Intra-state supply (supplier and recipient in same state/UT) | Half of applicable GST rate |
| SGST (State GST) / UTGST | Intra-state supply | Half of applicable GST rate; UTGST replaces SGST in Union Territories without legislature |
| IGST (Integrated GST) | Inter-state supply, imports, SEZ supplies | Equal to CGST + SGST combined rate |

Standard GST rate slabs: 0 %, 5 %, 12 %, 18 %, 28 %. Special rates exist for specific goods (e.g., precious metals at 3 %). Cess may apply on top of the highest slab for luxury/demerit goods.

### 1.2 Place of supply rules

The pack implements place-of-supply determination per the IGST Act, 2017:

| Supply type | Rule | Result |
|-------------|------|--------|
| Goods (general) | Location of goods at time of delivery | State where goods are delivered |
| Goods (movement) | Location where movement terminates for delivery | Destination state |
| Services (B2B general) | Recipient's registered location | Recipient state |
| Services (B2C general) | Supplier's location if recipient unregistered; else recipient address | Depends on registration |
| Services (immovable property) | Location of property | Property state |
| Services (events/admission) | Place of event | Event state |
| Exports | Outside India | Zero-rated (IGST refundable or LUT bond) |
| Imports | Port of entry | IGST at customs |
| SEZ supplies | SEZ unit location | Zero-rated |

Interface:

```rust
trait InGst {
    fn determine_tax_components(&self, supplier_gstin: &Gstin, recipient_gstin: Option<&Gstin>,
                                 place_of_supply: &StateCode, item_hsn: &HsnSac) -> Result<GstBreakdown>;
    fn validate_gstin(&self, gstin: &str) -> Result<GstinValidation>;
    fn compute_liability(&self, tenant_id: TenantId, period: GstPeriod) -> Result<GstLiability>;
}
```

`GstBreakdown` returns per-component amounts: `{ cgst, sgst, igst, cess, total }`.

### 1.3 HSN/SAC codes

Every taxable line item must carry an HSN (goods) or SAC (services) code:

- **HSN**: 4-digit (turnover ≤ ₹5 Cr), 6-digit (₹5–50 Cr), or 8-digit (> ₹50 Cr or exports)
- **SAC**: 6-digit service classification

Stored in `in_hsn_sac_master`:

```sql
CREATE TABLE in_hsn_sac_master (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    code          VARCHAR(8) NOT NULL UNIQUE,
    description   TEXT NOT NULL,
    code_type     TEXT NOT NULL CHECK (code_type IN ('HSN', 'SAC')),
    gst_rate      NUMERIC(5,2) NOT NULL,  -- standard rate; overridden by item-specific config
    cess_rate     NUMERIC(5,2),           -- applicable cess percentage, if any
    effective_from DATE NOT NULL,
    effective_to   DATE,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ON in_hsn_sac_master (code, effective_from DESC);
```

The pack ships quarterly updates from CBIC notifications via `in_hsn_sac_sync` job.

### 1.4 E-invoice (IRN generation)

E-invoicing is mandatory for taxpayers with aggregate turnover ≥ ₹5 Cr (threshold revised periodically). The pack integrates with the Invoice Registration Portal (IRP):

1. Generate JSON payload per e-invoice schema (INV-1 format, version 1.1+)
2. Submit to IRP via authenticated API (GSP or direct)
3. Receive IRN (Invoice Reference Number) + QR code + signed JSON
4. Store IRN in `in_einvoice_registry`:

```sql
CREATE TABLE in_einvoice_registry (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    invoice_id      UUID NOT NULL REFERENCES erp_invoice(id),
    irn             VARCHAR(64) NOT NULL UNIQUE,
    ack_no          VARCHAR(32) NOT NULL,
    ack_date        TIMESTAMPTZ NOT NULL,
    qr_code         BYTEA NOT NULL,           -- PNG image
    signed_payload  JSONB NOT NULL,           -- IRP-signed JSON
    irn_cancelled   BOOLEAN NOT NULL DEFAULT FALSE,
    cancel_reason   TEXT,
    cancelled_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

5. Cancel IRN within 24 hours if needed (post-facto cancellation requires credit note)
6. Print QR code on invoices automatically

Interface:

```rust
trait InEinvoice {
    fn generate_irn(&self, invoice: &ErpInvoice) -> Result<EinvoiceResult>;
    fn cancel_irn(&self, irn: &str, reason: &str) -> Result<()>;
    fn verify_irn(&self, irn: &str) -> Result<EinvoiceVerification>;
}
```

### 1.5 E-way bill

Required for movement of goods valued > ₹50,000 (inter-state) or as per state rules (intra-state). The pack generates e-way bills via the NIC portal API:

- **Part A**: consignor/consignee details, HSN, value, reason for movement
- **Part B**: transporter details, vehicle number, distance

Stored in `in_eway_bill_registry` with lifecycle tracking (generated, extended, cancelled, expired). Consolidated e-way bills supported for multiple invoices in one vehicle.

### 1.6 GST returns

| Return | Frequency | Content | Due date |
|--------|-----------|---------|----------|
| GSTR-1 | Monthly/Quarterly (QRMP scheme) | Outward supplies (sales), debit/credit notes, HSN summary | 11th of following month (monthly) or 13th of month after quarter end |
| GSTR-3B | Monthly/Quarterly | Summary return: outward supplies, ITC claimed, tax payment, interest/penalty | 20th of following month (monthly) or 22nd/24th (quarterly) |
| GSTR-9 | Annual | Annual return consolidating all monthly/quarterly returns | 31 December of next FY |
| GSTR-9C | Annual (audit) | Reconciliation statement for turnover > ₹5 Cr | With GSTR-9 |
| CMP-08 | Quarterly (composition scheme) | Statement of self-assessed tax | 18th of month after quarter end |

The pack prepares return data from ledger transactions and exposes preview/review before filing. Actual filing uses GSTN API via GSP partner or direct integration. Filing status tracked in `in_gst_return_filing`:

```sql
CREATE TABLE in_gst_return_filing (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    return_type     TEXT NOT NULL CHECK (return_type IN ('GSTR-1','GSTR-3B','GSTR-9','GSTR-9C','CMP-08')),
    period_year     INTEGER NOT NULL,
    period_month    INTEGER CHECK (period_month BETWEEN 1 AND 12),
    period_quarter  INTEGER CHECK (period_quarter BETWEEN 1 AND 4),
    status          TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','reviewed','filed','accepted','rejected','amended')),
    arn             VARCHAR(32),              -- Application Reference Number from GSTN
    filed_at        TIMESTAMPTZ,
    acknowledgement JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

### 1.7 Input Tax Credit (ITC)

The pack tracks ITC eligibility per Section 16 of the CGST Act:

- Match inward supplies against supplier-filed GSTR-1 (auto-populated GSTR-2B)
- Flag ineligible ITC: personal use, exempt supplies, blocked credits under Section 17(5)
- Reconcile books vs GSTR-2B monthly; surface mismatches in compliance dashboard
- Reverse ITC on non-payment within 180 days of invoice date

---

## 2. TDS and TCS

### 2.1 TDS (Tax Deducted at Source)

The pack calculates TDS on payments per the Income Tax Act, 1961:

| Section | Payment type | Rate (FY 2026-27) | Threshold |
|---------|-------------|--------------------|-----------|
| 194C | Contractor/sub-contractor | 1 % (individual/HUF), 2 % (others) | ₹30,000 single / ₹1,00,000 annual |
| 194J | Professional fees, royalty, technical services | 2 % (technical), 10 % (professional/royalty) | ₹30,000 annual |
| 194I | Rent (land/building/furniture) | 2 % (plant/machinery), 10 % (others) | ₹2,40,000 annual |
| 194Q | Purchase of goods | 0.1 % | ₹50,00,000 annual |
| 195 | Non-resident payments | Per DTAA / Act rates | Varies |
| 192 | Salary | Per income tax slab | As per estimated income |
| 194A | Interest (other than securities) | 10 % | ₹40,000 (₹50,000 for senior citizens) |
| 194H | Commission/brokerage | 5 % | ₹15,000 annual |

TDS is calculated at the time of credit or payment, whichever is earlier. The pack:

1. Determines applicable section based on payment category and payee type
2. Checks PAN availability; applies higher rate (20 %) if PAN not furnished
3. Computes deduction amount respecting thresholds and cumulative annual totals
4. Generates TDS challan (Form 26QB for salary, ITNS 281 for others)
5. Tracks deposit status and quarterly return filing (Form 24Q, 26Q, 27Q, 27EQ)

### 2.2 TCS (Tax Collected at Source)

Applicable on specified sales categories:

| Section | Goods/services | Rate | Threshold |
|---------|---------------|------|-----------|
| 206C(1H) | Sale of goods | 0.1 % | ₹50,00,000 annual per buyer |
| 206C(1F) | Motor vehicles > ₹10L | 1 % | Per transaction |
| 206C(1G) | Overseas tour packages / remittance > ₹7L | 5 % / 20 % | Per transaction |

TCS collected at point of sale; deposited monthly; quarterly return in Form 27EQ.

### 2.3 Lower/no deduction certificates

The pack stores valid lower-deduction and nil-deduction certificates (Section 197) in `in_tds_certificates` and applies reduced rates automatically when a valid certificate exists for the payee-section combination.

---

## 3. PAN and GSTIN Validation

### 3.1 PAN (Permanent Account Number)

Format: `AAAAA9999A` — five letters, four digits, one letter.

Validation rules:
- Character-level regex check
- Fourth character indicates entity type: P (individual), C (company), H (HUF), F (firm), A (AOP), T (trust), B (BOI), J (artificial juridical person), G (government), L (local authority)
- Name-PAN verification via NSDL/PAN Verification API (optional, requires API key)
- Duplicate PAN detection across tenants (shared lookup cache)

Stored encrypted in `party.pan` (platform core field); the pack provides validation hooks on write.

### 3.2 GSTIN (Goods and Services Tax Identification Number)

Format: `22AAAAA9999A1Z5` — 15 characters:
- Positions 1-2: state code (numeric, per GST state code list)
- Positions 3-12: PAN
- Position 13: entity number within same PAN (1-9, then A-Z)
- Position 14: always 'Z'
- Position 15: checksum (alphanumeric, mod-36 algorithm)

Validation:
1. Length = 15
2. State code ∈ valid set (01-38 + 97 for miscellaneous)
3. Positions 3-12 pass PAN validation
4. Position 14 = 'Z'
5. Checksum verification using the official algorithm
6. Active status check via GSTN public search API (rate-limited; cached for 24h)

Interface:

```rust
trait InIdentityValidation {
    fn validate_pan(&self, pan: &str) -> Result<PanValidation>;
    fn validate_gstin(&self, gstin: &str) -> Result<GstinValidation>;
    fn verify_gstin_active(&self, gstin: &str) -> Result<GstinActiveStatus>;
}
```

---

## 4. Payroll Statutory Deductions

### 4.1 Provident Fund (EPF)

Under the Employees' Provident Funds and Miscellaneous Provisions Act, 1952:

| Component | Employee share | Employer share | Wage ceiling |
|-----------|---------------|----------------|--------------|
| EPF | 12 % of basic + DA | 12 % of basic + DA | ₹15,000/month (mandatory coverage threshold) |
| EPS (pension) | — | 8.33 % of basic + DA (capped at ₹1,250/month contribution) | ₹15,000/month |
| EDLI (insurance) | — | 0.5 % of basic + DA | ₹15,000/month |
| Admin charges | — | 0.5 % of basic + DA | ₹15,000/month |

Voluntary PF (VPF): employee may contribute above 12 %; employer match optional.

The pack:
- Calculates monthly PF/EPS/EDLI deductions per employee
- Generates ECR (Electronic Challan cum Return) file for EPFO portal upload
- Tracks UAN (Universal Account Number) linkage per employee
- Handles inter-establishment transfers (Form 13)
- Generates Form 19 (final settlement), Form 10C (pension withdrawal), Form 31 (advance)

### 4.2 Employees' State Insurance (ESI)

Applicable when establishment employs ≥ 10 persons (≥ 20 in some states) and employee gross salary ≤ ₹21,000/month:

| Component | Employee share | Employer share |
|-----------|---------------|----------------|
| ESI contribution | 0.75 % of gross wages | 3.25 % of gross wages |

The pack generates ESI challans and monthly returns for ESIC portal submission.

### 4.3 Professional Tax (PT)

State-level tax on employment; rates and slabs vary by state. Example (Karnataka):

| Monthly salary | PT amount |
|---------------|-----------|
| Up to ₹15,000 | Nil |
| ₹15,001 – ₹20,000 | ₹200/month |
| Above ₹20,000 | ₹300/month |

The pack ships per-state PT slab tables in `data/in_professional_tax/*.json`, loaded at startup. Interface:

```rust
trait InProfessionalTax {
    fn calculate_pt(&self, state: &StateCode, monthly_salary: Decimal, as_of: Date) -> Result<Decimal>;
    fn pt_slab_table(&self, state: &StateCode) -> Vec<PtSlab>;
}
```

Monthly PT return filing and challan generation per state portal format.

### 4.4 Form 16 and Form 12BA

At financial year end, the pack generates:

- **Form 16**: TDS certificate for salaried employees (Part A: employer/TDS details; Part B: salary breakup, deductions under Chapter VI-A, tax computation)
- **Form 12BA**: Statement of perquisites and fringe benefits

Generation pipeline:
1. Aggregate salary components, exemptions, deductions (80C, 80D, HRA, LTA, etc.) for the FY
2. Compute total taxable income and tax liability per applicable slab regime (old vs new, employee election stored in `hr_employee.tax_regime`)
3. Render PDF per CBDT-prescribed format
4. Distribute via email or employee self-service portal

### 4.5 Income tax slabs (FY 2026-27 reference)

New regime (default):

| Income range | Rate |
|-------------|------|
| Up to ₹3,00,000 | Nil |
| ₹3,00,001 – ₹7,00,000 | 5 % |
| ₹7,00,001 – ₹10,00,000 | 10 % |
| ₹10,00,001 – ₹12,00,000 | 15 % |
| ₹12,00,001 – ₹15,00,000 | 20 % |
| Above ₹15,00,000 | 30 % |

Rebate under Section 87A: tax nil if total income ≤ ₹7,00,000 (new regime). Surcharge and health & education cess (4 %) applied on top.

Old regime available by election; includes deductions under Sections 80C–80U, HRA exemption, standard deduction ₹50,000, etc.

---

## 5. Indian Numbering System

### 5.1 Lakh and crore notation

Indian numbering uses groups of two digits after the first three:

| Value | Indian notation | Western equivalent |
|-------|----------------|-------------------|
| 1,00,000 | 1 lakh (L) | 100,000 |
| 10,00,000 | 10 lakh | 1,000,000 |
| 1,00,00,000 | 1 crore (Cr) | 10,000,000 |
| 1,00,00,00,000 | 100 crore | 1,000,000,000 |

Formatting rules:
- Comma placement: `12,34,56,789.00` (not `123,456,789.00`)
- Abbreviations: ₹1.5L, ₹3.2Cr in compact displays; full "lakh"/"crore" in formal documents
- Storage: always as plain numeric (`NUMERIC(18,2)`); formatting is a presentation-layer concern

The pack registers a locale formatter implementing the `NumberFormatter` trait:

```rust
impl NumberFormatter for InNumberFormatter {
    fn format_currency(&self, amount: Decimal, currency: &CurrencyCode) -> String;
    fn format_compact(&self, amount: Decimal) -> String;  // "₹3.2Cr"
    fn parse_display(&self, input: &str) -> Result<Decimal>;  // accepts both formats
}
```

### 5.2 Currency

- Base currency: INR (₹)
- Symbol position: prefix (`₹1,234.56`)
- Decimal separator: period (`.`)
- Thousands grouping: Indian system (2,2,3 pattern)
- Negative amounts: minus sign prefix in UI; parentheses in financial statements

---

## 6. Banking: UPI and NEFT

### 6.1 UPI (Unified Payments Interface)

For real-time retail payments (person-to-person, person-to-merchant):

- **VPA/UPI ID format**: `name@bankhandle` (e.g., `vendor@upi`)
- **Transaction limit**: ₹1,00,000 per transaction (configurable per bank)
- **Settlement**: real-time (IMPS rails)

The pack supports UPI collection via:
1. Static QR code generation (merchant VPA embedded)
2. Dynamic QR with amount and transaction reference
3. UPI Intent flow for app-based payments
4. Webhook-based payment confirmation from PSP/bank

Stored in `in_upi_transactions`:

```sql
CREATE TABLE in_upi_transactions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    upi_txn_id      VARCHAR(64) NOT NULL UNIQUE,
    vpa_payer       VARCHAR(128),
    vpa_payee       VARCHAR(128) NOT NULL,
    amount          NUMERIC(18,2) NOT NULL,
    currency        TEXT NOT NULL DEFAULT 'INR',
    status          TEXT NOT NULL CHECK (status IN ('initiated','success','failed','refunded','disputed')),
    reference       TEXT,                     -- internal invoice/payment reference
    response_code   VARCHAR(16),
    raw_callback    JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    settled_at      TIMESTAMPTZ
);
```

### 6.2 NEFT (National Electronic Funds Transfer)

For bulk/vendor payments and high-value transfers:

- **Batch processing**: half-hourly settlement cycles (RBI schedule)
- **No minimum/maximum limit** (banks may impose operational limits)
- **IFSC code required**: 11-character bank branch identifier

The pack generates NEFT instruction files in RBI-prescribed format for corporate banking portals:

```rust
trait InBanking {
    fn generate_neft_batch(&self, tenant_id: TenantId, payments: &[NeftPayment]) -> Result<NeftFile>;
    fn validate_ifsc(&self, ifsc: &str) -> Result<IfscValidation>;
    fn validate_upi_id(&self, vpa: &str) -> Result<VpaValidation>;
    fn reconcile_bank_statement(&self, tenant_id: TenantId, statement: &BankStatement) -> Result<ReconciliationResult>;
}
```

### 6.3 Bank account registry

`in_bank_accounts` extends the platform bank account model:

| Column | Type | Notes |
|--------|------|-------|
| ifsc_code | VARCHAR(11) | Validated against RBI IFSC directory |
| account_type | ENUM | savings, current, overdraft, loan |
| micr_code | VARCHAR(9) | For cheque processing |
| upi_vpa | VARCHAR(128) | Primary UPI ID for collections |
| neft_enabled | BOOLEAN | Whether NEFT outward is configured |
| rtgs_enabled | BOOLEAN | Whether RTGS is configured (for > ₹2,00,000) |

---

## 7. Fiscal Year and Accounting Conventions

### 7.1 Financial year

India's financial year runs **1 April to 31 March**. This is fixed by statute and cannot be changed by tenant election (unlike the US pack's configurable fiscal year end).

Stored in the pack as a constant:

```rust
const IN_FY_START_MONTH: u32 = 4;  // April
const IN_FY_END_MONTH: u32 = 3;    // March
```

Quarter boundaries:

| Quarter | Period |
|---------|--------|
| Q1 | 1 Apr – 30 Jun |
| Q2 | 1 Jul – 30 Sep |
| Q3 | 1 Oct – 31 Dec |
| Q4 | 1 Jan – 31 Mar |

All GST return periods, TDS quarters, advance tax instalments and annual filings derive from this calendar.

### 7.2 Assessment year

The assessment year (AY) follows the financial year: FY 2026-27 → AY 2027-28. Income earned in a FY is assessed in the subsequent AY. Tax forms and notices reference AY.

### 7.3 Accounting standards

- **Ind AS** (Indian Accounting Standards, converged with IFRS) for companies meeting applicability thresholds
- **AS** (Accounting Standards notified by ICAI) for smaller entities
- Tenant selects applicable framework in `tenant.accounting_policy.in_accounting_standard`

Revenue recognition: Ind AS 115 (equivalent to IFRS 15). Lease accounting: Ind AS 116.

### 7.4 Dates

- Internal storage: ISO 8601 (`2026-12-05`)
- Display: `DD/MM/YYYY` per Indian convention
- Financial year display: `FY 2026-27` or `FY27`

---

## 8. Address and Phone Formats

### 8.1 Postal address

Indian postal format (India Post):

```
{recipient_name}
{building/flat}, {street/locality}
{area/post office}
{city/town} - {PIN_CODE}
{state}, India
```

Validation rules:
- PIN code: 6 digits; first digit = zone, validated against India Post PIN directory
- State: one of 28 states + 8 UTs; matched against official list
- GST state code cross-reference: state name ↔ 2-digit GST state code mapping maintained in `in_state_codes`

### 8.2 Phone number

Indian numbering plan (TRAI):
- Mobile: `+91 XXXXX XXXXX` (10 digits after country code)
- Landline: `+91 STD_CODE NUMBER` (STD codes 2-4 digits)
- Toll-free: `1800 XXX XXXX`

Storage: E.164 (`+91XXXXXXXXXX`). Display: user preference (with or without spaces/hyphens).

Validation: mobile number series check against TRAI allocations; landline STD code validity.

---

## 9. Compliance Reports

### 9.1 Scheduled reports

| Report | Frequency | Audience | Content |
|--------|-----------|----------|---------|
| GST liability summary | Monthly | Finance | CGST/SGST/IGST breakdown, ITC available, net payable, due dates |
| GSTR-2B reconciliation | Monthly | Finance | Books vs auto-populated ITC, mismatch flags |
| TDS deduction summary | Monthly | Finance/AP | Deductions by section, payee-wise, deposit status |
| PF/ESI challan preview | Monthly | HR/Payroll | Contribution breakdown, employee-wise, due dates |
| E-invoice register | Daily | Finance | IRNs generated, pending, cancelled, errors |
| E-way bill expiry alert | Daily | Logistics | Bills expiring within 24h requiring extension |
| PAN/GSTIN validation report | Weekly | Master data team | Invalid/expired identifiers blocking transactions |
| Advance tax instalment reminder | Quarterly | Finance | Estimated liability, paid, balance due |

### 9.2 On-demand reports

- **GST audit trail**: all GST-related transactions for a period with hash chain verification
- **TDS certificate register**: Form 16/16A issued, pending, dispatched
- **Input tax credit ledger**: eligible, utilised, reversed, balance
- **Bank reconciliation**: NEFT/UPI/cheque matching against bank statement
- **Statutory compliance calendar**: upcoming deadlines for GST, TDS, PF, ESI, PT filings

### 9.3 Regulatory filing calendar

The pack maintains `in_filing_deadlines` populated annually from CBDT, CBIC, EPFO and ESIC publications. Deadlines auto-adjust for weekends and gazetted holidays. Alerts fire 30, 14, 7 and 3 days before each deadline via the platform notification system.

---

## 10. Data Model

All tables are tenant-scoped with RLS. Consolidated CREATE TABLE sketches for India pack-specific tables:

```sql
CREATE TABLE in_hsn_sac_master (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    code          VARCHAR(8) NOT NULL UNIQUE,
    description   TEXT NOT NULL,
    code_type     TEXT NOT NULL CHECK (code_type IN ('HSN', 'SAC')),
    gst_rate      NUMERIC(5,2) NOT NULL,
    cess_rate     NUMERIC(5,2),
    effective_from DATE NOT NULL,
    effective_to   DATE,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE in_einvoice_registry (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    invoice_id      UUID NOT NULL REFERENCES erp_invoice(id),
    irn             VARCHAR(64) NOT NULL UNIQUE,
    ack_no          VARCHAR(32) NOT NULL,
    ack_date        TIMESTAMPTZ NOT NULL,
    qr_code         BYTEA NOT NULL,
    signed_payload  JSONB NOT NULL,
    irn_cancelled   BOOLEAN NOT NULL DEFAULT FALSE,
    cancel_reason   TEXT,
    cancelled_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE in_einvoice_registry ENABLE ROW LEVEL SECURITY;
CREATE POLICY in_einvoice_registry_tenant ON in_einvoice_registry USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE in_gst_return_filing (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    return_type     TEXT NOT NULL CHECK (return_type IN ('GSTR-1','GSTR-3B','GSTR-9','GSTR-9C','CMP-08')),
    period_year     INTEGER NOT NULL,
    period_month    INTEGER CHECK (period_month BETWEEN 1 AND 12),
    period_quarter  INTEGER CHECK (period_quarter BETWEEN 1 AND 4),
    status          TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','reviewed','filed','accepted','rejected','amended')),
    arn             VARCHAR(32),
    filed_at        TIMESTAMPTZ,
    acknowledgement JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE in_gst_return_filing ENABLE ROW LEVEL SECURITY;
CREATE POLICY in_gst_return_filing_tenant ON in_gst_return_filing USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE in_upi_transactions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    upi_txn_id      VARCHAR(64) NOT NULL UNIQUE,
    vpa_payer       VARCHAR(128),
    vpa_payee       VARCHAR(128) NOT NULL,
    amount          NUMERIC(18,2) NOT NULL,
    currency        TEXT NOT NULL DEFAULT 'INR',
    status          TEXT NOT NULL CHECK (status IN ('initiated','success','failed','refunded','disputed')),
    reference       TEXT,
    response_code   VARCHAR(16),
    raw_callback    JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    settled_at      TIMESTAMPTZ
);
ALTER TABLE in_upi_transactions ENABLE ROW LEVEL SECURITY;
CREATE POLICY in_upi_transactions_tenant ON in_upi_transactions USING (tenant_id = current_setting('app.tenant_id')::UUID);

CREATE TABLE in_bank_accounts (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    account_label   TEXT NOT NULL,
    ifsc_code       VARCHAR(11) NOT NULL,
    account_number_encrypted BYTEA NOT NULL,
    account_type    TEXT NOT NULL CHECK (account_type IN ('savings','current','overdraft','loan')),
    micr_code       VARCHAR(9),
    upi_vpa         VARCHAR(128),
    neft_enabled    BOOLEAN NOT NULL DEFAULT FALSE,
    rtgs_enabled    BOOLEAN NOT NULL DEFAULT FALSE,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE
);
ALTER TABLE in_bank_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY in_bank_accounts_tenant ON in_bank_accounts USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

`in_hsn_sac_master` is shared reference data (no tenant_id). All other tables include `tenant_id` and RLS policies enforcing tenant isolation.

---

## 11. API Surface

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/in/gst/nexus` | Determine GST components for supply |
| POST | `/api/v1/in/gst/validate-gstin` | Validate GSTIN format and active status |
| GET | `/api/v1/in/gst/hsn-sac/{code}` | Lookup HSN/SAC rate and description |
| POST | `/api/v1/in/einvoice/generate-irn` | Generate IRN for invoice |
| POST | `/api/v1/in/einvoice/cancel-irn` | Cancel IRN within 24h window |
| GET | `/api/v1/in/einvoice/status/{irn}` | Check IRN verification status |
| POST | `/api/v1/in/eway-bill/generate` | Generate e-way bill for goods movement |
| GET | `/api/v1/in/gst/returns/{type}/preview` | Preview GSTR return data before filing |
| POST | `/api/v1/in/gst/returns/{type}/file` | File GST return via GSP/direct |
| GET | `/api/v1/in/gst/itc/reconciliation` | Books vs GSTR-2B ITC mismatch report |
| POST | `/api/v1/in/tds/calculate` | Calculate TDS on payment |
| GET | `/api/v1/in/tds/certificates` | List lower/no deduction certificates |
| POST | `/api/v1/in/payroll/pf/ecr` | Generate EPF ECR file |
| POST | `/api/v1/in/payroll/form16/generate` | Generate Form 16 for employee |
| POST | `/api/v1/in/banking/neft/generate` | Generate NEFT batch file |
| POST | `/api/v1/in/banking/upi/qr` | Generate UPI QR code |
| GET | `/api/v1/in/compliance/calendar` | Upcoming statutory filing deadlines |
| GET | `/api/v1/in/compliance/reports` | List available compliance reports |
| POST | `/api/v1/in/compliance/reports/{type}/generate` | Generate specific compliance report |
| POST | `/api/v1/in/identity/validate-pan` | Validate PAN format and entity type |

All endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Error responses follow RFC 7807 Problem Details format.

---

## 12. Data Privacy and Security

- PAN, Aadhaar (if stored), bank account numbers and GST credentials are encrypted at rest using the platform vault service (AES-256-GCM, key rotation per tenant)
- Access to PII requires the `in_pii_read` permission set; modifications require `in_pii_write` and produce an audit event
- GSTN/IRP API credentials stored exclusively in the vault; no logging of credential values
- E-invoice signed payloads retained per GST law retention requirements (minimum 6 years)
- TDS/TCS certificates accessible only to authorised finance roles

---

## 11. Test Plan

Each section has corresponding acceptance tests in `packs/in/tests/`:

| Module | Test coverage |
|--------|---------------|
| GST | Place-of-supply determination for all supply types; CGST/SGST/IGST split calculation; HSN rate lookup with effective-date precedence; e-invoice IRN generation against mock IRP; GSTR-1/3B data preparation snapshot tests |
| TDS/TCS | Section determination for all payment types; threshold accumulation across FY; PAN-not-available higher rate; lower-deduction certificate application; quarterly return data aggregation |
| PAN/GSTIN | Format validation edge cases; checksum verification; active-status API mock; entity-type extraction from PAN |
| Payroll | PF/EPS/EDLI calculation with wage ceiling; ESI eligibility and contribution; PT slab lookup for 5 sample states; Form 16 generation against known salary structures; old vs new regime tax computation |
| Numbering | Lakh/crore formatting round-trip; compact notation parsing; comma placement verification |
| Banking | IFSC validation; UPI ID format check; NEFT batch file format against RBI schema; bank statement reconciliation |
| Fiscal | FY boundary calculation; quarter derivation; assessment year mapping; holiday-adjusted deadline computation |
| Compliance | Report output snapshot tests; filing-calendar completeness against known FY 2026-27 deadlines |

Integration tests run against a Postgres test container with the full platform core loaded, verifying RLS isolation between tenants.

---

## 12. COVERAGE.md Rows Satisfied

This spec addresses the following COVERAGE.md rows:

| # | Feature Area | Status addressed |
|---|-------------|-----------------|
| 64 | Tax calculation (multi-jurisdiction) | §1 GST |
| 151 | State and country picklists | §8 address/state codes |
| 287 | Payroll (gross-to-net, tax, deductions) | §4 payroll statutory |
| 356 | Country-specific localisation packs | Entire spec |
| 357 | Electronic invoicing (PEPPOL, GST e-invoice) | §1.4 e-invoice |
| 358 | Banking formats (SEPA, NACHA, ISO 20022) | §6 UPI/NEFT |
| 359 | Tax engine integration | §1 GST provider hooks |
| 360 | Statutory reporting (country-specific filings) | §1.6 returns, §9 reports |

---

## 13. Open Questions

1. **GSTN API access model**: confirm whether to integrate directly with GSTN APIs or exclusively through a GSP partner. Direct access requires approval and infrastructure compliance; GSP adds cost but simplifies certification.
2. **E-invoice schema versioning**: IRP schema versions update periodically; define strategy for backward-compatible payload generation and migration testing cadence.
3. **State-specific PT slab maintenance**: professional tax slabs change via state budget notifications; determine update frequency and sourcing mechanism (manual vs scraped).
4. **Aadhaar storage policy**: Aadhaar linking is required for certain compliance flows but raises DPDP Act considerations; decide whether to store masked Aadhaar or only the last 4 digits + verification token.
5. **UPI PSP selection**: multiple PSPs exist (PhonePe, Google Pay, Paytm, bank-native); determine default PSP integration and whether to support multi-PSP routing.
6. **Composition scheme handling**: tenants under composition scheme have simplified GST but restricted ITC; model as tenant-level flag affecting §1 calculations.
7. **Reverse charge mechanism**: certain supplies attract reverse charge (recipient pays GST); enumerate applicable scenarios and integrate into §1.2 place-of-supply logic.

---

*Spec version: 0.1 · Author: pc1-h2 · Date: 2026-12-05 · Row: BL4545*