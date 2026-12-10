---
name: add-hardware-feature
description: >-
  Use when adding a new hardware control or sensor feature end-to-end across
  Rust backend (src-tauri/src), Tauri commands, frontend view/template, and
  user guide documentation.
---

# Adding a Hardware Feature End-to-End

ThinkPro Vantage separates each hardware domain into its own Rust module under
`src-tauri/src/` and pairs it with a vanilla JS view + HTML template + scoped CSS
file.

## Key Files

| File | Role |
|---|---|
| [src-tauri/src/lib.rs](../../../src-tauri/src/lib.rs) | Module declarations and `tauri::generate_handler![...]` registration |
| [src-tauri/src/hardware_root.rs](../../../src-tauri/src/hardware_root.rs) | `THINKPRO_HARDWARE_ROOT` read indirection for fixture testing |
| [src-tauri/capabilities/default.json](../../../src-tauri/capabilities/default.json) | Tauri v2 window capabilities |
| [src/js/views/registry.js](../../../src/js/views/registry.js) | Single source of truth for views (`id`, `title`, `subtitle`, `onShow`/`onHide`) |
| [docs/.vitepress/config.mjs](../../../docs/.vitepress/config.mjs) | Guide sidebar entries |

## Procedure

1. **Create or extend the Rust backend module (`src-tauri/src/<domain>.rs`):**
   - Return `ApiResponse<T> { success, data, error }` (reused from `crate::battery::ApiResponse` or module-local equivalent) for consistent frontend error handling.
   - Route `/proc` and `/sys` reads through `crate::hardware_root::resolve` / `read_to_string` / `exists` so the feature is testable against captured hardware fixtures (see `hardware-profile` skill).
   - Refuse writes when `crate::hardware_root::is_simulated()` is true.
   - If the knob can conflict with TLP, `power-profiles-daemon`, `lactd`, or `scx_loader`, model ownership in `src-tauri/src/power/arbiter.rs` first (see `power-management` skill).
   - If the feature needs root privileges, add an allowlisted verb to `thinkpro-ctl` via `privileged::run_helper` (see `privileged-ops` skill). Never use arbitrary shell.
   - Degrade cleanly when the hardware interface is absent (containers and non-ThinkPad hosts are supported degraded states).

2. **Register commands in [src-tauri/src/lib.rs](../../../src-tauri/src/lib.rs):**
   - Add `mod <domain>;` (or `pub mod <domain>;` if integration tests need it).
   - Add every `#[tauri::command]` to `tauri::generate_handler![...]`.
   - Only touch `src-tauri/capabilities/default.json` if a new Tauri plugin permission is required.

3. **Wire the frontend (see `frontend-view` skill for details):**
   - Call commands via Tauri's `invoke(...)`.
   - If adding a new page, add its template, view module, CSS import, sidebar item, and `VIEWS` entry in `src/js/views/registry.js`.

4. **Expose via MCP if appropriate (see `mcp-tool` skill):**
   - Add a `#[tool]` method in `src-tauri/src/mcp.rs` that delegates to the new module, plus unit tests.

5. **Document and test:**
   - Add unit tests in the module and fixture tests in `src-tauri/tests/hardware_profiles.rs` if applicable.
   - Add or update a guide page under `docs/guide/` and link it in `docs/.vitepress/config.mjs` (see `docs-site` skill).

## Invariants

- **Linux-only:** Do not add Windows/macOS `#[cfg]` shims or bundles.
- **No dead shims:** Migrate all callers when renaming or replacing a command.
- **Degraded mode must not throw:** Missing sysfs paths must return clean error/unavailable states so `report_frontend_error` stays silent in headless container launch tests.
- **New command/feature = minor bump** at release time (see `release` skill).

## Verification

```bash
npm run validate
(cd src-tauri && cargo check && cargo test)
```

## Common Pitfalls

- **Forgetting `hardware_root::resolve`:** Direct `fs::read_to_string("/sys/...")` cannot be tested in CI's `hardware-simulation` job.
- **Forgetting `onHide` teardown:** Polling timers started in `onShow` must be stopped in `onHide` in `src/js/views/registry.js` so background views don't waste battery polling `/proc`/`/sys`.
