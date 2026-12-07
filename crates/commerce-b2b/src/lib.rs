//! # sankasi-commerce-b2b
//!
//! B2B storefront commerce for the Sankasi Platform (BL4595).
//!
//! Catalogue built from price books, customer-specific pricing overrides,
//! shopping cart, and checkout that creates a `SalesOrder` (BL4573) with
//! tax computed via the country pack.
//!
//! See `docs/specs/commerce-b2b.md` for the full specification.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the B2B commerce subsystem.
#[derive(Debug, thiserror::Error)]
pub enum CommerceError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("catalogue item {id} not found")]
    ItemNotFound { id: Uuid },
    #[error("price book {id} not found")]
    PriceBookNotFound { id: Uuid },
    #[error("cart {id} not found")]
    CartNotFound { id: Uuid },
    #[error("no price available for item {item_id} and account {account_id}")]
    NoPriceAvailable { item_id: Uuid, account_id: Uuid },
    #[error("cart is empty")]
    EmptyCart,
    #[error("cart already checked out")]
    CartAlreadyCheckedOut,
}

pub type Result<T> = std::result::Result<T, CommerceError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// A catalogue item available for purchase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogueItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub unit_of_measure: String,
    pub category: Option<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

/// A price book containing pricing entries for catalogue items.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceBook {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub currency: String,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

/// A pricing entry within a price book.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceBookEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub price_book_id: Uuid,
    pub catalogue_item_id: Uuid,
    pub unit_price: Decimal,
    pub min_quantity: Decimal,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
}

/// A customer-specific price override.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomerPrice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub catalogue_item_id: Uuid,
    pub unit_price: Decimal,
    pub min_quantity: Decimal,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
}

/// Cart status lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CartStatus {
    Active,
    CheckedOut,
    Abandoned,
}

/// A shopping cart for an account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cart {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub status: CartStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A line item in a shopping cart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartLine {
    pub id: Uuid,
    pub cart_id: Uuid,
    pub catalogue_item_id: Uuid,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub line_net: Decimal,
}

/// Trait for tax computation delegated to the country pack.
/// The commerce crate never contains country-specific tax logic.
pub trait TaxCalculator {
    /// Compute tax for each line item. Returns per-line tax amounts
    /// in the same order as the input lines.
    fn compute_taxes(
        &self,
        tenant_id: Uuid,
        ship_to_country: &str,
        lines: &[(String, Decimal, Decimal)], // (sku, quantity, net_amount)
    ) -> Vec<Decimal>;
}

/// A no-op tax calculator for testing (returns zero tax).
pub struct ZeroTaxCalculator;

impl TaxCalculator for ZeroTaxCalculator {
    fn compute_taxes(
        &self,
        _tenant_id: Uuid,
        _ship_to_country: &str,
        lines: &[(String, Decimal, Decimal)],
    ) -> Vec<Decimal> {
        vec![Decimal::ZERO; lines.len()]
    }
}

// ---------------------------------------------------------------------------
// In-memory store
// ---------------------------------------------------------------------------

/// In-memory B2B commerce store for testing and library-level operations.
#[derive(Debug, Default)]
pub struct CommerceStore {
    pub catalogue_items: Vec<CatalogueItem>,
    pub price_books: Vec<PriceBook>,
    pub price_book_entries: Vec<PriceBookEntry>,
    pub customer_prices: Vec<CustomerPrice>,
    pub carts: Vec<Cart>,
    pub cart_lines: Vec<CartLine>,
    /// Account → price book assignments (account_id → Vec<price_book_id>).
    pub account_price_books: Vec<(Uuid, Vec<Uuid>)>,
}

impl CommerceStore {
    pub fn new() -> Self {
        Self::default()
    }

    // -- Catalogue --

    pub fn create_catalogue_item(&mut self, item: CatalogueItem) -> &CatalogueItem {
        self.catalogue_items.push(item);
        self.catalogue_items.last().unwrap()
    }

    pub fn get_catalogue_item(&self, id: Uuid) -> Option<&CatalogueItem> {
        self.catalogue_items.iter().find(|i| i.id == id)
    }

    pub fn list_active_catalogue(
        &self,
        tenant_id: Uuid,
        category_filter: Option<&str>,
    ) -> Vec<&CatalogueItem> {
        self.catalogue_items
            .iter()
            .filter(|i| {
                i.tenant_id == tenant_id
                    && i.active
                    && category_filter.is_none_or(|c| i.category.as_deref() == Some(c))
            })
            .collect()
    }

    // -- Price Books --

    pub fn create_price_book(&mut self, pb: PriceBook) -> &PriceBook {
        self.price_books.push(pb);
        self.price_books.last().unwrap()
    }

    pub fn add_price_book_entry(&mut self, entry: PriceBookEntry) -> &PriceBookEntry {
        self.price_book_entries.push(entry);
        self.price_book_entries.last().unwrap()
    }

    pub fn assign_price_book_to_account(&mut self, account_id: Uuid, price_book_id: Uuid) {
        if let Some((_, books)) = self
            .account_price_books
            .iter_mut()
            .find(|(aid, _)| *aid == account_id)
        {
            if !books.contains(&price_book_id) {
                books.push(price_book_id);
            }
        } else {
            self.account_price_books
                .push((account_id, vec![price_book_id]));
        }
    }

    // -- Customer Prices --

    pub fn set_customer_price(&mut self, cp: CustomerPrice) -> &CustomerPrice {
        self.customer_prices.push(cp);
        self.customer_prices.last().unwrap()
    }

    pub fn list_customer_prices(&self, account_id: Uuid) -> Vec<&CustomerPrice> {
        self.customer_prices
            .iter()
            .filter(|cp| cp.account_id == account_id)
            .collect()
    }

    // -- Price Resolution --

    /// Resolve the effective unit price for an account + item + quantity.
    /// Priority: customer-specific override > price book entry (lowest across books).
    pub fn resolve_price(
        &self,
        account_id: Uuid,
        catalogue_item_id: Uuid,
        quantity: Decimal,
        now: DateTime<Utc>,
    ) -> Result<(Decimal, String)> {
        // 1. Check customer-specific prices first
        let customer_match = self
            .customer_prices
            .iter()
            .filter(|cp| {
                cp.account_id == account_id
                    && cp.catalogue_item_id == catalogue_item_id
                    && cp.min_quantity <= quantity
                    && cp.valid_from.is_none_or(|f| now >= f)
                    && cp.valid_until.is_none_or(|u| now <= u)
            })
            .max_by_key(|cp| cp.min_quantity);

        if let Some(cp) = customer_match {
            // Find currency from any price book entry for this item
            let currency = self
                .price_book_entries
                .iter()
                .find(|e| e.catalogue_item_id == catalogue_item_id)
                .and_then(|e| {
                    self.price_books
                        .iter()
                        .find(|pb| pb.id == e.price_book_id)
                        .map(|pb| pb.currency.clone())
                })
                .unwrap_or_else(|| "USD".to_string());
            return Ok((cp.unit_price, currency));
        }

        // 2. Check price book entries for assigned books
        let assigned_books = self
            .account_price_books
            .iter()
            .find(|(aid, _)| *aid == account_id)
            .map(|(_, books)| books.as_slice())
            .unwrap_or(&[]);

        let mut best_price: Option<Decimal> = None;
        let mut best_currency = "USD".to_string();

        for pb_id in assigned_books {
            let entries: Vec<&PriceBookEntry> = self
                .price_book_entries
                .iter()
                .filter(|e| {
                    e.price_book_id == *pb_id
                        && e.catalogue_item_id == catalogue_item_id
                        && e.min_quantity <= quantity
                        && e.valid_from.is_none_or(|f| now >= f)
                        && e.valid_until.is_none_or(|u| now <= u)
                })
                .collect();

            // Pick the entry with the highest min_quantity ≤ requested quantity (best tier match)
            if let Some(best_entry) = entries.iter().max_by_key(|e| e.min_quantity) {
                let price = best_entry.unit_price;
                if best_price.is_none_or(|bp| price < bp) {
                    best_price = Some(price);
                    best_currency = self
                        .price_books
                        .iter()
                        .find(|pb| pb.id == *pb_id)
                        .map(|pb| pb.currency.clone())
                        .unwrap_or_else(|| "USD".to_string());
                }
            }
        }

        if let Some(price) = best_price {
            return Ok((price, best_currency));
        }

        Err(CommerceError::NoPriceAvailable {
            item_id: catalogue_item_id,
            account_id,
        })
    }

    // -- Cart --

    pub fn get_or_create_cart(&mut self, tenant_id: Uuid, account_id: Uuid) -> &Cart {
        if let Some(cart) = self.carts.iter().find(|c| {
            c.tenant_id == tenant_id && c.account_id == account_id && c.status == CartStatus::Active
        }) {
            let id = cart.id;
            return self.carts.iter().find(|c| c.id == id).unwrap();
        }

        let now = Utc::now();
        self.carts.push(Cart {
            id: Uuid::new_v4(),
            tenant_id,
            account_id,
            status: CartStatus::Active,
            created_at: now,
            updated_at: now,
        });
        self.carts.last().unwrap()
    }

    pub fn add_cart_line(
        &mut self,
        cart_id: Uuid,
        catalogue_item_id: Uuid,
        quantity: Decimal,
        unit_price: Decimal,
    ) -> Result<&CartLine> {
        let cart = self
            .carts
            .iter()
            .find(|c| c.id == cart_id)
            .ok_or(CommerceError::CartNotFound { id: cart_id })?;

        if cart.status != CartStatus::Active {
            return Err(CommerceError::CartAlreadyCheckedOut);
        }

        let line_net = quantity * unit_price;
        self.cart_lines.push(CartLine {
            id: Uuid::new_v4(),
            cart_id,
            catalogue_item_id,
            quantity,
            unit_price,
            line_net,
        });

        // Update cart timestamp
        if let Some(cart) = self.carts.iter_mut().find(|c| c.id == cart_id) {
            cart.updated_at = Utc::now();
        }

        Ok(self.cart_lines.last().unwrap())
    }

    pub fn update_cart_line_quantity(
        &mut self,
        cart_id: Uuid,
        line_id: Uuid,
        new_quantity: Decimal,
    ) -> Result<()> {
        let line = self
            .cart_lines
            .iter_mut()
            .find(|l| l.id == line_id && l.cart_id == cart_id)
            .ok_or(CommerceError::Validation(format!(
                "line {} not found in cart {}",
                line_id, cart_id
            )))?;

        line.quantity = new_quantity;
        line.line_net = new_quantity * line.unit_price;

        if let Some(cart) = self.carts.iter_mut().find(|c| c.id == cart_id) {
            cart.updated_at = Utc::now();
        }

        Ok(())
    }

    pub fn remove_cart_line(&mut self, cart_id: Uuid, line_id: Uuid) -> Result<()> {
        let before = self.cart_lines.len();
        self.cart_lines
            .retain(|l| !(l.id == line_id && l.cart_id == cart_id));

        if self.cart_lines.len() == before {
            return Err(CommerceError::Validation(format!(
                "line {} not found in cart {}",
                line_id, cart_id
            )));
        }

        if let Some(cart) = self.carts.iter_mut().find(|c| c.id == cart_id) {
            cart.updated_at = Utc::now();
        }

        Ok(())
    }

    pub fn cart_lines(&self, cart_id: Uuid) -> Vec<&CartLine> {
        self.cart_lines
            .iter()
            .filter(|l| l.cart_id == cart_id)
            .collect()
    }

    pub fn cart_subtotal(&self, cart_id: Uuid) -> Decimal {
        self.cart_lines
            .iter()
            .filter(|l| l.cart_id == cart_id)
            .map(|l| l.line_net)
            .sum()
    }

    // -- Checkout --

    /// Convert an active cart into a SalesOrder, computing tax via the provided
    /// tax calculator. Returns the created SalesOrder.
    pub fn checkout(
        &mut self,
        cart_id: Uuid,
        tax_calc: &dyn TaxCalculator,
        ship_to_country: &str,
    ) -> Result<sankasi_sales::SalesOrder> {
        let cart = self
            .carts
            .iter()
            .find(|c| c.id == cart_id)
            .ok_or(CommerceError::CartNotFound { id: cart_id })?
            .clone();

        if cart.status != CartStatus::Active {
            return Err(CommerceError::CartAlreadyCheckedOut);
        }

        let lines: Vec<&CartLine> = self.cart_lines(cart_id);
        if lines.is_empty() {
            return Err(CommerceError::EmptyCart);
        }

        // Build tax input: (sku, quantity, net_amount)
        let tax_input: Vec<(String, Decimal, Decimal)> = lines
            .iter()
            .map(|l| {
                let sku = self
                    .catalogue_items
                    .iter()
                    .find(|i| i.id == l.catalogue_item_id)
                    .map(|i| i.sku.clone())
                    .unwrap_or_default();
                (sku, l.quantity, l.line_net)
            })
            .collect();

        let taxes = tax_calc.compute_taxes(cart.tenant_id, ship_to_country, &tax_input);

        let total_net: Decimal = lines.iter().map(|l| l.line_net).sum();
        let total_tax: Decimal = taxes.iter().copied().sum();
        let total_gross = total_net + total_tax;

        // Determine currency from first line's resolved price context
        let currency = lines
            .first()
            .and_then(|l| {
                self.price_book_entries
                    .iter()
                    .find(|e| e.catalogue_item_id == l.catalogue_item_id)
                    .and_then(|e| {
                        self.price_books
                            .iter()
                            .find(|pb| pb.id == e.price_book_id)
                            .map(|pb| pb.currency.clone())
                    })
            })
            .unwrap_or_else(|| "USD".to_string());

        let order_lines: Vec<sankasi_sales::OrderLineItem> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let product_name = self
                    .catalogue_items
                    .iter()
                    .find(|ci| ci.id == l.catalogue_item_id)
                    .map(|ci| ci.name.clone())
                    .unwrap_or_else(|| "Unknown".to_string());

                sankasi_sales::OrderLineItem {
                    id: Uuid::new_v4(),
                    product_name,
                    quantity: l.quantity,
                    unit_price: l.unit_price,
                    conditions: vec![
                        sankasi_sales::PricingCondition {
                            condition_type: sankasi_sales::ConditionType::ListPrice,
                            amount: l.unit_price,
                            priority: 1,
                        },
                        sankasi_sales::PricingCondition {
                            condition_type: sankasi_sales::ConditionType::Tax,
                            amount: if !taxes.is_empty() {
                                taxes[i] / l.quantity
                            } else {
                                Decimal::ZERO
                            },
                            priority: 100,
                        },
                    ],
                    net_amount: l.line_net,
                }
            })
            .collect();

        let order = sankasi_sales::SalesOrder {
            id: Uuid::new_v4(),
            quote_id: None,
            account_id: cart.account_id,
            tenant_id: cart.tenant_id,
            status: sankasi_sales::OrderStatus::Confirmed,
            line_items: order_lines,
            total_net,
            tax_amount: total_tax,
            total_gross,
            currency,
            delivery_status: sankasi_sales::DeliveryStatus::Pending,
            shipment_status: sankasi_sales::ShipmentStatus::NotShipped,
            created_at: Utc::now(),
        };

        // Mark cart as checked out
        if let Some(c) = self.carts.iter_mut().find(|c| c.id == cart_id) {
            c.status = CartStatus::CheckedOut;
            c.updated_at = Utc::now();
        }

        Ok(order)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ===========================================================================
// BL4639: M4 Salesforce — Order Management, Payment Gateway
// Extends sankasi-commerce-b2b with COVERAGE rows 62, 63.
// ===========================================================================

/// BL4639 row 62: Fulfilment order status lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FulfilmentStatus {
    Pending,
    Picking,
    Packed,
    Shipped,
    Delivered,
    Returned,
}

impl FulfilmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Picking => "picking",
            Self::Packed => "packed",
            Self::Shipped => "shipped",
            Self::Delivered => "delivered",
            Self::Returned => "returned",
        }
    }

    /// Valid state transitions for fulfilment orders.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Pending, Self::Picking)
                | (Self::Picking, Self::Packed)
                | (Self::Packed, Self::Shipped)
                | (Self::Shipped, Self::Delivered)
                | (Self::Delivered, Self::Returned)
                | (Self::Shipped, Self::Returned)
        )
    }
}

/// BL4639 row 62: A fulfilment order tracking shipment and returns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FulfilmentOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sales_order_id: Uuid,
    pub status: FulfilmentStatus,
    pub tracking_number: Option<String>,
    pub return_reason: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl FulfilmentOrder {
    /// Transition to a new status, validating the state machine.
    pub fn transition(&mut self, new_status: FulfilmentStatus) -> Result<()> {
        if !self.status.can_transition_to(new_status) {
            return Err(CommerceError::Validation(format!(
                "cannot transition from {} to {}",
                self.status.as_str(),
                new_status.as_str()
            )));
        }
        self.status = new_status;
        Ok(())
    }

    /// Initiate a return with a reason. Only valid from Delivered or Shipped.
    pub fn initiate_return(&mut self, reason: String) -> Result<()> {
        if self.status != FulfilmentStatus::Delivered && self.status != FulfilmentStatus::Shipped {
            return Err(CommerceError::Validation(format!(
                "cannot return from status {}",
                self.status.as_str()
            )));
        }
        self.return_reason = Some(reason);
        self.status = FulfilmentStatus::Returned;
        Ok(())
    }
}

/// BL4639 row 63: Payment gateway type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentGateway {
    Stripe,
    Adyen,
    Paypal,
    Mock,
}

/// BL4639 row 63: Payment transaction status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentStatus {
    Pending,
    Authorized,
    Captured,
    Refunded,
    Failed,
}

impl PaymentStatus {
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Pending, Self::Authorized)
                | (Self::Authorized, Self::Captured)
                | (Self::Captured, Self::Refunded)
                | (Self::Pending, Self::Failed)
                | (Self::Authorized, Self::Failed)
        )
    }
}

/// BL4639 row 63: A payment transaction through a gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentTransaction {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_id: Uuid,
    pub gateway: PaymentGateway,
    pub amount: rust_decimal::Decimal,
    pub currency: String,
    pub status: PaymentStatus,
    pub gateway_ref: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl PaymentTransaction {
    /// Process authorization through the gateway.
    pub fn authorize(&mut self) -> Result<()> {
        if !self.status.can_transition_to(PaymentStatus::Authorized) {
            return Err(CommerceError::Validation(format!(
                "cannot authorize from status {:?}",
                self.status
            )));
        }
        self.status = PaymentStatus::Authorized;
        self.gateway_ref = Some(format!("gw-{}", self.id));
        Ok(())
    }

    /// Capture an authorized payment.
    pub fn capture(&mut self) -> Result<()> {
        if !self.status.can_transition_to(PaymentStatus::Captured) {
            return Err(CommerceError::Validation(format!(
                "cannot capture from status {:?}",
                self.status
            )));
        }
        self.status = PaymentStatus::Captured;
        Ok(())
    }

    /// Refund a captured payment.
    pub fn refund(&mut self) -> Result<()> {
        if !self.status.can_transition_to(PaymentStatus::Refunded) {
            return Err(CommerceError::Validation(format!(
                "cannot refund from status {:?}",
                self.status
            )));
        }
        self.status = PaymentStatus::Refunded;
        Ok(())
    }
}
#[cfg(test)]
mod bl4595_tests {
    use super::*;
    use chrono::TimeZone;

    fn tenant() -> Uuid {
        Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap()
    }

    fn account() -> Uuid {
        Uuid::parse_str("33333333-3333-3333-3333-333333333333").unwrap()
    }

    fn make_item(sku: &str, name: &str, category: Option<&str>) -> CatalogueItem {
        CatalogueItem {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            sku: sku.into(),
            name: name.into(),
            description: None,
            unit_of_measure: "ea".into(),
            category: category.map(|c| c.into()),
            active: true,
            created_at: Utc::now(),
        }
    }

    fn make_price_book(name: &str, currency: &str) -> PriceBook {
        PriceBook {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: name.into(),
            currency: currency.into(),
            active: true,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn bl4595_create_catalogue_item() {
        let mut store = CommerceStore::new();
        let item = make_item("WIDGET-A", "Widget A", Some("widgets"));
        let id = item.id;
        store.create_catalogue_item(item);
        let found = store.get_catalogue_item(id);
        assert!(found.is_some());
        assert_eq!(found.unwrap().sku, "WIDGET-A");
    }

    #[test]
    fn bl4595_create_price_book() {
        let mut store = CommerceStore::new();
        let pb = make_price_book("Standard", "USD");
        let pb_id = pb.id;
        store.create_price_book(pb);

        let item = make_item("WIDGET-A", "Widget A", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        let entry = PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2), // 100.00
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        };
        store.add_price_book_entry(entry);

        store.assign_price_book_to_account(account(), pb_id);

        let (price, currency) = store
            .resolve_price(account(), item_id, Decimal::ONE, Utc::now())
            .unwrap();
        assert_eq!(price, Decimal::new(10000, 2));
        assert_eq!(currency, "USD");
    }

    #[test]
    fn bl4595_price_book_entry_tiers() {
        let mut store = CommerceStore::new();
        let pb = make_price_book("Standard", "USD");
        let pb_id = pb.id;
        store.create_price_book(pb);

        let item = make_item("BULK-ITEM", "Bulk Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        // Tier 1: 1+ units at $100
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        // Tier 2: 10+ units at $80
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(8000, 2),
            min_quantity: Decimal::new(10, 0),
            valid_from: None,
            valid_until: None,
        });

        store.assign_price_book_to_account(account(), pb_id);
        let now = Utc::now();

        // 5 units → tier 1 price ($100)
        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::new(5, 0), now)
            .unwrap();
        assert_eq!(price, Decimal::new(10000, 2));

        // 10 units → tier 2 price ($80)
        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::new(10, 0), now)
            .unwrap();
        assert_eq!(price, Decimal::new(8000, 2));

        // 50 units → tier 2 price ($80)
        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::new(50, 0), now)
            .unwrap();
        assert_eq!(price, Decimal::new(8000, 2));
    }

    #[test]
    fn bl4595_customer_price_override() {
        let mut store = CommerceStore::new();
        let pb = make_price_book("Standard", "USD");
        let pb_id = pb.id;
        store.create_price_book(pb);

        let item = make_item("VIP-ITEM", "VIP Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        // Standard price: $100
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        store.assign_price_book_to_account(account(), pb_id);

        // Customer override: $75
        store.set_customer_price(CustomerPrice {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            account_id: account(),
            catalogue_item_id: item_id,
            unit_price: Decimal::new(7500, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::ONE, Utc::now())
            .unwrap();
        assert_eq!(price, Decimal::new(7500, 2), "Customer override should win");
    }

    #[test]
    fn bl4595_customer_price_tier() {
        let mut store = CommerceStore::new();
        let item = make_item("TIERED-VIP", "Tiered VIP", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        // Customer tier 1: 1+ at $90
        store.set_customer_price(CustomerPrice {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            account_id: account(),
            catalogue_item_id: item_id,
            unit_price: Decimal::new(9000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        // Customer tier 2: 20+ at $70
        store.set_customer_price(CustomerPrice {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            account_id: account(),
            catalogue_item_id: item_id,
            unit_price: Decimal::new(7000, 2),
            min_quantity: Decimal::new(20, 0),
            valid_from: None,
            valid_until: None,
        });

        let now = Utc::now();

        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::new(5, 0), now)
            .unwrap();
        assert_eq!(price, Decimal::new(9000, 2));

        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::new(20, 0), now)
            .unwrap();
        assert_eq!(price, Decimal::new(7000, 2));
    }

    #[test]
    fn bl4595_resolve_price_no_match() {
        let store = CommerceStore::new();
        let item_id = Uuid::new_v4();
        let result = store.resolve_price(account(), item_id, Decimal::ONE, Utc::now());
        assert!(result.is_err());
    }

    #[test]
    fn bl4595_cart_add_line() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("CART-ITEM", "Cart Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        let line = store
            .add_cart_line(cart_id, item_id, Decimal::new(3, 0), Decimal::new(5000, 2))
            .unwrap();
        assert_eq!(line.quantity, Decimal::new(3, 0));
        assert_eq!(line.line_net, Decimal::new(15000, 2));
    }

    #[test]
    fn bl4595_cart_update_quantity() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("UPD-ITEM", "Update Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        let line = store
            .add_cart_line(cart_id, item_id, Decimal::new(2, 0), Decimal::new(10000, 2))
            .unwrap();
        let line_id = line.id;

        store
            .update_cart_line_quantity(cart_id, line_id, Decimal::new(5, 0))
            .unwrap();

        let lines = store.cart_lines(cart_id);
        assert_eq!(lines[0].quantity, Decimal::new(5, 0));
        assert_eq!(lines[0].line_net, Decimal::new(50000, 2));
    }

    #[test]
    fn bl4595_cart_remove_line() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("RM-ITEM", "Remove Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        let line = store
            .add_cart_line(cart_id, item_id, Decimal::ONE, Decimal::new(10000, 2))
            .unwrap();
        let line_id = line.id;

        store.remove_cart_line(cart_id, line_id).unwrap();
        assert!(store.cart_lines(cart_id).is_empty());
    }

    #[test]
    fn bl4595_cart_totals() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item1 = make_item("TOT-1", "Total Item 1", None);
        let item1_id = item1.id;
        let item2 = make_item("TOT-2", "Total Item 2", None);
        let item2_id = item2.id;
        store.create_catalogue_item(item1);
        store.create_catalogue_item(item2);

        store
            .add_cart_line(
                cart_id,
                item1_id,
                Decimal::new(2, 0),
                Decimal::new(10000, 2),
            )
            .unwrap();
        store
            .add_cart_line(cart_id, item2_id, Decimal::new(3, 0), Decimal::new(5000, 2))
            .unwrap();

        // 2 × 100 + 3 × 50 = 350
        assert_eq!(store.cart_subtotal(cart_id), Decimal::new(35000, 2));
    }

    #[test]
    fn bl4595_checkout_creates_sales_order() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("CO-ITEM", "Checkout Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        store
            .add_cart_line(cart_id, item_id, Decimal::new(2, 0), Decimal::new(10000, 2))
            .unwrap();

        let order = store.checkout(cart_id, &ZeroTaxCalculator, "US").unwrap();
        assert_eq!(order.status, sankasi_sales::OrderStatus::Confirmed);
        assert_eq!(order.line_items.len(), 1);
        assert_eq!(order.total_net, Decimal::new(20000, 2));
        assert_eq!(order.tax_amount, Decimal::ZERO);
        assert_eq!(order.total_gross, Decimal::new(20000, 2));
    }

    #[test]
    fn bl4595_checkout_tax_delegation() {
        struct TenPercentTax;
        impl TaxCalculator for TenPercentTax {
            fn compute_taxes(
                &self,
                _tenant_id: Uuid,
                _country: &str,
                lines: &[(String, Decimal, Decimal)],
            ) -> Vec<Decimal> {
                lines
                    .iter()
                    .map(|(_, _, net)| *net * Decimal::new(10, 2))
                    .collect()
            }
        }

        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("TAX-ITEM", "Tax Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        store
            .add_cart_line(cart_id, item_id, Decimal::new(1, 0), Decimal::new(10000, 2))
            .unwrap();

        let order = store.checkout(cart_id, &TenPercentTax, "US").unwrap();
        assert_eq!(order.total_net, Decimal::new(10000, 2));
        assert_eq!(order.tax_amount, Decimal::new(1000, 2)); // 10% of 100
        assert_eq!(order.total_gross, Decimal::new(11000, 2));
    }

    #[test]
    fn bl4595_checkout_clears_cart() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("CLR-ITEM", "Clear Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        store
            .add_cart_line(cart_id, item_id, Decimal::ONE, Decimal::new(10000, 2))
            .unwrap();

        store.checkout(cart_id, &ZeroTaxCalculator, "US").unwrap();

        let cart_ref = store.carts.iter().find(|c| c.id == cart_id).unwrap();
        assert_eq!(cart_ref.status, CartStatus::CheckedOut);
    }

    #[test]
    fn bl4595_empty_cart_checkout_rejected() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let result = store.checkout(cart_id, &ZeroTaxCalculator, "US");
        assert!(result.is_err());
    }

    #[test]
    fn bl4595_multiple_price_books_lowest_wins() {
        let mut store = CommerceStore::new();

        let pb_std = make_price_book("Standard", "USD");
        let pb_std_id = pb_std.id;
        let pb_vip = make_price_book("VIP", "USD");
        let pb_vip_id = pb_vip.id;
        store.create_price_book(pb_std);
        store.create_price_book(pb_vip);

        let item = make_item("MULTI-PB", "Multi PB Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        // Standard: $100
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_std_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        // VIP: $80
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_vip_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(8000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        store.assign_price_book_to_account(account(), pb_std_id);
        store.assign_price_book_to_account(account(), pb_vip_id);

        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::ONE, Utc::now())
            .unwrap();
        assert_eq!(
            price,
            Decimal::new(8000, 2),
            "Lowest price across books should win"
        );
    }

    #[test]
    fn bl4595_expired_price_excluded() {
        let mut store = CommerceStore::new();
        let pb = make_price_book("Standard", "USD");
        let pb_id = pb.id;
        store.create_price_book(pb);

        let item = make_item("EXP-ITEM", "Expired Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        // Expired entry
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(5000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: Some(Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap()),
        });

        // Active entry
        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        store.assign_price_book_to_account(account(), pb_id);

        let (price, _) = store
            .resolve_price(account(), item_id, Decimal::ONE, Utc::now())
            .unwrap();
        assert_eq!(
            price,
            Decimal::new(10000, 2),
            "Expired entry should be skipped"
        );
    }

    #[test]
    fn bl4595_currency_propagation() {
        let mut store = CommerceStore::new();
        let pb = make_price_book("EUR Book", "EUR");
        let pb_id = pb.id;
        store.create_price_book(pb);

        let item = make_item("EUR-ITEM", "EUR Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        store.add_price_book_entry(PriceBookEntry {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            price_book_id: pb_id,
            catalogue_item_id: item_id,
            unit_price: Decimal::new(10000, 2),
            min_quantity: Decimal::ONE,
            valid_from: None,
            valid_until: None,
        });

        store.assign_price_book_to_account(account(), pb_id);

        let (_, currency) = store
            .resolve_price(account(), item_id, Decimal::ONE, Utc::now())
            .unwrap();
        assert_eq!(currency, "EUR");
    }

    #[test]
    fn bl4595_catalogue_filter_by_category() {
        let mut store = CommerceStore::new();
        store.create_catalogue_item(make_item("W1", "Widget 1", Some("widgets")));
        store.create_catalogue_item(make_item("W2", "Widget 2", Some("widgets")));
        store.create_catalogue_item(make_item("G1", "Gadget 1", Some("gadgets")));

        let widgets = store.list_active_catalogue(tenant(), Some("widgets"));
        assert_eq!(widgets.len(), 2);

        let gadgets = store.list_active_catalogue(tenant(), Some("gadgets"));
        assert_eq!(gadgets.len(), 1);

        let all = store.list_active_catalogue(tenant(), None);
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn bl4595_inactive_item_excluded() {
        let mut store = CommerceStore::new();
        let mut active = make_item("ACT", "Active", None);
        active.active = true;
        let mut inactive = make_item("INA", "Inactive", None);
        inactive.active = false;

        store.create_catalogue_item(active);
        store.create_catalogue_item(inactive);

        let items = store.list_active_catalogue(tenant(), None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].sku, "ACT");
    }

    #[test]
    fn bl4595_checkout_preserves_line_conditions() {
        let mut store = CommerceStore::new();
        let cart = store.get_or_create_cart(tenant(), account());
        let cart_id = cart.id;

        let item = make_item("COND-ITEM", "Conditions Item", None);
        let item_id = item.id;
        store.create_catalogue_item(item);

        store
            .add_cart_line(cart_id, item_id, Decimal::new(2, 0), Decimal::new(10000, 2))
            .unwrap();

        let order = store.checkout(cart_id, &ZeroTaxCalculator, "US").unwrap();
        let line = &order.line_items[0];

        // Should have ListPrice and Tax conditions
        assert!(line
            .conditions
            .iter()
            .any(|c| c.condition_type == sankasi_sales::ConditionType::ListPrice));
        assert!(line
            .conditions
            .iter()
            .any(|c| c.condition_type == sankasi_sales::ConditionType::Tax));
    }

    // -----------------------------------------------------------------------
    // BL4639: M4 Salesforce — Order Management, Payment Gateway
    // -----------------------------------------------------------------------

    /// BL4639 row 62: fulfilment order state machine transitions.
    #[test]
    fn bl4639_fulfilment_order_transitions() {
        let mut order = FulfilmentOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            sales_order_id: Uuid::new_v4(),
            status: FulfilmentStatus::Pending,
            tracking_number: None,
            return_reason: None,
            created_at: chrono::Utc::now(),
        };
        assert!(order.transition(FulfilmentStatus::Picking).is_ok());
        assert!(order.transition(FulfilmentStatus::Packed).is_ok());
        assert!(order.transition(FulfilmentStatus::Shipped).is_ok());
        assert!(order.transition(FulfilmentStatus::Delivered).is_ok());
        // Cannot go back to Pending from Delivered
        assert!(order.transition(FulfilmentStatus::Pending).is_err());
    }

    /// BL4639 row 62: return only from Delivered or Shipped.
    #[test]
    fn bl4639_fulfilment_return_from_delivered() {
        let mut order = FulfilmentOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            sales_order_id: Uuid::new_v4(),
            status: FulfilmentStatus::Delivered,
            tracking_number: Some("TRK-123".into()),
            return_reason: None,
            created_at: chrono::Utc::now(),
        };
        assert!(order.initiate_return("Defective item".into()).is_ok());
        assert_eq!(order.status, FulfilmentStatus::Returned);
        assert_eq!(order.return_reason.as_deref(), Some("Defective item"));
    }

    /// BL4639 row 62: cannot return from Pending.
    #[test]
    fn bl4639_fulfilment_cannot_return_from_pending() {
        let mut order = FulfilmentOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            sales_order_id: Uuid::new_v4(),
            status: FulfilmentStatus::Pending,
            tracking_number: None,
            return_reason: None,
            created_at: chrono::Utc::now(),
        };
        assert!(order.initiate_return("Changed mind".into()).is_err());
    }

    /// BL4639 row 63: payment transaction full lifecycle.
    #[test]
    fn bl4639_payment_lifecycle() {
        use rust_decimal::Decimal;
        let mut txn = PaymentTransaction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            order_id: Uuid::new_v4(),
            gateway: PaymentGateway::Stripe,
            amount: Decimal::new(9999, 2),
            currency: "USD".into(),
            status: PaymentStatus::Pending,
            gateway_ref: None,
            created_at: chrono::Utc::now(),
        };
        assert!(txn.authorize().is_ok());
        assert_eq!(txn.status, PaymentStatus::Authorized);
        assert!(txn.gateway_ref.is_some());
        assert!(txn.capture().is_ok());
        assert_eq!(txn.status, PaymentStatus::Captured);
        assert!(txn.refund().is_ok());
        assert_eq!(txn.status, PaymentStatus::Refunded);
    }

    /// BL4639 row 63: cannot capture without authorization.
    #[test]
    fn bl4639_payment_cannot_capture_without_auth() {
        use rust_decimal::Decimal;
        let mut txn = PaymentTransaction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            order_id: Uuid::new_v4(),
            gateway: PaymentGateway::Mock,
            amount: Decimal::new(5000, 2),
            currency: "EUR".into(),
            status: PaymentStatus::Pending,
            gateway_ref: None,
            created_at: chrono::Utc::now(),
        };
        assert!(txn.capture().is_err());
    }

    /// BL4639 row 63: payment JSON roundtrip.
    #[test]
    fn bl4639_payment_json_roundtrip() {
        use rust_decimal::Decimal;
        let txn = PaymentTransaction {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            order_id: Uuid::new_v4(),
            gateway: PaymentGateway::Adyen,
            amount: Decimal::new(15000, 2),
            currency: "GBP".into(),
            status: PaymentStatus::Captured,
            gateway_ref: Some("adyen-ref-xyz".into()),
            created_at: chrono::Utc::now(),
        };
        let json = serde_json::to_string(&txn).unwrap();
        let txn2: PaymentTransaction = serde_json::from_str(&json).unwrap();
        assert_eq!(txn.id, txn2.id);
        assert_eq!(txn.amount, txn2.amount);
        assert_eq!(txn.gateway_ref, txn2.gateway_ref);
    }
}

// ---------------------------------------------------------------------------
// BL4636: Order management — fulfilment tracking (COVERAGE row 10).
// Extends the commerce-b2b crate with order lifecycle states beyond checkout:
// confirmed → picking → shipped → delivered → returned. Each transition is
// validated against allowed state transitions and recorded in an audit trail.
// ---------------------------------------------------------------------------

// serde::{Serialize, Deserialize} already imported at crate root.

/// Fulfilment status for a sales order. Maps to COVERAGE row 10.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesOrderFulfilmentStatus {
    /// Order confirmed and awaiting warehouse pick.
    Confirmed,
    /// Warehouse is picking items from stock.
    Picking,
    /// Items have left the warehouse; carrier tracking assigned.
    Shipped,
    /// Customer has received the goods.
    Delivered,
    /// Customer initiated a return; refund pending inspection.
    Returned,
    /// Order was cancelled before shipment.
    Cancelled,
}

impl SalesOrderFulfilmentStatus {
    /// Returns `true` if transitioning from `self` to `next` is allowed.
    pub fn can_transition_to(&self, next: &SalesOrderFulfilmentStatus) -> bool {
        matches!(
            (self, next),
            (Self::Confirmed, Self::Picking)
                | (Self::Confirmed, Self::Cancelled)
                | (Self::Picking, Self::Shipped)
                | (Self::Picking, Self::Cancelled)
                | (Self::Shipped, Self::Delivered)
                | (Self::Shipped, Self::Returned)
                | (Self::Delivered, Self::Returned)
        )
    }

    /// Human-readable label for UI display.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Confirmed => "Confirmed",
            Self::Picking => "Picking",
            Self::Shipped => "Shipped",
            Self::Delivered => "Delivered",
            Self::Returned => "Returned",
            Self::Cancelled => "Cancelled",
        }
    }
}

/// A single audit entry recording a fulfilment status change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FulfilmentEvent {
    pub order_id: String,
    pub from_status: SalesOrderFulfilmentStatus,
    pub to_status: SalesOrderFulfilmentStatus,
    pub changed_by: String,
    pub note: Option<String>,
    pub timestamp_ms: u64,
}

/// Attempt to advance an order's fulfilment status. Returns the new event on
/// success, or an error string describing why the transition is invalid.
pub fn advance_fulfilment(
    order_id: &str,
    current: &SalesOrderFulfilmentStatus,
    next: SalesOrderFulfilmentStatus,
    changed_by: &str,
    note: Option<&str>,
    now_ms: u64,
) -> std::result::Result<FulfilmentEvent, String> {
    if !current.can_transition_to(&next) {
        return Err(format!(
            "cannot transition from {:?} to {:?}",
            current, next
        ));
    }
    Ok(FulfilmentEvent {
        order_id: order_id.to_string(),
        from_status: current.clone(),
        to_status: next,
        changed_by: changed_by.to_string(),
        note: note.map(|s| s.to_string()),
        timestamp_ms: now_ms,
    })
}

#[cfg(test)]
mod bl4636_commerce_tests {
    use super::*;

    #[test]
    fn bl4636_valid_transitions() {
        assert!(SalesOrderFulfilmentStatus::Confirmed
            .can_transition_to(&SalesOrderFulfilmentStatus::Picking));
        assert!(SalesOrderFulfilmentStatus::Picking
            .can_transition_to(&SalesOrderFulfilmentStatus::Shipped));
        assert!(SalesOrderFulfilmentStatus::Shipped
            .can_transition_to(&SalesOrderFulfilmentStatus::Delivered));
        assert!(SalesOrderFulfilmentStatus::Delivered
            .can_transition_to(&SalesOrderFulfilmentStatus::Returned));
        assert!(SalesOrderFulfilmentStatus::Confirmed
            .can_transition_to(&SalesOrderFulfilmentStatus::Cancelled));
        assert!(SalesOrderFulfilmentStatus::Picking
            .can_transition_to(&SalesOrderFulfilmentStatus::Cancelled));
        assert!(SalesOrderFulfilmentStatus::Shipped
            .can_transition_to(&SalesOrderFulfilmentStatus::Returned));
    }

    #[test]
    fn bl4636_invalid_transitions_rejected() {
        assert!(!SalesOrderFulfilmentStatus::Delivered
            .can_transition_to(&SalesOrderFulfilmentStatus::Shipped));
        assert!(!SalesOrderFulfilmentStatus::Cancelled
            .can_transition_to(&SalesOrderFulfilmentStatus::Confirmed));
        assert!(!SalesOrderFulfilmentStatus::Returned
            .can_transition_to(&SalesOrderFulfilmentStatus::Delivered));
        assert!(!SalesOrderFulfilmentStatus::Shipped
            .can_transition_to(&SalesOrderFulfilmentStatus::Picking));
    }

    #[test]
    fn bl4636_advance_fulfilment_success() {
        let event = advance_fulfilment(
            "ORD-001",
            &SalesOrderFulfilmentStatus::Confirmed,
            SalesOrderFulfilmentStatus::Picking,
            "warehouse-user",
            Some("Batch 42 started"),
            1_700_000_000_000,
        )
        .expect("valid transition");
        assert_eq!(event.order_id, "ORD-001");
        assert_eq!(event.from_status, SalesOrderFulfilmentStatus::Confirmed);
        assert_eq!(event.to_status, SalesOrderFulfilmentStatus::Picking);
        assert_eq!(event.note.as_deref(), Some("Batch 42 started"));
    }

    #[test]
    fn bl4636_advance_fulfilment_invalid() {
        let err = advance_fulfilment(
            "ORD-002",
            &SalesOrderFulfilmentStatus::Delivered,
            SalesOrderFulfilmentStatus::Shipped,
            "admin",
            None,
            1_700_000_000_000,
        )
        .unwrap_err();
        assert!(err.contains("cannot transition"));
    }

    #[test]
    fn bl4636_fulfilment_status_serialization_roundtrip() {
        let statuses = vec![
            SalesOrderFulfilmentStatus::Confirmed,
            SalesOrderFulfilmentStatus::Picking,
            SalesOrderFulfilmentStatus::Shipped,
            SalesOrderFulfilmentStatus::Delivered,
            SalesOrderFulfilmentStatus::Returned,
            SalesOrderFulfilmentStatus::Cancelled,
        ];
        for status in &statuses {
            let json = serde_json::to_string(status).expect("serialize");
            let back: SalesOrderFulfilmentStatus =
                serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&back, status);
        }
    }

    #[test]
    fn bl4636_fulfilment_labels_are_human_readable() {
        assert_eq!(SalesOrderFulfilmentStatus::Confirmed.label(), "Confirmed");
        assert_eq!(SalesOrderFulfilmentStatus::Shipped.label(), "Shipped");
        assert_eq!(SalesOrderFulfilmentStatus::Returned.label(), "Returned");
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 69: marketplace (third-party sellers, payouts)
// ---------------------------------------------------------------------------

/// BL4666 row 69: a third-party seller on the marketplace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketplaceSeller {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub name: String,
    /// Share of each sale remitted to the seller, 0..=100.
    pub payout_percent: Decimal,
    pub approved: bool,
}

/// BL4666 row 69: a listing a seller offers on the marketplace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketplaceListing {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub seller_id: Uuid,
    pub catalogue_item_id: Uuid,
    pub price: Decimal,
    pub quantity_available: Decimal,
    pub active: bool,
}

/// BL4666 row 69: validate a listing. It must belong to an approved seller,
/// carry a non-negative price and a positive quantity.
pub fn validate_listing(
    listing: &MarketplaceListing,
    seller: &MarketplaceSeller,
) -> std::result::Result<(), String> {
    if !seller.approved {
        return Err(format!("seller {} is not approved", seller.name));
    }
    if listing.seller_id != seller.id {
        return Err("listing does not belong to this seller".into());
    }
    if listing.price < Decimal::ZERO {
        return Err("listing price must be non-negative".into());
    }
    if listing.quantity_available <= Decimal::ZERO {
        return Err("listing quantity must be positive".into());
    }
    Ok(())
}

/// BL4666 row 69: split a sale amount between the seller and the platform.
/// Returns (seller_amount, platform_amount).
pub fn split_marketplace_sale(
    amount: Decimal,
    seller: &MarketplaceSeller,
) -> std::result::Result<(Decimal, Decimal), String> {
    if !seller.approved {
        return Err("seller is not approved".into());
    }
    if seller.payout_percent < Decimal::ZERO || seller.payout_percent > Decimal::from(100) {
        return Err("payout_percent must be between 0 and 100".into());
    }
    if amount < Decimal::ZERO {
        return Err("sale amount must be non-negative".into());
    }
    let seller_amount = amount * seller.payout_percent / Decimal::from(100);
    Ok((seller_amount, amount - seller_amount))
}

/// BL4666 row 69: reserve quantity from a listing; fails when not enough is left.
pub fn reserve_listing_quantity(
    listing: &mut MarketplaceListing,
    qty: Decimal,
) -> std::result::Result<(), String> {
    if !listing.active {
        return Err("listing is not active".into());
    }
    if qty <= Decimal::ZERO {
        return Err("reserve quantity must be positive".into());
    }
    if listing.quantity_available < qty {
        return Err(format!(
            "only {} of {} available",
            listing.quantity_available, qty
        ));
    }
    listing.quantity_available -= qty;
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE rows 65, 66, 67: shipping rates, storefront templates,
// B2B reorder agreements
// ---------------------------------------------------------------------------

/// BL4666 row 65: a shipping rate table row (per method, weight bracket).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShippingRate {
    pub method: String,
    /// Inclusive lower weight bound of the bracket.
    pub weight_min_kg: Decimal,
    /// Exclusive upper weight bound (None = unbounded).
    pub weight_max_kg: Option<Decimal>,
    pub flat_fee: Decimal,
    pub per_kg: Decimal,
}

/// BL4666 row 65: price a shipment against the first matching bracket.
pub fn quote_shipping(
    weight_kg: Decimal,
    rates: &[ShippingRate],
) -> std::result::Result<Decimal, String> {
    if weight_kg < Decimal::ZERO {
        return Err("weight must be non-negative".into());
    }
    let rate = rates
        .iter()
        .find(|r| {
            weight_kg >= r.weight_min_kg
                && r.weight_max_kg.map(|max| weight_kg < max).unwrap_or(true)
        })
        .ok_or_else(|| "no shipping rate covers this weight".to_string())?;
    Ok(rate.flat_fee + rate.per_kg * weight_kg)
}

/// BL4666 row 66: a themed storefront template for a headless storefront.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorefrontTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub theme: String,
    pub headless: bool,
    pub sections: Vec<String>,
}

/// BL4666 row 66: a template must have a name and theme, at least one section,
/// and headless templates must expose a product section for the API surface.
pub fn validate_storefront_template(t: &StorefrontTemplate) -> std::result::Result<(), String> {
    if t.name.trim().is_empty() {
        return Err("template name is required".into());
    }
    if t.theme.trim().is_empty() {
        return Err("template theme is required".into());
    }
    if t.sections.is_empty() {
        return Err("template must declare at least one section".into());
    }
    if t.headless && !t.sections.iter().any(|s| s == "product") {
        return Err("headless templates must expose a product section".into());
    }
    Ok(())
}

/// BL4666 row 67: a standing B2B reorder agreement between two accounts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderAgreement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub buyer_account_id: Uuid,
    pub seller_account_id: Uuid,
    pub price_book_id: Uuid,
    /// Days between automatic reorders.
    pub interval_days: u32,
    pub active: bool,
}

/// BL4666 row 67: the next reorder date for an agreement given its last order date.
pub fn next_reorder_date(
    last_order: chrono::NaiveDate,
    agreement: &ReorderAgreement,
) -> chrono::NaiveDate {
    last_order + chrono::Duration::days(agreement.interval_days as i64)
}

/// BL4666 row 67: an agreement is placeable when active and the accounts differ.
pub fn validate_reorder_agreement(a: &ReorderAgreement) -> std::result::Result<(), String> {
    if !a.active {
        return Err("agreement is not active".into());
    }
    if a.buyer_account_id == a.seller_account_id {
        return Err("buyer and seller accounts must differ".into());
    }
    if a.interval_days == 0 {
        return Err("interval_days must be at least 1".into());
    }
    Ok(())
}

#[cfg(test)]
mod bl4666_marketplace_tests {
    use super::*;

    fn dec(v: i64) -> Decimal {
        Decimal::from(v)
    }

    fn seller() -> MarketplaceSeller {
        MarketplaceSeller {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            name: "Acme Supplies".into(),
            payout_percent: dec(80),
            approved: true,
        }
    }

    fn listing(s: &MarketplaceSeller) -> MarketplaceListing {
        MarketplaceListing {
            id: Uuid::new_v4(),
            tenant_id: s.tenant_id,
            seller_id: s.id,
            catalogue_item_id: Uuid::new_v4(),
            price: dec(45),
            quantity_available: dec(10),
            active: true,
        }
    }

    #[test]
    fn bl4666_listing_accepted_for_approved_seller() {
        let s = seller();
        assert!(validate_listing(&listing(&s), &s).is_ok());
    }

    #[test]
    fn bl4666_listing_rejected_for_unapproved_seller() {
        let mut s = seller();
        s.approved = false;
        assert!(validate_listing(&listing(&s), &s).is_err());
    }

    #[test]
    fn bl4666_listing_rejected_for_wrong_owner_or_bad_qty() {
        let s = seller();
        let mut l = listing(&s);
        l.seller_id = Uuid::new_v4();
        assert!(validate_listing(&l, &s).is_err());
        let mut l = listing(&s);
        l.quantity_available = dec(0);
        assert!(validate_listing(&l, &s).is_err());
    }

    #[test]
    fn bl4666_sale_split_matches_payout_percent() {
        let s = seller();
        let (seller_amt, platform_amt) = split_marketplace_sale(dec(100), &s).unwrap();
        assert_eq!(seller_amt, dec(80));
        assert_eq!(platform_amt, dec(20));
    }

    #[test]
    fn bl4666_sale_split_rejects_bad_percent_and_negative() {
        let mut s = seller();
        s.payout_percent = dec(120);
        assert!(split_marketplace_sale(dec(10), &s).is_err());
        let s = seller();
        assert!(split_marketplace_sale(dec(-1), &s).is_err());
    }

    #[test]
    fn bl4666_reserve_decrements_and_refuses_overdraw() {
        let s = seller();
        let mut l = listing(&s);
        reserve_listing_quantity(&mut l, dec(4)).unwrap();
        assert_eq!(l.quantity_available, dec(6));
        assert!(reserve_listing_quantity(&mut l, dec(7)).is_err());
        l.active = false;
        assert!(reserve_listing_quantity(&mut l, dec(1)).is_err());
    }

    fn rate(flat: i64, per_kg: i64, min: i64, max: Option<i64>) -> ShippingRate {
        ShippingRate {
            method: "ground".into(),
            weight_min_kg: dec(min),
            weight_max_kg: max.map(dec),
            flat_fee: dec(flat),
            per_kg: dec(per_kg),
        }
    }

    #[test]
    fn bl4666_shipping_quote_first_matching_bracket() {
        let rates = vec![rate(5, 1, 0, Some(10)), rate(20, 2, 10, None)];
        assert_eq!(quote_shipping(dec(5), &rates).unwrap(), dec(10));
        assert_eq!(quote_shipping(dec(12), &rates).unwrap(), dec(44));
    }

    #[test]
    fn bl4666_shipping_quote_uncovered_weight_errors() {
        let rates = vec![rate(5, 1, 10, None)];
        assert!(quote_shipping(dec(5), &rates).is_err());
    }

    #[test]
    fn bl4666_storefront_template_validation() {
        let t = StorefrontTemplate {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Classic".into(),
            theme: "ocean".into(),
            headless: true,
            sections: vec!["product".into(), "cart".into()],
        };
        assert!(validate_storefront_template(&t).is_ok());
        let mut t2 = t.clone();
        t2.sections = vec!["cart".into()];
        assert!(validate_storefront_template(&t2).is_err());
        let mut t3 = t;
        t3.sections.clear();
        assert!(validate_storefront_template(&t3).is_err());
    }

    fn agreement() -> ReorderAgreement {
        ReorderAgreement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            buyer_account_id: Uuid::new_v4(),
            seller_account_id: Uuid::new_v4(),
            price_book_id: Uuid::new_v4(),
            interval_days: 30,
            active: true,
        }
    }

    #[test]
    fn bl4666_reorder_next_date_is_interval_away() {
        let a = agreement();
        let last = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(
            next_reorder_date(last, &a),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
    }

    #[test]
    fn bl4666_reorder_agreement_validation() {
        assert!(validate_reorder_agreement(&agreement()).is_ok());
        let mut a = agreement();
        a.seller_account_id = a.buyer_account_id;
        assert!(validate_reorder_agreement(&a).is_err());
        let mut a = agreement();
        a.active = false;
        assert!(validate_reorder_agreement(&a).is_err());
    }
}

// ===========================================================================
// BL4682 Row 70: Commerce analytics — conversion rate and average order value
// ===========================================================================

/// Conversion funnel inputs for a storefront over a period.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FunnelCounts {
    pub sessions: u64,
    pub add_to_cart: u64,
    pub checkout_started: u64,
    pub orders: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsInputError {
    #[error("sessions must be positive")]
    NoSessions,
    #[error("funnel counts must be non-increasing")]
    Inverted,
}

/// Overall session-to-order conversion rate as a fraction (0..1).
pub fn conversion_rate(f: &FunnelCounts) -> std::result::Result<f64, AnalyticsInputError> {
    if f.sessions == 0 {
        return Err(AnalyticsInputError::NoSessions);
    }
    if f.add_to_cart > f.sessions
        || f.checkout_started > f.add_to_cart
        || f.orders > f.checkout_started
    {
        return Err(AnalyticsInputError::Inverted);
    }
    Ok(f.orders as f64 / f.sessions as f64)
}

/// Average order value = revenue / orders; None when there were no orders.
pub fn average_order_value(revenue: Decimal, orders: u64) -> Option<Decimal> {
    if orders == 0 {
        return None;
    }
    Some(revenue / Decimal::from(orders))
}

#[cfg(test)]
mod bl4682_row70_tests {
    use super::*;

    #[test]
    fn bl4682_conversion_rate_simple() {
        let f = FunnelCounts {
            sessions: 1000,
            add_to_cart: 200,
            checkout_started: 100,
            orders: 50,
        };
        let rate = conversion_rate(&f).unwrap();
        assert!((rate - 0.05).abs() < 1e-9);
    }

    #[test]
    fn bl4682_conversion_rate_rejects_inverted_funnel() {
        let f = FunnelCounts {
            sessions: 100,
            add_to_cart: 150,
            checkout_started: 10,
            orders: 5,
        };
        assert!(matches!(
            conversion_rate(&f),
            Err(AnalyticsInputError::Inverted)
        ));
    }

    #[test]
    fn bl4682_conversion_rate_rejects_zero_sessions() {
        let f = FunnelCounts {
            sessions: 0,
            add_to_cart: 0,
            checkout_started: 0,
            orders: 0,
        };
        assert!(conversion_rate(&f).is_err());
    }

    #[test]
    fn bl4682_aov_basic_and_empty() {
        assert_eq!(
            average_order_value(Decimal::new(30_000, 2), 3),
            Some(Decimal::new(100, 0))
        );
        assert_eq!(average_order_value(Decimal::ZERO, 0), None);
    }
}
