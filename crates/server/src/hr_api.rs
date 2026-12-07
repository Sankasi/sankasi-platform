//! BL4781: HR backend — employees and org units (departments) over the
//! object engine's shipped `employee` / `department` objects, leave requests
//! over the `absence_request` store with a pending -> approved|rejected
//! transition guard, and payroll runs + payslips computed through the shipped
//! sankasi-payroll-in engine. Merged into the shipped server router like the
//! service, dashboard and admin endpoints.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use std::sync::Mutex;
use uuid::Uuid;

/// Shared state for the HR endpoints.
#[derive(Clone)]
pub struct HrState {
    pub pool: Option<PgPool>,
    /// In-process payroll runs (run header + computed payslips per run).
    pub runs: std::sync::Arc<Mutex<Vec<PayrollRun>>>,
    /// In-process leave (absence) requests.
    pub absences: std::sync::Arc<Mutex<Vec<LeaveRequest>>>,
}

/// One computed payslip (BL4781 wire shape over the payroll-in engine).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PaySlip {
    pub id: Uuid,
    pub run_id: Uuid,
    pub employee_number: String,
    pub employee_name: String,
    pub month: String,
    pub gross_pay: Decimal,
    pub total_deductions: Decimal,
    pub net_pay: Decimal,
    pub lines: serde_json::Value,
}

/// One payroll run: period + the payslips computed for it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PayrollRun {
    pub id: Uuid,
    pub period_month: String,
    pub status: String,
    pub employee_count: usize,
    pub total_net: Decimal,
    pub payslips: Vec<PaySlip>,
    pub created_at: DateTime<Utc>,
}

impl HrState {
    pub fn new(pool: Option<PgPool>) -> Self {
        Self {
            pool,
            runs: std::sync::Arc::new(Mutex::new(Vec::new())),
            absences: std::sync::Arc::new(Mutex::new(Vec::new())),
        }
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
// Shared list params (same shape as the other endpoint modules)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ListParams {
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

fn page_bounds(p: &ListParams) -> (i64, i64) {
    let page = p.page.unwrap_or(1).max(1);
    let size = p.page_size.unwrap_or(25).clamp(1, 200);
    (page, size)
}

/// Resolve the tenant from the seeded objects (single-tenant dev server).
async fn seeded_tenant(pool: &PgPool, object_api: &str) -> Option<Uuid> {
    sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = $1 LIMIT 1",
    )
    .bind(object_api)
    .fetch_optional(pool)
    .await
    .unwrap_or(None)
    .map(|(t,)| t)
}

#[derive(Debug, Deserialize)]
pub struct CreateEmployeeInput {
    pub employee_number: String,
    pub first_name: String,
    pub last_name: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub department_id: Option<String>,
}

/// GET /api/hr/employees — list employees with search and paging.
pub async fn list_employees(
    State(state): State<HrState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = seeded_tenant(&pool, "employee").await else {
        return (
            StatusCode::OK,
            Json(json!({"records": [], "total": 0, "page": 1, "page_size": 25,
                    "note": "employee object not seeded"})),
        )
            .into_response();
    };
    let (page, size) = page_bounds(&params);
    let offset = (page - 1) * size;
    match sankasi_core::object_engine::list_records(&pool, tenant_id, "employee", None, true, size as i32, offset).await {
        Ok((rows, total)) => {
            let q = params.q.as_deref().unwrap_or("").to_lowercase();
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .filter(|(_, data)| {
                    if q.is_empty() {
                        return true;
                    }
                    serde_json::to_string(data)
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
                })
                .map(|(id, data)| json!({"id": id, "data": data}))
                .collect();
            (
                StatusCode::OK,
                Json(json!({"records": records, "total": total, "page": page, "page_size": size})),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("list employees failed: {e}")})),
        )
            .into_response(),
    }
}

/// POST /api/hr/employees — create an employee through the object engine.
pub async fn create_employee(
    State(state): State<HrState>,
    Json(input): Json<CreateEmployeeInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if input.employee_number.trim().is_empty()
        || input.first_name.trim().is_empty()
        || input.last_name.trim().is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "employee_number, first_name and last_name are required"})),
        )
            .into_response();
    }
    let Some(tenant_id) = seeded_tenant(&pool, "employee").await else {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "employee object not seeded"})),
        )
            .into_response();
    };
    let mut data = serde_json::Map::new();
    data.insert(
        "employee_number".into(),
        json!(input.employee_number.trim()),
    );
    data.insert("first_name".into(), json!(input.first_name.trim()));
    data.insert("last_name".into(), json!(input.last_name.trim()));
    if let Some(v) = input.email {
        data.insert("email".into(), json!(v));
    }
    if let Some(v) = input.phone {
        data.insert("phone".into(), json!(v));
    }
    if let Some(v) = input.department_id {
        data.insert("department_id".into(), json!(v));
    }
    match sankasi_core::object_engine::create_record(&pool, tenant_id, "employee", &data, None)
        .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("create employee failed: {e}")})),
        )
            .into_response(),
    }
}

/// GET /api/hr/employees/:id — one employee.
pub async fn get_employee(
    State(state): State<HrState>,
    Path(employee_id): Path<Uuid>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = seeded_tenant(&pool, "employee").await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "employee object not seeded"})),
        )
            .into_response();
    };
    match sankasi_core::object_engine::get_record(&pool, tenant_id, "employee", employee_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(json!({"id": employee_id, "data": data})),
        )
            .into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "employee not found"})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateEmployeeInput {
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub last_name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub department_id: Option<String>,
}

/// PATCH /api/hr/employees/:id — edit employee fields.
pub async fn update_employee(
    State(state): State<HrState>,
    Path(employee_id): Path<Uuid>,
    Json(input): Json<UpdateEmployeeInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = seeded_tenant(&pool, "employee").await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "employee object not seeded"})),
        )
            .into_response();
    };
    let mut data = serde_json::Map::new();
    if let Some(v) = &input.first_name {
        if v.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "first_name cannot be blank"})),
            )
                .into_response();
        }
        data.insert("first_name".into(), json!(v.trim()));
    }
    if let Some(v) = &input.last_name {
        if v.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "last_name cannot be blank"})),
            )
                .into_response();
        }
        data.insert("last_name".into(), json!(v.trim()));
    }
    for (k, v) in [
        ("email", &input.email),
        ("phone", &input.phone),
        ("department_id", &input.department_id),
    ] {
        if let Some(val) = v {
            data.insert(k.into(), json!(val));
        }
    }
    if data.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "nothing to update"})),
        )
            .into_response();
    }
    match sankasi_core::object_engine::update_record(
        &pool,
        tenant_id,
        "employee",
        employee_id,
        &data,
        None,
    )
    .await
    {
        Ok(()) => (StatusCode::OK, Json(json!({"id": employee_id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("update employee failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Org units (object engine `department`)
// ---------------------------------------------------------------------------

/// GET /api/hr/org-units — list departments with search and paging.
pub async fn list_org_units(
    State(state): State<HrState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some(tenant_id) = seeded_tenant(&pool, "department").await else {
        return (
            StatusCode::OK,
            Json(
                json!({"records": [], "total": 0, "page": 1, "page_size": 25,
                    "note": "department object not seeded"}),
            ),
        )
            .into_response();
    };
    let (page, size) = page_bounds(&params);
    let offset = (page - 1) * size;
    match sankasi_core::object_engine::list_records(
        &pool,
        tenant_id,
        "department",
        None,
        true,
        size as i32,
        offset,
    )
    .await
    {
        Ok((rows, total)) => {
            let q = params.q.as_deref().unwrap_or("").to_lowercase();
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .filter(|(_, data)| {
                    if q.is_empty() {
                        return true;
                    }
                    serde_json::to_string(data)
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
                })
                .map(|(id, data)| json!({"id": id, "data": data}))
                .collect();
            (
                StatusCode::OK,
                Json(json!({"records": records, "total": total, "page": page, "page_size": size})),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("list departments failed: {e}")})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateOrgUnitInput {
    pub name: String,
    #[serde(default)]
    pub department_code: Option<String>,
    #[serde(default)]
    pub parent_department_id: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// POST /api/hr/org-units — create a department.
pub async fn create_org_unit(
    State(state): State<HrState>,
    Json(input): Json<CreateOrgUnitInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if input.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "name is required"})),
        )
            .into_response();
    }
    let Some(tenant_id) = seeded_tenant(&pool, "department").await else {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "department object not seeded"})),
        )
            .into_response();
    };
    let mut data = serde_json::Map::new();
    data.insert("name".into(), json!(input.name.trim()));
    if let Some(v) = input.department_code {
        data.insert("department_code".into(), json!(v));
    }
    if let Some(v) = input.parent_department_id {
        data.insert("parent_department_id".into(), json!(v));
    }
    if let Some(v) = input.description {
        data.insert("description".into(), json!(v));
    }
    data.insert("is_active".into(), json!(true));
    match sankasi_core::object_engine::create_record(&pool, tenant_id, "department", &data, None)
        .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("create department failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Leave requests (absence store) + approvals
// ---------------------------------------------------------------------------

/// BL4781: in-process absence requests (created via the API or seeded).
#[derive(Debug, Clone, serde::Serialize)]
pub struct LeaveRequest {
    pub id: Uuid,
    pub employee_number: String,
    pub absence_type: String,
    pub start_date: String,
    pub end_date: String,
    pub reason: Option<String>,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

fn validate_absence_period(start: &str, end: &str) -> Result<(), String> {
    if end < start {
        return Err("end_date must be on or after start_date".into());
    }
    Ok(())
}

/// GET /api/hr/leave-requests — list leave requests with search and paging.
pub async fn list_leave_requests(
    State(state): State<HrState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let q = params.q.as_deref().unwrap_or("").to_lowercase();
    let (page, size) = page_bounds(&params);
    let all: Vec<LeaveRequest> = state
        .absences
        .lock()
        .unwrap()
        .iter()
        .filter(|r| {
            q.is_empty()
                || r.employee_number.to_lowercase().contains(&q)
                || r.absence_type.to_lowercase().contains(&q)
                || r.status.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();
    let total = all.len() as i64;
    let records: Vec<&LeaveRequest> = all
        .iter()
        .skip(((page - 1) * size) as usize)
        .take(size as usize)
        .collect();
    (
        StatusCode::OK,
        Json(json!({"records": records, "total": total, "page": page, "page_size": size})),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct CreateLeaveInput {
    pub employee_number: String,
    pub absence_type: String,
    pub start_date: String,
    pub end_date: String,
    #[serde(default)]
    pub reason: Option<String>,
}

/// POST /api/hr/leave-requests — file a leave request (starts as pending).
pub async fn create_leave_request(
    State(state): State<HrState>,
    Json(input): Json<CreateLeaveInput>,
) -> axum::response::Response {
    if input.employee_number.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "employee_number is required"})),
        )
            .into_response();
    }
    if input.absence_type.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "absence_type is required"})),
        )
            .into_response();
    }
    if let Err(msg) = validate_absence_period(&input.start_date, &input.end_date) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": msg}))).into_response();
    }
    let req = LeaveRequest {
        id: Uuid::new_v4(),
        employee_number: input.employee_number.trim().to_string(),
        absence_type: input.absence_type.trim().to_string(),
        start_date: input.start_date,
        end_date: input.end_date,
        reason: input.reason,
        status: "pending".into(),
        created_at: Utc::now(),
    };
    let id = req.id;
    state.absences.lock().unwrap().push(req);
    (
        StatusCode::CREATED,
        Json(json!({"id": id, "status": "pending"})),
    )
        .into_response()
}

/// POST /api/hr/leave-requests/:id/approve — approve or reject a pending request.
pub async fn decide_leave_request(
    State(state): State<HrState>,
    Path(request_id): Path<Uuid>,
    Json(input): Json<DecideLeaveInput>,
) -> axum::response::Response {
    let decision = input.decision.to_lowercase();
    if decision != "approved" && decision != "rejected" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "decision must be approved or rejected"})),
        )
            .into_response();
    }
    let mut absences = state.absences.lock().unwrap();
    let Some(req) = absences.iter_mut().find(|r| r.id == request_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "leave request not found"})),
        )
            .into_response();
    };
    if req.status != "pending" {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": format!("request already {}", req.status)})),
        )
            .into_response();
    }
    req.status = decision;
    (
        StatusCode::OK,
        Json(json!({"id": request_id, "status": req.status})),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct DecideLeaveInput {
    pub decision: String,
}

// ---------------------------------------------------------------------------
// Payroll runs + payslips (through the shipped sankasi-payroll-in engine)
// ---------------------------------------------------------------------------

/// GET /api/hr/payroll/runs — list payroll runs, newest first.
pub async fn list_payroll_runs(State(state): State<HrState>) -> axum::response::Response {
    let runs = state.runs.lock().unwrap();
    let records: Vec<&PayrollRun> = runs.iter().rev().collect();
    (
        StatusCode::OK,
        Json(json!({"records": records, "total": records.len()})),
    )
        .into_response()
}

/// GET /api/hr/payroll/runs/:id — one run with its payslips.
pub async fn get_payroll_run(
    State(state): State<HrState>,
    Path(run_id): Path<Uuid>,
) -> axum::response::Response {
    let runs = state.runs.lock().unwrap();
    match runs.iter().find(|r| r.id == run_id) {
        Some(run) => (StatusCode::OK, Json(json!(run))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "payroll run not found"})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreatePayrollRunInput {
    /// Period month, e.g. "2026-11".
    pub period_month: String,
    /// Employee salary inputs: basic / HRA / DA / other allowances per employee.
    pub employees: Vec<PayrollEmployeeInput>,
    /// TDS regime: "new" (default) or "old".
    #[serde(default)]
    pub tds_regime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PayrollEmployeeInput {
    pub employee_number: String,
    #[serde(default)]
    pub employee_name: Option<String>,
    pub basic: Decimal,
    #[serde(default)]
    pub hra: Option<Decimal>,
    #[serde(default)]
    pub da: Option<Decimal>,
    #[serde(default)]
    pub other_allowances: Option<Decimal>,
    /// State code for professional tax, e.g. "KA".
    #[serde(default)]
    pub state_code: Option<String>,
}

fn pay_input_err(msg: &str) -> axum::response::Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error": msg}))).into_response()
}

/// POST /api/hr/payroll/runs — compute a payroll run.
pub async fn create_payroll_run(
    State(state): State<HrState>,
    Json(input): Json<CreatePayrollRunInput>,
) -> axum::response::Response {
    if input.period_month.trim().is_empty() {
        return pay_input_err("period_month is required");
    }
    if input.employees.is_empty() {
        return pay_input_err("employees must not be empty");
    }
    let regime = match input.tds_regime.as_deref() {
        None | Some("new") => sankasi_payroll_in::TdsRegime::New,
        Some("old") => sankasi_payroll_in::TdsRegime::Old,
        Some(other) => return pay_input_err(&format!("unknown tds_regime: {other}")),
    };
    let mut payslips = Vec::new();
    for emp in &input.employees {
        if emp.employee_number.trim().is_empty() {
            return pay_input_err("every employee needs an employee_number");
        }
        if emp.basic <= Decimal::ZERO {
            return pay_input_err(&format!(
                "employee {}: basic must be positive",
                emp.employee_number
            ));
        }
        let state_code = emp.state_code.clone().unwrap_or_else(|| "KA".into());
        let months_elapsed = input
            .period_month
            .split('-')
            .nth(1)
            .and_then(|m| m.parse::<i32>().ok())
            .unwrap_or(12);
        let computed = sankasi_payroll_in::compute_pay(
            emp.basic,
            emp.hra.unwrap_or(Decimal::ZERO),
            emp.da.unwrap_or(Decimal::ZERO),
            emp.other_allowances.unwrap_or(Decimal::ZERO),
            &state_code,
            regime,
            months_elapsed.saturating_sub(1),
            emp.basic * Decimal::from(months_elapsed.saturating_sub(1)),
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
        );
        let name = emp
            .employee_name
            .clone()
            .unwrap_or_else(|| emp.employee_number.clone());
        payslips.push(PaySlip {
            id: Uuid::new_v4(),
            run_id: Uuid::nil(), // set below once the run id exists
            employee_number: emp.employee_number.trim().to_string(),
            employee_name: name,
            month: input.period_month.trim().to_string(),
            gross_pay: computed.gross_pay,
            total_deductions: computed.total_deductions,
            net_pay: computed.net_pay,
            lines: json!(computed.lines),
        });
    }
    let run = PayrollRun {
        id: Uuid::new_v4(),
        period_month: input.period_month.trim().to_string(),
        status: "computed".into(),
        employee_count: payslips.len(),
        total_net: payslips.iter().map(|p| p.net_pay).sum(),
        payslips: payslips
            .into_iter()
            .map(|mut p| {
                p.run_id = Uuid::nil();
                p
            })
            .collect(),
        created_at: Utc::now(),
    };
    let run_id = run.id;
    let mut run = run;
    for slip in &mut run.payslips {
        slip.run_id = run_id;
    }
    state.runs.lock().unwrap().push(run);
    (
        StatusCode::CREATED,
        Json(json!({"id": run_id, "status": "computed"})),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4781 HR router, merged into the shipped server under /api.
pub fn router(state: HrState) -> Router {
    Router::new()
        .route(
            "/api/hr/employees",
            get(list_employees).post(create_employee),
        )
        .route(
            "/api/hr/employees/:id",
            get(get_employee).patch(update_employee),
        )
        .route(
            "/api/hr/org-units",
            get(list_org_units).post(create_org_unit),
        )
        .route(
            "/api/hr/leave-requests",
            get(list_leave_requests).post(create_leave_request),
        )
        .route(
            "/api/hr/leave-requests/:id/approve",
            post(decide_leave_request),
        )
        .route(
            "/api/hr/payroll/runs",
            get(list_payroll_runs).post(create_payroll_run),
        )
        .route("/api/hr/payroll/runs/:id", get(get_payroll_run))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4781_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_state() -> HrState {
        HrState::new(None)
    }

    #[tokio::test]
    async fn bl4781_leave_request_flow_approve_and_reject() {
        let state = test_state();
        let app = router(state.clone());
        // Create
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/leave-requests")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "employee_number": "E-001",
                            "absence_type": "annual",
                            "start_date": "2026-12-10",
                            "end_date": "2026-12-12",
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let id = v["id"].as_str().unwrap().to_string();

        // List shows pending
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/hr/leave-requests")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["total"], 1);
        assert_eq!(v["records"][0]["status"], "pending");

        // Approve
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/hr/leave-requests/{id}/approve"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"decision": "approved"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Re-decision conflicts
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/hr/leave-requests/{id}/approve"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"decision": "rejected"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        // Unknown decision rejected
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/leave-requests/00000000-0000-0000-0000-000000000000/approve")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"decision": "maybe"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bl4781_leave_period_validation() {
        let state = test_state();
        let app = router(state);
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/leave-requests")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "employee_number": "E-002",
                            "absence_type": "sick",
                            "start_date": "2026-12-12",
                            "end_date": "2026-12-10",
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bl4781_payroll_run_computes_payslips_through_engine() {
        let state = test_state();
        let app = router(state.clone());
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/payroll/runs")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "period_month": "2026-11",
                            "employees": [
                                {
                                    "employee_number": "E-001",
                                    "employee_name": "Asha Nair",
                                    "basic": 40000,
                                    "hra": 15000,
                                    "state_code": "KA"
                                }
                            ]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let run_id = v["id"].as_str().unwrap().to_string();

        // Detail has the payslip with engine-computed lines.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/hr/payroll/runs/{run_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["employee_count"], 1);
        let slip = &v["payslips"][0];
        assert_eq!(slip["employee_number"], "E-001");
        let net = slip["net_pay"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or_else(|| slip["net_pay"].as_f64())
            .unwrap();
        assert!(net > 0.0);
        assert!(
            slip["lines"].as_array().unwrap().len() >= 2,
            "BASIC + PF lines"
        );
        assert_eq!(slip["run_id"], v["id"], "payslip links back to the run");

        // List shows the run.
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/hr/payroll/runs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["total"], 1);
    }

    #[tokio::test]
    async fn bl4781_payroll_run_validation() {
        let state = test_state();
        let app = router(state);
        // Empty employees rejected.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/payroll/runs")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"period_month": "2026-11", "employees": []}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Non-positive basic rejected.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/payroll/runs")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "period_month": "2026-11",
                            "employees": [{"employee_number": "E-001", "basic": 0}]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Unknown regime rejected.
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/hr/payroll/runs")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "period_month": "2026-11",
                            "tds_regime": "weekly",
                            "employees": [{"employee_number": "E-001", "basic": 100}]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bl4781_db_backed_endpoints_report_503_without_db() {
        let app = router(test_state());
        for uri in ["/api/hr/employees", "/api/hr/org-units"] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }
}
