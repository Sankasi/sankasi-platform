//! BL4777: REST API for the web CRM client — authentication (argon2 password
//! verification with in-memory sessions), object metadata and record CRUD over
//! the object engine, with optional substring search on record lists.
//!
//! All routes are mounted under `/api` by the server binary so the web client's
//! `API_BASE = '/api'` paths resolve against this shipped code.

use argon2::password_hash::PasswordVerifier;
use argon2::Argon2;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

/// An authenticated web session. Stored in-memory keyed by bearer token;
/// sessions do not survive a server restart (re-login required).
#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub created_at: String,
    pub tenant_id: Uuid,
    /// BL4776: the label of the membership's profile (the user's role) in the session's tenant.
    pub profile: Option<String>,
}

pub(crate) fn unauthorized(msg: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": msg })),
    )
        .into_response()
}

fn error_response(status: StatusCode, msg: String) -> Response {
    (status, Json(serde_json::json!({ "error": msg }))).into_response()
}

fn extract_token(headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    value.strip_prefix("Bearer ").map(|s| s.to_string())
}

/// Resolve the bearer token to a session, or an unauthorized response.
pub(crate) fn current_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<SessionInfo, Response> {
    let token = extract_token(headers).ok_or_else(|| unauthorized("missing bearer token"))?;
    let sessions = state.sessions.lock().expect("session lock");
    sessions
        .get(&token)
        .cloned()
        .ok_or_else(|| unauthorized("invalid or expired session"))
}

/// Map an object-engine error to an HTTP response.
pub(crate) fn engine_error(e: sankasi_core::object_engine::ObjectEngineError) -> Response {
    use sankasi_core::object_engine::ObjectEngineError as E;
    match e {
        E::ObjectNotFound(_) | E::InvalidTableName(_) => {
            error_response(StatusCode::NOT_FOUND, e.to_string())
        }
        E::Validation(_) | E::FieldNotFound(_) | E::DuplicateField(_) | E::LimitExceeded(_) => {
            error_response(StatusCode::BAD_REQUEST, e.to_string())
        }
        E::Db(_) => error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub(crate) fn require_pool(state: &AppState) -> Result<sqlx::PgPool, Response> {
    state.pool.clone().ok_or_else(|| {
        error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "database not configured; set DATABASE_URL".to_string(),
        )
    })
}

// ---------------------------------------------------------------------------
// Auth handlers
// ---------------------------------------------------------------------------

/// Request body for POST /api/auth/login.
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

/// POST /api/auth/login — verify the argon2 password hash, open a session and
/// return the user plus their first tenant membership.
pub async fn login(State(state): State<AppState>, Json(req): Json<LoginRequest>) -> Response {
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let row: Option<(Uuid, String, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as("SELECT id, password_hash, created_at FROM platform_user WHERE email = $1")
            .bind(&req.email)
            .fetch_optional(&pool)
            .await
            .unwrap_or(None);

    let (user_id, password_hash, created_at) = match row {
        Some(r) => r,
        None => return unauthorized("invalid email or password"),
    };

    let parsed = match argon2::password_hash::PasswordHash::new(&password_hash) {
        Ok(p) => p,
        Err(_) => return unauthorized("invalid email or password"),
    };
    if Argon2::default()
        .verify_password(req.password.as_bytes(), &parsed)
        .is_err()
    {
        return unauthorized("invalid email or password");
    }

    let membership: Option<(Uuid,)> = sqlx::query_as(
        "SELECT tenant_id FROM platform_membership WHERE user_id = $1 ORDER BY created_at LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    let tenant_id = match membership {
        Some((t,)) => t,
        None => {
            return error_response(
                StatusCode::FORBIDDEN,
                "user has no tenant membership".to_string(),
            )
        }
    };

    let display_name = req
        .email
        .split('@')
        .next()
        .unwrap_or(&req.email)
        .to_string();
    // BL4776: the user's role is their membership's profile label in this tenant.
    let profile: Option<(String,)> = sqlx::query_as(
        "SELECT p.label FROM platform_membership m
         JOIN platform_profile p ON p.id = m.profile_id
         WHERE m.user_id = $1 AND m.tenant_id = $2
         ORDER BY m.created_at LIMIT 1",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let profile_label = profile.map(|(l,)| l);
    let info = SessionInfo {
        user_id,
        email: req.email.clone(),
        display_name: display_name.clone(),
        created_at: created_at.to_rfc3339(),
        tenant_id,
        profile: profile_label.clone(),
    };
    let token = Uuid::new_v4().to_string();
    state
        .sessions
        .lock()
        .expect("session lock")
        .insert(token.clone(), info.clone());

    Json(serde_json::json!({
        "user": {
            "id": info.user_id,
            "email": info.email,
            "display_name": info.display_name,
            "is_active": true,
            "created_at": info.created_at,
            "profile": info.profile,
        },
        "session_token": token,
        "tenant_id": tenant_id,
    }))
    .into_response()
}

/// POST /api/auth/logout — drop the caller's session.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Ok(info) = current_session(&state, &headers) {
        let mut sessions = state.sessions.lock().expect("session lock");
        sessions.retain(|_, s| s.user_id != info.user_id || s.email != info.email);
    }
    StatusCode::NO_CONTENT.into_response()
}

/// GET /api/auth/me — the authenticated user's identity.
pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    // BL4776: the profile (role) of this session's tenant membership, looked up live so a
    // switched tenant reports the right role even without a DB-backed session rewrite.
    let profile = match require_pool(&state) {
        Ok(pool) => sqlx::query_as::<_, (String,)>(
            "SELECT p.label FROM platform_membership m
             JOIN platform_profile p ON p.id = m.profile_id
             WHERE m.user_id = $1 AND m.tenant_id = $2
             ORDER BY m.created_at LIMIT 1",
        )
        .bind(info.user_id)
        .bind(info.tenant_id)
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten()
        .map(|(l,)| l)
        .or_else(|| info.profile.clone()),
        Err(_) => info.profile.clone(),
    };
    Json(serde_json::json!({
        "id": info.user_id,
        "email": info.email,
        "display_name": info.display_name,
        "is_active": true,
        "created_at": info.created_at,
        "profile": profile,
    }))
    .into_response()
}

/// GET /api/auth/tenants — tenants the user is a member of.
pub async fn tenants(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let rows: Vec<(Uuid, String, String, String, String)> = sqlx::query_as(
        "SELECT t.id, t.name, t.country_pack, t.base_currency, t.timezone
         FROM tenant t
         JOIN platform_membership m ON m.tenant_id = t.id
         WHERE m.user_id = $1 ORDER BY t.name",
    )
    .bind(info.user_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    let list: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, name, country_pack, base_currency, time_zone)| {
            serde_json::json!({
                "id": id,
                "name": name,
                // tenant table has no slug column; derive one from the name
                "slug": name.to_lowercase().replace(" ", "-"),
                "country_pack": country_pack,
                "base_currency": base_currency,
                "time_zone": time_zone,
            })
        })
        .collect();
    Json(list).into_response()
}

/// Request body for POST /api/auth/switch-tenant.
#[derive(Debug, Deserialize)]
pub struct SwitchTenantRequest {
    pub tenant_id: Uuid,
}

/// POST /api/auth/switch-tenant — issue a fresh session scoped to another
/// tenant the user belongs to.
pub async fn switch_tenant(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SwitchTenantRequest>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let member: Option<(Uuid,)> = sqlx::query_as(
        "SELECT tenant_id FROM platform_membership WHERE user_id = $1 AND tenant_id = $2",
    )
    .bind(info.user_id)
    .bind(req.tenant_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    if member.is_none() {
        return error_response(
            StatusCode::FORBIDDEN,
            "not a member of that tenant".to_string(),
        );
    }

    // BL4776: the role follows the tenant - resolve the new membership's profile.
    let new_profile: Option<String> = match require_pool(&state) {
        Ok(pool) => sqlx::query_as::<_, (String,)>(
            "SELECT p.label FROM platform_membership m
             JOIN platform_profile p ON p.id = m.profile_id
             WHERE m.user_id = $1 AND m.tenant_id = $2
             ORDER BY m.created_at LIMIT 1",
        )
        .bind(info.user_id)
        .bind(req.tenant_id)
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten()
        .map(|(l,)| l),
        Err(_) => None,
    };
    let token = Uuid::new_v4().to_string();
    let mut new_session = info.clone();
    new_session.tenant_id = req.tenant_id;
    new_session.profile = new_profile.clone();
    state
        .sessions
        .lock()
        .expect("session lock")
        .insert(token.clone(), new_session);

    Json(serde_json::json!({
        "tenant_id": req.tenant_id,
        "role_name": new_profile.unwrap_or_else(|| "member".to_string()),
        "session_token": token,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Object metadata + record CRUD handlers
// ---------------------------------------------------------------------------

/// GET /api/objects — active object definitions for the session's tenant.
pub async fn list_objects(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match sankasi_core::object_engine::list_objects(&pool, info.tenant_id).await {
        Ok(objs) => Json(objs).into_response(),
        Err(e) => engine_error(e),
    }
}

/// GET /api/objects/:object/fields — field registry for one object.
pub async fn get_fields(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(object): Path<String>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match sankasi_core::object_engine::list_fields(&pool, info.tenant_id, &object).await {
        Ok(fields) => Json(fields).into_response(),
        Err(e) => engine_error(e),
    }
}

/// Query parameters for record listing.
#[derive(Debug, Deserialize)]
pub struct ListRecordsQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    /// BL4777: optional case-insensitive substring search across record values.
    pub q: Option<String>,
}

fn matches_query(record: &serde_json::Map<String, serde_json::Value>, q: &str) -> bool {
    q.to_lowercase().is_empty()
        || record.values().any(|v| {
            v.as_str()
                .map(|s| s.to_lowercase().contains(&q.to_lowercase()))
                .unwrap_or(false)
        })
}

/// GET /api/objects/:object/records?page=&page_size=&q= — one page of records
/// with the total count, optionally filtered by a substring search.
pub async fn list_records(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(object): Path<String>,
    Query(params): Query<ListRecordsQuery>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let page = params.page.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(25).clamp(1, 200);
    let offset = (page - 1) * page_size;

    match sankasi_core::object_engine::list_records(
        &pool,
        info.tenant_id,
        &object,
        None,
        false,
        page_size as i32,
        offset,
    )
    .await
    {
        Ok((records, total)) => {
            let q = params.q.unwrap_or_default();
            let items: Vec<serde_json::Value> = records
                .into_iter()
                .filter(|(_, data)| matches_query(data, &q))
                .map(|(id, data)| {
                    let mut map = data;
                    map.insert("id".to_string(), serde_json::Value::String(id.to_string()));
                    serde_json::Value::Object(map)
                })
                .collect();
            Json(serde_json::json!({
                "records": items,
                "total": total,
                "page": page,
                "page_size": page_size,
            }))
            .into_response()
        }
        Err(e) => engine_error(e),
    }
}

/// GET /api/objects/:object/records/:id — one record with its id.
pub async fn get_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((object, record_id)): Path<(String, Uuid)>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match sankasi_core::object_engine::get_record(&pool, info.tenant_id, &object, record_id).await {
        Ok(mut data) => {
            data.insert(
                "id".to_string(),
                serde_json::Value::String(record_id.to_string()),
            );
            Json(serde_json::Value::Object(data)).into_response()
        }
        Err(e) => engine_error(e),
    }
}

/// POST /api/objects/:object/records — create a record; returns 201 with the
/// new id.
pub async fn create_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(object): Path<String>,
    Json(data): Json<serde_json::Map<String, serde_json::Value>>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match sankasi_core::object_engine::create_record(
        &pool,
        info.tenant_id,
        &object,
        &data,
        Some(info.user_id),
    )
    .await
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "id": id.to_string() })),
        )
            .into_response(),
        Err(e) => engine_error(e),
    }
}

/// PATCH /api/objects/:object/records/:id — merge fields into a record.
pub async fn update_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((object, record_id)): Path<(String, Uuid)>,
    Json(data): Json<serde_json::Map<String, serde_json::Value>>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(resp) => return resp,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match sankasi_core::object_engine::update_record(
        &pool,
        info.tenant_id,
        &object,
        record_id,
        &data,
        Some(info.user_id),
    )
    .await
    {
        Ok(()) => Json(serde_json::json!({ "updated": true })).into_response(),
        Err(e) => engine_error(e),
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// Build the REST sub-router (state not yet applied; nest under `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/tenants", get(tenants))
        .route("/auth/switch-tenant", post(switch_tenant))
        .route("/objects", get(list_objects))
        .route("/objects/:object/fields", get(get_fields))
        .route("/objects/:object/records", get(list_records))
        .route(
            "/objects/:object/records/:record_id",
            get(get_record).patch(update_record),
        )
        .route("/objects/:object/records", post(create_record))
}

// ---------------------------------------------------------------------------
// Tests (BL4777) — real shipped path against Postgres
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    use argon2::password_hash::{PasswordHasher, SaltString};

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
        axum::Router::new().nest("/api", router()).with_state(state)
    }

    async fn seed_db(pool: &sqlx::PgPool) -> (Uuid, Uuid, String) {
        sankasi_core::security::setup_security_schema(pool)
            .await
            .expect("security schema");
        sankasi_core::object_engine::setup_object_engine_schema(pool)
            .await
            .expect("object engine schema");

        let (tenant_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone)
             VALUES ('BL4777 Tenant', 'us', 'USD', 'UTC') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("tenant");

        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        let hash = Argon2::default()
            .hash_password(b"s3cret-pass", &salt)
            .expect("hash")
            .to_string();
        let (user_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ($1, $2) RETURNING id",
        )
        .bind("bl4777@sankasi.test")
        .bind(hash)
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

        // Seed CRM standard objects (account, contact, opportunity, task, event, …)
        sankasi_crm::seed_standard_objects(pool, tenant_id)
            .await
            .expect("seed crm objects");

        (tenant_id, user_id, "s3cret-pass".to_string())
    }

    async fn login_token(app: &axum::Router) -> String {
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": "bl4777@sankasi.test", "password": "s3cret-pass" })
                    .to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "login should succeed");
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        body["session_token"].as_str().expect("token").to_string()
    }

    fn authed_request(
        _app: &axum::Router,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<serde_json::Value>,
    ) -> axum::http::Request<Body> {
        let builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"));
        match body {
            Some(b) => builder
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4777_login_rejects_wrong_password(pool: sqlx::PgPool) {
        let state = test_state(pool.clone());
        seed_db(&pool).await;
        let app = full_app(state);
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": "bl4777@sankasi.test", "password": "wrong" })
                    .to_string(),
            ))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test(migrations = false)]
    async fn bl4777_login_me_and_records_roundtrip(pool: sqlx::PgPool) {
        let state = test_state(pool.clone());
        seed_db(&pool).await;
        let app = full_app(state);
        let token = login_token(&app).await;

        // /auth/me resolves the session
        let resp = app
            .clone()
            .oneshot(authed_request(&app, "GET", "/api/auth/me", &token, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let me: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(me["email"], "bl4777@sankasi.test");

        // object metadata lists seeded CRM objects
        let resp = app
            .clone()
            .oneshot(authed_request(&app, "GET", "/api/objects", &token, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let objects: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        assert!(
            objects.iter().any(|o| o["api_name"] == "account"),
            "account object seeded"
        );

        // create an account through the REST path
        let resp = app
            .clone()
            .oneshot(
                authed_request(
                    &app,
                    "POST",
                    "/api/objects/account/records",
                    &token,
                    Some(serde_json::json!({ "name": "Acme BL4777", "industry": "tech", "account_type": "prospect" })),
                ),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let record_id = created["id"].as_str().expect("record id").to_string();

        // list records — the new account appears with its id
        let resp = app
            .clone()
            .oneshot(authed_request(
                &app,
                "GET",
                "/api/objects/account/records",
                &token,
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let list: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(list["records"]
            .as_array()
            .expect("records")
            .iter()
            .any(|r| r["id"] == record_id));

        // search matches the created record
        let resp = app
            .clone()
            .oneshot(authed_request(
                &app,
                "GET",
                "/api/objects/account/records?q=acme%20bl4777",
                &token,
                None,
            ))
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let list: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(list["records"].as_array().expect("records").len(), 1);

        // patch the record
        let resp = app
            .clone()
            .oneshot(authed_request(
                &app,
                "PATCH",
                &format!("/api/objects/account/records/{record_id}"),
                &token,
                Some(serde_json::json!({ "industry": "manufacturing" })),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // BL4776: login and /auth/me report the membership profile label as the user's role.
    #[sqlx::test(migrations = false)]
    async fn bl4776_login_and_me_report_the_membership_profile(pool: sqlx::PgPool) {
        let state = test_state(pool.clone());
        seed_db(&pool).await;
        let app = full_app(state);
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": "bl4777@sankasi.test", "password": "s3cret-pass" })
                    .to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["user"]["profile"].as_str(), Some("Sales"), "login reports the profile as the role");
        let token = body["session_token"].as_str().expect("token").to_string();

        let resp = app
            .clone()
            .oneshot(authed_request(&app, "GET", "/api/auth/me", &token, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["profile"].as_str(), Some("Sales"), "me reports the live profile");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4777_requests_without_token_are_unauthorized(pool: sqlx::PgPool) {
        let state = test_state(pool.clone());
        seed_db(&pool).await;
        let app = full_app(state);
        let req = Request::builder()
            .uri("/api/objects/account/records")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // Silence unused-helper warning: authed_request is shared across tests.
    #[allow(unused)]
    fn _assert_send<T: Send>(_t: T) {}
}
