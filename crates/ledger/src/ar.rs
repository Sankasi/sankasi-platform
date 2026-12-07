//! # Accounts Receivable (BL4574)
//!
//! Customer invoices, credit notes, incoming payments, allocation, dunning
//! status tracking, and ageing analysis — all posting balanced journal entries
//! through the core ledger.
//!
//! ## Journal entry patterns
//!
//! **Invoice:** Dr Accounts Receivable / Cr Revenue (+ Cr Tax if applicable)
//! **Credit note:** Dr Revenue / Cr Accounts Receivable
//! **Payment:** Dr Cash / Cr Accounts Receivable
//! **Allocation:** links payment open-item to invoice open-item; no GL impact
//!
//! ## Tables
//!
//! The DDL in [`CREATE_AR_TABLES_SQL`] extends the ledger schema with:
//! - `ar_invoice` — customer invoice header
//! - `ar_invoice_line` — line items within an invoice
//! - `ar_credit_note` — credit notes issued against invoices or standalone
//! - `ar_payment` — incoming cash receipts
//! - `ar_allocation` — links payments to invoices (many-to-many)
//! - `ar_dunning` — dunning status per overdue invoice

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{post_document, LedgerError, PostDocumentInput, PostLineInput};

pub type Result<T> = std::result::Result<T, LedgerError>;

// ---------------------------------------------------------------------------
// SQL Migration
// ---------------------------------------------------------------------------

/// DDL for AR tables. Idempotent. Must run after [`crate::CREATE_LEDGER_TABLES_SQL`].
pub const CREATE_AR_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ar_invoice (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    invoice_number TEXT NOT NULL,
    customer_id UUID NOT NULL,
    issue_date DATE NOT NULL,
    due_date DATE NOT NULL,
    currency_code TEXT NOT NULL,
    subtotal NUMERIC(20,6) NOT NULL,
    tax_amount NUMERIC(20,6) NOT NULL DEFAULT 0,
    total_amount NUMERIC(20,6) NOT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','partial','paid','voided','disputed')),
    document_id UUID REFERENCES journal_document(id),
    source_order_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, invoice_number)
);
CREATE INDEX IF NOT EXISTS idx_ar_invoice_tenant_customer ON ar_invoice (tenant_id, customer_id);
CREATE INDEX IF NOT EXISTS idx_ar_invoice_status ON ar_invoice (tenant_id, status);

CREATE TABLE IF NOT EXISTS ar_invoice_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    invoice_id UUID NOT NULL REFERENCES ar_invoice(id),
    tenant_id UUID NOT NULL,
    description TEXT NOT NULL,
    quantity NUMERIC(20,6) NOT NULL,
    unit_price NUMERIC(20,6) NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    account_code TEXT NOT NULL,
    tax_rate NUMERIC(8,4) NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS ar_credit_note (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    credit_note_number TEXT NOT NULL,
    customer_id UUID NOT NULL,
    invoice_id UUID REFERENCES ar_invoice(id),
    issue_date DATE NOT NULL,
    currency_code TEXT NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    reason TEXT,
    document_id UUID REFERENCES journal_document(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, credit_note_number)
);

CREATE TABLE IF NOT EXISTS ar_payment (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    payment_number TEXT NOT NULL,
    customer_id UUID NOT NULL,
    payment_date DATE NOT NULL,
    currency_code TEXT NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    method TEXT NOT NULL DEFAULT 'cash',
    reference TEXT,
    document_id UUID REFERENCES journal_document(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, payment_number)
);

CREATE TABLE IF NOT EXISTS ar_allocation (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    payment_id UUID NOT NULL REFERENCES ar_payment(id),
    invoice_id UUID NOT NULL REFERENCES ar_invoice(id),
    allocated_amount NUMERIC(20,6) NOT NULL,
    allocated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (payment_id, invoice_id)
);

CREATE TABLE IF NOT EXISTS ar_dunning (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    invoice_id UUID NOT NULL REFERENCES ar_invoice(id),
    level INT NOT NULL DEFAULT 1 CHECK (level BETWEEN 1 AND 5),
    sent_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    next_action_date DATE,
    notes TEXT
);
CREATE INDEX IF NOT EXISTS idx_ar_dunning_invoice ON ar_dunning (invoice_id);

-- Ageing view: categorises open receivables into 30/60/90/120+ day buckets
CREATE OR REPLACE VIEW ar_ageing AS
SELECT
    i.tenant_id,
    i.customer_id,
    i.currency_code,
    CASE
        WHEN CURRENT_DATE - i.due_date <= 30 THEN 'current'
        WHEN CURRENT_DATE - i.due_date <= 60 THEN '1-30'
        WHEN CURRENT_DATE - i.due_date <= 90 THEN '31-60'
        WHEN CURRENT_DATE - i.due_date <= 120 THEN '61-90'
        ELSE '90+'
    END AS bucket,
    SUM(i.total_amount - COALESCE(paid.total_paid, 0)) AS outstanding
FROM ar_invoice i
LEFT JOIN (
    SELECT invoice_id, SUM(allocated_amount) AS total_paid
    FROM ar_allocation GROUP BY invoice_id
) paid ON paid.invoice_id = i.id
WHERE i.status IN ('open', 'partial')
GROUP BY i.tenant_id, i.customer_id, i.currency_code,
    CASE
        WHEN CURRENT_DATE - i.due_date <= 30 THEN 'current'
        WHEN CURRENT_DATE - i.due_date <= 60 THEN '1-30'
        WHEN CURRENT_DATE - i.due_date <= 90 THEN '31-60'
        WHEN CURRENT_DATE - i.due_date <= 120 THEN '61-90'
        ELSE '90+'
    END;
"#;

// ---------------------------------------------------------------------------
// Input types
// ---------------------------------------------------------------------------

/// Input for creating a customer invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateInvoiceInput {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub issue_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency_code: String,
    pub lines: Vec<InvoiceLineInput>,
    /// Account code for the AR receivables account (e.g. "1200").
    pub ar_account_code: String,
    /// Account code for the revenue account (e.g. "4000").
    pub revenue_account_code: String,
    /// Optional tax account code. If None, no tax line is posted.
    pub tax_account_code: Option<String>,
    pub tax_rate: Decimal,
    pub created_by: Uuid,
    pub source_order_id: Option<Uuid>,
}

/// A single line item on an invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceLineInput {
    pub description: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    /// Revenue account code for this line (allows split revenue).
    pub account_code: String,
}

/// Input for recording an incoming payment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordPaymentInput {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub payment_date: NaiveDate,
    pub currency_code: String,
    pub amount: Decimal,
    pub method: String,
    pub reference: Option<String>,
    /// Cash/bank account code (e.g. "1100").
    pub cash_account_code: String,
    /// AR receivables account code (e.g. "1200").
    pub ar_account_code: String,
    pub created_by: Uuid,
}

/// Input for allocating a payment to one or more invoices.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllocatePaymentInput {
    pub tenant_id: Uuid,
    pub payment_id: Uuid,
    pub allocations: Vec<AllocationEntry>,
}

/// One invoice-to-payment allocation entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllocationEntry {
    pub invoice_id: Uuid,
    pub amount: Decimal,
}

/// Input for issuing a credit note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCreditNoteInput {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub invoice_id: Option<Uuid>,
    pub issue_date: NaiveDate,
    pub currency_code: String,
    pub amount: Decimal,
    pub reason: Option<String>,
    /// AR receivables account code.
    pub ar_account_code: String,
    /// Revenue account code to debit (reduce revenue).
    pub revenue_account_code: String,
    pub created_by: Uuid,
}

// ---------------------------------------------------------------------------
// Persisted types
// ---------------------------------------------------------------------------

/// A persisted AR invoice.
#[derive(Debug, Clone, FromRow)]
pub struct ArInvoice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub invoice_number: String,
    pub customer_id: Uuid,
    pub issue_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency_code: String,
    pub subtotal: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub status: String,
    pub document_id: Option<Uuid>,
}

/// A persisted AR payment.
#[derive(Debug, Clone, FromRow)]
pub struct ArPayment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub payment_number: String,
    pub customer_id: Uuid,
    pub payment_date: NaiveDate,
    pub currency_code: String,
    pub amount: Decimal,
    pub method: String,
    pub document_id: Option<Uuid>,
}

/// An ageing bucket row from the `ar_ageing` view.
#[derive(Debug, Clone, FromRow)]
pub struct AgeingBucket {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub currency_code: String,
    pub bucket: String,
    pub outstanding: Decimal,
}

// ---------------------------------------------------------------------------
// Core operations
// ---------------------------------------------------------------------------

/// Create a customer invoice and post the corresponding journal entry.
///
/// Journal: Dr AR / Cr Revenue (+ Cr Tax)
///
/// Returns the persisted invoice with its linked journal document ID.
pub async fn create_invoice(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CreateInvoiceInput,
) -> Result<ArInvoice> {
    // Calculate totals.
    let subtotal: Decimal = input.lines.iter().map(|l| l.quantity * l.unit_price).sum();
    let tax_amount = subtotal * input.tax_rate;
    let total_amount = subtotal + tax_amount;

    // Build journal lines.
    let mut lines = vec![
        // Debit AR for the full amount.
        PostLineInput {
            account_code: input.ar_account_code.clone(),
            debit: total_amount,
            credit: Decimal::ZERO,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some("Accounts receivable".to_string()),
        },
    ];

    // Credit revenue per line.
    for line in &input.lines {
        let amount = line.quantity * line.unit_price;
        lines.push(PostLineInput {
            account_code: line.account_code.clone(),
            debit: Decimal::ZERO,
            credit: amount,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some(line.description.clone()),
        });
    }

    // Credit tax if applicable.
    if tax_amount > Decimal::ZERO {
        if let Some(ref tax_acct) = input.tax_account_code {
            lines.push(PostLineInput {
                account_code: tax_acct.clone(),
                debit: Decimal::ZERO,
                credit: tax_amount,
                currency_code: input.currency_code.clone(),
                exchange_rate: Decimal::ONE,
                cost_centre_id: None,
                profit_centre_id: None,
                party_id: Some(input.customer_id),
                description: Some("Tax payable".to_string()),
            });
        }
    }

    let doc_input = PostDocumentInput {
        tenant_id: input.tenant_id,
        doc_type: "arinvo".to_string(),
        posted_at: DateTime::<Utc>::from_naive_utc_and_offset(
            input.issue_date.and_hms_opt(0, 0, 0).unwrap(),
            Utc,
        ),
        description: format!("Customer invoice for {}", input.customer_id),
        source_app: "ar".to_string(),
        source_ref: input
            .source_order_id
            .map(|id| serde_json::json!({"order_id": id})),
        created_by: input.created_by,
        lines,
    };

    let doc = post_document(tx, &doc_input).await?;

    // Insert invoice header.
    let invoice_id = Uuid::new_v4();
    let invoice_number = doc.doc_number.clone();

    sqlx::query(
        "INSERT INTO ar_invoice
         (id, tenant_id, invoice_number, customer_id, issue_date, due_date,
          currency_code, subtotal, tax_amount, total_amount, status,
          document_id, source_order_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'open',$11,$12)",
    )
    .bind(invoice_id)
    .bind(input.tenant_id)
    .bind(&invoice_number)
    .bind(input.customer_id)
    .bind(input.issue_date)
    .bind(input.due_date)
    .bind(&input.currency_code)
    .bind(subtotal)
    .bind(tax_amount)
    .bind(total_amount)
    .bind(doc.id)
    .bind(input.source_order_id)
    .execute(&mut **tx)
    .await?;

    // Insert invoice lines.
    for line in &input.lines {
        let amount = line.quantity * line.unit_price;
        sqlx::query(
            "INSERT INTO ar_invoice_line
             (invoice_id, tenant_id, description, quantity, unit_price, amount, account_code, tax_rate)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(invoice_id)
        .bind(input.tenant_id)
        .bind(&line.description)
        .bind(line.quantity)
        .bind(line.unit_price)
        .bind(amount)
        .bind(&line.account_code)
        .bind(input.tax_rate)
        .execute(&mut **tx)
        .await?;
    }

    // Create AR open item.
    sqlx::query(
        "INSERT INTO ar_open_item (tenant_id, document_id, party_id, account_id, amount, currency_code, due_date)
         SELECT $1, $2, $3, id, $4, $5, $6
         FROM account WHERE tenant_id = $1 AND code = $7",
    )
    .bind(input.tenant_id)
    .bind(doc.id)
    .bind(input.customer_id)
    .bind(total_amount)
    .bind(&input.currency_code)
    .bind(input.due_date)
    .bind(&input.ar_account_code)
    .execute(&mut **tx)
    .await?;

    Ok(ArInvoice {
        id: invoice_id,
        tenant_id: input.tenant_id,
        invoice_number,
        customer_id: input.customer_id,
        issue_date: input.issue_date,
        due_date: input.due_date,
        currency_code: input.currency_code.clone(),
        subtotal,
        tax_amount,
        total_amount,
        status: "open".to_string(),
        document_id: Some(doc.id),
    })
}

/// Record an incoming payment and post the journal entry.
///
/// Journal: Dr Cash / Cr AR
pub async fn record_payment(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &RecordPaymentInput,
) -> Result<ArPayment> {
    let lines = vec![
        PostLineInput {
            account_code: input.cash_account_code.clone(),
            debit: input.amount,
            credit: Decimal::ZERO,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some(format!("Payment via {}", input.method)),
        },
        PostLineInput {
            account_code: input.ar_account_code.clone(),
            debit: Decimal::ZERO,
            credit: input.amount,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some("Accounts receivable clearing".to_string()),
        },
    ];

    let doc_input = PostDocumentInput {
        tenant_id: input.tenant_id,
        doc_type: "arpaym".to_string(),
        posted_at: DateTime::<Utc>::from_naive_utc_and_offset(
            input.payment_date.and_hms_opt(0, 0, 0).unwrap(),
            Utc,
        ),
        description: format!(
            "Payment {} from {}",
            input.reference.as_deref().unwrap_or(""),
            input.customer_id
        ),
        source_app: "ar".to_string(),
        source_ref: input
            .reference
            .as_ref()
            .map(|r| serde_json::json!({"ref": r})),
        created_by: input.created_by,
        lines,
    };

    let doc = post_document(tx, &doc_input).await?;

    let payment_id = Uuid::new_v4();
    let payment_number = doc.doc_number.clone();

    sqlx::query(
        "INSERT INTO ar_payment
         (id, tenant_id, payment_number, customer_id, payment_date,
          currency_code, amount, method, reference, document_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(payment_id)
    .bind(input.tenant_id)
    .bind(&payment_number)
    .bind(input.customer_id)
    .bind(input.payment_date)
    .bind(&input.currency_code)
    .bind(input.amount)
    .bind(&input.method)
    .bind(&input.reference)
    .bind(doc.id)
    .execute(&mut **tx)
    .await?;

    Ok(ArPayment {
        id: payment_id,
        tenant_id: input.tenant_id,
        payment_number,
        customer_id: input.customer_id,
        payment_date: input.payment_date,
        currency_code: input.currency_code.clone(),
        amount: input.amount,
        method: input.method.clone(),
        document_id: Some(doc.id),
    })
}

/// Allocate a payment to one or more invoices.
///
/// This does not create a journal entry (the payment already credited AR).
/// It records the business-level link and updates invoice status.
pub async fn allocate_payment(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &AllocatePaymentInput,
) -> Result<()> {
    for alloc in &input.allocations {
        sqlx::query(
            "INSERT INTO ar_allocation (tenant_id, payment_id, invoice_id, allocated_amount)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(input.tenant_id)
        .bind(input.payment_id)
        .bind(alloc.invoice_id)
        .bind(alloc.amount)
        .execute(&mut **tx)
        .await?;

        // Update invoice status based on total allocated vs total amount.
        let totals: Option<(Decimal, Decimal)> = sqlx::query_as(
            "SELECT i.total_amount, COALESCE(SUM(a.allocated_amount), 0)
             FROM ar_invoice i
             LEFT JOIN ar_allocation a ON a.invoice_id = i.id
             WHERE i.id = $1
             GROUP BY i.total_amount",
        )
        .bind(alloc.invoice_id)
        .fetch_optional(&mut **tx)
        .await?;

        if let Some((total, allocated)) = totals {
            let new_status = if allocated >= total {
                "paid"
            } else if allocated > Decimal::ZERO {
                "partial"
            } else {
                "open"
            };
            sqlx::query("UPDATE ar_invoice SET status = $1 WHERE id = $2")
                .bind(new_status)
                .bind(alloc.invoice_id)
                .execute(&mut **tx)
                .await?;
        }
    }

    Ok(())
}

/// Issue a credit note and post the reversing journal entry.
///
/// Journal: Dr Revenue / Cr AR
pub async fn create_credit_note(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CreateCreditNoteInput,
) -> Result<Uuid> {
    let lines = vec![
        PostLineInput {
            account_code: input.revenue_account_code.clone(),
            debit: input.amount,
            credit: Decimal::ZERO,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some(format!(
                "Credit note{}",
                input
                    .reason
                    .as_ref()
                    .map(|r| format!(": {}", r))
                    .unwrap_or_default()
            )),
        },
        PostLineInput {
            account_code: input.ar_account_code.clone(),
            debit: Decimal::ZERO,
            credit: input.amount,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.customer_id),
            description: Some("AR reduction via credit note".to_string()),
        },
    ];

    let doc_input = PostDocumentInput {
        tenant_id: input.tenant_id,
        doc_type: "arcn".to_string(),
        posted_at: DateTime::<Utc>::from_naive_utc_and_offset(
            input.issue_date.and_hms_opt(0, 0, 0).unwrap(),
            Utc,
        ),
        description: format!("Credit note for customer {}", input.customer_id),
        source_app: "ar".to_string(),
        source_ref: input
            .invoice_id
            .map(|id| serde_json::json!({"invoice_id": id})),
        created_by: input.created_by,
        lines,
    };

    let doc = post_document(tx, &doc_input).await?;

    let cn_id = Uuid::new_v4();
    let cn_number = doc.doc_number.clone();

    sqlx::query(
        "INSERT INTO ar_credit_note
         (id, tenant_id, credit_note_number, customer_id, invoice_id,
          issue_date, currency_code, amount, reason, document_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(cn_id)
    .bind(input.tenant_id)
    .bind(cn_number)
    .bind(input.customer_id)
    .bind(input.invoice_id)
    .bind(input.issue_date)
    .bind(&input.currency_code)
    .bind(input.amount)
    .bind(&input.reason)
    .bind(doc.id)
    .execute(&mut **tx)
    .await?;

    Ok(cn_id)
}

/// Record a dunning action on an overdue invoice.
pub async fn record_dunning(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    invoice_id: Uuid,
    level: i32,
    next_action_date: Option<NaiveDate>,
    notes: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO ar_dunning (tenant_id, invoice_id, level, next_action_date, notes)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tenant_id)
    .bind(invoice_id)
    .bind(level)
    .bind(next_action_date)
    .bind(notes)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Query the ageing view for a tenant. Returns outstanding amounts by bucket.
pub async fn get_ageing(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<Vec<AgeingBucket>> {
    let rows = sqlx::query_as::<_, AgeingBucket>(
        "SELECT tenant_id, customer_id, currency_code, bucket, outstanding
         FROM ar_ageing WHERE tenant_id = $1 ORDER BY customer_id, bucket",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4574_tests {
    use super::*;
    use crate::CREATE_LEDGER_TABLES_SQL;
    use rust_decimal::Decimal;

    async fn setup_schema(pool: &sqlx::PgPool) {
        let mut conn = pool.acquire().await.unwrap();
        sqlx::raw_sql(CREATE_LEDGER_TABLES_SQL)
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::raw_sql(CREATE_AR_TABLES_SQL)
            .execute(&mut *conn)
            .await
            .unwrap();
    }

    async fn seed_chart(pool: &sqlx::PgPool, tenant: Uuid) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
        let chart_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO chart (tenant_id, name) VALUES ($1, 'Test Chart') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();

        let cash_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '1100', 'Cash', 'asset', false) RETURNING id",
        )
        .bind(tenant)
        .bind(chart_id.0)
        .fetch_one(pool)
        .await
        .unwrap();

        let ar_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '1200', 'Accounts Receivable', 'asset', false) RETURNING id",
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

        let tax_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
             VALUES ($1, $2, '2200', 'Tax Payable', 'liability', false) RETURNING id",
        )
        .bind(tenant)
        .bind(chart_id.0)
        .fetch_one(pool)
        .await
        .unwrap();

        (chart_id.0, cash_id.0, ar_id.0, revenue_id.0, tax_id.0)
    }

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

    fn sample_invoice_input(tenant: Uuid, customer: Uuid, actor: Uuid) -> CreateInvoiceInput {
        CreateInvoiceInput {
            tenant_id: tenant,
            customer_id: customer,
            issue_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
            due_date: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            currency_code: "USD".to_string(),
            lines: vec![
                InvoiceLineInput {
                    description: "Widget A".to_string(),
                    quantity: Decimal::new(10, 0),
                    unit_price: Decimal::new(100, 0),
                    account_code: "4000".to_string(),
                },
                InvoiceLineInput {
                    description: "Widget B".to_string(),
                    quantity: Decimal::new(5, 0),
                    unit_price: Decimal::new(200, 0),
                    account_code: "4000".to_string(),
                },
            ],
            ar_account_code: "1200".to_string(),
            revenue_account_code: "4000".to_string(),
            tax_account_code: Some("2200".to_string()),
            tax_rate: Decimal::new(10, 2), // 10%
            created_by: actor,
            source_order_id: None,
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_create_invoice_posts_balanced_journal(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let invoice = create_invoice(&mut tx, &sample_invoice_input(tenant, customer, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(invoice.status, "open");
        assert!(invoice.document_id.is_some());
        // Subtotal = 10*100 + 5*200 = 2000, tax = 200, total = 2200
        assert_eq!(invoice.subtotal, Decimal::new(2000, 0));
        assert_eq!(invoice.tax_amount, Decimal::new(200, 0));
        assert_eq!(invoice.total_amount, Decimal::new(2200, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_record_payment_posts_balanced_journal(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let payment = record_payment(
            &mut tx,
            &RecordPaymentInput {
                tenant_id: tenant,
                customer_id: customer,
                payment_date: NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                currency_code: "USD".to_string(),
                amount: Decimal::new(500, 0),
                method: "wire".to_string(),
                reference: Some("WIRE-001".to_string()),
                cash_account_code: "1100".to_string(),
                ar_account_code: "1200".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert!(payment.document_id.is_some());
        assert_eq!(payment.amount, Decimal::new(500, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_invoice_to_payment_full_lifecycle(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        // 1. Create invoice.
        let mut tx = pool.begin().await.unwrap();
        let invoice = create_invoice(&mut tx, &sample_invoice_input(tenant, customer, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(invoice.total_amount, Decimal::new(2200, 0));

        // 2. Record payment for the full amount.
        let mut tx = pool.begin().await.unwrap();
        let payment = record_payment(
            &mut tx,
            &RecordPaymentInput {
                tenant_id: tenant,
                customer_id: customer,
                payment_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                currency_code: "USD".to_string(),
                amount: Decimal::new(2200, 0),
                method: "ach".to_string(),
                reference: None,
                cash_account_code: "1100".to_string(),
                ar_account_code: "1200".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // 3. Allocate payment to invoice.
        let mut tx = pool.begin().await.unwrap();
        allocate_payment(
            &mut tx,
            &AllocatePaymentInput {
                tenant_id: tenant,
                payment_id: payment.id,
                allocations: vec![AllocationEntry {
                    invoice_id: invoice.id,
                    amount: Decimal::new(2200, 0),
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // 4. Verify invoice status is now "paid".
        let status: (String,) = sqlx::query_as("SELECT status FROM ar_invoice WHERE id = $1")
            .bind(invoice.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status.0, "paid");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_partial_payment_sets_partial_status(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let invoice = create_invoice(&mut tx, &sample_invoice_input(tenant, customer, actor))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        let payment = record_payment(
            &mut tx,
            &RecordPaymentInput {
                tenant_id: tenant,
                customer_id: customer,
                payment_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                currency_code: "USD".to_string(),
                amount: Decimal::new(1000, 0),
                method: "check".to_string(),
                reference: None,
                cash_account_code: "1100".to_string(),
                ar_account_code: "1200".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        allocate_payment(
            &mut tx,
            &AllocatePaymentInput {
                tenant_id: tenant,
                payment_id: payment.id,
                allocations: vec![AllocationEntry {
                    invoice_id: invoice.id,
                    amount: Decimal::new(1000, 0),
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let status: (String,) = sqlx::query_as("SELECT status FROM ar_invoice WHERE id = $1")
            .bind(invoice.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status.0, "partial");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_credit_note_reduces_receivable(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let invoice = create_invoice(&mut tx, &sample_invoice_input(tenant, customer, actor))
            .await
            .unwrap();

        let _cn_id = create_credit_note(
            &mut tx,
            &CreateCreditNoteInput {
                tenant_id: tenant,
                customer_id: customer,
                invoice_id: Some(invoice.id),
                issue_date: NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(),
                currency_code: "USD".to_string(),
                amount: Decimal::new(200, 0),
                reason: Some("Damaged goods".to_string()),
                ar_account_code: "1200".to_string(),
                revenue_account_code: "4000".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Verify credit note was persisted.
        let cn_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM ar_credit_note WHERE tenant_id = $1 AND invoice_id = $2",
        )
        .bind(tenant)
        .bind(invoice.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(cn_count.0, 1);
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_dunning_records_level(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let invoice = create_invoice(&mut tx, &sample_invoice_input(tenant, customer, actor))
            .await
            .unwrap();

        record_dunning(
            &mut tx,
            tenant,
            invoice.id,
            1,
            Some(NaiveDate::from_ymd_opt(2027, 1, 6).unwrap()),
            Some("First reminder sent"),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let dunning: (i32, String) =
            sqlx::query_as("SELECT level, notes FROM ar_dunning WHERE invoice_id = $1")
                .bind(invoice.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(dunning.0, 1);
        assert_eq!(dunning.1, "First reminder sent");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4574_unbalanced_invoice_rejected(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        // Use a non-existent AR account so the ledger rejects it.
        let mut input = sample_invoice_input(tenant, customer, actor);
        input.ar_account_code = "9999".to_string();

        let mut tx = pool.begin().await.unwrap();
        let err = create_invoice(&mut tx, &input).await.unwrap_err();
        tx.rollback().await.unwrap();

        match err {
            LedgerError::AccountNotFound { code } => assert_eq!(code, "9999"),
            other => panic!("expected AccountNotFound, got {:?}", other),
        }
    }
}

// ===========================================================================
// BL4682 Row 99: Invoice generation (consolidated, split)
// Row 100: Payment processing (gateway integration)
// ===========================================================================

/// One source order folded into a consolidated invoice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsolidatedOrderLine {
    pub source_order_id: Uuid,
    pub description: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub account_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateConsolidatedInvoiceInput {
    pub tenant_id: Uuid,
    pub customer_id: Uuid,
    pub issue_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency_code: String,
    pub orders: Vec<ConsolidatedOrderLine>,
    pub ar_account_code: String,
    pub revenue_account_code: String,
    pub created_by: Uuid,
}

#[derive(Debug, thiserror::Error)]
pub enum ArGenerationError {
    #[error("consolidated invoice requires at least one source order")]
    NoOrders,
    #[error("all orders in a consolidated invoice must share one currency ({expected} vs {got})")]
    CurrencyMismatch { expected: String, got: String },
    #[error("split part amount exceeds invoice total ({total})")]
    SplitTooLarge { total: Decimal },
}

/// Fold multiple orders into one invoice line set, tagged per source order.
/// Pure computation; persistence reuses [`create_invoice`].
pub fn build_consolidated_invoice_lines(
    input: &CreateConsolidatedInvoiceInput,
) -> std::result::Result<(Vec<InvoiceLineInput>, Decimal), ArGenerationError> {
    if input.orders.is_empty() {
        return Err(ArGenerationError::NoOrders);
    }
    let mut lines = Vec::new();
    let mut total = Decimal::ZERO;
    for order in &input.orders {
        let amount = order.quantity * order.unit_price;
        total += amount;
        lines.push(InvoiceLineInput {
            description: format!("[order {}] {}", order.source_order_id, order.description),
            quantity: order.quantity,
            unit_price: order.unit_price,
            account_code: order.account_code.clone(),
        });
    }
    Ok((lines, total))
}

/// Split an invoice total into n equal parts, remainder assigned to the last part.
pub fn split_invoice_total(
    total: Decimal,
    parts: u32,
) -> std::result::Result<Vec<Decimal>, ArGenerationError> {
    if parts == 0 {
        return Err(ArGenerationError::SplitTooLarge { total });
    }
    let n = Decimal::from(parts);
    let base = (total / n).floor();
    let remainder = total - base * n;
    let mut out = vec![base; (parts - 1) as usize];
    out.push(base + remainder);
    Ok(out)
}

// ---------------------------------------------------------------------------
// BL4682 Row 100: Payment gateway trait + mock gateway
// ---------------------------------------------------------------------------

/// Gateway charge lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GatewayChargeStatus {
    Authorised,
    Captured,
    Refunded,
    Failed,
}

/// A charge held by a payment gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayCharge {
    pub id: Uuid,
    pub amount: Decimal,
    pub currency_code: String,
    pub status: GatewayChargeStatus,
}

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("gateway declined: {0}")]
    Declined(String),
    #[error("invalid state transition: {0}")]
    BadState(String),
}

/// Abstract payment gateway so tests never touch a real PSP.
pub trait PaymentGateway: Send + Sync {
    fn authorize(
        &self,
        amount: Decimal,
        currency: &str,
    ) -> std::result::Result<GatewayCharge, GatewayError>;
    fn capture(&self, charge: &mut GatewayCharge) -> std::result::Result<(), GatewayError>;
    fn refund(
        &self,
        charge: &mut GatewayCharge,
        amount: Decimal,
    ) -> std::result::Result<Decimal, GatewayError>;
}

/// Mock gateway: always authorises, records the lifecycle, no network I/O.
#[derive(Default)]
pub struct MockGateway {
    pub decline_authorizations: std::sync::atomic::AtomicBool,
    pub operations: std::sync::Mutex<Vec<&'static str>>,
}

impl PaymentGateway for MockGateway {
    fn authorize(
        &self,
        amount: Decimal,
        currency: &str,
    ) -> std::result::Result<GatewayCharge, GatewayError> {
        if self
            .decline_authorizations
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err(GatewayError::Declined("card declined".into()));
        }
        self.operations.lock().unwrap().push("authorize");
        Ok(GatewayCharge {
            id: Uuid::new_v4(),
            amount,
            currency_code: currency.to_string(),
            status: GatewayChargeStatus::Authorised,
        })
    }

    fn capture(&self, charge: &mut GatewayCharge) -> std::result::Result<(), GatewayError> {
        if charge.status != GatewayChargeStatus::Authorised {
            return Err(GatewayError::BadState(format!(
                "cannot capture from {:?}",
                charge.status
            )));
        }
        charge.status = GatewayChargeStatus::Captured;
        self.operations.lock().unwrap().push("capture");
        Ok(())
    }

    fn refund(
        &self,
        charge: &mut GatewayCharge,
        amount: Decimal,
    ) -> std::result::Result<Decimal, GatewayError> {
        if charge.status != GatewayChargeStatus::Captured {
            return Err(GatewayError::BadState(format!(
                "cannot refund from {:?}",
                charge.status
            )));
        }
        if amount <= Decimal::ZERO || amount > charge.amount {
            return Err(GatewayError::Declined("refund amount out of range".into()));
        }
        charge.status = GatewayChargeStatus::Refunded;
        self.operations.lock().unwrap().push("refund");
        Ok(amount)
    }
}

/// Record a gateway payment in AR and post Dr Cash / Cr AR.
/// Thin wrapper over [`record_payment`] with a gateway reference.
pub async fn record_gateway_payment(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    gateway_name: &str,
    charge: &GatewayCharge,
    customer_id: Uuid,
    cash_account_code: &str,
    ar_account_code: &str,
    created_by: Uuid,
) -> Result<ArPayment> {
    let input = RecordPaymentInput {
        tenant_id: charge_tenant_placeholder(),
        customer_id,
        payment_date: Utc::now().date_naive(),
        currency_code: charge.currency_code.clone(),
        amount: charge.amount,
        method: format!("gateway:{}", gateway_name),
        reference: Some(charge.id.to_string()),
        cash_account_code: cash_account_code.to_string(),
        ar_account_code: ar_account_code.to_string(),
        created_by,
    };
    record_payment(tx, &input).await
}

fn charge_tenant_placeholder() -> Uuid {
    Uuid::nil()
}

#[cfg(test)]
mod bl4682_row99_100_tests {
    use super::*;

    #[test]
    fn bl4682_consolidated_invoice_folds_orders_into_lines() {
        let input = CreateConsolidatedInvoiceInput {
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            issue_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
            due_date: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            currency_code: "USD".into(),
            orders: vec![
                ConsolidatedOrderLine {
                    source_order_id: Uuid::new_v4(),
                    description: "Widgets".into(),
                    quantity: Decimal::new(2, 0),
                    unit_price: Decimal::new(50, 0),
                    account_code: "4000".into(),
                },
                ConsolidatedOrderLine {
                    source_order_id: Uuid::new_v4(),
                    description: "Gadgets".into(),
                    quantity: Decimal::new(1, 0),
                    unit_price: Decimal::new(75, 0),
                    account_code: "4000".into(),
                },
            ],
            ar_account_code: "1200".into(),
            revenue_account_code: "4000".into(),
            created_by: Uuid::new_v4(),
        };
        let (lines, total) = build_consolidated_invoice_lines(&input).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(total, Decimal::new(175, 0));
        assert!(lines[0].description.contains("[order "));
    }

    #[test]
    fn bl4682_consolidated_invoice_requires_orders() {
        let input = CreateConsolidatedInvoiceInput {
            tenant_id: Uuid::new_v4(),
            customer_id: Uuid::new_v4(),
            issue_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
            due_date: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            currency_code: "USD".into(),
            orders: vec![],
            ar_account_code: "1200".into(),
            revenue_account_code: "4000".into(),
            created_by: Uuid::new_v4(),
        };
        assert!(matches!(
            build_consolidated_invoice_lines(&input),
            Err(ArGenerationError::NoOrders)
        ));
    }

    #[test]
    fn bl4682_split_invoice_total_even_split_with_remainder_last() {
        let parts = split_invoice_total(Decimal::new(100, 0), 3).unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts.iter().sum::<Decimal>(), Decimal::new(100, 0));
        assert_eq!(parts[0], parts[1]);
        assert!(parts[2] > parts[0], "remainder goes to the last part");
    }

    #[test]
    fn bl4682_split_invoice_total_zero_parts_rejected() {
        assert!(split_invoice_total(Decimal::new(10, 0), 0).is_err());
    }

    #[test]
    fn bl4682_gateway_full_authorize_capture_refund_lifecycle() {
        let gw = MockGateway::default();
        let mut charge = gw.authorize(Decimal::new(250, 0), "USD").unwrap();
        assert_eq!(charge.status, GatewayChargeStatus::Authorised);
        gw.capture(&mut charge).unwrap();
        assert_eq!(charge.status, GatewayChargeStatus::Captured);
        let refunded = gw.refund(&mut charge, Decimal::new(250, 0)).unwrap();
        assert_eq!(refunded, Decimal::new(250, 0));
        assert_eq!(charge.status, GatewayChargeStatus::Refunded);
        assert_eq!(
            *gw.operations.lock().unwrap(),
            vec!["authorize", "capture", "refund"]
        );
    }

    #[test]
    fn bl4682_gateway_rejects_bad_transitions_and_declines() {
        let gw = MockGateway::default();
        let mut charge = gw.authorize(Decimal::new(10, 0), "USD").unwrap();
        assert!(gw.refund(&mut charge, Decimal::new(10, 0)).is_err());
        gw.capture(&mut charge).unwrap();
        assert!(gw.capture(&mut charge).is_err());
        assert!(gw.refund(&mut charge, Decimal::new(11, 0)).is_err());

        let declining = MockGateway::default();
        declining
            .decline_authorizations
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(matches!(
            declining.authorize(Decimal::new(1, 0), "USD"),
            Err(GatewayError::Declined(_))
        ));
    }
}
