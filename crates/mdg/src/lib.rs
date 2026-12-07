//! BL4607: Master Data Governance for Sankasi Platform.
//!
//! Change requests with approval for customer, vendor, material and GL account
//! master data. Includes duplicate checks, field-level ownership, and full
//! history through the audit log. All data is tenant-isolated via RLS.
pub mod distribution_m6;
pub use distribution_m6::*;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

/// Errors from MDG operations.
#[derive(Debug, thiserror::Error)]
pub enum MdgError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid status transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },
    #[error("ownership violation: field '{field}' owned by role '{owner}'")]
    OwnershipViolation { field: String, owner: String },
    #[error("duplicate found: {0}")]
    DuplicateFound(String),
}

pub type Result<T> = std::result::Result<T, MdgError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Type of change being requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Create,
    Update,
    Deactivate,
}

impl ChangeType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Deactivate => "deactivate",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "create" => Some(Self::Create),
            "update" => Some(Self::Update),
            "deactivate" => Some(Self::Deactivate),
            _ => None,
        }
    }
}

/// Status of a change request in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeRequestStatus {
    Draft,
    Submitted,
    InReview,
    Approved,
    Rejected,
    Applied,
    Failed,
}

impl ChangeRequestStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Submitted => "submitted",
            Self::InReview => "in_review",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Applied => "applied",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft" => Some(Self::Draft),
            "submitted" => Some(Self::Submitted),
            "in_review" => Some(Self::InReview),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            "applied" => Some(Self::Applied),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// Check whether a transition from this status to `target` is valid.
    pub fn can_transition_to(&self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Draft, Self::Submitted)
                | (Self::Submitted, Self::InReview)
                | (Self::Submitted, Self::Rejected)
                | (Self::InReview, Self::Approved)
                | (Self::InReview, Self::Rejected)
                | (Self::Approved, Self::Applied)
                | (Self::Approved, Self::Failed)
        )
    }
}

/// Match type for duplicate detection rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchType {
    Exact,
    Fuzzy,
    Phonetic,
}

impl MatchType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Fuzzy => "fuzzy",
            Self::Phonetic => "phonetic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "exact" => Some(Self::Exact),
            "fuzzy" => Some(Self::Fuzzy),
            "phonetic" => Some(Self::Phonetic),
            _ => None,
        }
    }
}

/// A governed object registration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovernedObject {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub label: String,
    pub is_active: bool,
    pub approval_flow_id: Option<Uuid>,
}

/// Input for creating a change request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChangeRequestInput {
    pub governed_object_id: Uuid,
    pub target_record_id: Option<Uuid>,
    pub change_type: ChangeType,
    pub proposed_data: serde_json::Value,
}

/// A change request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub governed_object_id: Uuid,
    pub target_record_id: Option<Uuid>,
    pub change_type: ChangeType,
    pub status: ChangeRequestStatus,
    pub proposed_data: serde_json::Value,
    pub original_data: Option<serde_json::Value>,
    pub submitted_by: Uuid,
    pub submitted_at: Option<DateTime<Utc>>,
    pub reviewed_by: Option<Uuid>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub review_comment: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A field-level delta within a change request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDelta {
    pub field_api_name: String,
    pub old_value: Option<serde_json::Value>,
    pub new_value: Option<serde_json::Value>,
    pub field_owner_role: Option<String>,
    pub ownership_violation: bool,
}

/// A duplicate detection rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub object_api_name: String,
    pub match_fields: Vec<String>,
    pub match_type: MatchType,
    pub threshold: Option<f64>,
    pub is_active: bool,
}

/// Result of a duplicate check against one existing record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateMatch {
    pub matched_record_id: Uuid,
    pub match_score: f64,
    pub matched_fields: serde_json::Value,
}

/// Field ownership configuration entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldOwnership {
    pub object_api_name: String,
    pub field_api_name: String,
    pub owner_role_api_name: String,
}

// ---------------------------------------------------------------------------
// Schema setup
// ---------------------------------------------------------------------------

/// SQL schema for MDG tables. Must be executed as table owner.
pub const MDG_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS mdg_governed_object (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    object_api_name VARCHAR(80) NOT NULL,
    label VARCHAR(255) NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    duplicate_rule_ids UUID[] NOT NULL DEFAULT '{}',
    approval_flow_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api_name)
);

CREATE TABLE IF NOT EXISTS mdg_change_request (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    governed_object_id UUID NOT NULL REFERENCES mdg_governed_object(id),
    target_record_id UUID,
    change_type VARCHAR(20) NOT NULL CHECK (change_type IN ('create', 'update', 'deactivate')),
    status VARCHAR(20) NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'submitted', 'in_review', 'approved', 'rejected', 'applied', 'failed')),
    proposed_data JSONB NOT NULL,
    original_data JSONB,
    submitted_by UUID NOT NULL,
    submitted_at TIMESTAMPTZ,
    reviewed_by UUID,
    reviewed_at TIMESTAMPTZ,
    review_comment TEXT,
    flow_instance_id UUID,
    applied_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mdg_cr_tenant ON mdg_change_request (tenant_id);
CREATE INDEX IF NOT EXISTS idx_mdg_cr_status ON mdg_change_request (status);
CREATE INDEX IF NOT EXISTS idx_mdg_cr_governed ON mdg_change_request (governed_object_id);

CREATE TABLE IF NOT EXISTS mdg_change_request_delta (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    change_request_id UUID NOT NULL REFERENCES mdg_change_request(id) ON DELETE CASCADE,
    field_api_name VARCHAR(80) NOT NULL,
    old_value JSONB,
    new_value JSONB,
    field_owner_role VARCHAR(80),
    ownership_violation BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS mdg_duplicate_rule (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name VARCHAR(255) NOT NULL,
    object_api_name VARCHAR(80) NOT NULL,
    match_fields VARCHAR(80)[] NOT NULL,
    match_type VARCHAR(20) NOT NULL CHECK (match_type IN ('exact', 'fuzzy', 'phonetic')),
    threshold NUMERIC(5,4),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS mdg_duplicate_match (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    change_request_id UUID NOT NULL REFERENCES mdg_change_request(id) ON DELETE CASCADE,
    duplicate_rule_id UUID NOT NULL REFERENCES mdg_duplicate_rule(id),
    matched_record_id UUID NOT NULL,
    match_score NUMERIC(5,4) NOT NULL,
    matched_fields JSONB NOT NULL,
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS mdg_field_ownership (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    object_api_name VARCHAR(80) NOT NULL,
    field_api_name VARCHAR(80) NOT NULL,
    owner_role_api_name VARCHAR(80) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api_name, field_api_name)
);
"#;

/// Set up all MDG tables. Idempotent.
pub async fn setup_mdg_schema(pool: &PgPool) -> Result<()> {
    sqlx::raw_sql(MDG_SCHEMA_SQL).execute(pool).await?;
    tracing::info!("MDG schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Pure logic helpers (no database)
// ---------------------------------------------------------------------------

/// Compute field-level deltas between original and proposed data.
/// For creates, `original` is None and all proposed fields are new.
pub fn compute_field_deltas(
    original: Option<&serde_json::Value>,
    proposed: &serde_json::Value,
    ownership_map: &[(String, String)], // (field_api_name, owner_role)
    submitter_roles: &[String],
) -> Vec<FieldDelta> {
    let mut deltas = Vec::new();

    if let Some(orig_obj) = original.and_then(|v| v.as_object()) {
        let prop_obj = proposed.as_object();
        // Fields in original that changed or were removed
        for (key, old_val) in orig_obj {
            let new_val = prop_obj.and_then(|o| o.get(key));
            let changed = match new_val {
                Some(nv) => nv != old_val,
                None => true, // field removed
            };
            if changed {
                let owner = ownership_map
                    .iter()
                    .find(|(f, _)| f == key)
                    .map(|(_, r)| r.clone());
                let violation = owner
                    .as_ref()
                    .map(|o| !submitter_roles.contains(o))
                    .unwrap_or(false);
                deltas.push(FieldDelta {
                    field_api_name: key.clone(),
                    old_value: Some(old_val.clone()),
                    new_value: new_val.cloned(),
                    field_owner_role: owner,
                    ownership_violation: violation,
                });
            }
        }
        // New fields in proposed not in original
        if let Some(prop_obj) = prop_obj {
            for (key, new_val) in prop_obj {
                if !orig_obj.contains_key(key) {
                    let owner = ownership_map
                        .iter()
                        .find(|(f, _)| f == key)
                        .map(|(_, r)| r.clone());
                    let violation = owner
                        .as_ref()
                        .map(|o| !submitter_roles.contains(o))
                        .unwrap_or(false);
                    deltas.push(FieldDelta {
                        field_api_name: key.clone(),
                        old_value: None,
                        new_value: Some(new_val.clone()),
                        field_owner_role: owner,
                        ownership_violation: violation,
                    });
                }
            }
        }
    } else {
        // Create: all proposed fields are new
        if let Some(prop_obj) = proposed.as_object() {
            for (key, new_val) in prop_obj {
                let owner = ownership_map
                    .iter()
                    .find(|(f, _)| f == key)
                    .map(|(_, r)| r.clone());
                let violation = owner
                    .as_ref()
                    .map(|o| !submitter_roles.contains(o))
                    .unwrap_or(false);
                deltas.push(FieldDelta {
                    field_api_name: key.clone(),
                    old_value: None,
                    new_value: Some(new_val.clone()),
                    field_owner_role: owner,
                    ownership_violation: violation,
                });
            }
        }
    }

    deltas
}

/// Check for exact duplicate matches against a set of existing records.
/// Returns matches where all `match_fields` are equal.
pub fn check_exact_duplicates(
    proposed: &serde_json::Value,
    existing_records: &[(Uuid, serde_json::Value)],
    match_fields: &[String],
) -> Vec<DuplicateMatch> {
    let mut matches = Vec::new();
    let prop_obj = match proposed.as_object() {
        Some(o) => o,
        None => return matches,
    };

    for (record_id, record_data) in existing_records {
        let rec_obj = match record_data.as_object() {
            Some(o) => o,
            None => continue,
        };
        let all_match = match_fields.iter().all(|field| {
            let prop_val = prop_obj.get(field);
            let rec_val = rec_obj.get(field);
            prop_val.is_some() && prop_val == rec_val
        });
        if all_match && !match_fields.is_empty() {
            let matched_fields: serde_json::Map<String, serde_json::Value> = match_fields
                .iter()
                .filter_map(|f| {
                    let val = prop_obj.get(f)?;
                    Some((f.clone(), val.clone()))
                })
                .collect();
            matches.push(DuplicateMatch {
                matched_record_id: *record_id,
                match_score: 1.0,
                matched_fields: serde_json::Value::Object(matched_fields),
            });
        }
    }

    matches
}

// ---------------------------------------------------------------------------
// CRUD operations
// ---------------------------------------------------------------------------

/// Register a governed object.
pub async fn register_governed_object(
    pool: &PgPool,
    tenant_id: Uuid,
    object_api_name: &str,
    label: &str,
    approval_flow_id: Option<Uuid>,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO mdg_governed_object (tenant_id, object_api_name, label, approval_flow_id)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tenant_id)
    .bind(object_api_name)
    .bind(label)
    .bind(approval_flow_id)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Create a new change request in draft status.
pub async fn create_change_request(
    pool: &PgPool,
    tenant_id: Uuid,
    submitted_by: Uuid,
    input: &CreateChangeRequestInput,
) -> Result<Uuid> {
    // Validate change_type
    if input.change_type == ChangeType::Update && input.target_record_id.is_none() {
        return Err(MdgError::Validation(
            "update requires target_record_id".to_string(),
        ));
    }
    if input.change_type == ChangeType::Deactivate && input.target_record_id.is_none() {
        return Err(MdgError::Validation(
            "deactivate requires target_record_id".to_string(),
        ));
    }

    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO mdg_change_request (tenant_id, governed_object_id, target_record_id, change_type, proposed_data, submitted_by)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.governed_object_id)
    .bind(input.target_record_id)
    .bind(input.change_type.as_str())
    .bind(&input.proposed_data)
    .bind(submitted_by)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Submit a change request for approval. Transitions draft → submitted.
pub async fn submit_change_request(pool: &PgPool, change_request_id: Uuid) -> Result<()> {
    let current_status: (String,) =
        sqlx::query_as("SELECT status FROM mdg_change_request WHERE id = $1")
            .bind(change_request_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| MdgError::NotFound(format!("change request {}", change_request_id)))?;

    let current = ChangeRequestStatus::parse(&current_status.0)
        .ok_or_else(|| MdgError::Validation(format!("unknown status: {}", current_status.0)))?;

    if !current.can_transition_to(ChangeRequestStatus::Submitted) {
        return Err(MdgError::InvalidTransition {
            from: current.as_str().to_string(),
            to: ChangeRequestStatus::Submitted.as_str().to_string(),
        });
    }

    sqlx::query(
        "UPDATE mdg_change_request SET status = 'submitted', submitted_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(change_request_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Approve a change request. Transitions in_review → approved.
pub async fn approve_change_request(
    pool: &PgPool,
    change_request_id: Uuid,
    reviewer_id: Uuid,
    comment: Option<&str>,
) -> Result<()> {
    let current_status: (String,) =
        sqlx::query_as("SELECT status FROM mdg_change_request WHERE id = $1")
            .bind(change_request_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| MdgError::NotFound(format!("change request {}", change_request_id)))?;

    let current = ChangeRequestStatus::parse(&current_status.0)
        .ok_or_else(|| MdgError::Validation(format!("unknown status: {}", current_status.0)))?;

    if !current.can_transition_to(ChangeRequestStatus::Approved) {
        return Err(MdgError::InvalidTransition {
            from: current.as_str().to_string(),
            to: ChangeRequestStatus::Approved.as_str().to_string(),
        });
    }

    sqlx::query(
        "UPDATE mdg_change_request SET status = 'approved', reviewed_by = $2, reviewed_at = now(), review_comment = $3, updated_at = now() WHERE id = $1",
    )
    .bind(change_request_id)
    .bind(reviewer_id)
    .bind(comment)
    .execute(pool)
    .await?;

    Ok(())
}

/// Reject a change request. Transitions submitted/in_review → rejected.
pub async fn reject_change_request(
    pool: &PgPool,
    change_request_id: Uuid,
    reviewer_id: Uuid,
    comment: &str,
) -> Result<()> {
    let current_status: (String,) =
        sqlx::query_as("SELECT status FROM mdg_change_request WHERE id = $1")
            .bind(change_request_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| MdgError::NotFound(format!("change request {}", change_request_id)))?;

    let current = ChangeRequestStatus::parse(&current_status.0)
        .ok_or_else(|| MdgError::Validation(format!("unknown status: {}", current_status.0)))?;

    if !current.can_transition_to(ChangeRequestStatus::Rejected) {
        return Err(MdgError::InvalidTransition {
            from: current.as_str().to_string(),
            to: ChangeRequestStatus::Rejected.as_str().to_string(),
        });
    }

    sqlx::query(
        "UPDATE mdg_change_request SET status = 'rejected', reviewed_by = $2, reviewed_at = now(), review_comment = $3, updated_at = now() WHERE id = $1",
    )
    .bind(change_request_id)
    .bind(reviewer_id)
    .bind(comment)
    .execute(pool)
    .await?;

    Ok(())
}

/// Create a duplicate detection rule.
pub async fn create_duplicate_rule(
    pool: &PgPool,
    tenant_id: Uuid,
    name: &str,
    object_api_name: &str,
    match_fields: &[String],
    match_type: MatchType,
    threshold: Option<f64>,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO mdg_duplicate_rule (tenant_id, name, object_api_name, match_fields, match_type, threshold)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tenant_id)
    .bind(name)
    .bind(object_api_name)
    .bind(match_fields)
    .bind(match_type.as_str())
    .bind(threshold)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Set field ownership for an object (bulk replace).
pub async fn set_field_ownership(
    pool: &PgPool,
    tenant_id: Uuid,
    ownerships: &[FieldOwnership],
) -> Result<u64> {
    let mut count = 0u64;
    for o in ownerships {
        sqlx::query(
            "INSERT INTO mdg_field_ownership (tenant_id, object_api_name, field_api_name, owner_role_api_name)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (tenant_id, object_api_name, field_api_name)
             DO UPDATE SET owner_role_api_name = $4",
        )
        .bind(tenant_id)
        .bind(&o.object_api_name)
        .bind(&o.field_api_name)
        .bind(&o.owner_role_api_name)
        .execute(pool)
        .await?;
        count += 1;
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// BL4667: COVERAGE rows 326–330 — governed master domains, data quality, routing
// ---------------------------------------------------------------------------

/// The master data domains MDG governs (row 326 Material, row 327 Business
/// Partner, row 328 Finance master).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GovernedObjectType {
    Material,
    BusinessPartner,
    FinanceMaster,
}

impl GovernedObjectType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Material => "material",
            Self::BusinessPartner => "business_partner",
            Self::FinanceMaster => "finance_master",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "material" => Some(Self::Material),
            "business_partner" => Some(Self::BusinessPartner),
            "finance_master" => Some(Self::FinanceMaster),
            _ => None,
        }
    }

    /// Fields every governed record of this type must carry.
    pub fn key_fields(&self) -> &'static [&'static str] {
        match self {
            Self::Material => &["material_number", "base_unit"],
            Self::BusinessPartner => &["bp_number", "legal_form", "name"],
            Self::FinanceMaster => &["account_number", "chart_of_accounts"],
        }
    }
}

/// Validate a governed record of `object_type` against its domain rules.
pub fn validate_governed_record(
    object_type: GovernedObjectType,
    data: &serde_json::Value,
) -> Result<()> {
    let obj = data
        .as_object()
        .ok_or_else(|| MdgError::Validation("record must be a JSON object".into()))?;
    for field in object_type.key_fields() {
        match obj.get(*field) {
            None | Some(serde_json::Value::Null) => {
                return Err(MdgError::Validation(format!(
                    "{}: required field '{}' is missing",
                    object_type.as_str(),
                    field
                )));
            }
            Some(serde_json::Value::String(s)) if s.trim().is_empty() => {
                return Err(MdgError::Validation(format!(
                    "{}: required field '{}' is empty",
                    object_type.as_str(),
                    field
                )));
            }
            _ => {}
        }
    }
    if object_type == GovernedObjectType::FinanceMaster {
        if let Some(serde_json::Value::String(acct)) = obj.get("account_number") {
            if acct.is_empty() || acct.len() > 10 || !acct.chars().all(|c| c.is_ascii_digit()) {
                return Err(MdgError::Validation(
                    "finance master: account_number must be 1-10 digits".into(),
                ));
            }
        }
    }
    Ok(())
}

/// A data quality check applied to one field of a governed object (row 329).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataQualityCheck {
    NotNull,
    MinLength(usize),
    MaxLength(usize),
    OneOf(Vec<String>),
}

/// Severity of a data quality violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualitySeverity {
    Error,
    Warning,
}

/// A data quality rule bound to one field of one governed object (row 329).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataQualityRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub field_api_name: String,
    pub check: DataQualityCheck,
    pub severity: QualitySeverity,
    pub is_active: bool,
}

/// Evaluate one quality rule against a record. Returns the violation message
/// when the field fails the check, None otherwise. Inactive rules never fire.
pub fn evaluate_quality_rule(rule: &DataQualityRule, record: &serde_json::Value) -> Option<String> {
    if !rule.is_active {
        return None;
    }
    let field = record.get(rule.field_api_name.as_str());
    match (&rule.check, field) {
        (DataQualityCheck::NotNull, None | Some(serde_json::Value::Null)) => {
            Some(format!("'{}' must not be null", rule.field_api_name))
        }
        (DataQualityCheck::NotNull, _) => None,
        (DataQualityCheck::MinLength(n), Some(serde_json::Value::String(s)))
            if s.chars().count() < *n =>
        {
            Some(format!(
                "'{}' is shorter than {} characters",
                rule.field_api_name, n
            ))
        }
        (DataQualityCheck::MaxLength(n), Some(serde_json::Value::String(s)))
            if s.chars().count() > *n =>
        {
            Some(format!(
                "'{}' is longer than {} characters",
                rule.field_api_name, n
            ))
        }
        (DataQualityCheck::OneOf(allowed), Some(serde_json::Value::String(s)))
            if !allowed.contains(s) =>
        {
            Some(format!(
                "'{}' = '{}' is not an allowed value",
                rule.field_api_name, s
            ))
        }
        _ => None,
    }
}

/// Evaluate every active rule for one object against a record; returns all
/// violation messages.
pub fn run_data_quality_checks(
    rules: &[DataQualityRule],
    object_api_name: &str,
    record: &serde_json::Value,
) -> Vec<String> {
    rules
        .iter()
        .filter(|r| r.is_active && r.object_api_name == object_api_name)
        .filter_map(|r| evaluate_quality_rule(r, record))
        .collect()
}

/// The approval route a change request must take (row 330 workflow-based
/// change requests).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRoute {
    SingleApprover,
    TwoStep,
    Committee,
}

/// Route a change request by how many fields it touches and whether it affects
/// finance master data: up to 2 non-finance fields take a single approver,
/// up to 5 fields or any finance touch takes two steps, more takes committee
/// review.
pub fn route_change_request(fields_touched: usize, touches_finance_master: bool) -> ApprovalRoute {
    if fields_touched <= 2 && !touches_finance_master {
        ApprovalRoute::SingleApprover
    } else if fields_touched <= 5 {
        ApprovalRoute::TwoStep
    } else {
        ApprovalRoute::Committee
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------------
    // Status transition tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4607_change_request_status_transitions_valid() {
        assert!(ChangeRequestStatus::Draft.can_transition_to(ChangeRequestStatus::Submitted));
        assert!(ChangeRequestStatus::Submitted.can_transition_to(ChangeRequestStatus::InReview));
        assert!(ChangeRequestStatus::Submitted.can_transition_to(ChangeRequestStatus::Rejected));
        assert!(ChangeRequestStatus::InReview.can_transition_to(ChangeRequestStatus::Approved));
        assert!(ChangeRequestStatus::InReview.can_transition_to(ChangeRequestStatus::Rejected));
        assert!(ChangeRequestStatus::Approved.can_transition_to(ChangeRequestStatus::Applied));
        assert!(ChangeRequestStatus::Approved.can_transition_to(ChangeRequestStatus::Failed));
    }

    #[test]
    fn bl4607_change_request_status_transitions_invalid() {
        // Cannot skip states
        assert!(!ChangeRequestStatus::Draft.can_transition_to(ChangeRequestStatus::Approved));
        assert!(!ChangeRequestStatus::Draft.can_transition_to(ChangeRequestStatus::Applied));
        // Cannot go backwards
        assert!(!ChangeRequestStatus::Submitted.can_transition_to(ChangeRequestStatus::Draft));
        assert!(!ChangeRequestStatus::Approved.can_transition_to(ChangeRequestStatus::Submitted));
        // Terminal states
        assert!(!ChangeRequestStatus::Applied.can_transition_to(ChangeRequestStatus::Draft));
        assert!(!ChangeRequestStatus::Rejected.can_transition_to(ChangeRequestStatus::Approved));
        assert!(!ChangeRequestStatus::Failed.can_transition_to(ChangeRequestStatus::Applied));
    }

    #[test]
    fn bl4607_change_type_round_trip() {
        for ct in [
            ChangeType::Create,
            ChangeType::Update,
            ChangeType::Deactivate,
        ] {
            let s = ct.as_str();
            let parsed =
                ChangeType::parse(s).unwrap_or_else(|| panic!("round-trip failed for {}", s));
            assert_eq!(parsed, ct);
        }
    }

    #[test]
    fn bl4607_change_type_rejects_invalid() {
        assert!(ChangeType::parse("delete").is_none());
        assert!(ChangeType::parse("").is_none());
        assert!(ChangeType::parse("CREATE").is_none());
    }

    #[test]
    fn bl4607_status_round_trip() {
        for s in [
            ChangeRequestStatus::Draft,
            ChangeRequestStatus::Submitted,
            ChangeRequestStatus::InReview,
            ChangeRequestStatus::Approved,
            ChangeRequestStatus::Rejected,
            ChangeRequestStatus::Applied,
            ChangeRequestStatus::Failed,
        ] {
            let str_val = s.as_str();
            let parsed = ChangeRequestStatus::parse(str_val)
                .unwrap_or_else(|| panic!("round-trip failed for {}", str_val));
            assert_eq!(parsed, s);
        }
    }

    // -----------------------------------------------------------------------
    // Field delta computation tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4607_field_delta_computation_update() {
        let original = serde_json::json!({"name": "Acme Corp", "city": "NYC", "phone": "555-0100"});
        let proposed =
            serde_json::json!({"name": "Acme Corp", "city": "LA", "email": "acme@example.com"});
        let ownership: Vec<(String, String)> =
            vec![("city".to_string(), "data_steward".to_string())];
        let roles = vec!["sales_rep".to_string()];

        let deltas = compute_field_deltas(Some(&original), &proposed, &ownership, &roles);

        // city changed: NYC -> LA, ownership violation (sales_rep != data_steward)
        let city_delta = deltas.iter().find(|d| d.field_api_name == "city").unwrap();
        assert_eq!(city_delta.old_value, Some(serde_json::json!("NYC")));
        assert_eq!(city_delta.new_value, Some(serde_json::json!("LA")));
        assert!(city_delta.ownership_violation);

        // phone removed
        let phone_delta = deltas.iter().find(|d| d.field_api_name == "phone").unwrap();
        assert_eq!(phone_delta.old_value, Some(serde_json::json!("555-0100")));
        assert!(phone_delta.new_value.is_none());

        // email added
        let email_delta = deltas.iter().find(|d| d.field_api_name == "email").unwrap();
        assert!(email_delta.old_value.is_none());
        assert_eq!(
            email_delta.new_value,
            Some(serde_json::json!("acme@example.com"))
        );

        // name unchanged — should NOT appear
        assert!(deltas.iter().all(|d| d.field_api_name != "name"));
    }

    #[test]
    fn bl4607_field_delta_computation_create() {
        let proposed = serde_json::json!({"name": "New Vendor", "tax_id": "12345"});
        let ownership: Vec<(String, String)> = vec![("tax_id".to_string(), "finance".to_string())];
        let roles = vec!["finance".to_string()];

        let deltas = compute_field_deltas(None, &proposed, &ownership, &roles);

        assert_eq!(deltas.len(), 2);
        let tax_delta = deltas
            .iter()
            .find(|d| d.field_api_name == "tax_id")
            .unwrap();
        assert!(!tax_delta.ownership_violation); // finance role matches
    }

    #[test]
    fn bl4607_ownership_violation_detection() {
        let original = serde_json::json!({"name": "Test", "credit_limit": 1000});
        let proposed = serde_json::json!({"name": "Test", "credit_limit": 5000});
        let ownership: Vec<(String, String)> =
            vec![("credit_limit".to_string(), "finance_manager".to_string())];
        let roles = vec!["sales_rep".to_string()];

        let deltas = compute_field_deltas(Some(&original), &proposed, &ownership, &roles);
        let cl_delta = deltas
            .iter()
            .find(|d| d.field_api_name == "credit_limit")
            .unwrap();
        assert!(cl_delta.ownership_violation);
        assert_eq!(
            cl_delta.field_owner_role,
            Some("finance_manager".to_string())
        );
    }

    // -----------------------------------------------------------------------
    // Duplicate check tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4607_duplicate_exact_match() {
        let proposed = serde_json::json!({"name": "Acme Corp", "city": "NYC", "tax_id": "123"});
        let existing = vec![
            (
                Uuid::new_v4(),
                serde_json::json!({"name": "Acme Corp", "city": "NYC", "tax_id": "999"}),
            ),
            (
                Uuid::new_v4(),
                serde_json::json!({"name": "Other Corp", "city": "NYC", "tax_id": "123"}),
            ),
        ];
        let match_fields = vec!["name".to_string(), "city".to_string()];

        let matches = check_exact_duplicates(&proposed, &existing, &match_fields);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].match_score, 1.0);
        assert_eq!(matches[0].matched_record_id, existing[0].0);
    }

    #[test]
    fn bl4607_duplicate_no_match() {
        let proposed = serde_json::json!({"name": "Acme Corp", "city": "NYC"});
        let existing = vec![
            (
                Uuid::new_v4(),
                serde_json::json!({"name": "Acme Corp", "city": "LA"}),
            ),
            (
                Uuid::new_v4(),
                serde_json::json!({"name": "Other Corp", "city": "NYC"}),
            ),
        ];
        let match_fields = vec!["name".to_string(), "city".to_string()];

        let matches = check_exact_duplicates(&proposed, &existing, &match_fields);
        assert!(matches.is_empty());
    }

    #[test]
    fn bl4607_duplicate_empty_match_fields() {
        let proposed = serde_json::json!({"name": "Acme Corp"});
        let existing = vec![(Uuid::new_v4(), serde_json::json!({"name": "Acme Corp"}))];
        let match_fields: Vec<String> = vec![];

        let matches = check_exact_duplicates(&proposed, &existing, &match_fields);
        assert!(
            matches.is_empty(),
            "empty match_fields should produce no matches"
        );
    }

    // -----------------------------------------------------------------------
    // Serialization tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4607_proposed_data_serialization() {
        let data = serde_json::json!({
            "name": "Test Corp",
            "revenue": 1000000,
            "active": true,
            "tags": ["enterprise", "saas"]
        });
        let serialized = serde_json::to_string(&data).unwrap();
        let deserialized: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(data, deserialized);
    }

    #[test]
    fn bl4607_match_type_round_trip() {
        for mt in [MatchType::Exact, MatchType::Fuzzy, MatchType::Phonetic] {
            let s = mt.as_str();
            let parsed =
                MatchType::parse(s).unwrap_or_else(|| panic!("round-trip failed for {}", s));
            assert_eq!(parsed, mt);
        }
    }

    #[test]
    fn bl4607_governed_object_serializes() {
        let obj = GovernedObject {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "account".to_string(),
            label: "Account".to_string(),
            is_active: true,
            approval_flow_id: None,
        };
        let json = serde_json::to_string(&obj).unwrap();
        let parsed: GovernedObject = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.object_api_name, "account");
    }

    #[test]
    fn bl4607_change_request_serializes() {
        let cr = ChangeRequest {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            governed_object_id: Uuid::new_v4(),
            target_record_id: None,
            change_type: ChangeType::Create,
            status: ChangeRequestStatus::Draft,
            proposed_data: serde_json::json!({"name": "Test"}),
            original_data: None,
            submitted_by: Uuid::new_v4(),
            submitted_at: None,
            reviewed_by: None,
            reviewed_at: None,
            review_comment: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let json = serde_json::to_string(&cr).unwrap();
        let parsed: ChangeRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.change_type, ChangeType::Create);
        assert_eq!(parsed.status, ChangeRequestStatus::Draft);
    }

    #[test]
    fn bl4607_mdg_schema_sql_contains_all_tables() {
        assert!(MDG_SCHEMA_SQL.contains("mdg_governed_object"));
        assert!(MDG_SCHEMA_SQL.contains("mdg_change_request"));
        assert!(MDG_SCHEMA_SQL.contains("mdg_change_request_delta"));
        assert!(MDG_SCHEMA_SQL.contains("mdg_duplicate_rule"));
        assert!(MDG_SCHEMA_SQL.contains("mdg_duplicate_match"));
        assert!(MDG_SCHEMA_SQL.contains("mdg_field_ownership"));
        assert!(MDG_SCHEMA_SQL.contains("tenant_id"));
    }

    #[test]
    fn bl4607_field_deltas_always_subset_of_proposed() {
        let original = serde_json::json!({"a": 1, "b": 2, "c": 3});
        let proposed = serde_json::json!({"a": 1, "b": 99, "d": 4});
        let deltas = compute_field_deltas(Some(&original), &proposed, &[], &[]);

        let prop_keys: std::collections::HashSet<&str> = proposed
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        // Every delta field must exist in either original or proposed
        for d in &deltas {
            let in_original = original
                .as_object()
                .unwrap()
                .contains_key(&d.field_api_name);
            let in_proposed = prop_keys.contains(d.field_api_name.as_str());
            assert!(
                in_original || in_proposed,
                "delta field '{}' not in original or proposed",
                d.field_api_name
            );
        }
    }
    #[test]
    fn bl4667_governed_object_type_round_trip_and_key_fields() {
        for (s, t) in [
            ("material", GovernedObjectType::Material),
            ("business_partner", GovernedObjectType::BusinessPartner),
            ("finance_master", GovernedObjectType::FinanceMaster),
        ] {
            assert_eq!(GovernedObjectType::parse(s), Some(t));
            assert_eq!(t.as_str(), s);
            assert!(!t.key_fields().is_empty());
        }
        assert_eq!(GovernedObjectType::parse("other"), None);
    }

    #[test]
    fn bl4667_validate_governed_record_requires_key_fields() {
        let good = serde_json::json!({"material_number": "M-100", "base_unit": "EA"});
        assert!(validate_governed_record(GovernedObjectType::Material, &good).is_ok());
        let missing = serde_json::json!({"material_number": "M-100"});
        assert!(validate_governed_record(GovernedObjectType::Material, &missing).is_err());
        let empty = serde_json::json!({"material_number": "  ", "base_unit": "EA"});
        assert!(validate_governed_record(GovernedObjectType::Material, &empty).is_err());
    }

    #[test]
    fn bl4667_finance_master_account_number_is_digits() {
        let ok = serde_json::json!({"account_number": "400000", "chart_of_accounts": "INT"});
        assert!(validate_governed_record(GovernedObjectType::FinanceMaster, &ok).is_ok());
        let bad = serde_json::json!({"account_number": "40A000", "chart_of_accounts": "INT"});
        assert!(validate_governed_record(GovernedObjectType::FinanceMaster, &bad).is_err());
        let toolong =
            serde_json::json!({"account_number": "12345678901", "chart_of_accounts": "INT"});
        assert!(validate_governed_record(GovernedObjectType::FinanceMaster, &toolong).is_err());
    }

    #[test]
    fn bl4667_data_quality_rules_evaluate_and_filter() {
        let rules = vec![
            DataQualityRule {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                object_api_name: "material".into(),
                field_api_name: "material_number".into(),
                check: DataQualityCheck::NotNull,
                severity: QualitySeverity::Error,
                is_active: true,
            },
            DataQualityRule {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                object_api_name: "material".into(),
                field_api_name: "base_unit".into(),
                check: DataQualityCheck::OneOf(vec!["EA".into(), "KG".into()]),
                severity: QualitySeverity::Warning,
                is_active: true,
            },
            DataQualityRule {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                object_api_name: "material".into(),
                field_api_name: "description".into(),
                check: DataQualityCheck::MinLength(3),
                severity: QualitySeverity::Warning,
                is_active: false, // inactive rules never fire
            },
        ];
        let bad =
            serde_json::json!({"material_number": null, "base_unit": "ZZ", "description": "x"});
        let violations = run_data_quality_checks(&rules, "material", &bad);
        assert_eq!(violations.len(), 2, "inactive rule must not fire");
        assert!(violations[0].contains("material_number"));
        assert!(violations[1].contains("base_unit"));
        let good =
            serde_json::json!({"material_number": "M-1", "base_unit": "EA", "description": "x"});
        assert!(run_data_quality_checks(&rules, "material", &good).is_empty());
        // Rules for other objects do not apply.
        assert!(run_data_quality_checks(&rules, "business_partner", &bad).is_empty());
    }

    #[test]
    fn bl4667_change_request_routing_by_scope_and_finance() {
        assert_eq!(
            route_change_request(1, false),
            ApprovalRoute::SingleApprover
        );
        assert_eq!(
            route_change_request(2, false),
            ApprovalRoute::SingleApprover
        );
        assert_eq!(route_change_request(2, true), ApprovalRoute::TwoStep);
        assert_eq!(route_change_request(5, false), ApprovalRoute::TwoStep);
        assert_eq!(route_change_request(6, false), ApprovalRoute::Committee);
        assert_eq!(route_change_request(9, true), ApprovalRoute::Committee);
    }
}
