// BL4778: component tests for the service pages — cases with SLA timers,
// knowledge articles, omnichannel inbox and field-service work orders.
// Each page is exercised through its real fetch path against the mocked
// /api/service/* endpoints (list + search + detail + create + validation).

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import { CasesPage, KnowledgePage, InboxPage, WorkOrdersPage, serviceApi } from './service';

const CASES_LIST = {
  records: [
    {
      id: 'c-1',
      data: { subject: 'Login broken', status: 'New', priority: 'High' },
      sla_minutes_remaining: 230,
      sla_breached: false,
    },
    {
      id: 'c-2',
      data: { subject: 'Export stuck', status: 'Escalated', priority: 'Low' },
      sla_minutes_remaining: -45,
      sla_breached: true,
    },
  ],
  total: 2,
  page: 1,
  page_size: 25,
};

const CASE_DETAIL = CASES_LIST.records[0];

const ARTICLES = {
  records: [
    { id: 'a-1', title: 'How to reset SSO', summary: 'Steps to reset', status: 'published', updated_at: '2026-06-01T00:00:00Z' },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const ARTICLE_DETAIL = { id: 'a-1', title: 'How to reset SSO', summary: 'Steps to reset', body: '1. Open settings', status: 'published', updated_at: '2026-06-01T00:00:00Z' };

const INBOX = {
  records: [
    { id: 'w-1', subject: 'Chat: refund request', priority: 'high', status: 'queued', customer_name: 'Acme', customer_email: null, created_at: '2026-06-01T00:00:00Z' },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const WORK_ORDERS = {
  records: [
    { id: 'wo-1', wo_number: 'WO-0001', title: 'Fix elevator', status: 'draft', priority: 4, territory: 'NORTH', assigned_technician_id: null, customer_name: 'Acme', customer_address: null, estimated_minutes: 60 },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = url.replace('/api', '');
    const body = init?.body ? JSON.parse(init.body as string) : {};
    if (path.startsWith('/service/cases?')) return jsonResponse(CASES_LIST);
    if (path === '/service/cases/c-1') return jsonResponse(CASE_DETAIL);
    if (path === '/service/cases' && init?.method === 'POST') {
      if (!body.subject || !body.subject.trim()) return jsonResponse({ error: 'subject is required' }, 400);
      return jsonResponse({ id: 'c-new' }, 201);
    }
    if (path.startsWith('/service/knowledge?')) return jsonResponse(ARTICLES);
    if (path === '/service/knowledge/a-1') return jsonResponse(ARTICLE_DETAIL);
    if (path === '/service/knowledge' && init?.method === 'POST') {
      if (!body.title?.trim() || !body.body?.trim()) return jsonResponse({ error: 'title is required' }, 400);
      return jsonResponse({ id: 'a-new' }, 201);
    }
    if (path.startsWith('/service/inbox?')) return jsonResponse(INBOX);
    if (path.startsWith('/service/work-orders?')) return jsonResponse(WORK_ORDERS);
    if (path === '/service/work-orders' && init?.method === 'POST') {
      if (!body.title?.trim()) return jsonResponse({ error: 'title is required' }, 400);
      return jsonResponse({ ...WORK_ORDERS.records[0], id: 'wo-new', title: body.title }, 201);
    }
    if (path === '/service/work-orders/wo-1' && init?.method === 'PATCH') {
      return jsonResponse({ ...WORK_ORDERS.records[0], status: body.status });
    }
    return jsonResponse({ error: 'Not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock as unknown as typeof globalThis.fetch);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('CasesPage', () => {
  it('lists cases with SLA timers and flags breaches without colour alone', async () => {
    render(<CasesPage />);
    await waitFor(() => expect(screen.getByText('Login broken')).toBeTruthy());
    expect(screen.getByText('Export stuck')).toBeTruthy();
    expect(screen.getByText(/3h 50m remaining/)).toBeTruthy();
    const breached = screen.getByText(/breached 45 min ago/);
    expect(breached.textContent).toContain('breached');
  });

  it('searches cases via the q parameter', async () => {
    render(<CasesPage />);
    await waitFor(() => expect(screen.getByText('Login broken')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search cases'), { target: { value: 'login' } });
    await waitFor(() => {
      const call = fetchMock.mock.calls.find((u: any) => String(u[0]).includes('/service/cases?') && String(u[0]).includes('q=login'));
      expect(call).toBeTruthy();
    });
  });

  it('opens case detail with SLA remaining and closes via PATCH', async () => {
    render(<CasesPage />);
    await waitFor(() => expect(screen.getByText('Login broken')).toBeTruthy());
    fireEvent.click(screen.getByText('Login broken'));
    await waitFor(() => expect(screen.getByText(/3h 50m remaining/)).toBeTruthy());
    fireEvent.click(screen.getByText('Close case'));
    await waitFor(() => {
      const patch = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PATCH' && String(c[0]).includes('/service/cases/c-1'));
      expect(patch).toBeTruthy();
    });
  });

  it('validates the create form and posts a new case', async () => {
    render(<CasesPage />);
    await waitFor(() => expect(screen.getByText('New case')).toBeTruthy());
    fireEvent.click(screen.getByText('New case'));
    fireEvent.submit(screen.getByLabelText('Create case form'));
    await waitFor(() => expect(screen.getByText('Subject is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Subject'), { target: { value: 'Printer offline' } });
    fireEvent.click(screen.getByText('Create'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/service/cases'));
      expect(post).toBeTruthy();
    });
  });
});

describe('KnowledgePage', () => {
  it('lists articles and opens the detail body', async () => {
    render(<KnowledgePage />);
    await waitFor(() => expect(screen.getByText('How to reset SSO')).toBeTruthy());
    fireEvent.click(screen.getByLabelText('Open article: How to reset SSO'));
    await waitFor(() => expect(screen.getByText('1. Open settings')).toBeTruthy());
  });

  it('rejects a blank article and publishes a filled one', async () => {
    render(<KnowledgePage />);
    await waitFor(() => expect(screen.getByText('New article')).toBeTruthy());
    fireEvent.click(screen.getByText('New article'));
    fireEvent.submit(screen.getByLabelText('Create article form'));
    await waitFor(() => expect(screen.getByText('Title is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Onboarding' } });
    fireEvent.change(screen.getByLabelText('Body'), { target: { value: 'Welcome to Sankasi.' } });
    fireEvent.click(screen.getByText('Publish'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/service/knowledge'));
      expect(post).toBeTruthy();
    });
  });
});

describe('InboxPage', () => {
  it('lists omnichannel work items', async () => {
    render(<InboxPage />);
    await waitFor(() => expect(screen.getByText('Chat: refund request')).toBeTruthy());
    expect(screen.getByText('Acme')).toBeTruthy();
    expect(screen.getByText('queued')).toBeTruthy();
  });
});

describe('WorkOrdersPage', () => {
  it('lists work orders and transitions status from the detail view', async () => {
    render(<WorkOrdersPage />);
    await waitFor(() => expect(screen.getByText('WO-0001')).toBeTruthy());
    fireEvent.click(screen.getByLabelText('Work order WO-0001: Fix elevator'));
    await waitFor(() => expect(screen.getByText('Mark scheduled')).toBeTruthy());
    fireEvent.click(screen.getByText('Mark scheduled'));
    await waitFor(() => {
      const patch = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PATCH' && String(c[0]).includes('/service/work-orders/wo-1'));
      expect(patch).toBeTruthy();
    });
  });

  it('validates the create form and posts a new work order', async () => {
    render(<WorkOrdersPage />);
    await waitFor(() => expect(screen.getByText('New work order')).toBeTruthy());
    fireEvent.click(screen.getByText('New work order'));
    fireEvent.submit(screen.getByLabelText('Create work order form'));
    await waitFor(() => expect(screen.getByText('Title is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Replace HVAC filter' } });
    fireEvent.click(screen.getByText('Create'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/service/work-orders'));
      expect(post).toBeTruthy();
    });
  });
});

describe('serviceApi typed client', () => {
  it('listWorkOrders passes page and q through', async () => {
    await serviceApi.listWorkOrders(2, 'elevator');
    const call = fetchMock.mock.calls.find((c: any) => String(c[0]).includes('page=2') && String(c[0]).includes('q=elevator'));
    expect(call).toBeTruthy();
  });
});
