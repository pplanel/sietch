# 09: Catalog and profile

**What to build:** A single catalog service holds the capabilities and the profiles (`agent.md`). Whoever opens a session chooses a profile, and the profile filters the catalog the agent sees. To use capabilities, the agent has the meta-tools `search_tools` and `call_tool`, and the tool list sent to the model is the same under any profile (ADR 0003).

**Blocked by:** 08 (Session with an objective).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] The catalog service, with capabilities (tools, skills, subagents) and profiles (`agent.md`).
- [ ] Meta-tools `search_tools` and `call_tool` in the fixed list.
- [ ] The tool list sent to the model is identical between two different profiles (verified in a test).
- [ ] The profile declared when opening the session filters what `search_tools` returns.
- [ ] The definition found goes in as a result, at the end of the context.
- [ ] Tests for the Capabilities module and the catalog client through their interface.
