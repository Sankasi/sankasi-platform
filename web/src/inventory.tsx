// BL4871: inventory and warehouse pages — items and stock levels by location,
// stock moves and transfers, reservations, putaway strategies and cycle
// counts, wired through the typed api client to the axum endpoints in
// crates/server (inventory_api.rs). Flat Sankasi tokens, accessible forms
// with empty and error states.

import React from 'react';
import { api, type InventoryItem, type InventoryMovement, type PutawayStrategy, type CycleCountPlan } from './api';
import { tokens } from './tokens';
import { Card, Input } from './components';

const baseStyle: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

const fieldLabelStyle: React.CSSProperties = {
  ...baseStyle,
  fontSize: tokens.fontSizeXs,
  color: tokens.fgMuted,
};

const thStyle: React.CSSProperties = {
  textAlign: 'left',
  padding: `${tokens.space2} ${tokens.space3}`,
  borderBottom: `1px solid ${tokens.border}`,
  color: tokens.fgMuted,
  fontSize: tokens.fontSizeXs,
  textTransform: 'uppercase',
};

const tdStyle: React.CSSProperties = {
  padding: `${tokens.space2} ${tokens.space3}`,
  borderBottom: `1px solid ${tokens.border}`,
};

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
      <label style={fieldLabelStyle}>{label}</label>
      {children}
    </div>
  );
}

function Msg({ text, ok }: { text: string; ok: boolean | null }) {
  if (!text) return null;
  return (
    <div role={ok === false ? 'alert' : 'status'} aria-live="polite" style={{ ...baseStyle, color: ok === false ? tokens.danger : ok ? tokens.success : tokens.fgMuted }}>
      {text}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Items: list and create items for the tenant.
// ---------------------------------------------------------------------------

export function ItemsPanel({ tenantId }: { tenantId: string }) {
  const [items, setItems] = React.useState<InventoryItem[]>([]);
  const [error, setError] = React.useState('');
  const [sku, setSku] = React.useState('');
  const [name, setName] = React.useState('');
  const [uom, setUom] = React.useState('EA');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const load = React.useCallback(() => {
    api.listInventoryItems(tenantId)
      .then((r) => { setItems(r.items); setError(''); })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load items'));
  }, [tenantId]);

  React.useEffect(() => { load(); }, [load]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const resp = await api.createInventoryItem(tenantId, {
        sku,
        name,
        base_uom: uom,
        item_type: 'stock',
        valuation_method: 'moving_average',
        default_warehouse_id: null,
        lot_tracked: false,
        serial_tracked: false,
      });
      setResult(`Item ${sku} created (${resp.id.slice(0, 8)}…)`);
      setOk(true);
      setSku('');
      setName('');
      load();
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'creation failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Items">
        {error ? (
          <div role="alert" style={{ ...baseStyle, color: tokens.danger }}>{error}</div>
        ) : items.length === 0 ? (
          <div role="status" style={{ ...baseStyle, color: tokens.fgMuted }}>No items yet — create the first one below.</div>
        ) : (
          <table style={{ ...baseStyle, width: '100%', borderCollapse: 'collapse' }}>
            <thead>
              <tr>{['SKU', 'Name', 'UoM', 'Type', 'Valuation'].map((h) => <th key={h} scope="col" style={thStyle}>{h}</th>)}</tr>
            </thead>
            <tbody>
              {items.map((it) => (
                <tr key={it.id}>
                  <td style={tdStyle}>{it.sku}</td>
                  <td style={tdStyle}>{it.name}</td>
                  <td style={tdStyle}>{it.base_uom}</td>
                  <td style={tdStyle}>{it.item_type}</td>
                  <td style={tdStyle}>{it.valuation_method}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title="Create item">
        <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="SKU">
            <Input value={sku} onChange={(e) => setSku(e.target.value)} required aria-label="SKU" placeholder="SKU-001" />
          </Row>
          <Row label="Name">
            <Input value={name} onChange={(e) => setName(e.target.value)} required aria-label="Item name" />
          </Row>
          <Row label="Base unit of measure">
            <Input value={uom} onChange={(e) => setUom(e.target.value)} required aria-label="Base unit of measure" />
          </Row>
          <div><button type="submit" disabled={busy || !sku || !name} style={{ ...baseStyle, padding: `${tokens.space2} ${tokens.space4}`, backgroundColor: tokens.accent, color: '#fff', border: 'none', borderRadius: tokens.radiusMd, cursor: 'pointer' }}>{busy ? 'Creating…' : 'Create item'}</button></div>
          <Msg text={result} ok={ok} />
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Stock: level by location, receipts and transfers between warehouses.
// ---------------------------------------------------------------------------

export function StockPanel({ tenantId }: { tenantId: string }) {
  const [itemId, setItemId] = React.useState('');
  const [warehouseId, setWarehouseId] = React.useState('');
  const [qty, setQty] = React.useState('');
  const [toWarehouse, setToWarehouse] = React.useState('');
  const [level, setLevel] = React.useState('');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const checkLevel = async () => {
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const sl = await api.getInventoryStockLevel(tenantId, itemId, warehouseId);
      setLevel(`On hand ${sl.quantity}, reserved ${sl.reserved_qty}, available ${sl.available_qty}`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'lookup failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  const receive = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const resp = await api.postInventory2Receipt(tenantId, {
        item_id: itemId,
        warehouse_id: warehouseId,
        uom: 'EA',
        quantity: qty,
        unit_cost: '1.00',
      });
      const sl = await api.getInventoryStockLevel(tenantId, itemId, warehouseId);
      setResult(`Receipt ${resp.movement_id.slice(0, 8)}… posted; on hand now ${sl.quantity}`);
      setLevel(`On hand ${sl.quantity}, reserved ${sl.reserved_qty}, available ${sl.available_qty}`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'posting failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  const transfer = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const resp = await api.postInventory2Transfer(tenantId, {
        item_id: itemId,
        from_warehouse_id: warehouseId,
        to_warehouse_id: toWarehouse,
        uom: 'EA',
        quantity: qty,
      });
      const sl = await api.getInventoryStockLevel(tenantId, itemId, warehouseId);
      setResult(`Transfer ${resp.movement_id.slice(0, 8)}… posted; source warehouse now holds ${sl.quantity}`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'transfer failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  const btnStyle: React.CSSProperties = { ...baseStyle, padding: `${tokens.space2} ${tokens.space4}`, backgroundColor: tokens.accent, color: '#fff', border: 'none', borderRadius: tokens.radiusMd, cursor: 'pointer' };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Stock level by location">
        <form onSubmit={(e) => { e.preventDefault(); checkLevel(); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Item ID">
            <Input value={itemId} onChange={(e) => setItemId(e.target.value)} required aria-label="Item ID" />
          </Row>
          <Row label="Warehouse ID">
            <Input value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)} required aria-label="Warehouse ID" />
          </Row>
          <div><button type="submit" disabled={busy || !itemId || !warehouseId} style={btnStyle}>{busy ? 'Checking…' : 'Check level'}</button></div>
        </form>
      </Card>
      {level ? <div role="status" style={baseStyle}>{level}</div> : null}
      <Card title="Post receipt">
        <form onSubmit={receive} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Quantity received">
            <Input value={qty} onChange={(e) => setQty(e.target.value)} required aria-label="Quantity received" inputMode="decimal" />
          </Row>
          <div><button type="submit" disabled={busy || !itemId || !warehouseId || !qty} style={btnStyle}>{busy ? 'Posting…' : 'Post receipt'}</button></div>
          <Msg text={result} ok={ok} />
        </form>
      </Card>
      <Card title="Transfer between warehouses">
        <form onSubmit={transfer} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Destination warehouse ID">
            <Input value={toWarehouse} onChange={(e) => setToWarehouse(e.target.value)} required aria-label="Destination warehouse ID" />
          </Row>
          <div><button type="submit" disabled={busy || !itemId || !warehouseId || !toWarehouse || !qty} style={btnStyle}>{busy ? 'Transferring…' : 'Transfer'}</button></div>
          <Msg text={result} ok={ok} />
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Reservations: hold available stock against a sales order, fulfill or cancel.
// ---------------------------------------------------------------------------

export function ReservationsPanel({ tenantId }: { tenantId: string }) {
  const [itemId, setItemId] = React.useState('');
  const [warehouseId, setWarehouseId] = React.useState('');
  const [qty, setQty] = React.useState('');
  const [reservationId, setReservationId] = React.useState('');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const submit = async (action: 'create' | 'fulfill' | 'cancel') => {
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      if (action === 'create') {
        const resp = await api.createReservation(tenantId, {
          item_id: itemId,
          warehouse_id: warehouseId,
          uom: 'EA',
          quantity: qty,
        });
        setResult(`Reservation ${resp.id.slice(0, 8)}… is ${resp.status}`);
        setReservationId(resp.id);
      } else {
        const resp = action === 'fulfill'
          ? await api.fulfillReservation(tenantId, reservationId)
          : await api.cancelReservation(tenantId, reservationId);
        setResult(`Reservation ${resp.id.slice(0, 8)}… is now ${resp.status}`);
      }
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'operation failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  const btnStyle: React.CSSProperties = { ...baseStyle, padding: `${tokens.space2} ${tokens.space4}`, backgroundColor: tokens.accent, color: '#fff', border: 'none', borderRadius: tokens.radiusMd, cursor: 'pointer' };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Create reservation">
        <form onSubmit={(e) => { e.preventDefault(); submit('create'); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Item ID">
            <Input value={itemId} onChange={(e) => setItemId(e.target.value)} required aria-label="Item ID" />
          </Row>
          <Row label="Warehouse ID">
            <Input value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)} required aria-label="Warehouse ID" />
          </Row>
          <Row label="Quantity to reserve">
            <Input value={qty} onChange={(e) => setQty(e.target.value)} required aria-label="Quantity to reserve" inputMode="decimal" />
          </Row>
          <div><button type="submit" disabled={busy || !itemId || !warehouseId || !qty} style={btnStyle}>{busy ? 'Reserving…' : 'Reserve stock'}</button></div>
        </form>
      </Card>
      <Card title="Fulfil or release reservation">
        <form onSubmit={(e) => { e.preventDefault(); submit('fulfill'); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Reservation ID">
            <Input value={reservationId} onChange={(e) => setReservationId(e.target.value)} required aria-label="Reservation ID" />
          </Row>
          <div style={{ display: 'flex', gap: tokens.space3 }}>
            <button type="submit" disabled={busy || !reservationId} style={btnStyle}>{busy ? 'Working…' : 'Fulfil'}</button>
            <button type="button" disabled={busy || !reservationId} onClick={() => submit('cancel')} style={{ ...btnStyle, backgroundColor: tokens.danger }}>{busy ? 'Working…' : 'Cancel'}</button>
          </div>
          <Msg text={result} ok={ok} />
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Stock moves: read-only ledger of the latest movements.
// ---------------------------------------------------------------------------

export function MovementsPanel({ tenantId }: { tenantId: string }) {
  const [movements, setMovements] = React.useState<InventoryMovement[]>([]);
  const [error, setError] = React.useState('');

  React.useEffect(() => {
    api.listInventoryMovements(tenantId)
      .then((r) => { setMovements(r.items); setError(''); })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load movements'));
  }, [tenantId]);

  return (
    <Card title="Stock moves">
      {error ? (
        <div role="alert" style={{ ...baseStyle, color: tokens.danger }}>{error}</div>
      ) : movements.length === 0 ? (
        <div role="status" style={{ ...baseStyle, color: tokens.fgMuted }}>No stock movements recorded yet.</div>
      ) : (
        <table style={{ ...baseStyle, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>{['Type', 'Item', 'Quantity', 'UoM', 'Reference'].map((h) => <th key={h} scope="col" style={thStyle}>{h}</th>)}</tr>
          </thead>
          <tbody>
            {movements.map((m) => (
              <tr key={m.id}>
                <td style={tdStyle}>{m.movement_type}</td>
                <td style={tdStyle}>{m.item_id.slice(0, 8)}…</td>
                <td style={tdStyle}>{m.quantity}</td>
                <td style={tdStyle}>{m.uom}</td>
                <td style={tdStyle}>{m.reference_doc ?? '—'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Warehouse (EWM): putaway strategies and cycle counting.
// ---------------------------------------------------------------------------

export function WarehousePanel({ tenantId }: { tenantId: string }) {
  const [warehouseId, setWarehouseId] = React.useState('');
  const [strategies, setStrategies] = React.useState<PutawayStrategy[]>([]);
  const [plans, setPlans] = React.useState<CycleCountPlan[]>([]);
  const [strategyName, setStrategyName] = React.useState('');
  const [planName, setPlanName] = React.useState('');
  const [taskId, setTaskId] = React.useState('');
  const [counted, setCounted] = React.useState('');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const load = React.useCallback(() => {
    if (!warehouseId) return;
    api.listPutawayStrategies(tenantId, warehouseId)
      .then((r) => setStrategies(r.items))
      .catch(() => setStrategies([]));
    api.listCycleCountPlans(tenantId)
      .then((r) => setPlans(r.items))
      .catch(() => setPlans([]));
  }, [tenantId, warehouseId]);

  React.useEffect(() => { load(); }, [load]);

  const submit = async (action: 'putaway' | 'plan' | 'complete') => {
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      if (action === 'putaway') {
        const resp = await api.createPutawayStrategy(tenantId, {
          warehouse_id: warehouseId,
          name: strategyName,
          strategy_type: 'next_empty_bin',
          priority: 10,
          config: {},
        });
        setResult(`Putaway strategy ${resp.name} (${resp.strategy_type}) created`);
      } else if (action === 'plan') {
        const resp = await api.createCycleCountPlan(tenantId, {
          warehouse_id: warehouseId,
          name: planName,
          frequency: 'monthly',
          selection_criteria: {},
          bins_per_run: 5,
        });
        setResult(`Cycle count plan ${resp.name} created (${resp.frequency}, ${resp.bins_per_run} bins/run)`);
      } else {
        const resp = await api.completeCycleCountTask(tenantId, taskId, counted, tenantId);
        setResult(`Task ${resp.id.slice(0, 8)}… ${resp.status}${resp.variance ? `, variance ${resp.variance}` : ''}`);
      }
      setOk(true);
      load();
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'operation failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  const btnStyle: React.CSSProperties = { ...baseStyle, padding: `${tokens.space2} ${tokens.space4}`, backgroundColor: tokens.accent, color: '#fff', border: 'none', borderRadius: tokens.radiusMd, cursor: 'pointer' };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Warehouse">
        <Row label="Warehouse ID">
          <Input value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)} required aria-label="Warehouse ID" />
        </Row>
      </Card>
      <Card title="Putaway strategies">
        <form onSubmit={(e) => { e.preventDefault(); submit('putaway'); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Strategy name">
            <Input value={strategyName} onChange={(e) => setStrategyName(e.target.value)} required aria-label="Strategy name" />
          </Row>
          <div><button type="submit" disabled={busy || !warehouseId || !strategyName} style={btnStyle}>{busy ? 'Creating…' : 'Create next-empty-bin strategy'}</button></div>
        </form>
        {strategies.length === 0 ? (
          <div role="status" style={{ ...baseStyle, color: tokens.fgMuted }}>No putaway strategies for this warehouse yet.</div>
        ) : (
          <ul style={{ ...baseStyle, paddingLeft: tokens.space4 }}>
            {strategies.map((s) => <li key={s.id}>{s.name} — {s.strategy_type}, priority {s.priority}{s.is_active ? '' : ' (inactive)'}</li>)}
          </ul>
        )}
      </Card>
      <Card title="Cycle counting">
        <form onSubmit={(e) => { e.preventDefault(); submit('plan'); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Plan name">
            <Input value={planName} onChange={(e) => setPlanName(e.target.value)} required aria-label="Plan name" />
          </Row>
          <div><button type="submit" disabled={busy || !warehouseId || !planName} style={btnStyle}>{busy ? 'Creating…' : 'Create monthly plan'}</button></div>
        </form>
        {plans.length > 0 ? (
          <ul style={{ ...baseStyle, paddingLeft: tokens.space4 }}>
            {plans.map((p) => <li key={p.id}>{p.name} — {p.frequency}, {p.bins_per_run} bins/run</li>)}
          </ul>
        ) : null}
        <form onSubmit={(e) => { e.preventDefault(); submit('complete'); }} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
          <Row label="Task ID">
            <Input value={taskId} onChange={(e) => setTaskId(e.target.value)} required aria-label="Task ID" />
          </Row>
          <Row label="Counted quantity">
            <Input value={counted} onChange={(e) => setCounted(e.target.value)} required aria-label="Counted quantity" inputMode="decimal" />
          </Row>
          <div><button type="submit" disabled={busy || !taskId || !counted} style={btnStyle}>{busy ? 'Recording…' : 'Record count'}</button></div>
          <Msg text={result} ok={ok} />
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The inventory view wired into App: the active nav entry picks the page.
// ---------------------------------------------------------------------------

export function InventoryView({ objectApiName, tenantId }: { objectApiName: string; tenantId: string | null }) {
  const tenant = tenantId ?? crypto.randomUUID();
  const obj = objectApiName.toLowerCase();
  if (obj === 'sankasi.inventory') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
        <ItemsPanel tenantId={tenant} />
        <MovementsPanel tenantId={tenant} />
      </div>
    );
  }
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <WarehousePanel tenantId={tenant} />
      <ReservationsPanel tenantId={tenant} />
      <StockPanel tenantId={tenant} />
    </div>
  );
}
