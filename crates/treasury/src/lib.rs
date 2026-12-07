//! # sankasi-treasury (BL4605, BL4652)
//!
//! SAP Treasury equivalent: bank accounts, statement import (CAMT.053, BAI2,
//! Indian bank CSV), auto-reconciliation rules against AR/AP open items, cash
//! position and 13-week forecast, FX exposure.
//!
//! BL4652 M7 coverage extensions:
//! - Row 339: Transaction manager (FX, money market, derivatives)
//! - Row 193: Joint venture accounting
//! - Row 98: Revenue recognition (ASC 606 / IFRS 15)

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use rust_decimal::MathematicalOps;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, TreasuryError>;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors from treasury operations.
#[derive(Debug, thiserror::Error)]
pub enum TreasuryError {
    /// Database error.
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    /// Validation error.
    #[error("validation: {0}")]
    Validation(String),
    /// Parse error for statement import.
    #[error("parse error: {0}")]
    Parse(String),
    /// Reconciliation error.
    #[error("reconciliation: {0}")]
    Reconciliation(String),
}

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Supported bank statement import formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementFormat {
    /// ISO 20022 CAMT.053 XML.
    Camt053,
    /// Bank Administration Institute BAI2 text format.
    Bai2,
    /// Indian bank CSV format.
    IndianBankCsv,
}

impl StatementFormat {
    /// Return the string representation of this format.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Camt053 => "camt053",
            Self::Bai2 => "bai2",
            Self::IndianBankCsv => "indian_csv",
        }
    }

    /// Parse a format string into a `StatementFormat`.
    pub fn parse_format(s: &str) -> Option<Self> {
        match s {
            "camt053" => Some(Self::Camt053),
            "bai2" => Some(Self::Bai2),
            "indian_csv" => Some(Self::IndianBankCsv),
            _ => None,
        }
    }
}

/// A bank account master record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankAccount {
    /// Account identifier.
    pub id: Uuid,
    /// Tenant that owns this account.
    pub tenant_id: Uuid,
    /// IBAN or local account number.
    pub account_number: String,
    /// Name of the bank.
    pub bank_name: String,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Last known balance.
    pub balance: Decimal,
    /// Whether the account is active.
    pub is_active: bool,
}

/// A single line from a bank statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatementLine {
    /// Transaction date.
    pub date: NaiveDate,
    /// Amount (positive = credit, negative = debit).
    pub amount: Decimal,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Transaction reference number.
    pub reference: Option<String>,
    /// Transaction description.
    pub description: Option<String>,
    /// Counterparty name.
    pub counterparty: Option<String>,
}

/// An AR/AP open item for reconciliation matching.
#[derive(Debug, Clone)]
pub struct OpenItem {
    /// Item identifier.
    pub id: Uuid,
    /// Outstanding amount.
    pub amount: Decimal,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Due date.
    pub due_date: NaiveDate,
    /// Reference number for matching.
    pub reference: Option<String>,
}

/// A rule governing how statement lines are matched to open items.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconciliationRule {
    /// Which field to match on: "amount", "reference", or "date".
    pub field_to_match: String,
    /// Tolerance in days for date matching.
    pub tolerance_days: i32,
    /// Tolerance in currency units for amount matching.
    pub tolerance_amount: Decimal,
}

/// A match between a statement line and an open item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconciliationMatch {
    /// Index of the matched statement line.
    pub statement_line_index: usize,
    /// ID of the matched AR/AP open item.
    pub ar_ap_item_id: Uuid,
    /// Amount that was matched.
    pub matched_amount: Decimal,
    /// Confidence score (0-100).
    pub confidence_score: Decimal,
}

/// One week of the 13-week cash forecast.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashForecastWeek {
    /// Monday of the forecast week.
    pub week_start: NaiveDate,
    /// Projected cash inflows.
    pub projected_inflow: Decimal,
    /// Projected cash outflows.
    pub projected_outflow: Decimal,
    /// Net position (inflow - outflow).
    pub net_position: Decimal,
    /// Cumulative balance at end of week.
    pub cumulative_balance: Decimal,
}

/// FX exposure for one currency pair.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxExposure {
    /// Base currency (ISO 4217).
    pub base_currency: String,
    /// Foreign currency (ISO 4217).
    pub foreign_currency: String,
    /// Net open position in foreign currency.
    pub net_open_position: Decimal,
    /// Exchange rate (foreign → base).
    pub rate: Decimal,
}

// ---------------------------------------------------------------------------
// BL4652 M7 extensions: Transaction Manager, Joint Venture, Revenue Recognition
// ---------------------------------------------------------------------------

/// Financial transaction type for the transaction manager (row 339).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinancialTransactionType {
    /// FX spot transaction.
    FxSpot,
    /// FX forward contract.
    FxForward,
    /// Money market deposit.
    MoneyMarketDeposit,
    /// Money market loan.
    MoneyMarketLoan,
    /// Interest rate swap.
    InterestRateSwap,
}

impl FinancialTransactionType {
    /// Return the string representation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FxSpot => "fx_spot",
            Self::FxForward => "fx_forward",
            Self::MoneyMarketDeposit => "money_market_deposit",
            Self::MoneyMarketLoan => "money_market_loan",
            Self::InterestRateSwap => "interest_rate_swap",
        }
    }

    /// Parse from string.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "fx_spot" => Some(Self::FxSpot),
            "fx_forward" => Some(Self::FxForward),
            "money_market_deposit" => Some(Self::MoneyMarketDeposit),
            "money_market_loan" => Some(Self::MoneyMarketLoan),
            "interest_rate_swap" => Some(Self::InterestRateSwap),
            _ => None,
        }
    }
}

/// A financial transaction managed by the treasury transaction manager (row 339).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinancialTransaction {
    /// Transaction identifier.
    pub id: Uuid,
    /// Tenant that owns this transaction.
    pub tenant_id: Uuid,
    /// Type of financial transaction.
    pub transaction_type: FinancialTransactionType,
    /// Notional amount.
    pub notional: Decimal,
    /// ISO 4217 currency code.
    pub currency: String,
    /// Exchange rate or interest rate.
    pub rate: Decimal,
    /// Maturity date (if applicable).
    pub maturity_date: Option<NaiveDate>,
    /// Counterparty name.
    pub counterparty: String,
    /// Trade date.
    pub trade_date: NaiveDate,
}

/// Validate a financial transaction.
pub fn validate_financial_transaction(txn: &FinancialTransaction) -> Result<()> {
    if txn.notional <= Decimal::ZERO {
        return Err(TreasuryError::Validation(
            "notional must be positive".to_string(),
        ));
    }
    if txn.currency.len() != 3 {
        return Err(TreasuryError::Validation(
            "currency must be 3-letter ISO code".to_string(),
        ));
    }
    if txn.counterparty.is_empty() {
        return Err(TreasuryError::Validation(
            "counterparty must not be empty".to_string(),
        ));
    }
    // Forwards and swaps require a maturity date.
    match txn.transaction_type {
        FinancialTransactionType::FxForward
        | FinancialTransactionType::MoneyMarketDeposit
        | FinancialTransactionType::MoneyMarketLoan
        | FinancialTransactionType::InterestRateSwap => {
            if txn.maturity_date.is_none() {
                return Err(TreasuryError::Validation(
                    "maturity_date required for this transaction type".to_string(),
                ));
            }
        }
        FinancialTransactionType::FxSpot => {}
    }
    Ok(())
}

/// Compute the mark-to-market value of an FX forward (simplified).
///
/// `spot_rate` is the current spot rate; the forward's contractual rate is `txn.rate`.
/// Returns `(notional * (spot_rate - contract_rate))` for a long position.
pub fn compute_fx_forward_mtm(txn: &FinancialTransaction, spot_rate: Decimal) -> Result<Decimal> {
    if txn.transaction_type != FinancialTransactionType::FxForward {
        return Err(TreasuryError::Validation(
            "compute_fx_forward_mtm requires fx_forward type".to_string(),
        ));
    }
    Ok(txn.notional * (spot_rate - txn.rate))
}

/// A partner in a joint venture (row 193).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JointVenturePartner {
    /// Partner identifier.
    pub partner_id: Uuid,
    /// Partner name.
    pub name: String,
    /// Ownership percentage (0-100).
    pub ownership_pct: Decimal,
}

/// Profit share rule for a joint venture (row 193).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfitShareRule {
    /// Rule name / description.
    pub rule_name: String,
    /// Whether this rule distributes by ownership percentage.
    pub by_ownership: bool,
    /// Fixed override percentages per partner index (only used when `by_ownership` is false).
    pub fixed_pcts: Vec<Decimal>,
}

/// A joint venture entity (row 193).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JointVenture {
    /// Joint venture identifier.
    pub id: Uuid,
    /// Tenant that owns this record.
    pub tenant_id: Uuid,
    /// Name of the joint venture.
    pub name: String,
    /// Partners and their ownership shares.
    pub partners: Vec<JointVenturePartner>,
    /// Profit sharing rules.
    pub profit_share_rules: Vec<ProfitShareRule>,
}

/// Validate that joint venture ownership percentages sum to 100.
pub fn validate_joint_venture(jv: &JointVenture) -> Result<()> {
    if jv.partners.is_empty() {
        return Err(TreasuryError::Validation(
            "joint venture must have at least one partner".to_string(),
        ));
    }
    let total: Decimal = jv.partners.iter().map(|p| p.ownership_pct).sum();
    if total != Decimal::new(100, 0) {
        return Err(TreasuryError::Validation(format!(
            "ownership percentages must sum to 100, got {}",
            total
        )));
    }
    Ok(())
}

/// Distribute an amount among JV partners by ownership percentage.
///
/// Returns a vector of `(partner_index, share_amount)` pairs.
pub fn distribute_jv_profit(jv: &JointVenture, amount: Decimal) -> Vec<(usize, Decimal)> {
    jv.partners
        .iter()
        .enumerate()
        .map(|(i, p)| (i, amount * p.ownership_pct / Decimal::new(100, 0)))
        .collect()
}

/// Revenue recognition method (row 98, ASC 606 / IFRS 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionMethod {
    /// Recognize at a point in time.
    PointInTime,
    /// Recognize over time (percentage of completion).
    OverTime,
}

/// A performance obligation within a revenue contract (row 98).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceObligation {
    /// Obligation identifier.
    pub id: Uuid,
    /// Description of the obligation.
    pub description: String,
    /// Standalone selling price.
    pub standalone_price: Decimal,
    /// Recognition method.
    pub method: RecognitionMethod,
    /// Percentage complete (for over-time obligations, 0-100).
    pub pct_complete: Decimal,
}

/// A revenue recognition schedule (row 98).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevenueRecognitionSchedule {
    /// Schedule identifier.
    pub id: Uuid,
    /// Tenant that owns this schedule.
    pub tenant_id: Uuid,
    /// Contract reference.
    pub contract_id: Uuid,
    /// Performance obligations.
    pub performance_obligations: Vec<PerformanceObligation>,
    /// Total deferred revenue balance.
    pub deferred_revenue: Decimal,
    /// Total recognized revenue to date.
    pub recognized_revenue: Decimal,
}

/// Compute recognized revenue for a single period based on obligations.
///
/// For point-in-time obligations, the full standalone price is recognized.
/// For over-time obligations, `standalone_price * pct_complete / 100` is recognized.
pub fn compute_period_recognition(obligations: &[PerformanceObligation]) -> Decimal {
    obligations
        .iter()
        .map(|o| match o.method {
            RecognitionMethod::PointInTime => o.standalone_price,
            RecognitionMethod::OverTime => {
                o.standalone_price * o.pct_complete / Decimal::new(100, 0)
            }
        })
        .sum()
}

/// Compute deferred revenue as total standalone price minus recognized amount.
pub fn compute_deferred_revenue(obligations: &[PerformanceObligation]) -> Decimal {
    let total: Decimal = obligations.iter().map(|o| o.standalone_price).sum();
    let recognized = compute_period_recognition(obligations);
    total - recognized
}

// ---------------------------------------------------------------------------
// BL64 Row 190: Bank accounting (reconciliation, statements)
// ---------------------------------------------------------------------------

/// Status of a bank reconciliation run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconciliationStatus {
    /// Draft — not yet started.
    Draft,
    /// In progress — matching underway.
    InProgress,
    /// Completed — reconciliation finalised.
    Completed,
}

impl ReconciliationStatus {
    /// Return the string representation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }

    /// Parse from string.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft" => Some(Self::Draft),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

/// A ledger entry for reconciliation against statement lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// Ledger entry identifier.
    pub id: Uuid,
    /// Entry amount.
    pub amount: Decimal,
    /// Reference number for matching.
    pub reference: Option<String>,
    /// Entry date.
    pub entry_date: NaiveDate,
}

/// A matched transaction linking a statement line to a ledger entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchedTransaction {
    /// Index of the matched statement line.
    pub statement_line_index: usize,
    /// ID of the matched ledger entry.
    pub ledger_entry_id: Uuid,
    /// Matched amount.
    pub amount: Decimal,
    /// Match confidence score (0-100).
    pub match_confidence: Decimal,
}

/// An unreconciled item from either the statement or ledger side.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnreconciledItem {
    /// Source type: "statement" or "ledger".
    pub item_type: String,
    /// Reference number (if available).
    pub reference: Option<String>,
    /// Item amount.
    pub amount: Decimal,
    /// Description (if available).
    pub description: Option<String>,
}

/// Result of a statement reconciliation run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankReconciliationResult {
    /// Successfully matched transactions.
    pub matched: Vec<MatchedTransaction>,
    /// Statement lines that could not be matched.
    pub unreconciled_statement: Vec<UnreconciledItem>,
    /// Ledger entries that could not be matched.
    pub unreconciled_ledger: Vec<UnreconciledItem>,
}

/// A bank reconciliation record (row 190).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankReconciliation {
    /// Reconciliation identifier.
    pub id: Uuid,
    /// Tenant that owns this reconciliation.
    pub tenant_id: Uuid,
    /// External statement identifier.
    pub statement_id: String,
    /// Bank account being reconciled.
    pub bank_account_id: Uuid,
    /// Statement date.
    pub statement_date: NaiveDate,
    /// Opening balance on the statement.
    pub opening_balance: Decimal,
    /// Closing balance on the statement.
    pub closing_balance: Decimal,
    /// Transactions that were matched.
    pub matched_transactions: Vec<MatchedTransaction>,
    /// Items that remain unreconciled.
    pub unreconciled_items: Vec<UnreconciledItem>,
    /// When the reconciliation was completed.
    pub reconciled_at: Option<DateTime<Utc>>,
    /// Current status.
    pub status: ReconciliationStatus,
}

/// Reconcile statement lines against ledger entries using the given rules.
///
/// Uses matching logic similar to `auto_reconcile` but produces a structured
/// `BankReconciliationResult` with matched, unreconciled-statement and
/// unreconciled-ledger vectors.
pub fn reconcile_statement(
    statement_lines: &[StatementLine],
    ledger_entries: &[LedgerEntry],
    rules: &[ReconciliationRule],
) -> BankReconciliationResult {
    let mut matched = Vec::new();
    let mut used_ledger = std::collections::HashSet::new();
    let mut matched_statement_indices = std::collections::HashSet::new();

    for (line_idx, line) in statement_lines.iter().enumerate() {
        let mut best_match: Option<(usize, Decimal)> = None;

        for (entry_idx, entry) in ledger_entries.iter().enumerate() {
            if used_ledger.contains(&entry_idx) {
                continue;
            }

            let mut score = Decimal::ZERO;
            let mut is_matched = false;

            for rule in rules {
                match rule.field_to_match.as_str() {
                    "amount" => {
                        let diff = (line.amount.abs() - entry.amount.abs()).abs();
                        if diff <= rule.tolerance_amount {
                            score += Decimal::new(50, 0);
                            if diff == Decimal::ZERO {
                                score += Decimal::new(25, 0);
                            }
                            is_matched = true;
                        }
                    }
                    "reference" => {
                        if let (Some(line_ref), Some(entry_ref)) =
                            (&line.reference, &entry.reference)
                        {
                            if line_ref.contains(entry_ref.as_str())
                                || entry_ref.contains(line_ref.as_str())
                            {
                                score += Decimal::new(25, 0);
                                is_matched = true;
                            }
                        }
                    }
                    "date" => {
                        let days_diff = (line.date - entry.entry_date).num_days().unsigned_abs();
                        if days_diff <= rule.tolerance_days as u64 {
                            score += Decimal::new(15, 0);
                            is_matched = true;
                        }
                    }
                    _ => {}
                }
            }

            if is_matched && score > Decimal::ZERO {
                if let Some((_, best_score)) = best_match {
                    if score > best_score {
                        best_match = Some((entry_idx, score));
                    }
                } else {
                    best_match = Some((entry_idx, score));
                }
            }
        }

        if let Some((entry_idx, score)) = best_match {
            used_ledger.insert(entry_idx);
            matched_statement_indices.insert(line_idx);
            matched.push(MatchedTransaction {
                statement_line_index: line_idx,
                ledger_entry_id: ledger_entries[entry_idx].id,
                amount: statement_lines[line_idx].amount.abs(),
                match_confidence: score.min(Decimal::new(100, 0)),
            });
        }
    }

    let unreconciled_statement: Vec<UnreconciledItem> = statement_lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !matched_statement_indices.contains(i))
        .map(|(_, line)| UnreconciledItem {
            item_type: "statement".to_string(),
            reference: line.reference.clone(),
            amount: line.amount,
            description: line.description.clone(),
        })
        .collect();

    let unreconciled_ledger: Vec<UnreconciledItem> = ledger_entries
        .iter()
        .enumerate()
        .filter(|(i, _)| !used_ledger.contains(i))
        .map(|(_, entry)| UnreconciledItem {
            item_type: "ledger".to_string(),
            reference: entry.reference.clone(),
            amount: entry.amount,
            description: None,
        })
        .collect();

    BankReconciliationResult {
        matched,
        unreconciled_statement,
        unreconciled_ledger,
    }
}

// ---------------------------------------------------------------------------
// Pure computation functions (no DB)
// ---------------------------------------------------------------------------

/// Parse a CAMT.053 XML document into statement lines.
///
/// Extracts `<Ntry>` elements with `<Amt>`, `<CdtDbtInd>`, `<BookgDt>`,
/// and `<AddtlNtryInf>`.
pub fn parse_camt053(xml: &str) -> Result<Vec<StatementLine>> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut lines = Vec::new();
    let mut in_ntry = false;
    let mut current_tag = String::new();
    let mut amt = String::new();
    let mut cdt_dbt = String::new();
    let mut bookg_dt = String::new();
    let mut addtl_info = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "Ntry" {
                    in_ntry = true;
                    amt.clear();
                    cdt_dbt.clear();
                    bookg_dt.clear();
                    addtl_info.clear();
                } else if in_ntry {
                    current_tag = name;
                }
            }
            Ok(Event::Text(ref e)) if in_ntry => {
                let text = e.unescape().map_err(|err| {
                    TreasuryError::Parse(format!("CAMT.053 text unescape: {}", err))
                })?;
                match current_tag.as_str() {
                    "Amt" => amt = text.to_string(),
                    "CdtDbtInd" => cdt_dbt = text.to_string(),
                    "Dt" => bookg_dt = text.to_string(),
                    "AddtlNtryInf" => addtl_info = text.to_string(),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "Ntry" && in_ntry {
                    in_ntry = false;
                    if !amt.is_empty() {
                        let parsed_amt: Decimal = amt.parse().map_err(|err| {
                            TreasuryError::Parse(format!("CAMT.053 amount '{}': {}", amt, err))
                        })?;
                        let signed_amt = if cdt_dbt == "DBIT" {
                            -parsed_amt
                        } else {
                            parsed_amt
                        };
                        let date = if bookg_dt.len() >= 10 {
                            NaiveDate::parse_from_str(&bookg_dt[..10], "%Y-%m-%d").map_err(
                                |err| {
                                    TreasuryError::Parse(format!(
                                        "CAMT.053 date '{}': {}",
                                        bookg_dt, err
                                    ))
                                },
                            )?
                        } else {
                            NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()
                        };
                        lines.push(StatementLine {
                            date,
                            amount: signed_amt,
                            currency: "USD".to_string(),
                            reference: None,
                            description: if addtl_info.is_empty() {
                                None
                            } else {
                                Some(addtl_info.clone())
                            },
                            counterparty: None,
                        });
                    }
                } else if in_ntry {
                    current_tag.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TreasuryError::Parse(format!("CAMT.053 XML: {}", err))),
            _ => {}
        }
    }
    Ok(lines)
}

/// Parse a BAI2 text document into statement lines.
///
/// Expects 03 records with fields separated by `/`:
/// `03,type_code,amount,date,time,text,ref,,/`
pub fn parse_bai2(text: &str) -> Result<Vec<StatementLine>> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if !trimmed.starts_with("03,") {
            continue;
        }
        let fields: Vec<&str> = trimmed.split(',').collect();
        if fields.len() < 4 {
            continue;
        }
        // BAI2 amount is in cents for some types; simplified: treat as decimal string
        let amount_str = fields[2].trim();
        let amount: Decimal = amount_str.parse().map_err(|err| {
            TreasuryError::Parse(format!("BAI2 amount '{}': {}", amount_str, err))
        })?;
        let date_str = fields[3].trim();
        let date = if date_str.len() >= 6 {
            // BAI2 date format: YYMMDD
            let y: i32 = date_str[..2]
                .parse()
                .map_err(|_| TreasuryError::Parse(format!("BAI2 date year: {}", date_str)))?;
            let m: u32 = date_str[2..4]
                .parse()
                .map_err(|_| TreasuryError::Parse(format!("BAI2 date month: {}", date_str)))?;
            let d: u32 = date_str[4..6]
                .parse()
                .map_err(|_| TreasuryError::Parse(format!("BAI2 date day: {}", date_str)))?;
            NaiveDate::from_ymd_opt(2000 + y, m, d)
                .ok_or_else(|| TreasuryError::Parse(format!("BAI2 invalid date: {}", date_str)))?
        } else {
            NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()
        };
        let description = fields
            .get(5)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let reference = fields
            .get(6)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        lines.push(StatementLine {
            date,
            amount,
            currency: "USD".to_string(),
            reference,
            description,
            counterparty: None,
        });
    }
    Ok(lines)
}

/// Parse an Indian bank CSV document into statement lines.
///
/// Expected headers: Date,Description,Debit,Credit,Balance,Reference
pub fn parse_indian_bank_csv(csv: &str) -> Result<Vec<StatementLine>> {
    let mut lines_iter = csv.lines();
    let header = lines_iter
        .next()
        .ok_or_else(|| TreasuryError::Parse("Indian bank CSV: empty input".to_string()))?;
    let headers: Vec<&str> = header.split(',').map(|h| h.trim()).collect();
    let date_idx = headers.iter().position(|&h| h.eq_ignore_ascii_case("date"));
    let desc_idx = headers
        .iter()
        .position(|&h| h.eq_ignore_ascii_case("description"));
    let debit_idx = headers
        .iter()
        .position(|&h| h.eq_ignore_ascii_case("debit"));
    let credit_idx = headers
        .iter()
        .position(|&h| h.eq_ignore_ascii_case("credit"));
    let ref_idx = headers
        .iter()
        .position(|&h| h.eq_ignore_ascii_case("reference"));

    let date_idx = date_idx
        .ok_or_else(|| TreasuryError::Parse("Indian bank CSV: missing Date header".to_string()))?;
    let debit_idx = debit_idx
        .ok_or_else(|| TreasuryError::Parse("Indian bank CSV: missing Debit header".to_string()))?;
    let credit_idx = credit_idx.ok_or_else(|| {
        TreasuryError::Parse("Indian bank CSV: missing Credit header".to_string())
    })?;

    let mut lines = Vec::new();
    for raw_line in lines_iter {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fields: Vec<&str> = trimmed.split(',').map(|f| f.trim()).collect();
        if fields.len() <= date_idx.max(debit_idx.max(credit_idx)) {
            continue;
        }
        let date = NaiveDate::parse_from_str(fields[date_idx], "%Y-%m-%d")
            .or_else(|_| NaiveDate::parse_from_str(fields[date_idx], "%d/%m/%Y"))
            .map_err(|err| {
                TreasuryError::Parse(format!(
                    "Indian bank CSV date '{}': {}",
                    fields[date_idx], err
                ))
            })?;
        let debit: Decimal = if fields[debit_idx].is_empty() {
            Decimal::ZERO
        } else {
            fields[debit_idx].parse().map_err(|err| {
                TreasuryError::Parse(format!("debit '{}': {}", fields[debit_idx], err))
            })?
        };
        let credit: Decimal = if fields[credit_idx].is_empty() {
            Decimal::ZERO
        } else {
            fields[credit_idx].parse().map_err(|err| {
                TreasuryError::Parse(format!("credit '{}': {}", fields[credit_idx], err))
            })?
        };
        let amount = credit - debit;
        let description = desc_idx
            .and_then(|i| fields.get(i))
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let reference = ref_idx
            .and_then(|i| fields.get(i))
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        lines.push(StatementLine {
            date,
            amount,
            currency: "INR".to_string(),
            reference,
            description,
            counterparty: None,
        });
    }
    Ok(lines)
}

/// Auto-reconcile statement lines against open items using the given rules.
///
/// For each statement line, tries to find a matching open item by:
/// 1. Amount within tolerance
/// 2. Reference substring match
/// 3. Date within tolerance days
///
/// Returns matches sorted by confidence score descending.
pub fn auto_reconcile(
    lines: &[StatementLine],
    open_items: &[OpenItem],
    rules: &[ReconciliationRule],
) -> Vec<ReconciliationMatch> {
    let mut matches = Vec::new();
    let mut used_items = std::collections::HashSet::new();

    for (line_idx, line) in lines.iter().enumerate() {
        let mut best_match: Option<(usize, Decimal)> = None;

        for (item_idx, item) in open_items.iter().enumerate() {
            if used_items.contains(&item_idx) {
                continue;
            }
            if line.currency != item.currency {
                continue;
            }

            let mut score = Decimal::ZERO;
            let mut matched = false;

            for rule in rules {
                match rule.field_to_match.as_str() {
                    "amount" => {
                        let diff = (line.amount.abs() - item.amount.abs()).abs();
                        if diff <= rule.tolerance_amount {
                            score += Decimal::new(50, 0);
                            if diff == Decimal::ZERO {
                                score += Decimal::new(25, 0);
                            }
                            matched = true;
                        }
                    }
                    "reference" => {
                        if let (Some(line_ref), Some(item_ref)) = (&line.reference, &item.reference)
                        {
                            if line_ref.contains(item_ref.as_str())
                                || item_ref.contains(line_ref.as_str())
                            {
                                score += Decimal::new(25, 0);
                                matched = true;
                            }
                        }
                    }
                    "date" => {
                        let days_diff = (line.date - item.due_date).num_days().unsigned_abs();
                        if days_diff <= rule.tolerance_days as u64 {
                            score += Decimal::new(15, 0);
                            matched = true;
                        }
                    }
                    _ => {}
                }
            }

            if matched && score > Decimal::ZERO {
                if let Some((_, best_score)) = best_match {
                    if score > best_score {
                        best_match = Some((item_idx, score));
                    }
                } else {
                    best_match = Some((item_idx, score));
                }
            }
        }

        if let Some((item_idx, score)) = best_match {
            used_items.insert(item_idx);
            matches.push(ReconciliationMatch {
                statement_line_index: line_idx,
                ar_ap_item_id: open_items[item_idx].id,
                matched_amount: lines[line_idx].amount.abs(),
                confidence_score: score.min(Decimal::new(100, 0)),
            });
        }
    }

    matches.sort_by_key(|m| std::cmp::Reverse(m.confidence_score));
    matches
}

/// Compute the total cash position across all active bank accounts.
pub fn compute_cash_position(accounts: &[BankAccount]) -> Decimal {
    accounts
        .iter()
        .filter(|a| a.is_active)
        .map(|a| a.balance)
        .sum()
}

/// Compute a 13-week cash forecast from current balance and weekly flows.
///
/// Each entry in `weekly_flows` is `(inflow, outflow)` for one week.
/// If fewer than 13 entries are provided, remaining weeks default to zero flow.
pub fn compute_13_week_forecast(
    current_balance: Decimal,
    weekly_flows: &[(Decimal, Decimal)],
) -> Vec<CashForecastWeek> {
    let today = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(); // A Monday
    let mut cumulative = current_balance;
    let mut result = Vec::with_capacity(13);

    for week in 0..13 {
        let week_start = today + chrono::Duration::weeks(week as i64);
        let (inflow, outflow) = if week < weekly_flows.len() {
            weekly_flows[week]
        } else {
            (Decimal::ZERO, Decimal::ZERO)
        };
        let net = inflow - outflow;
        cumulative += net;
        result.push(CashForecastWeek {
            week_start,
            projected_inflow: inflow,
            projected_outflow: outflow,
            net_position: net,
            cumulative_balance: cumulative,
        });
    }
    result
}

/// Compute FX exposure by aggregating net open positions per currency pair.
///
/// `positions` entries are `(base_currency, foreign_currency, amount)`.
/// `rates` entries are `(base_currency, foreign_currency, rate)`.
pub fn compute_fx_exposure(
    positions: &[(String, String, Decimal)],
    rates: &[(String, String, Decimal)],
) -> Vec<FxExposure> {
    use std::collections::HashMap;

    let mut aggregated: HashMap<(String, String), Decimal> = HashMap::new();
    for (base, foreign, amount) in positions {
        let key = (base.clone(), foreign.clone());
        *aggregated.entry(key).or_insert(Decimal::ZERO) += amount;
    }

    let mut result: Vec<FxExposure> = aggregated
        .into_iter()
        .map(|((base, foreign), net)| {
            let rate = rates
                .iter()
                .find(|(b, f, _)| b == &base && f == &foreign)
                .map(|(_, _, r)| *r)
                .unwrap_or(Decimal::ONE);
            FxExposure {
                base_currency: base,
                foreign_currency: foreign,
                net_open_position: net,
                rate,
            }
        })
        .collect();

    result.sort_by_key(|e| (e.base_currency.clone(), e.foreign_currency.clone()));
    result
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Complete DDL for the treasury subsystem. Idempotent.
pub const TREASURY_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS tr_bank_account (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    account_number TEXT NOT NULL,
    bank_name TEXT NOT NULL,
    currency TEXT NOT NULL DEFAULT 'USD',
    balance NUMERIC(18,2) NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_bank_account_tenant ON tr_bank_account (tenant_id);

CREATE TABLE IF NOT EXISTS tr_bank_statement (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    bank_account_id UUID NOT NULL REFERENCES tr_bank_account(id),
    statement_date DATE NOT NULL,
    format TEXT NOT NULL CHECK (format IN ('camt053','bai2','indian_csv')),
    imported_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    line_count INT NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_tr_bank_statement_tenant ON tr_bank_statement (tenant_id);

CREATE TABLE IF NOT EXISTS tr_statement_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    statement_id UUID NOT NULL REFERENCES tr_bank_statement(id),
    line_number INT NOT NULL,
    transaction_date DATE NOT NULL,
    amount NUMERIC(18,2) NOT NULL,
    currency TEXT NOT NULL DEFAULT 'USD',
    reference TEXT,
    description TEXT,
    counterparty TEXT,
    reconciled BOOLEAN NOT NULL DEFAULT false
);
CREATE INDEX IF NOT EXISTS idx_tr_statement_line_stmt ON tr_statement_line (statement_id);

CREATE TABLE IF NOT EXISTS tr_reconciliation_rule (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    match_field TEXT NOT NULL CHECK (match_field IN ('amount','reference','date')),
    tolerance_days INT NOT NULL DEFAULT 0,
    tolerance_amount NUMERIC(18,2) NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT true
);
CREATE INDEX IF NOT EXISTS idx_tr_recon_rule_tenant ON tr_reconciliation_rule (tenant_id);

CREATE TABLE IF NOT EXISTS tr_reconciliation_match (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    statement_line_id UUID NOT NULL REFERENCES tr_statement_line(id),
    open_item_id UUID NOT NULL,
    matched_amount NUMERIC(18,2) NOT NULL,
    confidence_score NUMERIC(5,2) NOT NULL,
    matched_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_recon_match_tenant ON tr_reconciliation_match (tenant_id);

CREATE TABLE IF NOT EXISTS tr_cash_forecast_week (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    week_start DATE NOT NULL,
    projected_inflow NUMERIC(18,2) NOT NULL DEFAULT 0,
    projected_outflow NUMERIC(18,2) NOT NULL DEFAULT 0,
    net_position NUMERIC(18,2) NOT NULL DEFAULT 0,
    cumulative_balance NUMERIC(18,2) NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_tr_cash_forecast_tenant ON tr_cash_forecast_week (tenant_id);

CREATE TABLE IF NOT EXISTS tr_fx_exposure (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    base_currency TEXT NOT NULL,
    foreign_currency TEXT NOT NULL,
    net_open_position NUMERIC(18,2) NOT NULL DEFAULT 0,
    rate NUMERIC(18,6) NOT NULL DEFAULT 1,
    calculated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_fx_exposure_tenant ON tr_fx_exposure (tenant_id);

-- BL4652 row 339: Transaction manager
CREATE TABLE IF NOT EXISTS tr_financial_transaction (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    transaction_type TEXT NOT NULL CHECK (transaction_type IN (
        'fx_spot','fx_forward','money_market_deposit','money_market_loan','interest_rate_swap')),
    notional NUMERIC(18,2) NOT NULL,
    currency TEXT NOT NULL DEFAULT 'USD',
    rate NUMERIC(18,6) NOT NULL DEFAULT 0,
    maturity_date DATE,
    counterparty TEXT NOT NULL,
    trade_date DATE NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_fin_txn_tenant ON tr_financial_transaction (tenant_id);

-- BL4652 row 193: Joint venture accounting
CREATE TABLE IF NOT EXISTS tr_joint_venture (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    partners JSONB NOT NULL DEFAULT '[]',
    profit_share_rules JSONB NOT NULL DEFAULT '[]',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_jv_tenant ON tr_joint_venture (tenant_id);

-- BL4652 row 98: Revenue recognition (ASC 606 / IFRS 15)
CREATE TABLE IF NOT EXISTS tr_revenue_recognition_schedule (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    contract_id UUID NOT NULL,
    performance_obligations JSONB NOT NULL DEFAULT '[]',
    deferred_revenue NUMERIC(18,2) NOT NULL DEFAULT 0,
    recognized_revenue NUMERIC(18,2) NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_rev_rec_tenant ON tr_revenue_recognition_schedule (tenant_id);

-- BL64 row 190: Bank accounting (reconciliation, statements)
CREATE TABLE IF NOT EXISTS tr_bank_reconciliation (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    statement_id TEXT NOT NULL,
    bank_account_id UUID NOT NULL REFERENCES tr_bank_account(id),
    statement_date DATE NOT NULL,
    opening_balance NUMERIC(18,2) NOT NULL DEFAULT 0,
    closing_balance NUMERIC(18,2) NOT NULL DEFAULT 0,
    matched_transactions JSONB NOT NULL DEFAULT '[]',
    unreconciled_items JSONB NOT NULL DEFAULT '[]',
    reconciled_at TIMESTAMPTZ,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','in_progress','completed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_bank_recon_tenant ON tr_bank_reconciliation (tenant_id);

CREATE TABLE IF NOT EXISTS tr_matched_transaction (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    reconciliation_id UUID NOT NULL REFERENCES tr_bank_reconciliation(id),
    statement_line_index INT NOT NULL,
    ledger_entry_id UUID NOT NULL,
    amount NUMERIC(18,2) NOT NULL,
    match_confidence NUMERIC(5,2) NOT NULL,
    matched_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_matched_txn_tenant ON tr_matched_transaction (tenant_id);
CREATE INDEX IF NOT EXISTS idx_tr_matched_txn_recon ON tr_matched_transaction (reconciliation_id);

CREATE TABLE IF NOT EXISTS tr_unreconciled_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    reconciliation_id UUID NOT NULL REFERENCES tr_bank_reconciliation(id),
    item_type TEXT NOT NULL CHECK (item_type IN ('statement','ledger')),
    reference TEXT,
    amount NUMERIC(18,2) NOT NULL,
    description TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tr_unrecon_item_tenant ON tr_unreconciled_item (tenant_id);
CREATE INDEX IF NOT EXISTS idx_tr_unrecon_item_recon ON tr_unreconciled_item (reconciliation_id);
"#;

/// Run the treasury schema migration. Idempotent.
pub async fn setup_treasury_schema(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::query(TREASURY_SCHEMA_SQL).execute(pool).await?;
    tracing::info!("treasury schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Unit tests (no database required)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// BL4651: Debt management and bank communication (COVERAGE rows 340, 342)
// ---------------------------------------------------------------------------

/// One amortisation instalment of a loan (row 340).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmortisationInstalment {
    pub period: u32,
    pub interest: Decimal,
    pub principal: Decimal,
    pub remaining_principal: Decimal,
}

/// A loan schedule under annuity repayment (row 340): equal total payments,
/// interest on the remaining principal, the rest repays principal.
pub fn amortisation_schedule(
    principal: Decimal,
    annual_rate_pct: Decimal,
    months: u32,
) -> Vec<AmortisationInstalment> {
    assert!(principal > Decimal::ZERO, "principal must be positive");
    assert!(months > 0, "term must be at least one month");
    let monthly_rate = annual_rate_pct / Decimal::from(100) / Decimal::from(12);
    let n = Decimal::from(months);
    // annuity payment; when the rate is zero it is straight-line
    let payment = if monthly_rate == Decimal::ZERO {
        principal / n
    } else {
        let factor = (Decimal::ONE + monthly_rate).powi(months as i64);
        principal * monthly_rate * factor / (factor - Decimal::ONE)
    };
    let mut remaining = principal;
    let mut out = Vec::new();
    for p in 1..=months {
        let interest = remaining * monthly_rate;
        let mut principal_part = payment - interest;
        if p == months || principal_part > remaining {
            principal_part = remaining;
        }
        remaining -= principal_part;
        out.push(AmortisationInstalment {
            period: p,
            interest,
            principal: principal_part,
            remaining_principal: remaining,
        });
    }
    out
}

/// The status of a payment file built for bank communication (row 342).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentFileStatus {
    Draft,
    Submitted,
    Acknowledged,
    Rejected,
}

/// A payment instruction within a host-to-host payment file (row 342).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentInstruction {
    pub instruction_id: String,
    pub beneficiary: String,
    pub beneficiary_iban: String,
    pub amount: Decimal,
    pub currency: String,
    pub execution_date: chrono::NaiveDate,
}

/// A host-to-host bank communication file: a pain.001-style payment batch
/// with a message id, the debiting account and its instructions (row 342).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentFile {
    pub message_id: String,
    pub debtor_iban: String,
    pub instructions: Vec<PaymentInstruction>,
    pub status: PaymentFileStatus,
}

/// Build a payment file from instructions (row 342). Rejects empty batches,
/// non-positive amounts and IBANs without at least 5 characters.
pub fn build_payment_file(
    message_id: &str,
    debtor_iban: &str,
    instructions: Vec<PaymentInstruction>,
) -> std::result::Result<PaymentFile, String> {
    if message_id.trim().is_empty() {
        return Err("message id is required".into());
    }
    if debtor_iban.trim().len() < 5 {
        return Err("debtor IBAN is required".into());
    }
    if instructions.is_empty() {
        return Err("a payment file needs at least one instruction".into());
    }
    for i in &instructions {
        if i.amount <= Decimal::ZERO {
            return Err(format!(
                "instruction {}: amount must be positive",
                i.instruction_id
            ));
        }
        if i.beneficiary_iban.trim().len() < 5 {
            return Err(format!(
                "instruction {}: beneficiary IBAN is required",
                i.instruction_id
            ));
        }
    }
    Ok(PaymentFile {
        message_id: message_id.to_string(),
        debtor_iban: debtor_iban.to_string(),
        instructions,
        status: PaymentFileStatus::Draft,
    })
}

/// Render the payment file as a pain.001-style XML document (row 342).
pub fn render_pain001(file: &PaymentFile) -> String {
    let total: Decimal = file.instructions.iter().map(|i| i.amount).sum();
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str(
        "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\">\n<CstmrCdtTrfInitn>\n",
    );
    s.push_str(&format!(
        "<GrpHdr><MsgId>{}</MsgId><NbOfTxs>{}</NbOfTxs><CtrlSum>{}</CtrlSum></GrpHdr>\n",
        file.message_id,
        file.instructions.len(),
        total
    ));
    s.push_str(&format!(
        "<PmtInf><DbtrAcct><IBAN>{}</IBAN></DbtrAcct>\n",
        file.debtor_iban
    ));
    for i in &file.instructions {
        s.push_str(&format!(
            "<CdtTrfTxInf><PmtId><EndToEndId>{}</EndToEndId></PmtId><Amt><InstdAmt Ccy=\"{}\">{}</InstdAmt></Amt><Cdtr><Nm>{}</Nm></Cdtr><CdtrAcct><IBAN>{}</IBAN></CdtrAcct><ReqdExctnDt>{}</ReqdExctnDt></CdtTrfTxInf>\n",
            i.instruction_id, i.currency, i.amount, i.beneficiary, i.beneficiary_iban, i.execution_date));
    }
    s.push_str("</PmtInf>\n</CstmrCdtTrfInitn>\n</Document>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    // BL4651 COVERAGE row 340: annuity amortisation — equal payments, interest falls, principal rises.
    #[test]
    fn bl4651_amortisation_schedule_annuity() {
        let sched = amortisation_schedule(dec!(100_000), dec!(6), 12);
        assert_eq!(sched.len(), 12);
        // interest decreases, principal increases across the schedule
        assert!(sched[0].interest > sched[11].interest);
        assert!(sched[0].principal < sched[11].principal);
        // fully repaid
        assert_eq!(sched[11].remaining_principal, Decimal::ZERO);
        // total principal repaid equals the original principal (rounding tolerance)
        let total: Decimal = sched.iter().map(|i| i.principal).sum();
        assert!((total - dec!(100_000)).abs() < dec!(0.01), "total {total}");
    }

    // BL4651 COVERAGE row 340: zero-rate loan is straight-line.
    #[test]
    fn bl4651_amortisation_zero_rate() {
        let sched = amortisation_schedule(dec!(12_000), Decimal::ZERO, 6);
        for i in &sched {
            assert_eq!(i.interest, Decimal::ZERO);
            assert_eq!(i.principal, dec!(2_000));
        }
        assert_eq!(sched[5].remaining_principal, Decimal::ZERO);
    }

    // BL4651 COVERAGE row 342: build and render a pain.001 payment file.
    #[test]
    fn bl4651_payment_file_build_and_render() {
        let instrs = vec![
            PaymentInstruction {
                instruction_id: "PAY-1".into(),
                beneficiary: "Acme GmbH".into(),
                beneficiary_iban: "DE89370400440532013000".into(),
                amount: dec!(1_250),
                currency: "EUR".into(),
                execution_date: chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
            },
            PaymentInstruction {
                instruction_id: "PAY-2".into(),
                beneficiary: "Bolt Ltd".into(),
                beneficiary_iban: "GB29NWBK60161331926819".into(),
                amount: dec!(300),
                currency: "EUR".into(),
                execution_date: chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
            },
        ];
        let file = build_payment_file("MSG-2027-001", "DE44500105175407324931", instrs).unwrap();
        assert_eq!(file.instructions.len(), 2);
        assert_eq!(file.status, PaymentFileStatus::Draft);
        let xml = render_pain001(&file);
        assert!(xml.contains("<MsgId>MSG-2027-001</MsgId>"));
        assert!(xml.contains("<NbOfTxs>2</NbOfTxs>"));
        assert!(xml.contains("<IBAN>DE44500105175407324931</IBAN>"));
        assert!(xml.contains("<Nm>Acme GmbH</Nm>"));
        assert!(xml.contains(">1250</InstdAmt>"));
    }

    // BL4651 COVERAGE row 342: validation rejects empty and bad batches.
    #[test]
    fn bl4651_payment_file_validation() {
        let good = PaymentInstruction {
            instruction_id: "P1".into(),
            beneficiary: "X".into(),
            beneficiary_iban: "DE89370400440532013000".into(),
            amount: dec!(10),
            currency: "EUR".into(),
            execution_date: chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
        };
        // empty batch
        assert!(build_payment_file("M", "DE44500105175407324931", vec![]).is_err());
        // negative amount
        let mut bad = good.clone();
        bad.amount = dec!(-5);
        assert!(build_payment_file("M", "DE44500105175407324931", vec![bad]).is_err());
        // short beneficiary IBAN
        let mut bad2 = good.clone();
        bad2.beneficiary_iban = "DE1".into();
        assert!(build_payment_file("M", "DE44500105175407324931", vec![bad2]).is_err());
        // empty message id
        assert!(build_payment_file("  ", "DE44500105175407324931", vec![good]).is_err());
    }

    #[test]
    fn bl4605_parse_camt053_valid_xml() {
        let xml = r#"<?xml version="1.0"?>
<Document>
  <BkToCstmrStmt>
    <Stmt>
      <Ntry>
        <Amt>1500.00</Amt>
        <CdtDbtInd>CRDT</CdtDbtInd>
        <BookgDt><Dt>2026-01-15</Dt></BookgDt>
        <AddtlNtryInf>Wire transfer from ACME</AddtlNtryInf>
      </Ntry>
    </Stmt>
  </BkToCstmrStmt>
</Document>"#;
        let lines = parse_camt053(xml).expect("parse CAMT.053");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].amount, Decimal::new(150000, 2));
        assert_eq!(lines[0].date, NaiveDate::from_ymd_opt(2026, 1, 15).unwrap());
        assert_eq!(
            lines[0].description.as_deref(),
            Some("Wire transfer from ACME")
        );
    }

    #[test]
    fn bl4605_parse_camt053_empty_entries() {
        let xml = r#"<?xml version="1.0"?>
<Document><BkToCstmrStmt><Stmt></Stmt></BkToCstmrStmt></Document>"#;
        let lines = parse_camt053(xml).expect("parse empty CAMT.053");
        assert!(lines.is_empty());
    }

    #[test]
    fn bl4605_parse_bai2_valid() {
        let bai2 = "01,1,80,1,1,1,,,2/\n\
                     02,1,1,1,100000,USD,260115,0900,1,80,100000000/\n\
                     03,100,150000,260115,0900,Wire from ACME,REF001,,/\n";
        let lines = parse_bai2(bai2).expect("parse BAI2");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].amount, Decimal::new(150000, 0));
        assert_eq!(lines[0].reference.as_deref(), Some("REF001"));
    }

    #[test]
    fn bl4605_parse_bai2_empty() {
        let lines = parse_bai2("").expect("parse empty BAI2");
        assert!(lines.is_empty());
    }

    #[test]
    fn bl4605_parse_indian_bank_csv_valid() {
        let csv = "Date,Description,Debit,Credit,Balance,Reference\n\
                   2026-01-15,Salary Credit,,50000.00,50000.00,SAL001\n\
                   2026-01-16,Rent Payment,15000.00,,35000.00,RENT01\n";
        let lines = parse_indian_bank_csv(csv).expect("parse Indian CSV");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].amount, Decimal::new(5000000, 2)); // credit
        assert_eq!(lines[1].amount, Decimal::new(-1500000, 2)); // debit
    }

    #[test]
    fn bl4605_parse_indian_bank_csv_empty() {
        let csv = "Date,Description,Debit,Credit,Balance,Reference\n";
        let lines = parse_indian_bank_csv(csv).expect("parse header-only CSV");
        assert!(lines.is_empty());
    }

    #[test]
    fn bl4605_auto_reconcile_amount_match() {
        let lines = vec![StatementLine {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            reference: None,
            description: None,
            counterparty: None,
        }];
        let items = vec![OpenItem {
            id: Uuid::nil(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            due_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            reference: None,
        }];
        let rules = vec![ReconciliationRule {
            field_to_match: "amount".to_string(),
            tolerance_days: 0,
            tolerance_amount: Decimal::ZERO,
        }];
        let matches = auto_reconcile(&lines, &items, &rules);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].confidence_score, Decimal::new(75, 0));
    }

    #[test]
    fn bl4605_auto_reconcile_no_match() {
        let lines = vec![StatementLine {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(999, 0),
            currency: "USD".to_string(),
            reference: None,
            description: None,
            counterparty: None,
        }];
        let items = vec![OpenItem {
            id: Uuid::nil(),
            amount: Decimal::new(500, 0),
            currency: "USD".to_string(),
            due_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            reference: None,
        }];
        let rules = vec![ReconciliationRule {
            field_to_match: "amount".to_string(),
            tolerance_days: 0,
            tolerance_amount: Decimal::ZERO,
        }];
        let matches = auto_reconcile(&lines, &items, &rules);
        assert!(matches.is_empty());
    }

    #[test]
    fn bl4605_auto_reconcile_reference_match() {
        let lines = vec![StatementLine {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            reference: Some("INV-2026-001".to_string()),
            description: None,
            counterparty: None,
        }];
        let items = vec![OpenItem {
            id: Uuid::nil(),
            amount: Decimal::new(1050, 0),
            currency: "USD".to_string(),
            due_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            reference: Some("INV-2026-001".to_string()),
        }];
        let rules = vec![
            ReconciliationRule {
                field_to_match: "amount".to_string(),
                tolerance_days: 0,
                tolerance_amount: Decimal::new(100, 0),
            },
            ReconciliationRule {
                field_to_match: "reference".to_string(),
                tolerance_days: 0,
                tolerance_amount: Decimal::ZERO,
            },
        ];
        let matches = auto_reconcile(&lines, &items, &rules);
        assert_eq!(matches.len(), 1);
        // amount within tolerance (50) + exact amount bonus not triggered + reference match
        assert!(matches[0].confidence_score >= Decimal::new(50, 0));
    }

    #[test]
    fn bl4605_compute_cash_position_single() {
        let accounts = vec![BankAccount {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            account_number: "ACC001".to_string(),
            bank_name: "Test Bank".to_string(),
            currency: "USD".to_string(),
            balance: Decimal::new(5000, 0),
            is_active: true,
        }];
        assert_eq!(compute_cash_position(&accounts), Decimal::new(5000, 0));
    }

    #[test]
    fn bl4605_compute_cash_position_multiple() {
        let accounts = vec![
            BankAccount {
                id: Uuid::nil(),
                tenant_id: Uuid::nil(),
                account_number: "ACC001".to_string(),
                bank_name: "Bank A".to_string(),
                currency: "USD".to_string(),
                balance: Decimal::new(3000, 0),
                is_active: true,
            },
            BankAccount {
                id: Uuid::nil(),
                tenant_id: Uuid::nil(),
                account_number: "ACC002".to_string(),
                bank_name: "Bank B".to_string(),
                currency: "USD".to_string(),
                balance: Decimal::new(2000, 0),
                is_active: true,
            },
            BankAccount {
                id: Uuid::nil(),
                tenant_id: Uuid::nil(),
                account_number: "ACC003".to_string(),
                bank_name: "Bank C".to_string(),
                currency: "USD".to_string(),
                balance: Decimal::new(1000, 0),
                is_active: false, // inactive, should be excluded
            },
        ];
        assert_eq!(compute_cash_position(&accounts), Decimal::new(5000, 0));
    }

    #[test]
    fn bl4605_compute_13_week_forecast_basic() {
        let flows: Vec<(Decimal, Decimal)> = (0..13)
            .map(|_| (Decimal::new(1000, 0), Decimal::new(500, 0)))
            .collect();
        let forecast = compute_13_week_forecast(Decimal::new(10000, 0), &flows);
        assert_eq!(forecast.len(), 13);
        // Week 0: 10000 + 1000 - 500 = 10500
        assert_eq!(forecast[0].cumulative_balance, Decimal::new(10500, 0));
        // Week 12: 10000 + 13 * 500 = 16500
        assert_eq!(forecast[12].cumulative_balance, Decimal::new(16500, 0));
        assert_eq!(forecast[0].net_position, Decimal::new(500, 0));
    }

    #[test]
    fn bl4605_compute_fx_exposure_single_pair() {
        let positions = vec![
            ("USD".to_string(), "EUR".to_string(), Decimal::new(1000, 0)),
            ("USD".to_string(), "EUR".to_string(), Decimal::new(500, 0)),
        ];
        let rates = vec![("USD".to_string(), "EUR".to_string(), Decimal::new(108, 2))];
        let exposures = compute_fx_exposure(&positions, &rates);
        assert_eq!(exposures.len(), 1);
        assert_eq!(exposures[0].net_open_position, Decimal::new(1500, 0));
        assert_eq!(exposures[0].rate, Decimal::new(108, 2));
    }

    #[test]
    fn bl4605_statement_format_round_trip() {
        for fmt in [
            StatementFormat::Camt053,
            StatementFormat::Bai2,
            StatementFormat::IndianBankCsv,
        ] {
            let s = fmt.as_str();
            assert_eq!(StatementFormat::parse_format(s), Some(fmt));
        }
        assert_eq!(StatementFormat::parse_format("unknown"), None);
    }

    #[test]
    fn bl4605_schema_sql_is_embedded() {
        assert!(TREASURY_SCHEMA_SQL.contains("tr_bank_account"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_bank_statement"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_statement_line"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_reconciliation_rule"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_reconciliation_match"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_cash_forecast_week"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_fx_exposure"));
        // BL4652 extensions
        assert!(TREASURY_SCHEMA_SQL.contains("tr_financial_transaction"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_joint_venture"));
        assert!(TREASURY_SCHEMA_SQL.contains("tr_revenue_recognition_schedule"));
    }

    // -----------------------------------------------------------------------
    // BL4652 row 339: Transaction manager tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_financial_txn_spot_valid() {
        let txn = FinancialTransaction {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            transaction_type: FinancialTransactionType::FxSpot,
            notional: Decimal::new(100000, 0),
            currency: "USD".to_string(),
            rate: Decimal::new(108, 2),
            maturity_date: None,
            counterparty: "Bank A".to_string(),
            trade_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        };
        assert!(validate_financial_transaction(&txn).is_ok());
    }

    #[test]
    fn bl4652_validate_financial_txn_forward_requires_maturity() {
        let txn = FinancialTransaction {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            transaction_type: FinancialTransactionType::FxForward,
            notional: Decimal::new(100000, 0),
            currency: "EUR".to_string(),
            rate: Decimal::new(110, 2),
            maturity_date: None,
            counterparty: "Bank B".to_string(),
            trade_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        };
        assert!(validate_financial_transaction(&txn).is_err());
    }

    #[test]
    fn bl4652_validate_financial_txn_negative_notional() {
        let txn = FinancialTransaction {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            transaction_type: FinancialTransactionType::FxSpot,
            notional: Decimal::new(-5000, 0),
            currency: "USD".to_string(),
            rate: Decimal::ONE,
            maturity_date: None,
            counterparty: "Bank C".to_string(),
            trade_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        };
        assert!(validate_financial_transaction(&txn).is_err());
    }

    #[test]
    fn bl4652_compute_fx_forward_mtm_positive() {
        let txn = FinancialTransaction {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            transaction_type: FinancialTransactionType::FxForward,
            notional: Decimal::new(100000, 0),
            currency: "EUR".to_string(),
            rate: Decimal::new(108, 2), // contracted at 1.08
            maturity_date: Some(NaiveDate::from_ymd_opt(2026, 4, 15).unwrap()),
            counterparty: "Bank D".to_string(),
            trade_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        };
        let spot = Decimal::new(110, 2); // now 1.10
        let mtm = compute_fx_forward_mtm(&txn, spot).unwrap();
        // 100000 * (1.10 - 1.08) = 2000
        assert_eq!(mtm, Decimal::new(200000, 2));
    }

    #[test]
    fn bl4652_financial_txn_type_round_trip() {
        for t in [
            FinancialTransactionType::FxSpot,
            FinancialTransactionType::FxForward,
            FinancialTransactionType::MoneyMarketDeposit,
            FinancialTransactionType::MoneyMarketLoan,
            FinancialTransactionType::InterestRateSwap,
        ] {
            assert_eq!(FinancialTransactionType::parse(t.as_str()), Some(t));
        }
        assert_eq!(FinancialTransactionType::parse("unknown"), None);
    }

    // -----------------------------------------------------------------------
    // BL4652 row 193: Joint venture accounting tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_jv_valid() {
        let jv = JointVenture {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            name: "Test JV".to_string(),
            partners: vec![
                JointVenturePartner {
                    partner_id: Uuid::nil(),
                    name: "Partner A".to_string(),
                    ownership_pct: Decimal::new(60, 0),
                },
                JointVenturePartner {
                    partner_id: Uuid::nil(),
                    name: "Partner B".to_string(),
                    ownership_pct: Decimal::new(40, 0),
                },
            ],
            profit_share_rules: vec![],
        };
        assert!(validate_joint_venture(&jv).is_ok());
    }

    #[test]
    fn bl4652_validate_jv_bad_pct_sum() {
        let jv = JointVenture {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            name: "Bad JV".to_string(),
            partners: vec![JointVenturePartner {
                partner_id: Uuid::nil(),
                name: "Solo".to_string(),
                ownership_pct: Decimal::new(50, 0),
            }],
            profit_share_rules: vec![],
        };
        assert!(validate_joint_venture(&jv).is_err());
    }

    #[test]
    fn bl4652_distribute_jv_profit_basic() {
        let jv = JointVenture {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            name: "Dist JV".to_string(),
            partners: vec![
                JointVenturePartner {
                    partner_id: Uuid::nil(),
                    name: "A".to_string(),
                    ownership_pct: Decimal::new(70, 0),
                },
                JointVenturePartner {
                    partner_id: Uuid::nil(),
                    name: "B".to_string(),
                    ownership_pct: Decimal::new(30, 0),
                },
            ],
            profit_share_rules: vec![],
        };
        let shares = distribute_jv_profit(&jv, Decimal::new(10000, 0));
        assert_eq!(shares.len(), 2);
        assert_eq!(shares[0].1, Decimal::new(7000, 0));
        assert_eq!(shares[1].1, Decimal::new(3000, 0));
    }

    // -----------------------------------------------------------------------
    // BL4652 row 98: Revenue recognition tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_compute_period_recognition_point_in_time() {
        let obligations = vec![PerformanceObligation {
            id: Uuid::nil(),
            description: "Software license".to_string(),
            standalone_price: Decimal::new(5000, 0),
            method: RecognitionMethod::PointInTime,
            pct_complete: Decimal::ZERO,
        }];
        let recognized = compute_period_recognition(&obligations);
        assert_eq!(recognized, Decimal::new(5000, 0));
    }

    #[test]
    fn bl4652_compute_period_recognition_over_time() {
        let obligations = vec![PerformanceObligation {
            id: Uuid::nil(),
            description: "SaaS subscription".to_string(),
            standalone_price: Decimal::new(12000, 0),
            method: RecognitionMethod::OverTime,
            pct_complete: Decimal::new(25, 0), // 25% complete
        }];
        let recognized = compute_period_recognition(&obligations);
        // 12000 * 25 / 100 = 3000
        assert_eq!(recognized, Decimal::new(3000, 0));
    }

    #[test]
    fn bl4652_compute_deferred_revenue_mixed() {
        let obligations = vec![
            PerformanceObligation {
                id: Uuid::nil(),
                description: "License".to_string(),
                standalone_price: Decimal::new(5000, 0),
                method: RecognitionMethod::PointInTime,
                pct_complete: Decimal::ZERO,
            },
            PerformanceObligation {
                id: Uuid::nil(),
                description: "Support".to_string(),
                standalone_price: Decimal::new(10000, 0),
                method: RecognitionMethod::OverTime,
                pct_complete: Decimal::new(50, 0),
            },
        ];
        // Total = 15000; recognized = 5000 + 5000 = 10000; deferred = 5000
        let deferred = compute_deferred_revenue(&obligations);
        assert_eq!(deferred, Decimal::new(5000, 0));
    }

    // -----------------------------------------------------------------------
    // BL64 row 190: Bank reconciliation tests
    // -----------------------------------------------------------------------

    #[test]
    fn test_reconcile_statement_all_matched() {
        let lines = vec![
            StatementLine {
                date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                amount: Decimal::new(1000, 0),
                currency: "USD".to_string(),
                reference: Some("REF001".to_string()),
                description: Some("Payment A".to_string()),
                counterparty: None,
            },
            StatementLine {
                date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
                amount: Decimal::new(2000, 0),
                currency: "USD".to_string(),
                reference: Some("REF002".to_string()),
                description: Some("Payment B".to_string()),
                counterparty: None,
            },
        ];
        let entries = vec![
            LedgerEntry {
                id: Uuid::nil(),
                amount: Decimal::new(1000, 0),
                reference: Some("REF001".to_string()),
                entry_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            },
            LedgerEntry {
                id: Uuid::nil(),
                amount: Decimal::new(2000, 0),
                reference: Some("REF002".to_string()),
                entry_date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
            },
        ];
        let rules = vec![
            ReconciliationRule {
                field_to_match: "amount".to_string(),
                tolerance_days: 0,
                tolerance_amount: Decimal::ZERO,
            },
            ReconciliationRule {
                field_to_match: "reference".to_string(),
                tolerance_days: 0,
                tolerance_amount: Decimal::ZERO,
            },
        ];
        let result = reconcile_statement(&lines, &entries, &rules);
        assert_eq!(result.matched.len(), 2);
        assert!(result.unreconciled_statement.is_empty());
        assert!(result.unreconciled_ledger.is_empty());
    }

    #[test]
    fn test_reconcile_statement_partial_match() {
        let lines = vec![
            StatementLine {
                date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                amount: Decimal::new(1000, 0),
                currency: "USD".to_string(),
                reference: Some("REF001".to_string()),
                description: Some("Matched".to_string()),
                counterparty: None,
            },
            StatementLine {
                date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
                amount: Decimal::new(9999, 0),
                currency: "USD".to_string(),
                reference: None,
                description: Some("Unmatched statement".to_string()),
                counterparty: None,
            },
        ];
        let entries = vec![
            LedgerEntry {
                id: Uuid::nil(),
                amount: Decimal::new(1000, 0),
                reference: Some("REF001".to_string()),
                entry_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            },
            LedgerEntry {
                id: Uuid::nil(),
                amount: Decimal::new(5555, 0),
                reference: None,
                entry_date: NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
            },
        ];
        let rules = vec![ReconciliationRule {
            field_to_match: "amount".to_string(),
            tolerance_days: 0,
            tolerance_amount: Decimal::ZERO,
        }];
        let result = reconcile_statement(&lines, &entries, &rules);
        assert_eq!(result.matched.len(), 1);
        assert_eq!(result.unreconciled_statement.len(), 1);
        assert_eq!(result.unreconciled_ledger.len(), 1);
        assert_eq!(result.unreconciled_statement[0].item_type, "statement");
        assert_eq!(result.unreconciled_ledger[0].item_type, "ledger");
    }

    #[test]
    fn test_reconcile_statement_no_matches() {
        let lines = vec![StatementLine {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            reference: None,
            description: Some("No match".to_string()),
            counterparty: None,
        }];
        let entries = vec![LedgerEntry {
            id: Uuid::nil(),
            amount: Decimal::new(9999, 0),
            reference: None,
            entry_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        }];
        let rules = vec![ReconciliationRule {
            field_to_match: "amount".to_string(),
            tolerance_days: 0,
            tolerance_amount: Decimal::ZERO,
        }];
        let result = reconcile_statement(&lines, &entries, &rules);
        assert!(result.matched.is_empty());
        assert_eq!(result.unreconciled_statement.len(), 1);
        assert_eq!(result.unreconciled_ledger.len(), 1);
    }

    #[test]
    fn bl64_reconciliation_status_round_trip() {
        for s in [
            ReconciliationStatus::Draft,
            ReconciliationStatus::InProgress,
            ReconciliationStatus::Completed,
        ] {
            assert_eq!(ReconciliationStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(ReconciliationStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4605_reconciliation_tolerance() {
        let lines = vec![StatementLine {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            reference: None,
            description: None,
            counterparty: None,
        }];
        let items = vec![OpenItem {
            id: Uuid::nil(),
            amount: Decimal::new(1000, 0),
            currency: "USD".to_string(),
            due_date: NaiveDate::from_ymd_opt(2026, 1, 18).unwrap(), // 3 days later
            reference: None,
        }];
        let rules = vec![
            ReconciliationRule {
                field_to_match: "amount".to_string(),
                tolerance_days: 0,
                tolerance_amount: Decimal::ZERO,
            },
            ReconciliationRule {
                field_to_match: "date".to_string(),
                tolerance_days: 5,
                tolerance_amount: Decimal::ZERO,
            },
        ];
        let matches = auto_reconcile(&lines, &items, &rules);
        assert_eq!(
            matches.len(),
            1,
            "date tolerance should allow match within 5-day window"
        );
    }
}

// ---------------------------------------------------------------------------
// BL4655 — Row #341: Hedge accounting (effectiveness testing)
// ---------------------------------------------------------------------------

/// Type of hedging relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HedgeType {
    FairValueHedge,
    CashFlowHedge,
    NetInvestmentHedge,
}

/// A hedge relationship record for effectiveness testing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeRelationship {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub hedge_type: HedgeType,
    pub hedged_item_description: String,
    pub hedging_instrument_description: String,
    pub designation_date: NaiveDate,
    pub effectiveness_ratio: f64,
}

/// Result of a hedge effectiveness test per IAS 39 / IFRS 9.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectivenessTestResult {
    pub hedge_id: Uuid,
    pub ratio: f64,
    pub is_effective: bool,
    pub prospective_passed: bool,
    pub retrospective_passed: bool,
}

/// Test hedge effectiveness using the dollar-offset method.
pub fn test_hedge_effectiveness(
    hedge: &HedgeRelationship,
    hedged_item_fv_change: f64,
    instrument_fv_change: f64,
) -> EffectivenessTestResult {
    let ratio = if hedged_item_fv_change.abs() > f64::EPSILON {
        (instrument_fv_change / hedged_item_fv_change).abs()
    } else {
        0.0
    };

    let prospective_passed = (0.80..=1.25).contains(&ratio);
    let retrospective_passed = (0.80..=1.25).contains(&hedge.effectiveness_ratio);

    EffectivenessTestResult {
        hedge_id: hedge.id,
        ratio,
        is_effective: prospective_passed && retrospective_passed,
        prospective_passed,
        retrospective_passed,
    }
}

// ---------------------------------------------------------------------------
// BL4655 — Row #343: In-house cash (internal banking, netting)
// ---------------------------------------------------------------------------

/// An internal cash position for a subsidiary entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalCashPosition {
    pub entity_id: Uuid,
    pub tenant_id: Uuid,
    pub currency_code: String,
    pub balance: Decimal,
}

/// A netting proposal that offsets receivables and payables between entities.
#[derive(Debug, Clone, PartialEq)]
pub struct NettingProposal {
    pub payer_entity_id: Uuid,
    pub payee_entity_id: Uuid,
    pub currency_code: String,
    pub netted_amount: Decimal,
}

/// Compute bilateral netting proposals across entities.
pub fn compute_netting_proposals(positions: &[InternalCashPosition]) -> Vec<NettingProposal> {
    let mut proposals = Vec::new();
    let mut by_currency: std::collections::HashMap<String, Vec<&InternalCashPosition>> =
        std::collections::HashMap::new();

    for pos in positions {
        by_currency
            .entry(pos.currency_code.clone())
            .or_default()
            .push(pos);
    }

    for (currency, group) in by_currency {
        let mut creditors: Vec<&&InternalCashPosition> =
            group.iter().filter(|p| p.balance > Decimal::ZERO).collect();
        let mut debtors: Vec<&&InternalCashPosition> =
            group.iter().filter(|p| p.balance < Decimal::ZERO).collect();

        creditors.sort_by_key(|a| std::cmp::Reverse(a.balance));
        debtors.sort_by_key(|a| a.balance);

        let mut ci = 0;
        let mut di = 0;
        while ci < creditors.len() && di < debtors.len() {
            let creditor = creditors[ci];
            let debtor = debtors[di];
            let available_credit = creditor.balance;
            let available_debit = (-debtor.balance).min(available_credit);

            if available_debit > Decimal::ZERO {
                proposals.push(NettingProposal {
                    payer_entity_id: debtor.entity_id,
                    payee_entity_id: creditor.entity_id,
                    currency_code: currency.clone(),
                    netted_amount: available_debit,
                });
            }
            ci += 1;
            di += 1;
        }
    }

    proposals
}

#[cfg(test)]
mod bl4655_treasury_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    #[test]
    fn bl4655_hedge_effective_within_band() {
        let hedge = HedgeRelationship {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            hedge_type: HedgeType::FairValueHedge,
            hedged_item_description: "FX forward".into(),
            hedging_instrument_description: "USD/EUR forward".into(),
            designation_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            effectiveness_ratio: 0.95,
        };
        let result = test_hedge_effectiveness(&hedge, -1000.0, 950.0);
        assert!(result.is_effective);
        assert!(result.prospective_passed);
        assert!(result.retrospective_passed);
    }

    #[test]
    fn bl4655_hedge_ineffective_outside_band() {
        let hedge = HedgeRelationship {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            hedge_type: HedgeType::CashFlowHedge,
            hedged_item_description: "Commodity".into(),
            hedging_instrument_description: "Futures".into(),
            designation_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            effectiveness_ratio: 0.70,
        };
        let result = test_hedge_effectiveness(&hedge, -1000.0, 500.0);
        assert!(!result.is_effective);
        assert!(!result.prospective_passed);
        assert!(!result.retrospective_passed);
    }

    #[test]
    fn bl4655_netting_pairs_creditor_debtor() {
        let tenant = Uuid::new_v4();
        let e1 = Uuid::new_v4();
        let e2 = Uuid::new_v4();
        let positions = vec![
            InternalCashPosition {
                entity_id: e1,
                tenant_id: tenant,
                currency_code: "USD".into(),
                balance: dec(1000),
            },
            InternalCashPosition {
                entity_id: e2,
                tenant_id: tenant,
                currency_code: "USD".into(),
                balance: dec(-800),
            },
        ];
        let proposals = compute_netting_proposals(&positions);
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].netted_amount, dec(800));
        assert_eq!(proposals[0].payer_entity_id, e2);
        assert_eq!(proposals[0].payee_entity_id, e1);
    }

    #[test]
    fn bl4655_netting_no_match_across_currencies() {
        let tenant = Uuid::new_v4();
        let positions = vec![
            InternalCashPosition {
                entity_id: Uuid::new_v4(),
                tenant_id: tenant,
                currency_code: "USD".into(),
                balance: dec(1000),
            },
            InternalCashPosition {
                entity_id: Uuid::new_v4(),
                tenant_id: tenant,
                currency_code: "EUR".into(),
                balance: dec(-800),
            },
        ];
        let proposals = compute_netting_proposals(&positions);
        assert!(proposals.is_empty());
    }

    #[test]
    fn bl4655_netting_zero_balance_excluded() {
        let tenant = Uuid::new_v4();
        let positions = vec![
            InternalCashPosition {
                entity_id: Uuid::new_v4(),
                tenant_id: tenant,
                currency_code: "USD".into(),
                balance: dec(0),
            },
            InternalCashPosition {
                entity_id: Uuid::new_v4(),
                tenant_id: tenant,
                currency_code: "USD".into(),
                balance: dec(500),
            },
        ];
        let proposals = compute_netting_proposals(&positions);
        assert!(proposals.is_empty());
    }
}
