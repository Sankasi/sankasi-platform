// ---------------------------------------------------------------------------
// BL4645: Row #53 — Loyalty management (points, tiers)
// Salesforce Loyalty Management equivalent: tiered loyalty programmes with
// point accrual, redemption, tier qualification and expiry rules.
// ---------------------------------------------------------------------------

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Loyalty programme configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyProgramme {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub points_currency_name: String,      // e.g. "Stars", "Miles"
    pub points_per_currency_unit: Decimal, // points earned per $1 spent
    pub redemption_rate: Decimal,          // currency units per point redeemed
    pub min_redemption_points: u64,
    pub points_expiry_days: Option<u32>, // None = no expiry
    pub tiers: Vec<LoyaltyTier>,
    pub created_at: DateTime<Utc>,
}

/// A loyalty tier with qualification thresholds and benefits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyTier {
    pub name: String,              // e.g. "Silver", "Gold", "Platinum"
    pub rank: u32,                 // higher = better tier
    pub qualification_points: u64, // lifetime points needed
    pub multiplier: Decimal,       // earning multiplier (1.0 = base rate)
    pub benefits: Vec<String>,     // benefit descriptions
}

/// A member's loyalty account state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyMember {
    pub contact_id: Uuid,
    pub programme_id: Uuid,
    pub current_points: i64,
    pub lifetime_points: u64,
    pub tier_name: String,
    pub last_earned_at: Option<DateTime<Utc>>,
    pub last_redeemed_at: Option<DateTime<Utc>>,
}

/// Input for accruing loyalty points from a transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccruePointsInput {
    pub contact_id: Uuid,
    pub programme_id: Uuid,
    pub spend_amount: Decimal,
    pub transaction_date: NaiveDate,
    pub description: String,
}

/// Result of a points accrual operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccruePointsResult {
    pub points_earned: u64,
    pub new_balance: i64,
    pub new_lifetime: u64,
    pub tier_changed: Option<TierChange>,
}

/// Notification when a member changes tier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierChange {
    pub previous_tier: String,
    pub new_tier: String,
    pub direction: TierChangeDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierChangeDirection {
    Upgrade,
    Downgrade,
}

/// Input for redeeming loyalty points.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedeemPointsInput {
    pub contact_id: Uuid,
    pub programme_id: Uuid,
    pub points_to_redeem: u64,
    pub description: String,
}

/// Result of a points redemption operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedeemPointsResult {
    pub points_redeemed: u64,
    pub currency_value: Decimal,
    pub new_balance: i64,
    pub tier_changed: Option<TierChange>,
}

/// Validate a loyalty programme configuration.
pub fn validate_loyalty_programme(programme: &LoyaltyProgramme) -> Result<(), String> {
    if programme.name.is_empty() {
        return Err("programme name must not be empty".into());
    }
    if programme.points_per_currency_unit <= Decimal::ZERO {
        return Err("points_per_currency_unit must be positive".into());
    }
    if programme.redemption_rate <= Decimal::ZERO {
        return Err("redemption_rate must be positive".into());
    }
    if programme.tiers.is_empty() {
        return Err("programme must have at least one tier".into());
    }
    // Tiers must have unique ranks and ascending qualification thresholds
    let mut prev_rank = 0u32;
    let mut prev_qual = 0u64;
    for tier in &programme.tiers {
        if tier.rank <= prev_rank {
            return Err(format!(
                "tier '{}' rank {} must be greater than previous rank {}",
                tier.name, tier.rank, prev_rank
            ));
        }
        if tier.qualification_points < prev_qual {
            return Err(format!(
                "tier '{}' qualification {} must be >= previous {}",
                tier.name, tier.qualification_points, prev_qual
            ));
        }
        if tier.multiplier <= Decimal::ZERO {
            return Err(format!("tier '{}' multiplier must be positive", tier.name));
        }
        prev_rank = tier.rank;
        prev_qual = tier.qualification_points;
    }
    Ok(())
}

/// Determine which tier a member qualifies for based on lifetime points.
pub fn resolve_tier(programme: &LoyaltyProgramme, lifetime_points: u64) -> &LoyaltyTier {
    let mut best = &programme.tiers[0];
    for tier in programme.tiers.iter().skip(1) {
        if lifetime_points >= tier.qualification_points && tier.rank > best.rank {
            best = tier;
        }
    }
    best
}

/// Calculate points earned from a spend amount, applying the member's tier multiplier.
pub fn calculate_points_earned(
    programme: &LoyaltyProgramme,
    spend_amount: Decimal,
    tier_multiplier: Decimal,
) -> u64 {
    let raw = spend_amount * programme.points_per_currency_unit * tier_multiplier;
    // Truncate to whole points
    raw.to_string()
        .split('.')
        .next()
        .unwrap_or("0")
        .parse::<u64>()
        .unwrap_or(0)
}

/// Calculate the currency value of redeemed points.
pub fn calculate_redemption_value(programme: &LoyaltyProgramme, points: u64) -> Decimal {
    Decimal::from(points) * programme.redemption_rate
}

/// Validate a redemption request against the member's balance and programme rules.
pub fn validate_redemption(
    member: &LoyaltyMember,
    programme: &LoyaltyProgramme,
    input: &RedeemPointsInput,
) -> Result<(), String> {
    if input.points_to_redeem == 0 {
        return Err("redemption amount must be positive".into());
    }
    if input.points_to_redeem < programme.min_redemption_points {
        return Err(format!(
            "minimum redemption is {} points",
            programme.min_redemption_points
        ));
    }
    if input.points_to_redeem as i64 > member.current_points {
        return Err(format!(
            "insufficient balance: have {}, want {}",
            member.current_points, input.points_to_redeem
        ));
    }
    Ok(())
}

/// Process a points accrual: compute earned points, update balances, check tier change.
pub fn process_accrual(
    programme: &LoyaltyProgramme,
    member: &LoyaltyMember,
    input: &AccruePointsInput,
) -> Result<AccruePointsResult, String> {
    if input.spend_amount <= Decimal::ZERO {
        return Err("spend amount must be positive".into());
    }
    let current_tier = resolve_tier(programme, member.lifetime_points);
    let points_earned =
        calculate_points_earned(programme, input.spend_amount, current_tier.multiplier);
    let new_balance = member.current_points + points_earned as i64;
    let new_lifetime = member.lifetime_points + points_earned;
    let new_tier = resolve_tier(programme, new_lifetime);
    let tier_changed = if new_tier.rank != current_tier.rank {
        Some(TierChange {
            previous_tier: current_tier.name.clone(),
            new_tier: new_tier.name.clone(),
            direction: if new_tier.rank > current_tier.rank {
                TierChangeDirection::Upgrade
            } else {
                TierChangeDirection::Downgrade
            },
        })
    } else {
        None
    };
    Ok(AccruePointsResult {
        points_earned,
        new_balance,
        new_lifetime,
        tier_changed,
    })
}

/// Process a points redemption: validate, compute currency value, update balance.
pub fn process_redemption(
    programme: &LoyaltyProgramme,
    member: &LoyaltyMember,
    input: &RedeemPointsInput,
) -> Result<RedeemPointsResult, String> {
    validate_redemption(member, programme, input)?;
    let currency_value = calculate_redemption_value(programme, input.points_to_redeem);
    let new_balance = member.current_points - input.points_to_redeem as i64;
    // Redemption does not reduce lifetime points, so tier cannot downgrade from redemption alone
    Ok(RedeemPointsResult {
        points_redeemed: input.points_to_redeem,
        currency_value,
        new_balance,
        tier_changed: None,
    })
}

/// Check whether points have expired based on programme rules and last activity date.
pub fn are_points_expired(
    programme: &LoyaltyProgramme,
    last_earned_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    match (programme.points_expiry_days, last_earned_at) {
        (Some(days), Some(earned)) => {
            let expiry = earned + chrono::Duration::days(days as i64);
            now > expiry
        }
        _ => false, // no expiry policy or no activity = not expired
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4645_loyalty_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64, scale: u32) -> Decimal {
        Decimal::from_i64(n).unwrap() / Decimal::from_i64(10i64.pow(scale)).unwrap()
    }

    fn sample_programme() -> LoyaltyProgramme {
        LoyaltyProgramme {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Star Rewards".into(),
            points_currency_name: "Stars".into(),
            points_per_currency_unit: dec(100, 0), // 100 points per $1
            redemption_rate: dec(1, 2),            // $0.01 per point
            min_redemption_points: 500,
            points_expiry_days: Some(365),
            tiers: vec![
                LoyaltyTier {
                    name: "Bronze".into(),
                    rank: 1,
                    qualification_points: 0,
                    multiplier: dec(100, 2), // 1.0x
                    benefits: vec!["Earn points".into()],
                },
                LoyaltyTier {
                    name: "Silver".into(),
                    rank: 2,
                    qualification_points: 5000,
                    multiplier: dec(150, 2), // 1.5x
                    benefits: vec!["Priority support".into(), "Birthday bonus".into()],
                },
                LoyaltyTier {
                    name: "Gold".into(),
                    rank: 3,
                    qualification_points: 20000,
                    multiplier: dec(200, 2), // 2.0x
                    benefits: vec!["VIP lounge".into(), "Free shipping".into()],
                },
            ],
            created_at: Utc::now(),
        }
    }

    fn sample_member(lifetime: u64, balance: i64) -> LoyaltyMember {
        LoyaltyMember {
            contact_id: Uuid::new_v4(),
            programme_id: Uuid::new_v4(),
            current_points: balance,
            lifetime_points: lifetime,
            tier_name: "Bronze".into(),
            last_earned_at: Some(Utc::now()),
            last_redeemed_at: None,
        }
    }

    /// BL4645 row 53: programme validation rejects empty name.
    #[test]
    fn bl4645_loyalty_rejects_empty_name() {
        let mut p = sample_programme();
        p.name = String::new();
        assert!(validate_loyalty_programme(&p).is_err());
    }

    /// BL4645 row 53: programme validation rejects non-positive earn rate.
    #[test]
    fn bl4645_loyalty_rejects_zero_earn_rate() {
        let mut p = sample_programme();
        p.points_per_currency_unit = Decimal::ZERO;
        assert!(validate_loyalty_programme(&p).is_err());
    }

    /// BL4645 row 53: programme validation rejects empty tiers.
    #[test]
    fn bl4645_loyalty_rejects_empty_tiers() {
        let mut p = sample_programme();
        p.tiers.clear();
        assert!(validate_loyalty_programme(&p).is_err());
    }

    /// BL4645 row 53: programme validation rejects non-ascending tier ranks.
    #[test]
    fn bl4645_loyalty_rejects_duplicate_ranks() {
        let mut p = sample_programme();
        p.tiers[1].rank = p.tiers[0].rank; // duplicate rank
        assert!(validate_loyalty_programme(&p).is_err());
    }

    /// BL4645 row 53: valid programme passes validation.
    #[test]
    fn bl4645_loyalty_valid_programme_passes() {
        let p = sample_programme();
        assert!(validate_loyalty_programme(&p).is_ok());
    }

    /// BL4645 row 53: tier resolution returns correct tier for lifetime points.
    #[test]
    fn bl4645_loyalty_tier_resolution() {
        let p = sample_programme();
        assert_eq!(resolve_tier(&p, 0).name, "Bronze");
        assert_eq!(resolve_tier(&p, 4999).name, "Bronze");
        assert_eq!(resolve_tier(&p, 5000).name, "Silver");
        assert_eq!(resolve_tier(&p, 19999).name, "Silver");
        assert_eq!(resolve_tier(&p, 20000).name, "Gold");
        assert_eq!(resolve_tier(&p, 100000).name, "Gold");
    }

    /// BL4645 row 53: points earned calculated with tier multiplier.
    #[test]
    fn bl4645_loyalty_points_earned_with_multiplier() {
        let p = sample_programme();
        // Bronze (1.0x): $50 × 100 pts/$ × 1.0 = 5000 points
        let bronze_pts = calculate_points_earned(&p, dec(5000, 2), dec(100, 2));
        assert_eq!(bronze_pts, 5000);
        // Silver (1.5x): $50 × 100 pts/$ × 1.5 = 7500 points
        let silver_pts = calculate_points_earned(&p, dec(5000, 2), dec(150, 2));
        assert_eq!(silver_pts, 7500);
        // Gold (2.0x): $50 × 100 pts/$ × 2.0 = 10000 points
        let gold_pts = calculate_points_earned(&p, dec(5000, 2), dec(200, 2));
        assert_eq!(gold_pts, 10000);
    }

    /// BL4645 row 53: redemption value calculated correctly.
    #[test]
    fn bl4645_loyalty_redemption_value() {
        let p = sample_programme();
        // 1000 points × $0.01/point = $10.00
        let val = calculate_redemption_value(&p, 1000);
        assert_eq!(val, dec(1000, 2));
    }

    /// BL4645 row 53: redemption rejected below minimum.
    #[test]
    fn bl4645_loyalty_rejects_below_minimum_redemption() {
        let p = sample_programme();
        let m = sample_member(1000, 1000);
        let input = RedeemPointsInput {
            contact_id: m.contact_id,
            programme_id: m.programme_id,
            points_to_redeem: 100, // below min of 500
            description: "test".into(),
        };
        assert!(validate_redemption(&m, &p, &input).is_err());
    }

    /// BL4645 row 53: redemption rejected with insufficient balance.
    #[test]
    fn bl4645_loyalty_rejects_insufficient_balance() {
        let p = sample_programme();
        let m = sample_member(1000, 200); // only 200 points
        let input = RedeemPointsInput {
            contact_id: m.contact_id,
            programme_id: m.programme_id,
            points_to_redeem: 500,
            description: "test".into(),
        };
        assert!(validate_redemption(&m, &p, &input).is_err());
    }

    /// BL4645 row 53: accrual processes correctly and detects tier upgrade.
    #[test]
    fn bl4645_loyalty_accrual_with_tier_upgrade() {
        let p = sample_programme();
        let m = sample_member(4000, 4000); // Bronze, needs 5000 for Silver
        let input = AccruePointsInput {
            contact_id: m.contact_id,
            programme_id: m.programme_id,
            spend_amount: dec(2000, 2), // $20 → 2000 pts at 1.0x
            transaction_date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
            description: "Purchase".into(),
        };
        let result = process_accrual(&p, &m, &input).unwrap();
        assert_eq!(result.points_earned, 2000);
        assert_eq!(result.new_balance, 6000);
        assert_eq!(result.new_lifetime, 6000);
        assert!(result.tier_changed.is_some());
        let tc = result.tier_changed.unwrap();
        assert_eq!(tc.previous_tier, "Bronze");
        assert_eq!(tc.new_tier, "Silver");
        assert_eq!(tc.direction, TierChangeDirection::Upgrade);
    }

    /// BL4645 row 53: redemption processes correctly.
    #[test]
    fn bl4645_loyalty_redemption_processes_correctly() {
        let p = sample_programme();
        let m = sample_member(10000, 2000);
        let input = RedeemPointsInput {
            contact_id: m.contact_id,
            programme_id: m.programme_id,
            points_to_redeem: 1000,
            description: "Reward".into(),
        };
        let result = process_redemption(&p, &m, &input).unwrap();
        assert_eq!(result.points_redeemed, 1000);
        assert_eq!(result.currency_value, dec(1000, 2)); // $10.00
        assert_eq!(result.new_balance, 1000);
        assert!(result.tier_changed.is_none());
    }

    /// BL4645 row 53: points expiry detection works correctly.
    #[test]
    fn bl4645_loyalty_points_expiry() {
        let p = sample_programme(); // 365-day expiry
        let now = Utc::now();
        // Points earned 400 days ago → expired
        let old = now - chrono::Duration::days(400);
        assert!(are_points_expired(&p, Some(old), now));
        // Points earned 100 days ago → not expired
        let recent = now - chrono::Duration::days(100);
        assert!(!are_points_expired(&p, Some(recent), now));
        // No expiry policy → never expired
        let mut p_no_expiry = p;
        p_no_expiry.points_expiry_days = None;
        assert!(!are_points_expired(&p_no_expiry, Some(old), now));
    }

    /// BL4645 row 53: zero-spend accrual rejected.
    #[test]
    fn bl4645_loyalty_rejects_zero_spend() {
        let p = sample_programme();
        let m = sample_member(0, 0);
        let input = AccruePointsInput {
            contact_id: m.contact_id,
            programme_id: m.programme_id,
            spend_amount: Decimal::ZERO,
            transaction_date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
            description: "test".into(),
        };
        assert!(process_accrual(&p, &m, &input).is_err());
    }
}
