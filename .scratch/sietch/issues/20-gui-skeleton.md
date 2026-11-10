# 20: GUI skeleton

**What to build:** The `sietch_gui` crate: one crate for the desktop harness and dashboard (GPUI through `gpui-kit`), each part a module. This ticket only opens a window with the ShiftCompute theme, to prove the build (macOS, Metal, `just check`, and whether `nix flake check` still passes). Backend is mocked from the next ticket on; the contract for the daemon comes out of that mock.

**Blocked by:** none.

**Status:** in-progress

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. Pedro approved the crate `sietch_gui` and the dependency `gpui-kit` on 2026-11-10 (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] Crate `sietch_gui` (lib + bin `sietch-gui`), registered in `fileSetForCrate` and the workspace-hack.
- [x] `gpui-kit` declared once in `[workspace.dependencies]`, with its reason.
- [x] `theme` module: the ShiftCompute tokens (`tokens.json` copied into the crate) as a typed `Palette` for the dark and light themes; a test fails if the Rust values drift from the JSON.
- [ ] The binary opens a window painted with the theme (ground, ink, and a swatch row of the tokens). It builds and runs without error (a failure to open the window logs and exits; it stayed up); the painted result is not yet seen by eye: Pedro to confirm.
- [x] Whether `nix flake check` builds the crate is recorded here: it does. `nix flake check` passes (clippy, nextest, hakari, fmt, sietch) with `tokens.json` added to `embeddedFiles` in `flake.nix` (crane's Cargo-only filter dropped it from the sandbox). The first run failed on a binary-cache timeout (network), unrelated to the crate. GPUI needs no Xcode inside the sandbox.
