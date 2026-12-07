//! BL4686: M6 integration — Slack integration (row 179) and API-led
//! integration flows (row 180). Builds on the CDC/OData API surface of
//! BL4639; error and Result types come from the crate root.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{ApiError, Result};

// ---------------------------------------------------------------------------
// Row 179: Slack integration (workspace, channel, workflow posting)
// ---------------------------------------------------------------------------

/// A connected Slack workspace for a tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackWorkspace {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Slack workspace/team id (starts with T).
    pub slack_team_id: String,
    pub name: String,
    /// Bot token scope granted during OAuth install.
    pub bot_scopes: Vec<String>,
    pub is_active: bool,
    pub connected_at: DateTime<Utc>,
}

impl SlackWorkspace {
    /// A workspace may post when installed with both messaging scopes.
    pub fn can_post(&self) -> bool {
        self.is_active
            && self.bot_scopes.iter().any(|s| s == "chat:write")
            && self.bot_scopes.iter().any(|s| s == "channels:read")
    }

    pub fn validate(&self) -> Result<()> {
        if !self.slack_team_id.starts_with('T') || self.slack_team_id.len() < 2 {
            return Err(ApiError::Validation(
                "slack_team_id must be a Slack team id starting with T".into(),
            ));
        }
        if self.name.trim().is_empty() {
            return Err(ApiError::Validation(
                "workspace name must not be empty".into(),
            ));
        }
        Ok(())
    }
}

/// A Slack channel an alert or record-feed workflow posts into.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackChannel {
    pub id: Uuid,
    pub workspace_id: Uuid,
    /// Slack channel id (starts with C).
    pub slack_channel_id: String,
    pub name: String,
}

/// One posted message produced by an integration workflow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackPost {
    pub id: Uuid,
    pub channel_id: Uuid,
    /// Record that triggered the post, e.g. ("order", uuid).
    pub source_object: String,
    pub source_record_id: Uuid,
    pub text: String,
    pub posted_at: DateTime<Utc>,
}

/// Render the message an integration workflow posts for a record event.
/// The text is deterministic so tests and downstream parsers can rely on it.
pub fn render_workflow_post(object: &str, event: &str, record_id: Uuid, summary: &str) -> String {
    format!("[{}] {} {} — {}", event, object, record_id, summary)
}

/// Post a workflow message: validates the workspace, channel membership and
/// non-empty text before the message leaves the system.
pub fn post_workflow_message(
    workspace: &SlackWorkspace,
    channel: &SlackChannel,
    source_object: &str,
    source_record_id: Uuid,
    text: &str,
    now: DateTime<Utc>,
) -> Result<SlackPost> {
    workspace.validate()?;
    if !workspace.can_post() {
        return Err(ApiError::Validation(
            "workspace is not installed with chat:write scope".into(),
        ));
    }
    if channel.workspace_id != workspace.id {
        return Err(ApiError::Validation(
            "channel belongs to a different workspace".into(),
        ));
    }
    if text.trim().is_empty() {
        return Err(ApiError::Validation(
            "message text must not be empty".into(),
        ));
    }
    Ok(SlackPost {
        id: Uuid::new_v4(),
        channel_id: channel.id,
        source_object: source_object.to_string(),
        source_record_id,
        text: text.to_string(),
        posted_at: now,
    })
}

// ---------------------------------------------------------------------------
// Row 180: MuleSoft-style API-led integration flows
// ---------------------------------------------------------------------------

/// The three API-led layers of an integration flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiLedLayer {
    /// System API: wraps one backend system.
    System,
    /// Process API: orchestrates across system APIs.
    Process,
    /// Experience API: shapes data for one consumer channel.
    Experience,
}

impl ApiLedLayer {
    /// Layer rank: calls must go strictly downward (higher rank may call lower).
    fn rank(&self) -> u8 {
        match self {
            Self::System => 0,
            Self::Process => 1,
            Self::Experience => 2,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Process => "process",
            Self::Experience => "experience",
        }
    }
}

/// One API-led fragment: an endpoint in a layer that may call fragments in
/// strictly lower layers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowFragment {
    pub id: Uuid,
    pub name: String,
    pub layer: ApiLedLayer,
    /// Endpoint path, e.g. /api/orders.
    pub path: String,
    /// Names of fragments this fragment calls.
    pub calls: Vec<String>,
}

/// A complete API-led integration flow: experience > process > system.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationFlow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub fragments: Vec<FlowFragment>,
}

impl IntegrationFlow {
    fn fragment(&self, name: &str) -> Option<&FlowFragment> {
        self.fragments.iter().find(|f| f.name == name)
    }

    /// Validate the layering discipline: a fragment may only call fragments
    /// in strictly lower layers (experience > process > system), and every
    /// called fragment must exist. Paths must be unique.
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(ApiError::Validation("flow name must not be empty".into()));
        }
        if self.fragments.is_empty() {
            return Err(ApiError::Validation(
                "flow needs at least one fragment".into(),
            ));
        }
        let mut paths = std::collections::BTreeSet::new();
        for f in &self.fragments {
            if !paths.insert(f.path.as_str()) {
                return Err(ApiError::Validation(format!(
                    "duplicate endpoint path {}",
                    f.path
                )));
            }
            for callee in &f.calls {
                let target = self.fragment(callee).ok_or_else(|| {
                    ApiError::Validation(format!(
                        "fragment {} calls unknown fragment {}",
                        f.name, callee
                    ))
                })?;
                if target.layer.rank() >= f.layer.rank() {
                    return Err(ApiError::Validation(format!(
                        "fragment {} ({}) may only call lower layers, {} is {}",
                        f.name,
                        f.layer.as_str(),
                        callee,
                        target.layer.as_str()
                    )));
                }
            }
        }
        Ok(())
    }

    /// Resolve the call chain from an experience fragment down to the system
    /// fragments it ultimately reaches.
    pub fn resolve_downstream(&self, entry: &str) -> Result<Vec<String>> {
        self.validate()?;
        let mut order = Vec::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(entry.to_string());
        while let Some(name) = queue.pop_front() {
            let f = self
                .fragment(&name)
                .ok_or_else(|| ApiError::NotFound(format!("no fragment named {}", name)))?;
            for c in &f.calls {
                if !order.contains(c) {
                    order.push(c.clone());
                    queue.push_back(c.clone());
                }
            }
        }
        Ok(order)
    }
}

// ---------------------------------------------------------------------------
// BL4686 tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4686_tests {
    use super::*;

    fn workspace(active: bool) -> SlackWorkspace {
        SlackWorkspace {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            slack_team_id: "T0123ABC".into(),
            name: "Sankasi HQ".into(),
            bot_scopes: vec!["chat:write".into(), "channels:read".into()],
            is_active: active,
            connected_at: Utc::now(),
        }
    }

    // Row 179: Slack integration
    #[test]
    fn bl4686_slack_workspace_scopes_gate_posting() {
        let mut ws = workspace(true);
        assert!(ws.can_post());
        assert!(ws.validate().is_ok());
        ws.bot_scopes = vec!["channels:read".into()];
        assert!(!ws.can_post(), "chat:write is required to post");
        ws.is_active = false;
        ws.bot_scopes = vec!["chat:write".into(), "channels:read".into()];
        assert!(!ws.can_post(), "a disconnected workspace cannot post");
    }

    #[test]
    fn bl4686_slack_workspace_rejects_bad_team_id() {
        let mut ws = workspace(true);
        ws.slack_team_id = "nope".into();
        assert!(ws.validate().is_err());
    }

    #[test]
    fn bl4686_slack_post_rejects_wrong_workspace_and_empty_text() {
        let ws = workspace(true);
        let mut ch = SlackChannel {
            id: Uuid::new_v4(),
            workspace_id: ws.id,
            slack_channel_id: "C0123".into(),
            name: "orders".into(),
        };
        let rid = Uuid::new_v4();
        let text = render_workflow_post("order", "created", rid, "Acme GmbH, 12× widget");
        assert_eq!(
            text,
            format!("[created] order {} — Acme GmbH, 12× widget", rid)
        );
        assert!(post_workflow_message(&ws, &ch, "order", rid, &text, Utc::now()).is_ok());

        let other_ws = workspace(true);
        ch.workspace_id = other_ws.id;
        assert!(post_workflow_message(&ws, &ch, "order", rid, &text, Utc::now()).is_err());
        ch.workspace_id = ws.id;
        assert!(post_workflow_message(&ws, &ch, "order", rid, "  ", Utc::now()).is_err());
    }

    // Row 180: API-led integration flows
    fn flow() -> IntegrationFlow {
        IntegrationFlow {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "order-to-cash".into(),
            fragments: vec![
                FlowFragment {
                    id: Uuid::new_v4(),
                    name: "storefront".into(),
                    layer: ApiLedLayer::Experience,
                    path: "/api/storefront/orders".into(),
                    calls: vec!["order-orchestrator".into()],
                },
                FlowFragment {
                    id: Uuid::new_v4(),
                    name: "order-orchestrator".into(),
                    layer: ApiLedLayer::Process,
                    path: "/api/process/orders".into(),
                    calls: vec!["erp-orders".into(), "crm-customers".into()],
                },
                FlowFragment {
                    id: Uuid::new_v4(),
                    name: "erp-orders".into(),
                    layer: ApiLedLayer::System,
                    path: "/api/system/erp/orders".into(),
                    calls: vec![],
                },
                FlowFragment {
                    id: Uuid::new_v4(),
                    name: "crm-customers".into(),
                    layer: ApiLedLayer::System,
                    path: "/api/system/crm/customers".into(),
                    calls: vec![],
                },
            ],
        }
    }

    #[test]
    fn bl4686_flow_layering_valid() {
        let f = flow();
        assert!(f.validate().is_ok());
        let downstream = f.resolve_downstream("storefront").unwrap();
        assert_eq!(
            downstream,
            vec!["order-orchestrator", "erp-orders", "crm-customers"]
        );
    }

    #[test]
    fn bl4686_flow_rejects_upward_call() {
        let mut f = flow();
        f.fragments[3].calls.push("storefront".into());
        assert!(
            f.validate().is_err(),
            "a system API must not call an experience API"
        );
    }

    #[test]
    fn bl4686_flow_rejects_unknown_callee_and_dup_paths() {
        let mut f = flow();
        f.fragments[0].calls.push("ghost".into());
        assert!(f.validate().is_err());
        let mut f2 = flow();
        f2.fragments[2].path = f2.fragments[0].path.clone();
        assert!(f2.validate().is_err());
    }
}
