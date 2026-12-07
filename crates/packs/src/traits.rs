//! BL4536: Trait interfaces for country-pack capabilities.
//!
//! Every trait is object-safe so the registry can store boxed implementations.
//! Real packs implement these; stubs return sensible defaults.

/// Tax calculation engine. Computes tax on a transaction amount given the
/// tenant, transaction type and optional jurisdiction hint.
pub trait TaxEngine {
    /// Calculate tax on `amount` for `tenant_id`. `tx_type` is a string like
    /// "sale", "purchase", "service". `jurisdiction` is an optional hint
    /// (state code, GST zone, …). Returns the tax amount or an error.
    fn calculate_tax(
        &self,
        tenant_id: &str,
        amount: f64,
        tx_type: &str,
        jurisdiction: Option<&str>,
    ) -> Result<f64, String>;
}

/// Country-specific identifier validator (SSN, PAN, GSTIN, EIN, Aadhaar, …).
pub trait IdValidator {
    /// Validate `value` as identifier kind `kind` (e.g. "ssn", "pan").
    /// Returns true if the format and checksum are valid.
    fn validate(&self, kind: &str, value: &str) -> bool;
}

/// Locale-aware address formatter.
pub trait AddressFormatter {
    /// Format address fields into a single display line.
    /// `fields` is a slice of (key, value) pairs where keys are standard
    /// names: "street", "city", "state", "postal_code", "country".
    fn format_line(&self, fields: &[(&str, &str)]) -> String;
}

/// Locale-aware number formatter.
pub trait NumberFormatter {
    /// Format a decimal number with the locale's grouping and separators.
    fn format_decimal(&self, value: f64) -> String;
}

/// Locale-aware date formatter.
pub trait DateFormatter {
    /// Format a date given year, month (1–12), day (1–31).
    fn format_date(&self, year: i32, month: u32, day: u32) -> String;
}
