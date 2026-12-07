//! # sankasi-payroll-us
//!
//! BL4579: US payroll — gross-to-net calculation with federal, state and FICA
//! withholding tables (as embedded data), pre/post-tax deductions, pay run
//! posting to the ledger, W-2 data generation, and NACHA payment file output.
//!
//! Per `docs/specs/us-payroll.md`:
//! - Federal income tax via 2024 Percentage Method (IRS Pub 15-T)
//! - FICA: Social Security 6.2% up to $168,600 wage base; Medicare 1.45% +
//!   Additional Medicare 0.9% above threshold
//! - State income tax for CA, NY; TX/FL/WA return zero (no state income tax)
//! - Pre-tax deductions reduce taxable wages; post-tax deducted after tax
//! - Pay runs post journal entries via `LedgerPoster` trait
//! - W-2 aggregation from pay stub YTD values
//! - NACHA ACH file generation (no live bank calls)

pub mod federal_tables;
pub mod fica;
pub mod ledger_integration;
pub mod model;
pub mod nacha;
pub mod payroll;
pub mod state_tables;
pub mod w2;

pub use ledger_integration::{post_pay_run_to_ledger, JournalEntry, LedgerPoster};
pub use model::{
    BankAccount, Deduction, DeductionBreakdown, DeductionType, EmployeePay, EmployerInfo,
    FilingStatus, NachaCompanyInfo, NachaEntry, NachaTransactionCode, PayFrequency, PayStub,
    TaxTreatment, W2Data,
};
pub use nacha::generate_nacha_file;
pub use payroll::{calculate_pay_stub, PayrollError};
pub use w2::generate_w2;

#[cfg(test)]
mod bl4579_tests {
    use super::*;
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use std::collections::HashMap;
    use std::str::FromStr;
    use uuid::Uuid;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn make_employee(
        gross: &str,
        filing: FilingStatus,
        freq: PayFrequency,
        state: &str,
        ytd_gross: &str,
    ) -> EmployeePay {
        EmployeePay {
            employee_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ssn_last_four: "1234".to_string(),
            filing_status: filing,
            allowances: 0,
            w4_step2_multiple_jobs: false,
            additional_withholding: Decimal::ZERO,
            state_code: state.to_string(),
            state_filing_status: None,
            gross_pay: dec(gross),
            pay_frequency: freq,
            ytd_gross: dec(ytd_gross),
            ytd_federal_tax: Decimal::ZERO,
            ytd_social_security: Decimal::ZERO,
            ytd_medicare: Decimal::ZERO,
        }
    }

    /// BL4579: single filer, $1000/week, no deductions — federal tax matches
    /// IRS Publication 15-T percentage method.
    #[test]
    fn bl4579_federal_single_weekly() {
        let emp = make_employee(
            "1000",
            FilingStatus::Single,
            PayFrequency::Weekly,
            "TX",
            "0",
        );
        let stub = calculate_pay_stub(&emp, &[]).unwrap();
        // Single weekly: standard deduction $280.77/week ($14,600/yr ÷ 52)
        // Taxable = $1000 - $280.77 = $719.23
        // 10% on first $223.08 = $22.31, 12% on ($719.23-$223.08)=$496.15 = $59.54 → total $81.85
        assert_eq!(
            stub.federal_income_tax,
            dec("81.85"),
            "BL4579: federal tax for single $1000/week"
        );
        assert_eq!(
            stub.state_income_tax,
            Decimal::ZERO,
            "BL4579: TX has no state income tax"
        );
    }

    /// BL4579: MFJ biweekly $3000 with 401(k) pre-tax deduction reduces taxable wages.
    #[test]
    fn bl4579_federal_married_biweekly_with_401k() {
        let emp = make_employee(
            "3000",
            FilingStatus::MarriedFilingJointly,
            PayFrequency::BiWeekly,
            "TX",
            "0",
        );
        let deductions = vec![Deduction {
            id: Uuid::new_v4(),
            name: "401(k)".to_string(),
            amount: dec("500"),
            tax_treatment: TaxTreatment::PreTax,
            deduction_type: DeductionType::Voluntary,
        }];
        let stub = calculate_pay_stub(&emp, &deductions).unwrap();
        // Taxable wages = $3000 - $500 = $2500
        assert_eq!(
            stub.taxable_wages,
            dec("2500"),
            "BL4579: pre-tax deduction reduces taxable wages"
        );
        assert_eq!(stub.pre_tax_deductions, dec("500"));
        // MFJ biweekly standard deduction = $29,200/yr ÷ 26 = $1123.08
        // Taxable after std ded = $2500 - $1123.08 = $1376.92
        // Computed via percentage method brackets: $147.38
        assert_eq!(
            stub.federal_income_tax,
            dec("147.38"),
            "BL4579: federal tax on reduced taxable wages"
        );
    }

    /// BL4579: Social Security tax caps at wage base $168,600.
    #[test]
    fn bl4579_fica_social_security_cap() {
        // Employee at $168,000 YTD, earns $2,000 more this period
        let mut emp = make_employee(
            "2000",
            FilingStatus::Single,
            PayFrequency::BiWeekly,
            "TX",
            "168000",
        );
        emp.ytd_social_security = dec("10416.00"); // 6.2% of $168,000
        let stub = calculate_pay_stub(&emp, &[]).unwrap();
        // Only $600 remaining under cap → SS tax = $600 × 6.2% = $37.20
        assert_eq!(
            stub.social_security_tax,
            dec("37.20"),
            "BL4579: SS tax only on remaining wage base"
        );
        // Medicare on full $2000 = $2000 × 1.45% = $29.00
        assert_eq!(
            stub.medicare_tax,
            dec("29.00"),
            "BL4579: Medicare on full earnings"
        );
    }

    /// BL4579: Additional Medicare 0.9% above $200,000 threshold for single filers.
    #[test]
    fn bl4579_fica_additional_medicare() {
        let mut emp = make_employee(
            "5000",
            FilingStatus::Single,
            PayFrequency::Monthly,
            "TX",
            "250000",
        );
        emp.ytd_medicare = dec("3625.00"); // 1.45% of $250,000
        let stub = calculate_pay_stub(&emp, &[]).unwrap();
        // Regular Medicare: $5000 × 1.45% = $72.50
        // Additional Medicare: $5000 × 0.9% = $45.00 (all above $200k threshold)
        assert_eq!(
            stub.medicare_tax,
            dec("117.50"),
            "BL4579: regular + additional Medicare"
        );
    }

    /// BL4579: CA state income tax uses progressive brackets.
    #[test]
    fn bl4579_state_ca_brackets() {
        let emp = make_employee(
            "5000",
            FilingStatus::Single,
            PayFrequency::Monthly,
            "CA",
            "0",
        );
        let stub = calculate_pay_stub(&emp, &[]).unwrap();
        // CA monthly single: standard deduction ~$5,363/yr ÷ 12 = $446.92
        // Taxable = $5000 - $446.92 = $4553.08
        // CA brackets (monthly single): 1% on first $888, 2% on next $1230, 4% on next $1478, 6% on remainder
        // 1% × $888 = $8.88, 2% × $1230 = $24.60, 4% × $1478 = $59.12, 6% × $957.08 = $57.42
        // Total ≈ $150.02
        assert!(
            stub.state_income_tax > Decimal::ZERO,
            "BL4579: CA must have non-zero state tax"
        );
        assert!(
            stub.state_income_tax < dec("200"),
            "BL4579: CA tax should be reasonable for $5000/month"
        );
    }

    /// BL4579: TX residents pay zero state income tax.
    #[test]
    fn bl4579_state_tx_zero() {
        let emp = make_employee(
            "5000",
            FilingStatus::Single,
            PayFrequency::Monthly,
            "TX",
            "0",
        );
        let stub = calculate_pay_stub(&emp, &[]).unwrap();
        assert_eq!(
            stub.state_income_tax,
            Decimal::ZERO,
            "BL4579: TX has no state income tax"
        );
    }

    /// BL4579: pre-tax deduction reduces taxable wages and thus tax.
    #[test]
    fn bl4579_pre_tax_deduction_reduces_taxable() {
        let emp_no_ded = make_employee(
            "2000",
            FilingStatus::Single,
            PayFrequency::BiWeekly,
            "TX",
            "0",
        );
        let emp_with_ded = make_employee(
            "2000",
            FilingStatus::Single,
            PayFrequency::BiWeekly,
            "TX",
            "0",
        );
        let deductions = vec![Deduction {
            id: Uuid::new_v4(),
            name: "Health Insurance".to_string(),
            amount: dec("500"),
            tax_treatment: TaxTreatment::PreTax,
            deduction_type: DeductionType::Benefit,
        }];
        let stub_no = calculate_pay_stub(&emp_no_ded, &[]).unwrap();
        let stub_yes = calculate_pay_stub(&emp_with_ded, &deductions).unwrap();
        assert!(
            stub_yes.federal_income_tax < stub_no.federal_income_tax,
            "BL4579: pre-tax deduction must reduce federal tax"
        );
        assert_eq!(stub_yes.taxable_wages, stub_no.taxable_wages - dec("500"));
    }

    /// BL4579: post-tax deduction reduces net pay but not taxable wages.
    #[test]
    fn bl4579_post_tax_deduction_after_tax() {
        let emp = make_employee(
            "2000",
            FilingStatus::Single,
            PayFrequency::BiWeekly,
            "TX",
            "0",
        );
        let deductions = vec![Deduction {
            id: Uuid::new_v4(),
            name: "Garnishment".to_string(),
            amount: dec("200"),
            tax_treatment: TaxTreatment::PostTax,
            deduction_type: DeductionType::Involuntary,
        }];
        let stub = calculate_pay_stub(&emp, &deductions).unwrap();
        assert_eq!(stub.post_tax_deductions, dec("200"));
        assert_eq!(
            stub.taxable_wages, stub.gross_pay,
            "BL4579: post-tax deduction does not reduce taxable wages"
        );
        // Net pay should be reduced by the post-tax deduction
        let expected_net = stub.gross_pay
            - stub.federal_income_tax
            - stub.social_security_tax
            - stub.medicare_tax
            - dec("200");
        assert_eq!(stub.net_pay, expected_net);
    }

    /// BL4579: W-2 data aggregates correctly from pay stubs.
    #[test]
    fn bl4579_w2_aggregation() {
        let emp_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let stubs: Vec<PayStub> = (0..26)
            .map(|i| PayStub {
                id: Uuid::new_v4(),
                employee_id: emp_id,
                tenant_id,
                pay_period_start: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
                    + chrono::Duration::weeks(i * 2),
                pay_period_end: NaiveDate::from_ymd_opt(2024, 1, 14).unwrap()
                    + chrono::Duration::weeks(i * 2),
                pay_date: NaiveDate::from_ymd_opt(2024, 1, 15).unwrap()
                    + chrono::Duration::weeks(i * 2),
                gross_pay: dec("3000"),
                pre_tax_deductions: dec("300"),
                taxable_wages: dec("2700"),
                federal_income_tax: dec("200"),
                social_security_tax: dec("186"),
                medicare_tax: dec("43.50"),
                state_income_tax: Decimal::ZERO,
                post_tax_deductions: Decimal::ZERO,
                net_pay: dec("2270.50"),
                ytd_gross: dec("3000") * Decimal::from(i + 1),
                ytd_federal_tax: dec("200") * Decimal::from(i + 1),
                ytd_ss_tax: dec("186") * Decimal::from(i + 1),
                ytd_medicare: dec("43.50") * Decimal::from(i + 1),
                ytd_state_tax: Decimal::ZERO,
                ytd_net: dec("2270.50") * Decimal::from(i + 1),
                deductions: vec![],
            })
            .collect();

        let employer = EmployerInfo {
            ein: "12-3456789".to_string(),
            name: "Acme Corp".to_string(),
            address: "123 Main St, Austin TX 78701".to_string(),
        };

        let w2 = generate_w2(emp_id, tenant_id, 2024, &stubs, &employer);
        assert_eq!(
            w2.wages_tips_compensation,
            dec("78000"),
            "Box 1: 26 × $3000"
        );
        assert_eq!(
            w2.federal_income_tax_withheld,
            dec("5200"),
            "Box 2: 26 × $200"
        );
        assert_eq!(w2.social_security_wages, dec("78000"), "Box 3");
        assert_eq!(
            w2.social_security_tax_withheld,
            dec("4836"),
            "Box 4: 26 × $186"
        );
        assert_eq!(w2.medicare_wages_tips, dec("78000"), "Box 5");
        assert_eq!(w2.medicare_tax_withheld, dec("1131"), "Box 6: 26 × $43.50");
        assert_eq!(w2.employer_ein, "12-3456789");
    }

    /// BL4579: NACHA file has correct format structure.
    #[test]
    fn bl4579_nacha_format() {
        let company = NachaCompanyInfo {
            company_name: "ACME CORP".to_string(),
            company_identification: "123456789".to_string(),
            originating_dfi_routing: "111000025".to_string(),
            company_entry_description: "PAYROLL".to_string(),
            effective_entry_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
        };

        let emp1 = Uuid::new_v4();
        let emp2 = Uuid::new_v4();
        let stubs = vec![
            PayStub {
                id: Uuid::new_v4(),
                employee_id: emp1,
                tenant_id: Uuid::new_v4(),
                pay_period_start: NaiveDate::from_ymd_opt(2024, 6, 1).unwrap(),
                pay_period_end: NaiveDate::from_ymd_opt(2024, 6, 14).unwrap(),
                pay_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
                gross_pay: dec("3000"),
                pre_tax_deductions: Decimal::ZERO,
                taxable_wages: dec("3000"),
                federal_income_tax: dec("300"),
                social_security_tax: dec("186"),
                medicare_tax: dec("43.50"),
                state_income_tax: Decimal::ZERO,
                post_tax_deductions: Decimal::ZERO,
                net_pay: dec("2470.50"),
                ytd_gross: dec("3000"),
                ytd_federal_tax: dec("300"),
                ytd_ss_tax: dec("186"),
                ytd_medicare: dec("43.50"),
                ytd_state_tax: Decimal::ZERO,
                ytd_net: dec("2470.50"),
                deductions: vec![],
            },
            PayStub {
                id: Uuid::new_v4(),
                employee_id: emp2,
                tenant_id: Uuid::new_v4(),
                pay_period_start: NaiveDate::from_ymd_opt(2024, 6, 1).unwrap(),
                pay_period_end: NaiveDate::from_ymd_opt(2024, 6, 14).unwrap(),
                pay_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
                gross_pay: dec("2500"),
                pre_tax_deductions: Decimal::ZERO,
                taxable_wages: dec("2500"),
                federal_income_tax: dec("250"),
                social_security_tax: dec("155"),
                medicare_tax: dec("36.25"),
                state_income_tax: Decimal::ZERO,
                post_tax_deductions: Decimal::ZERO,
                net_pay: dec("2058.75"),
                ytd_gross: dec("2500"),
                ytd_federal_tax: dec("250"),
                ytd_ss_tax: dec("155"),
                ytd_medicare: dec("36.25"),
                ytd_state_tax: Decimal::ZERO,
                ytd_net: dec("2058.75"),
                deductions: vec![],
            },
        ];

        let mut accounts = HashMap::new();
        accounts.insert(
            emp1,
            BankAccount {
                routing_number: "111000025".to_string(),
                account_number: "1234567890".to_string(),
                transaction_code: NachaTransactionCode::CheckingCredit,
                individual_name: "ALICE SMITH".to_string(),
            },
        );
        accounts.insert(
            emp2,
            BankAccount {
                routing_number: "111000025".to_string(),
                account_number: "9876543210".to_string(),
                transaction_code: NachaTransactionCode::SavingsCredit,
                individual_name: "BOB JONES".to_string(),
            },
        );

        let nacha = generate_nacha_file(&company, &stubs, &accounts).unwrap();
        // NACHA file must start with File Header Record (record type code 1)
        assert!(
            nacha.starts_with('1'),
            "BL4579: NACHA must start with file header"
        );
        // Must contain Batch Header (record type code 5)
        assert!(
            nacha.contains('\n') && nacha.lines().any(|l| l.starts_with('5')),
            "BL4579: NACHA must contain batch header"
        );
        // Must contain Entry Detail records (record type code 6)
        let entry_count = nacha.lines().filter(|l| l.starts_with('6')).count();
        assert_eq!(
            entry_count, 2,
            "BL4579: NACHA must have 2 entry detail records"
        );
        // Must end with Batch Control (8) and File Control (9)
        assert!(
            nacha.lines().any(|l| l.starts_with('8')),
            "BL4579: NACHA batch control"
        );
        assert!(
            nacha.lines().any(|l| l.starts_with('9')),
            "BL4579: NACHA file control"
        );
    }

    /// BL4579: ledger posting creates journal entries for a pay run.
    #[test]
    fn bl4579_ledger_posting() {
        struct MockLedger {
            entries: std::sync::Mutex<Vec<JournalEntry>>,
        }
        impl LedgerPoster for MockLedger {
            fn post_journal(&self, entry: JournalEntry) -> Result<Uuid, String> {
                self.entries.lock().unwrap().push(entry);
                Ok(Uuid::new_v4())
            }
        }

        let ledger = MockLedger {
            entries: std::sync::Mutex::new(Vec::new()),
        };
        let tenant_id = Uuid::new_v4();
        let stubs = vec![
            PayStub {
                id: Uuid::new_v4(),
                employee_id: Uuid::new_v4(),
                tenant_id,
                pay_period_start: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                pay_period_end: NaiveDate::from_ymd_opt(2024, 1, 14).unwrap(),
                pay_date: NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
                gross_pay: dec("3000"),
                pre_tax_deductions: Decimal::ZERO,
                taxable_wages: dec("3000"),
                federal_income_tax: dec("300"),
                social_security_tax: dec("186"),
                medicare_tax: dec("43.50"),
                state_income_tax: Decimal::ZERO,
                post_tax_deductions: Decimal::ZERO,
                net_pay: dec("2470.50"),
                ytd_gross: dec("3000"),
                ytd_federal_tax: dec("300"),
                ytd_ss_tax: dec("186"),
                ytd_medicare: dec("43.50"),
                ytd_state_tax: Decimal::ZERO,
                ytd_net: dec("2470.50"),
                deductions: vec![],
            },
            PayStub {
                id: Uuid::new_v4(),
                employee_id: Uuid::new_v4(),
                tenant_id,
                pay_period_start: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                pay_period_end: NaiveDate::from_ymd_opt(2024, 1, 14).unwrap(),
                pay_date: NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
                gross_pay: dec("2000"),
                pre_tax_deductions: Decimal::ZERO,
                taxable_wages: dec("2000"),
                federal_income_tax: dec("200"),
                social_security_tax: dec("124"),
                medicare_tax: dec("29"),
                state_income_tax: Decimal::ZERO,
                post_tax_deductions: Decimal::ZERO,
                net_pay: dec("1647"),
                ytd_gross: dec("2000"),
                ytd_federal_tax: dec("200"),
                ytd_ss_tax: dec("124"),
                ytd_medicare: dec("29"),
                ytd_state_tax: Decimal::ZERO,
                ytd_net: dec("1647"),
                deductions: vec![],
            },
        ];

        let doc_ids = post_pay_run_to_ledger(&stubs, tenant_id, &ledger).unwrap();
        assert_eq!(doc_ids.len(), 1, "BL4579: one journal document per pay run");

        let entries = ledger.entries.lock().unwrap();
        // Should have: debit wages expense, credit cash (net pay), credit federal tax payable,
        // credit SS payable, credit Medicare payable
        assert!(
            entries.len() >= 4,
            "BL4579: must have multiple journal lines"
        );
    }

    /// BL4579: full payroll cycle — employee → pay stub → W-2 → NACHA → ledger.
    #[test]
    fn bl4579_full_payroll_cycle() {
        let emp_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let emp = EmployeePay {
            employee_id: emp_id,
            tenant_id,
            ssn_last_four: "5678".to_string(),
            filing_status: FilingStatus::Single,
            allowances: 0,
            w4_step2_multiple_jobs: false,
            additional_withholding: Decimal::ZERO,
            state_code: "CA".to_string(),
            state_filing_status: None,
            gross_pay: dec("4000"),
            pay_frequency: PayFrequency::BiWeekly,
            ytd_gross: Decimal::ZERO,
            ytd_federal_tax: Decimal::ZERO,
            ytd_social_security: Decimal::ZERO,
            ytd_medicare: Decimal::ZERO,
        };

        let deductions = vec![
            Deduction {
                id: Uuid::new_v4(),
                name: "401(k)".to_string(),
                amount: dec("400"),
                tax_treatment: TaxTreatment::PreTax,
                deduction_type: DeductionType::Voluntary,
            },
            Deduction {
                id: Uuid::new_v4(),
                name: "Garnishment".to_string(),
                amount: dec("100"),
                tax_treatment: TaxTreatment::PostTax,
                deduction_type: DeductionType::Involuntary,
            },
        ];

        // 1. Calculate pay stub
        let stub = calculate_pay_stub(&emp, &deductions).unwrap();
        assert_eq!(stub.gross_pay, dec("4000"));
        assert_eq!(stub.pre_tax_deductions, dec("400"));
        assert_eq!(stub.taxable_wages, dec("3600"));
        assert!(stub.federal_income_tax > Decimal::ZERO);
        assert!(
            stub.state_income_tax > Decimal::ZERO,
            "CA must have state tax"
        );
        assert_eq!(stub.post_tax_deductions, dec("100"));
        assert!(stub.net_pay > Decimal::ZERO);

        // 2. Generate W-2 from single stub (simulating year-end)
        let employer = EmployerInfo {
            ein: "98-7654321".to_string(),
            name: "TestCo".to_string(),
            address: "456 Oak Ave, San Francisco CA 94102".to_string(),
        };
        let w2 = generate_w2(
            emp_id,
            tenant_id,
            2024,
            std::slice::from_ref(&stub),
            &employer,
        );
        assert_eq!(w2.wages_tips_compensation, stub.gross_pay);
        assert_eq!(w2.federal_income_tax_withheld, stub.federal_income_tax);

        // 3. Generate NACHA file
        let company = NachaCompanyInfo {
            company_name: "TESTCO".to_string(),
            company_identification: "987654321".to_string(),
            originating_dfi_routing: "121000248".to_string(),
            company_entry_description: "PAYROLL".to_string(),
            effective_entry_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
        };
        let mut accounts = HashMap::new();
        accounts.insert(
            emp_id,
            BankAccount {
                routing_number: "121000248".to_string(),
                account_number: "1112223334".to_string(),
                transaction_code: NachaTransactionCode::CheckingCredit,
                individual_name: "TEST EMPLOYEE".to_string(),
            },
        );
        let nacha = generate_nacha_file(&company, std::slice::from_ref(&stub), &accounts).unwrap();
        assert!(!nacha.is_empty());

        // 4. Post to ledger
        struct NoopLedger;
        impl LedgerPoster for NoopLedger {
            fn post_journal(&self, _entry: JournalEntry) -> Result<Uuid, String> {
                Ok(Uuid::new_v4())
            }
        }
        let docs = post_pay_run_to_ledger(&[stub], tenant_id, &NoopLedger).unwrap();
        assert_eq!(docs.len(), 1);
    }
}
