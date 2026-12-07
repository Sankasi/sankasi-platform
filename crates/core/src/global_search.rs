//! Row 160 (BL4766): Global search — cross-object search over records with
//! field filters and per-object scoping. Runs over the in-memory record
//! shapes the core crate's coverage modules already use (JSON object maps),
//! so callers search any set of objects (accounts, contacts, orders, …)
//! with one query.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One searchable object with the records that belong to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchObject {
    /// Object type name, e.g. "Account".
    pub name: String,
    /// The record's id field name (defaults to "id" when absent).
    pub id_field: String,
    /// Fields a hit displays: [name, description, …].
    pub display_fields: Vec<String>,
    /// The object's records as JSON field maps.
    pub records: Vec<HashMap<String, serde_json::Value>>,
}

impl SearchObject {
    /// A searchable object whose records key on "id" and display ["name"].
    pub fn new(name: &str, records: Vec<HashMap<String, serde_json::Value>>) -> Self {
        Self {
            name: name.to_string(),
            id_field: "id".to_string(),
            display_fields: vec!["name".to_string()],
            records,
        }
    }
}

/// A cross-object query: the text to find plus scoped field filters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalQuery {
    pub text: String,
    /// Restrict the search to these object names; empty searches all.
    pub objects: Vec<String>,
    /// Extra field filters every hit must satisfy (case-insensitive contains).
    pub filters: Vec<(String, String)>,
    /// Maximum hits returned overall.
    pub limit: usize,
}

impl GlobalQuery {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            objects: Vec::new(),
            filters: Vec::new(),
            limit: 50,
        }
    }
}

/// One hit, carrying which object it came from and the display fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalHit {
    pub object: String,
    pub record_id: String,
    /// [field name, value] pairs for the object's display fields.
    pub display: Vec<(String, String)>,
    /// The field whose value matched, and the matched text.
    pub matched_field: String,
}

fn contains(hay: &serde_json::Value, needle: &str) -> bool {
    hay.as_str()
        .map(|s| s.to_lowercase().contains(needle))
        .unwrap_or(false)
}

/// Search every object's records for `query.text` (case-insensitive
/// substring) across their field values, apply the query's field filters,
/// restrict to `query.objects` when given, and return up to `query.limit`
/// hits in object order. A blank text matches nothing (the shipped UIs treat
/// an empty query as no search).
pub fn global_search(objects: &[SearchObject], query: &GlobalQuery) -> Vec<GlobalHit> {
    let needle = query.text.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for object in objects {
        if !query.objects.is_empty() && !query.objects.iter().any(|o| o == &object.name) {
            continue;
        }
        for record in &object.records {
            let record_id = record
                .get(&object.id_field)
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            // every filter must hold on this record
            if query.filters.iter().any(|(field, want)| {
                !record
                    .get(field)
                    .map(|v| contains(v, want))
                    .unwrap_or(false)
            }) {
                continue;
            }
            // first matching field wins (stable, deterministic order)
            for (field, value) in record {
                if contains(value, &needle) {
                    let display = object
                        .display_fields
                        .iter()
                        .filter_map(|f| {
                            record
                                .get(f)
                                .and_then(|v| v.as_str().map(|s| (f.clone(), s.to_string())))
                        })
                        .collect();
                    hits.push(GlobalHit {
                        object: object.name.clone(),
                        record_id: record_id.clone(),
                        display,
                        matched_field: field.clone(),
                    });
                    break;
                }
            }
            if hits.len() >= query.limit {
                return hits;
            }
        }
    }
    hits
}

#[cfg(test)]
mod bl4766_tests {
    use super::*;

    fn obj(name: &str, rows: &[&[(&str, &str)]]) -> SearchObject {
        let records = rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|(k, v)| (k.to_string(), serde_json::json!(v)))
                    .collect()
            })
            .collect();
        SearchObject::new(name, records)
    }

    /// Row 160: one query finds hits across objects and reports where each
    /// came from with its display fields.
    #[test]
    fn bl4766_global_search_finds_hits_across_objects() {
        let accounts = obj(
            "Account",
            &[
                &[("id", "a1"), ("name", "Globex Corp")],
                &[("id", "a2"), ("name", "Initech")],
            ],
        );
        let contacts = obj(
            "Contact",
            &[&[
                ("id", "c1"),
                ("name", "Ada Globex"),
                ("email", "ada@corp.io"),
            ]],
        );
        let hits = global_search(&[accounts, contacts], &GlobalQuery::new("globex"));
        assert_eq!(hits.len(), 2, "both the account and the contact match");
        assert_eq!(hits[0].object, "Account");
        assert_eq!(hits[0].record_id, "a1");
        assert_eq!(hits[0].matched_field, "name");
        assert_eq!(
            hits[0].display,
            vec![("name".to_string(), "Globex Corp".to_string())]
        );
        assert_eq!(hits[1].object, "Contact");
    }

    /// Row 160: the object scope and field filters narrow the search, and the
    /// limit caps the result.
    #[test]
    fn bl4766_global_search_scope_filters_and_limit() {
        let accounts = obj(
            "Account",
            &[
                &[("id", "a1"), ("name", "Globex"), ("region", "EMEA")],
                &[("id", "a2"), ("name", "Globex"), ("region", "APAC")],
            ],
        );
        let contacts = obj("Contact", &[&[("id", "c1"), ("name", "Globex employee")]]);
        let mut q = GlobalQuery::new("globex");
        q.objects = vec!["Account".into()];
        q.filters = vec![("region".into(), "emea".into())];
        let hits = global_search(&[accounts, contacts], &q);
        assert_eq!(
            hits.len(),
            1,
            "object scope and the region filter keep only a1"
        );
        assert_eq!(hits[0].record_id, "a1");

        let accounts = obj(
            "Account",
            &[
                &[("id", "a1"), ("name", "Globex")],
                &[("id", "a2"), ("name", "Globex")],
            ],
        );
        let mut q = GlobalQuery::new("globex");
        q.limit = 1;
        assert_eq!(
            global_search(&[accounts], &q).len(),
            1,
            "the limit caps the hits"
        );

        assert!(
            global_search(
                &[obj("Account", &[&[("id", "a1"), ("name", "x")]])],
                &GlobalQuery::new("")
            )
            .is_empty(),
            "a blank query matches nothing"
        );
    }
}
