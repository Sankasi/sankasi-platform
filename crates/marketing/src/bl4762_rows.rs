//! BL4762: marketing partial rows to done — campaign management with members
//! and ROI (row 6), email marketing with templates, sends and bounces (row 41),
//! journey builder multi-step automation (row 42), audience segmentation with
//! filters and lists (row 43), B2B nurture tracks (row 50) and loyalty
//! management with points and tiers (row 53). Pure decision logic over the
//! marketing domain; campaign/journey/segment objects are already registered
//! in the metadata layer via marketing_object_definitions().

use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 6: Campaign management (members, ROI)
// ---------------------------------------------------------------------------

/// Status of one member's response to a campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampaignResponse {
    Sent,
    Opened,
    Clicked,
    Converted,
    Bounced,
}

/// A campaign member: one prospect added to one campaign.
#[derive(Debug, Clone)]
pub struct CampaignMember {
    pub id: Uuid,
    pub campaign_id: Uuid,
    pub party_id: Uuid,
    pub response: CampaignResponse,
    /// Revenue attributed to this member's conversion.
    pub revenue: i64,
}

impl CampaignMember {
    pub fn new(campaign_id: Uuid, party_id: Uuid) -> Self {
        Self {
            id: Uuid::new_v4(),
            campaign_id,
            party_id,
            response: CampaignResponse::Sent,
            revenue: 0,
        }
    }

    /// Advance the member one step down the funnel; conversions carry revenue.
    pub fn respond(&mut self, next: CampaignResponse, revenue: i64) -> Result<(), String> {
        use CampaignResponse::*;
        let ok = matches!(
            (&self.response, &next),
            (Sent, Opened) | (Sent, Bounced) | (Opened, Clicked) | (Clicked, Converted)
        );
        if !ok {
            return Err(format!(
                "invalid funnel transition {:?} -> {:?}",
                self.response, next
            ));
        }
        self.response = next;
        if self.response == Converted {
            self.revenue = revenue;
        }
        Ok(())
    }
}

/// ROI summary for a campaign over its members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignOutcome {
    pub members: usize,
    pub converted: usize,
    pub bounced: usize,
    pub total_revenue: i64,
    /// Basis points ROI: (revenue - cost) * 10_000 / cost. None when cost is 0.
    pub roi_bps: Option<i64>,
}

/// Compute the outcome of a campaign that cost `cost`.
pub fn campaign_outcome(members: &[CampaignMember], cost: i64) -> CampaignOutcome {
    let converted = members
        .iter()
        .filter(|m| m.response == CampaignResponse::Converted)
        .count();
    let bounced = members
        .iter()
        .filter(|m| m.response == CampaignResponse::Bounced)
        .count();
    let total_revenue = members.iter().map(|m| m.revenue).sum();
    let roi_bps = if cost == 0 {
        None
    } else {
        Some((total_revenue - cost) * 10_000 / cost)
    };
    CampaignOutcome {
        members: members.len(),
        converted,
        bounced,
        total_revenue,
        roi_bps,
    }
}

// ---------------------------------------------------------------------------
// Row 41: Email marketing (templates, sends, bounces)
// ---------------------------------------------------------------------------

/// An email template with merge fields interpolated at send time.
#[derive(Debug, Clone)]
pub struct EmailTemplate {
    pub id: Uuid,
    pub api_name: String,
    pub subject: String,
    pub body: String,
}

impl EmailTemplate {
    /// Validate: non-empty subject/body and balanced {{field}} braces.
    pub fn validate(&self) -> Result<(), String> {
        if self.subject.trim().is_empty() || self.body.trim().is_empty() {
            return Err("template subject and body are required".to_string());
        }
        if self.body.matches("{{").count() != self.body.matches("}}").count() {
            return Err("unbalanced merge-field braces".to_string());
        }
        Ok(())
    }

    /// Render the template against a record: {{field}} is replaced by the
    /// record value, unknown fields render empty (never raw placeholders).
    pub fn render(&self, record: &HashMap<String, String>) -> String {
        let mut out = self.body.clone();
        for part in self.body.split("{{").skip(1) {
            if let Some(end) = part.find("}}") {
                let field = &part[..end];
                let value = record.get(field).map(String::as_str).unwrap_or("");
                out = out.replace(&format!("{{{{{}}}}}", field), value);
            }
        }
        out
    }
}

/// Whether a send succeeded, or bounced (hard bounces suppress the address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered,
    SoftBounced,
    HardBounced,
}

/// The send/bounce ledger for one marketing-sending identity.
#[derive(Debug, Default)]
pub struct SendLedger {
    pub delivered: usize,
    pub soft_bounces: usize,
    pub hard_bounces: usize,
    /// Addresses suppressed after a hard bounce; never sent to again.
    pub suppressed: Vec<String>,
}

impl SendLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one send to `address` with its outcome. A hard bounce adds the
    /// address to the suppression list.
    pub fn record(&mut self, address: &str, outcome: SendOutcome) {
        match outcome {
            SendOutcome::Delivered => self.delivered += 1,
            SendOutcome::SoftBounced => self.soft_bounces += 1,
            SendOutcome::HardBounced => {
                self.hard_bounces += 1;
                if !self.suppressed.iter().any(|s| s == address) {
                    self.suppressed.push(address.to_string());
                }
            }
        }
    }

    /// May we send to this address? Suppressed addresses are rejected.
    pub fn may_send(&self, address: &str) -> bool {
        !self.suppressed.iter().any(|s| s == address)
    }
}

// ---------------------------------------------------------------------------
// Row 42: Journey builder (multi-step automation)
// ---------------------------------------------------------------------------

/// One step of a journey: what triggers moving past it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JourneyStepKind {
    /// Wait for the member to perform an event named `0`.
    Event(String),
    /// Send the email template named `0`.
    Email(String),
    /// Terminal success step (e.g. "converted").
    Goal,
}

#[derive(Debug, Clone)]
pub struct JourneyStep {
    pub api_name: String,
    pub kind: JourneyStepKind,
}

/// A journey definition: the ordered steps a member walks.
#[derive(Debug, Clone)]
pub struct Journey {
    pub id: Uuid,
    pub api_name: String,
    pub steps: Vec<JourneyStep>,
}

impl Journey {
    /// A journey must have at least one step and end in a Goal.
    pub fn validate(&self) -> Result<(), String> {
        if self.steps.is_empty() {
            return Err("journey needs at least one step".to_string());
        }
        if !matches!(
            self.steps.last().map(|s| &s.kind),
            Some(JourneyStepKind::Goal)
        ) {
            return Err("journey must end in a goal step".to_string());
        }
        Ok(())
    }
}

/// Where a member stands in a journey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrollmentState {
    /// Index into Journey::steps of the current step.
    Active(usize),
    Completed,
    Removed,
}

#[derive(Debug, Clone)]
pub struct Enrollment {
    pub journey_id: Uuid,
    pub party_id: Uuid,
    pub state: EnrollmentState,
}

impl Enrollment {
    pub fn start(journey: &Journey, party_id: Uuid) -> Self {
        Self {
            journey_id: journey.id,
            party_id,
            state: EnrollmentState::Active(0),
        }
    }

    /// Feed one journey event: if it satisfies the current step, advance;
    /// completing the last step before the Goal finishes the enrollment.
    /// Non-matching events are ignored.
    pub fn on_event(&mut self, journey: &Journey, event: &str) {
        if let EnrollmentState::Active(i) = self.state {
            if let Some(step) = journey.steps.get(i) {
                let satisfied = match &step.kind {
                    JourneyStepKind::Event(name) => name == event,
                    JourneyStepKind::Email(name) => event == format!("email_sent:{}", name),
                    JourneyStepKind::Goal => false,
                };
                if satisfied {
                    let next = i + 1;
                    // Done when that was the last step or the only remaining
                    // step is the terminal Goal marker.
                    self.state = if next == journey.steps.len()
                        || matches!(journey.steps[next].kind, JourneyStepKind::Goal)
                    {
                        EnrollmentState::Completed
                    } else {
                        EnrollmentState::Active(next)
                    };
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Row 43: Audience segmentation (filters, lists)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentOp {
    Equals,
    NotEquals,
    Contains,
    GreaterThan,
}

/// One filter criterion: field OP value over a profile's attributes.
#[derive(Debug, Clone)]
pub struct SegmentCriterion {
    pub field: String,
    pub op: SegmentOp,
    pub value: String,
}

impl SegmentCriterion {
    pub fn matches(&self, profile: &HashMap<String, String>) -> bool {
        let Some(actual) = profile.get(&self.field) else {
            return false;
        };
        match self.op {
            SegmentOp::Equals => actual == &self.value,
            SegmentOp::NotEquals => actual != &self.value,
            SegmentOp::Contains => actual.to_lowercase().contains(&self.value.to_lowercase()),
            SegmentOp::GreaterThan => actual
                .parse::<f64>()
                .ok()
                .zip(self.value.parse::<f64>().ok())
                .map(|(a, b)| a > b)
                .unwrap_or(false),
        }
    }
}

/// A segment: ALL criteria must match (AND semantics).
#[derive(Debug, Clone)]
pub struct Segment {
    pub id: Uuid,
    pub api_name: String,
    pub criteria: Vec<SegmentCriterion>,
}

impl Segment {
    pub fn validate(&self) -> Result<(), String> {
        if self.criteria.is_empty() {
            return Err("segment needs at least one criterion".to_string());
        }
        Ok(())
    }

    /// Evaluate the segment over profiles, returning the matching party ids
    /// (the segment list).
    pub fn evaluate(&self, profiles: &[(Uuid, HashMap<String, String>)]) -> Vec<Uuid> {
        profiles
            .iter()
            .filter(|(_, p)| self.criteria.iter().all(|c| c.matches(p)))
            .map(|(id, _)| *id)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Row 50: Pardot / Account Engagement (B2B nurture)
// ---------------------------------------------------------------------------

/// Engagement score a nurture touch earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NurtureTouch {
    EmailSent,
    Opened,
    Clicked,
    FormFilled,
    WebinarAttended,
}

impl NurtureTouch {
    pub fn score(self) -> u32 {
        match self {
            Self::EmailSent => 0,
            Self::Opened => 5,
            Self::Clicked => 10,
            Self::FormFilled => 20,
            Self::WebinarAttended => 30,
        }
    }
}

/// A prospect moving down a nurture track toward sales-readiness.
#[derive(Debug, Clone)]
pub struct NurtureProspect {
    pub party_id: Uuid,
    pub track: String,
    pub score: u32,
    pub touches: usize,
}

impl NurtureProspect {
    pub fn new(party_id: Uuid, track: &str) -> Self {
        Self {
            party_id,
            track: track.to_string(),
            score: 0,
            touches: 0,
        }
    }

    /// Record a nurture touch.
    pub fn touch(&mut self, t: NurtureTouch) {
        self.score += t.score();
        self.touches += 1;
    }

    /// A prospect is sales-ready at 40+ points and at least 3 touches —
    /// both engagement depth and sustained interest are required.
    pub fn sales_ready(&self) -> bool {
        self.score >= 40 && self.touches >= 3
    }
}

// ---------------------------------------------------------------------------
// Row 53: Loyalty management (points, tiers)
// ---------------------------------------------------------------------------

/// A loyalty tier: lifetime points needed to hold it and the earn multiplier.
#[derive(Debug, Clone)]
pub struct LoyaltyTierDef {
    pub api_name: String,
    pub min_lifetime_points: u64,
    pub multiplier_bp: u64, // basis points: 10_000 = 1x
}

#[derive(Debug, Default)]
pub struct LoyaltyAccount {
    pub lifetime_points: u64,
    pub balance: u64,
    pub redeemed: u64,
}

/// Resolve the tier an account's lifetime points qualify for (highest
/// threshold <= lifetime; tiers are checked in given order).
pub fn resolve_loyalty_tier(
    tiers: &[LoyaltyTierDef],
    lifetime_points: u64,
) -> Option<&LoyaltyTierDef> {
    tiers
        .iter()
        .filter(|t| lifetime_points >= t.min_lifetime_points)
        .max_by_key(|t| t.min_lifetime_points)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoyaltyError {
    ZeroSpend,
    InsufficientBalance,
    UnknownTier,
}

impl LoyaltyAccount {
    /// Accrue points from a spend at 1 point per currency unit, multiplied by
    /// the account's tier multiplier (resolved from the balance before the
    /// accrual).
    pub fn accrue(&mut self, tiers: &[LoyaltyTierDef], spend: u64) -> Result<u64, LoyaltyError> {
        if spend == 0 {
            return Err(LoyaltyError::ZeroSpend);
        }
        let tier =
            resolve_loyalty_tier(tiers, self.lifetime_points).ok_or(LoyaltyError::UnknownTier)?;
        let earned = spend * tier.multiplier_bp / 10_000;
        self.lifetime_points += earned;
        self.balance += earned;
        Ok(earned)
    }

    /// Redeem points from the balance.
    pub fn redeem(&mut self, points: u64) -> Result<(), LoyaltyError> {
        if points > self.balance {
            return Err(LoyaltyError::InsufficientBalance);
        }
        self.balance -= points;
        self.redeemed += points;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4762_tests {
    use super::*;

    // Row 6 -------------------------------------------------------------

    #[test]
    fn bl4762_campaign_members_and_roi() {
        let campaign = Uuid::new_v4();
        let mut members: Vec<CampaignMember> = (0..5)
            .map(|_| CampaignMember::new(campaign, Uuid::new_v4()))
            .collect();
        // Members 0 and 1 walk the funnel to conversion; member 2 bounces;
        // members 3-4 stay at Sent.
        members[0].respond(CampaignResponse::Opened, 0).unwrap();
        members[0].respond(CampaignResponse::Clicked, 0).unwrap();
        members[0]
            .respond(CampaignResponse::Converted, 9000)
            .unwrap();
        members[1].respond(CampaignResponse::Opened, 0).unwrap();
        members[1].respond(CampaignResponse::Clicked, 0).unwrap();
        members[1]
            .respond(CampaignResponse::Converted, 6000)
            .unwrap();
        members[2].respond(CampaignResponse::Bounced, 0).unwrap();

        // Invalid funnel transitions are rejected.
        assert!(members[3]
            .respond(CampaignResponse::Converted, 100)
            .is_err());
        assert!(members[0].respond(CampaignResponse::Opened, 0).is_err());

        let outcome = campaign_outcome(&members, 5000);
        assert_eq!(outcome.members, 5);
        assert_eq!(outcome.converted, 2);
        assert_eq!(outcome.bounced, 1);
        assert_eq!(outcome.total_revenue, 15000);
        assert_eq!(outcome.roi_bps, Some((15000 - 5000) * 10_000 / 5000));
        // Zero-cost campaign has no defined ROI.
        assert_eq!(campaign_outcome(&members, 0).roi_bps, None);
    }

    // Row 41 ------------------------------------------------------------

    #[test]
    fn bl4762_email_templates_sends_and_bounces() {
        let mut template = EmailTemplate {
            id: Uuid::new_v4(),
            api_name: "welcome_email".into(),
            subject: "Welcome".into(),
            body: "Hi {{first_name}}, your plan is {{plan}}.".into(),
        };
        assert_eq!(template.validate(), Ok(()));

        let mut record = HashMap::new();
        record.insert("first_name".to_string(), "Ada".to_string());
        // Unknown merge field renders empty, not the raw placeholder.
        assert_eq!(template.render(&record), "Hi Ada, your plan is .");

        template.body = "broken {{field body".to_string();
        assert!(template.validate().is_err());
        template.body = "ok".to_string();
        assert_eq!(template.validate(), Ok(()));

        // Bounce ledger: hard bounces suppress, soft bounces do not.
        let mut ledger = SendLedger::new();
        ledger.record("a@x.test", SendOutcome::Delivered);
        ledger.record("b@x.test", SendOutcome::SoftBounced);
        ledger.record("c@x.test", SendOutcome::HardBounced);
        ledger.record("c@x.test", SendOutcome::HardBounced);
        assert_eq!(
            (ledger.delivered, ledger.soft_bounces, ledger.hard_bounces),
            (1, 1, 2)
        );
        assert!(ledger.may_send("a@x.test"));
        assert!(ledger.may_send("b@x.test"));
        assert!(!ledger.may_send("c@x.test"));
        assert_eq!(ledger.suppressed, vec!["c@x.test".to_string()]);
    }

    // Row 42 ------------------------------------------------------------

    #[test]
    fn bl4762_journey_builder_multi_step_automation() {
        let journey = Journey {
            id: Uuid::new_v4(),
            api_name: "onboarding_nurture".into(),
            steps: vec![
                JourneyStep {
                    api_name: "intro_email".into(),
                    kind: JourneyStepKind::Email("welcome".into()),
                },
                JourneyStep {
                    api_name: "await_activation".into(),
                    kind: JourneyStepKind::Event("account_activated".into()),
                },
                JourneyStep {
                    api_name: "goal".into(),
                    kind: JourneyStepKind::Goal,
                },
            ],
        };
        assert_eq!(journey.validate(), Ok(()));
        // A journey that does not end in a Goal is rejected.
        let bad = Journey {
            id: Uuid::new_v4(),
            api_name: "bad".into(),
            steps: journey.steps[..2].to_vec(),
        };
        assert!(bad.validate().is_err());

        let mut en = Enrollment::start(&journey, Uuid::new_v4());
        assert_eq!(en.state, EnrollmentState::Active(0));
        // Irrelevant events do not advance.
        en.on_event(&journey, "something_else");
        assert_eq!(en.state, EnrollmentState::Active(0));
        en.on_event(&journey, "email_sent:welcome");
        assert_eq!(en.state, EnrollmentState::Active(1));
        // Satisfying the last real step completes the enrollment (the Goal
        // marker is terminal and never waits for an event).
        en.on_event(&journey, "account_activated");
        assert_eq!(en.state, EnrollmentState::Completed);
        // Events after completion are ignored.
        en.on_event(&journey, "account_activated");
        assert_eq!(en.state, EnrollmentState::Completed);
    }

    // Row 43 ------------------------------------------------------------

    fn profile(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn bl4762_audience_segmentation_filters_and_lists() {
        let segment = Segment {
            id: Uuid::new_v4(),
            api_name: "mumbai_enterprise".into(),
            criteria: vec![
                SegmentCriterion {
                    field: "city".into(),
                    op: SegmentOp::Equals,
                    value: "Mumbai".into(),
                },
                SegmentCriterion {
                    field: "arr".into(),
                    op: SegmentOp::GreaterThan,
                    value: "100000".into(),
                },
            ],
        };
        assert_eq!(segment.validate(), Ok(()));

        let profiles = vec![
            (
                Uuid::new_v4(),
                profile(&[("city", "Mumbai"), ("arr", "250000")]),
            ),
            (
                Uuid::new_v4(),
                profile(&[("city", "Mumbai"), ("arr", "90000")]),
            ), // arr too low
            (
                Uuid::new_v4(),
                profile(&[("city", "Pune"), ("arr", "500000")]),
            ), // wrong city
            (Uuid::new_v4(), profile(&[("city", "Mumbai")])), // missing arr
        ];
        let list = segment.evaluate(&profiles);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0], profiles[0].0);

        // Contains is case-insensitive; a missing field never matches, even NotEquals.
        assert!(SegmentCriterion {
            field: "company".into(),
            op: SegmentOp::Contains,
            value: "acm".into()
        }
        .matches(&profile(&[("company", "ACME Ltd")])));
        assert!(!SegmentCriterion {
            field: "tier".into(),
            op: SegmentOp::NotEquals,
            value: "gold".into()
        }
        .matches(&profile(&[("other", "x")])));
        assert!(SegmentCriterion {
            field: "tier".into(),
            op: SegmentOp::NotEquals,
            value: "gold".into()
        }
        .matches(&profile(&[("tier", "silver")])));
        // Empty segment is invalid.
        let empty = Segment {
            id: Uuid::new_v4(),
            api_name: "e".into(),
            criteria: vec![],
        };
        assert!(empty.validate().is_err());
    }

    // Row 50 ------------------------------------------------------------

    #[test]
    fn bl4762_b2b_nurture_sales_readiness() {
        let mut p = NurtureProspect::new(Uuid::new_v4(), "mid_market_q4");
        assert!(!p.sales_ready());
        p.touch(NurtureTouch::EmailSent);
        p.touch(NurtureTouch::Opened); // 5
        p.touch(NurtureTouch::Clicked); // 10
        assert_eq!(p.score, 15);
        assert!(!p.sales_ready()); // touches ok but score low
        p.touch(NurtureTouch::WebinarAttended); // +30 -> 45
        assert!(p.sales_ready());

        // High score but too few touches is not sales-ready.
        let mut q = NurtureProspect::new(Uuid::new_v4(), "enterprise");
        q.touch(NurtureTouch::WebinarAttended);
        q.touch(NurtureTouch::WebinarAttended);
        assert_eq!(q.score, 60);
        assert!(!q.sales_ready());
    }

    // Row 53 ------------------------------------------------------------

    #[test]
    fn bl4762_loyalty_points_and_tiers() {
        let tiers = vec![
            LoyaltyTierDef {
                api_name: "member".into(),
                min_lifetime_points: 0,
                multiplier_bp: 10_000,
            },
            LoyaltyTierDef {
                api_name: "silver".into(),
                min_lifetime_points: 1000,
                multiplier_bp: 12_500,
            },
            LoyaltyTierDef {
                api_name: "gold".into(),
                min_lifetime_points: 5000,
                multiplier_bp: 15_000,
            },
        ];
        let mut acct = LoyaltyAccount::default();
        // Zero spend rejected.
        assert_eq!(acct.accrue(&tiers, 0), Err(LoyaltyError::ZeroSpend));
        // Member tier: 1x.
        assert_eq!(acct.accrue(&tiers, 800), Ok(800));
        // Still member tier for this accrual (800 < 1000); crosses after.
        assert_eq!(acct.accrue(&tiers, 400), Ok(400));
        assert_eq!(acct.lifetime_points, 1200);
        assert_eq!(
            resolve_loyalty_tier(&tiers, 1200).unwrap().api_name,
            "silver"
        );
        // The next accrual earns at the silver 1.25x multiplier.
        assert_eq!(acct.accrue(&tiers, 400), Ok(500));
        assert_eq!(acct.lifetime_points, 1700);
        // Redeem below the balance works; over the balance is rejected.
        acct.redeem(300).unwrap();
        assert_eq!(acct.balance, 1400);
        assert_eq!(acct.redeemed, 300);
        assert_eq!(acct.redeem(5000), Err(LoyaltyError::InsufficientBalance));
    }
}
