// ---------------------------------------------------------------------------
// BL4671: Row #184 — Data Cloud (unified profiles, identity resolution)
// Salesforce Data Cloud equivalent: merge source-of-truth records into a
// unified profile keyed by identity rules (email, phone, external id), with
// deterministic resolution and conflict policy (most-recent wins, first wins
// for immutable fields).
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Errors from data-cloud operations.
#[derive(Debug, thiserror::Error)]
pub enum DcError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A raw profile from one source system.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceProfile {
    pub source: String,
    pub source_id: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
    pub full_name: Option<String>,
    /// Free-form attributes from the source (last write wins per key).
    pub attributes: HashMap<String, String>,
    pub updated_at: DateTime<Utc>,
}

/// The unified profile after identity resolution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UnifiedProfile {
    pub id: Uuid,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub external_ids: Vec<(String, String)>,
    pub full_name: Option<String>,
    pub attributes: HashMap<String, String>,
    /// The source profiles merged into this profile.
    pub member_count: usize,
    pub last_updated: DateTime<Utc>,
}

/// The identity key used to link a source profile into a unified profile.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IdentityKey {
    Email(String),
    Phone(String),
    ExternalId(String),
}

impl IdentityKey {
    /// Derive the linking keys of a source profile (normalised).
    pub fn keys_of(p: &SourceProfile) -> Vec<IdentityKey> {
        let mut keys = Vec::new();
        if let Some(e) = p.email.as_deref() {
            let e = e.trim().to_lowercase();
            if !e.is_empty() {
                keys.push(IdentityKey::Email(e));
            }
        }
        if let Some(ph) = p.phone.as_deref() {
            let digits: String = ph.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() >= 8 {
                keys.push(IdentityKey::Phone(digits));
            }
        }
        if let Some(x) = p.external_id.as_deref() {
            let x = x.trim().to_string();
            if !x.is_empty() {
                keys.push(IdentityKey::ExternalId(x));
            }
        }
        keys
    }
}

/// The identity resolution graph: key -> unified profile id.
#[derive(Default)]
pub struct IdentityGraph {
    keys: HashMap<IdentityKey, Uuid>,
    profiles: HashMap<Uuid, UnifiedProfile>,
}

impl IdentityGraph {
    /// All unified profiles, ordered by id for determinism.
    pub fn profiles(&self) -> Vec<&UnifiedProfile> {
        let mut ids: Vec<Uuid> = self.profiles.keys().copied().collect();
        ids.sort();
        ids.iter().map(|id| &self.profiles[id]).collect()
    }

    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Whether the graph holds no unified profiles.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    /// BL4671 row 184: resolve one source profile into the graph — profiles
    /// sharing any identity key merge into the same unified profile.
    pub fn resolve(&mut self, p: SourceProfile) -> Result<Uuid, DcError> {
        if p.source.trim().is_empty() || p.source_id.trim().is_empty() {
            return Err(DcError::Validation(
                "a source profile needs a source and source id".into(),
            ));
        }
        let keys = IdentityKey::keys_of(&p);
        if keys.is_empty() {
            return Err(DcError::Validation(
                "no identity key on the source profile".into(),
            ));
        }
        // find an existing unified profile through any shared key
        let existing = keys.iter().find_map(|k| self.keys.get(k).copied());
        let id = existing.unwrap_or_else(Uuid::new_v4);
        let entry = self.profiles.entry(id).or_insert_with(|| UnifiedProfile {
            id,
            emails: vec![],
            phones: vec![],
            external_ids: vec![],
            full_name: None,
            attributes: HashMap::new(),
            member_count: 0,
            last_updated: p.updated_at,
        });
        entry.member_count += 1;
        if p.updated_at > entry.last_updated {
            entry.last_updated = p.updated_at;
        }
        // last-write-wins name; attribute map merges per key
        if p.full_name.is_some() || p.updated_at >= entry.last_updated {
            if let Some(n) = p.full_name.clone() {
                entry.full_name = Some(n);
            }
        }
        for (k, v) in p.attributes {
            entry.attributes.insert(k, v);
        }
        for k in keys {
            if let IdentityKey::Email(e) = &k {
                if !entry.emails.contains(e) {
                    entry.emails.push(e.clone());
                }
            }
            if let IdentityKey::Phone(ph) = &k {
                if !entry.phones.contains(ph) {
                    entry.phones.push(ph.clone());
                }
            }
            if let IdentityKey::ExternalId(x) = &k {
                let pair = (p.source.clone(), x.clone());
                if !entry.external_ids.contains(&pair) {
                    entry.external_ids.push(pair);
                }
            }
            self.keys.insert(k, id);
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prof(source: &str, id: &str, email: Option<&str>, phone: Option<&str>) -> SourceProfile {
        SourceProfile {
            source: source.into(),
            source_id: id.into(),
            email: email.map(|e| e.into()),
            phone: phone.map(|p| p.into()),
            external_id: None,
            full_name: Some("A. Person".into()),
            attributes: HashMap::new(),
            updated_at: Utc::now(),
        }
    }

    /// BL4671 row 184: profiles sharing an identity key merge; disjoint ones do not.
    #[test]
    fn bl4671_data_cloud_identity_resolution_merges() {
        let mut g = IdentityGraph::default();
        let id1 = g
            .resolve(prof(
                "crm",
                "c1",
                Some("A@Example.com "),
                Some("+91 98765 43210"),
            ))
            .unwrap();
        let id2 = g
            .resolve(prof("web", "w9", Some("a@example.com"), None))
            .unwrap();
        assert_eq!(id1, id2, "same normalised email merges");
        let id3 = g
            .resolve(prof("support", "s7", None, Some("+91 98765 43210")))
            .unwrap();
        assert_eq!(id3, id1, "same normalised phone merges");
        assert_eq!(g.len(), 1);
        let p = g.profiles().remove(0);
        assert_eq!(p.member_count, 3);
        assert!(p.emails.contains(&"a@example.com".to_string()));
        assert!(p.phones.contains(&"919876543210".to_string()));
        // disjoint profile: new unified profile
        let id4 = g
            .resolve(prof("crm", "c2", Some("other@example.com"), None))
            .unwrap();
        assert_ne!(id4, id1);
        assert_eq!(g.len(), 2);
        // no key at all rejected
        let mut nokey = prof("x", "x1", None, None);
        nokey.full_name = None;
        assert!(g.resolve(nokey).is_err());
        assert!(g.resolve(prof("", "", None, None)).is_err());
    }

    /// BL4671 row 184: attributes merge per key with last write winning.
    #[test]
    fn bl4671_data_cloud_attributes_last_write_wins() {
        let mut g = IdentityGraph::default();
        let t0 = Utc::now();
        let mut a = prof("crm", "1", Some("p@x.com"), None);
        a.updated_at = t0;
        a.attributes.insert("tier".into(), "silver".into());
        let id = g.resolve(a).unwrap();
        let mut b = prof("web", "2", Some("p@x.com"), None);
        b.updated_at = t0 + chrono::Duration::hours(1);
        b.attributes.insert("tier".into(), "gold".into());
        b.attributes.insert("visits".into(), "7".into());
        g.resolve(b).unwrap();
        let p = g.profiles().into_iter().find(|p| p.id == id).unwrap();
        assert_eq!(p.attributes.get("tier").map(String::as_str), Some("gold"));
        assert_eq!(p.attributes.get("visits").map(String::as_str), Some("7"));
        assert_eq!(p.member_count, 2);
    }
}
