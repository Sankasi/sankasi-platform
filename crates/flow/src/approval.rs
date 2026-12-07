//! BL4555: Approval-process state machines for flow engine.
//!
//! Models multi-step approval workflows with configurable approver lists,
//! decision recording, and state transitions (Pending → Approved | Rejected).
//! Approval requests are serializable for persistence via the jobs crate
//! through the `ApprovalJobAdapter` trait.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The current state of an approval process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalState {
    /// Awaiting decisions from one or more approvers.
    Pending,
    /// All required approvers have approved.
    Approved,
    /// At least one approver rejected; no further decisions accepted.
    Rejected,
}

/// A recorded decision by an approver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecision {
    pub approver: String,
    pub approved: bool,
    pub comment: String,
    pub decided_at: DateTime<Utc>,
}

/// A serializable approval request that can be persisted as a job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub flow_id: String,
    pub tenant_id: String,
    pub record_object: String,
    pub record_id: String,
    pub approvers: Vec<String>,
    pub state: ApprovalState,
    pub created_at: DateTime<Utc>,
    pub decisions: Vec<ApprovalDecision>,
}

/// Trait for persisting approval requests as jobs. Implementations bridge
/// to the platform's jobs crate for durable execution and retry.
#[async_trait::async_trait]
pub trait ApprovalJobAdapter: Send + Sync {
    /// Persist a new or updated approval request as a job.
    async fn save(&self, request: &ApprovalRequest) -> Result<(), String>;
    /// Load an approval request by ID. Returns None if not found.
    async fn load(&self, id: &str) -> Result<Option<ApprovalRequest>, String>;
}

/// In-memory approval process state machine. Tracks approver list,
/// recorded decisions, and computes the aggregate state.
#[derive(Debug, Clone)]
pub struct ApprovalProcess {
    request: ApprovalRequest,
}

impl ApprovalProcess {
    /// Create a new pending approval process with the given approvers.
    pub fn new(id: impl Into<String>, approvers: Vec<String>) -> Self {
        Self {
            request: ApprovalRequest {
                id: id.into(),
                flow_id: String::new(),
                tenant_id: String::new(),
                record_object: String::new(),
                record_id: String::new(),
                approvers,
                state: ApprovalState::Pending,
                created_at: Utc::now(),
                decisions: Vec::new(),
            },
        }
    }

    /// Create from an existing serialized request (e.g. loaded from a job).
    pub fn from_request(request: ApprovalRequest) -> Self {
        Self { request }
    }

    /// Current aggregate state.
    pub fn state(&self) -> ApprovalState {
        self.request.state.clone()
    }

    /// Record a decision from an approver. If the process is already in a
    /// terminal state (Approved or Rejected), the decision is ignored.
    /// A rejection immediately transitions to Rejected. An approval only
    /// transitions to Approved when all listed approvers have approved.
    pub fn record_decision(&mut self, approver: &str, approved: bool, comment: impl Into<String>) {
        // Terminal states do not accept further decisions.
        if self.request.state != ApprovalState::Pending {
            return;
        }

        // Ignore duplicate decisions from the same approver.
        if self
            .request
            .decisions
            .iter()
            .any(|d| d.approver == approver)
        {
            return;
        }

        let decision = ApprovalDecision {
            approver: approver.to_string(),
            approved,
            comment: comment.into(),
            decided_at: Utc::now(),
        };
        self.request.decisions.push(decision);

        if !approved {
            // Any rejection ends the process immediately.
            self.request.state = ApprovalState::Rejected;
        } else {
            // Check if all approvers have now approved.
            let all_approved = self.request.approvers.iter().all(|a| {
                self.request
                    .decisions
                    .iter()
                    .any(|d| d.approver == *a && d.approved)
            });
            if all_approved {
                self.request.state = ApprovalState::Approved;
            }
        }
    }

    /// Borrow the underlying serializable request (for persistence).
    pub fn as_request(&self) -> &ApprovalRequest {
        &self.request
    }

    /// Consume self and return the request.
    pub fn into_request(self) -> ApprovalRequest {
        self.request
    }
}
