# sietch

The body: a runtime of its own where Liet, Duncan and Thufir live outside any harness.

The three agents are unique, never duplicated, and not tied to any machine. One daemon at a time is
the **principal** and acts on the whole runtime: free agents, sessions, the agent loop, tools,
guardrails, events and the approval queue. The other daemons are **followers**: they run the same services,
give access to their machine's local system and stand by to take over if the principal goes down.

## Status

Designed, not yet built. The design was settled on 2026-10-27; the workspace holds no code yet, only
the generated `my-workspace-hack`. Implementation follows the tickets in `.scratch/sietch/issues/`.

## Design

| Document | Contents |
|---|---|
| [`DESIGN.md`](DESIGN.md) | Architecture, modules and communication flows (with diagrams) |
| [`GLOSSARY.md`](GLOSSARY.md) | The project's vocabulary |
| [`docs/adr/`](docs/adr/) | Decisions that are hard to reverse |
| [`.scratch/sietch/spec.md`](.scratch/sietch/spec.md) | v1 spec |
| [`.scratch/sietch/issues/`](.scratch/sietch/issues/) | v1 tickets, numbered blockers-first |

In short:
- **Identity** (self and diary) lives in its own storage, encrypted with the agent's key, which comes
  from a `SecretStorage`. Every write is versioned and transactional (ADR 0002, 0005).
- **Context**: the tool list sent to the model never changes. Capabilities come from a catalog
  through two meta-tools, so the prompt cache survives (ADR 0003). The free agent starts a fresh
  context for every query or event (ADR 0006).
- **Guardrails** are single and managed by Pedro. Each daemon keeps a local replica, and every
  project rule needs his approval (ADR 0004).
- **Failover**: a lease plus a mandate number on every write, so an agent never writes from two
  places (ADR 0008).

## Development

The toolchain comes from the Nix flake, loaded by `direnv`:

```bash
direnv allow
just check        # fmt + clippy (nightly), nextest, hakari: the local gate
just check-nix    # the same gate, hermetic, as CI runs it
just --list       # everything else
```

`fmt` and `clippy` run on nightly; build and tests run on stable. How code is laid out, named,
tested and committed is in [`CONVENTIONS.md`](CONVENTIONS.md). Commits follow Conventional Commits,
enforced by cocogitto.

## License

Closed.
