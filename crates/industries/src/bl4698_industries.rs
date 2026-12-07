//! # sankasi-industries
//!
//! Industry-cloud domain modules for the Sankasi Platform (BL4698, COVERAGE
//! M8 rows 168, 174, 176, 170):
//!
//! - `health`: Health Cloud — patient 360 and care plans (row 168)
//! - `education`: Education Cloud — student lifecycle and admissions (row 174)
//! - `government`: Government Cloud — case management and permits (row 176)
//! - `consumer_goods`: Consumer Goods Cloud — retail execution and store visits (row 170)

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn now() -> DateTime<Utc> {
    Utc::now()
}

fn non_empty(s: &str, what: &str) -> Result<()> {
    if s.trim().is_empty() {
        return Err(IndustriesError::Validation(format!(
            "{what} must not be empty"
        )));
    }
    Ok(())
}

fn non_negative_amount(v: Decimal, what: &str) -> Result<()> {
    if v < Decimal::ZERO {
        return Err(IndustriesError::Validation(format!(
            "{what} must not be negative"
        )));
    }
    Ok(())
}

/// Errors shared by the industry modules.
#[derive(Debug, thiserror::Error)]
pub enum IndustriesError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("{0} not found")]
    NotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidTransition(String),
}

pub type Result<T> = std::result::Result<T, IndustriesError>;

// ---------------------------------------------------------------------------
// Row 168: Health Cloud — patient 360 and care plans
// ---------------------------------------------------------------------------

/// A patient record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Patient {
    pub id: Uuid,
    pub name: String,
    pub birth_date: NaiveDate,
    pub allergies: Vec<String>,
    pub conditions: Vec<String>,
    pub medications: Vec<String>,
}

/// One entry in a care plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareTask {
    pub id: Uuid,
    pub description: String,
    pub due_date: NaiveDate,
    pub completed: bool,
}

/// A care plan: the treatment roadmap for one patient.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarePlan {
    pub id: Uuid,
    pub patient_id: Uuid,
    pub goal: String,
    pub tasks: Vec<CareTask>,
}

impl CarePlan {
    pub fn new(patient_id: Uuid, goal: &str) -> Result<Self> {
        non_empty(goal, "care plan goal")?;
        Ok(Self {
            id: Uuid::new_v4(),
            patient_id,
            goal: goal.trim().to_string(),
            tasks: Vec::new(),
        })
    }

    /// Add a task to the plan.
    pub fn add_task(&mut self, description: &str, due_date: NaiveDate) -> Result<Uuid> {
        non_empty(description, "task description")?;
        let id = Uuid::new_v4();
        self.tasks.push(CareTask {
            id,
            description: description.trim().to_string(),
            due_date,
            completed: false,
        });
        Ok(id)
    }

    /// Mark a task complete; errors on unknown task ids.
    pub fn complete_task(&mut self, task_id: Uuid) -> Result<()> {
        let t = self
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| IndustriesError::NotFound("care task".into()))?;
        t.completed = true;
        Ok(())
    }

    /// Fraction of tasks completed in [0, 1].
    pub fn progress(&self) -> f64 {
        if self.tasks.is_empty() {
            return 0.0;
        }
        let done = self.tasks.iter().filter(|t| t.completed).count();
        done as f64 / self.tasks.len() as f64
    }
}

/// The patient-360 aggregate: patient, their care plans and overdue flags.
#[derive(Debug, Clone, Serialize)]
pub struct Patient360 {
    pub patient: Patient,
    pub plans: Vec<CarePlan>,
    /// Tasks past due and not completed, across all plans.
    pub overdue_tasks: Vec<Uuid>,
    /// Overall completion across every task in every plan.
    pub overall_progress: f64,
}

/// Build the patient-360 view for a patient as of `as_of` (row 168).
pub fn patient_360(patient: Patient, plans: Vec<CarePlan>, as_of: NaiveDate) -> Patient360 {
    let mut overdue = Vec::new();
    let mut total = 0usize;
    let mut done = 0usize;
    for plan in &plans {
        for t in &plan.tasks {
            total += 1;
            if t.completed {
                done += 1;
            } else if t.due_date < as_of {
                overdue.push(t.id);
            }
        }
    }
    Patient360 {
        overall_progress: if total == 0 {
            0.0
        } else {
            done as f64 / total as f64
        },
        patient,
        plans,
        overdue_tasks: overdue,
    }
}

// ---------------------------------------------------------------------------
// Row 174: Education Cloud — student lifecycle and admissions
// ---------------------------------------------------------------------------

/// The admissions/lifecycle state of a student.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StudentStatus {
    Applicant,
    Admitted,
    Enrolled,
    Graduated,
    Withdrawn,
}

/// A student progressing through the lifecycle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Student {
    pub id: Uuid,
    pub name: String,
    pub program: String,
    pub status: StudentStatus,
    /// Credits earned towards graduation.
    pub credits: u32,
}

/// The credits needed to graduate.
pub const GRADUATION_CREDITS: u32 = 120;

impl Student {
    pub fn new(name: &str, program: &str) -> Result<Self> {
        non_empty(name, "student name")?;
        non_empty(program, "program")?;
        Ok(Self {
            id: Uuid::new_v4(),
            name: name.trim().to_string(),
            program: program.trim().to_string(),
            status: StudentStatus::Applicant,
            credits: 0,
        })
    }

    /// Applicant -> Admitted.
    pub fn admit(&mut self) -> Result<()> {
        if self.status != StudentStatus::Applicant {
            return Err(IndustriesError::InvalidTransition(format!(
                "admit requires Applicant, student is {:?}",
                self.status
            )));
        }
        self.status = StudentStatus::Admitted;
        Ok(())
    }

    /// Admitted -> Enrolled.
    pub fn enrol(&mut self) -> Result<()> {
        if self.status != StudentStatus::Admitted {
            return Err(IndustriesError::InvalidTransition(format!(
                "enrol requires Admitted, student is {:?}",
                self.status
            )));
        }
        self.status = StudentStatus::Enrolled;
        Ok(())
    }

    /// Record earned credits. Only enrolled students accrue credits.
    pub fn record_credits(&mut self, credits: u32) -> Result<()> {
        if self.status != StudentStatus::Enrolled {
            return Err(IndustriesError::InvalidTransition(format!(
                "credits require Enrolled, student is {:?}",
                self.status
            )));
        }
        self.credits += credits;
        Ok(())
    }

    /// Enrolled -> Graduated when `GRADUATION_CREDITS` are earned.
    pub fn graduate(&mut self) -> Result<()> {
        if self.status != StudentStatus::Enrolled {
            return Err(IndustriesError::InvalidTransition(format!(
                "graduate requires Enrolled, student is {:?}",
                self.status
            )));
        }
        if self.credits < GRADUATION_CREDITS {
            return Err(IndustriesError::Validation(format!(
                "needs {} credits to graduate, has {}",
                GRADUATION_CREDITS, self.credits
            )));
        }
        self.status = StudentStatus::Graduated;
        Ok(())
    }

    /// Any state -> Withdrawn.
    pub fn withdraw(&mut self) {
        self.status = StudentStatus::Withdrawn;
    }
}

// ---------------------------------------------------------------------------
// Row 176: Government Cloud — case management and permits
// ---------------------------------------------------------------------------

/// A citizen/agency case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovCase {
    pub id: Uuid,
    pub subject: String,
    pub agency: String,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub resolution: Option<String>,
}

impl GovCase {
    pub fn open(subject: &str, agency: &str) -> Result<Self> {
        non_empty(subject, "case subject")?;
        non_empty(agency, "agency")?;
        Ok(Self {
            id: Uuid::new_v4(),
            subject: subject.trim().to_string(),
            agency: agency.trim().to_string(),
            opened_at: now(),
            closed_at: None,
            resolution: None,
        })
    }

    /// Close the case with a resolution note; a closed case cannot be re-closed.
    pub fn close(&mut self, resolution: &str) -> Result<()> {
        non_empty(resolution, "resolution")?;
        if self.closed_at.is_some() {
            return Err(IndustriesError::InvalidTransition(
                "case already closed".into(),
            ));
        }
        self.closed_at = Some(now());
        self.resolution = Some(resolution.trim().to_string());
        Ok(())
    }
}

/// The lifecycle of a permit application.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermitStatus {
    Submitted,
    UnderReview,
    Approved,
    Rejected,
    Issued,
}

/// A permit application moving through review.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Permit {
    pub id: Uuid,
    pub kind: String,
    pub applicant: String,
    pub status: PermitStatus,
    pub fee: Decimal,
    pub fee_paid: bool,
    pub reviewer_note: Option<String>,
}

impl Permit {
    pub fn submit(kind: &str, applicant: &str, fee: Decimal) -> Result<Self> {
        non_empty(kind, "permit kind")?;
        non_empty(applicant, "applicant")?;
        non_negative_amount(fee, "fee")?;
        Ok(Self {
            id: Uuid::new_v4(),
            kind: kind.trim().to_string(),
            applicant: applicant.trim().to_string(),
            status: PermitStatus::Submitted,
            fee,
            fee_paid: false,
            reviewer_note: None,
        })
    }

    /// Move the permit along its lifecycle. Allowed transitions:
    /// Submitted -> UnderReview -> Approved | Rejected; Approved -> Issued.
    pub fn transition(&mut self, to: PermitStatus, note: Option<&str>) -> Result<()> {
        let allowed = matches!(
            (self.status, to),
            (PermitStatus::Submitted, PermitStatus::UnderReview)
                | (PermitStatus::UnderReview, PermitStatus::Approved)
                | (PermitStatus::UnderReview, PermitStatus::Rejected)
                | (PermitStatus::Approved, PermitStatus::Issued)
        );
        if !allowed {
            return Err(IndustriesError::InvalidTransition(format!(
                "{:?} -> {:?} is not allowed",
                self.status, to
            )));
        }
        if to == PermitStatus::Issued && !self.fee_paid {
            return Err(IndustriesError::Validation(
                "permit cannot be issued before the fee is paid".into(),
            ));
        }
        self.status = to;
        self.reviewer_note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        Ok(())
    }

    /// Record the fee payment (must cover the permit fee). Required before
    /// an Approved permit can be Issued.
    pub fn pay_fee(&mut self, amount: Decimal) -> Result<()> {
        non_negative_amount(amount, "payment")?;
        if amount < self.fee {
            return Err(IndustriesError::Validation(format!(
                "payment {} below fee {}",
                amount, self.fee
            )));
        }
        self.fee_paid = true;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Row 170: Consumer Goods Cloud — retail execution and store visits
// ---------------------------------------------------------------------------

/// One checked task during a store visit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisitTask {
    pub kind: VisitTaskKind,
    pub note: Option<String>,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisitTaskKind {
    /// Shelf stock check / replenishment.
    StockCheck,
    /// Planogram (shelf layout) compliance.
    PlanogramAudit,
    /// Promotion display check.
    PromotionCheck,
    /// Competitor observation.
    CompetitorScan,
}

/// A retail-execution store visit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreVisit {
    pub id: Uuid,
    pub store_id: String,
    pub rep: String,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub tasks: Vec<VisitTask>,
}

impl StoreVisit {
    pub fn plan(store_id: &str, rep: &str, tasks: &[VisitTaskKind]) -> Result<Self> {
        non_empty(store_id, "store id")?;
        non_empty(rep, "representative")?;
        if tasks.is_empty() {
            return Err(IndustriesError::Validation(
                "a visit needs at least one task".into(),
            ));
        }
        Ok(Self {
            id: Uuid::new_v4(),
            store_id: store_id.trim().to_string(),
            rep: rep.trim().to_string(),
            started_at: None,
            finished_at: None,
            tasks: tasks
                .iter()
                .map(|k| VisitTask {
                    kind: *k,
                    note: None,
                    done: false,
                })
                .collect(),
        })
    }

    /// Start the visit (only a planned visit can start).
    pub fn start(&mut self) -> Result<()> {
        if self.started_at.is_some() {
            return Err(IndustriesError::InvalidTransition(
                "visit already started".into(),
            ));
        }
        self.started_at = Some(now());
        Ok(())
    }

    /// Complete one task by index, optionally with a note.
    pub fn complete_task(&mut self, index: usize, note: Option<&str>) -> Result<()> {
        if self.started_at.is_none() {
            return Err(IndustriesError::InvalidTransition(
                "complete tasks only after the visit starts".into(),
            ));
        }
        let t = self
            .tasks
            .get_mut(index)
            .ok_or_else(|| IndustriesError::NotFound("visit task".into()))?;
        t.done = true;
        t.note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        Ok(())
    }

    /// Finish the visit; requires every task done.
    pub fn finish(&mut self) -> Result<()> {
        if self.started_at.is_none() {
            return Err(IndustriesError::InvalidTransition(
                "visit not started".into(),
            ));
        }
        if self.finished_at.is_some() {
            return Err(IndustriesError::InvalidTransition(
                "visit already finished".into(),
            ));
        }
        if self.tasks.iter().any(|t| !t.done) {
            return Err(IndustriesError::Validation(
                "cannot finish a visit with open tasks".into(),
            ));
        }
        self.finished_at = Some(now());
        Ok(())
    }

    /// Execution score: fraction of tasks done in [0, 1].
    pub fn execution_score(&self) -> f64 {
        if self.tasks.is_empty() {
            return 0.0;
        }
        let done = self.tasks.iter().filter(|t| t.done).count();
        done as f64 / self.tasks.len() as f64
    }
}

// ---------------------------------------------------------------------------
// Tests — deterministic, on the real public API.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4698_tests {
    use super::*;

    /// Row 168: patient 360 aggregates plans, flags overdue tasks and reports
    /// overall progress.
    #[test]
    fn bl4698_patient_360_aggregates_care_plans_and_flags_overdue_tasks() {
        let patient = Patient {
            id: Uuid::new_v4(),
            name: "A. Patient".into(),
            birth_date: NaiveDate::from_ymd_opt(1980, 5, 1).unwrap(),
            allergies: vec!["penicillin".into()],
            conditions: vec!["hypertension".into()],
            medications: vec![],
        };
        let mut plan = CarePlan::new(patient.id, "Blood pressure below 130/80").unwrap();
        let early = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let late = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let t1 = plan.add_task("Weekly BP reading", early).unwrap();
        let t2 = plan.add_task("Cardiology follow-up", late).unwrap();
        plan.complete_task(t1).unwrap();
        assert!((plan.progress() - 0.5).abs() < f64::EPSILON);
        // Completing an unknown task errors.
        assert!(plan.complete_task(Uuid::nil()).is_err());

        let p360 = patient_360(
            patient,
            vec![plan],
            NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
        );
        assert_eq!(p360.overdue_tasks, vec![t2]);
        assert!((p360.overall_progress - 0.5).abs() < f64::EPSILON);
        assert_eq!(p360.patient.allergies, vec!["penicillin"]);
    }

    /// Row 168: care plan validation — empty goals and descriptions rejected.
    #[test]
    fn bl4698_care_plan_rejects_empty_inputs() {
        assert!(CarePlan::new(Uuid::new_v4(), "   ").is_err());
        let mut plan = CarePlan::new(Uuid::new_v4(), "valid goal").unwrap();
        assert!(plan
            .add_task("  ", NaiveDate::from_ymd_opt(2027, 1, 1).unwrap())
            .is_err());
    }

    /// Row 174: the student lifecycle enforces its transitions and the
    /// graduation credit rule.
    #[test]
    fn bl4698_student_lifecycle_transitions_and_graduation_credits() {
        let mut s = Student::new("B. Student", "Computer Science").unwrap();
        assert_eq!(s.status, StudentStatus::Applicant);
        // Skipping states is rejected.
        assert!(s.enrol().is_err());
        s.admit().unwrap();
        s.enrol().unwrap();
        s.record_credits(100).unwrap();
        assert!(s.graduate().is_err()); // not enough credits
        s.record_credits(20).unwrap();
        s.graduate().unwrap();
        assert_eq!(s.status, StudentStatus::Graduated);
        // A withdrawn student never accrues credits.
        let mut w = Student::new("W. Student", "Law").unwrap();
        w.withdraw();
        assert!(w.record_credits(10).is_err());
        assert!(Student::new("", "X").is_err());
    }

    /// Row 176: government case management — open, close, no double close.
    #[test]
    fn bl4698_gov_case_open_close_and_no_double_close() {
        let mut c = GovCase::open("Missed bin collection", "Sanitation").unwrap();
        assert!(c.closed_at.is_none());
        c.close("Route corrected; collection rescheduled").unwrap();
        assert!(c.closed_at.is_some());
        assert_eq!(
            c.resolution.as_deref(),
            Some("Route corrected; collection rescheduled")
        );
        assert!(c.close("again").is_err());
        assert!(GovCase::open("  ", "Agency").is_err());
    }

    /// Row 176: permit lifecycle — transitions enforced, fee required before
    /// issuance.
    #[test]
    fn bl4698_permit_lifecycle_requires_review_and_paid_fee() {
        let mut p = Permit::submit("Building", "Acme Construction", Decimal::new(250, 0)).unwrap();
        assert_eq!(p.status, PermitStatus::Submitted);
        // Submitted -> Approved directly is invalid.
        assert!(p.transition(PermitStatus::Approved, None).is_err());
        p.transition(PermitStatus::UnderReview, Some("plans received"))
            .unwrap();
        assert_eq!(p.reviewer_note.as_deref(), Some("plans received"));
        p.transition(PermitStatus::Approved, None).unwrap();
        // Issued without payment is rejected.
        assert!(p.transition(PermitStatus::Issued, None).is_err());
        p.pay_fee(Decimal::new(250, 0)).unwrap();
        p.transition(PermitStatus::Issued, None).unwrap();
        assert_eq!(p.status, PermitStatus::Issued);
        // Rejection path and underpayment.
        let mut q = Permit::submit("Signage", "Shop Co", Decimal::new(50, 0)).unwrap();
        q.transition(PermitStatus::UnderReview, None).unwrap();
        q.transition(PermitStatus::Rejected, Some("non-compliant"))
            .unwrap();
        assert!(q.transition(PermitStatus::Issued, None).is_err());
        let mut r = Permit::submit("Events", "Org", Decimal::new(100, 0)).unwrap();
        r.transition(PermitStatus::UnderReview, None).unwrap();
        r.transition(PermitStatus::Approved, None).unwrap();
        assert!(r.pay_fee(Decimal::new(10, 0)).is_err());
        assert!(Permit::submit("X", "Y", Decimal::new(-5, 0)).is_err());
    }

    /// Row 170: retail-execution visits — task completion gates finishing,
    /// score tracks execution.
    #[test]
    fn bl4698_store_visit_retail_execution_lifecycle_and_score() {
        let kinds = [
            VisitTaskKind::StockCheck,
            VisitTaskKind::PlanogramAudit,
            VisitTaskKind::PromotionCheck,
        ];
        let mut v = StoreVisit::plan("STORE-42", "C. Rep", &kinds).unwrap();
        // Completing before start is invalid.
        assert!(v.complete_task(0, None).is_err());
        v.start().unwrap();
        assert!(v.start().is_err()); // no double start
        v.complete_task(0, Some("2 facings low")).unwrap();
        v.complete_task(1, None).unwrap();
        assert!((v.execution_score() - 2.0 / 3.0).abs() < 1e-9);
        // Cannot finish with open tasks.
        assert!(v.finish().is_err());
        v.complete_task(2, None).unwrap();
        v.finish().unwrap();
        assert!(v.finished_at.is_some());
        assert!((v.execution_score() - 1.0).abs() < f64::EPSILON);
        assert_eq!(v.tasks[0].note.as_deref(), Some("2 facings low"));
        // Planning validation.
        assert!(StoreVisit::plan("S", "R", &[]).is_err());
        assert!(StoreVisit::plan(" ", "R", &[VisitTaskKind::StockCheck]).is_err());
    }
}
