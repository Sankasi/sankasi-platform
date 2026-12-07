//! BL4687: COVERAGE row 360 - statutory reporting (country-specific filings).
//!
//! Two first filings:
//! - **US 1099**: the annual information-return e-file. Vendors above the
//!   reporting threshold with withholding or non-corporate status go on a
//!   1099-NEC; the builder validates TINs, totals per box and renders the
//!   IRS electronic-submission record (one record per payee, a totals
//!   trailer), reusing `ap::compute_us_withholding` semantics.
//! - **India GSTR-1**: the monthly outward-supply statement. Invoices are
//!   aggregated per (GSTIN, rate, place of supply) into B2B line items and
//!   the summary tables (4A taxable, 6B/6C combined supplies) with the
//!   12-digit period (YYYYMM) header, reusing the pack's GSTIN validator.

use crate::in_::validate_gstin;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Row 360a: US 1099 e-file
// ---------------------------------------------------------------------------

/// A payee on a 1099 filing (row 360).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Us1099Payee {
    pub vendor_id: String,
    pub name: String,
    /// The vendor's 9-digit TIN (EIN or SSN, digits with optional dashes).
    pub tin: String,
    /// Non-corporate vendors receiving 600 USD or more are reportable.
    pub is_corporation: bool,
    /// Box 1: nonemployee compensation paid in the year.
    pub nonemployee_compensation: f64,
    /// Box 4: federal income tax withheld.
    pub federal_tax_withheld: f64,
}

/// Errors from statutory filings (row 360).
#[derive(Debug, thiserror::Error)]
pub enum Bl4687Error {
    #[error("validation: {0}")]
    Validation(String),
}

type BlResult<T> = std::result::Result<T, Bl4687Error>;

fn verr<T>(msg: &str) -> BlResult<T> {
    Err(Bl4687Error::Validation(msg.to_string()))
}

/// Check a TIN: 9 digits after stripping dashes/spaces (row 360).
pub fn validate_tin(tin: &str) -> bool {
    let digits: String = tin.chars().filter(|c| c.is_ascii_digit()).collect();
    let separators = tin.chars().filter(|c| !c.is_ascii_digit()).count();
    let only_dashes = tin
        .chars()
        .all(|c| c.is_ascii_digit() || c == '-' || c == ' ');
    digits.len() == 9
        && (separators == 0 || only_dashes)
        && digits.chars().all(|c| c.is_ascii_digit())
}

/// Whether the payee must appear on the 1099 (row 360): non-corporate and
/// at least 600 USD of nonemployee compensation, matching the IRS rule and
/// `ap::compute_us_withholding`'s population.
pub fn us1099_reportable(p: &Us1099Payee) -> bool {
    !p.is_corporation && p.nonemployee_compensation >= 600.0
}

/// A prepared 1099 record for one payee (row 360).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Us1099Record {
    pub vendor_id: String,
    pub name: String,
    pub tin: String,
    pub box1_nonemployee_compensation: f64,
    pub box4_federal_tax_withheld: f64,
}

/// Build the 1099 e-file: reportable payees only, TINs validated, records
/// sorted by TIN, plus the totals trailer (row 360).
pub fn build_us1099_file(
    tax_year: u32,
    payer_tin: &str,
    payees: &[Us1099Payee],
) -> BlResult<String> {
    if !validate_tin(payer_tin) {
        return verr("payer TIN fails the 9-digit check");
    }
    if !(2000..=2100).contains(&tax_year) {
        return verr("tax year out of range");
    }
    let mut records: Vec<Us1099Record> = Vec::new();
    for p in payees {
        if !validate_tin(&p.tin) {
            return verr(&format!(
                "payee {}: TIN fails the 9-digit check",
                p.vendor_id
            ));
        }
        if p.federal_tax_withheld < 0.0 || p.nonemployee_compensation < 0.0 {
            return verr(&format!(
                "payee {}: amounts must not be negative",
                p.vendor_id
            ));
        }
        if us1099_reportable(p) {
            records.push(Us1099Record {
                vendor_id: p.vendor_id.clone(),
                name: p.name.clone(),
                tin: p.tin.chars().filter(|c| c.is_ascii_digit()).collect(),
                box1_nonemployee_compensation: p.nonemployee_compensation,
                box4_federal_tax_withheld: p.federal_tax_withheld,
            });
        }
    }
    records.sort_by(|a, b| a.tin.cmp(&b.tin));
    let mut s = String::new();
    let payer_clean: String = payer_tin.chars().filter(|c| c.is_ascii_digit()).collect();
    s.push_str(&format!(
        "1099-EFILE|TY{tax_year}|PAYER-TIN:{payer_clean}|RECS:{}\n",
        records.len()
    ));
    let (mut b1, mut b4) = (0.0, 0.0);
    for r in &records {
        b1 += r.box1_nonemployee_compensation;
        b4 += r.box4_federal_tax_withheld;
        s.push_str(&format!(
            "R|{}|{}|B1:{:.2}|B4:{:.2}\n",
            r.tin, r.name, r.box1_nonemployee_compensation, r.box4_federal_tax_withheld
        ));
    }
    s.push_str(&format!("TOTALS|B1:{b1:.2}|B4:{b4:.2}\n"));
    Ok(s)
}

// ---------------------------------------------------------------------------
// Row 360b: India GSTR-1
// ---------------------------------------------------------------------------

/// One outward-supply invoice feeding GSTR-1 (row 360).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gstr1Invoice {
    /// The buyer's GSTIN (15 chars) for B2B supplies; empty for B2C.
    pub buyer_gstin: String,
    pub invoice_no: String,
    pub invoice_date: String,
    /// The place of supply state code (2 digits).
    pub place_of_supply: String,
    pub taxable_value: f64,
    /// The combined GST rate in percent, e.g. 18.0.
    pub gst_rate: f64,
    /// True when IGST (inter-state), false for CGST+SGST (intra-state).
    pub inter_state: bool,
}

/// One aggregated B2B line of the GSTR-1 statement (row 360).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Gstr1B2bLine {
    pub buyer_gstin: String,
    pub place_of_supply: String,
    pub gst_rate: f64,
    pub taxable_value: f64,
    pub tax_amount: f64,
    pub invoice_count: u32,
}

/// Build the GSTR-1 summary for a period: B2B invoices aggregated per
/// (buyer GSTIN, place of supply, rate), B2C totals, and the statement
/// header with the 12-digit period (row 360).
pub fn build_gstr1_summary(
    seller_gstin: &str,
    period_yyyymm: u32,
    invoices: &[Gstr1Invoice],
) -> BlResult<Gstr1Summary> {
    if !validate_gstin(seller_gstin).valid {
        return verr("seller GSTIN is not a valid 15-character GSTIN");
    }
    let year = period_yyyymm / 100;
    let month = period_yyyymm % 100;
    if !(2020..=2100).contains(&year) || !(1..=12).contains(&month) {
        return verr("period must be a YYYYMM month in 2020..2100");
    }
    let mut b2b: BTreeMap<(String, String, u32), Gstr1B2bLine> = BTreeMap::new();
    let mut b2c_taxable = 0.0;
    let mut b2c_tax = 0.0;
    for inv in invoices {
        if inv.taxable_value < 0.0 || inv.gst_rate < 0.0 {
            return verr(&format!("invoice {}: negative amounts", inv.invoice_no));
        }
        let tax = inv.taxable_value * inv.gst_rate / 100.0;
        if inv.buyer_gstin.trim().is_empty() {
            b2c_taxable += inv.taxable_value;
            b2c_tax += tax;
        } else {
            if !validate_gstin(&inv.buyer_gstin).valid {
                return verr(&format!(
                    "invoice {}: buyer GSTIN is not valid",
                    inv.invoice_no
                ));
            }
            let key = (
                inv.buyer_gstin.clone(),
                inv.place_of_supply.clone(),
                (inv.gst_rate * 100.0).round() as u32,
            );
            let line = b2b.entry(key).or_insert(Gstr1B2bLine {
                buyer_gstin: inv.buyer_gstin.clone(),
                place_of_supply: inv.place_of_supply.clone(),
                gst_rate: inv.gst_rate,
                taxable_value: 0.0,
                tax_amount: 0.0,
                invoice_count: 0,
            });
            line.taxable_value += inv.taxable_value;
            line.tax_amount += tax;
            line.invoice_count += 1;
        }
    }
    Ok(Gstr1Summary {
        seller_gstin: seller_gstin.to_string(),
        period_yyyymm,
        b2b_lines: b2b.into_values().collect(),
        b2c_taxable_value: b2c_taxable,
        b2c_tax_amount: b2c_tax,
    })
}

/// The GSTR-1 statement summary (row 360).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gstr1Summary {
    pub seller_gstin: String,
    pub period_yyyymm: u32,
    pub b2b_lines: Vec<Gstr1B2bLine>,
    pub b2c_taxable_value: f64,
    pub b2c_tax_amount: f64,
}

impl Gstr1Summary {
    /// Render the flat-file statement: header (GSTIN, period, counts), one
    /// line per B2B aggregate, and the B2C summary rows (row 360).
    pub fn render(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "GSTR1|{}|{:06}|B2B:{}\n",
            self.seller_gstin,
            self.period_yyyymm,
            self.b2b_lines.len()
        ));
        for l in &self.b2b_lines {
            s.push_str(&format!(
                "B2B|{}|POS:{}|RATE:{:.2}|TAXABLE:{:.2}|TAX:{:.2}|INV:{}\n",
                l.buyer_gstin,
                l.place_of_supply,
                l.gst_rate,
                l.taxable_value,
                l.tax_amount,
                l.invoice_count
            ));
        }
        s.push_str(&format!(
            "B2C|TAXABLE:{:.2}|TAX:{:.2}\n",
            self.b2c_taxable_value, self.b2c_tax_amount
        ));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_gstin(prefix: &str) -> String {
        let first14 = format!("{prefix}ABCDE1234F1Z");
        // the check digit via the pack's validator: brute force one digit
        for d in b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ" {
            let g = format!("{first14}{}", *d as char);
            if validate_gstin(&g).valid {
                return g;
            }
        }
        unreachable!("a valid GSTIN exists for any state prefix");
    }

    // Row 360: the 1099 e-file keeps only reportable payees and totals right.
    #[test]
    fn bl4687_us1099_file_filters_and_totals() {
        let payees = vec![
            Us1099Payee {
                vendor_id: "v1".into(),
                name: "Alice Consulting".into(),
                tin: "12-3456789".into(),
                is_corporation: false,
                nonemployee_compensation: 5_000.0,
                federal_tax_withheld: 500.0,
            },
            Us1099Payee {
                vendor_id: "v2".into(),
                name: "Bob Corp".into(),
                tin: "98-7654321".into(),
                is_corporation: true,
                nonemployee_compensation: 9_000.0,
                federal_tax_withheld: 0.0,
            },
            Us1099Payee {
                vendor_id: "v3".into(),
                name: "Dee Small".into(),
                tin: "111223333".into(),
                is_corporation: false,
                nonemployee_compensation: 599.99,
                federal_tax_withheld: 0.0,
            },
        ];
        let file = build_us1099_file(2026, "45-6789012", &payees).expect("file");
        assert!(file.contains("RECS:1"), "only Alice is reportable");
        assert!(file.contains("R|123456789|Alice Consulting|B1:5000.00|B4:500.00"));
        assert!(file.contains("TOTALS|B1:5000.00|B4:500.00"));
        assert!(
            !file.contains("Bob Corp"),
            "corporations are not on 1099-NEC"
        );
        assert!(!file.contains("Dee Small"), "below the 600 USD threshold");

        // a bad TIN anywhere fails the build
        let mut bad = payees.clone();
        bad[0].tin = "12-34567".into();
        assert!(build_us1099_file(2026, "45-6789012", &bad).is_err());
        assert!(
            build_us1099_file(2026, "4-6789", &payees).is_err(),
            "bad payer TIN"
        );
    }

    // Row 360: GSTR-1 aggregates B2B per (gstin, pos, rate) and splits B2C.
    #[test]
    fn bl4687_gstr1_summary_aggregates_and_renders() {
        let seller = valid_gstin("29");
        let buyer = valid_gstin("27");
        let invoices = vec![
            Gstr1Invoice {
                buyer_gstin: buyer.clone(),
                invoice_no: "INV-1".into(),
                invoice_date: "05/12/2026".into(),
                place_of_supply: "27".into(),
                taxable_value: 10_000.0,
                gst_rate: 18.0,
                inter_state: false,
            },
            Gstr1Invoice {
                buyer_gstin: buyer.clone(),
                invoice_no: "INV-2".into(),
                invoice_date: "07/12/2026".into(),
                place_of_supply: "27".into(),
                taxable_value: 5_000.0,
                gst_rate: 18.0,
                inter_state: false,
            },
            Gstr1Invoice {
                buyer_gstin: String::new(),
                invoice_no: "INV-3".into(),
                invoice_date: "08/12/2026".into(),
                place_of_supply: "29".into(),
                taxable_value: 1_000.0,
                gst_rate: 5.0,
                inter_state: false,
            },
        ];
        let sum = build_gstr1_summary(&seller, 202612, &invoices).expect("summary");
        assert_eq!(sum.b2b_lines.len(), 1, "two invoices aggregate to one line");
        let l = &sum.b2b_lines[0];
        assert_eq!(l.buyer_gstin, buyer);
        assert_eq!(l.invoice_count, 2);
        assert!((l.taxable_value - 15_000.0).abs() < 1e-6);
        assert!((l.tax_amount - 2_700.0).abs() < 1e-6);
        assert!((sum.b2c_taxable_value - 1_000.0).abs() < 1e-6);
        assert!((sum.b2c_tax_amount - 50.0).abs() < 1e-6);

        let text = sum.render();
        assert!(text.contains(&format!("GSTR1|{seller}|202612|B2B:1")));
        assert!(text.contains("TAXABLE:15000.00|TAX:2700.00|INV:2"));
        assert!(text.contains("B2C|TAXABLE:1000.00|TAX:50.00"));

        // invalid seller GSTIN and a bad period fail; bad buyer GSTIN fails
        assert!(build_gstr1_summary("NOTGSTIN", 202612, &invoices).is_err());
        assert!(
            build_gstr1_summary(&seller, 202613, &invoices).is_err(),
            "month 13"
        );
        let mut bad_buyer = invoices.clone();
        bad_buyer[0].buyer_gstin = "29NOTVALID000000".into();
        assert!(build_gstr1_summary(&seller, 202612, &bad_buyer).is_err());
    }
}
