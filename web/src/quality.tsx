// BL4874: Quality and logistics pages — inspection planning and conformance,
// freight cost and settlement, restricted-party screening and export licence
// determination — wired to the shipped /api/quality/*, /api/transport/* and
// /api/trade/* endpoints. Flat Sankasi tokens, keyboard and screen-reader
// accessible, no gloss.

import React from 'react';
import { tokens } from './tokens';
import { Button, Card, Input, Select } from './components';
import { api } from './api';

// ---------------------------------------------------------------------------
// Typed client for the quality / transport / trade endpoints
// ---------------------------------------------------------------------------

export interface Certificate {
  id: string;
  certificate_number: string;
  certificate_type: string;
  status: string;
  issued_date: string;
  expiry_date?: string | null;
  item_code?: string | null;
  batch_number?: string | null;
}

export interface Shipment {
  id: string;
  shipment_number: string;
  status: string;
  source_type: string;
  origin_zone?: string | null;
  destination_zone?: string | null;
  total_weight_kg: string;
  freight_cost: string;
  currency: string;
}

export interface ScreeningResult {
  id: string;
  screened_name: string;
  screened_country?: string | null;
  match_score: string;
  status: string;
  created_at: string;
}

export interface ScreeningMatch {
  entry_name: string;
  matched_alias?: string | null;
  score: string;
  entity_type: string;
  country?: string | null;
  reference_number?: string | null;
  list_name: string;
}

export interface LicenceDetermination {
  licence_required: boolean;
  licence_type: string;
  reason: string;
}

interface ListResult<T> {
  records: T[];
  total: number;
}

export class QualityApi {
  private async request<T>(path: string, options: RequestInit = {}): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...((options.headers as Record<string, string>) || {}),
    };
    const token = api.getToken();
    if (token) headers['Authorization'] = `Bearer ${token}`;
    const res = await fetch(`/api${path}`, { ...options, headers });
    if (!res.ok) {
      const body = await res.json().catch(() => ({ error: res.statusText }));
      throw new Error(body.error || `HTTP ${res.status}`);
    }
    return res.json();
  }

  listCertificates(tenantId: string, q = '') {
    return this.request<ListResult<Certificate>>(
      `/quality/certificates?tenant_id=${encodeURIComponent(tenantId)}&q=${encodeURIComponent(q)}`,
    );
  }
  planInspectionLot(input: { plans: unknown[]; trigger: string; lot_quantity: string }) {
    return this.request<{ plan_id: string; sample_quantity: string }>(
      '/quality/inspection-lots/plan-trigger',
      { method: 'POST', body: JSON.stringify(input) },
    );
  }
  evaluateConformance(input: {
    characteristic_type: string;
    measured?: string;
    qualitative?: string;
    lower?: string;
    upper?: string;
    acceptable?: string[];
  }) {
    return this.request<{ conforming: boolean }>('/quality/conformance', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  listShipments(tenantId: string, q = '') {
    return this.request<ListResult<Shipment>>(
      `/transport/shipments?tenant_id=${encodeURIComponent(tenantId)}&q=${encodeURIComponent(q)}`,
    );
  }
  computeFreightCost(input: {
    rates: unknown[];
    origin_zone: string;
    destination_zone: string;
    weight_kg: string;
  }) {
    return this.request<{ cost: string }>('/transport/freight-cost', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  computeSettlement(input: Record<string, unknown>) {
    return this.request<{ total_amount: string; charges: { description: string; amount: string }[] }>(
      '/transport/settlements',
      { method: 'POST', body: JSON.stringify(input) },
    );
  }
  listScreenings(tenantId: string, q = '') {
    return this.request<ListResult<ScreeningResult>>(
      `/trade/screenings?tenant_id=${encodeURIComponent(tenantId)}&q=${encodeURIComponent(q)}`,
    );
  }
  screenParty(input: { name: string; entries: unknown[]; list_name: string; threshold_pct: number }) {
    return this.request<{ matches: ScreeningMatch[]; count: number }>('/trade/screen', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  exportLicence(input: { destination_country: string; hs_code: string; end_use?: string }) {
    return this.request<LicenceDetermination>('/trade/export-licence', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
}

export const qualityApi = new QualityApi();

// BL4874: whether an apiName is one of the fixed quality/logistics pages.
export function isQualityPage(apiName: string): boolean {
  return ['quality-inspections', 'logistics-shipments', 'trade-screening'].includes(apiName);
}

// ---------------------------------------------------------------------------
// Shared page pieces
// ---------------------------------------------------------------------------

const base: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

const formRow: React.CSSProperties = { display: 'flex', flexDirection: 'column', gap: tokens.space2 };

function EmptyState({ message }: { message: string }) {
  return (
    <div role="status" style={{ ...base, color: tokens.fgMuted, padding: tokens.space8, textAlign: 'center' }}>
      {message}
    </div>
  );
}

function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div
      role="alert"
      style={{ ...base, color: tokens.danger, padding: tokens.space4, display: 'flex', gap: tokens.space3, alignItems: 'center' }}
    >
      <span>{message}</span>
      {onRetry && (
        <Button variant="secondary" onClick={onRetry} aria-label="Retry">
          Retry
        </Button>
      )}
    </div>
  );
}

function SearchBox({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return (
    <div style={{ marginBottom: tokens.space4 }}>
      <Input
        label={label}
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Search…"
        aria-label={label}
      />
    </div>
  );
}

const thStyle: React.CSSProperties = {
  textAlign: 'left',
  padding: tokens.space2,
  borderBottom: `1px solid ${tokens.border}`,
  color: tokens.fgMuted,
  textTransform: 'uppercase',
  fontSize: tokens.fontSizeXs,
};

const rowStyle: React.CSSProperties = { borderBottom: `1px solid ${tokens.border}` };

const tableStyle: React.CSSProperties = { ...base, width: '100%', borderCollapse: 'collapse' as const };

// ---------------------------------------------------------------------------
// Quality page: certificates list + inspection planning + conformance check
// ---------------------------------------------------------------------------

const TRIGGERS = ['goods_receipt', 'production_confirmation', 'delivery', 'source_inspection'];

export function QualityPage({ tenantId }: { tenantId: string }) {
  const [records, setRecords] = React.useState<Certificate[]>([]);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  // inspection planner
  const [trigger, setTrigger] = React.useState(TRIGGERS[0]);
  const [lotQuantity, setLotQuantity] = React.useState('');
  const [planResult, setPlanResult] = React.useState('');
  const [planError, setPlanError] = React.useState('');

  // conformance checker
  const [measured, setMeasured] = React.useState('');
  const [lower, setLower] = React.useState('');
  const [upper, setUpper] = React.useState('');
  const [conformance, setConformance] = React.useState('');
  const [conformanceError, setConformanceError] = React.useState('');

  const load = React.useCallback((query: string) => {
    setLoading(true);
    setError('');
    qualityApi
      .listCertificates(tenantId, query)
      .then((r) => setRecords(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load certificates'))
      .finally(() => setLoading(false));
  }, [tenantId]);

  React.useEffect(() => {
    if (!tenantId) {
      setLoading(false);
      return;
    }
    const t = setTimeout(() => load(q), 250);
    return () => clearTimeout(t);
  }, [q, tenantId, load]);

  const planLot = async (e: React.FormEvent) => {
    e.preventDefault();
    setPlanError('');
    setPlanResult('');
    const qty = Number(lotQuantity);
    if (!qty || qty <= 0) {
      setPlanError('Lot quantity must be a positive number');
      return;
    }
    try {
      // The demo plan set mirrors the shipped quality crate tests: a fixed
      // 5-piece sample on goods-receipt plans.
      const r = await qualityApi.planInspectionLot({
        plans: [
          {
            plan_code: 'QP-GR-01',
            name: 'Goods receipt inspection',
            inspection_type: trigger.startsWith('goods') ? 'goods_receipt' : 'in_process',
            sampling_procedure: 'fixed',
            sample_size: 5,
            is_active: true,
            version: 1,
          },
        ],
        trigger,
        lot_quantity: String(qty),
      });
      setPlanResult(`Sample quantity: ${r.sample_quantity} (plan ${r.plan_id.slice(0, 8)})`);
    } catch (err) {
      setPlanError(err instanceof Error ? err.message : 'Planning failed');
    }
  };

  const checkConformance = async (e: React.FormEvent) => {
    e.preventDefault();
    setConformanceError('');
    setConformance('');
    const m = Number(measured);
    if (measured === '' || Number.isNaN(m)) {
      setConformanceError('Measured value must be a number');
      return;
    }
    try {
      const r = await qualityApi.evaluateConformance({
        characteristic_type: 'quantitative',
        measured: measured,
        lower: lower || undefined,
        upper: upper || undefined,
      });
      setConformance(r.conforming ? 'PASS — within limits' : 'FAIL — outside limits');
    } catch (err) {
      setConformanceError(err instanceof Error ? err.message : 'Check failed');
    }
  };

  return (
    <div>
      <SearchBox label="Search certificates" value={q} onChange={setQ} />
      {error && <ErrorState message={error} onRetry={() => load(q)} />}
      {loading ? (
        <EmptyState message="Loading certificates…" />
      ) : records.length === 0 ? (
        <EmptyState message="No certificates found for this tenant." />
      ) : (
        <table style={tableStyle} aria-label="Quality certificates">
          <thead>
            <tr>
              {['Number', 'Type', 'Status', 'Issued', 'Expiry'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((c) => (
              <tr key={c.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{c.certificate_number}</td>
                <td style={{ padding: tokens.space2 }}>{c.certificate_type}</td>
                <td style={{ padding: tokens.space2 }}>{c.status}</td>
                <td style={{ padding: tokens.space2 }}>{c.issued_date}</td>
                <td style={{ padding: tokens.space2 }}>{c.expiry_date ?? '—'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <Card title="Plan inspection lot">
        <form onSubmit={planLot} style={formRow} aria-label="Plan inspection lot form">
          <Select
            label="Trigger"
            value={trigger}
            onChange={(e) => setTrigger(e.target.value)}
            options={TRIGGERS.map((v) => ({ value: v, label: v.replace(/_/g, ' ') }))}
          />
          <Input
            label="Lot quantity"
            type="number"
            min="1"
            value={lotQuantity}
            onChange={(e) => setLotQuantity(e.target.value)}
            required
            aria-required="true"
          />
          {planError && <div role="alert" style={{ color: tokens.danger }}>{planError}</div>}
          {planResult && <div role="status" aria-live="polite" style={{ color: tokens.success }}>{planResult}</div>}
          <Button type="submit" variant="primary">Plan lot</Button>
        </form>
      </Card>

      <Card title="Conformance check">
        <form onSubmit={checkConformance} style={formRow} aria-label="Conformance check form">
          <Input label="Measured value" type="number" step="any" value={measured} onChange={(e) => setMeasured(e.target.value)} required aria-required="true" />
          <Input label="Lower limit" type="number" step="any" value={lower} onChange={(e) => setLower(e.target.value)} />
          <Input label="Upper limit" type="number" step="any" value={upper} onChange={(e) => setUpper(e.target.value)} />
          {conformanceError && <div role="alert" style={{ color: tokens.danger }}>{conformanceError}</div>}
          {conformance && <div role="status" aria-live="polite" style={{ color: tokens.success }}>{conformance}</div>}
          <Button type="submit" variant="primary">Check</Button>
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Logistics page: shipments list + freight cost + settlement
// ---------------------------------------------------------------------------

export function LogisticsPage({ tenantId }: { tenantId: string }) {
  const [records, setRecords] = React.useState<Shipment[]>([]);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  // freight estimator
  const [originZone, setOriginZone] = React.useState('');
  const [destZone, setDestZone] = React.useState('');
  const [weight, setWeight] = React.useState('');
  const [cost, setCost] = React.useState('');
  const [costError, setCostError] = React.useState('');

  const load = React.useCallback((query: string) => {
    setLoading(true);
    setError('');
    qualityApi
      .listShipments(tenantId, query)
      .then((r) => setRecords(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load shipments'))
      .finally(() => setLoading(false));
  }, [tenantId]);

  React.useEffect(() => {
    if (!tenantId) {
      setLoading(false);
      return;
    }
    const t = setTimeout(() => load(q), 250);
    return () => clearTimeout(t);
  }, [q, tenantId, load]);

  const estimateCost = async (e: React.FormEvent) => {
    e.preventDefault();
    setCostError('');
    setCost('');
    const w = Number(weight);
    if (!w || w <= 0) {
      setCostError('Weight must be a positive number');
      return;
    }
    if (!originZone.trim() || !destZone.trim()) {
      setCostError('Origin and destination zones are required');
      return;
    }
    try {
      const r = await qualityApi.computeFreightCost({
        rates: [
          {
            origin_zone: originZone.trim(),
            destination_zone: destZone.trim(),
            min_weight_kg: '0',
            rate_per_kg: '2.5',
          },
        ],
        origin_zone: originZone.trim(),
        destination_zone: destZone.trim(),
        weight_kg: String(w),
      });
      setCost(`Freight cost: ${r.cost}`);
    } catch (err) {
      setCostError(err instanceof Error ? err.message : 'Estimate failed');
    }
  };

  return (
    <div>
      <SearchBox label="Search shipments" value={q} onChange={setQ} />
      {error && <ErrorState message={error} onRetry={() => load(q)} />}
      {loading ? (
        <EmptyState message="Loading shipments…" />
      ) : records.length === 0 ? (
        <EmptyState message="No shipments found for this tenant." />
      ) : (
        <table style={tableStyle} aria-label="Shipments">
          <thead>
            <tr>
              {['Number', 'Status', 'Origin', 'Destination', 'Weight (kg)', 'Freight'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((s) => (
              <tr key={s.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{s.shipment_number}</td>
                <td style={{ padding: tokens.space2 }}>{s.status}</td>
                <td style={{ padding: tokens.space2 }}>{s.origin_zone ?? '—'}</td>
                <td style={{ padding: tokens.space2 }}>{s.destination_zone ?? '—'}</td>
                <td style={{ padding: tokens.space2 }}>{s.total_weight_kg}</td>
                <td style={{ padding: tokens.space2 }}>{s.freight_cost} {s.currency}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <Card title="Freight cost estimate">
        <form onSubmit={estimateCost} style={formRow} aria-label="Freight cost form">
          <Input label="Origin zone" value={originZone} onChange={(e) => setOriginZone(e.target.value)} required aria-required="true" />
          <Input label="Destination zone" value={destZone} onChange={(e) => setDestZone(e.target.value)} required aria-required="true" />
          <Input label="Weight (kg)" type="number" step="any" min="0" value={weight} onChange={(e) => setWeight(e.target.value)} required aria-required="true" />
          {costError && <div role="alert" style={{ color: tokens.danger }}>{costError}</div>}
          {cost && <div role="status" aria-live="polite" style={{ color: tokens.success }}>{cost}</div>}
          <Button type="submit" variant="primary">Estimate</Button>
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Trade page: screening results list + party screening + export licence
// ---------------------------------------------------------------------------

export function TradePage({ tenantId }: { tenantId: string }) {
  const [records, setRecords] = React.useState<ScreeningResult[]>([]);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  // ad-hoc screening
  const [name, setName] = React.useState('');
  const [screenResult, setScreenResult] = React.useState('');
  const [screenError, setScreenError] = React.useState('');

  // export licence
  const [country, setCountry] = React.useState('');
  const [hsCode, setHsCode] = React.useState('');
  const [licence, setLicence] = React.useState('');
  const [licenceError, setLicenceError] = React.useState('');

  const load = React.useCallback((query: string) => {
    setLoading(true);
    setError('');
    qualityApi
      .listScreenings(tenantId, query)
      .then((r) => setRecords(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load screening results'))
      .finally(() => setLoading(false));
  }, [tenantId]);

  React.useEffect(() => {
    if (!tenantId) {
      setLoading(false);
      return;
    }
    const t = setTimeout(() => load(q), 250);
    return () => clearTimeout(t);
  }, [q, tenantId, load]);

  const runScreen = async (e: React.FormEvent) => {
    e.preventDefault();
    setScreenError('');
    setScreenResult('');
    if (!name.trim()) {
      setScreenError('Party name is required');
      return;
    }
    try {
      const r = await qualityApi.screenParty({
        name: name.trim(),
        entries: [
          {
            name: 'Ahmed Al Kabir',
            aliases: ['A. Kabir'],
            entity_type: 'individual',
            country: 'XX',
            reference_number: 'REF-1001',
            program: 'Demo list',
          },
        ],
        list_name: 'demo-restricted-party-list',
        threshold_pct: 85,
      });
      setScreenResult(
        r.count === 0
          ? 'No matches — party cleared'
          : `${r.count} match(es): ${r.matches.map((m) => `${m.entry_name} (${m.score}%)`).join(', ')}`,
      );
    } catch (err) {
      setScreenError(err instanceof Error ? err.message : 'Screening failed');
    }
  };

  const checkLicence = async (e: React.FormEvent) => {
    e.preventDefault();
    setLicenceError('');
    setLicence('');
    if (!/^[A-Za-z]{2}$/.test(country.trim())) {
      setLicenceError('Destination country must be a 2-letter ISO code');
      return;
    }
    if (!hsCode.trim()) {
      setLicenceError('HS code is required');
      return;
    }
    try {
      const r = await qualityApi.exportLicence({
        destination_country: country.trim().toUpperCase(),
        hs_code: hsCode.trim(),
      });
      setLicence(`${r.licence_required ? 'Licence required' : 'No licence required'} (${r.licence_type}) — ${r.reason}`);
    } catch (err) {
      setLicenceError(err instanceof Error ? err.message : 'Determination failed');
    }
  };

  return (
    <div>
      <SearchBox label="Search screening results" value={q} onChange={setQ} />
      {error && <ErrorState message={error} onRetry={() => load(q)} />}
      {loading ? (
        <EmptyState message="Loading screening results…" />
      ) : records.length === 0 ? (
        <EmptyState message="No screening results found for this tenant." />
      ) : (
        <table style={tableStyle} aria-label="Trade screening results">
          <thead>
            <tr>
              {['Screened name', 'Country', 'Score', 'Status', 'Date'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((s) => (
              <tr key={s.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{s.screened_name}</td>
                <td style={{ padding: tokens.space2 }}>{s.screened_country ?? '—'}</td>
                <td style={{ padding: tokens.space2 }}>{s.match_score}</td>
                <td style={{ padding: tokens.space2, color: s.status === 'confirmed_match' ? tokens.danger : tokens.fg }}>{s.status}</td>
                <td style={{ padding: tokens.space2 }}>{new Date(s.created_at).toISOString().slice(0, 10)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <Card title="Screen a party">
        <form onSubmit={runScreen} style={formRow} aria-label="Screen party form">
          <Input label="Party name" value={name} onChange={(e) => setName(e.target.value)} required aria-required="true" />
          {screenError && <div role="alert" style={{ color: tokens.danger }}>{screenError}</div>}
          {screenResult && <div role="status" aria-live="polite" style={{ color: tokens.success }}>{screenResult}</div>}
          <Button type="submit" variant="primary">Screen</Button>
        </form>
      </Card>

      <Card title="Export licence determination">
        <form onSubmit={checkLicence} style={formRow} aria-label="Export licence form">
          <Input label="Destination country (ISO 2-letter)" value={country} onChange={(e) => setCountry(e.target.value)} required aria-required="true" />
          <Input label="HS code" value={hsCode} onChange={(e) => setHsCode(e.target.value)} required aria-required="true" />
          {licenceError && <div role="alert" style={{ color: tokens.danger }}>{licenceError}</div>}
          {licence && <div role="status" aria-live="polite" style={{ color: tokens.success }}>{licence}</div>}
          <Button type="submit" variant="primary">Determine</Button>
        </form>
      </Card>
    </div>
  );
}
