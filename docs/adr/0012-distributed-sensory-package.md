# Distributed Sensory Package: SenseHost on Proxy, SenseGateway on Leader, Dynamic Metering & Files API

Status: accepted (2026-11-29, Pedro)

## Context

Liet (FreeAgent) requires physical presence and multimodal perception—microphone/voice input, speaker/voice output, screen capture, and camera snapshot—without bloat, without coupling to local UI frameworks, and with strict token economics. The design must respect the following constraints:

1. **Hardware locality:** Audio input/output, screen, and camera hardware are on Pedro's Mac (a physical machine with macOS). Liet runs in the Leader daemon on GCP and must access that hardware over the network.
2. **Token accountability:** Every sensory action consumes tokens. There is no fixed token table or cost constant in code; measurements must be real, calibrated, and reconcilable against provider usage.
3. **Media isolation:** Bytes of raw media (audio/image/video) must never appear in the Session, history, context, or database. Media is uploaded directly to the provider's Files API, and only lightweight references (`MediaRef` with `file_uri`) are kept in the conversation.
4. **Lifecycle coupling:** Sensors are only active when Liet has an open session with a Proxy daemon running on Pedro's Mac.
5. **Token budget enforcement:** No media is uploaded or sent to the model provider unless the token cost is measured, within budget, and approved by guardrails.

The sensory system was previously sketched as in-process (v2), assuming everything runs together. This decision breaks that assumption due to Pedro's mandate: the hardware is on the Mac; the agent is on GCP; the network is the boundary.

## Decision

### D1: Distributed Topology (Leader + Proxy, Two Pontas)

The Sietch daemon **Leader** (GCP, where Liet lives) communicates with the Sietch daemon Proxy (Mac, where hardware lives) via a dedicated, authenticated gRPC channel (the "Sense channel", part of ticket 14).

- **Leader (GCP):** Runs the `SenseGateway`, guardrails, approvals, Metering Layer, Files API client, Ledger, and Session. The FreeAgent calls `SensoryActions` on the injected `Sensorium` (a composed object: Gateway + Guardrails + Approvals).
- **Proxy (Mac):** Runs the `SenseHost`. Hardware (CoreAudio, ScreenCaptureKit, AVFoundation, TCC) is touched only by the Host. The Host is passive until an `Attach` command arrives over the Sense channel from the Leader.

**Why two pontas in one crate:** The `SenseHost` and `SenseGateway` are both in `sietch_sense` because they share wire types (`WireMessage`) and the `SenseLink` trait, which defines the protocol neutrally. This allows them to be tested together in memory (`InMemoryLink`) without network, while the actual gRPC transport is mapped in `sietch_transport::sense`.

**Isolation and lifetime:**

- No raw media bytes leave the Sense channel (they are captured, transmitted, uploaded to the Files API, and deleted from the protocol).
- The Sense channel is opened by `Attach` (at session start) and closed by `Detach` (at session end or daemon failover), carrying `SenseSessionId` and `LeaseEpoch` for fencing.
- A "dead-man switch" on the Proxy: if no heartbeat from Leader for `leader_silence_timeout`, the Host closes hardware immediately (safety net for failover or daemon crash).

### D2: Two Crates with Clear Boundaries

**`sietch_sense` (new, platform-agnostic, ~85% of code)**

- Domain logic: types (`PcmFrame`, `Image`, `Utterance`, `MediaDescriptor`, `SenseTicket`), wire protocol (`WireMessage`), VAD pipeline, traits (`SensoryActions`, `SenseLink`, hardware adapters), both pontas (`SenseHost` on Proxy, `SenseGateway` on Leader).
- No unsafe, no `tonic`, no macOS-specific APIs, no `sietch_model` dependency, no `sietch_transport` dependency.
- Compiles and tests on Linux, no hardware nor platform-specific code in this crate.
- Dependencies: `sietch_common`, platform-agnostic libraries (`thiserror`, `rtrb`, `tokio` in tests only).

**`sietch_sense_macos` (new, platform-only, ~15% of code)**

- Adaptors for CoreAudio (via `cpal`), ScreenCaptureKit, AVFoundation, TCC (Mac privacy API).
- Only compiled on `cfg(target_os = "macos")` by the `sietch` binary (the GCP binary does not link it).
- Sole home of `unsafe`-warranting code; may override `unsafe_code = "forbid"` with documented `// SAFETY:` comments (CONVENTIONS §12).
- Exports a single factory function per adapter; called only at `SenseHost` startup.

**`sietch_transport` (extends existing)**

- New module `sense`: translates `sietch_sense::wire` ↔ protobuf; implements `SenseLink` over the gRPC server/client from ticket 14.

**`sietch_model` (extends existing)**

- New modules `metering` (Metering Layer) and `files` (Files API upload client and `MediaRef`).

**`sietch_daemon` (extends existing)**

- New module `sense`: composes the Leader's Sensorium (Gateway + Guardrails + Approvals + Metering Layer), and registers the Proxy's SenseHost on the gRPC server. Sections `[sense.host]`, `[sense.gateway]`, `[metering]` in config.

### D3: Zero Raw Media Bytes in Session; MediaRef Only

The session's `ContentPart` enum has no variant for raw audio/image/video bytes. All media is:

1. **Captured** by the Host (Proxy).
2. **Transmitted** over the Sense channel in small chunks (with overhead tracking: size, sha256, mime, descriptor).
3. **Uploaded to the Files API** (Leader) as the first stage of the Metering Layer: bytes are uploaded to the provider's Files API, which returns a `file_uri`, wrapped in a `MediaRef`.
4. **Persisted in Session** as `MediaRef` only: URI (`file_uri`), mime, descriptor, expiration, sha256.

**Consequences:**

- The Session is lightweight and privacy-respecting (no raw bytes at rest in the database).
- URIs are valid while the file is retained in the Files API (provider TTL); an expired URI becomes a marker in history.
- The runtime never touches raw media; it manipulates only descriptions and URI references.
- Once upload fails (quota, network, etc.), the media is discarded and never re-uploaded.

### D4: Metering Layer—Dynamic Counting, No Fixed Token Table

A new `MeteredProvider<P>` decorator wraps the real `ModelProvider` and is the **only** path from the FreeAgent to the model. The decorator:

1. **Uploads** media to the provider's Files API and replaces bytes with `MediaRef` (`file_uri`).
2. **Measures** tokens **before** sending: either via `count_tokens` (provider API with the exact payload, including URI), or via a **calibrated function** (learned from past reconciliations), or a **safety upper bound** (worst-case from governance limits).
3. **Reserves** budget: asks the `TokenBudget` trait if the measured tokens fit. If not, invokes `ReductionPolicy` to suggest cheaper alternatives (lower resolution, shorter duration, tighter region, etc.) and retries. Budget overflow ⇒ media is **deleted** from the Files API, nothing is sent.
4. **Sends** only after approval: the payload now contains only `MediaRef`s (no bytes).
5. **Reconciles** after response: compares measured vs. actual `usage_metadata` from the provider and learns the calibration coefficients.

**Why no fixed table:**

- Every provider, model, and release may price media differently.
- The calibration function adapts continuously, informed by real usage.
- The decorator structure (interface, not inheritance) ensures no code path bypasses metering.

### D5: Sense is a Registered Service in the Daemon Kernel (ADR 0011)

In strict accordance with Sietch architecture (ADR 0010 and ADR 0011), **every daemon capability is a Service registered in the Registry**. Sense is no exception and does not bypass the service kernel.

- **On the Leader:** `SenseGatewayService` is registered as a first-class Service in the Leader's Registry. It provides health checks, metrics, and manages the session-scoped `Sensorium` handles when active sessions connect.
- **On the Proxy:** `SenseHostService` is registered as a Service in the Proxy's Registry. It owns the hardware lifecycle, TCC status probes, and the listener for `Attach`/`Detach` from the Leader.
- **Exclusive hardware governance:** The service itself remains registered and healthy in the kernel. When a session opens, it claims the active hardware channel (`Attach`). If another session attempts concurrent capture, the service enforces the exclusivity invariant by returning `Busy`, without breaking the Service architecture.

## Consequences

### Positive

1. **Strict compliance with token budget:** No media leaves the Leader toward the model without measurement and budget approval. The Metering Layer is mandatory by design (type-enforced, not by convention).

2. **Privacy and storage efficiency:** Raw media bytes never persist; only references and descriptors exist in the database. Ephemeral media expires within the session; no long-term liability.

3. **Clear responsibility division:**
   - **Proxy (Mac):** Capture, encode, hardware access, TCC checks, ring buffer, VAD, framing, stream to Leader.
   - **Leader (GCP):** Ingestion, measurement, budget, approvals, session lifecycle, ledger.

4. **Offline testability:** `InMemoryLink` (with `FaultPlan`) and hardware fakes allow 100% of the Metering Layer and protocol to be tested without network, macOS, or provider APIs (via test doubles).

5. **Resilience to failover:** Fencing via `LeaseEpoch` (ADR 0009) prevents a stale Leader from resuming media after daemon restarts.

6. **Incremental measurement calibration:** The reconciler learns token cost from real usage; the system adapts to model/provider changes without code changes.

### Negative / Trade-offs

1. **Network latency on voice:** Audio is captured on the Mac, frames traverse the network, and the Leader processes them with RTT delay. Mitigations:
   - VAD and framing happen on the Mac (reduces bandwidth, enables local barge-in).
   - Jitter buffer on the Proxy side absorbs network jitter before audio output.
   - Local barge-in option: User's "speech detected" can interrupt the model without waiting for the Leader's `SpeechFlush` (D-26).
   - *Trade-off:* Latency is higher than in-process; network outage silences sensors.

2. **Codec decision deferred:** PCM s16le @ 24 kHz is the v1 wire format; Opus or other codecs require changes to `WireMessage` and necessitate golden files in test suite. The wire protocol is **versioned**, and incompatibility triggers `Detach`.

3. **Ingestion as a chokepoint:** Every media goes through Files API upload before measurement. If the API is slow or unavailable, sensor actions fail fast (with timeout). Files API from providers (Google, OpenAI) has quotas and network latencies.

4. **Budget reduction complexity:** When media exceeds budget, the `ReductionPolicy` must suggest alternatives. For screen captures, re-capturing with lower resolution on the Proxy is cheap; for audio, truncating the window or upsampling is lossy. For images from camera, only the stored copy exists (no re-capture); lossy reduction (downsampling) is in-Leader. The policy is pluggable (D-25); v1 offers basic heuristics.

5. **Calibration cold-start:** Without samples, the calibrated counter falls back to `UpperBound` (assumes worst-case tokens). The `count_tokens` API or empirical data is needed to bootstrap. A seed from documentation (avoided here per Pedro's choice) would warm up faster but couple the code to the provider.

6. **TCC and permissions are asynchronous:** macOS TCC prompts are modal and may time out. The Host returns `PermissionNotDetermined` or `PermissionDenied` (never blocks waiting for a prompt); the runtime informs Liet, and the user must run `sietch sense grant <sensor>` on the Mac. There is no way for the Leader to "ask for permission" directly.

7. **One Proxy per session:** No multi-machine sensory input in v1. The design permits extension (D-16), but the current `Attach` verb ties one `SenseSessionId` to one Host. Multi-sensor fusion is the next phase.

## Compliance

This decision respects the Sietch principles from CONVENTIONS and DESIGN:

- **Dependency graph:** `sietch_sense ← sietch_sense_macos` (platform adapts domain); `sietch_sense` does not depend on `sietch_model` or `sietch_transport` (ports before adapters). `sietch_transport::sense` is a bridge.
- **Naming:** New crates are `sietch_sense` and `sietch_sense_macos` (§1, CONVENTIONS). No per-sensor crates; Host and Gateway share the domain.
- **Error handling:** `SenseError` (thiserror), `MeterError` (thiserror), `LinkError` (thiserror), no `String` errors, no panics in libs.
- **Concurrency:** Tokio only in tests and binaries; domain is async-agnostic. Real-time callbacks (CoreAudio) use atomic counters and lock-free ring buffers (`rtrb`), never `std::sync::Mutex`. Actors in `JoinSet` with `CancellationToken`.
- **Testing:** 100% of Metering Layer and protocol logic is deterministic in `just check`: no FS/network, relclock injectied, fakes for hardware and Files API, `InMemoryLink` with fault injection (D-21).
- **Config:** Typed config, validated at daemon startup; no `hardcoded` values (token costs, timeouts moved to config or calibration).
- **Logging:** Structured `tracing`, no `println!`. Media bytes and URIs never logged; only metadata (sensor, duration, dimensions, decision, tokens, error codes).
- **Gatekeeping:** Guardrails checked on Leader before dispatch to Proxy; Proxy checks TCC and hardware availability. Token budget is enforced by `MeteredProvider` (middleware, unavoidable by design).

## Sequence of Decisions (for trace and follow-up)

- **D-02:** Where does the composed `Sensorium` live? → Module `sense` of `sietch_daemon`; `SenseGateway` and `SenseHost` stay in `sietch_sense` (domain).
- **D-03:** May `sietch_sense_macos` override `unsafe_code = "forbid"`? → Yes, with documented `// SAFETY:` per call site (only macOS adapter).
- **D-04:** Topology choice (distributed or in-process)? → **Distributed (Leader + Proxy)**, this ADR. Fully remote sensors only come if credible. Hardware on Mac is non-negotiable.
- **D-06:** Acoustic environment assumption? → v1 assumes fones (no AEC, no VoiceProcessingIO). Mic and speaker are wired; ambient noise is user's problem.
- **D-07:** Audio capture library? → `cpal` over CoreAudio (abstracts `AudioToolbox`, avoids `unsafe` boilerplate). WebAudio on Linux is faked; future FFI to real RT library is decision D-07b.
- **D-08:** Does `sietch_common::Clock` support `advance` for deterministic tests? → To be verified in Phase 1; if no, add it or alias `tokio::time::MockClock`.
- **D-09:** Screen capture on macOS 14+? → ScreenCaptureKit (replace deprecated APIs). Nix build to be updated; R-02.
- **D-10:** Linux/Windows Proxy? → Not v1. Adaptors return `Unsupported`; only compiles. Real support is D-10b.
- **D-11:** Dependence on new test libraries (e.g., `tokio::sync::Notify` mock)? → To be approved per Sietch review.
- **D-12:** Documentation language? → English for code/ADRs; Portuguese for this design doc (per Pedro's request, v3 intro). Plans stay English in ADRs.
- **D-15:** Seed for calibrated token counter (known provider data vs. cold-start)?  → Deferred to Phase 3; no embedded seed in v1 (per Pedro's direction, §7.1). Phase 1 implements the framework; Phase 3 makes the policy decision.
- **D-16:** Multiple Proxies (sensors from different machines in one session)? → Out of v1; design permits by extending `Attach`; see Scope §1.2.
- **D-17:** Where does the composed `TokenBudget` live (Ledger vs. `sietch_model`)? → In `sietch_daemon::sense`, over the Ledger; trait in `sietch_model` (same as Approvals, D-02).
- **D-18, D-21, D-22, D-24, D-25, D-26:** (Sub-decisions detailed in plan, not re-stated here; see `plano-implementacao-sensorial.md` for record.)

## References

- ADR 0001: Unique agents; other daemons are proxies; failover is not migration.
- ADR 0008: Single principal, lease, and mandate.
- ADR 0009: Lease service arbitrated by NATS.
- ADR 0011: The daemon is a runtime kernel; the services register in it.
- Ticket 14: `sietch_transport` gRPC and authentication (`Auth` trait).
- `plano-implementacao-sensorial.md`: Full design of Phase 0 (Portuguese).
- CONVENTIONS.md: Crate layout, error handling, concurrency, config, testing, logging.
- DESIGN.md: Architecture principles (Liet, Lease, Session, Ledger, Guardrails).
