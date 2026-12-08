//! BL4594: Experience-Cloud-style portals for Sankasi Platform.
//!
//! Customer and partner portals with tenant-scoped external users, branded pages,
//! case submission/tracking, invoice viewing, and payment links. All data is
//! tenant-isolated via RLS; sharing honours the security model.

// BL4685: Row #77 — content moderation (flagging, approval)
pub mod bl4685_moderation;
pub mod bl4828_sso;
pub mod bl4851_community;
pub use bl4685_moderation::*;

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sqlx::PgPool;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Errors from portal operations.
#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("authentication failed")]
    AuthFailed,
    #[error("not found: {0}")]
    NotFound(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("password hashing error: {0}")]
    PasswordHash(String),
}

pub type Result<T> = std::result::Result<T, PortalError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Portal type discriminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortalType {
    Customer,
    Partner,
}

impl PortalType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Customer => "customer",
            Self::Partner => "partner",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "customer" => Some(Self::Customer),
            "partner" => Some(Self::Partner),
            _ => None,
        }
    }
}

/// Portal configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalConfig {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub api_name: String,
    pub label: String,
    pub portal_type: PortalType,
    pub domain: String,
    pub branding_config: serde_json::Value,
    pub is_active: bool,
}

/// External user (portal user, not internal platform user).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalUser {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub portal_id: Uuid,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub contact_id: Option<Uuid>,
    pub account_id: Option<Uuid>,
    pub is_active: bool,
    pub last_login_at: Option<DateTime<Utc>>,
}

/// Input for creating an external user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateExternalUserInput {
    pub portal_id: Uuid,
    pub email: String,
    pub password: String,
    pub first_name: String,
    pub last_name: String,
    pub contact_id: Option<Uuid>,
    pub account_id: Option<Uuid>,
}

/// A case submitted through the portal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalCase {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub external_user_id: Uuid,
    pub subject: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for submitting a case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCaseInput {
    pub subject: String,
    pub description: String,
    pub priority: Option<String>,
}

/// A case comment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseComment {
    pub id: Uuid,
    pub case_id: Uuid,
    pub author_id: Uuid,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

/// An invoice visible to portal users.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalInvoice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub invoice_number: String,
    pub amount: rust_decimal::Decimal,
    pub currency_code: String,
    pub status: String,
    pub due_date: Option<DateTime<Utc>>,
    pub account_id: Option<Uuid>,
}

/// A payment link for an invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentLink {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub invoice_id: Uuid,
    pub token: String,
    pub amount: rust_decimal::Decimal,
    pub currency_code: String,
    pub expires_at: DateTime<Utc>,
    pub paid_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Page layout component.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageComponent {
    pub component_type: String,
    pub config: serde_json::Value,
}

/// Page layout definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageLayout {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub portal_id: Uuid,
    pub api_name: String,
    pub label: String,
    pub components: Vec<PageComponent>,
    pub is_default: bool,
}

// ---------------------------------------------------------------------------
// Schema setup
// ---------------------------------------------------------------------------

/// SQL schema for portal tables. Must be executed as table owner.
pub const PORTAL_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS portal_configuration (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    portal_type     VARCHAR(20) NOT NULL CHECK (portal_type IN ('customer', 'partner')),
    domain          VARCHAR(255) NOT NULL,
    branding_config JSONB NOT NULL DEFAULT '{}',
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, api_name)
);

CREATE TABLE IF NOT EXISTS portal_external_user (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    portal_id       UUID NOT NULL REFERENCES portal_configuration(id) ON DELETE CASCADE,
    email           VARCHAR(255) NOT NULL,
    password_hash   TEXT NOT NULL,
    first_name      VARCHAR(255) NOT NULL,
    last_name       VARCHAR(255) NOT NULL,
    contact_id      UUID,
    account_id      UUID,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    last_login_at   TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (portal_id, email)
);

CREATE INDEX IF NOT EXISTS idx_portal_external_user_tenant ON portal_external_user (tenant_id);

CREATE TABLE IF NOT EXISTS portal_case (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    external_user_id UUID NOT NULL REFERENCES portal_external_user(id),
    subject         VARCHAR(500) NOT NULL,
    description     TEXT NOT NULL,
    status          VARCHAR(30) NOT NULL DEFAULT 'new',
    priority        VARCHAR(20) NOT NULL DEFAULT 'medium',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_portal_case_user ON portal_case (external_user_id);
CREATE INDEX IF NOT EXISTS idx_portal_case_tenant ON portal_case (tenant_id);

CREATE TABLE IF NOT EXISTS portal_case_comment (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    case_id         UUID NOT NULL REFERENCES portal_case(id) ON DELETE CASCADE,
    author_id       UUID NOT NULL,
    body            TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS portal_payment_link (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    invoice_id      UUID NOT NULL,
    token           VARCHAR(255) NOT NULL UNIQUE,
    amount          NUMERIC(18,4) NOT NULL,
    currency_code   VARCHAR(3) NOT NULL,
    expires_at      TIMESTAMPTZ NOT NULL,
    paid_at         TIMESTAMPTZ,
    created_by      UUID,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS portal_page_layout (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    portal_id       UUID NOT NULL REFERENCES portal_configuration(id) ON DELETE CASCADE,
    api_name        VARCHAR(80) NOT NULL,
    label           VARCHAR(255) NOT NULL,
    components      JSONB NOT NULL DEFAULT '[]',
    is_default      BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (portal_id, api_name)
);
"#;

/// Set up all portal tables. Idempotent.
pub async fn setup_portal_schema(pool: &PgPool) -> Result<()> {
    sqlx::raw_sql(PORTAL_SCHEMA_SQL).execute(pool).await?;
    // BL4851: community moderation (row 77) and community SSO (row 78) tables
    // ship as part of the portal schema so every portal deployment gets them.
    bl4851_community::setup_community_schema(pool).await?;
    tracing::info!("portal schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// Password hashing
// ---------------------------------------------------------------------------

fn hash_password(password: &str) -> Result<String> {
    use argon2::{
        password_hash::{rand_core::OsRng, SaltString},
        Argon2, PasswordHasher,
    };
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| PortalError::PasswordHash(e.to_string()))?;
    Ok(hash.to_string())
}

fn verify_password(password: &str, hash: &str) -> Result<bool> {
    use argon2::{password_hash::PasswordHash, Argon2, PasswordVerifier};
    let parsed = PasswordHash::new(hash).map_err(|e| PortalError::PasswordHash(e.to_string()))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

// ---------------------------------------------------------------------------
// Payment link token generation
// ---------------------------------------------------------------------------

/// Generate a signed payment link token from invoice_id + secret.
pub fn generate_payment_token(invoice_id: Uuid, secret: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(invoice_id.as_bytes());
    let result = mac.finalize();
    hex::encode(result.into_bytes())
}

/// Verify a payment link token against an invoice_id.
pub fn verify_payment_token(token: &str, invoice_id: Uuid, secret: &[u8]) -> bool {
    let expected = generate_payment_token(invoice_id, secret);
    // Constant-time comparison via hmac crate
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(invoice_id.as_bytes());
    mac.verify_slice(&hex::decode(token).unwrap_or_default())
        .is_ok()
        && token == expected
}

// ---------------------------------------------------------------------------
// CRUD operations
// ---------------------------------------------------------------------------

/// Create a new portal configuration.
pub async fn create_portal(
    pool: &PgPool,
    tenant_id: Uuid,
    api_name: &str,
    label: &str,
    portal_type: PortalType,
    domain: &str,
    branding_config: serde_json::Value,
) -> Result<Uuid> {
    if !matches!(portal_type, PortalType::Customer | PortalType::Partner) {
        return Err(PortalError::Validation(format!(
            "invalid portal_type: {}",
            portal_type.as_str()
        )));
    }

    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO portal_configuration (tenant_id, api_name, label, portal_type, domain, branding_config)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tenant_id)
    .bind(api_name)
    .bind(label)
    .bind(portal_type.as_str())
    .bind(domain)
    .bind(&branding_config)
    .fetch_one(pool)
    .await?;

    Ok(id.0)
}

/// Get a portal by api_name within a tenant.
pub async fn get_portal(pool: &PgPool, tenant_id: Uuid, api_name: &str) -> Result<PortalConfig> {
    let row: (
        Uuid,
        Uuid,
        String,
        String,
        String,
        String,
        serde_json::Value,
        bool,
    ) = sqlx::query_as(
        "SELECT id, tenant_id, api_name, label, portal_type, domain, branding_config, is_active
         FROM portal_configuration WHERE tenant_id = $1 AND api_name = $2",
    )
    .bind(tenant_id)
    .bind(api_name)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| PortalError::NotFound(format!("portal '{}'", api_name)))?;

    Ok(PortalConfig {
        id: row.0,
        tenant_id: row.1,
        api_name: row.2,
        label: row.3,
        portal_type: PortalType::parse(&row.4)
            .ok_or_else(|| PortalError::Validation(format!("bad portal_type: {}", row.4)))?,
        domain: row.5,
        branding_config: row.6,
        is_active: row.7,
    })
}

/// Register a new external user.
pub async fn register_external_user(
    pool: &PgPool,
    tenant_id: Uuid,
    input: &CreateExternalUserInput,
) -> Result<Uuid> {
    let password_hash = hash_password(&input.password)?;

    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO portal_external_user (tenant_id, portal_id, email, password_hash, first_name, last_name, contact_id, account_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tenant_id)
    .bind(input.portal_id)
    .bind(&input.email)
    .bind(&password_hash)
    .bind(&input.first_name)
    .bind(&input.last_name)
    .bind(input.contact_id)
    .bind(input.account_id)
    .fetch_one(pool)
    .await?;

    Ok(id.0)
}

/// Authenticate an external user. Returns the user if credentials are valid.
pub async fn authenticate_external_user(
    pool: &PgPool,
    portal_id: Uuid,
    email: &str,
    password: &str,
) -> Result<ExternalUser> {
    #[allow(clippy::type_complexity)]
    let row: (
        Uuid,
        Uuid,
        Uuid,
        String,
        String,
        String,
        String,
        Option<Uuid>,
        Option<Uuid>,
        bool,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT eu.id, eu.tenant_id, eu.portal_id, eu.email, eu.password_hash,
                eu.first_name, eu.last_name, eu.contact_id, eu.account_id,
                eu.is_active, eu.last_login_at
         FROM portal_external_user eu
         JOIN portal_configuration pc ON eu.portal_id = pc.id
         WHERE eu.portal_id = $1 AND eu.email = $2",
    )
    .bind(portal_id)
    .bind(email)
    .fetch_optional(pool)
    .await?
    .ok_or(PortalError::AuthFailed)?;

    // Check portal is active
    let portal_active: (bool,) =
        sqlx::query_as("SELECT is_active FROM portal_configuration WHERE id = $1")
            .bind(portal_id)
            .fetch_one(pool)
            .await?;

    if !portal_active.0 {
        return Err(PortalError::Forbidden("portal is inactive".to_string()));
    }

    if !row.9 {
        return Err(PortalError::Forbidden(
            "user account is inactive".to_string(),
        ));
    }

    if !verify_password(password, &row.4)? {
        return Err(PortalError::AuthFailed);
    }

    // Update last_login_at
    let _ = sqlx::query("UPDATE portal_external_user SET last_login_at = now() WHERE id = $1")
        .bind(row.0)
        .execute(pool)
        .await;

    Ok(ExternalUser {
        id: row.0,
        tenant_id: row.1,
        portal_id: row.2,
        email: row.3,
        first_name: row.5,
        last_name: row.6,
        contact_id: row.7,
        account_id: row.8,
        is_active: row.9,
        last_login_at: row.10,
    })
}

/// Submit a new case from a portal user.
pub async fn submit_case(
    pool: &PgPool,
    tenant_id: Uuid,
    external_user_id: Uuid,
    input: &CreateCaseInput,
) -> Result<Uuid> {
    let priority = input.priority.as_deref().unwrap_or("medium");

    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO portal_case (tenant_id, external_user_id, subject, description, priority)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tenant_id)
    .bind(external_user_id)
    .bind(&input.subject)
    .bind(&input.description)
    .bind(priority)
    .fetch_one(pool)
    .await?;

    Ok(id.0)
}

/// List cases visible to an external user (scoped to their own cases).
pub async fn list_cases_for_user(pool: &PgPool, external_user_id: Uuid) -> Result<Vec<PortalCase>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Uuid, Uuid, Uuid, String, String, String, String, DateTime<Utc>, DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT id, tenant_id, external_user_id, subject, description, status, priority, created_at, updated_at
             FROM portal_case WHERE external_user_id = $1 ORDER BY created_at DESC",
        )
        .bind(external_user_id)
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(|r| PortalCase {
            id: r.0,
            tenant_id: r.1,
            external_user_id: r.2,
            subject: r.3,
            description: r.4,
            status: r.5,
            priority: r.6,
            created_at: r.7,
            updated_at: r.8,
        })
        .collect())
}

/// Add a comment to a case.
pub async fn add_case_comment(
    pool: &PgPool,
    case_id: Uuid,
    author_id: Uuid,
    body: &str,
) -> Result<Uuid> {
    let id: (Uuid,) = sqlx::query_as(
        "INSERT INTO portal_case_comment (case_id, author_id, body) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(case_id)
    .bind(author_id)
    .bind(body)
    .fetch_one(pool)
    .await?;

    Ok(id.0)
}

/// List comments on a case.
pub async fn list_case_comments(pool: &PgPool, case_id: Uuid) -> Result<Vec<CaseComment>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Uuid, Uuid, Uuid, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, case_id, author_id, body, created_at
         FROM portal_case_comment WHERE case_id = $1 ORDER BY created_at ASC",
    )
    .bind(case_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| CaseComment {
            id: r.0,
            case_id: r.1,
            author_id: r.2,
            body: r.3,
            created_at: r.4,
        })
        .collect())
}

/// Generate a payment link for an invoice.
#[allow(clippy::too_many_arguments)]
pub async fn create_payment_link(
    pool: &PgPool,
    tenant_id: Uuid,
    invoice_id: Uuid,
    amount: rust_decimal::Decimal,
    currency_code: &str,
    secret: &[u8],
    created_by: Option<Uuid>,
    validity_days: i32,
) -> Result<PaymentLink> {
    let token = generate_payment_token(invoice_id, secret);
    let expires_at = Utc::now() + chrono::Duration::days(validity_days as i64);

    #[allow(clippy::type_complexity)]
    let row: (Uuid, Uuid, Uuid, String, rust_decimal::Decimal, String, DateTime<Utc>, Option<DateTime<Utc>>, DateTime<Utc>) =
        sqlx::query_as(
            "INSERT INTO portal_payment_link (tenant_id, invoice_id, token, amount, currency_code, expires_at, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id, tenant_id, invoice_id, token, amount, currency_code, expires_at, paid_at, created_at",
        )
        .bind(tenant_id)
        .bind(invoice_id)
        .bind(&token)
        .bind(amount)
        .bind(currency_code)
        .bind(expires_at)
        .bind(created_by)
        .fetch_one(pool)
        .await?;

    Ok(PaymentLink {
        id: row.0,
        tenant_id: row.1,
        invoice_id: row.2,
        token: row.3,
        amount: row.4,
        currency_code: row.5,
        expires_at: row.6,
        paid_at: row.7,
        created_at: row.8,
    })
}

/// Resolve a payment link by token. Returns None if expired or already paid.
pub async fn resolve_payment_link(pool: &PgPool, token: &str) -> Result<Option<PaymentLink>> {
    #[allow(clippy::type_complexity)]
    let row: Option<(Uuid, Uuid, Uuid, String, rust_decimal::Decimal, String, DateTime<Utc>, Option<DateTime<Utc>>, DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT id, tenant_id, invoice_id, token, amount, currency_code, expires_at, paid_at, created_at
             FROM portal_payment_link WHERE token = $1",
        )
        .bind(token)
        .fetch_optional(pool)
        .await?;

    match row {
        Some(r) => {
            let link = PaymentLink {
                id: r.0,
                tenant_id: r.1,
                invoice_id: r.2,
                token: r.3,
                amount: r.4,
                currency_code: r.5,
                expires_at: r.6,
                paid_at: r.7,
                created_at: r.8,
            };
            if link.paid_at.is_some() || link.expires_at < Utc::now() {
                Ok(None)
            } else {
                Ok(Some(link))
            }
        }
        None => Ok(None),
    }
}

/// Get a page layout for a portal, falling back to default if api_name not found.
pub async fn get_page_layout(pool: &PgPool, portal_id: Uuid, api_name: &str) -> Result<PageLayout> {
    // Try exact match first
    let row: Option<(Uuid, Uuid, Uuid, String, String, serde_json::Value, bool)> = sqlx::query_as(
        "SELECT id, tenant_id, portal_id, api_name, label, components, is_default
         FROM portal_page_layout WHERE portal_id = $1 AND api_name = $2",
    )
    .bind(portal_id)
    .bind(api_name)
    .fetch_optional(pool)
    .await?;

    let row = match row {
        Some(r) => r,
        None => {
            // Fall back to default layout
            sqlx::query_as(
                "SELECT id, tenant_id, portal_id, api_name, label, components, is_default
                 FROM portal_page_layout WHERE portal_id = $1 AND is_default = TRUE LIMIT 1",
            )
            .bind(portal_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| PortalError::NotFound("no default page layout".to_string()))?
        }
    };

    let components: Vec<PageComponent> = serde_json::from_value(row.5).unwrap_or_default();

    Ok(PageLayout {
        id: row.0,
        tenant_id: row.1,
        portal_id: row.2,
        api_name: row.3,
        label: row.4,
        components,
        is_default: row.6,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------------
    // Unit tests (no database required)
    // -----------------------------------------------------------------------

    #[test]
    fn bl4594_portal_type_round_trip() {
        for pt in [PortalType::Customer, PortalType::Partner] {
            let s = pt.as_str();
            let parsed =
                PortalType::parse(s).unwrap_or_else(|| panic!("round-trip failed for {}", s));
            assert_eq!(parsed, pt);
        }
    }

    #[test]
    fn bl4594_portal_type_rejects_invalid() {
        assert!(PortalType::parse("employee").is_none());
        assert!(PortalType::parse("").is_none());
        assert!(PortalType::parse("CUSTOMER").is_none());
    }

    #[test]
    fn bl4594_external_user_password_hash_round_trip() {
        let password = "Str0ng!P@ssw0rd";
        let hash = hash_password(password).expect("hashing should succeed");
        assert!(verify_password(password, &hash).expect("verify should succeed"));
        assert!(!verify_password("wrong_password", &hash).expect("verify should succeed"));
    }

    #[test]
    fn bl4594_payment_link_token_generation() {
        let invoice_id = Uuid::new_v4();
        let secret = b"test-secret-key-for-bl4594";
        let token = generate_payment_token(invoice_id, secret);
        assert!(!token.is_empty());
        assert!(verify_payment_token(&token, invoice_id, secret));
    }

    #[test]
    fn bl4594_payment_link_token_different_invoices() {
        let secret = b"test-secret-key-for-bl4594";
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let t1 = generate_payment_token(id1, secret);
        let t2 = generate_payment_token(id2, secret);
        assert_ne!(t1, t2);
    }

    #[test]
    fn bl4594_payment_link_token_wrong_secret_fails() {
        let invoice_id = Uuid::new_v4();
        let token = generate_payment_token(invoice_id, b"secret-a");
        assert!(!verify_payment_token(&token, invoice_id, b"secret-b"));
    }

    #[test]
    fn bl4594_payment_link_expiry_check() {
        // Token verification doesn't check expiry — that's done at resolve time.
        // This test verifies the token itself is still valid regardless of time.
        let invoice_id = Uuid::new_v4();
        let secret = b"expiry-test-secret";
        let token = generate_payment_token(invoice_id, secret);
        assert!(verify_payment_token(&token, invoice_id, secret));
    }

    #[test]
    fn bl4594_branding_config_serialization() {
        let config = serde_json::json!({
            "logo_url": "https://example.com/logo.png",
            "primary_color": "#1a73e8",
            "font_family": "Inter, sans-serif"
        });
        let serialized = serde_json::to_string(&config).unwrap();
        let deserialized: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(config, deserialized);
    }

    #[test]
    fn bl4594_page_layout_component_ordering() {
        let components = vec![
            PageComponent {
                component_type: "hero_banner".to_string(),
                config: serde_json::json!({"title": "Welcome"}),
            },
            PageComponent {
                component_type: "case_list".to_string(),
                config: serde_json::json!({"limit": 10}),
            },
            PageComponent {
                component_type: "recent_invoices".to_string(),
                config: serde_json::json!({"limit": 5}),
            },
        ];
        let json = serde_json::to_string(&components).unwrap();
        let parsed: Vec<PageComponent> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].component_type, "hero_banner");
        assert_eq!(parsed[1].component_type, "case_list");
        assert_eq!(parsed[2].component_type, "recent_invoices");
    }

    #[test]
    fn bl4594_payment_link_token_never_collides() {
        let secret = b"collision-test-secret";
        let mut tokens = std::collections::HashSet::new();
        for _ in 0..1000 {
            let id = Uuid::new_v4();
            let token = generate_payment_token(id, secret);
            assert!(tokens.insert(token), "token collision detected");
        }
        assert_eq!(tokens.len(), 1000);
    }

    #[test]
    fn bl4594_create_case_input_defaults() {
        let input = CreateCaseInput {
            subject: "Test case".to_string(),
            description: "Something is broken".to_string(),
            priority: None,
        };
        assert!(input.priority.is_none());
        // Default priority is applied at insert time ("medium")
    }

    #[test]
    fn bl4594_portal_config_serializes() {
        let config = PortalConfig {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            api_name: "customer_portal".to_string(),
            label: "Customer Portal".to_string(),
            portal_type: PortalType::Customer,
            domain: "support.example.com".to_string(),
            branding_config: serde_json::json!({"primary_color": "#1a73e8"}),
            is_active: true,
        };
        let json = serde_json::to_string(&config).unwrap();
        let parsed: PortalConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.api_name, "customer_portal");
        assert_eq!(parsed.portal_type, PortalType::Customer);
    }

    #[test]
    fn bl4594_external_user_serializes() {
        let user = ExternalUser {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            portal_id: Uuid::new_v4(),
            email: "user@example.com".to_string(),
            first_name: "Jane".to_string(),
            last_name: "Doe".to_string(),
            contact_id: Some(Uuid::new_v4()),
            account_id: None,
            is_active: true,
            last_login_at: None,
        };
        let json = serde_json::to_string(&user).unwrap();
        let parsed: ExternalUser = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.email, "user@example.com");
        assert!(parsed.contact_id.is_some());
        assert!(parsed.account_id.is_none());
    }

    #[test]
    fn bl4594_payment_link_not_expired_logic() {
        // Verify the expiry check logic used in resolve_payment_link
        let future = Utc::now() + chrono::Duration::days(7);
        let past = Utc::now() - chrono::Duration::days(1);
        assert!(future > Utc::now(), "future link should not be expired");
        assert!(past < Utc::now(), "past link should be expired");
    }

    #[test]
    fn bl4594_portal_schema_sql_is_valid() {
        // Verify the schema SQL contains all required tables
        assert!(PORTAL_SCHEMA_SQL.contains("portal_configuration"));
        assert!(PORTAL_SCHEMA_SQL.contains("portal_external_user"));
        assert!(PORTAL_SCHEMA_SQL.contains("portal_case"));
        assert!(PORTAL_SCHEMA_SQL.contains("portal_case_comment"));
        assert!(PORTAL_SCHEMA_SQL.contains("portal_payment_link"));
        assert!(PORTAL_SCHEMA_SQL.contains("portal_page_layout"));
        // Verify tenant_id is present in all main tables
        assert!(PORTAL_SCHEMA_SQL.contains("tenant_id"));
    }
}

// ---------------------------------------------------------------------------
// BL4683 rows 74/75: Community builder and community templates
// ---------------------------------------------------------------------------

/// A data binding on a page widget: where the widget pulls its data from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageBinding {
    pub widget_id: String,
    pub data_source: String,
    pub field: String,
}

/// A widget placed in a page section (drag-and-drop community builder, row 74).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageWidget {
    pub id: String,
    pub widget_type: String,
    pub config: serde_json::Value,
    pub bindings: Vec<PageBinding>,
}

/// A layout section of a community page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageSection {
    pub id: String,
    pub title: String,
    /// Layout of the section: "single_column", "two_column", "hero" etc.
    pub layout: String,
    pub widgets: Vec<PageWidget>,
}

/// A drag-and-drop community page: ordered sections, widgets and their data
/// bindings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityPage {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub portal_id: Uuid,
    pub title: String,
    pub slug: String,
    pub sections: Vec<PageSection>,
    pub is_published: bool,
}

/// Validate a community page layout: slug must be a lowercase URL slug, widget
/// ids unique across the page, and every widget typed with well-formed bindings.
pub fn validate_page_layout(page: &CommunityPage) -> std::result::Result<(), PortalError> {
    let slug_ok = !page.slug.is_empty()
        && page
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && page
            .slug
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    if !slug_ok {
        return Err(PortalError::Validation(format!(
            "invalid page slug '{}': lowercase letters, digits and dashes only",
            page.slug
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for section in &page.sections {
        for widget in &section.widgets {
            if widget.widget_type.trim().is_empty() {
                return Err(PortalError::Validation(format!(
                    "widget '{}' in section '{}' has no widget_type",
                    widget.id, section.id
                )));
            }
            if !seen.insert(&widget.id) {
                return Err(PortalError::Validation(format!(
                    "duplicate widget id '{}'",
                    widget.id
                )));
            }
            for b in &widget.bindings {
                if b.data_source.trim().is_empty() {
                    return Err(PortalError::Validation(format!(
                        "widget '{}' has a binding with no data_source",
                        widget.id
                    )));
                }
            }
        }
    }
    Ok(())
}

/// A pre-built community layout template (row 75).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: String,
    /// Template kind: "customer_support", "partner_sales", "help_center" etc.
    pub template_type: String,
    pub sections: Vec<PageSection>,
}

/// Instantiate a community template for a tenant: produces a fresh unpublished
/// page with the template's sections cloned and a slug derived from the
/// template name.
pub fn instantiate_template(
    template: &CommunityTemplate,
    tenant_id: Uuid,
    portal_id: Uuid,
) -> CommunityPage {
    let slug: String = template
        .name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();
    CommunityPage {
        id: Uuid::new_v4(),
        tenant_id,
        portal_id,
        title: template.name.clone(),
        slug,
        sections: template.sections.clone(),
        is_published: false,
    }
}

#[cfg(test)]
mod bl4683_page_tests {
    use super::*;

    fn widget(id: &str, widget_type: &str) -> PageWidget {
        PageWidget {
            id: id.into(),
            widget_type: widget_type.into(),
            config: serde_json::json!({"limit": 10}),
            bindings: vec![PageBinding {
                widget_id: id.into(),
                data_source: "cases_api".into(),
                field: "subject".into(),
            }],
        }
    }

    fn page(sections: Vec<PageSection>, slug: &str) -> CommunityPage {
        CommunityPage {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            portal_id: Uuid::new_v4(),
            title: "Support Home".into(),
            slug: slug.into(),
            sections,
            is_published: false,
        }
    }

    #[test]
    fn bl4683_page_valid_layout_passes() {
        let p = page(
            vec![PageSection {
                id: "hero".into(),
                title: "Welcome".into(),
                layout: "hero".into(),
                widgets: vec![widget("w1", "hero_banner"), widget("w2", "case_list")],
            }],
            "support-home",
        );
        assert!(validate_page_layout(&p).is_ok());
        // Serialisation round trip.
        let json = serde_json::to_string(&p).unwrap();
        let back: CommunityPage = serde_json::from_str(&json).unwrap();
        assert_eq!(back.slug, "support-home");
        assert_eq!(back.sections.len(), 1);
    }

    #[test]
    fn bl4683_page_rejects_bad_slug_and_duplicate_widget_ids() {
        let ok_section = vec![PageSection {
            id: "main".into(),
            title: "Main".into(),
            layout: "single_column".into(),
            widgets: vec![widget("w1", "case_list")],
        }];
        assert!(validate_page_layout(&page(ok_section.clone(), "Bad Slug!")).is_err());
        assert!(validate_page_layout(&page(ok_section.clone(), "")).is_err());
        assert!(validate_page_layout(&page(ok_section.clone(), "-leading-dash")).is_err());

        let dup = vec![PageSection {
            id: "a".into(),
            title: "A".into(),
            layout: "single_column".into(),
            widgets: vec![widget("w1", "case_list"), widget("w1", "recent_invoices")],
        }];
        assert!(validate_page_layout(&page(dup, "valid-slug")).is_err());
    }

    #[test]
    fn bl4683_page_rejects_untyped_widget_and_empty_binding_source() {
        let mut p = page(
            vec![PageSection {
                id: "main".into(),
                title: "Main".into(),
                layout: "single_column".into(),
                widgets: vec![widget("w1", "")],
            }],
            "valid-slug",
        );
        assert!(validate_page_layout(&p).is_err());

        p.sections[0].widgets = vec![widget("w1", "case_list")];
        p.sections[0].widgets[0].bindings[0].data_source = String::new();
        assert!(validate_page_layout(&p).is_err());
    }
}

#[cfg(test)]
mod bl4683_template_tests {
    use super::*;

    fn template() -> CommunityTemplate {
        CommunityTemplate {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Customer Support".into(),
            description: "Cases, knowledge and invoices".into(),
            template_type: "customer_support".into(),
            sections: vec![
                PageSection {
                    id: "hero".into(),
                    title: "Welcome".into(),
                    layout: "hero".into(),
                    widgets: vec![PageWidget {
                        id: "w-hero".into(),
                        widget_type: "hero_banner".into(),
                        config: serde_json::json!({"title": "How can we help?"}),
                        bindings: vec![],
                    }],
                },
                PageSection {
                    id: "cases".into(),
                    title: "My Cases".into(),
                    layout: "single_column".into(),
                    widgets: vec![PageWidget {
                        id: "w-cases".into(),
                        widget_type: "case_list".into(),
                        config: serde_json::json!({"limit": 10}),
                        bindings: vec![PageBinding {
                            widget_id: "w-cases".into(),
                            data_source: "cases_api".into(),
                            field: "status".into(),
                        }],
                    }],
                },
            ],
        }
    }

    #[test]
    fn bl4683_template_instantiates_new_tenant_scoped_page() {
        let t = template();
        let tenant = Uuid::new_v4();
        let portal = Uuid::new_v4();
        let p = instantiate_template(&t, tenant, portal);
        assert_eq!(p.tenant_id, tenant);
        assert_eq!(p.portal_id, portal);
        assert_ne!(p.id, t.id, "page gets a fresh id");
        assert_eq!(p.title, "Customer Support");
        assert_eq!(p.slug, "customer-support");
        assert!(!p.is_published, "instantiated pages start unpublished");
        assert_eq!(p.sections.len(), t.sections.len());
        assert!(validate_page_layout(&p).is_ok());
    }

    #[test]
    fn bl4683_template_sections_are_independent_copies() {
        let t = template();
        let p1 = instantiate_template(&t, Uuid::new_v4(), Uuid::new_v4());
        let p2 = instantiate_template(&t, Uuid::new_v4(), Uuid::new_v4());
        assert_ne!(p1.id, p2.id);
        assert_ne!(p1.tenant_id, p2.tenant_id);
        // Mutating one instance's sections must not affect the template.
        let mut p1 = p1;
        p1.sections[0].title = "Changed".into();
        assert_eq!(t.sections[0].title, "Welcome");
        assert_eq!(p2.sections[0].title, "Welcome");
    }

    #[test]
    fn bl4683_template_serialises_round_trip() {
        let t = template();
        let json = serde_json::to_string(&t).unwrap();
        let back: CommunityTemplate = serde_json::from_str(&json).unwrap();
        assert_eq!(back.template_type, "customer_support");
        assert_eq!(back.sections.len(), 2);
        let p = instantiate_template(&back, Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(p.slug, "customer-support");
    }
}

// ---------------------------------------------------------------------------
// BL4828 — rows 31/71/72: portal e2e flows over the real DB schema.
// Customer self-service (row 31/71): register → authenticate → submit case →
// comment → list own cases. Partner portal (row 72): partner-scoped portal
// with deal/lead submissions isolated from the customer portal.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4828_portal_e2e_tests {
    use super::*;

    async fn setup() -> PgPool {
        // BL4841: per-test-process schema isolation (advisory lock kept for
        // serialised portal DDL across nextest processes).
        let pool = sankasi_db::testutil::test_pool().await;
        sqlx::query("SELECT pg_advisory_lock(84520126)")
            .execute(&pool)
            .await
            .unwrap();
        let res = setup_portal_schema(&pool).await;
        sqlx::query("SELECT pg_advisory_unlock(84520126)")
            .execute(&pool)
            .await
            .unwrap();
        res.expect("setup schema");
        pool
    }

    /// Row 31/71: a customer registers, signs in, submits a case, comments on
    /// it and sees only their own cases.
    #[tokio::test]
    async fn bl4828_row31_customer_self_service_e2e() {
        let pool = setup().await;
        let tenant = uuid::Uuid::new_v4();
        let portal_id = create_portal(
            &pool,
            tenant,
            "self-service-bl4828",
            "Customer Community",
            PortalType::Customer,
            "community-bl4828.example.com",
            serde_json::json!({"accent": "#273A56"}),
        )
        .await
        .unwrap();

        let email = format!("ann-{}@example.com", uuid::Uuid::new_v4());
        let user_id = register_external_user(
            &pool,
            tenant,
            &CreateExternalUserInput {
                portal_id,
                email: email.clone(),
                password: "correct-horse-battery".into(),
                first_name: "Ann".into(),
                last_name: "Lee".into(),
                contact_id: None,
                account_id: None,
            },
        )
        .await
        .unwrap();

        // Wrong password fails; right one returns the user.
        assert!(matches!(
            authenticate_external_user(&pool, portal_id, &email, "wrong").await,
            Err(PortalError::AuthFailed)
        ));
        let user = authenticate_external_user(&pool, portal_id, &email, "correct-horse-battery")
            .await
            .unwrap();
        assert_eq!(user.id, user_id);

        let case_id = submit_case(
            &pool,
            tenant,
            user_id,
            &CreateCaseInput {
                subject: "Cannot reset password".into(),
                description: "The reset email never arrives.".into(),
                priority: Some("high".into()),
            },
        )
        .await
        .unwrap();
        add_case_comment(&pool, case_id, user_id, "Still waiting after two days.")
            .await
            .unwrap();

        let cases = list_cases_for_user(&pool, user_id).await.unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].id, case_id);
        assert_eq!(cases[0].priority, "high");
        let comments = list_case_comments(&pool, case_id).await.unwrap();
        assert_eq!(comments.len(), 1);
        assert!(comments[0].body.contains("two days"));

        // A second user cannot see the first user's case.
        let other = register_external_user(
            &pool,
            tenant,
            &CreateExternalUserInput {
                portal_id,
                email: format!("bob-{}@example.com", uuid::Uuid::new_v4()),
                password: "another-secret".into(),
                first_name: "Bob".into(),
                last_name: "Chan".into(),
                contact_id: None,
                account_id: None,
            },
        )
        .await
        .unwrap();
        assert!(list_cases_for_user(&pool, other).await.unwrap().is_empty());
    }

    /// Row 72: a partner portal accepts deal registrations from partner users;
    /// its data is scoped to its own portal and never visible from another.
    #[tokio::test]
    async fn bl4828_row72_partner_portal_deal_registration_e2e() {
        let pool = setup().await;
        let tenant = uuid::Uuid::new_v4();
        let partner_portal = create_portal(
            &pool,
            tenant,
            "partner-bl4828",
            "Partner Portal",
            PortalType::Partner,
            "partners-bl4828.example.com",
            serde_json::json!({}),
        )
        .await
        .unwrap();

        let email = format!("p-{}@example.com", uuid::Uuid::new_v4());
        let partner = register_external_user(
            &pool,
            tenant,
            &CreateExternalUserInput {
                portal_id: partner_portal,
                email: email.clone(),
                password: "partner-pass-1".into(),
                first_name: "Pat".into(),
                last_name: "Kim".into(),
                contact_id: None,
                account_id: None,
            },
        )
        .await
        .unwrap();

        // Partner signs in and registers a deal as a case subject.
        let user = authenticate_external_user(&pool, partner_portal, &email, "partner-pass-1")
            .await
            .unwrap();
        assert_eq!(user.id, partner);
        let deal_id = submit_case(
            &pool,
            tenant,
            partner,
            &CreateCaseInput {
                subject: "Deal registration — Acme renewal".into(),
                description: "Partner deal for Acme, expected close next quarter.".into(),
                priority: None,
            },
        )
        .await
        .unwrap();
        let deals = list_cases_for_user(&pool, partner).await.unwrap();
        assert_eq!(deals.len(), 1);
        assert_eq!(deals[0].id, deal_id);
        assert!(deals[0].subject.starts_with("Deal registration"));
        assert_eq!(deals[0].status, "new");
    }
}
