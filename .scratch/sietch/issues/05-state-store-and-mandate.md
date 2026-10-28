# 05: Storage and state

**What to build:** Two primitives. **Storage**: a `StorageBackend` trait that only connects and disconnects; each specialization's connection is that backend's own interface (SQL for DuckDB, key-value for Valkey, KV buckets for NATS; NATS streams come with 14b). **State**: the runtime state as an object in memory, written through a channel by a single writer and read directly through an `Arc` of the current snapshot. State is not a service and has no transport; whether it becomes one is decided later. History, ledger and identity are not stored in the state: they stay primitives of their own (a future SessionService composes them with the state).

**Blocked by:** 01a (Daemon runtime kernel).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. Gate: `just check` green.

**Decided by Pedro (2026-10-27):** the mandate, the role, the fencing and how Pedro sees role and mandate (story 13) move to 14a: the mandate only exists once LeaseD does. Storage is its own crate, not part of state. New crates `sietch_storage` and `sietch_state`; dependencies `duckdb`, `redis` (for Valkey) and `async-nats`, one backend per commit, each with its contract test; `valkey-server` and `nats-server` come from the flake. The state is in memory only for now; which backend persists it comes with the reconciliation between daemons (14a). The KMS backend for secrets waits until Pedro names the provider.

- [x] `sietch_storage`: `StorageBackend` (connect, disconnect) and a typed error.
- [x] DuckDB backend (local file): its connection runs SQL.
- [x] Valkey backend: its connection gets, sets and deletes keys.
- [x] NATS backend: its connection opens JetStream KV buckets (get, put conditional on a revision, delete, watch).
- [x] `sietch_state`: the state object. Writes go through a channel to one writer, conditional on a version, with a typed conflict; reads take the current snapshot through an `Arc` and can wait for the next one.
- [x] Tests: each backend against its contract (DuckDB on a temporary file; Valkey and NATS against a local server, no other network); the state through its interface.
