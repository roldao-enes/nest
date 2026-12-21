# Laws of UX Palette and Typography Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give Nest a Laws of UX-inspired color palette and IBM Plex typography using the existing shared Slint theme.

**Architecture:** Modify only the shared `Theme` global so all existing screens inherit the new visual language without changing screen behavior or layout. Use IBM Plex Sans as the primary family and IBM Plex Mono for compact metadata, relying on platform font resolution as approved.

**Tech Stack:** Rust, Slint 1.19, existing system-font renderer, headless Slint UI tests.

**Spec:** Approved design in the conversation; reference tokens come from `https://lawsofux.com/`.

## Global Constraints

- Keep changes in `crates/nest-ui`; do not change core logic or persistence.
- Add no dependencies and do not change the pinned Slint version.
- Use only FOSS-compatible design assets and fonts; IBM Plex is SIL Open Font License.
- Preserve light/dark contrast, accessibility, and existing semantic danger/success states.
- Run `./dev check` before completion.

## Review Focus

- Light mode must use a warm off-white/eggshell foundation rather than pure white.
- Dark mode must retain readable warm text against deep navy surfaces.
- Accent, focus, danger, and success colors must remain distinguishable in both modes.
- Typography must declare IBM Plex Sans consistently, with IBM Plex Mono limited to metadata/status use.
- Existing UI tests and screen behavior must remain unchanged because only shared tokens are edited.

---

### Task 1: Update shared palette and font tokens

**Files:**
- Modify: `crates/nest-ui/ui/theme.slint`
- Test: `crates/nest-ui/tests/ui.rs` (existing suite only; no new behavior test required)

**Interfaces:**
- Consumes: Existing `Palette.color-scheme` and semantic `Theme` properties.
- Produces: Existing `Theme.background`, `surface`, text, border, accent, danger, and success properties with the new visual values, plus shared font-family tokens.

- [ ] **Step 1: Update light and dark semantic colors**

In `Theme`, use these values while preserving the existing property names and bindings:

- Light background `#D8D7CF`, surface `#EDEDE8`, deep text `#0D0E12`, secondary text based on the deep navy with alpha, and blue accent `#337FA6`.
- Dark background `#101014`, surface `#16171D`, muted surface `#20232B`, warm text `#F4F1D0`, warm secondary text with alpha, and blue accent `#66A8D4`.
- Keep border and focus treatments high enough contrast for both modes.
- Retain semantic red/green danger and success roles, tuning their surface variants only if necessary for contrast.

- [ ] **Step 2: Add shared typography tokens and apply them to text components**

Add `font-family` tokens for `"IBM Plex Sans"` and `"IBM Plex Mono"`. Apply IBM Plex Sans to `PageTitle`, `SectionTitle`, `FieldLabel`, `ErrorBanner`, and other shared text components where the theme controls typography. Do not add a font download, dependency, or font asset.

- [ ] **Step 3: Apply the mono family only to metadata/status text**

Use the mono token for compact metadata/status presentation where the existing UI has captions or synchronization metadata, without changing user-facing labels or accessibility names. If a text element is not explicitly metadata/status, keep it on IBM Plex Sans.

- [ ] **Step 4: Run the UI test suite**

Run:

```sh
cargo test -p nest-ui --test ui --locked
```

Expected: PASS with all existing accessibility and interaction tests unchanged.

- [ ] **Step 5: Run repository verification**

Run:

```sh
./dev check
```

Expected: PASS, including SPDX and license checks.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/theme.slint docs/superpowers/plans/2026-12-21-laws-of-ux-palette.md
git commit -m "feat(ui): apply Laws of UX palette and typography"
```
