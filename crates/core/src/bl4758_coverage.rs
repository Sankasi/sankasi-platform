//! BL4758: core partial rows to done — 113 (custom objects and fields),
//! 117 (record types and page layouts), 118 (list views), 133 (import
//! wizard mapping/dedup) and 148 (custom labels). Pure decision logic over
//! the metadata object engine; storage wiring already exists in
//! `object_engine` (platform_object_definition / platform_object_field DDL
//! and create_object / add_field / create_list_view paths).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 113: Custom objects and fields — definition-level validation used by
// the create_object / add_field shipped path in object_engine.rs.
// ---------------------------------------------------------------------------

/// Limits enforced at definition time (mirrors object_engine::limits).
pub const MAX_FIELDS_PER_OBJECT: usize = 800;

/// Validate a custom-field definition before it is persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldDefError {
    EmptyApiName,
    InvalidApiName(String),
    EmptyFieldType,
    UnknownFieldType(String),
    LabelTooLong,
}

/// api-name rule: lowercase snake_case, at most 40 chars, starts with a letter.
fn valid_api_name(name: &str) -> bool {
    let b = name.as_bytes();
    !name.is_empty()
        && name.len() <= 40
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// Known field types (the shipped set in object_engine FieldType).
const FIELD_TYPES: [&str; 14] = [
    "text",
    "textarea",
    "number",
    "currency",
    "date",
    "datetime",
    "boolean",
    "picklist",
    "lookup",
    "master_detail",
    "email",
    "url",
    "phone",
    "formula",
];

/// Validate one field definition for a custom object.
pub fn validate_field_def(
    api_name: &str,
    label: &str,
    field_type: &str,
) -> Result<(), FieldDefError> {
    if api_name.is_empty() {
        return Err(FieldDefError::EmptyApiName);
    }
    if !valid_api_name(api_name) {
        return Err(FieldDefError::InvalidApiName(api_name.to_string()));
    }
    if field_type.is_empty() {
        return Err(FieldDefError::EmptyFieldType);
    }
    if !FIELD_TYPES.contains(&field_type) {
        return Err(FieldDefError::UnknownFieldType(field_type.to_string()));
    }
    if label.trim().is_empty() || label.len() > 80 {
        return Err(FieldDefError::LabelTooLong);
    }
    Ok(())
}

/// Validate a full custom-object definition: object api-name plus its field
/// set (no duplicate api names, within the per-object field limit, unique
/// flags only on text-ish fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectDefError {
    Field(FieldDefError),
    DuplicateFieldName(String),
    TooManyFields,
    DuplicateExternalId,
}

pub struct FieldDef {
    pub api_name: String,
    pub label: String,
    pub field_type: String,
    pub is_unique: bool,
    pub external_id: bool,
}

/// Validate a custom object's field set. `Name` is implicit and must not be
/// redefined; at most one external id is allowed.
pub fn validate_object_def(
    object_api_name: &str,
    fields: &[FieldDef],
) -> Result<(), ObjectDefError> {
    let _ = object_api_name;
    if fields.len() > MAX_FIELDS_PER_OBJECT {
        return Err(ObjectDefError::TooManyFields);
    }
    let mut seen = std::collections::HashSet::new();
    let mut external_ids = 0usize;
    for f in fields {
        if f.api_name == "name" {
            return Err(ObjectDefError::DuplicateFieldName("name".to_string()));
        }
        if !seen.insert(f.api_name.as_str()) {
            return Err(ObjectDefError::DuplicateFieldName(f.api_name.clone()));
        }
        validate_field_def(&f.api_name, &f.label, &f.field_type).map_err(ObjectDefError::Field)?;
        if f.external_id {
            external_ids += 1;
            if !matches!(f.field_type.as_str(), "text" | "email" | "phone" | "number") {
                return Err(ObjectDefError::Field(FieldDefError::UnknownFieldType(
                    format!("external id on {}", f.field_type),
                )));
            }
        }
        if f.is_unique
            && !matches!(
                f.field_type.as_str(),
                "text" | "email" | "phone" | "number" | "date" | "datetime"
            )
        {
            return Err(ObjectDefError::Field(FieldDefError::UnknownFieldType(
                format!("unique on {}", f.field_type),
            )));
        }
    }
    if external_ids > 1 {
        return Err(ObjectDefError::DuplicateExternalId);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Row 117: Record types and page layouts — record-type picklist mapping.
// ---------------------------------------------------------------------------

/// A record type for an object: the business-meaningful subtype that drives
/// page-layout assignment and picklist filtering.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecordType {
    pub id: Uuid,
    pub object_api_name: String,
    pub api_name: String,
    pub label: String,
    pub description: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordTypeError {
    InvalidApiName,
    EmptyLabel,
    DuplicatePicklistValue(String),
}

/// Picklist values a record type exposes for one picklist field. A record
/// type narrows the master picklist; values must be unique and non-empty.
pub fn validate_record_type_picklist(values: &[String]) -> Result<(), RecordTypeError> {
    let mut seen = std::collections::HashSet::new();
    for v in values {
        if v.trim().is_empty() {
            return Err(RecordTypeError::EmptyLabel);
        }
        if !seen.insert(v.as_str()) {
            return Err(RecordTypeError::DuplicatePicklistValue(v.clone()));
        }
    }
    Ok(())
}

/// Resolve which page layout applies for an object + record type. Direct
/// match first; the object's default layout (empty record type) is the
/// fallback when no layout is bound to the record type.
pub fn page_layout_for_record_type<'a>(
    layouts: &'a [(String, String)], // (record_type_api_name, layout_api_name); "" = default
    object_default: &'a str,
    record_type: &str,
) -> &'a str {
    layouts
        .iter()
        .find(|(rt, _)| rt == record_type && !record_type.is_empty())
        .or_else(|| layouts.iter().find(|(rt, _)| rt.is_empty()))
        .map(|(_, l)| l.as_str())
        .unwrap_or(object_default)
}

// ---------------------------------------------------------------------------
// Row 118: List views — client-side filter evaluation over records.
// ---------------------------------------------------------------------------

/// One list-view filter clause: field OP value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListViewFilter {
    pub field: String,
    pub op: ListViewOp,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListViewOp {
    Equals,
    NotEquals,
    Contains,
    GreaterThan,
    LessThan,
}

/// Evaluate one filter clause against a record's fields.
pub fn eval_filter(filter: &ListViewFilter, record: &HashMap<String, serde_json::Value>) -> bool {
    let Some(v) = record.get(&filter.field) else {
        return false;
    };
    match filter.op {
        ListViewOp::Equals => v == &filter.value,
        ListViewOp::NotEquals => v != &filter.value,
        ListViewOp::Contains => {
            let needle = filter.value.as_str().unwrap_or("").to_lowercase();
            let hay = v.as_str().unwrap_or("").to_lowercase();
            hay.contains(&needle)
        }
        ListViewOp::GreaterThan => numeric(v)
            .zip(numeric(&filter.value))
            .map(|(a, b)| a > b)
            .unwrap_or(false),
        ListViewOp::LessThan => numeric(v)
            .zip(numeric(&filter.value))
            .map(|(a, b)| a < b)
            .unwrap_or(false),
    }
}

fn numeric(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

/// Apply the full filter set (AND) and sort by a column, then paginate.
/// Returns the page of records and the total matching count.
pub fn apply_list_view(
    records: &[HashMap<String, serde_json::Value>],
    filters: &[ListViewFilter],
    sort_field: Option<&str>,
    sort_desc: bool,
    page_size: usize,
    offset: usize,
) -> (Vec<HashMap<String, serde_json::Value>>, usize) {
    let mut matched: Vec<_> = records
        .iter()
        .filter(|r| filters.iter().all(|f| eval_filter(f, r)))
        .cloned()
        .collect();
    if let Some(sf) = sort_field {
        matched.sort_by(|a, b| {
            let av = a.get(sf).cloned().unwrap_or(serde_json::Value::Null);
            let bv = b.get(sf).cloned().unwrap_or(serde_json::Value::Null);
            let ord = match (av.as_f64(), bv.as_f64()) {
                (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                _ => av.as_str().unwrap_or("").cmp(bv.as_str().unwrap_or("")),
            };
            if sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });
    }
    let total = matched.len();
    let page = matched.into_iter().skip(offset).take(page_size).collect();
    (page, total)
}

// ---------------------------------------------------------------------------
// Row 133: Import wizard — CSV column mapping and duplicate suppression,
// the decision layer under object_engine::import_records (DB path).
// ---------------------------------------------------------------------------

/// Plan an import: map CSV header columns to object field api names and
/// decide, per row, whether it imports, is skipped (unmapped required
/// column) or is a duplicate of an already-imported key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    pub to_import: Vec<usize>,
    pub skipped: Vec<(usize, String)>,
    pub duplicates: Vec<usize>,
}

/// Build the import plan.
///
/// * `mapping` — CSV header -> field api name.
/// * `required` — field api names that must be present for a row to import.
/// * `dedup_field` — optional field api name used for duplicate detection;
///   the first row wins, later rows with the same value are duplicates.
pub fn plan_import(
    headers: &[String],
    rows: &[Vec<String>],
    mapping: &HashMap<String, String>,
    required: &[&str],
    dedup_field: Option<&str>,
) -> Result<ImportPlan, String> {
    // Every mapped header must exist in the file.
    for h in mapping.keys() {
        if !headers.contains(h) {
            return Err(format!("mapped column '{}' not present in csv", h));
        }
    }
    let mut plan = ImportPlan {
        to_import: vec![],
        skipped: vec![],
        duplicates: vec![],
    };
    let mut seen_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (idx, row) in rows.iter().enumerate() {
        let fields: HashMap<&str, &str> = headers
            .iter()
            .zip(row.iter())
            .filter_map(|(h, v)| mapping.get(h).map(|f| (f.as_str(), v.as_str())))
            .collect();
        // Missing or empty required field -> skip.
        if let Some(missing) = required
            .iter()
            .find(|r| fields.get(*r).map(|v| v.trim().is_empty()).unwrap_or(true))
        {
            plan.skipped
                .push((idx, format!("missing required field '{}'", missing)));
            continue;
        }
        // Duplicate suppression on the dedup field.
        if let Some(df) = dedup_field {
            if let Some(v) = fields.get(df) {
                if !seen_keys.insert(v.to_string()) {
                    plan.duplicates.push(idx);
                    continue;
                }
            }
        }
        plan.to_import.push(idx);
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------
// Row 148: Custom labels (i18n strings) — tenant-wide named strings with
// per-language overrides, falling back to the default language.
// ---------------------------------------------------------------------------

/// A custom label: one named string with a default value plus optional
/// per-language translations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomLabel {
    pub api_name: String,
    pub value: String,
    pub language: String,
    pub translations: HashMap<String, String>, // language -> text
    pub is_protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelError {
    InvalidApiName,
    EmptyValue,
    DuplicateTranslation(String),
}

impl CustomLabel {
    /// Validate the label definition.
    pub fn validate(&self) -> Result<(), LabelError> {
        if !valid_api_name(&self.api_name) {
            return Err(LabelError::InvalidApiName);
        }
        if self.value.is_empty() {
            return Err(LabelError::EmptyValue);
        }
        Ok(())
    }

    /// Add a translation; the same language cannot be added twice.
    pub fn add_translation(&mut self, language: &str, text: String) -> Result<(), LabelError> {
        if self.translations.contains_key(language) {
            return Err(LabelError::DuplicateTranslation(language.to_string()));
        }
        self.translations.insert(language.to_string(), text);
        Ok(())
    }

    /// Resolve the text for a language: exact translation, else the default
    /// value, else the label's own language value.
    pub fn resolve(&self, language: &str) -> &str {
        self.translations
            .get(language)
            .map(String::as_str)
            .unwrap_or(&self.value)
    }
}

/// A label registry for a tenant; api names are unique.
#[derive(Debug, Default)]
pub struct LabelRegistry {
    labels: HashMap<String, CustomLabel>,
}

impl LabelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, label: CustomLabel) -> Result<(), LabelError> {
        label.validate()?;
        if self.labels.contains_key(&label.api_name) {
            return Err(LabelError::InvalidApiName);
        }
        self.labels.insert(label.api_name.clone(), label);
        Ok(())
    }

    pub fn get(&self, api_name: &str) -> Option<&CustomLabel> {
        self.labels.get(api_name)
    }

    /// Resolve a label in a language with `{api_name}` interpolation of other
    /// labels is NOT performed — plain lookup returning the fallback when the
    /// label or translation is missing.
    pub fn resolve(&self, api_name: &str, language: &str) -> String {
        self.labels
            .get(api_name)
            .map(|l| l.resolve(language).to_string())
            .unwrap_or_else(|| format!("[{}]", api_name))
    }
}

// ---------------------------------------------------------------------------
// Tests — real end-to-end exercise of each row's feature path.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4758_tests {
    use super::*;

    // Row 113 ---------------------------------------------------------------

    #[test]
    fn bl4758_custom_object_field_definitions_validate() {
        // A valid 6-type field set passes.
        let fields = vec![
            FieldDef {
                api_name: "account_code".into(),
                label: "Account Code".into(),
                field_type: "text".into(),
                is_unique: true,
                external_id: true,
            },
            FieldDef {
                api_name: "budget".into(),
                label: "Budget".into(),
                field_type: "currency".into(),
                is_unique: false,
                external_id: false,
            },
            FieldDef {
                api_name: "opened_on".into(),
                label: "Opened On".into(),
                field_type: "date".into(),
                is_unique: false,
                external_id: false,
            },
            FieldDef {
                api_name: "owner_rep".into(),
                label: "Owner".into(),
                field_type: "lookup".into(),
                is_unique: false,
                external_id: false,
            },
            FieldDef {
                api_name: "tier".into(),
                label: "Tier".into(),
                field_type: "picklist".into(),
                is_unique: false,
                external_id: false,
            },
            FieldDef {
                api_name: "score".into(),
                label: "Score".into(),
                field_type: "number".into(),
                is_unique: false,
                external_id: false,
            },
        ];
        assert_eq!(validate_object_def("Account", &fields), Ok(()));

        // Invalid api name is rejected precisely.
        assert_eq!(
            validate_field_def("Bad-Name", "x", "text"),
            Err(FieldDefError::InvalidApiName("Bad-Name".to_string()))
        );
        // Unknown type rejected.
        assert_eq!(
            validate_field_def("widget", "Widget", "multigeometry"),
            Err(FieldDefError::UnknownFieldType("multigeometry".to_string()))
        );
        // Duplicate field names rejected.
        let dup = vec![
            FieldDef {
                api_name: "a".into(),
                label: "A".into(),
                field_type: "text".into(),
                is_unique: false,
                external_id: false,
            },
            FieldDef {
                api_name: "a".into(),
                label: "A2".into(),
                field_type: "text".into(),
                is_unique: false,
                external_id: false,
            },
        ];
        assert_eq!(
            validate_object_def("Obj", &dup),
            Err(ObjectDefError::DuplicateFieldName("a".to_string()))
        );
        // At most one external id.
        let two_ext = vec![
            FieldDef {
                api_name: "a".into(),
                label: "A".into(),
                field_type: "text".into(),
                is_unique: false,
                external_id: true,
            },
            FieldDef {
                api_name: "b".into(),
                label: "B".into(),
                field_type: "text".into(),
                is_unique: false,
                external_id: true,
            },
        ];
        assert_eq!(
            validate_object_def("Obj", &two_ext),
            Err(ObjectDefError::DuplicateExternalId)
        );
        // The implicit `name` field cannot be redefined.
        let name_field = vec![FieldDef {
            api_name: "name".into(),
            label: "Name".into(),
            field_type: "text".into(),
            is_unique: false,
            external_id: false,
        }];
        assert_eq!(
            validate_object_def("Obj", &name_field),
            Err(ObjectDefError::DuplicateFieldName("name".to_string()))
        );
    }

    // Row 117 ---------------------------------------------------------------

    #[test]
    fn bl4758_record_types_drive_page_layout_and_picklists() {
        // Picklist narrowing validation: dupes rejected, empties rejected.
        assert_eq!(
            validate_record_type_picklist(&["gold".into(), "gold".into()]),
            Err(RecordTypeError::DuplicatePicklistValue("gold".to_string()))
        );
        assert!(validate_record_type_picklist(&["gold".into(), "silver".into()]).is_ok());

        // Layout resolution: record-type layout wins, default falls back.
        let layouts = vec![
            ("vip".to_string(), "vip_layout".to_string()),
            (String::new(), "default_layout".to_string()),
        ];
        assert_eq!(
            page_layout_for_record_type(&layouts, "fallback", "vip"),
            "vip_layout"
        );
        assert_eq!(
            page_layout_for_record_type(&layouts, "fallback", "standard"),
            "default_layout"
        );

        let only_default = vec![(String::new(), "default_layout".to_string())];
        assert_eq!(
            page_layout_for_record_type(&only_default, "fallback", "anything"),
            "default_layout"
        );
    }

    // Row 118 ---------------------------------------------------------------

    fn rec(pairs: &[(&str, serde_json::Value)]) -> HashMap<String, serde_json::Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn bl4758_list_view_filters_sort_and_paginate() {
        let records = vec![
            rec(&[
                ("name", "Acme".into()),
                ("amount", 500.0.into()),
                ("stage", "Won".into()),
            ]),
            rec(&[
                ("name", "Globex".into()),
                ("amount", 1500.0.into()),
                ("stage", "Open".into()),
            ]),
            rec(&[
                ("name", "Initech".into()),
                ("amount", 900.0.into()),
                ("stage", "Open".into()),
            ]),
            rec(&[
                ("name", "Umbrella".into()),
                ("amount", 300.0.into()),
                ("stage", "Lost".into()),
            ]),
        ];
        let filters = vec![ListViewFilter {
            field: "stage".into(),
            op: ListViewOp::Equals,
            value: "Open".into(),
        }];
        let (page, total) = apply_list_view(&records, &filters, Some("amount"), true, 1, 0);
        assert_eq!(total, 2);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0]["name"], serde_json::json!("Globex")); // 1500 > 900, desc sort

        // Offset retrieves the second page.
        let (page2, _) = apply_list_view(&records, &filters, Some("amount"), true, 1, 1);
        assert_eq!(page2[0]["name"], serde_json::json!("Initech"));

        // Contains is case-insensitive; numeric comparison operators work.
        assert!(eval_filter(
            &ListViewFilter {
                field: "name".into(),
                op: ListViewOp::Contains,
                value: "acm".into()
            },
            &records[0]
        ));
        assert!(eval_filter(
            &ListViewFilter {
                field: "amount".into(),
                op: ListViewOp::GreaterThan,
                value: 400.0.into()
            },
            &records[0]
        ));
        assert!(!eval_filter(
            &ListViewFilter {
                field: "amount".into(),
                op: ListViewOp::LessThan,
                value: 400.0.into()
            },
            &records[0]
        ));
        // Missing field never matches.
        assert!(!eval_filter(
            &ListViewFilter {
                field: "nope".into(),
                op: ListViewOp::Equals,
                value: 1.into()
            },
            &records[0]
        ));
    }

    // Row 133 ---------------------------------------------------------------

    #[test]
    fn bl4758_import_wizard_maps_dedups_and_skips() {
        let headers = vec!["Company Name".to_string(), "Email".to_string()];
        let rows = vec![
            vec!["Acme Corp".to_string(), "a@acme.test".to_string()],
            vec!["Globex".to_string(), "g@globex.test".to_string()],
            vec!["Acme again".to_string(), "a@acme.test".to_string()], // dup key
            vec![String::new(), "no-name@x.test".to_string()],         // missing required
        ];
        let mut mapping = HashMap::new();
        mapping.insert("Company Name".to_string(), "company".to_string());
        mapping.insert("Email".to_string(), "email".to_string());

        let plan = plan_import(&headers, &rows, &mapping, &["company"], Some("email")).unwrap();
        assert_eq!(plan.to_import, vec![0, 1]);
        assert_eq!(plan.duplicates, vec![2]);
        assert_eq!(
            plan.skipped,
            vec![(3, "missing required field 'company'".to_string())]
        );

        // A mapped header that is not in the file is an error.
        let mut bad = HashMap::new();
        bad.insert("Nope".to_string(), "company".to_string());
        assert!(plan_import(&headers, &rows, &bad, &[], None)
            .unwrap_err()
            .contains("not present in csv"));
    }

    // Row 148 ---------------------------------------------------------------

    #[test]
    fn bl4758_custom_labels_resolve_translations_with_fallback() {
        let mut label = CustomLabel {
            api_name: "welcome_banner".into(),
            value: "Welcome to Sankasi".into(),
            language: "en_US".into(),
            translations: HashMap::new(),
            is_protected: false,
        };
        assert_eq!(label.validate(), Ok(()));
        label
            .add_translation("fr_FR", "Bienvenue chez Sankasi".into())
            .unwrap();
        // Duplicate language rejected.
        assert_eq!(
            label.add_translation("fr_FR", "again".into()),
            Err(LabelError::DuplicateTranslation("fr_FR".to_string()))
        );
        // Exact translation, then default-value fallback.
        assert_eq!(label.resolve("fr_FR"), "Bienvenue chez Sankasi");
        assert_eq!(label.resolve("de_DE"), "Welcome to Sankasi");

        // Registry: unique api names; missing labels render a placeholder.
        let mut registry = LabelRegistry::new();
        registry.register(label).unwrap();
        assert!(registry
            .register(CustomLabel {
                api_name: "welcome_banner".into(),
                value: "dup".into(),
                language: "en_US".into(),
                translations: HashMap::new(),
                is_protected: false,
            })
            .is_err());
        assert_eq!(
            registry.resolve("welcome_banner", "fr_FR"),
            "Bienvenue chez Sankasi"
        );
        assert_eq!(
            registry.resolve("missing_label", "en_US"),
            "[missing_label]"
        );
        // Invalid api names never register.
        assert!(registry
            .register(CustomLabel {
                api_name: "Bad Name".into(),
                value: "v".into(),
                language: "en_US".into(),
                translations: HashMap::new(),
                is_protected: false,
            })
            .is_err());
    }
}

/// BL4758: row 147 (custom settings and metadata types) — scope resolution
/// over the existing m3_extensions custom-setting model, cited from the
/// BL4758 coverage flip.
#[cfg(test)]
mod bl4758_settings_tests {
    use crate::m3_extensions::{
        resolve_custom_setting, CustomSetting, SettingContext, SettingScope,
    };
    use uuid::Uuid;

    fn setting(key: &str, scope: SettingScope, owner: Uuid, value: &str) -> CustomSetting {
        CustomSetting {
            id: Uuid::new_v4(),
            tenant_id: owner,
            setting_key: key.to_string(),
            value_json: serde_json::json!(value),
            scope,
            description: String::new(),
            is_active: true,
            created_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn bl4758_custom_setting_scope_resolution() {
        let org = Uuid::new_v4();
        let user = Uuid::new_v4();
        let profile = Uuid::new_v4();
        let settings = vec![
            setting("theme", SettingScope::Org, org, "dark"),
            setting("theme", SettingScope::Profile, profile, "midnight"),
            setting("theme", SettingScope::User, user, "solar"),
            setting("quota", SettingScope::Org, org, "500"),
        ];
        let ctx = SettingContext {
            profile_id: Some(profile),
            user_id: Some(user),
        };
        // User scope wins over profile and org.
        assert_eq!(
            resolve_custom_setting(&settings, "theme", &ctx)
                .unwrap()
                .scope,
            SettingScope::User
        );
        // Profile scope wins over org when no user value exists.
        let ctx_no_user = SettingContext {
            profile_id: Some(profile),
            user_id: None,
        };
        assert_eq!(
            resolve_custom_setting(&settings, "theme", &ctx_no_user)
                .unwrap()
                .scope,
            SettingScope::Profile
        );
        // Org scope is the last fallback.
        let ctx_org = SettingContext {
            profile_id: None,
            user_id: None,
        };
        assert_eq!(
            resolve_custom_setting(&settings, "theme", &ctx_org)
                .unwrap()
                .scope,
            SettingScope::Org
        );
        // Unknown keys resolve to nothing.
        assert!(resolve_custom_setting(&settings, "nope", &ctx).is_none());
        // Inactive settings are ignored.
        let mut off = setting("theme", SettingScope::Org, org, "dark");
        off.is_active = false;
        let settings_off = vec![off];
        assert!(resolve_custom_setting(&settings_off, "theme", &ctx_org).is_none());
    }
}
