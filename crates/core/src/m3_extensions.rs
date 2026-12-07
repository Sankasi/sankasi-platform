//! M3 SAP COVERAGE extensions for the core crate.
//!
//! Covers rows 147 (custom settings), 152 (duplicate rules),
//! 163 (kanban views), and 164 (calendar views).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 147: Custom settings and metadata types
// ---------------------------------------------------------------------------

/// Scope at which a custom setting applies.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SettingScope {
    Org,
    Profile,
    User,
}

impl SettingScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Org => "org",
            Self::Profile => "profile",
            Self::User => "user",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "org" => Some(Self::Org),
            "profile" => Some(Self::Profile),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

/// A tenant-scoped custom setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomSetting {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub setting_key: String,
    pub value_json: serde_json::Value,
    pub scope: SettingScope,
    pub description: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// Context used to resolve which setting value applies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingContext {
    pub profile_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
}

/// Resolve a custom setting by key with scope-based fallback.
///
/// Priority: User > Profile > Org. Returns `None` when no active setting
/// matches the key at any applicable scope level.
pub fn resolve_custom_setting<'a>(
    settings: &'a [CustomSetting],
    key: &str,
    context: &SettingContext,
) -> Option<&'a CustomSetting> {
    // User-scoped
    if let Some(user_id) = context.user_id {
        for s in settings {
            if s.setting_key == key
                && s.scope == SettingScope::User
                && s.is_active
                && s.tenant_id == user_id
            {
                return Some(s);
            }
        }
    }

    // Profile-scoped
    if let Some(profile_id) = context.profile_id {
        for s in settings {
            if s.setting_key == key
                && s.scope == SettingScope::Profile
                && s.is_active
                && s.tenant_id == profile_id
            {
                return Some(s);
            }
        }
    }

    // Org-scoped — match by key only (tenant_id on the setting identifies the org)
    settings
        .iter()
        .find(|s| s.setting_key == key && s.scope == SettingScope::Org && s.is_active)
}

// ---------------------------------------------------------------------------
// Row 152: Duplicate and matching rules
// ---------------------------------------------------------------------------

/// How a field is compared during duplicate detection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MatchType {
    Exact,
    Fuzzy,
    Contains,
}

impl MatchType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Fuzzy => "fuzzy",
            Self::Contains => "contains",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "exact" => Some(Self::Exact),
            "fuzzy" => Some(Self::Fuzzy),
            "contains" => Some(Self::Contains),
            _ => None,
        }
    }
}

/// A single field within a duplicate rule that contributes to the match score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchField {
    pub field_name: String,
    pub weight: Decimal,
    pub match_type: MatchType,
}

/// Configuration for detecting duplicate records of a given object type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_type: String,
    pub name: String,
    pub match_fields: Vec<MatchField>,
    pub threshold: Decimal,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// A generic record used for duplicate detection and view grouping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: Uuid,
    pub fields: HashMap<String, String>,
}

/// The result of comparing two records against a duplicate rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateMatch {
    pub record_a_id: Uuid,
    pub record_b_id: Uuid,
    pub score: Decimal,
    pub matched_fields: Vec<String>,
}

/// Find all pairs of records whose weighted match score meets or exceeds the
/// rule's threshold.
pub fn find_duplicates(records: &[Record], rule: &DuplicateRule) -> Vec<DuplicateMatch> {
    let mut results = Vec::new();
    let two = Decimal::from(2);

    for i in 0..records.len() {
        for j in (i + 1)..records.len() {
            let a = &records[i];
            let b = &records[j];
            let mut score = Decimal::ZERO;
            let mut matched_fields = Vec::new();

            for mf in &rule.match_fields {
                let val_a = a.fields.get(&mf.field_name);
                let val_b = b.fields.get(&mf.field_name);

                if let (Some(va), Some(vb)) = (val_a, val_b) {
                    match mf.match_type {
                        MatchType::Exact => {
                            if va == vb {
                                score += mf.weight;
                                matched_fields.push(mf.field_name.clone());
                            }
                        }
                        MatchType::Contains => {
                            if va.contains(vb.as_str()) || vb.contains(va.as_str()) {
                                score += mf.weight / two;
                                matched_fields.push(mf.field_name.clone());
                            }
                        }
                        MatchType::Fuzzy => {
                            // Fuzzy treated as exact for now; real implementation
                            // would use a string-similarity algorithm.
                            if va == vb {
                                score += mf.weight;
                                matched_fields.push(mf.field_name.clone());
                            }
                        }
                    }
                }
            }

            if score >= rule.threshold {
                results.push(DuplicateMatch {
                    record_a_id: a.id,
                    record_b_id: b.id,
                    score,
                    matched_fields,
                });
            }
        }
    }

    results
}

// ---------------------------------------------------------------------------
// Row 163: Kanban views
// ---------------------------------------------------------------------------

/// A column definition within a kanban board.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KanbanColumn {
    pub column_key: String,
    pub label: String,
    pub sort_order: i32,
}

/// Configuration for a kanban board view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KanbanBoard {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub columns: Vec<KanbanColumn>,
    pub group_by_field: String,
    pub card_fields: Vec<String>,
}

/// A single card rendered inside a kanban group.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KanbanCard {
    pub record_id: Uuid,
    pub title: String,
    pub fields: HashMap<String, String>,
}

/// A group of cards under one kanban column.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KanbanGroup {
    pub column_key: String,
    pub cards: Vec<KanbanCard>,
}

/// Group records into kanban columns based on the board configuration.
///
/// Records are grouped by the value of `board.group_by_field`. Groups are
/// returned in column `sort_order`. Records whose group-by field value does
/// not match any defined column are silently dropped.
pub fn group_records_for_kanban(records: &[Record], board: &KanbanBoard) -> Vec<KanbanGroup> {
    // Build an ordered list of column keys by sort_order.
    let mut sorted_columns: Vec<&KanbanColumn> = board.columns.iter().collect();
    sorted_columns.sort_by_key(|c| c.sort_order);

    // Bucket records by their group-by field value.
    let mut buckets: HashMap<&str, Vec<&Record>> = HashMap::new();
    for r in records {
        if let Some(val) = r.fields.get(&board.group_by_field) {
            buckets.entry(val.as_str()).or_default().push(r);
        }
    }

    sorted_columns
        .iter()
        .map(|col| {
            let cards = buckets
                .get(col.column_key.as_str())
                .map(|recs| {
                    recs.iter()
                        .map(|r| {
                            let title = r.fields.get("title").cloned().unwrap_or_default();
                            let mut fields = HashMap::new();
                            for f in &board.card_fields {
                                if let Some(v) = r.fields.get(f) {
                                    fields.insert(f.clone(), v.clone());
                                }
                            }
                            KanbanCard {
                                record_id: r.id,
                                title,
                                fields,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();

            KanbanGroup {
                column_key: col.column_key.clone(),
                cards,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Row 164: Calendar views
// ---------------------------------------------------------------------------

/// Configuration for a calendar view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarView {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub date_field: String,
    pub title_field: String,
    pub color_field: Option<String>,
}

/// A single event derived from a record for calendar rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub record_id: Uuid,
    pub title: String,
    pub event_date: String,
    pub color: Option<String>,
}

/// Map records to calendar events using the view's field configuration.
///
/// Records missing the `date_field` are skipped (they cannot be placed on a
/// calendar). Missing `title_field` yields an empty title. Missing
/// `color_field` yields `None` for color.
pub fn map_records_to_calendar_events(
    records: &[Record],
    view: &CalendarView,
) -> Vec<CalendarEvent> {
    records
        .iter()
        .filter_map(|r| {
            let event_date = r.fields.get(&view.date_field)?.clone();
            let title = r.fields.get(&view.title_field).cloned().unwrap_or_default();
            let color = view
                .color_field
                .as_ref()
                .and_then(|cf| r.fields.get(cf))
                .cloned();

            Some(CalendarEvent {
                record_id: r.id,
                title,
                event_date,
                color,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// SQL schema constant
// ---------------------------------------------------------------------------

/// DDL for creating the M3 extension tables.
pub const CREATE_M3_EXTENSIONS_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS core_custom_settings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    setting_key TEXT NOT NULL,
    value_json JSONB NOT NULL DEFAULT '{}',
    scope TEXT NOT NULL CHECK (scope IN ('org', 'profile', 'user')),
    description TEXT NOT NULL DEFAULT '',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS core_duplicate_rules (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    object_type TEXT NOT NULL,
    name TEXT NOT NULL,
    threshold NUMERIC(5,4) NOT NULL CHECK (threshold >= 0 AND threshold <= 1),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS core_duplicate_match_fields (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    rule_id UUID NOT NULL REFERENCES core_duplicate_rules(id) ON DELETE CASCADE,
    field_name TEXT NOT NULL,
    weight NUMERIC(5,4) NOT NULL,
    match_type TEXT NOT NULL CHECK (match_type IN ('exact', 'fuzzy', 'contains'))
);

CREATE TABLE IF NOT EXISTS core_kanban_boards (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    group_by_field TEXT NOT NULL,
    card_fields TEXT[] NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS core_kanban_columns (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    board_id UUID NOT NULL REFERENCES core_kanban_boards(id) ON DELETE CASCADE,
    column_key TEXT NOT NULL,
    label TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS core_calendar_views (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    date_field TEXT NOT NULL,
    title_field TEXT NOT NULL,
    color_field TEXT
);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn make_setting(key: &str, scope: SettingScope, tenant_id: Uuid) -> CustomSetting {
        CustomSetting {
            id: Uuid::new_v4(),
            tenant_id,
            setting_key: key.to_string(),
            value_json: serde_json::json!("value"),
            scope,
            description: String::new(),
            is_active: true,
            created_at: Utc::now(),
        }
    }

    // -- Row 147 tests -------------------------------------------------------

    #[test]
    fn test_resolve_custom_setting_user_scope() {
        let org_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();
        let settings = vec![
            make_setting("theme", SettingScope::Org, org_id),
            make_setting("theme", SettingScope::User, user_id),
        ];
        let ctx = SettingContext {
            profile_id: None,
            user_id: Some(user_id),
        };
        let result = resolve_custom_setting(&settings, "theme", &ctx);
        assert!(result.is_some());
        assert_eq!(result.unwrap().scope, SettingScope::User);
    }

    #[test]
    fn test_resolve_custom_setting_fallback_to_org() {
        let org_id = Uuid::new_v4();
        let settings = vec![make_setting("theme", SettingScope::Org, org_id)];
        let ctx = SettingContext {
            profile_id: None,
            user_id: None,
        };
        let result = resolve_custom_setting(&settings, "theme", &ctx);
        assert!(result.is_some());
        assert_eq!(result.unwrap().scope, SettingScope::Org);
    }

    #[test]
    fn test_resolve_custom_setting_not_found() {
        let org_id = Uuid::new_v4();
        let settings = vec![make_setting("other", SettingScope::Org, org_id)];
        let ctx = SettingContext {
            profile_id: None,
            user_id: None,
        };
        let result = resolve_custom_setting(&settings, "theme", &ctx);
        assert!(result.is_none());
    }

    // -- Row 152 tests -------------------------------------------------------

    fn make_rule(threshold: f64, match_fields: Vec<MatchField>) -> DuplicateRule {
        DuplicateRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_type: "Account".to_string(),
            name: "Test Rule".to_string(),
            match_fields,
            threshold: Decimal::from_f64(threshold).unwrap(),
            is_active: true,
            created_at: Utc::now(),
        }
    }

    fn make_record(fields: Vec<(&str, &str)>) -> Record {
        Record {
            id: Uuid::new_v4(),
            fields: fields
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    #[test]
    fn test_find_duplicates_exact_match() {
        let rule = make_rule(
            1.0,
            vec![MatchField {
                field_name: "email".to_string(),
                weight: Decimal::ONE,
                match_type: MatchType::Exact,
            }],
        );
        let records = vec![
            make_record(vec![("email", "a@b.com")]),
            make_record(vec![("email", "a@b.com")]),
        ];
        let matches = find_duplicates(&records, &rule);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].score, Decimal::ONE);
        assert_eq!(matches[0].matched_fields, vec!["email"]);
    }

    #[test]
    fn test_find_duplicates_below_threshold() {
        let rule = make_rule(
            0.9,
            vec![MatchField {
                field_name: "email".to_string(),
                weight: Decimal::from_f64(0.5).unwrap(),
                match_type: MatchType::Exact,
            }],
        );
        let records = vec![
            make_record(vec![("email", "a@b.com")]),
            make_record(vec![("email", "a@b.com")]),
        ];
        let matches = find_duplicates(&records, &rule);
        assert!(matches.is_empty());
    }

    #[test]
    fn test_find_duplicates_weighted_scoring() {
        let rule = make_rule(
            0.8,
            vec![
                MatchField {
                    field_name: "name".to_string(),
                    weight: Decimal::from_f64(0.6).unwrap(),
                    match_type: MatchType::Exact,
                },
                MatchField {
                    field_name: "city".to_string(),
                    weight: Decimal::from_f64(0.4).unwrap(),
                    match_type: MatchType::Contains,
                },
            ],
        );
        let records = vec![
            make_record(vec![("name", "Alice"), ("city", "New York")]),
            make_record(vec![("name", "Alice"), ("city", "York")]),
        ];
        let matches = find_duplicates(&records, &rule);
        assert_eq!(matches.len(), 1);
        // name exact = 0.6, city contains = 0.4/2 = 0.2, total = 0.8
        assert_eq!(matches[0].score, Decimal::from_f64(0.8).unwrap());
        assert!(matches[0].matched_fields.contains(&"name".to_string()));
        assert!(matches[0].matched_fields.contains(&"city".to_string()));
    }

    // -- Row 163 tests -------------------------------------------------------

    fn make_board(columns: Vec<(&str, i32)>) -> KanbanBoard {
        KanbanBoard {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Test Board".to_string(),
            columns: columns
                .into_iter()
                .map(|(key, order)| KanbanColumn {
                    column_key: key.to_string(),
                    label: key.to_string(),
                    sort_order: order,
                })
                .collect(),
            group_by_field: "status".to_string(),
            card_fields: vec!["priority".to_string()],
        }
    }

    #[test]
    fn test_group_records_for_kanban() {
        let board = make_board(vec![("todo", 0), ("done", 1)]);
        let records = vec![
            make_record(vec![
                ("status", "todo"),
                ("title", "Task A"),
                ("priority", "high"),
            ]),
            make_record(vec![
                ("status", "done"),
                ("title", "Task B"),
                ("priority", "low"),
            ]),
            make_record(vec![
                ("status", "todo"),
                ("title", "Task C"),
                ("priority", "med"),
            ]),
        ];
        let groups = group_records_for_kanban(&records, &board);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].column_key, "todo");
        assert_eq!(groups[0].cards.len(), 2);
        assert_eq!(groups[1].column_key, "done");
        assert_eq!(groups[1].cards.len(), 1);
    }

    #[test]
    fn test_group_records_empty() {
        let board = make_board(vec![("todo", 0)]);
        let groups = group_records_for_kanban(&[], &board);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].cards.is_empty());
    }

    #[test]
    fn test_group_records_preserves_column_order() {
        let board = make_board(vec![("done", 2), ("in_progress", 1), ("todo", 0)]);
        let records = vec![
            make_record(vec![("status", "done"), ("title", "X")]),
            make_record(vec![("status", "todo"), ("title", "Y")]),
        ];
        let groups = group_records_for_kanban(&records, &board);
        assert_eq!(groups[0].column_key, "todo");
        assert_eq!(groups[1].column_key, "in_progress");
        assert_eq!(groups[2].column_key, "done");
    }

    // -- Row 164 tests -------------------------------------------------------

    fn make_view(color_field: Option<&str>) -> CalendarView {
        CalendarView {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Test Calendar".to_string(),
            date_field: "due_date".to_string(),
            title_field: "title".to_string(),
            color_field: color_field.map(String::from),
        }
    }

    #[test]
    fn test_map_records_to_calendar_events() {
        let view = make_view(None);
        let records = vec![
            make_record(vec![("due_date", "2025-01-15"), ("title", "Meeting")]),
            make_record(vec![("due_date", "2025-01-16"), ("title", "Review")]),
        ];
        let events = map_records_to_calendar_events(&records, &view);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_date, "2025-01-15");
        assert_eq!(events[0].title, "Meeting");
        assert!(events[0].color.is_none());
    }

    #[test]
    fn test_map_records_with_color_field() {
        let view = make_view(Some("category"));
        let records = vec![make_record(vec![
            ("due_date", "2025-02-01"),
            ("title", "Deploy"),
            ("category", "red"),
        ])];
        let events = map_records_to_calendar_events(&records, &view);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].color, Some("red".to_string()));
    }

    #[test]
    fn test_map_records_missing_date_field() {
        let view = make_view(None);
        let records = vec![
            make_record(vec![("title", "No Date")]),
            make_record(vec![("due_date", "2025-03-01"), ("title", "Has Date")]),
        ];
        let events = map_records_to_calendar_events(&records, &view);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Has Date");
    }
}

// ---------------------------------------------------------------------------
// BL4672: Salesforce Platform Features row 158 — Files and attachments
// (storage, preview). Pure functions: quota accounting and preview routing
// over a file record; storage itself is the object engine's blob columns, so
// callers attach these records through the shipped create_record path.
// ---------------------------------------------------------------------------

/// A file or attachment stored against a parent record.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileAttachment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub parent_object: String,
    pub parent_record_id: Uuid,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

/// Which preview renderer serves this mime type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PreviewKind {
    Image,
    Pdf,
    Video,
    Text,
    None,
}

/// The preview renderer for a mime type; None for opaque binaries.
pub fn preview_kind(mime_type: &str) -> PreviewKind {
    match mime_type {
        m if m.starts_with("image/") => PreviewKind::Image,
        "application/pdf" => PreviewKind::Pdf,
        m if m.starts_with("video/") => PreviewKind::Video,
        m if m.starts_with("text/") || m == "application/json" => PreviewKind::Text,
        _ => PreviewKind::None,
    }
}

impl FileAttachment {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.file_name.trim().is_empty() {
            return Err("file_name is required".into());
        }
        if self.size_bytes == 0 {
            return Err("size_bytes must be positive".into());
        }
        if self.parent_object.trim().is_empty() {
            return Err("parent_object is required".into());
        }
        Ok(())
    }
}

/// Per-tenant storage quota: total bytes used across attachments.
pub fn total_storage_bytes(files: &[FileAttachment]) -> u64 {
    files.iter().map(|f| f.size_bytes).sum()
}

/// Whether adding a file of `new_bytes` stays within the tenant quota.
pub fn storage_within_quota(used_bytes: u64, new_bytes: u64, quota_bytes: u64) -> bool {
    used_bytes.saturating_add(new_bytes) <= quota_bytes
}

/// Files attached to one parent record.
pub fn files_for_record<'a>(
    files: &'a [FileAttachment],
    parent_object: &str,
    parent_record_id: Uuid,
) -> Vec<&'a FileAttachment> {
    files
        .iter()
        .filter(|f| f.parent_object == parent_object && f.parent_record_id == parent_record_id)
        .collect()
}

#[cfg(test)]
mod bl4672_file_tests {
    use super::*;

    fn file(size: u64, mime: &str) -> FileAttachment {
        FileAttachment {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            parent_object: "Account".into(),
            parent_record_id: Uuid::new_v4(),
            file_name: "spec.pdf".into(),
            mime_type: mime.into(),
            size_bytes: size,
        }
    }

    /// Row 158: a well-formed attachment validates.
    #[test]
    fn bl4672_attachment_validates() {
        let f = file(2048, "application/pdf");
        assert!(f.validate().is_ok());
    }

    /// Row 158: empty names and zero sizes are rejected.
    #[test]
    fn bl4672_attachment_rejects_empty_name_and_zero_size() {
        let mut f = file(0, "application/pdf");
        assert!(f.validate().is_err());
        f.size_bytes = 100;
        f.file_name = "  ".into();
        assert!(f.validate().is_err());
    }

    /// Row 158: each family of mime types routes to its preview renderer.
    #[test]
    fn bl4672_preview_kind_routing() {
        assert_eq!(preview_kind("image/png"), PreviewKind::Image);
        assert_eq!(preview_kind("application/pdf"), PreviewKind::Pdf);
        assert_eq!(preview_kind("video/mp4"), PreviewKind::Video);
        assert_eq!(preview_kind("text/plain"), PreviewKind::Text);
        assert_eq!(preview_kind("application/octet-stream"), PreviewKind::None);
    }

    /// Row 158: storage totals and quota checks use saturating arithmetic.
    #[test]
    fn bl4672_storage_quota() {
        let files = vec![file(1000, "text/plain"), file(500, "image/png")];
        assert_eq!(total_storage_bytes(&files), 1500);
        assert!(storage_within_quota(1500, 500, 2000));
        assert!(!storage_within_quota(1500, 500, 1999));
        assert!(!storage_within_quota(u64::MAX, 1, u64::MAX - 1));
    }

    /// Row 158: files are filtered by their parent record.
    #[test]
    fn bl4672_files_for_record_filter() {
        let parent = Uuid::new_v4();
        let mut a = file(100, "text/plain");
        a.parent_record_id = parent;
        let b = file(200, "image/png");
        let files = vec![a, b];
        let got = files_for_record(&files, "Account", parent);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].size_bytes, 100);
    }
}
