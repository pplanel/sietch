# 06: Approval queue

**What to build:** When the guardrails answer "ask", the action waits in an approval queue kept in runtime state. Pedro is alerted by a notification and answers over HTTP, from any client. Meanwhile, the agent can keep working on something else.

**Blocked by:** 04 (Base tools under guardrails), 05 (State store and mandate).

**Status:** done

**Decided while building, without Pedro (2026-10-27, to review):** the runtime state becomes durable through a `Durable` trait (in-memory and `DuckDB` adapters; the daemon keeps it in `<data_dir>/state.duckdb`); every write is kept before it is seen, and for now everything in the state is durable. The queue is a crate, `sietch_approvals`, under `approvals/<uuid>`. Whoever asks waits for the answer, up to the config's `approval_timeout_secs` (15 minutes by default); without an answer in time the call is refused and the approval stays in the queue. "The agent can go on with something else" holds across queries and sessions, which keep running while one tool call waits; within one turn the calls run in order, since a later one may depend on an earlier one (from the review: running them together raced dependent calls). An action approval nobody waits for any more (its asker timed out, or the daemon restarted) expires, and answering it is refused (410), so a yes never silently runs nothing; project rules never expire. An approval shows the action (tool and path, or the shell command and its directory), never a file's content. The terminal notifier writes one line to the daemon's standard error. Answers go through the Approvals service: `GET /approvals`, `POST /approvals/{id}` with `{"approve", "reason"}`.

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] An "ask" action enters the queue and does not run until the decision.
- [x] The queue lives in runtime state and survives a restart.
- [x] Trait `Notifier`, with a terminal adapter and an in-memory one; Pedro is alerted when an item enters.
- [x] List and answer approvals over HTTP; yes runs the action, no returns the refusal to the agent.
- [x] While the action waits, the agent can go on with something else.
- [x] Tests for the Approvals module through its interface.
