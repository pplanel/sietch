# 24: GUI shell, screen registry and the health screen

**What to build:** The `shell` module's layout (a sidebar that lists the screens, the active screen beside it), the `screen` module (`ScreenRegistry`: a new screen is one module that registers an entry), and the first screen, `health`, which reads `Client::health` and shows each service's status and reason. It proves the seam every later screen (chat, sessions, approvals, state) plugs into.

**Blocked by:** 20, 21.

**Status:** in-progress

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. No new crate and no new dependency. Gate: `just check` green.

- [x] `screen` module: `ScreenId`, `ScreenEntry` (id, title, a build function), `ScreenRegistry` that keeps registration order and refuses a duplicate id with a typed error.
- [x] The theme is a GPUI global, so a screen reads the palette without it being passed down.
- [x] `shell` renders the sidebar (one row per registered screen, the active one marked) and the active screen; clicking a row switches screens; each screen is built once, on first use.
- [x] `screens::health`: loads `Client::health` when built and on a refresh, and shows loading, the failure, or the services with their status and reason. `down` uses `danger-text` beside the word; no green.
- [x] The binary registers `health` and runs against `MockClient::demo`.
- [x] Tests: the registry (order, duplicate, lookup) and the health view model (rows, worst-first summary, failure text), without a window.
- [x] Visuals redesigned on the design system (type scale, spacing and focus helpers in `theme::scale` and `ui`, the embedded fonts, a working dark/light toggle); checked by compiling, unit tests on the scales and a 8 s run with no error logged, not by screenshot (screen capture was blocked).
- [ ] The painted result is not yet seen by eye (the binary stayed up for 6 s with no error logged): Pedro to confirm.
- [x] Rebuilt on the kit: one bridge sets the design system's colours, radii and type on the kit's own theme (`theme::apply`), the shell uses `Sidebar` and `Button`, Health uses `DataTable`; the hand-made `ui` and scale modules are gone. The painted result is still not seen by eye.
