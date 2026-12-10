---
name: packaging
description: >-
  Use when building or testing .deb/.rpm/AppImage bundles, modifying
  packaging/ (aur, copr, ppa, helper, polkit), running Docker GUI launch tests,
  editing publish-aur/copr/ppa workflows, or configuring APT signing.
---

# Linux Packaging & Distribution

ThinkPro Vantage is **Linux-only** and ships via four channels: GitHub Release
(`.deb`/`.rpm`/`.AppImage`), AUR, COPR, and Ubuntu PPA. Every channel installs
the app binary, `thinkpro-ctl`, and `50-thinkpro-vantage.rules`.

## Key Files

| File | Role |
|---|---|
| [docs/development/packaging.md](../../../docs/development/packaging.md) | Full packaging architecture, PPA vendoring rules, and publisher setup |
| [docs/development/apt-signing.md](../../../docs/development/apt-signing.md) | GPG signing setup for the `gh-pages` APT repository |
| [src-tauri/tauri.conf.json](../../../src-tauri/tauri.conf.json) | Tauri v2 bundle config (Linux targets only, static `frontendDist`, no `beforeBuildCommand`) |
| [src-tauri/tests/packaging.rs](../../../src-tauri/tests/packaging.rs) | Enforces lockstep between Rust source, `packaging/`, `setup-passwordless.sh`, and install paths |
| [scripts/build-ppa-source.sh](../../../scripts/build-ppa-source.sh) | Builds reproducible vendored `.orig.tar.xz` and Launchpad `.changes` |
| [scripts/test-gui-packages-docker.sh](../../../scripts/test-gui-packages-docker.sh) | Headless container launch test asserting `[thinkpro-vantage]` diagnostic log contract |
| [scripts/install-local.sh](../../../scripts/install-local.sh) / [scripts/upgrade.sh](../../../scripts/upgrade.sh) | Local build and `.deb` install/upgrade scripts |
| [.github/workflows/publish-aur.yml](../../../.github/workflows/publish-aur.yml) | Manual (`workflow_dispatch`, `dry_run: true` default) AUR publisher |
| [.github/workflows/publish-copr.yml](../../../.github/workflows/publish-copr.yml) | Manual COPR publisher |
| [.github/workflows/publish-ppa.yml](../../../.github/workflows/publish-ppa.yml) | Manual Launchpad PPA publisher (**irreversible** once uploaded) |

## Helper Install Paths

| Channel | Manifest | Helper path |
|---|---|---|
| `.deb` / `.rpm` / AppImage | `src-tauri/tauri.conf.json` | `/usr/local/bin/thinkpro-ctl` (self-installed) |
| AUR | `packaging/aur/PKGBUILD` | `/usr/lib/thinkpro-vantage/thinkpro-ctl` |
| COPR | `packaging/copr/thinkpro-vantage.spec` | `%{_libexecdir}/thinkpro-vantage/thinkpro-ctl` |
| PPA | `packaging/ppa/debian/` | `/usr/lib/thinkpro-vantage/thinkpro-ctl` |

## Procedure

1. **After any change to `HELPER_SCRIPT`, `HELPER_CANDIDATES`, or `polkit_rule()` in `src-tauri/src/fan_control.rs`:**
   ```bash
   (cd src-tauri && cargo run --example gen-packaging -- ../packaging)
   ```
2. **Build local bundles:**
   ```bash
   npm run tauri build
   # Or build + install .deb locally:
   ./scripts/upgrade.sh
   ```
3. **Verify GUI launch in headless containers (optional, requires Docker):**
   ```bash
   ./scripts/test-gui-packages-docker.sh
   ```
   Do not reword `[thinkpro-vantage] <key>: <value>` diagnostic lines in `src-tauri/src/lib.rs` without updating this script.
4. **Publishing to AUR / COPR / PPA:**
   - Ensure the `vX.Y.Z` git tag is already pushed (AUR/COPR fetch the tag tarball).
   - Run the workflow with `dry_run: true` first, inspect output, then re-run with `dry_run: false`.

## Invariants

- **Linux-only:** Never reintroduce Windows or macOS bundle targets, icons, CI jobs, or docs.
- **Keep `frontendDist` static (no JS bundler / `beforeBuildCommand`):** PPA builds have no network access and rely on npm not being a build dependency.
- **PPA vendoring rules:** Do not strip Windows-only crates from the cargo vendor tree (cargo requires every crate in `Cargo.lock`). Keep `dh_clean -X.orig` in Debian rules, fixed mtimes, and single-threaded `xz` (never `xz -T0`) for byte-reproducible `.orig` tarballs.
- **Do not add Ubuntu `jammy` (22.04) to PPA series:** Jammy's polkit 0.105 lacks the JS rules engine, which silently breaks passwordless fan control. Supported series: `noble`, `resolute`, `stonking`.
- **Never hand-edit versions in `PKGBUILD` or `.spec`:** Use `./scripts/bump-version.sh`.

## Verification

```bash
./scripts/bump-version.sh --check
(cd src-tauri && cargo test --test packaging --test release_asset_names)
```
