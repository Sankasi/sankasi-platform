//! # sankasi-knowledge
//!
//! Knowledge Base subsystem for Sankasi Service Cloud (BL4593).
//!
//! Provides articles with versioning, approval workflow via the flow engine,
//! category taxonomy, visibility levels (internal/customer/public), full-text
//! search via Postgres tsvector, and article suggestions on cases.
//!
//! ## COVERAGE.md mapping
//! - Row #22: Knowledge base (articles, search)
//! - Row #31: Self-service portal (customer community)
//! - Row #71: Customer portal (self-service, cases)

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the knowledge base subsystem.
#[derive(Debug, thiserror::Error)]
pub enum KnowledgeError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("invalid status transition from {from} to {to}")]
    InvalidTransition { from: String, to: String },
    #[error("article not found: {0}")]
    NotFound(Uuid),
    #[error("flow engine error: {0}")]
    Flow(String),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, KnowledgeError>;

// ---------------------------------------------------------------------------
// Visibility
// ---------------------------------------------------------------------------

/// Visibility level controlling who can see an article.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Only internal agents can see.
    Internal,
    /// Agents and authenticated customers can see.
    Customer,
    /// Anyone (including unauthenticated public) can see.
    Public,
}

impl Visibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Customer => "customer",
            Self::Public => "public",
        }
    }
}

/// The audience requesting access to articles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    Agent,
    Customer,
    Public,
}

/// Check whether an article with the given visibility is visible to the audience.
///
/// Pure function.
pub fn is_visible_to(visibility: Visibility, audience: Audience) -> bool {
    matches!(
        (visibility, audience),
        (_, Audience::Agent)
            | (Visibility::Customer, Audience::Customer)
            | (Visibility::Public, Audience::Customer)
            | (Visibility::Public, Audience::Public)
    )
}

/// Filter a list of articles to those visible to the given audience.
///
/// Pure function.
pub fn filter_by_visibility<'a>(
    articles: impl IntoIterator<Item = &'a Article>,
    audience: Audience,
) -> Vec<&'a Article> {
    articles
        .into_iter()
        .filter(|a| is_visible_to(a.visibility, audience))
        .collect()
}

// ---------------------------------------------------------------------------
// Article Status
// ---------------------------------------------------------------------------

/// Lifecycle status of a knowledge base article.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArticleStatus {
    Draft,
    PendingApproval,
    Published,
    Archived,
}

impl ArticleStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::PendingApproval => "pending_approval",
            Self::Published => "published",
            Self::Archived => "archived",
        }
    }
}

/// Valid status transitions for articles.
/// Returns true if the transition from `current` to `target` is allowed.
pub fn is_valid_status_transition(current: ArticleStatus, target: ArticleStatus) -> bool {
    matches!(
        (current, target),
        (ArticleStatus::Draft, ArticleStatus::PendingApproval)
            | (ArticleStatus::PendingApproval, ArticleStatus::Published)
            | (ArticleStatus::PendingApproval, ArticleStatus::Draft)
            | (ArticleStatus::Published, ArticleStatus::Draft)
            | (ArticleStatus::Published, ArticleStatus::Archived)
            | (ArticleStatus::Archived, ArticleStatus::Draft)
    )
}

/// Validate a status transition, returning an error if invalid.
pub fn validate_status_transition(current: ArticleStatus, target: ArticleStatus) -> Result<()> {
    if is_valid_status_transition(current, target) {
        Ok(())
    } else {
        Err(KnowledgeError::InvalidTransition {
            from: current.as_str().to_string(),
            to: target.as_str().to_string(),
        })
    }
}

// ---------------------------------------------------------------------------
// Category
// ---------------------------------------------------------------------------

/// A category in the knowledge base taxonomy tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub sort_order: i32,
    pub description: Option<String>,
    pub is_active: bool,
}

/// Build a flat list of ancestor category IDs from root to the given category.
///
/// Pure function. Returns the path including the category itself.
pub fn category_ancestors(category_id: Uuid, categories: &[Category]) -> Vec<Uuid> {
    let mut path = Vec::new();
    let mut current = Some(category_id);

    while let Some(id) = current {
        path.push(id);
        current = categories
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.parent_id);
    }

    path.reverse();
    path
}

/// Check if `child_id` is a descendant of `ancestor_id` in the category tree.
///
/// Pure function.
pub fn is_descendant_of(child_id: Uuid, ancestor_id: Uuid, categories: &[Category]) -> bool {
    if child_id == ancestor_id {
        return true;
    }
    let ancestors = category_ancestors(child_id, categories);
    ancestors.contains(&ancestor_id)
}

// ---------------------------------------------------------------------------
// Article
// ---------------------------------------------------------------------------

/// A knowledge base article (one version).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Article {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub article_number: String,
    pub title: String,
    pub summary: Option<String>,
    pub body: String,
    pub category_id: Option<Uuid>,
    pub visibility: Visibility,
    pub status: ArticleStatus,
    pub version: u32,
    pub is_latest: bool,
    pub author_id: Uuid,
    pub approval_process_id: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Compute the next version number for an article given existing versions.
///
/// Pure function. Returns max(existing versions) + 1, or 1 if empty.
pub fn next_version(versions: &[&Article]) -> u32 {
    versions.iter().map(|v| v.version).max().unwrap_or(0) + 1
}

/// Create a new draft version of an article from a previous version.
///
/// Pure function. Copies content, increments version, resets status to Draft,
/// sets is_latest=true on the new version. The caller must set is_latest=false
/// on the old version before persisting.
pub fn create_new_version(prev: &Article, author_id: Uuid) -> Article {
    Article {
        id: Uuid::new_v4(),
        tenant_id: prev.tenant_id,
        article_number: prev.article_number.clone(),
        title: prev.title.clone(),
        summary: prev.summary.clone(),
        body: prev.body.clone(),
        category_id: prev.category_id,
        visibility: prev.visibility,
        status: ArticleStatus::Draft,
        version: prev.version + 1,
        is_latest: true,
        author_id,
        approval_process_id: None,
        published_at: None,
        archived_at: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

/// Ensure exactly one version has is_latest=true.
///
/// Pure function. Given a mutable slice of versions for the same article_number,
/// sets is_latest=true only on the one with the highest version number.
pub fn enforce_single_latest(versions: &mut [Article]) {
    if versions.is_empty() {
        return;
    }
    let max_version = versions.iter().map(|v| v.version).max().unwrap_or(0);
    for v in versions.iter_mut() {
        v.is_latest = v.version == max_version;
    }
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// A search result with relevance score.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub article: Article,
    pub relevance_score: f64,
}

/// An article suggestion for a case.
#[derive(Debug, Clone)]
pub struct ArticleSuggestion {
    pub article_id: Uuid,
    pub article_number: String,
    pub title: String,
    pub summary: Option<String>,
    pub relevance_score: Decimal,
}

/// Build a parameterized tsquery string from user search terms.
///
/// Pure function. Joins terms with `&` (AND) operator, escapes special chars.
/// Returns an empty string if no valid terms.
pub fn build_tsquery(terms: &str) -> String {
    let cleaned: Vec<&str> = terms
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| {
            // Remove tsquery special characters
            t.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        })
        .filter(|t| !t.is_empty())
        .collect();

    if cleaned.is_empty() {
        return String::new();
    }

    cleaned.join(" & ")
}

/// Sort search results by descending relevance score.
///
/// Pure function.
pub fn sort_by_relevance(results: &mut [SearchResult]) {
    results.sort_by(|a, b| {
        b.relevance_score
            .partial_cmp(&a.relevance_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Build article suggestions from search results, limited to top-N.
///
/// Pure function.
pub fn build_suggestions(results: &[SearchResult], limit: usize) -> Vec<ArticleSuggestion> {
    results
        .iter()
        .take(limit)
        .map(|r| ArticleSuggestion {
            article_id: r.article.id,
            article_number: r.article.article_number.clone(),
            title: r.article.title.clone(),
            summary: r.article.summary.clone(),
            relevance_score: Decimal::try_from(r.relevance_score).unwrap_or(Decimal::ZERO),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    fn make_article(
        number: &str,
        title: &str,
        visibility: Visibility,
        status: ArticleStatus,
        version: u32,
        is_latest: bool,
    ) -> Article {
        Article {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            article_number: number.to_string(),
            title: title.to_string(),
            summary: Some(format!("Summary for {}", title)),
            body: format!("Body content for {}", title),
            category_id: None,
            visibility,
            status,
            version,
            is_latest,
            author_id: Uuid::new_v4(),
            approval_process_id: None,
            published_at: if status == ArticleStatus::Published {
                Some(Utc::now())
            } else {
                None
            },
            archived_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    // --- Visibility filter tests ---

    #[test]
    fn bl4593_visibility_filter_internal() {
        let articles = vec![
            make_article(
                "KB-001",
                "Internal Only",
                Visibility::Internal,
                ArticleStatus::Published,
                1,
                true,
            ),
            make_article(
                "KB-002",
                "Customer Visible",
                Visibility::Customer,
                ArticleStatus::Published,
                1,
                true,
            ),
            make_article(
                "KB-003",
                "Public Article",
                Visibility::Public,
                ArticleStatus::Published,
                1,
                true,
            ),
        ];

        // Agents see all
        let agent_view = filter_by_visibility(&articles, Audience::Agent);
        assert_eq!(agent_view.len(), 3);

        // Customers see customer + public
        let customer_view = filter_by_visibility(&articles, Audience::Customer);
        assert_eq!(customer_view.len(), 2);
        assert!(customer_view
            .iter()
            .all(|a| a.visibility != Visibility::Internal));

        // Public sees only public
        let public_view = filter_by_visibility(&articles, Audience::Public);
        assert_eq!(public_view.len(), 1);
        assert_eq!(public_view[0].visibility, Visibility::Public);
    }

    #[test]
    fn bl4593_visibility_filter_customer() {
        let article = make_article(
            "KB-010",
            "Cust Article",
            Visibility::Customer,
            ArticleStatus::Published,
            1,
            true,
        );

        assert!(is_visible_to(article.visibility, Audience::Agent));
        assert!(is_visible_to(article.visibility, Audience::Customer));
        assert!(!is_visible_to(article.visibility, Audience::Public));
    }

    #[test]
    fn bl4593_visibility_filter_public() {
        let article = make_article(
            "KB-011",
            "Pub Article",
            Visibility::Public,
            ArticleStatus::Published,
            1,
            true,
        );

        assert!(is_visible_to(article.visibility, Audience::Agent));
        assert!(is_visible_to(article.visibility, Audience::Customer));
        assert!(is_visible_to(article.visibility, Audience::Public));
    }

    // --- Status filter test ---

    #[test]
    fn bl4593_status_filter_published_only() {
        let articles = [
            make_article(
                "KB-020",
                "Draft",
                Visibility::Public,
                ArticleStatus::Draft,
                1,
                true,
            ),
            make_article(
                "KB-021",
                "Pending",
                Visibility::Public,
                ArticleStatus::PendingApproval,
                1,
                true,
            ),
            make_article(
                "KB-022",
                "Published",
                Visibility::Public,
                ArticleStatus::Published,
                1,
                true,
            ),
            make_article(
                "KB-023",
                "Archived",
                Visibility::Public,
                ArticleStatus::Archived,
                1,
                true,
            ),
        ];

        let published: Vec<_> = articles
            .iter()
            .filter(|a| a.status == ArticleStatus::Published)
            .collect();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].title, "Published");
    }

    // --- Version management tests ---

    #[test]
    fn bl4593_version_increment_on_update() {
        let v1 = make_article(
            "KB-030",
            "Original",
            Visibility::Internal,
            ArticleStatus::Published,
            1,
            true,
        );
        let v2 = create_new_version(&v1, Uuid::new_v4());

        assert_eq!(v2.version, 2);
        assert_eq!(v2.status, ArticleStatus::Draft);
        assert!(v2.is_latest);
        assert_eq!(v2.article_number, "KB-030");
        assert_eq!(v2.title, "Original");
    }

    #[test]
    fn bl4593_is_latest_flag_single_true() {
        let mut versions = vec![
            make_article(
                "KB-040",
                "V1",
                Visibility::Internal,
                ArticleStatus::Archived,
                1,
                false,
            ),
            make_article(
                "KB-040",
                "V2",
                Visibility::Internal,
                ArticleStatus::Archived,
                2,
                false,
            ),
            make_article(
                "KB-040",
                "V3",
                Visibility::Internal,
                ArticleStatus::Published,
                3,
                true,
            ),
        ];

        enforce_single_latest(&mut versions);

        let latest_count = versions.iter().filter(|v| v.is_latest).count();
        assert_eq!(latest_count, 1);
        assert!(versions.iter().find(|v| v.is_latest).unwrap().version == 3);
    }

    #[test]
    fn bl4593_next_version_computation() {
        let v1 = make_article(
            "KB-050",
            "V1",
            Visibility::Internal,
            ArticleStatus::Archived,
            1,
            false,
        );
        let v2 = make_article(
            "KB-050",
            "V2",
            Visibility::Internal,
            ArticleStatus::Published,
            2,
            true,
        );

        assert_eq!(next_version(&[&v1, &v2]), 3);
        assert_eq!(next_version(&[]), 1);
        assert_eq!(next_version(&[&v1]), 2);
    }

    // --- Search query builder test ---

    #[test]
    fn bl4593_search_query_builds_tsquery() {
        assert_eq!(
            build_tsquery("how to reset password"),
            "how & to & reset & password"
        );
        assert_eq!(build_tsquery("single"), "single");
        assert_eq!(build_tsquery(""), "");
        assert_eq!(build_tsquery("   "), "");
        assert_eq!(build_tsquery("hello  world"), "hello & world");
    }

    // --- Suggestion relevance ordering test ---

    #[test]
    fn bl4593_suggestion_relevance_ordering() {
        let mut results = vec![
            SearchResult {
                article: make_article(
                    "KB-060",
                    "Low",
                    Visibility::Public,
                    ArticleStatus::Published,
                    1,
                    true,
                ),
                relevance_score: 0.3,
            },
            SearchResult {
                article: make_article(
                    "KB-061",
                    "High",
                    Visibility::Public,
                    ArticleStatus::Published,
                    1,
                    true,
                ),
                relevance_score: 0.9,
            },
            SearchResult {
                article: make_article(
                    "KB-062",
                    "Mid",
                    Visibility::Public,
                    ArticleStatus::Published,
                    1,
                    true,
                ),
                relevance_score: 0.6,
            },
        ];

        sort_by_relevance(&mut results);

        assert_eq!(results[0].relevance_score, 0.9);
        assert_eq!(results[1].relevance_score, 0.6);
        assert_eq!(results[2].relevance_score, 0.3);

        let suggestions = build_suggestions(&results, 2);
        assert_eq!(suggestions.len(), 2);
        assert_eq!(suggestions[0].title, "High");
        assert_eq!(suggestions[1].title, "Mid");
    }

    // --- Category tree test ---

    #[test]
    fn bl4593_category_tree_parent_child() {
        let root = Category {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Root".into(),
            parent_id: None,
            sort_order: 0,
            description: None,
            is_active: true,
        };
        let child = Category {
            id: Uuid::new_v4(),
            tenant_id: root.tenant_id,
            name: "Child".into(),
            parent_id: Some(root.id),
            sort_order: 1,
            description: None,
            is_active: true,
        };
        let grandchild = Category {
            id: Uuid::new_v4(),
            tenant_id: root.tenant_id,
            name: "Grandchild".into(),
            parent_id: Some(child.id),
            sort_order: 2,
            description: None,
            is_active: true,
        };
        let categories = vec![root.clone(), child.clone(), grandchild.clone()];

        // Grandchild is descendant of root
        assert!(is_descendant_of(grandchild.id, root.id, &categories));
        // Grandchild is descendant of child
        assert!(is_descendant_of(grandchild.id, child.id, &categories));
        // Root is NOT descendant of grandchild
        assert!(!is_descendant_of(root.id, grandchild.id, &categories));

        // Ancestor path for grandchild: root → child → grandchild
        let ancestors = category_ancestors(grandchild.id, &categories);
        assert_eq!(ancestors.len(), 3);
        assert_eq!(ancestors[0], root.id);
        assert_eq!(ancestors[1], child.id);
        assert_eq!(ancestors[2], grandchild.id);
    }

    // --- Status transition tests ---

    #[test]
    fn bl4593_article_status_transitions() {
        // Valid transitions
        assert!(is_valid_status_transition(
            ArticleStatus::Draft,
            ArticleStatus::PendingApproval
        ));
        assert!(is_valid_status_transition(
            ArticleStatus::PendingApproval,
            ArticleStatus::Published
        ));
        assert!(is_valid_status_transition(
            ArticleStatus::PendingApproval,
            ArticleStatus::Draft
        ));
        assert!(is_valid_status_transition(
            ArticleStatus::Published,
            ArticleStatus::Draft
        ));
        assert!(is_valid_status_transition(
            ArticleStatus::Published,
            ArticleStatus::Archived
        ));
        assert!(is_valid_status_transition(
            ArticleStatus::Archived,
            ArticleStatus::Draft
        ));

        // Invalid transitions
        assert!(!is_valid_status_transition(
            ArticleStatus::Draft,
            ArticleStatus::Published
        ));
        assert!(!is_valid_status_transition(
            ArticleStatus::Draft,
            ArticleStatus::Archived
        ));
        assert!(!is_valid_status_transition(
            ArticleStatus::Archived,
            ArticleStatus::Published
        ));
        assert!(!is_valid_status_transition(
            ArticleStatus::PendingApproval,
            ArticleStatus::Archived
        ));

        // validate_status_transition returns error for invalid
        let result = validate_status_transition(ArticleStatus::Draft, ArticleStatus::Published);
        assert!(matches!(
            result,
            Err(KnowledgeError::InvalidTransition { .. })
        ));

        // validate_status_transition returns Ok for valid
        let result =
            validate_status_transition(ArticleStatus::Draft, ArticleStatus::PendingApproval);
        assert!(result.is_ok());
    }

    // --- Status string tests ---

    #[test]
    fn bl4593_status_and_visibility_as_str() {
        assert_eq!(ArticleStatus::Draft.as_str(), "draft");
        assert_eq!(ArticleStatus::PendingApproval.as_str(), "pending_approval");
        assert_eq!(ArticleStatus::Published.as_str(), "published");
        assert_eq!(ArticleStatus::Archived.as_str(), "archived");

        assert_eq!(Visibility::Internal.as_str(), "internal");
        assert_eq!(Visibility::Customer.as_str(), "customer");
        assert_eq!(Visibility::Public.as_str(), "public");
    }
}
