//! # sankasi-packs
//!
//! BL4536: Country-pack framework for the Sankasi Platform.
//!
//! Provides trait interfaces and a pack manifest that tenants select at
//! creation time. No country logic lives in the core; every rule is behind
//! a stable trait so that packs (US, IN, …) can coexist. The framework
//! defines:
//!
//! - **PackManifest**: currency, number/date formats, fiscal calendar,
//!   address format, and ID validator identifiers.
//! - **TaxEngine**: tax calculation hooks (rate lookup, nexus, filing).
//! - **IdValidator**: country-specific identifier validation (SSN, PAN, GSTIN).
//! - **AddressFormatter**: locale-aware address rendering.
//! - **NumberFormatter / DateFormatter**: locale-aware formatting.
//!
//! Stub implementations for `packs/us` and `packs/in` are provided as
//! modules; tenants pick a pack via `PackRegistry::get("us")`.

pub mod bl4678_rows;
pub mod bl4687_statutory;
pub mod in_;
pub mod manifest;
pub mod traits;
pub mod us;

pub use manifest::PackManifest;
pub use traits::{AddressFormatter, DateFormatter, IdValidator, NumberFormatter, TaxEngine};

use std::collections::HashMap;
use std::sync::Arc;

/// A registered country pack: its manifest plus boxed trait implementations.
pub struct CountryPack {
    pub manifest: PackManifest,
    pub tax_engine: Arc<dyn TaxEngine + Send + Sync>,
    pub id_validator: Arc<dyn IdValidator + Send + Sync>,
    pub address_formatter: Arc<dyn AddressFormatter + Send + Sync>,
    pub number_formatter: Arc<dyn NumberFormatter + Send + Sync>,
    pub date_formatter: Arc<dyn DateFormatter + Send + Sync>,
}

/// Registry of available country packs. Tenants select a pack by code at
/// creation time; the registry returns a reference to the shared pack.
pub struct PackRegistry {
    packs: HashMap<String, Arc<CountryPack>>,
}

impl PackRegistry {
    /// Create a registry pre-loaded with the built-in stub packs (US, IN).
    pub fn with_defaults() -> Self {
        let mut packs = HashMap::new();
        packs.insert(
            "us".to_string(),
            Arc::new(CountryPack {
                manifest: us::manifest(),
                tax_engine: Arc::new(us::UsTaxEngine::new(Arc::new(us::StaticTaxProvider::new()))),
                id_validator: Arc::new(us::UsIdValidator),
                address_formatter: Arc::new(us::UsAddressFormatter),
                number_formatter: Arc::new(us::UsNumberFormatter),
                date_formatter: Arc::new(us::UsDateFormatter),
            }),
        );
        packs.insert(
            "in".to_string(),
            Arc::new(CountryPack {
                manifest: in_::manifest(),
                tax_engine: Arc::new(in_::InTaxEngine),
                id_validator: Arc::new(in_::InIdValidator),
                address_formatter: Arc::new(in_::InAddressFormatter),
                number_formatter: Arc::new(in_::InNumberFormatter),
                date_formatter: Arc::new(in_::InDateFormatter),
            }),
        );
        Self { packs }
    }

    /// Look up a pack by its ISO 3166-1 alpha-2 code (lowercase).
    pub fn get(&self, code: &str) -> Option<&Arc<CountryPack>> {
        self.packs.get(code)
    }

    /// List all registered pack codes.
    pub fn codes(&self) -> Vec<&str> {
        self.packs.keys().map(|k| k.as_str()).collect()
    }
}

#[cfg(test)]
mod bl4536_tests {
    use super::*;

    /// BL4536: the registry ships with US and IN stub packs.
    #[test]
    fn bl4536_registry_has_us_and_in_packs() {
        let reg = PackRegistry::with_defaults();
        assert!(
            reg.get("us").is_some(),
            "BL4536: US pack must be registered"
        );
        assert!(
            reg.get("in").is_some(),
            "BL4536: IN pack must be registered"
        );
        assert!(
            reg.get("gb").is_none(),
            "BL4536: GB pack must not exist yet"
        );
    }

    /// BL4536: each pack's manifest has the required fields populated.
    #[test]
    fn bl4536_manifests_have_required_fields() {
        let reg = PackRegistry::with_defaults();
        for code in ["us", "in"] {
            let pack = reg.get(code).unwrap();
            assert!(
                !pack.manifest.currency.is_empty(),
                "BL4536: {code} currency"
            );
            assert!(
                !pack.manifest.date_format.is_empty(),
                "BL4536: {code} date_format"
            );
            assert!(
                !pack.manifest.number_decimal_sep.is_empty(),
                "BL4536: {code} decimal sep"
            );
            assert!(
                !pack.manifest.number_thousands_sep.is_empty(),
                "BL4536: {code} thousands sep"
            );
            assert!(
                pack.manifest.fiscal_year_start_month >= 1
                    && pack.manifest.fiscal_year_start_month <= 12,
                "BL4536: {code} fiscal_year_start_month"
            );
        }
    }

    /// BL4536: US pack uses USD, MM/DD/YYYY, comma thousands, period decimal, January fiscal year.
    #[test]
    fn bl4536_us_manifest_values() {
        let reg = PackRegistry::with_defaults();
        let m = &reg.get("us").unwrap().manifest;
        assert_eq!(m.currency, "USD");
        assert_eq!(m.date_format, "MM/DD/YYYY");
        assert_eq!(m.number_thousands_sep, ",");
        assert_eq!(m.number_decimal_sep, ".");
        assert_eq!(m.fiscal_year_start_month, 1);
    }

    /// BL4536: IN pack uses INR, DD/MM/YYYY, comma thousands (Indian grouping), April fiscal year.
    #[test]
    fn bl4536_in_manifest_values() {
        let reg = PackRegistry::with_defaults();
        let m = &reg.get("in").unwrap().manifest;
        assert_eq!(m.currency, "INR");
        assert_eq!(m.date_format, "DD/MM/YYYY");
        assert_eq!(m.number_thousands_sep, ",");
        assert_eq!(m.number_decimal_sep, ".");
        assert_eq!(m.fiscal_year_start_month, 4);
    }

    /// BL4536: US SSN validator accepts valid format, rejects invalid.
    #[test]
    fn bl4536_us_ssn_validation() {
        let reg = PackRegistry::with_defaults();
        let v = &reg.get("us").unwrap().id_validator;
        assert!(v.validate("ssn", "123-45-6789"), "BL4536: valid SSN");
        assert!(
            !v.validate("ssn", "123456789"),
            "BL4536: SSN without dashes"
        );
        assert!(!v.validate("ssn", "000-00-0000"), "BL4536: all-zero SSN");
        assert!(!v.validate("ssn", "abc-de-fghi"), "BL4536: non-numeric SSN");
    }

    /// BL4536: IN PAN validator accepts valid format, rejects invalid.
    #[test]
    fn bl4536_in_pan_validation() {
        let reg = PackRegistry::with_defaults();
        let v = &reg.get("in").unwrap().id_validator;
        assert!(v.validate("pan", "ABCDE1234F"), "BL4536: valid PAN");
        assert!(!v.validate("pan", "ABCDE1234"), "BL4536: PAN too short");
        assert!(!v.validate("pan", "abcde1234f"), "BL4536: lowercase PAN");
        assert!(
            !v.validate("pan", "12345ABCDE"),
            "BL4536: wrong PAN pattern"
        );
    }

    /// BL4536: US address formatter produces single-line US format.
    #[test]
    fn bl4536_us_address_format() {
        let reg = PackRegistry::with_defaults();
        let f = &reg.get("us").unwrap().address_formatter;
        let addr = f.format_line(&[
            ("street", "123 Main St"),
            ("city", "Springfield"),
            ("state", "IL"),
            ("postal_code", "62704"),
            ("country", "US"),
        ]);
        assert!(addr.contains("123 Main St"), "BL4536: street in US address");
        assert!(addr.contains("Springfield"), "BL4536: city in US address");
        assert!(addr.contains("IL"), "BL4536: state in US address");
        assert!(addr.contains("62704"), "BL4536: zip in US address");
    }

    /// BL4536: IN address formatter produces Indian format.
    #[test]
    fn bl4536_in_address_format() {
        let reg = PackRegistry::with_defaults();
        let f = &reg.get("in").unwrap().address_formatter;
        let addr = f.format_line(&[
            ("street", "42 MG Road"),
            ("city", "Bengaluru"),
            ("state", "Karnataka"),
            ("postal_code", "560001"),
            ("country", "IN"),
        ]);
        assert!(addr.contains("42 MG Road"), "BL4536: street in IN address");
        assert!(addr.contains("Bengaluru"), "BL4536: city in IN address");
        assert!(addr.contains("560001"), "BL4536: pincode in IN address");
    }

    /// BL4536: number formatters produce locale-correct output.
    #[test]
    fn bl4536_number_formatting() {
        let reg = PackRegistry::with_defaults();
        let us_fmt = &reg.get("us").unwrap().number_formatter;
        let in_fmt = &reg.get("in").unwrap().number_formatter;
        // Both use comma thousands and period decimal for these values;
        // the distinction matters for Indian grouping at larger numbers.
        assert_eq!(us_fmt.format_decimal(1234567.89), "1,234,567.89");
        assert_eq!(in_fmt.format_decimal(1234567.89), "12,34,567.89");
    }

    /// BL4536: date formatters produce locale-correct output.
    #[test]
    fn bl4536_date_formatting() {
        let reg = PackRegistry::with_defaults();
        let us_fmt = &reg.get("us").unwrap().date_formatter;
        let in_fmt = &reg.get("in").unwrap().date_formatter;
        // 2026-03-15
        assert_eq!(us_fmt.format_date(2026, 3, 15), "03/15/2026");
        assert_eq!(in_fmt.format_date(2026, 3, 15), "15/03/2026");
    }

    /// BL4536: tax engine stubs return Ok (not panic) for any input.
    #[test]
    fn bl4536_tax_engine_stubs_do_not_panic() {
        let reg = PackRegistry::with_defaults();
        let us_tax = &reg.get("us").unwrap().tax_engine;
        let in_tax = &reg.get("in").unwrap().tax_engine;
        // Stubs return zero tax; real implementations will compute rates.
        let us_result = us_tax.calculate_tax("tenant-1", 100.0, "sale", None);
        let in_result = in_tax.calculate_tax("tenant-1", 100.0, "sale", None);
        assert!(us_result.is_ok(), "BL4536: US tax stub must not error");
        assert!(in_result.is_ok(), "BL4536: IN tax stub must not error");
    }
}
