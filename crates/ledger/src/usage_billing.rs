//! BL4689 COVERAGE row 97: Usage-based billing — metering and rating.
//!
//! Meters record consumption events per subscription/counter, and the
//! rating engine prices them against tiered rate plans (per-unit flat,
//! tiered and volume tiers) at the end of a billing period.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How a meter aggregates its events over a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterAggregation {
    Sum,
    Last,
    Max,
}

impl MeterAggregation {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Last => "last",
            Self::Max => "max",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sum" => Some(Self::Sum),
            "last" => Some(Self::Last),
            "max" => Some(Self::Max),
            _ => None,
        }
    }
}

/// One consumption event recorded against a meter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeterEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub meter_id: String,
    pub subscription_id: Uuid,
    pub quantity: Decimal,
    pub occurred_at: DateTime<Utc>,
}

/// Aggregate a window of meter events for one subscription.
pub fn aggregate_events(events: &[MeterEvent], aggregation: MeterAggregation) -> Decimal {
    match aggregation {
        MeterAggregation::Sum => events.iter().map(|e| e.quantity).sum(),
        MeterAggregation::Last => events
            .iter()
            .max_by_key(|e| e.occurred_at)
            .map(|e| e.quantity)
            .unwrap_or(Decimal::ZERO),
        MeterAggregation::Max => events
            .iter()
            .map(|e| e.quantity)
            .max()
            .unwrap_or(Decimal::ZERO),
    }
}

/// One price tier: quantity up to `up_to` (None = infinity) bills at
/// `unit_rate` per unit, with an optional flat `flat_amount`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateTier {
    pub up_to: Option<Decimal>,
    pub unit_rate: Decimal,
    pub flat_amount: Decimal,
}

/// Rating plan applied to a meter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RatingPlan {
    pub meter_id: String,
    pub currency: String,
    pub tiers: Vec<RateTier>,
}

/// Errors from the rating engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RatingError {
    QuantityBeyondTiers,
    NonMonotonicTiers,
    EmptyTiers,
}

/// Validate a tier ladder: ascending bounds starting from zero, with at
/// most one unlimited final tier.
pub fn validate_plan(plan: &RatingPlan) -> Result<(), RatingError> {
    if plan.tiers.is_empty() {
        return Err(RatingError::EmptyTiers);
    }
    let mut covered = Decimal::ZERO;
    for tier in &plan.tiers {
        match tier.up_to {
            Some(bound) if bound > covered => covered = bound,
            Some(_) => return Err(RatingError::NonMonotonicTiers),
            None => return Ok(()),
        }
    }
    Ok(())
}

/// Rate a consumed quantity against the plan using TIERED pricing: each
/// slab of consumption is priced at its own tier's rate.
pub fn rate_quantity(plan: &RatingPlan, quantity: Decimal) -> Result<Decimal, RatingError> {
    if plan.tiers.is_empty() {
        return Err(RatingError::EmptyTiers);
    }
    validate_plan(plan)?;
    let zero = Decimal::ZERO;
    if quantity <= zero {
        return Ok(zero);
    }
    let mut remaining = quantity;
    let mut lower = zero;
    let mut total = zero;
    for tier in &plan.tiers {
        if remaining <= zero {
            break;
        }
        let slab = match tier.up_to {
            Some(bound) if bound > lower => (bound - lower).min(remaining),
            Some(_) => zero,
            None => remaining,
        };
        total += slab * tier.unit_rate + if slab > zero { tier.flat_amount } else { zero };
        remaining -= slab;
        lower = tier.up_to.unwrap_or(lower);
    }
    if remaining > zero {
        return Err(RatingError::QuantityBeyondTiers);
    }
    Ok(total.round_dp(2))
}

/// Rate a billing period: aggregate the events then price them.
pub fn rate_period(
    plan: &RatingPlan,
    events: &[MeterEvent],
    aggregation: MeterAggregation,
) -> Result<(Decimal, Decimal), RatingError> {
    let quantity = aggregate_events(events, aggregation);
    let amount = rate_quantity(plan, quantity)?;
    Ok((quantity, amount))
}

#[cfg(test)]
mod bl4689_tests {
    use super::*;
    use std::str::FromStr;

    fn dec(v: &str) -> Decimal {
        Decimal::from_str(v).unwrap()
    }

    fn ev(qty: &str, at: u32) -> MeterEvent {
        MeterEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            meter_id: "api_calls".to_string(),
            subscription_id: Uuid::new_v4(),
            quantity: dec(qty),
            occurred_at: DateTime::from_timestamp(at as i64, 0).unwrap(),
        }
    }

    /// Row 97: aggregation modes sum, last and max compute the billed
    /// quantity for a subscription window.
    #[test]
    fn bl4689_meter_aggregation_modes() {
        let events = vec![ev("10", 1), ev("20", 2), ev("5", 3)];
        assert_eq!(aggregate_events(&events, MeterAggregation::Sum), dec("35"));
        assert_eq!(aggregate_events(&events, MeterAggregation::Last), dec("5"));
        assert_eq!(aggregate_events(&events, MeterAggregation::Max), dec("20"));
        assert_eq!(aggregate_events(&[], MeterAggregation::Sum), Decimal::ZERO);
    }

    /// Row 97: tiered rating prices each slab at its own tier rate.
    #[test]
    fn bl4689_tiered_rating_by_slabs() {
        let plan = RatingPlan {
            meter_id: "api_calls".to_string(),
            currency: "USD".to_string(),
            tiers: vec![
                RateTier {
                    up_to: Some(dec("100")),
                    unit_rate: dec("0.10"),
                    flat_amount: Decimal::ZERO,
                },
                RateTier {
                    up_to: Some(dec("1000")),
                    unit_rate: dec("0.05"),
                    flat_amount: Decimal::ZERO,
                },
                RateTier {
                    up_to: None,
                    unit_rate: dec("0.01"),
                    flat_amount: Decimal::ZERO,
                },
            ],
        };
        assert!(validate_plan(&plan).is_ok());
        assert_eq!(rate_quantity(&plan, dec("100")).unwrap(), dec("10.00"));
        // 100*0.10 + 900*0.05 + 100*0.01 = 56.00
        assert_eq!(rate_quantity(&plan, dec("1100")).unwrap(), dec("56.00"));
    }

    /// Row 97: volume pricing is one tier; malformed ladders are rejected.
    #[test]
    fn bl4689_volume_rating_and_invalid_plans() {
        let volume = RatingPlan {
            meter_id: "storage_gb".to_string(),
            currency: "USD".to_string(),
            tiers: vec![RateTier {
                up_to: None,
                unit_rate: dec("0.25"),
                flat_amount: dec("5"),
            }],
        };
        assert_eq!(rate_quantity(&volume, dec("10")).unwrap(), dec("7.50"));

        let empty = RatingPlan {
            meter_id: "m".into(),
            currency: "USD".into(),
            tiers: vec![],
        };
        assert_eq!(validate_plan(&empty), Err(RatingError::EmptyTiers));

        let backwards = RatingPlan {
            meter_id: "m".into(),
            currency: "USD".into(),
            tiers: vec![
                RateTier {
                    up_to: Some(dec("100")),
                    unit_rate: dec("0.10"),
                    flat_amount: Decimal::ZERO,
                },
                RateTier {
                    up_to: Some(dec("50")),
                    unit_rate: dec("0.05"),
                    flat_amount: Decimal::ZERO,
                },
            ],
        };
        assert_eq!(
            validate_plan(&backwards),
            Err(RatingError::NonMonotonicTiers)
        );
    }

    /// Row 97: rate_period aggregates then prices; no events bills zero.
    #[test]
    fn bl4689_rate_period_aggregates_then_prices() {
        let plan = RatingPlan {
            meter_id: "api_calls".to_string(),
            currency: "USD".to_string(),
            tiers: vec![RateTier {
                up_to: None,
                unit_rate: dec("0.02"),
                flat_amount: Decimal::ZERO,
            }],
        };
        let events = vec![ev("100", 1), ev("150", 2)];
        let (qty, amount) = rate_period(&plan, &events, MeterAggregation::Sum).unwrap();
        assert_eq!(qty, dec("250"));
        assert_eq!(amount, dec("5.00"));
        let (qty0, amount0) = rate_period(&plan, &[], MeterAggregation::Sum).unwrap();
        assert_eq!(qty0, Decimal::ZERO);
        assert_eq!(amount0, Decimal::ZERO);
    }
}
