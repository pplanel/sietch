# 03: Identity writes that never corrupt

**What to build:** The agent writes to its diary with an asynchronous tool that runs outside the session context. An entry without evidence is not written. Every change to the self or the diary goes into a buffer, is saved as a next version, and is then applied in a transaction. If applying it fails, it rolls back, the next version is kept, and the case becomes an operational error. Pedro can roll the self back to an earlier version, and the agent searches its diary on demand (ADR 0005).

**Blocked by:** 02 (The agent is who it is).

**Status:** done

**Decided while building, without Pedro (2026-10-27, to review):** versions are kept beside each part (`<part>.versions/<n>.age`), sealed like the part; an identity from before versions keeps its current text as version 1 on its first change. The evidence gate refuses an entry whose evidence is blank, and the entry keeps its evidence. The diary is searched by entries holding every word of the query, latest first. The diary tools (`write_diary`, `search_diary`) join the fixed tool list; the guardrails do not judge them, since they are the agent's own identity, not an action on a machine. "Through the API" is the CLI (`sietch self-versions`, `sietch self-rollback`), the admin path the identity already uses. The operational error of a failed apply is logged and returned; there is no operational log yet. Self evolution writes the self through `Identity::write_core`.

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] Diary write tool, asynchronous; the result does not come back into the conversation.
- [x] The evidence gate refuses an entry without evidence.
- [x] A single writer per agent; concurrent writes are serialized.
- [x] Next version, then transaction; if the transaction fails, rollback, next version kept, and an operational error recorded.
- [x] The evolution history of the self is never deleted; rolling the self back to a chosen version works through the API.
- [x] On-demand diary search; what is found goes at the end of the context.
- [x] Tests for the Identity module covering transaction failure, concurrency and rollback.
