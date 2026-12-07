//! BL4685: COVERAGE row 95 — contract lifecycle management, extending the
//! row-11 Contract state machine with the full lifecycle: contract requests,
//! clause libraries, obligation/milestone tracking and lifecycle-stage
//! progression over the shipped `Contract` type.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

use crate::{compute_term_end, Contract};

/// Stages of the contract lifecycle from intake to renewal/termination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStage {
    Requested,
    InNegotiation,
    PendingSignature,
    Signed,
    InEffect,
    Renewing,
    Closing,
    Closed,
}

impl LifecycleStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::InNegotiation => "in_negotiation",
            Self::PendingSignature => "pending_signature",
            Self::Signed => "signed",
            Self::InEffect => "in_effect",
            Self::Renewing => "renewing",
            Self::Closing => "closing",
            Self::Closed => "closed",
        }
    }

    /// Whether moving from `self` to `target` follows the lifecycle.
    pub fn can_advance_to(self, target: Self) -> bool {
        use LifecycleStage::*;
        matches!(
            (self, target),
            (Requested, InNegotiation)
                | (InNegotiation, PendingSignature)
                | (InNegotiation, Closed) // withdrawn
                | (PendingSignature, Signed)
                | (PendingSignature, InNegotiation) // sent back for edits
                | (Signed, InEffect)
                | (InEffect, Renewing)
                | (InEffect, Closing)
                | (Renewing, InEffect) // renewed for a new term
                | (Closing, Closed)
        )
    }
}

/// A clause from the shared clause library, reusable across contracts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clause {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub category: String,
    pub body: String,
    /// Clauses marked mandatory must be attached before signing.
    pub mandatory: bool,
}

/// Validate a clause definition.
pub fn validate_clause(clause: &Clause) -> Result<(), String> {
    if clause.name.trim().is_empty() {
        return Err("clause name must not be empty".into());
    }
    if clause.body.trim().len() < 20 {
        return Err("clause body must be at least 20 characters".into());
    }
    Ok(())
}

/// An obligation or milestone the contract must satisfy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractObligation {
    pub id: Uuid,
    pub contract_id: Uuid,
    pub description: String,
    pub due_date: NaiveDate,
    pub completed: bool,
    pub completed_at: Option<DateTime<Utc>>,
}

impl ContractObligation {
    /// Is this obligation overdue as of `today` (and not completed)?
    pub fn is_overdue(&self, today: NaiveDate) -> bool {
        !self.completed && self.due_date < today
    }
}

/// Lifecycle record tracking a contract through intake to close.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractLifecycle {
    pub contract: Contract,
    pub stage: LifecycleStage,
    pub attached_clauses: Vec<Uuid>,
    pub obligations: Vec<ContractObligation>,
    /// Signature slots: each signer name is filled when they sign.
    pub signatures: HashMap<String, Option<DateTime<Utc>>>,
    pub history: Vec<(LifecycleStage, DateTime<Utc>)>,
}

impl ContractLifecycle {
    /// Open a lifecycle for a requested contract (starts in Requested).
    pub fn start(contract: Contract, signers: &[String], at: DateTime<Utc>) -> Self {
        Self {
            contract,
            stage: LifecycleStage::Requested,
            attached_clauses: Vec::new(),
            obligations: Vec::new(),
            signatures: signers.iter().map(|s| (s.clone(), None)).collect(),
            history: vec![(LifecycleStage::Requested, at)],
        }
    }

    /// Advance to the next lifecycle stage, enforcing the stage machine.
    pub fn advance(&mut self, target: LifecycleStage, at: DateTime<Utc>) -> Result<(), String> {
        if !self.stage.can_advance_to(target) {
            return Err(format!(
                "cannot move contract lifecycle from {} to {}",
                self.stage.as_str(),
                target.as_str()
            ));
        }
        // Signing gates: PendingSignature -> Signed needs every signer.
        if target == LifecycleStage::Signed {
            let unsigned = self.signatures.values().filter(|s| s.is_none()).count();
            if unsigned > 0 {
                return Err(format!("{} signature(s) still outstanding", unsigned));
            }
        }
        self.stage = target;
        self.history.push((target, at));
        Ok(())
    }

    /// Record one signer's signature.
    pub fn sign(&mut self, signer: &str, at: DateTime<Utc>) -> Result<(), String> {
        match self.signatures.get_mut(signer) {
            Some(slot) => {
                if slot.is_some() {
                    return Err(format!("{} already signed", signer));
                }
                *slot = Some(at);
                Ok(())
            }
            None => Err(format!("{} is not a listed signer", signer)),
        }
    }

    /// Attach a clause by id; a clause may be attached once.
    pub fn attach_clause(&mut self, clause_id: Uuid) -> Result<(), String> {
        if self.attached_clauses.contains(&clause_id) {
            return Err("clause already attached".into());
        }
        self.attached_clauses.push(clause_id);
        Ok(())
    }

    /// Add an obligation to the contract.
    pub fn add_obligation(
        &mut self,
        description: String,
        due_date: NaiveDate,
    ) -> &ContractObligation {
        let ob = ContractObligation {
            id: Uuid::new_v4(),
            contract_id: self.contract.id,
            description,
            due_date,
            completed: false,
            completed_at: None,
        };
        self.obligations.push(ob);
        self.obligations.last().unwrap()
    }

    /// Complete an obligation by id.
    pub fn complete_obligation(&mut self, id: Uuid, at: DateTime<Utc>) -> Result<(), String> {
        let ob = self
            .obligations
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or("obligation not found")?;
        if ob.completed {
            return Err("obligation already completed".into());
        }
        ob.completed = true;
        ob.completed_at = Some(at);
        Ok(())
    }

    /// Obligations still outstanding as of `today`.
    pub fn outstanding_obligations(&self) -> Vec<&ContractObligation> {
        self.obligations.iter().filter(|o| !o.completed).collect()
    }

    /// Overdue obligations as of `today`.
    pub fn overdue_obligations(&self, today: NaiveDate) -> Vec<&ContractObligation> {
        self.obligations
            .iter()
            .filter(|o| o.is_overdue(today))
            .collect()
    }

    /// Renew for another term: only meaningful once InEffect and moving
    /// through Renewing; advances the contract's start date and mirrors the
    /// shipped `Contract::renew` state machine.
    pub fn renew(&mut self) -> Result<(), String> {
        if self.stage != LifecycleStage::InEffect {
            return Err("renewal requires the contract to be in effect".into());
        }
        self.contract.renew()?;
        self.stage = LifecycleStage::Renewing;
        Ok(())
    }

    /// Whether the contract term ends within `days` of `today` and should
    /// enter the renewal window (the shipped expiry semantics).
    pub fn in_renewal_window(&self, today: NaiveDate, days: u32) -> bool {
        let end = compute_term_end(self.contract.start_date, self.contract.term_months);
        (end - today).num_days().max(0) as u32 <= days
    }
}

/// Compute the annualised value of a contract from monthly value.
pub fn annualised_value(monthly: Decimal) -> Decimal {
    monthly * Decimal::from(12)
}

#[cfg(test)]
mod bl4685_tests {
    use super::*;
    use crate::ContractStatus;

    fn contract() -> Contract {
        Contract {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            contract_number: "CT-2026-095".into(),
            status: ContractStatus::Draft,
            start_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            term_months: 12,
            auto_renew: true,
            annual_value: Decimal::new(120_000, 0),
            notice_period_days: 30,
            special_terms: None,
        }
    }

    fn clause(name: &str) -> Clause {
        Clause {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: name.into(),
            category: "legal".into(),
            body: "Standard limitation of liability clause text for review.".into(),
            mandatory: false,
        }
    }

    #[test]
    fn bl4685_row95_lifecycle_stage_machine() {
        let c = contract();
        let mut lc = ContractLifecycle::start(c, &["Alice".into(), "Bob".into()], Utc::now());
        assert_eq!(lc.stage, LifecycleStage::Requested);
        // Requested -> Signed directly is rejected.
        assert!(lc.advance(LifecycleStage::Signed, Utc::now()).is_err());
        lc.advance(LifecycleStage::InNegotiation, Utc::now())
            .unwrap();
        lc.advance(LifecycleStage::PendingSignature, Utc::now())
            .unwrap();
        // Cannot sign-off with unsigned signatures.
        assert!(lc.advance(LifecycleStage::Signed, Utc::now()).is_err());
        lc.sign("Alice", Utc::now()).unwrap();
        assert!(lc.sign("Alice", Utc::now()).is_err(), "no double signing");
        assert!(lc.sign("Mallory", Utc::now()).is_err(), "unknown signer");
        lc.sign("Bob", Utc::now()).unwrap();
        lc.advance(LifecycleStage::Signed, Utc::now()).unwrap();
        lc.advance(LifecycleStage::InEffect, Utc::now()).unwrap();
        assert_eq!(lc.stage, LifecycleStage::InEffect);
    }

    #[test]
    fn bl4685_row95_renewal_window_and_renew() {
        let mut c = contract();
        c.status = ContractStatus::Active; // renew() requires a non-draft contract
        let mut lc = ContractLifecycle::start(c, &[], Utc::now());
        lc.stage = LifecycleStage::InEffect;
        // Term: 2026-01-15 + 12 months = 2027-01-15. 2026-12-20 is within 30 days.
        let near = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let far = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        assert!(lc.in_renewal_window(near, 30));
        assert!(!lc.in_renewal_window(far, 30));
        lc.renew().unwrap();
        assert_eq!(lc.stage, LifecycleStage::Renewing);
        assert_eq!(
            lc.contract.start_date,
            NaiveDate::from_ymd_opt(2027, 1, 15).unwrap()
        );
        // Renewing cannot renew again without re-entering InEffect.
        assert!(lc.renew().is_err());
    }

    #[test]
    fn bl4685_row95_clauses_and_obligations() {
        assert!(validate_clause(&clause("Liability")).is_ok());
        let mut bad = clause("x");
        bad.body = "short".into();
        assert!(validate_clause(&bad).is_err());

        let c = contract();
        let cid = c.id;
        let mut lc = ContractLifecycle::start(c, &[], Utc::now());
        let cl = clause("Liability");
        lc.attach_clause(cl.id).unwrap();
        assert!(lc.attach_clause(cl.id).is_err(), "no duplicate attach");

        let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let ob1 = lc
            .add_obligation(
                "Deliver onboarding workshop".into(),
                NaiveDate::from_ymd_opt(2026, 2, 20).unwrap(),
            )
            .id;
        lc.add_obligation(
            "Quarterly business review".into(),
            NaiveDate::from_ymd_opt(2026, 4, 1).unwrap(),
        );
        assert_eq!(lc.obligations[0].contract_id, cid);
        assert!(
            lc.overdue_obligations(today).len() == 1,
            "only the past-due one"
        );
        assert_eq!(lc.outstanding_obligations().len(), 2);
        lc.complete_obligation(ob1, Utc::now()).unwrap();
        assert!(lc.overdue_obligations(today).is_empty());
        assert!(
            lc.complete_obligation(ob1, Utc::now()).is_err(),
            "no double complete"
        );
    }

    #[test]
    fn bl4685_row95_annualised_value() {
        assert_eq!(
            annualised_value(Decimal::new(9995, 2)),
            Decimal::new(119_940, 2)
        );
    }
}
