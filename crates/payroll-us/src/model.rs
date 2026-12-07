//! BL4579: US payroll data models.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Federal filing status for W-4 withholding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilingStatus {
    Single,
    MarriedFilingJointly,
    HeadOfHousehold,
}

/// Pay period frequency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PayFrequency {
    Weekly,
    BiWeekly,
    SemiMonthly,
    Monthly,
}

impl PayFrequency {
    /// Number of pay periods per year.
    pub fn periods_per_year(&self) -> u32 {
        match self {
            PayFrequency::Weekly => 52,
            PayFrequency::BiWeekly => 26,
            PayFrequency::SemiMonthly => 24,
            PayFrequency::Monthly => 12,
        }
    }
}

/// Tax treatment of a deduction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaxTreatment {
    PreTax,
    PostTax,
    Roth,
}

/// Type of deduction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeductionType {
    Voluntary,
    Involuntary,
    Benefit,
}

/// A payroll deduction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deduction {
    pub id: Uuid,
    pub name: String,
    pub amount: Decimal,
    pub tax_treatment: TaxTreatment,
    pub deduction_type: DeductionType,
}

/// Employee pay record for a single pay period calculation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmployeePay {
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    /// Last 4 digits only; full SSN encrypted at rest.
    pub ssn_last_four: String,
    pub filing_status: FilingStatus,
    pub allowances: u32,
    pub w4_step2_multiple_jobs: bool,
    pub additional_withholding: Decimal,
    pub state_code: String,
    pub state_filing_status: Option<String>,
    pub gross_pay: Decimal,
    pub pay_frequency: PayFrequency,
    pub ytd_gross: Decimal,
    pub ytd_federal_tax: Decimal,
    pub ytd_social_security: Decimal,
    pub ytd_medicare: Decimal,
}

/// Breakdown of a single deduction on a pay stub.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeductionBreakdown {
    pub name: String,
    pub amount: Decimal,
    pub tax_treatment: TaxTreatment,
}

/// A computed pay stub.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayStub {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    pub pay_period_start: NaiveDate,
    pub pay_period_end: NaiveDate,
    pub pay_date: NaiveDate,
    pub gross_pay: Decimal,
    pub pre_tax_deductions: Decimal,
    pub taxable_wages: Decimal,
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

/// Employer information for W-2 generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmployerInfo {
    pub ein: String,
    pub name: String,
    pub address: String,
}

/// W-2 form data for an employee.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct W2Data {
    pub employee_id: Uuid,
    pub tenant_id: Uuid,
    pub tax_year: i32,
    /// Box 1: Wages, tips, other compensation.
    pub wages_tips_compensation: Decimal,
    /// Box 2: Federal income tax withheld.
    pub federal_income_tax_withheld: Decimal,
    /// Box 3: Social Security wages.
    pub social_security_wages: Decimal,
    /// Box 4: Social Security tax withheld.
    pub social_security_tax_withheld: Decimal,
    /// Box 5: Medicare wages and tips.
    pub medicare_wages_tips: Decimal,
    /// Box 6: Medicare tax withheld.
    pub medicare_tax_withheld: Decimal,
    /// Box 16: State wages.
    pub state_wages: Decimal,
    /// Box 17: State income tax.
    pub state_income_tax: Decimal,
    pub employer_ein: String,
    pub employer_name: String,
    pub employer_address: String,
}

/// NACHA transaction code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NachaTransactionCode {
    /// Checking account credit (payroll deposit).
    CheckingCredit,
    /// Savings account credit (payroll deposit).
    SavingsCredit,
}

impl NachaTransactionCode {
    /// NACHA numeric transaction code.
    pub fn code(&self) -> &'static str {
        match self {
            NachaTransactionCode::CheckingCredit => "22",
            NachaTransactionCode::SavingsCredit => "32",
        }
    }
}

/// Bank account for NACHA ACH entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankAccount {
    pub routing_number: String,
    pub account_number: String,
    pub transaction_code: NachaTransactionCode,
    pub individual_name: String,
}

/// Company information for NACHA file header.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NachaCompanyInfo {
    pub company_name: String,
    pub company_identification: String,
    pub originating_dfi_routing: String,
    pub company_entry_description: String,
    pub effective_entry_date: NaiveDate,
}

/// A single NACHA entry detail record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NachaEntry {
    pub transaction_code: NachaTransactionCode,
    pub receiving_dfi_routing: String,
    pub account_number: String,
    pub amount: Decimal,
    pub individual_id: String,
    pub individual_name: String,
}
