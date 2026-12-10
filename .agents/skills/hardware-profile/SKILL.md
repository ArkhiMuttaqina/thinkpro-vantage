---
name: hardware-profile
description: >-
  Use when adding support for a new ThinkPad model or sysfs layout, running
  scripts/capture-hardware-profile.sh, updating src-tauri/tests/fixtures, or
  writing tests in hardware_profiles.rs, threshold_attribute_names.rs, or
  distro_detection.rs.
---

# Hardware Profile Fixtures & Simulation

CI runs in containers without ThinkPad hardware. ThinkPro Vantage tests real
sysfs/procfs layouts by setting `THINKPRO_HARDWARE_ROOT` to a captured profile
tree under `src-tauri/tests/fixtures/hardware/`.

## Key Files

| File | Role |
|---|---|
| [scripts/capture-hardware-profile.sh](../../../scripts/capture-hardware-profile.sh) | Captures read-only `/proc` and `/sys` snapshot from a real machine |
| [src-tauri/src/hardware_root.rs](../../../src-tauri/src/hardware_root.rs) | Rebases `/proc` and `/sys` reads under `THINKPRO_HARDWARE_ROOT` |
| [src-tauri/tests/hardware_profiles.rs](../../../src-tauri/tests/hardware_profiles.rs) | Exercises read paths across captured profiles (extracts `hardware.tar.gz` if needed) |
| [src-tauri/tests/threshold_attribute_names.rs](../../../src-tauri/tests/threshold_attribute_names.rs) | Tests battery charge-threshold sysfs attribute name variants |
| [src-tauri/tests/distro_detection.rs](../../../src-tauri/tests/distro_detection.rs) | Tests `/etc/os-release` fixtures under `src-tauri/tests/fixtures/os-release/` |
| [src-tauri/tests/fixtures/hardware.tar.gz](../../../src-tauri/tests/fixtures/hardware.tar.gz) | Compressed archive of captured hardware profiles |

## Procedure: Adding a New Machine Profile

1. **Capture on the target machine (read-only, no root needed):**
   ```bash
   ./scripts/capture-hardware-profile.sh --name <model-slug>
   ```
   Defaults to deriving `<model-slug>` from DMI `product_version` and writes into `src-tauri/tests/fixtures/hardware/<model-slug>/`.

2. **Sanitize and review the captured tree:**
   - Verify no sensitive identifiers or unexpected binary blobs were captured.
   - Confirm the tree mirrors absolute paths verbatim (e.g. `proc/acpi/ibm/fan`, `sys/class/hwmon/...`, `sys/class/power_supply/BAT0/...`).

3. **Update the committed fixture archive if `hardware.tar.gz` is the tracked source:**
   ```bash
   git status src-tauri/tests/fixtures/
   ```
   Check whether `src-tauri/tests/fixtures/hardware/` is gitignored or tracked alongside `hardware.tar.gz`, and repack `hardware.tar.gz` from `src-tauri/tests/fixtures/` so `ensure_fixtures()` in `hardware_profiles.rs` extracts the new profile on clean checkouts.

4. **Add test assertions in [src-tauri/tests/hardware_profiles.rs](../../../src-tauri/tests/hardware_profiles.rs):**
   - Point `THINKPRO_HARDWARE_ROOT` at `profile_root("<model-slug>")`.
   - Assert fan count/RPMs, thermal sensors, battery info/thresholds, or degraded-mode behavior expected for that model.
   - For battery threshold sysfs naming differences (e.g. `charge_control_start_threshold` vs `charge_start_threshold`), add a case to `src-tauri/tests/threshold_attribute_names.rs`.

5. **For new Linux distro detection cases:**
   - Add an `os-release` fixture under `src-tauri/tests/fixtures/os-release/` and assert `environment::detect_distro` in `src-tauri/tests/distro_detection.rs`.

## Invariants

- **Reads only:** `hardware_root::resolve` redirects reads only. Never redirect hardware writes to a fixture; check `hardware_root::is_simulated()` to refuse writes during tests.
- **Process-global env lock:** Because `THINKPRO_HARDWARE_ROOT` is process-global, tests that mutate it must serialize with a `Mutex` and restore the previous value (see `hardware_root::tests::with_root`).
- **Empty env var = unset:** `THINKPRO_HARDWARE_ROOT=""` is treated as unset, never `/`.

## Verification

```bash
(cd src-tauri && cargo test --test hardware_profiles --test threshold_attribute_names --test distro_detection)
(cd src-tauri && cargo test hardware_root::tests)
```

## Common Pitfalls

- **Parallel test interference:** Mutating `THINKPRO_HARDWARE_ROOT` without holding a shared lock causes flaky failures in sibling tests.
- **Forgetting to update `hardware.tar.gz`:** Tests pass locally where `fixtures/hardware/` exists, then fail in CI on a fresh checkout.
