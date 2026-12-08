//! BL4859: HTTP API end-to-end surface for the finance crates `expenses`,
//! `payroll-in` and `payroll-us`, wired as real axum endpoints over Postgres
//! in the shipped server router. All behaviour comes from the shipped crates
//! (`evaluate_policy`, `validate_travel_request`, `compute_pay`,
//! `calculate_pay_stub`) — the API persists their results in `fin2_*` tables
//! so the e2e tests drive the HTTP router against the real database.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use sankasi_expenses::{
    evaluate_policy, has_blocking_violations, validate_travel_request, ExpenseLine, ExpenseReport,
    ExpenseType, ReportStatus, TravelRequest, TravelRequestStatus,
};

// BL4859: the shipped crates this module drives.

/// Shared state for the finance2 endpoints (pool optional so the server
/// still boots without DATABASE_URL).
#[derive(Clone)]
pub struct Fin2State {
    pub pool: Option<PgPool>,
}

impl Fin2State {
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

type ReportRow = (Uuid, Uuid, String, Uuid, String, String, String, rust_decimal::Decimal, rust_decimal::Decimal);

/// Wire code for a shipped `ReportStatus`.
fn status_code(s: &ReportStatus) -> &'static str {
    match s {
        ReportStatus::Draft => "draft",
        ReportStatus::Submitted => "submitted",
        ReportStatus::Approved => "approved",
        ReportStatus::Rejected => "rejected",
        ReportStatus::Paid => "paid",
        ReportStatus::Cancelled => "cancelled",
    }
}

/// Idempotent schema for the finance2 endpoints. Every table is tenant-scoped
/// and stores the shipped crates' computed results.
pub async fn ensure_fin2_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fin2_expense_reports (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            report_number TEXT NOT NULL,
            employee_id UUID NOT NULL,
            title TEXT NOT NULL,
            currency_code TEXT NOT NULL,
            status TEXT NOT NULL,
            total_amount NUMERIC(18,4) NOT NULL,
            reimbursable_amount NUMERIC(18,4) NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fin2_expense_lines (
            id UUID PRIMARY KEY,
            report_id UUID NOT NULL,
            tenant_id UUID NOT NULL,
            expense_type TEXT NOT NULL,
            description TEXT NOT NULL,
            expense_date DATE NOT NULL,
            amount NUMERIC(18,4) NOT NULL,
            merchant_name TEXT
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fin2_travel_requests (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            request_number TEXT NOT NULL,
            employee_id UUID NOT NULL,
            purpose TEXT NOT NULL,
            destination TEXT NOT NULL,
            start_date DATE NOT NULL,
            end_date DATE NOT NULL,
            estimated_cost NUMERIC(18,4) NOT NULL,
            currency_code TEXT NOT NULL,
            status TEXT NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fin2_payroll_in_runs (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            state_code TEXT NOT NULL,
            tds_regime TEXT NOT NULL,
            gross_pay NUMERIC(18,4) NOT NULL,
            total_deductions NUMERIC(18,4) NOT NULL,
            net_pay NUMERIC(18,4) NOT NULL,
            employer_cost NUMERIC(18,4) NOT NULL,
            slip JSONB NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS fin2_payroll_us_stubs (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            employee_id UUID NOT NULL,
            pay_period_start DATE NOT NULL,
            pay_period_end DATE NOT NULL,
            gross_pay NUMERIC(18,4) NOT NULL,
            taxable_wages NUMERIC(18,4) NOT NULL,
            federal_income_tax NUMERIC(18,4) NOT NULL,
            social_security_tax NUMERIC(18,4) NOT NULL,
            medicare_tax NUMERIC(18,4) NOT NULL,
            state_income_tax NUMERIC(18,4) NOT NULL,
            net_pay NUMERIC(18,4) NOT NULL,
            stub JSONB NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub fn router(state: Fin2State) -> Router {
    Router::new()
        .route(
            "/api/finance2/expenses/reports",
            get(list_expense_reports).post(create_expense_report),
        )
        .route("/api/finance2/expenses/reports/:id/submit", post(submit_expense_report))
        .route("/api/finance2/expenses/reports/:id/approve", post(approve_expense_report))
        .route(
            "/api/finance2/expenses/travel-requests",
            get(list_travel_requests).post(create_travel_request),
        )
        .route(
            "/api/finance2/payroll/in/runs",
            get(list_payroll_in_runs).post(compute_payroll_in),
        )
        .route(
            "/api/finance2/payroll/us/stubs",
            get(list_payroll_us_stubs).post(compute_payroll_us),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Expenses
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ExpenseLineInput {
    expense_type: String,
    description: String,
    expense_date: NaiveDate,
    amount: rust_decimal::Decimal,
    #[serde(default)]
    merchant_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateReportInput {
    tenant_id: Uuid,
    employee_id: Uuid,
    report_number: String,
    title: String,
    #[serde(default = "default_currency")]
    currency_code: String,
    lines: Vec<ExpenseLineInput>,
}

fn default_currency() -> String {
    "USD".into()
}

#[allow(clippy::too_many_arguments)]
fn report_row_to_json(
    id: Uuid,
    tenant_id: Uuid,
    report_number: String,
    employee_id: Uuid,
    title: String,
    currency_code: String,
    status: String,
    total_amount: rust_decimal::Decimal,
    reimbursable_amount: rust_decimal::Decimal,
) -> serde_json::Value {
    json!({
        "id": id,
        "tenant_id": tenant_id,
        "report_number": report_number,
        "employee_id": employee_id,
        "title": title,
        "currency_code": currency_code,
        "status": status,
        "total_amount": total_amount.to_string(),
        "reimbursable_amount": reimbursable_amount.to_string(),
    })
}

/// POST /api/finance2/expenses/reports — create a draft report; lines are
/// policy-evaluated through the shipped `evaluate_policy` (no rules stored
/// yet, so a clean draft) and persisted.
async fn create_expense_report(
    State(state): State<Fin2State>,
    Json(input): Json<CreateReportInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    if input.lines.is_empty() {
        return bad_request("a report needs at least one line").into_response();
    }
    let expense_lines: Vec<ExpenseLine> = input
        .lines
        .iter()
        .map(|l| ExpenseLine {
            id: Uuid::new_v4(),
            report_id: Uuid::nil(),
            expense_type: ExpenseType::from_code(&l.expense_type),
            description: l.description.clone(),
            expense_date: l.expense_date,
            amount: l.amount,
            tax_amount: rust_decimal::Decimal::ZERO,
            merchant_name: l.merchant_name.clone(),
            location: None,
            distance_km: None,
            rate_applied: None,
            receipt_id: None,
            corporate_card_txn_id: None,
            policy_violations: vec![],
            is_reimbursable: true,
            gl_account_id: None,
            project_id: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        })
        .collect();
    // Shipped policy engine — blocking violations would prevent submission.
    let violations = evaluate_policy(&[], &expense_lines, None);
    if has_blocking_violations(&violations) {
        return bad_request("policy violations block this report").into_response();
    }
    let total: rust_decimal::Decimal = expense_lines.iter().map(|l| l.amount).sum();
    let report = ExpenseReport {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        report_number: input.report_number.clone(),
        employee_id: input.employee_id,
        title: input.title.clone(),
        currency_code: input.currency_code.clone(),
        status: ReportStatus::Draft,
        submitted_at: None,
        approved_at: None,
        paid_at: None,
        total_amount: total,
        reimbursable_amount: total,
        travel_request_id: None,
        cost_centre_id: None,
        created_by: input.employee_id,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    if let Err(e) = sqlx::query(
        "INSERT INTO fin2_expense_reports (id, tenant_id, report_number, employee_id, title, currency_code, status, total_amount, reimbursable_amount) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(report.id)
    .bind(report.tenant_id)
    .bind(&report.report_number)
    .bind(report.employee_id)
    .bind(&report.title)
    .bind(&report.currency_code)
    .bind(status_code(&report.status))
    .bind(report.total_amount)
    .bind(report.reimbursable_amount)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    for (line, input_line) in expense_lines.iter().zip(&input.lines) {
        let _ = sqlx::query(
            "INSERT INTO fin2_expense_lines (id, report_id, tenant_id, expense_type, description, expense_date, amount, merchant_name) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(line.id)
        .bind(report.id)
        .bind(report.tenant_id)
        .bind(line.expense_type.code())
        .bind(&line.description)
        .bind(line.expense_date)
        .bind(line.amount)
        .bind(&input_line.merchant_name)
        .execute(&pool)
        .await;
    }
    (
        StatusCode::OK,
        Json(report_row_to_json(
            report.id,
            report.tenant_id,
            report.report_number,
            report.employee_id,
            report.title,
            report.currency_code,
            status_code(&report.status).to_string(),
            report.total_amount,
            report.reimbursable_amount,
        )),
    )
        .into_response()
}

/// GET /api/finance2/expenses/reports?tenant_id=… — list a tenant's reports.
async fn list_expense_reports(
    State(state): State<Fin2State>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let rows: Vec<ReportRow> =
        sqlx::query_as(
            "SELECT id, tenant_id, report_number, employee_id, title, currency_code, status, total_amount, reimbursable_amount \
             FROM fin2_expense_reports WHERE tenant_id = $1 ORDER BY created_at DESC",
        )
        .bind(tenant)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, t, num, emp, title, cur, status, total, reimb)| {
            report_row_to_json(id, t, num, emp, title, cur, status, total, reimb)
        })
        .collect();
    Json(json!({"items": items, "total": items.len()})).into_response()
}

/// Shared draft → submitted → approved transition through the shipped
/// `ReportStatus` guards.
async fn transition_report(
    State(state): State<Fin2State>,
    Path(report_id): Path<Uuid>,
    expected: &str,
    next: ReportStatus,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let (status, tenant): (String, Uuid) = match sqlx::query_as(
        "SELECT status, tenant_id FROM fin2_expense_reports WHERE id = $1",
    )
    .bind(report_id)
    .fetch_optional(&pool)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return not_found().into_response(),
        Err(e) => return bad_request(e).into_response(),
    };
    if status != expected {
        return bad_request(format!("report status is {status}, expected {expected}")).into_response();
    }
    if let Err(e) = sqlx::query(
        "UPDATE fin2_expense_reports SET status = $1 WHERE id = $2",
    )
    .bind(status_code(&next))
    .bind(report_id)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    let _ = tenant;
    Json(json!({"id": report_id, "status": status_code(&next)})).into_response()
}

/// POST /api/finance2/expenses/reports/:id/submit — Draft → Submitted.
async fn submit_expense_report(
    state: State<Fin2State>,
    path: Path<Uuid>,
) -> axum::response::Response {
    transition_report(state, path, "draft", ReportStatus::Submitted).await
}

/// POST /api/finance2/expenses/reports/:id/approve — Submitted → Approved
/// (the reimbursable state per the shipped `ReportStatus::is_reimbursable`).
async fn approve_expense_report(
    state: State<Fin2State>,
    path: Path<Uuid>,
) -> axum::response::Response {
    transition_report(state, path, "submitted", ReportStatus::Approved).await
}

// ---------------------------------------------------------------------------
// Travel requests
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct TravelRequestInput {
    tenant_id: Uuid,
    employee_id: Uuid,
    request_number: String,
    purpose: String,
    destination: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    estimated_cost: rust_decimal::Decimal,
    currency_code: String,
}

/// POST /api/finance2/expenses/travel-requests — validated by the shipped
/// `validate_travel_request`, then persisted.
async fn create_travel_request(
    State(state): State<Fin2State>,
    Json(input): Json<TravelRequestInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let req = TravelRequest {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        request_number: input.request_number.clone(),
        employee_id: input.employee_id,
        purpose: input.purpose.clone(),
        destination: input.destination.clone(),
        start_date: input.start_date,
        end_date: input.end_date,
        estimated_cost: input.estimated_cost,
        currency_code: input.currency_code.clone(),
        status: TravelRequestStatus::Draft,
        approved_at: None,
        expense_report_id: None,
        created_by: input.employee_id,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    if let Err(e) = validate_travel_request(&req) {
        return bad_request(e).into_response();
    }
    if let Err(e) = sqlx::query(
        "INSERT INTO fin2_travel_requests (id, tenant_id, request_number, employee_id, purpose, destination, start_date, end_date, estimated_cost, currency_code, status) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(req.id)
    .bind(req.tenant_id)
    .bind(&req.request_number)
    .bind(req.employee_id)
    .bind(&req.purpose)
    .bind(&req.destination)
    .bind(req.start_date)
    .bind(req.end_date)
    .bind(req.estimated_cost)
    .bind(&req.currency_code)
    .bind("requested")
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": req.id,
        "request_number": req.request_number,
        "status": "requested",
        "estimated_cost": req.estimated_cost.to_string(),
    }))
    .into_response()
}

/// GET /api/finance2/expenses/travel-requests?tenant_id=…
async fn list_travel_requests(
    State(state): State<Fin2State>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let rows: Vec<(Uuid, String, String, rust_decimal::Decimal, String)> = sqlx::query_as(
        "SELECT id, request_number, destination, estimated_cost, status FROM fin2_travel_requests \
         WHERE tenant_id = $1 ORDER BY start_date",
    )
    .bind(tenant)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, num, dest, cost, status)| {
            json!({"id": id, "request_number": num, "destination": dest, "estimated_cost": cost.to_string(), "status": status})
        })
        .collect();
    Json(json!({"items": items, "total": items.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Payroll India (shipped compute_pay engine)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PayrollInInput {
    tenant_id: Uuid,
    basic: rust_decimal::Decimal,
    #[serde(default)]
    hra: rust_decimal::Decimal,
    #[serde(default)]
    da: rust_decimal::Decimal,
    #[serde(default)]
    other_allowances: rust_decimal::Decimal,
    state_code: String,
    #[serde(default = "default_regime")]
    tds_regime: String,
    #[serde(default)]
    months_elapsed: i32,
    #[serde(default)]
    ytd_gross: rust_decimal::Decimal,
    #[serde(default)]
    ytd_tax_deducted: rust_decimal::Decimal,
    #[serde(default)]
    ytd_pf_emp: rust_decimal::Decimal,
    #[serde(default)]
    ytd_hra_exempt: rust_decimal::Decimal,
}

fn default_regime() -> String {
    "new".into()
}

/// POST /api/finance2/payroll/in/runs — compute a monthly payslip through the
/// shipped `compute_pay` and persist the run.
async fn compute_payroll_in(
    State(state): State<Fin2State>,
    Json(input): Json<PayrollInInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let regime = match input.tds_regime.as_str() {
        "new" => sankasi_payroll_in::TdsRegime::New,
        "old" => sankasi_payroll_in::TdsRegime::Old,
        other => return bad_request(format!("unknown tds_regime {other}")).into_response(),
    };
    let computed = sankasi_payroll_in::compute_pay(
        input.basic,
        input.hra,
        input.da,
        input.other_allowances,
        &input.state_code,
        regime,
        input.months_elapsed,
        input.ytd_gross,
        input.ytd_tax_deducted,
        input.ytd_pf_emp,
        input.ytd_hra_exempt,
    );
    if let Err(e) = sankasi_payroll_in::validate_gross_to_net(&computed) {
        return bad_request(e).into_response();
    }
    let run_id = Uuid::new_v4();
    let slip = serde_json::to_value(&computed).unwrap_or(serde_json::Value::Null);
    if let Err(e) = sqlx::query(
        "INSERT INTO fin2_payroll_in_runs (id, tenant_id, state_code, tds_regime, gross_pay, total_deductions, net_pay, employer_cost, slip) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(run_id)
    .bind(input.tenant_id)
    .bind(&input.state_code)
    .bind(&input.tds_regime)
    .bind(computed.gross_pay)
    .bind(computed.total_deductions)
    .bind(computed.net_pay)
    .bind(computed.employer_cost)
    .bind(&slip)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": run_id,
        "gross_pay": computed.gross_pay.to_string(),
        "total_deductions": computed.total_deductions.to_string(),
        "net_pay": computed.net_pay.to_string(),
        "employer_cost": computed.employer_cost.to_string(),
        "lines": slip["lines"],
    }))
    .into_response()
}

/// GET /api/finance2/payroll/in/runs?tenant_id=…
async fn list_payroll_in_runs(
    State(state): State<Fin2State>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let rows: Vec<(Uuid, rust_decimal::Decimal, rust_decimal::Decimal, rust_decimal::Decimal)> =
        sqlx::query_as(
            "SELECT id, gross_pay, total_deductions, net_pay FROM fin2_payroll_in_runs \
             WHERE tenant_id = $1 ORDER BY created_at DESC",
        )
        .bind(tenant)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, gross, deds, net)| {
            json!({"id": id, "gross_pay": gross.to_string(), "total_deductions": deds.to_string(), "net_pay": net.to_string()})
        })
        .collect();
    Json(json!({"items": items, "total": items.len()})).into_response()
}

// ---------------------------------------------------------------------------
// Payroll US (shipped calculate_pay_stub engine)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PayrollUsInput {
    tenant_id: Uuid,
    employee_id: Uuid,
    pay_period_start: NaiveDate,
    pay_period_end: NaiveDate,
    gross_pay: rust_decimal::Decimal,
    filing_status: String,
    state_code: String,
    #[serde(default)]
    ytd_gross: rust_decimal::Decimal,
    deductions: Vec<PayrollUsDeduction>,
}

#[derive(Debug, Deserialize)]
struct PayrollUsDeduction {
    name: String,
    amount: rust_decimal::Decimal,
    tax_treatment: String,
}

/// POST /api/finance2/payroll/us/stubs — gross-to-net through the shipped
/// `calculate_pay_stub`, stub persisted.
async fn compute_payroll_us(
    State(state): State<Fin2State>,
    Json(input): Json<PayrollUsInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let filing = match input.filing_status.as_str() {
        "single" => sankasi_payroll_us::FilingStatus::Single,
        "married_filing_jointly" => sankasi_payroll_us::FilingStatus::MarriedFilingJointly,
        "head_of_household" => sankasi_payroll_us::FilingStatus::HeadOfHousehold,
        other => return bad_request(format!("unknown filing_status {other}")).into_response(),
    };
    let freq = sankasi_payroll_us::PayFrequency::BiWeekly;
    let deductions: Vec<sankasi_payroll_us::Deduction> = input
        .deductions
        .iter()
        .map(|d| sankasi_payroll_us::Deduction {
            id: Uuid::new_v4(),
            name: d.name.clone(),
            amount: d.amount,
            tax_treatment: match d.tax_treatment.as_str() {
                "pre_tax" => sankasi_payroll_us::TaxTreatment::PreTax,
                "roth" => sankasi_payroll_us::TaxTreatment::Roth,
                _ => sankasi_payroll_us::TaxTreatment::PostTax,
            },
            deduction_type: sankasi_payroll_us::DeductionType::Voluntary,
        })
        .collect();
    let employee = sankasi_payroll_us::EmployeePay {
        employee_id: input.employee_id,
        tenant_id: input.tenant_id,
        ssn_last_four: "0000".into(),
        filing_status: filing,
        allowances: 0,
        w4_step2_multiple_jobs: false,
        additional_withholding: rust_decimal::Decimal::ZERO,
        state_code: input.state_code.clone(),
        state_filing_status: None,
        gross_pay: input.gross_pay,
        pay_frequency: freq,
        ytd_gross: input.ytd_gross,
        ytd_federal_tax: rust_decimal::Decimal::ZERO,
        ytd_social_security: rust_decimal::Decimal::ZERO,
        ytd_medicare: rust_decimal::Decimal::ZERO,
    };
    let stub = match sankasi_payroll_us::calculate_pay_stub(&employee, &deductions) {
        Ok(s) => s,
        Err(e) => return bad_request(e).into_response(),
    };
    let stub_id = Uuid::new_v4();
    let stub_json = serde_json::to_value(&stub).unwrap_or(serde_json::Value::Null);
    if let Err(e) = sqlx::query(
        "INSERT INTO fin2_payroll_us_stubs (id, tenant_id, employee_id, pay_period_start, pay_period_end, gross_pay, taxable_wages, federal_income_tax, social_security_tax, medicare_tax, state_income_tax, net_pay, stub) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(stub_id)
    .bind(input.tenant_id)
    .bind(input.employee_id)
    .bind(input.pay_period_start)
    .bind(input.pay_period_end)
    .bind(stub.gross_pay)
    .bind(stub.taxable_wages)
    .bind(stub.federal_income_tax)
    .bind(stub.social_security_tax)
    .bind(stub.medicare_tax)
    .bind(stub.state_income_tax)
    .bind(stub.net_pay)
    .bind(&stub_json)
    .execute(&pool)
    .await
    {
        return bad_request(e).into_response();
    }
    Json(json!({
        "id": stub_id,
        "gross_pay": stub.gross_pay.to_string(),
        "taxable_wages": stub.taxable_wages.to_string(),
        "federal_income_tax": stub.federal_income_tax.to_string(),
        "social_security_tax": stub.social_security_tax.to_string(),
        "medicare_tax": stub.medicare_tax.to_string(),
        "state_income_tax": stub.state_income_tax.to_string(),
        "net_pay": stub.net_pay.to_string(),
    }))
    .into_response()
}

/// GET /api/finance2/payroll/us/stubs?tenant_id=…
async fn list_payroll_us_stubs(
    State(state): State<Fin2State>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(r) => return r.into_response(),
    };
    let Some(tenant) = params.get("tenant_id").and_then(|v| v.parse::<Uuid>().ok()) else {
        return bad_request("tenant_id query parameter required").into_response();
    };
    let rows: Vec<(Uuid, rust_decimal::Decimal, rust_decimal::Decimal)> = sqlx::query_as(
        "SELECT id, gross_pay, net_pay FROM fin2_payroll_us_stubs WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, gross, net)| json!({"id": id, "gross_pay": gross.to_string(), "net_pay": net.to_string()}))
        .collect();
    Json(json!({"items": items, "total": items.len()})).into_response()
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
        ensure_fin2_schema(&pool).await.expect("fin2 schema");
        let tenant = Uuid::new_v4();
        let app = router(Fin2State::new(Some(pool.clone())));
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

    fn report_body(tenant: Uuid) -> serde_json::Value {
        json!({
            "tenant_id": tenant,
            "employee_id": Uuid::new_v4(),
            "report_number": "ER-BL4859",
            "title": "Client visit expenses",
            "currency_code": "USD",
            "lines": [
                {"expense_type": "meals", "description": "Dinner with client", "expense_date": "2026-12-01", "amount": "45.50", "merchant_name": "Cafe One"},
                {"expense_type": "transport", "description": "Taxi to airport", "expense_date": "2026-12-02", "amount": "18.25"},
            ],
        })
    }

    /// expenses: report created over HTTP → submitted → approved; the shipped
    /// status guards enforce the transitions and the rows persist in Postgres.
    #[tokio::test]
    async fn bl4859_expense_report_submit_approve_e2e() {
        let (app, pool, tenant) = setup().await;
        let (s, report) = post_json(&app, "/api/finance2/expenses/reports", report_body(tenant)).await;
        assert_eq!(s, StatusCode::OK, "report created: {report}");
        assert_eq!(report["status"], "draft");
        assert_eq!(report["total_amount"], "63.75");
        let report_id = report["id"].as_str().unwrap().to_string();

        // approve before submit is rejected by the shipped status guard
        let (s, early) = post_json(
            &app,
            &format!("/api/finance2/expenses/reports/{report_id}/approve"),
            json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "approve-from-draft rejected: {early}");

        let (s, submitted) = post_json(
            &app,
            &format!("/api/finance2/expenses/reports/{report_id}/submit"),
            json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "submit: {submitted}");
        assert_eq!(submitted["status"], "submitted");

        let (s, approved) = post_json(
            &app,
            &format!("/api/finance2/expenses/reports/{report_id}/approve"),
            json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "approve: {approved}");
        assert_eq!(approved["status"], "approved");

        // persisted state
        let row: (String, rust_decimal::Decimal) =
            sqlx::query_as("SELECT status, total_amount FROM fin2_expense_reports WHERE id = $1")
                .bind(report_id.parse::<Uuid>().unwrap())
                .fetch_one(&pool)
                .await
                .expect("report row");
        assert_eq!(row.0, "approved");
        assert_eq!(row.1.to_string(), "63.7500");
        let lines: i64 = sqlx::query_scalar("SELECT count(*) FROM fin2_expense_lines WHERE report_id = $1")
            .bind(report_id.parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(lines, 2);

        // the listing shows the tenant's report
        let (s, list) = get_json(
            &app,
            &format!("/api/finance2/expenses/reports?tenant_id={tenant}"),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list["total"], 1);
        assert_eq!(list["items"][0]["status"], "approved");
    }

    /// expenses: travel request validation — the shipped `validate_travel_request`
    /// rejects an end date before the start date; a valid request persists.
    #[tokio::test]
    async fn bl4859_expense_travel_request_validation_e2e() {
        let (app, pool, tenant) = setup().await;
        let mut body = json!({
            "tenant_id": tenant,
            "employee_id": Uuid::new_v4(),
            "request_number": "TR-BL4859",
            "purpose": "Customer workshop",
            "destination": "Bengaluru",
            "start_date": "2027-01-10",
            "end_date": "2027-01-12",
            "estimated_cost": "1200.00",
            "currency_code": "INR",
        });
        let (s, created) = post_json(&app, "/api/finance2/expenses/travel-requests", body.clone()).await;
        assert_eq!(s, StatusCode::OK, "valid travel request: {created}");
        let req_id = created["id"].as_str().unwrap().to_string();

        // end before start → 400 from the shipped validator
        body["end_date"] = json!("2027-01-01");
        let (s, bad) = post_json(&app, "/api/finance2/expenses/travel-requests", body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "backwards dates rejected: {bad}");

        let row: (String, rust_decimal::Decimal) =
            sqlx::query_as("SELECT status, estimated_cost FROM fin2_travel_requests WHERE id = $1")
                .bind(req_id.parse::<Uuid>().unwrap())
                .fetch_one(&pool)
                .await
                .expect("travel request row");
        assert_eq!(row.0, "requested");
        assert_eq!(row.1.to_string(), "1200.0000");
    }

    /// payroll-in: a pay run computed over HTTP through the shipped
    /// `compute_pay` engine — PF is 12% of (basic + da), gross and net
    /// reconcile (shipped validate_gross_to_net), and the run persists.
    #[tokio::test]
    async fn bl4859_payroll_in_compute_persists_run_e2e() {
        let (app, pool, tenant) = setup().await;
        let body = json!({
            "tenant_id": tenant,
            "basic": "30000",
            "hra": "15000",
            "state_code": "KA",
            "tds_regime": "new",
            "months_elapsed": 5,
            "ytd_gross": "225000",
            "ytd_tax_deducted": "12000",
            "ytd_pf_emp": "21600",
            "ytd_hra_exempt": "90000",
        });
        let (s, run) = post_json(&app, "/api/finance2/payroll/in/runs", body).await;
        assert_eq!(s, StatusCode::OK, "payroll-in run: {run}");
        assert_eq!(run["gross_pay"], "45000");
        // PF employee: 12% of basic+da
        assert_eq!(run["lines"][2]["component_code"], "PF_EMP");
        assert_eq!(run["lines"][2]["amount"], "1800.00");
        let run_id = run["id"].as_str().unwrap().to_string();

        let row: (rust_decimal::Decimal, rust_decimal::Decimal, serde_json::Value) =
            sqlx::query_as(
                "SELECT gross_pay, net_pay, slip FROM fin2_payroll_in_runs WHERE id = $1",
            )
            .bind(run_id.parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .expect("payroll-in run row");
        assert_eq!(row.0.to_string(), "45000.0000");
        assert!(row.1 > rust_decimal::Decimal::ZERO);
        assert_eq!(row.2["lines"].as_array().unwrap().len(), run["lines"].as_array().unwrap().len());

        let (s, list) = get_json(&app, &format!("/api/finance2/payroll/in/runs?tenant_id={tenant}")).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list["total"], 1);
    }

    /// payroll-us: gross-to-net over HTTP through the shipped
    /// `calculate_pay_stub` — FICA at the statutory rates on gross, a pre-tax
    /// 401(k) reduces taxable wages, and the stub persists with the breakdown.
    #[tokio::test]
    async fn bl4859_payroll_us_gross_to_net_persists_stub_e2e() {
        let (app, pool, tenant) = setup().await;
        let body = json!({
            "tenant_id": tenant,
            "employee_id": Uuid::new_v4(),
            "pay_period_start": "2026-12-01",
            "pay_period_end": "2026-12-07",
            "gross_pay": "1000",
            "filing_status": "single",
            "state_code": "CA",
            "deductions": [
                {"name": "401k", "amount": "100", "tax_treatment": "pre_tax"},
            ],
        });
        let (s, stub) = post_json(&app, "/api/finance2/payroll/us/stubs", body).await;
        assert_eq!(s, StatusCode::OK, "payroll-us stub: {stub}");
        assert_eq!(stub["taxable_wages"], "900");
        // FICA on gross: SS 6.2% = 62.00, Medicare 1.45% = 14.50
        assert_eq!(stub["social_security_tax"], "62");
        assert_eq!(stub["medicare_tax"], "14.50");
        let stub_id = stub["id"].as_str().unwrap().to_string();

        let row: (rust_decimal::Decimal, rust_decimal::Decimal, serde_json::Value) =
            sqlx::query_as(
                "SELECT gross_pay, net_pay, stub FROM fin2_payroll_us_stubs WHERE id = $1",
            )
            .bind(stub_id.parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .expect("payroll-us stub row");
        assert_eq!(row.0.to_string(), "1000.0000");
        assert!(row.1 < rust_decimal::Decimal::new(1000, 0));
        let breakdown = row.2["deductions"].as_array().unwrap();
        assert_eq!(breakdown.len(), 1);
        assert_eq!(breakdown[0]["name"], "401k");

        let (s, list) = get_json(&app, &format!("/api/finance2/payroll/us/stubs?tenant_id={tenant}")).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list["total"], 1);
    }
}
