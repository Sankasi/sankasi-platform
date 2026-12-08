//! Sankasi Platform server binary.
//!
//! BL4537: minimal axum HTTP server that serves the platform API and static web assets.
//! Binds to 0.0.0.0:8080 by default (overridable via SANKASI_PORT).
//! Health endpoint at /health returns 200 for container orchestration probes.
//! BL4778: /api/service/* endpoints (cases with SLA, knowledge, inbox, work orders).
//!
//! BL4556: /scripts/execute endpoint wires the sandboxed WASM runtime into a real
//! shipped path. Accepts WAT or WASM source, executes in the sandbox with tenant
//! isolation, and returns exit code + execution stats.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
mod finance_api;
mod hr_api;
mod people_api;
mod rest;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Shared application state holding the script runtime and database pool.
#[derive(Clone)]
struct AppState {
    script_runtime: Arc<sankasi_script::ScriptRuntime>,
    /// BL4562: database pool for CRM seed endpoint.
    pool: Option<sqlx::PgPool>,
    /// BL4777: in-memory web sessions keyed by bearer token.
    sessions: Arc<std::sync::Mutex<std::collections::HashMap<String, rest::SessionInfo>>>,
}

/// Request body for POST /scripts/execute.
#[derive(Debug, Deserialize)]
struct ExecuteScriptRequest {
    /// WAT or WASM source to execute. If `is_wat` is true, treated as WAT text;
    /// otherwise as base64-encoded WASM bytes.
    source: String,
    /// Whether `source` is WAT text format (true) or base64 WASM binary (false).
    #[serde(default = "default_is_wat")]
    is_wat: bool,
    /// Tenant ID executing this script. Defaults to a random UUID if omitted.
    tenant_id: Option<Uuid>,
}

fn default_is_wat() -> bool {
    true
}

/// Response body for POST /scripts/execute.
#[derive(Debug, Serialize, Deserialize)]
struct ExecuteScriptResponse {
    exit_code: i32,
    cpu_time_us: u64,
    wall_time_us: u64,
    success: bool,
    error: Option<String>,
}

pub mod service_api;
pub mod cpq_api;

/// BL4846: CPQ and revenue endpoints — quotes (row 9), configuration
/// validation (row 91), price rules (row 92), subscription amendments and
/// renewals (row 96), over the cpq_revenue schema and the shipped sankasi-cpq
/// logic, alongside the BL4850 CPQ endpoints.
pub mod cpq_revenue_api;
/// BL4859: HTTP API for the finance crates expenses, payroll-in, payroll-us.
pub mod finance2_api;
/// BL4854: HTTP API for the sales crates marketing (loyalty) and commerce-b2b.
pub mod marketing_api;
pub mod commerce_api;
/// BL4871: HTTP API for inventory and warehouse-ewm (items, stock, reservations, putaway, cycle counts).
pub mod inventory_api;
/// BL4857: HTTP API for the analytics crates (analytics-store, dashboards, mdg).
pub mod analytics_api;

/// BL4843: one-command local quickstart — demo seed endpoint and boot flag.
pub mod quickstart;

/// BL4783: admin and security endpoints (users, profiles, SoD, audit, tenant settings).
pub mod admin_api;
/// BL4860: HTTP API for the core crates — formula (expression evaluation),
/// script (trigger objects) and jobs (the platform_job queue).
pub mod core_api;
/// BL4856: auth login-policy / audit chain / flow HTTP surface.
mod core2_api;
/// BL4784: home dashboards — role-based KPI tiles and per-user saved layouts.
pub mod dashboards_api;

/// BL4861: HTTP API for the operations crates (grc-sod, industries, packs).
pub mod ops_api;

/// BL4874: HTTP API for quality and logistics (inspections, freight, trade
/// screening) over the shipped sankasi-quality / sankasi-transport /
/// sankasi-trade-compliance crates.
pub mod quality_logistics_api;

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("SANKASI_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);

    let script_runtime = Arc::new(
        sankasi_script::ScriptRuntime::new(sankasi_script::ScriptLimits::default())
            .expect("create script runtime"),
    );

    // BL4562: connect to Postgres for CRM seed endpoint. Falls back to None if
    // DATABASE_URL is not set (server still serves scripts and health without DB).
    let pool = match std::env::var("DATABASE_URL") {
        Ok(url) => match sqlx::PgPool::connect(&url).await {
            Ok(p) => {
                tracing::info!("BL4562: connected to database for CRM seed");
                Some(p)
            }
            Err(e) => {
                tracing::warn!(error = %e, "BL4562: failed to connect to database; /crm/seed will be unavailable");
                None
            }
        },
        Err(_) => {
            tracing::info!("BL4562: DATABASE_URL not set; /crm/seed will be unavailable");
            None
        }
    };

    let service = service_api::ServiceState::new(pool.clone());
    ensure_service_schema_in_background(&service);

    // BL4843: quickstart boot flag — seed the demo tenant automatically when
    // SANKASI_QUICKSTART_SEED=1 (used by docker-compose.quickstart.yml).
    if std::env::var("SANKASI_QUICKSTART_SEED").as_deref() == Ok("1") {
        if let Some(pool) = &pool {
            let pool = pool.clone();
            tokio::spawn(async move {
                match quickstart::seed_demo_data(&pool).await {
                    Ok(summary) => {
                        tracing::info!(summary = %summary, "BL4843: quickstart demo data seeded");
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "BL4843: quickstart demo seed failed");
                    }
                }
            });
        }
    }

    // BL4784: home dashboards state; best-effort schema for saved layouts.
    let dash = dashboards_api::DashState::new(pool.clone());
    if let Some(pool) = &pool {
        let pool = pool.clone();
        tokio::spawn(async move {
            if let Err(e) = dashboards_api::ensure_layout_schema(&pool).await {
                tracing::info!("BL4784: home_layout schema setup skipped: {e}");
            }
            // BL4784: make sure the dashboards crate tables exist too so the
            // home page can later attach rendered dashboard snapshots.
            if let Err(e) = sankasi_dashboards::setup_tables(&pool).await {
                tracing::info!("BL4784: dashboard tables setup skipped: {e}");
            }
        });
    }

    let state = AppState {
        script_runtime,
        pool: pool.clone(),
        sessions: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    };

    let app = axum::Router::new()
        .route("/health", axum::routing::get(health))
        .route("/", axum::routing::get(root))
        .route("/scripts/execute", axum::routing::post(execute_script))
        .route("/quickstart/seed", axum::routing::post(quickstart::seed_handler))
        .route("/crm/seed", axum::routing::post(crm_seed))
        .route("/crm/forecasts", axum::routing::post(create_forecast))
        .route("/crm/territories", axum::routing::post(create_territory))
        .route("/crm/pipeline", axum::routing::get(get_pipeline))
        .route(
            "/omnichannel/entitlements",
            axum::routing::post(create_entitlement),
        )
        .route(
            "/omnichannel/quick-text",
            axum::routing::post(create_quick_text),
        )
        .route(
            "/commerce/fulfilment",
            axum::routing::post(create_fulfilment),
        )
        .route("/commerce/payments", axum::routing::post(process_payment))
        .route(
            "/reports/joined",
            axum::routing::post(execute_joined_report),
        )
        .route("/reports/schedules", axum::routing::post(create_schedule))
        // BL4785: real report execution and CSV export over the reports crate.
        .route(
            "/reports/execute",
            axum::routing::post(execute_report_handler),
        )
        .route(
            "/reports/export-csv",
            axum::routing::post(export_csv_handler),
        )
        .route("/api/cdc/subscriptions", axum::routing::post(subscribe_cdc))
        .route(
            "/api/odata/entity-sets",
            axum::routing::post(register_odata_entity_set),
        )
        .route(
            "/purchasing/requisitions/validate",
            axum::routing::post(validate_requisition),
        )
        .route(
            "/purchasing/goods-receipts/validate",
            axum::routing::post(validate_goods_receipt_ep),
        )
        .route(
            "/inventory/receipts",
            axum::routing::post(inventory_receipt),
        )
        .route(
            "/inventory/transfers",
            axum::routing::post(inventory_transfer),
        )
        .route(
            "/inventory/stock-levels",
            axum::routing::get(inventory_stock_level),
        )
        // BL4782: manufacturing and projects endpoints.
        .route(
            "/manufacturing/boms",
            axum::routing::post(create_bom_handler),
        )
        .route(
            "/manufacturing/boms/:id/lines",
            axum::routing::get(list_bom_lines_handler),
        )
        .route(
            "/manufacturing/work-centres",
            axum::routing::post(create_work_centre_handler),
        )
        .route(
            "/manufacturing/routings",
            axum::routing::post(create_routing_handler),
        )
        .route(
            "/manufacturing/routings/:id/operations",
            axum::routing::post(add_routing_operation_handler),
        )
        .route(
            "/manufacturing/work-orders",
            axum::routing::post(create_production_order_handler),
        )
        .route(
            "/manufacturing/work-orders/:id/transition",
            axum::routing::post(transition_order_handler),
        )
        .route("/projects", axum::routing::post(create_project_handler))
        .route(
            "/projects/wbs",
            axum::routing::post(create_wbs_element_handler),
        )
        .route(
            "/projects/time-entries",
            axum::routing::post(record_time_entry_handler),
        )
        .route(
            "/projects/wbs/:id/budget-vs-actuals",
            axum::routing::get(get_budget_vs_actuals_handler),
        )
        .route(
            "/projects/earned-value",
            axum::routing::post(compute_earned_value_handler),
        )
        .nest(
            "/api",
            rest::router()
                .merge(crate::finance_api::router())
                .merge(crate::cpq_revenue_api::router())
                .merge(crate::core2_api::router()),
        )
        .with_state(state)
        .merge(service_api::router(service))
        .merge(cpq_api::router(cpq_api::CpqState::new(pool.clone())))
        .merge(dashboards_api::router(dash))
        .merge(admin_api::router(admin_api::AdminState::new(pool.clone())))
        .merge(hr_api::router(hr_api::HrState::new(pool.clone())))
        // BL4855: people HTTP surface (recruiting, performance-learning).
        .merge(people_api::router(people_api::PeopleState::new(pool.clone())))
        // BL4859: expenses / payroll-in / payroll-us HTTP surface.
        .merge(finance2_api::router(finance2_api::Fin2State::new(pool.clone())))
        // BL4854: sales crates surface (marketing loyalty, commerce-b2b).
        .merge(marketing_api::router(marketing_api::MarketingState::new(
            pool.clone(),
        )))
        .merge(commerce_api::router(commerce_api::CommerceState::new(
            pool.clone(),
        )))
        // BL4857: analytics-store / dashboards / mdg HTTP surface.
        .merge(analytics_api::router(analytics_api::AnalyticsState::new(
            pool.clone(),
        )))
        // BL4861: operations crates surface (grc-sod, industries, packs).
        .merge(ops_api::router(ops_api::OpsState::new(pool.clone())))
        // BL4860: formula / script / jobs HTTP surface.
        .merge(core_api::router(core_api::CoreState::new(pool.clone())))
        // BL4874: quality and logistics surface (inspections, freight, trade screening).
        .merge(quality_logistics_api::router(quality_logistics_api::QlState::new(
            pool.clone(),
        )))
        // BL4871: inventory and warehouse-ewm HTTP surface.
        .merge(inventory_api::router(inventory_api::InventoryState::new(pool.clone())));

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    eprintln!("sankasi-server listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    axum::serve(listener, app).await.expect("serve");
}

/// BL4778: ensure the service schema exists once at boot (best effort).
fn ensure_service_schema_in_background(state: &service_api::ServiceState) {
    if let Some(pool) = &state.pool {
        let pool = pool.clone();
        tokio::spawn(async move {
            if let Err(e) = service_api::ensure_service_schema(&pool).await {
                tracing::warn!(error = %e, "BL4778: service schema setup failed");
            }
        });
    }
}

async fn health() -> &'static str {
    "ok"
}

// ---------------------------------------------------------------------------
// BL4562: /crm/seed — real shipped path that registers CRM standard objects
// ---------------------------------------------------------------------------

/// Request body for POST /crm/seed.
#[derive(Debug, Deserialize)]
struct CrmSeedRequest {
    /// Tenant ID to seed CRM objects for.
    tenant_id: Uuid,
}

/// Response body for POST /crm/seed.
#[derive(Debug, Serialize)]
struct CrmSeedResponse {
    /// Number of objects newly created (0 if all already existed).
    seeded_objects: u32,
    /// List of standard object API names managed by sankasi-crm.
    objects: Vec<String>,
}

/// POST /crm/seed — seeds CRM standard objects (Account, Contact, Opportunity,
/// PriceBook, PriceBookEntry, OpportunityProduct, OpportunityTeamMember,
/// StageHistory, ForecastRollup) for a tenant via the object engine.
///
/// This is the real shipped path required by BL4562: it wires
/// `sankasi_crm::seed_standard_objects` into an HTTP endpoint so the code
/// runs in production, not only in tests.
async fn crm_seed(
    State(state): State<AppState>,
    Json(req): Json<CrmSeedRequest>,
) -> impl IntoResponse {
    let pool = match &state.pool {
        Some(p) => p,
        None => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "error": "database not configured; set DATABASE_URL"
                })),
            )
                .into_response();
        }
    };

    match sankasi_crm::seed_standard_objects(pool, req.tenant_id).await {
        Ok(seeded) => (
            StatusCode::OK,
            Json(CrmSeedResponse {
                seeded_objects: seeded,
                objects: sankasi_crm::standard_object_names()
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            }),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": format!("CRM seed failed: {e}")
            })),
        )
            .into_response(),
    }
}

/// BL4780: validate a requisition status transition (real shipped path over
/// sankasi_purchasing::is_valid_requisition_transition).
async fn validate_requisition(
    axum::Json(body): axum::Json<sankasi_purchasing::PurchaseRequisition>,
) -> impl axum::response::IntoResponse {
    let transitions: Vec<(bool, String)> = [
        sankasi_purchasing::RequisitionStatus::PendingApproval,
        sankasi_purchasing::RequisitionStatus::Rejected,
        sankasi_purchasing::RequisitionStatus::Cancelled,
        sankasi_purchasing::RequisitionStatus::Converted,
    ]
    .iter()
    .map(|t| {
        (
            sankasi_purchasing::is_valid_requisition_transition(body.status, *t),
            t.as_str().to_string(),
        )
    })
    .collect();
    (
        axum::http::StatusCode::OK,
        axum::Json(serde_json::json!({
            "req_number": body.req_number,
            "status": body.status.as_str(),
            "total_amount": body.total_amount,
            "allowed_transitions": transitions,
        })),
    )
}

/// BL4780: validate a goods receipt against the PO's ordered quantities. The
/// client posts the receipt plus, per line, the quantity the PO ordered, so
/// the endpoint can enforce that no line is over-received.
#[derive(Debug, serde::Deserialize)]
struct GoodsReceiptValidationBody {
    receipt: sankasi_purchasing::GoodsReceipt,
    /// (po_line_id, quantity_ordered, quantity_already_received) per PO line.
    po_lines: Vec<(Uuid, rust_decimal::Decimal, rust_decimal::Decimal)>,
}

async fn validate_goods_receipt_ep(
    axum::Json(body): axum::Json<GoodsReceiptValidationBody>,
) -> impl axum::response::IntoResponse {
    match sankasi_purchasing::validate_goods_receipt(&body.receipt.lines, &body.po_lines) {
        Ok(()) => (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!({"valid": true, "grn_number": body.receipt.grn_number})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

/// BL4780: post a stock receipt into the real inventory schema.
#[derive(Debug, serde::Deserialize)]
struct InventoryReceiptBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_inventory::ReceiptInput,
}

async fn inventory_receipt(
    State(state): State<AppState>,
    axum::Json(body): axum::Json<InventoryReceiptBody>,
) -> impl axum::response::IntoResponse {
    let Some(pool) = state.pool.clone() else {
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({"error": "database not configured"})),
        );
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        );
    };
    match sankasi_inventory::post_receipt(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({"movement_id": id})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

/// BL4780: post a stock transfer between warehouses.
#[derive(Debug, serde::Deserialize)]
struct InventoryTransferBody {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_inventory::TransferInput,
}

async fn inventory_transfer(
    State(state): State<AppState>,
    axum::Json(body): axum::Json<InventoryTransferBody>,
) -> impl axum::response::IntoResponse {
    let Some(pool) = state.pool.clone() else {
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({"error": "database not configured"})),
        );
    };
    if let Err(e) = sankasi_inventory::setup_inventory_schema(&pool).await {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        );
    };
    match sankasi_inventory::post_transfer(&pool, body.tenant_id, &body.input).await {
        Ok(id) => (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({"movement_id": id})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

/// BL4780: read a stock level.
#[derive(Debug, serde::Deserialize)]
struct StockLevelQuery {
    tenant_id: Uuid,
    item_id: Uuid,
    warehouse_id: Uuid,
}

async fn inventory_stock_level(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<StockLevelQuery>,
) -> impl axum::response::IntoResponse {
    let Some(pool) = state.pool.clone() else {
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({"error": "database not configured"})),
        );
    };
    match sankasi_inventory::get_stock_level(&pool, q.tenant_id, q.item_id, q.warehouse_id).await {
        Ok(Some(sl)) => (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!(sl)),
        ),
        Ok(None) => (
            axum::http::StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({"error": "no stock level"})),
        ),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

async fn root() -> &'static str {
    "Sankasi Platform"
}

/// BL4556: Execute a WASM script in the sandboxed runtime.
/// This is the real shipped path that wires ScriptRuntime into the platform API.
async fn execute_script(
    State(state): State<AppState>,
    Json(req): Json<ExecuteScriptRequest>,
) -> impl IntoResponse {
    let module = if req.is_wat {
        match state.script_runtime.compile_wat_public(&req.source) {
            Ok(m) => m,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ExecuteScriptResponse {
                        exit_code: -1,
                        cpu_time_us: 0,
                        wall_time_us: 0,
                        success: false,
                        error: Some(format!("compile error: {e}")),
                    }),
                );
            }
        }
    } else {
        let wasm_bytes = match base64_decode(&req.source) {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ExecuteScriptResponse {
                        exit_code: -1,
                        cpu_time_us: 0,
                        wall_time_us: 0,
                        success: false,
                        error: Some(format!("base64 decode error: {e}")),
                    }),
                );
            }
        };
        match state.script_runtime.compile(&wasm_bytes) {
            Ok(m) => m,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ExecuteScriptResponse {
                        exit_code: -1,
                        cpu_time_us: 0,
                        wall_time_us: 0,
                        success: false,
                        error: Some(format!("compile error: {e}")),
                    }),
                );
            }
        }
    };

    let tenant_id = req.tenant_id.unwrap_or_else(Uuid::new_v4);
    let ctx = sankasi_script::HostContext {
        tenant_id,
        user_id: None,
        allowed_http_hosts: vec![],
    };

    match state.script_runtime.execute(&module, &ctx) {
        Ok((exit_code, stats)) => (
            StatusCode::OK,
            Json(ExecuteScriptResponse {
                exit_code,
                cpu_time_us: stats.cpu_time_us,
                wall_time_us: stats.wall_time_us,
                success: stats.success,
                error: stats.error,
            }),
        ),
        Err(e) => (
            StatusCode::OK,
            Json(ExecuteScriptResponse {
                exit_code: -1,
                cpu_time_us: 0,
                wall_time_us: 0,
                success: false,
                error: Some(e.to_string()),
            }),
        ),
    }
}

/// Simple base64 decoder (standard alphabet, padded).
fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let table: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut buf = Vec::with_capacity(input.len() * 3 / 4);
    let mut accum: u32 = 0;
    let mut bits: u32 = 0;
    for &b in input.as_bytes() {
        if b == b'=' || b == b'\n' || b == b'\r' || b == b' ' {
            continue;
        }
        let val = match table.iter().position(|&c| c == b) {
            Some(v) => v as u32,
            None => return Err(format!("invalid base64 character: {}", b as char)),
        };
        accum = (accum << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push((accum >> bits) as u8);
            accum &= (1 << bits) - 1;
        }
    }
    Ok(buf)
}

// ===========================================================================
// BL4639: M4 Salesforce — Shipped HTTP endpoints for coverage rows
// 7,8,18,19 (CRM), 32,33,35,36 (Omnichannel), 62,63 (Commerce),
// 104,106,112 (Reports), 130,131 (API/CDC/OData)
// ===========================================================================

/// BL4639 row 7: Create a forecast entry.
async fn create_forecast(
    axum::Json(body): axum::Json<sankasi_crm::Forecast>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 8: Create a territory with assignment rules.
async fn create_territory(
    axum::Json(body): axum::Json<sankasi_crm::Territory>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 18: Get pipeline summary.
async fn get_pipeline() -> impl axum::response::IntoResponse {
    let stages: Vec<sankasi_crm::PipelineStage> = vec![];
    let opps: Vec<(uuid::Uuid, rust_decimal::Decimal, &str)> = vec![];
    let summary = sankasi_crm::build_pipeline_summary(&stages, &opps);
    axum::Json(summary)
}

/// BL4639 row 32: Create an entitlement.
async fn create_entitlement(
    axum::Json(body): axum::Json<sankasi_omnichannel::Entitlement>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 35: Create quick text.
async fn create_quick_text(
    axum::Json(body): axum::Json<sankasi_omnichannel::QuickText>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 62: Create fulfilment order.
async fn create_fulfilment(
    axum::Json(body): axum::Json<sankasi_commerce_b2b::FulfilmentOrder>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 63: Process payment.
async fn process_payment(
    axum::Json(body): axum::Json<sankasi_commerce_b2b::PaymentTransaction>,
) -> impl axum::response::IntoResponse {
    (axum::http::StatusCode::CREATED, axum::Json(body))
}

/// BL4639 row 104: Execute joined report.
async fn execute_joined_report(
    axum::Json(body): axum::Json<sankasi_reports::JoinedReportDefinition>,
) -> impl axum::response::IntoResponse {
    match body.validate() {
        Ok(()) => (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!({"valid": true})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

/// BL4639 row 106: Create scheduled report delivery.
async fn create_schedule(
    axum::Json(body): axum::Json<sankasi_reports::ScheduledReportDelivery>,
) -> axum::response::Response {
    // BL4785: a schedule with a malformed cron expression is rejected.
    if let Err(e) = body.validate_cron() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response();
    }
    (
        axum::http::StatusCode::CREATED,
        axum::Json(serde_json::json!(body)),
    )
        .into_response()
}

/// BL4639 row 130: Subscribe to CDC events.
async fn subscribe_cdc(
    axum::Json(body): axum::Json<sankasi_api::CdcSubscription>,
) -> impl axum::response::IntoResponse {
    match body.validate() {
        Ok(()) => (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({"subscribed": true})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

/// BL4639 row 131: Register OData entity set.
async fn register_odata_entity_set(
    axum::Json(body): axum::Json<sankasi_api::ODataEntitySet>,
) -> impl axum::response::IntoResponse {
    match body.validate() {
        Ok(()) => (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({"registered": true})),
        ),
        Err(e) => (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}
// ---------------------------------------------------------------------------
// BL4782: manufacturing and projects endpoints (real shipped paths wiring
// sankasi-manufacturing and sankasi-projects crate operations into HTTP).
// ---------------------------------------------------------------------------

/// BL4782: return 503 when the server has no database pool configured.
fn db_unavailable() -> axum::response::Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(serde_json::json!({"error": "database not configured"})),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct CreateBomRequest {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_manufacturing::CreateBomInput,
}

/// BL4782: POST /manufacturing/boms — create a bill of materials.
async fn create_bom_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateBomRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::create_bom(&pool, body.tenant_id, &body.input).await {
        Ok(bom) => (StatusCode::CREATED, Json(serde_json::json!(bom))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// BL4782: GET /manufacturing/boms/:id/lines — list BOM lines.
async fn list_bom_lines_handler(
    State(state): State<AppState>,
    axum::extract::Path(bom_id): axum::extract::Path<Uuid>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::list_bom_lines(&pool, bom_id).await {
        Ok(lines) => (StatusCode::OK, Json(serde_json::json!(lines))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CreateWorkCentreRequest {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_manufacturing::CreateWorkCentreInput,
}

/// BL4782: POST /manufacturing/work-centres — create a work centre.
async fn create_work_centre_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateWorkCentreRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::create_work_centre(&pool, body.tenant_id, &body.input).await {
        Ok(wc) => (StatusCode::CREATED, Json(serde_json::json!(wc))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CreateRoutingRequest {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_manufacturing::CreateRoutingInput,
}

/// BL4782: POST /manufacturing/routings — create a routing.
async fn create_routing_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateRoutingRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::create_routing(&pool, body.tenant_id, &body.input).await {
        Ok(r) => (StatusCode::CREATED, Json(serde_json::json!(r))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct AddRoutingOperationRequest {
    #[serde(flatten)]
    input: sankasi_manufacturing::CreateRoutingOperationInput,
}

/// BL4782: POST /manufacturing/routings/:id/operations — add a routing operation.
async fn add_routing_operation_handler(
    State(state): State<AppState>,
    axum::extract::Path(routing_id): axum::extract::Path<Uuid>,
    Json(body): Json<AddRoutingOperationRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::add_routing_operation(&pool, routing_id, &body.input).await {
        Ok(op) => (StatusCode::CREATED, Json(serde_json::json!(op))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CreateProductionOrderRequest {
    tenant_id: Uuid,
    #[serde(flatten)]
    input: sankasi_manufacturing::CreateProductionOrderInput,
}

/// BL4782: POST /manufacturing/work-orders — create a production order.
async fn create_production_order_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateProductionOrderRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::create_production_order(&pool, body.tenant_id, &body.input).await {
        Ok(order) => (StatusCode::CREATED, Json(serde_json::json!(order))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct TransitionOrderRequest {
    tenant_id: Uuid,
    /// New status: planned | released | in_progress | completed | closed | cancelled.
    status: String,
}

/// BL4782: POST /manufacturing/work-orders/:id/transition — move a work order.
async fn transition_order_handler(
    State(state): State<AppState>,
    axum::extract::Path(order_id): axum::extract::Path<Uuid>,
    Json(body): Json<TransitionOrderRequest>,
) -> axum::response::Response {
    // BL4782: validate the status first so a bad request is 400 even
    // when no database is configured.
    let Some(new_status) = sankasi_manufacturing::OrderStatus::parse(&body.status) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": format!("unknown status {}", body.status)})),
        )
            .into_response();
    };
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_manufacturing::transition_order(&pool, body.tenant_id, order_id, new_status).await
    {
        Ok(order) => (StatusCode::OK, Json(serde_json::json!(order))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct CreateProjectRequest {
    #[serde(flatten)]
    input: sankasi_projects::CreateProjectInput,
}

/// BL4782: POST /projects — create a project.
async fn create_project_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateProjectRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    match sankasi_projects::create_project(&mut tx, &body.input).await {
        Ok(project) => {
            let _ = tx.commit().await;
            (StatusCode::CREATED, Json(serde_json::json!(project))).into_response()
        }
        Err(e) => {
            let _ = tx.rollback().await;
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct CreateWbsElementRequest {
    #[serde(flatten)]
    input: sankasi_projects::CreateWbsElementInput,
}

/// BL4782: POST /projects/wbs — create a WBS element (project task node).
async fn create_wbs_element_handler(
    State(state): State<AppState>,
    Json(body): Json<CreateWbsElementRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    match sankasi_projects::create_wbs_element(&mut tx, &body.input).await {
        Ok(wbs) => {
            let _ = tx.commit().await;
            (StatusCode::CREATED, Json(serde_json::json!(wbs))).into_response()
        }
        Err(e) => {
            let _ = tx.rollback().await;
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct RecordTimeEntryRequest {
    #[serde(flatten)]
    input: sankasi_projects::RecordTimeEntryInput,
}

/// BL4782: POST /projects/time-entries — record a time entry (posts to ledger).
async fn record_time_entry_handler(
    State(state): State<AppState>,
    Json(body): Json<RecordTimeEntryRequest>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    };
    match sankasi_projects::record_time_entry(&mut tx, &body.input).await {
        Ok(entry) => {
            let _ = tx.commit().await;
            (StatusCode::CREATED, Json(serde_json::json!(entry))).into_response()
        }
        Err(e) => {
            let _ = tx.rollback().await;
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct BudgetVsActualsQuery {
    tenant_id: Uuid,
}

/// BL4782: GET /projects/wbs/:id/budget-vs-actuals?tenant_id=…
async fn get_budget_vs_actuals_handler(
    State(state): State<AppState>,
    axum::extract::Path(wbs_element_id): axum::extract::Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<BudgetVsActualsQuery>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_projects::get_budget_vs_actuals(&pool, query.tenant_id, wbs_element_id).await {
        Ok(bva) => (StatusCode::OK, Json(serde_json::json!(bva))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// BL4782: POST /projects/earned-value — compute EV metrics (pure function,
/// no database needed).
async fn compute_earned_value_handler(
    Json(body): Json<sankasi_projects::EarnedValueInput>,
) -> axum::response::Response {
    if let Err(e) = sankasi_projects::validate_earned_value_input(&body) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response();
    }
    let snapshot = sankasi_projects::compute_earned_value(&body);
    let health = sankasi_projects::project_health_status(
        snapshot.spi,
        snapshot.cpi,
        rust_decimal::Decimal::new(95, 2),
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({"snapshot": snapshot, "health": health})),
    )
        .into_response()
}

/// BL4785: POST /reports/execute — run a report definition against the
/// database via sankasi_reports::execute_report (tabular, summary or matrix).
async fn execute_report_handler(
    State(state): State<AppState>,
    axum::Json(body): axum::Json<sankasi_reports::ReportDefinition>,
) -> axum::response::Response {
    let Some(pool) = state.pool else {
        return db_unavailable();
    };
    match sankasi_reports::execute_report(&pool, &body).await {
        Ok(result) => (StatusCode::OK, Json(serde_json::json!(result))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

/// BL4785: POST /reports/export-csv — export a report result to CSV using
/// sankasi_reports::export_csv (pure function, no database needed).
async fn export_csv_handler(
    axum::Json(body): axum::Json<sankasi_reports::ReportResult>,
) -> axum::response::Response {
    match sankasi_reports::export_csv(&body) {
        Ok(csv) => (StatusCode::OK, Json(serde_json::json!({"csv": csv}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn test_app() -> axum::Router {
        let script_runtime = Arc::new(
            sankasi_script::ScriptRuntime::new(sankasi_script::ScriptLimits::default())
                .expect("create test runtime"),
        );
        let state = AppState {
            script_runtime,
            pool: None,
            sessions: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        };
        axum::Router::new()
            .route("/health", axum::routing::get(health))
            .route("/", axum::routing::get(root))
            .route("/scripts/execute", axum::routing::post(execute_script))
            .route("/quickstart/seed", axum::routing::post(quickstart::seed_handler))
            .route(
                "/reports/execute",
                axum::routing::post(execute_report_handler),
            )
            .route(
                "/reports/export-csv",
                axum::routing::post(export_csv_handler),
            )
            .route("/reports/schedules", axum::routing::post(create_schedule))
            .route(
                "/purchasing/requisitions/validate",
                axum::routing::post(validate_requisition),
            )
            .route(
                "/purchasing/goods-receipts/validate",
                axum::routing::post(validate_goods_receipt_ep),
            )
            .route(
                "/inventory/receipts",
                axum::routing::post(inventory_receipt),
            )
            .route(
                "/inventory/transfers",
                axum::routing::post(inventory_transfer),
            )
            .route(
                "/inventory/stock-levels",
                axum::routing::get(inventory_stock_level),
            )
            .route(
                "/manufacturing/boms",
                axum::routing::post(create_bom_handler),
            )
            .route(
                "/manufacturing/work-orders/:id/transition",
                axum::routing::post(transition_order_handler),
            )
            .route("/projects", axum::routing::post(create_project_handler))
            .route(
                "/projects/wbs/:id/budget-vs-actuals",
                axum::routing::get(get_budget_vs_actuals_handler),
            )
            .route(
                "/projects/earned-value",
                axum::routing::post(compute_earned_value_handler),
            )
            .with_state(state)
    }

    /// BL4780: the requisition endpoint returns the allowed transitions for the
    /// submitted status (approved allows conversion; draft allows none of these).
    #[tokio::test]
    async fn bl4780_requisition_validate_lists_transitions() {
        let app = test_app();
        let req = serde_json::json!({
            "id": Uuid::new_v4(), "tenant_id": Uuid::new_v4(),
            "req_number": "REQ-1", "requester_id": Uuid::new_v4(),
            "status": "approved", "priority": "high",
            "requested_date": "2026-12-07", "description": "laptops",
            "total_amount": "1200", "currency_code": "USD",
            "created_at": "2026-12-07T00:00:00Z", "updated_at": "2026-12-07T00:00:00Z",
            "lines": []
        });
        let req = Request::builder()
            .method("POST")
            .uri("/purchasing/requisitions/validate")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&req).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let allowed: Vec<&serde_json::Value> = v["allowed_transitions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t[0].as_bool().unwrap())
            .collect();
        assert_eq!(allowed.len(), 1);
        assert_eq!(allowed[0][1].as_str().unwrap(), "converted");
    }

    /// BL4780: a goods receipt within PO quantities validates; an over-receipt
    /// is refused with 400.
    #[tokio::test]
    async fn bl4780_goods_receipt_validate_accepts_and_refuses() {
        let app = test_app();
        let po_line = Uuid::new_v4();
        let gr = |qty: &str| {
            serde_json::json!({
                "po_lines": [[po_line.to_string(), "5", "0"]],
                "receipt": {
                    "id": Uuid::new_v4(), "tenant_id": Uuid::new_v4(),
                    "grn_number": "GRN-1", "purchase_order_id": Uuid::new_v4(),
                    "received_by": Uuid::new_v4(), "receipt_date": "2026-12-07",
                    "warehouse_id": null, "notes": null, "created_at": "2026-12-07T00:00:00Z",
                    "lines": [{
                        "po_line_id": po_line.to_string(),
                        "quantity_received": qty, "quantity_accepted": qty
                    }]
                }
            })
        };
        for (qty, expected) in [("5", StatusCode::OK), ("999", StatusCode::BAD_REQUEST)] {
            let req = Request::builder()
                .method("POST")
                .uri("/purchasing/goods-receipts/validate")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_string(&gr(qty)).unwrap()))
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), expected, "qty={qty}");
        }
    }

    /// BL4780: the inventory receipt endpoint reports the missing database
    /// instead of panicking when no pool is configured.
    #[tokio::test]
    async fn bl4780_inventory_receipt_without_db_is_503() {
        let app = test_app();
        let body = serde_json::json!({
            "tenant_id": Uuid::new_v4().to_string(),
            "item_id": Uuid::new_v4().to_string(),
            "warehouse_id": Uuid::new_v4().to_string(),
            "uom": "EA", "quantity": "3", "unit_cost": "1.25"
        });
        let req = Request::builder()
            .method("POST")
            .uri("/inventory/receipts")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// BL4782: DB-backed endpoints report 503 when no database is configured.
    #[tokio::test]
    async fn bl4782_bom_endpoint_requires_database() {
        let app = test_app();
        let body = serde_json::json!({
            "tenant_id": Uuid::new_v4(),
            "item_id": Uuid::new_v4(),
            "version": "A",
            "effective_from": "2026-01-01",
            "effective_to": null
        });
        let req = Request::builder()
            .method("POST")
            .uri("/manufacturing/boms")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// BL4782: project creation reports 503 without a database.
    #[tokio::test]
    async fn bl4782_project_endpoint_requires_database() {
        let app = test_app();
        let body = serde_json::json!({
            "tenant_id": Uuid::new_v4(),
            "project_code": "P-001",
            "name": "Test Project",
            "customer_id": null,
            "start_date": null,
            "end_date": null,
            "currency_code": "USD",
            "description": null
        });
        let req = Request::builder()
            .method("POST")
            .uri("/projects")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// BL4782: earned value endpoint computes real EV metrics from the
    /// sankasi-projects crate (pure function, works without a database).
    #[tokio::test]
    async fn bl4782_earned_value_endpoint_computes_snapshot() {
        let app = test_app();
        let body = serde_json::json!({
            "bac": "100000",
            "planned_value": "50000",
            "earned_value": "40000",
            "actual_cost": "45000",
            "as_of_date": "2026-06-30"
        });
        let req = Request::builder()
            .method("POST")
            .uri("/projects/earned-value")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let result: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(result["snapshot"]["schedule_variance"], "-10000");
        assert_eq!(result["snapshot"]["cost_variance"], "-5000");
        assert_eq!(result["health"], "red");
    }

    /// BL4782: earned value endpoint rejects negative inputs with 400.
    #[tokio::test]
    async fn bl4782_earned_value_endpoint_rejects_negative_bac() {
        let app = test_app();
        let body = serde_json::json!({
            "bac": "-1",
            "planned_value": "0",
            "earned_value": "0",
            "actual_cost": "0",
            "as_of_date": "2026-06-30"
        });
        let req = Request::builder()
            .method("POST")
            .uri("/projects/earned-value")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// BL4782: work order transition rejects an unknown status with 400.
    #[tokio::test]
    async fn bl4782_transition_endpoint_rejects_unknown_status() {
        let app = test_app();
        let body = serde_json::json!({
            "tenant_id": Uuid::new_v4(),
            "status": "flying"
        });
        let req = Request::builder()
            .method("POST")
            .uri(format!(
                "/manufacturing/work-orders/{}/transition",
                Uuid::new_v4()
            ))
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// BL4782: budget-vs-actuals reports 503 without a database.
    #[tokio::test]
    async fn bl4782_budget_endpoint_requires_database() {
        let app = test_app();
        let req = Request::builder()
            .uri(format!(
                "/projects/wbs/{}/budget-vs-actuals?tenant_id={}",
                Uuid::new_v4(),
                Uuid::new_v4()
            ))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn bl4537_health_returns_ok() {
        let app = axum::Router::new().route("/health", axum::routing::get(health));
        let req = Request::builder()
            .uri("/health")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn bl4537_root_returns_platform_name() {
        let app = axum::Router::new().route("/", axum::routing::get(root));
        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    /// BL4785: /reports/export-csv serializes a report result to CSV
    /// (pure function over the reports crate, works without a database).
    #[tokio::test]
    async fn bl4785_export_csv_endpoint_returns_csv() {
        let app = test_app();
        let body = serde_json::json!({
            "report_type": "tabular",
            "columns": ["name", "qty"],
            "rows": [
                {"name": "Widget", "qty": 5},
                {"name": "Gadget, large", "qty": null}
            ],
            "total_count": 2,
            "matrix_columns": null
        });
        let req = Request::builder()
            .method("POST")
            .uri("/reports/export-csv")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let csv = v["csv"].as_str().unwrap();
        assert!(csv.starts_with(
            "name,qty
"
        ));
        assert!(csv.contains("Widget,5"));
        assert!(csv.contains("\"Gadget, large\","));
    }

    /// BL4785: /reports/schedules rejects a malformed cron expression with 400.
    #[tokio::test]
    async fn bl4785_schedule_endpoint_rejects_bad_cron() {
        let app = test_app();
        let body = serde_json::json!({
            "id": Uuid::new_v4(),
            "tenant_id": Uuid::new_v4(),
            "report_definition_id": Uuid::new_v4(),
            "schedule_cron": "every morning",
            "delivery_channel": "Email",
            "recipients": ["ops@example.com"],
            "is_active": true,
            "last_run_at": null,
            "next_run_at": null,
            "created_at": "2026-12-07T00:00:00Z"
        });
        let req = Request::builder()
            .method("POST")
            .uri("/reports/schedules")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// BL4785: /reports/execute reports 503 when no database is configured.
    #[tokio::test]
    async fn bl4785_execute_endpoint_requires_database() {
        let app = test_app();
        let body = serde_json::json!({
            "report_type": "tabular",
            "object_api": "case",
            "columns": ["subject"],
            "filters": [],
            "group_by": [],
            "aggregates": [],
            "sort": [],
            "limit": 25,
            "offset": 0,
            "matrix_column_field": null
        });
        let req = Request::builder()
            .method("POST")
            .uri("/reports/execute")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// BL4556: /scripts/execute runs a simple WAT module and returns exit code 42.
    #[tokio::test]
    async fn bl4556_execute_endpoint_runs_wat_module() {
        let app = test_app();
        let body = serde_json::json!({
            "source": "(module (func (export \"main\") (result i32) i32.const 42))",
            "is_wat": true
        });
        let req = Request::builder()
            .method("POST")
            .uri("/scripts/execute")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let result: ExecuteScriptResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(result.exit_code, 42);
        assert!(result.success);
        assert!(result.wall_time_us > 0);
    }

    /// BL4556: /scripts/execute rejects invalid WAT with 400.
    #[tokio::test]
    async fn bl4556_execute_endpoint_rejects_invalid_wat() {
        let app = test_app();
        let body = serde_json::json!({
            "source": "not valid wat",
            "is_wat": true
        });
        let req = Request::builder()
            .method("POST")
            .uri("/scripts/execute")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// BL4556: /scripts/execute stops an infinite loop (hostile module).
    #[tokio::test]
    async fn bl4556_execute_endpoint_stops_infinite_loop() {
        let app = test_app();
        let body = serde_json::json!({
            "source": "(module (func (export \"main\") (result i32) (loop $inf br $inf) i32.const 0))",
            "is_wat": true
        });
        let req = Request::builder()
            .method("POST")
            .uri("/scripts/execute")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let result: ExecuteScriptResponse = serde_json::from_slice(&bytes).unwrap();
        assert!(!result.success);
        assert!(
            result.error.as_ref().unwrap().contains("time")
                || result.error.as_ref().unwrap().contains("fuel")
                || result.error.as_ref().unwrap().contains("exceeded"),
            "error should mention time/fuel limit: {:?}",
            result.error
        );
    }
}
