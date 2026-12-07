# BL4556: Sandboxed WASM Script Runtime (Apex Replacement) — Spec

## 1. Overview

The `sankasi-script` crate provides a sandboxed WebAssembly runtime for tenant custom logic, replacing Salesforce Apex. It uses [wasmtime](https://wasmtime.dev/) as the execution engine with hard limits on CPU time, wall-clock time, and memory, plus a host API for database access and allow-listed HTTP.

## Coverage

| Row | Feature Area | Section |
|-----|-------------|---------|
| 73  | Custom scripting / automation | §3, §4 |

## Data Model

The script runtime does not define its own database tables. It operates on tenant-scoped WASM modules stored by the hosting crate (`sankasi-flow` or `sankasi-formula`). Each module is identified by `(tenant_id, script_id)` and executed in an isolated Wasmtime instance with resource limits.

### Host Functions Exposed

| Function | Purpose |
|----------|--------|
| `host_log(level, msg)` | Write to tenant audit log |
| `host_get_param(key)` | Read invocation parameter |
| `host_set_result(key, val)` | Write output value |
| `host_db_query(sql, params)` | Execute read-only SQL within tenant RLS |

## API Surface

### Script Execution

- `execute_script(tenant_id, script_id, params) -> Result<Value>` — load and run a WASM module with the given parameters.
- `validate_module(wasm_bytes) -> Result<()>` — check that a module only imports allowed host functions and stays within size/memory limits.

### Module Management

- `register_script(tenant_id, name, wasm_bytes) -> Result<scriptId>` — store a new tenant script.
- `list_scripts(tenant_id) -> Vec<ScriptMeta>` — list scripts owned by the tenant.
- `delete_script(tenant_id, script_id) -> Result<()>` — remove a script.

## 3. Architecture

### 3.1 Execution Model

Each script is a WASM module with a `(func (export "main") (result i32))` entry point. The runtime:

1. Compiles the module (WASM binary or WAT text)
2. Creates a `Store` with fuel metering (CPU limit) and epoch interruption (wall-clock limit)
3. Registers host API imports (`env.host_query`, `env.host_dml`, `env.host_http_get`, `env.host_log`)
4. Instantiates and calls `main`
5. Returns exit code + execution statistics

### 3.2 Resource Limits

| Limit | Default | Mechanism |
|-------|---------|-----------|
| CPU time | 100 ms | wasmtime fuel metering |
| Wall-clock time | 5 s | Epoch-based interruption (background thread increments epoch) |
| Memory | 64 MiB | `StoreLimitsBuilder::memory_size()` + `static_memory_maximum_size` |

### 3.3 Host API

| Import | Signature | Description |
|--------|-----------|-------------|
| `host_query` | `(obj_ptr, obj_len, filter_ptr, filter_len, out_ptr) → i32` | Query records through security model (tenant-isolated) |
| `host_dml` | `(op, obj_ptr, obj_len, data_ptr, data_len) → i32` | Insert/update/delete through security model |
| `host_http_get` | `(url_ptr, url_len, out_ptr, out_cap) → i32` | HTTP GET to allow-listed hosts only; returns -1 for disallowed |
| `host_log` | `(msg_ptr, msg_len)` | Debug logging via tracing |

### 3.4 Tenant Isolation

The `HostContext` carries `tenant_id` and `user_id`. All host API calls are scoped to this tenant. Scripts cannot forge a different tenant identity — the host API reads the context from the Store, not from guest-supplied parameters.

## 4. Security Properties

- **Infinite loops** are stopped by fuel exhaustion (CpuTimeExceeded) or epoch deadline (WallTimeExceeded)
- **Memory bombs** are stopped by StoreLimits and static memory cap (MemoryExceeded)
- **Cross-tenant reads** are impossible — host API enforces tenant_id from HostContext
- **Network exfiltration** is blocked — only allow-listed HTTP hosts permitted
- **No filesystem access** — no host imports for file I/O
- **No process spawning** — no host imports for exec/fork

## 5. Error Types

| Variant | Cause |
|---------|-------|
| `Compile` | Invalid WASM/WAT |
| `Instantiate` | Missing imports, type mismatch |
| `Execute` | No `main` export, wrong signature, trap |
| `CpuTimeExceeded` | Fuel exhausted |
| `WallTimeExceeded` | Epoch deadline reached |
| `MemoryExceeded` | Store memory limit hit |
| `HostApi` | Host function registration failure |
| `CrossTenantAccessDenied` | Tenant isolation violation |
| `DisallowedHttpHost` | HTTP to non-allowlisted host |

## 6. Test Plan

| # | Test | Acceptance |
|---|------|------------|
| 1 | Simple module returns exit code 42 | `execute()` returns `(42, stats)` with `stats.success == true` |
| 2 | Infinite loop stopped by CPU limit | Returns `CpuTimeExceeded` or `WallTimeExceeded` |
| 3 | Memory bomb stopped by memory limit | Returns `MemoryExceeded` or trap |
| 4 | Cross-tenant read denied | `host_query` returns tenant-scoped results only |
| 5 | Disallowed HTTP host rejected | `host_http_get` returns -1 |
| 6 | Missing main export fails gracefully | Returns `ScriptError::Execute` |
| 7 | Execution stats populated | `wall_time_us > 0`, `success == true`, `error == None` |
| 8 | Default limits sensible | 100ms CPU, 5s wall, 64MiB memory, empty HTTP allowlist |
| 9 | Runtime reusable across executions | Same module executes 5 times with correct results |

## 7. Non-Goals

- Component model / WASI support (future)
- Persistent script storage (handled by server endpoint)
- Script versioning / deployment pipeline (future)
- Debugging / step-through execution (future)
- Multi-module linking (future)