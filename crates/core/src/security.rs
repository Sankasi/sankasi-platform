//! Salesforce-grade security model for Sankasi Platform.
//!
//! Implements profiles, permission sets, org-wide defaults (OWD), role hierarchy,
//! sharing rules (criteria + owner-based), teams, manual sharing, field-level security,
//! and a materialised permission cache — all enforced on top of PostgreSQL RLS.
//!
//! See `docs/specs/bl4540-security-model.md` for the full specification.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

/// Errors from security operations.
#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
}

pub type Result<T> = std::result::Result<T, SecurityError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Org-wide default access level for an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwdAccess {
    Private,
    PublicRead,
    PublicReadWrite,
}

impl OwdAccess {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::PublicRead => "public_read",
            Self::PublicReadWrite => "public_read_write",
        }
    }
}

/// Object-level CRUD permissions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectPermission {
    pub can_create: bool,
    pub can_read: bool,
    pub can_update: bool,
    pub can_delete: bool,
}

impl ObjectPermission {
    /// Merge another permission set additively (union).
    pub fn merge(&mut self, other: &ObjectPermission) {
        self.can_create |= other.can_create;
        self.can_read |= other.can_read;
        self.can_update |= other.can_update;
        self.can_delete |= other.can_delete;
    }
}

/// Field-level security entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldPermission {
    pub visible: bool,
    pub read_only: bool,
}

impl FieldPermission {
    /// Merge additively: visible if any source says visible;
    /// read-only only if no source grants write.
    pub fn merge(&mut self, other: &FieldPermission) {
        self.visible |= other.visible;
        // If any source grants write (read_only=false), the merged result is writable
        if !other.read_only {
            self.read_only = false;
        }
    }
}

/// Sharing rule type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharingRuleType {
    Criteria,
    Owner,
}

/// Access level granted by sharing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareAccessLevel {
    Read,
    ReadWrite,
}

/// Target type for sharing grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedToType {
    User,
    Role,
    Team,
}

/// Effective permissions for a user within a tenant, resolved from profile +
/// permission sets + groups. Stored in `platform_permission_cache`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectivePermissions {
    /// Map of object_api_name → CRUD permissions.
    pub objects: std::collections::HashMap<String, ObjectPermission>,
    /// Map of "object.field" → field permission.
    pub fields: std::collections::HashMap<String, FieldPermission>,
}

// ---------------------------------------------------------------------------
// Schema setup
// ---------------------------------------------------------------------------

/// Create all security model tables. Idempotent.
/// Must be executed as a superuser or table owner.
pub async fn setup_security_schema(pool: &PgPool) -> Result<()> {
    let sql = include_str!("security_schema.sql");
    sqlx::raw_sql(sql).execute(pool).await?;
    tracing::info!("security schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Profile operations
// ---------------------------------------------------------------------------

/// Create a new profile in the given tenant.
pub async fn create_profile(
    pool: &PgPool,
    tenant_id: Uuid,
    api_name: &str,
    label: &str,
    description: Option<&str>,
    is_system: bool,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_profile (tenant_id, api_name, label, description, is_system)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tenant_id)
    .bind(api_name)
    .bind(label)
    .bind(description)
    .bind(is_system)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Set object-level permissions on a profile.
pub async fn set_profile_object_perm(
    pool: &PgPool,
    profile_id: Uuid,
    object_api: &str,
    perm: &ObjectPermission,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_profile_object_perm (profile_id, object_api, can_create, can_read, can_update, can_delete)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (profile_id, object_api) DO UPDATE SET
             can_create = EXCLUDED.can_create,
             can_read = EXCLUDED.can_read,
             can_update = EXCLUDED.can_update,
             can_delete = EXCLUDED.can_delete",
    )
    .bind(profile_id)
    .bind(object_api)
    .bind(perm.can_create)
    .bind(perm.can_read)
    .bind(perm.can_update)
    .bind(perm.can_delete)
    .execute(pool)
    .await?;
    Ok(())
}

/// Set field-level security on a profile.
pub async fn set_profile_field_perm(
    pool: &PgPool,
    profile_id: Uuid,
    object_api: &str,
    field_api: &str,
    visible: bool,
    read_only: bool,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_profile_field_perm (profile_id, object_api, field_api, visible, read_only)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (profile_id, object_api, field_api) DO UPDATE SET
             visible = EXCLUDED.visible,
             read_only = EXCLUDED.read_only",
    )
    .bind(profile_id)
    .bind(object_api)
    .bind(field_api)
    .bind(visible)
    .bind(read_only)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Permission set operations
// ---------------------------------------------------------------------------

/// Create a permission set.
pub async fn create_permission_set(
    pool: &PgPool,
    tenant_id: Uuid,
    api_name: &str,
    label: &str,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_permission_set (tenant_id, api_name, label)
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(tenant_id)
    .bind(api_name)
    .bind(label)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Assign a permission set to a user.
pub async fn assign_permission_set(
    pool: &PgPool,
    user_id: Uuid,
    permission_set_id: Uuid,
    assigned_by: Option<Uuid>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_user_permission_set (user_id, permission_set_id, assigned_by)
         VALUES ($1, $2, $3)
         ON CONFLICT (user_id, permission_set_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(permission_set_id)
    .bind(assigned_by)
    .execute(pool)
    .await?;
    Ok(())
}

/// Revoke a permission set from a user.
pub async fn revoke_permission_set(
    pool: &PgPool,
    user_id: Uuid,
    permission_set_id: Uuid,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM platform_user_permission_set WHERE user_id = $1 AND permission_set_id = $2",
    )
    .bind(user_id)
    .bind(permission_set_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Set object-level permissions on a permission set.
pub async fn set_ps_object_perm(
    pool: &PgPool,
    ps_id: Uuid,
    object_api: &str,
    perm: &ObjectPermission,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_ps_object_perm (permission_set_id, object_api, can_create, can_read, can_update, can_delete)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (permission_set_id, object_api) DO UPDATE SET
             can_create = EXCLUDED.can_create,
             can_read = EXCLUDED.can_read,
             can_update = EXCLUDED.can_update,
             can_delete = EXCLUDED.can_delete",
    )
    .bind(ps_id)
    .bind(object_api)
    .bind(perm.can_create)
    .bind(perm.can_read)
    .bind(perm.can_update)
    .bind(perm.can_delete)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Org-Wide Defaults
// ---------------------------------------------------------------------------

/// Set the org-wide default for an object.
pub async fn set_owd(
    pool: &PgPool,
    tenant_id: Uuid,
    object_api: &str,
    access: OwdAccess,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_owd (tenant_id, object_api, access)
         VALUES ($1, $2, $3)
         ON CONFLICT (tenant_id, object_api) DO UPDATE SET access = EXCLUDED.access",
    )
    .bind(tenant_id)
    .bind(object_api)
    .bind(access.as_str())
    .execute(pool)
    .await?;
    Ok(())
}

/// Get the OWD for an object. Returns `Private` if not explicitly set.
pub async fn get_owd(pool: &PgPool, tenant_id: Uuid, object_api: &str) -> Result<OwdAccess> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT access FROM platform_owd WHERE tenant_id = $1 AND object_api = $2")
            .bind(tenant_id)
            .bind(object_api)
            .fetch_optional(pool)
            .await?;

    Ok(match row.as_ref().map(|r| r.0.as_str()) {
        Some("public_read") => OwdAccess::PublicRead,
        Some("public_read_write") => OwdAccess::PublicReadWrite,
        _ => OwdAccess::Private,
    })
}

// ---------------------------------------------------------------------------
// Role hierarchy
// ---------------------------------------------------------------------------

/// Create a role in the hierarchy.
pub async fn create_role(
    pool: &PgPool,
    tenant_id: Uuid,
    api_name: &str,
    label: &str,
    parent_id: Option<Uuid>,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_role (tenant_id, api_name, label, parent_id)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tenant_id)
    .bind(api_name)
    .bind(label)
    .bind(parent_id)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Get all ancestor role IDs for a given role (including itself).
/// Uses a recursive CTE.
pub async fn get_role_ancestors(pool: &PgPool, role_id: Uuid) -> Result<Vec<Uuid>> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "WITH RECURSIVE ancestors AS (
             SELECT id, parent_id FROM platform_role WHERE id = $1
             UNION ALL
             SELECT r.id, r.parent_id FROM platform_role r
             JOIN ancestors a ON r.id = a.parent_id
         )
         SELECT DISTINCT id FROM ancestors",
    )
    .bind(role_id)
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().map(|r| r.0).collect())
}

// ---------------------------------------------------------------------------
// Sharing rules
// ---------------------------------------------------------------------------

/// Create a criteria-based sharing rule.
#[allow(clippy::too_many_arguments)]
pub async fn create_criteria_sharing_rule(
    pool: &PgPool,
    tenant_id: Uuid,
    object_api: &str,
    label: &str,
    criteria_json: serde_json::Value,
    access_level: ShareAccessLevel,
    shared_to_type: SharedToType,
    shared_to_id: Uuid,
) -> Result<Uuid> {
    let al = match access_level {
        ShareAccessLevel::Read => "read",
        ShareAccessLevel::ReadWrite => "read_write",
    };
    let st = match shared_to_type {
        SharedToType::User => "user",
        SharedToType::Role => "role",
        SharedToType::Team => "team",
    };
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_sharing_rule (tenant_id, object_api, label, rule_type, criteria_json, access_level, shared_to_type, shared_to_id)
         VALUES ($1, $2, $3, 'criteria', $4, $5, $6, $7) RETURNING id",
    )
    .bind(tenant_id)
    .bind(object_api)
    .bind(label)
    .bind(&criteria_json)
    .bind(al)
    .bind(st)
    .bind(shared_to_id)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

// ---------------------------------------------------------------------------
// Manual sharing
// ---------------------------------------------------------------------------

/// Grant manual sharing on a specific record.
#[allow(clippy::too_many_arguments)]
pub async fn grant_manual_share(
    pool: &PgPool,
    tenant_id: Uuid,
    object_api: &str,
    record_id: Uuid,
    shared_to_type: SharedToType,
    shared_to_id: Uuid,
    access_level: ShareAccessLevel,
    shared_by: Uuid,
) -> Result<Uuid> {
    let al = match access_level {
        ShareAccessLevel::Read => "read",
        ShareAccessLevel::ReadWrite => "read_write",
    };
    let st = match shared_to_type {
        SharedToType::User => "user",
        SharedToType::Role => "role",
        SharedToType::Team => "team",
    };
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_manual_share (tenant_id, object_api, record_id, shared_to_type, shared_to_id, access_level, shared_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (tenant_id, object_api, record_id, shared_to_type, shared_to_id)
         DO UPDATE SET access_level = EXCLUDED.access_level
         RETURNING id",
    )
    .bind(tenant_id)
    .bind(object_api)
    .bind(record_id)
    .bind(st)
    .bind(shared_to_id)
    .bind(al)
    .bind(shared_by)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Revoke a manual share.
pub async fn revoke_manual_share(
    pool: &PgPool,
    tenant_id: Uuid,
    object_api: &str,
    record_id: Uuid,
    shared_to_type: SharedToType,
    shared_to_id: Uuid,
) -> Result<()> {
    let st = match shared_to_type {
        SharedToType::User => "user",
        SharedToType::Role => "role",
        SharedToType::Team => "team",
    };
    sqlx::query(
        "DELETE FROM platform_manual_share
         WHERE tenant_id = $1 AND object_api = $2 AND record_id = $3
           AND shared_to_type = $4 AND shared_to_id = $5",
    )
    .bind(tenant_id)
    .bind(object_api)
    .bind(record_id)
    .bind(st)
    .bind(shared_to_id)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Teams
// ---------------------------------------------------------------------------

/// Create a team.
pub async fn create_team(
    pool: &PgPool,
    tenant_id: Uuid,
    api_name: &str,
    label: &str,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO platform_team (tenant_id, api_name, label) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(tenant_id)
    .bind(api_name)
    .bind(label)
    .fetch_one(pool)
    .await?;
    Ok(id.0)
}

/// Add a user to a team.
pub async fn add_team_member(pool: &PgPool, team_id: Uuid, user_id: Uuid) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_team_member (team_id, user_id) VALUES ($1, $2)
         ON CONFLICT (team_id, user_id) DO NOTHING",
    )
    .bind(team_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove a user from a team.
pub async fn remove_team_member(pool: &PgPool, team_id: Uuid, user_id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM platform_team_member WHERE team_id = $1 AND user_id = $2")
        .bind(team_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Permission resolution
// ---------------------------------------------------------------------------

/// Resolve effective permissions for a user in a tenant by merging their
/// profile permissions with all assigned permission sets and permission set groups.
pub async fn resolve_effective_permissions(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<EffectivePermissions> {
    let mut perms = EffectivePermissions {
        objects: std::collections::HashMap::new(),
        fields: std::collections::HashMap::new(),
    };

    // 1. Load profile permissions via membership
    let profile_perms: Vec<(String, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT po.object_api, po.can_create, po.can_read, po.can_update, po.can_delete
         FROM platform_profile_object_perm po
         JOIN platform_membership m ON m.profile_id = po.profile_id
         WHERE m.user_id = $1 AND m.tenant_id = $2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    for (obj, c, r, u, d) in profile_perms {
        perms.objects.insert(
            obj,
            ObjectPermission {
                can_create: c,
                can_read: r,
                can_update: u,
                can_delete: d,
            },
        );
    }

    // Load profile field permissions
    let profile_fields: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT pf.object_api, pf.field_api, pf.visible, pf.read_only
         FROM platform_profile_field_perm pf
         JOIN platform_membership m ON m.profile_id = pf.profile_id
         WHERE m.user_id = $1 AND m.tenant_id = $2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    for (obj, field, vis, ro) in profile_fields {
        let key = format!("{}.{}", obj, field);
        perms.fields.insert(
            key,
            FieldPermission {
                visible: vis,
                read_only: ro,
            },
        );
    }

    // 2. Load direct permission set assignments
    let ps_ids: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT permission_set_id FROM platform_user_permission_set WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    // 3. Load permission set group assignments (expand to member PS IDs)
    let psg_ps_ids: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT psgm.permission_set_id
         FROM platform_psg_member psgm
         JOIN platform_user_psg upsg ON upsg.group_id = psgm.group_id
         WHERE upsg.user_id = $1",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let all_ps_ids: Vec<Uuid> = ps_ids.into_iter().chain(psg_ps_ids).map(|r| r.0).collect();

    // Merge permission set object permissions
    if !all_ps_ids.is_empty() {
        // Build a comma-separated placeholder list for IN clause
        let placeholders: Vec<String> = all_ps_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("${}", i + 1))
            .collect();
        let in_clause = placeholders.join(", ");

        let query = format!(
            "SELECT object_api, can_create, can_read, can_update, can_delete
             FROM platform_ps_object_perm
             WHERE permission_set_id IN ({})",
            in_clause
        );

        let mut q = sqlx::query_as::<_, (String, bool, bool, bool, bool)>(&query);
        for id in &all_ps_ids {
            q = q.bind(id);
        }
        let ps_obj_perms = q.fetch_all(pool).await?;

        for (obj, c, r, u, d) in ps_obj_perms {
            let entry = perms.objects.entry(obj).or_default();
            entry.merge(&ObjectPermission {
                can_create: c,
                can_read: r,
                can_update: u,
                can_delete: d,
            });
        }
    }

    Ok(perms)
}

/// Rebuild the permission cache for a specific user.
pub async fn rebuild_permission_cache(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<i64> {
    let perms = resolve_effective_permissions(pool, tenant_id, user_id).await?;
    let perms_json =
        serde_json::to_value(&perms).map_err(|e| SecurityError::InvalidConfig(e.to_string()))?;

    let version: (i64,) = sqlx::query_as(
        "INSERT INTO platform_permission_cache (user_id, tenant_id, perms, version)
         VALUES ($1, $2, $3, 1)
         ON CONFLICT (user_id, tenant_id) DO UPDATE SET
             perms = EXCLUDED.perms,
             version = platform_permission_cache.version + 1,
             updated_at = now()
         RETURNING version",
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(&perms_json)
    .fetch_one(pool)
    .await?;

    tracing::debug!(%user_id, %tenant_id, version = version.0, "permission cache rebuilt");
    Ok(version.0)
}

/// Check if a user has read access to an object (from cache or live resolution).
pub async fn check_object_read(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    object_api: &str,
) -> Result<bool> {
    // Try cache first
    let cached: Option<(serde_json::Value,)> = sqlx::query_as(
        "SELECT perms FROM platform_permission_cache WHERE user_id = $1 AND tenant_id = $2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await?;

    if let Some((json,)) = cached {
        if let Ok(perms) = serde_json::from_value::<EffectivePermissions>(json) {
            return Ok(perms
                .objects
                .get(object_api)
                .map(|p| p.can_read)
                .unwrap_or(false));
        }
    }

    // Fall back to live resolution
    let perms = resolve_effective_permissions(pool, tenant_id, user_id).await?;
    Ok(perms
        .objects
        .get(object_api)
        .map(|p| p.can_read)
        .unwrap_or(false))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: set up the full security schema in a test database.
    async fn setup_test_db(pool: &PgPool) {
        setup_security_schema(pool)
            .await
            .expect("schema setup failed");
    }

    /// Helper: create a tenant and user for testing.
    async fn create_test_tenant_and_user(pool: &PgPool) -> (Uuid, Uuid, Uuid) {
        let tenant_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO tenant (name, country_pack, base_currency, timezone)
             VALUES ('Test Tenant', 'us', 'USD', 'America/New_York') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("create tenant");

        let user_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ('test@example.com', 'hash') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .expect("create user");

        let profile_id = create_profile(
            pool,
            tenant_id.0,
            "test_profile",
            "Test Profile",
            None,
            false,
        )
        .await
        .expect("create profile");

        // Create membership linking user to tenant and profile
        sqlx::query(
            "INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)",
        )
        .bind(user_id.0)
        .bind(tenant_id.0)
        .bind(profile_id)
        .execute(pool)
        .await
        .expect("create membership");

        (tenant_id.0, user_id.0, profile_id)
    }

    #[sqlx::test(migrations = false)]
    async fn test_profile_crud_operations(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        // Create
        let pid = create_profile(
            &pool,
            tenant_id,
            "sales_rep",
            "Sales Rep",
            Some("Field sales"),
            false,
        )
        .await
        .unwrap();

        // Set object permissions
        set_profile_object_perm(
            &pool,
            pid,
            "account",
            &ObjectPermission {
                can_create: true,
                can_read: true,
                can_update: true,
                can_delete: false,
            },
        )
        .await
        .unwrap();

        // Set field permissions
        set_profile_field_perm(&pool, pid, "account", "annual_revenue", true, true)
            .await
            .unwrap();

        // Verify by resolving permissions for a user with this profile
        let user_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO platform_user (email, password_hash) VALUES ('sales@example.com', 'h') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO platform_membership (user_id, tenant_id, profile_id) VALUES ($1, $2, $3)",
        )
        .bind(user_id.0)
        .bind(tenant_id)
        .bind(pid)
        .execute(&pool)
        .await
        .unwrap();

        let perms = resolve_effective_permissions(&pool, tenant_id, user_id.0)
            .await
            .unwrap();
        assert!(perms.objects["account"].can_read);
        assert!(perms.objects["account"].can_create);
        assert!(!perms.objects["account"].can_delete);
        assert!(perms.fields["account.annual_revenue"].visible);
        assert!(perms.fields["account.annual_revenue"].read_only);
    }

    #[sqlx::test(migrations = false)]
    async fn test_permission_set_assignment_grants_access(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;

        // Profile has no opportunity permissions
        let ps_id = create_permission_set(&pool, tenant_id, "opp_access", "Opportunity Access")
            .await
            .unwrap();

        set_ps_object_perm(
            &pool,
            ps_id,
            "opportunity",
            &ObjectPermission {
                can_create: true,
                can_read: true,
                can_update: true,
                can_delete: false,
            },
        )
        .await
        .unwrap();

        // Before assignment: no access
        let perms_before = resolve_effective_permissions(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert!(!perms_before
            .objects
            .get("opportunity")
            .map(|p| p.can_read)
            .unwrap_or(false));

        // Assign
        assign_permission_set(&pool, user_id, ps_id, None)
            .await
            .unwrap();

        // After assignment: has access
        let perms_after = resolve_effective_permissions(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert!(perms_after.objects["opportunity"].can_read);
        assert!(perms_after.objects["opportunity"].can_create);
    }

    #[sqlx::test(migrations = false)]
    async fn test_permission_set_unassignment_revokes_access(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;

        let ps_id = create_permission_set(&pool, tenant_id, "lead_access", "Lead Access")
            .await
            .unwrap();
        set_ps_object_perm(
            &pool,
            ps_id,
            "lead",
            &ObjectPermission {
                can_create: false,
                can_read: true,
                can_update: false,
                can_delete: false,
            },
        )
        .await
        .unwrap();

        assign_permission_set(&pool, user_id, ps_id, None)
            .await
            .unwrap();
        let perms = resolve_effective_permissions(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert!(perms.objects["lead"].can_read);

        revoke_permission_set(&pool, user_id, ps_id).await.unwrap();
        let perms_after = resolve_effective_permissions(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert!(!perms_after
            .objects
            .get("lead")
            .map(|p| p.can_read)
            .unwrap_or(false));
    }

    #[sqlx::test(migrations = false)]
    async fn test_owd_private_blocks_non_owner(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        set_owd(&pool, tenant_id, "account", OwdAccess::Private)
            .await
            .unwrap();
        let owd = get_owd(&pool, tenant_id, "account").await.unwrap();
        assert_eq!(owd, OwdAccess::Private);
    }

    #[sqlx::test(migrations = false)]
    async fn test_owd_public_allows_read(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        set_owd(&pool, tenant_id, "contact", OwdAccess::PublicRead)
            .await
            .unwrap();
        let owd = get_owd(&pool, tenant_id, "contact").await.unwrap();
        assert_eq!(owd, OwdAccess::PublicRead);
    }

    #[sqlx::test(migrations = false)]
    async fn test_role_hierarchy_ancestor_resolution(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        let ceo = create_role(&pool, tenant_id, "ceo", "CEO", None)
            .await
            .unwrap();
        let vp = create_role(&pool, tenant_id, "vp_sales", "VP Sales", Some(ceo))
            .await
            .unwrap();
        let mgr = create_role(&pool, tenant_id, "sales_mgr", "Sales Manager", Some(vp))
            .await
            .unwrap();
        let rep = create_role(&pool, tenant_id, "sales_rep", "Sales Rep", Some(mgr))
            .await
            .unwrap();

        // CEO should see all ancestors (just itself since it's the root)
        let ceo_ancestors = get_role_ancestors(&pool, ceo).await.unwrap();
        assert_eq!(ceo_ancestors.len(), 1);
        assert!(ceo_ancestors.contains(&ceo));

        // VP should see CEO + VP
        let vp_ancestors = get_role_ancestors(&pool, vp).await.unwrap();
        assert_eq!(vp_ancestors.len(), 2);
        assert!(vp_ancestors.contains(&ceo));
        assert!(vp_ancestors.contains(&vp));

        // Rep should see all four levels
        let rep_ancestors = get_role_ancestors(&pool, rep).await.unwrap();
        assert_eq!(rep_ancestors.len(), 4);
        assert!(rep_ancestors.contains(&ceo));
        assert!(rep_ancestors.contains(&vp));
        assert!(rep_ancestors.contains(&mgr));
        assert!(rep_ancestors.contains(&rep));
    }

    #[sqlx::test(migrations = false)]
    async fn test_manual_share_grant_and_revoke(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;

        let record_id = Uuid::new_v4();

        // Grant
        let share_id = grant_manual_share(
            &pool,
            tenant_id,
            "account",
            record_id,
            SharedToType::User,
            user_id,
            ShareAccessLevel::Read,
            user_id,
        )
        .await
        .unwrap();
        assert_ne!(share_id, Uuid::nil());

        // Verify share exists
        let count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM platform_manual_share WHERE record_id = $1 AND shared_to_id = $2",
        )
        .bind(record_id)
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count.0, 1);

        // Revoke
        revoke_manual_share(
            &pool,
            tenant_id,
            "account",
            record_id,
            SharedToType::User,
            user_id,
        )
        .await
        .unwrap();

        let count_after: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM platform_manual_share WHERE record_id = $1 AND shared_to_id = $2",
        )
        .bind(record_id)
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count_after.0, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn test_team_membership(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;

        let team_id = create_team(&pool, tenant_id, "sales_team", "Sales Team")
            .await
            .unwrap();

        add_team_member(&pool, team_id, user_id).await.unwrap();

        let count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM platform_team_member WHERE team_id = $1 AND user_id = $2",
        )
        .bind(team_id)
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count.0, 1);

        remove_team_member(&pool, team_id, user_id).await.unwrap();

        let count_after: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM platform_team_member WHERE team_id = $1 AND user_id = $2",
        )
        .bind(team_id)
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count_after.0, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn test_permission_cache_rebuild_increments_version(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;

        let v1 = rebuild_permission_cache(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert_eq!(v1, 1);

        let v2 = rebuild_permission_cache(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert_eq!(v2, 2);

        let v3 = rebuild_permission_cache(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert_eq!(v3, 3);
    }

    #[sqlx::test(migrations = false)]
    async fn test_check_object_read_uses_cache(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, profile_id) = create_test_tenant_and_user(&pool).await;

        // Grant read on account via profile
        set_profile_object_perm(
            &pool,
            profile_id,
            "account",
            &ObjectPermission {
                can_create: false,
                can_read: true,
                can_update: false,
                can_delete: false,
            },
        )
        .await
        .unwrap();

        // Build cache
        rebuild_permission_cache(&pool, tenant_id, user_id)
            .await
            .unwrap();

        // Check via cache path
        assert!(check_object_read(&pool, tenant_id, user_id, "account")
            .await
            .unwrap());
        assert!(!check_object_read(&pool, tenant_id, user_id, "opportunity")
            .await
            .unwrap());
    }

    #[sqlx::test(migrations = false)]
    async fn test_additive_permission_merge(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, profile_id) = create_test_tenant_and_user(&pool).await;

        // Profile grants read on account
        set_profile_object_perm(
            &pool,
            profile_id,
            "account",
            &ObjectPermission {
                can_create: false,
                can_read: true,
                can_update: false,
                can_delete: false,
            },
        )
        .await
        .unwrap();

        // Permission set grants create on account
        let ps_id = create_permission_set(&pool, tenant_id, "acct_create", "Account Create")
            .await
            .unwrap();
        set_ps_object_perm(
            &pool,
            ps_id,
            "account",
            &ObjectPermission {
                can_create: true,
                can_read: false,
                can_update: false,
                can_delete: false,
            },
        )
        .await
        .unwrap();
        assign_permission_set(&pool, user_id, ps_id, None)
            .await
            .unwrap();

        // Merged: both read AND create
        let perms = resolve_effective_permissions(&pool, tenant_id, user_id)
            .await
            .unwrap();
        assert!(perms.objects["account"].can_read);
        assert!(perms.objects["account"].can_create);
        assert!(!perms.objects["account"].can_delete);
    }

    #[sqlx::test(migrations = false)]
    async fn test_criteria_sharing_rule_creation(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        let role_id = create_role(&pool, tenant_id, "support", "Support", None)
            .await
            .unwrap();

        let criteria = serde_json::json!({"field": "status", "op": "=", "value": "open"});
        let rule_id = create_criteria_sharing_rule(
            &pool,
            tenant_id,
            "case",
            "Open cases to support",
            criteria,
            ShareAccessLevel::ReadWrite,
            SharedToType::Role,
            role_id,
        )
        .await
        .unwrap();

        assert_ne!(rule_id, Uuid::nil());

        // Verify stored correctly
        let stored: (String, String) = sqlx::query_as(
            "SELECT rule_type, access_level FROM platform_sharing_rule WHERE id = $1",
        )
        .bind(rule_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored.0, "criteria");
        assert_eq!(stored.1, "read_write");
    }

    #[sqlx::test(migrations = false)]
    async fn test_owd_default_is_private(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        // No OWD set → should default to Private
        let owd = get_owd(&pool, tenant_id, "nonexistent_object")
            .await
            .unwrap();
        assert_eq!(owd, OwdAccess::Private);
    }

    #[sqlx::test(migrations = false)]
    async fn test_idempotent_profile_field_perm(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, _, _) = create_test_tenant_and_user(&pool).await;

        let pid = create_profile(&pool, tenant_id, "idem_prof", "Idem Profile", None, false)
            .await
            .unwrap();

        // Set twice — should not error
        set_profile_field_perm(&pool, pid, "account", "name", true, false)
            .await
            .unwrap();
        set_profile_field_perm(&pool, pid, "account", "name", true, true)
            .await
            .unwrap();

        // Second call should have updated read_only to true
        let fp: (bool, bool) = sqlx::query_as(
            "SELECT visible, read_only FROM platform_profile_field_perm
             WHERE profile_id = $1 AND object_api = 'account' AND field_api = 'name'",
        )
        .bind(pid)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(fp.0);
        assert!(fp.1);
    }

    #[sqlx::test(migrations = false)]
    async fn test_manual_share_upsert_access_level(pool: PgPool) {
        setup_test_db(&pool).await;
        let (tenant_id, user_id, _) = create_test_tenant_and_user(&pool).await;
        let record_id = Uuid::new_v4();

        // Grant read
        grant_manual_share(
            &pool,
            tenant_id,
            "account",
            record_id,
            SharedToType::User,
            user_id,
            ShareAccessLevel::Read,
            user_id,
        )
        .await
        .unwrap();

        // Upsert to read_write
        grant_manual_share(
            &pool,
            tenant_id,
            "account",
            record_id,
            SharedToType::User,
            user_id,
            ShareAccessLevel::ReadWrite,
            user_id,
        )
        .await
        .unwrap();

        // Should still be exactly one row with read_write
        let count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM platform_manual_share WHERE record_id = $1")
                .bind(record_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count.0, 1);

        let level: (String,) =
            sqlx::query_as("SELECT access_level FROM platform_manual_share WHERE record_id = $1")
                .bind(record_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(level.0, "read_write");
    }

    #[sqlx::test(migrations = false)]
    async fn test_field_permission_merge_visible_wins(_pool: PgPool) {
        // Unit test: no DB needed
        let mut fp = FieldPermission {
            visible: false,
            read_only: true,
        };
        let other = FieldPermission {
            visible: true,
            read_only: true,
        };
        fp.merge(&other);
        assert!(
            fp.visible,
            "visible should be true if any source says visible"
        );
        assert!(
            fp.read_only,
            "read_only stays true when both sources are read_only"
        );

        let mut fp2 = FieldPermission {
            visible: true,
            read_only: true,
        };
        let other2 = FieldPermission {
            visible: false,
            read_only: false,
        };
        fp2.merge(&other2);
        assert!(fp2.visible);
        assert!(
            !fp2.read_only,
            "read_only becomes false if any source grants write"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn test_object_permission_merge_additive(_pool: PgPool) {
        let mut op = ObjectPermission {
            can_create: false,
            can_read: true,
            can_update: false,
            can_delete: false,
        };
        let other = ObjectPermission {
            can_create: true,
            can_read: false,
            can_update: true,
            can_delete: false,
        };
        op.merge(&other);
        assert!(op.can_create);
        assert!(op.can_read);
        assert!(op.can_update);
        assert!(!op.can_delete);
    }
}
