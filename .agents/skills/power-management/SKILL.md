---
name: power-management
description: >-
  Use when working on src-tauri/src/power/ (arbiter, doctor, tlp, lact,
  writer), resolving conflicts with TLP, power-profiles-daemon, lactd, or
  scx_loader, adding power doctor checks/remedies, or editing TLP drop-in logic.
---

# Power Management (`src-tauri/src/power/`)

TLP, `power-profiles-daemon`, LACT (`lactd`), and `scx_loader` all write the
same sysfs nodes. ThinkPro Vantage checks **ownership before writing**, reports
conflicts honestly via `doctor`, and isolates all TLP writes into a single
app-owned drop-in file.

## Key Files

| File | Role |
|---|---|
| [src-tauri/src/power/mod.rs](../../../src-tauri/src/power/mod.rs) | Module overview and exports |
| [src-tauri/src/power/arbiter.rs](../../../src-tauri/src/power/arbiter.rs) | Pure ownership decision over `HostProbe` for all 9 `Knob` variants |
| [src-tauri/src/power/doctor.rs](../../../src-tauri/src/power/doctor.rs) | Pure `evaluate(DoctorInputs)` producing findings, blocking state, and remedies |
| [src-tauri/src/power/tlp.rs](../../../src-tauri/src/power/tlp.rs) | Runtime parser for `/usr/share/tlp/defaults.conf`, `/etc/tlp.conf`, `/etc/tlp.d/` |
| [src-tauri/src/power/writer.rs](../../../src-tauri/src/power/writer.rs) | Preview, merge-write, verify, and rollback for `/etc/tlp.d/99-thinkpro-vantage.conf` |
| [src-tauri/src/power/lact.rs](../../../src-tauri/src/power/lact.rs) | Hand-rolled JSON-line Unix socket client for `/run/lactd.sock` (`detach_gpu`/`reattach_gpu`) |
| [docs/guide/power.md](../../../docs/guide/power.md) | User guide for Power diagnostics and TLP editor |
| [docs/guide/performance.md](../../../docs/guide/performance.md) | User guide for CPU/GPU performance controls |

## Architecture & Rules

- **Pure decision functions:** Both `arbiter` (over `HostProbe`) and `doctor` (over `DoctorInputs`) separate system probing from decision logic so every branch is unit-testable without a host in that state. Keep new rules pure.
- **Single app-owned TLP file:** `writer.rs` ONLY writes `/etc/tlp.d/99-thinkpro-vantage.conf` (with `.bak` rollback). It **never** edits `/etc/tlp.conf`. Deleting that one drop-in undoes everything the app set.
- **Merge, never overwrite:** `writer.rs` merges incoming changes onto existing drop-in keys; an empty string clears/removes a key. After writing, it re-reads merged TLP config to detect overrides in `/etc/tlp.conf` (which TLP evaluates after `/etc/tlp.d/`).
- **Strict TLP validation:** Keys must exist in the installed TLP schema, values must match the declared `ValueKind`, and newlines/quotes/backticks/`#` are rejected.
- **Runtime TLP schema (licensing invariant):** Never copy TLP's `defaults.conf` or `tlp.conf` text into this repo — TLP is GPL-2.0-or-later while this repo is LGPL-3.0, and TLP keys change across versions. Always read from the host's installed TLP.
- **LACT cooperation:** Where `lactd` is active, sysfs GPU clock writes get reverted on its next tick unless `lact.rs` calls `detach_gpu` over `/run/lactd.sock`. Do not add the `lact-client` crate; keep the minimal `UnixStream` protocol.
- **No silent package installs:** `doctor.rs` suggests copyable/runnable terminal commands (using `environment::PackageManager` per-distro names) rather than installing system packages behind the user's back.

## Procedure: Adding a Doctor Check or Arbiter Rule

1. Extend `HostProbe` / `DoctorInputs` with the minimum boolean or data field needed.
2. Add the pure decision branch in `arbiter.rs` or `doctor.rs::evaluate`.
3. Provide an actionable remedy (either a per-distro command via `PackageManager` or an allowlisted helper action).
4. Add unit tests covering both the triggering state and the healthy/absent state.
5. Update [docs/guide/power.md](../../../docs/guide/power.md) if user-visible behavior changed.

## Verification

```bash
(cd src-tauri && cargo test power::)
```

## Common Pitfalls

- **Assuming `/etc/tlp.d/99-*` wins over `/etc/tlp.conf`:** TLP reads `/etc/tlp.conf` *after* `/etc/tlp.d/`, so user edits in `/etc/tlp.conf` override the drop-in. Always verify against the merged effective config.
- **Forgetting distro package name differences:** e.g. Arch uses `tlp-pd` whereas Debian/Ubuntu/Fedora/openSUSE use `tlp-rdw`. Check `tlp_packages()` in `doctor.rs`.
