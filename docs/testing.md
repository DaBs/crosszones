# Testing strategy

CrossZones is mostly *glue between an OS and some geometry*. Looking at the history, almost every
`fix:` commit is in the platform glue (Windows invisible borders / DPI / maximized windows, macOS
focused-window lookup, macOS event-loop deadlock, screen-origin constraints), so tests need to
cover both the shared maths and the real OS behaviour.

```
            ┌───────────────────────────────┐
  slow,     │ 4. Full-app E2E               │  built app + synthetic hotkeys → real window moved
  few       ├───────────────────────────────┤
            │ 3. Frontend UI tests          │  zone editor / settings in a browser, Tauri IPC mocked
            ├───────────────────────────────┤
            │ 2. Platform integration       │  real native window ← snap_window_with_* → read frame back
  fast,     ├───────────────────────────────┤
  many      │ 1. Shared logic (done)        │  calculate_window_rect, zones, action payloads
            └───────────────────────────────┘
```

## 1. Shared logic, in place

The geometry tests are in `src-tauri/src/snapping/geometry.rs`, covering multi-monitor and
constraints. Snap history tests are in `window_state.rs`. Tests for every layout, action payloads
and zone hit-testing are in `layout_tests.rs`. These tests run on Linux, macOS and Windows via
`.github/workflows/test.yml` on every push and PR. Running `cargo test --lib` on all three OSes
also catches the "only compiles on the platform I happened to build on" class of breakage.
Linux didn't compile until this branch.

```sh
cd src-tauri
cargo test --lib
```

## 2. Platform integration tests (the real cross-platform E2E)

**Windows: in place.** See `src-tauri/src/platform/windows/tests.rs`. These run as part of
`cargo test --lib` on `windows-latest` and cover:

- standard and borderless windows snapped through a series of layouts
- repeated snaps not drifting
- snapping a maximized window
- Restore

Not yet covered: non-100% DPI scaling. Runners are fixed at 96 DPI. The invisible borders are
measured per edge in physical pixels (`platform/windows.rs`), with no DPI scaling, so scaling
should not change the result, but this isn't verified in CI.

Each test runs as one process. It creates a real native window, calls the *real* platform entry
point (`snapping::snap` with that OS's `Platform` implementation), then asks the OS
where the window actually ended up. This is where past bugs like the DWM border offsets, DPI
scaling and maximized-window restore would have shown up.

| OS      | Feasibility on GitHub-hosted runners |
|---------|--------------------------------------|
| Windows | Done. `windows-latest` has an interactive desktop. Test binaries need the Common Controls v6 manifest, which `build.rs` embeds through the linker. Without it they crash with `STATUS_ENTRYPOINT_NOT_FOUND`. |
| macOS   | Needs Accessibility (TCC) permission for the test binary. Granting it on hosted runners depends on the runner image and isn't guaranteed. A self-hosted Mac (or a manual `cargo test` locally) may be needed. |
| Linux   | Xvfb + a light WM, once Linux snapping exists. |

Multi-monitor can't be reproduced on hosted runners. Layer 1 covers monitor arrangements
(negative origins, offset work areas) because the platform layer reduces them to `ScreenDimensions`.

## 3. Frontend UI tests

The zone editor (split, merge, resize and snap hooks) is the most logic-heavy part of the
frontend. Run it with Vitest + Testing Library, or Playwright against `vite`, using
`@tauri-apps/api/mocks` (`mockIPC`) for the Rust commands. This is OS-independent, so one Linux
job is enough.

## 4. Full-app E2E

Build the app, launch it with a test settings store, open a known target window, send the global
shortcut with synthetic input (`SendInput` on Windows), then assert the target's frame. This is
worth doing on Windows once layer 2 exists. `tauri-driver` (WebDriver) only supports Windows/Linux
and only drives our own webview, not global hotkeys or other apps' windows. It's therefore only
useful for the settings UI, where layer 3 is cheaper.
