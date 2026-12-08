//! BL4851 — COVERAGE rows 77 and 78 wired to a real shipped path: persistent,
//! tenant-scoped DB-backed community moderation and community single sign-on.
//!
//! Row 77 (content moderation): a community member flags a post; the flag and
//! the moderation state persist in `portal_content_moderation`, the shipped
//! domain rules from [`crate::bl4685_moderation`] decide when the item lands
//! in the queue, and a moderator decision (approve/remove) is written back.
//!
//! Row 78 (single sign-on for communities): a community's identity-provider
//! configuration persists in `portal_community_idp`, the SSO login path
//! validates the configuration and the provider's ID-token claims through
//! [`crate::bl4828_sso`] and resolves (or provisions) the portal external
//! user — the same `portal_external_user` rows the shipped portal auth uses.

use crate::bl4685_moderation::{ContentFlag, ContentType, FlagReason, ModerationItem, ModerationState};
use crate::bl4828_sso::{IdTokenClaims, IdentityProviderConfig, SsoProtocol};
use crate::{ExternalUser, PortalError, Result};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// DDL for the community moderation and SSO tables. Idempotent; part of the
/// shipped portal schema setup.
pub const COMMUNITY_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS portal_content_moderation (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    content_id      UUID NOT NULL,
    content_type    VARCHAR(20) NOT NULL CHECK (content_type IN ('post','comment','review','question','answer')),
    state           VARCHAR(20) NOT NULL CHECK (state IN ('visible','flagged','approved','removed')),
    decided_by      UUID,
    decided_at      TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, content_type, content_id)
);

CREATE TABLE IF NOT EXISTS portal_content_flag (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    moderation_id   UUID NOT NULL REFERENCES portal_content_moderation(id) ON DELETE CASCADE,
    content_id      UUID NOT NULL,
    content_type    VARCHAR(20) NOT NULL,
    flagged_by      UUID NOT NULL,
    reason          VARCHAR(20) NOT NULL CHECK (reason IN ('spam','abuse','off_topic','misinformation','other')),
    detail          TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (moderation_id, flagged_by)
);

CREATE TABLE IF NOT EXISTS portal_community_idp (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    portal_id       UUID NOT NULL REFERENCES portal_configuration(id) ON DELETE CASCADE,
    protocol        VARCHAR(10) NOT NULL CHECK (protocol IN ('oidc','saml')),
    issuer          TEXT NOT NULL,
    client_id       TEXT NOT NULL,
    redirect_uri    TEXT NOT NULL,
    scopes          JSONB NOT NULL DEFAULT '["openid"]',
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, portal_id)
);
"#;

/// Apply the community tables. Called by the shipped portal schema setup so
/// every portal deployment gets them.
pub async fn setup_community_schema(pool: &PgPool) -> Result<()> {
    sqlx::raw_sql(COMMUNITY_SCHEMA_SQL).execute(pool).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Row 77 — moderation over the shipped domain rules, persisted
// ---------------------------------------------------------------------------

/// A member flags a piece of community content. The first flag creates the
/// moderation item (visible); once the distinct flagger count reaches
/// `auto_threshold` the shipped rule moves it into the moderation queue.
/// Every flag row is persisted; a duplicate flagger is rejected.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
pub async fn flag_community_content(
    pool: &PgPool,
    tenant_id: Uuid,
    content_id: Uuid,
    content_type: ContentType,
    flagged_by: Uuid,
    reason: FlagReason,
    detail: Option<&str>,
    auto_threshold: u32,
) -> Result<ModerationState> {
    // Load (or create) the persistent moderation item.
    #[allow(clippy::type_complexity)]
    let existing: Option<(Uuid, String, Option<Uuid>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT id, state, decided_by, decided_at FROM portal_content_moderation
         WHERE tenant_id = $1 AND content_type = $2 AND content_id = $3",
    )
    .bind(tenant_id)
    .bind(content_type.as_str())
    .bind(content_id)
    .fetch_optional(pool)
    .await?;

    let existing_id = existing.as_ref().map(|r| r.0);
    let mut item = match existing {
        Some((_, state, decided_by, decided_at)) => {
            let mut it = ModerationItem::new(tenant_id, content_id, content_type);
            it.state = parse_state(&state)?;
            it.decided_by = decided_by;
            it.decided_at = decided_at;
            // Replay persisted flags so the unique-flagger guard works.
            #[allow(clippy::type_complexity)]
            let rows: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT flagged_by, reason FROM portal_content_flag WHERE moderation_id = $1",
            )
            .bind(existing_id.ok_or_else(|| PortalError::NotFound("moderation row".into()))?)
            .fetch_all(pool)
            .await?;
            for (by, r) in rows {
                let f = ContentFlag {
                    id: Uuid::new_v4(),
                    tenant_id,
                    content_id,
                    content_type,
                    flagged_by: by,
                    reason: parse_reason(&r)?,
                    detail: None,
                    created_at: Utc::now(),
                };
                // Already-queued items keep their state on replay.
                let _ = it.flag(f, u32::MAX);
            }
            it
        }
        None => ModerationItem::new(tenant_id, content_id, content_type),
    };

    let moderation_id = match existing_id {
        Some(id) => id,
        None => {
            let (id,): (Uuid,) = sqlx::query_as(
                "INSERT INTO portal_content_moderation (tenant_id, content_id, content_type, state)
                 VALUES ($1, $2, $3, 'visible') RETURNING id",
            )
            .bind(tenant_id)
            .bind(content_id)
            .bind(content_type.as_str())
            .fetch_one(pool)
            .await?;
            id
        }
    };

    let flag = ContentFlag {
        id: Uuid::new_v4(),
        tenant_id,
        content_id,
        content_type,
        flagged_by,
        reason,
        detail: detail.map(str::trim).filter(|d| !d.is_empty()).map(String::from),
        created_at: Utc::now(),
    };
    let flag_detail = flag.detail.clone();
    let new_state = item
        .flag(flag, auto_threshold)
        .map_err(PortalError::Validation)?;

    sqlx::query(
        "INSERT INTO portal_content_flag (tenant_id, moderation_id, content_id, content_type, flagged_by, reason, detail)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(tenant_id)
    .bind(moderation_id)
    .bind(content_id)
    .bind(content_type.as_str())
    .bind(flagged_by)
    .bind(reason.as_str())
    .bind(flag_detail.as_deref())
    .execute(pool)
    .await?;

    sqlx::query(
        "UPDATE portal_content_moderation SET state = $2, updated_at = now() WHERE id = $1",
    )
    .bind(moderation_id)
    .bind(new_state.as_str())
    .execute(pool)
    .await?;

    Ok(new_state)
}

/// A moderator decides a queued item: approve (stays published) or remove.
pub async fn decide_moderation(
    pool: &PgPool,
    tenant_id: Uuid,
    content_id: Uuid,
    content_type: ContentType,
    moderator: Uuid,
    remove: bool,
) -> Result<ModerationState> {
    let (moderation_id, state, decided_by, decided_at): (Uuid, String, Option<Uuid>, Option<DateTime<Utc>>) =
        sqlx::query_as(
            "SELECT id, state, decided_by, decided_at FROM portal_content_moderation
             WHERE tenant_id = $1 AND content_type = $2 AND content_id = $3",
        )
        .bind(tenant_id)
        .bind(content_type.as_str())
        .bind(content_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| PortalError::NotFound("moderation item".into()))?;

    let mut item = ModerationItem::new(tenant_id, content_id, content_type);
    item.state = parse_state(&state)?;
    item.decided_by = decided_by;
    item.decided_at = decided_at;
    if remove {
        item.remove(moderator, Utc::now()).map_err(PortalError::Validation)?;
    } else {
        item.approve(moderator, Utc::now()).map_err(PortalError::Validation)?;
    }

    sqlx::query(
        "UPDATE portal_content_moderation SET state = $2, decided_by = $3, decided_at = $4, updated_at = now()
         WHERE id = $1",
    )
    .bind(moderation_id)
    .bind(item.state.as_str())
    .bind(item.decided_by)
    .bind(item.decided_at)
    .execute(pool)
    .await?;

    Ok(item.state)
}

/// Items waiting on a moderator decision for this tenant.
pub async fn moderation_queue(pool: &PgPool, tenant_id: Uuid) -> Result<Vec<Uuid>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT content_id FROM portal_content_moderation
         WHERE tenant_id = $1 AND state = 'flagged' ORDER BY updated_at",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

// ---------------------------------------------------------------------------
// Row 78 — community SSO against the shipped OIDC rules, persisted
// ---------------------------------------------------------------------------

/// Configure (upsert) a community's identity provider. Validation goes
/// through the shipped [`crate::bl4828_sso::validate_idp_config`].
pub async fn configure_community_idp(
    pool: &PgPool,
    config: &IdentityProviderConfig,
) -> Result<Uuid> {
    crate::bl4828_sso::validate_idp_config(config).map_err(PortalError::Validation)?;

    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO portal_community_idp (tenant_id, portal_id, protocol, issuer, client_id, redirect_uri, scopes, enabled)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (tenant_id, portal_id) DO UPDATE SET
             protocol = EXCLUDED.protocol, issuer = EXCLUDED.issuer,
             client_id = EXCLUDED.client_id, redirect_uri = EXCLUDED.redirect_uri,
             scopes = EXCLUDED.scopes, enabled = EXCLUDED.enabled
         RETURNING id",
    )
    .bind(config.tenant_id)
    .bind(config.portal_id)
    .bind(config.protocol.as_str())
    .bind(&config.issuer)
    .bind(&config.client_id)
    .bind(&config.redirect_uri)
    .bind(serde_json::to_value(&config.scopes).map_err(|e| PortalError::Validation(e.to_string()))?)
    .bind(config.enabled)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// The community SSO login: resolve the persisted IdP config for the portal,
/// validate the provider's ID-token claims with the shipped rules and
/// provision-or-resolve the matching portal external user. The returned user
/// is a real `portal_external_user` row usable by every shipped portal path.
pub async fn community_sso_login(
    pool: &PgPool,
    tenant_id: Uuid,
    portal_id: Uuid,
    claims: &IdTokenClaims,
    now_unix: i64,
) -> Result<ExternalUser> {
    #[allow(clippy::type_complexity)]
    let row: Option<(String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT protocol, issuer, client_id, redirect_uri, scopes::text, enabled
         FROM portal_community_idp WHERE tenant_id = $1 AND portal_id = $2",
    )
    .bind(tenant_id)
    .bind(portal_id)
    .fetch_optional(pool)
    .await?;

    let (protocol, issuer, client_id, redirect_uri, scopes_json, enabled) = row
        .ok_or_else(|| PortalError::NotFound("community idp config".into()))?;
    let scopes: Vec<String> =
        serde_json::from_str(&scopes_json).map_err(|e| PortalError::Validation(e.to_string()))?;
    let config = IdentityProviderConfig {
        tenant_id,
        portal_id,
        protocol: SsoProtocol::parse(&protocol)
            .ok_or_else(|| PortalError::Validation(format!("bad protocol: {protocol}")))?,
        issuer,
        client_id,
        redirect_uri,
        scopes,
        enabled,
    };

    let email = crate::bl4828_sso::validate_id_token_claims(claims, &config, now_unix)
        .map_err(PortalError::Validation)?;

    // Resolve the federated identity to a portal external user: match on
    // email within this portal; provision an active SSO user on first login.
    #[allow(clippy::type_complexity)]
    let existing: Option<(Uuid, Uuid, Uuid, String, String, String, Option<Uuid>, Option<Uuid>, bool, Option<DateTime<Utc>>)> =
        sqlx::query_as(
            "SELECT id, tenant_id, portal_id, email, first_name, last_name, contact_id, account_id, is_active, last_login_at
             FROM portal_external_user WHERE portal_id = $1 AND email = $2",
        )
        .bind(portal_id)
        .bind(&email)
        .fetch_optional(pool)
        .await?;

    if let Some((id, tid, pid, mail, first, last, contact, account, active, last_login)) = existing {
        if !active {
            return Err(PortalError::Forbidden("user account is inactive".into()));
        }
        let _ = sqlx::query("UPDATE portal_external_user SET last_login_at = now() WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await;
        return Ok(ExternalUser {
            id,
            tenant_id: tid,
            portal_id: pid,
            email: mail,
            first_name: first,
            last_name: last,
            contact_id: contact,
            account_id: account,
            is_active: active,
            last_login_at: last_login,
        });
    }

    // First federated login: provision. Password hash of a random secret —
    // SSO users authenticate through the identity provider, not a password.
    let input = crate::CreateExternalUserInput {
        portal_id,
        email: email.clone(),
        password: format!("sso-{}", Uuid::new_v4()),
        first_name: claims
            .email
            .as_ref()
            .and_then(|e| e.split('@').next().map(String::from))
            .unwrap_or_else(|| "Community".into()),
        last_name: "Member".into(),
        contact_id: None,
        account_id: None,
    };
    let user_id = crate::register_external_user(pool, tenant_id, &input).await?;
    Ok(ExternalUser {
        id: user_id,
        tenant_id,
        portal_id,
        email,
        first_name: input.first_name,
        last_name: input.last_name,
        contact_id: None,
        account_id: None,
        is_active: true,
        last_login_at: None,
    })
}

fn parse_state(s: &str) -> Result<ModerationState> {
    match s {
        "visible" => Ok(ModerationState::Visible),
        "flagged" => Ok(ModerationState::Flagged),
        "approved" => Ok(ModerationState::Approved),
        "removed" => Ok(ModerationState::Removed),
        _ => Err(PortalError::Validation(format!("bad moderation state: {s}"))),
    }
}

fn parse_reason(s: &str) -> Result<FlagReason> {
    match s {
        "spam" => Ok(FlagReason::Spam),
        "abuse" => Ok(FlagReason::Abuse),
        "off_topic" => Ok(FlagReason::OffTopic),
        "misinformation" => Ok(FlagReason::Misinformation),
        "other" => Ok(FlagReason::Other),
        _ => Err(PortalError::Validation(format!("bad flag reason: {s}"))),
    }
}

#[cfg(test)]
mod bl4851_tests {
    use super::*;

    async fn setup() -> PgPool {
        // BL4841: per-test-process schema isolation.
        let pool = sankasi_db::testutil::test_pool().await;
        sqlx::query("SELECT pg_advisory_lock(84520126)")
            .execute(&pool)
            .await
            .unwrap();
        let res = async {
            crate::setup_portal_schema(&pool).await?;
            setup_community_schema(&pool).await
        }
        .await;
        sqlx::query("SELECT pg_advisory_unlock(84520126)")
            .execute(&pool)
            .await
            .unwrap();
        res.expect("setup portal+community schema");
        pool
    }

    async fn a_portal(pool: &PgPool, tenant: Uuid, api: &str) -> Uuid {
        crate::create_portal(
            pool,
            tenant,
            api,
            "Community",
            crate::PortalType::Customer,
            &format!("{api}.example.com"),
            serde_json::json!({}),
        )
        .await
        .unwrap()
    }

    /// Row 77 end to end: flags persist, the third distinct flagger pushes the
    /// item into the moderation queue, a duplicate flagger is rejected, and
    /// the moderator decision is written back and survives a reload.
    #[tokio::test]
    async fn bl4851_row77_moderation_flag_queue_decide_e2e() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let post = Uuid::new_v4();

        // Two flags: still visible.
        assert_eq!(
            flag_community_content(&pool, tenant, post, ContentType::Post, Uuid::new_v4(), FlagReason::Spam, None, 3)
                .await
                .unwrap(),
            ModerationState::Visible
        );
        assert_eq!(
            flag_community_content(&pool, tenant, post, ContentType::Post, Uuid::new_v4(), FlagReason::Abuse, Some("  "), 3)
                .await
                .unwrap(),
            ModerationState::Visible
        );
        // Duplicate flagger rejected.
        let dup = Uuid::new_v4();
        flag_community_content(&pool, tenant, post, ContentType::Post, dup, FlagReason::Spam, None, 3)
            .await
            .unwrap();
        assert!(flag_community_content(&pool, tenant, post, ContentType::Post, dup, FlagReason::Spam, None, 3)
            .await
            .is_err());
        // Third distinct flagger: auto-queued.
        assert_eq!(
            flag_community_content(&pool, tenant, post, ContentType::Post, Uuid::new_v4(), FlagReason::OffTopic, None, 3)
                .await
                .unwrap(),
            ModerationState::Flagged
        );
        assert_eq!(moderation_queue(&pool, tenant).await.unwrap(), vec![post]);

        // Moderator approves; the queue drains and the decision persists.
        assert_eq!(
            decide_moderation(&pool, tenant, post, ContentType::Post, Uuid::new_v4(), false)
                .await
                .unwrap(),
            ModerationState::Approved
        );
        assert!(moderation_queue(&pool, tenant).await.unwrap().is_empty());

        // A removed item cannot take further flags (shipped rule, DB path).
        let post2 = Uuid::new_v4();
        flag_community_content(&pool, tenant, post2, ContentType::Comment, Uuid::new_v4(), FlagReason::Abuse, None, 1)
            .await
            .unwrap();
        decide_moderation(&pool, tenant, post2, ContentType::Comment, Uuid::new_v4(), true)
            .await
            .unwrap();
        assert!(flag_community_content(&pool, tenant, post2, ContentType::Comment, Uuid::new_v4(), FlagReason::Spam, None, 1)
            .await
            .is_err());
    }

    /// Row 78 end to end: configure an IdP, complete the SSO login with valid
    /// claims — first login provisions an active portal user, a second login
    /// with the same subject resolves the same row, and a tampered issuer is
    /// rejected before any user row is touched.
    #[tokio::test]
    async fn bl4851_row78_community_sso_login_e2e() {
        let pool = setup().await;
        let tenant = Uuid::new_v4();
        let portal_id = a_portal(&pool, tenant, "sso-comm-bl4851").await;

        let config = IdentityProviderConfig {
            tenant_id: tenant,
            portal_id,
            protocol: SsoProtocol::Oidc,
            issuer: "https://idp.example.com".into(),
            client_id: "portal-community-bl4851".into(),
            redirect_uri: "https://sso-comm-bl4851.example.com/callback".into(),
            scopes: vec!["openid".into(), "email".into()],
            enabled: true,
        };
        configure_community_idp(&pool, &config).await.unwrap();
        // Invalid configuration rejected by the shipped validator.
        let mut bad = config.clone();
        bad.issuer = "http://idp.example.com".into();
        assert!(configure_community_idp(&pool, &bad).await.is_err());

        let email = format!("fed-{}@example.com", Uuid::new_v4());
        let claims = IdTokenClaims {
            iss: config.issuer.clone(),
            sub: "user-42".into(),
            aud: config.client_id.clone(),
            email: Some(email.clone()),
            exp: 2_000_000_000,
        };

        // First login provisions the community member.
        let user1 = community_sso_login(&pool, tenant, portal_id, &claims, 1_900_000_000)
            .await
            .unwrap();
        assert_eq!(user1.email, email);
        assert!(user1.is_active);
        // The provisioned user is a real portal_external_user row the shipped
        // auth path can see.
        let (count,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM portal_external_user WHERE portal_id = $1 AND email = $2",
        )
        .bind(portal_id)
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);

        // Second login resolves the same row (no duplicate provisioning).
        let user2 = community_sso_login(&pool, tenant, portal_id, &claims, 1_900_000_000)
            .await
            .unwrap();
        assert_eq!(user1.id, user2.id);

        // A tampered issuer is rejected before any user row is touched.
        let evil = IdTokenClaims {
            iss: "https://evil.example.com".into(),
            ..claims.clone()
        };
        assert!(community_sso_login(&pool, tenant, portal_id, &evil, 1_900_000_000)
            .await
            .is_err());
        // Disabled federation rejects too.
        sqlx::query("UPDATE portal_community_idp SET enabled = false WHERE tenant_id = $1")
            .bind(tenant)
            .execute(&pool)
            .await
            .unwrap();
        assert!(community_sso_login(&pool, tenant, portal_id, &claims, 1_900_000_000)
            .await
            .is_err());
    }
}
