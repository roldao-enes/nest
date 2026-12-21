# Compact Primary Actions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reduce the visual footprint of Add event and Add task while preserving primary emphasis, touch accessibility, and correct plus-label alignment.

**Architecture:** Keep `PrimaryButton` as the shared themed control, but make its content width explicit and let callers center it instead of stretching it across the screen. Use a fixed icon slot and centered horizontal layout so the plus icon and label align consistently.

**Tech Stack:** Rust, Slint 1.19, existing headless Slint UI tests.

**Spec:** Approved compact content-width action design from the conversation.

## Global Constraints

- Preserve minimum 48px touch targets and existing accessible labels/callbacks.
- Keep Add event and Add task visually primary without making them full-width.
- Do not change data flow, persistence, or standard secondary controls.
- Keep all new/modified `.slint` files under the existing GPL SPDX requirements.
- Run `./dev check` before completion.

## Review Focus

- Buttons remain easy to discover and activate at the 360px minimum width.
- Button height remains at least 48px after width is reduced.
- Plus icon and label share a common vertical center and stable spacing.
- Accessible action labels and callbacks remain unchanged.
- Save buttons retain their existing full-width editor/settings layout unless explicitly scoped otherwise.

---

### Task 1: Compact Add event/Add task actions

**Files:**
- Modify: `crates/nest-ui/ui/theme.slint`
- Modify: `crates/nest-ui/ui/calendar.slint`
- Modify: `crates/nest-ui/ui/tasks.slint`
- Test: `crates/nest-ui/tests/ui.rs` (existing accessibility and minimum-width tests)

**Interfaces:**
- Consumes: Existing `PrimaryButton` text/icon/layout properties and Add event/Add task callbacks.
- Produces: Content-width primary actions with unchanged accessible labels and callbacks.

- [ ] **Step 1: Implement content-width sizing in `PrimaryButton`**

Keep `min-height: Theme.touch-target`, remove any implicit horizontal stretch behavior, and add horizontal padding around the icon/label content. Preserve the fixed icon slot and centered `HorizontalLayout`.

- [ ] **Step 2: Center Add task in its section**

Remove the Add task button’s `horizontal-stretch: 1` binding and place it in a centered layout or use the parent’s alignment so the button takes only its content width.

- [ ] **Step 3: Center Add event in the calendar footer**

Remove the Add event button’s full-width stretch while retaining the footer’s horizontal centering and its 48px height.

- [ ] **Step 4: Run focused UI tests**

Run:

```sh
cargo test -p nest-ui --test ui calendar_ --locked
cargo test -p nest-ui --test ui settings_and_task_actions_are_clear --locked
```

Expected: PASS, including accessible Add event/Add task actions and minimum-width layout coverage.

- [ ] **Step 5: Run repository verification**

Run:

```sh
./dev check
```

Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/nest-ui/ui/theme.slint crates/nest-ui/ui/calendar.slint crates/nest-ui/ui/tasks.slint docs/superpowers/plans/2026-12-21-compact-primary-actions.md
git commit -m "fix(ui): compact primary add actions"
```
