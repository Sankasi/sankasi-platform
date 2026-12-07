// ---------------------------------------------------------------------------
// BL4671: Row #52 — Interaction studio (real-time personalisation)
// Salesforce Interaction Studio equivalent: track visitor events on a session,
// build a profile, and pick the next best offer per channel from promotion
// catalogue. Scoring is deterministic so tests exercise the real API.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Errors from interaction-studio operations.
#[derive(Debug, thiserror::Error)]
pub enum IsError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A behavioural event captured for a visitor session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InteractionEvent {
    pub session_id: Uuid,
    pub kind: EventKind,
    /// Catalogue item the event was on (product, offer, page).
    pub item: String,
    pub weight: u32,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    View,
    Click,
    AddToCart,
    Purchase,
}

impl EventKind {
    /// Base interest signal strength of the event.
    pub fn base_weight(self) -> u32 {
        match self {
            Self::View => 1,
            Self::Click => 3,
            Self::AddToCart => 6,
            Self::Purchase => 10,
        }
    }
}

/// The visitor's aggregated interest profile for the session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InterestProfile {
    pub session_id: Uuid,
    /// item -> accumulated interest score.
    pub interests: HashMap<String, u32>,
}

/// BL4671 row 52: validate and fold one event into the session profile.
pub fn track(profile: &mut InterestProfile, event: InteractionEvent) -> Result<u32, IsError> {
    if event.session_id != profile.session_id {
        return Err(IsError::Validation(
            "event belongs to a different session".into(),
        ));
    }
    if event.item.trim().is_empty() {
        return Err(IsError::Validation("an event needs an item".into()));
    }
    if event.weight == 0 {
        return Err(IsError::Validation("event weight must be positive".into()));
    }
    let score = event.kind.base_weight().saturating_mul(event.weight);
    *profile
        .interests
        .entry(event.item.trim().to_string())
        .or_insert(0) += score;
    Ok(profile.interests.values().sum())
}

/// A promotion that personalisation may surface.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Offer {
    pub id: Uuid,
    pub item: String,
    /// Channels the offer may render on.
    pub channels: Vec<String>,
    pub priority: u32,
}

/// The personalisation decision: the best offer for a channel.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub offer_id: Uuid,
    pub item: String,
    pub interest_score: u32,
}

/// BL4671 row 52: next-best-offer — the offer whose item the visitor is most
/// interested in, restricted to the channel; ties break on priority then id.
pub fn next_best_offer(
    offers: &[Offer],
    profile: &InterestProfile,
    channel: &str,
) -> Result<Decision, IsError> {
    if channel.trim().is_empty() {
        return Err(IsError::Validation("a channel is required".into()));
    }
    offers
        .iter()
        .filter(|o| o.channels.iter().any(|c| c == channel))
        .max_by_key(|o| {
            (
                profile.interests.get(&o.item).copied().unwrap_or(0),
                o.priority,
                o.id,
            )
        })
        .map(|o| Decision {
            offer_id: o.id,
            item: o.item.clone(),
            interest_score: profile.interests.get(&o.item).copied().unwrap_or(0),
        })
        .ok_or_else(|| IsError::Validation(format!("no offers eligible for channel {channel}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(_id: &str, item: &str, channels: &[&str], priority: u32) -> Offer {
        Offer {
            id: Uuid::new_v4(),
            item: item.into(),
            channels: channels.iter().map(|c| c.to_string()).collect(),
            priority,
        }
    }

    /// BL4671 row 52: events fold into weighted interests with validation.
    #[test]
    fn bl4671_interaction_tracks_weighted_interests() {
        let session = Uuid::new_v4();
        let mut p = InterestProfile {
            session_id: session,
            interests: HashMap::new(),
        };
        let mk = |kind, item: &str, weight| InteractionEvent {
            session_id: session,
            kind,
            item: item.into(),
            weight,
            at: Utc::now(),
        };
        track(&mut p, mk(EventKind::View, "running-shoes", 2)).unwrap();
        track(&mut p, mk(EventKind::Click, "running-shoes", 1)).unwrap();
        track(&mut p, mk(EventKind::AddToCart, "running-shoes", 1)).unwrap();
        track(&mut p, mk(EventKind::Purchase, "tennis-racket", 1)).unwrap();
        // view 1*2 + click 3*1 + cart 6*1 = 11; purchase 10*1
        assert_eq!(p.interests.get("running-shoes"), Some(&11));
        assert_eq!(p.interests.get("tennis-racket"), Some(&10));
        // validation: wrong session, empty item, zero weight
        let mut other = InterestProfile {
            session_id: Uuid::new_v4(),
            interests: HashMap::new(),
        };
        assert!(track(&mut other, mk(EventKind::View, "x", 1)).is_err());
        assert!(track(&mut p, mk(EventKind::View, "  ", 1)).is_err());
        assert!(track(&mut p, mk(EventKind::View, "x", 0)).is_err());
    }

    /// BL4671 row 52: next-best-offer ranks by interest within the channel.
    #[test]
    fn bl4671_interaction_next_best_offer_per_channel() {
        let session = Uuid::new_v4();
        let mut p = InterestProfile {
            session_id: session,
            interests: HashMap::new(),
        };
        p.interests.insert("running-shoes".into(), 11);
        p.interests.insert("tennis-racket".into(), 10);
        let offers = vec![
            offer("web-shoes", "running-shoes", &["web", "email"], 1),
            offer("web-racket", "tennis-racket", &["web"], 9),
            offer("mobile-shoes", "running-shoes", &["mobile"], 5),
        ];
        // web: 11 > 10 (interest wins over priority)
        let d = next_best_offer(&offers, &p, "web").unwrap();
        assert_eq!(d.item, "running-shoes");
        assert_eq!(d.interest_score, 11);
        // email: only the shoes offer is eligible
        let d = next_best_offer(&offers, &p, "email").unwrap();
        assert_eq!(d.offer_id, offers[0].id);
        // a channel with no offers errors
        let err = next_best_offer(&offers, &p, "sms").unwrap_err();
        assert!(matches!(err, IsError::Validation(_)));
        // tie on interest breaks on priority
        let mut p2 = InterestProfile {
            session_id: session,
            interests: HashMap::new(),
        };
        p2.interests.insert("a".into(), 5);
        p2.interests.insert("b".into(), 5);
        let tied = vec![
            offer("o-a", "a", &["web"], 1),
            offer("o-b", "b", &["web"], 7),
        ];
        assert_eq!(next_best_offer(&tied, &p2, "web").unwrap().item, "b");
        assert!(next_best_offer(&offers, &p, "").is_err());
    }
}
