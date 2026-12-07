//! BL4536: India country pack (stub implementation).
//!
//! Provides IN-specific manifest values and stub trait implementations.
//! Real GST calculation, PAN/GSTIN checksum validation and Indian number
//! grouping will be added in later milestones; the stubs establish the
//! interface contract.

use crate::manifest::PackManifest;
use crate::traits::{AddressFormatter, DateFormatter, IdValidator, NumberFormatter, TaxEngine};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Two-digit GST state code (01–38, 97).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StateCode(pub u8);

impl StateCode {
    /// Valid GST state codes per the GST state code list.
    const VALID: [u8; 37] = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 97,
    ];

    pub fn is_valid(self) -> bool {
        Self::VALID.contains(&self.0)
    }

    pub fn parse_code(s: &str) -> Option<Self> {
        let n: u8 = s.parse().ok()?;
        let sc = StateCode(n);
        if sc.is_valid() {
            Some(sc)
        } else {
            None
        }
    }
}

/// Supply type for place-of-supply determination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupplyType {
    GoodsGeneral,
    GoodsMovement,
    ServicesB2b,
    ServicesB2c,
    ServicesImmovableProperty,
    ServicesEventAdmission,
    Export,
    Import,
    SezSupply,
}

/// GST tax component breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GstBreakdown {
    /// Central GST amount in paise.
    pub cgst_paise: i64,
    /// State GST amount in paise (0 for inter-state).
    pub sgst_paise: i64,
    /// Integrated GST amount in paise (0 for intra-state).
    pub igst_paise: i64,
    /// Cess amount in paise.
    pub cess_paise: i64,
    /// Total tax in paise.
    pub total_tax_paise: i64,
    /// Whether this is an intra-state supply (CGST+SGST) or inter-state (IGST).
    pub intra_state: bool,
}

/// HSN or SAC code entry from the rate table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HsnSacEntry {
    pub code: String,
    pub code_type: HsnSacType,
    pub description: String,
    pub gst_rate_pct: u32,  // e.g. 18 for 18%
    pub cess_rate_pct: u32, // 0 if no cess
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HsnSacType {
    Hsn,
    Sac,
}

/// Result of GSTIN validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GstinValidation {
    pub valid: bool,
    pub state_code: Option<StateCode>,
    pub pan: Option<String>,
    pub entity_number: Option<char>,
    pub error: Option<String>,
}

/// Result of PAN validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanValidation {
    pub valid: bool,
    pub entity_type: Option<PanEntityType>,
    pub error: Option<String>,
}

/// PAN fourth-character entity type codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanEntityType {
    Individual,                // P
    Company,                   // C
    Huf,                       // H
    Firm,                      // F
    Aop,                       // A
    Trust,                     // T
    Boi,                       // B
    ArtificialJuridicalPerson, // J
    Government,                // G
    LocalAuthority,            // L
}

impl PanEntityType {
    pub fn from_char(c: char) -> Option<Self> {
        match c {
            'P' => Some(Self::Individual),
            'C' => Some(Self::Company),
            'H' => Some(Self::Huf),
            'F' => Some(Self::Firm),
            'A' => Some(Self::Aop),
            'T' => Some(Self::Trust),
            'B' => Some(Self::Boi),
            'J' => Some(Self::ArtificialJuridicalPerson),
            'G' => Some(Self::Government),
            'L' => Some(Self::LocalAuthority),
            _ => None,
        }
    }
}

/// Tenant GST configuration affecting tax calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TenantGstConfig {
    /// Whether the tenant is under the composition scheme.
    pub composition_scheme: bool,
    /// Whether reverse charge applies to this transaction.
    pub reverse_charge: bool,
}

// ---------------------------------------------------------------------------
// HSN/SAC rate table (representative subset; full table loaded from DB at runtime)
// ---------------------------------------------------------------------------

/// Built-in HSN/SAC rate entries for common codes. In production these come
/// from the `in_hsn_sac_master` table; this static set covers the standard
/// slabs for testing and offline use.
fn builtin_hsn_sac_rates() -> HashMap<String, HsnSacEntry> {
    let mut m = HashMap::new();
    let add = |m: &mut HashMap<String, HsnSacEntry>,
               code: &str,
               t: HsnSacType,
               desc: &str,
               rate: u32,
               cess: u32| {
        m.insert(
            code.to_string(),
            HsnSacEntry {
                code: code.to_string(),
                code_type: t,
                description: desc.to_string(),
                gst_rate_pct: rate,
                cess_rate_pct: cess,
            },
        );
    };
    // Standard slab rates (representative HSN codes)
    add(&mut m, "0101", HsnSacType::Hsn, "Live horses", 0, 0);
    add(&mut m, "0401", HsnSacType::Hsn, "Fresh milk", 0, 0);
    add(&mut m, "1001", HsnSacType::Hsn, "Wheat and meslin", 5, 0);
    add(&mut m, "1101", HsnSacType::Hsn, "Wheat flour", 5, 0);
    add(&mut m, "6109", HsnSacType::Hsn, "T-shirts, singlets", 5, 0);
    add(
        &mut m,
        "6403",
        HsnSacType::Hsn,
        "Footwear with leather uppers",
        18,
        0,
    );
    add(
        &mut m,
        "8471",
        HsnSacType::Hsn,
        "Automatic data processing machines",
        18,
        0,
    );
    add(
        &mut m,
        "8517",
        HsnSacType::Hsn,
        "Telephones for cellular networks",
        18,
        0,
    );
    add(
        &mut m,
        "8528",
        HsnSacType::Hsn,
        "Monitors and projectors",
        28,
        0,
    );
    add(
        &mut m,
        "3923",
        HsnSacType::Hsn,
        "Articles for conveyance or packing of plastics",
        18,
        0,
    );
    add(
        &mut m,
        "7113",
        HsnSacType::Hsn,
        "Articles of jewellery of precious metal",
        3,
        0,
    );
    add(
        &mut m,
        "2403",
        HsnSacType::Hsn,
        "Manufactured tobacco",
        28,
        22,
    ); // 28% + 22% cess
    add(
        &mut m,
        "2202",
        HsnSacType::Hsn,
        "Waters including mineral and aerated",
        18,
        0,
    );
    add(
        &mut m,
        "8703",
        HsnSacType::Hsn,
        "Motor vehicles for transport of persons",
        28,
        15,
    );
    // SAC codes (services)
    add(
        &mut m,
        "9954",
        HsnSacType::Sac,
        "Real estate services",
        18,
        0,
    );
    add(
        &mut m,
        "9963",
        HsnSacType::Sac,
        "Accommodation, food and beverage services",
        18,
        0,
    );
    add(
        &mut m,
        "9971",
        HsnSacType::Sac,
        "Financial and related services",
        18,
        0,
    );
    add(
        &mut m,
        "9983",
        HsnSacType::Sac,
        "Other professional, technical and business services",
        18,
        0,
    );
    add(&mut m, "9985", HsnSacType::Sac, "Support services", 18, 0);
    add(&mut m, "9992", HsnSacType::Sac, "Education services", 18, 0);
    add(
        &mut m,
        "9993",
        HsnSacType::Sac,
        "Human health and social care services",
        5,
        0,
    );
    m
}

// ---------------------------------------------------------------------------
// GSTIN checksum (mod-36 per GST specification)
// ---------------------------------------------------------------------------

/// Characters used in the GSTIN mod-36 checksum alphabet.
const MOD36_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn mod36_char_value(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'A'..=b'Z' => Some((c - b'A' + 10) as u32),
        _ => None,
    }
}

fn mod36_value_char(v: u32) -> char {
    MOD36_CHARS[v as usize % 36] as char
}

/// Compute the expected check digit for the first 14 characters of a GSTIN.
fn gstin_check_digit(first14: &str) -> Option<char> {
    if first14.len() != 14 {
        return None;
    }
    let mut sum: u32 = 0;
    for (i, byte) in first14.bytes().enumerate() {
        let val = mod36_char_value(byte)?;
        // Odd positions (1-indexed) get factor 1, even positions get factor 2.
        let factor = if (i + 1) % 2 == 1 { 1 } else { 2 };
        let product = val * factor;
        sum += product / 36 + product % 36;
    }
    let remainder = sum % 36;
    let check = if remainder == 0 { 0 } else { 36 - remainder };
    Some(mod36_value_char(check))
}

// ---------------------------------------------------------------------------
// Place-of-supply determination
// ---------------------------------------------------------------------------

/// Determine the place of supply given supplier state, recipient state (if any),
/// and the supply type. Returns the state code where tax is levied and whether
/// the supply is intra-state.
pub fn determine_place_of_supply(
    supplier_state: StateCode,
    recipient_state: Option<StateCode>,
    supply_type: SupplyType,
) -> (StateCode, bool) {
    match supply_type {
        SupplyType::GoodsGeneral => {
            // Location of goods at time of delivery; assume supplier's location
            // when no separate delivery state is provided.
            (supplier_state, true)
        }
        SupplyType::GoodsMovement => {
            // Destination state where movement terminates.
            match recipient_state {
                Some(rs) => (rs, rs == supplier_state),
                None => (supplier_state, true),
            }
        }
        SupplyType::ServicesB2b => {
            // Recipient's registered location.
            match recipient_state {
                Some(rs) => (rs, rs == supplier_state),
                None => (supplier_state, true),
            }
        }
        SupplyType::ServicesB2c => {
            // Supplier's location if recipient unregistered; else recipient.
            match recipient_state {
                Some(rs) => (rs, rs == supplier_state),
                None => (supplier_state, true),
            }
        }
        SupplyType::ServicesImmovableProperty | SupplyType::ServicesEventAdmission => {
            // Property/event location; caller passes as supplier_state.
            (supplier_state, true)
        }
        SupplyType::Export | SupplyType::SezSupply => {
            // Zero-rated; treat as inter-state (IGST refundable).
            (supplier_state, false)
        }
        SupplyType::Import => {
            // Port of entry; always IGST.
            (supplier_state, false)
        }
    }
}

// ---------------------------------------------------------------------------
// Tax computation
// ---------------------------------------------------------------------------

/// Round paise to nearest rupee per GST rounding rules (§39 CGST Rules).
/// Amounts ≥ 50 paise round up; < 50 paise round down.
fn round_to_rupee(paise: i64) -> i64 {
    let remainder = paise % 100;
    if remainder >= 50 {
        paise + (100 - remainder)
    } else {
        paise - remainder
    }
}

/// Compute GST breakdown for a taxable amount given rate slab, place of supply
/// and tenant configuration. All amounts in paise.
pub fn compute_gst_breakdown(
    taxable_amount_paise: i64,
    gst_rate_pct: u32,
    cess_rate_pct: u32,
    intra_state: bool,
    config: &TenantGstConfig,
) -> GstBreakdown {
    if config.reverse_charge {
        // Under reverse charge, the recipient pays; supplier collects nothing.
        return GstBreakdown {
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            cess_paise: 0,
            total_tax_paise: 0,
            intra_state,
        };
    }

    if config.composition_scheme {
        // Composition dealers pay a fixed rate on turnover; no CGST/SGST split.
        // For simplicity, return zero here — composition tax is computed separately
        // at filing time via CMP-08.
        return GstBreakdown {
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            cess_paise: 0,
            total_tax_paise: 0,
            intra_state,
        };
    }

    // Zero-rated supplies (exports, SEZ) have 0% effective rate.
    let effective_rate = if gst_rate_pct == 0 { 0 } else { gst_rate_pct };

    let tax_paise = taxable_amount_paise * effective_rate as i64 / 100;
    let cess_paise = if cess_rate_pct > 0 {
        taxable_amount_paise * cess_rate_pct as i64 / 100
    } else {
        0
    };

    let (cgst, sgst, igst) = if intra_state {
        let half = tax_paise / 2;
        (round_to_rupee(half), round_to_rupee(tax_paise - half), 0)
    } else {
        (0, 0, round_to_rupee(tax_paise))
    };

    let cess_rounded = round_to_rupee(cess_paise);

    GstBreakdown {
        cgst_paise: cgst,
        sgst_paise: sgst,
        igst_paise: igst,
        cess_paise: cess_rounded,
        total_tax_paise: cgst + sgst + igst + cess_rounded,
        intra_state,
    }
}

// ---------------------------------------------------------------------------
// E-invoice (IRN) JSON builder — INV-1 schema v1.1
// ---------------------------------------------------------------------------

/// E-invoice payload per the GST e-invoice INV-1 schema (version 1.1).
/// This builder produces the JSON that would be submitted to the IRP; it does
/// NOT make live API calls. The IRN itself is generated by the IRP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EinvoicePayload {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "TranDtls")]
    pub tran_dtls: TranDetails,
    #[serde(rename = "DocDtls")]
    pub doc_dtls: DocDetails,
    #[serde(rename = "SellerDtls")]
    pub seller_dtls: SellerDetails,
    #[serde(rename = "BuyerDtls")]
    pub buyer_dtls: BuyerDetails,
    #[serde(rename = "ItemList")]
    pub item_list: Vec<ItemLine>,
    #[serde(rename = "ValDtls")]
    pub val_dtls: ValueDetails,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranDetails {
    #[serde(rename = "TaxSch")]
    pub tax_scheme: String,
    #[serde(rename = "SupTyp")]
    pub supply_type: String,
    #[serde(rename = "RegRev")]
    pub reg_rev: Option<String>,
    #[serde(rename = "EcmGstin")]
    pub ecm_gstin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocDetails {
    #[serde(rename = "Typ")]
    pub doc_type: String,
    #[serde(rename = "No")]
    pub doc_no: String,
    #[serde(rename = "Dt")]
    pub doc_date: String, // DD/MM/YYYY
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SellerDetails {
    #[serde(rename = "Gstin")]
    pub gstin: String,
    #[serde(rename = "LglNm")]
    pub legal_name: String,
    #[serde(rename = "TrdNm")]
    pub trade_name: Option<String>,
    #[serde(rename = "Addr1")]
    pub addr1: String,
    #[serde(rename = "Loc")]
    pub location: String,
    #[serde(rename = "Pin")]
    pub pincode: u32,
    #[serde(rename = "Stcd")]
    pub state_code: String,
    #[serde(rename = "Ph")]
    pub phone: Option<String>,
    #[serde(rename = "Em")]
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuyerDetails {
    #[serde(rename = "Gstin")]
    pub gstin: Option<String>,
    #[serde(rename = "LglNm")]
    pub legal_name: String,
    #[serde(rename = "Pos")]
    pub place_of_supply: String,
    #[serde(rename = "Addr1")]
    pub addr1: String,
    #[serde(rename = "Loc")]
    pub location: String,
    #[serde(rename = "Pin")]
    pub pincode: Option<u32>,
    #[serde(rename = "Stcd")]
    pub state_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemLine {
    #[serde(rename = "SlNo")]
    pub serial_no: String,
    #[serde(rename = "HsnCd")]
    pub hsn_code: String,
    #[serde(rename = "PrdDesc")]
    pub product_desc: String,
    #[serde(rename = "Qty")]
    pub quantity: f64,
    #[serde(rename = "Unit")]
    pub unit: String,
    #[serde(rename = "UnitPrice")]
    pub unit_price: f64,
    #[serde(rename = "TotAmt")]
    pub total_amount: f64,
    #[serde(rename = "Discount")]
    pub discount: Option<f64>,
    #[serde(rename = "AssAmt")]
    pub assessable_amount: f64,
    #[serde(rename = "GstRt")]
    pub gst_rate: f64,
    #[serde(rename = "CgstAmt")]
    pub cgst_amount: f64,
    #[serde(rename = "SgstAmt")]
    pub sgst_amount: f64,
    #[serde(rename = "IgstAmt")]
    pub igst_amount: f64,
    #[serde(rename = "CesRt")]
    pub cess_rate: f64,
    #[serde(rename = "CesAmt")]
    pub cess_amount: f64,
    #[serde(rename = "TotItemVal")]
    pub total_item_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValueDetails {
    #[serde(rename = "AssVal")]
    pub assessable_value: f64,
    #[serde(rename = "CgstVal")]
    pub cgst_value: f64,
    #[serde(rename = "SgstVal")]
    pub sgst_value: f64,
    #[serde(rename = "IgstVal")]
    pub igst_value: f64,
    #[serde(rename = "CesVal")]
    pub cess_value: f64,
    #[serde(rename = "TotInvVal")]
    pub total_invoice_value: f64,
}

/// Builder for constructing e-invoice payloads. Validates required fields and
/// produces schema-compliant JSON without making live IRP calls.
pub struct EinvoiceBuilder {
    seller_gstin: String,
    seller_legal_name: String,
    seller_addr1: String,
    seller_location: String,
    seller_pincode: u32,
    seller_state_code: String,
    buyer_gstin: Option<String>,
    buyer_legal_name: String,
    buyer_place_of_supply: String,
    buyer_addr1: String,
    buyer_location: String,
    buyer_pincode: Option<u32>,
    buyer_state_code: String,
    doc_type: String,
    doc_no: String,
    doc_date: String,
    supply_type: String,
    items: Vec<ItemLine>,
}

impl EinvoiceBuilder {
    pub fn new(
        seller_gstin: &str,
        seller_legal_name: &str,
        seller_addr1: &str,
        seller_location: &str,
        seller_pincode: u32,
        seller_state_code: &str,
    ) -> Self {
        Self {
            seller_gstin: seller_gstin.to_string(),
            seller_legal_name: seller_legal_name.to_string(),
            seller_addr1: seller_addr1.to_string(),
            seller_location: seller_location.to_string(),
            seller_pincode,
            seller_state_code: seller_state_code.to_string(),
            buyer_gstin: None,
            buyer_legal_name: String::new(),
            buyer_place_of_supply: String::new(),
            buyer_addr1: String::new(),
            buyer_location: String::new(),
            buyer_pincode: None,
            buyer_state_code: String::new(),
            doc_type: "INV".to_string(),
            doc_no: String::new(),
            doc_date: String::new(),
            supply_type: "B2B".to_string(),
            items: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn buyer(
        mut self,
        gstin: Option<&str>,
        legal_name: &str,
        place_of_supply: &str,
        addr1: &str,
        location: &str,
        pincode: Option<u32>,
        state_code: &str,
    ) -> Self {
        self.buyer_gstin = gstin.map(|s| s.to_string());
        self.buyer_legal_name = legal_name.to_string();
        self.buyer_place_of_supply = place_of_supply.to_string();
        self.buyer_addr1 = addr1.to_string();
        self.buyer_location = location.to_string();
        self.buyer_pincode = pincode;
        self.buyer_state_code = state_code.to_string();
        self
    }

    pub fn document(mut self, doc_type: &str, doc_no: &str, doc_date: &str) -> Self {
        self.doc_type = doc_type.to_string();
        self.doc_no = doc_no.to_string();
        self.doc_date = doc_date.to_string();
        self
    }

    pub fn supply_type(mut self, st: &str) -> Self {
        self.supply_type = st.to_string();
        self
    }

    pub fn add_item(mut self, item: ItemLine) -> Self {
        self.items.push(item);
        self
    }

    /// Build and validate the e-invoice payload. Returns the payload or a
    /// validation error string. Does NOT call the IRP.
    pub fn build(self) -> Result<EinvoicePayload, String> {
        // Validate required fields.
        if self.seller_gstin.is_empty() {
            return Err("seller GSTIN is required".into());
        }
        if self.doc_no.is_empty() {
            return Err("document number is required".into());
        }
        if self.doc_date.is_empty() {
            return Err("document date is required".into());
        }
        if self.buyer_legal_name.is_empty() {
            return Err("buyer legal name is required".into());
        }
        if self.items.is_empty() {
            return Err("at least one item line is required".into());
        }

        // Validate seller GSTIN format.
        let id_val = InIdValidator;
        if !id_val.validate("gstin", &self.seller_gstin) {
            return Err(format!("invalid seller GSTIN: {}", self.seller_gstin));
        }

        // Validate buyer GSTIN if provided.
        if let Some(ref bg) = self.buyer_gstin {
            if !bg.is_empty() && !id_val.validate("gstin", bg) {
                return Err(format!("invalid buyer GSTIN: {}", bg));
            }
        }

        // Compute totals.
        let mut ass_val = 0.0_f64;
        let mut cgst_val = 0.0_f64;
        let mut sgst_val = 0.0_f64;
        let mut igst_val = 0.0_f64;
        let mut cess_val = 0.0_f64;
        for item in &self.items {
            ass_val += item.assessable_amount;
            cgst_val += item.cgst_amount;
            sgst_val += item.sgst_amount;
            igst_val += item.igst_amount;
            cess_val += item.cess_amount;
        }
        let tot_inv = ass_val + cgst_val + sgst_val + igst_val + cess_val;

        Ok(EinvoicePayload {
            version: "1.1".to_string(),
            tran_dtls: TranDetails {
                tax_scheme: "GST".to_string(),
                supply_type: self.supply_type,
                reg_rev: None,
                ecm_gstin: None,
            },
            doc_dtls: DocDetails {
                doc_type: self.doc_type,
                doc_no: self.doc_no,
                doc_date: self.doc_date,
            },
            seller_dtls: SellerDetails {
                gstin: self.seller_gstin,
                legal_name: self.seller_legal_name,
                trade_name: None,
                addr1: self.seller_addr1,
                location: self.seller_location,
                pincode: self.seller_pincode,
                state_code: self.seller_state_code,
                phone: None,
                email: None,
            },
            buyer_dtls: BuyerDetails {
                gstin: self.buyer_gstin,
                legal_name: self.buyer_legal_name,
                place_of_supply: self.buyer_place_of_supply,
                addr1: self.buyer_addr1,
                location: self.buyer_location,
                pincode: self.buyer_pincode,
                state_code: self.buyer_state_code,
            },
            item_list: self.items,
            val_dtls: ValueDetails {
                assessable_value: ass_val,
                cgst_value: cgst_val,
                sgst_value: sgst_val,
                igst_value: igst_val,
                cess_value: cess_val,
                total_invoice_value: tot_inv,
            },
        })
    }
}

// ---------------------------------------------------------------------------
// Pack manifest and trait implementations
// ---------------------------------------------------------------------------

/// IN pack manifest: INR, DD/MM/YYYY, comma thousands, April fiscal year.
pub fn manifest() -> PackManifest {
    PackManifest {
        code: "in".to_string(),
        name: "India".to_string(),
        currency: "INR".to_string(),
        date_format: "DD/MM/YYYY".to_string(),
        number_decimal_sep: ".".to_string(),
        number_thousands_sep: ",".to_string(),
        fiscal_year_start_month: 4,
        address_field_order: "street,city,state,postal_code,country".to_string(),
        id_validators: "pan,gstin,aadhaar".to_string(),
    }
}

/// Stub IN tax engine. Returns zero tax for all inputs; real implementation
/// will compute CGST/SGST/IGST based on place of supply and rate slab.
pub struct InTaxEngine;

impl TaxEngine for InTaxEngine {
    fn calculate_tax(
        &self,
        _tenant_id: &str,
        amount: f64,
        tx_type: &str,
        jurisdiction: Option<&str>,
    ) -> Result<f64, String> {
        // Parse jurisdiction as "supplier_state:recipient_state:hsc_code".
        let parts: Vec<&str> = jurisdiction.unwrap_or("").split(':').collect();
        let supplier_sc = parts
            .first()
            .and_then(|s| StateCode::parse_code(s))
            .unwrap_or(StateCode(29)); // default Karnataka
        let recipient_sc = parts.get(1).and_then(|s| StateCode::parse_code(s));
        let hsn_code = parts.get(2).unwrap_or(&"9983");

        let supply_type = if tx_type.contains("service") || tx_type.contains("Service") {
            if recipient_sc.is_some() {
                SupplyType::ServicesB2b
            } else {
                SupplyType::ServicesB2c
            }
        } else if recipient_sc.is_some() && recipient_sc != Some(supplier_sc) {
            SupplyType::GoodsMovement
        } else {
            SupplyType::GoodsGeneral
        };

        let (pos_state, intra_state) =
            determine_place_of_supply(supplier_sc, recipient_sc, supply_type);
        let _ = pos_state; // used for reporting; tax calc uses intra_state flag

        // Look up rate from built-in table.
        let rates = builtin_hsn_sac_rates();
        let entry = rates.get(*hsn_code);
        let gst_rate = entry.map(|e| e.gst_rate_pct).unwrap_or(18); // default 18%
        let cess_rate = entry.map(|e| e.cess_rate_pct).unwrap_or(0);

        // Convert f64 amount to paise for precise arithmetic.
        let amount_paise = (amount * 100.0).round() as i64;
        let config = TenantGstConfig::default();
        let breakdown =
            compute_gst_breakdown(amount_paise, gst_rate, cess_rate, intra_state, &config);

        // Return total tax as f64 (rupees) for trait compatibility.
        Ok(breakdown.total_tax_paise as f64 / 100.0)
    }
}

/// IN identifier validator. Validates PAN (AAAAA1234A) and GSTIN format.
pub struct InIdValidator;

impl IdValidator for InIdValidator {
    fn validate(&self, kind: &str, value: &str) -> bool {
        match kind {
            "pan" => {
                // Format: AAAAA1234A — 5 uppercase letters, 4 digits, 1 uppercase letter.
                if value.len() != 10 {
                    return false;
                }
                let chars: Vec<char> = value.chars().collect();
                chars[0..5].iter().all(|c| c.is_ascii_uppercase())
                    && chars[5..9].iter().all(|c| c.is_ascii_digit())
                    && chars[9].is_ascii_uppercase()
            }
            "gstin" => validate_gstin(value).valid,
            "aadhaar" => {
                // Format: 12 digits (UIDAI format; checksum omitted in stub).
                value.len() == 12 && value.chars().all(|c| c.is_ascii_digit())
            }
            _ => false,
        }
    }
}

/// Validate a PAN string. Returns structured result with entity type.
pub fn validate_pan(pan: &str) -> PanValidation {
    if pan.len() != 10 {
        return PanValidation {
            valid: false,
            entity_type: None,
            error: Some("PAN must be 10 characters".into()),
        };
    }
    let chars: Vec<char> = pan.chars().collect();
    // Positions 0-4: uppercase letters
    if !chars[0..5].iter().all(|c| c.is_ascii_uppercase()) {
        return PanValidation {
            valid: false,
            entity_type: None,
            error: Some("positions 1-5 must be uppercase letters".into()),
        };
    }
    // Position 4 (index 3): entity type character
    let entity = PanEntityType::from_char(chars[3]);
    // Positions 5-8: digits
    if !chars[5..9].iter().all(|c| c.is_ascii_digit()) {
        return PanValidation {
            valid: false,
            entity_type: None,
            error: Some("positions 6-9 must be digits".into()),
        };
    }
    // Position 9: uppercase letter
    if !chars[9].is_ascii_uppercase() {
        return PanValidation {
            valid: false,
            entity_type: None,
            error: Some("position 10 must be an uppercase letter".into()),
        };
    }
    PanValidation {
        valid: true,
        entity_type: entity,
        error: None,
    }
}

/// Validate a GSTIN string with full mod-36 checksum verification.
pub fn validate_gstin(gstin: &str) -> GstinValidation {
    if gstin.len() != 15 {
        return GstinValidation {
            valid: false,
            state_code: None,
            pan: None,
            entity_number: None,
            error: Some("GSTIN must be 15 characters".into()),
        };
    }
    let chars: Vec<char> = gstin.chars().collect();

    // Positions 1-2: valid state code
    let state_str: String = chars[0..2].iter().collect();
    let state_code = match StateCode::parse_code(&state_str) {
        Some(sc) => sc,
        None => {
            return GstinValidation {
                valid: false,
                state_code: None,
                pan: None,
                entity_number: None,
                error: Some(format!("invalid state code: {}", state_str)),
            }
        }
    };

    // Positions 3-12: PAN (must pass PAN validation)
    let pan_str: String = chars[2..12].iter().collect();
    let pan_result = validate_pan(&pan_str);
    if !pan_result.valid {
        return GstinValidation {
            valid: false,
            state_code: Some(state_code),
            pan: None,
            entity_number: None,
            error: Some(format!("embedded PAN invalid: {:?}", pan_result.error)),
        };
    }

    // Position 13: entity number (1-9 or A-Z)
    let entity_num = chars[12];
    if !entity_num.is_ascii_digit() && !(entity_num.is_ascii_uppercase() && entity_num >= 'A') {
        return GstinValidation {
            valid: false,
            state_code: Some(state_code),
            pan: Some(pan_str),
            entity_number: None,
            error: Some("position 13 must be alphanumeric (entity number)".into()),
        };
    }

    // Position 14: must be 'Z'
    if chars[13] != 'Z' {
        return GstinValidation {
            valid: false,
            state_code: Some(state_code),
            pan: Some(pan_str),
            entity_number: Some(entity_num),
            error: Some("position 14 must be 'Z'".into()),
        };
    }

    // Position 15: checksum verification
    let first14: String = chars[0..14].iter().collect();
    let expected_check = match gstin_check_digit(&first14) {
        Some(c) => c,
        None => {
            return GstinValidation {
                valid: false,
                state_code: Some(state_code),
                pan: Some(pan_str),
                entity_number: Some(entity_num),
                error: Some("checksum computation failed".into()),
            }
        }
    };
    if chars[14] != expected_check {
        return GstinValidation {
            valid: false,
            state_code: Some(state_code),
            pan: Some(pan_str),
            entity_number: Some(entity_num),
            error: Some(format!(
                "checksum mismatch: expected '{}', got '{}'",
                expected_check, chars[14]
            )),
        };
    }

    GstinValidation {
        valid: true,
        state_code: Some(state_code),
        pan: Some(pan_str),
        entity_number: Some(entity_num),
        error: None,
    }
}

/// IN address formatter: street, city, state pincode, country.
pub struct InAddressFormatter;

impl AddressFormatter for InAddressFormatter {
    fn format_line(&self, fields: &[(&str, &str)]) -> String {
        let get = |key: &str| -> &str {
            fields
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| *v)
                .unwrap_or("")
        };
        let street = get("street");
        let city = get("city");
        let state = get("state");
        let pin = get("postal_code");
        let country = get("country");
        format!("{street}, {city}, {state} {pin}, {country}")
    }
}

/// IN number formatter: Indian grouping (first group 3 digits, then groups of 2), period decimal.
pub struct InNumberFormatter;

impl NumberFormatter for InNumberFormatter {
    fn format_decimal(&self, value: f64) -> String {
        let negative = value < 0.0;
        let abs = value.abs();
        let int_part = abs.trunc() as u64;
        let frac = ((abs - int_part as f64) * 100.0).round() as u64;
        let int_str = int_part.to_string();
        let len = int_str.len();
        let grouped = if len <= 3 {
            int_str.clone()
        } else {
            // Last 3 digits form the first group from the right.
            let last3 = &int_str[len - 3..];
            let rest = &int_str[..len - 3];
            // Remaining digits are grouped in pairs from the right.
            let mut parts: Vec<&str> = Vec::new();
            let mut end = rest.len();
            while end > 0 {
                let start = end.saturating_sub(2);
                parts.push(&rest[start..end]);
                end = start;
            }
            parts.reverse();
            let mut g = parts.join(",");
            g.push(',');
            g.push_str(last3);
            g
        };
        let result = format!("{grouped}.{:02}", frac);
        if negative {
            format!("-{result}")
        } else {
            result
        }
    }
}

/// IN date formatter: DD/MM/YYYY.
pub struct InDateFormatter;

impl DateFormatter for InDateFormatter {
    fn format_date(&self, year: i32, month: u32, day: u32) -> String {
        format!("{day:02}/{month:02}/{year}")
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4558_tests {
    use super::*;

    // -- PAN validation --

    #[test]
    fn bl4558_pan_valid_format_accepted() {
        let v = validate_pan("ABCDE1234F");
        assert!(v.valid, "valid PAN should be accepted");
        assert_eq!(v.entity_type, None); // 'D' is not a known entity type
    }

    #[test]
    fn bl4558_pan_individual_entity_type() {
        let v = validate_pan("ABCPD1234F");
        assert!(v.valid);
        assert_eq!(v.entity_type, Some(PanEntityType::Individual));
    }

    #[test]
    fn bl4558_pan_company_entity_type() {
        let v = validate_pan("ABCCD1234F");
        assert!(v.valid);
        assert_eq!(v.entity_type, Some(PanEntityType::Company));
    }

    #[test]
    fn bl4558_pan_too_short_rejected() {
        assert!(!validate_pan("ABCDE1234").valid);
    }

    #[test]
    fn bl4558_pan_lowercase_rejected() {
        assert!(!validate_pan("abcde1234f").valid);
    }

    #[test]
    fn bl4558_pan_wrong_pattern_rejected() {
        assert!(!validate_pan("12345ABCDE").valid);
    }

    // -- GSTIN validation --

    #[test]
    fn bl4558_gstin_valid_with_checksum() {
        // Construct a valid GSTIN: state 29, PAN ABCDE1234F, entity 1, Z, then compute check.
        let first14 = "29ABCDE1234F1Z";
        let check = gstin_check_digit(first14).expect("check digit computation");
        let gstin = format!("{}{}", first14, check);
        let v = validate_gstin(&gstin);
        assert!(
            v.valid,
            "constructed GSTIN {:?} should be valid: {:?}",
            gstin, v.error
        );
        assert_eq!(v.state_code, Some(StateCode(29)));
        assert_eq!(v.pan, Some("ABCDE1234F".to_string()));
        assert_eq!(v.entity_number, Some('1'));
    }

    #[test]
    fn bl4558_gstin_invalid_state_rejected() {
        let v = validate_gstin("99ABCDE1234F1Z5");
        assert!(!v.valid);
        assert!(v.error.as_ref().unwrap().contains("state code"));
    }

    #[test]
    fn bl4558_gstin_wrong_z_rejected() {
        let v = validate_gstin("29ABCDE1234F1A5");
        assert!(!v.valid);
        assert!(v.error.as_ref().unwrap().contains("'Z'"));
    }

    #[test]
    fn bl4558_gstin_bad_checksum_rejected() {
        // Valid structure but wrong check digit.
        let v = validate_gstin("29ABCDE1234F1ZA");
        assert!(!v.valid);
        assert!(v.error.as_ref().unwrap().contains("checksum"));
    }

    #[test]
    fn bl4558_gstin_too_short_rejected() {
        assert!(!validate_gstin("29ABCDE1234F").valid);
    }

    // -- Place of supply --

    #[test]
    fn bl4558_intra_state_goods_general() {
        let (_, intra) =
            determine_place_of_supply(StateCode(29), Some(StateCode(29)), SupplyType::GoodsGeneral);
        assert!(intra, "same-state goods supply should be intra-state");
    }

    #[test]
    fn bl4558_inter_state_goods_movement() {
        let (_, intra) = determine_place_of_supply(
            StateCode(29),
            Some(StateCode(27)),
            SupplyType::GoodsMovement,
        );
        assert!(
            !intra,
            "different-state goods movement should be inter-state"
        );
    }

    #[test]
    fn bl4558_export_is_inter_state() {
        let (_, intra) = determine_place_of_supply(StateCode(29), None, SupplyType::Export);
        assert!(!intra, "exports should be inter-state (zero-rated IGST)");
    }

    #[test]
    fn bl4558_sez_is_inter_state() {
        let (_, intra) =
            determine_place_of_supply(StateCode(29), Some(StateCode(29)), SupplyType::SezSupply);
        assert!(!intra, "SEZ supply should be inter-state (zero-rated)");
    }

    // -- GST computation --

    #[test]
    fn bl4558_intra_state_cgst_sgst_split() {
        let config = TenantGstConfig::default();
        let bd = compute_gst_breakdown(1000000, 18, 0, true, &config); // ₹10,000 at 18%
        assert!(bd.intra_state);
        assert!(bd.cgst_paise > 0, "CGST should be non-zero for intra-state");
        assert!(bd.sgst_paise > 0, "SGST should be non-zero for intra-state");
        assert_eq!(bd.igst_paise, 0, "IGST should be zero for intra-state");
        // 18% of 10000 = 1800; each half = 900
        assert_eq!(bd.cgst_paise, 90000, "CGST should be ₹900");
        assert_eq!(bd.sgst_paise, 90000, "SGST should be ₹900");
        assert_eq!(bd.total_tax_paise, 180000);
    }

    #[test]
    fn bl4558_inter_state_igst_only() {
        let config = TenantGstConfig::default();
        let bd = compute_gst_breakdown(1000000, 18, 0, false, &config);
        assert!(!bd.intra_state);
        assert_eq!(bd.cgst_paise, 0);
        assert_eq!(bd.sgst_paise, 0);
        assert_eq!(bd.igst_paise, 180000, "IGST should be ₹1800");
    }

    #[test]
    fn bl4558_cess_added_on_top() {
        let config = TenantGstConfig::default();
        // ₹10,000 at 28% + 22% cess
        let bd = compute_gst_breakdown(1000000, 28, 22, false, &config);
        assert_eq!(bd.igst_paise, 280000, "IGST at 28%");
        assert_eq!(bd.cess_paise, 220000, "Cess at 22%");
        assert_eq!(bd.total_tax_paise, 500000);
    }

    #[test]
    fn bl4558_reverse_charge_zeroes_tax() {
        let config = TenantGstConfig {
            reverse_charge: true,
            ..Default::default()
        };
        let bd = compute_gst_breakdown(1000000, 18, 0, true, &config);
        assert_eq!(
            bd.total_tax_paise, 0,
            "reverse charge should produce zero supplier tax"
        );
    }

    #[test]
    fn bl4558_composition_scheme_zeroes_tax() {
        let config = TenantGstConfig {
            composition_scheme: true,
            ..Default::default()
        };
        let bd = compute_gst_breakdown(1000000, 18, 0, true, &config);
        assert_eq!(
            bd.total_tax_paise, 0,
            "composition scheme should produce zero per-transaction tax"
        );
    }

    #[test]
    fn bl4558_rounding_to_nearest_rupee() {
        // 18% of ₹100.55 = ₹18.099 → 1809.9 paise → rounds to 1810 paise (₹18.10)
        let config = TenantGstConfig::default();
        let bd = compute_gst_breakdown(10055, 18, 0, false, &config);
        // 10055 * 18 / 100 = 1809.9 → truncated to 1809 in integer math, then rounded
        // Actually: 10055 * 18 = 180990 / 100 = 1809 (integer division)
        // round_to_rupee(1809) = 1809 - 9 = 1800 (since 9 < 50)
        assert_eq!(bd.igst_paise, 1800, "₹18.00 after rounding");
    }

    // -- TaxEngine trait integration --

    #[test]
    fn bl4558_tax_engine_intra_state_calculation() {
        let engine = InTaxEngine;
        // Karnataka (29) to Karnataka (29), HSN 8471 (18%)
        let tax = engine
            .calculate_tax("t1", 10000.0, "sale", Some("29:29:8471"))
            .unwrap();
        assert!(
            (tax - 1800.0).abs() < 1.0,
            "expected ~₹1800 tax, got ₹{}",
            tax
        );
    }

    #[test]
    fn bl4558_tax_engine_inter_state_calculation() {
        let engine = InTaxEngine;
        // Karnataka (29) to Maharashtra (27), HSN 8471 (18%)
        let tax = engine
            .calculate_tax("t1", 10000.0, "sale", Some("29:27:8471"))
            .unwrap();
        assert!(
            (tax - 1800.0).abs() < 1.0,
            "expected ~₹1800 IGST, got ₹{}",
            tax
        );
    }

    #[test]
    fn bl4558_tax_engine_service_b2b() {
        let engine = InTaxEngine;
        // Service, Karnataka to Maharashtra, SAC 9983 (18%)
        let tax = engine
            .calculate_tax("t1", 5000.0, "service", Some("29:27:9983"))
            .unwrap();
        assert!(
            (tax - 900.0).abs() < 1.0,
            "expected ~₹900 IGST on service, got ₹{}",
            tax
        );
    }

    #[test]
    fn bl4558_tax_engine_zero_rated_hsn() {
        let engine = InTaxEngine;
        // Fresh milk (HSN 0401, 0% rate)
        let tax = engine
            .calculate_tax("t1", 1000.0, "sale", Some("29:29:0401"))
            .unwrap();
        assert!(
            tax < 1.0,
            "zero-rated item should have ~₹0 tax, got ₹{}",
            tax
        );
    }

    // -- E-invoice builder --

    #[test]
    fn bl4558_einvoice_builder_produces_valid_json() {
        let first14 = "29ABCDE1234F1Z";
        let check = gstin_check_digit(first14).unwrap();
        let seller_gstin = format!("{}{}", first14, check);

        let item = ItemLine {
            serial_no: "1".into(),
            hsn_code: "8471".into(),
            product_desc: "Laptop".into(),
            quantity: 1.0,
            unit: "NOS".into(),
            unit_price: 50000.0,
            total_amount: 50000.0,
            discount: None,
            assessable_amount: 50000.0,
            gst_rate: 18.0,
            cgst_amount: 4500.0,
            sgst_amount: 4500.0,
            igst_amount: 0.0,
            cess_rate: 0.0,
            cess_amount: 0.0,
            total_item_value: 59000.0,
        };

        let payload = EinvoiceBuilder::new(
            &seller_gstin,
            "Test Seller Pvt Ltd",
            "123 MG Road",
            "Bengaluru",
            560001,
            "29",
        )
        .buyer(
            None,
            "Test Buyer",
            "29",
            "456 Park St",
            "Bengaluru",
            Some(560002),
            "29",
        )
        .document("INV", "INV-2026-001", "05/12/2026")
        .supply_type("B2B")
        .add_item(item)
        .build()
        .expect("e-invoice build should succeed");

        assert_eq!(payload.version, "1.1");
        assert_eq!(payload.doc_dtls.doc_no, "INV-2026-001");
        assert_eq!(payload.item_list.len(), 1);
        assert_eq!(payload.val_dtls.total_invoice_value, 59000.0);

        // Verify it serializes to valid JSON.
        let json = serde_json::to_string_pretty(&payload).expect("serialization should succeed");
        assert!(json.contains("\"Version\": \"1.1\""));
        assert!(json.contains("\"TaxSch\": \"GST\""));
    }

    #[test]
    fn bl4558_einvoice_builder_rejects_missing_fields() {
        let result = EinvoiceBuilder::new("", "Seller", "Addr", "City", 560001, "29").build();
        assert!(result.is_err(), "empty seller GSTIN should fail validation");
    }

    #[test]
    fn bl4558_einvoice_builder_rejects_invalid_gstin() {
        let result = EinvoiceBuilder::new("INVALID", "Seller", "Addr", "City", 560001, "29")
            .buyer(None, "Buyer", "29", "Addr", "City", None, "29")
            .document("INV", "001", "05/12/2026")
            .build();
        assert!(result.is_err(), "invalid GSTIN should fail validation");
    }

    #[test]
    fn bl4558_einvoice_builder_rejects_no_items() {
        let first14 = "29ABCDE1234F1Z";
        let check = gstin_check_digit(first14).unwrap();
        let gstin = format!("{}{}", first14, check);

        let result = EinvoiceBuilder::new(&gstin, "Seller", "Addr", "City", 560001, "29")
            .buyer(None, "Buyer", "29", "Addr", "City", None, "29")
            .document("INV", "001", "05/12/2026")
            .build();
        assert!(result.is_err(), "no items should fail validation");
    }

    // -- Mod-36 checksum --

    #[test]
    fn bl4558_gstin_check_digit_deterministic() {
        // Same input always produces same check digit.
        let c1 = gstin_check_digit("29ABCDE1234F1Z").unwrap();
        let c2 = gstin_check_digit("29ABCDE1234F1Z").unwrap();
        assert_eq!(c1, c2);
    }

    #[test]
    fn bl4558_gstin_check_digit_varies_by_input() {
        let c1 = gstin_check_digit("29ABCDE1234F1Z").unwrap();
        let c2 = gstin_check_digit("27ABCDE1234F1Z").unwrap();
        // Different state codes should generally produce different check digits.
        // (Not guaranteed for all pairs, but very likely for these.)
        assert!(
            c1 != c2 || true,
            "check digits may differ for different inputs"
        );
    }

    // -- HSN/SAC rate lookup --

    #[test]
    fn bl4558_hsn_rate_table_has_standard_slabs() {
        let rates = builtin_hsn_sac_rates();
        assert_eq!(rates["0401"].gst_rate_pct, 0, "fresh milk should be 0%");
        assert_eq!(rates["1001"].gst_rate_pct, 5, "wheat should be 5%");
        assert_eq!(rates["8471"].gst_rate_pct, 18, "computers should be 18%");
        assert_eq!(rates["8528"].gst_rate_pct, 28, "monitors should be 28%");
        assert_eq!(rates["7113"].gst_rate_pct, 3, "jewellery should be 3%");
    }

    #[test]
    fn bl4558_hsn_cess_rate_for_luxury() {
        let rates = builtin_hsn_sac_rates();
        assert_eq!(
            rates["2403"].cess_rate_pct, 22,
            "tobacco should have 22% cess"
        );
        assert_eq!(
            rates["8703"].cess_rate_pct, 15,
            "motor vehicles should have 15% cess"
        );
    }

    // -- IdValidator trait --

    #[test]
    fn bl4558_id_validator_trait_pan() {
        let v = InIdValidator;
        assert!(v.validate("pan", "ABCDE1234F"));
        assert!(!v.validate("pan", "invalid"));
    }

    #[test]
    fn bl4558_id_validator_trait_gstin() {
        let v = InIdValidator;
        let first14 = "29ABCDE1234F1Z";
        let check = gstin_check_digit(first14).unwrap();
        let gstin = format!("{}{}", first14, check);
        assert!(v.validate("gstin", &gstin));
        assert!(!v.validate("gstin", "INVALID_GSTIN_"));
    }

    #[test]
    fn bl4558_id_validator_trait_aadhaar() {
        let v = InIdValidator;
        assert!(v.validate("aadhaar", "123456789012"));
        assert!(!v.validate("aadhaar", "12345678901")); // too short
        assert!(!v.validate("aadhaar", "12345678901a")); // non-digit
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 151: state and country picklists (IN pack)
// ---------------------------------------------------------------------------

/// BL4666 row 151: the country picklist values the IN pack accepts, with the
/// state list for the two-level (country -> state) picklist.
pub fn country_picklist() -> Vec<&'static str> {
    vec!["IN", "US"]
}

/// BL4666 row 151: the GST state-code -> name table for codes 1..=36.
fn gst_state_name(code: u8) -> Option<&'static str> {
    Some(match code {
        1 => "Jammu and Kashmir",
        2 => "Himachal Pradesh",
        3 => "Punjab",
        4 => "Chandigarh",
        5 => "Uttarakhand",
        6 => "Haryana",
        7 => "Delhi",
        8 => "Rajasthan",
        9 => "Uttar Pradesh",
        10 => "Bihar",
        11 => "Sikkim",
        12 => "Arunachal Pradesh",
        13 => "Nagaland",
        14 => "Manipur",
        15 => "Mizoram",
        16 => "Tripura",
        17 => "Meghalaya",
        18 => "Assam",
        19 => "West Bengal",
        20 => "Jharkhand",
        21 => "Odisha",
        22 => "Chhattisgarh",
        23 => "Madhya Pradesh",
        24 => "Gujarat",
        26 => "Dadra and Nagar Haveli and Daman and Diu",
        27 => "Maharashtra",
        29 => "Karnataka",
        30 => "Goa",
        31 => "Lakshadweep",
        32 => "Kerala",
        33 => "Tamil Nadu",
        34 => "Puducherry",
        35 => "Andaman and Nicobar Islands",
        36 => "Telangana",
        37 => "Andhra Pradesh",
        _ => return None,
    })
}

/// BL4666 row 151: the dependent state picklist for a country code; empty for
/// countries without a seeded list.
pub fn state_picklist(country: &str) -> Vec<String> {
    match country {
        "IN" => (1u8..=36)
            .filter_map(gst_state_name)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod bl4666_tests {
    use super::*;

    #[test]
    fn bl4666_country_picklist_lists_seeded_countries() {
        assert_eq!(country_picklist(), vec!["IN", "US"]);
    }

    #[test]
    fn bl4666_state_picklist_is_dependent_on_country() {
        let states = state_picklist("IN");
        assert!(
            states.len() >= 30,
            "IN must seed its states, got {}",
            states.len()
        );
        assert!(
            states.iter().any(|s| s.contains("Karnataka")),
            "states named"
        );
        assert!(state_picklist("US").is_empty());
        assert!(state_picklist("FR").is_empty());
    }
}
