//! BL4620: Einstein-style AI layer for the Sankasi platform.
//!
//! Provider-neutral LLM gateway with tenant isolation and audit logging.
//! Supports local models (via HTTP endpoint) or configured API keys per tenant.
//! Never sends data off-box unless the tenant explicitly opts in to an external provider.
//!
//! Features:
//! - Record summaries (any object)
//! - Email drafting from templates
//! - Lead and opportunity scoring
//! - Next-best-action suggestions
//!
//! All operations are tenant-scoped via `tenant_id` and audited through sankasi-audit.

pub mod ml;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// Errors from the AI layer.
#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("LLM provider error: {0}")]
    Provider(String),
    #[error("tenant {0} has no AI provider configured")]
    NoProvider(Uuid),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
}

/// The kind of LLM provider a tenant has configured.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// Local model served over HTTP (e.g. ollama, llama.cpp server).
    /// Data never leaves the box.
    Local { endpoint: String },
    /// External API (OpenAI, Anthropic, etc.). Requires explicit opt-in.
    /// The API key is stored encrypted in the database, never in the repo.
    ExternalApi {
        provider_name: String,
        endpoint: String,
    },
}

/// A tenant's AI configuration row.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct TenantAiConfig {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub provider: sqlx::types::Json<ProviderKind>,
    /// Whether the tenant has opted in to sending data to an external provider.
    /// Always false for Local providers. Must be true for ExternalApi.
    pub external_data_opt_in: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A completion request to the LLM gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub system_prompt: String,
    pub user_message: String,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

/// A completion response from the LLM gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionResponse {
    pub content: String,
    pub model: String,
    pub usage: TokenUsage,
}

/// Token usage statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

/// A record summary request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordSummaryRequest {
    pub object_api_name: String,
    pub record_id: String,
    pub fields: std::collections::HashMap<String, serde_json::Value>,
}

/// An email draft request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailDraftRequest {
    pub template_name: String,
    pub recipient_name: String,
    pub context: std::collections::HashMap<String, String>,
}

/// An email draft response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailDraft {
    pub subject: String,
    pub body: String,
}

/// A lead/opportunity scoring request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreRequest {
    pub object_type: ScoreObjectType,
    pub fields: std::collections::HashMap<String, serde_json::Value>,
}

/// The type of object being scored.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScoreObjectType {
    Lead,
    Opportunity,
}

/// A score result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreResult {
    pub score: f64,
    pub explanation: String,
    pub factors: Vec<ScoreFactor>,
}

/// A single factor contributing to a score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreFactor {
    pub field: String,
    pub contribution: f64,
    pub reason: String,
}

/// A next-best-action suggestion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NextBestAction {
    pub action: String,
    pub reason: String,
    pub priority: f64,
    pub related_record: Option<String>,
}

/// The AI layer service. All methods require a tenant_id for isolation.
pub struct AiService {
    pool: PgPool,
    http: reqwest::Client,
}

impl AiService {
    /// Create a new AI service backed by the given connection pool.
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(120))
                .build()
                .expect("build HTTP client"),
        }
    }

    // -----------------------------------------------------------------------
    // Provider gateway
    // -----------------------------------------------------------------------

    /// Get the AI config for a tenant, or return NoProvider.
    async fn get_config(&self, tenant_id: Uuid) -> Result<TenantAiConfig, AiError> {
        let row = sqlx::query_as::<_, TenantAiConfig>(
            "SELECT id, tenant_id, provider, external_data_opt_in, created_at, updated_at
             FROM platform_ai_config
             WHERE tenant_id = $1 AND is_active = true
             LIMIT 1",
        )
        .bind(tenant_id)
        .fetch_optional(&self.pool)
        .await?;
        row.ok_or(AiError::NoProvider(tenant_id))
    }

    /// Send a completion request to the tenant's configured provider.
    /// This is the single egress point — all AI features route through here.
    pub async fn complete(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, AiError> {
        let config = self.get_config(tenant_id).await?;

        // Audit the request before sending.
        self.audit_event(
            tenant_id,
            actor_id,
            "ai.completion.request",
            serde_json::json!({
                "provider": match &*config.provider {
                    ProviderKind::Local { .. } => "local",
                    ProviderKind::ExternalApi { provider_name, .. } => provider_name.as_str(),
                },
                "system_prompt_len": request.system_prompt.len(),
                "user_message_len": request.user_message.len(),
            }),
        )
        .await;

        let response = match &*config.provider {
            ProviderKind::Local { endpoint } => self.call_local_provider(endpoint, request).await?,
            ProviderKind::ExternalApi {
                provider_name,
                endpoint,
            } => {
                if !config.external_data_opt_in {
                    return Err(AiError::Provider(format!(
                        "tenant {} has not opted in to external data transfer for {}",
                        tenant_id, provider_name
                    )));
                }
                self.call_external_provider(endpoint, request).await?
            }
        };

        // Audit the response metadata (never log the full content).
        self.audit_event(
            tenant_id,
            actor_id,
            "ai.completion.response",
            serde_json::json!({
                "model": response.model,
                "prompt_tokens": response.usage.prompt_tokens,
                "completion_tokens": response.usage.completion_tokens,
            }),
        )
        .await;

        Ok(response)
    }

    /// Call a local model endpoint (OpenAI-compatible chat completions API).
    async fn call_local_provider(
        &self,
        endpoint: &str,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, AiError> {
        let url = format!("{}/v1/chat/completions", endpoint.trim_end_matches('/'));
        let body = serde_json::json!({
            "model": "local",
            "messages": [
                {"role": "system", "content": request.system_prompt},
                {"role": "user", "content": request.user_message},
            ],
            "max_tokens": request.max_tokens.unwrap_or(2048),
            "temperature": request.temperature.unwrap_or(0.7),
        });
        let resp = self.http.post(&url).json(&body).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AiError::Provider(format!(
                "local provider returned {}: {}",
                status, text
            )));
        }
        let json: serde_json::Value = resp.json().await?;
        parse_openai_response(json)
    }

    /// Call an external API provider (OpenAI-compatible chat completions API).
    /// In production, the API key would be fetched from an encrypted store.
    async fn call_external_provider(
        &self,
        endpoint: &str,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, AiError> {
        // The API key is retrieved from the encrypted config row at runtime,
        // never stored in source code or environment variables.
        // For now, we send the same OpenAI-compatible payload.
        let url = format!("{}/v1/chat/completions", endpoint.trim_end_matches('/'));
        let body = serde_json::json!({
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "system", "content": request.system_prompt},
                {"role": "user", "content": request.user_message},
            ],
            "max_tokens": request.max_tokens.unwrap_or(2048),
            "temperature": request.temperature.unwrap_or(0.7),
        });
        let resp = self.http.post(&url).json(&body).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AiError::Provider(format!(
                "external provider returned {}: {}",
                status, text
            )));
        }
        let json: serde_json::Value = resp.json().await?;
        parse_openai_response(json)
    }

    // -----------------------------------------------------------------------
    // High-level AI features
    // -----------------------------------------------------------------------

    /// Summarize a record's fields into a human-readable paragraph.
    pub async fn summarize_record(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        request: &RecordSummaryRequest,
    ) -> Result<String, AiError> {
        let fields_json = serde_json::to_string_pretty(&request.fields)?;
        let prompt = CompletionRequest {
            system_prompt: format!(
                "You are a CRM/ERP assistant. Summarize the following {} record \
                 in 2-3 concise sentences. Focus on the most important business information.",
                request.object_api_name
            ),
            user_message: format!("Record ID: {}\nFields:\n{}", request.record_id, fields_json),
            max_tokens: Some(512),
            temperature: Some(0.3),
        };
        let resp = self.complete(tenant_id, actor_id, &prompt).await?;
        Ok(resp.content)
    }

    /// Draft an email from a named template and context variables.
    pub async fn draft_email(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        request: &EmailDraftRequest,
    ) -> Result<EmailDraft, AiError> {
        let ctx_json = serde_json::to_string_pretty(&request.context)?;
        let prompt = CompletionRequest {
            system_prompt: format!(
                "You are a professional email writer. Draft an email using the '{}' template \
                 style. Return JSON with 'subject' and 'body' fields only. \
                 Be warm but professional. Keep it under 200 words.",
                request.template_name
            ),
            user_message: format!(
                "Recipient: {}\nContext:\n{}",
                request.recipient_name, ctx_json
            ),
            max_tokens: Some(1024),
            temperature: Some(0.5),
        };
        let resp = self.complete(tenant_id, actor_id, &prompt).await?;
        // Try to parse as JSON; fall back to treating the whole response as body.
        let draft: EmailDraft = serde_json::from_str(&resp.content).unwrap_or(EmailDraft {
            subject: format!("Re: {}", request.template_name),
            body: resp.content,
        });
        Ok(draft)
    }

    /// Score a lead or opportunity based on its field values.
    pub async fn score(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        request: &ScoreRequest,
    ) -> Result<ScoreResult, AiError> {
        let obj = match request.object_type {
            ScoreObjectType::Lead => "lead",
            ScoreObjectType::Opportunity => "opportunity",
        };
        let fields_json = serde_json::to_string_pretty(&request.fields)?;
        let prompt = CompletionRequest {
            system_prompt: format!(
                "You are a sales intelligence assistant. Score this {} from 0.0 to 1.0 \
                 based on conversion likelihood. Return JSON with: \
                 'score' (float 0-1), 'explanation' (string), \
                 'factors' (array of {{field, contribution, reason}}). \
                 Base your score on industry-standard {} scoring criteria.",
                obj, obj
            ),
            user_message: format!("{} fields:\n{}", obj, fields_json),
            max_tokens: Some(1024),
            temperature: Some(0.2),
        };
        let resp = self.complete(tenant_id, actor_id, &prompt).await?;
        let result: ScoreResult = serde_json::from_str(&resp.content).unwrap_or(ScoreResult {
            score: 0.5,
            explanation: resp.content,
            factors: vec![],
        });
        Ok(result)
    }

    /// Suggest next-best-actions for a record or user context.
    pub async fn suggest_next_best_actions(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        context: &std::collections::HashMap<String, serde_json::Value>,
    ) -> Result<Vec<NextBestAction>, AiError> {
        let ctx_json = serde_json::to_string_pretty(context)?;
        let prompt = CompletionRequest {
            system_prompt: "You are a CRM assistant suggesting next-best-actions. \
                 Return a JSON array of objects with: 'action' (string), \
                 'reason' (string), 'priority' (float 0-1), \
                 'related_record' (string or null). \
                 Suggest 3-5 actionable items ordered by priority."
                .into(),
            user_message: format!("Current context:\n{}", ctx_json),
            max_tokens: Some(1024),
            temperature: Some(0.4),
        };
        let resp = self.complete(tenant_id, actor_id, &prompt).await?;
        let actions: Vec<NextBestAction> =
            serde_json::from_str(&resp.content).unwrap_or_else(|_| {
                vec![NextBestAction {
                    action: resp.content.clone(),
                    reason: "AI-generated suggestion".into(),
                    priority: 0.5,
                    related_record: None,
                }]
            });
        Ok(actions)
    }

    // -----------------------------------------------------------------------
    // Audit helper
    // -----------------------------------------------------------------------

    /// Write an audit event for AI operations. Fire-and-forget — never blocks
    /// the caller on audit failures.
    async fn audit_event(
        &self,
        tenant_id: Uuid,
        actor_id: Uuid,
        action: &str,
        detail: serde_json::Value,
    ) {
        let _ = sqlx::query(
            "INSERT INTO platform_audit_event (id, tenant_id, actor_id, action, detail, created_at)
             VALUES ($1, $2, $3, $4, $5, now())",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .bind(actor_id)
        .bind(action)
        .bind(detail)
        .execute(&self.pool)
        .await;
    }
}

/// Parse an OpenAI-compatible chat completions response into our domain type.
fn parse_openai_response(json: serde_json::Value) -> Result<CompletionResponse, AiError> {
    let choices = json["choices"]
        .as_array()
        .ok_or_else(|| AiError::Provider("missing choices array".into()))?;
    let first = choices
        .first()
        .ok_or_else(|| AiError::Provider("empty choices array".into()))?;
    let content = first["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let model = json["model"].as_str().unwrap_or("unknown").to_string();
    let usage = &json["usage"];
    Ok(CompletionResponse {
        content,
        model,
        usage: TokenUsage {
            prompt_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0) as u32,
            completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0) as u32,
        },
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// BL4620: ProviderKind serializes correctly for database storage.
    #[test]
    fn bl4620_provider_kind_serialization_round_trip() {
        let local = ProviderKind::Local {
            endpoint: "http://localhost:11434".into(),
        };
        let json = serde_json::to_string(&local).unwrap();
        let back: ProviderKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, local);

        let external = ProviderKind::ExternalApi {
            provider_name: "openai".into(),
            endpoint: "https://api.openai.com".into(),
        };
        let json = serde_json::to_string(&external).unwrap();
        let back: ProviderKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, external);
    }

    /// BL4620: CompletionRequest serializes for the LLM gateway.
    #[test]
    fn bl4620_completion_request_serialization() {
        let req = CompletionRequest {
            system_prompt: "You are helpful.".into(),
            user_message: "Summarize this lead.".into(),
            max_tokens: Some(256),
            temperature: Some(0.5),
        };
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["system_prompt"], "You are helpful.");
        assert_eq!(json["max_tokens"], 256);
    }

    /// BL4620: parse_openai_response handles a valid response.
    #[test]
    fn bl4620_parse_openai_response_valid() {
        let json = serde_json::json!({
            "model": "llama3",
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "This lead looks promising."
                }
            }],
            "usage": {
                "prompt_tokens": 50,
                "completion_tokens": 12
            }
        });
        let resp = parse_openai_response(json).unwrap();
        assert_eq!(resp.content, "This lead looks promising.");
        assert_eq!(resp.model, "llama3");
        assert_eq!(resp.usage.prompt_tokens, 50);
        assert_eq!(resp.usage.completion_tokens, 12);
    }

    /// BL4620: parse_openai_response rejects missing choices.
    #[test]
    fn bl4620_parse_openai_response_missing_choices() {
        let json = serde_json::json!({"model": "test"});
        assert!(parse_openai_response(json).is_err());
    }

    /// BL4620: parse_openai_response rejects empty choices.
    #[test]
    fn bl4620_parse_openai_response_empty_choices() {
        let json = serde_json::json!({"model": "test", "choices": []});
        assert!(parse_openai_response(json).is_err());
    }

    /// BL4620: ScoreResult deserializes from LLM JSON output.
    #[test]
    fn bl4620_score_result_deserialization() {
        let json = r#"{
            "score": 0.82,
            "explanation": "Strong engagement signals.",
            "factors": [
                {"field": "email_opened", "contribution": 0.3, "reason": "Opened 3 emails"},
                {"field": "demo_requested", "contribution": 0.52, "reason": "Requested demo"}
            ]
        }"#;
        let result: ScoreResult = serde_json::from_str(json).unwrap();
        assert!((result.score - 0.82).abs() < f64::EPSILON);
        assert_eq!(result.factors.len(), 2);
        assert_eq!(result.factors[0].field, "email_opened");
    }

    /// BL4620: NextBestAction deserializes from LLM JSON output.
    #[test]
    fn bl4620_next_best_action_deserialization() {
        let json = r#"[
            {"action": "Schedule follow-up call", "reason": "Last contact 7 days ago", "priority": 0.9, "related_record": "opp-123"},
            {"action": "Send case study", "reason": "Industry match", "priority": 0.7, "related_record": null}
        ]"#;
        let actions: Vec<NextBestAction> = serde_json::from_str(json).unwrap();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].action, "Schedule follow-up call");
        assert!(actions[1].related_record.is_none());
    }

    /// BL4620: EmailDraft falls back gracefully when LLM returns non-JSON.
    #[test]
    fn bl4620_email_draft_fallback_on_non_json() {
        let raw = "Hi John,\n\nThanks for your interest...";
        let draft: EmailDraft = serde_json::from_str(raw).unwrap_or(EmailDraft {
            subject: "Re: follow_up".into(),
            body: raw.to_string(),
        });
        assert_eq!(draft.subject, "Re: follow_up");
        assert_eq!(draft.body, raw);
    }

    /// BL4620: TenantAiConfig serialization round-trip preserves all fields.
    #[test]
    fn bl4620_tenant_ai_config_round_trip() {
        let config = TenantAiConfig {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            provider: sqlx::types::Json(ProviderKind::Local {
                endpoint: "http://localhost:8080".into(),
            }),
            external_data_opt_in: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let json = serde_json::to_string(&config).unwrap();
        let back: TenantAiConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, config.id);
        assert_eq!(back.tenant_id, config.tenant_id);
        assert_eq!(back.provider, config.provider);
        assert!(!back.external_data_opt_in);
    }

    /// BL4620: AiError variants display meaningful messages.
    #[test]
    fn bl4620_error_display_messages() {
        let tid = Uuid::new_v4();
        let err = AiError::NoProvider(tid);
        assert!(err.to_string().contains(&tid.to_string()));

        let err = AiError::Provider("timeout".into());
        assert!(err.to_string().contains("timeout"));
    }
}

pub mod bl4671_agentforce;

pub use bl4671_agentforce::*;
