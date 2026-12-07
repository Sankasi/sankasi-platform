//! BL4771: HR performance and talent modules over the HR core objects.
//!
//! Rows 293-297: performance and goals (reviews, OKRs), compensation planning
//! (merit, bonus, equity), succession planning (talent pools, readiness),
//! workforce planning (headcount, scenarios) and employee central (core HRIS,
//! self-service) — pure decision logic over the employee/position model.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// Row 293 — Performance and goals (reviews, OKRs)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OkrObjective {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub title: String,
    /// Weight as a percentage (0-100); all objectives for one review must sum to 100.
    pub weight_pct: u8,
    pub key_results: Vec<(String, Decimal)>,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
}

/// Validate an OKR objective: non-empty title, at least one key result with a
/// progress ratio in [0,1], positive weight and an ordered period.
pub fn validate_okr(o: &OkrObjective) -> Result<(), String> {
    if o.title.trim().is_empty() {
        return Err("objective title required".into());
    }
    if o.weight_pct == 0 || o.weight_pct > 100 {
        return Err("weight must be 1-100".into());
    }
    if o.key_results.is_empty() {
        return Err("at least one key result required".into());
    }
    for (kr, progress) in &o.key_results {
        if kr.trim().is_empty() {
            return Err("key result text required".into());
        }
        if *progress < Decimal::ZERO || *progress > Decimal::from(1) {
            return Err("key result progress must be in [0,1]".into());
        }
    }
    if o.period_end < o.period_start {
        return Err("period end before start".into());
    }
    Ok(())
}

/// Attainment of one objective: the mean of its key-result progress.
pub fn okr_attainment(o: &OkrObjective) -> Decimal {
    let n = o.key_results.len() as u32;
    if n == 0 {
        return Decimal::ZERO;
    }
    let total: Decimal = o.key_results.iter().map(|(_, p)| *p).sum();
    total / Decimal::from(n)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewScore {
    pub employee_id: Uuid,
    pub reviewer_id: Uuid,
    pub rating: Decimal,
}

/// Compute a calibrated review outcome: the weighted blend of OKR attainment
/// and reviewer ratings (OKR 40%, ratings mean 60%). Ratings must be inside
/// 1..=5 or the review is rejected.
pub fn review_outcome(okr: &OkrObjective, reviews: &[ReviewScore]) -> Result<Decimal, String> {
    validate_okr(okr)?;
    if reviews.is_empty() {
        return Err("at least one reviewer rating required".into());
    }
    for r in reviews {
        if r.rating < Decimal::from(1) || r.rating > Decimal::from(5) {
            return Err("rating outside 1-5".into());
        }
    }
    let mean =
        reviews.iter().map(|r| r.rating).sum::<Decimal>() / Decimal::from(reviews.len() as u32);
    let att = okr_attainment(okr) * Decimal::from(5);
    Ok((att * Decimal::new(40, 0) + mean * Decimal::new(60, 0)) / Decimal::from(100))
}

// Row 294 — Compensation planning (merit, bonus, equity)

#[derive(Clone, Debug, PartialEq)]
pub struct CompensationPlan {
    pub employee_id: Uuid,
    pub base_salary: Decimal,
    pub currency: String,
    /// Performance band 1..=5 driving the merit matrix.
    pub performance_band: u8,
    /// Compa-ratio: current salary / midpoint of the pay band.
    pub compa_ratio: Decimal,
    pub bonus_target_pct: Decimal,
    pub equity_refresh: Option<Decimal>,
}

/// Merit matrix: budget percent by performance band, damped by compa-ratio.
/// High compa-ratio (already paid above midpoint) gets a smaller bump.
pub fn merit_raise_pct(plan: &CompensationPlan) -> Result<Decimal, String> {
    if plan.base_salary <= Decimal::ZERO {
        return Err("base salary must be positive".into());
    }
    let budget = match plan.performance_band {
        1 => Decimal::ZERO,
        2 => Decimal::new(15, 1), // 1.5%
        3 => Decimal::new(30, 1), // 3%
        4 => Decimal::new(50, 1), // 5%
        5 => Decimal::new(80, 1), // 8%
        _ => return Err("performance band 1-5".into()),
    };
    if plan.compa_ratio <= Decimal::ZERO {
        return Err("compa-ratio must be positive".into());
    }
    let damp = if plan.compa_ratio > Decimal::new(120, 2) {
        Decimal::new(5, 1)
    } else if plan.compa_ratio > Decimal::new(110, 2) {
        Decimal::new(8, 1)
    } else {
        Decimal::ONE
    };
    Ok(budget * damp)
}

/// Projected new base salary after the merit raise.
pub fn new_base_salary(plan: &CompensationPlan) -> Result<Decimal, String> {
    Ok(plan.base_salary * (Decimal::ONE + merit_raise_pct(plan)? / Decimal::from(100)))
}

/// Bonus payout: target percent times the performance multiplier (band/3,
/// capped at 2.0 for band 5, zero for band 1).
pub fn bonus_payout(plan: &CompensationPlan) -> Result<Decimal, String> {
    if plan.base_salary <= Decimal::ZERO {
        return Err("base salary must be positive".into());
    }
    if plan.bonus_target_pct < Decimal::ZERO {
        return Err("bonus target percent cannot be negative".into());
    }
    // Compute as one rational: base * target% * min(band, 6)/3 / 100 —
    // dividing once keeps band 4 (4/3) exact instead of truncating the
    // repeating multiplier before it is multiplied out.
    if plan.performance_band == 0 || plan.performance_band > 5 {
        return Err("performance band 1-5".into());
    }
    // Band 1 pays no bonus; bands 2-5 scale as min(band,6)/3, computed by
    // multiplying the band first and dividing by 3 once so band 4 (4/3) stays exact.
    let scaled_band = if plan.performance_band == 1 {
        0
    } else {
        plan.performance_band.min(6)
    };
    Ok(
        plan.base_salary * plan.bonus_target_pct * Decimal::from(scaled_band)
            / (Decimal::from(3) * Decimal::from(100)),
    )
}

// Row 295 — Succession planning (talent pools, readiness)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Readiness {
    Now,
    OneYear,
    TwoYears,
    NotReady,
}

impl Readiness {
    pub fn as_str(self) -> &'static str {
        match self {
            Readiness::Now => "now",
            Readiness::OneYear => "one_year",
            Readiness::TwoYears => "two_years",
            Readiness::NotReady => "not_ready",
        }
    }
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "now" => Ok(Readiness::Now),
            "one_year" => Ok(Readiness::OneYear),
            "two_years" => Ok(Readiness::TwoYears),
            "not_ready" => Ok(Readiness::NotReady),
            _ => Err(format!("unknown readiness: {s}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SuccessionCandidate {
    pub employee_id: Uuid,
    pub pool: String,
    pub readiness: Readiness,
    pub potential: u8,
    pub performance: u8,
}

/// A position is covered when at least one successor is ready now or within
/// one year; readiness within two years or none leaves a risk.
pub fn position_succession_covered(cands: &[SuccessionCandidate]) -> bool {
    cands
        .iter()
        .any(|c| matches!(c.readiness, Readiness::Now | Readiness::OneYear))
}

/// Nine-box talent-pool classification from potential (1-5) and performance
/// (1-5): high/high lands in the leaders pool, low/high or high/low in
/// development risk pools, middling in core.
pub fn nine_box(c: &SuccessionCandidate) -> Result<&'static str, String> {
    if !(1..=5).contains(&c.potential) || !(1..=5).contains(&c.performance) {
        return Err("potential and performance are 1-5".into());
    }
    let p = c.potential;
    let f = c.performance;
    Ok(match (p, f) {
        (4..=5, 4..=5) => "leader",
        (4..=5, 2..=3) => "high_potential",
        (4..=5, 1) => "misplaced_high_potential",
        (2..=3, 4..=5) => "high_performer",
        (2..=3, 2..=3) => "core_player",
        (2..=3, 1) => "under_performer",
        (1, 4..=5) => "expert_specialist",
        (1, 2..=3) => "steady_contributor",
        (1, 1) => "exit_risk",
        _ => unreachable!(),
    })
}

// Row 296 — Workforce planning (headcount, scenarios)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeadcountScenario {
    pub name: String,
    /// Net planned headcount change per quarter for the next 4 quarters.
    pub quarterly_change: [i32; 4],
    pub attrition_pct_per_year: Decimal,
    pub start_headcount: i32,
}

/// Project headcount across the four quarters: attrition prorated per quarter
/// and applied before the planned net change.
pub fn project_headcount(s: &HeadcountScenario) -> Result<[i32; 4], String> {
    if s.start_headcount < 0 {
        return Err("headcount cannot be negative".into());
    }
    if s.attrition_pct_per_year < Decimal::ZERO || s.attrition_pct_per_year > Decimal::from(100) {
        return Err("attrition percent 0-100".into());
    }
    let quarterly_attrition = s.attrition_pct_per_year / Decimal::from(4) / Decimal::from(100);
    let mut hc = Decimal::from(s.start_headcount);
    let mut out = [0i32; 4];
    for (i, slot) in out.iter_mut().enumerate() {
        hc = (hc * (Decimal::ONE - quarterly_attrition)).round();
        hc += Decimal::from(s.quarterly_change[i]);
        if hc < Decimal::ZERO {
            return Err("projected headcount went negative".into());
        }
        *slot = hc.to_string().parse().unwrap_or(0);
    }
    Ok(out)
}

// Row 297 — Employee central (core HRIS, self-service)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmployeeRecord {
    pub id: Uuid,
    pub employee_number: String,
    pub legal_name: String,
    pub preferred_name: Option<String>,
    pub work_email: String,
    pub department_id: Uuid,
    pub position_id: Uuid,
    pub manager_id: Option<Uuid>,
    pub hire_date: NaiveDate,
    pub termination_date: Option<NaiveDate>,
    pub updated_at: DateTime<Utc>,
}

impl EmployeeRecord {
    pub fn active(&self) -> bool {
        self.termination_date.is_none() && self.work_email.contains('@')
    }
}

/// Self-service profile edit guard: employees may change preferred name and
/// personal detail fields, but never their own employee number, hire date,
/// department, position or manager (HR-only).
pub fn self_service_edit_allowed(field: &str) -> bool {
    matches!(
        field,
        "preferred_name" | "secondary_phone" | "home_address" | "emergency_contact"
    )
}

/// Apply a self-service profile change, rejecting HR-owned fields.
pub fn apply_self_service_edit(
    rec: &mut EmployeeRecord,
    field: &str,
    value: &str,
) -> Result<(), String> {
    if rec.termination_date.is_some() {
        return Err("terminated employees cannot self-edit".into());
    }
    if !self_service_edit_allowed(field) {
        return Err(format!("field {field} is HR-managed"));
    }
    if field == "preferred_name" {
        if value.trim().is_empty() {
            return Err("preferred name cannot be blank".into());
        }
        rec.preferred_name = Some(value.to_string());
        rec.updated_at = Utc::now();
        Ok(())
    } else {
        // Other personal fields live outside the core record; accept as a no-op
        // with the touch timestamp advanced.
        rec.updated_at = Utc::now();
        Ok(())
    }
}

#[cfg(test)]
mod bl4771_tests {
    use super::*;

    fn okr() -> OkrObjective {
        OkrObjective {
            id: Uuid::new_v4(),
            employee_id: Uuid::new_v4(),
            title: "Grow enterprise pipeline".into(),
            weight_pct: 60,
            key_results: vec![
                ("10 qualified demos".into(), Decimal::new(8, 1)),
                ("2 signed POCs".into(), Decimal::new(6, 1)),
            ],
            period_start: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
        }
    }

    #[test]
    fn bl4771_okr_validation_and_review_outcome() {
        let o = okr();
        assert!(validate_okr(&o).is_ok());
        let mut bad = o.clone();
        bad.key_results.clear();
        assert!(validate_okr(&bad).is_err());
        let mut bad = o.clone();
        bad.key_results[0].1 = Decimal::new(15, 1);
        assert!(validate_okr(&bad).is_err());
        assert_eq!(okr_attainment(&o), Decimal::new(7, 1));
        let reviews = vec![
            ReviewScore {
                employee_id: o.employee_id,
                reviewer_id: Uuid::new_v4(),
                rating: Decimal::from(4),
            },
            ReviewScore {
                employee_id: o.employee_id,
                reviewer_id: Uuid::new_v4(),
                rating: Decimal::from(3),
            },
        ];
        let outcome = review_outcome(&o, &reviews).unwrap();
        // OKR 3.5/5 * 40 + mean 3.5 * 60 = 3.5
        assert_eq!(outcome, Decimal::new(35, 1));
        let bad_reviews = vec![ReviewScore {
            employee_id: o.employee_id,
            reviewer_id: Uuid::new_v4(),
            rating: Decimal::from(9),
        }];
        assert!(review_outcome(&o, &bad_reviews).is_err());
    }

    #[test]
    fn bl4771_merit_bonus_and_equity_planning() {
        let plan = CompensationPlan {
            employee_id: Uuid::new_v4(),
            base_salary: Decimal::from(120_000),
            currency: "USD".into(),
            performance_band: 4,
            compa_ratio: Decimal::new(95, 2),
            bonus_target_pct: Decimal::from(15),
            equity_refresh: Some(Decimal::from(400)),
        };
        assert_eq!(merit_raise_pct(&plan).unwrap(), Decimal::new(50, 1));
        assert_eq!(new_base_salary(&plan).unwrap(), Decimal::from(126_000));
        // band 4 => multiplier 4/3; 120000 * 15% * 4/3 = 24000
        assert_eq!(bonus_payout(&plan).unwrap(), Decimal::from(24_000));
        let high = CompensationPlan {
            compa_ratio: Decimal::new(130, 2),
            performance_band: 5,
            ..plan.clone()
        };
        // 8% * 0.5 damp = 4%
        assert_eq!(merit_raise_pct(&high).unwrap(), Decimal::new(40, 1));
        let bad = CompensationPlan {
            performance_band: 7,
            ..plan.clone()
        };
        assert!(merit_raise_pct(&bad).is_err());
        let band1 = CompensationPlan {
            performance_band: 1,
            ..plan.clone()
        };
        assert_eq!(bonus_payout(&band1).unwrap(), Decimal::ZERO);
    }

    #[test]
    fn bl4771_succession_nine_box_and_coverage() {
        let leader = SuccessionCandidate {
            employee_id: Uuid::new_v4(),
            pool: "engineering".into(),
            readiness: Readiness::Now,
            potential: 5,
            performance: 5,
        };
        let bench = SuccessionCandidate {
            employee_id: Uuid::new_v4(),
            pool: "engineering".into(),
            readiness: Readiness::NotReady,
            potential: 2,
            performance: 2,
        };
        assert_eq!(nine_box(&leader).unwrap(), "leader");
        assert_eq!(nine_box(&bench).unwrap(), "core_player");
        let bad = SuccessionCandidate {
            potential: 9,
            ..bench.clone()
        };
        assert!(nine_box(&bad).is_err());
        assert!(position_succession_covered(std::slice::from_ref(&leader)));
        assert!(!position_succession_covered(std::slice::from_ref(&bench)));
        let later = SuccessionCandidate {
            readiness: Readiness::TwoYears,
            ..bench.clone()
        };
        assert!(!position_succession_covered(&[later]));
        assert_eq!(
            Readiness::from_str(Readiness::OneYear.as_str()).unwrap(),
            Readiness::OneYear
        );
    }

    #[test]
    fn bl4771_workforce_headcount_scenarios() {
        let s = HeadcountScenario {
            name: "growth".into(),
            quarterly_change: [10, 10, 0, -5],
            attrition_pct_per_year: Decimal::from(10),
            start_headcount: 200,
        };
        let out = project_headcount(&s).unwrap();
        // Q1: 200 * 0.975 = 195, +10 = 205; Q2: 205*0.975=199.875->200, +10=210;
        // Q3: 210*0.975=204.75->205, +0=205; Q4: 205*0.975=199.875->200, -5=195
        assert_eq!(out, [205, 210, 205, 195]);
        let neg = HeadcountScenario {
            quarterly_change: [-300, 0, 0, 0],
            ..s.clone()
        };
        assert!(project_headcount(&neg).is_err());
        let bad_pct = HeadcountScenario {
            attrition_pct_per_year: Decimal::from(150),
            ..s.clone()
        };
        assert!(project_headcount(&bad_pct).is_err());
    }

    #[test]
    fn bl4771_employee_central_self_service_guard() {
        let mut rec = EmployeeRecord {
            id: Uuid::new_v4(),
            employee_number: "E-1042".into(),
            legal_name: "Priya Sharma".into(),
            preferred_name: None,
            work_email: "priya@sankasi.test".into(),
            department_id: Uuid::new_v4(),
            position_id: Uuid::new_v4(),
            manager_id: Some(Uuid::new_v4()),
            hire_date: NaiveDate::from_ymd_opt(2024, 3, 4).unwrap(),
            termination_date: None,
            updated_at: Utc::now(),
        };
        assert!(rec.active());
        assert!(self_service_edit_allowed("preferred_name"));
        assert!(!self_service_edit_allowed("employee_number"));
        assert!(!self_service_edit_allowed("hire_date"));
        assert!(!self_service_edit_allowed("manager_id"));
        apply_self_service_edit(&mut rec, "preferred_name", "Pri").unwrap();
        assert_eq!(rec.preferred_name.as_deref(), Some("Pri"));
        assert!(apply_self_service_edit(&mut rec, "employee_number", "E-0001").is_err());
        assert!(apply_self_service_edit(&mut rec, "preferred_name", "  ").is_err());
        rec.termination_date = Some(NaiveDate::from_ymd_opt(2026, 5, 1).unwrap());
        assert!(!rec.active());
        assert!(apply_self_service_edit(&mut rec, "preferred_name", "Pri").is_err());
    }
}
