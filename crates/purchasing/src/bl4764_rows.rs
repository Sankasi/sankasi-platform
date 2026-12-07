//! BL4764: coverage rows 214, 215, 216, 217, 219, 223, 224, 227, 278, 279
//! and 306 driven end to end in the shipped purchasing crate. Most rows have
//! their feature code in the crate already — these tests exercise those real
//! paths. Row 216 was missing the RFQ step of the cycle and row 279 was
//! missing a customs-entry compliance check; both are added here and wired
//! into the end-to-end tests below.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ===========================================================================
// Row #216 (missing piece): Request for quotation lifecycle
// ===========================================================================

/// Status of a request for quotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RfqStatus {
    Draft,
    Issued,
    QuotesReceived,
    Awarded,
    Cancelled,
}

impl RfqStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Issued => "issued",
            Self::QuotesReceived => "quotes_received",
            Self::Awarded => "awarded",
            Self::Cancelled => "cancelled",
        }
    }
}

/// A request for quotation sent to vendors for a material requirement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rfq {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub rfq_number: String,
    pub requisition_id: Option<Uuid>,
    pub item_description: String,
    pub quantity: Decimal,
    pub status: RfqStatus,
    pub vendor_ids: Vec<Uuid>,
}

/// One vendor's quote against an RFQ.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfqQuote {
    pub vendor_id: Uuid,
    pub unit_price: Decimal,
    pub currency_code: String,
    pub delivery_days: u32,
}

/// Record quotes against an issued RFQ.
pub fn record_rfq_quotes(rfq: &mut Rfq, quotes: &[RfqQuote]) -> crate::Result<()> {
    if rfq.status != RfqStatus::Issued {
        return Err(crate::PurchasingError::Validation(format!(
            "cannot record quotes on an RFQ in status '{}'",
            rfq.status.as_str()
        )));
    }
    for q in quotes {
        if !rfq.vendor_ids.contains(&q.vendor_id) {
            return Err(crate::PurchasingError::Validation(
                "quote from a vendor the RFQ was not issued to".into(),
            ));
        }
        if q.unit_price <= Decimal::ZERO {
            return Err(crate::PurchasingError::Validation(
                "quote unit price must be positive".into(),
            ));
        }
    }
    if quotes.is_empty() {
        return Err(crate::PurchasingError::Validation(
            "an RFQ needs at least one quote".into(),
        ));
    }
    rfq.status = RfqStatus::QuotesReceived;
    Ok(())
}

/// Award the RFQ to the cheapest quote and return the winning vendor.
pub fn award_rfq(rfq: &mut Rfq, quotes: &[RfqQuote]) -> crate::Result<Uuid> {
    if rfq.status != RfqStatus::QuotesReceived {
        return Err(crate::PurchasingError::Validation(format!(
            "cannot award an RFQ in status '{}'",
            rfq.status.as_str()
        )));
    }
    let winner = quotes
        .iter()
        .min_by_key(|q| q.unit_price)
        .ok_or_else(|| crate::PurchasingError::Validation("no quotes to award against".into()))?;
    rfq.status = RfqStatus::Awarded;
    Ok(winner.vendor_id)
}

// ===========================================================================
// Row #279 (missing piece): Customs entry compliance check
// ===========================================================================

/// A customs entry for an imported shipment, checked against trade
/// preferences (FTA eligibility) and dangerous-goods declarations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomsEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub entry_number: String,
    pub item_id: String,
    pub origin_country: String,
    pub destination_country: String,
    pub declared_value: Decimal,
    pub currency_code: String,
    /// FTA preference claimed for this entry, if any.
    pub fta_code: Option<String>,
    /// Dangerous-goods UN numbers declared on the shipment.
    pub dangerous_goods: Vec<String>,
}

impl CustomsEntry {
    /// Rate the entry for customs duty: 0 when a valid FTA preference covers
    /// the origin, otherwise the standard rate in percent.
    pub fn duty_rate(&self, preferences: &[crate::TradePreference]) -> Decimal {
        let covered = self.fta_code.as_deref().is_some_and(|code| {
            preferences.iter().any(|p| {
                p.preferential_treatment
                    && p.fta_code == code
                    && p.origin_country == self.origin_country
                    && p.item_id == self.item_id
            })
        });
        if covered {
            Decimal::ZERO
        } else {
            Decimal::new(5, 0) // standard 5% duty
        }
    }

    /// Validate the entry: declared value and currency must be present and
    /// every dangerous-goods line must carry a UN number.
    pub fn validate(&self) -> crate::Result<()> {
        if self.entry_number.trim().is_empty() {
            return Err(crate::PurchasingError::Validation(
                "customs entry number is required".into(),
            ));
        }
        if self.declared_value <= Decimal::ZERO {
            return Err(crate::PurchasingError::Validation(
                "customs declared value must be positive".into(),
            ));
        }
        if self.currency_code.trim().is_empty() {
            return Err(crate::PurchasingError::Validation(
                "customs entry currency is required".into(),
            ));
        }
        if self.dangerous_goods.iter().any(|u| u.trim().is_empty()) {
            return Err(crate::PurchasingError::Validation(
                "every dangerous-goods line needs a UN number".into(),
            ));
        }
        Ok(())
    }
}

// ===========================================================================
// BL4764 tests — one end-to-end path per coverage row
// ===========================================================================

#[cfg(test)]
mod bl4764_tests {
    use super::*;
    use crate::bl4674_logistics::{
        allocate_by_quota, consignment_fill_up, consignment_issue, consignment_return,
        resolve_source, ConsignmentStock, QuotaArrangementItem, SourceListEntry,
    };
    use crate::bl4674_rows::{
        service_entry_sheet_total, validate_service_entry_sheet, ServiceEntryLine,
        ServiceEntrySheet, ServiceEntryStatus,
    };
    use crate::bl4756_rows::{record_approval, submit_for_approval, ApprovalProcess, ApprovalStep};
    use crate::{
        accrue_rebate, calculate_rebate, evaluate_guided_buying, gr_ir_balance, gr_to_ap_format,
        is_valid_requisition_transition, validate_goods_receipt, validate_vendor_master,
        DangerousGoodsClass, GoodsReceiptLine, GuidedBuyingOutcome, GuidedBuyingRule, PackingGroup,
        PurchaseRequest, RebateAgreement, RebateStatus, RequisitionStatus, TradePreference,
    };

    fn dec(n: i64) -> Decimal {
        Decimal::from(n)
    }

    // --- Row #214: Consignment processing -------------------------------

    #[test]
    fn bl4764_row214_consignment_fill_up_issue_return_cycle() {
        let mut stock = ConsignmentStock {
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: dec(0),
            issue_price: dec(25),
        };
        // Fill up 40 units at the customer, unbilled.
        assert_eq!(consignment_fill_up(&mut stock, dec(40)).unwrap(), dec(40));
        // Customer consumes 15: billed at the issue price, stock drops.
        assert_eq!(consignment_issue(&mut stock, dec(15)).unwrap(), dec(375));
        assert_eq!(stock.quantity, dec(25));
        // The remaining 10 unused units come back to the seller's warehouse.
        assert_eq!(consignment_return(&mut stock, dec(10)).unwrap(), dec(15));
        // Over-consumption beyond what the customer holds is refused.
        assert!(consignment_issue(&mut stock, dec(99)).is_err());
        assert!(consignment_return(&mut stock, dec(99)).is_err());
    }

    // --- Row #215: Rebate processing ------------------------------------

    #[test]
    fn bl4764_row215_rebate_tiers_accrue_to_settlement_ready_total() {
        let mut agreement = RebateAgreement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            vendor_id: Uuid::new_v4(),
            agreement_number: "RB-2026-01".into(),
            valid_from: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            valid_to: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            tiers: vec![
                crate::RebateTier {
                    threshold: dec(0),
                    rebate_percent: 1.0,
                },
                crate::RebateTier {
                    threshold: dec(10000),
                    rebate_percent: 3.0,
                },
            ],
            accrued_amount: dec(0),
            status: RebateStatus::Active,
        };
        // Below the higher tier: 1%.
        assert_eq!(calculate_rebate(&agreement, dec(5000)), dec(50));
        // At/above the higher tier: 3%.
        assert_eq!(calculate_rebate(&agreement, dec(20000)), dec(600));
        // Accrue two purchases; the agreement tracks the running total.
        agreement = accrue_rebate(&agreement, dec(20000)).unwrap();
        assert_eq!(agreement.accrued_amount, dec(600));
        agreement = accrue_rebate(&agreement, dec(5000)).unwrap();
        assert_eq!(agreement.accrued_amount, dec(650));
        assert_eq!(agreement.status, RebateStatus::Accruing);
        // Settled agreements stop accruing.
        agreement.status = RebateStatus::Settled;
        assert!(accrue_rebate(&agreement, dec(1000)).is_none());
    }

    // --- Row #216: Purchasing (PO, requisitions, RFQ) -------------------

    #[test]
    fn bl4764_row216_requisition_rfq_po_lifecycle() {
        // Requisition drafted, submitted, approved, converted to a PO.
        assert!(is_valid_requisition_transition(
            RequisitionStatus::Draft,
            RequisitionStatus::PendingApproval
        ));
        assert!(is_valid_requisition_transition(
            RequisitionStatus::PendingApproval,
            RequisitionStatus::Approved
        ));
        assert!(is_valid_requisition_transition(
            RequisitionStatus::Approved,
            RequisitionStatus::Converted
        ));
        // Invalid jumps are refused (draft straight to converted).
        assert!(!is_valid_requisition_transition(
            RequisitionStatus::Draft,
            RequisitionStatus::Converted
        ));

        // RFQ issued to two vendors, quotes recorded, cheapest awarded.
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let mut rfq = Rfq {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            rfq_number: "RFQ-0001".into(),
            requisition_id: Some(Uuid::new_v4()),
            item_description: "M6 bolts".into(),
            quantity: dec(1000),
            status: RfqStatus::Issued,
            vendor_ids: vec![v1, v2],
        };
        let quotes = vec![
            RfqQuote {
                vendor_id: v1,
                unit_price: dec(2),
                currency_code: "USD".into(),
                delivery_days: 5,
            },
            RfqQuote {
                vendor_id: v2,
                unit_price: dec(1),
                currency_code: "USD".into(),
                delivery_days: 9,
            },
        ];
        record_rfq_quotes(&mut rfq, &quotes).unwrap();
        assert_eq!(rfq.status, RfqStatus::QuotesReceived);
        assert_eq!(award_rfq(&mut rfq, &quotes).unwrap(), v2);
        assert_eq!(rfq.status, RfqStatus::Awarded);
        // Quotes cannot be recorded on an already-awarded RFQ.
        assert!(record_rfq_quotes(&mut rfq, &quotes).is_err());
    }

    // --- Row #217: Vendor master / business partner ---------------------

    #[test]
    fn bl4764_row217_vendor_master_validation_and_record() {
        let ok = crate::VendorMaster {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            vendor_code: "V-1001".into(),
            name: "Bolt & Nut Supply Co".into(),
            tax_id: Some("TAX-991".into()),
            payment_terms: Some("Net 30".into()),
            currency_code: "USD".into(),
            is_active: true,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        assert!(validate_vendor_master(&ok).is_ok());
        // A blank name fails validation even with a good code.
        let bad = crate::VendorMaster {
            name: "   ".into(),
            ..ok.clone()
        };
        assert!(validate_vendor_master(&bad).is_err());
        // A blank vendor code also fails.
        let bad = crate::VendorMaster {
            vendor_code: "".into(),
            ..ok
        };
        assert!(validate_vendor_master(&bad).is_err());
    }

    // --- Row #219: Goods receipt / goods issue --------------------------

    #[test]
    fn bl4764_row219_goods_receipt_three_way_and_gr_ir_balance() {
        let po_line = Uuid::new_v4();
        let po_lines = vec![(po_line, dec(100), dec(40))]; // ordered, already received
                                                           // A further 60 closes the order exactly; 61 over-receives.
        let gr = vec![GoodsReceiptLine {
            po_line_id: po_line,
            quantity_received: dec(60),
            quantity_accepted: dec(60),
            batch_number: Some("B-2026A".into()),
        }];
        assert!(validate_goods_receipt(&gr, &po_lines).is_ok());
        let gr_over = vec![GoodsReceiptLine {
            po_line_id: po_line,
            quantity_received: dec(61),
            quantity_accepted: dec(61),
            batch_number: None,
        }];
        assert!(validate_goods_receipt(&gr_over, &po_lines).is_err());

        // The receipt converts to the AP format for three-way matching.
        let doc = crate::GoodsReceipt {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            grn_number: "GRN-0007".into(),
            purchase_order_id: Uuid::new_v4(),
            received_by: Uuid::new_v4(),
            receipt_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
            warehouse_id: None,
            notes: None,
            lines: gr,
            created_at: chrono::Utc::now(),
        };
        let ap = gr_to_ap_format(&doc);
        assert_eq!(ap.receipt_number, "GRN-0007");
        assert_eq!(ap.lines.len(), 1);

        // GR/IR clearing: received 100 units at 10, invoiced 80 → 200 debit.
        assert_eq!(gr_ir_balance(dec(10), dec(100), dec(80)), dec(200));
        // Over-invoiced flips the balance negative.
        assert_eq!(gr_ir_balance(dec(10), dec(50), dec(60)), dec(-100));
    }

    // --- Row #223: Release strategy (approval workflows) ----------------

    #[test]
    fn bl4764_row223_release_strategy_routes_and_releases() {
        let process = ApprovalProcess {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "PO release".into(),
            steps: vec![
                ApprovalStep {
                    sequence: 1,
                    approver_role: "buyer".into(),
                    min_amount: dec(1000),
                },
                ApprovalStep {
                    sequence: 2,
                    approver_role: "manager".into(),
                    min_amount: dec(5000),
                },
            ],
            created_at: chrono::Utc::now(),
        };
        process.validate().unwrap();

        // Small requisitions auto-release without any approver.
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(500)).unwrap();
        assert_eq!(status, RequisitionStatus::Approved);
        assert!(pending.is_empty());

        // Mid-size routes to the buyer only.
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(2000)).unwrap();
        assert_eq!(status, RequisitionStatus::PendingApproval);
        assert_eq!(pending, vec!["buyer".to_string()]);
        let (status, _) = record_approval(status, &pending, "buyer", true).unwrap();
        assert_eq!(status, RequisitionStatus::Approved);

        // Large ones route through both roles in order; a refusal rejects.
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(9000)).unwrap();
        assert_eq!(pending, vec!["buyer".to_string(), "manager".to_string()]);
        let (status, pending) = record_approval(status, &pending, "buyer", true).unwrap();
        assert_eq!(status, RequisitionStatus::PendingApproval);
        let (status, _) = record_approval(status, &pending, "manager", false).unwrap();
        assert_eq!(status, RequisitionStatus::Rejected);
    }

    // --- Row #224: Source list and quota arrangement --------------------

    #[test]
    fn bl4764_row224_source_list_resolution_and_quota_split() {
        let v_fixed = Uuid::new_v4();
        let v_open = Uuid::new_v4();
        let v_blocked = Uuid::new_v4();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let entries = vec![
            SourceListEntry {
                vendor_id: v_blocked,
                valid_from: date - chrono::Duration::days(30),
                valid_to: date + chrono::Duration::days(30),
                fixed: false,
                blocked: true,
            },
            SourceListEntry {
                vendor_id: v_fixed,
                valid_from: date - chrono::Duration::days(10),
                valid_to: date + chrono::Duration::days(10),
                fixed: true,
                blocked: false,
            },
            SourceListEntry {
                vendor_id: v_open,
                valid_from: date - chrono::Duration::days(1),
                valid_to: date + chrono::Duration::days(1),
                fixed: false,
                blocked: false,
            },
        ];
        // The fixed unblocked source wins over the plain covering entry.
        assert_eq!(resolve_source(&entries, date), Some(v_fixed));
        // Outside the fixed window the open entry covers the date instead;
        // the blocked entry is never selected.
        let later = date + chrono::Duration::days(15);
        assert_ne!(resolve_source(&entries, later), Some(v_blocked));

        // Quota arrangement: 60/40 split of a 10-unit requirement.
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let allocation = allocate_by_quota(
            &[
                QuotaArrangementItem {
                    vendor_id: v1,
                    quota_percent: dec(60),
                    allocated_qty: dec(0),
                },
                QuotaArrangementItem {
                    vendor_id: v2,
                    quota_percent: dec(40),
                    allocated_qty: dec(0),
                },
            ],
            dec(10),
        )
        .unwrap();
        let total: Decimal = allocation.iter().map(|(_, q)| *q).sum();
        assert_eq!(total, dec(10));
        assert_eq!(allocation[0].0, v1);
        // A quota that does not sum to 100 is refused.
        assert!(allocate_by_quota(
            &[QuotaArrangementItem {
                vendor_id: v1,
                quota_percent: dec(50),
                allocated_qty: dec(0)
            }],
            dec(10)
        )
        .is_err());
    }

    // --- Row #227: Service entry sheets ---------------------------------

    #[test]
    fn bl4764_row227_service_entry_sheet_approval_to_settlement_value() {
        let sheet = ServiceEntrySheet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            po_id: Uuid::new_v4(),
            status: ServiceEntryStatus::Draft,
            lines: vec![
                ServiceEntryLine {
                    service_spec: "Preventive maintenance visit".into(),
                    quantity: dec(2),
                    unit_price: dec(150),
                },
                ServiceEntryLine {
                    service_spec: "Spare parts kit".into(),
                    quantity: dec(1),
                    unit_price: dec(80),
                },
            ],
        };
        // Draft sheets cannot be accepted for settlement.
        assert!(service_entry_sheet_total(&sheet).is_err());
        // An empty sheet fails validation.
        let empty = ServiceEntrySheet {
            lines: vec![],
            ..sheet.clone()
        };
        assert!(validate_service_entry_sheet(&empty).is_err());
        // Once the sheet is approved the total accepts it for settlement.
        let approved = ServiceEntrySheet {
            status: ServiceEntryStatus::Approved,
            ..sheet
        };
        assert!(validate_service_entry_sheet(&approved).is_ok());
        assert_eq!(service_entry_sheet_total(&approved).unwrap(), dec(380));
    }

    // --- Row #278: Dangerous goods management ---------------------------

    #[test]
    fn bl4764_row278_dangerous_goods_classification_and_transport_doc() {
        let fuel = DangerousGoodsClass {
            id: "dg-4764".into(),
            tenant_id: "t1".into(),
            un_number: "UN1203".into(),
            proper_shipping_name: "Gasoline".into(),
            hazard_class: "3".into(),
            packing_group: PackingGroup::II,
            flash_point_celsius: Some(-43.0),
            is_marine_pollutant: false,
            special_provisions: vec!["B1".into()],
        };
        assert!(fuel.requires_transport_document());
        assert!(fuel.validate_packing_group().is_ok());

        // Explosives may not travel in packing group III.
        let explosive = DangerousGoodsClass {
            hazard_class: "1".into(),
            packing_group: PackingGroup::III,
            ..fuel.clone()
        };
        assert!(explosive.validate_packing_group().is_err());
        // Downgrade to PG I and it is legal again.
        let legal = DangerousGoodsClass {
            packing_group: PackingGroup::I,
            ..explosive
        };
        assert!(legal.validate_packing_group().is_ok());
    }

    // --- Row #279: Customs and trade compliance -------------------------

    #[test]
    fn bl4764_row279_customs_entry_duty_and_validation() {
        let prefs = vec![TradePreference {
            id: "tp-1".into(),
            tenant_id: "t1".into(),
            item_id: "item-1".into(),
            fta_code: "USMCA".into(),
            origin_country: "MX".into(),
            hts_code: "8471.30".into(),
            preferential_treatment: true,
            valid_from: "2026-01-01".into(),
            valid_until: Some("2027-12-31".into()),
        }];
        let entry = CustomsEntry {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            entry_number: "CE-3110".into(),
            item_id: "item-1".into(),
            origin_country: "MX".into(),
            destination_country: "US".into(),
            declared_value: dec(12000),
            currency_code: "USD".into(),
            fta_code: Some("USMCA".into()),
            dangerous_goods: vec![],
        };
        entry.validate().unwrap();
        // A valid FTA preference covering this origin and item rates 0 duty.
        assert_eq!(entry.duty_rate(&prefs), Decimal::ZERO);

        // An entry without FTA coverage pays the standard 5%.
        let no_fta = CustomsEntry {
            fta_code: None,
            ..entry.clone()
        };
        assert_eq!(no_fta.duty_rate(&prefs), Decimal::new(5, 0));

        // A blank UN number on a hazmat line fails validation.
        let bad_dg = CustomsEntry {
            dangerous_goods: vec!["".into()],
            ..entry.clone()
        };
        assert!(bad_dg.validate().is_err());

        // A non-positive declared value also fails.
        let bad_value = CustomsEntry {
            declared_value: Decimal::ZERO,
            ..entry
        };
        assert!(bad_value.validate().is_err());
    }

    // --- Row #306: Guided buying ----------------------------------------

    #[test]
    fn bl4764_row306_guided_buying_policy_outcomes() {
        let rules = vec![GuidedBuyingRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "office supplies policy".into(),
            auto_approve_threshold: dec(500),
            hard_limit: dec(10000),
            commodity_codes: vec!["OFFICE".into()],
            is_active: true,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }];
        let request = |amount: i64, commodity: &str| PurchaseRequest {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            requester_id: Uuid::new_v4(),
            commodity_code: commodity.into(),
            description: "guided buy".into(),
            amount: dec(amount),
            currency_code: "USD".into(),
            preferred_supplier_id: None,
            created_at: chrono::Utc::now(),
        };
        // Within threshold: auto-approved.
        assert_eq!(
            evaluate_guided_buying(&request(300, "OFFICE"), &rules),
            GuidedBuyingOutcome::Approved
        );
        // Over threshold but under the hard limit: needs approval.
        assert_eq!(
            evaluate_guided_buying(&request(900, "OFFICE"), &rules),
            GuidedBuyingOutcome::RequiresApproval
        );
        // Over the hard limit: rejected outright.
        assert_eq!(
            evaluate_guided_buying(&request(20000, "OFFICE"), &rules),
            GuidedBuyingOutcome::Rejected
        );
        // Unrelated commodities are not governed by this rule.
        assert_eq!(
            evaluate_guided_buying(&request(50000, "LAB"), &rules),
            GuidedBuyingOutcome::Approved
        );
    }
}
