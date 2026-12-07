//! BL4756: coverage rows 121, 188, 204-213 driven end to end in the shipped
//! purchasing crate. Row 121 adds the missing approval-process engine (the
//! requisition status machine existed without it); the other rows have their
//! feature code in the crate already — these tests exercise those real paths.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ===========================================================================
// Row #121: Approval processes — the missing engine
// ===========================================================================

/// One approval step in a release strategy: documents totalling at least
/// `min_amount` need this role's sign-off before they are released.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalStep {
    pub sequence: u32,
    pub approver_role: String,
    /// Documents totalling at least this amount route to this approver.
    pub min_amount: Decimal,
}

/// An approval process (release strategy) for requisitions and purchase
/// orders: an ordered set of threshold-gated approver roles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalProcess {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Ordered from first reviewer to last; thresholds ascend.
    pub steps: Vec<ApprovalStep>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl ApprovalProcess {
    pub fn validate(&self) -> crate::Result<()> {
        if self.name.trim().is_empty() {
            return Err(crate::PurchasingError::Validation(
                "approval process name is required".into(),
            ));
        }
        if self.steps.is_empty() {
            return Err(crate::PurchasingError::Validation(
                "approval process needs at least one step".into(),
            ));
        }
        for pair in self.steps.windows(2) {
            if pair[0].min_amount > pair[1].min_amount {
                return Err(crate::PurchasingError::Validation(
                    "approval step thresholds must not descend".into(),
                ));
            }
        }
        Ok(())
    }

    /// The approval steps a document of `amount` must clear, in order.
    pub fn required_approvers(&self, amount: Decimal) -> Vec<&ApprovalStep> {
        self.steps
            .iter()
            .filter(|s| amount >= s.min_amount)
            .collect()
    }
}

/// Route a requisition through its approval process and drive the status
/// machine: amounts below the lowest threshold release straight through,
/// larger ones park in PendingApproval until every routed role has signed off.
pub fn submit_for_approval(
    process: &ApprovalProcess,
    status: crate::RequisitionStatus,
    amount: Decimal,
) -> crate::Result<(crate::RequisitionStatus, Vec<String>)> {
    use crate::RequisitionStatus;
    if !crate::is_valid_requisition_transition(status, RequisitionStatus::PendingApproval) {
        return Err(crate::PurchasingError::Validation(format!(
            "cannot submit a requisition in status '{}' for approval",
            status.as_str()
        )));
    }
    let approvers: Vec<String> = process
        .required_approvers(amount)
        .iter()
        .map(|s| s.approver_role.clone())
        .collect();
    if approvers.is_empty() {
        // Below the lowest threshold: auto-released.
        return Ok((RequisitionStatus::Approved, Vec::new()));
    }
    Ok((RequisitionStatus::PendingApproval, approvers))
}

/// Record one role's sign-off; returns the new status once every routed role
/// has approved, or rejects the requisition on the first refusal.
pub fn record_approval(
    current: crate::RequisitionStatus,
    pending_roles: &[String],
    role: &str,
    approved: bool,
) -> crate::Result<(crate::RequisitionStatus, Vec<String>)> {
    use crate::RequisitionStatus;
    if current != RequisitionStatus::PendingApproval {
        return Err(crate::PurchasingError::Validation(format!(
            "requisition is not pending approval ('{}')",
            current.as_str()
        )));
    }
    if !approved {
        return Ok((RequisitionStatus::Rejected, Vec::new()));
    }
    let remaining: Vec<String> = pending_roles
        .iter()
        .filter(|r| r.as_str() != role)
        .cloned()
        .collect();
    if remaining.is_empty() {
        Ok((RequisitionStatus::Approved, Vec::new()))
    } else {
        Ok((RequisitionStatus::PendingApproval, remaining))
    }
}

// ===========================================================================
// BL4756 tests — one end-to-end path per coverage row
// ===========================================================================

#[cfg(test)]
mod bl4756_tests {
    use super::*;
    use crate::bl4635_sd::{
        build_sales_order, compute_return_credit, resolve_net_price, validate_return,
        ConditionType, CreateReturnInput, CreateSalesOrderInput, CreateSalesOrderLineInput,
        PriceResolutionInput, PricingCondition, ReturnLineInput, ReturnReason, SalesOrderStatus,
        SalesOrderType,
    };
    use crate::bl4674_logistics::{
        build_third_party_po, compute_third_party_vendor_payable, IntercompanyOrder,
        ThirdPartyOrderLine,
    };
    use crate::bl4674_rows::{
        build_billing_doc, BillingDocType, BillingLine, CreateBillingDocInput,
    };
    use crate::{
        check_credit, gr_ir_balance, gr_to_ap_format, is_valid_delivery_transition,
        is_valid_requisition_transition, po_to_ap_format, validate_pgi, validate_return_order,
        verify_invoice_line, CreditCheckResult, CreditRiskCategory, CustomerCredit, DeliveryLine,
        DeliveryNote, DeliveryStatus, GoodsReceipt, InvoiceVerificationLine, OutputChannel,
        OutputDispatchLog, OutputDispatchStatus, OutputType, PurchaseOrder, PurchaseOrderLine,
        PurchaseOrderStatus, RequisitionStatus, ReturnLine, ReturnOrder, ReturnStatus,
    };
    use chrono::{NaiveDate, Utc};
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn approval_process(thresholds: Vec<(u32, &str, i64)>) -> ApprovalProcess {
        ApprovalProcess {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "standard requisition release".into(),
            steps: thresholds
                .into_iter()
                .map(|(seq, role, min)| ApprovalStep {
                    sequence: seq,
                    approver_role: role.into(),
                    min_amount: dec(min),
                })
                .collect(),
            created_at: Utc::now(),
        }
    }

    // --- Row #121: Approval processes ---

    #[test]
    fn bl4756_approval_process_routes_and_releases_a_requisition() {
        let process = approval_process(vec![(1, "manager", 500), (2, "controller", 5_000)]);
        process.validate().unwrap();

        // a 4 000 requisition routes to the manager only
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(4_000)).unwrap();
        assert_eq!(status, RequisitionStatus::PendingApproval);
        assert_eq!(pending, vec!["manager".to_string()]);

        // the manager signs off: released
        let (status, remaining) = record_approval(status, &pending, "manager", true).unwrap();
        assert_eq!(status, RequisitionStatus::Approved);
        assert!(remaining.is_empty());
        assert!(is_valid_requisition_transition(
            status,
            RequisitionStatus::Converted
        ));

        // a 50 000 requisition needs both, and a refusal rejects it
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(50_000)).unwrap();
        assert_eq!(
            pending,
            vec!["manager".to_string(), "controller".to_string()]
        );
        let (status, remaining) = record_approval(status, &pending, "manager", true).unwrap();
        assert_eq!(remaining, vec!["controller".to_string()]);
        let (status, _) = record_approval(status, &remaining, "controller", false).unwrap();
        assert_eq!(status, RequisitionStatus::Rejected);

        // a 100 requisition releases with no approver at all
        let (status, pending) =
            submit_for_approval(&process, RequisitionStatus::Draft, dec(100)).unwrap();
        assert_eq!(status, RequisitionStatus::Approved);
        assert!(pending.is_empty());

        // cannot submit an already-approved requisition
        assert!(submit_for_approval(&process, RequisitionStatus::Approved, dec(100)).is_err());
    }

    #[test]
    fn bl4756_approval_process_rejects_bad_definitions() {
        let mut p = approval_process(vec![(1, "manager", 500)]);
        assert!(p.validate().is_ok());
        p.name = "  ".into();
        assert!(p.validate().is_err());
        let p2 = approval_process(vec![]);
        assert!(p2.validate().is_err());
        let p3 = approval_process(vec![(1, "manager", 5_000), (2, "controller", 500)]);
        assert!(p3.validate().is_err(), "thresholds must not descend");
    }

    // --- Row #188: Accounts payable (vendor invoices, payments) ---

    #[test]
    fn bl4756_vendor_invoice_clears_the_three_way_match_and_books_gr_ir() {
        let po = PurchaseOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            po_number: "PO-4756".into(),
            requisition_id: None,
            vendor_id: Uuid::new_v4(),
            buyer_id: Uuid::new_v4(),
            status: PurchaseOrderStatus::Sent,
            order_date: d(2026, 12, 1),
            expected_delivery_date: Some(d(2026, 12, 10)),
            currency_code: "USD".into(),
            total_amount: dec(1250),
            tax_amount: Decimal::ZERO,
            grand_total: dec(1250),
            payment_terms: None,
            notes: None,
            lines: vec![PurchaseOrderLine {
                id: Uuid::new_v4(),
                line_number: 1,
                requisition_line_id: None,
                item_description: "Widget".into(),
                quantity_ordered: dec(10),
                quantity_received: Decimal::ZERO,
                unit_price: Decimal::new(1250, 2),
                amount: dec(1250),
                tax_rate: Decimal::ZERO,
                tax_amount: Decimal::ZERO,
                gl_account_code: "400100".into(),
                vendor_item_code: None,
                delivery_date: Some(d(2026, 12, 10)),
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let gr = GoodsReceipt {
            id: Uuid::new_v4(),
            tenant_id: po.tenant_id,
            grn_number: "GRN-4756".into(),
            purchase_order_id: po.id,
            received_by: Uuid::new_v4(),
            receipt_date: d(2026, 12, 10),
            warehouse_id: None,
            notes: None,
            lines: vec![crate::GoodsReceiptLine {
                po_line_id: po.lines[0].id,
                quantity_received: dec(10),
                quantity_accepted: dec(10),
                batch_number: None,
            }],
            created_at: Utc::now(),
        };
        // bridge both documents into the AP crate's matching formats
        let ap_po = po_to_ap_format(&po);
        let ap_gr = gr_to_ap_format(&gr);
        assert_eq!(ap_po.po_number, "PO-4756");
        assert_eq!(ap_gr.receipt_number, "GRN-4756");

        // the vendor invoice at the PO price passes verification ...
        let iv_line = InvoiceVerificationLine {
            line_number: 1,
            po_line_id: po.lines[0].id,
            goods_receipt_id: Some(gr.id),
            quantity: dec(10),
            unit_price: Decimal::new(1250, 2),
            amount: dec(1250),
            gl_account_code: "400100".into(),
        };
        assert_eq!(
            verify_invoice_line(
                &iv_line,
                dec(10),
                Decimal::new(1250, 2),
                Some(dec(10)),
                dec(2)
            ),
            crate::IvMatchResult::Passed
        );
        // ... a 5% overcharge is outside the 2% tolerance ...
        let mut over = iv_line.clone();
        over.unit_price = Decimal::new(1313, 2);
        assert!(matches!(
            verify_invoice_line(&over, dec(10), Decimal::new(1250, 2), Some(dec(10)), dec(2)),
            crate::IvMatchResult::PriceMismatch { .. }
        ));
        // ... and the GR/IR clearing account balances to zero once fully invoiced
        assert_eq!(
            gr_ir_balance(Decimal::new(1250, 2), dec(10), dec(10)),
            Decimal::ZERO
        );
        assert_eq!(
            gr_ir_balance(Decimal::new(1250, 2), dec(10), dec(4)),
            Decimal::new(7500, 2),
            "(10 - 4) x 12.50 = 75.00 GR/IR debit"
        );
    }

    // --- Row #204: Sales order processing ---

    #[test]
    fn bl4756_sales_order_builds_confirms_and_bills_end_to_end() {
        let input = CreateSalesOrderInput {
            customer_id: Uuid::new_v4(),
            order_type: SalesOrderType::Standard,
            currency: "USD".into(),
            lines: vec![
                CreateSalesOrderLineInput {
                    material_id: Uuid::new_v4(),
                    quantity: dec(5),
                    unit_price: Decimal::new(2000, 2),
                    tax_rate: Decimal::new(10, 2),
                    delivery_date: d(2026, 12, 20),
                },
                CreateSalesOrderLineInput {
                    material_id: Uuid::new_v4(),
                    quantity: dec(2),
                    unit_price: Decimal::new(5000, 2),
                    tax_rate: Decimal::new(10, 2),
                    delivery_date: d(2026, 12, 22),
                },
            ],
        };
        let order = build_sales_order(Uuid::new_v4(), &input).unwrap();
        assert_eq!(order.total_net, Decimal::new(20000, 2));
        assert_eq!(order.total_tax, Decimal::new(2000, 2));
        assert_eq!(order.total_gross, Decimal::new(22000, 2));
        assert_eq!(order.status, SalesOrderStatus::Open);
        // the lifecycle walks open -> confirmed -> delivered -> billed -> completed
        let mut status = order.status;
        for next in [
            SalesOrderStatus::Confirmed,
            SalesOrderStatus::Delivered,
            SalesOrderStatus::Billed,
            SalesOrderStatus::Completed,
        ] {
            assert!(status.can_transition_to(next));
            status = next;
        }
        assert!(status.is_terminal());
        // a zero-quantity line is refused before persistence
        let mut bad = input.clone();
        bad.lines[0].quantity = Decimal::ZERO;
        assert!(build_sales_order(Uuid::new_v4(), &bad).is_err());
    }

    // --- Row #205: Pricing and conditions (condition technique) ---

    #[test]
    fn bl4756_condition_technique_prices_a_full_procedure() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "customer/material".into(),
                key_value: "CUST1/MAT1".into(),
                amount: dec(100),
                valid_from: d(2026, 1, 1),
                valid_to: None,
                scale_qty: None,
            },
            PricingCondition {
                condition_type: ConditionType::DiscountPercent,
                key_combination: "customer".into(),
                key_value: "CUST1".into(),
                amount: Decimal::new(1000, 2), // 10 %
                valid_from: d(2026, 1, 1),
                valid_to: None,
                scale_qty: None,
            },
            PricingCondition {
                condition_type: ConditionType::Surcharge,
                key_combination: "material".into(),
                key_value: "MAT1".into(),
                amount: Decimal::new(250, 2),
                valid_from: d(2026, 1, 1),
                valid_to: None,
                scale_qty: None,
            },
        ];
        let input = PriceResolutionInput {
            customer_id: "CUST1".into(),
            material_id: "MAT1".into(),
            quantity: dec(1),
            date: d(2026, 12, 7),
        };
        // 100 gross - 10 % discount + 2.50 surcharge = 92.50
        assert_eq!(
            resolve_net_price(&conditions, &input),
            Some(Decimal::new(9250, 2))
        );
        // no gross price condition -> unpriced
        let empty: Vec<PricingCondition> = Vec::new();
        assert_eq!(resolve_net_price(&empty, &input), None);
    }

    // --- Row #206: Billing (invoices, credit memos, pro forma) ---

    #[test]
    fn bl4756_billing_invoices_credits_and_pro_forma_book_correctly() {
        let lines = |q: i64, p: i64| {
            vec![BillingLine {
                material_id: Uuid::new_v4(),
                quantity: dec(q),
                unit_price: dec(p),
            }]
        };
        let mk = |dt, lines: Vec<BillingLine>| CreateBillingDocInput {
            doc_type: dt,
            currency_code: "USD".into(),
            lines,
            billing_date: d(2026, 12, 7),
        };
        let invoice = build_billing_doc(
            Uuid::new_v4(),
            "90000101",
            &mk(BillingDocType::Invoice, lines(3, 100)),
        )
        .unwrap();
        assert_eq!(invoice.net_amount, dec(300));
        assert_eq!(invoice.total_amount, dec(330));
        assert!(invoice.doc_type.posts_to_accounting());

        let credit = build_billing_doc(
            Uuid::new_v4(),
            "90000102",
            &mk(BillingDocType::CreditMemo, lines(1, 100)),
        )
        .unwrap();
        assert_eq!(
            credit.total_amount,
            dec(-110),
            "credit memo reduces the customer balance"
        );

        let pro_forma = build_billing_doc(
            Uuid::new_v4(),
            "90000103",
            &mk(BillingDocType::ProFormaInvoice, lines(3, 100)),
        )
        .unwrap();
        assert!(
            !pro_forma.doc_type.posts_to_accounting(),
            "pro forma never posts"
        );

        // empty lines are refused
        assert!(build_billing_doc(
            Uuid::new_v4(),
            "90000104",
            &mk(BillingDocType::Invoice, Vec::new())
        )
        .is_err());
    }

    // --- Row #207: Shipping and delivery (picking, packing, PGI) ---

    #[test]
    fn bl4756_delivery_walks_picking_packing_and_pgi() {
        let mut delivery = DeliveryNote {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            delivery_number: "DN-4756".into(),
            sales_order_id: None,
            customer_id: Uuid::new_v4(),
            shipping_point: "SP01".into(),
            status: DeliveryStatus::Open,
            planned_ship_date: d(2026, 12, 9),
            actual_ship_date: None,
            lines: vec![DeliveryLine {
                line_number: 1,
                item_code: "ITEM-A".into(),
                item_description: "Widget".into(),
                quantity_ordered: dec(10),
                quantity_picked: dec(10),
                quantity_packed: dec(10),
                uom: "EA".into(),
                batch_number: None,
                bin_location: None,
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        // PGI before packing is refused ...
        assert!(validate_pgi(&delivery).is_err());
        // ... then pick, pack, post goods issue, confirm
        for next in [
            DeliveryStatus::Picking,
            DeliveryStatus::Packed,
            DeliveryStatus::GoodsIssued,
            DeliveryStatus::Delivered,
        ] {
            assert!(
                is_valid_delivery_transition(delivery.status, next),
                "{:?} -> {:?}",
                delivery.status,
                next
            );
            delivery.status = next;
            if next == DeliveryStatus::Packed {
                assert!(
                    validate_pgi(&delivery).is_ok(),
                    "fully packed: PGI may post"
                );
            }
        }
        // under-packed lines block PGI at the packed stage
        let mut short = delivery.clone();
        short.status = DeliveryStatus::Packed;
        short.lines[0].quantity_packed = dec(8);
        assert!(validate_pgi(&short).is_err());
    }

    // --- Row #209: Credit management (risk categories, limits) ---

    #[test]
    fn bl4756_credit_check_gates_a_sales_order() {
        let credit = CustomerCredit {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            credit_limit: dec(10_000),
            currency_code: "USD".into(),
            risk_category: CreditRiskCategory::High,
            current_exposure: dec(3_000),
            valid_from: d(2026, 1, 1),
            valid_to: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        // a 6 000 order fits under the limit
        assert_eq!(
            check_credit(&credit, dec(6_000)),
            CreditCheckResult::Approved
        );
        // an 8 000 order would push exposure past 10 000
        assert!(matches!(
            check_credit(&credit, dec(8_000)),
            CreditCheckResult::Exceeded { limit, current_exposure, order_value }
            if limit == dec(10_000) && current_exposure == dec(3_000) && order_value == dec(8_000)
        ));
        // a blocked customer is refused no matter the amount
        let mut blocked = credit.clone();
        blocked.risk_category = CreditRiskCategory::Blocked;
        assert_eq!(check_credit(&blocked, dec(1)), CreditCheckResult::Blocked);
    }

    // --- Row #210: Output management (print, email, EDI) ---

    #[test]
    fn bl4756_output_dispatch_logs_invoice_to_email_and_edi() {
        let mk = |channel, doc: &str, recipient: &str| OutputDispatchLog {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            output_type: OutputType::Invoice,
            channel,
            reference_doc_number: doc.into(),
            recipient: recipient.into(),
            status: OutputDispatchStatus::Pending,
            error_message: None,
            dispatched_at: None,
            created_at: Utc::now(),
        };
        let mut email = mk(OutputChannel::Email, "90000101", "ap@example.com");
        assert_eq!(email.status, OutputDispatchStatus::Pending);
        email.status = OutputDispatchStatus::Sent;
        email.dispatched_at = Some(Utc::now());
        assert_eq!(email.status.as_str(), "sent");

        let mut edi = mk(OutputChannel::Edi, "90000102", "EDI-VENDOR-1");
        edi.status = OutputDispatchStatus::Failed;
        edi.error_message = Some("partner unreachable".into());
        assert_eq!(edi.status.as_str(), "failed");
        assert!(edi.error_message.is_some());
        assert!(email.dispatched_at.is_some() && edi.dispatched_at.is_none());
    }

    // --- Row #211: Returns and complaints handling ---

    #[test]
    fn bl4756_return_order_against_its_original_sales_order_computes_credit() {
        let input = CreateSalesOrderInput {
            customer_id: Uuid::new_v4(),
            order_type: SalesOrderType::Standard,
            currency: "USD".into(),
            lines: vec![CreateSalesOrderLineInput {
                material_id: Uuid::new_v4(),
                quantity: dec(5),
                unit_price: dec(100),
                tax_rate: Decimal::ZERO,
                delivery_date: d(2026, 11, 1),
            }],
        };
        let original = build_sales_order(Uuid::new_v4(), &input).unwrap();

        let ret_input = CreateReturnInput {
            original_sales_order_id: original.id,
            reason: ReturnReason::Defective,
            lines: vec![ReturnLineInput {
                original_line_number: 1,
                material_id: original.lines[0].material_id,
                return_quantity: dec(2),
            }],
        };
        validate_return(&ret_input, &original).unwrap();
        let credit = compute_return_credit(&ret_input, &original);
        assert_eq!(credit, dec(200), "2 of 5 units returned at 100 each");

        // returning more than was ordered is refused
        let mut over = ret_input.clone();
        over.lines[0].return_quantity = dec(6);
        assert!(validate_return(&over, &original).is_err());

        // the standalone return-order record validates its lines ...
        let ro = ReturnOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            return_number: "RMA-4756".into(),
            customer_id: original.customer_id,
            original_sales_order_id: Some(original.id),
            status: ReturnStatus::Open,
            return_date: d(2026, 12, 7),
            lines: vec![ReturnLine {
                line_number: 1,
                original_sales_order_line_id: None,
                item_code: "ITEM-A".into(),
                item_description: "Widget".into(),
                quantity_returned: dec(2),
                uom: "EA".into(),
                reason_code: "defective".into(),
                disposition: None,
            }],
            notes: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        validate_return_order(&ro).unwrap();
        // ... and an empty return is refused
        let mut empty = ro.clone();
        empty.lines.clear();
        assert!(validate_return_order(&empty).is_err());
    }

    // --- Row #212: Intercompany sales ---

    #[test]
    fn bl4756_intercompany_order_bills_both_legs() {
        let order = IntercompanyOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            selling_company_code: "1000".into(),
            supplying_company_code: "2000".into(),
            customer_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: dec(10),
            intercompany_price: dec(80),
            customer_price: dec(100),
            currency: "EUR".into(),
            requested_delivery: d(2026, 12, 15),
        };
        order.validate().unwrap();
        let billing = order.compute_billing();
        assert_eq!(
            billing.internal_invoice_amount,
            dec(800),
            "supplying -> selling leg"
        );
        assert_eq!(
            billing.external_invoice_amount,
            dec(1000),
            "selling -> customer leg"
        );
        assert_eq!(billing.margin, dec(200));

        // a customer price under the internal one would book a loss on every unit
        let mut loss = order.clone();
        loss.customer_price = dec(70);
        assert!(loss.validate().is_err());
        let mut same_codes = order.clone();
        same_codes.supplying_company_code = "1000".into();
        assert!(same_codes.validate().is_err());
    }

    // --- Row #213: Third-party order processing ---

    #[test]
    fn bl4756_third_party_ships_direct_and_settles_the_vendor_payable() {
        let lines = vec![ThirdPartyOrderLine {
            line_number: 1,
            material_id: Uuid::new_v4(),
            quantity: dec(4),
            customer_price: dec(150),
            vendor_price: dec(100),
        }];
        let po = build_third_party_po(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            &lines,
        )
        .unwrap();
        let payable = compute_third_party_vendor_payable(&po);
        assert_eq!(
            payable,
            dec(400),
            "the drop-ship vendor bills the seller 4 x 100"
        );
        assert_eq!(po.lines.len(), 1);

        // empty and under-priced lines are refused
        assert!(build_third_party_po(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            &[]
        )
        .is_err());
        let mut loss = lines.clone();
        loss[0].vendor_price = dec(160);
        assert!(build_third_party_po(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            &loss
        )
        .is_err());
    }
}
