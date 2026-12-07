//! BL4579: Ledger integration for pay run posting.
//!
//! Posts journal entries to the double-entry ledger via the `LedgerPoster`
//! trait. The payroll crate does not depend on `sankasi-ledger` directly;
//! production wires the real implementation, tests use a mock.

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::model::PayStub;

/// A journal entry line for ledger posting.
#[derive(Debug, Clone)]
pub struct JournalEntry {
    pub tenant_id: Uuid,
    pub description: String,
    pub debit_account: String,
    pub credit_account: String,
    pub amount: Decimal,
}

/// Trait for posting journal entries to the ledger.
/// Implementations bridge to `sankasi-ledger` in production.
pub trait LedgerPoster: Send + Sync {
    /// Post a single journal entry. Returns the document ID.
    fn post_journal(&self, entry: JournalEntry) -> Result<Uuid, String>;
}

/// Errors during ledger posting.
#[derive(Debug, Clone, thiserror::Error)]
pub enum LedgerError {
    #[error("ledger posting failed: {0}")]
    PostFailed(String),
}

/// Post a pay run to the ledger as journal entries.
///
/// Creates one journal document per pay run with lines:
/// - Debit: Wages Expense (gross pay total)
/// - Credit: Cash / Payroll Clearing (net pay total)
/// - Credit: Federal Income Tax Payable
/// - Credit: Social Security Tax Payable
/// - Credit: Medicare Tax Payable
/// - Credit: State Income Tax Payable (if non-zero)
/// - Credit: Pre-tax Deductions Payable (if non-zero)
/// - Credit: Post-tax Deductions Payable (if non-zero)
///
/// Returns a vec of document IDs (one per logical journal document).
pub fn post_pay_run_to_ledger(
    pay_stubs: &[PayStub],
    tenant_id: Uuid,
    poster: &dyn LedgerPoster,
) -> Result<Vec<Uuid>, LedgerError> {
    if pay_stubs.is_empty() {
        return Ok(Vec::new());
    }

    let mut total_gross = Decimal::ZERO;
    let mut total_net = Decimal::ZERO;
    let mut total_federal = Decimal::ZERO;
    let mut total_ss = Decimal::ZERO;
    let mut total_medicare = Decimal::ZERO;
    let mut total_state = Decimal::ZERO;
    let mut total_pre_tax = Decimal::ZERO;
    let mut total_post_tax = Decimal::ZERO;

    for stub in pay_stubs {
        total_gross += stub.gross_pay;
        total_net += stub.net_pay;
        total_federal += stub.federal_income_tax;
        total_ss += stub.social_security_tax;
        total_medicare += stub.medicare_tax;
        total_state += stub.state_income_tax;
        total_pre_tax += stub.pre_tax_deductions;
        total_post_tax += stub.post_tax_deductions;
    }

    let mut doc_ids = Vec::new();

    // Post wages expense → cash clearing
    let wages_entry = JournalEntry {
        tenant_id,
        description: format!("Payroll: wages expense for {} employees", pay_stubs.len()),
        debit_account: "6100-wages-expense".to_string(),
        credit_account: "2100-payroll-clearing".to_string(),
        amount: total_gross,
    };
    let doc_id = poster
        .post_journal(wages_entry)
        .map_err(LedgerError::PostFailed)?;
    doc_ids.push(doc_id);

    // Post liability entries
    let liabilities: Vec<(&str, &str, Decimal)> = vec![
        (
            "2100-payroll-clearing",
            "2110-federal-tax-payable",
            total_federal,
        ),
        ("2100-payroll-clearing", "2120-ss-tax-payable", total_ss),
        (
            "2100-payroll-clearing",
            "2130-medicare-tax-payable",
            total_medicare,
        ),
        (
            "2100-payroll-clearing",
            "2140-state-tax-payable",
            total_state,
        ),
        (
            "2100-payroll-clearing",
            "2150-pre-tax-deductions-payable",
            total_pre_tax,
        ),
        (
            "2100-payroll-clearing",
            "2160-post-tax-deductions-payable",
            total_post_tax,
        ),
        ("2100-payroll-clearing", "1010-cash", total_net),
    ];

    for (debit, credit, amount) in liabilities {
        if amount > Decimal::ZERO {
            let entry = JournalEntry {
                tenant_id,
                description: format!("Payroll: {}", credit),
                debit_account: debit.to_string(),
                credit_account: credit.to_string(),
                amount,
            };
            poster
                .post_journal(entry)
                .map_err(LedgerError::PostFailed)?;
        }
    }

    Ok(doc_ids)
}
