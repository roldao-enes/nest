# Overview and Mobile Branding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a seven-day Overview tab, natural ordinal calendar headings, midnight rollover, and Android/iOS launcher branding without changing household data semantics.

**Architecture:** Add UI-facing Overview presentation data in `nest-ui::viewmodel`, generated from existing local-date event expansion and task rows. Add an `OverviewScreen` Slint component as the first/default route while preserving Calendar, Tasks, and Settings callbacks. Keep one static Nest SVG as artwork source and generate native Android/iOS launcher assets during packaging.

**Tech Stack:** Rust, Slint 1.19, `i-slint-backend-testing`, Android Gradle resources, XcodeGen asset catalog resources, existing `jiff` date/time utilities.

**Spec:** `docs/superpowers/specs/2026-12-21-overview-and-branding-design.md`

## Global Constraints

- The app is distributed on Android and iOS only; Windows and desktop distribution are out of scope. Linux is the development environment.
- `crates/nest-core` remains UI-free; Overview presentation logic belongs in `crates/nest-ui/src/viewmodel.rs`.
- The seven-day window is inclusive: today plus the next six local days.
- Use local civil-date arithmetic, not 24-hour millisecond offsets, so DST transitions remain correct.
- Include all incomplete tasks; sort due tasks ascending, then undated tasks; omit completed tasks from Overview.
- Preserve existing Calendar, Tasks, Settings, editor, sync, persistence, and callback behavior.
- Keep all interactive controls at least 48px and accessible; use existing theme tokens.
- Do not add a runtime icon dependency or change bundle identifiers from `app.env`.
- `./dev check` must pass; new source files require the GPL-3.0-or-later SPDX header.

## Review Focus

1. **Date rollover and DST:** Overview must use the current local civil date and remain correct across daylight-saving transitions and midnight while the app stays open. Test view-model range boundaries and a UI rollover callback in Tasks 1–2.
2. **Overview freshness:** Event/task mutations and successful sync must refresh Overview as well as Calendar/Tasks. Test through existing add/edit/toggle/sync UI flows in Task 2.
3. **Task inclusion/order:** Undated open tasks must not disappear, due tasks must sort first, and completed tasks must be absent. Test in Task 1.
4. **Navigation compatibility:** Overview becomes default and shifts Calendar/Tasks/Settings indices without breaking explicit tab activation or existing tests. Test in Task 2.
5. **Mobile icon packaging:** Android and iOS builds must reference the Nest mark without desktop-only assumptions or changed identifiers. Test packaging wiring in Task 3 and build where platform tooling exists.

---

### Task 1: Overview presentation models and ordinal date helpers

**Files:**
- Modify: `crates/nest-ui/src/viewmodel.rs`
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/tests/ui.rs`
- Test: existing Rust unit tests in `crates/nest-ui/src/viewmodel.rs` and UI tests

**Interfaces:**
- Produces `OverviewDayData { date: String, label: String, events: Vec<EventRow> }` and `viewmodel::overview_days(household, today, zone) -> Vec<OverviewDayData>` using today plus six civil days.
- Produces `viewmodel::overview_tasks(household, zone) -> Vec<TaskRow>` with incomplete/due-first ordering.
- Produces `viewmodel::ordinal_day(day: u8) -> String` with correct 11th–13th exceptions; the Calendar heading renders exactly `Events on the 18th`.
- Preserves `EventRow` and `TaskRow` field meanings; the Slint-facing struct shape is finalized here for Task 2.

- [ ] **Step 1: Write failing view-model tests**

Add tests for:

- a seven-day inclusive event range beginning on a known local date;
- a recurring event appearing on each relevant local civil date;
- due open tasks sorting before undated open tasks;
- completed tasks omitted;
- ordinal output for `1st`, `2nd`, `3rd`, `4th`, `11th`, `12th`, `13th`, and `21st`.

- [ ] **Step 2: Run focused tests and verify they fail**

Run:

```sh
cargo test -p nest-ui overview --locked
```

Expected: FAIL because the Overview helpers do not exist.

- [ ] **Step 3: Implement civil-date Overview helpers**

Implement the exact helper interfaces above using `Date::tomorrow()` and the existing `events_for_day` logic. Keep event expansion timezone-aware. Build task ordering from existing household task data without modifying `nest-core`.

- [ ] **Step 4: Add ordinal Calendar heading input**

Add a `selected-day-label` input to `CalendarScreen`, bind it from `MainWindow`, and replace the visible/accessibility heading with `Events on the ` + the ordinal label. Keep the ISO date available to day-cell labels and callbacks.

- [ ] **Step 5: Run focused and existing tests**

Run:

```sh
cargo test -p nest-ui overview --locked
cargo test -p nest-ui --test ui calendar_uses_month_grid_and_selected_day_agenda --locked
cargo test -p nest-ui --test ui --locked
```

Expected: PASS, with calendar assertions updated to `Events on 18th`-style labels.

- [ ] **Step 6: Commit**

```sh
git add crates/nest-ui/src/viewmodel.rs crates/nest-ui/ui/calendar.slint crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): add overview presentation helpers and ordinal dates"
```

---

### Task 2: Overview screen, default navigation, and midnight refresh

**Files:**
- Create: `crates/nest-ui/ui/overview.slint`
- Modify: `crates/nest-ui/ui/app.slint`
- Modify: `crates/nest-ui/src/lib.rs`
- Modify: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes Task 1’s `OverviewDayData`/Slint presentation shape, `EventRow`, `TaskRow`, existing edit/toggle callbacks, and sync refresh flow.
- Produces `OverviewScreen`, `MainWindow.overview-days`, `MainWindow.overview-tasks`, `current-tab == 0` as Overview default, Calendar `1`, Tasks `2`, Settings `3`, and a UI date-rollover callback.

- [ ] **Step 1: Write failing Overview and rollover UI tests**

Add tests that:

- assert Overview is the default screen and exposes `Overview`, an upcoming event, and `Open tasks`;
- activate Calendar, Tasks, and Settings through their accessible labels and verify each still exposes its existing controls;
- create an event and task, then verify Overview contains them and toggling/editing still reaches existing callbacks;
- set the app’s tracked date to one day before a supplied current date, invoke the date-refresh callback, and assert the selected date and Overview window advance.

- [ ] **Step 2: Run focused tests and verify they fail**

Run:

```sh
cargo test -p nest-ui --test ui overview_screen_and_navigation --locked
cargo test -p nest-ui --test ui overview_rolls_over_at_midnight --locked
```

Expected: FAIL because Overview and the rollover callback do not exist.

- [ ] **Step 3: Add `overview.slint`**

Create the GPL-licensed `OverviewScreen` with:

- Page title “Overview”;
- grouped day headings and event cards using `EventRow`;
- “No upcoming events” when all seven days are empty;
- “Open tasks” with checkboxes, due/assignee metadata, and a “No open tasks” state;
- accessible labels for event edit, task toggle/edit, and the Overview content;
- existing callbacks for `edit-event`, `edit-task`, and `toggle-task`.

- [ ] **Step 4: Wire Overview into the shell**

Add Overview properties, route it at tab `0`, shift Calendar/Tasks/Settings to `1/2/3`, add an accessible Overview navigation button, and make it the default `current-tab`. Preserve editor overlays and all existing bindings.

- [ ] **Step 5: Wire data refreshes and midnight rollover**

Add `refresh_overview` using Task 1 helpers. Call it at startup, after event/task mutations, after successful sync, and when the UI date timer detects that the local civil date changed. Use a minute-level timer/callback without changing sync retry semantics. The rollover must update the seven-day range using local civil dates.

- [ ] **Step 6: Run focused and full tests**

Run:

```sh
cargo test -p nest-ui --test ui overview_screen_and_navigation --locked
cargo test -p nest-ui --test ui overview_rolls_over_at_midnight --locked
cargo test -p nest-ui --test ui --locked
```

Expected: PASS.

- [ ] **Step 7: Commit**

```sh
git add crates/nest-ui/ui/overview.slint crates/nest-ui/ui/app.slint crates/nest-ui/src/lib.rs crates/nest-ui/tests/ui.rs
git commit -m "feat(ui): add seven-day overview screen"
```

---

### Task 3: Android and iOS launcher branding

**Files:**
- Modify: `packaging/icon.svg`
- Modify: `android/app/src/main/AndroidManifest.xml`
- Create: Android launcher resource files under `android/app/src/main/res/`
- Modify: `ios/project.yml`
- Create: iOS asset catalog under `ios/Sources/Assets.xcassets/`
- Test: packaging wiring smoke test or script appropriate to the existing repository tooling

**Interfaces:**
- Consumes: `APP_ACCENT`, `APP_DISPLAY_NAME`, and `APP_BUNDLE_ID` from `app.env`.
- Produces: a static Nest mark with Android launcher reference and iOS `ASSETCATALOG_COMPILER_APPICON_NAME`/asset catalog wiring; no Windows or desktop packaging changes.

- [ ] **Step 1: Write the failing packaging wiring checks**

Add a repository-level check that asserts:

- AndroidManifest declares a launcher icon resource;
- the referenced Android resource exists;
- iOS project references an app icon asset catalog;
- the iOS AppIcon asset contents exist;
- bundle/application identifiers remain sourced from current values.

- [ ] **Step 2: Run the check and verify it fails**

Run the new check using the repository’s existing shell-check convention.

Expected: FAIL because Android and iOS currently have no launcher icon resources or references.

- [ ] **Step 3: Replace placeholder artwork**

Update `packaging/icon.svg` to the approved blue rounded-square Nest mark with a simple white nest/bowl and two household dots. Keep it legible at small sizes and free of text.

- [ ] **Step 4: Add Android launcher resources**

Generate the required Android launcher resource(s) from the source mark, add the manifest `android:icon` reference, and keep adaptive/icon density conventions compatible with min SDK 26 and target SDK 36.

- [ ] **Step 5: Add iOS app icon asset catalog**

Add the iOS AppIcon asset catalog and configure `project.yml` so XcodeGen includes it and uses it as the application icon. Generate the required scales from the source mark; do not alter bundle identifiers.

- [ ] **Step 6: Run packaging checks and available builds**

Run the repository packaging smoke check and, where toolchains are available:

```sh
./scripts/android.sh debug
./scripts/ios.sh build
```

Expected: the wiring check passes; unavailable platform toolchains are reported explicitly rather than simulated.

- [ ] **Step 7: Commit**

```sh
git add packaging/icon.svg android ios scripts
git commit -m "feat(packaging): add Android and iOS Nest icons"
```

---

### Task 4: Full verification and mobile-focused review

**Files:**
- Modify only if verification exposes a defect in the preceding tasks.

- [ ] **Step 1: Run complete checks**

```sh
./dev check
```

Expected: formatting, clippy, tests, and SPDX checks pass.

- [ ] **Step 2: Review mobile layouts manually where available**

Check Overview, Calendar, Tasks, Settings, and editor overlays at the 420x640 baseline. Verify:

- Overview shows the next seven days without overwhelming the first viewport;
- ordinal headings read naturally;
- navigation labels and active state are clear;
- rollover does not produce stale “Today” content;
- Android/iOS launcher icons render sharply and preserve the Nest silhouette.

- [ ] **Step 3: Fix only verified defects and rerun affected tests plus `./dev check`**

- [ ] **Step 4: Commit any verification fixes**

```sh
git add crates/nest-ui android ios packaging scripts
git commit -m "fix(ui): resolve Overview and mobile branding verification issues"
```
