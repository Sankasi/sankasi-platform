// BL4780: web procurement pages — requisition approvals, goods receipt
// three-way quantity check, and stock receipt/level, wired through the typed
// api client to the axum endpoints. Tests exercise the shipped pages directly.

import { it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { ProcurementView } from './procurement';

const TENANT = '11111111-1111-1111-1111-111111111111';

beforeEach(() => {
  vi.restoreAllMocks();
});

function mockFetch(handler: (url: string, init?: RequestInit) => Promise<Response>) {
  vi.spyOn(globalThis, 'fetch').mockImplementation(handler as typeof fetch);
}

/// Requisition page: submitting a pending_approval requisition lists the
/// approvals the server says it may still take.
it('bl4780_requisition_page_shows_next_approvals', async () => {
  mockFetch(async (url, init) => {
    if (url.endsWith('/purchasing/requisitions/validate')) {
      const body = JSON.parse(String(init?.body));
      expect(body.status).toBe('pending_approval');
      expect(body.tenant_id).toBe(TENANT);
      return new Response(JSON.stringify({
        req_number: 'REQ-2026-001',
        status: 'pending_approval',
        total_amount: '1200',
        allowed_transitions: [[false, 'pending_approval'], [true, 'approved'], [true, 'rejected'], [true, 'cancelled'], [false, 'converted']],
      }), { status: 200 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<ProcurementView objectApiName="purchase_requisition" tenantId={TENANT} />);
  fireEvent.change(screen.getByLabelText('Requisition number'), { target: { value: 'REQ-2026-001' } });
  fireEvent.change(screen.getByLabelText('Total amount'), { target: { value: '1200' } });
  fireEvent.click(screen.getByRole('button', { name: 'Check approvals' }));

  await waitFor(() => {
    expect(screen.getAllByRole('status').some((el) => el.textContent?.includes('approved, rejected, cancelled'))).toBe(true);
  });
});

/// Goods receipt page: an over-receipt surfaces the server's refusal as an
/// alert, an in-quantity receipt confirms acceptance.
it('bl4780_goods_receipt_page_accepts_and_refuses', async () => {
  mockFetch(async (_url, init) => {
    const body = JSON.parse(String(init?.body));
    const poLine = body.po_lines[0];
    const received = body.receipt.lines[0].quantity_received;
    if (Number(received) > Number(poLine[1])) {
      return new Response(JSON.stringify({ error: 'receipt quantity exceeds ordered' }), { status: 400 });
    }
    return new Response(JSON.stringify({ valid: true, grn_number: body.receipt.grn_number }), { status: 200 });
  });

  render(<ProcurementView objectApiName="goods_receipt" tenantId={null} />);
  const poLine = '22222222-2222-2222-2222-222222222222';
  fireEvent.change(screen.getByLabelText('PO line ID'), { target: { value: poLine } });
  fireEvent.change(screen.getByLabelText('Quantity ordered'), { target: { value: '10' } });
  fireEvent.change(screen.getByLabelText('Quantity received'), { target: { value: '5' } });
  fireEvent.click(screen.getByRole('button', { name: 'Validate receipt' }));
  await waitFor(() => {
    expect(screen.getByRole('status').textContent).toContain('accepted');
  });

  fireEvent.change(screen.getByLabelText('Quantity received'), { target: { value: '999' } });
  fireEvent.click(screen.getByRole('button', { name: 'Validate receipt' }));
  await waitFor(() => {
    expect(screen.getByRole('alert').textContent).toContain('exceeds');
  });
});

/// Stock page: posting a receipt reads the level back and reports it.
it('bl4780_stock_page_posts_receipt_and_reads_level', async () => {
  mockFetch(async (url, init) => {
    if (url.endsWith('/inventory/receipts')) {
      const body = JSON.parse(String(init?.body));
      expect(body.tenant_id).toBe(TENANT);
      return new Response(JSON.stringify({ movement_id: '33333333-3333-3333-3333-333333333333' }), { status: 201 });
    }
    if (url.includes('/inventory/stock-levels?')) {
      return new Response(JSON.stringify({ id: 'sl-1', quantity: '10', available_qty: '10', uom: 'EA' }), { status: 200 });
    }
    return new Response(JSON.stringify({ error: 'unexpected ' + url }), { status: 500 });
  });

  render(<ProcurementView objectApiName="stock_level" tenantId={TENANT} />);
  fireEvent.change(screen.getByLabelText('Item ID'), { target: { value: '44444444-4444-4444-4444-444444444444' } });
  fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: '55555555-5555-5555-5555-555555555555' } });
  fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '10' } });
  fireEvent.click(screen.getByRole('button', { name: 'Post receipt' }));

  await waitFor(() => {
    expect(screen.getByRole('status').textContent).toContain('level now 10 EA');
  });
});
