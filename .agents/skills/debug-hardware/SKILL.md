---
name: debug-hardware
description: >-
  Use when triaging or debugging ThinkPad hardware issues where fan control,
  battery thresholds, CPU governor/boost, GPU clock caps, or biometrics fail
  or report degraded/permission errors.
---

# Debugging Hardware & Permission Issues

Start with **read-only diagnostics** before changing anything. Containers and
non-ThinkPad hosts intentionally run in `hw mode: degraded` when
`/proc/acpi/ibm/fan` is absent.

## Key Files

| File | Role |
|---|---|
| [src-tauri/src/fan_control.rs](../../../src-tauri/src/fan_control.rs) | `/proc/acpi/ibm/fan`, `HELPER_CANDIDATES`, `get_fan_capability` |
| [src-tauri/src/battery.rs](../../../src-tauri/src/battery.rs) | `/sys/class/power_supply/BAT0`/`BAT1` and charge thresholds |
| [src-tauri/src/performance.rs](../../../src-tauri/src/performance.rs) | CPU governor/boost and AMD GPU `pp_dpm_sclk` |
| [src-tauri/src/permissions.rs](../../../src-tauri/src/permissions.rs) | Helper/polkit/sysfs permission checks |
| [src-tauri/src/power/doctor.rs](../../../src-tauri/src/power/doctor.rs) | Power daemon conflict diagnostics |
| [docs/guide/permissions.md](../../../docs/guide/permissions.md) | User-facing permissions & `thinkpad_acpi` setup |
| [launch-dev.sh](../../../launch-dev.sh) | Launches dev build with stdout/stderr diagnostics |

## Symptom → Read-Only Check → Fix

| Symptom | Read-Only Check | Fix |
|---|---|---|
| `hw mode: degraded` or fan speed unavailable | `ls -l /proc/acpi/ibm/fan`; `cat /sys/module/thinkpad_acpi/parameters/fan_control` | Load `thinkpad_acpi` with `options thinkpad_acpi fan_control=1` in `/etc/modprobe.d/thinkpad_acpi.conf` and reload/reboot. |
| Fan change prompts for password every time | Check helper exists at one of `/usr/lib/thinkpro-vantage/thinkpro-ctl`, `/usr/libexec/thinkpro-vantage/thinkpro-ctl`, `/usr/local/bin/thinkpro-ctl`; check `/etc/polkit-1/rules.d/50-thinkpro-vantage.rules`; check `id` (`wheel`/`sudo`) and `loginctl` (local + active session). | Install/refresh helper + rule via `./setup-passwordless.sh` (or reinstall package). On Ubuntu 22.04 (polkit 0.105), JS rules are unsupported. |
| Legacy polkit conflicts | `ls /etc/polkit-1/rules.d/*thinkpro* /usr/share/polkit-1/rules.d/*thinkpro* 2>/dev/null` | Run `./scripts/uninstall-legacy-polkit.sh` if stale rules remain. |
| Battery thresholds unavailable | `ls /sys/class/power_supply/BAT0/charge_*threshold*` | Verify `thinkpad_acpi` / kernel supports thresholds on this model; if attribute names differ, capture a profile (see `hardware-profile` skill). |
| CPU governor / boost / power profile reverts | Check `power_doctor` in Power view or `systemctl status tlp power-profiles-daemon lactd` | Another daemon owns the knob — use the Power view / TLP drop-in rather than fighting it (see `power-management` skill). |
| GPU clock cap reverts immediately | Check if `/run/lactd.sock` exists (`systemctl status lactd`) | Detach GPU via LACT integration (`performance::set_gpu_clock_level` / `lact.rs`). |
| Frontend blank or view broken silently | Run `./launch-dev.sh` and inspect `[thinkpro-vantage]` log lines (`webview url`, `hw probe`, `frontend ready`, `frontend error`). | Fix the failing view/command reported in `frontend error`. |

## Invariants

- **Never suggest arbitrary root shell workarounds** (e.g. `chmod 666 /proc/acpi/ibm/fan` or `pkexec bash -c ...`) as a permanent fix; use `thinkpro-ctl` + polkit.
- **Collect a hardware profile** (`./scripts/capture-hardware-profile.sh`) when debugging an unsupported ThinkPad model so the fix is covered by `hardware_profiles.rs`.
