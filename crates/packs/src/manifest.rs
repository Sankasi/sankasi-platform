//! BL4536: Pack manifest — the static configuration a tenant selects.

use serde::{Deserialize, Serialize};

/// Static configuration for a country pack. Tenants pick one at creation
/// time; the values here drive formatting, validation and fiscal logic
/// without any country-specific code in the core.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackManifest {
    /// ISO 3166-1 alpha-2 country code (lowercase), e.g. "us", "in".
    pub code: String,
    /// Human-readable pack name, e.g. "United States", "India".
    pub name: String,
    /// ISO 4217 currency code, e.g. "USD", "INR".
    pub currency: String,
    /// Date format pattern, e.g. "MM/DD/YYYY" or "DD/MM/YYYY".
    pub date_format: String,
    /// Decimal separator for numbers, e.g. "." or ",".
    pub number_decimal_sep: String,
    /// Thousands separator for numbers, e.g. "," or ".".
    pub number_thousands_sep: String,
    /// Fiscal year start month (1 = January, 4 = April, …).
    pub fiscal_year_start_month: u8,
    /// Address field ordering as a comma-separated list of field names,
    /// e.g. "street,city,state,postal_code,country".
    pub address_field_order: String,
    /// Supported ID validator keys, comma-separated, e.g. "ssn,ein" or "pan,gstin,aadhaar".
    pub id_validators: String,
}
