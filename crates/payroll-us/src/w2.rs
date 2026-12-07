//! BL4579: W-2 data generation from aggregated pay stubs.

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::model::{EmployerInfo, PayStub, W2Data};

/// Generate W-2 data for an employee by aggregating pay stub YTD values.
///
/// Box 1 (Wages): sum of gross_pay across all stubs
/// Box 2 (Federal tax withheld): sum of federal_income_tax
/// Box 3 (SS wages): sum of gross_pay (capped at wage base by caller)
/// Box 4 (SS tax withheld): sum of social_security_tax
/// Box 5 (Medicare wages): sum of gross_pay
/// Box 6 (Medicare tax withheld): sum of medicare_tax
/// Box 16 (State wages): sum of gross_pay
/// Box 17 (State tax): sum of state_income_tax
pub fn generate_w2(
    employee_id: Uuid,
    tenant_id: Uuid,
    tax_year: i32,
    pay_stubs: &[PayStub],
    employer: &EmployerInfo,
) -> W2Data {
    let mut wages = Decimal::ZERO;
    let mut federal_tax = Decimal::ZERO;
    let mut ss_wages = Decimal::ZERO;
    let mut ss_tax = Decimal::ZERO;
    let mut medicare_wages = Decimal::ZERO;
    let mut medicare_tax = Decimal::ZERO;
    let mut state_wages = Decimal::ZERO;
    let mut state_tax = Decimal::ZERO;

    for stub in pay_stubs {
        wages += stub.gross_pay;
        federal_tax += stub.federal_income_tax;
        ss_wages += stub.gross_pay;
        ss_tax += stub.social_security_tax;
        medicare_wages += stub.gross_pay;
        medicare_tax += stub.medicare_tax;
        state_wages += stub.gross_pay;
        state_tax += stub.state_income_tax;
    }

    W2Data {
        employee_id,
        tenant_id,
        tax_year,
        wages_tips_compensation: wages,
        federal_income_tax_withheld: federal_tax,
        social_security_wages: ss_wages,
        social_security_tax_withheld: ss_tax,
        medicare_wages_tips: medicare_wages,
        medicare_tax_withheld: medicare_tax,
        state_wages,
        state_income_tax: state_tax,
        employer_ein: employer.ein.clone(),
        employer_name: employer.name.clone(),
        employer_address: employer.address.clone(),
    }
}
