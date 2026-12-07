//! BL4621: Analytics Store — CRM-Analytics / BW-style columnar store.
//!
//! Nightly and incremental extracts into tenant-scoped materialised tables,
//! a semantic layer mapping business-friendly measure/dimension names to
//! physical columns, and a query API that powers dashboards over large data.
//! Security filters (tenant RLS) are carried through every extract and query.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors from analytics-store operations.
#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("semantic error: {0}")]
    Semantic(String),
}

pub type Result<T> = std::result::Result<T, AnalyticsError>;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// How a dataset is refreshed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshMode {
    Full,
    Incremental,
}

impl RefreshMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Incremental => "incremental",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "full" => Some(Self::Full),
            "incremental" => Some(Self::Incremental),
            _ => None,
        }
    }
}

/// Semantic column type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnType {
    Dimension,
    Measure,
    Timestamp,
}

impl ColumnType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dimension => "dimension",
            Self::Measure => "measure",
            Self::Timestamp => "timestamp",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dimension" => Some(Self::Dimension),
            "measure" => Some(Self::Measure),
            "timestamp" => Some(Self::Timestamp),
            _ => None,
        }
    }
}

/// Data type of a semantic column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataType {
    Text,
    Numeric,
    Date,
    Boolean,
}

impl DataType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Numeric => "numeric",
            Self::Date => "date",
            Self::Boolean => "boolean",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "text" => Some(Self::Text),
            "numeric" => Some(Self::Numeric),
            "date" => Some(Self::Date),
            "boolean" => Some(Self::Boolean),
            _ => None,
        }
    }
}

/// Aggregate function for measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AggregateFn {
    Sum,
    Avg,
    Count,
    Min,
    Max,
}

impl AggregateFn {
    pub fn as_sql(&self) -> &'static str {
        match self {
            Self::Sum => "SUM",
            Self::Avg => "AVG",
            Self::Count => "COUNT",
            Self::Min => "MIN",
            Self::Max => "MAX",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "SUM" => Some(Self::Sum),
            "AVG" => Some(Self::Avg),
            "COUNT" => Some(Self::Count),
            "MIN" => Some(Self::Min),
            "MAX" => Some(Self::Max),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

/// Metadata for an analytical dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dataset {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub source_query: String,
    pub refresh_mode: RefreshMode,
    pub incremental_filter: Option<String>,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating a dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateDatasetInput {
    pub name: String,
    pub source_query: String,
    pub refresh_mode: RefreshMode,
    pub incremental_filter: Option<String>,
}

/// Semantic-layer column metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticColumn {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub physical_name: String,
    pub semantic_name: String,
    pub column_type: ColumnType,
    pub data_type: DataType,
    pub aggregate_fn: Option<AggregateFn>,
    pub description: Option<String>,
}

/// Input for adding a semantic column.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSemanticColumnInput {
    pub physical_name: String,
    pub semantic_name: String,
    pub column_type: ColumnType,
    pub data_type: DataType,
    pub aggregate_fn: Option<AggregateFn>,
    pub description: Option<String>,
}

/// A filter condition in an analytics query (semantic names).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterCondition {
    pub field: String,
    pub operator: String,
    pub value: serde_json::Value,
}

/// Sort clause for analytics queries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SortClause {
    pub field: String,
    pub descending: bool,
}

/// An analytics query using semantic names.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsQuery {
    pub dataset_name: String,
    pub dimensions: Vec<String>,
    pub measures: Vec<String>,
    pub filters: Vec<FilterCondition>,
    pub order_by: Vec<SortClause>,
    pub limit: Option<i32>,
}

/// A single row of analytics query results.
pub type AnalyticsRow = serde_json::Map<String, serde_json::Value>;

/// Result of an analytics query execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsResult {
    pub columns: Vec<String>,
    pub rows: Vec<AnalyticsRow>,
    pub total_count: i64,
    pub duration_ms: i32,
}

/// Query log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryLogEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub dataset_id: Uuid,
    pub query_json: serde_json::Value,
    pub row_count: i32,
    pub duration_ms: i32,
    pub executed_by: Option<Uuid>,
    pub executed_at: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// SQL schema
// ---------------------------------------------------------------------------

/// SQL statements to create the analytics-store metadata tables.
pub const CREATE_ANALYTICS_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS analytics_dataset (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    source_query TEXT NOT NULL,
    refresh_mode TEXT NOT NULL DEFAULT 'full',
    incremental_filter TEXT,
    last_refreshed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_analytics_dataset_tenant_name
    ON analytics_dataset (tenant_id, name);

CREATE TABLE IF NOT EXISTS analytics_column (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    dataset_id UUID NOT NULL REFERENCES analytics_dataset(id) ON DELETE CASCADE,
    physical_name TEXT NOT NULL,
    semantic_name TEXT NOT NULL,
    column_type TEXT NOT NULL,
    data_type TEXT NOT NULL,
    aggregate_fn TEXT,
    description TEXT
);

CREATE INDEX IF NOT EXISTS idx_analytics_column_dataset
    ON analytics_column (dataset_id);

CREATE TABLE IF NOT EXISTS analytics_query_log (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    dataset_id UUID NOT NULL REFERENCES analytics_dataset(id),
    query_json JSONB NOT NULL,
    row_count INT NOT NULL DEFAULT 0,
    duration_ms INT NOT NULL DEFAULT 0,
    executed_by UUID,
    executed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_analytics_query_log_tenant
    ON analytics_query_log (tenant_id);
"#;

/// Split and execute multi-statement SQL safely with sqlx.
/// The advisory lock serialises DDL across nextest processes: parallel
/// CREATE TABLE on the shared test database races in pg_type
/// ("duplicate key value violates unique constraint pg_type_typname_nsp_index").
pub async fn setup_tables(pool: &PgPool) -> Result<()> {
    sqlx::query("SELECT pg_advisory_lock(84520124)")
        .execute(pool)
        .await?;
    let res = setup_tables_locked(pool).await;
    sqlx::query("SELECT pg_advisory_unlock(84520124)")
        .execute(pool)
        .await?;
    res
}

async fn setup_tables_locked(pool: &PgPool) -> Result<()> {
    for stmt in CREATE_ANALYTICS_TABLES_SQL.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.is_empty() {
            sqlx::query(trimmed).execute(pool).await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Dataset CRUD
// ---------------------------------------------------------------------------

/// Create a new analytics dataset.
pub async fn create_dataset(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateDatasetInput,
) -> Result<Dataset> {
    if input.name.trim().is_empty() {
        return Err(AnalyticsError::Validation("name must not be empty".into()));
    }
    if input.source_query.trim().is_empty() {
        return Err(AnalyticsError::Validation(
            "source_query must not be empty".into(),
        ));
    }
    if input.refresh_mode == RefreshMode::Incremental && input.incremental_filter.is_none() {
        return Err(AnalyticsError::Validation(
            "incremental mode requires incremental_filter".into(),
        ));
    }

    let row: Dataset = sqlx::query_as(
        "INSERT INTO analytics_dataset (tenant_id, name, source_query, refresh_mode, incremental_filter)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, tenant_id, name, source_query, refresh_mode, incremental_filter,
                   last_refreshed_at, created_at, updated_at",
    )
    .bind(tenant_id)
    .bind(&input.name)
    .bind(&input.source_query)
    .bind(input.refresh_mode.as_str())
    .bind(&input.incremental_filter)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// Get a dataset by name within a tenant.
pub async fn get_dataset_by_name(pool: &PgPool, tenant_id: Uuid, name: &str) -> Result<Dataset> {
    let row: Option<Dataset> = sqlx::query_as(
        "SELECT id, tenant_id, name, source_query, refresh_mode, incremental_filter,
                last_refreshed_at, created_at, updated_at
         FROM analytics_dataset WHERE tenant_id = $1 AND name = $2",
    )
    .bind(tenant_id)
    .bind(name)
    .fetch_optional(pool)
    .await?;

    row.ok_or_else(|| AnalyticsError::NotFound(format!("dataset '{}'", name)))
}

/// List all datasets for a tenant.
pub async fn list_datasets(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<Dataset>> {
    let rows: Vec<Dataset> = sqlx::query_as(
        "SELECT id, tenant_id, name, source_query, refresh_mode, incremental_filter,
                last_refreshed_at, created_at, updated_at
         FROM analytics_dataset WHERE tenant_id = $1 ORDER BY name",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Semantic column CRUD
// ---------------------------------------------------------------------------

/// Add a semantic column to a dataset.
pub async fn add_semantic_column(
    pool: &PgPool,
    dataset_id: Uuid,
    input: &CreateSemanticColumnInput,
) -> Result<SemanticColumn> {
    if input.semantic_name.trim().is_empty() {
        return Err(AnalyticsError::Validation(
            "semantic_name must not be empty".into(),
        ));
    }
    if input.column_type == ColumnType::Measure && input.aggregate_fn.is_none() {
        return Err(AnalyticsError::Validation(
            "measure columns require an aggregate_fn".into(),
        ));
    }

    let agg_str = input.aggregate_fn.map(|a| a.as_sql());
    let row: SemanticColumn = sqlx::query_as(
        "INSERT INTO analytics_column (dataset_id, physical_name, semantic_name,
                                       column_type, data_type, aggregate_fn, description)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, dataset_id, physical_name, semantic_name, column_type,
                   data_type, aggregate_fn, description",
    )
    .bind(dataset_id)
    .bind(&input.physical_name)
    .bind(&input.semantic_name)
    .bind(input.column_type.as_str())
    .bind(input.data_type.as_str())
    .bind(agg_str)
    .bind(&input.description)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// List all semantic columns for a dataset.
pub async fn list_semantic_columns(pool: &PgPool, dataset_id: Uuid) -> Result<Vec<SemanticColumn>> {
    let rows: Vec<SemanticColumn> = sqlx::query_as(
        "SELECT id, dataset_id, physical_name, semantic_name, column_type,
                data_type, aggregate_fn, description
         FROM analytics_column WHERE dataset_id = $1 ORDER BY semantic_name",
    )
    .bind(dataset_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Materialised table management
// ---------------------------------------------------------------------------

/// Derive the materialised table name from a dataset id.
pub fn store_table_name(dataset_id: Uuid) -> String {
    format!("analytics_store_{}", dataset_id.simple())
}

/// Create the materialised table for a dataset based on its semantic columns.
pub async fn create_store_table(
    pool: &PgPool,
    dataset: &Dataset,
    columns: &[SemanticColumn],
) -> Result<()> {
    let table = store_table_name(dataset.id);
    let mut col_defs = vec![
        "tenant_id UUID NOT NULL".to_string(),
        "_extracted_at TIMESTAMPTZ NOT NULL DEFAULT now()".to_string(),
    ];
    for c in columns {
        let sql_type = match c.data_type {
            DataType::Text => "TEXT",
            DataType::Numeric => "NUMERIC",
            DataType::Date => "DATE",
            DataType::Boolean => "BOOLEAN",
        };
        col_defs.push(format!("{} {}", c.physical_name, sql_type));
    }
    let ddl = format!(
        "CREATE TABLE IF NOT EXISTS {} ({})",
        table,
        col_defs.join(", ")
    );
    sqlx::query(&ddl).execute(pool).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Extract engine
// ---------------------------------------------------------------------------

/// Run a full refresh: truncate and re-populate the materialised table.
pub async fn full_refresh(pool: &PgPool, tenant_id: Uuid, dataset_name: &str) -> Result<i64> {
    let dataset = get_dataset_by_name(pool, tenant_id, dataset_name).await?;
    let table = store_table_name(dataset.id);

    // Truncate
    let trunc = format!("TRUNCATE TABLE {}", table);
    sqlx::query(&trunc).execute(pool).await?;

    // Insert from source query
    let insert_sql = format!(
        "INSERT INTO {} SELECT *, $1 AS tenant_id, now() AS _extracted_at FROM ({}) AS src",
        table, dataset.source_query
    );
    let result = sqlx::query(&insert_sql)
        .bind(tenant_id)
        .execute(pool)
        .await?;

    // Update last_refreshed_at
    sqlx::query(
        "UPDATE analytics_dataset SET last_refreshed_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(dataset.id)
    .execute(pool)
    .await?;

    Ok(result.rows_affected() as i64)
}

/// Run an incremental refresh: upsert new/changed rows.
pub async fn incremental_refresh(
    pool: &PgPool,
    tenant_id: Uuid,
    dataset_name: &str,
) -> Result<i64> {
    let dataset = get_dataset_by_name(pool, tenant_id, dataset_name).await?;
    if dataset.refresh_mode != RefreshMode::Incremental {
        return Err(AnalyticsError::Validation(
            "dataset is not configured for incremental refresh".into(),
        ));
    }
    let filter = dataset
        .incremental_filter
        .as_deref()
        .ok_or_else(|| AnalyticsError::Validation("missing incremental_filter".into()))?;

    let table = store_table_name(dataset.id);
    let source_with_filter = format!("{} WHERE {}", dataset.source_query, filter);
    let insert_sql = format!(
        "INSERT INTO {} SELECT *, $1 AS tenant_id, now() AS _extracted_at FROM ({}) AS src",
        table, source_with_filter
    );
    let result = sqlx::query(&insert_sql)
        .bind(tenant_id)
        .execute(pool)
        .await?;

    sqlx::query(
        "UPDATE analytics_dataset SET last_refreshed_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(dataset.id)
    .execute(pool)
    .await?;

    Ok(result.rows_affected() as i64)
}

// ---------------------------------------------------------------------------
// Query API
// ---------------------------------------------------------------------------

/// Execute an analytics query against the store using semantic names.
pub async fn execute_analytics_query(
    pool: &PgPool,
    tenant_id: Uuid,
    query: &AnalyticsQuery,
) -> Result<AnalyticsResult> {
    let start = std::time::Instant::now();

    let dataset = get_dataset_by_name(pool, tenant_id, &query.dataset_name).await?;
    let columns = list_semantic_columns(pool, dataset.id).await?;
    let table = store_table_name(dataset.id);

    // Build semantic → physical lookup
    let sem_to_phys: std::collections::HashMap<&str, &SemanticColumn> = columns
        .iter()
        .map(|c| (c.semantic_name.as_str(), c))
        .collect();

    // Validate and resolve dimensions
    let mut select_parts: Vec<String> = Vec::new();
    let mut group_by_parts: Vec<String> = Vec::new();
    for dim_name in &query.dimensions {
        let col = sem_to_phys
            .get(dim_name.as_str())
            .ok_or_else(|| AnalyticsError::Semantic(format!("unknown dimension '{}'", dim_name)))?;
        if col.column_type != ColumnType::Dimension && col.column_type != ColumnType::Timestamp {
            return Err(AnalyticsError::Semantic(format!(
                "'{}' is not a dimension",
                dim_name
            )));
        }
        select_parts.push(format!("{} AS \"{}\"", col.physical_name, dim_name));
        group_by_parts.push(col.physical_name.clone());
    }

    // Validate and resolve measures
    for meas_name in &query.measures {
        let col = sem_to_phys
            .get(meas_name.as_str())
            .ok_or_else(|| AnalyticsError::Semantic(format!("unknown measure '{}'", meas_name)))?;
        if col.column_type != ColumnType::Measure {
            return Err(AnalyticsError::Semantic(format!(
                "'{}' is not a measure",
                meas_name
            )));
        }
        let agg = col.aggregate_fn.ok_or_else(|| {
            AnalyticsError::Semantic(format!("measure '{}' has no aggregate_fn", meas_name))
        })?;
        select_parts.push(format!(
            "{}({}) AS \"{}\"",
            agg.as_sql(),
            col.physical_name,
            meas_name
        ));
    }

    if select_parts.is_empty() {
        return Err(AnalyticsError::Validation(
            "query must specify at least one dimension or measure".into(),
        ));
    }

    // Build WHERE clause (always include tenant security filter)
    let mut where_clauses = vec!["tenant_id = $1".to_string()];
    let mut bind_values: Vec<serde_json::Value> = Vec::new();

    for (idx, f) in query.filters.iter().enumerate() {
        let param_idx = idx + 2; // $1 is tenant_id
        let col = sem_to_phys.get(f.field.as_str()).ok_or_else(|| {
            AnalyticsError::Semantic(format!("unknown filter field '{}'", f.field))
        })?;
        let op = match f.operator.as_str() {
            "eq" | "=" => "=",
            "ne" | "!=" => "!=",
            "gt" | ">" => ">",
            "gte" | ">=" => ">=",
            "lt" | "<" => "<",
            "lte" | "<=" => "<=",
            "like" => "LIKE",
            other => {
                return Err(AnalyticsError::Validation(format!(
                    "unsupported operator '{}'",
                    other
                )))
            }
        };
        where_clauses.push(format!("{} {} ${}", col.physical_name, op, param_idx));
        bind_values.push(f.value.clone());
    }

    let where_sql = where_clauses.join(" AND ");
    let group_by_sql = if !group_by_parts.is_empty() {
        format!("GROUP BY {}", group_by_parts.join(", "))
    } else {
        String::new()
    };

    // ORDER BY
    let mut order_parts: Vec<String> = Vec::new();
    for s in &query.order_by {
        let col = sem_to_phys.get(s.field.as_str()).ok_or_else(|| {
            AnalyticsError::Semantic(format!("unknown order field '{}'", s.field))
        })?;
        let dir = if s.descending { "DESC" } else { "ASC" };
        order_parts.push(format!("{} {}", col.physical_name, dir));
    }
    let order_sql = if !order_parts.is_empty() {
        format!("ORDER BY {}", order_parts.join(", "))
    } else {
        String::new()
    };

    let limit_sql = query
        .limit
        .map(|l| format!("LIMIT {}", l))
        .unwrap_or_default();

    let sql = format!(
        "SELECT {} FROM {} WHERE {} {} {} {}",
        select_parts.join(", "),
        table,
        where_sql,
        group_by_sql,
        order_sql,
        limit_sql
    );

    // Execute with dynamic binds
    let mut q = sqlx::query(&sql).bind(tenant_id);
    for v in &bind_values {
        match v {
            serde_json::Value::String(s) => q = q.bind(s.as_str()),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    q = q.bind(i);
                } else if let Some(f) = n.as_f64() {
                    q = q.bind(f);
                }
            }
            serde_json::Value::Bool(b) => q = q.bind(*b),
            _ => q = q.bind(v.to_string()),
        }
    }

    let raw_rows = q.fetch_all(pool).await?;

    // Convert to AnalyticsRow maps
    let mut result_columns: Vec<String> = Vec::new();
    result_columns.extend(query.dimensions.iter().cloned());
    result_columns.extend(query.measures.iter().cloned());

    let mut rows: Vec<AnalyticsRow> = Vec::new();
    for raw in &raw_rows {
        use sqlx::Row;
        let mut map = serde_json::Map::new();
        for (i, col_name) in result_columns.iter().enumerate() {
            // Try text first, then numeric, then bool
            if let Ok(v) = raw.try_get::<String, _>(i) {
                map.insert(col_name.clone(), serde_json::Value::String(v));
            } else if let Ok(v) = raw.try_get::<rust_decimal::Decimal, _>(i) {
                map.insert(col_name.clone(), serde_json::Value::String(v.to_string()));
            } else if let Ok(v) = raw.try_get::<bool, _>(i) {
                map.insert(col_name.clone(), serde_json::Value::Bool(v));
            } else {
                map.insert(col_name.clone(), serde_json::Value::Null);
            }
        }
        rows.push(map);
    }

    let duration_ms = start.elapsed().as_millis() as i32;
    let total_count = rows.len() as i64;

    // Log the query
    let _ = sqlx::query(
        "INSERT INTO analytics_query_log (tenant_id, dataset_id, query_json, row_count, duration_ms)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tenant_id)
    .bind(dataset.id)
    .bind(serde_json::to_value(query).unwrap_or_default())
    .bind(total_count as i32)
    .bind(duration_ms)
    .execute(pool)
    .await;

    Ok(AnalyticsResult {
        columns: result_columns,
        rows,
        total_count,
        duration_ms,
    })
}

// ---------------------------------------------------------------------------
// FromRow implementations
// ---------------------------------------------------------------------------

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for Dataset {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let rm_str: String = row.try_get("refresh_mode")?;
        let refresh_mode = RefreshMode::parse(&rm_str).unwrap_or(RefreshMode::Full);
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            name: row.try_get("name")?,
            source_query: row.try_get("source_query")?,
            refresh_mode,
            incremental_filter: row.try_get("incremental_filter")?,
            last_refreshed_at: row.try_get("last_refreshed_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for SemanticColumn {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        let ct_str: String = row.try_get("column_type")?;
        let column_type = ColumnType::parse(&ct_str).unwrap_or(ColumnType::Dimension);
        let dt_str: String = row.try_get("data_type")?;
        let data_type = DataType::parse(&dt_str).unwrap_or(DataType::Text);
        let agg_str: Option<String> = row.try_get("aggregate_fn")?;
        let aggregate_fn = agg_str.and_then(|s| AggregateFn::parse(&s));
        Ok(Self {
            id: row.try_get("id")?,
            dataset_id: row.try_get("dataset_id")?,
            physical_name: row.try_get("physical_name")?,
            semantic_name: row.try_get("semantic_name")?,
            column_type,
            data_type,
            aggregate_fn,
            description: row.try_get("description")?,
        })
    }
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for QueryLogEntry {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            dataset_id: row.try_get("dataset_id")?,
            query_json: row.try_get("query_json")?,
            row_count: row.try_get("row_count")?,
            duration_ms: row.try_get("duration_ms")?,
            executed_by: row.try_get("executed_by")?,
            executed_at: row.try_get("executed_at")?,
        })
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

pub mod bl4687_rows;

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> PgPool {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi_test".into()
        });
        let pool = PgPool::connect(&url)
            .await
            .expect("connect to test database");
        setup_tables(&pool).await.expect("setup tables");
        pool
    }

    /// BL4621: create dataset and verify metadata.
    #[tokio::test]
    async fn bl4621_create_dataset() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let ds = create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "sales_summary".into(),
                source_query: "SELECT region, amount FROM sales".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(ds.name, "sales_summary");
        assert_eq!(ds.tenant_id, tenant);
        assert_eq!(ds.refresh_mode, RefreshMode::Full);
        assert!(ds.last_refreshed_at.is_none());
    }

    /// BL4621: dataset validation rejects empty name.
    #[tokio::test]
    async fn bl4621_rejects_empty_name() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let result = create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "".into(),
                source_query: "SELECT 1".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4621: incremental mode requires incremental_filter.
    #[tokio::test]
    async fn bl4621_incremental_requires_filter() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let result = create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "inc_ds".into(),
                source_query: "SELECT 1".into(),
                refresh_mode: RefreshMode::Incremental,
                incremental_filter: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4621: add semantic columns and list them.
    #[tokio::test]
    async fn bl4621_semantic_columns_crud() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let ds = create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "test_cols".into(),
                source_query: "SELECT region, amount FROM t".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await
        .unwrap();

        let dim = add_semantic_column(
            &pool,
            ds.id,
            &CreateSemanticColumnInput {
                physical_name: "region".into(),
                semantic_name: "Region".into(),
                column_type: ColumnType::Dimension,
                data_type: DataType::Text,
                aggregate_fn: None,
                description: Some("Sales region".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(dim.semantic_name, "Region");
        assert_eq!(dim.column_type, ColumnType::Dimension);

        let meas = add_semantic_column(
            &pool,
            ds.id,
            &CreateSemanticColumnInput {
                physical_name: "amount".into(),
                semantic_name: "Total Amount".into(),
                column_type: ColumnType::Measure,
                data_type: DataType::Numeric,
                aggregate_fn: Some(AggregateFn::Sum),
                description: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(meas.aggregate_fn, Some(AggregateFn::Sum));

        let cols = list_semantic_columns(&pool, ds.id).await.unwrap();
        assert_eq!(cols.len(), 2);
    }

    /// BL4621: measure column requires aggregate_fn.
    #[tokio::test]
    async fn bl4621_measure_requires_aggregate() {
        let pool = setup().await;
        let ds_id = Uuid::new_v4();
        let result = add_semantic_column(
            &pool,
            ds_id,
            &CreateSemanticColumnInput {
                physical_name: "amt".into(),
                semantic_name: "Amount".into(),
                column_type: ColumnType::Measure,
                data_type: DataType::Numeric,
                aggregate_fn: None,
                description: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4621: tenant isolation — datasets scoped to tenant.
    #[tokio::test]
    async fn bl4621_tenant_isolation() {
        let pool = setup().await;
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        create_dataset(
            &pool,
            tenant_a,
            &CreateDatasetInput {
                name: "shared_name".into(),
                source_query: "SELECT 1".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await
        .unwrap();

        // Tenant B cannot see tenant A's dataset.
        let result = get_dataset_by_name(&pool, tenant_b, "shared_name").await;
        assert!(result.is_err(), "tenant B must not see tenant A's dataset");

        let list_b = list_datasets(&pool, tenant_b).await.unwrap();
        assert!(list_b.is_empty());
    }

    /// BL4621: store_table_name derives correct name from dataset id.
    #[tokio::test]
    async fn bl4621_store_table_name() {
        let id = Uuid::parse_str("a1b2c3d4-e5f6-7890-abcd-ef1234567890").unwrap();
        let name = store_table_name(id);
        assert_eq!(name, "analytics_store_a1b2c3d4e5f67890abcdef1234567890");
    }

    /// BL4621: list_datasets returns datasets ordered by name.
    #[tokio::test]
    async fn bl4621_list_datasets_ordered() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();

        for name in &["zebra", "alpha", "middle"] {
            create_dataset(
                &pool,
                tenant,
                &CreateDatasetInput {
                    name: name.to_string(),
                    source_query: "SELECT 1".into(),
                    refresh_mode: RefreshMode::Full,
                    incremental_filter: None,
                },
            )
            .await
            .unwrap();
        }

        let list = list_datasets(&pool, tenant).await.unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].name, "alpha");
        assert_eq!(list[1].name, "middle");
        assert_eq!(list[2].name, "zebra");
    }

    /// BL4621: query validation rejects unknown dimension.
    #[tokio::test]
    async fn bl4621_query_rejects_unknown_dimension() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let ds = create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "q_test".into(),
                source_query: "SELECT 1 AS x".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await
        .unwrap();

        add_semantic_column(
            &pool,
            ds.id,
            &CreateSemanticColumnInput {
                physical_name: "x".into(),
                semantic_name: "X".into(),
                column_type: ColumnType::Dimension,
                data_type: DataType::Numeric,
                aggregate_fn: None,
                description: None,
            },
        )
        .await
        .unwrap();

        let result = execute_analytics_query(
            &pool,
            tenant,
            &AnalyticsQuery {
                dataset_name: "q_test".into(),
                dimensions: vec!["NonExistent".into()],
                measures: vec![],
                filters: vec![],
                order_by: vec![],
                limit: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4621: query validation rejects empty dimensions and measures.
    #[tokio::test]
    async fn bl4621_query_rejects_empty_select() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        create_dataset(
            &pool,
            tenant,
            &CreateDatasetInput {
                name: "empty_q".into(),
                source_query: "SELECT 1".into(),
                refresh_mode: RefreshMode::Full,
                incremental_filter: None,
            },
        )
        .await
        .unwrap();

        let result = execute_analytics_query(
            &pool,
            tenant,
            &AnalyticsQuery {
                dataset_name: "empty_q".into(),
                dimensions: vec![],
                measures: vec![],
                filters: vec![],
                order_by: vec![],
                limit: None,
            },
        )
        .await;
        assert!(result.is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4655 — Row #318: Control tower (visibility, alerting)
// ---------------------------------------------------------------------------

/// Severity level for a control tower alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

/// A supply chain visibility event tracked by the control tower.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisibilityEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub shipment_id: String,
    pub event_type: String,
    pub location: String,
    pub occurred_at: DateTime<Utc>,
    pub expected_at: Option<DateTime<Utc>>,
}

/// A control tower alert generated from visibility events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlTowerAlert {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub severity: AlertSeverity,
    pub message: String,
    pub shipment_id: String,
    pub generated_at: DateTime<Utc>,
    pub acknowledged: bool,
}

/// Evaluate a visibility event against SLA thresholds and generate alerts.
pub fn evaluate_shipment_event(
    event: &VisibilityEvent,
    delay_tolerance_hours: i64,
) -> Option<ControlTowerAlert> {
    if let Some(expected) = event.expected_at {
        let delay = event.occurred_at.signed_duration_since(expected);
        let delay_hours = delay.num_hours();
        if delay_hours > delay_tolerance_hours {
            let severity = if delay_hours > delay_tolerance_hours * 3 {
                AlertSeverity::Critical
            } else if delay_hours > delay_tolerance_hours * 2 {
                AlertSeverity::Warning
            } else {
                AlertSeverity::Info
            };
            return Some(ControlTowerAlert {
                id: Uuid::new_v4(),
                tenant_id: event.tenant_id,
                severity,
                message: format!(
                    "Shipment {} delayed by {} hours at {}",
                    event.shipment_id, delay_hours, event.location
                ),
                shipment_id: event.shipment_id.clone(),
                generated_at: event.occurred_at,
                acknowledged: false,
            });
        }
    }
    None
}

/// Aggregate visibility events into a dashboard summary per shipment.
pub fn shipment_visibility_summary(
    events: &[VisibilityEvent],
) -> Vec<(String, usize, Option<DateTime<Utc>>)> {
    let mut summaries: std::collections::HashMap<String, (usize, Option<DateTime<Utc>>)> =
        std::collections::HashMap::new();
    for e in events {
        let entry = summaries.entry(e.shipment_id.clone()).or_insert((0, None));
        entry.0 += 1;
        match entry.1 {
            None => entry.1 = Some(e.occurred_at),
            Some(prev) if e.occurred_at > prev => entry.1 = Some(e.occurred_at),
            _ => {}
        }
    }
    summaries
        .into_iter()
        .map(|(id, (count, last))| (id, count, last))
        .collect()
}

#[cfg(test)]
mod bl4655_control_tower_tests {
    use super::*;
    use chrono::TimeZone;

    fn make_event(
        shipment: &str,
        occurred: DateTime<Utc>,
        expected: Option<DateTime<Utc>>,
    ) -> VisibilityEvent {
        VisibilityEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            shipment_id: shipment.into(),
            event_type: "arrival".into(),
            location: "Port of LA".into(),
            occurred_at: occurred,
            expected_at: expected,
        }
    }

    #[test]
    fn bl4655_no_alert_when_on_time() {
        let now = Utc.with_ymd_and_hms(2026, 6, 15, 10, 0, 0).unwrap();
        let event = make_event("SH-001", now, Some(now));
        assert!(evaluate_shipment_event(&event, 24).is_none());
    }

    #[test]
    fn bl4655_info_alert_within_tolerance_range() {
        let expected = Utc.with_ymd_and_hms(2026, 6, 15, 10, 0, 0).unwrap();
        let occurred = Utc.with_ymd_and_hms(2026, 6, 16, 15, 0, 0).unwrap();
        let event = make_event("SH-002", occurred, Some(expected));
        let alert = evaluate_shipment_event(&event, 24).unwrap();
        assert_eq!(alert.severity, AlertSeverity::Info);
        assert!(!alert.acknowledged);
    }

    #[test]
    fn bl4655_critical_alert_for_severe_delay() {
        let expected = Utc.with_ymd_and_hms(2026, 6, 15, 10, 0, 0).unwrap();
        let occurred = Utc.with_ymd_and_hms(2026, 6, 19, 10, 0, 0).unwrap();
        let event = make_event("SH-003", occurred, Some(expected));
        let alert = evaluate_shipment_event(&event, 24).unwrap();
        assert_eq!(alert.severity, AlertSeverity::Critical);
    }

    #[test]
    fn bl4655_no_expected_date_no_alert() {
        let now = Utc.with_ymd_and_hms(2026, 6, 15, 10, 0, 0).unwrap();
        let event = make_event("SH-004", now, None);
        assert!(evaluate_shipment_event(&event, 24).is_none());
    }

    #[test]
    fn bl4655_visibility_summary_aggregates() {
        let t1 = Utc.with_ymd_and_hms(2026, 6, 15, 10, 0, 0).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 6, 15, 14, 0, 0).unwrap();
        let events = vec![
            make_event("SH-A", t1, None),
            make_event("SH-A", t2, None),
            make_event("SH-B", t1, None),
        ];
        let summary = shipment_visibility_summary(&events);
        let sh_a = summary.iter().find(|(id, _, _)| id == "SH-A").unwrap();
        assert_eq!(sh_a.1, 2);
        assert_eq!(sh_a.2, Some(t2));
    }
}

// ---------------------------------------------------------------------------
// BL4655 — Row #318: Control tower (visibility, alerting)
// ---------------------------------------------------------------------------
// BL4668 — Rows #299/#300: Supplier discovery and registration; sourcing (RFx, auctions)
// --------------------------------------------------------------------------- (BL4670: next 15 planned Salesforce Service / Field Service rows — 29, 30, 34, 37, 38, 39, 40, 83, 84, 86, 87, 88, 89, 90)

use rust_decimal::Decimal;

/// Registration state of a supplier profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplierRegistrationStatus {
    Applied,
    Verified,
    Approved,
    Blocked,
}

/// A supplier known to the platform, discoverable by category and country.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupplierProfile {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub legal_name: String,
    pub tax_id: String,
    pub country: String,
    pub categories: Vec<String>,
    pub rating: f64,
    pub status: SupplierRegistrationStatus,
}

/// Field-level registration error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupplierRegistrationError {
    pub field: &'static str,
    pub reason: String,
}

/// Validate a supplier profile for registration.
pub fn validate_supplier_registration(
    p: &SupplierProfile,
) -> std::result::Result<(), SupplierRegistrationError> {
    let err = |field, reason: &str| SupplierRegistrationError {
        field,
        reason: reason.to_string(),
    };
    if p.legal_name.trim().is_empty() || p.legal_name.len() > 200 {
        return Err(err("legal_name", "must be 1-200 characters"));
    }
    if p.tax_id.len() < 6
        || p.tax_id.len() > 20
        || !p.tax_id.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(err("tax_id", "must be 6-20 alphanumeric characters"));
    }
    if p.country.trim().is_empty() {
        return Err(err("country", "must be a non-empty ISO country"));
    }
    if p.categories.is_empty() {
        return Err(err(
            "categories",
            "at least one supply category is required",
        ));
    }
    if !(0.0..=5.0).contains(&p.rating) {
        return Err(err("rating", "must be between 0.0 and 5.0"));
    }
    Ok(())
}

/// Discovery: score supplier profiles against requested categories (and an
/// optional country filter), best match first. Only Verified/Approved suppliers
/// are discoverable; score = category overlap ratio weighted 70% plus rating 30%.
pub fn discover_suppliers(
    profiles: &[SupplierProfile],
    categories: &[&str],
    country: Option<&str>,
) -> Vec<(Uuid, f64)> {
    let discoverable = |s: &SupplierProfile| {
        matches!(
            s.status,
            SupplierRegistrationStatus::Verified | SupplierRegistrationStatus::Approved
        )
    };
    let mut hits: Vec<(Uuid, f64)> = profiles
        .iter()
        .filter(|p| discoverable(p) && country.is_none_or(|c| p.country.eq_ignore_ascii_case(c)))
        .filter_map(|p| {
            let overlap = categories
                .iter()
                .filter(|c| p.categories.iter().any(|pc| pc.eq_ignore_ascii_case(c)))
                .count();
            if overlap == 0 || categories.is_empty() {
                return None;
            }
            let category_score = overlap as f64 / categories.len() as f64;
            let score = 0.7 * category_score + 0.3 * (p.rating / 5.0);
            Some((p.id, score))
        })
        .collect();
    hits.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    hits
}

/// RFx document type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RfxType {
    Rfi,
    Rfp,
    Rfq,
}

/// Lifecycle state of a sourcing event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RfxStatus {
    Draft,
    Published,
    Closed,
    Awarded,
    Cancelled,
}

/// Allowed transitions of a sourcing event.
pub fn is_valid_rfx_transition(current: RfxStatus, target: RfxStatus) -> bool {
    matches!(
        (current, target),
        (RfxStatus::Draft, RfxStatus::Published)
            | (RfxStatus::Draft, RfxStatus::Cancelled)
            | (RfxStatus::Published, RfxStatus::Closed)
            | (RfxStatus::Published, RfxStatus::Cancelled)
            | (RfxStatus::Closed, RfxStatus::Awarded)
    )
}

/// A sourcing event (RFI/RFP/RFQ).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rfx {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub title: String,
    pub rfx_type: RfxType,
    pub status: RfxStatus,
    pub closes_at: DateTime<Utc>,
}

/// A bid submitted on a sourcing event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfxBid {
    pub id: Uuid,
    pub rfx_id: Uuid,
    pub supplier_id: Uuid,
    pub price: Decimal,
    pub technical_score: f64,
}

/// Score one bid 0..100: 50% price competitiveness against the budget ceiling,
/// 50% the buyer's technical evaluation.
pub fn score_rfx_bid(bid: &RfxBid, ceiling: Decimal) -> f64 {
    if ceiling <= Decimal::ZERO {
        return 0.0;
    }
    let price_ratio = (bid.price / ceiling)
        .to_string()
        .parse::<f64>()
        .unwrap_or(f64::MAX);
    let price_component = (1.0 - price_ratio.clamp(0.0, 1.0)) * 50.0;
    price_component + (bid.technical_score.clamp(0.0, 100.0) * 0.5)
}

/// Award a closed sourcing event to the highest-scoring bid.
pub fn award_rfx(bids: &[RfxBid], ceiling: Decimal) -> Option<Uuid> {
    bids.iter()
        .max_by(|a, b| {
            score_rfx_bid(a, ceiling)
                .partial_cmp(&score_rfx_bid(b, ceiling))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|b| b.supplier_id)
}

/// One sealed-bid entry in a reverse auction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuctionBid {
    pub id: Uuid,
    pub supplier_id: Uuid,
    pub price: Decimal,
}

/// Reverse-auction leader update: a challenger leads only on a strictly lower
/// price; ties keep the incumbent.
pub fn auction_leader(current: Option<&AuctionBid>, challenger: AuctionBid) -> AuctionBid {
    match current {
        Some(c) if challenger.price < c.price => challenger,
        Some(c) => c.clone(),
        None => challenger,
    }
}

#[cfg(test)]
mod bl4668_sourcing_tests {
    use super::*;

    fn profile(
        name: &str,
        country: &str,
        cats: &[&str],
        rating: f64,
        status: SupplierRegistrationStatus,
    ) -> SupplierProfile {
        SupplierProfile {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            legal_name: name.into(),
            tax_id: "ABCD1234".into(),
            country: country.into(),
            categories: cats.iter().map(|s| s.to_string()).collect(),
            rating,
            status,
        }
    }

    #[test]
    fn bl4668_supplier_registration_field_errors() {
        let mut p = profile(
            "Acme Ltd",
            "IN",
            &["steel"],
            4.0,
            SupplierRegistrationStatus::Applied,
        );
        assert!(validate_supplier_registration(&p).is_ok());
        p.legal_name = " ".into();
        assert_eq!(
            validate_supplier_registration(&p).unwrap_err().field,
            "legal_name"
        );
        p.legal_name = "Acme Ltd".into();
        p.tax_id = "AB1".into();
        assert_eq!(
            validate_supplier_registration(&p).unwrap_err().field,
            "tax_id"
        );
        p.tax_id = "ABCD1234".into();
        p.categories = vec![];
        assert_eq!(
            validate_supplier_registration(&p).unwrap_err().field,
            "categories"
        );
    }

    #[test]
    fn bl4668_discovery_ranks_category_overlap_first_and_skips_unapproved() {
        let strong = profile(
            "Strong",
            "IN",
            &["steel", "alloys"],
            3.0,
            SupplierRegistrationStatus::Approved,
        );
        let weak = profile(
            "Weak",
            "IN",
            &["steel"],
            5.0,
            SupplierRegistrationStatus::Approved,
        );
        let blocked = profile(
            "Blocked",
            "IN",
            &["steel", "alloys"],
            5.0,
            SupplierRegistrationStatus::Blocked,
        );
        let abroad = profile(
            "Abroad",
            "DE",
            &["steel", "alloys"],
            5.0,
            SupplierRegistrationStatus::Approved,
        );
        let profiles = vec![strong, weak, blocked, abroad];
        let hits = discover_suppliers(&profiles, &["steel", "alloys"], Some("IN"));
        assert_eq!(hits.len(), 2);
        assert!(
            hits[0].1 > hits[1].1,
            "full category overlap outranks rating alone"
        );
    }

    #[test]
    fn bl4668_rfx_lifecycle_transitions() {
        assert!(is_valid_rfx_transition(
            RfxStatus::Draft,
            RfxStatus::Published
        ));
        assert!(is_valid_rfx_transition(
            RfxStatus::Published,
            RfxStatus::Closed
        ));
        assert!(is_valid_rfx_transition(
            RfxStatus::Closed,
            RfxStatus::Awarded
        ));
        assert!(!is_valid_rfx_transition(
            RfxStatus::Draft,
            RfxStatus::Awarded
        ));
        assert!(!is_valid_rfx_transition(
            RfxStatus::Awarded,
            RfxStatus::Published
        ));
        assert!(is_valid_rfx_transition(
            RfxStatus::Published,
            RfxStatus::Cancelled
        ));
    }

    #[test]
    fn bl4668_award_goes_to_best_scoring_bid() {
        let rfx = Uuid::new_v4();
        let cheap_bad = RfxBid {
            id: Uuid::new_v4(),
            rfx_id: rfx,
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(80, 3),
            technical_score: 20.0,
        };
        let balanced = RfxBid {
            id: Uuid::new_v4(),
            rfx_id: rfx,
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(95, 3),
            technical_score: 90.0,
        };
        let expensive = RfxBid {
            id: Uuid::new_v4(),
            rfx_id: rfx,
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(120, 3),
            technical_score: 90.0,
        };
        let ceiling = Decimal::new(100, 3);
        let balanced_id = balanced.supplier_id;
        let winner = award_rfx(&[cheap_bad, balanced, expensive], ceiling).unwrap();
        assert_eq!(
            winner, balanced_id,
            "balanced bid beats cheap-but-poor and over-ceiling bids"
        );
    }

    #[test]
    fn bl4668_auction_leader_requires_strictly_lower_price() {
        let incumbent = AuctionBid {
            id: Uuid::new_v4(),
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(500, 2),
        };
        let tie = AuctionBid {
            id: Uuid::new_v4(),
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(500, 2),
        };
        let lower = AuctionBid {
            id: Uuid::new_v4(),
            supplier_id: Uuid::new_v4(),
            price: Decimal::new(490, 2),
        };
        assert_eq!(
            auction_leader(Some(&incumbent), tie).supplier_id,
            incumbent.supplier_id,
            "tie keeps incumbent"
        );
        assert_eq!(
            auction_leader(Some(&incumbent), lower.clone()).supplier_id,
            lower.supplier_id
        );
        let first = auction_leader(None, lower);
        assert_eq!(first.price, Decimal::new(490, 2));
    }
}

// ---------------------------------------------------------------------------
// BL4670 — Row #37: Service analytics (CSAT, resolution time)
// Rows #38/#39: Einstein case classification and reply recommendations
// ---------------------------------------------------------------------------

/// One closed service case feeding the analytics roll-up.
#[derive(Debug, Clone)]
pub struct ServiceCaseMetric {
    pub case_id: Uuid,
    pub csat: Option<f64>,
    pub reopened: bool,
    pub opened_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

/// CSAT / resolution-time roll-up over closed cases.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceAnalyticsSummary {
    pub case_count: usize,
    pub resolved_count: usize,
    pub reopened_count: usize,
    pub avg_csat: Option<f64>,
    pub avg_resolution_hours: Option<f64>,
}

/// Aggregate service analytics. CSAT averages only rated cases; resolution
/// time averages only cases with a resolved timestamp.
pub fn service_analytics_summary(cases: &[ServiceCaseMetric]) -> ServiceAnalyticsSummary {
    let resolved: Vec<&ServiceCaseMetric> =
        cases.iter().filter(|c| c.resolved_at.is_some()).collect();
    let csats: Vec<f64> = cases.iter().filter_map(|c| c.csat).collect();
    let hours: Vec<f64> = resolved
        .iter()
        .filter_map(|c| {
            let opened = c.opened_at;
            let closed = c.resolved_at?;
            Some((closed - opened).num_minutes() as f64 / 60.0)
        })
        .collect();
    let avg = |v: &[f64]| {
        if v.is_empty() {
            None
        } else {
            Some(v.iter().sum::<f64>() / v.len() as f64)
        }
    };
    ServiceAnalyticsSummary {
        case_count: cases.len(),
        resolved_count: resolved.len(),
        reopened_count: cases.iter().filter(|c| c.reopened).count(),
        avg_csat: avg(&csats),
        avg_resolution_hours: avg(&hours),
    }
}

/// Case categories used by auto-classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseCategory {
    Billing,
    Technical,
    Shipping,
    Account,
    General,
}

/// A keyword rule for auto-categorising a case.
const CASE_CATEGORY_RULES: &[(&str, &[&str])] = &[
    (
        "billing",
        &["invoice", "charge", "refund", "billing", "payment", "price"],
    ),
    (
        "technical",
        &["error", "crash", "bug", "not working", "broken", "timeout"],
    ),
    (
        "shipping",
        &[
            "delivery", "shipment", "tracking", "parcel", "shipping", "courier",
        ],
    ),
    (
        "account",
        &[
            "password", "login", "account", "sign in", "access", "locked",
        ],
    ),
];

/// Einstein-style auto-classification: keyword rules score category matches;
/// confidence is the winning score share of all matches (rules-only, no hit
/// means General with low confidence).
pub fn classify_case(subject: &str, description: &str) -> (CaseCategory, f64) {
    let text = format!("{} {}", subject, description).to_lowercase();
    let mut scores: Vec<(CaseCategory, f64)> = Vec::new();
    for (name, words) in CASE_CATEGORY_RULES {
        let hits = words.iter().filter(|w| text.contains(*w)).count() as f64;
        if hits > 0.0 {
            let cat = match *name {
                "billing" => CaseCategory::Billing,
                "technical" => CaseCategory::Technical,
                "shipping" => CaseCategory::Shipping,
                _ => CaseCategory::Account,
            };
            scores.push((cat, hits));
        }
    }
    let total: f64 = scores.iter().map(|(_, s)| *s).sum();
    if scores.is_empty() {
        return (CaseCategory::General, 0.1);
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (cat, top) = scores[0];
    let confidence = if total > 0.0 { top / total } else { 0.0 };
    (cat, confidence.clamp(0.0, 1.0))
}

/// Einstein-style reply recommendation: ranked canned responses for a case
/// category and its sentiment (-1..1). Negative sentiment gets an apology
/// first; billing cases get an escalation path.
pub fn recommend_replies(category: CaseCategory, sentiment: f64) -> Vec<&'static str> {
    let mut replies: Vec<&'static str> = Vec::new();
    if sentiment < -0.3 {
        replies.push("We are sorry about the trouble — we are looking into it right away.");
    }
    match category {
        CaseCategory::Billing => {
            replies.push("Could you share the invoice number so we can check the charge?");
            replies.push("I can raise this with our billing team for a detailed breakdown.");
        }
        CaseCategory::Technical => {
            replies.push("Could you tell us the exact error message and when it appears?");
            replies.push("Please try a fresh sign-in; if it persists we will investigate.");
        }
        CaseCategory::Shipping => {
            replies.push("Here is your current tracking link — the parcel is on the way.");
        }
        CaseCategory::Account => {
            replies
                .push("Use password reset on the sign-in page; that unlocks most access issues.");
        }
        CaseCategory::General => {
            replies.push("Thanks for reaching out — how can we help further?");
        }
    }
    if sentiment > 0.3 {
        replies.push("Great to hear — thanks for the kind words!");
    }
    replies
}

#[cfg(test)]
mod bl4670_service_analytics_tests {
    use super::*;
    use chrono::TimeZone;

    fn case(csat: Option<f64>, hours: Option<f64>, reopened: bool) -> ServiceCaseMetric {
        let opened = Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        ServiceCaseMetric {
            case_id: Uuid::new_v4(),
            csat,
            reopened,
            opened_at: opened,
            resolved_at: hours.map(|h| opened + chrono::Duration::minutes((h * 60.0) as i64)),
        }
    }

    #[test]
    fn bl4670_service_analytics_averages() {
        let cases = vec![
            case(Some(4.5), Some(2.0), false),
            case(Some(3.5), Some(4.0), true),
            case(None, Some(3.0), false),
            case(Some(5.0), None, false),
        ];
        let s = service_analytics_summary(&cases);
        assert_eq!(s.case_count, 4);
        assert_eq!(s.resolved_count, 3);
        assert_eq!(s.reopened_count, 1);
        assert!((s.avg_csat.unwrap() - 13.0 / 3.0).abs() < 1e-9);
        assert!((s.avg_resolution_hours.unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn bl4670_empty_cases_give_none_averages() {
        let s = service_analytics_summary(&[]);
        assert_eq!(s.avg_csat, None);
        assert_eq!(s.avg_resolution_hours, None);
        assert_eq!(s.case_count, 0);
    }

    #[test]
    fn bl4670_case_classification_by_keywords() {
        let (cat, conf) = classify_case("Refund needed", "I was charged twice on my invoice");
        assert_eq!(cat, CaseCategory::Billing);
        assert!(
            conf > 0.5,
            "multiple billing hits give high confidence: {conf}"
        );
        let (cat, _) = classify_case("App crash", "the app shows error 500 and then it is broken");
        assert_eq!(cat, CaseCategory::Technical);
        let (cat, conf) = classify_case("Hello", "just saying hi");
        assert_eq!(cat, CaseCategory::General);
        assert!(conf < 0.5);
    }

    #[test]
    fn bl4670_reply_recommendations_ranked_by_sentiment() {
        let angry = recommend_replies(CaseCategory::Billing, -0.8);
        assert!(
            angry[0].starts_with("We are sorry"),
            "angry case leads with apology"
        );
        assert!(angry.len() >= 3);
        let calm = recommend_replies(CaseCategory::Shipping, 0.0);
        assert!(calm.iter().all(|r| !r.starts_with("We are sorry")));
        let happy = recommend_replies(CaseCategory::General, 0.9);
        assert_eq!(
            happy.last().unwrap(),
            &"Great to hear — thanks for the kind words!"
        );
    }
}

// ===========================================================================
// BL4680 COVERAGE rows 107, 111, 319, 320, 321: datasets (ETL prep),
// data connectors, cubes (InfoProviders), ETL transformations and
// analysis queries — pure business logic over the existing models.
// ===========================================================================

// ---------------------------------------------------------------------------
// Row 111: Data connectors (external sources)
// ---------------------------------------------------------------------------

/// The kind of external source a data connector points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    Postgres,
    Csv,
    S3,
    Rest,
}

impl ConnectorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Csv => "csv",
            Self::S3 => "s3",
            Self::Rest => "rest",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "postgres" => Some(Self::Postgres),
            "csv" => Some(Self::Csv),
            "s3" => Some(Self::S3),
            "rest" => Some(Self::Rest),
            _ => None,
        }
    }
}

/// A registered external data source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConnector {
    pub tenant_id: Uuid,
    pub name: String,
    pub kind: ConnectorKind,
    /// Kind-specific connection parameters (host, bucket, base_url, ...).
    pub connection_params: serde_json::Value,
    /// Reference (never the secret itself) into the credential store.
    pub credential_ref: Option<String>,
}

/// BL4680 row 111: validate a connector's connection parameters for its kind.
pub fn validate_connector_config(connector: &DataConnector) -> std::result::Result<(), String> {
    if connector.name.trim().is_empty() {
        return Err("connector name must not be empty".into());
    }
    let params = connector
        .connection_params
        .as_object()
        .ok_or_else(|| "connection_params must be a JSON object".to_string())?;
    let get_str = |key: &str| -> Option<&str> {
        params
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
    };
    if let Some(cr) = connector.credential_ref.as_deref() {
        if cr.trim().is_empty() {
            return Err("credential_ref, when set, must not be empty".into());
        }
    }
    match connector.kind {
        ConnectorKind::Postgres => {
            for key in ["host", "database"] {
                if get_str(key).is_none() {
                    return Err(format!("postgres connector requires non-empty '{key}'"));
                }
            }
            match params.get("port") {
                None => Ok(()),
                Some(v) => match v.as_u64() {
                    Some(p) if p > 0 && p <= 65535 => Ok(()),
                    _ => Err("postgres connector 'port' must be 1..=65535".into()),
                },
            }
        }
        ConnectorKind::Csv => {
            if get_str("path").is_none() {
                return Err("csv connector requires non-empty 'path'".into());
            }
            Ok(())
        }
        ConnectorKind::S3 => {
            for key in ["bucket", "region"] {
                if get_str(key).is_none() {
                    return Err(format!("s3 connector requires non-empty '{key}'"));
                }
            }
            Ok(())
        }
        ConnectorKind::Rest => {
            if get_str("base_url").is_none() {
                return Err("rest connector requires non-empty 'base_url'".into());
            }
            let base = get_str("base_url").unwrap();
            if !(base.starts_with("http://") || base.starts_with("https://")) {
                return Err("rest connector 'base_url' must be an http(s) URL".into());
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Row 319: Data warehousing — InfoProviders / cubes
// ---------------------------------------------------------------------------

/// A cube dimension, mapped from a semantic dimension column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CubeDimension {
    pub name: String,
    pub column: String,
}

/// A cube measure with its aggregation, mapped from a semantic measure column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CubeMeasure {
    pub name: String,
    pub column: String,
    pub aggregate_fn: AggregateFn,
}

/// An InfoProvider-style cube over an analytics dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cube {
    pub tenant_id: Uuid,
    pub name: String,
    pub source_dataset: String,
    pub dimensions: Vec<CubeDimension>,
    pub measures: Vec<CubeMeasure>,
}

/// BL4680 row 319: build a cube from a dataset's semantic columns, checking
/// that dimension and measure names are unique and non-empty.
pub fn build_cube(
    tenant_id: Uuid,
    name: &str,
    source_dataset: &str,
    columns: &[SemanticColumn],
) -> Result<Cube> {
    if name.trim().is_empty() {
        return Err(AnalyticsError::Validation(
            "cube name must not be empty".into(),
        ));
    }
    let mut dimensions = Vec::new();
    let mut measures = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for c in columns {
        if c.semantic_name.trim().is_empty() {
            return Err(AnalyticsError::Validation(
                "semantic column names must not be empty".into(),
            ));
        }
        if !seen.insert(c.semantic_name.as_str()) {
            return Err(AnalyticsError::Validation(format!(
                "duplicate column name '{}' in cube",
                c.semantic_name
            )));
        }
        match c.column_type {
            ColumnType::Dimension | ColumnType::Timestamp => {
                dimensions.push(CubeDimension {
                    name: c.semantic_name.clone(),
                    column: c.physical_name.clone(),
                });
            }
            ColumnType::Measure => {
                let aggregate_fn = c.aggregate_fn.ok_or_else(|| {
                    AnalyticsError::Validation(format!(
                        "measure '{}' has no aggregate_fn",
                        c.semantic_name
                    ))
                })?;
                measures.push(CubeMeasure {
                    name: c.semantic_name.clone(),
                    column: c.physical_name.clone(),
                    aggregate_fn,
                });
            }
        }
    }
    Ok(Cube {
        tenant_id,
        name: name.to_string(),
        source_dataset: source_dataset.to_string(),
        dimensions,
        measures,
    })
}

// ---------------------------------------------------------------------------
// Row 320: ETL / data transformation
// ---------------------------------------------------------------------------

/// One step in an in-memory ETL transformation pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum TransformStep {
    /// Keep only rows where `field op value` holds.
    Filter {
        field: String,
        operator: String,
        value: serde_json::Value,
    },
    /// Rename or copy `from` into `to` on every row.
    Map { from: String, to: String },
    /// Inner-join rows with `right_rows` where left `on` equals right `right_on`.
    Join {
        on: String,
        right_on: String,
        right_rows: Vec<serde_json::Map<String, serde_json::Value>>,
        /// Columns from the right side to carry over (empty = all).
        right_columns: Vec<String>,
    },
    /// Group rows by `group_by` and aggregate `measure` with `aggregate_fn`.
    Aggregate {
        group_by: Vec<String>,
        measure: String,
        aggregate_fn: AggregateFn,
    },
}

fn row_get_number(row: &serde_json::Map<String, serde_json::Value>, field: &str) -> Option<f64> {
    row.get(field).and_then(|v| v.as_f64())
}

fn filter_matches(
    row: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    operator: &str,
    value: &serde_json::Value,
) -> bool {
    let row_val = match row.get(field) {
        Some(v) => v,
        None => return false,
    };
    match operator {
        "eq" | "=" => row_val == value,
        "ne" | "!=" => row_val != value,
        "gt" | ">" => row_get_number(row, field)
            .zip(value.as_f64())
            .map(|(a, b)| a > b)
            .unwrap_or(false),
        "gte" | ">=" => row_get_number(row, field)
            .zip(value.as_f64())
            .map(|(a, b)| a >= b)
            .unwrap_or(false),
        "lt" | "<" => row_get_number(row, field)
            .zip(value.as_f64())
            .map(|(a, b)| a < b)
            .unwrap_or(false),
        "lte" | "<=" => row_get_number(row, field)
            .zip(value.as_f64())
            .map(|(a, b)| a <= b)
            .unwrap_or(false),
        _ => false,
    }
}

/// BL4680 row 320: apply a sequence of transformation steps to in-memory rows.
pub fn apply_transformation(
    rows: Vec<serde_json::Map<String, serde_json::Value>>,
    steps: &[TransformStep],
) -> Result<Vec<serde_json::Map<String, serde_json::Value>>> {
    let mut current = rows;
    for step in steps {
        match step {
            TransformStep::Filter {
                field,
                operator,
                value,
            } => {
                if operator_is_unknown(operator) {
                    return Err(AnalyticsError::Validation(format!(
                        "unsupported filter operator '{}'",
                        operator
                    )));
                }
                current.retain(|row| filter_matches(row, field, operator, value));
            }
            TransformStep::Map { from, to } => {
                for row in current.iter_mut() {
                    if let Some(v) = row.get(from).cloned() {
                        row.insert(to.clone(), v);
                    }
                }
            }
            TransformStep::Join {
                on,
                right_on,
                right_rows,
                right_columns,
            } => {
                let mut joined = Vec::with_capacity(current.len());
                for row in current.drain(..) {
                    let left = row.get(on);
                    for right in right_rows {
                        if left.is_some() && right.get(right_on) == left {
                            let mut merged = row.clone();
                            let cols: Vec<&String> = if right_columns.is_empty() {
                                right.keys().collect()
                            } else {
                                right_columns.iter().collect()
                            };
                            for col in cols {
                                if let Some(v) = right.get(col) {
                                    merged.insert(col.clone(), v.clone());
                                }
                            }
                            joined.push(merged);
                        }
                    }
                }
                current = joined;
            }
            TransformStep::Aggregate {
                group_by,
                measure,
                aggregate_fn,
            } => {
                let mut groups: std::collections::HashMap<Vec<serde_json::Value>, Vec<f64>> =
                    std::collections::HashMap::new();
                for row in current.iter() {
                    let key: Vec<serde_json::Value> = group_by
                        .iter()
                        .map(|g| row.get(g).cloned().unwrap_or(serde_json::Value::Null))
                        .collect();
                    if let Some(n) = row_get_number(row, measure) {
                        groups.entry(key).or_default().push(n);
                    }
                }
                let mut out = Vec::with_capacity(groups.len());
                for (key, values) in groups {
                    let mut row = serde_json::Map::new();
                    for (i, g) in group_by.iter().enumerate() {
                        row.insert(g.clone(), key[i].clone());
                    }
                    let agg = match aggregate_fn {
                        AggregateFn::Sum => values.iter().sum::<f64>(),
                        AggregateFn::Avg if !values.is_empty() => {
                            values.iter().sum::<f64>() / values.len() as f64
                        }
                        AggregateFn::Avg => 0.0,
                        AggregateFn::Count => values.len() as f64,
                        AggregateFn::Min => values.iter().cloned().fold(f64::INFINITY, f64::min),
                        AggregateFn::Max => {
                            values.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                        }
                    };
                    row.insert(
                        measure.clone(),
                        serde_json::Value::Number(
                            serde_json::Number::from_f64(agg)
                                .unwrap_or_else(|| serde_json::Number::from(0)),
                        ),
                    );
                    out.push(row);
                }
                current = out;
            }
        }
    }
    Ok(current)
}

fn operator_is_unknown(op: &str) -> bool {
    !matches!(
        op,
        "eq" | "=" | "ne" | "!=" | "gt" | ">" | "gte" | ">=" | "lt" | "<" | "lte" | "<="
    )
}

// ---------------------------------------------------------------------------
// Row 321: BEx / Analysis queries over a cube
// ---------------------------------------------------------------------------

/// An analysis query against a cube (BEx/Analysis style).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisQuery {
    pub cube_name: String,
    pub dimensions: Vec<String>,
    pub filters: Vec<FilterCondition>,
    /// Extra dimensions drilled into beyond `dimensions`.
    pub drilldown: Vec<String>,
}

/// One aggregated cell of an analysis query result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisCell {
    pub dims: serde_json::Map<String, serde_json::Value>,
    pub measures: serde_json::Map<String, serde_json::Value>,
}

/// BL4680 row 321: run an analysis query over raw fact rows for a cube,
/// returning aggregated cells grouped by the query's dimensions + drilldown.
pub fn run_analysis_query(
    cube: &Cube,
    fact_rows: &[serde_json::Map<String, serde_json::Value>],
    query: &AnalysisQuery,
) -> Result<Vec<AnalysisCell>> {
    if query.cube_name != cube.name {
        return Err(AnalyticsError::Semantic(format!(
            "query targets cube '{}' but this cube is '{}'",
            query.cube_name, cube.name
        )));
    }
    let group_dims: Vec<&CubeDimension> = {
        let mut dims = Vec::new();
        for name in query.dimensions.iter().chain(query.drilldown.iter()) {
            let dim = cube
                .dimensions
                .iter()
                .find(|d| d.name == *name)
                .ok_or_else(|| {
                    AnalyticsError::Semantic(format!(
                        "unknown dimension '{}' in cube '{}'",
                        name, cube.name
                    ))
                })?;
            dims.push(dim);
        }
        dims
    };

    // Filter fact rows first.
    let filtered: Vec<&serde_json::Map<String, serde_json::Value>> = fact_rows
        .iter()
        .filter(|row| {
            query
                .filters
                .iter()
                .all(|f| filter_matches(row, &f.field, &f.operator, &f.value))
        })
        .collect();

    // Group and aggregate: one value list per measure per group.
    let mut groups: std::collections::HashMap<Vec<serde_json::Value>, Vec<Vec<f64>>> =
        std::collections::HashMap::new();
    for row in &filtered {
        let key: Vec<serde_json::Value> = group_dims
            .iter()
            .map(|d| {
                row.get(&d.column)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null)
            })
            .collect();
        let entry = groups
            .entry(key)
            .or_insert_with(|| vec![Vec::new(); cube.measures.len()]);
        for (i, m) in cube.measures.iter().enumerate() {
            if let Some(n) = row_get_number(row, &m.column) {
                entry[i].push(n);
            }
        }
    }

    let mut cells = Vec::with_capacity(groups.len());
    for (key, per_measure) in groups {
        let mut dims_map = serde_json::Map::new();
        for (i, d) in group_dims.iter().enumerate() {
            dims_map.insert(d.name.clone(), key[i].clone());
        }
        let mut measures_map = serde_json::Map::new();
        for (i, m) in cube.measures.iter().enumerate() {
            let slice = &per_measure[i];
            let agg = match m.aggregate_fn {
                AggregateFn::Sum => slice.iter().sum::<f64>(),
                AggregateFn::Avg if !slice.is_empty() => {
                    slice.iter().sum::<f64>() / slice.len() as f64
                }
                AggregateFn::Avg => 0.0,
                AggregateFn::Count => slice.len() as f64,
                AggregateFn::Min if !slice.is_empty() => {
                    slice.iter().cloned().fold(f64::INFINITY, f64::min)
                }
                AggregateFn::Min => 0.0,
                AggregateFn::Max if !slice.is_empty() => {
                    slice.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                }
                AggregateFn::Max => 0.0,
            };
            measures_map.insert(
                m.name.clone(),
                serde_json::Value::Number(
                    serde_json::Number::from_f64(agg)
                        .unwrap_or_else(|| serde_json::Number::from(0)),
                ),
            );
        }
        cells.push(AnalysisCell {
            dims: dims_map,
            measures: measures_map,
        });
    }
    Ok(cells)
}

// ---------------------------------------------------------------------------
// Row 107: Data lenses / datasets (ETL prep)
// ---------------------------------------------------------------------------

/// Input spec for preparing (materialising) a dataset from a source query.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub source_query: String,
    pub refresh_mode: RefreshMode,
    pub incremental_filter: Option<String>,
    pub columns: Vec<CreateSemanticColumnInput>,
}

/// A materialisation plan produced by [`prepare_dataset`]: the physical
/// store table, its DDL and the semantic columns to register.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetPlan {
    pub tenant_id: Uuid,
    pub name: String,
    pub store_table: String,
    pub column_ddls: Vec<String>,
    pub refresh_mode: RefreshMode,
    pub incremental_filter: Option<String>,
}

/// BL4680 row 107: validate a dataset spec and derive the materialisation
/// plan (physical table name plus column DDLs) for its store table.
pub fn prepare_dataset(spec: &DatasetSpec) -> Result<DatasetPlan> {
    if spec.name.trim().is_empty() {
        return Err(AnalyticsError::Validation("name must not be empty".into()));
    }
    if spec.source_query.trim().is_empty() {
        return Err(AnalyticsError::Validation(
            "source_query must not be empty".into(),
        ));
    }
    if spec.refresh_mode == RefreshMode::Incremental && spec.incremental_filter.is_none() {
        return Err(AnalyticsError::Validation(
            "incremental mode requires incremental_filter".into(),
        ));
    }
    if spec.columns.is_empty() {
        return Err(AnalyticsError::Validation(
            "dataset spec needs at least one column".into(),
        ));
    }
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut column_ddls = Vec::with_capacity(spec.columns.len());
    for c in &spec.columns {
        if c.physical_name.trim().is_empty() || c.semantic_name.trim().is_empty() {
            return Err(AnalyticsError::Validation(
                "column physical and semantic names must not be empty".into(),
            ));
        }
        if !seen.insert(c.physical_name.as_str()) {
            return Err(AnalyticsError::Validation(format!(
                "duplicate physical column '{}'",
                c.physical_name
            )));
        }
        if c.column_type == ColumnType::Measure && c.aggregate_fn.is_none() {
            return Err(AnalyticsError::Validation(
                "measure columns require an aggregate_fn".into(),
            ));
        }
        let sql_type = match c.data_type {
            DataType::Text => "TEXT",
            DataType::Numeric => "NUMERIC",
            DataType::Date => "DATE",
            DataType::Boolean => "BOOLEAN",
        };
        column_ddls.push(format!("{} {}", c.physical_name, sql_type));
    }
    Ok(DatasetPlan {
        tenant_id: spec.tenant_id,
        name: spec.name.clone(),
        // Deterministic physical table name per (tenant, dataset name):
        // a UUID v5 hash is unavailable (uuid built without the v5 feature),
        // so derive a short stable hex tag from a std hasher instead.
        store_table: format!("analytics_store_pending_{:016x}", {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            spec.tenant_id.hash(&mut h);
            spec.name.hash(&mut h);
            h.finish()
        }),
        column_ddls,
        refresh_mode: spec.refresh_mode,
        incremental_filter: spec.incremental_filter.clone(),
    })
}

#[cfg(test)]
mod bl4680_tests {
    use super::*;

    fn row(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    // ---- Row 111: data connectors -----------------------------------------

    fn connector(kind: ConnectorKind, params: serde_json::Value) -> DataConnector {
        DataConnector {
            tenant_id: Uuid::new_v4(),
            name: "ext_src".into(),
            kind,
            connection_params: params,
            credential_ref: Some("vault://creds/ext".into()),
        }
    }

    #[test]
    fn bl4680_connector_postgres_config_valid() {
        let c = connector(
            ConnectorKind::Postgres,
            serde_json::json!({"host": "db.example.com", "port": 5432, "database": "sales"}),
        );
        assert!(validate_connector_config(&c).is_ok());
    }

    #[test]
    fn bl4680_connector_postgres_requires_host_and_database() {
        let mut c = connector(
            ConnectorKind::Postgres,
            serde_json::json!({"database": "sales"}),
        );
        assert!(validate_connector_config(&c).unwrap_err().contains("host"));
        c.connection_params = serde_json::json!({"host": "h", "port": 99999, "database": "d"});
        assert!(validate_connector_config(&c).unwrap_err().contains("port"));
    }

    #[test]
    fn bl4680_connector_s3_and_rest_configs() {
        let s3 = connector(
            ConnectorKind::S3,
            serde_json::json!({"bucket": "b", "region": "eu-west-1"}),
        );
        assert!(validate_connector_config(&s3).is_ok());
        let bad_s3 = connector(ConnectorKind::S3, serde_json::json!({"bucket": "b"}));
        assert!(validate_connector_config(&bad_s3)
            .unwrap_err()
            .contains("region"));

        let rest = connector(
            ConnectorKind::Rest,
            serde_json::json!({"base_url": "https://api.example.com"}),
        );
        assert!(validate_connector_config(&rest).is_ok());
        let bad_rest = connector(
            ConnectorKind::Rest,
            serde_json::json!({"base_url": "ftp://api.example.com"}),
        );
        assert!(validate_connector_config(&bad_rest)
            .unwrap_err()
            .contains("http"));
    }

    #[test]
    fn bl4680_connector_csv_and_empty_credential_ref_rejected() {
        let csv = connector(
            ConnectorKind::Csv,
            serde_json::json!({"path": "/data/export.csv"}),
        );
        assert!(validate_connector_config(&csv).is_ok());
        let mut bad = connector(ConnectorKind::Csv, serde_json::json!({}));
        assert!(validate_connector_config(&bad)
            .unwrap_err()
            .contains("path"));
        bad.credential_ref = Some("  ".into());
        assert!(validate_connector_config(&bad)
            .unwrap_err()
            .contains("credential_ref"));
    }

    // ---- Row 319: cubes ----------------------------------------------------

    fn sample_columns() -> Vec<SemanticColumn> {
        vec![
            SemanticColumn {
                id: Uuid::new_v4(),
                dataset_id: Uuid::new_v4(),
                physical_name: "region".into(),
                semantic_name: "Region".into(),
                column_type: ColumnType::Dimension,
                data_type: DataType::Text,
                aggregate_fn: None,
                description: None,
            },
            SemanticColumn {
                id: Uuid::new_v4(),
                dataset_id: Uuid::new_v4(),
                physical_name: "amount".into(),
                semantic_name: "Revenue".into(),
                column_type: ColumnType::Measure,
                data_type: DataType::Numeric,
                aggregate_fn: Some(AggregateFn::Sum),
                description: None,
            },
        ]
    }

    #[test]
    fn bl4680_build_cube_maps_dimensions_and_measures() {
        let tenant = Uuid::new_v4();
        let cube = build_cube(tenant, "sales_cube", "sales_summary", &sample_columns()).unwrap();
        assert_eq!(cube.tenant_id, tenant);
        assert_eq!(cube.dimensions.len(), 1);
        assert_eq!(cube.dimensions[0].name, "Region");
        assert_eq!(cube.measures.len(), 1);
        assert_eq!(cube.measures[0].aggregate_fn, AggregateFn::Sum);
        assert_eq!(cube.source_dataset, "sales_summary");
    }

    #[test]
    fn bl4680_build_cube_rejects_empty_name_and_duplicates() {
        let tenant = Uuid::new_v4();
        assert!(build_cube(tenant, " ", "ds", &sample_columns()).is_err());
        let mut cols = sample_columns();
        let mut dup = cols[0].clone();
        dup.physical_name = "region2".into();
        cols.push(dup);
        let err = build_cube(tenant, "cube", "ds", &cols).unwrap_err();
        assert!(err.to_string().contains("duplicate"));
    }

    #[test]
    fn bl4680_build_cube_requires_measure_aggregate() {
        let mut cols = sample_columns();
        cols[1].aggregate_fn = None;
        let err = build_cube(Uuid::new_v4(), "cube", "ds", &cols).unwrap_err();
        assert!(err.to_string().contains("aggregate_fn"));
    }

    // ---- Row 320: ETL transformations -------------------------------------

    #[test]
    fn bl4680_transform_filter_then_map() {
        let rows = vec![
            row(&[("region", "EMEA".into()), ("amount", 100.0.into())]),
            row(&[("region", "APAC".into()), ("amount", 250.0.into())]),
            row(&[("region", "EMEA".into()), ("amount", 50.0.into())]),
        ];
        let out = apply_transformation(
            rows,
            &[
                TransformStep::Filter {
                    field: "region".into(),
                    operator: "eq".into(),
                    value: "EMEA".into(),
                },
                TransformStep::Map {
                    from: "amount".into(),
                    to: "revenue".into(),
                },
            ],
        )
        .unwrap();
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|r| r.contains_key("revenue")));
    }

    #[test]
    fn bl4680_transform_join_enriches_rows() {
        let rows = vec![
            row(&[("region", "EMEA".into()), ("amount", 100.0.into())]),
            row(&[("region", "APAC".into()), ("amount", 250.0.into())]),
        ];
        let right = vec![row(&[("code", "EMEA".into()), ("manager", "Ann".into())])];
        let out = apply_transformation(
            rows,
            &[TransformStep::Join {
                on: "region".into(),
                right_on: "code".into(),
                right_rows: right,
                right_columns: vec!["manager".into()],
            }],
        )
        .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].get("manager"), Some(&serde_json::json!("Ann")));
    }

    #[test]
    fn bl4680_transform_aggregate_groups_and_sums() {
        let rows = vec![
            row(&[("region", "EMEA".into()), ("amount", 100.0.into())]),
            row(&[("region", "EMEA".into()), ("amount", 50.0.into())]),
            row(&[("region", "APAC".into()), ("amount", 250.0.into())]),
        ];
        let out = apply_transformation(
            rows,
            &[TransformStep::Aggregate {
                group_by: vec!["region".into()],
                measure: "amount".into(),
                aggregate_fn: AggregateFn::Sum,
            }],
        )
        .unwrap();
        assert_eq!(out.len(), 2);
        let emea = out.iter().find(|r| r["region"] == "EMEA").unwrap();
        assert_eq!(emea["amount"], serde_json::json!(150.0));
    }

    #[test]
    fn bl4680_transform_rejects_unknown_operator() {
        let rows = vec![row(&[("a", 1.0.into())])];
        let err = apply_transformation(
            rows,
            &[TransformStep::Filter {
                field: "a".into(),
                operator: "regex".into(),
                value: serde_json::json!(1),
            }],
        )
        .unwrap_err();
        assert!(err.to_string().contains("operator"));
    }

    // ---- Row 321: analysis queries ----------------------------------------

    fn fact_rows() -> Vec<serde_json::Map<String, serde_json::Value>> {
        vec![
            row(&[("region", "EMEA".into()), ("amount", 100.0.into())]),
            row(&[("region", "EMEA".into()), ("amount", 50.0.into())]),
            row(&[("region", "APAC".into()), ("amount", 250.0.into())]),
        ]
    }

    #[test]
    fn bl4680_analysis_query_aggregates_by_dimension() {
        let cube = build_cube(Uuid::new_v4(), "sales_cube", "ds", &sample_columns()).unwrap();
        let q = AnalysisQuery {
            cube_name: "sales_cube".into(),
            dimensions: vec!["Region".into()],
            filters: vec![],
            drilldown: vec![],
        };
        let cells = run_analysis_query(&cube, &fact_rows(), &q).unwrap();
        assert_eq!(cells.len(), 2);
        let emea = cells
            .iter()
            .find(|c| c.dims.get("Region") == Some(&serde_json::json!("EMEA")))
            .unwrap();
        assert_eq!(
            emea.measures.get("Revenue"),
            Some(&serde_json::json!(150.0))
        );
    }

    #[test]
    fn bl4680_analysis_query_applies_filters() {
        let cube = build_cube(Uuid::new_v4(), "sales_cube", "ds", &sample_columns()).unwrap();
        let q = AnalysisQuery {
            cube_name: "sales_cube".into(),
            dimensions: vec!["Region".into()],
            filters: vec![FilterCondition {
                field: "amount".into(),
                operator: "gte".into(),
                value: serde_json::json!(100),
            }],
            drilldown: vec![],
        };
        let cells = run_analysis_query(&cube, &fact_rows(), &q).unwrap();
        // Only the 100 (EMEA) and 250 (APAC) rows survive the filter.
        assert_eq!(cells.len(), 2);
        let apac = cells
            .iter()
            .find(|c| c.dims.get("Region") == Some(&serde_json::json!("APAC")))
            .unwrap();
        assert_eq!(
            apac.measures.get("Revenue"),
            Some(&serde_json::json!(250.0))
        );
    }

    #[test]
    fn bl4680_analysis_query_rejects_wrong_cube_and_unknown_dimension() {
        let cube = build_cube(Uuid::new_v4(), "sales_cube", "ds", &sample_columns()).unwrap();
        let q = AnalysisQuery {
            cube_name: "other_cube".into(),
            dimensions: vec!["Region".into()],
            filters: vec![],
            drilldown: vec![],
        };
        assert!(run_analysis_query(&cube, &fact_rows(), &q).is_err());
        let q2 = AnalysisQuery {
            cube_name: "sales_cube".into(),
            dimensions: vec!["Country".into()],
            filters: vec![],
            drilldown: vec![],
        };
        let err = run_analysis_query(&cube, &fact_rows(), &q2).unwrap_err();
        assert!(err.to_string().contains("Country"));
    }

    // ---- Row 107: prepare_dataset ------------------------------------------

    #[test]
    fn bl4680_prepare_dataset_builds_plan() {
        let spec = DatasetSpec {
            tenant_id: Uuid::new_v4(),
            name: "sales_summary".into(),
            source_query: "SELECT region, amount FROM sales".into(),
            refresh_mode: RefreshMode::Full,
            incremental_filter: None,
            columns: vec![
                CreateSemanticColumnInput {
                    physical_name: "region".into(),
                    semantic_name: "Region".into(),
                    column_type: ColumnType::Dimension,
                    data_type: DataType::Text,
                    aggregate_fn: None,
                    description: None,
                },
                CreateSemanticColumnInput {
                    physical_name: "amount".into(),
                    semantic_name: "Revenue".into(),
                    column_type: ColumnType::Measure,
                    data_type: DataType::Numeric,
                    aggregate_fn: Some(AggregateFn::Sum),
                    description: None,
                },
            ],
        };
        let plan = prepare_dataset(&spec).unwrap();
        assert!(plan.store_table.starts_with("analytics_store_pending_"));
        assert_eq!(
            plan.column_ddls,
            vec!["region TEXT".to_string(), "amount NUMERIC".to_string()]
        );
        assert_eq!(plan.refresh_mode, RefreshMode::Full);
        // Deterministic per (tenant, name).
        let plan2 = prepare_dataset(&spec).unwrap();
        assert_eq!(plan.store_table, plan2.store_table);
    }

    #[test]
    fn bl4680_prepare_dataset_validates_inputs() {
        let tenant = Uuid::new_v4();
        let col = CreateSemanticColumnInput {
            physical_name: "region".into(),
            semantic_name: "Region".into(),
            column_type: ColumnType::Dimension,
            data_type: DataType::Text,
            aggregate_fn: None,
            description: None,
        };
        let mut spec = DatasetSpec {
            tenant_id: tenant,
            name: String::new(),
            source_query: "SELECT 1".into(),
            refresh_mode: RefreshMode::Full,
            incremental_filter: None,
            columns: vec![col.clone()],
        };
        assert!(prepare_dataset(&spec).is_err());
        spec.name = "ds".into();
        spec.source_query = String::new();
        assert!(prepare_dataset(&spec).is_err());
        spec.source_query = "SELECT region FROM sales".into();
        spec.refresh_mode = RefreshMode::Incremental;
        assert!(prepare_dataset(&spec).is_err());
        spec.incremental_filter = Some("updated_at > prev_run".into());
        assert!(prepare_dataset(&spec).is_ok());
    }

    #[test]
    fn bl4680_prepare_dataset_rejects_duplicate_and_measureless_columns() {
        let spec = DatasetSpec {
            tenant_id: Uuid::new_v4(),
            name: "ds".into(),
            source_query: "SELECT a, b FROM t".into(),
            refresh_mode: RefreshMode::Full,
            incremental_filter: None,
            columns: vec![
                CreateSemanticColumnInput {
                    physical_name: "amount".into(),
                    semantic_name: "A".into(),
                    column_type: ColumnType::Measure,
                    data_type: DataType::Numeric,
                    aggregate_fn: Some(AggregateFn::Sum),
                    description: None,
                },
                CreateSemanticColumnInput {
                    physical_name: "amount".into(),
                    semantic_name: "B".into(),
                    column_type: ColumnType::Measure,
                    data_type: DataType::Numeric,
                    aggregate_fn: None,
                    description: None,
                },
            ],
        };
        let err = prepare_dataset(&spec).unwrap_err();
        assert!(err.to_string().contains("duplicate"));
        let mut spec2 = spec;
        spec2.columns[1].physical_name = "amount2".into();
        let err2 = prepare_dataset(&spec2).unwrap_err();
        assert!(err2.to_string().contains("aggregate_fn"));
    }
}

pub mod bl4671_intelligence;

pub use bl4671_intelligence::*;
