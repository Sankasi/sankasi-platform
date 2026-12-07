//! BL4686: M6 integration — central master data distribution (row 331).
//! Distribution lists route governed master-data records from the central
//! MDG hub to recipient systems.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Transport a recipient system accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionTransport {
    /// REST push to the recipient's endpoint.
    Rest,
    /// IDoc-style file drop.
    File,
    /// Message-bus topic.
    Queue,
}

impl DistributionTransport {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rest => "rest",
            Self::File => "file",
            Self::Queue => "queue",
        }
    }
}

/// When a distribution list fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionTrigger {
    /// Every approved change is pushed immediately.
    OnApproval,
    /// Batched once per schedule window.
    ScheduledBatch,
}

/// One recipient system subscribed to an object type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionRecipient {
    pub system_id: String,
    pub transport: DistributionTransport,
    /// Fields the recipient is allowed to receive; empty = all.
    pub field_filter: Vec<String>,
    pub active: bool,
}

/// A distribution list: which systems receive which governed object type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionList {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Governed object type, e.g. "customer".
    pub object_type: String,
    pub trigger: DistributionTrigger,
    pub recipients: Vec<DistributionRecipient>,
    pub created_at: DateTime<Utc>,
}

/// One outbound distribution record produced for a recipient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionRecord {
    pub recipient_system: String,
    pub object_type: String,
    pub record_id: Uuid,
    /// Payload after the recipient's field filter is applied.
    pub payload: serde_json::Value,
    pub transport: DistributionTransport,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DistributionError {
    NoRecipients,
    AllRecipientsInactive,
    EmptyObjectType,
}

impl DistributionList {
    /// Build the outbound records for an approved master-data change: one per
    /// active recipient, each filtered to the recipient's allowed fields.
    pub fn distribute(
        &self,
        record_id: Uuid,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<Vec<DistributionRecord>, DistributionError> {
        if self.object_type.trim().is_empty() {
            return Err(DistributionError::EmptyObjectType);
        }
        if self.recipients.is_empty() {
            return Err(DistributionError::NoRecipients);
        }
        let active: Vec<&DistributionRecipient> =
            self.recipients.iter().filter(|r| r.active).collect();
        if active.is_empty() {
            return Err(DistributionError::AllRecipientsInactive);
        }
        Ok(active
            .into_iter()
            .map(|r| {
                let payload = if r.field_filter.is_empty() {
                    record.clone()
                } else {
                    serde_json::Value::Object(
                        record
                            .as_object()
                            .map(|obj| {
                                obj.iter()
                                    .filter(|(k, _)| r.field_filter.iter().any(|f| f == *k))
                                    .map(|(k, v)| (k.clone(), v.clone()))
                                    .collect::<serde_json::Map<String, serde_json::Value>>()
                            })
                            .unwrap_or_default(),
                    )
                };
                DistributionRecord {
                    recipient_system: r.system_id.clone(),
                    object_type: self.object_type.clone(),
                    record_id,
                    payload,
                    transport: r.transport,
                    created_at: now,
                }
            })
            .collect())
    }
}

// ---------------------------------------------------------------------------
// BL4686 tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4686_tests {
    use super::*;

    fn recipient(system: &str, active: bool, fields: Vec<String>) -> DistributionRecipient {
        DistributionRecipient {
            system_id: system.into(),
            transport: DistributionTransport::Rest,
            field_filter: fields,
            active,
        }
    }

    fn list(recipients: Vec<DistributionRecipient>) -> DistributionList {
        DistributionList {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_type: "customer".into(),
            trigger: DistributionTrigger::OnApproval,
            recipients,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4686_distribution_fans_out_to_active_recipients() {
        let l = list(vec![
            recipient("s4-erp", true, vec![]),
            recipient("crm", true, vec!["name".into(), "email".into()]),
            recipient("legacy", false, vec![]),
        ]);
        let record = serde_json::json!({
            "name": "Acme GmbH",
            "email": "a@acme.de",
            "credit_limit": "90000"
        });
        let out = l.distribute(Uuid::new_v4(), &record, Utc::now()).unwrap();
        assert_eq!(out.len(), 2, "the inactive legacy system gets nothing");
        let erp = out.iter().find(|r| r.recipient_system == "s4-erp").unwrap();
        assert_eq!(erp.payload, record, "no field filter means the full record");
        let crm = out.iter().find(|r| r.recipient_system == "crm").unwrap();
        assert!(crm.payload.get("name").is_some());
        assert!(
            crm.payload.get("credit_limit").is_none(),
            "filtered fields are stripped"
        );
    }

    #[test]
    fn bl4686_distribution_rejects_empty_and_inactive_lists() {
        let now = Utc::now();
        let rid = Uuid::new_v4();
        let record = serde_json::json!({"name": "x"});
        assert_eq!(
            list(vec![]).distribute(rid, &record, now),
            Err(DistributionError::NoRecipients)
        );
        assert_eq!(
            list(vec![recipient("s4", false, vec![])]).distribute(rid, &record, now),
            Err(DistributionError::AllRecipientsInactive)
        );
        let mut l = list(vec![recipient("s4", true, vec![])]);
        l.object_type = "  ".into();
        assert_eq!(
            l.distribute(rid, &record, now),
            Err(DistributionError::EmptyObjectType)
        );
    }
}
