# 17: sietch_sense domain, sensory traits, ring buffers and fakes

**What to build:** The `sietch_sense` library crate: pure domain, platform-agnostic, no OS/macOS code. It defines the neutral media types and newtypes, the sensory traits (`SensoryActions`, `AudioSource`, `AudioSink`, `ScreenCapture`, `CameraCapture`, `SensePermissions`), a lock-free in-memory SPSC ring buffer for real-time audio callbacks, a lightweight energy-based VAD, the wire protocol types between the SenseGateway (Leader) and the SenseHost (Proxy), and deterministic in-memory fakes so the crate reaches full coverage without touching hardware. Hardware, gRPC mapping, Guardrails and the Metering Layer are out of scope (later phases).

**Blocked by:** ADR 0012 (Distributed Sensory Package).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. New crate under §17: register it in `flake.nix` (`fileSetForCrate`) and in the workspace `Cargo.toml`; `[lints] workspace = true`, `my-workspace-hack` (`cargo hakari generate`), `just bootstrap`. Approved dependencies: `rtrb`, `rubato`, `bytes` (each in `[workspace.dependencies]` with a comment). No `unwrap`/`expect`/`panic!` in the lib; `thiserror` errors; no `unsafe`. The crate respects the services kernel (ADR 0011): it is a library, not a Registry service. Gate: `just check` green.

Crate boundaries: depends on `sietch_common` only (plus the approved deps). `MediaDescriptor` (neutral, no token cost, no bytes) lives in `sietch_common`. No tokio-net, axum, tonic, `sietch_model` or macOS crates in `cargo tree`. Time is always an injected `Clock` or a sample count, never wall clock. No sleeps in tests.

## Module specification

- `types`: newtypes validated at construction: `SampleRate` (`NonZeroU32`, bounded), `StreamId`, `CaptureId`, `SenseSessionId`, `LeaseEpoch` (if not already in `sietch_common`, reuse it), `SenseTicket` (capture id + sensor + injected-clock instant + session id); enum `Sensor { Microphone, Speaker, Screen, Camera }`; `PermissionStatus`; `PcmFrame`, `Image`, `Utterance`, `Sensed<T>` (value + `MediaDescriptor` + ticket); request types (`ListenRequest`, `StreamRequest`, `ScreenRequest`, `CameraRequest`, `SpeechRequest`); `SenseError` (`thiserror`): `PermissionDenied`, `PermissionNotDetermined`, `ApprovalDenied`, `DeviceUnavailable`, `DeviceChanged`, `Busy`, `Unsupported`, `Timeout`, `InvalidRequest`, `NoSenseSource`, `ProxyUnavailable`, `LinkLost`, `Protocol`, `Platform`. Manual `Debug` for data-bearing types (never samples or bytes).
- `traits`: dyn-compatible traits (`BoxFuture`, as in `ModelProvider`): `SensoryActions` (`listen`, `hear_stream`, `screen_snapshot`, `camera_snapshot`, `open_speech`), `AudioSource`, `AudioSink`, `ScreenCapture`, `CameraCapture`, `SensePermissions` (sync `status`, async `request`), `SenseLink` (`send`/`recv` of `WireMessage`, typed `LinkError`). Hardware traits are internal to the Host side; the Leader never sees them.
- `ring`: SPSC ring over `rtrb`, pre-allocated outside the callback; the producer write path does not allocate, lock, log or await. Overrun drops the block and bumps an atomic counter; an empty consumer read fills silence and bumps the underrun counter; flush via atomic epoch. Counters exposed as a read-only snapshot. `pump_once` step function: native-rate multichannel to mono, `rubato` resample to the configured rate, framing into 20 ms frames, VAD, contiguous `pts_samples`; bounded `try_send` output, drop-newest and count when full.
- `vad`: `Vad` trait plus an energy implementation: `push(&mut self, &PcmFrame) -> Option<VadEvent>` (`SpeechStart{at_sample}` / `SpeechEnd{at_sample}`); RMS in dBFS, adaptive noise floor (EMA), hysteresis, `onset_frames`, `hangover`, `min_speech`; all parameters come from a validated config struct, none hardcoded in logic; time measured in samples only.
- `wire`: `WireMessage` and typed messages per the Sense channel spec (`Hello`, `Welcome`, `Heartbeat`, `StartMic`/`StopMic`, `AudioFrame`, `Vad`, `Capture`, `MediaBegin`/`MediaChunk`, `CaptureError`, `OpenSpeech`/`SpeechChunk`/`SpeechFlush`/`SpeechFinish`, `SpeechCredit`/`SpeechStats`, `PermissionChanged`/`DeviceEvent`, `Detach`), envelope `{channel, seq}`, `proto_version`, negotiated limits (`max_frame_bytes`, chunk size, `max_media_bytes`), validation returning typed errors, `sha256`/`size` carried as data (hashing is done by the consumer, not here). Pure Rust, no protobuf.
- `in_memory`: deterministic fakes: `InMemoryAudioSource` (scripted PCM through the same ring write function), `InMemoryAudioSink` (captures output, can force underrun), `InMemoryScreenCapture`, `InMemoryCameraCapture` (scripted images or errors), `InMemoryPermissions`, and a minimal in-memory `SenseLink` pair (no `FaultPlan`; that is phase 3).
- `lib.rs` only declares modules and re-exports; no `mod.rs`.

## Acceptance criteria

- [ ] Crate `sietch_sense` created, in the workspace `Cargo.toml`, `flake.nix` (`fileSetForCrate`), hakari-generated; `rtrb`, `rubato`, `bytes` added to `[workspace.dependencies]` with comments; no other new dependency.
- [ ] Synthetic 48 kHz stereo input yields mono 24 kHz frames of 480 samples with contiguous `pts_samples`.
- [ ] Full ring increments `overruns` without blocking; an empty output ring increments `underruns` and fills silence; both counters observable.
- [ ] `flush` empties the output and playback resumes in order.
- [ ] Producer write path performs zero allocations (test with a counting `#[global_allocator]`, isolated test binary).
- [ ] VAD: silence yields no event; 1 s tone yields `SpeechStart`/`SpeechEnd` at the expected `at_sample`; noise below the floor yields none; hangover respected; deterministic across runs.
- [ ] `MediaDescriptor` is correct for `Utterance` (duration = samples / sample_rate) and `Image` (dimensions).
- [ ] `Debug` of `PcmFrame`, `Image`, `Utterance` and every data-bearing `wire` message contains no samples or bytes.
- [ ] `wire` validation rejects, with typed errors: incompatible `proto_version`, frame/chunk/media above negotiated limits, non-monotonic `seq`, mismatched `size`.
- [ ] Newtypes reject invalid values at construction (`SampleRate` out of range, zero limits).
- [ ] Fakes drive every trait through its interface; each `SenseError` variant is produced by at least one test; no `sleep`, no network, no hardware.
- [ ] `cargo tree -p sietch_sense`: no tokio-net, axum, tonic, `sietch_model`, or macOS crates.
- [ ] No `unwrap`/`expect`/`panic!`/`let _ =` on fallible calls outside tests; `unsafe_code = "forbid"` holds.
- [ ] `just check` green, output pasted in the PR.
