-- BL4590: Manufacturing schema (SAP PP equivalent)
-- Idempotent DDL for BOMs, routings, work centres, production orders, material transactions.
-- All tables include tenant_id for RLS-based tenant isolation.

CREATE TABLE IF NOT EXISTS mfg_bom (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    version TEXT NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    effective_from DATE NOT NULL DEFAULT CURRENT_DATE,
    effective_to DATE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, item_id, version)
);

CREATE TABLE IF NOT EXISTS mfg_bom_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    bom_id UUID NOT NULL REFERENCES mfg_bom(id),
    component_item_id UUID NOT NULL,
    quantity NUMERIC(18,6) NOT NULL CHECK (quantity > 0),
    uom TEXT NOT NULL,
    scrap_pct NUMERIC(5,2) NOT NULL DEFAULT 0 CHECK (scrap_pct >= 0 AND scrap_pct <= 100),
    sort_order INT NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_mfg_bom_line_bom ON mfg_bom_line(bom_id);

CREATE TABLE IF NOT EXISTS mfg_work_centre (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    capacity_hours_per_day NUMERIC(8,2) NOT NULL DEFAULT 8,
    labour_rate NUMERIC(18,2) NOT NULL DEFAULT 0,
    overhead_rate NUMERIC(18,2) NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, code)
);

CREATE TABLE IF NOT EXISTS mfg_routing (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    version TEXT NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, item_id, version)
);

CREATE TABLE IF NOT EXISTS mfg_routing_operation (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    routing_id UUID NOT NULL REFERENCES mfg_routing(id),
    operation_seq INT NOT NULL,
    work_centre_id UUID NOT NULL REFERENCES mfg_work_centre(id),
    description TEXT NOT NULL DEFAULT '',
    setup_hours NUMERIC(8,2) NOT NULL DEFAULT 0,
    run_hours_per_unit NUMERIC(8,4) NOT NULL DEFAULT 0,
    sort_order INT NOT NULL DEFAULT 0,
    UNIQUE (routing_id, operation_seq)
);

CREATE TABLE IF NOT EXISTS mfg_production_order (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    order_number TEXT NOT NULL,
    item_id UUID NOT NULL,
    bom_id UUID NOT NULL REFERENCES mfg_bom(id),
    routing_id UUID NOT NULL REFERENCES mfg_routing(id),
    quantity_ordered NUMERIC(18,6) NOT NULL CHECK (quantity_ordered > 0),
    quantity_completed NUMERIC(18,6) NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned', 'released', 'in_progress', 'completed', 'closed', 'cancelled')),
    planned_start DATE,
    planned_end DATE,
    actual_start TIMESTAMPTZ,
    actual_end TIMESTAMPTZ,
    warehouse_id UUID,
    ledger_doc_id UUID,
    created_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, order_number)
);

CREATE INDEX IF NOT EXISTS idx_mfg_prod_order_tenant ON mfg_production_order(tenant_id);
CREATE INDEX IF NOT EXISTS idx_mfg_prod_order_status ON mfg_production_order(status);

CREATE TABLE IF NOT EXISTS mfg_material_transaction (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    production_order_id UUID NOT NULL REFERENCES mfg_production_order(id),
    transaction_type TEXT NOT NULL CHECK (transaction_type IN ('issue', 'receipt')),
    item_id UUID NOT NULL,
    quantity NUMERIC(18,6) NOT NULL CHECK (quantity > 0),
    uom TEXT NOT NULL,
    unit_cost NUMERIC(18,2) NOT NULL DEFAULT 0,
    total_cost NUMERIC(18,2) NOT NULL DEFAULT 0,
    inventory_movement_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mfg_mat_txn_order ON mfg_material_transaction(production_order_id);
-- BL4646: Demand management (COVERAGE row 233)
-- Independent requirements from sales forecasts and manual planning.
CREATE TABLE IF NOT EXISTS mfg_demand (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL,
    demand_date DATE NOT NULL,
    quantity NUMERIC(18,6) NOT NULL CHECK (quantity > 0),
    source_type TEXT NOT NULL CHECK (source_type IN ('sales_order', 'forecast', 'manual', 'safety_stock')),
    source_reference UUID,
    planning_strategy TEXT NOT NULL DEFAULT 'make_to_stock' CHECK (planning_strategy IN ('make_to_stock', 'make_to_order', 'assemble_to_order')),
    is_consumed BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mfg_demand_tenant ON mfg_demand(tenant_id);
CREATE INDEX IF NOT EXISTS idx_mfg_demand_item_date ON mfg_demand(item_id, demand_date);
CREATE INDEX IF NOT EXISTS idx_mfg_demand_unconsumed ON mfg_demand(item_id) WHERE is_consumed = FALSE;
