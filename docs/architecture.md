# Architecture

Sankasi Platform is a metadata-driven business application platform: CRM and ERP apps run on
shared engines (objects, formulas, flows, reports, security) instead of hand-built screens.
This document maps the layers and the crates.

## Layers

```text
┌──────────────────────────────────────────────────────────────────────┐
│ Web UI  (React + TypeScript, Vite; metadata-driven record pages,     │
│          list views, forms, dashboards; mobile-first variant)        │
├──────────────────────────────────────────────────────────────────────┤
│ API server (sankasi-server, axum)                                    │
│   REST /api · GraphQL · bulk · OData · change data capture · jobs    │
├──────────────────────────────────────────────────────────────────────┤
│ Apps                                                                 │
│   crm (leads/accounts/contacts/opportunities/cases) · sales ·        │
│   commerce-b2b · ledger/ap/purchasing (finance) · hr · portal ·      │
│   recruiting · marketing · field-service · projects · industries     │
├──────────────────────────────────────────────────────────────────────┤
│ Engines                                                              │
│   object/metadata model · formula language · flow automation ·       │
│   script runtime · reports (tabular/summary/matrix) · dashboards ·   │
│   analytics-store · AI/ML · jobs queue · cpq · knowledge · omnichannel│
├──────────────────────────────────────────────────────────────────────┤
│ Core                                                                 │
│   tenancy + Postgres row-level security · auth/identity · audit      │
│   (append-only, hash-chained) · country packs (us/in) · files · db   │
├──────────────────────────────────────────────────────────────────────┤
│ PostgreSQL 16 — app connects as a non-owner role; every request sets │
│   app.tenant_id / app.user_id with SET LOCAL, RLS enforces tenancy   │
└──────────────────────────────────────────────────────────────────────┘
```

## How a request flows

1. The web client calls the API server (`crates/server`) over REST (or GraphQL/OData/bulk).
2. The server authenticates the session (`crates/auth`), then opens a transaction and
   `SET LOCAL app.tenant_id` / `app.user_id` (`crates/db`).
3. The engine that owns the entity (object engine, flow, reports, …) reads and writes rows;
   Postgres RLS prevents cross-tenant access even under a bug.
4. Every write appends an event to the hash-chained audit log (`crates/audit`).
5. Long work (sends, imports, scheduled reports) goes through the job queue
   (`crates/jobs`, `FOR UPDATE SKIP LOCKED`).

## Crate map

### Core

| Crate | Purpose |
|---|---|
| `core` | shared types and primitives used across the platform |
| `db` | connection pool, tenant context (SET LOCAL), migrations, test helpers |
| `auth` | users, sessions, passwords (argon2id), memberships, roles |
| `audit` | append-only, hash-chained audit log per tenant |
| `packs` | country-pack framework (tax, payroll, compliance behind stable interfaces; `us`, `in`) |
| `jobs` | Postgres-backed job queue: SKIP LOCKED workers, retries, cron, per-tenant fairness |
| `formula` | formula language: lexer, parser, type checker, evaluator, SQL compiler |
| `flow` | flow/automation engine: record-triggered, scheduled, screen flows, approval hooks |
| `script` | sandboxed scripting runtime for custom logic |
| `api` | shared API plumbing consumed by the server |
| `server` | the axum binary: REST/GraphQL/bulk/OData/CDC routers, HR/finance/admin/service APIs |

### Business apps and domains

| Crate | Purpose |
|---|---|
| `crm` (apps/crm) | leads, accounts, contacts, opportunities, activities, cases, consoles |
| `sales` (apps/sales) | sales app front-end crate |
| `commerce-b2b` | catalogue, price books, carts, checkout, orders, fulfilment |
| `cpq` | quoting, contracts, product catalogue structures |
| `ledger`, `ap`, `expenses` | accounting core: chart of accounts, journal, AR/AP, expenses |
| `inventory`, `warehouse-ewm`, `transport`, `trade-compliance` | supply chain: stock, EWM strategies, freight, export control |
| `purchasing`, `manufacturing`, `quality`, `maintenance`, `mdg` | procurement and production; quality (SAP QM style); plant maintenance |
| `hr`, `payroll-us`, `payroll-in`, `recruiting`, `performance-learning` | HCM: org/employees, per-country payroll, hiring, goals and reviews |
| `marketing`, `omnichannel`, `knowledge` | campaigns, journeys, service routing/chat, knowledge base |
| `portal` | customer/partner self-service portal |
| `projects`, `field-service`, `treasury`, `industries` | project system, work orders, cash management, industry clouds |
| `grc-sod` | governance: segregation-of-duties policies |
| `mobile-web` (apps) | mobile-first PWA over the same API |

### Analytics and AI

| Crate | Purpose |
|---|---|
| `reports` | tabular, summary and matrix reports |
| `dashboards` | dashboard definitions and widgets |
| `analytics-store` | aggregate store: service/sales analytics, classification, recommendations |
| `ai` | ML scoring: lead scoring, opportunity insights, deal inspection |

## Data ownership and multi-tenancy

Every tenant-owned table carries `tenant_id` and a Postgres RLS policy. The application role
is not the table owner, so RLS cannot be bypassed. The platform's own exit test for M0 is that
two tenants on one install can never see each other's rows — proved by tests in `crates/db`.

## Where things are documented

- Feature-to-crate coverage with per-row tests: [`COVERAGE.md`](COVERAGE.md)
- Per-engine and per-app specs: [`specs/`](specs/)
- Product direction and principles: [`DESIGN.md`](DESIGN.md)
- First run, tests, deployment: [`getting-started.md`](getting-started.md)
