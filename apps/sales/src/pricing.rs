//! BL4573: Pricing conditions engine — list price, discount, surcharge, freight.
//!
//! SAP SD-style condition technique: each line item carries an ordered list of
//! pricing conditions that are applied in priority order to compute the net
//! line amount before tax.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Types of pricing conditions (SAP SD condition types).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionType {
    /// Base list price per unit.
    ListPrice,
    /// Absolute discount (negative amount subtracted from running total).
    Discount,
    /// Percentage discount (amount is the percentage, e.g. 15 = 15%).
    DiscountPercent,
    /// Surcharge added to the running total.
    Surcharge,
    /// Freight/shipping charge.
    Freight,
    /// Tax condition (amount is the tax rate percentage).
    Tax,
}

/// A single pricing condition on a line item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingCondition {
    pub condition_type: ConditionType,
    /// For absolute types: the monetary amount.
    /// For percentage types: the percentage value (e.g. 15 = 15%).
    pub amount: Decimal,
    /// Lower number = applied first.
    pub priority: u32,
}

/// Engine that computes net amounts from pricing conditions.
pub struct PricingEngine;

impl PricingEngine {
    pub fn new() -> Self {
        Self
    }

    /// Compute the net amount from a sorted list of pricing conditions.
    /// Conditions are applied in priority order:
    /// - ListPrice sets the base.
    /// - Discount subtracts an absolute amount.
    /// - DiscountPercent subtracts a percentage of the current running total.
    /// - Surcharge adds an absolute amount.
    /// - Freight adds an absolute amount.
    /// - Tax is excluded from net computation (handled separately).
    pub fn compute_net(&self, conditions: &[PricingCondition]) -> Decimal {
        let mut sorted: Vec<&PricingCondition> = conditions.iter().collect();
        sorted.sort_by_key(|c| c.priority);

        let mut net = Decimal::ZERO;

        for cond in sorted {
            match cond.condition_type {
                ConditionType::ListPrice => {
                    net = cond.amount;
                }
                ConditionType::Discount => {
                    net += cond.amount; // amount is negative for discounts
                }
                ConditionType::DiscountPercent => {
                    let pct = cond.amount / Decimal::from(100);
                    net -= net * pct;
                }
                ConditionType::Surcharge | ConditionType::Freight => {
                    net += cond.amount;
                }
                ConditionType::Tax => {
                    // Tax is not part of net; it's computed separately via country pack.
                }
            }
        }

        net
    }
}

impl Default for PricingEngine {
    fn default() -> Self {
        Self::new()
    }
}
