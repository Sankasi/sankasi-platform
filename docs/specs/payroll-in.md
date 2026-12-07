# India Payroll Spec (BL4580)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP  
**Covers:** India statutory payroll — salary structure (basic, HRA, allowances), Provident Fund (PF), Employees' State Insurance (ESI), Professional Tax (PT) by state, TDS on salary under old and new regimes, pay runs posting to the ledger, Form 16 data export, and bank payment files.

---

## 1. Scope and non-goals

This spec defines the **India payroll** subsystem within `packs/in`. It computes gross-to-net salary per employee per pay period, deducts statutory contributions, posts journal entries to the accounting ledger, and generates compliance outputs (Form 16, bank files).

**In scope:** salary structure components, PF (EPF + EPS), ESI, Professional Tax by state, TDS (old regime with deductions + new regime without), monthly pay runs, ledger posting, Form 16 annual summary, bank NEFT/RTGS payment files.

**Out of scope:** leave management, attendance integration, bonus/commission calculation, gratuity computation, labour welfare fund, contractor payroll, payroll for other countries. These reference payroll tables but have their own specs or country packs.

---

## 2. Data Model

### 2.1 Salary Structure

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | text | e.g. "Senior Engineer", "Sales Rep" |
| `description` | text? | |
| `is_active` | bool | Inactive structures cannot be assigned |
| `created_at` | timestamptz | |
| `updated_at` | timestamptz | |

### 2.2 Salary Component

Defines each earnings/deduction line in a structure.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `structure_id` | uuid | FK → salary_structure |
| `component_type` | enum | `earnings`, `deduction`, `employer_contribution` |
| `code` | text | Unique within structure: `BASIC`, `HRA`, `DA`, `TA`, `PF_EMP`, `PF_ER`, `ESI_EMP`, `ESI_ER`, `PT`, `TDS`, `NET_PAY` |
| `name` | text | Human-readable label |
| `calculation_type` | enum | `fixed`, `percentage_of_basic`, `percentage_of_gross`, `formula`, `statutory` |
| `value` | numeric(18,2)? | Fixed amount or percentage |
| `formula` | text? | Expression for formula-type components |
| `is_taxable` | bool | Whether included in taxable income |
| `sort_order` | int | Display/calculation order |
| `is_active` | bool | |

### 2.3 Employee Salary Assignment

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `employee_id` | uuid | FK → employee (from core/packs) |
| `structure_id` | uuid | FK → salary_structure |
| `effective_from` | date | Start date |
| `effective_to` | date? | End date; null = current |
| `ctc_monthly` | numeric(18,2) | Total Cost to Company per month |
| `pan` | text? | PAN for TDS |
| `aadhaar` | text? | Aadhaar for PF |
| `uan` | text? | Universal Account Number for PF |
| `esi_number` | text? | ESI registration number |
| `pf_account` | text? | PF account number |
| `bank_account` | text | Bank account for salary credit |
| `bank_ifsc` | text | IFSC code |
| `bank_name` | text | Bank name |
| `tds_regime` | enum | `old`, `new`; default `new` |
| `state_code` | text | Two-letter state code for PT |
| `created_at` | timestamptz | |

### 2.4 Pay Run

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `period_year` | int | Fiscal year (e.g. 2026) |
| `period_month` | int | Month (1–12) |
| `status` | enum | `draft`, `confirmed`, `posted`, `locked` |
| `total_employees` | int | Count of employees processed |
| `total_gross` | numeric(18,2) | Sum of gross pay |
| `total_deductions` | numeric(18,2) | Sum of all deductions |
| `total_net` | numeric(18,2) | Sum of net pay |
| `ledger_doc_id` | uuid? | FK → journal_document after posting |
| `created_by` | uuid? | FK → user |
| `confirmed_at` | timestamptz? | |
| `posted_at` | timestamptz? | |
| `created_at` | timestamptz | |

### 2.5 Pay Slip Line

Immutable record of each component's computed value for an employee in a pay run.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `pay_run_id` | uuid | FK → pay_run |
| `tenant_id` | uuid | FK → tenant, RLS |
| `employee_id` | uuid | FK → employee |
| `component_code` | text | Matches salary_component.code |
| `component_name` | text | |
| `component_type` | enum | `earnings`, `deduction`, `employer_contribution` |
| `amount` | numeric(18,2) | Computed amount |
| `is_taxable` | bool | |

### 2.6 TDS Cumulative Tracker

Tracks YTD income and tax paid for TDS computation.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `employee_id` | uuid | FK → employee |
| `fiscal_year` | int | e.g. 2026 |
| `ytd_gross` | numeric(18,2) | Year-to-date gross taxable income |
| `ytd_tax_deducted` | numeric(18,2) | Year-to-date TDS deducted |
| `ytd_pf_emp` | numeric(18,2) | YTD employee PF (80C deduction under old regime) |
| `ytd_hra_exempt` | numeric(18,2) | YTD HRA exemption (old regime) |
| `updated_at` | timestamptz | |

---

## 3. Statutory Calculations

### 3.1 Provident Fund (PF)

- **Employee contribution (PF_EMP):** 12% of (Basic + DA), capped at wage ceiling ₹15,000/month → max ₹1,800
- **Employer contribution (PF_ER):** 12% of (Basic + DA), split as:
  - EPF: 3.67% → PF account
  - EPS: 8.33% → Pension scheme, capped at ₹1,250/month
- **EDLI & Admin charges:** Employer pays 0.5% + 0.5% (included in employer cost)

### 3.2 Employees' State Insurance (ESI)

- Applicable when gross salary ≤ ₹21,000/month
- **Employee:** 0.75% of gross wages
- **Employer:** 3.25% of gross wages

### 3.3 Professional Tax (PT)

State-specific slab rates. Initial implementation covers Karnataka, Maharashtra, Tamil Nadu, Telangana, West Bengal, Delhi. Example slabs:

| State | Monthly Gross | PT/month |
|-------|--------------|----------|
| KA | ≤ ₹15,000 | ₹0 |
| KA | ₹15,001–₹20,000 | ₹200 |
| KA | > ₹20,000 | ₹200 |
| MH | ≤ ₹10,000 | ₹0 |
| MH | ₹10,001–₹25,000 | ₹200 |
| MH | > ₹25,000 | ₹200 |
| TN | ≤ ₹3,500 | ₹0 |
| TN | ₹3,501–₹5,000 | ₹16.66 |
| TN | ₹5,001–₹9,000 | ₹175 |
| TN | ₹9,001–₹12,500 | ₹666.67 |
| TN | > ₹12,500 | ₹1,250 |

### 3.4 TDS on Salary

#### New Regime (default from FY 2024-25)

| Income Slab | Rate |
|-------------|------|
| ₹0 – ₹3,00,000 | Nil |
| ₹3,00,001 – ₹7,00,000 | 5% |
| ₹7,00,001 – ₹10,00,000 | 10% |
| ₹10,00,001 – ₹12,00,000 | 15% |
| ₹12,00,001 – ₹15,00,000 | 20% |
| > ₹15,00,000 | 30% |

Standard deduction: ₹75,000 (FY 2025-26 onwards). Rebate u/s 87A: ₹25,000 if total income ≤ ₹7,00,000.

#### Old Regime

Same slabs as pre-2024 with deductions: Standard deduction ₹50,000, HRA exemption (least of actual HRA, 50%/40% of basic+DA, rent paid − 10% of basic+DA), Section 80C (PF, PPF, ELSS etc. up to ₹1,50,000), Section 80D (health insurance), etc.

TDS is computed cumulatively: projected annual tax ÷ remaining months − YTD tax already deducted.

---

## 4. Pay Run Flow

1. **Create pay run** for period (year, month) → status `draft`
2. **Compute** for each active employee assignment:
   a. Fetch salary structure components
   b. Calculate earnings (basic, HRA, DA, allowances)
   c. Calculate statutory deductions (PF, ESI, PT)
   d. Calculate TDS (cumulative method using YTD tracker)
   e. Compute net pay = gross − deductions
   f. Insert pay_slip_line records
3. **Confirm** pay run → status `confirmed`, locks slip lines
4. **Post to ledger** → creates journal document:
   - Dr Salary Expense (per component)
   - Cr PF Payable, ESI Payable, PT Payable, TDS Payable
   - Cr Bank/Salary Payable (net pay)
   - Dr Employer PF/ESI Expense
   - Cr Employer PF/ESI Payable
5. **Lock** pay run → status `locked`, immutable

---

## 5. Outputs

### 5.1 Form 16 Data

Annual summary per employee for TDS certificate generation:
- Employer details (name, TAN, address)
- Employee details (name, PAN, designation)
- Salary breakdown (gross, allowances, perquisites)
- Deductions under Chapter VI-A (80C, 80D, etc.)
- Tax deducted month-wise
- Total tax deducted and deposited

API: `generate_form16_data(pool, tenant_id, fiscal_year) -> Vec<Form16Record>`

### 5.2 Bank Payment File

NEFT/RTGS batch file for salary disbursement:
- Format: pipe-delimited text file
- Fields: transaction type, debit account, beneficiary name, beneficiary account, IFSC, amount, narration
- One row per employee
- Header/footer with batch totals

API: `generate_bank_payment_file(pool, pay_run_id) -> String`

---

## API Surface

```rust
pub async fn create_salary_structure(pool, tenant_id, input) -> Result<Uuid>;
pub async fn add_salary_component(pool, structure_id, input) -> Result<Uuid>;
pub async fn assign_salary(pool, tenant_id, input) -> Result<Uuid>;
pub async fn create_pay_run(pool, tenant_id, year, month) -> Result<Uuid>;
pub async fn compute_pay_run(pool, pay_run_id) -> Result<()>;
pub async fn confirm_pay_run(pool, pay_run_id) -> Result<()>;
pub async fn post_pay_run_to_ledger(pool, pay_run_id) -> Result<Uuid>;
pub async fn generate_form16_data(pool, tenant_id, fiscal_year) -> Result<Vec<Form16Record>>;
pub async fn generate_bank_payment_file(pool, pay_run_id) -> Result<String>;
pub async fn get_payslip(pool, tenant_id, employee_id, year, month) -> Result<Vec<PaySlipLine>>;
```

---

## Test Plan

### 7.1 Unit Tests (no database)

- `bl4580_pf_employee_contribution_capped`: 12% of basic+DA, capped at ₹1,800
- `bl4580_pf_employer_split`: EPF 3.67% + EPS 8.33% (capped at ₹1,250)
- `bl4580_esi_below_threshold`: no ESI when gross > ₹21,000
- `bl4580_esi_calculation`: 0.75% employee, 3.25% employer on eligible gross
- `bl4580_pt_karnataka_slabs`: correct PT for KA slabs
- `bl4580_pt_maharashtra_slabs`: correct PT for MH slabs
- `bl4580_tds_new_regime_slabs`: correct tax for each slab bracket
- `bl4580_tds_new_regime_rebate`: full rebate when income ≤ ₹7,00,000
- `bl4580_tds_old_regime_standard_deduction`: ₹50,000 deducted from gross
- `bl4580_tds_cumulative_method`: monthly TDS adjusts for YTD variance
- `bl4580_net_pay_calculation`: gross − all deductions = net
- `bl4580_bank_file_format`: pipe-delimited with correct fields
- `bl4580_form16_ytd_aggregation`: sums monthly slips into annual totals

### 7.2 Integration Tests (require DATABASE_URL)

- `bl4580_full_pay_run_computes_all_components`: end-to-end pay run with all statutory deductions
- `bl4580_pay_run_posts_to_ledger`: journal document created with balanced entries
- `bl4580_tenant_isolation_on_payslips`: tenant B cannot see tenant A's pay slips

---

## Coverage Rows

| Row | Description | Test |
|-----|-------------|------|
| BL4580-COV-01 | PF employee contribution capped at ₹1,800 | `bl4580_pf_employee_contribution_capped` |
| BL4580-COV-02 | PF employer split EPF/EPS correctly | `bl4580_pf_employer_split` |
| BL4580-COV-03 | ESI not applied above threshold | `bl4580_esi_below_threshold` |
| BL4580-COV-04 | ESI rates applied correctly | `bl4580_esi_calculation` |
| BL4580-COV-05 | PT computed per state slabs | `bl4580_pt_karnataka_slabs`, `bl4580_pt_maharashtra_slabs` |
| BL4580-COV-06 | TDS new regime slabs correct | `bl4580_tds_new_regime_slabs` |
| BL4580-COV-07 | TDS rebate applied | `bl4580_tds_new_regime_rebate` |
| BL4580-COV-08 | TDS old regime standard deduction | `bl4580_tds_old_regime_standard_deduction` |
| BL4580-COV-09 | TDS cumulative method adjusts monthly | `bl4580_tds_cumulative_method` |
| BL4580-COV-10 | Net pay = gross − deductions | `bl4580_net_pay_calculation` |
| BL4580-COV-11 | Bank file format correct | `bl4580_bank_file_format` |
| BL4580-COV-12 | Form 16 aggregates YTD correctly | `bl4580_form16_ytd_aggregation` |
| BL4580-COV-13 | Full pay run end-to-end | `bl4580_full_pay_run_computes_all_components` |
| BL4580-COV-14 | Ledger posting balanced | `bl4580_pay_run_posts_to_ledger` |
| BL4580-COV-15 | Tenant isolation enforced | `bl4580_tenant_isolation_on_payslips` |

---

## 9. SQL Schema

Complete DDL is embedded in `crates/payroll-in/src/lib.rs` as `PAYROLL_IN_SCHEMA_SQL`. All tables use `IF NOT EXISTS`, include `tenant_id` with RLS, and are idempotent.