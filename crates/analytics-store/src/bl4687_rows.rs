//! BL4687: COVERAGE M6 SAP rows completed in the analytics-store crate.
//!
//! - Row 324: Planning and budgeting (SAC plan) - budget models with plan
//!   versions, allocation across periods and variance against actuals.
//! - Row 325: Data federation (live connections) - a federated query plan
//!   that routes predicates and projections between live external
//!   connectors (row 111's DataConnector) and the local materialised store.

use crate::{ConnectorKind, DataConnector, DatasetPlan};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Row 324: Planning and budgeting
// ---------------------------------------------------------------------------

/// Errors from planning and federation (rows 324-325).
#[derive(Debug, thiserror::Error)]
pub enum Bl4687Error {
    #[error("validation: {0}")]
    Validation(String),
}

type BlResult<T> = std::result::Result<T, Bl4687Error>;

fn verr<T>(msg: &str) -> BlResult<T> {
    Err(Bl4687Error::Validation(msg.to_string()))
}

/// How a plan version relates to its base (row 324).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanVersionKind {
    /// The working plan of record.
    Operating,
    /// A what-if copy that never feeds actuals.
    Scenario,
    /// An approved snapshot, immutable.
    Approved,
}

/// One budget line: an account (or measure) planned across the fiscal year,
/// spread over periods (row 324).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetLine {
    pub account: String,
    /// Fiscal-year total to allocate.
    pub annual_amount: f64,
    /// Optional explicit per-month amounts; when shorter than 12 the rest is
    /// spread evenly over the remaining months.
    pub monthly_override: Vec<f64>,
}

/// A plan version holding budget lines (row 324).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanVersion {
    pub tenant_id: uuid::Uuid,
    pub name: String,
    pub kind: PlanVersionKind,
    pub fiscal_year: u32,
    pub currency: String,
    pub lines: Vec<BudgetLine>,
}

impl PlanVersion {
    /// Validate a plan version (row 324): non-empty name, unique accounts,
    /// non-negative amounts and at most 12 monthly overrides.
    pub fn validate(&self) -> BlResult<()> {
        if self.name.trim().is_empty() {
            return verr("plan name is required");
        }
        if self.currency.trim().is_empty() {
            return verr("currency is required");
        }
        if self.lines.is_empty() {
            return verr("a plan needs at least one budget line");
        }
        let mut seen = std::collections::HashSet::new();
        for l in &self.lines {
            if l.account.trim().is_empty() {
                return verr("budget line account is required");
            }
            if !seen.insert(l.account.as_str()) {
                return verr(&format!("duplicate budget line for account {}", l.account));
            }
            if l.annual_amount < 0.0 {
                return verr(&format!(
                    "account {}: annual amount must not be negative",
                    l.account
                ));
            }
            if l.monthly_override.len() > 12 {
                return verr(&format!(
                    "account {}: at most 12 monthly overrides",
                    l.account
                ));
            }
            if l.monthly_override.iter().any(|m| *m < 0.0) {
                return verr(&format!(
                    "account {}: monthly amounts must not be negative",
                    l.account
                ));
            }
        }
        Ok(())
    }

    /// Spread one budget line over the 12 months: overrides first, the
    /// remainder even across the remaining months (row 324).
    pub fn spread_line(line: &BudgetLine) -> [f64; 12] {
        let mut months = [0.0f64; 12];
        let mut assigned = 0.0;
        for (i, m) in line.monthly_override.iter().enumerate().take(12) {
            months[i] = *m;
            assigned += m;
        }
        let rest = line.annual_amount - assigned;
        let open = 12usize.saturating_sub(line.monthly_override.len().min(12));
        if open > 0 && rest > 0.0 {
            let each = rest / open as f64;
            for m in months.iter_mut().skip(line.monthly_override.len().min(12)) {
                *m = each;
            }
        }
        months
    }

    /// Variance of actuals against the plan per account: plan minus actual
    /// (positive = under budget) for the months with actual postings
    /// (row 324). `actuals` maps account -> month (1..=12) -> amount.
    pub fn variance(
        &self,
        actuals: &HashMap<String, HashMap<u32, f64>>,
    ) -> Vec<(String, f64, f64, f64)> {
        self.lines
            .iter()
            .map(|l| {
                let plan: f64 = Self::spread_line(l).iter().sum();
                let actual = actuals
                    .get(&l.account)
                    .map(|m| m.values().sum::<f64>())
                    .unwrap_or(0.0);
                (l.account.clone(), plan, actual, plan - actual)
            })
            .collect()
    }

    /// Copy the version into a scenario with a growth factor applied to
    /// every annual amount (row 324, the SAC what-if path).
    pub fn derive_scenario(&self, name: &str, growth: f64) -> BlResult<PlanVersion> {
        if self.kind == PlanVersionKind::Scenario {
            return verr("cannot derive a scenario from a scenario");
        }
        let mut out = self.clone();
        out.name = name.to_string();
        out.kind = PlanVersionKind::Scenario;
        for l in &mut out.lines {
            l.annual_amount *= growth;
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Row 325: Data federation (live connections)
// ---------------------------------------------------------------------------

/// Where a federated fragment executes (row 325).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FederationSite {
    /// Executed live at the external connector, no materialisation.
    LiveRemote,
    /// Executed against the tenant's local materialised store table.
    LocalStore,
}

/// One fragment of a federated query (row 325).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FederatedFragment {
    /// The connector used when the site is `live_remote`.
    pub connector: String,
    pub site: FederationSite,
    /// Columns the fragment projects (pushed down when live).
    pub projection: Vec<String>,
    /// Predicates pushed into the fragment, e.g. "status = 'open'".
    pub predicates: Vec<String>,
}

/// A federated query plan over one or more sources (row 325).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FederatedQueryPlan {
    pub fragments: Vec<FederatedFragment>,
    /// Columns the federation returns, in order.
    pub output_columns: Vec<String>,
}

/// Plan a federated query: every live connector is routed to
/// `live_remote` with its projection and predicates pushed down; missing
/// connectors are rejected rather than silently materialised (row 325).
/// `connectors` are the tenant's registered live sources; `store` is the
/// local materialised dataset, used for the fragment named "store".
pub fn plan_federated_query(
    requested: &[(&str, Vec<String>, Vec<String>)], // (source, projection, predicates)
    connectors: &[DataConnector],
    store: Option<&DatasetPlan>,
) -> BlResult<FederatedQueryPlan> {
    if requested.is_empty() {
        return verr("a federated query needs at least one source");
    }
    let mut fragments = Vec::with_capacity(requested.len());
    let mut outputs: Vec<String> = Vec::new();
    for (source, projection, predicates) in requested {
        if projection.is_empty() {
            return verr(&format!("source {source}: projection must not be empty"));
        }
        if *source == "store" {
            let plan = store.ok_or_else(|| {
                Bl4687Error::Validation("no local store dataset was provided".into())
            })?;
            for p in projection {
                if !plan
                    .column_ddls
                    .iter()
                    .any(|d| d.starts_with(&format!("{p} ")))
                {
                    return verr(&format!("source store: column '{p}' is not materialised"));
                }
            }
            fragments.push(FederatedFragment {
                connector: plan.store_table.clone(),
                site: FederationSite::LocalStore,
                projection: projection.clone(),
                predicates: predicates.clone(),
            });
        } else {
            let conn = connectors
                .iter()
                .find(|c| c.name == *source)
                .ok_or_else(|| {
                    Bl4687Error::Validation(format!("source {source}: no such connector"))
                })?;
            if conn.kind == ConnectorKind::Csv {
                return verr(&format!(
                    "source {source}: csv connectors are file loads, not live federation"
                ));
            }
            fragments.push(FederatedFragment {
                connector: conn.name.clone(),
                site: FederationSite::LiveRemote,
                projection: projection.clone(),
                predicates: predicates.clone(),
            });
        }
        for p in projection {
            if !outputs.contains(p) {
                outputs.push(p.clone());
            }
        }
    }
    Ok(FederatedQueryPlan {
        fragments,
        output_columns: outputs,
    })
}

/// Render the plan as a UNION-ALL SQL sketch: live fragments keep their
/// pushed-down predicates, the store fragment reads its physical table
/// (row 325).
pub fn render_federation_sql(plan: &FederatedQueryPlan) -> String {
    plan.fragments
        .iter()
        .map(|f| {
            let cols = f.projection.join(", ");
            let where_clause = if f.predicates.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", f.predicates.join(" AND "))
            };
            match f.site {
                FederationSite::LiveRemote => {
                    format!("(SELECT {cols} FROM {}{})", f.connector, where_clause)
                }
                FederationSite::LocalStore => {
                    format!("(SELECT {cols} FROM {}{})", f.connector, where_clause)
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\nUNION ALL\n")
        + "\n"
}

/// Earliest period a federated live snapshot is valid from: live sources
/// are queried at `as_of`; the planner records it so incremental refreshes
/// (row 325 + BL4680 row 107) can diff.
pub fn federation_watermark(as_of: NaiveDate) -> NaiveDate {
    as_of
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConnectorKind, DatasetSpec, RefreshMode};

    fn connector(name: &str, kind: ConnectorKind) -> DataConnector {
        DataConnector {
            tenant_id: uuid::Uuid::new_v4(),
            name: name.into(),
            kind,
            connection_params: serde_json::json!({"host": "h", "database": "d"}),
            credential_ref: None,
        }
    }

    // Row 324: spread, variance and scenario derivation on a real plan.
    #[test]
    fn bl4687_plan_spread_variance_and_scenario() {
        let mut plan = PlanVersion {
            tenant_id: uuid::Uuid::new_v4(),
            name: "FY27 operating".into(),
            kind: PlanVersionKind::Operating,
            fiscal_year: 2027,
            currency: "USD".into(),
            lines: vec![BudgetLine {
                account: "travel".into(),
                annual_amount: 120_000.0,
                monthly_override: vec![20_000.0],
            }],
        };
        plan.validate().expect("valid plan");
        let spread = PlanVersion::spread_line(&plan.lines[0]);
        assert_eq!(spread[0], 20_000.0);
        assert!(
            (spread[1] - (120_000.0 - 20_000.0) / 11.0).abs() < 1e-9,
            "rest spread over 11 months"
        );
        let total: f64 = spread.iter().sum();
        assert!((total - 120_000.0).abs() < 1e-6);

        let mut jan = HashMap::new();
        jan.insert(1u32, 15_000.0);
        let mut actuals = HashMap::new();
        actuals.insert("travel".to_string(), jan);
        let v = plan.variance(&actuals);
        assert_eq!(v.len(), 1);
        assert!((v[0].2 - 15_000.0).abs() < 1e-9);
        assert!(v[0].3 > 0.0, "under budget");

        let scen = plan.derive_scenario("FY27 +10%", 1.1).expect("scenario");
        assert_eq!(scen.kind, PlanVersionKind::Scenario);
        assert!((scen.lines[0].annual_amount - 132_000.0).abs() < 1e-6);
        assert!(!plan.derive_scenario("x", 1.0).is_err());
        let mut bad = plan.clone();
        bad.kind = PlanVersionKind::Scenario;
        assert!(
            bad.derive_scenario("y", 1.0).is_err(),
            "scenario of scenario"
        );

        plan.lines.push(BudgetLine {
            account: "travel".into(),
            annual_amount: 1.0,
            monthly_override: Vec::new(),
        });
        assert!(plan.validate().is_err(), "duplicate account");
    }

    // Row 325: live sources push down, csv is rejected, store columns checked.
    #[test]
    fn bl4687_federation_plan_routes_and_pushes_down() {
        let spec = DatasetSpec {
            tenant_id: uuid::Uuid::new_v4(),
            name: "orders".into(),
            source_query: "select * from orders".into(),
            refresh_mode: RefreshMode::Full,
            incremental_filter: None,
            columns: vec![crate::CreateSemanticColumnInput {
                physical_name: "order_id".into(),
                semantic_name: "Order".into(),
                data_type: crate::DataType::Text,
                column_type: crate::ColumnType::Dimension,
                aggregate_fn: None,
                description: None,
            }],
        };
        let store = crate::prepare_dataset(&spec).expect("plan");
        let connectors = vec![connector("crm_live", ConnectorKind::Postgres)];

        let plan = plan_federated_query(
            &[
                (
                    "crm_live",
                    vec!["deal_id".into(), "amount".into()],
                    vec!["status = 'won'".into()],
                ),
                ("store", vec!["order_id".into()], vec![]),
            ],
            &connectors,
            Some(&store),
        )
        .expect("federated plan");
        assert_eq!(plan.fragments.len(), 2);
        assert_eq!(plan.fragments[0].site, FederationSite::LiveRemote);
        assert_eq!(plan.fragments[0].predicates, vec!["status = 'won'"]);
        assert_eq!(plan.fragments[1].site, FederationSite::LocalStore);
        assert_eq!(plan.output_columns, vec!["deal_id", "amount", "order_id"]);

        let sql = render_federation_sql(&plan);
        assert!(sql.contains("UNION ALL"));
        assert!(sql.contains("WHERE status = 'won'"));
        assert!(sql.contains(&store.store_table));

        // failures: unknown source, csv source, unmaterialised column, empty projection
        assert!(plan_federated_query(
            &[("nope", vec!["a".into()], vec![])],
            &connectors,
            Some(&store)
        )
        .is_err());
        let csv = vec![connector("files", ConnectorKind::Csv)];
        assert!(
            plan_federated_query(&[("files", vec!["a".into()], vec![])], &csv, Some(&store))
                .is_err()
        );
        assert!(plan_federated_query(
            &[("store", vec!["ghost".into()], vec![])],
            &connectors,
            Some(&store)
        )
        .is_err());
        assert!(
            plan_federated_query(&[("store", vec![], vec![])], &connectors, Some(&store)).is_err()
        );
    }
}
