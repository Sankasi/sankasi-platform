//! BL4536 + BL4559: United States country pack.
//!
//! Provides US-specific manifest values, a sales-tax engine with nexus rules,
//! rate lookup by state/county/city/ZIP through a provider trait (built-in
//! table plus an external stub), exemption certificates, per-state rounding,
//! and EIN/SSN/ZIP validators.

use crate::manifest::PackManifest;
use crate::traits::{AddressFormatter, DateFormatter, IdValidator, NumberFormatter, TaxEngine};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

/// US pack manifest: USD, MM/DD/YYYY, comma thousands, January fiscal year.
pub fn manifest() -> PackManifest {
    PackManifest {
        code: "us".to_string(),
        name: "United States".to_string(),
        currency: "USD".to_string(),
        date_format: "MM/DD/YYYY".to_string(),
        number_decimal_sep: ".".to_string(),
        number_thousands_sep: ",".to_string(),
        fiscal_year_start_month: 1,
        address_field_order: "street,city,state,postal_code,country".to_string(),
        id_validators: "ssn,ein,zip".to_string(),
    }
}

// ---------------------------------------------------------------------------
// BL4559: Sales-tax types
// ---------------------------------------------------------------------------

/// A single jurisdiction's tax rate component.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxRateComponent {
    /// Jurisdiction identifier, e.g. "US-CA", "US-CA-073", "US-CA-SF".
    pub jurisdiction: String,
    /// Rate type: state, county, city, district, special.
    pub rate_type: String,
    /// Decimal rate, e.g. 0.0625 = 6.25%.
    pub rate: f64,
}

/// Breakdown of tax across jurisdictions for one transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxBreakdown {
    /// Per-jurisdiction components that sum to `total_tax`.
    pub components: Vec<TaxRateComponent>,
    /// Total tax amount after rounding.
    pub total_tax: f64,
    /// The combined effective rate.
    pub effective_rate: f64,
}

/// Nexus reason for a jurisdiction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum NexusReason {
    PhysicalPresence,
    EconomicNexus,
    MarketplaceFacilitator,
    AffiliateClickThrough,
}

/// A jurisdiction where the tenant has nexus.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NexusJurisdiction {
    pub state: String,
    pub reasons: Vec<NexusReason>,
}

/// Exemption certificate record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExemptionCertificate {
    pub customer_id: String,
    pub exemption_type: String,
    pub certificate_number: String,
    pub jurisdiction: String,
    pub valid_from: String,
    pub valid_to: Option<String>,
}

/// Rounding rule per state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundingRule {
    /// Round half-up to the nearest cent (most states).
    HalfUp,
    /// Truncate (round down) to the nearest cent.
    Truncate,
    /// Vendor's option (default to half-up).
    VendorOption,
}

// ---------------------------------------------------------------------------
// BL4559: Provider trait
// ---------------------------------------------------------------------------

/// Trait for sales-tax rate providers. The pack ships a built-in static
/// table (`StaticTaxProvider`) and an external stub (`ExternalStubProvider`)
/// that returns configurable rates for testing and integration.
pub trait SalesTaxProvider: Send + Sync {
    /// Look up the combined rate and breakdown for a ship-to address.
    fn lookup_rate(
        &self,
        state: &str,
        county: Option<&str>,
        city: Option<&str>,
        zip: Option<&str>,
    ) -> Result<Vec<TaxRateComponent>, String>;

    /// Validate an exemption certificate against the issuing authority.
    /// Returns true if the certificate is currently valid.
    fn validate_certificate(&self, cert: &ExemptionCertificate) -> Result<bool, String>;
}

// ---------------------------------------------------------------------------
// BL4559: Built-in static tax table
// ---------------------------------------------------------------------------

/// A built-in tax provider using a static table of state base rates.
/// County/city/district overlays are not included in this minimal table;
/// production deployments should use an external provider (Avalara, Vertex,
/// TaxJar) via `ExternalStubProvider` or a real HTTP-backed implementation.
pub struct StaticTaxProvider {
    /// State code → base state rate.
    state_rates: HashMap<String, f64>,
}

impl StaticTaxProvider {
    /// Create the provider with the standard state base rates (2026).
    pub fn new() -> Self {
        let mut m = HashMap::new();
        // States with no sales tax.
        for s in ["AK", "DE", "MT", "NH", "OR"] {
            m.insert(s.to_string(), 0.0);
        }
        // Sample of state base rates (not exhaustive; external provider fills gaps).
        m.insert("AL".into(), 0.04);
        m.insert("AZ".into(), 0.056);
        m.insert("AR".into(), 0.065);
        m.insert("CA".into(), 0.0725);
        m.insert("CO".into(), 0.029);
        m.insert("CT".into(), 0.0635);
        m.insert("FL".into(), 0.06);
        m.insert("GA".into(), 0.04);
        m.insert("HI".into(), 0.04);
        m.insert("ID".into(), 0.06);
        m.insert("IL".into(), 0.0625);
        m.insert("IN".into(), 0.07);
        m.insert("IA".into(), 0.06);
        m.insert("KS".into(), 0.065);
        m.insert("KY".into(), 0.06);
        m.insert("LA".into(), 0.0445);
        m.insert("ME".into(), 0.055);
        m.insert("MD".into(), 0.06);
        m.insert("MA".into(), 0.0625);
        m.insert("MI".into(), 0.06);
        m.insert("MN".into(), 0.06875);
        m.insert("MS".into(), 0.07);
        m.insert("MO".into(), 0.04225);
        m.insert("NE".into(), 0.055);
        m.insert("NV".into(), 0.0685);
        m.insert("NJ".into(), 0.06625);
        m.insert("NM".into(), 0.05125);
        m.insert("NY".into(), 0.04);
        m.insert("NC".into(), 0.0475);
        m.insert("ND".into(), 0.05);
        m.insert("OH".into(), 0.0575);
        m.insert("OK".into(), 0.045);
        m.insert("PA".into(), 0.06);
        m.insert("RI".into(), 0.07);
        m.insert("SC".into(), 0.06);
        m.insert("SD".into(), 0.045);
        m.insert("TN".into(), 0.07);
        m.insert("TX".into(), 0.0625);
        m.insert("UT".into(), 0.0485);
        m.insert("VT".into(), 0.06);
        m.insert("VA".into(), 0.053);
        m.insert("WA".into(), 0.065);
        m.insert("WV".into(), 0.06);
        m.insert("WI".into(), 0.05);
        m.insert("WY".into(), 0.04);
        m.insert("DC".into(), 0.06);
        Self { state_rates: m }
    }
}

impl Default for StaticTaxProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SalesTaxProvider for StaticTaxProvider {
    fn lookup_rate(
        &self,
        state: &str,
        _county: Option<&str>,
        _city: Option<&str>,
        _zip: Option<&str>,
    ) -> Result<Vec<TaxRateComponent>, String> {
        let st = state.to_uppercase();
        let rate = self
            .state_rates
            .get(&st)
            .copied()
            .ok_or_else(|| format!("unknown state code: {state}"))?;
        Ok(vec![TaxRateComponent {
            jurisdiction: format!("US-{st}"),
            rate_type: "state".to_string(),
            rate,
        }])
    }

    fn validate_certificate(&self, cert: &ExemptionCertificate) -> Result<bool, String> {
        // Static provider cannot verify against an authority; accept if dates are valid.
        let now = chrono::Utc::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        if cert.valid_from > now {
            return Ok(false);
        }
        if let Some(ref end) = cert.valid_to {
            if *end < now {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// BL4559: External stub provider (for testing / integration scaffolding)
// ---------------------------------------------------------------------------

/// A configurable stub provider for tests and integration scaffolding.
/// Rates and validation results are set at construction time.
pub struct ExternalStubProvider {
    rates: HashMap<String, Vec<TaxRateComponent>>,
    cert_valid: bool,
}

impl ExternalStubProvider {
    /// Create a stub that returns the given rates keyed by state code and
    /// always returns `cert_valid` for certificate validation.
    pub fn new(rates: HashMap<String, Vec<TaxRateComponent>>, cert_valid: bool) -> Self {
        Self { rates, cert_valid }
    }
}

impl SalesTaxProvider for ExternalStubProvider {
    fn lookup_rate(
        &self,
        state: &str,
        _county: Option<&str>,
        _city: Option<&str>,
        _zip: Option<&str>,
    ) -> Result<Vec<TaxRateComponent>, String> {
        let st = state.to_uppercase();
        self.rates
            .get(&st)
            .cloned()
            .ok_or_else(|| format!("stub: no rate configured for state {state}"))
    }

    fn validate_certificate(&self, _cert: &ExemptionCertificate) -> Result<bool, String> {
        Ok(self.cert_valid)
    }
}

// ---------------------------------------------------------------------------
// BL4559: Per-state rounding rules
// ---------------------------------------------------------------------------

/// Return the rounding rule for a given state. Most states use half-up;
/// a few use truncate or vendor's option.
pub fn rounding_rule_for_state(state: &str) -> RoundingRule {
    match state.to_uppercase().as_str() {
        // States that require truncation (round-down).
        "VT" | "WV" => RoundingRule::Truncate,
        // States that allow vendor's option.
        "DC" | "KS" | "MO" | "OH" | "OK" | "SC" | "UT" | "VA" => RoundingRule::VendorOption,
        // All others: half-up.
        _ => RoundingRule::HalfUp,
    }
}

/// Apply the rounding rule to a raw tax amount, returning cents-rounded value.
fn apply_rounding(amount: f64, rule: RoundingRule) -> f64 {
    match rule {
        RoundingRule::Truncate => (amount * 100.0).floor() / 100.0,
        RoundingRule::HalfUp | RoundingRule::VendorOption => (amount * 100.0).round() / 100.0,
    }
}

// ---------------------------------------------------------------------------
// BL4559: Nexus determination
// ---------------------------------------------------------------------------

/// Determine nexus jurisdictions for a tenant based on physical-presence
/// addresses. Economic-nexus, marketplace-facilitator and affiliate thresholds
/// require ERP invoice data and are left as extension points; this function
/// covers the physical-presence case which applies to every tenant with an
/// in-state address.
pub fn determine_nexus(
    tenant_addresses: &[(&str, &str)], // (label, state_code)
) -> Vec<NexusJurisdiction> {
    let mut seen: HashMap<String, Vec<NexusReason>> = HashMap::new();
    for (_label, state) in tenant_addresses {
        let st = state.to_uppercase();
        seen.entry(st)
            .or_default()
            .push(NexusReason::PhysicalPresence);
    }
    seen.into_iter()
        .map(|(state, reasons)| NexusJurisdiction { state, reasons })
        .collect()
}

// ---------------------------------------------------------------------------
// BL4559: US sales-tax engine
// ---------------------------------------------------------------------------

/// US sales-tax engine backed by a pluggable `SalesTaxProvider`.
pub struct UsTaxEngine {
    provider: Arc<dyn SalesTaxProvider>,
}

impl UsTaxEngine {
    /// Create an engine with the given provider.
    pub fn new(provider: Arc<dyn SalesTaxProvider>) -> Self {
        Self { provider }
    }

    /// Calculate tax with full breakdown, applying per-state rounding and
    /// respecting exemption certificates.
    pub fn calculate_with_breakdown(
        &self,
        amount: f64,
        state: &str,
        county: Option<&str>,
        city: Option<&str>,
        zip: Option<&str>,
        exemption: Option<&ExemptionCertificate>,
    ) -> Result<TaxBreakdown, String> {
        // If a valid exemption applies for this jurisdiction, tax is zero.
        if let Some(cert) = exemption {
            let st = state.to_uppercase();
            let applies = cert.jurisdiction == "ALL" || cert.jurisdiction.to_uppercase() == st;
            if applies {
                let valid = self.provider.validate_certificate(cert)?;
                if valid {
                    return Ok(TaxBreakdown {
                        components: vec![],
                        total_tax: 0.0,
                        effective_rate: 0.0,
                    });
                }
            }
        }

        let components = self.provider.lookup_rate(state, county, city, zip)?;
        let combined: f64 = components.iter().map(|c| c.rate).sum();
        let raw_tax = amount * combined;
        let rule = rounding_rule_for_state(state);
        let total_tax = apply_rounding(raw_tax, rule);

        Ok(TaxBreakdown {
            components,
            total_tax,
            effective_rate: combined,
        })
    }
}

impl TaxEngine for UsTaxEngine {
    fn calculate_tax(
        &self,
        _tenant_id: &str,
        amount: f64,
        _tx_type: &str,
        jurisdiction: Option<&str>,
    ) -> Result<f64, String> {
        // Parse jurisdiction as a state code (e.g. "CA", "US-CA").
        let state = jurisdiction
            .and_then(|j| j.strip_prefix("US-").or(Some(j)))
            .unwrap_or("CA");
        let breakdown = self.calculate_with_breakdown(amount, state, None, None, None, None)?;
        Ok(breakdown.total_tax)
    }
}

// ---------------------------------------------------------------------------
// BL4559: Identifier validators (SSN, EIN, ZIP)
// ---------------------------------------------------------------------------

/// US identifier validator. Validates SSN, EIN and ZIP formats.
pub struct UsIdValidator;

impl IdValidator for UsIdValidator {
    fn validate(&self, kind: &str, value: &str) -> bool {
        match kind {
            "ssn" => validate_ssn(value),
            "ein" => validate_ein(value),
            "zip" => validate_zip(value),
            _ => false,
        }
    }
}

/// Validate SSN format: XXX-XX-XXXX, no all-zero groups, no 666 area,
/// no 900–999 area (SSA reserved ranges).
fn validate_ssn(value: &str) -> bool {
    if value.len() != 11 {
        return false;
    }
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 3 || parts[1].len() != 2 || parts[2].len() != 4 {
        return false;
    }
    if !parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        return false;
    }
    // Reject all-zero groups.
    if parts[0] == "000" || parts[1] == "00" || parts[2] == "0000" {
        return false;
    }
    // Reject 666 area (never issued).
    if parts[0] == "666" {
        return false;
    }
    // Reject 900–999 area (reserved).
    if let Ok(area) = parts[0].parse::<u32>() {
        if area >= 900 {
            return false;
        }
    }
    true
}

/// Validate EIN format: XX-XXXXXXX (9 digits with dash after 2nd).
fn validate_ein(value: &str) -> bool {
    if value.len() != 10 {
        return false;
    }
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 2
        && parts[0].len() == 2
        && parts[1].len() == 7
        && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
}

/// Validate US ZIP code: 5 digits or ZIP+4 (NNNNN-NNNN).
fn validate_zip(value: &str) -> bool {
    if value.len() == 5 {
        return value.chars().all(|c| c.is_ascii_digit());
    }
    if value.len() == 10 {
        let parts: Vec<&str> = value.split('-').collect();
        return parts.len() == 2
            && parts[0].len() == 5
            && parts[1].len() == 4
            && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()));
    }
    false
}

/// US address formatter: street, city, state zip, country.
pub struct UsAddressFormatter;

impl AddressFormatter for UsAddressFormatter {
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
        let zip = get("postal_code");
        let country = get("country");
        format!("{street}, {city}, {state} {zip}, {country}")
    }
}

/// US number formatter: comma thousands, period decimal, Western grouping (every 3 digits).
pub struct UsNumberFormatter;

impl NumberFormatter for UsNumberFormatter {
    fn format_decimal(&self, value: f64) -> String {
        let negative = value < 0.0;
        let abs = value.abs();
        let int_part = abs.trunc() as u64;
        let frac = ((abs - int_part as f64) * 100.0).round() as u64;
        let int_str = int_part.to_string();
        let mut grouped = String::new();
        for (i, ch) in int_str.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        let result = format!("{}.{:02}", grouped.chars().rev().collect::<String>(), frac);
        if negative {
            format!("-{result}")
        } else {
            result
        }
    }
}

/// US date formatter: MM/DD/YYYY.
pub struct UsDateFormatter;

impl DateFormatter for UsDateFormatter {
    fn format_date(&self, year: i32, month: u32, day: u32) -> String {
        format!("{month:02}/{day:02}/{year}")
    }
}

// ---------------------------------------------------------------------------
// BL4559: Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4559_tests {
    use super::*;

    /// BL4559: nexus includes every state where the tenant has a physical address.
    #[test]
    fn bl4559_nexus_from_physical_addresses() {
        let addrs = [("hq", "CA"), ("warehouse", "TX"), ("remote", "CA")];
        let nexus = determine_nexus(&addrs);
        let states: Vec<&str> = nexus.iter().map(|n| n.state.as_str()).collect();
        assert!(states.contains(&"CA"), "CA must be in nexus");
        assert!(states.contains(&"TX"), "TX must be in nexus");
        let ca = nexus.iter().find(|n| n.state == "CA").unwrap();
        assert!(ca.reasons.contains(&NexusReason::PhysicalPresence));
    }

    /// BL4559: static provider returns the correct state base rate.
    #[test]
    fn bl4559_static_provider_returns_state_rate() {
        let p = StaticTaxProvider::new();
        let comps = p.lookup_rate("CA", None, None, None).unwrap();
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].jurisdiction, "US-CA");
        assert!(
            (comps[0].rate - 0.0725).abs() < 1e-9,
            "CA base rate is 7.25%"
        );
    }

    /// BL4559: unknown state returns an error from the provider.
    #[test]
    fn bl4559_unknown_state_errors() {
        let p = StaticTaxProvider::new();
        assert!(p.lookup_rate("ZZ", None, None, None).is_err());
    }

    /// BL4559: tax calculation with breakdown applies half-up rounding for CA.
    #[test]
    fn bl4559_tax_breakdown_half_up_rounding() {
        let engine = UsTaxEngine::new(Arc::new(StaticTaxProvider::new()));
        let bd = engine
            .calculate_with_breakdown(100.0, "CA", None, None, None, None)
            .unwrap();
        // 100 * 0.0725 = 7.25 exactly.
        assert!((bd.total_tax - 7.25).abs() < 1e-9);
        assert!((bd.effective_rate - 0.0725).abs() < 1e-9);
        assert_eq!(bd.components.len(), 1);
    }

    /// BL4559: Vermont uses truncate rounding (round-down).
    #[test]
    fn bl4559_vermont_truncate_rounding() {
        let mut rates = HashMap::new();
        rates.insert(
            "VT".to_string(),
            vec![TaxRateComponent {
                jurisdiction: "US-VT".into(),
                rate_type: "state".into(),
                rate: 0.06,
            }],
        );
        let engine = UsTaxEngine::new(Arc::new(ExternalStubProvider::new(rates, true)));
        // 33.33 * 0.06 = 1.9998 → truncate → 1.99
        let bd = engine
            .calculate_with_breakdown(33.33, "VT", None, None, None, None)
            .unwrap();
        assert!(
            (bd.total_tax - 1.99).abs() < 1e-9,
            "VT truncates: got {}",
            bd.total_tax
        );
    }

    /// BL4559: valid exemption certificate zeroes tax.
    #[test]
    fn bl4559_exemption_zeroes_tax() {
        let engine = UsTaxEngine::new(Arc::new(StaticTaxProvider::new()));
        let cert = ExemptionCertificate {
            customer_id: "cust-1".into(),
            exemption_type: "resale".into(),
            certificate_number: "CERT-001".into(),
            jurisdiction: "CA".into(),
            valid_from: "2020-01-01".into(),
            valid_to: Some("2030-12-31".into()),
        };
        let bd = engine
            .calculate_with_breakdown(100.0, "CA", None, None, None, Some(&cert))
            .unwrap();
        assert!(
            (bd.total_tax - 0.0).abs() < 1e-9,
            "exempt transaction has zero tax"
        );
        assert!(bd.components.is_empty());
    }

    /// BL4559: expired exemption does NOT zero tax.
    #[test]
    fn bl4559_expired_exemption_does_not_apply() {
        let engine = UsTaxEngine::new(Arc::new(StaticTaxProvider::new()));
        let cert = ExemptionCertificate {
            customer_id: "cust-2".into(),
            exemption_type: "nonprofit".into(),
            certificate_number: "CERT-002".into(),
            jurisdiction: "ALL".into(),
            valid_from: "2020-01-01".into(),
            valid_to: Some("2021-01-01".into()),
        };
        let bd = engine
            .calculate_with_breakdown(100.0, "CA", None, None, None, Some(&cert))
            .unwrap();
        assert!(bd.total_tax > 0.0, "expired exemption must not zero tax");
    }

    /// BL4559: external stub provider returns configured multi-component rates.
    #[test]
    fn bl4559_external_stub_multi_component() {
        let mut rates = HashMap::new();
        rates.insert(
            "TX".to_string(),
            vec![
                TaxRateComponent {
                    jurisdiction: "US-TX".into(),
                    rate_type: "state".into(),
                    rate: 0.0625,
                },
                TaxRateComponent {
                    jurisdiction: "US-TX-141".into(),
                    rate_type: "county".into(),
                    rate: 0.01,
                },
                TaxRateComponent {
                    jurisdiction: "US-TX-Dallas".into(),
                    rate_type: "city".into(),
                    rate: 0.01,
                },
            ],
        );
        let engine = UsTaxEngine::new(Arc::new(ExternalStubProvider::new(rates, true)));
        let bd = engine
            .calculate_with_breakdown(200.0, "TX", Some("Dallas"), Some("Dallas"), None, None)
            .unwrap();
        // 6.25 + 1.0 + 1.0 = 8.25%; 200 * 0.0825 = 16.50
        assert!((bd.effective_rate - 0.0825).abs() < 1e-9);
        assert!((bd.total_tax - 16.50).abs() < 1e-9);
        assert_eq!(bd.components.len(), 3);
    }

    /// BL4559: TaxEngine trait impl parses US-XX jurisdiction prefix.
    #[test]
    fn bl4559_trait_impl_parses_jurisdiction_prefix() {
        let engine = UsTaxEngine::new(Arc::new(StaticTaxProvider::new()));
        let tax = TaxEngine::calculate_tax(&engine, "t1", 100.0, "sale", Some("US-NY")).unwrap();
        // NY base rate 4%.
        assert!((tax - 4.0).abs() < 1e-9, "NY tax via trait: got {tax}");
    }

    /// BL4559: SSN validator rejects invalid formats and reserved ranges.
    #[test]
    fn bl4559_ssn_validation() {
        let v = UsIdValidator;
        assert!(v.validate("ssn", "123-45-6789"), "valid SSN accepted");
        assert!(!v.validate("ssn", "000-45-6789"), "all-zero area rejected");
        assert!(!v.validate("ssn", "123-00-6789"), "all-zero group rejected");
        assert!(
            !v.validate("ssn", "123-45-0000"),
            "all-zero serial rejected"
        );
        assert!(!v.validate("ssn", "666-45-6789"), "666 area rejected");
        assert!(!v.validate("ssn", "900-45-6789"), "900+ area rejected");
        assert!(!v.validate("ssn", "123456789"), "no dashes rejected");
        assert!(!v.validate("ssn", "12-345-6789"), "wrong grouping rejected");
    }

    /// BL4559: EIN validator accepts valid format and rejects invalid.
    #[test]
    fn bl4559_ein_validation() {
        let v = UsIdValidator;
        assert!(v.validate("ein", "12-3456789"), "valid EIN accepted");
        assert!(!v.validate("ein", "123-456789"), "wrong grouping rejected");
        assert!(!v.validate("ein", "123456789"), "no dash rejected");
        assert!(
            !v.validate("ein", "AB-3456789"),
            "non-digit prefix rejected"
        );
    }

    /// BL4559: ZIP validator accepts 5-digit and ZIP+4, rejects invalid.
    #[test]
    fn bl4559_zip_validation() {
        let v = UsIdValidator;
        assert!(v.validate("zip", "90210"), "5-digit ZIP accepted");
        assert!(v.validate("zip", "90210-1234"), "ZIP+4 accepted");
        assert!(!v.validate("zip", "9021"), "4 digits rejected");
        assert!(!v.validate("zip", "902101234"), "9 digits no dash rejected");
        assert!(!v.validate("zip", "ABCDE"), "letters rejected");
        assert!(!v.validate("zip", "90210-123"), "short +4 rejected");
    }

    /// BL4559: rounding rules are correct for known states.
    #[test]
    fn bl4559_rounding_rules_per_state() {
        assert_eq!(rounding_rule_for_state("VT"), RoundingRule::Truncate);
        assert_eq!(rounding_rule_for_state("WV"), RoundingRule::Truncate);
        assert_eq!(rounding_rule_for_state("DC"), RoundingRule::VendorOption);
        assert_eq!(rounding_rule_for_state("KS"), RoundingRule::VendorOption);
        assert_eq!(rounding_rule_for_state("CA"), RoundingRule::HalfUp);
        assert_eq!(rounding_rule_for_state("NY"), RoundingRule::HalfUp);
    }

    /// BL4559: manifest includes zip in id_validators.
    #[test]
    fn bl4559_manifest_includes_zip_validator() {
        let m = manifest();
        assert!(
            m.id_validators.contains("zip"),
            "BL4559: manifest must list zip validator"
        );
    }
}

/// BL4679 row 64: multi-jurisdiction tax (state + county + city) on one invoice.
#[test]
fn bl4679_invoice_multi_jurisdiction_tax() {
    struct ThreeTier;
    impl SalesTaxProvider for ThreeTier {
        fn lookup_rate(
            &self,
            _state: &str,
            _county: Option<&str>,
            _city: Option<&str>,
            _zip: Option<&str>,
        ) -> std::result::Result<Vec<TaxRateComponent>, String> {
            Ok(vec![
                TaxRateComponent {
                    jurisdiction: "US-CA".into(),
                    rate_type: "state".into(),
                    rate: 0.06,
                },
                TaxRateComponent {
                    jurisdiction: "US-CA-SC".into(),
                    rate_type: "county".into(),
                    rate: 0.01,
                },
                TaxRateComponent {
                    jurisdiction: "US-CA-SJ".into(),
                    rate_type: "city".into(),
                    rate: 0.005,
                },
            ])
        }

        fn validate_certificate(
            &self,
            _cert: &ExemptionCertificate,
        ) -> std::result::Result<bool, String> {
            Ok(false)
        }
    }
    let engine = UsTaxEngine::new(Arc::new(ThreeTier));
    // One invoice with three lines.
    let lines = [1000.0f64, 250.0, 99.5];
    let subtotal: f64 = lines.iter().sum();
    let bd = engine
        .calculate_with_breakdown(
            subtotal,
            "CA",
            Some("Santa Clara"),
            Some("San Jose"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(bd.components.len(), 3, "state, county and city components");
    assert!((bd.effective_rate - 0.075).abs() < 1e-9);
    assert!((bd.total_tax - subtotal * 0.075).abs() < 0.01);
    assert_eq!(bd.components[0].rate_type, "state");
    assert_eq!(bd.components[1].rate_type, "county");
    assert_eq!(bd.components[2].rate_type, "city");
}
