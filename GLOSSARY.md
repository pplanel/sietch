# Sietch

The runtime of its own where Liet, Duncan and Thufir live, outside any harness. This glossary fixes the language of the design of sietch's components and runtime workflow.

## Agents

**Agent**:
Liet, Duncan or Thufir. Each one is unique, never duplicated, and not tied to any machine.
_Avoid_: instance, persona, copy

**Free agent**:
An agent outside any session, available for queries at any time, with access to the history of every session.
_Avoid_: resident, session without an objective

**Subagent**:
A worker without identity that a session creates for a task, with its own profile and guardrails.
_Avoid_: child agent

**Independent agent**:
A subagent with no parent session; it evaluates the harness with no identity and no diary.

## Identity

**Identity**:
What makes an agent who it is: its self and its diary. It belongs to the agent, not to a machine.
_Avoid_: profile, persona, identity plugin

**Self**:
What the agent knows about itself and about how it works with Pedro; the most stable part of its identity.
_Avoid_: `self.md` (today's file)

**Core**:
The part of the identity that is always present in the agent's context.

**Diary**:
The append-only record of what the agent lived through; consulted on demand.
_Avoid_: moments (today's file), memory (ambiguous with history)

**Next version**:
A change to the self or the diary that is saved but not yet applied. It is never lost, even if applying it fails.

**Self evolution**:
The process, separate from sessions, that decides whether the self changes.

**Dreaming**:
A mode of self evolution that runs at night and curates the diary. Out of scope for now.

## Work

**Session**:
A stretch of an agent's work aimed at an objective. Pedro, the free agent or an event can open one.
_Avoid_: conversation (that is the record, not the unit of work)

**Objective**:
What a session exists to accomplish. The agent proposes that it is done; whoever opened the session confirms.

**Profile**:
An agent definition kept in the catalog, stating which capabilities and instructions apply. With an agent it is the session's profile; without identity it defines a subagent.

**Capability**:
A tool, skill or subagent an agent can use.

**Catalog**:
The single index of capabilities and profiles. Pedro manages it; an agent can only propose.

**Event**:
Something that wakes the free agent: time, a message from another agent, the end of a session, or something external. The set of kinds grows over time.

**History**:
The record of every session of every agent, kept apart from identity and from runtime state.
_Avoid_: memory, log

**Runtime state**:
The state of every running service, which the services also use to reach each other. A service enters it when it is registered. Its durable part (open sessions, pending approvals, scheduled events, the mandate) is persisted through a storage backend and reloaded by the new principal; the rest lives only while the daemon runs. Each daemon writes its own part; the part only the principal operates is fenced by the mandate.

**LeaseD**:
The executable, one per machine and apart from the daemon, that holds the lease and the mandate: it outlives the daemon, watches its process and its heartbeat, refuses a write with an old mandate, and tells the daemon its role. The daemon reaches it through an IPC API. It is not a service of the daemon.

**Storage backend**:
A place where data is kept (a local database, a key-value server, a NATS cluster). It only connects and disconnects; what a connection offers is that backend's own interface. Reconciling data between daemons, when there is any, is the backend's job.
_Avoid_: state store (the runtime state is held in memory; a backend is where it, or anything else, is kept)

**Lease**:
The time-limited right to be principal. The principal keeps it by renewing; when it lapses or is released, another daemon may take it with the next mandate.

**Mandate**:
The number of the period during which a daemon is principal. A write carrying an old mandate is refused.
_Avoid_: epoch, term

## Limits

**Guardrails**:
The hard definitions of what an agent may do. They are single, like the agents; Pedro manages them and can change them at any time.
_Avoid_: gate (it is only one mechanism that enforces them)

**Replica**:
The copy of the guardrails a daemon keeps until the next sync, so a decision costs no network round trip.
_Avoid_: offline copy (a daemon cut off from the network is a failure, not a mode)

**Project rule**:
A guardrails rule that applies to one project only. It exists only if Pedro approves it.

**Approval**:
A request waiting for Pedro's decision: an action, a project rule, or a capability outside the profile.

## Places

**Sietch**:
The runtime that hosts the agents; the agents' body.
_Avoid_: harness (the general concept), rig (just the library), in_a_diet (the earlier proof of concept), casa (Pedro's affectionate name for it)

**Daemon**:
A single sietch executable: a runtime kernel that supervises the services registered in it. Every daemon runs every service, whatever its role. It can host several agents or just one. Any daemon can become principal; only its role changes.

**Primitive**:
A core module: it does one thing only, a client never uses it on its own, and it exists to be composed into services. A transport is a primitive.

**Service**:
A composition of primitives that delivers one business rule and registers in the daemon to run. The supervisor starts it, stops it and keeps its health. Everything the system runs is a service of the daemon, except LeaseD. The service is the base trait: what every service has (its mode, its logging) is a method with a default; what only some have (being reached over HTTP) is a supertrait over it, and the service is registered as the matching kind.

**Registry**:
Where the services are registered, by the daemon, by Pedro or by another service, each as a serializable spec the registry turns into the service. It holds what is registered and how each runs, links each to its place in the runtime state, and gives the plan from what runs to what is registered. It runs nothing and knows no transport.

**Supervisor**:
What runs the registry's plan: it starts and stops the services and the transports they need, keeps their health, and records how each runs back in the registry.

**Transport**:
The primitive that carries a service's communication (HTTP, gRPC and others). Each transport offers a base service that the services reached through it mount on while they run; the supervisor starts it when a service needs it. It holds no logic of its own.

**Role**:
The function a daemon serves at a given moment: principal or follower. It is a value the services route by, and it follows from who holds the lease.
_Avoid_: mode

**Principal**:
The daemon that, at a given moment, acts on the agents' runtime: free agents, sessions and everything else. There is only one at a time.
_Avoid_: master, leader

**Follower**:
The role of every daemon that is not the principal: it runs the same services without acting on the runtime, keeps reading the runtime state, and stands by to take over as principal.
_Avoid_: proxy (that is a service), standby

**Proxy**:
The service that gives access to its machine's local system (commands, files, processes and terminals). Every daemon runs it, whatever its role.

**Failover**:
When the principal goes down, another daemon takes over the runtime and every main process moves to it. It is resilience and continuity, not a way to switch machines to work.
_Avoid_: migration, transfer
