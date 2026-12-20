# Modern UI/UX Pass Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Nest's UI readable in light and dark system themes and apply a consistent modern, accessible visual system across the app shell, calendar, tasks, editors, and settings without changing functionality or data bindings.

**Architecture:** Add a single Slint design-token global plus small shared components in `ui/theme.slint`, derived from Slint's `Palette`/`ColorScheme`. Restyle each screen and editor to use those tokens, keep the existing properties/callbacks and model structs unchanged, and add accessible labels and headless accessibility-action tests.

**Tech Stack:** Rust 1.90, Slint 1.19 (Fluent std-widgets, software/femtovg renderers), `i-slint-backend-testing` headless UI tests.

**Spec:** `docs/superpowers/specs/2026-12-20-modern-ui-design.md`

## Global Constraints

- Slint remains pinned at `=1.19.0`; do not add dependencies or change Cargo manifests.
- `crates/nest-core` stays pure logic; UI changes live in `crates/nest-ui/ui/` and tests in `crates/nest-ui/tests/ui.rs`.
- Every new `.slint` file starts with `// SPDX-License-Identifier: GPL-3.0-or-later`.
- Preserve all existing `MainWindow` properties, callbacks, struct fields (`EventRow`, `DayCell`, `TaskRow`), and backend behavior in `crates/nest-ui/src/lib.rs`.
- Preserve the mobile-first 420×640 window, min 360×480, and 48px minimum interactive target height.
- All colors used by screens/editors must come from `Theme`/Slint palette tokens; do not hardcode light or dark hex colors outside `theme.slint`.
- Use Conventional Commits for each task.
- Run `./dev check` before claiming completion.

## Review Focus

1. **Dark system theme readability** — with `ColorScheme.dark` active, every screen/editor shows high-contrast text on surfaces and controls match the theme; no hardcoded light panel colors remain in screens. Verified by the token grep step and manual dark-session run in Task 4.
2. **Calendar errors are invisible today** — invalid date/month errors set `error-text` but `CalendarScreen` does not accept/render it. Verified by the accessible error-banner assertion in Task 2.
3. **Glyph-only and repeated-row actions are unlabeled to assistive tech** — `‹`, `›`, `Refresh`, tab buttons, and per-row Edit/Delete need unique accessible labels; activating them via accessibility default action must still trigger the callback. Verified in Tasks 1–3.
4. **Initial/empty sync status** — unpaired startup leaves `sync-status` blank; the app bar should show a readable fallback and expose it to assistive tech. Verified in Task 1.
5. **Settings controls remain labeled and discoverable** — after regrouping settings, the Settings tab still exposes identity, names, hub, key, Save, and sync status labels to assistive tech, and existing persistence tests still pass. Verified in Task 4.

---

### Task 1: Theme tokens, shared components, and accessible app shell

**Files:**
- Create: `crates/nest-ui/ui/theme.slint`
- Modify: `crates/nest-ui/ui/app.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `MainWindow` properties/callbacks in `app.slint`; Slint `Palette`, `ColorScheme`, `StyleMetrics`.
- Produces: `import { Theme, ErrorBanner, FieldLabel, PageTitle, SectionTitle } from "theme.slint";`
  - `Theme` global properties: `dark: bool`, `background/surface/surface-muted/text/text-secondary/text-tertiary/border/accent/accent-text/accent-soft/danger/danger-surface/success/success-surface` (`brush`), `radius-sm: 6px`, `radius-md: 10px`, `radius-lg: 14px`, `space-xs: 4px`, `space-sm: 8px`, `space-md: 12px`, `space-lg: 16px`, `space-xl: 24px`, `touch-target: 48px`, `page-max-width: 560px`, `title-size: 26px`, `section-size: 16px`, `body-size: 15px`, `caption-size: 13px`.
  - `ErrorBanner` component: `in property <string> text;` hidden when empty, danger surface/border, wrapping text.
  - `FieldLabel` component: `in property <string> text;` (inherits or wraps `Text`, caption size, secondary color, weight 500).
  - `PageTitle` and `SectionTitle` components: `in property <string> text;` styled with `Theme.title-size`/700 and `Theme.section-size`/600, primary text color.
  - `app.slint` sets accessible labels: `Refresh sync` on Refresh button, tab labels `Calendar`, `Tasks`, `Settings`, and app bar status shows `sync-status` or `"Not synced"` when empty.
- Test helper in `crates/nest-ui/tests/ui.rs`:
  ```rust
  use i_slint_backend_testing::ElementHandle;

  fn has_accessible_label(ui: &nest_ui::MainWindow, label: &str) -> bool {
      ElementHandle::find_by_accessible_label(ui, label).next().is_some()
  }
  ```

- [ ] **Step 1: Write the failing accessibility test**

Add `main_window_exposes_accessible_shell_controls` to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn main_window_exposes_accessible_shell_controls() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    for label in ["Refresh sync", "Calendar", "Tasks", "Settings", "Not synced"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p nest-ui --test ui main_window_exposes_accessible_shell_controls --locked`
Expected: FAIL (missing `Refresh sync` / `Not synced` labels).

- [ ] **Step 3: Create `crates/nest-ui/ui/theme.slint`**

Define the `Theme` global with the exact token names/values above, using `Theme.dark: Palette.color-scheme == ColorScheme.dark`; use `Palette.background`/`Palette.foreground`/`Palette.alternate-background`/`Palette.accent-background`/`Palette.accent-foreground` where available, and dark/light pairs for the extra tokens (`surface`, `border`, secondary/tertiary text, accent-soft, danger/success and their surfaces) with WCAG-AA contrast on `background`/`surface` (dark surface `#242424`, light surface `#ffffff`; dark text secondary `#FFFFFFC9`, light `#00000099`; dark border `#FFFFFF1F`, light `#0000001A`; danger dark `#FF99A4` / light `#C42B1C`; success dark `#6CCB5F` / light `#0F7B0F`). Add `ErrorBanner`, `FieldLabel`, `PageTitle`, `SectionTitle` components as specified in Interfaces.

- [ ] **Step 4: Restyle `app.slint` shell**

Import the theme components. Set the window/content backgrounds to `Theme.background`. Replace the top bar with a 64px `Theme.surface` strip (1px bottom border via nested Rectangle), containing `PageTitle`-styled `"Nest"` (or 20px/700 title), the sync status text (fallback `"Not synced"` when `sync-status == ""`, colored `success` for `"Synced"`, `accent` for `"Syncing…"`, `text-secondary` when empty, `danger` otherwise; `overflow: elide`, `horizontal-stretch: 1`), and `Button { text: "Refresh"; accessible-label: "Refresh sync"; height: 48px; width: 92px; }`. Replace the bottom bar with a 64px `Theme.surface` strip with 1px top border, padding 8px/spacing 8px, and three 48px-tall tab `Button`s with `horizontal-stretch: 1`, `primary: root.current-tab == <index>`, and the existing click handlers; keep text labels `Calendar`, `Tasks`, `Settings`. Constrain screen content to `min(root.width, Theme.page-max-width)` centered horizontally via an absolutely positioned wrapper (`x: max(0px, (root.width - Theme.page-max-width) / 2)`) so desktop windows have a readable measure. Wrap `EventEditor`/`TaskEditor` overlays in a `Theme.background` Rectangle with the same centered max-width rectangle, preserving all property/callback bindings. Pass `error-text: root.error-text` into `CalendarScreen`.

- [ ] **Step 5: Run the test to verify it passes**

Run: `cargo test -p nest-ui --test ui main_window_exposes_accessible_shell_controls --locked`
Expected: PASS.

- [ ] **Step 6: Run existing UI tests**

Run: `cargo test -p nest-ui --test ui --locked`
Expected: all tests pass.

- [ ] **Step 7: Commit**

```bash
git add crates/nest-ui/ui/theme.slint crates/nest-ui/ui/app.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): add theme tokens and accessible app shell"
```

---

### Task 2: Restyle calendar and event editor

**Files:**
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: `Theme`, `ErrorBanner`, `FieldLabel`, `PageTitle`, `SectionTitle` from `theme.slint`; `CalendarScreen` receives `in property <string> error-text: "";` from `app.slint`.
- Produces: accessible labels `"Previous month"`, `"Next month"`, `"Add event"`, and accessible event error text rendering for `error-text`.

- [ ] **Step 1: Write the failing calendar accessibility/error test**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn calendar_controls_and_errors_are_accessible() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());
    assert_eq!(ui.get_view_month().as_str(), "2027-05");

    for label in ["Previous month", "Next month", "Add event"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
    let next = ElementHandle::find_by_accessible_label(&ui, "Next month")
        .next()
        .expect("next month button");
    next.invoke_accessible_default_action();
    assert_eq!(ui.get_view_month().as_str(), "2027-06");

    let add = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event button");
    add.invoke_accessible_default_action();
    assert!(ui.get_editor_open());

    ui.set_error_text("Invalid date; use YYYY-MM-DD".into());
    assert!(has_accessible_label(&ui, "Invalid date; use YYYY-MM-DD"));
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p nest-ui --test ui calendar_controls_and_errors_are_accessible --locked`
Expected: FAIL (missing `Previous month` label, then missing error rendering).

- [ ] **Step 3: Restyle `calendar.slint`**

Use `Theme.background` for root and `padding: Theme.space-md; spacing: Theme.space-md;` in the `ScrollView` content. Add `in property <string> error-text: "";` and render `ErrorBanner { text: root.error-text; }` near the top. Add `PageTitle { text: "Calendar"; }`, then a month row (`height: 48px; spacing: Theme.space-sm`) with 48×48 previous/next `Button`s (`text: "‹"` / `"›"`, `accessible-label: "Previous month"` / `"Next month"`), and a centered 18px/600 month title colored `Theme.text` with `horizontal-stretch: 1`. Weekday header labels: 12px, 600, `Theme.text-secondary`. Month cells: selected cell background `Theme.accent` with `Theme.accent-text` day/dot; unselected text `Theme.text`, dot `Theme.accent`; radius `Theme.radius-sm`; keep 48px height. Week strip cards: selected uses `Theme.accent`/`Theme.accent-text`, unselected uses `Theme.surface` with 1px `Theme.border`; radius `Theme.radius-sm`. Add event `Button` stays primary, 48px tall. Section title uses `SectionTitle { text: "Events"; }`. Empty state is a padded `Theme.surface` card with 1px `Theme.border`, `Theme.radius-md`, and `"No events on this day."` in `Theme.text-secondary`. Event rows: 64px `Theme.surface` cards with 1px `Theme.border`, `Theme.radius-md`, padding 12px, title 15px/600 `Theme.text` elided, metadata 13px `Theme.text-secondary` elided, and `TouchArea` with `accessible-role: button; accessible-label: row.title + ", " + row.time;`.

- [ ] **Step 4: Restyle `event_editor.slint`**

Use `Theme.background`, content padding `Theme.space-lg`, spacing `Theme.space-md`. Use `PageTitle` for `"Edit event"`/`"New event"`. Replace inline labels with `FieldLabel`, and add tertiary helper text where the format is needed: `"YYYY-MM-DD HH:MM"` under Start and End, `"YYYY-MM-DD, optional"` under Repeat until. Keep 48px `LineEdit`s and `ComboBox`; change Notes to a `TextEdit { height: 88px; text <=> root.editor-notes; placeholder-text: "Notes"; }`. Keep `CheckBox` 48px. Replace inline error text with `ErrorBanner { text: root.error-text; }`. Keep the bottom `HorizontalBox` (height 48px, spacing 8px) with `Cancel`, conditional `Delete`, and primary `Save`, all 48px.

- [ ] **Step 5: Run the new test and existing UI tests**

Run: `cargo test -p nest-ui --test ui calendar_controls_and_errors_are_accessible --locked`
Expected: PASS.
Run: `cargo test -p nest-ui --test ui --locked`
Expected: all tests pass.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/calendar.slint crates/nest-ui/ui/event_editor.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): restyle calendar and event editor"
```

---

### Task 3: Restyle tasks and task editor

**Files:**
- Modify: `crates/nest-ui/ui/tasks.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: `Theme`, `ErrorBanner`, `FieldLabel`, `PageTitle`, `SectionTitle` from `theme.slint`; `TasksScreen`/`TaskEditor` existing properties/callbacks unchanged.
- Produces: accessible per-row actions labeled `"Edit " + row.title` and `"Delete " + row.title`; `Tasks` tab activation remains functional.

- [ ] **Step 1: Write the failing tasks accessibility test**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn tasks_screen_exposes_accessible_row_actions() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .next()
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Add task"));

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    assert_eq!(ui.get_error_text().as_str(), "");
    assert!(has_accessible_label(&ui, "Edit Buy milk"));
    assert!(has_accessible_label(&ui, "Delete Buy milk"));
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p nest-ui --test ui tasks_screen_exposes_accessible_row_actions --locked`
Expected: FAIL (missing per-row `Edit Buy milk`/`Delete Buy milk` labels).

- [ ] **Step 3: Restyle `tasks.slint` `TasksScreen`**

Use `Theme.background`, content padding `Theme.space-lg`, spacing `Theme.space-md`. Add `PageTitle { text: "Tasks"; }`; primary `Add task` button 48px with `horizontal-stretch: 1`. Replace inline error with `ErrorBanner { text: root.error-text; }`. Style empty state as a `Theme.surface` card with `Theme.border`, `Theme.radius-md`, padding `Theme.space-md`, showing `"No tasks yet."` in `Theme.text-secondary` plus a secondary line `"Add a task to share it with your household."` in `Theme.text-tertiary`. Task rows: 64px `Theme.surface` cards with 1px `Theme.border` and `Theme.radius-md`, `padding: Theme.space-sm`, spacing `Theme.space-sm`; `CheckBox` 48×48; title 15px, weight 600 when open / 400 when done, color `Theme.text` or `Theme.text-tertiary` when done, elided; metadata 13px `Theme.text-secondary`; `Edit` 48px button with `accessible-label: "Edit " + row.title`; `Delete` 48px button with `accessible-label: "Delete " + row.title`.

- [ ] **Step 4: Restyle `TaskEditor`**

Use `Theme.background`, padding `Theme.space-lg`, spacing `Theme.space-md`. Use `PageTitle` for `"Edit task"`/`"New task"`. Use `FieldLabel` for Title, Notes, Due date, Assignee. Add helper `"YYYY-MM-DD, optional"` under Due date. Keep Title/Due `LineEdit`s 48px, Notes `TextEdit { height: 88px; text <=> root.task-editor-notes; placeholder-text: "Notes"; }`, Done `CheckBox` 48px, Assignee `ComboBox` 48px. Replace inline error with `ErrorBanner { text: root.error-text; }`. Keep 48px action row with `Cancel`, conditional `Delete`, primary `Save`.

- [ ] **Step 5: Run the new test and existing UI tests**

Run: `cargo test -p nest-ui --test ui tasks_screen_exposes_accessible_row_actions --locked`
Expected: PASS.
Run: `cargo test -p nest-ui --test ui --locked`
Expected: all tests pass.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/tasks.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): restyle tasks and task editor"
```

---

### Task 4: Restyle settings and verify the whole UI

**Files:**
- Modify: `crates/nest-ui/ui/settings.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: `Theme`, `ErrorBanner`, `FieldLabel`, `PageTitle`, `SectionTitle` from `theme.slint`; existing `SettingsScreen` properties/callback unchanged.
- Produces: grouped settings sections and accessible Save/last-sync/identity controls.

- [ ] **Step 1: Write the failing settings accessibility test**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn settings_screen_exposes_accessible_controls() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .next()
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();

    for label in ["Settings", "I am person B", "Save", "Never synced"] {
        assert!(
            has_accessible_label(&ui, label),
            "missing accessible label {label:?}"
        );
    }
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p nest-ui --test ui settings_screen_exposes_accessible_controls --locked`
Expected: FAIL if `"Settings"`/`"Never synced"` are not visible/accessible before restyle; if it passes due to existing text, continue to Step 3 and keep it as a regression test.

- [ ] **Step 3: Restyle `settings.slint`**

Use `Theme.background`, content padding `Theme.space-lg`, spacing `Theme.space-md`. Add `PageTitle { text: "Settings"; }`. Group fields:
- `SectionTitle { text: "Household"; }`, `CheckBox { text: "I am person B"; }` 48px, `FieldLabel` + 48px `LineEdit` for Person A name and Person B name.
- `SectionTitle { text: "Home hub"; }`, `FieldLabel { text: "Hub address"; }` with tertiary helper `"Hostname or IP and port, e.g. 192.168.1.10:7777"` and 48px `LineEdit` placeholder `"host:port"`; `FieldLabel { text: "Pairing key"; }` with tertiary helper `"64 hex characters"` and 48px `LineEdit` placeholder `"64 hex characters"`.
- `ErrorBanner { text: root.error-text; }`, then primary `Save` button 48px with `horizontal-stretch: 1`.
- `SectionTitle { text: "Sync status"; }` and a `Theme.surface` card (1px `Theme.border`, `Theme.radius-md`, padding `Theme.space-md`) showing `root.last-sync-text` in `Theme.text-secondary`, 14px, wrapping as needed.

- [ ] **Step 4: Verify all tests and checks**

Run: `./dev check`
Expected: SPDX check passes, `cargo fmt --check` passes, clippy with `-D warnings` passes, all workspace tests pass (or only the cargo-deny skipped note appears).

- [ ] **Step 5: Verify no hardcoded screen colors remain and dark theme renders readably**

Run: `grep -RnE "#(fafafa|ffffff|eeeeee|e8e8e8|1a1a1a|666666|555555|c62828|1976d2|bbdefb)" crates/nest-ui/ui --exclude=theme.slint`
Expected: no output (all screen colors come from `Theme`/palette tokens).

On this machine (`gsettings` dark theme, portal `color-scheme` dark), launch the desktop app with a throwaway data dir and inspect that the top bar, calendar, tasks, editors, and settings show readable light-on-dark text and matching controls:

```bash
NEST_DATA_DIR="$(mktemp -d)" timeout 10 cargo run -p nest-ui --bin nest --locked
```

Expected: the window opens (or exits cleanly at timeout) with no panic and readable dark-theme colors; check the same window in light theme if a light session is available.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/settings.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): restyle settings and verify UI"
```
