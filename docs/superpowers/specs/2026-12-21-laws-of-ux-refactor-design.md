# Laws of UX refactor: design

Status: ready for approval. Date: 2026-12-21.

## Intent and why

Nest already has a coherent visual foundation: shared theme tokens, light/dark colors,
accessible labels, touch-sized controls, and explicit empty/error states. The next UI/UX
pass should improve how the product helps two household members complete their main jobs:

- see what is happening on a shared calendar;
- add or update an event without unnecessary decisions;
- manage shared tasks quickly;
- understand whether their data is safely synchronized;
- connect the app to the household hub without needing to understand its implementation.

The refactor follows the Laws of UX by reducing avoidable cognitive load, clarifying the
calendar mental model, preserving familiar navigation, making system status visible, and
giving destructive actions stronger hierarchy.

## Goals

- Make the calendar read as one clear month-to-selected-day workflow.
- Make event and task creation fast for the common case, while keeping optional fields
  available when needed.
- Make first-run household setup understandable to a non-technical user.
- Make sync state persistent, legible, and actionable without relying on color alone.
- Make Save, Cancel, and Delete visually and behaviorally distinct.
- Use familiar semantic icons to reduce label width and improve scanability in compact
  controls, without making the interface icon-dependent.
- Add restrained visual elevation to distinguish app chrome, primary actions, and transient
  surfaces from the page background.
- Preserve the current mobile-first layout, cross-platform Slint implementation, and
  existing data model.
- Keep keyboard, touch, and accessibility behavior discoverable and consistent.

## Non-goals

- No changes to the core data model, persistence format, sync protocol, or recurrence logic.
- No new third-party dependencies or Slint version changes.
- No native calendar integration, notifications, cloud service, or multi-household support.
- No broad desktop-only interaction model such as a side rail or split-pane workspace.
- No requirement to add date/time picker widgets in this pass.
- No visual redesign detached from the existing theme and standard Slint widgets.

## Anti-goals

- Do not make the app look polished while leaving the first-run and sync mental models unclear.
- Do not hide important data or errors behind unexplained icons.
- Do not use decorative shadows or inconsistent elevation that makes every card compete for
  attention.
- Do not add more navigation modes merely to expose more calendar views.
- Do not force users to understand IP addresses, hexadecimal keys, or recurrence internals
  before they can use the basic app.
- Do not make destructive actions easier to trigger than the primary save path.

## Constraints

- `crates/nest-ui` remains the only UI surface; `crates/nest-core` remains UI-free.
- Existing `MainWindow` properties, callbacks, and model structs should remain compatible
  unless a narrowly scoped UI state property is required.
- Preserve the 420x640 mobile-first window and the 360x480 minimum.
- Continue using the shared `Theme` tokens and Slint standard widgets.
- All new `.slint` files require the GPL-3.0-or-later SPDX header.
- Existing headless UI tests must continue to pass; add interaction/accessibility tests for
  the new states and hierarchy.
- `./dev check` must pass before completion.

## Approaches considered

### 1. Visual polish only

This would refine spacing, typography, button hierarchy, and status styling while retaining
the current information architecture. It is low risk, but it does not resolve the competing
calendar views, technical setup friction, or form overload.

### 2. Task-first information architecture — chosen

This keeps the existing screens and data model but reorganizes them around the most common
user tasks:

- Calendar presents a clear month context, selected day, and day agenda.
- Editors lead with essential fields and progressively reveal optional details.
- Settings explains household identity and connection in user terms, with technical details
  secondary.
- Sync status is a persistent component with explicit idle, syncing, success, and failure
  states.
- Destructive actions are separated from the primary save action and require an intentional
  path.

This is the recommended balance of UX improvement, implementation cost, and compatibility.

### 3. Full calendar-product redesign

This would add dedicated month/week/day modes, richer pickers, gesture navigation, modal
sheets, and onboarding. It could produce the strongest long-term calendar experience but
would introduce a new interaction model, larger test surface, and more Slint-specific risk.
It is out of scope for this pass.

## Design

### 1. App shell and sync status

Keep the current three destinations—Calendar, Tasks, Settings—and the familiar top/bottom
shell. Improve the shell by:

- showing a compact status component with text and a clear state treatment for Not synced,
  Syncing, Synced, and failure;
 - showing the last successful sync time in the main workflow alongside the current status;
- making Refresh a secondary action whose label and enabled/disabled state reflect whether a
  sync is already running;
- preserving accessible names and exposing state changes as text, not color alone;
- ensuring the active tab is visually distinct without making every tab look like a primary
  call to action.
- using compact, familiar icons for Refresh, Add, Edit, Delete, navigation, and disclosure
  where they save meaningful horizontal space; the accessible label and, where useful, a
  visible text label remain available.
- adding a subtle elevated treatment to the top and bottom app chrome so the content boundary
  remains clear while scrolling;

The shell should answer “where am I?” and “is my data current?” at a glance.

### 2. Calendar

The calendar should establish one dominant reading order:

1. Calendar title and current month.
2. Month navigation.
3. Month grid, with selected day clearly indicated.
4. Selected-day agenda heading and events.
5. Add event action.

Remove the existing week strip. The month grid plus selected-day agenda is the sole calendar
flow, which reduces duplicated representations and leaves more vertical space for the events
that matter on the selected day.

Additional behavior:

- Keep month navigation buttons large and labeled.
- Use left/right navigation icons for previous/next month, retaining accessible labels and
  text alternatives where the glyph alone would be ambiguous.
- Preserve event indicators in the grid, but pair them with text in the agenda.
- Make the selected date and agenda heading explicit.
- Keep empty and error states close to the content they describe.
- Preserve direct event editing from an event row.
- Avoid adding a separate week/day navigation system in this pass.

### 3. Event and task editors

Use the same form pattern for both editors:

- title first and visually primary;
- essential scheduling/task fields next;
- optional details grouped under a clearly labeled “More details” region or equivalent
  progressive-disclosure treatment supported by Slint;
- inline helper text only where the current text format is unavoidable;
- validation errors adjacent to the relevant form or action area;
- Save as the clear primary action;
- Cancel as a neutral escape action;
- Delete separated visually from Save and styled as destructive; no confirmation step is added
  in this pass.
- Use semantic action icons where they reduce form-row width (for example Save, Delete,
  disclosure, and back), but never remove the accessible name or make a critical action
  identifiable by color alone.

For events, recurrence and repeat-until belong in optional details. For tasks, notes,
assignee, and due date should not compete equally with the title and completion state.
The exact disclosure mechanism is a builder decision constrained by Slint capabilities; it
must preserve existing bindings and remain accessible by keyboard and assistive technology.

### 4. Settings and first-run connection

Settings should be organized around the user’s understanding rather than the implementation:

- Household identity: the two names and “I am person B”.
- Connect to home hub: address and pairing key, with plain-language explanation of why they
  are needed.
- Sync status: last successful sync, current state, and actionable failure text.

The screen should make the basic path obvious and keep technical helper text available
without making the form feel like a developer configuration panel. If the existing model
does not support QR pairing or discovery, do not invent those features; improve copy,
grouping, focus order, and validation around the current manual setup.

### 5. Error, loading, and success states

Every user-triggered operation should have a visible state transition:

- initial state: explain that the app has not synced yet;
- active sync: show that work is in progress and prevent duplicate refresh actions;
- success: show the last successful sync time;
- failure: explain what the user can do next and retain the last successful sync time.

Errors should not remain visually indistinguishable from a previous screen or operation.
Where practical, clear or replace stale errors when a new operation begins or succeeds.

### 6. Accessibility and interaction quality

- Preserve minimum 48px targets and keyboard reachability.
- Keep accessible labels on glyph buttons, custom touch areas, tabs, and repeated row actions.
- Include selected/expanded state in accessible semantics where supported.
- Do not communicate status by color alone.
- Icons must reinforce meaning rather than carry it alone: every icon-only control has an
  accessible label, and critical actions retain visible text or an adjacent text label.
- Use familiar labels and placement consistent with common calendar/task applications.
- Keep interaction feedback responsive and avoid unnecessary transitions or blocking work.

## Validation and success criteria

The refactor is successful when:

- A new user can identify the current calendar context and selected day without explanation.
- Adding a basic event or task requires only the essential fields before saving.
- Optional details remain discoverable without dominating the initial form.
- A user can tell whether data has never synced, is syncing, succeeded, or failed from the
  main workflow.
- The settings screen explains what is needed to connect the household and why.
- Delete is clearly destructive and cannot be mistaken for Save.
- Existing persistence, calendar, task, recurrence, and sync behavior remains unchanged.
- Headless tests cover the revised shell, disclosure states, status states, and accessibility.
- Manual review covers light/dark themes and the 420x640 layout.
- Manual review confirms that icon glyphs render consistently on supported platforms, remain
  legible in both themes, and do not reduce touch targets.

## Decisions made during review

- Remove the week strip rather than retain it as a “Selected week” context.
- Use visual separation and destructive styling for Delete, without adding confirmation.
- Show current sync status and the last successful sync time in the main shell.
- Use semantic icon glyphs or simple Slint-native shapes rather than adding an icon library.
- Add shared elevation tokens in `Theme`, with a low elevation for shell chrome and a stronger
  but still subtle elevation for transient editor surfaces or primary action emphasis. If the
  target renderer cannot provide reliable shadows, use a border plus tonal surface contrast
  as the fallback.

## Implementation decisions left to the builder

- The smallest accessible progressive-disclosure mechanism supported cleanly by Slint.
- Whether sync state needs one narrowly scoped UI-only property to distinguish active,
  successful, and failed operations.
- Exact copy for setup explanations and failure recovery.
- The test fixtures and interaction assertions needed to protect the resulting hierarchy.
