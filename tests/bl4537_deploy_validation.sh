#!/bin/bash
# BL4537: validate deploy artifacts exist and are structurally correct.
# This test runs without Docker or a live database — it checks file presence,
# syntax and required content in the deploy configuration.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ERRORS=0

fail() {
    echo "FAIL: $1" >&2
    ERRORS=$((ERRORS + 1))
}

pass() {
    echo "PASS: $1"
}

# --- Server mode: Docker images ---

if [ -f "$REPO_ROOT/Dockerfile.server" ]; then
    pass "Dockerfile.server exists"
    if grep -q "sankasi-server" "$REPO_ROOT/Dockerfile.server"; then
        pass "Dockerfile.server builds sankasi-server binary"
    else
        fail "Dockerfile.server does not reference sankasi-server"
    fi
    if grep -q "HEALTHCHECK" "$REPO_ROOT/Dockerfile.server"; then
        pass "Dockerfile.server has HEALTHCHECK directive"
    else
        fail "Dockerfile.server missing HEALTHCHECK"
    fi
    if grep -q "EXPOSE 8080" "$REPO_ROOT/Dockerfile.server"; then
        pass "Dockerfile.server exposes port 8080"
    else
        fail "Dockerfile.server does not expose port 8080"
    fi
else
    fail "Dockerfile.server missing"
fi

if [ -f "$REPO_ROOT/Dockerfile.web" ]; then
    pass "Dockerfile.web exists"
    if grep -q "nginx" "$REPO_ROOT/Dockerfile.web"; then
        pass "Dockerfile.web uses nginx for static serving"
    else
        fail "Dockerfile.web does not use nginx"
    fi
    if grep -q "HEALTHCHECK" "$REPO_ROOT/Dockerfile.web"; then
        pass "Dockerfile.web has HEALTHCHECK directive"
    else
        fail "Dockerfile.web missing HEALTHCHECK"
    fi
else
    fail "Dockerfile.web missing"
fi

# --- Server mode: docker-compose.yml ---

if [ -f "$REPO_ROOT/docker-compose.yml" ]; then
    pass "docker-compose.yml exists"

    # Check required services
    for svc in postgres server web backup; do
        if grep -q "^  ${svc}:" "$REPO_ROOT/docker-compose.yml"; then
            pass "docker-compose.yml has '$svc' service"
        else
            fail "docker-compose.yml missing '$svc' service"
        fi
    done

    # Check object storage (MinIO)
    if grep -q "minio" "$REPO_ROOT/docker-compose.yml"; then
        pass "docker-compose.yml includes object storage (MinIO)"
    else
        fail "docker-compose.yml missing object storage service"
    fi

    # Check backup configuration
    if grep -q "pg_dump" "$REPO_ROOT/docker-compose.yml"; then
        pass "docker-compose.yml configures pg_dump backups"
    else
        fail "docker-compose.yml missing backup configuration"
    fi

    # Check healthchecks on postgres
    if grep -A10 "  postgres:" "$REPO_ROOT/docker-compose.yml" | grep -q "healthcheck"; then
        pass "docker-compose.yml has postgres healthcheck"
    else
        fail "docker-compose.yml missing postgres healthcheck"
    fi

    # Check volumes for persistence
    if grep -q "pgdata:" "$REPO_ROOT/docker-compose.yml"; then
        pass "docker-compose.yml has persistent pgdata volume"
    else
        fail "docker-compose.yml missing pgdata volume"
    fi
else
    fail "docker-compose.yml missing"
fi

# --- Laptop mode: Debian packaging ---

if [ -f "$REPO_ROOT/debian/control" ]; then
    pass "debian/control exists"
    if grep -q "sankasi-platform" "$REPO_ROOT/debian/control"; then
        pass "debian/control defines sankasi-platform package"
    else
        fail "debian/control missing sankasi-platform package"
    fi
    if grep -q "avahi-daemon" "$REPO_ROOT/debian/control"; then
        pass "debian/control depends on avahi-daemon (mDNS)"
    else
        fail "debian/control missing avahi-daemon dependency"
    fi
    if grep -q "openssl" "$REPO_ROOT/debian/control"; then
        pass "debian/control depends on openssl (TLS)"
    else
        fail "debian/control missing openssl dependency"
    fi
else
    fail "debian/control missing"
fi

if [ -f "$REPO_ROOT/debian/rules" ]; then
    pass "debian/rules exists"
    if grep -q "sankasi-server" "$REPO_ROOT/debian/rules"; then
        pass "debian/rules builds sankasi-server"
    else
        fail "debian/rules does not build sankasi-server"
    fi
else
    fail "debian/rules missing"
fi

# --- Laptop mode: systemd unit ---

if [ -f "$REPO_ROOT/debian/sankasi-platform.service" ]; then
    pass "sankasi-platform.service exists"
    if grep -q "Type=simple" "$REPO_ROOT/debian/sankasi-platform.service"; then
        pass "systemd unit uses Type=simple"
    else
        fail "systemd unit missing Type=simple"
    fi
    if grep -q "User=sankasi" "$REPO_ROOT/debian/sankasi-platform.service"; then
        pass "systemd unit runs as dedicated 'sankasi' user"
    else
        fail "systemd unit missing dedicated user"
    fi
    if grep -q "Restart=on-failure" "$REPO_ROOT/debian/sankasi-platform.service"; then
        pass "systemd unit restarts on failure"
    else
        fail "systemd unit missing restart policy"
    fi
    if grep -q "EnvironmentFile=" "$REPO_ROOT/debian/sankasi-platform.service"; then
        pass "systemd unit reads environment from /etc/default"
    else
        fail "systemd unit missing EnvironmentFile"
    fi
else
    fail "sankasi-platform.service missing"
fi

# --- Laptop mode: mDNS ---

if [ -f "$REPO_ROOT/debian/sankasi-platform.mdns.service" ]; then
    pass "sankasi-platform.mdns.service exists"
    if grep -q "avahi-daemon" "$REPO_ROOT/debian/sankasi-platform.mdns.service"; then
        pass "mDNS service requires avahi-daemon"
    else
        fail "mDNS service missing avahi-daemon dependency"
    fi
else
    fail "sankasi-platform.mdns.service missing"
fi

if [ -f "$REPO_ROOT/debian/sankasi-mdns-publish" ]; then
    pass "sankasi-mdns-publish script exists"
    if [ -x "$REPO_ROOT/debian/sankasi-mdns-publish" ]; then
        pass "sankasi-mdns-publish is executable"
    else
        fail "sankasi-mdns-publish is not executable"
    fi
    if grep -q "avahi-publish-service" "$REPO_ROOT/debian/sankasi-mdns-publish"; then
        pass "sankasi-mdns-publish uses avahi-publish-service"
    else
        fail "sankasi-mdns-publish missing avahi-publish-service call"
    fi
    if grep -q '_http._tcp' "$REPO_ROOT/debian/sankasi-mdns-publish"; then
        pass "sankasi-mdns-publish advertises _http._tcp service type"
    else
        fail "sankasi-mdns-publish missing _http._tcp service type"
    fi
else
    fail "sankasi-mdns-publish script missing"
fi

# --- Laptop mode: TLS from local CA ---

if [ -f "$REPO_ROOT/debian/sankasi-tls-setup" ]; then
    pass "sankasi-tls-setup script exists"
    if [ -x "$REPO_ROOT/debian/sankasi-tls-setup" ]; then
        pass "sankasi-tls-setup is executable"
    else
        fail "sankasi-tls-setup is not executable"
    fi
    if grep -q "openssl genrsa" "$REPO_ROOT/debian/sankasi-tls-setup"; then
        pass "sankasi-tls-setup generates RSA keys"
    else
        fail "sankasi-tls-setup missing key generation"
    fi
    if grep -q "update-ca-certificates" "$REPO_ROOT/debian/sankasi-tls-setup"; then
        pass "sankasi-tls-setup installs CA system-wide"
    else
        fail "sankasi-tls-setup missing update-ca-certificates"
    fi
    if grep -q "subjectAltName" "$REPO_ROOT/debian/sankasi-tls-setup"; then
        pass "sankasi-tls-setup sets SAN on server cert"
    else
        fail "sankasi-tls-setup missing subjectAltName"
    fi
    if grep -q '\.local' "$REPO_ROOT/debian/sankasi-tls-setup"; then
        pass "sankasi-tls-setup uses .local domain"
    else
        fail "sankasi-tls-setup missing .local domain"
    fi
else
    fail "sankasi-tls-setup script missing"
fi

# --- Server binary health endpoint ---

if grep -q '"/health"' "$REPO_ROOT/crates/server/src/main.rs"; then
    pass "Server binary has /health endpoint"
else
    fail "Server binary missing /health endpoint"
fi

# --- Summary ---

echo ""
if [ "$ERRORS" -eq 0 ]; then
    echo "BL4537 deploy validation: ALL CHECKS PASSED"
    exit 0
else
    echo "BL4537 deploy validation: $ERRORS CHECK(S) FAILED" >&2
    exit 1
fi