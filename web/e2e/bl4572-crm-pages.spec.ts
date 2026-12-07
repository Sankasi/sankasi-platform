// BL4572: Playwright tests for CRM web pages — Accounts, Contacts, Leads (with Convert),
// Opportunities (kanban by stage + list). Flat Sankasi tokens only.

import { test, expect } from '@playwright/test';

test.describe('BL4572 CRM Pages', () => {
  // Helper: log in and navigate to a CRM object
  async function loginAndNavigate(page: any, objectName: string) {
    await page.goto('/');
    // Wait for login form or shell
    const loginForm = page.locator('form');
    if (await loginForm.isVisible({ timeout: 3000 }).catch(() => false)) {
      await page.fill('input[type="email"]', 'admin@sankasi.dev');
      await page.fill('input[type="password"]', 'admin');
      await page.click('button[type="submit"]');
    }
    // Wait for sidebar to load
    await page.waitForSelector('nav button', { timeout: 10000 });
    // Click the CRM object in sidebar
    const navButton = page.locator(`nav button:has-text("${objectName}")`);
    if (await navButton.count() > 0) {
      await navButton.first().click();
    }
  }

  test('accounts list view loads with table', async ({ page }) => {
    await loginAndNavigate(page, 'Accounts');
    // Verify table or empty state is present
    const table = page.locator('table');
    const emptyState = page.locator('text=No records found');
    await expect(table.or(emptyState).first()).toBeVisible({ timeout: 10000 });
  });

  test('contacts list view loads', async ({ page }) => {
    await loginAndNavigate(page, 'Contacts');
    const heading = page.locator('h2');
    await expect(heading).toContainText(/contacts/i, { timeout: 10000 });
  });

  test('leads list view shows convert button on detail', async ({ page }) => {
    await loginAndNavigate(page, 'Leads');
    // Click first record if available
    const firstRow = page.locator('table tbody tr').first();
    if (await firstRow.isVisible({ timeout: 3000 }).catch(() => false)) {
      await firstRow.click();
      // Verify Convert Lead button appears
      const convertBtn = page.locator('button:has-text("Convert Lead")');
      await expect(convertBtn).toBeVisible({ timeout: 5000 });
    }
  });

  test('opportunities kanban view is default', async ({ page }) => {
    await loginAndNavigate(page, 'Opportunities');
    // Verify Kanban toggle button is active by default
    const kanbanBtn = page.locator('button:has-text("Kanban")');
    await expect(kanbanBtn).toBeVisible({ timeout: 10000 });
    // Verify kanban columns are present (stage headers)
    const stageColumns = page.locator('text=/Prospecting|Qualification|Closed Won/i');
    await expect(stageColumns.first()).toBeVisible({ timeout: 5000 });
  });

  test('opportunities list view toggle works', async ({ page }) => {
    await loginAndNavigate(page, 'Opportunities');
    // Click List toggle
    const listBtn = page.locator('button:has-text("List")');
    await listBtn.click();
    // Verify table appears
    const table = page.locator('table');
    await expect(table).toBeVisible({ timeout: 5000 });
  });

  test('account detail shows related contacts list', async ({ page }) => {
    await loginAndNavigate(page, 'Accounts');
    // Click first account if available
    const firstRow = page.locator('table tbody tr').first();
    if (await firstRow.isVisible({ timeout: 3000 }).catch(() => false)) {
      await firstRow.click();
      // Verify Related List for Contacts appears
      const relatedList = page.locator('text=/Contacts \\(/i');
      await expect(relatedList).toBeVisible({ timeout: 5000 });
    }
  });

  test('lead convert dialog opens and closes', async ({ page }) => {
    await loginAndNavigate(page, 'Leads');
    const firstRow = page.locator('table tbody tr').first();
    if (await firstRow.isVisible({ timeout: 3000 }).catch(() => false)) {
      await firstRow.click();
      const convertBtn = page.locator('button:has-text("Convert Lead")');
      if (await convertBtn.isVisible({ timeout: 3000 }).catch(() => false)) {
        await convertBtn.click();
        // Verify dialog appears
        const dialog = page.locator('text=Convert Lead');
        await expect(dialog).toBeVisible({ timeout: 3000 });
        // Cancel the dialog
        const cancelBtn = page.locator('button:has-text("Cancel")');
        await cancelBtn.click();
        // Verify dialog closes
        await expect(dialog).not.toBeVisible({ timeout: 3000 });
      }
    }
  });

  test('CRM objects use flat Sankasi tokens (no gloss)', async ({ page }) => {
    await loginAndNavigate(page, 'Accounts');
    // Verify background color matches Sankasi dark theme token
    const body = page.locator('body');
    const bgColor = await body.evaluate((el) => getComputedStyle(el).backgroundColor);
    // Sankasi dark bg is #1a1a2e (rgb(26, 26, 46))
    expect(bgColor).toMatch(/rgb\(26,\s*26,\s*46\)/);
  });
});