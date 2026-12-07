-- BL4533: Metadata-driven object engine schema for Sankasi Platform.
-- All tables are idempotent (IF NOT EXISTS / ON CONFLICT).
-- Must be executed as a superuser or table owner.

-- ============================================================================
-- Object Definitions
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_object_definition (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    label_plural    VARCHAR(255) NOT NULL,
    description     TEXT,
    is_custom       BOOLEAN NOT NULL DEFAULT TRUE,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

CREATE INDEX IF NOT EXISTS idx_platform_object_definition_tenant
    ON platform_object_definition (tenant_id);

-- ============================================================================
-- Field Definitions
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_object_field (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    object_id       UUID NOT NULL REFERENCES platform_object_definition(id) ON DELETE CASCADE,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    description     TEXT,
    field_type      VARCHAR(30) NOT NULL,
    -- type-specific config stored as JSON: length, precision, scale, picklist values, lookup target, etc.
    type_config     JSONB NOT NULL DEFAULT '{}',
    required        BOOLEAN NOT NULL DEFAULT FALSE,
    is_unique       BOOLEAN NOT NULL DEFAULT FALSE,
    external_id     BOOLEAN NOT NULL DEFAULT FALSE,
    default_value   TEXT,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_id, api_name)
);

CREATE INDEX IF NOT EXISTS idx_platform_object_field_object
    ON platform_object_field (object_id);

-- ============================================================================
-- Picklist Values
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_picklist_value (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    field_id        UUID NOT NULL REFERENCES platform_object_field(id) ON DELETE CASCADE,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    UNIQUE (field_id, api_name)
);

-- ============================================================================
-- List Views
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_list_view (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    object_id       UUID NOT NULL REFERENCES platform_object_definition(id) ON DELETE CASCADE,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    is_public       BOOLEAN NOT NULL DEFAULT FALSE,
    created_by      UUID,
    columns         VARCHAR(80)[] NOT NULL DEFAULT '{}',
    filters         JSONB NOT NULL DEFAULT '[]',
    sort_field      VARCHAR(80),
    sort_desc       BOOLEAN NOT NULL DEFAULT FALSE,
    page_size       INTEGER NOT NULL DEFAULT 25 CHECK (page_size BETWEEN 1 AND 200),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_id, api_name)
);

-- ============================================================================
-- Record Data Tables (dynamic, created per object)
-- ============================================================================
-- Each custom object gets a table: obj_<api_name> with typed columns + _overflow JSONB.
-- Created by the engine when an object is defined; see object_engine.rs create_object().