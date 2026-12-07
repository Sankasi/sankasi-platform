// ---------------------------------------------------------------------------
// BL4690: Row #51 — Datorama / Intelligence (marketing data)
// Salesforce Datorama equivalent: harmonise per-campaign metrics into KPIs
// (CTR, conversion rate, ROAS), rank campaigns and flag anomalies (ROAS < 1
// or spend with no impressions) for the marketing data dashboard.
// ---------------------------------------------------------------------------

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One campaign's harmonised metrics for a period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CampaignMetric {
    pub campaign_id: Uuid,
    pub impressions: u64,
    pub clicks: u64,
    pub conversions: u64,
    pub spend: Decimal,
    pub revenue: Decimal,
}

/// Campaign-level KPIs.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct CampaignKpis {
    pub ctr: Decimal,
    pub conversion_rate: Decimal,
    pub roas: Decimal,
}

/// CTR: clicks / impressions (0 when there were no impressions).
pub fn ctr(m: &CampaignMetric) -> Decimal {
    if m.impressions == 0 {
        return Decimal::ZERO;
    }
    Decimal::from(m.clicks) / Decimal::from(m.impressions)
}

/// Conversion rate: conversions / clicks (0 when there were no clicks).
pub fn conversion_rate(m: &CampaignMetric) -> Decimal {
    if m.clicks == 0 {
        return Decimal::ZERO;
    }
    Decimal::from(m.conversions) / Decimal::from(m.clicks)
}

/// ROAS: revenue / spend (0 when there was no spend).
pub fn roas(m: &CampaignMetric) -> Decimal {
    if m.spend.is_zero() {
        return Decimal::ZERO;
    }
    m.revenue / m.spend
}

/// KPIs for one campaign.
pub fn kpis(m: &CampaignMetric) -> CampaignKpis {
    CampaignKpis {
        ctr: ctr(m),
        conversion_rate: conversion_rate(m),
        roas: roas(m),
    }
}

/// The marketing intelligence summary across campaigns.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IntelligenceSummary {
    pub total_spend: Decimal,
    pub total_revenue: Decimal,
    pub overall_roas: Decimal,
    /// The campaign with the best ROAS (None for an empty report).
    pub best_campaign: Option<Uuid>,
    /// Campaigns flagged as anomalies: ROAS < 1.0 (losing money) or spend with zero impressions.
    pub anomalies: Vec<Uuid>,
}

/// BL4690 row 51: build the dashboard summary over the harmonised metrics.
pub fn summarise(metrics: &[CampaignMetric]) -> IntelligenceSummary {
    let total_spend = metrics.iter().map(|m| m.spend).sum::<Decimal>();
    let total_revenue = metrics.iter().map(|m| m.revenue).sum::<Decimal>();
    let overall_roas = if total_spend.is_zero() {
        Decimal::ZERO
    } else {
        total_revenue / total_spend
    };
    let best_campaign = metrics
        .iter()
        .max_by(|a, b| roas(a).cmp(&roas(b)))
        .map(|m| m.campaign_id);
    let anomalies = metrics
        .iter()
        .filter(|m| roas(m) < Decimal::ONE || (m.spend > Decimal::ZERO && m.impressions == 0))
        .map(|m| m.campaign_id)
        .collect();
    IntelligenceSummary {
        total_spend,
        total_revenue,
        overall_roas,
        best_campaign,
        anomalies,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn metric(
        spend: i64,
        revenue: i64,
        impressions: u64,
        clicks: u64,
        conversions: u64,
    ) -> CampaignMetric {
        CampaignMetric {
            campaign_id: Uuid::new_v4(),
            impressions,
            clicks,
            conversions,
            spend: Decimal::from(spend),
            revenue: Decimal::from(revenue),
        }
    }

    /// BL4690 row 51: KPIs compute correctly and guard division by zero.
    #[test]
    fn bl4690_intelligence_kpis_compute_and_guard_zero() {
        let m = metric(1000, 4000, 10_000, 500, 25);
        let k = kpis(&m);
        assert_eq!(k.ctr, dec!(0.05));
        assert_eq!(k.conversion_rate, dec!(0.05));
        assert_eq!(k.roas, dec!(4));
        // zero guards
        let k0 = kpis(&metric(0, 0, 0, 0, 0));
        assert_eq!(
            k0,
            CampaignKpis {
                ctr: Decimal::ZERO,
                conversion_rate: Decimal::ZERO,
                roas: Decimal::ZERO
            }
        );
    }

    /// BL4690 row 51: the summary ranks the best campaign and flags anomalies.
    #[test]
    fn bl4690_intelligence_summary_flags_anomalies() {
        let good = metric(1000, 5000, 10_000, 500, 25);
        let losing = metric(2000, 1000, 8000, 100, 2); // roas 0.5 < 1
        let dark = metric(300, 0, 0, 0, 0); // spend, no impressions
        let s = summarise(&[good.clone(), losing.clone(), dark.clone()]);
        assert_eq!(s.total_spend, dec!(3300));
        assert_eq!(s.total_revenue, dec!(6000));
        assert_eq!(s.best_campaign, Some(good.campaign_id));
        assert!(s.anomalies.contains(&losing.campaign_id));
        assert!(s.anomalies.contains(&dark.campaign_id));
        assert!(!s.anomalies.contains(&good.campaign_id));
        assert!(s.overall_roas > Decimal::ONE);
        // an empty report is not a crash
        let empty = summarise(&[]);
        assert_eq!(
            empty,
            IntelligenceSummary {
                total_spend: Decimal::ZERO,
                total_revenue: Decimal::ZERO,
                overall_roas: Decimal::ZERO,
                best_campaign: None,
                anomalies: vec![],
            }
        );
    }
}
