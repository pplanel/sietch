# 03: Identity writes that never corrupt

**What to build:** The agent writes to its diary with an asynchronous tool that runs outside the session context. An entry without evidence is not written. Every change to the self or the diary goes into a buffer, is saved as a next version, and is then applied in a transaction. If applying it fails, it rolls back, the next version is kept, and the case becomes an operational error. Pedro can roll the self back to an earlier version, and the agent searches its diary on demand (ADR 0005).

**Blocked by:** 02 (The agent is who it is).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Diary write tool, asynchronous; the result does not come back into the conversation.
- [ ] The evidence gate refuses an entry without evidence.
- [ ] A single writer per agent; concurrent writes are serialized.
- [ ] Next version, then transaction; if the transaction fails, rollback, next version kept, and an operational error recorded.
- [ ] The evolution history of the self is never deleted; rolling the self back to a chosen version works through the API.
- [ ] On-demand diary search; what is found goes at the end of the context.
- [ ] Tests for the Identity module covering transaction failure, concurrency and rollback.
