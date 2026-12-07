# Contributing to Sankasi Platform

Thank you for your interest in contributing! This project is licensed under Apache-2.0.

## Developer Certificate of Origin (DCO)

All contributions must be signed off using the [Developer Certificate of Origin](https://developercertificate.org/).
When committing, use `git commit -s` to add a `Signed-off-by` line:

```
Signed-off-by: Your Name <your.email@example.com>
```

This certifies that you have the right to submit the contribution under the project's license.

## Development Setup

1. Install Rust (stable), Node.js 20+, and Docker.
2. Start Postgres: `docker compose -f docker-compose.dev.yml up -d`
3. Run database migrations: `cargo run -p sankasi-db -- migrate`
4. Start the API server: `cargo run -p sankasi-server`
5. Start the web dev server: `cd web && npm install && npm run dev`

## Code Quality

Before pushing, ensure all checks pass:

```bash
cargo fmt --all --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

## Pull Requests

- Keep PRs focused on a single concern.
- Include tests for new functionality.
- Reference the backlog row (e.g., BL4528) in the PR description.
- Ensure CI passes before requesting review.