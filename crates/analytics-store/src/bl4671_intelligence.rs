// ---------------------------------------------------------------------------
// BL4671: Row #110 — Natural language query (ask data)
// CRM Analytics "ask data" equivalent: parse a question into measures,
// dimensions, filters and time ranges over a dataset's fields, and rank
// candidate fields by name/token match so a client can build the query.
// ---------------------------------------------------------------------------

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from NL query operations.
#[derive(Debug, thiserror::Error)]
pub enum NlqError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A field of the dataset the question is asked against.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DatasetField {
    pub name: String,
    /// measure fields can be aggregated; dimension fields group/filter.
    pub is_measure: bool,
}

/// The parsed query built from a question.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ParsedQuestion {
    pub dataset_id: Uuid,
    /// Aggregated measure fields, in question order.
    pub measures: Vec<String>,
    /// Group-by dimensions.
    pub dimensions: Vec<String>,
    /// Filters as (field, op, value) triples.
    pub filters: Vec<(String, FilterOp, String)>,
    /// A detected time grain, when the question asks for one.
    pub time_grain: Option<TimeGrain>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Equals,
    GreaterThan,
    LessThan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeGrain {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl TimeGrain {
    fn parse(word: &str) -> Option<Self> {
        match word.trim_end_matches('s') {
            "day" | "daily" => Some(Self::Day),
            "week" | "weekly" => Some(Self::Week),
            "month" | "monthly" => Some(Self::Month),
            "quarter" | "quarterly" => Some(Self::Quarter),
            "year" | "yearly" | "annual" | "annually" => Some(Self::Year),
            _ => None,
        }
    }
}

/// BL4671 row 110: parse a natural-language question into a structured query.
pub fn parse_question(
    dataset_id: Uuid,
    question: &str,
    fields: &[DatasetField],
) -> Result<ParsedQuestion, NlqError> {
    if question.trim().is_empty() {
        return Err(NlqError::Validation("the question is empty".into()));
    }
    if fields.is_empty() {
        return Err(NlqError::Validation("the dataset has no fields".into()));
    }
    let q = question.to_lowercase();

    // Measures: every measure field the question names.
    let measures: Vec<String> = fields
        .iter()
        .filter(|f| f.is_measure && q.contains(&f.name.to_lowercase()))
        .map(|f| f.name.clone())
        .collect();
    if measures.is_empty() {
        return Err(NlqError::Validation(
            "no measure field is named in the question".into(),
        ));
    }

    // Dimensions: named non-measure fields that are not the compared field of a filter.
    let mut dimensions = Vec::new();
    let mut filters = Vec::new();
    for f in fields.iter().filter(|f| !f.is_measure) {
        let lower = f.name.to_lowercase();
        let pos = match q.find(&lower) {
            Some(p) => p,
            None => continue,
        };
        let after = &question[pos + lower.len()..];
        let after = after.trim_start();
        // "field > 100" / "field = x" / "field equals x" style filters
        if let Some(rest) = after
            .strip_prefix('>')
            .or_else(|| after.strip_prefix("greater than"))
        {
            let value = rest.split_whitespace().next().unwrap_or("");
            if !value.is_empty() {
                filters.push((
                    f.name.clone(),
                    FilterOp::GreaterThan,
                    value.trim_matches(|c| c == ',' || c == '?').to_string(),
                ));
                continue;
            }
        }
        if let Some(rest) = after
            .strip_prefix('<')
            .or_else(|| after.strip_prefix("less than"))
        {
            let value = rest.split_whitespace().next().unwrap_or("");
            if !value.is_empty() {
                filters.push((
                    f.name.clone(),
                    FilterOp::LessThan,
                    value.trim_matches(|c| c == ',' || c == '?').to_string(),
                ));
                continue;
            }
        }
        if let Some(rest) = after
            .strip_prefix("=")
            .or_else(|| after.strip_prefix("equals"))
        {
            let value = rest.split_whitespace().next().unwrap_or("");
            if !value.is_empty() {
                filters.push((
                    f.name.clone(),
                    FilterOp::Equals,
                    value.trim_matches(|c| c == ',' || c == '?').to_string(),
                ));
                continue;
            }
        }
        dimensions.push(f.name.clone());
    }

    let time_grain = q.split_whitespace().find_map(TimeGrain::parse).or_else(|| {
        // "per month" style
        q.split(" per ")
            .nth(1)
            .and_then(|w| w.split_whitespace().next())
            .and_then(TimeGrain::parse)
    });

    Ok(ParsedQuestion {
        dataset_id,
        measures,
        dimensions,
        filters,
        time_grain,
    })
}

/// BL4671 row 110: rank dataset fields by how well they match the question's
/// tokens (used to suggest the chart axes when the question is ambiguous).
pub fn rank_fields(question: &str, fields: &[DatasetField]) -> Vec<(String, u32)> {
    let q = question.to_lowercase();
    let mut scored: Vec<(String, u32)> = fields
        .iter()
        .map(|f| {
            let lower = f.name.to_lowercase();
            let words = lower.split(['_', '-', ' ']);
            let mut score = 0;
            if q.contains(&lower) {
                score += 10;
            }
            for w in words {
                if w.len() >= 3 && q.contains(w) {
                    score += 3;
                }
            }
            if f.is_measure {
                score += 1;
            }
            (f.name.clone(), score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> Vec<DatasetField> {
        vec![
            DatasetField {
                name: "revenue".into(),
                is_measure: true,
            },
            DatasetField {
                name: "units".into(),
                is_measure: true,
            },
            DatasetField {
                name: "region".into(),
                is_measure: false,
            },
            DatasetField {
                name: "product".into(),
                is_measure: false,
            },
            DatasetField {
                name: "amount".into(),
                is_measure: false,
            },
        ]
    }

    /// BL4671 row 110: a question parses into measures, dimensions, filters and grain.
    #[test]
    fn bl4671_nlq_parses_question() {
        let ds = Uuid::new_v4();
        let p = parse_question(
            ds,
            "total revenue by region and product for amount > 100 monthly",
            &fields(),
        )
        .unwrap();
        assert_eq!(p.measures, vec!["revenue"]);
        assert_eq!(p.dimensions, vec!["region", "product"]);
        assert_eq!(
            p.filters,
            vec![("amount".into(), FilterOp::GreaterThan, "100".into())]
        );
        assert_eq!(p.time_grain, Some(TimeGrain::Month));
        // errors: empty question, no fields, no measure named
        assert!(parse_question(ds, "  ", &fields()).is_err());
        assert!(parse_question(ds, "revenue", &[]).is_err());
        let err = parse_question(ds, "how is the weather by region", &fields()).unwrap_err();
        assert!(matches!(err, NlqError::Validation(m) if m.contains("measure")));
        // equals filter: dimension consumed into the filter, not group-by
        let p = parse_question(ds, "units by product where region equals EMEA", &fields()).unwrap();
        assert_eq!(p.measures, vec!["units"]);
        assert_eq!(
            p.filters,
            vec![("region".into(), FilterOp::Equals, "EMEA".into())]
        );
        assert_eq!(p.dimensions, vec!["product"]);
    }

    /// BL4671 row 110: field ranking surfaces the best-matching fields first.
    #[test]
    fn bl4671_nlq_ranks_fields() {
        let ranked = rank_fields("revenue by region", &fields());
        assert_eq!(ranked[0].0, "revenue");
        assert!(ranked[0].1 >= 10);
        assert_eq!(ranked[1].0, "region");
        // every field gets a score, sorted descending
        assert_eq!(ranked.len(), fields().len());
        assert!(ranked.windows(2).all(|w| w[0].1 >= w[1].1));
    }
}
