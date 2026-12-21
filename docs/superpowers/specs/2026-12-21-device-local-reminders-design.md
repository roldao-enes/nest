# Device-local reminders design

## Intent

Let Nest remind a user about household events on the device where the event is
stored. Android and iOS should use their native local-notification systems,
rather than a Rust timer, a push service, or a new reminder backend.

The design keeps reminder policy and identifiers platform-neutral while
delegating permission handling, notification persistence, delivery, and
platform lifecycle details to the Android and iOS SDKs.

## Proposed first slice

- Reminders apply to calendar events, not tasks.
- Reminder preferences are device-local and live in per-device settings; they
  are not part of the synced household event.
- Each event has zero or one reminder offset.
- The initial offset choices are a small fixed set (for example: at start,
  5 minutes before, 15 minutes before, 1 hour before, 1 day before).
- All-day events do not produce reminders.
- A reminder is scheduled only when its resulting occurrence is in the
  future.
- If the trigger time is already past, it is skipped rather than delivered
  immediately or shifted.
- Recurring events schedule their next bounded set of occurrences; the sync
  or app refresh reschedules as needed. The platform adapter does not
  interpret recurrence rules.
- Editing an event or its reminder cancels the old event-owned notification(s)
  and schedules the new ones. Deleting an event cancels its notifications.
- Permission denial is non-fatal: the event remains usable and the UI reports
  that reminders are unavailable until permission is granted.
- Reconciliation runs at startup and whenever the app returns to the
  foreground, allowing reminders to recover after permission is enabled in
  system settings.

The exact UI for selecting an offset and the maximum recurrence horizon remain
builder decisions unless they change these semantics.

## Goals

- Deliver reminders when the app is suspended or terminated.
- Use Android and iOS SDK scheduling APIs instead of implementing a background
  timer or notification renderer.
- Keep `nest-core` free of Slint and platform dependencies.
- Make scheduling deterministic, idempotent, and safe after sync or app restart.
- Avoid introducing a push server, device-token protocol, or network
  dependency.

## Non-goals

- Remote push notifications.
- Cross-device reminder ownership or delivery guarantees.
- A general-purpose notification framework.
- Task reminders in the first slice.
- Custom notification sounds, actions, or rich attachments.

## Anti-goals

- Do not keep a Rust process alive to wait for reminder times.
- Do not duplicate recurrence calculations in Kotlin or Swift.
- Do not silently drop reminders when notification permission is denied.
- Do not make platform SDK behavior part of the shared event model.

## Constraints and existing structure

- `nest-core` owns `EventDraft`, event recurrence, and household persistence.
- `nest-core` already has a separate `Settings` document for per-device state;
  reminder preferences belong there rather than in `Household`.
- `nest-ui` is the shared Rust/Slint crate and already has Android and iOS
  entry points in `src/lib.rs`.
- Android currently loads the Rust `cdylib` from a `NativeActivity`; iOS
  currently exposes a C launcher and links `UserNotifications`.
- New Rust and native source files must carry the repository's GPL-3.0-or-later
  SPDX header. Any added dependency must pass the repository license check.
- Desktop, web, and headless UI tests need a no-op/in-memory adapter.

## Approaches considered

### Native local-notification adapters — selected

Rust defines a small scheduler interface. The Android implementation calls
the Android notification/alarm APIs, and the iOS implementation calls
`UNUserNotificationCenter`. Rust supplies stable event-owned identifiers,
notification text, absolute trigger times, and cancellation requests.

This best matches the requirement to rely on SDKs: the platform owns delivery,
permission state, channels/categories, and persistence, while Rust owns the
domain policy.

### Remote push through the hub — rejected for this slice

This would require FCM/APNs credentials, token registration and rotation,
hub-side scheduling, network delivery, and a new sync protocol. It solves a
cross-device problem that device-local reminders do not have.

### Rust timer/background worker — rejected

It is unreliable when mobile processes are suspended or killed and duplicates
platform scheduling behavior. It would also require more lifecycle and power
management code than using the SDKs directly.

## Design

### Shared scheduling contract

Add a platform-neutral reminder value and scheduler boundary in `nest-ui` (or
an adjacent platform module), without importing Android, iOS, or Slint into
`nest-core`. Store the selected offset keyed by `RecordId` in the per-device
settings document. Unknown or removed event IDs are cleaned during
reconciliation.

The scheduler contract should support:

- request notification permission;
- schedule or replace a notification by stable event/occurrence ID;
- cancel one event's notifications;
- cancel all notifications owned by Nest, for reconciliation;
- report unsupported, denied, or native errors without crashing the app.

The contract should be synchronous from the UI's perspective where possible;
permission requests may complete through the native callback and return a
status to Rust. Desktop, web, and tests use a no-op or recording
implementation.

### Rust-owned policy

After loading state, saving an event, deleting an event, accepting synced
household changes, and returning to the foreground, Rust reconciles reminders:

1. Read live events and their reminder settings.
2. Expand recurring events using the existing
   `nest_core::recurrence::occurrences_between` implementation.
3. Keep only future triggers, skipping any trigger at or before the current
   instant.
4. Keep the next 64 desired triggers globally, ordered by trigger time. This
   matches iOS's pending-request limit; one-off reminders take their natural
   place and recurring series are bounded by the same budget.
5. Cancel stale event-owned notifications.
6. Upsert the desired notifications with stable IDs.

The reconciliation operation must be idempotent so it can safely run at
startup and after every relevant mutation. Notification identifiers must
include the event `RecordId` and occurrence timestamp, not array positions.

The first implementation should examine a practical future horizon (the next
year) and then apply the global 64-trigger budget. The horizon is a policy
constant, not a platform-specific rule, and must be documented and tested.
Returning to the foreground replenishes recurring notifications that have
become eligible.

### Android

Keep the Android-specific code in the Android shell/source set. Use the SDK's
notification channel and scheduled notification facilities, request
`POST_NOTIFICATIONS` on Android versions that require it, and keep a stable
Nest-owned notification namespace.

Rust calls a narrow JNI/C bridge; Kotlin/Java contains only SDK plumbing:
permission callbacks, channel setup, scheduling/cancellation, and conversion
of native errors into bridge results. No recurrence or event policy lives
there. The manifest and Gradle configuration add only the permissions and
platform pieces required by the SDK.

The design should prefer the platform's exact-time scheduling API for event
times. If Android imposes an exact-alarm permission requirement, the adapter
must expose that as an unavailable/permission status rather than silently
falling back to an inaccurate timer.

### iOS

Keep the iOS-specific code in the iOS shell/source set and use
`UNUserNotificationCenter` for authorization, scheduling, and cancellation.
Rust calls a narrow C-compatible bridge; Objective-C/Swift contains only
UserNotifications plumbing and callback/result conversion.

Use calendar/date components or absolute trigger dates in the event's
resolved instant as appropriate, while Rust remains responsible for
recurrence expansion and stable IDs. The adapter reports authorization
denial or restricted state to the UI.

### User experience

The event editor exposes the reminder offset and an explicit disabled value.
The first attempt to enable a reminder requests native notification
permission. If permission is denied, the event save still succeeds and the
event shows a concise unavailable/error state. Settings may provide a link or
instruction to re-enable notifications, but changing system settings is
outside the app's control.

## Testing

- `nest-core`: test reminder serialization/defaults if reminder data is added
  there, and test occurrence selection/horizon behavior using existing
  recurrence helpers.
- `nest-ui`: test reconciliation with a recording scheduler: create, edit,
  delete, recurrence, stale cancellation, idempotence, and permission errors.
- Android/iOS: keep native wrappers thin; add targeted SDK tests or manual
  device checks for permission, scheduling, cancellation, process death, and
  reboot/restore behavior where the platform test environment permits.
- Existing desktop, web, and headless UI tests must continue to use the
  no-op adapter and must not request native permissions.

## Decisions settled during brainstorming

- Reminder preferences are device-local, not synced.
- All-day events have no reminders.
- Permission recovery happens automatically on startup and foreground
  activation.
- Past trigger times are skipped.
- Supported targets are Android API 26+ and iOS 17+, matching the existing
  project configuration.
- The native bridge mechanism and final UI details remain implementation
  choices, provided they preserve the shared contract and thin SDK wrappers.
