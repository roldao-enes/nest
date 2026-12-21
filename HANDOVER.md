# Handover — household sync app

Snapshot as of 2026-12-20. Plan: `docs/superpowers/plans/2026-12-20-household-sync-app.md`.
Spec: `docs/superpowers/specs/2026-12-20-household-sync-app-design.md`.

## Current state

- Branch: `feat/household-sync` (local only, nothing pushed).
- HEAD: `54dd02d docs: record phone install and iOS refresh procedure`; working tree clean.
- `./dev check` passes (fmt, clippy, tests, SPDX; `cargo-deny` is not installed locally,
  so the licence check is skipped — CI covers it).
- Tests: `nest-core` 39, `nest-sync` 8, `nest-hub` 6 unit + 3 integration,
  `nest-ui` 19 unit + 16 headless UI tests.
- Tasks complete: 1, 3–13 (including the Task 8b chunking amendment). Task 2 is
  docs-only complete; its physical-device steps are pending. Task 14 is not started.

### Commits on the branch

```
042449c chore: bootstrap nest from slint-starter
5a5762f feat(core): hybrid logical clock
eeea87e fix(core): keep clock strictly increasing at counter overflow
adcaf28 feat(core): last-write-wins field
2f2e8ed feat(core): shared calendar and task model with merge
cf2337d fix(core): do not stamp unchanged fields on upsert
71182ab fix(core): resurrect on real edits, not on no-op saves
4f3734f feat(core): simple recurrence
207fd98 feat(core): persist household and settings
33f6a7c feat(sync): encrypted full-state exchange
40bdf7c feat(sync): chunk household state by half year
f7f575e feat(hub): Raspberry Pi sync service
ace6778 feat(ui): app shell and settings
8f770b5 feat(ui): calendar and event editor
c6952d6 fix(ui): align month grid to weekdays
140b4f2 feat(ui): shared task list
f0f8423 feat(ui): background sync with the home hub
54dd02d docs: record phone install and iOS refresh procedure
```

## What exists

- `crates/nest-core`: HLC clock with 24 h skew rejection, per-field LWW, events/tasks
  with tombstones and merge, recurrence (daily/weekly/monthly/yearly, end date),
  JSON persistence, `Settings`, and `Household::sync_chunks()` (6-month event buckets
  plus a final tasks/names chunk).
- `crates/nest-sync`: Noise-encrypted blocking-socket full-state exchange (`request`,
  `serve_one`), framed and fragmented under the 64 KiB Noise message cap.
- `crates/nest-hub`: Pi hub (`run_once` for tests, `serve_forever` for production),
  key generation/hex encoding, systemd unit in `packaging/pi/nest-hub.service`, docs in
  `docs/hub.md`.
- `crates/nest-ui`: Slint UI with Calendar, Tasks and Settings tabs; event and task
  editors; background sync worker (`src/sync_client.rs`) with 3 s timeout, status line,
  Refresh button, 60 s retry timer after failure, and merge-on-return.
- `docs/ios-install.md`: Android/iOS install procedures and a verification record table
  whose device checks are still marked "Not yet performed".

## Pending plan work

1. **Task 14 — mobile permissions and end-to-end on both phones** (code not started):
   - Add `ACCESS_NETWORK_STATE` to `android/app/src/main/AndroidManifest.xml` (`INTERNET`
     is already present); add `NSLocalNetworkUsageDescription` to the iOS plist
     ("Syncs your shared calendar with the hub at home").
   - Build/install on both phones, enter hub address + key, add an event on Android and a
     task on iPhone, sync; verify cross-device visibility, offline editing with an error
     while the Pi is unplugged, and recovery with no data loss. Record results in
     `docs/ios-install.md`. Commit `feat: mobile network permissions`.
2. **Task 2 device verification** (needs physical phones): Android APK install, iOS
   free-Apple-ID install, SideStore/AltStore refresh helper on Pi or Mac, day 5–6
   auto-refresh, day 8 launch. Fill in the verification table in `docs/ios-install.md`.
3. **Task 9 Step 4** (needs real Pi): deploy `nest-hub`, enable the systemd unit, confirm
   active status and a desktop client sync.
4. **Task 13 Step 4** (needs Pi): run two desktop instances with different data dirs
   against the real Pi and confirm convergence.
5. **Manual visual checks** with `./dev run` (no display in the agent environment): tabs,
   month grid/touch layout, task list/editor, sync status bar/Refresh button.
6. **Final whole-branch review** has not been done; per-task reviews were task-scoped.

## Known issue to fix before shipping

- **Record-id collision between replicas:** `Household::next_record_id()` is
  `max id (including tombstones) + 1`. Two replicas that each create a new event/task
  before syncing both choose the same id, and merge folds their fields into one record.
  The Task 13 concurrent-edit test works around this by giving the hub fixture
  `RecordId(10)`. Needs a deterministic conflict-free id scheme (e.g. device-scoped ids)
  or another agreed fix, with tests.

## Deferred review items (not blockers; triage in final review)

- **Task 8/8b (sync):** per-op timeout allows a dribbling peer to stretch `serve_one`;
  hostname resolution in `request` has no deadline (can exceed the 3 s UI timeout);
  `map_snow` drops the underlying cause; only the first resolved address is tried;
  round-trip fixture lacks recurrence/tombstone fields; several receiver-side Protocol
  branches (unknown flags, mid-chunk end, bad JSON, frame cap) lack dedicated tests;
  sender does not pre-check oversized chunks; `write_transport_message` does not itself
  enforce `MAX_STATE_BYTES`; `REPLY_REFUSED` accepts any flags.
- **Task 9 (hub):** production `serve_forever` loop untested at hub layer (wrong
  key/garbage leaves store unchanged); corrupt-store path untested; `generate_key`
  panics on RNG failure; systemd unit lacks `StateDirectoryMode`/`UMask`; musl doc
  command missing linker env; relative unit path in docs; skew rejections not logged.
- **Task 10 (shell/settings):** no widget test exercising SettingsScreen bindings via
  the tab; viewmodel same-day ordering test; DST-straddling end-time rendering;
  household saved before settings (half-applied save on settings error); `--:--`
  fallback for out-of-range instants.
- **Task 11 (calendar):** CalendarScreen does not render `error-text`; no widget-level
  tests for ComboBox/LineEdit bindings, shift-month, week strip, invalid select-day;
  title-only edit truncates stored sub-minute precision to HH:MM; out-of-range
  shift-month delta silently ignored; visual/touch check pending.
- **Task 12 (tasks):** Cancel leaves stale error text on the list; failed toggle does
  not refresh checkbox visual state; task validation paths untested (bad due date,
  assignee, unknown id); `find_live_task` clones every live draft; unknown-id delete
  silently succeeds; visual check pending.
- **Task 13 (sync client):** store-error divergence after merge (in-memory state
  mutated before save failure; next sync re-merges idempotently); stale result can be
  applied while a new sync is in flight (in_flight cleared before pump; tiny window, no
  data corruption); unpaired app start leaves `sync-status` empty; concurrent-edit test
  overlap relies on a fixed 300 ms sleep; Refresh button click and 60 s Timer firing
  have no widget test.

## Key decisions worth knowing

- Data model: UTC ms + IANA zone; per-field LWW with HLC; deletes are permanent
  tombstones; all created items are shared.
- Sync is full-state: `request`/`serve_one` exchange 6-month event chunks plus tasks and
  names; `PROTOCOL_VERSION = 2`; one 32-byte pairing key (64 hex chars). Version 2
  intentionally rejects older clients that cannot decode device-scoped 128-bit IDs.
- UI state lives in `Rc<RefCell<AppState>>`; the worker thread only receives cloned
  `Household` + `Settings`, an `Arc<Mutex<SyncShared>>` (`in_flight`, `pending`) and a
  `slint::Weak<MainWindow>`. It returns through `slint::invoke_from_event_loop` calling
  `pump-sync`; results merge into the current household so edits made during a sync
  survive.
- Headless tests use `i_slint_backend_testing::init_no_event_loop()`: that backend has no
  event-loop provider, so tests pump `ui.invoke_pump_sync()` in a bounded wait loop.
- `me-is-b` is the agreed UI property name; task assignee indices are 0 = none,
  1 = person A, 2 = person B.
- The SDD workspace (briefs, reports, review diffs, detailed ledger) is gitignored at
  `.superpowers/sdd/2026-12-20-household-sync-app/`; `progress.md` there is the full
  chronological log.

## Environment notes

- Linux x86_64, no display: `./dev run` visual checks need a desktop session.
- No Android SDK/NDK/Gradle installed; `/dev/kvm` exists and ~78 GB free. The Android
  build is arm64-only (`scripts/android.sh`, `abiFilters = arm64-v8a`), so an x86_64
  emulator would need an x86_64 debug build path added (Rust target
  `x86_64-linux-android`, `jniLibs/x86_64`, ABI filter) plus SDK/emulator install.
- Subagent seats spent in the implementation session: 16.

## Suggested next steps

1. Fix the record-id collision with tests (core change; Conventional Commit `fix:`).
2. Add Task 14 mobile permission changes.
3. On a machine with phones/Pi: complete Task 2, Task 9 Step 4, Task 13 Step 4, and the
   Task 14 end-to-end checks; record results in `docs/ios-install.md`.
4. Run the final whole-branch review, triage deferred minors, then merge to `main`.
