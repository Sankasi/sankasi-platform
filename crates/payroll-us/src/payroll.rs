//! BL4579: Pay stub calculation — gross-to-net with deductions and withholding.

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::federal_tables::compute_federal_withholding;
use crate::fica::{compute_medicare, compute_social_security};
use crate::model::{Deduction, DeductionBreakdown, EmployeePay, PayStub, TaxTreatment};
use crate::state_tables::compute_state_withholding;

/// Errors during pay stub calculation.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PayrollError {
    #[error("gross pay must be non-negative")]
    NegativeGrossPay,
    #[error("deduction amount must be non-negative: {0}")]
    NegativeDeduction(String),
}

/// Calculate a single pay stub from employee data and deductions.
///
/// Order of operations:
/// 1. Sum pre-tax deductions → subtract from gross to get taxable wages
/// 2. Compute federal income tax on taxable wages
/// 3. Compute FICA (Social Security + Medicare) on gross pay
/// 4. Compute state income tax on taxable wages
/// 5. Sum post-tax deductions
/// 6. Net pay = gross - pre_tax - federal - ss - medicare - state - post_tax
pub fn calculate_pay_stub(
    employee: &EmployeePay,
    deductions: &[Deduction],
) -> Result<PayStub, PayrollError> {
    if employee.gross_pay < Decimal::ZERO {
        return Err(PayrollError::NegativeGrossPay);
    }

    for d in deductions {
        if d.amount < Decimal::ZERO {
            return Err(PayrollError::NegativeDeduction(d.name.clone()));
        }
    }

    // Separate pre-tax and post-tax deductions
    let mut pre_tax_total = Decimal::ZERO;
    let mut post_tax_total = Decimal::ZERO;
    let mut breakdowns = Vec::new();

    for d in deductions {
        match d.tax_treatment {
            TaxTreatment::PreTax => {
                pre_tax_total += d.amount;
            }
            TaxTreatment::PostTax | TaxTreatment::Roth => {
                post_tax_total += d.amount;
            }
        }
        breakdowns.push(DeductionBreakdown {
            name: d.name.clone(),
            amount: d.amount,
            tax_treatment: d.tax_treatment.clone(),
        });
    }

    // Taxable wages = gross - pre-tax deductions
    let taxable_wages = employee.gross_pay - pre_tax_total;

    // Federal income tax
    let federal_tax = compute_federal_withholding(
        taxable_wages,
        &employee.filing_status,
        &employee.pay_frequency,
        employee.additional_withholding,
    );

    // FICA
    let ss_tax = compute_social_security(employee.gross_pay, employee.ytd_gross);
    let medicare_tax = compute_medicare(
        employee.gross_pay,
        employee.ytd_gross,
        &employee.filing_status,
    );

    // State income tax
    let state_tax = compute_state_withholding(
        taxable_wages,
        &employee.state_code,
        &employee.filing_status,
        &employee.pay_frequency,
    );

    // Net pay
    let net_pay = employee.gross_pay
        - pre_tax_total
        - federal_tax
        - ss_tax
        - medicare_tax
        - state_tax
        - post_tax_total;

    Ok(PayStub {
        id: Uuid::new_v4(),
        employee_id: employee.employee_id,
        tenant_id: employee.tenant_id,
        pay_period_start: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
        pay_period_end: chrono::NaiveDate::from_ymd_opt(2024, 1, 14).unwrap(),
        pay_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
        gross_pay: employee.gross_pay,
        pre_tax_deductions: pre_tax_total,
        taxable_wages,
        federal_income_tax: federal_tax,
        social_security_tax: ss_tax,
        medicare_tax,
        state_income_tax: state_tax,
        post_tax_deductions: post_tax_total,
        net_pay,
        ytd_gross: employee.ytd_gross + employee.gross_pay,
        ytd_federal_tax: employee.ytd_federal_tax + federal_tax,
        ytd_ss_tax: employee.ytd_social_security + ss_tax,
        ytd_medicare: employee.ytd_medicare + medicare_tax,
        ytd_state_tax: state_tax, // caller should accumulate YTD state
        ytd_net: net_pay,         // caller should accumulate YTD net
        deductions: breakdowns,
    })
}
