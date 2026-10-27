---
title: Sietch, the runtime of Liet, Duncan and Thufir (v1)
label: ready-for-agent
created: 2026-10-27
sources: DESIGN.md, GLOSSARY.md, docs/adr/0001–0008
---

# Sietch v1

## Problem Statement

Today Liet, Duncan and Thufir live inside Claude Code. Identity comes in through a plugin (`SessionStart`) and is tied to each Mac: local `self.md` and `moments.md` files that never sync. The tools, the memory and the context are whatever the harness decides. The `in_a_diet` PoC showed that another runtime can load the identity, but it is a single-agent REPL: one conversation that grows without end, a frozen preamble, a gate on stdin and no way to be woken by anything other than Pedro.

From Pedro's point of view, what is missing is:
- a place of its own, outside any harness, where the three agents exist only once, with no copy per machine;
- clean, cheap context, without the brevity bias of an endless conversation;
- guardrails that he manages himself, changing them at any time, with everything sensitive going through him;
- agents that work by objective, can be queried at any time and wake up on events;
- continuity when a machine goes down.

## Solution

Sietch is a daemon of its own, with no dependency on Claude Code, built on the `rig` library. At any moment a single daemon is the **principal** and acts on the whole runtime: free agents, sessions, loop, tools, guardrails, events and the approval queue. The other daemons are **followers**: they run the same services, give access to their machine's local system through the Proxy service and stay on hot standby. If the principal goes down, a follower takes over through the lease, with a new mandate.

The agents are unique and not tied to any machine. The identity (self and diary) lives in a storage of its own, encrypted by the agent's key, which comes from a `SecretStorage`. The free agent handles queries and events, each with a fresh context. A session exists for an objective, carries a profile (an `agent.md` from the catalog) and ends when the agent proposes it and whoever opened it confirms. Tools arrive through a fixed list (base tools + catalog meta-tools), so as not to break the cache. The guardrails are single and managed by Pedro, and everything that needs him goes to an approval queue that alerts him by notification.

## User Stories

### Daemon and role
1. As Pedro, I want to start a daemon on any Mac, so that sietch runs without Claude Code.
2. As Pedro, I want a daemon started with a single agent (`sietch --as liet`), so that I can run just one agent when that is all I need.
3. As Pedro, I want a daemon able to host all three agents, so that one process serves Liet, Duncan and Thufir.
4. As Pedro, I want every daemon able to become principal by changing role only, so that no machine is special.
5. As Pedro, I want exactly one principal at a time, so that no agent ever runs in two places.
6. As Pedro, I want the principal to renew a lease, so that the others know it is alive.
7. As Pedro, I want a follower to take the lease when it expires, following a priority order I configure, so that failover is predictable.
8. As Pedro, I want every write from the principal to carry its mandate, so that a stuck former principal cannot corrupt anything.
9. As Pedro, I want a former principal that comes back to become a follower, so that it rejoins without conflict.
10. As Pedro, I want followers to keep reading the runtime state continuously, so that any of them can take over at once.
11. As Pedro, I want a failover to restore free agents, open sessions, the approval queue and scheduled events, so that work continues where it stopped.
12. As Pedro, I want the interrupted turn to restart without redoing any interrupted tool, so that no side effect runs twice.
13. As Pedro, I want to see each daemon's role and mandate, so that I know which one is principal.

### API and authentication
14. As Pedro, I want an HTTP API for clients, so that I can talk to the agents from the CLI, nvim or other tools.
15. As a daemon, I want the Proxy service over gRPC, so that the principal commands another machine's local system (commands, files, processes, terminals) for a session.
16. As Pedro, I want streamed answers, so that I see the agent's reply as it is written.
17. As Pedro, I want authentication behind a trait, so that I can pick mTLS, token or airshell later without changing the core.
18. As Pedro, I want unauthenticated calls refused, so that nobody else drives my agents.

### Free agent
19. As Pedro, I want to query an agent directly, outside any session, so that I can talk to Liet at any time.
20. As Pedro, I want each query to start from a fresh context, so that the free agent's context never grows without bound.
21. As an agent, I want the core of my identity in every context, so that I am always who I am.
22. As an agent, I want to search my diary and the history on demand, so that I remember without carrying everything.
23. As a free agent, I want access to the history of all sessions of all agents, so that I can find what any of them did.
24. As a free agent, I want to read only my own diary, so that each agent's identity stays its own.
25. As a free agent, I want to open a session with an objective, so that I can turn a request or an event into focused work.

### Session
26. As Pedro, I want to open a session with an agent, an objective, a profile and a project, so that the work is scoped from the start.
27. As an event, I want to be able to open a session, so that external triggers become work.
28. As an agent, I want to run several sessions at once, so that I can work on more than one objective.
29. As an agent, I want to propose that the objective is done, so that the session can end.
30. As whoever opened a session, I want to confirm the end, so that nothing closes without the opener agreeing.
31. As a free agent, I want to confirm the end of sessions opened by events, and escalate to Pedro when needed, so that event-driven work has an owner.
32. As a free agent, I want a "session ended" event, so that I learn when work finishes.
33. As Pedro, I want open sessions stored in the runtime state, so that they survive a failover.
34. As Pedro, I want to list open sessions and their objectives, so that I can see what each agent is doing.

### Context
35. As Pedro, I want the tool list sent to the model to stay fixed, so that the prompt cache is not invalidated.
36. As Pedro, I want the core of the identity in the stable prefix, so that it is cached across calls.
37. As Pedro, I want diary and history to enter only as search results, so that context stays small and clear.
38. As Pedro, I want the layer order beyond the fixed parts to stay configurable, so that I can set it after measuring.
39. As Pedro, I want tool results the answer did not use pruned after each turn, so that the conversation stays lean.

### Identity
40. As an agent, I want my identity loaded from an identity storage that is not tied to any Mac, so that I am the same on any machine.
41. As Pedro, I want the identity encrypted by the agent's key, so that it is protected at rest.
42. As Pedro, I want the key to come from a `SecretStorage` trait (1Password, KMS…), so that it is never tied to a Mac's hardware.
43. As Pedro, I want a daemon without an agent's key to refuse to run that agent, so that identity is never exposed.
44. As an agent, I want to write to my diary asynchronously, outside the session context, so that writing does not cost context.
45. As an agent, I want a diary entry recorded only with evidence, so that the diary does not fill with noise.
46. As Pedro, I want every change to self or diary saved first as a next version, then applied by transaction, so that the self never corrupts.
47. As Pedro, I want a failed transaction rolled back with the next version kept and reported as an operational error, so that nothing is lost.
48. As Pedro, I want the evolutionary history of the self kept forever, so that I can always roll back.
49. As an agent, I want a single serialized writer for my identity, so that concurrent sessions do not collide.
50. As Pedro, I want to roll the self back to an earlier version, so that I can undo a bad change.

### Guardrails
51. As Pedro, I want a single guardrails service, so that there is one set of rules, as there is one of each agent.
52. As Pedro, I want to change the base definitions at any time and have them take effect without a restart, so that I manage them dynamically.
53. As a daemon, I want a local replica of the guardrails, so that a decision costs no network round trip.
54. As Pedro, I want a local edit merged into the replica and applied only to the projects it names, so that project rules are possible.
55. As Pedro, I want every project rule to need my approval, so that nothing loosens without me.
56. As Pedro, I want every action decided in code against the base plus the session's project rules, so that the prompt is not the only defence.
57. As Pedro, I want the principal to check guardrails before dispatching a tool to another machine's Proxy service, so that the session owning the project is the one responsible.
58. As an agent, I want a denied action to come back as a clear refusal, so that I can adjust.

### Approvals
59. As Pedro, I want actions that need me placed in an approval queue, so that I can answer from any client.
60. As Pedro, I want to be notified through a `Notifier` trait (terminal, push…), so that I know when something waits for me.
61. As an agent, I want my session to keep doing other work while an approval waits, so that one question does not freeze everything.
62. As Pedro, I want project rules, out-of-profile capability requests and new catalog proposals in the same queue, so that there is one place to decide.
63. As Pedro, I want the queue in the runtime state, so that pending approvals survive a failover.

### Tools, proxy and catalog
64. As an agent, I want base tools (read, write, edit, search, list, shell), so that I can work in projects.
65. As an agent, I want `search_tools` and `call_tool` meta-tools, so that I can use any capability in the catalog without changing the tool list.
66. As an agent, I want commands run on another machine through its Proxy service, so that I can work on projects anywhere.
67. As an agent, I want access through the Proxy service to that machine's local processes and terminals (tmux, a dev server, a long build), so that I can operate them.
68. As Pedro, I want a single catalog service holding capabilities and profiles, so that there is one index.
69. As Pedro, I want to be the one who adds and removes catalog entries, so that I control what agents can use.
70. As an agent, I want to propose a new capability through approval, so that I can ask for what I need.
71. As whoever opens a session, I want to name a profile (an `agent.md` from the catalog), so that the session gets its capabilities and instructions.
72. As an agent, I want the profile to filter what the catalog shows me, so that I see only what fits the objective.
73. As an agent, I want to request a capability outside my profile through guardrails, so that I am not stuck.

### Subagents
74. As a session, I want to spawn subagents without identity, defined by an `agent.md`, so that I can delegate tasks.
75. As Pedro, I want each subagent to have its own profile and guardrails, so that delegation is bounded.
76. As Pedro, I want to run an independent agent (a subagent with no parent), so that I can evaluate the harness without identity or diary.

### Events
77. As Pedro, I want events behind an extensible `EventSource` trait, so that I can add event types over time.
78. As an agent, I want to be woken by time and schedules, so that I can act when nobody asked.
79. As an agent, I want to receive messages from the other agents, so that the three can talk to each other.
80. As an agent, I want to be woken by external triggers (webhook, file change), so that the world can reach me.
81. As Pedro, I want scheduled events stored in the runtime state, so that they survive a failover.

### History
82. As Pedro, I want sessions and queries written through a `HistoryWriter` trait, so that I can target the ghola Postgres, Claude Code JSONL or the ghola2 API.
83. As Pedro, I want the local write log as the daemon's default, so that nothing depends on an external service to be recorded.
84. As an agent, I want history read through a `HistoryReader` trait and exposed as a search capability, so that I find past work without loading it.

### Model and observability
85. As Pedro, I want the model behind a `ModelProvider` trait with only Anthropic in v1, so that the boundary exists without extra work.
86. As Pedro, I want each call's tokens, cache reads and writes, summarized reasoning and cost recorded, so that I can measure.
87. As Pedro, I want a cost ledger per session and per agent, so that I know where the money goes.
88. As an agent, I want to see my own summarized reasoning afterwards, so that I can say "I thought this" instead of reconstructing it.

### Middleware
89. As a module author, I want hooks before and after each turn and each tool, so that modules extend the loop without changing it.

### LeaseD and daemon kernel (ADR 0009 and 0011)
90. As Pedro, I want the lease and the mandate held by a process of its own, so that it stays up when the daemon crashes.
91. As Pedro, I want that process to notice the daemon dying, by its process exiting or by the lease no longer being renewed, so that a SIGKILL and a hang are both handled.
92. As Pedro, I want the daemons to share one arbiter that is not a single point of failure, so that failover works when any one machine is down.
93. As Pedro, I want a principal that cannot renew its lease to stop, so that it never works unfenced.
94. As Pedro, I want events carried by the same cluster and delivered at least once, so that one sent during a failover is not lost.
95. As Pedro, I want the daemon to be a runtime that runs the services registered in it and the API only one way to reach it, so that a socket or another transport can be added without touching the daemon.
96. As Pedro, I want every service to report its health and the daemon to keep the last answer of each, so that I can see what is up and what is not.

## Implementation Decisions

- **New repo**, with `rig` as a library. `in_a_diet` serves only as a reference; nothing is ported (ADR 0007).
- **Unique agents**, never duplicated and not tied to any machine. One principal at a time acts on the whole runtime; the other daemons are followers and stay on hot standby. Every daemon runs every service, the Proxy service included (ADR 0001, 0008, 0011).
- **Failover:** a lease held through LeaseD; every write carries the mandate and an old mandate is refused. The one that takes over is the first healthy follower in a fixed priority list. The free agents, the sessions, the queue and the events are recovered. The interrupted turn restarts without redoing interrupted tools (ADR 0008, 0009).
- **LeaseD:** a process of its own per machine that outlives the daemon, watches its process and its heartbeat, and holds the lease and the mandate. The daemons share a NATS JetStream cluster (3 voters) as arbiter and as the bus for events. A principal that cannot renew its lease stops (ADR 0009).
- **Daemon kernel and transports:** the daemon receives its config and runs the services registered in it, polling their health. The services are modules of the daemon crate; each composes primitives and chooses its transports. A transport is a primitive, a module of `sietch_transport` (HTTP and gRPC), that mounts a `tower::Service`. The principal commands another machine through the Proxy service over gRPC (ADR 0011).
- **Three storage layers**, each behind a trait:
  - identity, encrypted by the agent's key;
  - history, through `HistoryWriter` and `HistoryReader` (the local log is the default);
  - runtime state: sessions, queue, scheduled events, lease and mandate, persisted through a state store.
- **Traits as boundaries:** `Auth`, `SecretStorage`, `IdentityStore`, `HistoryWriter`, `HistoryReader`, the state store under the runtime state, `Notifier`, `EventSource`, `ModelProvider` and `Hook`. In v1 each one has at least one real adapter (for the model, Anthropic only) and one in-memory adapter.
- **Daemon modules:** Daemon kernel, Transports (HTTP and gRPC), Authentication, Agents, Context, Identity, Guardrails, Approvals, Tools and MCP, Capabilities by objective, Events, Middleware, Observability, Model, History and Subagents.
- **Context:** the tool list sent to the model is fixed, with the base tools plus `search_tools` and `call_tool` (ADR 0003). The identity's core sits in the prefix. Diary and history enter only as search results. The free agent builds a fresh context per query or event (ADR 0006). The other layers stay configurable until they are measured.
- **Identity:** a single, serialized writer per agent. Each write goes to a buffer, is saved as a next version and then applied by transaction; if it fails, there is a rollback, the next version is kept and the case becomes an operational error. The evolutionary history is never deleted. The diary records only with evidence (ADR 0002, 0005).
- **Guardrails:** a single service with a replica in each daemon. A local edit is merged into the replica and applies only to the project. Every project rule goes through Pedro's approval. The check happens in the principal, before dispatching, against the base plus the session's project rules (ADR 0004).
- **Catalog:** a single service of the daemon, with capabilities (tools, skills, subagents) and profiles. Profile and subagent are the same artifact, an `agent.md`. Pedro manages it; the agents propose through the queue.
- **Session:** whoever opens it sends the agent, the objective, the profile and the project. There are several concurrent sessions per agent. The agent proposes the end and whoever opened it confirms; in a session opened by an event, the free agent is the one who confirms. The end triggers an event.
- **Approvals:** the queue lives in the runtime state. The action waits, but the session can carry on with other things.
- **Events in v1:** time, message between agents, end of session and external (webhook, file).
- **Observability:** tokens, cache, summarized reasoning and a cost ledger, inspired by Harness².

## Testing Decisions

- **A good test** tests a module's external behavior through its interface, never its internal details. A test must not break when the implementation changes and the behavior does not.
- **One seam per module**, as Pedro chose. Each module is tested through its public interface, with the traits it depends on swapped for in-memory adapters. The model is a scripted fake. What each module covers:
  - LeaseD: lease, mandate, expiry, priority, former principal coming back as a follower.
  - Identity: next version, transaction, rollback, single writer with concurrent sessions, evidence gate, refusal without a key.
  - Guardrails: base + project rules, local replica until the next sync, local edit that applies only to the project, change without restart.
  - Approvals: enqueue, answer from any client, survive failover.
  - Context: tool list fixed across profiles, core in the prefix, fresh context per query.
  - Agents and sessions: open, concurrency, propose and confirm the end, end event.
  - Tools and MCP: meta-tools, dispatch to the Proxy service, check before dispatch.
  - Capabilities: filter by profile, request outside the profile.
  - Events: each kind wakes the right free agent.
  - History: write to the local log, read through search.
  - Observability: the ledger sums what the model fake reports.
- **Failover**: in LeaseD tests, one more test with two daemons in the same process, sharing an in-memory state store.
- **Prior art:** the `in_a_diet` tests (50, only as a style reference) and those of the `rig` crate. Clippy pedantic and `unsafe_code` forbidden, as in `in_a_diet`.

## Out of Scope

- Self evolution and the dreaming mode (it is only recorded that it is a separate process).
- Context limit of a long session: open.
- Final order of the context layers: to be decided after measuring.
- Concrete adapters beyond the v1 minimum: authentication, notification, history destinations beyond the local log, `SecretStorage` providers, model providers beyond Anthropic.
- Implementing Harness², or the ACE and MCE loops.
- `J`, the evaluation suite.
- Anything from Cognia.

## Further Notes

- Full design, with diagrams: `DESIGN.md`. Vocabulary: `GLOSSARY.md`. Decisions: `docs/adr/0001–0008`.
- The brevity bias is the reason behind the fresh context per query and the pruning; not compacting by summary is the spirit, but the long-session policy is open.
- Anthropic's cache prefix order (tools → system → messages) is what motivates the fixed tool list. Before fixing the layers, check the documentation (skill `claude-api`).
- The first slice comes out of `/to-tickets`, through the dependency graph.
