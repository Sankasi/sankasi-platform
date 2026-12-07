//! BL4685: COVERAGE rows 76, 79, 80 — M6 experience features on the
//! marketing crate, following the bl4645_loyalty pattern.
//!
//! - Row 76: Gamification (badges, points, leaderboards)
//! - Row 79: Audience targeting (personalised content)
//! - Row 80: Reputation management (reviews, ratings)

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 76: Gamification (badges, points, leaderboards)
// ---------------------------------------------------------------------------

/// A badge a member can earn: awarded when the point threshold or the
/// required badge count is met.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Badge {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub points_threshold: u64,
    pub icon: String,
}

/// A gamified member: points earned through community activity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamifiedMember {
    pub contact_id: Uuid,
    pub tenant_id: Uuid,
    pub points: u64,
    pub badges: Vec<String>,
    pub last_activity_at: Option<DateTime<Utc>>,
}

/// Input for awarding points for a community activity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwardPointsInput {
    pub contact_id: Uuid,
    pub tenant_id: Uuid,
    pub activity: GamificationActivity,
    pub occurred_at: DateTime<Utc>,
}

/// Community activity kinds and their default point values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamificationActivity {
    AskQuestion,
    AnswerQuestion,
    PostComment,
    UploadFile,
    ReceiveUpvote,
}

impl GamificationActivity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AskQuestion => "ask_question",
            Self::AnswerQuestion => "answer_question",
            Self::PostComment => "post_comment",
            Self::UploadFile => "upload_file",
            Self::ReceiveUpvote => "receive_upvote",
        }
    }

    /// Default points awarded for the activity.
    pub fn default_points(self) -> u64 {
        match self {
            Self::AskQuestion => 5,
            Self::AnswerQuestion => 10,
            Self::PostComment => 2,
            Self::UploadFile => 15,
            Self::ReceiveUpvote => 1,
        }
    }
}

/// Validate a badge definition.
pub fn validate_badge(badge: &Badge) -> Result<(), String> {
    if badge.name.trim().is_empty() {
        return Err("badge name must not be empty".into());
    }
    if badge.icon.trim().is_empty() {
        return Err("badge icon must not be empty".into());
    }
    Ok(())
}

/// Award points for an activity: returns the member's new total.
pub fn award_points(member: &mut GamifiedMember, input: &AwardPointsInput) -> u64 {
    let earned = input.activity.default_points();
    member.points += earned;
    member.last_activity_at = Some(input.occurred_at);
    member.points
}

/// Award every badge whose points_threshold the member has now crossed and
/// which they do not already hold. Returns the newly earned badge names.
pub fn check_badges(member: &mut GamifiedMember, badges: &[Badge]) -> Vec<String> {
    let mut earned = Vec::new();
    for badge in badges {
        if member.points >= badge.points_threshold && !member.badges.contains(&badge.name) {
            member.badges.push(badge.name.clone());
            earned.push(badge.name.clone());
        }
    }
    earned
}

/// One leaderboard row: a member ranked by points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    pub contact_id: Uuid,
    pub points: u64,
    pub rank: u32,
}

/// Build a leaderboard: members sorted by points descending, ties broken by
/// contact id for determinism, ranks assigned 1..n (competition ranking: ties
/// share a rank, the next rank skips).
pub fn build_leaderboard(members: &[GamifiedMember]) -> Vec<LeaderboardEntry> {
    let mut sorted: Vec<&GamifiedMember> = members.iter().collect();
    sorted.sort_by(|a, b| {
        b.points
            .cmp(&a.points)
            .then(a.contact_id.cmp(&b.contact_id))
    });
    let mut out = Vec::new();
    let mut last_points: Option<u64> = None;
    let mut last_rank = 0u32;
    for (i, m) in sorted.iter().enumerate() {
        let rank = if Some(m.points) == last_points {
            last_rank
        } else {
            (i as u32) + 1
        };
        last_points = Some(m.points);
        last_rank = rank;
        out.push(LeaderboardEntry {
            contact_id: m.contact_id,
            points: m.points,
            rank,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Row 79: Audience targeting (personalised content)
// ---------------------------------------------------------------------------

/// A content personalisation rule: show `content_id` when every member of
/// the audience record matches the rule's attribute criteria.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudienceRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub content_id: Uuid,
    pub priority: u32, // lower = evaluated first
    pub enabled: bool,
    pub criteria: Vec<AudienceCriterion>,
}

/// A single attribute criterion: `attribute op value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudienceCriterion {
    pub attribute: String,
    pub op: CriterionOp,
    pub value: String,
}

/// Supported comparison operators for audience criteria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionOp {
    Equals,
    NotEquals,
    Contains,
    In,
}

impl CriterionOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::NotEquals => "not_equals",
            Self::Contains => "contains",
            Self::In => "in",
        }
    }
}

impl AudienceCriterion {
    /// Evaluate this criterion against a profile's attribute map.
    pub fn matches(&self, profile: &HashMap<String, String>) -> bool {
        let v = profile
            .get(&self.attribute)
            .map(|s| s.as_str())
            .unwrap_or("");
        match self.op {
            CriterionOp::Equals => v == self.value,
            CriterionOp::NotEquals => v != self.value,
            CriterionOp::Contains => v.contains(&self.value),
            CriterionOp::In => self
                .value
                .split(',')
                .map(|s| s.trim())
                .any(|candidate| candidate == v),
        }
    }
}

/// Validate an audience rule set: names non-empty, priorities unique, at
/// least one criterion per rule.
pub fn validate_audience_rules(rules: &[AudienceRule]) -> Result<(), String> {
    let mut seen_names = std::collections::HashSet::new();
    let mut seen_prios = std::collections::HashSet::new();
    for rule in rules {
        if rule.name.trim().is_empty() {
            return Err("audience rule name must not be empty".into());
        }
        if !seen_names.insert(rule.name.clone()) {
            return Err(format!("duplicate audience rule name '{}'", rule.name));
        }
        if !seen_prios.insert(rule.priority) {
            return Err(format!(
                "duplicate audience rule priority {}",
                rule.priority
            ));
        }
        if rule.criteria.is_empty() {
            return Err(format!(
                "audience rule '{}' needs at least one criterion",
                rule.name
            ));
        }
    }
    Ok(())
}

/// Select the content for a profile: the highest-priority (lowest priority
/// number) enabled rule whose criteria ALL match. None when nothing matches.
pub fn select_content_for_profile(
    rules: &[AudienceRule],
    profile: &HashMap<String, String>,
) -> Option<Uuid> {
    let mut candidates: Vec<&AudienceRule> = rules
        .iter()
        .filter(|r| r.enabled && r.criteria.iter().all(|c| c.matches(profile)))
        .collect();
    candidates.sort_by_key(|r| r.priority);
    candidates.first().map(|r| r.content_id)
}

// ---------------------------------------------------------------------------
// Row 80: Reputation management (reviews, ratings)
// ---------------------------------------------------------------------------

/// A product review submitted by a member.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub product_id: Uuid,
    pub contact_id: Uuid,
    /// 1..=5 star rating.
    pub rating: u8,
    pub title: String,
    pub body: String,
    pub status: ReviewStatus,
    pub helpful_votes: u64,
    pub created_at: DateTime<Utc>,
}

/// Moderation state of a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Pending,
    Published,
    Rejected,
}

impl ReviewStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Published => "published",
            Self::Rejected => "rejected",
        }
    }
}

/// Validate a review submission: rating in 1..=5, non-empty body, no
/// contact information in the body (emails and phone-like digit runs).
pub fn validate_review(title: &str, body: &str, rating: u8) -> Result<(), String> {
    if !(1..=5).contains(&rating) {
        return Err(format!("rating must be 1..=5, got {}", rating));
    }
    if title.trim().is_empty() {
        return Err("review title must not be empty".into());
    }
    if body.trim().len() < 10 {
        return Err("review body must be at least 10 characters".into());
    }
    if body.contains('@') {
        return Err("review body must not contain contact information (email)".into());
    }
    if body.chars().filter(|c| c.is_ascii_digit()).count() >= 7 {
        return Err("review body must not contain contact information (phone)".into());
    }
    Ok(())
}

/// Aggregate ratings for one product: average (1 decimal) and count over
/// published reviews only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RatingSummary {
    pub product_id: Uuid,
    pub average_rating: Decimal,
    pub review_count: u64,
    pub histogram: HashMap<u8, u64>,
}

/// Summarise published reviews for a product.
pub fn summarise_ratings(product_id: Uuid, reviews: &[Review]) -> RatingSummary {
    let published: Vec<&Review> = reviews
        .iter()
        .filter(|r| r.product_id == product_id && r.status == ReviewStatus::Published)
        .collect();
    let count = published.len() as u64;
    let mut histogram: HashMap<u8, u64> = HashMap::new();
    let mut total: u64 = 0;
    for r in &published {
        *histogram.entry(r.rating).or_insert(0) += 1;
        total += r.rating as u64;
    }
    let average = if count == 0 {
        Decimal::ZERO
    } else {
        (Decimal::from(total) / Decimal::from(count)).round_dp(1)
    };
    RatingSummary {
        product_id,
        average_rating: average,
        review_count: count,
        histogram,
    }
}

/// Mark a review helpful (one vote per member, tracked by the caller's
/// voter set). Returns the updated helpful_votes count, or Err when the
/// member already voted.
pub fn record_helpful_vote(
    voters: &mut Vec<Uuid>,
    member: Uuid,
    review: &mut Review,
) -> Result<u64, String> {
    if voters.contains(&member) {
        return Err("member has already voted".into());
    }
    voters.push(member);
    review.helpful_votes += 1;
    Ok(review.helpful_votes)
}

// ---------------------------------------------------------------------------
// Tests (BL4685)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4685_tests {
    use super::*;

    fn badge(name: &str, threshold: u64) -> Badge {
        Badge {
            id: Uuid::new_v4(),
            name: name.into(),
            description: format!("{} badge", name),
            points_threshold: threshold,
            icon: "trophy".into(),
        }
    }

    fn member(points: u64) -> GamifiedMember {
        GamifiedMember {
            contact_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            points,
            badges: Vec::new(),
            last_activity_at: None,
        }
    }

    #[test]
    fn bl4685_row76_award_points_and_earn_badges() {
        let badges = vec![badge("Newcomer", 5), badge("Contributor", 20)];
        let mut m = member(0);
        let input = AwardPointsInput {
            contact_id: m.contact_id,
            tenant_id: m.tenant_id,
            activity: GamificationActivity::AnswerQuestion,
            occurred_at: Utc::now(),
        };
        assert_eq!(award_points(&mut m, &input), 10);
        let earned = check_badges(&mut m, &badges);
        assert_eq!(earned, vec!["Newcomer".to_string()]);
        // Re-checking awards nothing new (no duplicate badges).
        assert!(check_badges(&mut m, &badges).is_empty());
        let input2 = AwardPointsInput {
            activity: GamificationActivity::UploadFile,
            ..input
        };
        assert_eq!(award_points(&mut m, &input2), 25);
        let earned = check_badges(&mut m, &badges);
        assert_eq!(earned, vec!["Contributor".to_string()]);
        assert_eq!(m.badges.len(), 2);
    }

    #[test]
    fn bl4685_row76_validate_badge_rejects_empty() {
        assert!(validate_badge(&badge("ok", 1)).is_ok());
        let mut b = badge("", 1);
        assert!(validate_badge(&b).is_err());
        b.name = "x".into();
        b.icon = "  ".into();
        assert!(validate_badge(&b).is_err());
    }

    #[test]
    fn bl4685_row76_leaderboard_ranks_with_ties() {
        let a = member(30);
        let mut b = member(50);
        let mut c = member(50);
        let d = member(10);
        // Force a deterministic tie between b and c.
        let idb = b.contact_id;
        let idc = c.contact_id;
        b.contact_id = idb.min(idc);
        c.contact_id = idb.max(idc);
        let board = build_leaderboard(&[a, b, c, d]);
        assert_eq!(board[0].points, 50);
        assert_eq!(board[0].rank, 1);
        assert_eq!(board[1].points, 50);
        assert_eq!(board[1].rank, 1, "tied members share rank");
        assert_eq!(board[2].points, 30);
        assert_eq!(board[2].rank, 3, "competition ranking skips after tie");
        assert_eq!(board[3].points, 10);
        assert_eq!(
            board[3].rank, 4,
            "two members tied ahead, so next rank is 4"
        );
    }

    fn rule(priority: u32, attribute: &str, op: CriterionOp, value: &str) -> AudienceRule {
        AudienceRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: format!("rule-{}", priority),
            content_id: Uuid::new_v4(),
            priority,
            enabled: true,
            criteria: vec![AudienceCriterion {
                attribute: attribute.into(),
                op,
                value: value.into(),
            }],
        }
    }

    #[test]
    fn bl4685_row79_audience_targeting_selects_by_priority() {
        let high = rule(1, "industry", CriterionOp::Equals, "finance");
        let low = rule(5, "industry", CriterionOp::Equals, "finance");
        let other = rule(3, "industry", CriterionOp::Equals, "retail");
        assert!(validate_audience_rules(&[high.clone(), low.clone(), other]).is_ok());
        let mut profile = HashMap::new();
        profile.insert("industry".to_string(), "finance".to_string());
        let picked = select_content_for_profile(&[low.clone(), high.clone()], &profile);
        assert_eq!(picked, Some(high.content_id), "lowest priority number wins");
        profile.insert("industry".to_string(), "healthcare".to_string());
        assert_eq!(
            select_content_for_profile(&[low, high], &profile),
            None,
            "no match means no content"
        );
    }

    #[test]
    fn bl4685_row79_criterion_operators() {
        let mut p = HashMap::new();
        p.insert("role".to_string(), "partner".to_string());
        p.insert("tags".to_string(), "gold,platinum".to_string());
        assert!(AudienceCriterion {
            attribute: "role".into(),
            op: CriterionOp::Equals,
            value: "partner".into(),
        }
        .matches(&p));
        assert!(AudienceCriterion {
            attribute: "role".into(),
            op: CriterionOp::NotEquals,
            value: "customer".into(),
        }
        .matches(&p));
        assert!(AudienceCriterion {
            attribute: "tags".into(),
            op: CriterionOp::Contains,
            value: "gold".into(),
        }
        .matches(&p));
        assert!(AudienceCriterion {
            attribute: "role".into(),
            op: CriterionOp::In,
            value: "customer, partner".into(),
        }
        .matches(&p));
        assert!(!AudienceCriterion {
            attribute: "role".into(),
            op: CriterionOp::In,
            value: "customer,admin".into(),
        }
        .matches(&p));
    }

    #[test]
    fn bl4685_row79_validation_rejects_duplicates_and_empty() {
        let r1 = rule(1, "industry", CriterionOp::Equals, "x");
        let mut r2 = r1.clone();
        r2.id = Uuid::new_v4();
        assert!(
            validate_audience_rules(&[r1.clone(), r2]).is_err(),
            "same name"
        );
        let mut r3 = r1.clone();
        r3.name = "other".into();
        r3.criteria.clear();
        assert!(validate_audience_rules(&[r1, r3]).is_err(), "no criteria");
    }

    fn review(rating: u8, status: ReviewStatus, body: &str) -> Review {
        Review {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            product_id: Uuid::new_v4(),
            contact_id: Uuid::new_v4(),
            rating,
            title: "Solid product".into(),
            body: body.into(),
            status,
            helpful_votes: 0,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4685_row80_validate_review_rules() {
        assert!(validate_review("Great", "Works exactly as promised.", 5).is_ok());
        assert!(validate_review("", "Works exactly as promised.", 5).is_err());
        assert!(validate_review("T", "short", 5).is_err(), "body too short");
        assert!(validate_review("T", "Works exactly as promised.", 0).is_err());
        assert!(validate_review("T", "Works exactly as promised.", 6).is_err());
        assert!(
            validate_review("T", "Email me at bob@example.com now.", 5).is_err(),
            "email in body"
        );
        assert!(
            validate_review("T", "Call me on 555 123 4567 today.", 5).is_err(),
            "phone in body"
        );
    }

    #[test]
    fn bl4685_row80_rating_summary_counts_published_only() {
        let pid = Uuid::new_v4();
        let r5 = review(5, ReviewStatus::Published, "Excellent build quality.");
        let mut r4 = review(4, ReviewStatus::Published, "Good value for money.");
        r4.product_id = pid;
        let mut pending = review(1, ReviewStatus::Pending, "Awaiting moderation still.");
        pending.product_id = pid;
        let mut rejected = review(2, ReviewStatus::Rejected, "Rejected spam content.");
        rejected.product_id = pid;
        let mut own = review(3, ReviewStatus::Published, "Different product review.");
        own.product_id = Uuid::new_v4();
        let mut r5b = r5.clone();
        r5b.product_id = pid;
        r5b.rating = 3;
        let summary = summarise_ratings(pid, &[r5b, r4, pending, rejected, own, r5]);
        assert_eq!(summary.review_count, 2);
        assert_eq!(summary.average_rating, Decimal::new(35, 1)); // (3+4)/2 = 3.5
        assert_eq!(summary.histogram.get(&3), Some(&1));
        assert_eq!(summary.histogram.get(&4), Some(&1));
        assert!(!summary.histogram.contains_key(&1));
    }

    #[test]
    fn bl4685_row80_helpful_vote_is_one_per_member() {
        let voter_id = Uuid::new_v4();
        let mut r = review(5, ReviewStatus::Published, "Excellent build quality.");
        let mut voters = Vec::new();
        assert_eq!(
            record_helpful_vote(&mut voters, voter_id, &mut r).unwrap(),
            1
        );
        assert!(record_helpful_vote(&mut voters, voter_id, &mut r).is_err());
        let other = Uuid::new_v4();
        assert_eq!(record_helpful_vote(&mut voters, other, &mut r).unwrap(), 2);
    }
}
