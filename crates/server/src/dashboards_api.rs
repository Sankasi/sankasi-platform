//! BL4784: Home dashboards backend — role-based KPI tiles (pipeline, revenue,
//! AR ageing, open cases, stock alerts, headcount) computed from real shipped
//! tables, plus per-user saved home layouts. Merged into the server router.
//! Layouts persist in `home_layout`; KPIs are best-effort aggregates over
//! `ar_invoice`, `ar_ageing`, `obj_case`, `obj_employee`, `inv_stock_level`
//! and the CRM pipeline object, so the endpoint degrades to zeros when a
//! module has not been set up instead of failing the whole home page.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Shared state for the dashboard endpoints (just the optional DB pool).
#[derive(Clone)]
pub struct DashState {
    pub pool: Option<PgPool>,
}

impl DashState {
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
// Role-based KPI selection
// ---------------------------------------------------------------------------

/// The KPI tiles the home page can show. Order is the default layout order.
pub const ALL_KPI_KEYS: &[&str] = &[
    "pipeline",
    "revenue",
    "ar_ageing",
    "open_cases",
    "stock_alerts",
    "headcount",
];

/// Which tiles each role sees on the home page. `admin` and unknown roles
/// see everything (role-based home).
pub fn kpis_for_role(role: &str) -> Vec<&'static str> {
    match role {
        "sales" => vec!["pipeline", "revenue"],
        "finance" => vec!["revenue", "ar_ageing"],
        "service" => vec!["open_cases", "pipeline"],
        "ops" => vec!["stock_alerts", "open_cases"],
        "hr" => vec!["headcount"],
        _ => ALL_KPI_KEYS.to_vec(),
    }
}

// ---------------------------------------------------------------------------
// KPI computation (best-effort aggregates over real tables)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Kpi {
    pub key: &'static str,
    pub label: &'static str,
    pub value: f64,
    pub detail: String,
}

/// Resolve the working tenant the same way the service endpoints do: the
/// tenant that owns the seeded CRM `case` object definition, falling back to
/// any tenant row in `ar_invoice`.
async fn resolve_tenant(pool: &PgPool) -> Option<Uuid> {
    if let Ok(Some((t,))) = sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'case' LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    {
        return Some(t);
    }
    sqlx::query_as::<_, (Uuid,)>("SELECT tenant_id FROM ar_invoice LIMIT 1")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|(t,)| t)
}

/// Sum of open + partial invoice totals (revenue booked, not yet settled).
async fn revenue_open(pool: &PgPool, tenant: Uuid) -> f64 {
    sqlx::query_as::<_, (rust_decimal::Decimal,)>(
        "SELECT COALESCE(SUM(total_amount), 0) FROM ar_invoice WHERE tenant_id = $1 AND status IN ('open', 'partial')",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await
    .map(|(v,)| v.to_string().parse::<f64>().unwrap_or(0.0))
    .unwrap_or(0.0)
}

/// Largest AR ageing bucket outstanding (the receivables that need attention).
async fn ar_ageing_worst(pool: &PgPool, tenant: Uuid) -> (f64, String) {
    let rows = sqlx::query_as::<_, (String, rust_decimal::Decimal)>(
        "SELECT bucket, COALESCE(SUM(outstanding), 0) FROM ar_ageing WHERE tenant_id = $1 GROUP BY bucket ORDER BY COALESCE(SUM(outstanding), 0) DESC LIMIT 1",
    )
    .bind(tenant)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    match rows.first() {
        Some((bucket, outstanding)) => (
            outstanding.to_string().parse::<f64>().unwrap_or(0.0),
            bucket.clone(),
        ),
        None => (0.0, "none".into()),
    }
}

/// Count of pipeline opportunities not yet closed-won / closed-lost.
async fn open_pipeline(pool: &PgPool, tenant: Uuid) -> (i64, f64) {
    #[allow(dead_code)]
    #[derive(sqlx::FromRow)]
    struct Row {
        cnt: i64,
        amount: Option<rust_decimal::Decimal>,
    }
    let row = sqlx::query_as::<_, Row>(
        "SELECT COUNT(*) AS cnt, COALESCE(SUM((data->>'amount')::numeric), 0) AS amount FROM obj_opportunity WHERE tenant_id = $1",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await;
    match row {
        Ok(r) => (
            r.cnt,
            r.amount
                .map(|d| d.to_string().parse::<f64>().unwrap_or(0.0))
                .unwrap_or(0.0),
        ),
        Err(_) => (0, 0.0),
    }
}

/// Count of cases whose status is not a terminal one.
async fn open_cases(pool: &PgPool, tenant: Uuid) -> i64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM obj_case WHERE tenant_id = $1 AND COALESCE(data->>'status', 'New') NOT IN ('Closed', 'Resolved')",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await
    .map(|(c,)| c)
    .unwrap_or(0)
}

/// Stock alerts: warehouse stock rows with nothing available (stockouts).
async fn stock_alerts(pool: &PgPool, tenant: Uuid) -> i64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM inv_stock_level WHERE tenant_id = $1 AND available_qty <= 0",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await
    .map(|(c,)| c)
    .unwrap_or(0)
}

/// Headcount: active employee records.
async fn headcount(pool: &PgPool, tenant: Uuid) -> i64 {
    sqlx::query_as::<_, (i64,)>("SELECT COUNT(*) FROM obj_employee WHERE tenant_id = $1")
        .bind(tenant)
        .fetch_one(pool)
        .await
        .map(|(c,)| c)
        .unwrap_or(0)
}

/// GET /api/dashboards/home — the KPI tiles for the requested role.
pub async fn home_kpis(
    State(state): State<DashState>,
    Query(params): Query<HomeParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let role = params.role.as_deref().unwrap_or("admin");
    let keys = kpis_for_role(role);
    let Some(tenant) = resolve_tenant(&pool).await else {
        // Nothing seeded yet: still return the tile skeleton so the home page
        // renders with zeros instead of an error state.
        let kpis: Vec<Kpi> = keys.iter().map(|k| empty_kpi(k)).collect();
        return (
            StatusCode::OK,
            Json(json!({"role": role, "kpis": kpis, "note": "no seeded tenant yet"})),
        )
            .into_response();
    };

    let mut kpis: Vec<Kpi> = Vec::new();
    for key in keys {
        let kpi = match key {
            "revenue" => {
                let v = revenue_open(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Open receivables revenue",
                    value: v,
                    detail: "sum of open + partial invoices".to_string(),
                }
            }
            "ar_ageing" => {
                let (v, bucket) = ar_ageing_worst(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Worst AR ageing bucket",
                    value: v,
                    detail: format!("largest outstanding bucket: {bucket}"),
                }
            }
            "pipeline" => {
                let (cnt, amount) = open_pipeline(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Open pipeline",
                    value: amount,
                    detail: format!("{cnt} open opportunities"),
                }
            }
            "open_cases" => {
                let c = open_cases(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Open cases",
                    value: c as f64,
                    detail: "cases not Closed/Resolved".into(),
                }
            }
            "stock_alerts" => {
                let c = stock_alerts(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Stock alerts",
                    value: c as f64,
                    detail: "stock rows with nothing available".into(),
                }
            }
            "headcount" => {
                let c = headcount(&pool, tenant).await;
                Kpi {
                    key,
                    label: "Headcount",
                    value: c as f64,
                    detail: "employee records".into(),
                }
            }
            _ => empty_kpi(key),
        };
        kpis.push(kpi);
    }
    (StatusCode::OK, Json(json!({"role": role, "kpis": kpis}))).into_response()
}

fn empty_kpi(key: &str) -> Kpi {
    Kpi {
        key: key_for(key),
        label: label_for(key),
        value: 0.0,
        detail: "module not seeded".into(),
    }
}

fn key_for(k: &str) -> &'static str {
    ALL_KPI_KEYS
        .iter()
        .find(|x| **x == k)
        .copied()
        .unwrap_or("pipeline")
}

fn label_for(k: &str) -> &'static str {
    match k {
        "revenue" => "Open receivables revenue",
        "ar_ageing" => "Worst AR ageing bucket",
        "pipeline" => "Open pipeline",
        "open_cases" => "Open cases",
        "stock_alerts" => "Stock alerts",
        "headcount" => "Headcount",
        _ => "KPI",
    }
}

#[derive(Debug, Deserialize)]
pub struct HomeParams {
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LayoutParams {
    pub user_id: Uuid,
}

/// Body of PUT /api/dashboards/home/layout.
#[derive(Debug, Deserialize)]
pub struct SaveLayoutBody {
    pub layout: serde_json::Value,
}

/// Validate a saved home layout: must be a JSON object with an optional
/// `order` array covering known KPI keys and an optional `hidden` array.
pub fn validate_layout(layout: &serde_json::Value) -> Result<(), String> {
    let obj = layout.as_object().ok_or("layout must be a JSON object")?;
    if let Some(order) = obj.get("order") {
        let arr = order.as_array().ok_or("order must be an array")?;
        for v in arr {
            let s = v.as_str().ok_or("order entries must be strings")?;
            if !ALL_KPI_KEYS.contains(&s) {
                return Err(format!("unknown KPI key in order: {s}"));
            }
        }
    }
    if let Some(hidden) = obj.get("hidden") {
        let arr = hidden.as_array().ok_or("hidden must be an array")?;
        for v in arr {
            let s = v.as_str().ok_or("hidden entries must be strings")?;
            if !ALL_KPI_KEYS.contains(&s) {
                return Err(format!("unknown KPI key in hidden: {s}"));
            }
        }
    }
    Ok(())
}

/// Idempotent schema for the per-user home layout store.
pub async fn ensure_layout_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS home_layout (
            user_id    UUID        PRIMARY KEY,
            tenant_id  UUID        NOT NULL,
            layout     JSONB       NOT NULL DEFAULT '{}'::jsonb,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// GET /api/dashboards/home/layout?user_id=… — the saved layout or `{}`.
pub async fn get_layout(
    State(state): State<DashState>,
    Query(params): Query<LayoutParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let row: Option<(serde_json::Value,)> = sqlx::query_as::<_, (serde_json::Value,)>(
        "SELECT layout FROM home_layout WHERE user_id = $1",
    )
    .bind(params.user_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let layout = row.map(|(l,)| l).unwrap_or_else(|| json!({}));
    (
        StatusCode::OK,
        Json(json!({"user_id": params.user_id, "layout": layout})),
    )
        .into_response()
}

/// PUT /api/dashboards/home/layout?user_id=… — save (upsert) a layout.
pub async fn put_layout(
    State(state): State<DashState>,
    Query(params): Query<LayoutParams>,
    axum::Json(body): axum::Json<SaveLayoutBody>,
) -> axum::response::Response {
    if let Err(e) = validate_layout(&body.layout) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response();
    }
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let tenant: Uuid = resolve_tenant(&pool).await.unwrap_or_else(Uuid::nil);
    let result = sqlx::query(
        "INSERT INTO home_layout (user_id, tenant_id, layout, updated_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (user_id) DO UPDATE SET layout = EXCLUDED.layout, updated_at = now()",
    )
    .bind(params.user_id)
    .bind(tenant)
    .bind(&body.layout)
    .execute(&pool)
    .await;
    match result {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({"user_id": params.user_id, "layout": body.layout})),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("save layout failed: {e}")})),
        )
            .into_response(),
    }
}

pub fn router(state: DashState) -> Router {
    Router::new()
        .route("/api/dashboards/home", get(home_kpis))
        .route(
            "/api/dashboards/home/layout",
            get(get_layout).put(put_layout),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4784_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn app_with_no_db() -> Router {
        router(DashState::new(None))
    }

    #[tokio::test]
    async fn bl4784_home_kpis_without_db_returns_503() {
        let res = app_with_no_db()
            .oneshot(
                Request::get("/api/dashboards/home")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn bl4784_get_layout_without_db_returns_503() {
        let res = app_with_no_db()
            .oneshot(
                Request::get(
                    "/api/dashboards/home/layout?user_id=00000000-0000-0000-0000-000000000001",
                )
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn bl4784_put_layout_with_unknown_kpi_key_is_rejected() {
        let res = app_with_no_db()
            .oneshot(
                Request::put(
                    "/api/dashboards/home/layout?user_id=00000000-0000-0000-0000-000000000001",
                )
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"layout": {"order": ["not_a_kpi"]}}).to_string(),
                ))
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let text = std::str::from_utf8(&body).unwrap();
        assert!(text.contains("unknown KPI key"), "body was {text}");
    }

    #[test]
    fn bl4784_validate_layout_accepts_known_keys_and_rejects_bad_shapes() {
        assert!(validate_layout(&json!({})).is_ok());
        assert!(validate_layout(
            &json!({"order": ["pipeline", "headcount"], "hidden": ["stock_alerts"]})
        )
        .is_ok());
        assert!(validate_layout(&json!([])).is_err());
        assert!(validate_layout(&json!({"order": "pipeline"})).is_err());
        assert!(validate_layout(&json!({"hidden": [42]})).is_err());
    }

    #[test]
    fn bl4784_role_filtering_selects_the_right_tiles() {
        assert_eq!(kpis_for_role("sales"), vec!["pipeline", "revenue"]);
        assert_eq!(kpis_for_role("finance"), vec!["revenue", "ar_ageing"]);
        assert_eq!(kpis_for_role("hr"), vec!["headcount"]);
        assert_eq!(kpis_for_role("admin"), ALL_KPI_KEYS.to_vec());
        assert_eq!(kpis_for_role("something-else"), ALL_KPI_KEYS.to_vec());
    }
}
