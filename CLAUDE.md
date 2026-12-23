# Agent guide

Nest is a PWA-only household application. Everything routine goes through
`./dev` (run `./dev help`).

## Layout
- `crates/nest-core`: pure logic, no UI, `forbid(unsafe_code)`. Put domain code and its tests here.
- `crates/nest-hub`: HTTP server, JSON sync API, pairing key, and Pi runtime.
- `web/`: public PWA shell, service worker, and browser persistence.
- `app.env`: the app's identity (names, bundle id). Scripts read it; never hard-code names.
- `scripts/`, `packaging/`, `.github/workflows/`: build, package and release automation.

## Rules
- `nest-core` is pure domain logic; never import UI or browser APIs in it.
- Run `./dev check` before every commit; CI runs the same thing.
- Commits MUST be Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:` ...). The type decides the release: `fix` = patch, `feat` = minor, `!` or `BREAKING CHANGE:` = major, anything else = no release.
- Never edit versions by hand; the Release workflow does it.
- The project is GPL-3.0-or-later FOSS: start every new `.rs` file with `// SPDX-License-Identifier: GPL-3.0-or-later`, and only add dependencies with GPL-compatible licences (`./dev check` enforces both).
- Browser edits are saved to IndexedDB before sync attempts; keep `/api/*` same-origin and uncached.

## Releasing
Merge a `feat:`/`fix:` commit to `main`. CI tags, builds macOS/Linux/Windows packages and publishes a GitHub Release. Every merge also publishes a `-build.N` pre-release. Details: `docs/releasing.md`, `docs/packaging.md`.
