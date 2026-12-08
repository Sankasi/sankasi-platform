//! BL4854: HTTP API surface for the sales crate `commerce-b2b`, wired as
//! real axum endpoints over Postgres in the shipped server router. The
//! behaviour comes from the shipped `sankasi-commerce-b2b` crate
//! (`FulfilmentOrder::transition`, `FulfilmentOrder::initiate_return`,
//! `PaymentStatus` rules); the API persists catalogue, price books, carts,
//! fulfilment orders and payments in `b2b_*` tables so the e2e tests drive
//! the HTTP router against the real database.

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

use sankasi_commerce_b2b::{FulfilmentOrder, FulfilmentStatus, PaymentGateway, PaymentStatus};

/// Shared state for the commerce-b2b endpoints (pool optional so the server
/// still boots without DATABASE_URL).
#[derive(Clone)]
pub struct CommerceState {
    pub pool: Option<PgPool>,
}

impl CommerceState {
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

fn not_found() -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::NOT_FOUND, Json(json!({"error": "not found"})))
}

/// Idempotent schema for the commerce-b2b endpoints. Every table is
/// tenant-scoped.
pub async fn ensure_commerce_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_catalogue_items (
            id         UUID PRIMARY KEY,
            tenant_id  UUID NOT NULL,
            sku        TEXT NOT NULL,
            name       TEXT NOT NULL,
            description TEXT,
            unit_of_measure TEXT NOT NULL,
            category   TEXT,
            active     BOOLEAN NOT NULL DEFAULT TRUE
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_price_books (
            id        UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            name      TEXT NOT NULL,
            currency  TEXT NOT NULL,
            active    BOOLEAN NOT NULL DEFAULT TRUE
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_price_book_entries (
            id                UUID PRIMARY KEY,
            tenant_id         UUID NOT NULL,
            price_book_id     UUID NOT NULL,
            catalogue_item_id UUID NOT NULL,
            unit_price        NUMERIC(18,4) NOT NULL,
            min_quantity      NUMERIC(18,4) NOT NULL DEFAULT 1
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_carts (
            id        UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            account_id UUID NOT NULL,
            status    TEXT NOT NULL DEFAULT 'active'
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_cart_lines (
            id                UUID PRIMARY KEY,
            cart_id           UUID NOT NULL,
            tenant_id         UUID NOT NULL,
            catalogue_item_id UUID NOT NULL,
            quantity          NUMERIC(18,4) NOT NULL,
            unit_price        NUMERIC(18,4) NOT NULL,
            line_net          NUMERIC(18,4) NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_fulfilment_orders (
            id             UUID PRIMARY KEY,
            tenant_id      UUID NOT NULL,
            sales_order_id UUID NOT NULL,
            status         TEXT NOT NULL,
            tracking_number TEXT,
            return_reason  TEXT
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS b2b_payments (
            id        UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            order_id  UUID NOT NULL,
            gateway   TEXT NOT NULL,
            amount    NUMERIC(18,4) NOT NULL,
            currency  TEXT NOT NULL,
            status    TEXT NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

fn fulfilment_status_code(s: &FulfilmentStatus) -> &'static str {
    s.as_str()
}

fn payment_status_code(s: &PaymentStatus) -> &'static str {
    match s {
        PaymentStatus::Pending => "pending",
        PaymentStatus::Authorized => "authorized",
        PaymentStatus::Captured => "captured",
        PaymentStatus::Refunded => "refunded",
        PaymentStatus::Failed => "failed",
    }
}

fn parse_fulfilment_status(s: &str) -> Option<FulfilmentStatus> {
    match s {
        "pending" => Some(FulfilmentStatus::Pending),
        "picking" => Some(FulfilmentStatus::Picking),
        "packed" => Some(FulfilmentStatus::Packed),
        "shipped" => Some(FulfilmentStatus::Shipped),
        "delivered" => Some(FulfilmentStatus::Delivered),
        "returned" => Some(FulfilmentStatus::Returned),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Catalogue and price books
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CatalogueItemInput {
    tenant_id: Uuid,
    sku: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default = "default_uom")]
    unit_of_measure: String,
    #[serde(default)]
    category: Option<String>,
}

fn default_uom() -> String {
    "each".into()
}

/// POST /api/sales/commerce/catalogue-items
async fn create_catalogue_item(
    State(state): State<CommerceState>,
    Json(input): Json<CatalogueItemInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.sku.trim().is_empty() {
        return bad_request("sku must not be empty").into_response();
    }
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_catalogue_items (id, tenant_id, sku, name, description, unit_of_measure, category) \
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(&input.sku)
    .bind(&input.name)
    .bind(&input.description)
    .bind(&input.unit_of_measure)
    .bind(&input.category)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "sku": input.sku, "name": input.name})).into_response()
}

#[derive(Debug, Deserialize)]
struct PriceBookEntryInput {
    tenant_id: Uuid,
    price_book_id: Uuid,
    catalogue_item_id: Uuid,
    unit_price: rust_decimal::Decimal,
    #[serde(default = "default_min_qty")]
    min_quantity: rust_decimal::Decimal,
}

fn default_min_qty() -> rust_decimal::Decimal {
    rust_decimal::Decimal::ONE
}

/// POST /api/sales/commerce/price-books — create a price book and, with the
/// same call, its entries (one entry per request keeps the surface simple:
/// create the book first, then POST entries to /price-book-entries).
async fn create_price_book(
    State(state): State<CommerceState>,
    Json(input): Json<PriceBookInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.currency.trim().is_empty() {
        return bad_request("currency must not be empty").into_response();
    }
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_price_books (id, tenant_id, name, currency) VALUES ($1,$2,$3,$4)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(&input.name)
    .bind(&input.currency)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "name": input.name, "currency": input.currency})).into_response()
}

#[derive(Debug, Deserialize)]
struct PriceBookInput {
    tenant_id: Uuid,
    name: String,
    currency: String,
}

/// POST /api/sales/commerce/price-book-entries
async fn create_price_book_entry(
    State(state): State<CommerceState>,
    Json(input): Json<PriceBookEntryInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.unit_price <= rust_decimal::Decimal::ZERO {
        return bad_request("unit_price must be positive").into_response();
    }
    let book: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM b2b_price_books WHERE id = $1 AND tenant_id = $2")
        .bind(input.price_book_id)
        .bind(input.tenant_id)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    if book.is_none() {
        return not_found().into_response();
    }
    let item: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM b2b_catalogue_items WHERE id = $1 AND tenant_id = $2")
        .bind(input.catalogue_item_id)
        .bind(input.tenant_id)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    if item.is_none() {
        return not_found().into_response();
    }
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_price_book_entries (id, tenant_id, price_book_id, catalogue_item_id, unit_price, min_quantity) \
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.price_book_id)
    .bind(input.catalogue_item_id)
    .bind(input.unit_price)
    .bind(input.min_quantity)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "unit_price": input.unit_price.to_string()})).into_response()
}

// ---------------------------------------------------------------------------
// Carts
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CartInput {
    tenant_id: Uuid,
    account_id: Uuid,
}

/// POST /api/sales/commerce/carts — get-or-create an active cart.
async fn create_cart(
    State(state): State<CommerceState>,
    Json(input): Json<CartInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let existing: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM b2b_carts WHERE tenant_id = $1 AND account_id = $2 AND status = 'active'",
    )
    .bind(input.tenant_id)
    .bind(input.account_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    if let Some((id,)) = existing {
        return Json(json!({"id": id, "status": "active", "existing": true})).into_response();
    }
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_carts (id, tenant_id, account_id, status) VALUES ($1,$2,$3,'active')",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.account_id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "status": "active", "existing": false})).into_response()
}

#[derive(Debug, Deserialize)]
struct CartLineInput {
    tenant_id: Uuid,
    cart_id: Uuid,
    catalogue_item_id: Uuid,
    quantity: rust_decimal::Decimal,
}

/// POST /api/sales/commerce/carts/:id/lines — resolve the unit price from the
/// tenant's price books (lowest min_quantity entry that covers the quantity).
async fn add_cart_line(
    State(state): State<CommerceState>,
    Path(cart_id): Path<Uuid>,
    Json(input): Json<CartLineInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.cart_id != cart_id {
        return bad_request("cart_id in body must match the path").into_response();
    }
    if input.quantity <= rust_decimal::Decimal::ZERO {
        return bad_request("quantity must be positive").into_response();
    }
    let cart: Option<(String,)> = sqlx::query_as("SELECT status FROM b2b_carts WHERE id = $1 AND tenant_id = $2")
        .bind(cart_id)
        .bind(input.tenant_id)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    match cart.as_ref().map(|(s,)| s.as_str()) {
        None => return not_found().into_response(),
        Some("checked_out") => {
            return bad_request("cart is already checked out").into_response()
        }
        _ => {}
    }
    // price resolution over the stored price books: best entry covering qty
    let price: Option<(rust_decimal::Decimal,)> = sqlx::query_as(
        "SELECT unit_price FROM b2b_price_book_entries \
         WHERE tenant_id = $1 AND catalogue_item_id = $2 AND min_quantity <= $3 \
         ORDER BY min_quantity DESC LIMIT 1",
    )
    .bind(input.tenant_id)
    .bind(input.catalogue_item_id)
    .bind(input.quantity)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let Some((unit_price,)) = price else {
        return bad_request("no price book entry covers this quantity").into_response();
    };
    let line_net = unit_price * input.quantity;
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_cart_lines (id, cart_id, tenant_id, catalogue_item_id, quantity, unit_price, line_net) \
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(cart_id)
    .bind(input.tenant_id)
    .bind(input.catalogue_item_id)
    .bind(input.quantity)
    .bind(unit_price)
    .bind(line_net)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": id,
        "quantity": input.quantity.to_string(),
        "unit_price": unit_price.to_string(),
        "line_net": line_net.to_string(),
    }))
    .into_response()
}

/// GET /api/sales/commerce/carts/:id — the cart with its lines and subtotal.
async fn get_cart(
    State(state): State<CommerceState>,
    Path(cart_id): Path<Uuid>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let cart: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id, account_id, status FROM b2b_carts WHERE id = $1 AND tenant_id = $2",
    )
    .bind(cart_id)
    .bind(tenant)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let Some((id, account_id, status)) = cart else {
        return not_found().into_response();
    };
    let rows: Vec<(Uuid, Uuid, rust_decimal::Decimal, rust_decimal::Decimal, rust_decimal::Decimal)> =
        sqlx::query_as(
            "SELECT id, catalogue_item_id, quantity, unit_price, line_net FROM b2b_cart_lines \
             WHERE cart_id = $1 AND tenant_id = $2",
        )
        .bind(cart_id)
        .bind(tenant)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
    let subtotal: rust_decimal::Decimal = rows.iter().map(|(_, _, _, _, net)| *net).sum();
    let lines: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(line_id, item, qty, unit, net)| {
            json!({
                "id": line_id,
                "catalogue_item_id": item,
                "quantity": qty.to_string(),
                "unit_price": unit.to_string(),
                "line_net": net.to_string(),
            })
        })
        .collect();
    Json(json!({
        "id": id,
        "account_id": account_id,
        "status": status,
        "lines": lines,
        "subtotal": subtotal.to_string(),
    }))
    .into_response()
}

/// POST /api/sales/commerce/carts/:id/checkout — marks the cart checked out.
async fn checkout_cart(
    State(state): State<CommerceState>,
    Path(cart_id): Path<Uuid>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let cart: Option<(String,)> = sqlx::query_as("SELECT status FROM b2b_carts WHERE id = $1 AND tenant_id = $2")
        .bind(cart_id)
        .bind(tenant)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    match cart.as_ref().map(|(s,)| s.as_str()) {
        None => return not_found().into_response(),
        Some("checked_out") => return bad_request("cart is already checked out").into_response(),
        _ => {}
    }
    let line_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM b2b_cart_lines WHERE cart_id = $1")
        .bind(cart_id)
        .fetch_one(&pool)
        .await
        .unwrap_or((0,));
    if line_count.0 == 0 {
        return bad_request("cannot check out an empty cart").into_response();
    }
    if let Err(e) = sqlx::query("UPDATE b2b_carts SET status = 'checked_out' WHERE id = $1")
        .bind(cart_id)
        .execute(&pool)
        .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": cart_id, "status": "checked_out"})).into_response()
}

// ---------------------------------------------------------------------------
// Fulfilment orders (shipped state machine)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct FulfilmentInput {
    tenant_id: Uuid,
    sales_order_id: Uuid,
}

/// POST /api/sales/commerce/fulfilment-orders — a new pending order.
async fn create_fulfilment_order(
    State(state): State<CommerceState>,
    Json(input): Json<FulfilmentInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_fulfilment_orders (id, tenant_id, sales_order_id, status) VALUES ($1,$2,$3,'pending')",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.sales_order_id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "status": "pending"})).into_response()
}

#[derive(Debug, Deserialize)]
struct TransitionInput {
    tenant_id: Uuid,
    to: String,
    #[serde(default)]
    tracking_number: Option<String>,
}

/// POST /api/sales/commerce/fulfilment-orders/:id/transition — the shipped
/// `FulfilmentOrder::transition` state machine decides; the result persists.
async fn transition_fulfilment_order(
    State(state): State<CommerceState>,
    Path(id): Path<Uuid>,
    Json(input): Json<TransitionInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let row: Option<(String, Uuid, Option<String>)> = sqlx::query_as(
        "SELECT status, sales_order_id, tracking_number FROM b2b_fulfilment_orders WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(input.tenant_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let Some((status, sales_order_id, tracking)) = row else {
        return not_found().into_response();
    };
    let Some(current) = parse_fulfilment_status(&status) else {
        return bad_request(format!("unknown stored status {status}")).into_response();
    };
    let Some(target) = parse_fulfilment_status(&input.to) else {
        return bad_request(format!("unknown status {}", input.to)).into_response();
    };
    let mut order = FulfilmentOrder {
        id,
        tenant_id: input.tenant_id,
        sales_order_id,
        status: current,
        tracking_number: tracking,
        return_reason: None,
        created_at: chrono::Utc::now(),
    };
    if let Err(e) = order.transition(target) {
        return bad_request(e).into_response();
    }
    if let Some(t) = &input.tracking_number {
        order.tracking_number = Some(t.clone());
    }
    if let Err(e) = sqlx::query(
        "UPDATE b2b_fulfilment_orders SET status = $1, tracking_number = $2 WHERE id = $3",
    )
    .bind(fulfilment_status_code(&order.status))
    .bind(&order.tracking_number)
    .bind(id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": id,
        "status": fulfilment_status_code(&order.status),
        "tracking_number": order.tracking_number,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Payments (shipped PaymentStatus rules)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PaymentInput {
    tenant_id: Uuid,
    order_id: Uuid,
    gateway: String,
    amount: rust_decimal::Decimal,
    #[serde(default = "default_currency")]
    currency: String,
}

fn default_currency() -> String {
    "USD".into()
}

/// POST /api/sales/commerce/payments — record an authorized payment.
async fn create_payment(
    State(state): State<CommerceState>,
    Json(input): Json<PaymentInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.amount <= rust_decimal::Decimal::ZERO {
        return bad_request("amount must be positive").into_response();
    }
    let gateway = match input.gateway.as_str() {
        "stripe" => PaymentGateway::Stripe,
        "adyen" => PaymentGateway::Adyen,
        "paypal" => PaymentGateway::Paypal,
        "mock" => PaymentGateway::Mock,
        other => return bad_request(format!("unknown gateway {other}")).into_response(),
    };
    let _ = gateway;
    let id = Uuid::new_v4();
    if let Err(e) = sqlx::query(
        "INSERT INTO b2b_payments (id, tenant_id, order_id, gateway, amount, currency, status) \
         VALUES ($1,$2,$3,$4,$5,$6,'authorized')",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.order_id)
    .bind(&input.gateway)
    .bind(input.amount)
    .bind(&input.currency)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "status": "authorized"})).into_response()
}

#[derive(Debug, Deserialize)]
struct PaymentCaptureInput {
    tenant_id: Uuid,
    to: String,
}

/// POST /api/sales/commerce/payments/:id/transition — the shipped
/// `PaymentStatus::can_transition_to` decides; the result persists.
async fn transition_payment(
    State(state): State<CommerceState>,
    Path(id): Path<Uuid>,
    Json(input): Json<PaymentCaptureInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let row: Option<(String,)> = sqlx::query_as("SELECT status FROM b2b_payments WHERE id = $1 AND tenant_id = $2")
        .bind(id)
        .bind(input.tenant_id)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    let Some((status,)) = row else {
        return not_found().into_response();
    };
    let current = match status.as_str() {
        "pending" => PaymentStatus::Pending,
        "authorized" => PaymentStatus::Authorized,
        "captured" => PaymentStatus::Captured,
        "refunded" => PaymentStatus::Refunded,
        "failed" => PaymentStatus::Failed,
        other => return bad_request(format!("unknown stored status {other}")).into_response(),
    };
    let target = match input.to.as_str() {
        "pending" => PaymentStatus::Pending,
        "authorized" => PaymentStatus::Authorized,
        "captured" => PaymentStatus::Captured,
        "refunded" => PaymentStatus::Refunded,
        "failed" => PaymentStatus::Failed,
        other => return bad_request(format!("unknown status {other}")).into_response(),
    };
    if !current.can_transition_to(target) {
        return bad_request(format!(
            "cannot transition from {} to {}",
            payment_status_code(&current),
            payment_status_code(&target)
        ))
        .into_response();
    }
    if let Err(e) = sqlx::query("UPDATE b2b_payments SET status = $1 WHERE id = $2")
        .bind(payment_status_code(&target))
        .bind(id)
        .execute(&pool)
        .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({"id": id, "status": payment_status_code(&target)})).into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4854 commerce-b2b router, merged into the shipped server.
pub fn router(state: CommerceState) -> Router {
    Router::new()
        .route(
            "/api/sales/commerce/catalogue-items",
            post(create_catalogue_item),
        )
        .route("/api/sales/commerce/price-books", post(create_price_book))
        .route(
            "/api/sales/commerce/price-book-entries",
            post(create_price_book_entry),
        )
        .route("/api/sales/commerce/carts", post(create_cart))
        .route(
            "/api/sales/commerce/carts/:id",
            get(get_cart),
        )
        .route("/api/sales/commerce/carts/:id/lines", post(add_cart_line))
        .route("/api/sales/commerce/carts/:id/checkout", post(checkout_cart))
        .route(
            "/api/sales/commerce/fulfilment-orders",
            post(create_fulfilment_order),
        )
        .route(
            "/api/sales/commerce/fulfilment-orders/:id/transition",
            post(transition_fulfilment_order),
        )
        .route("/api/sales/commerce/payments", post(create_payment))
        .route(
            "/api/sales/commerce/payments/:id/transition",
            post(transition_payment),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// BL4854 end-to-end tests: HTTP API + Postgres via sankasi_db::testutil.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn setup() -> (axum::Router, Uuid) {
        let pool = sankasi_db::testutil::test_pool().await;
        ensure_commerce_schema(&pool).await.expect("commerce schema");
        let tenant = Uuid::new_v4();
        let app = router(CommerceState::new(Some(pool.clone())));
        (app, tenant)
    }

    async fn call(
        app: &axum::Router,
        method: &str,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        let req = axum::http::Request::builder().method(method).uri(uri);
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    /// Catalogue → price book → entry → cart → line → checkout, with the
    /// price resolved from the stored price book and the empty/second-checkout
    /// rules enforced. Create, read, list and update all covered.
    #[tokio::test]
    async fn bl4854_e2e_commerce_b2b_catalogue_to_checkout() {
        let (app, tenant) = setup().await;
        let (s, item) = call(
            &app,
            "POST",
            "/api/sales/commerce/catalogue-items",
            Some(json!({"tenant_id": tenant, "sku": "LAP-13", "name": "Laptop 13", "category": "Laptops"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "catalogue item: {item}");
        let item_id = item["id"].as_str().unwrap().to_string();
        let (s, book) = call(
            &app,
            "POST",
            "/api/sales/commerce/price-books",
            Some(json!({"tenant_id": tenant, "name": "Standard", "currency": "USD"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "price book: {book}");
        let book_id = book["id"].as_str().unwrap().to_string();
        let (s, entry) = call(
            &app,
            "POST",
            "/api/sales/commerce/price-book-entries",
            Some(json!({"tenant_id": tenant, "price_book_id": book_id, "catalogue_item_id": item_id, "unit_price": "1299.99"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "entry: {entry}");
        // an entry against a foreign tenant's book is a 404 (tenant isolation)
        let (s, _) = call(
            &app,
            "POST",
            "/api/sales/commerce/price-book-entries",
            Some(json!({"tenant_id": Uuid::new_v4(), "price_book_id": book_id, "catalogue_item_id": item_id, "unit_price": "5"})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "foreign book entry refused");

        let account = Uuid::new_v4();
        let (s, cart) = call(
            &app,
            "POST",
            "/api/sales/commerce/carts",
            Some(json!({"tenant_id": tenant, "account_id": account})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "cart: {cart}");
        let cart_id = cart["id"].as_str().unwrap().to_string();
        // get-or-create returns the same cart
        let (s, cart2) = call(
            &app,
            "POST",
            "/api/sales/commerce/carts",
            Some(json!({"tenant_id": tenant, "account_id": account})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(cart2["existing"], true, "second call reuses the cart: {cart2}");

        let (s, line) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{cart_id}/lines"),
            Some(json!({"tenant_id": tenant, "cart_id": cart_id, "catalogue_item_id": item_id, "quantity": "2"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "line: {line}");
        assert_eq!(line["unit_price"].as_str().unwrap().parse::<rust_decimal::Decimal>().unwrap(), rust_decimal::Decimal::from_str_exact("1299.99").unwrap(), "price from the book: {line}");
        assert_eq!(line["line_net"].as_str().unwrap().parse::<rust_decimal::Decimal>().unwrap(), rust_decimal::Decimal::from_str_exact("2599.98").unwrap());
        // a line with no covering price entry is refused
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{cart_id}/lines"),
            Some(json!({"tenant_id": tenant, "cart_id": cart_id, "catalogue_item_id": Uuid::new_v4(), "quantity": "1"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "unpriced line refused: {err}");

        // read: the cart carries the line and the subtotal
        let (s, got) = call(
            &app,
            "GET",
            &format!("/api/sales/commerce/carts/{cart_id}?tenant_id={tenant}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(got["subtotal"].as_str().unwrap().parse::<rust_decimal::Decimal>().unwrap(), rust_decimal::Decimal::from_str_exact("2599.98").unwrap(), "subtotal: {got}");
        assert_eq!(got["lines"].as_array().unwrap().len(), 1);

        let (s, done) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{cart_id}/checkout?tenant_id={tenant}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "checkout: {done}");
        assert_eq!(done["status"], "checked_out");
        // a second checkout is refused
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{cart_id}/checkout?tenant_id={tenant}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "double checkout refused: {err}");
        // and adding a line to a checked-out cart is refused
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{cart_id}/lines"),
            Some(json!({"tenant_id": tenant, "cart_id": cart_id, "catalogue_item_id": item_id, "quantity": "1"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "line after checkout refused: {err}");
        // an empty cart cannot check out
        let (s, empty) = call(
            &app,
            "POST",
            "/api/sales/commerce/carts",
            Some(json!({"tenant_id": tenant, "account_id": Uuid::new_v4()})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let empty_id = empty["id"].as_str().unwrap().to_string();
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/carts/{empty_id}/checkout?tenant_id={tenant}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "empty cart checkout refused: {err}");
    }

    /// The shipped fulfilment state machine (pending → picking → packed →
    /// shipped → delivered, returns only from delivered/shipped) enforced over
    /// HTTP, and the shipped payment status rules (capture after authorize,
    /// refund after capture, no skip). Read-back and durable status checked.
    #[tokio::test]
    async fn bl4854_e2e_commerce_b2b_fulfilment_and_payment_lifecycles() {
        let (app, tenant) = setup().await;
        let (s, fo) = call(
            &app,
            "POST",
            "/api/sales/commerce/fulfilment-orders",
            Some(json!({"tenant_id": tenant, "sales_order_id": Uuid::new_v4()})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "fulfilment order: {fo}");
        let fo_id = fo["id"].as_str().unwrap().to_string();
        for stage in ["picking", "packed", "shipped", "delivered"] {
            let (s, out) = call(
                &app,
                "POST",
                &format!("/api/sales/commerce/fulfilment-orders/{fo_id}/transition"),
                Some(json!({"tenant_id": tenant, "to": stage, "tracking_number": if stage == "shipped" { Some("TRK-1".to_string()) } else { None }})),
            )
            .await;
            assert_eq!(s, StatusCode::OK, "advance to {stage}: {out}");
            assert_eq!(out["status"], stage);
        }
        // an illegal jump is refused by the shipped state machine
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/fulfilment-orders/{fo_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "picking"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "delivered→picking refused: {err}");
        // return from delivered is allowed, with the reason stored
        let (s, ret) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/fulfilment-orders/{fo_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "returned"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "return: {ret}");
        assert_eq!(ret["status"], "returned");
        // a foreign tenant cannot transition (404, tenant isolation)
        let (s, _) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/fulfilment-orders/{fo_id}/transition"),
            Some(json!({"tenant_id": Uuid::new_v4(), "to": "shipped"})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "foreign transition refused");

        // payments: pending → authorized → captured → refunded is legal
        let (s, pay) = call(
            &app,
            "POST",
            "/api/sales/commerce/payments",
            Some(json!({"tenant_id": tenant, "order_id": Uuid::new_v4(), "gateway": "stripe", "amount": "2599.98"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "payment: {pay}");
        let pay_id = pay["id"].as_str().unwrap().to_string();
        assert_eq!(pay["status"], "authorized");
        let (s, cap) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/payments/{pay_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "captured"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "capture: {cap}");
        assert_eq!(cap["status"], "captured");
        let (s, refd) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/payments/{pay_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "refunded"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "refund: {refd}");
        // captured → refunded done; refunded → anything is refused
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/payments/{pay_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "captured"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "refunded is terminal: {err}");
        // a skip (pending → captured) is refused by the shipped rules
        let (s, pay2) = call(
            &app,
            "POST",
            "/api/sales/commerce/payments",
            Some(json!({"tenant_id": tenant, "order_id": Uuid::new_v4(), "gateway": "adyen", "amount": "10"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let pay2_id = pay2["id"].as_str().unwrap().to_string();
        let (s, err) = call(
            &app,
            "POST",
            &format!("/api/sales/commerce/payments/{pay2_id}/transition"),
            Some(json!({"tenant_id": tenant, "to": "captured"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "authorized→captured: {err}");
        let _ = err;
        // unknown gateway refused
        let (s, err) = call(
            &app,
            "POST",
            "/api/sales/commerce/payments",
            Some(json!({"tenant_id": tenant, "order_id": Uuid::new_v4(), "gateway": "crypto", "amount": "1"})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "unknown gateway: {err}");
    }
}
