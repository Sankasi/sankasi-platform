//! BL4555: Flow definition model — JSON-serializable automation definitions.

use serde::{Deserialize, Serialize};

/// A complete flow definition: trigger, steps, and optional approval gate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowDefinition {
    /// Unique flow identifier.
    pub id: String,
    /// Human-readable flow name.
    pub name: String,
    /// What activates this flow.
    pub trigger: FlowTrigger,
    /// Ordered sequence of steps to execute.
    pub steps: Vec<FlowStep>,
    /// Optional approval process that gates execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_process: Option<String>,
}

/// How a flow is activated.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowTrigger {
    /// The kind of trigger (record event or schedule).
    pub kind: TriggerKind,
    /// The object type this trigger applies to.
    pub object: String,
    /// Cron expression for scheduled triggers (None for record-triggered).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule_cron: Option<String>,
}

/// Trigger activation kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    /// Fires when a record of the specified object is created.
    RecordCreated,
    /// Fires when a record of the specified object is updated.
    RecordUpdated,
    /// Fires when a record of the specified object is deleted.
    RecordDeleted,
    /// Fires on a cron schedule.
    Scheduled,
    /// Fires when a user launches a screen flow.
    Screen,
}

/// A single step in a flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowStep {
    /// Unique step identifier within the flow.
    pub id: String,
    /// What this step does.
    pub kind: StepKind,
}

/// The operation a step performs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepKind {
    /// Set a field on the current record or a variable.
    Assignment {
        target: String,
        value: serde_json::Value,
    },
    /// Branch based on a boolean condition expression.
    Decision {
        condition: String,
        if_true: Vec<FlowStep>,
        if_false: Vec<FlowStep>,
    },
    /// Create a new record of the given object type.
    Create {
        object: String,
        fields: serde_json::Value,
    },
    /// Update an existing record.
    Update {
        object: String,
        record_id: String,
        fields: serde_json::Value,
    },
    /// Delete a record.
    Delete { object: String, record_id: String },
    /// Iterate over a collection, executing body steps for each element.
    Loop {
        /// Path to the collection in the record data (e.g. "record.contacts").
        collection: String,
        /// Variable name bound to each element during iteration.
        variable: String,
        /// Steps to execute for each element.
        body: Vec<FlowStep>,
    },
    /// Pause execution for a duration.
    Wait {
        /// Duration in seconds.
        duration_secs: u64,
    },
}
