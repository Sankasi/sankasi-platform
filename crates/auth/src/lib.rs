//! # sankasi-auth
//!
//! Authentication and authorization for the Sankasi Platform.
//! BL4638 M3 COVERAGE row 141: Login policies (IP ranges, hours, MFA).

use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors produced by the auth crate.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("policy violation: {0}")]
    PolicyViolation(String),
}

pub type Result<T> = std::result::Result<T, AuthError>;

/// An IP address range stored as strings for simplicity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpRange {
    pub start_ip: String,
    pub end_ip: String,
}

/// A time window during which login is permitted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllowedHours {
    /// Day of week: 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
    pub day_of_week: u8,
    /// Start hour (inclusive), 0-23.
    pub start_hour: u8,
    /// End hour (exclusive), 0-23.
    pub end_hour: u8,
}

/// A login policy governing when and from where a user may authenticate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginPolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub ip_ranges: Vec<IpRange>,
    pub allowed_hours: Vec<AllowedHours>,
    pub mfa_required: bool,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// A single login attempt to evaluate against policies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginAttempt {
    pub user_id: Uuid,
    pub ip_address: String,
    pub timestamp: DateTime<Utc>,
    pub mfa_verified: bool,
}

/// The outcome of evaluating a login attempt against a set of policies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginPolicyResult {
    pub allowed: bool,
    pub reason: Option<String>,
    pub matched_policy_id: Option<Uuid>,
}

/// Evaluate a login attempt against a slice of policies.
///
/// Returns `allowed=true` only if at least one active policy matches on all
/// criteria: IP range, allowed hours, and MFA requirement. If no policy
/// matches, returns `allowed=false` with reason `"no matching policy"`.
pub fn evaluate_login_policy(
    policies: &[LoginPolicy],
    attempt: &LoginAttempt,
) -> LoginPolicyResult {
    for policy in policies {
        if !policy.is_active {
            continue;
        }

        // Check IP: must match at least one range (or pass if no ranges defined)
        let ip_ok = policy.ip_ranges.is_empty()
            || policy
                .ip_ranges
                .iter()
                .any(|range| is_ip_in_range(&attempt.ip_address, range));

        if !ip_ok {
            continue;
        }

        // Check time: must fall within at least one allowed window (or pass if none defined)
        let time_ok = policy.allowed_hours.is_empty()
            || is_time_allowed(&attempt.timestamp, &policy.allowed_hours);

        if !time_ok {
            continue;
        }

        // Check MFA
        if policy.mfa_required && !attempt.mfa_verified {
            continue;
        }

        return LoginPolicyResult {
            allowed: true,
            reason: None,
            matched_policy_id: Some(policy.id),
        };
    }

    LoginPolicyResult {
        allowed: false,
        reason: Some("no matching policy".to_string()),
        matched_policy_id: None,
    }
}

/// Check whether an IP address falls within a given range using simple string
/// comparison. Supports exact match or prefix match (when start_ip equals
/// end_ip, treated as exact match; otherwise uses lexicographic ordering).
pub fn is_ip_in_range(ip: &str, range: &IpRange) -> bool {
    if range.start_ip == range.end_ip {
        return ip == range.start_ip;
    }
    // Lexicographic comparison works for fixed-width IPv4 addresses.
    ip >= range.start_ip.as_str() && ip <= range.end_ip.as_str()
}

/// Check whether a timestamp falls within any of the allowed time windows.
pub fn is_time_allowed(timestamp: &DateTime<Utc>, hours: &[AllowedHours]) -> bool {
    let weekday = timestamp.weekday().num_days_from_sunday() as u8;
    let hour = timestamp.hour() as u8;

    hours
        .iter()
        .any(|h| h.day_of_week == weekday && hour >= h.start_hour && hour < h.end_hour)
}

/// SQL DDL for creating the auth tables.
pub const CREATE_AUTH_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS auth_login_policies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    ip_ranges JSONB NOT NULL DEFAULT '[]'::jsonb,
    allowed_hours JSONB NOT NULL DEFAULT '[]'::jsonb,
    mfa_required BOOLEAN NOT NULL DEFAULT FALSE,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_auth_login_policies_tenant_id
    ON auth_login_policies (tenant_id);
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn make_policy(
        ip_ranges: Vec<IpRange>,
        allowed_hours: Vec<AllowedHours>,
        mfa_required: bool,
    ) -> LoginPolicy {
        LoginPolicy {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "test-policy".to_string(),
            ip_ranges,
            allowed_hours,
            mfa_required,
            is_active: true,
            created_at: Utc::now(),
        }
    }

    fn make_attempt(ip: &str, timestamp: DateTime<Utc>, mfa_verified: bool) -> LoginAttempt {
        LoginAttempt {
            user_id: Uuid::new_v4(),
            ip_address: ip.to_string(),
            timestamp,
            mfa_verified,
        }
    }

    #[test]
    fn test_evaluate_login_policy_allows_valid() {
        let policy = make_policy(
            vec![IpRange {
                start_ip: "192.168.1.1".to_string(),
                end_ip: "192.168.1.255".to_string(),
            }],
            vec![],
            false,
        );
        let attempt = make_attempt("192.168.1.100", Utc::now(), false);
        let result = evaluate_login_policy(&[policy], &attempt);
        assert!(result.allowed);
        assert!(result.matched_policy_id.is_some());
        assert!(result.reason.is_none());
    }

    #[test]
    fn test_evaluate_login_policy_blocks_wrong_ip() {
        let policy = make_policy(
            vec![IpRange {
                start_ip: "10.0.0.1".to_string(),
                end_ip: "10.0.0.255".to_string(),
            }],
            vec![],
            false,
        );
        let attempt = make_attempt("192.168.1.100", Utc::now(), false);
        let result = evaluate_login_policy(&[policy], &attempt);
        assert!(!result.allowed);
        assert_eq!(result.reason.as_deref(), Some("no matching policy"));
        assert!(result.matched_policy_id.is_none());
    }

    #[test]
    fn test_evaluate_login_policy_blocks_outside_hours() {
        // Allow only Monday (day 1) from 9-17
        let policy = make_policy(
            vec![],
            vec![AllowedHours {
                day_of_week: 1,
                start_hour: 9,
                end_hour: 17,
            }],
            false,
        );
        // Tuesday Dec 8 2026 at 10:00 UTC
        let tuesday_10am = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();
        let attempt = make_attempt("10.0.0.1", tuesday_10am, false);
        let result = evaluate_login_policy(&[policy], &attempt);
        assert!(!result.allowed);
        assert_eq!(result.reason.as_deref(), Some("no matching policy"));
    }

    #[test]
    fn test_evaluate_login_policy_requires_mfa() {
        let policy = make_policy(vec![], vec![], true);
        let attempt = make_attempt("10.0.0.1", Utc::now(), false);
        let result = evaluate_login_policy(&[policy], &attempt);
        assert!(!result.allowed);
        assert_eq!(result.reason.as_deref(), Some("no matching policy"));
    }

    #[test]
    fn test_is_time_allowed_within_window() {
        let hours = vec![AllowedHours {
            day_of_week: 1,
            start_hour: 9,
            end_hour: 17,
        }];
        // Monday Dec 7 2026 at 12:00 UTC
        let monday_noon = Utc.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
        assert!(is_time_allowed(&monday_noon, &hours));
    }

    #[test]
    fn test_is_time_allowed_outside_window() {
        let hours = vec![AllowedHours {
            day_of_week: 1,
            start_hour: 9,
            end_hour: 17,
        }];
        // Monday Dec 7 2026 at 20:00 UTC
        let monday_evening = Utc.with_ymd_and_hms(2026, 12, 7, 20, 0, 0).unwrap();
        assert!(!is_time_allowed(&monday_evening, &hours));
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 135: profiles and permission sets
// ---------------------------------------------------------------------------

/// BL4666 row 135: a named profile (or permission set) granting object-level
/// CRUD plus field-level read/edit, per tenant.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PermissionSet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Whether this is a full login profile (a profile) or an add-on set.
    pub is_profile: bool,
    /// object_api_name -> "CRUD" letters (C R U D subset).
    pub object_permissions: std::collections::BTreeMap<String, String>,
    /// "object.field" -> "R" (read) or "RW" (read+edit).
    pub field_permissions: std::collections::BTreeMap<String, String>,
}

/// BL4666 row 135: validate a permission set. CRUD letters must be a subset of
/// "CRUD", field permissions of "RW", names are required, and a field
/// permission may only be granted on an object the set can read.
pub fn validate_permission_set(ps: &PermissionSet) -> std::result::Result<(), String> {
    if ps.name.trim().is_empty() {
        return Err("permission set name is required".into());
    }
    for (object, letters) in &ps.object_permissions {
        if object.trim().is_empty() {
            return Err("object permissions must name an object".into());
        }
        if letters.is_empty()
            || !letters.chars().all(|c| "CRUD".contains(c))
            || letters
                .chars()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != letters.len()
        {
            return Err(format!(
                "object {object} permissions must be a subset of CRUD"
            ));
        }
    }
    for (field, letters) in &ps.field_permissions {
        if letters.is_empty()
            || !letters.chars().all(|c| "RW".contains(c))
            || letters
                .chars()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != letters.len()
        {
            return Err(format!("field {field} permissions must be R or RW"));
        }
        let object = field.split('.').next().unwrap_or("");
        if !ps.object_permissions.contains_key(object) {
            return Err(format!(
                "field {field} grants access to unreadable object {object}"
            ));
        }
    }
    Ok(())
}

/// BL4666 row 135: can this set perform `action` (C/R/U/D) on `object`?
pub fn can(ps: &PermissionSet, object: &str, action: char) -> bool {
    ps.object_permissions
        .get(object)
        .map(|letters| letters.contains(action))
        .unwrap_or(false)
}

#[cfg(test)]
mod bl4666_tests {
    use super::*;

    fn profile() -> PermissionSet {
        let mut objects = std::collections::BTreeMap::new();
        objects.insert("account".to_string(), "CR".to_string());
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("account.industry".to_string(), "RW".to_string());
        PermissionSet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Sales Rep".into(),
            is_profile: true,
            object_permissions: objects,
            field_permissions: fields,
        }
    }

    #[test]
    fn bl4666_permission_set_accepts_valid_record() {
        assert!(validate_permission_set(&profile()).is_ok());
    }

    #[test]
    fn bl4666_permission_set_rejects_bad_letters_and_blank_name() {
        let mut ps = profile();
        ps.name = " ".into();
        assert!(validate_permission_set(&ps).is_err());
        let mut ps = profile();
        ps.object_permissions.insert("lead".into(), "CRX".into());
        assert!(validate_permission_set(&ps).is_err());
        let mut ps = profile();
        ps.field_permissions
            .insert("account.industry".into(), "RWX".into());
        assert!(validate_permission_set(&ps).is_err());
    }

    #[test]
    fn bl4666_field_permission_requires_readable_object() {
        let mut ps = profile();
        ps.field_permissions
            .insert("lead.company".into(), "R".into());
        let err = validate_permission_set(&ps).unwrap_err();
        assert!(err.contains("unreadable object"), "{err}");
    }

    #[test]
    fn bl4666_can_checks_crud_letters() {
        let ps = profile();
        assert!(can(&ps, "account", 'C'));
        assert!(can(&ps, "account", 'R'));
        assert!(!can(&ps, "account", 'D'));
        assert!(!can(&ps, "lead", 'R'));
    }
}

// ---------------------------------------------------------------------------
// BL4763 COVERAGE rows 136-140: field-level security, org-wide defaults,
// role hierarchy, sharing rules, manual sharing and teams
// ---------------------------------------------------------------------------

/// BL4763 row 136: field-level security — may this permission set read ('R')
/// or edit ('W') one field? A field the set never mentions grants nothing,
/// even when the set can read the whole object.
pub fn can_field(ps: &PermissionSet, field: &str, action: char) -> bool {
    ps.field_permissions
        .get(field)
        .map(|letters| letters.contains(action))
        .unwrap_or(false)
}

/// BL4763 row 137: an object's org-wide default — the baseline record access
/// every user starts from before sharing widens it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum OrgWideDefault {
    /// Only the record's owner (and, row 138, roles above the owner) see it.
    Private,
    /// Everybody in the tenant may read every record of the object.
    Read,
    /// Everybody in the tenant may read and edit every record.
    ReadWrite,
}

/// BL4763 row 137: the baseline access a user has on one record under the
/// object's org-wide default, before sharing rules widen it. Returns
/// "None", "Read" or "ReadWrite".
pub fn baseline_record_access(owd: OrgWideDefault, owns_record: bool) -> &'static str {
    match owd {
        OrgWideDefault::ReadWrite => "ReadWrite",
        OrgWideDefault::Read => "Read",
        OrgWideDefault::Private => {
            if owns_record {
                "ReadWrite"
            } else {
                "None"
            }
        }
    }
}

/// BL4763 row 138: one role in the tenant's role hierarchy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Role {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub parent_id: Option<Uuid>,
}

/// The tenant's role hierarchy: every role has at most one parent, and a
/// viewer sees the records of every role at or below their own.
#[derive(Debug, Clone, Default)]
pub struct RoleHierarchy {
    roles: std::collections::BTreeMap<Uuid, Role>,
}

impl RoleHierarchy {
    pub fn new(roles: Vec<Role>) -> Self {
        Self {
            roles: roles.into_iter().map(|r| (r.id, r)).collect(),
        }
    }

    /// The role itself followed by its ancestors up to the root, cycle-safe.
    pub fn ancestors(&self, role_id: Uuid) -> Vec<Uuid> {
        let mut chain = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut cur = Some(role_id);
        while let Some(id) = cur {
            if !seen.insert(id) {
                break; // a cycle may never hang the access resolution
            }
            chain.push(id);
            cur = self.roles.get(&id).and_then(|r| r.parent_id);
        }
        chain
    }

    /// BL4763 row 138: may `viewer_role` see records owned by `owner_role`?
    /// True when the viewer sits at or above the owner in the hierarchy.
    pub fn role_sees_owner_records(&self, viewer_role: Uuid, owner_role: Uuid) -> bool {
        self.ancestors(owner_role).contains(&viewer_role)
    }
}

/// BL4763 row 139: what a sharing rule grants — read, or read plus edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharingAccess {
    Read,
    ReadWrite,
}

impl SharingAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            SharingAccess::Read => "Read",
            SharingAccess::ReadWrite => "ReadWrite",
        }
    }
}

/// BL4763 row 139: one sharing rule. An owner-based rule shares every record
/// owned by `owner_role_id`; a criteria rule shares every record whose fields
/// carry exactly the criteria values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharingRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object: String,
    pub basis_owner_based: bool,
    /// Owner-based rules: the owner role whose records are shared.
    pub owner_role_id: Option<Uuid>,
    /// Criteria rules: record field -> required value.
    pub criteria: std::collections::BTreeMap<String, String>,
    pub shared_to_role_id: Uuid,
    pub access: SharingAccess,
}

/// BL4763 row 139: the strongest access the object's sharing rules grant
/// `viewer_role` on one record, or None when no rule matches.
pub fn sharing_rule_access(
    rules: &[SharingRule],
    object: &str,
    record: &std::collections::BTreeMap<String, String>,
    owner_role: Uuid,
    viewer_role: Uuid,
) -> Option<SharingAccess> {
    let mut best: Option<SharingAccess> = None;
    for rule in rules {
        if rule.object != object || rule.shared_to_role_id != viewer_role {
            continue;
        }
        let matched = if rule.basis_owner_based {
            rule.owner_role_id == Some(owner_role)
        } else {
            rule.criteria
                .iter()
                .all(|(field, want)| record.get(field).map(|got| got == want).unwrap_or(false))
        };
        if matched {
            best = Some(match best {
                Some(SharingAccess::ReadWrite) | Some(SharingAccess::Read)
                    if best == Some(SharingAccess::ReadWrite) =>
                {
                    SharingAccess::ReadWrite
                }
                _ => match (best, rule.access) {
                    (_, SharingAccess::ReadWrite) | (Some(SharingAccess::ReadWrite), _) => {
                        SharingAccess::ReadWrite
                    }
                    _ => SharingAccess::Read,
                },
            });
        }
    }
    best
}

/// BL4763 row 140: a sharing team — a named group of users records can be
/// shared with as one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub member_user_ids: Vec<Uuid>,
}

impl Team {
    pub fn has_member(&self, user_id: Uuid) -> bool {
        self.member_user_ids.contains(&user_id)
    }
}

/// BL4763 row 140: one manual share of a single record to a user or a team.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualShare {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object: String,
    pub record_id: Uuid,
    pub granted_to_user_id: Option<Uuid>,
    pub granted_to_team_id: Option<Uuid>,
    pub access: SharingAccess,
}

/// BL4763 row 140: the strongest access the manual shares grant `user_id`
/// on one record — directly, or through a team they belong to.
pub fn manual_share_access(
    shares: &[ManualShare],
    teams: &[Team],
    object: &str,
    record_id: Uuid,
    user_id: Uuid,
) -> Option<SharingAccess> {
    let mut best: Option<SharingAccess> = None;
    for share in shares {
        if share.object != object || share.record_id != record_id {
            continue;
        }
        let for_user = share.granted_to_user_id == Some(user_id)
            || share
                .granted_to_team_id
                .map(|tid| teams.iter().any(|t| t.id == tid && t.has_member(user_id)))
                .unwrap_or(false);
        if for_user {
            best = Some(match (best, share.access) {
                (Some(SharingAccess::ReadWrite), _) | (_, SharingAccess::ReadWrite) => {
                    SharingAccess::ReadWrite
                }
                _ => SharingAccess::Read,
            });
        }
    }
    best
}

/// BL4763 rows 137-140: the full record-access resolution the platform's
/// RLS layer performs: start from the object's org-wide default, widen
/// through the role hierarchy, then criteria and owner-based sharing rules,
/// then manual shares and team membership. Returns "None", "Read" or
/// "ReadWrite".
#[allow(clippy::too_many_arguments)]
pub fn record_access(
    owd: OrgWideDefault,
    owns_record: bool,
    hierarchy: &RoleHierarchy,
    owner_role: Uuid,
    viewer_role: Uuid,
    viewer_user: Uuid,
    rules: &[SharingRule],
    object: &str,
    record: &std::collections::BTreeMap<String, String>,
    record_id: Uuid,
    shares: &[ManualShare],
    teams: &[Team],
) -> &'static str {
    let rank = |a: &str| match a {
        "ReadWrite" => 2,
        "Read" => 1,
        _ => 0,
    };
    let mut best = baseline_record_access(owd, owns_record);
    // row 138: a viewer above the owner in the hierarchy sees the record
    if rank(best) < 1 && hierarchy.role_sees_owner_records(viewer_role, owner_role) {
        best = "Read";
    }
    // row 139: sharing rules
    if let Some(access) = sharing_rule_access(rules, object, record, owner_role, viewer_role) {
        if rank(best) < rank(access.as_str()) {
            best = access.as_str();
        }
    }
    // row 140: manual shares and teams
    if let Some(access) = manual_share_access(shares, teams, object, record_id, viewer_user) {
        if rank(best) < rank(access.as_str()) {
            best = access.as_str();
        }
    }
    best
}

#[cfg(test)]
mod bl4763_tests {
    use super::*;

    fn ps() -> PermissionSet {
        let mut objects = std::collections::BTreeMap::new();
        objects.insert("account".to_string(), "CRUD".to_string());
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("account.industry".to_string(), "R".to_string());
        fields.insert("account.name".to_string(), "RW".to_string());
        PermissionSet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Sales".into(),
            is_profile: true,
            object_permissions: objects,
            field_permissions: fields,
        }
    }

    /// BL4763 row 136: field-level security grants exactly the letters the
    /// field carries, and nothing for unlisted fields.
    #[test]
    fn bl4763_field_permission_grants_read_and_edit_separately() {
        let ps = ps();
        assert!(can_field(&ps, "account.industry", 'R'));
        assert!(!can_field(&ps, "account.industry", 'W'));
        assert!(can_field(&ps, "account.name", 'R'));
        assert!(can_field(&ps, "account.name", 'W'));
        // an object the set can read at CRUD level still hides unlisted fields
        assert!(!can_field(&ps, "account.region", 'R'));
        // and a field on an unreadable object grants nothing either way
        assert!(!can_field(&ps, "lead.company", 'R'));
    }

    /// BL4763 row 137: org-wide defaults — Private is owner-only, Read opens
    /// every record to reading, ReadWrite opens every record to editing.
    #[test]
    fn bl4763_org_wide_defaults_baseline_access() {
        use OrgWideDefault::{Private, Read, ReadWrite};
        assert_eq!(baseline_record_access(Private, true), "ReadWrite");
        assert_eq!(baseline_record_access(Private, false), "None");
        assert_eq!(baseline_record_access(Read, false), "Read");
        assert_eq!(baseline_record_access(ReadWrite, false), "ReadWrite");
    }

    fn roles() -> (RoleHierarchy, Uuid, Uuid, Uuid) {
        let ceo = Role {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "CEO".into(),
            parent_id: None,
        };
        let manager = Role {
            id: Uuid::new_v4(),
            tenant_id: ceo.tenant_id,
            name: "Sales Manager".into(),
            parent_id: Some(ceo.id),
        };
        let rep = Role {
            id: Uuid::new_v4(),
            tenant_id: ceo.tenant_id,
            name: "Sales Rep".into(),
            parent_id: Some(manager.id),
        };
        (
            RoleHierarchy::new(vec![ceo.clone(), manager.clone(), rep.clone()]),
            ceo.id,
            manager.id,
            rep.id,
        )
    }

    /// BL4763 row 138: role hierarchy — a manager sees their reps' records,
    /// a rep never sees the manager's, and a cycle cannot hang resolution.
    #[test]
    fn bl4763_role_hierarchy_manager_sees_down_not_up() {
        let (h, ceo, manager, rep) = roles();
        assert!(h.role_sees_owner_records(manager, rep));
        assert!(h.role_sees_owner_records(manager, manager));
        assert!(h.role_sees_owner_records(ceo, rep));
        assert!(!h.role_sees_owner_records(rep, manager));
        assert!(!h.role_sees_owner_records(rep, ceo));
        // a cycle (rep -> manager -> rep) resolves without hanging
        let cyclic = vec![
            Role {
                id: manager,
                tenant_id: Uuid::new_v4(),
                name: "m".into(),
                parent_id: Some(rep),
            },
            Role {
                id: rep,
                tenant_id: Uuid::new_v4(),
                name: "r".into(),
                parent_id: Some(manager),
            },
        ];
        let h2 = RoleHierarchy::new(cyclic);
        assert_eq!(h2.ancestors(rep).len(), 2);
    }

    fn rule(basis_owner: bool, shared_to: Uuid, access: SharingAccess) -> SharingRule {
        let mut criteria = std::collections::BTreeMap::new();
        if !basis_owner {
            criteria.insert("industry".to_string(), "Banking".to_string());
        }
        SharingRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object: "account".into(),
            basis_owner_based: basis_owner,
            owner_role_id: if basis_owner { Some(shared_to) } else { None },
            criteria,
            shared_to_role_id: shared_to,
            access,
        }
    }

    /// BL4763 row 139: owner-based and criteria sharing rules grant exactly
    /// the matching viewer role the rule's access, and nothing otherwise.
    #[test]
    fn bl4763_sharing_rules_owner_and_criteria_match() {
        let (_, _, manager, rep) = roles();
        let mut record = std::collections::BTreeMap::new();
        record.insert("industry".to_string(), "Banking".to_string());
        let rules = vec![
            rule(true, manager, SharingAccess::Read),
            rule(false, rep, SharingAccess::ReadWrite),
        ];
        // owner-based: the manager role reads records owned by itself
        assert_eq!(
            sharing_rule_access(&rules, "account", &record, manager, manager),
            Some(SharingAccess::Read)
        );
        // criteria: the rep role edits Banking accounts whatever the owner
        assert_eq!(
            sharing_rule_access(&rules, "account", &record, rep, rep),
            Some(SharingAccess::ReadWrite)
        );
        // criteria: a non-Banking record matches nothing
        let mut other = std::collections::BTreeMap::new();
        other.insert("industry".to_string(), "Retail".to_string());
        assert_eq!(
            sharing_rule_access(&rules, "account", &other, rep, rep),
            None
        );
        // and rules on another object never leak
        assert_eq!(sharing_rule_access(&rules, "lead", &record, rep, rep), None);
    }

    fn team_with(user: Uuid) -> Team {
        Team {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Loop Account Team".into(),
            member_user_ids: vec![user],
        }
    }

    /// BL4763 row 140: manual shares reach the granted user directly and
    /// team members through their team, with ReadWrite winning over Read.
    #[test]
    fn bl4763_manual_shares_user_and_team() {
        let user = Uuid::new_v4();
        let outsider = Uuid::new_v4();
        let team = team_with(user);
        let record_id = Uuid::new_v4();
        let shares = vec![
            ManualShare {
                id: Uuid::new_v4(),
                tenant_id: team.tenant_id,
                object: "account".into(),
                record_id,
                granted_to_user_id: Some(user),
                granted_to_team_id: None,
                access: SharingAccess::Read,
            },
            ManualShare {
                id: Uuid::new_v4(),
                tenant_id: team.tenant_id,
                object: "account".into(),
                record_id,
                granted_to_user_id: None,
                granted_to_team_id: Some(team.id),
                access: SharingAccess::ReadWrite,
            },
        ];
        // direct share + team share: the strongest wins
        assert_eq!(
            manual_share_access(
                &shares,
                std::slice::from_ref(&team),
                "account",
                record_id,
                user
            ),
            Some(SharingAccess::ReadWrite)
        );
        // a non-member sees nothing through the team
        assert_eq!(
            manual_share_access(
                &shares,
                std::slice::from_ref(&team),
                "account",
                record_id,
                outsider
            ),
            None
        );
        // another record of the same object is not shared
        assert_eq!(
            manual_share_access(
                &shares,
                std::slice::from_ref(&team),
                "account",
                Uuid::new_v4(),
                user
            ),
            None
        );
    }

    /// BL4763 rows 137-140 end to end: under a Private org-wide default a
    /// Banking record owned by a rep is invisible to the manager's peer,
    /// visible read-only to the manager via the hierarchy, editable by a
    /// rep through the criteria rule, and editable by an outside specialist
    /// through a team manual share — each layer only ever widens access.
    #[test]
    fn bl4763_record_access_resolves_end_to_end() {
        let (h, _ceo, manager, rep) = roles();
        let peer_rep = Uuid::new_v4();
        let peer_user = Uuid::new_v4();
        let specialist = Uuid::new_v4();
        let specialist_role = Uuid::new_v4();
        let record_id = Uuid::new_v4();
        let mut record = std::collections::BTreeMap::new();
        record.insert("industry".to_string(), "Banking".to_string());
        let rules = vec![rule(false, rep, SharingAccess::ReadWrite)];
        let team = team_with(specialist);
        let shares = vec![ManualShare {
            id: Uuid::new_v4(),
            tenant_id: team.tenant_id,
            object: "account".into(),
            record_id,
            granted_to_user_id: None,
            granted_to_team_id: Some(team.id),
            access: SharingAccess::ReadWrite,
        }];
        let resolve = |viewer_role: Uuid, viewer_user: Uuid, owns: bool| {
            record_access(
                OrgWideDefault::Private,
                owns,
                &h,
                rep,
                viewer_role,
                viewer_user,
                &rules,
                "account",
                &record,
                record_id,
                &shares,
                std::slice::from_ref(&team),
            )
        };
        // the owner edits their own record
        assert_eq!(resolve(rep, specialist, true), "ReadWrite");
        // a peer rep under Private sees nothing (and is not on the team)
        assert_eq!(resolve(peer_rep, peer_user, false), "None");
        // the manager reads it through the hierarchy alone: their user is on
        // no team and no rule grants the manager role, so only row 138 opens it
        assert_eq!(resolve(manager, peer_user, false), "Read");
        // a rep edits it through the criteria sharing rule
        assert_eq!(resolve(rep, specialist, false), "ReadWrite");
        // the specialist edits it through the team manual share
        assert_eq!(resolve(specialist_role, specialist, false), "ReadWrite");
    }
}

// ---------------------------------------------------------------------------
// BL4773 COVERAGE row 142: session management (timeouts, concurrent sessions)
// ---------------------------------------------------------------------------

/// BL4773 row 142: the session policy a tenant enforces on every login
/// session: an idle timeout, an absolute lifetime cap and a cap on how many
/// concurrent sessions one user may hold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionPolicy {
    /// A session idle longer than this many seconds is invalid.
    pub idle_timeout_secs: i64,
    /// A session older than this many seconds is invalid no matter how
    /// recently it was used (absolute lifetime).
    pub max_lifetime_secs: i64,
    /// At most this many live sessions per user; the oldest-idle one is
    /// evicted when a new login pushes past the cap.
    pub max_concurrent_sessions: usize,
}

/// A login session whose validity is judged against a [`SessionPolicy`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSession {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub created_at: DateTime<Utc>,
    /// Last time the session was used; `touch_session` advances it.
    pub last_active_at: DateTime<Utc>,
}

/// Why a session was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRejection {
    /// Idle longer than the policy's idle timeout.
    IdleTimeout,
    /// Older than the policy's absolute lifetime.
    LifetimeExpired,
}

/// BL4773 row 142: validate one session at `now` against the policy.
/// Returns Err with the reason when the session must not continue.
pub fn validate_session(
    policy: &SessionPolicy,
    session: &UserSession,
    now: DateTime<Utc>,
) -> std::result::Result<(), SessionRejection> {
    let idle = (now - session.last_active_at).num_seconds();
    if idle > policy.idle_timeout_secs {
        return Err(SessionRejection::IdleTimeout);
    }
    let age = (now - session.created_at).num_seconds();
    if age > policy.max_lifetime_secs {
        return Err(SessionRejection::LifetimeExpired);
    }
    Ok(())
}

/// BL4773 row 142: record activity on a session (advances the idle clock).
pub fn touch_session(session: &mut UserSession, now: DateTime<Utc>) {
    session.last_active_at = now;
}

/// BL4773 row 142: which live session to evict when a user at the
/// concurrent-session cap opens one more — the least recently active one
/// (LRU). Returns None when the user is under the cap.
pub fn session_to_evict<'a>(
    policy: &SessionPolicy,
    sessions: &'a [UserSession],
    user_id: Uuid,
) -> Option<&'a UserSession> {
    let mine: Vec<&UserSession> = sessions.iter().filter(|s| s.user_id == user_id).collect();
    if mine.len() < policy.max_concurrent_sessions {
        return None;
    }
    mine.iter().min_by_key(|s| s.last_active_at).copied()
}

#[cfg(test)]
mod bl4773_session_tests {
    use super::*;
    use chrono::TimeZone;

    fn policy() -> SessionPolicy {
        SessionPolicy {
            idle_timeout_secs: 900,
            max_lifetime_secs: 86_400,
            max_concurrent_sessions: 3,
        }
    }

    fn session(created: i64, active: i64) -> UserSession {
        let t0 = Utc.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
        UserSession {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            created_at: t0 + chrono::Duration::seconds(created),
            last_active_at: t0 + chrono::Duration::seconds(active),
        }
    }

    /// BL4773 row 142: a fresh session validates; one idle past the timeout
    /// is rejected as IdleTimeout even when young.
    #[test]
    fn bl4773_session_idle_timeout_rejects_stale_session() {
        let p = policy();
        let now = Utc.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
        let fresh = session(0, 0);
        assert!(validate_session(&p, &fresh, now).is_ok());
        // idle 901 s but only 60 s old: idle timeout fires first
        let stale = session(0, -901);
        assert_eq!(
            validate_session(&p, &stale, now),
            Err(SessionRejection::IdleTimeout)
        );
    }

    /// BL4773 row 142: the absolute lifetime cap invalidates a session even
    /// when it was just touched, and touching a live session keeps it valid.
    #[test]
    fn bl4773_session_lifetime_cap_and_touch() {
        let p = policy();
        let now = Utc.with_ymd_and_hms(2026, 12, 7, 12, 0, 0).unwrap();
        // created 86_401 s ago but active right now: lifetime fires
        let old = session(-86_401, 0);
        assert_eq!(
            validate_session(&p, &old, now),
            Err(SessionRejection::LifetimeExpired)
        );
        // a touched live session stays valid
        let mut live = session(-3_600, -600);
        touch_session(&mut live, now);
        assert!(validate_session(&p, &live, now).is_ok());
    }

    /// BL4773 row 142: at the concurrent cap the least recently active
    /// session is the eviction candidate; under the cap nothing is evicted,
    /// and another user's sessions are never candidates.
    #[test]
    fn bl4773_concurrent_session_limit_evicts_lru() {
        let p = policy();
        let mut me = session(0, -100);
        let mut lru = session(0, -800);
        let mut other = session(0, -10);
        other.user_id = Uuid::new_v4();
        // the three "mine" sessions must share one user_id (the helper makes each unique)
        lru.user_id = me.user_id;
        let third_id = Uuid::new_v4();
        let mut third = session(0, -50);
        third.user_id = me.user_id;
        let sessions = vec![me.clone(), lru.clone(), other];
        // 2 of mine (< cap 3): no eviction
        assert!(session_to_evict(&p, &sessions, me.user_id).is_none());
        // a third of mine: the 800 s-idle one is the LRU candidate
        me.last_active_at = Utc.with_ymd_and_hms(2026, 12, 7, 11, 58, 20).unwrap();
        let full = vec![me.clone(), lru.clone(), third];
        let victim = session_to_evict(&p, &full, me.user_id).unwrap().id;
        assert_eq!(
            victim, lru.id,
            "the least recently active session is evicted"
        );
        assert_ne!(victim, third_id);
    }
}
