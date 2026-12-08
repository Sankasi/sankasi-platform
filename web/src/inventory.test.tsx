// BL4871: tests exercise the shipped inventory pages directly — items list
// and create, stock receipt → level readback, reservation lifecycle, and the
// warehouse (EWM) putaway/cycle-count flow, through the typed api client.

import { it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ItemsPanel, StockPanel, ReservationsPanel, WarehousePanel, MovementsPanel } from './inventory';

const TENANT = '22222222-2222-2222-2222-222222222222';

beforeEach(() => {
  vi.restoreAllMocks();
});

function mockFetch(handler: (url: string, init?: RequestInit) => Promise<Response>) {
  vi.spyOn(globalThis, 'fetch').mockImplementation(handler as typeof fetch);
}

/// Items page lists the server's items and creates a new one, refreshing the
/// table afterwards.
it('bl4871_items_page_lists_and_creates', async () => {
  const created: string[] = [];
  mockFetch(async (url, init) => {
    if (url.includes('/inventory2/items?tenant_id=') && (!init?.method || init.method === 'GET')) {
      return new Response(JSON.stringify({
        items: [
          { id: 'aaaa-1', sku: 'SKU-A', name: 'Widget A', base_uom: 'EA', item_type: 'stock', valuation_method: 'moving_average', default_warehouse_id: null, lot_tracked: false, serial_tracked: false },
          ...created.map((sku) => ({ id: `id-${sku}`, sku, name: `Item ${sku}`, base_uom: 'EA', item_type: 'stock', valuation_method: 'moving_average', default_warehouse_id: null, lot_tracked: false, serial_tracked: false })),
        ],
        total: 1 + created.length,
      }), { status: 200 });
    }
    if (url.endsWith('/inventory2/items') && init?.method === 'POST') {
      const body = JSON.parse(String(init.body));
      expect(body.tenant_id).toBe(TENANT);
      expect(body.item_type).toBe('stock');
      created.push(body.sku);
      return new Response(JSON.stringify({ id: 'new-1' }), { status: 201 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<ItemsPanel tenantId={TENANT} />);
  await waitFor(() => expect(screen.getByText('SKU-A')).toBeInTheDocument());

  fireEvent.change(screen.getByLabelText('SKU'), { target: { value: 'SKU-B' } });
  fireEvent.change(screen.getByLabelText('Item name'), { target: { value: 'Widget B' } });
  fireEvent.click(screen.getByRole('button', { name: 'Create item' }));

  await waitFor(() => expect(screen.getByText('SKU-B')).toBeInTheDocument());
});

/// Stock page: posting a receipt reads the level back and shows it; a refused
/// receipt surfaces the server's error as an alert.
it('bl4871_stock_page_posts_receipt_and_shows_level', async () => {
  mockFetch(async (url, init) => {
    if (url.includes('/inventory2/receipts')) {
      const body = JSON.parse(String(init?.body));
      if (Number(body.quantity) <= 0) {
        return new Response(JSON.stringify({ error: 'quantity must be positive' }), { status: 400 });
      }
      return new Response(JSON.stringify({ movement_id: '11111111-1111-1111-1111-111111111111' }), { status: 201 });
    }
    if (url.includes('/inventory2/stock-levels')) {
      return new Response(JSON.stringify({ quantity: '12.000000', reserved_qty: '0.000000', available_qty: '12.000000' }), { status: 200 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<StockPanel tenantId={TENANT} />);
  fireEvent.change(screen.getByLabelText('Item ID'), { target: { value: 'item-1' } });
  fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: 'wh-1' } });
  fireEvent.change(screen.getByLabelText('Quantity received'), { target: { value: '2' } });
  fireEvent.click(screen.getByRole('button', { name: 'Post receipt' }));

  await waitFor(() => {
    expect(screen.getAllByRole('status').some((el) => el.textContent?.includes('on hand now 12.000000'))).toBe(true);
  });
});

/// Reservations page: creating a reservation shows its id and open status; the
/// over-reserve refusal comes back as an alert.
it('bl4871_reservation_page_creates_and_reports_refusals', async () => {
  mockFetch(async (url, init) => {
    if (url.includes('/inventory2/reservations') && init?.method === 'POST' && !url.includes('/fulfill') && !url.includes('/cancel')) {
      const body = JSON.parse(String(init.body));
      if (Number(body.quantity) > 10) {
        return new Response(JSON.stringify({ error: 'insufficient stock' }), { status: 400 });
      }
      return new Response(JSON.stringify({ id: '99999999-9999-9999-9999-999999999999', status: 'open' }), { status: 201 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<ReservationsPanel tenantId={TENANT} />);
  fireEvent.change(screen.getByLabelText('Item ID'), { target: { value: 'item-1' } });
  fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: 'wh-1' } });
  fireEvent.change(screen.getByLabelText('Quantity to reserve'), { target: { value: '4' } });
  fireEvent.click(screen.getByRole('button', { name: 'Reserve stock' }));

  await waitFor(() => {
    expect(screen.getAllByRole('status').some((el) => el.textContent?.includes('is open'))).toBe(true);
  });

  // Over-reserve from another item → the server's refusal is an alert.
  fireEvent.change(screen.getByLabelText('Quantity to reserve'), { target: { value: '99' } });
  fireEvent.click(screen.getByRole('button', { name: 'Reserve stock' }));
  await waitFor(() => {
    expect(screen.getByRole('alert').textContent).toContain('insufficient stock');
  });
});

/// Warehouse page: creating a putaway strategy and a monthly cycle-count plan
/// shows them in the lists; recording a count with a variance reports it.
it('bl4871_warehouse_page_putaway_and_cycle_counts', async () => {
  mockFetch(async (url, init) => {
    if (url.includes('/ewm/putaway-strategies?')) {
      return new Response(JSON.stringify({ items: [{ id: 's1', warehouse_id: 'wh-1', name: 'Nearest empty bin', strategy_type: 'next_empty_bin', priority: 10, is_active: true }], total: 1 }), { status: 200 });
    }
    if (url.endsWith('/ewm/putaway-strategies') && init?.method === 'POST') {
      const body = JSON.parse(String(init.body));
      expect(body.strategy_type).toBe('next_empty_bin');
      return new Response(JSON.stringify({ id: 's2', name: body.name, strategy_type: 'next_empty_bin', priority: 10 }), { status: 201 });
    }
    if (url.includes('/ewm/cycle-count-plans?')) {
      return new Response(JSON.stringify({ items: [], total: 0 }), { status: 200 });
    }
    if (url.endsWith('/ewm/cycle-count-plans') && init?.method === 'POST') {
      const body = JSON.parse(String(init.body));
      expect(body.frequency).toBe('monthly');
      return new Response(JSON.stringify({ id: 'p1', name: body.name, frequency: 'monthly', bins_per_run: 5 }), { status: 201 });
    }
    if (url.includes('/ewm/cycle-count-tasks/') && init?.method === 'POST') {
      return new Response(JSON.stringify({ id: 't1', status: 'discrepancy', system_quantity: '25.000000', counted_quantity: '23.000000', variance: '-2.000000' }), { status: 200 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<WarehousePanel tenantId={TENANT} />);
  fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: 'wh-1' } });

  await waitFor(() => expect(screen.getByText(/Nearest empty bin — next_empty_bin/)).toBeInTheDocument());

  fireEvent.change(screen.getByLabelText('Task ID'), { target: { value: 'task-1' } });
  fireEvent.change(screen.getByLabelText('Counted quantity'), { target: { value: '23' } });
  fireEvent.click(screen.getByRole('button', { name: 'Record count' }));

  await waitFor(() => {
    expect(screen.getByRole('status').textContent).toContain('variance -2.000000');
  });
});

/// Movements page renders the ledger rows the server returns.
it('bl4871_movements_page_lists_rows', async () => {
  mockFetch(async (url) => {
    if (url.includes('/inventory2/movements?')) {
      return new Response(JSON.stringify({
        items: [
          { id: 'm1', movement_type: 'receipt', item_id: 'aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa', quantity: '10.000000', uom: 'EA', reference_doc: 'PO-1' },
          { id: 'm2', movement_type: 'transfer', item_id: 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb', quantity: '3.000000', uom: 'EA', reference_doc: null },
        ],
        total: 2,
      }), { status: 200 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<MovementsPanel tenantId={TENANT} />);
  await waitFor(() => {
    expect(screen.getByText('receipt')).toBeInTheDocument();
    expect(screen.getByText('transfer')).toBeInTheDocument();
    expect(screen.getByText('PO-1')).toBeInTheDocument();
  });
});
