//! BL4642 Row 159: Feed Tracking / Chatter — feed posts, comments, and likes.
//!
//! Provides data models and pure validation logic for activity feeds.
//! Actual delivery and notification are handled by external services;
//! this module defines the schema and business rules.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Type of feed post content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeedPostType {
    Text,
    Link,
    File,
    Poll,
    FieldChange,
}

impl FeedPostType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Link => "link",
            Self::File => "file",
            Self::Poll => "poll",
            Self::FieldChange => "field_change",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "text" => Some(Self::Text),
            "link" => Some(Self::Link),
            "file" => Some(Self::File),
            "poll" => Some(Self::Poll),
            "field_change" => Some(Self::FieldChange),
            _ => None,
        }
    }
}

/// Visibility scope for a feed post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeedVisibility {
    Public,
    Internal,
    Private,
}

impl FeedVisibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Internal => "internal",
            Self::Private => "private",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "public" => Some(Self::Public),
            "internal" => Some(Self::Internal),
            "private" => Some(Self::Private),
            _ => None,
        }
    }
}

/// A feed post on a record or user profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedPost {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub parent_record_type: String,
    pub parent_record_id: Uuid,
    pub author_id: Uuid,
    pub post_type: FeedPostType,
    pub body: String,
    pub link_url: Option<String>,
    pub file_id: Option<Uuid>,
    pub visibility: FeedVisibility,
    pub like_count: u64,
    pub comment_count: u64,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating a feed post.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFeedPostInput {
    pub parent_record_type: String,
    pub parent_record_id: Uuid,
    pub post_type: String,
    pub body: String,
    pub link_url: Option<String>,
    pub file_id: Option<Uuid>,
    pub visibility: String,
}

/// A comment on a feed post.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedComment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub feed_post_id: Uuid,
    pub author_id: Uuid,
    pub body: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating a feed comment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFeedCommentInput {
    pub feed_post_id: Uuid,
    pub body: String,
}

/// A like/reaction on a feed post.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedLike {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub feed_post_id: Uuid,
    pub user_id: Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// Maximum allowed feed post body length in characters.
pub const MAX_FEED_POST_BODY_LENGTH: usize = 10_000;

/// Validate feed post body length.
pub fn validate_feed_post_body(body: &str) -> Result<(), String> {
    if body.is_empty() {
        return Err("feed post body must not be empty".to_string());
    }
    if body.len() > MAX_FEED_POST_BODY_LENGTH {
        return Err(format!(
            "feed post body exceeds maximum length of {} characters (got {})",
            MAX_FEED_POST_BODY_LENGTH,
            body.len()
        ));
    }
    Ok(())
}

/// Validate that a link post has a URL.
pub fn validate_link_post(post_type: FeedPostType, link_url: Option<&str>) -> Result<(), String> {
    if post_type == FeedPostType::Link && link_url.map(|u| u.is_empty()).unwrap_or(true) {
        return Err("link-type feed post must include a non-empty link_url".to_string());
    }
    Ok(())
}

/// Check whether a user can see a post based on visibility.
/// In production this checks role hierarchy; here we implement the basic rule.
pub fn can_view_feed_post(
    visibility: FeedVisibility,
    is_author: bool,
    is_internal_user: bool,
) -> bool {
    match visibility {
        FeedVisibility::Public => true,
        FeedVisibility::Internal => is_internal_user || is_author,
        FeedVisibility::Private => is_author,
    }
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Idempotent DDL for feed tracking tables.
pub const FEED_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS core_feed_post (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    parent_record_type TEXT NOT NULL,
    parent_record_id UUID NOT NULL,
    author_id UUID NOT NULL,
    post_type TEXT NOT NULL DEFAULT 'text',
    body TEXT NOT NULL,
    link_url TEXT,
    file_id UUID,
    visibility TEXT NOT NULL DEFAULT 'internal',
    like_count BIGINT NOT NULL DEFAULT 0,
    comment_count BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_core_feed_post_tenant ON core_feed_post(tenant_id);
CREATE INDEX IF NOT EXISTS idx_core_feed_post_parent ON core_feed_post(parent_record_type, parent_record_id);
CREATE INDEX IF NOT EXISTS idx_core_feed_post_author ON core_feed_post(author_id);

CREATE TABLE IF NOT EXISTS core_feed_comment (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    feed_post_id UUID NOT NULL REFERENCES core_feed_post(id),
    author_id UUID NOT NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_core_feed_comment_post ON core_feed_comment(feed_post_id);
CREATE INDEX IF NOT EXISTS idx_core_feed_comment_tenant ON core_feed_comment(tenant_id);

CREATE TABLE IF NOT EXISTS core_feed_like (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    feed_post_id UUID NOT NULL REFERENCES core_feed_post(id),
    user_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE(feed_post_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_core_feed_like_post ON core_feed_like(feed_post_id);
CREATE INDEX IF NOT EXISTS idx_core_feed_like_tenant ON core_feed_like(tenant_id);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4642_feed_tests {
    use super::*;

    #[test]
    fn bl4642_feed_post_type_round_trip() {
        for pt in [
            FeedPostType::Text,
            FeedPostType::Link,
            FeedPostType::File,
            FeedPostType::Poll,
            FeedPostType::FieldChange,
        ] {
            let s = pt.as_str();
            assert_eq!(FeedPostType::parse(s), Some(pt));
        }
        assert_eq!(FeedPostType::parse("unknown"), None);
    }

    #[test]
    fn bl4642_feed_visibility_round_trip() {
        for vis in [
            FeedVisibility::Public,
            FeedVisibility::Internal,
            FeedVisibility::Private,
        ] {
            let s = vis.as_str();
            assert_eq!(FeedVisibility::parse(s), Some(vis));
        }
        assert_eq!(FeedVisibility::parse("invalid"), None);
    }

    #[test]
    fn bl4642_validate_feed_post_body_rejects_empty() {
        assert!(validate_feed_post_body("").is_err());
    }

    #[test]
    fn bl4642_validate_feed_post_body_accepts_valid() {
        assert!(validate_feed_post_body("Hello world").is_ok());
    }

    #[test]
    fn bl4642_validate_feed_post_body_rejects_oversized() {
        let oversized = "x".repeat(MAX_FEED_POST_BODY_LENGTH + 1);
        assert!(validate_feed_post_body(&oversized).is_err());
    }

    #[test]
    fn bl4642_validate_link_post_requires_url() {
        assert!(validate_link_post(FeedPostType::Link, None).is_err());
        assert!(validate_link_post(FeedPostType::Link, Some("")).is_err());
        assert!(validate_link_post(FeedPostType::Link, Some("https://example.com")).is_ok());
        // Non-link types don't require URL
        assert!(validate_link_post(FeedPostType::Text, None).is_ok());
    }

    #[test]
    fn bl4642_can_view_feed_post_visibility_rules() {
        // Public: everyone can view
        assert!(can_view_feed_post(FeedVisibility::Public, false, false));
        assert!(can_view_feed_post(FeedVisibility::Public, true, false));

        // Internal: internal users or author
        assert!(can_view_feed_post(FeedVisibility::Internal, false, true));
        assert!(can_view_feed_post(FeedVisibility::Internal, true, false));
        assert!(!can_view_feed_post(FeedVisibility::Internal, false, false));

        // Private: only author
        assert!(can_view_feed_post(FeedVisibility::Private, true, false));
        assert!(!can_view_feed_post(FeedVisibility::Private, false, true));
        assert!(!can_view_feed_post(FeedVisibility::Private, false, false));
    }

    #[test]
    fn bl4642_feed_schema_sql_is_embedded() {
        assert!(FEED_SCHEMA_SQL.contains("core_feed_post"));
        assert!(FEED_SCHEMA_SQL.contains("core_feed_comment"));
        assert!(FEED_SCHEMA_SQL.contains("core_feed_like"));
        assert!(FEED_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }
}
