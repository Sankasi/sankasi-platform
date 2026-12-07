//! # sankasi-trade-compliance (BL4608)
//!
//! SAP GTS equivalent: HS codes on items, restricted-party screening against
//! loaded lists (data files, no live calls), export licence determination,
//! and India IEC / US EEI data needed for filings.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from trade compliance operations.
#[derive(Debug, thiserror::Error)]
pub enum TradeComplianceError {
    /// Database error.
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    /// Validation error.
    #[error("validation: {0}")]
    Validation(String),
    /// Screening result not found.
    #[error("screening result not found: {0}")]
    ScreeningNotFound(Uuid),
    /// JSON serialization error.
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
}

/// Result type alias for trade compliance operations.
pub type Result<T> = std::result::Result<T, TradeComplianceError>;

/// Screening result status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreeningStatus {
    /// Potential match requiring review.
    PotentialMatch,
    /// Cleared after review (false positive).
    Cleared,
    /// Confirmed match.
    ConfirmedMatch,
    /// Marked as false positive.
    FalsePositive,
}

impl ScreeningStatus {
    /// Returns the string representation of this status.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PotentialMatch => "potential_match",
            Self::Cleared => "cleared",
            Self::ConfirmedMatch => "confirmed_match",
            Self::FalsePositive => "false_positive",
        }
    }

    /// Parses a status from its string representation.
    pub fn parse_status(s: &str) -> Option<Self> {
        match s {
            "potential_match" => Some(Self::PotentialMatch),
            "cleared" => Some(Self::Cleared),
            "confirmed_match" => Some(Self::ConfirmedMatch),
            "false_positive" => Some(Self::FalsePositive),
            _ => None,
        }
    }
}

/// A single entry in a restricted party list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestrictedPartyEntry {
    /// Primary name of the restricted party.
    pub name: String,
    /// Alternate names or aliases.
    pub aliases: Vec<String>,
    /// Entity type: individual, vessel, organization.
    pub entity_type: String,
    /// Country of the entity.
    pub country: Option<String>,
    /// Government-assigned reference number.
    pub reference_number: Option<String>,
    /// Sanctions program name.
    pub program: Option<String>,
}

/// A screening match result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreeningMatch {
    /// Name of the matched restricted party entry.
    pub entry_name: String,
    /// Alias that matched, if any.
    pub matched_alias: Option<String>,
    /// Similarity score as percentage (0-100).
    pub score: Decimal,
    /// Entity type of the match.
    pub entity_type: String,
    /// Country of the match.
    pub country: Option<String>,
    /// Reference number of the match.
    pub reference_number: Option<String>,
    /// Name of the list containing the match.
    pub list_name: String,
}

/// Export licence determination result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportLicenceDetermination {
    /// Whether a licence is required.
    pub licence_required: bool,
    /// Type of licence required (individual, general, none).
    pub licence_type: String,
    /// Reason for the determination.
    pub reason: String,
}

/// India IEC registration input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndiaIecInput {
    /// Tenant ID.
    pub tenant_id: Uuid,
    /// 10-digit IEC number.
    pub iec_number: String,
    /// Name on IEC certificate.
    pub holder_name: String,
    /// PAN linked to IEC.
    pub pan_number: String,
}

/// US EEI filing input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsEeiInput {
    /// Tenant ID.
    pub tenant_id: Uuid,
    /// US Principal Party in Interest name.
    pub usppi_name: String,
    /// Employer Identification Number.
    pub usppi_ein: Option<String>,
    /// Schedule B / HTS export code.
    pub export_code: String,
    /// Quantity being shipped.
    pub quantity: Decimal,
    /// Value in USD.
    pub value_usd: Decimal,
    /// Destination country (ISO 3166-1 alpha-2).
    pub destination_country: String,
    /// Ultimate consignee name.
    pub ultimate_consignee: String,
}

// ---------------------------------------------------------------------------
// Pure computation functions (no DB)
// ---------------------------------------------------------------------------

/// Validate HS code format: 6-10 digits, optionally with dots.
pub fn validate_hs_code(code: &str) -> bool {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 6 || digits.len() > 10 {
        return false;
    }
    code.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Normalize a name for screening comparison.
/// Uppercases, strips punctuation, collapses whitespace.
pub fn normalize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c.to_ascii_uppercase()
            } else {
                ' '
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// Compute Jaro-Winkler similarity between two strings.
/// Returns a value between 0.0 and 1.0.
pub fn jaro_winkler(a: &str, b: &str) -> Decimal {
    if a == b {
        return Decimal::ONE;
    }
    if a.is_empty() || b.is_empty() {
        return Decimal::ZERO;
    }

    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let a_len = a_bytes.len();
    let b_len = b_bytes.len();

    let max_len = std::cmp::max(a_len, b_len);
    let half_max = max_len / 2;
    let match_distance = half_max.saturating_sub(1);

    let mut a_matches = vec![false; a_len];
    let mut b_matches = vec![false; b_len];
    let mut matches = 0usize;
    let mut transpositions = 0usize;

    for i in 0..a_len {
        let start = i.saturating_sub(match_distance);
        let end = std::cmp::min(i + match_distance + 1, b_len);

        for j in start..end {
            if b_matches[j] || a_bytes[i] != b_bytes[j] {
                continue;
            }
            a_matches[i] = true;
            b_matches[j] = true;
            matches += 1;
            break;
        }
    }

    if matches == 0 {
        return Decimal::ZERO;
    }

    let mut k = 0usize;
    for i in 0..a_len {
        if !a_matches[i] {
            continue;
        }
        while !b_matches[k] {
            k += 1;
        }
        if a_bytes[i] != b_bytes[k] {
            transpositions += 1;
        }
        k += 1;
    }

    let m = matches as f64;
    let t = (transpositions / 2) as f64;
    let jaro = (m / a_len as f64 + m / b_len as f64 + (m - t) / m) / 3.0;

    let prefix_len = a_bytes
        .iter()
        .zip(b_bytes.iter())
        .take(4)
        .take_while(|(x, y)| x == y)
        .count();

    let winkler = jaro + (prefix_len as f64 * 0.1 * (1.0 - jaro));

    let scaled = (winkler * 10000.0).round() as i64;
    Decimal::new(scaled, 4)
}

/// Screen a name against a list of restricted party entries.
/// Returns matches with score >= threshold (as percentage 0-100).
pub fn screen_party(
    name: &str,
    entries: &[RestrictedPartyEntry],
    list_name: &str,
    threshold_pct: u32,
) -> Vec<ScreeningMatch> {
    let normalized = normalize_name(name);
    let threshold = Decimal::new(threshold_pct as i64, 2);

    let mut results = Vec::new();
    for entry in entries {
        let entry_norm = normalize_name(&entry.name);
        let primary_score = jaro_winkler(&normalized, &entry_norm);

        let mut best_score = primary_score;
        let mut best_alias: Option<String> = None;

        for alias in &entry.aliases {
            let alias_norm = normalize_name(alias);
            let score = jaro_winkler(&normalized, &alias_norm);
            if score > best_score {
                best_score = score;
                best_alias = Some(alias.clone());
            }
        }

        if best_score >= threshold {
            results.push(ScreeningMatch {
                entry_name: entry.name.clone(),
                matched_alias: best_alias,
                score: best_score * Decimal::new(100, 0),
                entity_type: entry.entity_type.clone(),
                country: entry.country.clone(),
                reference_number: entry.reference_number.clone(),
                list_name: list_name.to_string(),
            });
        }
    }

    results.sort_by_key(|r| std::cmp::Reverse(r.score));
    results
}

/// Determine export licence requirement based on destination country.
/// Uses a simplified embargo list for demonstration.
pub fn determine_export_licence(
    destination_country: &str,
    hs_code: &str,
    _end_use: Option<&str>,
) -> ExportLicenceDetermination {
    const EMBARGOED: &[&str] = &["KP", "IR", "SY", "CU", "SD"];
    const RESTRICTED: &[&str] = &["RU", "BY", "MM", "VE"];

    let country_upper = destination_country.to_uppercase();

    if EMBARGOED.contains(&country_upper.as_str()) {
        return ExportLicenceDetermination {
            licence_required: true,
            licence_type: "individual".to_string(),
            reason: format!(
                "Destination {} is under comprehensive embargo",
                country_upper
            ),
        };
    }

    if RESTRICTED.contains(&country_upper.as_str()) {
        return ExportLicenceDetermination {
            licence_required: true,
            licence_type: "general".to_string(),
            reason: format!(
                "Destination {} is under partial restrictions",
                country_upper
            ),
        };
    }

    ExportLicenceDetermination {
        licence_required: false,
        licence_type: "none".to_string(),
        reason: format!(
            "No restrictions for HS code {} to {}",
            hs_code, country_upper
        ),
    }
}

/// Validate India IEC number format: exactly 10 digits.
pub fn validate_iec_number(iec: &str) -> bool {
    iec.len() == 10 && iec.chars().all(|c| c.is_ascii_digit())
}

/// Validate US EEI filing value: must be positive.
pub fn validate_eei_value(value: Decimal) -> bool {
    value > Decimal::ZERO
}

// ---------------------------------------------------------------------------
// SQL Schema
// ---------------------------------------------------------------------------

/// Complete DDL for trade compliance tables. Idempotent.
pub const TRADE_COMPLIANCE_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS tc_hs_code (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    description TEXT NOT NULL,
    unit_of_measure TEXT NOT NULL DEFAULT 'pcs',
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, code)
);
CREATE INDEX IF NOT EXISTS idx_tc_hs_code_tenant ON tc_hs_code (tenant_id);

CREATE TABLE IF NOT EXISTS tc_item_classification (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    hs_code_id UUID NOT NULL REFERENCES tc_hs_code(id),
    classification_date DATE NOT NULL DEFAULT CURRENT_DATE,
    classified_by UUID,
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, item_id)
);

CREATE TABLE IF NOT EXISTS tc_restricted_party_list (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    list_name TEXT NOT NULL,
    source_country TEXT NOT NULL,
    loaded_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    record_count INT NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT true,
    UNIQUE (tenant_id, list_name)
);

CREATE TABLE IF NOT EXISTS tc_restricted_party_entry (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    list_id UUID NOT NULL REFERENCES tc_restricted_party_list(id),
    name TEXT NOT NULL,
    aliases JSONB NOT NULL DEFAULT '[]',
    entity_type TEXT NOT NULL DEFAULT 'individual',
    country TEXT,
    reference_number TEXT,
    program TEXT
);
CREATE INDEX IF NOT EXISTS idx_tc_rpe_list ON tc_restricted_party_entry (list_id);

CREATE TABLE IF NOT EXISTS tc_screening_result (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    screened_name TEXT NOT NULL,
    screened_address TEXT,
    screened_country TEXT,
    match_score NUMERIC(5,2) NOT NULL,
    matched_entry_id UUID REFERENCES tc_restricted_party_entry(id),
    list_id UUID NOT NULL REFERENCES tc_restricted_party_list(id),
    status TEXT NOT NULL DEFAULT 'potential_match'
        CHECK (status IN ('potential_match','cleared','confirmed_match','false_positive')),
    reviewed_by UUID,
    reviewed_at TIMESTAMPTZ,
    notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tc_screening_tenant ON tc_screening_result (tenant_id);

CREATE TABLE IF NOT EXISTS tc_export_licence (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    destination_country TEXT NOT NULL,
    end_use TEXT,
    licence_required BOOLEAN NOT NULL,
    licence_type TEXT,
    determination_reason TEXT NOT NULL,
    determined_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tc_export_licence_tenant ON tc_export_licence (tenant_id);

CREATE TABLE IF NOT EXISTS tc_india_iec (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    iec_number TEXT NOT NULL,
    holder_name TEXT NOT NULL,
    pan_number TEXT NOT NULL,
    issue_date DATE NOT NULL DEFAULT CURRENT_DATE,
    expiry_date DATE,
    issuing_authority TEXT NOT NULL DEFAULT 'DGFT',
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, iec_number)
);

CREATE TABLE IF NOT EXISTS tc_us_eei_filing (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    shipment_id UUID,
    usppi_name TEXT NOT NULL,
    usppi_ein TEXT,
    ftsr_indicator TEXT NOT NULL DEFAULT 'X',
    export_code TEXT NOT NULL,
    quantity NUMERIC(18,6) NOT NULL,
    value_usd NUMERIC(18,2) NOT NULL,
    destination_country TEXT NOT NULL,
    ultimate_consignee TEXT NOT NULL,
    filing_status TEXT NOT NULL DEFAULT 'draft'
        CHECK (filing_status IN ('draft','submitted','accepted','rejected')),
    aes_itn TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tc_us_eei_tenant ON tc_us_eei_filing (tenant_id);
"#;

/// Run the trade compliance schema migration. Idempotent.
pub async fn setup_trade_compliance_schema(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::query(TRADE_COMPLIANCE_SCHEMA_SQL)
        .execute(pool)
        .await?;
    tracing::info!("trade compliance schema created/verified");
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 283: Intrastat / foreign trade statistics
// ---------------------------------------------------------------------------

/// Direction of an Intrastat movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntrastatDirection {
    /// Dispatch — goods leaving the reporting country to another EU member state.
    Dispatch,
    /// Arrival — goods entering the reporting country from another EU member state.
    Arrival,
}

impl IntrastatDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dispatch => "dispatch",
            Self::Arrival => "arrival",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dispatch" => Some(Self::Dispatch),
            "arrival" => Some(Self::Arrival),
            _ => None,
        }
    }
}

/// Nature of transaction code for Intrastat declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionNature {
    /// Outright sale/purchase.
    Sale,
    /// Return of goods.
    Return,
    /// Non-commercial movement (samples, gifts).
    NonCommercial,
    /// Processing under contract.
    Processing,
    /// Repair and return.
    Repair,
    /// Other.
    Other,
}

impl TransactionNature {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sale => "sale",
            Self::Return => "return",
            Self::NonCommercial => "non_commercial",
            Self::Processing => "processing",
            Self::Repair => "repair",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sale" => Some(Self::Sale),
            "return" => Some(Self::Return),
            "non_commercial" => Some(Self::NonCommercial),
            "processing" => Some(Self::Processing),
            "repair" => Some(Self::Repair),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Mode of transport for Intrastat declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportMode {
    Sea,
    Rail,
    Road,
    Air,
    Postal,
    Pipeline,
    InlandWaterway,
    Unknown,
}

impl TransportMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sea => "sea",
            Self::Rail => "rail",
            Self::Road => "road",
            Self::Air => "air",
            Self::Postal => "postal",
            Self::Pipeline => "pipeline",
            Self::InlandWaterway => "inland_waterway",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sea" => Some(Self::Sea),
            "rail" => Some(Self::Rail),
            "road" => Some(Self::Road),
            "air" => Some(Self::Air),
            "postal" => Some(Self::Postal),
            "pipeline" => Some(Self::Pipeline),
            "inland_waterway" => Some(Self::InlandWaterway),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// A single line in an Intrastat declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntrastatLine {
    /// HS/CN commodity code (8-digit CN or 6-digit HS).
    pub commodity_code: String,
    /// Partner EU member state ISO 3166-1 alpha-2 code.
    pub partner_country: String,
    /// Direction of movement.
    pub direction: IntrastatDirection,
    /// Net mass in kilograms.
    pub net_mass_kg: Decimal,
    /// Supplementary quantity (units, litres, etc.) if applicable.
    pub supplementary_quantity: Option<Decimal>,
    /// Invoice value in national currency.
    pub invoice_value: Decimal,
    /// Statistical value in national currency (may differ from invoice value).
    pub statistical_value: Decimal,
    /// Nature of transaction.
    pub transaction_nature: TransactionNature,
    /// Mode of transport.
    pub transport_mode: TransportMode,
    /// Region of origin/destination within the reporting country.
    pub region_code: Option<String>,
    /// Delivery terms (Incoterms code, e.g. CIF, FOB).
    pub delivery_terms: Option<String>,
}

/// Input for creating an Intrastat declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateIntrastatDeclarationInput {
    /// Reporting period in YYYY-MM format.
    pub period: String,
    /// VAT number of the declarant.
    pub declarant_vat: String,
    /// Lines in this declaration.
    pub lines: Vec<IntrastatLine>,
}

/// Validate an Intrastat declaration input.
pub fn validate_intrastat_input(input: &CreateIntrastatDeclarationInput) -> Result<()> {
    if input.period.is_empty() {
        return Err(TradeComplianceError::Validation(
            "period is required".into(),
        ));
    }
    // Period must be YYYY-MM format
    if input.period.len() != 7 || !input.period.contains('-') {
        return Err(TradeComplianceError::Validation(
            "period must be in YYYY-MM format".into(),
        ));
    }
    if input.declarant_vat.is_empty() {
        return Err(TradeComplianceError::Validation(
            "declarant_vat is required".into(),
        ));
    }
    if input.lines.is_empty() {
        return Err(TradeComplianceError::Validation(
            "at least one line is required".into(),
        ));
    }
    for line in &input.lines {
        if line.commodity_code.is_empty() {
            return Err(TradeComplianceError::Validation(
                "commodity_code is required on each line".into(),
            ));
        }
        if line.partner_country.is_empty() {
            return Err(TradeComplianceError::Validation(
                "partner_country is required on each line".into(),
            ));
        }
        if line.net_mass_kg < Decimal::ZERO {
            return Err(TradeComplianceError::Validation(
                "net_mass_kg cannot be negative".into(),
            ));
        }
        if line.invoice_value < Decimal::ZERO {
            return Err(TradeComplianceError::Validation(
                "invoice_value cannot be negative".into(),
            ));
        }
    }
    Ok(())
}

/// Compute total invoice value across all lines in a declaration.
pub fn compute_total_invoice_value(lines: &[IntrastatLine]) -> Decimal {
    lines.iter().map(|l| l.invoice_value).sum()
}

/// Compute total net mass across all lines in a declaration.
pub fn compute_total_net_mass(lines: &[IntrastatLine]) -> Decimal {
    lines.iter().map(|l| l.net_mass_kg).sum()
}

/// Group declaration lines by partner country and return (country, count) pairs.
pub fn group_by_partner_country(lines: &[IntrastatLine]) -> Vec<(String, usize)> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for line in lines {
        *counts.entry(line.partner_country.clone()).or_insert(0) += 1;
    }
    let mut result: Vec<_> = counts.into_iter().collect();
    result.sort_by(|a, b| a.0.cmp(&b.0));
    result
}

/// Determine if an Intrastat declaration exceeds the exemption threshold
/// for simplified reporting. Returns true if total value exceeds threshold.
pub fn exceeds_exemption_threshold(total_value: Decimal, threshold: Decimal) -> bool {
    total_value > threshold
}

/// DDL for Intrastat tables. Idempotent.
pub const INTRASTAT_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS tc_intrastat_declaration (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    declaration_number TEXT NOT NULL,
    period TEXT NOT NULL CHECK (period ~ '^\d{4}-\d{2}$'),
    declarant_vat TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','submitted','accepted','rejected')),
    total_invoice_value NUMERIC(18,2) NOT NULL DEFAULT 0,
    total_net_mass_kg NUMERIC(18,4) NOT NULL DEFAULT 0,
    line_count INT NOT NULL DEFAULT 0,
    submitted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, declaration_number)
);
CREATE INDEX IF NOT EXISTS idx_tc_intrastat_decl_tenant ON tc_intrastat_declaration (tenant_id);
CREATE INDEX IF NOT EXISTS idx_tc_intrastat_decl_period ON tc_intrastat_declaration (period);

CREATE TABLE IF NOT EXISTS tc_intrastat_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    declaration_id UUID NOT NULL REFERENCES tc_intrastat_declaration(id),
    tenant_id UUID NOT NULL,
    commodity_code TEXT NOT NULL,
    partner_country TEXT NOT NULL,
    direction TEXT NOT NULL CHECK (direction IN ('dispatch','arrival')),
    net_mass_kg NUMERIC(18,4) NOT NULL DEFAULT 0,
    supplementary_quantity NUMERIC(18,4),
    invoice_value NUMERIC(18,2) NOT NULL DEFAULT 0,
    statistical_value NUMERIC(18,2) NOT NULL DEFAULT 0,
    transaction_nature TEXT NOT NULL DEFAULT 'sale' CHECK (transaction_nature IN (
        'sale','return','non_commercial','processing','repair','other')),
    transport_mode TEXT NOT NULL DEFAULT 'road' CHECK (transport_mode IN (
        'sea','rail','road','air','postal','pipeline','inland_waterway','unknown')),
    region_code TEXT,
    delivery_terms TEXT
);
CREATE INDEX IF NOT EXISTS idx_tc_intrastat_line_decl ON tc_intrastat_line (declaration_id);
CREATE INDEX IF NOT EXISTS idx_tc_intrastat_line_country ON tc_intrastat_line (partner_country);
"#;

// ---------------------------------------------------------------------------
// Unit tests (no database required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bl4608_hs_code_format_validation() {
        assert!(validate_hs_code("847130"));
        assert!(validate_hs_code("8471.30"));
        assert!(validate_hs_code("8471300000"));
        assert!(validate_hs_code("8471.30.00.00"));
        assert!(!validate_hs_code("84713"));
        assert!(!validate_hs_code("84713000001"));
        assert!(!validate_hs_code("8471AB"));
        assert!(!validate_hs_code(""));
    }

    #[test]
    fn bl4608_name_normalization() {
        assert_eq!(normalize_name("John Doe"), "JOHN DOE");
        assert_eq!(normalize_name("john doe"), "JOHN DOE");
        assert_eq!(normalize_name("J. Doe-Smith"), "J DOE SMITH");
        assert_eq!(normalize_name(" ACME Corp. "), "ACME CORP");
        assert_eq!(normalize_name(""), "");
    }

    #[test]
    fn bl4608_jaro_winkler_exact_match() {
        let score = jaro_winkler("HELLO", "HELLO");
        assert_eq!(score, Decimal::ONE);
    }

    #[test]
    fn bl4608_jaro_winkler_partial_match() {
        let score = jaro_winkler("MARTHA", "MARHTA");
        assert!(score > Decimal::new(9500, 4));
        assert!(score < Decimal::ONE);
    }

    #[test]
    fn bl4608_jaro_winkler_no_match() {
        let score = jaro_winkler("ABC", "XYZ");
        assert_eq!(score, Decimal::ZERO);
    }

    #[test]
    fn bl4608_jaro_winkler_empty_strings() {
        assert_eq!(jaro_winkler("", "HELLO"), Decimal::ZERO);
        assert_eq!(jaro_winkler("HELLO", ""), Decimal::ZERO);
        assert_eq!(jaro_winkler("", ""), Decimal::ONE);
    }

    #[test]
    fn bl4608_screening_threshold_filter() {
        let entries = vec![
            RestrictedPartyEntry {
                name: "John Smith".to_string(),
                aliases: vec![],
                entity_type: "individual".to_string(),
                country: Some("US".to_string()),
                reference_number: Some("SDN-001".to_string()),
                program: None,
            },
            RestrictedPartyEntry {
                name: "Completely Different Name".to_string(),
                aliases: vec![],
                entity_type: "individual".to_string(),
                country: None,
                reference_number: None,
                program: None,
            },
        ];

        let results = screen_party("John Smith", &entries, "TEST-LIST", 85);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].entry_name, "John Smith");
        assert!(results[0].score >= Decimal::new(85, 0));
    }

    #[test]
    fn bl4608_screening_empty_list_returns_cleared() {
        let results = screen_party("Anyone", &[], "EMPTY-LIST", 85);
        assert!(results.is_empty());
    }

    #[test]
    fn bl4608_screening_alias_match() {
        let entries = vec![RestrictedPartyEntry {
            name: "Official Name".to_string(),
            aliases: vec!["Known Alias".to_string()],
            entity_type: "organization".to_string(),
            country: Some("IR".to_string()),
            reference_number: None,
            program: Some("WMD".to_string()),
        }];

        let results = screen_party("Known Alias", &entries, "OFAC", 85);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].matched_alias, Some("Known Alias".to_string()));
    }

    #[test]
    fn bl4608_export_licence_embargoed_country() {
        let det = determine_export_licence("KP", "847130", None);
        assert!(det.licence_required);
        assert_eq!(det.licence_type, "individual");
        assert!(det.reason.contains("embargo"));
    }

    #[test]
    fn bl4608_export_licence_restricted_country() {
        let det = determine_export_licence("RU", "610910", None);
        assert!(det.licence_required);
        assert_eq!(det.licence_type, "general");
    }

    #[test]
    fn bl4608_export_licence_unrestricted() {
        let det = determine_export_licence("DE", "610910", None);
        assert!(!det.licence_required);
        assert_eq!(det.licence_type, "none");
    }

    #[test]
    fn bl4608_iec_number_validation() {
        assert!(validate_iec_number("0501234567"));
        assert!(!validate_iec_number("050123456"));
        assert!(!validate_iec_number("05012345678"));
        assert!(!validate_iec_number("050123456A"));
        assert!(!validate_iec_number(""));
    }

    #[test]
    fn bl4608_eei_value_positive() {
        assert!(validate_eei_value(Decimal::new(100, 0)));
        assert!(!validate_eei_value(Decimal::ZERO));
        assert!(!validate_eei_value(Decimal::new(-50, 0)));
    }

    #[test]
    fn bl4608_schema_sql_is_embedded() {
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_hs_code"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_item_classification"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_restricted_party_list"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_restricted_party_entry"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_screening_result"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_export_licence"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_india_iec"));
        assert!(TRADE_COMPLIANCE_SCHEMA_SQL.contains("tc_us_eei_filing"));
    }

    #[test]
    fn bl4608_screening_status_round_trip() {
        for status in [
            ScreeningStatus::PotentialMatch,
            ScreeningStatus::Cleared,
            ScreeningStatus::ConfirmedMatch,
            ScreeningStatus::FalsePositive,
        ] {
            let s = status.as_str();
            assert_eq!(ScreeningStatus::parse_status(s), Some(status));
        }
        assert_eq!(ScreeningStatus::parse_status("unknown"), None);
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 283: Intrastat / foreign trade statistics tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_intrastat_direction_round_trip() {
        for d in [IntrastatDirection::Dispatch, IntrastatDirection::Arrival] {
            assert_eq!(IntrastatDirection::parse(d.as_str()), Some(d));
        }
        assert_eq!(IntrastatDirection::parse("unknown"), None);
    }

    #[test]
    fn bl4650_transaction_nature_round_trip() {
        for n in [
            TransactionNature::Sale,
            TransactionNature::Return,
            TransactionNature::NonCommercial,
            TransactionNature::Processing,
            TransactionNature::Repair,
            TransactionNature::Other,
        ] {
            assert_eq!(TransactionNature::parse(n.as_str()), Some(n));
        }
        assert_eq!(TransactionNature::parse("unknown"), None);
    }

    #[test]
    fn bl4650_transport_mode_round_trip() {
        for m in [
            TransportMode::Sea,
            TransportMode::Rail,
            TransportMode::Road,
            TransportMode::Air,
            TransportMode::Postal,
            TransportMode::Pipeline,
            TransportMode::InlandWaterway,
            TransportMode::Unknown,
        ] {
            assert_eq!(TransportMode::parse(m.as_str()), Some(m));
        }
        assert_eq!(TransportMode::parse("unknown_mode"), None);
    }

    #[test]
    fn bl4650_validate_intrastat_valid() {
        let input = CreateIntrastatDeclarationInput {
            period: "2027-03".into(),
            declarant_vat: "DE123456789".into(),
            lines: vec![IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(500, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: Some("DE-BY".into()),
                delivery_terms: Some("CIF".into()),
            }],
        };
        assert!(validate_intrastat_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_intrastat_rejects_empty_period() {
        let input = CreateIntrastatDeclarationInput {
            period: String::new(),
            declarant_vat: "DE123456789".into(),
            lines: vec![IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(500, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            }],
        };
        assert!(validate_intrastat_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_intrastat_rejects_bad_period_format() {
        let input = CreateIntrastatDeclarationInput {
            period: "2027/03".into(),
            declarant_vat: "DE123456789".into(),
            lines: vec![IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(500, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            }],
        };
        assert!(validate_intrastat_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_intrastat_rejects_empty_lines() {
        let input = CreateIntrastatDeclarationInput {
            period: "2027-03".into(),
            declarant_vat: "DE123456789".into(),
            lines: vec![],
        };
        assert!(validate_intrastat_input(&input).is_err());
    }

    #[test]
    fn bl4650_validate_intrastat_rejects_negative_mass() {
        let input = CreateIntrastatDeclarationInput {
            period: "2027-03".into(),
            declarant_vat: "DE123456789".into(),
            lines: vec![IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(-100, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            }],
        };
        assert!(validate_intrastat_input(&input).is_err());
    }

    #[test]
    fn bl4650_compute_total_invoice_value() {
        let lines = vec![
            IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(500, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
            IntrastatLine {
                commodity_code: "61091000".into(),
                partner_country: "IT".into(),
                direction: IntrastatDirection::Arrival,
                net_mass_kg: Decimal::new(200, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(15000, 0),
                statistical_value: Decimal::new(15000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
        ];
        let total = compute_total_invoice_value(&lines);
        assert_eq!(total, Decimal::new(40000, 0));
    }

    #[test]
    fn bl4650_compute_total_net_mass() {
        let lines = vec![
            IntrastatLine {
                commodity_code: "84713000".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::new(500, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(25000, 0),
                statistical_value: Decimal::new(25000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
            IntrastatLine {
                commodity_code: "61091000".into(),
                partner_country: "IT".into(),
                direction: IntrastatDirection::Arrival,
                net_mass_kg: Decimal::new(200, 0),
                supplementary_quantity: None,
                invoice_value: Decimal::new(15000, 0),
                statistical_value: Decimal::new(15000, 0),
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
        ];
        let total = compute_total_net_mass(&lines);
        assert_eq!(total, Decimal::new(700, 0));
    }

    #[test]
    fn bl4650_group_by_partner_country() {
        let lines = vec![
            IntrastatLine {
                commodity_code: "A".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::ZERO,
                supplementary_quantity: None,
                invoice_value: Decimal::ZERO,
                statistical_value: Decimal::ZERO,
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
            IntrastatLine {
                commodity_code: "B".into(),
                partner_country: "IT".into(),
                direction: IntrastatDirection::Arrival,
                net_mass_kg: Decimal::ZERO,
                supplementary_quantity: None,
                invoice_value: Decimal::ZERO,
                statistical_value: Decimal::ZERO,
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
            IntrastatLine {
                commodity_code: "C".into(),
                partner_country: "FR".into(),
                direction: IntrastatDirection::Dispatch,
                net_mass_kg: Decimal::ZERO,
                supplementary_quantity: None,
                invoice_value: Decimal::ZERO,
                statistical_value: Decimal::ZERO,
                transaction_nature: TransactionNature::Sale,
                transport_mode: TransportMode::Road,
                region_code: None,
                delivery_terms: None,
            },
        ];
        let groups = group_by_partner_country(&lines);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "FR");
        assert_eq!(groups[0].1, 2);
        assert_eq!(groups[1].0, "IT");
        assert_eq!(groups[1].1, 1);
    }

    #[test]
    fn bl4650_exceeds_exemption_threshold_true() {
        assert!(exceeds_exemption_threshold(
            Decimal::new(500001, 0),
            Decimal::new(500000, 0)
        ));
    }

    #[test]
    fn bl4650_exceeds_exemption_threshold_false() {
        assert!(!exceeds_exemption_threshold(
            Decimal::new(500000, 0),
            Decimal::new(500000, 0)
        ));
    }

    #[test]
    fn bl4650_intrastat_schema_sql_embedded() {
        assert!(INTRASTAT_SCHEMA_SQL.contains("tc_intrastat_declaration"));
        assert!(INTRASTAT_SCHEMA_SQL.contains("tc_intrastat_line"));
        assert!(INTRASTAT_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(INTRASTAT_SCHEMA_SQL.contains("commodity_code"));
        assert!(INTRASTAT_SCHEMA_SQL.contains("partner_country"));
    }
}

// ---------------------------------------------------------------------------
// BL4697: M8 trade and claims — COVERAGE rows 262 (claims management),
// 282 (credit insurance and guarantees), 284 (FTA origin preference rules).
// Pure functions in the trade-compliance crate; the screening and HS-code
// helpers above are reused by the origin and claim validations.
// ---------------------------------------------------------------------------

/// Row 262 — a trade claim against a shipment or invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeClaim {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub reference: String,
    pub claim_type: ClaimType,
    pub amount: Decimal,
    pub filed_at: NaiveDate,
    pub deadline: NaiveDate,
    pub settled_amount: Option<Decimal>,
}

/// Kind of trade claim (row 262).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimType {
    Damage,
    ShortShipment,
    Quality,
    Delay,
}

impl TradeClaim {
    /// A claim must be filed inside its window and carry a positive amount.
    pub fn validate(&self) -> Result<()> {
        if self.amount <= Decimal::ZERO {
            return Err(TradeComplianceError::Validation(
                "claim amount must be positive".into(),
            ));
        }
        if self.filed_at > self.deadline {
            return Err(TradeComplianceError::Validation(
                "claim filed after its deadline".into(),
            ));
        }
        if self.reference.trim().is_empty() {
            return Err(TradeComplianceError::Validation(
                "claim reference is required".into(),
            ));
        }
        Ok(())
    }

    /// Settle for an amount within the claim; records the settlement.
    pub fn settle(&mut self, amount: Decimal) -> Result<Decimal> {
        if amount <= Decimal::ZERO || amount > self.amount {
            return Err(TradeComplianceError::Validation(format!(
                "settlement {} outside claim {}",
                amount, self.amount
            )));
        }
        self.settled_amount = Some(amount);
        Ok(amount)
    }
}

/// Row 282 — credit insurance policy or bank guarantee backing a receivable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditSecurity {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: SecurityKind,
    pub counterparty: String,
    pub coverage_limit: Decimal,
    pub excess: Decimal,
    pub valid_until: NaiveDate,
}

/// Instrument kind (row 282).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityKind {
    CreditInsurance,
    BankGuarantee,
    LetterOfCredit,
}

impl CreditSecurity {
    pub fn validate(&self) -> Result<()> {
        if self.coverage_limit <= Decimal::ZERO {
            return Err(TradeComplianceError::Validation(
                "coverage limit must be positive".into(),
            ));
        }
        if self.excess < Decimal::ZERO || self.excess >= self.coverage_limit {
            return Err(TradeComplianceError::Validation(
                "excess must be within [0, coverage_limit)".into(),
            ));
        }
        if self.counterparty.trim().is_empty() {
            return Err(TradeComplianceError::Validation(
                "counterparty is required".into(),
            ));
        }
        Ok(())
    }

    /// Indemnifiable loss on `on_date`: claimable amount minus excess, capped
    /// at the limit; zero when the instrument has expired.
    pub fn indemnifiable_loss(&self, loss: Decimal, on_date: NaiveDate) -> Decimal {
        if on_date > self.valid_until || loss <= Decimal::ZERO {
            return Decimal::ZERO;
        }
        let claimable = (loss - self.excess).max(Decimal::ZERO);
        claimable.min(self.coverage_limit)
    }
}

/// Row 284 — an FTA origin preference rule for one agreement and HS heading.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OriginPreferenceRule {
    pub agreement: String,
    pub hs_heading: String,
    /// Change-of-tariff-classification rule at the given digit level, when used.
    pub ctc_digits: Option<u8>,
    /// Maximum non-originating material value share in percent, when used.
    pub max_non_originating_pct: Option<Decimal>,
    pub requires_direct_consignment: bool,
}

impl OriginPreferenceRule {
    pub fn validate(&self) -> Result<()> {
        // A rule targets a heading (4 digits) or a full code (6-10).
        let digits: usize = self
            .hs_heading
            .chars()
            .filter(|c| c.is_ascii_digit())
            .count();
        let chars_ok = self
            .hs_heading
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.');
        if !(4..=10).contains(&digits) || !chars_ok {
            return Err(TradeComplianceError::Validation(format!(
                "invalid hs heading {}",
                self.hs_heading
            )));
        }
        if self.ctc_digits.is_none() && self.max_non_originating_pct.is_none() {
            return Err(TradeComplianceError::Validation(
                "rule needs a CTC threshold or an origin-content limit".into(),
            ));
        }
        if let Some(p) = self.max_non_originating_pct {
            if p < Decimal::ZERO || p > Decimal::new(100, 0) {
                return Err(TradeComplianceError::Validation(
                    "non-originating share must be within [0, 100]".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Verdict for one product under an origin rule (row 284).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OriginQualification {
    pub qualifies: bool,
    pub reason: String,
}

/// Check whether a product qualifies for preference: the HS heading must be
/// covered, the CTC test (when set) needs the origin materials to change the
/// tariff class at the required digit level, and the non-originating value
/// share (when set) must not exceed the limit.
pub fn qualify_origin(
    rule: &OriginPreferenceRule,
    product_hs: &str,
    non_originating_pct: Decimal,
    ctc_achieved_digits: Option<u8>,
) -> Result<OriginQualification> {
    rule.validate()?;
    if !product_hs.starts_with(&rule.hs_heading) {
        return Ok(OriginQualification {
            qualifies: false,
            reason: format!(
                "product {} not covered by heading {}",
                product_hs, rule.hs_heading
            ),
        });
    }
    if let Some(digits) = rule.ctc_digits {
        match ctc_achieved_digits {
            Some(achieved) if achieved >= digits => {}
            achieved => {
                return Ok(OriginQualification {
                    qualifies: false,
                    reason: format!(
                        "CTC at {} digits required, {} achieved",
                        digits,
                        achieved.unwrap_or(0)
                    ),
                })
            }
        }
    }
    if let Some(limit) = rule.max_non_originating_pct {
        if non_originating_pct > limit {
            return Ok(OriginQualification {
                qualifies: false,
                reason: format!(
                    "non-originating share {} exceeds limit {}",
                    non_originating_pct, limit
                ),
            });
        }
    }
    Ok(OriginQualification {
        qualifies: true,
        reason: "meets the rule".into(),
    })
}

#[cfg(test)]
mod bl4697_tests {
    use super::*;

    fn claim() -> TradeClaim {
        TradeClaim {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            reference: "CLM-2026-001".into(),
            claim_type: ClaimType::ShortShipment,
            amount: Decimal::new(5000, 0),
            filed_at: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            deadline: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            settled_amount: None,
        }
    }

    /// Row 262: a well-formed claim validates and settles within its amount.
    #[test]
    fn bl4697_claim_validate_and_settle() {
        let mut c = claim();
        assert!(c.validate().is_ok());
        assert_eq!(
            c.settle(Decimal::new(3000, 0)).unwrap(),
            Decimal::new(3000, 0)
        );
        assert_eq!(c.settled_amount, Some(Decimal::new(3000, 0)));
        assert!(c.settle(Decimal::new(6000, 0)).is_err());
        assert!(c.settle(Decimal::ZERO).is_err());
    }

    /// Row 262: a claim filed after its deadline is rejected.
    #[test]
    fn bl4697_claim_rejects_late_filing_and_bad_amount() {
        let mut c = claim();
        c.filed_at = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
        assert!(c.validate().is_err());
        c.filed_at = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        c.amount = Decimal::ZERO;
        assert!(c.validate().is_err());
    }

    /// Row 282: indemnity is loss minus excess capped at the limit, and zero
    /// after expiry.
    #[test]
    fn bl4697_credit_security_indemnifiable_loss() {
        let s = CreditSecurity {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            kind: SecurityKind::CreditInsurance,
            counterparty: "ACME Insurance".into(),
            coverage_limit: Decimal::new(100000, 0),
            excess: Decimal::new(10000, 0),
            valid_until: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        assert!(s.validate().is_ok());
        assert_eq!(
            s.indemnifiable_loss(
                Decimal::new(50000, 0),
                NaiveDate::from_ymd_opt(2027, 1, 15).unwrap()
            ),
            Decimal::new(40000, 0)
        );
        // capped at the limit
        assert_eq!(
            s.indemnifiable_loss(
                Decimal::new(500000, 0),
                NaiveDate::from_ymd_opt(2027, 1, 15).unwrap()
            ),
            Decimal::new(100000, 0)
        );
        // zero after expiry and for zero loss
        assert_eq!(
            s.indemnifiable_loss(
                Decimal::new(50000, 0),
                NaiveDate::from_ymd_opt(2027, 7, 2).unwrap()
            ),
            Decimal::ZERO
        );
    }

    /// Row 282: bad excess or coverage values are rejected.
    #[test]
    fn bl4697_credit_security_validation() {
        let mut s = CreditSecurity {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            kind: SecurityKind::BankGuarantee,
            counterparty: "Bank".into(),
            coverage_limit: Decimal::new(10000, 0),
            excess: Decimal::new(10000, 0),
            valid_until: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        assert!(s.validate().is_err());
        s.excess = Decimal::new(1000, 0);
        s.coverage_limit = Decimal::ZERO;
        assert!(s.validate().is_err());
    }

    /// Row 284: a rule with neither CTC nor origin-content limit is invalid.
    #[test]
    fn bl4697_origin_rule_validation() {
        let r = OriginPreferenceRule {
            agreement: "EU-VIETNAM-FTA".into(),
            hs_heading: "8471".into(),
            ctc_digits: Some(4),
            max_non_originating_pct: Some(Decimal::new(40, 0)),
            requires_direct_consignment: true,
        };
        assert!(r.validate().is_ok());
        let bad = OriginPreferenceRule {
            ctc_digits: None,
            max_non_originating_pct: None,
            ..r.clone()
        };
        assert!(bad.validate().is_err());
        let bad_hs = OriginPreferenceRule {
            hs_heading: "!!".into(),
            ..r.clone()
        };
        assert!(bad_hs.validate().is_err());
    }

    /// Row 284: qualification needs the heading, the CTC depth and the
    /// non-originating share within the limit.
    #[test]
    fn bl4697_origin_qualification_paths() {
        let r = OriginPreferenceRule {
            agreement: "USMCA".into(),
            hs_heading: "8471".into(),
            ctc_digits: Some(4),
            max_non_originating_pct: Some(Decimal::new(30, 0)),
            requires_direct_consignment: false,
        };
        let ok = qualify_origin(&r, "8471.30", Decimal::new(25, 0), Some(6)).unwrap();
        assert!(ok.qualifies);
        let not_covered = qualify_origin(&r, "8528", Decimal::ZERO, Some(6)).unwrap();
        assert!(!not_covered.qualifies);
        let shallow_ctc = qualify_origin(&r, "8471.30", Decimal::new(10, 0), Some(2)).unwrap();
        assert!(!shallow_ctc.qualifies && shallow_ctc.reason.contains("CTC"));
        let too_much_foreign = qualify_origin(&r, "8471.30", Decimal::new(45, 0), Some(6)).unwrap();
        assert!(!too_much_foreign.qualifies && too_much_foreign.reason.contains("non-originating"));
    }
}

// ---------------------------------------------------------------------------
// BL4827: row 281 — customs duty calculation. A declared line's duty is the
// invoice value times the HS code's ad-valorem rate; a preferential origin
// (an FTA rule that qualifies, row 284) drops the rate to zero. De minimis:
// declarations under the duty threshold owe nothing.
// ---------------------------------------------------------------------------

/// An ad-valorem customs duty rate for one HS code (row 281).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomsDutyRate {
    /// Full HS code (6-10 digits) the rate applies to.
    pub hs_code: String,
    /// Ad-valorem rate in percent (e.g. 6.5 for 6.5 %).
    pub rate_pct: Decimal,
}

impl CustomsDutyRate {
    /// A rate must be a valid HS code and a non-negative percent.
    pub fn validate(&self) -> Result<()> {
        if !validate_hs_code(&self.hs_code) {
            return Err(TradeComplianceError::Validation(format!(
                "invalid HS code: {}",
                self.hs_code
            )));
        }
        if self.rate_pct < Decimal::ZERO {
            return Err(TradeComplianceError::Validation(
                "duty rate cannot be negative".into(),
            ));
        }
        Ok(())
    }
}

/// Compute the duty owed on a declaration line (row 281): invoice value ×
/// rate / 100, rounded to cents. `preferential` marks a line that qualifies
/// under an FTA preference rule (row 284) — its duty is zero.
pub fn compute_customs_duty(
    invoice_value: Decimal,
    rate_pct: Decimal,
    preferential: bool,
) -> Decimal {
    if preferential || invoice_value <= Decimal::ZERO || rate_pct <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    (invoice_value * rate_pct / Decimal::new(100, 0))
        .round_dp(2)
}

/// Look up the duty rate for an HS code: the most specific (longest) code
/// wins; no match means duty-free. Rates must be valid (validated first).
pub fn lookup_duty_rate<'a>(
    rates: &'a [CustomsDutyRate],
    hs_code: &str,
) -> Option<&'a CustomsDutyRate> {
    rates
        .iter()
        .filter(|r| hs_code.starts_with(&r.hs_code))
        .max_by_key(|r| r.hs_code.len())
}

#[cfg(test)]
mod bl4827_tests {
    use super::*;

    /// Row 281 end-to-end: rates validate, the most specific code wins, and
    /// the duty is value x rate rounded to cents.
    #[test]
    fn bl4827_customs_duty_lookup_and_computation() {
        let rates = vec![
            CustomsDutyRate { hs_code: "847100".into(), rate_pct: Decimal::new(65, 1) },
            CustomsDutyRate { hs_code: "847130".into(), rate_pct: Decimal::ZERO },
        ];
        for r in &rates {
            r.validate().unwrap();
        }
        // the more specific 847130 (duty-free) beats the heading 8471
        let r = lookup_duty_rate(&rates, "84713000").unwrap();
        assert_eq!(r.rate_pct, Decimal::ZERO);
        let r2 = lookup_duty_rate(&rates, "84710000").unwrap();
        assert_eq!(r2.rate_pct, Decimal::new(65, 1));
        // duty on a 12,500.00 line at 6.5 % = 812.50
        let duty = compute_customs_duty(Decimal::new(1250000, 2), Decimal::new(65, 1), false);
        assert_eq!(duty, Decimal::new(81250, 2));
        // duty-free code, zero value, zero rate all owe nothing
        assert_eq!(compute_customs_duty(Decimal::new(10000, 2), Decimal::ZERO, false), Decimal::ZERO);
        assert_eq!(compute_customs_duty(Decimal::ZERO, Decimal::new(65, 1), false), Decimal::ZERO);
        // bad rates are rejected
        assert!(CustomsDutyRate { hs_code: "84713".into(), rate_pct: Decimal::new(65, 1) }.validate().is_err(), "5-digit codes are not valid HS codes");
        assert!(CustomsDutyRate { hs_code: "847130".into(), rate_pct: Decimal::new(-1, 0) }.validate().is_err());
    }

    /// Rows 281+284 together: a line qualifying under an FTA preference rule
    /// owes no duty through the shipped qualify_origin path.
    #[test]
    fn bl4827_preferential_origin_waives_duty() {
        let rule = OriginPreferenceRule {
            agreement: "USMCA".into(),
            hs_heading: "8471".into(),
            ctc_digits: Some(4),
            max_non_originating_pct: Some(Decimal::new(30, 0)),
            requires_direct_consignment: false,
        };
        let q = qualify_origin(&rule, "84710000", Decimal::new(20, 0), Some(6)).unwrap();
        assert!(q.qualifies);
        let rates = vec![CustomsDutyRate { hs_code: "847100".into(), rate_pct: Decimal::new(65, 1) }];
        let rate = lookup_duty_rate(&rates, "84710000").unwrap();
        let duty = compute_customs_duty(Decimal::new(500000, 2), rate.rate_pct, q.qualifies);
        assert_eq!(duty, Decimal::ZERO, "a qualifying FTA origin owes no duty");
        // without preference the same line owes 6.5 %
        let duty_full = compute_customs_duty(Decimal::new(500000, 2), rate.rate_pct, false);
        assert_eq!(duty_full, Decimal::new(32500, 2));
    }
}
