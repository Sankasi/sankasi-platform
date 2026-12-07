-- BL4580: India Payroll schema
-- Idempotent DDL for salary structures, components, assignments, pay runs, slip lines, TDS tracker.
-- All tables include tenant_id for RLS-based tenant isolation.

CREATE TABLE IF NOT EXISTS payroll_salary_structure (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, name)
);

CREATE TABLE IF NOT EXISTS payroll_salary_component (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    structure_id UUID NOT NULL REFERENCES payroll_salary_structure(id),
    component_type TEXT NOT NULL CHECK (component_type IN ('earnings', 'deduction', 'employer_contribution')),
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    calculation_type TEXT NOT NULL CHECK (calculation_type IN ('fixed', 'percentage_of_basic', 'percentage_of_gross', 'formula', 'statutory')),
    value NUMERIC(18,2),
    formula TEXT,
    is_taxable BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INT NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE (structure_id, code)
);

CREATE TABLE IF NOT EXISTS payroll_employee_assignment (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    structure_id UUID NOT NULL REFERENCES payroll_salary_structure(id),
    effective_from DATE NOT NULL,
    effective_to DATE,
    ctc_monthly NUMERIC(18,2) NOT NULL,
    pan TEXT,
    aadhaar TEXT,
    uan TEXT,
    esi_number TEXT,
    pf_account TEXT,
    bank_account TEXT NOT NULL,
    bank_ifsc TEXT NOT NULL,
    bank_name TEXT NOT NULL,
    tds_regime TEXT NOT NULL DEFAULT 'new' CHECK (tds_regime IN ('old', 'new')),
    state_code TEXT NOT NULL DEFAULT 'KA',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_payroll_assignment_tenant ON payroll_employee_assignment(tenant_id);
CREATE INDEX IF NOT EXISTS idx_payroll_assignment_employee ON payroll_employee_assignment(employee_id);

CREATE TABLE IF NOT EXISTS payroll_pay_run (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    period_year INT NOT NULL,
    period_month INT NOT NULL CHECK (period_month BETWEEN 1 AND 12),
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'confirmed', 'posted', 'locked')),
    total_employees INT NOT NULL DEFAULT 0,
    total_gross NUMERIC(18,2) NOT NULL DEFAULT 0,
    total_deductions NUMERIC(18,2) NOT NULL DEFAULT 0,
    total_net NUMERIC(18,2) NOT NULL DEFAULT 0,
    ledger_doc_id UUID,
    created_by UUID,
    confirmed_at TIMESTAMPTZ,
    posted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, period_year, period_month)
);

CREATE TABLE IF NOT EXISTS payroll_pay_slip_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    pay_run_id UUID NOT NULL REFERENCES payroll_pay_run(id),
    tenant_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    component_code TEXT NOT NULL,
    component_name TEXT NOT NULL,
    component_type TEXT NOT NULL CHECK (component_type IN ('earnings', 'deduction', 'employer_contribution')),
    amount NUMERIC(18,2) NOT NULL,
    is_taxable BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_payroll_slip_run ON payroll_pay_slip_line(pay_run_id);
CREATE INDEX IF NOT EXISTS idx_payroll_slip_employee ON payroll_pay_slip_line(tenant_id, employee_id);

CREATE TABLE IF NOT EXISTS payroll_tds_tracker (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    fiscal_year INT NOT NULL,
    ytd_gross NUMERIC(18,2) NOT NULL DEFAULT 0,
    ytd_tax_deducted NUMERIC(18,2) NOT NULL DEFAULT 0,
    ytd_pf_emp NUMERIC(18,2) NOT NULL DEFAULT 0,
    ytd_hra_exempt NUMERIC(18,2) NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, employee_id, fiscal_year)
);