# sietch_gui: what the GUI asks of the daemon

The GUI runs today against `client::MockClient`. Everything it reads or writes goes through the
`Client` trait (`src/client.rs`), so this document is that trait made explicit: the endpoints, the
JSON each one carries, and what the daemon would have to change. The types it names are the
daemon's own (`sietch_common`, `sietch_approvals`, `sietch_guardrails`, `sietch_observability`)
wherever the daemon has one; where the daemon builds the body with a private struct or `json!`,
`sietch_gui::client` holds a public, readable copy of the same shape.

Each item is marked:

- **existing**: the daemon serves it today, in this shape.
- **proposed**: the GUI needs it and the daemon does not have it. Nothing in the daemon was
  changed to make the mock work.

This is a draft that follows the code: when a type in `crates/sietch_gui/src/client/` changes,
change the matching section. The JSON examples are the ones the unit tests in that module
serialize and read back.

## 1. Conventions

| | |
|---|---|
| **Auth** (existing) | `Authorization: Bearer <token>` on everything but the public paths. `401` when refused. |
| **Errors** (existing) | `{"error": "<text>"}` with the HTTP code below. |
| **Ids** | UUID strings: `SessionId`, `ApprovalId`, `QueryId`. A tool call's `id` is the model's own (`toolu_…`). |
| **Moments** | `Timestamp`: unix milliseconds, a JSON number. |
| **Agents** | `AgentId`: `"liet"`, `"duncan"`, `"thufir"`. |
| **Cost** | A **string** in the session views and in `POST /sessions/{id}/end` (`"$0.085000000000"`, the ledger's `Cost` as `Display` writes it). In the ledger and in the state it is a plain `u64` of pico-dollars. **proposed**: pick one representation for the wire; the GUI reads the text. |

| HTTP | GUI error | Means |
|---|---|---|
| 400 | `Invalid` | The request is wrong: a blank objective, a relative project path, a persistent refusal. |
| 401 | `Unauthenticated` | The token was refused. |
| 403 | `Forbidden` | The caller may not do this (closing a session the free agent opened). |
| 404 | `NotFound` | It does not exist, or this daemon does not serve that agent. |
| 409 | `Conflict` | A turn already runs on the session; an approval was already answered; no end was proposed. |
| 410 | `Gone` | The approval expired. |
| 502, 503, no answer | `Unavailable` | The daemon is not serving. `GET /health` answers `503` **with its body** when `down`. |

## 2. Endpoints

| Method and path | Status | Body in / out |
|---|---|---|
| `GET /health` | existing | out: `Health` (§3.1) |
| `GET /sessions` | existing (open ones only) | out: `[SessionView]` (§3.2) |
| `POST /sessions` | existing | in: `OpenSession`; out: `201` `{"session": SessionId}` |
| `GET /sessions/{id}` | existing | out: `SessionView` (not used by the GUI yet) |
| `POST /sessions/{id}/turns` | existing | in: `{"text": string}`; out: SSE (§4.1) |
| `POST /sessions/{id}/end` | existing | out: `EndedSession` |
| `GET /sessions/{id}/events` | **proposed** | out: `[Replay]` (§3.5), later the same stream with `after=` |
| `GET /approvals` | existing (pending only) | out: `[ApprovalView]` (§3.6) |
| `POST /approvals/{id}` | existing | in: `Answer`; out: `Answered` (§3.6) |
| `GET /guardrails` | existing | out: `GuardrailsView` (§3.7) |
| `PUT /guardrails` | existing | not used by the GUI yet |
| `POST /query` | existing | not used by the GUI (a one-shot question) |
| `GET /costs/{agent}` | existing | out: `{"agent", "cost": string}`; not used by the GUI yet |
| `GET /state` | existing | not used by the GUI yet; **proposed** to become a WebSocket stream (§5) |
| `GET /health/history` | **proposed** | §6 |
| `GET /agents` | **proposed** | §7 |

## 3. Schemas

### 3.1 Health (`existing`)

```json
{"status": "degraded", "services": [
  {"name": "chat", "status": "up"},
  {"name": "guardrails", "status": "degraded", "reason": "the replica could not be synced"}
]}
```

`status` is `"up" | "degraded" | "down"`, ordered best to worst; the top-level one is the worst of
the services. `reason` is absent when the service is up. Today the daemon builds this from private
structs (`Status` and `Health` in `sietch_daemon` have no serde): **proposed** to make them public
and serializable so the GUI and the daemon share the type.

### 3.2 SessionView (`existing`, `GET /sessions`)

```json
{"id": "…", "agent": "liet", "objective": "learn about iroh", "project": "/work/iroh-ping",
 "opened_by": "pedro", "opened_at": 1794000000000, "stage": "working", "cost": "$0.085000000000"}
```

- `opened_by`: `"pedro" | "free_agent"` (`sietch_common::Opener`).
- `stage`: `"working"`, or `"end_proposed"` with a sibling `"summary": string` (`sietch_common::Stage`,
  flattened).
- **proposed**: `context_window: u64` (tokens the model's window holds), so a footer can say how
  full the context is. Without it the GUI shows no bar.
- **proposed**: closed sessions, and pagination. Today only open ones are listed.

### 3.3 OpenSession (`existing`, `POST /sessions`)

```json
{"agent": "liet", "objective": "learn about iroh", "project": "/work/iroh-ping"}
```

The daemon refuses unknown fields. `objective` is not blank; `project` is absolute and normalized.

### 3.4 EndedSession (`existing`)

```json
{"closed": "…", "cost": "$0.085000000000"}
```

`409` when no end is proposed or a turn runs; `403` when the free agent opened it.

### 3.5 Replay (`proposed`, `GET /sessions/{id}/events`)

The history of a session, so a screen can show it when it opens. The daemon keeps it (diary,
ledger) and serves none of it today (ticket 16).

```json
[{"kind": "user", "text": "hi", "at": 1794000000000},
 {"kind": "event", "event": {"event": "done"}, "at": 1794000000100}]
```

`event` is exactly a `TurnEvent` (§4.1). Later the same endpoint can stream with `?after=<n>` so a
dropped connection resumes; SSE is not resumable today.

### 3.6 Approvals

`ApprovalView` (`GET /approvals`). **existing**: everything in `sietch_approvals::Approval`; the
daemon lists only the pending ones. **proposed**: the answered and expired ones too (told apart by
`status`), and two fields that tie an approval to the turn that asked.

```json
{"id": "…", "kind": "action", "agent": "liet", "what": "shell `cargo test` in /work",
 "why": "see it pass", "asked_at": 1794000000000, "status": "pending"}
```

```json
{"id": "…", "kind": "action", "agent": "liet", "what": "w", "why": "y", "asked_at": 1,
 "status": "refused", "reason": "no", "session": "…", "call": "toolu_1"}
```

- `kind`: `"action" | "project_rule"` today.
- `status`: `"pending" | "approved" | "refused" (with reason) | "expired"`.
- **proposed**: `session` (the session that asked) and `call` (the tool call's id that waits).
- **proposed**: the structured `action` behind `what`, so a persistent approval can become a rule
  without parsing text.

An approval is **the action plus the agent that requests it**. Pedro answers it with one of three
things: approve, deny (with an optional comment), or **persist** the answer, whether it was an
approval or a denial.

`Answer` (`POST /approvals/{id}`). **existing**: `approve`, `reason`. **proposed**: `persistent`.

```json
{"approve": true}
{"approve": false, "reason": "no"}
{"approve": true, "persistent": true}
{"approve": false, "reason": "never from this agent", "persistent": true}
```

A persistent answer adds a rule tied to the asking agent: an `allow` rule for a persistent approval,
a `deny` rule for a persistent denial (the comment becomes the rule's `reason`).

`Answered`: `{"answered": "<id>"}` (**existing**), plus `"rule": Rule` when a persistent answer
added one (**proposed**). `404` unknown, `409` already answered, `410` expired, `400` when a
persistent answer cannot become a rule: the approval has no agent, or no structured action to
turn into a rule.

**Semantics the GUI relies on**: while a call waits for an approval, the turn's stream stalls until
the approval is answered (§4.1 `approval_requested` makes that visible).

### 3.7 Guardrails

`GuardrailsView` (`GET /guardrails`). **existing**: `rules` (the base) and `projects`.
**proposed**: `agents`.

```json
{"rules": [{"effect": "deny", "actions": ["read"], "under": "/secret"}],
 "projects": [{"project": "/work", "rule": {"effect": "allow", "command": "cargo"}}],
 "agents": [{"agent": "duncan", "rule": {"effect": "allow", "actions": ["write"],
             "under": "/work/NOTES.md"}, "approval": "…"}]}
```

`Rule` is `sietch_guardrails::Rule` (`deny_unknown_fields`). A rule's `command` matches by **prefix of
the whole word**, and `under` confines the working directory: a persistent approval of `cargo test`
therefore allows every command starting with `cargo`, not only that one. The GUI says so in its
wording ("commands starting with…"). **proposed**: `AgentRule` ties a rule (`allow` or `deny`) to the
agent that asked, stored under `guardrails/agents/{approval id}`, and the decision takes the
asking agent into account.

**Open (a design question for the daemon, not settled here):** where an agent rule sits in the
decision order. Today `Guardrails::decide_for` takes the base's `deny` rules first (hard definitions
no project loosens), then the rules of the project the action falls in, then the rest of the base;
the first rule that matches decides, and when none does Pedro is asked. The natural place for an
agent rule is beside the project rules, after the base's `deny`s, so a persistent approval can never
loosen a hard definition. A persistent denial is then a `deny` that is only as hard as the project
rules are. The unmerged `feat/voice` branch adds an `agents` field to `Rule` itself: reconcile the
two before implementing.

## 4. Streams

### 4.1 Turn events (`POST /sessions/{id}/turns`, SSE)

Over SSE the tag is the `event:` name and the rest is the `data:` JSON. The GUI type merges the two
into one object, `{"event": "text", "text": "…"}`.

| `event` | Status | Data |
|---|---|---|
| `text` | existing | `{"text": string}`: a fragment of the answer |
| `reasoning` | existing | `{"text": string}`: a fragment of the summarized reasoning |
| `tool` | existing | `{"name", "outcome", "reason"}`: sent once after a whole round of calls ran; **replaced by the two below** |
| `tool_started` | **proposed** | `{"call": {"id", "name", "input"}}`: the model's own `ToolCall`, `input` is its JSON text |
| `tool_finished` | **proposed** | `{"call": id, "outcome": "ran"|"failed"|"refused", "output", "reason"?, "duration_ms"}`; `output` is cut at 30,000 characters |
| `approval_requested` | **proposed** | `{"approval": id, "call": id}`: the call waits for Pedro |
| `call` | **proposed** | the ledger's `CallRecord` (query, agent, session, at, model, usage, cost, reasoning); the daemon makes it (`AnswerEvent::Call`) and drops it today |
| `done` | existing | |
| `error` | existing | `{"error": string}`: nothing follows |

Why the existing `tool` event is not enough: no input, no output, no call id, no duration, and it
arrives after the round, not as each call starts. The activity rows, the tool cards, the Activity
panel and the approval marker all need the three proposed events. The footer (model, cache hit
rate, cost) needs `call`.

`conversation` events (`AnswerEvent::Conversation`) stay dropped.

### 4.2 Notifications (`proposed`, `GET /events`)

One stream for what the GUI polls today: an approval asked or answered, a service changing status,
a session changing stage, a failover. It replaces the 3 s polling of the approvals screen and the
terminal `Notifier`.

## 5. Runtime state (`GET /state`, existing; stream proposed)

Today a snapshot: `{"last": n, "entries": [{"key", "version", "value"}]}`. The GUI does not read
it yet. Pedro's plan is to make it a **WebSocket stream**. The mock will model:

- a first message with the snapshot, then `{"version", "key", "op": "put"|"delete", "value"}` in
  version order; `?after=<version>` resumes.
- **proposed**: a `sensitive` marker per key or field. The state holds each session's whole
  `conversation` (opaque provider turns and tool results), which a State screen must not show by
  default: the GUI will redact by default and reveal on an explicit local action, never logged.
  The GUI should not have to guess which values are sensitive.

Not built in the GUI yet.

## 6. Health over time (`proposed`)

`GET /health` is a snapshot: it cannot say "the service went down yesterday". Two kinds of
history, only one of which the daemon must provide:

- **What the GUI saw.** While it is open the GUI records its own polls: covers "the daemon stopped
  answering" and works with the daemon down. When the daemon is unreachable the screen shows the
  last answer, since when, and why (`Unavailable`), instead of a stale state as if current.
- **What the daemon lived**, which only the daemon knows:
  - `GET /health/history?since=<ms>`: transitions `{service, from, to, reason?, at}`.
  - `started_at` in `GET /health`, for the daemon's uptime.
  - the same transition as an event on §4.2.

## 7. Other proposals

- `GET /agents`: which agents this daemon serves (core version, open sessions, cost). The GUI has
  to list all three agents today and learns an agent is not served from a `404` on opening a
  session.
- `Cost`: `from_pico`/`pico`/`FromStr`, so the wire type can be read without a `json!` round trip.
- `ApprovalId`: a constructor; today it can only be parsed.
- A reader of the history and of the ledger (ticket 16): the sources behind §3.5 and the footer.
- Effort ("high") of a model call has no source in the stream; the footer shows the model only.

## 8. Not covered, needs Pedro

- **Terminal.** The right-hand dock wants a terminal tab. DESIGN §6 says "live attach by a human
  stays out of v1" and only plans a terminal for the agent (tmux: open, send, read, close). An
  interactive terminal for Pedro is a new decision (an ADR, a stream of bytes behind auth, a
  guardrail for who may open a shell), and the kit has no terminal component. **proposed, needs an
  ADR.** Nothing is built.
- **Daemons, mandate, lease, failover** (tickets 14a, 15): not modelled.
- **Catalog, subagents, profile** (tickets 09, 11): not modelled.

## 9. Conflicts found while reading the daemon

- Cost is a string in the views and a `u64` in the ledger and the state.
- `Rule` has no `agents` field on `main`; `feat/voice` adds one.
- The `index.html` dashboard calls `/debug/agents/{agent}`, which does not exist and contradicts
  ADR 0002 (the core and diary are never in clear): the GUI does not replicate it.
- The history entries have no `session` (the diary and ledger do): a transcript cannot be rebuilt
  from them as they are.
- `Status`, `Health` and the session view have no `Deserialize`, so a client cannot share them.
