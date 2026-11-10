# 22: Storage backends behind features

**What to build:** Each `sietch_storage` backend (`DuckDB`, Valkey, NATS) behind its own cargo feature, none on by default, so a crate that only needs the `StorageBackend` trait or the state's types does not build the clients. Only the daemon turns the features on. Motivation (Pedro, 2026-11-10): the GUI reuses the daemon's real types (`Approval`, `Rule`, ...) and must not link `duckdb`, `redis` or `async-nats` for it.

**Blocked by:** none.

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md` §9 (features are additive and named by capability). Gate: `just check` green and `nix flake check`.

- [x] `sietch_storage`: features `duckdb`, `valkey`, `nats`, no default; each backend module, its re-exports and its integration test (`required-features`) behind its feature; its optional dependencies only built with it.
- [x] `sietch_state`: feature `duckdb` (forwards to `sietch_storage/duckdb`) for `DuckDbDurable`; `Durable` and `InMemoryDurable` always available.
- [x] `sietch_daemon` is the only crate that enables them (`duckdb`, `valkey`, `nats`; `duckdb` on the state), so the daemon builds what it built before.
- [x] `cargo tree -p sietch_state -e normal` shows no `duckdb`, `redis` or `async-nats`.
