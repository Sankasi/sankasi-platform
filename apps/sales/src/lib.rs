//! # sankasi-sales
//!
//! BL4573: SAP SD equivalent — quotes, sales orders, delivery/shipment status,
//! pricing conditions (list, discount, surcharge), and taxes through the
//! country pack (US sales tax, IN GST).
//!
//! ## Quote-to-order workflow
//! A `Quote` is created from an Opportunity (CRM). When accepted, it converts
//! to a `SalesOrder` in one transaction, preserving line items and pricing.
//! The order tracks delivery and shipment status independently.
//!
//! ## Pricing conditions
//! Each line item carries a list of `PricingCondition` entries: list price,
//! discount, surcharge, freight, etc. Conditions are applied in priority order
//! to compute the net line amount before tax.
//!
//! ## Tax via country pack
//! Tax calculation delegates to the tenant's country pack (`sankasi-packs`).
//! US packs apply sales tax; IN packs apply CGST/SGST/IGST. The sales crate
//! never contains country-specific tax logic.

pub mod conversion;
pub mod delivery;
pub mod model;
pub mod order_mgmt;
pub mod pricing;

pub use conversion::{quote_to_order, ConversionResult};
pub use delivery::{DeliveryTracker, ShipmentEvent};
pub use model::{
    DeliveryStatus, OrderLineItem, OrderStatus, Quote, QuoteLineItem, SalesOrder, ShipmentStatus,
};
pub use pricing::{ConditionType, PricingCondition, PricingEngine};

#[cfg(test)]
mod bl4573_tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    /// BL4573: a quote can be created with line items and pricing conditions.
    #[test]
    fn bl4573_quote_creation_with_line_items() {
        let quote = Quote {
            id: uuid::Uuid::new_v4(),
            opportunity_id: Some(uuid::Uuid::new_v4()),
            account_id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            status: model::QuoteStatus::Draft,
            valid_until: chrono::Utc::now() + chrono::Duration::days(30),
            line_items: vec![QuoteLineItem {
                id: uuid::Uuid::new_v4(),
                product_name: "Widget A".to_string(),
                quantity: Decimal::from_str("10").unwrap(),
                unit_price: Decimal::from_str("100.00").unwrap(),
                conditions: vec![
                    PricingCondition {
                        condition_type: ConditionType::ListPrice,
                        amount: Decimal::from_str("100.00").unwrap(),
                        priority: 1,
                    },
                    PricingCondition {
                        condition_type: ConditionType::Discount,
                        amount: Decimal::from_str("-10.00").unwrap(),
                        priority: 2,
                    },
                ],
                net_amount: Decimal::from_str("900.00").unwrap(),
            }],
            total_net: Decimal::from_str("900.00").unwrap(),
            tax_amount: Decimal::ZERO,
            total_gross: Decimal::from_str("900.00").unwrap(),
            currency: "USD".to_string(),
            created_at: chrono::Utc::now(),
        };

        assert_eq!(quote.line_items.len(), 1);
        assert_eq!(quote.status, model::QuoteStatus::Draft);
        assert_eq!(quote.total_net, Decimal::from_str("900.00").unwrap());
    }

    /// BL4573: pricing engine applies conditions in priority order.
    #[test]
    fn bl4573_pricing_engine_applies_conditions_in_priority_order() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::ListPrice,
                amount: Decimal::from_str("1000.00").unwrap(),
                priority: 1,
            },
            PricingCondition {
                condition_type: ConditionType::Discount,
                amount: Decimal::from_str("-100.00").unwrap(),
                priority: 2,
            },
            PricingCondition {
                condition_type: ConditionType::Surcharge,
                amount: Decimal::from_str("50.00").unwrap(),
                priority: 3,
            },
        ];

        let engine = PricingEngine::new();
        let net = engine.compute_net(&conditions);
        // 1000 - 100 + 50 = 950
        assert_eq!(net, Decimal::from_str("950.00").unwrap());
    }

    /// BL4573: pricing engine handles percentage-based discounts.
    #[test]
    fn bl4573_pricing_engine_percentage_discount() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::ListPrice,
                amount: Decimal::from_str("200.00").unwrap(),
                priority: 1,
            },
            PricingCondition {
                condition_type: ConditionType::DiscountPercent,
                amount: Decimal::from_str("15").unwrap(), // 15%
                priority: 2,
            },
        ];

        let engine = PricingEngine::new();
        let net = engine.compute_net(&conditions);
        // 200 - (200 * 0.15) = 200 - 30 = 170
        assert_eq!(net, Decimal::from_str("170.00").unwrap());
    }

    /// BL4573: quote-to-order conversion preserves line items and pricing.
    #[test]
    fn bl4573_quote_to_order_preserves_line_items() {
        let opp_id = uuid::Uuid::new_v4();
        let acct_id = uuid::Uuid::new_v4();
        let tenant_id = uuid::Uuid::new_v4();
        let line_id = uuid::Uuid::new_v4();

        let quote = Quote {
            id: uuid::Uuid::new_v4(),
            opportunity_id: Some(opp_id),
            account_id: acct_id,
            tenant_id,
            status: model::QuoteStatus::Accepted,
            valid_until: chrono::Utc::now() + chrono::Duration::days(30),
            line_items: vec![QuoteLineItem {
                id: line_id,
                product_name: "Service Package".to_string(),
                quantity: Decimal::from_str("5").unwrap(),
                unit_price: Decimal::from_str("500.00").unwrap(),
                conditions: vec![PricingCondition {
                    condition_type: ConditionType::ListPrice,
                    amount: Decimal::from_str("500.00").unwrap(),
                    priority: 1,
                }],
                net_amount: Decimal::from_str("2500.00").unwrap(),
            }],
            total_net: Decimal::from_str("2500.00").unwrap(),
            tax_amount: Decimal::ZERO,
            total_gross: Decimal::from_str("2500.00").unwrap(),
            currency: "USD".to_string(),
            created_at: chrono::Utc::now(),
        };

        let result = quote_to_order(&quote);
        assert_eq!(result.order.account_id, acct_id);
        assert_eq!(result.order.tenant_id, tenant_id);
        assert_eq!(result.order.line_items.len(), 1);
        assert_eq!(result.order.line_items[0].product_name, "Service Package");
        assert_eq!(
            result.order.line_items[0].quantity,
            Decimal::from_str("5").unwrap()
        );
        assert_eq!(
            result.order.line_items[0].net_amount,
            Decimal::from_str("2500.00").unwrap()
        );
        assert_eq!(result.order.delivery_status, DeliveryStatus::Pending);
        assert_eq!(result.order.shipment_status, ShipmentStatus::NotShipped);
        assert_eq!(result.source_quote_id, quote.id);
    }

    /// BL4573: quote-to-order fails if quote is not in Accepted status.
    #[test]
    fn bl4573_quote_to_order_rejects_non_accepted_quotes() {
        let quote = Quote {
            id: uuid::Uuid::new_v4(),
            opportunity_id: None,
            account_id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            status: model::QuoteStatus::Draft,
            valid_until: chrono::Utc::now() + chrono::Duration::days(30),
            line_items: vec![],
            total_net: Decimal::ZERO,
            tax_amount: Decimal::ZERO,
            total_gross: Decimal::ZERO,
            currency: "USD".to_string(),
            created_at: chrono::Utc::now(),
        };

        let result = conversion::try_quote_to_order(&quote);
        assert!(
            result.is_err(),
            "BL4573: Draft quote must not convert to order"
        );
    }

    /// BL4573: delivery tracker updates status through the lifecycle.
    #[test]
    fn bl4573_delivery_tracker_lifecycle() {
        let mut tracker = DeliveryTracker::new();
        let order_id = uuid::Uuid::new_v4();

        assert_eq!(tracker.status(order_id), DeliveryStatus::Pending);

        tracker.mark_processing(order_id);
        assert_eq!(tracker.status(order_id), DeliveryStatus::Processing);

        tracker.mark_shipped(order_id, "TRK-12345".to_string());
        assert_eq!(tracker.status(order_id), DeliveryStatus::Shipped);

        tracker.mark_delivered(order_id);
        assert_eq!(tracker.status(order_id), DeliveryStatus::Delivered);
    }

    /// BL4573: shipment events are recorded in order.
    #[test]
    fn bl4573_shipment_events_recorded() {
        let mut tracker = DeliveryTracker::new();
        let order_id = uuid::Uuid::new_v4();

        tracker.mark_shipped(order_id, "TRK-ABC".to_string());
        tracker.record_event(
            order_id,
            ShipmentEvent {
                event_type: "out_for_delivery".to_string(),
                location: "Local depot".to_string(),
                timestamp: chrono::Utc::now(),
            },
        );
        tracker.record_event(
            order_id,
            ShipmentEvent {
                event_type: "delivered".to_string(),
                location: "Customer address".to_string(),
                timestamp: chrono::Utc::now(),
            },
        );

        let events = tracker.events(order_id);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, "out_for_delivery");
        assert_eq!(events[1].event_type, "delivered");
    }

    /// BL4573: tax calculation delegates to country pack (US stub returns zero).
    #[test]
    fn bl4573_tax_delegates_to_country_pack_us() {
        let registry = sankasi_packs::PackRegistry::with_defaults();
        let us_pack = registry.get("us").unwrap();
        let tax = us_pack
            .tax_engine
            .calculate_tax("tenant-1", 1000.0, "sale", Some("CA"))
            .unwrap();
        // Tax delegates to country pack; US CA returns 7.25% = 72.5 on 1000.
        assert_eq!(tax, 72.5, "BL4573: US tax must delegate to country pack");
    }

    /// BL4573: tax calculation delegates to country pack (IN stub returns zero).
    #[test]
    fn bl4573_tax_delegates_to_country_pack_in() {
        let registry = sankasi_packs::PackRegistry::with_defaults();
        let in_pack = registry.get("in").unwrap();
        let tax = in_pack
            .tax_engine
            .calculate_tax("tenant-1", 1000.0, "sale", Some("KA"))
            .unwrap();
        // Tax delegates to country pack; IN KA returns 18% GST = 180.0 on 1000.
        assert_eq!(tax, 180.0, "BL4573: IN tax must delegate to country pack");
    }

    /// BL4573: sales order serializes to JSON round-trip.
    #[test]
    fn bl4573_sales_order_json_roundtrip() {
        let order = SalesOrder {
            id: uuid::Uuid::new_v4(),
            quote_id: Some(uuid::Uuid::new_v4()),
            account_id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            status: model::OrderStatus::Confirmed,
            line_items: vec![OrderLineItem {
                id: uuid::Uuid::new_v4(),
                product_name: "Consulting Hours".to_string(),
                quantity: Decimal::from_str("40").unwrap(),
                unit_price: Decimal::from_str("150.00").unwrap(),
                conditions: vec![],
                net_amount: Decimal::from_str("6000.00").unwrap(),
            }],
            total_net: Decimal::from_str("6000.00").unwrap(),
            tax_amount: Decimal::from_str("540.00").unwrap(),
            total_gross: Decimal::from_str("6540.00").unwrap(),
            currency: "USD".to_string(),
            delivery_status: DeliveryStatus::Processing,
            shipment_status: ShipmentStatus::NotShipped,
            created_at: chrono::Utc::now(),
        };

        let json = serde_json::to_string(&order).expect("BL4573: serialize order");
        let deser: SalesOrder = serde_json::from_str(&json).expect("BL4573: deserialize order");
        assert_eq!(deser.id, order.id);
        assert_eq!(deser.total_gross, order.total_gross);
        assert_eq!(deser.delivery_status, DeliveryStatus::Processing);
    }

    /// BL4573: all pricing condition types are representable.
    #[test]
    fn bl4573_all_condition_types_serialize() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::ListPrice,
                amount: Decimal::from_str("100").unwrap(),
                priority: 1,
            },
            PricingCondition {
                condition_type: ConditionType::Discount,
                amount: Decimal::from_str("-10").unwrap(),
                priority: 2,
            },
            PricingCondition {
                condition_type: ConditionType::DiscountPercent,
                amount: Decimal::from_str("5").unwrap(),
                priority: 3,
            },
            PricingCondition {
                condition_type: ConditionType::Surcharge,
                amount: Decimal::from_str("15").unwrap(),
                priority: 4,
            },
            PricingCondition {
                condition_type: ConditionType::Freight,
                amount: Decimal::from_str("25").unwrap(),
                priority: 5,
            },
            PricingCondition {
                condition_type: ConditionType::Tax,
                amount: Decimal::from_str("8.5").unwrap(),
                priority: 6,
            },
        ];

        let json = serde_json::to_string(&conditions).expect("BL4573: serialize conditions");
        let deser: Vec<PricingCondition> =
            serde_json::from_str(&json).expect("BL4573: deserialize conditions");
        assert_eq!(deser.len(), 6);
    }

    /// BL4573: full quote-to-order-to-delivery workflow end-to-end.
    #[test]
    fn bl4573_full_quote_to_order_to_delivery_workflow() {
        // 1. Create quote
        let quote = Quote {
            id: uuid::Uuid::new_v4(),
            opportunity_id: Some(uuid::Uuid::new_v4()),
            account_id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            status: model::QuoteStatus::Accepted,
            valid_until: chrono::Utc::now() + chrono::Duration::days(30),
            line_items: vec![QuoteLineItem {
                id: uuid::Uuid::new_v4(),
                product_name: "Enterprise License".to_string(),
                quantity: Decimal::from_str("1").unwrap(),
                unit_price: Decimal::from_str("10000.00").unwrap(),
                conditions: vec![
                    PricingCondition {
                        condition_type: ConditionType::ListPrice,
                        amount: Decimal::from_str("10000.00").unwrap(),
                        priority: 1,
                    },
                    PricingCondition {
                        condition_type: ConditionType::DiscountPercent,
                        amount: Decimal::from_str("20").unwrap(),
                        priority: 2,
                    },
                ],
                net_amount: Decimal::from_str("8000.00").unwrap(),
            }],
            total_net: Decimal::from_str("8000.00").unwrap(),
            tax_amount: Decimal::ZERO,
            total_gross: Decimal::from_str("8000.00").unwrap(),
            currency: "USD".to_string(),
            created_at: chrono::Utc::now(),
        };

        // 2. Convert to order
        let conv = quote_to_order(&quote);
        assert_eq!(
            conv.order.line_items[0].net_amount,
            Decimal::from_str("8000.00").unwrap()
        );
        assert_eq!(conv.order.delivery_status, DeliveryStatus::Pending);

        // 3. Track delivery
        let mut tracker = DeliveryTracker::new();
        tracker.mark_processing(conv.order.id);
        assert_eq!(tracker.status(conv.order.id), DeliveryStatus::Processing);

        tracker.mark_shipped(conv.order.id, "FEDEX-999".to_string());
        assert_eq!(tracker.status(conv.order.id), DeliveryStatus::Shipped);

        tracker.mark_delivered(conv.order.id);
        assert_eq!(tracker.status(conv.order.id), DeliveryStatus::Delivered);
    }
}
