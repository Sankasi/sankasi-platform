//! BL4856: HTTP endpoints for the core platform crates (auth login-policy, audit chain, flow) — formula/script-triggers/jobs live in core_api.rs (BL4860).
//!
//! Serves the main objects of sankasi-auth (login policy evaluation),
//! sankasi-audit (append + chain verify), sankasi-flow (definition validate +
//! execute), sankasi-formula (evaluate), and sankasi-jobs (enqueue + read)
//! over JSON, backed by the real Postgres pool via `sankasi_db::testutil`
//! pools in the e2e tests. Mounted under /api/core by the server binary.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use crate::rest::{current_session, require_pool};
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/core/auth/login-policy/evaluate", post(evaluate_login_policy))
        .route("/core/audit/events", post(append_audit_event))
        .route("/core/audit/verify", get(verify_audit_chain))
        .route("/core/flow/validate", post(validate_flow))
        .route("/core/flow/execute", post(execute_flow))
}

fn error(status: StatusCode, msg: impl std::fmt::Display) -> Response {
    (status, Json(serde_json::json!({ "error": msg.to_string() }))).into_response()
}
// ---------------------------------------------------------------------------
// sankasi-auth: login policy evaluation
// ---------------------------------------------------------------------------

/// POST /api/core/auth/login-policy/evaluate — evaluate an attempt against
/// the caller's tenant's stored login policies.
#[derive(Debug, Deserialize)]
pub struct EvaluatePolicyRequest {
    pub ip_address: String,
    pub mfa_verified: bool,
}

async fn evaluate_login_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EvaluatePolicyRequest>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    #[derive(sqlx::FromRow)]
    struct PolicyRow {
        id: Uuid,
        ip_ranges: serde_json::Value,
        allowed_hours: serde_json::Value,
        mfa_required: bool,
        is_active: bool,
    }
    let rows: Vec<PolicyRow> = match sqlx::query_as(
        "SELECT id, ip_ranges, allowed_hours, mfa_required, is_active \
         FROM auth_login_policies WHERE tenant_id = $1",
    )
    .bind(info.tenant_id)
    .fetch_all(&pool)
    .await
    {
        Ok(rows) => rows,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let policies: Vec<sankasi_auth::LoginPolicy> = rows
        .into_iter()
        .map(|row| sankasi_auth::LoginPolicy {
            id: row.id,
            tenant_id: info.tenant_id,
            name: String::new(),
            ip_ranges: serde_json::from_value(row.ip_ranges).unwrap_or_default(),
            allowed_hours: serde_json::from_value(row.allowed_hours).unwrap_or_default(),
            mfa_required: row.mfa_required,
            is_active: row.is_active,
            created_at: chrono::Utc::now(),
        })
        .collect();
    let attempt = sankasi_auth::LoginAttempt {
        user_id: info.user_id,
        ip_address: req.ip_address,
        timestamp: chrono::Utc::now(),
        mfa_verified: req.mfa_verified,
    };
    let result = sankasi_auth::evaluate_login_policy(&policies, &attempt);
    Json(serde_json::json!({
        "allowed": result.allowed,
        "reason": result.reason,
        "matched_policy_id": result.matched_policy_id,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// sankasi-audit: append + verify
// ---------------------------------------------------------------------------

/// POST /api/core/audit/events — append one audit event to the tenant chain.
#[derive(Debug, Deserialize)]
pub struct AuditEventRequest {
    pub action: String,
    pub entity: String,
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub before_json: Option<serde_json::Value>,
    #[serde(default)]
    pub after_json: Option<serde_json::Value>,
}

async fn append_audit_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AuditEventRequest>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let input = sankasi_audit::AuditEventInput {
        tenant_id: info.tenant_id,
        actor_id: info.user_id,
        action: req.action,
        entity: req.entity,
        entity_id: req.entity_id,
        before_json: req.before_json,
        after_json: req.after_json,
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match sankasi_audit::append(&mut tx, &input).await {
        Ok((id, seq)) => {
            if let Err(e) = tx.commit().await {
                return error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            Json(serde_json::json!({ "id": id, "seq": seq })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// GET /api/core/audit/verify — verify the tenant's hash chain integrity.
async fn verify_audit_chain(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    match sankasi_audit::verify(&pool, info.tenant_id).await {
        Ok(count) => Json(serde_json::json!({ "valid": true, "events": count })).into_response(),
        Err(e) => Json(serde_json::json!({ "valid": false, "error": e.to_string() }))
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// sankasi-flow: validate + execute a flow definition
// ---------------------------------------------------------------------------

/// POST /api/core/flow/validate — parse and validate a flow definition.
async fn validate_flow(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(flow): Json<sankasi_flow::model::FlowDefinition>,
) -> Response {
    if let Err(r) = current_session(&state, &headers) { return r; }
    let problems = validate_flow_definition(&flow);
    if problems.is_empty() {
        Json(serde_json::json!({ "valid": true, "steps": flow.steps.len() })).into_response()
    } else {
        Json(serde_json::json!({ "valid": false, "problems": problems })).into_response()
    }
}

fn validate_flow_definition(flow: &sankasi_flow::model::FlowDefinition) -> Vec<String> {
    let mut problems = Vec::new();
    if flow.id.trim().is_empty() {
        problems.push("flow id must not be empty".to_string());
    }
    if flow.name.trim().is_empty() {
        problems.push("flow name must not be empty".to_string());
    }
    if flow.steps.is_empty() {
        problems.push("flow must have at least one step".to_string());
    }
    problems
}

/// POST /api/core/flow/execute — execute a flow definition against a record
/// stored in the object engine. The trigger record is loaded from and written
/// back to the real database via the object engine, then the interpreter runs.
#[derive(Debug, Deserialize)]
pub struct ExecuteFlowRequest {
    pub flow: sankasi_flow::model::FlowDefinition,
    pub object: String,
    pub record_id: Uuid,
}

async fn execute_flow(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ExecuteFlowRequest>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let problems = validate_flow_definition(&req.flow);
    if !problems.is_empty() {
        return error(StatusCode::BAD_REQUEST, problems.join("; "));
    }
    // Load the triggering record through the shipped object engine.
    let record = match sankasi_core::object_engine::get_record(
        &pool,
        info.tenant_id,
        &req.object,
        req.record_id,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return error(StatusCode::NOT_FOUND, e),
    };
    struct EngineStore<'a> {
        pool: &'a sqlx::PgPool,
        tenant_id: Uuid,
    }
    #[async_trait::async_trait]
    impl sankasi_flow::interpreter::RecordStore for EngineStore<'_> {
        async fn get(&self, object: &str, id: &str) -> Result<Option<serde_json::Value>, String> {
            let id: Uuid = id.parse().map_err(|e| format!("bad record id: {e}"))?;
            sankasi_core::object_engine::get_record(self.pool, self.tenant_id, object, id)
                .await
                .map(serde_json::Value::Object)
                .map(Some)
                .map_err(|e| e.to_string())
        }
        async fn create(&self, object: &str, data: serde_json::Value) -> Result<String, String> {
            let map = match data {
                serde_json::Value::Object(m) => m,
                other => return Err(format!("record data must be an object, got {other}")),
            };
            let id = sankasi_core::object_engine::create_record(
                self.pool,
                self.tenant_id,
                object,
                &map,
                None,
            )
            .await
            .map_err(|e| e.to_string())?;
            Ok(id.to_string())
        }
        async fn update(&self, object: &str, id: &str, data: serde_json::Value) -> Result<(), String> {
            let id: Uuid = id.parse().map_err(|e| format!("bad record id: {e}"))?;
            let map = match data {
                serde_json::Value::Object(m) => m,
                other => return Err(format!("record data must be an object, got {other}")),
            };
            sankasi_core::object_engine::update_record(self.pool, self.tenant_id, object, id, &map, None)
                .await
                .map_err(|e| e.to_string())
        }
        async fn delete(&self, object: &str, id: &str) -> Result<(), String> {
            let id: Uuid = id.parse().map_err(|e| format!("bad record id: {e}"))?;
            sankasi_core::object_engine::delete_record(self.pool, self.tenant_id, object, id)
                .await
                .map_err(|e| e.to_string())
        }
    }
    let store = EngineStore { pool: &pool, tenant_id: info.tenant_id };
    let ctx = sankasi_flow::interpreter::FlowContext {
        tenant_id: info.tenant_id.to_string(),
        user_id: info.user_id.to_string(),
        record_object: req.object.clone(),
        record_id: req.record_id.to_string(),
        record_data: serde_json::Value::Object(record),
    };
    let interpreter = sankasi_flow::interpreter::FlowInterpreter::new(store);
    match interpreter.execute(&req.flow, ctx).await {
        Ok(result) => Json(serde_json::json!({
            "success": result.success,
            "step_results": result
                .step_results
                .iter()
                .map(|s| serde_json::json!({
                    "step_id": s.step_id,
                    "success": s.success,
                    "error": s.error,
                    "iterations": s.iterations,
                }))
                .collect::<Vec<_>>(),
            "final_record_data": result.final_record_data,
            "errors": result.errors,
        }))
        .into_response(),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

// ---------------------------------------------------------------------------
// Tests: end-to-end over the router against real Postgres (BL4856)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4856_tests {
    use super::*;
    use axum::body::Body;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    fn test_state(pool: sqlx::PgPool) -> AppState {
        AppState {
            script_runtime: Arc::new(
                sankasi_script::ScriptRuntime::new(sankasi_script::ScriptLimits::default())
                    .expect("runtime"),
            ),
            pool: Some(pool),
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn full_app(state: AppState) -> axum::Router {
        axum::Router::new()
            .nest("/api", crate::rest::router().merge(router()))
            .with_state(state)
    }


    /// Seed the security + object-engine schemas, a tenant, a user and the
    /// CRM standard objects; return (tenant_id, user_id, password). Uses a
    /// unique email so parallel test processes do not collide.
    async fn seed_db(pool: &sqlx::PgPool) -> (Uuid, Uuid, String, String) {
        use argon2::password_hash::{SaltString};
        use argon2::{Argon2, PasswordHasher};

        sankasi_core::security::setup_security_schema(pool)
            .await
            .expect("security schema");
        sankasi_core::object_engine::setup_object_engine_schema(pool)
            .await
            .expect("object engine schema");
        for stmt in sankasi_auth::CREATE_AUTH_TABLES_SQL.split(";") {
            let s = stmt.trim();
            if !s.is_empty() {
                sqlx::query(s).execute(pool).await.expect("auth tables");
            }
        }
        sankasi_jobs::schema::apply(pool).await.expect("jobs schema");

        let (tenant_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone)
             VALUES ('BL4856 Tenant', 'us', 'USD', 'UTC') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("tenant");

        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        let hash = Argon2::default()
            .hash_password(b"s3cret-pass", &salt)
            .expect("hash")
            .to_string();
        let email = format!("bl4856-{}@sankasi.test", Uuid::new_v4().simple());
        let (user_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ($1, $2) RETURNING id",
        )
        .bind(&email)
        .bind(&hash)
        .fetch_one(pool)
        .await
        .expect("user");

        let (profile_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_profile (tenant_id, api_name, label) VALUES ($1, 'sales', 'Sales') RETURNING id",
        )
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .expect("profile");

        sqlx::query(
            "INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)",
        )
        .bind(user_id)
        .bind(tenant_id)
        .bind(profile_id)
        .execute(pool)
        .await
        .expect("membership");

        sankasi_crm::seed_standard_objects(pool, tenant_id)
            .await
            .expect("seed crm objects");

        (tenant_id, user_id, email, "s3cret-pass".to_string())
    }

    /// Seed the shared auth/audit/jobs/objects schema plus a tenant and user
    /// with a session, reusing the web REST seeding (login + token).
    async fn seed_and_login(app: &axum::Router, pool: &sqlx::PgPool) -> (Uuid, String) {
        let (tenant_id, _user_id, email, password) = seed_db(pool).await;
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": email, "password": password }).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        (tenant_id, body.get("session_token").or_else(|| body.get("token")).and_then(|v| v.as_str()).expect("token").to_string())
    }

    use axum::http::{Request, StatusCode};

    async fn post_json(app: &axum::Router, token: &str, uri: &str, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, body)
    }

    async fn get_json(app: &axum::Router, token: &str, uri: &str) -> (StatusCode, serde_json::Value) {
        let req = Request::builder()
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, body)
    }

    #[tokio::test]
    async fn bl4856_auth_login_policy_evaluate_endpoint_answers() {
        if std::env::var("DATABASE_URL").is_err() {
            return; // DB tests need a Postgres; skipped without one
        }
        let pool = sankasi_db::testutil::test_pool().await;
        let app = full_app(test_state(pool.clone()));
        let (_tenant_id, token) = seed_and_login(&app, &pool).await;
        // One explicit policy for the tenant: office hours only, no MFA needed.
        sqlx::query(
            "INSERT INTO auth_login_policies (id, tenant_id, name, ip_ranges, allowed_hours, mfa_required, is_active) \
             VALUES ($1, $2, 'office', $3, $4, false, true)",
        )
        .bind(Uuid::new_v4())
        .bind(_tenant_id)
        .bind(serde_json::json!([{ "start_ip": "10.0.0.0", "end_ip": "10.255.255.255" }]))
        .bind(serde_json::json!([]))
        .execute(&pool)
        .await
        .expect("policy");
        let (status, body) = post_json(
            &app,
            &token,
            "/api/core/auth/login-policy/evaluate",
            serde_json::json!({ "ip_address": "10.1.2.3", "mfa_verified": false }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["allowed"], true, "in-range IP must be allowed: {body}");
        let (status, body) = post_json(
            &app,
            &token,
            "/api/core/auth/login-policy/evaluate",
            serde_json::json!({ "ip_address": "203.0.113.9", "mfa_verified": false }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["allowed"], false, "out-of-range IP must be denied: {body}");
    }

    #[tokio::test]
    async fn bl4856_audit_append_and_verify_chain_e2e() {
        if std::env::var("DATABASE_URL").is_err() {
            return;
        }
        let pool = sankasi_db::testutil::test_pool().await;
        let app = full_app(test_state(pool.clone()));
        let (_tenant_id, token) = seed_and_login(&app, &pool).await;
        for i in 0..3 {
            let (status, body) = post_json(
                &app,
                &token,
                "/api/core/audit/events",
                serde_json::json!({ "action": "update", "entity": "account", "entity_id": format!("row-{i}"), "after_json": { "n": i } }),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "append must succeed: {body}");
        }
        let (status, body) = get_json(&app, &token, "/api/core/audit/verify").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["valid"], true, "chain of 3 must verify: {body}");
        assert_eq!(body["events"], 3);
    }

    #[tokio::test]
    async fn bl4856_flow_validate_and_execute_e2e() {
        if std::env::var("DATABASE_URL").is_err() {
            return;
        }
        let pool = sankasi_db::testutil::test_pool().await;
        let app = full_app(test_state(pool.clone()));
        let (tenant_id, token) = seed_and_login(&app, &pool).await;
        let flow = serde_json::json!({
            "id": "bl4856-flow",
            "name": "BL4856 e2e flow",
            "trigger": { "kind": "record_created", "object": "account" },
            "steps": [
                { "id": "s1", "kind": { "type": "assignment", "target": "stage", "value": "qualified" } },
            ],
        });
        let (status, body) = post_json(&app, &token, "/api/core/flow/validate", flow.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["valid"], true, "valid flow must validate: {body}");
        // Execute against a real account record via the object engine.
        let mut record = serde_json::Map::new();
        record.insert("name".to_string(), serde_json::json!("BL4856 Co"));
        record.insert("account_type".to_string(), serde_json::json!("prospect"));
        let record_id = sankasi_core::object_engine::create_record(
            &pool,
            tenant_id,
            "account",
            &record,
            None,
        )
        .await
        .expect("seed account record");
        let (status, body) = post_json(
            &app,
            &token,
            "/api/core/flow/execute",
            serde_json::json!({ "flow": flow, "object": "account", "record_id": record_id }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "execute must succeed: {body}");
        assert_eq!(body["success"], true);
    }


}
