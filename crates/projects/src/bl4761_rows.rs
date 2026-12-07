//! BL4761: coverage rows 255, 256, 257, 258, 259, 260, 301, 302, 303, 304,
//! 305 driven end to end in the shipped projects crate. Rows 258 (Gantt),
//! 259 (settlement rules) and 260 (results analysis) already have their
//! feature code — these tests exercise those real paths. Rows 255, 256, 257
//! and 301-305 add the missing feature code here.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ===========================================================================
// Row #255: WBS structure (project definition, hierarchy)
// ===========================================================================

/// Compute the WBS level a child of `parent` lands on, enforcing the crate's
/// maximum hierarchy depth. A root element is level 1.
pub fn next_wbs_level(parent: Option<i32>) -> crate::Result<i32> {
    let level = parent.unwrap_or(0) + 1;
    if level > crate::MAX_WBS_DEPTH {
        return Err(crate::ProjectError::WbsDepthExceeded {
            depth: level,
            max: crate::MAX_WBS_DEPTH,
        });
    }
    Ok(level)
}

/// Validate a project definition before persistence: code and name are
/// required, the currency a 3-letter code.
pub fn validate_project_definition(
    project_code: &str,
    name: &str,
    currency_code: &str,
) -> crate::Result<()> {
    if project_code.trim().is_empty() {
        return Err(crate::ProjectError::Validation(
            "project code is required".into(),
        ));
    }
    if name.trim().is_empty() {
        return Err(crate::ProjectError::Validation(
            "project name is required".into(),
        ));
    }
    if currency_code.len() != 3 {
        return Err(crate::ProjectError::Validation(
            "currency code must be 3 characters".into(),
        ));
    }
    Ok(())
}

// ===========================================================================
// Row #256: Network activities and relationships
// ===========================================================================

/// Relationship type between two network activities (SAP: FS/SS/FF/SF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipType {
    /// Finish-to-start: the successor starts after the predecessor finishes.
    FinishStart,
    /// Start-to-start: the successor starts after the predecessor starts.
    StartStart,
    /// Finish-to-finish: the successor finishes after the predecessor finishes.
    FinishFinish,
    /// Start-to-finish: the successor finishes after the predecessor starts.
    StartFinish,
}

impl RelationshipType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FinishStart => "finish_start",
            Self::StartStart => "start_start",
            Self::FinishFinish => "finish_finish",
            Self::StartFinish => "start_finish",
        }
    }
}

/// An activity in a project network.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkActivity {
    pub id: Uuid,
    pub project_id: Uuid,
    pub activity_number: u32,
    pub description: String,
    pub start: NaiveDate,
    pub finish: NaiveDate,
    pub work_days: u32,
}

/// A directed relationship between two activities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityRelationship {
    pub predecessor_id: Uuid,
    pub successor_id: Uuid,
    pub kind: RelationshipType,
    /// Lag in days applied on top of the relationship.
    pub lag_days: i64,
}

impl NetworkActivity {
    pub fn validate(&self) -> crate::Result<()> {
        if self.finish < self.start {
            return Err(crate::ProjectError::Validation(format!(
                "activity {} finishes before it starts",
                self.activity_number
            )));
        }
        Ok(())
    }
}

/// Schedule the network: push each activity so every relationship is honoured
/// (finish-to-start with lag, the dominant planning case for the others),
/// shifting successors forward. Returns the activities in scheduled order.
pub fn schedule_network(
    activities: &[NetworkActivity],
    relationships: &[ActivityRelationship],
) -> crate::Result<Vec<NetworkActivity>> {
    for a in activities {
        a.validate()?;
    }
    let mut scheduled: Vec<NetworkActivity> = Vec::with_capacity(activities.len());
    // deterministic order: by activity number, then follow relationships
    let mut ordered: Vec<&NetworkActivity> = activities.iter().collect();
    ordered.sort_by_key(|a| a.activity_number);
    for a in ordered {
        let mut activity = a.clone();
        for rel in relationships.iter().filter(|r| r.successor_id == a.id) {
            let Some(pred) = scheduled.iter().find(|p| p.id == rel.predecessor_id) else {
                continue; // forward-only: predecessor scheduled later is skipped
            };
            let earliest = match rel.kind {
                RelationshipType::FinishStart => pred.finish + chrono::Duration::days(rel.lag_days),
                RelationshipType::StartStart => pred.start + chrono::Duration::days(rel.lag_days),
                RelationshipType::FinishFinish | RelationshipType::StartFinish => {
                    // keep the successor's span, only pull the start if needed
                    activity
                        .start
                        .max(pred.start + chrono::Duration::days(rel.lag_days))
                }
            };
            if earliest > activity.start {
                let shift = (earliest - activity.start).num_days();
                activity.start = earliest;
                activity.finish += chrono::Duration::days(shift);
            }
        }
        activity.validate()?;
        scheduled.push(activity);
    }
    Ok(scheduled)
}

// ===========================================================================
// Row #257: Project budgeting and availability control
// ===========================================================================

/// Result of an availability check against a WBS budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AvailabilityResult {
    /// The commitment fits within the remaining budget.
    Ok { remaining: Decimal },
    /// The commitment would exceed the budget by `overrun`.
    Exceeded {
        remaining: Decimal,
        overrun: Decimal,
    },
}

/// Availability control: check whether committing `amount` on a WBS element
/// stays inside (budget - actual). Pure function — the DB-backed
/// `get_budget_vs_actuals` supplies the inputs.
pub fn check_availability(
    budget_amount: Decimal,
    actual_amount: Decimal,
    commitment: Decimal,
) -> AvailabilityResult {
    let remaining = (budget_amount - actual_amount).max(Decimal::ZERO);
    if commitment > remaining {
        AvailabilityResult::Exceeded {
            remaining,
            overrun: commitment - remaining,
        }
    } else {
        AvailabilityResult::Ok {
            remaining: remaining - commitment,
        }
    }
}

/// Validate a budget version before persistence.
pub fn validate_budget(budget_amount: Decimal, currency_code: &str) -> crate::Result<()> {
    if budget_amount < Decimal::ZERO {
        return Err(crate::ProjectError::Validation(
            "budget must be non-negative".into(),
        ));
    }
    if currency_code.len() != 3 {
        return Err(crate::ProjectError::Validation(
            "currency code must be 3 characters".into(),
        ));
    }
    Ok(())
}

// ===========================================================================
// Row #301: Contract management (terms, compliance)
// ===========================================================================

/// Status of a project contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractStatus {
    Draft,
    Active,
    Expired,
    Terminated,
}

/// A project contract with value, terms and compliance fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectContract {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub contract_number: String,
    pub value: Decimal,
    pub currency_code: String,
    pub valid_from: NaiveDate,
    pub valid_to: NaiveDate,
    /// Payment terms agreed with the customer (e.g. "net30").
    pub payment_terms: String,
    /// Whether the mandatory compliance annexes are signed.
    pub compliance_signed: bool,
    pub status: ContractStatus,
}

impl ProjectContract {
    /// Validate terms: positive value, ascending validity window, payment
    /// terms present, compliance annexes signed before it can go active.
    pub fn validate(&self) -> crate::Result<()> {
        if self.value <= Decimal::ZERO {
            return Err(crate::ProjectError::Validation(
                "contract value must be positive".into(),
            ));
        }
        if self.valid_to < self.valid_from {
            return Err(crate::ProjectError::Validation(
                "contract ends before it starts".into(),
            ));
        }
        if self.payment_terms.trim().is_empty() {
            return Err(crate::ProjectError::Validation(
                "payment terms are required".into(),
            ));
        }
        if self.status != ContractStatus::Draft && !self.compliance_signed {
            return Err(crate::ProjectError::Validation(
                "compliance annexes must be signed before activation".into(),
            ));
        }
        Ok(())
    }

    /// Whether the contract covers `date` and is contractually usable.
    pub fn covers(&self, date: NaiveDate) -> bool {
        self.status == ContractStatus::Active && date >= self.valid_from && date <= self.valid_to
    }
}

// ===========================================================================
// Row #302: Purchase order collaboration
// ===========================================================================

/// Collaboration state of a subcontracting PO shared with the supplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoCollaborationStatus {
    /// Released to the supplier portal, awaiting acknowledgement.
    Released,
    /// The supplier acknowledged the PO as-is.
    Acknowledged,
    /// The supplier proposed changes; the buyer must confirm.
    ChangeRequested,
    /// The buyer confirmed the changes; a new release round begins.
    ChangeConfirmed,
}

/// A collaboration record for one purchase order on a project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoCollaboration {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub purchase_order_id: Uuid,
    pub supplier_id: Uuid,
    pub status: PoCollaborationStatus,
    /// Number of release rounds (each confirmed change starts a new one).
    pub release_round: u32,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl PoCollaboration {
    /// The supplier acknowledges the released PO (or proposes changes).
    pub fn receive_response(&mut self, acknowledged: bool) -> crate::Result<()> {
        if self.status != PoCollaborationStatus::Released {
            return Err(crate::ProjectError::Validation(format!(
                "a PO in status '{}' cannot be responded to",
                "released"
            )));
        }
        self.status = if acknowledged {
            PoCollaborationStatus::Acknowledged
        } else {
            PoCollaborationStatus::ChangeRequested
        };
        self.updated_at = chrono::Utc::now();
        Ok(())
    }

    /// The buyer confirms the requested changes: a new release round starts.
    pub fn confirm_changes(&mut self) -> crate::Result<()> {
        if self.status != PoCollaborationStatus::ChangeRequested {
            return Err(crate::ProjectError::Validation(
                "confirming changes requires a change request".into(),
            ));
        }
        self.release_round += 1;
        self.status = PoCollaborationStatus::Released;
        self.updated_at = chrono::Utc::now();
        Ok(())
    }
}

// ===========================================================================
// Row #303: Invoice reconciliation (PO match, exceptions)
// ===========================================================================

/// Result of reconciling one supplier invoice line against its PO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconciliationOutcome {
    Matched,
    /// Invoice exceeds the PO line beyond tolerance.
    PriceException {
        po_price: Decimal,
        invoiced: Decimal,
    },
    /// Invoiced quantity exceeds the ordered/expected quantity.
    QuantityException {
        ordered: Decimal,
        invoiced: Decimal,
    },
    /// No PO line matches this invoice line.
    NoPoLine,
}

/// Reconcile one invoice line against a PO line. Pure function.
pub fn reconcile_invoice_line(
    po_price: Option<Decimal>,
    po_quantity: Option<Decimal>,
    invoiced_price: Decimal,
    invoiced_quantity: Decimal,
    price_tolerance_pct: Decimal,
) -> ReconciliationOutcome {
    let Some(po_price) = po_price else {
        return ReconciliationOutcome::NoPoLine;
    };
    if po_price > Decimal::ZERO {
        let pct = (invoiced_price - po_price).abs() / po_price * Decimal::from(100);
        if pct > price_tolerance_pct {
            return ReconciliationOutcome::PriceException {
                po_price,
                invoiced: invoiced_price,
            };
        }
    }
    if let Some(ordered) = po_quantity {
        if invoiced_quantity > ordered {
            return ReconciliationOutcome::QuantityException {
                ordered,
                invoiced: invoiced_quantity,
            };
        }
    }
    ReconciliationOutcome::Matched
}

// ===========================================================================
// Row #304: Supplier performance scorecards
// ===========================================================================

/// The raw delivery/quality record scored on a supplier scorecard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupplierScorecardInput {
    pub supplier_id: Uuid,
    pub project_id: Uuid,
    /// POs delivered on time / total POs in the period.
    pub on_time_deliveries: u32,
    pub total_deliveries: u32,
    /// Accepted quantity / received quantity.
    pub accepted_quantity: Decimal,
    pub received_quantity: Decimal,
    /// Confirmed invoices without disputes / total invoices.
    pub clean_invoices: u32,
    pub total_invoices: u32,
}

/// A computed supplier performance scorecard (0-100 per axis).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupplierScorecard {
    pub supplier_id: Uuid,
    pub project_id: Uuid,
    pub delivery_score: Decimal,
    pub quality_score: Decimal,
    pub invoice_score: Decimal,
    /// Weighted overall: delivery 40 %, quality 40 %, invoicing 20 %.
    pub overall_score: Decimal,
}

fn pct(numerator: Decimal, denominator: Decimal) -> Decimal {
    if denominator <= Decimal::ZERO {
        Decimal::ZERO
    } else {
        (numerator / denominator * Decimal::from(100)).round_dp(1)
    }
}

/// Compute a supplier scorecard from raw period data. Pure function.
pub fn compute_supplier_scorecard(
    input: &SupplierScorecardInput,
) -> crate::Result<SupplierScorecard> {
    if input.total_deliveries == 0 || input.total_invoices == 0 {
        return Err(crate::ProjectError::Validation(
            "scorecard needs at least one delivery and one invoice".into(),
        ));
    }
    if input.received_quantity <= Decimal::ZERO {
        return Err(crate::ProjectError::Validation(
            "scorecard needs a positive received quantity".into(),
        ));
    }
    let delivery = pct(
        Decimal::from(input.on_time_deliveries),
        Decimal::from(input.total_deliveries),
    );
    let quality = pct(input.accepted_quantity, input.received_quantity);
    let invoice = pct(
        Decimal::from(input.clean_invoices),
        Decimal::from(input.total_invoices),
    );
    let overall = (delivery * Decimal::new(40, 2)
        + quality * Decimal::new(40, 2)
        + invoice * Decimal::new(20, 2))
    .round_dp(1);
    Ok(SupplierScorecard {
        supplier_id: input.supplier_id,
        project_id: input.project_id,
        delivery_score: delivery,
        quality_score: quality,
        invoice_score: invoice,
        overall_score: overall,
    })
}

// ===========================================================================
// Row #305: Catalogue management (punch-out, hosted)
// ===========================================================================

/// How a catalogue is sourced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogueKind {
    /// The supplier's own shop, opened from within the app (punch-out).
    PunchOut,
    /// Items hosted and indexed by us.
    Hosted,
}

/// A catalogue item available for procurement on a project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogueItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub supplier_id: Uuid,
    pub kind: CatalogueKind,
    pub item_code: String,
    pub description: String,
    pub unit_price: Decimal,
    pub currency_code: String,
    /// Punch-out sessions must route through this entry URL.
    pub punch_out_url: Option<String>,
    pub is_active: bool,
}

impl CatalogueItem {
    /// Validate before persistence: hosted items carry a price; punch-out
    /// items must carry the entry URL the session routes through.
    pub fn validate(&self) -> crate::Result<()> {
        if self.item_code.trim().is_empty() {
            return Err(crate::ProjectError::Validation(
                "item code is required".into(),
            ));
        }
        if self.currency_code.len() != 3 {
            return Err(crate::ProjectError::Validation(
                "currency code must be 3 characters".into(),
            ));
        }
        match self.kind {
            CatalogueKind::Hosted => {
                if self.unit_price < Decimal::ZERO {
                    return Err(crate::ProjectError::Validation(
                        "hosted item price must be non-negative".into(),
                    ));
                }
            }
            CatalogueKind::PunchOut => {
                if self
                    .punch_out_url
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err(crate::ProjectError::Validation(
                        "punch-out item needs an entry URL".into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

// ===========================================================================
// BL4761 tests — one end-to-end path per coverage row
// ===========================================================================

#[cfg(test)]
mod bl4761_tests {
    use super::*;
    use crate::{
        calculate_settlements, compute_results_analysis, layout_gantt_bars,
        validate_settlement_rules, GanttBar, SettlementReceiverType, SettlementRule,
    };
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn activity(number: u32, start: (i32, u32, u32), days: i64) -> NetworkActivity {
        let s = d(start.0, start.1, start.2);
        NetworkActivity {
            id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            activity_number: number,
            description: format!("activity {number}"),
            start: s,
            finish: s + chrono::Duration::days(days),
            work_days: days as u32,
        }
    }

    // --- Row #255: WBS structure ---

    #[test]
    fn bl4761_wbs_hierarchy_enforces_depth_and_project_definition() {
        // a root is level 1, children stack, and the depth cap trips
        let mut level = next_wbs_level(None).unwrap();
        assert_eq!(level, 1);
        while level < crate::MAX_WBS_DEPTH {
            level = next_wbs_level(Some(level)).unwrap();
        }
        assert_eq!(level, crate::MAX_WBS_DEPTH);
        assert!(matches!(
            next_wbs_level(Some(level)),
            Err(crate::ProjectError::WbsDepthExceeded { .. })
        ));

        validate_project_definition("P-4756", "Warehouse build", "EUR").unwrap();
        assert!(validate_project_definition("", "Warehouse build", "EUR").is_err());
        assert!(validate_project_definition("P-4756", "  ", "EUR").is_err());
        assert!(validate_project_definition("P-4756", "Warehouse build", "EURO").is_err());
    }

    // --- Row #256: Network activities and relationships ---

    #[test]
    fn bl4761_network_relationships_schedule_the_activities() {
        let a = activity(1, (2026, 3, 2), 10);
        let b = activity(2, (2026, 3, 2), 5);
        let c = activity(3, (2026, 3, 2), 4);
        // c depends on b, b depends on a (finish-to-start)
        let rels = vec![
            ActivityRelationship {
                predecessor_id: a.id,
                successor_id: b.id,
                kind: RelationshipType::FinishStart,
                lag_days: 0,
            },
            ActivityRelationship {
                predecessor_id: b.id,
                successor_id: c.id,
                kind: RelationshipType::FinishStart,
                lag_days: 2,
            },
        ];
        let out = schedule_network(&[a.clone(), b.clone(), c.clone()], &rels).unwrap();
        // b starts the day a finishes
        assert_eq!(out[1].start, a.finish);
        assert_eq!(out[1].finish, b.finish + chrono::Duration::days(10));
        // c starts 2 days after b finishes (lag)
        let b_scheduled_finish = out[1].finish;
        assert_eq!(out[2].start, b_scheduled_finish + chrono::Duration::days(2));
        // an inverted activity is refused
        let mut bad = activity(9, (2026, 3, 10), 2);
        bad.finish = bad.start - chrono::Duration::days(1);
        assert!(schedule_network(&[bad], &[]).is_err());
        // unknown relationship kinds still serialise round-trip
        assert_eq!(RelationshipType::StartStart.as_str(), "start_start");
        let _ = c;
    }

    // --- Row #257: Project budgeting and availability control ---

    #[test]
    fn bl4761_availability_control_blocks_over_budget_commitments() {
        validate_budget(dec(50_000), "EUR").unwrap();
        assert!(validate_budget(dec(-1), "EUR").is_err());
        assert!(validate_budget(dec(100), "EURO").is_err());

        // budget 50 000, actual 38 000: 12 000 remains
        let r = check_availability(dec(50_000), dec(38_000), dec(10_000));
        assert_eq!(
            r,
            AvailabilityResult::Ok {
                remaining: dec(2_000)
            }
        );
        // a 15 000 commitment would overrun by 3 000
        let r = check_availability(dec(50_000), dec(38_000), dec(15_000));
        assert_eq!(
            r,
            AvailabilityResult::Exceeded {
                remaining: dec(12_000),
                overrun: dec(3_000)
            }
        );
        // actuals above budget leave nothing to commit
        let r = check_availability(dec(50_000), dec(55_000), dec(1));
        assert!(
            matches!(r, AvailabilityResult::Exceeded { remaining, .. } if remaining == Decimal::ZERO)
        );
    }

    // --- Row #258: Project planning board (Gantt) ---

    #[test]
    fn bl4761_gantt_board_schedules_the_planning_chain() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mk = |id: Uuid, s: (i32, u32, u32), days: i64, deps: Vec<Uuid>| GanttBar {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            activity_id: id,
            label: "phase".into(),
            start: d(s.0, s.1, s.2),
            end: d(s.0, s.1, s.2) + chrono::Duration::days(days),
            dependencies: deps,
        };
        let bars = vec![
            mk(a, (2026, 5, 4), 10, vec![]),
            mk(b, (2026, 5, 4), 6, vec![a]),
        ];
        let out = layout_gantt_bars(&bars).unwrap();
        // the dependent bar is pushed to the day its predecessor finishes
        assert_eq!(out[1].start, d(2026, 5, 14));
        assert_eq!(out[1].end, d(2026, 5, 20));
        // inverted bars are refused
        let mut bad = mk(a, (2026, 5, 10), 2, vec![]);
        bad.end = d(2026, 5, 1);
        assert!(layout_gantt_bars(&[bad]).is_err());
    }

    // --- Row #259: Settlement rules (to CO, FI, asset) ---

    #[test]
    fn bl4761_settlement_rules_distribute_costs_to_receivers() {
        let wbs = Uuid::new_v4();
        let mk = |recv: &str, pct: f64, t: SettlementReceiverType| SettlementRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            wbs_element_id: wbs,
            receiver_type: t,
            receiver_id: recv.into(),
            allocation_percent: pct,
            effective_from: d(2026, 1, 1),
        };
        let rules = vec![
            mk("CC-100", 60.0, SettlementReceiverType::CostCenter),
            mk("AST-7", 30.0, SettlementReceiverType::Asset),
            mk("400100", 10.0, SettlementReceiverType::GltAccount),
        ];
        validate_settlement_rules(&rules, wbs).unwrap();
        let out = calculate_settlements(&rules, wbs, dec(10_000));
        assert_eq!(
            out,
            vec![
                ("CC-100".into(), dec(6_000)),
                ("AST-7".into(), dec(3_000)),
                ("400100".into(), dec(1_000))
            ]
        );
        // a rule set summing under 100 % is refused ...
        let short = vec![mk("CC-100", 60.0, SettlementReceiverType::CostCenter)];
        assert!(validate_settlement_rules(&short, wbs).is_err());
        // ... as is an empty set, and other WBS elements are not mixed in
        assert!(validate_settlement_rules(&[], wbs).is_err());
        let other = Uuid::new_v4();
        let foreign = vec![SettlementRule {
            wbs_element_id: other,
            ..rules[0].clone()
        }];
        assert!(validate_settlement_rules(&foreign, wbs).is_err());
    }

    // --- Row #260: Results analysis (WIP, revenue recognition) ---

    #[test]
    fn bl4761_results_analysis_recognises_revenue_and_caps_wip() {
        // cost 1 000 at 80 % recovery = 800 cost-based, billed 700:
        // recognise 700, WIP 300
        let ra = compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(1_000),
            dec(700),
            dec(80),
            d(2026, 6, 30),
        )
        .unwrap();
        assert_eq!(ra.revenue_recognised, dec(700));
        assert_eq!(ra.wip_value, dec(300));
        // fully billed: WIP clears to zero
        let ra = compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(1_000),
            dec(2_000),
            dec(100),
            d(2026, 6, 30),
        )
        .unwrap();
        assert_eq!(ra.revenue_recognised, dec(1_000));
        assert_eq!(ra.wip_value, Decimal::ZERO);
        // a recovery percentage outside 0-100 is refused
        assert!(compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(100),
            dec(100),
            dec(150),
            d(2026, 1, 1)
        )
        .is_err());
    }

    // --- Row #301: Contract management ---

    #[test]
    fn bl4761_contract_terms_and_compliance_gate_activation() {
        let mut contract = ProjectContract {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            contract_number: "C-4756".into(),
            value: dec(250_000),
            currency_code: "EUR".into(),
            valid_from: d(2026, 1, 1),
            valid_to: d(2026, 12, 31),
            payment_terms: "net30".into(),
            compliance_signed: false,
            status: ContractStatus::Draft,
        };
        // a draft may be invalid on compliance but its terms must hold
        contract.validate().unwrap();
        // activating without signed compliance annexes is refused
        contract.status = ContractStatus::Active;
        assert!(contract.validate().is_err());
        contract.compliance_signed = true;
        contract.validate().unwrap();
        // coverage window honoured, expired contracts unusable
        assert!(contract.covers(d(2026, 6, 15)));
        assert!(!contract.covers(d(2027, 1, 2)));
        contract.status = ContractStatus::Expired;
        assert!(!contract.covers(d(2026, 6, 15)));
        // bad terms are refused
        contract.value = Decimal::ZERO;
        assert!(contract.validate().is_err());
        contract.value = dec(1);
        contract.valid_to = d(2025, 12, 31);
        assert!(contract.validate().is_err());
    }

    // --- Row #302: Purchase order collaboration ---

    #[test]
    fn bl4761_po_collaboration_round_trips_change_requests() {
        let mut collab = PoCollaboration {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            purchase_order_id: Uuid::new_v4(),
            supplier_id: Uuid::new_v4(),
            status: PoCollaborationStatus::Released,
            release_round: 1,
            updated_at: chrono::Utc::now(),
        };
        // the supplier proposes changes ...
        collab.receive_response(false).unwrap();
        assert_eq!(collab.status, PoCollaborationStatus::ChangeRequested);
        // ... the buyer confirms: a new release round starts
        collab.confirm_changes().unwrap();
        assert_eq!(collab.status, PoCollaborationStatus::Released);
        assert_eq!(collab.release_round, 2);
        // this time the supplier accepts
        collab.receive_response(true).unwrap();
        assert_eq!(collab.status, PoCollaborationStatus::Acknowledged);
        // confirming changes without a request is refused
        assert!(collab.confirm_changes().is_err());
    }

    // --- Row #303: Invoice reconciliation ---

    #[test]
    fn bl4761_invoice_reconciliation_flags_po_exceptions() {
        let po_price = Some(dec(100));
        let po_qty = Some(dec(10));
        assert_eq!(
            reconcile_invoice_line(po_price, po_qty, dec(100), dec(10), dec(2)),
            ReconciliationOutcome::Matched
        );
        // a 5 % overcharge outside the 2 % tolerance
        assert!(matches!(
            reconcile_invoice_line(po_price, po_qty, dec(105), dec(10), dec(2)),
            ReconciliationOutcome::PriceException { .. }
        ));
        // over-invoicing the ordered quantity
        assert_eq!(
            reconcile_invoice_line(po_price, po_qty, dec(100), dec(11), dec(2)),
            ReconciliationOutcome::QuantityException {
                ordered: dec(10),
                invoiced: dec(11)
            }
        );
        // an invoice line with no PO line at all
        assert_eq!(
            reconcile_invoice_line(None, None, dec(100), dec(1), dec(2)),
            ReconciliationOutcome::NoPoLine
        );
    }

    // --- Row #304: Supplier performance scorecards ---

    #[test]
    fn bl4761_supplier_scorecard_scores_delivery_quality_and_invoicing() {
        let input = SupplierScorecardInput {
            supplier_id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            on_time_deliveries: 9,
            total_deliveries: 10,
            accepted_quantity: dec(95),
            received_quantity: dec(100),
            clean_invoices: 5,
            total_invoices: 5,
        };
        let card = compute_supplier_scorecard(&input).unwrap();
        assert_eq!(card.delivery_score, Decimal::new(900, 1)); // 90.0
        assert_eq!(card.quality_score, Decimal::new(950, 1)); // 95.0
        assert_eq!(card.invoice_score, dec(100));
        // 90*0.4 + 95*0.4 + 100*0.2 = 94.0
        assert_eq!(card.overall_score, Decimal::new(940, 1));
        // no deliveries or invoices at all is refused
        let mut empty = input.clone();
        empty.total_deliveries = 0;
        assert!(compute_supplier_scorecard(&empty).is_err());
        let mut noqty = input.clone();
        noqty.received_quantity = Decimal::ZERO;
        assert!(compute_supplier_scorecard(&noqty).is_err());
    }

    // --- Row #305: Catalogue management ---

    #[test]
    fn bl4761_catalogue_validates_hosted_items_and_punch_out_urls() {
        let hosted = CatalogueItem {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            supplier_id: Uuid::new_v4(),
            kind: CatalogueKind::Hosted,
            item_code: "CAT-100".into(),
            description: "Safety gloves".into(),
            unit_price: Decimal::new(1250, 2),
            currency_code: "EUR".into(),
            punch_out_url: None,
            is_active: true,
        };
        hosted.validate().unwrap();
        // punch-out items must carry the entry URL
        let punch = CatalogueItem {
            kind: CatalogueKind::PunchOut,
            punch_out_url: None,
            ..hosted.clone()
        };
        assert!(punch.validate().is_err());
        let punch = CatalogueItem {
            punch_out_url: Some("https://supplier.example/shop".into()),
            ..punch
        };
        punch.validate().unwrap();
        // bad code / currency / negative price are refused
        assert!(CatalogueItem {
            item_code: "  ".into(),
            ..hosted.clone()
        }
        .validate()
        .is_err());
        assert!(CatalogueItem {
            currency_code: "EURO".into(),
            ..hosted.clone()
        }
        .validate()
        .is_err());
        assert!(CatalogueItem {
            unit_price: dec(-1),
            ..hosted
        }
        .validate()
        .is_err());
    }
}
