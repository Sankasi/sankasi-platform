//! # sankasi-api
//!
//! BL4639: Streaming API / CDC (change data capture) and OData provider
//! for SAP-style integration. Extends platform API surface with COVERAGE
//! rows 130 and 131.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod integ_m6;
pub use integ_m6::*;

/// Errors from the API subsystem.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, ApiError>;

// ===========================================================================
// BL4639 row 130: Streaming API / CDC (Change Data Capture)
// ===========================================================================

/// CDC event types that subscribers can watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CdcEventType {
    Insert,
    Update,
    Delete,
}

impl CdcEventType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "insert" => Some(Self::Insert),
            "update" => Some(Self::Update),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }
}

/// A CDC subscription watching an object for changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdcSubscription {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_name: String,
    pub subscriber_url: String,
    pub event_types: Vec<CdcEventType>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

impl CdcSubscription {
    /// Check if this subscription matches a given object and event type.
    pub fn matches(&self, object_name: &str, event_type: CdcEventType) -> bool {
        self.is_active && self.object_name == object_name && self.event_types.contains(&event_type)
    }

    /// Validate the subscription configuration.
    pub fn validate(&self) -> Result<()> {
        if self.object_name.is_empty() {
            return Err(ApiError::Validation("object_name must not be empty".into()));
        }
        if self.subscriber_url.is_empty() {
            return Err(ApiError::Validation(
                "subscriber_url must not be empty".into(),
            ));
        }
        if !self.subscriber_url.starts_with("https://") {
            return Err(ApiError::Validation("subscriber_url must use https".into()));
        }
        if self.event_types.is_empty() {
            return Err(ApiError::Validation(
                "must subscribe to at least one event type".into(),
            ));
        }
        Ok(())
    }
}

/// A CDC change event payload delivered to subscribers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdcEvent {
    pub subscription_id: Uuid,
    pub tenant_id: Uuid,
    pub object_name: String,
    pub record_id: Uuid,
    pub event_type: CdcEventType,
    pub changed_fields: Vec<String>,
    pub timestamp: DateTime<Utc>,
    pub payload: serde_json::Value,
}

impl CdcEvent {
    /// Build a CDC event from a subscription and record change.
    pub fn from_change(
        subscription: &CdcSubscription,
        record_id: Uuid,
        event_type: CdcEventType,
        changed_fields: Vec<String>,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            subscription_id: subscription.id,
            tenant_id: subscription.tenant_id,
            object_name: subscription.object_name.clone(),
            record_id,
            event_type,
            changed_fields,
            timestamp: Utc::now(),
            payload,
        }
    }
}

// ===========================================================================
// BL4639 row 131: OData Provider (SAP-style Integration)
// ===========================================================================

/// OData query options parsed from URL parameters.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ODataQueryOptions {
    pub filter: Option<String>,
    pub select: Option<Vec<String>>,
    pub orderby: Option<String>,
    pub top: Option<usize>,
    pub skip: Option<usize>,
    pub expand: Option<Vec<String>>,
    pub count: bool,
}

impl ODataQueryOptions {
    /// Parse OData query options from key-value pairs.
    pub fn from_params(params: &[(&str, &str)]) -> Self {
        let mut opts = Self::default();
        for (key, value) in params {
            match *key {
                "$filter" => opts.filter = Some(value.to_string()),
                "$select" => {
                    opts.select = Some(value.split(',').map(|s| s.trim().to_string()).collect())
                }
                "$orderby" => opts.orderby = Some(value.to_string()),
                "$top" => opts.top = value.parse().ok(),
                "$skip" => opts.skip = value.parse().ok(),
                "$expand" => {
                    opts.expand = Some(value.split(',').map(|s| s.trim().to_string()).collect())
                }
                "$count" => opts.count = *value == "true",
                _ => {}
            }
        }
        opts
    }

    /// Validate query options against entity set capabilities.
    pub fn validate_against(&self, entity_set: &ODataEntitySet) -> Result<()> {
        if self.filter.is_some() && !entity_set.supports_filter {
            return Err(ApiError::Validation(format!(
                "entity set '{}' does not support $filter",
                entity_set.entity_set_name
            )));
        }
        if self.expand.is_some() && !entity_set.supports_expand {
            return Err(ApiError::Validation(format!(
                "entity set '{}' does not support $expand",
                entity_set.entity_set_name
            )));
        }
        if let Some(ref fields) = self.select {
            for field in fields {
                if !entity_set.exposed_fields.contains(field) {
                    return Err(ApiError::Validation(format!(
                        "field '{}' is not exposed by entity set '{}'",
                        field, entity_set.entity_set_name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// An OData entity set mapping a platform object to an OData endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ODataEntitySet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub entity_set_name: String,
    pub object_name: String,
    pub exposed_fields: Vec<String>,
    pub supports_filter: bool,
    pub supports_expand: bool,
    pub created_at: DateTime<Utc>,
}

impl ODataEntitySet {
    /// Validate the entity set configuration.
    pub fn validate(&self) -> Result<()> {
        if self.entity_set_name.is_empty() {
            return Err(ApiError::Validation(
                "entity_set_name must not be empty".into(),
            ));
        }
        if self.object_name.is_empty() {
            return Err(ApiError::Validation("object_name must not be empty".into()));
        }
        if self.exposed_fields.is_empty() {
            return Err(ApiError::Validation(
                "must expose at least one field".into(),
            ));
        }
        Ok(())
    }

    /// Filter a record's fields to only those exposed by this entity set.
    pub fn project_fields(&self, record: &serde_json::Value) -> serde_json::Value {
        if let Some(obj) = record.as_object() {
            let mut projected = serde_json::Map::new();
            for field in &self.exposed_fields {
                if let Some(val) = obj.get(field) {
                    projected.insert(field.clone(), val.clone());
                }
            }
            serde_json::Value::Object(projected)
        } else {
            record.clone()
        }
    }
}

// ===========================================================================
// BL64 row 128: GraphQL Validation (SAP COVERAGE)
// ===========================================================================

/// A persisted GraphQL operation submitted by a tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLOperation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub query: String,
    pub variables: Option<serde_json::Value>,
    pub operation_name: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// A simplified GraphQL schema used for validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLSchema {
    pub types: Vec<GraphQLTypeDef>,
}

/// A type definition within a GraphQL schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLTypeDef {
    pub name: String,
    pub fields: Vec<GraphQLFieldDef>,
}

/// A field definition within a GraphQL type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLFieldDef {
    pub name: String,
    pub field_type: String,
    pub nullable: bool,
}

/// The result of validating a GraphQL query against a schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLValidationResult {
    pub valid: bool,
    pub errors: Vec<String>,
}

/// Validate a simplified GraphQL query string against a schema.
///
/// This performs basic validation only: the query must not be empty, must
/// contain at least one field reference, and every referenced field name
/// must exist in at least one type in the schema. This is not a full
/// GraphQL parser.
pub fn validate_graphql_query(query: &str, schema: &GraphQLSchema) -> GraphQLValidationResult {
    let mut errors = Vec::new();

    if query.trim().is_empty() {
        errors.push("query must not be empty".into());
        return GraphQLValidationResult {
            valid: false,
            errors,
        };
    }

    // Collect all known field names across all types in the schema.
    let known_fields: Vec<&str> = schema
        .types
        .iter()
        .flat_map(|t| t.fields.iter().map(|f| f.name.as_str()))
        .collect();

    // Extract field references: tokens that look like bare identifiers inside
    // braces. We strip braces, parens, colons, commas, dots, and quotes, then
    // treat remaining alphabetic tokens as potential field names.
    let stripped = query.replace(
        ['{', '}', '(', ')', ':', ',', '.', '"', '\'', '@', '#'],
        " ",
    );

    let mut found_any_field = false;
    for token in stripped.split_whitespace() {
        // Skip GraphQL keywords and introspection tokens.
        match token {
            "query" | "mutation" | "subscription" | "fragment" | "on" | "true" | "false"
            | "null" => continue,
            _ => {}
        }
        // Only consider tokens that start with an ASCII letter or underscore.
        if token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            found_any_field = true;
            if !known_fields.contains(&token) {
                errors.push(format!("unknown field '{token}'"));
            }
        }
    }

    if !found_any_field {
        errors.push("query must reference at least one field".into());
    }

    GraphQLValidationResult {
        valid: errors.is_empty(),
        errors,
    }
}

// ===========================================================================
// BL64 row 129: Bulk API (async load/export)
// ===========================================================================

/// The type of bulk data job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkJobType {
    Load,
    Export,
    Upsert,
    Delete,
}

impl BulkJobType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Export => "export",
            Self::Upsert => "upsert",
            Self::Delete => "delete",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "load" => Some(Self::Load),
            "export" => Some(Self::Export),
            "upsert" => Some(Self::Upsert),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }
}

/// The execution state of a bulk job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkJobState {
    Queued,
    InProgress,
    Completed,
    Failed,
    Aborted,
}

impl BulkJobState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "aborted" => Some(Self::Aborted),
            _ => None,
        }
    }
}

/// A bulk data processing job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkJob {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub job_type: BulkJobType,
    pub object_type: String,
    pub state: BulkJobState,
    pub records_processed: u64,
    pub records_failed: u64,
    pub total_records: u64,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// Configuration for creating a new bulk job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkJobConfig {
    pub job_type: BulkJobType,
    pub object_type: String,
    pub batch_size: u32,
    pub external_id_field: Option<String>,
}

/// Create a new bulk job from the given configuration.
///
/// Validates that `object_type` is non-empty and `batch_size` is between
/// 1 and 10,000 inclusive. Returns a `BulkJob` in `Queued` state with
/// zero counters.
pub fn create_bulk_job(config: &BulkJobConfig, tenant_id: Uuid) -> Result<BulkJob> {
    if config.object_type.is_empty() {
        return Err(ApiError::Validation("object_type must not be empty".into()));
    }
    if config.batch_size == 0 || config.batch_size > 10_000 {
        return Err(ApiError::Validation(
            "batch_size must be between 1 and 10000".into(),
        ));
    }

    Ok(BulkJob {
        id: Uuid::new_v4(),
        tenant_id,
        job_type: config.job_type,
        object_type: config.object_type.clone(),
        state: BulkJobState::Queued,
        records_processed: 0,
        records_failed: 0,
        total_records: 0,
        error_message: None,
        created_at: Utc::now(),
        completed_at: None,
    })
}

/// Compute the progress of a bulk job as a percentage (0.0 to 100.0).
///
/// Returns 0.0 when `total_records` is zero to avoid division by zero.
pub fn compute_bulk_progress(job: &BulkJob) -> f64 {
    if job.total_records == 0 {
        return 0.0;
    }
    (job.records_processed as f64 / job.total_records as f64) * 100.0
}

/// SQL DDL for the GraphQL operations and bulk jobs tables.
pub const CREATE_BULK_API_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS api_graphql_operations (
    id          UUID PRIMARY KEY,
    tenant_id   UUID NOT NULL,
    query       TEXT NOT NULL,
    variables   JSONB,
    operation_name TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_api_graphql_operations_tenant_id
    ON api_graphql_operations (tenant_id);

CREATE TABLE IF NOT EXISTS api_bulk_jobs (
    id                UUID PRIMARY KEY,
    tenant_id         UUID NOT NULL,
    job_type          TEXT NOT NULL,
    object_type       TEXT NOT NULL,
    state             TEXT NOT NULL,
    records_processed BIGINT NOT NULL DEFAULT 0,
    records_failed    BIGINT NOT NULL DEFAULT 0,
    total_records     BIGINT NOT NULL DEFAULT 0,
    error_message     TEXT,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at      TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_api_bulk_jobs_tenant_id
    ON api_bulk_jobs (tenant_id);
"#;

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------------
    // BL4639 row 130: CDC subscription matching
    // -----------------------------------------------------------------------

    /// BL4639 row 130: CDC subscription matches correct object and event.
    #[test]
    fn bl4639_cdc_subscription_matches() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "account".into(),
            subscriber_url: "https://example.com/webhook".into(),
            event_types: vec![CdcEventType::Insert, CdcEventType::Update],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(sub.matches("account", CdcEventType::Insert));
        assert!(sub.matches("account", CdcEventType::Update));
        assert!(!sub.matches("account", CdcEventType::Delete));
        assert!(!sub.matches("contact", CdcEventType::Insert));
    }

    /// BL4639 row 130: inactive CDC subscription never matches.
    #[test]
    fn bl4639_cdc_inactive_subscription_never_matches() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "account".into(),
            subscriber_url: "https://example.com/webhook".into(),
            event_types: vec![CdcEventType::Insert],
            is_active: false,
            created_at: Utc::now(),
        };
        assert!(!sub.matches("account", CdcEventType::Insert));
    }

    /// BL4639 row 130: CDC subscription validation rejects empty object.
    #[test]
    fn bl4639_cdc_validation_rejects_empty_object() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "".into(),
            subscriber_url: "https://example.com/webhook".into(),
            event_types: vec![CdcEventType::Insert],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(sub.validate().is_err());
    }

    /// BL4639 row 130: CDC subscription validation rejects non-https URL.
    #[test]
    fn bl4639_cdc_validation_rejects_http_url() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "account".into(),
            subscriber_url: "http://example.com/webhook".into(),
            event_types: vec![CdcEventType::Insert],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(sub.validate().is_err());
    }

    /// BL4639 row 130: CDC subscription validation rejects empty event types.
    #[test]
    fn bl4639_cdc_validation_rejects_no_events() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "account".into(),
            subscriber_url: "https://example.com/webhook".into(),
            event_types: vec![],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(sub.validate().is_err());
    }

    /// BL4639 row 130: CDC event construction from subscription.
    #[test]
    fn bl4639_cdc_event_from_change() {
        let sub = CdcSubscription {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_name: "opportunity".into(),
            subscriber_url: "https://example.com/hook".into(),
            event_types: vec![CdcEventType::Update],
            is_active: true,
            created_at: Utc::now(),
        };
        let record_id = Uuid::new_v4();
        let event = CdcEvent::from_change(
            &sub,
            record_id,
            CdcEventType::Update,
            vec!["amount".into(), "stage".into()],
            serde_json::json!({"amount": 50000}),
        );
        assert_eq!(event.subscription_id, sub.id);
        assert_eq!(event.record_id, record_id);
        assert_eq!(event.event_type, CdcEventType::Update);
        assert_eq!(event.changed_fields.len(), 2);
    }

    /// BL4639 row 130: CDC event type serialization roundtrip.
    #[test]
    fn bl4639_cdc_event_type_roundtrip() {
        for et in [
            CdcEventType::Insert,
            CdcEventType::Update,
            CdcEventType::Delete,
        ] {
            let s = et.as_str();
            let parsed = CdcEventType::parse(s).unwrap();
            assert_eq!(et, parsed);
        }
        assert!(CdcEventType::parse("invalid").is_none());
    }

    // -----------------------------------------------------------------------
    // BL4639 row 131: OData entity set and query options
    // -----------------------------------------------------------------------

    /// BL4639 row 131: OData entity set validation.
    #[test]
    fn bl4639_odata_entity_set_validation() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Accounts".into(),
            object_name: "account".into(),
            exposed_fields: vec!["name".into(), "industry".into()],
            supports_filter: true,
            supports_expand: false,
            created_at: Utc::now(),
        };
        assert!(es.validate().is_ok());
    }

    /// BL4639 row 131: OData entity set rejects empty fields.
    #[test]
    fn bl4639_odata_entity_set_rejects_empty_fields() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Accounts".into(),
            object_name: "account".into(),
            exposed_fields: vec![],
            supports_filter: true,
            supports_expand: false,
            created_at: Utc::now(),
        };
        assert!(es.validate().is_err());
    }

    /// BL4639 row 131: OData query options parsing.
    #[test]
    fn bl4639_odata_query_options_parsing() {
        let params = vec![
            ("$filter", "name eq 'Acme'"),
            ("$select", "name,industry,revenue"),
            ("$top", "10"),
            ("$skip", "20"),
            ("$count", "true"),
        ];
        let opts = ODataQueryOptions::from_params(&params);
        assert_eq!(opts.filter.as_deref(), Some("name eq 'Acme'"));
        assert_eq!(opts.select.as_ref().unwrap().len(), 3);
        assert_eq!(opts.top, Some(10));
        assert_eq!(opts.skip, Some(20));
        assert!(opts.count);
    }

    /// BL4639 row 131: OData query validation rejects unsupported $filter.
    #[test]
    fn bl4639_odata_query_rejects_unsupported_filter() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Contacts".into(),
            object_name: "contact".into(),
            exposed_fields: vec!["name".into()],
            supports_filter: false,
            supports_expand: false,
            created_at: Utc::now(),
        };
        let opts = ODataQueryOptions {
            filter: Some("name eq 'Bob'".into()),
            ..Default::default()
        };
        assert!(opts.validate_against(&es).is_err());
    }

    /// BL4639 row 131: OData query validation rejects unexposed $select field.
    #[test]
    fn bl4639_odata_query_rejects_unexposed_select_field() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Accounts".into(),
            object_name: "account".into(),
            exposed_fields: vec!["name".into()],
            supports_filter: true,
            supports_expand: true,
            created_at: Utc::now(),
        };
        let opts = ODataQueryOptions {
            select: Some(vec!["name".into(), "secret_field".into()]),
            ..Default::default()
        };
        assert!(opts.validate_against(&es).is_err());
    }

    /// BL4639 row 131: OData entity set projects fields correctly.
    #[test]
    fn bl4639_odata_project_fields() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Accounts".into(),
            object_name: "account".into(),
            exposed_fields: vec!["name".into(), "industry".into()],
            supports_filter: true,
            supports_expand: false,
            created_at: Utc::now(),
        };
        let record = serde_json::json!({
            "name": "Acme Corp",
            "industry": "Tech",
            "internal_id": "secret-123",
            "revenue": 1000000
        });
        let projected = es.project_fields(&record);
        let obj = projected.as_object().unwrap();
        assert!(obj.contains_key("name"));
        assert!(obj.contains_key("industry"));
        assert!(!obj.contains_key("internal_id"));
        assert!(!obj.contains_key("revenue"));
    }

    /// BL4639 row 131: OData JSON roundtrip.
    #[test]
    fn bl4639_odata_entity_set_json_roundtrip() {
        let es = ODataEntitySet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entity_set_name: "Opportunities".into(),
            object_name: "opportunity".into(),
            exposed_fields: vec!["name".into(), "amount".into(), "stage".into()],
            supports_filter: true,
            supports_expand: true,
            created_at: Utc::now(),
        };
        let json = serde_json::to_string(&es).unwrap();
        let es2: ODataEntitySet = serde_json::from_str(&json).unwrap();
        assert_eq!(es.id, es2.id);
        assert_eq!(es.exposed_fields, es2.exposed_fields);
    }

    // -----------------------------------------------------------------------
    // BL64 row 128: GraphQL validation
    // -----------------------------------------------------------------------

    /// BL64 row 128: validate_graphql_query accepts a valid query.
    #[test]
    fn test_validate_graphql_query_valid() {
        let schema = GraphQLSchema {
            types: vec![GraphQLTypeDef {
                name: "Query".into(),
                fields: vec![
                    GraphQLFieldDef {
                        name: "user".into(),
                        field_type: "User".into(),
                        nullable: false,
                    },
                    GraphQLFieldDef {
                        name: "account".into(),
                        field_type: "Account".into(),
                        nullable: true,
                    },
                ],
            }],
        };
        let result = validate_graphql_query("{ user account }", &schema);
        assert!(result.valid);
        assert!(result.errors.is_empty());
    }

    /// BL64 row 128: validate_graphql_query rejects empty query.
    #[test]
    fn test_validate_graphql_query_empty() {
        let schema = GraphQLSchema { types: vec![] };
        let result = validate_graphql_query("", &schema);
        assert!(!result.valid);
        assert!(!result.errors.is_empty());
    }

    /// BL64 row 128: validate_graphql_query reports unknown fields.
    #[test]
    fn test_validate_graphql_query_unknown_field() {
        let schema = GraphQLSchema {
            types: vec![GraphQLTypeDef {
                name: "Query".into(),
                fields: vec![GraphQLFieldDef {
                    name: "user".into(),
                    field_type: "User".into(),
                    nullable: false,
                }],
            }],
        };
        let result = validate_graphql_query("{ user nonexistent }", &schema);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("nonexistent")));
    }

    // -----------------------------------------------------------------------
    // BL64 row 129: Bulk API
    // -----------------------------------------------------------------------

    /// BL64 row 129: create_bulk_job succeeds with valid config.
    #[test]
    fn test_create_bulk_job_valid() {
        let config = BulkJobConfig {
            job_type: BulkJobType::Load,
            object_type: "account".into(),
            batch_size: 200,
            external_id_field: Some("ext_id".into()),
        };
        let tenant_id = Uuid::new_v4();
        let job = create_bulk_job(&config, tenant_id).unwrap();
        assert_eq!(job.tenant_id, tenant_id);
        assert_eq!(job.job_type, BulkJobType::Load);
        assert_eq!(job.object_type, "account");
        assert_eq!(job.state, BulkJobState::Queued);
        assert_eq!(job.records_processed, 0);
        assert_eq!(job.records_failed, 0);
        assert_eq!(job.total_records, 0);
        assert!(job.completed_at.is_none());
    }

    /// BL64 row 129: create_bulk_job rejects invalid batch_size.
    #[test]
    fn test_create_bulk_job_invalid_batch_size() {
        let config_zero = BulkJobConfig {
            job_type: BulkJobType::Export,
            object_type: "contact".into(),
            batch_size: 0,
            external_id_field: None,
        };
        assert!(create_bulk_job(&config_zero, Uuid::new_v4()).is_err());

        let config_too_large = BulkJobConfig {
            job_type: BulkJobType::Export,
            object_type: "contact".into(),
            batch_size: 10_001,
            external_id_field: None,
        };
        assert!(create_bulk_job(&config_too_large, Uuid::new_v4()).is_err());
    }

    /// BL64 row 129: compute_bulk_progress returns correct percentage.
    #[test]
    fn test_compute_bulk_progress() {
        let mut job = BulkJob {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            job_type: BulkJobType::Upsert,
            object_type: "lead".into(),
            state: BulkJobState::InProgress,
            records_processed: 50,
            records_failed: 2,
            total_records: 200,
            error_message: None,
            created_at: Utc::now(),
            completed_at: None,
        };
        let progress = compute_bulk_progress(&job);
        assert!((progress - 25.0).abs() < f64::EPSILON);

        // Division by zero case
        job.total_records = 0;
        let progress_zero = compute_bulk_progress(&job);
        assert!((progress_zero - 0.0).abs() < f64::EPSILON);
    }

    /// BL64 row 129: BulkJobType as_str/parse round trip.
    #[test]
    fn test_bulk_job_type_round_trip() {
        for jt in [
            BulkJobType::Load,
            BulkJobType::Export,
            BulkJobType::Upsert,
            BulkJobType::Delete,
        ] {
            let s = jt.as_str();
            let parsed = BulkJobType::parse(s).unwrap();
            assert_eq!(jt, parsed);
        }
        assert!(BulkJobType::parse("invalid").is_none());
    }

    /// BL64 row 129: BulkJobState as_str/parse round trip.
    #[test]
    fn test_bulk_job_state_round_trip() {
        for js in [
            BulkJobState::Queued,
            BulkJobState::InProgress,
            BulkJobState::Completed,
            BulkJobState::Failed,
            BulkJobState::Aborted,
        ] {
            let s = js.as_str();
            let parsed = BulkJobState::parse(s).unwrap();
            assert_eq!(js, parsed);
        }
        assert!(BulkJobState::parse("invalid").is_none());
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 127: REST API (CRUD, query, composite)
// ---------------------------------------------------------------------------

/// BL4666 row 127: a REST request against the object API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RestRequest {
    /// One of GET / POST / PATCH / DELETE.
    pub method: String,
    pub object: String,
    pub record_id: Option<String>,
    /// JSON payload for POST/PATCH.
    pub payload: Option<serde_json::Value>,
}

/// BL4666 row 127: validate a REST request. POST needs a payload, PATCH needs
/// an id and a payload, DELETE needs an id, GET needs no payload.
pub fn validate_rest_request(req: &RestRequest) -> Result<()> {
    if req.object.trim().is_empty() {
        return Err(ApiError::Validation("object is required".into()));
    }
    match req.method.as_str() {
        "GET" => {
            if req.payload.is_some() {
                return Err(ApiError::Validation("GET must not carry a payload".into()));
            }
            Ok(())
        }
        "POST" => req
            .payload
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| ApiError::Validation("POST requires a payload".into())),
        "PATCH" => {
            if req.record_id.is_none() {
                return Err(ApiError::Validation("PATCH requires a record id".into()));
            }
            req.payload
                .as_ref()
                .map(|_| ())
                .ok_or_else(|| ApiError::Validation("PATCH requires a payload".into()))
        }
        "DELETE" => {
            if req.payload.is_some() {
                return Err(ApiError::Validation(
                    "DELETE must not carry a payload".into(),
                ));
            }
            req.record_id
                .as_ref()
                .map(|_| ())
                .ok_or_else(|| ApiError::Validation("DELETE requires a record id".into()))
        }
        other => Err(ApiError::Validation(format!("unsupported method {other}"))),
    }
}

/// BL4666 row 127: a SOQL-style query: `SELECT field, field FROM object [WHERE cond]`.
#[derive(Debug, Clone, PartialEq)]
pub struct RestQuery {
    pub fields: Vec<String>,
    pub object: String,
    pub where_clause: Option<String>,
}

/// BL4666 row 127: parse a SOQL-style query string.
pub fn parse_rest_query(q: &str) -> Result<RestQuery> {
    let q = q.trim();
    let lower = q.to_ascii_lowercase();
    if !lower.starts_with("select ") {
        return Err(ApiError::Validation("query must start with SELECT".into()));
    }
    let from_idx = lower
        .rfind(" from ")
        .ok_or_else(|| ApiError::Validation("query must contain FROM <object>".into()))?;
    let fields: Vec<String> = q[7..from_idx]
        .split(',')
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty())
        .collect();
    if fields.is_empty() {
        return Err(ApiError::Validation(
            "query must select at least one field".into(),
        ));
    }
    let rest = q[from_idx + 6..].trim();
    let mut parts = rest.splitn(2, ' ');
    let object = parts.next().unwrap_or("").trim().to_string();
    if object.is_empty() {
        return Err(ApiError::Validation("query must name an object".into()));
    }
    let where_clause = parts.next().and_then(|w| {
        let w = w.trim();
        let stripped = w
            .strip_prefix("WHERE ")
            .or_else(|| w.strip_prefix("where "));
        stripped
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    });
    Ok(RestQuery {
        fields,
        object,
        where_clause,
    })
}

/// BL4666 row 127: a composite request bundling several ordered REST calls.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompositeRequest {
    pub requests: Vec<RestRequest>,
}

/// BL4666 row 127: validate every sub-request; the composite fails as a whole.
pub fn validate_composite(composite: &CompositeRequest) -> Result<()> {
    if composite.requests.is_empty() {
        return Err(ApiError::Validation(
            "composite must bundle at least one request".into(),
        ));
    }
    if composite.requests.len() > 25 {
        return Err(ApiError::Validation(
            "composite is limited to 25 requests".into(),
        ));
    }
    for r in &composite.requests {
        validate_rest_request(r)?;
    }
    Ok(())
}

#[cfg(test)]
mod bl4666_rest_tests {
    use super::*;

    #[test]
    fn bl4666_rest_get_is_valid_without_payload() {
        let req = RestRequest {
            method: "GET".into(),
            object: "account".into(),
            record_id: Some("a1".into()),
            payload: None,
        };
        assert!(validate_rest_request(&req).is_ok());
    }

    #[test]
    fn bl4666_rest_get_with_payload_is_invalid() {
        let req = RestRequest {
            method: "GET".into(),
            object: "account".into(),
            record_id: None,
            payload: Some(serde_json::json!({"a": 1})),
        };
        assert!(validate_rest_request(&req).is_err());
    }

    #[test]
    fn bl4666_rest_post_requires_payload_and_patch_requires_id() {
        let post_ok = RestRequest {
            method: "POST".into(),
            object: "account".into(),
            record_id: None,
            payload: Some(serde_json::json!({"name": "acme"})),
        };
        assert!(validate_rest_request(&post_ok).is_ok());
        let post_bad = RestRequest {
            payload: None,
            ..post_ok
        };
        assert!(validate_rest_request(&post_bad).is_err());
        let patch_bad = RestRequest {
            method: "PATCH".into(),
            object: "account".into(),
            record_id: None,
            payload: Some(serde_json::json!({"name": "acme2"})),
        };
        assert!(validate_rest_request(&patch_bad).is_err());
    }

    #[test]
    fn bl4666_rest_delete_requires_id() {
        let req = RestRequest {
            method: "DELETE".into(),
            object: "account".into(),
            record_id: Some("a1".into()),
            payload: None,
        };
        assert!(validate_rest_request(&req).is_ok());
        let bad = RestRequest {
            record_id: None,
            ..req
        };
        assert!(validate_rest_request(&bad).is_err());
    }

    #[test]
    fn bl4666_rest_query_parses_fields_object_and_where() {
        let q = parse_rest_query("SELECT id, name FROM account WHERE industry = 'tech'").unwrap();
        assert_eq!(q.fields, vec!["id".to_string(), "name".to_string()]);
        assert_eq!(q.object, "account");
        assert_eq!(q.where_clause.as_deref(), Some("industry = 'tech'"));
    }

    #[test]
    fn bl4666_rest_query_rejects_malformed() {
        assert!(parse_rest_query("UPDATE account SET x = 1").is_err());
        assert!(parse_rest_query("SELECT").is_err());
        assert!(parse_rest_query("SELECT   FROM account").is_err());
        assert!(parse_rest_query("SELECT id").is_err());
    }

    #[test]
    fn bl4666_composite_bundles_validated_requests() {
        let composite = CompositeRequest {
            requests: vec![
                RestRequest {
                    method: "GET".into(),
                    object: "account".into(),
                    record_id: None,
                    payload: None,
                },
                RestRequest {
                    method: "POST".into(),
                    object: "contact".into(),
                    record_id: None,
                    payload: Some(serde_json::json!({"last": "doe"})),
                },
            ],
        };
        assert!(validate_composite(&composite).is_ok());
        let empty = CompositeRequest { requests: vec![] };
        assert!(validate_composite(&empty).is_err());
        let bad = CompositeRequest {
            requests: vec![RestRequest {
                method: "PUT".into(),
                object: "account".into(),
                record_id: None,
                payload: None,
            }],
        };
        assert!(validate_composite(&bad).is_err());
    }
}
