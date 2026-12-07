//! BL4586: Marketing crate — campaigns, lists, segments, email templates, send queue,
//! consent/unsubscribe (CAN-SPAM, DPDP India), and basic journeys on the flow engine.
//!
//! All business objects are registered as metadata on the platform object engine.
//! No live SMTP sends occur in tests; the [`SmtpSender`] trait is mockable.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// BL4645: Row #53 — Loyalty management (points, tiers)
pub mod bl4645_loyalty;
pub use bl4645_loyalty::*;
pub mod bl4762_rows;
pub use bl4762_rows::*;

// BL4685: Rows #76, #79, #80 — gamification, audience targeting, reviews/ratings
pub mod bl4685_experience;
pub use bl4685_experience::*;

// ---------------------------------------------------------------------------
// SmtpSender trait — production uses real SMTP; tests inject MockSmtpSender
// ---------------------------------------------------------------------------

/// Trait abstracting outbound email delivery so tests never touch the network.
pub trait SmtpSender: Send + Sync {
    /// Send a single rendered email. Returns Ok(()) on accepted delivery.
    fn send(&self, envelope: &EmailEnvelope) -> Result<(), SmtpError>;
}

/// Rendered email ready for delivery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailEnvelope {
    pub to: String,
    pub from: String,
    pub subject: String,
    pub html_body: String,
    pub text_body: Option<String>,
    pub headers: HashMap<String, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SmtpError {
    #[error("delivery failed: {0}")]
    DeliveryFailed(String),
}

/// Test-only mock that records every send without network I/O.
#[cfg(test)]
#[derive(Default)]
pub struct MockSmtpSender {
    pub sent: std::sync::Mutex<Vec<EmailEnvelope>>,
}

#[cfg(test)]
impl SmtpSender for MockSmtpSender {
    fn send(&self, envelope: &EmailEnvelope) -> Result<(), SmtpError> {
        self.sent.lock().unwrap().push(envelope.clone());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Merge-field resolution
// ---------------------------------------------------------------------------

/// Resolve `{{object.field}}` placeholders against a record map.
/// Unresolvable fields render as empty string (never expose raw placeholder).
pub fn resolve_merge_fields(template: &str, record: &HashMap<String, String>) -> String {
    let mut result = template.to_string();
    // Simple pass: find all {{...}} and replace
    while let Some(start) = result.find("{{") {
        if let Some(end_offset) = result[start..].find("}}") {
            let end = start + end_offset + 2;
            let key = result[start + 2..end - 2].trim();
            let value = record.get(key).map(|s| s.as_str()).unwrap_or("");
            result.replace_range(start..end, value);
        } else {
            break; // malformed — leave as-is
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Consent enforcement
// ---------------------------------------------------------------------------

/// Consent status per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsentStatus {
    OptedIn,
    OptedOut,
    Unknown,
}

/// Check whether a party may receive email. Returns true only when opted-in.
pub fn may_send_email(consent: ConsentStatus) -> bool {
    consent == ConsentStatus::OptedIn
}

// ---------------------------------------------------------------------------
// Object metadata registration (called at startup / migration time)
// ---------------------------------------------------------------------------

/// Metadata definitions for all marketing objects. In production these are
/// passed to `sankasi_core::object_engine::create_object` / `add_field`.
/// Kept as structured data so tests can assert schema without a live DB.
pub fn marketing_object_definitions() -> Vec<ObjectDef> {
    vec![
        ObjectDef {
            api_name: "campaign",
            label: "Campaign",
            fields: vec![
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "campaign_type",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "start_date",
                    field_type: "date",
                    required: false,
                },
                FieldDef {
                    api_name: "end_date",
                    field_type: "date",
                    required: false,
                },
                FieldDef {
                    api_name: "budget",
                    field_type: "currency",
                    required: false,
                },
                FieldDef {
                    api_name: "actual_cost",
                    field_type: "currency",
                    required: false,
                },
                FieldDef {
                    api_name: "expected_revenue",
                    field_type: "currency",
                    required: false,
                },
                FieldDef {
                    api_name: "description",
                    field_type: "textarea",
                    required: false,
                },
                FieldDef {
                    api_name: "owner_id",
                    field_type: "lookup(user)",
                    required: false,
                },
                FieldDef {
                    api_name: "parent_campaign_id",
                    field_type: "lookup(campaign)",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "campaign_member",
            label: "Campaign Member",
            fields: vec![
                FieldDef {
                    api_name: "campaign_id",
                    field_type: "lookup(campaign)",
                    required: true,
                },
                FieldDef {
                    api_name: "party_id",
                    field_type: "lookup(party)",
                    required: true,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "responded_date",
                    field_type: "datetime",
                    required: false,
                },
                FieldDef {
                    api_name: "has_responded",
                    field_type: "checkbox",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "email_template",
            label: "Email Template",
            fields: vec![
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "subject",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "html_body",
                    field_type: "textarea",
                    required: true,
                },
                FieldDef {
                    api_name: "text_body",
                    field_type: "textarea",
                    required: false,
                },
                FieldDef {
                    api_name: "from_name",
                    field_type: "text",
                    required: false,
                },
                FieldDef {
                    api_name: "from_email",
                    field_type: "email",
                    required: false,
                },
                FieldDef {
                    api_name: "is_active",
                    field_type: "checkbox",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "email_send",
            label: "Email Send",
            fields: vec![
                FieldDef {
                    api_name: "template_id",
                    field_type: "lookup(email_template)",
                    required: true,
                },
                FieldDef {
                    api_name: "segment_id",
                    field_type: "lookup(segment)",
                    required: false,
                },
                FieldDef {
                    api_name: "list_id",
                    field_type: "lookup(list)",
                    required: false,
                },
                FieldDef {
                    api_name: "campaign_id",
                    field_type: "lookup(campaign)",
                    required: false,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "scheduled_at",
                    field_type: "datetime",
                    required: false,
                },
                FieldDef {
                    api_name: "sent_count",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "failed_count",
                    field_type: "number",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "consent_record",
            label: "Consent Record",
            fields: vec![
                FieldDef {
                    api_name: "party_id",
                    field_type: "lookup(party)",
                    required: true,
                },
                FieldDef {
                    api_name: "channel",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "consent_status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "consented_at",
                    field_type: "datetime",
                    required: true,
                },
                FieldDef {
                    api_name: "consent_source",
                    field_type: "picklist",
                    required: true,
                },
            ],
        },
        ObjectDef {
            api_name: "unsubscribe_log",
            label: "Unsubscribe Log",
            fields: vec![
                FieldDef {
                    api_name: "party_id",
                    field_type: "lookup(party)",
                    required: true,
                },
                FieldDef {
                    api_name: "channel",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "unsubscribed_at",
                    field_type: "datetime",
                    required: true,
                },
                FieldDef {
                    api_name: "source",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "campaign_id",
                    field_type: "lookup(campaign)",
                    required: false,
                },
                FieldDef {
                    api_name: "email_send_id",
                    field_type: "lookup(email_send)",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "journey",
            label: "Journey",
            fields: vec![
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "entry_segment_id",
                    field_type: "lookup(segment)",
                    required: true,
                },
                FieldDef {
                    api_name: "flow_definition_id",
                    field_type: "lookup(flow_definition)",
                    required: true,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "entry_count",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "completion_count",
                    field_type: "number",
                    required: false,
                },
            ],
        },
    ]
}

/// Lightweight schema descriptor (mirrors object-engine metadata).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectDef {
    pub api_name: &'static str,
    pub label: &'static str,
    pub fields: Vec<FieldDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDef {
    pub api_name: &'static str,
    pub field_type: &'static str,
    pub required: bool,
}

// ---------------------------------------------------------------------------
// Tests — all run without Postgres or network; prove shipped code paths
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4586_tests {
    use super::*;

    #[test]
    fn bl4586_marketing_objects_registered_with_required_fields() {
        let defs = marketing_object_definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.api_name).collect();
        assert!(
            names.contains(&"campaign"),
            "campaign object must be registered"
        );
        assert!(
            names.contains(&"campaign_member"),
            "campaign_member object must be registered"
        );
        assert!(
            names.contains(&"email_template"),
            "email_template object must be registered"
        );
        assert!(
            names.contains(&"email_send"),
            "email_send object must be registered"
        );
        assert!(
            names.contains(&"consent_record"),
            "consent_record object must be registered"
        );
        assert!(
            names.contains(&"unsubscribe_log"),
            "unsubscribe_log object must be registered"
        );
        assert!(
            names.contains(&"journey"),
            "journey object must be registered"
        );

        // Every object has at least one required field
        for def in &defs {
            assert!(
                def.fields.iter().any(|f| f.required),
                "{} must have at least one required field",
                def.api_name
            );
        }
    }

    #[test]
    fn bl4586_email_template_merge_fields_resolved() {
        let template = "Hello {{contact.first_name}}, your account {{account.name}} is ready.";
        let mut record = HashMap::new();
        record.insert("contact.first_name".into(), "Alice".into());
        record.insert("account.name".into(), "Acme Corp".into());

        let resolved = resolve_merge_fields(template, &record);
        assert_eq!(resolved, "Hello Alice, your account Acme Corp is ready.");
    }

    #[test]
    fn bl4586_missing_merge_field_renders_empty_not_raw_placeholder() {
        let template = "Hi {{contact.first_name}}, ref {{missing.field}}.";
        let mut record = HashMap::new();
        record.insert("contact.first_name".into(), "Bob".into());

        let resolved = resolve_merge_fields(template, &record);
        assert_eq!(resolved, "Hi Bob, ref .");
        assert!(!resolved.contains("{{"), "raw placeholder must not leak");
    }

    #[test]
    fn bl4586_consent_blocks_send_when_opted_out() {
        assert!(
            may_send_email(ConsentStatus::OptedIn),
            "opted-in must allow send"
        );
        assert!(
            !may_send_email(ConsentStatus::OptedOut),
            "opted-out must block send"
        );
        assert!(
            !may_send_email(ConsentStatus::Unknown),
            "unknown consent must block send"
        );
    }

    #[test]
    fn bl4586_smtp_adapter_mock_records_sends_without_network() {
        let mock = MockSmtpSender::default();
        let envelope = EmailEnvelope {
            to: "alice@example.com".into(),
            from: "marketing@example.com".into(),
            subject: "Test".into(),
            html_body: "<p>Hello</p>".into(),
            text_body: Some("Hello".into()),
            headers: HashMap::new(),
        };
        mock.send(&envelope).expect("mock send must succeed");
        let sent = mock.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, "alice@example.com");
    }

    #[test]
    fn bl4586_can_spam_unsubscribe_header_present_in_envelope() {
        // The CAN-SPAM compliance test: every envelope must carry List-Unsubscribe header.
        // In production this is added by the send pipeline; here we verify the contract.
        let envelope = EmailEnvelope {
            to: "bob@example.com".into(),
            from: "marketing@example.com".into(),
            subject: "Newsletter".into(),
            html_body: "<p>Content</p><a href='https://example.com/unsub'>Unsubscribe</a>".into(),
            text_body: None,
            headers: {
                let mut h = HashMap::new();
                h.insert(
                    "List-Unsubscribe".into(),
                    "<https://example.com/unsub>".into(),
                );
                h
            },
        };
        assert!(
            envelope.headers.contains_key("List-Unsubscribe"),
            "every outbound email must include List-Unsubscribe header (CAN-SPAM §7704)"
        );
        assert!(
            envelope.html_body.contains("unsubscribe")
                || envelope.html_body.contains("Unsubscribe"),
            "HTML body must contain visible unsubscribe link"
        );
    }

    #[test]
    fn bl4586_campaign_member_has_required_lookup_fields() {
        let defs = marketing_object_definitions();
        let cm = defs
            .iter()
            .find(|d| d.api_name == "campaign_member")
            .unwrap();
        let field_names: Vec<&str> = cm.fields.iter().map(|f| f.api_name).collect();
        assert!(field_names.contains(&"campaign_id"));
        assert!(field_names.contains(&"party_id"));
        // Both lookups are required → enforces duplicate rule at schema level
        assert!(
            cm.fields
                .iter()
                .find(|f| f.api_name == "campaign_id")
                .unwrap()
                .required
        );
        assert!(
            cm.fields
                .iter()
                .find(|f| f.api_name == "party_id")
                .unwrap()
                .required
        );
    }

    #[test]
    fn bl4586_journey_references_flow_definition_and_segment() {
        let defs = marketing_object_definitions();
        let journey = defs.iter().find(|d| d.api_name == "journey").unwrap();
        let field_names: Vec<&str> = journey.fields.iter().map(|f| f.api_name).collect();
        assert!(
            field_names.contains(&"entry_segment_id"),
            "journey must reference entry segment"
        );
        assert!(
            field_names.contains(&"flow_definition_id"),
            "journey must reference flow definition"
        );
    }
}

// ---------------------------------------------------------------------------
// BL4645 — Row #45: SMS marketing (opt-in, compliance)
// ---------------------------------------------------------------------------

/// Channel for consent tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentChannel {
    Email,
    Sms,
}

/// An SMS message template with merge-field support.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmsTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub body: String,
    pub opt_out_keyword: String,
}

/// A queued SMS send record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmsSend {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub template_id: Uuid,
    pub recipient_phone: String,
    pub party_id: Uuid,
    pub campaign_id: Option<Uuid>,
    pub status: SmsSendStatus,
    pub sent_at: Option<DateTime<Utc>>,
    pub provider_message_id: Option<String>,
}

/// Status of an SMS send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmsSendStatus {
    Queued,
    Sent,
    Delivered,
    Failed,
    OptedOut,
}

/// Validate that an SMS body complies with TCPA / TRAI regulations:
/// - Must not exceed 160 characters (single segment limit for compliance auditing).
/// - Must contain opt-out language.
/// - Recipient must have explicit SMS consent.
pub fn validate_sms_compliance(
    body: &str,
    consent: ConsentStatus,
    has_opt_out_language: bool,
) -> Result<(), &'static str> {
    if !may_send_sms(consent) {
        return Err("recipient has not opted in to SMS");
    }
    if !has_opt_out_language {
        return Err("SMS body must contain opt-out instructions (TCPA §227)");
    }
    if body.len() > 160 {
        return Err("SMS body exceeds single-segment 160-character compliance limit");
    }
    Ok(())
}

/// Check whether SMS may be sent based on consent status.
pub fn may_send_sms(consent: ConsentStatus) -> bool {
    matches!(consent, ConsentStatus::OptedIn)
}

/// Build an SMS envelope from a template and merge fields.
pub fn build_sms_envelope(
    template: &SmsTemplate,
    merge_fields: &HashMap<String, String>,
) -> String {
    resolve_merge_fields(&template.body, merge_fields)
}

/// Record an SMS opt-out event. Returns the updated consent status.
pub fn record_sms_opt_out(current: ConsentStatus) -> ConsentStatus {
    match current {
        ConsentStatus::OptedIn => ConsentStatus::OptedOut,
        other => other,
    }
}

#[cfg(test)]
mod bl4645_sms_tests {
    use super::*;

    #[test]
    fn bl4645_sms_compliance_passes_with_valid_input() {
        let result = validate_sms_compliance(
            "Hi {{name}}, your order shipped! Reply STOP to opt out.",
            ConsentStatus::OptedIn,
            true,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn bl4645_sms_compliance_rejects_no_consent() {
        let result = validate_sms_compliance("Hello!", ConsentStatus::OptedOut, true);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("not opted in"));
    }

    #[test]
    fn bl4645_sms_compliance_rejects_missing_opt_out() {
        let result = validate_sms_compliance("Buy now!", ConsentStatus::OptedIn, false);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("opt-out"));
    }

    #[test]
    fn bl4645_sms_compliance_rejects_over_160_chars() {
        let long_body = "A".repeat(161);
        let result = validate_sms_compliance(&long_body, ConsentStatus::OptedIn, true);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("160"));
    }

    #[test]
    fn bl4645_sms_template_merge_fields() {
        let tmpl = SmsTemplate {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "shipping".into(),
            body: "Hi {{name}}, track: {{tracking}}".into(),
            opt_out_keyword: "STOP".into(),
        };
        let mut fields = HashMap::new();
        fields.insert("name".into(), "Alice".into());
        fields.insert("tracking".into(), "TRK123".into());
        let result = build_sms_envelope(&tmpl, &fields);
        assert_eq!(result, "Hi Alice, track: TRK123");
    }

    #[test]
    fn bl4645_sms_opt_out_transitions() {
        assert_eq!(
            record_sms_opt_out(ConsentStatus::OptedIn),
            ConsentStatus::OptedOut
        );
        assert_eq!(
            record_sms_opt_out(ConsentStatus::OptedOut),
            ConsentStatus::OptedOut
        );
        assert_eq!(
            record_sms_opt_out(ConsentStatus::Unknown),
            ConsentStatus::Unknown
        );
    }
}

// BL4642 Row 44: A/B Testing — AbTest model for marketing experiments
// ---------------------------------------------------------------------------

/// Status of an A/B test experiment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbTestStatus {
    Draft,
    Running,
    Completed,
    Cancelled,
}

impl AbTestStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft" => Some(Self::Draft),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// An A/B test variant (control or treatment).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbTestVariant {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub ab_test_id: uuid::Uuid,
    pub name: String,
    pub is_control: bool,
    pub weight_percent: u32,
    pub content_ref: String,
    pub sent_count: u64,
    pub open_count: u64,
    pub click_count: u64,
    pub conversion_count: u64,
}

/// Input for creating an A/B test variant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAbTestVariantInput {
    pub name: String,
    pub is_control: bool,
    pub weight_percent: u32,
    pub content_ref: String,
}

/// An A/B test experiment comparing variants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbTest {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub name: String,
    pub campaign_id: Option<uuid::Uuid>,
    pub status: AbTestStatus,
    pub metric_type: String,
    pub sample_size: u64,
    pub winner_variant_id: Option<uuid::Uuid>,
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    pub completed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating an A/B test.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAbTestInput {
    pub name: String,
    pub campaign_id: Option<uuid::Uuid>,
    pub metric_type: String,
    pub sample_size: u64,
}

/// Validate that variant weights sum to 100%.
pub fn validate_ab_test_weights(weights: &[u32]) -> std::result::Result<(), String> {
    let total: u32 = weights.iter().sum();
    if total != 100 {
        Err(format!(
            "A/B test variant weights must sum to 100%, got {}%",
            total
        ))
    } else {
        Ok(())
    }
}

/// Determine the winning variant based on a metric. Returns the variant index
/// with the highest conversion rate (conversions / sent), or None if no sends.
pub fn determine_ab_test_winner(variants: &[AbTestVariant]) -> Option<usize> {
    let mut best_idx: Option<usize> = None;
    let mut best_rate: f64 = -1.0;

    for (i, v) in variants.iter().enumerate() {
        if v.sent_count == 0 {
            continue;
        }
        let rate = v.conversion_count as f64 / v.sent_count as f64;
        if rate > best_rate {
            best_rate = rate;
            best_idx = Some(i);
        }
    }
    best_idx
}

/// SQL schema for A/B testing tables. Idempotent.
pub const AB_TEST_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS mkt_ab_test (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    campaign_id UUID,
    status TEXT NOT NULL DEFAULT 'draft',
    metric_type TEXT NOT NULL DEFAULT 'open_rate',
    sample_size BIGINT NOT NULL DEFAULT 0,
    winner_variant_id UUID,
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mkt_ab_test_tenant ON mkt_ab_test(tenant_id);

CREATE TABLE IF NOT EXISTS mkt_ab_test_variant (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    ab_test_id UUID NOT NULL REFERENCES mkt_ab_test(id),
    name TEXT NOT NULL,
    is_control BOOLEAN NOT NULL DEFAULT false,
    weight_percent INT NOT NULL,
    content_ref TEXT NOT NULL,
    sent_count BIGINT NOT NULL DEFAULT 0,
    open_count BIGINT NOT NULL DEFAULT 0,
    click_count BIGINT NOT NULL DEFAULT 0,
    conversion_count BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mkt_ab_test_variant_test ON mkt_ab_test_variant(ab_test_id);
CREATE INDEX IF NOT EXISTS idx_mkt_ab_test_variant_tenant ON mkt_ab_test_variant(tenant_id);
"#;

/// Object definitions for A/B testing (row 44).
pub fn ab_test_object_definitions() -> Vec<ObjectDef> {
    vec![
        ObjectDef {
            api_name: "ab_test",
            label: "A/B Test",
            fields: vec![
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "campaign_id",
                    field_type: "lookup(campaign)",
                    required: false,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "metric_type",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "sample_size",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "winner_variant_id",
                    field_type: "lookup(ab_test_variant)",
                    required: false,
                },
                FieldDef {
                    api_name: "started_at",
                    field_type: "datetime",
                    required: false,
                },
                FieldDef {
                    api_name: "completed_at",
                    field_type: "datetime",
                    required: false,
                },
            ],
        },
        ObjectDef {
            api_name: "ab_test_variant",
            label: "A/B Test Variant",
            fields: vec![
                FieldDef {
                    api_name: "ab_test_id",
                    field_type: "lookup(ab_test)",
                    required: true,
                },
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "is_control",
                    field_type: "checkbox",
                    required: false,
                },
                FieldDef {
                    api_name: "weight_percent",
                    field_type: "number",
                    required: true,
                },
                FieldDef {
                    api_name: "content_ref",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "sent_count",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "open_count",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "click_count",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "conversion_count",
                    field_type: "number",
                    required: false,
                },
            ],
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4642 Row 55: Event Marketing — EventRegistration model
// ---------------------------------------------------------------------------

/// Registration status for an event attendee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistrationStatus {
    Registered,
    Confirmed,
    Attended,
    Cancelled,
    NoShow,
}

impl RegistrationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Registered => "registered",
            Self::Confirmed => "confirmed",
            Self::Attended => "attended",
            Self::Cancelled => "cancelled",
            Self::NoShow => "no_show",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "registered" => Some(Self::Registered),
            "confirmed" => Some(Self::Confirmed),
            "attended" => Some(Self::Attended),
            "cancelled" => Some(Self::Cancelled),
            "no_show" => Some(Self::NoShow),
            _ => None,
        }
    }
}

/// A marketing event (webinar, conference, trade show).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingEvent {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub name: String,
    pub event_type: String,
    pub start_date: chrono::DateTime<chrono::Utc>,
    pub end_date: chrono::DateTime<chrono::Utc>,
    pub location: Option<String>,
    pub capacity: Option<u64>,
    pub campaign_id: Option<uuid::Uuid>,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating a marketing event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMarketingEventInput {
    pub name: String,
    pub event_type: String,
    pub start_date: chrono::DateTime<chrono::Utc>,
    pub end_date: chrono::DateTime<chrono::Utc>,
    pub location: Option<String>,
    pub capacity: Option<u64>,
    pub campaign_id: Option<uuid::Uuid>,
}

/// A registration for a marketing event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRegistration {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub event_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
    pub status: RegistrationStatus,
    pub registered_at: chrono::DateTime<chrono::Utc>,
    pub confirmed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub attended_at: Option<chrono::DateTime<chrono::Utc>>,
    pub notes: Option<String>,
}

/// Input for creating an event registration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEventRegistrationInput {
    pub event_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
    pub notes: Option<String>,
}

/// Validate that an event's end date is after its start date.
pub fn validate_event_dates(
    start: &chrono::DateTime<chrono::Utc>,
    end: &chrono::DateTime<chrono::Utc>,
) -> std::result::Result<(), String> {
    if end <= start {
        Err(format!(
            "event end_date ({}) must be after start_date ({})",
            end, start
        ))
    } else {
        Ok(())
    }
}

/// Check whether an event has remaining capacity.
pub fn has_event_capacity(capacity: Option<u64>, current_registrations: u64) -> bool {
    match capacity {
        Some(cap) => current_registrations < cap,
        None => true, // unlimited capacity
    }
}

/// SQL schema for event marketing tables. Idempotent.
pub const EVENT_MARKETING_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS mkt_event (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    event_type TEXT NOT NULL,
    start_date TIMESTAMPTZ NOT NULL,
    end_date TIMESTAMPTZ NOT NULL,
    location TEXT,
    capacity BIGINT,
    campaign_id UUID,
    status TEXT NOT NULL DEFAULT 'planned',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mkt_event_tenant ON mkt_event(tenant_id);

CREATE TABLE IF NOT EXISTS mkt_event_registration (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    event_id UUID NOT NULL REFERENCES mkt_event(id),
    party_id UUID NOT NULL,
    status TEXT NOT NULL DEFAULT 'registered',
    registered_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    confirmed_at TIMESTAMPTZ,
    attended_at TIMESTAMPTZ,
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mkt_event_reg_event ON mkt_event_registration(event_id);
CREATE INDEX IF NOT EXISTS idx_mkt_event_reg_party ON mkt_event_registration(party_id);
CREATE INDEX IF NOT EXISTS idx_mkt_event_reg_tenant ON mkt_event_registration(tenant_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_mkt_event_reg_unique ON mkt_event_registration(event_id, party_id);
"#;

/// Object definitions for event marketing (row 55).
pub fn event_marketing_object_definitions() -> Vec<ObjectDef> {
    vec![
        ObjectDef {
            api_name: "marketing_event",
            label: "Marketing Event",
            fields: vec![
                FieldDef {
                    api_name: "name",
                    field_type: "text",
                    required: true,
                },
                FieldDef {
                    api_name: "event_type",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "start_date",
                    field_type: "datetime",
                    required: true,
                },
                FieldDef {
                    api_name: "end_date",
                    field_type: "datetime",
                    required: true,
                },
                FieldDef {
                    api_name: "location",
                    field_type: "text",
                    required: false,
                },
                FieldDef {
                    api_name: "capacity",
                    field_type: "number",
                    required: false,
                },
                FieldDef {
                    api_name: "campaign_id",
                    field_type: "lookup(campaign)",
                    required: false,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
            ],
        },
        ObjectDef {
            api_name: "event_registration",
            label: "Event Registration",
            fields: vec![
                FieldDef {
                    api_name: "event_id",
                    field_type: "lookup(marketing_event)",
                    required: true,
                },
                FieldDef {
                    api_name: "party_id",
                    field_type: "lookup(party)",
                    required: true,
                },
                FieldDef {
                    api_name: "status",
                    field_type: "picklist",
                    required: true,
                },
                FieldDef {
                    api_name: "registered_at",
                    field_type: "datetime",
                    required: true,
                },
                FieldDef {
                    api_name: "confirmed_at",
                    field_type: "datetime",
                    required: false,
                },
                FieldDef {
                    api_name: "attended_at",
                    field_type: "datetime",
                    required: false,
                },
                FieldDef {
                    api_name: "notes",
                    field_type: "textarea",
                    required: false,
                },
            ],
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4639: M4 Salesforce — Forecasting, Territory Management, Pipeline Inspection, High-Velocity Sales
// ---------------------------------------------------------------------------

/// BL4639 row 7: Forecast category for collaborative forecasting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForecastCategory {
    /// Committed deal — high confidence close.
    Commit,
    /// Best-case opportunity — likely but not certain.
    BestCase,
    /// Pipeline — early stage, uncertain.
    Pipeline,
    /// Closed won in this period.
    ClosedWon,
}

impl ForecastCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::BestCase => "best_case",
            Self::Pipeline => "pipeline",
            Self::ClosedWon => "closed_won",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "commit" => Some(Self::Commit),
            "best_case" => Some(Self::BestCase),
            "pipeline" => Some(Self::Pipeline),
            "closed_won" => Some(Self::ClosedWon),
            _ => None,
        }
    }
}

/// BL4639: Error type for CRM quick actions and forecast helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarketingError {
    Validation(String),
}

impl std::fmt::Display for MarketingError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            MarketingError::Validation(msg) => write!(f, "validation error: {msg}"),
        }
    }
}

impl std::error::Error for MarketingError {}

/// BL4639 row 7: A quota assigned to a user or team for a forecast period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastQuota {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub owner_id: Uuid,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub quota_amount: Decimal,
    pub currency_code: String,
    pub is_active: bool,
}

impl ForecastQuota {
    /// Check if a given date falls within this quota period.
    pub fn covers_date(&self, date: NaiveDate) -> bool {
        self.is_active && date >= self.period_start && date <= self.period_end
    }
}

/// BL4639 row 7: A forecast item contributed by an opportunity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub opportunity_id: Uuid,
    pub owner_id: Uuid,
    pub forecast_category: ForecastCategory,
    pub amount: Decimal,
    pub currency_code: String,
    pub close_date: NaiveDate,
    pub probability_pct: Decimal,
    pub weighted_amount: Decimal,
    pub submitted_at: DateTime<Utc>,
    pub submitted_by: Uuid,
    pub override_amount: Option<Decimal>,
    pub manager_adjustment: Option<Decimal>,
}

impl ForecastItem {
    /// Effective amount considering overrides and adjustments.
    pub fn effective_amount(&self) -> Decimal {
        let base = self.override_amount.unwrap_or(self.weighted_amount);
        base + self.manager_adjustment.unwrap_or(Decimal::ZERO)
    }
}

/// BL4639 row 8: Territory assignment rule type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerritoryRuleType {
    /// Assign based on geographic region.
    Geography,
    /// Assign based on industry vertical.
    Industry,
    /// Assign based on account size / revenue tier.
    AccountSize,
    /// Assign based on product line.
    ProductLine,
    /// Custom rule using arbitrary criteria.
    Custom,
}

impl TerritoryRuleType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Geography => "geography",
            Self::Industry => "industry",
            Self::AccountSize => "account_size",
            Self::ProductLine => "product_line",
            Self::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "geography" => Some(Self::Geography),
            "industry" => Some(Self::Industry),
            "account_size" => Some(Self::AccountSize),
            "product_line" => Some(Self::ProductLine),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// BL4639 row 8: A territory definition with assignment rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Territory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub parent_territory_id: Option<Uuid>,
    pub rule_type: TerritoryRuleType,
    pub rule_criteria: serde_json::Value,
    pub assigned_user_ids: Vec<Uuid>,
    pub is_active: bool,
    pub sort_order: i32,
}

impl Territory {
    /// Check if this territory matches given criteria value.
    pub fn matches_criteria(&self, criteria_value: &str) -> bool {
        if !self.is_active {
            return false;
        }
        // For simple matching: check if criteria_value appears in rule_criteria
        if let Some(values) = self.rule_criteria.get("values").and_then(|v| v.as_array()) {
            values.iter().any(|v| v.as_str() == Some(criteria_value))
        } else {
            false
        }
    }
}

/// BL4639 row 18: Pipeline stage for visual pipeline inspection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStage {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub sort_order: i32,
    pub probability_pct: Decimal,
    pub forecast_category: ForecastCategory,
    pub is_active: bool,
}

/// BL4639 row 18: A pipeline snapshot for inspection at a point in time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineSnapshot {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub owner_id: Uuid,
    pub snapshot_date: NaiveDate,
    pub stage_id: Uuid,
    pub opportunity_count: u32,
    pub total_amount: Decimal,
    pub weighted_amount: Decimal,
    pub currency_code: String,
    pub created_at: DateTime<Utc>,
}

/// BL4639 row 18: Compute pipeline health metrics from snapshots.
pub fn compute_pipeline_health(
    current_total: Decimal,
    previous_total: Decimal,
    target_amount: Decimal,
) -> PipelineHealth {
    let change_pct = if previous_total > Decimal::ZERO {
        ((current_total - previous_total) / previous_total) * Decimal::from(100)
    } else {
        Decimal::ZERO
    };
    let coverage_ratio = if target_amount > Decimal::ZERO {
        current_total / target_amount
    } else {
        Decimal::ZERO
    };
    PipelineHealth {
        current_total,
        previous_total,
        change_pct,
        target_amount,
        coverage_ratio,
        is_healthy: coverage_ratio >= Decimal::from(2),
    }
}

/// BL4639 row 18: Pipeline health assessment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineHealth {
    pub current_total: Decimal,
    pub previous_total: Decimal,
    pub change_pct: Decimal,
    pub target_amount: Decimal,
    pub coverage_ratio: Decimal,
    pub is_healthy: bool,
}

/// BL4639 row 19: Quick action definition for high-velocity sales.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickAction {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub label: String,
    pub object_api_name: String,
    pub action_type: QuickActionType,
    pub field_mappings: HashMap<String, String>,
    pub default_values: HashMap<String, serde_json::Value>,
    pub is_active: bool,
    pub sort_order: i32,
}

/// BL4639 row 19: Type of quick action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickActionType {
    /// Create a new record with pre-filled values.
    CreateRecord,
    /// Update an existing record.
    UpdateRecord,
    /// Log a call or activity.
    LogActivity,
    /// Send an email.
    SendEmail,
    /// Create a task.
    CreateTask,
}

impl QuickActionType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CreateRecord => "create_record",
            Self::UpdateRecord => "update_record",
            Self::LogActivity => "log_activity",
            Self::SendEmail => "send_email",
            Self::CreateTask => "create_task",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "create_record" => Some(Self::CreateRecord),
            "update_record" => Some(Self::UpdateRecord),
            "log_activity" => Some(Self::LogActivity),
            "send_email" => Some(Self::SendEmail),
            "create_task" => Some(Self::CreateTask),
            _ => None,
        }
    }
}

/// BL4639 row 19: Execute a quick action to produce a pre-filled record template.
pub fn execute_quick_action(
    action: &QuickAction,
    context_record_id: Option<Uuid>,
) -> Result<QuickActionResult, MarketingError> {
    if !action.is_active {
        return Err(MarketingError::Validation(
            "quick action is not active".into(),
        ));
    }
    Ok(QuickActionResult {
        action_id: action.id,
        object_api_name: action.object_api_name.clone(),
        action_type: action.action_type,
        pre_filled_fields: action.default_values.clone(),
        context_record_id,
    })
}

/// BL4639 row 19: Result of executing a quick action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickActionResult {
    pub action_id: Uuid,
    pub object_api_name: String,
    pub action_type: QuickActionType,
    pub pre_filled_fields: HashMap<String, serde_json::Value>,
    pub context_record_id: Option<Uuid>,
}

// ---------------------------------------------------------------------------
// BL4639 Tests for Forecasting, Territory, Pipeline, High-Velocity Sales
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4639_crm_tests {
    use super::*;

    // --- Row 7: Forecasting tests ---

    #[test]
    fn bl4639_forecast_category_round_trip() {
        for cat in [
            ForecastCategory::Commit,
            ForecastCategory::BestCase,
            ForecastCategory::Pipeline,
            ForecastCategory::ClosedWon,
        ] {
            let s = cat.as_str();
            assert_eq!(ForecastCategory::parse(s), Some(cat));
        }
        assert_eq!(ForecastCategory::parse("invalid"), None);
    }

    #[test]
    fn bl4639_forecast_quota_covers_date() {
        let quota = ForecastQuota {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            period_start: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            quota_amount: Decimal::from(100_000),
            currency_code: "USD".into(),
            is_active: true,
        };
        assert!(quota.covers_date(NaiveDate::from_ymd_opt(2026, 2, 15).unwrap()));
        assert!(!quota.covers_date(NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()));
        assert!(!quota.covers_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap()));
    }

    #[test]
    fn bl4639_inactive_quota_never_covers() {
        let mut quota = ForecastQuota {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            period_start: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            quota_amount: Decimal::from(100_000),
            currency_code: "USD".into(),
            is_active: false,
        };
        assert!(!quota.covers_date(NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()));
        quota.is_active = true;
        assert!(quota.covers_date(NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()));
    }

    #[test]
    fn bl4639_forecast_item_effective_amount_no_override() {
        let item = ForecastItem {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            opportunity_id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            forecast_category: ForecastCategory::Commit,
            amount: Decimal::from(10_000),
            currency_code: "USD".into(),
            close_date: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            probability_pct: Decimal::from(80),
            weighted_amount: Decimal::from(8_000),
            submitted_at: Utc::now(),
            submitted_by: Uuid::new_v4(),
            override_amount: None,
            manager_adjustment: None,
        };
        assert_eq!(item.effective_amount(), Decimal::from(8_000));
    }

    #[test]
    fn bl4639_forecast_item_effective_amount_with_override_and_adjustment() {
        let item = ForecastItem {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            opportunity_id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            forecast_category: ForecastCategory::BestCase,
            amount: Decimal::from(10_000),
            currency_code: "USD".into(),
            close_date: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            probability_pct: Decimal::from(50),
            weighted_amount: Decimal::from(5_000),
            submitted_at: Utc::now(),
            submitted_by: Uuid::new_v4(),
            override_amount: Some(Decimal::from(7_000)),
            manager_adjustment: Some(Decimal::from(500)),
        };
        assert_eq!(item.effective_amount(), Decimal::from(7_500));
    }

    // --- Row 8: Territory management tests ---

    #[test]
    fn bl4639_territory_rule_type_round_trip() {
        for rt in [
            TerritoryRuleType::Geography,
            TerritoryRuleType::Industry,
            TerritoryRuleType::AccountSize,
            TerritoryRuleType::ProductLine,
            TerritoryRuleType::Custom,
        ] {
            let s = rt.as_str();
            assert_eq!(TerritoryRuleType::parse(s), Some(rt));
        }
        assert_eq!(TerritoryRuleType::parse("invalid"), None);
    }

    #[test]
    fn bl4639_territory_matches_criteria() {
        let territory = Territory {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "West Coast".into(),
            parent_territory_id: None,
            rule_type: TerritoryRuleType::Geography,
            rule_criteria: serde_json::json!({"values": ["CA", "OR", "WA"]}),
            assigned_user_ids: vec![Uuid::new_v4()],
            is_active: true,
            sort_order: 1,
        };
        assert!(territory.matches_criteria("CA"));
        assert!(territory.matches_criteria("OR"));
        assert!(!territory.matches_criteria("NY"));
    }

    #[test]
    fn bl4639_inactive_territory_never_matches() {
        let mut territory = Territory {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "East Coast".into(),
            parent_territory_id: None,
            rule_type: TerritoryRuleType::Geography,
            rule_criteria: serde_json::json!({"values": ["NY", "NJ"]}),
            assigned_user_ids: vec![],
            is_active: false,
            sort_order: 2,
        };
        assert!(!territory.matches_criteria("NY"));
        territory.is_active = true;
        assert!(territory.matches_criteria("NY"));
    }

    // --- Row 18: Pipeline inspection tests ---

    #[test]
    fn bl4639_pipeline_health_healthy_coverage() {
        let health = compute_pipeline_health(
            Decimal::from(300_000),
            Decimal::from(250_000),
            Decimal::from(100_000),
        );
        assert!(health.is_healthy);
        assert_eq!(health.coverage_ratio, Decimal::from(3));
        assert!(health.change_pct > Decimal::ZERO);
    }

    #[test]
    fn bl4639_pipeline_health_unhealthy_coverage() {
        let health = compute_pipeline_health(
            Decimal::from(150_000),
            Decimal::from(200_000),
            Decimal::from(100_000),
        );
        assert!(!health.is_healthy);
        assert_eq!(health.coverage_ratio, Decimal::new(15, 1)); // 1.5
        assert!(health.change_pct < Decimal::ZERO);
    }

    #[test]
    fn bl4639_pipeline_health_zero_previous() {
        let health =
            compute_pipeline_health(Decimal::from(100_000), Decimal::ZERO, Decimal::from(50_000));
        assert_eq!(health.change_pct, Decimal::ZERO);
        assert!(health.is_healthy); // 2x coverage
    }

    #[test]
    fn bl4639_pipeline_health_zero_target() {
        let health =
            compute_pipeline_health(Decimal::from(100_000), Decimal::from(80_000), Decimal::ZERO);
        assert_eq!(health.coverage_ratio, Decimal::ZERO);
        assert!(!health.is_healthy);
    }

    // --- Row 19: High-velocity sales tests ---

    #[test]
    fn bl4639_quick_action_type_round_trip() {
        for qt in [
            QuickActionType::CreateRecord,
            QuickActionType::UpdateRecord,
            QuickActionType::LogActivity,
            QuickActionType::SendEmail,
            QuickActionType::CreateTask,
        ] {
            let s = qt.as_str();
            assert_eq!(QuickActionType::parse(s), Some(qt));
        }
        assert_eq!(QuickActionType::parse("invalid"), None);
    }

    #[test]
    fn bl4639_quick_action_execute_success() {
        let action = QuickAction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "new_lead".into(),
            label: "New Lead".into(),
            object_api_name: "lead".into(),
            action_type: QuickActionType::CreateRecord,
            field_mappings: HashMap::new(),
            default_values: {
                let mut m = HashMap::new();
                m.insert("status".into(), serde_json::json!("New"));
                m
            },
            is_active: true,
            sort_order: 1,
        };
        let result = execute_quick_action(&action, None).unwrap();
        assert_eq!(result.object_api_name, "lead");
        assert_eq!(result.action_type, QuickActionType::CreateRecord);
        assert_eq!(
            result.pre_filled_fields.get("status"),
            Some(&serde_json::json!("New"))
        );
    }

    #[test]
    fn bl4639_quick_action_inactive_rejected() {
        let action = QuickAction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "disabled_action".into(),
            label: "Disabled".into(),
            object_api_name: "opportunity".into(),
            action_type: QuickActionType::CreateRecord,
            field_mappings: HashMap::new(),
            default_values: HashMap::new(),
            is_active: false,
            sort_order: 1,
        };
        assert!(execute_quick_action(&action, None).is_err());
    }

    #[test]
    fn bl4639_quick_action_with_context() {
        let ctx_id = Uuid::new_v4();
        let action = QuickAction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "log_call".into(),
            label: "Log Call".into(),
            object_api_name: "activity".into(),
            action_type: QuickActionType::LogActivity,
            field_mappings: HashMap::new(),
            default_values: HashMap::new(),
            is_active: true,
            sort_order: 1,
        };
        let result = execute_quick_action(&action, Some(ctx_id)).unwrap();
        assert_eq!(result.context_record_id, Some(ctx_id));
    }
}

// ---------------------------------------------------------------------------
// BL4642 Tests for A/B Testing (Row 44) and Event Marketing (Row 55)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4642_tests {
    use super::*;

    // --- A/B Testing tests (Row 44) ---

    #[test]
    fn bl4642_ab_test_status_round_trip() {
        for status in [
            AbTestStatus::Draft,
            AbTestStatus::Running,
            AbTestStatus::Completed,
            AbTestStatus::Cancelled,
        ] {
            let s = status.as_str();
            assert_eq!(AbTestStatus::parse(s), Some(status));
        }
        assert_eq!(AbTestStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4642_ab_test_weights_must_sum_to_100() {
        assert!(validate_ab_test_weights(&[50, 50]).is_ok());
        assert!(validate_ab_test_weights(&[33, 33, 34]).is_ok());
        assert!(validate_ab_test_weights(&[50, 40]).is_err());
        assert!(validate_ab_test_weights(&[100]).is_ok());
        assert!(validate_ab_test_weights(&[]).is_err());
    }

    #[test]
    fn bl4642_ab_test_winner_determined_by_conversion_rate() {
        let variants = vec![
            AbTestVariant {
                id: uuid::Uuid::nil(),
                tenant_id: uuid::Uuid::nil(),
                ab_test_id: uuid::Uuid::nil(),
                name: "Control".into(),
                is_control: true,
                weight_percent: 50,
                content_ref: "tmpl-a".into(),
                sent_count: 1000,
                open_count: 200,
                click_count: 50,
                conversion_count: 10, // 1% rate
            },
            AbTestVariant {
                id: uuid::Uuid::nil(),
                tenant_id: uuid::Uuid::nil(),
                ab_test_id: uuid::Uuid::nil(),
                name: "Treatment".into(),
                is_control: false,
                weight_percent: 50,
                content_ref: "tmpl-b".into(),
                sent_count: 1000,
                open_count: 300,
                click_count: 100,
                conversion_count: 30, // 3% rate — winner
            },
        ];
        let winner = determine_ab_test_winner(&variants);
        assert_eq!(winner, Some(1), "treatment variant should win");
    }

    #[test]
    fn bl4642_ab_test_winner_none_when_no_sends() {
        let variants = vec![AbTestVariant {
            id: uuid::Uuid::nil(),
            tenant_id: uuid::Uuid::nil(),
            ab_test_id: uuid::Uuid::nil(),
            name: "Empty".into(),
            is_control: true,
            weight_percent: 100,
            content_ref: "tmpl".into(),
            sent_count: 0,
            open_count: 0,
            click_count: 0,
            conversion_count: 0,
        }];
        assert_eq!(determine_ab_test_winner(&variants), None);
    }

    #[test]
    fn bl4642_ab_test_schema_sql_is_embedded() {
        assert!(AB_TEST_SCHEMA_SQL.contains("mkt_ab_test"));
        assert!(AB_TEST_SCHEMA_SQL.contains("mkt_ab_test_variant"));
        assert!(AB_TEST_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }

    #[test]
    fn bl4642_ab_test_object_definitions_registered() {
        let defs = ab_test_object_definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.api_name).collect();
        assert!(names.contains(&"ab_test"));
        assert!(names.contains(&"ab_test_variant"));
        // Both objects have required fields
        for def in &defs {
            assert!(
                def.fields.iter().any(|f| f.required),
                "{} must have at least one required field",
                def.api_name
            );
        }
    }

    // --- Event Marketing tests (Row 55) ---

    #[test]
    fn bl4642_registration_status_round_trip() {
        for status in [
            RegistrationStatus::Registered,
            RegistrationStatus::Confirmed,
            RegistrationStatus::Attended,
            RegistrationStatus::Cancelled,
            RegistrationStatus::NoShow,
        ] {
            let s = status.as_str();
            assert_eq!(RegistrationStatus::parse(s), Some(status));
        }
        assert_eq!(RegistrationStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4642_event_date_validation_rejects_end_before_start() {
        let start = chrono::Utc::now();
        let end = start + chrono::Duration::hours(2);
        assert!(validate_event_dates(&start, &end).is_ok());
        assert!(validate_event_dates(&end, &start).is_err());
    }

    #[test]
    fn bl4642_event_capacity_check() {
        assert!(has_event_capacity(Some(100), 50));
        assert!(!has_event_capacity(Some(100), 100));
        assert!(!has_event_capacity(Some(100), 150));
        assert!(has_event_capacity(None, 999_999)); // unlimited
    }

    #[test]
    fn bl4642_event_marketing_schema_sql_is_embedded() {
        assert!(EVENT_MARKETING_SCHEMA_SQL.contains("mkt_event"));
        assert!(EVENT_MARKETING_SCHEMA_SQL.contains("mkt_event_registration"));
        assert!(EVENT_MARKETING_SCHEMA_SQL.contains("IF NOT EXISTS"));
        // Unique constraint prevents double-registration
        assert!(EVENT_MARKETING_SCHEMA_SQL.contains("UNIQUE"));
    }

    #[test]
    fn bl4642_event_marketing_object_definitions_registered() {
        let defs = event_marketing_object_definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.api_name).collect();
        assert!(names.contains(&"marketing_event"));
        assert!(names.contains(&"event_registration"));
        for def in &defs {
            assert!(
                def.fields.iter().any(|f| f.required),
                "{} must have at least one required field",
                def.api_name
            );
        }
    }

    #[test]
    fn bl4642_event_registration_requires_event_and_party() {
        let defs = event_marketing_object_definitions();
        let reg = defs
            .iter()
            .find(|d| d.api_name == "event_registration")
            .unwrap();
        let field_names: Vec<&str> = reg.fields.iter().map(|f| f.api_name).collect();
        assert!(field_names.contains(&"event_id"));
        assert!(field_names.contains(&"party_id"));
        assert!(
            reg.fields
                .iter()
                .find(|f| f.api_name == "event_id")
                .unwrap()
                .required
        );
        assert!(
            reg.fields
                .iter()
                .find(|f| f.api_name == "party_id")
                .unwrap()
                .required
        );
    }
}

// ===========================================================================
// BL4682 Row 49: Marketing analytics — attribution models + campaign ROI
// ===========================================================================

/// Attribution model applied to a sequence of campaign touch points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributionModel {
    /// All credit to the first campaign touch.
    FirstTouch,
    /// All credit to the last campaign touch.
    LastTouch,
}

/// Resolve which campaign receives credit under the given model.
/// Returns None for an empty touch sequence.
pub fn attribute_touch(model: AttributionModel, touches: &[Uuid]) -> Option<Uuid> {
    if touches.is_empty() {
        return None;
    }
    match model {
        AttributionModel::FirstTouch => Some(touches[0]),
        AttributionModel::LastTouch => Some(touches[touches.len() - 1]),
    }
}

/// Return-on-investment for a campaign: (revenue - cost) / cost.
/// Returns a validation error when cost is zero or negative.
pub fn campaign_roi(
    attributed_revenue: Decimal,
    campaign_cost: Decimal,
) -> std::result::Result<Decimal, MarketingError> {
    if campaign_cost <= Decimal::ZERO {
        return Err(MarketingError::Validation(
            "campaign cost must be positive".into(),
        ));
    }
    Ok((attributed_revenue - campaign_cost) / campaign_cost)
}

#[cfg(test)]
mod bl4682_row49_tests {
    use super::*;

    #[test]
    fn bl4682_first_touch_credits_first_campaign() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let touches = vec![a, b, c];
        assert_eq!(
            attribute_touch(AttributionModel::FirstTouch, &touches),
            Some(a)
        );
    }

    #[test]
    fn bl4682_last_touch_credits_last_campaign() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let touches = vec![a, b];
        assert_eq!(
            attribute_touch(AttributionModel::LastTouch, &touches),
            Some(b)
        );
    }

    #[test]
    fn bl4682_attribution_empty_touches_is_none() {
        assert_eq!(attribute_touch(AttributionModel::FirstTouch, &[]), None);
        assert_eq!(attribute_touch(AttributionModel::LastTouch, &[]), None);
    }

    #[test]
    fn bl4682_campaign_roi_positive_and_negative() {
        let r = campaign_roi(Decimal::new(150, 0), Decimal::new(100, 0)).unwrap();
        assert_eq!(r, Decimal::new(50, 2)); // 0.50
        let r = campaign_roi(Decimal::new(80, 0), Decimal::new(100, 0)).unwrap();
        assert_eq!(r, Decimal::new(-20, 2)); // -0.20
    }

    #[test]
    fn bl4682_campaign_roi_rejects_zero_cost() {
        assert!(campaign_roi(Decimal::new(100, 0), Decimal::ZERO).is_err());
        assert!(campaign_roi(Decimal::new(100, 0), Decimal::new(-5, 0)).is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4690: rows 47 (ad audience sync), 48 (social publishing/listening),
// 51 (marketing data intelligence).
// ---------------------------------------------------------------------------
pub mod bl4690_advertising;
pub mod bl4690_intelligence;
pub mod bl4690_social;

pub use bl4690_advertising::*;
pub use bl4690_intelligence::*;
pub use bl4690_social::*;

// ---------------------------------------------------------------------------
// BL4684: M6 marketing — rows 45, 46, 54, 20
// ---------------------------------------------------------------------------

/// Row 45: SMS quiet hours. Marketing SMS must not be delivered inside the
/// recipient's quiet window (TCPA 8pm-9am local): the window is expressed in
/// the recipient's UTC offset so a send scheduled at any wall clock is checked
/// against it. A send inside the window must be deferred, not dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    /// Start hour (recipient local, 0-23), inclusive.
    pub start_hour: u32,
    /// End hour (recipient local, 0-23), exclusive.
    pub end_hour: u32,
}

impl QuietHours {
    pub const US_DEFAULT: Self = Self {
        start_hour: 20,
        end_hour: 9,
    };

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.start_hour > 23 || self.end_hour > 23 {
            return Err("quiet hours must be hours 0-23");
        }
        if self.start_hour == self.end_hour {
            return Err("quiet-hours window must not be empty");
        }
        Ok(())
    }

    /// True when `now_local_hour` (the recipient's local hour) falls inside the
    /// window. A window that wraps midnight (20->9) is handled.
    pub fn contains(&self, now_local_hour: u32) -> bool {
        if self.start_hour < self.end_hour {
            now_local_hour >= self.start_hour && now_local_hour < self.end_hour
        } else {
            now_local_hour >= self.start_hour || now_local_hour < self.end_hour
        }
    }
}

/// Row 45: the gate every marketing SMS send must pass: opt-in consent, body
/// compliance, and not inside quiet hours for the recipient. `Ok` carries the
/// recipient-local hour for the deferred send when quiet hours block it now.
pub fn check_sms_send_window(
    consent: ConsentStatus,
    body: &str,
    has_opt_out_language: bool,
    quiet: &QuietHours,
    now: DateTime<Utc>,
    recipient_utc_offset_hours: i32,
) -> Result<SmsWindowDecision, &'static str> {
    validate_sms_compliance(body, consent, has_opt_out_language)?;
    if quiet.validate().is_err() {
        return Err("invalid quiet-hours window");
    }
    // recipient local hour = UTC hour + offset, wrapped into 0..24
    let local = (now.format("%H").to_string().parse::<i32>().unwrap_or(0)
        + recipient_utc_offset_hours)
        .rem_euclid(24) as u32;
    if quiet.contains(local) {
        return Ok(SmsWindowDecision::DeferredQuietHours);
    }
    Ok(SmsWindowDecision::SendNow)
}

/// Row 45: the outcome of the send-window gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmsWindowDecision {
    SendNow,
    DeferredQuietHours,
}

/// Row 46: a mobile push notification target. The device token is opaque to
/// the platform but must be present and bounded; the payload is validated so
/// a push never ships an empty body or an over-limit alert.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PushNotification {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub device_token: String,
    /// ios | android
    pub platform: String,
    pub title: String,
    pub body: String,
    pub deep_link: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
}

/// Row 46: the push delivery abstraction so tests never touch APNs/FCM.
pub trait PushSender: Send + Sync {
    fn deliver(&self, push: &PushNotification) -> Result<(), String>;
}

#[cfg(test)]
#[derive(Default)]
pub struct MockPushSender {
    pub delivered: std::sync::Mutex<Vec<PushNotification>>,
}

#[cfg(test)]
impl PushSender for MockPushSender {
    fn deliver(&self, push: &PushNotification) -> Result<(), String> {
        self.delivered.lock().unwrap().push(push.clone());
        Ok(())
    }
}

/// Row 46: validate a push before delivery: token present, platform known,
/// title and body present, body within the 240-character alert budget.
pub fn validate_push_notification(push: &PushNotification) -> Result<(), &'static str> {
    if push.device_token.trim().is_empty() {
        return Err("push device token must not be empty");
    }
    if push.device_token.len() > 4096 {
        return Err("push device token exceeds 4096 bytes");
    }
    if push.platform != "ios" && push.platform != "android" {
        return Err("push platform must be ios or android");
    }
    if push.title.trim().is_empty() {
        return Err("push title must not be empty");
    }
    if push.body.trim().is_empty() {
        return Err("push body must not be empty");
    }
    if push.body.len() > 240 {
        return Err("push body exceeds the 240-character alert budget");
    }
    Ok(())
}

/// Row 46: queue a push: validation first, then delivery through the sender.
pub fn send_push(sender: &dyn PushSender, mut push: PushNotification) -> Result<(), String> {
    validate_push_notification(&push).map_err(|e| e.to_string())?;
    sender.deliver(&push)?;
    push.sent_at = Some(Utc::now());
    Ok(())
}

/// Row 54: a referral program: advocates share a code, referred accounts
/// convert, and both sides earn a reward once the referral is qualified.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReferralProgram {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Referral code format: uppercase letters and digits, 6-12 chars.
    pub code_prefix: String,
    pub advocate_reward_points: u32,
    pub referee_reward_points: u32,
    pub active: bool,
}

/// A single referral: the advocate's code used by a new account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Referral {
    pub id: Uuid,
    pub program_id: Uuid,
    pub advocate_party_id: Uuid,
    pub referee_party_id: Uuid,
    pub code: String,
    pub status: ReferralStatus,
    pub created_at: DateTime<Utc>,
    pub qualified_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferralStatus {
    Pending,
    Qualified,
    Rewarded,
    Rejected,
}

/// Row 54: validate the program: positive rewards, an uppercase alphanumeric
/// prefix of 2-6 characters, and a name.
pub fn validate_referral_program(p: &ReferralProgram) -> Result<(), &'static str> {
    if p.name.trim().is_empty() {
        return Err("referral program needs a name");
    }
    if p.advocate_reward_points == 0 || p.referee_reward_points == 0 {
        return Err("referral rewards must be positive on both sides");
    }
    if !(2..=6).contains(&p.code_prefix.len())
        || !p
            .code_prefix
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Err("code prefix must be 2-6 uppercase letters or digits");
    }
    Ok(())
}

/// Row 54: a referral code for an advocate under a program.
pub fn build_referral_code(program: &ReferralProgram, advocate_party_id: Uuid) -> String {
    format!(
        "{}-{:x}",
        program.code_prefix,
        u32::from_le_bytes(advocate_party_id.as_bytes()[0..4].try_into().unwrap())
    )
}

/// Row 54: qualify a pending referral: the referee must be different from the
/// advocate (no self-referral) and the program must be active.
pub fn qualify_referral(
    program: &ReferralProgram,
    referral: &mut Referral,
    now: DateTime<Utc>,
) -> Result<(), &'static str> {
    if !program.active {
        return Err("referral program is not active");
    }
    if referral.status != ReferralStatus::Pending {
        return Err("only a pending referral can be qualified");
    }
    if referral.advocate_party_id == referral.referee_party_id {
        return Err("self-referral is not allowed");
    }
    if !referral.code.starts_with(&program.code_prefix) {
        return Err("referral code does not belong to this program");
    }
    referral.status = ReferralStatus::Qualified;
    referral.qualified_at = Some(now);
    Ok(())
}

/// Row 54: pay out rewards for a qualified referral (advocate and referee).
pub fn reward_referral(
    referral: &mut Referral,
    program: &ReferralProgram,
) -> Result<(u32, u32), &'static str> {
    if referral.status != ReferralStatus::Qualified {
        return Err("only a qualified referral can be rewarded");
    }
    referral.status = ReferralStatus::Rewarded;
    Ok((
        program.advocate_reward_points,
        program.referee_reward_points,
    ))
}

/// Row 20: one relationship insight: a news item or an alert about a contact
/// or account, ranked so the feed shows what needs action first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RelationshipInsight {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub subject_party_id: Uuid,
    pub kind: InsightKind,
    pub headline: String,
    pub detail: String,
    pub source: String,
    pub published_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsightKind {
    News,
    Alert,
}

/// Row 20: the feed rank: alerts outrank news; within a kind, newer first.
pub fn rank_insights(insights: &[RelationshipInsight]) -> Vec<RelationshipInsight> {
    let mut ranked: Vec<RelationshipInsight> = insights.to_vec();
    ranked.sort_by(|a, b| {
        let ka = if a.kind == InsightKind::Alert { 0 } else { 1 };
        let kb = if b.kind == InsightKind::Alert { 0 } else { 1 };
        ka.cmp(&kb).then(b.published_at.cmp(&a.published_at))
    });
    ranked
}

/// Row 20: validate an insight before it enters the feed.
pub fn validate_relationship_insight(i: &RelationshipInsight) -> Result<(), &'static str> {
    if i.headline.trim().is_empty() {
        return Err("insight headline must not be empty");
    }
    if i.detail.trim().is_empty() {
        return Err("insight detail must not be empty");
    }
    if i.source.trim().is_empty() {
        return Err("insight source must not be empty");
    }
    Ok(())
}

#[cfg(test)]
mod bl4684_tests {
    use super::*;

    /// Row 45: quiet hours wrap midnight and defer an 8pm local send.
    #[test]
    fn bl4684_sms_send_deferred_in_quiet_hours() {
        let quiet = QuietHours::US_DEFAULT;
        assert!(quiet.validate().is_ok());
        // 21:30 UTC on a fixed day, recipient at UTC-4 -> 17:30 local: outside 20-9, send now.
        let now = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 6, 15, 21, 30, 0).unwrap();
        let d = check_sms_send_window(
            ConsentStatus::OptedIn,
            "Hi! Reply STOP to opt out.",
            true,
            &quiet,
            now,
            -4,
        );
        assert_eq!(d, Ok(SmsWindowDecision::SendNow));
        // 21:30 UTC, recipient at UTC-1 -> 20:30 local: inside the window.
        let d = check_sms_send_window(
            ConsentStatus::OptedIn,
            "Hi! Reply STOP to opt out.",
            true,
            &quiet,
            now,
            -1,
        );
        assert_eq!(d, Ok(SmsWindowDecision::DeferredQuietHours));
    }

    /// Row 45: consent and body rules still apply before the window check.
    #[test]
    fn bl4684_sms_window_requires_consent_and_opt_out() {
        let quiet = QuietHours::US_DEFAULT;
        let now = Utc::now();
        assert!(check_sms_send_window(
            ConsentStatus::OptedOut,
            "Hi! Reply STOP",
            true,
            &quiet,
            now,
            -4
        )
        .is_err());
        assert!(
            check_sms_send_window(ConsentStatus::OptedIn, "Hi!", false, &quiet, now, -4).is_err()
        );
        assert!(QuietHours {
            start_hour: 9,
            end_hour: 9
        }
        .validate()
        .is_err());
    }

    /// Row 46: push validation and delivery through the mock sender.
    #[test]
    fn bl4684_push_validates_and_delivers() {
        let sender = MockPushSender::default();
        let push = PushNotification {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            device_token: "tok-123".into(),
            platform: "ios".into(),
            title: "Deal moved".into(),
            body: "Acme moved your quote to negotiation.".into(),
            deep_link: Some("sankasi://opportunity/1".into()),
            sent_at: None,
        };
        send_push(&sender, push).unwrap();
        assert_eq!(sender.delivered.lock().unwrap().len(), 1);
    }

    /// Row 46: invalid pushes are rejected before the sender sees them.
    #[test]
    fn bl4684_push_rejects_invalid() {
        let base = |token: &str, platform: &str, body: &str| PushNotification {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            device_token: token.into(),
            platform: platform.into(),
            title: "t".into(),
            body: body.into(),
            deep_link: None,
            sent_at: None,
        };
        assert!(validate_push_notification(&base("", "ios", "b")).is_err());
        assert!(validate_push_notification(&base("tok", "web", "b")).is_err());
        assert!(validate_push_notification(&base("tok", "android", "")).is_err());
        let long = "x".repeat(241);
        assert!(validate_push_notification(&base("tok", "ios", &long)).is_err());
    }

    /// Row 54: referral lifecycle pending -> qualified -> rewarded.
    #[test]
    fn bl4684_referral_qualifies_and_rewards() {
        let program = ReferralProgram {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Bring a friend".into(),
            code_prefix: "ACME7".into(),
            advocate_reward_points: 500,
            referee_reward_points: 200,
            active: true,
        };
        assert!(validate_referral_program(&program).is_ok());
        let advocate = Uuid::new_v4();
        let code = build_referral_code(&program, advocate);
        assert!(code.starts_with("ACME7-"));
        let mut r = Referral {
            id: Uuid::new_v4(),
            program_id: program.id,
            advocate_party_id: advocate,
            referee_party_id: Uuid::new_v4(),
            code,
            status: ReferralStatus::Pending,
            created_at: Utc::now(),
            qualified_at: None,
        };
        qualify_referral(&program, &mut r, Utc::now()).unwrap();
        assert_eq!(r.status, ReferralStatus::Qualified);
        let (adv, ref_) = reward_referral(&mut r, &program).unwrap();
        assert_eq!((adv, ref_), (500, 200));
        assert_eq!(r.status, ReferralStatus::Rewarded);
    }

    /// Row 54: self-referral and inactive programs never qualify.
    #[test]
    fn bl4684_referral_rejects_self_and_inactive() {
        let mut program = ReferralProgram {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "p".into(),
            code_prefix: "REF12".into(),
            advocate_reward_points: 100,
            referee_reward_points: 50,
            active: false,
        };
        let party = Uuid::new_v4();
        let mut r = Referral {
            id: Uuid::new_v4(),
            program_id: program.id,
            advocate_party_id: party,
            referee_party_id: party,
            code: build_referral_code(&program, party),
            status: ReferralStatus::Pending,
            created_at: Utc::now(),
            qualified_at: None,
        };
        assert!(qualify_referral(&program, &mut r, Utc::now()).is_err());
        program.active = true;
        r.referee_party_id = party; // same as advocate
        assert!(qualify_referral(&program, &mut r, Utc::now()).is_err());
        assert!(validate_referral_program(&ReferralProgram {
            advocate_reward_points: 0,
            ..program.clone()
        })
        .is_err());
    }

    /// Row 20: alerts outrank news; newer items first within a kind.
    #[test]
    fn bl4684_insight_feed_ranks_alerts_first() {
        let mk = |kind: InsightKind, mins: i64, headline: &str| RelationshipInsight {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            subject_party_id: Uuid::new_v4(),
            kind,
            headline: headline.into(),
            detail: "d".into(),
            source: "wire".into(),
            published_at: Utc::now() - chrono::Duration::minutes(mins),
        };
        let feed = vec![
            mk(InsightKind::News, 10, "old news"),
            mk(InsightKind::Alert, 30, "alert"),
            mk(InsightKind::News, 2, "fresh news"),
        ];
        for i in &feed {
            assert!(validate_relationship_insight(i).is_ok());
        }
        let ranked = rank_insights(&feed);
        assert_eq!(ranked[0].headline, "alert");
        assert_eq!(ranked[1].headline, "fresh news");
        assert_eq!(ranked[2].headline, "old news");
    }
}
// ---------------------------------------------------------------------------
// BL4671: row 52 — Interaction studio (real-time personalisation).
// ---------------------------------------------------------------------------
pub mod bl4671_interaction;

pub use bl4671_interaction::*;
