# Sankasi Platform

Sankasi Platform is an open-source, multi-tenant CRM and ERP platform for small businesses,
written in Rust with PostgreSQL. It runs on a laptop (shared with staff over the LAN) or on
a server with Docker, and aims, honestly and incrementally, at the feature scope of
Salesforce (CRM) and SAP S/4HANA (ERP).

- **What it is:** a metadata-driven application platform — object engine, rules and formulas,
  flow automation, security model, analytics, integration APIs — with business apps built on top
  (CRM, accounting, inventory, purchasing, HR/payroll, portals).
- **What it is not yet:** a finished product. Coverage of the Salesforce/SAP feature map is
  measured row by row in [`docs/COVERAGE.md`](docs/COVERAGE.md); the honest current numbers come
  from `scripts/coverage-report.sh` (see below).
- **Design:** see [`docs/DESIGN.md`](docs/DESIGN.md) and [`docs/architecture.md`](docs/architecture.md).
- **Getting started:** see [`docs/getting-started.md`](docs/getting-started.md).
- **Contributing:** see [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Coverage status (honest numbers)

The project tracks every Salesforce and SAP product/feature area as one row in
[`docs/COVERAGE.md`](docs/COVERAGE.md). A row is `done` only when the code **and named passing
tests** exist; `scripts/check-coverage.sh` is a CI gate that downgrades any `done` row whose
tests are missing or failing.

Run the report locally:

```bash
bash scripts/coverage-report.sh      # summary: total / done / partial / planned, by vendor and engine
bash scripts/check-coverage.sh       # verify every done row names a passing test
```

The summary line printed by `coverage-report.sh` ("Total rows / Done / Partial / Planned")
is the single source of truth for "how complete is Sankasi" — quote it, do not round it up.

## Architecture at a glance

```text
┌────────────────────────────────────────────────────────────┐
│ Web UI (React + TypeScript, metadata-driven record pages)  │
├────────────────────────────────────────────────────────────┤
│ API server (axum): REST + GraphQL + bulk + OData + CDC     │
├────────────────────────────────────────────────────────────┤
│ Apps        CRM · Sales · Commerce · Finance · HR · Portal │
├────────────────────────────────────────────────────────────┤
│ Engines     object/metadata · formula · flow · reports ·   │
│             dashboards · script · analytics · jobs · AI    │
├────────────────────────────────────────────────────────────┤
│ Core        tenancy + Postgres RLS · auth/identity · audit │
│             (hash-chained) · country packs · files · db    │
├────────────────────────────────────────────────────────────┤
│ PostgreSQL 16 (tenant row-level security, SKIP LOCKED jobs)│
└────────────────────────────────────────────────────────────┘
```

See [`docs/architecture.md`](docs/architecture.md) for the crate map and how the layers fit.

## Build and test

Prerequisites: Rust stable, Node.js 20+, Docker (for Postgres).

```bash
docker compose -f docker-compose.dev.yml up -d   # Postgres for development
cargo run -p sankasi-db -- migrate               # schema migrations
cargo build --workspace
cargo test --workspace                           # unit + DB tests

# web UI
cd web && npm install && npm run dev
cd web && npm test && npm run build
```

Server deployment with Docker:

```bash
docker compose up -d   # server + web + Postgres 16 + MinIO + daily backups
```

## Licence

Apache-2.0. Contributions are signed off under the Developer Certificate of Origin —
see [`CONTRIBUTING.md`](CONTRIBUTING.md).
