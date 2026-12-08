//! BL4874: Quality and logistics HTTP surface — inspections and
//! non-conformances (sankasi-quality), shipments, freight cost and
//! settlements (sankasi-transport), export screening and licence
//! determination (sankasi-trade-compliance) — wired as real axum
//! endpoints merged into the shipped server router.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

#[derive(Clone)]
pub struct QlState {
    pub pool: Option<PgPool>,
}

impl QlState {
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

fn bad_request(msg: impl std::fmt::Display) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({"error": msg.to_string()})))
}

// ---------------------------------------------------------------------------
// Quality: inspection lots, conformance, certificates
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct PlanTriggerInput {
    pub plans: Vec<sankasi_quality::InspectionPlan>,
    pub trigger: sankasi_quality::TriggerType,
    pub lot_quantity: rust_decimal::Decimal,
}

/// Create an inspection lot for a business trigger: pick the applicable plan
/// and compute the sample quantity (sankasi-quality::create_inspection_lot_for_trigger).
async fn plan_inspection_lot(
    State(_state): State<QlState>,
    Json(input): Json<PlanTriggerInput>,
) -> impl IntoResponse {
    match sankasi_quality::create_inspection_lot_for_trigger(&input.plans, input.trigger, input.lot_quantity) {
        Ok(lot) => (
            StatusCode::CREATED,
            Json(json!({
                "plan_id": lot.plan_id,
                "sample_quantity": lot.sample_quantity,
            })),
        )
            .into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConformanceInput {
    pub characteristic_type: sankasi_quality::CharacteristicType,
    pub measured: Option<rust_decimal::Decimal>,
    pub qualitative: Option<String>,
    pub lower: Option<rust_decimal::Decimal>,
    pub upper: Option<rust_decimal::Decimal>,
    pub acceptable: Option<Vec<String>>,
}

/// Evaluate one characteristic's conformance (sankasi-quality::evaluate_conformance).
async fn evaluate_conformance_handler(
    Json(input): Json<ConformanceInput>,
) -> impl IntoResponse {
    let conforming = sankasi_quality::evaluate_conformance(
        input.characteristic_type,
        input.measured,
        input.qualitative.as_deref(),
        input.lower,
        input.upper,
        input.acceptable.as_deref(),
    );
    Json(json!({"conforming": conforming}))
}

#[derive(Debug, Deserialize)]
pub struct TenantQuery {
    pub tenant_id: uuid::Uuid,
    pub q: Option<String>,
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct CertificateRow {
    pub id: uuid::Uuid,
    pub certificate_number: String,
    pub certificate_type: String,
    pub status: String,
    pub issued_date: chrono::NaiveDate,
    pub expiry_date: Option<chrono::NaiveDate>,
    pub item_code: Option<String>,
    pub batch_number: Option<String>,
}

/// List quality certificates for a tenant (quality_certificate table).
async fn list_certificates(
    State(state): State<QlState>,
    Query(q): Query<TenantQuery>,
) -> impl IntoResponse {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let pattern = format!("%{}%", q.q.as_deref().unwrap_or("").trim());
    let rows = match sqlx::query_as::<_, CertificateRow>(
        "SELECT id, certificate_number, certificate_type, status, issued_date, expiry_date, item_code, batch_number \
         FROM quality_certificate WHERE tenant_id = $1 AND certificate_number ILIKE $2 \
         ORDER BY issued_date DESC LIMIT 100",
    )
    .bind(q.tenant_id)
    .bind(pattern)
    .fetch_all(&pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    Json(json!({"records": rows, "total": rows.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Transport: freight cost, settlements, shipments
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct FreightCostInput {
    pub rates: Vec<sankasi_transport::CarrierRate>,
    pub origin_zone: String,
    pub destination_zone: String,
    pub weight_kg: rust_decimal::Decimal,
}

/// Find the matching carrier rate and compute the freight cost
/// (sankasi-transport::find_matching_rate + compute_freight_cost).
async fn freight_cost(Json(input): Json<FreightCostInput>) -> impl IntoResponse {
    match sankasi_transport::find_matching_rate(
        &input.rates,
        &input.origin_zone,
        &input.destination_zone,
        input.weight_kg,
    ) {
        Some(rate) => {
            let cost = sankasi_transport::compute_freight_cost(input.weight_kg, rate);
            Json(json!({"cost": cost, "currency_hint": "rate"})).into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no carrier rate matches the zones and weight"})),
        )
            .into_response(),
    }
}

/// Compute and validate a freight settlement
/// (sankasi-transport::compute_settlement + validate_settlement).
async fn compute_settlement_handler(
    Json(input): Json<sankasi_transport::ComputeSettlementInput>,
) -> impl IntoResponse {
    let settlement = sankasi_transport::compute_settlement(&input);
    if let Err(e) = sankasi_transport::validate_settlement(&settlement) {
        return bad_request(e).into_response();
    }
    (
        StatusCode::CREATED,
        Json(serde_json::to_value(&settlement).unwrap_or_else(|_| json!({}))),
    )
        .into_response()
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct ShipmentRow {
    pub id: uuid::Uuid,
    pub shipment_number: String,
    pub status: String,
    pub source_type: String,
    pub origin_zone: Option<String>,
    pub destination_zone: Option<String>,
    pub total_weight_kg: rust_decimal::Decimal,
    pub freight_cost: rust_decimal::Decimal,
    pub currency: String,
}

/// List shipments for a tenant (tm_shipment table).
async fn list_shipments(
    State(state): State<QlState>,
    Query(q): Query<TenantQuery>,
) -> impl IntoResponse {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let pattern = format!("%{}%", q.q.as_deref().unwrap_or("").trim());
    let rows = match sqlx::query_as::<_, ShipmentRow>(
        "SELECT id, shipment_number, status::text as status, source_type::text as source_type, \
                origin_zone, destination_zone, total_weight_kg, freight_cost, currency \
         FROM tm_shipment WHERE tenant_id = $1 AND shipment_number ILIKE $2 \
         ORDER BY created_at DESC LIMIT 100",
    )
    .bind(q.tenant_id)
    .bind(pattern)
    .fetch_all(&pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    Json(json!({"records": rows, "total": rows.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Trade compliance: screening, export licence, HS codes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ScreenInput {
    pub name: String,
    pub entries: Vec<sankasi_trade_compliance::RestrictedPartyEntry>,
    pub list_name: String,
    pub threshold_pct: u32,
}

/// Screen a party against restricted-party entries
/// (sankasi-trade-compliance::screen_party, Jaro-Winkler similarity).
async fn screen_party(Json(input): Json<ScreenInput>) -> impl IntoResponse {
    let matches = sankasi_trade_compliance::screen_party(
        &input.name,
        &input.entries,
        &input.list_name,
        input.threshold_pct,
    );
    Json(json!({"matches": matches, "count": matches.len()}))
}

#[derive(Debug, Deserialize)]
pub struct LicenceInput {
    pub destination_country: String,
    pub hs_code: String,
    pub end_use: Option<String>,
}

/// Determine the export licence requirement
/// (sankasi-trade-compliance::determine_export_licence).
async fn export_licence(Json(input): Json<LicenceInput>) -> impl IntoResponse {
    if !sankasi_trade_compliance::validate_hs_code(&input.hs_code) {
        return bad_request("invalid HS code").into_response();
    }
    let d = sankasi_trade_compliance::determine_export_licence(
        &input.destination_country,
        &input.hs_code,
        input.end_use.as_deref(),
    );
    Json(serde_json::to_value(&d).unwrap_or_else(|_| json!({}))).into_response()
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct ScreeningRow {
    pub id: uuid::Uuid,
    pub screened_name: String,
    pub screened_country: Option<String>,
    pub match_score: rust_decimal::Decimal,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// List recorded screening results for a tenant (tc_screening_result table).
async fn list_screenings(
    State(state): State<QlState>,
    Query(q): Query<TenantQuery>,
) -> impl IntoResponse {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let pattern = format!("%{}%", q.q.as_deref().unwrap_or("").trim());
    let rows = match sqlx::query_as::<_, ScreeningRow>(
        "SELECT id, screened_name, screened_country, match_score, status::text as status, created_at \
         FROM tc_screening_result WHERE tenant_id = $1 AND screened_name ILIKE $2 \
         ORDER BY created_at DESC LIMIT 100",
    )
    .bind(q.tenant_id)
    .bind(pattern)
    .fetch_all(&pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    Json(json!({"records": rows, "total": rows.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router(state: QlState) -> Router {
    Router::new()
        .route(
            "/api/quality/inspection-lots/plan-trigger",
            post(plan_inspection_lot),
        )
        .route("/api/quality/conformance", post(evaluate_conformance_handler))
        .route("/api/quality/certificates", get(list_certificates))
        .route("/api/transport/freight-cost", post(freight_cost))
        .route("/api/transport/settlements", post(compute_settlement_handler))
        .route("/api/transport/shipments", get(list_shipments))
        .route("/api/trade/screen", post(screen_party))
        .route("/api/trade/export-licence", post(export_licence))
        .route("/api/trade/screenings", get(list_screenings))
        .with_state(state)
}

/// Ensure the quality / transport / trade-compliance tables exist once at
/// boot. Best effort: logs and continues on failure.
pub async fn ensure_ql_schema(pool: &PgPool) {
    for (name, sql) in [
        ("quality", sankasi_quality::QUALITY_CERTIFICATES_SCHEMA_SQL),
        ("transport", sankasi_transport::TRANSPORT_SCHEMA_SQL),
    ] {
        if let Err(e) = sqlx::query(sql).execute(pool).await {
            tracing::warn!("BL4874: {name} schema setup failed: {e}");
        }
    }
    if let Err(e) = sankasi_trade_compliance::setup_trade_compliance_schema(pool).await {
        tracing::warn!("BL4874: trade-compliance schema setup failed: {e}");
    }
}

// ---------------------------------------------------------------------------
// Tests (BL4874): real axum round-trips over the shipped crate logic.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;
    use uuid::Uuid;

    fn test_state() -> QlState {
        QlState::new(None)
    }

    async fn post_json(app: axum::Router, uri: &str, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let resp = app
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
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let v = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, v)
    }

    fn sample_plan() -> serde_json::Value {
        json!({
            "id": Uuid::new_v4(),
            "tenant_id": Uuid::new_v4(),
            "plan_code": "QP-GR-01",
            "name": "Goods receipt inspection",
            "item_id": null,
            "inspection_type": "goods_receipt",
            "sampling_procedure": "fixed",
            "sample_size": 5,
            "sample_percent": null,
            "is_active": true,
            "version": 1,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        })
    }

    #[tokio::test]
    async fn bl4874_plan_trigger_creates_lot_with_sample_quantity() {
        let app = router(test_state());
        let body = json!({
            "plans": [sample_plan()],
            "trigger": "goods_receipt",
            "lot_quantity": 100
        });
        let (status, v) = post_json(app, "/api/quality/inspection-lots/plan-trigger", body).await;
        assert_eq!(status, StatusCode::CREATED, "body: {v}");
        assert_eq!(v["sample_quantity"], "5");
    }

    #[tokio::test]
    async fn bl4874_plan_trigger_rejects_non_positive_quantity() {
        let app = router(test_state());
        let body = json!({
            "plans": [sample_plan()],
            "trigger": "goods_receipt",
            "lot_quantity": 0
        });
        let (status, v) = post_json(app, "/api/quality/inspection-lots/plan-trigger", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(v["error"].as_str().unwrap().contains("positive"));
    }

    #[tokio::test]
    async fn bl4874_conformance_quantitative_within_and_outside_limits() {
        let app = router(test_state());
        let (status, v) = post_json(
            app.clone(),
            "/api/quality/conformance",
            json!({"characteristic_type": "quantitative", "measured": "50", "lower": "10", "upper": "100"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["conforming"], true);
        let (_, v) = post_json(
            app,
            "/api/quality/conformance",
            json!({"characteristic_type": "quantitative", "measured": "5", "lower": "10", "upper": "100"}),
        )
        .await;
        assert_eq!(v["conforming"], false);
    }

    #[tokio::test]
    async fn bl4874_freight_cost_matches_rate_and_404s_otherwise() {
        let app = router(test_state());
        let rates = json!([{
            "origin_zone": "EU",
            "destination_zone": "IN",
            "min_weight_kg": "0",
            "max_weight_kg": null,
            "rate_per_kg": "2.5",
            "flat_rate": null
        }]);
        let (status, v) = post_json(
            app.clone(),
            "/api/transport/freight-cost",
            json!({"rates": rates, "origin_zone": "EU", "destination_zone": "IN", "weight_kg": "10"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body: {v}");
        assert_eq!(v["cost"], "25.0");
        let (status, _) = post_json(
            app,
            "/api/transport/freight-cost",
            json!({"rates": rates, "origin_zone": "US", "destination_zone": "IN", "weight_kg": "10"}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn bl4874_settlement_computes_total_and_rejects_empty_charges() {
        let app = router(test_state());
        let sid = Uuid::new_v4();
        let body = json!({
            "tenant_id": Uuid::new_v4(),
            "settlement_number": "FS-0001",
            "carrier_id": null,
            "shipment_ids": [sid],
            "currency": "INR",
            "freight_costs": [[sid, "500"]],
            "accessorials": [["Liftgate", "75"]]
        });
        let (status, v) = post_json(app.clone(), "/api/transport/settlements", body).await;
        assert_eq!(status, StatusCode::CREATED, "body: {v}");
        assert_eq!(v["total_amount"], "575");
        assert_eq!(v["charges"].as_array().unwrap().len(), 2);
        let (status, v) = post_json(
            app,
            "/api/transport/settlements",
            json!({
                "tenant_id": Uuid::new_v4(),
                "settlement_number": "FS-0002",
                "carrier_id": null,
                "shipment_ids": [],
                "currency": "INR",
                "freight_costs": [],
                "accessorials": []
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(v["error"].as_str().unwrap().contains("at least one charge"));
    }

    #[tokio::test]
    async fn bl4874_screen_party_flags_match_and_clears_otherwise() {
        let app = router(test_state());
        let body = json!({
            "name": "Ahmed Al Kabor",
            "entries": [{
                "name": "Ahmed Al Kabir",
                "aliases": ["A. Kabir"],
                "entity_type": "individual",
                "country": "XX",
                "reference_number": "REF-1",
                "program": "TEST"
            }],
            "list_name": "test-list",
            "threshold_pct": 85
        });
        let (status, v) = post_json(app.clone(), "/api/trade/screen", body).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["count"], 1);
        assert_eq!(v["matches"][0]["entry_name"], "Ahmed Al Kabir");
        let (status, v) = post_json(
            app,
            "/api/trade/screen",
            json!({
                "name": "Totally Unrelated Corp",
                "entries": [{
                    "name": "Ahmed Al Kabir",
                    "aliases": [],
                    "entity_type": "individual",
                    "country": "XX",
                    "reference_number": null,
                    "program": null
                }],
                "list_name": "test-list",
                "threshold_pct": 85
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["count"], 0);
    }

    #[tokio::test]
    async fn bl4874_export_licence_embargoed_and_invalid_hs_code() {
        let app = router(test_state());
        let (status, v) = post_json(
            app.clone(),
            "/api/trade/export-licence",
            json!({"destination_country": "KP", "hs_code": "8541.10"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["licence_required"], true);
        assert_eq!(v["licence_type"], "individual");
        let (status, _) = post_json(
            app,
            "/api/trade/export-licence",
            json!({"destination_country": "IN", "hs_code": "bad!code"}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bl4874_db_endpoints_return_503_without_database() {
        let app = router(test_state());
        for uri in [
            "/api/quality/certificates?tenant_id=00000000-0000-0000-0000-000000000000",
            "/api/transport/shipments?tenant_id=00000000-0000-0000-0000-000000000000",
            "/api/trade/screenings?tenant_id=00000000-0000-0000-0000-000000000000",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE, "uri: {uri}");
        }
    }
}
