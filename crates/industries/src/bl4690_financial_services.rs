// ---------------------------------------------------------------------------
// BL4690: Row #167 — Financial Services Cloud (client profiles and goals)
// Salesforce FSC equivalent: household/client profiles that group individuals,
// and financial goals tracked against target amounts with progress.
// ---------------------------------------------------------------------------

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// Errors from financial-services operations.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A client (household or individual) profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClientProfile {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Individuals belonging to this household/profile.
    pub member_ids: Vec<Uuid>,
    /// Risk appetite used to suitability-check recommendations.
    pub risk_appetite: RiskAppetite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskAppetite {
    Conservative,
    Moderate,
    Aggressive,
}

/// A financial goal tracked against a target amount.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FinancialGoal {
    pub id: Uuid,
    pub profile_id: Uuid,
    pub name: String,
    pub target_amount: Decimal,
    /// Amount contributed towards the goal so far.
    pub contributed: Decimal,
}

/// Progress of a goal towards its target.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct GoalProgress {
    pub goal_id: Uuid,
    pub contributed: Decimal,
    pub target_amount: Decimal,
    /// Contributed / target, capped at 1 (0 for a zero target).
    pub pct: Decimal,
    pub achieved: bool,
}

/// BL4690 row 167: create a client profile — members must be distinct.
pub fn create_profile(
    tenant_id: Uuid,
    name: &str,
    member_ids: Vec<Uuid>,
    risk: RiskAppetite,
) -> Result<ClientProfile, FsError> {
    if name.trim().is_empty() {
        return Err(FsError::Validation("profile needs a name".into()));
    }
    let distinct = member_ids.iter().collect::<HashSet<_>>().len();
    if distinct != member_ids.len() {
        return Err(FsError::Validation(
            "profile members must be distinct".into(),
        ));
    }
    Ok(ClientProfile {
        id: Uuid::new_v4(),
        tenant_id,
        name: name.trim().to_string(),
        member_ids,
        risk_appetite: risk,
    })
}

/// BL4690 row 167: create a goal on a profile.
pub fn create_goal(
    profile: &ClientProfile,
    name: &str,
    target_amount: Decimal,
) -> Result<FinancialGoal, FsError> {
    if name.trim().is_empty() {
        return Err(FsError::Validation("goal needs a name".into()));
    }
    if target_amount <= Decimal::ZERO {
        return Err(FsError::Validation("goal target must be positive".into()));
    }
    Ok(FinancialGoal {
        id: Uuid::new_v4(),
        profile_id: profile.id,
        name: name.trim().to_string(),
        target_amount,
        contributed: Decimal::ZERO,
    })
}

/// BL4690 row 167: record a contribution and return the goal's progress.
pub fn contribute(goal: &mut FinancialGoal, amount: Decimal) -> Result<GoalProgress, FsError> {
    if amount <= Decimal::ZERO {
        return Err(FsError::Validation(
            "a contribution must be positive".into(),
        ));
    }
    goal.contributed += amount;
    Ok(goal_progress(goal))
}

/// BL4690 row 167: progress of a goal (capped at 100%).
pub fn goal_progress(goal: &FinancialGoal) -> GoalProgress {
    let pct = if goal.target_amount.is_zero() {
        Decimal::ZERO
    } else {
        (goal.contributed / goal.target_amount).min(Decimal::ONE)
    };
    GoalProgress {
        goal_id: goal.id,
        contributed: goal.contributed,
        target_amount: goal.target_amount,
        pct,
        achieved: goal.contributed >= goal.target_amount,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// BL4690 row 167: profiles and goals validate inputs.
    #[test]
    fn bl4690_fs_profile_and_goal_validate() {
        let err = create_profile(
            Uuid::new_v4(),
            "  ",
            vec![Uuid::new_v4()],
            RiskAppetite::Moderate,
        )
        .unwrap_err();
        assert!(matches!(err, FsError::Validation(_)));
        let m = Uuid::new_v4();
        let err = create_profile(
            Uuid::new_v4(),
            "Smith",
            vec![m, m],
            RiskAppetite::Conservative,
        )
        .unwrap_err();
        assert!(
            matches!(err, FsError::Validation(_)),
            "duplicate members rejected"
        );
        let p = create_profile(
            Uuid::new_v4(),
            "Smith household",
            vec![m, Uuid::new_v4()],
            RiskAppetite::Aggressive,
        )
        .unwrap();
        assert_eq!(p.member_ids.len(), 2);
        let err = create_goal(&p, "retirement", dec!(0)).unwrap_err();
        assert!(
            matches!(err, FsError::Validation(_)),
            "zero target rejected"
        );
        let g = create_goal(&p, "college fund", dec!(50_000)).unwrap();
        assert_eq!(g.profile_id, p.id);
        assert_eq!(g.contributed, Decimal::ZERO);
    }

    /// BL4690 row 167: contributions track progress and cap at 100%.
    #[test]
    fn bl4690_fs_goal_progress_tracks_contributions() {
        let p = create_profile(
            Uuid::new_v4(),
            "Household",
            vec![Uuid::new_v4()],
            RiskAppetite::Moderate,
        )
        .unwrap();
        let mut g = create_goal(&p, "home", dec!(100_000)).unwrap();
        let prog = contribute(&mut g, dec!(40_000)).unwrap();
        assert_eq!(prog.pct, dec!(0.4));
        assert!(!prog.achieved);
        let prog = contribute(&mut g, dec!(60_000)).unwrap();
        assert!(prog.achieved);
        assert_eq!(prog.pct, Decimal::ONE);
        // over-contribution still caps the percentage
        let prog = contribute(&mut g, dec!(10_000)).unwrap();
        assert_eq!(prog.pct, Decimal::ONE);
        let err = contribute(&mut g, dec!(-5)).unwrap_err();
        assert!(matches!(err, FsError::Validation(_)));
    }
}
