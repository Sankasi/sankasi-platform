# Flow Engine & Automation Spec (BL4542)

**Status:** draft · **Milestone:** M1 · **Engine:** Core  
**Covers:** Record-triggered, scheduled and screen flows; approval processes; assignment and escalation rules; webhooks; sandboxed WASM scripting runtime (Apex replacement).

---

## 1. Data Model

All tables are tenant-scoped (`tenant_id`) with RLS policies enforced via `sankasi-db::tenancy::apply_tenant_isolation`.

### 1.1 Flow Definitions

```sql
CREATE TABLE IF NOT EXISTS platform_flow (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    description     TEXT,
    trigger_kind    VARCHAR(30) NOT NULL,   -- 'record_created','record_updated','record_deleted','scheduled','screen'
    trigger_object  VARCHAR(120),           -- object API name (null for screen flows)
    schedule_cron   VARCHAR(80),            -- cron expression for scheduled triggers
    definition      JSONB NOT NULL,         -- full FlowDefinition JSON (steps, branches, approval gates)
    is_active       BOOLEAN NOT NULL DEFAULT true,
    version         INTEGER NOT NULL DEFAULT 1,
    created_by      UUID NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_platform_flow_tenant_active
    ON platform_flow (tenant_id, is_active) WHERE is_active = true;
CREATE INDEX IF NOT EXISTS idx_platform_flow_trigger
    ON platform_flow (trigger_kind, trigger_object) WHERE is_active = true;
```

### 1.2 Flow Runs

```sql
CREATE TABLE IF NOT EXISTS platform_flow_run (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    flow_id         UUID NOT NULL REFERENCES platform_flow(id),
    status          VARCHAR(20) NOT NULL DEFAULT 'pending',  -- pending, running, completed, failed, cancelled, waiting_approval
    trigger_record  VARCHAR(200),                            -- 'Object:Id' that triggered the run
    context         JSONB NOT NULL DEFAULT '{}',             -- snapshot of triggering record + variables
    started_at      TIMESTAMPTZ,
    completed_at    TIMESTAMPTZ,
    error           TEXT,
    step_results    JSONB NOT NULL DEFAULT '[]',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_platform_flow_run_flow_status
    ON platform_flow_run (flow_id, status);
CREATE INDEX IF NOT EXISTS idx_platform_flow_run_tenant_created
    ON platform_flow_run (tenant_id, created_at DESC);
```

### 1.3 Approval Requests

```sql
CREATE TABLE IF NOT EXISTS platform_approval_request (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    flow_run_id     UUID NOT NULL REFERENCES platform_flow_run(id),
    flow_id         UUID NOT NULL REFERENCES platform_flow(id),
    record_object   VARCHAR(120) NOT NULL,
    record_id       VARCHAR(200) NOT NULL,
    state           VARCHAR(20) NOT NULL DEFAULT 'pending',  -- pending, approved, rejected, escalated, timed_out
    approvers       JSONB NOT NULL DEFAULT '[]',             -- [{user_id, role, decided_at, decision, comment}]
    escalation_rule VARCHAR(200),                            -- escalation rule ID if escalated
    timeout_at      TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_platform_approval_state
    ON platform_approval_request (state) WHERE state = 'pending';
```

### 1.4 Assignment & Escalation Rules

```sql
CREATE TABLE IF NOT EXISTS platform_assignment_rule (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    object          VARCHAR(120) NOT NULL,
    conditions      JSONB NOT NULL DEFAULT '[]',  -- array of {field, operator, value}
    assign_to       JSONB NOT NULL,               -- {type: 'user'|'role'|'queue'|'formula', value: ...}
    priority        INTEGER NOT NULL DEFAULT 0,
    is_active       BOOLEAN NOT NULL DEFAULT true,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS platform_escalation_rule (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    object          VARCHAR(120) NOT NULL,
    trigger_field   VARCHAR(120) NOT NULL,        -- e.g. 'priority', 'age_hours'
    trigger_value   JSONB NOT NULL,               -- threshold value
    action          JSONB NOT NULL,               -- {type: 'reassign'|'notify'|'escalate_to', target: ...}
    cooldown_secs   INTEGER NOT NULL DEFAULT 3600,
    is_active       BOOLEAN NOT NULL DEFAULT true,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

### 1.5 Webhooks

```sql
CREATE TABLE IF NOT EXISTS platform_webhook (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    url             TEXT NOT NULL,
    events          JSONB NOT NULL DEFAULT '[]',  -- ['record.created','record.updated','flow.completed',...]
    secret          BYTEA,                         -- HMAC-SHA256 signing key
    headers         JSONB NOT NULL DEFAULT '{}',   -- custom headers
    is_active       BOOLEAN NOT NULL DEFAULT true,
    retry_policy    JSONB NOT NULL DEFAULT '{"max_attempts":3,"backoff_secs":[5,30,300]}',
    last_delivery   TIMESTAMPTZ,
    last_status     SMALLINT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS platform_webhook_delivery (
    id              UUID PRIMARY KEY,
    webhook_id      UUID NOT NULL REFERENCES platform_webhook(id),
    tenant_id       UUID NOT NULL,
    event           VARCHAR(100) NOT NULL,
    payload         JSONB NOT NULL,
    http_status     SMALLINT,
    response_body   TEXT,
    attempt         INTEGER NOT NULL DEFAULT 1,
    delivered_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_platform_webhook_delivery_webhook
    ON platform_webhook_delivery (webhook_id, delivered_at DESC);
```

### 1.6 Script Runtime (WASM Sandbox)

```sql
CREATE TABLE IF NOT EXISTS platform_script (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    name            VARCHAR(200) NOT NULL,
    language        VARCHAR(20) NOT NULL DEFAULT 'wasm',  -- 'wasm' (future: 'js')
    wasm_module     BYTEA NOT NULL,                       -- compiled WASM binary
    entry_point     VARCHAR(200) NOT NULL DEFAULT 'main',
    cpu_limit_ms    INTEGER NOT NULL DEFAULT 5000,        -- max CPU time per invocation
    memory_limit_mb INTEGER NOT NULL DEFAULT 64,          -- max heap in MB
    api_bindings    JSONB NOT NULL DEFAULT '[]',          -- allowed host API names
    is_active       BOOLEAN NOT NULL DEFAULT true,
    created_by      UUID NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS platform_script_invocation (
    id              UUID PRIMARY KEY,
    tenant_id       UUID NOT NULL,
    script_id       UUID NOT NULL REFERENCES platform_script(id),
    flow_run_id     UUID REFERENCES platform_flow_run(id),
    input           JSONB NOT NULL DEFAULT '{}',
    output          JSONB,
    cpu_used_ms     INTEGER,
    memory_peak_mb  INTEGER,
    status          VARCHAR(20) NOT NULL,  -- ok, cpu_exceeded, memory_exceeded, trap, timeout
    error           TEXT,
    invoked_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

---

## 2. API Surface

All endpoints require authentication and enforce tenant RLS. Base path: `/api/v1/`.

### 2.1 Flow Definitions

| Method | Path | Description |
|--------|------|-------------|
| GET | `/flows` | List active flows for tenant (paginated) |
| POST | `/flows` | Create a new flow definition |
| GET | `/flows/:id` | Get flow definition by ID |
| PUT | `/flows/:id` | Update flow definition (bumps version) |
| DELETE | `/flows/:id` | Deactivate flow (soft delete) |
| POST | `/flows/:id/test` | Dry-run a flow against sample context |

### 2.2 Flow Runs

| Method | Path | Description |
|--------|------|-------------|
| GET | `/flow-runs` | List runs (filterable by flow_id, status) |
| GET | `/flow-runs/:id` | Get run details including step results |
| POST | `/flow-runs/:id/cancel` | Cancel a pending or running flow |
| POST | `/flow-runs/:id/retry` | Retry a failed run from the failed step |

### 2.3 Approvals

| Method | Path | Description |
|--------|------|-------------|
| GET | `/approvals` | List pending approvals for current user |
| GET | `/approvals/:id` | Get approval request details |
| POST | `/approvals/:id/decide` | Submit approve/reject decision with comment |
| POST | `/approvals/:id/escalate` | Manually escalate to next approver |

### 2.4 Assignment & Escalation Rules

| Method | Path | Description |
|--------|------|-------------|
| GET | `/assignment-rules` | List rules for an object |
| POST | `/assignment-rules` | Create assignment rule |
| PUT | `/assignment-rules/:id` | Update rule |
| DELETE | `/assignment-rules/:id` | Delete rule |
| GET | `/escalation-rules` | List escalation rules |
| POST | `/escalation-rules` | Create escalation rule |
| PUT | `/escalation-rules/:id` | Update rule |

### 2.5 Webhooks

| Method | Path | Description |
|--------|------|-------------|
| GET | `/webhooks` | List webhooks |
| POST | `/webhooks` | Register webhook |
| PUT | `/webhooks/:id` | Update webhook |
| DELETE | `/webhooks/:id` | Remove webhook |
| GET | `/webhooks/:id/deliveries` | Delivery history |
| POST | `/webhooks/:id/test` | Send test payload |

### 2.6 Scripts

| Method | Path | Description |
|--------|------|-------------|
| GET | `/scripts` | List scripts |
| POST | `/scripts` | Upload WASM module (validates size, entry point) |
| GET | `/scripts/:id` | Get script metadata |
| PUT | `/scripts/:id` | Update script (new WASM binary) |
| DELETE | `/scripts/:id` | Deactivate script |
| POST | `/scripts/:id/invoke` | Invoke script with input payload |
| GET | `/script-invocations` | Invocation history |

---

## 3. Test Plan

### 3.1 Flow Definition Tests

| ID | Name | Description |
|----|------|-------------|
| FT-01 | flow_definition_json_roundtrip | Serialize and deserialize a FlowDefinition with all step kinds |
| FT-02 | flow_validation_rejects_empty_steps | Creating a flow with no steps returns a validation error |
| FT-03 | flow_version_increments_on_update | Updating a flow bumps the version field |
| FT-04 | flow_deactivation_prevents_triggering | Deactivated flows do not fire on record events |

### 3.2 Interpreter Tests

| ID | Name | Description |
|----|------|-------------|
| IT-01 | interpreter_assignment_modifies_context | Assignment step updates record data in context |
| IT-02 | interpreter_decision_true_branch | Decision step executes if_true when condition is met |
| IT-03 | interpreter_decision_false_branch | Decision step executes if_false when condition is not met |
| IT-04 | interpreter_create_calls_record_store | Create step delegates to RecordStore.create |
| IT-05 | interpreter_update_calls_record_store | Update step delegates to RecordStore.update |
| IT-06 | interpreter_delete_calls_record_store | Delete step delegates to RecordStore.delete |
| IT-07 | interpreter_loop_iterates_collection | Loop step processes each item in the collection |
| IT-08 | interpreter_wait_delays_execution | Wait step pauses for the configured duration |
| IT-09 | interpreter_nested_decisions | Nested decision branches resolve correctly |
| IT-10 | interpreter_error_stops_execution | A failing step marks the run as failed and stops |

### 3.3 Approval Tests

| ID | Name | Description |
|----|------|-------------|
| AT-01 | approval_pending_initially | New approval request starts in Pending state |
| AT-02 | approval_single_approve | Single approver approval transitions to Approved |
| AT-03 | approval_multi_step_sequential | Multi-step approval requires all approvers |
| AT-04 | approval_rejection_immediate | Any rejection immediately sets Rejected state |
| AT-05 | approval_timeout_transitions | Expired approval transitions to TimedOut |
| AT-06 | approval_escalation_advances | Escalation moves to next approver in chain |
| AT-07 | approval_serialization_roundtrip | ApprovalRequest serializes to/from JSON for job persistence |

### 3.4 Assignment & Escalation Tests

| ID | Name | Description |
|----|------|-------------|
| AE-01 | assignment_rule_matches_conditions | Rule with matching conditions assigns record |
| AE-02 | assignment_rule_priority_ordering | Higher-priority rules are evaluated first |
| AE-03 | assignment_formula_target | Formula-based assignment resolves dynamically |
| AE-04 | escalation_triggers_on_threshold | Escalation fires when trigger field exceeds value |
| AE-05 | escalation_cooldown_prevents_repeat | Escalation respects cooldown period |

### 3.5 Webhook Tests

| ID | Name | Description |
|----|------|-------------|
| WT-01 | webhook_fires_on_matching_event | Webhook delivers payload when subscribed event occurs |
| WT-02 | webhook_hmac_signature_valid | Delivery includes valid HMAC-SHA256 signature header |
| WT-03 | webhook_retry_on_failure | Failed delivery retries per retry_policy |
| WT-04 | webhook_max_attempts_stops_retry | Delivery stops after max_attempts exhausted |
| WT-05 | webhook_inactive_not_delivered | Inactive webhooks do not receive deliveries |

### 3.6 Script Runtime Tests

| ID | Name | Description |
|----|------|-------------|
| ST-01 | script_invocation_returns_output | Valid WASM module executes and returns output |
| ST-02 | script_cpu_limit_enforced | Module exceeding CPU limit is terminated with cpu_exceeded |
| ST-03 | script_memory_limit_enforced | Module exceeding memory limit is terminated with memory_exceeded |
| ST-04 | script_trap_caught | WASM trap returns trap status with error message |
| ST-05 | script_api_binding_whitelist | Only whitelisted host APIs are accessible |
| ST-06 | script_unauthorized_api_denied | Non-whitelisted API call returns permission error |
| ST-07 | script_timeout_enforced | Module running longer than wall-clock timeout is killed |
| ST-08 | script_cross_tenant_isolation | Script cannot access another tenant's data via host API |
| ST-09 | script_deterministic_output | Same input produces same output across invocations |
| ST-10 | script_invocation_records_metrics | CPU and memory usage are recorded in invocation log |

### 3.7 Integration Tests

| ID | Name | Description |
|----|------|-------------|
| XT-01 | record_trigger_fires_flow_end_to_end | Creating a record triggers the matching flow and completes |
| XT-02 | scheduled_flow_runs_on_cron | Scheduled flow executes at the configured cron time |
| XT-03 | flow_with_approval_gates_execution | Flow pauses at approval step and resumes on approval |
| XT-04 | flow_with_script_step | Flow invokes a WASM script and uses its output |
| XT-05 | flow_webhook_notification | Completed flow triggers webhook delivery |
| XT-06 | two_tenants_flows_isolated | Tenant A's flows never trigger on Tenant B's records |

---

## 4. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature | Status |
|-----|---------|--------|
| 42 | Journey builder (multi-step automation) | covered |
| 27 | Flow engine (record-triggered, scheduled, screen flows) | covered |
| 28 | Approval processes | covered |
| 28 | Workflow and webhooks | covered |
| 28 | Sandboxed scripting runtime (WASM) in place of Apex | covered |

Related specs:
- `formula-engine.md` — expression language used in flow conditions and assignments
- `bl4540-security-model.md` — profiles and permission sets governing flow/script access
- `accounting-core.md` — journal posting flows as a consumer of the flow engine

---

## 5. Governor Model (WASM Script Runtime)

The WASM sandbox enforces resource limits to prevent runaway or malicious scripts, analogous to Salesforce Apex governors.

### 5.1 Resource Limits

| Resource | Default Limit | Configurable | Enforcement |
|----------|--------------|--------------|-------------|
| CPU time | 5,000 ms | Per-script | wasmtime fuel metering; trap on exhaustion |
| Heap memory | 64 MB | Per-script | wasmtime memory limiter; trap on allocation failure |
| Wall-clock time | 10,000 ms | Global config | tokio timeout wrapping the invocation future |
| Host API calls | 1,000 per invocation | Global config | counter in host function wrappers |
| WASM binary size | 10 MB | Global config | validated at upload time |
| Stack depth | 1 MB | Global config | wasmtime stack size configuration |

### 5.2 Host API Bindings

Scripts access platform services through a whitelisted set of host functions imported into the WASM module. Each binding checks tenant isolation and permission before executing.

| Binding | Description | Permission Required |
|---------|-------------|-------------------|
| `query(object, filter)` | Read records from the object store | Object read permission |
| `create(object, fields)` | Create a new record | Object create permission |
| `update(object, id, fields)` | Update an existing record | Object update permission |
| `delete(object, id)` | Delete a record | Object delete permission |
| `get_user()` | Get current user context | Always allowed |
| `log(message)` | Write to the invocation log | Always allowed |
| `http_request(url, method, body)` | Outbound HTTP (allow-listed domains only) | External integration permission |
| `send_email(to, subject, body)` | Send email via platform mailer | Email send permission |

### 5.3 Security Properties

- **No filesystem access.** The WASM module has no WASI filesystem capability.
- **No network access.** Networking is mediated exclusively through the `http_request` binding with domain allow-listing.
- **Tenant isolation.** Every host API call receives the tenant_id from the invocation context; cross-tenant queries return empty results.
- **Deterministic execution.** Random number generation and system time are provided through host bindings that can be mocked in tests.
- **No reflection.** The module cannot inspect or modify its own code or the host runtime.

---

## 6. Flow Step Types Reference

| Step Type | Fields | Description |
|-----------|--------|-------------|
| `assignment` | `target`, `value` | Set a field or variable |
| `decision` | `condition`, `if_true[]`, `if_false[]` | Branch on boolean expression |
| `create` | `object`, `fields` | Create a record |
| `update` | `object`, `record_id`, `fields` | Update a record |
| `delete` | `object`, `record_id` | Delete a record |
| `loop` | `collection`, `variable`, `body[]` | Iterate over a list |
| `wait` | `duration_secs` | Pause execution |
| `approval` | `approvers[]`, `timeout_secs`, `escalation_rule` | Gate on human approval |
| `script` | `script_id`, `input`, `output_variable` | Invoke a WASM script |
| `webhook` | `webhook_id`, `payload` | Trigger a webhook delivery |
| `notification` | `channel`, `recipients[]`, `template` | Send in-app/email/SMS notification |
| `subflow` | `flow_id`, `input` | Invoke another flow synchronously |

---

## 7. Trigger Types Reference

| Trigger Kind | Fires When | Configuration |
|-------------|-----------|---------------|
| `record_created` | A record of the specified object is inserted | `trigger_object` |
| `record_updated` | A record of the specified object is modified | `trigger_object`, optional field filter |
| `record_deleted` | A record of the specified object is removed | `trigger_object` |
| `scheduled` | Cron schedule elapses | `schedule_cron` (standard 5-field cron) |
| `screen` | User initiates from a UI button or action | None (manual invocation) |
| `platform_event` | A platform event is published | Event name pattern |
| `webhook_received` | An inbound webhook arrives | Endpoint path |