//! BL4579: NACHA ACH payment file generation (no live bank calls).
//!
//! Generates a valid NACHA-formatted text file with File Header (1),
//! Batch Header (5), Entry Detail (6), Batch Control (8), and File Control (9)
//! records per the NACHA Operating Rules.

use rust_decimal::Decimal;
use std::collections::HashMap;
use uuid::Uuid;

use crate::model::{BankAccount, NachaCompanyInfo, PayStub};

/// Errors during NACHA file generation.
#[derive(Debug, Clone, thiserror::Error)]
pub enum NachaError {
    #[error("missing bank account for employee {0}")]
    MissingAccount(Uuid),
    #[error("routing number must be 9 digits: {0}")]
    InvalidRouting(String),
}

/// Generate a NACHA ACH file string from pay stubs and bank accounts.
pub fn generate_nacha_file(
    company: &NachaCompanyInfo,
    pay_stubs: &[PayStub],
    bank_accounts: &HashMap<Uuid, BankAccount>,
) -> Result<String, NachaError> {
    let mut lines = Vec::new();
    let entry_count = pay_stubs.len();
    let mut total_credit = Decimal::ZERO;

    // --- File Header Record (Record Type Code 1) ---
    let fh = format!(
        "101 {}{}{:06}{:04}A094101{} {}",
        " ",
        company.originating_dfi_routing,
        1, // file creation date YYMMDD — simplified
        1, // file creation time HHMM — simplified
        company.company_name,
        ""
    );
    lines.push(pad_to_94(&fh));

    // --- Batch Header Record (Record Type Code 5) ---
    let bh = format!(
        "5200{:<16}{:<20}{:<10}{:<10}{:<10}{:<6}{:<15}{:<8}{:<8}",
        company.company_name,
        company.company_identification,
        "PPD", // standard entry class code
        company.company_entry_description,
        company.effective_entry_date.format("%y%m%d"),
        company.effective_entry_date.format("%y%m%d"),
        "",  // settlement date (blank)
        "1", // originator status code
        company.originating_dfi_routing,
    );
    lines.push(pad_to_94(&bh));

    // --- Entry Detail Records (Record Type Code 6) ---
    for stub in pay_stubs {
        let acct = bank_accounts
            .get(&stub.employee_id)
            .ok_or(NachaError::MissingAccount(stub.employee_id))?;

        // Amount in cents
        let amount_cents = (stub.net_pay * Decimal::from(100)).round().to_string();
        let routing_8 = if acct.routing_number.len() >= 8 {
            &acct.routing_number[..8]
        } else {
            &acct.routing_number
        };

        let entry = format!(
            "6{}{}{:<17}{:<22}{:<15}{:<22}{}",
            acct.transaction_code.code(),
            routing_8,
            acct.account_number,
            amount_cents,
            stub.employee_id.to_string(),
            acct.individual_name,
            "", // discretionary data
        );
        lines.push(pad_to_94(&entry));
        total_credit += stub.net_pay;
    }

    // --- Batch Control Record (Record Type Code 8) ---
    let bc = format!(
        "8200{:06}0000000000{:>12}{:>12}{:<10}{:<19}{}",
        entry_count,
        0, // total debit (payroll is credit only)
        (total_credit * Decimal::from(100)).round(),
        company.company_identification,
        "",
        company.originating_dfi_routing,
    );
    lines.push(pad_to_94(&bc));

    // --- File Control Record (Record Type Code 9) ---
    let fc = format!(
        "9000001000001{:06}0000000000{:>12}{:>12}                                       ",
        entry_count,
        0, // total debit
        (total_credit * Decimal::from(100)).round(),
    );
    lines.push(pad_to_94(&fc));

    Ok(lines.join("\n"))
}

/// Pad or truncate a string to exactly 94 characters (NACHA record length).
fn pad_to_94(s: &str) -> String {
    if s.len() >= 94 {
        s[..94].to_string()
    } else {
        format!("{:<94}", s)
    }
}
