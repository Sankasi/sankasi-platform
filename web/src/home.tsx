// BL4784: Home dashboard — role-based KPI tiles (pipeline, revenue, AR ageing,
// open cases, stock alerts, headcount) with drill-through to the module pages
// and per-user saved layouts via /api/dashboards/home/*. Flat Sankasi tokens.

import React from 'react';
import { tokens } from './tokens';
import { Button, Card } from './components';
import { api } from './api';

export interface Kpi {
  key: string;
  label: string;
  value: number;
  detail: string;
}

interface HomeKpisResponse {
  role: string;
  kpis: Kpi[];
}

interface LayoutResponse {
  user_id: string;
  layout: { order?: string[]; hidden?: string[] };
}

export const KPI_DRILLDOWN: Record<string, string> = {
  pipeline: 'opportunity',
  revenue: 'sankasi.reports',
  ar_ageing: 'sankasi.reports',
  open_cases: 'service-cases',
  stock_alerts: 'sankasi.manufacturing',
  headcount: 'employee',
};

export function formatKpiValue(value: number): string {
  if (Math.abs(value) >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (Math.abs(value) >= 1_000) return `${(value / 1_000).toFixed(1)}k`;
  return String(Math.round(value * 100) / 100);
}

/** Apply the saved layout: order tiles, drop hidden ones. */
export function applyLayout(kpis: Kpi[], layout: { order?: string[]; hidden?: string[] }): Kpi[] {
  const hidden = new Set(layout.hidden || []);
  const visible = kpis.filter((k) => !hidden.has(k.key));
  if (!layout.order || layout.order.length === 0) return visible;
  const byKey = new Map(visible.map((k) => [k.key, k]));
  const ordered: Kpi[] = [];
  for (const key of layout.order) {
    const k = byKey.get(key);
    if (k) {
      ordered.push(k);
      byKey.delete(key);
    }
  }
  ordered.push(...byKey.values());
  return ordered;
}

export class DashApi {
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

  homeKpis(role = 'admin') {
    return this.request<HomeKpisResponse>(`/dashboards/home?role=${encodeURIComponent(role)}`);
  }

  getLayout(userId: string) {
    return this.request<LayoutResponse>(`/dashboards/home/layout?user_id=${encodeURIComponent(userId)}`);
  }

  saveLayout(userId: string, layout: { order?: string[]; hidden?: string[] }) {
    return this.request<LayoutResponse>(
      `/dashboards/home/layout?user_id=${encodeURIComponent(userId)}`,
      { method: 'PUT', body: JSON.stringify({ layout }) },
    );
  }
}

export const dashApi = new DashApi();

// ---------------------------------------------------------------------------
// KPI tile
// ---------------------------------------------------------------------------

const tileStyle: React.CSSProperties = {
  padding: tokens.space4,
  borderRadius: tokens.radiusMd,
  border: `1px solid ${tokens.border}`,
  backgroundColor: tokens.bgRaised,
  textAlign: 'left',
  cursor: 'pointer',
  color: tokens.fg,
  fontFamily: tokens.fontFamily,
  minWidth: '160px',
};

export function KpiTile({ kpi, onOpen }: { kpi: Kpi; onOpen: (target: string) => void }) {
  return (
    <button
      type="button"
      style={tileStyle}
      onClick={() => onOpen(KPI_DRILLDOWN[kpi.key] || '')}
      aria-label={`${kpi.label}: ${kpi.value}. Open details`}
    >
      <div style={{ fontSize: tokens.fontSizeSm, color: tokens.fgMuted }}>{kpi.label}</div>
      <div style={{ fontSize: '1.6rem', fontWeight: 600, margin: `${tokens.space2} 0` }}>
        {formatKpiValue(kpi.value)}
      </div>
      <div style={{ fontSize: tokens.fontSizeSm, color: tokens.fgMuted }}>{kpi.detail}</div>
    </button>
  );
}

// ---------------------------------------------------------------------------
// Home page
// ---------------------------------------------------------------------------

export function HomePage({ userId, onOpenObject }: { userId: string; onOpenObject: (apiName: string) => void }) {
  const [kpis, setKpis] = React.useState<Kpi[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [savedNote, setSavedNote] = React.useState('');

  const load = React.useCallback(() => {
    setLoading(true);
    setError('');
    Promise.all([dashApi.homeKpis('admin'), dashApi.getLayout(userId)])
      .then(([home, layout]) => setKpis(applyLayout(home.kpis, layout.layout)))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load dashboard'))
      .finally(() => setLoading(false));
  }, [userId]);

  React.useEffect(() => { load(); }, [load]);

  const saveDefaultLayout = async () => {
    try {
      await dashApi.saveLayout(userId, { order: kpis.map((k) => k.key) });
      setSavedNote('Layout saved');
    } catch {
      setSavedNote('');
      setError('Failed to save layout');
    }
  };

  if (loading) return <div style={{ color: tokens.fgMuted, padding: tokens.space4 }}>Loading dashboard…</div>;
  if (error) {
    return (
      <div role="alert" style={{ padding: tokens.space4 }}>
        <div style={{ color: tokens.danger, marginBottom: tokens.space3 }}>{error}</div>
        <Button onClick={load}>Retry</Button>
      </div>
    );
  }

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: tokens.space4 }}>
        <h2 style={{ fontSize: tokens.fontSizeXl, color: tokens.fg }}>Home</h2>
        <div style={{ display: 'flex', gap: tokens.space3, alignItems: 'center' }}>
          {savedNote && <span aria-live="polite" style={{ color: tokens.success, fontSize: tokens.fontSizeSm }}>{savedNote}</span>}
          <Button onClick={saveDefaultLayout}>Save layout</Button>
        </div>
      </div>
      {kpis.length === 0 ? (
        <Card title="No KPI tiles yet">
          <div style={{ color: tokens.fgMuted }}>
            No dashboard tiles are configured for your role yet.
          </div>
        </Card>
      ) : (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(140px, 1fr))',
            gap: tokens.space4,
          }}
          aria-label="KPI tiles"
        >
          {kpis.map((k) => (
            <KpiTile key={k.key} kpi={k} onOpen={(target) => target && onOpenObject(target)} />
          ))}
        </div>
      )}
    </div>
  );
}
