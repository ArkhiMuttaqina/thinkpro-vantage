# Versioning Rules (Project & Skills)

These rules govern version detection and bumping for both the **ThinkPro Vantage** application and **`.agents/skills/`** whenever changes are committed or pushed.

## 1. Project Versioning (`0.x` Pre-1.0 vs `1.0+`)

Every version declaration across the repository MUST stay synchronized via `./scripts/bump-version.sh` (`package.json`, `package-lock.json` ×2, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `packaging/aur/PKGBUILD`, `packaging/copr/thinkpro-vantage.spec`). Never hand-edit version numbers.

### Change Classification

| Impact Level | Pre-1.0 Bump (`0.x.y`) | Post-1.0 Bump (`x.y.z`) | Detection Signals |
|---|---|---|---|
| **MAJOR / Breaking** | **minor** (`0.(X+1).0`) or `1.0.0` at graduation | **major** (`(X+1).0.0`) | `BREAKING CHANGE:` or `type!:` commits; removing/renaming `#[tauri::command]` handlers in `src-tauri/src/lib.rs`, `#[tool(...)]` definitions in `src-tauri/src/mcp.rs`, or verbs in `packaging/helper/thinkpro-ctl`; breaking settings/config schema changes; dropping OS/distro support |
| **MINOR / Feature** | **minor** (`0.(X+1).0`) | **minor** (`X.(Y+1).0`) | `feat:` commits; adding a new `#[tauri::command]` in `lib.rs`, new MCP `#[tool(...)]` in `mcp.rs`, new view in `src/js/views/registry.js` or `src/templates/views/`, new backend module in `src-tauri/src/`, new verb in `thinkpro-ctl`, or new skill/rule under `.agents/` |
| **PATCH / Maintenance** | **patch** (`0.x.(Z+1)`) | **patch** (`X.Y.(Z+1)`) | `fix:`, `perf:`, `refactor:`, `docs:`, `style:`, `test:`, `chore:`, `ci:` with none of the major/minor signals above |

When a push contains mixed changes, **the highest detected impact level wins**.

## 2. Skill Versioning (`.agents/skills/` & `.agents/rules/`)

Every skill under `.agents/skills/<name>/SKILL.md` is versioned independently inside its YAML frontmatter under `metadata.version` (`MAJOR.MINOR.PATCH`):

- **Skill MAJOR**: Incompatible workflow change, renamed skill directory/invocation name, or removed required procedure step.
- **Skill MINOR**: New procedure, new verification step, new capability/tool integration, or adding a brand-new skill or rule file (which ALSO triggers a project **MINOR** detection).
- **Skill PATCH**: Clarifications, typo fixes, link updates, or examples without changing behavior.

Whenever you edit an existing skill that declares `metadata.version`, bump its `metadata.version` accordingly. All newly created skills MUST include `metadata.version`.

## 3. Push & CI Detection Gates

1. Run `./scripts/detect-version-bump.sh` before pushing to inspect detected `MAJOR` / `MINOR` / `PATCH` impact.
2. `.husky/pre-push` runs `./scripts/detect-version-bump.sh --pre-push` automatically on `git push`:
   - Pushing to `main` with detected `MAJOR` or `MINOR` changes without an accompanying version bump is blocked (override only for intentional multi-commit WIP via `ALLOW_UNBUMPED_PUSH=1 git push`).
   - Pushing to feature branches prints the full impact report so you know the required bump before merging.
3. `.github/workflows/ci.yml` runs `./scripts/detect-version-bump.sh` on every push and pull request to surface feature-level impact in CI annotations and job summaries.
