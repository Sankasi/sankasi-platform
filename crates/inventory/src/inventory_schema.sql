-- BL4576: Inventory management schema (SAP MM/IM equivalent)
-- Idempotent DDL for items, warehouses, bins, stock levels, movements, FIFO layers, reservations.
-- All tables include tenant_id for RLS-based tenant isolation.

CREATE TABLE IF NOT EXISTS inv_item (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    sku TEXT NOT NULL,
    name TEXT NOT NULL,
    base_uom TEXT NOT NULL,
    item_type TEXT NOT NULL CHECK (item_type IN ('stock', 'service', 'consumable')),
    valuation_method TEXT NOT NULL CHECK (valuation_method IN ('fifo', 'moving_average')),
    default_warehouse_id UUID,
    lot_tracked BOOLEAN NOT NULL DEFAULT FALSE,
    serial_tracked BOOLEAN NOT NULL DEFAULT FALSE,
    tags JSONB NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, sku)
);

CREATE TABLE IF NOT EXISTS inv_uom_conversion (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    item_id UUID NOT NULL REFERENCES inv_item(id),
    from_uom TEXT NOT NULL,
    to_uom TEXT NOT NULL,
    factor NUMERIC(18,6) NOT NULL CHECK (factor > 0),
    UNIQUE (item_id, from_uom, to_uom)
);

CREATE TABLE IF NOT EXISTS inv_warehouse (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    address JSONB,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, code)
);

CREATE TABLE IF NOT EXISTS inv_bin (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    code TEXT NOT NULL,
    bin_type TEXT NOT NULL CHECK (bin_type IN ('shelf', 'floor', 'rack', 'cold', 'hazmat')),
    capacity_qty NUMERIC(18,6),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE (warehouse_id, code)
);

CREATE TABLE IF NOT EXISTS inv_stock_level (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL REFERENCES inv_item(id),
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    bin_id UUID REFERENCES inv_bin(id),
    uom TEXT NOT NULL,
    quantity NUMERIC(18,6) NOT NULL DEFAULT 0 CHECK (quantity >= 0),
    reserved_qty NUMERIC(18,6) NOT NULL DEFAULT 0 CHECK (reserved_qty >= 0),
    available_qty NUMERIC(18,6) NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, item_id, warehouse_id),
    CHECK (reserved_qty <= quantity)
);

CREATE INDEX IF NOT EXISTS idx_inv_stock_level_tenant ON inv_stock_level(tenant_id);
CREATE INDEX IF NOT EXISTS idx_inv_stock_level_item ON inv_stock_level(item_id);
CREATE INDEX IF NOT EXISTS idx_inv_stock_level_warehouse ON inv_stock_level(warehouse_id);

CREATE TABLE IF NOT EXISTS inv_stock_movement (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    movement_type TEXT NOT NULL CHECK (movement_type IN ('receipt', 'issue', 'transfer', 'adjustment')),
    item_id UUID NOT NULL REFERENCES inv_item(id),
    from_warehouse_id UUID REFERENCES inv_warehouse(id),
    from_bin_id UUID REFERENCES inv_bin(id),
    to_warehouse_id UUID REFERENCES inv_warehouse(id),
    to_bin_id UUID REFERENCES inv_bin(id),
    uom TEXT NOT NULL,
    quantity NUMERIC(18,6) NOT NULL,
    unit_cost NUMERIC(18,6) NOT NULL,
    total_cost NUMERIC(18,6) NOT NULL,
    lot_number TEXT,
    serial_numbers TEXT[],
    reference_doc TEXT,
    ledger_doc_id UUID,
    created_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_inv_movement_tenant ON inv_stock_movement(tenant_id);
CREATE INDEX IF NOT EXISTS idx_inv_movement_item ON inv_stock_movement(item_id);
CREATE INDEX IF NOT EXISTS idx_inv_movement_type ON inv_stock_movement(movement_type);

CREATE TABLE IF NOT EXISTS inv_fifo_layer (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL REFERENCES inv_item(id),
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    receipt_movement_id UUID NOT NULL REFERENCES inv_stock_movement(id),
    original_qty NUMERIC(18,6) NOT NULL,
    remaining_qty NUMERIC(18,6) NOT NULL CHECK (remaining_qty >= 0),
    unit_cost NUMERIC(18,6) NOT NULL,
    received_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_fifo_layer_tenant ON inv_fifo_layer(tenant_id);
CREATE INDEX IF NOT EXISTS idx_fifo_layer_item_wh ON inv_fifo_layer(item_id, warehouse_id);
CREATE INDEX IF NOT EXISTS idx_fifo_layer_received ON inv_fifo_layer(received_at);

CREATE TABLE IF NOT EXISTS inv_reservation (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    item_id UUID NOT NULL REFERENCES inv_item(id),
    warehouse_id UUID NOT NULL REFERENCES inv_warehouse(id),
    bin_id UUID REFERENCES inv_bin(id),
    uom TEXT NOT NULL,
    quantity NUMERIC(18,6) NOT NULL CHECK (quantity > 0),
    reference_doc TEXT,
    status TEXT NOT NULL CHECK (status IN ('open', 'fulfilled', 'cancelled')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    fulfilled_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_reservation_tenant ON inv_reservation(tenant_id);
CREATE INDEX IF NOT EXISTS idx_reservation_status ON inv_reservation(status);