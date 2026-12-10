---
name: privileged-ops
description: >-
  Use when adding or modifying any root-level sysfs/config write or read,
  editing packaging/helper/thinkpro-ctl or 50-thinkpro-vantage.rules, calling
  pkexec, touching src-tauri/src/privileged.rs or permissions.rs, or changing
  passwordless setup.
---

# Privileged Operations (`thinkpro-ctl` & Polkit)

The desktop app runs unprivileged. Root operations go through `pkexec` with
two tiers:
1. **Preferred — `privileged::run_helper(&[...])`:** invokes the allowlisted
   `thinkpro-ctl` helper via `pkexec`. The polkit rule grants `polkit.Result.YES`
   (passwordless) for local, active `wheel`/`sudo` sessions because the helper
   only accepts enumerated verbs and validates its own arguments.
2. **Fallback — `privileged::run_script(&script)`:** creates a `0600` temp
   script with `O_EXCL` (`create_new(true)`), runs `pkexec bash <path>` (prompts
   for password), and always deletes the file afterward. Only for infrequent
   one-off setup/repair flows where a fixed verb is impractical.

## Key Files

| File | Role |
|---|---|
| [src-tauri/src/fan_control.rs](../../../src-tauri/src/fan_control.rs) | Source of truth for `HELPER_CANDIDATES`, `HELPER_SCRIPT`, and `polkit_rule()` |
| [src-tauri/src/privileged.rs](../../../src-tauri/src/privileged.rs) | `run_helper()` and `run_script()` (O_EXCL + 0600) |
| [src-tauri/src/permissions.rs](../../../src-tauri/src/permissions.rs) | Checks and installs helper/polkit/sysfs permissions |
| [src-tauri/examples/gen-packaging.rs](../../../src-tauri/examples/gen-packaging.rs) | Regenerates committed helper and polkit rule from Rust source |
| [packaging/helper/thinkpro-ctl](../../../packaging/helper/thinkpro-ctl) | Generated helper script (do not edit by hand) |
| [packaging/polkit/50-thinkpro-vantage.rules](../../../packaging/polkit/50-thinkpro-vantage.rules) | Generated polkit rule (do not edit by hand) |
| [src-tauri/tests/packaging.rs](../../../src-tauri/tests/packaging.rs) | Asserts committed helper/polkit files match Rust source and install paths |
| [setup-passwordless.sh](../../../setup-passwordless.sh) | Installs the committed helper & polkit rule for dev/local setups |
| [scripts/uninstall-legacy-polkit.sh](../../../scripts/uninstall-legacy-polkit.sh) | Cleans up old polkit rules |

## Procedure: Adding a New Helper Verb

1. **Edit `HELPER_SCRIPT` in `src-tauri/src/fan_control.rs`** (never edit `packaging/helper/thinkpro-ctl` directly):
   - Use an exact-match `case "$1"` whitelist.
   - If the verb takes an argument (like `gpu-clock-cap`), validate shape strictly (e.g. digits only) and validate membership against kernel-published tables.
   - **Discover sysfs/device paths inside the helper** — never accept a file path from the caller.
   - For root-only reads (`serial`, `rapl-package`, `dmi-memory`, `smart-nvme`), take zero arguments and use distinct non-zero exit codes so the Rust caller can distinguish "hardware absent" from "empty value".

2. **Regenerate the committed packaging artifacts:**
   ```bash
   (cd src-tauri && cargo run --example gen-packaging -- ../packaging)
   ```

3. **Invoke via `privileged::run_helper`:**
   ```rust
   let output = crate::privileged::run_helper(&["your-verb"]).await?;
   ```
   Pass arguments as separate slice elements so nothing is shell-interpolated.

4. **Update `HELPER_CANDIDATES` only if packaging paths change**, then regenerate with `gen-packaging` and update distro manifests (see `packaging` skill).

## Invariants

- **Fan control and frequent hardware writes MUST go through `thinkpro-ctl` + polkit (`pkexec`), never arbitrary shell.**
- **Never edit `packaging/helper/thinkpro-ctl` or `packaging/polkit/50-thinkpro-vantage.rules` by hand** — `tests/packaging.rs` fails if they drift from `fan_control.rs`.
- **Never invoke `thinkpro-ctl` directly without `pkexec`** — polkit only intercepts `pkexec`.
- **Never weaken the polkit rule:** `subject.local && subject.active` plus `wheel`/`sudo` membership is mandatory so SSH sessions cannot inherit passwordless hardware control.
- **Never duplicate helper/polkit text in `setup-passwordless.sh`** — it installs the committed `packaging/` files directly.
- **Never write temp scripts to predictable `/tmp` paths** — always use `privileged::run_script` (O_EXCL, mode 0600, guaranteed cleanup).

## Verification

```bash
(cd src-tauri && cargo test --test packaging && cargo test privileged::tests)
```

## Common Pitfalls

- **Silent password prompt after editing paths:** If a package installs `thinkpro-ctl` to a path not in `HELPER_CANDIDATES`, polkit denies silently and falls back to prompting. `cargo test --test packaging` catches this.
- **Accepting caller paths in `thinkpro-ctl`:** Turns an allowlisted helper into an arbitrary root write/read primitive. Always discover paths inside the script.
