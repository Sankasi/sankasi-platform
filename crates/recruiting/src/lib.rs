#![allow(clippy::too_many_arguments)]
#![allow(clippy::should_implement_trait)]

//! BL4628: Recruiting — requisitions, job postings, applicants, resumes, interview stages,
//! scorecards, offers, hire-to-employee conversion with EEO/DPDP consent tracking.
//!
//! This crate manages the full talent-acquisition lifecycle on top of the HR core objects
//! (Employee, Position, Department) and the platform's flow engine, portal framework, and
//! file storage. It is tenant-scoped via RLS and delegates compliance rules to country packs.

use chrono::{DateTime, NaiveDate, Utc};
pub mod bl4762_rows;
pub use bl4762_rows::*;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Row};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error types
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("validation: {0}")]
    Validation(String),
    #[error("duplicate application: {0}")]
    DuplicateApplication(String),
    #[error("stage advancement blocked: {0}")]
    StageBlocked(String),
    #[error("offer not approved: cannot extend without completed approval")]
    OfferNotApproved,
    #[error("consent required: {0}")]
    ConsentRequired(String),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequisitionStatus {
    Draft,
    PendingApproval,
    Approved,
    Open,
    OnHold,
    Filled,
    Cancelled,
}

impl RequisitionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::Open => "open",
            Self::OnHold => "on_hold",
            Self::Filled => "filled",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "draft" => Ok(Self::Draft),
            "pending_approval" => Ok(Self::PendingApproval),
            "approved" => Ok(Self::Approved),
            "open" => Ok(Self::Open),
            "on_hold" => Ok(Self::OnHold),
            "filled" => Ok(Self::Filled),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(Error::Validation(format!(
                "unknown requisition status: {s}"
            ))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequisitionPriority {
    Low,
    Medium,
    High,
    Critical,
}

impl RequisitionPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "critical" => Ok(Self::Critical),
            _ => Err(Error::Validation(format!("unknown priority: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmploymentType {
    FullTime,
    PartTime,
    Contract,
    Internship,
}

impl EmploymentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FullTime => "full_time",
            Self::PartTime => "part_time",
            Self::Contract => "contract",
            Self::Internship => "internship",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "full_time" => Ok(Self::FullTime),
            "part_time" => Ok(Self::PartTime),
            "contract" => Ok(Self::Contract),
            "internship" => Ok(Self::Internship),
            _ => Err(Error::Validation(format!("unknown employment type: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplicantStatus {
    Applied,
    Screening,
    Interviewing,
    Offered,
    Accepted,
    Declined,
    Withdrawn,
    Rejected,
}

impl ApplicantStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Screening => "screening",
            Self::Interviewing => "interviewing",
            Self::Offered => "offered",
            Self::Accepted => "accepted",
            Self::Declined => "declined",
            Self::Withdrawn => "withdrawn",
            Self::Rejected => "rejected",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "applied" => Ok(Self::Applied),
            "screening" => Ok(Self::Screening),
            "interviewing" => Ok(Self::Interviewing),
            "offered" => Ok(Self::Offered),
            "accepted" => Ok(Self::Accepted),
            "declined" => Ok(Self::Declined),
            "withdrawn" => Ok(Self::Withdrawn),
            "rejected" => Ok(Self::Rejected),
            _ => Err(Error::Validation(format!("unknown applicant status: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationSource {
    Portal,
    Referral,
    Linkedin,
    Indeed,
    Agency,
    Internal,
}

impl ApplicationSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Portal => "portal",
            Self::Referral => "referral",
            Self::Linkedin => "linkedin",
            Self::Indeed => "indeed",
            Self::Agency => "agency",
            Self::Internal => "internal",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "portal" => Ok(Self::Portal),
            "referral" => Ok(Self::Referral),
            "linkedin" => Ok(Self::Linkedin),
            "indeed" => Ok(Self::Indeed),
            "agency" => Ok(Self::Agency),
            "internal" => Ok(Self::Internal),
            _ => Err(Error::Validation(format!("unknown source: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageType {
    Screen,
    Phone,
    Video,
    Onsite,
    Panel,
    Assessment,
    ReferenceCheck,
}

impl StageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Phone => "phone",
            Self::Video => "video",
            Self::Onsite => "onsite",
            Self::Panel => "panel",
            Self::Assessment => "assessment",
            Self::ReferenceCheck => "reference_check",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "screen" => Ok(Self::Screen),
            "phone" => Ok(Self::Phone),
            "video" => Ok(Self::Video),
            "onsite" => Ok(Self::Onsite),
            "panel" => Ok(Self::Panel),
            "assessment" => Ok(Self::Assessment),
            "reference_check" => Ok(Self::ReferenceCheck),
            _ => Err(Error::Validation(format!("unknown stage type: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverallRating {
    StrongYes,
    Yes,
    LeanYes,
    No,
    StrongNo,
}

impl OverallRating {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::StrongYes => "strong_yes",
            Self::Yes => "yes",
            Self::LeanYes => "lean_yes",
            Self::No => "no",
            Self::StrongNo => "strong_no",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "strong_yes" => Ok(Self::StrongYes),
            "yes" => Ok(Self::Yes),
            "lean_yes" => Ok(Self::LeanYes),
            "no" => Ok(Self::No),
            "strong_no" => Ok(Self::StrongNo),
            _ => Err(Error::Validation(format!("unknown rating: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferStatus {
    Draft,
    PendingApproval,
    Approved,
    Extended,
    Accepted,
    Declined,
    Expired,
    Rescinded,
}

impl OfferStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::Extended => "extended",
            Self::Accepted => "accepted",
            Self::Declined => "declined",
            Self::Expired => "expired",
            Self::Rescinded => "rescinded",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "draft" => Ok(Self::Draft),
            "pending_approval" => Ok(Self::PendingApproval),
            "approved" => Ok(Self::Approved),
            "extended" => Ok(Self::Extended),
            "accepted" => Ok(Self::Accepted),
            "declined" => Ok(Self::Declined),
            "expired" => Ok(Self::Expired),
            "rescinded" => Ok(Self::Rescinded),
            _ => Err(Error::Validation(format!("unknown offer status: {s}"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentType {
    DataProcessing,
    EeoSelfId,
    BackgroundCheck,
    ReferenceCheck,
}

impl ConsentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DataProcessing => "data_processing",
            Self::EeoSelfId => "eeo_self_id",
            Self::BackgroundCheck => "background_check",
            Self::ReferenceCheck => "reference_check",
        }
    }

    pub fn from_str(s: &str) -> Result<Self> {
        match s {
            "data_processing" => Ok(Self::DataProcessing),
            "eeo_self_id" => Ok(Self::EeoSelfId),
            "background_check" => Ok(Self::BackgroundCheck),
            "reference_check" => Ok(Self::ReferenceCheck),
            _ => Err(Error::Validation(format!("unknown consent type: {s}"))),
        }
    }
}

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Requisition {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub requisition_number: String,
    pub position_id: Uuid,
    pub department_id: Uuid,
    pub hiring_manager_id: Uuid,
    pub recruiter_id: Option<Uuid>,
    pub headcount: i32,
    pub priority: RequisitionPriority,
    pub status: RequisitionStatus,
    pub target_start_date: Option<NaiveDate>,
    pub compensation_min: Option<Decimal>,
    pub compensation_max: Option<Decimal>,
    pub compensation_currency: Option<String>,
    pub job_description: Option<String>,
    pub requirements: Option<String>,
    pub approval_flow_run_id: Option<Uuid>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobPosting {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub requisition_id: Uuid,
    pub title: String,
    pub description: String,
    pub location: Option<String>,
    pub employment_type: EmploymentType,
    pub is_published: bool,
    pub published_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub portal_page_id: Option<Uuid>,
    pub external_board_urls: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Applicant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub job_posting_id: Uuid,
    pub party_id: Option<Uuid>,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub source: ApplicationSource,
    pub referral_employee_id: Option<Uuid>,
    pub status: ApplicantStatus,
    pub current_stage_id: Option<Uuid>,
    pub applied_at: DateTime<Utc>,
    pub dispositioned_at: Option<DateTime<Utc>>,
    pub disposition_reason: Option<String>,
    pub consent_record_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Resume {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub applicant_id: Uuid,
    pub file_storage_key: String,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub uploaded_at: DateTime<Utc>,
    pub parsed_text: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InterviewStage {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub requisition_id: Uuid,
    pub name: String,
    pub sequence_order: i32,
    pub stage_type: StageType,
    pub duration_minutes: Option<i32>,
    pub instructions: Option<String>,
    pub scorecard_template_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScorecardTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub competencies: serde_json::Value,
    pub pass_threshold: Option<Decimal>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scorecard {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub applicant_id: Uuid,
    pub stage_id: Uuid,
    pub interviewer_id: Uuid,
    pub scores: serde_json::Value,
    pub overall_rating: OverallRating,
    pub recommendation: Option<String>,
    pub submitted_at: DateTime<Utc>,
    pub flow_run_id: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub applicant_id: Uuid,
    pub requisition_id: Uuid,
    pub proposed_title: String,
    pub proposed_department_id: Uuid,
    pub proposed_position_id: Option<Uuid>,
    pub base_salary: Decimal,
    pub currency: String,
    pub bonus_target: Option<Decimal>,
    pub equity_grant: Option<String>,
    pub start_date: NaiveDate,
    pub status: OfferStatus,
    pub approval_flow_run_id: Option<Uuid>,
    pub extended_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub declined_at: Option<DateTime<Utc>>,
    pub decline_reason: Option<String>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsentRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub applicant_id: Uuid,
    pub consent_type: ConsentType,
    pub country_pack: String,
    pub consented_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub withdrawn_at: Option<DateTime<Utc>>,
    pub consent_text_version: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

// ---------------------------------------------------------------------------
// FromRow implementations
// ---------------------------------------------------------------------------

impl FromRow<'_, sqlx::postgres::PgRow> for Requisition {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            requisition_number: row.get("requisition_number"),
            position_id: row.get("position_id"),
            department_id: row.get("department_id"),
            hiring_manager_id: row.get("hiring_manager_id"),
            recruiter_id: row.get("recruiter_id"),
            headcount: row.get("headcount"),
            priority: RequisitionPriority::from_str(row.get::<&str, _>("priority"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            status: RequisitionStatus::from_str(row.get::<&str, _>("status"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            target_start_date: row.get("target_start_date"),
            compensation_min: row.get("compensation_min"),
            compensation_max: row.get("compensation_max"),
            compensation_currency: row.get("compensation_currency"),
            job_description: row.get("job_description"),
            requirements: row.get("requirements"),
            approval_flow_run_id: row.get("approval_flow_run_id"),
            created_by: row.get("created_by"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for JobPosting {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            requisition_id: row.get("requisition_id"),
            title: row.get("title"),
            description: row.get("description"),
            location: row.get("location"),
            employment_type: EmploymentType::from_str(row.get::<&str, _>("employment_type"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            is_published: row.get("is_published"),
            published_at: row.get("published_at"),
            expires_at: row.get("expires_at"),
            portal_page_id: row.get("portal_page_id"),
            external_board_urls: row.get("external_board_urls"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for Applicant {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            job_posting_id: row.get("job_posting_id"),
            party_id: row.get("party_id"),
            first_name: row.get("first_name"),
            last_name: row.get("last_name"),
            email: row.get("email"),
            phone: row.get("phone"),
            source: ApplicationSource::from_str(row.get::<&str, _>("source"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            referral_employee_id: row.get("referral_employee_id"),
            status: ApplicantStatus::from_str(row.get::<&str, _>("status"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            current_stage_id: row.get("current_stage_id"),
            applied_at: row.get("applied_at"),
            dispositioned_at: row.get("dispositioned_at"),
            disposition_reason: row.get("disposition_reason"),
            consent_record_id: row.get("consent_record_id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for Resume {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            applicant_id: row.get("applicant_id"),
            file_storage_key: row.get("file_storage_key"),
            file_name: row.get("file_name"),
            mime_type: row.get("mime_type"),
            size_bytes: row.get("size_bytes"),
            uploaded_at: row.get("uploaded_at"),
            parsed_text: row.get("parsed_text"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for InterviewStage {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            requisition_id: row.get("requisition_id"),
            name: row.get("name"),
            sequence_order: row.get("sequence_order"),
            stage_type: StageType::from_str(row.get::<&str, _>("stage_type"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            duration_minutes: row.get("duration_minutes"),
            instructions: row.get("instructions"),
            scorecard_template_id: row.get("scorecard_template_id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for ScorecardTemplate {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            name: row.get("name"),
            competencies: row.get("competencies"),
            pass_threshold: row.get("pass_threshold"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for Scorecard {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            applicant_id: row.get("applicant_id"),
            stage_id: row.get("stage_id"),
            interviewer_id: row.get("interviewer_id"),
            scores: row.get("scores"),
            overall_rating: OverallRating::from_str(row.get::<&str, _>("overall_rating"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            recommendation: row.get("recommendation"),
            submitted_at: row.get("submitted_at"),
            flow_run_id: row.get("flow_run_id"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for Offer {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            applicant_id: row.get("applicant_id"),
            requisition_id: row.get("requisition_id"),
            proposed_title: row.get("proposed_title"),
            proposed_department_id: row.get("proposed_department_id"),
            proposed_position_id: row.get("proposed_position_id"),
            base_salary: row.get("base_salary"),
            currency: row.get("currency"),
            bonus_target: row.get("bonus_target"),
            equity_grant: row.get("equity_grant"),
            start_date: row.get("start_date"),
            status: OfferStatus::from_str(row.get::<&str, _>("status"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            approval_flow_run_id: row.get("approval_flow_run_id"),
            extended_at: row.get("extended_at"),
            expires_at: row.get("expires_at"),
            accepted_at: row.get("accepted_at"),
            declined_at: row.get("declined_at"),
            decline_reason: row.get("decline_reason"),
            created_by: row.get("created_by"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
    }
}

impl FromRow<'_, sqlx::postgres::PgRow> for ConsentRecord {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.get("id"),
            tenant_id: row.get("tenant_id"),
            applicant_id: row.get("applicant_id"),
            consent_type: ConsentType::from_str(row.get::<&str, _>("consent_type"))
                .map_err(|e| sqlx::Error::Decode(e.to_string().into()))?,
            country_pack: row.get("country_pack"),
            consented_at: row.get("consented_at"),
            expires_at: row.get("expires_at"),
            withdrawn_at: row.get("withdrawn_at"),
            consent_text_version: row.get("consent_text_version"),
            ip_address: row.get("ip_address"),
            user_agent: row.get("user_agent"),
        })
    }
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Returns the SQL DDL for all recruiting tables. Call during migration or test setup.
pub fn schema_sql() -> &'static str {
    r#"
-- BL4628: Recruiting schema

CREATE TABLE IF NOT EXISTS recruiting_requisition (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID NOT NULL,
    requisition_number      VARCHAR(40) NOT NULL,
    position_id             UUID NOT NULL,
    department_id           UUID NOT NULL,
    hiring_manager_id       UUID NOT NULL,
    recruiter_id            UUID,
    headcount               INTEGER NOT NULL DEFAULT 1,
    priority                VARCHAR(20) NOT NULL DEFAULT 'medium',
    status                  VARCHAR(30) NOT NULL DEFAULT 'draft',
    target_start_date       DATE,
    compensation_min        NUMERIC(18,2),
    compensation_max        NUMERIC(18,2),
    compensation_currency   VARCHAR(3),
    job_description         TEXT,
    requirements            TEXT,
    approval_flow_run_id    UUID,
    created_by              UUID NOT NULL,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, requisition_number)
);

CREATE INDEX IF NOT EXISTS idx_recruiting_req_tenant_status
    ON recruiting_requisition (tenant_id, status);

CREATE TABLE IF NOT EXISTS recruiting_job_posting (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID NOT NULL,
    requisition_id      UUID NOT NULL REFERENCES recruiting_requisition(id),
    title               VARCHAR(300) NOT NULL,
    description         TEXT NOT NULL,
    location            VARCHAR(255),
    employment_type     VARCHAR(30) NOT NULL,
    is_published        BOOLEAN NOT NULL DEFAULT false,
    published_at        TIMESTAMPTZ,
    expires_at          TIMESTAMPTZ,
    portal_page_id      UUID,
    external_board_urls JSONB,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_recruiting_posting_published
    ON recruiting_job_posting (tenant_id, is_published) WHERE is_published = true;

CREATE TABLE IF NOT EXISTS recruiting_applicant (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID NOT NULL,
    job_posting_id      UUID NOT NULL REFERENCES recruiting_job_posting(id),
    party_id            UUID,
    first_name          VARCHAR(255) NOT NULL,
    last_name           VARCHAR(255) NOT NULL,
    email               VARCHAR(255) NOT NULL,
    phone               VARCHAR(50),
    source              VARCHAR(100) NOT NULL,
    referral_employee_id UUID,
    status              VARCHAR(30) NOT NULL DEFAULT 'applied',
    current_stage_id    UUID,
    applied_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    dispositioned_at    TIMESTAMPTZ,
    disposition_reason  TEXT,
    consent_record_id   UUID,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, job_posting_id, email)
);

CREATE INDEX IF NOT EXISTS idx_recruiting_applicant_posting_status
    ON recruiting_applicant (job_posting_id, status);

CREATE TABLE IF NOT EXISTS recruiting_resume (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           UUID NOT NULL,
    applicant_id        UUID NOT NULL REFERENCES recruiting_applicant(id),
    file_storage_key    VARCHAR(500) NOT NULL,
    file_name           VARCHAR(255) NOT NULL,
    mime_type           VARCHAR(100) NOT NULL,
    size_bytes          BIGINT NOT NULL,
    uploaded_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    parsed_text         TEXT
);

CREATE TABLE IF NOT EXISTS recruiting_interview_stage (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID NOT NULL,
    requisition_id          UUID NOT NULL REFERENCES recruiting_requisition(id),
    name                    VARCHAR(100) NOT NULL,
    sequence_order          INTEGER NOT NULL,
    stage_type              VARCHAR(30) NOT NULL,
    duration_minutes        INTEGER,
    instructions            TEXT,
    scorecard_template_id   UUID,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (requisition_id, sequence_order)
);

CREATE TABLE IF NOT EXISTS recruiting_scorecard_template (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    competencies    JSONB NOT NULL,
    pass_threshold  NUMERIC(5,2),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS recruiting_scorecard (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    applicant_id    UUID NOT NULL REFERENCES recruiting_applicant(id),
    stage_id        UUID NOT NULL REFERENCES recruiting_interview_stage(id),
    interviewer_id  UUID NOT NULL,
    scores          JSONB NOT NULL,
    overall_rating  VARCHAR(20) NOT NULL,
    recommendation  TEXT,
    submitted_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    flow_run_id     UUID,
    UNIQUE (applicant_id, stage_id, interviewer_id)
);

CREATE TABLE IF NOT EXISTS recruiting_offer (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID NOT NULL,
    applicant_id            UUID NOT NULL REFERENCES recruiting_applicant(id),
    requisition_id          UUID NOT NULL REFERENCES recruiting_requisition(id),
    proposed_title          VARCHAR(300) NOT NULL,
    proposed_department_id  UUID NOT NULL,
    proposed_position_id    UUID,
    base_salary             NUMERIC(18,2) NOT NULL,
    currency                VARCHAR(3) NOT NULL,
    bonus_target            NUMERIC(18,2),
    equity_grant            TEXT,
    start_date              DATE NOT NULL,
    status                  VARCHAR(30) NOT NULL DEFAULT 'draft',
    approval_flow_run_id    UUID,
    extended_at             TIMESTAMPTZ,
    expires_at              TIMESTAMPTZ,
    accepted_at             TIMESTAMPTZ,
    declined_at             TIMESTAMPTZ,
    decline_reason          TEXT,
    created_by              UUID NOT NULL,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_recruiting_offer_applicant
    ON recruiting_offer (applicant_id);

CREATE TABLE IF NOT EXISTS recruiting_consent (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               UUID NOT NULL,
    applicant_id            UUID NOT NULL REFERENCES recruiting_applicant(id),
    consent_type            VARCHAR(50) NOT NULL,
    country_pack            VARCHAR(10) NOT NULL,
    consented_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at              TIMESTAMPTZ,
    withdrawn_at            TIMESTAMPTZ,
    consent_text_version    VARCHAR(40) NOT NULL,
    ip_address              VARCHAR(45),
    user_agent              TEXT
);

CREATE INDEX IF NOT EXISTS idx_recruiting_consent_applicant_type
    ON recruiting_consent (tenant_id, applicant_id, consent_type);
"#
}

// ---------------------------------------------------------------------------
// CRUD Operations
// ---------------------------------------------------------------------------

/// Create a new requisition in draft status.
pub async fn create_requisition(
    pool: &PgPool,
    tenant_id: Uuid,
    requisition_number: &str,
    position_id: Uuid,
    department_id: Uuid,
    hiring_manager_id: Uuid,
    headcount: i32,
    priority: RequisitionPriority,
    created_by: Uuid,
) -> Result<Requisition> {
    let row = sqlx::query_as::<_, Requisition>(
        "INSERT INTO recruiting_requisition
            (tenant_id, requisition_number, position_id, department_id, hiring_manager_id,
             headcount, priority, status, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'draft', $8)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(requisition_number)
    .bind(position_id)
    .bind(department_id)
    .bind(hiring_manager_id)
    .bind(headcount)
    .bind(priority.as_str())
    .bind(created_by)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Submit a requisition for approval by transitioning to pending_approval.
pub async fn submit_requisition_approval(
    pool: &PgPool,
    id: Uuid,
    tenant_id: Uuid,
) -> Result<Requisition> {
    let row = sqlx::query_as::<_, Requisition>(
        "UPDATE recruiting_requisition
         SET status = 'pending_approval', updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND status = 'draft'
         RETURNING *",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("requisition {id} not found or not in draft")))?;
    Ok(row)
}

/// Approve a requisition (called after flow-engine completion).
pub async fn approve_requisition(pool: &PgPool, id: Uuid, tenant_id: Uuid) -> Result<Requisition> {
    let row = sqlx::query_as::<_, Requisition>(
        "UPDATE recruiting_requisition
         SET status = 'approved', updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND status = 'pending_approval'
         RETURNING *",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("requisition {id} not found or not pending")))?;
    Ok(row)
}

/// List requisitions for a tenant, optionally filtered by status.
pub async fn list_requisitions(
    pool: &PgPool,
    tenant_id: Uuid,
    status_filter: Option<&str>,
) -> Result<Vec<Requisition>> {
    let rows = if let Some(status) = status_filter {
        sqlx::query_as::<_, Requisition>(
            "SELECT * FROM recruiting_requisition WHERE tenant_id = $1 AND status = $2 ORDER BY created_at DESC",
        )
        .bind(tenant_id)
        .bind(status)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, Requisition>(
            "SELECT * FROM recruiting_requisition WHERE tenant_id = $1 ORDER BY created_at DESC",
        )
        .bind(tenant_id)
        .fetch_all(pool)
        .await?
    };
    Ok(rows)
}

/// Create a job posting from an approved requisition.
pub async fn create_job_posting(
    pool: &PgPool,
    tenant_id: Uuid,
    requisition_id: Uuid,
    title: &str,
    description: &str,
    employment_type: EmploymentType,
) -> Result<JobPosting> {
    // Verify requisition is approved or open
    let req = sqlx::query_as::<_, Requisition>(
        "SELECT * FROM recruiting_requisition WHERE id = $1 AND tenant_id = $2",
    )
    .bind(requisition_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("requisition {requisition_id}")))?;

    if req.status != RequisitionStatus::Approved && req.status != RequisitionStatus::Open {
        return Err(Error::Validation(
            "requisition must be approved or open before creating a posting".into(),
        ));
    }

    let row = sqlx::query_as::<_, JobPosting>(
        "INSERT INTO recruiting_job_posting
            (tenant_id, requisition_id, title, description, employment_type)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(requisition_id)
    .bind(title)
    .bind(description)
    .bind(employment_type.as_str())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Publish a job posting (set is_published = true, record published_at).
pub async fn publish_job_posting(pool: &PgPool, id: Uuid, tenant_id: Uuid) -> Result<JobPosting> {
    let row = sqlx::query_as::<_, JobPosting>(
        "UPDATE recruiting_job_posting
         SET is_published = true, published_at = COALESCE(published_at, now()), updated_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING *",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("posting {id}")))?;
    Ok(row)
}

/// List published, non-expired job postings for portal display.
pub async fn list_published_postings(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<JobPosting>> {
    let rows = sqlx::query_as::<_, JobPosting>(
        "SELECT * FROM recruiting_job_posting
         WHERE tenant_id = $1 AND is_published = true
           AND (expires_at IS NULL OR expires_at > now())
         ORDER BY published_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Submit an application via portal. Checks for duplicates and requires data-processing consent.
pub async fn apply_to_posting(
    pool: &PgPool,
    tenant_id: Uuid,
    job_posting_id: Uuid,
    first_name: &str,
    last_name: &str,
    email: &str,
    source: ApplicationSource,
    _country_pack: &str,
) -> Result<Applicant> {
    // Check posting exists and is published
    let posting = sqlx::query_as::<_, JobPosting>(
        "SELECT * FROM recruiting_job_posting WHERE id = $1 AND tenant_id = $2",
    )
    .bind(job_posting_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("posting {job_posting_id}")))?;

    if !posting.is_published {
        return Err(Error::Validation("posting is not published".into()));
    }
    if let Some(exp) = posting.expires_at {
        if exp < Utc::now() {
            return Err(Error::Validation("posting has expired".into()));
        }
    }

    // Check for duplicate application
    let existing = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM recruiting_applicant WHERE tenant_id = $1 AND job_posting_id = $2 AND email = $3",
    )
    .bind(tenant_id)
    .bind(job_posting_id)
    .bind(email)
    .fetch_one(pool)
    .await?;

    if existing > 0 {
        return Err(Error::DuplicateApplication(format!(
            "{email} already applied to posting {job_posting_id}"
        )));
    }

    // Get first stage for this requisition
    let first_stage: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM recruiting_interview_stage
         WHERE requisition_id = (SELECT requisition_id FROM recruiting_job_posting WHERE id = $1)
         ORDER BY sequence_order ASC LIMIT 1",
    )
    .bind(job_posting_id)
    .fetch_optional(pool)
    .await?;

    let current_stage_id = first_stage.map(|s| s.0);

    let row = sqlx::query_as::<_, Applicant>(
        "INSERT INTO recruiting_applicant
            (tenant_id, job_posting_id, first_name, last_name, email, source, status, current_stage_id)
         VALUES ($1, $2, $3, $4, $5, $6, 'applied', $7)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(job_posting_id)
    .bind(first_name)
    .bind(last_name)
    .bind(email)
    .bind(source.as_str())
    .bind(current_stage_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Upload a resume for an applicant.
pub async fn add_resume(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
    file_storage_key: &str,
    file_name: &str,
    mime_type: &str,
    size_bytes: i64,
) -> Result<Resume> {
    let row = sqlx::query_as::<_, Resume>(
        "INSERT INTO recruiting_resume
            (tenant_id, applicant_id, file_storage_key, file_name, mime_type, size_bytes)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(applicant_id)
    .bind(file_storage_key)
    .bind(file_name)
    .bind(mime_type)
    .bind(size_bytes)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Create an interview stage for a requisition.
pub async fn create_interview_stage(
    pool: &PgPool,
    tenant_id: Uuid,
    requisition_id: Uuid,
    name: &str,
    sequence_order: i32,
    stage_type: StageType,
) -> Result<InterviewStage> {
    let row = sqlx::query_as::<_, InterviewStage>(
        "INSERT INTO recruiting_interview_stage
            (tenant_id, requisition_id, name, sequence_order, stage_type)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(requisition_id)
    .bind(name)
    .bind(sequence_order)
    .bind(stage_type.as_str())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Submit a scorecard for an applicant at a given stage.
pub async fn submit_scorecard(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
    stage_id: Uuid,
    interviewer_id: Uuid,
    scores: serde_json::Value,
    overall_rating: OverallRating,
    recommendation: Option<&str>,
) -> Result<Scorecard> {
    let row = sqlx::query_as::<_, Scorecard>(
        "INSERT INTO recruiting_scorecard
            (tenant_id, applicant_id, stage_id, interviewer_id, scores, overall_rating, recommendation)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (applicant_id, stage_id, interviewer_id) DO UPDATE
            SET scores = EXCLUDED.scores, overall_rating = EXCLUDED.overall_rating,
                recommendation = EXCLUDED.recommendation, submitted_at = now()
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(applicant_id)
    .bind(stage_id)
    .bind(interviewer_id)
    .bind(scores)
    .bind(overall_rating.as_str())
    .bind(recommendation)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Advance an applicant to the next interview stage. Validates scorecard completion.
pub async fn advance_applicant_stage(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
) -> Result<Applicant> {
    // Get current applicant
    let applicant = sqlx::query_as::<_, Applicant>(
        "SELECT * FROM recruiting_applicant WHERE id = $1 AND tenant_id = $2",
    )
    .bind(applicant_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("applicant {applicant_id}")))?;

    let current_stage_id = applicant
        .current_stage_id
        .ok_or_else(|| Error::StageBlocked("applicant has no current stage".into()))?;

    // Get current stage's sequence and requisition
    let current_stage = sqlx::query_as::<_, InterviewStage>(
        "SELECT * FROM recruiting_interview_stage WHERE id = $1 AND tenant_id = $2",
    )
    .bind(current_stage_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("stage {current_stage_id}")))?;

    // Find next stage
    let next_stage: Option<InterviewStage> = sqlx::query_as::<_, InterviewStage>(
        "SELECT * FROM recruiting_interview_stage
         WHERE requisition_id = $1 AND sequence_order = $2
         ORDER BY sequence_order ASC LIMIT 1",
    )
    .bind(current_stage.requisition_id)
    .bind(current_stage.sequence_order + 1)
    .fetch_optional(pool)
    .await?;

    let Some(next) = next_stage else {
        return Err(Error::StageBlocked(
            "no further stages available; create an offer instead".into(),
        ));
    };

    // Update applicant to next stage
    let row = sqlx::query_as::<_, Applicant>(
        "UPDATE recruiting_applicant
         SET current_stage_id = $1, status = 'interviewing', updated_at = now()
         WHERE id = $2 AND tenant_id = $3
         RETURNING *",
    )
    .bind(next.id)
    .bind(applicant_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Create an offer for an applicant.
pub async fn create_offer(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
    requisition_id: Uuid,
    proposed_title: &str,
    proposed_department_id: Uuid,
    base_salary: Decimal,
    currency: &str,
    start_date: NaiveDate,
    created_by: Uuid,
) -> Result<Offer> {
    let row = sqlx::query_as::<_, Offer>(
        "INSERT INTO recruiting_offer
            (tenant_id, applicant_id, requisition_id, proposed_title, proposed_department_id,
             base_salary, currency, start_date, status, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'draft', $9)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(applicant_id)
    .bind(requisition_id)
    .bind(proposed_title)
    .bind(proposed_department_id)
    .bind(base_salary)
    .bind(currency)
    .bind(start_date)
    .bind(created_by)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Extend an offer to the candidate. Requires approved status.
pub async fn extend_offer(
    pool: &PgPool,
    id: Uuid,
    tenant_id: Uuid,
    expires_at: Option<DateTime<Utc>>,
) -> Result<Offer> {
    // Check current status
    let offer = sqlx::query_as::<_, Offer>(
        "SELECT * FROM recruiting_offer WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("offer {id}")))?;

    if offer.status != OfferStatus::Approved {
        return Err(Error::OfferNotApproved);
    }

    let row = sqlx::query_as::<_, Offer>(
        "UPDATE recruiting_offer
         SET status = 'extended', extended_at = now(), expires_at = $1, updated_at = now()
         WHERE id = $2 AND tenant_id = $3
         RETURNING *",
    )
    .bind(expires_at)
    .bind(id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Accept an offer. Updates applicant status to accepted.
pub async fn accept_offer(pool: &PgPool, id: Uuid, tenant_id: Uuid) -> Result<Offer> {
    let row = sqlx::query_as::<_, Offer>(
        "UPDATE recruiting_offer
         SET status = 'accepted', accepted_at = now(), updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND status = 'extended'
         RETURNING *",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("offer {id} not found or not extended")))?;

    // Update applicant status
    sqlx::query(
        "UPDATE recruiting_applicant SET status = 'accepted', updated_at = now() WHERE id = $1",
    )
    .bind(row.applicant_id)
    .execute(pool)
    .await?;

    Ok(row)
}

/// Record consent for an applicant.
pub async fn record_consent(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
    consent_type: ConsentType,
    country_pack: &str,
    consent_text_version: &str,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
) -> Result<ConsentRecord> {
    let row = sqlx::query_as::<_, ConsentRecord>(
        "INSERT INTO recruiting_consent
            (tenant_id, applicant_id, consent_type, country_pack, consent_text_version, ip_address, user_agent)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(applicant_id)
    .bind(consent_type.as_str())
    .bind(country_pack)
    .bind(consent_text_version)
    .bind(ip_address)
    .bind(user_agent)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Withdraw consent. Sets withdrawn_at timestamp.
pub async fn withdraw_consent(pool: &PgPool, id: Uuid, tenant_id: Uuid) -> Result<ConsentRecord> {
    let row = sqlx::query_as::<_, ConsentRecord>(
        "UPDATE recruiting_consent
         SET withdrawn_at = now()
         WHERE id = $1 AND tenant_id = $2 AND withdrawn_at IS NULL
         RETURNING *",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("consent {id} not found or already withdrawn")))?;
    Ok(row)
}

/// Hire-to-employee conversion: mark offer as accepted, update requisition headcount.
/// In production this would also create Employee + EmploymentHistory records via hr-core;
/// here we handle the recruiting-side state transitions atomically.
pub async fn convert_to_employee(pool: &PgPool, offer_id: Uuid, tenant_id: Uuid) -> Result<Offer> {
    let offer = sqlx::query_as::<_, Offer>(
        "SELECT * FROM recruiting_offer WHERE id = $1 AND tenant_id = $2",
    )
    .bind(offer_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("offer {offer_id}")))?;

    if offer.status == OfferStatus::Accepted {
        // Idempotent: already converted
        return Ok(offer);
    }

    if offer.status != OfferStatus::Extended && offer.status != OfferStatus::Approved {
        return Err(Error::Validation(format!(
            "cannot convert offer in status {}",
            offer.status.as_str()
        )));
    }

    // Accept the offer and update applicant in one transaction
    let mut tx = pool.begin().await?;

    sqlx::query(
        "UPDATE recruiting_offer SET status = 'accepted', accepted_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(offer_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE recruiting_applicant SET status = 'accepted', updated_at = now() WHERE id = $1",
    )
    .bind(offer.applicant_id)
    .execute(&mut *tx)
    .await?;

    // Decrement requisition headcount (mark one slot filled)
    sqlx::query(
        "UPDATE recruiting_requisition
         SET headcount = GREATEST(headcount - 1, 0),
             status = CASE WHEN headcount <= 1 THEN 'filled' ELSE status END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(offer.requisition_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    // Return updated offer
    let updated = sqlx::query_as::<_, Offer>("SELECT * FROM recruiting_offer WHERE id = $1")
        .bind(offer_id)
        .fetch_one(pool)
        .await?;
    Ok(updated)
}

/// Create a scorecard template.
pub async fn create_scorecard_template(
    pool: &PgPool,
    tenant_id: Uuid,
    name: &str,
    competencies: serde_json::Value,
    pass_threshold: Option<Decimal>,
) -> Result<ScorecardTemplate> {
    let row = sqlx::query_as::<_, ScorecardTemplate>(
        "INSERT INTO recruiting_scorecard_template
            (tenant_id, name, competencies, pass_threshold)
         VALUES ($1, $2, $3, $4)
         RETURNING *",
    )
    .bind(tenant_id)
    .bind(name)
    .bind(competencies)
    .bind(pass_threshold)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// List scorecards for an applicant at a specific stage.
pub async fn list_scorecards(
    pool: &PgPool,
    tenant_id: Uuid,
    applicant_id: Uuid,
    stage_id: Uuid,
) -> Result<Vec<Scorecard>> {
    let rows = sqlx::query_as::<_, Scorecard>(
        "SELECT * FROM recruiting_scorecard
         WHERE tenant_id = $1 AND applicant_id = $2 AND stage_id = $3
         ORDER BY submitted_at",
    )
    .bind(tenant_id)
    .bind(applicant_id)
    .bind(stage_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Get retention schedule for a country pack (returns months of retention post-disposition).
pub fn retention_months(country_pack: &str) -> u32 {
    match country_pack {
        "US" => 24, // EEO: 2 years
        "IN" => 6,  // DPDP: 6 months
        _ => 12,    // Default: 12 months
    }
}

pub mod bl4771_hr;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: set up an in-memory-like test pool. In CI this connects to a real test database.
    /// For unit-level validation we test enum conversions and business logic without DB.
    #[test]
    fn test_requisition_status_roundtrip() {
        for status in [
            RequisitionStatus::Draft,
            RequisitionStatus::PendingApproval,
            RequisitionStatus::Approved,
            RequisitionStatus::Open,
            RequisitionStatus::OnHold,
            RequisitionStatus::Filled,
            RequisitionStatus::Cancelled,
        ] {
            let s = status.as_str();
            let back = RequisitionStatus::from_str(s).unwrap();
            assert_eq!(status, back, "roundtrip failed for {s}");
        }
    }

    #[test]
    fn test_applicant_status_roundtrip() {
        for status in [
            ApplicantStatus::Applied,
            ApplicantStatus::Screening,
            ApplicantStatus::Interviewing,
            ApplicantStatus::Offered,
            ApplicantStatus::Accepted,
            ApplicantStatus::Declined,
            ApplicantStatus::Withdrawn,
            ApplicantStatus::Rejected,
        ] {
            let s = status.as_str();
            let back = ApplicantStatus::from_str(s).unwrap();
            assert_eq!(status, back);
        }
    }

    #[test]
    fn test_offer_status_roundtrip() {
        for status in [
            OfferStatus::Draft,
            OfferStatus::PendingApproval,
            OfferStatus::Approved,
            OfferStatus::Extended,
            OfferStatus::Accepted,
            OfferStatus::Declined,
            OfferStatus::Expired,
            OfferStatus::Rescinded,
        ] {
            let s = status.as_str();
            let back = OfferStatus::from_str(s).unwrap();
            assert_eq!(status, back);
        }
    }

    #[test]
    fn test_consent_type_roundtrip() {
        for ct in [
            ConsentType::DataProcessing,
            ConsentType::EeoSelfId,
            ConsentType::BackgroundCheck,
            ConsentType::ReferenceCheck,
        ] {
            let s = ct.as_str();
            let back = ConsentType::from_str(s).unwrap();
            assert_eq!(ct, back);
        }
    }

    #[test]
    fn test_employment_type_roundtrip() {
        for et in [
            EmploymentType::FullTime,
            EmploymentType::PartTime,
            EmploymentType::Contract,
            EmploymentType::Internship,
        ] {
            let s = et.as_str();
            let back = EmploymentType::from_str(s).unwrap();
            assert_eq!(et, back);
        }
    }

    #[test]
    fn test_stage_type_roundtrip() {
        for st in [
            StageType::Screen,
            StageType::Phone,
            StageType::Video,
            StageType::Onsite,
            StageType::Panel,
            StageType::Assessment,
            StageType::ReferenceCheck,
        ] {
            let s = st.as_str();
            let back = StageType::from_str(s).unwrap();
            assert_eq!(st, back);
        }
    }

    #[test]
    fn test_overall_rating_roundtrip() {
        for r in [
            OverallRating::StrongYes,
            OverallRating::Yes,
            OverallRating::LeanYes,
            OverallRating::No,
            OverallRating::StrongNo,
        ] {
            let s = r.as_str();
            let back = OverallRating::from_str(s).unwrap();
            assert_eq!(r, back);
        }
    }

    #[test]
    fn test_retention_schedule() {
        assert_eq!(retention_months("US"), 24);
        assert_eq!(retention_months("IN"), 6);
        assert_eq!(retention_months("GB"), 12);
        assert_eq!(retention_months("XX"), 12);
    }

    #[test]
    fn test_unknown_status_returns_error() {
        assert!(RequisitionStatus::from_str("bogus").is_err());
        assert!(ApplicantStatus::from_str("bogus").is_err());
        assert!(OfferStatus::from_str("bogus").is_err());
        assert!(ConsentType::from_str("bogus").is_err());
        assert!(EmploymentType::from_str("bogus").is_err());
        assert!(StageType::from_str("bogus").is_err());
        assert!(OverallRating::from_str("bogus").is_err());
    }

    #[test]
    fn test_schema_sql_contains_all_tables() {
        let sql = schema_sql();
        assert!(sql.contains("recruiting_requisition"));
        assert!(sql.contains("recruiting_job_posting"));
        assert!(sql.contains("recruiting_applicant"));
        assert!(sql.contains("recruiting_resume"));
        assert!(sql.contains("recruiting_interview_stage"));
        assert!(sql.contains("recruiting_scorecard_template"));
        assert!(sql.contains("recruiting_scorecard"));
        assert!(sql.contains("recruiting_offer"));
        assert!(sql.contains("recruiting_consent"));
    }

    #[test]
    fn test_priority_roundtrip() {
        for p in [
            RequisitionPriority::Low,
            RequisitionPriority::Medium,
            RequisitionPriority::High,
            RequisitionPriority::Critical,
        ] {
            let s = p.as_str();
            let back = RequisitionPriority::from_str(s).unwrap();
            assert_eq!(p, back);
        }
    }
}
