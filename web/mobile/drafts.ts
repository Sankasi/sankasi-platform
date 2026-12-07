// BL4622: Offline-tolerant draft queue backed by IndexedDB.
// Drafts persist across sessions and sync when connectivity returns.

export interface Draft {
  id: string;
  objectApiName: string;
  recordId?: string; // null = new record, set = editing existing
  fields: Record<string, unknown>;
  createdAt: number;
  updatedAt: number;
  syncStatus: 'pending' | 'syncing' | 'synced' | 'failed';
  errorMessage?: string;
}

const DB_NAME = 'sankasi-mobile-drafts';
const DB_VERSION = 1;
const STORE_NAME = 'drafts';

function openDraftDB(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        const store = db.createObjectStore(STORE_NAME, { keyPath: 'id' });
        store.createIndex('byObject', 'objectApiName', { unique: false });
        store.createIndex('byStatus', 'syncStatus', { unique: false });
        store.createIndex('byUpdated', 'updatedAt', { unique: false });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function generateId(): string {
  // Simple UUID v4 generator for environments without crypto.randomUUID
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, (c) => {
    const r = (Math.random() * 16) | 0;
    const v = c === 'x' ? r : (r & 0x3) | 0x8;
    return v.toString(16);
  });
}

export async function saveDraft(draft: Omit<Draft, 'id' | 'createdAt' | 'updatedAt' | 'syncStatus'> & { id?: string }): Promise<Draft> {
  const db = await openDraftDB();
  const now = Date.now();
  const record: Draft = {
    id: draft.id || generateId(),
    objectApiName: draft.objectApiName,
    recordId: draft.recordId,
    fields: draft.fields,
    createdAt: draft.id ? now : now, // preserve original createdAt on update
    updatedAt: now,
    syncStatus: 'pending',
  };

  // If updating an existing draft, preserve createdAt
  if (draft.id) {
    const existing = await getDraft(draft.id);
    if (existing) {
      record.createdAt = existing.createdAt;
    }
  }

  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, 'readwrite');
    tx.objectStore(STORE_NAME).put(record);
    tx.oncomplete = () => resolve(record);
    tx.onerror = () => reject(tx.error);
  });
}

export async function getDraft(id: string): Promise<Draft | undefined> {
  const db = await openDraftDB();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, 'readonly');
    const req = tx.objectStore(STORE_NAME).get(id);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function getDrafts(filter?: { objectApiName?: string; syncStatus?: Draft['syncStatus'] }): Promise<Draft[]> {
  const db = await openDraftDB();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, 'readonly');
    const store = tx.objectStore(STORE_NAME);
    let req: IDBRequest<Draft[]>;

    if (filter?.syncStatus) {
      const index = store.index('byStatus');
      req = index.getAll(filter.syncStatus);
    } else if (filter?.objectApiName) {
      const index = store.index('byObject');
      req = index.getAll(filter.objectApiName);
    } else {
      req = store.getAll();
    }

    req.onsuccess = () => resolve(req.result || []);
    req.onerror = () => reject(req.error);
  });
}

export async function deleteDraft(id: string): Promise<void> {
  const db = await openDraftDB();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, 'readwrite');
    tx.objectStore(STORE_NAME).delete(id);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function updateDraftSyncStatus(id: string, status: Draft['syncStatus'], errorMessage?: string): Promise<void> {
  const db = await openDraftDB();
  const draft = await getDraft(id);
  if (!draft) return;

  draft.syncStatus = status;
  draft.updatedAt = Date.now();
  if (errorMessage !== undefined) {
    draft.errorMessage = errorMessage;
  }

  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, 'readwrite');
    tx.objectStore(STORE_NAME).put(draft);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

/** Purge synced drafts older than 7 days. */
export async function purgeOldSyncedDrafts(): Promise<number> {
  const db = await openDraftDB();
  const cutoff = Date.now() - 7 * 24 * 60 * 60 * 1000;
  const synced = await getDrafts({ syncStatus: 'synced' });
  let purged = 0;

  for (const draft of synced) {
    if (draft.updatedAt < cutoff) {
      await deleteDraft(draft.id);
      purged++;
    }
  }
  return purged;
}