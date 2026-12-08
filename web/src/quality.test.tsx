// BL4874: component tests for the quality and logistics pages —
// certificates + inspection planning + conformance, shipments + freight
// cost, trade screening + export licence. Each page is exercised through
// its real fetch path against the mocked /api/* endpoints.

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import { QualityPage, LogisticsPage, TradePage, qualityApi } from './quality';

const TENANT = '00000000-0000-0000-0000-000000000001';

const CERTS = {
  records: [
    {
      id: 'cert-1',
      certificate_number: 'COA-0001',
      certificate_type: 'certificate_of_analysis',
      status: 'issued',
      issued_date: '2026-06-01',
      expiry_date: '2027-06-01',
      item_code: 'ITEM-1',
      batch_number: 'B-1',
    },
  ],
  total: 1,
};

const SHIPMENTS = {
  records: [
    {
      id: 'sh-1',
      shipment_number: 'SH-0001',
      status: 'in_transit',
      source_type: 'sales_order',
      origin_zone: 'EU',
      destination_zone: 'IN',
      total_weight_kg: '120.5',
      freight_cost: '301.25',
      currency: 'INR',
    },
  ],
  total: 1,
};

const SCREENINGS = {
  records: [
    {
      id: 'scr-1',
      screened_name: 'Ahmed Al Kabor',
      screened_country: 'XX',
      match_score: '92.5',
      status: 'potential_match',
      created_at: '2026-06-01T00:00:00Z',
    },
  ],
  total: 1,
};

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = url.replace('/api', '');
    const body = init?.body ? JSON.parse(init.body as string) : {};
    if (path.startsWith('/quality/certificates?')) return jsonResponse(CERTS);
    if (path === '/quality/inspection-lots/plan-trigger') {
      if (!(Number(body.lot_quantity) > 0)) return jsonResponse({ error: 'lot quantity must be positive' }, 400);
      return jsonResponse({ plan_id: 'p-1', sample_quantity: '5' }, 201);
    }
    if (path === '/quality/conformance') {
      const m = Number(body.measured);
      const lo = Number(body.lower);
      const hi = Number(body.upper);
      return jsonResponse({ conforming: m >= lo && m <= hi });
    }
    if (path.startsWith('/transport/shipments?')) return jsonResponse(SHIPMENTS);
    if (path === '/transport/freight-cost') {
      if (body.origin_zone !== body.rates?.[0]?.origin_zone) return jsonResponse({ error: 'no carrier rate matches the zones and weight' }, 404);
      return jsonResponse({ cost: String(Number(body.weight_kg) * 2.5) });
    }
    if (path.startsWith('/trade/screenings?')) return jsonResponse(SCREENINGS);
    if (path === '/trade/screen') {
      return jsonResponse({ matches: body.name === 'Ahmed Al Kabir' ? [{ entry_name: 'Ahmed Al Kabir', score: '92.5' }] : [], count: body.name === 'Ahmed Al Kabir' ? 1 : 0 });
    }
    if (path === '/trade/export-licence') {
      if (body.hs_code === 'bad') return jsonResponse({ error: 'invalid HS code' }, 400);
      return jsonResponse({ licence_required: body.destination_country === 'KP', licence_type: body.destination_country === 'KP' ? 'individual' : 'none', reason: 'determination' });
    }
    return jsonResponse({ error: 'not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
});

async function typeInto(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe('QualityPage', () => {
  it('lists certificates for the tenant', async () => {
    render(<QualityPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('COA-0001')).toBeTruthy());
    expect(screen.getByText('issued')).toBeTruthy();
    const call = fetchMock.mock.calls.find((c: any) => String(c[0]).includes('/quality/certificates?'));
    expect(String(call[0])).toContain(`tenant_id=${encodeURIComponent(TENANT)}`);
  });

  it('plans an inspection lot and shows the sample quantity', async () => {
    render(<QualityPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Plan lot')).toBeTruthy());
    await typeInto('Lot quantity', '100');
    fireEvent.submit(screen.getByLabelText('Plan inspection lot form'));
    await waitFor(() => expect(screen.getByText(/Sample quantity: 5/)).toBeTruthy());
    const call = fetchMock.mock.calls.find((c: any) => String(c[0]).endsWith('/quality/inspection-lots/plan-trigger'));
    expect(JSON.parse(call[1].body).lot_quantity).toBe('100');
  });

  it('rejects a non-positive lot quantity without a fetch', async () => {
    render(<QualityPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Plan lot')).toBeTruthy());
    await typeInto('Lot quantity', '0');
    fireEvent.submit(screen.getByLabelText('Plan inspection lot form'));
    await waitFor(() => expect(screen.getByText('Lot quantity must be a positive number')).toBeTruthy());
    expect(fetchMock.mock.calls.find((c: any) => String(c[0]).endsWith('/quality/inspection-lots/plan-trigger'))).toBeUndefined();
  });

  it('checks conformance inside and outside the limits', async () => {
    render(<QualityPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Check')).toBeTruthy());
    await typeInto('Measured value', '50');
    await typeInto('Lower limit', '10');
    await typeInto('Upper limit', '100');
    fireEvent.submit(screen.getByLabelText('Conformance check form'));
    await waitFor(() => expect(screen.getByText('PASS — within limits')).toBeTruthy());
    await typeInto('Measured value', '5');
    fireEvent.submit(screen.getByLabelText('Conformance check form'));
    await waitFor(() => expect(screen.getByText('FAIL — outside limits')).toBeTruthy());
  });
});

describe('LogisticsPage', () => {
  it('lists shipments for the tenant', async () => {
    render(<LogisticsPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('SH-0001')).toBeTruthy());
    expect(screen.getByText('in_transit')).toBeTruthy();
    expect(screen.getByText('301.25 INR')).toBeTruthy();
  });

  it('estimates the freight cost from zones and weight', async () => {
    render(<LogisticsPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Estimate')).toBeTruthy());
    await typeInto('Origin zone', 'EU');
    await typeInto('Destination zone', 'IN');
    await typeInto('Weight (kg)', '40');
    fireEvent.submit(screen.getByLabelText('Freight cost form'));
    await waitFor(() => expect(screen.getByText('Freight cost: 100')).toBeTruthy());
  });

  it('validates the freight form fields', async () => {
    render(<LogisticsPage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Estimate')).toBeTruthy());
    fireEvent.submit(screen.getByLabelText('Freight cost form'));
    await waitFor(() => expect(screen.getByText('Weight must be a positive number')).toBeTruthy());
    await typeInto('Weight (kg)', '40');
    fireEvent.submit(screen.getByLabelText('Freight cost form'));
    await waitFor(() => expect(screen.getByText('Origin and destination zones are required')).toBeTruthy());
  });
});

describe('TradePage', () => {
  it('lists screening results for the tenant', async () => {
    render(<TradePage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Ahmed Al Kabor')).toBeTruthy());
    expect(screen.getByText('potential_match')).toBeTruthy();
  });

  it('screens a party and reports matches and clears', async () => {
    render(<TradePage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Screen')).toBeTruthy());
    await typeInto('Party name', 'Ahmed Al Kabir');
    fireEvent.submit(screen.getByLabelText('Screen party form'));
    await waitFor(() => expect(screen.getByText(/1 match\(es\)/)).toBeTruthy());
    await typeInto('Party name', 'Totally Unrelated Corp');
    fireEvent.submit(screen.getByLabelText('Screen party form'));
    await waitFor(() => expect(screen.getByText('No matches — party cleared')).toBeTruthy());
  });

  it('requires a party name for screening', async () => {
    render(<TradePage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Screen')).toBeTruthy());
    fireEvent.submit(screen.getByLabelText('Screen party form'));
    await waitFor(() => expect(screen.getByText('Party name is required')).toBeTruthy());
  });

  it('determines the export licence and rejects a bad country code', async () => {
    render(<TradePage tenantId={TENANT} />);
    await waitFor(() => expect(screen.getByText('Determine')).toBeTruthy());
    await typeInto('Destination country (ISO 2-letter)', 'KP');
    await typeInto('HS code', '8541.10');
    fireEvent.submit(screen.getByLabelText('Export licence form'));
    await waitFor(() => expect(screen.getByText(/Licence required \(individual\)/)).toBeTruthy());
    await typeInto('Destination country (ISO 2-letter)', 'KPX');
    fireEvent.submit(screen.getByLabelText('Export licence form'));
    await waitFor(() => expect(screen.getByText('Destination country must be a 2-letter ISO code')).toBeTruthy());
  });
});

describe('qualityApi typed client', () => {
  it('sends the tenant id as a query parameter for list endpoints', async () => {
    await qualityApi.listCertificates(TENANT, 'COA');
    const call = fetchMock.mock.calls.find((c: any) => String(c[0]).includes('/quality/certificates?'));
    expect(String(call[0])).toContain('q=COA');
    expect(String(call[0])).toContain(`tenant_id=${encodeURIComponent(TENANT)}`);
  });

  it('throws the server error message on a bad request', async () => {
    await expect(qualityApi.exportLicence({ destination_country: 'IN', hs_code: 'bad' })).rejects.toThrow('invalid HS code');
  });
});
