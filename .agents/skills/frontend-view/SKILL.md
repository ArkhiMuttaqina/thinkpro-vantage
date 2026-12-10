---
name: frontend-view
description: >-
  Use when creating or modifying a frontend view, HTML template, scoped CSS
  file, sidebar navigation entry, or Tauri invoke call in src/ (vanilla ES
  modules, no framework).
---

# Frontend Views (Vanilla JS / HTML / Scoped CSS)

The frontend is pure static ES modules (`src/js/`), HTML fragments
(`src/templates/`), and page-scoped CSS (`src/styles/`), with **no framework
and no bundler**.

## Key Files

| File | Role |
|---|---|
| [src/js/views/registry.js](../../../src/js/views/registry.js) | Single source of truth for views (`id`, `title`, `subtitle`, `element`, `display`, `onShow`, `onHide`) |
| [src/js/templateLoader.js](../../../src/js/templateLoader.js) | Fetches and injects `TEMPLATES` from `/templates/...` into DOM containers |
| [src/js/dom.js](../../../src/js/dom.js) | Cached DOM element references (`elements`) |
| [src/js/app.js](../../../src/js/app.js) | Bootstraps templates, handlers, and global `report_frontend_error` / `report_frontend_ready` hooks |
| [src/templates/sidebar.html](../../../src/templates/sidebar.html) | Sidebar navigation buttons |
| [src/styles.css](../../../src/styles.css) | Central `@import` chain for `common.css`, `layouts.css`, and per-view CSS |
| [docs/development/css.md](../../../docs/development/css.md) | CSS variables, cascade order, and breakpoints |

## Procedure: Adding a New View

1. **Create the HTML template:** `src/templates/views/<name>.html`.
   - Do **not** repeat the page `title` or `subtitle` inside the template — the header renders them from `VIEWS` in `registry.js`.
2. **Register the template in [src/js/templateLoader.js](../../../src/js/templateLoader.js):**
   - Add `<name>View: '/templates/views/<name>.html'` to `TEMPLATES`.
   - Add `{ key: '<name>View', id: '<name>-view' }` to `viewTemplates` in `injectTemplates`.
3. **Cache the view element in [src/js/dom.js](../../../src/js/dom.js)** (`<name>View`).
4. **Create the view module:** `src/js/views/<name>.js`.
   - Call Tauri backend commands via `window.__TAURI__.core.invoke('<command>', { ... })`.
   - Handle `{ success, data, error }` (`ApiResponse<T>`) cleanly; degraded hardware states must render gracefully rather than throwing uncaught rejections.
   - If the view polls on a timer, export both `start*` and `stop*` functions.
5. **Register in [src/js/views/registry.js](../../../src/js/views/registry.js):**
   - Add the entry to `VIEWS` with `id`, `title`, `subtitle`, `element`, `display` (`'block'` or `'grid'`), `onShow`, and `onHide` (mandatory if `onShow` starts a timer).
6. **Add sidebar entry** in [src/templates/sidebar.html](../../../src/templates/sidebar.html) and wire any one-time setup handler in [src/js/app.js](../../../src/js/app.js).
7. **Add scoped CSS:** create `src/styles/<name>.css` using existing CSS variables from `common.css`, and `@import url('./styles/<name>.css');` in [src/styles.css](../../../src/styles.css).

## Invariants

- **No framework or bundler:** Do not introduce React/Vue/Svelte/Vite for `src/`. PPA packaging depends on `frontendDist` being static files with zero npm build step.
- **Always pair `onShow` timers with `onHide` cleanup** so inactive views do not poll `/proc` or `/sys` on battery.
- **No uncaught init errors:** `app.js` reports uncaught errors via `report_frontend_error` and startup status via `report_frontend_ready`; CI's `gui-launch` test fails if any view setup throws.

## Verification

```bash
npm run validate    # ESLint + HTMLHint + Stylelint + Prettier check
# Auto-fix formatting/lint issues:
npm run lint:fix
```
