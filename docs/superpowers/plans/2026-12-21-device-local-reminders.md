# Device-local Reminders Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add device-local event reminders backed by Android and iOS native notification SDKs, with shared Rust scheduling policy and no remote push service.

**Architecture:** Store reminder offsets in per-device `nest-core::Settings`, keyed by event `RecordId`, while leaving synced household events unchanged. `nest-ui` expands occurrences, applies the one-year/64-trigger policy, and calls a platform-neutral scheduler; desktop, web, and tests use a recording/no-op scheduler. Android and iOS expose thin native bridges that delegate permission, scheduling, and cancellation to their SDKs.

**Tech Stack:** Rust 2024, `nest-core`, Slint, Android API 26+/Kotlin or Java SDK APIs, iOS 17+/`UserNotifications`, JNI/C-compatible native bridges, headless Slint tests.

**Spec:** `docs/superpowers/specs/2026-12-21-device-local-reminders-design.md`

## Global Constraints

- Reminder preferences are device-local and must not be added to the synced household event.
- All-day events do not produce reminders.
- Past trigger times are skipped.
- Reconcile on startup, event/reminder mutation, sync completion, and foreground activation.
- Expand recurrence in Rust; native code only performs SDK permission, scheduling, and cancellation.
- Schedule no more than the next 64 desired triggers globally, after examining one year ahead.
- Android targets API 26+ and requests `POST_NOTIFICATIONS` where required; iOS targets 17+.
- New `.rs`, `.slint`, and native source files start with `// SPDX-License-Identifier: GPL-3.0-or-later`.
- Keep `nest-core` free of Slint and platform dependencies; run `./dev check` before completion.

## Review Focus

- **A recurring event crossing DST:** occurrence expansion uses the existing event zone and preserves local wall-clock time; test in the reconciliation task.
- **A late save or sync:** triggers at or before `now_ms` are skipped, not delivered immediately; test in the reconciliation task.
- **More than 64 future triggers across many events:** earliest triggers win deterministically; test the global-budget boundary in the reconciliation task.
- **A deleted or edited event:** old IDs are cancelled and no stale notification remains; test replacement/deletion in the reconciliation task.
- **Permission denied then granted in system settings:** event save succeeds, and startup/foreground reconciliation retries without editing; test scheduler status handling and lifecycle wiring.

---

### Task 1: Per-device reminder settings

**Files:**
- Modify: `crates/nest-core/src/settings.rs`
- Modify: `crates/nest-core/src/lib.rs`
- Test: `crates/nest-core/src/settings.rs` unit tests or a focused settings test module

**Interfaces:**
- Produces `ReminderOffset` (disabled, at start, 5 minutes, 15 minutes, 1 hour, 1 day) and `Settings.reminders`, keyed by `RecordId`.
- Produces serde defaults that load existing settings files with no reminders.
- Produces methods for reading, setting, and removing an event’s local reminder preference.
- Does not alter `Household`, `EventDraft`, sync payloads, or merge behavior.

- [ ] **Step 1: Write failing serialization and default-compatibility tests**
  - Assert a fresh settings value has no reminders.
  - Assert a legacy settings JSON without the field deserializes with an empty map.
  - Assert all offset variants round-trip and a `RecordId` key survives JSON serialization.
  - Assert setting, replacing, and removing a reminder are deterministic.
- [ ] **Step 2: Run the focused core tests and verify they fail**
  - Run: `cargo test -p nest-core settings`
  - Expected: compile/test failure because the reminder types and settings field do not exist.
- [ ] **Step 3: Implement the reminder value and settings map**
  - Add serde-compatible types and `#[serde(default)]` on the new map.
  - Keep the map in `Settings`, not `Household`.
  - Preserve the existing first-run and legacy JSON behavior.
- [ ] **Step 4: Run the focused tests**
  - Run: `cargo test -p nest-core settings`
  - Expected: PASS.
- [ ] **Step 5: Commit**
  - Commit message: `feat: store device-local reminder preferences`

### Task 2: Rust reminder policy and recording scheduler

**Files:**
- Create: `crates/nest-ui/src/reminders.rs`
- Modify: `crates/nest-ui/src/lib.rs`
- Modify: `crates/nest-ui/Cargo.toml` only if a platform bridge dependency is required
- Test: `crates/nest-ui/src/reminders.rs` unit tests

**Interfaces:**
- Consumes `Household::live_events`, `Settings.reminders`, existing recurrence expansion, and an injected clock.
- Produces `ReminderScheduler`, `ReminderRequest`, `ReminderStatus`, stable IDs containing `RecordId` and occurrence timestamp, and `reconcile_reminders(...)`.
- The native scheduler implements the same interface; tests use `RecordingScheduler`.

- [ ] **Step 1: Write failing policy tests**
  - Test one future timed event schedules one request with the selected offset.
  - Test disabled and all-day events schedule nothing.
  - Test trigger-at-or-before-now is skipped.
  - Test recurrence uses `occurrences_between` and preserves DST/local-wall-clock behavior.
  - Test editing an event cancels stale event-owned IDs before upserting new IDs.
  - Test deleted/unknown event IDs are cancelled and removed from settings.
  - Test deterministic ordering and the global maximum of 64 future requests over a one-year horizon.
  - Test a scheduler permission/native error is returned without failing event persistence.
- [ ] **Step 2: Run the focused UI tests and verify they fail**
  - Run: `cargo test -p nest-ui reminders`
  - Expected: compile/test failure because the scheduler and reconciliation functions do not exist.
- [ ] **Step 3: Implement the platform-neutral contract**
  - Use absolute epoch milliseconds for resolved trigger times.
  - Use the event’s `zone` only while expanding recurrence; do not duplicate recurrence logic in native code.
  - Use a one-year horizon and sort by `(trigger_ms, stable_id)` before taking 64 requests.
  - Reconcile by cancelling Nest-owned stale IDs and upserting desired requests; make repeated reconciliation idempotent.
  - Provide recording/no-op implementations for non-mobile targets and tests.
- [ ] **Step 4: Run the focused tests**
  - Run: `cargo test -p nest-ui reminders`
  - Expected: PASS.
- [ ] **Step 5: Commit**
  - Commit message: `feat: add deterministic reminder scheduling policy`

### Task 3: Event editor and mutation integration

**Files:**
- Modify: `crates/nest-ui/ui/event_editor.slint`
- Modify: `crates/nest-ui/ui/app.slint` if reminder status must be surfaced at the screen level
- Modify: `crates/nest-ui/src/lib.rs`
- Modify: `crates/nest-ui/tests/ui.rs`

**Interfaces:**
- Consumes `ReminderOffset` and the scheduler/reconciliation API from Task 2.
- Produces an event-editor reminder selector with disabled plus the five supported choices, hidden/disabled for all-day events.
- Saves the local reminder preference independently of the household event.
- Keeps event saves successful when native permission is denied and displays a concise reminder-unavailable status.

- [ ] **Step 1: Write failing UI/view-model tests**
  - Assert the editor exposes the reminder choices and disabled default.
  - Assert all-day selection prevents enabling a reminder.
  - Assert saving an event persists the local offset without changing household sync data.
  - Assert deleting an event removes its local preference and schedules cancellation.
  - Assert permission/native failure leaves the event saved and exposes an accessible error/status.
- [ ] **Step 2: Run the focused UI tests and verify they fail**
  - Run: `cargo test -p nest-ui --test ui`
  - Expected: failures for missing editor property/callback and integration behavior.
- [ ] **Step 3: Implement the Slint fields and Rust callbacks**
  - Add a reminder combo box and accessible labels following existing editor patterns.
  - Map the UI index to `ReminderOffset`; force disabled when `editor-all-day` is true.
  - Update local settings only after validating the event draft, then reconcile.
  - Invoke reconciliation after event create/edit/delete and surface non-fatal scheduler status.
- [ ] **Step 4: Run the focused UI tests**
  - Run: `cargo test -p nest-ui --test ui`
  - Expected: PASS.
- [ ] **Step 5: Commit**
  - Commit message: `feat: add event reminder controls`

### Task 4: Startup, sync, and foreground reconciliation

**Files:**
- Modify: `crates/nest-ui/src/lib.rs`
- Modify: `crates/nest-ui/src/reminders.rs`
- Modify: `crates/nest-ui/tests/ui.rs` or Rust unit tests

**Interfaces:**
- Consumes `reconcile_reminders` and the platform scheduler from Task 2.
- Produces calls at startup, after sync merge/save, and on mobile foreground activation.
- Keeps permission requests out of desktop, web, and headless tests.

- [ ] **Step 1: Write failing lifecycle/reconciliation tests**
  - Assert startup reconciles loaded household/settings.
  - Assert sync completion reconciles using the merged household.
  - Assert repeated foreground notifications do not duplicate requests.
  - Assert permission-denied status is retried after a later foreground transition.
- [ ] **Step 2: Run the focused tests and verify they fail**
  - Run: `cargo test -p nest-ui reminders`
  - Expected: lifecycle assertions fail because hooks are not wired.
- [ ] **Step 3: Wire the hooks**
  - Reconcile after initial state load and after `merge_and_save`.
  - Add a narrow mobile callback entry point for foreground activation; desktop/web implementations remain no-op.
  - Keep current UI error handling non-fatal for native notification failures.
- [ ] **Step 4: Run focused and regression tests**
  - Run: `cargo test -p nest-ui reminders`
  - Run: `cargo test -p nest-ui --test ui`
  - Expected: PASS.
- [ ] **Step 5: Commit**
  - Commit message: `feat: reconcile reminders across app lifecycle`

### Task 5: Android SDK adapter

**Files:**
- Create: `android/app/src/main/java/com/nunoenes/nest/ReminderBridge.java` (or Kotlin equivalent)
- Create: `android/app/src/main/java/com/nunoenes/nest/NestActivity.java`
- Modify: `android/app/src/main/AndroidManifest.xml`
- Modify: `android/app/build.gradle.kts` only for required SDK configuration
- Modify: `crates/nest-ui/src/reminders.rs` or a new Android-only Rust module for JNI calls

**Interfaces:**
- Consumes the exact scheduler contract from Task 2.
- Exposes native operations for permission status/request, schedule-or-replace, cancel-one-event, and cancel-all-Nest-owned notifications.
- Sends foreground activation into the Rust callback.

- [ ] **Step 1: Add native adapter tests or test seams**
  - Test stable channel/namespace and request-ID conversion.
  - Test cancellation targets only Nest-owned IDs.
  - Test API-level permission behavior for API 26 and notification permission behavior on API 33+.
- [ ] **Step 2: Implement the thin SDK wrapper**
  - Replace `NativeActivity` with a minimal subclass only if lifecycle callbacks are required.
  - Create the notification channel, request `POST_NOTIFICATIONS` where required, use exact SDK scheduling, and report denial/unavailable/error statuses.
  - Keep event recurrence and reminder selection out of Java/Kotlin.
- [ ] **Step 3: Implement the Rust JNI bridge**
  - Convert `ReminderRequest` into primitive bridge arguments.
  - Convert native results into `ReminderStatus`.
  - Avoid hand-written unsafe outside the existing explicit platform boundary and document every FFI safety assumption.
- [ ] **Step 4: Build/check Android when the SDK toolchain is available**
  - Run: `./scripts/android.sh`
  - Expected: debug APK builds with the adapter linked.
- [ ] **Step 5: Commit**
  - Commit message: `feat: schedule reminders on Android`

### Task 6: iOS SDK adapter

**Files:**
- Create: `ios/Sources/ReminderBridge.m` (or Swift equivalent)
- Create/modify: `ios/Sources/AppDelegate.m` if foreground callbacks require an application delegate
- Modify: `ios/Sources/main.c`
- Modify: `ios/project.yml`
- Modify: `crates/nest-ui/src/reminders.rs` or a new iOS-only Rust module for C calls

**Interfaces:**
- Consumes the exact scheduler contract from Task 2.
- Exposes C-compatible operations for authorization status/request, schedule-or-replace, cancel-one-event, cancel-all-Nest-owned notifications, and foreground activation.

- [ ] **Step 1: Add native adapter tests or deterministic bridge tests**
  - Test request identifiers, title/body mapping, date conversion from epoch milliseconds, and Nest-owned cancellation.
  - Test denied/restricted authorization status conversion.
- [ ] **Step 2: Implement the thin `UNUserNotificationCenter` wrapper**
  - Request authorization on first enabled reminder.
  - Schedule absolute-date notifications with stable IDs and remove stale requests through the SDK.
  - Forward application-active events to Rust.
  - Keep recurrence and horizon policy out of Objective-C/Swift.
- [ ] **Step 3: Implement the Rust C bridge and link native sources**
  - Use `extern "C"` declarations with opaque primitive arguments/results.
  - Add native sources to XcodeGen and preserve the existing `UserNotifications` framework link.
  - Keep FFI code isolated under `target_os = "ios"`.
- [ ] **Step 4: Build/check iOS on macOS when the toolchain is available**
  - Run: `./scripts/ios.sh build`
  - Expected: unsigned iOS build succeeds.
- [ ] **Step 5: Commit**
  - Commit message: `feat: schedule reminders on iOS`

### Task 7: Full verification and documentation

**Files:**
- Modify: `docs/superpowers/specs/2026-12-21-device-local-reminders-design.md` only if implementation decisions differ
- Modify: relevant README/docs only if build or permission setup needs user-facing documentation

- [ ] **Step 1: Run core and UI tests**
  - Run: `cargo test -p nest-core`
  - Run: `cargo test -p nest-ui`
  - Expected: PASS.
- [ ] **Step 2: Run repository verification**
  - Run: `./dev check`
  - Expected: PASS, including formatting, lint, license, and generated/build checks.
- [ ] **Step 3: Perform native manual checks**
  - Android: permission grant/deny, exact future notification, edit/delete cancellation, process death, reboot.
  - iOS: authorization grant/deny, future notification, edit/delete cancellation, process death, foreground reconciliation.
- [ ] **Step 4: Commit documentation or fixes**
  - Commit message: `docs: document device-local reminders` when documentation changed.
