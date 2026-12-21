# Laws of UX Refactor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Refactor Nest’s Slint UI around a clearer calendar flow, lower-cognitive-load forms, understandable sync feedback, semantic compact icons, and restrained visual elevation.

**Architecture:** Keep the existing three-tab shell, Rust callbacks, core data model, and standard Slint widgets. Centralize icon/elevation values in `theme.slint`, then update the shell and each screen independently while preserving existing bindings. Use UI-only conditional state for progressive disclosure; do not add a new icon dependency or change persistence/sync behavior.

**Tech Stack:** Rust, Slint 1.19, `i-slint-backend-testing`, existing Fluent standard widgets, software/femtovg renderers.

**Spec:** `docs/superpowers/specs/2026-12-21-laws-of-ux-refactor-design.md`

## Global Constraints

- `crates/nest-core` remains UI-free; UI changes live in `crates/nest-ui`.
- Preserve existing `MainWindow` properties, callbacks, structs, persistence, recurrence, and sync behavior.
- Preserve the 420×640 preferred window and 360×480 minimum.
- Keep all new controls at least 48px and keyboard/assistive-technology reachable.
- Use semantic icon glyphs or simple Slint-native shapes rather than adding an icon library.
- Every icon-only control must have an accessible label; critical actions retain visible text or an adjacent text label.
- Use shared `Theme` tokens for colors, spacing, radii, and elevation; retain tonal/border fallback if renderer shadows are unreliable.
- Keep light/dark contrast and do not communicate status by color alone.
- Add or update headless tests in `crates/nest-ui/tests/ui.rs`; run `./dev check` before completion.
- New `.rs`/`.slint` files require `// SPDX-License-Identifier: GPL-3.0-or-later`; this plan creates no new source files.

## Review Focus

1. **Compact icon controls:** icon-only Refresh, Add, navigation, disclosure, Edit, and Delete controls must retain unique accessible labels and 48px targets. Test in Tasks 1–4 with `ElementHandle::find_by_accessible_label`.
2. **Sync status transitions:** initial, syncing, successful, and failed states must remain text-readable; Refresh must not allow duplicate work while status is `Syncing…`. Test in Task 1 using existing status properties and accessibility labels.
3. **Calendar comprehension:** removing the week strip must leave month selection, selected-day agenda, event editing, and Add event discoverable. Test in Task 2 by asserting no week-strip labels are needed and all remaining actions work.
4. **Progressive disclosure:** optional event/task fields must be hidden initially, revealed by an accessible More details control, and keep their existing bindings. Test in Task 3 by toggling disclosure and asserting field labels.
5. **Destructive hierarchy:** Delete must remain available, clearly distinct from Save/Cancel, and retain row-level accessible labels without introducing confirmation. Test in Tasks 3 and 4 with editor/list actions.

---

### Task 1: Theme elevation, semantic icon primitives, and app shell

**Files:**
- Modify: `crates/nest-ui/ui/theme.slint`
- Modify: `crates/nest-ui/ui/app.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `MainWindow` properties `sync-status`, `last-sync-text`, and callbacks.
- Produces: shared Theme values for compact semantic glyphs and low/high elevation; shell status text that combines current status with `last-sync-text`; accessible shell controls unchanged in name.

- [ ] **Step 1: Write the failing shell regression tests**

Add tests covering:

```rust
#[test]
fn shell_exposes_compact_actions_and_sync_timestamp() { /* ... */ }

#[test]
fn refresh_is_not_actionable_while_syncing() { /* ... */ }
```

Assert that `Refresh sync`, `Calendar`, `Tasks`, `Settings`, and `Not synced` remain discoverable, that a synced state exposes text containing both `Synced` and the current `last-sync-text`, and that the Refresh control is not actionable while `sync-status == "Syncing…"`.

- [ ] **Step 2: Run the focused tests and verify the new expectations fail**

Run:

```sh
cargo test -p nest-ui --test ui shell_exposes_compact_actions_and_sync_timestamp --locked
cargo test -p nest-ui --test ui refresh_is_not_actionable_while_syncing --locked
```

Expected: the new assertions fail because the shell currently does not combine the timestamp and does not expose a disabled/in-flight presentation.

- [ ] **Step 3: Add shared icon and elevation tokens in `theme.slint`**

Add semantic string tokens or small presentational components for the glyphs used by the UI (refresh, add, previous, next, edit, delete, back, and disclosure). Keep glyphs platform-stable and pair them with text/accessibility labels rather than using emoji. Add low shell elevation and stronger transient/editor elevation using Slint 1.19 shadow properties if supported; otherwise expose tonal surface/border tokens as the documented fallback.

- [ ] **Step 4: Refactor the app shell**

In `app.slint`:

- derive the displayed sync text from the existing `sync-status` and `last-sync-text`;
- disable Refresh while `sync-status == "Syncing…"`, while preserving `accessible-label: "Refresh sync"`;
- use compact semantic icons for Refresh and tab/navigation treatment without removing accessible tab names;
- apply low elevation to the top and bottom chrome and stronger elevation to editor overlays;
- preserve the current callbacks, tabs, max-width layout, and overlay bindings.

- [ ] **Step 5: Run the focused and existing UI tests**

Run:

```sh
cargo test -p nest-ui --test ui shell_exposes_compact_actions_and_sync_timestamp --locked
cargo test -p nest-ui --test ui refresh_is_not_actionable_while_syncing --locked
cargo test -p nest-ui --test ui --locked
```

Expected: PASS.

- [ ] **Step 6: Commit**

```sh
git add crates/nest-ui/ui/theme.slint crates/nest-ui/ui/app.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): clarify shell status and add semantic icon tokens"
```

---

### Task 2: Simplify calendar into month grid and selected-day agenda

**Files:**
- Modify: `crates/nest-ui/ui/calendar.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: Theme icon/elevation tokens and existing `CalendarScreen` properties/callbacks.
- Produces: one month-grid-to-agenda flow with accessible Previous month, Next month, Add event, and event-row actions.

- [ ] **Step 1: Write the failing calendar structure and action test**

Add `calendar_uses_month_grid_and_selected_day_agenda` that:

- selects a known date;
- asserts `Previous month`, `Next month`, and `Add event` are accessible;
- activates Next month and Add event through accessible default actions;
- creates or exposes an event row and activates its accessible edit action;
- asserts the selected-day agenda heading includes the selected date.

- [ ] **Step 2: Run the focused test and verify the structure assertion fails**

Run:

```sh
cargo test -p nest-ui --test ui calendar_uses_month_grid_and_selected_day_agenda --locked
```

Expected: FAIL against the current week-strip/agenda ordering or heading.

- [ ] **Step 3: Remove the week strip and reorder calendar content**

In `calendar.slint`, remove the `week-days` rendering block. Keep month navigation and the month grid, then render the selected-day agenda heading and events before the Add event action. Include the selected date in the heading or adjacent accessible text. Preserve `error-text`, empty state, event indicators, direct event editing, and all existing callbacks.

- [ ] **Step 4: Apply compact semantic icons and elevation**

Use the shared previous/next/add/edit glyph treatment where it saves width. Keep month navigation accessible labels and retain a visible Add event label. Use a subtle elevated or tonal treatment for the selected-day agenda/event cards, with no shadow on every individual calendar cell.

- [ ] **Step 5: Run calendar and full UI tests**

Run:

```sh
cargo test -p nest-ui --test ui calendar_uses_month_grid_and_selected_day_agenda --locked
cargo test -p nest-ui --test ui calendar_controls_and_errors_are_accessible --locked
cargo test -p nest-ui --test ui --locked
```

Expected: PASS.

- [ ] **Step 6: Commit**

```sh
git add crates/nest-ui/ui/calendar.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): simplify calendar to selected-day agenda"
```

---

### Task 3: Reduce editor cognitive load with progressive disclosure

**Files:**
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing editor properties/callbacks and Theme icon/elevation tokens.
- Produces: accessible `More details` controls with UI-only disclosure state; existing field bindings remain unchanged; separated destructive action styling.

- [ ] **Step 1: Write failing disclosure and hierarchy tests**

Add tests that:

- open a new event editor and assert essential title/start/end controls are present while recurrence is not exposed initially;
- activate `More details` and assert recurrence, repeat-until, location, and notes become accessible;
- open a new task editor and assert title/completion controls are present while optional notes/assignee/due controls are initially hidden;
- activate task `More details` and assert those fields are revealed;
- assert Save, Cancel, and Delete retain their labels and that Delete remains accessible only for existing records.

- [ ] **Step 2: Run the focused tests and verify they fail**

Run:

```sh
cargo test -p nest-ui --test ui editors_progressively_disclose_optional_fields --locked
```

Expected: FAIL because all current fields are rendered immediately and no disclosure control exists.

- [ ] **Step 3: Add UI-only disclosure state and controls**

Add local `bool` properties to `EventEditor` and `TaskEditor` for the expanded state. Use an accessible Button with a disclosure glyph and a clear `More details`/`Hide details` label. Do not rename or remove any existing `in-out` properties.

- [ ] **Step 4: Move optional fields behind disclosure**

Keep event title/start/end/all-day visible; move location, notes, recurrence, and repeat-until into the expanded section. Keep task title and Done visible; move notes, due date, and assignee into the expanded section. Preserve helper copy, validation error rendering, and all bindings.

- [ ] **Step 5: Restyle actions and editor surfaces**

Keep Save primary, Cancel neutral, and Delete destructive and visually separated. Use semantic Save/Delete/back/disclosure glyphs where they reduce width, but retain visible labels for critical actions. Apply the stronger Theme elevation to the editor surface or use its tonal/border fallback.

- [ ] **Step 6: Run editor and full UI tests**

Run:

```sh
cargo test -p nest-ui --test ui editors_progressively_disclose_optional_fields --locked
cargo test -p nest-ui --test ui --locked
```

Expected: PASS.

- [ ] **Step 7: Commit**

```sh
git add crates/nest-ui/ui/event_editor.slint crates/nest-ui/ui/tasks.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): reduce editor cognitive load"
```

---

### Task 4: Clarify task-list actions and settings connection flow

**Files:**
- Modify: `crates/nest-ui/ui/tasks.slint`
- Modify: `crates/nest-ui/ui/settings.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: Theme icon/elevation tokens and existing task/settings properties.
- Produces: compact but labeled task-row actions and settings grouped around household identity, hub connection, and sync status.

- [ ] **Step 1: Write failing task/settings presentation tests**

Extend or add tests that:

- activate the Tasks tab and assert `Add task`, `Edit <title>`, and `Delete <title>` remain accessible;
- activate Settings and assert Household, Connect to home hub, Save, and Sync status text are discoverable;
- assert the existing helper text for hub address and pairing key remains present;
- assert the first-run sync copy remains `Never synced`.

- [ ] **Step 2: Run focused tests and verify any new labels fail**

Run:

```sh
cargo test -p nest-ui --test ui settings_and_task_actions_are_clear --locked
```

Expected: FAIL for the new grouping/status labels before implementation.

- [ ] **Step 3: Refine task-row action hierarchy**

Keep 48px row controls, use compact Edit/Delete glyphs where space is constrained, retain unique accessible labels, and make Delete visually destructive but secondary to completion and editing. Keep the existing immediate-delete behavior; do not add confirmation.

- [ ] **Step 4: Refine settings copy and grouping**

Rename or supplement section headings with user-facing language such as Household, Connect to home hub, and Sync status. Add concise explanatory text for why the hub address and pairing key are needed. Keep the current properties and Save callback unchanged. Add current sync status to Settings only if the existing binding can expose it without changing core behavior; otherwise keep the timestamp card and actionable error text.

- [ ] **Step 5: Apply restrained elevation**

Use elevation for the settings status card and primary connection/save grouping only where it improves grouping. Do not apply a shadow to every field or row.

- [ ] **Step 6: Run task/settings and full checks**

Run:

```sh
cargo test -p nest-ui --test ui settings_and_task_actions_are_clear --locked
cargo test -p nest-ui --test ui settings_screen_exposes_accessible_controls --locked
cargo test -p nest-ui --test ui tasks_screen_exposes_accessible_row_actions --locked
./dev check
```

Expected: all tests and checks pass.

- [ ] **Step 7: Commit**

```sh
git add crates/nest-ui/ui/tasks.slint crates/nest-ui/ui/settings.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): clarify task actions and household setup"
```

---

### Task 5: Manual visual verification and final regression review

**Files:**
- Modify only if verification exposes a defect in the preceding tasks.
- Test: existing UI test suite and manual desktop run.

- [ ] **Step 1: Run the complete automated verification**

Run:

```sh
./dev check
```

Expected: formatting, clippy, tests, licensing, and project checks pass.

- [ ] **Step 2: Run the desktop app in the available system theme**

Run:

```sh
./dev run
```

Review at 420×640 and a wider desktop size:

- shell status and timestamp are readable in light and dark themes;
- icons render as intended and retain text/accessibility semantics;
- shell/editor elevation is subtle and does not reduce contrast;
- calendar has no week-strip duplication and the selected-day agenda is obvious;
- essential editor fields fit without scrolling before optional details;
- Delete cannot be mistaken for Save;
- settings reads as household setup rather than raw developer configuration.

- [ ] **Step 3: Fix only verified defects and rerun checks**

Keep fixes within the approved design. Rerun the focused test for the affected surface and then `./dev check`.

- [ ] **Step 4: Commit any verification fixes**

```sh
git add crates/nest-ui/ui crates/nest-ui/tests/ui.rs
git commit -m "fix(ui): resolve final UX verification issues"
```
