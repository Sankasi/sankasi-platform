//! BL4871: HTTP API surface for the inventory and warehouse-ewm crates —
//! items, warehouses and bins, stock receipts/transfers, reservations and
//! stock moves, putaway strategies and cycle counts — wired as real axum
//! endpoints over Postgres in the shipped server router. All behaviour comes
//! from the shipped crates; the e2e tests drive the HTTP router oneshot
//! against the real database.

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

use sankasi_inventory::{
    cancel_reservation, create_bin, create_item, create_reservation, create_warehouse,
    fulfill_reservation, get_stock_level, list_items, post_receipt, post_transfer,
    CreateBinInput, CreateItemInput, CreateWarehouseInput, ReservationInput, TransferInput,
};
use sankasi_warehouse_ewm::{
    complete_cycle_count_task, create_cycle_count_plan, create_putaway_strategy,
    list_cycle_count_plans, list_putaway_strategies, setup_tables, CreateCycleCountPlanInput,
    CreatePutawayStrategyInput,
};

/// Shared state for the inventory endpoints (pool optional so the server
/// still boots without DATABASE_URL).
#[derive(Clone)]
pub struct InventoryState {
    pub pool: Option<PgPool>,
}

impl InventoryState {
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

pub fn router(state: InventoryState) -> Router {
    Router::new()
        .route(
            "/api/inventory2/items",
            get(list_items_handler).post(create_item_handler),
        )
        .route("/api/inventory2/warehouses", post(create_warehouse_handler))
        .route("/api/inventory2/warehouses/:id/bins", post(create_bin_handler))
        .route("/api/inventory2/receipts", post(receipt_handler))
        .route("/api/inventory2/transfers", post(transfer_handler))
        .route("/api/inventory2/stock-levels", get(stock_level_handler))
        .route(
            "/api/inventory2/reservations",
            post(create_reservation_handler),
        )
        .route(
            "/api/inventory2/reservations/:id/fulfill",
            post(fulfill_reservation_handler),
        )
        .route(
            "/api/inventory2/reservations/:id/cancel",
            post(cancel_reservation_handler),
        )
        .route("/api/inventory2/movements", get(list_movements_handler))
        .route(
            "/api/ewm/putaway-strategies",
            get(list_putaway_handler).post(create_putaway_handler),
        )
        .route(
            "/api/ewm/cycle-count-plans",
            get(list_cc_plans_handler).post(create_cc_plan_handler),
        )
        .route(
            "/api/ewm/cycle-count-tasks/:id/complete",
            post(complete_cc_task_handler),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CreateItemBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: CreateItemInput,
}

async fn create_item_handler(
    State(state): State<InventoryState>,
    Json(body): Json<CreateItemBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    match create_item(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

async fn list_items_handler(
    State(state): State<InventoryState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    match list_items(&pool, tenant).await {
        Ok(items) => Json(json!({"items": items, "total": items.len()})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Warehouses and bins
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CreateWarehouseBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: CreateWarehouseInput,
}

async fn create_warehouse_handler(
    State(state): State<InventoryState>,
    Json(body): Json<CreateWarehouseBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    match create_warehouse(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CreateBinBody {
    #[serde(flatten)]
    input: CreateBinInput,
}

async fn create_bin_handler(
    State(state): State<InventoryState>,
    Path(warehouse_id): Path<Uuid>,
    Json(body): Json<CreateBinBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    match create_bin(&pool, warehouse_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Stock movements
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ReceiptBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_inventory::ReceiptInput,
}

async fn receipt_handler(
    State(state): State<InventoryState>,
    Json(body): Json<ReceiptBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return bad_request(e).into_response();
    }
    match post_receipt(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"movement_id": id}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct TransferBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: TransferInput,
}

async fn transfer_handler(
    State(state): State<InventoryState>,
    Json(body): Json<TransferBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return bad_request(e).into_response();
    }
    match post_transfer(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"movement_id": id}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
struct MovementRow {
    id: Uuid,
    movement_type: String,
    item_id: Uuid,
    quantity: rust_decimal::Decimal,
    uom: String,
    reference_doc: Option<String>,
}

async fn list_movements_handler(
    State(state): State<InventoryState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let rows: Vec<MovementRow> = sqlx::query_as(
        "SELECT id, movement_type, item_id, quantity, uom, reference_doc
         FROM inv_stock_movement WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT 100",
    )
    .bind(tenant)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    Json(json!({"items": rows, "total": rows.len()})).into_response()
}

async fn stock_level_handler(
    State(state): State<InventoryState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let (Some(tenant), Some(item), Some(warehouse)) = (
        params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()),
        params.get("item_id").and_then(|v| v.parse::<Uuid>().ok()),
        params.get("warehouse_id").and_then(|v| v.parse::<Uuid>().ok()),
    ) else {
        return bad_request("tenant_id, item_id and warehouse_id query parameters required").into_response();
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return bad_request(e).into_response();
    }
    match get_stock_level(&pool, tenant, item, warehouse).await {
        Ok(Some(sl)) => Json(json!({
            "id": sl.id,
            "quantity": sl.quantity.to_string(),
            "reserved_qty": sl.reserved_qty.to_string(),
            "available_qty": sl.available_qty.to_string(),
            "uom": sl.uom,
        }))
        .into_response(),
        Ok(None) => Json(json!({"quantity": "0", "reserved_qty": "0", "available_qty": "0", "uom": ""})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Reservations
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ReservationBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: ReservationInput,
}

async fn create_reservation_handler(
    State(state): State<InventoryState>,
    Json(body): Json<ReservationBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return bad_request(e).into_response();
    }
    match create_reservation(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id, "status": "open"}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

async fn fulfill_reservation_handler(
    State(state): State<InventoryState>,
    Path(id): Path<Uuid>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    match fulfill_reservation(&pool, tenant, id).await {
        Ok(()) => Json(json!({"id": id, "status": "fulfilled"})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

async fn cancel_reservation_handler(
    State(state): State<InventoryState>,
    Path(id): Path<Uuid>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    match cancel_reservation(&pool, tenant, id).await {
        Ok(()) => Json(json!({"id": id, "status": "cancelled"})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Warehouse management (EWM): putaway strategies and cycle counts
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PutawayBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: CreatePutawayStrategyInput,
}

async fn create_putaway_handler(
    State(state): State<InventoryState>,
    Json(body): Json<PutawayBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = setup_tables(&pool).await {
        return bad_request(e).into_response();
    }
    match create_putaway_strategy(&pool, body.tenant_id, &body.input).await {
        Ok(s) => (StatusCode::CREATED, Json(json!({"id": s.id, "name": s.name, "strategy_type": s.strategy_type.as_str(), "priority": s.priority}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

async fn list_putaway_handler(
    State(state): State<InventoryState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    if let Err(e) = setup_tables(&pool).await {
        return bad_request(e).into_response();
    }
    let warehouse = params.get("warehouse_id").and_then(|v| v.parse::<Uuid>().ok());
    let Some(warehouse) = warehouse else {
        return bad_request("warehouse_id query parameter required").into_response();
    };
    match list_putaway_strategies(&pool, tenant, warehouse).await {
        Ok(items) => Json(json!({"items": items, "total": items.len()})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CycleCountPlanBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: CreateCycleCountPlanInput,
}

async fn create_cc_plan_handler(
    State(state): State<InventoryState>,
    Json(body): Json<CycleCountPlanBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = setup_tables(&pool).await {
        return bad_request(e).into_response();
    }
    match create_cycle_count_plan(&pool, body.tenant_id, &body.input).await {
        Ok(p) => (StatusCode::CREATED, Json(json!({"id": p.id, "name": p.name, "frequency": p.frequency.as_str(), "bins_per_run": p.bins_per_run}))).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

async fn list_cc_plans_handler(
    State(state): State<InventoryState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    if let Err(e) = setup_tables(&pool).await {
        return bad_request(e).into_response();
    }
    match list_cycle_count_plans(&pool, tenant).await {
        Ok(items) => Json(json!({"items": items, "total": items.len()})).into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CompleteCcTaskBody {
    tenant_id: Uuid,
    counted_quantity: rust_decimal::Decimal,
    counted_by: Uuid,
}

async fn complete_cc_task_handler(
    State(state): State<InventoryState>,
    Path(task_id): Path<Uuid>,
    Json(body): Json<CompleteCcTaskBody>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if let Err(e) = setup_tables(&pool).await {
        return bad_request(e).into_response();
    }
    match complete_cycle_count_task(&pool, body.tenant_id, task_id, body.counted_quantity, body.counted_by).await {
        Ok(t) => Json(json!({
            "id": t.id,
            "status": t.status.as_str(),
            "system_quantity": t.system_quantity.to_string(),
            "counted_quantity": t.counted_quantity.map(|q| q.to_string()),
            "variance": t.variance.map(|q| q.to_string()),
        }))
        .into_response(),
        Err(e) => bad_request(e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// E2E tests — the router driven with tower ServiceExt::oneshot against real
// Postgres (sankasi_db::testutil per-process schemas).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn setup() -> (axum::Router, PgPool, Uuid) {
        let pool = sankasi_db::testutil::test_pool().await;
        sankasi_inventory::setup_inventory_schema(&pool).await.expect("inventory schema");
        setup_tables(&pool).await.expect("ewm schema");
        let tenant = Uuid::new_v4();
        let app = router(InventoryState::new(Some(pool.clone())));
        (app, pool, tenant)
    }

    async fn post_json(
        app: &axum::Router,
        uri: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    async fn get_json(app: &axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let res = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    /// items + warehouses: create over HTTP, list back tenant-scoped; another
    /// tenant sees none of them (isolation).
    #[tokio::test]
    async fn bl4871_items_warehouses_create_list_isolation_e2e() {
        let (app, _pool, tenant) = setup().await;
        let other = Uuid::new_v4();

        let (ws, wh) = post_json(
            &app,
            "/api/inventory2/warehouses",
            json!({"tenant_id": tenant, "code": "WH-BL4871", "name": "Main warehouse", "address": null}),
        )
        .await;
        assert_eq!(ws, StatusCode::CREATED, "warehouse: {wh}");
        let warehouse_id = wh["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (is, item) = post_json(
            &app,
            "/api/inventory2/items",
            json!({
                "tenant_id": tenant,
                "sku": "SKU-BL4871",
                "name": "Widget",
                "base_uom": "EA",
                "item_type": "stock",
                "valuation_method": "moving_average",
                "default_warehouse_id": warehouse_id,
                "lot_tracked": false,
                "serial_tracked": false,
            }),
        )
        .await;
        assert_eq!(is, StatusCode::CREATED, "item: {item}");
        let item_id = item["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        // Bin under the warehouse.
        let (bs, binr) = post_json(
            &app,
            &format!("/api/inventory2/warehouses/{warehouse_id}/bins"),
            json!({"code": "A-01-01", "bin_type": "shelf", "capacity_qty": 100}),
        )
        .await;
        assert_eq!(bs, StatusCode::CREATED, "bin: {binr}");

        // Listing for our tenant shows the item; the other tenant sees zero.
        let (ls, listed) = get_json(&app, &format!("/api/inventory2/items?tenant_id={tenant}"))
            .await;
        assert_eq!(ls, StatusCode::OK);
        assert_eq!(listed["total"], 1);
        assert_eq!(listed["items"][0]["sku"], "SKU-BL4871");

        let (ls2, listed2) = get_json(&app, &format!("/api/inventory2/items?tenant_id={other}"))
            .await;
        assert_eq!(ls2, StatusCode::OK);
        assert_eq!(listed2["total"], 0, "tenant isolation: {listed2}");

        let _ = (item_id,);
    }

    /// Receipt → stock level → reservation (available drops) → cancel
    /// (available restored) → transfer out, all over HTTP.
    #[tokio::test]
    async fn bl4871_receipt_reservation_cancel_transfer_e2e() {
        let (app, pool, tenant) = setup().await;

        let (_, wh) = post_json(
            &app,
            "/api/inventory2/warehouses",
            json!({"tenant_id": tenant, "code": "WH-A", "name": "A", "address": null}),
        )
        .await;
        let wh_a = wh["id"].as_str().unwrap().parse::<Uuid>().unwrap();
        let (_, wh2) = post_json(
            &app,
            "/api/inventory2/warehouses",
            json!({"tenant_id": tenant, "code": "WH-B", "name": "B", "address": null}),
        )
        .await;
        let wh_b = wh2["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (_, item) = post_json(
            &app,
            "/api/inventory2/items",
            json!({
                "tenant_id": tenant,
                "sku": "SKU-RES",
                "name": "Reserved widget",
                "base_uom": "EA",
                "item_type": "stock",
                "valuation_method": "fifo",
                "default_warehouse_id": wh_a,
                "lot_tracked": false,
                "serial_tracked": false,
            }),
        )
        .await;
        let item_id = item["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        // Receipt 10 EA into WH-A.
        let (rs, rec) = post_json(
            &app,
            "/api/inventory2/receipts",
            json!({
                "tenant_id": tenant,
                "item_id": item_id,
                "warehouse_id": wh_a,
                "bin_id": null,
                "uom": "EA",
                "quantity": 10,
                "unit_cost": "2.50",
                "lot_number": null,
                "serial_numbers": null,
                "reference_doc": "PO-BL4871",
            }),
        )
        .await;
        assert_eq!(rs, StatusCode::CREATED, "receipt: {rec}");

        // Stock level shows 10 available.
        let (ss, sl) = get_json(
            &app,
            &format!("/api/inventory2/stock-levels?tenant_id={tenant}&item_id={item_id}&warehouse_id={wh_a}"),
        )
        .await;
        assert_eq!(ss, StatusCode::OK);
        assert_eq!(sl["available_qty"], "10.000000");

        // Reserve 4: available drops to 6, reserved 4.
        let (vs, res) = post_json(
            &app,
            "/api/inventory2/reservations",
            json!({
                "tenant_id": tenant,
                "item_id": item_id,
                "warehouse_id": wh_a,
                "bin_id": null,
                "uom": "EA",
                "quantity": 4,
                "reference_doc": "SO-BL4871",
            }),
        )
        .await;
        assert_eq!(vs, StatusCode::CREATED, "reservation: {res}");
        let res_id = res["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (ss2, sl2) = get_json(
            &app,
            &format!("/api/inventory2/stock-levels?tenant_id={tenant}&item_id={item_id}&warehouse_id={wh_a}"),
        )
        .await;
        assert_eq!(ss2, StatusCode::OK);
        assert_eq!(sl2["available_qty"], "6.000000");
        assert_eq!(sl2["reserved_qty"], "4.000000");

        // Reserving more than available is refused (business rule).
        let (vs2, res2) = post_json(
            &app,
            "/api/inventory2/reservations",
            json!({
                "tenant_id": tenant,
                "item_id": item_id,
                "warehouse_id": wh_a,
                "uom": "EA",
                "quantity": 100,
            }),
        )
        .await;
        assert_eq!(vs2, StatusCode::BAD_REQUEST, "over-reserve: {res2}");

        // Cancel releases the hold.
        let (cs, cancelled) = post_json(
            &app,
            &format!("/api/inventory2/reservations/{res_id}/cancel?tenant_id={tenant}"),
            json!({}),
        )
        .await;
        assert_eq!(cs, StatusCode::OK, "cancel: {cancelled}");

        let (ss3, sl3) = get_json(
            &app,
            &format!("/api/inventory2/stock-levels?tenant_id={tenant}&item_id={item_id}&warehouse_id={wh_a}"),
        )
        .await;
        assert_eq!(ss3, StatusCode::OK);
        assert_eq!(sl3["available_qty"], "10.000000");

        // Transfer 3 EA from WH-A to WH-B; both levels reflect it.
        let (ts, tr) = post_json(
            &app,
            "/api/inventory2/transfers",
            json!({
                "tenant_id": tenant,
                "item_id": item_id,
                "from_warehouse_id": wh_a,
                "from_bin_id": null,
                "to_warehouse_id": wh_b,
                "to_bin_id": null,
                "uom": "EA",
                "quantity": 3,
                "lot_number": null,
                "serial_numbers": null,
                "reference_doc": "TR-BL4871",
            }),
        )
        .await;
        assert_eq!(ts, StatusCode::CREATED, "transfer: {tr}");

        let (_, sl_a) = get_json(
            &app,
            &format!("/api/inventory2/stock-levels?tenant_id={tenant}&item_id={item_id}&warehouse_id={wh_a}"),
        )
        .await;
        assert_eq!(sl_a["quantity"], "7.000000");
        let (_, sl_b) = get_json(
            &app,
            &format!("/api/inventory2/stock-levels?tenant_id={tenant}&item_id={item_id}&warehouse_id={wh_b}"),
        )
        .await;
        assert_eq!(sl_b["quantity"], "3.000000");

        // Movements list shows the receipt and the transfer legs.
        let (ms, mv) = get_json(&app, &format!("/api/inventory2/movements?tenant_id={tenant}"))
            .await;
        assert_eq!(ms, StatusCode::OK);
        assert!(mv["total"].as_u64().unwrap() >= 2, "movements: {mv}");

        let _ = pool;
    }

    /// EWM: putaway strategy create + tenant-isolated list; cycle count plan
    /// create, list, and completing a task with a variance is flagged.
    #[tokio::test]
    async fn bl4871_ewm_putaway_cycle_count_e2e() {
        let (app, pool, tenant) = setup().await;
        let other = Uuid::new_v4();

        let (_, wh) = post_json(
            &app,
            "/api/inventory2/warehouses",
            json!({"tenant_id": tenant, "code": "EWM-WH", "name": "EWM", "address": null}),
        )
        .await;
        let wh_id = wh["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (ps, strat) = post_json(
            &app,
            "/api/ewm/putaway-strategies",
            json!({
                "tenant_id": tenant,
                "warehouse_id": wh_id,
                "name": "Nearest empty bin",
                "strategy_type": "next_empty_bin",
                "priority": 10,
                "config": {},
            }),
        )
        .await;
        assert_eq!(ps, StatusCode::CREATED, "putaway: {strat}");

        let (ls, listed) = get_json(&app, &format!("/api/ewm/putaway-strategies?tenant_id={tenant}&warehouse_id={wh_id}"))
            .await;
        assert_eq!(ls, StatusCode::OK);
        assert_eq!(listed["total"], 1);

        let (ls2, listed2) = get_json(&app, &format!("/api/ewm/putaway-strategies?tenant_id={other}&warehouse_id={wh_id}"))
            .await;
        assert_eq!(ls2, StatusCode::OK);
        assert_eq!(listed2["total"], 0, "tenant isolation: {listed2}");

        // Cycle count plan.
        let (cs, plan) = post_json(
            &app,
            "/api/ewm/cycle-count-plans",
            json!({
                "tenant_id": tenant,
                "warehouse_id": wh_id,
                "name": "Monthly count",
                "frequency": "monthly",
                "selection_criteria": {},
                "bins_per_run": 5,
            }),
        )
        .await;
        assert_eq!(cs, StatusCode::CREATED, "plan: {plan}");

        let (cls, plans) = get_json(&app, &format!("/api/ewm/cycle-count-plans?tenant_id={tenant}"))
            .await;
        assert_eq!(cls, StatusCode::OK);
        assert_eq!(plans["total"], 1);

        // Complete a cycle count task with a variance → discrepancy status.
        let bin = create_bin(&pool, wh_id, &CreateBinInput {
            code: "CC-01".into(),
            bin_type: "shelf".into(),
            capacity_qty: None,
        })
        .await
        .expect("bin");
        sqlx::query(
            "INSERT INTO ewm_cycle_count_tasks (plan_id, tenant_id, bin_id, status, system_quantity)
             VALUES ($1, $2, $3, 'open', 25)",
        )
        .bind(plan["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .bind(tenant)
        .bind(bin)
        .execute(&pool)
        .await
        .expect("task");

        let task_id: (Uuid,) = sqlx::query_as(
            "SELECT id FROM ewm_cycle_count_tasks WHERE tenant_id = $1 LIMIT 1",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .expect("task id");

        let (ts, done) = post_json(
            &app,
            &format!("/api/ewm/cycle-count-tasks/{}/complete", task_id.0),
            json!({"tenant_id": tenant, "counted_quantity": 23, "counted_by": Uuid::new_v4()}),
        )
        .await;
        assert_eq!(ts, StatusCode::OK, "complete: {done}");
        assert_eq!(done["status"], "discrepancy");
        assert_eq!(done["variance"], "-2.000000");
    }
}
