//! BL4579: FICA (Social Security + Medicare) tax computation.
//!
//! - Social Security: 6.2% on wages up to $168,600 (2024 wage base)
//! - Medicare: 1.45% on all wages
//! - Additional Medicare: 0.9% on wages above $200,000 (single) /
//!   $250,000 (MFJ) / $125,000 (MFS)

use rust_decimal::Decimal;
use std::str::FromStr;

use crate::model::FilingStatus;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

/// 2024 Social Security wage base limit.
const SS_WAGE_BASE: &str = "168600";
/// Social Security tax rate (employee portion).
const SS_RATE: &str = "0.062";
/// Medicare tax rate (employee portion).
const MEDICARE_RATE: &str = "0.0145";
/// Additional Medicare tax rate.
const ADDITIONAL_MEDICARE_RATE: &str = "0.009";

/// Compute Social Security tax for a pay period, respecting the annual wage base.
pub fn compute_social_security(gross_pay: Decimal, ytd_ss_wages: Decimal) -> Decimal {
    let wage_base = dec(SS_WAGE_BASE);
    let rate = dec(SS_RATE);

    let remaining = wage_base - ytd_ss_wages;
    if remaining <= Decimal::ZERO {
        return Decimal::ZERO;
    }

    let taxable = if gross_pay > remaining {
        remaining
    } else {
        gross_pay
    };

    (taxable * rate * dec("100")).round() / dec("100")
}

/// Compute Medicare tax for a pay period, including Additional Medicare
/// if YTD wages exceed the threshold.
pub fn compute_medicare(
    gross_pay: Decimal,
    ytd_medicare_wages: Decimal,
    filing: &FilingStatus,
) -> Decimal {
    let rate = dec(MEDICARE_RATE);
    let add_rate = dec(ADDITIONAL_MEDICARE_RATE);

    // Regular Medicare on all wages
    let regular = (gross_pay * rate * dec("100")).round() / dec("100");

    // Additional Medicare threshold by filing status
    let threshold = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => dec("200000"),
        FilingStatus::MarriedFilingJointly => dec("250000"),
    };

    let total_ytd_after = ytd_medicare_wages + gross_pay;
    let additional = if total_ytd_after > threshold {
        // Amount above threshold in this period
        let above_now = total_ytd_after - threshold;
        let above_before = if ytd_medicare_wages > threshold {
            ytd_medicare_wages - threshold
        } else {
            Decimal::ZERO
        };
        let subject = above_now - above_before;
        (subject * add_rate * dec("100")).round() / dec("100")
    } else {
        Decimal::ZERO
    };

    regular + additional
}
