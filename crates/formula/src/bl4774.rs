//! BL4774 — COVERAGE rows 115 and 116: roll-up summary fields and
//! validation rules.
//!
//! A roll-up summary field aggregates child records over a lookup relation
//! (COUNT, SUM, MIN, MAX) with an optional filter, and a validation rule
//! checks a record payload against an error condition before a save is
//! accepted.

use crate::Value;
use serde_json::Value as Json;

/// The aggregate a roll-up summary computes over the child records (row 115).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollupOp {
    Count,
    Sum,
    Min,
    Max,
}

fn num(v: &Json) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

/// A roll-up summary field definition (row 115): aggregate the child field
/// over the child records that pass the optional filter.
#[derive(Debug, Clone)]
pub struct RollupField {
    pub op: RollupOp,
    /// Child field aggregated; ignored for Count.
    pub child_field: String,
    /// Optional child filter: only children whose `filter_field` equals
    /// `filter_value` are included.
    pub filter_field: Option<String>,
    pub filter_value: Option<Json>,
}

fn passes(c: &Json, r: &RollupField) -> bool {
    match (&r.filter_field, &r.filter_value) {
        (Some(f), Some(v)) => c.get(f).map(|x| x == v).unwrap_or(false),
        _ => true,
    }
}

/// Compute the roll-up over `children` (a list of child record payloads).
/// Count returns the number of matching children; Sum the arithmetic sum of
/// the child field (numeric strings parse); Min/Max the smallest/largest;
/// over an empty match Count is 0 and the others Null.
pub fn rollup(r: &RollupField, children: &[Json]) -> Value {
    let matched: Vec<&Json> = children.iter().filter(|c| passes(c, r)).collect();
    match r.op {
        RollupOp::Count => Value::Int(matched.len() as i64),
        RollupOp::Sum => {
            let sum: f64 = matched
                .iter()
                .filter_map(|c| c.get(&r.child_field).and_then(num))
                .sum();
            Value::Float(sum)
        }
        RollupOp::Min | RollupOp::Max => {
            let mut best: Option<f64> = None;
            for c in &matched {
                if let Some(v) = c.get(&r.child_field).and_then(num) {
                    best = Some(match best {
                        None => v,
                        Some(b) => {
                            if (r.op == RollupOp::Min && v < b) || (r.op == RollupOp::Max && v > b)
                            {
                                v
                            } else {
                                b
                            }
                        }
                    });
                }
            }
            best.map(Value::Float).unwrap_or(Value::Null)
        }
    }
}

/// A validation rule (row 116): an error condition over record fields plus
/// the message shown when the condition is true.
#[derive(Debug, Clone)]
pub struct ValidationRule {
    pub name: String,
    /// Fields the error condition reads, as dotted paths.
    pub error_condition_fields: Vec<String>,
    /// The message shown when the error condition holds (the save is refused).
    pub error_message: String,
}

impl ValidationRule {
    /// Validate a record payload: `cond` receives the record as a JSON object
    /// and returns whether the error condition holds. Returns Err(message)
    /// when it does (the record is invalid), Ok otherwise.
    pub fn check(&self, record: &Json, cond: &dyn Fn(&Json) -> bool) -> Result<(), String> {
        if cond(record) {
            Err(self.error_message.clone())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// BL4774 row 115: count and sum roll-ups over filtered child records.
    #[test]
    fn bl4774_rollup_counts_and_sums_filtered_child_records() {
        let children = vec![
            json!({"amount": 100, "stage": "won"}),
            json!({"amount": 250, "stage": "won"}),
            json!({"amount": 999, "stage": "open"}),
        ];
        let won = RollupField {
            op: RollupOp::Sum,
            child_field: "amount".into(),
            filter_field: Some("stage".into()),
            filter_value: Some(json!("won")),
        };
        assert_eq!(
            rollup(&won, &children),
            Value::Float(350.0),
            "only won amounts are summed"
        );
        let n = RollupField {
            op: RollupOp::Count,
            child_field: String::new(),
            filter_field: Some("stage".into()),
            filter_value: Some(json!("won")),
        };
        assert_eq!(rollup(&n, &children), Value::Int(2));
    }

    /// BL4774 row 115: min/max over children; empty matches give Null (min/max) or 0 (count).
    #[test]
    fn bl4774_rollup_min_max_and_empty_matches() {
        let children = vec![json!({"amt": 30}), json!({"amt": 5}), json!({"amt": 400})];
        let mx = RollupField {
            op: RollupOp::Max,
            child_field: "amt".into(),
            filter_field: None,
            filter_value: None,
        };
        let mn = RollupField {
            op: RollupOp::Min,
            child_field: "amt".into(),
            filter_field: None,
            filter_value: None,
        };
        assert_eq!(rollup(&mx, &children), Value::Float(400.0));
        assert_eq!(rollup(&mn, &children), Value::Float(5.0));
        let none: Vec<Json> = vec![];
        assert_eq!(rollup(&mx, &none), Value::Null);
        let cnt = RollupField {
            op: RollupOp::Count,
            child_field: String::new(),
            filter_field: None,
            filter_value: None,
        };
        assert_eq!(rollup(&cnt, &none), Value::Int(0));
    }

    /// BL4774 row 116: a validation rule refuses the save with its message
    /// when the error condition holds, and passes otherwise.
    #[test]
    fn bl4774_validation_rule_blocks_the_save_when_the_error_condition_holds() {
        let rule = ValidationRule {
            name: "close_date_required".into(),
            error_condition_fields: vec!["close_date".into(), "stage".into()],
            error_message: "A closed opportunity must have a close date".into(),
        };
        let bad = json!({"stage": "won", "close_date": null});
        let good = json!({"stage": "won", "close_date": "2026-12-31"});
        let cond = |r: &Json| {
            r.get("stage") == Some(&json!("won"))
                && r.get("close_date").map(|v| v.is_null()).unwrap_or(true)
        };
        assert_eq!(rule.check(&bad, &cond), Err(rule.error_message.clone()));
        assert!(rule.check(&good, &cond).is_ok());
    }
}
