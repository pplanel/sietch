# 01: Free agent query, end to end

**What to build:** Pedro starts a sietch daemon (`in_a_diet` serves only as a reference, ADR 0007) and makes an authenticated HTTP query. The response streams back from the model. Every query is written to the local history log, and every model call records tokens, cache and cost, plus the summarized reasoning. Still no identity and no tools.

**Blocked by:** None (can start immediately).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] The first crates of the workspace, each on a real boundary (CONVENTIONS §1), registered per §17; `rig` appears only behind `ModelProvider`.
- [x] The daemon starts and serves HTTP.
- [x] Trait `Auth`, with a token adapter and an in-memory one; an unauthenticated call is refused.
- [x] Trait `ModelProvider`, with an Anthropic adapter and a scripted fake for tests.
- [x] The query response is streamed.
- [x] Trait `HistoryWriter`, with the local log as the default adapter; query and response are written.
- [x] Observability: per call, input and output tokens, cache reads and writes, cost and summarized reasoning, all recorded.
- [x] Tests per module, through each one's interface (API, Auth, Model, History, Observability), with in-memory adapters.
