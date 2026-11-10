# 21: GUI client module (mocked backend)

**What to build:** The `client` module of `sietch_gui`: the trait `Client` (what the GUI asks of a sietch daemon), the wire types it exchanges, and `MockClient`, an in-memory backend with scripted scenarios. The GUI is built against the mock; the daemon API the mock stands for is later written down as the contract (`CONTRACT.md`) for Pedro to implement. `HttpClient` is not part of this ticket.

**Blocked by:** 20 (GUI skeleton).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. The module imports nothing from `gpui`, so it can become a crate when Pedro decides. Wire names follow `GLOSSARY.md`. Each type is marked in its doc as `existing` (already served by the daemon) or `proposed` (new; ticket or story that motivates it). Gate: `just check` green.

First slice (what the Health, Sessions, Chat and Approvals screens need; the rest of the contract grows with its screen):

- [x] Trait `Client`: `health`, `sessions`, `open_session`, `turn` (a stream), `end_session`, `approvals`, `answer`.
- [x] `ClientError`: variants a screen can act on (unauthenticated, forbidden, not found, conflict, gone, invalid, unavailable, protocol).
- [x] The daemon's own types are reused, never redeclared (Pedro, 2026-11-10): `AgentId`, `SessionId`, `Timestamp`, `Opener`, `Stage` and `ToolCall` from `sietch_common`; `Rule`, `Effect`, `ProjectRule` and `ActionKind` from `sietch_guardrails`; `Approval`, `ApprovalId`, `Kind` and `Status` from `sietch_approvals`; `CallRecord` from `sietch_observability`. What the daemon has no public type for (it builds the body with a private struct or `json!`) is the body made public, marked `existing` or `proposed` in its doc: `Health`, `SessionView`, `OpenSession`, `EndedSession`, `Answer`, `Answered`, `GuardrailsView`, `TurnEvent` and `Outcome`; `ApprovalView` wraps the daemon's `Approval` with the proposed `session` and `call`, and `AgentRule` is proposed. A test per type fixes its JSON shape, including that what the daemon serves today still reads back.
- [x] `MockClient`: seeded demo data; scripted turns; a turn blocks on an approval until `answer` is called; a second turn on a running session is a conflict; unserved agents are not found.
- [x] Tests through the `Client` interface: session validation, a full turn, the approval flow approved and refused, answering twice.
- [x] Persistent approvals (Pedro, 2026-11-10): `Answer.persistent` approves and adds an `allow` rule to the guardrails state, tied to the agent that asked (`AgentRule { agent, rule, approval }`, beside `ProjectRule`, leaving the daemon's `Rule` as it is). `answer` returns the rule (`Answered`); `Client::guardrails` lists base, project and agent rules. Only the approval of an action with an agent can be persistent; a persistent refusal is invalid and changes nothing. Open for Pedro: a command rule matches the text the command starts with, as the daemon's rules do, so "persistent" is wider than the one command approved.
- [x] The client depends on no storage backend, no `rig` and no `axum`: `cargo tree -p sietch_gui` shows none (tickets 22 and 23).
