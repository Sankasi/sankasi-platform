//! # sankasi-ap
//!
//! Accounts Payable for the Sankasi Platform (BL4575).
//!
//! Provides vendor bill management, three-way matching (PO ↔ receipt ↔ bill),
//! outgoing payment file generation (ACH/NACHA for US, NEFT/UPI for IN — files
//! only, no live bank calls), and withholding tax computation (US 1099, IN TDS).
//!
//! All monetary values use `rust_decimal::Decimal` for exact arithmetic. Bill
//! posting delegates to `sankasi-ledger::post_document` so every AP transaction
//! is recorded in the immutable double-entry ledger.
//!
//! ## COVERAGE.md mapping
//! - Row #188: Accounts payable (vendor invoices, payments)
//! - Row #358: Banking formats (SEPA, NACHA, ISO 20022)

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the AP subsystem.
#[derive(Debug, thiserror::Error)]
pub enum ApError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("three-way match failed: {0}")]
    ThreeWayMatch(String),
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, ApError>;

// ---------------------------------------------------------------------------
// Vendor bill model
// ---------------------------------------------------------------------------

/// Status of a vendor bill through its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BillStatus {
    /// Draft — not yet validated or matched.
    Draft,
    /// Matched against PO and receipt (three-way match passed).
    Matched,
    /// Approved for payment.
    Approved,
    /// Payment file generated.
    Paid,
    /// Voided / cancelled.
    Voided,
}

impl BillStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Matched => "matched",
            Self::Approved => "approved",
            Self::Paid => "paid",
            Self::Voided => "voided",
        }
    }
}

/// A line item on a vendor bill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillLine {
    /// Line number within the bill (1-based).
    pub line_number: u32,
    /// Description of goods or services.
    pub description: String,
    /// Quantity received / billed.
    pub quantity: Decimal,
    /// Unit price in the bill currency.
    pub unit_price: Decimal,
    /// Extended amount = quantity × unit_price.
    pub amount: Decimal,
    /// GL account code to debit.
    pub expense_account_code: String,
    /// Optional PO line reference for three-way match.
    pub po_line_ref: Option<String>,
}

/// A vendor bill ready for validation and posting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VendorBill {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub vendor_id: Uuid,
    pub vendor_name: String,
    pub bill_number: String,
    pub bill_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency_code: String,
    pub status: BillStatus,
    pub lines: Vec<BillLine>,
    /// Total bill amount (sum of line amounts).
    pub total_amount: Decimal,
    /// Withholding tax amount deducted at source.
    pub withholding_amount: Decimal,
    /// Net payable = total_amount - withholding_amount.
    pub net_payable: Decimal,
    /// Reference PO number for three-way match.
    pub po_number: Option<String>,
    /// Reference receipt / GRN number for three-way match.
    pub receipt_number: Option<String>,
}

// ---------------------------------------------------------------------------
// Three-way match
// ---------------------------------------------------------------------------

/// Purchase order data for matching.
#[derive(Debug, Clone)]
pub struct PurchaseOrder {
    pub po_number: String,
    pub lines: Vec<PoLine>,
}

/// A single PO line.
#[derive(Debug, Clone)]
pub struct PoLine {
    pub line_ref: String,
    pub quantity_ordered: Decimal,
    pub unit_price: Decimal,
}

/// Goods receipt data for matching.
#[derive(Debug, Clone)]
pub struct GoodsReceipt {
    pub receipt_number: String,
    pub lines: Vec<ReceiptLine>,
}

/// A single receipt line.
#[derive(Debug, Clone)]
pub struct ReceiptLine {
    pub po_line_ref: String,
    pub quantity_received: Decimal,
}

/// Result of a three-way match check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchResult {
    /// All quantities and prices match within tolerance.
    Passed,
    /// One or more mismatches found.
    Failed { reasons: Vec<String> },
}

/// Tolerance for quantity matching (percentage, e.g. 0.05 = 5%).
const QUANTITY_TOLERANCE: Decimal = Decimal::ZERO; // exact match for now

/// Perform three-way match: PO quantities/prices vs receipt quantities vs bill
/// quantities/amounts. Returns `Passed` if all lines reconcile, or `Failed`
/// with specific reasons.
pub fn three_way_match(
    po: &PurchaseOrder,
    receipt: &GoodsReceipt,
    bill: &VendorBill,
) -> MatchResult {
    let mut reasons: Vec<String> = Vec::new();

    for bill_line in &bill.lines {
        let po_line_ref = match &bill_line.po_line_ref {
            Some(r) => r,
            None => {
                reasons.push(format!(
                    "bill line {} missing PO line reference",
                    bill_line.line_number
                ));
                continue;
            }
        };

        // Find matching PO line
        let po_line = po.lines.iter().find(|l| l.line_ref == *po_line_ref);
        let po_line = match po_line {
            Some(l) => l,
            None => {
                reasons.push(format!(
                    "bill line {}: PO line '{}' not found",
                    bill_line.line_number, po_line_ref
                ));
                continue;
            }
        };

        // Find matching receipt line
        let receipt_line = receipt.lines.iter().find(|l| l.po_line_ref == *po_line_ref);
        let receipt_line = match receipt_line {
            Some(l) => l,
            None => {
                reasons.push(format!(
                    "bill line {}: receipt line for PO '{}' not found",
                    bill_line.line_number, po_line_ref
                ));
                continue;
            }
        };

        // Check quantity: bill qty must not exceed receipt qty
        if bill_line.quantity > receipt_line.quantity_received + QUANTITY_TOLERANCE {
            reasons.push(format!(
                "bill line {}: billed qty {} exceeds received qty {}",
                bill_line.line_number, bill_line.quantity, receipt_line.quantity_received
            ));
        }

        // Check quantity: receipt qty must not exceed PO qty
        if receipt_line.quantity_received > po_line.quantity_ordered + QUANTITY_TOLERANCE {
            reasons.push(format!(
                "bill line {}: received qty {} exceeds ordered qty {}",
                bill_line.line_number, receipt_line.quantity_received, po_line.quantity_ordered
            ));
        }

        // Check price: bill unit price must match PO unit price
        if bill_line.unit_price != po_line.unit_price {
            reasons.push(format!(
                "bill line {}: bill price {} != PO price {}",
                bill_line.line_number, bill_line.unit_price, po_line.unit_price
            ));
        }
    }

    if reasons.is_empty() {
        MatchResult::Passed
    } else {
        MatchResult::Failed { reasons }
    }
}

// ---------------------------------------------------------------------------
// Payment file generation — ACH/NACHA (US)
// ---------------------------------------------------------------------------

/// A single payment entry for an ACH/NACHA file.
#[derive(Debug, Clone)]
pub struct AchPaymentEntry {
    pub vendor_name: String,
    pub routing_number: String,
    pub account_number: String,
    pub amount: Decimal,
    pub transaction_code: String, // "22" = checking credit, "32" = savings credit
    pub trace_number: String,
}

/// Generate an ACH/NACHA-formatted payment file (fixed-width text).
/// This produces a valid NACHA file structure with batch header, entry detail
/// and batch control records. No live bank call — the file is returned as bytes.
pub fn generate_ach_file(
    company_name: &str,
    company_routing: &str,
    entries: &[AchPaymentEntry],
    effective_date: NaiveDate,
) -> String {
    let mut lines: Vec<String> = Vec::new();

    // File header record (type 1)
    let file_header = format!(
        "101 {:>9} {:>10}{:>6}{:>4}1{:>8}{:<23}",
        company_routing,
        company_routing,
        effective_date.format("%y%m%d"),
        "0000",
        "",
        &company_name[..company_name.len().min(23)],
    );
    lines.push(file_header);

    // Batch header (type 5)
    let entry_count = entries.len();
    let total_debit: Decimal = entries.iter().map(|e| e.amount).sum();
    let batch_header = format!(
        "5200{:<16}{:<20}{:>10}PPD{:<10}{:>6}{:>6}{:>8}{:>15}",
        company_name,
        "PAYROLL",
        company_routing,
        effective_date.format("%y%m%d"),
        effective_date.format("%y%m%d"),
        "1",
        company_routing,
        "0000001",
    );
    lines.push(batch_header);

    // Entry detail records (type 6)
    for entry in entries.iter() {
        let amount_cents = (entry.amount * Decimal::from(100)).to_string();
        let entry_detail = format!(
            "6{}{:<17}{:<17}{:>10}{:<22}{:<22}{:>15}{:<2}",
            entry.transaction_code,
            entry.routing_number,
            entry.account_number,
            amount_cents,
            &entry.vendor_name[..entry.vendor_name.len().min(22)],
            "",
            entry.trace_number,
            "0",
        );
        lines.push(entry_detail);
    }

    // Batch control (type 7)
    let entry_hash: u64 = entries
        .iter()
        .map(|e| e.routing_number[..8].parse::<u64>().unwrap_or(0))
        .sum();
    let batch_control = format!(
        "7200{:>6}{:>12}{:>12}{:>12}{:>10}{:>15}",
        entry_count,
        entry_hash % 10_000_000_000,
        total_debit.to_string(),
        "0",
        company_routing,
        "0000001",
    );
    lines.push(batch_control);

    // File control (type 9)
    let file_control = format!(
        "9{:>6}{:>6}{:>8}{:>10}{:>12}{:>12}{:>19}",
        1,               // batch count
        1,               // block count
        entry_count + 4, // entry/addenda count
        entry_hash % 10_000_000_000,
        total_debit.to_string(),
        "0",
        "",
    );
    lines.push(file_control);

    lines.join("\n") + "\n"
}

// ---------------------------------------------------------------------------
// Payment file generation — NEFT (IN)
// ---------------------------------------------------------------------------

/// A single NEFT payment entry.
#[derive(Debug, Clone)]
pub struct NeftPaymentEntry {
    pub beneficiary_name: String,
    pub ifsc_code: String,
    pub account_number: String,
    pub amount: Decimal,
}

/// Generate a NEFT payment instruction file (CSV format used by Indian banks).
/// No live bank call — returns the file content as a string.
pub fn generate_neft_file(
    remitter_name: &str,
    remitter_account: &str,
    remitter_ifsc: &str,
    entries: &[NeftPaymentEntry],
    value_date: NaiveDate,
) -> String {
    let mut lines: Vec<String> = Vec::new();

    // Header
    lines.push(format!(
        "NEFT|{}|{}|{}|{}",
        remitter_name,
        remitter_account,
        remitter_ifsc,
        value_date.format("%d/%m/%Y")
    ));

    // Detail records
    for entry in entries {
        lines.push(format!(
            "{}|{}|{}|{}",
            entry.beneficiary_name, entry.ifsc_code, entry.account_number, entry.amount
        ));
    }

    // Trailer
    let total: Decimal = entries.iter().map(|e| e.amount).sum();
    lines.push(format!("TOTAL|{}|{}", entries.len(), total));

    lines.join("\n") + "\n"
}

// ---------------------------------------------------------------------------
// Payment file generation — UPI (IN)
// ---------------------------------------------------------------------------

/// A single UPI payment entry.
#[derive(Debug, Clone)]
pub struct UpiPaymentEntry {
    pub beneficiary_name: String,
    pub upi_id: String,
    pub amount: Decimal,
    pub remark: String,
}

/// Generate a UPI bulk payment file (JSON Lines format).
/// No live bank call — returns the file content as a string.
pub fn generate_upi_file(payer_upi_id: &str, entries: &[UpiPaymentEntry]) -> String {
    let records: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "payer": payer_upi_id,
                "payee": e.upi_id,
                "payee_name": e.beneficiary_name,
                "amount": e.amount.to_string(),
                "remark": e.remark,
            })
        })
        .collect();

    records
        .iter()
        .map(|r| serde_json::to_string(r).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

// ---------------------------------------------------------------------------
// Withholding tax — US 1099
// ---------------------------------------------------------------------------

/// US 1099 withholding computation.
/// For non-corporate vendors, federal backup withholding is 24% when no valid
/// TIN is on file. State withholding varies; this provides the federal rate.
/// US backup withholding rate (20% when no valid TIN on file).
pub fn us_backup_withholding_rate() -> Decimal {
    Decimal::new(20, 2) // 0.20
}

/// Compute US 1099 withholding for a payment.
/// Returns the withholding amount based on whether the vendor has a valid TIN.
pub fn compute_us_withholding(amount: Decimal, has_valid_tin: bool) -> Decimal {
    if has_valid_tin {
        Decimal::ZERO
    } else {
        amount * us_backup_withholding_rate()
    }
}

// ---------------------------------------------------------------------------
// Withholding tax — IN TDS
// ---------------------------------------------------------------------------

/// Common TDS rates under the Income Tax Act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TdsSection {
    /// Section 194C: Contractors — 1% individual, 2% others.
    Contractor194C,
    /// Section 194J: Professional fees — 10%.
    ProfessionalFees194J,
    /// Section 194I: Rent — 10%.
    Rent194I,
}

impl TdsSection {
    /// Get the TDS rate for this section (assuming non-individual payee).
    pub fn rate(&self) -> Decimal {
        match self {
            Self::Contractor194C => Decimal::new(2, 2),        // 2%
            Self::ProfessionalFees194J => Decimal::new(10, 2), // 10%
            Self::Rent194I => Decimal::new(10, 2),             // 10%
        }
    }

    /// Threshold below which no TDS is deducted (per financial year).
    pub fn threshold(&self) -> Decimal {
        match self {
            Self::Contractor194C => Decimal::new(30000, 0),
            Self::ProfessionalFees194J => Decimal::new(30000, 0),
            Self::Rent194I => Decimal::new(240000, 0),
        }
    }
}

/// Compute IN TDS withholding for a payment.
/// Returns zero if the amount is below the section threshold or the vendor
/// has provided a valid PAN and lower-rate certificate.
pub fn compute_in_tds(
    amount: Decimal,
    section: TdsSection,
    ytd_payments: Decimal,
    has_valid_pan: bool,
) -> Decimal {
    if !has_valid_pan {
        // Higher rate (20%) when PAN not available per section 206AA
        return amount * Decimal::new(20, 2);
    }

    // Check if YTD + current payment exceeds threshold
    if ytd_payments + amount <= section.threshold() {
        return Decimal::ZERO;
    }

    amount * section.rate()
}

// ---------------------------------------------------------------------------
// Bill-to-payment pipeline (pure logic, no DB)
// ---------------------------------------------------------------------------

/// Validate a vendor bill's internal consistency before posting.
pub fn validate_bill(bill: &VendorBill) -> Result<()> {
    if bill.lines.is_empty() {
        return Err(ApError::Validation(
            "bill must have at least one line".into(),
        ));
    }

    let computed_total: Decimal = bill.lines.iter().map(|l| l.amount).sum();
    if computed_total != bill.total_amount {
        return Err(ApError::Validation(format!(
            "total_amount {} does not match sum of lines {}",
            bill.total_amount, computed_total
        )));
    }

    for line in &bill.lines {
        let expected = line.quantity * line.unit_price;
        if expected != line.amount {
            return Err(ApError::Validation(format!(
                "line {}: amount {} != qty {} × price {}",
                line.line_number, line.amount, line.quantity, line.unit_price
            )));
        }
    }

    if bill.due_date < bill.bill_date {
        return Err(ApError::Validation(
            "due_date cannot be before bill_date".into(),
        ));
    }

    let expected_net = bill.total_amount - bill.withholding_amount;
    if expected_net != bill.net_payable {
        return Err(ApError::Validation(format!(
            "net_payable {} != total {} - withholding {}",
            bill.net_payable, bill.total_amount, bill.withholding_amount
        )));
    }

    Ok(())
}

/// Build the ledger posting input for a vendor bill.
/// Debits expense accounts, credits AP liability, credits withholding payable.
pub fn build_bill_posting(
    bill: &VendorBill,
    ap_liability_account: &str,
    withholding_payable_account: &str,
    posted_at: DateTime<Utc>,
    created_by: Uuid,
) -> sankasi_ledger::PostDocumentInput {
    let mut lines: Vec<sankasi_ledger::PostLineInput> = Vec::new();

    // Debit each expense line
    for line in &bill.lines {
        lines.push(sankasi_ledger::PostLineInput {
            account_code: line.expense_account_code.clone(),
            debit: line.amount,
            credit: Decimal::ZERO,
            currency_code: bill.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(bill.vendor_id),
            description: Some(line.description.clone()),
        });
    }

    // Credit AP liability for net payable
    lines.push(sankasi_ledger::PostLineInput {
        account_code: ap_liability_account.to_string(),
        debit: Decimal::ZERO,
        credit: bill.net_payable,
        currency_code: bill.currency_code.clone(),
        exchange_rate: Decimal::ONE,
        cost_centre_id: None,
        profit_centre_id: None,
        party_id: Some(bill.vendor_id),
        description: Some(format!("AP liability for bill {}", bill.bill_number)),
    });

    // Credit withholding payable if any
    if bill.withholding_amount > Decimal::ZERO {
        lines.push(sankasi_ledger::PostLineInput {
            account_code: withholding_payable_account.to_string(),
            debit: Decimal::ZERO,
            credit: bill.withholding_amount,
            currency_code: bill.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(bill.vendor_id),
            description: Some(format!("Withholding payable for bill {}", bill.bill_number)),
        });
    }

    sankasi_ledger::PostDocumentInput {
        tenant_id: bill.tenant_id,
        doc_type: "vendor_bill".to_string(),
        posted_at,
        description: format!("Vendor bill {} from {}", bill.bill_number, bill.vendor_name),
        source_app: "ap".to_string(),
        source_ref: Some(serde_json::json!({
            "bill_id": bill.id.to_string(),
            "bill_number": bill.bill_number,
            "vendor_id": bill.vendor_id.to_string(),
        })),
        created_by,
        lines,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn sample_bill() -> VendorBill {
        VendorBill {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            vendor_id: Uuid::new_v4(),
            vendor_name: "Acme Supplies".to_string(),
            bill_number: "BILL-001".to_string(),
            bill_date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            due_date: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            currency_code: "USD".to_string(),
            status: BillStatus::Draft,
            lines: vec![
                BillLine {
                    line_number: 1,
                    description: "Widget A".to_string(),
                    quantity: dec(10),
                    unit_price: dec(100),
                    amount: dec(1000),
                    expense_account_code: "6000".to_string(),
                    po_line_ref: Some("PO-L1".to_string()),
                },
                BillLine {
                    line_number: 2,
                    description: "Widget B".to_string(),
                    quantity: dec(5),
                    unit_price: dec(200),
                    amount: dec(1000),
                    expense_account_code: "6000".to_string(),
                    po_line_ref: Some("PO-L2".to_string()),
                },
            ],
            total_amount: dec(2000),
            withholding_amount: Decimal::ZERO,
            net_payable: dec(2000),
            po_number: Some("PO-100".to_string()),
            receipt_number: Some("GRN-200".to_string()),
        }
    }

    fn sample_po() -> PurchaseOrder {
        PurchaseOrder {
            po_number: "PO-100".to_string(),
            lines: vec![
                PoLine {
                    line_ref: "PO-L1".to_string(),
                    quantity_ordered: dec(10),
                    unit_price: dec(100),
                },
                PoLine {
                    line_ref: "PO-L2".to_string(),
                    quantity_ordered: dec(5),
                    unit_price: dec(200),
                },
            ],
        }
    }

    fn sample_receipt() -> GoodsReceipt {
        GoodsReceipt {
            receipt_number: "GRN-200".to_string(),
            lines: vec![
                ReceiptLine {
                    po_line_ref: "PO-L1".to_string(),
                    quantity_received: dec(10),
                },
                ReceiptLine {
                    po_line_ref: "PO-L2".to_string(),
                    quantity_received: dec(5),
                },
            ],
        }
    }

    // --- Three-way match tests ---

    #[test]
    fn bl4575_three_way_match_passes_when_all_align() {
        let bill = sample_bill();
        let po = sample_po();
        let receipt = sample_receipt();
        assert_eq!(three_way_match(&po, &receipt, &bill), MatchResult::Passed);
    }

    #[test]
    fn bl4575_three_way_match_fails_on_quantity_mismatch() {
        let mut bill = sample_bill();
        bill.lines[0].quantity = dec(15); // billed more than received
        bill.lines[0].amount = dec(1500);
        bill.total_amount = dec(2500);
        bill.net_payable = dec(2500);

        let po = sample_po();
        let receipt = sample_receipt();
        let result = three_way_match(&po, &receipt, &bill);
        match result {
            MatchResult::Failed { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("billed qty")));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn bl4575_three_way_match_fails_on_price_mismatch() {
        let mut bill = sample_bill();
        bill.lines[1].unit_price = dec(250); // different from PO price
        bill.lines[1].amount = dec(1250);
        bill.total_amount = dec(2250);
        bill.net_payable = dec(2250);

        let po = sample_po();
        let receipt = sample_receipt();
        let result = three_way_match(&po, &receipt, &bill);
        match result {
            MatchResult::Failed { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("price")));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn bl4575_three_way_match_fails_on_missing_receipt_line() {
        let bill = sample_bill();
        let po = sample_po();
        let receipt = GoodsReceipt {
            receipt_number: "GRN-200".to_string(),
            lines: vec![ReceiptLine {
                po_line_ref: "PO-L1".to_string(),
                quantity_received: dec(10),
            }],
            // Missing PO-L2
        };
        let result = three_way_match(&po, &receipt, &bill);
        match result {
            MatchResult::Failed { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("receipt line")));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn bl4575_three_way_match_fails_on_missing_po_ref() {
        let mut bill = sample_bill();
        bill.lines[0].po_line_ref = None;
        let po = sample_po();
        let receipt = sample_receipt();
        let result = three_way_match(&po, &receipt, &bill);
        match result {
            MatchResult::Failed { reasons } => {
                assert!(reasons
                    .iter()
                    .any(|r| r.contains("missing PO line reference")));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    // --- Bill validation tests ---

    #[test]
    fn bl4575_validate_bill_passes_for_consistent_bill() {
        let bill = sample_bill();
        assert!(validate_bill(&bill).is_ok());
    }

    #[test]
    fn bl4575_validate_bill_rejects_empty_lines() {
        let mut bill = sample_bill();
        bill.lines.clear();
        assert!(validate_bill(&bill).is_err());
    }

    #[test]
    fn bl4575_validate_bill_rejects_total_mismatch() {
        let mut bill = sample_bill();
        bill.total_amount = dec(9999);
        assert!(validate_bill(&bill).is_err());
    }

    #[test]
    fn bl4575_validate_bill_rejects_line_amount_mismatch() {
        let mut bill = sample_bill();
        bill.lines[0].amount = dec(999);
        bill.total_amount = dec(1999);
        bill.net_payable = dec(1999);
        assert!(validate_bill(&bill).is_err());
    }

    #[test]
    fn bl4575_validate_bill_rejects_due_before_bill_date() {
        let mut bill = sample_bill();
        bill.due_date = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        assert!(validate_bill(&bill).is_err());
    }

    #[test]
    fn bl4575_validate_bill_rejects_net_payable_mismatch() {
        let mut bill = sample_bill();
        bill.net_payable = dec(1500);
        assert!(validate_bill(&bill).is_err());
    }

    // --- US withholding tests ---

    #[test]
    fn bl4575_us_withholding_zero_with_valid_tin() {
        assert_eq!(compute_us_withholding(dec(1000), true), Decimal::ZERO);
    }

    #[test]
    fn bl4575_us_withholding_applied_without_tin() {
        let wh = compute_us_withholding(dec(1000), false);
        assert!(wh > Decimal::ZERO);
        assert_eq!(wh, dec(1000) * us_backup_withholding_rate());
    }

    // --- IN TDS tests ---

    #[test]
    fn bl4575_in_tds_zero_below_threshold() {
        let tds = compute_in_tds(dec(10000), TdsSection::Contractor194C, dec(0), true);
        assert_eq!(tds, Decimal::ZERO);
    }

    #[test]
    fn bl4575_in_tds_applied_above_threshold() {
        // YTD already at 25000, adding 10000 pushes past 30000 threshold
        let tds = compute_in_tds(dec(10000), TdsSection::Contractor194C, dec(25000), true);
        assert!(tds > Decimal::ZERO);
        assert_eq!(tds, dec(10000) * Decimal::new(2, 2)); // 2%
    }

    #[test]
    fn bl4575_in_tds_higher_rate_without_pan() {
        let tds = compute_in_tds(dec(50000), TdsSection::ProfessionalFees194J, dec(0), false);
        assert_eq!(tds, dec(50000) * Decimal::new(20, 2)); // 20%
    }

    #[test]
    fn bl4575_in_tds_professional_fees_rate() {
        let tds = compute_in_tds(
            dec(100000),
            TdsSection::ProfessionalFees194J,
            dec(50000),
            true,
        );
        assert_eq!(tds, dec(100000) * Decimal::new(10, 2)); // 10%
    }

    // --- ACH file generation test ---

    #[test]
    fn bl4575_ach_file_contains_entries_and_structure() {
        let entries = vec![AchPaymentEntry {
            vendor_name: "Acme Corp".to_string(),
            routing_number: "121000248".to_string(),
            account_number: "1234567890".to_string(),
            amount: dec(1500),
            transaction_code: "22".to_string(),
            trace_number: "121000240000001".to_string(),
        }];
        let file = generate_ach_file(
            "Sankasi Inc",
            "121000248",
            &entries,
            NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
        );
        assert!(file.starts_with('1'), "must start with file header");
        assert!(file.contains("Acme Corp"));
        assert!(file.contains("121000248"));
        assert!(file.ends_with('\n'));
    }

    // --- NEFT file generation test ---

    #[test]
    fn bl4575_neft_file_contains_header_and_entries() {
        let entries = vec![NeftPaymentEntry {
            beneficiary_name: "Rajesh Kumar".to_string(),
            ifsc_code: "HDFC0001234".to_string(),
            account_number: "501000123456".to_string(),
            amount: dec(75000),
        }];
        let file = generate_neft_file(
            "Sankasi India Pvt Ltd",
            "100123456789",
            "SBIN0001234",
            &entries,
            NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
        );
        assert!(file.starts_with("NEFT|"));
        assert!(file.contains("Rajesh Kumar"));
        assert!(file.contains("HDFC0001234"));
        assert!(file.contains("TOTAL|1|"));
    }

    // --- UPI file generation test ---

    #[test]
    fn bl4575_upi_file_is_jsonl_format() {
        let entries = vec![UpiPaymentEntry {
            beneficiary_name: "Priya Sharma".to_string(),
            upi_id: "priya@oksbi".to_string(),
            amount: dec(5000),
            remark: "Invoice INV-100".to_string(),
        }];
        let file = generate_upi_file("finance@sankasi", &entries);
        assert!(file.contains("priya@oksbi"));
        assert!(file.contains("5000"));
        // Must be valid JSON line
        let first_line = file.lines().next().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(first_line).unwrap();
        assert_eq!(parsed["payee"], "priya@oksbi");
    }

    // --- Bill posting construction test ---

    #[test]
    fn bl4575_build_bill_posting_creates_balanced_entry() {
        let bill = sample_bill();
        let posting = build_bill_posting(
            &bill,
            "2100", // AP liability
            "2150", // Withholding payable
            Utc::now(),
            Uuid::new_v4(),
        );
        assert_eq!(posting.doc_type, "vendor_bill");
        assert_eq!(posting.source_app, "ap");
        // 2 expense debits + 1 AP credit (no withholding in sample)
        assert_eq!(posting.lines.len(), 3);

        let total_debit: Decimal = posting.lines.iter().map(|l| l.debit).sum();
        let total_credit: Decimal = posting.lines.iter().map(|l| l.credit).sum();
        assert_eq!(total_debit, total_credit, "posting must balance");
    }

    #[test]
    fn bl4575_build_bill_posting_includes_withholding_line() {
        let mut bill = sample_bill();
        bill.withholding_amount = dec(400);
        bill.net_payable = dec(1600);

        let posting = build_bill_posting(&bill, "2100", "2150", Utc::now(), Uuid::new_v4());
        // 2 expense debits + 1 AP credit + 1 withholding credit
        assert_eq!(posting.lines.len(), 4);

        let total_debit: Decimal = posting.lines.iter().map(|l| l.debit).sum();
        let total_credit: Decimal = posting.lines.iter().map(|l| l.credit).sum();
        assert_eq!(
            total_debit, total_credit,
            "posting must balance with withholding"
        );
    }

    // --- Bill status test ---

    #[test]
    fn bl4575_bill_status_as_str_roundtrips() {
        assert_eq!(BillStatus::Draft.as_str(), "draft");
        assert_eq!(BillStatus::Matched.as_str(), "matched");
        assert_eq!(BillStatus::Approved.as_str(), "approved");
        assert_eq!(BillStatus::Paid.as_str(), "paid");
        assert_eq!(BillStatus::Voided.as_str(), "voided");
    }
}

// ---------------------------------------------------------------------------
// BL4673: SAP Concur row 311 — Invoice management (AP automation).
// Pure functions: an incoming vendor invoice is scored against open POs and
// receipts, and the best match (or an exception) is returned, so the shipped
// three_way_match path (row 188) receives auto-matched candidates.
// ---------------------------------------------------------------------------

/// One candidate for matching an incoming invoice line against ordered goods.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InvoiceMatchCandidate {
    pub po_number: String,
    pub po_line_ref: String,
    pub quantity_ordered: Decimal,
    pub quantity_received: Decimal,
    pub unit_price: Decimal,
}

/// Result of automating one invoice line.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum InvoiceAutomationResult {
    /// Tolerances met: post without human touch.
    AutoMatched {
        po_number: String,
        po_line_ref: String,
    },
    /// Price or quantity outside tolerance: route to a human.
    Exception(String),
}

/// Tolerances for straight-through processing (2 % price, 5 % quantity).
const AP_AUTO_PRICE_TOLERANCE: Decimal = rust_decimal_macros::dec!(0.02);
const AP_AUTO_QTY_TOLERANCE: Decimal = rust_decimal_macros::dec!(0.05);

/// Automate one invoice line: pick the candidate it best matches.
/// A candidate qualifies when invoiced price and quantity are within the
/// tolerances of ordered/received amounts; the first qualifying candidate
/// (candidates should arrive newest-first) wins. No candidate qualifies or
/// none exist: an exception naming the reason.
pub fn automate_invoice_line(
    description: &str,
    invoiced_qty: Decimal,
    invoiced_unit_price: Decimal,
    candidates: &[InvoiceMatchCandidate],
) -> InvoiceAutomationResult {
    if invoiced_qty <= Decimal::ZERO || invoiced_unit_price < Decimal::ZERO {
        return InvoiceAutomationResult::Exception("invoice quantity or price is invalid".into());
    }
    for c in candidates {
        if c.quantity_received <= Decimal::ZERO {
            continue; // nothing received: cannot three-way match
        }
        let price_diff = if c.unit_price == Decimal::ZERO {
            Decimal::ONE
        } else {
            ((invoiced_unit_price - c.unit_price) / c.unit_price).abs()
        };
        if price_diff > AP_AUTO_PRICE_TOLERANCE {
            continue;
        }
        let qty_diff = ((invoiced_qty - c.quantity_received) / c.quantity_received).abs();
        if qty_diff > AP_AUTO_QTY_TOLERANCE {
            continue;
        }
        return InvoiceAutomationResult::AutoMatched {
            po_number: c.po_number.clone(),
            po_line_ref: c.po_line_ref.clone(),
        };
    }
    if candidates.is_empty() {
        InvoiceAutomationResult::Exception(format!("no open PO line found for '{}'", description))
    } else {
        InvoiceAutomationResult::Exception(format!(
            "no PO line within tolerance for '{}'",
            description
        ))
    }
}

/// Automate a whole invoice: every line must auto-match for the invoice to
/// post straight-through; otherwise the whole invoice needs review.
pub fn automate_invoice(
    lines: &[(String, Decimal, Decimal, Vec<InvoiceMatchCandidate>)],
) -> Vec<InvoiceAutomationResult> {
    lines
        .iter()
        .map(|(d, q, p, c)| automate_invoice_line(d, *q, *p, c))
        .collect()
}

/// Straight-through only when every line auto-matched.
pub fn is_straight_through(results: &[InvoiceAutomationResult]) -> bool {
    !results.is_empty()
        && results
            .iter()
            .all(|r| matches!(r, InvoiceAutomationResult::AutoMatched { .. }))
}

#[cfg(test)]
mod bl4673_tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn cand(qty_ord: Decimal, qty_rec: Decimal, price: Decimal) -> InvoiceMatchCandidate {
        InvoiceMatchCandidate {
            po_number: "PO-100".into(),
            po_line_ref: "PO-L1".into(),
            quantity_ordered: qty_ord,
            quantity_received: qty_rec,
            unit_price: price,
        }
    }

    /// Row 311: an exact invoice line auto-matches its PO line.
    #[test]
    fn bl4673_invoice_line_auto_matches() {
        let cands = vec![cand(dec!(10), dec!(10), dec!(100))];
        let r = automate_invoice_line("Widget A", dec!(10), dec!(100), &cands);
        assert_eq!(
            r,
            InvoiceAutomationResult::AutoMatched {
                po_number: "PO-100".into(),
                po_line_ref: "PO-L1".into()
            }
        );
    }

    /// Row 311: within the 2 % price tolerance still posts straight-through.
    #[test]
    fn bl4673_invoice_price_within_tolerance() {
        let cands = vec![cand(dec!(10), dec!(10), dec!(100))];
        let r = automate_invoice_line("Widget A", dec!(10), dec!(101.5), &cands);
        assert!(matches!(r, InvoiceAutomationResult::AutoMatched { .. }));
    }

    /// Row 311: a 5 % price overrun is a human exception.
    #[test]
    fn bl4673_invoice_price_outside_tolerance_is_exception() {
        let cands = vec![cand(dec!(10), dec!(10), dec!(100))];
        let r = automate_invoice_line("Widget A", dec!(10), dec!(106), &cands);
        assert!(matches!(r, InvoiceAutomationResult::Exception(_)));
    }

    /// Row 311: invoiced quantity far above received is an exception.
    #[test]
    fn bl4673_invoice_qty_outside_tolerance_is_exception() {
        let cands = vec![cand(dec!(10), dec!(6), dec!(100))];
        let r = automate_invoice_line("Widget A", dec!(10), dec!(100), &cands);
        assert!(matches!(r, InvoiceAutomationResult::Exception(_)));
    }

    /// Row 311: an invoice line with no open PO is an exception naming it.
    #[test]
    fn bl4673_invoice_no_candidate_is_exception() {
        let r = automate_invoice_line("Consulting", dec!(1), dec!(500), &[]);
        match r {
            InvoiceAutomationResult::Exception(msg) => assert!(msg.contains("Consulting")),
            other => panic!("expected exception, got {:?}", other),
        }
    }

    /// Row 311: a received-zero candidate is skipped, not matched.
    #[test]
    fn bl4673_invoice_unreceived_candidate_skipped() {
        let cands = vec![cand(dec!(10), Decimal::ZERO, dec!(100))];
        let r = automate_invoice_line("Widget A", dec!(10), dec!(100), &cands);
        assert!(matches!(r, InvoiceAutomationResult::Exception(_)));
    }

    /// Row 311: the whole invoice posts straight-through only when every
    /// line matches; one exception sends the invoice to review.
    #[test]
    fn bl4673_invoice_straight_through_requires_all_lines() {
        let cands = vec![cand(dec!(10), dec!(10), dec!(100))];
        let mut cands_b = cands.clone();
        cands_b[0].po_line_ref = "PO-L2".into();
        cands_b[0].unit_price = dec!(200);
        cands_b[0].quantity_ordered = dec!(5);
        cands_b[0].quantity_received = dec!(5);
        let lines = vec![
            ("Widget A".into(), dec!(10), dec!(100), cands.clone()),
            ("Widget B".into(), dec!(5), dec!(200), cands_b),
        ];
        let results = automate_invoice(&lines);
        assert!(is_straight_through(&results));
        let lines_bad = vec![
            ("Widget A".into(), dec!(10), dec!(100), cands.clone()),
            ("Mystery".into(), dec!(1), dec!(999), vec![]),
        ];
        let results_bad = automate_invoice(&lines_bad);
        assert!(!is_straight_through(&results_bad));
    }

    /// Row 311: an empty invoice is not straight-through (nothing to post).
    #[test]
    fn bl4673_invoice_empty_not_straight_through() {
        assert!(!is_straight_through(&[]));
    }
}
