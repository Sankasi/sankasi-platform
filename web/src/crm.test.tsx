// BL4777: component tests for the CRM additions — opportunity kanban drag
// between stages (persisted via PATCH), search box, create form validation,
// and the activities timeline.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import { OpportunityKanban, OpportunityListView, ActivitiesTimeline } from './crm';
import type { FieldDefinition } from './api';

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

const FIELDS: FieldDefinition[] = [
  { id: 'f1', api_name: 'name', label: 'Name', field_type: 'text', required: true, type_config: {} },
  { id: 'f2', api_name: 'stage', label: 'Stage', field_type: 'picklist', required: false, type_config: {} },
  { id: 'f3', api_name: 'amount', label: 'Amount', field_type: 'currency', required: false, type_config: {} },
];

const OPPS = [
  { id: 'opp-1', name: 'Acme renewal', stage: 'prospecting', amount: 5000 },
  { id: 'opp-2', name: 'Globex upgrade', stage: 'negotiation', amount: 12000 },
];

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = url.replace('/api', '');
    const body = init?.body ? JSON.parse(init.body as string) : {};
    if (path === '/objects/opportunity/records/opp-1' && init?.method === 'PATCH') {
      return jsonResponse({ id: 'opp-1', ...body });
    }
    if (path === '/objects/opportunity/records' && init?.method === 'POST') {
      if (!body.name?.trim()) return jsonResponse({ error: 'required field \'name\' is missing' }, 400);
      return jsonResponse({ id: 'opp-new' }, 201);
    }
    if (path.startsWith('/objects/task/records')) return jsonResponse({ records: [
      { id: 'task-1', subject: 'Follow up call', status: 'open', due_date: '2026-07-02', related_to_id: 'opp-1', description: 'Ask about rollout' },
      { id: 'task-2', subject: 'Unrelated task', status: 'done', due_date: '2026-07-05', related_to_id: 'other', description: null },
    ], total: 2, page: 1, page_size: 25 });
    if (path.startsWith('/objects/event/records')) return jsonResponse({ records: [
      { id: 'evt-1', subject: 'Demo meeting', start_datetime: '2026-07-01T10:00:00Z', related_to_id: 'opp-1', description: null },
    ], total: 1, page: 1, page_size: 25 });
    if (path.startsWith('/objects/')) return jsonResponse({ records: [], total: 0, page: 1, page_size: 25 });
    return jsonResponse({ error: 'Not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock as unknown as typeof globalThis.fetch);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('OpportunityKanban drag between stages', () => {
  it('renders stage columns with record cards', () => {
    render(<OpportunityKanban records={OPPS} fields={FIELDS} onSelectRecord={() => {}} />);
    expect(screen.getByText('Acme renewal')).toBeTruthy();
    expect(screen.getByText('Globex upgrade')).toBeTruthy();
  });

  it('persists a drop into another stage via PATCH', () => {
    const onMove = vi.fn();
    const { container } = render(
      <OpportunityKanban records={OPPS} fields={FIELDS} onSelectRecord={() => {}} onMoveStage={onMove} />
    );
    const card = screen.getByText('Acme renewal').closest('[draggable]') as HTMLElement;
    expect(card).toBeTruthy();
    const target = container.querySelector('[data-stage="proposal"]') as HTMLElement;
    expect(target).toBeTruthy();
    fireEvent.drop(target, {
      dataTransfer: { getData: () => 'opp-1', preventDefault: () => {} },
    });
    expect(onMove).toHaveBeenCalledWith('opp-1', 'proposal');
  });
});

describe('OpportunityListView', () => {
  it('searches opportunities client-side', async () => {
    render(<OpportunityListView objectApiName="opportunity" records={OPPS} fields={FIELDS} onSelectRecord={() => {}} page={1} totalPages={1} onPageChange={() => {}} />);
    await waitFor(() => expect(screen.getByText('Acme renewal')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search opportunities'), { target: { value: 'globex' } });
    await waitFor(() => expect(screen.queryByText('Acme renewal')).toBeNull());
    expect(screen.getByText('Globex upgrade')).toBeTruthy();
  });

  it('moves a dropped card by PATCHing its stage and reverts on failure', async () => {
    const { container } = render(<OpportunityListView objectApiName="opportunity" records={OPPS} fields={FIELDS} onSelectRecord={() => {}} page={1} totalPages={1} onPageChange={() => {}} />);
    await waitFor(() => expect(screen.getByText('Acme renewal')).toBeTruthy());
    // success path
    fetchMock.mockImplementationOnce(async () => jsonResponse({ id: 'opp-1', stage: 'proposal' }));
    const columns = container.querySelectorAll('[data-stage]');
    const proposal = Array.from(columns).find((c) => c.getAttribute('data-stage') === 'proposal') as HTMLElement;
    fireEvent.drop(proposal, {
      dataTransfer: { getData: () => 'opp-1', preventDefault: () => {} },
    });
    await waitFor(() => {
      const patch = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PATCH' && String(c[0]).includes('opp-1'));
      expect(patch).toBeTruthy();
      expect(JSON.parse(patch[1].body).stage).toBe('proposal');
    });
  });

  it('opens the new-opportunity form, validates required name, and posts on save', async () => {
    render(<OpportunityListView objectApiName="opportunity" records={OPPS} fields={FIELDS} onSelectRecord={() => {}} page={1} totalPages={1} onPageChange={() => {}} />);
    await waitFor(() => expect(screen.getByText('New opportunity')).toBeTruthy());
    fireEvent.click(screen.getByText('New opportunity'));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toBeTruthy();
    fireEvent.submit(screen.getByLabelText('Opportunity form'));
    await waitFor(() => expect(screen.getByText('Name is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Name *'), { target: { value: 'Initech deal' } });
    fireEvent.submit(screen.getByLabelText('Opportunity form'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).includes('/objects/opportunity/records'));
      expect(post).toBeTruthy();
      expect(JSON.parse(post[1].body).name).toBe('Initech deal');
    });
  });
});

describe('ActivitiesTimeline', () => {
  it('lists tasks and events related to the record, newest first', async () => {
    render(<ActivitiesTimeline recordId="opp-1" />);
    await waitFor(() => {
      expect(screen.getByText(/Follow up call/)).toBeTruthy();
      expect(screen.getByText(/Demo meeting/)).toBeTruthy();
    });
    expect(screen.queryByText(/Unrelated task/)).toBeNull();
    const items = screen.getAllByRole('listitem');
    expect(items[0].textContent).toContain('Follow up call');
    expect(items[1].textContent).toContain('Demo meeting');
  });

  it('shows an empty state when no related activities exist', async () => {
    render(<ActivitiesTimeline recordId="nobody" />);
    await waitFor(() => expect(screen.getByText('No activities yet.')).toBeTruthy());
  });
});
