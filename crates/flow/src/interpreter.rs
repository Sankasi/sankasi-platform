//! BL4555: Flow interpreter — executes flow definitions against a record store.

use crate::model::{FlowDefinition, FlowStep, StepKind};
use serde_json::Value;

/// Pluggable record storage backend. The interpreter delegates all CRUD
/// operations through this trait so it remains independent of the actual
/// database or API layer.
#[async_trait::async_trait]
pub trait RecordStore: Send + Sync {
    /// Fetch a record by object type and ID. Returns None if not found.
    async fn get(&self, object: &str, id: &str) -> Result<Option<Value>, String>;
    /// Create a new record. Returns the generated ID.
    async fn create(&self, object: &str, data: Value) -> Result<String, String>;
    /// Update an existing record's fields.
    async fn update(&self, object: &str, id: &str, data: Value) -> Result<(), String>;
    /// Delete a record.
    async fn delete(&self, object: &str, id: &str) -> Result<(), String>;
}

/// Execution context passed into the interpreter. Carries tenant identity,
/// the triggering record, and mutable state accumulated during execution.
#[derive(Debug, Clone)]
pub struct FlowContext {
    pub tenant_id: String,
    pub user_id: String,
    pub record_object: String,
    pub record_id: String,
    pub record_data: Value,
}

/// Outcome of a single step execution.
#[derive(Debug, Clone)]
pub struct StepResult {
    pub step_id: String,
    pub success: bool,
    pub error: Option<String>,
    /// For loop steps, the number of iterations executed.
    pub iterations: Option<usize>,
}

/// Overall result of a flow execution.
#[derive(Debug, Clone)]
pub struct FlowResult {
    pub success: bool,
    pub step_results: Vec<StepResult>,
    pub final_record_data: Option<Value>,
    pub errors: Vec<String>,
}

/// Executes a `FlowDefinition` step-by-step against a `RecordStore`.
pub struct FlowInterpreter<S: RecordStore> {
    store: S,
}

impl<S: RecordStore> FlowInterpreter<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// Execute the full flow, returning aggregated results.
    pub async fn execute(
        &self,
        flow: &FlowDefinition,
        mut ctx: FlowContext,
    ) -> Result<FlowResult, String> {
        let mut step_results = Vec::new();
        let mut errors = Vec::new();

        for step in &flow.steps {
            match self.execute_step(step, &mut ctx).await {
                Ok(result) => {
                    if !result.success {
                        if let Some(ref err) = result.error {
                            errors.push(format!("{}: {}", step.id, err));
                        }
                    }
                    step_results.push(result);
                }
                Err(e) => {
                    errors.push(format!("{}: {}", step.id, e));
                    step_results.push(StepResult {
                        step_id: step.id.clone(),
                        success: false,
                        error: Some(e),
                        iterations: None,
                    });
                }
            }
        }

        Ok(FlowResult {
            success: errors.is_empty(),
            step_results,
            final_record_data: Some(ctx.record_data),
            errors,
        })
    }

    fn execute_step<'a>(
        &'a self,
        step: &'a FlowStep,
        ctx: &'a mut FlowContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<StepResult, String>> + Send + 'a>>
    {
        Box::pin(async move {
            match &step.kind {
                StepKind::Assignment { target, value } => {
                    // Simple path-based assignment: "record.field" sets a top-level key.
                    if let Some(field) = target.strip_prefix("record.") {
                        if let Value::Object(map) = &mut ctx.record_data {
                            map.insert(field.to_string(), value.clone());
                        }
                    }
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }

                StepKind::Decision {
                    condition,
                    if_true,
                    if_false,
                } => {
                    // Evaluate condition against record data. Supports simple comparisons:
                    // "record.field > N", "record.field == \"value\"", etc.
                    let branch = if eval_condition(condition, &ctx.record_data) {
                        if_true
                    } else {
                        if_false
                    };
                    for sub_step in branch {
                        self.execute_step(sub_step, ctx).await?;
                    }
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }

                StepKind::Create { object, fields } => {
                    let _id = self.store.create(object, fields.clone()).await?;
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }

                StepKind::Update {
                    object,
                    record_id,
                    fields,
                } => {
                    self.store.update(object, record_id, fields.clone()).await?;
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }

                StepKind::Delete { object, record_id } => {
                    self.store.delete(object, record_id).await?;
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }

                StepKind::Loop {
                    collection,
                    variable: _,
                    body,
                } => {
                    // Resolve collection path from record data (e.g. "record.contacts").
                    let items = resolve_collection(collection, &ctx.record_data);
                    let count = items.len();
                    for item in items {
                        // Each iteration gets its own sub-context with the item as record_data.
                        let mut item_ctx = ctx.clone();
                        item_ctx.record_data = item;
                        for sub_step in body {
                            self.execute_step(sub_step, &mut item_ctx).await?;
                        }
                    }
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: Some(count),
                    })
                }

                StepKind::Wait { duration_secs } => {
                    tokio::time::sleep(std::time::Duration::from_secs(*duration_secs)).await;
                    Ok(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        error: None,
                        iterations: None,
                    })
                }
            }
        }) // close Box::pin(async move { ... })
    }
}

/// Evaluate a simple condition string against record data.
/// Supports: "record.field > N", "record.field < N", "record.field == \"val\"",
/// "record.field != \"val\"". Falls back to truthy check on the field value.
fn eval_condition(condition: &str, data: &Value) -> bool {
    let cond = condition.trim();

    // Try "> N" pattern
    if let Some((left, right)) = cond.split_once('>') {
        let left = left.trim();
        let right = right.trim().trim_start_matches('=');
        if let Some(field) = left.strip_prefix("record.") {
            if let Some(val) = data.get(field) {
                if let (Some(num_val), Ok(threshold)) = (val.as_f64(), right.trim().parse::<f64>())
                {
                    return if cond.contains(">=") {
                        num_val >= threshold
                    } else {
                        num_val > threshold
                    };
                }
            }
        }
    }

    // Try "< N" pattern
    if let Some((left, right)) = cond.split_once('<') {
        let left = left.trim();
        let right = right.trim().trim_start_matches('=');
        if let Some(field) = left.strip_prefix("record.") {
            if let Some(val) = data.get(field) {
                if let (Some(num_val), Ok(threshold)) = (val.as_f64(), right.trim().parse::<f64>())
                {
                    return if cond.contains("<=") {
                        num_val <= threshold
                    } else {
                        num_val < threshold
                    };
                }
            }
        }
    }

    // Try "== \"val\"" or "!= \"val\"" pattern
    if let Some((left, right)) = cond.split_once("==") {
        let left = left.trim();
        let right = right.trim().trim_matches('"');
        if let Some(field) = left.strip_prefix("record.") {
            if let Some(val) = data.get(field) {
                return val.as_str() == Some(right);
            }
        }
    }

    if let Some((left, right)) = cond.split_once("!=") {
        let left = left.trim();
        let right = right.trim().trim_matches('"');
        if let Some(field) = left.strip_prefix("record.") {
            if let Some(val) = data.get(field) {
                return val.as_str() != Some(right);
            }
        }
    }

    // Fallback: truthy check on the referenced field
    if let Some(field) = cond.strip_prefix("record.").map(|s| s.trim()) {
        if let Some(val) = data.get(field) {
            return match val {
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
                Value::String(s) => !s.is_empty(),
                Value::Null => false,
                _ => true,
            };
        }
    }

    false
}

/// Resolve a collection path like "record.contacts" to a Vec of Values.
fn resolve_collection(path: &str, data: &Value) -> Vec<Value> {
    if let Some(field) = path.strip_prefix("record.") {
        if let Some(arr) = data.get(field).and_then(|v| v.as_array()) {
            return arr.clone();
        }
    }
    Vec::new()
}
