# US Payroll Specification (BL4579)

**Status:** draft  
**Milestone:** M4 (Payroll)  
**Scope:** United States federal and state payroll for Sankasi Platform  

This spec defines the data model, API surface and test plan for the `crates/payroll-us` crate. It covers gross-to-net calculation with federal, state and FICA withholding tables (as embedded data), pre/post-tax deductions, pay run posting to the ledger, W-2 data generation, and NACHA payment file output (no live bank calls).

Mapped to docs/COVERAGE.md rows: HR/Payroll US payroll engine.

---

## 1. Data Model

### 1.1 Employee Pay Record

```rust
pub struct EmployeePay {
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    pub ssn_last_four: String,          // last 4 digits only; full SSN encrypted at rest
    pub filing_status: FilingStatus,    // Single, MarriedFilingJointly, HeadOfHousehold
    pub allowances: u32,                // W-4 allowances (pre-2020 form compatibility)
    pub w4_step2_multiple_jobs: bool,   // 2020+ W-4 Step 2 checkbox
    pub additional_withholding: Decimal,// extra federal withholding per pay period
    pub state_code: String,             // two-letter state code
    pub state_filing_status: Option<String>,
    pub gross_pay: Decimal,             // gross earnings for the pay period
    pub pay_frequency: PayFrequency,    // Weekly, BiWeekly, SemiMonthly, Monthly
    pub ytd_gross: Decimal,             // year-to-date gross before this pay
    pub ytd_federal_tax: Decimal,       // YTD federal income tax withheld
    pub ytd_social_security: Decimal,   // YTD SS tax withheld
    pub ytd_medicare: Decimal,          // YTD Medicare tax withheld
}
```

### 1.2 Deduction

```rust
pub struct Deduction {
    pub id: Uuid,
    pub name: String,                   // e.g. "401(k)", "Health Insurance", "Garnishment"
    pub amount: Decimal,
    pub tax_treatment: TaxTreatment,    // PreTax, PostTax, Roth
    pub deduction_type: DeductionType,  // Voluntary, Involuntary, Benefit
}

pub enum TaxTreatment { PreTax, PostTax, Roth }
pub enum DeductionType { Voluntary, Involuntary, Benefit }
```

### 1.3 Pay Stub

```rust
pub struct PayStub {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    pub pay_period_start: NaiveDate,
    pub pay_period_end: NaiveDate,
    pub pay_date: NaiveDate,
    pub gross_pay: Decimal,
    pub pre_tax_deductions: Decimal,
    pub taxable_wages: Decimal,         // gross - pre-tax deductions
    pub federal_income_tax: Decimal,
    pub social_security_tax: Decimal,
    pub medicare_tax: Decimal,
    pub state_income_tax: Decimal,
    pub post_tax_deductions: Decimal,
    pub net_pay: Decimal,
    pub ytd_gross: Decimal,
    pub ytd_federal_tax: Decimal,
    pub ytd_ss_tax: Decimal,
    pub ytd_medicare: Decimal,
    pub ytd_state_tax: Decimal,
    pub ytd_net: Decimal,
    pub deductions: Vec<DeductionBreakdown>,
}
```

### 1.4 W-2 Data

```rust
pub struct W2Data {
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    pub tax_year: i32,
    pub wages_tips_compensation: Decimal,     // Box 1
    pub federal_income_tax_withheld: Decimal, // Box 2
    pub social_security_wages: Decimal,       // Box 3
    pub social_security_tax_withheld: Decimal,// Box 4
    pub medicare_wages_tips: Decimal,         // Box 5
    pub medicare_tax_withheld: Decimal,       // Box 6
    pub state_wages: Decimal,                 // Box 16
    pub state_income_tax: Decimal,            // Box 17
    pub employer_ein: String,
    pub employer_name: String,
    pub employer_address: String,
}
```

### 1.5 NACHA Payment File

```rust
pub struct NachaFile {
    pub company_name: String,
    pub company_identification: String,       // EIN or tax ID
    pub originating_dfi_routing: String,      // 9-digit routing number
    pub company_entry_description: String,    // e.g. "PAYROLL"
    pub effective_entry_date: NaiveDate,
    pub entries: Vec<NachaEntry>,
}

pub struct NachaEntry {
    pub transaction_code: NachaTransactionCode, // 22=checking credit, 32=savings credit
    pub receiving_dfi_routing: String,          // 8 digits + check digit
    pub account_number: String,
    pub amount: Decimal,                        // in cents
    pub individual_id: String,                  // employee ID or SSN
    pub individual_name: String,
}
```

---

## 2. Withholding Tables (Embedded Data)

### 2.1 Federal Income Tax (2024 Percentage Method)

Tables are embedded as const arrays in `federal_tables.rs`. Covers:
- Single / Married Filing Jointly / Head of Household
- Weekly, BiWeekly, SemiMonthly, Monthly pay periods
- Standard deduction amounts by filing status
- Marginal rate brackets: 10%, 12%, 22%, 24%, 32%, 35%, 37%

### 2.2 FICA

- Social Security: 6.2% on wages up to $168,600 (2024 wage base)
- Medicare: 1.45% on all wages; Additional Medicare 0.9% above $200,000 (single) / $250,000 (MFJ)

### 2.3 State Income Tax

State tables embedded for CA, NY, TX (no state income tax), FL (no state income tax), WA (no state income tax). Each state has its own bracket structure and standard deduction. States without income tax return zero.

---

## 3. API Surface

### 3.1 Core Functions

```rust
/// Calculate a single pay stub from employee data and deductions.
pub fn calculate_pay_stub(
    employee: &EmployeePay,
    deductions: &[Deduction],
) -> Result<PayStub, PayrollError>;

/// Generate W-2 data for an employee for a given tax year.
pub fn generate_w2(
    employee_id: Uuid,
    tenant_id: Uuid,
    tax_year: i32,
    pay_stubs: &[PayStub],
    employer: &EmployerInfo,
) -> W2Data;

/// Generate a NACHA ACH file for a batch of pay stubs.
pub fn generate_nacha_file(
    company: &NachaCompanyInfo,
    pay_stubs: &[PayStub],
    bank_accounts: &HashMap<Uuid, BankAccount>,
) -> Result<String, PayrollError>; // returns NACHA-formatted string

/// Post a pay run to the ledger as journal entries.
pub fn post_pay_run_to_ledger(
    pay_stubs: &[PayStub],
    tenant_id: Uuid,
    ledger_poster: &dyn LedgerPoster,
) -> Result<Vec<Uuid>, PayrollError>; // returns document IDs
```

### 3.2 Ledger Integration Trait

```rust
pub trait LedgerPoster: Send + Sync {
    fn post_journal(&self, entry: JournalEntry) -> Result<Uuid, String>;
}
```

The payroll crate does not depend on `sankasi-ledger` directly; it uses the trait so tests can mock it and production wires the real implementation.

---

## 4. Test Plan

| Test | Description | Acceptance |
|------|-------------|------------|
| `bl4579_federal_single_weekly` | Single filer, $1000/week, no deductions | Federal tax matches IRS Publication 15-T table |
| `bl4579_federal_married_biweekly` | MFJ, $3000/biweekly, 401(k) pre-tax | Taxable wages reduced by 401(k); tax computed on remainder |
| `bl4579_fica_social_security_cap` | Employee at $168,000 YTD, earns $2,000 more | SS tax only on $600 remaining; Medicare on full $2,000 |
| `bl4579_fica_additional_medicare` | Single filer earning $250,000 YTD | Additional 0.9% Medicare on $50,000 above threshold |
| `bl4579_state_ca_brackets` | CA resident, $5000/month, single | CA state tax matches CA EDD withholding table |
| `bl4579_state_tx_zero` | TX resident | State income tax = $0.00 |
| `bl4579_pre_tax_deduction_reduces_taxable` | $500 health insurance pre-tax | Taxable wages = gross - $500; tax computed on reduced amount |
| `bl4579_post_tax_deduction_after_tax` | $200 garnishment post-tax | Net pay reduced by $200 after all taxes computed |
| `bl4579_w2_aggregation` | 26 biweekly pay stubs | W-2 boxes sum correctly from pay stub YTD values |
| `bl4579_nacha_format` | 3 employees, checking accounts | Output is valid NACHA format with correct record types |
| `bl4579_ledger_posting` | Pay run with 2 employees | Journal entries posted: debit wages expense, credit cash, credit liabilities |
| `bl4579_full_payroll_cycle` | End-to-end: employee → pay stub → W-2 → NACHA → ledger | All components integrate correctly |

---

## 5. COVERAGE Mapping

| COVERAGE Row | Feature | BL4579 Coverage |
|--------------|---------|-----------------|
| HR Payroll US | Gross-to-net calculation | `calculate_pay_stub()` |
| HR Payroll US | Federal withholding | `federal_tables.rs` + percentage method |
| HR Payroll US | State withholding | `state_tables.rs` (CA, NY, TX, FL, WA) |
| HR Payroll US | FICA (SS + Medicare) | `fica.rs` with wage base caps |
| HR Payroll US | Pre/post-tax deductions | `Deduction` model + tax treatment |
| HR Payroll US | W-2 generation | `generate_w2()` |
| HR Payroll US | NACHA ACH files | `generate_nacha_file()` |
| HR Payroll US | Ledger integration | `post_pay_run_to_ledger()` via trait |