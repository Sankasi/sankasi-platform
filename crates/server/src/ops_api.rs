//! BL4861: HTTP API end-to-end surface for the operations crates — grc-sod
//! (COVERAGE rows 332/333/334), industries (rows 167/175) and packs
//! (rows 64/356/359). The behaviour comes from the shipped crates
//! (`sankasi-grc-sod`, `sankasi-industries`, `sankasi-packs`); the API
//! persists the resulting records in Postgres, so the tests drive the real
//! axum router end to end against the database.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use sankasi_grc_sod::{
    check_sod_violations, calculate_risk_score, validate_control_test, ControlTest,
    ControlTestResult, RiskLevel, RuleType, SodRule, SodRuleMember,
};
use sankasi_industries::{
    contribute, create_goal, create_profile, record_donation, RiskAppetite,
};
use sankasi_packs::PackRegistry;

/// Shared state: the database pool (optional so the server boots without
/// DATABASE_URL).
#[derive(Clone)]
pub struct OpsState {
    pub pool: Option<PgPool>,
}

impl OpsState {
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

/// Idempotent schema for the ops endpoints. Every table is tenant-scoped.
pub async fn ensure_ops_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS grc_control_tests (
            id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id        UUID NOT NULL,
            control_id       UUID NOT NULL,
            test_plan        TEXT NOT NULL,
            sample_size      INT NOT NULL,
            exceptions_found INT NOT NULL,
            result           TEXT NOT NULL,
            tested_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
            tester_id        UUID NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS grc_sod_rules (
            id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id  UUID NOT NULL,
            name       TEXT NOT NULL,
            risk_level TEXT NOT NULL,
            rule_type  TEXT NOT NULL,
            is_active  BOOLEAN NOT NULL DEFAULT TRUE
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS grc_sod_rule_members (
            id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id         UUID NOT NULL,
            sod_rule_id       UUID NOT NULL,
            permission_set_id UUID NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS grc_sod_violations (
            id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id   UUID NOT NULL,
            sod_rule_id UUID NOT NULL,
            user_id     UUID NOT NULL,
            detected_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fs_profiles (
            id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id     UUID NOT NULL,
            name          TEXT NOT NULL,
            member_ids    JSONB NOT NULL DEFAULT '[]',
            risk_appetite TEXT NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fs_goals (
            id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id      UUID NOT NULL,
            profile_id     UUID NOT NULL,
            name           TEXT NOT NULL,
            target_amount  NUMERIC(18,4) NOT NULL,
            contributed    NUMERIC(18,4) NOT NULL DEFAULT 0
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS np_donations (
            id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id   UUID NOT NULL,
            donor_id    UUID NOT NULL,
            appeal      TEXT NOT NULL,
            amount      NUMERIC(18,4) NOT NULL,
            received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            allocations JSONB NOT NULL DEFAULT '[]'
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// GRC / SoD (rows 332-334)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateControlTestInput {
    pub tenant_id: Uuid,
    pub control_id: Uuid,
    pub test_plan: String,
    pub sample_size: u32,
    pub exceptions_found: u32,
    pub result: String,
    pub tester_id: Uuid,
}

fn parse_result(s: &str) -> Option<ControlTestResult> {
    match s {
        "pass" => Some(ControlTestResult::Pass),
        "fail" => Some(ControlTestResult::Fail),
        "inconclusive" => Some(ControlTestResult::Inconclusive),
        _ => None,
    }
}

async fn create_control_test(
    State(state): State<OpsState>,
    Json(input): Json<CreateControlTestInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let result = parse_result(&input.result).ok_or_else(|| bad_request("unknown result"))?;
    let ct = ControlTest {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        control_id: input.control_id,
        test_plan: input.test_plan,
        sample_size: input.sample_size,
        exceptions_found: input.exceptions_found,
        result,
        remediation_action: None,
        tested_at: chrono::Utc::now(),
        tester_id: input.tester_id,
    };
    validate_control_test(&ct).map_err(bad_request)?;
    let stored = ct.result.as_str().to_string();
    sqlx::query(
        "INSERT INTO grc_control_tests (id, tenant_id, control_id, test_plan, sample_size, exceptions_found, result, tester_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(ct.id)
    .bind(ct.tenant_id)
    .bind(ct.control_id)
    .bind(&ct.test_plan)
    .bind(ct.sample_size as i32)
    .bind(ct.exceptions_found as i32)
    .bind(&stored)
    .bind(ct.tester_id)
    .execute(&pool)
    .await
    .map_err(bad_request)?;
    Ok(Json(json!({"id": ct.id, "result": stored, "requires_remediation": sankasi_grc_sod::requires_remediation(&ct)})))
}

#[derive(Debug, Deserialize)]
pub struct CreateSodRuleInput {
    pub tenant_id: Uuid,
    pub name: String,
    pub risk_level: String,
    pub rule_type: String,
    pub permission_set_ids: Vec<Uuid>,
}

fn parse_risk_level(s: &str) -> Option<RiskLevel> {
    match s {
        "low" => Some(RiskLevel::Low),
        "medium" => Some(RiskLevel::Medium),
        "high" => Some(RiskLevel::High),
        "critical" => Some(RiskLevel::Critical),
        _ => None,
    }
}

async fn create_sod_rule(
    State(state): State<OpsState>,
    Json(input): Json<CreateSodRuleInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let rule_type = match input.rule_type.as_str() {
        "preventive" => RuleType::Preventive,
        "detective" => RuleType::Detective,
        _ => return Err(bad_request("unknown rule_type")),
    };
    let risk = parse_risk_level(&input.risk_level).ok_or_else(|| bad_request("unknown risk_level"))?;
    sankasi_grc_sod::validate_rule_member_count(input.permission_set_ids.len())
        .map_err(bad_request)?;
    let rule = SodRule {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        name: input.name,
        description: None,
        risk_level: risk,
        is_active: true,
        rule_type,
        created_by: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    sqlx::query(
        "INSERT INTO grc_sod_rules (id, tenant_id, name, risk_level, rule_type, is_active)
         VALUES ($1, $2, $3, $4, $5, TRUE)",
    )
    .bind(rule.id)
    .bind(rule.tenant_id)
    .bind(&rule.name)
    .bind(rule.risk_level.as_str())
    .bind(match rule.rule_type {
        RuleType::Preventive => "preventive",
        RuleType::Detective => "detective",
    })
    .execute(&pool)
    .await
    .map_err(bad_request)?;
    for ps in &input.permission_set_ids {
        sqlx::query(
            "INSERT INTO grc_sod_rule_members (tenant_id, sod_rule_id, permission_set_id) VALUES ($1, $2, $3)",
        )
        .bind(rule.tenant_id)
        .bind(rule.id)
        .bind(ps)
        .execute(&pool)
        .await
        .map_err(bad_request)?;
    }
    Ok(Json(json!({"id": rule.id, "members": input.permission_set_ids.len()})))
}

#[derive(Debug, Deserialize)]
pub struct SodCheckInput {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub permission_sets: Vec<Uuid>,
}

async fn sod_check(
    State(state): State<OpsState>,
    Json(input): Json<SodCheckInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    #[derive(sqlx::FromRow)]
    struct RuleRow {
        id: Uuid,
        risk_level: String,
        rule_type: String,
    }
    #[derive(sqlx::FromRow)]
    struct MemberRow {
        sod_rule_id: Uuid,
        permission_set_id: Uuid,
    }
    let rules: Vec<RuleRow> = sqlx::query_as(
        "SELECT id, risk_level, rule_type FROM grc_sod_rules WHERE tenant_id = $1 AND is_active",
    )
    .bind(input.tenant_id)
    .fetch_all(&pool)
    .await
    .map_err(bad_request)?;
    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT sod_rule_id, permission_set_id FROM grc_sod_rule_members WHERE tenant_id = $1",
    )
    .bind(input.tenant_id)
    .fetch_all(&pool)
    .await
    .map_err(bad_request)?;

    let model_rules: Vec<(SodRule, Vec<SodRuleMember>)> = rules
        .iter()
        .map(|r| {
            (
                SodRule {
                    id: r.id,
                    tenant_id: input.tenant_id,
                    name: String::new(),
                    description: None,
                    risk_level: parse_risk_level(&r.risk_level).unwrap_or(RiskLevel::Medium),
                    is_active: true,
                    rule_type: if r.rule_type == "preventive" {
                        RuleType::Preventive
                    } else {
                        RuleType::Detective
                    },
                    created_by: None,
                    created_at: chrono::Utc::now(),
                    updated_at: chrono::Utc::now(),
                },
                members
                    .iter()
                    .filter(|m| m.sod_rule_id == r.id)
                    .map(|m| SodRuleMember {
                        id: Uuid::new_v4(),
                        tenant_id: input.tenant_id,
                        sod_rule_id: m.sod_rule_id,
                        permission_set_id: m.permission_set_id,
                    })
                    .collect(),
            )
        })
        .collect();

    let preventive = check_sod_violations(input.permission_sets.as_slice(), &model_rules);
    let detective = sankasi_grc_sod::detect_sod_violations(input.permission_sets.as_slice(), &model_rules);

    // Persist the preventive hit as a durable violation record.
    if let Some(rule_id) = preventive {
        sqlx::query(
            "INSERT INTO grc_sod_violations (tenant_id, sod_rule_id, user_id) VALUES ($1, $2, $3)",
        )
        .bind(input.tenant_id)
        .bind(rule_id)
        .bind(input.user_id)
        .execute(&pool)
        .await
        .map_err(bad_request)?;
    }

    let levels: Vec<RiskLevel> = detective
        .iter()
        .filter_map(|id| {
            model_rules
                .iter()
                .find(|(r, _)| r.id == *id)
                .map(|(r, _)| r.risk_level)
        })
        .collect();
    let score = calculate_risk_score(&levels, input.permission_sets.len() as u32);
    Ok(Json(json!({
        "user_id": input.user_id,
        "preventive_violation": preventive,
        "detective_violations": detective,
        "risk_score": score,
    })))
}

// ---------------------------------------------------------------------------
// Industries (rows 167, 175)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateProfileInput {
    pub tenant_id: Uuid,
    pub name: String,
    pub member_ids: Vec<Uuid>,
    pub risk_appetite: String,
}

async fn create_fs_profile(
    State(state): State<OpsState>,
    Json(input): Json<CreateProfileInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let risk = match input.risk_appetite.as_str() {
        "conservative" => RiskAppetite::Conservative,
        "moderate" => RiskAppetite::Moderate,
        "aggressive" => RiskAppetite::Aggressive,
        _ => return Err(bad_request("unknown risk_appetite")),
    };
    let profile = create_profile(input.tenant_id, &input.name, input.member_ids.clone(), risk)
        .map_err(bad_request)?;
    sqlx::query(
        "INSERT INTO fs_profiles (id, tenant_id, name, member_ids, risk_appetite) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(profile.id)
    .bind(profile.tenant_id)
    .bind(&profile.name)
    .bind(serde_json::to_value(&input.member_ids).map_err(bad_request)?)
    .bind(input.risk_appetite)
    .execute(&pool)
    .await
    .map_err(bad_request)?;
    Ok(Json(json!({"id": profile.id, "name": profile.name, "members": input.member_ids.len()})))
}

#[derive(Debug, Deserialize)]
pub struct CreateGoalInput {
    pub tenant_id: Uuid,
    pub name: String,
    pub target_amount: rust_decimal::Decimal,
}

async fn create_fs_goal(
    State(state): State<OpsState>,
    Path(profile_id): Path<Uuid>,
    Json(input): Json<CreateGoalInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let profile = load_fs_profile(&pool, profile_id).await?;
    let goal = create_goal(&profile, &input.name, input.target_amount).map_err(bad_request)?;
    sqlx::query(
        "INSERT INTO fs_goals (id, tenant_id, profile_id, name, target_amount, contributed) VALUES ($1, $2, $3, $4, $5, 0)",
    )
    .bind(goal.id)
    .bind(input.tenant_id)
    .bind(profile_id)
    .bind(&goal.name)
    .bind(goal.target_amount)
    .execute(&pool)
    .await
    .map_err(bad_request)?;
    Ok(Json(json!({"id": goal.id, "profile_id": profile_id, "target_amount": goal.target_amount})))
}

async fn load_fs_profile(
    pool: &PgPool,
    id: Uuid,
) -> Result<sankasi_industries::ClientProfile, (StatusCode, Json<serde_json::Value>)> {
    let (tenant_id, name, member_ids, risk): (Uuid, String, serde_json::Value, String) =
        sqlx::query_as("SELECT tenant_id, name, member_ids, risk_appetite FROM fs_profiles WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|_| bad_request("profile not found"))?;
    let members: Vec<Uuid> = serde_json::from_value(member_ids).map_err(bad_request)?;
    let risk = match risk.as_str() {
        "conservative" => RiskAppetite::Conservative,
        "aggressive" => RiskAppetite::Aggressive,
        _ => RiskAppetite::Moderate,
    };
    Ok(sankasi_industries::ClientProfile {
        id,
        tenant_id,
        name,
        member_ids: members,
        risk_appetite: risk,
    })
}

#[derive(Debug, Deserialize)]
pub struct ContributeInput {
    pub amount: rust_decimal::Decimal,
}

async fn fs_contribute(
    State(state): State<OpsState>,
    Path(goal_id): Path<Uuid>,
    Json(input): Json<ContributeInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let (profile_id, target, contributed): (Uuid, rust_decimal::Decimal, rust_decimal::Decimal) =
        sqlx::query_as("SELECT profile_id, target_amount, contributed FROM fs_goals WHERE id = $1")
            .bind(goal_id)
            .fetch_one(&pool)
            .await
            .map_err(|_| bad_request("goal not found"))?;
    let mut goal = sankasi_industries::FinancialGoal {
        id: goal_id,
        profile_id,
        name: String::new(),
        target_amount: target,
        contributed,
    };
    let progress = contribute(&mut goal, input.amount).map_err(bad_request)?;
    sqlx::query("UPDATE fs_goals SET contributed = $2 WHERE id = $1")
        .bind(goal_id)
        .bind(goal.contributed)
        .execute(&pool)
        .await
        .map_err(bad_request)?;
    Ok(Json(json!({
        "goal_id": goal_id,
        "contributed": goal.contributed,
        "target_amount": progress.target_amount,
        "pct": progress.pct,
        "achieved": progress.achieved,
    })))
}

#[derive(Debug, Deserialize)]
pub struct RecordDonationInput {
    pub tenant_id: Uuid,
    pub donor_id: Uuid,
    pub appeal: String,
    pub amount: rust_decimal::Decimal,
    pub allocations: Vec<(Uuid, rust_decimal::Decimal)>,
}

async fn record_np_donation(
    State(state): State<OpsState>,
    Json(input): Json<RecordDonationInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let pool = db_or_503(&state.pool)?;
    let donation = record_donation(
        input.tenant_id,
        input.donor_id,
        &input.appeal,
        input.amount,
        chrono::Utc::now(),
        input.allocations.clone(),
    )
    .map_err(bad_request)?;
    let allocs = serde_json::to_value(&input.allocations).map_err(bad_request)?;
    sqlx::query(
        "INSERT INTO np_donations (id, tenant_id, donor_id, appeal, amount, allocations) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(donation.id)
    .bind(donation.tenant_id)
    .bind(donation.donor_id)
    .bind(&donation.appeal)
    .bind(donation.amount)
    .bind(allocs)
    .execute(&pool)
    .await
    .map_err(bad_request)?;
    Ok(Json(json!({"id": donation.id, "amount": donation.amount, "allocations": input.allocations.len()})))
}

// ---------------------------------------------------------------------------
// Packs (rows 64, 356, 359)
// ---------------------------------------------------------------------------

async fn list_packs() -> Json<serde_json::Value> {
    let registry = PackRegistry::with_defaults();
    Json(json!({"packs": registry.codes()}))
}

#[derive(Debug, Deserialize)]
pub struct UsTaxInput {
    pub tenant: String,
    pub amount: f64,
    pub jurisdiction: Option<String>,
}

async fn us_tax(
    Json(input): Json<UsTaxInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let registry = PackRegistry::with_defaults();
    let pack = registry.get("us").ok_or_else(|| bad_request("us pack missing"))?;
    let tax = pack
        .tax_engine
        .calculate_tax(&input.tenant, input.amount, "sale", input.jurisdiction.as_deref())
        .map_err(bad_request)?;
    Ok(Json(json!({"amount": input.amount, "tax": tax})))
}

#[derive(Debug, Deserialize)]
pub struct ValidateIdInput {
    pub pack: String,
    pub kind: String,
    pub value: String,
}

async fn validate_id(
    Json(input): Json<ValidateIdInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let registry = PackRegistry::with_defaults();
    let pack = registry
        .get(&input.pack)
        .ok_or_else(|| bad_request("unknown pack"))?;
    Ok(Json(json!({"valid": pack.id_validator.validate(&input.kind, &input.value)})))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4861 operations router, merged into the shipped server.
pub fn router(state: OpsState) -> Router {
    Router::new()
        .route("/ops/grc/control-tests", post(create_control_test))
        .route("/ops/grc/sod-rules", post(create_sod_rule))
        .route("/ops/grc/sod/check", post(sod_check))
        .route("/ops/industries/fs/profiles", post(create_fs_profile))
        .route("/ops/industries/fs/profiles/:id/goals", post(create_fs_goal))
        .route("/ops/industries/fs/goals/:id/contribute", post(fs_contribute))
        .route("/ops/industries/np/donations", post(record_np_donation))
        .route("/ops/packs", get(list_packs))
        .route("/ops/packs/us/tax", post(us_tax))
        .route("/ops/packs/validate-id", post(validate_id))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// BL4861 end-to-end tests: HTTP API + Postgres via sankasi_db::testutil.
// Each drives the real axum router end to end and asserts durable Postgres
// state.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn setup() -> (axum::Router, PgPool, Uuid) {
        let pool = sankasi_db::testutil::test_pool().await;
        ensure_ops_schema(&pool).await.expect("ops schema");
        let tenant = Uuid::new_v4();
        let app = router(OpsState::new(Some(pool.clone())));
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
                    .method("GET")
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

    /// Rows 332/333/334: SoD rules, the preventive check with a durable
    /// violation record, risk scoring and control tests over the real router.
    #[tokio::test]
    async fn bl4861_row332_sod_rule_check_violation_and_control_test_e2e() {
        let (app, pool, tenant) = setup().await;
        let ps_a = Uuid::new_v4();
        let ps_b = Uuid::new_v4();

        // Create a preventive SoD rule with two conflicting permission sets.
        let (status, rule) = post_json(
            &app,
            "/ops/grc/sod-rules",
            json!({
                "tenant_id": tenant,
                "name": "vendor create + approve",
                "risk_level": "high",
                "rule_type": "preventive",
                "permission_set_ids": [ps_a, ps_b],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "rule create: {rule}");
        let rule_id = rule["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        // A user holding both sets trips the preventive check; the violation
        // is persisted.
        let user = Uuid::new_v4();
        let (status, check) = post_json(
            &app,
            "/ops/grc/sod/check",
            json!({
                "tenant_id": tenant,
                "user_id": user,
                "permission_sets": [ps_a, ps_b],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "check: {check}");
        assert_eq!(check["preventive_violation"].as_str().unwrap(), rule_id.to_string());
        let violations: i64 = sqlx::query_scalar("SELECT count(*) FROM grc_sod_violations WHERE tenant_id = $1 AND user_id = $2")
            .bind(tenant)
            .bind(user)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(violations, 1, "the preventive hit must be persisted");

        // A control test with exceptions cannot pass and stores durably.
        let (status, ct) = post_json(
            &app,
            "/ops/grc/control-tests",
            json!({
                "tenant_id": tenant,
                "control_id": Uuid::new_v4(),
                "test_plan": "sample 10 vendor payments",
                "sample_size": 10,
                "exceptions_found": 2,
                "result": "fail",
                "tester_id": Uuid::new_v4(),
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "control test: {ct}");
        assert!(ct["requires_remediation"].as_bool().unwrap());
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM grc_control_tests WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, 1);

        // Invalid control test rejected by the shipped validator.
        let (status, bad) = post_json(
            &app,
            "/ops/grc/control-tests",
            json!({
                "tenant_id": tenant,
                "control_id": Uuid::new_v4(),
                "test_plan": "impossible",
                "sample_size": 5,
                "exceptions_found": 9,
                "result": "pass",
                "tester_id": Uuid::new_v4(),
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "exceptions > sample must reject: {bad}");
    }

    /// Rows 167/175: Financial Services profiles + goals and Nonprofit
    /// donations with allocation validation, all persisted.
    #[tokio::test]
    async fn bl4861_row167_row175_industries_profiles_goals_donations_e2e() {
        let (app, pool, tenant) = setup().await;

        // Financial Services: profile -> goal -> contribution drives progress.
        let (status, profile) = post_json(
            &app,
            "/ops/industries/fs/profiles",
            json!({
                "tenant_id": tenant,
                "name": "Sharma household",
                "member_ids": [Uuid::new_v4(), Uuid::new_v4()],
                "risk_appetite": "moderate",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "profile: {profile}");
        let profile_id = profile["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (status, goal) = post_json(
            &app,
            &format!("/ops/industries/fs/profiles/{profile_id}/goals"),
            json!({"tenant_id": tenant, "name": "college fund", "target_amount": "10000"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "goal: {goal}");
        let goal_id = goal["id"].as_str().unwrap().parse::<Uuid>().unwrap();

        let (status, contrib) = post_json(
            &app,
            &format!("/ops/industries/fs/goals/{goal_id}/contribute"),
            json!({"amount": "2500"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "contribute: {contrib}");
        assert_eq!(contrib["pct"].as_str().unwrap(), "0.25");
        assert!(!contrib["achieved"].as_bool().unwrap());
        let stored: (rust_decimal::Decimal, rust_decimal::Decimal) =
            sqlx::query_as("SELECT contributed, target_amount FROM fs_goals WHERE id = $1")
                .bind(goal_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored.0.to_string(), "2500.0000");

        // Nonprofit: a donation whose allocations do not sum is rejected by
        // the shipped model; a valid one persists.
        let (status, bad) = post_json(
            &app,
            "/ops/industries/np/donations",
            json!({
                "tenant_id": tenant,
                "donor_id": Uuid::new_v4(),
                "appeal": "winter drive",
                "amount": "500",
                "allocations": [[Uuid::new_v4(), "300"]],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "mismatched allocations must reject: {bad}");

        let programme = Uuid::new_v4();
        let (status, ok) = post_json(
            &app,
            "/ops/industries/np/donations",
            json!({
                "tenant_id": tenant,
                "donor_id": Uuid::new_v4(),
                "appeal": "winter drive",
                "amount": "500",
                "allocations": [[programme, "500"]],
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "donation: {ok}");
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM np_donations WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, 1);
    }

    /// Rows 64/356/359: the packs registry is reachable over HTTP — list,
    /// US tax engine and identifier validation.
    #[tokio::test]
    async fn bl4861_row64_packs_registry_tax_and_id_validation_e2e() {
        let (app, _pool, _tenant) = setup().await;

        let (status, packs) = get_json(&app, "/ops/packs").await;
        assert_eq!(status, StatusCode::OK);
        let codes = packs["packs"].as_array().unwrap();
        assert!(codes.iter().any(|c| c.as_str().unwrap() == "us"), "us pack listed");

        // US tax engine: 100 at a jurisdiction with a known combined rate.
        let (status, tax) = post_json(
            &app,
            "/ops/packs/us/tax",
            json!({"tenant": "t-1", "amount": 100.0, "jurisdiction": "CA"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "tax: {tax}");
        let tax_amount = tax["tax"].as_f64().unwrap();
        assert!(tax_amount > 0.0, "CA sale of 100 must produce tax, got {tax_amount}");

        // Identifier validation through the pack trait object.
        let (status, ssn_ok) = post_json(
            &app,
            "/ops/packs/validate-id",
            json!({"pack": "us", "kind": "ssn", "value": "123-45-6789"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(ssn_ok["valid"].as_bool().unwrap());

        let (status, pan_bad) = post_json(
            &app,
            "/ops/packs/validate-id",
            json!({"pack": "us", "kind": "ssn", "value": "nope"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!pan_bad["valid"].as_bool().unwrap());

        let (status, unknown) = post_json(
            &app,
            "/ops/packs/validate-id",
            json!({"pack": "zz", "kind": "ssn", "value": "123-45-6789"}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "unknown pack: {unknown}");
    }
}
