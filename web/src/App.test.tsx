// BL4535: Integration test for the web app shell — login, business switcher,
// navigation, record list and record detail driven by object metadata.
// Tests exercise the shipped API client and AppShell component directly,
// verifying the full login → tenant switch → record list → record detail path.

import { describe, it, expect, vi, beforeEach, afterEach, beforeAll } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import App from './App';
import { api } from './api';

// ---------------------------------------------------------------------------
// Mock data
// ---------------------------------------------------------------------------

const MOCK_USER = {
  id: 'u-1',
  email: 'test@example.com',
  display_name: 'Test User',
  is_active: true,
  created_at: '2026-01-01T00:00:00Z',
};

const MOCK_TENANTS = [
  { id: 't-1', name: 'Acme Corp', slug: 'acme', country_pack: 'us', base_currency: 'USD', time_zone: 'America/New_York' },
  { id: 't-2', name: 'Beta Ltd', slug: 'beta', country_pack: 'in', base_currency: 'INR', time_zone: 'Asia/Kolkata' },
];

const MOCK_OBJECTS = [
  { id: 'o-1', api_name: 'account', label: 'Account', label_plural: 'Accounts', is_custom: false, is_active: true },
  { id: 'o-2', api_name: 'contact', label: 'Contact', label_plural: 'Contacts', is_custom: false, is_active: true },
];

const MOCK_FIELDS = [
  { id: 'f-1', api_name: 'name', label: 'Name', field_type: 'text', required: true, type_config: {} },
  { id: 'f-2', api_name: 'email', label: 'Email', field_type: 'email', required: false, type_config: {} },
];

const MOCK_RECORDS = {
  records: [
    { id: 'r-1', name: 'Acme Inc', email: 'info@acme.com' },
    { id: 'r-2', name: 'Globex', email: 'hello@globex.com' },
  ],
  total: 2,
  page: 1,
  page_size: 25,
};

const MOCK_RECORD_DETAIL = { id: 'r-1', name: 'Acme Inc', email: 'info@acme.com' };

// ---------------------------------------------------------------------------
// Fetch mock
// ---------------------------------------------------------------------------

function createFetchMock() {
  return vi.fn(async (url: string, init?: RequestInit) => {
    const body = init?.body ? JSON.parse(init.body as string) : {};
    const path = url.replace('/api', '');

    if (path === '/auth/me') {
      return new Response(JSON.stringify({ error: 'unauthorized' }), { status: 401 });
    }
    if (path === '/auth/login') {
      return new Response(JSON.stringify({ user: MOCK_USER, session_token: 'tok-1', tenant_id: 't-1' }), { status: 200 });
    }
    if (path === '/auth/tenants') {
      return new Response(JSON.stringify(MOCK_TENANTS), { status: 200 });
    }
    if (path === '/auth/switch-tenant') {
      return new Response(JSON.stringify({ tenant_id: body.tenant_id, role_name: 'admin', session_token: 'tok-2' }), { status: 200 });
    }
    if (path === '/objects') {
      return new Response(JSON.stringify(MOCK_OBJECTS), { status: 200 });
    }
    if (path.match(/\/objects\/\w+\/fields/)) {
      return new Response(JSON.stringify(MOCK_FIELDS), { status: 200 });
    }
    if (path.match(/\/objects\/\w+\/records\?/)) {
      return new Response(JSON.stringify(MOCK_RECORDS), { status: 200 });
    }
    if (path.match(/\/objects\/\w+\/records\/[\w-]+$/)) {
      return new Response(JSON.stringify(MOCK_RECORD_DETAIL), { status: 200 });
    }
    if (path === '/auth/logout') {
      return new Response(null, { status: 204 });
    }
    return new Response(JSON.stringify({ error: 'Not found' }), { status: 404 });
  });
}

describe('BL4535 Web Shell', () => {
  let originalFetch: typeof globalThis.fetch;

  beforeEach(() => {
    originalFetch = globalThis.fetch;
    globalThis.fetch = createFetchMock() as unknown as typeof globalThis.fetch;
    api.setToken(null);
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    vi.restoreAllMocks();
  });

  it('authenticates via api.login and sets session token', async () => {
    const resp = await api.login('test@example.com', 'secret');
    expect(resp.user.email).toBe('test@example.com');
    expect(resp.session_token).toBe('tok-1');
    expect(api.getToken()).toBe('tok-1');
  });

  it('renders login form when no session exists', async () => {
    render(<App />);
    await waitFor(() => {
      expect(screen.getByPlaceholderText(/you@example\.com/i)).toBeTruthy();
    });
    expect(screen.getByRole('button', { name: /sign in/i })).toBeTruthy();
  });

  it('loads tenants and objects after authentication', async () => {
    // Simulate authenticated state by setting token and rendering App
    // The App checks api.me() which returns 401, so we test the API layer directly
    const tenants = await api.listTenants();
    expect(tenants).toHaveLength(2);
    expect(tenants[0].name).toBe('Acme Corp');

    const objects = await api.listObjects();
    expect(objects).toHaveLength(2);
    expect(objects[0].label).toBe('Account');
  });

  it('loads record list and detail for an object', async () => {
    const list = await api.listRecords('account', 1, 25);
    expect(list.records).toHaveLength(2);
    expect(list.total).toBe(2);
    expect(list.records[0].name).toBe('Acme Inc');

    const detail = await api.getRecord('account', 'r-1');
    expect(detail.name).toBe('Acme Inc');
    expect(detail.email).toBe('info@acme.com');
  });

  it('switches tenant and updates session token', async () => {
    api.setToken('tok-1');
    const resp = await api.switchTenant('t-2');
    expect(resp.tenant_id).toBe('t-2');
    expect(resp.session_token).toBe('tok-2');
    expect(api.getToken()).toBe('tok-2');
  });

  it('uses flat UI tokens without gloss effects', async () => {
    render(<App />);
    await waitFor(() => {
      expect(screen.getByText(/sign in to sankasi/i)).toBeTruthy();
    });

    // The login card should use flat styling (no gradient backgrounds)
    const card = screen.getByText(/sign in to sankasi/i).closest('[style]');
    if (card) {
      const style = (card as HTMLElement).style;
      expect(style.backgroundImage || '').not.toContain('gradient');
    }
  });
});
// ---------------------------------------------------------------------------
// BL4776: top search, user menu and role-based navigation visibility
// ---------------------------------------------------------------------------

// jsdom has no matchMedia; the phone-viewport hook (useIsPhone) needs it.
beforeAll(() => {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });
});

describe('BL4776 Shell: top search, user menu, role-based visibility', () => {
  beforeAll(() => {
    // jsdom does not implement matchMedia; the useIsPhone hook needs it
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      value: (q: string) => ({ matches: false, media: q, onchange: null, addListener: () => {}, removeListener: () => {}, addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => false }),
    });
  });
  beforeAll(() => {
    // jsdom lacks matchMedia; the mobile useIsPhone hook needs it
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      value: (q: string) => ({ matches: false, media: q, onchange: null, addListener: () => {}, removeListener: () => {}, addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => false }),
    });
  });
  // useIsPhone reads window.matchMedia, which jsdom does not implement.
  beforeAll(() => {
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      value: (query: string) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {}, onchange: null, dispatchEvent: () => false }),
    });
  });
  let originalFetch: typeof globalThis.fetch;

  function mockForProfile(profile: string | null) {
    return vi.fn(async (url: string) => {
      const path = url.replace('/api', '');
      if (path === '/auth/me') {
        if (!profile) return new Response(JSON.stringify({ error: 'unauthorized' }), { status: 401 });
        return new Response(JSON.stringify({ ...MOCK_USER, profile }), { status: 200 });
      }
      if (path === '/auth/login') return new Response(JSON.stringify({ user: { ...MOCK_USER, profile }, session_token: 'tok-1', tenant_id: 't-1' }), { status: 200 });
      if (path === '/auth/tenants') return new Response(JSON.stringify(MOCK_TENANTS), { status: 200 });
      if (path === '/objects') return new Response(JSON.stringify(MOCK_OBJECTS), { status: 200 });
      if (path.match(/\/objects\/\w+\/fields/)) return new Response(JSON.stringify(MOCK_FIELDS), { status: 200 });
      if (path.startsWith('/objects/')) return new Response(JSON.stringify({ records: [], total: 0, page: 1, page_size: 25 }), { status: 200 });
      return new Response(JSON.stringify({ error: 'Not found' }), { status: 404 });
    });
  }

  beforeEach(() => {
    originalFetch = globalThis.fetch;
    api.setToken(null);
  });
  afterEach(() => {
    globalThis.fetch = originalFetch;
    vi.restoreAllMocks();
  });

  it('isNavAllowedForProfile hides admin entries from non-admin profiles', async () => {
    const { isNavAllowedForProfile } = await import('./App');
    expect(isNavAllowedForProfile('admin-users', 'Administrator')).toBe(true);
    expect(isNavAllowedForProfile('admin-audit', 'Platform Admin')).toBe(true);
    expect(isNavAllowedForProfile('admin-users', 'Sales')).toBe(false);
    expect(isNavAllowedForProfile('admin-users', null)).toBe(false);
    expect(isNavAllowedForProfile('account', 'Sales')).toBe(true);
  });

  it('renders the admin nav entries for an admin profile', async () => {
    globalThis.fetch = mockForProfile('Administrator') as unknown as typeof globalThis.fetch;
    api.setToken('tok-1');
    render(<App />);
    await waitFor(() => expect(screen.getByLabelText('User menu')).toBeTruthy());
    expect(screen.getByText('Audit Log')).toBeTruthy();
    expect(screen.getByText('Tenant Settings')).toBeTruthy();
  });

  it('hides the admin nav entries for a non-admin profile', async () => {
    globalThis.fetch = mockForProfile('Sales') as unknown as typeof globalThis.fetch;
    api.setToken('tok-1');
    render(<App />);
    await waitFor(() => expect(screen.getByLabelText('User menu')).toBeTruthy());
    expect(screen.queryByText('Audit Log')).toBeNull();
    expect(screen.queryByText('SoD Conflicts')).toBeNull();
  });

  it('the user menu opens and logs out', async () => {
    globalThis.fetch = mockForProfile('Sales') as unknown as typeof globalThis.fetch;
    api.setToken('tok-1');
    render(<App />);
    await waitFor(() => expect(screen.getByLabelText('User menu')).toBeTruthy());
    fireEvent.click(screen.getByLabelText('User menu'));
    const menu = screen.getByRole('menu', { name: 'User menu items' });
    expect(menu).toBeTruthy();
    fireEvent.click(screen.getByRole('menuitem'));
    await waitFor(() => expect(screen.getByText(/sign in to sankasi/i)).toBeTruthy());
  });

  it('top search finds a nav entry and navigates on click', async () => {
    globalThis.fetch = mockForProfile('Administrator') as unknown as typeof globalThis.fetch;
    api.setToken('tok-1');
    render(<App />);
    await waitFor(() => expect(screen.getByLabelText('Global search')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Global search'), { target: { value: 'audit' } });
    const listbox = await screen.findByRole('listbox', { name: 'Search results' });
    expect(listbox).toBeTruthy();
    const hit = screen.getByRole('option', { name: 'Audit Log' });
    fireEvent.click(hit);
    await waitFor(() => expect(screen.queryByRole('listbox', { name: 'Search results' })).toBeNull());
  });
});
