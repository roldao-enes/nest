# Laws of UI Improvements Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Apply the P0, P1, and P2 suggestions from the Laws of UI review to make Nest’s UI consistent, accessible, and easier to scan without changing its data model or sync behavior.

**Architecture:** Keep the existing Slint screens and Rust callbacks. Centralize the remaining visual rules in `theme.slint`, add shared shell/screen spacing rules in `app.slint`, then update each screen independently with headless UI tests. UI-only state handles disclosure and error clearing; core, persistence, and sync remain unchanged.

**Tech Stack:** Rust, Slint 1.19 (pinned), existing Fluent standard widgets, `i-slint-backend-testing`.

**Spec:** `docs/superpowers/specs/2026-12-21-laws-of-ui-review.md`

## Global Constraints

- UI changes stay in `crates/nest-ui`; never import Slint in `nest-core`.
- Preserve existing `MainWindow` callbacks, editor bindings, persistence format, recurrence, and sync behavior.
- Preserve the 420×640 preferred window and 360×480 minimum.
- Keep all interactive controls at least 48×48px, with accessible labels and keyboard reachability.
- Keep light/dark contrast at WCAG AA or better for normal text; do not communicate state by color alone.
- Use shared `Theme` tokens for colors, spacing, radii, sizes, and elevation.
- Every new `.slint` file needs `// SPDX-License-Identifier: GPL-3.0-or-later`.
- Run `./dev check` before completion; use Conventional Commits for each task.
- The current working tree contains uncommitted Overview/Laws of UX changes; commit or stash them before executing this plan so each task commit is isolated.

## Review Focus

- Keyboard-only focus and activation on custom controls (Refresh, tabs, icon buttons, task rows): every control must show a visible focus state and activate with Space/Return.
- Minimum 360×480 window: the 7-column month grid must keep 48px cells and the pinned “Add event” action must remain visible without overlapping the tab bar.
- Reopening an event/task that already has optional values (location, notes, recurrence, due date, assignee): those values must be visible without an extra disclosure tap.
- Long sync status/timestamps and stale errors: status must not hide critical state at 360px, and cancelling or switching tabs must not leave a stale error banner.
- Configured vs unconfigured home hub in Settings: collapse connection fields only when both address and key are saved; editing and saving must still work.

---

### Task 1: Accessibility floor — touch targets, contrast, focus states

**Files:**
- Modify: `crates/nest-ui/ui/theme.slint`
- Modify: `crates/nest-ui/ui/app.slint`
- Modify: `crates/nest-ui/ui/calendar.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `Theme` tokens and `IconButton`, `DestructiveButton`, `Tab` components.
- Produces: `Theme.text-tertiary` (light `#0000008A`), `Theme.border` (light `#0000003D`, dark `#FFFFFF3D`), `Theme.page-gutter: 12px`, `Theme.page-padding: 16px`, `Theme.section-gap: 24px`, `Theme.screen-title-size: 20px`, `Theme.emphasis-size: 18px`, `Theme.focus-ring-width: 2px`; custom controls gain visible focus/keyboard activation and 48px minimum targets.

- [ ] **Step 1: Write failing touch-target tests**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn shell_controls_meet_touch_target() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));

    let refresh = ElementHandle::find_by_accessible_label(&ui, "Refresh sync")
        .next()
        .expect("refresh button");
    let size = refresh.size();
    assert!(size.width >= 48.0 && size.height >= 48.0, "refresh is {}x{}", size.width, size.height);

    for label in ["Overview", "Calendar", "Tasks", "Settings"] {
        let tab = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
            .unwrap_or_else(|| panic!("missing {label} tab"));
        assert!(tab.size().height >= 48.0, "{label} tab is too short");
    }
}

#[test]
fn calendar_controls_meet_touch_target() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());

    for label in ["Previous month", "Next month"] {
        let button = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
            .unwrap_or_else(|| panic!("missing {label}"));
        let size = button.size();
        assert!(size.width >= 48.0 && size.height >= 48.0, "{label} is {}x{}", size.width, size.height);
    }

    let cell = ElementHandle::find_by_accessible_label(&ui, "2027-05-10")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("day cell");
    let size = cell.size();
    assert!(size.width >= 48.0 && size.height >= 48.0, "day cell is {}x{}", size.width, size.height);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p nest-ui --test ui shell_controls_meet_touch_target --locked`
Run: `cargo test -p nest-ui --test ui calendar_controls_meet_touch_target --locked`
Expected: FAIL — Refresh is 44×44, month navigation is 40×40, and day cells are 40px high.

- [ ] **Step 3: Update `theme.slint` tokens and controls**

In `crates/nest-ui/ui/theme.slint`:

- Change `text-tertiary` light value to `#0000008A` (about 4.5:1 on white); keep dark `#FFFFFF8A`.
- Strengthen `border`: `dark ? #FFFFFF3D : #0000003D`.
- Add tokens: `page-gutter: 12px`, `page-padding: 16px`, `section-gap: 24px`, `screen-title-size: 20px`, `emphasis-size: 18px`, `focus-ring-width: 2px`.
- Give `IconButton` `min-width: Theme.touch-target; min-height: Theme.touch-target;`, a subtle resting background (`Theme.surface-muted.with_alpha(0.55)`), and a `FocusScope` with `forward-focus`, Space/Return activation, and a 2px accent focus border. Do not break the existing `accessible-label`/`accessible-action-default`.
- Give `DestructiveButton` the same focus treatment and `min-height: Theme.touch-target`.

- [ ] **Step 4: Update shell and calendar sizes**

In `crates/nest-ui/ui/app.slint`:

- Set top bar height to `56px` and Refresh `IconButton` width/height to `Theme.touch-target` (48px).
- Add focus/keyboard handling to `Tab` using a `FocusScope` and accent focus border; keep the 56px tab height.

In `crates/nest-ui/ui/calendar.slint`:

- Change Previous/Next month buttons to `width: Theme.touch-target; height: Theme.touch-target;`.
- Change month grid row/cell height from `40px` to `Theme.touch-target` (48px).

- [ ] **Step 5: Run focused tests and full UI tests**

Run: `cargo test -p nest-ui --test ui shell_controls_meet_touch_target --locked`
Run: `cargo test -p nest-ui --test ui calendar_controls_meet_touch_target --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --test ui --locked`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/theme.slint crates/nest-ui/ui/app.slint crates/nest-ui/ui/calendar.slint crates/nest-ui/tests/ui.rs
git commit -m "fix(ui): meet touch target and contrast floor"
```

---

### Task 2: Consistent feedback, error clearing, and concise sync status

**Files:**
- Modify: `crates/nest-ui/ui/app.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Modify: `crates/nest-ui/src/lib.rs`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `sync-status`, `last-sync-text`, `error-text`, and `MainWindow` callbacks.
- Produces: `MainWindow` property `in-out property <string> last-sync-short: "";`; `lib.rs` helper `fn last_sync_short(last_sync_ms: Option<u64>, now_ms: u64) -> String`; `last_sync_text(None)` returns `"Not synced"`.

- [ ] **Step 1: Write failing tests**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn cancelling_editors_and_switching_tabs_clear_stale_errors() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();

    ui.invoke_new_task();
    ui.set_error_text("Title is required".into());
    ui.invoke_cancel_task_edit();
    assert_eq!(ui.get_error_text().as_str(), "");

    ui.set_error_text("Invalid date".into());
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    assert_eq!(ui.get_error_text().as_str(), "");
}

#[test]
fn sync_status_copy_uses_short_timestamp() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_last_sync_short("2 minutes ago".into());
    ui.set_sync_status("Synced".into());
    assert!(has_accessible_label(&ui, "Synced · 2 minutes ago"));
}
```

Also update existing assertions expecting `"Never synced"` to expect `"Not synced"` and update `shell_exposes_compact_actions_and_sync_timestamp` to set `last_sync_short` instead of `last_sync_text`.

- [ ] **Step 2: Run focused tests to verify they fail**

Run: `cargo test -p nest-ui --test ui cancelling_editors_and_switching_tabs_clear_stale_errors --locked`
Run: `cargo test -p nest-ui --test ui sync_status_copy_uses_short_timestamp --locked`
Expected: FAIL — stale errors remain and `last-sync-short` does not exist.

- [ ] **Step 3: Implement error clearing and concise status**

In `crates/nest-ui/src/lib.rs`:

- Add `fn last_sync_short(last_sync_ms: Option<u64>, now_ms: u64) -> String`: `None` → `"Not synced"`; under 60s → `"just now"`; minutes → `"N min ago"`; hours → `"N h ago"`; days → `"N d ago"`.
- Change `last_sync_text(None)` from `"Never synced"` to `"Not synced"`.
- In `build_window_with`, set `last_sync_short` from the saved timestamp; in `apply_sync_result` success, set it to `last_sync_short(Some(now), now)`.
- In `on_cancel_edit` and `on_cancel_task_edit`, set `error_text` to `""`.
- Add unit tests for `last_sync_short` covering `None`, `just now`, minutes, hours, and days.

In `crates/nest-ui/ui/app.slint`:

- Change `sync-status-label` to use `last-sync-short`: `"Synced · " + root.last-sync-short` when synced and non-empty, otherwise `root.sync-status` / `"Not synced"`.
- In each tab's `activated` callback, set `root.error-text = ""` before/after changing `current-tab`.

In `crates/nest-ui/ui/tasks.slint`:

- Move the `ErrorBanner` to the top of the screen content, before the Add task button, so screen-level errors have one placement.

- [ ] **Step 4: Run focused tests and full UI tests**

Run: `cargo test -p nest-ui --test ui cancelling_editors_and_switching_tabs_clear_stale_errors --locked`
Run: `cargo test -p nest-ui --test ui sync_status_copy_uses_short_timestamp --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/app.slint crates/nest-ui/ui/tasks.slint crates/nest-ui/src/lib.rs crates/nest-ui/tests/ui.rs
git commit -m "fix(ui): clear stale errors and simplify sync status"
```

---

### Task 3: Expand populated optional fields when editing

**Files:**
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing editor properties `editor-location`, `editor-notes`, `editor-recurrence`, `editor-recurrence-until`, `task-editor-notes`, `task-editor-due`, `task-editor-assignee`.
- Produces: editor-local `has-optional-values` and `details-expanded` bound to whether saved optional data exists.

- [ ] **Step 1: Write failing tests**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn editing_populated_records_expands_optional_details() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_zone("UTC".into());

    ui.invoke_new_event();
    ui.set_editor_title("Dentist".into());
    ui.set_editor_start("2027-05-10 09:00".into());
    ui.set_editor_end("2027-05-10 10:00".into());
    ui.set_editor_location("Clinic".into());
    ui.set_editor_notes("Bring card".into());
    ui.invoke_save_event();
    let event_id = ui.get_day_events().iter().next().expect("saved event").id;
    ui.invoke_edit_event(event_id);
    assert!(has_accessible_label(&ui, "Location"));
    assert!(has_accessible_label(&ui, "Notes"));
    ui.invoke_cancel_edit();

    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.set_task_editor_due("2027-05-12".into());
    ui.set_task_editor_assignee(1);
    ui.invoke_save_task();
    let task_id = ui.get_task_rows().iter().next().expect("saved task").id;
    ui.invoke_edit_task(task_id);
    assert!(has_accessible_label(&ui, "Due date"));
    assert!(has_accessible_label(&ui, "Assignee"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p nest-ui --test ui editing_populated_records_expands_optional_details --locked`
Expected: FAIL — optional fields stay hidden behind collapsed “More details”.

- [ ] **Step 3: Bind disclosure to existing data**

In `crates/nest-ui/ui/event_editor.slint`:

```slint
property <bool> has-optional-values: root.editor-location != ""
    || root.editor-notes != ""
    || root.editor-recurrence > 0
    || root.editor-recurrence-until != "";
property <bool> details-expanded: root.has-optional-values;
```

In `crates/nest-ui/ui/tasks.slint` (`TaskEditor`):

```slint
property <bool> has-optional-values: root.task-editor-notes != ""
    || root.task-editor-due != ""
    || root.task-editor-assignee > 0;
property <bool> details-expanded: root.has-optional-values;
```

Keep the existing “More details”/“Hide details” toggle behavior; assignment in the click handler still overrides the initial binding.

- [ ] **Step 4: Run focused and existing editor tests**

Run: `cargo test -p nest-ui --test ui editing_populated_records_expands_optional_details --locked`
Run: `cargo test -p nest-ui --test ui editors_progressively_disclose_optional_fields --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/event_editor.slint crates/nest-ui/ui/tasks.slint crates/nest-ui/tests/ui.rs
git commit -m "fix(ui): expand populated optional fields when editing"
```

---

### Task 4: Shared screen scaffold — alignment, headings, spacing, elevation

**Files:**
- Modify: `crates/nest-ui/ui/app.slint`
- Modify: `crates/nest-ui/ui/overview.slint`
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Modify: `crates/nest-ui/ui/settings.slint`
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: Task 1 `Theme` tokens (`page-gutter`, `page-padding`, `section-gap`, `screen-title-size`).
- Produces: `MainWindow` private property `screen-title` derived from `current-tab`; app bar title `accessible-label: "Current screen: " + root.screen-title`; all screens use the same page gutter/padding and section spacing.

- [ ] **Step 1: Write failing scaffold tests**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn app_bar_shows_current_destination() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    assert!(has_accessible_label(&ui, "Current screen: Overview"));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Current screen: Calendar"));
}

#[test]
fn app_bar_aligns_with_content_column_at_wide_width() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(800.0, 640.0));

    let content = ElementHandle::find_by_accessible_label(&ui, "Overview content")
        .next()
        .expect("overview content");
    let refresh = ElementHandle::find_by_accessible_label(&ui, "Refresh sync")
        .next()
        .expect("refresh button");
    let cpos = content.absolute_position();
    let csize = content.size();
    let rpos = refresh.absolute_position();
    let rsize = refresh.size();
    assert!(
        rpos.x >= cpos.x && rpos.x + rsize.width <= cpos.x + csize.width,
        "refresh {}..{} outside content {}..{}",
        rpos.x,
        rpos.x + rsize.width,
        cpos.x,
        cpos.x + csize.width
    );
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p nest-ui --test ui app_bar_shows_current_destination --locked`
Run: `cargo test -p nest-ui --test ui app_bar_aligns_with_content_column_at_wide_width --locked`
Expected: FAIL — app bar says “Nest” and spans the full width.

- [ ] **Step 3: Implement the shared scaffold**

In `crates/nest-ui/ui/app.slint`:

- Add `property <string> screen-title: root.current-tab == 0 ? "Overview" : (root.current-tab == 1 ? "Calendar" : (root.current-tab == 2 ? "Tasks" : "Settings"));`.
- Replace the app bar `Text { text: "Nest"; }` with the screen title using `font-size: Theme.screen-title-size; font-weight: 700; accessible-label: "Current screen: " + root.screen-title;`. Keep window title `"Nest"`.
- Wrap the top bar `HorizontalBox` in a centered container constrained to `Theme.page-max-width`, matching the content/tab bar alignment.

In all screen files, use `padding-left/right: Theme.page-gutter; padding-top/bottom: Theme.page-padding;` (Calendar keeps 12px side gutter so 7 cells stay 48px at 360px width).

In `overview.slint`, add a 12px spacer before the “Open tasks” heading so the gap becomes 24px. In `calendar.slint`, add an 8px spacer before the “Events on the …” heading. In `settings.slint`, use `spacing: Theme.section-gap` between section groups (Task 6 will complete the grouping). In editors, use the same gutter/padding.

Remove `drop-shadow-*` properties from static list/status cards in `overview.slint`, `calendar.slint`, and `settings.slint`; keep shadows only on shell chrome and editor overlays.

- [ ] **Step 4: Run scaffold and full UI tests**

Run: `cargo test -p nest-ui --test ui app_bar_shows_current_destination --locked`
Run: `cargo test -p nest-ui --test ui app_bar_aligns_with_content_column_at_wide_width --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --test ui --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/app.slint crates/nest-ui/ui/overview.slint crates/nest-ui/ui/calendar.slint crates/nest-ui/ui/tasks.slint crates/nest-ui/ui/settings.slint crates/nest-ui/ui/event_editor.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): align shell and unify screen spacing"
```

---

### Task 5: Primary/destructive actions and task-row editing

**Files:**
- Modify: `crates/nest-ui/ui/tasks.slint`
- Modify: `crates/nest-ui/ui/overview.slint`
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/ui/app.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `edit-task`, `delete-task`, `new-event` callbacks.
- Produces: task rows use a full-row `TouchArea` with `accessible-label: "Edit " + title + " (task " + id + ")"`; row Delete icons are removed from Tasks and Overview (Delete remains in the editor); Calendar’s “Add event” is pinned outside the scroll view; Tasks’ “Add task” is primary.

- [ ] **Step 1: Write failing tests and update row-action expectations**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn task_row_opens_editor_and_delete_lives_in_editor() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    let tasks_tab = ElementHandle::find_by_accessible_label(&ui, "Tasks")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("tasks tab");
    tasks_tab.invoke_accessible_default_action();
    ui.invoke_new_task();
    ui.set_task_editor_title("Buy milk".into());
    ui.invoke_save_task();
    let id = ui.get_task_rows().iter().next().expect("task").id;

    let row = ElementHandle::find_by_accessible_label(&ui, &format!("Edit Buy milk (task {id})"))
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("task row action");
    assert!(row.size().width >= 200.0, "task row target is only {}", row.size().width);
    assert!(!has_accessible_label(&ui, &format!("Delete Buy milk (task {id})")));
    row.invoke_accessible_default_action();
    assert!(ui.get_task_editor_open());
    assert!(has_accessible_label(&ui, "Delete task"));
}

#[test]
fn calendar_add_event_stays_visible_at_minimum_height() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(360.0, 480.0));
    let calendar_tab = ElementHandle::find_by_accessible_label(&ui, "Calendar")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("calendar tab");
    calendar_tab.invoke_accessible_default_action();
    ui.set_zone("UTC".into());
    ui.invoke_select_day("2027-05-10".into());

    let add = ElementHandle::find_by_accessible_label(&ui, "Add event")
        .next()
        .expect("add event");
    let pos = add.absolute_position();
    let size = add.size();
    let tab_bar_top = 480.0 - 56.0;
    assert!(pos.y + size.height <= tab_bar_top, "Add event bottom {} overlaps tab bar at {}", pos.y + size.height, tab_bar_top);
}
```

Update existing tests that expect row-level Delete labels in Tasks (`tasks_screen_exposes_accessible_row_actions`, `settings_and_task_actions_are_clear`, `repeated_rows_have_unique_accessible_actions_and_task_checkbox_works`) to expect the row Edit action and verify Delete only inside the editor.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p nest-ui --test ui task_row_opens_editor_and_delete_lives_in_editor --locked`
Run: `cargo test -p nest-ui --test ui calendar_add_event_stays_visible_at_minimum_height --locked`
Expected: FAIL — Edit is a 48px icon button, row Delete exists, and Add event is inside the scrolling content.

- [ ] **Step 3: Implement row actions and pinned Add event**

In `crates/nest-ui/ui/tasks.slint`:

- Remove the `delete-task` callback from `TasksScreen` and remove the row Edit/Delete `IconButton`s.
- Add a full-row `TouchArea` before the row `HorizontalBox` with the Edit accessible label and `edit-task(row.id)` action. Keep the 48px CheckBox on top and `primary: true` on “Add task”.
- Wrap the row action in a `FocusScope` with `forward-focus`, Space/Return activation, and a `Theme.accent` focus border using `Theme.focus-ring-width`.
- In `TaskEditor`, keep the existing destructive Delete button.

In `crates/nest-ui/ui/overview.slint`:

- Remove the row Edit `IconButton`; add the same full-row focusable `TouchArea` before the task row `HorizontalBox`, preserving the checkbox.
- Add the same focus border/keyboard activation to the Overview event-card `TouchArea`.

In `crates/nest-ui/ui/calendar.slint`:

- Add the same focus border/keyboard activation to the day event-card `TouchArea`.

In `crates/nest-ui/ui/app.slint`:

- Remove `delete-task(id) => { root.delete-task(id); }` from the `TasksScreen` instantiation; keep `MainWindow`’s `delete-task` callback for the editor.

In `crates/nest-ui/ui/calendar.slint`:

- Move the primary “Add event” `Button` out of the `ScrollView` into a fixed bottom action bar (`Rectangle` height `Theme.touch-target + 2 * Theme.space-md`, `Theme.surface`, top border) inside a root `VerticalBox`; give the `ScrollView` `vertical-stretch: 1`.

- [ ] **Step 4: Run focused and full UI tests**

Run: `cargo test -p nest-ui --test ui task_row_opens_editor_and_delete_lives_in_editor --locked`
Run: `cargo test -p nest-ui --test ui calendar_add_event_stays_visible_at_minimum_height --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --test ui --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/tasks.slint crates/nest-ui/ui/overview.slint crates/nest-ui/ui/calendar.slint crates/nest-ui/ui/app.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): simplify task row actions and pin add event"
```

---

### Task 6: Settings grouping and configured-connection disclosure

**Files:**
- Modify: `crates/nest-ui/ui/settings.slint`
- Test: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes: existing `hub-addr`, `key-hex`, `last-sync-text`, `error-text`, `save-settings`.
- Produces: local `connection-configured` (`hub-addr != "" && key-hex != ""`), `connection-editing`; summary label “Home hub configured” and action “Edit home hub connection”.

- [ ] **Step 1: Write failing test**

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn settings_collapses_configured_connection() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.window().set_size(slint::LogicalSize::new(420.0, 1400.0));
    ui.set_hub_addr("192.168.1.10:7777".into());
    ui.set_key_hex("aa".repeat(32).into());
    ui.invoke_save_settings();

    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Home hub configured"));
    assert!(!has_accessible_label(&ui, "Hub address"));
    assert!(has_accessible_label(&ui, "Save"));

    let edit = ElementHandle::find_by_accessible_label(&ui, "Edit home hub connection")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Button))
        .expect("edit connection");
    edit.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "Hub address"));
    assert!(has_accessible_label(&ui, "Pairing key"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p nest-ui --test ui settings_collapses_configured_connection --locked`
Expected: FAIL — connection fields always render and there is no summary action.

- [ ] **Step 3: Implement settings groups and disclosure**

In `crates/nest-ui/ui/settings.slint`:

- Add `property <bool> connection-configured: root.hub-addr != "" && root.key-hex != "";` and `property <bool> connection-editing: false;`.
- Wrap the screen content in three `VerticalBox` groups separated by `Theme.section-gap`: Household, Connect to home hub, Sync status.
- In the connection group, when `connection-configured && !connection-editing`, show a summary card with “Home hub configured” and a 48px “Edit home hub connection” button that sets `connection-editing = true`. Otherwise show the existing helper text, hub address, and pairing key fields.
- Keep the error banner and Save button visible in both connection states so household-name edits can always be saved. When configured and editing, add a “Hide connection settings” button that sets `connection-editing = false`.
- Keep the full last-sync timestamp card in the Sync status group.

- [ ] **Step 4: Run focused and full UI tests**

Run: `cargo test -p nest-ui --test ui settings_collapses_configured_connection --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --test ui --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/settings.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): group settings and collapse configured connection"
```

---

### Task 7: P2 — focal hierarchy and familiar input patterns

**Files:**
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/ui/overview.slint`
- Modify: `crates/nest-ui/src/viewmodel.rs`
- Modify: `crates/nest-ui/src/lib.rs`
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Modify: `crates/nest-ui/ui/settings.slint`
- Test: `crates/nest-ui/tests/ui.rs`
- Test: `crates/nest-ui/src/viewmodel.rs`

**Interfaces:**
- Consumes: existing `OverviewDayData` presentation model and editor/settings properties.
- Produces: `OverviewDayData.is_today` in both Slint and viewmodel structs; “Today” heading emphasis in Overview; Cancel buttons without back-arrow icons; Settings identity label `This device belongs to <name-b or person B>`; pairing-key `LineEdit` uses `InputType.password`.

- [ ] **Step 1: Write failing tests**

Add to `crates/nest-ui/src/viewmodel.rs` tests:

```rust
#[test]
fn overview_days_marks_only_first_day_as_today() {
    let household = Household::default();
    let days = overview_days(&household, (2027, 5, 10), "UTC");
    assert!(days[0].is_today);
    assert!(days[1..].iter().all(|day| !day.is_today));
}
```

Add to `crates/nest-ui/tests/ui.rs`:

```rust
#[test]
fn settings_identity_copy_uses_person_b_name() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let ui = nest_ui::build_window(dir.path().into()).unwrap();
    ui.set_name_b("Bo".into());
    let settings_tab = ElementHandle::find_by_accessible_label(&ui, "Settings")
        .find(|el| el.accessible_role() == Some(AccessibleRole::Tab))
        .expect("settings tab");
    settings_tab.invoke_accessible_default_action();
    assert!(has_accessible_label(&ui, "This device belongs to Bo"));
}
```

Update existing tests expecting `"I am person B"` to expect `"This device belongs to person B"`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p nest-ui --lib overview_days_marks_only_first_day_as_today --locked`
Expected: FAIL — `is_today` does not exist.

Run: `cargo test -p nest-ui --test ui settings_identity_copy_uses_person_b_name --locked`
Expected: FAIL — old identity label is still present.

- [ ] **Step 3: Implement focal emphasis and familiar copy/input**

- In `crates/nest-ui/ui/calendar.slint`, add `is-today: bool` to `OverviewDayData`; in `viewmodel.rs`, add `pub is_today: bool` and set `is_today: index == 0`; map it in `lib.rs`.
- In `overview.slint`, render the day heading with `font-size: day.is-today ? Theme.emphasis-size : Theme.section-size; font-weight: day.is-today ? 700 : 600; color: day.is-today ? Theme.accent : Theme.text;`.
- In `event_editor.slint` and `tasks.slint`, remove the back-arrow icon from the Cancel button; keep the visible “Cancel” label and accessible label.
- In `settings.slint`, change the identity checkbox text to `root.name-b != "" ? "This device belongs to " + root.name-b : "This device belongs to person B"`; set `input-type: InputType.password` on the pairing-key `LineEdit`.

- [ ] **Step 4: Run focused and full tests**

Run: `cargo test -p nest-ui --lib overview_days_marks_only_first_day_as_today --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --test ui settings_identity_copy_uses_person_b_name --locked`
Expected: PASS.

Run: `cargo test -p nest-ui --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nest-ui/ui/calendar.slint crates/nest-ui/ui/overview.slint crates/nest-ui/src/viewmodel.rs crates/nest-ui/src/lib.rs crates/nest-ui/ui/event_editor.slint crates/nest-ui/ui/tasks.slint crates/nest-ui/ui/settings.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): improve overview focus and editor familiarity"
```

---

### Task 8: Final verification

**Files:**
- Modify only if verification exposes a defect in preceding tasks.
- Test: existing UI and core test suites.

**Interfaces:**
- Consumes: all changes from Tasks 1–7.
- Produces: verified implementation with `./dev check` passing and manual checks recorded.

- [ ] **Step 1: Run the full check**

Run: `./dev check`
Expected: fmt, clippy, tests, branding, and licence checks pass.

- [ ] **Step 2: Manually verify the UI**

Run: `./dev run` and check:

- 360×480 and 420×640 layouts: no clipping or overlap; Calendar day cells are 48px and “Add event” stays visible.
- Wide desktop window: app bar title/status/Refresh align with the centered content column.
- Light and dark themes: helper text, borders, selected states, errors, and sync status are legible.
- Keyboard navigation: custom controls show a visible focus ring and activate with Space/Return.
- Settings: unconfigured hub shows fields; configured hub shows summary; Edit/Hide works; Save persists changes.
- Editors: reopening an event/task with optional data shows those fields; Cancel is clearly labeled; deleting tasks remains available in the editor.
- Top bar sync status stays concise; full timestamp remains visible in Settings.

- [ ] **Step 3: Fix verified defects only and rerun checks**

Run the focused test for any changed surface, then `./dev check`.
Expected: PASS.

- [ ] **Step 4: Commit verification fixes (only if files changed)**

```bash
git add crates/nest-ui/ui crates/nest-ui/src crates/nest-ui/tests/ui.rs
git commit -m "fix(ui): resolve laws of ui verification issues"
```

## Deferred follow-up

Native date/time pickers and input masks are not implemented in this plan; the existing
`YYYY-MM-DD HH:MM` fields and validation stay unchanged. Record that follow-up separately if
needed.
