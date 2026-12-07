// BL4782: tests for the manufacturing page — work order creation and
// status transition through the real ManufacturingView component with the
// API client mocked.

import { describe, expect, it, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ManufacturingView } from './manufacturing';
import { api } from './api';

vi.mock('./api', () => ({
  api: {
    createWorkOrder: vi.fn(),
    transitionWorkOrder: vi.fn(),
    createBom: vi.fn(),
    listBomLines: vi.fn(),
    createWorkCentre: vi.fn(),
    createRouting: vi.fn(),
    addRoutingOperation: vi.fn(),
  },
}));

const TENANT = '11111111-1111-1111-1111-111111111111';

const ORDER = {
  id: '33333333-3333-3333-3333-333333333333',
  tenant_id: TENANT,
  order_number: 'MO-000001',
  item_id: '44444444-4444-4444-4444-444444444444',
  bom_id: '55555555-5555-5555-5555-555555555555',
  routing_id: '66666666-6666-6666-6666-666666666666',
  quantity_ordered: '10',
  quantity_completed: '0',
  status: 'planned',
  planned_start: '2026-07-01',
  planned_end: '2026-07-15',
  actual_start: null,
  actual_end: null,
  warehouse_id: '77777777-7777-7777-7777-777777777777',
  ledger_doc_id: null,
  created_at: '2026-06-30T00:00:00Z',
  updated_at: '2026-06-30T00:00:00Z',
};

describe('ManufacturingView (BL4782)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('creates a work order through the API and lists it', async () => {
    vi.mocked(api.createWorkOrder).mockResolvedValue(ORDER);

    render(<ManufacturingView tenantId={TENANT} />);
    fireEvent.change(screen.getByLabelText('Item ID'), { target: { value: ORDER.item_id } });
    fireEvent.change(screen.getByLabelText('BOM ID'), { target: { value: ORDER.bom_id } });
    fireEvent.change(screen.getByLabelText('Routing ID'), { target: { value: ORDER.routing_id } });
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '10' } });
    fireEvent.change(screen.getByLabelText('Planned start'), { target: { value: '2026-07-01' } });
    fireEvent.change(screen.getByLabelText('Planned end'), { target: { value: '2026-07-15' } });
    fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: ORDER.warehouse_id } });
    fireEvent.click(screen.getByRole('button', { name: 'Create work order' }));

    await waitFor(() => {
      expect(api.createWorkOrder).toHaveBeenCalledWith(expect.objectContaining({
        tenant_id: TENANT,
        item_id: ORDER.item_id,
      }));
    });
    await waitFor(() => {
      expect(screen.getByText('MO-000001')).toBeInTheDocument();
    });
  });

  it('transitions a work order through the API and shows the new status', async () => {
    vi.mocked(api.transitionWorkOrder).mockResolvedValue({ ...ORDER, status: 'released' });

    render(<ManufacturingView tenantId={TENANT} />);
    // Create one order first so it is selectable.
    vi.mocked(api.createWorkOrder).mockResolvedValue(ORDER);
    fireEvent.change(screen.getByLabelText('Item ID'), { target: { value: ORDER.item_id } });
    fireEvent.change(screen.getByLabelText('BOM ID'), { target: { value: ORDER.bom_id } });
    fireEvent.change(screen.getByLabelText('Routing ID'), { target: { value: ORDER.routing_id } });
    fireEvent.change(screen.getByLabelText('Planned start'), { target: { value: '2026-07-01' } });
    fireEvent.change(screen.getByLabelText('Planned end'), { target: { value: '2026-07-15' } });
    fireEvent.change(screen.getByLabelText('Warehouse ID'), { target: { value: ORDER.warehouse_id } });
    fireEvent.click(screen.getByRole('button', { name: 'Create work order' }));
    await waitFor(() => expect(screen.getByText('MO-000001')).toBeInTheDocument());

    // Select it and release.
    fireEvent.click(screen.getByText('MO-000001'));
    fireEvent.click(screen.getByRole('button', { name: /Move MO-000001 to released/ }));

    await waitFor(() => {
      expect(api.transitionWorkOrder).toHaveBeenCalledWith(ORDER.id, TENANT, 'released');
    });
    await waitFor(() => {
      expect(screen.getByText('Status: released')).toBeInTheDocument();
    });
  });
});
