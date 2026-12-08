//! BL4843: one-command local quickstart — demo seed for Sankasi Platform.
//!
//! `POST /quickstart/seed` (and the `SANKASI_QUICKSTART_SEED=1` boot flag used by
//! docker-compose.quickstart.yml) sets up the shipped schemas (security, object
//! engine, ledger, inventory) through the same crates the product uses, then
//! inserts a demo tenant with sample data: a demo login, CRM accounts, contacts
//! and opportunities, employees, stock (warehouse, item, receipt) and a real
//! posted AR invoice through `sankasi_ledger::ar::create_invoice`.
//!
//! The seed is idempotent: running it twice keeps one tenant and one copy of
//! every demo record, so compose restarts and CI smoke runs are safe.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::AppState;

/// Demo credentials the quickstart login uses (documented in the README and
/// docs/getting-started.md; dev-only, not a production secret).
pub const DEMO_EMAIL: &str = "demo@sankasi.local";
pub const DEMO_PASSWORD: &str = "sankasi-demo";
const DEMO_TENANT_NAME: &str = "Demo Tenant";

/// POST /quickstart/seed — bring the demo tenant up (idempotent).
pub(crate) async fn seed_handler(State(state): State<AppState>) -> impl IntoResponse {
    let Some(pool) = state.pool else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "error": "database not configured; set DATABASE_URL"
            })),
        );
    };
    match seed_demo_data(&pool).await {
        Ok(summary) => (StatusCode::OK, Json(summary)),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        ),
    }
}

fn db_err(e: sqlx::Error) -> String {
    format!("database error: {e}")
}

/// Seed the quickstart demo data. Returns a JSON summary with the tenant id,
/// demo login and per-domain record counts.
pub async fn seed_demo_data(pool: &sqlx::PgPool) -> Result<serde_json::Value, String> {
    // 1. Shipped schemas, in dependency order.
    sankasi_core::security::setup_security_schema(pool)
        .await
        .map_err(|e| format!("security schema: {e}"))?;
    sankasi_core::object_engine::setup_object_engine_schema(pool)
        .await
        .map_err(|e| format!("object engine schema: {e}"))?;
    apply_ledger_tables(pool).await?;
    // AR tables (ar_invoice etc.) are a separate DDL constant; sqlx raw_sql
    // handles the multi-statement string.
    sqlx::raw_sql(sankasi_ledger::ar::CREATE_AR_TABLES_SQL)
        .execute(pool)
        .await
        .map_err(|e| format!("ar schema: {e}"))?;
    sankasi_inventory::setup_inventory_schema(pool)
        .await
        .map_err(|e| format!("inventory schema: {e}"))?;

    // 2. Demo tenant (reuse when present so the seed is idempotent). The
    //    standard-object DDL from CRM/HR seed_standard_objects is not
    //    idempotent itself, so it runs only when the tenant is new.
    let tenant_id: Uuid =
        match sqlx::query_as::<_, (Uuid,)>("SELECT id FROM tenant WHERE name = $1")
            .bind(DEMO_TENANT_NAME)
            .fetch_optional(pool)
            .await
            .map_err(db_err)?
        {
            Some((id,)) => id,
            None => {
                sqlx::query_as::<_, (Uuid,)>(
                    "INSERT INTO tenant (name, country_pack, base_currency, timezone) \
                 VALUES ($1, 'us', 'USD', 'UTC') RETURNING id",
                )
                .bind(DEMO_TENANT_NAME)
                .fetch_one(pool)
                .await
                .map_err(db_err)?
                .0
            }
        };

    // 3. Demo login: user + profile + membership.
    let user_id = ensure_demo_user(pool, tenant_id).await?;

    // 4. Standard objects for CRM and HR — idempotent per tenant: run only
    //    when the tenant has no account object definition yet (the DDL insert
    //    in seed_standard_objects is not itself idempotent).
    let (has_objects,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM platform_object_definition \
         WHERE tenant_id = $1 AND api_name = 'account'",
    )
    .bind(tenant_id)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    if has_objects == 0 {
        sankasi_crm::seed_standard_objects(pool, tenant_id)
            .await
            .map_err(|e| format!("crm seed: {e}"))?;
        sankasi_hr::seed_standard_objects(pool, tenant_id)
            .await
            .map_err(|e| format!("hr seed: {e}"))?;
    }

    let mut accounts = 0usize;
    let mut contacts = 0usize;
    let mut opportunities = 0usize;
    let mut employees = 0usize;
    let mut stock_items = 0usize;
    let mut invoices = 0usize;

    // 5. CRM demo records — only on the first run (idempotency guard).
    let (account_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM obj_account WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(pool)
            .await
            .map_err(db_err)?;
    if account_count == 0 {
        let mut ids = Vec::new();
        for (name, kind, industry) in [
            ("Northwind Traders", "customer", "manufacturing"),
            ("Contoso Ltd", "prospect", "technology"),
            ("Acme Corporation", "customer", "retail"),
        ] {
            let data = serde_json::Map::from_iter([
                ("name".to_string(), serde_json::json!(name)),
                ("account_type".to_string(), serde_json::json!(kind)),
                ("industry".to_string(), serde_json::json!(industry)),
            ]);
            let id = sankasi_core::object_engine::create_record(
                pool,
                tenant_id,
                "account",
                &data,
                Some(user_id),
            )
            .await
            .map_err(|e| format!("create account {name}: {e}"))?;
            ids.push(id);
            accounts += 1;
        }

        for (first, last, account_idx) in [("Ada", "Lovelace", 0usize), ("Grace", "Hopper", 1usize)]
        {
            let data = serde_json::Map::from_iter([
                (
                    "account_id".to_string(),
                    serde_json::json!(ids[account_idx].to_string()),
                ),
                ("first_name".to_string(), serde_json::json!(first)),
                ("last_name".to_string(), serde_json::json!(last)),
                (
                    "email".to_string(),
                    serde_json::json!(format!("{first}.{last}@example.com")),
                ),
            ]);
            sankasi_core::object_engine::create_record(
                pool,
                tenant_id,
                "contact",
                &data,
                Some(user_id),
            )
            .await
            .map_err(|e| format!("create contact {first} {last}: {e}"))?;
            contacts += 1;
        }

        for (name, stage, account_idx) in [
            ("Northwind rollout Q1", "negotiation", 0usize),
            ("Contoso pilot", "prospecting", 1usize),
        ] {
            let data = serde_json::Map::from_iter([
                ("name".to_string(), serde_json::json!(name)),
                (
                    "account_id".to_string(),
                    serde_json::json!(ids[account_idx].to_string()),
                ),
                ("stage".to_string(), serde_json::json!(stage)),
                ("close_date".to_string(), serde_json::json!("2026-12-31")),
            ]);
            sankasi_core::object_engine::create_record(
                pool,
                tenant_id,
                "opportunity",
                &data,
                Some(user_id),
            )
            .await
            .map_err(|e| format!("create opportunity {name}: {e}"))?;
            opportunities += 1;
        }

        // 6. Employees through the HR standard objects (party_id is a required
        //    lookup; the quickstart does not seed parties, so use a fresh id).
        for (number, first, last) in [
            ("EMP-001", "Alan", "Turing"),
            ("EMP-002", "Katherine", "Johnson"),
        ] {
            let data = serde_json::Map::from_iter([
                (
                    "party_id".to_string(),
                    serde_json::json!(Uuid::new_v4().to_string()),
                ),
                ("employee_number".to_string(), serde_json::json!(number)),
                ("first_name".to_string(), serde_json::json!(first)),
                ("last_name".to_string(), serde_json::json!(last)),
                ("hire_date".to_string(), serde_json::json!("2026-01-05")),
                ("employment_status".to_string(), serde_json::json!("active")),
            ]);
            sankasi_core::object_engine::create_record(
                pool,
                tenant_id,
                "employee",
                &data,
                Some(user_id),
            )
            .await
            .map_err(|e| format!("create employee {number}: {e}"))?;
            employees += 1;
        }
    }

    // 7. Stock: warehouse, item, one receipt — guarded the same way.
    let (warehouse_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM inv_warehouse WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(pool)
            .await
            .map_err(db_err)?;
    if warehouse_count == 0 {
        let warehouse_id = sankasi_inventory::create_warehouse(
            pool,
            tenant_id,
            &sankasi_inventory::CreateWarehouseInput {
                code: "WH-MAIN".to_string(),
                name: "Main Warehouse".to_string(),
                address: None,
            },
        )
        .await
        .map_err(|e| format!("create warehouse: {e}"))?;
        let item_id = sankasi_inventory::create_item(
            pool,
            tenant_id,
            &sankasi_inventory::CreateItemInput {
                sku: "SKU-DEMO-1".to_string(),
                name: "Demo Widget".to_string(),
                base_uom: "EA".to_string(),
                item_type: "stock".to_string(),
                valuation_method: "moving_average".to_string(),
                default_warehouse_id: Some(warehouse_id),
                lot_tracked: false,
                serial_tracked: false,
                tags: None,
            },
        )
        .await
        .map_err(|e| format!("create item: {e}"))?;
        sankasi_inventory::post_receipt(
            pool,
            tenant_id,
            &sankasi_inventory::ReceiptInput {
                item_id,
                warehouse_id,
                bin_id: None,
                uom: "EA".to_string(),
                quantity: Decimal::from(100),
                unit_cost: Decimal::new(1250, 2),
                lot_number: None,
                serial_numbers: None,
                reference_doc: Some("quickstart initial receipt".to_string()),
            },
        )
        .await
        .map_err(|e| format!("post receipt: {e}"))?;
        stock_items += 1;
    }

    // 8. Finance: chart of accounts, fiscal calendar and one real AR invoice
    //    posted through the shipped ledger (journal + open item).
    let (rev_account,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM account WHERE tenant_id = $1 AND code = '4000'")
            .bind(tenant_id)
            .fetch_one(pool)
            .await
            .map_err(db_err)?;
    if rev_account == 0 {
        let (chart_id,): (Uuid,) =
            sqlx::query_as("INSERT INTO chart (tenant_id, name) VALUES ($1, 'main') RETURNING id")
                .bind(tenant_id)
                .fetch_one(pool)
                .await
                .map_err(db_err)?;
        for (code, name, kind) in [
            ("1100", "Cash", "asset"),
            ("1200", "Accounts Receivable", "asset"),
            ("4000", "Sales Revenue", "revenue"),
        ] {
            sqlx::query(
                "INSERT INTO account (tenant_id, chart_id, code, name, kind) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(tenant_id)
            .bind(chart_id)
            .bind(code)
            .bind(name)
            .bind(kind)
            .execute(pool)
            .await
            .map_err(db_err)?;
        }
        let (fy_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_year (tenant_id, name, start_date, end_date) \
             VALUES ($1, 'FY2026', '2026-01-01', '2026-12-31') RETURNING id",
        )
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "INSERT INTO fiscal_period (tenant_id, fiscal_year_id, name, start_date, end_date) \
             VALUES ($1, $2, 'FY2026-P01', '2026-01-01', '2026-12-31')",
        )
        .bind(tenant_id)
        .bind(fy_id)
        .execute(pool)
        .await
        .map_err(db_err)?;

        // The customer is the first demo account record (or a fresh id on a
        // re-seed where the CRM block was skipped).
        let customer_id: Uuid = sqlx::query_as(
            "SELECT id FROM obj_account WHERE tenant_id = $1 ORDER BY created_at LIMIT 1",
        )
        .bind(tenant_id)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?
        .map(|(id,)| id)
        .unwrap_or_else(Uuid::new_v4);

        let mut tx = pool.begin().await.map_err(db_err)?;
        let invoice = sankasi_ledger::ar::create_invoice(
            &mut tx,
            &sankasi_ledger::ar::CreateInvoiceInput {
                tenant_id,
                customer_id,
                issue_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).expect("date"),
                due_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).expect("date"),
                currency_code: "USD".to_string(),
                lines: vec![sankasi_ledger::ar::InvoiceLineInput {
                    description: "Quickstart demo invoice".to_string(),
                    quantity: Decimal::from(2),
                    unit_price: Decimal::new(7500, 2),
                    account_code: "4000".to_string(),
                }],
                ar_account_code: "1200".to_string(),
                revenue_account_code: "4000".to_string(),
                tax_account_code: None,
                tax_rate: Decimal::ZERO,
                created_by: user_id,
                source_order_id: None,
            },
        )
        .await
        .map_err(|e| format!("create invoice: {e}"))?;
        tx.commit().await.map_err(db_err)?;
        let _ = invoice;
        invoices += 1;
    }

    Ok(serde_json::json!({
        "tenant_id": tenant_id,
        "email": DEMO_EMAIL,
        "password": DEMO_PASSWORD,
        "accounts": accounts,
        "contacts": contacts,
        "opportunities": opportunities,
        "employees": employees,
        "stock_items": stock_items,
        "invoices": invoices,
    }))
}

/// Create the demo user with an argon2 hash and attach it to the tenant with a
/// profile and membership. Reuses the existing user/profile/membership rows.
async fn ensure_demo_user(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<Uuid, String> {
    let existing: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM platform_user WHERE email = $1")
        .bind(DEMO_EMAIL)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?;
    if let Some((id,)) = existing {
        return Ok(id);
    }

    use argon2::password_hash::PasswordHasher;
    let salt = argon2::password_hash::SaltString::generate(&mut rand::rngs::OsRng);
    let hash = argon2::Argon2::default()
        .hash_password(DEMO_PASSWORD.as_bytes(), &salt)
        .map_err(|e| format!("hash demo password: {e}"))?
        .to_string();
    let (user_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_user (email, password_hash) VALUES ($1, $2) RETURNING id",
    )
    .bind(DEMO_EMAIL)
    .bind(hash)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;

    let (profile_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_profile (tenant_id, api_name, label) \
         VALUES ($1, 'admin', 'Administrator') RETURNING id",
    )
    .bind(tenant_id)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)",
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(profile_id)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(user_id)
}

/// Apply the ledger DDL (CREATE_LEDGER_TABLES_SQL). The SQL contains
/// dollar-quoted ($$) trigger-function bodies that themselves hold semicolons,
/// so a naive `split(';')` cuts inside them — split with the same $$/semicolon
/// scanner the ledger crate's own tests use, skipping GRANT/REVOKE.
async fn apply_ledger_tables(pool: &sqlx::PgPool) -> Result<(), String> {
    use sankasi_ledger::CREATE_LEDGER_TABLES_SQL;
    let sql = CREATE_LEDGER_TABLES_SQL;
    async fn run_stmt(pool: &sqlx::PgPool, stmt: &str) -> Result<(), String> {
        let s = stmt.trim();
        if s.is_empty() {
            return Ok(());
        }
        let upper = s.to_uppercase();
        if upper.starts_with("GRANT ") || upper.starts_with("REVOKE ") {
            return Ok(());
        }
        sqlx::query(s).execute(pool).await.map_err(db_err)?;
        Ok(())
    }
    let mut current = String::new();
    let mut in_dollar_quote = false;
    let bytes = sql.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !in_dollar_quote && i + 1 < bytes.len() && bytes[i] == b'$' && bytes[i + 1] == b'$' {
            in_dollar_quote = true;
            current.push_str("$$");
            i += 2;
            continue;
        }
        if in_dollar_quote && i + 1 < bytes.len() && bytes[i] == b'$' && bytes[i + 1] == b'$' {
            in_dollar_quote = false;
            current.push_str("$$");
            i += 2;
            continue;
        }
        let ch = sql[i..].chars().next().unwrap();
        if ch == ';' && !in_dollar_quote {
            run_stmt(pool, &current).await?;
            current.clear();
        } else {
            current.push(ch);
        }
        i += ch.len_utf8();
    }
    run_stmt(pool, &current).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[sqlx::test(migrations = false)]
    async fn bl4843_seed_creates_demo_data_and_is_idempotent(pool: sqlx::PgPool) {
        let first = seed_demo_data(&pool).await.expect("first seed");
        let second = seed_demo_data(&pool).await.expect("second seed");
        assert_eq!(first["tenant_id"], second["tenant_id"], "one demo tenant");

        let tenant_id: Uuid = first["tenant_id"].as_str().unwrap().parse().unwrap();
        let (n_accounts,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM obj_account WHERE tenant_id = $1")
                .bind(tenant_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n_accounts, 3, "three demo accounts, no duplicates");

        let (n_employees,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM obj_employee WHERE tenant_id = $1")
                .bind(tenant_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n_employees, 2, "two demo employees, no duplicates");

        let (n_warehouses,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM inv_warehouse WHERE tenant_id = $1")
                .bind(tenant_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n_warehouses, 1);

        let (n_invoices,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM journal_document WHERE tenant_id = $1 AND doc_type = 'arinvo'",
        )
        .bind(tenant_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n_invoices, 1, "one posted demo invoice");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4843_demo_user_logs_in_and_lists_records(pool: sqlx::PgPool) {
        seed_demo_data(&pool).await.expect("seed");

        let app = axum::Router::new()
            .nest("/api", crate::rest::router())
            .with_state(test_state(pool.clone()));

        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": DEMO_EMAIL, "password": DEMO_PASSWORD }).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "demo login works");
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let token = body["session_token"].as_str().expect("token").to_string();

        let req = Request::builder()
            .method("GET")
            .uri("/api/objects/account/records")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            body["total"].as_i64().unwrap_or(0) >= 3,
            "demo accounts visible through the REST API"
        );
    }
}
