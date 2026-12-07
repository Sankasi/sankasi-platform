//! BL4783: Admin and security backend — users, profiles (roles and
//! permissions), segregation-of-duties conflicts (computed through the
//! shipped sankasi-grc-sod rules over real permission assignments), the
//! audit log viewer (the hash-chained `audit_event` table from
//! sankasi-audit) and tenant settings. Merged into the shipped server
//! router like the service and dashboard endpoints.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Shared state for the admin endpoints (the optional DB pool).
#[derive(Clone)]
pub struct AdminState {
    pub pool: Option<PgPool>,
}

impl AdminState {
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

// ---------------------------------------------------------------------------
// Schema (SoD rules live here; users/profiles/audit tables belong to their
// own crates and are ensured by their setup functions)
// ---------------------------------------------------------------------------

/// Create the admin-only tables. Idempotent.
pub async fn ensure_admin_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sod_rule (
            id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id   UUID        NOT NULL,
            name        TEXT        NOT NULL,
            description TEXT,
            risk_level  TEXT        NOT NULL DEFAULT 'medium',
            is_active   BOOLEAN     NOT NULL DEFAULT TRUE,
            rule_type   TEXT        NOT NULL DEFAULT 'detective',
            created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sod_rule_member (
            id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id         UUID NOT NULL,
            sod_rule_id       UUID NOT NULL REFERENCES sod_rule(id) ON DELETE CASCADE,
            permission_set_id UUID NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Shared query params
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ListParams {
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub tenant_id: Option<Uuid>,
}

fn page_bounds(p: &ListParams) -> (i64, i64) {
    let page = p.page.unwrap_or(1).max(1);
    let size = p.page_size.unwrap_or(25).clamp(1, 200);
    (page, size)
}

fn like_pattern(p: &ListParams) -> String {
    match &p.q {
        Some(q) if !q.trim().is_empty() => {
            format!("%{}%", q.trim().replace('%', "\\%").replace('_', "\\_"))
        }
        _ => "%".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Users
// ---------------------------------------------------------------------------

/// GET /api/admin/users — every platform user with their membership profile.
pub async fn list_users(
    State(state): State<AdminState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let (page, size) = page_bounds(&params);
    let pattern = like_pattern(&params);
    let offset = (page - 1) * size;
    let rows: Vec<UserRow> = sqlx::query_as(
        "SELECT u.id, u.email, u.created_at, p.label, m.tenant_id::text
             FROM platform_user u
             LEFT JOIN platform_membership m ON m.user_id = u.id
             LEFT JOIN platform_profile p ON p.id = m.profile_id
             WHERE u.email ILIKE $1
             ORDER BY u.created_at, u.email
             LIMIT $2 OFFSET $3",
    )
    .bind(&pattern)
    .bind(size)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let total: (i64,) =
        sqlx::query_as("SELECT count(*) FROM platform_user u WHERE u.email ILIKE $1")
            .bind(&pattern)
            .fetch_one(&pool)
            .await
            .unwrap_or((0,));
    let users: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, email, created_at, profile, tenant_id)| {
            json!({
                "id": id,
                "email": email,
                "profile": profile,
                "tenant_id": tenant_id,
                "is_active": true,
                "created_at": created_at.to_rfc3339(),
            })
        })
        .collect();
    Json(json!({ "records": users, "total": total.0, "page": page, "page_size": size }))
        .into_response()
}

// ---------------------------------------------------------------------------
// Roles and permissions (profiles + permission sets)
// ---------------------------------------------------------------------------

/// GET /api/admin/profiles — the tenant's profiles (roles) and permission
/// sets with their object-permission grants.
pub async fn list_profiles(
    State(state): State<AdminState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let pattern = like_pattern(&params);
    let profiles: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, api_name, label, is_system FROM platform_profile
         WHERE label ILIKE $1 OR api_name ILIKE $1 ORDER BY label",
    )
    .bind(&pattern)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let mut out: Vec<serde_json::Value> = Vec::new();
    for (id, api_name, label, is_system) in profiles {
        let perms: Vec<(String, bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT object_api, can_create, can_read, can_update, can_delete
             FROM platform_profile_object_perm WHERE profile_id = $1 ORDER BY object_api",
        )
        .bind(id)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        let objects: Vec<serde_json::Value> = perms
            .into_iter()
            .map(|(object, c, r, u, d)| {
                let mut letters = String::new();
                if c {
                    letters.push('C');
                }
                if r {
                    letters.push('R');
                }
                if u {
                    letters.push('U');
                }
                if d {
                    letters.push('D');
                }
                json!({ "object": object, "permissions": letters })
            })
            .collect();
        out.push(json!({
            "id": id, "api_name": api_name, "label": label,
            "is_system": is_system, "kind": "profile",
            "object_permissions": objects,
        }));
    }
    let sets: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, api_name, label FROM platform_permission_set
         WHERE label ILIKE $1 OR api_name ILIKE $1 ORDER BY label",
    )
    .bind(&pattern)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    for (id, api_name, label) in sets {
        let perms: Vec<(String, bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT object_api, can_create, can_read, can_update, can_delete
             FROM platform_ps_object_perm WHERE permission_set_id = $1 ORDER BY object_api",
        )
        .bind(id)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        let objects: Vec<serde_json::Value> = perms
            .into_iter()
            .map(|(object, c, r, u, d)| {
                let mut letters = String::new();
                if c {
                    letters.push('C');
                }
                if r {
                    letters.push('R');
                }
                if u {
                    letters.push('U');
                }
                if d {
                    letters.push('D');
                }
                json!({ "object": object, "permissions": letters })
            })
            .collect();
        out.push(json!({
            "id": id, "api_name": api_name, "label": label,
            "is_system": false, "kind": "permission_set",
            "object_permissions": objects,
        }));
    }
    Json(json!({ "records": out, "total": out.len() })).into_response()
}

// ---------------------------------------------------------------------------
// Segregation of duties (grc-sod over real permission assignments)
// ---------------------------------------------------------------------------

type UserRow = (
    Uuid,
    String,
    chrono::DateTime<chrono::Utc>,
    Option<String>,
    Option<String>,
);
type AuditRow = (
    i64,
    Uuid,
    String,
    String,
    Option<String>,
    Option<serde_json::Value>,
    Option<serde_json::Value>,
    chrono::DateTime<chrono::Utc>,
);

fn risk_level_of(s: &str) -> sankasi_grc_sod::RiskLevel {
    match s {
        "medium" => sankasi_grc_sod::RiskLevel::Medium,
        "high" => sankasi_grc_sod::RiskLevel::High,
        "critical" => sankasi_grc_sod::RiskLevel::Critical,
        _ => sankasi_grc_sod::RiskLevel::Low,
    }
}

fn rule_type_of(s: &str) -> sankasi_grc_sod::RuleType {
    match s {
        "preventive" => sankasi_grc_sod::RuleType::Preventive,
        _ => sankasi_grc_sod::RuleType::Detective,
    }
}

/// GET /api/admin/sod — SoD conflicts: every user's assigned permission sets
/// are checked against the tenant's active SoD rules with the shipped
/// sankasi-grc-sod engine (preventive + detective).
pub async fn list_sod(
    State(state): State<AdminState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    // the rules and their members
    let rules: Vec<(Uuid, String, String, bool, String)> = sqlx::query_as(
        "SELECT id, name, COALESCE(description, ''), is_active, rule_type
         FROM sod_rule WHERE ($1::uuid IS NULL OR tenant_id = $1) ORDER BY name",
    )
    .bind(params.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let mut grc_rules: Vec<(
        sankasi_grc_sod::SodRule,
        Vec<sankasi_grc_sod::SodRuleMember>,
    )> = Vec::new();
    let mut rule_meta: Vec<(Uuid, String, String, String)> = Vec::new(); // id, name, type, risk
    let risk: Vec<(String,)> = sqlx::query_as(
        "SELECT risk_level FROM sod_rule WHERE ($1::uuid IS NULL OR tenant_id = $1) ORDER BY name",
    )
    .bind(params.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    for (i, (id, name, _desc, is_active, rtype)) in rules.iter().enumerate() {
        let members: Vec<(Uuid,)> =
            sqlx::query_as("SELECT permission_set_id FROM sod_rule_member WHERE sod_rule_id = $1")
                .bind(id)
                .fetch_all(&pool)
                .await
                .unwrap_or_default();
        let now = chrono::Utc::now();
        let grc_rule = sankasi_grc_sod::SodRule {
            id: *id,
            tenant_id: params.tenant_id.unwrap_or_else(Uuid::nil),
            name: name.clone(),
            description: None,
            risk_level: risk_level_of(risk.get(i).map(|r| r.0.as_str()).unwrap_or("low")),
            is_active: *is_active,
            rule_type: rule_type_of(rtype),
            created_by: None,
            created_at: now,
            updated_at: now,
        };
        let grc_members: Vec<sankasi_grc_sod::SodRuleMember> = members
            .into_iter()
            .map(|(ps,)| sankasi_grc_sod::SodRuleMember {
                id: Uuid::new_v4(),
                tenant_id: grc_rule.tenant_id,
                sod_rule_id: *id,
                permission_set_id: ps,
            })
            .collect();
        rule_meta.push((
            *id,
            name.clone(),
            rtype.clone(),
            risk.get(i).map(|r| r.0.clone()).unwrap_or_default(),
        ));
        grc_rules.push((grc_rule, grc_members));
    }
    // users and their permission sets
    let users: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT u.id, u.email FROM platform_user u ORDER BY u.email")
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
    let mut violations: Vec<serde_json::Value> = Vec::new();
    for (user_id, email) in users {
        let held: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT permission_set_id FROM platform_user_permission_set WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        let held: Vec<Uuid> = held.into_iter().map(|(p,)| p).collect();
        if held.is_empty() {
            continue;
        }
        let preventive = sankasi_grc_sod::check_sod_violations(&held, &grc_rules);
        let detective = sankasi_grc_sod::detect_sod_violations(&held, &grc_rules);
        for rule_id in preventive.into_iter().chain(detective) {
            if let Some((id, name, rtype, risk)) =
                rule_meta.iter().find(|(rid, _, _, _)| *rid == rule_id)
            {
                violations.push(json!({
                    "user_id": user_id,
                    "user_email": email,
                    "rule_id": id,
                    "rule_name": name,
                    "rule_type": rtype,
                    "risk_level": risk,
                }));
            }
        }
    }
    Json(json!({ "violations": violations, "total": violations.len() })).into_response()
}

// ---------------------------------------------------------------------------
// Audit log viewer
// ---------------------------------------------------------------------------

/// GET /api/admin/audit — the tenant's hash-chained audit events, newest
/// first, with an optional substring filter over action/entity/entity_id.
pub async fn list_audit(
    State(state): State<AdminState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let (page, size) = page_bounds(&params);
    let pattern = like_pattern(&params);
    let offset = (page - 1) * size;
    let rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT seq, actor_id, action, entity, entity_id, before_json, after_json, created_at
         FROM audit_event
         WHERE ($1::uuid IS NULL OR tenant_id = $1)
           AND (action ILIKE $2 OR entity ILIKE $2 OR COALESCE(entity_id, '') ILIKE $2)
         ORDER BY seq DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(params.tenant_id)
    .bind(&pattern)
    .bind(size)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let total: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM audit_event
         WHERE ($1::uuid IS NULL OR tenant_id = $1)
           AND (action ILIKE $2 OR entity ILIKE $2 OR COALESCE(entity_id, '') ILIKE $2)",
    )
    .bind(params.tenant_id)
    .bind(&pattern)
    .fetch_one(&pool)
    .await
    .unwrap_or((0,));
    let events: Vec<serde_json::Value> = rows
        .into_iter()
        .map(
            |(seq, actor, action, entity, entity_id, before, after, created)| {
                json!({
                    "seq": seq,
                    "actor_id": actor,
                    "action": action,
                    "entity": entity,
                    "entity_id": entity_id,
                    "before": before,
                    "after": after,
                    "created_at": created.to_rfc3339(),
                })
            },
        )
        .collect();
    Json(json!({ "records": events, "total": total.0, "page": page, "page_size": size }))
        .into_response()
}

// ---------------------------------------------------------------------------
// Tenant settings
// ---------------------------------------------------------------------------

/// GET /api/admin/tenant — the tenant's settings (the first tenant, or the
/// one named by tenant_id).
pub async fn get_tenant(
    State(state): State<AdminState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let row: Option<(Uuid, String, String, String, String, i32)> = sqlx::query_as(
        "SELECT id, name, country_pack, base_currency, timezone, fiscal_year_end_month
         FROM tenant WHERE ($1::uuid IS NULL OR id = $1) ORDER BY created_at LIMIT 1",
    )
    .bind(params.tenant_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    match row {
        Some((id, name, country_pack, base_currency, time_zone, fy_end)) => Json(json!({
            "id": id, "name": name, "country_pack": country_pack,
            "base_currency": base_currency, "time_zone": time_zone,
            "fiscal_year_end_month": fy_end,
        }))
        .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no tenant found" })),
        )
            .into_response(),
    }
}

/// Request body for PUT /api/admin/tenant.
#[derive(Debug, Deserialize)]
pub struct UpdateTenantRequest {
    pub id: Uuid,
    pub name: Option<String>,
    pub country_pack: Option<String>,
    pub base_currency: Option<String>,
    pub time_zone: Option<String>,
    pub fiscal_year_end_month: Option<i32>,
}

/// PUT /api/admin/tenant — update the tenant settings.
pub async fn update_tenant(
    State(state): State<AdminState>,
    Json(req): Json<UpdateTenantRequest>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if let Some(name) = &req.name {
        if name.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "tenant name must not be empty" })),
            )
                .into_response();
        }
    }
    if let Some(m) = req.fiscal_year_end_month {
        if !(1..=12).contains(&m) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "fiscal_year_end_month must be 1-12" })),
            )
                .into_response();
        }
    }
    let result = sqlx::query(
        "UPDATE tenant SET
            name = COALESCE($2, name),
            country_pack = COALESCE($3, country_pack),
            base_currency = COALESCE($4, base_currency),
            timezone = COALESCE($5, timezone),
            fiscal_year_end_month = COALESCE($6, fiscal_year_end_month)
         WHERE id = $1",
    )
    .bind(req.id)
    .bind(&req.name)
    .bind(&req.country_pack)
    .bind(&req.base_currency)
    .bind(&req.time_zone)
    .bind(req.fiscal_year_end_month)
    .execute(&pool)
    .await;
    match result {
        Ok(r) if r.rows_affected() == 1 => Json(json!({ "updated": true })).into_response(),
        Ok(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no such tenant" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4783 admin router, merged into the shipped server.
pub fn router(state: AdminState) -> Router {
    Router::new()
        .route("/api/admin/users", get(list_users))
        .route("/api/admin/profiles", get(list_profiles))
        .route("/api/admin/sod", get(list_sod))
        .route("/api/admin/audit", get(list_audit))
        .route("/api/admin/tenant", get(get_tenant).put(update_tenant))
        .with_state(state)
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn app(state: AdminState) -> axum::Router {
        router(state)
    }

    async fn test_pool() -> PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_test_password@localhost:5499/sankasi_test".into()
        });
        sqlx::PgPool::connect(&url).await.expect("connect test db")
    }

    /// Seed the schema and one of each row; returns (tenant, user, profile, ps1, ps2).
    async fn seed(pool: &PgPool) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
        let tag = format!("bl4783_{}", Uuid::new_v4().simple());
        sankasi_core::security::setup_security_schema(pool)
            .await
            .expect("security schema");
        // the hash-chained audit table via the crate's own DDL
        sqlx::raw_sql(sankasi_audit::CREATE_AUDIT_TABLE_SQL)
            .execute(pool)
            .await
            .expect("audit table");
        ensure_admin_schema(pool).await.expect("admin schema");

        let (tenant_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone) VALUES ($1, 'us', 'USD', 'UTC') RETURNING id",
        )
        .bind(format!("BL4783 Tenant {tag}"))
        .fetch_one(pool).await.expect("tenant");
        let (user_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ($1, 'h') RETURNING id",
        )
        .bind(format!("{tag}@sankasi.test"))
        .fetch_one(pool)
        .await
        .expect("user");
        let (profile_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_profile (tenant_id, api_name, label) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(tenant_id)
        .bind(format!("{tag}_sales"))
        .bind(format!("Sales {tag}"))
        .fetch_one(pool).await.expect("profile");
        sqlx::query(
            "INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)",
        )
        .bind(user_id)
        .bind(tenant_id)
        .bind(profile_id)
        .execute(pool)
        .await
        .expect("membership");
        sqlx::query(
            "INSERT INTO platform_profile_object_perm (profile_id, object_api, can_create, can_read, can_update, can_delete)
             VALUES ($1, 'account', FALSE, TRUE, TRUE, FALSE)",
        )
        .bind(profile_id)
        .execute(pool).await.expect("profile perm");
        let (ps1,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_permission_set (tenant_id, api_name, label) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(tenant_id)
        .bind(format!("{tag}_ps_a"))
        .bind(format!("Set A {tag}"))
        .fetch_one(pool).await.expect("ps1");
        let (ps2,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_permission_set (tenant_id, api_name, label) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(tenant_id)
        .bind(format!("{tag}_ps_b"))
        .bind(format!("Set B {tag}"))
        .fetch_one(pool).await.expect("ps2");
        (tenant_id, user_id, profile_id, ps1, ps2)
    }

    async fn get(uri: &str, state: &AdminState) -> (StatusCode, serde_json::Value) {
        let res = app(state.clone())
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    /// The users page lists the seeded membership with its profile.
    #[tokio::test]
    async fn bl4783_users_page_lists_memberships_with_profiles() {
        let pool = test_pool().await;
        let (_tenant, user, _profile, _ps1, _ps2) = seed(&pool).await;
        let state = AdminState::new(Some(pool.clone()));
        // filter by the seeded email so other suites' users cannot push the
        // seeded row off the default page
        let (email,): (String,) = sqlx::query_as("SELECT email FROM platform_user WHERE id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("seeded email");
        let (status, body) = get(&format!("/api/admin/users?q={email}"), &state).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["total"].as_i64().unwrap() >= 1, "users listed: {body}");
        let rec = body["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"].as_str() == Some(&user.to_string()))
            .expect("the seeded user is listed");
        assert!(
            rec["email"].as_str().unwrap().ends_with("@sankasi.test"),
            "the seeded email is listed: {rec}"
        );
        assert!(
            rec["profile"].is_string(),
            "the membership profile is attached: {rec}"
        );
    }

    /// The roles page lists profiles and permission sets with object grants.
    #[tokio::test]
    async fn bl4783_roles_page_lists_profiles_and_permission_sets() {
        let pool = test_pool().await;
        let (_tenant, _user, profile, ps1, _ps2) = seed(&pool).await;
        let state = AdminState::new(Some(pool.clone()));
        let (status, body) = get("/api/admin/profiles", &state).await;
        assert_eq!(status, StatusCode::OK);
        let recs = body["records"].as_array().unwrap();
        let prof = recs
            .iter()
            .find(|r| r["id"].as_str() == Some(&profile.to_string()))
            .expect("profile listed");
        assert_eq!(prof["kind"].as_str().unwrap(), "profile");
        assert!(
            prof["object_permissions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["object"].as_str() == Some("account")
                    && p["permissions"].as_str().unwrap().contains('R')),
            "profile object grants shown: {prof}"
        );
        let ps = recs
            .iter()
            .find(|r| r["id"].as_str() == Some(&ps1.to_string()))
            .expect("permission set listed");
        assert_eq!(ps["kind"].as_str().unwrap(), "permission_set");
    }

    /// SoD: a user holding both members of an active detective rule is reported
    /// through the shipped sankasi-grc-sod engine; removing one set clears it.
    #[tokio::test]
    async fn bl4783_sod_reports_conflicting_permission_sets() {
        let pool = test_pool().await;
        let (tenant, user, _profile, ps1, ps2) = seed(&pool).await;
        let (rule_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO sod_rule (tenant_id, name, risk_level, rule_type) VALUES ($1, $2, 'critical', 'detective') RETURNING id",
        )
        .bind(tenant)
        .bind(format!("BL4783 payments rule {}", tenant.simple()))
        .fetch_one(&pool).await.expect("rule");
        for ps in [&ps1, &ps2] {
            sqlx::query("INSERT INTO sod_rule_member (tenant_id, sod_rule_id, permission_set_id) VALUES ($1, $2, $3)")
                .bind(tenant).bind(rule_id).bind(ps)
                .execute(&pool).await.expect("member");
        }
        sqlx::query("INSERT INTO platform_user_permission_set (user_id, permission_set_id) VALUES ($1, $2), ($1, $3)")
            .bind(user).bind(ps1).bind(ps2)
            .execute(&pool).await.expect("assignments");

        let state = AdminState::new(Some(pool.clone()));
        let (status, body) = get(&format!("/api/admin/sod?tenant_id={tenant}"), &state).await;
        assert_eq!(status, StatusCode::OK);
        let v = body["violations"].as_array().unwrap();
        assert!(
            v.iter()
                .any(|x| x["user_id"].as_str() == Some(&user.to_string())
                    && x["rule_id"].as_str() == Some(&rule_id.to_string())
                    && x["risk_level"].as_str() == Some("critical")),
            "the conflict is reported: {body}"
        );

        // removing one of the two conflicting sets clears the violation
        sqlx::query("DELETE FROM platform_user_permission_set WHERE user_id = $1 AND permission_set_id = $2")
            .bind(user).bind(ps2)
            .execute(&pool).await.expect("unassign");
        let (_, body2) = get(&format!("/api/admin/sod?tenant_id={tenant}"), &state).await;
        assert!(
            body2["violations"]
                .as_array()
                .unwrap()
                .iter()
                .all(|x| x["user_id"].as_str() != Some(&user.to_string())),
            "no violation remains after unassignment: {body2}"
        );
    }

    /// The audit viewer lists events appended through the shipped hash-chain
    /// crate, newest first, and the substring filter narrows them.
    #[tokio::test]
    async fn bl4783_audit_viewer_lists_appended_events() {
        let pool = test_pool().await;
        let (tenant, user, _profile, _ps1, _ps2) = seed(&pool).await;
        let mut tx = pool.begin().await.expect("tx");
        for action in ["bl4783.login", "bl4783.export"] {
            sankasi_audit::append(
                &mut tx,
                &sankasi_audit::AuditEventInput {
                    tenant_id: tenant,
                    actor_id: user,
                    action: action.into(),
                    entity: "session".into(),
                    entity_id: Some(user.to_string()),
                    before_json: None,
                    after_json: Some(serde_json::json!({"action": action})),
                },
            )
            .await
            .expect("append");
        }
        tx.commit().await.expect("commit");

        let state = AdminState::new(Some(pool.clone()));
        let (status, body) = get(&format!("/api/admin/audit?tenant_id={tenant}"), &state).await;
        assert_eq!(status, StatusCode::OK);
        let recs = body["records"].as_array().unwrap();
        assert_eq!(recs.len(), 2, "both events listed: {body}");
        assert_eq!(
            recs[0]["action"].as_str().unwrap(),
            "bl4783.export",
            "newest first"
        );
        assert_eq!(
            recs[0]["after"]["action"].as_str().unwrap(),
            "bl4783.export",
            "after payload kept"
        );

        let (_, filtered) = get(
            &format!("/api/admin/audit?tenant_id={tenant}&q=export"),
            &state,
        )
        .await;
        let fr = filtered["records"].as_array().unwrap();
        assert_eq!(
            fr.len(),
            1,
            "the filter keeps only the export event: {filtered}"
        );
    }

    /// Tenant settings: GET returns the seeded row and PUT updates it; an
    /// out-of-range fiscal month is rejected.
    #[tokio::test]
    async fn bl4783_tenant_settings_read_and_update() {
        let pool = test_pool().await;
        let (tenant, _user, _profile, _ps1, _ps2) = seed(&pool).await;
        let state = AdminState::new(Some(pool.clone()));
        let (status, body) = get(&format!("/api/admin/tenant?tenant_id={tenant}"), &state).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["base_currency"].as_str().unwrap(), "USD");
        assert_eq!(body["fiscal_year_end_month"].as_i64().unwrap(), 12);

        // update
        let res = app(state.clone())
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/admin/tenant")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "id": tenant,
                            "base_currency": "EUR",
                            "time_zone": "Europe/Berlin",
                            "fiscal_year_end_month": 6
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let (_, after) = get(&format!("/api/admin/tenant?tenant_id={tenant}"), &state).await;
        assert_eq!(after["base_currency"].as_str().unwrap(), "EUR");
        assert_eq!(after["time_zone"].as_str().unwrap(), "Europe/Berlin");
        assert_eq!(after["fiscal_year_end_month"].as_i64().unwrap(), 6);

        // invalid month rejected
        let res = app(state.clone())
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/admin/tenant")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "id": tenant,
                            "fiscal_year_end_month": 13
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        // unknown tenant 404s on read
        let (status, _) = get(
            &format!("/api/admin/tenant?tenant_id={}", Uuid::new_v4()),
            &state,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// Without a database the admin endpoints answer 503, matching the
    /// shipped service/dashboard endpoints.
    #[tokio::test]
    async fn bl4783_admin_endpoints_say_503_without_a_database() {
        let state = AdminState::new(None);
        for uri in [
            "/api/admin/users",
            "/api/admin/profiles",
            "/api/admin/sod",
            "/api/admin/audit",
            "/api/admin/tenant",
        ] {
            let (status, body) = get(uri, &state).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert!(
                body["error"].as_str().unwrap().contains("DATABASE_URL"),
                "{uri}: {body}"
            );
        }
    }
}
