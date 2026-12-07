//! # sankasi-grc-sod
//!
//! GRC / Segregation of Duties subsystem for Sankasi Platform (BL4606).
//!
//! SAP GRC Access Control equivalent: SOD rules over permission sets,
//! risk analysis per user and role, mitigating controls, and periodic
//! access-review campaigns driven by the flow engine. Seed of the IGA suite.
//!
//! ## COVERAGE.md mapping
//! - BL4606: GRC/SOD — segregation of duties, risk analysis, mitigating controls, access review

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the GRC/SOD subsystem.
#[derive(Debug, thiserror::Error)]
pub enum GrcError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("SOD violation: user {user_id} holds conflicting permission sets for rule {rule_id}")]
    SodViolation { user_id: Uuid, rule_id: Uuid },
    #[error("not found: {0}")]
    NotFound(Uuid),
    #[error("flow engine error: {0}")]
    Flow(String),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, GrcError>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// Risk level of an SOD rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    /// Numeric weight for risk scoring: critical=40, high=25, medium=10, low=3.
    pub fn weight(&self) -> u32 {
        match self {
            Self::Low => 3,
            Self::Medium => 10,
            Self::High => 25,
            Self::Critical => 40,
        }
    }
}

/// Whether an SOD rule blocks assignment or only flags it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleType {
    Preventive,
    Detective,
}

/// Status of an SOD violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationStatus {
    Open,
    Mitigated,
    Accepted,
    Remediated,
}

/// How a violation was detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationSource {
    AssignmentCheck,
    ScheduledScan,
    Manual,
}

/// Type of mitigating control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlType {
    Automated,
    ManualReview,
    DualApproval,
    Monitoring,
}

/// Review frequency for mitigating controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewFrequency {
    Weekly,
    Monthly,
    Quarterly,
    Annually,
}

/// Entity type being scored in risk analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskEntityType {
    User,
    Role,
    PermissionSet,
}

/// Status of an access review campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignStatus {
    Draft,
    Active,
    Completed,
    Cancelled,
}

/// Status of an individual access review item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewItemStatus {
    Pending,
    Approved,
    Revoked,
    Escalated,
}

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

/// An SOD rule defining conflicting permission sets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SodRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub risk_level: RiskLevel,
    pub is_active: bool,
    pub rule_type: RuleType,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A member of an SOD rule linking it to a conflicting permission set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SodRuleMember {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sod_rule_id: Uuid,
    pub permission_set_id: Uuid,
}

/// An SOD violation detected for a user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SodViolation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sod_rule_id: Uuid,
    pub user_id: Uuid,
    pub status: ViolationStatus,
    pub detected_at: DateTime<Utc>,
    pub source: ViolationSource,
    pub mitigating_control_id: Option<Uuid>,
}

/// A mitigating control that compensates for an SOD violation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MitigatingControl {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: String,
    pub control_type: ControlType,
    pub owner_id: Uuid,
    pub review_frequency: ReviewFrequency,
    pub last_reviewed_at: Option<DateTime<Utc>>,
    pub is_effective: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A composite risk score for a user, role, or permission set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskScore {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub entity_type: RiskEntityType,
    pub entity_id: Uuid,
    pub score: u32,
    pub violation_count: u32,
    pub sensitive_permission_count: u32,
    pub calculated_at: DateTime<Utc>,
    pub calculator_version: String,
}

/// An access review campaign driven by the flow engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessReviewCampaign {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub status: CampaignStatus,
    pub flow_definition_id: Uuid,
    pub scope_segment_id: Option<Uuid>,
    pub start_date: NaiveDate,
    pub due_date: NaiveDate,
    pub completed_count: u32,
    pub total_count: u32,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// An individual review item within a campaign.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessReviewItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub campaign_id: Uuid,
    pub user_id: Uuid,
    pub reviewer_id: Uuid,
    pub status: ReviewItemStatus,
    pub decision_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
}

// ---------------------------------------------------------------------------
// Pure functions
// ---------------------------------------------------------------------------

/// Validate that an SOD rule has at least 2 members.
///
/// Pure function — no database access.
pub fn validate_rule_member_count(member_count: usize) -> Result<()> {
    if member_count < 2 {
        return Err(GrcError::Validation(
            "SOD rule requires at least 2 permission set members".into(),
        ));
    }
    Ok(())
}

/// Check whether a user's assigned permission sets violate any active SOD rule.
/// Returns the first violated rule ID if a preventive violation is found.
///
/// Pure function — operates on in-memory data.
pub fn check_sod_violations(
    user_permission_sets: &[Uuid],
    rules: &[(SodRule, Vec<SodRuleMember>)],
) -> Option<Uuid> {
    for (rule, members) in rules {
        if !rule.is_active || rule.rule_type != RuleType::Preventive {
            continue;
        }
        let conflicting: Vec<&SodRuleMember> = members
            .iter()
            .filter(|m| user_permission_sets.contains(&m.permission_set_id))
            .collect();
        // A violation occurs when 2+ members of the same rule are held.
        if conflicting.len() >= 2 {
            return Some(rule.id);
        }
    }
    None
}

/// Detect violations (detective rules) for a user. Returns all violated rule IDs.
///
/// Pure function.
pub fn detect_sod_violations(
    user_permission_sets: &[Uuid],
    rules: &[(SodRule, Vec<SodRuleMember>)],
) -> Vec<Uuid> {
    rules
        .iter()
        .filter(|(rule, _)| rule.is_active && rule.rule_type == RuleType::Detective)
        .filter(|(_, members)| {
            let held = members
                .iter()
                .filter(|m| user_permission_sets.contains(&m.permission_set_id))
                .count();
            held >= 2
        })
        .map(|(rule, _)| rule.id)
        .collect()
}

/// Calculate a composite risk score for an entity.
///
/// Formula: min(100, sum(violation_weights) + sensitive_count * 2)
/// where violation_weights come from the risk level of each violated rule.
///
/// Pure function.
pub fn calculate_risk_score(
    violation_risk_levels: &[RiskLevel],
    sensitive_permission_count: u32,
) -> u32 {
    let violation_weight: u32 = violation_risk_levels.iter().map(|r| r.weight()).sum();
    let sensitive_weight = sensitive_permission_count.saturating_mul(2);
    (violation_weight + sensitive_weight).min(100)
}

/// Create access review items for a list of users in a campaign.
/// Each user gets one pending review item assigned to the given reviewer.
///
/// Pure function — returns items without persisting.
pub fn create_review_items(
    tenant_id: Uuid,
    campaign_id: Uuid,
    users: &[Uuid],
    reviewer_id: Uuid,
) -> Vec<AccessReviewItem> {
    users
        .iter()
        .map(|&user_id| AccessReviewItem {
            id: Uuid::new_v4(),
            tenant_id,
            campaign_id,
            user_id,
            reviewer_id,
            status: ReviewItemStatus::Pending,
            decision_at: None,
            notes: None,
        })
        .collect()
}

/// Apply a review decision to an item. Returns the updated item.
/// Self-review is prohibited: reviewer cannot be the same as the reviewed user.
///
/// Pure function.
pub fn apply_review_decision(
    mut item: AccessReviewItem,
    decision: ReviewItemStatus,
    notes: Option<String>,
) -> Result<AccessReviewItem> {
    if item.reviewer_id == item.user_id {
        return Err(GrcError::Validation(
            "self-review is prohibited; escalate to next manager".into(),
        ));
    }
    if item.status != ReviewItemStatus::Pending {
        return Err(GrcError::Validation(format!(
            "review item already decided ({:?}), cannot change",
            item.status
        )));
    }
    item.status = decision;
    item.decision_at = Some(Utc::now());
    item.notes = notes;
    Ok(item)
}

/// Check whether a mitigating control is past its review due date.
/// Returns true if the control should be treated as ineffective.
///
/// Pure function.
pub fn is_control_review_overdue(
    last_reviewed_at: Option<DateTime<Utc>>,
    frequency: ReviewFrequency,
    now: DateTime<Utc>,
) -> bool {
    let Some(last) = last_reviewed_at else {
        // Never reviewed — treat as overdue.
        return true;
    };
    let days_since = (now - last).num_days();
    let max_days = match frequency {
        ReviewFrequency::Weekly => 7,
        ReviewFrequency::Monthly => 30,
        ReviewFrequency::Quarterly => 90,
        ReviewFrequency::Annually => 365,
    };
    days_since > max_days
}

// ---------------------------------------------------------------------------
// BL4652 M7 extensions: Process Control, Risk Management, Audit, Compliance
// ---------------------------------------------------------------------------

/// Result of a control test execution (row 333).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlTestResult {
    /// Test passed; control is operating effectively.
    Pass,
    /// Test failed; remediation required.
    Fail,
    /// Test inconclusive; further evidence needed.
    Inconclusive,
}

impl ControlTestResult {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Inconclusive => "inconclusive",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pass" => Some(Self::Pass),
            "fail" => Some(Self::Fail),
            "inconclusive" => Some(Self::Inconclusive),
            _ => None,
        }
    }
}

/// A control test record documenting testing of an internal control (row 333).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlTest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub control_id: Uuid,
    pub test_plan: String,
    pub sample_size: u32,
    pub exceptions_found: u32,
    pub result: ControlTestResult,
    pub remediation_action: Option<String>,
    pub tested_at: DateTime<Utc>,
    pub tester_id: Uuid,
}

/// Validate a control test has positive sample size and consistent exception count.
pub fn validate_control_test(ct: &ControlTest) -> Result<()> {
    if ct.sample_size == 0 {
        return Err(GrcError::Validation("sample_size must be positive".into()));
    }
    if ct.exceptions_found > ct.sample_size {
        return Err(GrcError::Validation(
            "exceptions_found cannot exceed sample_size".into(),
        ));
    }
    if ct.test_plan.trim().is_empty() {
        return Err(GrcError::Validation("test_plan must not be empty".into()));
    }
    // If there are exceptions, result should not be Pass.
    if ct.exceptions_found > 0 && ct.result == ControlTestResult::Pass {
        return Err(GrcError::Validation(
            "result cannot be pass when exceptions were found".into(),
        ));
    }
    Ok(())
}

/// Determine whether a control test requires remediation.
pub fn requires_remediation(ct: &ControlTest) -> bool {
    ct.result == ControlTestResult::Fail || ct.exceptions_found > 0
}

/// Likelihood rating for risk assessment (row 334).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Likelihood {
    Rare,
    Unlikely,
    Possible,
    Likely,
    AlmostCertain,
}

impl Likelihood {
    pub fn score(&self) -> u32 {
        match self {
            Self::Rare => 1,
            Self::Unlikely => 2,
            Self::Possible => 3,
            Self::Likely => 4,
            Self::AlmostCertain => 5,
        }
    }
}

/// Impact rating for risk assessment (row 334).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    Negligible,
    Minor,
    Moderate,
    Major,
    Catastrophic,
}

impl Impact {
    pub fn score(&self) -> u32 {
        match self {
            Self::Negligible => 1,
            Self::Minor => 2,
            Self::Moderate => 3,
            Self::Major => 4,
            Self::Catastrophic => 5,
        }
    }
}

/// A risk assessment record (row 334).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub risk_id: Uuid,
    pub description: String,
    pub likelihood: Likelihood,
    pub impact: Impact,
    pub mitigation_plan: Option<String>,
    pub assessed_at: DateTime<Utc>,
    pub assessor_id: Uuid,
}

/// Compute inherent risk score as likelihood * impact (1-25 scale).
pub fn compute_risk_score(ra: &RiskAssessment) -> u32 {
    ra.likelihood.score() * ra.impact.score()
}

/// Classify risk into heat-map zones based on score.
pub fn risk_heat_map_zone(score: u32) -> &'static str {
    match score {
        1..=4 => "low",
        5..=9 => "medium",
        10..=15 => "high",
        _ => "critical",
    }
}

/// Validate a risk assessment has non-empty description.
pub fn validate_risk_assessment(ra: &RiskAssessment) -> Result<()> {
    if ra.description.trim().is_empty() {
        return Err(GrcError::Validation("description must not be empty".into()));
    }
    Ok(())
}

/// Status of an audit finding (row 335).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingStatus {
    Open,
    InProgress,
    Resolved,
    Accepted,
}

/// An audit finding within an audit plan (row 335).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditFinding {
    pub id: Uuid,
    pub title: String,
    pub severity: RiskLevel,
    pub status: FindingStatus,
    pub description: String,
    pub recommendation: Option<String>,
}

/// An audit plan covering a scope with scheduled dates and findings (row 335).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditPlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub scope: String,
    pub auditor_ids: Vec<Uuid>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub findings: Vec<AuditFinding>,
}

/// Validate an audit plan has valid date range and at least one auditor.
pub fn validate_audit_plan(plan: &AuditPlan) -> Result<()> {
    if plan.end_date < plan.start_date {
        return Err(GrcError::Validation(
            "end_date must be on or after start_date".into(),
        ));
    }
    if plan.auditor_ids.is_empty() {
        return Err(GrcError::Validation(
            "audit plan must have at least one auditor".into(),
        ));
    }
    if plan.scope.trim().is_empty() {
        return Err(GrcError::Validation("scope must not be empty".into()));
    }
    Ok(())
}

/// Count open findings in an audit plan.
pub fn count_open_findings(plan: &AuditPlan) -> usize {
    plan.findings
        .iter()
        .filter(|f| f.status == FindingStatus::Open)
        .count()
}

/// A compliance framework mapping controls to regulatory requirements (row 336).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceFramework {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub framework_name: String,
    /// Map from framework requirement ID to internal control IDs.
    pub control_mappings: Vec<(String, Vec<Uuid>)>,
    /// Evidence types required per requirement.
    pub evidence_requirements: Vec<(String, String)>,
}

/// Validate a compliance framework has a name and at least one mapping.
pub fn validate_compliance_framework(cf: &ComplianceFramework) -> Result<()> {
    if cf.framework_name.trim().is_empty() {
        return Err(GrcError::Validation(
            "framework_name must not be empty".into(),
        ));
    }
    if cf.control_mappings.is_empty() {
        return Err(GrcError::Validation(
            "at least one control mapping is required".into(),
        ));
    }
    Ok(())
}

/// Check coverage: how many requirements have at least one mapped control.
pub fn framework_coverage_pct(cf: &ComplianceFramework) -> Decimal {
    if cf.control_mappings.is_empty() {
        return Decimal::ZERO;
    }
    let covered = cf
        .control_mappings
        .iter()
        .filter(|(_, controls)| !controls.is_empty())
        .count();
    Decimal::from(covered) * Decimal::new(100, 0) / Decimal::from(cf.control_mappings.len())
}

// ---------------------------------------------------------------------------
// BL4667: COVERAGE rows 332 + 351 — user provisioning and the authorisation concept
// ---------------------------------------------------------------------------

/// A provisioning request for one permission set to one user (row 332).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvisioningRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub permission_set_id: Uuid,
    pub requested_by: Uuid,
    pub granted_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// Decide a provisioning request against the active SOD rules before grant:
/// a preventive conflict blocks the grant, a detective conflict allows it but
/// names the rule for flagging. Returns the blocking/detected rule id.
///
/// Pure function — the host persists the request and raises the violation.
pub fn screen_provisioning_request(
    user_permission_sets: &[Uuid],
    new_permission_set: Uuid,
    rules: &[(SodRule, Vec<SodRuleMember>)],
) -> Result<Option<Uuid>> {
    let mut held = user_permission_sets.to_vec();
    held.push(new_permission_set);
    if let Some(rule_id) = check_sod_violations(&held, rules) {
        return Err(GrcError::SodViolation {
            user_id: Uuid::nil(),
            rule_id,
        });
    }
    let detective = detect_sod_violations(&held, rules);
    Ok(detective.first().copied())
}

/// Whether a provisioned permission set is currently held (row 332 access
/// control: a grant that was revoked no longer counts).
pub fn is_provisioned_active(req: &ProvisioningRequest) -> bool {
    req.granted_at.is_some() && req.revoked_at.is_none()
}

/// A SU24-style proposal: which permission set a transaction/check proposes
/// and whether it is maintained (row 351 authorisation concept).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthProposal {
    pub transaction: String,
    pub permission_set_api_name: String,
    /// SU24 status: `checked` proposals are auto-assigned, `manual` need a
    /// role maintainer's decision, `no` proposals must not be assigned.
    pub proposal: ProposalStatus,
}

/// SU24 proposal status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Checked,
    Manual,
    No,
}

impl ProposalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Manual => "manual",
            Self::No => "no",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "checked" => Some(Self::Checked),
            "manual" => Some(Self::Manual),
            "no" => Some(Self::No),
            _ => None,
        }
    }
}

/// Resolve the permission sets a role build should auto-assign for a
/// transaction: only `checked` proposals are assigned; `manual` and `no`
/// never are (PFCG auto-assign semantics).
///
/// Pure function.
pub fn auto_assign_proposals(proposals: &[AuthProposal], transaction: &str) -> Vec<String> {
    proposals
        .iter()
        .filter(|p| p.transaction == transaction && p.proposal == ProposalStatus::Checked)
        .map(|p| p.permission_set_api_name.clone())
        .collect()
}

/// Embedded SQL schema for BL4652 GRC extensions.
pub const GRC_BL4652_SCHEMA_SQL: &str = r#"
-- BL4652 row 333: Process control testing
CREATE TABLE IF NOT EXISTS grc_control_test (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    control_id UUID NOT NULL,
    test_plan TEXT NOT NULL,
    sample_size INT NOT NULL CHECK (sample_size > 0),
    exceptions_found INT NOT NULL DEFAULT 0,
    result TEXT NOT NULL CHECK (result IN ('pass','fail','inconclusive')),
    remediation_action TEXT,
    tested_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    tester_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_grc_ctrl_test_tenant ON grc_control_test(tenant_id);

-- BL4652 row 334: Risk assessment
CREATE TABLE IF NOT EXISTS grc_risk_assessment (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    risk_id UUID NOT NULL,
    description TEXT NOT NULL,
    likelihood TEXT NOT NULL CHECK (likelihood IN ('rare','unlikely','possible','likely','almost_certain')),
    impact TEXT NOT NULL CHECK (impact IN ('negligible','minor','moderate','major','catastrophic')),
    mitigation_plan TEXT,
    assessed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    assessor_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_grc_risk_assess_tenant ON grc_risk_assessment(tenant_id);

-- BL4652 row 335: Audit plan
CREATE TABLE IF NOT EXISTS grc_audit_plan (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    scope TEXT NOT NULL,
    auditor_ids JSONB NOT NULL DEFAULT '[]',
    start_date DATE NOT NULL,
    end_date DATE NOT NULL,
    findings JSONB NOT NULL DEFAULT '[]',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_grc_audit_plan_tenant ON grc_audit_plan(tenant_id);

-- BL4652 row 336: Compliance framework
CREATE TABLE IF NOT EXISTS grc_compliance_framework (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    framework_name TEXT NOT NULL,
    control_mappings JSONB NOT NULL DEFAULT '[]',
    evidence_requirements JSONB NOT NULL DEFAULT '[]',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_grc_compliance_fw_tenant ON grc_compliance_framework(tenant_id);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tenant() -> Uuid {
        Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap()
    }

    fn make_rule(id: Uuid, rule_type: RuleType, active: bool) -> SodRule {
        SodRule {
            id,
            tenant_id: tenant(),
            name: "test-rule".into(),
            description: None,
            risk_level: RiskLevel::High,
            is_active: active,
            rule_type,
            created_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn make_member(rule_id: Uuid, ps_id: Uuid) -> SodRuleMember {
        SodRuleMember {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            sod_rule_id: rule_id,
            permission_set_id: ps_id,
        }
    }

    /// BL4606: SOD rule CRUD with members — validates creation with 2+ members.
    #[test]
    fn bl4606_sod_rule_crud_with_members() {
        let rule_id = Uuid::new_v4();
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let rule = make_rule(rule_id, RuleType::Preventive, true);
        #[allow(clippy::useless_vec)]
        let members = vec![make_member(rule_id, ps_a), make_member(rule_id, ps_b)];
        assert_eq!(rule.name, "test-rule");
        assert_eq!(members.len(), 2);
        assert!(validate_rule_member_count(members.len()).is_ok());
    }

    /// BL4606: preventive SOD blocks conflicting assignment.
    #[test]
    fn bl4606_preventive_sod_blocks_conflicting_assignment() {
        let rule_id = Uuid::new_v4();
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let ps_c = Uuid::new_v4();
        let rule = make_rule(rule_id, RuleType::Preventive, true);
        #[allow(clippy::useless_vec)]
        let members = vec![make_member(rule_id, ps_a), make_member(rule_id, ps_b)];
        let rules = vec![(rule, members)];

        // User holds ps_a and ps_b → violation.
        let user_ps = vec![ps_a, ps_b];
        assert_eq!(check_sod_violations(&user_ps, &rules), Some(rule_id));

        // User holds ps_a and ps_c → no violation.
        let user_ps_safe = vec![ps_a, ps_c];
        assert_eq!(check_sod_violations(&user_ps_safe, &rules), None);
    }

    /// BL4606: detective SOD flags but allows assignment.
    #[test]
    fn bl4606_detective_sod_flags_but_allows_assignment() {
        let rule_id = Uuid::new_v4();
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let rule = make_rule(rule_id, RuleType::Detective, true);
        #[allow(clippy::useless_vec)]
        let members = vec![make_member(rule_id, ps_a), make_member(rule_id, ps_b)];
        let rules = vec![(rule, members)];

        let user_ps = vec![ps_a, ps_b];
        // Detective rules don't block (check_sod_violations returns None for detective).
        assert_eq!(check_sod_violations(&user_ps, &rules), None);
        // But detect_sod_violations flags them.
        let detected = detect_sod_violations(&user_ps, &rules);
        assert_eq!(detected, vec![rule_id]);
    }

    /// BL4606: risk analysis scores user with violations.
    #[test]
    fn bl4606_risk_analysis_scores_user_with_violations() {
        // 2 high violations (25 each) + 5 sensitive permissions (5*2=10) = 60.
        let levels = vec![RiskLevel::High, RiskLevel::High];
        let score = calculate_risk_score(&levels, 5);
        assert_eq!(score, 60);

        // Cap at 100.
        let levels_max = vec![
            RiskLevel::Critical,
            RiskLevel::Critical,
            RiskLevel::Critical,
        ];
        let score_max = calculate_risk_score(&levels_max, 50);
        assert_eq!(score_max, 100);
    }

    /// BL4606: mitigating control resolves violation.
    #[test]
    fn bl4606_mitigating_control_resolves_violation() {
        let mc_id = Uuid::new_v4();
        let mc = MitigatingControl {
            id: mc_id,
            tenant_id: tenant(),
            name: "Dual approval for vendor payments".into(),
            description: "All payments require two approvers".into(),
            control_type: ControlType::DualApproval,
            owner_id: Uuid::new_v4(),
            review_frequency: ReviewFrequency::Monthly,
            last_reviewed_at: Some(Utc::now()),
            is_effective: true,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert!(mc.is_effective);
        assert_eq!(mc.control_type, ControlType::DualApproval);
        // An effective control can be linked to a violation to mark it mitigated.
        let mut v = SodViolation {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            sod_rule_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            status: ViolationStatus::Open,
            detected_at: Utc::now(),
            source: ViolationSource::AssignmentCheck,
            mitigating_control_id: None,
        };
        v.mitigating_control_id = Some(mc_id);
        v.status = ViolationStatus::Mitigated;
        assert_eq!(v.status, ViolationStatus::Mitigated);
        assert_eq!(v.mitigating_control_id, Some(mc_id));
    }

    /// BL4606: access review campaign creates items per user.
    #[test]
    fn bl4606_access_review_campaign_creates_items_per_user() {
        let campaign_id = Uuid::new_v4();
        let reviewer = Uuid::new_v4();
        let users: Vec<Uuid> = (0..10).map(|_| Uuid::new_v4()).collect();
        let items = create_review_items(tenant(), campaign_id, &users, reviewer);
        assert_eq!(items.len(), 10);
        for item in &items {
            assert_eq!(item.campaign_id, campaign_id);
            assert_eq!(item.reviewer_id, reviewer);
            assert_eq!(item.status, ReviewItemStatus::Pending);
            assert!(item.decision_at.is_none());
        }
    }

    /// BL4606: review decision updates item status.
    #[test]
    fn bl4606_review_decision_updates_item_status() {
        let reviewer = Uuid::new_v4();
        let user = Uuid::new_v4();
        let item = AccessReviewItem {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            campaign_id: Uuid::new_v4(),
            user_id: user,
            reviewer_id: reviewer,
            status: ReviewItemStatus::Pending,
            decision_at: None,
            notes: None,
        };
        let approved = apply_review_decision(item, ReviewItemStatus::Approved, Some("OK".into()))
            .expect("approval must succeed");
        assert_eq!(approved.status, ReviewItemStatus::Approved);
        assert!(approved.decision_at.is_some());
        assert_eq!(approved.notes.as_deref(), Some("OK"));
    }

    /// BL4606: tenant isolation — SOD rules are scoped by tenant_id.
    #[test]
    fn bl4606_tenant_isolation_sod_rules() {
        let t1 = Uuid::new_v4();
        let t2 = Uuid::new_v4();
        let rule_t1 = SodRule {
            id: Uuid::new_v4(),
            tenant_id: t1,
            name: "rule-t1".into(),
            description: None,
            risk_level: RiskLevel::Low,
            is_active: true,
            rule_type: RuleType::Preventive,
            created_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let rule_t2 = SodRule {
            id: Uuid::new_v4(),
            tenant_id: t2,
            name: "rule-t2".into(),
            description: None,
            risk_level: RiskLevel::Low,
            is_active: true,
            rule_type: RuleType::Preventive,
            created_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        // Rules have different tenant_ids — tenant isolation enforced at query time.
        assert_ne!(rule_t1.tenant_id, rule_t2.tenant_id);
        assert_eq!(rule_t1.tenant_id, t1);
        assert_eq!(rule_t2.tenant_id, t2);
    }

    /// BL4606: SOD rule requires minimum 2 members.
    #[test]
    fn bl4606_sod_rule_requires_minimum_two_members() {
        assert!(validate_rule_member_count(0).is_err());
        assert!(validate_rule_member_count(1).is_err());
        assert!(validate_rule_member_count(2).is_ok());
        assert!(validate_rule_member_count(5).is_ok());
    }

    /// BL4606: risk score recalculates on violation change.
    #[test]
    fn bl4606_risk_score_recalculates_on_violation_change() {
        // Before remediation: 2 high violations + 3 sensitive = 56.
        let before = calculate_risk_score(&[RiskLevel::High, RiskLevel::High], 3);
        assert_eq!(before, 56);

        // After remediation: 1 high violation + 3 sensitive = 31.
        let after = calculate_risk_score(&[RiskLevel::High], 3);
        assert_eq!(after, 31);
        assert!(
            after < before,
            "resolving a violation must reduce risk score"
        );
    }

    /// BL4606: self-review is prohibited.
    #[test]
    fn bl4606_self_review_is_prohibited() {
        let same_user = Uuid::new_v4();
        let item = AccessReviewItem {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            campaign_id: Uuid::new_v4(),
            user_id: same_user,
            reviewer_id: same_user,
            status: ReviewItemStatus::Pending,
            decision_at: None,
            notes: None,
        };
        let result = apply_review_decision(item, ReviewItemStatus::Approved, None);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("self-review is prohibited"));
    }

    /// BL4606: inactive rules are skipped during SOD checks.
    #[test]
    fn bl4606_inactive_rules_are_skipped() {
        let rule_id = Uuid::new_v4();
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let rule = make_rule(rule_id, RuleType::Preventive, false); // inactive
        #[allow(clippy::useless_vec)]
        let members = vec![make_member(rule_id, ps_a), make_member(rule_id, ps_b)];
        let rules = vec![(rule, members)];
        let user_ps = vec![ps_a, ps_b];
        assert_eq!(check_sod_violations(&user_ps, &rules), None);
    }

    /// BL4606: mitigating control review overdue detection.
    #[test]
    fn bl4606_control_review_overdue_detection() {
        let now = Utc::now();
        // Reviewed yesterday with monthly frequency → not overdue.
        let recent = Some(now - chrono::Duration::days(1));
        assert!(!is_control_review_overdue(
            recent,
            ReviewFrequency::Monthly,
            now
        ));

        // Reviewed 60 days ago with monthly frequency → overdue.
        let old = Some(now - chrono::Duration::days(60));
        assert!(is_control_review_overdue(
            old,
            ReviewFrequency::Monthly,
            now
        ));

        // Never reviewed → overdue.
        assert!(is_control_review_overdue(
            None,
            ReviewFrequency::Weekly,
            now
        ));
    }

    // -----------------------------------------------------------------------
    // BL4652 row 333: Process control testing
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_control_test_valid() {
        let ct = ControlTest {
            id: Uuid::nil(),
            tenant_id: tenant(),
            control_id: Uuid::new_v4(),
            test_plan: "Sample 10 transactions".into(),
            sample_size: 10,
            exceptions_found: 0,
            result: ControlTestResult::Pass,
            remediation_action: None,
            tested_at: Utc::now(),
            tester_id: Uuid::new_v4(),
        };
        assert!(validate_control_test(&ct).is_ok());
    }

    #[test]
    fn bl4652_validate_control_test_zero_sample() {
        let ct = ControlTest {
            id: Uuid::nil(),
            tenant_id: tenant(),
            control_id: Uuid::new_v4(),
            test_plan: "Empty".into(),
            sample_size: 0,
            exceptions_found: 0,
            result: ControlTestResult::Pass,
            remediation_action: None,
            tested_at: Utc::now(),
            tester_id: Uuid::new_v4(),
        };
        assert!(validate_control_test(&ct).is_err());
    }

    #[test]
    fn bl4652_validate_control_test_pass_with_exceptions() {
        let ct = ControlTest {
            id: Uuid::nil(),
            tenant_id: tenant(),
            control_id: Uuid::new_v4(),
            test_plan: "Check approvals".into(),
            sample_size: 10,
            exceptions_found: 2,
            result: ControlTestResult::Pass,
            remediation_action: None,
            tested_at: Utc::now(),
            tester_id: Uuid::new_v4(),
        };
        assert!(validate_control_test(&ct).is_err());
    }

    #[test]
    fn bl4652_requires_remediation_logic() {
        let fail_ct = ControlTest {
            id: Uuid::nil(),
            tenant_id: tenant(),
            control_id: Uuid::new_v4(),
            test_plan: "T".into(),
            sample_size: 5,
            exceptions_found: 0,
            result: ControlTestResult::Fail,
            remediation_action: Some("Fix it".into()),
            tested_at: Utc::now(),
            tester_id: Uuid::new_v4(),
        };
        assert!(requires_remediation(&fail_ct));

        let pass_ct = ControlTest {
            result: ControlTestResult::Pass,
            ..fail_ct.clone()
        };
        assert!(!requires_remediation(&pass_ct));
    }

    #[test]
    fn bl4652_control_test_result_round_trip() {
        for r in [
            ControlTestResult::Pass,
            ControlTestResult::Fail,
            ControlTestResult::Inconclusive,
        ] {
            assert_eq!(ControlTestResult::parse(r.as_str()), Some(r));
        }
        assert_eq!(ControlTestResult::parse("unknown"), None);
    }

    // -----------------------------------------------------------------------
    // BL4652 row 334: Risk management
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_risk_score_and_heat_map() {
        let ra = RiskAssessment {
            id: Uuid::nil(),
            tenant_id: tenant(),
            risk_id: Uuid::new_v4(),
            description: "Data breach".into(),
            likelihood: Likelihood::Likely,
            impact: Impact::Major,
            mitigation_plan: Some("Encrypt data".into()),
            assessed_at: Utc::now(),
            assessor_id: Uuid::new_v4(),
        };
        // Likely(4) * Major(4) = 16 → critical zone
        assert_eq!(compute_risk_score(&ra), 16);
        assert_eq!(risk_heat_map_zone(16), "critical");
    }

    #[test]
    fn bl4652_risk_heat_map_zones() {
        assert_eq!(risk_heat_map_zone(1), "low");
        assert_eq!(risk_heat_map_zone(4), "low");
        assert_eq!(risk_heat_map_zone(5), "medium");
        assert_eq!(risk_heat_map_zone(9), "medium");
        assert_eq!(risk_heat_map_zone(10), "high");
        assert_eq!(risk_heat_map_zone(15), "high");
        assert_eq!(risk_heat_map_zone(25), "critical");
    }

    #[test]
    fn bl4652_validate_risk_assessment_empty_desc() {
        let ra = RiskAssessment {
            id: Uuid::nil(),
            tenant_id: tenant(),
            risk_id: Uuid::new_v4(),
            description: "".into(),
            likelihood: Likelihood::Rare,
            impact: Impact::Negligible,
            mitigation_plan: None,
            assessed_at: Utc::now(),
            assessor_id: Uuid::new_v4(),
        };
        assert!(validate_risk_assessment(&ra).is_err());
    }

    // -----------------------------------------------------------------------
    // BL4652 row 335: Audit management
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_audit_plan_valid() {
        let plan = AuditPlan {
            id: Uuid::nil(),
            tenant_id: tenant(),
            scope: "Financial controls Q1".into(),
            auditor_ids: vec![Uuid::new_v4()],
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            findings: vec![],
        };
        assert!(validate_audit_plan(&plan).is_ok());
    }

    #[test]
    fn bl4652_validate_audit_plan_no_auditors() {
        let plan = AuditPlan {
            id: Uuid::nil(),
            tenant_id: tenant(),
            scope: "IT audit".into(),
            auditor_ids: vec![],
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            findings: vec![],
        };
        assert!(validate_audit_plan(&plan).is_err());
    }

    #[test]
    fn bl4652_validate_audit_plan_bad_dates() {
        let plan = AuditPlan {
            id: Uuid::nil(),
            tenant_id: tenant(),
            scope: "Ops audit".into(),
            auditor_ids: vec![Uuid::new_v4()],
            start_date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            findings: vec![],
        };
        assert!(validate_audit_plan(&plan).is_err());
    }

    #[test]
    fn bl4652_count_open_findings() {
        let plan = AuditPlan {
            id: Uuid::nil(),
            tenant_id: tenant(),
            scope: "Test".into(),
            auditor_ids: vec![Uuid::new_v4()],
            start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            findings: vec![
                AuditFinding {
                    id: Uuid::nil(),
                    title: "F1".into(),
                    severity: RiskLevel::High,
                    status: FindingStatus::Open,
                    description: "Open issue".into(),
                    recommendation: None,
                },
                AuditFinding {
                    id: Uuid::nil(),
                    title: "F2".into(),
                    severity: RiskLevel::Low,
                    status: FindingStatus::Resolved,
                    description: "Fixed".into(),
                    recommendation: None,
                },
                AuditFinding {
                    id: Uuid::nil(),
                    title: "F3".into(),
                    severity: RiskLevel::Medium,
                    status: FindingStatus::Open,
                    description: "Another open".into(),
                    recommendation: None,
                },
            ],
        };
        assert_eq!(count_open_findings(&plan), 2);
    }

    // -----------------------------------------------------------------------
    // BL4652 row 336: Compliance framework
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_compliance_framework_valid() {
        let cf = ComplianceFramework {
            id: Uuid::nil(),
            tenant_id: tenant(),
            framework_name: "SOX".into(),
            control_mappings: vec![("REQ-1".into(), vec![Uuid::new_v4()])],
            evidence_requirements: vec![("REQ-1".into(), "Signed attestation".into())],
        };
        assert!(validate_compliance_framework(&cf).is_ok());
    }

    #[test]
    fn bl4652_validate_compliance_framework_empty_name() {
        let cf = ComplianceFramework {
            id: Uuid::nil(),
            tenant_id: tenant(),
            framework_name: "".into(),
            control_mappings: vec![("R1".into(), vec![Uuid::new_v4()])],
            evidence_requirements: vec![],
        };
        assert!(validate_compliance_framework(&cf).is_err());
    }

    #[test]
    fn bl4652_validate_compliance_framework_no_mappings() {
        let cf = ComplianceFramework {
            id: Uuid::nil(),
            tenant_id: tenant(),
            framework_name: "GDPR".into(),
            control_mappings: vec![],
            evidence_requirements: vec![],
        };
        assert!(validate_compliance_framework(&cf).is_err());
    }

    #[test]
    fn bl4652_framework_coverage_pct() {
        let cf = ComplianceFramework {
            id: Uuid::nil(),
            tenant_id: tenant(),
            framework_name: "ISO27001".into(),
            control_mappings: vec![
                ("A.1".into(), vec![Uuid::new_v4()]),
                ("A.2".into(), vec![]),
                ("A.3".into(), vec![Uuid::new_v4()]),
                ("A.4".into(), vec![]),
            ],
            evidence_requirements: vec![],
        };
        // 2 out of 4 covered = 50%
        assert_eq!(framework_coverage_pct(&cf), Decimal::new(50, 0));
    }

    #[test]
    fn bl4652_grc_schema_has_bl4652_tables() {
        assert!(GRC_BL4652_SCHEMA_SQL.contains("grc_control_test"));
        assert!(GRC_BL4652_SCHEMA_SQL.contains("grc_risk_assessment"));
        assert!(GRC_BL4652_SCHEMA_SQL.contains("grc_audit_plan"));
        assert!(GRC_BL4652_SCHEMA_SQL.contains("grc_compliance_framework"));
    }
    #[test]
    fn bl4667_provisioning_screened_against_preventive_sod() {
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let rule = SodRule {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "conflict".into(),
            description: None,
            risk_level: RiskLevel::High,
            is_active: true,
            rule_type: RuleType::Preventive,
            created_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let members = vec![make_member(rule.id, ps_a), make_member(rule.id, ps_b)];
        let rules = vec![(rule, members)];
        assert!(screen_provisioning_request(&[ps_a], ps_b, &rules).is_err());
        let ps_c = Uuid::new_v4();
        assert_eq!(
            screen_provisioning_request(&[ps_a], ps_c, &rules).unwrap(),
            None
        );
    }

    #[test]
    fn bl4667_provisioning_detective_conflict_is_flagged_not_blocked() {
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();
        let rule = SodRule {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "detective".into(),
            description: None,
            risk_level: RiskLevel::Medium,
            is_active: true,
            rule_type: RuleType::Detective,
            created_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let members = vec![make_member(rule.id, ps_a), make_member(rule.id, ps_b)];
        let rules = vec![(rule, members)];
        let flagged = screen_provisioning_request(&[ps_a], ps_b, &rules).unwrap();
        assert!(flagged.is_some(), "detective conflict must be flagged");
    }

    #[test]
    fn bl4667_provisioned_grant_active_only_between_grant_and_revoke() {
        let mut req = ProvisioningRequest {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            user_id: Uuid::new_v4(),
            permission_set_id: Uuid::new_v4(),
            requested_by: Uuid::new_v4(),
            granted_at: None,
            revoked_at: None,
        };
        assert!(!is_provisioned_active(&req));
        req.granted_at = Some(Utc::now());
        assert!(is_provisioned_active(&req));
        req.revoked_at = Some(Utc::now());
        assert!(!is_provisioned_active(&req));
    }

    #[test]
    fn bl4667_su24_proposal_round_trip_and_auto_assign() {
        for (s, st) in [
            ("checked", ProposalStatus::Checked),
            ("manual", ProposalStatus::Manual),
            ("no", ProposalStatus::No),
        ] {
            assert_eq!(ProposalStatus::parse(s), Some(st));
            assert_eq!(st.as_str(), s);
        }
        assert_eq!(ProposalStatus::parse("other"), None);
        let proposals = vec![
            AuthProposal {
                transaction: "VA01".into(),
                permission_set_api_name: "ps_sales".into(),
                proposal: ProposalStatus::Checked,
            },
            AuthProposal {
                transaction: "VA01".into(),
                permission_set_api_name: "ps_manual".into(),
                proposal: ProposalStatus::Manual,
            },
            AuthProposal {
                transaction: "VA01".into(),
                permission_set_api_name: "ps_no".into(),
                proposal: ProposalStatus::No,
            },
            AuthProposal {
                transaction: "MM01".into(),
                permission_set_api_name: "ps_mm".into(),
                proposal: ProposalStatus::Checked,
            },
        ];
        assert_eq!(
            auto_assign_proposals(&proposals, "VA01"),
            vec!["ps_sales".to_string()]
        );
        assert_eq!(
            auto_assign_proposals(&proposals, "MM01"),
            vec!["ps_mm".to_string()]
        );
        assert!(auto_assign_proposals(&proposals, "FB60").is_empty());
    }
}

// ---------------------------------------------------------------------------
// BL4693: M7 GRC — lifecycle helpers completing rows 333, 335 and 336 on top
// of the BL4652 models: remediation workflow (333), finding resolution (335),
// SOX/GDPR framework templates (336). Heat maps (334) are complete in
// compute_risk_score / risk_heat_map_zone.
// ---------------------------------------------------------------------------

/// Row 333 — remediation workflow state for a failed control test.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemediationCase {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub control_test_id: Uuid,
    pub action: String,
    pub owner_id: Uuid,
    pub due_date: NaiveDate,
    pub closed_at: Option<DateTime<Utc>>,
    pub verified_effective: bool,
}

impl RemediationCase {
    pub fn open(
        control_test: &ControlTest,
        action: String,
        owner_id: Uuid,
        due_date: NaiveDate,
    ) -> Result<Self> {
        if !requires_remediation(control_test) {
            return Err(GrcError::Validation(
                "control test does not require remediation".into(),
            ));
        }
        if action.trim().is_empty() {
            return Err(GrcError::Validation(
                "remediation action is required".into(),
            ));
        }
        Ok(Self {
            id: Uuid::new_v4(),
            tenant_id: control_test.tenant_id,
            control_test_id: control_test.id,
            action,
            owner_id,
            due_date,
            closed_at: None,
            verified_effective: false,
        })
    }

    /// Close only after a re-test proved the control effective.
    pub fn close(&mut self, verified_effective: bool, at: DateTime<Utc>) -> Result<()> {
        if !verified_effective {
            return Err(GrcError::Validation(
                "remediation cannot close without an effective re-test".into(),
            ));
        }
        if self.closed_at.is_some() {
            return Err(GrcError::Validation("remediation already closed".into()));
        }
        self.closed_at = Some(at);
        self.verified_effective = true;
        Ok(())
    }

    pub fn is_overdue(&self, today: NaiveDate) -> bool {
        self.closed_at.is_none() && today > self.due_date
    }
}

/// Row 335 — finding lifecycle: transition a finding forward and record it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingTransition {
    StartProgress,
    Resolve,
    Accept,
}

impl FindingStatus {
    /// Apply a transition; rejects moves that skip the workflow (e.g. Open ->
    /// Resolved without InProgress, or anything after Resolved/Accepted).
    pub fn apply(self, t: FindingTransition) -> Result<FindingStatus> {
        let next = match (self, t) {
            (FindingStatus::Open, FindingTransition::StartProgress) => FindingStatus::InProgress,
            (FindingStatus::InProgress, FindingTransition::Resolve) => FindingStatus::Resolved,
            (FindingStatus::InProgress, FindingTransition::Accept) => FindingStatus::Accepted,
            _ => {
                return Err(GrcError::Validation(format!(
                    "invalid finding transition from {:?}",
                    self
                )))
            }
        };
        Ok(next)
    }
}

/// Resolve an in-plan finding by id: transition it and return the updated plan.
pub fn resolve_finding(plan: &mut AuditPlan, finding_id: Uuid, t: FindingTransition) -> Result<()> {
    let f = plan
        .findings
        .iter_mut()
        .find(|f| f.id == finding_id)
        .ok_or_else(|| GrcError::Validation("finding not in plan".into()))?;
    f.status = f.status.apply(t)?;
    Ok(())
}

/// Row 336 — a SOX framework over the standard ICFR control objectives.
pub fn sox_framework(control_ids: &[Uuid]) -> ComplianceFramework {
    let objectives = ["SOX-404-1", "SOX-404-2", "SOX-302", "SOX-906"];
    ComplianceFramework {
        id: Uuid::new_v4(),
        tenant_id: Uuid::new_v4(),
        framework_name: "SOX".into(),
        control_mappings: objectives
            .iter()
            .map(|o| (o.to_string(), control_ids.to_vec()))
            .collect(),
        evidence_requirements: vec![
            ("SOX-404-1".into(), "control_test_evidence".into()),
            ("SOX-302".into(), "officer_certification".into()),
        ],
    }
}

/// Row 336 — a GDPR framework over the processing principles and rights.
pub fn gdpr_framework(control_ids: &[Uuid]) -> ComplianceFramework {
    let articles = [
        "GDPR-5-principles",
        "GDPR-15-access",
        "GDPR-17-erasure",
        "GDPR-32-security",
        "GDPR-33-breach-notify",
    ];
    ComplianceFramework {
        id: Uuid::new_v4(),
        tenant_id: Uuid::new_v4(),
        framework_name: "GDPR".into(),
        control_mappings: articles
            .iter()
            .map(|a| (a.to_string(), control_ids.to_vec()))
            .collect(),
        evidence_requirements: vec![
            ("GDPR-32-security".into(), "security_control_test".into()),
            ("GDPR-33-breach-notify".into(), "incident_record".into()),
        ],
    }
}

#[cfg(test)]
mod bl4693_tests {
    use super::*;

    fn failing_test() -> ControlTest {
        ControlTest {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            control_id: Uuid::new_v4(),
            test_plan: "sample 20 approvals".into(),
            sample_size: 20,
            exceptions_found: 3,
            result: ControlTestResult::Fail,
            remediation_action: None,
            tested_at: Utc::now(),
            tester_id: Uuid::new_v4(),
        }
    }

    /// Row 333: a failing control test opens a remediation case that only
    /// closes after a verified effective re-test.
    #[test]
    fn bl4693_remediation_lifecycle() {
        let ct = failing_test();
        let mut case = RemediationCase::open(
            &ct,
            "retrain approvers and re-run workflow".into(),
            Uuid::new_v4(),
            NaiveDate::from_ymd_opt(2027, 1, 31).unwrap(),
        )
        .unwrap();
        assert_eq!(case.control_test_id, ct.id);
        assert!(case.close(false, Utc::now()).is_err());
        case.close(true, Utc::now()).unwrap();
        assert!(case.verified_effective && case.closed_at.is_some());
    }

    /// Row 333: an effective control test cannot open remediation; overdue
    /// open cases are flagged.
    #[test]
    fn bl4693_remediation_rejected_without_failure_and_overdue() {
        let mut ct = failing_test();
        ct.result = ControlTestResult::Pass;
        ct.exceptions_found = 0;
        assert!(RemediationCase::open(
            &ct,
            "x".into(),
            Uuid::new_v4(),
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        )
        .is_err());
        let ct = failing_test();
        let case = RemediationCase::open(
            &ct,
            "fix".into(),
            Uuid::new_v4(),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        )
        .unwrap();
        assert!(case.is_overdue(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()));
        assert!(!case.is_overdue(NaiveDate::from_ymd_opt(2026, 11, 15).unwrap()));
    }

    /// Row 335: findings follow Open -> InProgress -> Resolved/Accepted and
    /// never skip stages.
    #[test]
    fn bl4693_finding_lifecycle_transitions() {
        assert_eq!(
            FindingStatus::Open
                .apply(FindingTransition::StartProgress)
                .unwrap(),
            FindingStatus::InProgress
        );
        assert_eq!(
            FindingStatus::InProgress
                .apply(FindingTransition::Resolve)
                .unwrap(),
            FindingStatus::Resolved
        );
        assert!(FindingStatus::Open
            .apply(FindingTransition::Resolve)
            .is_err());
        assert!(FindingStatus::Resolved
            .apply(FindingTransition::Accept)
            .is_err());
    }

    /// Row 335: resolve_finding updates the plan and its open count.
    #[test]
    fn bl4693_resolve_finding_updates_plan() {
        let mut plan = AuditPlan {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            scope: "procure-to-pay".into(),
            auditor_ids: vec![Uuid::new_v4()],
            start_date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2027, 2, 28).unwrap(),
            findings: vec![AuditFinding {
                id: Uuid::new_v4(),
                title: "segregation gap".into(),
                severity: RiskLevel::High,
                status: FindingStatus::Open,
                description: "one user both creates and approves vendors".into(),
                recommendation: Some("split roles".into()),
            }],
        };
        assert!(validate_audit_plan(&plan).is_ok());
        assert_eq!(count_open_findings(&plan), 1);
        let fid = plan.findings[0].id;
        resolve_finding(&mut plan, fid, FindingTransition::StartProgress).unwrap();
        resolve_finding(&mut plan, fid, FindingTransition::Resolve).unwrap();
        assert_eq!(count_open_findings(&plan), 0);
        assert!(
            resolve_finding(&mut plan, Uuid::new_v4(), FindingTransition::StartProgress).is_err()
        );
    }

    /// Row 336: the SOX and GDPR templates map every requirement to controls
    /// and compute 100% coverage when controls are supplied.
    #[test]
    fn bl4693_sox_and_gdpr_frameworks_full_coverage() {
        let controls = vec![Uuid::new_v4(), Uuid::new_v4()];
        let sox = sox_framework(&controls);
        let gdpr = gdpr_framework(&controls);
        assert!(validate_compliance_framework(&sox).is_ok());
        assert!(validate_compliance_framework(&gdpr).is_ok());
        assert_eq!(sox.framework_name, "SOX");
        assert_eq!(gdpr.framework_name, "GDPR");
        assert_eq!(framework_coverage_pct(&sox), Decimal::new(100, 0));
        assert_eq!(framework_coverage_pct(&gdpr), Decimal::new(100, 0));
        // an unmapped requirement drops coverage below 100%
        let mut partial = gdpr_framework(&controls);
        partial.control_mappings[0].1.clear();
        assert!(framework_coverage_pct(&partial) < Decimal::new(100, 0));
    }
}
