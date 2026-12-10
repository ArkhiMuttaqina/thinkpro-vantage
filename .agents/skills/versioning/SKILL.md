---
name: versioning
description: >-
  Use when checking whether commits or a branch introduce major, minor, or patch
  changes, enforcing project/skill version rules before push, or bumping skill
  and project versions consistently.
metadata:
  version: "1.0.0"
---

# Feature Impact & Versioning

ThinkPro Vantage enforces automatic detection of **major**, **minor**, and **patch** changes across code diffs, commit messages, and `.agents/` skills/rules.

## Key Files

| File | Role |
|---|---|
| [Versioning Rule](../../rules/versioning.md) | Canonical rules for project and skill semver classification |
| [scripts/detect-version-bump.sh](../../../scripts/detect-version-bump.sh) | Detects MAJOR/MINOR/PATCH impact from git diff + commits and verifies bump |
| [scripts/bump-version.sh](../../../scripts/bump-version.sh) | Updates all 7 version declarations and refreshes `Cargo.lock` |
| [.husky/pre-push](../../../.husky/pre-push) | Local push gate running `detect-version-bump.sh` |
| [.github/workflows/ci.yml](../../../.github/workflows/ci.yml) | CI `version-consistency` job checking agreement and feature impact |

## Procedure

1. **Inspect impact before committing or pushing:**
   ```bash
   ./scripts/detect-version-bump.sh
   ```
   The detector scans commit messages (`feat:`, `feat!:`, `BREAKING CHANGE:`) and structural diffs:
   - Added/removed `#[tauri::command]` entries in `src-tauri/src/lib.rs`
   - Added/removed `#[tool(...)]` entries in `src-tauri/src/mcp.rs`
   - Added/removed views in `src/js/views/registry.js` or `src/templates/views/`
   - Added/removed backend modules in `src-tauri/src/lib.rs`
   - Added/removed verbs in `packaging/helper/thinkpro-ctl`
   - Added/removed skills or rules in `.agents/`

2. **Bump the project version when MAJOR or MINOR is required:**
   ```bash
   ./scripts/bump-version.sh X.Y.Z
   ./scripts/bump-version.sh --check
   ```
   Follow the pre-1.0 (`0.x`) and post-1.0 (`1.0+`) rules in [versioning.md](../../rules/versioning.md).

3. **Bump skill `metadata.version` when updating a skill:**
   - Update `metadata.version` in the edited `SKILL.md` (minor for new procedures/steps, patch for doc clarifications).

4. **Verify before pushing:**
   ```bash
   ./scripts/bump-version.sh --check
   ./scripts/detect-version-bump.sh --enforce
   ```

## Invariants

- Never hand-edit project version numbers; always use `./scripts/bump-version.sh`.
- Never silence `detect-version-bump.sh` by editing its rules instead of bumping the version; use `ALLOW_UNBUMPED_PUSH=1` only for temporary WIP pushes to non-release branches.
