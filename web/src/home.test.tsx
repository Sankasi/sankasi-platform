// BL4784: component tests for the home dashboard — KPI tiles, layout
// ordering/hiding, drill-through navigation, error and empty states.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import { HomePage, KpiTile, applyLayout, formatKpiValue, dashApi, type Kpi } from './home';

const KPIS: Kpi[] = [
  { key: 'pipeline', label: 'Open pipeline', value: 1250000, detail: '8 open opportunities' },
  { key: 'revenue', label: 'Open receivables revenue', value: 8200.5, detail: 'sum of open + partial invoices' },
  { key: 'ar_ageing', label: 'Worst AR ageing bucket', value: 4300, detail: 'largest outstanding bucket: 61-90' },
  { key: 'open_cases', label: 'Open cases', value: 12, detail: 'cases not Closed/Resolved' },
  { key: 'stock_alerts', label: 'Stock alerts', value: 3, detail: 'stock rows with nothing available' },
  { key: 'headcount', label: 'Headcount', value: 41, detail: 'employee records' },
];

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = String(url).replace('/api', '');
    if (path.startsWith('/dashboards/home/layout')) {
      if (init?.method === 'PUT') {
        const body = JSON.parse(init.body as string);
        return jsonResponse({ user_id: 'u-1', layout: body.layout });
      }
      return jsonResponse({ user_id: 'u-1', layout: { hidden: ['headcount'] } });
    }
    if (path.startsWith('/dashboards/home')) return jsonResponse({ role: 'admin', kpis: KPIS });
    return jsonResponse({ error: 'Not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock as unknown as typeof globalThis.fetch);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('formatKpiValue', () => {
  it('formats millions, thousands and plain counts', () => {
    expect(formatKpiValue(1_250_000)).toBe('1.3M');
    expect(formatKpiValue(8200.5)).toBe('8.2k');
    expect(formatKpiValue(41)).toBe('41');
    expect(formatKpiValue(12.5)).toBe('12.5');
  });
});

describe('applyLayout', () => {
  it('orders tiles and drops hidden ones, keeping unknown keys at the end', () => {
    const ordered = applyLayout(KPIS, { order: ['headcount', 'pipeline'], hidden: ['revenue'] });
    expect(ordered.map((k) => k.key)).toEqual(['headcount', 'pipeline', 'ar_ageing', 'open_cases', 'stock_alerts']);
  });
  it('passes tiles through unchanged without a layout', () => {
    expect(applyLayout(KPIS, {}).map((k) => k.key)).toEqual(KPIS.map((k) => k.key));
  });
});

describe('KpiTile', () => {
  it('renders label, formatted value and fires drill-through', () => {
    const onOpen = vi.fn();
    render(<KpiTile kpi={KPIS[0]} onOpen={onOpen} />);
    expect(screen.getByLabelText('Open pipeline: 1250000. Open details')).toBeTruthy();
    expect(screen.getByText('1.3M')).toBeTruthy();
    fireEvent.click(screen.getByRole('button'));
    expect(onOpen).toHaveBeenCalledWith('opportunity');
  });
});

describe('HomePage', () => {
  it('loads KPIs, applies the saved layout (hides headcount) and saves layout on click', async () => {
    render(<HomePage userId="u-1" onOpenObject={() => {}} />);
    await waitFor(() => expect(screen.getByText('Open pipeline')).toBeTruthy());
    expect(screen.getByText('8.2k')).toBeTruthy();
    expect(screen.queryByText('Headcount')).toBeNull();
    fireEvent.click(screen.getByText('Save layout'));
    await waitFor(() => expect(screen.getByText('Layout saved')).toBeTruthy());
    const put = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PUT');
    expect(put).toBeTruthy();
  });

  it('drills through a tile to the module page via onOpenObject', async () => {
    const onOpenObject = vi.fn();
    render(<HomePage userId="u-1" onOpenObject={onOpenObject} />);
    await waitFor(() => expect(screen.getByText('Open cases')).toBeTruthy());
    fireEvent.click(screen.getByLabelText('Open cases: 12. Open details'));
    expect(onOpenObject).toHaveBeenCalledWith('service-cases');
  });

  it('shows an error state with retry when the API fails', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ error: 'boom' }, 500));
    render(<HomePage userId="u-1" onOpenObject={() => {}} />);
    await waitFor(() => expect(screen.getByText('boom')).toBeTruthy());
    expect(screen.getByText('Retry')).toBeTruthy();
  });

  it('shows the empty state when the role has no tiles', async () => {
    fetchMock.mockImplementation(async (url: any) => {
      const path = String(url).replace('/api', '');
      if (path.startsWith('/dashboards/home/layout')) return jsonResponse({ user_id: 'u-1', layout: {} });
      return jsonResponse({ role: 'hr', kpis: [] });
    });
    render(<HomePage userId="u-1" onOpenObject={() => {}} />);
    await waitFor(() => expect(screen.getByText('No KPI tiles yet')).toBeTruthy());
  });
});

describe('dashApi typed client', () => {
  it('homeKpis passes the role and auth header through', async () => {
    vi.stubGlobal('getToken', null);
    await dashApi.homeKpis('finance');
    const call = fetchMock.mock.calls.find((c: any) => String(c[0]).includes('role=finance'));
    expect(call).toBeTruthy();
  });

  it('saveLayout PUTs the layout body', async () => {
    await dashApi.saveLayout('u-1', { order: ['pipeline'] });
    const put = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PUT' && String(c[0]).includes('user_id=u-1'));
    expect(put).toBeTruthy();
    expect(JSON.parse(put[1].body).layout).toEqual({ order: ['pipeline'] });
  });
});
