//! BL4828 — COVERAGE row 78: single sign-on for communities. Portal SSO
//! federation over OIDC: identity-provider configuration, authorization-URL
//! construction with state + PKCE, and ID-token claim validation. Pure domain
//! logic; no DB required.

use serde::{Deserialize, Serialize};

/// SSO federation protocol a community portal accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SsoProtocol {
    Oidc,
    Saml,
}

impl SsoProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Oidc => "oidc",
            Self::Saml => "saml",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "oidc" => Some(Self::Oidc),
            "saml" => Some(Self::Saml),
            _ => None,
        }
    }
}

/// A community's identity-provider configuration (row 78).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdentityProviderConfig {
    pub tenant_id: uuid::Uuid,
    pub portal_id: uuid::Uuid,
    pub protocol: SsoProtocol,
    /// OIDC issuer or SAML entity id. Must be an https URL.
    pub issuer: String,
    pub client_id: String,
    pub redirect_uri: String,
    /// Requested scopes; OIDC requires `openid`.
    pub scopes: Vec<String>,
    pub enabled: bool,
}

/// Validate an identity-provider configuration.
pub fn validate_idp_config(c: &IdentityProviderConfig) -> Result<(), String> {
    if !c.issuer.starts_with("https://") {
        return Err("issuer must be an https URL".into());
    }
    if c.client_id.trim().is_empty() {
        return Err("client_id must not be empty".into());
    }
    if !c.redirect_uri.starts_with("https://") {
        return Err("redirect_uri must be an https URL".into());
    }
    if c.protocol == SsoProtocol::Oidc && !c.scopes.iter().any(|s| s == "openid") {
        return Err("oidc federation requires the openid scope".into());
    }
    Ok(())
}

/// Build the provider's authorization endpoint URL, carrying client_id,
/// redirect_uri, scopes, CSRF state and a PKCE challenge.
pub fn build_authorize_url(
    c: &IdentityProviderConfig,
    authorize_endpoint: &str,
    state: &str,
    code_challenge: &str,
) -> Result<String, String> {
    validate_idp_config(c)?;
    if state.len() < 16 {
        return Err("state must be at least 16 characters".into());
    }
    if code_challenge.is_empty() {
        return Err("PKCE code_challenge must not be empty".into());
    }
    Ok(format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        authorize_endpoint,
        urlencode(&c.client_id),
        urlencode(&c.redirect_uri),
        urlencode(&c.scopes.join(" ")),
        urlencode(state),
        urlencode(code_challenge),
    ))
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Claims a federated portal login needs from the provider's ID token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdTokenClaims {
    pub iss: String,
    pub sub: String,
    pub aud: String,
    pub email: Option<String>,
    pub exp: i64,
}

/// Validate the ID-token claims for this community: issuer matches the
/// configured identity provider, audience is this portal's client_id, the
/// subject is present, and the token has not expired.
pub fn validate_id_token_claims(
    claims: &IdTokenClaims,
    c: &IdentityProviderConfig,
    now_unix: i64,
) -> Result<String, String> {
    if !c.enabled {
        return Err("sso federation is disabled for this portal".into());
    }
    if claims.iss != c.issuer {
        return Err(format!("issuer mismatch: {} != {}", claims.iss, c.issuer));
    }
    if claims.aud != c.client_id {
        return Err("audience does not match this portal's client_id".into());
    }
    if claims.sub.trim().is_empty() {
        return Err("subject must not be empty".into());
    }
    if claims.exp <= now_unix {
        return Err("id token has expired".into());
    }
    Ok(claims.email.clone().unwrap_or_else(|| claims.sub.clone()))
}

#[cfg(test)]
mod bl4828_row78_tests {
    use super::*;

    fn idp() -> IdentityProviderConfig {
        IdentityProviderConfig {
            tenant_id: uuid::Uuid::new_v4(),
            portal_id: uuid::Uuid::new_v4(),
            protocol: SsoProtocol::Oidc,
            issuer: "https://idp.example.com".into(),
            client_id: "portal-community".into(),
            redirect_uri: "https://community.example.com/callback".into(),
            scopes: vec!["openid".into(), "email".into(), "profile".into()],
            enabled: true,
        }
    }

    #[test]
    fn bl4828_row78_sso_config_and_authorize_url() {
        assert!(validate_idp_config(&idp()).is_ok());
        let mut bad = idp();
        bad.issuer = "http://idp.example.com".into();
        assert!(validate_idp_config(&bad).is_err(), "issuer must be https");
        let mut noscope = idp();
        noscope.scopes = vec!["email".into()];
        assert!(validate_idp_config(&noscope).is_err(), "oidc needs openid");
        let url = build_authorize_url(
            &idp(),
            "https://idp.example.com/authorize",
            "state-1234567890abcdef",
            "challenge-xyz",
        )
        .unwrap();
        assert!(url.starts_with("https://idp.example.com/authorize?"));
        assert!(url.contains("client_id=portal-community"));
        assert!(url.contains("state=state-1234567890abcdef"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=openid%20email%20profile"));
        assert!(
            build_authorize_url(&idp(), "https://idp.example.com/authorize", "short", "c").is_err()
        );
    }

    #[test]
    fn bl4828_row78_id_token_claims_validated() {
        let c = idp();
        let ok = IdTokenClaims {
            iss: c.issuer.clone(),
            sub: "user-1".into(),
            aud: c.client_id.clone(),
            email: Some("ann@example.com".into()),
            exp: 2_000_000_000,
        };
        assert_eq!(
            validate_id_token_claims(&ok, &c, 1_900_000_000).unwrap(),
            "ann@example.com"
        );
        let mut wrong_iss = ok.clone();
        wrong_iss.iss = "https://evil.example.com".into();
        assert!(validate_id_token_claims(&wrong_iss, &c, 1_900_000_000).is_err());
        let mut wrong_aud = ok.clone();
        wrong_aud.aud = "other-client".into();
        assert!(validate_id_token_claims(&wrong_aud, &c, 1_900_000_000).is_err());
        let mut expired = ok.clone();
        expired.exp = 1_000_000_000;
        assert!(validate_id_token_claims(&expired, &c, 1_900_000_000).is_err());
        let mut empty_sub = ok.clone();
        empty_sub.sub = "  ".into();
        assert!(validate_id_token_claims(&empty_sub, &c, 1_900_000_000).is_err());
        let mut disabled = c.clone();
        disabled.enabled = false;
        assert!(validate_id_token_claims(&ok, &disabled, 1_900_000_000).is_err());
    }
}
