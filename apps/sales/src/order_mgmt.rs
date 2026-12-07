//! BL4639 (COVERAGE row 62): Order management — fulfilment and returns.
//!
//! Extends the BL4573 sales order lifecycle with return authorizations
//! (RMA) and refunds. A return references a delivered sales order, records
//! which line items and quantities came back and why, and computes the
//! refund from the original net amounts (restocking fee configurable per
//! return). Refund amounts are computed from stored line net amounts so
//! pricing conditions (discounts, surcharges) are respected automatically.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::SalesOrder;

/// Why an order line is being returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnReason {
    Defective,
    WrongItem,
    NotAsDescribed,
    CustomerRemorse,
}

/// State of a return authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnStatus {
    Requested,
    Approved,
    Received,
    Refunded,
    Rejected,
}

/// One returned line: the original order line and the quantity coming back.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReturnLine {
    pub order_line_id: Uuid,
    pub product_name: String,
    /// Quantity being returned (must be > 0 and <= ordered quantity).
    pub quantity: Decimal,
    pub reason: ReturnReason,
}

/// A return merchandise authorization (RMA) against a sales order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReturnOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_id: Uuid,
    pub status: ReturnStatus,
    pub lines: Vec<ReturnLine>,
    /// Restocking fee deducted from the refund (flat, in order currency).
    pub restocking_fee: Decimal,
    pub refund_amount: Decimal,
    pub currency: String,
    pub created_at: DateTime<Utc>,
}

/// Errors raised by the returns workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnError {
    /// The source order has not been delivered yet.
    OrderNotDelivered,
    /// A returned quantity exceeds the ordered quantity.
    QuantityExceedsOrdered,
    /// A returned product does not exist on the order.
    UnknownLine,
    /// A return against a cancelled order is not allowed.
    OrderCancelled,
}

/// Compute the refund for a set of return lines against an order:
/// the proportional share of each line's net amount for the returned
/// quantity, minus the restocking fee (never below zero).
fn compute_refund(order: &SalesOrder, lines: &[ReturnLine], restocking_fee: Decimal) -> Decimal {
    let mut refund = Decimal::ZERO;
    for ret in lines {
        if let Some(line) = order.line_items.iter().find(|l| l.id == ret.order_line_id) {
            if line.quantity > Decimal::ZERO {
                let share = ret.quantity / line.quantity;
                refund += (line.net_amount * share).round_dp(2);
            }
        }
    }
    let net = refund - restocking_fee;
    if net < Decimal::ZERO {
        Decimal::ZERO
    } else {
        net
    }
}

/// Create a return authorization against a delivered order. Validates that
/// the order was delivered, quantities are within the ordered amounts and
/// every line exists; computes the refund.
pub fn request_return(
    order: &SalesOrder,
    tenant_id: Uuid,
    lines: Vec<ReturnLine>,
    restocking_fee: Decimal,
) -> Result<ReturnOrder, ReturnError> {
    if order.delivery_status != crate::model::DeliveryStatus::Delivered {
        return Err(ReturnError::OrderNotDelivered);
    }
    if order.status == crate::model::OrderStatus::Cancelled {
        return Err(ReturnError::OrderCancelled);
    }
    for ret in &lines {
        let line = order
            .line_items
            .iter()
            .find(|l| l.id == ret.order_line_id)
            .ok_or(ReturnError::UnknownLine)?;
        if ret.quantity <= Decimal::ZERO || ret.quantity > line.quantity {
            return Err(ReturnError::QuantityExceedsOrdered);
        }
    }
    let refund = compute_refund(order, &lines, restocking_fee);
    Ok(ReturnOrder {
        id: Uuid::new_v4(),
        tenant_id,
        order_id: order.id,
        status: ReturnStatus::Requested,
        lines,
        restocking_fee,
        refund_amount: refund,
        currency: order.currency.clone(),
        created_at: Utc::now(),
    })
}

/// Lifecycle transitions for a return authorization.
pub fn approve_return(rma: &mut ReturnOrder) -> Result<(), ReturnError> {
    if rma.status != ReturnStatus::Requested {
        return Err(ReturnError::OrderCancelled);
    }
    rma.status = ReturnStatus::Approved;
    Ok(())
}

pub fn mark_received(rma: &mut ReturnOrder) -> Result<(), ReturnError> {
    if rma.status != ReturnStatus::Approved {
        return Err(ReturnError::OrderCancelled);
    }
    rma.status = ReturnStatus::Received;
    Ok(())
}

pub fn mark_refunded(rma: &mut ReturnOrder) -> Result<(), ReturnError> {
    if rma.status != ReturnStatus::Received {
        return Err(ReturnError::OrderCancelled);
    }
    rma.status = ReturnStatus::Refunded;
    Ok(())
}

#[cfg(test)]
mod bl4639_tests {
    use super::*;
    use crate::model::{DeliveryStatus, OrderLineItem, OrderStatus, ShipmentStatus};
    use std::str::FromStr;

    fn delivered_order() -> SalesOrder {
        SalesOrder {
            id: Uuid::new_v4(),
            quote_id: None,
            account_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            status: OrderStatus::Completed,
            line_items: vec![
                OrderLineItem {
                    id: Uuid::new_v4(),
                    product_name: "Widget".to_string(),
                    quantity: Decimal::from_str("10").unwrap(),
                    unit_price: Decimal::from_str("50.00").unwrap(),
                    conditions: vec![],
                    net_amount: Decimal::from_str("500.00").unwrap(),
                },
                OrderLineItem {
                    id: Uuid::new_v4(),
                    product_name: "Gadget".to_string(),
                    quantity: Decimal::from_str("2").unwrap(),
                    unit_price: Decimal::from_str("200.00").unwrap(),
                    conditions: vec![],
                    net_amount: Decimal::from_str("400.00").unwrap(),
                },
            ],
            total_net: Decimal::from_str("900.00").unwrap(),
            tax_amount: Decimal::ZERO,
            total_gross: Decimal::from_str("900.00").unwrap(),
            currency: "USD".to_string(),
            delivery_status: DeliveryStatus::Delivered,
            shipment_status: ShipmentStatus::Delivered,
            created_at: Utc::now(),
        }
    }

    /// BL4639 row 62: a return against a delivered order computes a
    /// proportional refund from the original net amounts.
    #[test]
    fn bl4639_return_refund_is_proportional_to_net_amounts() {
        let order = delivered_order();
        let widget_line = order.line_items[0].id;
        let rma = request_return(
            &order,
            order.tenant_id,
            vec![ReturnLine {
                order_line_id: widget_line,
                product_name: "Widget".to_string(),
                quantity: Decimal::from_str("4").unwrap(),
                reason: ReturnReason::Defective,
            }],
            Decimal::ZERO,
        )
        .expect("BL4639: delivered order accepts a return");
        // 4 of 10 units of a 500.00 line = 200.00 refund.
        assert_eq!(rma.refund_amount, Decimal::from_str("200.00").unwrap());
        assert_eq!(rma.status, ReturnStatus::Requested);
    }

    /// BL4639 row 62: the restocking fee is deducted but never drives the
    /// refund negative.
    #[test]
    fn bl4639_restocking_fee_deducted_not_below_zero() {
        let order = delivered_order();
        let gadget_line = order.line_items[1].id;
        let rma = request_return(
            &order,
            order.tenant_id,
            vec![ReturnLine {
                order_line_id: gadget_line,
                product_name: "Gadget".to_string(),
                quantity: Decimal::from_str("1").unwrap(),
                reason: ReturnReason::CustomerRemorse,
            }],
            Decimal::from_str("25.00").unwrap(),
        )
        .expect("BL4639: return with fee accepted");
        // 1 of 2 units of a 400.00 line = 200.00, minus 25.00 fee = 175.00.
        assert_eq!(rma.refund_amount, Decimal::from_str("175.00").unwrap());

        let over = request_return(
            &order,
            order.tenant_id,
            vec![ReturnLine {
                order_line_id: gadget_line,
                product_name: "Gadget".to_string(),
                quantity: Decimal::from_str("1").unwrap(),
                reason: ReturnReason::CustomerRemorse,
            }],
            Decimal::from_str("999.00").unwrap(),
        )
        .expect("BL4639: return accepted even with a large fee");
        assert_eq!(
            over.refund_amount,
            Decimal::ZERO,
            "BL4639: refund floors at zero"
        );
    }

    /// BL4639 row 62: returns are rejected against undelivered or cancelled
    /// orders, unknown lines and quantities beyond the ordered amount.
    #[test]
    fn bl4639_return_validation_rejects_invalid_requests() {
        let mut order = delivered_order();
        order.delivery_status = DeliveryStatus::Shipped;
        let err = request_return(&order, order.tenant_id, vec![], Decimal::ZERO)
            .expect_err("BL4639: undelivered order rejected");
        assert_eq!(err, ReturnError::OrderNotDelivered);

        let mut cancelled = delivered_order();
        cancelled.status = OrderStatus::Cancelled;
        let err = request_return(&cancelled, cancelled.tenant_id, vec![], Decimal::ZERO)
            .expect_err("BL4639: cancelled order rejected");
        assert_eq!(err, ReturnError::OrderCancelled);

        let good = delivered_order();
        let err = request_return(
            &good,
            good.tenant_id,
            vec![ReturnLine {
                order_line_id: Uuid::new_v4(),
                product_name: "Ghost".to_string(),
                quantity: Decimal::from_str("1").unwrap(),
                reason: ReturnReason::WrongItem,
            }],
            Decimal::ZERO,
        )
        .expect_err("BL4639: unknown line rejected");
        assert_eq!(err, ReturnError::UnknownLine);

        let over_err = request_return(
            &good,
            good.tenant_id,
            vec![ReturnLine {
                order_line_id: good.line_items[1].id,
                product_name: "Gadget".to_string(),
                quantity: Decimal::from_str("3").unwrap(),
                reason: ReturnReason::WrongItem,
            }],
            Decimal::ZERO,
        )
        .expect_err("BL4639: quantity above ordered amount rejected");
        assert_eq!(over_err, ReturnError::QuantityExceedsOrdered);
    }

    /// BL4639 row 62: the RMA lifecycle moves Requested -> Approved ->
    /// Received -> Refunded and rejects out-of-order transitions.
    #[test]
    fn bl4639_return_lifecycle_transitions() {
        let order = delivered_order();
        let mut rma = request_return(
            &order,
            order.tenant_id,
            vec![ReturnLine {
                order_line_id: order.line_items[0].id,
                product_name: "Widget".to_string(),
                quantity: Decimal::from_str("1").unwrap(),
                reason: ReturnReason::NotAsDescribed,
            }],
            Decimal::ZERO,
        )
        .unwrap();

        assert!(
            mark_received(&mut rma).is_err(),
            "BL4639: receive before approve rejected"
        );
        approve_return(&mut rma).unwrap();
        assert_eq!(rma.status, ReturnStatus::Approved);
        mark_received(&mut rma).unwrap();
        assert_eq!(rma.status, ReturnStatus::Received);
        mark_refunded(&mut rma).unwrap();
        assert_eq!(rma.status, ReturnStatus::Refunded);
    }
}
