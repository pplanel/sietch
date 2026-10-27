# Research: cargo-tarpaulin for coverage in CI

Date: 2026-10-27. Sources: cargo-tarpaulin README (`xd009642/tarpaulin`,
`develop` branch, matches installed v0.37.5) and crane API docs
(`ipetkov/crane`, `master`). All claims cite the primary source.

## Context (this repo)

- CI runs `nix flake check -L` on a self-hosted **Mac ARM** runner
  (`sietch-builder`). Checks are crane derivations: `workspace-clippy`,
  `workspace-fmt`, `workspace-nextest`, `workspace-hakari` (flake.nix).
- A `tarpaulin-report.html` already exists at repo root, generated locally
  on 2026-10-27 10:24 with tarpaulin 0.37.5 — coverage works on this machine.

## Findings

### 1. Platform / engine
- Default backend is **Ptrace**, which only works on **x86_64 Linux**
  (README l.19-20).
- On **Mac and Windows the default is LLVM coverage instrumentation**
  (README l.21). `--engine {Auto,Ptrace,Llvm}` (l.102).
- => On `sietch-builder` (aarch64-darwin) tarpaulin auto-selects LLVM. No
  Linux container needed. Proven by the local report.

### 2. Integration path (nix-native, preferred)
- crane provides `craneLib.cargoTarpaulin :: set -> drv` (crane API l.764).
  - Reuses `cargoArtifacts` like the other checks.
  - Auto-appends `cargo-tarpaulin` as a native build input (crane API l.796) —
    no reliance on the ad-hoc `~/.cargo/bin/cargo-tarpaulin`.
  - Defaults: `cargoTarpaulinExtraArgs = "--skip-clean --out xml --output-dir
    $out"`, `--profile release`, `doNotLinkInheritedArtifacts = true`
    (crane API l.773-792).
- This matches CONVENTIONS: "CI mirrors `nix flake check`" and "toolchain
  comes from the flake". Alternative — a raw `cargo tarpaulin` step in
  ci.yml — is simpler but off-nix and not mirrored by the flake check.

### 3. Cost model (affects the design)
- Tarpaulin runs its **own `cargo test`** harness; it does **not** use
  nextest. `--command` only supports `test`/`build` (README l.104).
- It changes `RUSTFLAGS` to instrument, so test binaries **recompile**
  separately from the normal build (README §Recompilation, l.355-365). This
  is effectively a second full compile+run on top of `workspace-nextest`.
- Recommendation: do **not** make coverage a blocking per-PR gate. Run it as
  a separate check (main-only or non-blocking) to avoid ~doubling CI time.

### 4. Efficiency knobs (README)
- `--skip-clean` — first step against needless recompilation (l.358-361);
  crane sets it by default.
- `--target-dir <DIR>` — separate coverage build from dev build (l.94, l.365).
- `--workspace --all-features`, `-t/--timeout <SECONDS>` (default 60s, l.85).
- `--fail-under <PCT>` — non-zero exit below threshold, for a gate (l.71).
- `-o/--out Html Lcov Xml`, `--output-dir` (l.101-103).
- `--exclude-files <glob>` / `-e <pkg>` to drop `my-workspace-hack`,
  `test_support`, and bins from the numbers (l.82-83).
- Config file: `tarpaulin.toml` / `.tarpaulin.toml` at the manifest or repo
  root, auto-picked unless `--ignore-config`; `[report]` is a reserved
  section for output options (README §Config file). Keeps flags declarative.
  Note: `.scratch/` and docs are now CI-ignored (PR #9); a root `.toml` is not.

### 5. Caveat — LLVM engine nuances
- Results differ from ptrace; generics/inline can inflate coverage (README
  §"Nuances with LLVM Coverage", l.121-135). Good as a trend; don't treat the
  percentage as exact.

## Codecov (chosen report target)

Sources: `codecov/codecov-action` README (`main`), 2026-10-27.

- Private repo => upload **requires auth**; tokenless only for forks of public
  repos (README l.49).
- **Auth, two ways:**
  - Token: `CODECOV_TOKEN` as a GitHub Actions secret, `token: ${{ secrets.
    CODECOV_TOKEN }}` (README l.66, l.88).
  - **OIDC (preferred here):** `use_oidc: true` + job `permissions: id-token:
    write`, no long-lived secret (README l.113-127). Fits the repo's
    `permissions: {}` posture. Works on self-hosted runners.
- **Action version:** v5 (or v7, which only bumps the wrapper). Pin to a commit
  SHA, consistent with `actions/checkout@v7` + `persist-credentials: false`.
- **Self-hosted Mac caveat:** the action fetches the Codecov CLI from
  cli.codecov.io and runs it (PGP-verified). On a persistent runner use
  `cleanup: true` (download to temp, clean up — README l.140). `os` input can
  override OS detection if aarch64-darwin misdetects.
- **Format:** tarpaulin `--out Lcov` -> `lcov.info`; point `files:` at it.
  Cobertura XML also supported.
- **nix -> file bridge:** crane `cargoTarpaulin` writes the report into the nix
  store (`$out`); `nix flake check` won't expose it. Make a `packages.coverage`
  derivation, `nix build .#coverage`, then upload `result/lcov.info`.
- **Governance (`codecov.yml` at root):**
  - `coverage.status.project.informational: true` -> non-blocking initially.
  - `ignore:` for `crates/my-workspace-hack`, `crates/test_support`, bins,
    `tests/`.
  - raise patch/project targets later.
- **Account setup (Pedro):** log in to codecov.io with GitHub; install/authorize
  the Codecov GitHub App on `pplanel/sietch`; activate the repo; the repo page
  has the upload token (only needed if not using OIDC).

## Open decisions for Pedro
1. Nix-native crane check vs raw ci.yml step. (Recommend: crane.)
2. Blocking gate (`--fail-under`) or report-only? (Recommend: report-only /
   non-blocking first, given the extra compile.)
3. Per-PR or main-only?
4. ~~Where does the report go~~ -> **Codecov** (decided 2026-10-27). OIDC vs
   token? (Recommend OIDC.) The root `tarpaulin-report.html` should be
   gitignored.
