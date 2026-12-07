# BL4621: Analytics Store (CRM-Analytics / BW-style)

## Overview

A columnar analytics store that powers dashboards over large datasets. Source
data from operational tables is extracted nightly (full) or incrementally into
wide, tenant-scoped columnar tables optimised for aggregation. A semantic layer
maps business-friendly measure and dimension names to physical columns. A query
API executes parameterised queries against the store and returns tabular results
suitable for dashboard components. Security filters (tenant RLS + row-level
security predicates) are carried through every extract and query.

Parquet export is supported for offline analysis and archival.

## Data Model

All tables carry `tenant_id UUID NOT NULL` and are protected by RLS policies
that read `current_setting('app.tenant_id')`.

### `analytics_dataset`

Metadata for each analytical dataset (one per source object or join).

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | gen_random_uuid() |
| tenant_id | UUID NOT NULL | RLS |
| name | TEXT NOT NULL | unique within tenant |
| source_query | TEXT NOT NULL | SQL template with $1 = tenant_id |
| refresh_mode | TEXT NOT NULL | 'full' or 'incremental' |
| incremental_filter | TEXT | WHERE clause fragment for incremental mode |
| last_refreshed_at | TIMESTAMPTZ | null if never refreshed |
| created_at | TIMESTAMPTZ | default now() |
| updated_at | TIMESTAMPTZ | default now() |

### `analytics_column`

Semantic-layer metadata mapping business names to physical columns.

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | gen_random_uuid() |
| dataset_id | UUID FK | references analytics_dataset(id) ON DELETE CASCADE |
| physical_name | TEXT NOT NULL | column name in the materialised table |
| semantic_name | TEXT NOT NULL | business-friendly name |
| column_type | TEXT NOT NULL | 'dimension', 'measure', 'timestamp' |
| data_type | TEXT NOT NULL | 'text', 'numeric', 'date', 'boolean' |
| aggregate_fn | TEXT | 'sum', 'avg', 'count', 'min', 'max' (measures only) |
| description | TEXT | optional documentation |

### `analytics_store_<dataset_id>` (dynamic)

Each dataset gets its own materialised table named
`analytics_store_<dataset_id_hex>` with columns matching the dataset's
`analytics_column` definitions plus `tenant_id` and `_extracted_at`. These
tables are created and truncated by the extract engine.

### `analytics_query_log`

Audit trail for executed queries.

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | gen_random_uuid() |
| tenant_id | UUID NOT NULL | RLS |
| dataset_id | UUID FK | references analytics_dataset(id) |
| query_json | JSONB NOT NULL | serialised AnalyticsQuery |
| row_count | INT | rows returned |
| duration_ms | INT | execution time |
| executed_by | UUID | user id |
| executed_at | TIMESTAMPTZ | default now() |

## Extract Engine

### Full Refresh
1. Truncate the materialised table.
2. Execute `source_query` with tenant_id bound.
3. INSERT INTO the materialised table from the result set.
4. Update `last_refreshed_at`.

### Incremental Refresh
1. Execute `source_query` appended with `WHERE <incremental_filter>`.
2. UPSERT into the materialised table (ON CONFLICT DO UPDATE).
3. Update `last_refreshed_at`.

Both modes run inside a single transaction so partial failures roll back.

## Semantic Layer

The semantic layer translates business-friendly queries into physical SQL:
- **Dimensions** become GROUP BY columns.
- **Measures** become aggregate expressions using their configured `aggregate_fn`.
- **Filters** map semantic names to physical column names before binding.
- **Security filters** are always appended (tenant_id = current tenant).

## Query API

```rust
pub struct AnalyticsQuery {
    pub dataset_name: String,
    pub dimensions: Vec<String>,      // semantic dimension names
    pub measures: Vec<String>,        // semantic measure names
    pub filters: Vec<FilterCondition>, // semantic filter conditions
    pub order_by: Vec<SortClause>,
    pub limit: Option<i32>,
}

pub async fn execute_analytics_query(
    pool: &PgPool,
    tenant_id: Uuid,
    query: &AnalyticsQuery,
) -> Result<AnalyticsResult>;
```

The function:
1. Resolves the dataset by name.
2. Validates all referenced dimensions/measures exist in the semantic layer.
3. Builds a SELECT with aggregates and GROUP BY from the materialised table.
4. Appends `WHERE tenant_id = $1` plus any user filters.
5. Executes and returns typed rows.
6. Logs the query to `analytics_query_log`.

## Parquet Export

`export_parquet(pool, tenant_id, dataset_name, path)` writes the current
contents of a dataset's materialised table to a Parquet file at the given path.
Uses the `parquet` and `arrow` crates for columnar serialisation.

## API Surface

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/analytics/datasets` | List datasets for current tenant |
| POST | `/api/v1/analytics/datasets` | Create a dataset definition |
| GET | `/api/v1/analytics/datasets/{id}` | Get dataset metadata and columns |
| PATCH | `/api/v1/analytics/datasets/{id}` | Update dataset configuration |
| DELETE | `/api/v1/analytics/datasets/{id}` | Remove dataset and materialised table |
| POST | `/api/v1/analytics/datasets/{id}/columns` | Add semantic column mapping |
| PATCH | `/api/v1/analytics/datasets/{id}/columns/{col_id}` | Update semantic column |
| DELETE | `/api/v1/analytics/datasets/{id}/columns/{col_id}` | Remove semantic column |
| POST | `/api/v1/analytics/datasets/{id}/refresh` | Trigger full or incremental refresh |
| GET | `/api/v1/analytics/datasets/{id}/refresh-status` | Check last refresh status and timestamp |
| POST | `/api/v1/analytics/query` | Execute an AnalyticsQuery against the store |
| GET | `/api/v1/analytics/query-log` | List recent query audit entries |
| POST | `/api/v1/analytics/datasets/{id}/export-parquet` | Export dataset to Parquet file |

All endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Error responses follow RFC 7807 Problem Details format.

## Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `dataset_create_and_list` | Integration | Creating a dataset returns its id; listing returns it for the tenant |
| T2 | `semantic_column_crud` | Unit | Adding, updating and removing columns persists correctly |
| T3 | `full_refresh_populates_table` | Integration | After full refresh, materialised table row count matches source query |
| T4 | `incremental_refresh_upserts` | Integration | Incremental refresh adds new rows and updates changed rows without duplicates |
| T5 | `query_resolves_semantic_names` | Unit | Query with semantic dimension/measure names returns aggregated results |
| T6 | `query_invalid_dimension_rejected` | Unit | Referencing a non-existent semantic name returns 400 |
| T7 | `security_filter_blocks_cross_tenant` | Security | Tenant A cannot query tenant B's materialised data |
| T8 | `parquet_export_valid_file` | Integration | Exported Parquet file opens and contains expected row count |
| T9 | `query_log_records_execution` | Integration | Each query creates an analytics_query_log entry with duration and row count |
| T10 | `rls_policy_enforced_on_materialised_table` | Security | Direct SQL on materialised table without SET LOCAL returns zero rows |

## Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 299 | Analytics store (columnar, dashboards) |
| 300 | Reports and dashboards (CRM Analytics / BW-style) |
## BL4680 Coverage (Analytics M5)

Added pure business-logic layer over the existing models (no DB changes):

- Row 107 Data lenses / datasets: `DatasetSpec` + `prepare_dataset()` validates a spec and derives the materialisation plan (store table name, column DDLs, refresh policy).
- Row 111 Data connectors: `DataConnector` (postgres/csv/s3/rest, connection params, credential ref) + `validate_connector_config()`.
- Row 319 InfoProviders / cubes: `Cube` (dimensions, measures with aggregates) + `build_cube()` over semantic columns.
- Row 320 ETL transformations: `TransformStep` (filter/map/join/aggregate) + `apply_transformation()` over in-memory rows.
- Row 321 Analysis queries: `AnalysisQuery` (cube, dimensions, filters, drilldown) + `run_analysis_query()` returning aggregated cells.

Tests (unit, no DB): `bl4680_prepare_dataset_builds_plan`, `bl4680_prepare_dataset_validates_inputs`, `bl4680_prepare_dataset_rejects_duplicate_and_measureless_columns`, `bl4680_connector_postgres_config_valid`, `bl4680_connector_postgres_requires_host_and_database`, `bl4680_connector_s3_and_rest_configs`, `bl4680_connector_csv_and_empty_credential_ref_rejected`, `bl4680_build_cube_maps_dimensions_and_measures`, `bl4680_build_cube_rejects_empty_name_and_duplicates`, `bl4680_build_cube_requires_measure_aggregate`, `bl4680_transform_filter_then_map`, `bl4680_transform_join_enriches_rows`, `bl4680_transform_aggregate_groups_and_sums`, `bl4680_transform_rejects_unknown_operator`, `bl4680_analysis_query_aggregates_by_dimension`, `bl4680_analysis_query_applies_filters`, `bl4680_analysis_query_rejects_wrong_cube_and_unknown_dimension`.
