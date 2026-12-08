//! BL4779: finance endpoints for the web finance pages — chart of
//! accounts, journal entries, AR invoices (open items), AP vendor bill
//! validation, trial balance and P&L report, over the ledger schema that
//! sankasi-ledger ships (CREATE_LEDGER_TABLES_SQL) and the AP crate's
//! bill validation. Mounted under /api by the server binary.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::rest::{current_session, require_pool};
use crate::AppState;

/// Query parameters shared by every list endpoint.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

fn paged<T: Serialize>(items: Vec<T>, total: i64, params: &ListQuery) -> Response {
    let page = params.page.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(25).clamp(1, 200);
    Json(serde_json::json!({
        "items": items,
        "total": total,
        "page": page,
        "page_size": page_size,
    }))
    .into_response()
}

fn substring(hay: &str, q: &str) -> bool {
    let q = q.to_lowercase();
    q.is_empty() || hay.to_lowercase().contains(&q)
}

// ---------------------------------------------------------------------------
// Chart of accounts
// ---------------------------------------------------------------------------

/// GET /api/finance/accounts — chart of accounts for the session's tenant.
pub async fn list_accounts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListQuery>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let rows: Vec<(Uuid, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, code, name, kind, is_group FROM account \
         WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY code",
    )
    .bind(info.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let total = rows.len() as i64;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .filter(|(_, code, name, kind, _)| {
            substring(&format!("{code} {name} {kind}"), params.q.as_deref().unwrap_or(""))
        })
        .map(|(id, code, name, kind, is_group)| {
            serde_json::json!({ "id": id, "code": code, "name": name, "kind": kind, "is_group": is_group })
        })
        .collect();
    paged(items, total, &params)
}

// ---------------------------------------------------------------------------
// Journal entries
// ---------------------------------------------------------------------------

/// GET /api/finance/journal — journal documents with their lines.
pub async fn list_journal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListQuery>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let q = params.q.clone().unwrap_or_default();
    let rows: Vec<(Uuid, String, String, chrono::DateTime<chrono::Utc>, String)> = sqlx::query_as(
        "SELECT id, doc_number, doc_type, posted_at, description FROM journal_document \
         WHERE tenant_id = $1 ORDER BY posted_at DESC LIMIT 500",
    )
    .bind(info.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let total = rows.len() as i64;
    let mut items = Vec::new();
    for (id, doc_number, doc_type, posted_at, description) in rows {
        if !substring(&format!("{doc_number} {doc_type} {description}"), &q) {
            continue;
        }
        let lines: Vec<(String, Decimal, Decimal)> = sqlx::query_as(
            "SELECT a.code, l.debit, l.credit FROM journal_line l \
             JOIN account a ON a.id = l.account_id WHERE l.document_id = $1",
        )
        .bind(id)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        items.push(serde_json::json!({
            "id": id,
            "doc_number": doc_number,
            "doc_type": doc_type,
            "posted_at": posted_at.to_rfc3339(),
            "description": description,
            "lines": lines.iter().map(|(code, debit, credit)| serde_json::json!({
                "account_code": code, "debit": debit, "credit": credit,
            })).collect::<Vec<_>>(),
        }));
    }
    paged(items, total, &params)
}

// ---------------------------------------------------------------------------
// AR invoices / AP open items
// ---------------------------------------------------------------------------

async fn open_items(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    table: &str,
    q: &str,
) -> Vec<serde_json::Value> {
    // table is only ever one of two compile-time literals; not user input.
    let sql = format!(
        "SELECT o.id, o.party_id, o.amount, o.currency_code, o.due_date, o.cleared_at \
         FROM {table} o WHERE o.tenant_id = $1 ORDER BY o.due_date"
    );
    type OpenItemRow = (Uuid, Uuid, Decimal, String, chrono::NaiveDate, Option<chrono::DateTime<chrono::Utc>>);
    let rows: Vec<OpenItemRow> =
        sqlx::query_as(&sql)
            .bind(tenant_id)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    rows.into_iter()
        .filter(|(_, _, _, currency, _, _)| substring(currency, q))
        .map(|(id, party_id, amount, currency_code, due_date, cleared_at)| {
            serde_json::json!({
                "id": id,
                "party_id": party_id,
                "amount": amount,
                "currency_code": currency_code,
                "due_date": due_date.to_string(),
                "cleared": cleared_at.is_some(),
            })
        })
        .collect()
}

/// GET /api/finance/ar-invoices — AR open items (invoices).
pub async fn list_ar_invoices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListQuery>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let items = open_items(&pool, info.tenant_id, "ar_open_item", params.q.as_deref().unwrap_or("")).await;
    let total = items.len() as i64;
    paged(items, total, &params)
}

/// GET /api/finance/ap-bills — AP open items (vendor bills).
pub async fn list_ap_bills(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListQuery>,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let items = open_items(&pool, info.tenant_id, "ap_open_item", params.q.as_deref().unwrap_or("")).await;
    let total = items.len() as i64;
    paged(items, total, &params)
}

// ---------------------------------------------------------------------------
// AP vendor bill validation
// ---------------------------------------------------------------------------

/// Request body for POST /api/finance/ap-bills/validate — a vendor bill in
/// the shape sankasi-ap's VendorBill validates.
#[derive(Debug, Deserialize)]
pub struct ValidateBillRequest {
    pub bill: sankasi_ap::VendorBill,
}

/// POST /api/finance/ap-bills/validate — run the AP crate's bill validation
/// (line sums, qty × price, dates, net payable) over the submitted bill.
pub async fn validate_ap_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ValidateBillRequest>,
) -> Response {
    if let Err(r) = current_session(&state, &headers) {
        return r;
    }
    if let Err(r) = require_pool(&state) {
        return r;
    }
    match sankasi_ap::validate_bill(&req.bill) {
        Ok(()) => Json(serde_json::json!({ "valid": true, "errors": [] })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "valid": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Trial balance and P&L
// ---------------------------------------------------------------------------

/// GET /api/finance/trial-balance — per-account debit/credit totals for the
/// tenant's journal lines, plus the balance summary.
pub async fn trial_balance(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let rows: Vec<(String, String, Decimal, Decimal)> = sqlx::query_as(
        "SELECT a.code, a.name, COALESCE(SUM(l.debit), 0), COALESCE(SUM(l.credit), 0) \
         FROM journal_line l JOIN account a ON a.id = l.account_id \
         WHERE l.tenant_id = $1 GROUP BY a.code, a.name ORDER BY a.code",
    )
    .bind(info.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let total_debit: Decimal = rows.iter().map(|(_, _, d, _)| *d).sum();
    let total_credit: Decimal = rows.iter().map(|(_, _, _, c)| *c).sum();
    Json(serde_json::json!({
        "rows": rows.iter().map(|(code, name, debit, credit)| serde_json::json!({
            "account_code": code, "account_name": name, "debit": debit, "credit": credit,
        })).collect::<Vec<_>>(),
        "total_debit": total_debit,
        "total_credit": total_credit,
        "is_balanced": total_debit == total_credit,
        "difference": total_debit - total_credit,
    }))
    .into_response()
}

/// GET /api/finance/pnl — profit and loss: revenue and expense account
/// totals with net income.
pub async fn pnl_report(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let info = match current_session(&state, &headers) {
        Ok(i) => i,
        Err(r) => return r,
    };
    let pool = match require_pool(&state) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let rows: Vec<(String, String, Decimal, Decimal)> = sqlx::query_as(
        "SELECT a.code, a.name, COALESCE(SUM(l.debit), 0), COALESCE(SUM(l.credit), 0) \
         FROM journal_line l JOIN account a ON a.id = l.account_id \
         WHERE l.tenant_id = $1 AND a.kind IN ('revenue', 'expense') \
         GROUP BY a.code, a.name, a.kind ORDER BY a.code",
    )
    .bind(info.tenant_id)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    // Revenue normally holds credits, expenses normally debits.
    let revenue: Decimal = rows.iter().map(|(_, _, _, c)| *c).sum();
    let expenses: Decimal = rows.iter().map(|(_, _, d, _)| *d).sum();
    Json(serde_json::json!({
        "revenue": revenue,
        "expenses": expenses,
        "net_income": revenue - expenses,
        "rows": rows.iter().map(|(code, name, debit, credit)| serde_json::json!({
            "account_code": code, "account_name": name, "debit": debit, "credit": credit,
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// BL4853: treasury endpoint - the treasury crate's engine
// wired into real shipped HTTP paths (they had no routes before this).
// ---------------------------------------------------------------------------

/// POST /api/finance/treasury/reconcile - reconcile bank statement lines
/// against ledger entries with the treasury crate's matcher.
#[derive(Debug, Deserialize)]
pub struct TreasuryReconcileRequest {
    pub statement_lines: Vec<sankasi_treasury::StatementLine>,
    pub ledger_entries: Vec<sankasi_treasury::LedgerEntry>,
    pub rules: Vec<sankasi_treasury::ReconciliationRule>,
}

pub async fn treasury_reconcile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TreasuryReconcileRequest>,
) -> Response {
    if let Err(r) = current_session(&state, &headers) {
        return r;
    }
    if let Err(r) = require_pool(&state) {
        return r;
    }
    let result = sankasi_treasury::reconcile_statement(
        &req.statement_lines,
        &req.ledger_entries,
        &req.rules,
    );
    Json(serde_json::json!({
        "matched": result.matched,
        "unreconciled_statement": result.unreconciled_statement,
        "unreconciled_ledger": result.unreconciled_ledger,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// Build the finance sub-router (state not yet applied; merged under /api).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/finance/accounts", get(list_accounts))
        .route("/finance/journal", get(list_journal))
        .route("/finance/ar-invoices", get(list_ar_invoices))
        .route("/finance/ap-bills", get(list_ap_bills))
        .route("/finance/ap-bills/validate", post(validate_ap_bill))
        .route("/finance/trial-balance", get(trial_balance))
        .route("/finance/pnl", get(pnl_report))
        .route("/finance/treasury/reconcile", post(treasury_reconcile))
}

// ---------------------------------------------------------------------------
// Tests (BL4779)
// ---------------------------------------------------------------------------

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

    fn full_app(state: AppState) -> axum::Router {
        axum::Router::new().nest("/api", router()).with_state(state)
    }

    /// Seed the ledger schema plus one chart, two accounts, a fiscal year and
    /// period, and one balanced journal document with two lines.
    async fn seed_ledger(pool: &sqlx::PgPool) -> (Uuid, Uuid, Uuid) {
        // The tenant/platform tables come from the security schema.
        sankasi_core::security::setup_security_schema(pool).await.expect("security schema");
        use sankasi_ledger::CREATE_LEDGER_TABLES_SQL;
        for stmt in CREATE_LEDGER_TABLES_SQL.split(";") {
            let s = stmt.trim();
            if !s.is_empty() && !s.contains("$$") {
                let _ = sqlx::query(s).execute(pool).await;
            }
        }
        let (tenant_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone) VALUES ('BL4779', 'us', 'USD', 'UTC') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("tenant");
        let (chart_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO chart (tenant_id, name) VALUES ($1, 'main') RETURNING id",
        )
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .expect("chart");
        let (ar_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind) VALUES ($1, $2, '1100', 'Accounts Receivable', 'asset') RETURNING id",
        )
        .bind(tenant_id)
        .bind(chart_id)
        .fetch_one(pool)
        .await
        .expect("ar");
        let (rev_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind) VALUES ($1, $2, '4000', 'Sales Revenue', 'revenue') RETURNING id",
        )
        .bind(tenant_id)
        .bind(chart_id)
        .fetch_one(pool)
        .await
        .expect("rev");
        let (fy_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_year (tenant_id, name, start_date, end_date) VALUES ($1, 'FY2026', '2026-01-01', '2026-12-31') RETURNING id",
        )
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .expect("fy");
        let (period_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_period (tenant_id, fiscal_year_id, name, start_date, end_date) VALUES ($1, $2, 'P01', '2026-01-01', '2026-01-31') RETURNING id",
        )
        .bind(tenant_id)
        .bind(fy_id)
        .fetch_one(pool)
        .await
        .expect("period");
        let (doc_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO journal_document (tenant_id, doc_number, doc_type, posted_at, period_id, description, source_app, created_by, hash) \
             VALUES ($1, 'INV-1', 'sales_invoice', now(), $2, 'invoice one', 'test', $3, decode(md5(gen_random_uuid()::text), 'hex')) RETURNING id",
        )
        .bind(tenant_id)
        .bind(period_id)
        .bind(Uuid::new_v4())
        .fetch_one(pool)
        .await
        .expect("doc");
        for (acct, debit, credit) in [
            (ar_id, Decimal::from(100), Decimal::ZERO),
            (rev_id, Decimal::ZERO, Decimal::from(100)),
        ] {
            sqlx::query(
                "INSERT INTO journal_line (document_id, tenant_id, account_id, debit, credit, amount_currency, currency_code, exchange_rate) \
                 VALUES ($1, $2, $3, $4, $5, $4 + $5, 'USD', 1)",
            )
            .bind(doc_id)
            .bind(tenant_id)
            .bind(acct)
            .bind(debit)
            .bind(credit)
            .execute(pool)
            .await
            .expect("line");
        }
        sqlx::query(
            "INSERT INTO ar_open_item (tenant_id, document_id, party_id, account_id, amount, currency_code, due_date) \
             VALUES ($1, $2, $3, $4, 100, 'USD', '2026-02-15')",
        )
        .bind(tenant_id)
        .bind(doc_id)
        .bind(Uuid::new_v4())
        .bind(ar_id)
        .execute(pool)
        .await
        .expect("ar item");
        (tenant_id, ar_id, rev_id)
    }

    async fn login(pool: &sqlx::PgPool, tenant_id: Uuid, state: AppState) -> String {
        use argon2::Argon2;
        use argon2::password_hash::{PasswordHasher, SaltString};
        sankasi_core::security::setup_security_schema(pool).await.expect("security schema");
        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        let hash = Argon2::default()
            .hash_password(b"s3cret-pass", &salt)
            .expect("hash")
            .to_string();
        let (user_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ($1, $2) RETURNING id",
        )
        .bind("bl4779@sankasi.test")
        .bind(hash)
        .fetch_one(pool)
        .await
        .expect("user");
        let (profile_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_profile (tenant_id, api_name, label) VALUES ($1, 'finance', 'Finance') RETURNING id",
        )
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .expect("profile");
        sqlx::query("INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)")
            .bind(user_id)
            .bind(tenant_id)
            .bind(profile_id)
            .execute(pool)
            .await
            .expect("membership");
        let app = crate::rest::router().with_state(state);
        let req = Request::builder()
            .method("POST")
            .uri("/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "email": "bl4779@sankasi.test", "password": "s3cret-pass" }).to_string(),
            ))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        body["session_token"].as_str().expect("token").to_string()
    }

    #[sqlx::test(migrations = false)]
    async fn bl4779_lists_accounts_journal_ar_and_reports(pool: sqlx::PgPool) {
        let (tenant_id, _, _) = seed_ledger(&pool).await;
        let state = test_state(pool.clone());
        let token = login(&pool, tenant_id, state.clone()).await;
        let app = full_app(state);
        let get = |_app: axum::Router, token: String, uri: String| async move {
            Request::builder()
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap()
        };

        let req = get(app.clone(), token.clone(), "/api/finance/accounts".into()).await;
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["total"], 2, "two seeded accounts: {body}");

        let req = get(app.clone(), token.clone(), "/api/finance/journal".into()).await;
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["items"][0]["doc_number"], "INV-1");
        assert_eq!(body["items"][0]["lines"].as_array().unwrap().len(), 2);

        let req = get(app.clone(), token.clone(), "/api/finance/ar-invoices".into()).await;
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["items"][0]["amount"], "100.000000");
        assert_eq!(body["items"][0]["cleared"], false);

        let req = get(app.clone(), token.clone(), "/api/finance/trial-balance".into()).await;
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["is_balanced"], true);
        assert_eq!(body["total_debit"], "100.000000");

        let req = get(app.clone(), token.clone(), "/api/finance/pnl".into()).await;
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["revenue"], "100.000000");
        assert_eq!(body["net_income"], "100.000000");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4779_ap_bill_validate_accepts_and_rejects(pool: sqlx::PgPool) {
        let (tenant_id, _, _) = seed_ledger(&pool).await;
        let state = test_state(pool.clone());
        let token = login(&pool, tenant_id, state.clone()).await;
        let app = full_app(state);

        use rust_decimal_macros::dec;
        let mut bill = sankasi_ap::VendorBill {
            id: Uuid::new_v4(),
            tenant_id,
            vendor_id: Uuid::new_v4(),
            vendor_name: "Acme".into(),
            bill_number: "B-1".into(),
            bill_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
            due_date: chrono::NaiveDate::from_ymd_opt(2026, 2, 10).unwrap(),
            currency_code: "USD".into(),
            status: sankasi_ap::BillStatus::Draft,
            lines: vec![sankasi_ap::BillLine {
                line_number: 1,
                description: "consulting".into(),
                quantity: dec!(2),
                unit_price: dec!(50),
                amount: dec!(100),
                expense_account_code: "5000".into(),
                po_line_ref: None,
            }],
            total_amount: dec!(100),
            withholding_amount: Decimal::ZERO,
            net_payable: dec!(100),
            po_number: None,
            receipt_number: None,
        };

        let req = Request::builder()
            .method("POST")
            .uri("/api/finance/ap-bills/validate")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(serde_json::json!({ "bill": bill }).to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Break the net payable so validation rejects.
        bill.net_payable = dec!(999);
        let req = Request::builder()
            .method("POST")
            .uri("/api/finance/ap-bills/validate")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(serde_json::json!({ "bill": bill }).to_string()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(),
        )
        .unwrap();
        assert_eq!(body["valid"], false);
    }


    // ------------------------------------------------------------------
    // BL4853: HTTP end-to-end test for the treasury crate's bank
    // reconciliation engine over the real api router + Postgres.
    // ------------------------------------------------------------------



    async fn post_json(
        app: axum::Router,
        token: String,
        uri: String,
        body: serde_json::Value,
    ) -> (axum::http::StatusCode, serde_json::Value) {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        if !status.is_success() {
        }
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, body)
    }

    #[sqlx::test(migrations = false)]
    async fn bl4853_treasury_reconcile_endpoint_matches_statement_lines(pool: sqlx::PgPool) {
        let (tenant_id, _, _) = seed_ledger(&pool).await;
        let state = test_state(pool.clone());
        let token = login(&pool, tenant_id, state.clone()).await;
        let app = full_app(state);

        let (status, body) = post_json(
            app,
            token,
            "/api/finance/treasury/reconcile".into(),
            serde_json::json!({
                "statement_lines": [
                    {
                        "date": "2026-01-10",
                        "amount": "100.00",
                        "currency": "USD",
                        "reference": "INV-1",
                        "description": "customer payment",
                        "counterparty": "Acme"
                    },
                    {
                        "date": "2026-01-11",
                        "amount": "-20.00",
                        "currency": "USD",
                        "reference": "BANK-FEE",
                        "description": "fee",
                        "counterparty": "Bank"
                    }
                ],
                "ledger_entries": [
                    {
                        "id": Uuid::new_v4(),
                        "amount": "100.00",
                        "reference": "INV-1",
                        "entry_date": "2026-01-10"
                    }
                ],
                "rules": [
                    { "field_to_match": "reference", "tolerance_days": 0, "tolerance_amount": "0" }
                ],
            }),
        ).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["matched"].as_array().unwrap().len(), 1);
        assert_eq!(body["unreconciled_statement"].as_array().unwrap().len(), 1);
        assert_eq!(body["unreconciled_ledger"].as_array().unwrap().len(), 0);
    }

}
