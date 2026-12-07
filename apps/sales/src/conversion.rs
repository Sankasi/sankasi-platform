//! BL4573: Quote-to-order conversion — atomic transformation preserving
//! line items, pricing conditions, and totals.

use uuid::Uuid;

use crate::model::{
    DeliveryStatus, OrderLineItem, OrderStatus, Quote, QuoteStatus, SalesOrder, ShipmentStatus,
};

/// Result of a successful quote-to-order conversion.
#[derive(Debug, Clone)]
pub struct ConversionResult {
    /// The newly created sales order.
    pub order: SalesOrder,
    /// The ID of the source quote.
    pub source_quote_id: Uuid,
}

/// Errors that can occur during quote-to-order conversion.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ConversionError {
    #[error("quote must be in Accepted status to convert (current: {0:?})")]
    InvalidStatus(QuoteStatus),
}

/// Convert an accepted quote into a sales order. Panics if the quote is not
/// in Accepted status — use `try_quote_to_order` for a fallible version.
pub fn quote_to_order(quote: &Quote) -> ConversionResult {
    try_quote_to_order(quote).expect("BL4573: quote must be Accepted for conversion")
}

/// Fallible quote-to-order conversion. Returns an error if the quote is not
/// in Accepted status.
pub fn try_quote_to_order(quote: &Quote) -> Result<ConversionResult, ConversionError> {
    if quote.status != QuoteStatus::Accepted {
        return Err(ConversionError::InvalidStatus(quote.status.clone()));
    }

    let order_line_items: Vec<OrderLineItem> = quote
        .line_items
        .iter()
        .map(|qli| OrderLineItem {
            id: Uuid::new_v4(),
            product_name: qli.product_name.clone(),
            quantity: qli.quantity,
            unit_price: qli.unit_price,
            conditions: qli.conditions.clone(),
            net_amount: qli.net_amount,
        })
        .collect();

    let order = SalesOrder {
        id: Uuid::new_v4(),
        quote_id: Some(quote.id),
        account_id: quote.account_id,
        tenant_id: quote.tenant_id,
        status: OrderStatus::Confirmed,
        line_items: order_line_items,
        total_net: quote.total_net,
        tax_amount: quote.tax_amount,
        total_gross: quote.total_gross,
        currency: quote.currency.clone(),
        delivery_status: DeliveryStatus::Pending,
        shipment_status: ShipmentStatus::NotShipped,
        created_at: chrono::Utc::now(),
    };

    Ok(ConversionResult {
        order,
        source_quote_id: quote.id,
    })
}
