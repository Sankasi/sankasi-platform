//! BL4688: pure-Rust ML analytics for the Sankasi platform (COVERAGE M7 rows
//! 14, 15, 16, 108, 323).
//!
//! Deterministic, dependency-free models trained on tenant feature rows:
//! - `LogisticModel`: logistic regression for lead scoring (row 14)
//! - `BoostedStumps`: gradient-boosted decision stumps for smart predict / deal
//!   classification (rows 16, 323)
//! - `HoltWinters`: triple exponential smoothing for forecasting models (row 108)
//! - `opportunity_insights` / `inspect_deal`: statistical deal inspection over
//!   feature rows (rows 15, 16)
//!
//! No external services, no floats outside `f64`, training is deterministic
//! (fixed epochs, full-batch gradient descent, no shuffling).

/// A logistic regression model: `p = sigmoid(w·x + b)`.
///
/// Trained by full-batch gradient descent on binary labels — deterministic
/// for a fixed sample order, epoch count and learning rate.
#[derive(Debug, Clone, PartialEq)]
pub struct LogisticModel {
    weights: Vec<f64>,
    bias: f64,
}

fn sigmoid(z: f64) -> f64 {
    // Clamp to avoid overflow in exp for extreme z.
    let z = z.clamp(-30.0, 30.0);
    1.0 / (1.0 + (-z).exp())
}

impl LogisticModel {
    /// Train on `samples` (each of equal dimension) against `labels`
    /// (true = positive class) for `epochs` passes at learning rate `lr`.
    ///
    /// Panics in debug builds if the inputs are inconsistent.
    pub fn train(samples: &[Vec<f64>], labels: &[bool], epochs: usize, lr: f64) -> Self {
        assert_eq!(samples.len(), labels.len(), "sample/label count mismatch");
        let dim = samples.first().map(|s| s.len()).unwrap_or(0);
        assert!(samples.iter().all(|s| s.len() == dim), "ragged samples");
        let mut weights = vec![0.0; dim];
        let mut bias = 0.0;
        if samples.is_empty() {
            return Self { weights, bias };
        }
        let n = samples.len() as f64;
        for _ in 0..epochs {
            let mut gw = vec![0.0; dim];
            let mut gb = 0.0;
            for (s, y) in samples.iter().zip(labels.iter()) {
                let p = sigmoid(dot(&weights, s) + bias);
                let err = p - if *y { 1.0 } else { 0.0 };
                for (g, x) in gw.iter_mut().zip(s.iter()) {
                    *g += err * x;
                }
                gb += err;
            }
            for (w, g) in weights.iter_mut().zip(gw.iter()) {
                *w -= lr * g / n;
            }
            bias -= lr * gb / n;
        }
        Self { weights, bias }
    }

    /// Probability of the positive class for one feature row.
    pub fn predict_proba(&self, features: &[f64]) -> f64 {
        sigmoid(dot(&self.weights, features) + self.bias)
    }

    /// The learned weights (exposed for explanations / row 15 insights).
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    pub fn bias(&self) -> f64 {
        self.bias
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// A gradient-boosted ensemble of decision stumps (depth-1 trees).
///
/// Each stump thresholds one feature and carries a fitted residual weight;
/// prediction is the sum of stump outputs, deterministic for a fixed sample
/// order and round count.
#[derive(Debug, Clone, PartialEq)]
pub struct BoostedStumps {
    stumps: Vec<Stump>,
    base: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Stump {
    feature: usize,
    threshold: f64,
    /// Output when the feature is >= the threshold.
    above_value: f64,
    /// Output when the feature is < the threshold.
    below_value: f64,
}

impl BoostedStumps {
    /// Fit `rounds` stumps to the residual of a regression target with the
    /// mean as the base learner. Deterministic: candidate thresholds are the
    /// observed feature values, ties broken by lowest feature index then
    /// lowest threshold.
    pub fn train(samples: &[Vec<f64>], targets: &[f64], rounds: usize) -> Self {
        assert_eq!(samples.len(), targets.len(), "sample/target count mismatch");
        let dim = samples.first().map(|s| s.len()).unwrap_or(0);
        assert!(samples.iter().all(|s| s.len() == dim), "ragged samples");
        let base = if targets.is_empty() {
            0.0
        } else {
            targets.iter().sum::<f64>() / targets.len() as f64
        };
        let mut stumps = Vec::with_capacity(rounds);
        // Residual starts at target minus base so the stumps fit the
        // remainder, not the target again (predict adds base).
        let mut residual: Vec<f64> = targets.iter().map(|t| t - base).collect();
        for _ in 0..rounds {
            let r_mean = residual.iter().sum::<f64>() / residual.len().max(1) as f64;
            let _ = r_mean;
            // Best (feature, threshold) by squared-error reduction.
            let mut best: Option<(usize, f64, f64, f64, f64)> = None; // (feat, thr, above, below, sse)
            for f in 0..dim {
                let mut values: Vec<f64> = samples.iter().map(|s| s[f]).collect();
                values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                values.dedup();
                for t in &values {
                    let (mut sum_a, mut n_a, mut sum_b, mut n_b) = (0.0, 0.0f64, 0.0, 0.0f64);
                    for (s, r) in samples.iter().zip(residual.iter()) {
                        if s[f] >= *t {
                            sum_a += r;
                            n_a += 1.0;
                        } else {
                            sum_b += r;
                            n_b += 1.0;
                        }
                    }
                    if n_a == 0.0 || n_b == 0.0 {
                        continue;
                    }
                    let v_a = sum_a / n_a;
                    let v_b = sum_b / n_b;
                    let sse = residual
                        .iter()
                        .zip(samples.iter())
                        .map(|(r, s)| {
                            let v = if s[f] >= *t { v_a } else { v_b };
                            (r - v) * (r - v)
                        })
                        .sum::<f64>();
                    let better = match &best {
                        None => true,
                        Some((_, _, _, _, prev)) => sse < *prev,
                    };
                    if better {
                        best = Some((f, *t, v_a, v_b, sse));
                    }
                }
            }
            // If no split helps (all residuals equal / one side empty), stop.
            let (f, t, v_a, v_b, _) = match best {
                Some(b) => b,
                None => break,
            };
            for (s, r) in samples.iter().zip(residual.iter_mut()) {
                let pred = if s[f] >= t { v_a } else { v_b };
                *r -= pred;
            }
            stumps.push(Stump {
                feature: f,
                threshold: t,
                above_value: v_a,
                below_value: v_b,
            });
        }
        Self { stumps, base }
    }

    /// Predict the regression target for one feature row.
    pub fn predict(&self, features: &[f64]) -> f64 {
        let mut out = self.base;
        for st in &self.stumps {
            if features[st.feature] >= st.threshold {
                out += st.above_value;
            } else {
                out += st.below_value;
            }
        }
        out
    }

    /// Number of stumps actually fitted.
    pub fn len(&self) -> usize {
        self.stumps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stumps.is_empty()
    }
}

/// A fitted Holt-Winters (triple exponential smoothing) model with additive
/// level, trend and seasonality — the deterministic forecasting model behind
/// COVERAGE rows 108 and 323.
#[derive(Debug, Clone, PartialEq)]
pub struct HoltWinters {
    level: f64,
    trend: f64,
    season: Vec<f64>,
    season_len: usize,
    alpha: f64,
    beta: f64,
    gamma: f64,
}

impl HoltWinters {
    /// Fit to `series` with the given season length and smoothing parameters
    /// in [0, 1]. Requires at least two full seasons.
    pub fn fit(series: &[f64], season_len: usize, alpha: f64, beta: f64, gamma: f64) -> Self {
        assert!(season_len >= 2, "season must have length >= 2");
        assert!(
            series.len() >= 2 * season_len,
            "need at least two full seasons to fit"
        );
        // Initial level: mean of the first season; initial trend: the average
        // season-over-season increment; initial seasonal indices: deviations
        // from the first-season mean.
        let s1_mean = series[..season_len].iter().sum::<f64>() / season_len as f64;
        let s2_mean = series[season_len..2 * season_len].iter().sum::<f64>() / season_len as f64;
        let mut level = s1_mean;
        let mut trend = (s2_mean - s1_mean) / season_len as f64;
        let mut season: Vec<f64> = series[..season_len].iter().map(|v| v - s1_mean).collect();
        for (i, v) in series.iter().enumerate() {
            let s = i % season_len;
            let old_level = level;
            let fitted = old_level + trend + season[s];
            level = alpha * (v - season[s]) + (1.0 - alpha) * (old_level + trend);
            trend = beta * (level - old_level) + (1.0 - beta) * trend;
            season[s] = gamma * (v - level) + (1.0 - gamma) * season[s];
            let _ = fitted;
        }
        Self {
            level,
            trend,
            season,
            season_len,
            alpha,
            beta,
            gamma,
        }
    }

    /// Forecast `steps` periods ahead from the end of the training series.
    pub fn forecast(&self, steps: usize) -> Vec<f64> {
        (1..=steps)
            .map(|h| {
                self.level
                    + h as f64 * self.trend
                    + self.season[(self.season_len + h - 1) % self.season_len]
            })
            .collect()
    }

    pub fn season_len(&self) -> usize {
        self.season_len
    }

    pub fn params(&self) -> (f64, f64, f64) {
        (self.alpha, self.beta, self.gamma)
    }
}

/// A quantitative deal feature row used by inspection and insights
/// (COVERAGE rows 15 and 16). All fields are ratios or counts a caller
/// derives from CRM records.
#[derive(Debug, Clone)]
pub struct DealFeatures {
    /// Days since the last meaningful contact, normalised by the caller
    /// (0.0 = contacted today, 1.0 = very stale).
    pub staleness: f64,
    /// Engagement signals observed (emails opened, meetings, ...), normalised 0-1.
    pub engagement: f64,
    /// 1.0 when the opportunity has a next step scheduled, else 0.0.
    pub has_next_step: f64,
    /// 1.0 when the close date is in the future and realistic, else 0.0.
    pub close_date_ok: f64,
    /// Stage progress 0-1 (1.0 = late stage).
    pub stage_progress: f64,
    /// Competitors recorded on the deal, normalised 0-1 (0.0 = none).
    pub competition: f64,
}

impl DealFeatures {
    /// The ordered feature vector in the fixed model layout.
    pub fn vector(&self) -> Vec<f64> {
        vec![
            self.staleness,
            self.engagement,
            self.has_next_step,
            self.close_date_ok,
            self.stage_progress,
            self.competition,
        ]
    }
}

/// The names of the `DealFeatures::vector()` components, in order.
pub const DEAL_FEATURE_NAMES: [&str; 6] = [
    "staleness",
    "engagement",
    "has_next_step",
    "close_date_ok",
    "stage_progress",
    "competition",
];

/// One actionable insight about an opportunity (COVERAGE row 15).
#[derive(Debug, Clone, PartialEq)]
pub struct Insight {
    pub kind: InsightKind,
    pub message: String,
    /// 0-1, higher = more urgent.
    pub severity: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightKind {
    Stale,
    MissingNextStep,
    CloseDateAtRisk,
    LowEngagement,
    CompetitiveRisk,
    Healthy,
}

/// Derive deterministic, rule-based insights for one opportunity
/// (COVERAGE row 15: Einstein opportunity insights). Ordered by descending
/// severity; returns a single Healthy insight when nothing is flagged.
pub fn opportunity_insights(d: &DealFeatures) -> Vec<Insight> {
    let mut out = Vec::new();
    if d.staleness >= 0.6 {
        out.push(Insight {
            kind: InsightKind::Stale,
            message: format!(
                "No meaningful contact for a while (staleness {:.2}) — reach out now",
                d.staleness
            ),
            severity: d.staleness,
        });
    }
    if d.has_next_step < 0.5 {
        out.push(Insight {
            kind: InsightKind::MissingNextStep,
            message: "No next step scheduled — add one to keep momentum".into(),
            severity: 0.6,
        });
    }
    if d.close_date_ok < 0.5 && d.stage_progress > 0.3 {
        out.push(Insight {
            kind: InsightKind::CloseDateAtRisk,
            message: "Close date is missing or unrealistic for this stage".into(),
            severity: 0.7,
        });
    }
    if d.engagement < 0.3 {
        out.push(Insight {
            kind: InsightKind::LowEngagement,
            message: format!(
                "Engagement is low ({:.2}) — try a multi-channel touch",
                d.engagement
            ),
            severity: 0.5,
        });
    }
    if d.competition >= 0.5 {
        out.push(Insight {
            kind: InsightKind::CompetitiveRisk,
            message: format!(
                "{}+ competitors recorded — differentiate the proposal",
                d.competition
            ),
            severity: d.competition,
        });
    }
    out.sort_by(|a, b| {
        b.severity
            .partial_cmp(&a.severity)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if out.is_empty() {
        out.push(Insight {
            kind: InsightKind::Healthy,
            message: "No risk signals — deal is progressing normally".into(),
            severity: 0.0,
        });
    }
    out
}

/// The result of a deal inspection (COVERAGE row 16: revenue intelligence).
#[derive(Debug, Clone, PartialEq)]
pub struct DealInspection {
    /// Health score 0-1 (1.0 = healthy).
    pub health: f64,
    /// Named risk factors, most significant first.
    pub risk_factors: Vec<String>,
    /// The win probability from the supplied logistic model.
    pub win_probability: f64,
}

/// Inspect one deal: a deterministic health score combining the feature
/// values with the win probability from a trained `LogisticModel`
/// (COVERAGE row 16).
pub fn inspect_deal(d: &DealFeatures, model: &LogisticModel) -> DealInspection {
    let mut risk_factors = Vec::new();
    if d.staleness >= 0.5 {
        risk_factors.push("stale contact".into());
    }
    if d.engagement < 0.35 {
        risk_factors.push("low engagement".into());
    }
    if d.has_next_step < 0.5 {
        risk_factors.push("no next step".into());
    }
    if d.close_date_ok < 0.5 {
        risk_factors.push("close date at risk".into());
    }
    if d.competition >= 0.5 {
        risk_factors.push("active competition".into());
    }
    // Health: weighted mean of the positive signals, penalised by risks.
    let positive = 0.15 * (1.0 - d.staleness)
        + 0.3 * d.engagement
        + 0.2 * d.has_next_step
        + 0.2 * d.close_date_ok
        + 0.15 * d.stage_progress;
    let penalty = 0.06 * risk_factors.len() as f64;
    let health = (positive - penalty).clamp(0.0, 1.0);
    DealInspection {
        health,
        risk_factors,
        win_probability: model.predict_proba(&d.vector()),
    }
}

// ---------------------------------------------------------------------------
// Tests — deterministic, seeded fixtures, no database.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4688_tests {
    use super::*;

    /// Row 14: logistic regression learns a linearly separable lead
    /// distribution and scores fresh leads consistently.
    #[test]
    fn bl4688_lead_scoring_logistic_regression_learns_separable_leads() {
        // Feature: [engagement, staleness]. Hot leads: high engagement, low staleness.
        let mut samples = Vec::new();
        let mut labels = Vec::new();
        for i in 0..20 {
            let e = 0.5 + (i as f64) * 0.025; // 0.50..0.975
            let s = 0.5 - (i as f64) * 0.02; // 0.50..0.12
            samples.push(vec![e, s]);
            labels.push(true);
        }
        for i in 0..20 {
            let e = 0.5 - (i as f64) * 0.02;
            let s = 0.5 + (i as f64) * 0.025;
            samples.push(vec![e, s]);
            labels.push(false);
        }
        let model = LogisticModel::train(&samples, &labels, 500, 0.5);
        let hot = model.predict_proba(&[0.95, 0.05]);
        let cold = model.predict_proba(&[0.05, 0.95]);
        assert!(hot > 0.8, "hot lead should score high, got {hot}");
        assert!(cold < 0.2, "cold lead should score low, got {cold}");
        // Deterministic: same inputs, same score.
        let model2 = LogisticModel::train(&samples, &labels, 500, 0.5);
        assert_eq!(model, model2);
    }

    /// Row 15: opportunity insights flag the seeded risks in the right order
    /// and stay quiet for a healthy deal.
    #[test]
    fn bl4688_opportunity_insights_flag_risks_and_healthy_deal_stays_quiet() {
        let risky = DealFeatures {
            staleness: 0.9,
            engagement: 0.1,
            has_next_step: 0.0,
            close_date_ok: 0.0,
            stage_progress: 0.5,
            competition: 0.8,
        };
        let insights = opportunity_insights(&risky);
        assert!(
            insights.len() >= 4,
            "expected multiple flags, got {insights:?}"
        );
        assert_eq!(insights[0].kind, InsightKind::Stale);
        // Descending severity.
        for w in insights.windows(2) {
            assert!(w[0].severity >= w[1].severity);
        }
        let healthy = DealFeatures {
            staleness: 0.1,
            engagement: 0.9,
            has_next_step: 1.0,
            close_date_ok: 1.0,
            stage_progress: 0.8,
            competition: 0.0,
        };
        let quiet = opportunity_insights(&healthy);
        assert_eq!(quiet.len(), 1);
        assert_eq!(quiet[0].kind, InsightKind::Healthy);
    }

    /// Row 16: deal inspection produces a bounded health score, names the
    /// risk factors and pairs them with the model's win probability.
    #[test]
    fn bl4688_deal_inspection_scores_health_and_lists_risk_factors() {
        // A small trained model so win_probability is meaningful: fit on
        // full 6-dim DealFeatures vectors (healthy deals = positive class).
        let samples: Vec<Vec<f64>> = (0..12)
            .map(|i| {
                let e = i as f64 / 12.0;
                DealFeatures {
                    staleness: 1.0 - e,
                    engagement: e,
                    has_next_step: if e > 0.5 { 1.0 } else { 0.0 },
                    close_date_ok: e,
                    stage_progress: e,
                    competition: 1.0 - e,
                }
                .vector()
            })
            .collect();
        let labels: Vec<bool> = (0..12).map(|i| i >= 6).collect();
        let model = LogisticModel::train(&samples, &labels, 400, 0.5);

        let weak = DealFeatures {
            staleness: 0.8,
            engagement: 0.1,
            has_next_step: 0.0,
            close_date_ok: 0.2,
            stage_progress: 0.4,
            competition: 0.7,
        };
        let insp = inspect_deal(&weak, &model);
        assert!(
            insp.health < 0.4,
            "weak deal health {}, expected low",
            insp.health
        );
        assert!(
            insp.risk_factors.len() >= 4,
            "expected named risks: {:?}",
            insp.risk_factors
        );
        assert!(insp.win_probability < 0.5);

        let strong = DealFeatures {
            staleness: 0.05,
            engagement: 0.95,
            has_next_step: 1.0,
            close_date_ok: 1.0,
            stage_progress: 0.9,
            competition: 0.0,
        };
        let insp2 = inspect_deal(&strong, &model);
        assert!(insp2.health > 0.8, "strong deal health {}", insp2.health);
        assert!(insp2.risk_factors.is_empty());
        assert!(insp2.win_probability > 0.5);
    }

    /// Row 108: Holt-Winters recovers the trend and seasonality of a seeded
    /// series and forecasts the next season close to its true values.
    #[test]
    fn bl4688_holt_winters_forecasts_trend_and_season() {
        // Weekly demand with a linear ramp and a strong 4-week season.
        let season_len = 4;
        let mut series = Vec::new();
        for w in 0..8 {
            for s in 0..season_len {
                let seasonal = [10.0, 20.0, 30.0, 15.0][s];
                series.push(100.0 + 5.0 * w as f64 + seasonal);
            }
        }
        let model = HoltWinters::fit(&series, season_len, 0.4, 0.2, 0.5);
        assert_eq!(model.season_len(), 4);
        let fc = model.forecast(4);
        assert_eq!(fc.len(), 4);
        // True next-season values: base ~135 + the 4 seasonal offsets.
        let truth = [145.0, 155.0, 165.0, 150.0];
        for (got, want) in fc.iter().zip(truth.iter()) {
            assert!(
                (got - want).abs() < 15.0,
                "forecast {got:.1} too far from expected {want:.1}"
            );
        }
        // Deterministic.
        let model2 = HoltWinters::fit(&series, season_len, 0.4, 0.2, 0.5);
        assert_eq!(model, model2);
    }

    /// Row 323: gradient-boosted stumps fit a non-linear response on a
    /// seeded fixture and predict it better than the base mean.
    #[test]
    fn bl4688_smart_predict_boosted_stumps_fit_seeded_response() {
        // y = 10 if x0 >= 0.5 else 0, plus a small slope on x1.
        let mut samples = Vec::new();
        let mut targets = Vec::new();
        for i in 0..16 {
            let x0 = if i % 2 == 0 { 0.9 } else { 0.1 };
            let x1 = (i as f64) / 16.0;
            samples.push(vec![x0, x1]);
            targets.push(if x0 >= 0.5 { 10.0 + x1 } else { x1 });
        }
        let model = BoostedStumps::train(&samples, &targets, 4);
        assert!(!model.is_empty());
        let base = targets.iter().sum::<f64>() / targets.len() as f64;
        let hi = model.predict(&[0.9, 0.5]);
        let lo = model.predict(&[0.1, 0.5]);
        assert!(
            hi > base + 2.0,
            "high-branch prediction {hi} vs base {base}"
        );
        assert!(lo < base - 2.0, "low-branch prediction {lo} vs base {base}");
        // Deterministic.
        let model2 = BoostedStumps::train(&samples, &targets, 4);
        assert_eq!(model, model2);
    }

    /// Row 323 end-to-end: the smart-predict path scores a deal feature row
    /// through the boosted model and returns a bounded probability-like value.
    #[test]
    fn bl4688_smart_predict_scores_deal_features_end_to_end() {
        let mut samples = Vec::new();
        let mut targets = Vec::new();
        for i in 0..24 {
            let e = (i as f64) / 24.0;
            let s = 1.0 - e;
            let d = DealFeatures {
                staleness: s,
                engagement: e,
                has_next_step: if e > 0.5 { 1.0 } else { 0.0 },
                close_date_ok: e,
                stage_progress: e,
                competition: s,
            };
            samples.push(d.vector());
            // Target: a deal-health proxy in [0, 1] correlated with engagement.
            targets.push((0.7 * e + 0.3 * (1.0 - s)).clamp(0.0, 1.0));
        }
        let model = BoostedStumps::train(&samples, &targets, 6);
        let good = DealFeatures {
            staleness: 0.05,
            engagement: 0.95,
            has_next_step: 1.0,
            close_date_ok: 0.95,
            stage_progress: 0.9,
            competition: 0.0,
        };
        let bad = DealFeatures {
            staleness: 0.95,
            engagement: 0.05,
            has_next_step: 0.0,
            close_date_ok: 0.05,
            stage_progress: 0.1,
            competition: 0.9,
        };
        let p_good = model.predict(&good.vector());
        let p_bad = model.predict(&bad.vector());
        assert!(
            p_good > p_bad,
            "good deal {p_good} should outrank bad {p_bad}"
        );
        for v in [p_good, p_bad] {
            assert!((-0.1..=1.1).contains(&v), "prediction {v} out of range");
        }
    }

    /// DealFeatures layout matches DEAL_FEATURE_NAMES (used by explanations).
    #[test]
    fn bl4688_deal_feature_names_match_vector_layout() {
        let d = DealFeatures {
            staleness: 1.0,
            engagement: 2.0,
            has_next_step: 3.0,
            close_date_ok: 4.0,
            stage_progress: 5.0,
            competition: 6.0,
        };
        let v = d.vector();
        assert_eq!(v.len(), DEAL_FEATURE_NAMES.len());
        for (i, name) in DEAL_FEATURE_NAMES.iter().enumerate() {
            assert!(!name.is_empty());
            assert!((v[i] - (i as f64 + 1.0)).abs() < f64::EPSILON);
        }
    }
}
