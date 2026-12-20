# Modern UI/UX pass: design

Status: approved. Date: 2026-12-20.

## Intent and why

The desktop build is unreadable on machines with a dark system color scheme, and the app's screens
do not yet follow a consistent modern visual/UX system. The goal is a readable, accessible,
theme-aware UI across desktop and mobile without changing the app's data model, sync behavior, or
existing navigation model.

Root cause of the desktop bug: Slint's Fluent palette follows the system color scheme (dark on this
machine), so default `Text` foregrounds are white/light while every screen hard-codes light
backgrounds (`#fafafa`, `#ffffff`, `#e8e8e8`). Result: white text on near-white panels and
mismatched standard widgets.

## Goals

- Fix light/dark readability completely, using Slint `Palette`/`StyleMetrics` tokens rather than
  hard-coded colors.
- Establish shared design tokens: semantic colors (background, surface, text, secondary text,
  border, accent, danger, success), spacing scale, radii, and type scale.
- Apply modern UI/UX practices: clear hierarchy, consistent 8px spacing, 48px touch targets,
  card surfaces with subtle borders, clear primary/secondary/destructive actions, labeled form
  fields, visible focus/selection states, empty states, inline error/status feedback, and
  accessible labels.
- Keep the mobile-first 420×640 layout; let the desktop window adapt cleanly (max content width,
  stable layout) rather than introducing a new desktop interaction model.
- Preserve all existing Slint properties, callbacks, and headless UI test expectations.

## Non-goals

- No data-model, sync, or persistence changes.
- No new interaction models: no date/time picker widgets, modal dialogs, side rail, icon library,
  undo/confirm flows, or notification changes.
- No new dependencies or Slint version bumps.
- No new screens or features.

## Constraints

- Slint 1.19 exact pin; `ui -> core` dependency direction; no `slint` in core.
- Offline-capable software renderer for mobile; all styling must work with both software and
  femtovg renderers.
- Existing headless UI tests (`crates/nest-ui/tests/ui.rs`) must keep passing unchanged unless
  new tests are added.
- `./dev check` must pass; SPDX headers on new `.slint` files.

## Approaches considered

1. **Theme fix only** — swap hard-coded colors for `Palette`/`StyleMetrics` tokens. Fixes
   readability but leaves weak hierarchy and feedback states. Not enough for the request.
2. **Theme + modern UI pass (chosen)** — add `ui/theme.slint` with semantic tokens and small
   reusable components, then restyle the shell, calendar, tasks, editors, and settings while
   preserving all bindings and interactions.
3. **Full redesign** — add pickers, modals, desktop navigation, icons, undo flows. Larger scope,
   changes interaction patterns and tests; rejected for now.

## Design

### Theme

Add `crates/nest-ui/ui/theme.slint` exporting design tokens derived from Slint's `Palette` and
`StyleMetrics`:

- `background`, `surface`, `surface-muted`, `text`, `text-secondary`, `text-tertiary`, `border`,
  `accent`, `accent-text`, `danger`, `danger-surface`, `success`, `success-surface`, plus radii
  (`radius-sm = 6px`, `radius-md = 10px`, `radius-lg = 14px`) and spacing tokens.
- Derive light/dark-aware colors from `Palette.*` and `StyleMetrics.dark-color-scheme`; keep
  contrast at WCAG AA or better for normal text.
- Reusable small components where they reduce repetition and enforce consistency: maybe section
  label, card, status banner, button style helpers, form field wrapper. Implement as simple
  `.slint` components that wrap std-widgets rather than replacing standard controls.

### App shell (`app.slint`)

- Top app bar: app title plus compact sync status pill/area, and a clear Refresh button. Status
  text uses semantic colors (secondary for idle, accent for syncing, danger for failure, success for
  synced) without relying on color alone (keep text labels).
- Content area on `background` token.
- Bottom navigation: three equal tabs with active indicator (accent background/text or underline)
  and clear pressed/selected states, still 56px tall touch targets.
- Keep route overlays for event/task editors and existing Timer.

### Calendar (`calendar.slint`)

- Header row with month title and prominent previous/next month buttons.
- Weekday header in secondary text; month grid cells with selected-day filled accent, today
  distinguished if available in model (avoid model changes: use selected state at minimum), event
  dots using accent.
- Week strip cards, primary "Add event" button, section heading, event cards with subtle border,
  clear title/time/location hierarchy, and a friendly empty state.
- Render calendar error text near the top if present (bug noted in handover: error-text not
  rendered) by adding an `error-text` input wired from root.

### Tasks (`tasks.slint`)

- Page title, primary "Add task", error banner, empty state.
- Task cards: large checkbox target, title with done styling (muted + strikethrough if Slint
  supports `text-decoration`; otherwise muted), metadata line, clear Edit and destructive Delete
  styling while keeping touch targets.
- Task editor: labeled fields, multiline notes where feasible without changing existing bindings,
  helper text for date format, grouped action row with Cancel, Delete, Save hierarchy.

### Settings (`settings.slint`)

- Grouped sections: Household (identity + names), Home hub (address + key with helper text), and
  Sync status (last synced, error/success feedback).
- Full-width primary Save button, clear field labels and placeholders, face-preserving passwords?
  Keep normal LineEdit (no behavior change) unless safe.
- Show sync status/last sync as a card row.

### Event editor (`event_editor.slint`)

- Same form styling as task editor: page title, labels, helper text, recurring section, error
  banner, action row (Cancel / Delete / Save) with clear hierarchy.

### Accessibility and UX details

- Add `accessible-label` (and roles where applicable) on icon-only or glyph buttons and custom
  touch areas; keep text labels on all actions.
- Minimum 48px interactive targets; 8px spacing rhythm; readable line lengths.
- Empty, loading, error, and success states use explicit text.
- No color-only meaning: selected states have fill + text weight/contrast; error includes text.

## Verification

- `./dev check` (fmt, clippy, tests, SPDX).
- Headless UI tests continue to pass; add tests for theme-independent bindings if needed (e.g.,
  existing behavior; optionally render smoke test if practical without brittle snapshots).
- Manual check by running the desktop binary in the dark system session on this machine to confirm
  text/controls are readable in dark mode; light/dark token definitions reviewed for contrast.

## Calls made by author

- Keep Fluent std-widgets style (no style switch) and centralize tokens in `theme.slint`.
- No new Slint dependencies or version changes.
- Keep existing model/struct shapes; avoid backend changes except rendering `error-text` on
  calendar if it fits cleanly.
