// ---------------------------------------------------------------------------
// BL4635: SAP SD — Sales Order Processing, Pricing Conditions, Returns
// ---------------------------------------------------------------------------

use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{PurchasingError, Result};

/// Sales order document type (SAP SD equivalent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesOrderType {
    /// Standard sales order (OR)
    Standard,
    /// Return order (RE)
    Return,
    /// Credit memo request (CR)
    CreditMemo,
    /// Debit memo request (DR)
    DebitMemo,
    /// Consignment fill-up (KB)
    ConsignmentFillUp,
    /// Consignment issue (KE)
    ConsignmentIssue,
    /// Consignment return (KR)
    ConsignmentReturn,
}

impl SalesOrderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Return => "return",
            Self::CreditMemo => "credit_memo",
            Self::DebitMemo => "debit_memo",
            Self::ConsignmentFillUp => "consignment_fill_up",
            Self::ConsignmentIssue => "consignment_issue",
            Self::ConsignmentReturn => "consignment_return",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "standard" => Some(Self::Standard),
            "return" => Some(Self::Return),
            "credit_memo" => Some(Self::CreditMemo),
            "debit_memo" => Some(Self::DebitMemo),
            "consignment_fill_up" => Some(Self::ConsignmentFillUp),
            "consignment_issue" => Some(Self::ConsignmentIssue),
            "consignment_return" => Some(Self::ConsignmentReturn),
            _ => None,
        }
    }
}

/// Sales order lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesOrderStatus {
    Open,
    Confirmed,
    PartiallyDelivered,
    Delivered,
    Billed,
    Completed,
    Cancelled,
}

impl SalesOrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Confirmed => "confirmed",
            Self::PartiallyDelivered => "partially_delivered",
            Self::Delivered => "delivered",
            Self::Billed => "billed",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "confirmed" => Some(Self::Confirmed),
            "partially_delivered" => Some(Self::PartiallyDelivered),
            "delivered" => Some(Self::Delivered),
            "billed" => Some(Self::Billed),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Valid state transitions for sales orders.
    pub fn can_transition_to(self, to: SalesOrderStatus) -> bool {
        matches!(
            (self, to),
            (SalesOrderStatus::Open, SalesOrderStatus::Confirmed)
                | (SalesOrderStatus::Open, SalesOrderStatus::Cancelled)
                | (
                    SalesOrderStatus::Confirmed,
                    SalesOrderStatus::PartiallyDelivered
                )
                | (SalesOrderStatus::Confirmed, SalesOrderStatus::Delivered)
                | (SalesOrderStatus::Confirmed, SalesOrderStatus::Cancelled)
                | (
                    SalesOrderStatus::PartiallyDelivered,
                    SalesOrderStatus::Delivered
                )
                | (SalesOrderStatus::Delivered, SalesOrderStatus::Billed)
                | (SalesOrderStatus::Billed, SalesOrderStatus::Completed)
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            SalesOrderStatus::Completed | SalesOrderStatus::Cancelled
        )
    }
}

/// A line item in a sales order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalesOrderLine {
    pub line_number: i32,
    pub material_id: Uuid,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub net_value: Decimal,
    pub tax_rate: Decimal,
    pub tax_amount: Decimal,
    pub delivery_date: NaiveDate,
}

/// Input for creating a sales order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSalesOrderInput {
    pub customer_id: Uuid,
    pub order_type: SalesOrderType,
    pub currency: String,
    pub lines: Vec<CreateSalesOrderLineInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSalesOrderLineInput {
    pub material_id: Uuid,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub tax_rate: Decimal,
    pub delivery_date: NaiveDate,
}

/// A complete sales order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalesOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub order_type: SalesOrderType,
    pub status: SalesOrderStatus,
    pub currency: String,
    pub total_net: Decimal,
    pub total_tax: Decimal,
    pub total_gross: Decimal,
    pub lines: Vec<SalesOrderLine>,
    pub created_at: chrono::DateTime<Utc>,
}

/// Validate a sales order input before persistence.
pub fn validate_sales_order(input: &CreateSalesOrderInput) -> Result<()> {
    if input.lines.is_empty() {
        return Err(PurchasingError::Validation(
            "sales order must have at least one line".into(),
        ));
    }
    for (i, line) in input.lines.iter().enumerate() {
        if line.quantity <= Decimal::ZERO {
            return Err(PurchasingError::Validation(format!(
                "line {}: quantity must be positive",
                i + 1
            )));
        }
        if line.unit_price < Decimal::ZERO {
            return Err(PurchasingError::Validation(format!(
                "line {}: unit price must be non-negative",
                i + 1
            )));
        }
        if line.tax_rate < Decimal::ZERO || line.tax_rate > Decimal::ONE {
            return Err(PurchasingError::Validation(format!(
                "line {}: tax rate must be between 0 and 1",
                i + 1
            )));
        }
    }
    Ok(())
}

/// Compute sales order totals from lines.
pub fn compute_sales_order_totals(
    lines: &[CreateSalesOrderLineInput],
) -> (Decimal, Decimal, Decimal) {
    let mut total_net = Decimal::ZERO;
    let mut total_tax = Decimal::ZERO;
    for line in lines {
        let net = line.quantity * line.unit_price;
        let tax = net * line.tax_rate;
        total_net += net;
        total_tax += tax;
    }
    (
        total_net.round_dp(2),
        total_tax.round_dp(2),
        (total_net + total_tax).round_dp(2),
    )
}

/// Build a SalesOrder from input (for use before DB insert).
pub fn build_sales_order(tenant_id: Uuid, input: &CreateSalesOrderInput) -> Result<SalesOrder> {
    validate_sales_order(input)?;
    let (total_net, total_tax, total_gross) = compute_sales_order_totals(&input.lines);
    let lines: Vec<SalesOrderLine> = input
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let net = l.quantity * l.unit_price;
            SalesOrderLine {
                line_number: (i + 1) as i32,
                material_id: l.material_id,
                quantity: l.quantity,
                unit_price: l.unit_price,
                net_value: net.round_dp(2),
                tax_rate: l.tax_rate,
                tax_amount: net * l.tax_rate,
                delivery_date: l.delivery_date,
            }
        })
        .collect();
    Ok(SalesOrder {
        id: Uuid::new_v4(),
        tenant_id,
        customer_id: input.customer_id,
        order_type: input.order_type,
        status: SalesOrderStatus::Open,
        currency: input.currency.clone(),
        total_net,
        total_tax,
        total_gross,
        lines,
        created_at: Utc::now(),
    })
}

// ---------------------------------------------------------------------------
// BL4635: Pricing Conditions (SAP condition technique)
// ---------------------------------------------------------------------------

/// Condition type in SAP pricing procedure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionType {
    /// Gross price (PR00)
    GrossPrice,
    /// Discount percentage (K007)
    DiscountPercent,
    /// Discount amount (K005)
    DiscountAmount,
    /// Surcharge (KF00)
    Surcharge,
    /// Freight (FRA1)
    Freight,
    /// Tax (MWST)
    Tax,
}

impl ConditionType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GrossPrice => "gross_price",
            Self::DiscountPercent => "discount_percent",
            Self::DiscountAmount => "discount_amount",
            Self::Surcharge => "surcharge",
            Self::Freight => "freight",
            Self::Tax => "tax",
        }
    }
}

/// A single pricing condition record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingCondition {
    pub condition_type: ConditionType,
    pub key_combination: String,
    pub key_value: String,
    pub amount: Decimal,
    pub valid_from: NaiveDate,
    pub valid_to: Option<NaiveDate>,
    pub scale_qty: Option<Decimal>,
}

/// Input for resolving a price via condition technique.
#[derive(Debug, Clone)]
pub struct PriceResolutionInput {
    pub customer_id: String,
    pub material_id: String,
    pub quantity: Decimal,
    pub date: NaiveDate,
}

/// Resolve the net unit price for an item using the condition technique.
/// Applies conditions in order: gross price → discounts → surcharges.
/// Returns None if no gross price condition is found.
pub fn resolve_net_price(
    conditions: &[PricingCondition],
    input: &PriceResolutionInput,
) -> Option<Decimal> {
    let cust_mat_key = format!("{}/{}", input.customer_id, input.material_id);
    let cust_key = input.customer_id.clone();
    let mat_key = input.material_id.clone();

    // Step 1: find gross price (best match: customer+material > material > customer)
    let gross = find_best_condition(
        conditions,
        ConditionType::GrossPrice,
        &cust_mat_key,
        &mat_key,
        &cust_key,
        input.date,
        input.quantity,
    )?;

    let mut net = gross.amount;

    // Step 2: apply discount percentages
    for cond in conditions.iter() {
        if cond.condition_type != ConditionType::DiscountPercent {
            continue;
        }
        if !is_condition_valid(
            cond,
            &cust_mat_key,
            &mat_key,
            &cust_key,
            input.date,
            input.quantity,
        ) {
            continue;
        }
        net *= Decimal::ONE - cond.amount / Decimal::new(100, 0);
    }

    // Step 3: apply discount amounts
    for cond in conditions.iter() {
        if cond.condition_type != ConditionType::DiscountAmount {
            continue;
        }
        if !is_condition_valid(
            cond,
            &cust_mat_key,
            &mat_key,
            &cust_key,
            input.date,
            input.quantity,
        ) {
            continue;
        }
        net -= cond.amount;
    }

    // Step 4: apply surcharges
    for cond in conditions.iter() {
        if cond.condition_type != ConditionType::Surcharge {
            continue;
        }
        if !is_condition_valid(
            cond,
            &cust_mat_key,
            &mat_key,
            &cust_key,
            input.date,
            input.quantity,
        ) {
            continue;
        }
        net += cond.amount;
    }

    if net < Decimal::ZERO {
        Some(Decimal::ZERO)
    } else {
        Some(net.round_dp(2))
    }
}

fn find_best_condition<'a>(
    conditions: &'a [PricingCondition],
    ctype: ConditionType,
    cust_mat: &str,
    mat: &str,
    cust: &str,
    date: NaiveDate,
    qty: Decimal,
) -> Option<&'a PricingCondition> {
    // Priority: customer+material > material > customer.
    // Within each key level, prefer conditions with scale_qty (more specific).
    let mut best: Option<&'a PricingCondition> = None;
    for key in &[cust_mat, mat, cust] {
        for c in conditions.iter() {
            if c.condition_type != ctype
                || c.key_value != **key
                || !is_date_valid(c, date)
                || !is_scale_valid(c, qty)
            {
                continue;
            }
            match best {
                None => best = Some(c),
                Some(prev) if prev.key_value == c.key_value => {
                    let prev_has_scale = prev.scale_qty.is_some();
                    let cur_has_scale = c.scale_qty.is_some();
                    if (!prev_has_scale && cur_has_scale)
                        || (prev_has_scale
                            && cur_has_scale
                            && c.scale_qty.unwrap() > prev.scale_qty.unwrap())
                    {
                        best = Some(c);
                    }
                }
                _ => {}
            }
        }
        if best.is_some() && best.unwrap().key_value == **key {
            break;
        }
    }
    best
}

fn is_condition_valid(
    c: &PricingCondition,
    cust_mat: &str,
    mat: &str,
    cust: &str,
    date: NaiveDate,
    qty: Decimal,
) -> bool {
    (c.key_value == cust_mat || c.key_value == mat || c.key_value == cust)
        && is_date_valid(c, date)
        && is_scale_valid(c, qty)
}

fn is_date_valid(c: &PricingCondition, date: NaiveDate) -> bool {
    date >= c.valid_from && c.valid_to.is_none_or(|to| date <= to)
}

fn is_scale_valid(c: &PricingCondition, qty: Decimal) -> bool {
    c.scale_qty.is_none_or(|min| qty >= min)
}

// ---------------------------------------------------------------------------
// BL4635: Returns Handling
// ---------------------------------------------------------------------------

/// Reason code for a return order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnReason {
    Defective,
    WrongItem,
    CustomerChangedMind,
    DamagedInTransit,
    OverShipped,
    QualityRejection,
}

impl ReturnReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Defective => "defective",
            Self::WrongItem => "wrong_item",
            Self::CustomerChangedMind => "customer_changed_mind",
            Self::DamagedInTransit => "damaged_in_transit",
            Self::OverShipped => "over_shipped",
            Self::QualityRejection => "quality_rejection",
        }
    }
}

/// Input for creating a return order referencing an original sales order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReturnInput {
    pub original_sales_order_id: Uuid,
    pub reason: ReturnReason,
    pub lines: Vec<ReturnLineInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReturnLineInput {
    pub original_line_number: i32,
    pub material_id: Uuid,
    pub return_quantity: Decimal,
}

/// Validate a return order against the original sales order.
pub fn validate_return(return_input: &CreateReturnInput, original: &SalesOrder) -> Result<()> {
    if return_input.lines.is_empty() {
        return Err(PurchasingError::Validation(
            "return must have at least one line".into(),
        ));
    }
    if original.order_type == SalesOrderType::Return {
        return Err(PurchasingError::Validation(
            "cannot create a return against another return order".into(),
        ));
    }
    for rl in &return_input.lines {
        let orig_line = original
            .lines
            .iter()
            .find(|l| l.line_number == rl.original_line_number)
            .ok_or_else(|| {
                PurchasingError::Validation(format!(
                    "original line {} not found in sales order",
                    rl.original_line_number
                ))
            })?;
        if rl.return_quantity <= Decimal::ZERO {
            return Err(PurchasingError::Validation(format!(
                "return line {}: quantity must be positive",
                rl.original_line_number
            )));
        }
        if rl.return_quantity > orig_line.quantity {
            return Err(PurchasingError::Validation(format!(
                "return line {}: return quantity {} exceeds original quantity {}",
                rl.original_line_number, rl.return_quantity, orig_line.quantity
            )));
        }
        if rl.material_id != orig_line.material_id {
            return Err(PurchasingError::Validation(format!(
                "return line {}: material mismatch (expected {}, got {})",
                rl.original_line_number, orig_line.material_id, rl.material_id
            )));
        }
    }
    Ok(())
}

/// Compute the credit value of a return order based on original prices.
pub fn compute_return_credit(return_input: &CreateReturnInput, original: &SalesOrder) -> Decimal {
    let mut credit = Decimal::ZERO;
    for rl in &return_input.lines {
        if let Some(orig_line) = original
            .lines
            .iter()
            .find(|l| l.line_number == rl.original_line_number)
        {
            credit += (rl.return_quantity * orig_line.unit_price).round_dp(2);
        }
    }
    credit
}

// ---------------------------------------------------------------------------
// BL4635 Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4635_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64, scale: u32) -> Decimal {
        let mut d = Decimal::from_i64(n).unwrap() / Decimal::from_i64(10i64.pow(scale)).unwrap();
        d.rescale(2);
        d
    }

    fn sample_sales_order_input() -> CreateSalesOrderInput {
        CreateSalesOrderInput {
            customer_id: Uuid::new_v4(),
            order_type: SalesOrderType::Standard,
            currency: "USD".into(),
            lines: vec![
                CreateSalesOrderLineInput {
                    material_id: Uuid::new_v4(),
                    quantity: dec(1000, 0),
                    unit_price: dec(5000, 2),
                    tax_rate: dec(10, 2),
                    delivery_date: NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
                },
                CreateSalesOrderLineInput {
                    material_id: Uuid::new_v4(),
                    quantity: dec(500, 0),
                    unit_price: dec(10000, 2),
                    tax_rate: dec(10, 2),
                    delivery_date: NaiveDate::from_ymd_opt(2027, 1, 20).unwrap(),
                },
            ],
        }
    }

    /// BL4635 COVERAGE row 204: sales order validation rejects empty orders.
    #[test]
    fn bl4635_sales_order_rejects_empty_lines() {
        let input = CreateSalesOrderInput {
            customer_id: Uuid::new_v4(),
            order_type: SalesOrderType::Standard,
            currency: "USD".into(),
            lines: vec![],
        };
        assert!(validate_sales_order(&input).is_err());
    }

    /// BL4635 COVERAGE row 204: sales order validation rejects negative quantity.
    #[test]
    fn bl4635_sales_order_rejects_negative_quantity() {
        let mut input = sample_sales_order_input();
        input.lines[0].quantity = dec(-100, 0);
        assert!(validate_sales_order(&input).is_err());
    }

    /// BL4635 COVERAGE row 204: sales order totals computed correctly.
    #[test]
    fn bl4635_sales_order_totals_correct() {
        let input = sample_sales_order_input();
        let (net, tax, gross) = compute_sales_order_totals(&input.lines);
        // dec(1000,0)=1000.00, dec(5000,2)=50.00 → 1000×50=50000.00
        // dec(500,0)=500.00, dec(10000,2)=100.00 → 500×100=50000.00
        // total net = 100000.00, tax@10% = 10000.00, gross = 110000.00
        assert_eq!(net, Decimal::new(10000000, 2));
        assert_eq!(tax, Decimal::new(1000000, 2));
        assert_eq!(gross, Decimal::new(11000000, 2));
    }

    /// BL4635 COVERAGE row 204: build_sales_order produces correct structure.
    #[test]
    fn bl4635_build_sales_order_structure() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        assert_eq!(order.status, SalesOrderStatus::Open);
        assert_eq!(order.order_type, SalesOrderType::Standard);
        assert_eq!(order.lines.len(), 2);
        assert_eq!(order.lines[0].line_number, 1);
        assert_eq!(order.lines[1].line_number, 2);
        assert_eq!(order.total_net, Decimal::new(10000000, 2));
    }

    /// BL4635 COVERAGE row 204: sales order status transitions.
    #[test]
    fn bl4635_sales_order_status_transitions() {
        assert!(SalesOrderStatus::Open.can_transition_to(SalesOrderStatus::Confirmed));
        assert!(SalesOrderStatus::Confirmed.can_transition_to(SalesOrderStatus::Delivered));
        assert!(SalesOrderStatus::Delivered.can_transition_to(SalesOrderStatus::Billed));
        assert!(SalesOrderStatus::Billed.can_transition_to(SalesOrderStatus::Completed));
        assert!(!SalesOrderStatus::Completed.can_transition_to(SalesOrderStatus::Open));
        assert!(!SalesOrderStatus::Cancelled.can_transition_to(SalesOrderStatus::Open));
        assert!(SalesOrderStatus::Completed.is_terminal());
        assert!(SalesOrderStatus::Cancelled.is_terminal());
    }

    /// BL4635 COVERAGE row 205: pricing resolves gross price from conditions.
    #[test]
    fn bl4635_pricing_resolves_gross_price() {
        let conditions = vec![PricingCondition {
            condition_type: ConditionType::GrossPrice,
            key_combination: "material".into(),
            key_value: "MAT001".into(),
            amount: dec(10000, 2),
            valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            valid_to: None,
            scale_qty: None,
        }];
        let input = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(100, 0),
            date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
        };
        let price = resolve_net_price(&conditions, &input);
        assert_eq!(price.unwrap(), Decimal::new(10000, 2));
    }

    /// BL4635 COVERAGE row 205: pricing applies discount percentage.
    #[test]
    fn bl4635_pricing_applies_discount_percent() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "material".into(),
                key_value: "MAT001".into(),
                amount: dec(10000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: None,
            },
            PricingCondition {
                condition_type: ConditionType::DiscountPercent,
                key_combination: "customer".into(),
                key_value: "CUST001".into(),
                amount: dec(1000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: None,
            },
        ];
        let input = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(100, 0),
            date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
        };
        let price = resolve_net_price(&conditions, &input);
        assert_eq!(price.unwrap(), Decimal::new(9000, 2));
    }

    /// BL4635 COVERAGE row 205: pricing prefers customer+material over material-only.
    #[test]
    fn bl4635_pricing_customer_material_priority() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "material".into(),
                key_value: "MAT001".into(),
                amount: dec(10000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: None,
            },
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "customer/material".into(),
                key_value: "CUST001/MAT001".into(),
                amount: dec(8000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: None,
            },
        ];
        let input = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(100, 0),
            date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
        };
        let price = resolve_net_price(&conditions, &input);
        assert_eq!(price.unwrap(), Decimal::new(8000, 2));
    }

    /// BL4635 COVERAGE row 205: pricing respects validity dates.
    #[test]
    fn bl4635_pricing_respects_validity_dates() {
        let conditions = vec![PricingCondition {
            condition_type: ConditionType::GrossPrice,
            key_combination: "material".into(),
            key_value: "MAT001".into(),
            amount: dec(10000, 2),
            valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            valid_to: Some(NaiveDate::from_ymd_opt(2027, 6, 30).unwrap()),
            scale_qty: None,
        }];
        let input = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(100, 0),
            date: NaiveDate::from_ymd_opt(2027, 7, 1).unwrap(),
        };
        assert_eq!(resolve_net_price(&conditions, &input), None);
    }

    /// BL4635 COVERAGE row 205: pricing respects scale quantities.
    #[test]
    fn bl4635_pricing_scale_quantity() {
        let conditions = vec![
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "material".into(),
                key_value: "MAT001".into(),
                amount: dec(10000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: None,
            },
            PricingCondition {
                condition_type: ConditionType::GrossPrice,
                key_combination: "material".into(),
                key_value: "MAT001".into(),
                amount: dec(8000, 2),
                valid_from: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                scale_qty: Some(dec(10000, 2)), // 100.00 minimum quantity
            },
        ];
        let input_small = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(50, 0),
            date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
        };
        let input_large = PriceResolutionInput {
            customer_id: "CUST001".into(),
            material_id: "MAT001".into(),
            quantity: dec(200, 0),
            date: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
        };
        assert_eq!(
            resolve_net_price(&conditions, &input_small).unwrap(),
            Decimal::new(10000, 2)
        );
        // dec(200,0)=200.00 >= scale_qty 100 → negotiated price 80.00
        assert_eq!(
            resolve_net_price(&conditions, &input_large).unwrap(),
            Decimal::new(8000, 2)
        );
    }

    /// BL4635 COVERAGE row 211: return validation rejects empty lines.
    #[test]
    fn bl4635_return_rejects_empty_lines() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::Defective,
            lines: vec![],
        };
        assert!(validate_return(&ret, &order).is_err());
    }

    /// BL4635 COVERAGE row 211: return validation rejects quantity exceeding original.
    #[test]
    fn bl4635_return_rejects_excess_quantity() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::Defective,
            lines: vec![ReturnLineInput {
                original_line_number: 1,
                material_id: order.lines[0].material_id,
                return_quantity: dec(9999, 0),
            }],
        };
        assert!(validate_return(&ret, &order).is_err());
    }

    /// BL4635 COVERAGE row 211: return validation rejects material mismatch.
    #[test]
    fn bl4635_return_rejects_material_mismatch() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::WrongItem,
            lines: vec![ReturnLineInput {
                original_line_number: 1,
                material_id: Uuid::new_v4(),
                return_quantity: dec(500, 0),
            }],
        };
        assert!(validate_return(&ret, &order).is_err());
    }

    /// BL4635 COVERAGE row 211: return validation rejects return-against-return.
    #[test]
    fn bl4635_return_rejects_return_against_return() {
        let tenant = Uuid::new_v4();
        let mut input = sample_sales_order_input();
        input.order_type = SalesOrderType::Return;
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::Defective,
            lines: vec![ReturnLineInput {
                original_line_number: 1,
                material_id: order.lines[0].material_id,
                return_quantity: dec(500, 0),
            }],
        };
        assert!(validate_return(&ret, &order).is_err());
    }

    /// BL4635 COVERAGE row 211: return credit computed from original prices.
    #[test]
    fn bl4635_return_credit_computed_correctly() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::Defective,
            lines: vec![
                ReturnLineInput {
                    original_line_number: 1,
                    material_id: order.lines[0].material_id,
                    return_quantity: dec(500, 0),
                },
                ReturnLineInput {
                    original_line_number: 2,
                    material_id: order.lines[1].material_id,
                    return_quantity: dec(200, 0),
                },
            ],
        };
        let credit = compute_return_credit(&ret, &order);
        // dec(500,0)=500.00 × 50.00 = 25000.00; dec(200,0)=200.00 × 100.00 = 20000.00; total = 45000.00
        assert_eq!(credit, Decimal::new(4500000, 2));
    }

    /// BL4635 COVERAGE row 211: valid return passes validation.
    #[test]
    fn bl4635_valid_return_passes_validation() {
        let tenant = Uuid::new_v4();
        let input = sample_sales_order_input();
        let order = build_sales_order(tenant, &input).unwrap();
        let ret = CreateReturnInput {
            original_sales_order_id: order.id,
            reason: ReturnReason::CustomerChangedMind,
            lines: vec![ReturnLineInput {
                original_line_number: 1,
                material_id: order.lines[0].material_id,
                return_quantity: dec(300, 0),
            }],
        };
        assert!(validate_return(&ret, &order).is_ok());
    }
}
