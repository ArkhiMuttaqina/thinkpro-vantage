---
name: gnome-extension
description: >-
  Use when modifying the GNOME Shell top-bar extension under gnome-extension/,
  updating supported shell versions in metadata.json, or editing
  src-tauri/src/gnome_extension.rs.
---

# GNOME Shell Top-Bar Extension

The GNOME Shell indicator (`thinkprovantage@arkhimuttaqina.my.id`) displays
live CPU temperature, fan RPM, and quick fan controls in the top bar. Its
source files are **embedded directly into the Rust binary** via `include_str!`
in `src-tauri/src/gnome_extension.rs`.

## Key Files

| File | Role |
|---|---|
| [gnome-extension/thinkprovantage@arkhimuttaqina.my.id/extension.js](../../../gnome-extension/thinkprovantage@arkhimuttaqina.my.id/extension.js) | GNOME Shell ESM extension (reads `/proc`/`/sys`, invokes `thinkpro-ctl` via `pkexec`, launches app with `--fan`) |
| [gnome-extension/thinkprovantage@arkhimuttaqina.my.id/metadata.json](../../../gnome-extension/thinkprovantage@arkhimuttaqina.my.id/metadata.json) | Extension UUID, version integer, and supported `shell-version` list |
| [gnome-extension/install.sh](../../../gnome-extension/install.sh) | Standalone CLI installer to `~/.local/share/gnome-shell/extensions/` |
| [src-tauri/src/gnome_extension.rs](../../../src-tauri/src/gnome_extension.rs) | Embeds `metadata.json` + `extension.js` via `include_str!` and provides install/enable/uninstall/status Tauri commands |
| [docs/guide/gnome-extension.md](../../../docs/guide/gnome-extension.md) | User documentation |

## How It Works

- **Reads:** Direct `GLib.file_get_contents` on `/proc/acpi/ibm/thermal`, `/sys/class/thermal/thermal_zone0/temp`, `/proc/acpi/ibm/fan`, `/sys/class/power_supply/BAT0/{capacity,status}`, and `/sys/class/power_supply/AC/online`.
- **Fan writes:** Resolves `thinkpro-ctl` from the same three `HELPER_CANDIDATES` paths (`/usr/lib/thinkpro-vantage/thinkpro-ctl`, `/usr/libexec/thinkpro-vantage/thinkpro-ctl`, `/usr/local/bin/thinkpro-ctl`) and runs `pkexec <helper> "level <mode>"` + `"watchdog 30"`.
- **App sync:** When `thinkpro-vantage` is running (`pgrep -x thinkpro-vantage`), notifies the single-instance app via `thinkpro-vantage --fan <speed>` (handled in `src-tauri/src/lib.rs`).

## Procedure

1. **Edit `extension.js` and/or `metadata.json`:**
   - Bump the integer `"version"` in `metadata.json` when shipping behavior changes so the app can detect upgrades.
   - Add new GNOME Shell major versions to `"shell-version"` as tested.
2. **Keep `HELPER_CANDIDATES` in sync:** If helper install paths ever change in `src-tauri/src/fan_control.rs`, update the path list in `extension.js` too.
3. **Test locally:**
   ```bash
   ./gnome-extension/install.sh
   gnome-extensions enable thinkprovantage@arkhimuttaqina.my.id
   ```
   On Wayland, test safely in a nested shell (`dbus-run-session -- gnome-shell --nested --wayland`) or log out and back in to reload the extension.
4. **Rebuild Rust backend:** Because `gnome_extension.rs` uses `include_str!`, run `cargo check` / `cargo test` so the embedded copy compiles cleanly.

## Invariants

- **Keep `EXTENSION_UUID` identical** across directory name, `metadata.json`, `install.sh`, and `src-tauri/src/gnome_extension.rs`.
- **Always restore fan to `auto` on `disable()`** and arm `watchdog 30` when holding manual levels so disabling/crashing never leaves fans stuck.

## Verification

```bash
(cd src-tauri && cargo check && cargo test gnome_extension)
```
