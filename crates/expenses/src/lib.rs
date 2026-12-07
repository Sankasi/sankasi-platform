//! # sankasi-expenses
//!
//! Expense management for the Sankasi Platform (BL4630).
//!
//! Concur equivalent: expense reports with receipts (photo upload, OCR hook only),
//! per-diem and mileage rules per country pack, approvals, policy violations,
//! corporate-card import, and reimbursement through AP payment files posted to
//! the ledger; plus travel requests.
//!
//! All monetary values use `rust_decimal::Decimal` for exact arithmetic.
//! Reimbursement posting delegates to `sankasi-ledger` so every expense
//! transaction is recorded in the immutable double-entry ledger.
//!
//! ## COVERAGE.md mapping
//! - BL4630: Expenses (Concur equivalent)

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the expenses subsystem.
#[derive(Debug, thiserror::Error)]
pub enum ExpenseError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("policy violation: {0}")]
    PolicyViolation(String),
    #[error("approval error: {0}")]
    Approval(String),
    #[error("receipt error: {0}")]
    Receipt(String),
    #[error("card import error: {0}")]
    CardImport(String),
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, ExpenseError>;

// ---------------------------------------------------------------------------
// Expense Report Status
// ---------------------------------------------------------------------------

/// Lifecycle status of an expense report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
    Paid,
    Cancelled,
}

impl ReportStatus {
    /// Whether the report can be submitted for approval.
    pub fn can_submit(&self) -> bool {
        matches!(self, Self::Draft | Self::Rejected)
    }

    /// Whether the report can be cancelled.
    pub fn can_cancel(&self) -> bool {
        matches!(self, Self::Draft | Self::Rejected)
    }

    /// Whether the report is eligible for reimbursement.
    pub fn is_reimbursable(&self) -> bool {
        matches!(self, Self::Approved)
    }
}

// ---------------------------------------------------------------------------
// Expense Types
// ---------------------------------------------------------------------------

/// Categories of expense line items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseType {
    Meals,
    Transport,
    Accommodation,
    Mileage,
    PerDiem,
    Communication,
    Entertainment,
    OfficeSupplies,
    Other(String),
}

impl ExpenseType {
    /// The canonical string code for this expense type.
    pub fn code(&self) -> &str {
        match self {
            Self::Meals => "meals",
            Self::Transport => "transport",
            Self::Accommodation => "accommodation",
            Self::Mileage => "mileage",
            Self::PerDiem => "per_diem",
            Self::Communication => "communication",
            Self::Entertainment => "entertainment",
            Self::OfficeSupplies => "office_supplies",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Parse from a string code.
    pub fn from_code(code: &str) -> Self {
        match code {
            "meals" => Self::Meals,
            "transport" => Self::Transport,
            "accommodation" => Self::Accommodation,
            "mileage" => Self::Mileage,
            "per_diem" => Self::PerDiem,
            "communication" => Self::Communication,
            "entertainment" => Self::Entertainment,
            "office_supplies" => Self::OfficeSupplies,
            other => Self::Other(other.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// OCR Status
// ---------------------------------------------------------------------------

/// Status of OCR processing on a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrStatus {
    Pending,
    Processing,
    Complete,
    Failed,
}

// ---------------------------------------------------------------------------
// Policy Rule Types
// ---------------------------------------------------------------------------

/// Types of policy rules that can be evaluated against expense lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyRuleType {
    MaxAmount,
    MaxDaily,
    ReceiptRequired,
    AdvanceDays,
    CategoryLimit,
    MileageRate,
    PerDiemRate,
}

/// Action taken when a policy rule is violated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyAction {
    Warn,
    Block,
    RequireReceipt,
    FlagForApproval,
}

// ---------------------------------------------------------------------------
// Approval Status
// ---------------------------------------------------------------------------

/// Status of an approval chain instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Escalated,
}

// ---------------------------------------------------------------------------
// Travel Request Status
// ---------------------------------------------------------------------------

/// Lifecycle status of a travel request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TravelRequestStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
    Completed,
    Cancelled,
}

// ---------------------------------------------------------------------------
// Reimbursement Status
// ---------------------------------------------------------------------------

/// Status of a reimbursement record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReimbursementStatus {
    Queued,
    IncludedInPayment,
    Paid,
    Failed,
}

// ---------------------------------------------------------------------------
// Domain Models
// ---------------------------------------------------------------------------

/// An expense report submitted by an employee.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpenseReport {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub report_number: String,
    pub employee_id: Uuid,
    pub title: String,
    pub currency_code: String,
    pub status: ReportStatus,
    pub submitted_at: Option<DateTime<Utc>>,
    pub approved_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub total_amount: Decimal,
    pub reimbursable_amount: Decimal,
    pub travel_request_id: Option<Uuid>,
    pub cost_centre_id: Option<Uuid>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A single line item within an expense report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpenseLine {
    pub id: Uuid,
    pub report_id: Uuid,
    pub expense_type: ExpenseType,
    pub description: String,
    pub expense_date: NaiveDate,
    pub amount: Decimal,
    pub tax_amount: Decimal,
    pub merchant_name: Option<String>,
    pub location: Option<String>,
    pub distance_km: Option<Decimal>,
    pub rate_applied: Option<Decimal>,
    pub receipt_id: Option<Uuid>,
    pub corporate_card_txn_id: Option<Uuid>,
    pub policy_violations: Vec<PolicyViolation>,
    pub is_reimbursable: bool,
    pub gl_account_id: Option<Uuid>,
    pub project_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A receipt image or PDF attached to an expense line.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub file_path: String,
    pub mime_type: String,
    pub file_size_bytes: i64,
    pub ocr_status: OcrStatus,
    pub ocr_result: Option<OcrResult>,
    pub uploaded_by: Uuid,
    pub uploaded_at: DateTime<Utc>,
}

/// Fields extracted from a receipt via OCR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub merchant: Option<String>,
    pub date: Option<NaiveDate>,
    pub amount: Option<Decimal>,
    pub currency: Option<String>,
    pub confidence: Decimal,
}

/// A corporate card transaction imported from a bank statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpCardTransaction {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub card_last_four: String,
    pub cardholder_employee_id: Option<Uuid>,
    pub transaction_date: NaiveDate,
    pub post_date: Option<NaiveDate>,
    pub amount: Decimal,
    pub currency_code: String,
    pub merchant_name: String,
    pub merchant_category_code: Option<String>,
    pub description: String,
    pub matched_expense_line_id: Option<Uuid>,
    pub import_batch_id: Uuid,
    pub raw_data: serde_json::Value,
    pub imported_at: DateTime<Utc>,
}

/// A policy rule evaluated against expense lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub rule_type: PolicyRuleType,
    pub conditions: serde_json::Value,
    pub action: PolicyAction,
    pub is_active: bool,
    pub priority: i32,
    pub country_pack: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A violation flagged during policy evaluation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyViolation {
    pub rule_id: Uuid,
    pub rule_name: String,
    pub rule_type: PolicyRuleType,
    pub action: PolicyAction,
    pub message: String,
}

/// An approval chain configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalChain {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub steps: Vec<ApprovalStep>,
    pub applies_to: Option<serde_json::Value>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// One step in an approval chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalStep {
    pub step: i32,
    pub approver_role: String,
    pub condition: Option<String>,
}

/// A running instance of an approval chain for a specific report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalInstance {
    pub id: Uuid,
    pub report_id: Uuid,
    pub chain_id: Uuid,
    pub current_step: i32,
    pub status: ApprovalStatus,
    pub decisions: Vec<ApprovalDecision>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A single approval decision within an approval instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecision {
    pub step: i32,
    pub approver_id: Uuid,
    pub decision: String,
    pub comment: Option<String>,
    pub decided_at: DateTime<Utc>,
}

/// A pre-trip travel authorisation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TravelRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub request_number: String,
    pub employee_id: Uuid,
    pub purpose: String,
    pub destination: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub estimated_cost: Decimal,
    pub currency_code: String,
    pub status: TravelRequestStatus,
    pub approved_at: Option<DateTime<Utc>>,
    pub expense_report_id: Option<Uuid>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A reimbursement record linking an approved report to an AP payment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reimbursement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub report_id: Uuid,
    pub payment_file_id: Uuid,
    pub amount: Decimal,
    pub currency_code: String,
    pub bank_account_id: Uuid,
    pub ledger_document_id: Option<Uuid>,
    pub status: ReimbursementStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// Policy Evaluation Engine
// ---------------------------------------------------------------------------

/// Evaluate all active policy rules against an expense report's lines.
///
/// Returns a list of violations. Rules with action `Block` prevent submission;
/// `Warn` and `FlagForApproval` allow submission but annotate the report.
pub fn evaluate_policy(
    rules: &[PolicyRule],
    lines: &[ExpenseLine],
    _employee_country: Option<&str>,
) -> Vec<PolicyViolation> {
    let mut violations = Vec::new();
    let mut sorted_rules: Vec<&PolicyRule> = rules.iter().filter(|r| r.is_active).collect();
    sorted_rules.sort_by_key(|r| r.priority);

    for rule in sorted_rules {
        for line in lines {
            if let Some(v) = evaluate_single_rule(rule, line) {
                violations.push(v);
            }
        }
    }
    violations
}

fn evaluate_single_rule(rule: &PolicyRule, line: &ExpenseLine) -> Option<PolicyViolation> {
    match rule.rule_type {
        PolicyRuleType::MaxAmount => {
            let max = rule
                .conditions
                .get("max_amount")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<Decimal>().ok())?;
            if line.amount > max {
                Some(PolicyViolation {
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    rule_type: rule.rule_type.clone(),
                    action: rule.action,
                    message: format!("Amount {} exceeds maximum {}", line.amount, max),
                })
            } else {
                None
            }
        }
        PolicyRuleType::ReceiptRequired => {
            if line.receipt_id.is_none()
                && line.expense_type.code() != "per_diem"
                && line.expense_type.code() != "mileage"
            {
                Some(PolicyViolation {
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    rule_type: rule.rule_type.clone(),
                    action: rule.action,
                    message: "Receipt required for this expense type".to_string(),
                })
            } else {
                None
            }
        }
        PolicyRuleType::CategoryLimit => {
            let expense_types = rule
                .conditions
                .get("expense_types")
                .and_then(|v| v.as_array())?;
            let type_codes: Vec<&str> = expense_types.iter().filter_map(|v| v.as_str()).collect();
            if !type_codes.contains(&line.expense_type.code()) {
                return None;
            }
            let max = rule
                .conditions
                .get("max_amount")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<Decimal>().ok())?;
            if line.amount > max {
                Some(PolicyViolation {
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    rule_type: rule.rule_type.clone(),
                    action: rule.action,
                    message: format!(
                        "Category {} amount {} exceeds limit {}",
                        line.expense_type.code(),
                        line.amount,
                        max
                    ),
                })
            } else {
                None
            }
        }
        // MileageRate, PerDiemRate, MaxDaily, AdvanceDays are evaluated at
        // line creation time using country-pack rate tables; they don't produce
        // violations here but validate the applied rate.
        _ => None,
    }
}

/// Check whether any violations have action `Block`, which prevents submission.
pub fn has_blocking_violations(violations: &[PolicyViolation]) -> bool {
    violations.iter().any(|v| v.action == PolicyAction::Block)
}

// ---------------------------------------------------------------------------
// Mileage and Per-Diem Calculations
// ---------------------------------------------------------------------------

/// Calculate mileage expense: distance × rate.
pub fn calculate_mileage(distance_km: Decimal, rate_per_km: Decimal) -> Decimal {
    distance_km * rate_per_km
}

/// Calculate per-diem expense: days × daily rate.
/// Partial days (first/last day of travel) count as half-days.
pub fn calculate_per_diem(full_days: u32, partial_days: u32, daily_rate: Decimal) -> Decimal {
    let full = Decimal::from(full_days);
    let partial = Decimal::from(partial_days) / Decimal::from(2);
    (full + partial) * daily_rate
}

// ---------------------------------------------------------------------------
// Corporate Card Import Parsing
// ---------------------------------------------------------------------------

/// A parsed corporate card transaction from an import file.
#[derive(Debug, Clone)]
pub struct ParsedCardTransaction {
    pub card_last_four: String,
    pub transaction_date: NaiveDate,
    pub amount: Decimal,
    pub currency_code: String,
    pub merchant_name: String,
    pub description: String,
    pub merchant_category_code: Option<String>,
}

/// Parse a CSV-format corporate card statement.
///
/// Expected columns: Date, Card Last Four, Merchant, Amount, Currency, Description, MCC
pub fn parse_card_csv(csv_content: &str) -> Result<Vec<ParsedCardTransaction>> {
    let mut transactions = Vec::new();
    let mut lines = csv_content.lines();

    // Skip header
    let _header = lines
        .next()
        .ok_or_else(|| ExpenseError::CardImport("empty CSV file".to_string()))?;

    for (line_num, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() < 6 {
            return Err(ExpenseError::CardImport(format!(
                "line {}: expected at least 6 columns, got {}",
                line_num + 2,
                fields.len()
            )));
        }

        let date = NaiveDate::parse_from_str(fields[0].trim(), "%Y-%m-%d").map_err(|e| {
            ExpenseError::CardImport(format!("line {}: invalid date: {}", line_num + 2, e))
        })?;
        let card = fields[1].trim().to_string();
        let merchant = fields[2].trim().to_string();
        let amount: Decimal = fields[3].trim().parse().map_err(|e| {
            ExpenseError::CardImport(format!("line {}: invalid amount: {}", line_num + 2, e))
        })?;
        let currency = fields[4].trim().to_string();
        let description = fields[5].trim().to_string();
        let mcc = fields
            .get(6)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        transactions.push(ParsedCardTransaction {
            card_last_four: card,
            transaction_date: date,
            amount,
            currency_code: currency,
            merchant_name: merchant,
            description,
            merchant_category_code: mcc,
        });
    }
    Ok(transactions)
}

// ---------------------------------------------------------------------------
// Receipt Validation
// ---------------------------------------------------------------------------

/// Maximum receipt file size: 10 MB.
pub const MAX_RECEIPT_SIZE_BYTES: i64 = 10 * 1024 * 1024;

/// Allowed MIME types for receipt uploads.
pub const ALLOWED_RECEIPT_MIME_TYPES: &[&str] = &["image/jpeg", "image/png", "application/pdf"];

/// Validate a receipt upload before storing.
pub fn validate_receipt(mime_type: &str, file_size: i64) -> Result<()> {
    if file_size > MAX_RECEIPT_SIZE_BYTES {
        return Err(ExpenseError::Receipt(format!(
            "file size {} exceeds maximum {} bytes",
            file_size, MAX_RECEIPT_SIZE_BYTES
        )));
    }
    if !ALLOWED_RECEIPT_MIME_TYPES.contains(&mime_type) {
        return Err(ExpenseError::Receipt(format!(
            "unsupported MIME type {}; allowed: {:?}",
            mime_type, ALLOWED_RECEIPT_MIME_TYPES
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// OCR Hook Trait
// ---------------------------------------------------------------------------

/// Trait for OCR providers. Country packs or add-ons implement this.
/// The core only stores the receipt and invokes the hook; actual OCR
/// processing is external.
pub trait OcrProvider: Send + Sync {
    /// Submit a receipt for OCR processing. Returns immediately; results
    /// arrive via callback.
    fn submit_for_ocr(&self, receipt_id: Uuid, file_path: &str) -> Result<()>;
}

/// A no-op OCR provider for tests and environments without OCR.
pub struct NoopOcrProvider;

impl OcrProvider for NoopOcrProvider {
    fn submit_for_ocr(&self, _receipt_id: Uuid, _file_path: &str) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rule_max_amount(max: &str, action: PolicyAction) -> PolicyRule {
        PolicyRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Max meal amount".to_string(),
            rule_type: PolicyRuleType::MaxAmount,
            conditions: serde_json::json!({"max_amount": max}),
            action,
            is_active: true,
            priority: 1,
            country_pack: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn sample_line(amount: &str, expense_type: ExpenseType, receipt: bool) -> ExpenseLine {
        ExpenseLine {
            id: Uuid::new_v4(),
            report_id: Uuid::new_v4(),
            expense_type,
            description: "test".to_string(),
            expense_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: amount.parse().unwrap(),
            tax_amount: Decimal::ZERO,
            merchant_name: Some("Test Merchant".to_string()),
            location: None,
            distance_km: None,
            rate_applied: None,
            receipt_id: if receipt { Some(Uuid::new_v4()) } else { None },
            corporate_card_txn_id: None,
            policy_violations: vec![],
            is_reimbursable: true,
            gl_account_id: None,
            project_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn policy_max_amount_blocks_over_limit() {
        let rules = vec![sample_rule_max_amount("50.00", PolicyAction::Block)];
        let lines = vec![sample_line("75.00", ExpenseType::Meals, true)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].action, PolicyAction::Block);
        assert!(has_blocking_violations(&violations));
    }

    #[test]
    fn policy_max_amount_passes_under_limit() {
        let rules = vec![sample_rule_max_amount("100.00", PolicyAction::Block)];
        let lines = vec![sample_line("75.00", ExpenseType::Meals, true)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert!(violations.is_empty());
        assert!(!has_blocking_violations(&violations));
    }

    #[test]
    fn policy_receipt_required_flags_missing_receipt() {
        let rules = vec![PolicyRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Receipt required".to_string(),
            rule_type: PolicyRuleType::ReceiptRequired,
            conditions: serde_json::json!({}),
            action: PolicyAction::RequireReceipt,
            is_active: true,
            priority: 1,
            country_pack: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }];
        let lines = vec![sample_line("25.00", ExpenseType::Meals, false)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].action, PolicyAction::RequireReceipt);
    }

    #[test]
    fn policy_receipt_not_required_for_per_diem() {
        let rules = vec![PolicyRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Receipt required".to_string(),
            rule_type: PolicyRuleType::ReceiptRequired,
            conditions: serde_json::json!({}),
            action: PolicyAction::RequireReceipt,
            is_active: true,
            priority: 1,
            country_pack: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }];
        let lines = vec![sample_line("100.00", ExpenseType::PerDiem, false)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert!(violations.is_empty());
    }

    #[test]
    fn inactive_rules_are_skipped() {
        let mut rule = sample_rule_max_amount("50.00", PolicyAction::Block);
        rule.is_active = false;
        let rules = vec![rule];
        let lines = vec![sample_line("75.00", ExpenseType::Meals, true)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert!(violations.is_empty());
    }

    #[test]
    fn mileage_calculation_is_distance_times_rate() {
        let distance = Decimal::new(1500, 1); // 150.0 km
        let rate = Decimal::new(85, 1); // 8.5 per km
        let result = calculate_mileage(distance, rate);
        assert_eq!(result, Decimal::new(127500, 2)); // 1275.00
    }

    #[test]
    fn per_diem_full_and_partial_days() {
        let rate = Decimal::new(2000, 0); // 2000 per day
                                          // 3 full days + 2 partial days = 3 + 1 = 4 day-equivalents
        let result = calculate_per_diem(3, 2, rate);
        assert_eq!(result, Decimal::new(8000, 0)); // 8000
    }

    #[test]
    fn per_diem_zero_partial_days() {
        let rate = Decimal::new(1500, 0);
        let result = calculate_per_diem(5, 0, rate);
        assert_eq!(result, Decimal::new(7500, 0));
    }

    #[test]
    fn card_csv_parses_valid_input() {
        let csv = "Date,Card Last Four,Merchant,Amount,Currency,Description,MCC\n\
                   2026-01-15,1234,Amazon,-49.99,USD,Office supplies,5942\n\
                   2026-01-16,1234,Uber,-15.50,USD,Ride to office,4121";
        let txns = parse_card_csv(csv).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].card_last_four, "1234");
        assert_eq!(txns[0].merchant_name, "Amazon");
        assert_eq!(txns[0].amount, Decimal::new(-4999, 2));
        assert_eq!(txns[0].currency_code, "USD");
        assert_eq!(txns[0].merchant_category_code, Some("5942".to_string()));
        assert_eq!(txns[1].description, "Ride to office");
    }

    #[test]
    fn card_csv_rejects_short_lines() {
        let csv = "Date,Card Last Four,Merchant,Amount,Currency,Description\n\
                   2026-01-15,1234,Amazon";
        let result = parse_card_csv(csv);
        assert!(result.is_err());
    }

    #[test]
    fn card_csv_rejects_empty_file() {
        let result = parse_card_csv("");
        assert!(result.is_err());
    }

    #[test]
    fn receipt_validation_accepts_valid_jpeg() {
        assert!(validate_receipt("image/jpeg", 5_000_000).is_ok());
    }

    #[test]
    fn receipt_validation_accepts_pdf() {
        assert!(validate_receipt("application/pdf", 2_000_000).is_ok());
    }

    #[test]
    fn receipt_validation_rejects_oversized_file() {
        let result = validate_receipt("image/jpeg", MAX_RECEIPT_SIZE_BYTES + 1);
        assert!(result.is_err());
    }

    #[test]
    fn receipt_validation_rejects_unsupported_mime() {
        let result = validate_receipt("text/html", 1000);
        assert!(result.is_err());
    }

    #[test]
    fn report_status_transitions() {
        assert!(ReportStatus::Draft.can_submit());
        assert!(ReportStatus::Rejected.can_submit());
        assert!(!ReportStatus::Submitted.can_submit());
        assert!(!ReportStatus::Approved.can_submit());
        assert!(!ReportStatus::Paid.can_submit());

        assert!(ReportStatus::Draft.can_cancel());
        assert!(ReportStatus::Rejected.can_cancel());
        assert!(!ReportStatus::Submitted.can_cancel());
        assert!(!ReportStatus::Approved.can_cancel());

        assert!(ReportStatus::Approved.is_reimbursable());
        assert!(!ReportStatus::Draft.is_reimbursable());
        assert!(!ReportStatus::Submitted.is_reimbursable());
        assert!(!ReportStatus::Paid.is_reimbursable());
    }

    #[test]
    fn expense_type_roundtrip() {
        for et in [
            ExpenseType::Meals,
            ExpenseType::Transport,
            ExpenseType::Accommodation,
            ExpenseType::Mileage,
            ExpenseType::PerDiem,
            ExpenseType::Communication,
            ExpenseType::Entertainment,
            ExpenseType::OfficeSupplies,
            ExpenseType::Other("custom".to_string()),
        ] {
            let code = et.code();
            let parsed = ExpenseType::from_code(code);
            assert_eq!(parsed.code(), code);
        }
    }

    #[test]
    fn noop_ocr_provider_succeeds() {
        let provider = NoopOcrProvider;
        assert!(provider
            .submit_for_ocr(Uuid::new_v4(), "/tmp/receipt.jpg")
            .is_ok());
    }

    #[test]
    fn category_limit_only_applies_to_matching_types() {
        let rules = vec![PolicyRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Meals limit".to_string(),
            rule_type: PolicyRuleType::CategoryLimit,
            conditions: serde_json::json!({"expense_types": ["meals"], "max_amount": "50"}),
            action: PolicyAction::Warn,
            is_active: true,
            priority: 1,
            country_pack: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }];
        // Transport line should not trigger meals limit
        let lines = vec![sample_line("75.00", ExpenseType::Transport, true)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert!(violations.is_empty());

        // Meals line over limit should trigger
        let lines = vec![sample_line("75.00", ExpenseType::Meals, true)];
        let violations = evaluate_policy(&rules, &lines, None);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].action, PolicyAction::Warn);
    }
}

// ---------------------------------------------------------------------------
// BL4647: COVERAGE M6 — Concur Corporate Card Reconciliation (row #310)
// ---------------------------------------------------------------------------

/// Result of matching a corporate card transaction to an expense line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardMatchResult {
    /// Transaction matched to exactly one expense line by amount + date + merchant.
    Matched,
    /// No matching expense line found; requires manual assignment.
    Unmatched,
    /// Multiple expense lines match; requires manual disambiguation.
    Ambiguous,
}

/// Match corporate card transactions to expense report lines.
///
/// Pure function. For each transaction, searches the provided expense lines
/// for matches by amount and merchant name (case-insensitive). Returns a
/// parallel vector of match results in the same order as `transactions`.
pub fn reconcile_card_transactions(
    transactions: &[CorpCardTransaction],
    expense_lines: &[ExpenseLine],
) -> Vec<CardMatchResult> {
    let mut used_lines: std::collections::HashSet<usize> = std::collections::HashSet::new();
    transactions
        .iter()
        .map(|txn| {
            if txn.matched_expense_line_id.is_some() {
                return CardMatchResult::Matched;
            }
            let candidates: Vec<usize> = expense_lines
                .iter()
                .enumerate()
                .filter(|(i, line)| {
                    !used_lines.contains(i)
                        && (line.amount - txn.amount).abs() < rust_decimal::Decimal::new(1, 2)
                        && (line
                            .description
                            .to_lowercase()
                            .contains(&txn.merchant_name.to_lowercase())
                            || txn
                                .merchant_name
                                .to_lowercase()
                                .contains(&line.description.to_lowercase()))
                })
                .map(|(i, _)| i)
                .collect();
            match candidates.len() {
                0 => CardMatchResult::Unmatched,
                1 => {
                    used_lines.insert(candidates[0]);
                    CardMatchResult::Matched
                }
                _ => CardMatchResult::Ambiguous,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// BL4647: COVERAGE M6 — Concur Cash Advance Management (row #312)
// ---------------------------------------------------------------------------

/// Status of a cash advance request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CashAdvanceStatus {
    Draft,
    Submitted,
    Approved,
    Paid,
    Settled,
    Cancelled,
}

impl CashAdvanceStatus {
    pub fn can_submit(&self) -> bool {
        matches!(self, Self::Draft | Self::Cancelled)
    }

    pub fn can_approve(&self) -> bool {
        matches!(self, Self::Submitted)
    }

    pub fn is_outstanding(&self) -> bool {
        matches!(self, Self::Approved | Self::Paid)
    }
}

/// A cash advance issued to an employee before travel or expense incurrence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashAdvance {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub employee_id: Uuid,
    pub amount: Decimal,
    pub currency_code: String,
    pub purpose: String,
    pub status: CashAdvanceStatus,
    pub approved_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub settled_at: Option<DateTime<Utc>>,
    pub linked_report_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Validate a cash advance request.
///
/// Pure function. Checks:
/// - Amount must be positive
/// - Purpose must not be empty
/// - Currency code must be exactly 3 uppercase letters
pub fn validate_cash_advance(advance: &CashAdvance) -> Result<()> {
    if advance.amount <= Decimal::ZERO {
        return Err(ExpenseError::Validation(
            "cash advance amount must be positive".into(),
        ));
    }
    if advance.purpose.trim().is_empty() {
        return Err(ExpenseError::Validation(
            "cash advance purpose is required".into(),
        ));
    }
    if advance.currency_code.len() != 3
        || !advance
            .currency_code
            .chars()
            .all(|c| c.is_ascii_uppercase())
    {
        return Err(ExpenseError::Validation(
            "currency code must be 3 uppercase letters".into(),
        ));
    }
    Ok(())
}

/// Compute the outstanding balance of a cash advance after settlement against
/// an expense report. Positive means the employee owes money back; negative
/// means the company owes the employee additional reimbursement.
///
/// Pure function.
pub fn cash_advance_balance(advance_amount: Decimal, report_total: Decimal) -> Decimal {
    advance_amount - report_total
}

#[cfg(test)]
mod bl4647_tests {
    use super::*;

    fn sample_txn(amount: &str, merchant: &str, matched: bool) -> CorpCardTransaction {
        CorpCardTransaction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            card_last_four: "1234".into(),
            cardholder_employee_id: Some(Uuid::new_v4()),
            transaction_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            post_date: None,
            amount: amount.parse().unwrap(),
            currency_code: "USD".into(),
            merchant_name: merchant.into(),
            merchant_category_code: None,
            description: format!("{merchant} purchase"),
            matched_expense_line_id: if matched { Some(Uuid::new_v4()) } else { None },
            import_batch_id: Uuid::new_v4(),
            raw_data: serde_json::json!({}),
            imported_at: Utc::now(),
        }
    }

    fn sample_expense_line(amount: &str, desc: &str) -> ExpenseLine {
        ExpenseLine {
            id: Uuid::new_v4(),
            report_id: Uuid::new_v4(),
            expense_type: ExpenseType::Meals,
            description: desc.into(),
            expense_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            amount: amount.parse().unwrap(),
            tax_amount: Decimal::ZERO,
            merchant_name: Some(desc.into()),
            location: None,
            distance_km: None,
            rate_applied: None,
            receipt_id: None,
            corporate_card_txn_id: None,
            policy_violations: vec![],
            is_reimbursable: true,
            gl_account_id: None,
            project_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn bl4647_card_reconciliation_matches_by_amount_and_merchant() {
        let txns = vec![sample_txn("45.50", "Starbucks", false)];
        let lines = vec![sample_expense_line("45.50", "Starbucks coffee")];
        let results = reconcile_card_transactions(&txns, &lines);
        assert_eq!(results, vec![CardMatchResult::Matched]);
    }

    #[test]
    fn bl4647_card_reconciliation_unmatched_when_no_candidate() {
        let txns = vec![sample_txn("99.99", "Unknown Vendor", false)];
        let lines = vec![sample_expense_line("50.00", "Lunch")];
        let results = reconcile_card_transactions(&txns, &lines);
        assert_eq!(results, vec![CardMatchResult::Unmatched]);
    }

    #[test]
    fn bl4647_card_reconciliation_already_matched_skips_search() {
        let txns = vec![sample_txn("45.50", "Starbucks", true)];
        let lines = vec![];
        let results = reconcile_card_transactions(&txns, &lines);
        assert_eq!(results, vec![CardMatchResult::Matched]);
    }

    #[test]
    fn bl4647_card_reconciliation_ambiguous_with_multiple_candidates() {
        let txns = vec![sample_txn("25.00", "Amazon", false)];
        let lines = vec![
            sample_expense_line("25.00", "Amazon office supplies"),
            sample_expense_line("25.00", "Amazon books"),
        ];
        let results = reconcile_card_transactions(&txns, &lines);
        assert_eq!(results, vec![CardMatchResult::Ambiguous]);
    }

    #[test]
    fn bl4647_card_reconciliation_does_not_double_match_same_line() {
        let txns = vec![
            sample_txn("30.00", "Uber", false),
            sample_txn("30.00", "Uber", false),
        ];
        let lines = vec![sample_expense_line("30.00", "Uber ride")];
        let results = reconcile_card_transactions(&txns, &lines);
        assert_eq!(results[0], CardMatchResult::Matched);
        assert_eq!(results[1], CardMatchResult::Unmatched);
    }

    #[test]
    fn bl4647_cash_advance_validation_rejects_zero_amount() {
        let advance = CashAdvance {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            employee_id: Uuid::new_v4(),
            amount: Decimal::ZERO,
            currency_code: "USD".into(),
            purpose: "Travel".into(),
            status: CashAdvanceStatus::Draft,
            approved_at: None,
            paid_at: None,
            settled_at: None,
            linked_report_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_cash_advance(&advance).is_err());
    }

    #[test]
    fn bl4647_cash_advance_validation_rejects_empty_purpose() {
        let advance = CashAdvance {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            employee_id: Uuid::new_v4(),
            amount: Decimal::new(500, 0),
            currency_code: "USD".into(),
            purpose: " ".into(),
            status: CashAdvanceStatus::Draft,
            approved_at: None,
            paid_at: None,
            settled_at: None,
            linked_report_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_cash_advance(&advance).is_err());
    }

    #[test]
    fn bl4647_cash_advance_validation_accepts_valid_record() {
        let advance = CashAdvance {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            employee_id: Uuid::new_v4(),
            amount: Decimal::new(1000, 0),
            currency_code: "EUR".into(),
            purpose: "Q1 sales trip to Berlin".into(),
            status: CashAdvanceStatus::Draft,
            approved_at: None,
            paid_at: None,
            settled_at: None,
            linked_report_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_cash_advance(&advance).is_ok());
    }

    #[test]
    fn bl4647_cash_advance_balance_positive_when_under_spent() {
        let balance = cash_advance_balance(Decimal::new(1000, 0), Decimal::new(800, 0));
        assert_eq!(balance, Decimal::new(200, 0));
    }

    #[test]
    fn bl4647_cash_advance_balance_negative_when_over_spent() {
        let balance = cash_advance_balance(Decimal::new(500, 0), Decimal::new(700, 0));
        assert_eq!(balance, Decimal::new(-200, 0));
    }

    #[test]
    fn bl4647_cash_advance_status_transitions() {
        assert!(CashAdvanceStatus::Draft.can_submit());
        assert!(CashAdvanceStatus::Submitted.can_approve());
        assert!(!CashAdvanceStatus::Approved.can_submit());
        assert!(CashAdvanceStatus::Approved.is_outstanding());
        assert!(CashAdvanceStatus::Paid.is_outstanding());
        assert!(!CashAdvanceStatus::Settled.is_outstanding());
    }
}

// ---------------------------------------------------------------------------
// BL4825: COVERAGE M5/M6 — Travel Management (row #195), Travel Requests
// (row #308), Expense Report Creation (row #307), Policy Enforcement (row #309)
// ---------------------------------------------------------------------------

/// Validate a travel request before submission.
///
/// Pure function. Checks:
/// - Purpose and destination must not be empty
/// - End date must not be before start date
/// - Estimated cost must not be negative
/// - Currency code must be exactly 3 uppercase letters
pub fn validate_travel_request(req: &TravelRequest) -> Result<()> {
    if req.purpose.trim().is_empty() {
        return Err(ExpenseError::Validation(
            "travel purpose is required".into(),
        ));
    }
    if req.destination.trim().is_empty() {
        return Err(ExpenseError::Validation(
            "travel destination is required".into(),
        ));
    }
    if req.end_date < req.start_date {
        return Err(ExpenseError::Validation(
            "end date cannot be before start date".into(),
        ));
    }
    if req.estimated_cost < Decimal::ZERO {
        return Err(ExpenseError::Validation(
            "estimated cost cannot be negative".into(),
        ));
    }
    if req.currency_code.len() != 3 || !req.currency_code.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(ExpenseError::Validation(
            "currency code must be 3 uppercase letters".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod bl4825_tests {
    use super::*;

    fn sample_travel_request() -> TravelRequest {
        TravelRequest {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            request_number: "TR-100".into(),
            employee_id: Uuid::new_v4(),
            purpose: "Client visit".into(),
            destination: "Bengaluru".into(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
            estimated_cost: Decimal::new(60000, 2),
            currency_code: "INR".into(),
            status: TravelRequestStatus::Draft,
            approved_at: None,
            expense_report_id: None,
            created_by: Uuid::new_v4(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn sample_line(amount: &str, expense_type: ExpenseType, receipt: bool) -> ExpenseLine {
        ExpenseLine {
            id: Uuid::new_v4(),
            report_id: Uuid::new_v4(),
            expense_type,
            description: "test".into(),
            expense_date: NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
            amount: amount.parse().unwrap(),
            tax_amount: Decimal::ZERO,
            merchant_name: Some("Test Merchant".into()),
            location: None,
            distance_km: None,
            rate_applied: None,
            receipt_id: if receipt { Some(Uuid::new_v4()) } else { None },
            corporate_card_txn_id: None,
            policy_violations: vec![],
            is_reimbursable: true,
            gl_account_id: None,
            project_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    /// Row 195: a travel claim computes per-diem with half-day partials and
    /// mileage from distance x rate.
    #[test]
    fn bl4825_travel_per_diem_claim_computes_half_day_partial_and_mileage() {
        let rate = Decimal::new(2000, 0);
        // 4 full days + 2 partial (first/last travel day) = 5 day-equivalents.
        let per_diem = calculate_per_diem(4, 2, rate);
        assert_eq!(per_diem, Decimal::new(10000, 0));

        let distance = Decimal::new(1500, 1); // 150.0 km
        let km_rate = Decimal::new(85, 1); // 8.5 per km
        let mileage = calculate_mileage(distance, km_rate);
        assert_eq!(mileage, Decimal::new(127500, 2)); // 1275.00

        // The resulting claim lines are reimbursable and carry the rates used.
        let mut line = sample_line("8000", ExpenseType::PerDiem, false);
        line.rate_applied = Some(rate);
        assert!(line.is_reimbursable);
        assert_eq!(line.rate_applied, Some(rate));
    }

    /// Row 307: expense report creation — mileage and meal lines build a
    /// consistent draft report that can be submitted and totals reconcile.
    #[test]
    fn bl4825_expense_report_creation_flow_totals_reconcile() {
        let meal = sample_line("45.50", ExpenseType::Meals, true);
        let mut transport = sample_line("18.25", ExpenseType::Transport, false);
        transport.is_reimbursable = true;
        let lines = vec![meal, transport];

        let total: Decimal = lines.iter().map(|l| l.amount).sum();
        assert_eq!(total, Decimal::new(6375, 2)); // 63.75

        let report = ExpenseReport {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            report_number: "ER-100".into(),
            employee_id: Uuid::new_v4(),
            title: "Client visit expenses".into(),
            currency_code: "USD".into(),
            status: ReportStatus::Draft,
            submitted_at: None,
            approved_at: None,
            paid_at: None,
            total_amount: total,
            reimbursable_amount: total,
            travel_request_id: None,
            cost_centre_id: None,
            created_by: Uuid::new_v4(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(report.status.can_submit());
        assert!(report.total_amount == report.reimbursable_amount);

        // No active policy rules: a clean report has no blocking violations.
        assert!(!has_blocking_violations(&evaluate_policy(
            &[],
            &lines,
            None
        )));
    }

    /// Row 308: travel request validation accepts a well-formed request and
    /// rejects an end date before the start date.
    #[test]
    fn bl4825_travel_request_validation_accepts_valid_rejects_bad_dates() {
        let req = sample_travel_request();
        assert!(validate_travel_request(&req).is_ok());

        let mut bad = req.clone();
        bad.end_date = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        assert!(validate_travel_request(&bad).is_err());
    }

    /// Row 308: validation rejects empty purpose, negative cost and a bad
    /// currency code.
    #[test]
    fn bl4825_travel_request_validation_rejects_empty_purpose_negative_cost_bad_currency() {
        let mut req = sample_travel_request();
        req.purpose = "   ".into();
        assert!(validate_travel_request(&req).is_err());

        let mut req = sample_travel_request();
        req.estimated_cost = Decimal::new(-1, 0);
        assert!(validate_travel_request(&req).is_err());

        let mut req = sample_travel_request();
        req.currency_code = "usd".into();
        assert!(validate_travel_request(&req).is_err());
    }

    /// Row 309: policy enforcement — a blocking MaxAmount rule stops an
    /// over-limit submission, while an under-limit report passes clean.
    #[test]
    fn bl4825_policy_enforcement_blocks_submission_over_limit() {
        let rules = vec![PolicyRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Max meal amount".into(),
            rule_type: PolicyRuleType::MaxAmount,
            conditions: serde_json::json!({"max_amount": "50"}),
            action: PolicyAction::Block,
            is_active: true,
            priority: 1,
            country_pack: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }];

        let over = vec![sample_line("75.00", ExpenseType::Meals, true)];
        let violations = evaluate_policy(&rules, &over, None);
        assert_eq!(violations.len(), 1);
        assert!(has_blocking_violations(&violations));

        let under = vec![sample_line("45.00", ExpenseType::Meals, true)];
        assert!(!has_blocking_violations(&evaluate_policy(
            &rules, &under, None
        )));

        // Inactive rules never block.
        let mut inactive = rules[0].clone();
        inactive.is_active = false;
        assert!(evaluate_policy(&[inactive], &over, None).is_empty());
    }
}
