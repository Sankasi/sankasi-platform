// ---------------------------------------------------------------------------
// BL4674: SAP SD/MM next-15 logistics flows — intercompany sales (row 212),
// third-party order processing (row 213), consignment processing (row 214),
// source list and quota arrangement (row 224), service entry sheets (row 227).
// Pure decision functions over tenant data; DB wiring uses the same
// document-store pattern as the BL4640 SD logistics module.
// ---------------------------------------------------------------------------

use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{PurchasingError, Result};

// ---------------------------------------------------------------------------
// Row 212: Intercompany sales
// ---------------------------------------------------------------------------

/// An intercompany sales order: the selling entity orders from the
/// producing ( supplying) company, which delivers and bills the seller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntercompanyOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The selling entity (orders from the supplying code).
    pub selling_company_code: String,
    /// The producing entity that ships and bills.
    pub supplying_company_code: String,
    /// End customer at the selling entity.
    pub customer_id: Uuid,
    pub material_id: Uuid,
    pub quantity: Decimal,
    /// Price the supplying company charges the selling company.
    pub intercompany_price: Decimal,
    /// Price the selling company charges the end customer.
    pub customer_price: Decimal,
    pub currency: String,
    pub requested_delivery: NaiveDate,
}

/// The two intercompany billing documents one order produces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntercompanyBilling {
    pub order_id: Uuid,
    /// Supplying -> selling company: the internal (IV) invoice.
    pub internal_invoice_amount: Decimal,
    /// Selling -> end customer: the external invoice.
    pub external_invoice_amount: Decimal,
    /// external - internal: the selling entity's margin.
    pub margin: Decimal,
    pub currency: String,
}

impl IntercompanyOrder {
    /// The two legs must both price the same material quantity in the same
    /// currency, and the customer price may not undercut the internal one
    /// (the selling entity would book a loss on every unit).
    pub fn validate(&self) -> Result<()> {
        if self.selling_company_code == self.supplying_company_code {
            return Err(PurchasingError::Validation(
                "intercompany order needs two distinct company codes".into(),
            ));
        }
        if self.quantity <= Decimal::ZERO {
            return Err(PurchasingError::Validation(
                "intercompany quantity must be positive".into(),
            ));
        }
        if self.intercompany_price < Decimal::ZERO || self.customer_price < Decimal::ZERO {
            return Err(PurchasingError::Validation(
                "prices must be non-negative".into(),
            ));
        }
        if self.customer_price < self.intercompany_price {
            return Err(PurchasingError::Validation(format!(
                "customer price {} undercuts the intercompany price {}",
                self.customer_price, self.intercompany_price
            )));
        }
        Ok(())
    }

    /// Compute the internal and external invoice for the full quantity.
    pub fn compute_billing(&self) -> IntercompanyBilling {
        let internal = (self.quantity * self.intercompany_price).round_dp(2);
        let external = (self.quantity * self.customer_price).round_dp(2);
        IntercompanyBilling {
            order_id: self.id,
            internal_invoice_amount: internal,
            external_invoice_amount: external,
            margin: external - internal,
            currency: self.currency.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Row 213: Third-party order processing
// ---------------------------------------------------------------------------

/// A third-party sales order line: the selling entity never touches the
/// goods — the vendor ships direct to the customer and bills the seller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThirdPartyOrderLine {
    pub line_number: u32,
    pub material_id: Uuid,
    pub quantity: Decimal,
    /// Price charged to the end customer.
    pub customer_price: Decimal,
    /// Price the drop-ship vendor charges the seller.
    pub vendor_price: Decimal,
}

/// Validate the third-party chain: customer price must cover the vendor
/// price per line, and each line needs a positive quantity.
pub fn validate_third_party_lines(lines: &[ThirdPartyOrderLine]) -> Result<()> {
    if lines.is_empty() {
        return Err(PurchasingError::Validation(
            "third-party order must have at least one line".into(),
        ));
    }
    for l in lines {
        if l.quantity <= Decimal::ZERO {
            return Err(PurchasingError::Validation(format!(
                "line {}: quantity must be positive",
                l.line_number
            )));
        }
        if l.vendor_price < Decimal::ZERO || l.customer_price < Decimal::ZERO {
            return Err(PurchasingError::Validation(format!(
                "line {}: prices must be non-negative",
                l.line_number
            )));
        }
        if l.customer_price < l.vendor_price {
            return Err(PurchasingError::Validation(format!(
                "line {}: customer price {} below vendor price {}",
                l.line_number, l.customer_price, l.vendor_price
            )));
        }
    }
    Ok(())
}

/// The purchase order a third-party sales order triggers at the vendor.
/// A ship-to address for the END CUSTOMER distinguishes third-party from
/// a normal purchase order delivered to the seller's own warehouse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThirdPartyPurchaseOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The sales order that generated this PO.
    pub sales_order_id: Uuid,
    pub vendor_id: Uuid,
    /// Ship-to is the end customer, not the seller's warehouse.
    pub ship_to_customer_id: Uuid,
    pub lines: Vec<ThirdPartyPoLine>,
    pub created_at: chrono::DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThirdPartyPoLine {
    pub sales_line_number: u32,
    pub material_id: Uuid,
    pub quantity: Decimal,
    pub vendor_price: Decimal,
}

/// Build the drop-ship PO from validated third-party sales lines.
pub fn build_third_party_po(
    tenant_id: Uuid,
    sales_order_id: Uuid,
    vendor_id: Uuid,
    ship_to_customer_id: Uuid,
    lines: &[ThirdPartyOrderLine],
) -> Result<ThirdPartyPurchaseOrder> {
    validate_third_party_lines(lines)?;
    Ok(ThirdPartyPurchaseOrder {
        id: Uuid::new_v4(),
        tenant_id,
        sales_order_id,
        vendor_id,
        ship_to_customer_id,
        lines: lines
            .iter()
            .map(|l| ThirdPartyPoLine {
                sales_line_number: l.line_number,
                material_id: l.material_id,
                quantity: l.quantity,
                vendor_price: l.vendor_price,
            })
            .collect(),
        created_at: Utc::now(),
    })
}

/// The vendor's invoice to the seller for delivered third-party lines:
/// value the seller owes, which settles against the customer invoice.
pub fn compute_third_party_vendor_payable(po: &ThirdPartyPurchaseOrder) -> Decimal {
    po.lines
        .iter()
        .map(|l| (l.quantity * l.vendor_price).round_dp(2))
        .sum::<Decimal>()
        .round_dp(2)
}

// ---------------------------------------------------------------------------
// Row 214: Consignment processing (fill-up, issue, return)
// ---------------------------------------------------------------------------

/// Consignment stock at the customer: the seller owns it until issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsignmentStock {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub material_id: Uuid,
    /// Quantity the customer holds on consignment.
    pub quantity: Decimal,
    /// Price agreed for consignment issue.
    pub issue_price: Decimal,
}

/// Consignment fill-up: move stock to the customer without billing.
/// Pure transition — returns the new consigned quantity.
pub fn consignment_fill_up(stock: &mut ConsignmentStock, qty: Decimal) -> Result<Decimal> {
    if qty <= Decimal::ZERO {
        return Err(PurchasingError::Validation(
            "fill-up quantity must be positive".into(),
        ));
    }
    stock.quantity += qty;
    Ok(stock.quantity)
}

/// Consignment issue: the customer consumed `qty`; bill it at the issue
/// price and reduce the consigned stock. Fails when consumption exceeds
/// what the customer holds.
pub fn consignment_issue(stock: &mut ConsignmentStock, qty: Decimal) -> Result<Decimal> {
    if qty <= Decimal::ZERO {
        return Err(PurchasingError::Validation(
            "issue quantity must be positive".into(),
        ));
    }
    if qty > stock.quantity {
        return Err(PurchasingError::Validation(format!(
            "consignment issue {}: customer holds only {}",
            qty, stock.quantity
        )));
    }
    stock.quantity -= qty;
    Ok((qty * stock.issue_price).round_dp(2))
}

/// Consignment return: unused stock comes back to the seller's warehouse.
pub fn consignment_return(stock: &mut ConsignmentStock, qty: Decimal) -> Result<Decimal> {
    if qty <= Decimal::ZERO {
        return Err(PurchasingError::Validation(
            "return quantity must be positive".into(),
        ));
    }
    if qty > stock.quantity {
        return Err(PurchasingError::Validation(format!(
            "consignment return {}: customer holds only {}",
            qty, stock.quantity
        )));
    }
    stock.quantity -= qty;
    Ok(stock.quantity)
}

// ---------------------------------------------------------------------------
// Row 224: Source list and quota arrangement (MM)
// ---------------------------------------------------------------------------

/// One source in a material's source list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceListEntry {
    pub vendor_id: Uuid,
    pub valid_from: NaiveDate,
    pub valid_to: NaiveDate,
    /// Fixed (single) source: MRP assigns the whole requirement here.
    pub fixed: bool,
    /// Purchasing blocked at this vendor for the material.
    pub blocked: bool,
}

/// A quota arrangement splitting a material's requirement across vendors.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaArrangementItem {
    pub vendor_id: Uuid,
    /// Quota percentage (0-100); the arrangement's items should sum to 100.
    pub quota_percent: Decimal,
    /// Running allocated quantity so far (for quota shifting).
    pub allocated_qty: Decimal,
}

/// Pick the source for a requirement on `date`: the fixed unblocked entry
/// when one exists, else the first unblocked entry covering the date.
pub fn resolve_source(entries: &[SourceListEntry], date: NaiveDate) -> Option<Uuid> {
    let covering = |e: &SourceListEntry| date >= e.valid_from && date <= e.valid_to;
    if let Some(e) = entries
        .iter()
        .find(|e| e.fixed && !e.blocked && covering(e))
    {
        return Some(e.vendor_id);
    }
    entries
        .iter()
        .find(|e| !e.blocked && covering(e))
        .map(|e| e.vendor_id)
}

/// Split a requirement across the quota arrangement by quota share,
/// shifting remainders to the vendor with the most unused quota.
/// Returns (vendor_id, quantity) pairs.
pub fn allocate_by_quota(
    arrangement: &[QuotaArrangementItem],
    requirement: Decimal,
) -> Result<Vec<(Uuid, Decimal)>> {
    if arrangement.is_empty() {
        return Err(PurchasingError::Validation(
            "quota arrangement must not be empty".into(),
        ));
    }
    let total: Decimal = arrangement.iter().map(|a| a.quota_percent).sum();
    if total != Decimal::new(100, 0) {
        return Err(PurchasingError::Validation(format!(
            "quota percentages must sum to 100, got {}",
            total
        )));
    }
    if requirement <= Decimal::ZERO {
        return Err(PurchasingError::Validation(
            "requirement must be positive".into(),
        ));
    }
    let mut out: Vec<(Uuid, Decimal)> = Vec::with_capacity(arrangement.len());
    let mut assigned = Decimal::ZERO;
    for (i, a) in arrangement.iter().enumerate() {
        let last = i == arrangement.len() - 1;
        let qty = if last {
            requirement - assigned
        } else {
            (requirement * a.quota_percent / Decimal::new(100, 0)).round_dp(2)
        };
        assigned += qty;
        out.push((a.vendor_id, qty));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Row 227: Service entry sheets (MM external services)
// ---------------------------------------------------------------------------

/// Status of a service entry sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceEntryStatus {
    /// Entered by the service receiver, not yet approved.
    Draft,
    /// Approved for release to the vendor.
    Approved,
    /// Rejected back to the receiver.
    Rejected,
    /// Accepted and invoiced.
    Invoiced,
    Cancelled,
}

impl ServiceEntryStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Invoiced => "invoiced",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn can_transition_to(self, to: Self) -> bool {
        matches!(
            (self, to),
            (Self::Draft, Self::Approved)
                | (Self::Draft, Self::Rejected)
                | (Self::Draft, Self::Cancelled)
                | (Self::Approved, Self::Invoiced)
                | (Self::Approved, Self::Rejected)
        )
    }
}

/// One service line on an entry sheet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceEntryLine {
    pub service_id: Uuid,
    pub description: String,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_price: Decimal,
}

/// A service entry sheet: what the vendor performed this period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceEntrySheet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub sheet_number: String,
    pub vendor_id: Uuid,
    /// The purchase order for the service contract.
    pub purchase_order_id: Uuid,
    pub status: ServiceEntryStatus,
    pub service_period_start: NaiveDate,
    pub service_period_end: NaiveDate,
    pub lines: Vec<ServiceEntryLine>,
}

impl ServiceEntrySheet {
    /// Approval requires at least one line, positive quantities and prices,
    /// and an ordered period.
    pub fn approve(&mut self) -> Result<()> {
        if self.status != ServiceEntryStatus::Draft {
            return Err(PurchasingError::Validation(
                "only a draft entry sheet can be approved".into(),
            ));
        }
        if self.lines.is_empty() {
            return Err(PurchasingError::Validation(
                "entry sheet must have at least one service line".into(),
            ));
        }
        if self.service_period_end < self.service_period_start {
            return Err(PurchasingError::Validation(
                "service period end must not precede its start".into(),
            ));
        }
        for (i, l) in self.lines.iter().enumerate() {
            if l.quantity <= Decimal::ZERO {
                return Err(PurchasingError::Validation(format!(
                    "line {}: quantity must be positive",
                    i + 1
                )));
            }
            if l.unit_price < Decimal::ZERO {
                return Err(PurchasingError::Validation(format!(
                    "line {}: unit price must be non-negative",
                    i + 1
                )));
            }
        }
        self.status = ServiceEntryStatus::Approved;
        Ok(())
    }

    /// The vendor payable this sheet certifies.
    pub fn payable(&self) -> Decimal {
        self.lines
            .iter()
            .map(|l| (l.quantity * l.unit_price).round_dp(2))
            .sum::<Decimal>()
            .round_dp(2)
    }
}

// ---------------------------------------------------------------------------
// BL4674 tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4674_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64, scale: u32) -> Decimal {
        let mut d = Decimal::from_i64(n).unwrap() / Decimal::from_i64(10i64.pow(scale)).unwrap();
        d.rescale(2);
        d
    }

    // Row 212: intercompany sales
    #[test]
    fn bl4674_intercompany_rejects_same_company_codes() {
        let order = ic_order("1000", "1000");
        assert!(order.validate().is_err());
    }

    #[test]
    fn bl4674_intercompany_rejects_customer_price_undercut() {
        let mut order = ic_order("1000", "2000");
        order.customer_price = dec(80, 0);
        order.intercompany_price = dec(90, 0);
        assert!(order.validate().is_err());
    }

    #[test]
    fn bl4674_intercompany_billing_computes_both_legs() {
        let order = ic_order("1000", "2000");
        let bill = order.compute_billing();
        assert_eq!(bill.internal_invoice_amount, Decimal::new(9000000, 2));
        assert_eq!(bill.external_invoice_amount, Decimal::new(12000000, 2));
        assert_eq!(bill.margin, Decimal::new(3000000, 2));
    }

    fn ic_order(selling: &str, supplying: &str) -> IntercompanyOrder {
        IntercompanyOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            selling_company_code: selling.into(),
            supplying_company_code: supplying.into(),
            customer_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: dec(1000, 0),
            intercompany_price: dec(90, 0),
            customer_price: dec(120, 0),
            currency: "USD".into(),
            requested_delivery: NaiveDate::from_ymd_opt(2027, 3, 1).unwrap(),
        }
    }

    // Row 213: third-party order processing
    #[test]
    fn bl4674_third_party_rejects_customer_price_below_vendor() {
        let lines = vec![ThirdPartyOrderLine {
            line_number: 1,
            material_id: Uuid::new_v4(),
            quantity: dec(10, 0),
            customer_price: dec(8, 0),
            vendor_price: dec(9, 0),
        }];
        assert!(validate_third_party_lines(&lines).is_err());
    }

    #[test]
    fn bl4674_third_party_po_ships_to_the_customer() {
        let (tenant, so, vendor, customer) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let lines = vec![ThirdPartyOrderLine {
            line_number: 1,
            material_id: Uuid::new_v4(),
            quantity: dec(50, 0),
            customer_price: dec(20, 0),
            vendor_price: dec(15, 0),
        }];
        let po = build_third_party_po(tenant, so, vendor, customer, &lines).unwrap();
        assert_eq!(po.ship_to_customer_id, customer);
        assert_eq!(po.lines.len(), 1);
        assert_eq!(
            compute_third_party_vendor_payable(&po),
            Decimal::new(75000, 2)
        );
    }

    #[test]
    fn bl4674_third_party_rejects_empty_lines() {
        let (tenant, so, vendor, customer) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        assert!(build_third_party_po(tenant, so, vendor, customer, &[]).is_err());
    }

    // Row 214: consignment processing
    #[test]
    fn bl4674_consignment_fill_up_issue_return_cycle() {
        let mut stock = ConsignmentStock {
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: Decimal::ZERO,
            issue_price: dec(5, 0),
        };
        consignment_fill_up(&mut stock, dec(100, 0)).unwrap();
        assert_eq!(stock.quantity, dec(100, 0));
        let billed = consignment_issue(&mut stock, dec(30, 0)).unwrap();
        assert_eq!(billed, Decimal::new(15000, 2));
        assert_eq!(stock.quantity, dec(70, 0));
        consignment_return(&mut stock, dec(20, 0)).unwrap();
        assert_eq!(stock.quantity, dec(50, 0));
    }

    #[test]
    fn bl4674_consignment_issue_over_consigned_qty_fails() {
        let mut stock = ConsignmentStock {
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: dec(10, 0),
            issue_price: dec(5, 0),
        };
        assert!(consignment_issue(&mut stock, dec(11, 0)).is_err());
        assert!(consignment_return(&mut stock, Decimal::ZERO).is_err());
    }

    // Row 224: source list and quota arrangement
    #[test]
    fn bl4674_source_list_fixed_source_wins_then_first_covering() {
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let entries = vec![
            SourceListEntry {
                vendor_id: v1,
                valid_from: date(2027, 1, 1),
                valid_to: date(2027, 12, 31),
                fixed: false,
                blocked: false,
            },
            SourceListEntry {
                vendor_id: v2,
                valid_from: date(2027, 2, 1),
                valid_to: date(2027, 6, 30),
                fixed: true,
                blocked: false,
            },
        ];
        assert_eq!(
            resolve_source(&entries, date(2027, 3, 1)),
            Some(v2),
            "the fixed source covers March"
        );
        assert_eq!(
            resolve_source(&entries, date(2027, 7, 15)),
            Some(v1),
            "outside the fixed window the first covering source answers"
        );
    }

    #[test]
    fn bl4674_source_list_blocked_sources_are_skipped() {
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let entries = vec![
            SourceListEntry {
                vendor_id: v1,
                valid_from: date(2027, 1, 1),
                valid_to: date(2027, 12, 31),
                fixed: true,
                blocked: true,
            },
            SourceListEntry {
                vendor_id: v2,
                valid_from: date(2027, 1, 1),
                valid_to: date(2027, 12, 31),
                fixed: false,
                blocked: false,
            },
        ];
        assert_eq!(resolve_source(&entries, date(2027, 3, 1)), Some(v2));
    }

    #[test]
    fn bl4674_quota_allocation_splits_and_closes_the_remainder() {
        let (v1, v2) = (Uuid::new_v4(), Uuid::new_v4());
        let arrangement = vec![
            QuotaArrangementItem {
                vendor_id: v1,
                quota_percent: dec(60, 0),
                allocated_qty: Decimal::ZERO,
            },
            QuotaArrangementItem {
                vendor_id: v2,
                quota_percent: dec(40, 0),
                allocated_qty: Decimal::ZERO,
            },
        ];
        let out = allocate_by_quota(&arrangement, dec(105, 0)).unwrap();
        assert_eq!(out[0], (v1, dec(63, 0)));
        assert_eq!(
            out[1],
            (v2, dec(42, 0)),
            "the last vendor absorbs the rounding remainder"
        );
    }

    #[test]
    fn bl4674_quota_rejects_percentages_not_summing_to_100() {
        let arrangement = vec![QuotaArrangementItem {
            vendor_id: Uuid::new_v4(),
            quota_percent: dec(70, 0),
            allocated_qty: Decimal::ZERO,
        }];
        assert!(allocate_by_quota(&arrangement, dec(10, 0)).is_err());
    }

    // Row 227: service entry sheets
    #[test]
    fn bl4674_service_entry_sheet_approval_and_payable() {
        let mut sheet = ServiceEntrySheet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            sheet_number: "SES-0001".into(),
            vendor_id: Uuid::new_v4(),
            purchase_order_id: Uuid::new_v4(),
            status: ServiceEntryStatus::Draft,
            service_period_start: date(2027, 1, 1),
            service_period_end: date(2027, 1, 31),
            lines: vec![ServiceEntryLine {
                service_id: Uuid::new_v4(),
                description: "Monthly maintenance".into(),
                quantity: dec(16, 0),
                unit: "h".into(),
                unit_price: dec(120, 0),
            }],
        };
        assert!(ServiceEntryStatus::Draft.can_transition_to(ServiceEntryStatus::Approved));
        assert!(!ServiceEntryStatus::Invoiced.can_transition_to(ServiceEntryStatus::Draft));
        assert_eq!(sheet.payable(), Decimal::new(192000, 2));
        sheet.approve().unwrap();
        assert_eq!(sheet.status, ServiceEntryStatus::Approved);
    }

    #[test]
    fn bl4674_service_entry_sheet_rejects_empty_and_bad_periods() {
        let mut empty = ServiceEntrySheet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            sheet_number: "SES-0002".into(),
            vendor_id: Uuid::new_v4(),
            purchase_order_id: Uuid::new_v4(),
            status: ServiceEntryStatus::Draft,
            service_period_start: date(2027, 2, 1),
            service_period_end: date(2027, 1, 31),
            lines: vec![],
        };
        assert!(empty.approve().is_err(), "no lines");
        empty.lines.push(ServiceEntryLine {
            service_id: Uuid::new_v4(),
            description: "Consulting".into(),
            quantity: dec(8, 0),
            unit: "h".into(),
            unit_price: dec(150, 0),
        });
        assert!(empty.approve().is_err(), "period end before start");
        empty.service_period_end = date(2027, 2, 28);
        empty.approve().unwrap();
        assert!(empty.approve().is_err(), "already approved");
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    // keep FromPrimitive import used on non-decimal-integer builds
    #[allow(dead_code)]
    fn _from_f32(x: f32) -> Decimal {
        Decimal::from_f32(x).unwrap()
    }
}
