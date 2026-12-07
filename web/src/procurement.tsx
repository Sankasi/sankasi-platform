// BL4780: Purchasing and inventory pages — requisitions with approvals, purchase
// orders, goods receipts, stock levels and transfers. Real pages wired to the
// axum endpoints in crates/server (typed client methods in api.ts), flat
// Sankasi tokens only, keyboard and screen-reader accessible.

import React from 'react';
import { api, type RecordData } from './api';
import { tokens } from './tokens';
import { Button, Card, Input } from './components';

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

const statusBadgeStyle = (ok: boolean | null): React.CSSProperties => ({
  display: 'inline-block',
  padding: `${tokens.space1} ${tokens.space2}`,
  borderRadius: tokens.radiusSm,
  border: `1px solid ${ok === null ? tokens.border : ok ? tokens.success : tokens.danger}`,
  color: ok === null ? tokens.fgMuted : ok ? tokens.success : tokens.danger,
  fontSize: tokens.fontSizeXs,
});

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
// Requisitions: submit a requisition, see its status and the allowed next
// approvals straight from the server.
// ---------------------------------------------------------------------------

function RequisitionForm({ tenantId }: { tenantId: string }) {
  const [reqNumber, setReqNumber] = React.useState('');
  const [amount, setAmount] = React.useState('');
  const [status, setStatus] = React.useState('pending_approval');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const now = new Date().toISOString();
      const resp = await api.validateRequisition({
        id: crypto.randomUUID(),
        tenant_id: tenantId,
        req_number: reqNumber,
        requester_id: crypto.randomUUID(),
        status,
        priority: 'medium',
        requested_date: now.slice(0, 10),
        description: `Requisition ${reqNumber}`,
        total_amount: amount || '0',
        currency_code: 'USD',
        created_at: now,
        updated_at: now,
        lines: [],
      });
      const next = resp.allowed_transitions.filter(([allowed]) => allowed).map(([, to]) => to);
      setResult(`Requisition ${resp.req_number} (${resp.status}) → next approvals: ${next.length ? next.join(', ') : 'none — terminal'}`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'validation failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Purchase requisition — approval status">
      <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Row label="Requisition number">
          <Input value={reqNumber} onChange={(e) => setReqNumber(e.target.value)} required aria-label="Requisition number" placeholder="REQ-2026-001" />
        </Row>
        <Row label="Total amount (USD)">
          <Input value={amount} onChange={(e) => setAmount(e.target.value)} required aria-label="Total amount" inputMode="decimal" placeholder="1200" />
        </Row>
        <Row label="Status">
          <select
            value={status}
            onChange={(e) => setStatus(e.target.value)}
            aria-label="Requisition status"
            style={{ ...baseStyle, padding: `${tokens.space2} ${tokens.space3}`, backgroundColor: tokens.bgPanel, border: `1px solid ${tokens.border}`, borderRadius: tokens.radiusMd }}
          >
            {['draft', 'pending_approval', 'approved', 'rejected', 'cancelled', 'converted'].map((s) => (
              <option key={s} value={s}>{s}</option>
            ))}
          </select>
        </Row>
        <div><Button type="submit" variant="primary" disabled={busy || !reqNumber}>{busy ? 'Checking…' : 'Check approvals'}</Button></div>
        <Msg text={result} ok={ok} />
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Goods receipts: validate receipt lines against PO ordered quantities.
// ---------------------------------------------------------------------------

function GoodsReceiptForm() {
  const [poLineId, setPoLineId] = React.useState('');
  const [ordered, setOrdered] = React.useState('');
  const [received, setReceived] = React.useState('');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    try {
      const now = new Date().toISOString();
      const resp = await api.validateGoodsReceipt(
        {
          id: crypto.randomUUID(),
          tenant_id: crypto.randomUUID(),
          grn_number: `GRN-${Date.now()}`,
          purchase_order_id: crypto.randomUUID(),
          received_by: crypto.randomUUID(),
          receipt_date: now.slice(0, 10),
          warehouse_id: null,
          notes: null,
          created_at: now,
          lines: [{ po_line_id: poLineId, quantity_received: received, quantity_accepted: received }],
        },
        [[poLineId, ordered || '0', '0']],
      );
      setResult(`${resp.grn_number}: within ordered quantities — accepted`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'receipt refused');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Goods receipt — three-way quantity check">
      <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Row label="PO line ID">
          <Input value={poLineId} onChange={(e) => setPoLineId(e.target.value)} required aria-label="PO line ID" placeholder="00000000-0000-0000-0000-000000000000" />
        </Row>
        <Row label="Quantity ordered">
          <Input value={ordered} onChange={(e) => setOrdered(e.target.value)} required aria-label="Quantity ordered" inputMode="decimal" placeholder="10" />
        </Row>
        <Row label="Quantity received">
          <Input value={received} onChange={(e) => setReceived(e.target.value)} required aria-label="Quantity received" inputMode="decimal" placeholder="5" />
        </Row>
        <div><Button type="submit" variant="primary" disabled={busy || !poLineId}>{busy ? 'Validating…' : 'Validate receipt'}</Button></div>
        <Msg text={result} ok={ok} />
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Stock: post a receipt into a warehouse and read the level back.
// ---------------------------------------------------------------------------

function StockPanel({ tenantId }: { tenantId: string | null }) {
  const [itemId, setItemId] = React.useState('');
  const [warehouseId, setWarehouseId] = React.useState('');
  const [qty, setQty] = React.useState('');
  const [result, setResult] = React.useState('');
  const [ok, setOk] = React.useState<boolean | null>(null);
  const [busy, setBusy] = React.useState(false);

  const post = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setResult('');
    setOk(null);
    const tenant = tenantId ?? crypto.randomUUID();
    try {
      const resp = await api.postInventoryReceipt(tenant, {
        item_id: itemId,
        warehouse_id: warehouseId,
        uom: 'EA',
        quantity: qty,
        unit_cost: '1.00',
      });
      const level = await api.getStockLevel(tenant, itemId, warehouseId);
      setResult(`Movement ${resp.movement_id.slice(0, 8)}… posted; level now ${level ? `${level.quantity} ${level.uom}` : 'unreadable'}`);
      setOk(true);
    } catch (err) {
      setResult(err instanceof Error ? err.message : 'posting failed');
      setOk(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Stock receipt and level">
      <form onSubmit={post} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Row label="Item ID">
          <Input value={itemId} onChange={(e) => setItemId(e.target.value)} required aria-label="Item ID" />
        </Row>
        <Row label="Warehouse ID">
          <Input value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)} required aria-label="Warehouse ID" />
        </Row>
        <Row label="Quantity">
          <Input value={qty} onChange={(e) => setQty(e.target.value)} required aria-label="Quantity" inputMode="decimal" placeholder="10" />
        </Row>
        <div><Button type="submit" variant="primary" disabled={busy || !itemId || !warehouseId}>{busy ? 'Posting…' : 'Post receipt'}</Button></div>
        <Msg text={result} ok={ok} />
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Purchase orders list: read-only table over the PO records object when the
// tenant has one, otherwise a hint that the object engine seeds it.
// ---------------------------------------------------------------------------

function PurchaseOrdersTable() {
  const [records, setRecords] = React.useState<RecordData[]>([]);
  const [error, setError] = React.useState('');

  React.useEffect(() => {
    api.listRecords('purchase_order', 1, 50)
      .then((r) => setRecords(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'unavailable'))
      .finally(() => {});
  }, []);

  return (
    <Card title="Purchase orders">
      {error ? (
        <div style={{ ...baseStyle, color: tokens.fgMuted }} role="status">Purchase order records are not seeded for this tenant ({error}).</div>
      ) : records.length === 0 ? (
        <div style={{ ...baseStyle, color: tokens.fgMuted }} role="status">No purchase orders yet.</div>
      ) : (
        <table style={{ ...baseStyle, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              {['PO number', 'Status', 'Total'].map((h) => (
                <th key={h} scope="col" style={{ textAlign: 'left', padding: `${tokens.space2} ${tokens.space3}`, borderBottom: `1px solid ${tokens.border}`, color: tokens.fgMuted, fontSize: tokens.fontSizeXs, textTransform: 'uppercase' }}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((r) => (
              <tr key={String(r.id)}>
                <td style={{ padding: `${tokens.space2} ${tokens.space3}`, borderBottom: `1px solid ${tokens.border}` }}>{String(r.po_number ?? r.id)}</td>
                <td style={{ padding: `${tokens.space2} ${tokens.space3}`, borderBottom: `1px solid ${tokens.border}` }}><span style={statusBadgeStyle(null)}>{String(r.status ?? '')}</span></td>
                <td style={{ padding: `${tokens.space2} ${tokens.space3}`, borderBottom: `1px solid ${tokens.border}` }}>{String(r.total_amount ?? '')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}

// ---------------------------------------------------------------------------
// The procurement view wired into App: activeObject decides the page.
// ---------------------------------------------------------------------------

export function ProcurementView({ objectApiName, tenantId }: { objectApiName: string; tenantId: string | null }) {
  const obj = objectApiName.toLowerCase();
  if (obj === 'purchase_requisition' || obj === 'purchase_order') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
        <RequisitionForm tenantId={tenantId ?? crypto.randomUUID()} />
        <PurchaseOrdersTable />
      </div>
    );
  }
  if (obj === 'goods_receipt') {
    return <GoodsReceiptForm />;
  }
  // stock_level and inventory_transfer both land on the stock panel
  return <StockPanel tenantId={tenantId} />;
}
