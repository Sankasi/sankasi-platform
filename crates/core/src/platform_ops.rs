//! BL4639: M4 Salesforce — Platform Operations
//!
//! - Row 144: Sandbox environments (dev, test, staging)
//! - Row 149: Translation workbench
//! - Row 161: Lightning App Builder (custom pages)
//! - Row 162: Utility bar (persistent components)
//! - Row 349: Spool / print management
//! - Row 352: Client / tenant copy
//! - Row 353: System monitoring and health checks

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors from platform operations.
#[derive(Debug, thiserror::Error)]
pub enum PlatformOpsError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidTransition(String),
}

pub type Result<T> = std::result::Result<T, PlatformOpsError>;

// ---------------------------------------------------------------------------
// Row 144: Sandbox Environments
// ---------------------------------------------------------------------------

/// BL4639 row 144: Type of sandbox environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxType {
    /// Developer sandbox — minimal data, for coding.
    Developer,
    /// Developer Pro — larger storage, for integration testing.
    DeveloperPro,
    /// Partial copy — subset of production data.
    PartialCopy,
    /// Full copy — complete replica of production.
    FullCopy,
}

impl SandboxType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Developer => "developer",
            Self::DeveloperPro => "developer_pro",
            Self::PartialCopy => "partial_copy",
            Self::FullCopy => "full_copy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "developer" => Some(Self::Developer),
            "developer_pro" => Some(Self::DeveloperPro),
            "partial_copy" => Some(Self::PartialCopy),
            "full_copy" => Some(Self::FullCopy),
            _ => None,
        }
    }
}

/// BL4639 row 144: Status of a sandbox environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxStatus {
    Creating,
    Active,
    Refreshing,
    Expired,
    Deleted,
}

impl SandboxStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Active => "active",
            Self::Refreshing => "refreshing",
            Self::Expired => "expired",
            Self::Deleted => "deleted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "creating" => Some(Self::Creating),
            "active" => Some(Self::Active),
            "refreshing" => Some(Self::Refreshing),
            "expired" => Some(Self::Expired),
            "deleted" => Some(Self::Deleted),
            _ => None,
        }
    }
}

/// BL4639 row 144: A sandbox environment definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxEnvironment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub sandbox_type: SandboxType,
    pub status: SandboxStatus,
    pub source_tenant_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub refreshed_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub license_count: u32,
    pub description: Option<String>,
}

impl SandboxEnvironment {
    /// Check if this sandbox is currently usable.
    pub fn is_usable(&self) -> bool {
        self.status == SandboxStatus::Active
    }

    /// Check if this sandbox has expired.
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        if let Some(expires) = self.expires_at {
            now > expires
        } else {
            false
        }
    }

    /// Validate a status transition.
    pub fn can_transition_to(&self, new_status: SandboxStatus) -> bool {
        matches!(
            (&self.status, &new_status),
            (SandboxStatus::Creating, SandboxStatus::Active)
                | (SandboxStatus::Active, SandboxStatus::Refreshing)
                | (SandboxStatus::Active, SandboxStatus::Expired)
                | (SandboxStatus::Active, SandboxStatus::Deleted)
                | (SandboxStatus::Refreshing, SandboxStatus::Active)
                | (SandboxStatus::Expired, SandboxStatus::Deleted)
        )
    }
}

// ---------------------------------------------------------------------------
// Row 149: Translation Workbench
// ---------------------------------------------------------------------------

/// BL4639 row 149: A translation entry for a label or message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslationEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub component_type: String,
    pub component_name: String,
    pub field_name: String,
    pub language_code: String,
    pub translated_value: String,
    pub is_active: bool,
    pub last_modified_at: DateTime<Utc>,
    pub last_modified_by: Uuid,
}

/// BL4639 row 149: Supported language codes for translation workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageCode {
    EnUs,
    EnGb,
    FrFr,
    DeDe,
    EsEs,
    PtBr,
    JaJp,
    ZhCn,
    HiIn,
    ArSa,
}

impl LanguageCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EnUs => "en_US",
            Self::EnGb => "en_GB",
            Self::FrFr => "fr_FR",
            Self::DeDe => "de_DE",
            Self::EsEs => "es_ES",
            Self::PtBr => "pt_BR",
            Self::JaJp => "ja_JP",
            Self::ZhCn => "zh_CN",
            Self::HiIn => "hi_IN",
            Self::ArSa => "ar_SA",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "en_US" => Some(Self::EnUs),
            "en_GB" => Some(Self::EnGb),
            "fr_FR" => Some(Self::FrFr),
            "de_DE" => Some(Self::DeDe),
            "es_ES" => Some(Self::EsEs),
            "pt_BR" => Some(Self::PtBr),
            "ja_JP" => Some(Self::JaJp),
            "zh_CN" => Some(Self::ZhCn),
            "hi_IN" => Some(Self::HiIn),
            "ar_SA" => Some(Self::ArSa),
            _ => None,
        }
    }
}

/// BL4639 row 149: Resolve a translation for a given component/field/language.
pub fn resolve_translation<'a>(
    entries: &'a [TranslationEntry],
    component_type: &'a str,
    component_name: &'a str,
    field_name: &'a str,
    language_code: &'a str,
) -> Option<&'a str> {
    entries
        .iter()
        .find(|e| {
            e.is_active
                && e.component_type == component_type
                && e.component_name == component_name
                && e.field_name == field_name
                && e.language_code == language_code
        })
        .map(|e| e.translated_value.as_str())
}

// ---------------------------------------------------------------------------
// Row 161: Lightning App Builder (Custom Pages)
// ---------------------------------------------------------------------------

/// BL4639 row 161: Type of custom page layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageLayoutType {
    /// Record detail page.
    RecordPage,
    /// Home page.
    HomePage,
    /// App page with custom layout.
    AppPage,
    /// List view page.
    ListViewPage,
}

impl PageLayoutType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RecordPage => "record_page",
            Self::HomePage => "home_page",
            Self::AppPage => "app_page",
            Self::ListViewPage => "list_view_page",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "record_page" => Some(Self::RecordPage),
            "home_page" => Some(Self::HomePage),
            "app_page" => Some(Self::AppPage),
            "list_view_page" => Some(Self::ListViewPage),
            _ => None,
        }
    }
}

/// BL4639 row 161: A component within a custom page layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageComponent {
    pub id: Uuid,
    pub component_type: String,
    pub region: String,
    pub sort_order: i32,
    pub properties: HashMap<String, serde_json::Value>,
    pub visibility_rules: Option<serde_json::Value>,
}

/// BL4639 row 161: A custom page definition built with the app builder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomPageDefinition {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub label: String,
    pub page_layout_type: PageLayoutType,
    pub object_api_name: Option<String>,
    pub regions: HashMap<String, Vec<PageComponent>>,
    pub is_active: bool,
    pub assigned_profile_ids: Vec<Uuid>,
    pub created_at: DateTime<Utc>,
    pub last_modified_at: DateTime<Utc>,
}

impl CustomPageDefinition {
    /// Validate that the page definition is well-formed.
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() {
            return Err(PlatformOpsError::Validation(
                "page name must not be empty".into(),
            ));
        }
        if self.label.is_empty() {
            return Err(PlatformOpsError::Validation(
                "page label must not be empty".into(),
            ));
        }
        // Record pages must specify an object
        if self.page_layout_type == PageLayoutType::RecordPage && self.object_api_name.is_none() {
            return Err(PlatformOpsError::Validation(
                "record page must specify object_api_name".into(),
            ));
        }
        Ok(())
    }

    /// Get all components in a specific region.
    pub fn components_in_region(&self, region: &str) -> Vec<&PageComponent> {
        self.regions
            .get(region)
            .map(|comps| comps.iter().collect())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Row 162: Utility Bar (Persistent Components)
// ---------------------------------------------------------------------------

/// BL4639 row 162: A utility bar item (persistent component).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UtilityBarItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub app_api_name: String,
    pub component_type: String,
    pub label: String,
    pub icon_name: Option<String>,
    pub sort_order: i32,
    pub width_px: Option<u32>,
    pub height_px: Option<u32>,
    pub is_visible: bool,
    pub auto_open: bool,
    pub properties: HashMap<String, serde_json::Value>,
}

/// BL4639 row 162: Validate utility bar configuration for an app.
pub fn validate_utility_bar(items: &[UtilityBarItem], app_api_name: &str) -> Result<()> {
    let app_items: Vec<_> = items
        .iter()
        .filter(|i| i.app_api_name == app_api_name)
        .collect();

    if app_items.is_empty() {
        return Err(PlatformOpsError::NotFound(format!(
            "no utility bar items for app '{}'",
            app_api_name
        )));
    }

    // Check for duplicate sort orders
    let mut seen_orders = std::collections::HashSet::new();
    for item in &app_items {
        if !seen_orders.insert(item.sort_order) {
            return Err(PlatformOpsError::Validation(format!(
                "duplicate sort_order {} in utility bar for app '{}'",
                item.sort_order, app_api_name
            )));
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Row 349: Spool / Print Management
// ---------------------------------------------------------------------------

/// BL4639 row 349: Status of a spool/print job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpoolJobStatus {
    Queued,
    Processing,
    Printed,
    Failed,
    Cancelled,
}

impl SpoolJobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Processing => "processing",
            Self::Printed => "printed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "processing" => Some(Self::Processing),
            "printed" => Some(Self::Printed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// BL4639 row 349: Output format for spool jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpoolOutputFormat {
    Pdf,
    Postscript,
    RawText,
    Zpl,
}

impl SpoolOutputFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Postscript => "postscript",
            Self::RawText => "raw_text",
            Self::Zpl => "zpl",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(Self::Pdf),
            "postscript" => Some(Self::Postscript),
            "raw_text" => Some(Self::RawText),
            "zpl" => Some(Self::Zpl),
            _ => None,
        }
    }
}

/// BL4639 row 349: A spool/print job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpoolJob {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub document_name: String,
    pub output_format: SpoolOutputFormat,
    pub printer_name: Option<String>,
    pub status: SpoolJobStatus,
    pub copies: u32,
    pub submitted_by: Uuid,
    pub submitted_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub error_message: Option<String>,
    pub page_count: Option<u32>,
}

impl SpoolJob {
    /// Check if this job is in a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status,
            SpoolJobStatus::Printed | SpoolJobStatus::Failed | SpoolJobStatus::Cancelled
        )
    }

    /// Validate a status transition.
    pub fn can_transition_to(&self, new_status: SpoolJobStatus) -> bool {
        matches!(
            (&self.status, &new_status),
            (SpoolJobStatus::Queued, SpoolJobStatus::Processing)
                | (SpoolJobStatus::Queued, SpoolJobStatus::Cancelled)
                | (SpoolJobStatus::Processing, SpoolJobStatus::Printed)
                | (SpoolJobStatus::Processing, SpoolJobStatus::Failed)
                | (SpoolJobStatus::Processing, SpoolJobStatus::Cancelled)
        )
    }
}

// ---------------------------------------------------------------------------
// Row 352: Client / Tenant Copy
// ---------------------------------------------------------------------------

/// BL4639 row 352: Status of a tenant copy operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantCopyStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
    RolledBack,
}

impl TenantCopyStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::RolledBack => "rolled_back",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "rolled_back" => Some(Self::RolledBack),
            _ => None,
        }
    }
}

/// BL4639 row 352: A tenant copy operation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantCopyRequest {
    pub id: Uuid,
    pub source_tenant_id: Uuid,
    pub target_tenant_id: Uuid,
    pub status: TenantCopyStatus,
    pub copy_metadata: bool,
    pub copy_data: bool,
    pub copy_users: bool,
    pub exclude_tables: Vec<String>,
    pub requested_by: Uuid,
    pub requested_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub error_message: Option<String>,
    pub rows_copied: Option<u64>,
}

impl TenantCopyRequest {
    /// Validate the copy request before execution.
    pub fn validate(&self) -> Result<()> {
        if self.source_tenant_id == self.target_tenant_id {
            return Err(PlatformOpsError::Validation(
                "source and target tenant must differ".into(),
            ));
        }
        if !self.copy_metadata && !self.copy_data {
            return Err(PlatformOpsError::Validation(
                "at least one of copy_metadata or copy_data must be true".into(),
            ));
        }
        Ok(())
    }

    /// Check if this copy operation is in a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status,
            TenantCopyStatus::Completed | TenantCopyStatus::Failed | TenantCopyStatus::RolledBack
        )
    }
}

// ---------------------------------------------------------------------------
// Row 353: System Monitoring and Health Checks
// ---------------------------------------------------------------------------

/// BL4639 row 353: Health check status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
    Unknown,
}

impl HealthStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "healthy" => Some(Self::Healthy),
            "degraded" => Some(Self::Degraded),
            "unhealthy" => Some(Self::Unhealthy),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// BL4639 row 353: A single health check result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckResult {
    pub check_name: String,
    pub status: HealthStatus,
    pub message: Option<String>,
    pub response_time_ms: Option<u64>,
    pub checked_at: DateTime<Utc>,
    pub metadata: HashMap<String, String>,
}

/// BL4639 row 353: Aggregate system health from individual check results.
pub fn aggregate_system_health(checks: &[HealthCheckResult]) -> SystemHealthReport {
    let total = checks.len();
    let healthy = checks
        .iter()
        .filter(|c| c.status == HealthStatus::Healthy)
        .count();
    let degraded = checks
        .iter()
        .filter(|c| c.status == HealthStatus::Degraded)
        .count();
    let unhealthy = checks
        .iter()
        .filter(|c| c.status == HealthStatus::Unhealthy)
        .count();

    let overall = if unhealthy > 0 {
        HealthStatus::Unhealthy
    } else if degraded > 0 {
        HealthStatus::Degraded
    } else if healthy == total && total > 0 {
        HealthStatus::Healthy
    } else {
        HealthStatus::Unknown
    };

    SystemHealthReport {
        overall_status: overall,
        total_checks: total,
        healthy_count: healthy,
        degraded_count: degraded,
        unhealthy_count: unhealthy,
        checks: checks.to_vec(),
        generated_at: Utc::now(),
    }
}

/// BL4639 row 353: Overall system health report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHealthReport {
    pub overall_status: HealthStatus,
    pub total_checks: usize,
    pub healthy_count: usize,
    pub degraded_count: usize,
    pub unhealthy_count: usize,
    pub checks: Vec<HealthCheckResult>,
    pub generated_at: DateTime<Utc>,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4639_platform_ops_tests {
    use super::*;

    // --- Row 144: Sandbox tests ---

    #[test]
    fn bl4639_sandbox_type_round_trip() {
        for st in [
            SandboxType::Developer,
            SandboxType::DeveloperPro,
            SandboxType::PartialCopy,
            SandboxType::FullCopy,
        ] {
            assert_eq!(SandboxType::parse(st.as_str()), Some(st));
        }
        assert_eq!(SandboxType::parse("invalid"), None);
    }

    #[test]
    fn bl4639_sandbox_status_round_trip() {
        for ss in [
            SandboxStatus::Creating,
            SandboxStatus::Active,
            SandboxStatus::Refreshing,
            SandboxStatus::Expired,
            SandboxStatus::Deleted,
        ] {
            assert_eq!(SandboxStatus::parse(ss.as_str()), Some(ss));
        }
        assert_eq!(SandboxStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4639_sandbox_is_usable_only_when_active() {
        let sandbox = SandboxEnvironment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "dev-sandbox".into(),
            sandbox_type: SandboxType::Developer,
            status: SandboxStatus::Active,
            source_tenant_id: Uuid::new_v4(),
            created_at: Utc::now(),
            refreshed_at: None,
            expires_at: None,
            license_count: 5,
            description: None,
        };
        assert!(sandbox.is_usable());

        let creating = SandboxEnvironment {
            status: SandboxStatus::Creating,
            ..sandbox.clone()
        };
        assert!(!creating.is_usable());
    }

    #[test]
    fn bl4639_sandbox_expiry_check() {
        let now = Utc::now();
        let expired = SandboxEnvironment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "old-sandbox".into(),
            sandbox_type: SandboxType::Developer,
            status: SandboxStatus::Active,
            source_tenant_id: Uuid::new_v4(),
            created_at: now - chrono::Duration::days(30),
            refreshed_at: None,
            expires_at: Some(now - chrono::Duration::hours(1)),
            license_count: 5,
            description: None,
        };
        assert!(expired.is_expired(now));

        let valid = SandboxEnvironment {
            expires_at: Some(now + chrono::Duration::days(7)),
            ..expired.clone()
        };
        assert!(!valid.is_expired(now));
    }

    #[test]
    fn bl4639_sandbox_valid_transitions() {
        let sandbox = SandboxEnvironment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "test".into(),
            sandbox_type: SandboxType::Developer,
            status: SandboxStatus::Creating,
            source_tenant_id: Uuid::new_v4(),
            created_at: Utc::now(),
            refreshed_at: None,
            expires_at: None,
            license_count: 5,
            description: None,
        };
        assert!(sandbox.can_transition_to(SandboxStatus::Active));
        assert!(!sandbox.can_transition_to(SandboxStatus::Deleted));

        let active = SandboxEnvironment {
            status: SandboxStatus::Active,
            ..sandbox.clone()
        };
        assert!(active.can_transition_to(SandboxStatus::Refreshing));
        assert!(active.can_transition_to(SandboxStatus::Expired));
        assert!(active.can_transition_to(SandboxStatus::Deleted));
        assert!(!active.can_transition_to(SandboxStatus::Creating));
    }

    // --- Row 149: Translation tests ---

    #[test]
    fn bl4639_language_code_round_trip() {
        for lc in [
            LanguageCode::EnUs,
            LanguageCode::FrFr,
            LanguageCode::DeDe,
            LanguageCode::JaJp,
            LanguageCode::HiIn,
        ] {
            assert_eq!(LanguageCode::parse(lc.as_str()), Some(lc));
        }
        assert_eq!(LanguageCode::parse("xx_XX"), None);
    }

    #[test]
    fn bl4639_resolve_translation_finds_match() {
        let entries = vec![
            TranslationEntry {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                component_type: "CustomLabel".into(),
                component_name: "greeting".into(),
                field_name: "value".into(),
                language_code: "fr_FR".into(),
                translated_value: "Bonjour".into(),
                is_active: true,
                last_modified_at: Utc::now(),
                last_modified_by: Uuid::new_v4(),
            },
            TranslationEntry {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                component_type: "CustomLabel".into(),
                component_name: "greeting".into(),
                field_name: "value".into(),
                language_code: "de_DE".into(),
                translated_value: "Hallo".into(),
                is_active: true,
                last_modified_at: Utc::now(),
                last_modified_by: Uuid::new_v4(),
            },
        ];
        assert_eq!(
            resolve_translation(&entries, "CustomLabel", "greeting", "value", "fr_FR"),
            Some("Bonjour")
        );
        assert_eq!(
            resolve_translation(&entries, "CustomLabel", "greeting", "value", "de_DE"),
            Some("Hallo")
        );
        assert_eq!(
            resolve_translation(&entries, "CustomLabel", "greeting", "value", "ja_JP"),
            None
        );
    }

    #[test]
    fn bl4639_resolve_translation_skips_inactive() {
        let entries = vec![TranslationEntry {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            component_type: "CustomLabel".into(),
            component_name: "farewell".into(),
            field_name: "value".into(),
            language_code: "fr_FR".into(),
            translated_value: "Au revoir".into(),
            is_active: false,
            last_modified_at: Utc::now(),
            last_modified_by: Uuid::new_v4(),
        }];
        assert_eq!(
            resolve_translation(&entries, "CustomLabel", "farewell", "value", "fr_FR"),
            None
        );
    }

    // --- Row 161: App Builder tests ---

    #[test]
    fn bl4639_page_layout_type_round_trip() {
        for plt in [
            PageLayoutType::RecordPage,
            PageLayoutType::HomePage,
            PageLayoutType::AppPage,
            PageLayoutType::ListViewPage,
        ] {
            assert_eq!(PageLayoutType::parse(plt.as_str()), Some(plt));
        }
        assert_eq!(PageLayoutType::parse("invalid"), None);
    }

    #[test]
    fn bl4639_custom_page_validate_record_requires_object() {
        let page = CustomPageDefinition {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "account_detail".into(),
            label: "Account Detail".into(),
            page_layout_type: PageLayoutType::RecordPage,
            object_api_name: None,
            regions: HashMap::new(),
            is_active: true,
            assigned_profile_ids: vec![],
            created_at: Utc::now(),
            last_modified_at: Utc::now(),
        };
        assert!(page.validate().is_err());

        let fixed = CustomPageDefinition {
            object_api_name: Some("account".into()),
            ..page
        };
        assert!(fixed.validate().is_ok());
    }

    #[test]
    fn bl4639_custom_page_validate_rejects_empty_name() {
        let page = CustomPageDefinition {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "".into(),
            label: "Test".into(),
            page_layout_type: PageLayoutType::HomePage,
            object_api_name: None,
            regions: HashMap::new(),
            is_active: true,
            assigned_profile_ids: vec![],
            created_at: Utc::now(),
            last_modified_at: Utc::now(),
        };
        assert!(page.validate().is_err());
    }

    #[test]
    fn bl4639_custom_page_components_in_region() {
        let comp1 = PageComponent {
            id: Uuid::new_v4(),
            component_type: "chart".into(),
            region: "header".into(),
            sort_order: 1,
            properties: HashMap::new(),
            visibility_rules: None,
        };
        let comp2 = PageComponent {
            id: Uuid::new_v4(),
            component_type: "table".into(),
            region: "body".into(),
            sort_order: 1,
            properties: HashMap::new(),
            visibility_rules: None,
        };
        let mut regions = HashMap::new();
        regions.insert("header".into(), vec![comp1]);
        regions.insert("body".into(), vec![comp2]);

        let page = CustomPageDefinition {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "dashboard".into(),
            label: "Dashboard".into(),
            page_layout_type: PageLayoutType::AppPage,
            object_api_name: None,
            regions,
            is_active: true,
            assigned_profile_ids: vec![],
            created_at: Utc::now(),
            last_modified_at: Utc::now(),
        };
        assert_eq!(page.components_in_region("header").len(), 1);
        assert_eq!(page.components_in_region("body").len(), 1);
        assert_eq!(page.components_in_region("footer").len(), 0);
    }

    // --- Row 162: Utility bar tests ---

    #[test]
    fn bl4639_utility_bar_validation_passes() {
        let items = vec![
            UtilityBarItem {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                app_api_name: "sales_app".into(),
                component_type: "history".into(),
                label: "History".into(),
                icon_name: Some("clock".into()),
                sort_order: 1,
                width_px: Some(400),
                height_px: Some(300),
                is_visible: true,
                auto_open: false,
                properties: HashMap::new(),
            },
            UtilityBarItem {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                app_api_name: "sales_app".into(),
                component_type: "notes".into(),
                label: "Notes".into(),
                icon_name: Some("note".into()),
                sort_order: 2,
                width_px: None,
                height_px: None,
                is_visible: true,
                auto_open: false,
                properties: HashMap::new(),
            },
        ];
        assert!(validate_utility_bar(&items, "sales_app").is_ok());
    }

    #[test]
    fn bl4639_utility_bar_rejects_duplicate_sort_order() {
        let items = vec![
            UtilityBarItem {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                app_api_name: "crm_app".into(),
                component_type: "history".into(),
                label: "History".into(),
                icon_name: None,
                sort_order: 1,
                width_px: None,
                height_px: None,
                is_visible: true,
                auto_open: false,
                properties: HashMap::new(),
            },
            UtilityBarItem {
                id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                app_api_name: "crm_app".into(),
                component_type: "notes".into(),
                label: "Notes".into(),
                icon_name: None,
                sort_order: 1,
                width_px: None,
                height_px: None,
                is_visible: true,
                auto_open: false,
                properties: HashMap::new(),
            },
        ];
        assert!(validate_utility_bar(&items, "crm_app").is_err());
    }

    #[test]
    fn bl4639_utility_bar_not_found_for_unknown_app() {
        let items = vec![UtilityBarItem {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            app_api_name: "sales_app".into(),
            component_type: "history".into(),
            label: "History".into(),
            icon_name: None,
            sort_order: 1,
            width_px: None,
            height_px: None,
            is_visible: true,
            auto_open: false,
            properties: HashMap::new(),
        }];
        assert!(validate_utility_bar(&items, "unknown_app").is_err());
    }

    // --- Row 349: Spool/print tests ---

    #[test]
    fn bl4639_spool_job_status_round_trip() {
        for s in [
            SpoolJobStatus::Queued,
            SpoolJobStatus::Processing,
            SpoolJobStatus::Printed,
            SpoolJobStatus::Failed,
            SpoolJobStatus::Cancelled,
        ] {
            assert_eq!(SpoolJobStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(SpoolJobStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4639_spool_output_format_round_trip() {
        for f in [
            SpoolOutputFormat::Pdf,
            SpoolOutputFormat::Postscript,
            SpoolOutputFormat::RawText,
            SpoolOutputFormat::Zpl,
        ] {
            assert_eq!(SpoolOutputFormat::parse(f.as_str()), Some(f));
        }
        assert_eq!(SpoolOutputFormat::parse("invalid"), None);
    }

    #[test]
    fn bl4639_spool_job_terminal_states() {
        let base = SpoolJob {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            document_name: "invoice.pdf".into(),
            output_format: SpoolOutputFormat::Pdf,
            printer_name: Some("HP-LaserJet".into()),
            status: SpoolJobStatus::Queued,
            copies: 1,
            submitted_by: Uuid::new_v4(),
            submitted_at: Utc::now(),
            completed_at: None,
            error_message: None,
            page_count: None,
        };
        assert!(!base.is_terminal());

        let printed = SpoolJob {
            status: SpoolJobStatus::Printed,
            ..base.clone()
        };
        assert!(printed.is_terminal());

        let failed = SpoolJob {
            status: SpoolJobStatus::Failed,
            ..base.clone()
        };
        assert!(failed.is_terminal());
    }

    #[test]
    fn bl4639_spool_job_valid_transitions() {
        let queued = SpoolJob {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            document_name: "report.pdf".into(),
            output_format: SpoolOutputFormat::Pdf,
            printer_name: None,
            status: SpoolJobStatus::Queued,
            copies: 1,
            submitted_by: Uuid::new_v4(),
            submitted_at: Utc::now(),
            completed_at: None,
            error_message: None,
            page_count: None,
        };
        assert!(queued.can_transition_to(SpoolJobStatus::Processing));
        assert!(queued.can_transition_to(SpoolJobStatus::Cancelled));
        assert!(!queued.can_transition_to(SpoolJobStatus::Printed));

        let processing = SpoolJob {
            status: SpoolJobStatus::Processing,
            ..queued.clone()
        };
        assert!(processing.can_transition_to(SpoolJobStatus::Printed));
        assert!(processing.can_transition_to(SpoolJobStatus::Failed));
        assert!(!processing.can_transition_to(SpoolJobStatus::Queued));
    }

    // --- Row 352: Tenant copy tests ---

    #[test]
    fn bl4639_tenant_copy_status_round_trip() {
        for s in [
            TenantCopyStatus::Pending,
            TenantCopyStatus::InProgress,
            TenantCopyStatus::Completed,
            TenantCopyStatus::Failed,
            TenantCopyStatus::RolledBack,
        ] {
            assert_eq!(TenantCopyStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(TenantCopyStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4639_tenant_copy_validate_rejects_same_tenant() {
        let tid = Uuid::new_v4();
        let req = TenantCopyRequest {
            id: Uuid::new_v4(),
            source_tenant_id: tid,
            target_tenant_id: tid,
            status: TenantCopyStatus::Pending,
            copy_metadata: true,
            copy_data: true,
            copy_users: false,
            exclude_tables: vec![],
            requested_by: Uuid::new_v4(),
            requested_at: Utc::now(),
            completed_at: None,
            error_message: None,
            rows_copied: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn bl4639_tenant_copy_validate_rejects_nothing_to_copy() {
        let req = TenantCopyRequest {
            id: Uuid::new_v4(),
            source_tenant_id: Uuid::new_v4(),
            target_tenant_id: Uuid::new_v4(),
            status: TenantCopyStatus::Pending,
            copy_metadata: false,
            copy_data: false,
            copy_users: false,
            exclude_tables: vec![],
            requested_by: Uuid::new_v4(),
            requested_at: Utc::now(),
            completed_at: None,
            error_message: None,
            rows_copied: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn bl4639_tenant_copy_validate_passes() {
        let req = TenantCopyRequest {
            id: Uuid::new_v4(),
            source_tenant_id: Uuid::new_v4(),
            target_tenant_id: Uuid::new_v4(),
            status: TenantCopyStatus::Pending,
            copy_metadata: true,
            copy_data: false,
            copy_users: true,
            exclude_tables: vec!["audit_log".into()],
            requested_by: Uuid::new_v4(),
            requested_at: Utc::now(),
            completed_at: None,
            error_message: None,
            rows_copied: None,
        };
        assert!(req.validate().is_ok());
    }

    #[test]
    fn bl4639_tenant_copy_terminal_states() {
        let base = TenantCopyRequest {
            id: Uuid::new_v4(),
            source_tenant_id: Uuid::new_v4(),
            target_tenant_id: Uuid::new_v4(),
            status: TenantCopyStatus::Pending,
            copy_metadata: true,
            copy_data: true,
            copy_users: false,
            exclude_tables: vec![],
            requested_by: Uuid::new_v4(),
            requested_at: Utc::now(),
            completed_at: None,
            error_message: None,
            rows_copied: None,
        };
        assert!(!base.is_terminal());

        let completed = TenantCopyRequest {
            status: TenantCopyStatus::Completed,
            ..base.clone()
        };
        assert!(completed.is_terminal());

        let failed = TenantCopyRequest {
            status: TenantCopyStatus::Failed,
            ..base.clone()
        };
        assert!(failed.is_terminal());
    }

    // --- Row 353: Health check tests ---

    #[test]
    fn bl4639_health_status_round_trip() {
        for s in [
            HealthStatus::Healthy,
            HealthStatus::Degraded,
            HealthStatus::Unhealthy,
            HealthStatus::Unknown,
        ] {
            assert_eq!(HealthStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(HealthStatus::parse("invalid"), None);
    }

    #[test]
    fn bl4639_aggregate_health_all_healthy() {
        let checks = vec![
            HealthCheckResult {
                check_name: "database".into(),
                status: HealthStatus::Healthy,
                message: None,
                response_time_ms: Some(5),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
            HealthCheckResult {
                check_name: "cache".into(),
                status: HealthStatus::Healthy,
                message: None,
                response_time_ms: Some(1),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
        ];
        let report = aggregate_system_health(&checks);
        assert_eq!(report.overall_status, HealthStatus::Healthy);
        assert_eq!(report.total_checks, 2);
        assert_eq!(report.healthy_count, 2);
        assert_eq!(report.degraded_count, 0);
        assert_eq!(report.unhealthy_count, 0);
    }

    #[test]
    fn bl4639_aggregate_health_degraded_overrides_healthy() {
        let checks = vec![
            HealthCheckResult {
                check_name: "database".into(),
                status: HealthStatus::Healthy,
                message: None,
                response_time_ms: Some(5),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
            HealthCheckResult {
                check_name: "queue".into(),
                status: HealthStatus::Degraded,
                message: Some("high latency".into()),
                response_time_ms: Some(500),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
        ];
        let report = aggregate_system_health(&checks);
        assert_eq!(report.overall_status, HealthStatus::Degraded);
        assert_eq!(report.degraded_count, 1);
    }

    #[test]
    fn bl4639_aggregate_health_unhealthy_overrides_all() {
        let checks = vec![
            HealthCheckResult {
                check_name: "database".into(),
                status: HealthStatus::Healthy,
                message: None,
                response_time_ms: Some(5),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
            HealthCheckResult {
                check_name: "storage".into(),
                status: HealthStatus::Unhealthy,
                message: Some("disk full".into()),
                response_time_ms: None,
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
            HealthCheckResult {
                check_name: "queue".into(),
                status: HealthStatus::Degraded,
                message: None,
                response_time_ms: Some(200),
                checked_at: Utc::now(),
                metadata: HashMap::new(),
            },
        ];
        let report = aggregate_system_health(&checks);
        assert_eq!(report.overall_status, HealthStatus::Unhealthy);
        assert_eq!(report.unhealthy_count, 1);
        assert_eq!(report.degraded_count, 1);
        assert_eq!(report.healthy_count, 1);
    }

    #[test]
    fn bl4639_aggregate_health_empty_is_unknown() {
        let report = aggregate_system_health(&[]);
        assert_eq!(report.overall_status, HealthStatus::Unknown);
        assert_eq!(report.total_checks, 0);
    }
}
