# Sankasi Platform: design (v0.1, 5 Dec 2026)

An open-source (Apache-2.0) business platform: CRM and ERP in the spirit of Salesforce + SAP.
It runs on a small-business owner's laptop and is shared with staff over the LAN, or on a server with Docker.
Business apps (US first, India second) and later the IGA, PAM and security suites are built on top of it.

## Principles
1. **Multi-tenant by design.** Every business is a tenant. Every tenant-owned table has `tenant_id` and a Postgres
   row-level-security policy from day one. A laptop install is just a deployment with one or more tenants;
   the owner may run several US and India businesses from one laptop.
2. **Generic core plus country packs.** No country logic in the core. Tax, payroll, compliance, banking,
   e-invoicing and locale formats live in country packs (`packs/us`, `packs/in`) behind stable interfaces.
3. **PostgreSQL everywhere.** Bundled on laptops; in server mode, stateless app instances share one primary
   (plus replicas later). Background jobs and locks are in Postgres (`FOR UPDATE SKIP LOCKED`). No multi-master sync.
4. **Same code on laptop and server.** Laptop mode: a systemd service bound to the LAN with mDNS discovery
   (`<business>.local`) and TLS from a local CA. Server mode: Docker images, docker-compose now, Helm later.
5. **Auditable.** An append-only, hash-chained audit log of every write, per tenant.
6. **Sankasi look.** Flat, calm UI that follows the OS design tokens (no gloss); astra reviews every screen.

## Goal: 100% of Salesforce and SAP (owner, 5 Dec 2026)
The platform must eventually cover everything Salesforce and SAP S/4HANA offer. That is only reachable if the core
is a **metadata-driven application platform** (as Salesforce's own platform is), so that most features are
configuration on top of shared engines rather than hand-built screens. The core therefore includes:
- **Object engine:** custom objects and fields (all types: lookup, master-detail, formula, roll-up, picklist,
  currency, geolocation), record types, page layouts, list views, related lists, and schema changes at runtime with migrations.
- **Rules:** validation rules, a formula language, duplicate/matching rules, assignment and escalation rules.
- **Automation:** a flow engine (record-triggered, scheduled, screen flows), approval processes, workflow and
  webhooks; a sandboxed scripting runtime for custom logic (WASM) in place of Apex.
- **Security model:** profiles, permission sets, field-level security, org-wide defaults, role hierarchy,
  sharing rules, manual sharing and teams, all on top of tenant RLS.
- **Analytics:** reports (tabular, summary, matrix, joined), dashboards, scheduled exports, and an analytics store.
- **Integration:** REST/GraphQL/bulk APIs, change data capture and events, OData for SAP-style integration,
  and import/export wizards.
- **Experience:** portals for customers and partners (Experience Cloud), email/SMS templates, and a mobile-friendly UI.

The full product-by-product map (Salesforce clouds and SAP modules → platform engine or app → milestone)
is in `docs/COVERAGE.md` and is the source of truth for "100%". Every row there has a status: planned, in progress or done.

## Identity in the core; IGA, PAM and security as suites (owner question, 5 Dec)
- **Core (every app needs it):** the identity provider (users, groups, directory, password, MFA and passkeys,
  sessions), an OIDC/SAML server so other software can sign in through Sankasi, SCIM for provisioning,
  roles and permission sets, the approval/workflow engine and the audit log.
- **IGA suite (an app on the core):** joiner/mover/leaver lifecycle, access requests and approvals,
  periodic access reviews and certifications, segregation-of-duties policies (SAP GRC style), role mining,
  and connectors that provision accounts in external systems (AD/LDAP, Microsoft 365, Google Workspace, SaaS apps).
  It governs the platform's own apps first, then external systems.
- **PAM suite (an app, with its own hardened vault service):** a credential vault, just-in-time privileged access,
  password rotation, session brokering and recording. The vault runs as a separate process with its own keys
  (TPM/HSM where available) so a bug in a business app cannot read secrets.
- **Security suite:** detection over the audit log and OS telemetry, plus policy and compliance reporting.

## Layers
```
Sankasi OS  (device security, updates, desktop)
  └─ Platform core   identity & roles · tenancy/RLS · audit · data model kit · workflow · jobs · API ·
  │                  files/storage · backup/restore · country-pack framework · web UI kit · LAN server
  └─ Apps            CRM · Accounting/GL · Sales & invoicing · Purchasing · Inventory · HR/Payroll ·
                     (later) IGA · PAM · Security suite
```

## Stack
- Backend: Rust (tokio, axum, sqlx with compile-time-checked queries, sqlx migrations), OpenAPI generated from code.
- Database: PostgreSQL 16+. Each request runs in a transaction that sets `app.tenant_id` and `app.user_id`
  with `SET LOCAL`; RLS policies read them. The app connects as a non-owner role, so RLS cannot be bypassed.
- Web: TypeScript, React, Vite. One shared UI kit (forms, data grid, record pages) driven by metadata.
- Auth: local accounts (argon2id) and sessions first; OIDC, passkeys and SSO later (the IGA suite builds on this).
- Packaging: Debian packages for Sankasi OS (`sankasi-platform`), Docker images, and docker-compose.

## Core model (first cut)
- `tenant` (business): name, country_pack, base currency, time zone, fiscal year.
- `user`, `membership(user, tenant, role)`, `role`, `permission`: a user may belong to several tenants
  (business switcher).
- `party`: a person or organisation; roles of a party are customer, vendor, employee and contact.
- `audit_event`: tenant, actor, action, entity, before/after (JSON), prev_hash, hash.
- `job`: queue with SKIP LOCKED workers, retries and schedules.
- Metadata-driven custom fields per tenant (JSONB plus a registry), used by CRM and ERP objects.

## Milestones
- **M0 Foundations:** repo, CI, tenancy/RLS, identity, audit, API skeleton, jobs, web shell, packs framework,
  Docker and laptop mode. The exit test: two tenants on one install can never see each other's rows (proved by tests).
- **M1 CRM core:** parties, accounts, contacts, leads, opportunities and activities; record pages and list views.
  Export to the public Sankasi/platform at the end of M1.
- **M2 Accounting core:** chart of accounts, journal, GL, AR/AP, invoices and payments, multi-currency;
  US pack (sales tax hooks, 1099 basics) and IN pack (GST, e-invoice hooks).
- **M3 onward:** inventory, purchasing, HR/payroll per pack, owner dashboard across tenants, inter-company.

## Non-goals for now
Multi-master/offline sync, a plugin marketplace, mobile apps.
