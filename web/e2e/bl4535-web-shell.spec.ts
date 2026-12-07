// BL4535: Playwright E2E tests for the web app shell.
// Acceptance: login, switching business and opening a custom-object record.
// These tests run against the dev server with mocked API responses via route().

import { test, expect, Page } from '@playwright/test';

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

async function mockApi(page: Page) {
  await page.route('**/api/auth/me', route =>
    route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: 'unauthorized' }) })
  );
  await page.route('**/api/auth/login', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ user: MOCK_USER, session_token: 'tok-1', tenant_id: 't-1' }) })
  );
  await page.route('**/api/auth/tenants', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_TENANTS) })
  );
  await page.route('**/api/auth/switch-tenant', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ tenant_id: 't-2', role_name: 'admin', session_token: 'tok-2' }) })
  );
  await page.route('**/api/objects', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_OBJECTS) })
  );
  await page.route('**/api/objects/*/fields', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_FIELDS) })
  );
  await page.route('**/api/objects/*/records?*', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_RECORDS) })
  );
  await page.route('**/api/objects/*/records/r-1', route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(MOCK_RECORD_DETAIL) })
  );
  await page.route('**/api/auth/logout', route =>
    route.fulfill({ status: 204 })
  );
}

test.describe('BL4535 Web Shell E2E', () => {
  test.beforeEach(async ({ page }) => {
    await mockApi(page);
  });

  test('login form renders and authenticates', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByPlaceholder(/you@example\.com/i)).toBeVisible();
    await expect(page.getByRole('button', { name: /sign in/i })).toBeVisible();

    await page.getByPlaceholder(/you@example\.com/i).fill('test@example.com');
    await page.getByPlaceholder(/password/i).fill('secret');
    await page.getByRole('button', { name: /sign in/i }).click();

    // After login, the app should navigate away from the login form
    await expect(page.getByPlaceholder(/you@example\.com/i)).not.toBeVisible({ timeout: 10_000 });
  });

  test('business switcher shows tenants after login', async ({ page }) => {
    await page.goto('/');
    await page.getByPlaceholder(/you@example\.com/i).fill('test@example.com');
    await page.getByPlaceholder(/password/i).fill('secret');
    await page.getByRole('button', { name: /sign in/i }).click();

    // Wait for post-login state; the tenant switcher should appear
    await expect(page.getByText(/acme corp|beta ltd/i).first()).toBeVisible({ timeout: 10_000 });
  });

  test('record list loads for an object after login', async ({ page }) => {
    await page.goto('/');
    await page.getByPlaceholder(/you@example\.com/i).fill('test@example.com');
    await page.getByPlaceholder(/password/i).fill('secret');
    await page.getByRole('button', { name: /sign in/i }).click();

    // Navigate to accounts list (the first object in the nav)
    await expect(page.getByText(/accounts/i).first()).toBeVisible({ timeout: 10_000 });
    await page.getByText(/accounts/i).first().click();

    // Record list should show the mocked records
    await expect(page.getByText('Acme Inc')).toBeVisible({ timeout: 10_000 });
    await expect(page.getByText('Globex')).toBeVisible();
  });

  test('record detail opens when clicking a record', async ({ page }) => {
    await page.goto('/');
    await page.getByPlaceholder(/you@example\.com/i).fill('test@example.com');
    await page.getByPlaceholder(/password/i).fill('secret');
    await page.getByRole('button', { name: /sign in/i }).click();

    await expect(page.getByText(/accounts/i).first()).toBeVisible({ timeout: 10_000 });
    await page.getByText(/accounts/i).first().click();
    await expect(page.getByText('Acme Inc')).toBeVisible({ timeout: 10_000 });

    // Click the record to open detail view
    await page.getByText('Acme Inc').click();
    await expect(page.getByText('info@acme.com')).toBeVisible({ timeout: 10_000 });
  });

  test('flat UI kit uses no gloss or gradient backgrounds', async ({ page }) => {
    await page.goto('/');
    const loginHeading = page.getByText(/sign in to sankasi/i);
    await expect(loginHeading).toBeVisible();

    // Verify the login card has no gradient background (flat UI per Sankasi tokens)
    const card = loginHeading.locator('..');
    const bg = await card.evaluate(el => getComputedStyle(el).backgroundImage);
    expect(bg).not.toContain('gradient');
  });
});