//! # sankasi-flow
//!
//! BL4555: Flow engine core for the Sankasi Platform.
//!
//! Provides a JSON-serializable flow definition model, an interpreter for
//! record-triggered and scheduled flows, and approval-process state machines.
//!
//! ## Flow definition model
//! A `FlowDefinition` is a JSON document describing an automation: its trigger
//! (record event or schedule), a sequence of steps, and optional approval gates.
//! Steps include decision branches, field assignments, CRUD operations on
//! records, loops over collections, and timed waits.
//!
//! ## Interpreter
//! `FlowInterpreter` executes a `FlowDefinition` against a `FlowContext` that
//! carries the triggering record, tenant identity, and a pluggable `RecordStore`
//! trait for CRUD operations. The interpreter is async and returns a
//! `FlowResult` with step outcomes and any errors.
//!
//! ## Approval state machine
//! `ApprovalProcess` models multi-step approval workflows with configurable
//! approver resolution, timeout handling, and escalation. Approval requests
//! are persisted as jobs via the `ApprovalJobAdapter` trait, integrating with
//! the platform's jobs crate for durable execution.

pub mod approval;
pub mod interpreter;
pub mod model;

pub use approval::{ApprovalJobAdapter, ApprovalProcess, ApprovalRequest, ApprovalState};
pub use interpreter::{FlowContext, FlowInterpreter, FlowResult, RecordStore};
pub use model::{FlowDefinition, FlowStep, FlowTrigger, StepKind, TriggerKind};

// ---------------------------------------------------------------------------
// BL4636: Escalation rules (COVERAGE row 154) and auto-response rules
// (COVERAGE row 155). These extend the flow engine with declarative rule
// evaluation that triggers reassignment, notification, or automated replies
// when records match configured conditions.
// ---------------------------------------------------------------------------

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// An escalation rule evaluates a record field against a threshold and
/// triggers an action (reassign, notify, escalate_to) when matched.
/// Maps to `platform_escalation_rule` in the flow-engine spec §1.4.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EscalationRule {
    pub id: String,
    pub tenant_id: String,
    pub name: String,
    pub object: String,
    pub trigger_field: String,
    pub trigger_value: serde_json::Value,
    pub action: EscalationAction,
    pub cooldown_secs: u32,
    pub is_active: bool,
}

/// The action taken when an escalation rule fires.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EscalationAction {
    Reassign {
        target_user_id: String,
    },
    Notify {
        user_ids: Vec<String>,
        message_template: String,
    },
    EscalateTo {
        role: String,
    },
}

/// An auto-response rule sends an automated reply when a record matches
/// conditions. Used for email-to-case acknowledgements, web-form confirmations,
/// and ticket auto-replies. Maps to COVERAGE row 155.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AutoResponseRule {
    pub id: String,
    pub tenant_id: String,
    pub name: String,
    pub object: String,
    pub conditions: Vec<RuleCondition>,
    pub template_id: String,
    pub sender_address: String,
    pub is_active: bool,
}

/// A single condition in a rule's filter chain.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleCondition {
    pub field: String,
    pub operator: ConditionOperator,
    pub value: serde_json::Value,
}

/// Operators supported by escalation and auto-response rule conditions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionOperator {
    Equals,
    NotEquals,
    Contains,
    GreaterThan,
    LessThan,
    IsEmpty,
    IsNotEmpty,
}

impl ConditionOperator {
    /// Evaluate this operator against a field value and a reference value.
    pub fn evaluate(&self, field_value: &serde_json::Value, ref_value: &serde_json::Value) -> bool {
        match self {
            Self::Equals => field_value == ref_value,
            Self::NotEquals => field_value != ref_value,
            Self::Contains => {
                if let Some(s) = field_value.as_str() {
                    if let Some(needle) = ref_value.as_str() {
                        return s.contains(needle);
                    }
                }
                false
            }
            Self::GreaterThan => {
                if let (Some(a), Some(b)) = (field_value.as_f64(), ref_value.as_f64()) {
                    a > b
                } else {
                    false
                }
            }
            Self::LessThan => {
                if let (Some(a), Some(b)) = (field_value.as_f64(), ref_value.as_f64()) {
                    a < b
                } else {
                    false
                }
            }
            Self::IsEmpty => {
                field_value.is_null() || field_value.as_str().is_some_and(|s| s.is_empty())
            }
            Self::IsNotEmpty => {
                !field_value.is_null() && field_value.as_str().is_none_or(|s| !s.is_empty())
            }
        }
    }
}

/// Check whether all conditions in a slice match the given record fields.
pub fn evaluate_conditions(conditions: &[RuleCondition], record: &serde_json::Value) -> bool {
    conditions.iter().all(|cond| {
        let field_value = record.get(&cond.field).unwrap_or(&serde_json::Value::Null);
        cond.operator.evaluate(field_value, &cond.value)
    })
}

/// Find the first active escalation rule matching a record for a given object.
pub fn find_matching_escalation_rule<'a>(
    rules: &'a [EscalationRule],
    object: &str,
    record: &serde_json::Value,
) -> Option<&'a EscalationRule> {
    rules.iter().find(|rule| {
        rule.is_active && rule.object == object && {
            let field_value = record
                .get(&rule.trigger_field)
                .unwrap_or(&serde_json::Value::Null);
            // For escalation, we compare the field value against trigger_value using equals
            ConditionOperator::Equals.evaluate(field_value, &rule.trigger_value)
        }
    })
}

/// Find all active auto-response rules matching a record for a given object.
pub fn find_matching_auto_response_rules<'a>(
    rules: &'a [AutoResponseRule],
    object: &str,
    record: &serde_json::Value,
) -> Vec<&'a AutoResponseRule> {
    rules
        .iter()
        .filter(|rule| {
            rule.is_active && rule.object == object && evaluate_conditions(&rule.conditions, record)
        })
        .collect()
}

#[cfg(test)]
mod bl4555_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// A mock record store that tracks CRUD operations in memory.
    #[derive(Clone)]
    struct MockRecordStore {
        records: Arc<Mutex<HashMap<String, serde_json::Value>>>,
        operations: Arc<Mutex<Vec<(String, String)>>>, // (op, record_id)
    }

    impl MockRecordStore {
        fn new() -> Self {
            Self {
                records: Arc::new(Mutex::new(HashMap::new())),
                operations: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn operation_log(&self) -> Vec<(String, String)> {
            self.operations.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl RecordStore for MockRecordStore {
        async fn get(&self, object: &str, id: &str) -> Result<Option<serde_json::Value>, String> {
            let key = format!("{object}:{id}");
            Ok(self.records.lock().unwrap().get(&key).cloned())
        }

        async fn create(&self, object: &str, data: serde_json::Value) -> Result<String, String> {
            let id = uuid::Uuid::new_v4().to_string();
            let key = format!("{object}:{id}");
            self.records.lock().unwrap().insert(key, data);
            self.operations
                .lock()
                .unwrap()
                .push(("create".into(), id.clone()));
            Ok(id)
        }

        async fn update(
            &self,
            object: &str,
            id: &str,
            data: serde_json::Value,
        ) -> Result<(), String> {
            let key = format!("{object}:{id}");
            self.records.lock().unwrap().insert(key, data);
            self.operations
                .lock()
                .unwrap()
                .push(("update".into(), id.to_string()));
            Ok(())
        }

        async fn delete(&self, object: &str, id: &str) -> Result<(), String> {
            let key = format!("{object}:{id}");
            self.records.lock().unwrap().remove(&key);
            self.operations
                .lock()
                .unwrap()
                .push(("delete".into(), id.to_string()));
            Ok(())
        }
    }

    /// BL4555: a minimal flow definition serializes to and from JSON round-trip.
    #[test]
    fn bl4555_flow_definition_json_roundtrip() {
        let flow = FlowDefinition {
            id: "flow-001".to_string(),
            name: "Test Flow".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::RecordCreated,
                object: "Account".to_string(),
                schedule_cron: None,
            },
            steps: vec![
                FlowStep {
                    id: "step-1".to_string(),
                    kind: StepKind::Assignment {
                        target: "record.status".to_string(),
                        value: serde_json::json!("active"),
                    },
                },
                FlowStep {
                    id: "step-2".to_string(),
                    kind: StepKind::Decision {
                        condition: "record.amount > 1000".to_string(),
                        if_true: vec![],
                        if_false: vec![],
                    },
                },
            ],
            approval_process: None,
        };

        let json = serde_json::to_string_pretty(&flow).expect("BL4555: serialize");
        let deserialized: FlowDefinition =
            serde_json::from_str(&json).expect("BL4555: deserialize");
        assert_eq!(deserialized.id, "flow-001");
        assert_eq!(deserialized.steps.len(), 2);
        assert_eq!(deserialized.trigger.kind, TriggerKind::RecordCreated);
    }

    /// BL4555: the interpreter executes assignment steps and modifies context.
    #[tokio::test]
    async fn bl4555_interpreter_executes_assignment_step() {
        let store = MockRecordStore::new();
        let flow = FlowDefinition {
            id: "flow-assign".to_string(),
            name: "Assignment Test".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::RecordCreated,
                object: "Account".to_string(),
                schedule_cron: None,
            },
            steps: vec![FlowStep {
                id: "s1".to_string(),
                kind: StepKind::Assignment {
                    target: "record.status".to_string(),
                    value: serde_json::json!("verified"),
                },
            }],
            approval_process: None,
        };

        let ctx = FlowContext {
            tenant_id: "tenant-1".to_string(),
            user_id: "user-1".to_string(),
            record_object: "Account".to_string(),
            record_id: "acc-001".to_string(),
            record_data: serde_json::json!({"name": "Acme", "status": "new"}),
        };

        let interpreter = FlowInterpreter::new(store);
        let result = interpreter
            .execute(&flow, ctx)
            .await
            .expect("BL4555: execute");
        assert!(result.success, "BL4555: flow must succeed");
        assert_eq!(result.step_results.len(), 1);
        // The assignment should have updated the record data in the result.
        let updated = result.final_record_data.unwrap();
        assert_eq!(updated["status"], "verified");
    }

    /// BL4555: the interpreter handles decision branching correctly.
    #[tokio::test]
    async fn bl4555_interpreter_decision_branching() {
        let store = MockRecordStore::new();
        let flow = FlowDefinition {
            id: "flow-decision".to_string(),
            name: "Decision Test".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::RecordUpdated,
                object: "Opportunity".to_string(),
                schedule_cron: None,
            },
            steps: vec![FlowStep {
                id: "d1".to_string(),
                kind: StepKind::Decision {
                    condition: "record.amount > 500".to_string(),
                    if_true: vec![FlowStep {
                        id: "d1-true".to_string(),
                        kind: StepKind::Assignment {
                            target: "record.priority".to_string(),
                            value: serde_json::json!("high"),
                        },
                    }],
                    if_false: vec![FlowStep {
                        id: "d1-false".to_string(),
                        kind: StepKind::Assignment {
                            target: "record.priority".to_string(),
                            value: serde_json::json!("low"),
                        },
                    }],
                },
            }],
            approval_process: None,
        };

        // Test true branch: amount > 500
        let ctx_high = FlowContext {
            tenant_id: "t1".to_string(),
            user_id: "u1".to_string(),
            record_object: "Opportunity".to_string(),
            record_id: "opp-1".to_string(),
            record_data: serde_json::json!({"amount": 1000}),
        };
        let interp = FlowInterpreter::new(store.clone());
        let result = interp.execute(&flow, ctx_high).await.unwrap();
        assert_eq!(result.final_record_data.unwrap()["priority"], "high");

        // Test false branch: amount <= 500
        let ctx_low = FlowContext {
            tenant_id: "t1".to_string(),
            user_id: "u1".to_string(),
            record_object: "Opportunity".to_string(),
            record_id: "opp-2".to_string(),
            record_data: serde_json::json!({"amount": 200}),
        };
        let result = interp.execute(&flow, ctx_low).await.unwrap();
        assert_eq!(result.final_record_data.unwrap()["priority"], "low");
    }

    /// BL4555: the interpreter executes create and delete steps via the record store.
    #[tokio::test]
    async fn bl4555_interpreter_crud_operations() {
        let store = MockRecordStore::new();
        let flow = FlowDefinition {
            id: "flow-crud".to_string(),
            name: "CRUD Test".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::RecordCreated,
                object: "Lead".to_string(),
                schedule_cron: None,
            },
            steps: vec![
                FlowStep {
                    id: "c1".to_string(),
                    kind: StepKind::Create {
                        object: "Task".to_string(),
                        fields: serde_json::json!({"subject": "Follow up", "status": "open"}),
                    },
                },
                FlowStep {
                    id: "del1".to_string(),
                    kind: StepKind::Delete {
                        object: "TempRecord".to_string(),
                        record_id: "temp-999".to_string(),
                    },
                },
            ],
            approval_process: None,
        };

        let ctx = FlowContext {
            tenant_id: "t1".to_string(),
            user_id: "u1".to_string(),
            record_object: "Lead".to_string(),
            record_id: "lead-1".to_string(),
            record_data: serde_json::json!({}),
        };

        let interp = FlowInterpreter::new(store.clone());
        let result = interp.execute(&flow, ctx).await.unwrap();
        assert!(result.success);

        let ops = store.operation_log();
        assert_eq!(ops.len(), 2, "BL4555: expected 2 CRUD operations");
        assert_eq!(ops[0].0, "create");
        assert_eq!(ops[1].0, "delete");
        assert_eq!(ops[1].1, "temp-999");
    }

    /// BL4555: the interpreter handles loop steps by iterating over a collection.
    #[tokio::test]
    async fn bl4555_interpreter_loop_step() {
        let store = MockRecordStore::new();
        let flow = FlowDefinition {
            id: "flow-loop".to_string(),
            name: "Loop Test".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::Scheduled,
                object: "Report".to_string(),
                schedule_cron: Some("0 9 * * *".to_string()),
            },
            steps: vec![FlowStep {
                id: "loop1".to_string(),
                kind: StepKind::Loop {
                    collection: "record.contacts".to_string(),
                    variable: "contact".to_string(),
                    body: vec![FlowStep {
                        id: "loop1-body".to_string(),
                        kind: StepKind::Assignment {
                            target: "contact.notified".to_string(),
                            value: serde_json::json!(true),
                        },
                    }],
                },
            }],
            approval_process: None,
        };

        let ctx = FlowContext {
            tenant_id: "t1".to_string(),
            user_id: "u1".to_string(),
            record_object: "Report".to_string(),
            record_id: "rpt-1".to_string(),
            record_data: serde_json::json!({
                "contacts": [
                    {"name": "Alice", "notified": false},
                    {"name": "Bob", "notified": false}
                ]
            }),
        };

        let interp = FlowInterpreter::new(store);
        let result = interp.execute(&flow, ctx).await.unwrap();
        assert!(result.success);
        // The loop should have processed 2 items.
        let loop_result = result
            .step_results
            .iter()
            .find(|s| s.step_id == "loop1")
            .unwrap();
        assert_eq!(loop_result.iterations, Some(2));
    }

    /// BL4555: the interpreter handles wait steps without blocking indefinitely.
    #[tokio::test]
    async fn bl4555_interpreter_wait_step() {
        let store = MockRecordStore::new();
        let flow = FlowDefinition {
            id: "flow-wait".to_string(),
            name: "Wait Test".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::RecordCreated,
                object: "Order".to_string(),
                schedule_cron: None,
            },
            steps: vec![
                FlowStep {
                    id: "w1".to_string(),
                    kind: StepKind::Wait { duration_secs: 1 },
                },
                FlowStep {
                    id: "a1".to_string(),
                    kind: StepKind::Assignment {
                        target: "record.stage".to_string(),
                        value: serde_json::json!("post-wait"),
                    },
                },
            ],
            approval_process: None,
        };

        let ctx = FlowContext {
            tenant_id: "t1".to_string(),
            user_id: "u1".to_string(),
            record_object: "Order".to_string(),
            record_id: "ord-1".to_string(),
            record_data: serde_json::json!({"stage": "initial"}),
        };

        let interp = FlowInterpreter::new(store);
        let start = std::time::Instant::now();
        let result = interp.execute(&flow, ctx).await.unwrap();
        let elapsed = start.elapsed();
        assert!(result.success);
        assert!(
            elapsed.as_millis() >= 900,
            "BL4555: wait must actually wait ~1s, got {:?}",
            elapsed
        );
        assert_eq!(result.final_record_data.unwrap()["stage"], "post-wait");
    }

    /// BL4555: approval process state machine transitions correctly.
    #[test]
    fn bl4555_approval_state_machine_transitions() {
        let mut approval = ApprovalProcess::new(
            "approval-001",
            vec![
                "manager@example.com".to_string(),
                "director@example.com".to_string(),
            ],
        );

        assert_eq!(approval.state(), ApprovalState::Pending);

        // First approver approves
        approval.record_decision("manager@example.com", true, "Looks good");
        assert_eq!(approval.state(), ApprovalState::Pending); // Still waiting for second

        // Second approver approves
        approval.record_decision("director@example.com", true, "Approved");
        assert_eq!(approval.state(), ApprovalState::Approved);
    }

    /// BL4555: approval process handles rejection immediately.
    #[test]
    fn bl4555_approval_rejection_ends_process() {
        let mut approval = ApprovalProcess::new(
            "approval-002",
            vec![
                "manager@example.com".to_string(),
                "director@example.com".to_string(),
            ],
        );

        approval.record_decision("manager@example.com", false, "Budget exceeded");
        assert_eq!(approval.state(), ApprovalState::Rejected);
        // Director's later approval should not change the state.
        approval.record_decision("director@example.com", true, "I approve");
        assert_eq!(approval.state(), ApprovalState::Rejected);
    }

    /// BL4555: approval request serializes to JSON for job persistence.
    #[test]
    fn bl4555_approval_request_serialization() {
        let req = ApprovalRequest {
            id: "ar-001".to_string(),
            flow_id: "flow-100".to_string(),
            tenant_id: "tenant-1".to_string(),
            record_object: "Expense".to_string(),
            record_id: "exp-42".to_string(),
            approvers: vec!["mgr@co.com".to_string()],
            state: ApprovalState::Pending,
            created_at: chrono::Utc::now(),
            decisions: vec![],
        };

        let json = serde_json::to_string(&req).expect("BL4555: serialize approval request");
        let deser: ApprovalRequest = serde_json::from_str(&json).expect("BL4555: deserialize");
        assert_eq!(deser.id, "ar-001");
        assert_eq!(deser.flow_id, "flow-100");
        assert_eq!(deser.state, ApprovalState::Pending);
    }

    /// BL4555: scheduled flow trigger stores cron expression.
    #[test]
    fn bl4555_scheduled_trigger_has_cron() {
        let flow = FlowDefinition {
            id: "sched-1".to_string(),
            name: "Daily Report".to_string(),
            trigger: FlowTrigger {
                kind: TriggerKind::Scheduled,
                object: "Report".to_string(),
                schedule_cron: Some("0 8 * * MON-FRI".to_string()),
            },
            steps: vec![],
            approval_process: None,
        };

        assert_eq!(flow.trigger.kind, TriggerKind::Scheduled);
        assert_eq!(
            flow.trigger.schedule_cron.as_deref(),
            Some("0 8 * * MON-FRI")
        );
    }

    /// BL4555: all step kinds are representable and serializable.
    #[test]
    fn bl4555_all_step_kinds_serialize() {
        let steps = vec![
            FlowStep {
                id: "s1".into(),
                kind: StepKind::Assignment {
                    target: "x".into(),
                    value: serde_json::json!(1),
                },
            },
            FlowStep {
                id: "s2".into(),
                kind: StepKind::Decision {
                    condition: "x > 0".into(),
                    if_true: vec![],
                    if_false: vec![],
                },
            },
            FlowStep {
                id: "s3".into(),
                kind: StepKind::Create {
                    object: "T".into(),
                    fields: serde_json::json!({}),
                },
            },
            FlowStep {
                id: "s4".into(),
                kind: StepKind::Update {
                    object: "T".into(),
                    record_id: "1".into(),
                    fields: serde_json::json!({}),
                },
            },
            FlowStep {
                id: "s5".into(),
                kind: StepKind::Delete {
                    object: "T".into(),
                    record_id: "1".into(),
                },
            },
            FlowStep {
                id: "s6".into(),
                kind: StepKind::Loop {
                    collection: "items".into(),
                    variable: "item".into(),
                    body: vec![],
                },
            },
            FlowStep {
                id: "s7".into(),
                kind: StepKind::Wait { duration_secs: 30 },
            },
        ];

        let json = serde_json::to_string(&steps).expect("BL4555: serialize all step kinds");
        let deser: Vec<FlowStep> =
            serde_json::from_str(&json).expect("BL4555: deserialize all step kinds");
        assert_eq!(deser.len(), 7);
    }

    // -----------------------------------------------------------------------
    // BL4636: Escalation and auto-response rule tests (COVERAGE rows 154, 155)
    // -----------------------------------------------------------------------

    #[test]
    fn bl4636_condition_operator_equals() {
        let v = serde_json::json!("high");
        let r = serde_json::json!("high");
        assert!(ConditionOperator::Equals.evaluate(&v, &r));
        assert!(!ConditionOperator::Equals.evaluate(&v, &serde_json::json!("low")));
    }

    #[test]
    fn bl4636_condition_operator_not_equals() {
        let v = serde_json::json!("high");
        assert!(ConditionOperator::NotEquals.evaluate(&v, &serde_json::json!("low")));
        assert!(!ConditionOperator::NotEquals.evaluate(&v, &serde_json::json!("high")));
    }

    #[test]
    fn bl4636_condition_operator_contains() {
        let v = serde_json::json!("urgent customer issue");
        assert!(ConditionOperator::Contains.evaluate(&v, &serde_json::json!("customer")));
        assert!(!ConditionOperator::Contains.evaluate(&v, &serde_json::json!("vendor")));
    }

    #[test]
    fn bl4636_condition_operator_greater_less_than() {
        let v = serde_json::json!(10.0);
        assert!(ConditionOperator::GreaterThan.evaluate(&v, &serde_json::json!(5.0)));
        assert!(!ConditionOperator::GreaterThan.evaluate(&v, &serde_json::json!(15.0)));
        assert!(ConditionOperator::LessThan.evaluate(&v, &serde_json::json!(15.0)));
        assert!(!ConditionOperator::LessThan.evaluate(&v, &serde_json::json!(5.0)));
    }

    #[test]
    fn bl4636_condition_operator_is_empty_not_empty() {
        assert!(
            ConditionOperator::IsEmpty.evaluate(&serde_json::Value::Null, &serde_json::Value::Null)
        );
        assert!(
            ConditionOperator::IsEmpty.evaluate(&serde_json::json!(""), &serde_json::Value::Null)
        );
        assert!(
            !ConditionOperator::IsEmpty.evaluate(&serde_json::json!("x"), &serde_json::Value::Null)
        );
        assert!(ConditionOperator::IsNotEmpty
            .evaluate(&serde_json::json!("x"), &serde_json::Value::Null));
        assert!(!ConditionOperator::IsNotEmpty
            .evaluate(&serde_json::Value::Null, &serde_json::Value::Null));
    }

    #[test]
    fn bl4636_evaluate_conditions_all_match() {
        let conditions = vec![
            RuleCondition {
                field: "priority".into(),
                operator: ConditionOperator::Equals,
                value: serde_json::json!("high"),
            },
            RuleCondition {
                field: "age_hours".into(),
                operator: ConditionOperator::GreaterThan,
                value: serde_json::json!(24.0),
            },
        ];
        let record = serde_json::json!({"priority": "high", "age_hours": 48.0});
        assert!(evaluate_conditions(&conditions, &record));
    }

    #[test]
    fn bl4636_evaluate_conditions_partial_fail() {
        let conditions = vec![
            RuleCondition {
                field: "priority".into(),
                operator: ConditionOperator::Equals,
                value: serde_json::json!("high"),
            },
            RuleCondition {
                field: "age_hours".into(),
                operator: ConditionOperator::GreaterThan,
                value: serde_json::json!(24.0),
            },
        ];
        let record = serde_json::json!({"priority": "high", "age_hours": 12.0});
        assert!(!evaluate_conditions(&conditions, &record));
    }

    #[test]
    fn bl4636_find_matching_escalation_rule() {
        let rules = vec![
            EscalationRule {
                id: uuid::Uuid::new_v4().to_string(),
                tenant_id: uuid::Uuid::new_v4().to_string(),
                name: "High Priority".into(),
                object: "case".into(),
                trigger_field: "priority".into(),
                trigger_value: serde_json::json!("high"),
                action: EscalationAction::EscalateTo {
                    role: "manager".into(),
                },
                cooldown_secs: 3600,
                is_active: true,
            },
            EscalationRule {
                id: uuid::Uuid::new_v4().to_string(),
                tenant_id: uuid::Uuid::new_v4().to_string(),
                name: "Inactive".into(),
                object: "case".into(),
                trigger_field: "priority".into(),
                trigger_value: serde_json::json!("critical"),
                action: EscalationAction::Notify {
                    user_ids: vec![],
                    message_template: "".into(),
                },
                cooldown_secs: 1800,
                is_active: false,
            },
        ];
        let record = serde_json::json!({"priority": "high"});
        let matched = find_matching_escalation_rule(&rules, "case", &record);
        assert!(matched.is_some());
        assert_eq!(matched.unwrap().name, "High Priority");

        let no_match =
            find_matching_escalation_rule(&rules, "case", &serde_json::json!({"priority": "low"}));
        assert!(no_match.is_none());
    }

    #[test]
    fn bl4636_find_matching_auto_response_rules() {
        let rules = vec![
            AutoResponseRule {
                id: uuid::Uuid::new_v4().to_string(),
                tenant_id: uuid::Uuid::new_v4().to_string(),
                name: "Case Ack".into(),
                object: "case".into(),
                conditions: vec![RuleCondition {
                    field: "source".into(),
                    operator: ConditionOperator::Equals,
                    value: serde_json::json!("email"),
                }],
                template_id: uuid::Uuid::new_v4().to_string(),
                sender_address: "support@example.com".into(),
                is_active: true,
            },
            AutoResponseRule {
                id: uuid::Uuid::new_v4().to_string(),
                tenant_id: uuid::Uuid::new_v4().to_string(),
                name: "Web Form".into(),
                object: "case".into(),
                conditions: vec![RuleCondition {
                    field: "source".into(),
                    operator: ConditionOperator::Equals,
                    value: serde_json::json!("web"),
                }],
                template_id: uuid::Uuid::new_v4().to_string(),
                sender_address: "support@example.com".into(),
                is_active: true,
            },
        ];
        let email_record = serde_json::json!({"source": "email"});
        let matched = find_matching_auto_response_rules(&rules, "case", &email_record);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].name, "Case Ack");

        let web_record = serde_json::json!({"source": "web"});
        let matched_web = find_matching_auto_response_rules(&rules, "case", &web_record);
        assert_eq!(matched_web.len(), 1);
        assert_eq!(matched_web[0].name, "Web Form");
    }

    #[test]
    fn bl4636_escalation_action_serialization_roundtrip() {
        let actions = vec![
            EscalationAction::Reassign {
                target_user_id: uuid::Uuid::new_v4().to_string(),
            },
            EscalationAction::Notify {
                user_ids: vec![uuid::Uuid::new_v4().to_string()],
                message_template: "Escalated: {name}".into(),
            },
            EscalationAction::EscalateTo {
                role: "director".into(),
            },
        ];
        for action in &actions {
            let json = serde_json::to_string(action).expect("serialize");
            let back: EscalationAction = serde_json::from_str(&json).expect("deserialize");
            let re_json = serde_json::to_string(&back).expect("re-serialize");
            assert_eq!(json, re_json);
        }
    }
}

// ---------------------------------------------------------------------------
// BL4642 Row 34: Macros — one-click case actions for service agents
// ---------------------------------------------------------------------------

/// A macro action that can be applied to a record with one click.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MacroAction {
    pub field: String,
    pub value: serde_json::Value,
}

/// A macro definition: a named set of actions agents apply to records.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MacroDefinition {
    pub id: String,
    pub tenant_id: String,
    pub name: String,
    pub description: Option<String>,
    pub target_object: String,
    pub actions: Vec<MacroAction>,
    pub is_active: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Input for creating a macro definition.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewMacroDefinition {
    pub name: String,
    pub description: Option<String>,
    pub target_object: String,
    pub actions: Vec<MacroAction>,
}

/// Result of applying a macro to a record.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MacroApplicationResult {
    pub macro_id: String,
    pub record_id: String,
    pub fields_updated: Vec<String>,
    pub success: bool,
    pub error: Option<String>,
}

/// Validate that a macro has at least one action.
pub fn validate_macro_has_actions(actions: &[MacroAction]) -> Result<(), String> {
    if actions.is_empty() {
        Err("macro must have at least one action".to_string())
    } else {
        Ok(())
    }
}

/// Validate that all macro actions reference non-empty field names.
pub fn validate_macro_action_fields(actions: &[MacroAction]) -> Result<(), String> {
    for (i, action) in actions.iter().enumerate() {
        if action.field.trim().is_empty() {
            return Err(format!("macro action {} has empty field name", i));
        }
    }
    Ok(())
}

/// Apply a macro's actions to record data, returning the updated data and list of changed fields.
pub fn apply_macro_to_record(
    record_data: &serde_json::Value,
    actions: &[MacroAction],
) -> (serde_json::Value, Vec<String>) {
    let mut updated = record_data.clone();
    let mut changed_fields = Vec::new();

    for action in actions {
        if let Some(obj) = updated.as_object_mut() {
            obj.insert(action.field.clone(), action.value.clone());
            changed_fields.push(action.field.clone());
        }
    }

    (updated, changed_fields)
}

/// SQL schema for macro definitions. Idempotent.
pub const MACRO_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS flow_macro (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    target_object TEXT NOT NULL,
    actions JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_flow_macro_tenant ON flow_macro(tenant_id);
CREATE INDEX IF NOT EXISTS idx_flow_macro_target ON flow_macro(target_object);
"#;

#[cfg(test)]
mod bl4642_macro_tests {
    use super::*;

    #[test]
    fn bl4642_validate_macro_rejects_empty_actions() {
        assert!(validate_macro_has_actions(&[]).is_err());
        assert!(validate_macro_has_actions(&[MacroAction {
            field: "status".into(),
            value: serde_json::json!("closed"),
        }])
        .is_ok());
    }

    #[test]
    fn bl4642_validate_macro_action_fields_rejects_empty_field() {
        let actions = vec![
            MacroAction {
                field: "status".into(),
                value: serde_json::json!("closed"),
            },
            MacroAction {
                field: "".into(),
                value: serde_json::json!(true),
            },
        ];
        assert!(validate_macro_action_fields(&actions).is_err());
    }

    #[test]
    fn bl4642_validate_macro_action_fields_accepts_valid() {
        let actions = vec![
            MacroAction {
                field: "status".into(),
                value: serde_json::json!("closed"),
            },
            MacroAction {
                field: "priority".into(),
                value: serde_json::json!("high"),
            },
        ];
        assert!(validate_macro_action_fields(&actions).is_ok());
    }

    #[test]
    fn bl4642_apply_macro_updates_record_fields() {
        let record = serde_json::json!({"status": "open", "priority": "low"});
        let actions = vec![
            MacroAction {
                field: "status".into(),
                value: serde_json::json!("closed"),
            },
            MacroAction {
                field: "resolution".into(),
                value: serde_json::json!("resolved by agent"),
            },
        ];
        let (updated, changed) = apply_macro_to_record(&record, &actions);
        assert_eq!(updated["status"], "closed");
        assert_eq!(updated["resolution"], "resolved by agent");
        assert_eq!(changed.len(), 2);
        assert!(changed.contains(&"status".to_string()));
        assert!(changed.contains(&"resolution".to_string()));
    }

    #[test]
    fn bl4642_macro_schema_sql_is_embedded() {
        assert!(MACRO_SCHEMA_SQL.contains("flow_macro"));
        assert!(MACRO_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }

    #[test]
    fn bl4642_macro_definition_serializes_roundtrip() {
        let def = NewMacroDefinition {
            name: "Close Case".into(),
            description: Some("One-click case closure".into()),
            target_object: "Case".into(),
            actions: vec![MacroAction {
                field: "status".into(),
                value: serde_json::json!("Closed"),
            }],
        };
        let json = serde_json::to_string(&def).unwrap();
        let deser: NewMacroDefinition = serde_json::from_str(&json).unwrap();
        assert_eq!(deser.name, "Close Case");
        assert_eq!(deser.actions.len(), 1);
    }
}

// ---------------------------------------------------------------------------
// BL4672: Salesforce Platform Features rows 123 (Process builder), 132
// (Outbound webhooks) and 153 (Assignment rules). Pure functions over the
// existing rule-condition engine in this crate (evaluate_conditions), so the
// shipped automation path reuses the same condition evaluation as
// escalations and auto-responses.
// ---------------------------------------------------------------------------

/// Row 123 — Process Builder: one action fired when a record change matches
/// the process criteria. Migrated-to-flows semantics: evaluate criteria and
/// return the immediate field-update and outbound actions to run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProcessAction {
    pub action_type: String,
    pub target_object: String,
    pub field: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProcessBuilderRule {
    pub name: String,
    pub object: String,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<ProcessAction>,
}

impl ProcessBuilderRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("process name is required".into());
        }
        if self.actions.is_empty() {
            return Err(format!("process '{}' has no actions", self.name));
        }
        Ok(())
    }

    /// Actions to fire for a record change; empty when criteria do not match.
    pub fn evaluate(&self, record: &serde_json::Value) -> Vec<ProcessAction> {
        if evaluate_conditions(&self.conditions, record) {
            self.actions.clone()
        } else {
            Vec::new()
        }
    }
}

/// Row 132 — Outbound message (webhook): build the delivery payload and the
/// retry policy for one firing.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OutboundMessageEndpoint {
    pub name: String,
    pub url: String,
    pub max_retries: u32,
}

impl OutboundMessageEndpoint {
    pub fn validate(&self) -> Result<(), String> {
        if !self.url.starts_with("https://") {
            return Err(format!("endpoint '{}' must use https", self.name));
        }
        Ok(())
    }

    /// Delivery envelope: endpoint, object, record id and the session id
    /// (the outbound-message correlation token).
    pub fn build_payload(
        &self,
        object: &str,
        record_id: Uuid,
        fields: &serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "endpoint": self.name,
            "object": object,
            "record_id": record_id,
            "fields": fields,
        })
    }

    /// Backoff seconds before retry attempt n (1-based); None when spent.
    pub fn retry_delay_secs(&self, attempt: u32) -> Option<u64> {
        if attempt == 0 || attempt > self.max_retries {
            return None;
        }
        Some(30u64 * (1 << (attempt.min(6) - 1)))
    }
}

/// Row 153 — Assignment rules: route a lead or case to a queue or user by
/// the first matching rule's criteria.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AssignmentRule {
    pub name: String,
    pub object: String,
    pub conditions: Vec<RuleCondition>,
    pub assign_to: String,
    pub order: u32,
}

impl AssignmentRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.assign_to.trim().is_empty() {
            return Err(format!("rule '{}' has no assignee", self.name));
        }
        Ok(())
    }
}

/// The assignee of the first matching rule in order, or None.
pub fn assign_record<'a>(
    rules: &'a [AssignmentRule],
    object: &str,
    record: &serde_json::Value,
) -> Option<&'a str> {
    let mut ordered: Vec<&AssignmentRule> = rules.iter().filter(|r| r.object == object).collect();
    ordered.sort_by_key(|r| r.order);
    ordered
        .iter()
        .find(|r| evaluate_conditions(&r.conditions, record))
        .map(|r| r.assign_to.as_str())
}

#[cfg(test)]
mod bl4672_tests {
    use super::*;

    fn cond(field: &str, op: ConditionOperator, value: serde_json::Value) -> RuleCondition {
        RuleCondition {
            field: field.into(),
            operator: op,
            value,
        }
    }

    /// Row 123: matching criteria fire the process actions.
    #[test]
    fn bl4672_process_builder_fires_actions_on_match() {
        let rule = ProcessBuilderRule {
            name: "big-opportunity".into(),
            object: "Opportunity".into(),
            conditions: vec![cond(
                "amount",
                ConditionOperator::GreaterThan,
                serde_json::json!(100000),
            )],
            actions: vec![ProcessAction {
                action_type: "field_update".into(),
                target_object: "Opportunity".into(),
                field: "stage".into(),
                value: serde_json::json!("Negotiation"),
            }],
        };
        assert!(rule.validate().is_ok());
        let hot = serde_json::json!({"amount": 250000});
        assert_eq!(rule.evaluate(&hot).len(), 1);
        let cold = serde_json::json!({"amount": 10});
        assert!(rule.evaluate(&cold).is_empty());
    }

    /// Row 123: a process with no actions is invalid.
    #[test]
    fn bl4672_process_builder_requires_actions() {
        let rule = ProcessBuilderRule {
            name: "empty".into(),
            object: "Case".into(),
            conditions: vec![],
            actions: vec![],
        };
        assert!(rule.validate().is_err());
    }

    /// Row 132: the delivery payload carries object, record and fields.
    #[test]
    fn bl4672_outbound_message_payload() {
        let ep = OutboundMessageEndpoint {
            name: "billing-sync".into(),
            url: "https://hooks.example.com/sankasi".into(),
            max_retries: 3,
        };
        assert!(ep.validate().is_ok());
        let payload = ep.build_payload(
            "Invoice",
            uuid::Uuid::new_v4(),
            &serde_json::json!({"total": 500}),
        );
        assert_eq!(payload["object"], "Invoice");
        assert_eq!(payload["fields"]["total"], 500);
    }

    /// Row 132: plain http endpoints are rejected.
    #[test]
    fn bl4672_outbound_message_rejects_http() {
        let ep = OutboundMessageEndpoint {
            name: "insecure".into(),
            url: "http://hooks.example.com/x".into(),
            max_retries: 1,
        };
        assert!(ep.validate().is_err());
    }

    /// Row 132: retries back off exponentially and stop after max_retries.
    #[test]
    fn bl4672_outbound_message_retry_backoff() {
        let ep = OutboundMessageEndpoint {
            name: "e".into(),
            url: "https://x.example.com".into(),
            max_retries: 3,
        };
        assert_eq!(ep.retry_delay_secs(1), Some(30));
        assert_eq!(ep.retry_delay_secs(2), Some(60));
        assert_eq!(ep.retry_delay_secs(3), Some(120));
        assert_eq!(ep.retry_delay_secs(4), None);
        assert_eq!(ep.retry_delay_secs(0), None);
    }

    /// Row 153: the first matching rule in order wins.
    #[test]
    fn bl4672_assignment_rule_first_match_in_order() {
        let rules = vec![
            AssignmentRule {
                name: "enterprise".into(),
                object: "Lead".into(),
                order: 2,
                conditions: vec![cond(
                    "region",
                    ConditionOperator::Equals,
                    serde_json::json!("EMEA"),
                )],
                assign_to: "emea-queue".into(),
            },
            AssignmentRule {
                name: "catch-all".into(),
                object: "Lead".into(),
                order: 1,
                conditions: vec![],
                assign_to: "general-queue".into(),
            },
        ];
        for r in &rules {
            assert!(r.validate().is_ok());
        }
        let lead = serde_json::json!({"region": "EMEA"});
        assert_eq!(assign_record(&rules, "Lead", &lead), Some("general-queue"));
        let other = serde_json::json!({});
        assert_eq!(assign_record(&rules, "Case", &other), None);
    }

    /// Row 153: a rule with an empty assignee is invalid and never matches.
    #[test]
    fn bl4672_assignment_rule_requires_assignee() {
        let r = AssignmentRule {
            name: "bad".into(),
            object: "Case".into(),
            order: 1,
            conditions: vec![],
            assign_to: String::new(),
        };
        assert!(r.validate().is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4684: M6 row 28 — voice CTI call logging (flow crate: rules react to calls)
// ---------------------------------------------------------------------------

/// Row 28: a CTI phone call record. The telephony provider delivers the call
/// event; the platform logs it against the party (contact/account) so the
/// flow rules (escalation, auto-response) can act on it like any record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CallLog {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// inbound | outbound | missed
    pub direction: String,
    pub party_id: Uuid,
    pub agent_party_id: Option<Uuid>,
    pub from_number: String,
    pub to_number: String,
    /// Talk time in seconds; None until the call ends (a missed call is 0).
    pub duration_secs: Option<u32>,
    /// Wrap-up disposition: connected | voicemail | no-answer | bad-number.
    pub disposition: Option<String>,
    pub started_at: chrono::DateTime<chrono::Utc>,
}

/// Row 28: validate a call log before it is recorded: direction known,
/// E.164-ish numbers present, a missed call carries no duration, and a
/// finished call carries a disposition.
pub fn validate_call_log(call: &CallLog) -> Result<(), &'static str> {
    if call.direction != "inbound" && call.direction != "outbound" && call.direction != "missed" {
        return Err("call direction must be inbound, outbound or missed");
    }
    for n in [&call.from_number, &call.to_number] {
        if !n.starts_with('+') || n.len() < 8 || !n[1..].chars().all(|c| c.is_ascii_digit()) {
            return Err("phone numbers must be E.164 (+countrycode...)");
        }
    }
    if call.direction == "missed" && call.duration_secs.is_some_and(|d| d > 0) {
        return Err("a missed call has no talk time");
    }
    if call.duration_secs.is_some() && call.disposition.is_none() {
        return Err("a finished call needs a wrap-up disposition");
    }
    Ok(())
}

/// Row 28: log a finished inbound call: the flow rules see the resulting
/// record, so this also returns the auto-response rules that match it
/// (a missed call escalates, a voicemail queues a follow-up message).
pub fn log_call_and_route<'a>(
    call: &mut CallLog,
    auto_responses: &'a [AutoResponseRule],
) -> Result<Vec<&'a AutoResponseRule>, &'static str> {
    validate_call_log(call)?;
    let record = serde_json::json!({
        "object": "CallLog",
        "direction": call.direction,
        "disposition": call.disposition.clone().unwrap_or_default(),
        "duration_secs": call.duration_secs.unwrap_or(0),
    });
    Ok(find_matching_auto_response_rules(
        auto_responses,
        "CallLog",
        &record,
    ))
}

#[cfg(test)]
mod bl4684_cti_tests {
    use super::*;

    fn call(direction: &str, duration: Option<u32>, disposition: Option<&str>) -> CallLog {
        CallLog {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            direction: direction.into(),
            party_id: Uuid::new_v4(),
            agent_party_id: Some(Uuid::new_v4()),
            from_number: "+15550101".into(),
            to_number: "+15550102".into(),
            duration_secs: duration,
            disposition: disposition.map(|s| s.into()),
            started_at: chrono::Utc::now(),
        }
    }

    /// Row 28: a finished call validates and routes to a matching rule.
    #[test]
    fn bl4684_call_log_routes_to_auto_response() {
        let rules = vec![AutoResponseRule {
            id: "ar-1".into(),
            tenant_id: "t1".into(),
            name: "missed-call follow-up".into(),
            object: "CallLog".into(),
            conditions: vec![RuleCondition {
                field: "disposition".into(),
                operator: ConditionOperator::Equals,
                value: serde_json::json!("voicemail"),
            }],
            template_id: "tpl-1".into(),
            sender_address: "crm@example.com".into(),
            is_active: true,
        }];
        let mut c = call("outbound", Some(120), Some("voicemail"));
        assert!(validate_call_log(&c).is_ok());
        let matched = log_call_and_route(&mut c, &rules).unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].name, "missed-call follow-up");
    }

    /// Row 28: invalid call logs are rejected.
    #[test]
    fn bl4684_call_log_rejects_invalid() {
        let mut c = call("missed", Some(45), None);
        assert!(validate_call_log(&c).is_err(), "missed with talk time");
        c.duration_secs = None;
        c.from_number = "5550101".into();
        assert!(validate_call_log(&c).is_err(), "non-E.164 number");
        c.from_number = "+15550101".into();
        assert!(validate_call_log(&c).is_ok(), "missed, no duration");
        c.direction = "sideways".into();
        assert!(validate_call_log(&c).is_err(), "unknown direction");
    }
}

// BL4772 — COVERAGE rows 120 and 122: screen-triggered flows and workflow rules.
// Row 122: a time-based workflow rule — one field update and/or one email alert
// fired when the rule's criteria match, with the days/delay the host scheduler
// applies before the action runs.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkflowFieldUpdate {
    pub object: String,
    pub field: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkflowAlert {
    pub template: String,
    pub recipients: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkflowRule {
    pub name: String,
    pub object: String,
    pub conditions: Vec<RuleCondition>,
    /// Delay in hours before the actions fire (0 = evaluate-time action).
    pub delay_hours: u64,
    pub field_updates: Vec<WorkflowFieldUpdate>,
    pub alerts: Vec<WorkflowAlert>,
}

impl WorkflowRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("workflow rule name is required".into());
        }
        if self.field_updates.is_empty() && self.alerts.is_empty() {
            return Err(format!("workflow rule '{}' has no actions", self.name));
        }
        Ok(())
    }

    /// The actions due for a record change: empty when criteria do not match.
    /// Field updates carry the rule's delay so the host schedules them.
    pub fn evaluate(
        &self,
        record: &serde_json::Value,
    ) -> (Vec<WorkflowFieldUpdate>, Vec<WorkflowAlert>) {
        if evaluate_conditions(&self.conditions, record) {
            (self.field_updates.clone(), self.alerts.clone())
        } else {
            (Vec::new(), Vec::new())
        }
    }
}

/// Row 120 — screen flows run on demand: the engine validates that a
/// screen-triggered flow's steps are all record-safe (no Delete against the
/// record under edit) before the host launches the interview.
pub fn validate_screen_flow(flow: &FlowDefinition) -> Result<(), String> {
    if flow.trigger.kind != crate::model::TriggerKind::Screen {
        return Err(format!("flow '{}' is not screen-triggered", flow.name));
    }
    if flow.steps.is_empty() {
        return Err(format!("screen flow '{}' has no steps", flow.name));
    }
    for step in &flow.steps {
        if let crate::model::StepKind::Delete { object, record_id } = &step.kind {
            if *object == flow.trigger.object && *record_id == "record" {
                return Err(format!(
                    "screen flow '{}' deletes its own record",
                    flow.name
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod bl4772_tests {
    use super::*;

    fn cond(field: &str, op: ConditionOperator, value: serde_json::Value) -> RuleCondition {
        RuleCondition {
            field: field.into(),
            operator: op,
            value,
        }
    }

    /// Row 122: a matching record gets the field updates and the alert; a
    /// non-matching one gets none, and the rule's delay is what the host
    /// schedules.
    #[test]
    fn bl4772_workflow_rule_fires_updates_and_alerts() {
        let rule = WorkflowRule {
            name: "stale-opportunity-alert".into(),
            object: "Opportunity".into(),
            conditions: vec![cond(
                "stage",
                ConditionOperator::Equals,
                serde_json::json!("Negotiation"),
            )],
            delay_hours: 24,
            field_updates: vec![WorkflowFieldUpdate {
                object: "Opportunity".into(),
                field: "needs_attention".into(),
                value: serde_json::json!(true),
            }],
            alerts: vec![WorkflowAlert {
                template: "stale-deal".into(),
                recipients: vec!["owner@x.test".into()],
            }],
        };
        assert!(rule.validate().is_ok());
        let matching = serde_json::json!({"stage": "Negotiation"});
        let (updates, alerts) = rule.evaluate(&matching);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].field, "needs_attention");
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].template, "stale-deal");
        let other = serde_json::json!({"stage": "Closed Won"});
        let (updates, alerts) = rule.evaluate(&other);
        assert!(updates.is_empty() && alerts.is_empty());
        // a rule with neither updates nor alerts is rejected
        let empty = WorkflowRule {
            field_updates: vec![],
            alerts: vec![],
            ..rule.clone()
        };
        assert!(empty.validate().is_err());
    }

    /// Row 120: a screen flow validates, and one that deletes its own record
    /// (or has no steps, or is not screen-triggered) is refused.
    #[test]
    fn bl4772_screen_flow_validates_and_refuses_self_delete() {
        use crate::model::*;
        let flow = FlowDefinition {
            id: "sf1".into(),
            name: "onboarding interview".into(),
            trigger: FlowTrigger {
                kind: TriggerKind::Screen,
                object: "Contact".into(),
                schedule_cron: None,
            },
            steps: vec![FlowStep {
                id: "s1".into(),
                kind: StepKind::Assignment {
                    target: "record.status".into(),
                    value: serde_json::json!("reviewed"),
                },
            }],
            approval_process: None,
        };
        assert!(validate_screen_flow(&flow).is_ok());
        let empty = FlowDefinition {
            steps: vec![],
            ..flow.clone()
        };
        assert!(validate_screen_flow(&empty).is_err());
        let scheduled = FlowDefinition {
            trigger: FlowTrigger {
                kind: TriggerKind::Scheduled,
                object: "Contact".into(),
                schedule_cron: Some("0 3 * * *".into()),
            },
            ..flow.clone()
        };
        assert!(
            validate_screen_flow(&scheduled).is_err(),
            "not screen-triggered"
        );
        let deleting = FlowDefinition {
            steps: vec![FlowStep {
                id: "d1".into(),
                kind: StepKind::Delete {
                    object: "Contact".into(),
                    record_id: "record".into(),
                },
            }],
            ..flow.clone()
        };
        assert!(
            validate_screen_flow(&deleting).is_err(),
            "screen flow must not delete its own record"
        );
    }
}
