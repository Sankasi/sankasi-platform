//! # sankasi-cpq
//!
//! CPQ (Configure-Price-Quote) and Revenue subsystem for the Sankasi Platform (BL4587).
//!
//! Manages product configuration (bundles, options, constraints), price rules
//! and discount schedules, quote generation with line items, discount approval
//! via the flow engine, and subscriptions with renewals.
//!
//! ## COVERAGE.md mapping
//! - Row #9: Quote generation (line items, discounts)
//! - Row #11: Contract management (terms, renewals)
//! - Row #56: Product catalogue (categories, variants)
//! - Row #60: Promotions engine (discounts, bundles)
//! - Row #68: Subscription commerce (recurring billing)
//! - Row #91: Product configuration (rules, bundles)
//! - Row #92: Price rules (tiered, volume, contractual)
//! - Row #93: Quote templates (branded PDFs)
//! - Row #94: Approval workflows (discount thresholds)
//! - Row #96: Subscription management (amendments, renewals)

// BL4685: Row #95 — contract lifecycle management (clauses, obligations, stages)
pub mod bl4685_contract_lifecycle;
pub use bl4685_contract_lifecycle::*;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the CPQ subsystem.
#[derive(Debug, thiserror::Error)]
pub enum CpqError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("no active price rule for product {0} on date {1}")]
    NoPriceRule(Uuid, NaiveDate),
    #[error("configuration invalid: {0}")]
    ConfigurationInvalid(String),
    #[error("flow engine error: {0}")]
    Flow(String),
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, CpqError>;

// ---------------------------------------------------------------------------
// Product models
// ---------------------------------------------------------------------------

/// A product in the catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Product {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub product_code: String,
    pub name: String,
    pub description: Option<String>,
    pub family: Option<String>,
    pub is_active: bool,
    pub is_bundle: bool,
    pub subscription_term_months: Option<u32>,
    pub sort_order: i32,
}

/// An option that can be included in a bundle parent product.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductOption {
    pub id: Uuid,
    pub parent_product_id: Uuid,
    pub child_product_id: Uuid,
    pub min_quantity: Decimal,
    pub max_quantity: Option<Decimal>,
    pub default_quantity: Decimal,
    pub is_required: bool,
    pub sort_order: i32,
}

/// Type of product constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintType {
    Requires,
    Excludes,
    QuantityRange,
}

/// A constraint that validates or restricts product configurations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductConstraint {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub constraint_type: ConstraintType,
    pub source_product_id: Uuid,
    pub target_product_id: Option<Uuid>,
    pub min_qty: Option<Decimal>,
    pub max_qty: Option<Decimal>,
    pub error_message: String,
}

/// A violation found during configuration validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstraintViolation {
    pub constraint_id: Uuid,
    pub message: String,
}

/// Selected option in a bundle configuration.
#[derive(Debug, Clone)]
pub struct SelectedOption {
    pub child_product_id: Uuid,
    pub quantity: Decimal,
}

/// Validate a bundle configuration against its constraints and option definitions.
///
/// Pure function — no database access. Callers fetch relevant options and
/// constraints and pass them in.
///
/// Checks:
/// 1. All required options are present
/// 2. No excluded combinations exist
/// 3. Quantity ranges on options are respected
/// 4. Quantity-range constraints are enforced
pub fn validate_configuration(
    selected: &[SelectedOption],
    options: &[ProductOption],
    constraints: &[ProductConstraint],
) -> Vec<ConstraintViolation> {
    let mut violations = Vec::new();

    // Check required options
    for opt in options {
        if opt.is_required {
            let present = selected
                .iter()
                .any(|s| s.child_product_id == opt.child_product_id && s.quantity > Decimal::ZERO);
            if !present {
                violations.push(ConstraintViolation {
                    constraint_id: opt.id,
                    message: format!("Required option {} is missing", opt.child_product_id),
                });
            }
        }
    }

    // Check option quantity ranges
    for sel in selected {
        if let Some(opt) = options
            .iter()
            .find(|o| o.child_product_id == sel.child_product_id)
        {
            if sel.quantity < opt.min_quantity {
                violations.push(ConstraintViolation {
                    constraint_id: opt.id,
                    message: format!(
                        "Option {} quantity {} is below minimum {}",
                        sel.child_product_id, sel.quantity, opt.min_quantity
                    ),
                });
            }
            if let Some(max) = opt.max_quantity {
                if sel.quantity > max {
                    violations.push(ConstraintViolation {
                        constraint_id: opt.id,
                        message: format!(
                            "Option {} quantity {} exceeds maximum {}",
                            sel.child_product_id, sel.quantity, max
                        ),
                    });
                }
            }
        }
    }

    // Check excludes constraints
    for c in constraints {
        if c.constraint_type == ConstraintType::Excludes {
            if let Some(target) = c.target_product_id {
                let has_source = selected.iter().any(|s| {
                    s.child_product_id == c.source_product_id && s.quantity > Decimal::ZERO
                });
                let has_target = selected
                    .iter()
                    .any(|s| s.child_product_id == target && s.quantity > Decimal::ZERO);
                if has_source && has_target {
                    violations.push(ConstraintViolation {
                        constraint_id: c.id,
                        message: c.error_message.clone(),
                    });
                }
            }
        }
    }

    // Check requires constraints
    for c in constraints {
        if c.constraint_type == ConstraintType::Requires {
            if let Some(target) = c.target_product_id {
                let has_source = selected.iter().any(|s| {
                    s.child_product_id == c.source_product_id && s.quantity > Decimal::ZERO
                });
                let has_target = selected
                    .iter()
                    .any(|s| s.child_product_id == target && s.quantity > Decimal::ZERO);
                if has_source && !has_target {
                    violations.push(ConstraintViolation {
                        constraint_id: c.id,
                        message: c.error_message.clone(),
                    });
                }
            }
        }
    }

    // Check quantity_range constraints
    for c in constraints {
        if c.constraint_type == ConstraintType::QuantityRange {
            let sel = selected
                .iter()
                .find(|s| s.child_product_id == c.source_product_id);
            if let Some(sel) = sel {
                if let Some(min) = c.min_qty {
                    if sel.quantity < min {
                        violations.push(ConstraintViolation {
                            constraint_id: c.id,
                            message: c.error_message.clone(),
                        });
                    }
                }
                if let Some(max) = c.max_qty {
                    if sel.quantity > max {
                        violations.push(ConstraintViolation {
                            constraint_id: c.id,
                            message: c.error_message.clone(),
                        });
                    }
                }
            }
        }
    }

    violations
}

// ---------------------------------------------------------------------------
// Price rules
// ---------------------------------------------------------------------------

/// Type of price rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceRuleType {
    Flat,
    Tiered,
    Volume,
    Contractual,
}

/// A pricing tier for tiered/volume rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceTier {
    pub min_qty: Decimal,
    pub max_qty: Option<Decimal>,
    pub unit_price: Decimal,
}

/// A price rule determining unit price based on conditions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub product_id: Uuid,
    pub rule_type: PriceRuleType,
    pub currency_code: String,
    pub base_price: Decimal,
    pub tiers: Vec<PriceTier>,
    pub valid_from: NaiveDate,
    pub valid_to: Option<NaiveDate>,
    pub is_active: bool,
    pub priority: i32,
}

/// Resolve the unit price for a product given quantity, date, and available rules.
///
/// Pure function. Resolution order:
/// 1. Active contractual price (highest priority)
/// 2. Volume/tiered price matching quantity
/// 3. Flat base price
/// 4. Error if no active rule matches
pub fn resolve_price(
    product_id: Uuid,
    quantity: Decimal,
    date: NaiveDate,
    rules: &[PriceRule],
) -> Result<Decimal> {
    // Filter to active, matching rules within date range
    let mut matching: Vec<&PriceRule> = rules
        .iter()
        .filter(|r| {
            r.product_id == product_id
                && r.is_active
                && r.valid_from <= date
                && r.valid_to.is_none_or(|to| to >= date)
        })
        .collect();

    if matching.is_empty() {
        return Err(CpqError::NoPriceRule(product_id, date));
    }

    // Sort by priority descending (higher priority wins)
    matching.sort_by_key(|a| std::cmp::Reverse(a.priority));

    // Try contractual first (highest priority)
    for r in &matching {
        if r.rule_type == PriceRuleType::Contractual {
            return Ok(r.base_price);
        }
    }

    // Try tiered/volume
    for r in &matching {
        if r.rule_type == PriceRuleType::Tiered || r.rule_type == PriceRuleType::Volume {
            for tier in &r.tiers {
                let in_range =
                    quantity >= tier.min_qty && tier.max_qty.is_none_or(|max| quantity <= max);
                if in_range {
                    return Ok(tier.unit_price);
                }
            }
        }
    }

    // Fall back to flat
    for r in &matching {
        if r.rule_type == PriceRuleType::Flat {
            return Ok(r.base_price);
        }
    }

    Err(CpqError::NoPriceRule(product_id, date))
}

// ---------------------------------------------------------------------------
// Discount schedules
// ---------------------------------------------------------------------------

/// Type of discount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscountType {
    Percent,
    Amount,
}

/// What the discount threshold applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscountAppliesTo {
    Quantity,
    Amount,
}

/// A discount threshold entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscountThreshold {
    pub min_value: Decimal,
    pub discount_value: Decimal,
}

/// A pre-defined discount schedule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscountSchedule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub discount_type: DiscountType,
    pub thresholds: Vec<DiscountThreshold>,
    pub applies_to: DiscountAppliesTo,
    pub product_family: Option<String>,
    pub is_active: bool,
}

/// Apply a discount schedule to a line item.
///
/// Pure function. Returns (discount_amount, effective_percent).
/// Selects the highest threshold where min_value ≤ applicable metric.
pub fn apply_discount_schedule(
    line_amount: Decimal,
    quantity: Decimal,
    schedule: &DiscountSchedule,
) -> (Decimal, Decimal) {
    let metric = match schedule.applies_to {
        DiscountAppliesTo::Quantity => quantity,
        DiscountAppliesTo::Amount => line_amount,
    };

    // Find the highest applicable threshold
    let mut best: Option<&DiscountThreshold> = None;
    for t in &schedule.thresholds {
        if metric >= t.min_value {
            match best {
                None => best = Some(t),
                Some(current) => {
                    if t.min_value > current.min_value {
                        best = Some(t);
                    }
                }
            }
        }
    }

    match best {
        None => (Decimal::ZERO, Decimal::ZERO),
        Some(threshold) => match schedule.discount_type {
            DiscountType::Percent => {
                let discount = line_amount * threshold.discount_value / Decimal::ONE_HUNDRED;
                (discount, threshold.discount_value)
            }
            DiscountType::Amount => {
                let pct = if line_amount > Decimal::ZERO {
                    threshold.discount_value * Decimal::ONE_HUNDRED / line_amount
                } else {
                    Decimal::ZERO
                };
                (threshold.discount_value, pct)
            }
        },
    }
}

// ---------------------------------------------------------------------------
// Quote models
// ---------------------------------------------------------------------------

/// Status of a quote through its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteStatus {
    Draft,
    PendingApproval,
    Approved,
    Rejected,
    Sent,
    Accepted,
    Expired,
}

impl QuoteStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Sent => "sent",
            Self::Accepted => "accepted",
            Self::Expired => "expired",
        }
    }
}

/// A line item on a quote.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteLine {
    pub id: Uuid,
    pub quote_id: Uuid,
    pub product_id: Uuid,
    pub line_number: u32,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub list_price: Decimal,
    pub discount_percent: Decimal,
    pub discount_amount: Decimal,
    pub net_amount: Decimal,
    pub subscription_term_months: Option<u32>,
    pub description: Option<String>,
}

/// A quote document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub quote_number: String,
    pub account_id: Uuid,
    pub contact_id: Option<Uuid>,
    pub status: QuoteStatus,
    pub currency_code: String,
    pub subtotal: Decimal,
    pub total_discount: Decimal,
    pub tax_amount: Decimal,
    pub grand_total: Decimal,
    pub valid_until: NaiveDate,
    pub approval_process_id: Option<String>,
    pub notes: Option<String>,
    pub created_by: Uuid,
    pub lines: Vec<QuoteLine>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Compute quote totals from its lines.
///
/// Pure function. Returns (subtotal, total_discount, grand_total_before_tax).
/// The caller adds tax_amount (computed by country pack) to get the final grand_total.
pub fn compute_quote_totals(lines: &[QuoteLine]) -> (Decimal, Decimal, Decimal) {
    let subtotal: Decimal = lines.iter().map(|l| l.net_amount).sum();
    let total_discount: Decimal = lines.iter().map(|l| l.discount_amount).sum();
    let gross: Decimal = lines.iter().map(|l| l.list_price * l.quantity).sum();
    let before_tax = gross - total_discount;
    (subtotal, total_discount, before_tax)
}

/// Build a QuoteLine with computed discount and net amounts.
///
/// Pure function. Given the raw inputs, computes discount_amount and net_amount.
#[allow(clippy::too_many_arguments)]
pub fn build_quote_line(
    quote_id: Uuid,
    product_id: Uuid,
    line_number: u32,
    quantity: Decimal,
    unit_price: Decimal,
    discount_percent: Decimal,
    subscription_term_months: Option<u32>,
    description: Option<String>,
) -> QuoteLine {
    let list_price = unit_price;
    let discount_amount = list_price * quantity * discount_percent / Decimal::ONE_HUNDRED;
    let net_amount = (list_price * quantity) - discount_amount;

    QuoteLine {
        id: Uuid::new_v4(),
        quote_id,
        product_id,
        line_number,
        quantity,
        unit_price,
        list_price,
        discount_percent,
        discount_amount,
        net_amount,
        subscription_term_months,
        description,
    }
}

// ---------------------------------------------------------------------------
// Subscription models
// ---------------------------------------------------------------------------

/// Status of a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionStatus {
    Active,
    Paused,
    Cancelled,
    Expired,
    Renewed,
}

/// A subscription record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub subscription_number: String,
    pub account_id: Uuid,
    pub quote_id: Option<Uuid>,
    pub status: SubscriptionStatus,
    pub start_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub next_renewal_date: Option<NaiveDate>,
    pub term_months: u32,
    pub auto_renew: bool,
    pub currency_code: String,
    pub recurring_amount: Decimal,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Compute the next renewal date from start_date and term_months.
///
/// Pure function. Adds term_months to start_date.
pub fn compute_next_renewal(start_date: NaiveDate, term_months: u32) -> NaiveDate {
    // Add months manually since chrono doesn't have add_months on NaiveDate
    let months = term_months as i32;
    let year = start_date.year() + (months + start_date.month0() as i32) / 12;
    let month = ((months + start_date.month0() as i32) % 12) as u32 + 1;
    // Clamp day to valid range for target month
    let day = start_date.day().min(days_in_month(year, month));
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or(start_date)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Process a subscription renewal.
///
/// If auto_renew is true, returns a new Subscription with status Active,
/// linked to the original, with dates advanced by one term.
/// If auto_renew is false, returns the original subscription with status Expired.
///
/// Pure function — callers persist the result.
pub fn process_renewal(sub: &Subscription) -> Subscription {
    if sub.auto_renew {
        let new_start = sub.next_renewal_date.unwrap_or(sub.start_date);
        let new_end = compute_next_renewal(new_start, sub.term_months);
        let new_next = compute_next_renewal(new_start, sub.term_months);

        Subscription {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_number: format!("{}-R", sub.subscription_number),
            account_id: sub.account_id,
            quote_id: sub.quote_id,
            status: SubscriptionStatus::Active,
            start_date: new_start,
            end_date: Some(new_end),
            next_renewal_date: Some(new_next),
            term_months: sub.term_months,
            auto_renew: sub.auto_renew,
            currency_code: sub.currency_code.clone(),
            recurring_amount: sub.recurring_amount,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    } else {
        let mut expired = sub.clone();
        expired.status = SubscriptionStatus::Expired;
        expired.next_renewal_date = None;
        expired.updated_at = Utc::now();
        expired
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

    fn dec_pct(n: i64) -> Decimal {
        // e.g. dec_pct(10) = 10.0 representing 10%
        Decimal::from_i64(n).unwrap()
    }

    // --- Configuration validation tests ---

    #[test]
    fn bl4587_validate_config_required_option_missing() {
        let req_opt = ProductOption {
            id: Uuid::new_v4(),
            parent_product_id: Uuid::new_v4(),
            child_product_id: Uuid::new_v4(),
            min_quantity: dec(1),
            max_quantity: None,
            default_quantity: dec(1),
            is_required: true,
            sort_order: 0,
        };
        let options = vec![req_opt.clone()];
        let selected: Vec<SelectedOption> = vec![]; // nothing selected
        let constraints = vec![];

        let violations = validate_configuration(&selected, &options, &constraints);
        assert_eq!(violations.len(), 1);
        assert!(violations[0].message.contains("Required option"));
        assert_eq!(violations[0].constraint_id, req_opt.id);
    }

    #[test]
    fn bl4587_validate_config_excluded_pair() {
        let prod_a = Uuid::new_v4();
        let prod_b = Uuid::new_v4();
        let constraint = ProductConstraint {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            constraint_type: ConstraintType::Excludes,
            source_product_id: prod_a,
            target_product_id: Some(prod_b),
            min_qty: None,
            max_qty: None,
            error_message: "A and B cannot be combined".into(),
        };
        let selected = vec![
            SelectedOption {
                child_product_id: prod_a,
                quantity: dec(1),
            },
            SelectedOption {
                child_product_id: prod_b,
                quantity: dec(1),
            },
        ];
        let options = vec![];
        let constraints = vec![constraint.clone()];

        let violations = validate_configuration(&selected, &options, &constraints);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].message, "A and B cannot be combined");
        assert_eq!(violations[0].constraint_id, constraint.id);
    }

    #[test]
    fn bl4587_validate_config_quantity_range() {
        let prod = Uuid::new_v4();
        let opt = ProductOption {
            id: Uuid::new_v4(),
            parent_product_id: Uuid::new_v4(),
            child_product_id: prod,
            min_quantity: dec(2),
            max_quantity: Some(dec(10)),
            default_quantity: dec(2),
            is_required: false,
            sort_order: 0,
        };
        let selected = vec![SelectedOption {
            child_product_id: prod,
            quantity: dec(15),
        }];
        let options = vec![opt.clone()];
        let constraints = vec![];

        let violations = validate_configuration(&selected, &options, &constraints);
        assert_eq!(violations.len(), 1);
        assert!(violations[0].message.contains("exceeds maximum"));
    }

    // --- Price resolution tests ---

    #[test]
    fn bl4587_resolve_price_flat() {
        let product = Uuid::new_v4();
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let rules = vec![PriceRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            product_id: product,
            rule_type: PriceRuleType::Flat,
            currency_code: "USD".into(),
            base_price: dec(50),
            tiers: vec![],
            valid_from: date,
            valid_to: None,
            is_active: true,
            priority: 0,
        }];

        let price = resolve_price(product, dec(5), date, &rules).unwrap();
        assert_eq!(price, dec(50));
    }

    #[test]
    fn bl4587_resolve_price_tiered() {
        let product = Uuid::new_v4();
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let rules = vec![PriceRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            product_id: product,
            rule_type: PriceRuleType::Tiered,
            currency_code: "USD".into(),
            base_price: dec(100),
            tiers: vec![
                PriceTier {
                    min_qty: dec(1),
                    max_qty: Some(dec(9)),
                    unit_price: dec(100),
                },
                PriceTier {
                    min_qty: dec(10),
                    max_qty: Some(dec(49)),
                    unit_price: dec(90),
                },
                PriceTier {
                    min_qty: dec(50),
                    max_qty: None,
                    unit_price: dec(80),
                },
            ],
            valid_from: date,
            valid_to: None,
            is_active: true,
            priority: 0,
        }];

        assert_eq!(
            resolve_price(product, dec(5), date, &rules).unwrap(),
            dec(100)
        );
        assert_eq!(
            resolve_price(product, dec(25), date, &rules).unwrap(),
            dec(90)
        );
        assert_eq!(
            resolve_price(product, dec(100), date, &rules).unwrap(),
            dec(80)
        );
    }

    #[test]
    fn bl4587_resolve_price_expired_excluded() {
        let product = Uuid::new_v4();
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let rules = vec![PriceRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            product_id: product,
            rule_type: PriceRuleType::Flat,
            currency_code: "USD".into(),
            base_price: dec(50),
            tiers: vec![],
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            valid_to: Some(NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()), // expired
            is_active: true,
            priority: 0,
        }];

        let result = resolve_price(product, dec(1), today, &rules);
        assert!(matches!(result, Err(CpqError::NoPriceRule(_, _))));
    }

    // --- Discount schedule tests ---

    #[test]
    fn bl4587_apply_discount_percent() {
        let schedule = DiscountSchedule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Volume %".into(),
            discount_type: DiscountType::Percent,
            thresholds: vec![
                DiscountThreshold {
                    min_value: dec(10),
                    discount_value: dec_pct(5),
                },
                DiscountThreshold {
                    min_value: dec(50),
                    discount_value: dec_pct(10),
                },
                DiscountThreshold {
                    min_value: dec(100),
                    discount_value: dec_pct(15),
                },
            ],
            applies_to: DiscountAppliesTo::Quantity,
            product_family: None,
            is_active: true,
        };

        // qty=25 → 5% discount on $1000 line
        let (discount, pct) = apply_discount_schedule(dec(1000), dec(25), &schedule);
        assert_eq!(discount, dec(50)); // 1000 * 5 / 100
        assert_eq!(pct, dec_pct(5));

        // qty=75 → 10% discount
        let (discount, pct) = apply_discount_schedule(dec(1000), dec(75), &schedule);
        assert_eq!(discount, dec(100));
        assert_eq!(pct, dec_pct(10));

        // qty=5 → no discount (below lowest threshold)
        let (discount, pct) = apply_discount_schedule(dec(1000), dec(5), &schedule);
        assert_eq!(discount, Decimal::ZERO);
        assert_eq!(pct, Decimal::ZERO);
    }

    #[test]
    fn bl4587_apply_discount_amount() {
        let schedule = DiscountSchedule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Fixed amount".into(),
            discount_type: DiscountType::Amount,
            thresholds: vec![
                DiscountThreshold {
                    min_value: dec(500),
                    discount_value: dec(25),
                },
                DiscountThreshold {
                    min_value: dec(1000),
                    discount_value: dec(75),
                },
            ],
            applies_to: DiscountAppliesTo::Amount,
            product_family: None,
            is_active: true,
        };

        // line_amount=$750 → $25 discount
        let (discount, _pct) = apply_discount_schedule(dec(750), dec(1), &schedule);
        assert_eq!(discount, dec(25));

        // line_amount=$1500 → $75 discount
        let (discount, _pct) = apply_discount_schedule(dec(1500), dec(1), &schedule);
        assert_eq!(discount, dec(75));
    }

    // --- Quote totals test ---

    #[test]
    fn bl4587_quote_totals_arithmetic() {
        let quote_id = Uuid::new_v4();
        let prod1 = Uuid::new_v4();
        let prod2 = Uuid::new_v4();

        let lines = vec![
            build_quote_line(
                quote_id,
                prod1,
                1,
                dec(10),
                dec(100),
                dec_pct(10),
                None,
                None,
            ),
            build_quote_line(quote_id, prod2, 2, dec(5), dec(200), dec_pct(0), None, None),
        ];

        // Line 1: list=100, qty=10, gross=1000, discount=100, net=900
        assert_eq!(lines[0].net_amount, dec(900));
        assert_eq!(lines[0].discount_amount, dec(100));

        // Line 2: list=200, qty=5, gross=1000, discount=0, net=1000
        assert_eq!(lines[1].net_amount, dec(1000));
        assert_eq!(lines[1].discount_amount, Decimal::ZERO);

        let (subtotal, total_discount, before_tax) = compute_quote_totals(&lines);
        assert_eq!(subtotal, dec(1900)); // 900 + 1000
        assert_eq!(total_discount, dec(100));
        assert_eq!(before_tax, dec(1900)); // gross(2000) - discount(100)
    }

    // --- Subscription renewal test ---

    #[test]
    fn bl4587_subscription_renewal_date() {
        let start = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        let next = compute_next_renewal(start, 12);
        assert_eq!(next, NaiveDate::from_ymd_opt(2027, 1, 15).unwrap());

        let next3 = compute_next_renewal(start, 3);
        assert_eq!(next3, NaiveDate::from_ymd_opt(2026, 4, 15).unwrap());

        // Test month overflow (Jan 31 + 1 month → Feb 28)
        let jan31 = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        let feb = compute_next_renewal(jan31, 1);
        assert_eq!(feb, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    }

    #[test]
    fn bl4587_subscription_auto_renew_creates_new_record() {
        let sub = Subscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subscription_number: "SUB-001".into(),
            account_id: Uuid::new_v4(),
            quote_id: None,
            status: SubscriptionStatus::Active,
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
            next_renewal_date: Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            term_months: 12,
            auto_renew: true,
            currency_code: "USD".into(),
            recurring_amount: dec(100),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let renewed = process_renewal(&sub);
        assert_eq!(renewed.status, SubscriptionStatus::Active);
        assert_ne!(renewed.id, sub.id);
        assert!(renewed.subscription_number.ends_with("-R"));
        assert_eq!(
            renewed.start_date,
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        );
        assert_eq!(renewed.recurring_amount, dec(100));
    }

    #[test]
    fn bl4587_subscription_no_auto_renew_expires() {
        let sub = Subscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subscription_number: "SUB-002".into(),
            account_id: Uuid::new_v4(),
            quote_id: None,
            status: SubscriptionStatus::Active,
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
            next_renewal_date: Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            term_months: 12,
            auto_renew: false,
            currency_code: "USD".into(),
            recurring_amount: dec(100),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let expired = process_renewal(&sub);
        assert_eq!(expired.status, SubscriptionStatus::Expired);
        assert_eq!(expired.id, sub.id); // same record, just status changed
        assert_eq!(expired.next_renewal_date, None);
    }

    // --- Quote status string tests ---

    #[test]
    fn bl4587_quote_status_as_str() {
        assert_eq!(QuoteStatus::Draft.as_str(), "draft");
        assert_eq!(QuoteStatus::PendingApproval.as_str(), "pending_approval");
        assert_eq!(QuoteStatus::Approved.as_str(), "approved");
        assert_eq!(QuoteStatus::Rejected.as_str(), "rejected");
        assert_eq!(QuoteStatus::Sent.as_str(), "sent");
        assert_eq!(QuoteStatus::Accepted.as_str(), "accepted");
        assert_eq!(QuoteStatus::Expired.as_str(), "expired");
    }
}

// ---------------------------------------------------------------------------
// BL4645 — Row #96: Subscription management (amendments, renewals)
// ---------------------------------------------------------------------------

/// Type of subscription amendment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmendmentType {
    /// Add a new product/line to the subscription.
    AddProduct,
    /// Remove an existing product/line from the subscription.
    RemoveProduct,
    /// Change quantity of an existing line.
    ChangeQuantity,
    /// Update pricing (e.g., negotiated discount mid-term).
    PriceAdjustment,
    /// Extend or shorten the subscription term.
    TermChange,
}

/// Status of an amendment request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmendmentStatus {
    Draft,
    PendingApproval,
    Approved,
    Applied,
    Rejected,
    Cancelled,
}

/// A subscription amendment record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionAmendment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub subscription_id: Uuid,
    pub amendment_number: String,
    pub amendment_type: AmendmentType,
    pub status: AmendmentStatus,
    pub effective_date: NaiveDate,
    pub description: String,
    pub old_quantity: Option<u32>,
    pub new_quantity: Option<u32>,
    pub old_amount: Option<Decimal>,
    pub new_amount: Option<Decimal>,
    pub new_term_months: Option<u32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Apply an approved amendment to a subscription, returning the updated subscription.
///
/// Pure function — callers persist the result. Only amendments with status
/// `Approved` may be applied; others return `None`.
pub fn apply_amendment(
    sub: &Subscription,
    amendment: &SubscriptionAmendment,
) -> Option<Subscription> {
    if amendment.status != AmendmentStatus::Approved {
        return None;
    }
    if amendment.subscription_id != sub.id {
        return None;
    }

    let mut updated = sub.clone();
    updated.updated_at = Utc::now();

    match amendment.amendment_type {
        AmendmentType::ChangeQuantity => {
            // Quantity changes affect recurring amount proportionally
            if let (Some(old_qty), Some(new_qty)) = (amendment.old_quantity, amendment.new_quantity)
            {
                if old_qty > 0 {
                    let ratio = Decimal::from(new_qty) / Decimal::from(old_qty);
                    updated.recurring_amount = sub.recurring_amount * ratio;
                }
            }
        }
        AmendmentType::PriceAdjustment => {
            if let Some(new_amount) = amendment.new_amount {
                updated.recurring_amount = new_amount;
            }
        }
        AmendmentType::TermChange => {
            if let Some(new_term) = amendment.new_term_months {
                updated.term_months = new_term;
                updated.next_renewal_date =
                    Some(compute_next_renewal(updated.start_date, new_term));
            }
        }
        AmendmentType::AddProduct | AmendmentType::RemoveProduct => {
            // Product add/remove adjusts the recurring amount
            if let Some(new_amount) = amendment.new_amount {
                updated.recurring_amount = new_amount;
            }
        }
    }

    Some(updated)
}

/// Validate that an amendment is well-formed before submission.
pub fn validate_amendment(amendment: &SubscriptionAmendment) -> Result<()> {
    match amendment.amendment_type {
        AmendmentType::ChangeQuantity => {
            if amendment.new_quantity.is_none() {
                return Err(CpqError::Validation(
                    "change_quantity amendment requires new_quantity".into(),
                ));
            }
            if amendment.new_quantity == Some(0) {
                return Err(CpqError::Validation(
                    "new_quantity must be greater than zero; use remove_product instead".into(),
                ));
            }
        }
        AmendmentType::PriceAdjustment => {
            if amendment.new_amount.is_none() {
                return Err(CpqError::Validation(
                    "price_adjustment amendment requires new_amount".into(),
                ));
            }
        }
        AmendmentType::TermChange => {
            if amendment.new_term_months.is_none() || amendment.new_term_months == Some(0) {
                return Err(CpqError::Validation(
                    "term_change amendment requires new_term_months > 0".into(),
                ));
            }
        }
        AmendmentType::AddProduct | AmendmentType::RemoveProduct => {
            // These require amount recalculation by caller
        }
    }
    Ok(())
}

#[cfg(test)]
mod bl4645_amendment_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn make_sub() -> Subscription {
        Subscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subscription_number: "SUB-AMEND".into(),
            account_id: Uuid::new_v4(),
            quote_id: None,
            status: SubscriptionStatus::Active,
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
            next_renewal_date: Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            term_months: 12,
            auto_renew: true,
            currency_code: "USD".into(),
            recurring_amount: dec(100),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn bl4645_apply_change_quantity_amendment() {
        let sub = make_sub();
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_id: sub.id,
            amendment_number: "AMD-001".into(),
            amendment_type: AmendmentType::ChangeQuantity,
            status: AmendmentStatus::Approved,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Double seats".into(),
            old_quantity: Some(5),
            new_quantity: Some(10),
            old_amount: Some(dec(100)),
            new_amount: None,
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let updated = apply_amendment(&sub, &amendment).unwrap();
        assert_eq!(updated.recurring_amount, dec(200));
    }

    #[test]
    fn bl4645_apply_price_adjustment_amendment() {
        let sub = make_sub();
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_id: sub.id,
            amendment_number: "AMD-002".into(),
            amendment_type: AmendmentType::PriceAdjustment,
            status: AmendmentStatus::Approved,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Negotiated discount".into(),
            old_quantity: None,
            new_quantity: None,
            old_amount: Some(dec(100)),
            new_amount: Some(dec(85)),
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let updated = apply_amendment(&sub, &amendment).unwrap();
        assert_eq!(updated.recurring_amount, dec(85));
    }

    #[test]
    fn bl4645_apply_term_change_amendment() {
        let sub = make_sub();
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_id: sub.id,
            amendment_number: "AMD-003".into(),
            amendment_type: AmendmentType::TermChange,
            status: AmendmentStatus::Approved,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Extend to 24 months".into(),
            old_quantity: None,
            new_quantity: None,
            old_amount: None,
            new_amount: None,
            new_term_months: Some(24),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let updated = apply_amendment(&sub, &amendment).unwrap();
        assert_eq!(updated.term_months, 24);
        assert_eq!(
            updated.next_renewal_date,
            Some(NaiveDate::from_ymd_opt(2028, 1, 1).unwrap())
        );
    }

    #[test]
    fn bl4645_unapproved_amendment_returns_none() {
        let sub = make_sub();
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_id: sub.id,
            amendment_number: "AMD-004".into(),
            amendment_type: AmendmentType::PriceAdjustment,
            status: AmendmentStatus::Draft,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Not yet approved".into(),
            old_quantity: None,
            new_quantity: None,
            old_amount: None,
            new_amount: Some(dec(50)),
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        assert!(apply_amendment(&sub, &amendment).is_none());
    }

    #[test]
    fn bl4645_wrong_subscription_id_returns_none() {
        let sub = make_sub();
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: sub.tenant_id,
            subscription_id: Uuid::new_v4(), // different subscription
            amendment_number: "AMD-005".into(),
            amendment_type: AmendmentType::PriceAdjustment,
            status: AmendmentStatus::Approved,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Wrong sub".into(),
            old_quantity: None,
            new_quantity: None,
            old_amount: None,
            new_amount: Some(dec(50)),
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        assert!(apply_amendment(&sub, &amendment).is_none());
    }

    #[test]
    fn bl4645_validate_change_quantity_requires_new_qty() {
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subscription_id: Uuid::new_v4(),
            amendment_number: "AMD-V1".into(),
            amendment_type: AmendmentType::ChangeQuantity,
            status: AmendmentStatus::Draft,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Missing qty".into(),
            old_quantity: Some(5),
            new_quantity: None,
            old_amount: None,
            new_amount: None,
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_amendment(&amendment).is_err());
    }

    #[test]
    fn bl4645_validate_zero_quantity_rejected() {
        let amendment = SubscriptionAmendment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subscription_id: Uuid::new_v4(),
            amendment_number: "AMD-V2".into(),
            amendment_type: AmendmentType::ChangeQuantity,
            status: AmendmentStatus::Draft,
            effective_date: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            description: "Zero qty".into(),
            old_quantity: Some(5),
            new_quantity: Some(0),
            old_amount: None,
            new_amount: None,
            new_term_months: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(validate_amendment(&amendment).is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE rows 56 & 60: catalogue variants and the promotions engine
// ---------------------------------------------------------------------------

/// BL4666 row 56: a purchasable variant of a catalogue product (size, colour, ...).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductVariant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub product_id: Uuid,
    pub sku: String,
    pub name: String,
    pub category: Option<String>,
    pub attributes: Vec<(String, String)>,
    pub unit_price: Decimal,
    pub active: bool,
}

/// BL4666 row 56: a variant is valid when its SKU and name are set, its price is
/// non-negative, its attributes are non-blank name=value pairs and its category is named.
pub fn validate_variant(variant: &ProductVariant) -> std::result::Result<(), String> {
    if variant.sku.trim().is_empty() {
        return Err("variant sku is required".into());
    }
    if variant.name.trim().is_empty() {
        return Err("variant name is required".into());
    }
    if variant.unit_price < Decimal::ZERO {
        return Err("variant unit_price must be non-negative".into());
    }
    if let Some(category) = &variant.category {
        if category.trim().is_empty() {
            return Err("variant category must not be blank".into());
        }
    }
    for (name, value) in &variant.attributes {
        if name.trim().is_empty() || value.trim().is_empty() {
            return Err("variant attributes must be non-blank name=value pairs".into());
        }
    }
    Ok(())
}

/// BL4828 row 56: a node of the product catalogue's category tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProductCategory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

/// BL4828 row 56: ids of `category_id` and all its ancestors, nearest first —
/// the breadcrumb path. The node itself must exist in `categories`.
pub fn category_ancestors(category_id: Uuid, categories: &[ProductCategory]) -> Vec<Uuid> {
    let mut path = Vec::new();
    let mut current = Some(category_id);
    while let Some(id) = current {
        match categories.iter().find(|c| c.id == id) {
            Some(c) => {
                path.push(c.id);
                current = c.parent_id;
            }
            None => break,
        }
    }
    path
}

/// BL4828 row 56: a category may not be its own ancestor (no cycles) and its
/// parent must exist in the tree when set.
pub fn validate_category_placement(
    category_id: Uuid,
    parent_id: Option<Uuid>,
    categories: &[ProductCategory],
) -> std::result::Result<(), String> {
    if let Some(parent) = parent_id {
        if parent == category_id {
            return Err("a category cannot be its own parent".into());
        }
        if !categories.iter().any(|c| c.id == parent) {
            return Err("parent category does not exist".into());
        }
        // Walking up from the parent must never reach the child (cycle).
        let parent_path = category_ancestors(parent, categories);
        if parent_path.contains(&category_id) {
            return Err("category placement would create a cycle".into());
        }
    }
    Ok(())
}

/// BL4666 row 60: a promotion (coupon) that discounts a cart or quote subtotal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Promotion {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub code: String,
    pub discount_percent: Decimal,
    /// The subtotal that must be reached before the promotion applies.
    pub min_subtotal: Decimal,
    /// The most the promotion may discount; None means uncapped.
    pub max_discount: Option<Decimal>,
    pub active: bool,
}

/// BL4666 row 60: apply a promotion to a subtotal, returning the discount amount.
/// An inactive promotion, a subtotal below the minimum, or a percent outside 0..=100 fails.
pub fn apply_promotion(
    subtotal: Decimal,
    promo: &Promotion,
) -> std::result::Result<Decimal, String> {
    if !promo.active {
        return Err(format!("promotion {} is not active", promo.code));
    }
    if subtotal < promo.min_subtotal {
        return Err(format!(
            "subtotal {subtotal} is below the {} minimum for {}",
            promo.min_subtotal, promo.code
        ));
    }
    if promo.discount_percent < Decimal::ZERO || promo.discount_percent > Decimal::from(100) {
        return Err("promotion discount_percent must be between 0 and 100".into());
    }
    let mut discount = subtotal * promo.discount_percent / Decimal::from(100);
    if let Some(cap) = promo.max_discount {
        if discount > cap {
            discount = cap;
        }
    }
    Ok(discount)
}

#[cfg(test)]
mod bl4666_tests {
    use super::*;

    fn dec(v: i64) -> Decimal {
        Decimal::from(v)
    }

    fn variant() -> ProductVariant {
        ProductVariant {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            product_id: Uuid::new_v4(),
            sku: "SHIRT-M-BLUE".into(),
            name: "Blue shirt, medium".into(),
            category: Some("apparel".into()),
            attributes: vec![
                ("size".into(), "M".into()),
                ("colour".into(), "blue".into()),
            ],
            unit_price: dec(29),
            active: true,
        }
    }

    #[test]
    fn bl4828_row56_category_tree_ancestors_and_cycles() {
        let root = ProductCategory { id: Uuid::new_v4(), tenant_id: Uuid::new_v4(), parent_id: None, name: "Apparel".into() };
        let child = ProductCategory { id: Uuid::new_v4(), tenant_id: root.tenant_id, parent_id: Some(root.id), name: "Shirts".into() };
        let grand = ProductCategory { id: Uuid::new_v4(), tenant_id: root.tenant_id, parent_id: Some(child.id), name: "Dress shirts".into() };
        let tree = vec![root.clone(), child.clone(), grand.clone()];
        assert_eq!(category_ancestors(grand.id, &tree), vec![grand.id, child.id, root.id]);
        assert_eq!(category_ancestors(root.id, &tree), vec![root.id]);
        assert!(validate_category_placement(grand.id, Some(child.id), &tree).is_ok());
        assert!(validate_category_placement(root.id, Some(grand.id), &tree).is_err(), "cycle rejected");
        assert!(validate_category_placement(child.id, Some(child.id), &tree).is_err(), "self-parent rejected");
        assert!(validate_category_placement(child.id, Some(Uuid::new_v4()), &tree).is_err(), "unknown parent rejected");
    }

    #[test]
    fn bl4666_variant_accepts_a_valid_record() {
        assert!(validate_variant(&variant()).is_ok());
    }

    #[test]
    fn bl4666_variant_rejects_blank_sku_and_negative_price() {
        let mut v = variant();
        v.sku = "  ".into();
        assert!(validate_variant(&v).is_err());
        let mut v = variant();
        v.unit_price = dec(-1);
        assert!(validate_variant(&v).is_err());
    }

    #[test]
    fn bl4666_variant_rejects_blank_attribute() {
        let mut v = variant();
        v.attributes = vec![("size".into(), " ".into())];
        assert!(validate_variant(&v).is_err());
    }

    #[test]
    fn bl4666_variant_rejects_blank_category() {
        let mut v = variant();
        v.category = Some("  ".into());
        assert!(validate_variant(&v).is_err());
    }

    fn promo() -> Promotion {
        Promotion {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            code: "SPRING10".into(),
            discount_percent: dec(10),
            min_subtotal: dec(50),
            max_discount: None,
            active: true,
        }
    }

    #[test]
    fn bl4666_promotion_discounts_percent_of_subtotal() {
        let d = apply_promotion(dec(200), &promo()).unwrap();
        assert_eq!(d, dec(20));
    }

    #[test]
    fn bl4666_promotion_respects_minimum_subtotal() {
        let err = apply_promotion(dec(49), &promo()).unwrap_err();
        assert!(err.contains("below the"), "{err}");
    }

    #[test]
    fn bl4666_promotion_is_capped_by_max_discount() {
        let mut p = promo();
        p.max_discount = Some(dec(15));
        let d = apply_promotion(dec(200), &p).unwrap();
        assert_eq!(d, dec(15));
    }

    #[test]
    fn bl4666_inactive_promotion_fails() {
        let mut p = promo();
        p.active = false;
        assert!(apply_promotion(dec(200), &p).is_err());
    }

    #[test]
    fn bl4666_promotion_rejects_percent_over_100() {
        let mut p = promo();
        p.discount_percent = dec(101);
        assert!(apply_promotion(dec(200), &p).is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4665 COVERAGE row 11: contract management (terms, renewals)
// ---------------------------------------------------------------------------

/// Status of a customer contract through its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractStatus {
    Draft,
    Active,
    Expiring,
    Expired,
    Terminated,
}

impl ContractStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
            Self::Expiring => "expiring",
            Self::Expired => "expired",
            Self::Terminated => "terminated",
        }
    }

    pub fn can_transition_to(self, target: Self) -> bool {
        use ContractStatus::*;
        matches!(
            (self, target),
            (Draft, Active)
                | (Draft, Terminated)
                | (Active, Expiring)
                | (Active, Terminated)
                | (Expiring, Active)   // renewed
                | (Expiring, Expired)
                | (Expired, Active) // renewed after expiry
        )
    }
}

/// A customer contract: agreed terms, a start date and a term in months,
/// with an auto-renew flag (row 11: terms, renewals).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contract {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub contract_number: String,
    pub status: ContractStatus,
    pub start_date: NaiveDate,
    pub term_months: u32,
    pub auto_renew: bool,
    pub annual_value: Decimal,
    pub notice_period_days: u32,
    pub special_terms: Option<String>,
}

impl Contract {
    /// The date the current term ends.
    pub fn end_date(&self) -> NaiveDate {
        compute_term_end(self.start_date, self.term_months)
    }

    /// BL4665 row 11: the next renewal date. With auto-renew the contract
    /// rolls into a new term on the end date; without it the contract
    /// simply expires (None).
    pub fn next_renewal_date(&self) -> Option<NaiveDate> {
        if self.auto_renew {
            Some(self.end_date())
        } else {
            None
        }
    }

    /// Transition the contract's status, enforcing the state machine.
    pub fn transition(&mut self, target: ContractStatus) -> std::result::Result<(), String> {
        if !self.status.can_transition_to(target) {
            return Err(format!(
                "cannot transition contract from {} to {}",
                self.status.as_str(),
                target.as_str()
            ));
        }
        self.status = target;
        Ok(())
    }

    /// Renew the contract for another term: only valid on Active or Expiring
    /// (or Expired, a re-sign) and advances start_date to the old end date.
    pub fn renew(&mut self) -> std::result::Result<(), String> {
        match self.status {
            ContractStatus::Active | ContractStatus::Expiring | ContractStatus::Expired => {
                self.start_date = self.end_date();
                self.status = ContractStatus::Active;
                Ok(())
            }
            other => Err(format!("cannot renew a {} contract", other.as_str())),
        }
    }
}

/// BL4665 row 11: term end date for a start plus N whole months.
pub fn compute_term_end(start: NaiveDate, term_months: u32) -> NaiveDate {
    let months = start.year() * 12 + start.month0() as i32 + term_months as i32;
    let year = months / 12;
    let month0 = months % 12;
    let day = start.day().min(days_in_month(year, (month0 + 1) as u32));
    NaiveDate::from_ymd_opt(year, (month0 + 1) as u32, day).unwrap_or(start)
}

// ---------------------------------------------------------------------------
// BL4665 COVERAGE row 93: quote templates (branded PDF documents)
// ---------------------------------------------------------------------------

/// BL4665 row 93: a branded quote template that renders a quote into a
/// document model (which the PDF pipeline turns into pages).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Brand accent as a hex string like "#1f6feb".
    pub brand_accent_hex: String,
    /// Ordered section names rendered into the document.
    pub sections: Vec<String>,
    /// Footer text (terms, registration numbers...).
    pub footer_text: Option<String>,
}

/// One rendered block of a quote document.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentBlock {
    pub kind: &'static str,
    pub text: String,
}

/// BL4665 row 93: render a quote into ordered document blocks using the
/// template's sections. Currency is prepended to money amounts.
pub fn render_quote_document(
    quote: &Quote,
    template: &QuoteTemplate,
) -> std::result::Result<Vec<DocumentBlock>, String> {
    if template.name.trim().is_empty() {
        return Err("template name is required".into());
    }
    let hex = template.brand_accent_hex.trim();
    let valid_hex =
        hex.len() == 7 && hex.starts_with('#') && hex[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !valid_hex {
        return Err("brand_accent_hex must be like #1f6feb".into());
    }
    let mut blocks = Vec::new();
    for section in &template.sections {
        match section.as_str() {
            "header" => blocks.push(DocumentBlock {
                kind: "header",
                text: format!("Quote {}", quote.quote_number),
            }),
            "lines" => {
                for line in &quote.lines {
                    blocks.push(DocumentBlock {
                        kind: "line",
                        text: format!(
                            "{} x{} {} {}",
                            line.description.clone().unwrap_or_default(),
                            line.quantity,
                            quote.currency_code,
                            line.net_amount
                        ),
                    });
                }
            }
            "totals" => blocks.push(DocumentBlock {
                kind: "totals",
                text: format!(
                    "{} {}: subtotal {} discount {} total {}",
                    quote.currency_code,
                    "incl. tax",
                    quote.subtotal,
                    quote.total_discount,
                    quote.grand_total
                ),
            }),
            "footer" => {
                if let Some(footer) = &template.footer_text {
                    blocks.push(DocumentBlock {
                        kind: "footer",
                        text: footer.clone(),
                    });
                }
            }
            other => return Err(format!("unknown template section {other}")),
        }
    }
    Ok(blocks)
}

// ---------------------------------------------------------------------------
// BL4665 COVERAGE row 94: approval workflows (discount thresholds)
// ---------------------------------------------------------------------------

/// BL4665 row 94: a single approval level: discounts at or above
/// `discount_percent` need a user with this role to approve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalLevel {
    pub discount_percent: Decimal,
    pub approver_role: String,
}

/// BL4665 row 94: an approval chain, cheapest first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalWorkflow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub levels: Vec<ApprovalLevel>,
}

/// BL4665 row 94: which approvals a quote discount needs. Returns the levels
/// whose threshold is met, ordered highest threshold first (most senior last).
pub fn required_approvals(
    workflow: &ApprovalWorkflow,
    discount_percent: Decimal,
) -> Vec<&ApprovalLevel> {
    let mut needed: Vec<&ApprovalLevel> = workflow
        .levels
        .iter()
        .filter(|l| discount_percent >= l.discount_percent)
        .collect();
    needed.sort_by_key(|l| std::cmp::Reverse(l.discount_percent));
    needed
}

/// BL4665 row 94: can this set of granted roles approve the quote?
pub fn quote_is_approved(
    workflow: &ApprovalWorkflow,
    discount_percent: Decimal,
    approver_roles: &[&str],
) -> bool {
    required_approvals(workflow, discount_percent)
        .iter()
        .all(|l| approver_roles.contains(&l.approver_role.as_str()))
}

#[cfg(test)]
mod bl4665_tests {
    use super::*;

    fn dec(v: i64) -> Decimal {
        Decimal::from(v)
    }

    fn contract() -> Contract {
        Contract {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            contract_number: "CT-2026-001".into(),
            status: ContractStatus::Draft,
            start_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            term_months: 12,
            auto_renew: true,
            annual_value: dec(120000),
            notice_period_days: 30,
            special_terms: None,
        }
    }

    #[test]
    fn bl4665_contract_term_end_handles_short_months() {
        // 31 Jan + 1 month lands on 28 Feb 2026 (not a leap year).
        let c = contract();
        assert_eq!(c.end_date(), NaiveDate::from_ymd_opt(2027, 1, 31).unwrap());
        let mut c = contract();
        c.term_months = 1;
        assert_eq!(c.end_date(), NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    }

    #[test]
    fn bl4665_contract_renewal_only_with_auto_renew() {
        let mut c = contract();
        assert_eq!(c.next_renewal_date(), Some(c.end_date()));
        c.auto_renew = false;
        assert_eq!(c.next_renewal_date(), None);
    }

    #[test]
    fn bl4665_contract_state_machine_and_renew() {
        let mut c = contract();
        assert!(c.transition(ContractStatus::Active).is_ok());
        assert!(
            c.transition(ContractStatus::Expired).is_err(),
            "active cannot expire directly"
        );
        assert!(c.transition(ContractStatus::Expiring).is_ok());
        let old_start = c.start_date;
        assert!(c.renew().is_ok());
        assert_eq!(c.status, ContractStatus::Active);
        assert_eq!(c.start_date, old_start + chrono::Months::new(12));
        let mut c = contract();
        assert!(c.renew().is_err(), "cannot renew a draft");
    }

    #[test]
    fn bl4665_contract_terminated_is_terminal() {
        let mut c = contract();
        c.transition(ContractStatus::Active).unwrap();
        c.transition(ContractStatus::Terminated).unwrap();
        assert!(c.transition(ContractStatus::Active).is_err());
        assert!(c.renew().is_err());
    }

    fn quote() -> Quote {
        Quote {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            quote_number: "Q-1001".into(),
            account_id: Uuid::new_v4(),
            contact_id: None,
            status: QuoteStatus::Draft,
            currency_code: "EUR".into(),
            subtotal: dec(900),
            total_discount: dec(90),
            tax_amount: dec(171),
            grand_total: dec(981),
            valid_until: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            approval_process_id: None,
            notes: None,
            created_by: Uuid::new_v4(),
            lines: vec![QuoteLine {
                id: Uuid::new_v4(),
                quote_id: Uuid::new_v4(),
                product_id: Uuid::new_v4(),
                line_number: 1,
                quantity: dec(3),
                unit_price: dec(300),
                list_price: dec(300),
                discount_percent: dec(10),
                discount_amount: dec(90),
                net_amount: dec(810),
                subscription_term_months: None,
                description: Some("Platform licence".into()),
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn template() -> QuoteTemplate {
        QuoteTemplate {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Standard 2026".into(),
            brand_accent_hex: "#1f6feb".into(),
            sections: vec![
                "header".into(),
                "lines".into(),
                "totals".into(),
                "footer".into(),
            ],
            footer_text: Some("Terms apply.".into()),
        }
    }

    #[test]
    fn bl4665_quote_template_renders_ordered_blocks() {
        let q = quote();
        let t = template();
        let blocks = render_quote_document(&q, &t).unwrap();
        let kinds: Vec<&'static str> = blocks.iter().map(|b| b.kind).collect();
        assert_eq!(kinds, vec!["header", "line", "totals", "footer"]);
        assert!(blocks[0].text.contains("Q-1001"));
        assert!(blocks[1].text.contains("EUR"));
        assert!(blocks[3].text.contains("Terms apply."));
    }

    #[test]
    fn bl4665_quote_template_rejects_bad_brand_and_unknown_section() {
        let q = quote();
        let mut t = template();
        t.brand_accent_hex = "blue".into();
        assert!(render_quote_document(&q, &t).is_err());
        let mut t = template();
        t.sections.push("mystery".into());
        let err = render_quote_document(&q, &t).unwrap_err();
        assert!(err.contains("unknown template section"), "{err}");
    }

    fn workflow() -> ApprovalWorkflow {
        ApprovalWorkflow {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Discount approvals".into(),
            levels: vec![
                ApprovalLevel {
                    discount_percent: dec(10),
                    approver_role: "sales_manager".into(),
                },
                ApprovalLevel {
                    discount_percent: dec(25),
                    approver_role: "vp_sales".into(),
                },
            ],
        }
    }

    #[test]
    fn bl4665_small_discount_needs_no_approval() {
        let w = workflow();
        assert!(required_approvals(&w, dec(9)).is_empty());
        assert!(quote_is_approved(&w, dec(9), &[]));
    }

    #[test]
    fn bl4665_threshold_discount_needs_its_level() {
        let w = workflow();
        let needed = required_approvals(&w, dec(12));
        assert_eq!(needed.len(), 1);
        assert_eq!(needed[0].approver_role, "sales_manager");
        assert!(!quote_is_approved(&w, dec(12), &["rep"]));
        assert!(quote_is_approved(&w, dec(12), &["sales_manager"]));
    }

    #[test]
    fn bl4665_stacked_discounts_need_every_level() {
        let w = workflow();
        let needed = required_approvals(&w, dec(30));
        assert_eq!(needed.len(), 2);
        // most senior (highest threshold) first
        assert_eq!(needed[0].approver_role, "vp_sales");
        assert!(quote_is_approved(
            &w,
            dec(30),
            &["sales_manager", "vp_sales"]
        ));
        assert!(!quote_is_approved(&w, dec(30), &["vp_sales"]));
    }
}
