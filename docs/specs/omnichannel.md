# Omnichannel Spec (BL4619)

**Status:** draft · **Milestone:** M3 · **Engine:** ERP
**Covers:** Service Cloud omnichannel — unified work queue (cases, chats, emails, calls) with capacity-based routing to agents, presence states, a web live-chat widget for portals and websites (websocket, transcripts saved to cases), and a supervisor view.

---

## 1. Scope and non-goals

This spec defines the **Omnichannel Contact Centre** subsystem that unifies customer interactions across channels (cases, live chat, email, voice calls) into a single agent work queue with capacity-based routing, agent presence management, a websocket-driven live-chat widget for external websites, and a supervisor dashboard for monitoring queue health and agent performance.

**In scope:** channel abstraction (case, chat, email, call), unified work item queue, agent capacity profiles and presence states, routing engine with round-robin and least-loaded strategies, live-chat websocket protocol with transcript persistence, supervisor queue and agent status views.

**Out of scope:** IVR integration, CTI telephony adapters, social media channel ingestion, AI-powered chatbot handoff, knowledge base article suggestion during chat, SLA breach escalation workflows. These reference omnichannel tables but have their own specs.

---

## 2. Data Model

All tables carry `tenant_id UUID NOT NULL` and are protected by RLS policies that read `current_setting('app.tenant_id')`.

### 2.1 Channel

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `name` | text | e.g. "Web Chat", "Support Email" |
| `channel_type` | enum | `case`, `chat`, `email`, `call` |
| `is_active` | bool | Inactive channels stop receiving new items |
| `config` | jsonb | Channel-specific settings (e.g. email address, chat widget token) |
| `created_at` | timestamptz | |

### 2.2 Agent Profile

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `user_id` | uuid | FK → user |
| `max_capacity` | integer | Max concurrent work items |
| `current_load` | integer | Currently assigned items; updated on accept/complete |
| `presence_state` | enum | `online`, `busy`, `away`, `offline` |
| `last_heartbeat_at` | timestamptz | Last presence ping |
| `skills` | jsonb | Array of skill tags for routing |
| `created_at` | timestamptz | |

### 2.3 Work Item

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `channel_id` | uuid | FK → channel |
| `external_ref` | text? | External ticket/chat/email ID |
| `subject` | text | |
| `priority` | enum | `low`, `medium`, `high`, `urgent` |
| `status` | enum | `queued`, `routed`, `accepted`, `in_progress`, `completed`, `cancelled` |
| `assigned_agent_id` | uuid? | FK → agent_profile |
| `routed_at` | timestamptz? | When routing assigned an agent |
| `accepted_at` | timestamptz? | When agent accepted |
| `completed_at` | timestamptz? | |
| `customer_name` | text? | |
| `customer_email` | text? | |
| `metadata` | jsonb | Channel-specific payload |
| `created_at` | timestamptz | |

### 2.4 Chat Session

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `work_item_id` | uuid | FK → work_item |
| `visitor_token` | text | Anonymous or authenticated visitor identifier |
| `status` | enum | `waiting`, `active`, `transferring`, `ended` |
| `agent_id` | uuid? | FK → agent_profile |
| `started_at` | timestamptz | |
| `ended_at` | timestamptz? | |
| `transcript_saved` | bool | True after transcript persisted to case |

### 2.5 Chat Message

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `session_id` | uuid | FK → chat_session ON DELETE CASCADE |
| `sender_type` | enum | `visitor`, `agent`, `system` |
| `sender_name` | text | Display name |
| `body` | text | Message content |
| `sent_at` | timestamptz | |

### 2.6 Routing Rule

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `channel_id` | uuid | FK → channel |
| `strategy` | enum | `round_robin`, `least_loaded`, `skill_match` |
| `priority` | integer | Lower = evaluated first |
| `config` | jsonb | Strategy parameters |
| `is_active` | bool | |

---

## 3. Row-Level Security

All tables include `tenant_id` and enforce RLS via `sankasi-core` policies. Every query filters by the authenticated user's tenant. Cross-tenant access is impossible at the database level.

```sql
ALTER TABLE oc_channels ENABLE ROW LEVEL SECURITY;
CREATE POLICY oc_channels_tenant ON oc_channels
 USING (tenant_id = current_setting('app.tenant_id')::uuid);
-- Same pattern for all omnichannel tables.
```

---

## 4. Business Logic

### 4.1 Capacity-Based Routing

When a new work item enters the queue:
1. Evaluate active routing rules for the item's channel in priority order.
2. For `least_loaded`: select the online agent with the lowest `current_load / max_capacity` ratio who has remaining capacity.
3. For `round_robin`: select the next online agent in rotation order.
4. For `skill_match`: filter agents whose `skills` array intersects the item's required skills, then apply least-loaded within that set.
5. If no agent is available, the item remains `queued` until an agent comes online or completes another item.

### 4.2 Agent Presence

Agents send periodic heartbeats (every 30 seconds) to maintain their `presence_state`. If no heartbeat arrives within 90 seconds, the system sets the agent to `offline` and requeues any `routed` (but not yet `accepted`) items.

Valid presence transitions:
- `offline` → `online` (explicit login)
- `online` ↔ `busy` ↔ `away` (manual toggle)
- Any state → `offline` (timeout or explicit logout)

### 4.3 Live Chat Protocol

The web widget connects via WebSocket to `/ws/chat?token=<visitor_token>&tenant=<tenant_id>`:
1. Client sends `{type: "join", session_id?: "<existing>"}` to start or resume.
2. Server creates or resumes a `ChatSession`, assigns an agent via routing.
3. Messages flow as `{type: "message", sender: "visitor"|"agent", body: "..."}`.
4. Agent accepts via `POST /api/v1/omnichannel/work-items/:id/accept`.
5. On disconnect or explicit end, server marks session `ended` and saves transcript.

### 4.4 Transcript Persistence

When a chat session ends, all messages are aggregated into a case-style work item with the full transcript as metadata. The `transcript_saved` flag prevents duplicate saves.

### 4.5 Supervisor View

Supervisors see:
- Queue depth per channel (count of `queued` + `routed` items).
- Agent status grid (name, presence, current load, max capacity).
- Average wait time and handle time metrics.
- Real-time chat session list with ability to monitor (read-only) or barge-in (future).

---

## 5. Integration Points

| System | Direction | Purpose |
|--------|-----------|---------|
| `sankasi-cases` | bidirectional | Work items linked to cases; transcripts create cases |
| `sankasi-auth` | inbound | Agent user identity and permissions |
| Web widget | bidirectional | WebSocket chat protocol |
| Email gateway | inbound | Inbound emails create work items |
| Telephony adapter | inbound | Inbound calls create work items |

---

## 6. API Surface

### 6.1 Channels

- `POST /api/v1/omnichannel/channels` — create channel
- `GET /api/v1/omnichannel/channels` — list
- `PUT /api/v1/omnichannel/channels/:id` — update
- `DELETE /api/v1/omnichannel/channels/:id` — deactivate

### 6.2 Agent Profiles

- `POST /api/v1/omnichannel/agents` — create profile
- `GET /api/v1/omnichannel/agents` — list with presence
- `PUT /api/v1/omnichannel/agents/:id/presence` — update presence state
- `POST /api/v1/omnichannel/agents/:id/heartbeat` — presence keepalive

### 6.3 Work Items

- `POST /api/v1/omnichannel/work-items` — create (enqueue)
- `GET /api/v1/omnichannel/work-items` — list (filterable by status, channel, agent)
- `POST /api/v1/omnichannel/work-items/:id/accept` — agent accepts
- `POST /api/v1/omnichannel/work-items/:id/complete` — agent completes
- `POST /api/v1/omnichannel/work-items/:id/route` — trigger routing (supervisor/admin)

### 6.4 Chat

- `WS /ws/chat?token=&tenant=` — websocket chat connection
- `GET /api/v1/omnichannel/chat-sessions/:id/transcript` — retrieve saved transcript

### 6.5 Supervisor

- `GET /api/v1/omnichannel/supervisor/queue-stats` — queue depth per channel
- `GET /api/v1/omnichannel/supervisor/agent-status` — all agents with load/presence

---

## 7. Test Plan

### 7.1 Unit Tests (no database)

- Routing strategy selects correct agent for least-loaded and round-robin.
- Presence state transitions enforce valid state machine.
- Capacity check rejects assignment when agent is at max.
- Chat message serialisation produces valid JSON under 4 KB.

### 7.2 Integration Tests (require DATABASE_URL)

- Channel CRUD with tenant isolation.
- Agent profile creation and presence updates.
- Work item lifecycle: enqueue → route → accept → complete.
- Least-loaded routing assigns to agent with lowest utilisation.
- Chat session creation and message persistence.
- Transcript save marks session as saved and prevents duplicates.
- Supervisor queue stats reflect current state.
- Tenant isolation across all omnichannel entities.

---

## 8. Coverage

| Row | Description | Test |
|-----|-------------|------|
| OC-COV-01 | Channel CRUD with tenant isolation | test_channel_crud_and_isolation |
| OC-COV-02 | Agent profile and presence management | test_agent_presence_lifecycle |
| OC-COV-03 | Work item enqueue and routing | test_work_item_routing |
| OC-COV-04 | Least-loaded routing strategy | test_least_loaded_routing |
| OC-COV-05 | Work item accept and complete | test_work_item_accept_complete |
| OC-COV-06 | Chat session creation and messages | test_chat_session_messages |
| OC-COV-07 | Transcript persistence | test_transcript_save |
| OC-COV-08 | Supervisor queue stats | test_supervisor_queue_stats |
| OC-COV-09 | Capacity enforcement | test_capacity_enforcement |
| OC-COV-10 | Tenant isolation across omnichannel | test_omnichannel_tenant_isolation |
## BL4683 Coverage (Chat row 27)

- `PreChatForm` / `PreChatField`: pre-chat form definitions with per-field validation (`validate`, `validate_answers` — required fields, select options).
- `route_chat_to_agent(session, agents)`: pure capacity-based chat routing over `ChatAgentCandidate` — Online presence + spare capacity only, lowest load ratio, deterministic tie-break by agent id.
- `next_chat_status(current, event)`: chat lifecycle state machine (Waiting→Active/Abandoned, Active→Ended).
- Tests: `bl4683_chat_routes_to_least_loaded_online_agent`, `bl4683_chat_skips_full_or_unavailable_agents`, `bl4683_chat_tie_broken_by_agent_id_and_ratio_used_over_absolute_load`, `bl4683_chat_status_transitions`, `bl4683_chat_prechat_form_validates`, `bl4683_chat_prechat_answer_validation`.
