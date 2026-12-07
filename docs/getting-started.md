# Getting started

Sankasi Platform runs in two modes:

- **Laptop mode** — one machine runs the server and Postgres; staff connect over the LAN.
- **Server mode** — Docker images via `docker-compose.yml` (server + web + Postgres 16 + MinIO + daily backups).

This guide covers development setup, tests and a first server deployment.

## Prerequisites

- Rust (stable) — `rustup` recommended
- Node.js 20+ (for the web UI)
- Docker (for Postgres; in server mode for everything)

## 1. Clone and start Postgres

```bash
git clone <repository-url> sankasi-platform
cd sankasi-platform
docker compose -f docker-compose.dev.yml up -d
```

The dev compose file starts just PostgreSQL 16 on the local port the app expects.

## 2. Build and migrate

```bash
cargo build --workspace
cargo run -p sankasi-db -- migrate
```

## 3. Run the API server

```bash
cargo run -p sankasi-server
```

The server exposes the REST API under `/api` (health, auth, HR, finance, admin, dashboards,
service and more — see `crates/server/src`).

## 4. Run the web UI

```bash
cd web
npm install
npm run dev
```

Open the printed local URL, sign in with a user created through the auth API, and use the
sidebar (CRM, Finance, HR, …) to explore.

## 5. Run the tests

```bash
cargo test --workspace        # Rust unit + DB tests (needs Postgres running)
cd web && npm test            # vitest component tests
```

Some crates' tests need the dev Postgres up (`docker compose -f docker-compose.dev.yml up -d`).
Per-crate runs are usually quicker while iterating, e.g.:

```bash
cargo test -p sankasi-crm
cargo test -p sankasi-formula
```

## 6. Quality gates

```bash
cargo fmt --all --check
cargo clippy --workspace -- -D warnings
bash scripts/check-coverage.sh       # coverage honesty: done rows must name passing tests
bash scripts/coverage-report.sh      # print the coverage summary
```

## 7. Server deployment (Docker)

```bash
cp docker-compose.yml .env.example 2>/dev/null || true   # see compose env vars
export SANKASI_DB_PASSWORD=change_me
docker compose up -d
```

This starts:

- `postgres` — PostgreSQL 16 with a healthcheck and persistent volume
- `minio` — object storage for files
- the platform server and the web frontend
- `pg_backup` — daily dumps to `./backups/` at 02:00 UTC

Restore a backup with `pg_restore`. For Debian-based single-box installs, a `sankasi-platform`
package and laptop mode (systemd service on the LAN, mDNS discovery, local-CA TLS) are on the
roadmap — see [`DESIGN.md`](DESIGN.md).

## Where to go next

- [`../architecture.md`](architecture.md) — how the layers and crates fit together
- [`../COVERAGE.md`](COVERAGE.md) — what is implemented, row by row, with the tests that prove it
- [`../CONTRIBUTING.md`](../CONTRIBUTING.md) — how to contribute (DCO sign-off required)
