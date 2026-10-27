# Rust conventions rustfmt and clippy do not enforce

Full spec in `CONVENTIONS.md`; this lists only what the tools miss.

- **Crate first (§2).** Dependencies point downward: `common → domain → server`. Pick the crate before writing; never add an upward or cyclic edge. New crates only where a real boundary exists (§1).
- **External dependencies are traits.** Storage ex.: (SQLite is an implementation, not a design decision), `SecretsProvider`. Business logic depends on the trait, never on `rusqlite`, `rig` or a client.
- **Types (§5).** One newtype ID per entity. Validate at construction, then trust the type. Enums for closed sets. No `serde_json::Value` or `HashMap<String, String>` in logic.
- **Errors (§6).** `thiserror` in libraries, one enum per crate or module, variants a caller can act on, context added when an error crosses a crate. No `String` errors. Never swallow an error; a fallback is logged.
- **Modules (§3).** `foo.rs` + `foo/`, never `mod.rs`. `lib.rs` declares modules and re-exports the public API. Files named after the domain concept.
- **Async (§7).** I/O at the edges, domain mostly sync and pure. No blocking in async, no std mutex guard across `.await`, no global mutable state.
- **Config (§8).** One typed config struct, read once in the binary; env vars only in the config module. Missing required config is a startup error. Secrets never in `Debug` or logs.
- **Visibility (§11).** Private by default, then `pub(crate)`. Public items in libraries get a doc comment: what it does and when it fails.
- **Tests (§13).** Tests come with every change; a bug-fix test fails without the fix. Deterministic, injected clock, no real network. Assert on behavior through the public API.
- **Dependencies (§14).** Declared once in `[workspace.dependencies]`, used as `dep = { workspace = true }`, each with a one-line reason, then `cargo hakari generate`. Use the `add-dependency` skill.
- **Change size (§16).** Smallest useful change. Mirror existing patterns; a new pattern needs a one-line justification. No dead code, no speculative abstraction, no unrelated churn.
