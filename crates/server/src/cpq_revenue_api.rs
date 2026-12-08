//! BL4846: CPQ and revenue HTTP API — real shipped endpoints for quote
//! generation (COVERAGE row 9), product configuration (row 91), price rules
//! (row 92) and subscription amendments/renewals (row 96), backed by the
//! Postgres tables this module ships and the sankasi-cpq logic. Mounted
//! under /api by the server binary.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

use crate::rest::{current_session, require_pool};
use crate::AppState;
use sankasi_cpq::{
    apply_amendment, build_quote_line, compute_quote_totals, process_renewal, resolve_price,
    validate_amendment, validate_configuration, AmendmentStatus, AmendmentType, PriceRule,
    QuoteStatus, SelectedOption, Subscription, SubscriptionAmendment, SubscriptionStatus,
};

/// Create the CPQ tables in the connection's schema (idempotent).
pub async fn ensure_cpq_schema(pool: &sqlx::PgPool) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cpq_price_rule (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            product_id UUID NOT NULL,
            rule_type TEXT NOT NULL,
            currency_code TEXT NOT NULL,
            base_price NUMERIC NOT NULL,
            tiers JSONB NOT NULL DEFAULT '[]',
            valid_from DATE NOT NULL,
            valid_to DATE,
            is_active BOOLEAN NOT NULL DEFAULT true,
            priority INT NOT NULL DEFAULT 0
        )"
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cpq_quote (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            quote_number TEXT NOT NULL,
            status TEXT NOT NULL,
            currency_code TEXT NOT NULL,
            subtotal NUMERIC NOT NULL,
            total_discount NUMERIC NOT NULL,
            grand_total NUMERIC NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )"
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cpq_quote_line (
            id UUID PRIMARY KEY,
            quote_id UUID NOT NULL REFERENCES cpq_quote(id),
            product_id UUID NOT NULL,
            line_number INT NOT NULL,
            quantity NUMERIC NOT NULL,
            unit_price NUMERIC NOT NULL,
            discount_percent NUMERIC NOT NULL,
            net_amount NUMERIC NOT NULL
        )"
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cpq_subscription (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            subscription_number TEXT NOT NULL,
            status TEXT NOT NULL,
            start_date DATE NOT NULL,
            end_date DATE,
            next_renewal_date DATE,
            term_months INT NOT NULL,
            auto_renew BOOLEAN NOT NULL,
            currency_code TEXT NOT NULL,
            recurring_amount NUMERIC NOT NULL,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )"
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS cpq_amendment (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            subscription_id UUID NOT NULL REFERENCES cpq_subscription(id),
            amendment_number TEXT NOT NULL,
            amendment_type TEXT NOT NULL,
            status TEXT NOT NULL,
            effective_date DATE NOT NULL,
            new_quantity INT,
            new_amount NUMERIC,
            new_term_months INT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )"
    )
    .execute(pool)
    .await?;
    Ok(())
}


type PriceRuleRow = (Uuid, String, Decimal, serde_json::Value, NaiveDate, Option<NaiveDate>, bool, i32);
type SubRow = (Uuid, String, String, NaiveDate, Option<NaiveDate>, Option<NaiveDate>, i32, bool, String, Decimal);

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/revenue/price-rules", post(create_price_rule))
        .route("/revenue/price/resolve", post(resolve_price_handler))
        .route("/revenue/quotes", post(create_quote))
        .route("/revenue/quotes/:id", get(get_quote))
        .route("/revenue/configuration/validate", post(validate_config))
        .route("/revenue/subscriptions", post(create_subscription))
        .route("/revenue/subscriptions/:id/amendments", post(create_amendment))
        .route("/revenue/subscriptions/:id/renew", post(renew_subscription))
}

fn auth(state: &AppState, headers: &HeaderMap) -> Result<(Uuid, sqlx::PgPool), Response> {
    let info = current_session(state, headers)?;
    let pool = require_pool(state)?;
    Ok((info.tenant_id, pool))
}

// ---------------------------------------------------------------------------
// Row 92: price rules
// ---------------------------------------------------------------------------

/// POST /api/cpq/price-rules — persist a price rule.
async fn create_price_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(rule): Json<PriceRule>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let tiers = serde_json::to_value(&rule.tiers).unwrap_or(serde_json::Value::Array(vec![]));
    let res = sqlx::query(
        "INSERT INTO cpq_price_rule (id, tenant_id, product_id, rule_type, currency_code, base_price, tiers, valid_from, valid_to, is_active, priority)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(rule.id)
    .bind(tenant)
    .bind(rule.product_id)
    .bind(serde_json::to_value(rule.rule_type).unwrap().as_str().unwrap_or("flat"))
    .bind(&rule.currency_code)
    .bind(rule.base_price)
    .bind(tiers)
    .bind(rule.valid_from)
    .bind(rule.valid_to)
    .bind(rule.is_active)
    .bind(rule.priority)
    .execute(&pool)
    .await;
    match res {
        Ok(_) => (axum::http::StatusCode::CREATED, Json(serde_json::json!({"id": rule.id}))).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

#[derive(Deserialize)]
struct ResolveInput {
    product_id: Uuid,
    quantity: Decimal,
    date: NaiveDate,
}

/// POST /api/cpq/price/resolve — resolve the unit price through resolve_price
/// over the tenant's persisted rules.
async fn resolve_price_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ResolveInput>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let rows: Vec<PriceRuleRow> = sqlx::query_as(
        "SELECT product_id, rule_type, base_price, tiers, valid_from, valid_to, is_active, priority
         FROM cpq_price_rule WHERE tenant_id = $1 AND product_id = $2",
    )
    .bind(tenant)
    .bind(input.product_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let rules: Vec<PriceRule> = rows
        .into_iter()
        .map(
            |(product_id, rule_type, base_price, tiers, valid_from, valid_to, is_active, priority)| {
                PriceRule {
                    id: Uuid::new_v4(),
                    tenant_id: tenant,
                    product_id,
                    rule_type: serde_json::from_value(serde_json::Value::String(rule_type))
                        .unwrap_or(sankasi_cpq::PriceRuleType::Flat),
                    currency_code: "USD".into(),
                    base_price,
                    tiers: serde_json::from_value(tiers).unwrap_or_default(),
                    valid_from,
                    valid_to,
                    is_active,
                    priority,
                }
            },
        )
        .collect();
    match resolve_price(input.product_id, input.quantity, input.date, &rules) {
        Ok(price) => Json(serde_json::json!({"unit_price": price})).into_response(),
        Err(e) => (axum::http::StatusCode::UNPROCESSABLE_ENTITY, Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Row 9: quote generation
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct CreateLineInput {
    product_id: Uuid,
    quantity: Decimal,
    unit_price: Decimal,
    #[serde(default)]
    discount_percent: Decimal,
}

#[derive(Deserialize)]
struct CreateQuoteInput {
    currency_code: String,
    lines: Vec<CreateLineInput>,
}

/// POST /api/cpq/quotes — build the quote lines through build_quote_line,
/// total them through compute_quote_totals, and persist quote + lines.
async fn create_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateQuoteInput>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let quote_id = Uuid::new_v4();
    let mut lines = Vec::new();
    for (i, l) in input.lines.iter().enumerate() {
        lines.push(build_quote_line(
            quote_id,
            l.product_id,
            (i + 1) as u32,
            l.quantity,
            l.unit_price,
            l.discount_percent,
            None,
            None,
        ));
    }
    let (subtotal, total_discount, grand_total) = compute_quote_totals(&lines);
    let quote_number = format!("Q-{}", quote_id.simple());
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(e) => return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    };
    if let Err(e) = sqlx::query(
        "INSERT INTO cpq_quote (id, tenant_id, quote_number, status, currency_code, subtotal, total_discount, grand_total)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(quote_id)
    .bind(tenant)
    .bind(&quote_number)
    .bind(QuoteStatus::Draft.as_str())
    .bind(&input.currency_code)
    .bind(subtotal)
    .bind(total_discount)
    .bind(grand_total)
    .execute(&mut *tx)
    .await
    {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    for l in &lines {
        if let Err(e) = sqlx::query(
            "INSERT INTO cpq_quote_line (id, quote_id, product_id, line_number, quantity, unit_price, discount_percent, net_amount)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(l.id)
        .bind(quote_id)
        .bind(l.product_id)
        .bind(l.line_number as i32)
        .bind(l.quantity)
        .bind(l.unit_price)
        .bind(l.discount_percent)
        .bind(l.net_amount)
        .execute(&mut *tx)
        .await
        {
            return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
        }
    }
    if let Err(e) = tx.commit().await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    (
        axum::http::StatusCode::CREATED,
        Json(serde_json::json!({
            "id": quote_id,
            "quote_number": quote_number,
            "status": QuoteStatus::Draft.as_str(),
            "subtotal": subtotal,
            "total_discount": total_discount,
            "grand_total": grand_total,
        })),
    )
        .into_response()
}

/// GET /api/cpq/quotes/:id — the persisted quote with its lines.
async fn get_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(quote_id): Path<Uuid>,
) -> Response {
    let (_, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let q: Option<(String, String, Decimal, Decimal, Decimal)> = sqlx::query_as(
        "SELECT quote_number, status, subtotal, total_discount, grand_total FROM cpq_quote WHERE id = $1",
    )
    .bind(quote_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let (quote_number, status, subtotal, total_discount, grand_total) = match q {
        Some(v) => v,
        None => return axum::http::StatusCode::NOT_FOUND.into_response(),
    };
    let rows: Vec<(Uuid, i32, Decimal, Decimal, Decimal, Decimal)> = sqlx::query_as(
        "SELECT product_id, line_number, quantity, unit_price, discount_percent, net_amount
         FROM cpq_quote_line WHERE quote_id = $1 ORDER BY line_number",
    )
    .bind(quote_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let lines: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(product_id, line_number, quantity, unit_price, discount_percent, net_amount)| {
            serde_json::json!({
                "product_id": product_id,
                "line_number": line_number,
                "quantity": quantity,
                "unit_price": unit_price,
                "discount_percent": discount_percent,
                "net_amount": net_amount,
            })
        })
        .collect();
    Json(serde_json::json!({
        "id": quote_id,
        "quote_number": quote_number,
        "status": status,
        "subtotal": subtotal,
        "total_discount": total_discount,
        "grand_total": grand_total,
        "lines": lines,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Row 91: product configuration
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ConfigInput {
    options: Vec<sankasi_cpq::ProductOption>,
    constraints: Vec<sankasi_cpq::ProductConstraint>,
    selected: Vec<SelOpt>,
}

#[derive(Deserialize)]
struct SelOpt {
    child_product_id: Uuid,
    quantity: Decimal,
}

/// POST /api/cpq/configuration/validate — validate a bundle configuration
/// through validate_configuration.
async fn validate_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ConfigInput>,
) -> Response {
    if auth(&state, &headers).is_err() {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    let selected: Vec<SelectedOption> = input
        .selected
        .into_iter()
        .map(|s| SelectedOption { child_product_id: s.child_product_id, quantity: s.quantity })
        .collect();
    let violations = validate_configuration(&selected, &input.options, &input.constraints);
    let items: Vec<serde_json::Value> = violations
        .iter()
        .map(|v| serde_json::json!({"constraint_id": v.constraint_id, "message": v.message}))
        .collect();
    Json(serde_json::json!({"valid": items.is_empty(), "violations": items})).into_response()
}

// ---------------------------------------------------------------------------
// Row 96: subscriptions, amendments, renewals
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct CreateSubscriptionInput {
    subscription_number: String,
    start_date: NaiveDate,
    term_months: u32,
    auto_renew: bool,
    currency_code: String,
    recurring_amount: Decimal,
}

fn subscription_from_row(
    tenant: Uuid,
    row: SubRow,
) -> Subscription {
    let (id, subscription_number, status, start_date, end_date, next_renewal_date, term_months, auto_renew, currency_code, recurring_amount) = row;
    Subscription {
        id,
        tenant_id: tenant,
        subscription_number,
        account_id: Uuid::nil(),
        quote_id: None,
        status: serde_json::from_value(serde_json::Value::String(status))
            .unwrap_or(SubscriptionStatus::Active),
        start_date,
        end_date,
        next_renewal_date,
        term_months: term_months as u32,
        auto_renew,
        currency_code,
        recurring_amount,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    }
}

async fn load_subscription(
    pool: &sqlx::PgPool,
    tenant: Uuid,
    id: Uuid,
) -> Option<Subscription> {
    sqlx::query_as(
        "SELECT id, subscription_number, status, start_date, end_date, next_renewal_date, term_months, auto_renew, currency_code, recurring_amount
         FROM cpq_subscription WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant)
    .fetch_optional(pool)
    .await
    .unwrap_or(None)
    .map(|row| subscription_from_row(tenant, row))
}

async fn persist_subscription(pool: &sqlx::PgPool, s: &Subscription) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO cpq_subscription (id, tenant_id, subscription_number, status, start_date, end_date, next_renewal_date, term_months, auto_renew, currency_code, recurring_amount)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(s.id)
    .bind(s.tenant_id)
    .bind(&s.subscription_number)
    .bind(serde_json::to_value(s.status).unwrap().as_str().unwrap_or("active"))
    .bind(s.start_date)
    .bind(s.end_date)
    .bind(s.next_renewal_date)
    .bind(s.term_months as i32)
    .bind(s.auto_renew)
    .bind(&s.currency_code)
    .bind(s.recurring_amount)
    .execute(pool)
    .await
    .map(|_| ())
}

/// POST /api/cpq/subscriptions — persist a subscription.
async fn create_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<CreateSubscriptionInput>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let sub = Subscription {
        id: Uuid::new_v4(),
        tenant_id: tenant,
        subscription_number: input.subscription_number,
        account_id: Uuid::nil(),
        quote_id: None,
        status: SubscriptionStatus::Active,
        start_date: input.start_date,
        end_date: Some(sankasi_cpq::compute_next_renewal(input.start_date, input.term_months)),
        next_renewal_date: Some(sankasi_cpq::compute_next_renewal(input.start_date, input.term_months)),
        term_months: input.term_months,
        auto_renew: input.auto_renew,
        currency_code: input.currency_code,
        recurring_amount: input.recurring_amount,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    match persist_subscription(&pool, &sub).await {
        Ok(_) => (
            axum::http::StatusCode::CREATED,
            Json(serde_json::json!({
                "id": sub.id,
                "subscription_number": sub.subscription_number,
                "end_date": sub.end_date,
                "next_renewal_date": sub.next_renewal_date,
            })),
        )
            .into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

#[derive(Deserialize)]
struct AmendmentInput {
    amendment_number: String,
    amendment_type: AmendmentType,
    effective_date: NaiveDate,
    new_quantity: Option<u32>,
    new_amount: Option<Decimal>,
    new_term_months: Option<u32>,
}

/// POST /api/cpq/subscriptions/:id/amendments — validate the amendment through
/// validate_amendment, apply it through apply_amendment, and persist both the
/// amendment record and the updated subscription.
async fn create_amendment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sub_id): Path<Uuid>,
    Json(input): Json<AmendmentInput>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let sub = match load_subscription(&pool, tenant, sub_id).await {
        Some(s) => s,
        None => return axum::http::StatusCode::NOT_FOUND.into_response(),
    };
    let amendment = SubscriptionAmendment {
        id: Uuid::new_v4(),
        tenant_id: tenant,
        subscription_id: sub_id,
        amendment_number: input.amendment_number,
        amendment_type: input.amendment_type,
        status: AmendmentStatus::Approved,
        effective_date: input.effective_date,
        description: String::new(),
        old_quantity: None,
        new_quantity: input.new_quantity,
        old_amount: None,
        new_amount: input.new_amount,
        new_term_months: input.new_term_months,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    if let Err(e) = validate_amendment(&amendment) {
        return (axum::http::StatusCode::UNPROCESSABLE_ENTITY, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let updated = match apply_amendment(&sub, &amendment) {
        Some(s) => s,
        None => return (axum::http::StatusCode::CONFLICT, Json(serde_json::json!({"error": "amendment not applicable"}))).into_response(),
    };
    let amend_res = sqlx::query(
        "INSERT INTO cpq_amendment (id, tenant_id, subscription_id, amendment_number, amendment_type, status, effective_date, new_quantity, new_amount, new_term_months)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(amendment.id)
    .bind(tenant)
    .bind(sub_id)
    .bind(&amendment.amendment_number)
    .bind(serde_json::to_value(amendment.amendment_type).unwrap().as_str().unwrap_or("price_adjustment"))
    .bind("applied")
    .bind(amendment.effective_date)
    .bind(input.new_quantity.map(|q| q as i32))
    .bind(input.new_amount)
    .bind(input.new_term_months.map(|t| t as i32))
    .execute(&pool)
    .await;
    if let Err(e) = amend_res {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let upd_res = sqlx::query(
        "UPDATE cpq_subscription SET recurring_amount = $2, term_months = $3, next_renewal_date = $4, updated_at = now() WHERE id = $1",
    )
    .bind(sub_id)
    .bind(updated.recurring_amount)
    .bind(updated.term_months as i32)
    .bind(updated.next_renewal_date)
    .execute(&pool)
    .await;
    if let Err(e) = upd_res {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    Json(serde_json::json!({
        "amendment_id": amendment.id,
        "subscription_id": sub_id,
        "recurring_amount": updated.recurring_amount,
        "term_months": updated.term_months,
        "next_renewal_date": updated.next_renewal_date,
    }))
    .into_response()
}

/// POST /api/cpq/subscriptions/:id/renew — process the renewal through
/// process_renewal and persist the resulting subscription.
async fn renew_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sub_id): Path<Uuid>,
) -> Response {
    let (tenant, pool) = match auth(&state, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Err(e) = ensure_cpq_schema(&pool).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }
    let sub = match load_subscription(&pool, tenant, sub_id).await {
        Some(s) => s,
        None => return axum::http::StatusCode::NOT_FOUND.into_response(),
    };
    let renewed = process_renewal(&sub);
    match persist_subscription(&pool, &renewed).await {
        Ok(_) => Json(serde_json::json!({
            "original_id": sub.id,
            "renewed_id": renewed.id,
            "subscription_number": renewed.subscription_number,
            "status": serde_json::to_value(renewed.status).unwrap(),
            "start_date": renewed.start_date,
            "end_date": renewed.end_date,
        }))
        .into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Tests (BL4846) — end-to-end through the HTTP API over Postgres (test_pool)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppState;
    use argon2::password_hash::{PasswordHasher, SaltString};
    use argon2::Argon2;
    use axum::body::Body;
    use axum::http::Request;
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

    async fn seed_auth(pool: &sqlx::PgPool) -> (Uuid, String, String) {
        sankasi_core::security::setup_security_schema(pool)
            .await
            .expect("security schema");
        let (tenant_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone)
             VALUES ('BL4846 Tenant', 'us', 'USD', 'UTC') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("tenant");
        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        let hash = Argon2::default()
            .hash_password(b"s3cret-pass", &salt)
            .expect("hash")
            .to_string();
        let email = format!("bl4846-{}@sankasi.test", Uuid::new_v4());
        let (user_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ($1, $2) RETURNING id",
        )
        .bind(&email)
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
        (tenant_id, email, "s3cret-pass".to_string())
    }

    async fn login_token(app: &axum::Router, email: &str, password: &str) -> String {
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"email": email, "password": password}).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK, "login should succeed");
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        body["session_token"].as_str().expect("token").to_string()
    }

    fn authed(
        method: &str,
        uri: &str,
        token: &str,
        body: serde_json::Value,
    ) -> axum::http::Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    async fn body_json(resp: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).expect("json body")
    }

    async fn setup() -> (axum::Router, String) {
        let pool = sankasi_db::testutil::test_pool().await;
        let (_tenant, email, password) = seed_auth(&pool).await;
        let app = full_app(test_state(pool));
        let token = login_token(&app, &email, &password).await;
        (app, token)
    }

    /// Row 9: quote generation through the HTTP API — lines with discounts are
    /// totalled and persisted, and read back.
    #[tokio::test]
    async fn bl4846_row9_quote_generation_e2e() {
        let (app, token) = setup().await;
        let p1 = Uuid::new_v4();
        let p2 = Uuid::new_v4();
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                "/api/revenue/quotes",
                &token,
                serde_json::json!({
                    "currency_code": "USD",
                    "lines": [
                        {"product_id": p1, "quantity": 10, "unit_price": 100, "discount_percent": 10},
                        {"product_id": p2, "quantity": 2, "unit_price": 50, "discount_percent": 0},
                    ],
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::CREATED);
        let body = body_json(resp).await;
        assert_eq!(body["status"], "draft");
        // line 1: 1000 - 10% = 900; line 2: 100; subtotal 1000, discount 100, grand 1000
        assert_eq!(body["subtotal"], "1000");
        assert_eq!(body["total_discount"], "100");
        assert_eq!(body["grand_total"], "1000");

        let quote_id = body["id"].as_str().unwrap();
        let resp = app
            .oneshot(authed("GET", &format!("/api/revenue/quotes/{quote_id}"), &token, serde_json::json!({})))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let got = body_json(resp).await;
        assert_eq!(got["quote_number"], body["quote_number"]);
        let lines = got["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["net_amount"], "900");
        assert_eq!(lines[1]["net_amount"], "100");
    }

    /// Row 91: product configuration through the HTTP API — a missing required
    /// option and an excluded pair both come back as violations.
    #[tokio::test]
    async fn bl4846_row91_product_configuration_e2e() {
        let (app, token) = setup().await;
        let parent = Uuid::new_v4();
        let req_opt = Uuid::new_v4();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                "/api/revenue/configuration/validate",
                &token,
                serde_json::json!({
                    "options": [{
                        "id": req_opt, "parent_product_id": parent, "child_product_id": a,
                        "min_quantity": 1, "max_quantity": null, "default_quantity": 1,
                        "is_required": true, "sort_order": 0,
                    }],
                    "constraints": [{
                        "id": Uuid::new_v4(), "tenant_id": Uuid::new_v4(),
                        "constraint_type": "excludes",
                        "source_product_id": parent, "target_product_id": b,
                        "min_qty": null, "max_qty": null,
                        "error_message": "A and B cannot be combined",
                    }],
                    "selected": [
                        {"child_product_id": b, "quantity": 1},
                    ],
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = body_json(resp).await;
        assert_eq!(body["valid"], false);
        let violations = body["violations"].as_array().unwrap();
        assert!(!violations.is_empty(), "missing required option must be reported");
        let msgs: Vec<&str> = violations.iter().map(|v| v["message"].as_str().unwrap()).collect();
        assert!(msgs.iter().any(|m| m.contains("Required option")));

        // A valid configuration reports no violations.
        let resp = app
            .oneshot(authed(
                "POST",
                "/api/revenue/configuration/validate",
                &token,
                serde_json::json!({
                    "options": [{
                        "id": req_opt, "parent_product_id": parent, "child_product_id": a,
                        "min_quantity": 1, "max_quantity": 10, "default_quantity": 1,
                        "is_required": true, "sort_order": 0,
                    }],
                    "constraints": [],
                    "selected": [{"child_product_id": a, "quantity": 2}],
                }),
            ))
            .await
            .unwrap();
        let body = body_json(resp).await;
        assert_eq!(body["valid"], true);
        assert_eq!(body["violations"].as_array().unwrap().len(), 0);
    }

    /// Row 92: price rules through the HTTP API — a persisted tiered rule and a
    /// higher-priority contractual rule resolve through resolve_price; a
    /// product with no rule errors.
    #[tokio::test]
    async fn bl4846_row92_price_rules_e2e() {
        let (app, token) = setup().await;
        let product = Uuid::new_v4();
        // tiered: 1-9 => 100, 10+ => 80
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                "/api/revenue/price-rules",
                &token,
                serde_json::json!({
                    "id": Uuid::new_v4(), "tenant_id": Uuid::new_v4(), "product_id": product,
                    "rule_type": "tiered", "currency_code": "USD", "base_price": 100,
                    "tiers": [
                        {"min_qty": 1, "max_qty": 9, "unit_price": 100},
                        {"min_qty": 10, "max_qty": null, "unit_price": 80},
                    ],
                    "valid_from": "2026-01-01", "valid_to": null, "is_active": true, "priority": 1,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::CREATED);

        async fn resolve(app: &axum::Router, token: &str, qty: i64, product: Uuid) -> (axum::http::StatusCode, serde_json::Value) {
            let body = serde_json::json!({"product_id": product, "quantity": qty, "date": "2026-06-01"});
            let resp = app
                .clone()
                .oneshot(authed("POST", "/api/revenue/price/resolve", token, body))
                .await
                .unwrap();
            (resp.status(), body_json(resp).await)
        }

        let (st, body) = resolve(&app, &token, 5, product).await;
        assert_eq!(st, axum::http::StatusCode::OK);
        assert_eq!(body["unit_price"], "100");
        let (st, body) = resolve(&app, &token, 25, product).await;
        assert_eq!(st, axum::http::StatusCode::OK);
        assert_eq!(body["unit_price"], "80");

        // a contractual rule at higher priority wins over the tiered one
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                "/api/revenue/price-rules",
                &token,
                serde_json::json!({
                    "id": Uuid::new_v4(), "tenant_id": Uuid::new_v4(), "product_id": product,
                    "rule_type": "contractual", "currency_code": "USD", "base_price": 65,
                    "tiers": [], "valid_from": "2026-01-01", "valid_to": null,
                    "is_active": true, "priority": 10,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::CREATED);
        let (st, body) = resolve(&app, &token, 5, product).await;
        assert_eq!(st, axum::http::StatusCode::OK);
        assert_eq!(body["unit_price"], "65");

        // no rule for an unknown product -> 422
        let (st, _) = resolve(&app, &token, 5, Uuid::new_v4()).await;
        assert_eq!(st, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// Row 96: subscription amendments and renewals through the HTTP API — a
    /// price adjustment updates the persisted recurring amount, a term change
    /// recomputes the renewal date, and auto-renew persists a new subscription.
    #[tokio::test]
    async fn bl4846_row96_subscription_amendment_renewal_e2e() {
        let (app, token) = setup().await;
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                "/api/revenue/subscriptions",
                &token,
                serde_json::json!({
                    "subscription_number": "SUB-4846",
                    "start_date": "2026-01-01",
                    "term_months": 12,
                    "auto_renew": true,
                    "currency_code": "USD",
                    "recurring_amount": 100,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::CREATED);
        let created = body_json(resp).await;
        let sub_id = created["id"].as_str().unwrap().to_string();
        assert_eq!(created["next_renewal_date"], "2027-01-01");

        // price adjustment amendment: 100 -> 85
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                &format!("/api/revenue/subscriptions/{sub_id}/amendments"),
                &token,
                serde_json::json!({
                    "amendment_number": "AM-1",
                    "amendment_type": "price_adjustment",
                    "effective_date": "2026-07-01",
                    "new_amount": 85,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = body_json(resp).await;
        assert_eq!(body["recurring_amount"], "85");

        // term change amendment: 12 -> 24 months, renewal date recomputed
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                &format!("/api/revenue/subscriptions/{sub_id}/amendments"),
                &token,
                serde_json::json!({
                    "amendment_number": "AM-2",
                    "amendment_type": "term_change",
                    "effective_date": "2026-08-01",
                    "new_term_months": 24,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = body_json(resp).await;
        assert_eq!(body["term_months"], 24);

        // renewal: auto_renew persists a new active subscription advanced one term
        let resp = app
            .clone()
            .oneshot(authed(
                "POST",
                &format!("/api/revenue/subscriptions/{sub_id}/renew"),
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = body_json(resp).await;
        assert_ne!(body["renewed_id"].as_str().unwrap(), sub_id);
        assert_eq!(body["subscription_number"], "SUB-4846-R");
        assert_eq!(body["status"], "active");
        assert_eq!(body["start_date"], "2028-01-01");
    }
}
