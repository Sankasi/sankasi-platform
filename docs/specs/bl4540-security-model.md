# BL4540: Security Model Specification

**Status:** Draft  
**Milestone:** M0 Foundations  
**Owner:** pc1-h4  
**Date:** 6 Dec 2026  

---

## 1. Overview

The Sankasi Platform security model controls who can see and do what, at every level of granularity: object, field, record and individual field value. It is built on top of PostgreSQL row-level security (RLS) so that enforcement happens in the database — no application code can bypass it. Every query the platform issues runs inside a transaction that sets `app.tenant_id` and `app.user_id` with `SET LOCAL`; RLS policies read those session variables and filter rows before they reach the application.

This spec covers:

- **Profiles** — baseline permission bundles assigned to users via membership
- **Permission sets and groups** — additive permission overlays on top of profiles
- **Object-level permissions** — create, read, update, delete (CRUD) per object
- **Field-level security (FLS)** — visible / read-only / hidden per field per profile or permission set
- **Record-level security** — org-wide defaults, role hierarchy, sharing rules, teams, manual sharing and implicit sharing
- **SQL compilation** — how each layer compiles to RLS policies and query predicates
- **Performance** — index strategy and query plan guarantees at 1M records per object

### 1.1 Design Principles

1. **Database-enforced.** RLS is the single source of truth. The application layer adds convenience (UI hiding, API validation) but never substitutes for database enforcement.
2. **Additive permissions.** A user's effective permissions are the union of their profile, all assigned permission sets, and all permission set groups. There is no "deny" — absence of permission is denial.
3. **Tenant isolation first.** Every policy includes `tenant_id = current_setting('app.tenant_id')::UUID`. Cross-tenant access is impossible regardless of other permissions.
4. **Least privilege default.** Org-wide defaults start at "Private" for new objects. Administrators explicitly open access.
5. **Auditable.** Every permission change, sharing grant and role assignment is written to the audit log.

---

## 2. Data Model

The security model owns these tables (all tenant-scoped with RLS):

- `platform_profile` — permission bundles assigned to users via membership
- `platform_profile_object_perm` — object-level CRUD permissions per profile
- `platform_profile_field_perm` — field-level security per profile
- `platform_permission_set` — additive permission overlays
- `platform_user_permission_set` — user-to-permission-set assignments
- `platform_ps_object_perm` — object permissions per permission set
- `platform_ps_field_perm` — field permissions per permission set
- `platform_permission_set_group` — bundles of permission sets
- `platform_psg_member` — permission-set-to-group membership
- `platform_user_psg` — user-to-group assignments
- `platform_owd` — org-wide defaults per object
- `platform_role` — role hierarchy tree
- `platform_sharing_rule` — criteria-based and owner-based sharing rules
- `platform_team` — named user groups for sharing
- `platform_team_member` — team membership
- `platform_manual_share` — per-record manual sharing grants
- `platform_permission_cache` — materialised effective permissions per user

Every table includes `tenant_id UUID NOT NULL REFERENCES tenant(id)` and an RLS policy:

```sql
ALTER TABLE <table> ENABLE ROW LEVEL SECURITY;
CREATE POLICY <table>_tenant ON <table>
    USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

Full CREATE TABLE statements appear in §§3–7 below. The comprehensive RLS policy template combining all security layers is defined in §8.

---

## 3. API Surface

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/v1/security/profiles` | List all profiles in tenant |
| POST | `/api/v1/security/profiles` | Create custom profile |
| GET | `/api/v1/security/profiles/{id}` | Get profile with permissions |
| PATCH | `/api/v1/security/profiles/{id}` | Update profile permissions |
| DELETE | `/api/v1/security/profiles/{id}` | Delete non-system profile |
| GET | `/api/v1/security/permission-sets` | List permission sets |
| POST | `/api/v1/security/permission-sets` | Create permission set |
| PATCH | `/api/v1/security/permission-sets/{id}` | Update permission set |
| POST | `/api/v1/security/users/{id}/permission-sets` | Assign permission set to user |
| DELETE | `/api/v1/security/users/{id}/permission-sets/{ps_id}` | Unassign permission set |
| GET | `/api/v1/security/roles` | List role hierarchy |
| POST | `/api/v1/security/roles` | Create role |
| PATCH | `/api/v1/security/roles/{id}` | Update role (reparent) |
| GET | `/api/v1/security/owd` | List org-wide defaults |
| PATCH | `/api/v1/security/owd/{object}` | Update OWD for object |
| GET | `/api/v1/security/sharing-rules` | List sharing rules |
| POST | `/api/v1/security/sharing-rules` | Create sharing rule |
| POST | `/api/v1/security/records/{object}/{id}/share` | Manual share a record |
| DELETE | `/api/v1/security/records/{object}/{id}/share/{share_id}` | Revoke manual share |
| GET | `/api/v1/security/users/{id}/effective-permissions` | Resolved permission cache |

All endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Admin endpoints require the System Administrator profile or equivalent permission set. Error responses follow RFC 7807 Problem Details format.

---

## 4. Profiles

A **profile** is a named bundle of object-level and field-level permissions. Every user has exactly one profile, assigned through their `membership` row.

### 2.1 Schema

```sql
CREATE TABLE platform_profile (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    description TEXT,
    is_system   BOOLEAN NOT NULL DEFAULT FALSE,  -- system profiles cannot be deleted
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

-- Object-level CRUD permissions per profile
CREATE TABLE platform_profile_object_perm (
    profile_id  UUID NOT NULL REFERENCES platform_profile(id) ON DELETE CASCADE,
    object_api  VARCHAR(80) NOT NULL,
    can_create  BOOLEAN NOT NULL DEFAULT FALSE,
    can_read    BOOLEAN NOT NULL DEFAULT FALSE,
    can_update  BOOLEAN NOT NULL DEFAULT FALSE,
    can_delete  BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (profile_id, object_api)
);

-- Field-level security per profile
CREATE TABLE platform_profile_field_perm (
    profile_id  UUID NOT NULL REFERENCES platform_profile(id) ON DELETE CASCADE,
    object_api  VARCHAR(80) NOT NULL,
    field_api   VARCHAR(80) NOT NULL,
    visible     BOOLEAN NOT NULL DEFAULT TRUE,
    read_only   BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (profile_id, object_api, field_api)
);
```

### 2.2 System Profiles

Three system profiles ship with every tenant and cannot be deleted:

| Profile | Purpose | Default OWD override |
|---------|---------|---------------------|
| `System Administrator` | Full access to all objects and fields; can manage users, profiles and sharing | All objects → Public Read/Write |
| `Standard User` | Basic CRUD on standard objects; no admin access | Respects OWD |
| `Read Only` | Read-only access to all standard objects; no create/update/delete | All objects → Public Read Only |

### 2.3 Effective Permission Resolution

A user's effective object permission is:

```
effective_can_read = profile.can_read OR ANY(permission_set.can_read)
```

Field visibility follows the same additive rule. If any permission source grants visibility, the field is visible. If any source marks it read-only and no source grants write, the field is read-only.

---

## 3. Permission Sets and Groups

### 3.1 Permission Sets

A **permission set** is an additive overlay that grants additional object and field permissions beyond the user's profile. Users can have zero or more permission sets.

```sql
CREATE TABLE platform_permission_set (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    description TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE platform_user_permission_set (
    user_id           UUID NOT NULL REFERENCES platform_user(id),
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id),
    assigned_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    assigned_by       UUID REFERENCES platform_user(id),
    PRIMARY KEY (user_id, permission_set_id)
);

-- Same structure as profile permissions, keyed on permission_set_id
CREATE TABLE platform_ps_object_perm (
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    object_api        VARCHAR(80) NOT NULL,
    can_create        BOOLEAN NOT NULL DEFAULT FALSE,
    can_read          BOOLEAN NOT NULL DEFAULT FALSE,
    can_update        BOOLEAN NOT NULL DEFAULT FALSE,
    can_delete        BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (permission_set_id, object_api)
);

CREATE TABLE platform_ps_field_perm (
    permission_set_id UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    object_api        VARCHAR(80) NOT NULL,
    field_api         VARCHAR(80) NOT NULL,
    visible           BOOLEAN NOT NULL DEFAULT TRUE,
    read_only         BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (permission_set_id, object_api, field_api)
);
```

### 3.2 Permission Set Groups

A **permission set group** bundles multiple permission sets into a single assignment unit. Assigning a group assigns all its member permission sets.

```sql
CREATE TABLE platform_permission_set_group (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE platform_psg_member (
    group_id            UUID NOT NULL REFERENCES platform_permission_set_group(id) ON DELETE CASCADE,
    permission_set_id   UUID NOT NULL REFERENCES platform_permission_set(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, permission_set_id)
);

CREATE TABLE platform_user_psg (
    user_id   UUID NOT NULL REFERENCES platform_user(id),
    group_id  UUID NOT NULL REFERENCES platform_permission_set_group(id),
    PRIMARY KEY (user_id, group_id)
);
```

---

## 4. Object-Level Permissions

Object permissions control CRUD operations at the object level. They are checked before any record-level logic runs.

### 4.1 SQL Compilation

Object permissions compile to a session-variable check that the query planner evaluates once per statement:

```sql
-- Set at the start of every request transaction
SET LOCAL app.user_id = '<current-user-uuid>';
SET LOCAL app.tenant_id = '<current-tenant-uuid>';

-- The RLS policy on every tenant-owned table includes:
CREATE POLICY tenant_isolation ON <table>
    USING (tenant_id = current_setting('app.tenant_id')::UUID);
```

Object-level CRUD is enforced at the application layer (the query builder checks `effective_can_read` before issuing SELECT, etc.) because RLS operates at the row level, not the operation level. The application layer validates against the materialised permission cache (see §9).

---

## 5. Field-Level Security (FLS)

FLS controls whether a field is visible, editable or hidden for a given user. It applies to both UI rendering and API responses.

### 5.1 Enforcement Points

1. **API serialisation:** The response serialiser omits fields where `visible = false` and rejects writes to fields where `read_only = true`.
2. **Query projection:** The query builder excludes invisible fields from SELECT lists.
3. **UI metadata:** Page layout queries return FLS metadata so the frontend hides or disables fields.

### 5.2 Performance

FLS is resolved from the materialised permission cache (§9), not by joining permission tables at query time. The cache is a per-user JSONB document refreshed on permission change.

---

## 6. Record-Level Security

Record-level security determines which rows a user can see and edit. It layers on top of tenant isolation and object permissions.

### 6.1 Org-Wide Defaults (OWD)

OWD sets the baseline visibility for each object when no sharing rule, role hierarchy or manual share applies.

```sql
CREATE TABLE platform_owd (
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    object_api  VARCHAR(80) NOT NULL,
    access      VARCHAR(20) NOT NULL CHECK (access IN ('private', 'public_read', 'public_read_write')),
    PRIMARY KEY (tenant_id, object_api)
);
```

| OWD Value | Meaning |
|-----------|---------|
| `private` | Only the owner and users above in the role hierarchy can see the record |
| `public_read` | All users in the tenant can read; only the owner can edit |
| `public_read_write` | All users in the tenant can read and edit |

Default for new objects: `private`.

### 6.2 Role Hierarchy

Roles form a tree within each tenant. A user in a parent role inherits access to records owned by users in child roles.

```sql
CREATE TABLE platform_role (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    parent_id   UUID REFERENCES platform_role(id),
    sort_order  INTEGER NOT NULL DEFAULT 0,
    UNIQUE (tenant_id, api_name)
);

-- Each membership row references a role
ALTER TABLE platform_membership ADD COLUMN role_id UUID REFERENCES platform_role(id);
```

#### 6.2.1 SQL Compilation

The role hierarchy compiles to a recursive CTE materialised as a temporary table at the start of each request:

```sql
-- Materialise the ancestor roles for the current user
CREATE TEMP TABLE IF NOT EXISTS _role_ancestors AS
WITH RECURSIVE ancestors AS (
    SELECT r.id, r.parent_id
    FROM platform_role r
    JOIN platform_membership m ON m.role_id = r.id
    WHERE m.user_id = current_setting('app.user_id')::UUID
      AND m.tenant_id = current_setting('app.tenant_id')::UUID
    UNION ALL
    SELECT r.id, r.parent_id
    FROM platform_role r
    JOIN ancestors a ON r.id = a.parent_id
)
SELECT DISTINCT id FROM ancestors;
```

The RLS policy then checks:

```sql
-- Record is visible if:
-- 1. User owns it, OR
-- 2. User's role is an ancestor of the owner's role, OR
-- 3. A sharing rule grants access, OR
-- 4. OWD is public_read or public_read_write
USING (
    tenant_id = current_setting('app.tenant_id')::UUID
    AND (
        owner_id = current_setting('app.user_id')::UUID
        OR owner_role_id IN (SELECT id FROM _role_ancestors)
        OR <sharing_rule_predicate>
        OR <owd_predicate>
    )
);
```

#### 6.2.2 Performance at 1M Records

- The `_role_ancestors` CTE produces at most ~20 rows (typical hierarchy depth). It is materialised once per request, not per row.
- `owner_id` and `owner_role_id` are indexed on every tenant-owned table.
- The RLS policy uses index conditions (`owner_id = ...`, `owner_role_id IN (...)`) that the planner resolves via index scans.
- At 1M records with 100 concurrent users, p99 query latency target: < 50 ms for filtered list views.

### 6.3 Sharing Rules

Sharing rules grant record access based on criteria (field values, ownership) to specific users, roles or groups.

```sql
CREATE TABLE platform_sharing_rule (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    object_api      VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    rule_type       VARCHAR(20) NOT NULL CHECK (rule_type IN ('criteria', 'owner')),
    criteria_json   JSONB,           -- e.g. {"field": "status", "op": "=", "value": "open"}
    access_level    VARCHAR(20) NOT NULL CHECK (access_level IN ('read', 'read_write')),
    shared_to_type  VARCHAR(20) NOT NULL CHECK (shared_to_type IN ('role', 'group', 'user')),
    shared_to_id    UUID NOT NULL,   -- role_id, group_id or user_id
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

#### 6.3.1 Criteria-Based Sharing

Criteria rules match records by field values. The criteria compile to SQL predicates embedded in the RLS policy:

```sql
-- Example: share all Accounts where status = 'open' to role 'sales_team'
OR (
    object_api = 'account'
    AND status = 'open'
    AND current_setting('app.user_id')::UUID IN (
        SELECT user_id FROM platform_membership
        WHERE role_id = '<sales_team_role_id>'
    )
)
```

For performance, criteria-based sharing rules are compiled into a materialised view per object that pre-computes the set of `(record_id, user_id)` pairs:

```sql
CREATE MATERIALIZED VIEW _share_account_criteria AS
SELECT r.id AS record_id, m.user_id
FROM account r
CROSS JOIN platform_membership m
WHERE r.status = 'open'
  AND m.role_id = '<sales_team_role_id>'
  AND r.tenant_id = current_setting('app.tenant_id')::UUID;

CREATE INDEX ON _share_account_criteria (record_id);
CREATE INDEX ON _share_account_criteria (user_id);
```

The materialised view is refreshed asynchronously when records change (via LISTEN/NOTIFY on the audit log) or on a 60-second timer, whichever comes first.

#### 6.3.2 Owner-Based Sharing

Owner-based sharing grants access to records owned by members of a specified role or group. This compiles directly to the role hierarchy check (§6.2.1) without additional materialised views.

### 6.4 Teams

Teams are named groups of users that can be granted record access via sharing rules or manual sharing. Unlike roles, teams do not form a hierarchy.

```sql
CREATE TABLE platform_team (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    api_name    VARCHAR(80) NOT NULL,
    label       VARCHAR(255) NOT NULL,
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE platform_team_member (
    team_id   UUID NOT NULL REFERENCES platform_team(id) ON DELETE CASCADE,
    user_id   UUID NOT NULL REFERENCES platform_user(id),
    PRIMARY KEY (team_id, user_id)
);
```

Team membership is resolved at query time via a join on `platform_team_member`. For high-cardinality teams (>1000 members), the team's user set is cached in a materialised view refreshed on membership change.

### 6.5 Manual Sharing

Users with edit access to a record can manually share it with specific users, roles or teams. Manual shares are stored per-record:

```sql
CREATE TABLE platform_manual_share (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    object_api      VARCHAR(80) NOT NULL,
    record_id       UUID NOT NULL,
    shared_to_type  VARCHAR(20) NOT NULL CHECK (shared_to_type IN ('user', 'role', 'team')),
    shared_to_id    UUID NOT NULL,
    access_level    VARCHAR(20) NOT NULL CHECK (access_level IN ('read', 'read_write')),
    shared_by       UUID NOT NULL REFERENCES platform_user(id),
    shared_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api, record_id, shared_to_type, shared_to_id)
);

CREATE INDEX ON platform_manual_share (tenant_id, object_api, record_id);
CREATE INDEX ON platform_manual_share (shared_to_type, shared_to_id);
```

Manual shares are checked in the RLS policy via a subquery:

```sql
OR EXISTS (
    SELECT 1 FROM platform_manual_share ms
    WHERE ms.record_id = <table>.id
      AND ms.tenant_id = current_setting('app.tenant_id')::UUID
      AND (
          (ms.shared_to_type = 'user' AND ms.shared_to_id = current_setting('app.user_id')::UUID)
          OR (ms.shared_to_type = 'role' AND ms.shared_to_id IN (SELECT id FROM _role_ancestors))
          OR (ms.shared_to_type = 'team' AND EXISTS (
              SELECT 1 FROM platform_team_member tm
              WHERE tm.team_id = ms.shared_to_id
                AND tm.user_id = current_setting('app.user_id')::UUID
          ))
      )
)
```

### 6.6 Implicit Sharing

Implicit sharing grants access automatically based on relationships between records, without explicit sharing rules:

| Trigger | Access Granted |
|---------|---------------|
| **Parent-child (master-detail)** | Child record inherits parent's sharing. Users who can see the parent can see all children. |
| **Lookup ownership** | If a user owns a record that looks up to another record, they gain read access to the looked-up record. |
| **Case team / opportunity team** | Team members gain the access level specified in their team membership row. |
| **Calendar sharing** | Users granted calendar access can see events owned by the calendar's owner. |

Implicit sharing is compiled into the RLS policy as additional OR clauses referencing the related table's primary key. For master-detail, the child table's RLS policy joins to the parent:

```sql
-- Child record is visible if parent is visible
USING (
    tenant_id = current_setting('app.tenant_id')::UUID
    AND parent_id IN (
        SELECT id FROM parent_table
        WHERE <parent_rls_predicate>
    )
)
```

---

## 7. Complete RLS Policy Template

Every tenant-owned table gets a single comprehensive RLS policy that combines all layers:

```sql
CREATE POLICY <table>_security ON <table>
    USING (
        -- Layer 0: tenant isolation (always)
        tenant_id = current_setting('app.tenant_id')::UUID
        AND (
            -- Layer 1: OWD public access
            (<owd_access> IN ('public_read', 'public_read_write'))
            -- Layer 2: ownership
            OR owner_id = current_setting('app.user_id')::UUID
            -- Layer 3: role hierarchy
            OR owner_role_id IN (SELECT id FROM _role_ancestors)
            -- Layer 4: criteria-based sharing (materialised view)
            OR id IN (SELECT record_id FROM _share_<table>_criteria
                      WHERE user_id = current_setting('app.user_id')::UUID)
            -- Layer 5: manual sharing
            OR EXISTS (SELECT 1 FROM platform_manual_share ms
                       WHERE ms.record_id = <table>.id
                         AND ms.tenant_id = current_setting('app.tenant_id')::UUID
                         AND ((ms.shared_to_type = 'user' AND ms.shared_to_id = current_setting('app.user_id')::UUID)
                              OR (ms.shared_to_type = 'role' AND ms.shared_to_id IN (SELECT id FROM _role_ancestors))
                              OR (ms.shared_to_type = 'team' AND EXISTS (
                                  SELECT 1 FROM platform_team_member tm
                                  WHERE tm.team_id = ms.shared_to_id
                                    AND tm.user_id = current_setting('app.user_id')::UUID))))
            -- Layer 6: implicit sharing (master-detail parent visibility)
            OR (parent_id IS NOT NULL AND parent_id IN (
                SELECT id FROM <parent_table> WHERE <parent_rls_predicate>))
        )
    );
```

---

## 8. Write Enforcement

RLS `USING` clauses control reads. Writes are enforced by:

1. **`WITH CHECK` clauses** on RLS policies for INSERT and UPDATE, mirroring the read predicate.
2. **Application-layer validation** that checks `effective_can_create`, `effective_can_update`, `effective_can_delete` before issuing DML.
3. **Field-level write checks** that reject updates to read-only fields.

```sql
CREATE POLICY <table>_write ON <table>
    WITH CHECK (
        tenant_id = current_setting('app.tenant_id')::UUID
        AND (
            owner_id = current_setting('app.user_id')::UUID
            OR <owd_access> = 'public_read_write'
            OR EXISTS (SELECT 1 FROM _share_<table>_criteria
                       WHERE record_id = <table>.id
                         AND user_id = current_setting('app.user_id')::UUID
                         AND access_level = 'read_write')
        )
    );
```

---

## 9. Permission Cache

To avoid joining permission tables on every request, each user's effective permissions are materialised into a JSONB cache:

```sql
CREATE TABLE platform_permission_cache (
    user_id     UUID NOT NULL REFERENCES platform_user(id),
    tenant_id   UUID NOT NULL REFERENCES tenant(id),
    perms       JSONB NOT NULL,  -- {"objects": {"account": {"r":true,"w":true,"c":true,"d":false}, ...}, "fields": {...}}
    version     BIGINT NOT NULL, -- incremented on every permission change
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, tenant_id)
);
```

The cache is invalidated and rebuilt when:
- A profile, permission set or group is modified
- A user's profile or permission set assignments change
- A role hierarchy changes

Cache rebuild is asynchronous (via LISTEN/NOTIFY on permission change events) and completes within 200 ms for typical configurations.

---

## 10. Performance Guarantees at 1M Records

### 10.1 Index Strategy

Every tenant-owned table carries these indexes:

| Index | Purpose |
|-------|---------|
| `(tenant_id, id)` | Primary key with tenant prefix for partition pruning |
| `(tenant_id, owner_id)` | Ownership checks in RLS |
| `(tenant_id, owner_role_id)` | Role hierarchy checks in RLS |
| `(tenant_id, <lookup_fk>)` | Implicit sharing via master-detail |

Sharing-related indexes:

| Index | Table | Purpose |
|-------|-------|---------|
| `(record_id)` | `_share_<table>_criteria` | Criteria sharing lookup |
| `(user_id)` | `_share_<table>_criteria` | Per-user sharing set |
| `(tenant_id, object_api, record_id)` | `platform_manual_share` | Manual share lookup |
| `(shared_to_type, shared_to_id)` | `platform_manual_share` | Reverse share lookup |

### 10.2 Query Plan Targets

| Scenario | Target p99 Latency | Plan |
|----------|-------------------|------|
| List view (filtered, 50 rows) | < 50 ms | Index scan on filter + RLS bitmap AND |
| Single record fetch by ID | < 10 ms | PK index seek + RLS constant check |
| Aggregate report (COUNT/SUM) | < 200 ms | Parallel seq scan with RLS filter |
| Sharing rule refresh (materialised view) | < 5 s | Async, non-blocking |

### 10.3 Benchmark Requirements

Before this spec is marked done, the following benchmarks must pass on a machine with 4 vCPUs and 8 GB RAM:

1. **1M record list view:** Filtered query returning 50 rows completes in < 50 ms p99 over 1000 iterations with 10 concurrent users.
2. **Role hierarchy depth 10:** Ancestor materialisation completes in < 5 ms.
3. **100 sharing rules:** Criteria materialised view refresh completes in < 5 s.
4. **Permission cache rebuild:** Completes in < 200 ms after a profile change affecting 50 users.

---

## 11. Migration Path

The security model ships incrementally:

| Phase | Scope | Milestone |
|-------|-------|-----------|
| 1 | Tenant RLS + profiles + object permissions | M0 |
| 2 | Permission sets + FLS | M0 |
| 3 | OWD + role hierarchy | M1 |
| 4 | Sharing rules (criteria + owner) | M1 |
| 5 | Teams + manual sharing | M2 |
| 6 | Implicit sharing + permission cache | M2 |
| 7 | Performance benchmarks + tuning | M2 |

Each phase is independently deployable and tested. Earlier phases use simpler RLS policies that are replaced as later phases ship.

---

## 12. Audit Integration

Every security-relevant action is written to the `audit_event` table:

| Action | Entity | Before/After |
|--------|--------|-------------|
| Profile created/updated/deleted | `platform_profile` | Full row |
| Permission set assigned/unassigned | `platform_user_permission_set` | Assignment row |
| OWD changed | `platform_owd` | Old/new access level |
| Role created/moved/deleted | `platform_role` | Full row + parent change |
| Sharing rule created/updated/deleted | `platform_sharing_rule` | Full row |
| Manual share granted/revoked | `platform_manual_share` | Share row |
| Permission cache rebuilt | `platform_permission_cache` | Version number |

Audit events are immutable and hash-chained per tenant (§DESIGN.md principle 5).
---

## 13. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `profile_crud_operations` | Unit | Create, read, update, delete profile; cache invalidated |
| T2 | `permission_set_assignment_grants_access` | Integration | User with permission set can access permitted objects |
| T3 | `permission_set_unassignment_revokes_access` | Integration | Removing permission set immediately revokes access |
| T4 | `owd_private_blocks_non_owner_read` | Security | Non-owner cannot read private records without sharing |
| T5 | `owd_public_allows_all_authenticated_read` | Security | Any authenticated user reads public records |
| T6 | `role_hierarchy_grants_subordinate_access` | Integration | Manager role inherits subordinate's record access |
| T7 | `sharing_rule_criteria_opens_access` | Integration | Criteria-based rule grants read/write to matching records |
| T8 | `sharing_rule_owner_extends_access` | Integration | Owner-based rule shares records owned by specified users/groups |
| T9 | `manual_share_grants_specific_user_access` | Integration | Manual share row enables target user access |
| T10 | `manual_share_revoke_removes_access` | Integration | Deleting manual share row revokes access |
| T11 | `implicit_parent_share_cascades` | Integration | Sharing parent account shares child contacts/opportunities |
| T12 | `team_membership_grants_team_access` | Integration | Adding user to team grants team-shared record access |
| T13 | `field_level_security_hides_restricted_fields` | Security | Restricted fields return null in API response |
| T14 | `record_permission_denied_returns_403` | Security | Unauthorized read/write returns 403, not 404 |
| T15 | `rls_policy_blocks_direct_table_bypass` | Security | SQL without SET LOCAL app.tenant_id returns zero rows |
| T16 | `permission_cache_rebuild_on_profile_change` | Integration | Cache version increments; stale cache entries ignored |
| T17 | `cross_tenant_isolation_under_load` | Security | 100 concurrent tenants see only own data under stress |
| T18 | `permission_resolution_latency` | Performance | Permission check < 5ms p99 for user with 20 permission sets |
| T19 | `cache_hit_ratio_under_load` | Performance | ≥ 95% cache hit ratio at 1k req/sec |
| T20 | `audit_event_written_for_every_action` | Integrity | Every security-relevant action has corresponding audit_event row |

---

## 14. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 332 | Access control (SoD analysis, user provisioning) |
| 333 | Process control (controls testing, remediation) |
| 334 | Risk management (risk assessment, heat maps) |
| 335 | Audit management (audit plans, findings) |
| 336 | Regulatory compliance (SOX, GDPR frameworks) |
| 351 | Authorisation concept (SU24, PFCG) |
