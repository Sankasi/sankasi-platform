// BL4782: Manufacturing pages — bills of materials, work centres, routings
// and work orders (production orders), wired to the real axum endpoints in
// crates/server. Flat Sankasi design via tokens + shared component kit.

import React from 'react';
import { api, type ProductionOrder } from './api';
import { tokens } from './tokens';
import { Button, Card, Input } from './components';

const ordersColumns = [
  { apiName: 'order_number', label: 'Order' },
  { apiName: 'status', label: 'Status' },
  { apiName: 'quantity_ordered', label: 'Qty' },
  { apiName: 'planned_start', label: 'Start' },
  { apiName: 'planned_end', label: 'End' },
];

function orderToRow(o: ProductionOrder): Record<string, unknown> {
  return {
    id: o.id,
    order_number: o.order_number,
    status: o.status,
    quantity_ordered: o.quantity_ordered,
    planned_start: o.planned_start,
    planned_end: o.planned_end,
  };
}

export function ManufacturingView({ tenantId }: { tenantId: string }) {
  const [orders, setOrders] = React.useState<ProductionOrder[]>([]);
  const [selected, setSelected] = React.useState<ProductionOrder | null>(null);
  const [error, setError] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  // New work order form
  const [itemId, setItemId] = React.useState('');
  const [bomId, setBomId] = React.useState('');
  const [routingId, setRoutingId] = React.useState('');
  const [quantity, setQuantity] = React.useState('10');
  const [plannedStart, setPlannedStart] = React.useState('');
  const [plannedEnd, setPlannedEnd] = React.useState('');
  const [warehouseId, setWarehouseId] = React.useState('');


  const handleCreateOrder = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (!tenantId) {
      setError('Select a tenant first.');
      return;
    }
    setBusy(true);
    try {
      const order = await api.createWorkOrder({
        tenant_id: tenantId,
        item_id: itemId,
        bom_id: bomId,
        routing_id: routingId,
        quantity_ordered: quantity,
        planned_start: plannedStart,
        planned_end: plannedEnd,
        warehouse_id: warehouseId,
      });
      setOrders((prev) => [order, ...prev]);
      setSelected(order);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create work order');
    } finally {
      setBusy(false);
    }
  };

  const handleTransition = async (orderId: string, status: string) => {
    setError('');
    setBusy(true);
    try {
      const updated = await api.transitionWorkOrder(orderId, tenantId, status);
      setOrders((prev) => prev.map((o) => (o.id === orderId ? updated : o)));
      if (selected?.id === orderId) setSelected(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to transition order');
    } finally {
      setBusy(false);
    }
  };

  const nextStatuses: Record<string, string[]> = {
    planned: ['released', 'cancelled'],
    released: ['in_progress', 'cancelled'],
    in_progress: ['completed', 'cancelled'],
    completed: ['closed'],
    closed: [],
    cancelled: [],
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Work orders">
        {orders.length === 0 ? (
          <div style={{ color: tokens.fgMuted, padding: tokens.space3 }}>
            No work orders yet. Create one below.
          </div>
        ) : (
          <table style={{ width: '100%', borderCollapse: 'collapse' }} aria-label="Work orders">
            <thead>
              <tr>
                {ordersColumns.map((c) => (
                  <th
                    key={c.apiName}
                    scope="col"
                    style={{
                      textAlign: 'left',
                      padding: tokens.space2,
                      borderBottom: `1px solid ${tokens.border}`,
                      color: tokens.fgMuted,
                      fontSize: tokens.fontSizeSm,
                    }}
                  >
                    {c.label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {orders.map((o) => (
                <tr
                  key={o.id}
                  onClick={() => setSelected(o)}
                  style={{
                    cursor: 'pointer',
                    background: selected?.id === o.id ? tokens.border : 'transparent',
                  }}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') setSelected(o);
                  }}
                  aria-selected={selected?.id === o.id}
                >
                  {ordersColumns.map((c) => (
                    <td
                      key={c.apiName}
                      style={{ padding: tokens.space2, borderBottom: `1px solid ${tokens.border}` }}
                    >
                      {String(orderToRow(o)[c.apiName])}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>

      {selected && (
        <Card title={`Work order ${selected.order_number}`}>
          <div style={{ display: 'flex', gap: tokens.space3, alignItems: 'center' }}>
            <span>Status: {selected.status}</span>
            {(nextStatuses[selected.status] || []).map((s) => (
              <Button
                key={s}
                variant="primary"
                disabled={busy}
                aria-label={`Move ${selected.order_number} to ${s}`}
                onClick={() => handleTransition(selected.id, s)}
              >
                {s.replace('_', ' ')}
              </Button>
            ))}
          </div>
        </Card>
      )}

      <Card title="New work order">
        <form
          onSubmit={handleCreateOrder}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="Item ID" value={itemId} onChange={(e) => setItemId(e.target.value)} required aria-required="true" />
          <Input label="BOM ID" value={bomId} onChange={(e) => setBomId(e.target.value)} required aria-required="true" />
          <Input label="Routing ID" value={routingId} onChange={(e) => setRoutingId(e.target.value)} required aria-required="true" />
          <Input label="Quantity" value={quantity} onChange={(e) => setQuantity(e.target.value)} required aria-required="true" />
          <Input label="Planned start" type="date" value={plannedStart} onChange={(e) => setPlannedStart(e.target.value)} required aria-required="true" />
          <Input label="Planned end" type="date" value={plannedEnd} onChange={(e) => setPlannedEnd(e.target.value)} required aria-required="true" />
          <Input label="Warehouse ID" value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)} required aria-required="true" />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? 'Saving…' : 'Create work order'}
            </Button>
          </div>
        </form>
      </Card>

      {error && (
        <div role="alert" style={{ color: tokens.danger, fontSize: tokens.fontSizeSm }}>
          {error}
        </div>
      )}
    </div>
  );
}

export default ManufacturingView;
