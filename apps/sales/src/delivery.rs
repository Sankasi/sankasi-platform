//! BL4573: Delivery and shipment tracking for sales orders.
//!
//! Tracks delivery status (Pending → Processing → Shipped → Delivered) and
//! records shipment events (tracking number, location updates) per order.

use chrono::{DateTime, Utc};
use std::collections::HashMap;
use uuid::Uuid;

use crate::model::DeliveryStatus;

/// A recorded shipment event (tracking update).
#[derive(Debug, Clone)]
pub struct ShipmentEvent {
    pub event_type: String,
    pub location: String,
    pub timestamp: DateTime<Utc>,
}

/// In-memory delivery tracker. Production would persist via sqlx/jobs.
pub struct DeliveryTracker {
    statuses: HashMap<Uuid, DeliveryStatus>,
    tracking_numbers: HashMap<Uuid, String>,
    events: HashMap<Uuid, Vec<ShipmentEvent>>,
}

impl DeliveryTracker {
    pub fn new() -> Self {
        Self {
            statuses: HashMap::new(),
            tracking_numbers: HashMap::new(),
            events: HashMap::new(),
        }
    }

    /// Get the current delivery status for an order. Returns Pending if unknown.
    pub fn status(&self, order_id: Uuid) -> DeliveryStatus {
        self.statuses
            .get(&order_id)
            .cloned()
            .unwrap_or(DeliveryStatus::Pending)
    }

    /// Mark an order as processing (picked/packed).
    pub fn mark_processing(&mut self, order_id: Uuid) {
        self.statuses.insert(order_id, DeliveryStatus::Processing);
    }

    /// Mark an order as shipped with a tracking number.
    pub fn mark_shipped(&mut self, order_id: Uuid, tracking_number: String) {
        self.statuses.insert(order_id, DeliveryStatus::Shipped);
        self.tracking_numbers.insert(order_id, tracking_number);
    }

    /// Mark an order as delivered.
    pub fn mark_delivered(&mut self, order_id: Uuid) {
        self.statuses.insert(order_id, DeliveryStatus::Delivered);
    }

    /// Record a shipment event for an order.
    pub fn record_event(&mut self, order_id: Uuid, event: ShipmentEvent) {
        self.events.entry(order_id).or_default().push(event);
    }

    /// Get all recorded shipment events for an order.
    pub fn events(&self, order_id: Uuid) -> &[ShipmentEvent] {
        self.events
            .get(&order_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Get the tracking number for an order, if shipped.
    pub fn tracking_number(&self, order_id: Uuid) -> Option<&str> {
        self.tracking_numbers.get(&order_id).map(|s| s.as_str())
    }
}

impl Default for DeliveryTracker {
    fn default() -> Self {
        Self::new()
    }
}
