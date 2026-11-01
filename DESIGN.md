# Sietch design: architecture and flows

State as of 2026-10-27, from the grill. Vocabulary in [GLOSSARY.md](GLOSSARY.md); decisions that are hard to reverse in [docs/adr/](docs/adr/).

Convention: **[D]** = decided by Pedro in the grill. **[P]** = Liet's proposal, **to be confirmed**. The first development slice is decided only after this design is approved.

## 1. Overview

```mermaid
flowchart LR
  subgraph Clients
    CLI[sietch CLI]
    NV[nvim / others]
  end

  subgraph PR["Principal daemon (any machine)"]
    API[Transports: HTTP and gRPC primitives, chosen per service]
    AUTH[Authentication: trait]
    AG[Agents: free + sessions]
    CTX[Context]
    ID[Identity]
    GR[Guardrails: module + replica]
    APR[Approvals: queue]
    FER[Tools and MCP: base + meta-tools]
    CAP[Capabilities per objective]
    EV[Events: trait]
    MW[Middleware: hooks]
    OBS[Observability: ledger]
    MOD[Model: trait]
    HIS[History: read and write]
    LSC[Service that talks to LeaseD: role + mandate]
  end

  subgraph PX["Follower daemons (each machine)"]
    LOC[Proxy service: local system, commands, files, processes, terminals]
    STBY[Hot standby]
  end

  GS[(Guardrails base, in storage)]
  CAT[(Catalog: capabilities and agent.md profiles)]
  IS[(Identity storage, encrypted)]
  LS["LeaseD (own executable, outlives the daemon)"]
  SST[(Runtime state, in memory, kept through a storage backend)]
  NATS[(NATS JetStream cluster: lease, mandate, state, events)]
  HS[(History storage: local log, ghola, ghola2…)]
  SS[(SecretStorage)]
  LLM[(Anthropic)]
  NOT[(Notification: trait)]

  CLI & NV -->|HTTP| API
  API --> AUTH --> AG
  AG --> CTX --> MOD --> LLM
  CTX --> ID & CAP
  ID --> IS
  ID --> SS
  AG --> FER --> GR
  GR <-->|syncs| GS
  GR --> APR --> NOT
  FER & CAP --> CAT
  FER -->|gRPC| LOC
  EV --> AG
  HIS <--> HS
  LSC <--> LS
  AG -->|state, with the mandate| SST
  STBY -->|reads continuously| SST
  LS <--> NATS
  SST <--> NATS
  LS -.->|watches process and heartbeat| PR
  EV <--> NATS
  MW -.-> AG & FER
  OBS -.-> MOD & FER
```

## 2. Processes and places

| Piece | What it is | Source |
|---|---|---|
| Daemon | Long-lived process, queryable at any time: a runtime kernel that runs the services registered in it. Every daemon runs every service; any daemon can be principal, and only the role changes. | [D] 10, 56; ADR 0011 |
| Principal | One at a time. Acts on everything: free agents, sessions, loop, tools, guardrails, events, queue. | [D] 54 |
| Follower | Every other daemon: runs the same services without acting on the runtime, and stays in hot standby. | [D] 50, 54, 58, 59 |
| Agent | Unique, never duplicated, not tied to a machine. | [D] 28, 51; ADR 0001 |
| Guardrails | A service of every daemon over a single base in storage; each daemon keeps a replica until the next sync. | [D] 15, 36; ADR 0004 |
| Catalog | A service of every daemon. Holds capabilities and profiles (`agent.md`). Pedro manages it; an agent proposes through approval. | [D] 61, 63, 64 |
| Identity storage | Encrypted with the agent's key. | [D] 13, 16; ADR 0002 |
| History storage | Read and write through traits with adapters; the default is the local log. | [D] 25, 53 |
| LeaseD | One process per machine, apart from the daemon: outlives it, watches its process and its heartbeat, holds the lease and the mandate, refuses an old mandate, and tells the daemon its role. | ADR 0009 |
| Runtime state and storage | The runtime state is an object in memory, written by one writer, each write conditional on a version, read through snapshots (`sietch_state`). It is kept through a storage backend (`sietch_storage`: `DuckDB`, Valkey, NATS), which reconciles it between daemons; the mandate's fencing comes with 14a. | [D] 59, 62; ADR 0009 |
| NATS cluster | The arbiter the daemons share (3 voters: the VPS and two Macs) and the bus for events. | ADR 0009 |
| Self evolution | Process separate from sessions (dreaming is out of scope). | [D] 34, 39 |

## 3. Daemon modules

| Module | Responsibility | Boundary (trait) | Source |
|---|---|---|---|
| Daemon kernel | Receives the config and starts the logging. The **Registry** holds the registered services (as serializable specs) and their place in the runtime state (`services/<id>/spec`, `lifecycle`, `data`), runs nothing and knows no transport; its pure plan says what to stop and start, and with which transports. The **Supervisor** follows the plan (stop first, then start in order, each once the one before is ready), runs each service as its mode says (long running, task, every), starts the HTTP transport's base service and mounts the services' routes, keeps the health, and records each lifecycle change in the registry. Services may register services. A follower converges to the leader's specs. The services are modules of the daemon crate, which therefore brings most of the dependencies. | `Service`, `HttpService`, `ServiceKind` | ADR 0011 |
| Transports | A primitive, modules of `sietch_transport`: HTTP with SSE and gRPC, others later. Each service chooses its transports, and several run at once. HTTP shares one listener and each service declares its prefix; gRPC is one server where the services register. A transport mounts a `tower::Service` and holds no logic. | — | [D] 21, 24; ADR 0011 |
| Authentication | Who may call the API. | `Auth` | [D] 29 |
| Agents | Free agents and sessions; who opens and who closes. | — | [D] 14, 26, 30, 32 |
| Context | Assembles each call: stable prefix, core, diary on demand. | — | [D] 18, 40 |
| Identity | Core; diary search; single, serialized, versioned and transactional writer; evidence gate. | `IdentityStore`, `SecretStorage` | [D] 13, 17, 34, 48; ADR 0005 |
| Guardrails | Decides each action against the single base + the session's project rules; maintains the replica. | guardrails service client | [D] 33, 36, 37, 51 |
| Approvals | Queue in the runtime state; the action waits, the session can continue. | `Notifier` | [D] 41 |
| Tools and MCP | Base tools + meta-tools `search_tools` / `call_tool`; execution on the principal or through the target machine's Proxy service. | MCP client, Proxy service (gRPC) | [D] 38, 54; ADR 0003 |
| Capabilities per objective | Profile (`agent.md` from the catalog) declared on opening; an extra request goes to the guardrails. | catalog client | [D] 31, 45, 64 |
| Events | Sources that wake the free agent (NATS JetStream is one adapter, consumed only by the principal). | `EventSource` | [D] 22; ADR 0009 |
| Middleware | Hooks before and after a turn and a tool. | `Hook` | [D] 48 |
| Observability | Tokens, cache, summarized reasoning, cost ledger. | — | [D] 20, 48 |
| Model | Only Anthropic in v1. | `ModelProvider` | [D] 42 |
| History | Write and read; reading becomes a search capability, and the context receives only what was found. | `HistoryWriter`, `HistoryReader` | [D] 25, 53 |
| Subagents | Workers without identity, defined by an `agent.md` from the catalog (the same artifact as the profile); the independent agent is one without a parent. | — | [D] 43, 65 |

Every module above except the kernel is a primitive: it does one thing and a client never uses it on its own. The services compose them; each arrives with its ticket.

| Service | What it delivers | Transport | Source |
|---|---|---|---|
| Health | The aggregate of every service's `health()` at `/health`. | HTTP | ADR 0011; ticket 01a |
| Proxy | Its machine's local system: commands, files, processes and terminals. Runs in every daemon, whatever its role. | gRPC | [D] 50, 54; ticket 14 |

## 4. Context layers

Fixed [D] 38: the tool list (base + meta-tools) comes first and never changes by profile. The identity's core sits in the prefix [D] 18. Diary and history enter only as search results [D] 18, 53.

**The order of the rest is left until after measuring** with Observability [D] 52. The candidate to measure: fixed tools → core → combinations/guardrails as text → profile and objective → conversation → situation.

## 5. Flows

### 5.1 Query to the free agent

```mermaid
sequenceDiagram
  participant P as Pedro (client)
  participant API as Principal: API
  participant AG as Free agent
  participant CTX as Context
  participant M as Model
  participant F as Tools
  participant G as Guardrails
  participant H as History
  P->>API: HTTP query (agent=liet)
  API->>API: Auth
  API->>AG: query
  AG->>CTX: new context
  CTX-->>AG: fixed tools + core + query
  loop turns
    AG->>M: call
    M-->>AG: response or tool call
    AG->>F: tool call
    F->>G: may I?
    G-->>F: yes / no / ask
    F-->>AG: result
  end
  AG->>H: records
  AG-->>P: response (stream)
```

### 5.2 Session with an objective

1. Whoever opens it (Pedro, free agent or event) sends the agent, the objective, the profile (`agent.md` from the catalog) and the project. [D] 26, 31, 64
2. The session runs on the principal and is recorded in the runtime state. [D] 54, 59
3. Turns as in 5.1. A capability outside the profile becomes a request to the guardrails and, if needed, an approval. [D] 31
4. The agent proposes "objective accomplished"; whoever opened it confirms. In a session opened by an event, the free agent confirms, and it can escalate to Pedro. [D] 26, 30
5. The end triggers the "end of session" event. [D] 22
6. The context limit of a long session is **open**. [D] 44

### 5.3 Event

`EventSource` → Events (on the principal) → the target agent's free agent → new context → replies, writes to the diary or opens a session. Scheduled events live in the runtime state. [D] 22, 40, 59

### 5.4 Action with approval

```mermaid
sequenceDiagram
  participant F as Tools
  participant G as Guardrails
  participant Q as Queue (runtime state)
  participant N as Notification
  participant P as Pedro
  F->>G: action
  G-->>F: ask
  F->>Q: enqueues (the action waits)
  Q->>N: notifies
  N->>P: push / terminal / …
  P->>Q: yes / no (from any client)
  Q-->>F: decision
```

The same queue receives project rules, requests for capabilities outside the profile, and proposals of new capabilities for the catalog. [D] 37, 41, 63

### 5.5 Identity write

```mermaid
sequenceDiagram
  participant A as Agent (async tool)
  participant I as Identity
  participant B as Buffer
  participant S as Identity storage
  A->>I: write (outside the context)
  I->>I: evidence gate (diary)
  I->>B: saves as next version
  I->>S: applies by transaction (with mandate)
  alt failed
    S-->>I: error
    I->>I: rollback; next version kept; operational error
  end
```

A single writer per agent, which serializes concurrent sessions. The storage refuses a write with an old mandate. [D] 32, 34, 60

### 5.6 Tool on another machine

`cargo test` in a project on caladan: the session runs on the principal, and the guardrails are checked there, against the base + the session's project rules → gRPC → caladan's Proxy service → executes → result. [D] 51, 54

### 5.7 Failover

```mermaid
sequenceDiagram
  participant P1 as Principal (mandate n)
  participant S1 as LeaseD (principal's machine)
  participant N as NATS cluster
  participant X as Follower (hot standby)
  loop healthy
    P1->>S1: heartbeat
    S1->>N: renews lease
    P1->>N: writes state (mandate n)
    X->>N: watches state
  end
  Note over P1: SIGKILL, crash or hang
  alt process died
    S1->>N: sees the process die → releases the lease
  else stopped sending heartbeats
    Note over S1,N: stops renewing → lease expires at its TTL
  end
  X->>N: takes lease (mandate n+1)
  X->>X: role = principal; loads free agents, sessions, queue, events
  X->>X: turn that was in progress restarts from the history
  P1-->>N: late write (mandate n) → refused
  Note over P1: when it comes back, it becomes a follower
```

LeaseD does not stop with the daemon. It releases the lease at once only when it sees the process die; otherwise the TTL decides, and between machines the lease is the only signal. A principal that cannot renew its lease steps down. Restarting a dead daemon is launchd's job. ADR 0009

The turn restarts without redoing any interrupted tool; the agent decides with what is in the history [D] 66. The follower that takes over is the first healthy one in a priority list configured by Pedro [D] 67. [D] 55, 57, 59, 60

### 5.8 Guardrails changing

Pedro edits the base → storage → each daemon's replica syncs. A local edit is merged into the replica and applies only to the project it refers to, always with Pedro's approval. [D] 19, 36, 37

## 6. Open

| Item | Source |
|---|---|
| Context limit of a long session | [D] 44 |
| Order of the context layers (after measuring) | [D] 52 |
| Concrete adapters: authentication, notification, storages, `SecretStorage` | traits decided |
| Atomic fencing on NATS: a write under a lost lease refused across keys (candidate: one stream with expected-last-sequence); also the TTL semantics of the chosen NATS version | [P] ADR 0009, ticket 14a spike |
| Identity and history are local files today: their refusal of an old mandate, and their reach from a new principal on another machine | [P] ticket 15 |
| LeaseD as parent or sibling of the daemon (`waitpid` or a kqueue watch): debate the pros and cons and spike when 14a starts | [P] ticket 14a |
| Authentication by mTLS with client certificates, which would take authentication out of the transport; the bearer token stays until then | [P] ADR 0011 |
| Whether gRPC is ever consolidated into NATS (not proposed for v1) | [P] ADR 0009 |
| How a service exposes itself so that its transport is a one-line choice. Today the HTTP endpoint is an `axum::Router`, so every HTTP service depends on axum. Pedro's direction: the service is a `tower::Service` over its own request and response types, and each transport adapts it generically. Still to decide: (A) the `.proto` is each service's contract, its generated types are the service's types, gRPC serves them through tonic and HTTP serves the same messages as JSON with SSE for streams; or (B) no gRPC, one protocol. Also: how a service's errors map to each protocol's codes (a neutral kind such as NotFound, Invalid, Unavailable or Internal), and a single reply versus a stream | [P] ADR 0011, 2026-10-27 grill |
| The Proxy and the tools: the base tools run through the Proxy service, so the Proxy (14) comes before them (04) and the ticket order changes. Whether the Proxy speaks MCP (`tools/list`, `tools/call`) or the contract from the row above. Whether the base tools stay fixed in the tool list (ADR 0003) or come through the meta-tools. A terminal as stateful tools (open, send, read, close) kept alive by the Proxy, with tmux as the candidate, so Pedro can attach to the same session; a read returns the screen or the new lines; live attach by a human stays out of v1. How a daemon finds the others (a list in the config, or the runtime state). Authentication between daemons | [P] tickets 04 and 14, 2026-10-27 grill |
| Ticket 05 split: the state store alone; the mandate, the role, the fencing and how Pedro sees role and mandate (story 13, not through `/health`) go to 14a | [P] 2026-10-27 grill |
| Ticket numbers: 01a, 14a and 14b are lettered to keep blockers-first order; renumber when Pedro approves | [P] |
| Self evolution and dreaming | out of scope |
| First development slice | after this design is approved |

## 7. Inspiration from Harness²

Inspiration only [D] 48: the **middleware**, the **cost ledger** and the **evidence gate**.
