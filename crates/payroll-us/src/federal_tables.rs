//! BL4579: Federal income tax withholding tables (2024 Percentage Method).
//!
//! Embedded data from IRS Publication 15-T (2024). Covers Single, Married
//! Filing Jointly, and Head of Household filing statuses across all pay
//! frequencies. Uses the automated payroll system percentage method with
//! standard deduction built in.

use rust_decimal::Decimal;
use std::str::FromStr;

use crate::model::{FilingStatus, PayFrequency};

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

/// A single bracket in the federal withholding table.
struct Bracket {
    /// Upper bound of taxable wages for this bracket (inclusive).
    upper: Decimal,
    /// Base tax amount at the start of this bracket.
    base_tax: Decimal,
    /// Marginal rate as a decimal (e.g., 0.10 for 10%).
    rate: Decimal,
}

/// Standard deduction per pay period by filing status and frequency.
fn standard_deduction(filing: &FilingStatus, freq: &PayFrequency) -> Decimal {
    // 2024 standard deductions: Single $14,600, MFJ $29,200, HoH $21,900
    let annual = match filing {
        FilingStatus::Single => dec("14600"),
        FilingStatus::MarriedFilingJointly => dec("29200"),
        FilingStatus::HeadOfHousehold => dec("21900"),
    };
    let periods = Decimal::from(freq.periods_per_year());
    annual / periods
}

/// Get the federal withholding brackets for a given filing status and frequency.
/// Brackets are derived from 2024 annual tax brackets divided by pay periods.
fn brackets(filing: &FilingStatus, freq: &PayFrequency) -> Vec<Bracket> {
    let periods = Decimal::from(freq.periods_per_year());

    // 2024 annual brackets (Single / HoH):
    //   10% up to $11,600, 12% up to $47,150, 22% up to $100,525,
    //   24% up to $191,950, 32% up to $243,725, 35% up to $609,350, 37% above.
    // For MFJ:
    //   10% up to $23,200, 12% up to $94,300, 22% up to $201,050,
    //   24% up to $383,900, 32% up to $487,450, 35% up to $731,200, 37% above.

    let annual_brackets: Vec<(Decimal, Decimal, Decimal)> = match filing {
        FilingStatus::Single | FilingStatus::HeadOfHousehold => vec![
            (dec("11600"), dec("0"), dec("0.10")),
            (dec("47150"), dec("1160"), dec("0.12")),
            (dec("100525"), dec("5426"), dec("0.22")),
            (dec("191950"), dec("17169"), dec("0.24")),
            (dec("243725"), dec("39111"), dec("0.32")),
            (dec("609350"), dec("55679"), dec("0.35")),
        ],
        FilingStatus::MarriedFilingJointly => vec![
            (dec("23200"), dec("0"), dec("0.10")),
            (dec("94300"), dec("2320"), dec("0.12")),
            (dec("201050"), dec("10852"), dec("0.22")),
            (dec("383900"), dec("34337"), dec("0.24")),
            (dec("487450"), dec("78321"), dec("0.32")),
            (dec("731200"), dec("111457"), dec("0.35")),
        ],
    };

    let mut result: Vec<Bracket> = annual_brackets
        .into_iter()
        .map(|(upper, base, rate)| Bracket {
            upper: upper / periods,
            base_tax: base / periods,
            rate,
        })
        .collect();

    // Add the top bracket (37%) with no upper bound
    let last = result.last().unwrap();
    let top_base = last.base_tax
        + (last.upper - {
            // Previous bracket upper (or zero for first)
            if result.len() >= 2 {
                result[result.len() - 2].upper
            } else {
                Decimal::ZERO
            }
        }) * last.rate;
    result.push(Bracket {
        upper: Decimal::MAX,
        base_tax: top_base,
        rate: dec("0.37"),
    });

    result
}

/// Compute federal income tax withholding for a single pay period using
/// the 2024 Percentage Method (IRS Pub 15-T).
pub fn compute_federal_withholding(
    taxable_wages: Decimal,
    filing: &FilingStatus,
    freq: &PayFrequency,
    additional_withholding: Decimal,
) -> Decimal {
    let std_ded = standard_deduction(filing, freq);
    let taxable = taxable_wages - std_ded;

    if taxable <= Decimal::ZERO {
        return additional_withholding;
    }

    let brkts = brackets(filing, freq);
    let mut tax = Decimal::ZERO;
    let mut prev_upper = Decimal::ZERO;

    for bracket in &brkts {
        if taxable <= bracket.upper {
            tax = bracket.base_tax + (taxable - prev_upper) * bracket.rate;
            break;
        }
        prev_upper = bracket.upper;
    }

    // Round to nearest cent
    let tax = (tax * dec("100")).round() / dec("100");
    tax + additional_withholding
}
