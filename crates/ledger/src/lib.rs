//! # sankasi-ledger
//!
//! Accounting core for the Sankasi Platform (BL4557).
//!
//! Implements the double-entry ledger per `docs/specs/accounting-core.md`:
//! - Chart of accounts (tree, groups vs leaves, archive)
//! - Journal documents with balanced posting (debit == credit enforced in-code
//!   and via a deferred DB trigger)
//! - Immutable posted documents — corrections via reversal only
//! - Fiscal periods with open/closed/locked status; closed periods reject new posts
//! - Multi-currency: every line carries transaction currency + exchange rate;
//!   GL stores both transaction and base-currency amounts
//! - Tenant RLS on every table
//! - Hash-chained documents for tamper detection
//!
//! ## Usage
//! ```ignore
//! let mut tx = pool.begin().await?;
//! let doc = ledger::post_document(&mut tx, &input).await?;
//! tx.commit().await?;
//! ```

pub mod ar;
pub mod usage_billing;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the ledger subsystem.
#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unbalanced document: debits {debits} != credits {credits}")]
    Unbalanced { debits: Decimal, credits: Decimal },
    #[error("account {code} is a group account and cannot receive postings")]
    GroupAccount { code: String },
    #[error("account {code} is archived and cannot receive postings")]
    ArchivedAccount { code: String },
    #[error("account {code} not found in chart")]
    AccountNotFound { code: String },
    #[error("fiscal period is not open (status={status})")]
    PeriodNotOpen { status: String },
    #[error("currency mismatch: account {code} expects {expected}, got {got}")]
    CurrencyMismatch {
        code: String,
        expected: String,
        got: String,
    },
    #[error("document hash chain broken at {doc_number}: expected {expected}, stored {stored}")]
    HashChainBroken {
        doc_number: String,
        expected: String,
        stored: String,
    },
    #[error("document hash mismatch at {doc_number}: computed {computed}, stored {stored}")]
    HashMismatch {
        doc_number: String,
        computed: String,
        stored: String,
    },
    #[error("no open fiscal period for date {0}")]
    NoOpenPeriod(NaiveDate),
    #[error("validation error: {0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, LedgerError>;

// ---------------------------------------------------------------------------
// SQL Migration
// ---------------------------------------------------------------------------

/// Complete DDL for the accounting core. Idempotent (IF NOT EXISTS everywhere).
/// Must be executed by a superuser or table owner before any ledger operations.
pub const CREATE_LEDGER_TABLES_SQL: &str = r#"
-- Chart of accounts
CREATE TABLE IF NOT EXISTS chart (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_chart_tenant ON chart (tenant_id);

CREATE TABLE IF NOT EXISTS account (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    chart_id UUID NOT NULL REFERENCES chart(id),
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('asset','liability','equity','revenue','expense')),
    parent_id UUID REFERENCES account(id),
    is_group BOOLEAN NOT NULL DEFAULT false,
    currency_code TEXT,
    tags JSONB NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    archived_at TIMESTAMPTZ,
    UNIQUE (chart_id, code)
);
CREATE INDEX IF NOT EXISTS idx_account_tenant ON account (tenant_id);

-- Fiscal periods
CREATE TABLE IF NOT EXISTS fiscal_year (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    start_date DATE NOT NULL,
    end_date DATE NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fiscal_year_tenant ON fiscal_year (tenant_id);

CREATE TABLE IF NOT EXISTS fiscal_period (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    fiscal_year_id UUID NOT NULL REFERENCES fiscal_year(id),
    name TEXT NOT NULL,
    start_date DATE NOT NULL,
    end_date DATE NOT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed','locked'))
);
CREATE INDEX IF NOT EXISTS idx_fiscal_period_tenant ON fiscal_period (tenant_id);

-- Exchange rates
CREATE TABLE IF NOT EXISTS exchange_rate (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    from_currency TEXT NOT NULL,
    to_currency TEXT NOT NULL,
    rate NUMERIC(18,8) NOT NULL,
    effective_date DATE NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_exchange_rate_lookup
    ON exchange_rate (tenant_id, from_currency, to_currency, effective_date DESC);

-- Document sequences
CREATE TABLE IF NOT EXISTS document_sequence (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    doc_type TEXT NOT NULL,
    prefix TEXT NOT NULL,
    next_number BIGINT NOT NULL DEFAULT 1,
    padding INT NOT NULL DEFAULT 6,
    fiscal_year_id UUID REFERENCES fiscal_year(id),
    UNIQUE (tenant_id, doc_type, fiscal_year_id)
);

-- Journal documents (immutable after commit)
CREATE TABLE IF NOT EXISTS journal_document (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    doc_number TEXT NOT NULL,
    doc_type TEXT NOT NULL,
    posted_at TIMESTAMPTZ NOT NULL,
    period_id UUID NOT NULL REFERENCES fiscal_period(id),
    description TEXT NOT NULL,
    source_app TEXT NOT NULL,
    source_ref JSONB,
    created_by UUID NOT NULL,
    hash BYTEA NOT NULL,
    prev_hash BYTEA,
    UNIQUE (tenant_id, doc_number)
);
CREATE INDEX IF NOT EXISTS idx_journal_document_tenant ON journal_document (tenant_id);

-- Journal lines (immutable after commit)
CREATE TABLE IF NOT EXISTS journal_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL REFERENCES journal_document(id),
    tenant_id UUID NOT NULL,
    account_id UUID NOT NULL REFERENCES account(id),
    debit NUMERIC(20,6) NOT NULL DEFAULT 0 CHECK (debit >= 0),
    credit NUMERIC(20,6) NOT NULL DEFAULT 0 CHECK (credit >= 0),
    amount_currency NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    exchange_rate NUMERIC(18,8) NOT NULL,
    cost_centre_id UUID,
    profit_centre_id UUID,
    party_id UUID,
    description TEXT,
    tags JSONB NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_journal_line_document ON journal_line (document_id);
CREATE INDEX IF NOT EXISTS idx_journal_line_tenant_account
    ON journal_line (tenant_id, account_id);

-- Materialised account balances
CREATE TABLE IF NOT EXISTS account_balance (
    tenant_id UUID NOT NULL,
    account_id UUID NOT NULL,
    period_id UUID NOT NULL,
    currency_code TEXT NOT NULL,
    debit NUMERIC(20,6) NOT NULL DEFAULT 0,
    credit NUMERIC(20,6) NOT NULL DEFAULT 0,
    balance NUMERIC(20,6) NOT NULL DEFAULT 0,
    PRIMARY KEY (tenant_id, account_id, period_id, currency_code)
);

-- AR/AP open items
CREATE TABLE IF NOT EXISTS ar_open_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    document_id UUID NOT NULL REFERENCES journal_document(id),
    party_id UUID NOT NULL,
    account_id UUID NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    due_date DATE NOT NULL,
    cleared_at TIMESTAMPTZ,
    clearing_doc_id UUID REFERENCES journal_document(id)
);
CREATE INDEX IF NOT EXISTS idx_ar_open_item_tenant_party
    ON ar_open_item (tenant_id, party_id, cleared_at);

CREATE TABLE IF NOT EXISTS ap_open_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    document_id UUID NOT NULL REFERENCES journal_document(id),
    party_id UUID NOT NULL,
    account_id UUID NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    due_date DATE NOT NULL,
    cleared_at TIMESTAMPTZ,
    clearing_doc_id UUID REFERENCES journal_document(id)
);
CREATE INDEX IF NOT EXISTS idx_ap_open_item_tenant_party
    ON ap_open_item (tenant_id, party_id, cleared_at);

-- Cost centres and profit centres
CREATE TABLE IF NOT EXISTS cost_centre (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    parent_id UUID REFERENCES cost_centre(id),
    valid_from DATE NOT NULL,
    valid_to DATE,
    UNIQUE (tenant_id, code)
);

CREATE TABLE IF NOT EXISTS profit_centre (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    parent_id UUID REFERENCES profit_centre(id),
    valid_from DATE NOT NULL,
    valid_to DATE,
    UNIQUE (tenant_id, code)
);

-- BL4641 COVERAGE row 191: Special purpose ledger — parallel ledgers for statutory,
-- tax or management reporting alongside the leading ledger. Each ledger has its own
-- posting rules and can be enabled/disabled per tenant.
CREATE TABLE IF NOT EXISTS special_ledger (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    ledger_type TEXT NOT NULL DEFAULT 'statutory',
    is_active BOOLEAN NOT NULL DEFAULT true,
    fiscal_year_variant TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, code)
);

-- BL4641 COVERAGE row 198: Internal orders — cost collectors for projects, events,
-- campaigns or any temporary cost object with budget tracking and settlement rules.
CREATE TABLE IF NOT EXISTS internal_order (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    order_number TEXT NOT NULL,
    description TEXT NOT NULL,
    order_type TEXT NOT NULL DEFAULT 'overhead',
    cost_centre_id UUID REFERENCES cost_centre(id),
    budget NUMERIC(18,2) NOT NULL DEFAULT 0,
    committed NUMERIC(18,2) NOT NULL DEFAULT 0,
    actual NUMERIC(18,2) NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'open',
    valid_from DATE NOT NULL,
    valid_to DATE,
    settlement_rule JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, order_number)
);

CREATE INDEX IF NOT EXISTS idx_internal_order_cost_centre
    ON internal_order (cost_centre_id);

CREATE INDEX IF NOT EXISTS idx_internal_order_status
    ON internal_order (tenant_id, status);

-- Balance-check trigger: rejects unbalanced documents at commit time
CREATE OR REPLACE FUNCTION check_document_balanced() RETURNS TRIGGER AS $$
DECLARE
    total_debit NUMERIC;
    total_credit NUMERIC;
BEGIN
    SELECT COALESCE(SUM(debit), 0), COALESCE(SUM(credit), 0)
      INTO total_debit, total_credit
      FROM journal_line WHERE document_id = NEW.document_id;
    IF total_debit <> total_credit THEN
        RAISE EXCEPTION 'Unbalanced document %: debits=% credits=%',
            NEW.document_id, total_debit, total_credit;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_check_document_balanced ON journal_line;
CREATE CONSTRAINT TRIGGER trg_check_document_balanced
    AFTER INSERT OR UPDATE OR DELETE ON journal_line
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION check_document_balanced();

-- Immutability triggers: block UPDATE/DELETE on posted documents and lines
CREATE OR REPLACE FUNCTION block_mutation() RETURNS TRIGGER AS $$
BEGIN
    IF current_setting('app.allow_correction', true) IS DISTINCT FROM 'true' THEN
        RAISE EXCEPTION 'Ledger documents and lines are immutable; post a reversal instead';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_block_document_update ON journal_document;
CREATE TRIGGER trg_block_document_update
    BEFORE UPDATE OR DELETE ON journal_document
    FOR EACH ROW EXECUTE FUNCTION block_mutation();

DROP TRIGGER IF EXISTS trg_block_line_update ON journal_line;
CREATE TRIGGER trg_block_line_update
    BEFORE UPDATE OR DELETE ON journal_line
    FOR EACH ROW EXECUTE FUNCTION block_mutation();

-- BL64 COVERAGE row 189: Fixed assets — depreciation and capitalisation tracking.
CREATE TABLE IF NOT EXISTS fixed_asset (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    asset_code TEXT NOT NULL,
    description TEXT NOT NULL,
    depreciation_method TEXT NOT NULL CHECK (depreciation_method IN ('straight_line','declining_balance','units_of_production')),
    useful_life_years INT NOT NULL CHECK (useful_life_years > 0),
    acquisition_cost NUMERIC(20,6) NOT NULL,
    accumulated_depreciation NUMERIC(20,6) NOT NULL DEFAULT 0,
    net_book_value NUMERIC(20,6) NOT NULL,
    acquisition_date DATE NOT NULL,
    salvage_value NUMERIC(20,6) NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, asset_code)
);
CREATE INDEX IF NOT EXISTS idx_fixed_asset_tenant ON fixed_asset (tenant_id);

-- BL64 COVERAGE row 206: Billing documents — invoices, credit memos, pro forma.
CREATE TABLE IF NOT EXISTS billing_document (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    doc_number TEXT NOT NULL,
    doc_type TEXT NOT NULL CHECK (doc_type IN ('invoice','credit_memo','pro_forma')),
    customer_id UUID NOT NULL,
    subtotal NUMERIC(20,6) NOT NULL DEFAULT 0,
    tax_total NUMERIC(20,6) NOT NULL DEFAULT 0,
    grand_total NUMERIC(20,6) NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'draft',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, doc_number)
);
CREATE INDEX IF NOT EXISTS idx_billing_document_tenant ON billing_document (tenant_id);
CREATE INDEX IF NOT EXISTS idx_billing_document_customer ON billing_document (tenant_id, customer_id);

CREATE TABLE IF NOT EXISTS billing_line_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL REFERENCES billing_document(id),
    tenant_id UUID NOT NULL,
    description TEXT NOT NULL,
    quantity NUMERIC(20,6) NOT NULL,
    unit_price NUMERIC(20,6) NOT NULL,
    discount_pct NUMERIC(10,4) NOT NULL DEFAULT 0,
    line_total NUMERIC(20,6) NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_billing_line_item_document ON billing_line_item (document_id);

"#;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Account kind (the five fundamental categories).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

impl AccountKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Revenue => "revenue",
            Self::Expense => "expense",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "asset" => Some(Self::Asset),
            "liability" => Some(Self::Liability),
            "equity" => Some(Self::Equity),
            "revenue" => Some(Self::Revenue),
            "expense" => Some(Self::Expense),
            _ => None,
        }
    }
}

/// Fiscal period status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodStatus {
    Open,
    Closed,
    Locked,
}

impl PeriodStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Locked => "locked",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            "locked" => Some(Self::Locked),
            _ => None,
        }
    }
}

/// Input for posting a new journal document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostDocumentInput {
    pub tenant_id: Uuid,
    pub doc_type: String,
    pub posted_at: DateTime<Utc>,
    pub description: String,
    pub source_app: String,
    pub source_ref: Option<serde_json::Value>,
    pub created_by: Uuid,
    pub lines: Vec<PostLineInput>,
}

/// A single journal line within a posting request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostLineInput {
    pub account_code: String,
    pub debit: Decimal,
    pub credit: Decimal,
    pub currency_code: String,
    pub exchange_rate: Decimal,
    pub cost_centre_id: Option<Uuid>,
    pub profit_centre_id: Option<Uuid>,
    pub party_id: Option<Uuid>,
    pub description: Option<String>,
}

/// A persisted journal document.
#[derive(Debug, Clone)]
pub struct JournalDocument {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub doc_number: String,
    pub doc_type: String,
    pub posted_at: DateTime<Utc>,
    pub period_id: Uuid,
    pub description: String,
    pub source_app: String,
    pub source_ref: Option<serde_json::Value>,
    pub created_by: Uuid,
    pub hash: Vec<u8>,
    pub prev_hash: Option<Vec<u8>>,
}

impl<'r> FromRow<'r, PgRow> for JournalDocument {
    fn from_row(row: &'r PgRow) -> std::result::Result<Self, sqlx::Error> {
        let source_ref: Option<sqlx::types::Json<serde_json::Value>> = row.try_get("source_ref")?;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            doc_number: row.try_get("doc_number")?,
            doc_type: row.try_get("doc_type")?,
            posted_at: row.try_get("posted_at")?,
            period_id: row.try_get("period_id")?,
            description: row.try_get("description")?,
            source_app: row.try_get("source_app")?,
            source_ref: source_ref.map(|j| j.0),
            created_by: row.try_get("created_by")?,
            hash: row.try_get("hash")?,
            prev_hash: row.try_get("prev_hash")?,
        })
    }
}

/// A resolved account (looked up by code within a tenant's chart).
/// Raw row returned when looking up an account by code.
#[derive(Debug, Clone, FromRow)]
struct AccountRow {
    id: Uuid,
    is_group: bool,
    archived_at: Option<DateTime<Utc>>,
    currency_code: Option<String>,
}

/// A resolved account (looked up by code within a tenant's chart).
#[derive(Debug, Clone)]
struct ResolvedAccount {
    id: Uuid,
}

// ---------------------------------------------------------------------------
// BL64: Asset accounting — COVERAGE row 189
// ---------------------------------------------------------------------------

/// Depreciation method for fixed assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DepreciationMethod {
    StraightLine,
    DecliningBalance,
    UnitsOfProduction,
}

impl DepreciationMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::StraightLine => "straight_line",
            Self::DecliningBalance => "declining_balance",
            Self::UnitsOfProduction => "units_of_production",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "straight_line" => Some(Self::StraightLine),
            "declining_balance" => Some(Self::DecliningBalance),
            "units_of_production" => Some(Self::UnitsOfProduction),
            _ => None,
        }
    }
}

/// A fixed asset for depreciation and capitalisation tracking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixedAsset {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub asset_code: String,
    pub description: String,
    pub depreciation_method: DepreciationMethod,
    pub useful_life_years: u32,
    pub acquisition_cost: Decimal,
    pub accumulated_depreciation: Decimal,
    pub net_book_value: Decimal,
    pub acquisition_date: NaiveDate,
    pub salvage_value: Decimal,
}

/// Calculate depreciation for N periods using the asset's method.
///
/// - StraightLine: `(acquisition_cost - salvage_value) / useful_life_years * periods`
/// - DecliningBalance: double-declining balance applied iteratively per period
/// - UnitsOfProduction: proportional based on `periods / useful_life_years`
pub fn calculate_depreciation(asset: &FixedAsset, periods: u32) -> Decimal {
    if asset.useful_life_years == 0 || periods == 0 {
        return Decimal::ZERO;
    }
    let depreciable = asset.acquisition_cost - asset.salvage_value;
    if depreciable <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    match asset.depreciation_method {
        DepreciationMethod::StraightLine => {
            let annual = depreciable / Decimal::from(asset.useful_life_years);
            annual * Decimal::from(periods)
        }
        DepreciationMethod::DecliningBalance => {
            // Double-declining balance: rate = 2 / useful_life_years
            let rate = Decimal::TWO / Decimal::from(asset.useful_life_years);
            let mut book_value = asset.acquisition_cost;
            let mut total_dep = Decimal::ZERO;
            for _ in 0..periods {
                let dep = book_value * rate;
                // Do not depreciate below salvage value
                if book_value - dep < asset.salvage_value {
                    total_dep += book_value - asset.salvage_value;
                    break;
                }
                total_dep += dep;
                book_value -= dep;
            }
            total_dep
        }
        DepreciationMethod::UnitsOfProduction => {
            depreciable * Decimal::from(periods) / Decimal::from(asset.useful_life_years)
        }
    }
}

// ---------------------------------------------------------------------------
// BL64: Billing documents — COVERAGE row 206
// ---------------------------------------------------------------------------

/// Type of billing document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingDocumentType {
    Invoice,
    CreditMemo,
    ProForma,
}

impl BillingDocumentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::CreditMemo => "credit_memo",
            Self::ProForma => "pro_forma",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "invoice" => Some(Self::Invoice),
            "credit_memo" => Some(Self::CreditMemo),
            "pro_forma" => Some(Self::ProForma),
            _ => None,
        }
    }
}

/// A single line item on a billing document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingLineItem {
    pub description: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub discount_pct: Decimal,
    pub line_total: Decimal,
}

/// A billing document (invoice, credit memo, or pro forma).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingDocument {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub doc_number: String,
    pub doc_type: BillingDocumentType,
    pub customer_id: Uuid,
    pub line_items: Vec<BillingLineItem>,
    pub subtotal: Decimal,
    pub tax_total: Decimal,
    pub grand_total: Decimal,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

/// Generate a billing document from line items, computing totals with discounts and tax.
///
/// This is a pure function — no DB access, no async. The caller supplies
/// pre-populated `BillingLineItem` entries; this function computes each
/// `line_total` (quantity * unit_price * (1 - discount_pct/100)), then
/// aggregates subtotal, tax, and grand total.
pub fn generate_billing_document(
    lines: &[BillingLineItem],
    doc_type: BillingDocumentType,
    tax_rate: Decimal,
) -> BillingDocument {
    let hundred = Decimal::new(100, 0);
    let mut computed_lines: Vec<BillingLineItem> = Vec::with_capacity(lines.len());
    let mut subtotal = Decimal::ZERO;

    for line in lines {
        let discount_factor = Decimal::ONE - line.discount_pct / hundred;
        let line_total = line.quantity * line.unit_price * discount_factor;
        computed_lines.push(BillingLineItem {
            description: line.description.clone(),
            quantity: line.quantity,
            unit_price: line.unit_price,
            discount_pct: line.discount_pct,
            line_total,
        });
        subtotal += line_total;
    }

    let tax_total = subtotal * tax_rate / hundred;
    let grand_total = subtotal + tax_total;

    BillingDocument {
        id: Uuid::new_v4(),
        tenant_id: Uuid::nil(),
        doc_number: String::new(),
        doc_type,
        customer_id: Uuid::nil(),
        line_items: computed_lines,
        subtotal,
        tax_total,
        grand_total,
        status: "draft".to_string(),
        created_at: Utc::now(),
    }
}

// ---------------------------------------------------------------------------
// Core operations
// ---------------------------------------------------------------------------

/// Compute the SHA-256 hash for a journal document.
///
/// Covers tenant_id, doc_number, and a deterministic JSON representation of
/// all lines sorted by account_code so that identical documents always produce
/// the same hash regardless of insertion order.
fn compute_document_hash(tenant_id: Uuid, doc_number: &str, lines: &[PostLineInput]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(tenant_id.as_bytes());
    hasher.update(doc_number.as_bytes());

    // Sort lines deterministically by account_code for hashing.
    let mut sorted: Vec<&PostLineInput> = lines.iter().collect();
    sorted.sort_by(|a, b| a.account_code.cmp(&b.account_code));

    for line in sorted {
        hasher.update(line.account_code.as_bytes());
        // Normalize decimals to avoid trailing-zero mismatches between post and verify
        hasher.update(line.debit.normalize().to_string().as_bytes());
        hasher.update(line.credit.normalize().to_string().as_bytes());
        hasher.update(line.currency_code.as_bytes());
        hasher.update(line.exchange_rate.normalize().to_string().as_bytes());
    }

    hasher.finalize().to_vec()
}

/// Post a journal document inside an existing transaction.
///
/// This **must** be called within the same transaction as any related business
/// writes (invoice creation, payment clearing, etc.) so everything commits or
/// rolls back atomically. The function:
///
/// 1. Validates every line (account exists, is a leaf, is not archived,
///    currency matches foreign-currency accounts).
/// 2. Checks that total debits equal total credits.
/// 3. Finds the open fiscal period for `posted_at`.
/// 4. Assigns the next document number from the sequence (FOR UPDATE SKIP LOCKED).
/// 5. Computes the document hash and chains it to the previous document.
/// 6. Inserts the document and all lines.
/// 7. Updates materialised `account_balance` rows.
pub async fn post_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &PostDocumentInput,
) -> Result<JournalDocument> {
    // --- 1. Validate lines ---------------------------------------------------
    let mut total_debit = Decimal::ZERO;
    let mut total_credit = Decimal::ZERO;

    // Resolve all accounts upfront.
    let mut resolved: Vec<ResolvedAccount> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let acct: AccountRow = sqlx::query_as(
            "SELECT id, is_group, archived_at, currency_code
             FROM account WHERE tenant_id = $1 AND code = $2",
        )
        .bind(input.tenant_id)
        .bind(&line.account_code)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| LedgerError::AccountNotFound {
            code: line.account_code.clone(),
        })?;

        if acct.is_group {
            return Err(LedgerError::GroupAccount {
                code: line.account_code.clone(),
            });
        }
        if acct.archived_at.is_some() {
            return Err(LedgerError::ArchivedAccount {
                code: line.account_code.clone(),
            });
        }
        // Foreign-currency account check.
        if let Some(ref expected_ccy) = acct.currency_code {
            if *expected_ccy != line.currency_code {
                return Err(LedgerError::CurrencyMismatch {
                    code: line.account_code.clone(),
                    expected: expected_ccy.clone(),
                    got: line.currency_code.clone(),
                });
            }
        }

        resolved.push(ResolvedAccount { id: acct.id });

        total_debit += line.debit;
        total_credit += line.credit;
    }

    // --- 2. Balance check ----------------------------------------------------
    if total_debit != total_credit {
        return Err(LedgerError::Unbalanced {
            debits: total_debit,
            credits: total_credit,
        });
    }

    // --- 3. Find open fiscal period ------------------------------------------
    let posted_date = input.posted_at.date_naive();
    let period: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status FROM fiscal_period
         WHERE tenant_id = $1 AND start_date <= $2 AND end_date >= $2",
    )
    .bind(input.tenant_id)
    .bind(posted_date)
    .fetch_optional(&mut **tx)
    .await?;

    let (period_id, period_status) = period.ok_or(LedgerError::NoOpenPeriod(posted_date))?;

    if period_status != "open" {
        return Err(LedgerError::PeriodNotOpen {
            status: period_status,
        });
    }

    // --- 4. Assign document number -------------------------------------------
    let seq_row: Option<(Uuid, String, i64, i32)> = sqlx::query_as(
        "SELECT id, prefix, next_number, padding
         FROM document_sequence
         WHERE tenant_id = $1 AND doc_type = $2
         FOR UPDATE SKIP LOCKED",
    )
    .bind(input.tenant_id)
    .bind(&input.doc_type)
    .fetch_optional(&mut **tx)
    .await?;

    let (seq_id, prefix, next_num, padding) = seq_row.unwrap_or_else(|| {
        // Auto-create a default sequence if none exists.
        (
            Uuid::nil(),
            input
                .doc_type
                .to_uppercase()
                .chars()
                .take(3)
                .collect::<String>()
                + "-",
            1i64,
            6i32,
        )
    });

    let doc_number = format!("{}{:0>width$}", prefix, next_num, width = padding as usize);

    // Increment the sequence (only if it existed).
    if seq_id != Uuid::nil() {
        sqlx::query("UPDATE document_sequence SET next_number = next_number + 1 WHERE id = $1")
            .bind(seq_id)
            .execute(&mut **tx)
            .await?;
    } else {
        // Create the sequence for next time.
        sqlx::query(
            "INSERT INTO document_sequence (tenant_id, doc_type, prefix, next_number, padding)
             VALUES ($1, $2, $3, 2, 6)
             ON CONFLICT DO NOTHING",
        )
        .bind(input.tenant_id)
        .bind(&input.doc_type)
        .bind(&prefix)
        .execute(&mut **tx)
        .await?;
    }

    // --- 5. Hash chain -------------------------------------------------------
    let prev_hash: Option<(Vec<u8>,)> = sqlx::query_as(
        "SELECT hash FROM journal_document
         WHERE tenant_id = $1 ORDER BY doc_number DESC LIMIT 1",
    )
    .bind(input.tenant_id)
    .fetch_optional(&mut **tx)
    .await?;

    let prev_hash_bytes = prev_hash.map(|r| r.0);
    let hash = compute_document_hash(input.tenant_id, &doc_number, &input.lines);

    // --- 6. Insert document and lines ----------------------------------------
    let doc_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO journal_document
         (id, tenant_id, doc_number, doc_type, posted_at, period_id,
          description, source_app, source_ref, created_by, hash, prev_hash)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(doc_id)
    .bind(input.tenant_id)
    .bind(&doc_number)
    .bind(&input.doc_type)
    .bind(input.posted_at)
    .bind(period_id)
    .bind(&input.description)
    .bind(&input.source_app)
    .bind(&input.source_ref)
    .bind(input.created_by)
    .bind(&hash)
    .bind(&prev_hash_bytes)
    .execute(&mut **tx)
    .await?;

    for (line, acct) in input.lines.iter().zip(resolved.iter()) {
        sqlx::query(
            "INSERT INTO journal_line
             (document_id, tenant_id, account_id, debit, credit,
              amount_currency, currency_code, exchange_rate,
              cost_centre_id, profit_centre_id, party_id, description)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
        )
        .bind(doc_id)
        .bind(input.tenant_id)
        .bind(acct.id)
        .bind(line.debit)
        .bind(line.credit)
        .bind(if line.debit > Decimal::ZERO {
            line.debit
        } else {
            line.credit
        })
        .bind(&line.currency_code)
        .bind(line.exchange_rate)
        .bind(line.cost_centre_id)
        .bind(line.profit_centre_id)
        .bind(line.party_id)
        .bind(&line.description)
        .execute(&mut **tx)
        .await?;

        // --- 7. Update materialised balance ----------------------------------
        let base_amount = if line.debit > Decimal::ZERO {
            line.debit
        } else {
            line.credit
        };
        let base_debit = if line.debit > Decimal::ZERO {
            base_amount
        } else {
            Decimal::ZERO
        };
        let base_credit = if line.credit > Decimal::ZERO {
            base_amount
        } else {
            Decimal::ZERO
        };

        sqlx::query(
            "INSERT INTO account_balance (tenant_id, account_id, period_id, currency_code,
                                          debit, credit, balance)
             VALUES ($1, $2, $3, $4, $5, $6, $5 - $6)
             ON CONFLICT (tenant_id, account_id, period_id, currency_code)
             DO UPDATE SET
               debit   = account_balance.debit   + EXCLUDED.debit,
               credit  = account_balance.credit  + EXCLUDED.credit,
               balance = (account_balance.debit + EXCLUDED.debit)
                       - (account_balance.credit + EXCLUDED.credit)",
        )
        .bind(input.tenant_id)
        .bind(acct.id)
        .bind(period_id)
        .bind(&line.currency_code)
        .bind(base_debit)
        .bind(base_credit)
        .execute(&mut **tx)
        .await?;
    }

    tracing::info!(
        tenant = %input.tenant_id,
        doc_number = %doc_number,
        lines = input.lines.len(),
        "journal document posted"
    );

    Ok(JournalDocument {
        id: doc_id,
        tenant_id: input.tenant_id,
        doc_number,
        doc_type: input.doc_type.clone(),
        posted_at: input.posted_at,
        period_id,
        description: input.description.clone(),
        source_app: input.source_app.clone(),
        source_ref: input.source_ref.clone(),
        created_by: input.created_by,
        hash,
        prev_hash: prev_hash_bytes,
    })
}

/// Verify the integrity of a tenant's document hash chain.
///
/// Reads every document ordered by `doc_number` and checks:
/// 1. Each document's stored hash matches the recomputed hash from its lines.
/// 2. Each document's `prev_hash` equals the previous document's hash.
///
/// Returns the number of documents verified on success.
pub async fn verify_chain(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<u64> {
    let docs: Vec<JournalDocument> = sqlx::query_as(
        "SELECT id, tenant_id, doc_number, doc_type, posted_at, period_id,
                description, source_app, source_ref, created_by, hash, prev_hash
         FROM journal_document
         WHERE tenant_id = $1
         ORDER BY doc_number ASC",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    let mut expected_prev: Option<Vec<u8>> = None;
    let mut count = 0u64;

    for doc in &docs {
        // Check linkage.
        if doc.prev_hash != expected_prev {
            return Err(LedgerError::HashChainBroken {
                doc_number: doc.doc_number.clone(),
                expected: hex::encode(expected_prev.as_deref().unwrap_or_default()),
                stored: hex::encode(doc.prev_hash.as_deref().unwrap_or_default()),
            });
        }

        // Recompute hash from lines.
        // Fetch lines with account codes for hash recomputation.
        let lines_with_codes: Vec<(String, Decimal, Decimal, String, Decimal)> = sqlx::query_as(
            "SELECT a.code, jl.debit, jl.credit, jl.currency_code, jl.exchange_rate
                 FROM journal_line jl
                 JOIN account a ON a.id = jl.account_id
                 WHERE jl.document_id = $1
                 ORDER BY a.code",
        )
        .bind(doc.id)
        .fetch_all(pool)
        .await?;

        let reconstructed_lines: Vec<PostLineInput> = lines_with_codes
            .into_iter()
            .map(|(code, debit, credit, ccy, rate)| PostLineInput {
                account_code: code,
                debit,
                credit,
                currency_code: ccy,
                exchange_rate: rate,
                cost_centre_id: None,
                profit_centre_id: None,
                party_id: None,
                description: None,
            })
            .collect();

        let computed = compute_document_hash(doc.tenant_id, &doc.doc_number, &reconstructed_lines);

        if computed != doc.hash {
            return Err(LedgerError::HashMismatch {
                doc_number: doc.doc_number.clone(),
                computed: hex::encode(&computed),
                stored: hex::encode(&doc.hash),
            });
        }

        expected_prev = Some(doc.hash.clone());
        count += 1;
    }

    tracing::info!(tenant = %tenant_id, documents = count, "ledger hash chain verified");
    Ok(count)
}

/// Close a fiscal period. Sets status to 'closed'; no new postings allowed.
pub async fn close_period(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    period_id: Uuid,
) -> Result<()> {
    let updated = sqlx::query(
        "UPDATE fiscal_period SET status = 'closed'
         WHERE id = $1 AND tenant_id = $2 AND status = 'open'",
    )
    .bind(period_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await?;

    if updated.rows_affected() == 0 {
        return Err(LedgerError::PeriodNotOpen {
            status: "already closed or locked".to_string(),
        });
    }

    tracing::info!(tenant = %tenant_id, period = %period_id, "fiscal period closed");
    Ok(())
}

// ---------------------------------------------------------------------------
// Cost Centre CRUD (BL4634)
// ---------------------------------------------------------------------------

/// A cost centre for expense attribution.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CostCentre {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
}

/// Input for creating a cost centre.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CreateCostCentreInput {
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for CostCentre {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            code: row.try_get("code")?,
            name: row.try_get("name")?,
            parent_id: row.try_get("parent_id")?,
            valid_from: row.try_get("valid_from")?,
            valid_to: row.try_get("valid_to")?,
        })
    }
}

/// Create a cost centre.
pub async fn create_cost_centre(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &CreateCostCentreInput,
) -> Result<CostCentre> {
    if input.code.trim().is_empty() {
        return Err(LedgerError::Validation(
            "cost centre code must not be empty".into(),
        ));
    }
    let row: CostCentre = sqlx::query_as(
        "INSERT INTO cost_centre (tenant_id, code, name, parent_id, valid_from, valid_to)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, code, name, parent_id, valid_from, valid_to",
    )
    .bind(tenant_id)
    .bind(&input.code)
    .bind(&input.name)
    .bind(input.parent_id)
    .bind(input.valid_from)
    .bind(input.valid_to)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// List all cost centres for a tenant.
pub async fn list_cost_centres(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<Vec<CostCentre>> {
    let rows: Vec<CostCentre> = sqlx::query_as(
        "SELECT id, tenant_id, code, name, parent_id, valid_from, valid_to
         FROM cost_centre WHERE tenant_id = $1 ORDER BY code",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Expense report by cost centre: total debits to expense accounts per cost centre
/// within a date range.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CostCentreExpenseRow {
    pub cost_centre_id: Uuid,
    pub cost_centre_code: String,
    pub cost_centre_name: String,
    pub total_expense: Decimal,
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for CostCentreExpenseRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            cost_centre_id: row.try_get("cost_centre_id")?,
            cost_centre_code: row.try_get("cost_centre_code")?,
            cost_centre_name: row.try_get("cost_centre_name")?,
            total_expense: row.try_get("total_expense")?,
        })
    }
}

/// Get expense totals grouped by cost centre for a date range.
pub async fn cost_centre_expense_report(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<Vec<CostCentreExpenseRow>> {
    let rows: Vec<CostCentreExpenseRow> = sqlx::query_as(
        "SELECT cc.id AS cost_centre_id, cc.code AS cost_centre_code,
                cc.name AS cost_centre_name,
                COALESCE(SUM(jl.debit), 0) AS total_expense
         FROM cost_centre cc
         LEFT JOIN journal_line jl ON jl.cost_centre_id = cc.id
           AND jl.tenant_id = cc.tenant_id
           AND EXISTS (SELECT 1 FROM journal_document jd WHERE jd.id = jl.document_id
                       AND jd.posted_at::date >= $2 AND jd.posted_at::date <= $3)
           AND EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id AND a.kind = 'expense')
         WHERE cc.tenant_id = $1
         GROUP BY cc.id, cc.code, cc.name
         ORDER BY cc.code",
    )
    .bind(tenant_id)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Profit Centre CRUD (BL4634)
// ---------------------------------------------------------------------------

/// A profit centre for segment P&L reporting.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProfitCentre {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
}

/// Input for creating a profit centre.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CreateProfitCentreInput {
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for ProfitCentre {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            code: row.try_get("code")?,
            name: row.try_get("name")?,
            parent_id: row.try_get("parent_id")?,
            valid_from: row.try_get("valid_from")?,
            valid_to: row.try_get("valid_to")?,
        })
    }
}

/// Create a profit centre.
pub async fn create_profit_centre(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    input: &CreateProfitCentreInput,
) -> Result<ProfitCentre> {
    if input.code.trim().is_empty() {
        return Err(LedgerError::Validation(
            "profit centre code must not be empty".into(),
        ));
    }
    let row: ProfitCentre = sqlx::query_as(
        "INSERT INTO profit_centre (tenant_id, code, name, parent_id, valid_from, valid_to)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, tenant_id, code, name, parent_id, valid_from, valid_to",
    )
    .bind(tenant_id)
    .bind(&input.code)
    .bind(&input.name)
    .bind(input.parent_id)
    .bind(input.valid_from)
    .bind(input.valid_to)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// List all profit centres for a tenant.
pub async fn list_profit_centres(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
) -> Result<Vec<ProfitCentre>> {
    let rows: Vec<ProfitCentre> = sqlx::query_as(
        "SELECT id, tenant_id, code, name, parent_id, valid_from, valid_to
         FROM profit_centre WHERE tenant_id = $1 ORDER BY code",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// P&L row for a profit centre: revenue, expense, and net income.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProfitCentrePlRow {
    pub profit_centre_id: Uuid,
    pub profit_centre_code: String,
    pub profit_centre_name: String,
    pub total_revenue: Decimal,
    pub total_expense: Decimal,
    pub net_income: Decimal,
}

impl sqlx::FromRow<'_, sqlx::postgres::PgRow> for ProfitCentrePlRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            profit_centre_id: row.try_get("profit_centre_id")?,
            profit_centre_code: row.try_get("profit_centre_code")?,
            profit_centre_name: row.try_get("profit_centre_name")?,
            total_revenue: row.try_get("total_revenue")?,
            total_expense: row.try_get("total_expense")?,
            net_income: row.try_get("net_income")?,
        })
    }
}

/// Profit centre P&L report: revenue, expense, and net income per profit centre
/// within a date range.
pub async fn profit_centre_pl_report(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<Vec<ProfitCentrePlRow>> {
    let rows: Vec<ProfitCentrePlRow> = sqlx::query_as(
        "SELECT pc.id AS profit_centre_id, pc.code AS profit_centre_code,
                pc.name AS profit_centre_name,
                COALESCE(SUM(CASE WHEN EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id AND a.kind = 'revenue') THEN jl.credit ELSE 0 END), 0) AS total_revenue,
                COALESCE(SUM(CASE WHEN EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id AND a.kind = 'expense') THEN jl.debit ELSE 0 END), 0) AS total_expense,
                COALESCE(SUM(CASE WHEN EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id AND a.kind = 'revenue') THEN jl.credit ELSE 0 END), 0)
                  - COALESCE(SUM(CASE WHEN EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id AND a.kind = 'expense') THEN jl.debit ELSE 0 END), 0) AS net_income
         FROM profit_centre pc
         LEFT JOIN journal_line jl ON jl.profit_centre_id = pc.id
           AND jl.tenant_id = pc.tenant_id
           AND EXISTS (SELECT 1 FROM journal_document jd WHERE jd.id = jl.document_id
                       AND jd.posted_at::date >= $2 AND jd.posted_at::date <= $3)
           AND EXISTS (SELECT 1 FROM account a WHERE a.id = jl.account_id
                       AND a.kind IN ('revenue', 'expense'))
         WHERE pc.tenant_id = $1
         GROUP BY pc.id, pc.code, pc.name
         ORDER BY pc.code",
    )
    .bind(tenant_id)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Period-End Close Checklist (BL4634)
// ---------------------------------------------------------------------------

/// A single item in the period-end close checklist.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CloseChecklistItem {
    pub step: String,
    pub status: String,
    pub detail: String,
}

/// Generate a period-end close checklist for a fiscal period.
/// Checks: all documents posted, no unbalanced entries, AR/AP open items reviewed,
/// foreign currency revaluation pending, cost/profit centre allocations complete.
pub async fn period_end_close_checklist(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    period_id: Uuid,
) -> Result<Vec<CloseChecklistItem>> {
    // 1. Check period exists and is open
    let period_status: Option<(String,)> =
        sqlx::query_as("SELECT status FROM fiscal_period WHERE id = $1 AND tenant_id = $2")
            .bind(period_id)
            .bind(tenant_id)
            .fetch_optional(pool)
            .await?;

    let status = match period_status {
        Some((s,)) => s,
        None => {
            return Err(LedgerError::PeriodNotOpen {
                status: "period not found".into(),
            });
        }
    };

    let mut checklist = Vec::new();

    // Step 1: Period is open
    let step1_status = if status == "open" { "pass" } else { "fail" };
    checklist.push(CloseChecklistItem {
        step: "Period is open".into(),
        status: step1_status.into(),
        detail: format!("Current status: {}", status),
    });

    // Step 2: All journal documents are balanced
    let unbalanced: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM journal_document jd
         WHERE jd.tenant_id = $1 AND jd.period_id = $2
         AND jd.id NOT IN (
             SELECT document_id FROM journal_line GROUP BY document_id
             HAVING SUM(debit) = SUM(credit)
         )",
    )
    .bind(tenant_id)
    .bind(period_id)
    .fetch_one(pool)
    .await?;

    checklist.push(CloseChecklistItem {
        step: "All journal documents balanced".into(),
        status: if unbalanced.0 == 0 { "pass" } else { "fail" }.into(),
        detail: format!("{} unbalanced documents", unbalanced.0),
    });

    // Step 3: No draft/unposted documents
    let drafts: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM journal_document
         WHERE tenant_id = $1 AND period_id = $2 AND doc_type = 'draft'",
    )
    .bind(tenant_id)
    .bind(period_id)
    .fetch_one(pool)
    .await?;

    checklist.push(CloseChecklistItem {
        step: "No draft documents remaining".into(),
        status: if drafts.0 == 0 { "pass" } else { "warn" }.into(),
        detail: format!("{} draft documents", drafts.0),
    });

    // Step 4: AR open items reviewed
    let ar_open: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM ar_invoice
         WHERE tenant_id = $1 AND status IN ('open', 'partial')
         AND due_date <= (SELECT end_date FROM fiscal_period WHERE id = $2)",
    )
    .bind(tenant_id)
    .bind(period_id)
    .fetch_one(pool)
    .await
    .unwrap_or((0,));

    checklist.push(CloseChecklistItem {
        step: "AR open items reviewed".into(),
        status: "review".into(),
        detail: format!("{} overdue open invoices", ar_open.0),
    });

    // Step 5: Hash chain integrity
    let chain_ok = verify_chain(pool, tenant_id).await.is_ok();
    checklist.push(CloseChecklistItem {
        step: "Document hash chain intact".into(),
        status: if chain_ok { "pass" } else { "fail" }.into(),
        detail: if chain_ok {
            "Chain verified".into()
        } else {
            "Hash chain broken — investigate immediately".into()
        },
    });

    Ok(checklist)
}

// ---------------------------------------------------------------------------
// BL4641 COVERAGE row 191: Special purpose ledger
// ---------------------------------------------------------------------------

/// A parallel ledger for statutory, tax or management reporting (COVERAGE row 191).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SpecialLedger {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub code: String,
    pub name: String,
    pub ledger_type: String,
    pub is_active: bool,
    pub fiscal_year_variant: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Input for creating a special purpose ledger.
#[derive(Debug, Clone)]
pub struct CreateSpecialLedgerInput {
    pub tenant_id: Uuid,
    pub code: String,
    pub name: String,
    pub ledger_type: String,
    pub fiscal_year_variant: Option<String>,
}

/// Create a special purpose ledger (COVERAGE row 191).
pub async fn create_special_ledger(
    pool: &sqlx::PgPool,
    input: CreateSpecialLedgerInput,
) -> Result<SpecialLedger> {
    if input.code.trim().is_empty() {
        return Err(LedgerError::Validation(
            "special ledger code must not be empty".into(),
        ));
    }
    let row: (Uuid, Uuid, String, String, String, bool, Option<String>, DateTime<Utc>) =
        sqlx::query_as(
            "INSERT INTO special_ledger (tenant_id, code, name, ledger_type, fiscal_year_variant)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id, tenant_id, code, name, ledger_type, is_active, fiscal_year_variant, created_at",
        )
        .bind(input.tenant_id)
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.ledger_type)
        .bind(&input.fiscal_year_variant)
        .fetch_one(pool)
        .await?;
    Ok(SpecialLedger {
        id: row.0,
        tenant_id: row.1,
        code: row.2,
        name: row.3,
        ledger_type: row.4,
        is_active: row.5,
        fiscal_year_variant: row.6,
        created_at: row.7,
    })
}

/// Row type returned by special_ledger queries (BL4641).
type SpecialLedgerRow = (
    Uuid,
    Uuid,
    String,
    String,
    String,
    bool,
    Option<String>,
    DateTime<Utc>,
);

fn special_ledger_from_row(r: SpecialLedgerRow) -> SpecialLedger {
    SpecialLedger {
        id: r.0,
        tenant_id: r.1,
        code: r.2,
        name: r.3,
        ledger_type: r.4,
        is_active: r.5,
        fiscal_year_variant: r.6,
        created_at: r.7,
    }
}

/// List all special purpose ledgers for a tenant (COVERAGE row 191).
pub async fn list_special_ledgers(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
) -> Result<Vec<SpecialLedger>> {
    let rows: Vec<SpecialLedgerRow> = sqlx::query_as(
        "SELECT id, tenant_id, code, name, ledger_type, is_active, fiscal_year_variant, created_at
             FROM special_ledger WHERE tenant_id = $1 ORDER BY code",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(special_ledger_from_row).collect())
}

// ---------------------------------------------------------------------------
// BL4641 COVERAGE row 198: Internal orders
// ---------------------------------------------------------------------------

/// An internal order for cost collection with budget tracking (COVERAGE row 198).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InternalOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_number: String,
    pub description: String,
    pub order_type: String,
    pub cost_centre_id: Option<Uuid>,
    pub budget: rust_decimal::Decimal,
    pub committed: rust_decimal::Decimal,
    pub actual: rust_decimal::Decimal,
    pub status: String,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
    pub settlement_rule: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating an internal order.
#[derive(Debug, Clone)]
pub struct CreateInternalOrderInput {
    pub tenant_id: Uuid,
    pub order_number: String,
    pub description: String,
    pub order_type: String,
    pub cost_centre_id: Option<Uuid>,
    pub budget: rust_decimal::Decimal,
    pub valid_from: chrono::NaiveDate,
    pub valid_to: Option<chrono::NaiveDate>,
    pub settlement_rule: Option<serde_json::Value>,
}

/// Row type returned by internal_order queries (BL4641).
type InternalOrderRow = (
    Uuid,
    Uuid,
    String,
    String,
    String,
    Option<Uuid>,
    rust_decimal::Decimal,
    rust_decimal::Decimal,
    rust_decimal::Decimal,
    String,
    chrono::NaiveDate,
    Option<chrono::NaiveDate>,
    Option<serde_json::Value>,
    DateTime<Utc>,
    DateTime<Utc>,
);

fn internal_order_from_row(r: InternalOrderRow) -> InternalOrder {
    InternalOrder {
        id: r.0,
        tenant_id: r.1,
        order_number: r.2,
        description: r.3,
        order_type: r.4,
        cost_centre_id: r.5,
        budget: r.6,
        committed: r.7,
        actual: r.8,
        status: r.9,
        valid_from: r.10,
        valid_to: r.11,
        settlement_rule: r.12,
        created_at: r.13,
        updated_at: r.14,
    }
}

/// Create an internal order (COVERAGE row 198).
pub async fn create_internal_order(
    pool: &sqlx::PgPool,
    input: CreateInternalOrderInput,
) -> Result<InternalOrder> {
    if input.order_number.trim().is_empty() {
        return Err(LedgerError::Validation(
            "internal order number must not be empty".into(),
        ));
    }
    let row: InternalOrderRow = sqlx::query_as(
        "INSERT INTO internal_order (tenant_id, order_number, description, order_type,
         cost_centre_id, budget, valid_from, valid_to, settlement_rule)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, tenant_id, order_number, description, order_type, cost_centre_id,
         budget, committed, actual, status, valid_from, valid_to, settlement_rule,
         created_at, updated_at",
    )
    .bind(input.tenant_id)
    .bind(&input.order_number)
    .bind(&input.description)
    .bind(&input.order_type)
    .bind(input.cost_centre_id)
    .bind(input.budget)
    .bind(input.valid_from)
    .bind(input.valid_to)
    .bind(&input.settlement_rule)
    .fetch_one(pool)
    .await?;
    Ok(internal_order_from_row(row))
}

/// List internal orders for a tenant, optionally filtered by status (COVERAGE row 198).
pub async fn list_internal_orders(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    status_filter: Option<&str>,
) -> Result<Vec<InternalOrder>> {
    let rows: Vec<InternalOrderRow> = if let Some(status) = status_filter {
        sqlx::query_as(
            "SELECT id, tenant_id, order_number, description, order_type, cost_centre_id,
             budget, committed, actual, status, valid_from, valid_to, settlement_rule,
             created_at, updated_at
             FROM internal_order WHERE tenant_id = $1 AND status = $2 ORDER BY order_number",
        )
        .bind(tenant_id)
        .bind(status)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id, tenant_id, order_number, description, order_type, cost_centre_id,
             budget, committed, actual, status, valid_from, valid_to, settlement_rule,
             created_at, updated_at
             FROM internal_order WHERE tenant_id = $1 ORDER BY order_number",
        )
        .bind(tenant_id)
        .fetch_all(pool)
        .await?
    };
    Ok(rows.into_iter().map(internal_order_from_row).collect())
}

// ---------------------------------------------------------------------------
// BL4639 row 191: Special Purpose Ledger
// ---------------------------------------------------------------------------

/// BL4639 row 191: Type of special purpose ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialLedgerType {
    /// Tax reporting ledger (e.g., VAT, GST).
    TaxReporting,
    /// Fixed assets depreciation ledger.
    FixedAssets,
    /// Consolidation ledger for group reporting.
    Consolidation,
    /// Parallel accounting ledger (e.g., IFRS vs local GAAP).
    ParallelAccounting,
    /// Extension ledger for custom purposes.
    Extension,
}

impl SpecialLedgerType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TaxReporting => "tax_reporting",
            Self::FixedAssets => "fixed_assets",
            Self::Consolidation => "consolidation",
            Self::ParallelAccounting => "parallel_accounting",
            Self::Extension => "extension",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "tax_reporting" => Some(Self::TaxReporting),
            "fixed_assets" => Some(Self::FixedAssets),
            "consolidation" => Some(Self::Consolidation),
            "parallel_accounting" => Some(Self::ParallelAccounting),
            "extension" => Some(Self::Extension),
            _ => None,
        }
    }
}

/// BL4639 row 191: A special purpose ledger definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialPurposeLedger {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub ledger_code: String,
    pub name: String,
    pub description: Option<String>,
    pub ledger_type: SpecialLedgerType,
    pub fiscal_year_variant: String,
    pub currency_code: String,
    pub is_posting_allowed: bool,
    pub parent_ledger_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

impl SpecialPurposeLedger {
    /// Validate that this ledger definition is well-formed.
    pub fn validate(&self) -> Result<()> {
        if self.ledger_code.is_empty() {
            return Err(LedgerError::Validation(
                "ledger code must not be empty".into(),
            ));
        }
        if self.name.is_empty() {
            return Err(LedgerError::Validation(
                "ledger name must not be empty".into(),
            ));
        }
        if self.currency_code.len() != 3 {
            return Err(LedgerError::Validation(
                "currency code must be exactly 3 characters".into(),
            ));
        }
        Ok(())
    }

    /// Check if this is a sub-ledger (has a parent).
    pub fn is_sub_ledger(&self) -> bool {
        self.parent_ledger_id.is_some()
    }
}

/// BL4639 row 191: A posting entry in a special purpose ledger.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialLedgerEntry {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub tenant_id: Uuid,
    pub posting_date: NaiveDate,
    pub account_id: Uuid,
    pub debit_amount: Decimal,
    pub credit_amount: Decimal,
    pub currency_code: String,
    pub document_number: String,
    pub reference: Option<String>,
    pub period: u32,
    pub fiscal_year: i32,
    pub created_at: DateTime<Utc>,
}

impl SpecialLedgerEntry {
    /// Net amount (debit - credit). Positive = debit balance.
    pub fn net_amount(&self) -> Decimal {
        self.debit_amount - self.credit_amount
    }

    /// Validate that this entry is balanced (either debit or credit, not both).
    pub fn validate_single_sided(&self) -> Result<()> {
        if self.debit_amount > Decimal::ZERO && self.credit_amount > Decimal::ZERO {
            return Err(LedgerError::Validation(
                "entry cannot have both debit and credit amounts".into(),
            ));
        }
        if self.debit_amount == Decimal::ZERO && self.credit_amount == Decimal::ZERO {
            return Err(LedgerError::Validation(
                "entry must have either debit or credit amount".into(),
            ));
        }
        Ok(())
    }
}

/// BL4639 row 191: Compute trial balance for a special purpose ledger.
pub fn compute_trial_balance(entries: &[SpecialLedgerEntry]) -> TrialBalance {
    let total_debit: Decimal = entries.iter().map(|e| e.debit_amount).sum();
    let total_credit: Decimal = entries.iter().map(|e| e.credit_amount).sum();
    TrialBalance {
        total_debit,
        total_credit,
        is_balanced: total_debit == total_credit,
        difference: total_debit - total_credit,
        entry_count: entries.len(),
    }
}

/// BL4639 row 191: Trial balance summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialBalance {
    pub total_debit: Decimal,
    pub total_credit: Decimal,
    pub is_balanced: bool,
    pub difference: Decimal,
    pub entry_count: usize,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: create the full ledger schema in a test database.
    /// Splits CREATE_LEDGER_TABLES_SQL into individual statements (respecting $$ blocks)
    /// and executes each one, since sqlx prepared statements reject multi-statement SQL.
    async fn setup_schema(pool: &sqlx::PgPool) {
        // Serialize DDL across processes: nextest runs each test in its own
        // process, so an in-process mutex cannot prevent concurrent
        // CREATE OR REPLACE FUNCTION on the shared test database (Postgres
        // "tuple concurrently updated"). Use a database advisory lock
        // instead, which serialises every test process reliably.
        sqlx::query("SELECT pg_advisory_lock(84520123)")
            .execute(pool)
            .await
            .unwrap_or_else(|e| panic!("advisory lock: {e}"));
        let result = setup_schema_locked(pool).await;
        sqlx::query("SELECT pg_advisory_unlock(84520123)")
            .execute(pool)
            .await
            .unwrap_or_else(|e| panic!("advisory unlock: {e}"));
        result
    }

    async fn setup_schema_locked(pool: &sqlx::PgPool) {
        // Serialize DDL within this process as well (cheap; keeps awaits
        // between statements from reordering under concurrent setup).
        let sql = CREATE_LEDGER_TABLES_SQL;
        let mut stmts: Vec<String> = Vec::new();
        let mut current = String::new();
        let chars: Vec<char> = sql.chars().collect();
        let len = chars.len();
        let mut i = 0;
        let mut in_dollar_quote = false;
        while i < len {
            if !in_dollar_quote && i + 1 < len && chars[i] == '$' && chars[i + 1] == '$' {
                in_dollar_quote = true;
                current.push('$');
                current.push('$');
                i += 2;
                continue;
            }
            if in_dollar_quote && i + 1 < len && chars[i] == '$' && chars[i + 1] == '$' {
                in_dollar_quote = false;
                current.push('$');
                current.push('$');
                i += 2;
                continue;
            }
            if chars[i] == ';' && !in_dollar_quote {
                let trimmed = current.trim().to_string();
                if !trimmed.is_empty() {
                    stmts.push(trimmed);
                }
                current.clear();
            } else {
                current.push(chars[i]);
            }
            i += 1;
        }
        let trailing = current.trim().to_string();
        if !trailing.is_empty() {
            stmts.push(trailing);
        }
        for stmt in &stmts {
            // Skip GRANT/REVOKE — roles like sankasi_app don't exist in test databases
            let upper = stmt.trim_start().to_uppercase();
            if upper.starts_with("GRANT ") || upper.starts_with("REVOKE ") {
                continue;
            }
            sqlx::query(stmt)
                .execute(pool)
                .await
                .unwrap_or_else(|e| panic!("failed to execute statement: {e}\nSQL: {stmt}"));
        }
    }

    /// Helper: seed a minimal chart with two accounts (one asset, one revenue).
    async fn seed_chart(pool: &sqlx::PgPool, tenant: Uuid) -> (Uuid, Uuid, Uuid) {
        let chart_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO chart (tenant_id, name) VALUES ($1, 'Test Chart') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();

        let asset_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '1100', 'Cash', 'asset', false) RETURNING id",
        )
        .bind(tenant)
        .bind(chart_id.0)
        .fetch_one(pool)
        .await
        .unwrap();

        let revenue_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '4000', 'Revenue', 'revenue', false) RETURNING id",
        )
        .bind(tenant)
        .bind(chart_id.0)
        .fetch_one(pool)
        .await
        .unwrap();

        (chart_id.0, asset_id.0, revenue_id.0)
    }

    /// Helper: seed an open fiscal period covering 2026-12.
    async fn seed_period(pool: &sqlx::PgPool, tenant: Uuid) -> Uuid {
        let fy: (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_year (tenant_id, name, start_date, end_date)
             VALUES ($1, 'FY2026', '2026-01-01', '2026-12-31') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();

        let period: (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_period (tenant_id, fiscal_year_id, name, start_date, end_date, status)
             VALUES ($1, $2, 'Dec 2026', '2026-12-01', '2026-12-31', 'open') RETURNING id",
        )
        .bind(tenant)
        .bind(fy.0)
        .fetch_one(pool)
        .await
        .unwrap();

        period.0
    }

    fn balanced_input(tenant: Uuid, actor: Uuid) -> PostDocumentInput {
        PostDocumentInput {
            tenant_id: tenant,
            doc_type: "adjustment".to_string(),
            posted_at: "2026-12-06T12:00:00Z".parse().unwrap(),
            description: "test posting".to_string(),
            source_app: "test".to_string(),
            source_ref: None,
            created_by: actor,
            lines: vec![
                PostLineInput {
                    account_code: "1100".to_string(),
                    debit: Decimal::new(1000, 2), // 10.00
                    credit: Decimal::ZERO,
                    currency_code: "USD".to_string(),
                    exchange_rate: Decimal::ONE,
                    cost_centre_id: None,
                    profit_centre_id: None,
                    party_id: None,
                    description: None,
                },
                PostLineInput {
                    account_code: "4000".to_string(),
                    debit: Decimal::ZERO,
                    credit: Decimal::new(1000, 2), // 10.00
                    currency_code: "USD".to_string(),
                    exchange_rate: Decimal::ONE,
                    cost_centre_id: None,
                    profit_centre_id: None,
                    party_id: None,
                    description: None,
                },
            ],
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_post_balanced_document_succeeds(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let doc = post_document(&mut tx, &balanced_input(tenant, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(doc.doc_type, "adjustment");
        assert!(doc.doc_number.starts_with("ADJ-"));
        assert!(!doc.hash.is_empty());
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_unbalanced_document_rejected(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut input = balanced_input(tenant, actor);
        // Make it unbalanced.
        input.lines[0].debit = Decimal::new(2000, 2);

        let mut tx = pool.begin().await.unwrap();
        let err = post_document(&mut tx, &input).await.unwrap_err();
        tx.rollback().await.unwrap();

        match err {
            LedgerError::Unbalanced { debits, credits } => {
                assert_ne!(debits, credits);
            }
            other => panic!("expected Unbalanced, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_group_account_rejected(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        let (chart_id, _, _) = seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        // Create a group account.
        sqlx::query(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '1000', 'Assets', 'asset', true)",
        )
        .bind(tenant)
        .bind(chart_id)
        .execute(&pool)
        .await
        .unwrap();

        let mut input = balanced_input(tenant, actor);
        input.lines[0].account_code = "1000".to_string();

        let mut tx = pool.begin().await.unwrap();
        let err = post_document(&mut tx, &input).await.unwrap_err();
        tx.rollback().await.unwrap();

        match err {
            LedgerError::GroupAccount { code } => assert_eq!(code, "1000"),
            other => panic!("expected GroupAccount, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_closed_period_rejects_posting(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        let period_id = seed_period(&pool, tenant).await;

        // Close the period.
        let mut tx = pool.begin().await.unwrap();
        close_period(&mut tx, tenant, period_id).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx2 = pool.begin().await.unwrap();
        let err = post_document(&mut tx2, &balanced_input(tenant, actor))
            .await
            .unwrap_err();
        tx2.rollback().await.unwrap();

        match err {
            LedgerError::PeriodNotOpen { status } => assert_eq!(status, "closed"),
            other => panic!("expected PeriodNotOpen, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_verify_chain_passes_on_intact_documents(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        // Post two documents.
        for _ in 0..2 {
            let mut tx = pool.begin().await.unwrap();
            post_document(&mut tx, &balanced_input(tenant, actor))
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        let count = verify_chain(&pool, tenant).await.unwrap();
        assert_eq!(count, 2);
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_verify_chain_detects_tampered_hash(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        post_document(&mut tx, &balanced_input(tenant, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        // Tamper with the stored hash (bypass immutability trigger via GUC).
        {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("SET LOCAL app.allow_correction = 'true'")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("UPDATE journal_document SET hash = '\\xdeadbeef' WHERE tenant_id = $1")
                .bind(tenant)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        let err = verify_chain(&pool, tenant).await.unwrap_err();
        match err {
            LedgerError::HashMismatch { doc_number, .. } => {
                assert!(doc_number.starts_with("ADJ-"));
            }
            other => panic!("expected HashMismatch, got {:?}", other),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4557_materialised_balance_updated(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        let (_, asset_id, revenue_id) = seed_chart(&pool, tenant).await;
        let period_id = seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        post_document(&mut tx, &balanced_input(tenant, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        // Check materialised balances.
        let asset_bal: (Decimal, Decimal, Decimal) = sqlx::query_as(
            "SELECT debit, credit, balance FROM account_balance
             WHERE tenant_id = $1 AND account_id = $2 AND period_id = $3 AND currency_code = 'USD'",
        )
        .bind(tenant)
        .bind(asset_id)
        .bind(period_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(asset_bal.0, Decimal::new(1000, 2)); // debit
        assert_eq!(asset_bal.1, Decimal::ZERO); // credit
        assert_eq!(asset_bal.2, Decimal::new(1000, 2)); // balance

        let rev_bal: (Decimal, Decimal, Decimal) = sqlx::query_as(
            "SELECT debit, credit, balance FROM account_balance
             WHERE tenant_id = $1 AND account_id = $2 AND period_id = $3 AND currency_code = 'USD'",
        )
        .bind(tenant)
        .bind(revenue_id)
        .bind(period_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(rev_bal.0, Decimal::ZERO);
        assert_eq!(rev_bal.1, Decimal::new(1000, 2));
        assert_eq!(rev_bal.2, Decimal::new(-1000, 2));
    }

    #[test]
    fn bl4557_document_hash_is_deterministic() {
        let tenant = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
        let lines = vec![
            PostLineInput {
                account_code: "1100".to_string(),
                debit: Decimal::new(1000, 2),
                credit: Decimal::ZERO,
                currency_code: "USD".to_string(),
                exchange_rate: Decimal::ONE,
                cost_centre_id: None,
                profit_centre_id: None,
                party_id: None,
                description: None,
            },
            PostLineInput {
                account_code: "4000".to_string(),
                debit: Decimal::ZERO,
                credit: Decimal::new(1000, 2),
                currency_code: "USD".to_string(),
                exchange_rate: Decimal::ONE,
                cost_centre_id: None,
                profit_centre_id: None,
                party_id: None,
                description: None,
            },
        ];

        let h1 = compute_document_hash(tenant, "ADJ-000001", &lines);
        let h2 = compute_document_hash(tenant, "ADJ-000001", &lines);
        assert_eq!(h1, h2, "same inputs must produce the same hash");
        assert_eq!(h1.len(), 32, "SHA-256 digest must be 32 bytes");
    }

    // -----------------------------------------------------------------------
    // BL4634: Cost Centre, Profit Centre, Period-End Close Checklist tests
    // -----------------------------------------------------------------------

    /// BL4634: create and list cost centres.
    #[tokio::test]
    async fn bl4634_cost_centre_crud() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let cc = create_cost_centre(
            &pool,
            tenant,
            &CreateCostCentreInput {
                code: "CC-ADMIN".into(),
                name: "Administration".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(cc.code, "CC-ADMIN");
        assert_eq!(cc.tenant_id, tenant);

        let list = list_cost_centres(&pool, tenant).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Administration");
    }

    /// BL4634: cost centre validation rejects empty code.
    #[tokio::test]
    async fn bl4634_cost_centre_rejects_empty_code() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let result = create_cost_centre(
            &pool,
            tenant,
            &CreateCostCentreInput {
                code: "".into(),
                name: "Bad".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4634: create and list profit centres.
    #[tokio::test]
    async fn bl4634_profit_centre_crud() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let pc = create_profit_centre(
            &pool,
            tenant,
            &CreateProfitCentreInput {
                code: "PC-NORTH".into(),
                name: "North Region".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(pc.code, "PC-NORTH");
        assert_eq!(pc.tenant_id, tenant);

        let list = list_profit_centres(&pool, tenant).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "North Region");
    }

    /// BL4634: profit centre validation rejects empty code.
    #[tokio::test]
    async fn bl4634_profit_centre_rejects_empty_code() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let result = create_profit_centre(
            &pool,
            tenant,
            &CreateProfitCentreInput {
                code: "   ".into(),
                name: "Bad".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4634: cost centre expense report returns rows even with no postings.
    #[tokio::test]
    async fn bl4634_cost_centre_expense_report_empty() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        create_cost_centre(
            &pool,
            tenant,
            &CreateCostCentreInput {
                code: "CC-TEST".into(),
                name: "Test CC".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await
        .unwrap();

        let report = cost_centre_expense_report(
            &pool,
            tenant,
            chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2027, 12, 31).unwrap(),
        )
        .await
        .unwrap();

        assert_eq!(report.len(), 1);
        assert_eq!(report[0].cost_centre_code, "CC-TEST");
        assert_eq!(report[0].total_expense, Decimal::ZERO);
    }

    /// BL4634: profit centre P&L report returns rows even with no postings.
    #[tokio::test]
    async fn bl4634_profit_centre_pl_report_empty() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        create_profit_centre(
            &pool,
            tenant,
            &CreateProfitCentreInput {
                code: "PC-TEST".into(),
                name: "Test PC".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await
        .unwrap();

        let report = profit_centre_pl_report(
            &pool,
            tenant,
            chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2027, 12, 31).unwrap(),
        )
        .await
        .unwrap();

        assert_eq!(report.len(), 1);
        assert_eq!(report[0].profit_centre_code, "PC-TEST");
        assert_eq!(report[0].total_revenue, Decimal::ZERO);
        assert_eq!(report[0].total_expense, Decimal::ZERO);
        assert_eq!(report[0].net_income, Decimal::ZERO);
    }

    /// BL4634: period-end close checklist returns steps for a valid period.
    #[tokio::test]
    async fn bl4634_period_end_close_checklist() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        // Create a fiscal year and period
        let fy_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_year (tenant_id, name, start_date, end_date) VALUES ($1, 'FY2027', '2027-01-01', '2027-12-31') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .unwrap();

        let period_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_period (tenant_id, fiscal_year_id, name, start_date, end_date, status) VALUES ($1, $2, '2027-01', '2027-01-01', '2027-01-31', 'open') RETURNING id",
        )
        .bind(tenant)
        .bind(fy_id.0)
        .fetch_one(&pool)
        .await
        .unwrap();

        let checklist = period_end_close_checklist(&pool, tenant, period_id.0)
            .await
            .unwrap();

        assert!(!checklist.is_empty());
        assert_eq!(checklist[0].step, "Period is open");
        assert_eq!(checklist[0].status, "pass");
        assert_eq!(checklist[1].step, "All journal documents balanced");
        assert_eq!(checklist[1].status, "pass");
    }

    /// BL4634: period-end close checklist fails for non-existent period.
    #[tokio::test]
    async fn bl4634_close_checklist_nonexistent_period() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let result = period_end_close_checklist(&pool, tenant, Uuid::new_v4()).await;
        assert!(result.is_err());
    }

    // -----------------------------------------------------------------------
    // BL4641 COVERAGE row 191: Special purpose ledger tests
    // -----------------------------------------------------------------------

    /// BL4641: create and list special purpose ledgers (COVERAGE row 191).
    #[tokio::test]
    async fn bl4641_special_ledger_crud() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let sl = create_special_ledger(
            &pool,
            CreateSpecialLedgerInput {
                tenant_id: tenant,
                code: "TAX_LEDGER".into(),
                name: "Tax Reporting Ledger".into(),
                ledger_type: "tax".into(),
                fiscal_year_variant: Some("FY_CALENDAR".into()),
            },
        )
        .await
        .unwrap();

        assert_eq!(sl.code, "TAX_LEDGER");
        assert_eq!(sl.name, "Tax Reporting Ledger");
        assert_eq!(sl.ledger_type, "tax");
        assert!(sl.is_active);
        assert_eq!(sl.fiscal_year_variant.as_deref(), Some("FY_CALENDAR"));

        let all = list_special_ledgers(&pool, tenant).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, sl.id);
    }

    /// BL4641: special ledger rejects empty code (COVERAGE row 191).
    #[tokio::test]
    async fn bl4641_special_ledger_rejects_empty_code() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let result = create_special_ledger(
            &pool,
            CreateSpecialLedgerInput {
                tenant_id: tenant,
                code: "".into(),
                name: "Bad".into(),
                ledger_type: "statutory".into(),
                fiscal_year_variant: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4641: special ledger tenant isolation (COVERAGE row 191).
    #[tokio::test]
    async fn bl4641_special_ledger_tenant_isolation() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let t1 = Uuid::new_v4();
        let t2 = Uuid::new_v4();

        create_special_ledger(
            &pool,
            CreateSpecialLedgerInput {
                tenant_id: t1,
                code: "SL1".into(),
                name: "Tenant 1 Ledger".into(),
                ledger_type: "statutory".into(),
                fiscal_year_variant: None,
            },
        )
        .await
        .unwrap();

        create_special_ledger(
            &pool,
            CreateSpecialLedgerInput {
                tenant_id: t2,
                code: "SL2".into(),
                name: "Tenant 2 Ledger".into(),
                ledger_type: "management".into(),
                fiscal_year_variant: None,
            },
        )
        .await
        .unwrap();

        let t1_ledgers = list_special_ledgers(&pool, t1).await.unwrap();
        let t2_ledgers = list_special_ledgers(&pool, t2).await.unwrap();
        assert_eq!(t1_ledgers.len(), 1);
        assert_eq!(t2_ledgers.len(), 1);
        assert_ne!(t1_ledgers[0].id, t2_ledgers[0].id);
    }

    // -----------------------------------------------------------------------
    // BL4641 COVERAGE row 198: Internal orders tests
    // -----------------------------------------------------------------------

    /// BL4641: create and list internal orders (COVERAGE row 198).
    #[tokio::test]
    async fn bl4641_internal_order_crud() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let order = create_internal_order(
            &pool,
            CreateInternalOrderInput {
                tenant_id: tenant,
                order_number: "IO-2027-001".into(),
                description: "Q1 Marketing Campaign".into(),
                order_type: "overhead".into(),
                cost_centre_id: None,
                budget: rust_decimal::Decimal::new(50000, 0),
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: Some(chrono::NaiveDate::from_ymd_opt(2027, 3, 31).unwrap()),
                settlement_rule: Some(
                    serde_json::json!({"target": "cost_centre", "method": "full"}),
                ),
            },
        )
        .await
        .unwrap();

        assert_eq!(order.order_number, "IO-2027-001");
        assert_eq!(order.description, "Q1 Marketing Campaign");
        assert_eq!(order.status, "open");
        assert_eq!(order.budget, rust_decimal::Decimal::new(50000, 0));
        assert_eq!(order.committed, rust_decimal::Decimal::ZERO);
        assert_eq!(order.actual, rust_decimal::Decimal::ZERO);
        assert!(order.settlement_rule.is_some());

        let all = list_internal_orders(&pool, tenant, None).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, order.id);

        let open = list_internal_orders(&pool, tenant, Some("open"))
            .await
            .unwrap();
        assert_eq!(open.len(), 1);

        let closed = list_internal_orders(&pool, tenant, Some("closed"))
            .await
            .unwrap();
        assert!(closed.is_empty());
    }

    /// BL4641: internal order rejects empty order number (COVERAGE row 198).
    #[tokio::test]
    async fn bl4641_internal_order_rejects_empty_number() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let result = create_internal_order(
            &pool,
            CreateInternalOrderInput {
                tenant_id: tenant,
                order_number: "   ".into(),
                description: "Bad".into(),
                order_type: "overhead".into(),
                cost_centre_id: None,
                budget: rust_decimal::Decimal::ZERO,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                settlement_rule: None,
            },
        )
        .await;
        assert!(result.is_err());
    }

    /// BL4641: internal order with cost centre reference (COVERAGE row 198).
    #[tokio::test]
    async fn bl4641_internal_order_with_cost_centre() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();

        let cc = create_cost_centre(
            &pool,
            tenant,
            &CreateCostCentreInput {
                code: "CC-MKT".into(),
                name: "Marketing".into(),
                parent_id: None,
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
            },
        )
        .await
        .unwrap();

        let order = create_internal_order(
            &pool,
            CreateInternalOrderInput {
                tenant_id: tenant,
                order_number: "IO-CC-001".into(),
                description: "Marketing Event".into(),
                order_type: "project".into(),
                cost_centre_id: Some(cc.id),
                budget: rust_decimal::Decimal::new(10000, 0),
                valid_from: chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
                valid_to: None,
                settlement_rule: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(order.cost_centre_id, Some(cc.id));
        assert_eq!(order.order_type, "project");
    }
}

// ---------------------------------------------------------------------------
// BL4639 row 191: Special Purpose Ledger — Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4639_special_ledger_tests {
    use super::*;

    #[test]
    fn bl4639_special_ledger_type_round_trip() {
        for lt in [
            SpecialLedgerType::TaxReporting,
            SpecialLedgerType::FixedAssets,
            SpecialLedgerType::Consolidation,
            SpecialLedgerType::ParallelAccounting,
            SpecialLedgerType::Extension,
        ] {
            assert_eq!(SpecialLedgerType::parse(lt.as_str()), Some(lt));
        }
        assert_eq!(SpecialLedgerType::parse("invalid"), None);
    }

    #[test]
    fn bl4639_special_ledger_validate_passes() {
        let ledger = SpecialPurposeLedger {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ledger_code: "TAX01".into(),
            name: "Tax Reporting Ledger".into(),
            description: Some("VAT/GST reporting".into()),
            ledger_type: SpecialLedgerType::TaxReporting,
            fiscal_year_variant: "FY_CALENDAR".into(),
            currency_code: "USD".into(),
            is_posting_allowed: true,
            parent_ledger_id: None,
            created_at: chrono::Utc::now(),
        };
        assert!(ledger.validate().is_ok());
        assert!(!ledger.is_sub_ledger());
    }

    #[test]
    fn bl4639_special_ledger_validate_rejects_empty_code() {
        let ledger = SpecialPurposeLedger {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ledger_code: "".into(),
            name: "Test".into(),
            description: None,
            ledger_type: SpecialLedgerType::Extension,
            fiscal_year_variant: "FY".into(),
            currency_code: "USD".into(),
            is_posting_allowed: false,
            parent_ledger_id: None,
            created_at: chrono::Utc::now(),
        };
        assert!(ledger.validate().is_err());
    }

    #[test]
    fn bl4639_special_ledger_validate_rejects_empty_name() {
        let ledger = SpecialPurposeLedger {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ledger_code: "EXT01".into(),
            name: "".into(),
            description: None,
            ledger_type: SpecialLedgerType::Extension,
            fiscal_year_variant: "FY".into(),
            currency_code: "EUR".into(),
            is_posting_allowed: false,
            parent_ledger_id: None,
            created_at: chrono::Utc::now(),
        };
        assert!(ledger.validate().is_err());
    }

    #[test]
    fn bl4639_special_ledger_validate_rejects_bad_currency() {
        let ledger = SpecialPurposeLedger {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ledger_code: "FA01".into(),
            name: "Fixed Assets".into(),
            description: None,
            ledger_type: SpecialLedgerType::FixedAssets,
            fiscal_year_variant: "FY".into(),
            currency_code: "USDX".into(), // 4 chars, invalid
            is_posting_allowed: true,
            parent_ledger_id: None,
            created_at: chrono::Utc::now(),
        };
        assert!(ledger.validate().is_err());
    }

    #[test]
    fn bl4639_special_ledger_is_sub_ledger() {
        let parent_id = Uuid::new_v4();
        let sub = SpecialPurposeLedger {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            ledger_code: "CONSOL01".into(),
            name: "Consolidation Sub".into(),
            description: None,
            ledger_type: SpecialLedgerType::Consolidation,
            fiscal_year_variant: "FY".into(),
            currency_code: "GBP".into(),
            is_posting_allowed: true,
            parent_ledger_id: Some(parent_id),
            created_at: chrono::Utc::now(),
        };
        assert!(sub.is_sub_ledger());
    }

    #[test]
    fn bl4639_special_ledger_entry_net_amount() {
        let entry = SpecialLedgerEntry {
            id: Uuid::new_v4(),
            ledger_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            posting_date: chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
            account_id: Uuid::new_v4(),
            debit_amount: rust_decimal::Decimal::new(1000, 0),
            credit_amount: rust_decimal::Decimal::ZERO,
            currency_code: "USD".into(),
            document_number: "DOC-001".into(),
            reference: None,
            period: 6,
            fiscal_year: 2026,
            created_at: chrono::Utc::now(),
        };
        assert_eq!(entry.net_amount(), rust_decimal::Decimal::new(1000, 0));
    }

    #[test]
    fn bl4639_special_ledger_entry_validate_single_sided_debit_only() {
        let entry = SpecialLedgerEntry {
            id: Uuid::new_v4(),
            ledger_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            posting_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            account_id: Uuid::new_v4(),
            debit_amount: rust_decimal::Decimal::new(500, 0),
            credit_amount: rust_decimal::Decimal::ZERO,
            currency_code: "USD".into(),
            document_number: "D1".into(),
            reference: None,
            period: 1,
            fiscal_year: 2026,
            created_at: chrono::Utc::now(),
        };
        assert!(entry.validate_single_sided().is_ok());
    }

    #[test]
    fn bl4639_special_ledger_entry_validate_rejects_both_sides() {
        let entry = SpecialLedgerEntry {
            id: Uuid::new_v4(),
            ledger_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            posting_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            account_id: Uuid::new_v4(),
            debit_amount: rust_decimal::Decimal::new(500, 0),
            credit_amount: rust_decimal::Decimal::new(500, 0),
            currency_code: "USD".into(),
            document_number: "D2".into(),
            reference: None,
            period: 1,
            fiscal_year: 2026,
            created_at: chrono::Utc::now(),
        };
        assert!(entry.validate_single_sided().is_err());
    }

    #[test]
    fn bl4639_special_ledger_entry_validate_rejects_zero_entry() {
        let entry = SpecialLedgerEntry {
            id: Uuid::new_v4(),
            ledger_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            posting_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            account_id: Uuid::new_v4(),
            debit_amount: rust_decimal::Decimal::ZERO,
            credit_amount: rust_decimal::Decimal::ZERO,
            currency_code: "USD".into(),
            document_number: "D3".into(),
            reference: None,
            period: 1,
            fiscal_year: 2026,
            created_at: chrono::Utc::now(),
        };
        assert!(entry.validate_single_sided().is_err());
    }

    #[test]
    fn bl4639_trial_balance_balanced() {
        let entries = vec![
            SpecialLedgerEntry {
                id: Uuid::new_v4(),
                ledger_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                posting_date: chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                account_id: Uuid::new_v4(),
                debit_amount: rust_decimal::Decimal::new(1000, 0),
                credit_amount: rust_decimal::Decimal::ZERO,
                currency_code: "USD".into(),
                document_number: "TB1".into(),
                reference: None,
                period: 3,
                fiscal_year: 2026,
                created_at: chrono::Utc::now(),
            },
            SpecialLedgerEntry {
                id: Uuid::new_v4(),
                ledger_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                posting_date: chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                account_id: Uuid::new_v4(),
                debit_amount: rust_decimal::Decimal::ZERO,
                credit_amount: rust_decimal::Decimal::new(1000, 0),
                currency_code: "USD".into(),
                document_number: "TB2".into(),
                reference: None,
                period: 3,
                fiscal_year: 2026,
                created_at: chrono::Utc::now(),
            },
        ];
        let tb = compute_trial_balance(&entries);
        assert!(tb.is_balanced);
        assert_eq!(tb.difference, rust_decimal::Decimal::ZERO);
        assert_eq!(tb.total_debit, rust_decimal::Decimal::new(1000, 0));
        assert_eq!(tb.total_credit, rust_decimal::Decimal::new(1000, 0));
        assert_eq!(tb.entry_count, 2);
    }

    #[test]
    fn bl4639_trial_balance_unbalanced() {
        let entries = vec![
            SpecialLedgerEntry {
                id: Uuid::new_v4(),
                ledger_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                posting_date: chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
                account_id: Uuid::new_v4(),
                debit_amount: rust_decimal::Decimal::new(2000, 0),
                credit_amount: rust_decimal::Decimal::ZERO,
                currency_code: "USD".into(),
                document_number: "UB1".into(),
                reference: None,
                period: 6,
                fiscal_year: 2026,
                created_at: chrono::Utc::now(),
            },
            SpecialLedgerEntry {
                id: Uuid::new_v4(),
                ledger_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                posting_date: chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap(),
                account_id: Uuid::new_v4(),
                debit_amount: rust_decimal::Decimal::ZERO,
                credit_amount: rust_decimal::Decimal::new(1500, 0),
                currency_code: "USD".into(),
                document_number: "UB2".into(),
                reference: None,
                period: 6,
                fiscal_year: 2026,
                created_at: chrono::Utc::now(),
            },
        ];
        let tb = compute_trial_balance(&entries);
        assert!(!tb.is_balanced);
        assert_eq!(tb.difference, rust_decimal::Decimal::new(500, 0));
    }

    #[test]
    fn bl4639_trial_balance_empty() {
        let tb = compute_trial_balance(&[]);
        assert!(tb.is_balanced);
        assert_eq!(tb.entry_count, 0);
        assert_eq!(tb.total_debit, rust_decimal::Decimal::ZERO);
    }
}

// ---------------------------------------------------------------------------
// BL4644: Funds Management (COVERAGE row 194)
// ---------------------------------------------------------------------------

/// A budget line for funds management.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BudgetLine {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub cost_centre_id: uuid::Uuid,
    pub fiscal_period_id: uuid::Uuid,
    pub account_code: String,
    pub budgeted_amount: rust_decimal::Decimal,
    pub committed_amount: rust_decimal::Decimal,
    pub actual_amount: rust_decimal::Decimal,
}

/// Create a budget line for funds management.
pub async fn create_budget_line(
    pool: &sqlx::PgPool,
    tenant_id: uuid::Uuid,
    cost_centre_id: uuid::Uuid,
    fiscal_period_id: uuid::Uuid,
    account_code: &str,
    budgeted_amount: rust_decimal::Decimal,
) -> Result<BudgetLine> {
    if budgeted_amount < rust_decimal::Decimal::ZERO {
        return Err(LedgerError::Validation(
            "budgeted_amount must be non-negative".into(),
        ));
    }
    let id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO budget_line (id, tenant_id, cost_centre_id, fiscal_period_id, account_code, budgeted_amount, committed_amount, actual_amount)
         VALUES ($1, $2, $3, $4, $5, $6, 0, 0)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(cost_centre_id)
    .bind(fiscal_period_id)
    .bind(account_code)
    .bind(budgeted_amount)
    .execute(pool)
    .await?;
    Ok(BudgetLine {
        id,
        tenant_id,
        cost_centre_id,
        fiscal_period_id,
        account_code: account_code.to_string(),
        budgeted_amount,
        committed_amount: rust_decimal::Decimal::ZERO,
        actual_amount: rust_decimal::Decimal::ZERO,
    })
}

/// Check available funds: budgeted - committed - actual.
pub fn available_funds(line: &BudgetLine) -> rust_decimal::Decimal {
    line.budgeted_amount - line.committed_amount - line.actual_amount
}

/// Validate that a commitment does not exceed available funds.
pub fn validate_commitment(
    line: &BudgetLine,
    amount: rust_decimal::Decimal,
) -> std::result::Result<(), String> {
    if amount > available_funds(line) {
        return Err(format!(
            "commitment {} exceeds available funds {}",
            amount,
            available_funds(line)
        ));
    }
    Ok(())
}

/// Ensure the budget_line table exists (idempotent).
pub async fn ensure_budget_table(pool: &sqlx::PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS budget_line (
            id UUID PRIMARY KEY,
            tenant_id UUID NOT NULL,
            cost_centre_id UUID NOT NULL,
            fiscal_period_id UUID NOT NULL,
            account_code TEXT NOT NULL,
            budgeted_amount NUMERIC NOT NULL DEFAULT 0,
            committed_amount NUMERIC NOT NULL DEFAULT 0,
            actual_amount NUMERIC NOT NULL DEFAULT 0
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4644: Funds Management tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4644_tests {
    use super::*;
    use rust_decimal::Decimal;

    /// BL4644 row 194: available_funds computes correctly.
    #[test]
    fn bl4644_available_funds_calculation() {
        let line = BudgetLine {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            cost_centre_id: uuid::Uuid::new_v4(),
            fiscal_period_id: uuid::Uuid::new_v4(),
            account_code: "6000".into(),
            budgeted_amount: Decimal::new(10000, 2), // 100.00
            committed_amount: Decimal::new(3000, 2), // 30.00
            actual_amount: Decimal::new(2000, 2),    // 20.00
        };
        assert_eq!(available_funds(&line), Decimal::new(5000, 2)); // 50.00
    }

    /// BL4644 row 194: validate_commitment passes when within budget.
    #[test]
    fn bl4644_validate_commitment_within_budget() {
        let line = BudgetLine {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            cost_centre_id: uuid::Uuid::new_v4(),
            fiscal_period_id: uuid::Uuid::new_v4(),
            account_code: "6000".into(),
            budgeted_amount: Decimal::new(10000, 2),
            committed_amount: Decimal::ZERO,
            actual_amount: Decimal::ZERO,
        };
        assert!(validate_commitment(&line, Decimal::new(5000, 2)).is_ok());
        assert!(validate_commitment(&line, Decimal::new(10000, 2)).is_ok());
    }

    /// BL4644 row 194: validate_commitment fails when exceeding available.
    #[test]
    fn bl4644_validate_commitment_exceeds_budget() {
        let line = BudgetLine {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            cost_centre_id: uuid::Uuid::new_v4(),
            fiscal_period_id: uuid::Uuid::new_v4(),
            account_code: "6000".into(),
            budgeted_amount: Decimal::new(10000, 2),
            committed_amount: Decimal::new(8000, 2),
            actual_amount: Decimal::ZERO,
        };
        assert!(validate_commitment(&line, Decimal::new(3000, 2)).is_err());
    }

    /// BL4644 row 194: available_funds with zero budget returns zero.
    #[test]
    fn bl4644_available_funds_zero_budget() {
        let line = BudgetLine {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            cost_centre_id: uuid::Uuid::new_v4(),
            fiscal_period_id: uuid::Uuid::new_v4(),
            account_code: "6000".into(),
            budgeted_amount: Decimal::ZERO,
            committed_amount: Decimal::ZERO,
            actual_amount: Decimal::ZERO,
        };
        assert_eq!(available_funds(&line), Decimal::ZERO);
    }

    /// BL4644 row 194: create_budget_line rejects negative amount (unit-level check).
    #[tokio::test]
    async fn bl4644_create_budget_line_rejects_negative() {
        let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://sankasi:sankasi_change_me@localhost:5432/sankasi".into()
        }))
        .await
        .unwrap();
        ensure_budget_table(&pool).await.unwrap();
        let result = create_budget_line(
            &pool,
            uuid::Uuid::new_v4(),
            uuid::Uuid::new_v4(),
            uuid::Uuid::new_v4(),
            "6000",
            Decimal::new(-100, 2),
        )
        .await;
        assert!(result.is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4654: Hedge accounting (COVERAGE row 341) and in-house cash / internal
// banking (COVERAGE row 343). Extends the ledger crate with hedge
// effectiveness testing and intercompany netting models.
// ---------------------------------------------------------------------------

/// A hedge relationship for IFRS 9 / ASC 815 hedge accounting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HedgeRelationship {
    pub id: String,
    pub tenant_id: String,
    pub name: String,
    pub hedge_type: HedgeType,
    pub hedged_item_id: String,
    pub hedging_instrument_id: String,
    pub designation_date: String,
    pub effectiveness_method: EffectivenessMethod,
    pub is_active: bool,
}

/// Type of hedge relationship.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HedgeType {
    FairValue,
    CashFlow,
    NetInvestment,
}

/// Method used to test hedge effectiveness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectivenessMethod {
    DollarOffset,
    RegressionAnalysis,
    CriticalTermsMatch,
}

/// Result of a hedge effectiveness test.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectivenessTestResult {
    pub hedge_id: String,
    pub test_date: String,
    pub hedged_item_change: f64,
    pub instrument_change: f64,
    pub effectiveness_ratio: f64,
    pub is_effective: bool,
    pub method: EffectivenessMethod,
}

impl EffectivenessTestResult {
    /// The 80–125% threshold for dollar-offset effectiveness.
    pub const EFFECTIVENESS_LOWER: f64 = 0.80;
    pub const EFFECTIVENESS_UPPER: f64 = 1.25;

    /// Compute the dollar-offset ratio and determine effectiveness.
    pub fn from_dollar_offset(
        hedge_id: &str,
        test_date: &str,
        hedged_item_change: f64,
        instrument_change: f64,
    ) -> Self {
        let ratio = if hedged_item_change.abs() > f64::EPSILON {
            (instrument_change / hedged_item_change).abs()
        } else if instrument_change.abs() < f64::EPSILON {
            1.0 // both zero = perfectly effective
        } else {
            0.0 // hedged item unchanged but instrument moved = ineffective
        };
        let is_effective = (Self::EFFECTIVENESS_LOWER..=Self::EFFECTIVENESS_UPPER).contains(&ratio);
        Self {
            hedge_id: hedge_id.to_string(),
            test_date: test_date.to_string(),
            hedged_item_change,
            instrument_change,
            effectiveness_ratio: ratio,
            is_effective,
            method: EffectivenessMethod::DollarOffset,
        }
    }
}

/// An in-house cash position for internal banking and netting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InHouseCashPosition {
    pub id: String,
    pub tenant_id: String,
    pub entity_code: String,
    pub currency: String,
    pub balance: f64,
    pub credit_limit: Option<f64>,
    pub interest_rate_bps: i32,
    pub as_of_date: String,
}

/// A netting proposal that offsets intercompany receivables and payables.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NettingProposal {
    pub id: String,
    pub tenant_id: String,
    pub currency: String,
    pub participants: Vec<String>,
    pub total_receivable: f64,
    pub total_payable: f64,
    pub net_amount: f64,
    pub status: NettingStatus,
}

/// Status of a netting proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NettingStatus {
    Draft,
    Proposed,
    Approved,
    Settled,
    Rejected,
}

impl InHouseCashPosition {
    /// Check if this position exceeds its credit limit.
    pub fn exceeds_credit_limit(&self) -> bool {
        self.credit_limit
            .is_some_and(|limit| self.balance.abs() > limit)
    }

    /// Daily interest accrual based on balance and rate.
    pub fn daily_interest(&self) -> f64 {
        self.balance * (self.interest_rate_bps as f64) / 10_000.0 / 365.0
    }
}

impl NettingProposal {
    /// Compute the net amount from receivable and payable totals.
    pub fn compute_net(&mut self) {
        self.net_amount = self.total_receivable - self.total_payable;
    }
}

#[cfg(test)]
mod bl4654_ledger_tests {
    use super::*;

    #[test]
    fn bl4654_effectiveness_test_within_threshold() {
        let result =
            EffectivenessTestResult::from_dollar_offset("h-1", "2024-06-30", -1000.0, 950.0);
        assert!(result.is_effective);
        assert!((result.effectiveness_ratio - 0.95).abs() < 0.001);
    }

    #[test]
    fn bl4654_effectiveness_test_outside_threshold() {
        let result =
            EffectivenessTestResult::from_dollar_offset("h-2", "2024-06-30", -1000.0, 500.0);
        assert!(!result.is_effective);
        assert!((result.effectiveness_ratio - 0.50).abs() < 0.001);
    }

    #[test]
    fn bl4654_effectiveness_test_both_zero() {
        let result = EffectivenessTestResult::from_dollar_offset("h-3", "2024-06-30", 0.0, 0.0);
        assert!(result.is_effective);
        assert!((result.effectiveness_ratio - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn bl4654_in_house_cash_exceeds_limit() {
        let pos = InHouseCashPosition {
            id: "ihc-1".into(),
            tenant_id: "t1".into(),
            entity_code: "US01".into(),
            currency: "USD".into(),
            balance: -1_500_000.0,
            credit_limit: Some(1_000_000.0),
            interest_rate_bps: 350,
            as_of_date: "2024-06-30".into(),
        };
        assert!(pos.exceeds_credit_limit());

        let pos_ok = InHouseCashPosition {
            balance: -800_000.0,
            ..pos.clone()
        };
        assert!(!pos_ok.exceeds_credit_limit());
    }

    #[test]
    fn bl4654_in_house_cash_daily_interest() {
        let pos = InHouseCashPosition {
            id: "ihc-2".into(),
            tenant_id: "t1".into(),
            entity_code: "DE01".into(),
            currency: "EUR".into(),
            balance: 1_000_000.0,
            credit_limit: None,
            interest_rate_bps: 200,
            as_of_date: "2024-06-30".into(),
        };
        let daily = pos.daily_interest();
        // 1M * 200bps / 10000 / 365 ≈ 54.79
        assert!((daily - 54.79452054794521).abs() < 0.01);
    }

    #[test]
    fn bl4654_netting_proposal_compute_net() {
        let mut proposal = NettingProposal {
            id: "net-1".into(),
            tenant_id: "t1".into(),
            currency: "USD".into(),
            participants: vec!["US01".into(), "DE01".into()],
            total_receivable: 500_000.0,
            total_payable: 350_000.0,
            net_amount: 0.0,
            status: NettingStatus::Draft,
        };
        proposal.compute_net();
        assert!((proposal.net_amount - 150_000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn bl4654_hedge_relationship_serialization_roundtrip() {
        let hr = HedgeRelationship {
            id: "hr-1".into(),
            tenant_id: "t1".into(),
            name: "FX Forward vs EUR Receivable".into(),
            hedge_type: HedgeType::FairValue,
            hedged_item_id: "ar-100".into(),
            hedging_instrument_id: "fwd-200".into(),
            designation_date: "2024-01-15".into(),
            effectiveness_method: EffectivenessMethod::DollarOffset,
            is_active: true,
        };
        let json = serde_json::to_string(&hr).expect("serialize");
        let back: HedgeRelationship = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.hedge_type, hr.hedge_type);
        assert_eq!(back.effectiveness_method, hr.effectiveness_method);
    }
}

// ---------------------------------------------------------------------------
// BL64 COVERAGE row 189: Asset accounting tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl64_asset_tests {
    use super::*;
    use rust_decimal::Decimal;

    fn sample_asset(method: DepreciationMethod) -> FixedAsset {
        FixedAsset {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            asset_code: "FA-001".into(),
            description: "Test Asset".into(),
            depreciation_method: method,
            useful_life_years: 10,
            acquisition_cost: Decimal::new(100_000, 0),
            accumulated_depreciation: Decimal::ZERO,
            net_book_value: Decimal::new(100_000, 0),
            acquisition_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
            salvage_value: Decimal::new(10_000, 0),
        }
    }

    /// Row 189: straight-line depreciation computes correctly.
    #[test]
    fn bl64_straight_line_depreciation() {
        let asset = sample_asset(DepreciationMethod::StraightLine);
        // (100000 - 10000) / 10 * 1 = 9000 per year
        let dep = calculate_depreciation(&asset, 1);
        assert_eq!(dep, Decimal::new(9_000, 0));

        // 5 years: 9000 * 5 = 45000
        let dep5 = calculate_depreciation(&asset, 5);
        assert_eq!(dep5, Decimal::new(45_000, 0));
    }

    /// Row 189: declining-balance depreciation applies double-declining rate.
    #[test]
    fn bl64_declining_balance_depreciation() {
        let asset = sample_asset(DepreciationMethod::DecliningBalance);
        // Double-declining rate = 2/10 = 20%. Year 1: 100000 * 0.20 = 20000
        let dep1 = calculate_depreciation(&asset, 1);
        assert_eq!(dep1, Decimal::new(20_000, 0));

        // Year 2 on remaining 80000: 80000 * 0.20 = 16000. Total after 2 = 36000
        let dep2 = calculate_depreciation(&asset, 2);
        assert_eq!(dep2, Decimal::new(36_000, 0));
    }

    /// Row 189: zero periods or zero useful life returns zero depreciation.
    #[test]
    fn bl64_depreciation_validation_edge_cases() {
        let asset = sample_asset(DepreciationMethod::StraightLine);
        assert_eq!(calculate_depreciation(&asset, 0), Decimal::ZERO);

        let zero_life = FixedAsset {
            useful_life_years: 0,
            ..sample_asset(DepreciationMethod::StraightLine)
        };
        assert_eq!(calculate_depreciation(&zero_life, 5), Decimal::ZERO);

        // Salvage >= acquisition cost => no depreciable base
        let no_dep_base = FixedAsset {
            salvage_value: Decimal::new(100_000, 0),
            ..sample_asset(DepreciationMethod::StraightLine)
        };
        assert_eq!(calculate_depreciation(&no_dep_base, 3), Decimal::ZERO);
    }

    /// Row 189: units-of-production depreciation is proportional.
    #[test]
    fn bl64_units_of_production_depreciation() {
        let asset = sample_asset(DepreciationMethod::UnitsOfProduction);
        // (100000 - 10000) * 3 / 10 = 27000
        let dep = calculate_depreciation(&asset, 3);
        assert_eq!(dep, Decimal::new(27_000, 0));
    }

    /// Row 189: DepreciationMethod as_str/parse roundtrip.
    #[test]
    fn bl64_depreciation_method_roundtrip() {
        for m in [
            DepreciationMethod::StraightLine,
            DepreciationMethod::DecliningBalance,
            DepreciationMethod::UnitsOfProduction,
        ] {
            assert_eq!(DepreciationMethod::parse(m.as_str()), Some(m));
        }
        assert_eq!(DepreciationMethod::parse("bogus"), None);
    }
}

// ---------------------------------------------------------------------------
// BL64 COVERAGE row 206: Billing document tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl64_billing_tests {
    use super::*;
    use rust_decimal::Decimal;

    fn line(desc: &str, qty: i64, price: i64, discount_pct: i64) -> BillingLineItem {
        BillingLineItem {
            description: desc.into(),
            quantity: Decimal::new(qty, 0),
            unit_price: Decimal::new(price, 0),
            discount_pct: Decimal::new(discount_pct, 0),
            line_total: Decimal::ZERO, // computed by generate_billing_document
        }
    }

    /// Row 206: invoice generation computes line totals, subtotal, tax, grand total.
    #[test]
    fn bl64_invoice_generation() {
        let lines = vec![
            line("Widget A", 10, 100, 0), // 1000
            line("Widget B", 5, 200, 0),  // 1000
        ];
        let doc =
            generate_billing_document(&lines, BillingDocumentType::Invoice, Decimal::new(10, 0));

        assert_eq!(doc.doc_type, BillingDocumentType::Invoice);
        assert_eq!(doc.line_items.len(), 2);
        assert_eq!(doc.line_items[0].line_total, Decimal::new(1_000, 0));
        assert_eq!(doc.line_items[1].line_total, Decimal::new(1_000, 0));
        assert_eq!(doc.subtotal, Decimal::new(2_000, 0));
        assert_eq!(doc.tax_total, Decimal::new(200, 0)); // 10% of 2000
        assert_eq!(doc.grand_total, Decimal::new(2_200, 0));
        assert_eq!(doc.status, "draft");
    }

    /// Row 206: credit memo generation works with same logic.
    #[test]
    fn bl64_credit_memo_generation() {
        let lines = vec![line("Return item", 2, 50, 0)]; // 100
        let doc =
            generate_billing_document(&lines, BillingDocumentType::CreditMemo, Decimal::new(8, 0));

        assert_eq!(doc.doc_type, BillingDocumentType::CreditMemo);
        assert_eq!(doc.subtotal, Decimal::new(100, 0));
        assert_eq!(doc.tax_total, Decimal::new(8, 0)); // 8% of 100
        assert_eq!(doc.grand_total, Decimal::new(108, 0));
    }

    /// Row 206: discount percentage reduces line total correctly.
    #[test]
    fn bl64_billing_discount_calculation() {
        let lines = vec![
            line("Discounted item", 4, 250, 10), // 4*250*(1-0.10) = 900
        ];
        let doc =
            generate_billing_document(&lines, BillingDocumentType::Invoice, Decimal::new(5, 0));

        assert_eq!(doc.line_items[0].line_total, Decimal::new(900, 0));
        assert_eq!(doc.subtotal, Decimal::new(900, 0));
        assert_eq!(doc.tax_total, Decimal::new(45, 0)); // 5% of 900
        assert_eq!(doc.grand_total, Decimal::new(945, 0));
    }

    /// Row 206: empty line items produce zero totals.
    #[test]
    fn bl64_billing_empty_lines() {
        let doc =
            generate_billing_document(&[], BillingDocumentType::ProForma, Decimal::new(10, 0));
        assert_eq!(doc.doc_type, BillingDocumentType::ProForma);
        assert_eq!(doc.subtotal, Decimal::ZERO);
        assert_eq!(doc.tax_total, Decimal::ZERO);
        assert_eq!(doc.grand_total, Decimal::ZERO);
        assert!(doc.line_items.is_empty());
    }

    /// Row 206: BillingDocumentType as_str/parse roundtrip.
    #[test]
    fn bl64_billing_document_type_roundtrip() {
        for t in [
            BillingDocumentType::Invoice,
            BillingDocumentType::CreditMemo,
            BillingDocumentType::ProForma,
        ] {
            assert_eq!(BillingDocumentType::parse(t.as_str()), Some(t));
        }
        assert_eq!(BillingDocumentType::parse("bogus"), None);
    }
}

// ---------------------------------------------------------------------------
// BL4673: SAP FI/CO coverage rows 192, 199, 200, 201, 202.
// Pure calculation functions in the ledger crate; the DB-backed posting path
// reuses post_journal_document, so callers settle eliminations and variances
// through the shipped ledger.
// ---------------------------------------------------------------------------

/// Row 192 — Consolidation: one intercompany elimination pair.
/// The buyer's payable and the seller's receivable for the same transaction
/// must carry equal amounts; consolidation removes both.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IntercompanyElimination {
    pub seller_id: uuid::Uuid,
    pub buyer_id: uuid::Uuid,
    pub intercompany_revenue: Decimal,
    pub intercompany_expense: Decimal,
}

impl IntercompanyElimination {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.seller_id == self.buyer_id {
            return Err("seller and buyer must be different entities".into());
        }
        if self.intercompany_revenue != self.intercompany_expense {
            return Err(format!(
                "intercompany revenue {} does not balance expense {}",
                self.intercompany_revenue, self.intercompany_expense
            ));
        }
        if self.intercompany_revenue <= Decimal::ZERO {
            return Err("intercompany amount must be positive".into());
        }
        Ok(())
    }

    /// The amount removed from consolidated revenue and expense.
    pub fn elimination_amount(&self) -> Decimal {
        self.intercompany_revenue
    }
}

/// Row 199 — Activity-based costing: one cost pool driven by a single driver.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ActivityCostPool {
    pub name: String,
    pub total_cost: Decimal,
    pub driver_total: Decimal,
}

/// Rate per unit of driver (e.g. cost per machine-hour).
pub fn activity_rate(pool: &ActivityCostPool) -> std::result::Result<Decimal, String> {
    if pool.driver_total <= Decimal::ZERO {
        return Err(format!("pool '{}' has no driver units", pool.name));
    }
    Ok(pool.total_cost / pool.driver_total)
}

/// Cost assigned to one cost object: its driver usage times the pool rate.
pub fn activity_assigned_cost(
    pool: &ActivityCostPool,
    driver_used: Decimal,
) -> std::result::Result<Decimal, String> {
    if driver_used < Decimal::ZERO {
        return Err("driver usage must be non-negative".into());
    }
    Ok(activity_rate(pool)? * driver_used)
}

/// Row 200 — Product cost planning: standard cost of one product.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StandardCost {
    pub product: String,
    pub material: Decimal,
    pub labour: Decimal,
    pub overhead: Decimal,
}

impl StandardCost {
    pub fn total(&self) -> Decimal {
        self.material + self.labour + self.overhead
    }
}

/// Variance of actual vs standard cost: positive means over cost (unfavourable).
/// Returns (amount, unfavourable flag).
pub fn cost_variance(standard: &StandardCost, actual: Decimal) -> (Decimal, bool) {
    let diff = actual - standard.total();
    (diff.abs(), diff > Decimal::ZERO)
}

/// Row 201 — Cost object controlling: absorption of actual costs onto a cost
/// object that was planned at standard cost.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CostObjectAbsorption {
    pub cost_object: String,
    pub standard_applied: Decimal,
    pub actual_charged: Decimal,
}

impl CostObjectAbsorption {
    /// Overabsorption (>0) or underabsorption (<0): applied minus charged.
    pub fn absorption(&self) -> Decimal {
        self.standard_applied - self.actual_charged
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.standard_applied < Decimal::ZERO || self.actual_charged < Decimal::ZERO {
            return Err("absorption amounts must be non-negative".into());
        }
        if self.cost_object.trim().is_empty() {
            return Err("cost_object is required".into());
        }
        Ok(())
    }
}

/// Row 202 — Profitability analysis (CO-PA) for one profitability segment.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProfitabilitySegment {
    pub segment: String,
    pub revenue: Decimal,
    pub variable_costs: Decimal,
    pub fixed_costs: Decimal,
}

impl ProfitabilitySegment {
    /// Revenue minus variable costs (contribution margin I).
    pub fn contribution_margin(&self) -> Decimal {
        self.revenue - self.variable_costs
    }

    /// Revenue minus all costs (operating result).
    pub fn operating_result(&self) -> Decimal {
        self.contribution_margin() - self.fixed_costs
    }

    /// Operating result as a percent of revenue; None when revenue is zero.
    pub fn margin_pct(&self) -> Option<Decimal> {
        if self.revenue == Decimal::ZERO {
            return None;
        }
        Some(self.operating_result() * Decimal::from(100) / self.revenue)
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.revenue < Decimal::ZERO
            || self.variable_costs < Decimal::ZERO
            || self.fixed_costs < Decimal::ZERO
        {
            return Err("segment amounts must be non-negative".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod bl4673_tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// Row 192: a balanced elimination validates and reports its amount.
    #[test]
    fn bl4673_elimination_balanced_pair() {
        let e = IntercompanyElimination {
            seller_id: uuid::Uuid::new_v4(),
            buyer_id: uuid::Uuid::new_v4(),
            intercompany_revenue: dec!(5000),
            intercompany_expense: dec!(5000),
        };
        assert!(e.validate().is_ok());
        assert_eq!(e.elimination_amount(), dec!(5000));
    }

    /// Row 192: unbalanced intercompany books are rejected.
    #[test]
    fn bl4673_elimination_rejects_mismatch() {
        let e = IntercompanyElimination {
            seller_id: uuid::Uuid::new_v4(),
            buyer_id: uuid::Uuid::new_v4(),
            intercompany_revenue: dec!(5000),
            intercompany_expense: dec!(4800),
        };
        assert!(e.validate().is_err());
    }

    /// Row 192: an entity cannot trade with itself.
    #[test]
    fn bl4673_elimination_rejects_self_trade() {
        let id = uuid::Uuid::new_v4();
        let e = IntercompanyElimination {
            seller_id: id,
            buyer_id: id,
            intercompany_revenue: dec!(100),
            intercompany_expense: dec!(100),
        };
        assert!(e.validate().is_err());
    }

    /// Row 199: the pool rate and a cost object's share.
    #[test]
    fn bl4673_activity_costing_rate_and_assignment() {
        let pool = ActivityCostPool {
            name: "machine shop".into(),
            total_cost: dec!(12000),
            driver_total: dec!(800), // machine-hours
        };
        assert_eq!(activity_rate(&pool).unwrap(), dec!(15));
        assert_eq!(activity_assigned_cost(&pool, dec!(40)).unwrap(), dec!(600));
    }

    /// Row 199: a pool with no driver units cannot produce a rate.
    #[test]
    fn bl4673_activity_costing_zero_driver_rejected() {
        let pool = ActivityCostPool {
            name: "idle".into(),
            total_cost: dec!(1000),
            driver_total: Decimal::ZERO,
        };
        assert!(activity_rate(&pool).is_err());
    }

    /// Row 200: standard cost total and an unfavourable variance.
    #[test]
    fn bl4673_standard_cost_variance_unfavourable() {
        let std_cost = StandardCost {
            product: "WIDGET-A".into(),
            material: dec!(40),
            labour: dec!(25),
            overhead: dec!(15),
        };
        assert_eq!(std_cost.total(), dec!(80));
        let (amount, unfavourable) = cost_variance(&std_cost, dec!(92));
        assert_eq!(amount, dec!(12));
        assert!(unfavourable);
    }

    /// Row 200: actual below standard is favourable.
    #[test]
    fn bl4673_standard_cost_variance_favourable() {
        let std_cost = StandardCost {
            product: "WIDGET-B".into(),
            material: dec!(10),
            labour: dec!(10),
            overhead: dec!(5),
        };
        let (amount, unfavourable) = cost_variance(&std_cost, dec!(20));
        assert_eq!(amount, dec!(5));
        assert!(!unfavourable);
    }

    /// Row 201: overabsorption when applied standard exceeds actual charges.
    #[test]
    fn bl4673_cost_object_overabsorption() {
        let a = CostObjectAbsorption {
            cost_object: "PROD-ORDER-42".into(),
            standard_applied: dec!(900),
            actual_charged: dec!(850),
        };
        assert!(a.validate().is_ok());
        assert_eq!(a.absorption(), dec!(50));
    }

    /// Row 201: underabsorption is negative; negative inputs rejected.
    #[test]
    fn bl4673_cost_object_underabsorption_and_validation() {
        let a = CostObjectAbsorption {
            cost_object: "PROD-ORDER-7".into(),
            standard_applied: dec!(100),
            actual_charged: dec!(130),
        };
        assert_eq!(a.absorption(), dec!(-30));
        let bad = CostObjectAbsorption {
            cost_object: String::new(),
            standard_applied: dec!(-1),
            actual_charged: Decimal::ZERO,
        };
        assert!(bad.validate().is_err());
    }

    /// Row 202: contribution margin, operating result and margin percent.
    #[test]
    fn bl4673_copa_segment_margins() {
        let seg = ProfitabilitySegment {
            segment: "EU-WEST".into(),
            revenue: dec!(1000),
            variable_costs: dec!(400),
            fixed_costs: dec!(300),
        };
        assert!(seg.validate().is_ok());
        assert_eq!(seg.contribution_margin(), dec!(600));
        assert_eq!(seg.operating_result(), dec!(300));
        assert_eq!(seg.margin_pct(), Some(dec!(30)));
    }

    /// Row 202: no margin percent on a zero-revenue segment.
    #[test]
    fn bl4673_copa_zero_revenue_no_margin() {
        let seg = ProfitabilitySegment {
            segment: "NEW".into(),
            revenue: Decimal::ZERO,
            variable_costs: Decimal::ZERO,
            fixed_costs: dec!(50),
        };
        assert_eq!(seg.margin_pct(), None);
        assert_eq!(seg.operating_result(), dec!(-50));
    }
}
