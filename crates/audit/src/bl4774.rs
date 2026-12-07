//! BL4774 — COVERAGE row 143: audit trail of setup changes and field history.
//!
//! `is_setup_change` classifies an audit event as a setup/administrative
//! change (the Setup Audit Trail), and `field_history` diffs a before/after
//! payload pair into per-field changes (the field history a record shows).

use serde_json::Value;

/// Whether an audit event records a setup change: a create/update/delete/grant
/// action against metadata, configuration or access control (the Setup Audit
/// Trail), not business data.
pub fn is_setup_change(action: &str, entity: &str) -> bool {
    let setup_entities = [
        "user",
        "profile",
        "permission_set",
        "role",
        "flow",
        "custom_field",
        "object",
        "layout",
        "validation_rule",
        "workflow_rule",
        "organization",
        "email_template",
        "apex_class",
    ];
    let setup_actions = [
        "create",
        "update",
        "delete",
        "grant",
        "revoke",
        "activate",
        "deactivate",
    ];
    let e = entity.to_lowercase();
    let a = action.to_lowercase();
    setup_entities.iter().any(|s| e.contains(s))
        && setup_actions.iter().any(|s| a == *s || a.starts_with(s))
}

/// One changed field: its name, the old value and the new one.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldChange {
    pub field: String,
    pub before: Value,
    pub after: Value,
}

/// Diff two record payloads into the field changes between them (the field
/// history). Fields only in `after` are creations (before Null), fields only
/// in `before` are removals (after Null); equal values are not reported.
pub fn field_history(before: &Value, after: &Value) -> Vec<FieldChange> {
    let (Some(b), Some(a)) = (before.as_object(), after.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, av) in a {
        let bv = b.get(k).unwrap_or(&Value::Null);
        if bv != av {
            out.push(FieldChange {
                field: k.clone(),
                before: bv.clone(),
                after: av.clone(),
            });
        }
    }
    for (k, bv) in b {
        if !a.contains_key(k) && !bv.is_null() {
            out.push(FieldChange {
                field: k.clone(),
                before: bv.clone(),
                after: Value::Null,
            });
        }
    }
    out.sort_by(|x, y| x.field.cmp(&y.field));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bl4774_setup_change_classifies_metadata_and_refuses_business_data() {
        assert!(is_setup_change("update", "Profile"));
        assert!(is_setup_change("created", "custom_field"));
        assert!(is_setup_change("grant", "Permission_Set"));
        assert!(
            !is_setup_change("update", "invoice"),
            "a business-data write is not a setup change"
        );
        assert!(
            !is_setup_change("export", "user"),
            "a read is not a setup change"
        );
    }

    #[test]
    fn bl4774_field_history_lists_only_changed_fields_with_old_and_new() {
        let before = json!({"name": "Acme", "stage": "New", "risk": "low", "gone": 1});
        let after = json!({"name": "Acme", "stage": "Won", "risk": "high", "added": true});
        let h = field_history(&before, &after);
        let fields: Vec<&str> = h.iter().map(|c| c.field.as_str()).collect();
        assert_eq!(fields, vec!["added", "gone", "risk", "stage"]);
        let stage = h.iter().find(|c| c.field == "stage").unwrap();
        assert_eq!(stage.before, json!("New"));
        assert_eq!(stage.after, json!("Won"));
        let gone = h.iter().find(|c| c.field == "gone").unwrap();
        assert_eq!(
            gone.after,
            Value::Null,
            "a removed field records Null after"
        );
        assert!(
            field_history(&json!(null), &after).is_empty(),
            "non-object payloads diff to nothing"
        );
    }
}
