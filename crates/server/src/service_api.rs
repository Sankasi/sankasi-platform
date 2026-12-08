//! BL4778: Service pages backend — cases with SLA timers, knowledge articles,
//! omnichannel inbox and field-service work orders, wired as real axum endpoints
//! merged into the shipped server router. Cases ride the object engine (the
//! CRM `case` standard object); knowledge articles live in a dedicated table;
//! the omnichannel inbox reads `oc_work_items`; field-service work orders run
//! on an in-memory store (the field-service crate's own model).

use std::sync::RwLock;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// Shared state for the service endpoints: the database pool (optional so the
/// server still boots without DATABASE_URL) and the field-service store.
#[derive(Clone)]
pub struct ServiceState {
    pub pool: Option<PgPool>,
    pub store: std::sync::Arc<RwLock<sankasi_field_service::FieldServiceStore>>,
}

impl ServiceState {
    pub fn new(pool: Option<PgPool>) -> Self {
        Self {
            pool,
            store: std::sync::Arc::new(
                RwLock::new(sankasi_field_service::FieldServiceStore::new()),
            ),
        }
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

// ---------------------------------------------------------------------------
// Schema (knowledge articles)
// ---------------------------------------------------------------------------

/// Create the service tables that are not owned by another crate. Idempotent.
pub async fn ensure_service_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS kb_articles (
            id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id    UUID        NOT NULL,
            title        TEXT        NOT NULL,
            summary      TEXT,
            body         TEXT        NOT NULL,
            category     TEXT,
            status       TEXT        NOT NULL DEFAULT 'draft',
            is_published BOOLEAN     NOT NULL DEFAULT FALSE,
            created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_kb_articles_tenant ON kb_articles (tenant_id, is_published)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Shared query params / helpers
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

fn like_pattern(p: &ListParams) -> String {
    match &p.q {
        Some(q) if !q.trim().is_empty() => {
            format!("%{}%", q.trim().replace('%', "\\%").replace('_', "\\_"))
        }
        _ => "%".to_string(),
    }
}

/// SLA response window in hours by case priority (BL4778: SLA timers).
pub fn sla_hours_for_priority(priority: &str) -> i64 {
    match priority {
        "High" | "Urgent" => 4,
        "Medium" => 8,
        _ => 24,
    }
}

/// Minutes remaining until SLA breach (negative = breached).
pub fn sla_minutes_remaining(opened_at: DateTime<Utc>, priority: &str, now: DateTime<Utc>) -> i64 {
    let deadline = opened_at + chrono::Duration::hours(sla_hours_for_priority(priority));
    (deadline - now).num_minutes()
}

// ---------------------------------------------------------------------------
// Cases (object engine `case` object) with SLA timers
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct CaseRow {
    pub id: String,
    pub data: serde_json::Value,
    pub sla_minutes_remaining: Option<i64>,
    pub sla_breached: bool,
}

/// GET /api/service/cases — list cases via the object engine, newest first.
pub async fn list_cases(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    // Resolve the tenant from the seeded CRM objects (single-tenant dev server):
    // pick the tenant that owns the `case` object definition.
    let tenant: Option<(Uuid,)> = sqlx::query_as(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'case' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let Some((tenant_id,)) = tenant else {
        return (
            StatusCode::OK,
            Json(
                json!({"records": [], "total": 0, "page": 1, "page_size": 25,
                        "note": "case object not seeded; POST /crm/seed first"}),
            ),
        )
            .into_response();
    };
    let (page, size) = page_bounds(&params);
    let offset = (page - 1) * size;
    match sankasi_core::object_engine::list_records(
        &pool,
        tenant_id,
        "case",
        None,
        true,
        size as i32,
        offset,
    )
    .await
    {
        Ok((rows, total)) => {
            let now = Utc::now();
            let q = params.q.as_deref().unwrap_or("").to_lowercase();
            let records: Vec<CaseRow> = rows
                .into_iter()
                .filter(|(_, data)| {
                    if q.is_empty() {
                        return true;
                    }
                    serde_json::to_string(data)
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
                })
                .map(|(id, data)| {
                    let priority = data
                        .get("priority")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Medium")
                        .to_string();
                    let opened = data
                        .get("created_at")
                        .and_then(|v| v.as_str())
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or(now);
                    let remaining = sla_minutes_remaining(opened, &priority, now);
                    CaseRow {
                        id: id.to_string(),
                        sla_minutes_remaining: Some(remaining),
                        sla_breached: remaining < 0,
                        data: serde_json::Value::Object(data),
                    }
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({"records": records, "total": total, "page": page, "page_size": size})),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("list cases failed: {e}")})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateCaseInput {
    pub subject: String,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub origin: Option<String>,
}

/// POST /api/service/cases — create a case through the object engine.
pub async fn create_case(
    State(state): State<ServiceState>,
    Json(input): Json<CreateCaseInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if input.subject.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "subject is required"})),
        )
            .into_response();
    }
    let Some((tenant_id,)) = sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'case' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None) else {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "case object not seeded; POST /crm/seed first"})),
        )
            .into_response();
    };
    let mut data = serde_json::Map::new();
    data.insert("subject".into(), json!(input.subject.trim()));
    data.insert(
        "status".into(),
        json!(input.status.unwrap_or_else(|| "New".into())),
    );
    data.insert(
        "priority".into(),
        json!(input.priority.unwrap_or_else(|| "Medium".into())),
    );
    if let Some(origin) = input.origin {
        data.insert("origin".into(), json!(origin));
    }
    match sankasi_core::object_engine::create_record(&pool, tenant_id, "case", &data, None).await {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("create case failed: {e}")})),
        )
            .into_response(),
    }
}

/// GET /api/service/cases/:id — one case with its SLA timer.
pub async fn get_case(
    State(state): State<ServiceState>,
    Path(case_id): Path<Uuid>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some((tenant_id,)) = sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'case' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "case object not seeded"})),
        )
            .into_response();
    };
    match sankasi_core::object_engine::get_record(&pool, tenant_id, "case", case_id).await {
        Ok(data) => {
            let priority = data
                .get("priority")
                .and_then(|v| v.as_str())
                .unwrap_or("Medium")
                .to_string();
            let opened = data
                .get("created_at")
                .and_then(|v| v.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(Utc::now);
            let remaining = sla_minutes_remaining(opened, &priority, Utc::now());
            (
                StatusCode::OK,
                Json(json!({
                    "id": case_id,
                    "data": data,
                    "sla_minutes_remaining": remaining,
                    "sla_breached": remaining < 0,
                })),
            )
                .into_response()
        }
        Err(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "case not found"})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateCaseInput {
    pub status: Option<String>,
    pub priority: Option<String>,
    pub subject: Option<String>,
}

/// PATCH /api/service/cases/:id — edit case fields through the object engine.
pub async fn update_case(
    State(state): State<ServiceState>,
    Path(case_id): Path<Uuid>,
    Json(input): Json<UpdateCaseInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let Some((tenant_id,)) = sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'case' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "case object not seeded"})),
        )
            .into_response();
    };
    let mut data = serde_json::Map::new();
    if let Some(s) = &input.subject {
        if s.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "subject cannot be blank"})),
            )
                .into_response();
        }
        data.insert("subject".into(), json!(s.trim()));
    }
    if let Some(s) = &input.status {
        data.insert("status".into(), json!(s));
    }
    if let Some(p) = &input.priority {
        data.insert("priority".into(), json!(p));
    }
    if data.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "nothing to update"})),
        )
            .into_response();
    }
    match sankasi_core::object_engine::update_record(&pool, tenant_id, "case", case_id, &data, None)
        .await
    {
        Ok(()) => (StatusCode::OK, Json(json!({"id": case_id}))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("update case failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Knowledge articles
// ---------------------------------------------------------------------------

/// GET /api/service/knowledge — list articles with search and paging.
pub async fn list_articles(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let (page, size) = page_bounds(&params);
    let offset = (page - 1) * size;
    let pattern = like_pattern(&params);
    match sqlx::query_as::<_, (Uuid, String, Option<String>, String, bool, DateTime<Utc>)>(
        "SELECT id, title, summary, COALESCE(category, ''), is_published, updated_at
         FROM kb_articles
         WHERE (title ILIKE $1 OR COALESCE(summary,'') ILIKE $1 OR body ILIKE $1)
         ORDER BY updated_at DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(&pattern)
    .bind(size)
    .bind(offset)
    .fetch_all(&pool)
    .await
    {
        Ok(rows) => {
            let total: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM kb_articles WHERE (title ILIKE $1 OR COALESCE(summary,'') ILIKE $1 OR body ILIKE $1)",
            )
            .bind(&pattern)
            .fetch_one(&pool)
            .await
            .unwrap_or((0,));
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|(id, title, summary, category, is_published, updated_at)| {
                    json!({
                        "id": id, "title": title, "summary": summary,
                        "category": category, "is_published": is_published,
                        "updated_at": updated_at,
                    })
                })
                .collect();
            (
                StatusCode::OK,
                Json(
                    json!({"records": records, "total": total.0, "page": page, "page_size": size}),
                ),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("list articles failed: {e}")})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateArticleInput {
    pub title: String,
    pub body: String,
    pub summary: Option<String>,
    pub category: Option<String>,
    pub publish: Option<bool>,
}

/// POST /api/service/knowledge — create an article (validated).
pub async fn create_article(
    State(state): State<ServiceState>,
    Json(input): Json<CreateArticleInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if input.title.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "title is required"})),
        )
            .into_response();
    }
    if input.body.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "body is required"})),
        )
            .into_response();
    }
    let tenant: Option<(Uuid,)> = sqlx::query_as(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = 'account' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);
    let tenant_id = tenant.map(|(t,)| t).unwrap_or_else(Uuid::new_v4);
    let published = input.publish.unwrap_or(false);
    match sqlx::query(
        "INSERT INTO kb_articles (tenant_id, title, summary, body, category, status, is_published)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.title.trim())
    .bind(&input.summary)
    .bind(input.body.trim())
    .bind(&input.category)
    .bind(if published { "published" } else { "draft" })
    .bind(published)
    .bind(published)
    .fetch_one(&pool)
    .await
    {
        Ok(row) => {
            let id: (Uuid,) =
                sqlx::query_as("SELECT id FROM kb_articles ORDER BY created_at DESC LIMIT 1")
                    .fetch_one(&pool)
                    .await
                    .unwrap_or((Uuid::nil(),));
            let _ = row;
            (StatusCode::CREATED, Json(json!({"id": id.0}))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("create article failed: {e}")})),
        )
            .into_response(),
    }
}

/// GET /api/service/knowledge/:id — article detail.
pub async fn get_article(
    State(state): State<ServiceState>,
    Path(article_id): Path<Uuid>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            Option<String>,
            String,
            Option<String>,
            String,
            bool,
            DateTime<Utc>,
        ),
    >(
        "SELECT id, title, summary, COALESCE(category,''), body, status, is_published, updated_at
         FROM kb_articles WHERE id = $1",
    )
    .bind(article_id)
    .fetch_optional(&pool)
    .await
    {
        Ok(Some((id, title, summary, category, body, status, is_published, updated_at))) => (
            StatusCode::OK,
            Json(json!({
                "id": id, "title": title, "summary": summary, "category": category,
                "body": body, "status": status, "is_published": is_published,
                "updated_at": updated_at,
            })),
        )
            .into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "article not found"})),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("get article failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Omnichannel inbox (oc_work_items)
// ---------------------------------------------------------------------------

/// GET /api/service/inbox — omnichannel work items with search and paging.
pub async fn list_inbox(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let (page, size) = page_bounds(&params);
    let offset = (page - 1) * size;
    let pattern = like_pattern(&params);
    match sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            DateTime<Utc>,
        ),
    >(
        "SELECT id, subject, priority, status, customer_name, customer_email, created_at
         FROM oc_work_items
         WHERE subject ILIKE $1 OR COALESCE(customer_name,'') ILIKE $1
         ORDER BY created_at DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(&pattern)
    .bind(size)
    .bind(offset)
    .fetch_all(&pool)
    .await
    {
        Ok(rows) => {
            let total: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM oc_work_items WHERE subject ILIKE $1 OR COALESCE(customer_name,'') ILIKE $1",
            )
            .bind(&pattern)
            .fetch_one(&pool)
            .await
            .unwrap_or((0,));
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .map(
                    |(id, subject, priority, status, customer_name, customer_email, created_at)| {
                        json!({
                            "id": id, "subject": subject, "priority": priority,
                            "status": status, "customer_name": customer_name,
                            "customer_email": customer_email, "created_at": created_at,
                        })
                    },
                )
                .collect();
            (
                StatusCode::OK,
                Json(
                    json!({"records": records, "total": total.0, "page": page, "page_size": size}),
                ),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("list inbox failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Field-service work orders (in-memory store)
// ---------------------------------------------------------------------------

/// BL4778: parse a work-order status from its wire string.
fn status_from_str(s: &str) -> Option<sankasi_field_service::WorkOrderStatus> {
    match s {
        "draft" => Some(sankasi_field_service::WorkOrderStatus::Draft),
        "scheduled" => Some(sankasi_field_service::WorkOrderStatus::Scheduled),
        "in_progress" => Some(sankasi_field_service::WorkOrderStatus::InProgress),
        "completed" => Some(sankasi_field_service::WorkOrderStatus::Completed),
        "cancelled" => Some(sankasi_field_service::WorkOrderStatus::Cancelled),
        _ => None,
    }
}

fn work_order_json(wo: &sankasi_field_service::WorkOrder) -> serde_json::Value {
    json!({
        "id": wo.id,
        "wo_number": wo.wo_number,
        "title": wo.title,
        "status": wo.status.as_str(),
        "priority": wo.priority,
        "territory": wo.territory,
        "assigned_technician_id": wo.assigned_technician_id,
        "scheduled_start": wo.scheduled_start,
        "scheduled_end": wo.scheduled_end,
        "customer_name": wo.customer_name,
        "customer_address": wo.customer_address,
        "estimated_minutes": wo.estimated_minutes,
    })
}

/// GET /api/service/work-orders — list work orders with search and paging.
pub async fn list_work_orders(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let (page, size) = page_bounds(&params);
    let q = params.q.as_deref().unwrap_or("").to_lowercase();
    let store = state.store.read().unwrap();
    let mut all: Vec<&sankasi_field_service::WorkOrder> = store
        .work_orders
        .iter()
        .filter(|wo| {
            q.is_empty()
                || wo.title.to_lowercase().contains(&q)
                || wo.wo_number.to_lowercase().contains(&q)
                || wo
                    .customer_name
                    .as_deref()
                    .map(|c| c.to_lowercase().contains(&q))
                    .unwrap_or(false)
        })
        .collect();
    all.sort_by_key(|wo| std::cmp::Reverse(wo.created_at));
    let total = all.len() as i64;
    let records: Vec<serde_json::Value> = all
        .iter()
        .skip(((page - 1) * size) as usize)
        .take(size as usize)
        .map(|wo| work_order_json(wo))
        .collect();
    (
        StatusCode::OK,
        Json(json!({"records": records, "total": total, "page": page, "page_size": size})),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct CreateWorkOrderInput {
    pub title: String,
    pub territory: Option<String>,
    pub priority: Option<u8>,
    pub estimated_minutes: Option<u32>,
    pub customer_name: Option<String>,
    pub customer_address: Option<String>,
}

/// POST /api/service/work-orders — create a work order in the store.
pub async fn create_work_order(
    State(state): State<ServiceState>,
    Json(input): Json<CreateWorkOrderInput>,
) -> axum::response::Response {
    if input.title.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "title is required"})),
        )
            .into_response();
    }
    if let Some(p) = input.priority {
        if p == 0 || p > 5 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "priority must be 1-5"})),
            )
                .into_response();
        }
    }
    let now = Utc::now();
    let count = {
        let store = state.store.read().unwrap();
        store.work_orders.len() as u32
    };
    let wo = sankasi_field_service::WorkOrder {
        id: Uuid::new_v4(),
        tenant_id: Uuid::new_v4(),
        wo_number: format!("WO-{:04}", count + 1),
        title: input.title.trim().to_string(),
        description: None,
        status: sankasi_field_service::WorkOrderStatus::Draft,
        priority: input.priority.unwrap_or(3),
        required_skills: vec![],
        territory: input.territory.unwrap_or_else(|| "NORTH".into()),
        estimated_minutes: input.estimated_minutes.unwrap_or(60),
        earliest_start: now,
        latest_end: now + chrono::Duration::hours(8),
        assigned_technician_id: None,
        scheduled_start: None,
        scheduled_end: None,
        actual_start: None,
        actual_end: None,
        customer_name: input.customer_name,
        customer_address: input.customer_address,
        notes: None,
        created_at: now,
        updated_at: now,
    };
    let body = work_order_json(&wo);
    state
        .store
        .write()
        .unwrap()
        .create_work_order(wo)
        .expect("fresh work order is valid");
    (StatusCode::CREATED, Json(body)).into_response()
}

/// GET /api/service/work-orders/:id — work order detail.
pub async fn get_work_order(
    State(state): State<ServiceState>,
    Path(wo_id): Path<Uuid>,
) -> axum::response::Response {
    let store = state.store.read().unwrap();
    match store.get_work_order(wo_id) {
        Some(wo) => (StatusCode::OK, Json(work_order_json(wo))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "work order not found"})),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateWorkOrderInput {
    pub status: Option<String>,
    pub assigned_technician_id: Option<Uuid>,
}

/// PATCH /api/service/work-orders/:id — transition status / assign technician.
pub async fn update_work_order(
    State(state): State<ServiceState>,
    Path(wo_id): Path<Uuid>,
    Json(input): Json<UpdateWorkOrderInput>,
) -> axum::response::Response {
    let new_status = match &input.status {
        Some(s) => match status_from_str(s) {
            Some(st) => st,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": format!("unknown status: {s}")})),
                )
                    .into_response()
            }
        },
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "status is required"})),
            )
                .into_response()
        }
    };
    let mut store = state.store.write().unwrap();
    match store.transition_status(wo_id, new_status) {
        Ok(()) => {
            let wo = store.get_work_order(wo_id).unwrap();
            (StatusCode::OK, Json(work_order_json(wo))).into_response()
        }
        Err(e) => (
            StatusCode::CONFLICT,
            Json(json!({"error": format!("transition failed: {e}")})),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// BL4849: Macros — one-click case actions on the shipped service API
// ---------------------------------------------------------------------------

/// Ensure the flow_macro table exists (the flow crate's idempotent DDL).
pub async fn ensure_macro_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(sankasi_flow::MACRO_SCHEMA_SQL).execute(pool).await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct CreateMacroInput {
    pub name: String,
    pub description: Option<String>,
    pub target_object: Option<String>,
    pub actions: Vec<sankasi_flow::MacroAction>,
}

/// POST /api/service/macros — create a macro definition (validated via the flow crate).
pub async fn create_macro(
    State(state): State<ServiceState>,
    Json(input): Json<CreateMacroInput>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    if input.name.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "name is required"}))).into_response();
    }
    if let Err(e) = sankasi_flow::validate_macro_has_actions(&input.actions) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response();
    }
    if let Err(e) = sankasi_flow::validate_macro_action_fields(&input.actions) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response();
    }
    let target = input.target_object.unwrap_or_else(|| "case".into());
    match sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO flow_macro (tenant_id, name, description, target_object, actions)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(input.name.trim())
    .bind(&input.description)
    .bind(&target)
    .bind(serde_json::to_value(&input.actions).unwrap_or_default())
    .fetch_one(&pool)
    .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("create macro failed: {e}")}))).into_response(),
    }
}

/// GET /api/service/macros — list active macros, optionally for one target object.
pub async fn list_macros(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    match sqlx::query_as::<_, (Uuid, String, Option<String>, String, serde_json::Value)>(
        "SELECT id, name, description, target_object, actions FROM flow_macro
         WHERE is_active AND ($1 = '' OR name ILIKE $1) ORDER BY name",
    )
    .bind(like_pattern(&params))
    .fetch_all(&pool)
    .await
    {
        Ok(rows) => {
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|(id, name, description, target_object, actions)| {
                    json!({"id": id, "name": name, "description": description,
                           "target_object": target_object, "actions": actions})
                })
                .collect();
            (StatusCode::OK, Json(json!({"records": records, "total": records.len()}))).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("list macros failed: {e}")}))).into_response(),
    }
}

/// POST /api/service/macros/:id/apply — one-click apply: run the macro's actions
/// on a case through the object engine (the shipped case path, not a test stub).
pub async fn apply_macro(
    State(state): State<ServiceState>,
    Path(macro_id): Path<Uuid>,
    Json(input): Json<serde_json::Value>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let record_id = match input.get("record_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok()) {
        Some(id) => id,
        None => return (StatusCode::BAD_REQUEST, Json(json!({"error": "record_id is required"}))).into_response(),
    };
    let Some((target, actions)): Option<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT target_object, actions FROM flow_macro WHERE id = $1 AND is_active",
    )
    .bind(macro_id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None) else {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "macro not found"}))).into_response();
    };
    let actions: Vec<sankasi_flow::MacroAction> = serde_json::from_value(actions).unwrap_or_default();
    if let Err(e) = sankasi_flow::validate_macro_has_actions(&actions) {
        return (StatusCode::CONFLICT, Json(json!({"error": e}))).into_response();
    }
    let Some((tenant_id,)) = sqlx::query_as::<_, (Uuid,)>(
        "SELECT tenant_id FROM obj_object_definition WHERE api_name = $1 LIMIT 1",
    )
    .bind(&target)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None) else {
        return (StatusCode::CONFLICT, Json(json!({"error": format!("object {target} not seeded")}))).into_response();
    };
    let record = match sankasi_core::object_engine::get_record(&pool, tenant_id, &target, record_id).await {
        Ok(d) => d,
        Err(_) => return (StatusCode::NOT_FOUND, Json(json!({"error": "record not found"}))).into_response(),
    };
    let (updated, changed) = sankasi_flow::apply_macro_to_record(&serde_json::Value::Object(record), &actions);
    let data = updated.as_object().cloned().unwrap_or_default();
    match sankasi_core::object_engine::update_record(&pool, tenant_id, &target, record_id, &data, None).await {
        Ok(()) => (StatusCode::OK, Json(json!({
            "macro_id": macro_id, "record_id": record_id,
            "fields_updated": changed, "success": true
        }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({
            "macro_id": macro_id, "record_id": record_id,
            "fields_updated": [], "success": false,
            "error": format!("apply failed: {e}")
        }))).into_response(),
    }
}

/// GET /api/service/knowledge/suggest — tsvector-backed article suggestions for a case
/// (the knowledge crate's tsquery builder drives the shipped search path).
pub async fn suggest_articles(
    State(state): State<ServiceState>,
    Query(params): Query<ListParams>,
) -> axum::response::Response {
    let pool = match db_or_503(&state.pool) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let terms = params.q.clone().unwrap_or_default();
    let tsquery = sankasi_knowledge::build_tsquery(&terms);
    if tsquery.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "q with at least one term is required"}))).into_response();
    }
    let limit = params.page_size.unwrap_or(5).clamp(1, 50);
    // Rank published articles against the case terms with the spec's weights
    // (title A, summary B, body C) using ts_rank_cd, as spec section 3.2.
    match sqlx::query_as::<_, (Uuid, String, Option<String>, f32)>(
        "SELECT id, title, summary,
                ts_rank_cd(setweight(to_tsvector('english', title), 'A') ||
                           setweight(to_tsvector('english', coalesce(summary,'')), 'B') ||
                           setweight(to_tsvector('english', body), 'C'),
                          to_tsquery('english', $1)) AS rank
         FROM kb_articles
         WHERE is_published
           AND (setweight(to_tsvector('english', title), 'A') ||
                setweight(to_tsvector('english', coalesce(summary,'')), 'B') ||
                setweight(to_tsvector('english', body), 'C')) @@ to_tsquery('english', $1)
         ORDER BY rank DESC
         LIMIT $2",
    )
    .bind(&tsquery)
    .bind(limit)
    .fetch_all(&pool)
    .await
    {
        Ok(rows) => {
            let records: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|(id, title, summary, rank)| {
                    json!({"article_id": id, "title": title, "summary": summary, "relevance_score": rank})
                })
                .collect();
            (StatusCode::OK, Json(json!({"query": tsquery, "suggestions": records}))).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("suggest failed: {e}")}))).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// The BL4778 service router, merged into the shipped server.
pub fn router(state: ServiceState) -> Router {
    Router::new()
        .route("/api/service/cases", get(list_cases).post(create_case))
        .route("/api/service/cases/:id", get(get_case).patch(update_case))
        .route(
            "/api/service/knowledge",
            get(list_articles).post(create_article),
        )
        .route("/api/service/knowledge/:id", get(get_article))
        .route("/api/service/macros", get(list_macros).post(create_macro))
        .route("/api/service/macros/:id/apply", post(apply_macro))
        .route("/api/service/knowledge/suggest", get(suggest_articles))
        .route("/api/service/inbox", get(list_inbox))
        .route(
            "/api/service/work-orders",
            get(list_work_orders).post(create_work_order),
        )
        .route(
            "/api/service/work-orders/:id",
            get(get_work_order).patch(update_work_order),
        )
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4778_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_state() -> ServiceState {
        ServiceState::new(None)
    }

    #[tokio::test]
    async fn bl4778_list_work_orders_empty_then_created() {
        let state = test_state();
        let app = router(state.clone());
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/service/work-orders")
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
        assert_eq!(v["total"], 0);

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/service/work-orders")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"title": "Fix elevator", "priority": 4, "customer_name": "Acme"})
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
        assert_eq!(v["title"], "Fix elevator");
        assert!(v["id"].as_str().is_some());
    }

    #[tokio::test]
    async fn bl4778_work_order_search_and_detail() {
        let state = test_state();
        let app = router(state.clone());
        for title in ["Fix elevator", "Paint walls"] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/service/work-orders")
                        .header("content-type", "application/json")
                        .body(Body::from(json!({"title": title}).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::CREATED);
        }
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/service/work-orders?q=elevator")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["total"], 1, "search narrows to the elevator job");

        let id = v["records"][0]["id"].as_str().unwrap().to_string();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/service/work-orders/{id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn bl4778_work_order_status_transition_and_validation() {
        let state = test_state();
        let app = router(state.clone());
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/service/work-orders")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"title": "Patch roof"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let id = v["id"].as_str().unwrap().to_string();

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/service/work-orders/{id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"status": "scheduled"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["status"], "scheduled");

        // Invalid priority rejected on create.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/service/work-orders")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"title": "Bad", "priority": 9}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Blank title rejected on create.
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/service/work-orders")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"title": "  "}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn bl4778_db_backed_endpoints_report_503_without_db() {
        let app = router(test_state());
        for uri in [
            "/api/service/cases",
            "/api/service/knowledge",
            "/api/service/inbox",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }

    // -------------------------------------------------------------------
    // BL4849: macros and knowledge suggestions, end-to-end on Postgres
    // -------------------------------------------------------------------

    async fn bl4849_pool() -> PgPool {
        let pool = sankasi_db::testutil::test_pool().await;
        ensure_service_schema(&pool).await.expect("kb schema");
        ensure_macro_schema(&pool).await.expect("macro schema");
        pool
    }

    /// Seed the object-engine schema plus the `case` object for one tenant.
    async fn bl4849_seed_case_object(pool: &PgPool) -> Uuid {
        sankasi_core::object_engine::setup_object_engine_schema(pool)
            .await
            .expect("object engine schema");
        let tenant = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO tenant (id, name, country_pack, base_currency, timezone) VALUES ($1, $2, 'us', 'USD', 'UTC') ON CONFLICT (id) DO NOTHING",
        )
        .bind(tenant)
        .bind(format!("BL4849 {}", Uuid::new_v4()))
        .execute(pool)
        .await
        .expect("tenant");
        let n = sankasi_crm::seed_standard_objects(pool, tenant)
            .await
            .expect("seed crm objects");
        assert!(n > 0, "standard objects seeded");
        // The shipped service endpoints resolve the tenant through the
        // obj_object_definition compat view of the object engine's
        // platform_object_definition table; the isolated test schema
        // creates that view here so the shipped path runs unchanged.
        sqlx::query(
            "CREATE OR REPLACE VIEW obj_object_definition AS SELECT id, tenant_id, api_name, label, label_plural, description, is_custom, is_active, created_at, updated_at FROM platform_object_definition",
        )
        .execute(pool)
        .await
        .expect("obj_object_definition compat view");
        tenant
    }

    async fn bl4849_app() -> (axum::Router, PgPool) {
        let pool = bl4849_pool().await;
        bl4849_seed_case_object(&pool).await;
        (router(ServiceState::new(Some(pool.clone()))), pool)
    }

    async fn bl4849_json(resp: axum::response::Response) -> serde_json::Value {
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn bl4849_macro_create_list_apply_updates_case_e2e() {
        let (app, _pool) = bl4849_app().await;

        // Create a macro through the shipped endpoint (validation via the flow crate).
        let resp = app.clone().oneshot(
            Request::builder().method("POST").uri("/api/service/macros")
                .header("content-type", "application/json")
                .body(Body::from(json!({
                    "name": "Resolve and close",
                    "target_object": "case",
                    "actions": [
                        {"field": "status", "value": "Resolved"},
                        {"field": "priority", "value": "Low"}
                    ]
                }).to_string())).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let v = bl4849_json(resp).await;
        let macro_id = v["id"].as_str().unwrap().to_string();

        // Empty actions are rejected by the flow crate's validator.
        let resp = app.clone().oneshot(
            Request::builder().method("POST").uri("/api/service/macros")
                .header("content-type", "application/json")
                .body(Body::from(json!({"name": "empty", "actions": []}).to_string())).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // The macro is listed.
        let resp = app.clone().oneshot(
            Request::builder().uri("/api/service/macros?q=Resolve").body(Body::empty()).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v = bl4849_json(resp).await;
        assert!(v["total"].as_i64().unwrap() >= 1, "macro listed: {v}");

        // Create a real case through the shipped endpoint.
        let resp = app.clone().oneshot(
            Request::builder().method("POST").uri("/api/service/cases")
                .header("content-type", "application/json")
                .body(Body::from(json!({"subject": "Printer on fire", "priority": "Urgent"}).to_string())).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED, "case object seeded: {}", bl4849_json(resp).await);
        let case_id = bl4849_json(resp).await["id"].as_str().unwrap().to_string();

        // One-click apply: the macro edits the case through the object engine.
        let resp = app.clone().oneshot(
            Request::builder().method("POST").uri(format!("/api/service/macros/{macro_id}/apply"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"record_id": case_id}).to_string())).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v = bl4849_json(resp).await;
        assert_eq!(v["success"], true, "apply result: {v}");
        let updated = v["fields_updated"].as_array().unwrap();
        assert!(updated.iter().any(|f| f == "status"), "status updated: {v}");

        // The case really changed (read back through the shipped GET path).
        let resp = app.clone().oneshot(
            Request::builder().uri(format!("/api/service/cases/{case_id}")).body(Body::empty()).unwrap(),
        ).await.unwrap();
        let v = bl4849_json(resp).await;
        assert_eq!(v["data"]["status"], "Resolved", "case status applied: {v}");
        assert_eq!(v["data"]["priority"], "Low", "case priority applied: {v}");
    }

    #[tokio::test]
    async fn bl4849_knowledge_suggest_ranks_published_articles_e2e() {
        let (app, _pool) = bl4849_app().await;

        // Publish two articles through the shipped POST path.
        for (title, summary, body) in [
            ("How to reset your password", "Account help", "Step-by-step password reset instructions for locked accounts."),
            ("Configure email forwarding", "Mail setup", "Forward incoming mail to another mailbox with these settings."),
        ] {
            let resp = app.clone().oneshot(
                Request::builder().method("POST").uri("/api/service/knowledge")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"title": title, "summary": summary, "body": body, "publish": true}).to_string())).unwrap(),
            ).await.unwrap();
            assert_eq!(resp.status(), StatusCode::CREATED);
        }

        // tsvector-backed suggestions: the password article ranks for password terms.
        let resp = app.clone().oneshot(
            Request::builder().uri("/api/service/knowledge/suggest?q=reset%20password&password=ignored&page_size=5").body(Body::empty()).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "suggest: {}", bl4849_json(resp).await);
        let v = bl4849_json(resp).await;
        let sugg = v["suggestions"].as_array().unwrap();
        assert!(!sugg.is_empty(), "suggestions returned: {v}");
        assert!(sugg[0]["title"].as_str().unwrap().contains("password"), "top suggestion is the password article: {v}");
        assert!(sugg[0]["relevance_score"].as_f64().unwrap() > 0.0, "ranked: {v}");

        // Empty query rejected.
        let resp = app.oneshot(
            Request::builder().uri("/api/service/knowledge/suggest").body(Body::empty()).unwrap(),
        ).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn bl4778_sla_timer_math() {
        let now = Utc::now();
        let opened = now - chrono::Duration::hours(2);
        let remaining = sla_minutes_remaining(opened, "High", now);
        assert!(
            (120 - remaining).abs() <= 1,
            "~120 min left, got {remaining}"
        );
        assert!(sla_minutes_remaining(opened, "Medium", now) > 0);
        assert_eq!(sla_hours_for_priority("High"), 4);
        assert_eq!(sla_hours_for_priority("Medium"), 8);
        assert_eq!(sla_hours_for_priority("Low"), 24);
        let old = now - chrono::Duration::hours(30);
        let remaining = sla_minutes_remaining(old, "Low", now);
        assert!(remaining <= -(6 * 60), "breached cases are negative");
    }
}
