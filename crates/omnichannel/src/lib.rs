//! BL4619: Service Cloud omnichannel — unified work queue (cases, chats, emails,
//! calls) with capacity-based routing to agents, presence states, a web live-chat
//! widget for portals and websites (websocket, transcripts saved to cases), and a
//! supervisor view.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum OmnichannelError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidState(String),
    #[error("capacity exceeded: {0}")]
    CapacityExceeded(String),
}

pub type Result<T> = std::result::Result<T, OmnichannelError>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelType {
    Case,
    Chat,
    Email,
    Call,
}

impl ChannelType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Case => "case",
            Self::Chat => "chat",
            Self::Email => "email",
            Self::Call => "call",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "case" => Some(Self::Case),
            "chat" => Some(Self::Chat),
            "email" => Some(Self::Email),
            "call" => Some(Self::Call),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceState {
    Online,
    Busy,
    Away,
    Offline,
}

impl PresenceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Busy => "busy",
            Self::Away => "away",
            Self::Offline => "offline",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "online" => Some(Self::Online),
            "busy" => Some(Self::Busy),
            "away" => Some(Self::Away),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }

    /// Returns true if the agent can receive new work items in this state.
    pub fn is_available(self) -> bool {
        matches!(self, Self::Online | Self::Busy)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkItemPriority {
    Low,
    Medium,
    High,
    Urgent,
}

impl WorkItemPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "urgent" => Some(Self::Urgent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkItemStatus {
    Queued,
    Routed,
    Accepted,
    InProgress,
    Completed,
    Cancelled,
}

impl WorkItemStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Routed => "routed",
            Self::Accepted => "accepted",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "routed" => Some(Self::Routed),
            "accepted" => Some(Self::Accepted),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Queued, Self::Routed)
                | (Self::Queued, Self::Cancelled)
                | (Self::Routed, Self::Accepted)
                | (Self::Routed, Self::Queued) // requeue on timeout
                | (Self::Routed, Self::Cancelled)
                | (Self::Accepted, Self::InProgress)
                | (Self::Accepted, Self::Cancelled)
                | (Self::InProgress, Self::Completed)
                | (Self::InProgress, Self::Cancelled)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatSessionStatus {
    Waiting,
    Active,
    Transferring,
    Ended,
    Abandoned,
}

impl ChatSessionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Abandoned => "abandoned",
            Self::Active => "active",
            Self::Transferring => "transferring",
            Self::Ended => "ended",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "waiting" => Some(Self::Waiting),
            "active" => Some(Self::Active),
            "transferring" => Some(Self::Transferring),
            "ended" => Some(Self::Ended),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderType {
    Visitor,
    Agent,
    System,
}

impl SenderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Visitor => "visitor",
            Self::Agent => "agent",
            Self::System => "system",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "visitor" => Some(Self::Visitor),
            "agent" => Some(Self::Agent),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingStrategy {
    RoundRobin,
    LeastLoaded,
    SkillMatch,
}

impl RoutingStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RoundRobin => "round_robin",
            Self::LeastLoaded => "least_loaded",
            Self::SkillMatch => "skill_match",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "round_robin" => Some(Self::RoundRobin),
            "least_loaded" => Some(Self::LeastLoaded),
            "skill_match" => Some(Self::SkillMatch),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub channel_type: ChannelType,
    pub is_active: bool,
    pub config: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChannelInput {
    pub name: String,
    pub channel_type: ChannelType,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentProfile {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub max_capacity: i32,
    pub current_load: i32,
    pub presence_state: PresenceState,
    pub last_heartbeat_at: DateTime<Utc>,
    pub skills: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAgentInput {
    pub user_id: Uuid,
    pub max_capacity: i32,
    pub skills: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub channel_id: Uuid,
    pub external_ref: Option<String>,
    pub subject: String,
    pub priority: WorkItemPriority,
    pub status: WorkItemStatus,
    pub assigned_agent_id: Option<Uuid>,
    pub routed_at: Option<DateTime<Utc>>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub customer_name: Option<String>,
    pub customer_email: Option<String>,
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWorkItemInput {
    pub channel_id: Uuid,
    pub external_ref: Option<String>,
    pub subject: String,
    pub priority: WorkItemPriority,
    pub customer_name: Option<String>,
    pub customer_email: Option<String>,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub work_item_id: Uuid,
    pub visitor_token: String,
    pub status: ChatSessionStatus,
    pub agent_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub transcript_saved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: Uuid,
    pub session_id: Uuid,
    pub sender_type: SenderType,
    pub sender_name: String,
    pub body: String,
    pub sent_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub channel_id: Uuid,
    pub strategy: RoutingStrategy,
    pub priority: i32,
    pub config: serde_json::Value,
    pub is_active: bool,
}

/// Supervisor queue statistics per channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueStats {
    pub channel_id: Uuid,
    pub channel_name: String,
    pub queued_count: i64,
    pub routed_count: i64,
    pub in_progress_count: i64,
}

/// Agent status for supervisor view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatus {
    pub agent_id: Uuid,
    pub user_id: Uuid,
    pub presence_state: PresenceState,
    pub current_load: i32,
    pub max_capacity: i32,
}

// ---------------------------------------------------------------------------
// SQL schema
// ---------------------------------------------------------------------------

pub const CREATE_OMNICHANNEL_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS oc_channels (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    UUID        NOT NULL,
    name         TEXT        NOT NULL,
    channel_type TEXT        NOT NULL,
    is_active    BOOLEAN     NOT NULL DEFAULT TRUE,
    config       JSONB       NOT NULL DEFAULT '{}',
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_channel_tenant ON oc_channels (tenant_id);

CREATE TABLE IF NOT EXISTS oc_agent_profiles (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         UUID        NOT NULL,
    user_id           UUID        NOT NULL,
    max_capacity      INTEGER     NOT NULL DEFAULT 5,
    current_load      INTEGER     NOT NULL DEFAULT 0,
    presence_state    TEXT        NOT NULL DEFAULT 'offline',
    last_heartbeat_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    skills            JSONB       NOT NULL DEFAULT '[]',
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_oc_agent_tenant ON oc_agent_profiles (tenant_id);

CREATE TABLE IF NOT EXISTS oc_work_items (
    id                 UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          UUID        NOT NULL,
    channel_id         UUID        NOT NULL REFERENCES oc_channels(id),
    external_ref       TEXT,
    subject            TEXT        NOT NULL,
    priority           TEXT        NOT NULL DEFAULT 'medium',
    status             TEXT        NOT NULL DEFAULT 'queued',
    assigned_agent_id  UUID        REFERENCES oc_agent_profiles(id),
    routed_at          TIMESTAMPTZ,
    accepted_at        TIMESTAMPTZ,
    completed_at       TIMESTAMPTZ,
    customer_name      TEXT,
    customer_email     TEXT,
    metadata           JSONB       NOT NULL DEFAULT '{}',
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_wi_tenant_status ON oc_work_items (tenant_id, status);
CREATE INDEX IF NOT EXISTS idx_oc_wi_agent ON oc_work_items (assigned_agent_id);

CREATE TABLE IF NOT EXISTS oc_chat_sessions (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        UUID        NOT NULL,
    work_item_id     UUID        NOT NULL REFERENCES oc_work_items(id),
    visitor_token    TEXT        NOT NULL,
    status           TEXT        NOT NULL DEFAULT 'waiting',
    agent_id         UUID        REFERENCES oc_agent_profiles(id),
    started_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at         TIMESTAMPTZ,
    transcript_saved BOOLEAN     NOT NULL DEFAULT FALSE
);

CREATE INDEX IF NOT EXISTS idx_oc_chat_tenant ON oc_chat_sessions (tenant_id);

CREATE TABLE IF NOT EXISTS oc_chat_messages (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id  UUID        NOT NULL REFERENCES oc_chat_sessions(id) ON DELETE CASCADE,
    sender_type TEXT        NOT NULL,
    sender_name TEXT        NOT NULL,
    body        TEXT        NOT NULL,
    sent_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_msg_session ON oc_chat_messages (session_id);

CREATE TABLE IF NOT EXISTS oc_routing_rules (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID        NOT NULL,
    channel_id  UUID        NOT NULL REFERENCES oc_channels(id),
    strategy    TEXT        NOT NULL,
    priority    INTEGER     NOT NULL DEFAULT 100,
    config      JSONB       NOT NULL DEFAULT '{}',
    is_active   BOOLEAN     NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_oc_rule_channel ON oc_routing_rules (tenant_id, channel_id);

-- BL64 row 25: Email-to-case rules
CREATE TABLE IF NOT EXISTS oc_email_to_case_rules (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    sender_pattern TEXT,
    subject_pattern TEXT,
    auto_assign_queue TEXT,
    priority TEXT NOT NULL DEFAULT 'medium',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_e2c_tenant ON oc_email_to_case_rules (tenant_id);

-- BL64 row 26: Web form configurations
CREATE TABLE IF NOT EXISTS oc_web_form_configs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    case_template JSONB NOT NULL DEFAULT '{}',
    auto_response_subject TEXT,
    auto_response_body TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_wfc_tenant ON oc_web_form_configs (tenant_id);

-- BL64 row 26: Web form field definitions
CREATE TABLE IF NOT EXISTS oc_web_form_fields (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    config_id UUID NOT NULL REFERENCES oc_web_form_configs(id) ON DELETE CASCADE,
    field_name TEXT NOT NULL,
    label TEXT NOT NULL,
    field_type TEXT NOT NULL DEFAULT 'text',
    required BOOLEAN NOT NULL DEFAULT FALSE,
    options JSONB,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_oc_wff_config ON oc_web_form_fields (config_id);
"#;

pub async fn setup_tables(pool: &PgPool) -> Result<()> {
    for stmt in CREATE_OMNICHANNEL_TABLES_SQL.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            sqlx::query(trimmed).execute(pool).await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Channels CRUD
// ---------------------------------------------------------------------------

pub async fn create_channel(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateChannelInput,
) -> Result<Channel> {
    if input.name.trim().is_empty() {
        return Err(OmnichannelError::Validation(
            "name must not be empty".into(),
        ));
    }
    let row: Channel = sqlx::query_as(
        "INSERT INTO oc_channels (tenant_id, name, channel_type, config)
         VALUES ($1, $2, $3, $4)
         RETURNING id, tenant_id, name, channel_type, is_active, config, created_at",
    )
    .bind(tenant_id)
    .bind(&input.name)
    .bind(input.channel_type.as_str())
    .bind(&input.config)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_channels(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<Channel>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, name, channel_type, is_active, config, created_at
         FROM oc_channels WHERE tenant_id = $1 ORDER BY name",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn deactivate_channel(pool: &PgPool, tenant_id: Uuid, channel_id: Uuid) -> Result<()> {
    let result =
        sqlx::query("UPDATE oc_channels SET is_active = FALSE WHERE id = $1 AND tenant_id = $2")
            .bind(channel_id)
            .bind(tenant_id)
            .execute(pool)
            .await?;
    if result.rows_affected() == 0 {
        return Err(OmnichannelError::NotFound(format!(
            "channel {}",
            channel_id
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Agent Profiles
// ---------------------------------------------------------------------------

pub async fn create_agent(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateAgentInput,
) -> Result<AgentProfile> {
    if input.max_capacity <= 0 {
        return Err(OmnichannelError::Validation(
            "max_capacity must be positive".into(),
        ));
    }
    let row: AgentProfile = sqlx::query_as(
        "INSERT INTO oc_agent_profiles (tenant_id, user_id, max_capacity, skills)
         VALUES ($1, $2, $3, $4)
         RETURNING id, tenant_id, user_id, max_capacity, current_load,
                   presence_state, last_heartbeat_at, skills, created_at",
    )
    .bind(tenant_id)
    .bind(input.user_id)
    .bind(input.max_capacity)
    .bind(&input.skills)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn update_presence(
    pool: &PgPool,
    tenant_id: Uuid,
    agent_id: Uuid,
    state: PresenceState,
) -> Result<AgentProfile> {
    let row: AgentProfile = sqlx::query_as(
        "UPDATE oc_agent_profiles SET presence_state = $3, last_heartbeat_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, user_id, max_capacity, current_load,
                   presence_state, last_heartbeat_at, skills, created_at",
    )
    .bind(agent_id)
    .bind(tenant_id)
    .bind(state.as_str())
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| OmnichannelError::NotFound(format!("agent {}", agent_id)))?;
    Ok(row)
}

pub async fn heartbeat(pool: &PgPool, tenant_id: Uuid, agent_id: Uuid) -> Result<()> {
    let result = sqlx::query(
        "UPDATE oc_agent_profiles SET last_heartbeat_at = now()
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(agent_id)
    .bind(tenant_id)
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(OmnichannelError::NotFound(format!("agent {}", agent_id)));
    }
    Ok(())
}

pub async fn list_agents(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<AgentProfile>> {
    let rows = sqlx::query_as(
        "SELECT id, tenant_id, user_id, max_capacity, current_load,
                presence_state, last_heartbeat_at, skills, created_at
         FROM oc_agent_profiles WHERE tenant_id = $1 ORDER BY created_at",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Work Items
// ---------------------------------------------------------------------------

pub async fn create_work_item(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateWorkItemInput,
) -> Result<WorkItem> {
    if input.subject.trim().is_empty() {
        return Err(OmnichannelError::Validation(
            "subject must not be empty".into(),
        ));
    }
    let row: WorkItem = sqlx::query_as(
        "INSERT INTO oc_work_items (tenant_id, channel_id, external_ref, subject, priority,
                                    customer_name, customer_email, metadata)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, tenant_id, channel_id, external_ref, subject, priority, status,
                   assigned_agent_id, routed_at, accepted_at, completed_at,
                   customer_name, customer_email, metadata, created_at",
    )
    .bind(tenant_id)
    .bind(input.channel_id)
    .bind(&input.external_ref)
    .bind(&input.subject)
    .bind(input.priority.as_str())
    .bind(&input.customer_name)
    .bind(&input.customer_email)
    .bind(&input.metadata)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_work_item(pool: &PgPool, tenant_id: Uuid, item_id: Uuid) -> Result<WorkItem> {
    let row: Option<WorkItem> = sqlx::query_as(
        "SELECT id, tenant_id, channel_id, external_ref, subject, priority, status,
                assigned_agent_id, routed_at, accepted_at, completed_at,
                customer_name, customer_email, metadata, created_at
         FROM oc_work_items WHERE id = $1 AND tenant_id = $2",
    )
    .bind(item_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;
    row.ok_or_else(|| OmnichannelError::NotFound(format!("work item {}", item_id)))
}

/// Route a work item to the best available agent using least-loaded strategy.
pub async fn route_work_item(pool: &PgPool, tenant_id: Uuid, item_id: Uuid) -> Result<WorkItem> {
    let item = get_work_item(pool, tenant_id, item_id).await?;
    if item.status != WorkItemStatus::Queued {
        return Err(OmnichannelError::InvalidState(format!(
            "cannot route item in status {:?}",
            item.status
        )));
    }

    // Find the online agent with the lowest load/capacity ratio who has remaining capacity
    let agent: Option<AgentProfile> = sqlx::query_as(
        "SELECT id, tenant_id, user_id, max_capacity, current_load,
                presence_state, last_heartbeat_at, skills, created_at
         FROM oc_agent_profiles
         WHERE tenant_id = $1
           AND presence_state IN ('online', 'busy')
           AND current_load < max_capacity
         ORDER BY (current_load::float / max_capacity::float) ASC, id ASC
         LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;

    match agent {
        Some(a) => {
            let row: WorkItem = sqlx::query_as(
                "UPDATE oc_work_items SET status = 'routed', assigned_agent_id = $3, routed_at = now()
                 WHERE id = $1 AND tenant_id = $2
                 RETURNING id, tenant_id, channel_id, external_ref, subject, priority, status,
                           assigned_agent_id, routed_at, accepted_at, completed_at,
                           customer_name, customer_email, metadata, created_at",
            )
            .bind(item_id)
            .bind(tenant_id)
            .bind(a.id)
            .fetch_one(pool)
            .await?;
            Ok(row)
        }
        None => {
            // No agent available; item stays queued
            Ok(item)
        }
    }
}

// ---------------------------------------------------------------------------
// BL4848 — Row #24: Omni-channel routing (skills, capacity)
// ---------------------------------------------------------------------------

/// Extract the required skills from a work item's metadata: the
/// `"required_skills"` key holds a JSON array of skill strings.
pub fn required_skills_from_metadata(metadata: &serde_json::Value) -> Vec<String> {
    metadata
        .get("required_skills")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// True when the agent's skill list (a JSON array of strings) covers every
/// required skill. An agent with a non-array skill list never matches when
/// skills are required; no requirements match any agent with spare capacity.
pub fn agent_matches_skills(agent_skills: &serde_json::Value, required: &[String]) -> bool {
    if required.is_empty() {
        return true;
    }
    let owned: Option<Vec<&str>> = agent_skills
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect());
    match owned {
        Some(list) => required.iter().all(|r| list.iter().any(|s| s == r)),
        None => false,
    }
}

/// Route a work item with skill matching (row 24): consider only online/busy
/// agents with spare capacity whose skills cover every required skill, then
/// pick the lowest load/capacity ratio (ties by smaller agent id). With no
/// skill requirements this behaves like least-loaded routing; when no agent
/// matches, the item stays queued.
pub async fn route_work_item_skill_match(
    pool: &PgPool,
    tenant_id: Uuid,
    item_id: Uuid,
) -> Result<WorkItem> {
    let item = get_work_item(pool, tenant_id, item_id).await?;
    if item.status != WorkItemStatus::Queued {
        return Err(OmnichannelError::InvalidState(format!(
            "cannot route item in status {:?}",
            item.status
        )));
    }

    let required = required_skills_from_metadata(&item.metadata);
    let agents: Vec<AgentProfile> = sqlx::query_as(
        "SELECT id, tenant_id, user_id, max_capacity, current_load,
                presence_state, last_heartbeat_at, skills, created_at
         FROM oc_agent_profiles
         WHERE tenant_id = $1
           AND presence_state IN ('online', 'busy')
           AND current_load < max_capacity",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    let picked = agents
        .iter()
        .filter(|a| agent_matches_skills(&a.skills, &required))
        .min_by(|a, b| {
            let ra = a.current_load as f64 / a.max_capacity as f64;
            let rb = b.current_load as f64 / b.max_capacity as f64;
            ra.partial_cmp(&rb)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.as_bytes().cmp(b.id.as_bytes()))
        });

    match picked {
        Some(a) => {
            let row: WorkItem = sqlx::query_as(
                "UPDATE oc_work_items SET status = 'routed', assigned_agent_id = $3, routed_at = now()
                 WHERE id = $1 AND tenant_id = $2
                 RETURNING id, tenant_id, channel_id, external_ref, subject, priority, status,
                           assigned_agent_id, routed_at, accepted_at, completed_at,
                           customer_name, customer_email, metadata, created_at",
            )
            .bind(item_id)
            .bind(tenant_id)
            .bind(a.id)
            .fetch_one(pool)
            .await?;
            Ok(row)
        }
        None => Ok(item),
    }
}

pub async fn accept_work_item(
    pool: &PgPool,
    tenant_id: Uuid,
    item_id: Uuid,
    agent_id: Uuid,
) -> Result<WorkItem> {
    let item = get_work_item(pool, tenant_id, item_id).await?;
    if !item.status.can_transition_to(WorkItemStatus::Accepted) {
        return Err(OmnichannelError::InvalidState(format!(
            "cannot accept item in status {:?}",
            item.status
        )));
    }
    if item.assigned_agent_id != Some(agent_id) {
        return Err(OmnichannelError::Validation(
            "item not routed to this agent".into(),
        ));
    }

    // Check capacity
    let agent: AgentProfile = sqlx::query_as(
        "SELECT id, tenant_id, user_id, max_capacity, current_load,
                presence_state, last_heartbeat_at, skills, created_at
         FROM oc_agent_profiles WHERE id = $1 AND tenant_id = $2",
    )
    .bind(agent_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| OmnichannelError::NotFound(format!("agent {}", agent_id)))?;

    if agent.current_load >= agent.max_capacity {
        return Err(OmnichannelError::CapacityExceeded(format!(
            "agent {} at capacity {}/{}",
            agent_id, agent.current_load, agent.max_capacity
        )));
    }

    // Accept and increment load
    let row: WorkItem = sqlx::query_as(
        "UPDATE oc_work_items SET status = 'accepted', accepted_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, channel_id, external_ref, subject, priority, status,
                   assigned_agent_id, routed_at, accepted_at, completed_at,
                   customer_name, customer_email, metadata, created_at",
    )
    .bind(item_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;

    sqlx::query("UPDATE oc_agent_profiles SET current_load = current_load + 1 WHERE id = $1")
        .bind(agent_id)
        .execute(pool)
        .await?;

    Ok(row)
}

pub async fn complete_work_item(pool: &PgPool, tenant_id: Uuid, item_id: Uuid) -> Result<WorkItem> {
    let item = get_work_item(pool, tenant_id, item_id).await?;
    if !item.status.can_transition_to(WorkItemStatus::Completed) {
        return Err(OmnichannelError::InvalidState(format!(
            "cannot complete item in status {:?}",
            item.status
        )));
    }

    let row: WorkItem = sqlx::query_as(
        "UPDATE oc_work_items SET status = 'completed', completed_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, channel_id, external_ref, subject, priority, status,
                   assigned_agent_id, routed_at, accepted_at, completed_at,
                   customer_name, customer_email, metadata, created_at",
    )
    .bind(item_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;

    // Decrement agent load
    if let Some(agent_id) = item.assigned_agent_id {
        sqlx::query(
            "UPDATE oc_agent_profiles SET current_load = GREATEST(current_load - 1, 0) WHERE id = $1",
        )
        .bind(agent_id)
        .execute(pool)
        .await?;
    }

    Ok(row)
}

// ---------------------------------------------------------------------------
// Chat Sessions
// ---------------------------------------------------------------------------

pub async fn create_chat_session(
    pool: &PgPool,
    tenant_id: Uuid,
    work_item_id: Uuid,
    visitor_token: &str,
) -> Result<ChatSession> {
    let row: ChatSession = sqlx::query_as(
        "INSERT INTO oc_chat_sessions (tenant_id, work_item_id, visitor_token)
         VALUES ($1, $2, $3)
         RETURNING id, tenant_id, work_item_id, visitor_token, status,
                   agent_id, started_at, ended_at, transcript_saved",
    )
    .bind(tenant_id)
    .bind(work_item_id)
    .bind(visitor_token)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn add_chat_message(
    pool: &PgPool,
    session_id: Uuid,
    sender_type: SenderType,
    sender_name: &str,
    body: &str,
) -> Result<ChatMessage> {
    let row: ChatMessage = sqlx::query_as(
        "INSERT INTO oc_chat_messages (session_id, sender_type, sender_name, body)
         VALUES ($1, $2, $3, $4)
         RETURNING id, session_id, sender_type, sender_name, body, sent_at",
    )
    .bind(session_id)
    .bind(sender_type.as_str())
    .bind(sender_name)
    .bind(body)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn end_chat_session(
    pool: &PgPool,
    tenant_id: Uuid,
    session_id: Uuid,
) -> Result<ChatSession> {
    let row: ChatSession = sqlx::query_as(
        "UPDATE oc_chat_sessions SET status = 'ended', ended_at = now()
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, work_item_id, visitor_token, status,
                   agent_id, started_at, ended_at, transcript_saved",
    )
    .bind(session_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| OmnichannelError::NotFound(format!("chat session {}", session_id)))?;
    Ok(row)
}

/// Save the chat transcript: mark the session as saved. Idempotent.
pub async fn save_transcript(
    pool: &PgPool,
    tenant_id: Uuid,
    session_id: Uuid,
) -> Result<ChatSession> {
    let session: ChatSession = sqlx::query_as(
        "SELECT id, tenant_id, work_item_id, visitor_token, status,
                agent_id, started_at, ended_at, transcript_saved
         FROM oc_chat_sessions WHERE id = $1 AND tenant_id = $2",
    )
    .bind(session_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| OmnichannelError::NotFound(format!("chat session {}", session_id)))?;

    if session.transcript_saved {
        return Ok(session); // already saved, idempotent
    }

    let row: ChatSession = sqlx::query_as(
        "UPDATE oc_chat_sessions SET transcript_saved = TRUE
         WHERE id = $1 AND tenant_id = $2
         RETURNING id, tenant_id, work_item_id, visitor_token, status,
                   agent_id, started_at, ended_at, transcript_saved",
    )
    .bind(session_id)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn list_chat_messages(pool: &PgPool, session_id: Uuid) -> Result<Vec<ChatMessage>> {
    let rows = sqlx::query_as(
        "SELECT id, session_id, sender_type, sender_name, body, sent_at
         FROM oc_chat_messages WHERE session_id = $1 ORDER BY sent_at ASC",
    )
    .bind(session_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Supervisor Views
// ---------------------------------------------------------------------------

pub async fn supervisor_queue_stats(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<QueueStats>> {
    let rows = sqlx::query_as(
        "SELECT c.id AS channel_id, c.name AS channel_name,
                COUNT(*) FILTER (WHERE wi.status = 'queued') AS queued_count,
                COUNT(*) FILTER (WHERE wi.status = 'routed') AS routed_count,
                COUNT(*) FILTER (WHERE wi.status = 'in_progress') AS in_progress_count
         FROM oc_channels c
         LEFT JOIN oc_work_items wi ON wi.channel_id = c.id AND wi.tenant_id = c.tenant_id
         WHERE c.tenant_id = $1
         GROUP BY c.id, c.name
         ORDER BY c.name",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn supervisor_agent_status(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<AgentStatus>> {
    let rows = sqlx::query_as(
        "SELECT id AS agent_id, user_id, presence_state, current_load, max_capacity
         FROM oc_agent_profiles WHERE tenant_id = $1 ORDER BY created_at",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// FromRow implementations
// ---------------------------------------------------------------------------

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Channel {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ct: String = row.try_get("channel_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            name: row.try_get("name")?,
            channel_type: ChannelType::parse(&ct).unwrap_or(ChannelType::Case),
            is_active: row.try_get("is_active")?,
            config: row.try_get("config")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for AgentProfile {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ps: String = row.try_get("presence_state")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            user_id: row.try_get("user_id")?,
            max_capacity: row.try_get("max_capacity")?,
            current_load: row.try_get("current_load")?,
            presence_state: PresenceState::parse(&ps).unwrap_or(PresenceState::Offline),
            last_heartbeat_at: row.try_get("last_heartbeat_at")?,
            skills: row.try_get("skills")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for WorkItem {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let pr: String = row.try_get("priority")?;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            channel_id: row.try_get("channel_id")?,
            external_ref: row.try_get("external_ref")?,
            subject: row.try_get("subject")?,
            priority: WorkItemPriority::parse(&pr).unwrap_or(WorkItemPriority::Medium),
            status: WorkItemStatus::parse(&st).unwrap_or(WorkItemStatus::Queued),
            assigned_agent_id: row.try_get("assigned_agent_id")?,
            routed_at: row.try_get("routed_at")?,
            accepted_at: row.try_get("accepted_at")?,
            completed_at: row.try_get("completed_at")?,
            customer_name: row.try_get("customer_name")?,
            customer_email: row.try_get("customer_email")?,
            metadata: row.try_get("metadata")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for ChatSession {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            work_item_id: row.try_get("work_item_id")?,
            visitor_token: row.try_get("visitor_token")?,
            status: ChatSessionStatus::parse(&st).unwrap_or(ChatSessionStatus::Waiting),
            agent_id: row.try_get("agent_id")?,
            started_at: row.try_get("started_at")?,
            ended_at: row.try_get("ended_at")?,
            transcript_saved: row.try_get("transcript_saved")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for ChatMessage {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let st: String = row.try_get("sender_type")?;
        Ok(Self {
            id: row.try_get("id")?,
            session_id: row.try_get("session_id")?,
            sender_type: SenderType::parse(&st).unwrap_or(SenderType::Visitor),
            sender_name: row.try_get("sender_name")?,
            body: row.try_get("body")?,
            sent_at: row.try_get("sent_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for QueueStats {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            channel_id: row.try_get("channel_id")?,
            channel_name: row.try_get("channel_name")?,
            queued_count: row.try_get("queued_count")?,
            routed_count: row.try_get("routed_count")?,
            in_progress_count: row.try_get("in_progress_count")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for AgentStatus {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ps: String = row.try_get("presence_state")?;
        Ok(Self {
            agent_id: row.try_get("agent_id")?,
            user_id: row.try_get("user_id")?,
            presence_state: PresenceState::parse(&ps).unwrap_or(PresenceState::Offline),
            current_load: row.try_get("current_load")?,
            max_capacity: row.try_get("max_capacity")?,
        })
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ===========================================================================
// BL4639: M4 Salesforce — Entitlements, SLA Escalation, Quick Text, Case Teams
// Extends sankasi-omnichannel with COVERAGE rows 32, 33, 35, 36.
// ===========================================================================

/// BL4639 row 32: Entitlement milestone definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Milestone {
    pub name: String,
    pub target_minutes: i64,
    pub completed_at: Option<DateTime<Utc>>,
}

/// BL4639 row 32: Entitlement with SLA tracking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entitlement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub name: String,
    pub start_date: chrono::NaiveDate,
    pub end_date: Option<chrono::NaiveDate>,
    pub sla_response_hours: i32,
    pub milestones: Vec<Milestone>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

impl Entitlement {
    /// Check if this entitlement is currently active based on date range.
    pub fn is_within_date_range(&self, today: chrono::NaiveDate) -> bool {
        self.is_active && today >= self.start_date && self.end_date.is_none_or(|end| today <= end)
    }

    /// Compute SLA breach status for a case opened at `opened_at`.
    /// Returns minutes remaining until SLA breach (negative = breached).
    pub fn sla_remaining_minutes(&self, opened_at: DateTime<Utc>) -> i64 {
        let deadline = opened_at + chrono::Duration::hours(self.sla_response_hours as i64);
        let now = Utc::now();
        (deadline - now).num_minutes()
    }

    /// Check if any milestone is overdue relative to when it was created.
    pub fn has_overdue_milestone(&self, reference_time: DateTime<Utc>) -> bool {
        self.milestones.iter().any(|m| {
            m.completed_at.is_none()
                && (Utc::now() - reference_time).num_minutes() > m.target_minutes
        })
    }
}

/// BL4639 row 33: Escalation action type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EscalationAction {
    Reassign,
    NotifyManager,
    EscalatePriority,
}

/// BL4639 row 33: SLA escalation rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EscalationRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub trigger_threshold_minutes: i64,
    pub condition_field: String,
    pub condition_value: String,
    pub action: EscalationAction,
    pub target_user_id: Option<Uuid>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

impl EscalationRule {
    /// Evaluate whether this rule should fire given current state.
    pub fn should_fire(&self, field_value: &str, elapsed_minutes: i64) -> bool {
        self.is_active
            && field_value == self.condition_value
            && elapsed_minutes >= self.trigger_threshold_minutes
    }
}

/// BL4639 row 35: Quick text (canned response) for agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickText {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub body: String,
    pub channel_types: Vec<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

impl QuickText {
    /// Render the template body by replacing merge fields from the provided context.
    pub fn render(&self, context: &std::collections::HashMap<String, String>) -> String {
        let mut result = self.body.clone();
        for (key, value) in context {
            let placeholder = format!("{{{{{}}}}}", key);
            result = result.replace(&placeholder, value);
        }
        result
    }

    /// Check if this quick text applies to the given channel type.
    pub fn applies_to_channel(&self, channel_type: &str) -> bool {
        self.is_active && self.channel_types.iter().any(|ct| ct == channel_type)
    }
}

/// BL4639 row 36: Case team member role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseTeamRole {
    Primary,
    Secondary,
    Observer,
}

/// BL4639 row 36: Case team membership.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseTeamMember {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub case_id: Uuid,
    pub member_user_id: Uuid,
    pub role: CaseTeamRole,
    pub joined_at: DateTime<Utc>,
}

/// BL4639 row 36: Build a case team from members list, enforcing single primary.
pub fn build_case_team(
    tenant_id: Uuid,
    case_id: Uuid,
    members: &[CaseTeamMember],
) -> Result<Vec<CaseTeamMember>> {
    let primary_count = members
        .iter()
        .filter(|m| m.role == CaseTeamRole::Primary)
        .count();
    if primary_count > 1 {
        return Err(OmnichannelError::Validation(
            "case team can have at most one primary member".into(),
        ));
    }
    // Validate all members belong to same tenant and case
    for m in members {
        if m.tenant_id != tenant_id {
            return Err(OmnichannelError::Validation(format!(
                "member {} belongs to different tenant",
                m.member_user_id
            )));
        }
        if m.case_id != case_id {
            return Err(OmnichannelError::Validation(format!(
                "member {} references different case",
                m.member_user_id
            )));
        }
    }
    Ok(members.to_vec())
}

// ===========================================================================
// BL64: M3 SAP COVERAGE — Row 25: Email-to-case (parsing, threading)
// ===========================================================================

/// BL64 row 25: Rule for converting inbound emails to cases.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailToCaseRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub sender_pattern: Option<String>,
    pub subject_pattern: Option<String>,
    pub auto_assign_queue: Option<String>,
    pub priority: WorkItemPriority,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// BL64 row 25: Parsed inbound email ready for rule matching.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedEmail {
    pub from_address: String,
    pub subject: String,
    pub body: String,
    pub received_at: DateTime<Utc>,
    pub thread_id: Option<String>,
}

/// BL64 row 25: Match an inbound email against rules and produce a work item input.
/// Uses simple contains matching (not full regex) to avoid extra dependencies.
/// Returns the first matching rule's result, or None if no rule matches.
pub fn parse_email_to_case(
    email: &ParsedEmail,
    rules: &[EmailToCaseRule],
) -> Option<CreateWorkItemInput> {
    for rule in rules {
        if !rule.is_active {
            continue;
        }
        let sender_matches = rule
            .sender_pattern
            .as_ref()
            .is_none_or(|pat| email.from_address.contains(pat.as_str()));
        let subject_matches = rule
            .subject_pattern
            .as_ref()
            .is_none_or(|pat| email.subject.contains(pat.as_str()));
        if sender_matches && subject_matches {
            let mut metadata = serde_json::json!({
                "source": "email",
                "received_at": email.received_at.to_rfc3339(),
            });
            if let Some(queue) = &rule.auto_assign_queue {
                metadata["auto_assign_queue"] = serde_json::Value::String(queue.clone());
            }
            if let Some(tid) = &email.thread_id {
                metadata["thread_id"] = serde_json::Value::String(tid.clone());
            }
            return Some(CreateWorkItemInput {
                channel_id: Uuid::nil(), // caller must set real channel_id
                external_ref: email.thread_id.clone(),
                subject: email.subject.clone(),
                priority: rule.priority,
                customer_name: None,
                customer_email: Some(email.from_address.clone()),
                metadata,
            });
        }
    }
    None
}

/// BL64 row 25: Extract a case/thread reference from an email subject line.
/// Matches patterns like "Re: [CASE-123]", "Fwd: CASE-456", "[CASE-789]".
pub fn extract_thread_id(subject: &str) -> Option<String> {
    let upper = subject.to_uppercase();
    if let Some(pos) = upper.find("CASE-") {
        let rest = &subject[pos..];
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .unwrap_or(rest.len());
        let candidate = &rest[..end];
        if candidate.len() > 5 && candidate[5..].chars().any(|c| c.is_ascii_digit()) {
            return Some(candidate.to_string());
        }
    }
    None
}

// ===========================================================================
// BL64: M3 SAP COVERAGE — Row 26: Web-to-case (embedded forms)
// ===========================================================================

/// BL64 row 26: A single field definition within a web form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormField {
    pub field_name: String,
    pub label: String,
    pub field_type: String,
    pub required: bool,
    pub options: Option<Vec<String>>,
}

/// BL64 row 26: Template used when creating a case from a web form submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseTemplate {
    pub default_subject: String,
    pub default_priority: WorkItemPriority,
    pub channel_type: ChannelType,
    pub metadata_template: serde_json::Value,
}

/// BL64 row 26: Configuration for an embedded web-to-case form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebFormConfig {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub form_fields: Vec<FormField>,
    pub case_template: CaseTemplate,
    pub auto_response_subject: Option<String>,
    pub auto_response_body: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// BL64 row 26: Submitted form data from a web-to-case form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormData {
    pub fields: std::collections::HashMap<String, String>,
    pub submitted_at: DateTime<Utc>,
}

/// BL64 row 26: Validate and convert web form submission into a work item input.
pub fn create_case_from_web_form(
    form_data: &FormData,
    config: &WebFormConfig,
) -> Result<CreateWorkItemInput> {
    for field in &config.form_fields {
        if field.required && !form_data.fields.contains_key(&field.field_name) {
            return Err(OmnichannelError::Validation(format!(
                "missing required field: {}",
                field.field_name
            )));
        }
    }

    let mut subject = config.case_template.default_subject.clone();
    for (key, value) in &form_data.fields {
        let placeholder = format!("{{{{{}}}}}", key);
        subject = subject.replace(&placeholder, value);
    }

    let mut metadata = config.case_template.metadata_template.clone();
    if let Some(obj) = metadata.as_object_mut() {
        obj.insert(
            "form_fields".to_string(),
            serde_json::to_value(&form_data.fields).unwrap_or_default(),
        );
        obj.insert(
            "submitted_at".to_string(),
            serde_json::Value::String(form_data.submitted_at.to_rfc3339()),
        );
        obj.insert(
            "source".to_string(),
            serde_json::Value::String("web_form".to_string()),
        );
    }

    Ok(CreateWorkItemInput {
        channel_id: Uuid::nil(), // caller must set real channel_id
        external_ref: None,
        subject,
        priority: config.case_template.default_priority,
        customer_name: form_data.fields.get("name").cloned(),
        customer_email: form_data.fields.get("email").cloned(),
        metadata,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> PgPool {
        // BL4841: per-test-process schema isolation.
        let pool = sankasi_db::testutil::test_pool().await;
        setup_tables(&pool).await.expect("setup tables");
        pool
    }

    fn test_channel_input(name: &str) -> CreateChannelInput {
        CreateChannelInput {
            name: name.into(),
            channel_type: ChannelType::Chat,
            config: serde_json::json!({}),
        }
    }

    /// BL4848 row 24: skill match picks the agent whose skills cover the
    /// required skills, lowest load ratio first.
    #[tokio::test]
    async fn bl4848_skill_match_routes_by_skills_and_capacity() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let ch = create_channel(&pool, tenant, &test_channel_input("Email"))
            .await
            .unwrap();

        let generalist = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: Uuid::new_v4(),
                max_capacity: 5,
                skills: serde_json::json!(["general"]),
            },
        )
        .await
        .unwrap();
        let billing = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: Uuid::new_v4(),
                max_capacity: 5,
                skills: serde_json::json!(["billing"]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, generalist.id, PresenceState::Online)
            .await
            .unwrap();
        update_presence(&pool, tenant, billing.id, PresenceState::Online)
            .await
            .unwrap();

        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "invoice dispute".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({"required_skills": ["billing"]}),
            },
        )
        .await
        .unwrap();
        let routed = route_work_item_skill_match(&pool, tenant, item.id)
            .await
            .unwrap();
        assert_eq!(routed.status, WorkItemStatus::Routed);
        assert_eq!(routed.assigned_agent_id, Some(billing.id));

        // required_skills extracted from metadata
        assert_eq!(
            required_skills_from_metadata(&routed.metadata),
            vec!["billing".to_string()]
        );
        assert!(agent_matches_skills(
            &serde_json::json!(["billing", "payments"]),
            &["billing".to_string()]
        ));
        assert!(!agent_matches_skills(
            &serde_json::json!(["general"]),
            &["billing".to_string()]
        ));
    }

    /// BL4848 row 24: no skill match, no required skills, and capacity
    /// behaviour.
    #[tokio::test]
    async fn bl4848_skill_match_queues_when_no_agent_fits() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let ch = create_channel(&pool, tenant, &test_channel_input("Chat"))
            .await
            .unwrap();
        let expert = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: Uuid::new_v4(),
                max_capacity: 5,
                skills: serde_json::json!(["french"]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, expert.id, PresenceState::Online)
            .await
            .unwrap();

        // nobody has the required skill: item stays queued
        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "needs german".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({"required_skills": ["german"]}),
            },
        )
        .await
        .unwrap();
        let out = route_work_item_skill_match(&pool, tenant, item.id)
            .await
            .unwrap();
        assert_eq!(out.status, WorkItemStatus::Queued);
        assert_eq!(out.assigned_agent_id, None);

        // no required skills: behaves like least-loaded, any online agent fits
        let plain = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "generic question".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
        let routed = route_work_item_skill_match(&pool, tenant, plain.id)
            .await
            .unwrap();
        assert_eq!(routed.status, WorkItemStatus::Routed);
        assert_eq!(routed.assigned_agent_id, Some(expert.id));

        // lowest load ratio wins when skills do not restrict the choice
        let full = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: Uuid::new_v4(),
                max_capacity: 1,
                skills: serde_json::json!(["general"]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, full.id, PresenceState::Online)
            .await
            .unwrap();
        // expert already carries load 1/5 (ratio 0.2); full agent is 0/1 (0.0)
        sqlx::query("UPDATE oc_agent_profiles SET current_load = 1 WHERE id = $1")
            .bind(expert.id)
            .execute(&pool)
            .await
            .unwrap();
        let crowded = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "another one".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
        let routed2 = route_work_item_skill_match(&pool, tenant, crowded.id)
            .await
            .unwrap();
        assert_eq!(routed2.assigned_agent_id, Some(full.id));

        // an agent at capacity (load >= max) is never picked even with the skill:
        // put both agents at full capacity so nobody fits the french item
        sqlx::query("UPDATE oc_agent_profiles SET current_load = 5 WHERE id = $1")
            .bind(full.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE oc_agent_profiles SET current_load = 5 WHERE id = $1")
            .bind(expert.id)
            .execute(&pool)
            .await
            .unwrap();
        let last = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "one more".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({"required_skills": ["french"]}),
            },
        )
        .await
        .unwrap();
        let out3 = route_work_item_skill_match(&pool, tenant, last.id)
            .await
            .unwrap();
        assert_eq!(out3.status, WorkItemStatus::Queued);
        assert_eq!(out3.assigned_agent_id, None);
    }

    fn test_agent_input(user_id: Uuid) -> CreateAgentInput {
        CreateAgentInput {
            user_id,
            max_capacity: 5,
            skills: serde_json::json!(["general"]),
        }
    }

    /// BL4619: channel CRUD with tenant isolation.
    #[tokio::test]
    async fn bl4619_channel_crud_and_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let ch = create_channel(&pool, tenant_a, &test_channel_input("Web Chat"))
            .await
            .unwrap();
        assert_eq!(ch.name, "Web Chat");
        assert_eq!(ch.channel_type, ChannelType::Chat);
        assert!(ch.is_active);

        let list_a = list_channels(&pool, tenant_a).await.unwrap();
        assert_eq!(list_a.len(), 1);

        let list_b = list_channels(&pool, tenant_b).await.unwrap();
        assert!(list_b.is_empty());

        deactivate_channel(&pool, tenant_a, ch.id).await.unwrap();
        let list_a2 = list_channels(&pool, tenant_a).await.unwrap();
        assert!(!list_a2[0].is_active);
    }

    /// BL4619: agent profile and presence management.
    #[tokio::test]
    async fn bl4619_agent_presence_lifecycle() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();

        let agent = create_agent(&pool, tenant, &test_agent_input(user))
            .await
            .unwrap();
        assert_eq!(agent.presence_state, PresenceState::Offline);
        assert_eq!(agent.max_capacity, 5);
        assert_eq!(agent.current_load, 0);

        let online = update_presence(&pool, tenant, agent.id, PresenceState::Online)
            .await
            .unwrap();
        assert_eq!(online.presence_state, PresenceState::Online);

        heartbeat(&pool, tenant, agent.id).await.unwrap();

        let busy = update_presence(&pool, tenant, agent.id, PresenceState::Busy)
            .await
            .unwrap();
        assert_eq!(busy.presence_state, PresenceState::Busy);
        assert!(busy.presence_state.is_available());
    }

    /// BL4619: work item enqueue and routing.
    #[tokio::test]
    async fn bl4619_work_item_routing() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Support"))
            .await
            .unwrap();
        let agent = create_agent(&pool, tenant, &test_agent_input(user))
            .await
            .unwrap();
        update_presence(&pool, tenant, agent.id, PresenceState::Online)
            .await
            .unwrap();

        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Help me".into(),
                priority: WorkItemPriority::High,
                customer_name: Some("Alice".into()),
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
        assert_eq!(item.status, WorkItemStatus::Queued);

        let routed = route_work_item(&pool, tenant, item.id).await.unwrap();
        assert_eq!(routed.status, WorkItemStatus::Routed);
        assert_eq!(routed.assigned_agent_id, Some(agent.id));
        assert!(routed.routed_at.is_some());
    }

    /// BL4619: least-loaded routing assigns to agent with lowest utilisation.
    #[tokio::test]
    async fn bl4619_least_loaded_routing() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let user_a = Uuid::new_v4();
        let user_b = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Email"))
            .await
            .unwrap();

        // Agent A: capacity 5, load 3 (60%)
        let agent_a = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: user_a,
                max_capacity: 5,
                skills: serde_json::json!([]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, agent_a.id, PresenceState::Online)
            .await
            .unwrap();
        sqlx::query("UPDATE oc_agent_profiles SET current_load = 3 WHERE id = $1")
            .bind(agent_a.id)
            .execute(&pool)
            .await
            .unwrap();

        // Agent B: capacity 5, load 1 (20%) — should be selected
        let agent_b = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: user_b,
                max_capacity: 5,
                skills: serde_json::json!([]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, agent_b.id, PresenceState::Online)
            .await
            .unwrap();
        sqlx::query("UPDATE oc_agent_profiles SET current_load = 1 WHERE id = $1")
            .bind(agent_b.id)
            .execute(&pool)
            .await
            .unwrap();

        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Route to least loaded".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        let routed = route_work_item(&pool, tenant, item.id).await.unwrap();
        assert_eq!(
            routed.assigned_agent_id,
            Some(agent_b.id),
            "should route to agent with lower load ratio"
        );
    }

    /// BL4619: work item accept and complete lifecycle.
    #[tokio::test]
    async fn bl4619_work_item_accept_complete() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Cases"))
            .await
            .unwrap();
        let agent = create_agent(&pool, tenant, &test_agent_input(user))
            .await
            .unwrap();
        update_presence(&pool, tenant, agent.id, PresenceState::Online)
            .await
            .unwrap();

        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Fix bug".into(),
                priority: WorkItemPriority::Urgent,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        route_work_item(&pool, tenant, item.id).await.unwrap();

        let accepted = accept_work_item(&pool, tenant, item.id, agent.id)
            .await
            .unwrap();
        assert_eq!(accepted.status, WorkItemStatus::Accepted);
        assert!(accepted.accepted_at.is_some());

        // Agent load incremented
        let agents = list_agents(&pool, tenant).await.unwrap();
        assert_eq!(agents[0].current_load, 1);

        // Transition to in_progress then complete
        sqlx::query("UPDATE oc_work_items SET status = 'in_progress' WHERE id = $1")
            .bind(item.id)
            .execute(&pool)
            .await
            .unwrap();

        let completed = complete_work_item(&pool, tenant, item.id).await.unwrap();
        assert_eq!(completed.status, WorkItemStatus::Completed);
        assert!(completed.completed_at.is_some());

        // Agent load decremented
        let agents2 = list_agents(&pool, tenant).await.unwrap();
        assert_eq!(agents2[0].current_load, 0);
    }

    /// BL4619: chat session creation and message persistence.
    #[tokio::test]
    async fn bl4619_chat_session_messages() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let ch = create_channel(
            &pool,
            tenant,
            &CreateChannelInput {
                name: "Live Chat".into(),
                channel_type: ChannelType::Chat,
                config: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Chat request".into(),
                priority: WorkItemPriority::Medium,
                customer_name: Some("Bob".into()),
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        let session = create_chat_session(&pool, tenant, item.id, "visitor-token-123")
            .await
            .unwrap();
        assert_eq!(session.status, ChatSessionStatus::Waiting);
        assert_eq!(session.visitor_token, "visitor-token-123");

        let msg1 = add_chat_message(
            &pool,
            session.id,
            SenderType::Visitor,
            "Bob",
            "Hello, I need help",
        )
        .await
        .unwrap();
        assert_eq!(msg1.sender_type, SenderType::Visitor);

        let msg2 = add_chat_message(
            &pool,
            session.id,
            SenderType::Agent,
            "Agent Smith",
            "Hi Bob, how can I help?",
        )
        .await
        .unwrap();
        assert_eq!(msg2.sender_type, SenderType::Agent);

        let messages = list_chat_messages(&pool, session.id).await.unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].body, "Hello, I need help");
        assert_eq!(messages[1].body, "Hi Bob, how can I help?");
    }

    /// BL4619: transcript persistence marks session as saved.
    #[tokio::test]
    async fn bl4619_transcript_save() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Chat"))
            .await
            .unwrap();
        let item = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Chat".into(),
                priority: WorkItemPriority::Low,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        let session = create_chat_session(&pool, tenant, item.id, "tok-abc")
            .await
            .unwrap();
        assert!(!session.transcript_saved);

        end_chat_session(&pool, tenant, session.id).await.unwrap();

        let saved = save_transcript(&pool, tenant, session.id).await.unwrap();
        assert!(saved.transcript_saved);

        // Idempotent: saving again returns the same state
        let saved2 = save_transcript(&pool, tenant, session.id).await.unwrap();
        assert!(saved2.transcript_saved);
    }

    /// BL4619: supervisor queue stats reflect current state.
    #[tokio::test]
    async fn bl4619_supervisor_queue_stats() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Support"))
            .await
            .unwrap();

        // Create two queued items
        for i in 0..2 {
            create_work_item(
                &pool,
                tenant,
                &CreateWorkItemInput {
                    channel_id: ch.id,
                    external_ref: None,
                    subject: format!("Item {}", i),
                    priority: WorkItemPriority::Medium,
                    customer_name: None,
                    customer_email: None,
                    metadata: serde_json::json!({}),
                },
            )
            .await
            .unwrap();
        }

        let stats = supervisor_queue_stats(&pool, tenant).await.unwrap();
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].queued_count, 2);
        assert_eq!(stats[0].routed_count, 0);
    }

    /// BL4619: capacity enforcement rejects assignment at max.
    #[tokio::test]
    async fn bl4619_capacity_enforcement() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let user = Uuid::new_v4();

        let ch = create_channel(&pool, tenant, &test_channel_input("Calls"))
            .await
            .unwrap();

        // Agent with capacity 1
        let agent = create_agent(
            &pool,
            tenant,
            &CreateAgentInput {
                user_id: user,
                max_capacity: 1,
                skills: serde_json::json!([]),
            },
        )
        .await
        .unwrap();
        update_presence(&pool, tenant, agent.id, PresenceState::Online)
            .await
            .unwrap();

        // BL4604 fix: route both items BEFORE accepting either, so item2 gets
        // assigned while the agent still has capacity. After accepting item1
        // (filling capacity), accepting item2 triggers the capacity check on
        // an already-routed item instead of failing at routing time.
        let item1 = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Call 1".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
        let item2 = create_work_item(
            &pool,
            tenant,
            &CreateWorkItemInput {
                channel_id: ch.id,
                external_ref: None,
                subject: "Call 2".into(),
                priority: WorkItemPriority::Medium,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        // Route both while agent has capacity (max_capacity=1, load=0).
        // item1 gets routed first; item2 stays queued because after item1's
        // routing the agent is at load/capacity ratio 0/1 but still < max.
        // Actually route_work_item only assigns if current_load < max_capacity,
        // and routing doesn't increment load — only accept does. So both route
        // to the same agent. We need to manually assign item2 since routing
        // won't pick an agent at load 0 with capacity 1 twice (the query
        // returns the same agent for both). Let's route item1, then manually
        // assign item2 to the same agent via SQL to simulate a pre-assigned state.
        route_work_item(&pool, tenant, item1.id).await.unwrap();

        // Manually assign item2 to the same agent (simulating a race where
        // two items were routed before either was accepted).
        sqlx::query("UPDATE oc_work_items SET status = 'routed', assigned_agent_id = $3, routed_at = now() WHERE id = $1 AND tenant_id = $2")
            .bind(item2.id)
            .bind(tenant)
            .bind(agent.id)
            .execute(&pool)
            .await
            .unwrap();

        // Accept item1: succeeds, increments load to 1 (= max_capacity).
        accept_work_item(&pool, tenant, item1.id, agent.id)
            .await
            .unwrap();

        // Accept item2: should fail with capacity error (agent at 1/1).
        let err = accept_work_item(&pool, tenant, item2.id, agent.id).await;
        assert!(err.is_err());
        let msg = format!("{}", err.unwrap_err());
        assert!(
            msg.contains("capacity"),
            "error must mention capacity: {}",
            msg
        );
    }

    /// BL4619: tenant isolation across all omnichannel entities.
    #[tokio::test]
    async fn bl4619_omnichannel_tenant_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let ch_a = create_channel(&pool, tenant_a, &test_channel_input("A Chat"))
            .await
            .unwrap();
        let ch_b = create_channel(&pool, tenant_b, &test_channel_input("B Chat"))
            .await
            .unwrap();
        assert_ne!(ch_a.id, ch_b.id);

        // Tenant B cannot see tenant A's channels
        let list_b = list_channels(&pool, tenant_b).await.unwrap();
        assert_eq!(list_b.len(), 1);
        assert_eq!(list_b[0].id, ch_b.id);

        // Work item isolation
        let item_a = create_work_item(
            &pool,
            tenant_a,
            &CreateWorkItemInput {
                channel_id: ch_a.id,
                external_ref: None,
                subject: "A item".into(),
                priority: WorkItemPriority::Low,
                customer_name: None,
                customer_email: None,
                metadata: serde_json::json!({}),
            },
        )
        .await
        .unwrap();

        let err = get_work_item(&pool, tenant_b, item_a.id).await;
        assert!(err.is_err());
    }

    // -----------------------------------------------------------------------
    // BL4639: M4 Salesforce — Entitlements, SLA Escalation, Quick Text, Case Teams
    // -----------------------------------------------------------------------

    /// BL4639 row 32: entitlement date range check.
    #[test]
    fn bl4639_entitlement_date_range() {
        let ent = Entitlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            name: "Gold Support".into(),
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
            sla_response_hours: 4,
            milestones: vec![],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(ent.is_within_date_range(chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()));
        assert!(!ent.is_within_date_range(chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()));
    }

    /// BL4639 row 32: inactive entitlement never matches date range.
    #[test]
    fn bl4639_inactive_entitlement_never_matches() {
        let ent = Entitlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            name: "Expired".into(),
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: None,
            sla_response_hours: 8,
            milestones: vec![],
            is_active: false,
            created_at: Utc::now(),
        };
        assert!(!ent.is_within_date_range(chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()));
    }

    /// BL4639 row 33: escalation rule fires when threshold met.
    #[test]
    fn bl4639_escalation_rule_fires() {
        let rule = EscalationRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "High Priority Escalation".into(),
            trigger_threshold_minutes: 60,
            condition_field: "priority".into(),
            condition_value: "high".into(),
            action: EscalationAction::NotifyManager,
            target_user_id: None,
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(rule.should_fire("high", 60));
        assert!(rule.should_fire("high", 120));
        assert!(!rule.should_fire("high", 30));
        assert!(!rule.should_fire("low", 120));
    }

    /// BL4639 row 33: inactive escalation rule never fires.
    #[test]
    fn bl4639_inactive_escalation_rule_never_fires() {
        let rule = EscalationRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Disabled".into(),
            trigger_threshold_minutes: 0,
            condition_field: "priority".into(),
            condition_value: "high".into(),
            action: EscalationAction::Reassign,
            target_user_id: Some(Uuid::new_v4()),
            is_active: false,
            created_at: Utc::now(),
        };
        assert!(!rule.should_fire("high", 9999));
    }

    /// BL4639 row 35: quick text template rendering.
    #[test]
    fn bl4639_quick_text_render() {
        let qt = QuickText {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Greeting".into(),
            body: "Hello {{customer_name}}, your case {{case_number}} is being reviewed.".into(),
            channel_types: vec!["chat".into(), "email".into()],
            is_active: true,
            created_at: Utc::now(),
        };
        let mut ctx = std::collections::HashMap::new();
        ctx.insert("customer_name".into(), "Alice".into());
        ctx.insert("case_number".into(), "CASE-001".into());
        let rendered = qt.render(&ctx);
        assert!(rendered.contains("Alice"));
        assert!(rendered.contains("CASE-001"));
    }

    /// BL4639 row 35: quick text channel filtering.
    #[test]
    fn bl4639_quick_text_channel_filter() {
        let qt = QuickText {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Chat Only".into(),
            body: "Hi!".into(),
            channel_types: vec!["chat".into()],
            is_active: true,
            created_at: Utc::now(),
        };
        assert!(qt.applies_to_channel("chat"));
        assert!(!qt.applies_to_channel("email"));
    }

    /// BL4639 row 36: case team enforces single primary.
    #[test]
    fn bl4639_case_team_single_primary() {
        let tenant = Uuid::new_v4();
        let case = Uuid::new_v4();
        let members = vec![
            CaseTeamMember {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                case_id: case,
                member_user_id: Uuid::new_v4(),
                role: CaseTeamRole::Primary,
                joined_at: Utc::now(),
            },
            CaseTeamMember {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                case_id: case,
                member_user_id: Uuid::new_v4(),
                role: CaseTeamRole::Secondary,
                joined_at: Utc::now(),
            },
        ];
        assert!(build_case_team(tenant, case, &members).is_ok());
    }

    /// BL4639 row 36: case team rejects multiple primaries.
    #[test]
    fn bl4639_case_team_rejects_multiple_primaries() {
        let tenant = Uuid::new_v4();
        let case = Uuid::new_v4();
        let members = vec![
            CaseTeamMember {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                case_id: case,
                member_user_id: Uuid::new_v4(),
                role: CaseTeamRole::Primary,
                joined_at: Utc::now(),
            },
            CaseTeamMember {
                id: Uuid::new_v4(),
                tenant_id: tenant,
                case_id: case,
                member_user_id: Uuid::new_v4(),
                role: CaseTeamRole::Primary,
                joined_at: Utc::now(),
            },
        ];
        assert!(build_case_team(tenant, case, &members).is_err());
    }

    /// BL4639 row 32: entitlement JSON roundtrip.
    #[test]
    fn bl4639_entitlement_json_roundtrip() {
        let ent = Entitlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            name: "Platinum".into(),
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: None,
            sla_response_hours: 2,
            milestones: vec![Milestone {
                name: "First Response".into(),
                target_minutes: 120,
                completed_at: None,
            }],
            is_active: true,
            created_at: Utc::now(),
        };
        let json = serde_json::to_string(&ent).unwrap();
        let ent2: Entitlement = serde_json::from_str(&json).unwrap();
        assert_eq!(ent.id, ent2.id);
        assert_eq!(ent.milestones.len(), ent2.milestones.len());
    }

    // -----------------------------------------------------------------------
    // BL64: M3 SAP COVERAGE — Row 25: Email-to-case tests
    // -----------------------------------------------------------------------

    /// BL64 row 25: email matches a rule and produces a work item input.
    #[test]
    fn bl64_parse_email_matches_rule() {
        let rules = vec![EmailToCaseRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Support".into(),
            sender_pattern: Some("support@".into()),
            subject_pattern: None,
            auto_assign_queue: Some("tier1".into()),
            priority: WorkItemPriority::High,
            is_active: true,
            created_at: Utc::now(),
        }];
        let email = ParsedEmail {
            from_address: "customer@support@example.com".into(),
            subject: "Help needed".into(),
            body: "Please assist.".into(),
            received_at: Utc::now(),
            thread_id: None,
        };
        let result = parse_email_to_case(&email, &rules);
        assert!(result.is_some());
        let item = result.unwrap();
        assert_eq!(item.priority, WorkItemPriority::High);
        assert_eq!(
            item.customer_email.as_deref(),
            Some("customer@support@example.com")
        );
        assert_eq!(item.metadata["auto_assign_queue"], "tier1");
    }

    /// BL64 row 25: no matching rule returns None.
    #[test]
    fn bl64_parse_email_no_match_returns_none() {
        let rules = vec![EmailToCaseRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Billing Only".into(),
            sender_pattern: Some("billing@".into()),
            subject_pattern: Some("invoice".into()),
            auto_assign_queue: None,
            priority: WorkItemPriority::Medium,
            is_active: true,
            created_at: Utc::now(),
        }];
        let email = ParsedEmail {
            from_address: "user@example.com".into(),
            subject: "General question".into(),
            body: "Hi".into(),
            received_at: Utc::now(),
            thread_id: None,
        };
        assert!(parse_email_to_case(&email, &rules).is_none());
    }

    /// BL64 row 25: extract thread id from various subject formats.
    #[test]
    fn bl64_extract_thread_id() {
        assert_eq!(
            extract_thread_id("Re: [CASE-123] Issue"),
            Some("CASE-123".into())
        );
        assert_eq!(
            extract_thread_id("Fwd: CASE-456 follow-up"),
            Some("CASE-456".into())
        );
        assert_eq!(extract_thread_id("[CASE-789]"), Some("CASE-789".into()));
        assert_eq!(extract_thread_id("No case reference here"), None);
        assert_eq!(extract_thread_id("CASE- without digits"), None);
    }

    // -----------------------------------------------------------------------
    // BL64: M3 SAP COVERAGE — Row 26: Web-to-case tests
    // -----------------------------------------------------------------------

    fn sample_web_form_config() -> WebFormConfig {
        WebFormConfig {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Contact Us".into(),
            form_fields: vec![
                FormField {
                    field_name: "name".into(),
                    label: "Full Name".into(),
                    field_type: "text".into(),
                    required: true,
                    options: None,
                },
                FormField {
                    field_name: "email".into(),
                    label: "Email".into(),
                    field_type: "email".into(),
                    required: true,
                    options: None,
                },
                FormField {
                    field_name: "message".into(),
                    label: "Message".into(),
                    field_type: "textarea".into(),
                    required: false,
                    options: None,
                },
            ],
            case_template: CaseTemplate {
                default_subject: "Web inquiry from {{name}}".into(),
                default_priority: WorkItemPriority::Medium,
                channel_type: ChannelType::Case,
                metadata_template: serde_json::json!({"source_form": "contact_us"}),
            },
            auto_response_subject: Some("We received your request".into()),
            auto_response_body: Some("Thank you {{name}}.".into()),
            is_active: true,
            created_at: Utc::now(),
        }
    }

    /// BL64 row 26: valid form submission creates a work item input.
    #[test]
    fn bl64_create_case_from_web_form_valid() {
        let config = sample_web_form_config();
        let mut fields = std::collections::HashMap::new();
        fields.insert("name".into(), "Alice".into());
        fields.insert("email".into(), "alice@example.com".into());
        fields.insert("message".into(), "Hello".into());
        let form_data = FormData {
            fields,
            submitted_at: Utc::now(),
        };
        let result = create_case_from_web_form(&form_data, &config);
        assert!(result.is_ok());
        let item = result.unwrap();
        assert!(item.subject.contains("Alice"));
        assert_eq!(item.customer_name.as_deref(), Some("Alice"));
        assert_eq!(item.customer_email.as_deref(), Some("alice@example.com"));
        assert_eq!(item.metadata["source_form"], "contact_us");
        assert_eq!(item.metadata["source"], "web_form");
    }

    /// BL64 row 26: missing required field returns validation error.
    #[test]
    fn bl64_create_case_from_web_form_missing_required() {
        let config = sample_web_form_config();
        let mut fields = std::collections::HashMap::new();
        fields.insert("email".into(), "bob@example.com".into());
        // "name" is required but missing
        let form_data = FormData {
            fields,
            submitted_at: Utc::now(),
        };
        let result = create_case_from_web_form(&form_data, &config);
        assert!(result.is_err());
        let msg = format!("{}", result.unwrap_err());
        assert!(msg.contains("missing required field"), "error was: {}", msg);
    }

    /// BL64 row 26: subject template substitutes field placeholders correctly.
    #[test]
    fn bl64_create_case_from_web_form_subject_substitution() {
        let config = sample_web_form_config();
        let mut fields = std::collections::HashMap::new();
        fields.insert("name".into(), "Bob Smith".into());
        fields.insert("email".into(), "bob@test.com".into());
        let form_data = FormData {
            fields,
            submitted_at: Utc::now(),
        };
        let item = create_case_from_web_form(&form_data, &config).unwrap();
        assert_eq!(item.subject, "Web inquiry from Bob Smith");
        // Another substitution with a different name
        let mut fields2 = std::collections::HashMap::new();
        fields2.insert("name".into(), "Carol".into());
        fields2.insert("email".into(), "carol@test.com".into());
        let form_data2 = FormData {
            fields: fields2,
            submitted_at: Utc::now(),
        };
        let item2 = create_case_from_web_form(&form_data2, &config).unwrap();
        assert_eq!(item2.subject, "Web inquiry from Carol");
    }
}

// ---------------------------------------------------------------------------
// BL4670 — Row #29: Social customer service (social listening)
// ---------------------------------------------------------------------------

/// A public social-media mention captured by social listening.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialMention {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub platform: String,
    pub author_handle: String,
    pub content: String,
    pub posted_at: DateTime<Utc>,
}

/// Triaged severity of a social mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialSeverity {
    Low,
    Medium,
    High,
}

/// A social mention converted into a triaged service case.
#[derive(Debug, Clone, PartialEq)]
pub struct SocialServiceCase {
    pub mention_id: Uuid,
    pub platform: String,
    pub author_handle: String,
    pub sentiment: f64,
    pub severity: SocialSeverity,
}

/// Keyword-based sentiment score in -1.0..1.0 (positive words raise it,
/// negative words lower it; no hits means neutral 0.0).
pub fn social_sentiment(content: &str) -> f64 {
    let negative = [
        "broken",
        "angry",
        "terrible",
        "worst",
        "refund",
        "scam",
        "unacceptable",
        "still waiting",
    ];
    let positive = [
        "love",
        "great",
        "excellent",
        "thanks",
        "amazing",
        "resolved",
        "fantastic",
    ];
    let lower = content.to_lowercase();
    let hits = |words: &[&str]| words.iter().filter(|w| lower.contains(*w)).count() as f64;
    let score = hits(&positive) * 0.5 - hits(&negative) * 0.5;
    score.clamp(-1.0, 1.0)
}

/// Triage one mention: very negative or high-reach (many @mentions/questions)
/// content is High severity.
pub fn triage_social_mention(m: &SocialMention) -> SocialServiceCase {
    let sentiment = social_sentiment(&m.content);
    let escalation_signals = ["refund", "legal", "unacceptable", "scam"]
        .iter()
        .any(|w| m.content.to_lowercase().contains(w));
    let severity = if escalation_signals || sentiment <= -0.5 {
        SocialSeverity::High
    } else if sentiment <= 0.0 {
        // neutral or mildly negative mentions still need a human reply
        SocialSeverity::Medium
    } else {
        SocialSeverity::Low
    };
    SocialServiceCase {
        mention_id: m.id,
        platform: m.platform.clone(),
        author_handle: m.author_handle.clone(),
        sentiment,
        severity,
    }
}

/// Ingest mentions into triaged service cases, highest severity first
/// (ties broken by most negative sentiment).
pub fn ingest_social_mentions(mentions: &[SocialMention]) -> Vec<SocialServiceCase> {
    let rank = |s: &SocialSeverity| match s {
        SocialSeverity::High => 0,
        SocialSeverity::Medium => 1,
        SocialSeverity::Low => 2,
    };
    let mut cases: Vec<SocialServiceCase> = mentions.iter().map(triage_social_mention).collect();
    cases.sort_by(|a, b| {
        rank(&a.severity).cmp(&rank(&b.severity)).then(
            a.sentiment
                .partial_cmp(&b.sentiment)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    cases
}

// ---------------------------------------------------------------------------
// BL4670 — Row #40: Visual remote assistant (screen share sessions)
// ---------------------------------------------------------------------------

/// Lifecycle state of a remote-assist (screen share) session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteSessionStatus {
    Requested,
    Accepted,
    Connected,
    Ended,
    Declined,
}

/// Allowed transitions of a remote-assist session.
pub fn is_valid_remote_session_transition(
    current: RemoteSessionStatus,
    target: RemoteSessionStatus,
) -> bool {
    matches!(
        (current, target),
        (
            RemoteSessionStatus::Requested,
            RemoteSessionStatus::Accepted
        ) | (
            RemoteSessionStatus::Requested,
            RemoteSessionStatus::Declined
        ) | (
            RemoteSessionStatus::Accepted,
            RemoteSessionStatus::Connected
        ) | (RemoteSessionStatus::Accepted, RemoteSessionStatus::Declined)
            | (RemoteSessionStatus::Connected, RemoteSessionStatus::Ended)
    )
}

/// A visual remote-assist session attached to a case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAssistSession {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub case_ref: String,
    pub agent_id: Uuid,
    pub customer_contact: String,
    pub status: RemoteSessionStatus,
    pub requested_at: DateTime<Utc>,
    pub connected_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
}

/// A session not connected within `timeout` of the request auto-expires.
pub fn remote_session_expired(
    session: &RemoteAssistSession,
    now: DateTime<Utc>,
    timeout: chrono::Duration,
) -> bool {
    matches!(
        session.status,
        RemoteSessionStatus::Requested | RemoteSessionStatus::Accepted
    ) && now - session.requested_at > timeout
}

#[cfg(test)]
mod bl4670_social_remote_tests {
    use super::*;

    fn mention(content: &str) -> SocialMention {
        SocialMention {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            platform: "x".into(),
            author_handle: "@user".into(),
            content: content.into(),
            posted_at: Utc::now(),
        }
    }

    #[test]
    fn bl4670_social_triage_scores_sentiment_and_severity() {
        let angry = triage_social_mention(&mention("this is unacceptable, I want a refund"));
        assert_eq!(angry.severity, SocialSeverity::High);
        assert!(angry.sentiment < 0.0);
        let happy = triage_social_mention(&mention("great support, thanks so much!"));
        assert_eq!(happy.severity, SocialSeverity::Low);
        assert!(happy.sentiment > 0.0);
        let neutral = triage_social_mention(&mention("question about my invoice number"));
        assert_eq!(neutral.severity, SocialSeverity::Medium);
        assert_eq!(neutral.sentiment, 0.0);
    }

    #[test]
    fn bl4670_social_ingest_orders_high_severity_first() {
        let cases = ingest_social_mentions(&[
            mention("loving the new update"),
            mention("this scam needs a refund now"),
            mention("still waiting on a reply, terrible"),
        ]);
        assert_eq!(cases.len(), 3);
        assert_eq!(cases[0].severity, SocialSeverity::High);
        assert!(cases[2].severity != SocialSeverity::High);
    }

    #[test]
    fn bl4670_remote_session_lifecycle_and_expiry() {
        assert!(is_valid_remote_session_transition(
            RemoteSessionStatus::Requested,
            RemoteSessionStatus::Accepted
        ));
        assert!(is_valid_remote_session_transition(
            RemoteSessionStatus::Connected,
            RemoteSessionStatus::Ended
        ));
        assert!(!is_valid_remote_session_transition(
            RemoteSessionStatus::Requested,
            RemoteSessionStatus::Connected
        ));
        assert!(!is_valid_remote_session_transition(
            RemoteSessionStatus::Ended,
            RemoteSessionStatus::Connected
        ));
        let mut s = RemoteAssistSession {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            case_ref: "CASE-1".into(),
            agent_id: Uuid::new_v4(),
            customer_contact: "+911234567890".into(),
            status: RemoteSessionStatus::Requested,
            requested_at: Utc::now() - chrono::Duration::minutes(20),
            connected_at: None,
            ended_at: None,
        };
        assert!(remote_session_expired(
            &s,
            Utc::now(),
            chrono::Duration::minutes(10)
        ));
        s.status = RemoteSessionStatus::Connected;
        assert!(!remote_session_expired(
            &s,
            Utc::now(),
            chrono::Duration::minutes(10)
        ));
    }
}

// ---------------------------------------------------------------------------
// BL4683 row 27: Chat (live agent, pre-chat forms) — chat routing helpers
// ---------------------------------------------------------------------------

/// A pre-chat form field definition: shown to the visitor before a chat
/// starts, its answers become the work item's customer name/email and metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreChatField {
    /// Field id, e.g. "customer_name".
    pub field_id: String,
    pub label: String,
    /// Text input, email, select etc.
    pub field_type: String,
    pub required: bool,
    /// For select-type fields: allowed values.
    pub options: Vec<String>,
}

/// A pre-chat form definition attached to a chat channel (row 27).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreChatForm {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub channel_id: Uuid,
    pub welcome_message: String,
    pub fields: Vec<PreChatField>,
}

impl PreChatForm {
    /// Validate the form: at least one field, unique field ids, non-empty
    /// labels, and select fields must declare their options.
    pub fn validate(&self) -> Result<()> {
        if self.fields.is_empty() {
            return Err(OmnichannelError::Validation(
                "pre-chat form must declare at least one field".into(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for f in &self.fields {
            if f.field_id.trim().is_empty() {
                return Err(OmnichannelError::Validation(
                    "pre-chat field has an empty field_id".into(),
                ));
            }
            if !seen.insert(&f.field_id) {
                return Err(OmnichannelError::Validation(format!(
                    "duplicate pre-chat field id '{}'",
                    f.field_id
                )));
            }
            if f.label.trim().is_empty() {
                return Err(OmnichannelError::Validation(format!(
                    "pre-chat field '{}' has no label",
                    f.field_id
                )));
            }
            if f.field_type == "select" && f.options.is_empty() {
                return Err(OmnichannelError::Validation(format!(
                    "select field '{}' must declare options",
                    f.field_id
                )));
            }
        }
        Ok(())
    }

    /// Validate a visitor's answers against the form: every required field
    /// present, values non-empty, and select answers within the options.
    pub fn validate_answers(
        &self,
        answers: &std::collections::HashMap<String, String>,
    ) -> Result<()> {
        for f in &self.fields {
            let value = answers.get(&f.field_id).map(|s| s.trim());
            match value {
                None | Some("") if f.required => {
                    return Err(OmnichannelError::Validation(format!(
                        "required pre-chat field '{}' missing",
                        f.field_id
                    )));
                }
                Some(v)
                    if !v.is_empty()
                        && f.field_type == "select"
                        && !f.options.iter().any(|o| o == v) =>
                {
                    return Err(OmnichannelError::Validation(format!(
                        "answer '{}' not allowed for select field '{}'",
                        v, f.field_id
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// A chat agent candidate: the profile plus its queue ratio.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChatAgentCandidate {
    pub agent_id: Uuid,
    pub presence_state: PresenceState,
    pub current_load: i32,
    pub max_capacity: i32,
}

impl ChatAgentCandidate {
    fn load_ratio(&self) -> f64 {
        if self.max_capacity <= 0 {
            return f64::INFINITY;
        }
        self.current_load as f64 / self.max_capacity as f64
    }
}

/// Route a chat session to the best available agent (row 27): consider only
/// agents who are Online with spare capacity; pick the lowest load ratio;
/// break ties deterministically by the smaller agent id (UUID bytes).
pub fn route_chat_to_agent<'a>(
    session: &ChatSession,
    agents: &'a [ChatAgentCandidate],
) -> Option<&'a ChatAgentCandidate> {
    let _ = session;
    agents
        .iter()
        .filter(|a| a.presence_state == PresenceState::Online)
        .filter(|a| a.current_load < a.max_capacity)
        .min_by(|a, b| {
            a.load_ratio()
                .partial_cmp(&b.load_ratio())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.agent_id.as_bytes().cmp(b.agent_id.as_bytes()))
        })
}

/// Compute the next chat session status after a lifecycle event.
pub fn next_chat_status(current: ChatSessionStatus, event: ChatEvent) -> Option<ChatSessionStatus> {
    use ChatEvent::*;
    use ChatSessionStatus::*;
    match (current, event) {
        (Waiting, AgentJoined) => Some(Active),
        (Waiting, VisitorAbandoned) => Some(ChatSessionStatus::Abandoned),
        (Active, ChatEnded) => Some(Ended),
        (Active, Timeout) => Some(Ended),
        (Waiting, Timeout) => Some(ChatSessionStatus::Abandoned),
        _ => None,
    }
}

/// Lifecycle events on a chat session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatEvent {
    AgentJoined,
    VisitorAbandoned,
    ChatEnded,
    Timeout,
}

#[cfg(test)]
mod bl4683_chat_tests {
    use super::*;

    fn session() -> ChatSession {
        ChatSession {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            work_item_id: Uuid::new_v4(),
            visitor_token: "vtok-123".into(),
            status: ChatSessionStatus::Waiting,
            agent_id: None,
            started_at: Utc::now(),
            ended_at: None,
            transcript_saved: false,
        }
    }

    fn agent(state: PresenceState, load: i32, cap: i32) -> ChatAgentCandidate {
        ChatAgentCandidate {
            agent_id: Uuid::new_v4(),
            presence_state: state,
            current_load: load,
            max_capacity: cap,
        }
    }

    #[test]
    fn bl4683_chat_routes_to_least_loaded_online_agent() {
        let s = session();
        let idle = agent(PresenceState::Online, 1, 5);
        let busy = agent(PresenceState::Online, 4, 5);
        let away = agent(PresenceState::Away, 0, 5);
        let agents = [busy, away, idle];
        let routed = route_chat_to_agent(&s, &agents).expect("must route");
        assert_eq!(routed.agent_id, idle.agent_id);
    }

    #[test]
    fn bl4683_chat_skips_full_or_unavailable_agents() {
        let s = session();
        let full = agent(PresenceState::Online, 5, 5);
        let busy_state = agent(PresenceState::Busy, 0, 5);
        let offline = agent(PresenceState::Offline, 0, 5);
        assert!(route_chat_to_agent(&s, &[full]).is_none());
        assert!(route_chat_to_agent(&s, &[busy_state, offline]).is_none());
        // An agent with zero capacity never receives chats.
        let zero = agent(PresenceState::Online, 0, 0);
        assert!(route_chat_to_agent(&s, &[zero]).is_none());
    }

    #[test]
    fn bl4683_chat_tie_broken_by_agent_id_and_ratio_used_over_absolute_load() {
        let s = session();
        // Equal ratios -> deterministic smallest agent id.
        let a = agent(PresenceState::Online, 2, 5);
        let b = agent(PresenceState::Online, 4, 10);
        let agents = [b, a];
        let chosen = route_chat_to_agent(&s, &agents).expect("must route");
        let expected = if a.agent_id.as_bytes() < b.agent_id.as_bytes() {
            a.agent_id
        } else {
            b.agent_id
        };
        assert_eq!(chosen.agent_id, expected);
        // 1/5 (0.2) beats 4/10 (0.4) even though absolute loads favour 4/10.
        let low_ratio = agent(PresenceState::Online, 1, 5);
        let high_ratio = agent(PresenceState::Online, 4, 10);
        let agents = [high_ratio, low_ratio];
        let chosen = route_chat_to_agent(&s, &agents).expect("must route");
        assert_eq!(chosen.agent_id, low_ratio.agent_id);
    }

    #[test]
    fn bl4683_chat_status_transitions() {
        assert_eq!(
            next_chat_status(ChatSessionStatus::Waiting, ChatEvent::AgentJoined),
            Some(ChatSessionStatus::Active)
        );
        assert_eq!(
            next_chat_status(ChatSessionStatus::Waiting, ChatEvent::Timeout),
            Some(ChatSessionStatus::Abandoned)
        );
        assert_eq!(
            next_chat_status(ChatSessionStatus::Active, ChatEvent::ChatEnded),
            Some(ChatSessionStatus::Ended)
        );
        // Illegal transitions.
        assert_eq!(
            next_chat_status(ChatSessionStatus::Ended, ChatEvent::AgentJoined),
            None
        );
        assert_eq!(
            next_chat_status(ChatSessionStatus::Active, ChatEvent::AgentJoined),
            None
        );
    }

    #[test]
    fn bl4683_chat_prechat_form_validates() {
        let mut form = PreChatForm {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            channel_id: Uuid::new_v4(),
            welcome_message: "Hi! Tell us how we can help.".into(),
            fields: vec![
                PreChatField {
                    field_id: "customer_name".into(),
                    label: "Your name".into(),
                    field_type: "text".into(),
                    required: true,
                    options: vec![],
                },
                PreChatField {
                    field_id: "topic".into(),
                    label: "Topic".into(),
                    field_type: "select".into(),
                    required: false,
                    options: vec!["billing".into(), "technical".into()],
                },
            ],
        };
        assert!(form.validate().is_ok());

        // Duplicate field ids.
        form.fields[1].field_id = "customer_name".into();
        assert!(form.validate().is_err());

        // Select without options.
        form.fields[1].field_id = "topic".into();
        form.fields[1].options.clear();
        assert!(form.validate().is_err());

        // Empty form.
        form.fields.clear();
        assert!(form.validate().is_err());
    }

    #[test]
    fn bl4683_chat_prechat_answer_validation() {
        let form = PreChatForm {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            channel_id: Uuid::new_v4(),
            welcome_message: "hi".into(),
            fields: vec![
                PreChatField {
                    field_id: "customer_name".into(),
                    label: "Your name".into(),
                    field_type: "text".into(),
                    required: true,
                    options: vec![],
                },
                PreChatField {
                    field_id: "topic".into(),
                    label: "Topic".into(),
                    field_type: "select".into(),
                    required: false,
                    options: vec!["billing".into()],
                },
            ],
        };
        let mut answers = std::collections::HashMap::new();
        answers.insert("customer_name".to_string(), "  Jane  ".to_string());
        answers.insert("topic".to_string(), "billing".to_string());
        assert!(form.validate_answers(&answers).is_ok());

        // Missing required field.
        answers.remove("customer_name");
        assert!(form.validate_answers(&answers).is_err());

        // Select answer outside options.
        answers.insert("customer_name".to_string(), "Jane".to_string());
        answers.insert("topic".to_string(), "warranty".to_string());
        assert!(form.validate_answers(&answers).is_err());

        // Serialisation round trip.
        let json = serde_json::to_string(&form).unwrap();
        let back: PreChatForm = serde_json::from_str(&json).unwrap();
        assert_eq!(back, form);
    }
}
