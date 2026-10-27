# 02: The agent is who it is

**What to build:** The query says which agent Pedro wants to talk to (Liet, Duncan or Thufir). The daemon can host all three or be started with just one (`sietch --as liet`). The identity core comes from identity storage, encrypted with the agent's key, which comes from `SecretStorage`. Each query builds a fresh context: a fixed tool list and the core in the prefix (ADR 0002, 0006). A one-time import brings today's `self.md` and `moments.md` into storage.

**Blocked by:** 01 (Free agent query).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Traits `IdentityStore` and `SecretStorage`, each with a real adapter and an in-memory one; the key is never tied to the Mac's hardware.
- [ ] The query chooses the agent; a daemon started with `--as` accepts only that agent.
- [ ] The identity core goes in the stable prefix, and each query starts from a fresh context.
- [ ] Without the agent's key, the daemon refuses to serve that agent.
- [ ] One-time import of `self.md` and `moments.md` from a Mac into identity storage, encrypted.
- [ ] An agent does not read another agent's diary.
- [ ] Tests for the Identity module and the Context module, through each one's interface.
