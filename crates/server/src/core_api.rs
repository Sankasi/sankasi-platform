//! BL4860: HTTP API for the core crates — formula (expression evaluation
//! over records), script (trigger objects) and jobs (the platform_job
//! queue). The script crate already ships /scripts/execute (BL4556); this
//! module wires the remaining main objects into the shipped server so each
//! crate has a real HTTP path, with end-to-end tests over Postgres.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Shared state for the core endpoints (optional DB pool).
#[derive(Clone)]
pub struct CoreState {
    pub pool: Option<PgPool>,
}

impl CoreState {
    pub fn new(pool: Option<PgPool>) -> Self {
        Self { pool }
    }
}

fn db_or_503(pool: &Option<PgPool>) -> Result<PgPool, (StatusCode, Json<serde_json::Value>)> {
    pool.clone().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "database not configured; set DATABASE_URL"})),
        )
    })
}

// ---------------------------------------------------------------------------
// formula: compile + type-check + evaluate an expression over a record
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct FormulaEvalBody {
    /// The formula source, e.g. "amount * rate".
    pub source: String,
    /// The record fields the formula reads, e.g. {"amount": 100}.
    #[serde(default)]
    pub record: serde_json::Value,
    /// Declared field types so the expression is type-checked first:
    /// {"amount": "Float", "rate": "Float"}.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
}

/// Adapt a JSON object to the formula crate's RecordAccess trait: dotted
/// paths resolve into nested objects; missing paths are an error.
struct JsonRecord<'a>(&'a serde_json::Value);

impl sankasi_formula::RecordAccess for JsonRecord<'_> {
    fn get(&self, path: &[&str]) -> Result<sankasi_formula::Value, sankasi_formula::FormulaError> {
        let mut cur = self.0;
        for part in path {
            cur = cur.get(part).ok_or_else(|| {
                sankasi_formula::FormulaError::TypeError(format!("missing field {part}"))
            })?;
        }
        Ok(match cur {
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    sankasi_formula::Value::Int(i)
                } else {
                    sankasi_formula::Value::Float(n.as_f64().unwrap_or(0.0))
                }
            }
            serde_json::Value::String(s) => sankasi_formula::Value::Text(s.clone()),
            serde_json::Value::Bool(b) => sankasi_formula::Value::Bool(*b),
            _ => {
                return Err(sankasi_formula::FormulaError::TypeError(
                    "unsupported record value".into(),
                ))
            }
        })
    }
}

/// Adapt the declared field map to the formula crate's FieldResolver trait.
struct MapResolver(BTreeMap<String, sankasi_formula::Type>);

impl sankasi_formula::FieldResolver for MapResolver {
    fn resolve(
        &self,
        path: &[&str],
    ) -> Result<sankasi_formula::Type, sankasi_formula::FormulaError> {
        self.0.get(&path.join(".")).cloned().ok_or_else(|| {
            sankasi_formula::FormulaError::TypeError(format!("unknown field {}", path.join(".")))
        })
    }
}

fn parse_type(name: &str) -> Option<sankasi_formula::Type> {
    Some(match name {
        "Int" => sankasi_formula::Type::Int,
        "Float" => sankasi_formula::Type::Float,
        "Text" => sankasi_formula::Type::Text,
        "Bool" => sankasi_formula::Type::Bool,
        "Date" => sankasi_formula::Type::Date,
        "DateTime" => sankasi_formula::Type::DateTime,
        "Null" => sankasi_formula::Type::Null,
        _ => return None,
    })
}

/// POST /api/core/formula/eval — compile, type-check and evaluate a formula
/// against a record. Type errors and unknown fields are 400s.
async fn formula_eval(axum::Json(body): axum::Json<FormulaEvalBody>) -> axum::response::Response {
    let mut fields = BTreeMap::new();
    for (k, v) in &body.fields {
        match parse_type(v) {
            Some(t) => {
                fields.insert(k.clone(), t);
            }
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": format!("unknown type {v} for field {k}")})),
                )
                    .into_response();
            }
        }
    }
    let resolver = MapResolver(fields);
    let expr = match sankasi_formula::compile(&body.source, &resolver) {
        Ok(e) => e,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": format!("compile error: {e}")})),
            )
                .into_response()
        }
    };
    match sankasi_formula::evaluate(&expr, &JsonRecord(&body.record)) {
        Ok(v) => (
            StatusCode::OK,
            Json(json!({
                "value": v.to_string(),
                "kind": match v {
                    sankasi_formula::Value::Int(_) => "Int",
                    sankasi_formula::Value::Float(_) => "Float",
                    sankasi_formula::Value::Text(_) => "Text",
                    sankasi_formula::Value::Bool(_) => "Bool",
                    sankasi_formula::Value::Date(_) => "Date",
                    sankasi_formula::Value::DateTime(_) => "DateTime",
                    sankasi_formula::Value::Null => "Null",
                },
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("eval error: {e}")})),
        )
            .into_response(),
    }
}

/// Idempotent DDL for the script trigger store (BL4860).
pub const TRIGGER_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS platform_script_trigger (
    id         UUID PRIMARY KEY,
    tenant_id  UUID NOT NULL,
    doc        JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_platform_script_trigger_tenant
    ON platform_script_trigger (tenant_id);
"#;

/// Apply the trigger schema. Idempotent, and guarded process-wide so
/// concurrent tests do not race the shared-schema DDL.
pub async fn ensure_trigger_schema(pool: &sqlx::PgPool) {
    static ONCE: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    ONCE.get_or_init(|| async {
        for stmt in TRIGGER_SCHEMA_SQL.split(';') {
            let trimmed = stmt.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed)
                    .execute(pool)
                    .await
                    .expect("trigger schema");
            }
        }
    })
    .await;
}

/// The core-crate HTTP surface (formula, script, jobs).
pub fn router(state: CoreState) -> Router {
    Router::new()
        .route("/api/core/formula/eval", post(formula_eval))
        .route("/api/core/triggers", post(post_trigger).get(list_triggers))
        .route("/api/core/triggers/:id/match", post(match_trigger))
        .route("/api/core/jobs", post(post_job).get(list_jobs))
        .route("/api/core/jobs/:id", get(get_job))
        .route("/api/core/jobs/:id/complete", post(complete_job))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// jobs: the platform_job queue (create / read / list / complete)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct JobBody {
    pub tenant_id: Uuid,
    pub kind: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(default)]
    pub priority: i16,
    #[serde(default = "default_max_attempts")]
    pub max_attempts: i32,
}

fn default_max_attempts() -> i32 {
    3
}

/// POST /api/core/jobs — enqueue a job through the shipped sankasi-jobs queue.
async fn post_job(
    State(state): State<CoreState>,
    axum::Json(body): axum::Json<JobBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if body.kind.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "kind is required"})),
        )
            .into_response();
    }
    let opts = sankasi_jobs::EnqueueOptions {
        priority: body.priority,
        max_attempts: body.max_attempts,
        ..Default::default()
    };
    match sankasi_jobs::enqueue(&pool, body.tenant_id, &body.kind, body.payload, opts).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// GET /api/core/jobs/:id — read one job.
async fn get_job(State(state): State<CoreState>, Path(id): Path<Uuid>) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_jobs::get(&pool, id).await {
        Ok(Some(job)) => Json(job).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "job not found"})),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// GET /api/core/jobs?tenant_id=... — list jobs for a tenant.
async fn list_jobs(
    State(state): State<CoreState>,
    Query(q): Query<std::collections::HashMap<String, Uuid>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = q.get("tenant_id") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "tenant_id query parameter is required"})),
        )
            .into_response();
    };
    match sankasi_jobs::list(&pool, *tenant_id, 100, 0).await {
        Ok(jobs) => Json(json!({"jobs": jobs})).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// POST /api/core/jobs/:id/complete — mark a job completed through
/// the shipped complete (cron reschedule aware).
async fn complete_job(
    State(state): State<CoreState>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_jobs::complete(&pool, id).await {
        Ok(()) => Json(json!({"completed": id})).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Tests — end-to-end: router oneshot.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4860_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn app(pool: Option<PgPool>) -> Router {
        router(CoreState::new(pool))
    }

    async fn post_json(
        app: &Router,
        uri: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(
                Request::post(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    /// End-to-end over the formula crate: compile + type-check + evaluate a
    /// discount formula (the business rule: line totals price * qty minus a
    /// percentage discount) through the HTTP surface.
    #[tokio::test]
    async fn bl4860_e2e_formula_eval_computes_discounted_total() {
        let app = app(None);
        let (status, body) = post_json(
            &app,
            "/api/core/formula/eval",
            json!({
                "source": "price * quantity * (100 - discount_pct) / 100",
                "record": {"price": 10, "quantity": 3, "discount_pct": 25},
                "fields": {"price": "Int", "quantity": "Int", "discount_pct": "Int"}
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "formula eval: {body}");
        assert_eq!(body["kind"], "Float");
        assert_eq!(body["value"], "22.5");
    }

    /// Business rule: a formula referencing an undeclared field is rejected
    /// by the type checker with 400, not silently evaluated.
    #[tokio::test]
    async fn bl4860_e2e_formula_unknown_field_is_400() {
        let app = app(None);
        let (status, body) = post_json(
            &app,
            "/api/core/formula/eval",
            json!({
                "source": "price * quantity",
                "record": {"price": 2},
                "fields": {"price": "Int"}
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "unknown field: {body}");
    }
}

// ---------------------------------------------------------------------------
// script: trigger objects (create / list / match)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct TriggerBody {
    pub trigger: sankasi_script::ScriptTrigger,
}

#[derive(Debug, Deserialize)]
pub struct TriggerMatchBody {
    pub event: sankasi_script::TriggerEvent,
    pub record: serde_json::Value,
}

/// POST /api/core/triggers — register a script trigger.
async fn post_trigger(
    State(state): State<CoreState>,
    axum::Json(body): axum::Json<TriggerBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if body.trigger.name.is_empty() || body.trigger.script_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "name and script_id are required"})),
        )
            .into_response();
    }
    let row = serde_json::to_value(&body.trigger).expect("serialize trigger");
    let res = sqlx::query(
        r#"INSERT INTO platform_script_trigger (id, tenant_id, doc) VALUES ($1, $2, $3)
           ON CONFLICT (id) DO UPDATE SET doc = EXCLUDED.doc, updated_at = now()"#,
    )
    .bind(Uuid::parse_str(&body.trigger.id).unwrap_or_else(|_| Uuid::new_v4()))
    .bind(Uuid::parse_str(&body.trigger.tenant_id).unwrap_or_else(|_| Uuid::new_v4()))
    .bind(&row)
    .execute(&pool)
    .await;
    match res {
        Ok(_) => (StatusCode::CREATED, Json(row)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// POST /api/core/triggers/:id/match — evaluate whether a record change
/// fires this trigger through the shipped ScriptTrigger::matches rule.
async fn match_trigger(
    State(state): State<CoreState>,
    Path(id): Path<Uuid>,
    axum::Json(body): axum::Json<TriggerMatchBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let doc: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT doc FROM platform_script_trigger WHERE id = $1")
            .bind(id)
            .fetch_optional(&pool)
            .await
            .expect("query trigger");
    let Some((doc,)) = doc else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "trigger not found"})),
        )
            .into_response();
    };
    let trigger: sankasi_script::ScriptTrigger =
        serde_json::from_value(doc).expect("deserialize trigger");
    let fired = trigger.matches(&body.event, &body.record);
    (StatusCode::OK, Json(json!({"fired": fired}))).into_response()
}

/// GET /api/core/triggers?tenant_id=... — list triggers for a tenant.
async fn list_triggers(
    State(state): State<CoreState>,
    Query(q): Query<std::collections::HashMap<String, Uuid>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = q.get("tenant_id") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "tenant_id query parameter is required"})),
        )
            .into_response();
    };
    let rows: Vec<(serde_json::Value,)> = sqlx::query_as(
        "SELECT doc FROM platform_script_trigger WHERE tenant_id = $1 ORDER BY created_at",
    )
    .bind(tenant_id)
    .fetch_all(&pool)
    .await
    .expect("list triggers");
    let triggers: Vec<serde_json::Value> = rows.into_iter().map(|(d,)| d).collect();
    (StatusCode::OK, Json(json!({"triggers": triggers}))).into_response()
}

#[cfg(test)]
mod bl4860_script_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn app(pool: Option<PgPool>) -> Router {
        router(CoreState::new(pool))
    }

    async fn post_json(
        app: &Router,
        uri: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(
                Request::post(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&body).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    async fn get_json(app: &Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    async fn test_pool() -> PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_test_password@localhost:5499/sankasi_test".into()
        });
        sqlx::PgPool::connect(&url).await.expect("connect test db")
    }

    /// End-to-end over the script crate: register a trigger through the HTTP
    /// surface, list it, and drive the shipped ScriptTrigger::matches rule
    /// through /api/core/triggers/:id/match (fires on after_insert with a
    /// matching field condition, does not fire for a different event).
    #[tokio::test]
    async fn bl4860_e2e_script_trigger_register_list_match() {
        let pool = test_pool().await;
        ensure_trigger_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let app = app(Some(pool.clone()));
        let id = Uuid::new_v4();

        let (status, body) = post_json(
            &app,
            "/api/core/triggers",
            json!({"trigger": {
                "id": id.to_string(),
                "tenant_id": tenant.to_string(),
                "name": "bl4860_status_trigger",
                "object": "case",
                "event": "after_insert",
                "script_id": "bl4860-script",
                "is_active": true,
                "conditions": [{"field": "status", "operator": "equals", "value": "Escalated"}]
            }}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "create trigger: {body}");

        let (status, body) =
            get_json(&app, &format!("/api/core/triggers?tenant_id={tenant}")).await;
        assert_eq!(status, StatusCode::OK, "list: {body}");
        assert_eq!(body["triggers"].as_array().map(|a| a.len()), Some(1));

        let (status, body) = post_json(
            &app,
            &format!("/api/core/triggers/{id}/match"),
            json!({"event": "after_insert", "record": {"status": "Escalated"}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "match: {body}");
        assert_eq!(body["fired"], true);

        let (status, body) = post_json(
            &app,
            &format!("/api/core/triggers/{id}/match"),
            json!({"event": "before_delete", "record": {"status": "Escalated"}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["fired"], false);
    }

    /// Business rule: a trigger whose conditions do not match the record
    /// stays silent, and an unknown trigger id is 404.
    #[tokio::test]
    async fn bl4860_e2e_script_trigger_condition_gates_and_404() {
        let pool = test_pool().await;
        ensure_trigger_schema(&pool).await;
        let app = app(Some(pool.clone()));
        let id = Uuid::new_v4();
        let tenant = Uuid::new_v4();
        let (status, _) = post_json(
            &app,
            "/api/core/triggers",
            json!({"trigger": {
                "id": id.to_string(), "tenant_id": tenant.to_string(),
                "name": "bl4860_gated", "object": "case", "event": "after_update",
                "script_id": "bl4860-script", "is_active": true,
                "conditions": [{"field": "priority", "operator": "equals", "value": "High"}]
            }}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);

        let (status, body) = post_json(
            &app,
            &format!("/api/core/triggers/{id}/match"),
            json!({"event": "after_update", "record": {"priority": "Low"}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["fired"], false);

        let (status, _) = post_json(
            &app,
            "/api/core/triggers/00000000-0000-0000-0000-000000000000/match",
            json!({"event": "after_update", "record": {}}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}

#[cfg(test)]
mod bl4860_jobs_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn app(pool: Option<PgPool>) -> Router {
        router(CoreState::new(pool))
    }

    async fn post_json(
        app: &Router,
        uri: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(
                Request::post(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    async fn get_json(app: &Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    async fn test_pool() -> PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_test_password@localhost:5499/sankasi_test".into()
        });
        sqlx::PgPool::connect(&url).await.expect("connect test db")
    }

    /// End-to-end over the jobs crate: enqueue through POST /api/core/jobs,
    /// read it back through GET /api/core/jobs/:id, list it per tenant, and
    /// complete it — a full queue round trip through the HTTP surface.
    #[tokio::test]
    async fn bl4860_e2e_jobs_enqueue_read_list_complete() {
        let pool = test_pool().await;
        sankasi_jobs::schema::apply(&pool)
            .await
            .expect("job schema");
        let app = app(Some(pool.clone()));
        let tenant = Uuid::new_v4();

        let (status, body) = post_json(
            &app,
            "/api/core/jobs",
            json!({
                "tenant_id": tenant,
                "kind": "bl4860.report_build",
                "payload": {"report": "weekly"},
                "priority": 5
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "enqueue: {body}");
        let id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

        let (status, body) = get_json(&app, &format!("/api/core/jobs/{id}")).await;
        assert_eq!(status, StatusCode::OK, "read: {body}");
        assert_eq!(body["status"], "pending");
        assert_eq!(body["kind"], "bl4860.report_build");
        assert_eq!(body["priority"], 5);

        let (status, body) = get_json(&app, &format!("/api/core/jobs?tenant_id={tenant}")).await;
        assert_eq!(status, StatusCode::OK, "list: {body}");
        assert_eq!(body["jobs"].as_array().map(|a| a.len()), Some(1));

        let (status, body) =
            post_json(&app, &format!("/api/core/jobs/{id}/complete"), json!({})).await;
        assert_eq!(status, StatusCode::OK, "complete: {body}");

        let (status, body) = get_json(&app, &format!("/api/core/jobs/{id}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "completed");
    }

    /// Business rules: an empty kind is rejected with 400, and an unknown
    /// job id reads back as 404.
    #[tokio::test]
    async fn bl4860_e2e_jobs_empty_kind_400_and_unknown_404() {
        let pool = test_pool().await;
        sankasi_jobs::schema::apply(&pool)
            .await
            .expect("job schema");
        let app = app(Some(pool.clone()));

        let (status, _) = post_json(
            &app,
            "/api/core/jobs",
            json!({
                "tenant_id": Uuid::new_v4(),
                "kind": ""
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) =
            get_json(&app, "/api/core/jobs/00000000-0000-0000-0000-000000000000").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
