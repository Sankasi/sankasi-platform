// ---------------------------------------------------------------------------
// BL4690: Row #47 — Advertising studio (ad audience sync)
// Salesforce Advertising Studio equivalent: build ad audiences from CRM
// segments and sync them to ad platforms. Platform access goes through the
// [`AudienceSyncTarget`] trait; tests inject a mock, never the network.
// ---------------------------------------------------------------------------

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

/// Errors from advertising operations.
#[derive(Debug, thiserror::Error)]
pub enum AdError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("audience sync failed: {0}")]
    SyncFailed(String),
}

/// An ad audience built from a CRM segment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdAudience {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub member_ids: Vec<Uuid>,
    /// Segment attributes the ad platform can target on (e.g. city, plan tier).
    pub attributes: HashMap<String, String>,
}

/// Input for building an audience.
#[derive(Debug, Clone)]
pub struct CreateAudienceInput {
    pub name: String,
    pub member_ids: Vec<Uuid>,
    pub attributes: HashMap<String, String>,
}

/// An ad platform that accepts audience uploads.
pub trait AudienceSyncTarget: Send + Sync {
    /// Upload the audience; returns the number of members the platform accepted.
    fn push_audience(&self, audience: &AdAudience) -> Result<u32, AdError>;
}

/// Test double that records every push without any network I/O.
#[derive(Default)]
pub struct MockAudienceSync {
    pub pushed: Mutex<Vec<AdAudience>>,
    /// When set, every push fails with this message (to test error paths).
    pub fail_with: Option<String>,
}

impl AudienceSyncTarget for MockAudienceSync {
    fn push_audience(&self, audience: &AdAudience) -> Result<u32, AdError> {
        if let Some(msg) = &self.fail_with {
            return Err(AdError::SyncFailed(msg.clone()));
        }
        self.pushed.lock().unwrap().push(audience.clone());
        Ok(audience.member_ids.len() as u32)
    }
}

/// The report of one audience sync.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncReport {
    pub audience_id: Uuid,
    pub members_offered: u32,
    pub members_accepted: u32,
}

/// BL4690 row 47: build an ad audience from segment members.
pub fn create_audience(
    tenant_id: Uuid,
    input: &CreateAudienceInput,
) -> Result<AdAudience, AdError> {
    if input.name.trim().is_empty() {
        return Err(AdError::Validation(
            "audience name must not be empty".into(),
        ));
    }
    if input.member_ids.is_empty() {
        return Err(AdError::Validation(
            "an audience needs at least one member".into(),
        ));
    }
    if input.member_ids.len()
        != input
            .member_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
    {
        return Err(AdError::Validation(
            "audience members must be distinct".into(),
        ));
    }
    Ok(AdAudience {
        id: Uuid::new_v4(),
        tenant_id,
        name: input.name.trim().to_string(),
        member_ids: input.member_ids.clone(),
        attributes: input.attributes.clone(),
    })
}

/// BL4690 row 47: sync an audience to an ad platform through the trait.
pub fn sync_audience(
    target: &dyn AudienceSyncTarget,
    audience: &AdAudience,
) -> Result<SyncReport, AdError> {
    let accepted = target.push_audience(audience)?;
    if accepted > audience.member_ids.len() as u32 {
        return Err(AdError::SyncFailed(format!(
            "platform accepted {accepted} members but the audience holds only {}",
            audience.member_ids.len()
        )));
    }
    Ok(SyncReport {
        audience_id: audience.id,
        members_offered: audience.member_ids.len() as u32,
        members_accepted: accepted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audience(n_members: usize) -> AdAudience {
        let mut attrs = HashMap::new();
        attrs.insert("city".to_string(), "Pune".to_string());
        create_audience(
            Uuid::new_v4(),
            &CreateAudienceInput {
                name: "Q1 upsell".into(),
                member_ids: (0..n_members).map(|_| Uuid::new_v4()).collect(),
                attributes: attrs,
            },
        )
        .unwrap()
    }

    /// BL4690 row 47: audience creation validates name, members and duplicates.
    #[test]
    fn bl4690_ad_audience_create_validates() {
        let err = create_audience(
            Uuid::new_v4(),
            &CreateAudienceInput {
                name: "  ".into(),
                member_ids: vec![Uuid::new_v4()],
                attributes: HashMap::new(),
            },
        )
        .unwrap_err();
        assert!(matches!(err, AdError::Validation(_)));
        let err = create_audience(
            Uuid::new_v4(),
            &CreateAudienceInput {
                name: "x".into(),
                member_ids: vec![],
                attributes: HashMap::new(),
            },
        )
        .unwrap_err();
        assert!(matches!(err, AdError::Validation(_)));
        let m = Uuid::new_v4();
        let err = create_audience(
            Uuid::new_v4(),
            &CreateAudienceInput {
                name: "x".into(),
                member_ids: vec![m, m],
                attributes: HashMap::new(),
            },
        )
        .unwrap_err();
        assert!(matches!(err, AdError::Validation(_)), "duplicates rejected");
        let a = audience(3);
        assert_eq!(a.member_ids.len(), 3);
        assert_eq!(a.attributes.get("city").map(String::as_str), Some("Pune"));
    }

    /// BL4690 row 47: the audience syncs to the (mocked) ad platform and reports counts.
    #[test]
    fn bl4690_ad_audience_sync_via_mock() {
        let mock = MockAudienceSync::default();
        let a = audience(5);
        let report = sync_audience(&mock, &a).unwrap();
        assert_eq!(report.members_offered, 5);
        assert_eq!(report.members_accepted, 5);
        assert_eq!(report.audience_id, a.id);
        assert_eq!(mock.pushed.lock().unwrap().len(), 1);
        assert_eq!(*mock.pushed.lock().unwrap().first().unwrap(), a);
    }

    /// BL4690 row 47: a failing platform surfaces its error and nothing is recorded as pushed.
    #[test]
    fn bl4690_ad_audience_sync_failure_propagates() {
        let mock = MockAudienceSync {
            fail_with: Some("rate limited".into()),
            ..Default::default()
        };
        let a = audience(2);
        let err = sync_audience(&mock, &a).unwrap_err();
        assert!(matches!(err, AdError::SyncFailed(m) if m == "rate limited"));
        assert!(mock.pushed.lock().unwrap().is_empty());
    }
}
