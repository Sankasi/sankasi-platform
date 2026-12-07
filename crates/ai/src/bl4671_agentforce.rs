// ---------------------------------------------------------------------------
// BL4671: Row #185 — Agentforce / Einstein Copilot (AI agents)
// Agent plan-and-execute loop: tools the agent may call, a scripted plan,
// guarded execution (unknown tool, exceeded steps) and a transcript. The tool
// registry is a trait so tests inject mocks, never real side effects.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

/// Errors from the agent runtime.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("tool error: {0}")]
    Tool(String),
    #[error("plan exceeded the step budget")]
    BudgetExceeded,
}

/// A tool the agent can invoke. Implementations are the only side-effecting
/// surface; tests register mocks.
pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    /// Run the tool with a JSON argument object; returns a JSON result.
    fn call(&self, args: &str) -> Result<String, AgentError>;
}

/// A mock tool recording every invocation and returning a canned reply.
pub struct MockTool {
    pub name: String,
    pub reply: String,
    pub calls: Mutex<Vec<String>>,
    pub fail_with: Option<String>,
}

impl MockTool {
    pub fn new(name: &str, reply: &str) -> Self {
        Self {
            name: name.into(),
            reply: reply.into(),
            calls: Mutex::new(vec![]),
            fail_with: None,
        }
    }
}

impl AgentTool for MockTool {
    fn name(&self) -> &str {
        &self.name
    }
    fn call(&self, args: &str) -> Result<String, AgentError> {
        self.calls.lock().unwrap().push(args.to_string());
        if let Some(e) = &self.fail_with {
            return Err(AgentError::Tool(e.clone()));
        }
        Ok(self.reply.clone())
    }
}

/// The registry of tools available to an agent.
#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Box<dyn AgentTool>>,
}

impl ToolRegistry {
    pub fn register(&mut self, tool: Box<dyn AgentTool>) -> Result<(), AgentError> {
        let name = tool.name().trim().to_string();
        if name.is_empty() {
            return Err(AgentError::Validation("a tool needs a name".into()));
        }
        if self.tools.contains_key(&name) {
            return Err(AgentError::Validation(format!(
                "tool {name} registered twice"
            )));
        }
        self.tools.insert(name, tool);
        Ok(())
    }
    pub fn get(&self, name: &str) -> Option<&dyn AgentTool> {
        self.tools.get(name).map(|b| b.as_ref())
    }
}

/// One step of a plan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanStep {
    pub tool: String,
    pub args: String,
}

/// A scripted plan the copilot executes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentPlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub goal: String,
    pub steps: Vec<PlanStep>,
}

/// BL4671 row 185: build a plan — a goal and at most max_steps steps.
pub fn create_plan(
    tenant_id: Uuid,
    goal: &str,
    steps: Vec<PlanStep>,
    max_steps: usize,
) -> Result<AgentPlan, AgentError> {
    if goal.trim().is_empty() {
        return Err(AgentError::Validation("a plan needs a goal".into()));
    }
    if steps.is_empty() {
        return Err(AgentError::Validation(
            "a plan needs at least one step".into(),
        ));
    }
    if steps.len() > max_steps {
        return Err(AgentError::Validation(format!(
            "plan has {} steps but the budget is {max_steps}",
            steps.len()
        )));
    }
    for s in &steps {
        if s.tool.trim().is_empty() {
            return Err(AgentError::Validation("every step names a tool".into()));
        }
    }
    Ok(AgentPlan {
        id: Uuid::new_v4(),
        tenant_id,
        goal: goal.trim().to_string(),
        steps,
    })
}

/// One executed step in the transcript.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptEntry {
    pub step: usize,
    pub tool: String,
    pub result: String,
    pub at: DateTime<Utc>,
}

/// The outcome of running a plan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentRun {
    pub plan_id: Uuid,
    pub ok: bool,
    pub transcript: Vec<TranscriptEntry>,
    pub error: Option<String>,
}

/// BL4671 row 185: execute a plan against the registry, stopping at the first
/// failing tool and recording the transcript.
pub fn execute_plan(registry: &ToolRegistry, plan: &AgentPlan) -> Result<AgentRun, AgentError> {
    let mut transcript = Vec::new();
    for (i, step) in plan.steps.iter().enumerate() {
        let tool = registry
            .get(&step.tool)
            .ok_or_else(|| AgentError::Tool(format!("tool {} is not registered", step.tool)))?;
        let result = tool.call(&step.args)?;
        transcript.push(TranscriptEntry {
            step: i + 1,
            tool: step.tool.clone(),
            result,
            at: Utc::now(),
        });
    }
    Ok(AgentRun {
        plan_id: plan.id,
        ok: true,
        transcript,
        error: None,
    })
}

/// BL4671 row 185: guard a run — a plan over the step budget is rejected.
pub fn execute_within_budget(
    registry: &ToolRegistry,
    plan: &AgentPlan,
    max_steps: usize,
) -> Result<AgentRun, AgentError> {
    if plan.steps.len() > max_steps {
        return Err(AgentError::BudgetExceeded);
    }
    execute_plan(registry, plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(steps: Vec<(&str, &str)>) -> AgentPlan {
        create_plan(
            Uuid::new_v4(),
            "answer the customer question",
            steps
                .into_iter()
                .map(|(t, a)| PlanStep {
                    tool: t.into(),
                    args: a.into(),
                })
                .collect(),
            4,
        )
        .unwrap()
    }

    /// BL4671 row 185: plans validate goals, steps and budgets.
    #[test]
    fn bl4671_agentforce_plan_validates() {
        assert!(create_plan(
            Uuid::new_v4(),
            "  ",
            vec![PlanStep {
                tool: "t".into(),
                args: "{}".into()
            }],
            3
        )
        .is_err());
        assert!(create_plan(Uuid::new_v4(), "g", vec![], 3).is_err());
        let many: Vec<PlanStep> = (0..5)
            .map(|i| PlanStep {
                tool: format!("t{i}"),
                args: "{}".into(),
            })
            .collect();
        assert!(create_plan(Uuid::new_v4(), "g", many, 4).is_err());
        assert!(create_plan(
            Uuid::new_v4(),
            "g",
            vec![PlanStep {
                tool: "  ".into(),
                args: "{}".into()
            }],
            4
        )
        .is_err());
        assert!(plan(vec![("lookup", "{}")]).steps.len() == 1);
    }

    /// BL4671 row 185: execution calls tools in order through the registry.
    #[test]
    fn bl4671_agentforce_executes_plan_via_mock_tools() {
        let mut reg = ToolRegistry::default();
        let kb = MockTool::new("kb_search", "3 articles");
        let email = MockTool::new("draft_email", "draft ok");
        reg.register(Box::new(kb)).unwrap();
        reg.register(Box::new(email)).unwrap();
        let p = plan(vec![
            ("kb_search", "{\"q\":\"refund\"}"),
            ("draft_email", "{\"to\":\"a@b.c\"}"),
        ]);
        let run = execute_plan(&reg, &p).unwrap();
        assert!(run.ok);
        assert_eq!(run.transcript.len(), 2);
        assert_eq!(run.transcript[0].tool, "kb_search");
        assert_eq!(run.transcript[0].result, "3 articles");
        let kb = reg.get("kb_search").unwrap();
        let calls = kb.call("{}");
        assert!(calls.is_ok());
        // unknown tool errors and stops
        let p2 = plan(vec![("nope", "{}")]);
        let err = execute_plan(&reg, &p2).unwrap_err();
        assert!(matches!(err, AgentError::Tool(m) if m.contains("not registered")));
        // duplicate registration rejected
        assert!(reg
            .register(Box::new(MockTool::new("kb_search", "x")))
            .is_err());
        assert!(reg.register(Box::new(MockTool::new(" ", "x"))).is_err());
    }

    /// BL4671 row 185: tool failures and step budgets stop the run.
    #[test]
    fn bl4671_agentforce_failures_and_budget() {
        let mut reg = ToolRegistry::default();
        let failing = MockTool {
            name: "flaky".into(),
            reply: "".into(),
            calls: Mutex::new(vec![]),
            fail_with: Some("timeout".into()),
        };
        reg.register(Box::new(failing)).unwrap();
        let p = plan(vec![("flaky", "{}"), ("never", "{}")]);
        let err = execute_plan(&reg, &p).unwrap_err();
        assert!(matches!(err, AgentError::Tool(m) if m == "timeout"));
        let many: Vec<PlanStep> = (0..6)
            .map(|i| PlanStep {
                tool: format!("t{i}"),
                args: "{}".into(),
            })
            .collect();
        let big = create_plan(Uuid::new_v4(), "g", many, 10).unwrap();
        let err = execute_within_budget(&reg, &big, 5).unwrap_err();
        assert!(matches!(err, AgentError::BudgetExceeded));
    }
}
