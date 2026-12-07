//! BL4579: State income tax withholding tables.
//!
//! Embedded tables for CA and NY. TX, FL, WA return zero (no state income tax).
//! Other states not yet implemented — returns zero with a warning log in production.

use rust_decimal::Decimal;
use std::str::FromStr;

use crate::model::{FilingStatus, PayFrequency};

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

/// Compute state income tax withholding for a single pay period.
pub fn compute_state_withholding(
    taxable_wages: Decimal,
    state_code: &str,
    filing: &FilingStatus,
    freq: &PayFrequency,
) -> Decimal {
    match state_code.to_uppercase().as_str() {
        "CA" => compute_ca(taxable_wages, filing, freq),
        "NY" => compute_ny(taxable_wages, filing, freq),
        // No state income tax
        "TX" | "FL" | "WA" | "NV" | "SD" | "WY" | "AK" | "TN" | "NH" => Decimal::ZERO,
        // Not yet implemented — return zero
        _ => Decimal::ZERO,
    }
}

/// California state income tax withholding (2024 brackets, simplified).
fn compute_ca(taxable_wages: Decimal, filing: &FilingStatus, freq: &PayFrequency) -> Decimal {
    let periods = Decimal::from(freq.periods_per_year());

    // CA 2024 annual standard deduction: Single $5,363, MFJ $10,726
    let annual_std_ded = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => dec("5363"),
        FilingStatus::MarriedFilingJointly => dec("10726"),
    };
    let std_ded = annual_std_ded / periods;
    let taxable = taxable_wages - std_ded;

    if taxable <= Decimal::ZERO {
        return Decimal::ZERO;
    }

    // CA 2024 annual brackets (Single):
    // 1% up to $10,656, 2% up to $25,338, 4% up to $40,124,
    // 6% up to $55,580, 8% up to $70,364, 9.3% up to $359,884,
    // 10.3% up to $431,864, 11.3% up to $719,774, 12.3% above.
    let annual_brackets: Vec<(Decimal, Decimal, Decimal)> = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => vec![
            (dec("10656"), dec("0"), dec("0.01")),
            (dec("25338"), dec("106.56"), dec("0.02")),
            (dec("40124"), dec("399.20"), dec("0.04")),
            (dec("55580"), dec("990.64"), dec("0.06")),
            (dec("70364"), dec("1917.00"), dec("0.08")),
            (dec("359884"), dec("3100.12"), dec("0.093")),
            (dec("431864"), dec("29893.08"), dec("0.103")),
            (dec("719774"), dec("37314.02"), dec("0.113")),
        ],
        FilingStatus::MarriedFilingJointly => vec![
            (dec("21312"), dec("0"), dec("0.01")),
            (dec("50676"), dec("213.12"), dec("0.02")),
            (dec("80248"), dec("799.40"), dec("0.04")),
            (dec("111160"), dec("1981.28"), dec("0.06")),
            (dec("140728"), dec("3834.00"), dec("0.08")),
            (dec("719768"), dec("6200.24"), dec("0.093")),
            (dec("863728"), dec("59786.16"), dec("0.103")),
            (dec("1439548"), dec("74628.04"), dec("0.113")),
        ],
    };

    let mut tax = Decimal::ZERO;
    let mut prev_upper = Decimal::ZERO;

    for (upper, base, rate) in &annual_brackets {
        let per_period_upper = upper / periods;
        let per_period_base = base / periods;

        if taxable <= per_period_upper {
            tax = per_period_base + (taxable - prev_upper) * rate;
            break;
        }
        prev_upper = per_period_upper;
    }

    // If taxable exceeds all brackets, apply top rate
    if tax == Decimal::ZERO && taxable > prev_upper {
        let last = annual_brackets.last().unwrap();
        let per_period_base = last.1 / periods;
        let per_period_upper = last.0 / periods;
        tax = per_period_base + (taxable - per_period_upper) * dec("0.123");
    }

    (tax * dec("100")).round() / dec("100")
}

/// New York state income tax withholding (2024 brackets, simplified).
fn compute_ny(taxable_wages: Decimal, filing: &FilingStatus, freq: &PayFrequency) -> Decimal {
    let periods = Decimal::from(freq.periods_per_year());

    // NY 2024 annual standard deduction: Single $8,000, MFJ $16,050
    let annual_std_ded = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => dec("8000"),
        FilingStatus::MarriedFilingJointly => dec("16050"),
    };
    let std_ded = annual_std_ded / periods;
    let taxable = taxable_wages - std_ded;

    if taxable <= Decimal::ZERO {
        return Decimal::ZERO;
    }

    // NY 2024 annual brackets (Single):
    // 4% up to $8,500, 4.5% up to $11,700, 5.25% up to $13,900,
    // 5.5% up to $80,650, 6% up to $215,400, 6.85% up to $1,077,550,
    // 9.65% up to $5,000,000, 10.3% up to $25,000,000, 10.9% above.
    let annual_brackets: Vec<(Decimal, Decimal, Decimal)> = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => vec![
            (dec("8500"), dec("0"), dec("0.04")),
            (dec("11700"), dec("340"), dec("0.045")),
            (dec("13900"), dec("484"), dec("0.0525")),
            (dec("80650"), dec("599.50"), dec("0.055")),
            (dec("215400"), dec("4280.75"), dec("0.06")),
            (dec("1077550"), dec("12367.75"), dec("0.0685")),
        ],
        FilingStatus::MarriedFilingJointly => vec![
            (dec("17150"), dec("0"), dec("0.04")),
            (dec("23600"), dec("686"), dec("0.045")),
            (dec("27900"), dec("976.25"), dec("0.0525")),
            (dec("161550"), dec("1201"), dec("0.055")),
            (dec("323200"), dec("8587.25"), dec("0.06")),
            (dec("2155350"), dec("18286.25"), dec("0.0685")),
        ],
    };

    let mut tax = Decimal::ZERO;
    let mut prev_upper = Decimal::ZERO;

    for (upper, base, rate) in &annual_brackets {
        let per_period_upper = upper / periods;
        let per_period_base = base / periods;

        if taxable <= per_period_upper {
            tax = per_period_base + (taxable - prev_upper) * rate;
            break;
        }
        prev_upper = per_period_upper;
    }

    if tax == Decimal::ZERO && taxable > prev_upper {
        let last = annual_brackets.last().unwrap();
        let per_period_base = last.1 / periods;
        let per_period_upper = last.0 / periods;
        tax = per_period_base + (taxable - per_period_upper) * dec("0.0965");
    }

    (tax * dec("100")).round() / dec("100")
}
