# Web design review 1 (BL4787)

Date: 7 Dec 2026. Reviewer: pc2-sk-9 (astra design review, coordinator-assigned).

Method: Playwright capture of every web page against origin/main 9412160 —
light and dark colour schemes, 1440x900 and 390x844 viewports (40 screenshots,
/home/debian/verify/bl4787/shots, login-phone captures failed only because the
script's own selector raced, not the app) — plus a programmatic audit per page:
horizontal overflow, unlabelled inputs, icon buttons without accessible text,
images without alt, focus visibility on the first button, body text contrast,
and tap-target sizes under 500px width (audit.json alongside).

Pages covered: login, record list (Accounts), record detail, CRM view,
procurement (requisitions / goods receipts / stock), manufacturing, projects,
service (Cases, Knowledge, Inbox, Work Orders).

## Scores (1-5 simplicity, 1-5 polish, against the flat Sankasi design)

| Page | Simplicity | Polish | Notes |
|------|-----------|--------|-------|
| Login | 5 | 3 | clean single card; two tap targets under 32px on phone; no light palette (see Finding 1) |
| Record list | 5 | 4 | flat table, sidebar nav, no overflow |
| Record detail | 5 | 4 | consistent card layout |
| CRM view | 5 | 4 | kanban and lists reuse the same kit |
| Procurement | 5 | 4 | requisitions, goods receipts, stock; refusals as role=alert |
| Manufacturing | 5 | 4 | same kit, wired to real endpoints |
| Projects | 5 | 4 | same kit |
| Service (4 pages) | 5 | 4 | same kit, SLA/inbox consistent |

Audit results across all 16 page x theme x size cells: no horizontal overflow,
0 unlabelled inputs, 0 textless buttons, 0 images without alt, body text
contrast 13.9:1 (token pair fg #e8e8e8 on bg #1a1a2e).

## Findings

1. **Light theme not implemented (polish 3 -> 4).** web/src/tokens.ts says
   "light mode via prefers-color-scheme" but no light palette exists: with
   prefers-color-scheme: light the body still computes rgb(26,26,46) /#1a1a2e
   (dark) in every capture. Fix: add a light palette (bg/panel/raised/fg/muted
   light equivalents, same accent) applied under `@media (prefers-color-scheme:
   light)` in the injected global CSS or applyTokens, with a vitest test
   asserting the light values resolve. Filed by the coordinator as a fix row.

2. **Login tap targets (minor).** Two interactive elements on the phone login
   measure under 32px in the smaller dimension. Fix: min-height 32px on the
   password visibility / any compact controls, or bump control padding.

3. Everything else passes: flat tokens only, no gloss, keyboard focus outline
   present on login, labels associated with htmlFor/useId, empty and error
   states shipped per BL4535/4780/4782/4778.

## Fix rows filed (polish under 4)

- FIX-1 (from Finding 1): web light theme — implement the light palette in
  web/src/tokens.ts (bg/bgPanel/bgRaised/fg/fgMuted/border light equivalents,
  same accent) applied under prefers-color-scheme: light, with a vitest test
  asserting the resolved body colours change with the scheme. Severity: polish.
- FIX-2 (from Finding 2): login phone tap targets — min-height 32px on login
  controls so every interactive element on the phone login measures >= 32px.
  Severity: polish.

Both pages otherwise meet the flat Sankasi bar; no other page scored under 4.
