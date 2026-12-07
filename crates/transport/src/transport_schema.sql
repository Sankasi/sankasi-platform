-- BL4609: Transport schema (SAP TM equivalent)
-- Idempotent DDL for carriers, rates, shipments, tracking events.
-- All tables include tenant_id for RLS-based tenant isolation.

CREATE TABLE IF NOT EXISTS tm_carrier (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    carrier_type TEXT NOT NULL CHECK (carrier_type IN ('road', 'air', 'sea', 'rail', 'courier')),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    contact_email TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, code)
);

CREATE TABLE IF NOT EXISTS tm_carrier_rate (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    carrier_id UUID NOT NULL REFERENCES tm_carrier(id),
    origin_zone TEXT NOT NULL,
    destination_zone TEXT NOT NULL,
    min_weight_kg NUMERIC(12,3) NOT NULL DEFAULT 0,
    max_weight_kg NUMERIC(12,3),
    rate_per_kg NUMERIC(18,4) NOT NULL DEFAULT 0,
    flat_rate NUMERIC(18,2),
    currency TEXT NOT NULL DEFAULT 'INR',
    effective_from DATE NOT NULL DEFAULT CURRENT_DATE,
    effective_to DATE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_tm_carrier_rate_carrier ON tm_carrier_rate(carrier_id);
CREATE INDEX IF NOT EXISTS idx_tm_carrier_rate_zones ON tm_carrier_rate(origin_zone, destination_zone);

CREATE TABLE IF NOT EXISTS tm_shipment (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    shipment_number TEXT NOT NULL,
    source_document TEXT,
    source_type TEXT NOT NULL CHECK (source_type IN ('sales_order', 'delivery', 'manual')),
    carrier_id UUID REFERENCES tm_carrier(id),
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned', 'carrier_assigned', 'picked_up', 'in_transit', 'out_for_delivery', 'delivered', 'exception', 'cancelled')),
    origin_address JSONB NOT NULL DEFAULT '{}',
    destination_address JSONB NOT NULL DEFAULT '{}',
    origin_zone TEXT,
    destination_zone TEXT,
    total_weight_kg NUMERIC(12,3) NOT NULL DEFAULT 0,
    total_volume_m3 NUMERIC(12,6) NOT NULL DEFAULT 0,
    freight_cost NUMERIC(18,2) NOT NULL DEFAULT 0,
    currency TEXT NOT NULL DEFAULT 'INR',
    ledger_doc_id UUID,
    planned_pickup TIMESTAMPTZ,
    planned_delivery TIMESTAMPTZ,
    actual_pickup TIMESTAMPTZ,
    actual_delivery TIMESTAMPTZ,
    created_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, shipment_number)
);

CREATE INDEX IF NOT EXISTS idx_tm_shipment_tenant ON tm_shipment(tenant_id);
CREATE INDEX IF NOT EXISTS idx_tm_shipment_status ON tm_shipment(status);
CREATE INDEX IF NOT EXISTS idx_tm_shipment_carrier ON tm_shipment(carrier_id);

CREATE TABLE IF NOT EXISTS tm_shipment_line (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    shipment_id UUID NOT NULL REFERENCES tm_shipment(id),
    line_number INT NOT NULL,
    item_id UUID,
    description TEXT NOT NULL DEFAULT '',
    quantity NUMERIC(18,6) NOT NULL DEFAULT 0,
    uom TEXT NOT NULL DEFAULT 'EA',
    weight_kg NUMERIC(12,3) NOT NULL DEFAULT 0,
    volume_m3 NUMERIC(12,6) NOT NULL DEFAULT 0,
    sales_order_line_id UUID,
    delivery_line_id UUID,
    UNIQUE (shipment_id, line_number)
);

CREATE INDEX IF NOT EXISTS idx_tm_shipment_line_shipment ON tm_shipment_line(shipment_id);

CREATE TABLE IF NOT EXISTS tm_tracking_event (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    shipment_id UUID NOT NULL REFERENCES tm_shipment(id),
    event_type TEXT NOT NULL CHECK (event_type IN ('created', 'carrier_assigned', 'picked_up', 'in_transit', 'out_for_delivery', 'delivered', 'exception', 'cancelled')),
    event_time TIMESTAMPTZ NOT NULL DEFAULT now(),
    location TEXT,
    notes TEXT,
    created_by UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_tm_tracking_event_shipment ON tm_tracking_event(shipment_id);

-- BL4652 row 268: Yard management
CREATE TABLE IF NOT EXISTS tm_yard_location (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    zone TEXT NOT NULL,
    dock_door TEXT NOT NULL,
    capacity INT NOT NULL DEFAULT 1 CHECK (capacity > 0),
    current_occupancy INT NOT NULL DEFAULT 0 CHECK (current_occupancy >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tm_yard_loc_tenant ON tm_yard_location(tenant_id);

-- BL4652 row 275: Route planning
CREATE TABLE IF NOT EXISTS tm_route_plan (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    vehicle_id TEXT NOT NULL,
    stops JSONB NOT NULL DEFAULT '[]',
    total_distance_km NUMERIC(12,3) NOT NULL DEFAULT 0,
    total_time_minutes INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tm_route_plan_tenant ON tm_route_plan(tenant_id);

-- BL4652 row 277: Enhanced tracking events
CREATE TABLE IF NOT EXISTS tm_enhanced_tracking_event (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    shipment_id UUID NOT NULL REFERENCES tm_shipment(id),
    event_type TEXT NOT NULL CHECK (event_type IN ('created', 'carrier_assigned', 'picked_up', 'in_transit', 'out_for_delivery', 'delivered', 'exception', 'cancelled')),
    timestamp TIMESTAMPTZ NOT NULL DEFAULT now(),
    location TEXT,
    latitude NUMERIC(9,6),
    longitude NUMERIC(9,6),
    notes TEXT,
    recorded_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_tm_enhanced_te_tenant ON tm_enhanced_tracking_event(tenant_id);
CREATE INDEX IF NOT EXISTS idx_tm_enhanced_te_shipment ON tm_enhanced_tracking_event(shipment_id);