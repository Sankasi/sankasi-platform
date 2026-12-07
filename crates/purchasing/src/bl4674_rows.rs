//! BL4674: COVERAGE rows 206, 213, 224, 227 (SAP SD/MM logistics)
//!
//! - Row #206: Billing (invoices, credit memos, pro forma)
//! - Row #213: Third-party order processing
//! - Row #224: Source list and quota arrangement
//! - Row #227: Service entry sheets

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------------------
// Row #206: Billing (invoices, credit memos, pro forma)
// ---------------------------------------------------------------------------

/// Kind of billing document produced from a sales order or delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingDocType {
    Invoice,
    CreditMemo,
    DebitMemo,
    ProFormaInvoice,
}

impl BillingDocType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::CreditMemo => "credit_memo",
            Self::DebitMemo => "debit_memo",
            Self::ProFormaInvoice => "pro_forma",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "invoice" => Some(Self::Invoice),
            "credit_memo" => Some(Self::CreditMemo),
            "debit_memo" => Some(Self::DebitMemo),
            "pro_forma" => Some(Self::ProFormaInvoice),
            _ => None,
        }
    }

    /// Pro forma documents never post to accounting; the rest do.
    pub fn posts_to_accounting(&self) -> bool {
        !matches!(self, Self::ProFormaInvoice)
    }

    /// Credit memos reduce the customer balance; the rest increase it.
    pub fn sign(&self) -> i8 {
        match self {
            Self::CreditMemo => -1,
            _ => 1,
        }
    }
}

/// A line on a billing document.
#[derive(Debug, Clone)]
pub struct BillingLine {
    pub material_id: Uuid,
    pub quantity: Decimal,
    pub unit_price: Decimal,
}

impl BillingLine {
    pub fn line_total(&self) -> Decimal {
        self.quantity * self.unit_price
    }
}

/// Input for creating a billing document.
#[derive(Debug, Clone)]
pub struct CreateBillingDocInput {
    pub doc_type: BillingDocType,
    pub currency_code: String,
    pub lines: Vec<BillingLine>,
    pub billing_date: NaiveDate,
}

/// A billing document (invoice, credit/debit memo or pro forma).
#[derive(Debug, Clone)]
pub struct BillingDocument {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub doc_number: String,
    pub doc_type: BillingDocType,
    pub currency_code: String,
    pub net_amount: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub billing_date: NaiveDate,
}

/// Tax rate applied to billing lines (10%).
pub const BILLING_TAX_RATE: Decimal = Decimal::from_parts(10, 0, 0, false, 2);

/// Validate a billing document input.
pub fn validate_billing_doc(input: &CreateBillingDocInput) -> Result<()> {
    if input.lines.is_empty() {
        return Err("billing document must have at least one line".into());
    }
    if input.currency_code.len() != 3 {
        return Err("currency code must be 3 characters".into());
    }
    for (i, line) in input.lines.iter().enumerate() {
        if line.quantity <= Decimal::ZERO {
            return Err(format!("billing line {} quantity must be positive", i));
        }
        if line.unit_price < Decimal::ZERO {
            return Err(format!(
                "billing line {} unit_price must be non-negative",
                i
            ));
        }
    }
    Ok(())
}

/// Build a billing document from validated input.
pub fn build_billing_doc(
    tenant_id: Uuid,
    doc_number: &str,
    input: &CreateBillingDocInput,
) -> Result<BillingDocument> {
    validate_billing_doc(input)?;
    let net: Decimal = input.lines.iter().map(|l| l.line_total()).sum();
    let tax = net * BILLING_TAX_RATE;
    let total = net + tax;
    let signed_total = Decimal::from(input.doc_type.sign()) * total;
    Ok(BillingDocument {
        id: Uuid::new_v4(),
        tenant_id,
        doc_number: doc_number.to_string(),
        doc_type: input.doc_type,
        currency_code: input.currency_code.clone(),
        net_amount: net,
        tax_amount: tax,
        total_amount: signed_total,
        billing_date: input.billing_date,
    })
}

// ---------------------------------------------------------------------------
// Row #213: Third-party order processing
// ---------------------------------------------------------------------------

/// Status of a third-party order item (vendor ships direct to customer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThirdPartyStatus {
    PurchaseOrderCreated,
    VendorAcknowledged,
    ShippedToCustomer,
    Invoiced,
    Completed,
}

impl ThirdPartyStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PurchaseOrderCreated => "po_created",
            Self::VendorAcknowledged => "vendor_acknowledged",
            Self::ShippedToCustomer => "shipped",
            Self::Invoiced => "invoiced",
            Self::Completed => "completed",
        }
    }

    /// Valid progressions of the third-party flow.
    pub fn can_transition_to(self, to: Self) -> bool {
        use ThirdPartyStatus::*;
        matches!(
            (self, to),
            (PurchaseOrderCreated, VendorAcknowledged)
                | (VendorAcknowledged, ShippedToCustomer)
                | (ShippedToCustomer, Invoiced)
                | (Invoiced, Completed)
        )
    }
}

/// A third-party order item: customer order fulfilled by an external vendor.
#[derive(Debug, Clone)]
pub struct ThirdPartyOrderItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub vendor_id: Uuid,
    pub material_id: Uuid,
    pub quantity: Decimal,
    pub vendor_price: Decimal,
    pub customer_price: Decimal,
    pub status: ThirdPartyStatus,
}

/// Validate a third-party order item.
pub fn validate_third_party_item(item: &ThirdPartyOrderItem) -> Result<()> {
    if item.quantity <= Decimal::ZERO {
        return Err("third-party quantity must be positive".into());
    }
    if item.customer_id == item.vendor_id {
        return Err("third-party customer and vendor must differ".into());
    }
    if item.customer_price < item.vendor_price {
        return Err("third-party customer price below vendor price loses margin".into());
    }
    Ok(())
}

/// Margin earned on a third-party item.
pub fn third_party_margin(item: &ThirdPartyOrderItem) -> Decimal {
    (item.customer_price - item.vendor_price) * item.quantity
}

// ---------------------------------------------------------------------------
// Row #224: Source list and quota arrangement
// ---------------------------------------------------------------------------

/// A permitted source for a material over a validity window.
#[derive(Debug, Clone)]
pub struct SourceListEntry {
    pub vendor_id: Uuid,
    pub valid_from: NaiveDate,
    pub valid_to: NaiveDate,
    pub fixed: bool,
}

/// Quota arrangement allocating required quantity across sources.
#[derive(Debug, Clone)]
pub struct QuotaArrangement {
    pub material_id: Uuid,
    pub entries: Vec<(Uuid, u32)>, // (vendor_id, quota percentage weight)
}

/// Validate a source list entry.
pub fn validate_source_list_entry(e: &SourceListEntry) -> Result<()> {
    if e.valid_to < e.valid_from {
        return Err("source list valid_to must be >= valid_from".into());
    }
    Ok(())
}

/// Validate a quota arrangement: at least one entry, weights sum > 0.
pub fn validate_quota_arrangement(q: &QuotaArrangement) -> Result<()> {
    if q.entries.is_empty() {
        return Err("quota arrangement must have at least one source".into());
    }
    if q.entries.iter().any(|(_, w)| *w == 0) {
        return Err("quota weights must be positive".into());
    }
    Ok(())
}

/// Allocate `required_qty` across quota sources proportionally to weights;
/// the remainder goes to the first source. Returns (vendor_id, qty) pairs.
pub fn allocate_by_quota(
    q: &QuotaArrangement,
    required_qty: Decimal,
) -> Result<Vec<(Uuid, Decimal)>> {
    validate_quota_arrangement(q)?;
    let total_weight: u32 = q.entries.iter().map(|(_, w)| w).sum();
    let mut out = Vec::new();
    let mut allocated = Decimal::ZERO;
    for (i, (vendor, w)) in q.entries.iter().enumerate() {
        let share = if i + 1 == q.entries.len() {
            required_qty - allocated
        } else {
            required_qty * Decimal::from(*w) / Decimal::from(total_weight)
        };
        allocated += share;
        out.push((*vendor, share));
    }
    Ok(out)
}

/// Pick the source for a requisition on `date`: a fixed source wins,
/// otherwise the only vendor valid on the date; None when ambiguous/none.
pub fn select_source(entries: &[SourceListEntry], date: NaiveDate) -> Option<Uuid> {
    let valid: Vec<&SourceListEntry> = entries
        .iter()
        .filter(|e| e.valid_from <= date && date <= e.valid_to)
        .collect();
    if let Some(fixed) = valid.iter().find(|e| e.fixed) {
        return Some(fixed.vendor_id);
    }
    if valid.len() == 1 {
        return Some(valid[0].vendor_id);
    }
    None
}

// ---------------------------------------------------------------------------
// Row #227: Service entry sheets
// ---------------------------------------------------------------------------

/// Status of a service entry sheet (external services performed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceEntryStatus {
    Draft,
    Approved,
    Rejected,
}

impl ServiceEntryStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }
}

/// One line of performed service on an entry sheet.
#[derive(Debug, Clone)]
pub struct ServiceEntryLine {
    pub service_spec: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
}

impl ServiceEntryLine {
    pub fn line_total(&self) -> Decimal {
        self.quantity * self.unit_price
    }
}

/// A service entry sheet against a purchase order.
#[derive(Debug, Clone)]
pub struct ServiceEntrySheet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub po_id: Uuid,
    pub status: ServiceEntryStatus,
    pub lines: Vec<ServiceEntryLine>,
}

/// Validate a service entry sheet.
pub fn validate_service_entry_sheet(sheet: &ServiceEntrySheet) -> Result<()> {
    if sheet.lines.is_empty() {
        return Err("service entry sheet must have at least one line".into());
    }
    for (i, l) in sheet.lines.iter().enumerate() {
        if l.quantity <= Decimal::ZERO {
            return Err(format!(
                "service entry line {} quantity must be positive",
                i
            ));
        }
        if l.unit_price < Decimal::ZERO {
            return Err(format!(
                "service entry line {} unit_price must be non-negative",
                i
            ));
        }
        if l.service_spec.trim().is_empty() {
            return Err(format!("service entry line {} needs a service spec", i));
        }
    }
    Ok(())
}

/// Total value of an approved sheet (None while still draft/rejected).
pub fn service_entry_sheet_total(sheet: &ServiceEntrySheet) -> Result<Decimal> {
    validate_service_entry_sheet(sheet)?;
    if sheet.status != ServiceEntryStatus::Approved {
        return Err("service entry sheet must be approved before acceptance".into());
    }
    Ok(sheet.lines.iter().map(|l| l.line_total()).sum())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4674_tests {
    use super::*;

    fn dec(n: i64) -> Decimal {
        Decimal::from(n)
    }

    // --- Row #206: Billing ---

    #[test]
    fn bl4674_billing_doc_type_round_trip() {
        for d in [
            BillingDocType::Invoice,
            BillingDocType::CreditMemo,
            BillingDocType::DebitMemo,
            BillingDocType::ProFormaInvoice,
        ] {
            assert_eq!(BillingDocType::parse(d.as_str()), Some(d));
        }
        assert_eq!(BillingDocType::parse("bogus"), None);
    }

    #[test]
    fn bl4674_pro_forma_does_not_post_to_accounting() {
        assert!(BillingDocType::Invoice.posts_to_accounting());
        assert!(!BillingDocType::ProFormaInvoice.posts_to_accounting());
        assert_eq!(BillingDocType::CreditMemo.sign(), -1);
        assert_eq!(BillingDocType::Invoice.sign(), 1);
    }

    #[test]
    fn bl4674_build_billing_doc_totals() {
        let input = CreateBillingDocInput {
            doc_type: BillingDocType::Invoice,
            currency_code: "USD".into(),
            lines: vec![
                BillingLine {
                    material_id: Uuid::new_v4(),
                    quantity: dec(2),
                    unit_price: dec(100),
                },
                BillingLine {
                    material_id: Uuid::new_v4(),
                    quantity: dec(1),
                    unit_price: dec(50),
                },
            ],
            billing_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
        };
        let doc = build_billing_doc(Uuid::new_v4(), "90000001", &input).unwrap();
        assert_eq!(doc.net_amount, dec(250));
        assert_eq!(doc.tax_amount, dec(25));
        assert_eq!(doc.total_amount, dec(275));
    }

    #[test]
    fn bl4674_credit_memo_total_is_negative() {
        let input = CreateBillingDocInput {
            doc_type: BillingDocType::CreditMemo,
            currency_code: "USD".into(),
            lines: vec![BillingLine {
                material_id: Uuid::new_v4(),
                quantity: dec(1),
                unit_price: dec(40),
            }],
            billing_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
        };
        let doc = build_billing_doc(Uuid::new_v4(), "90000002", &input).unwrap();
        assert_eq!(doc.total_amount, dec(-44));
    }

    #[test]
    fn bl4674_billing_rejects_empty_lines_and_bad_currency() {
        let base = CreateBillingDocInput {
            doc_type: BillingDocType::Invoice,
            currency_code: "USD".into(),
            lines: vec![],
            billing_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
        };
        assert!(validate_billing_doc(&base).is_err());
        let bad_cc = CreateBillingDocInput {
            currency_code: "US".into(),
            ..base.clone()
        };
        assert!(validate_billing_doc(&bad_cc).is_err());
        let neg_qty = CreateBillingDocInput {
            lines: vec![BillingLine {
                material_id: Uuid::new_v4(),
                quantity: dec(0),
                unit_price: dec(1),
            }],
            ..base
        };
        assert!(validate_billing_doc(&neg_qty).is_err());
    }

    // --- Row #213: Third-party order processing ---

    fn tp_item() -> ThirdPartyOrderItem {
        ThirdPartyOrderItem {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            vendor_id: Uuid::new_v4(),
            material_id: Uuid::new_v4(),
            quantity: dec(5),
            vendor_price: dec(80),
            customer_price: dec(100),
            status: ThirdPartyStatus::PurchaseOrderCreated,
        }
    }

    #[test]
    fn bl4674_third_party_validates_clean_item() {
        assert!(validate_third_party_item(&tp_item()).is_ok());
    }

    #[test]
    fn bl4674_third_party_rejects_same_customer_vendor() {
        let mut item = tp_item();
        item.vendor_id = item.customer_id;
        assert!(validate_third_party_item(&item).is_err());
    }

    #[test]
    fn bl4674_third_party_rejects_negative_margin() {
        let mut item = tp_item();
        item.customer_price = dec(50);
        assert!(validate_third_party_item(&item).is_err());
    }

    #[test]
    fn bl4674_third_party_margin() {
        let item = tp_item();
        assert_eq!(third_party_margin(&item), dec(100));
    }

    #[test]
    fn bl4674_third_party_status_flow() {
        let flow = [
            ThirdPartyStatus::PurchaseOrderCreated,
            ThirdPartyStatus::VendorAcknowledged,
            ThirdPartyStatus::ShippedToCustomer,
            ThirdPartyStatus::Invoiced,
            ThirdPartyStatus::Completed,
        ];
        for w in flow.windows(2) {
            assert!(w[0].can_transition_to(w[1]));
        }
        assert!(
            !ThirdPartyStatus::PurchaseOrderCreated.can_transition_to(ThirdPartyStatus::Completed)
        );
        assert!(!ThirdPartyStatus::Completed.can_transition_to(ThirdPartyStatus::Invoiced));
    }

    // --- Row #224: Source list and quota arrangement ---

    #[test]
    fn bl4674_source_list_rejects_inverted_window() {
        let e = SourceListEntry {
            vendor_id: Uuid::new_v4(),
            valid_from: NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
            valid_to: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            fixed: false,
        };
        assert!(validate_source_list_entry(&e).is_err());
    }

    #[test]
    fn bl4674_select_source_fixed_wins() {
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let entries = vec![
            SourceListEntry {
                vendor_id: v1,
                valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                valid_to: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                fixed: false,
            },
            SourceListEntry {
                vendor_id: v2,
                valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                valid_to: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                fixed: true,
            },
        ];
        let d = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        assert_eq!(select_source(&entries, d), Some(v2));
    }

    #[test]
    fn bl4674_select_source_single_valid() {
        let v1 = Uuid::new_v4();
        let entries = vec![SourceListEntry {
            vendor_id: v1,
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            valid_to: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            fixed: false,
        }];
        let in_window = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let out_window = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
        assert_eq!(select_source(&entries, in_window), Some(v1));
        assert_eq!(select_source(&entries, out_window), None);
    }

    #[test]
    fn bl4674_quota_allocation_proportional_with_remainder() {
        let v1 = Uuid::new_v4();
        let v2 = Uuid::new_v4();
        let q = QuotaArrangement {
            material_id: Uuid::new_v4(),
            entries: vec![(v1, 60), (v2, 40)],
        };
        let out = allocate_by_quota(&q, dec(100)).unwrap();
        assert_eq!(out, vec![(v1, dec(60)), (v2, dec(40))]);
        // 10 units / 60-40: 6 and 4
        let out = allocate_by_quota(&q, dec(10)).unwrap();
        assert_eq!(out, vec![(v1, dec(6)), (v2, dec(4))]);
        // remainder goes to last source: 7 units -> 4.2 and 2.8
        let out = allocate_by_quota(&q, dec(7)).unwrap();
        assert_eq!(out[0].1, Decimal::from_str_exact("4.2").unwrap());
        assert_eq!(out[1].1, Decimal::from_str_exact("2.8").unwrap());
    }

    #[test]
    fn bl4674_quota_rejects_empty_and_zero_weights() {
        let empty = QuotaArrangement {
            material_id: Uuid::new_v4(),
            entries: vec![],
        };
        assert!(validate_quota_arrangement(&empty).is_err());
        let zero = QuotaArrangement {
            material_id: Uuid::new_v4(),
            entries: vec![(Uuid::new_v4(), 0)],
        };
        assert!(validate_quota_arrangement(&zero).is_err());
    }

    // --- Row #227: Service entry sheets ---

    fn sheet(status: ServiceEntryStatus) -> ServiceEntrySheet {
        ServiceEntrySheet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            po_id: Uuid::new_v4(),
            status,
            lines: vec![
                ServiceEntryLine {
                    service_spec: "consulting".into(),
                    quantity: dec(10),
                    unit_price: dec(150),
                },
                ServiceEntryLine {
                    service_spec: "support".into(),
                    quantity: dec(2),
                    unit_price: dec(100),
                },
            ],
        }
    }

    #[test]
    fn bl4674_service_entry_approved_total() {
        let s = sheet(ServiceEntryStatus::Approved);
        assert_eq!(service_entry_sheet_total(&s).unwrap(), dec(1700));
    }

    #[test]
    fn bl4674_service_entry_rejects_draft_before_acceptance() {
        let s = sheet(ServiceEntryStatus::Draft);
        assert!(service_entry_sheet_total(&s).is_err());
        let r = sheet(ServiceEntryStatus::Rejected);
        assert!(service_entry_sheet_total(&r).is_err());
    }

    #[test]
    fn bl4674_service_entry_rejects_empty_and_bad_lines() {
        let mut s = sheet(ServiceEntryStatus::Approved);
        s.lines.clear();
        assert!(validate_service_entry_sheet(&s).is_err());
        let mut s = sheet(ServiceEntryStatus::Approved);
        s.lines[0].quantity = dec(0);
        assert!(validate_service_entry_sheet(&s).is_err());
        let mut s = sheet(ServiceEntryStatus::Approved);
        s.lines[0].service_spec = "  ".into();
        assert!(validate_service_entry_sheet(&s).is_err());
    }

    #[test]
    fn bl4674_service_entry_status_round_trip() {
        for st in [
            ServiceEntryStatus::Draft,
            ServiceEntryStatus::Approved,
            ServiceEntryStatus::Rejected,
        ] {
            assert!(!st.as_str().is_empty());
        }
    }
}
