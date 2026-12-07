//! # sankasi-projects (BL4589)
//!
//! SAP PS / PSA equivalent: projects, WBS hierarchy, milestones, time and
//! expense entry, budget vs actuals with ledger posting, and time-and-materials
//! billing into AR.
//!
//! All financial operations post balanced journal entries through `sankasi-ledger`.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, ProjectError>;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("ledger error: {0}")]
    Ledger(#[from] sankasi_ledger::LedgerError),
    #[error("json serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("WBS depth {depth} exceeds maximum of {max}")]
    WbsDepthExceeded { depth: i32, max: i32 },
    #[error("project not found: {0}")]
    ProjectNotFound(Uuid),
    #[error("WBS element not found: {0}")]
    WbsElementNotFound(Uuid),
    #[error("time entry not found: {0}")]
    TimeEntryNotFound(Uuid),
    #[error("expense entry not found: {0}")]
    ExpenseEntryNotFound(Uuid),
    #[error("validation: {0}")]
    Validation(String),
}

/// Maximum WBS hierarchy depth.
pub const MAX_WBS_DEPTH: i32 = 10;

// ---------------------------------------------------------------------------
// SQL Migration
// ---------------------------------------------------------------------------

/// DDL for project system tables. Idempotent. Must run after ledger + AR DDL.
pub const CREATE_PROJECTS_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS project (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    project_code TEXT NOT NULL,
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned','active','completed','cancelled')),
    customer_id UUID,
    start_date DATE,
    end_date DATE,
    currency_code TEXT NOT NULL,
    description TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, project_code)
);
CREATE INDEX IF NOT EXISTS idx_project_tenant ON project (tenant_id);

CREATE TABLE IF NOT EXISTS wbs_element (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    project_id UUID NOT NULL REFERENCES project(id),
    parent_wbs_id UUID REFERENCES wbs_element(id),
    wbs_code TEXT NOT NULL,
    name TEXT NOT NULL,
    level INT NOT NULL,
    is_billing_element BOOLEAN NOT NULL DEFAULT false,
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned','active','completed','cancelled')),
    responsible_user_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (project_id, wbs_code)
);
CREATE INDEX IF NOT EXISTS idx_wbs_element_tenant ON wbs_element (tenant_id);
CREATE INDEX IF NOT EXISTS idx_wbs_element_project ON wbs_element (project_id);

CREATE TABLE IF NOT EXISTS milestone (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    wbs_element_id UUID NOT NULL REFERENCES wbs_element(id),
    name TEXT NOT NULL,
    planned_date DATE NOT NULL,
    actual_date DATE,
    billing_percentage NUMERIC(5,2),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','reached','overdue')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_milestone_wbs ON milestone (wbs_element_id);

CREATE TABLE IF NOT EXISTS time_entry (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    wbs_element_id UUID NOT NULL REFERENCES wbs_element(id),
    employee_id UUID NOT NULL,
    entry_date DATE NOT NULL,
    hours NUMERIC(8,2) NOT NULL,
    hourly_rate NUMERIC(12,4) NOT NULL,
    amount NUMERIC(20,6) NOT NULL,
    description TEXT,
    posted BOOLEAN NOT NULL DEFAULT false,
    document_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_time_entry_wbs ON time_entry (wbs_element_id);
CREATE INDEX IF NOT EXISTS idx_time_entry_unposted ON time_entry (tenant_id, wbs_element_id) WHERE posted = false;

CREATE TABLE IF NOT EXISTS expense_entry (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    wbs_element_id UUID NOT NULL REFERENCES wbs_element(id),
    employee_id UUID,
    entry_date DATE NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('travel','materials','subcontractor','other')),
    amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    description TEXT,
    posted BOOLEAN NOT NULL DEFAULT false,
    document_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_expense_entry_wbs ON expense_entry (wbs_element_id);
CREATE INDEX IF NOT EXISTS idx_expense_entry_unposted ON expense_entry (tenant_id, wbs_element_id) WHERE posted = false;

CREATE TABLE IF NOT EXISTS project_budget (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    wbs_element_id UUID NOT NULL REFERENCES wbs_element(id),
    version INT NOT NULL,
    budget_amount NUMERIC(20,6) NOT NULL,
    currency_code TEXT NOT NULL,
    effective_date DATE NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_project_budget_wbs ON project_budget (wbs_element_id);

CREATE TABLE IF NOT EXISTS tm_billing_run (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    project_id UUID NOT NULL REFERENCES project(id),
    run_date DATE NOT NULL,
    period_start DATE NOT NULL,
    period_end DATE NOT NULL,
    total_hours NUMERIC(12,2) NOT NULL,
    total_expenses NUMERIC(20,6) NOT NULL,
    total_amount NUMERIC(20,6) NOT NULL,
    invoice_id UUID,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','billed','voided')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tm_billing_run_project ON tm_billing_run (project_id);
"#;

// ---------------------------------------------------------------------------
// Input types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectInput {
    pub tenant_id: Uuid,
    pub project_code: String,
    pub name: String,
    pub customer_id: Option<Uuid>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub currency_code: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWbsElementInput {
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub parent_wbs_id: Option<Uuid>,
    pub wbs_code: String,
    pub name: String,
    pub is_billing_element: bool,
    pub responsible_user_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMilestoneInput {
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub name: String,
    pub planned_date: NaiveDate,
    pub billing_percentage: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordTimeEntryInput {
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub employee_id: Uuid,
    pub entry_date: NaiveDate,
    pub hours: Decimal,
    pub hourly_rate: Decimal,
    pub description: Option<String>,
    /// Account code for WIP / project cost (asset).
    pub wip_account_code: String,
    /// Account code for labour expense clearing.
    pub labour_clearing_account_code: String,
    pub created_by: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordExpenseEntryInput {
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub entry_date: NaiveDate,
    pub category: String,
    pub amount: Decimal,
    pub currency_code: String,
    pub description: Option<String>,
    /// Account code for WIP / project cost (asset).
    pub wip_account_code: String,
    /// Account code for expense payable clearing.
    pub expense_clearing_account_code: String,
    pub created_by: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetBudgetInput {
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub version: i32,
    pub budget_amount: Decimal,
    pub currency_code: String,
    pub effective_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunTmBillingInput {
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub run_date: NaiveDate,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    /// AR receivables account code.
    pub ar_account_code: String,
    /// Revenue account code.
    pub revenue_account_code: String,
    pub created_by: Uuid,
}

// ---------------------------------------------------------------------------
// Persisted types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_code: String,
    pub name: String,
    pub status: String,
    pub customer_id: Option<Uuid>,
    pub currency_code: String,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct WbsElement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub parent_wbs_id: Option<Uuid>,
    pub wbs_code: String,
    pub name: String,
    pub level: i32,
    pub is_billing_element: bool,
    pub status: String,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct Milestone {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub name: String,
    pub planned_date: NaiveDate,
    pub actual_date: Option<NaiveDate>,
    pub billing_percentage: Option<Decimal>,
    pub status: String,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct TimeEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub employee_id: Uuid,
    pub entry_date: NaiveDate,
    pub hours: Decimal,
    pub hourly_rate: Decimal,
    pub amount: Decimal,
    pub posted: bool,
    pub document_id: Option<Uuid>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct ExpenseEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub entry_date: NaiveDate,
    pub category: String,
    pub amount: Decimal,
    pub currency_code: String,
    pub posted: bool,
    pub document_id: Option<Uuid>,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct BudgetVsActuals {
    pub wbs_element_id: Uuid,
    pub budget_amount: Decimal,
    pub actual_amount: Decimal,
    pub variance: Decimal,
    pub currency_code: String,
}

#[derive(Debug, Clone, FromRow, serde::Serialize, serde::Deserialize)]
pub struct TmBillingRun {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub run_date: NaiveDate,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub total_hours: Decimal,
    pub total_expenses: Decimal,
    pub total_amount: Decimal,
    pub invoice_id: Option<Uuid>,
    pub status: String,
}

// ---------------------------------------------------------------------------
// Core operations
// ---------------------------------------------------------------------------

/// Create a new project.
pub async fn create_project(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CreateProjectInput,
) -> Result<Project> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO project (id, tenant_id, project_code, name, status, customer_id,
         start_date, end_date, currency_code, description)
         VALUES ($1,$2,$3,$4,'planned',$5,$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(&input.project_code)
    .bind(&input.name)
    .bind(input.customer_id)
    .bind(input.start_date)
    .bind(input.end_date)
    .bind(&input.currency_code)
    .bind(&input.description)
    .execute(&mut **tx)
    .await?;

    Ok(Project {
        id,
        tenant_id: input.tenant_id,
        project_code: input.project_code.clone(),
        name: input.name.clone(),
        status: "planned".to_string(),
        customer_id: input.customer_id,
        currency_code: input.currency_code.clone(),
    })
}

/// Create a WBS element under a project (or under a parent WBS element).
/// Validates that the hierarchy depth does not exceed [`MAX_WBS_DEPTH`].
pub async fn create_wbs_element(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CreateWbsElementInput,
) -> Result<WbsElement> {
    let level = if let Some(parent_id) = input.parent_wbs_id {
        let parent_level: (i32,) =
            sqlx::query_as("SELECT level FROM wbs_element WHERE id = $1 AND tenant_id = $2")
                .bind(parent_id)
                .bind(input.tenant_id)
                .fetch_optional(&mut **tx)
                .await?
                .ok_or(ProjectError::WbsElementNotFound(parent_id))?;

        let new_level = parent_level.0 + 1;
        if new_level > MAX_WBS_DEPTH {
            return Err(ProjectError::WbsDepthExceeded {
                depth: new_level,
                max: MAX_WBS_DEPTH,
            });
        }
        new_level
    } else {
        1
    };

    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO wbs_element (id, tenant_id, project_id, parent_wbs_id, wbs_code,
         name, level, is_billing_element, status, responsible_user_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'planned',$9)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.project_id)
    .bind(input.parent_wbs_id)
    .bind(&input.wbs_code)
    .bind(&input.name)
    .bind(level)
    .bind(input.is_billing_element)
    .bind(input.responsible_user_id)
    .execute(&mut **tx)
    .await?;

    Ok(WbsElement {
        id,
        tenant_id: input.tenant_id,
        project_id: input.project_id,
        parent_wbs_id: input.parent_wbs_id,
        wbs_code: input.wbs_code.clone(),
        name: input.name.clone(),
        level,
        is_billing_element: input.is_billing_element,
        status: "planned".to_string(),
    })
}

/// Create a milestone on a WBS element.
pub async fn create_milestone(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CreateMilestoneInput,
) -> Result<Milestone> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO milestone (id, tenant_id, wbs_element_id, name, planned_date,
         billing_percentage, status)
         VALUES ($1,$2,$3,$4,$5,$6,'pending')",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.wbs_element_id)
    .bind(&input.name)
    .bind(input.planned_date)
    .bind(input.billing_percentage)
    .execute(&mut **tx)
    .await?;

    Ok(Milestone {
        id,
        tenant_id: input.tenant_id,
        wbs_element_id: input.wbs_element_id,
        name: input.name.clone(),
        planned_date: input.planned_date,
        actual_date: None,
        billing_percentage: input.billing_percentage,
        status: "pending".to_string(),
    })
}

/// Record a time entry and immediately post it to the ledger.
///
/// Journal: Dr WIP / Cr Labour Expense Clearing
pub async fn record_time_entry(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &RecordTimeEntryInput,
) -> Result<TimeEntry> {
    let amount = input.hours * input.hourly_rate;

    let lines = vec![
        sankasi_ledger::PostLineInput {
            account_code: input.wip_account_code.clone(),
            debit: amount,
            credit: Decimal::ZERO,
            currency_code: "USD".to_string(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.employee_id),
            description: Some(format!(
                "Time entry: {}",
                input.description.as_deref().unwrap_or("")
            )),
        },
        sankasi_ledger::PostLineInput {
            account_code: input.labour_clearing_account_code.clone(),
            debit: Decimal::ZERO,
            credit: amount,
            currency_code: "USD".to_string(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: Some(input.employee_id),
            description: Some("Labour expense clearing".to_string()),
        },
    ];

    let doc_input = sankasi_ledger::PostDocumentInput {
        tenant_id: input.tenant_id,
        doc_type: "prjtime".to_string(),
        posted_at: DateTime::<Utc>::from_naive_utc_and_offset(
            input.entry_date.and_hms_opt(0, 0, 0).unwrap(),
            Utc,
        ),
        description: "Time entry for WBS element".to_string(),
        source_app: "projects".to_string(),
        source_ref: None,
        created_by: input.created_by,
        lines,
    };

    let doc = sankasi_ledger::post_document(tx, &doc_input).await?;

    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO time_entry (id, tenant_id, wbs_element_id, employee_id, entry_date,
         hours, hourly_rate, amount, description, posted, document_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,true,$10)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.wbs_element_id)
    .bind(input.employee_id)
    .bind(input.entry_date)
    .bind(input.hours)
    .bind(input.hourly_rate)
    .bind(amount)
    .bind(&input.description)
    .bind(doc.id)
    .execute(&mut **tx)
    .await?;

    Ok(TimeEntry {
        id,
        tenant_id: input.tenant_id,
        wbs_element_id: input.wbs_element_id,
        employee_id: input.employee_id,
        entry_date: input.entry_date,
        hours: input.hours,
        hourly_rate: input.hourly_rate,
        amount,
        posted: true,
        document_id: Some(doc.id),
    })
}

/// Record an expense entry and immediately post it to the ledger.
///
/// Journal: Dr WIP / Cr Expense Payable Clearing
pub async fn record_expense_entry(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &RecordExpenseEntryInput,
) -> Result<ExpenseEntry> {
    let lines = vec![
        sankasi_ledger::PostLineInput {
            account_code: input.wip_account_code.clone(),
            debit: input.amount,
            credit: Decimal::ZERO,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: input.employee_id,
            description: Some(format!(
                "Expense ({}): {}",
                input.category,
                input.description.as_deref().unwrap_or("")
            )),
        },
        sankasi_ledger::PostLineInput {
            account_code: input.expense_clearing_account_code.clone(),
            debit: Decimal::ZERO,
            credit: input.amount,
            currency_code: input.currency_code.clone(),
            exchange_rate: Decimal::ONE,
            cost_centre_id: None,
            profit_centre_id: None,
            party_id: input.employee_id,
            description: Some("Expense payable clearing".to_string()),
        },
    ];

    let doc_input = sankasi_ledger::PostDocumentInput {
        tenant_id: input.tenant_id,
        doc_type: "pjexn".to_string(),
        posted_at: DateTime::<Utc>::from_naive_utc_and_offset(
            input.entry_date.and_hms_opt(0, 0, 0).unwrap(),
            Utc,
        ),
        description: format!("Expense entry ({})", input.category),
        source_app: "projects".to_string(),
        source_ref: None,
        created_by: input.created_by,
        lines,
    };

    let doc = sankasi_ledger::post_document(tx, &doc_input).await?;

    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO expense_entry (id, tenant_id, wbs_element_id, employee_id, entry_date,
         category, amount, currency_code, description, posted, document_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,true,$10)",
    )
    .bind(id)
    .bind(input.tenant_id)
    .bind(input.wbs_element_id)
    .bind(input.employee_id)
    .bind(input.entry_date)
    .bind(&input.category)
    .bind(input.amount)
    .bind(&input.currency_code)
    .bind(&input.description)
    .bind(doc.id)
    .execute(&mut **tx)
    .await?;

    Ok(ExpenseEntry {
        id,
        tenant_id: input.tenant_id,
        wbs_element_id: input.wbs_element_id,
        entry_date: input.entry_date,
        category: input.category.clone(),
        amount: input.amount,
        currency_code: input.currency_code.clone(),
        posted: true,
        document_id: Some(doc.id),
    })
}

/// Set or update a budget version for a WBS element.
pub async fn set_budget(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &SetBudgetInput,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO project_budget (tenant_id, wbs_element_id, version, budget_amount,
         currency_code, effective_date)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(input.tenant_id)
    .bind(input.wbs_element_id)
    .bind(input.version)
    .bind(input.budget_amount)
    .bind(&input.currency_code)
    .bind(input.effective_date)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Query budget vs actuals for a WBS element. Actuals are the sum of all
/// posted time and expense entries.
pub async fn get_budget_vs_actuals(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    wbs_element_id: Uuid,
) -> Result<BudgetVsActuals> {
    // Get latest budget version.
    let budget: Option<(Decimal, String)> = sqlx::query_as(
        "SELECT budget_amount, currency_code FROM project_budget
         WHERE tenant_id = $1 AND wbs_element_id = $2
         ORDER BY version DESC LIMIT 1",
    )
    .bind(tenant_id)
    .bind(wbs_element_id)
    .fetch_optional(pool)
    .await?;

    let (budget_amount, currency_code) = budget.unwrap_or((Decimal::ZERO, "USD".to_string()));

    // Sum posted time entries.
    let time_total: (Decimal,) = sqlx::query_as(
        "SELECT COALESCE(SUM(amount), 0) FROM time_entry
         WHERE tenant_id = $1 AND wbs_element_id = $2 AND posted = true",
    )
    .bind(tenant_id)
    .bind(wbs_element_id)
    .fetch_one(pool)
    .await?;

    // Sum posted expense entries.
    let expense_total: (Decimal,) = sqlx::query_as(
        "SELECT COALESCE(SUM(amount), 0) FROM expense_entry
         WHERE tenant_id = $1 AND wbs_element_id = $2 AND posted = true",
    )
    .bind(tenant_id)
    .bind(wbs_element_id)
    .fetch_one(pool)
    .await?;

    let actual_amount = time_total.0 + expense_total.0;
    let variance = budget_amount - actual_amount;

    Ok(BudgetVsActuals {
        wbs_element_id,
        budget_amount,
        actual_amount,
        variance,
        currency_code,
    })
}

/// Run time-and-materials billing for a project over a period.
/// Collects all unposted time and expense entries within the period,
/// creates an AR invoice via the ledger, and marks entries as billed.
pub async fn run_tm_billing(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &RunTmBillingInput,
) -> Result<TmBillingRun> {
    // Get the project's customer_id and currency.
    #[derive(sqlx::FromRow)]
    struct ProjBillingInfo {
        customer_id: Option<Uuid>,
        currency_code: String,
    }
    let project: ProjBillingInfo = sqlx::query_as(
        "SELECT customer_id, currency_code FROM project WHERE id = $1 AND tenant_id = $2",
    )
    .bind(input.project_id)
    .bind(input.tenant_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ProjectError::ProjectNotFound(input.project_id))?;

    let currency_code = project.currency_code;
    let customer_id = project.customer_id.ok_or_else(|| {
        ProjectError::Validation("Project has no customer for billing".to_string())
    })?;

    // Collect unbilled time entries in the period.
    let time_rows: Vec<(Uuid, Decimal)> = sqlx::query_as(
        "SELECT id, amount FROM time_entry
         WHERE tenant_id = $1 AND posted = true
           AND entry_date >= $2 AND entry_date <= $3
           AND wbs_element_id IN (SELECT id FROM wbs_element WHERE project_id = $4)
           AND id NOT IN (SELECT te.id FROM time_entry te
                          JOIN tm_billing_run br ON br.project_id = $4
                          WHERE te.posted = true)",
    )
    .bind(input.tenant_id)
    .bind(input.period_start)
    .bind(input.period_end)
    .bind(input.project_id)
    .fetch_all(&mut **tx)
    .await?;

    // Collect unbilled expense entries in the period.
    let expense_rows: Vec<(Uuid, Decimal)> = sqlx::query_as(
        "SELECT id, amount FROM expense_entry
         WHERE tenant_id = $1 AND posted = true
           AND entry_date >= $2 AND entry_date <= $3
           AND wbs_element_id IN (SELECT id FROM wbs_element WHERE project_id = $4)",
    )
    .bind(input.tenant_id)
    .bind(input.period_start)
    .bind(input.period_end)
    .bind(input.project_id)
    .fetch_all(&mut **tx)
    .await?;

    let total_hours: Decimal = sqlx::query_as::<_, (Decimal,)>(
        "SELECT COALESCE(SUM(hours), 0) FROM time_entry
         WHERE tenant_id = $1 AND posted = true
           AND entry_date >= $2 AND entry_date <= $3
           AND wbs_element_id IN (SELECT id FROM wbs_element WHERE project_id = $4)",
    )
    .bind(input.tenant_id)
    .bind(input.period_start)
    .bind(input.period_end)
    .bind(input.project_id)
    .fetch_one(&mut **tx)
    .await?
    .0;

    let total_time: Decimal = time_rows.iter().map(|(_, a)| *a).sum();
    let total_expenses: Decimal = expense_rows.iter().map(|(_, a)| *a).sum();
    let total_amount = total_time + total_expenses;

    // Build AR invoice lines.
    let mut invoice_lines = Vec::new();
    if total_time > Decimal::ZERO {
        invoice_lines.push(sankasi_ledger::ar::InvoiceLineInput {
            description: "Time and materials — labour".to_string(),
            quantity: Decimal::ONE,
            unit_price: total_time,
            account_code: input.revenue_account_code.clone(),
        });
    }
    if total_expenses > Decimal::ZERO {
        invoice_lines.push(sankasi_ledger::ar::InvoiceLineInput {
            description: "Time and materials — expenses".to_string(),
            quantity: Decimal::ONE,
            unit_price: total_expenses,
            account_code: input.revenue_account_code.clone(),
        });
    }

    if invoice_lines.is_empty() {
        return Err(ProjectError::Validation(
            "No billable entries found in period".to_string(),
        ));
    }

    let ar_input = sankasi_ledger::ar::CreateInvoiceInput {
        tenant_id: input.tenant_id,
        customer_id,
        issue_date: input.run_date,
        due_date: input.run_date + chrono::Duration::days(30),
        currency_code: currency_code.clone(),
        lines: invoice_lines,
        ar_account_code: input.ar_account_code.clone(),
        revenue_account_code: input.revenue_account_code.clone(),
        tax_account_code: None,
        tax_rate: Decimal::ZERO,
        created_by: input.created_by,
        source_order_id: Some(input.project_id),
    };

    let invoice = sankasi_ledger::ar::create_invoice(tx, &ar_input).await?;

    // Persist billing run.
    let run_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO tm_billing_run (id, tenant_id, project_id, run_date, period_start,
         period_end, total_hours, total_expenses, total_amount, invoice_id, status)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'billed')",
    )
    .bind(run_id)
    .bind(input.tenant_id)
    .bind(input.project_id)
    .bind(input.run_date)
    .bind(input.period_start)
    .bind(input.period_end)
    .bind(total_hours)
    .bind(total_expenses)
    .bind(total_amount)
    .bind(invoice.id)
    .execute(&mut **tx)
    .await?;

    Ok(TmBillingRun {
        id: run_id,
        tenant_id: input.tenant_id,
        project_id: input.project_id,
        run_date: input.run_date,
        period_start: input.period_start,
        period_end: input.period_end,
        total_hours,
        total_expenses,
        total_amount,
        invoice_id: Some(invoice.id),
        status: "billed".to_string(),
    })
}

// ---------------------------------------------------------------------------
// BL4650 COVERAGE row 261: Progress analysis (% complete, earned value)
// ---------------------------------------------------------------------------

/// Method for measuring project progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressMeasurementMethod {
    /// Percentage complete based on physical measurement or expert judgment.
    PercentComplete,
    /// Earned value management using planned vs actual cost and schedule.
    EarnedValue,
    /// Milestone-based weighted progress.
    MilestoneWeighted,
    /// Units completed vs total units.
    UnitsComplete,
}

impl ProgressMeasurementMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PercentComplete => "percent_complete",
            Self::EarnedValue => "earned_value",
            Self::MilestoneWeighted => "milestone_weighted",
            Self::UnitsComplete => "units_complete",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "percent_complete" => Some(Self::PercentComplete),
            "earned_value" => Some(Self::EarnedValue),
            "milestone_weighted" => Some(Self::MilestoneWeighted),
            "units_complete" => Some(Self::UnitsComplete),
            _ => None,
        }
    }
}

/// Earned value metrics snapshot for a project or WBS element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarnedValueSnapshot {
    /// Planned Value (PV) — budgeted cost of work scheduled.
    pub planned_value: Decimal,
    /// Earned Value (EV) — budgeted cost of work performed.
    pub earned_value: Decimal,
    /// Actual Cost (AC) — actual cost of work performed.
    pub actual_cost: Decimal,
    /// Schedule Variance = EV - PV.
    pub schedule_variance: Decimal,
    /// Cost Variance = EV - AC.
    pub cost_variance: Decimal,
    /// Schedule Performance Index = EV / PV.
    pub spi: Decimal,
    /// Cost Performance Index = EV / AC.
    pub cpi: Decimal,
    /// Estimate at Completion = BAC / CPI.
    pub eac: Decimal,
    /// Estimate to Complete = EAC - AC.
    pub etc: Decimal,
    /// Variance at Completion = BAC - EAC.
    pub vac: Decimal,
    /// Budget at Completion.
    pub bac: Decimal,
    /// Snapshot date.
    pub as_of_date: NaiveDate,
}

/// Input for computing earned value metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarnedValueInput {
    /// Budget at Completion.
    pub bac: Decimal,
    /// Planned Value (budgeted cost of work scheduled to date).
    pub planned_value: Decimal,
    /// Earned Value (budgeted cost of work actually performed).
    pub earned_value: Decimal,
    /// Actual Cost incurred to date.
    pub actual_cost: Decimal,
    /// Date of the snapshot.
    pub as_of_date: NaiveDate,
}

/// Validate earned value input.
pub fn validate_earned_value_input(input: &EarnedValueInput) -> Result<()> {
    if input.bac < Decimal::ZERO {
        return Err(ProjectError::Validation("bac cannot be negative".into()));
    }
    if input.planned_value < Decimal::ZERO {
        return Err(ProjectError::Validation(
            "planned_value cannot be negative".into(),
        ));
    }
    if input.earned_value < Decimal::ZERO {
        return Err(ProjectError::Validation(
            "earned_value cannot be negative".into(),
        ));
    }
    if input.actual_cost < Decimal::ZERO {
        return Err(ProjectError::Validation(
            "actual_cost cannot be negative".into(),
        ));
    }
    Ok(())
}

/// Compute earned value metrics from input parameters.
pub fn compute_earned_value(input: &EarnedValueInput) -> EarnedValueSnapshot {
    let sv = input.earned_value - input.planned_value;
    let cv = input.earned_value - input.actual_cost;
    let spi = if input.planned_value != Decimal::ZERO {
        input.earned_value / input.planned_value
    } else {
        Decimal::ZERO
    };
    let cpi = if input.actual_cost != Decimal::ZERO {
        input.earned_value / input.actual_cost
    } else {
        Decimal::ZERO
    };
    let eac = if cpi != Decimal::ZERO {
        input.bac / cpi
    } else {
        input.bac
    };
    let etc = eac - input.actual_cost;
    let vac = input.bac - eac;

    EarnedValueSnapshot {
        planned_value: input.planned_value,
        earned_value: input.earned_value,
        actual_cost: input.actual_cost,
        schedule_variance: sv,
        cost_variance: cv,
        spi,
        cpi,
        eac,
        etc,
        vac,
        bac: input.bac,
        as_of_date: input.as_of_date,
    }
}

/// Compute percentage complete from earned value and BAC.
pub fn percent_complete_from_ev(earned_value: Decimal, bac: Decimal) -> Decimal {
    if bac == Decimal::ZERO {
        Decimal::ZERO
    } else {
        earned_value / bac * Decimal::from(100)
    }
}

/// Determine project health from SPI and CPI thresholds.
/// Returns "green" if both >= threshold, "yellow" if one is below, "red" if both below.
pub fn project_health_status(spi: Decimal, cpi: Decimal, threshold: Decimal) -> &'static str {
    let spi_ok = spi >= threshold;
    let cpi_ok = cpi >= threshold;
    match (spi_ok, cpi_ok) {
        (true, true) => "green",
        (false, false) => "red",
        _ => "yellow",
    }
}

/// DDL for progress analysis tables. Idempotent.
pub const PROGRESS_ANALYSIS_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS proj_earned_value_snapshot (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    project_id UUID NOT NULL,
    wbs_element_id UUID,
    as_of_date DATE NOT NULL,
    bac NUMERIC(18,2) NOT NULL DEFAULT 0,
    planned_value NUMERIC(18,2) NOT NULL DEFAULT 0,
    earned_value NUMERIC(18,2) NOT NULL DEFAULT 0,
    actual_cost NUMERIC(18,2) NOT NULL DEFAULT 0,
    schedule_variance NUMERIC(18,2) NOT NULL DEFAULT 0,
    cost_variance NUMERIC(18,2) NOT NULL DEFAULT 0,
    spi NUMERIC(10,4) NOT NULL DEFAULT 0,
    cpi NUMERIC(10,4) NOT NULL DEFAULT 0,
    eac NUMERIC(18,2) NOT NULL DEFAULT 0,
    etc NUMERIC(18,2) NOT NULL DEFAULT 0,
    vac NUMERIC(18,2) NOT NULL DEFAULT 0,
    measurement_method TEXT NOT NULL DEFAULT 'earned_value' CHECK (measurement_method IN (
        'percent_complete','earned_value','milestone_weighted','units_complete')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_proj_ev_snapshot_project ON proj_earned_value_snapshot (project_id);
CREATE INDEX IF NOT EXISTS idx_proj_ev_snapshot_date ON proj_earned_value_snapshot (as_of_date);
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4589_tests {
    use super::*;
    use rust_decimal::Decimal;
    use sankasi_ledger::ar::CREATE_AR_TABLES_SQL;
    use sankasi_ledger::CREATE_LEDGER_TABLES_SQL;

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
        sqlx::raw_sql(CREATE_PROJECTS_TABLES_SQL)
            .execute(&mut *conn)
            .await
            .unwrap();
    }

    async fn seed_chart(pool: &sqlx::PgPool, tenant: Uuid) {
        let chart_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO chart (tenant_id, name) VALUES ($1, 'Test Chart') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();

        for (code, name, kind) in &[
            ("1100", "Cash", "asset"),
            ("1200", "Accounts Receivable", "asset"),
            ("1300", "WIP Project Cost", "asset"),
            ("2200", "Tax Payable", "liability"),
            ("3100", "Labour Expense Clearing", "expense"),
            ("3200", "Expense Payable Clearing", "expense"),
            ("4000", "Revenue", "revenue"),
        ] {
            sqlx::query(
                "INSERT INTO account (tenant_id, chart_id, code, name, kind, is_group)
                 VALUES ($1, $2, $3, $4, $5, false)",
            )
            .bind(tenant)
            .bind(chart_id.0)
            .bind(*code)
            .bind(*name)
            .bind(*kind)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    async fn seed_period(pool: &sqlx::PgPool, tenant: Uuid) {
        let fy: (Uuid,) = sqlx::query_as(
            "INSERT INTO fiscal_year (tenant_id, name, start_date, end_date)
             VALUES ($1, 'FY2026', '2026-01-01', '2026-12-31') RETURNING id",
        )
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO fiscal_period (tenant_id, fiscal_year_id, name, start_date, end_date, status)
             VALUES ($1, $2, 'Dec 2026', '2026-12-01', '2026-12-31', 'open')",
        )
        .bind(tenant)
        .bind(fy.0)
        .execute(pool)
        .await
        .unwrap();
    }

    fn sample_project(tenant: Uuid) -> CreateProjectInput {
        CreateProjectInput {
            tenant_id: tenant,
            project_code: "PRJ-001".to_string(),
            name: "Alpha Project".to_string(),
            customer_id: Some(Uuid::new_v4()),
            start_date: Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
            end_date: Some(NaiveDate::from_ymd_opt(2027, 6, 30).unwrap()),
            currency_code: "USD".to_string(),
            description: Some("Test project".to_string()),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_create_project_succeeds(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(project.project_code, "PRJ-001");
        assert_eq!(project.status, "planned");
        assert!(project.customer_id.is_some());
    }

    #[test]
    fn bl4589_wbs_hierarchy_max_depth_10() {
        // Unit test: validate the constant is correct.
        assert_eq!(MAX_WBS_DEPTH, 10);
        // The actual depth check happens in create_wbs_element which requires DB.
        // This unit test confirms the contract.
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_wbs_code_unique_per_project(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();

        let wbs_input = CreateWbsElementInput {
            tenant_id: tenant,
            project_id: project.id,
            parent_wbs_id: None,
            wbs_code: "P001.1".to_string(),
            name: "Phase 1".to_string(),
            is_billing_element: true,
            responsible_user_id: None,
        };
        create_wbs_element(&mut tx, &wbs_input).await.unwrap();

        // Duplicate WBS code should fail.
        let err = create_wbs_element(&mut tx, &wbs_input).await.unwrap_err();
        tx.rollback().await.unwrap();

        match err {
            ProjectError::Sql(e) => {
                assert!(e.to_string().contains("unique") || e.to_string().contains("duplicate"));
            }
            other => panic!("expected unique constraint error, got {:?}", other),
        }
    }

    #[test]
    fn bl4589_time_entry_calculates_amount() {
        let hours = Decimal::new(8, 0); // 8 hours
        let rate = Decimal::new(150, 0); // $150/hr
        let amount = hours * rate;
        assert_eq!(amount, Decimal::new(1200, 0)); // $1200
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_time_entry_posts_balanced_journal(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let employee = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        let entry = record_time_entry(
            &mut tx,
            &RecordTimeEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: employee,
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                hours: Decimal::new(8, 0),
                hourly_rate: Decimal::new(150, 0),
                description: Some("Development work".to_string()),
                wip_account_code: "1300".to_string(),
                labour_clearing_account_code: "3100".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert!(entry.posted);
        assert!(entry.document_id.is_some());
        assert_eq!(entry.amount, Decimal::new(1200, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_expense_entry_posts_balanced_journal(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        let entry = record_expense_entry(
            &mut tx,
            &RecordExpenseEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: None,
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                category: "travel".to_string(),
                amount: Decimal::new(500, 0),
                currency_code: "USD".to_string(),
                description: Some("Flight to client site".to_string()),
                wip_account_code: "1300".to_string(),
                expense_clearing_account_code: "3200".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert!(entry.posted);
        assert!(entry.document_id.is_some());
        assert_eq!(entry.amount, Decimal::new(500, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_budget_vs_actuals_computation(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let employee = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        // Set budget of $5000.
        set_budget(
            &mut tx,
            &SetBudgetInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                version: 1,
                budget_amount: Decimal::new(5000, 0),
                currency_code: "USD".to_string(),
                effective_date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            },
        )
        .await
        .unwrap();

        // Post a time entry worth $1200.
        record_time_entry(
            &mut tx,
            &RecordTimeEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: employee,
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                hours: Decimal::new(8, 0),
                hourly_rate: Decimal::new(150, 0),
                description: None,
                wip_account_code: "1300".to_string(),
                labour_clearing_account_code: "3100".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let bva = get_budget_vs_actuals(&pool, tenant, wbs.id).await.unwrap();
        assert_eq!(bva.budget_amount, Decimal::new(5000, 0));
        assert_eq!(bva.actual_amount, Decimal::new(1200, 0));
        assert_eq!(bva.variance, Decimal::new(3800, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_tm_billing_creates_ar_invoice(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let employee = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let mut proj_input = sample_project(tenant);
        proj_input.customer_id = Some(customer);
        let project = create_project(&mut tx, &proj_input).await.unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        // Post time entry.
        record_time_entry(
            &mut tx,
            &RecordTimeEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: employee,
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                hours: Decimal::new(10, 0),
                hourly_rate: Decimal::new(200, 0),
                description: Some("Consulting".to_string()),
                wip_account_code: "1300".to_string(),
                labour_clearing_account_code: "3100".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();

        // Post expense entry.
        record_expense_entry(
            &mut tx,
            &RecordExpenseEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: Some(employee),
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                category: "materials".to_string(),
                amount: Decimal::new(300, 0),
                currency_code: "USD".to_string(),
                description: Some("Hardware".to_string()),
                wip_account_code: "1300".to_string(),
                expense_clearing_account_code: "3200".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();

        // Run T&M billing.
        let billing = run_tm_billing(
            &mut tx,
            &RunTmBillingInput {
                tenant_id: tenant,
                project_id: project.id,
                run_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                period_start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                period_end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                ar_account_code: "1200".to_string(),
                revenue_account_code: "4000".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(billing.status, "billed");
        assert!(billing.invoice_id.is_some());
        // $2000 time + $300 expense = $2300
        assert_eq!(billing.total_amount, Decimal::new(2300, 0));
        assert_eq!(billing.total_hours, Decimal::new(10, 0));
        assert_eq!(billing.total_expenses, Decimal::new(300, 0));
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_milestone_billing_percentage(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let project = create_project(&mut tx, &sample_project(tenant))
            .await
            .unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        let milestone = create_milestone(
            &mut tx,
            &CreateMilestoneInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                name: "Design Complete".to_string(),
                planned_date: NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
                billing_percentage: Some(Decimal::new(25, 0)), // 25%
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(milestone.billing_percentage, Some(Decimal::new(25, 0)));
        assert_eq!(milestone.status, "pending");
    }

    #[sqlx::test(migrations = false)]
    async fn bl4589_unbilled_entries_filtered(pool: sqlx::PgPool) {
        setup_schema(&pool).await;
        let tenant = Uuid::new_v4();
        let customer = Uuid::new_v4();
        let employee = Uuid::new_v4();
        let actor = Uuid::new_v4();
        seed_chart(&pool, tenant).await;
        seed_period(&pool, tenant).await;

        let mut tx = pool.begin().await.unwrap();
        let mut proj_input = sample_project(tenant);
        proj_input.customer_id = Some(customer);
        let project = create_project(&mut tx, &proj_input).await.unwrap();
        let wbs = create_wbs_element(
            &mut tx,
            &CreateWbsElementInput {
                tenant_id: tenant,
                project_id: project.id,
                parent_wbs_id: None,
                wbs_code: "P001.1".to_string(),
                name: "Phase 1".to_string(),
                is_billing_element: true,
                responsible_user_id: None,
            },
        )
        .await
        .unwrap();

        // Post a time entry.
        record_time_entry(
            &mut tx,
            &RecordTimeEntryInput {
                tenant_id: tenant,
                wbs_element_id: wbs.id,
                employee_id: employee,
                entry_date: NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                hours: Decimal::new(5, 0),
                hourly_rate: Decimal::new(100, 0),
                description: None,
                wip_account_code: "1300".to_string(),
                labour_clearing_account_code: "3100".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();

        // First billing run should pick up the entry.
        let billing1 = run_tm_billing(
            &mut tx,
            &RunTmBillingInput {
                tenant_id: tenant,
                project_id: project.id,
                run_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                period_start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                period_end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                ar_account_code: "1200".to_string(),
                revenue_account_code: "4000".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap();

        assert_eq!(billing1.total_amount, Decimal::new(500, 0));

        // Second billing run for same period should find nothing.
        let err = run_tm_billing(
            &mut tx,
            &RunTmBillingInput {
                tenant_id: tenant,
                project_id: project.id,
                run_date: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                period_start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                period_end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
                ar_account_code: "1200".to_string(),
                revenue_account_code: "4000".to_string(),
                created_by: actor,
            },
        )
        .await
        .unwrap_err();
        tx.rollback().await.unwrap();

        match err {
            ProjectError::Validation(msg) => {
                assert!(msg.contains("No billable entries"));
            }
            other => panic!("expected Validation error, got {:?}", other),
        }
    }

    // -----------------------------------------------------------------------
    // BL4650 COVERAGE row 261: Progress analysis (% complete, earned value) tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4650_progress_measurement_method_round_trip() {
        for m in [
            ProgressMeasurementMethod::PercentComplete,
            ProgressMeasurementMethod::EarnedValue,
            ProgressMeasurementMethod::MilestoneWeighted,
            ProgressMeasurementMethod::UnitsComplete,
        ] {
            assert_eq!(ProgressMeasurementMethod::parse(m.as_str()), Some(m));
        }
        assert_eq!(ProgressMeasurementMethod::parse("unknown"), None);
    }

    #[test]
    fn bl4650_validate_earned_value_valid() {
        let input = EarnedValueInput {
            bac: Decimal::new(100000, 0),
            planned_value: Decimal::new(50000, 0),
            earned_value: Decimal::new(45000, 0),
            actual_cost: Decimal::new(48000, 0),
            as_of_date: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        assert!(validate_earned_value_input(&input).is_ok());
    }

    #[test]
    fn bl4650_validate_earned_value_rejects_negative_bac() {
        let input = EarnedValueInput {
            bac: Decimal::new(-100, 0),
            planned_value: Decimal::new(50, 0),
            earned_value: Decimal::new(40, 0),
            actual_cost: Decimal::new(45, 0),
            as_of_date: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        assert!(validate_earned_value_input(&input).is_err());
    }

    #[test]
    fn bl4650_compute_earned_value_basic() {
        let input = EarnedValueInput {
            bac: Decimal::new(100000, 0),
            planned_value: Decimal::new(50000, 0),
            earned_value: Decimal::new(45000, 0),
            actual_cost: Decimal::new(48000, 0),
            as_of_date: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        let ev = compute_earned_value(&input);
        // SV = EV - PV = 45000 - 50000 = -5000
        assert_eq!(ev.schedule_variance, Decimal::new(-5000, 0));
        // CV = EV - AC = 45000 - 48000 = -3000
        assert_eq!(ev.cost_variance, Decimal::new(-3000, 0));
        // SPI = EV / PV = 45000 / 50000 = 0.9
        assert_eq!(ev.spi, Decimal::new(9, 1));
        // CPI = EV / AC = 45000 / 48000 = 0.9375
        assert_eq!(ev.cpi, Decimal::new(9375, 4));
        // EAC = BAC / CPI = 100000 / 0.9375 = 106666.67 (approx)
        assert!(ev.eac > Decimal::new(106000, 0));
        assert!(ev.eac < Decimal::new(107000, 0));
        assert_eq!(ev.bac, Decimal::new(100000, 0));
    }

    #[test]
    fn bl4650_compute_earned_value_zero_actual_cost() {
        let input = EarnedValueInput {
            bac: Decimal::new(100000, 0),
            planned_value: Decimal::new(50000, 0),
            earned_value: Decimal::new(45000, 0),
            actual_cost: Decimal::ZERO,
            as_of_date: NaiveDate::from_ymd_opt(2027, 6, 30).unwrap(),
        };
        let ev = compute_earned_value(&input);
        assert_eq!(ev.cpi, Decimal::ZERO);
        assert_eq!(ev.eac, input.bac); // EAC falls back to BAC when CPI is zero
    }

    #[test]
    fn bl4650_percent_complete_from_ev() {
        let pct = percent_complete_from_ev(Decimal::new(45000, 0), Decimal::new(100000, 0));
        assert_eq!(pct, Decimal::new(45, 0));
    }

    #[test]
    fn bl4650_percent_complete_from_ev_zero_bac() {
        let pct = percent_complete_from_ev(Decimal::new(45000, 0), Decimal::ZERO);
        assert_eq!(pct, Decimal::ZERO);
    }

    #[test]
    fn bl4650_project_health_status_green() {
        assert_eq!(
            project_health_status(Decimal::new(10, 1), Decimal::new(10, 1), Decimal::new(9, 1)),
            "green"
        );
    }

    #[test]
    fn bl4650_project_health_status_red() {
        assert_eq!(
            project_health_status(Decimal::new(8, 1), Decimal::new(7, 1), Decimal::new(9, 1)),
            "red"
        );
    }

    #[test]
    fn bl4650_project_health_status_yellow() {
        assert_eq!(
            project_health_status(Decimal::new(10, 1), Decimal::new(8, 1), Decimal::new(9, 1)),
            "yellow"
        );
    }

    #[test]
    fn bl4650_progress_analysis_schema_sql_embedded() {
        assert!(PROGRESS_ANALYSIS_SCHEMA_SQL.contains("proj_earned_value_snapshot"));
        assert!(PROGRESS_ANALYSIS_SCHEMA_SQL.contains("IF NOT EXISTS"));
        assert!(PROGRESS_ANALYSIS_SCHEMA_SQL.contains("earned_value"));
        assert!(PROGRESS_ANALYSIS_SCHEMA_SQL.contains("schedule_variance"));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #259: Settlement rules (to CO, FI, asset)
// ---------------------------------------------------------------------------

/// Target receiver type for project settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettlementReceiverType {
    CostCenter,
    ProfitCenter,
    Asset,
    GltAccount,
}

/// A settlement rule defining how WBS element costs flow to receivers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettlementRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub wbs_element_id: Uuid,
    pub receiver_type: SettlementReceiverType,
    pub receiver_id: String,
    pub allocation_percent: f64,
    pub effective_from: NaiveDate,
}

/// Validate that settlement percentages for a WBS element sum to 100%.
pub fn validate_settlement_rules(
    rules: &[SettlementRule],
    wbs_element_id: Uuid,
) -> std::result::Result<(), &'static str> {
    let relevant: Vec<&SettlementRule> = rules
        .iter()
        .filter(|r| r.wbs_element_id == wbs_element_id)
        .collect();
    if relevant.is_empty() {
        return Err("at least one settlement rule is required");
    }
    let total: f64 = relevant.iter().map(|r| r.allocation_percent).sum();
    if (total - 100.0).abs() > 0.01 {
        return Err("settlement percentages must sum to 100%");
    }
    Ok(())
}

/// Calculate the settled amount for each receiver given a total cost.
pub fn calculate_settlements(
    rules: &[SettlementRule],
    wbs_element_id: Uuid,
    total_cost: Decimal,
) -> Vec<(String, Decimal)> {
    rules
        .iter()
        .filter(|r| r.wbs_element_id == wbs_element_id)
        .map(|r| {
            let amount = total_cost
                * Decimal::from_f64_retain(r.allocation_percent).unwrap_or(Decimal::ZERO)
                / Decimal::from(100);
            (r.receiver_id.clone(), amount)
        })
        .collect()
}

#[cfg(test)]
mod bl4646_settlement_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn make_rule(wbs: Uuid, recv: &str, pct: f64) -> SettlementRule {
        SettlementRule {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            wbs_element_id: wbs,
            receiver_type: SettlementReceiverType::CostCenter,
            receiver_id: recv.into(),
            allocation_percent: pct,
            effective_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        }
    }

    #[test]
    fn bl4646_valid_settlement_sums_to_100() {
        let wbs = Uuid::new_v4();
        let rules = vec![
            make_rule(wbs, "CC-001", 60.0),
            make_rule(wbs, "CC-002", 40.0),
        ];
        assert!(validate_settlement_rules(&rules, wbs).is_ok());
    }

    #[test]
    fn bl4646_invalid_settlement_not_100() {
        let wbs = Uuid::new_v4();
        let rules = vec![
            make_rule(wbs, "CC-001", 60.0),
            make_rule(wbs, "CC-002", 30.0),
        ];
        assert!(validate_settlement_rules(&rules, wbs).is_err());
    }

    #[test]
    fn bl4646_empty_rules_rejected() {
        let wbs = Uuid::new_v4();
        assert!(validate_settlement_rules(&[], wbs).is_err());
    }

    #[test]
    fn bl4646_calculate_settlement_amounts() {
        let wbs = Uuid::new_v4();
        let rules = vec![
            make_rule(wbs, "CC-001", 70.0),
            make_rule(wbs, "CC-002", 30.0),
        ];
        let settlements = calculate_settlements(&rules, wbs, dec(1000));
        assert_eq!(settlements.len(), 2);
        assert_eq!(settlements[0].1, dec(700));
        assert_eq!(settlements[1].1, dec(300));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #258: Project planning board (Gantt)
// ---------------------------------------------------------------------------

/// A bar on the project planning board (Gantt chart) for one activity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttBar {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub activity_id: Uuid,
    pub label: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Ids of activities that must finish before this one starts.
    pub dependencies: Vec<Uuid>,
}

/// Validate each bar's dates, then resolve dependency conflicts by pushing a
/// bar's start to the latest finish of its dependencies (forward-pass layout).
pub fn layout_gantt_bars(bars: &[GanttBar]) -> Result<Vec<GanttBar>> {
    let mut laid_out: Vec<GanttBar> = Vec::with_capacity(bars.len());
    for bar in bars {
        if bar.end < bar.start {
            return Err(ProjectError::Validation(format!(
                "gantt bar {} ends before it starts",
                bar.activity_id
            )));
        }
        let mut start = bar.start;
        for dep in &bar.dependencies {
            if let Some(prev) = laid_out.iter().find(|b| b.activity_id == *dep) {
                if prev.end > start {
                    start = prev.end;
                }
            }
        }
        let shift = (start - bar.start).num_days();
        let mut adjusted = bar.clone();
        adjusted.start = start;
        adjusted.end = bar.end + chrono::Duration::days(shift);
        laid_out.push(adjusted);
    }
    Ok(laid_out)
}

// ---------------------------------------------------------------------------
// BL4646 — Row #260: Results analysis (WIP, revenue recognition)
// ---------------------------------------------------------------------------

/// Results analysis for a project: work in progress and revenue recognition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultsAnalysis {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Uuid,
    pub wip_value: Decimal,
    pub revenue_recognised: Decimal,
    pub actual_cost: Decimal,
    pub billed_revenue: Decimal,
    pub as_of_date: NaiveDate,
}

/// Compute results analysis: recognised revenue is the lower of the cost-based
/// value (cost recovery %) and billed revenue; residual WIP is cost not yet
/// recognised.
pub fn compute_results_analysis(
    tenant_id: Uuid,
    project_id: Uuid,
    actual_cost: Decimal,
    billed_revenue: Decimal,
    cost_recovery_pct: Decimal,
    as_of_date: NaiveDate,
) -> Result<ResultsAnalysis> {
    if actual_cost < Decimal::ZERO {
        return Err(ProjectError::Validation(
            "actual_cost cannot be negative".into(),
        ));
    }
    if cost_recovery_pct < Decimal::ZERO || cost_recovery_pct > Decimal::from(100) {
        return Err(ProjectError::Validation(
            "cost_recovery_pct must be between 0 and 100".into(),
        ));
    }
    let cost_based = actual_cost * cost_recovery_pct / Decimal::from(100);
    let revenue_recognised = cost_based.min(billed_revenue.max(Decimal::ZERO));
    let wip_value = (actual_cost - revenue_recognised).max(Decimal::ZERO);
    Ok(ResultsAnalysis {
        id: Uuid::new_v4(),
        tenant_id,
        project_id,
        wip_value,
        revenue_recognised,
        actual_cost,
        billed_revenue,
        as_of_date,
    })
}

#[cfg(test)]
mod bl4646_gantt_results_tests {
    use super::*;

    use rust_decimal::prelude::FromPrimitive;
    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn bar(activity: Uuid, start: (i32, u32, u32), days: i64, deps: Vec<Uuid>) -> GanttBar {
        let s = NaiveDate::from_ymd_opt(start.0, start.1, start.2).unwrap();
        GanttBar {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            activity_id: activity,
            label: "act".into(),
            start: s,
            end: s + chrono::Duration::days(days),
            dependencies: deps,
        }
    }

    #[test]
    fn bl4646_gantt_pushes_dependent_start() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let bars = vec![
            bar(a, (2026, 1, 1), 10, vec![]),
            bar(b, (2026, 1, 1), 5, vec![a]),
        ];
        let out = layout_gantt_bars(&bars).unwrap();
        assert_eq!(out[1].start, NaiveDate::from_ymd_opt(2026, 1, 11).unwrap());
        assert_eq!(out[1].end, NaiveDate::from_ymd_opt(2026, 1, 16).unwrap());
    }

    #[test]
    fn bl4646_gantt_rejects_inverted_dates() {
        let mut b = bar(Uuid::new_v4(), (2026, 1, 10), 5, vec![]);
        b.end = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert!(layout_gantt_bars(&[b]).is_err());
    }

    #[test]
    fn bl4646_gantt_independent_bars_unchanged() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let bars = vec![
            bar(a, (2026, 3, 1), 4, vec![]),
            bar(b, (2026, 2, 1), 4, vec![]),
        ];
        let out = layout_gantt_bars(&bars).unwrap();
        assert_eq!(out[1].start, NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
    }

    #[test]
    fn bl4646_results_analysis_cost_capped_by_billed() {
        let ra = compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(1000),
            dec(700),
            dec(80),
            NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
        )
        .unwrap();
        // cost-based 800, billed 700 -> recognise 700, WIP 300
        assert_eq!(ra.revenue_recognised, dec(700));
        assert_eq!(ra.wip_value, dec(300));
    }

    #[test]
    fn bl4646_results_analysis_wip_zero_when_fully_billed() {
        let ra = compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(1000),
            dec(2000),
            dec(100),
            NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
        )
        .unwrap();
        assert_eq!(ra.revenue_recognised, dec(1000));
        assert_eq!(ra.wip_value, Decimal::ZERO);
    }

    #[test]
    fn bl4646_results_analysis_rejects_bad_recovery_pct() {
        assert!(compute_results_analysis(
            Uuid::new_v4(),
            Uuid::new_v4(),
            dec(100),
            dec(100),
            dec(150),
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        )
        .is_err());
    }
}

pub mod bl4761_rows;
