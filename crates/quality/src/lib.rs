//! # sankasi-quality (BL4596)
//!
//! SAP QM equivalent: inspection plans, inspection lots on goods receipt and
//! production, results recording, usage decisions that release or block stock
//! in inventory, and quality notifications.
//!
//! All tables include `tenant_id` and enforce RLS via `sankasi-core` policies.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, QualityError>;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum QualityError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("inventory error: {0}")]
    Inventory(#[from] sankasi_inventory::InventoryError),
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("inspection plan not found: {0}")]
    PlanNotFound(Uuid),
    #[error("inspection lot not found: {0}")]
    LotNotFound(Uuid),
    #[error("characteristic not found: {0}")]
    CharacteristicNotFound(Uuid),
    #[error("notification not found: {0}")]
    NotificationNotFound(Uuid),
    #[error("validation: {0}")]
    Validation(String),
    #[error("lot already decided")]
    LotAlreadyDecided,
    #[error("missing required characteristic: {0}")]
    MissingRequiredCharacteristic(String),
    #[error("duplicate lot for trigger reference: {0}")]
    DuplicateLot(Uuid),
}

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// The type of inspection a plan governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionType {
    GoodsReceipt,
    Production,
    InProcess,
    Final,
}

/// How sample size is determined for an inspection lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplingProcedure {
    Fixed,
    Percentage,
    Aql,
}

/// The kind of measurement a characteristic expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharacteristicType {
    Quantitative,
    Qualitative,
    Attribute,
}

/// What triggered the creation of an inspection lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerType {
    GoodsReceipt,
    ProductionOrder,
    /// BL4646 COVERAGE row 244: source inspection triggered during procurement
    /// (incoming material inspection at supplier or receiving dock).
    SourceInspection,
    /// BL4646 COVERAGE row 245: in-process inspection triggered during production.
    InProcessInspection,
    Manual,
}

impl TriggerType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GoodsReceipt => "goods_receipt",
            Self::ProductionOrder => "production_order",
            Self::SourceInspection => "source_inspection",
            Self::InProcessInspection => "in_process_inspection",
            Self::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "goods_receipt" => Some(Self::GoodsReceipt),
            "production_order" => Some(Self::ProductionOrder),
            "source_inspection" => Some(Self::SourceInspection),
            "in_process_inspection" => Some(Self::InProcessInspection),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// Lifecycle status of an inspection lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotStatus {
    Created,
    InProgress,
    ResultsRecorded,
    Decided,
    Cancelled,
}

/// Disposition decision for an inspected lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageDecisionKind {
    Release,
    Block,
    Scrap,
    Rework,
    ConditionalRelease,
}

/// Type of quality notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationType {
    Complaint,
    Defect,
    CorrectiveAction,
    PreventiveAction,
}

/// Severity level of a quality notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Minor,
    Major,
    Critical,
}

/// Resolution status of a quality notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStatus {
    Open,
    InProgress,
    Resolved,
    Closed,
}

// ---------------------------------------------------------------------------
// Data Model
// ---------------------------------------------------------------------------

/// A reusable template defining what to inspect, how, and pass/fail criteria.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct InspectionPlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub plan_code: String,
    pub name: String,
    pub item_id: Option<Uuid>,
    pub inspection_type: InspectionType,
    pub sampling_procedure: SamplingProcedure,
    pub sample_size: Option<i32>,
    pub sample_percent: Option<Decimal>,
    pub is_active: bool,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One measurable attribute within an inspection plan.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct InspectionCharacteristic {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub sequence: i32,
    pub name: String,
    pub characteristic_type: CharacteristicType,
    pub uom: Option<String>,
    pub lower_limit: Option<Decimal>,
    pub upper_limit: Option<Decimal>,
    pub target_value: Option<Decimal>,
    pub acceptable_values: Option<serde_json::Value>,
    pub is_critical: bool,
    pub required: bool,
}

/// One instance of an inspection triggered by a business event.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct InspectionLot {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub lot_number: String,
    pub plan_id: Uuid,
    pub trigger_type: TriggerType,
    pub trigger_reference_id: Option<Uuid>,
    pub item_id: Uuid,
    pub warehouse_id: Option<Uuid>,
    pub lot_quantity: Decimal,
    pub sample_quantity: Decimal,
    pub status: LotStatus,
    pub inspector_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// Recorded measurement or observation for one characteristic on one lot.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct InspectionResult {
    pub id: Uuid,
    pub lot_id: Uuid,
    pub characteristic_id: Uuid,
    pub measured_value: Option<Decimal>,
    pub qualitative_value: Option<String>,
    pub defect_count: i32,
    pub is_conforming: bool,
    pub recorded_by: Uuid,
    pub recorded_at: DateTime<Utc>,
    pub notes: Option<String>,
}

/// The disposition decision that releases or blocks stock.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct UsageDecision {
    pub id: Uuid,
    pub lot_id: Uuid,
    pub decision: UsageDecisionKind,
    pub released_quantity: Decimal,
    pub blocked_quantity: Decimal,
    pub scrapped_quantity: Decimal,
    pub decided_by: Uuid,
    pub decided_at: DateTime<Utc>,
    pub reason: Option<String>,
    pub inventory_movement_id: Option<Uuid>,
}

/// A non-conformance report linked to a lot, item, or supplier.
#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct QualityNotification {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub notification_number: String,
    pub notification_type: NotificationType,
    pub lot_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub supplier_id: Option<Uuid>,
    pub severity: Severity,
    pub status: NotificationStatus,
    pub description: String,
    pub root_cause: Option<String>,
    pub corrective_action: Option<String>,
    pub assigned_to: Option<Uuid>,
    pub due_date: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

// ---------------------------------------------------------------------------
// Input types for API operations
// ---------------------------------------------------------------------------

/// Input for creating an inspection plan with its characteristics.
#[derive(Debug, Deserialize)]
pub struct CreatePlanInput {
    pub plan_code: String,
    pub name: String,
    pub item_id: Option<Uuid>,
    pub inspection_type: InspectionType,
    pub sampling_procedure: SamplingProcedure,
    pub sample_size: Option<i32>,
    pub sample_percent: Option<Decimal>,
    pub characteristics: Vec<CreateCharacteristicInput>,
}

/// Input for one characteristic within a plan creation request.
#[derive(Debug, Deserialize)]
pub struct CreateCharacteristicInput {
    pub sequence: i32,
    pub name: String,
    pub characteristic_type: CharacteristicType,
    pub uom: Option<String>,
    pub lower_limit: Option<Decimal>,
    pub upper_limit: Option<Decimal>,
    pub target_value: Option<Decimal>,
    pub acceptable_values: Option<Vec<String>>,
    pub is_critical: bool,
    pub required: bool,
}

/// Input for recording inspection results.
#[derive(Debug, Deserialize)]
pub struct RecordResultsInput {
    pub results: Vec<SingleResultInput>,
}

/// One result entry within a batch recording request.
#[derive(Debug, Deserialize)]
pub struct SingleResultInput {
    pub characteristic_id: Uuid,
    pub measured_value: Option<Decimal>,
    pub qualitative_value: Option<String>,
    pub defect_count: i32,
    pub notes: Option<String>,
}

/// Input for making a usage decision on a lot.
#[derive(Debug, Deserialize)]
pub struct UsageDecisionInput {
    pub decision: UsageDecisionKind,
    pub released_quantity: Decimal,
    pub blocked_quantity: Decimal,
    pub scrapped_quantity: Decimal,
    pub reason: Option<String>,
}

/// Input for creating a quality notification.
#[derive(Debug, Deserialize)]
pub struct CreateNotificationInput {
    pub notification_type: NotificationType,
    pub lot_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub supplier_id: Option<Uuid>,
    pub severity: Severity,
    pub description: String,
    pub assigned_to: Option<Uuid>,
    pub due_date: Option<NaiveDate>,
}

// ---------------------------------------------------------------------------
// Core business logic (pure functions, no DB)
// ---------------------------------------------------------------------------

/// Validate that a quantitative result conforms to the characteristic's limits.
/// Returns `true` if the value is within [lower_limit, upper_limit] (inclusive).
/// If both limits are `None`, any value is conforming.
pub fn is_quantitative_conforming(
    value: Decimal,
    lower: Option<Decimal>,
    upper: Option<Decimal>,
) -> bool {
    let above_lower = lower.is_none_or(|l| value >= l);
    let below_upper = upper.is_none_or(|u| value <= u);
    above_lower && below_upper
}

/// Validate that a qualitative result matches one of the acceptable values.
/// If `acceptable` is empty or None, any non-empty value is conforming.
pub fn is_qualitative_conforming(value: &str, acceptable: Option<&[String]>) -> bool {
    match acceptable {
        Some(vals) if !vals.is_empty() => vals.iter().any(|v| v == value),
        _ => !value.is_empty(),
    }
}

/// Compute whether a single result is conforming based on its characteristic type.
pub fn evaluate_conformance(
    char_type: CharacteristicType,
    measured: Option<Decimal>,
    qualitative: Option<&str>,
    lower: Option<Decimal>,
    upper: Option<Decimal>,
    acceptable: Option<&[String]>,
) -> bool {
    match char_type {
        CharacteristicType::Quantitative => {
            measured.is_some_and(|v| is_quantitative_conforming(v, lower, upper))
        }
        CharacteristicType::Qualitative | CharacteristicType::Attribute => {
            qualitative.is_some_and(|v| is_qualitative_conforming(v, acceptable))
        }
    }
}

/// Check whether all required characteristics have results recorded.
/// Returns the names of any missing required characteristics.
pub fn find_missing_required(
    characteristics: &[InspectionCharacteristic],
    recorded_ids: &[Uuid],
) -> Vec<String> {
    characteristics
        .iter()
        .filter(|c| c.required && !recorded_ids.contains(&c.id))
        .map(|c| c.name.clone())
        .collect()
}

/// Determine if a lot is non-conforming due to a critical characteristic failure.
pub fn has_critical_failure(
    results: &[InspectionResult],
    characteristics: &[InspectionCharacteristic],
) -> bool {
    for r in results {
        if !r.is_conforming {
            if let Some(c) = characteristics.iter().find(|c| c.id == r.characteristic_id) {
                if c.is_critical {
                    return true;
                }
            }
        }
    }
    false
}

/// Compute the sample quantity from a lot quantity and sampling procedure.
pub fn compute_sample_quantity(
    lot_qty: Decimal,
    procedure: SamplingProcedure,
    fixed_size: Option<i32>,
    percent: Option<Decimal>,
) -> Decimal {
    match procedure {
        SamplingProcedure::Fixed => Decimal::from(fixed_size.unwrap_or(1)),
        SamplingProcedure::Percentage => {
            let pct = percent.unwrap_or(Decimal::ONE_HUNDRED);
            lot_qty * pct / Decimal::ONE_HUNDRED
        }
        SamplingProcedure::Aql => {
            // AQL sampling uses statistical tables; for now default to 10%
            // as a placeholder until AQL tables are implemented.
            lot_qty * Decimal::new(10, 2)
        }
    }
}

/// Generate a lot number in the format `QL-{YYYYMMDD}-{sequence}`.
pub fn format_lot_number(date: chrono::NaiveDate, sequence: i64) -> String {
    format!("QL-{}-{:04}", date.format("%Y%m%d"), sequence)
}

/// Generate a notification number in the format `QN-{YYYYMMDD}-{sequence}`.
pub fn format_notification_number(date: chrono::NaiveDate, sequence: i64) -> String {
    format!("QN-{}-{:04}", date.format("%Y%m%d"), sequence)
}

/// Determine whether an inspection plan applies to a procurement source inspection
/// (BL4646 COVERAGE row 244 — QM in procurement).
/// Returns true when the plan's inspection type is GoodsReceipt or InProcess and
/// the trigger is SourceInspection, matching SAP QM source inspection at receiving.
pub fn is_source_inspection_plan(plan_type: InspectionType, trigger: TriggerType) -> bool {
    matches!(
        (plan_type, trigger),
        (InspectionType::GoodsReceipt, TriggerType::SourceInspection)
            | (InspectionType::InProcess, TriggerType::SourceInspection)
    )
}

/// Determine whether an inspection plan applies to an in-process production inspection
/// (BL4646 COVERAGE row 245 — QM in production).
/// Returns true when the plan's inspection type is InProcess or Production and
/// the trigger is InProcessInspection or ProductionOrder.
pub fn is_process_inspection_plan(plan_type: InspectionType, trigger: TriggerType) -> bool {
    matches!(
        (plan_type, trigger),
        (InspectionType::InProcess, TriggerType::InProcessInspection)
            | (InspectionType::Production, TriggerType::ProductionOrder)
            | (InspectionType::InProcess, TriggerType::ProductionOrder)
    )
}

/// Select applicable inspection plans for a given trigger from a list of active plans
/// (BL4646 COVERAGE rows 244 + 245).
pub fn select_applicable_plans(
    plans: &[InspectionPlan],
    trigger: TriggerType,
) -> Vec<&InspectionPlan> {
    plans
        .iter()
        .filter(|p| match trigger {
            TriggerType::SourceInspection => is_source_inspection_plan(p.inspection_type, trigger),
            TriggerType::InProcessInspection | TriggerType::ProductionOrder => {
                is_process_inspection_plan(p.inspection_type, trigger)
            }
            TriggerType::GoodsReceipt => {
                matches!(p.inspection_type, InspectionType::GoodsReceipt)
            }
            TriggerType::Manual => true,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 241: Quality certificates (CoA generation)
// ---------------------------------------------------------------------------

/// Type of quality certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateType {
    /// Certificate of Analysis — lab results for a specific batch/lot.
    CertificateOfAnalysis,
    /// Certificate of Conformance — confirms product meets specification.
    CertificateOfConformance,
    /// Material Test Report — raw material test results.
    MaterialTestReport,
    /// First Article Inspection Report.
    FirstArticleInspection,
}

impl CertificateType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CertificateOfAnalysis => "certificate_of_analysis",
            Self::CertificateOfConformance => "certificate_of_conformance",
            Self::MaterialTestReport => "material_test_report",
            Self::FirstArticleInspection => "first_article_inspection",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "certificate_of_analysis" => Some(Self::CertificateOfAnalysis),
            "certificate_of_conformance" => Some(Self::CertificateOfConformance),
            "material_test_report" => Some(Self::MaterialTestReport),
            "first_article_inspection" => Some(Self::FirstArticleInspection),
            _ => None,
        }
    }
}

/// Status of a quality certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateStatus {
    Draft,
    Approved,
    Issued,
    Revoked,
    Expired,
}

impl CertificateStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Issued => "issued",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft" => Some(Self::Draft),
            "approved" => Some(Self::Approved),
            "issued" => Some(Self::Issued),
            "revoked" => Some(Self::Revoked),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }
}

/// Input for creating a quality certificate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCertificateInput {
    pub certificate_number: String,
    pub certificate_type: CertificateType,
    pub lot_id: Option<Uuid>,
    pub item_code: Option<String>,
    pub batch_number: Option<String>,
    pub issued_date: NaiveDate,
    pub expiry_date: Option<NaiveDate>,
    pub specification_reference: Option<String>,
    pub results_summary: serde_json::Value,
    pub notes: Option<String>,
}

/// Validate a certificate input.
pub fn validate_certificate_input(input: &CreateCertificateInput) -> Result<()> {
    if input.certificate_number.is_empty() {
        return Err(QualityError::Validation(
            "certificate_number is required".into(),
        ));
    }
    if let Some(expiry) = input.expiry_date {
        if expiry <= input.issued_date {
            return Err(QualityError::Validation(
                "expiry_date must be after issued_date".into(),
            ));
        }
    }
    Ok(())
}

/// A single result line for CoA generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoaResultLine {
    pub characteristic_name: String,
    pub measured_value: Option<Decimal>,
    pub qualitative_value: Option<String>,
    pub conforming: bool,
}

/// Generate a CoA text representation from inspection results.
/// Returns a simple formatted string suitable for printing or PDF embedding.
pub fn generate_coa_text(
    certificate_number: &str,
    item_code: Option<&str>,
    batch_number: Option<&str>,
    issued_date: NaiveDate,
    results: &[CoaResultLine],
) -> String {
    let mut out = String::new();
    out.push_str("CERTIFICATE OF ANALYSIS\n");
    out.push_str("=======================\n\n");
    out.push_str(&format!("Certificate No: {}\n", certificate_number));
    if let Some(item) = item_code {
        out.push_str(&format!("Item Code:      {}\n", item));
    }
    if let Some(batch) = batch_number {
        out.push_str(&format!("Batch Number:   {}\n", batch));
    }
    out.push_str(&format!("Date Issued:    {}\n\n", issued_date));
    out.push_str("RESULTS\n-------\n");
    for r in results {
        let value = match (&r.measured_value, &r.qualitative_value) {
            (Some(qv), _) => format!("{:.4}", qv),
            (_, Some(ql)) => ql.clone(),
            (None, None) => "N/A".to_string(),
        };
        let conforming = if r.conforming { "PASS" } else { "FAIL" };
        out.push_str(&format!(
            "  {:<30} {:>12}  [{}]\n",
            r.characteristic_name, value, conforming
        ));
    }
    out
}

/// Determine valid next statuses for a certificate state machine.
pub fn valid_certificate_transitions(current: CertificateStatus) -> &'static [CertificateStatus] {
    match current {
        CertificateStatus::Draft => &[CertificateStatus::Approved],
        CertificateStatus::Approved => &[CertificateStatus::Issued, CertificateStatus::Draft],
        CertificateStatus::Issued => &[CertificateStatus::Revoked, CertificateStatus::Expired],
        CertificateStatus::Revoked => &[],
        CertificateStatus::Expired => &[],
    }
}

/// Check whether a certificate status transition is valid.
pub fn can_transition_certificate(from: CertificateStatus, to: CertificateStatus) -> bool {
    valid_certificate_transitions(from).contains(&to)
}

/// DDL for quality certificates table. Idempotent.
pub const QUALITY_CERTIFICATES_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS quality_certificate (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    certificate_number TEXT NOT NULL,
    certificate_type TEXT NOT NULL CHECK (certificate_type IN (
        'certificate_of_analysis','certificate_of_conformance',
        'material_test_report','first_article_inspection')),
    lot_id UUID,
    item_code TEXT,
    batch_number TEXT,
    issued_date DATE NOT NULL,
    expiry_date DATE,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN (
        'draft','approved','issued','revoked','expired')),
    approved_by UUID,
    specification_reference TEXT,
    results_summary JSONB NOT NULL DEFAULT '{}',
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, certificate_number)
);
CREATE INDEX IF NOT EXISTS idx_quality_certificate_tenant ON quality_certificate (tenant_id);
CREATE INDEX IF NOT EXISTS idx_quality_certificate_lot ON quality_certificate (lot_id);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn test_quantitative_within_limits_is_conforming() {
        assert!(is_quantitative_conforming(
            Decimal::new(50, 0),
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0))
        ));
    }

    #[test]
    fn test_quantitative_below_lower_is_nonconforming() {
        assert!(!is_quantitative_conforming(
            Decimal::new(5, 0),
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0))
        ));
    }

    #[test]
    fn test_quantitative_above_upper_is_nonconforming() {
        assert!(!is_quantitative_conforming(
            Decimal::new(150, 0),
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0))
        ));
    }

    #[test]
    fn test_quantitative_no_limits_is_conforming() {
        assert!(is_quantitative_conforming(Decimal::new(999, 0), None, None));
    }

    #[test]
    fn test_quantitative_at_boundary_is_conforming() {
        assert!(is_quantitative_conforming(
            Decimal::new(10, 0),
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0))
        ));
        assert!(is_quantitative_conforming(
            Decimal::new(100, 0),
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0))
        ));
    }

    #[test]
    fn test_qualitative_matching_acceptable_is_conforming() {
        let acceptable = vec!["pass".to_string(), "ok".to_string()];
        assert!(is_qualitative_conforming("pass", Some(&acceptable)));
    }

    #[test]
    fn test_qualitative_not_matching_is_nonconforming() {
        let acceptable = vec!["pass".to_string(), "ok".to_string()];
        assert!(!is_qualitative_conforming("fail", Some(&acceptable)));
    }

    #[test]
    fn test_qualitative_empty_acceptable_any_nonempty_conforms() {
        assert!(is_qualitative_conforming("anything", None));
        assert!(is_qualitative_conforming("anything", Some(&[])));
    }

    #[test]
    fn test_qualitative_empty_value_is_nonconforming() {
        assert!(!is_qualitative_conforming("", None));
    }

    #[test]
    fn test_find_missing_required_returns_unrecorded_names() {
        let chars = vec![
            InspectionCharacteristic {
                id: Uuid::nil(),
                plan_id: Uuid::nil(),
                sequence: 1,
                name: "Tensile Strength".into(),
                characteristic_type: CharacteristicType::Quantitative,
                uom: Some("MPa".into()),
                lower_limit: Some(Decimal::new(100, 0)),
                upper_limit: Some(Decimal::new(500, 0)),
                target_value: None,
                acceptable_values: None,
                is_critical: true,
                required: true,
            },
            InspectionCharacteristic {
                id: Uuid::from_u128(1),
                plan_id: Uuid::nil(),
                sequence: 2,
                name: "Color".into(),
                characteristic_type: CharacteristicType::Qualitative,
                uom: None,
                lower_limit: None,
                upper_limit: None,
                target_value: None,
                acceptable_values: None,
                is_critical: false,
                required: true,
            },
            InspectionCharacteristic {
                id: Uuid::from_u128(2),
                plan_id: Uuid::nil(),
                sequence: 3,
                name: "Surface Finish".into(),
                characteristic_type: CharacteristicType::Attribute,
                uom: None,
                lower_limit: None,
                upper_limit: None,
                target_value: None,
                acceptable_values: None,
                is_critical: false,
                required: false,
            },
        ];
        // Only Tensile Strength recorded
        let recorded = vec![Uuid::nil()];
        let missing = find_missing_required(&chars, &recorded);
        assert_eq!(missing, vec!["Color"]);
    }

    #[test]
    fn test_find_missing_required_empty_when_all_recorded() {
        let chars = vec![InspectionCharacteristic {
            id: Uuid::nil(),
            plan_id: Uuid::nil(),
            sequence: 1,
            name: "Width".into(),
            characteristic_type: CharacteristicType::Quantitative,
            uom: Some("mm".into()),
            lower_limit: Some(Decimal::new(10, 0)),
            upper_limit: Some(Decimal::new(20, 0)),
            target_value: None,
            acceptable_values: None,
            is_critical: false,
            required: true,
        }];
        let recorded = vec![Uuid::nil()];
        assert!(find_missing_required(&chars, &recorded).is_empty());
    }

    #[test]
    fn test_has_critical_failure_detects_critical_nonconformance() {
        let chars = vec![InspectionCharacteristic {
            id: Uuid::nil(),
            plan_id: Uuid::nil(),
            sequence: 1,
            name: "Critical Dim".into(),
            characteristic_type: CharacteristicType::Quantitative,
            uom: None,
            lower_limit: None,
            upper_limit: None,
            target_value: None,
            acceptable_values: None,
            is_critical: true,
            required: true,
        }];
        let results = vec![InspectionResult {
            id: Uuid::nil(),
            lot_id: Uuid::nil(),
            characteristic_id: Uuid::nil(),
            measured_value: Some(Decimal::new(999, 0)),
            qualitative_value: None,
            defect_count: 1,
            is_conforming: false,
            recorded_by: Uuid::nil(),
            recorded_at: Utc::now(),
            notes: None,
        }];
        assert!(has_critical_failure(&results, &chars));
    }

    #[test]
    fn test_has_critical_failure_ignores_noncritical_nonconformance() {
        let chars = vec![InspectionCharacteristic {
            id: Uuid::nil(),
            plan_id: Uuid::nil(),
            sequence: 1,
            name: "Cosmetic".into(),
            characteristic_type: CharacteristicType::Attribute,
            uom: None,
            lower_limit: None,
            upper_limit: None,
            target_value: None,
            acceptable_values: None,
            is_critical: false,
            required: false,
        }];
        let results = vec![InspectionResult {
            id: Uuid::nil(),
            lot_id: Uuid::nil(),
            characteristic_id: Uuid::nil(),
            measured_value: None,
            qualitative_value: Some("scratch".into()),
            defect_count: 1,
            is_conforming: false,
            recorded_by: Uuid::nil(),
            recorded_at: Utc::now(),
            notes: None,
        }];
        assert!(!has_critical_failure(&results, &chars));
    }

    #[test]
    fn test_compute_sample_quantity_fixed() {
        let qty = compute_sample_quantity(
            Decimal::new(1000, 0),
            SamplingProcedure::Fixed,
            Some(50),
            None,
        );
        assert_eq!(qty, Decimal::new(50, 0));
    }

    #[test]
    fn test_compute_sample_quantity_percentage() {
        let qty = compute_sample_quantity(
            Decimal::new(1000, 0),
            SamplingProcedure::Percentage,
            None,
            Some(Decimal::new(10, 0)),
        );
        assert_eq!(qty, Decimal::new(100, 0));
    }

    #[test]
    fn test_format_lot_number() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(format_lot_number(date, 42), "QL-20261206-0042");
    }

    #[test]
    fn test_format_notification_number() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        assert_eq!(format_notification_number(date, 7), "QN-20260115-0007");
    }

    #[test]
    fn test_evaluate_conformance_quantitative() {
        assert!(evaluate_conformance(
            CharacteristicType::Quantitative,
            Some(Decimal::new(50, 0)),
            None,
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0)),
            None,
        ));
        assert!(!evaluate_conformance(
            CharacteristicType::Quantitative,
            Some(Decimal::new(5, 0)),
            None,
            Some(Decimal::new(10, 0)),
            Some(Decimal::new(100, 0)),
            None,
        ));
    }

    #[test]
    fn test_evaluate_conformance_qualitative() {
        let acceptable = vec!["good".to_string(), "acceptable".to_string()];
        assert!(evaluate_conformance(
            CharacteristicType::Qualitative,
            None,
            Some("good"),
            None,
            None,
            Some(&acceptable),
        ));
        assert!(!evaluate_conformance(
            CharacteristicType::Qualitative,
            None,
            Some("bad"),
            None,
            None,
            Some(&acceptable),
        ));
    }

    /// BL4646 COVERAGE row 244: source inspection plan matching for procurement.
    #[test]
    fn bl4646_source_inspection_plan_matching() {
        assert!(is_source_inspection_plan(
            InspectionType::GoodsReceipt,
            TriggerType::SourceInspection
        ));
        assert!(is_source_inspection_plan(
            InspectionType::InProcess,
            TriggerType::SourceInspection
        ));
        // Production type does not match source inspection trigger.
        assert!(!is_source_inspection_plan(
            InspectionType::Production,
            TriggerType::SourceInspection
        ));
        // GoodsReceipt type with GoodsReceipt trigger is not source inspection.
        assert!(!is_source_inspection_plan(
            InspectionType::GoodsReceipt,
            TriggerType::GoodsReceipt
        ));
    }

    /// BL4646 COVERAGE row 245: process inspection plan matching for production.
    #[test]
    fn bl4646_process_inspection_plan_matching() {
        assert!(is_process_inspection_plan(
            InspectionType::InProcess,
            TriggerType::InProcessInspection
        ));
        assert!(is_process_inspection_plan(
            InspectionType::Production,
            TriggerType::ProductionOrder
        ));
        assert!(is_process_inspection_plan(
            InspectionType::InProcess,
            TriggerType::ProductionOrder
        ));
        // GoodsReceipt type does not match production triggers.
        assert!(!is_process_inspection_plan(
            InspectionType::GoodsReceipt,
            TriggerType::ProductionOrder
        ));
    }

    /// BL4646 COVERAGE rows 244+245: select_applicable_plans filters correctly.
    #[test]
    fn bl4646_select_applicable_plans_filters() {
        let plans = vec![
            InspectionPlan {
                id: Uuid::nil(),
                tenant_id: Uuid::nil(),
                plan_code: "GR-001".into(),
                name: "GR Plan".into(),
                item_id: None,
                inspection_type: InspectionType::GoodsReceipt,
                sampling_procedure: SamplingProcedure::Fixed,
                sample_size: Some(1),
                sample_percent: None,
                is_active: true,
                version: 1,
                created_at: chrono::Utc::now(),
                updated_at: chrono::Utc::now(),
            },
            InspectionPlan {
                id: Uuid::from_u128(1),
                tenant_id: Uuid::nil(),
                plan_code: "PROD-001".into(),
                name: "Production Plan".into(),
                item_id: None,
                inspection_type: InspectionType::Production,
                sampling_procedure: SamplingProcedure::Fixed,
                sample_size: Some(1),
                sample_percent: None,
                is_active: true,
                version: 1,
                created_at: chrono::Utc::now(),
                updated_at: chrono::Utc::now(),
            },
            InspectionPlan {
                id: Uuid::from_u128(2),
                tenant_id: Uuid::nil(),
                plan_code: "IP-001".into(),
                name: "InProcess Plan".into(),
                item_id: None,
                inspection_type: InspectionType::InProcess,
                sampling_procedure: SamplingProcedure::Fixed,
                sample_size: Some(1),
                sample_percent: None,
                is_active: true,
                version: 1,
                created_at: chrono::Utc::now(),
                updated_at: chrono::Utc::now(),
            },
        ];

        // Source inspection should match GR and InProcess plans.
        let source = select_applicable_plans(&plans, TriggerType::SourceInspection);
        assert_eq!(source.len(), 2);

        // Production order should match Production and InProcess plans.
        let prod = select_applicable_plans(&plans, TriggerType::ProductionOrder);
        assert_eq!(prod.len(), 2);

        // Goods receipt should match only GR plan.
        let gr = select_applicable_plans(&plans, TriggerType::GoodsReceipt);
        assert_eq!(gr.len(), 1);
        assert_eq!(gr[0].name, "GR Plan");

        // Manual trigger matches all plans.
        let manual = select_applicable_plans(&plans, TriggerType::Manual);
        assert_eq!(manual.len(), 3);
    }

    /// BL4646 COVERAGE row 244: TriggerType round-trips through as_str/parse.
    #[test]
    fn bl4646_trigger_type_round_trip() {
        for t in [
            TriggerType::GoodsReceipt,
            TriggerType::ProductionOrder,
            TriggerType::SourceInspection,
            TriggerType::InProcessInspection,
            TriggerType::Manual,
        ] {
            assert_eq!(TriggerType::parse(t.as_str()), Some(t));
        }
        assert_eq!(TriggerType::parse("unknown"), None);
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 241: Quality certificates (CoA generation) tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_certificate_type_round_trip() {
        for t in [
            CertificateType::CertificateOfAnalysis,
            CertificateType::CertificateOfConformance,
            CertificateType::MaterialTestReport,
            CertificateType::FirstArticleInspection,
        ] {
            assert_eq!(CertificateType::parse(t.as_str()), Some(t));
        }
        assert_eq!(CertificateType::parse("unknown"), None);
    }

    #[test]
    fn bl4650_certificate_status_round_trip() {
        for s in [
            CertificateStatus::Draft,
            CertificateStatus::Approved,
            CertificateStatus::Issued,
            CertificateStatus::Revoked,
            CertificateStatus::Expired,
        ] {
            assert_eq!(CertificateStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(CertificateStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_certificate_input_valid() {
        let input = CreateCertificateInput {
            certificate_number: "COA-001".into(),
            certificate_type: CertificateType::CertificateOfAnalysis,
            lot_id: None,
            item_code: Some("MAT-100".into()),
            batch_number: Some("BATCH-2027-001".into()),
            issued_date: NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            expiry_date: Some(NaiveDate::from_ymd_opt(2028, 3, 15).unwrap()),
            specification_reference: Some("ISO 9001".into()),
            results_summary: serde_json::json!({}),
            notes: None,
        };
        assert!(validate_certificate_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_certificate_rejects_expiry_before_issue() {
        let input = CreateCertificateInput {
            certificate_number: "COA-002".into(),
            certificate_type: CertificateType::CertificateOfAnalysis,
            lot_id: None,
            item_code: None,
            batch_number: None,
            issued_date: NaiveDate::from_ymd_opt(2028, 3, 15).unwrap(),
            expiry_date: Some(NaiveDate::from_ymd_opt(2027, 3, 15).unwrap()),
            specification_reference: None,
            results_summary: serde_json::json!({}),
            notes: None,
        };
        assert!(validate_certificate_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_certificate_rejects_empty_number() {
        let input = CreateCertificateInput {
            certificate_number: String::new(),
            certificate_type: CertificateType::CertificateOfAnalysis,
            lot_id: None,
            item_code: None,
            batch_number: None,
            issued_date: NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            expiry_date: None,
            specification_reference: None,
            results_summary: serde_json::json!({}),
            notes: None,
        };
        assert!(validate_certificate_input(&input).is_err());
    }

    #[test]
    fn bl4650_generate_coa_text_contains_results() {
        let results = vec![
            CoaResultLine {
                characteristic_name: "pH".into(),
                measured_value: Some(Decimal::new(720, 2)),
                qualitative_value: None,
                conforming: true,
            },
            CoaResultLine {
                characteristic_name: "Color".into(),
                measured_value: None,
                qualitative_value: Some("White".into()),
                conforming: true,
            },
        ];
        let text = generate_coa_text(
            "COA-TEST",
            Some("MAT-100"),
            Some("BATCH-001"),
            NaiveDate::from_ymd_opt(2027, 3, 15).unwrap(),
            &results,
        );
        assert!(text.contains("CERTIFICATE OF ANALYSIS"));
        assert!(text.contains("COA-TEST"));
        assert!(text.contains("MAT-100"));
        assert!(text.contains("BATCH-001"));
        assert!(text.contains("pH"));
        assert!(text.contains("Color"));
        assert!(text.contains("PASS"));
    }

    #[test]
    fn bl4650_certificate_state_machine_valid_transitions() {
        assert!(can_transition_certificate(
            CertificateStatus::Draft,
            CertificateStatus::Approved
        ));
        assert!(can_transition_certificate(
            CertificateStatus::Approved,
            CertificateStatus::Issued
        ));
        assert!(can_transition_certificate(
            CertificateStatus::Issued,
            CertificateStatus::Revoked
        ));
        assert!(can_transition_certificate(
            CertificateStatus::Issued,
            CertificateStatus::Expired
        ));
    }

    #[test]
    fn bl4650_certificate_state_machine_invalid_transitions() {
        assert!(!can_transition_certificate(
            CertificateStatus::Revoked,
            CertificateStatus::Issued
        ));
        assert!(!can_transition_certificate(
            CertificateStatus::Expired,
            CertificateStatus::Draft
        ));
        assert!(!can_transition_certificate(
            CertificateStatus::Draft,
            CertificateStatus::Issued
        ));
    }

    #[test]
    fn bl4650_quality_certificates_schema_sql_embedded() {
        assert!(QUALITY_CERTIFICATES_SCHEMA_SQL.contains("quality_certificate"));
        assert!(QUALITY_CERTIFICATES_SCHEMA_SQL.contains("certificate_of_analysis"));
        assert!(QUALITY_CERTIFICATES_SCHEMA_SQL.contains("certificate_number"));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #244: QM in procurement (source inspection)
// ---------------------------------------------------------------------------

/// Result of a source inspection for an incoming purchase order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceInspectionResult {
    Accepted,
    Rejected,
    ConditionalAcceptance,
}

/// A source inspection record tied to a purchase order line.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInspection {
    pub id: Uuid,
    pub tenant_id: Uuid,
    purchase_order_number: String,
    material_number: String,
    vendor_id: Uuid,
    sample_size: u32,
    defects_found: u32,
    result: SourceInspectionResult,
    inspector_notes: Option<String>,
    inspected_at: DateTime<Utc>,
}

/// Determine inspection result based on AQL sampling: reject if defect rate exceeds threshold.
pub fn evaluate_source_inspection(
    inspection: &SourceInspection,
    aql_threshold_pct: f64,
) -> SourceInspectionResult {
    if inspection.sample_size == 0 {
        return SourceInspectionResult::Rejected;
    }
    let defect_rate = (inspection.defects_found as f64 / inspection.sample_size as f64) * 100.0;
    if defect_rate <= aql_threshold_pct {
        SourceInspectionResult::Accepted
    } else if defect_rate <= aql_threshold_pct * 2.0 {
        SourceInspectionResult::ConditionalAcceptance
    } else {
        SourceInspectionResult::Rejected
    }
}

/// Check whether a vendor is blocked from receiving due to repeated rejections.
pub fn is_vendor_blocked(recent_inspections: &[SourceInspection], max_rejections: usize) -> bool {
    let rejection_count = recent_inspections
        .iter()
        .filter(|i| i.result == SourceInspectionResult::Rejected)
        .count();
    rejection_count >= max_rejections
}

#[cfg(test)]
mod bl4646_qm_procurement_tests {
    use super::*;

    fn make_inspection(sample: u32, defects: u32) -> SourceInspection {
        SourceInspection {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            purchase_order_number: "PO-001".into(),
            material_number: "MAT-001".into(),
            vendor_id: Uuid::new_v4(),
            sample_size: sample,
            defects_found: defects,
            result: SourceInspectionResult::Accepted, // placeholder
            inspector_notes: None,
            inspected_at: Utc::now(),
        }
    }

    #[test]
    fn bl4646_accepted_within_aql() {
        let insp = make_inspection(100, 1);
        assert_eq!(
            evaluate_source_inspection(&insp, 2.5),
            SourceInspectionResult::Accepted
        );
    }

    #[test]
    fn bl4646_conditional_above_aql_within_double() {
        let insp = make_inspection(100, 4); // 4% > 2.5% but <= 5%
        assert_eq!(
            evaluate_source_inspection(&insp, 2.5),
            SourceInspectionResult::ConditionalAcceptance
        );
    }

    #[test]
    fn bl4646_rejected_above_double_aql() {
        let insp = make_inspection(100, 8); // 8% > 5%
        assert_eq!(
            evaluate_source_inspection(&insp, 2.5),
            SourceInspectionResult::Rejected
        );
    }

    #[test]
    fn bl4646_zero_sample_rejected() {
        let insp = make_inspection(0, 0);
        assert_eq!(
            evaluate_source_inspection(&insp, 2.5),
            SourceInspectionResult::Rejected
        );
    }

    #[test]
    fn bl4646_vendor_blocked_after_max_rejections() {
        let inspections = vec![
            make_inspection(100, 10),
            make_inspection(100, 10),
            make_inspection(100, 10),
        ];
        // All have result=Accepted placeholder; override for test
        let mut with_results: Vec<SourceInspection> = inspections
            .into_iter()
            .map(|mut i| {
                i.result = SourceInspectionResult::Rejected;
                i
            })
            .collect();
        assert!(is_vendor_blocked(&with_results, 3));
        with_results.pop();
        assert!(!is_vendor_blocked(&with_results, 3));
    }
}

// ---------------------------------------------------------------------------
// BL4696 COVERAGE row #243: Stability studies
// ---------------------------------------------------------------------------

/// One protocol time-point sample of a stability study.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StabilityTimePoint {
    /// Months from batch release: 0, 3, 6, 9, 12, 24, 36.
    pub months: u32,
    pub tested: bool,
    pub passed: Option<bool>,
}

/// Condition arm of a study (e.g. 25C/60%RH long-term, 40C/75%RH accelerated).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StabilityArm {
    pub condition: String,
    pub time_points: Vec<StabilityTimePoint>,
}

/// A stability study for a material batch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StabilityStudy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub material_id: Uuid,
    pub batch_number: String,
    /// Required protocol months; every arm must cover all of them.
    pub protocol_months: Vec<u32>,
    pub arms: Vec<StabilityArm>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StabilityError {
    EmptyBatchNumber,
    NoArms,
    ProtocolNotCovered,
    UnfinishedTimePoints,
    FailedTimePoint,
}

impl std::fmt::Display for StabilityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyBatchNumber => write!(f, "batch number must not be empty"),
            Self::NoArms => write!(f, "study must have at least one condition arm"),
            Self::ProtocolNotCovered => write!(f, "an arm does not cover every protocol month"),
            Self::UnfinishedTimePoints => {
                write!(f, "covered time points are not all tested and passed")
            }
            Self::FailedTimePoint => write!(f, "a tested time point failed"),
        }
    }
}

impl std::error::Error for StabilityError {}

/// Validate the study structure: batch number, at least one arm, and every
/// arm covering all protocol months.
pub fn validate_stability_study(s: &StabilityStudy) -> std::result::Result<(), StabilityError> {
    if s.batch_number.trim().is_empty() {
        return Err(StabilityError::EmptyBatchNumber);
    }
    if s.arms.is_empty() {
        return Err(StabilityError::NoArms);
    }
    for arm in &s.arms {
        for m in &s.protocol_months {
            if !arm.time_points.iter().any(|tp| tp.months == *m) {
                return Err(StabilityError::ProtocolNotCovered);
            }
        }
    }
    Ok(())
}

/// Study conclusion so far: passed only when every covered time point in
/// every arm is tested and passed; any failure fails the study; pending
/// points give Pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StabilityConclusion {
    Passed,
    Failed,
    Pending,
}

pub fn stability_conclusion(
    s: &StabilityStudy,
) -> std::result::Result<StabilityConclusion, StabilityError> {
    validate_stability_study(s)?;
    let mut pending = false;
    for arm in &s.arms {
        for tp in &arm.time_points {
            if !s.protocol_months.contains(&tp.months) {
                continue;
            }
            match (tp.tested, tp.passed) {
                (true, Some(false)) => return Err(StabilityError::FailedTimePoint),
                (true, Some(true)) => {}
                _ => pending = true,
            }
        }
    }
    if pending {
        Ok(StabilityConclusion::Pending)
    } else {
        Ok(StabilityConclusion::Passed)
    }
}

#[cfg(test)]
mod bl4696_stability_tests {
    use super::*;

    fn study() -> StabilityStudy {
        StabilityStudy {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            batch_number: "SB-2026-01".into(),
            protocol_months: vec![0, 3, 6],
            arms: vec![
                StabilityArm {
                    condition: "25C/60RH".into(),
                    time_points: vec![
                        StabilityTimePoint {
                            months: 0,
                            tested: true,
                            passed: Some(true),
                        },
                        StabilityTimePoint {
                            months: 3,
                            tested: true,
                            passed: Some(true),
                        },
                        StabilityTimePoint {
                            months: 6,
                            tested: false,
                            passed: None,
                        },
                    ],
                },
                StabilityArm {
                    condition: "40C/75RH accelerated".into(),
                    time_points: vec![
                        StabilityTimePoint {
                            months: 0,
                            tested: true,
                            passed: Some(true),
                        },
                        StabilityTimePoint {
                            months: 3,
                            tested: true,
                            passed: Some(true),
                        },
                        StabilityTimePoint {
                            months: 6,
                            tested: false,
                            passed: None,
                        },
                    ],
                },
            ],
        }
    }

    /// BL4696 row 243: a complete study passes; an unfinished one is pending.
    #[test]
    fn bl4696_stability_conclusion_passed_and_pending() {
        let s = study();
        assert_eq!(stability_conclusion(&s), Ok(StabilityConclusion::Pending));
        let mut done = study();
        for arm in &mut done.arms {
            for tp in &mut arm.time_points {
                tp.tested = true;
                tp.passed = Some(true);
            }
        }
        assert_eq!(stability_conclusion(&done), Ok(StabilityConclusion::Passed));
    }

    /// BL4696 row 243: a failed time point and a missing protocol month are caught.
    #[test]
    fn bl4696_stability_failure_and_protocol_gaps() {
        let mut s = study();
        s.arms[0].time_points[1].passed = Some(false);
        assert_eq!(
            stability_conclusion(&s),
            Err(StabilityError::FailedTimePoint)
        );
        let mut s = study();
        s.arms[1].time_points.retain(|tp| tp.months != 6);
        assert_eq!(
            validate_stability_study(&s),
            Err(StabilityError::ProtocolNotCovered)
        );
        let mut s = study();
        s.batch_number = "".into();
        assert_eq!(
            validate_stability_study(&s),
            Err(StabilityError::EmptyBatchNumber)
        );
        let mut s = study();
        s.arms.clear();
        assert_eq!(validate_stability_study(&s), Err(StabilityError::NoArms));
    }
}

// ---------------------------------------------------------------------------
// BL4826 — COVERAGE rows 239/240/244/245/241. Rows 244/245 (QM in
// procurement / production) build on the existing trigger-to-plan matching
// (BL4646) with an end-to-end inspection-lot creation flow per business
// trigger; row 240 adds the notification lifecycle state machine; row 241
// wires the certificate (CoA) to a lot's usage decision. All pure functions
// exercised by tests named in docs/COVERAGE.md.
// ---------------------------------------------------------------------------

/// The lifecycle of a quality notification (BL4826 row 240): open → in
/// progress → resolved → closed, with skipping and reopening forbidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationTransitionError;

impl std::fmt::Display for NotificationTransitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid notification status transition")
    }
}

pub fn can_transition_notification(from: NotificationStatus, to: NotificationStatus) -> bool {
    matches!(
        (from, to),
        (NotificationStatus::Open, NotificationStatus::InProgress)
            | (NotificationStatus::InProgress, NotificationStatus::Resolved)
            | (NotificationStatus::Resolved, NotificationStatus::Closed)
            | (NotificationStatus::Resolved, NotificationStatus::InProgress)
    )
}

pub fn transition_notification(
    current: NotificationStatus,
    target: NotificationStatus,
) -> std::result::Result<NotificationStatus, NotificationTransitionError> {
    if can_transition_notification(current, target) {
        Ok(target)
    } else {
        Err(NotificationTransitionError)
    }
}

/// The outcome of creating an inspection lot for a business trigger
/// (BL4826 rows 239/244/245): which plan matched, and the sample size the
/// plan's sampling procedure demands for the received lot quantity.
pub struct CreatedInspectionLot {
    pub plan_id: Uuid,
    pub sample_quantity: Decimal,
}

/// Create an inspection lot for a trigger event (goods receipt from
/// procurement, production order confirmation): select the applicable plan,
/// compute the sample quantity, and check the lot is consistent
/// (BL4826 rows 239/244/245). Errors when no plan applies or the quantity is
/// non-positive.
pub fn create_inspection_lot_for_trigger(
    plans: &[InspectionPlan],
    trigger: TriggerType,
    lot_quantity: Decimal,
) -> std::result::Result<CreatedInspectionLot, String> {
    if lot_quantity <= Decimal::ZERO {
        return Err("lot quantity must be positive".into());
    }
    let plan = select_applicable_plans(plans, trigger)
        .into_iter()
        .next()
        .ok_or_else(|| format!("no inspection plan applies to trigger {trigger:?}"))?;
    let sample = compute_sample_quantity(
        lot_quantity,
        plan.sampling_procedure,
        plan.sample_size,
        plan.sample_percent,
    );
    Ok(CreatedInspectionLot {
        plan_id: plan.id,
        sample_quantity: sample,
    })
}

/// A certificate of analysis bound to an inspection lot's usage decision
/// (BL4826 row 241): a released lot may carry a CoA, a blocked lot may not.
pub fn certificate_allowed_for_decision(decision: UsageDecisionKind) -> bool {
    matches!(
        decision,
        UsageDecisionKind::Release | UsageDecisionKind::ConditionalRelease
    )
}

#[cfg(test)]
mod bl4826_quality_tests {
    use super::*;

    fn plan(id: u128, itype: InspectionType, proc: SamplingProcedure) -> InspectionPlan {
        InspectionPlan {
            id: Uuid::from_u128(id),
            tenant_id: Uuid::new_v4(),
            plan_code: format!("P{id}"),
            name: format!("plan {id}"),
            item_id: None,
            inspection_type: itype,
            sampling_procedure: proc,
            sample_size: None,
            sample_percent: None,
            is_active: true,
            version: 1,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn bl4826_notification_lifecycle_valid_and_invalid_transitions() {
        // the happy path
        assert!(
            transition_notification(NotificationStatus::Open, NotificationStatus::InProgress)
                .is_ok()
        );
        assert!(transition_notification(
            NotificationStatus::InProgress,
            NotificationStatus::Resolved
        )
        .is_ok());
        assert!(
            transition_notification(NotificationStatus::Resolved, NotificationStatus::Closed)
                .is_ok()
        );
        // reopen a resolved notification
        assert!(transition_notification(
            NotificationStatus::Resolved,
            NotificationStatus::InProgress
        )
        .is_ok());
        // skipping steps is invalid
        assert!(
            transition_notification(NotificationStatus::Open, NotificationStatus::Resolved)
                .is_err()
        );
        assert!(
            transition_notification(NotificationStatus::Open, NotificationStatus::Closed).is_err()
        );
        assert!(transition_notification(
            NotificationStatus::InProgress,
            NotificationStatus::Closed
        )
        .is_err());
        // closed is terminal
        assert!(transition_notification(
            NotificationStatus::Closed,
            NotificationStatus::InProgress
        )
        .is_err());
    }

    #[test]
    fn bl4826_inspection_lot_created_for_goods_receipt_procurement_trigger() {
        let plans = vec![
            plan(1, InspectionType::InProcess, SamplingProcedure::Fixed),
            plan(2, InspectionType::GoodsReceipt, SamplingProcedure::Fixed),
        ];
        let lot = create_inspection_lot_for_trigger(
            &plans,
            TriggerType::GoodsReceipt,
            Decimal::new(500, 0),
        )
        .unwrap();
        assert_eq!(
            lot.plan_id,
            Uuid::from_u128(2),
            "the goods-receipt plan matched, not the in-process one"
        );
        assert!(lot.sample_quantity > Decimal::ZERO && lot.sample_quantity <= Decimal::new(500, 0));
    }

    #[test]
    fn bl4826_inspection_lot_created_for_production_trigger_and_rejects_bad_input() {
        let plans = [plan(
            3,
            InspectionType::Production,
            SamplingProcedure::Percentage,
        )];
        let mut p = plans[0].clone();
        p.sample_percent = Some(Decimal::new(10, 0));
        let plans = [p];
        let lot = create_inspection_lot_for_trigger(
            &plans,
            TriggerType::ProductionOrder,
            Decimal::new(200, 0),
        )
        .unwrap();
        assert_eq!(lot.sample_quantity, Decimal::new(20, 0), "10% of 200");
        // no plan for this trigger
        assert!(create_inspection_lot_for_trigger(
            &plans,
            TriggerType::GoodsReceipt,
            Decimal::new(1, 0)
        )
        .is_err());
        // non-positive quantity
        assert!(create_inspection_lot_for_trigger(
            &plans,
            TriggerType::ProductionOrder,
            Decimal::ZERO
        )
        .is_err());
    }

    #[test]
    fn bl4826_certificate_only_with_releasing_decision() {
        assert!(certificate_allowed_for_decision(UsageDecisionKind::Release));
        assert!(certificate_allowed_for_decision(
            UsageDecisionKind::ConditionalRelease
        ));
        assert!(!certificate_allowed_for_decision(UsageDecisionKind::Block));
        assert!(!certificate_allowed_for_decision(UsageDecisionKind::Scrap));
    }
}
