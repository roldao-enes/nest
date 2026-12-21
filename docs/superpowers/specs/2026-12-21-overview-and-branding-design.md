# Overview and app branding: design

Status: ready for approval. Date: 2026-12-21.

## Intent and why

Nest currently opens into a month calendar, while tasks and settings are separate
destinations. A household member often wants a faster answer: what is happening soon and
what still needs attention? Add a compact Overview destination for that question, improve
calendar language for everyday reading, and replace the packaging placeholder icon so Nest
is recognizable on the host system.

## Goals

- Add an Overview tab that shows the next seven local calendar days at a glance.
- Group upcoming events by day and show open household tasks in the same destination.
- Keep event and task interactions connected to the existing editor and task callbacks.
- Use natural ordinal calendar copy such as “Events on the 18th”.
- Replace the placeholder packaging icon with a Nest-specific mark that remains legible at
  small sizes and is used by Android/iOS launcher packaging.
- Preserve the current Calendar, Tasks, and Settings behavior and the existing core model.

## Non-goals

- No changes to the core event/task data model, persistence, sync protocol, or recurrence rules.
- No reminders, notifications, filtering, search, or user-configurable overview range.
- No new calendar view mode replacing the month grid.
- No third-party icon library or runtime image dependency.
- No platform-specific branding divergence in this pass.

## Anti-goals

- Do not make Overview a second full calendar or a duplicate Tasks screen.
- Do not hide undated open tasks merely because they do not fit a date range.
- Do not show completed tasks in the primary Overview task list.
- Do not use a detailed illustration that becomes indistinguishable from a generic system icon.
- Do not add a new synchronization or loading model only for Overview.

## Constraints

- UI remains in `crates/nest-ui`; core remains UI-free.
- Existing callbacks and editor bindings remain compatible.
- Overview uses the device’s current local time zone and the current date as day 1.
- The seven-day window is inclusive: today plus the next six local days, and recomputes when
  the local civil date changes while the app remains open.
- Open tasks are shown with due tasks sorted ascending by due date, followed by undated open
  tasks; completed tasks are omitted from Overview.
- The app is distributed on Android and iOS only; Windows and desktop distribution are out
  of scope. Linux is the development environment.
- Existing packaging reads identity from `app.env`; do not hard-code bundle names.
- Keep the icon as a static GPL-compatible repository asset with no new dependency.
- Preserve light/dark theme behavior, accessibility labels, 48px controls, and headless tests.
- `./dev check` must pass.

## Approaches considered

### 1. Dedicated Overview view model — chosen

Add a small UI presentation model for grouped seven-day event sections and Overview task rows.
The Rust view model calls the existing event expansion logic for each local date, so recurring
events behave exactly as they do in Calendar. The Slint screen renders grouped event cards,
an open-task section, and explicit empty states, while reusing existing edit/toggle callbacks.

This adds a small presentation boundary but keeps domain logic unchanged and gives Overview
the context it needs without overloading existing row types.

### 2. Compose Overview from Calendar and Tasks models

Reuse `EventRow` and `TaskRow` directly and add only date filtering.

This minimizes types but makes grouped dates awkward and risks coupling the Overview layout to
models designed for a single day or the full task list. Rejected.

### 3. Replace Calendar’s initial surface with the overview

Make the seven-day agenda the Calendar landing surface and put month navigation behind a
secondary action.

This would reduce navigation changes but weakens the month-calendar mental model and does not
give the user the explicit at-a-glance destination requested. Rejected.

## Design

### 1. Navigation and Overview placement

Add Overview as the first destination in the bottom navigation and make it the default tab.
Keep Calendar, Tasks, and Settings in their existing order after it:

```text
┌─────────────────────────────┐
│ Nest       Synced · 2 min ago│
├─────────────────────────────┤
│ Overview                    │
│                             │
│ Today · 18 December         │
│ 09:00  Dentist               │
│ 18:00  Dinner                │
│                             │
│ Tomorrow · 19 December      │
│ No events                   │
│                             │
│ Open tasks                  │
│ □ Buy groceries             │
│ □ Take out bins             │
├─────────────────────────────┤
│ Overview Calendar Tasks ... │
└─────────────────────────────┘
```

The active tab remains visibly selected and each tab retains an accessible label. The Overview
screen should fit the first useful items into the 420x640 window and scroll for longer content.

### 2. Overview event data

Introduce UI-facing presentation data rather than changing `nest-core`:

- `OverviewDay`: local ISO date, human-readable day label, and event rows.
- Reuse `EventRow` for event title/time/location and direct editing.
- Generate one `OverviewDay` for each of the seven inclusive local dates.
- Use the existing `events_for_day` logic so recurrence, time zones, and ordering stay consistent.
- Label day 1 as “Today”, day 2 as “Tomorrow”, and later days with weekday plus date.

The screen should omit empty future days unless showing them helps orient the user; the builder
should prefer compactness and show a single “No upcoming events” state when all seven days are
empty. The selected-day Calendar heading uses an ordinal day number:

- `1st`, `2nd`, `3rd`;
- `11th`, `12th`, `13th`;
- all other numbers use `th`.

The copy is rendered as “Events on the 18th”, without exposing the ISO date in the visible
heading.

### 3. Overview task data

Show an “Open tasks” section after events:

- include all incomplete tasks;
- sort tasks with due dates ascending, then undated tasks;
- show due date and assignee metadata where present;
- preserve the existing checkbox toggle behavior;
- activate the existing task editor from the row;
- show a concise empty state when no tasks are open.

This intentionally keeps undated open tasks visible while still giving due tasks priority.
Completed tasks remain available in the Tasks screen but do not dominate Overview.

### 4. Loading, error, and empty states

Overview should use the existing global error/status behavior and not invent a separate sync
pipeline. It should provide:

- “No upcoming events” when the seven-day event horizon is empty;
- “No open tasks” when all tasks are complete;
- the existing error banner when data preparation or an operation reports an error;
- readable content while offline, using the locally stored household data.

### 5. Packaging icon

Replace `packaging/icon.svg`’s placeholder with a static Nest mark:

- blue rounded-square background using the app accent family;
- a simple white nest/bowl silhouette;
- two small, balanced dots suggesting the two household members;
- no fine detail that disappears below 32px;
- no text or letters in the mark.

Use native mobile launcher assets:

- Android receives launcher icon resources and references them from `AndroidManifest.xml`.
- iOS receives an asset catalog with the app icon and references it from `project.yml`.
- The source artwork remains a static repository asset; generated platform assets are derived
  from it and are not hand-edited.

Verify the icon appears in Android and iOS build products without changing bundle identifiers.

## Accessibility and interaction quality

- Overview tab has an accessible label and clear selected state.
- Event rows keep direct accessible editing labels.
- Task checkboxes and row actions retain existing labels.
- Day headings are readable text, not color-only grouping.
- All interactive controls remain at least 48px.
- The icon is decorative branding, not a required UI affordance.

## Validation and success criteria

- Overview is the default screen and exposes upcoming events for today plus six days.
- If the app remains open across midnight, Overview rolls to the new local Today and recomputes
  the seven-day window without requiring a restart.
- Recurring events appear on the correct local dates.
- Open due and undated tasks appear in the intended order; completed tasks do not.
- Event rows edit events and task controls toggle/edit tasks using existing behavior.
- Calendar headings render correct ordinal suffixes, including 11th–13th.
- Existing Calendar, Tasks, Settings, sync, persistence, and accessibility tests continue to pass.
- Packaging checks confirm the new icon is used by Android and iOS build products.
- `./dev check` passes.

## Implementation decisions left to the builder

- Exact Slint struct names and whether grouped event data is represented as a model of structs
  or parallel models.
- Exact concise copy for weekday/date labels.
- Whether empty future days are omitted or rendered as compact placeholders, subject to the
  420x640 density requirement.
- Exact Android density resource generation and iOS asset catalog scales, subject to the
  platform build tooling available in the repository.
- The smallest packaging smoke test that proves the SVG is included without requiring macOS
  tooling on Linux.
