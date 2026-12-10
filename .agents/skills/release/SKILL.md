---
name: release
description: >-
  Use when cutting a new release, bumping version numbers, tagging vX.Y.Z,
  preparing a changelog or release PR, verifying GitHub Release or APT repo
  artifacts, or recovering from a failed or half-bumped release.
metadata:
  version: "1.1.0"
---

# Release Procedure

ThinkPro Vantage is pre-1.0 (`0.x`). Every version declaration is managed by
`scripts/bump-version.sh` and verified in CI by `version-consistency`.

## Key Files

| File | Role |
|---|---|
| [docs/development/release.md](../../../docs/development/release.md) | Canonical release SOP and secrets table |
| [scripts/bump-version.sh](../../../scripts/bump-version.sh) | Single source of truth for version bumps and `--check` |
| [.github/workflows/release.yml](../../../.github/workflows/release.yml) | Tag-triggered `ci` → `build` (deb/rpm/AppImage × amd64/arm64) → `release` + APT repo |
| [src-tauri/tests/release_asset_names.rs](../../../src-tauri/tests/release_asset_names.rs) | Verifies release asset naming conventions |
| [src-tauri/tests/workflow_concurrency.rs](../../../src-tauri/tests/workflow_concurrency.rs) | Verifies CI/release workflow concurrency rules |

## Procedure

1. **Detect feature impact & decide the bump level (see `.agents/rules/versioning.md`):**
   ```bash
   ./scripts/detect-version-bump.sh
   ```
   - **minor** (`0.X.0`): breaking changes (removed OS support, changed/removed `#[tauri::command]` or MCP tool, config schema change, MCP wire-protocol/major dep bump) OR any new feature (new page, command, MCP tool, backend module, or skill/rule).
   - **patch** (`0.x.Y`): bug fix, security/dependency bump, refactor, docs.
   - Mixed changes take the highest level.

2. **Run pre-release gates on a clean working tree:**
   ```bash
   npm run validate
   (cd src-tauri && cargo test && cargo audit)
   ```
   `cargo audit` must exit 0.

3. **Bump all declarations with the script (never hand-edit):**
   ```bash
   ./scripts/bump-version.sh X.Y.Z
   ./scripts/bump-version.sh --check
   ```
   The script updates `package.json`, `package-lock.json` (top-level and `.packages.""`), `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `packaging/aur/PKGBUILD`, `packaging/copr/thinkpro-vantage.spec`, refreshes `src-tauri/Cargo.lock` via `cargo check`, and updates `CHANGELOG.md` via `scripts/generate-changelog.sh` (pass `--no-changelog` to skip).

4. **Commit, tag, and push:**
   ```bash
   git add -A
   git commit -m "chore: bump to vX.Y.Z"
   git tag vX.Y.Z
   git push && git push --tags
   ```

5. **Verify the published release:**
   - Watch `.github/workflows/release.yml` complete (`ci` → `build` → `release`).
   - Confirm the GitHub Release body contains the categorized changelog from `scripts/generate-changelog.sh --release-notes` and assets exist for `.deb`, `.rpm`, and `.AppImage` on both `amd64` and `arm64`.
   - Confirm the APT repo on `gh-pages` updated cleanly (see [apt-signing.md](../../../docs/development/apt-signing.md) if signing keys are configured).
   - Optional distro publishers (`publish-aur.yml`, `publish-copr.yml`, `publish-ppa.yml`) are manual workflow dispatches; see the `packaging` skill.

## Invariants

- **Never hand-edit version numbers.** Always run `./scripts/bump-version.sh`.
- The git tag (`vX.Y.Z`) must match the bumped version; `release.yml` rejects mismatches after the build has already run.
- Always commit the refreshed `src-tauri/Cargo.lock` in the bump commit.
- Never reintroduce Windows or macOS build jobs or release assets (Linux-only).

## Verification

```bash
./scripts/bump-version.sh --check
npm run validate
(cd src-tauri && cargo test --test release_asset_names --test workflow_concurrency && cargo audit)
```

## Common Pitfalls

- **Half-bumped `package-lock.json`:** `package-lock.json` stores the version in two places (top-level and `.packages.""`). Editing by hand misses one and fails `--check`.
- **Stale `Cargo.lock`:** Running `bump-version.sh` when `cargo check` fails leaves `Cargo.lock` behind; run `(cd src-tauri && cargo check)` and re-stage before committing.
- **Failed release after tag push:** Do not reuse a tag that already published public assets; fix the issue and cut the next patch version instead.
