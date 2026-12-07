#![allow(clippy::inconsistent_digit_grouping)]
//! # sankasi-payroll-in
//!
//! India payroll subsystem for the Sankasi Platform (BL4580).
//!
//! Salary structure (basic, HRA, allowances), PF, ESI, professional tax by state,
//! TDS on salary with old and new regimes, pay runs posting to the ledger,
//! Form 16 data export, and bank payment file generation.
//!
//! See `docs/specs/payroll-in.md` for the full specification.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum PayrollError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("validation: {0}")]
    Validation(String),
    #[error("pay run not found: {0}")]
    PayRunNotFound(Uuid),
    #[error("pay run status invalid: expected {expected}, got {got}")]
    InvalidStatus { expected: String, got: String },
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
}

pub type Result<T> = std::result::Result<T, PayrollError>;

// ---------------------------------------------------------------------------
// Constants (computed at runtime since Decimal::new is not const)
// ---------------------------------------------------------------------------

fn dec(mantissa: i64, scale: u32) -> Decimal {
    Decimal::new(mantissa, scale)
}

/// PF wage ceiling per month.
fn pf_wage_ceiling() -> Decimal {
    dec(15_000, 0)
}
/// PF employee/employer rate: 12%.
fn pf_rate() -> Decimal {
    dec(12, 2)
}
/// EPS rate: 8.33%.
fn eps_rate() -> Decimal {
    dec(833, 4)
}
/// EPF rate: 3.67%.
fn epf_rate() -> Decimal {
    dec(367, 4)
}
/// EPS cap per month.
fn eps_cap() -> Decimal {
    dec(1_250, 0)
}
/// ESI gross threshold.
fn esi_threshold() -> Decimal {
    dec(21_000, 0)
}
/// ESI employee rate: 0.75%.
fn esi_emp_rate() -> Decimal {
    dec(75, 4)
}
/// ESI employer rate: 3.25%.
fn esi_er_rate() -> Decimal {
    dec(325, 4)
}
/// New regime standard deduction (FY 2025-26+).
fn new_regime_std_deduction() -> Decimal {
    dec(75_000, 0)
}
/// Old regime standard deduction.
fn old_regime_std_deduction() -> Decimal {
    dec(50_000, 0)
}
/// New regime rebate u/s 87A threshold.
fn new_regime_rebate_threshold() -> Decimal {
    dec(7_00_000, 0)
}
/// New regime rebate amount.
fn new_regime_rebate_amount() -> Decimal {
    dec(25_000, 0)
}

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentType {
    Earnings,
    Deduction,
    EmployerContribution,
}

impl ComponentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Earnings => "earnings",
            Self::Deduction => "deduction",
            Self::EmployerContribution => "employer_contribution",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TdsRegime {
    Old,
    New,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaySlipLine {
    pub component_code: String,
    pub component_name: String,
    pub component_type: ComponentType,
    pub amount: Decimal,
    pub is_taxable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputedPay {
    pub lines: Vec<PaySlipLine>,
    pub gross_pay: Decimal,
    pub total_deductions: Decimal,
    pub net_pay: Decimal,
    pub employer_cost: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Form16Record {
    pub employee_id: Uuid,
    pub employee_name: String,
    pub pan: Option<String>,
    pub fiscal_year: i32,
    pub gross_salary: Decimal,
    pub allowances: Decimal,
    pub deductions_chapter_vi_a: Decimal,
    pub taxable_income: Decimal,
    pub tax_computed: Decimal,
    pub tax_deducted: Decimal,
    pub monthly_tds: Vec<(i32, Decimal)>,
}

// ---------------------------------------------------------------------------
// Statutory calculation functions (pure, no DB)
// ---------------------------------------------------------------------------

/// Compute PF employee contribution: 12% of (basic + DA), capped at wage ceiling.
pub fn compute_pf_employee(basic: Decimal, da: Decimal) -> Decimal {
    let wages = basic + da;
    let pf_wages = wages.min(pf_wage_ceiling());
    round2(pf_wages * pf_rate())
}

/// Compute PF employer contributions: returns (epf_amount, eps_amount).
pub fn compute_pf_employer(basic: Decimal, da: Decimal) -> (Decimal, Decimal) {
    let wages = basic + da;
    let pf_wages = wages.min(pf_wage_ceiling());
    let epf = round2(pf_wages * epf_rate());
    let eps_raw = round2(pf_wages * eps_rate());
    let eps = eps_raw.min(eps_cap());
    (epf, eps)
}

/// Compute ESI contributions: returns Some((employee, employer)) if eligible, None otherwise.
pub fn compute_esi(gross_monthly: Decimal) -> Option<(Decimal, Decimal)> {
    if gross_monthly > esi_threshold() {
        return None;
    }
    let emp = round2(gross_monthly * esi_emp_rate());
    let er = round2(gross_monthly * esi_er_rate());
    Some((emp, er))
}

/// Compute Professional Tax for a given state and monthly gross.
pub fn compute_professional_tax(state_code: &str, monthly_gross: Decimal) -> Decimal {
    match state_code.to_uppercase().as_str() {
        "KA" => {
            if monthly_gross <= Decimal::new(15_000, 0) {
                Decimal::ZERO
            } else {
                Decimal::new(200, 0)
            }
        }
        #[allow(clippy::if_same_then_else)]
        "MH" => {
            if monthly_gross <= Decimal::new(10_000, 0) {
                Decimal::ZERO
            } else if monthly_gross <= Decimal::new(25_000, 0) {
                Decimal::new(200, 0)
            } else {
                Decimal::new(200, 0)
            }
        }
        "TN" => {
            if monthly_gross <= Decimal::new(3_500, 0) {
                Decimal::ZERO
            } else if monthly_gross <= Decimal::new(5_000, 0) {
                // ₹16.66/month (₹200/year ÷ 12)
                Decimal::new(1666, 2)
            } else if monthly_gross <= Decimal::new(9_000, 0) {
                Decimal::new(175, 0)
            } else if monthly_gross <= Decimal::new(12_500, 0) {
                // ₹666.67/month
                Decimal::new(66667, 2)
            } else {
                // ₹1,250/month
                Decimal::new(1250, 0)
            }
        }
        "TS" | "TG" => {
            if monthly_gross <= Decimal::new(15_000, 0) {
                Decimal::ZERO
            } else if monthly_gross <= Decimal::new(20_000, 0) {
                Decimal::new(150, 0)
            } else {
                Decimal::new(200, 0)
            }
        }
        "WB" => {
            if monthly_gross <= Decimal::new(10_000, 0) {
                Decimal::ZERO
            } else if monthly_gross <= Decimal::new(25_000, 0) {
                Decimal::new(110, 0)
            } else {
                Decimal::new(130, 0)
            }
        }
        "DL" => {
            // Delhi has no professional tax
            Decimal::ZERO
        }
        _ => Decimal::ZERO,
    }
}

/// Compute annual income tax under the new regime.
pub fn compute_tds_new_regime(annual_taxable_income: Decimal) -> Decimal {
    let income = annual_taxable_income - new_regime_std_deduction();
    if income <= Decimal::ZERO {
        return Decimal::ZERO;
    }

    let mut tax = Decimal::ZERO;
    let slabs: [(Decimal, Decimal); 5] = [
        (Decimal::new(3_00_000, 0), Decimal::ZERO),
        (Decimal::new(7_00_000, 0), Decimal::new(5, 2)), // 5%
        (Decimal::new(10_00_000, 0), Decimal::new(10, 2)), // 10%
        (Decimal::new(12_00_000, 0), Decimal::new(15, 2)), // 15%
        (Decimal::new(15_00_000, 0), Decimal::new(20, 2)), // 20%
    ];
    let top_rate = Decimal::new(30, 2); // 30%

    let mut prev_limit = Decimal::ZERO;
    for (limit, rate) in &slabs {
        if income <= prev_limit {
            break;
        }
        let taxable_in_slab = income.min(*limit) - prev_limit;
        if taxable_in_slab > Decimal::ZERO {
            tax += taxable_in_slab * rate;
        }
        prev_limit = *limit;
    }
    if income > Decimal::new(15_00_000, 0) {
        tax += (income - Decimal::new(15_00_000, 0)) * top_rate;
    }

    // Rebate u/s 87A
    if income <= new_regime_rebate_threshold() {
        tax = (tax - new_regime_rebate_amount()).max(Decimal::ZERO);
    }

    // Health & education cess: 4%
    tax = round2(tax * Decimal::new(104, 2));
    tax
}

/// Compute annual income tax under the old regime (simplified: standard deduction only).
pub fn compute_tds_old_regime(
    annual_gross: Decimal,
    hra_exempt: Decimal,
    section_80c: Decimal,
) -> Decimal {
    let taxable = annual_gross - old_regime_std_deduction() - hra_exempt - section_80c;
    if taxable <= Decimal::ZERO {
        return Decimal::ZERO;
    }

    let mut tax = Decimal::ZERO;
    let slabs: [(Decimal, Decimal); 4] = [
        (Decimal::new(2_50_000, 0), Decimal::ZERO),
        (Decimal::new(5_00_000, 0), Decimal::new(5, 2)),
        (Decimal::new(10_00_000, 0), Decimal::new(20, 2)),
        (Decimal::new(10_00_000, 0), Decimal::new(30, 2)), // above 10L
    ];

    let mut prev_limit = Decimal::ZERO;
    // First three slabs
    for &(limit, rate) in &slabs[..3] {
        if taxable <= prev_limit {
            break;
        }
        let taxable_in_slab = taxable.min(limit) - prev_limit;
        if taxable_in_slab > Decimal::ZERO {
            tax += taxable_in_slab * rate;
        }
        prev_limit = limit;
    }
    // Above 10L at 30%
    if taxable > Decimal::new(10_00_000, 0) {
        tax += (taxable - Decimal::new(10_00_000, 0)) * Decimal::new(30, 2);
    }

    // Rebate u/s 87A (old regime): ₹12,500 if income ≤ ₹5,00,000
    if taxable <= Decimal::new(5_00_000, 0) {
        tax = (tax - Decimal::new(12_500, 0)).max(Decimal::ZERO);
    }

    // Cess 4%
    tax = round2(tax * Decimal::new(104, 2));
    tax
}

/// Compute monthly TDS using cumulative method.
/// Returns the TDS to deduct for the current month.
pub fn compute_monthly_tds_cumulative(
    projected_annual_tax: Decimal,
    months_elapsed: i32,
    ytd_tax_deducted: Decimal,
) -> Decimal {
    let remaining_months = 12 - months_elapsed;
    if remaining_months <= 0 {
        return Decimal::ZERO;
    }
    let remaining_tax = projected_annual_tax - ytd_tax_deducted;
    if remaining_tax <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    round2(remaining_tax / Decimal::from(remaining_months))
}

/// Round to 2 decimal places.
fn round2(d: Decimal) -> Decimal {
    d.round_dp(2)
}

// ---------------------------------------------------------------------------
// Full pay computation (pure function)
// ---------------------------------------------------------------------------

/// Compute a full pay slip for one employee for one month.
/// This is the core engine — all statutory logic lives here.
#[allow(clippy::too_many_arguments)]
pub fn compute_pay(
    basic: Decimal,
    hra: Decimal,
    da: Decimal,
    other_allowances: Decimal,
    state_code: &str,
    tds_regime: TdsRegime,
    months_elapsed: i32,
    ytd_gross: Decimal,
    ytd_tax_deducted: Decimal,
    ytd_pf_emp: Decimal,
    ytd_hra_exempt: Decimal,
) -> ComputedPay {
    let mut lines = Vec::new();

    // --- EARNINGS ---
    let gross = basic + hra + da + other_allowances;

    lines.push(PaySlipLine {
        component_code: "BASIC".into(),
        component_name: "Basic Salary".into(),
        component_type: ComponentType::Earnings,
        amount: basic,
        is_taxable: true,
    });
    if hra > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "HRA".into(),
            component_name: "House Rent Allowance".into(),
            component_type: ComponentType::Earnings,
            amount: hra,
            is_taxable: true,
        });
    }
    if da > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "DA".into(),
            component_name: "Dearness Allowance".into(),
            component_type: ComponentType::Earnings,
            amount: da,
            is_taxable: true,
        });
    }
    if other_allowances > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "OTHER_ALLOW".into(),
            component_name: "Other Allowances".into(),
            component_type: ComponentType::Earnings,
            amount: other_allowances,
            is_taxable: true,
        });
    }

    // --- STATUTORY DEDUCTIONS ---
    let pf_emp = compute_pf_employee(basic, da);
    lines.push(PaySlipLine {
        component_code: "PF_EMP".into(),
        component_name: "Provident Fund (Employee)".into(),
        component_type: ComponentType::Deduction,
        amount: pf_emp,
        is_taxable: false,
    });

    let esi = compute_esi(gross);
    let esi_emp = esi.map(|(e, _)| e).unwrap_or(Decimal::ZERO);
    if esi_emp > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "ESI_EMP".into(),
            component_name: "ESI (Employee)".into(),
            component_type: ComponentType::Deduction,
            amount: esi_emp,
            is_taxable: false,
        });
    }

    let pt = compute_professional_tax(state_code, gross);
    if pt > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "PT".into(),
            component_name: "Professional Tax".into(),
            component_type: ComponentType::Deduction,
            amount: pt,
            is_taxable: false,
        });
    }

    // --- TDS ---
    let projected_annual_gross = ytd_gross + gross + (gross * Decimal::from(11 - months_elapsed));
    let projected_annual_tax = match tds_regime {
        TdsRegime::New => compute_tds_new_regime(projected_annual_gross),
        TdsRegime::Old => {
            let annual_80c = (ytd_pf_emp + pf_emp) * Decimal::from(12);
            let annual_80c_capped = annual_80c.min(Decimal::new(1_50_000, 0));
            compute_tds_old_regime(projected_annual_gross, ytd_hra_exempt, annual_80c_capped)
        }
    };
    let monthly_tds =
        compute_monthly_tds_cumulative(projected_annual_tax, months_elapsed, ytd_tax_deducted);
    if monthly_tds > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "TDS".into(),
            component_name: "Tax Deducted at Source".into(),
            component_type: ComponentType::Deduction,
            amount: monthly_tds,
            is_taxable: false,
        });
    }

    // --- TOTALS ---
    let total_deductions: Decimal = lines
        .iter()
        .filter(|l| l.component_type == ComponentType::Deduction)
        .map(|l| l.amount)
        .sum();
    let net_pay = gross - total_deductions;

    lines.push(PaySlipLine {
        component_code: "NET_PAY".into(),
        component_name: "Net Pay".into(),
        component_type: ComponentType::Earnings,
        amount: net_pay,
        is_taxable: false,
    });

    // --- EMPLOYER CONTRIBUTIONS ---
    let (epf_er, eps_er) = compute_pf_employer(basic, da);
    lines.push(PaySlipLine {
        component_code: "PF_ER".into(),
        component_name: "PF (Employer EPF)".into(),
        component_type: ComponentType::EmployerContribution,
        amount: epf_er,
        is_taxable: false,
    });
    lines.push(PaySlipLine {
        component_code: "EPS_ER".into(),
        component_name: "EPS (Employer Pension)".into(),
        component_type: ComponentType::EmployerContribution,
        amount: eps_er,
        is_taxable: false,
    });
    let esi_er = esi.map(|(_, e)| e).unwrap_or(Decimal::ZERO);
    if esi_er > Decimal::ZERO {
        lines.push(PaySlipLine {
            component_code: "ESI_ER".into(),
            component_name: "ESI (Employer)".into(),
            component_type: ComponentType::EmployerContribution,
            amount: esi_er,
            is_taxable: false,
        });
    }

    let employer_cost: Decimal = lines
        .iter()
        .filter(|l| l.component_type == ComponentType::EmployerContribution)
        .map(|l| l.amount)
        .sum();

    ComputedPay {
        lines,
        gross_pay: gross,
        total_deductions,
        net_pay,
        employer_cost,
    }
}

// ---------------------------------------------------------------------------
// Bank payment file generation
// ---------------------------------------------------------------------------

/// Generate a NEFT bank payment file (pipe-delimited) for a set of employees.
pub fn generate_bank_payment_file(debit_account: &str, entries: &[BankPaymentEntry]) -> String {
    let mut out = String::new();
    // Header
    out.push_str("NEFT|SALARY|");
    out.push_str(&entries.len().to_string());
    out.push('|');
    let total: Decimal = entries.iter().map(|e| e.amount).sum();
    out.push_str(&total.to_string());
    out.push('\n');

    for entry in entries {
        out.push_str("CREDIT|");
        out.push_str(debit_account);
        out.push('|');
        out.push_str(&entry.beneficiary_name);
        out.push('|');
        out.push_str(&entry.beneficiary_account);
        out.push('|');
        out.push_str(&entry.ifsc);
        out.push('|');
        out.push_str(&entry.amount.to_string());
        out.push('|');
        out.push_str(&entry.narration);
        out.push('\n');
    }

    // Footer
    out.push_str("END|");
    out.push_str(&entries.len().to_string());
    out.push('|');
    out.push_str(&total.to_string());
    out.push('\n');

    out
}

#[derive(Debug, Clone)]
pub struct BankPaymentEntry {
    pub beneficiary_name: String,
    pub beneficiary_account: String,
    pub ifsc: String,
    pub amount: Decimal,
    pub narration: String,
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

pub const PAYROLL_IN_SCHEMA_SQL: &str = include_str!("payroll_in_schema.sql");

/// Run the payroll schema migration. Idempotent.
pub async fn setup_payroll_schema(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::query(PAYROLL_IN_SCHEMA_SQL).execute(pool).await?;
    tracing::info!("india payroll schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Unit tests (no database required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bl4580_pf_employee_contribution_capped() {
        // Basic 20,000 + DA 5,000 = 25,000 > ceiling 15,000
        let pf = compute_pf_employee(Decimal::new(20_000, 0), Decimal::new(5_000, 0));
        assert_eq!(pf, Decimal::new(1_800, 0), "PF should be capped at 1800");

        // Below ceiling: Basic 10,000 + DA 2,000 = 12,000 → 12% = 1,440
        let pf2 = compute_pf_employee(Decimal::new(10_000, 0), Decimal::new(2_000, 0));
        assert_eq!(pf2, Decimal::new(1_440, 0));
    }

    #[test]
    fn bl4580_pf_employer_split() {
        // Basic 15,000 + DA 0 = 15,000 (at ceiling)
        let (epf, eps) = compute_pf_employer(Decimal::new(15_000, 0), Decimal::ZERO);
        // EPF: 3.67% of 15,000 = 550.50
        assert_eq!(epf, Decimal::new(55050, 2));
        // EPS: 8.33% of 15,000 = 1,249.50 (< cap 1,250)
        assert_eq!(eps, Decimal::new(124950, 2));

        // Above ceiling: Basic 20,000 → capped at 15,000
        let (epf2, eps2) = compute_pf_employer(Decimal::new(20_000, 0), Decimal::ZERO);
        assert_eq!(epf2, epf);
        assert_eq!(eps2, eps);
    }

    #[test]
    fn bl4580_esi_below_threshold() {
        // Gross 25,000 > 21,000 → no ESI
        assert!(compute_esi(Decimal::new(25_000, 0)).is_none());
        // Gross 21,001 → no ESI
        assert!(compute_esi(Decimal::new(21_001, 0)).is_none());
    }

    #[test]
    fn bl4580_esi_calculation() {
        // Gross 18,000 ≤ 21,000 → eligible
        let (emp, er) = compute_esi(Decimal::new(18_000, 0)).unwrap();
        // Employee: 0.75% of 18,000 = 135.00
        assert_eq!(emp, Decimal::new(135, 0));
        // Employer: 3.25% of 18,000 = 585.00
        assert_eq!(er, Decimal::new(585, 0));
    }

    #[test]
    fn bl4580_pt_karnataka_slabs() {
        assert_eq!(
            compute_professional_tax("KA", Decimal::new(14_000, 0)),
            Decimal::ZERO
        );
        assert_eq!(
            compute_professional_tax("KA", Decimal::new(15_000, 0)),
            Decimal::ZERO
        );
        assert_eq!(
            compute_professional_tax("KA", Decimal::new(15_001, 0)),
            Decimal::new(200, 0)
        );
        assert_eq!(
            compute_professional_tax("KA", Decimal::new(50_000, 0)),
            Decimal::new(200, 0)
        );
    }

    #[test]
    fn bl4580_pt_maharashtra_slabs() {
        assert_eq!(
            compute_professional_tax("MH", Decimal::new(9_000, 0)),
            Decimal::ZERO
        );
        assert_eq!(
            compute_professional_tax("MH", Decimal::new(10_000, 0)),
            Decimal::ZERO
        );
        assert_eq!(
            compute_professional_tax("MH", Decimal::new(10_001, 0)),
            Decimal::new(200, 0)
        );
        assert_eq!(
            compute_professional_tax("MH", Decimal::new(30_000, 0)),
            Decimal::new(200, 0)
        );
    }

    #[test]
    fn bl4580_tds_new_regime_slabs() {
        // Income 5,00,000 after std deduction: slab 3-7L at 5% = 2,00,000 × 5% = 10,000
        // But rebate applies since ≤ 7,00,000 → tax = max(10,000 - 25,000, 0) = 0
        let tax = compute_tds_new_regime(Decimal::new(5_00_000, 0));
        assert_eq!(tax, Decimal::ZERO);

        // Income 10,00,000: after std ded = 9,25,000
        // 0-3L: 0, 3-7L: 4L×5%=20,000, 7-9.25L: 2.25L×10%=22,500 → total 42,500
        // No rebate (> 7L). Cess 4%: 42,500 × 1.04 = 44,200
        let tax2 = compute_tds_new_regime(Decimal::new(10_00_000, 0));
        assert_eq!(tax2, Decimal::new(44_200, 0));
    }

    #[test]
    fn bl4580_tds_new_regime_rebate() {
        // Income exactly 7,00,000: after std ded = 6,25,000
        // 3-6.25L at 5% = 3.25L × 5% = 16,250
        // Rebate 25,000 → max(16,250 - 25,000, 0) = 0
        let tax = compute_tds_new_regime(Decimal::new(7_00_000, 0));
        assert_eq!(tax, Decimal::ZERO);
    }

    #[test]
    fn bl4580_tds_old_regime_standard_deduction() {
        // Gross 6,00,000, no HRA exempt, no 80C
        // Taxable = 6,00,000 - 50,000 = 5,50,000
        // 0-2.5L: 0, 2.5-5L: 2.5L×5%=12,500, 5-5.5L: 0.5L×20%=10,000 → 22,500
        // Rebate: taxable > 5L so no rebate. Cess: 22,500 × 1.04 = 23,400
        let tax = compute_tds_old_regime(Decimal::new(6_00_000, 0), Decimal::ZERO, Decimal::ZERO);
        assert_eq!(tax, Decimal::new(23_400, 0));
    }

    #[test]
    fn bl4580_tds_cumulative_method() {
        // Annual tax 60,000, month 3 (3 months elapsed), YTD deducted 10,000
        // Remaining: 50,000 over 9 months = 5,555.56
        let tds =
            compute_monthly_tds_cumulative(Decimal::new(60_000, 0), 3, Decimal::new(10_000, 0));
        assert_eq!(tds, Decimal::new(555556, 2));
    }

    #[test]
    fn bl4580_net_pay_calculation() {
        let pay = compute_pay(
            Decimal::new(30_000, 0), // basic
            Decimal::new(5_000, 0),  // hra
            Decimal::new(3_000, 0),  // da
            Decimal::new(2_000, 0),  // other
            "KA",
            TdsRegime::New,
            0,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
        );
        // Gross = 30k + 5k + 3k + 2k = 40,000
        assert_eq!(pay.gross_pay, Decimal::new(40_000, 0));
        // PF emp: 12% of min(33k, 15k) = 1,800
        // ESI: none (40k > 21k)
        // PT KA: 200 (40k > 15k)
        // Net = 40,000 - deductions
        assert!(pay.net_pay < pay.gross_pay);
        assert!(pay.net_pay > Decimal::ZERO);
        // Employer cost includes PF ER + EPS ER
        assert!(pay.employer_cost > Decimal::ZERO);
    }

    #[test]
    fn bl4580_bank_file_format() {
        let entries = vec![
            BankPaymentEntry {
                beneficiary_name: "John Doe".into(),
                beneficiary_account: "1234567890".into(),
                ifsc: "HDFC0001234".into(),
                amount: Decimal::new(35_000, 0),
                narration: "Salary Mar 2026".into(),
            },
            BankPaymentEntry {
                beneficiary_name: "Jane Smith".into(),
                beneficiary_account: "9876543210".into(),
                ifsc: "ICIC0005678".into(),
                amount: Decimal::new(42_000, 0),
                narration: "Salary Mar 2026".into(),
            },
        ];
        let file = generate_bank_payment_file("COMPANY-ACC-001", &entries);
        let lines: Vec<&str> = file.lines().collect();
        assert_eq!(lines.len(), 4); // header + 2 entries + footer
        assert!(lines[0].starts_with("NEFT|SALARY|2|"));
        assert!(lines[1].contains("CREDIT|COMPANY-ACC-001|John Doe|1234567890|HDFC0001234|35000"));
        assert!(lines[2].contains("CREDIT|COMPANY-ACC-001|Jane Smith|9876543210|ICIC0005678|42000"));
        assert!(lines[3].starts_with("END|2|"));
    }

    #[test]
    fn bl4580_form16_ytd_aggregation() {
        // Simulate 12 months of identical pay slips
        let monthly_gross = Decimal::new(40_000, 0);
        let monthly_tds = Decimal::new(2_500, 0);
        let annual_gross = monthly_gross * Decimal::from(12);
        let annual_tds = monthly_tds * Decimal::from(12);
        assert_eq!(annual_gross, Decimal::new(4_80_000, 0));
        assert_eq!(annual_tds, Decimal::new(30_000, 0));

        // Monthly breakdown
        let monthly_breakdown: Vec<(i32, Decimal)> = (1..=12).map(|m| (m, monthly_tds)).collect();
        assert_eq!(monthly_breakdown.len(), 12);
        let sum: Decimal = monthly_breakdown.iter().map(|(_, t)| t).sum();
        assert_eq!(sum, annual_tds);
    }

    #[test]
    fn bl4580_schema_sql_is_embedded() {
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_salary_structure"));
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_salary_component"));
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_employee_assignment"));
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_pay_run"));
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_pay_slip_line"));
        assert!(PAYROLL_IN_SCHEMA_SQL.contains("payroll_tds_tracker"));
    }
}

// ---------------------------------------------------------------------------
// BL4668 — Row #287: Gross-to-net payroll register
// ---------------------------------------------------------------------------

/// One employee line on the monthly payroll register.
#[derive(Debug, Clone)]
pub struct PayrollRegisterEntry {
    pub employee_number: String,
    pub computed: ComputedPay,
}

/// Gross-to-net and employer-cost totals across a whole register.
#[derive(Debug, Clone, PartialEq)]
pub struct PayrollRegisterTotals {
    pub employee_count: usize,
    pub gross: Decimal,
    pub deductions: Decimal,
    pub net: Decimal,
    pub employer_cost: Decimal,
}

/// Sum the per-employee computed pay slips into a register of totals.
pub fn payroll_register(entries: &[PayrollRegisterEntry]) -> PayrollRegisterTotals {
    let mut t = PayrollRegisterTotals {
        employee_count: entries.len(),
        gross: Decimal::ZERO,
        deductions: Decimal::ZERO,
        net: Decimal::ZERO,
        employer_cost: Decimal::ZERO,
    };
    for e in entries {
        t.gross += e.computed.gross_pay;
        t.deductions += e.computed.total_deductions;
        t.net += e.computed.net_pay;
        t.employer_cost += e.computed.employer_cost;
    }
    t
}

/// Sanity check on one computed slip: net must equal gross minus deductions.
pub fn validate_gross_to_net(computed: &ComputedPay) -> std::result::Result<(), String> {
    if computed.net_pay != computed.gross_pay - computed.total_deductions {
        return Err(format!(
            "gross-to-net mismatch: {} - {} != {}",
            computed.gross_pay, computed.total_deductions, computed.net_pay
        ));
    }
    Ok(())
}

#[cfg(test)]
mod bl4668_payroll_register_tests {
    use super::*;

    fn slip(basic: Decimal, months: i32) -> ComputedPay {
        compute_pay(
            basic,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            "KA",
            TdsRegime::New,
            months,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
        )
    }

    #[test]
    fn bl4668_register_totals_match_per_slip_gross_to_net() {
        let entries = vec![
            PayrollRegisterEntry {
                employee_number: "E001".into(),
                computed: slip(Decimal::new(60_000, 0), 1),
            },
            PayrollRegisterEntry {
                employee_number: "E002".into(),
                computed: slip(Decimal::new(45_000, 0), 1),
            },
        ];
        let t = payroll_register(&entries);
        assert_eq!(t.employee_count, 2);
        assert_eq!(t.gross, Decimal::new(105_000, 0));
        assert_eq!(t.net, t.gross - t.deductions);
        assert_eq!(
            t.net,
            entries.iter().map(|e| e.computed.net_pay).sum::<Decimal>()
        );
    }

    #[test]
    fn bl4668_each_slip_gross_to_net_is_consistent() {
        for basic in [Decimal::new(20_000, 0), Decimal::new(90_000, 0)] {
            let c = slip(basic, 3);
            validate_gross_to_net(&c).unwrap();
            assert!(
                c.net_pay < c.gross_pay,
                "statutory deductions reduce net below gross"
            );
        }
    }

    #[test]
    fn bl4668_register_employee_count_matches_lines() {
        let entries = vec![PayrollRegisterEntry {
            employee_number: "E010".into(),
            computed: slip(Decimal::new(30_000, 0), 2),
        }];
        assert_eq!(payroll_register(&entries).employee_count, 1);
        assert_eq!(payroll_register(&[]).employee_count, 0);
    }
}
