//! BL4685: COVERAGE row 77 — content moderation for community/portal content
//! (flagging, approval). Pure domain logic over the portal's community
//! pages and user-generated content; no DB required for the rules.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Kinds of content a member can flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    Post,
    Comment,
    Review,
    Question,
    Answer,
}

impl ContentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Post => "post",
            Self::Comment => "comment",
            Self::Review => "review",
            Self::Question => "question",
            Self::Answer => "answer",
        }
    }
}

/// A member's flag against a piece of content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentFlag {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub content_id: Uuid,
    pub content_type: ContentType,
    pub flagged_by: Uuid,
    pub reason: FlagReason,
    pub detail: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Why the content was flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagReason {
    Spam,
    Abuse,
    OffTopic,
    Misinformation,
    Other,
}

impl FlagReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Abuse => "abuse",
            Self::OffTopic => "off_topic",
            Self::Misinformation => "misinformation",
            Self::Other => "other",
        }
    }
}

/// Moderation state of a piece of content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModerationState {
    Visible,
    Flagged,
    Approved,
    Removed,
}

impl ModerationState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Flagged => "flagged",
            Self::Approved => "approved",
            Self::Removed => "removed",
        }
    }
}

/// A content item moving through the moderation queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModerationItem {
    pub content_id: Uuid,
    pub content_type: ContentType,
    pub tenant_id: Uuid,
    pub state: ModerationState,
    pub flags: Vec<ContentFlag>,
    pub unique_flaggers: Vec<Uuid>,
    pub decided_by: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
}

impl ModerationItem {
    /// Open a moderation item for freshly submitted content.
    pub fn new(tenant_id: Uuid, content_id: Uuid, content_type: ContentType) -> Self {
        Self {
            content_id,
            content_type,
            tenant_id,
            state: ModerationState::Visible,
            flags: Vec::new(),
            unique_flaggers: Vec::new(),
            decided_by: None,
            decided_at: None,
        }
    }

    /// Record a flag. A member can flag the same content only once; once
    /// the distinct flagger count reaches `auto_threshold` the content is
    /// automatically pulled from the visible state into Flagged (the
    /// moderation queue) pending a human decision.
    pub fn flag(
        &mut self,
        flag: ContentFlag,
        auto_threshold: u32,
    ) -> Result<ModerationState, String> {
        if self.state == ModerationState::Removed {
            return Err("content already removed".into());
        }
        if self.unique_flaggers.contains(&flag.flagged_by) {
            return Err("member has already flagged this content".into());
        }
        if flag.detail.as_deref().map(str::trim) == Some("") {
            return Err("flag detail must not be blank when provided".into());
        }
        self.unique_flaggers.push(flag.flagged_by);
        self.flags.push(flag);
        if self.unique_flaggers.len() as u32 >= auto_threshold
            && self.state == ModerationState::Visible
        {
            self.state = ModerationState::Flagged;
        }
        Ok(self.state)
    }

    /// A moderator approves the content: clears it back to Approved (stays
    /// published; flags retained for audit).
    pub fn approve(&mut self, moderator: Uuid, at: DateTime<Utc>) -> Result<(), String> {
        if self.state == ModerationState::Removed {
            return Err("cannot approve removed content".into());
        }
        self.state = ModerationState::Approved;
        self.decided_by = Some(moderator);
        self.decided_at = Some(at);
        Ok(())
    }

    /// A moderator removes the content (abuse confirmed).
    pub fn remove(&mut self, moderator: Uuid, at: DateTime<Utc>) -> Result<(), String> {
        self.state = ModerationState::Removed;
        self.decided_by = Some(moderator);
        self.decided_at = Some(at);
        Ok(())
    }

    /// Items waiting on a moderator decision.
    pub fn needs_review(&self) -> bool {
        self.state == ModerationState::Flagged
    }
}

/// Auto-moderation pre-check applied before a post is accepted: rejects
/// obvious spam signals so they never enter the queue.
pub fn pre_screen_content(title: &str, body: &str) -> Result<(), String> {
    let lowered = body.to_lowercase();
    let spam_markers = ["free money", "click here now", "crypto giveaway"];
    if spam_markers.iter().any(|m| lowered.contains(m)) {
        return Err("content rejected: spam signal".into());
    }
    if body.chars().filter(|c| c.is_ascii_digit()).count() >= 10 && lowered.contains("call") {
        return Err("content rejected: phone contact in body".into());
    }
    if title.trim().is_empty() && body.trim().is_empty() {
        return Err("content rejected: empty".into());
    }
    Ok(())
}

#[cfg(test)]
mod bl4685_tests {
    use super::*;

    fn flag(by: Uuid, reason: FlagReason) -> ContentFlag {
        ContentFlag {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            content_id: Uuid::new_v4(),
            content_type: ContentType::Post,
            flagged_by: by,
            reason,
            detail: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4685_row77_flag_then_auto_queue_at_threshold() {
        let mut item = ModerationItem::new(Uuid::new_v4(), Uuid::new_v4(), ContentType::Post);
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        assert_eq!(
            item.flag(flag(a, FlagReason::Spam), 3).unwrap(),
            ModerationState::Visible
        );
        assert!(
            item.flag(flag(a, FlagReason::Spam), 3).is_err(),
            "duplicate flagger"
        );
        assert_eq!(
            item.flag(flag(b, FlagReason::Abuse), 3).unwrap(),
            ModerationState::Visible
        );
        assert_eq!(
            item.flag(flag(c, FlagReason::OffTopic), 3).unwrap(),
            ModerationState::Flagged,
            "third distinct flagger pulls it into the queue"
        );
        assert!(item.needs_review());
    }

    #[test]
    fn bl4685_row77_moderator_approve_and_remove() {
        let mut item = ModerationItem::new(Uuid::new_v4(), Uuid::new_v4(), ContentType::Comment);
        item.flag(flag(Uuid::new_v4(), FlagReason::Abuse), 1)
            .unwrap();
        let mod_id = Uuid::new_v4();
        item.approve(mod_id, Utc::now()).unwrap();
        assert_eq!(item.state, ModerationState::Approved);
        assert!(!item.needs_review());
        item.remove(mod_id, Utc::now()).unwrap();
        assert_eq!(item.state, ModerationState::Removed);
        assert!(item.approve(mod_id, Utc::now()).is_err());
    }

    #[test]
    fn bl4685_row77_removed_content_cannot_be_flagged() {
        let mut item = ModerationItem::new(Uuid::new_v4(), Uuid::new_v4(), ContentType::Review);
        item.remove(Uuid::new_v4(), Utc::now()).unwrap();
        assert!(item
            .flag(flag(Uuid::new_v4(), FlagReason::Spam), 1)
            .is_err());
    }

    #[test]
    fn bl4685_row77_pre_screen_rejects_spam() {
        assert!(pre_screen_content("Hello", "A normal question about setup.").is_ok());
        assert!(pre_screen_content("Title", "Get free money click here now!!!").is_err());
        assert!(pre_screen_content("", "").is_err());
        assert!(pre_screen_content("T", "Please call 5551234567123 today").is_err());
    }
}
