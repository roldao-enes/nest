# Laws of UI review and improvement suggestions

Status: proposal for review. Date: 2026-12-21.

Reference: [Laws of UI](https://www.uilaws.com/) — Symmetry, Rule of Thirds, White Space,
Color Theory, Typography Hierarchy, Consistency, Proximity, Contrast, Closure, Continuity,
Fitts's Law, Hick's Law, and Jakob's Law.

Scope: current `crates/nest-ui/ui/*.slint` and `crates/nest-ui/src/*.rs` in the working
tree, including the Overview and Laws of UX refactor work. This complements
`docs/superpowers/specs/2026-12-21-laws-of-ux-refactor-design.md`; it focuses on visual
and interaction principles from uilaws.com rather than cognitive-load theory.

This document records review findings and suggested improvements. It does not approve an
implementation or require changes to `nest-core`, persistence, or sync behavior.

## Overall assessment

Nest already has a solid foundation:

- Semantic `Theme` tokens for color, spacing, radii, and elevation, with light/dark support.
- A single-column mobile-first layout, centered content width, and four equal bottom tabs.
- Mostly 48px form controls and row actions, accessible labels, and headless UI tests.
- Clear primary/destructive action distinction in editors, plus progressive disclosure for
  optional fields.
- Explicit empty, error, and sync states, with text labels rather than color-only status.
- A complete six-week month grid, selected-day agenda, and an Overview that shows the next
  seven days plus open tasks.

The main opportunities are consistency across screens, target sizing and reachability,
stronger section grouping, fixing a few contrast/typography issues, and making existing
data and primary actions easier to discover.

## Findings by law

### 1. Symmetry

**Observed:** The content column and bottom tab bar are centered and capped at
`Theme.page-max-width` (560px), but the top app bar spans the full window width. On a wide
desktop window, the title and Refresh button sit at the far edges while the body is centered,
breaking the shared alignment.

**Suggestion:** Constrain the top bar's inner layout to the same centered max-width as the
body and tab bar, with matching horizontal padding. Keep the four equal-width tabs.

**Priority:** P1.

### 2. Rule of Thirds

**Observed:** Literal 3×3 composition is not a useful goal for this one-column mobile app,
but the focal hierarchy is flat. Overview gives “Today” the same heading treatment as later
days, and Settings/Overview offer no strong visual entry point.

**Suggestion:** Use the principle for focal balance rather than a literal grid: make “Today”
and the first upcoming item the strongest content anchor on Overview, and give each screen one
clear primary action. Avoid adding decorative columns or splitting the mobile layout into
thirds.

**Priority:** P2.

### 3. White Space

**Observed:** Internal card and form spacing is generally comfortable, but major groups are
not separated much more than items inside them. Settings section headings follow the previous
control by only `space-md` (12px); Overview's “Open tasks” heading has the same spacing as day
groups; Calendar's selected-day heading is only `space-sm` (8px) below the month grid.

**Suggestion:** Establish a two-level rhythm: 8–12px within a group and 24px (or a divider)
between major groups. Use whitespace and tonal grouping instead of adding more borders and
shadows to every card.

**Priority:** P1.

### 4. Color Theory

**Observed:** Semantic tokens are a strength, and status is never conveyed by color alone.
Two issues stand out:

- Light-theme `text-tertiary` (`#00000073`, about 3.4:1 on white) is used for 12–13px helper
  and empty-state text, below WCAG AA (4.5:1) for normal text.
- Red delete icons repeat on every task row, drawing attention away from the task title and
  completion control. Card borders/surfaces are also very subtle when shadows are unavailable.

**Suggestion:** Darken the light tertiary token to meet 4.5:1, verify accent/danger/success
contrast in both themes, and reserve danger red for a deliberate destructive action (for
example, the editor Delete button or an overflow action) rather than every row. Keep accent
for selection and primary actions, and confirm card boundaries remain visible without shadows.

**Priority:** P0 for contrast; P1 for color hierarchy.

### 5. Typography Hierarchy

**Observed:** Editors start with a 26px `PageTitle`, while Overview, Calendar, Tasks, and
Settings have no screen-level title; only the 18px “Nest” app bar label is present. Many font
sizes and weights are hard-coded in screens instead of using `Theme` tokens. The top bar sync
label combines “Synced” with “Last synced: …”, which is long enough to elide at 360px width.

**Suggestion:** Choose one consistent screen-heading pattern — either show the active
destination in the app bar or give every screen a compact page title. Move remaining font
sizes/weights into `Theme` tokens. Keep the top bar status short (for example, “Synced” plus a
relative time) and show the full timestamp in Settings.

**Priority:** P1.

### 6. Consistency

**Observed:** Similar jobs use different patterns:

- Add actions: Tasks has a full-width, non-primary “Add task” at the top; Calendar has a
  primary “Add event” at the bottom of a scrolling page; Overview has no add action.
- Screen padding is 12px on Calendar and 16px on the other screens.
- Error banners appear in different positions, and cancelling an editor does not always clear
  a stale error on the underlying screen.
- Copy varies: “Not synced” in the shell versus “Never synced” in Settings; empty states mix
  sentence punctuation.
- Editing an existing event or task starts with “More details” collapsed even when optional
  fields contain saved values.
- Custom controls use mixed sizes (40px, 44px, 48px) and different button treatments.

**Suggestion:** Define shared screen patterns: one page header/padding, one primary-action
placement, one error-banner placement, and one copy style. Clear transient errors when opening,
cancelling, or successfully completing an operation. Auto-expand optional details when an
existing record has values, or show a summary on the disclosure control (for example,
“More details · Clinic · Weekly”). Unify custom button dimensions.

**Priority:** P0 for stale-error/state behavior; P1 for the remaining patterns.

### 7. Proximity

**Observed:** Task rows place checkbox, title, Edit, and Delete in one compact row; the
destructive Delete target sits directly beside Edit. Settings fields and sections run together
because group spacing equals item spacing. Errors on the Tasks screen appear under the Add
button, away from the row that failed.

**Suggestion:** Increase space before section headings and between major groups. Make the task
row itself open the editor, keep completion as the primary row action, and move Delete to the
editor or an overflow/undo path so destructive actions are not adjacent to frequent ones.
Keep errors close to the screen or control they describe.

**Priority:** P1.

### 8. Contrast

**Observed:** Primary and secondary text contrast is good, and selected states use fill plus
weight/contrast. Risks are the tertiary text token, subtle card boundaries without shadows,
and custom `TouchArea` controls that have hover/pressed styling but no visible keyboard focus
state.

**Suggestion:** Fix tertiary text contrast, strengthen the surface/border fallback enough to
separate cards when shadows do not render, and add a visible focus treatment to `IconButton`,
`DestructiveButton`, tabs, and clickable rows. Recheck error/success colors in both themes.

**Priority:** P0.

### 9. Closure

**Observed:** The six-week month grid shows adjacent-month days, cards and banners have
complete boundaries, and selected states are explicit. Gaps:

- Bare icon buttons are transparent until hover/pressed, so on touch they look like floating
  glyphs rather than complete buttons.
- Clickable event cards have no edit/chevron affordance; task rows expose a separate Edit icon.
- Collapsed “More details” hides saved values, making an existing record look simpler than it
  is.

**Suggestion:** Give icon-only controls a subtle visible container/state, add a small
affordance to cards that open an editor, and make the disclosure state reflect whether optional
data exists.

**Priority:** P1.

### 10. Continuity

**Observed:** Alignment breaks between the full-width top bar and centered content/tabs.
Vertical starting positions differ between Calendar (12px padding) and the other tabs (16px).
Interaction continuity also differs: tapping an event card edits it, while a task row requires
the separate Edit icon.

**Suggestion:** Align the app bar, screen padding, and content edges. Make task rows tappable
to edit just like event cards, and keep primary actions in a predictable location. Use one
elevation rule: chrome and transient editors may elevate; static list cards can rely on border
and tonal contrast.

**Priority:** P1.

### 11. Fitts's Law

**Observed:** Most form and row controls meet 48px, but month cells are 40px high, previous/next
month buttons are 40×40px, and Refresh is 44×44px. “Add event” sits at the end of the scrolling
Calendar content, so it can be off-screen. Edit and Delete are adjacent 48px targets in task
rows.

**Suggestion:** Bring every interactive target to at least 48×48px. Keep the 7-column grid at
a 12px side inset on 360px-wide windows if needed to preserve 48px-wide cells. Keep “Add event”
reachable without scrolling (pinned action or header/FAB). Separate destructive row actions
from frequent ones or provide undo feedback.

**Priority:** P0 for target sizes; P1 for reachability and destructive adjacency.

### 12. Hick's Law

**Observed:** Four bottom tabs are appropriate. Settings presents many controls at once
(identity, two names, address, key, Save, status). Task rows present checkbox, edit, delete,
and row activation. Editors reduce choices well with progressive disclosure, but hide populated
details when reopening a record.

**Suggestion:** Once paired, collapse connection fields behind a summary (“Home hub connected
· Edit”) while keeping first-run setup visible. Make the task row tap edit and remove the
redundant Edit icon; move Delete to the editor or a secondary menu. Preserve progressive
disclosure and show a summary/auto-expand when optional fields contain values.

**Priority:** P1–P2.

### 13. Jakob's Law

**Observed:** Bottom tabs, month grid, checkboxes, cards, and refresh icon are familiar.
Less familiar patterns include raw `YYYY-MM-DD HH:MM` text fields for date/time, Cancel shown
as a back arrow at the bottom of a full-screen editor, “I am person B” as an implementation-
centric identity choice, immediate row deletion without undo, and an unmasked raw hex pairing
key.

**Suggestion:** Use familiar editor chrome (top-bar Cancel/Save or a clearly labeled Cancel
without a back-arrow metaphor). Rename identity copy around “This device belongs to …”.
Plan date/time pickers or input masks as a later improvement. Provide undo or confirmation for
destructive actions, or move delete into the editor. Keep the pairing key helper clear and
consider a show/hide treatment later.

**Priority:** P1 for editor/delete/identity patterns; P2 for date/time and key input.

## Prioritized improvement suggestions

### P0 — Fix before the next visual polish pass

1. **Meet the target-size and contrast floor.** Raise month cells, month navigation, and
   Refresh to at least 48×48px; fix light `text-tertiary` to at least 4.5:1; add visible focus
   states for custom touch controls.
2. **Make state feedback consistent.** Clear stale errors on cancel/open/success, place error
   banners in one predictable position, and keep status copy concise in the top bar while
   preserving full details in Settings.
3. **Expose existing optional data.** When editing a record with location, notes, recurrence,
   due date, or assignee, auto-expand “More details” or summarize the populated fields on the
   disclosure control.

### P1 — Structural consistency and usability

4. **Create a shared screen scaffold.** Constrain the top bar to the page max-width, use one
   page padding/heading pattern, and set 24px spacing between major groups.
5. **Unify primary and destructive actions.** Use one primary Add placement/style per screen,
   keep Calendar's Add reachable, make task rows tappable to edit, and move row-level Delete
   away from Edit or add undo.
6. **Clarify Settings grouping.** Group identity, connection, and sync status as distinct
   blocks; collapse connection fields behind a summary once configured.
7. **Use one elevation rule.** Reserve stronger elevation for chrome and editor overlays;
   use border/tonal contrast for static cards and verify the fallback without shadows.

### P2 — Familiarity and focal polish

8. **Strengthen focal hierarchy.** Emphasize “Today” and the first upcoming item on Overview;
   keep one clear primary action per screen.
9. **Adopt familiar input patterns where feasible.** Replace back-arrow Cancel with familiar
   editor chrome, rename identity copy, and plan date/time pickers or masks plus a pairing-key
   show/hide treatment in a later pass.

## Constraints and validation

- Keep changes in `crates/nest-ui`; preserve `MainWindow` properties, callbacks, persistence,
  recurrence, and sync behavior.
- Preserve the 420×640 preferred layout and 360×480 minimum.
- Use `Theme` tokens and standard Slint widgets; keep all new `.slint` files GPL-3.0-or-later.
- Add or update headless UI tests for target sizes, focus/state semantics, stale-error clearing,
  disclosure summaries, and consistent labels.
- Manually check light/dark themes, 360×480 and 420×640 layouts, wide desktop alignment, and
  rendering with and without shadows.
- Run `./dev check` before completion.
