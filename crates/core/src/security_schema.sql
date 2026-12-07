-- BL4531: Salesforce-grade security model schema for Sankasi Platform.
-- All tables are idempotent (IF NOT EXISTS / ON CONFLICT).
-- Must be executed as a superuser or table owner.

-- ============================================================================
-- Profiles
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_profile (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL,
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    description TEXT,
    is_system   BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE IF NOT EXISTS platform_profile_object_perm (
    profile_id  UUID NOT NULL REFERENCES platform_profile(id) ON DELETE CASCADE,
    object_api  VARCHAR(80) NOT NULL,
    can_create  BOOLEAN NOT NULL DEFAULT FALSE,
    can_read    BOOLEAN NOT NULL DEFAULT FALSE,
    can_update  BOOLEAN NOT NULL DEFAULT FALSE,
    can_delete  BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (profile_id, object_api)
);

CREATE TABLE IF NOT EXISTS platform_profile_field_perm (
    profile_id  UUID NOT NULL REFERENCES platform_profile(id) ON DELETE CASCADE,
    object_api  VARCHAR(80) NOT NULL,
    field_api   VARCHAR(80) NOT NULL,
    visible     BOOLEAN NOT NULL DEFAULT TRUE,
    read_only   BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (profile_id, object_api, field_api)
);

-- ============================================================================
-- Permission Sets
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_permission_set (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL,
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    description TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE IF NOT EXISTS platform_user_permission_set (
    user_id           UUID NOT NULL,
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id),
    assigned_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    assigned_by       UUID,
    PRIMARY KEY (user_id, permission_set_id)
);

CREATE TABLE IF NOT EXISTS platform_ps_object_perm (
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    object_api        VARCHAR(80) NOT NULL,
    can_create        BOOLEAN NOT NULL DEFAULT FALSE,
    can_read          BOOLEAN NOT NULL DEFAULT FALSE,
    can_update        BOOLEAN NOT NULL DEFAULT FALSE,
    can_delete        BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (permission_set_id, object_api)
);

CREATE TABLE IF NOT EXISTS platform_ps_field_perm (
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    object_api        VARCHAR(80) NOT NULL,
    field_api         VARCHAR(80) NOT NULL,
    visible           BOOLEAN NOT NULL DEFAULT TRUE,
    read_only         BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (permission_set_id, object_api, field_api)
);

-- ============================================================================
-- Permission Set Groups
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_permission_set_group (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL,
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE IF NOT EXISTS platform_psg_member (
    group_id            UUID NOT NULL REFERENCES platform_permission_set_group(id) ON DELETE CASCADE,
    permission_set_id   UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, permission_set_id)
);

CREATE TABLE IF NOT EXISTS platform_user_psg (
    user_id   UUID NOT NULL,
    group_id  UUID NOT NULL REFERENCES platform_permission_set_group(id),
    PRIMARY KEY (user_id, group_id)
);

-- ============================================================================
-- Org-Wide Defaults
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_owd (
    tenant_id   UUID NOT NULL,
    object_api  VARCHAR(80) NOT NULL,
    access      VARCHAR(20) NOT NULL CHECK (access IN ('private', 'public_read', 'public_read_write')),
    PRIMARY KEY (tenant_id, object_api)
);

-- ============================================================================
-- Role Hierarchy
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_role (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL,
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    parent_id   UUID REFERENCES platform_role(id),
    sort_order  INTEGER NOT NULL DEFAULT 0,
    UNIQUE (tenant_id, api_name)
);

CREATE INDEX IF NOT EXISTS idx_platform_role_parent ON platform_role (parent_id);

-- ============================================================================
-- Sharing Rules
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_sharing_rule (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    object_api      VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    rule_type       VARCHAR(20) NOT NULL CHECK (rule_type IN ('criteria', 'owner')),
    criteria_json   JSONB,
    access_level    VARCHAR(20) NOT NULL CHECK (access_level IN ('read', 'read_write')),
    shared_to_type  VARCHAR(20) NOT NULL CHECK (shared_to_type IN ('role', 'group', 'user', 'team')),
    shared_to_id    UUID NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_sharing_rule_tenant_object ON platform_sharing_rule (tenant_id, object_api);

-- ============================================================================
-- Teams
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_team (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL,
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE IF NOT EXISTS platform_team_member (
    team_id   UUID NOT NULL REFERENCES platform_team(id) ON DELETE CASCADE,
    user_id   UUID NOT NULL,
    PRIMARY KEY (team_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_team_member_user ON platform_team_member (user_id);

-- ============================================================================
-- Manual Sharing
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_manual_share (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    object_api      VARCHAR(80) NOT NULL,
    record_id       UUID NOT NULL,
    shared_to_type  VARCHAR(20) NOT NULL CHECK (shared_to_type IN ('user', 'role', 'team')),
    shared_to_id    UUID NOT NULL,
    access_level    VARCHAR(20) NOT NULL CHECK (access_level IN ('read', 'read_write')),
    shared_by       UUID NOT NULL,
    shared_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api, record_id, shared_to_type, shared_to_id)
);

CREATE INDEX IF NOT EXISTS idx_manual_share_record ON platform_manual_share (tenant_id, object_api, record_id);
CREATE INDEX IF NOT EXISTS idx_manual_share_target ON platform_manual_share (shared_to_type, shared_to_id);

-- ============================================================================
-- Permission Cache
-- ============================================================================

CREATE TABLE IF NOT EXISTS platform_permission_cache (
    user_id     UUID NOT NULL,
    tenant_id   UUID NOT NULL,
    perms       JSONB NOT NULL,
    version     BIGINT NOT NULL DEFAULT 1,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, tenant_id)
);

-- ============================================================================
-- Supporting tables referenced by tests (minimal stubs)
-- These would normally live in other crates; included here so integration
-- tests in sankasi-core can run without cross-crate migration dependencies.
-- ============================================================================

CREATE TABLE IF NOT EXISTS tenant (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name            TEXT NOT NULL,
    country_pack    TEXT NOT NULL DEFAULT 'us',
    base_currency   TEXT NOT NULL DEFAULT 'USD',
    timezone        TEXT NOT NULL DEFAULT 'UTC',
    fiscal_year_end_month INTEGER NOT NULL DEFAULT 12,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS platform_user (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email           TEXT NOT NULL UNIQUE,
    password_hash   TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS platform_membership (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES platform_user(id),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    profile_id  UUID NOT NULL REFERENCES platform_profile(id),
    role_id     UUID REFERENCES platform_role(id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (user_id, tenant_id)
);