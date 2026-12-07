// BL4622: Tests for offline-tolerant draft queue (IndexedDB).
// Verifies save, retrieve, filter, delete, sync status update, and purge.

import { describe, it, expect, beforeEach } from 'vitest';
import { saveDraft, getDraft, getDrafts, deleteDraft, updateDraftSyncStatus, purgeOldSyncedDrafts } from './drafts';

// fake-indexeddb is used in vitest/jsdom environment
import 'fake-indexeddb/auto';

describe('BL4622 offline drafts', () => {
  beforeEach(async () => {
    // Clear all drafts between tests
    const all = await getDrafts();
    for (const d of all) {
      await deleteDraft(d.id);
    }
  });

  it('saves a new draft with pending status', async () => {
    const draft = await saveDraft({
      objectApiName: 'contact',
      fields: { name: 'Alice', email: 'alice@example.com' },
    });
    expect(draft.id).toBeTruthy();
    expect(draft.objectApiName).toBe('contact');
    expect(draft.syncStatus).toBe('pending');
    expect(draft.fields.name).toBe('Alice');
    expect(draft.createdAt).toBeGreaterThan(0);
    expect(draft.updatedAt).toBeGreaterThanOrEqual(draft.createdAt);
  });

  it('retrieves a saved draft by id', async () => {
    const saved = await saveDraft({
      objectApiName: 'invoice',
      fields: { total: 100 },
    });
    const retrieved = await getDraft(saved.id);
    expect(retrieved).toBeDefined();
    expect(retrieved!.id).toBe(saved.id);
    expect(retrieved!.fields.total).toBe(100);
  });

  it('returns undefined for non-existent draft', async () => {
    const result = await getDraft('nonexistent-id');
    expect(result).toBeUndefined();
  });

  it('filters drafts by syncStatus', async () => {
    await saveDraft({ objectApiName: 'a', fields: {} });
    await saveDraft({ objectApiName: 'b', fields: {} });
    const pending = await getDrafts({ syncStatus: 'pending' });
    expect(pending.length).toBe(2);
    const synced = await getDrafts({ syncStatus: 'synced' });
    expect(synced.length).toBe(0);
  });

  it('filters drafts by objectApiName', async () => {
    await saveDraft({ objectApiName: 'contact', fields: {} });
    await saveDraft({ objectApiName: 'invoice', fields: {} });
    await saveDraft({ objectApiName: 'contact', fields: {} });
    const contacts = await getDrafts({ objectApiName: 'contact' });
    expect(contacts.length).toBe(2);
    const invoices = await getDrafts({ objectApiName: 'invoice' });
    expect(invoices.length).toBe(1);
  });

  it('updates an existing draft preserving createdAt', async () => {
    const original = await saveDraft({
      objectApiName: 'contact',
      fields: { name: 'Bob' },
    });
    const originalCreated = original.createdAt;

    // Small delay to ensure updatedAt differs
    await new Promise((r) => setTimeout(r, 5));

    const updated = await saveDraft({
      id: original.id,
      objectApiName: 'contact',
      fields: { name: 'Bobby' },
    });
    expect(updated.id).toBe(original.id);
    expect(updated.createdAt).toBe(originalCreated);
    expect(updated.updatedAt).toBeGreaterThan(originalCreated);
    expect(updated.fields.name).toBe('Bobby');
  });

  it('deletes a draft', async () => {
    const draft = await saveDraft({ objectApiName: 'x', fields: {} });
    await deleteDraft(draft.id);
    const result = await getDraft(draft.id);
    expect(result).toBeUndefined();
  });

  it('updates sync status and error message', async () => {
    const draft = await saveDraft({ objectApiName: 'y', fields: {} });
    await updateDraftSyncStatus(draft.id, 'failed', 'Network timeout');
    const updated = await getDraft(draft.id);
    expect(updated!.syncStatus).toBe('failed');
    expect(updated!.errorMessage).toBe('Network timeout');
  });

  it('purges old synced drafts but keeps recent ones', async () => {
    const recent = await saveDraft({ objectApiName: 'z', fields: {} });
    await updateDraftSyncStatus(recent.id, 'synced');

    // Create an old synced draft by directly manipulating updatedAt
    const old = await saveDraft({ objectApiName: 'old', fields: {} });
    await updateDraftSyncStatus(old.id, 'synced');
    // Manually set updatedAt to 8 days ago via re-save with manipulated timestamp
    const db = await new Promise<IDBDatabase>((resolve) => {
      const req = indexedDB.open('sankasi-mobile-drafts', 1);
      req.onsuccess = () => resolve(req.result);
    });
    await new Promise<void>((resolve) => {
      const tx = db.transaction('drafts', 'readwrite');
      const store = tx.objectStore('drafts');
      const getReq = store.get(old.id);
      getReq.onsuccess = () => {
        const record = getReq.result;
        record.updatedAt = Date.now() - 8 * 24 * 60 * 60 * 1000;
        store.put(record);
      };
      tx.oncomplete = () => resolve();
    });

    const purged = await purgeOldSyncedDrafts();
    expect(purged).toBe(1);

    const remaining = await getDrafts({ syncStatus: 'synced' });
    expect(remaining.length).toBe(1);
    expect(remaining[0].id).toBe(recent.id);
  });
});