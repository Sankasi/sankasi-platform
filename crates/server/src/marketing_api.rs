//! BL4854: HTTP API surface for the sales crate `marketing`, wired as real
//! axum endpoints over Postgres in the shipped server router. The behaviour
//! comes from the shipped `sankasi-marketing` loyalty engine
//! (`validate_loyalty_programme`, `process_accrual`, `process_redemption`,
//! `resolve_tier`); the API persists programmes and member balances in
//! `mk_loyalty_*` tables so the e2e tests drive the HTTP router against the
//! real database.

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

use sankasi_marketing::bl4645_loyalty::{
    process_accrual, process_redemption, resolve_tier, validate_loyalty_programme,
    AccruePointsInput, LoyaltyMember, LoyaltyProgramme, LoyaltyTier, RedeemPointsInput,
};

/// Shared state for the marketing endpoints (pool optional so the server
/// still boots without DATABASE_URL).
#[derive(Clone)]
pub struct MarketingState {
    pub pool: Option<PgPool>,
}

impl MarketingState {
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

/// Idempotent schema for the marketing loyalty endpoints. Every table is
/// tenant-scoped.
pub async fn ensure_marketing_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS mk_loyalty_programmes (
            id        UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            name      TEXT NOT NULL,
            programme JSONB NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS mk_loyalty_members (
            contact_id    UUID NOT NULL,
            programme_id  UUID NOT NULL,
            tenant_id     UUID NOT NULL,
            current_points  BIGINT NOT NULL DEFAULT 0,
            lifetime_points BIGINT NOT NULL DEFAULT 0,
            tier_name       TEXT NOT NULL,
            PRIMARY KEY (contact_id, programme_id)
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

fn member_row(
    contact_id: Uuid,
    programme_id: Uuid,
    _tenant_id: Uuid,
    current_points: i64,
    lifetime_points: u64,
    tier_name: String,
) -> LoyaltyMember {
    LoyaltyMember {
        contact_id,
        programme_id,
        current_points,
        lifetime_points,
        tier_name,
        last_earned_at: None,
        last_redeemed_at: None,
    }
}

// ---------------------------------------------------------------------------
// Programmes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ProgrammeInput {
    #[allow(dead_code)]
    tenant_id: Uuid,
    name: String,
    points_currency_name: String,
    points_per_currency_unit: rust_decimal::Decimal,
    redemption_rate: rust_decimal::Decimal,
    #[serde(default)]
    min_redemption_points: u64,
    #[serde(default)]
    points_expiry_days: Option<u32>,
    tiers: Vec<TierInput>,
}

#[derive(Debug, Deserialize)]
struct TierInput {
    name: String,
    rank: u32,
    qualification_points: u64,
    multiplier: rust_decimal::Decimal,
    #[serde(default)]
    benefits: Vec<String>,
}

/// POST /api/sales/marketing/loyalty/programmes — validated by the shipped
/// `validate_loyalty_programme`, then persisted.
async fn create_programme(
    State(state): State<MarketingState>,
    Json(input): Json<ProgrammeInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let programme = LoyaltyProgramme {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        name: input.name.clone(),
        points_currency_name: input.points_currency_name.clone(),
        points_per_currency_unit: input.points_per_currency_unit,
        redemption_rate: input.redemption_rate,
        min_redemption_points: input.min_redemption_points,
        points_expiry_days: input.points_expiry_days,
        tiers: input
            .tiers
            .into_iter()
            .map(|t| LoyaltyTier {
                name: t.name,
                rank: t.rank,
                qualification_points: t.qualification_points,
                multiplier: t.multiplier,
                benefits: t.benefits,
            })
            .collect(),
        created_at: chrono::Utc::now(),
    };
    if let Err(e) = validate_loyalty_programme(&programme) {
        return bad_request(e).into_response();
    }
    let doc = match serde_json::to_value(&programme) {
        Ok(d) => d,
        Err(e) => return bad_request(e).into_response(),
    };
    if let Err(e) = sqlx::query(
        "INSERT INTO mk_loyalty_programmes (id, tenant_id, name, programme) VALUES ($1,$2,$3,$4)",
    )
    .bind(programme.id)
    .bind(programme.tenant_id)
    .bind(&programme.name)
    .bind(doc)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": programme.id,
        "name": programme.name,
        "points_currency_name": programme.points_currency_name,
    }))
    .into_response()
}

/// GET /api/sales/marketing/loyalty/programmes/:id?tenant_id=…
async fn get_programme(
    State(state): State<MarketingState>,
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
    let row: Option<(serde_json::Value,)> = sqlx::query_as(
        "SELECT programme FROM mk_loyalty_programmes WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    match row {
        Some((doc,)) => Json(doc).into_response(),
        None => not_found().into_response(),
    }
}

// ---------------------------------------------------------------------------
// Members and points
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct MemberInput {
    tenant_id: Uuid,
    contact_id: Uuid,
    programme_id: Uuid,
}

/// POST /api/sales/marketing/loyalty/members — enrol a contact at tier zero.
async fn create_member(
    State(state): State<MarketingState>,
    Json(input): Json<MemberInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let programme = match load_programme(&pool, input.programme_id, input.tenant_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    let tier = resolve_tier(&programme, 0);
    if let Err(e) = sqlx::query(
        "INSERT INTO mk_loyalty_members (contact_id, programme_id, tenant_id, tier_name) \
         VALUES ($1,$2,$3,$4)",
    )
    .bind(input.contact_id)
    .bind(input.programme_id)
    .bind(input.tenant_id)
    .bind(&tier.name)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "contact_id": input.contact_id,
        "programme_id": input.programme_id,
        "tier": tier.name,
        "current_points": 0,
    }))
    .into_response()
}

async fn load_programme(
    pool: &PgPool,
    id: Uuid,
    tenant: Uuid,
) -> Result<Option<LoyaltyProgramme>, sqlx::Error> {
    let row: Option<(serde_json::Value,)> = sqlx::query_as(
        "SELECT programme FROM mk_loyalty_programmes WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(doc,)| serde_json::from_value(doc).ok()))
}

async fn load_member(
    pool: &PgPool,
    contact: Uuid,
    programme: Uuid,
    tenant: Uuid,
) -> Result<Option<LoyaltyMember>, sqlx::Error> {
    let row: Option<(i64, i64, String)> = sqlx::query_as(
        "SELECT current_points, lifetime_points, tier_name FROM mk_loyalty_members \
         WHERE contact_id = $1 AND programme_id = $2 AND tenant_id = $3",
    )
    .bind(contact)
    .bind(programme)
    .bind(tenant)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(cur, life, tier)| {
        member_row(contact, programme, tenant, cur, life.max(0) as u64, tier)
    }))
}

#[derive(Debug, Deserialize)]
struct AccrueInput {
    tenant_id: Uuid,
    contact_id: Uuid,
    programme_id: Uuid,
    spend_amount: rust_decimal::Decimal,
    #[serde(default)]
    description: String,
}

/// POST /api/sales/marketing/loyalty/accrue — the shipped `process_accrual`
/// over the stored member state; the new balance and tier are persisted.
async fn accrue(
    State(state): State<MarketingState>,
    Json(input): Json<AccrueInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let programme = match load_programme(&pool, input.programme_id, input.tenant_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    let member = match load_member(&pool, input.contact_id, input.programme_id, input.tenant_id).await {
        Ok(Some(m)) => m,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    let accrual = AccruePointsInput {
        contact_id: input.contact_id,
        programme_id: input.programme_id,
        spend_amount: input.spend_amount,
        transaction_date: chrono::Utc::now().date_naive(),
        description: input.description.clone(),
    };
    let result = match process_accrual(&programme, &member, &accrual) {
        Ok(r) => r,
        Err(e) => return bad_request(e).into_response(),
    };
    let new_tier = resolve_tier(&programme, result.new_lifetime).name.clone();
    if let Err(e) = sqlx::query(
        "UPDATE mk_loyalty_members SET current_points = $1, lifetime_points = $2, tier_name = $3 \
         WHERE contact_id = $4 AND programme_id = $5 AND tenant_id = $6",
    )
    .bind(result.new_balance as i64)
    .bind(result.new_lifetime as i64)
    .bind(&new_tier)
    .bind(input.contact_id)
    .bind(input.programme_id)
    .bind(input.tenant_id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "points_earned": result.points_earned,
        "new_balance": result.new_balance,
        "new_lifetime": result.new_lifetime,
        "tier": new_tier,
        "tier_changed": result.tier_changed,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct RedeemInput {
    tenant_id: Uuid,
    contact_id: Uuid,
    programme_id: Uuid,
    points_to_redeem: u64,
    #[serde(default)]
    description: String,
}

/// POST /api/sales/marketing/loyalty/redeem — the shipped `process_redemption`
/// (minimum and balance rules) over the stored member state.
async fn redeem(
    State(state): State<MarketingState>,
    Json(input): Json<RedeemInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let programme = match load_programme(&pool, input.programme_id, input.tenant_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    let member = match load_member(&pool, input.contact_id, input.programme_id, input.tenant_id).await {
        Ok(Some(m)) => m,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    let redemption = RedeemPointsInput {
        contact_id: input.contact_id,
        programme_id: input.programme_id,
        points_to_redeem: input.points_to_redeem,
        description: input.description.clone(),
    };
    let result = match process_redemption(&programme, &member, &redemption) {
        Ok(r) => r,
        Err(e) => return bad_request(e).into_response(),
    };
    if let Err(e) = sqlx::query(
        "UPDATE mk_loyalty_members SET current_points = $1 \
         WHERE contact_id = $2 AND programme_id = $3 AND tenant_id = $4",
    )
    .bind(result.new_balance as i64)
    .bind(input.contact_id)
    .bind(input.programme_id)
    .bind(input.tenant_id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "points_redeemed": result.points_redeemed,
        "currency_value": result.currency_value.to_string(),
        "new_balance": result.new_balance,
    }))
    .into_response()
}

/// GET /api/sales/marketing/loyalty/members?tenant_id=…&programme_id=…
async fn list_members(
    State(state): State<MarketingState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let Some(programme) = params.get("programme_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("programme_id query parameter required").into_response();
    };
    let rows: Vec<(Uuid, i64, i64, String)> = sqlx::query_as(
        "SELECT contact_id, current_points, lifetime_points, tier_name FROM mk_loyalty_members \
         WHERE tenant_id = $1 AND programme_id = $2 ORDER BY lifetime_points DESC",
    )
    .bind(tenant)
    .bind(programme)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(contact, cur, life, tier)| {
            json!({
                "contact_id": contact,
                "current_points": cur,
                "lifetime_points": life,
                "tier": tier,
            })
        })
        .collect();
    Json(json!({"items": items, "total": items.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4854 marketing router, merged into the shipped server.
pub fn router(state: MarketingState) -> Router {
    Router::new()
        .route(
            "/api/sales/marketing/loyalty/programmes",
            post(create_programme),
        )
        .route(
            "/api/sales/marketing/loyalty/programmes/:id",
            get(get_programme),
        )
        .route("/api/sales/marketing/loyalty/members", post(create_member).get(list_members))
        .route("/api/sales/marketing/loyalty/accrue", post(accrue))
        .route("/api/sales/marketing/loyalty/redeem", post(redeem))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// BL4854 end-to-end tests: HTTP API + Postgres via sankasi_db::testutil.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use rust_decimal_macros::dec;
    use tower::ServiceExt;

    async fn setup() -> (axum::Router, sqlx::PgPool, Uuid) {
        let pool = sankasi_db::testutil::test_pool().await;
        ensure_marketing_schema(&pool).await.expect("marketing schema");
        let tenant = Uuid::new_v4();
        let app = router(MarketingState::new(Some(pool.clone())));
        (app, pool, tenant)
    }

    async fn call(
        app: &axum::Router,
        method: &str,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        let req = axum::http::Request::builder()
            .method(method)
            .uri(uri);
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

    fn programme_body(tenant: Uuid) -> serde_json::Value {
        json!({
            "tenant_id": tenant,
            "name": "Star Rewards",
            "points_currency_name": "Stars",
            "points_per_currency_unit": "100",
            "redemption_rate": "0.01",
            "min_redemption_points": 500,
            "tiers": [
                {"name": "Bronze", "rank": 1, "qualification_points": 0, "multiplier": "1.0"},
                {"name": "Gold", "rank": 2, "qualification_points": 5000, "multiplier": "2.0"},
            ],
        })
    }

    /// Create, read, accrue with a tier upgrade, redeem with the shipped
    /// minimum/balance rules, and list — all over the real router and DB.
    #[tokio::test]
    async fn bl4854_e2e_marketing_loyalty_lifecycle() {
        let (app, _pool, tenant) = setup().await;
        let (s, prog) = call(&app, "POST", "/api/sales/marketing/loyalty/programmes", Some(programme_body(tenant))).await;
        assert_eq!(s, StatusCode::OK, "programme created: {prog}");
        let programme_id = prog["id"].as_str().unwrap().to_string();
        // read back
        let (s, got) = call(
            &app,
            "GET",
            &format!("/api/sales/marketing/loyalty/programmes/{programme_id}?tenant_id={tenant}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(got["name"], "Star Rewards");
        assert_eq!(got["tiers"][1]["name"], "Gold");
        // invalid programme rejected by the shipped validator
        let mut bad = programme_body(tenant);
        bad["tiers"] = json!([]);
        let (s, err) = call(&app, "POST", "/api/sales/marketing/loyalty/programmes", Some(bad)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "empty tiers rejected: {err}");

        // enrol two members
        let contact = Uuid::new_v4();
        let (s, m) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/members",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "member enrolled: {m}");
        assert_eq!(m["tier"], "Bronze");

        // accrual: 60 spend x 100 pts x 1.0 = 6000 points -> crosses the Gold
        // qualification (5000), the shipped engine upgrades the tier.
        let (s, a) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/accrue",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id, "spend_amount": "60"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "accrual: {a}");
        assert_eq!(a["points_earned"].as_i64(), Some(6000), "tier 1.0x: {a}");
        assert_eq!(a["tier"], "Gold", "upgraded past 5000: {a}");

        // redemption below the stored minimum refused by the shipped rule
        let (s, err) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/redeem",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id, "points_to_redeem": 100})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "below minimum refused: {err}");

        // a valid redemption: 1000 points x 0.01 = 10 currency units
        let (s, r) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/redeem",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id, "points_to_redeem": 1000})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "redemption: {r}");
        assert_eq!(r["currency_value"].as_str().unwrap().parse::<rust_decimal::Decimal>().unwrap(), rust_decimal::Decimal::from_str_exact("10").unwrap());
        assert_eq!(r["new_balance"].as_i64(), Some(5000));

        // over-balance redemption refused
        let (s, err) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/redeem",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id, "points_to_redeem": 999999})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "insufficient balance refused: {err}");

        // durable state: the member row in Postgres matches the last operation
        let (cur, tier): (i64, String) = sqlx::query_as(
            "SELECT current_points, tier_name FROM mk_loyalty_members \
             WHERE contact_id = $1 AND programme_id = $2",
        )
        .bind(contact)
        .bind(programme_id.parse::<Uuid>().unwrap())
        .fetch_one(&_pool)
        .await
        .unwrap();
        assert_eq!(cur, 5000, "DB balance durable");
        assert_eq!(tier, "Gold", "DB tier durable");
        let (s, list) = call(
            &app,
            "GET",
            &format!("/api/sales/marketing/loyalty/members?tenant_id={tenant}&programme_id={programme_id}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list["total"].as_i64(), Some(1), "one member listed: {list}");
        assert_eq!(list["items"][0]["current_points"].as_i64(), Some(5000), "durable balance: {list}");
        assert_eq!(list["items"][0]["tier"], "Gold");
    }

    /// Tenant isolation: another tenant sees neither the programme nor the
    /// member, and cannot accrue against a foreign programme id.
    #[tokio::test]
    async fn bl4854_e2e_marketing_tenant_isolation() {
        let (app, _pool, tenant) = setup().await;
        let (s, prog) = call(&app, "POST", "/api/sales/marketing/loyalty/programmes", Some(programme_body(tenant))).await;
        assert_eq!(s, StatusCode::OK);
        let programme_id = prog["id"].as_str().unwrap().to_string();
        let contact = Uuid::new_v4();
        let (s, _) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/members",
            Some(json!({"tenant_id": tenant, "contact_id": contact, "programme_id": programme_id})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let other = Uuid::new_v4();
        // a foreign tenant cannot read the programme
        let (s, _) = call(
            &app,
            "GET",
            &format!("/api/sales/marketing/loyalty/programmes/{programme_id}?tenant_id={other}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "foreign read refused");
        // a foreign tenant sees no members
        let (s, list) = call(
            &app,
            "GET",
            &format!("/api/sales/marketing/loyalty/members?tenant_id={other}&programme_id={programme_id}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list["total"].as_i64(), Some(0), "no cross-tenant members: {list}");
        // a foreign tenant cannot accrue on the programme (programme not found)
        let (s, err) = call(
            &app,
            "POST",
            "/api/sales/marketing/loyalty/accrue",
            Some(json!({"tenant_id": other, "contact_id": contact, "programme_id": programme_id, "spend_amount": "10"})),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "foreign accrual refused: {err}");
    }
}
