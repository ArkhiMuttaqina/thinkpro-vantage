---
name: docs-site
description: >-
  Use when editing VitePress documentation under docs/, updating
  docs/.vitepress/config.mjs sidebars, syncing screenshots to
  docs/public/screenshots, or troubleshooting GitHub Pages / deploy-docs.yml.
---

# Documentation Site (VitePress & GitHub Pages)

User and developer docs live in `docs/` (VitePress + Mermaid) and deploy to
GitHub Pages via `.github/workflows/deploy-docs.yml`.

## Key Files

| File | Role |
|---|---|
| [docs/.vitepress/config.mjs](../../../docs/.vitepress/config.mjs) | VitePress config: `base: '/thinkpro-vantage/'`, nav, `/guide/` and `/development/` sidebars |
| [.github/workflows/deploy-docs.yml](../../../.github/workflows/deploy-docs.yml) | Builds VitePress and bundles `gh-pages/apt` into `docs/.vitepress/dist` before Pages deploy |
| [docs/public/](../../../docs/public/) | Static assets (`logo.svg`, `tray-small.png`, `favicon.ico`, `CNAME`, `screenshots/`) |
| [docs/guide/](../../../docs/guide/) | End-user feature guides |
| [docs/development/](../../../docs/development/) | Contributor & release docs |
| [README.md](../../../README.md) | Repository landing page and shields.io badges |

## Procedure

1. **Preview locally:**
   ```bash
   npm run docs:dev
   ```
2. **Add a new guide or development page:**
   - Create `docs/guide/<topic>.md` or `docs/development/<topic>.md`.
   - Register it in the matching sidebar array in [docs/.vitepress/config.mjs](../../../docs/.vitepress/config.mjs).
3. **Sync screenshots:**
   - VitePress only serves images placed under `docs/public/` (referenced as `/screenshots/<file>.png` in markdown).
   - If you update images in top-level `screenshots/`, copy them into `docs/public/screenshots/` so VitePress resolves them.
4. **Verify production build before committing:**
   ```bash
   npm run docs:build
   ```

## Invariants

- **Keep `base: '/thinkpro-vantage/'`** in `docs/.vitepress/config.mjs` (and matching favicon path `/thinkpro-vantage/favicon.ico`) for the GitHub Pages project site.
- **Do not break the APT repo bundling in `deploy-docs.yml`:** GitHub Pages deploys from Actions artifacts, so `deploy-docs.yml` folds `gh-pages/apt` into `docs/.vitepress/dist` on every docs deploy and after every `Build and Release` run.
- **Linux-only:** Do not document Windows or macOS installation/builds.

## Verification

```bash
npm run docs:build
```
