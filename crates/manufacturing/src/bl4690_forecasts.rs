// ---------------------------------------------------------------------------
// BL4690: Row #169 — Manufacturing Cloud (forecasts and agreements)
// Salesforce Manufacturing Cloud equivalent: period demand forecasts that
// reconcile actual orders against forecast, and sales agreements that track
// committed volumes per period.
// ---------------------------------------------------------------------------

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from forecasting and agreement operations.
#[derive(Debug, thiserror::Error)]
pub enum McError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A forecast line: forecasted quantity for one product in one period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ForecastLine {
    pub id: Uuid,
    pub product_id: Uuid,
    pub period: String,
    pub forecasted_qty: Decimal,
    pub actual_qty: Decimal,
}

/// The variance of one forecast line once actuals land.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ForecastVariance {
    pub line_id: Uuid,
    pub forecasted_qty: Decimal,
    pub actual_qty: Decimal,
    pub variance_qty: Decimal,
    /// Actual minus forecast, as a fraction of forecast (0 for zero forecast).
    pub variance_pct: Decimal,
}

/// BL4690 row 169: reconcile a forecast line's actual quantity.
pub fn reconcile_forecast(line: &ForecastLine) -> Result<ForecastVariance, McError> {
    if line.period.trim().is_empty() {
        return Err(McError::Validation("forecast line needs a period".into()));
    }
    if line.forecasted_qty < Decimal::ZERO || line.actual_qty < Decimal::ZERO {
        return Err(McError::Validation(
            "quantities must not be negative".into(),
        ));
    }
    let variance_qty = line.actual_qty - line.forecasted_qty;
    let variance_pct = if line.forecasted_qty.is_zero() {
        Decimal::ZERO
    } else {
        variance_qty / line.forecasted_qty
    };
    Ok(ForecastVariance {
        line_id: line.id,
        forecasted_qty: line.forecasted_qty,
        actual_qty: line.actual_qty,
        variance_qty,
        variance_pct,
    })
}

/// A sales agreement committing volumes per period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SalesAgreement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub product_id: Uuid,
    /// Committed volume per period, in period order.
    pub commitments: Vec<(String, Decimal)>,
    /// Volume actually ordered per period so far.
    pub fulfilled: Vec<(String, Decimal)>,
}

/// How much of the agreement remains unfulfilled for a period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PeriodBalance {
    pub period: String,
    pub committed: Decimal,
    pub fulfilled: Decimal,
    pub remaining: Decimal,
}

/// BL4690 row 169: build an agreement — commitments must not repeat periods.
pub fn create_agreement(
    tenant_id: Uuid,
    account_id: Uuid,
    product_id: Uuid,
    commitments: Vec<(String, Decimal)>,
) -> Result<SalesAgreement, McError> {
    if commitments.is_empty() {
        return Err(McError::Validation(
            "an agreement needs at least one committed period".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for (period, qty) in &commitments {
        if period.trim().is_empty() {
            return Err(McError::Validation(
                "commitment periods must be named".into(),
            ));
        }
        if *qty < Decimal::ZERO {
            return Err(McError::Validation(
                "committed volumes must not be negative".into(),
            ));
        }
        if !seen.insert(period.clone()) {
            return Err(McError::Validation(format!(
                "period {period} committed twice"
            )));
        }
    }
    Ok(SalesAgreement {
        id: Uuid::new_v4(),
        tenant_id,
        account_id,
        product_id,
        commitments,
        fulfilled: vec![],
    })
}

/// BL4690 row 169: record an order against the agreement, returning the period balance.
pub fn record_order(
    agreement: &mut SalesAgreement,
    period: &str,
    qty: Decimal,
) -> Result<PeriodBalance, McError> {
    if qty <= Decimal::ZERO {
        return Err(McError::Validation(
            "an order quantity must be positive".into(),
        ));
    }
    let committed = agreement
        .commitments
        .iter()
        .find(|(p, _)| p == period)
        .map(|(_, q)| *q)
        .ok_or_else(|| {
            McError::Validation(format!(
                "period {period} is not committed on this agreement"
            ))
        })?;
    let already: Decimal = agreement
        .fulfilled
        .iter()
        .filter(|(p, _)| p == period)
        .map(|(_, q)| *q)
        .sum();
    let total = already + qty;
    if total > committed {
        return Err(McError::Validation(format!(
            "order exceeds commitment for {period}: {total} > {committed}"
        )));
    }
    agreement.fulfilled.push((period.to_string(), qty));
    Ok(PeriodBalance {
        period: period.to_string(),
        committed,
        fulfilled: total,
        remaining: committed - total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn line(f: i64, a: i64) -> ForecastLine {
        ForecastLine {
            id: Uuid::new_v4(),
            product_id: Uuid::new_v4(),
            period: "2026-Q1".into(),
            forecasted_qty: Decimal::from(f),
            actual_qty: Decimal::from(a),
        }
    }

    /// BL4690 row 169: forecast reconciliation computes signed variance.
    #[test]
    fn bl4690_forecast_reconciles_variance() {
        let v = reconcile_forecast(&line(100, 120)).unwrap();
        assert_eq!(v.variance_qty, dec!(20));
        assert_eq!(v.variance_pct, dec!(0.2));
        let v = reconcile_forecast(&line(100, 80)).unwrap();
        assert_eq!(v.variance_qty, dec!(-20));
        let v = reconcile_forecast(&line(0, 50)).unwrap();
        assert_eq!(v.variance_pct, Decimal::ZERO);
        let err = reconcile_forecast(&ForecastLine {
            id: Uuid::new_v4(),
            product_id: Uuid::new_v4(),
            period: "  ".into(),
            forecasted_qty: dec!(1),
            actual_qty: dec!(1),
        })
        .unwrap_err();
        assert!(matches!(err, McError::Validation(_)));
    }

    /// BL4690 row 169: agreements validate commitments and track period balances.
    #[test]
    fn bl4690_agreement_tracks_period_balances() {
        let mut a = create_agreement(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            vec![("2026-01".into(), dec!(100)), ("2026-02".into(), dec!(200))],
        )
        .unwrap();
        let b = record_order(&mut a, "2026-01", dec!(40)).unwrap();
        assert_eq!(b.remaining, dec!(60));
        let b = record_order(&mut a, "2026-01", dec!(60)).unwrap();
        assert_eq!(b.remaining, Decimal::ZERO);
        let err = record_order(&mut a, "2026-01", dec!(1)).unwrap_err();
        assert!(matches!(err, McError::Validation(m) if m.contains("exceeds commitment")));
        let err = record_order(&mut a, "2026-03", dec!(1)).unwrap_err();
        assert!(matches!(err, McError::Validation(m) if m.contains("not committed")));
        // duplicate commitments rejected
        let err = create_agreement(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            vec![("2026-01".into(), dec!(1)), ("2026-01".into(), dec!(2))],
        )
        .unwrap_err();
        assert!(matches!(err, McError::Validation(m) if m.contains("twice")));
    }
}
