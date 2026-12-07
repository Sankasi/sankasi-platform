# BL4539: Metadata Object Engine Specification

**Status:** Draft  
**Milestone:** M0 Foundations → M1 CRM core  
**Owner:** pc1-h2  
**Date:** 6 Dec 2026  

---

## 1. Overview

The metadata object engine is the foundation of the Sankasi Platform's "configuration over code" philosophy. It allows tenants to define custom objects, fields, record types, page layouts, list views and related lists at runtime — without redeploying application code. Every business feature (CRM accounts, ERP invoices, HR employee records) is either a built-in object or a tenant-defined custom object stored and queried through this engine.

This spec covers:

- **Field types** (all Salesforce-equivalent types)
- **Storage strategy** (typed columns with online migrations vs JSONB vs hybrid)
- **Record types**
- **Page layouts**
- **List views**
- **Related lists**
- **Limits**
- **Tenant isolation**

---

## 2. Field Types

Every field has a type that determines storage, validation, UI rendering and formula compatibility. The engine supports all Salesforce-equivalent types:

| Type | Storage | Description | Formula-compatible | Indexed |
|------|---------|-------------|-------------------|---------|
| `text` | `VARCHAR(n)` | Free-form string, max 255 chars (configurable up to 131072) | Yes | Optional |
| `long_text` | `TEXT` | Rich text / plain text up to 131072 chars | No | No |
| `number` | `NUMERIC(p,s)` | Decimal with configurable precision (p≤18, s≤6) | Yes | Optional |
| `currency` | `NUMERIC(18,2)` | Monetary value; displayed with tenant's currency symbol | Yes | Optional |
| `percent` | `NUMERIC(5,2)` | Percentage stored as decimal (e.g. 75.50 = 75.5%) | Yes | No |
| `date` | `DATE` | Calendar date without time | Yes | Yes |
| `datetime` | `TIMESTAMPTZ` | Date + time in UTC, displayed in tenant timezone | Yes | Yes |
| `time` | `TIME` | Time of day without date | Yes | No |
| `checkbox` | `BOOLEAN NOT NULL DEFAULT FALSE` | True/false toggle | Yes | No |
| `picklist` | `VARCHAR(80)` | Single-select from defined values; stored as API name | Yes | Optional |
| `multi_picklist` | `VARCHAR(4000)` | Semi-colon-separated API names; max 150 selected values | Partial | No |
| `lookup` | `UUID REFERENCES <target>(id)` | Foreign key to another object; enforces referential integrity | Yes | Yes |
| `master_detail` | `UUID NOT NULL REFERENCES <target>(id)` | Required lookup; child inherits sharing/security from parent; cascade delete | Yes | Yes |
| `url` | `VARCHAR(2048)` | Validated URL with clickable link rendering | No | No |
| `email` | `VARCHAR(254)` | RFC 5321 validated email address | Yes | Optional |
| `phone` | `VARCHAR(40)` | Phone number with locale-aware formatting | No | No |
| `geolocation` | `POINT` (PostGIS) | Latitude + longitude; distance queries via PostGIS | Partial | GIST |
| `formula` | Virtual (computed) | Read-only; evaluated on read using formula language | N/A | Materialised view opt |
| `rollup_summary` | Virtual or materialised | Aggregate of child records (SUM, COUNT, MIN, MAX, AVG); master-detail only | N/A | Materialised view opt |
| `auto_number` | Generated | Sequential per-object or per-tenant prefix+sequence; read-only | No | Yes |
| `encrypted_text` | `BYTEA` (pgcrypto) | AES-256-GCM encrypted at rest; masked in UI; not filterable | No | No |
| `file_reference` | `UUID REFERENCES platform_file(id)` | Attachment / document reference; metadata-only pointer | No | No |

### 2.1 Field Properties

Every field carries these properties regardless of type:

- `api_name`: snake_case identifier, unique within object, immutable after creation
- `label`: human-readable display name (translatable)
- `description`: help text shown in UI tooltips
- `required`: whether the field must have a non-null value on create/update
- `unique`: whether values must be unique within the tenant (enforced by partial index)
- `external_id`: whether the field serves as an upsert key (implies unique + indexed)
- `default_value`: static default or formula-evaluated default on create
- `field_level_security`: per-profile visibility and editability (see §8)
- `inline_help`: contextual guidance shown below the field in forms

### 2.2 Picklist Values

Picklist fields store a set of `{ api_name, label, is_active, sort_order }` entries. Inactive values remain on existing records but are hidden from new selections. Multi-picklist stores semi-colon-separated API names; the engine validates each token against the active set on write.

---

## 3. Data Model

The metadata object engine owns these tables (all tenant-scoped with RLS):

- `object_definition` — custom and built-in object registry
- `object_field` — field definitions per object
- `object_record_type` — record type definitions (§4)
- `record_type_picklist_override` — per-record-type picklist value sets (§4)
- `page_layout` — page layout definitions (§5)
- `profile_layout_assignment` — profile-to-layout mapping (§5)
- `list_view` — saved list view queries (§6)
- `platform_object_index` — auto-promoted typed column registry

Every table includes `tenant_id UUID NOT NULL REFERENCES tenant(id)` and an RLS policy:

```sql
ALTER TABLE <table> ENABLE ROW LEVEL SECURITY;
CREATE POLICY <table>_tenant ON <table>
    USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

Built-in objects have `tenant_id = NULL` and are visible to all tenants via a separate policy clause. Full CREATE TABLE statements for each table appear in their respective sections below (§4–§6). The hybrid storage tables (`obj_<name>`) are created dynamically by the engine when a custom object is defined; their schema follows the template in §3.2.

---

## 4. Storage Strategy

### 3.1 Decision: Hybrid (Typed Columns + JSONB Overflow)

After evaluating three approaches, the engine uses a **hybrid strategy**:

| Approach | Pros | Cons | Verdict |
|----------|------|------|---------|
| **Typed columns only** | Fast queries, native indexes, FK constraints, type safety | Schema changes require ALTER TABLE (slow on large tables), column limit (~1600) | Primary path |
| **JSONB only** | Instant schema changes, unlimited fields | Slow filtered queries, no FK constraints, complex indexing, poor join performance | Rejected as primary |
| **Hybrid** | Best of both: hot fields typed, cold/rare fields in JSONB overflow | Two-path reads, migration complexity | **Selected** |

### 3.2 Hybrid Mechanics

Each object table has:

```sql
CREATE TABLE obj_<object_api_name> (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     UUID NOT NULL REFERENCES tenant(id),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by    UUID NOT NULL REFERENCES platform_user(id),
    updated_by    UUID NOT NULL REFERENCES platform_user(id),
    record_type   VARCHAR(80),
    _overflow     JSONB NOT NULL DEFAULT '{}',
    -- typed columns added here via online migration
    CONSTRAINT rls_tenant CHECK (true) -- placeholder for RLS policy
);
```

- **Typed columns** are added for fields that are frequently filtered, sorted, joined or used in formulas. The engine tracks query patterns and promotes JSONB fields to typed columns when thresholds are exceeded (§3.4).
- **`_overflow` JSONB** stores fields that are rarely queried or newly created before promotion. Reads merge typed columns + overflow into a unified record. Writes route to the appropriate destination based on the field registry.
- **Gin index on `_overflow`** enables containment queries (`@>`, `?`) for JSONB-stored fields without full table scans.

### 3.3 Online Migrations

Schema changes (adding/removing typed columns) use **non-blocking DDL**:

1. `ALTER TABLE ... ADD COLUMN IF NOT EXISTS` (PostgreSQL acquires a brief AccessExclusiveLock, typically <1ms for adding a nullable column)
2. Backfill existing rows in batches of 1000 using `UPDATE ... WHERE id IN (SELECT ... LIMIT 1000 FOR UPDATE SKIP LOCKED)`
3. Once backfill completes, add `NOT NULL` constraint via `ADD CONSTRAINT ... NOT VALID` then `VALIDATE CONSTRAINT` (non-blocking)
4. Update the field registry to mark the field as "typed"
5. Drop the field from `_overflow` in a background cleanup pass

Removal follows the reverse: mark as deprecated → migrate data to `_overflow` → drop column.

### 3.4 Benchmarks Plan

Before M1 ships, run these benchmarks on a 10M-row table (representative of a mid-size CRM):

| Benchmark | Target | Method |
|-----------|--------|--------|
| Filtered query on typed column | <5ms p99 | `EXPLAIN ANALYZE` with B-tree index |
| Filtered query on JSONB field | <50ms p99 | Gin index containment query |
| Record insert (10 typed + 5 JSONB fields) | <2ms p99 | Batch insert benchmark |
| Record update (single typed field) | <1ms p99 | Single-row UPDATE |
| Promote JSONB→typed (10M rows) | <30min wall-clock | Background migration timing |
| List view sort on typed column | <10ms p99 (1000 rows) | Paginated ORDER BY |
| Cross-object join (lookup) | <10ms p99 | INNER JOIN on FK |
| Full-text search on long_text | <100ms p99 | GIN trigram index |

If JSONB queries exceed targets, the auto-promotion threshold triggers earlier. If typed-column migrations cause lock contention, batch size decreases dynamically.

---

## 4. Record Types

Record types allow the same object to have different picklist value sets, page layouts and business processes. Example: an Opportunity object with "New Business" and "Existing Customer" record types, each with different stage picklists and required fields.

### 4.1 Data Model

```sql
CREATE TABLE object_record_type (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    object_id   UUID NOT NULL REFERENCES object_definition(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    description TEXT,
    is_active   BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE(tenant_id, object_id, api_name)
);

CREATE TABLE record_type_picklist_override (
    record_type_id UUID NOT NULL REFERENCES object_record_type(id),
    field_id       UUID NOT NULL REFERENCES object_field(id),
    values         VARCHAR(80)[] NOT NULL,  -- ordered list of active API names
    PRIMARY KEY(record_type_id, field_id)
);
```

### 4.2 Behaviour

- Each record stores its `record_type` value in the object table
- On read, the engine loads the record type's picklist overrides and filters available values
- On write, validation checks picklist values against the record type's allowed set
- Page layout assignment maps `(object, record_type, profile)` → layout (§5)
- Default record type is assigned per profile; users with multiple record types see a selector on create

---

## 5. Page Layouts

Page layouts define which fields appear on record detail pages, their order, grouping into sections, and read-only/required overrides.

### 5.1 Data Model

```sql
CREATE TABLE page_layout (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     UUID NOT NULL REFERENCES tenant(id),
    object_id     UUID NOT NULL REFERENCES object_definition(id),
    record_type_id UUID REFERENCES object_record_type(id),
    api_name      VARCHAR(80) NOT NULL,
    label         VARCHAR(255) NOT NULL,
    sections      JSONB NOT NULL DEFAULT '[]',
    -- sections: [{ label, columns: 1|2, fields: [{ field_api_name, required?, readonly?, colspan? }] }]
    UNIQUE(tenant_id, object_id, record_type_id, api_name)
);

CREATE TABLE profile_layout_assignment (
    profile_id     UUID NOT NULL REFERENCES profile(id),
    page_layout_id UUID NOT NULL REFERENCES page_layout(id),
    record_type_id UUID REFERENCES object_record_type(id),
    PRIMARY KEY(profile_id, page_layout_id, record_type_id)
);
```

### 5.2 Rendering Rules

1. Load the layout assigned to `(current_profile, record_type)`; fall back to default layout if none assigned
2. Render sections top-to-bottom; fields left-to-right within each section respecting `columns`
3. Apply field-level security (§8): hide fields the profile cannot see; make read-only if not editable
4. Required override in layout takes precedence over field definition only when making a field required (cannot relax a field-level required)
5. Formula and rollup fields are always read-only regardless of layout settings

---

## 6. List Views

List views define saved queries with column selection, sorting, filtering and pagination for an object.

### 6.1 Data Model

```sql
CREATE TABLE list_view (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    UUID NOT NULL REFERENCES tenant(id),
    object_id    UUID NOT NULL REFERENCES object_definition(id),
    api_name     VARCHAR(80) NOT NULL,
    label        VARCHAR(255) NOT NULL,
    is_public    BOOLEAN NOT NULL DEFAULT FALSE,  -- visible to all users vs creator only
    created_by   UUID NOT NULL REFERENCES platform_user(id),
    columns      VARCHAR(80)[] NOT NULL,          -- ordered field API names
    filters      JSONB NOT NULL DEFAULT '[]',     -- [{ field, op, value }]
    sort_field   VARCHAR(80),
    sort_desc    BOOLEAN NOT NULL DEFAULT FALSE,
    page_size    INTEGER NOT NULL DEFAULT 25 CHECK (page_size BETWEEN 1 AND 200),
    UNIQUE(tenant_id, object_id, api_name)
);
```

### 6.2 Filter Operators

| Operator | Applicable Types | SQL Translation |
|----------|-----------------|-----------------|
| `eq` | All | `= ?` |
| `ne` | All | `!= ?` |
| `lt`, `lte`, `gt`, `gte` | Number, Date, DateTime, Currency | `<`, `<=`, `>`, `>=` |
| `contains` | Text, Long Text, URL, Email | `ILIKE '%?%'` |
| `starts_with` | Text, URL, Email | `ILIKE '?%'` |
| `in` | Picklist, Lookup, Text | `= ANY(?)` |
| `not_in` | Picklist, Lookup, Text | `!= ALL(?)` |
| `is_null` | All | `IS NULL` |
| `is_not_null` | All | `IS NOT NULL` |
| `between` | Number, Date, DateTime, Currency | `BETWEEN ? AND ?` |
| `today`, `this_week`, `this_month`, `last_n_days` | Date, DateTime | Computed range |

### 6.3 Execution

1. Build parameterised SQL from filters (no string interpolation; sqlx compile-time checked)
2. Apply tenant RLS automatically via `SET LOCAL app.tenant_id`
3. Apply field-level security: remove columns the user cannot see
4. Paginate with `LIMIT page_size OFFSET (page - 1) * page_size`
5. Return total count via separate `COUNT(*)` query (cached for 30s per list view)

---

## 7. Related Lists

Related lists show child records linked via lookup or master-detail relationships on a parent record's detail page.

### 7.1 Configuration

Stored as part of the page layout's sections (§5) or as standalone configuration:

```json
{
  "type": "related_list",
  "relationship_api_name": "opportunities",
  "columns": ["name", "stage", "amount", "close_date"],
  "sort_field": "close_date",
  "sort_desc": true,
  "max_rows": 10,
  "show_new_button": true
}
```

### 7.2 Resolution

1. Look up the relationship definition from the child object's lookup/master-detail field
2. Query child records where `child.<fk_field> = parent.id` AND `child.tenant_id = current_tenant`
3. Apply FLS to filter columns
4. Respect `max_rows`; show "View All" link if truncated
5. For master-detail: enforce cascade behaviour (children deleted when parent deleted)

---

## 8. Tenant Isolation

### 8.1 Row-Level Security (RLS)

Every object table has an RLS policy enforced at the PostgreSQL level:

```sql
ALTER TABLE obj_<name> ENABLE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON obj_<name>
    USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

- The application connects as a non-owner role (`sankasi_app`) that cannot bypass RLS
- Every request sets `SET LOCAL app.tenant_id = ?` and `SET LOCAL app.user_id = ?` at transaction start
- RLS applies to SELECT, INSERT, UPDATE and DELETE — no query can escape its tenant
- Cross-tenant joins are impossible because every table in the join is RLS-filtered

### 8.2 Metadata Isolation

Object definitions, fields, layouts, list views and record types are also tenant-scoped:

- `object_definition.tenant_id` ensures tenants see only their own objects
- Built-in objects (party, account, etc.) have `tenant_id = NULL` and are visible to all tenants
- Custom objects created by a tenant are invisible to other tenants
- The metadata API enforces tenant scoping before any database query

### 8.3 Audit Trail

Every write to any object table produces an `audit_event` row:

```sql
INSERT INTO audit_event (tenant_id, actor_id, action, entity_type, entity_id, before_data, after_data, prev_hash, hash)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?);
```

- Hash chain: each event's `hash = SHA-256(prev_hash || row_data)`; tamper-evident within a tenant
- Retention: configurable per tenant (default 7 years); archived to cold storage after retention period
- Immutable: no UPDATE or DELETE on `audit_event`; append-only

---

## 9. Limits

To prevent runaway configurations and protect shared infrastructure:

| Resource | Limit | Rationale |
|----------|-------|-----------|
| Custom objects per tenant | 500 | Prevents metadata bloat |
| Fields per object | 800 | PostgreSQL column limit is ~1600; reserve half for system columns |
| Picklist values per field | 1000 | UI rendering and query performance |
| Multi-picklist selected values | 150 | Storage in VARCHAR(4000) with semicolons |
| List view filters | 20 | Query complexity bound |
| List view columns | 50 | Rendering performance |
| Page layout sections | 30 | Rendering performance |
| Fields per layout section | 40 | Rendering performance |
| Related lists per layout | 20 | Page load performance |
| Record types per object | 50 | Metadata management |
| Formula nesting depth | 10 | Evaluation stack protection |
| Formula length (chars) | 5000 | Parse/compile time bound |
| Rollup summary children scanned | 100,000 | Prevent unbounded aggregation |
| API request body (MB) | 10 | Memory protection |
| Bulk API batch size | 10,000 | Transaction size bound |
| Concurrent metadata changes per tenant | 5 | Lock contention prevention |

Limits are enforced at the API layer before any database operation. Exceeding a limit returns HTTP 422 with a descriptive error message naming the limit and current value.

---

## 10. API Surface

The object engine exposes these endpoints (all tenant-scoped via RLS):

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/objects` | List all objects (built-in + custom) |
| POST | `/api/v1/objects` | Create custom object |
| GET | `/api/v1/objects/{object}` | Get object metadata (fields, record types, layouts) |
| PATCH | `/api/v1/objects/{object}` | Update object metadata |
| POST | `/api/v1/objects/{object}/fields` | Add field |
| PATCH | `/api/v1/objects/{object}/fields/{field}` | Update field |
| DELETE | `/api/v1/objects/{object}/fields/{field}` | Deprecate field (soft delete) |
| GET | `/api/v1/objects/{object}/records` | List records (list view or ad-hoc query) |
| POST | `/api/v1/objects/{object}/records` | Create record |
| GET | `/api/v1/objects/{object}/records/{id}` | Get single record |
| PATCH | `/api/v1/objects/{object}/records/{id}` | Update record |
| DELETE | `/api/v1/objects/{object}/records/{id}` | Delete record |
| POST | `/api/v1/objects/{object}/records/bulk` | Bulk create/update/delete |
| GET | `/api/v1/objects/{object}/layouts` | List page layouts |
| POST | `/api/v1/objects/{object}/layouts` | Create page layout |
| GET | `/api/v1/objects/{object}/list-views` | List list views |
| POST | `/api/v1/objects/{object}/list-views` | Create list view |

All endpoints return OpenAPI-documented responses. Error responses follow RFC 7807 Problem Details format.

---

## 11. Migration from LAN Repo

Not applicable to this spec. See BL4492 for apt repository migration.

---

## 12. Open Questions

1. **Formula language grammar**: Define in BL4540 (formula engine spec). This spec assumes a Salesforce-formula-like syntax but does not define it.
2. **Auto-promotion thresholds**: Exact query-count thresholds for promoting JSONB→typed need empirical tuning during M1 benchmarks.
3. **Encrypted text search**: Whether to support blind index for equality searches on encrypted fields. Deferred to security review.
4. **Geolocation queries**: PostGIS dependency — confirm availability in bundled PostgreSQL for laptop installs.
5. **Materialised views for rollups**: Refresh strategy (on-write trigger vs scheduled) depends on child record volume. Benchmark in M1.

---

## 13. References

- [DESIGN.md](../DESIGN.md) — Platform architecture and principles
- [COVERAGE.md](../COVERAGE.md) — Salesforce/SAP feature coverage map
- BL4527 — Coverage map creation
- BL4492 — Public apt repository (infrastructure context)
- Salesforce Object Reference — Field type definitions
- PostgreSQL 16 Documentation — RLS, JSONB, online DDL
---

## 14. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `create_object_with_fields_succeeds` | Unit | Object metadata persisted; field definitions stored in platform_field |
| T2 | `duplicate_field_api_name_rejected` | Unit | Returns 409 when api_name conflicts within same object |
| T3 | `required_field_validation_on_record_create` | Unit | Missing required field returns 422 with field-level error |
| T4 | `unique_field_enforced_under_concurrency` | Integration | Concurrent inserts with same unique value produce exactly one success |
| T5 | `formula_field_evaluates_on_read` | Integration | Formula referencing other fields returns computed value |
| T6 | `rollup_summary_updates_on_child_change` | Integration | Child record insert/update/deletes trigger parent rollup recalculation |
| T7 | `lookup_relationship_cascade_delete` | Integration | Deleting parent removes or nullifies child records per relationship config |
| T8 | `master_detail_rollup_aggregation_correct` | Integration | SUM/COUNT/MIN/MAX rollups match expected values across 1k children |
| T9 | `jsonb_to_typed_promotion_preserves_data` | Integration | Auto-promoted column retains all existing values; queries use typed path |
| T10 | `encrypted_field_round_trip` | Security | Encrypt on write, decrypt on read; raw DB value is ciphertext |
| T11 | `rls_blocks_cross_tenant_object_access` | Security | Tenant A cannot query tenant B's objects or records |
| T12 | `rls_blocks_cross_tenant_metadata_write` | Security | INSERT with foreign tenant_id rejected by policy |
| T13 | `list_view_filter_and_sort_performance` | Performance | Filtered list of 100k records returns < 200ms on laptop hardware |
| T14 | `bulk_create_1000_records_throughput` | Performance | ≥ 500 records/sec via bulk API on laptop hardware |
| T15 | `concurrent_schema_modification_safe` | Integration | DDL during active reads does not corrupt results |

---

## 15. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 326 | Material master governance |
| 327 | Business partner governance |
| 328 | Finance master data governance |
| 329 | Data quality rules and checks |
| 330 | Workflow-based change requests |
| 344 | ABAP runtime → Rust/WASM sandbox (metadata layer foundation) |
| 355 | Multi-language support (translation framework) |
