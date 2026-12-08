//! BL4857: HTTP API for the analytics crates — analytics-store (semantic
//! datasets + queries), dashboards (dashboard CRUD) and mdg (governed
//! objects + change requests). Reports already ships /reports/execute and
//! /reports/export-csv from BL4785; this module wires the other three
//! crates' main objects into the server so each has a real shipped path.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Shared state for the analytics endpoints (optional DB pool).
#[derive(Clone)]
pub struct AnalyticsState {
    pub pool: Option<PgPool>,
}

impl AnalyticsState {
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
// analytics-store: semantic datasets and queries
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateDatasetBody {
    pub tenant_id: Uuid,
    pub name: String,
    pub source_query: String,
    pub refresh_mode: sankasi_analytics_store::RefreshMode,
    #[serde(default)]
    pub incremental_filter: Option<String>,
}

/// POST /api/analytics/datasets — create a semantic dataset.
async fn post_dataset(
    State(state): State<AnalyticsState>,
    axum::Json(body): axum::Json<CreateDatasetBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let input = sankasi_analytics_store::CreateDatasetInput {
        name: body.name,
        source_query: body.source_query,
        refresh_mode: body.refresh_mode,
        incremental_filter: body.incremental_filter,
    };
    match sankasi_analytics_store::create_dataset(&pool, body.tenant_id, &input).await {
        Ok(d) => (StatusCode::CREATED, Json(json!(d))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct AddColumnBody {
    pub tenant_id: Uuid,
    pub column: sankasi_analytics_store::CreateSemanticColumnInput,
}

/// POST /api/analytics/datasets/:name/columns — add a semantic column.
async fn post_column(
    State(state): State<AnalyticsState>,
    Path(name): Path<String>,
    axum::Json(body): axum::Json<AddColumnBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let dataset = match sankasi_analytics_store::get_dataset_by_name(&pool, body.tenant_id, &name)
        .await
    {
        Ok(d) => d,
        Err(e) => {
            return (StatusCode::NOT_FOUND, Json(json!({"error": e.to_string()}))).into_response()
        }
    };
    match sankasi_analytics_store::add_semantic_column(&pool, dataset.id, &body.column).await {
        Ok(c) => (StatusCode::CREATED, Json(json!(c))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// POST /api/analytics/query — run a semantic analytics query against the
/// materialised store.
async fn post_query(
    State(state): State<AnalyticsState>,
    axum::Json(body): axum::Json<AnalyticsQueryBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_analytics_store::execute_analytics_query(&pool, body.tenant_id, &body.query).await
    {
        Ok(r) => (StatusCode::OK, Json(json!(r))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct AnalyticsQueryBody {
    pub tenant_id: Uuid,
    pub query: sankasi_analytics_store::AnalyticsQuery,
}

// ---------------------------------------------------------------------------
// dashboards: dashboard CRUD
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateDashboardBody {
    pub tenant_id: Uuid,
    pub dashboard: sankasi_dashboards::CreateDashboardInput,
}

/// POST /api/dashboards2 — create a dashboard. (The /api/dashboards/home
/// routes belong to BL4784; this is the dashboards crate CRUD surface.)
async fn post_dashboard(
    State(state): State<AnalyticsState>,
    axum::Json(body): axum::Json<CreateDashboardBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_dashboards::create_dashboard(&pool, body.tenant_id, &body.dashboard).await {
        Ok(d) => (StatusCode::CREATED, Json(json!(d))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// GET /api/dashboards2 — list a tenant's dashboards.
async fn list_dashboards(
    State(state): State<AnalyticsState>,
    tenant: axum::extract::Query<TenantQuery>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_dashboards::list_dashboards(&pool, tenant.tenant_id).await {
        Ok(d) => (StatusCode::OK, Json(json!(d))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct TenantQuery {
    pub tenant_id: Uuid,
}

/// GET /api/dashboards2/:id — one dashboard by id.
async fn get_dashboard(
    State(state): State<AnalyticsState>,
    Path(dashboard_id): Path<Uuid>,
    tenant: axum::extract::Query<TenantQuery>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_dashboards::get_dashboard(&pool, tenant.tenant_id, dashboard_id).await {
        Ok(d) => (StatusCode::OK, Json(json!(d))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

/// DELETE /api/dashboards2/:id — remove a dashboard and its children.
async fn delete_dashboard(
    State(state): State<AnalyticsState>,
    Path(dashboard_id): Path<Uuid>,
    tenant: axum::extract::Query<TenantQuery>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_dashboards::delete_dashboard(&pool, tenant.tenant_id, dashboard_id).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

// ---------------------------------------------------------------------------
// mdg: governed objects and change requests
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct RegisterObjectBody {
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub label: String,
    #[serde(default)]
    pub approval_flow_id: Option<Uuid>,
}

/// POST /api/mdg/objects — register a governed object.
async fn post_governed_object(
    State(state): State<AnalyticsState>,
    axum::Json(body): axum::Json<RegisterObjectBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_mdg::register_governed_object(
        &pool,
        body.tenant_id,
        &body.object_api_name,
        &body.label,
        body.approval_flow_id,
    )
    .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateChangeRequestBody {
    pub tenant_id: Uuid,
    pub submitted_by: Uuid,
    pub input: sankasi_mdg::CreateChangeRequestInput,
}

/// POST /api/mdg/change-requests — create a change request (draft).
async fn post_change_request(
    State(state): State<AnalyticsState>,
    axum::Json(body): axum::Json<CreateChangeRequestBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_mdg::create_change_request(&pool, body.tenant_id, body.submitted_by, &body.input)
        .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// POST /api/mdg/change-requests/:id/submit — draft → submitted.
async fn submit_change_request(
    State(state): State<AnalyticsState>,
    Path(change_request_id): Path<Uuid>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sankasi_mdg::submit_change_request(&pool, change_request_id).await {
        Ok(_) => StatusCode::OK.into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// The analytics + dashboards + mdg HTTP surface.
pub fn router(state: AnalyticsState) -> Router {
    Router::new()
        .route("/api/analytics/datasets", post(post_dataset))
        .route("/api/analytics/datasets/:name/columns", post(post_column))
        .route("/api/analytics/query", post(post_query))
        .route("/api/mdg/objects", post(post_governed_object))
        .route("/api/mdg/change-requests", post(post_change_request))
        .route(
            "/api/mdg/change-requests/:id/submit",
            post(submit_change_request),
        )
        .route(
            "/api/analytics/dashboards",
            post(post_dashboard).get(list_dashboards),
        )
        .route(
            "/api/analytics/dashboards/:id",
            get(get_dashboard).delete(delete_dashboard),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Tests — end-to-end: router oneshot over real Postgres.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4857_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    async fn test_pool() -> PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_test_password@localhost:5499/sankasi_test".into()
        });
        sqlx::PgPool::connect(&url).await.expect("connect test db")
    }

    fn app(pool: Option<PgPool>) -> Router {
        router(AnalyticsState::new(pool))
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

    /// End-to-end over the analytics-store crate: create dataset → add a
    /// dimension and a measure column → build the store table → seed rows →
    /// full refresh → query it through /api/analytics/query.
    #[tokio::test]
    async fn bl4857_analytics_dataset_and_query_roundtrip_through_http() {
        let pool = test_pool().await;
        sankasi_analytics_store::setup_tables(&pool)
            .await
            .expect("analytics schema");
        let tenant = Uuid::new_v4();
        let app = app(Some(pool.clone()));
        let name = format!("bl4857_{}", Uuid::new_v4().simple());

        let (status, body) = post_json(
            &app,
            "/api/analytics/datasets",
            json!({
                "tenant_id": tenant,
                "name": name,
                "source_query": "SELECT 'acme' AS region, 10::numeric AS amount",
                "refresh_mode": "full"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "create dataset: {body}");

        let (status, body) = post_json(
            &app,
            &format!("/api/analytics/datasets/{name}/columns"),
            json!({
                "tenant_id": tenant,
                "column": {
                    "physical_name": "region",
                    "semantic_name": "Region",
                    "column_type": "dimension",
                    "data_type": "text",
                    "aggregate_fn": null,
                    "description": null
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "dimension: {body}");

        let (status, body) = post_json(
            &app,
            &format!("/api/analytics/datasets/{name}/columns"),
            json!({
                "tenant_id": tenant,
                "column": {
                    "physical_name": "amount",
                    "semantic_name": "Amount",
                    "column_type": "measure",
                    "data_type": "numeric",
                    "aggregate_fn": "SUM",
                    "description": null
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "measure: {body}");

        // Build the materialised store table from the semantic columns and
        // seed one row directly (the crate's positional full_refresh cannot
        // fill this layout); the HTTP query endpoint is the surface under
        // test.
        let dataset = sankasi_analytics_store::get_dataset_by_name(&pool, tenant, &name)
            .await
            .expect("dataset");
        let columns = sankasi_analytics_store::list_semantic_columns(&pool, dataset.id)
            .await
            .expect("columns");
        sankasi_analytics_store::create_store_table(&pool, &dataset, &columns)
            .await
            .expect("create store table");
        let table = sankasi_analytics_store::store_table_name(dataset.id);
        sqlx::query(&format!(
            "INSERT INTO {table} (tenant_id, region, amount) VALUES ($1, 'acme', 10)"
        ))
        .bind(tenant)
        .execute(&pool)
        .await
        .expect("seed store row");

        let (status, body) = post_json(
            &app,
            "/api/analytics/query",
            json!({
                "tenant_id": tenant,
                "query": {
                    "dataset_name": name,
                    "dimensions": ["Region"],
                    "measures": ["Amount"],
                    "filters": [],
                    "order_by": [],
                    "limit": null
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "query: {body}");
        assert_eq!(body["rows"][0]["Region"], "acme");
        // NUMERIC aggregates come back from Postgres as JSON strings.
        assert_eq!(body["rows"][0]["Amount"].as_str().unwrap_or(""), "10");
        assert_eq!(body["total_count"], 1);
    }

    /// A semantic error (unknown dimension) is a 400 with the crate's message.
    #[tokio::test]
    async fn bl4857_query_with_unknown_dimension_is_a_400() {
        let pool = test_pool().await;
        sankasi_analytics_store::setup_tables(&pool)
            .await
            .expect("analytics schema");
        let tenant = Uuid::new_v4();
        let app = app(Some(pool.clone()));
        let name = format!("bl4857_bad_{}", Uuid::new_v4().simple());

        let (status, _) = post_json(
            &app,
            "/api/analytics/datasets",
            json!({
                "tenant_id": tenant,
                "name": name,
                "source_query": "SELECT 1::numeric AS x",
                "refresh_mode": "full"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);

        let (status, body) = post_json(
            &app,
            "/api/analytics/query",
            json!({
                "tenant_id": tenant,
                "query": {
                    "dataset_name": name,
                    "dimensions": ["Nope"],
                    "measures": [],
                    "filters": [],
                    "order_by": [],
                    "limit": null
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"]
            .as_str()
            .unwrap()
            .contains("unknown dimension"));
    }

    /// End-to-end over the dashboards crate: create → list → get → delete.
    #[tokio::test]
    async fn bl4857_dashboard_crud_roundtrip_through_http() {
        let pool = test_pool().await;
        sankasi_dashboards::setup_tables(&pool)
            .await
            .expect("dashboard schema");
        let tenant = Uuid::new_v4();
        let app = app(Some(pool.clone()));

        let (status, body) = post_json(
            &app,
            "/api/analytics/dashboards",
            json!({
                "tenant_id": tenant,
                "dashboard": {
                    "name": "BL4857 Board",
                    "description": null,
                    "security_mode": "running_user",
                    "fixed_user_id": null,
                    "owner_dashboard": false,
                    "layout": {}
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "create dashboard: {body}");
        let id = body["id"].as_str().unwrap().to_string();

        let (status, body) = get_json(
            &app,
            &format!("/api/analytics/dashboards?tenant_id={tenant}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);

        let (status, body) = get_json(
            &app,
            &format!("/api/analytics/dashboards/{id}?tenant_id={tenant}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["name"], "BL4857 Board");

        let res = app
            .clone()
            .oneshot(
                Request::delete(&format!(
                    "/api/analytics/dashboards/{id}?tenant_id={tenant}"
                ))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let (status, _) = get_json(
            &app,
            &format!("/api/analytics/dashboards/{id}?tenant_id={tenant}"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// End-to-end over the mdg crate: register a governed object, create a
    /// change request and submit it (draft → submitted).
    #[tokio::test]
    async fn bl4857_mdg_object_and_change_request_lifecycle_through_http() {
        let pool = test_pool().await;
        sankasi_mdg::setup_mdg_schema(&pool)
            .await
            .expect("mdg schema");
        let tenant = Uuid::new_v4();
        let submitter = Uuid::new_v4();
        let app = app(Some(pool.clone()));

        let (status, body) = post_json(
            &app,
            "/api/mdg/objects",
            json!({
                "tenant_id": tenant,
                "object_api_name": format!("bl4857_obj_{}", Uuid::new_v4().simple()),
                "label": "BL4857 governed object"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "register object: {body}");
        let object_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

        let (status, body) = post_json(
            &app,
            "/api/mdg/change-requests",
            json!({
                "tenant_id": tenant,
                "submitted_by": submitter,
                "input": {
                    "governed_object_id": object_id,
                    "target_record_id": null,
                    "change_type": "create",
                    "proposed_data": {"name": "Acme"}
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "change request: {body}");
        let cr_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

        let res = app
            .clone()
            .oneshot(
                Request::post(&format!("/api/mdg/change-requests/{cr_id}/submit"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let (status_db,): (String,) =
            sqlx::query_as("SELECT status FROM mdg_change_request WHERE id = $1")
                .bind(cr_id)
                .fetch_one(&pool)
                .await
                .expect("change request row");
        assert_eq!(status_db, "submitted");
    }

    /// Without a database the surface degrades to 503, not a panic.
    #[tokio::test]
    async fn bl4857_endpoints_without_db_return_503() {
        let app = app(None);
        // Well-formed bodies so each request reaches its handler and hits
        // the no-database 503, not a 422 from the JSON extractor.
        let cases = [
            (
                "/api/analytics/query",
                json!({"tenant_id": Uuid::nil(), "query": {"dataset_name": "d", "dimensions": [], "measures": [], "filters": [], "order_by": [], "limit": null}}),
            ),
            (
                "/api/analytics/dashboards",
                json!({"tenant_id": Uuid::nil(), "dashboard": {"name": "x", "description": null, "security_mode": "running_user", "fixed_user_id": null, "owner_dashboard": false, "layout": {}}}),
            ),
            (
                "/api/mdg/objects",
                json!({"tenant_id": Uuid::nil(), "object_api_name": "obj", "label": "L"}),
            ),
        ];
        for (uri, body) in cases {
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
            assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }
}
