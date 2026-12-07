//! BL4573: Sales domain models — Quote, SalesOrder, line items, statuses.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::pricing::PricingCondition;

/// Status of a sales quote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteStatus {
    Draft,
    Sent,
    Accepted,
    Rejected,
    Expired,
}

/// Status of a confirmed sales order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Confirmed,
    Processing,
    Completed,
    Cancelled,
}

/// Delivery fulfillment status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    Processing,
    Shipped,
    Delivered,
}

/// Shipment tracking status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipmentStatus {
    NotShipped,
    InTransit,
    OutForDelivery,
    Delivered,
}

/// A line item on a quote.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteLineItem {
    pub id: Uuid,
    pub product_name: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    /// Pricing conditions applied to this line (list, discount, surcharge, …).
    pub conditions: Vec<PricingCondition>,
    /// Net amount after all conditions: quantity × unit_price adjusted by conditions.
    pub net_amount: Decimal,
}

/// A sales quote created from an Opportunity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub id: Uuid,
    /// The CRM Opportunity this quote was generated from.
    pub opportunity_id: Option<Uuid>,
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub status: QuoteStatus,
    pub valid_until: DateTime<Utc>,
    pub line_items: Vec<QuoteLineItem>,
    pub total_net: Decimal,
    pub tax_amount: Decimal,
    pub total_gross: Decimal,
    pub currency: String,
    pub created_at: DateTime<Utc>,
}

/// A line item on a sales order (mirrors QuoteLineItem structure).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderLineItem {
    pub id: Uuid,
    pub product_name: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub conditions: Vec<PricingCondition>,
    pub net_amount: Decimal,
}

/// A confirmed sales order converted from a quote.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalesOrder {
    pub id: Uuid,
    /// The source quote ID.
    pub quote_id: Option<Uuid>,
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub status: OrderStatus,
    pub line_items: Vec<OrderLineItem>,
    pub total_net: Decimal,
    pub tax_amount: Decimal,
    pub total_gross: Decimal,
    pub currency: String,
    pub delivery_status: DeliveryStatus,
    pub shipment_status: ShipmentStatus,
    pub created_at: DateTime<Utc>,
}
