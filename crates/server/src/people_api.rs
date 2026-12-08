//! BL4855: People HTTP API — end-to-end routes for the remaining people
//! crates that had no HTTP surface. HR (BL4781) and projects (BL4782)
//! already expose routes; recruiting and performance-learning did not.
//! Recruiting endpoints call the shipped sankasi-recruiting operations
//! (requisition lifecycle, postings, applications) against Postgres;
//! performance-learning endpoints write goals through the crate's own
//! validation helpers and run the certification-expiry job, also on
//! Postgres. Merged into the shipped server router under /api/people.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// Shared state for the people endpoints.
#[derive(Clone)]
pub struct PeopleState {
    pub pool: Option<PgPool>,
}

impl PeopleState {
    pub fn new(pool: Option<PgPool>) -> Self {
        Self { pool }
    }
}

fn db_or_503(pool: &Option<PgPool>) -> Result<PgPool, axum::response::Response> {
    pool.clone().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "database not configured; set DATABASE_URL"})),
        )
            .into_response()
    })
}

fn err(status: StatusCode, e: impl std::fmt::Display) -> axum::response::Response {
    (status, Json(json!({"error": e.to_string()}))).into_response()
}

// ---------------------------------------------------------------------------
// Recruiting
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ListParams {
    pub tenant_id: Uuid,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRequisitionInput {
    pub tenant_id: Uuid,
    pub requisition_number: String,
    pub position_id: Uuid,
    pub department_id: Uuid,
    pub hiring_manager_id: Uuid,
    #[serde(default = "default_headcount")]
    pub headcount: i32,
    #[serde(default = "default_priority")]
    pub priority: String,
    pub created_by: Uuid,
}

fn default_headcount() -> i32 {
    1
}
fn default_priority() -> String {
    "medium".into()
}

/// POST /api/people/recruiting/requisitions — create a draft requisition.
pub async fn create_requisition(
    State(state): State<PeopleState>,
    Json(input): Json<CreateRequisitionInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let priority = match sankasi_recruiting::RequisitionPriority::from_str(&input.priority) {
        Ok(p) => p,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    match sankasi_recruiting::create_requisition(
        &pool,
        input.tenant_id,
        input.requisition_number.trim(),
        input.position_id,
        input.department_id,
        input.hiring_manager_id,
        input.headcount,
        priority,
        input.created_by,
    )
    .await
    {
        Ok(r) => (StatusCode::CREATED, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

/// GET /api/people/recruiting/requisitions?tenant_id=… — list requisitions.
pub async fn list_requisitions(
    State(state): State<PeopleState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    match sankasi_recruiting::list_requisitions(&pool, params.tenant_id, params.status.as_deref())
        .await
    {
        Ok(rows) => (StatusCode::OK, Json(json!({"records": rows, "total": rows.len()})))
            .into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// POST /api/people/recruiting/requisitions/:id/submit — draft -> pending_approval.
pub async fn submit_requisition(
    State(state): State<PeopleState>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Some(tenant_id) = body.get("tenant_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok()) else {
        return err(StatusCode::BAD_REQUEST, "tenant_id is required");
    };
    match sankasi_recruiting::submit_requisition_approval(&pool, id, tenant_id).await {
        Ok(r) => (StatusCode::OK, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, e),
    }
}

/// POST /api/people/recruiting/requisitions/:id/approve — pending_approval -> approved.
pub async fn approve_requisition(
    State(state): State<PeopleState>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Some(tenant_id) = body.get("tenant_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok()) else {
        return err(StatusCode::BAD_REQUEST, "tenant_id is required");
    };
    match sankasi_recruiting::approve_requisition(&pool, id, tenant_id).await {
        Ok(r) => (StatusCode::OK, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreatePostingInput {
    pub tenant_id: Uuid,
    pub requisition_id: Uuid,
    pub title: String,
    pub description: String,
    #[serde(default = "default_employment_type")]
    pub employment_type: String,
}

fn default_employment_type() -> String {
    "full_time".into()
}

/// POST /api/people/recruiting/postings — create a posting from an approved requisition.
pub async fn create_posting(
    State(state): State<PeopleState>,
    Json(input): Json<CreatePostingInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let employment_type = match sankasi_recruiting::EmploymentType::from_str(&input.employment_type) {
        Ok(t) => t,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    match sankasi_recruiting::create_job_posting(
        &pool,
        input.tenant_id,
        input.requisition_id,
        &input.title,
        &input.description,
        employment_type,
    )
    .await
    {
        Ok(r) => (StatusCode::CREATED, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

/// POST /api/people/recruiting/postings/:id/publish — publish a posting.
pub async fn publish_posting(
    State(state): State<PeopleState>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Some(tenant_id) = body.get("tenant_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok()) else {
        return err(StatusCode::BAD_REQUEST, "tenant_id is required");
    };
    match sankasi_recruiting::publish_job_posting(&pool, id, tenant_id).await {
        Ok(r) => (StatusCode::OK, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::NOT_FOUND, e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ApplyInput {
    pub tenant_id: Uuid,
    pub job_posting_id: Uuid,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub country_pack: String,
}

fn default_source() -> String {
    "portal".into()
}

/// POST /api/people/recruiting/applicants — apply to a published posting.
pub async fn apply_to_posting(
    State(state): State<PeopleState>,
    Json(input): Json<ApplyInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let source = match sankasi_recruiting::ApplicationSource::from_str(&input.source) {
        Ok(s) => s,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    match sankasi_recruiting::apply_to_posting(
        &pool,
        input.tenant_id,
        input.job_posting_id,
        &input.first_name,
        &input.last_name,
        &input.email,
        source,
        &input.country_pack,
    )
    .await
    {
        Ok(r) => (StatusCode::CREATED, Json(json!(r))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

// ---------------------------------------------------------------------------
// Performance & Learning
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateGoalInput {
    pub tenant_id: Uuid,
    pub name: String,
    pub employee_id: Uuid,
    pub goal_type: String,
    pub measurement: String,
    pub target_value: Option<f64>,
    pub start_date: String,
    pub end_date: String,
    pub parent_goal_type: Option<String>,
}

/// POST /api/people/pl/goals — insert a goal through the crate's validation
/// helpers (goal parent rules, percentage target range) into the pl_goal
/// table the crate ships.
pub async fn create_goal(
    State(state): State<PeopleState>,
    Json(input): Json<CreateGoalInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = sankasi_performance_learning::validate_goal_parent(&input.goal_type, input.parent_goal_type.as_deref()) {
        return err(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = sankasi_performance_learning::validate_percentage_target(&input.measurement, input.target_value) {
        return err(StatusCode::BAD_REQUEST, e);
    }
    if input.name.trim().is_empty() {
        return err(StatusCode::BAD_REQUEST, "name is required");
    }
    let start = match chrono::NaiveDate::parse_from_str(&input.start_date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => return err(StatusCode::BAD_REQUEST, "start_date must be YYYY-MM-DD"),
    };
    let end = match chrono::NaiveDate::parse_from_str(&input.end_date, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => return err(StatusCode::BAD_REQUEST, "end_date must be YYYY-MM-DD"),
    };
    let row = sqlx::query(
        "INSERT INTO pl_goal (tenant_id, name, employee_id, goal_type, measurement, target_value, start_date, end_date, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'not_started') RETURNING id",
    )
    .bind(input.tenant_id)
    .bind(input.name.trim())
    .bind(input.employee_id)
    .bind(&input.goal_type)
    .bind(&input.measurement)
    .bind(input.target_value)
    .bind(start)
    .bind(end)
    .fetch_one(&pool)
    .await;
    match row {
        Ok(r) => {
            let id: Uuid = r.get("id");
            (StatusCode::CREATED, Json(json!({"id": id}))).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("insert goal failed: {e}")),
    }
}

#[derive(Debug, Deserialize)]
pub struct ExpiryJobParams {
    pub tenant_id: Uuid,
}

/// POST /api/people/pl/certification-expiry-job — run the shipped
/// certification-expiry job for a tenant and report the transitioned rows.
pub async fn run_expiry_job(
    State(state): State<PeopleState>,
    Query(params): Query<ExpiryJobParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e,
    };
    match sankasi_performance_learning::run_certification_expiry_job(&pool, params.tenant_id).await {
        Ok(n) => (StatusCode::OK, Json(json!({"transitioned": n}))).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4855 people router, merged into the shipped server under /api/people.
pub fn router(state: PeopleState) -> Router {
    Router::new()
        .route(
            "/api/people/recruiting/requisitions",
            get(list_requisitions).post(create_requisition),
        )
        .route("/api/people/recruiting/requisitions/:id/submit", post(submit_requisition))
        .route("/api/people/recruiting/requisitions/:id/approve", post(approve_requisition))
        .route("/api/people/recruiting/postings", post(create_posting))
        .route("/api/people/recruiting/postings/:id/publish", post(publish_posting))
        .route("/api/people/recruiting/applicants", post(apply_to_posting))
        .route("/api/people/pl/goals", post(create_goal))
        .route("/api/people/pl/certification-expiry-job", post(run_expiry_job))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// BL4855 end-to-end tests: the api router driven through tower oneshot
// against real Postgres via sankasi-db testutil's per-process schema pool.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4855_tests {
    use super::*;
    use sqlx::Row;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    async fn test_app() -> (Router, PgPool) {
        let pool = sankasi_db::testutil::test_pool().await;
        // Ship each crate's own schema into the test process's schema.
        sqlx::raw_sql(sankasi_recruiting::schema_sql())
            .execute(&pool)
            .await
            .expect("recruiting schema");
        sankasi_performance_learning::setup_schema(&pool)
            .await
            .expect("pl schema");
        (router(PeopleState::new(Some(pool.clone()))), pool)
    }

    async fn json_of(resp: axum::response::Response) -> serde_json::Value {
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&body).expect("json body")
    }

    async fn post_json(app: &Router, uri: &str, body: serde_json::Value) -> (axum::http::StatusCode, serde_json::Value) {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        (status, json_of(resp).await)
    }

    async fn get_json(app: &Router, uri: &str) -> (axum::http::StatusCode, serde_json::Value) {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        (status, json_of(resp).await)
    }

    /// BL4855: the full recruiting requisition -> posting -> applicant
    /// lifecycle over HTTP against real Postgres. Draft is created, cannot
    /// yet host a posting, is submitted then approved, and only then does the
    /// posting create succeed; publishing it makes it accept an application
    /// and reject a duplicate from the same email.
    #[tokio::test]
    async fn bl4855_recruiting_requisition_to_application_e2e() {
        let (app, pool) = test_app().await;
        let tenant = Uuid::new_v4();
        let tag = tenant.simple().to_string()[..8].to_string();

        // 1. Create a draft requisition.
        let (status, body) = post_json(
            &app,
            "/api/people/recruiting/requisitions",
            json!({
                "tenant_id": tenant,
                "requisition_number": format!("REQ-{tag}"),
                "position_id": Uuid::new_v4(),
                "department_id": Uuid::new_v4(),
                "hiring_manager_id": Uuid::new_v4(),
                "headcount": 2,
                "priority": "high",
                "created_by": Uuid::new_v4(),
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "create requisition: {body}");
        let req_id = body["id"].as_str().unwrap().to_string();
        assert_eq!(body["status"], "draft");
        assert_eq!(body["priority"], "high");

        // 2. A posting cannot be created from a draft requisition.
        let (status, body) = post_json(
            &app,
            "/api/people/recruiting/postings",
            json!({
                "tenant_id": tenant,
                "requisition_id": req_id,
                "title": "Senior Engineer",
                "description": "Build the platform",
                "employment_type": "full_time",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "posting from draft must fail: {body}");

        // 3. Submit then approve the requisition over HTTP.
        let (status, body) = post_json(
            &app,
            &format!("/api/people/recruiting/requisitions/{req_id}/submit"),
            json!({"tenant_id": tenant}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "submit: {body}");
        assert_eq!(body["status"], "pending_approval");

        let (status, body) = post_json(
            &app,
            &format!("/api/people/recruiting/requisitions/{req_id}/approve"),
            json!({"tenant_id": tenant}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "approve: {body}");
        assert_eq!(body["status"], "approved");

        // 4. Now the posting can be created and published.
        let (status, body) = post_json(
            &app,
            "/api/people/recruiting/postings",
            json!({
                "tenant_id": tenant,
                "requisition_id": req_id,
                "title": "Senior Engineer",
                "description": "Build the platform",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "posting after approval: {body}");
        let posting_id = body["id"].as_str().unwrap().to_string();
        assert_eq!(body["is_published"], false);

        let (status, body) = post_json(
            &app,
            &format!("/api/people/recruiting/postings/{posting_id}/publish"),
            json!({"tenant_id": tenant}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "publish: {body}");
        assert_eq!(body["is_published"], true);

        // 5. A candidate applies; a duplicate application is rejected.
        let email = format!("cand-{tag}@example.com");
        let apply = json!({
            "tenant_id": tenant,
            "job_posting_id": posting_id,
            "first_name": "Ada",
            "last_name": "Lovelace",
            "email": email,
            "source": "portal",
        });
        let (status, body) = post_json(&app, "/api/people/recruiting/applicants", apply.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "apply: {body}");
        assert_eq!(body["status"], "applied");
        let applicant_id = body["id"].as_str().unwrap().to_string();
        assert!(!applicant_id.is_empty());

        let (status, _) = post_json(&app, "/api/people/recruiting/applicants", apply).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "duplicate application must fail");

        // 6. The list endpoint sees the requisition with its final status.
        let (status, body) = get_json(
            &app,
            &format!("/api/people/recruiting/requisitions?tenant_id={tenant}&status=approved"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["total"], 1, "list filter finds the approved requisition: {body}");
        assert_eq!(body["records"][0]["id"], req_id);
    }

    /// BL4855: the performance-learning surface — goals inserted over HTTP
    /// carry the crate's validation rules (key_result needs an objective
    /// parent, percentage target within 0..=100) and land in the pl_goal
    /// table the crate ships; the shipped certification-expiry job runs
    /// through its endpoint and transitions seeded certification rows.
    #[tokio::test]
    async fn bl4855_performance_learning_goals_and_expiry_job_e2e() {
        let (app, pool) = test_app().await;
        let tenant = Uuid::new_v4();
        let emp = Uuid::new_v4();

        // 1. A key_result without an objective parent is rejected by the
        //    crate's own validation surfaced through HTTP.
        let (status, body) = post_json(
            &app,
            "/api/people/pl/goals",
            json!({
                "tenant_id": tenant,
                "name": "Ship BL4855",
                "employee_id": emp,
                "goal_type": "key_result",
                "measurement": "percentage",
                "target_value": 100.0,
                "start_date": "2026-12-01",
                "end_date": "2026-12-31",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "key_result needs parent: {body}");

        // 2. An out-of-range percentage target is rejected.
        let (status, _) = post_json(
            &app,
            "/api/people/pl/goals",
            json!({
                "tenant_id": tenant,
                "name": "Ship BL4855",
                "employee_id": emp,
                "goal_type": "objective",
                "measurement": "percentage",
                "target_value": 150.0,
                "start_date": "2026-12-01",
                "end_date": "2026-12-31",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "percentage >100 must fail");

        // 3. A valid objective is created and lands in the shipped table.
        let (status, body) = post_json(
            &app,
            "/api/people/pl/goals",
            json!({
                "tenant_id": tenant,
                "name": "Grow recruiting funnel",
                "employee_id": emp,
                "goal_type": "objective",
                "measurement": "percentage",
                "target_value": 80.0,
                "start_date": "2026-12-01",
                "end_date": "2026-12-31",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "objective created: {body}");
        let goal_id = body["id"].as_str().unwrap().to_string();

        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM pl_goal WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(Uuid::parse_str(&goal_id).unwrap())
        .fetch_one(&pool)
        .await
        .expect("goal row in shipped pl_goal table");
        assert_eq!(count, 1, "the HTTP-created goal exists in pl_goal");

        // 4. Seed certifications through the shipped schema on the router's
        //    tables (same process schema via testutil) and run the expiry
        //    job through its HTTP endpoint.
        let cert = sqlx::query(
            "INSERT INTO pl_certification (tenant_id, name, validity_months, reminder_days_before) VALUES ($1, 'Safety', 12, 30) RETURNING id",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .expect("cert");
        let cert_id: Uuid = cert.get("id");
        sqlx::query(
            "INSERT INTO pl_employee_certification (tenant_id, employee_id, certification_id, issued_at, expires_at, status)
             VALUES ($1, $2, $3, '2025-01-01', '2025-06-30', 'active')",
        )
        .bind(tenant)
        .bind(emp)
        .bind(cert_id)
        .execute(&pool)
        .await
        .expect("seed expired employee certification");

        let (status, body) = post_json(
            &app,
            &format!("/api/people/pl/certification-expiry-job?tenant_id={tenant}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "expiry job: {body}");
        assert_eq!(body["transitioned"], 1, "the expired certification transitioned");
    }
}
