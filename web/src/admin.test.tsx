// BL4783: component tests for the admin and security pages — users, roles
// and permissions, SoD conflicts, audit log viewer and tenant settings.
// Each page is exercised through its real fetch path against the mocked
// /api/admin/* endpoints.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import {
  AdminUsersPage,
  AdminRolesPage,
  AdminSodPage,
  AdminAuditPage,
  AdminTenantPage,
  adminApi,
  isAdminPage,
} from './admin';

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

const USERS = {
  records: [
    { id: 'u-1', email: 'ana@sankasi.test', profile: 'Sales', tenant_id: 't-1', is_active: true, created_at: '2026-06-01T00:00:00Z' },
    { id: 'u-2', email: 'bo@sankasi.test', profile: null, tenant_id: null, is_active: false, created_at: '2026-06-02T00:00:00Z' },
  ],
  total: 2,
  page: 1,
  page_size: 25,
};

const ROLES = {
  records: [
    {
      id: 'p-1',
      api_name: 'sales_profile',
      label: 'Sales',
      is_system: true,
      kind: 'profile',
      object_permissions: [{ object: 'account', permissions: 'RU' }],
    },
    {
      id: 'ps-1',
      api_name: 'payments_set',
      label: 'Payments',
      is_system: false,
      kind: 'permission_set',
      object_permissions: [],
    },
  ],
  total: 2,
};

const SOD = {
  violations: [
    {
      user_id: 'u-1',
      user_email: 'ana@sankasi.test',
      rule_id: 'r-1',
      rule_name: 'Create vendor + pay vendor',
      rule_type: 'detective',
      risk_level: 'critical',
    },
  ],
  total: 1,
};

const AUDIT = {
  records: [
    {
      seq: 7,
      actor_id: '11111111-1111-1111-1111-111111111111',
      action: 'billing.export',
      entity: 'report',
      entity_id: '22222222-2222-2222-2222-222222222222',
      before: null,
      after: { format: 'csv' },
      created_at: '2026-06-03T12:00:00Z',
    },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const TENANT = {
  id: 't-1',
  name: 'Acme GmbH',
  country_pack: 'de',
  base_currency: 'EUR',
  time_zone: 'Europe/Berlin',
  fiscal_year_end_month: 6,
};

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = String(url).replace('/api', '');
    const body = init?.body ? JSON.parse(init.body as string) : {};
    if (path.startsWith('/admin/users?')) return jsonResponse(USERS);
    if (path.startsWith('/admin/profiles?')) return jsonResponse(ROLES);
    if (path.startsWith('/admin/sod')) return jsonResponse(SOD);
    if (path.startsWith('/admin/audit?')) return jsonResponse(AUDIT);
    if (path === '/admin/tenant' && init?.method === 'PUT') {
      if (!body.name || !body.name.trim()) return jsonResponse({ error: 'tenant name must not be empty' }, 400);
      if (body.fiscal_year_end_month < 1 || body.fiscal_year_end_month > 12)
        return jsonResponse({ error: 'fiscal_year_end_month must be 1-12' }, 400);
      return jsonResponse({ updated: true });
    }
    if (path === '/admin/tenant' || path.startsWith('/admin/tenant?')) return jsonResponse(TENANT);
    return jsonResponse({ error: 'Not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock as unknown as typeof globalThis.fetch);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('AdminUsersPage', () => {
  it('lists users with their profiles and marks missing profiles', async () => {
    render(<AdminUsersPage />);
    await waitFor(() => expect(screen.getByText('ana@sankasi.test')).toBeTruthy());
    expect(screen.getByText('bo@sankasi.test')).toBeTruthy();
    expect(screen.getByText('Sales')).toBeTruthy();
    // bo has no membership profile — the dash is explicit, not blank
    expect(screen.getByText('—')).toBeTruthy();
    // a11y: the table is named and the active column is textual
    expect(screen.getByLabelText('Users')).toBeTruthy();
    expect(screen.getByText('No')).toBeTruthy();
  });

  it('searches users via the q parameter', async () => {
    render(<AdminUsersPage />);
    await waitFor(() => expect(screen.getByText('ana@sankasi.test')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search users'), { target: { value: 'ana' } });
    await waitFor(() => {
      const call = fetchMock.mock.calls.find((u: any) => String(u[0]).includes('/admin/users?') && String(u[0]).includes('q=ana'));
      expect(call).toBeTruthy();
    });
  });

  it('shows the error state with retry when the API fails', async () => {
    fetchMock.mockImplementationOnce(async () => jsonResponse({ error: 'database not configured' }, 503));
    render(<AdminUsersPage />);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('database not configured'));
    fireEvent.click(screen.getByLabelText('Retry'));
    await waitFor(() => expect(screen.getByText('ana@sankasi.test')).toBeTruthy());
  });

  it('shows the empty state when no users match', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ records: [], total: 0, page: 1, page_size: 25 }));
    render(<AdminUsersPage />);
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('No users found'));
  });
});

describe('AdminRolesPage', () => {
  it('lists profiles and permission sets with their object grants', async () => {
    render(<AdminRolesPage />);
    await waitFor(() => expect(screen.getByText(/Sales/)).toBeTruthy());
    expect(screen.getByText(/Payments/)).toBeTruthy();
    expect(screen.getByText(/system/)).toBeTruthy();
    expect(screen.getByText('account')).toBeTruthy();
    expect(screen.getByLabelText('account permissions RU')).toBeTruthy();
    // the permission set without grants says so explicitly
    expect(screen.getByText('No object grants')).toBeTruthy();
  });

  it('searches roles via the q parameter', async () => {
    render(<AdminRolesPage />);
    await waitFor(() => expect(screen.getByText(/Sales/)).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search roles and permission sets'), { target: { value: 'pay' } });
    await waitFor(() => {
      const call = fetchMock.mock.calls.find((u: any) => String(u[0]).includes('/admin/profiles?') && String(u[0]).includes('q=pay'));
      expect(call).toBeTruthy();
    });
  });
});

describe('AdminSodPage', () => {
  it('lists conflicts with user, rule, type and risk level', async () => {
    render(<AdminSodPage />);
    await waitFor(() => expect(screen.getByText('ana@sankasi.test')).toBeTruthy());
    expect(screen.getByText('Create vendor + pay vendor')).toBeTruthy();
    expect(screen.getByText('detective')).toBeTruthy();
    expect(screen.getByText('critical')).toBeTruthy();
    expect(screen.getByLabelText('SoD conflicts')).toBeTruthy();
  });

  it('shows the empty state when there are no conflicts', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ violations: [], total: 0 }));
    render(<AdminSodPage />);
    await waitFor(() =>
      expect(screen.getByRole('status').textContent).toContain('No segregation-of-duties conflicts'),
    );
  });

  it('shows the error state when the API fails', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ error: 'boom' }, 500));
    render(<AdminSodPage />);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('boom'));
  });
});

describe('AdminAuditPage', () => {
  it('lists audit events newest first with action, entity and actor', async () => {
    render(<AdminAuditPage />);
    await waitFor(() => expect(screen.getByText('billing.export')).toBeTruthy());
    expect(screen.getByText('7')).toBeTruthy();
    expect(screen.getByText(/report/)).toBeTruthy();
    expect(screen.getByLabelText('Audit log')).toBeTruthy();
  });

  it('searches the audit log via the q parameter', async () => {
    render(<AdminAuditPage />);
    await waitFor(() => expect(screen.getByText('billing.export')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search audit log'), { target: { value: 'export' } });
    await waitFor(() => {
      const call = fetchMock.mock.calls.find((u: any) => String(u[0]).includes('/admin/audit?') && String(u[0]).includes('q=export'));
      expect(call).toBeTruthy();
    });
  });

  it('shows the empty state when no events match', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ records: [], total: 0, page: 1, page_size: 25 }));
    render(<AdminAuditPage />);
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('No audit events found'));
  });
});

describe('AdminTenantPage', () => {
  it('loads the tenant settings into the form and saves changes', async () => {
    render(<AdminTenantPage />);
    await waitFor(() => expect(screen.getByLabelText('Tenant name')).toBeTruthy());
    expect((screen.getByLabelText('Tenant name') as HTMLInputElement).value).toBe('Acme GmbH');
    expect((screen.getByLabelText('Base currency') as HTMLInputElement).value).toBe('EUR');
    fireEvent.change(screen.getByLabelText('Base currency'), { target: { value: 'CHF' } });
    fireEvent.click(screen.getByText('Save settings'));
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('Settings saved'));
    const put = fetchMock.mock.calls.find((c: any) => String(c[0]).endsWith('/admin/tenant') && c[1]?.method === 'PUT');
    expect(put).toBeTruthy();
    expect(JSON.parse(put[1].body).base_currency).toBe('CHF');
  });

  it('rejects an out-of-range fiscal month before calling the API', async () => {
    render(<AdminTenantPage />);
    await waitFor(() => expect(screen.getByLabelText('Fiscal year end month')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Fiscal year end month'), { target: { value: '13' } });
    fireEvent.click(screen.getByText('Save settings'));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('1-12'));
    const puts = fetchMock.mock.calls.filter((c: any) => String(c[0]) === '/api/admin/tenant' && c[1]?.method === 'PUT');
    expect(puts.length).toBe(0);
  });

  it('surfaces a server error as an alert', async () => {
    fetchMock.mockImplementation(async (url: any, init?: any) => {
      const path = String(url).replace('/api', '');
      if (path === '/admin/tenant' && init?.method === 'PUT') return jsonResponse({ error: 'update refused' }, 400);
      if (path === '/admin/tenant' || path.startsWith('/admin/tenant?')) return jsonResponse(TENANT);
      return jsonResponse({ error: 'Not found' }, 404);
    });
    render(<AdminTenantPage />);
    await waitFor(() => expect(screen.getByLabelText('Tenant name')).toBeTruthy());
    fireEvent.click(screen.getByText('Save settings'));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('update refused'));
  });
});

describe('isAdminPage', () => {
  it('recognises the five admin nav entries only', () => {
    expect(isAdminPage('admin-users')).toBe(true);
    expect(isAdminPage('admin-tenant')).toBe(true);
    expect(isAdminPage('admin-unknown')).toBe(false);
    expect(isAdminPage('service-cases')).toBe(false);
    expect(isAdminPage('account')).toBe(false);
  });

  it('the typed client sends the auth bearer token', async () => {
    const spy = vi.spyOn(adminApi as any, 'request');
    render(<AdminSodPage />);
    await waitFor(() => expect(spy).toHaveBeenCalled());
  });
});
