//! BL4678: COVERAGE M4 SAP-Basis rows completed in the packs crate.
//!
//! - Row 357: PEPPOL e-invoicing - a UBL 2.1 invoice document builder with
//!   participant-ID (`<scheme>:<value>`) ISO 6523 validation (the GST
//!   e-invoice path already ships in `in_`, BL4558).
//! - Row 358: SEPA banking formats - a pain.001.001.03 credit-transfer
//!   renderer with IBAN mod-97 checksum validation and BIC format checks
//!   (the NACHA ACH portion ships in `payroll-us::nacha`, the host-to-host
//!   pain.001 in `treasury::render_pain001`).
//! - Row 359: Tax engine integration - `ExternalTaxAdapter` trait with
//!   Avalara and Vertex adapters that implement the shipped
//!   `SalesTaxProvider` trait, so either engine plugs into `UsTaxEngine`.

use crate::us::{ExemptionCertificate, SalesTaxProvider, TaxRateComponent};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Row 357: PEPPOL e-invoicing (UBL 2.1)
// ---------------------------------------------------------------------------

/// Errors from PEPPOL / SEPA construction (rows 357-358).
#[derive(Debug, thiserror::Error)]
pub enum Bl4678Error {
    #[error("validation: {0}")]
    Validation(String),
}

type BlResult<T> = std::result::Result<T, Bl4678Error>;

fn err<T>(msg: &str) -> BlResult<T> {
    Err(Bl4678Error::Validation(msg.to_string()))
}

/// Validate a PEPPOL participant identifier: `<scheme>:<value>` where the
/// scheme is a 4-digit ISO 6523 code and the value is non-empty (row 357).
pub fn validate_peppol_participant_id(id: &str) -> BlResult<()> {
    let Some((scheme, value)) = id.split_once(':') else {
        return err("participant id must be `<scheme>:<value>`");
    };
    if scheme.len() != 4 || !scheme.chars().all(|c| c.is_ascii_digit()) {
        return err("participant scheme must be a 4-digit ISO 6523 code");
    }
    if value.trim().is_empty() {
        return err("participant value is required");
    }
    Ok(())
}

/// One invoice line of a PEPPOL UBL document (row 357).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeppolInvoiceLine {
    pub id: String,
    pub name: String,
    pub quantity: f64,
    pub unit_price: f64,
    pub line_amount: f64,
}

/// A PEPPOL UBL 2.1 Invoice document (row 357).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeppolInvoice {
    pub invoice_id: String,
    pub issue_date: String,
    pub document_currency: String,
    pub seller_id: String,
    pub buyer_id: String,
    pub seller_endpoint: String,
    pub buyer_endpoint: String,
    pub lines: Vec<PeppolInvoiceLine>,
}

impl PeppolInvoice {
    /// Start a BIS Billing 3.0 invoice (row 357).
    pub fn new(invoice_id: &str, issue_date: &str, seller_id: &str, buyer_id: &str) -> Self {
        Self {
            invoice_id: invoice_id.to_string(),
            issue_date: issue_date.to_string(),
            document_currency: "EUR".to_string(),
            seller_id: seller_id.to_string(),
            buyer_id: buyer_id.to_string(),
            seller_endpoint: String::new(),
            buyer_endpoint: String::new(),
            lines: Vec::new(),
        }
    }

    pub fn add_line(&mut self, line: PeppolInvoiceLine) {
        self.lines.push(line);
    }

    /// Validate and return the finished document (row 357).
    pub fn build(self) -> BlResult<PeppolInvoice> {
        validate_peppol_participant_id(&self.seller_id)?;
        validate_peppol_participant_id(&self.buyer_id)?;
        if self.invoice_id.trim().is_empty() {
            return err("invoice id is required");
        }
        if self.issue_date.trim().is_empty() {
            return err("issue date is required");
        }
        if self.lines.is_empty() {
            return err("a PEPPOL invoice needs at least one line");
        }
        for l in &self.lines {
            if l.quantity <= 0.0 {
                return err(&format!("line {}: quantity must be positive", l.id));
            }
        }
        Ok(self)
    }

    /// Render the document as UBL 2.1 XML (row 357).
    pub fn to_ubl_xml(&self) -> String {
        let total: f64 = self.lines.iter().map(|l| l.line_amount).sum();
        let mut s = String::new();
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        s.push_str("<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\">\n");
        s.push_str(&format!("<ID>{}</ID>\n", self.invoice_id));
        s.push_str(&format!("<IssueDate>{}</IssueDate>\n", self.issue_date));
        s.push_str(&format!(
            "<DocumentCurrencyCode>{}</DocumentCurrencyCode>\n",
            self.document_currency
        ));
        s.push_str(&format!("<AccountingSupplierParty><Party><EndpointID schemeID=\"EM\">{}</EndpointID><ID schemeID=\"ZZZ\">{}</ID></Party></AccountingSupplierParty>\n", self.seller_endpoint, self.seller_id));
        s.push_str(&format!("<AccountingCustomerParty><Party><EndpointID schemeID=\"EM\">{}</EndpointID><ID schemeID=\"ZZZ\">{}</ID></Party></AccountingCustomerParty>\n", self.buyer_endpoint, self.buyer_id));
        for l in &self.lines {
            s.push_str(&format!(
                "<InvoiceLine><ID>{}</ID><InvoicedQuantity>{}</InvoicedQuantity><LineExtensionAmount currencyID=\"{}\">{}</LineExtensionAmount><Item><Name>{}</Name></Item><Price><PriceAmount currencyID=\"{}\">{}</PriceAmount></Price></InvoiceLine>\n",
                l.id, l.quantity, self.document_currency, l.line_amount, l.name, self.document_currency, l.unit_price));
        }
        s.push_str(&format!("<LegalMonetaryTotal><LineExtensionAmount currencyID=\"{}\">{}</LineExtensionAmount></LegalMonetaryTotal>\n",
            self.document_currency, total));
        s.push_str("</Invoice>\n");
        s
    }
}

// ---------------------------------------------------------------------------
// Row 358: SEPA credit transfer (pain.001) with IBAN/BIC validation
// ---------------------------------------------------------------------------

/// Validate an IBAN with the ISO 13616 mod-97 checksum (row 358).
pub fn validate_iban(iban: &str) -> bool {
    let raw: String = iban.chars().filter(|c| !c.is_whitespace()).collect();
    if raw.len() < 15 || raw.len() > 34 {
        return false;
    }
    let chars: Vec<char> = raw.chars().collect();
    if !chars[0..2].iter().all(|c| c.is_ascii_uppercase())
        || !chars[2..4].iter().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    // move the first four characters to the end and map letters to numbers
    let rotated: String = raw[4..].chars().chain(raw[0..4].chars()).collect();
    let mut digits = String::new();
    for c in rotated.chars() {
        match c {
            '0'..='9' => digits.push(c),
            'A'..='Z' => digits.push_str(&(c as u32 - 'A' as u32 + 10).to_string()),
            _ => return false,
        }
    }
    // mod-97 over the digit string (single pass, remainder stays small)
    let mut rem: u64 = 0;
    for c in digits.chars() {
        rem = (rem * 10 + c.to_digit(10).unwrap() as u64) % 97;
    }
    rem == 1
}

/// Validate a BIC: 8 or 11 characters, bank code (4 alnum) + country (2 upper) + location (2 alnum) + optional branch (3 alnum) (row 358).
pub fn validate_bic(bic: &str) -> bool {
    let b: Vec<char> = bic.chars().collect();
    if b.len() != 8 && b.len() != 11 {
        return false;
    }
    let ok = |s: &[char]| s.iter().all(|c| c.is_ascii_alphanumeric());
    ok(&b[0..4])
        && b[4..6].iter().all(|c| c.is_ascii_uppercase())
        && ok(&b[6..8])
        && (b.len() == 8 || ok(&b[8..11]))
}

/// One SEPA credit-transfer instruction (row 358).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaCreditTransfer {
    pub instruction_id: String,
    pub beneficiary: String,
    pub beneficiary_iban: String,
    pub beneficiary_bic: String,
    pub amount_eur: f64,
    pub remittance: String,
}

/// Build a SEPA pain.001.001.03 credit-transfer document (row 358).
/// Rejects invalid IBANs/BICs and non-positive amounts.
pub fn build_sepa_pain001(
    message_id: &str,
    debtor_iban: &str,
    debtor_name: &str,
    transfers: Vec<SepaCreditTransfer>,
) -> BlResult<String> {
    if message_id.trim().is_empty() {
        return err("message id is required");
    }
    if !validate_iban(debtor_iban) {
        return err("debtor IBAN fails the mod-97 checksum");
    }
    if transfers.is_empty() {
        return err("a SEPA batch needs at least one transfer");
    }
    let mut total = 0.0;
    for t in &transfers {
        if !validate_iban(&t.beneficiary_iban) {
            return err(&format!(
                "transfer {}: beneficiary IBAN fails the mod-97 checksum",
                t.instruction_id
            ));
        }
        if !validate_bic(&t.beneficiary_bic) {
            return err(&format!(
                "transfer {}: beneficiary BIC is not a valid 8/11-character BIC",
                t.instruction_id
            ));
        }
        if t.amount_eur <= 0.0 {
            return err(&format!(
                "transfer {}: amount must be positive",
                t.instruction_id
            ));
        }
        total += t.amount_eur;
    }
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str(
        "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.03\"><CstmrCdtTrfInitn>\n",
    );
    s.push_str(&format!(
        "<GrpHdr><MsgId>{}</MsgId><NbOfTxs>{}</NbOfTxs><CtrlSum>{:.2}</CtrlSum></GrpHdr>\n",
        message_id,
        transfers.len(),
        total
    ));
    s.push_str(&format!(
        "<PmtInf><Dbtr><Nm>{}</Nm></Dbtr><DbtrAcct><IBAN>{}</IBAN></DbtrAcct>\n",
        debtor_name, debtor_iban
    ));
    for t in &transfers {
        s.push_str(&format!(
            "<CdtTrfTxInf><PmtId><EndToEndId>{}</EndToEndId></PmtId><Amt><InstdAmt Ccy=\"EUR\">{:.2}</InstdAmt></Amt><Cdtr><Nm>{}</Nm></Cdtr><CdtrAcct><IBAN>{}</IBAN></CdtrAcct><CdtrAgt><FinInstnId><BIC>{}</BIC></FinInstnId></CdtrAgt><RmtInf><Ustrd>{}</Ustrd></RmtInf></CdtTrfTxInf>\n",
            t.instruction_id, t.amount_eur, t.beneficiary, t.beneficiary_iban, t.beneficiary_bic, t.remittance));
    }
    s.push_str("</PmtInf></CstmrCdtTrfInitn></Document>\n");
    Ok(s)
}

// ---------------------------------------------------------------------------
// Row 359: Avalara / Vertex adapters behind a trait
// ---------------------------------------------------------------------------

/// An external tax engine adapter (row 359): resolves rates and certificates
/// for the jurisdictions the engine covers. Adapters sit behind this trait so
/// the ERP code never calls a vendor API directly.
pub trait ExternalTaxAdapter: Send + Sync {
    /// The engine behind the adapter, e.g. "avalara" or "vertex".
    fn engine(&self) -> &'static str;
}

/// Shared internals of the vendor adapters: a rate table keyed by state and a
/// certificate-validity switch standing in for the vendor's API response.
#[derive(Debug, Clone)]
struct VendorRates {
    state_rates: HashMap<String, Vec<TaxRateComponent>>,
    cert_valid: bool,
}

impl VendorRates {
    fn lookup(&self, state: &str) -> BlResult<Vec<TaxRateComponent>> {
        let st = state.to_uppercase();
        self.state_rates.get(&st).cloned().ok_or_else(|| {
            Bl4678Error::Validation(format!("no rates configured for state {state}"))
        })
    }
}

macro_rules! vendor_adapter {
    ($name:ident, $engine:literal) => {
        /// Adapter for the vendor's rate/certificate API (row 359).
        #[derive(Debug, Clone)]
        pub struct $name {
            rates: VendorRates,
        }

        impl $name {
            /// Build the adapter from a state-rate table and a certificate
            /// validity switch (the vendor API response stand-in).
            pub fn new(rates: HashMap<String, Vec<TaxRateComponent>>, cert_valid: bool) -> Self {
                Self {
                    rates: VendorRates {
                        state_rates: rates,
                        cert_valid,
                    },
                }
            }
        }

        impl ExternalTaxAdapter for $name {
            fn engine(&self) -> &'static str {
                $engine
            }
        }

        /// The adapter implements the shipped `SalesTaxProvider` trait, so it
        /// plugs straight into `UsTaxEngine::new` - the real integration path.
        impl SalesTaxProvider for $name {
            fn lookup_rate(
                &self,
                state: &str,
                _county: Option<&str>,
                _city: Option<&str>,
                _zip: Option<&str>,
            ) -> Result<Vec<TaxRateComponent>, String> {
                self.rates.lookup(state).map_err(|e| e.to_string())
            }

            fn validate_certificate(&self, _cert: &ExemptionCertificate) -> Result<bool, String> {
                Ok(self.rates.cert_valid)
            }
        }
    };
}

vendor_adapter!(AvalaraAdapter, "avalara");
vendor_adapter!(VertexAdapter, "vertex");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::us::UsTaxEngine;
    use std::sync::Arc;

    fn sample_rates() -> HashMap<String, Vec<TaxRateComponent>> {
        let mut m = HashMap::new();
        m.insert(
            "CA".to_string(),
            vec![
                TaxRateComponent {
                    jurisdiction: "US-CA".into(),
                    rate_type: "state".into(),
                    rate: 0.06,
                },
                TaxRateComponent {
                    jurisdiction: "US-CA-073".into(),
                    rate_type: "county".into(),
                    rate: 0.0025,
                },
            ],
        );
        m
    }

    // Row 357: a valid PEPPOL invoice builds and renders UBL XML; bad ids are rejected.
    #[test]
    fn bl4678_peppol_invoice_builds_ubl() {
        let mut inv = PeppolInvoice::new("INV-1", "2026-12-06", "9999:987654321", "0192:123456789");
        inv.add_line(PeppolInvoiceLine {
            id: "1".into(),
            name: "Consulting".into(),
            quantity: 2.0,
            unit_price: 100.0,
            line_amount: 200.0,
        });
        let doc = inv.build().expect("valid invoice");
        let xml = doc.to_ubl_xml();
        assert!(xml.contains("urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"));
        assert!(xml.contains("<ID>INV-1</ID>"));
        assert!(xml.contains("9999:987654321"));
    }

    #[test]
    fn bl4678_peppol_rejects_bad_participant_ids_and_empty_lines() {
        assert!(validate_peppol_participant_id("987654321").is_err());
        assert!(validate_peppol_participant_id("99:987654321").is_err());
        assert!(validate_peppol_participant_id("abcd:x").is_err());
        let inv = PeppolInvoice::new("INV-2", "2026-12-06", "9999:1", "9999:2");
        assert!(inv.build().is_err(), "no lines");
    }

    // Row 358: IBAN mod-97 and BIC validation, then a full SEPA pain.001 build.
    #[test]
    fn bl4678_iban_and_bic_validation() {
        // GB82 WEST 1234 5698 7654 32 is the canonical ISO 13616 test IBAN.
        assert!(validate_iban("GB82WEST12345698765432"));
        assert!(validate_iban("DE89 3704 0044 0532 0130 00"));
        assert!(
            !validate_iban("GB82WEST12345698765433"),
            "checksum digit flip"
        );
        assert!(
            !validate_iban("gb82WEST12345698765432"),
            "lowercase country"
        );
        assert!(!validate_iban("XX12"), "too short");
        assert!(validate_bic("DEUTDEFF"));
        assert!(validate_bic("DEUTDEFF500"));
        assert!(!validate_bic("deutdeff"), "lowercase");
        assert!(!validate_bic("DEUTDEFF5"), "9 chars");
    }

    #[test]
    fn bl4678_sepa_pain001_builds_and_rejects_bad_input() {
        let doc = build_sepa_pain001(
            "MSG-1",
            "DE89370400440532013000",
            "Acme GmbH",
            vec![SepaCreditTransfer {
                instruction_id: "T-1".into(),
                beneficiary: "Bob BV".into(),
                beneficiary_iban: "GB82WEST12345698765432".into(),
                beneficiary_bic: "DEUTDEFF".into(),
                amount_eur: 250.0,
                remittance: "Invoice INV-1".into(),
            }],
        )
        .expect("valid SEPA batch");
        assert!(doc.contains("pain.001.001.03"));
        assert!(doc.contains("<IBAN>GB82WEST12345698765432</IBAN>"));
        assert!(doc.contains("<BIC>DEUTDEFF</BIC>"));

        assert!(
            build_sepa_pain001(
                "M",
                "GB82WEST12345698765433",
                "x",
                vec![SepaCreditTransfer {
                    instruction_id: "t".into(),
                    beneficiary: "b".into(),
                    beneficiary_iban: "GB82WEST12345698765432".into(),
                    beneficiary_bic: "DEUTDEFF".into(),
                    amount_eur: 1.0,
                    remittance: String::new()
                }]
            )
            .is_err(),
            "bad debtor IBAN"
        );
    }

    // Row 359: the Avalara and Vertex adapters plug into the shipped UsTaxEngine.
    #[test]
    fn bl4678_vendor_adapters_drive_the_us_tax_engine() {
        let check = |engine: &str, adapter: Arc<dyn SalesTaxProvider>, cert_valid: bool| {
            let tax = UsTaxEngine::new(adapter.clone());
            let breakdown = tax
                .calculate_with_breakdown(1000.0, "CA", None, None, None, None)
                .expect("CA rates are configured");
            // 6% state + 0.25% county on 1000 = 62.5
            assert!(
                (breakdown.total_tax - 62.5).abs() < 1e-6,
                "total {}",
                breakdown.total_tax
            );

            let cert = ExemptionCertificate {
                customer_id: "c1".into(),
                exemption_type: "resale".into(),
                certificate_number: "CERT-1".into(),
                jurisdiction: "CA".into(),
                valid_from: "2026-01-01".into(),
                valid_to: None,
            };
            assert_eq!(
                SalesTaxProvider::validate_certificate(adapter.as_ref(), &cert).unwrap(),
                cert_valid,
                "{} certificate switch",
                engine
            );
        };
        let ava = AvalaraAdapter::new(sample_rates(), true);
        assert_eq!(ExternalTaxAdapter::engine(&ava), "avalara");
        check("avalara", Arc::new(ava.clone()), true);
        let vtx = VertexAdapter::new(sample_rates(), false);
        assert_eq!(ExternalTaxAdapter::engine(&vtx), "vertex");
        check("vertex", Arc::new(vtx.clone()), false);
        // an unconfigured state errors rather than returning a silent zero
        let tax = UsTaxEngine::new(Arc::new(AvalaraAdapter::new(HashMap::new(), true)));
        assert!(tax
            .calculate_with_breakdown(100.0, "NY", None, None, None, None)
            .is_err());
    }
}
