# 16: History search

**What to build:** The free agent finds what any agent did in any session. For this it uses a search capability from the catalog, backed by `HistoryReader`. The context receives only what the search found.

**Blocked by:** 09 (Catalog and profile).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Trait `HistoryReader`, with an adapter for the local log and one for ghola.
- [ ] A history search capability registered in the catalog.
- [ ] The free agent searches sessions of all agents; another agent's diary never appears.
- [ ] Results go at the end of the context.
- [ ] Tests for the History module (reading) through its interface.
