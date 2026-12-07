//! BL4642 Row 157: Document Generation — PDF/Word merge templates and generation requests.
//!
//! Provides data models and pure validation logic for document generation.
//! Actual rendering is handled by external services; this module defines the
//! schema and business rules.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Supported output formats for document generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentFormat {
    Pdf,
    Docx,
    Html,
}

impl DocumentFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Html => "html",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(Self::Pdf),
            "docx" => Some(Self::Docx),
            "html" => Some(Self::Html),
            _ => None,
        }
    }
}

/// Status of a document generation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocGenStatus {
    Pending,
    Processing,
    Completed,
    Failed,
}

impl DocGenStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Processing => "processing",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "processing" => Some(Self::Processing),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// A document template with merge fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub format: DocumentFormat,
    pub body_template: String,
    pub merge_fields: Vec<String>,
    pub is_active: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating a document template.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewDocumentTemplate {
    pub name: String,
    pub description: Option<String>,
    pub format: String,
    pub body_template: String,
    pub merge_fields: Vec<String>,
}

/// A document generation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocGenRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub template_id: Uuid,
    pub record_type: String,
    pub record_id: Uuid,
    pub output_format: DocumentFormat,
    pub status: DocGenStatus,
    pub output_url: Option<String>,
    pub error_message: Option<String>,
    pub requested_by: Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub completed_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Input for creating a document generation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewDocGenRequest {
    pub template_id: Uuid,
    pub record_type: String,
    pub record_id: Uuid,
    pub output_format: String,
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// Validate that a template body contains only valid merge field references.
/// Returns an error listing any fields referenced in the body but not declared.
pub fn validate_template_merge_fields(
    body: &str,
    declared_fields: &[String],
) -> Result<(), Vec<String>> {
    let mut undeclared = Vec::new();
    let mut search_from = 0;

    while let Some(start) = body[search_from..].find("{{") {
        let abs_start = search_from + start;
        if let Some(end_offset) = body[abs_start..].find("}}") {
            let field_name = body[abs_start + 2..abs_start + end_offset].trim();
            if !declared_fields.iter().any(|f| f == field_name) {
                undeclared.push(field_name.to_string());
            }
            search_from = abs_start + end_offset + 2;
        } else {
            break;
        }
    }

    if undeclared.is_empty() {
        Ok(())
    } else {
        Err(undeclared)
    }
}

/// Maximum allowed template body size in bytes (1 MB).
pub const MAX_TEMPLATE_BODY_SIZE: usize = 1_048_576;

/// Validate template body size.
pub fn validate_template_body_size(body: &str) -> Result<(), String> {
    if body.len() > MAX_TEMPLATE_BODY_SIZE {
        Err(format!(
            "template body exceeds maximum size of {} bytes (got {})",
            MAX_TEMPLATE_BODY_SIZE,
            body.len()
        ))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Idempotent DDL for document generation tables.
pub const DOC_GEN_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS core_document_template (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    format TEXT NOT NULL DEFAULT 'pdf',
    body_template TEXT NOT NULL,
    merge_fields JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_core_doc_template_tenant ON core_document_template(tenant_id);

CREATE TABLE IF NOT EXISTS core_doc_gen_request (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    template_id UUID NOT NULL REFERENCES core_document_template(id),
    record_type TEXT NOT NULL,
    record_id UUID NOT NULL,
    output_format TEXT NOT NULL DEFAULT 'pdf',
    status TEXT NOT NULL DEFAULT 'pending',
    output_url TEXT,
    error_message TEXT,
    requested_by UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_core_doc_gen_req_tenant ON core_doc_gen_request(tenant_id);
CREATE INDEX IF NOT EXISTS idx_core_doc_gen_req_status ON core_doc_gen_request(status);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4642_doc_gen_tests {
    use super::*;

    #[test]
    fn bl4642_document_format_round_trip() {
        for fmt in [
            DocumentFormat::Pdf,
            DocumentFormat::Docx,
            DocumentFormat::Html,
        ] {
            let s = fmt.as_str();
            assert_eq!(DocumentFormat::parse(s), Some(fmt));
        }
        assert_eq!(DocumentFormat::parse("unknown"), None);
    }

    #[test]
    fn bl4642_doc_gen_status_round_trip() {
        for status in [
            DocGenStatus::Pending,
            DocGenStatus::Processing,
            DocGenStatus::Completed,
            DocGenStatus::Failed,
        ] {
            let s = status.as_str();
            assert_eq!(DocGenStatus::parse(s), Some(status));
        }
        assert_eq!(DocGenStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4642_validate_merge_fields_catches_undeclared() {
        let body = "Hello {{name}}, your order {{order_id}} is ready. Ref {{missing_field}}.";
        let declared = vec!["name".to_string(), "order_id".to_string()];
        let result = validate_template_merge_fields(body, &declared);
        assert!(result.is_err());
        let undeclared = result.unwrap_err();
        assert_eq!(undeclared, vec!["missing_field"]);
    }

    #[test]
    fn bl4642_validate_merge_fields_passes_when_all_declared() {
        let body = "Dear {{first_name}} {{last_name}},";
        let declared = vec!["first_name".to_string(), "last_name".to_string()];
        assert!(validate_template_merge_fields(body, &declared).is_ok());
    }

    #[test]
    fn bl4642_validate_template_body_size_rejects_oversized() {
        let oversized = "x".repeat(MAX_TEMPLATE_BODY_SIZE + 1);
        assert!(validate_template_body_size(&oversized).is_err());
    }

    #[test]
    fn bl4642_validate_template_body_size_accepts_valid() {
        let valid = "Hello {{name}}";
        assert!(validate_template_body_size(valid).is_ok());
    }

    #[test]
    fn bl4642_doc_gen_schema_sql_is_embedded() {
        assert!(DOC_GEN_SCHEMA_SQL.contains("core_document_template"));
        assert!(DOC_GEN_SCHEMA_SQL.contains("core_doc_gen_request"));
        assert!(DOC_GEN_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }
}
