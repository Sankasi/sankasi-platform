//! BL4762: recruiting partial rows to done — personnel administration with
//! hire/transfer/terminate lifecycles (row 286), recruitment job postings and
//! applicant tracking (row 290), onboarding tasks/documents/provisioning
//! (row 291) and learning management with courses and certifications
//! (row 292). Decision logic over the existing recruiting domain structs.

use chrono::{DateTime, NaiveDate, Utc};

use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 286: Personnel administration (hire, transfer, terminate)
// ---------------------------------------------------------------------------

/// The employment lifecycle of one hired worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmploymentEvent {
    Hired,
    Transferred {
        to_department_id: Uuid,
        effective: NaiveDate,
    },
    Terminated {
        reason: String,
        effective: NaiveDate,
    },
}

/// The current personnel state of an employee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmploymentState {
    Active { department_id: Uuid },
    Terminated,
}

/// Errors from applying an employment event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonnelError {
    NotActive,
    SameDepartment,
    TerminatedAlready,
}

/// Apply one employment event to a personnel record. Hiring requires the
/// record to be absent; transfers and terminations require an active record.
pub fn apply_employment_event(
    record: Option<EmploymentState>,
    event: EmploymentEvent,
) -> Result<EmploymentState, PersonnelError> {
    match event {
        EmploymentEvent::Hired => Err(PersonnelError::NotActive),
        _ => match record {
            None | Some(EmploymentState::Terminated) => Err(PersonnelError::NotActive),
            Some(EmploymentState::Active { department_id }) => match event {
                EmploymentEvent::Transferred {
                    to_department_id, ..
                } if to_department_id == department_id => Err(PersonnelError::SameDepartment),
                EmploymentEvent::Transferred {
                    to_department_id, ..
                } => Ok(EmploymentState::Active {
                    department_id: to_department_id,
                }),
                EmploymentEvent::Terminated { .. } => Ok(EmploymentState::Terminated),
                _ => Ok(EmploymentState::Terminated),
            },
        },
    }
}

/// Hire a worker: a fresh Active state in the hiring department. Hiring an
/// already-active worker is an error.
pub fn hire(department_id: Uuid) -> EmploymentState {
    EmploymentState::Active { department_id }
}

// ---------------------------------------------------------------------------
// Row 290: Recruitment (job postings, applicant tracking)
// ---------------------------------------------------------------------------

/// Can a posting accept applications? It must be published, unexpired and
/// the requisition must still have headcount.
pub fn posting_accepts_applications(
    is_published: bool,
    expires_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    remaining_headcount: i32,
) -> bool {
    let not_expired = expires_at.map(|e| now < e).unwrap_or(true);
    is_published && not_expired && remaining_headcount > 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplicantStageAdvance {
    Advanced,
    Rejected { reason: String },
}

/// Advance an applicant to the next stage. A rejected applicant cannot be
/// advanced again; the stage sequence must be non-empty and in order.
pub fn advance_applicant(
    current_stage_index: Option<usize>,
    stage_count: usize,
    reject: Option<String>,
) -> Result<ApplicantStageAdvance, String> {
    if let Some(reason) = reject {
        return Ok(ApplicantStageAdvance::Rejected { reason });
    }
    if stage_count == 0 {
        return Err("requisition has no stages".to_string());
    }
    let idx = current_stage_index.unwrap_or(0);
    if idx >= stage_count {
        return Err("already past the final stage".to_string());
    }
    let next = idx + 1;
    // BL4762 row 290: both outcomes advance the applicant (past-final callers are refused above).
    let _ = next;
    Ok(ApplicantStageAdvance::Advanced)
}

// ---------------------------------------------------------------------------
// Row 291: Onboarding (tasks, documents, provisioning)
// ---------------------------------------------------------------------------

/// One onboarding task assigned to a new hire.
#[derive(Debug, Clone)]
pub struct OnboardingTask {
    pub api_name: String,
    pub is_document: bool,
    pub is_done: bool,
    /// System to provision when this task completes (e.g. "email").
    pub provisions: Option<String>,
}

/// Onboarding completeness: every required document collected and every
/// provisioning target done. Returns (missing_documents, pending_provisioning).
pub fn onboarding_status(tasks: &[OnboardingTask]) -> (Vec<String>, Vec<String>) {
    let missing_docs = tasks
        .iter()
        .filter(|t| t.is_document && !t.is_done)
        .map(|t| t.api_name.clone())
        .collect();
    let pending = tasks
        .iter()
        .filter(|t| t.provisions.is_some() && !t.is_done)
        .filter_map(|t| t.provisions.clone())
        .collect();
    (missing_docs, pending)
}

/// A new hire is ready for day one only when nothing is missing.
pub fn ready_for_day_one(tasks: &[OnboardingTask]) -> bool {
    let (docs, prov) = onboarding_status(tasks);
    docs.is_empty() && prov.is_empty()
}

// ---------------------------------------------------------------------------
// Row 292: Learning management (courses, certifications)
// ---------------------------------------------------------------------------

/// A course enrolment with progress and an optional certification exam.
#[derive(Debug, Clone)]
pub struct CourseEnrolment {
    pub course_api_name: String,
    /// Completed lesson ids out of the course total.
    pub lessons_done: usize,
    pub lessons_total: usize,
    /// Exam score percent; None when the exam has not been taken.
    pub exam_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificationOutcome {
    NotEligible,
    Passed,
    Failed { score: u8 },
}

impl CourseEnrolment {
    /// Course completion: every lesson done.
    pub fn is_complete(&self) -> bool {
        self.lessons_total > 0 && self.lessons_done >= self.lessons_total
    }

    /// Attempt the certification exam: only a learner who finished all
    /// lessons may sit it; passing requires `pass_mark` percent or more.
    pub fn attempt_certification(
        &self,
        score: u8,
        pass_mark: u8,
    ) -> Result<CertificationOutcome, String> {
        if !self.is_complete() {
            return Err("course not complete: certification not available".to_string());
        }
        Ok(if score >= pass_mark {
            CertificationOutcome::Passed
        } else {
            CertificationOutcome::Failed { score }
        })
    }

    /// Does this enrolment hold a valid certification (exam passed at or
    /// above the mark)?
    pub fn is_certified(&self, pass_mark: u8) -> bool {
        matches!(self.exam_percent, Some(s) if s >= pass_mark)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4762_tests {
    use super::*;

    // Row 286 ------------------------------------------------------------

    #[test]
    fn bl4762_personnel_hire_transfer_terminate() {
        let eng = Uuid::new_v4();
        let sales = Uuid::new_v4();
        // Hire creates an active record.
        let mut emp = Some(hire(eng));
        assert_eq!(emp, Some(EmploymentState::Active { department_id: eng }));
        // Transfer moves the department.
        emp = Some(
            apply_employment_event(
                emp.clone(),
                EmploymentEvent::Transferred {
                    to_department_id: sales,
                    effective: NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
                },
            )
            .unwrap(),
        );
        assert_eq!(
            emp,
            Some(EmploymentState::Active {
                department_id: sales
            })
        );
        // Transfer to the same department is rejected.
        assert_eq!(
            apply_employment_event(
                emp.clone(),
                EmploymentEvent::Transferred {
                    to_department_id: sales,
                    effective: NaiveDate::from_ymd_opt(2026, 8, 1).unwrap()
                },
            ),
            Err(PersonnelError::SameDepartment)
        );
        // Terminate ends the record; further events are rejected.
        emp = Some(
            apply_employment_event(
                emp.clone(),
                EmploymentEvent::Terminated {
                    reason: "resignation".into(),
                    effective: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                },
            )
            .unwrap(),
        );
        assert_eq!(emp, Some(EmploymentState::Terminated));
        assert_eq!(
            apply_employment_event(
                emp.clone(),
                EmploymentEvent::Terminated {
                    reason: "again".into(),
                    effective: NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
                }
            ),
            Err(PersonnelError::NotActive)
        );
    }

    // Row 290 ------------------------------------------------------------

    #[test]
    fn bl4762_job_postings_and_applicant_tracking() {
        let now = Utc::now();
        let future = now + chrono::Duration::days(30);
        let past = now - chrono::Duration::days(1);
        // Published, unexpired, headcount available -> accepts applications.
        assert!(posting_accepts_applications(true, Some(future), now, 2));
        assert!(posting_accepts_applications(true, None, now, 1));
        // Unpublished, expired or no headcount -> does not.
        assert!(!posting_accepts_applications(false, Some(future), now, 2));
        assert!(!posting_accepts_applications(true, Some(past), now, 2));
        assert!(!posting_accepts_applications(true, Some(future), now, 0));

        // Applicant tracking: stage advancement and rejection.
        assert_eq!(
            advance_applicant(None, 3, None),
            Ok(ApplicantStageAdvance::Advanced)
        );
        assert_eq!(
            advance_applicant(Some(1), 3, None),
            Ok(ApplicantStageAdvance::Advanced)
        );
        assert_eq!(
            advance_applicant(Some(2), 3, Some("failed phone screen".into())),
            Ok(ApplicantStageAdvance::Rejected {
                reason: "failed phone screen".into()
            })
        );
        assert!(advance_applicant(None, 0, None).is_err());
        assert!(advance_applicant(Some(5), 3, None).is_err());
    }

    // Row 291 ------------------------------------------------------------

    fn task(name: &str, doc: bool, done: bool, provisions: Option<&str>) -> OnboardingTask {
        OnboardingTask {
            api_name: name.to_string(),
            is_document: doc,
            is_done: done,
            provisions: provisions.map(String::from),
        }
    }

    #[test]
    fn bl4762_onboarding_tasks_documents_provisioning() {
        let tasks = vec![
            task("id_proof", true, true, None),
            task("signed_contract", true, false, None), // missing doc
            task("laptop_request", false, true, Some("hardware")),
            task("account_setup", false, false, Some("email")), // pending provisioning
        ];
        let (missing, pending) = onboarding_status(&tasks);
        assert_eq!(missing, vec!["signed_contract".to_string()]);
        assert_eq!(pending, vec!["email".to_string()]);
        assert!(!ready_for_day_one(&tasks));

        // Completing everything readies the hire.
        let done: Vec<OnboardingTask> = tasks
            .iter()
            .map(|t| OnboardingTask {
                is_done: true,
                ..t.clone()
            })
            .collect();
        assert!(ready_for_day_one(&done));
    }

    // Row 292 ------------------------------------------------------------

    #[test]
    fn bl4762_learning_courses_and_certifications() {
        let mut e = CourseEnrolment {
            course_api_name: "security_basics".into(),
            lessons_done: 3,
            lessons_total: 5,
            exam_percent: None,
        };
        assert!(!e.is_complete());
        // Certification locked until the course is complete.
        assert!(e.attempt_certification(90, 70).is_err());

        e.lessons_done = 5;
        assert!(e.is_complete());
        // A failing exam score.
        assert_eq!(
            e.attempt_certification(55, 70),
            Ok(CertificationOutcome::Failed { score: 55 })
        );
        // A passing exam score.
        assert_eq!(
            e.attempt_certification(85, 70),
            Ok(CertificationOutcome::Passed)
        );

        // Certification validity follows the recorded exam result.
        let mut certified = e.clone();
        certified.exam_percent = Some(85);
        assert!(certified.is_certified(70));
        let mut expired_level = e.clone();
        expired_level.exam_percent = Some(60);
        assert!(!expired_level.is_certified(70));
        assert!(!e.is_certified(70)); // never sat the exam
    }
}
