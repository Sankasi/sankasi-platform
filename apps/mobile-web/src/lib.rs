//! BL4622: Mobile-first web UI for the Sankasi platform.
//!
//! Responsive record view, list view, quick actions, offline-tolerant drafts
//! (IndexedDB), and installable as a PWA for phones on the LAN.
//!
//! This crate provides the server-side rendering logic and data models for
//! the mobile web interface. The frontend assets (HTML, CSS, JS, service worker)
//! are served from the `static/` directory and use IndexedDB for offline drafts.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from the mobile-web module.
#[derive(Debug, thiserror::Error)]
pub enum MobileWebError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, MobileWebError>;

// ---------------------------------------------------------------------------
// Viewport breakpoints for responsive layout
// ---------------------------------------------------------------------------

/// Phone breakpoint: below this width, use single-column stacked layout.
pub const PHONE_MAX_WIDTH: u32 = 599;
/// Tablet breakpoint: between phone and desktop widths.
pub const TABLET_MAX_WIDTH: u32 = 1023;

/// The viewport category determined by screen width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportCategory {
    Phone,
    Tablet,
    Desktop,
}

impl ViewportCategory {
    /// Classify a viewport width into a responsive category.
    pub fn from_width(width: u32) -> Self {
        if width <= PHONE_MAX_WIDTH {
            Self::Phone
        } else if width <= TABLET_MAX_WIDTH {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    /// Number of columns in the list view grid for this viewport.
    pub fn list_columns(self) -> u32 {
        match self {
            Self::Phone => 1,
            Self::Tablet => 2,
            Self::Desktop => 3,
        }
    }

    /// Whether the record detail view should show inline (desktop) or as a
    /// full-screen overlay (phone/tablet).
    pub fn record_detail_inline(self) -> bool {
        matches!(self, Self::Desktop)
    }
}

// ---------------------------------------------------------------------------
// Record view model
// ---------------------------------------------------------------------------

/// A field rendered in the mobile record view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordField {
    pub label: String,
    pub api_name: String,
    pub value: serde_json::Value,
    pub display_value: String,
    /// On phone viewports, fields with priority > 3 are collapsed into an
    /// "expand" section to keep the initial view scannable.
    pub priority: u32,
}

/// A record rendered for the mobile view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordView {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub title: String,
    pub fields: Vec<RecordField>,
    pub quick_actions: Vec<QuickAction>,
}

impl RecordView {
    /// Fields visible at the given viewport without expanding.
    pub fn visible_fields(&self, viewport: ViewportCategory) -> Vec<&RecordField> {
        let max_priority = match viewport {
            ViewportCategory::Phone => 3,
            ViewportCategory::Tablet => 5,
            ViewportCategory::Desktop => u32::MAX,
        };
        self.fields
            .iter()
            .filter(|f| f.priority <= max_priority)
            .collect()
    }

    /// Fields hidden behind the expand toggle at the given viewport.
    pub fn collapsed_fields(&self, viewport: ViewportCategory) -> Vec<&RecordField> {
        let max_priority = match viewport {
            ViewportCategory::Phone => 3,
            ViewportCategory::Tablet => 5,
            ViewportCategory::Desktop => u32::MAX,
        };
        self.fields
            .iter()
            .filter(|f| f.priority > max_priority)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// List view model
// ---------------------------------------------------------------------------

/// A single row in the mobile list view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListRow {
    pub id: Uuid,
    pub title: String,
    pub subtitle: Option<String>,
    pub status_badge: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Paginated list response for the mobile UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListView {
    pub object_api_name: String,
    pub tenant_id: Uuid,
    pub rows: Vec<ListRow>,
    pub total_count: u64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

impl ListView {
    /// The number of rows to request per page based on viewport.
    pub fn recommended_page_size(viewport: ViewportCategory) -> u32 {
        match viewport {
            ViewportCategory::Phone => 20,
            ViewportCategory::Tablet => 30,
            ViewportCategory::Desktop => 50,
        }
    }
}

// ---------------------------------------------------------------------------
// Quick actions
// ---------------------------------------------------------------------------

/// A context-sensitive action available on a record or list item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickAction {
    pub id: String,
    pub label: String,
    pub icon: String,
    /// Whether this action requires network connectivity.
    pub requires_online: bool,
}

/// Standard quick actions available on most records.
pub fn standard_quick_actions(object_api_name: &str) -> Vec<QuickAction> {
    let mut actions = vec![
        QuickAction {
            id: "edit".into(),
            label: "Edit".into(),
            icon: "pencil".into(),
            requires_online: false,
        },
        QuickAction {
            id: "share".into(),
            label: "Share".into(),
            icon: "share".into(),
            requires_online: true,
        },
    ];
    // Object-specific actions.
    match object_api_name {
        "lead" | "opportunity" => {
            actions.push(QuickAction {
                id: "convert".into(),
                label: "Convert".into(),
                icon: "arrow-right".into(),
                requires_online: true,
            });
        }
        "case" => {
            actions.push(QuickAction {
                id: "escalate".into(),
                label: "Escalate".into(),
                icon: "arrow-up".into(),
                requires_online: true,
            });
        }
        _ => {}
    }
    actions
}

// ---------------------------------------------------------------------------
// Offline drafts (IndexedDB model)
// ---------------------------------------------------------------------------

/// A draft saved locally via IndexedDB when the device is offline.
/// The frontend serializes this to JSON and stores it in the `drafts` store.
/// When connectivity returns, the sync worker reads pending drafts and
/// submits them to the platform API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineDraft {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub action: DraftAction,
    pub payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub retry_count: u32,
}

/// The kind of operation the draft represents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DraftAction {
    Create,
    Update,
    Delete,
}

impl OfflineDraft {
    /// Validate that a draft has the minimum required fields before saving.
    pub fn validate(&self) -> Result<()> {
        if self.object_api_name.is_empty() {
            return Err(MobileWebError::Validation(
                "object_api_name must not be empty".into(),
            ));
        }
        if self.payload.is_null() {
            return Err(MobileWebError::Validation(
                "payload must not be null".into(),
            ));
        }
        Ok(())
    }

    /// Maximum number of retries before a draft is moved to the dead-letter queue.
    pub const MAX_RETRIES: u32 = 5;

    /// Whether this draft should still be retried.
    pub fn should_retry(&self) -> bool {
        self.retry_count < Self::MAX_RETRIES
    }
}

// ---------------------------------------------------------------------------
// PWA manifest
// ---------------------------------------------------------------------------

/// Generate the PWA manifest.json content for the mobile web app.
pub fn pwa_manifest(lan_base_url: &str) -> serde_json::Value {
    serde_json::json!({
        "name": "Sankasi Mobile",
        "short_name": "Sankasi",
        "description": "Mobile-first CRM/ERP for the Sankasi platform",
        "start_url": format!("{}/m/", lan_base_url),
        "display": "standalone",
        "background_color": "#ffffff",
        "theme_color": "#1a73e8",
        "orientation": "any",
        "icons": [
            {
                "src": format!("{}/m/icons/icon-192.png", lan_base_url),
                "sizes": "192x192",
                "type": "image/png"
            },
            {
                "src": format!("{}/m/icons/icon-512.png", lan_base_url),
                "sizes": "512x512",
                "type": "image/png"
            }
        ],
        "categories": ["business", "productivity"]
    })
}

/// Generate the service worker registration script snippet.
pub fn service_worker_registration() -> &'static str {
    r#"if ('serviceWorker' in navigator) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/m/sw.js', { scope: '/m/' })
      .then(reg => console.log('SW registered:', reg.scope))
      .catch(err => console.error('SW registration failed:', err));
  });
}"#
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4622_tests {
    use super::*;

    /// BL4622: ViewportCategory classifies phone widths correctly.
    #[test]
    fn bl4622_viewport_phone_classification() {
        assert_eq!(ViewportCategory::from_width(320), ViewportCategory::Phone);
        assert_eq!(ViewportCategory::from_width(375), ViewportCategory::Phone);
        assert_eq!(ViewportCategory::from_width(599), ViewportCategory::Phone);
    }

    /// BL4622: ViewportCategory classifies tablet widths correctly.
    #[test]
    fn bl4622_viewport_tablet_classification() {
        assert_eq!(ViewportCategory::from_width(600), ViewportCategory::Tablet);
        assert_eq!(ViewportCategory::from_width(768), ViewportCategory::Tablet);
        assert_eq!(ViewportCategory::from_width(1023), ViewportCategory::Tablet);
    }

    /// BL4622: ViewportCategory classifies desktop widths correctly.
    #[test]
    fn bl4622_viewport_desktop_classification() {
        assert_eq!(
            ViewportCategory::from_width(1024),
            ViewportCategory::Desktop
        );
        assert_eq!(
            ViewportCategory::from_width(1920),
            ViewportCategory::Desktop
        );
    }

    /// BL4622: list_columns returns correct counts per viewport.
    #[test]
    fn bl4622_list_columns_per_viewport() {
        assert_eq!(ViewportCategory::Phone.list_columns(), 1);
        assert_eq!(ViewportCategory::Tablet.list_columns(), 2);
        assert_eq!(ViewportCategory::Desktop.list_columns(), 3);
    }

    /// BL4622: record_detail_inline is only true for desktop.
    #[test]
    fn bl4622_record_detail_inline_only_desktop() {
        assert!(!ViewportCategory::Phone.record_detail_inline());
        assert!(!ViewportCategory::Tablet.record_detail_inline());
        assert!(ViewportCategory::Desktop.record_detail_inline());
    }

    /// BL4622: RecordView visible_fields filters by viewport priority.
    #[test]
    fn bl4622_record_view_visible_fields_phone() {
        let view = RecordView {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "lead".into(),
            title: "Test Lead".into(),
            fields: vec![
                RecordField {
                    label: "Name".into(),
                    api_name: "name".into(),
                    value: serde_json::json!("Acme"),
                    display_value: "Acme".into(),
                    priority: 1,
                },
                RecordField {
                    label: "Email".into(),
                    api_name: "email".into(),
                    value: serde_json::json!("a@b.com"),
                    display_value: "a@b.com".into(),
                    priority: 2,
                },
                RecordField {
                    label: "Phone".into(),
                    api_name: "phone".into(),
                    value: serde_json::json!("555"),
                    display_value: "555".into(),
                    priority: 3,
                },
                RecordField {
                    label: "Address".into(),
                    api_name: "address".into(),
                    value: serde_json::json!("123 St"),
                    display_value: "123 St".into(),
                    priority: 4,
                },
                RecordField {
                    label: "Notes".into(),
                    api_name: "notes".into(),
                    value: serde_json::json!("..."),
                    display_value: "...".into(),
                    priority: 5,
                },
            ],
            quick_actions: vec![],
        };
        // Phone shows priority <= 3.
        let visible = view.visible_fields(ViewportCategory::Phone);
        assert_eq!(visible.len(), 3);
        assert_eq!(visible[0].api_name, "name");
        assert_eq!(visible[2].api_name, "phone");
        // Collapsed shows priority > 3.
        let collapsed = view.collapsed_fields(ViewportCategory::Phone);
        assert_eq!(collapsed.len(), 2);
        assert_eq!(collapsed[0].api_name, "address");
    }

    /// BL4622: RecordView on desktop shows all fields.
    #[test]
    fn bl4622_record_view_desktop_shows_all_fields() {
        let view = RecordView {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "contact".into(),
            title: "Test".into(),
            fields: (1..=10)
                .map(|i| RecordField {
                    label: format!("F{i}"),
                    api_name: format!("f{i}"),
                    value: serde_json::json!(null),
                    display_value: String::new(),
                    priority: i,
                })
                .collect(),
            quick_actions: vec![],
        };
        assert_eq!(view.visible_fields(ViewportCategory::Desktop).len(), 10);
        assert_eq!(view.collapsed_fields(ViewportCategory::Desktop).len(), 0);
    }

    /// BL4622: ListView recommended_page_size scales with viewport.
    #[test]
    fn bl4622_list_view_page_sizes() {
        assert_eq!(ListView::recommended_page_size(ViewportCategory::Phone), 20);
        assert_eq!(
            ListView::recommended_page_size(ViewportCategory::Tablet),
            30
        );
        assert_eq!(
            ListView::recommended_page_size(ViewportCategory::Desktop),
            50
        );
    }

    /// BL4622: standard_quick_actions includes edit and share for all objects.
    #[test]
    fn bl4622_standard_quick_actions_base() {
        let actions = standard_quick_actions("account");
        assert!(actions.iter().any(|a| a.id == "edit"));
        assert!(actions.iter().any(|a| a.id == "share"));
        assert_eq!(actions.len(), 2);
    }

    /// BL4622: standard_quick_actions adds convert for leads/opportunities.
    #[test]
    fn bl4622_quick_actions_lead_has_convert() {
        let actions = standard_quick_actions("lead");
        assert!(actions.iter().any(|a| a.id == "convert"));
        assert_eq!(actions.len(), 3);
    }

    /// BL4622: standard_quick_actions adds escalate for cases.
    #[test]
    fn bl4622_quick_actions_case_has_escalate() {
        let actions = standard_quick_actions("case");
        assert!(actions.iter().any(|a| a.id == "escalate"));
    }

    /// BL4622: OfflineDraft validation rejects empty object_api_name.
    #[test]
    fn bl4622_draft_validation_rejects_empty_object() {
        let draft = OfflineDraft {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: String::new(),
            action: DraftAction::Create,
            payload: serde_json::json!({"name": "test"}),
            created_at: Utc::now(),
            retry_count: 0,
        };
        assert!(draft.validate().is_err());
    }

    /// BL4622: OfflineDraft validation rejects null payload.
    #[test]
    fn bl4622_draft_validation_rejects_null_payload() {
        let draft = OfflineDraft {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "lead".into(),
            action: DraftAction::Create,
            payload: serde_json::Value::Null,
            created_at: Utc::now(),
            retry_count: 0,
        };
        assert!(draft.validate().is_err());
    }

    /// BL4622: OfflineDraft validation passes for valid draft.
    #[test]
    fn bl4622_draft_validation_passes_valid() {
        let draft = OfflineDraft {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "lead".into(),
            action: DraftAction::Create,
            payload: serde_json::json!({"name": "Acme Corp"}),
            created_at: Utc::now(),
            retry_count: 0,
        };
        assert!(draft.validate().is_ok());
    }

    /// BL4622: OfflineDraft should_retry respects MAX_RETRIES.
    #[test]
    fn bl4622_draft_retry_limit() {
        let mut draft = OfflineDraft {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "lead".into(),
            action: DraftAction::Update,
            payload: serde_json::json!({"name": "test"}),
            created_at: Utc::now(),
            retry_count: 0,
        };
        assert!(draft.should_retry());
        draft.retry_count = OfflineDraft::MAX_RETRIES - 1;
        assert!(draft.should_retry());
        draft.retry_count = OfflineDraft::MAX_RETRIES;
        assert!(!draft.should_retry());
        draft.retry_count = OfflineDraft::MAX_RETRIES + 1;
        assert!(!draft.should_retry());
    }

    /// BL4622: OfflineDraft serialization round-trip preserves all fields.
    #[test]
    fn bl4622_draft_serialization_round_trip() {
        let draft = OfflineDraft {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "opportunity".into(),
            action: DraftAction::Create,
            payload: serde_json::json!({"amount": 50000, "stage": "prospecting"}),
            created_at: Utc::now(),
            retry_count: 2,
        };
        let json = serde_json::to_string(&draft).unwrap();
        let back: OfflineDraft = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, draft.id);
        assert_eq!(back.object_api_name, "opportunity");
        assert_eq!(back.action, DraftAction::Create);
        assert_eq!(back.retry_count, 2);
    }

    /// BL4622: PWA manifest contains required fields for installability.
    #[test]
    fn bl4622_pwa_manifest_required_fields() {
        let manifest = pwa_manifest("https://sankasi.local");
        assert_eq!(manifest["name"], "Sankasi Mobile");
        assert_eq!(manifest["display"], "standalone");
        assert!(manifest["start_url"]
            .as_str()
            .unwrap()
            .starts_with("https://sankasi.local/m/"));
        let icons = manifest["icons"].as_array().unwrap();
        assert!(icons.len() >= 2);
        assert!(icons.iter().any(|i| i["sizes"] == "192x192"));
        assert!(icons.iter().any(|i| i["sizes"] == "512x512"));
    }

    /// BL4622: Service worker registration script references correct path.
    #[test]
    fn bl4622_service_worker_registration_path() {
        let sw = service_worker_registration();
        assert!(sw.contains("/m/sw.js"));
        assert!(sw.contains("serviceWorker"));
    }

    /// BL4622: DraftAction serializes to snake_case for IndexedDB storage.
    #[test]
    fn bl4622_draft_action_serialization() {
        let create = serde_json::to_string(&DraftAction::Create).unwrap();
        assert_eq!(create, "\"create\"");
        let update = serde_json::to_string(&DraftAction::Update).unwrap();
        assert_eq!(update, "\"update\"");
        let delete = serde_json::to_string(&DraftAction::Delete).unwrap();
        assert_eq!(delete, "\"delete\"");
    }
}
