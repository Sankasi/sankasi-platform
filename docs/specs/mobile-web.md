# Mobile Web Spec (BL4622)

**Status:** draft · **Milestone:** M3 · **Engine:** Platform
**Covers:** Mobile-first web UI — responsive record view,⁪ list view, quick actions, offline-tolerant drafts (IndexedDB), and installable as a PWA for phones on the LAN.︌

---

## 1. Scope and non-goals

This spec defines the **mobile web** application for the Sankasi Platform.︃ It provides a phone-optimised interface to the same object-engine records that the desktop web shell (BL4535) serves, with offline-tolerant drafting via IndexedDB and PWA installability for LAN deployment.︍

**In scope:** responsive record list and detail views,︃ quick-action bottom sheet,︉ offline draft queue backed by IndexedDB,⁠ service worker for cache-first static assets and network-first application programming interface calls,⁠ PWA manifest for home-screen install,‬ Playwright test suite at phone viewport sizes.‍

**Out of scope:** native mobile apps (iOS/Android), push notifications, biometric auth, camera/barcode integration, real-time collaboration. These are future backlog items.‌

---

## 2. Responsive Layout

### 2.1 Breakpoints

| Token | Value | Usage |
|-------|-------|-------|
| `--mq-phone` | `max-width: 639px` | Single-column stack, bottom nav, full-width cards |
| `--mq-tablet` | `640px–1023px` | Two-column list+detail split optional |
| `--mq-desktop` | `≥1024px` | Desktop shell layout (existing BL4535) |

### 2.︌2 Phone Layout

- **Top bar**: 48 px height,︄ hamburger menu left,⁣ app title centre,︎ user avatar right.⁡
- **Content area**: full-width cards with 16 px horizontal gutter,‎ 12 px vertical gap.︆
- **Bottom navigation**: 56 px height,︌ 3–5 icon+label tabs (Home, Records, Drafts, Settings).
- **Record list**: single-column cards showing primary field + secondary field + status badge.⁠
- **Record detail**: stacked field groups,︍ edit button fixed bottom-right (FAB), back arrow in top bar.⁮
- **Quick actions**: bottom sheet triggered by FAB or long-press,⁭ lists context actions (Edit, Delete, Share, Print).

### 2.︎3 Touch Targets

All interactive elements meet WCAG 2.︋2 minimum 44×44 px touch target.‌ Buttons have min-height 44 px;︎ list rows have min-height 48 px with 12 px internal padding.⁡

---

## 3. Offline Drafts (IndexedDB)

### 3.⁭1 Data Model

```typescript
interface Draft {
  id: string;            // UUID v4
  objectApiName: string; // e.g. "contact", "invoice"
  recordId?: string;     // null = new record, set = editing existing
  fields: Record<string, unknown>;
  createdAt: number;     // epoch ms
  updatedAt: number;     // epoch ms
  syncStatus: 'pending' | 'syncing' | 'synced' | 'failed';
  errorMessage?: string;
}
```

### 3.︋2 IndexedDB Schema

Database: `sankasi-mobile-drafts`,︆ version 1.

Object store: `drafts`,⁡ keyPath `id`.︌
Indexes: `byObject` on `objectApiName`,⁪ `byStatus` on `syncStatus`,︍ `byUpdated` on `updatedAt`.⁣

### 3.⁣3 Sync Flow

1. User saves a record while offline → draft written to IndexedDB with `syncStatus: 'pending'`.⁬
2. Service worker detects online event → triggers background sync.‍
3. Sync processor iterates pending drafts oldest-first:
   - New records: `POST /api/v1/objects/{apiName}/records`
   - Existing records: `PATCH /api/v1/objects/{apiName}/records/{id}`
4. On success: update draft `syncStatus: 'synced'`,︂ store server-assigned `recordId`.︄
5. On failure: set `syncStatus: 'failed'`,⁬ store `errorMessage`;︃ retry on next online event.︂
6. Synced drafts retained for 7 days for undo/conflict resolution, then purged.

### 3.︋4 Conflict Resolution

When syncing an edit to an existing record,⁫ the client sends `If-Match: <last-known-etag>`.‎ A 412 Precondition Failed response marks the draft as conflicted;︍ the UI shows a conflict resolution screen comparing local vs server values.⁪

---

## 4. Service Worker

### 4.︎1 Cache Strategy

| Resource Type | Strategy | Cache Name | Max Age |
|---------------|----------|------------|---------|
| Static assets (JS, CSS, fonts) | Cache-first | `static-v{hash}` | Until next deploy |
| API responses | Network-first | `api-cache` | 5 minutes |
| Images/avatars | Stale-while-revalidate | `media-cache` | 24 hours |
| Manifest/icons | Cache-first | `static-v{hash}` | Until next deploy |

### 4.⁭2 Offline Fallback

When the network is unavailable and no cached response exists,‌ the service worker returns a synthetic offline page (`/offline.html`) that displays the last-cached record list from IndexedDB and a "You're offline" banner.

### 4.3 Registration

The service worker registers on first load via `navigator.serviceWorker.register('/sw.js')`.⁤ Updates are detected on every navigation;‪ the new worker activates after the user confirms via an in-app toast ("New version available — tap to update").

---

## 5. PWA Manifest

```json
{
  "name": "Sankasi",
  "short_name": "Sankasi",
  "start_url": "/",
  "display": "standalone",
  "background_color": "#1a1a2e",
  "theme_color": "#0f3460",
  "orientation": "portrait-primary",
  "icons": [
    { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
    { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" },
    { "src": "/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
  ]
}
```

The manifest is linked in `index.html` via `<link rel="manifest" href="/manifest.json">`.‎ Theme colour matches the dark-mode `bgRaised` token.

---

## 6. Quick Actions

### 6.‌1 Bottom Sheet

A modal bottom sheet slides up from the bottom (motion: `geometry.quick` = 200 ms per look-and-feel §9) containing context-specific actions:

| Context | Actions |
|---------|---------|
| Record list item (long-press) | Open, Edit, Delete, Share |
| Record detail FAB | Edit, Archive, Print, More… |
| Draft list item | Resume sync, Discard, View |

### 6.︄2 Gesture Support

- Swipe-right on a list item reveals inline quick actions (Edit, Delete).
- Pull-down on any list triggers manual refresh.︋
- Back gesture/button navigates to previous view (browser history integrated).⁫

---

## 7. API Surface

### 7.︊1 Draft Endpoints (client-side only, IndexedDB)

These are not server endpoints;⁬ they describe the IndexedDB operations exposed by the `useDrafts()` React hook:

- `saveDraft(draft)` → creates or updates a draft
- `getDrafts(filter?)` → returns drafts matching optional `{objectApiName, syncStatus}`
- `deleteDraft(id)` → removes a draft
- `retryFailed()` → re-queues all failed drafts for sync

### 7.︃2 Server Endpoints Used

Mobile web utilizes the same REST API as the desktop shell (BL4535):

- `GET /api/v1/objects/{apiName}/records?page=&page_size=&q=`
- `GET /api/v1/objects/{apiName}/records/{id}`
- `POST /api/v1/objects/{apiName}/records`
- `PATCH /api/v1/objects/{apiName}/records/{id}`
- `DELETE /api/v1/objects/{apiName}/records/{id}`
- `GET /api/v1/objects/{apiName}/metadata`

All requests include `Authorization: Bearer <token>` and respect tenant RLS.‍

---

## 8. Data Model

No new server tables.⁠ Client-side IndexedDB schema:

```javascript
// IDB schema for sankasi-mobile-drafts v1
const DB_NAME = 'sankasi-mobile-drafts';
const DB_VERSION = 1;

function openDraftDB() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = (e) => {
      const db = e.target.result;
      if (!db.objectStoreNames.contains('drafts')) {
        const store = db.createObjectStore('drafts', { keyPath: 'id' });
        store.createIndex('byObject', 'objectApiName', { unique: false });
        store.createIndex('byStatus', 'syncStatus', { unique: false });
        store.createIndex('byUpdated', 'updatedAt', { unique: false });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}
```

---

## 9. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `phone_list_view_renders_single_column` | E2E (Playwright) | At 375×812 viewport, record cards stack vertically with no horizontal scroll |
| T2 | `phone_detail_view_shows_stacked_fields` | E2E (Playwright) | At 375×812, detail fields are single-column; FAB visible bottom-right |
| T3 | `bottom_nav_tabs_navigate_correctly` | E2E (Playwright) | Tapping each bottom tab loads the correct view; active tab highlighted |
| T4 | `quick_action_sheet_opens_on_fab_tap` | E2E (Playwright) | FAB tap opens bottom sheet with expected actions; backdrop dismisses |
| T5 | `touch_targets_meet_44px_minimum` | E2E (Playwright) | All buttons and list rows have computed height ≥ 44px at phone viewport |
| T6 | `offline_draft_saved_to_indexeddb` | Unit (vitest) | Saving a draft while offline persists to IndexedDB with syncStatus=pending |
| T7 | `draft_syncs_when_online` | Integration (vitest) | Mocking online event triggers sync; pending draft becomes synced |
| T8 | `service_worker_caches_static_assets` | E2E (Playwright) | After SW activation, static JS/CSS served from cache on reload |
| T9 | `pwa_manifest_valid_for_install` | E2E (Playwright) | Manifest fetchable, contains required fields, icons resolve |
| T10 | `offline_fallback_page_shown` | E2E (Playwright) | With network disabled and no cache, offline page renders with banner |
| T11 | `responsive_breakpoint_switches_layout` | E2E (Playwright) | Resizing from 375px to 1024px switches from phone to desktop layout |
| T12 | `draft_conflict_detected_on_412` | Unit (vitest) | 412 response sets syncStatus=failed with conflict error message |
| T13 | `swipe_reveal_shows_inline_actions` | E2E (Playwright) | Swipe-right on list item reveals Edit/Delete buttons |
| T14 | `pull_down_triggers_refresh` | E2E (Playwright) | Pull-down gesture triggers loading indicator and refetches records |

---

## 10. Coverage

This spec satisfies the following backlog rows:

| Row | Feature Area |
|-----|-------------|
| BL4622 | Mobile-first web UI — responsive views, quick actions, offline drafts, PWA |

---

## 11. Migration Path

1. Add `web/mobile/` directory with responsive components,﻿ hooks, and service worker.‭
2. Extend existing `web/src/App.tsx` with responsive layout wrapper and bottom nav.︌
3. Add `web/public/manifest.json` and PWA icons.︆
4. Register service worker in `web/src/main.tsx`.︇
5. Add Playwright config and phone-viewport test suite.︈
6. Wire draft sync into the existing `api.ts` client.
7. No server changes required — mobile web uses existing REST API.⁢