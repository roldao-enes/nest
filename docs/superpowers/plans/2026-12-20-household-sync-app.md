# Household Sync App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust + Slint Android/iOS app with a shared calendar and to-do list for two people, kept in sync through a Raspberry Pi 4 on the home network.

**Architecture:** `core` holds the data model and the per-field last-write-wins merge (pure logic). A `sync` crate carries encrypted full-state exchange over blocking sockets. A `hub` binary on the Pi is just another replica running the same merge. The Slint `ui` crate renders local data and triggers sync.

**Tech Stack:** Rust 1.90 / edition 2024, Slint 1.19.0 (software renderer on mobile), `serde_json`, `jiff` (time zones), `snow` (Noise), `getrandom`.

**Spec:** `docs/superpowers/specs/2026-12-20-household-sync-app-design.md`

**Scope of this plan:** spec stages 1 to 4 plus settings and sync status. Reminders and mirroring into Google/Apple Calendar (stages 5 and 6) get their own plans afterwards.

**Working name:** `nest` (author's call; set at `./dev init`). Crates become `nest-core`, `nest-ui`, plus new `nest-sync` and `nest-hub`. If init derives other names, substitute them throughout.

## Global Constraints

- Licence GPL-3.0-or-later; every new `.rs`/`.slint` file starts with `// SPDX-License-Identifier: GPL-3.0-or-later`; dependencies must be GPL-compatible (`./dev check` enforces).
- `core` is `forbid(unsafe_code)`, imports no `slint`, does no I/O beyond the `Persist` trait. Dependencies point one way: `ui -> core`, `sync -> core`, `hub -> {core, sync}`.
- Run `./dev check` before every commit. Commits are Conventional Commits. Never edit versions by hand. Slint stays pinned at `=1.19.0`.
- No async runtime, no SQLite, no CRDT library. Storage is the starter's atomic JSON file (`Persist`); data is held in memory.
- Merge: per-field last-write-wins with a hybrid logical clock; deletes are permanent tombstones; everything created in the app is shared.
- Sync: blocking `std::net`; full-state exchange, one round trip; one household pairing key; reject a sync if any stamp is more than 24 h ahead of the receiver's clock.
- Times are stored as UTC milliseconds plus the IANA zone name. Recurrence: daily, weekly, monthly, yearly only, optional end date.
- Mobile uses the software renderer. Pi target: Raspberry Pi 4, 64-bit Linux (`aarch64-unknown-linux-gnu`; musl if a static binary proves easier).
- iOS: free Apple ID only; re-signing automated with SideStore/AltStore, manual Xcode signing as fallback.

## Review Focus

Failure modes the spec implies but no feature task would otherwise test, most likely first:

1. A phone with a wrong clock (a year ahead) syncs: the sync is rejected with a visible message and no data changes (Tasks 3, 8).
2. A monthly event on the 31st, or a weekly 09:00 event across a daylight-saving change: occurrences stay at 09:00 local and fall on the last day of short months (Task 6).
3. One phone deletes an event while the other edits it: the later stamp wins, and an edit after the delete brings it back (Task 5).
4. A wrong key, garbage bytes or an oversized frame reaches the hub: the connection is dropped, the hub stays up, its data is untouched (Tasks 8, 9).
5. The Pi is off or the Wi-Fi drops mid-sync: the call times out within seconds, local data is unchanged, and the UI shows an error instead of freezing (Tasks 8, 13).

## File Structure

- `crates/nest-core/src/`: `clock.rs` (stamps, clock), `field.rs` (`Lww<T>`), `model.rs` (records, `Household`, merge), `recurrence.rs`, `settings.rs`, `lib.rs` (store, re-exports).
- `crates/nest-sync/src/lib.rs`: encrypted framing, `request`, `serve_one`.
- `crates/nest-hub/src/main.rs`: the Pi service. `packaging/pi/nest-hub.service`, `docs/hub.md`.
- `crates/nest-ui/ui/`: `app.slint` (tab shell), `calendar.slint`, `event_editor.slint`, `tasks.slint`, `settings.slint`. `crates/nest-ui/src/`: `viewmodel.rs`, `sync_client.rs`, `lib.rs`.
- `docs/ios-install.md`.

---

### Task 1: Bootstrap the project

**Files:** create the new project directory `~/Projects/nest`; modify the workspace `Cargo.toml`, add `crates/nest-sync`, `crates/nest-hub` skeletons.

- [ ] **Step 1:** Copy the template to `~/Projects/nest`, delete `.git`, run `git init`, then `./dev init` choosing display name "Nest", platforms `desktop,android,ios` (no web). The spec and plan under `docs/superpowers/` travel with the copy.
- [ ] **Step 2:** Run `./dev doctor` and `./dev check`; expected: both pass on the untouched starter. Run `./dev hooks`.
- [ ] **Step 3:** Add empty library crate `nest-sync` and binary crate `nest-hub` (each with an SPDX header, `[lints] workspace = true`) to the workspace; each compiles with one placeholder test.
- [ ] **Step 4:** `./dev check` passes; commit `chore: bootstrap nest from nest`.

### Task 2: Prove installs on both phones, including the iOS refresh loop

Runs in parallel with every later task; gates iOS work only.

**Files:** create `docs/ios-install.md`.

- [ ] **Step 1:** `./dev android`, install the APK on the Android phone, confirm the demo window opens. Record the steps in `docs/ios-install.md` under "Android".
- [ ] **Step 2:** `./dev ios`, sign with the free Apple ID in Xcode, install on the iPhone, confirm it opens. Record steps.
- [ ] **Step 3:** Install SideStore (or AltStore) and its refresh helper on the Pi; if the Linux-side helper is unreliable, use the Mac. Record the exact setup.
- [ ] **Step 4:** Verification: after day 5 to 6 the app has refreshed itself, and it still launches after day 8 with no manual action. Record the result, or record the fallback chosen (weekly Xcode re-sign). Commit `docs: record phone install and iOS refresh procedure`.

### Task 3: Stamps and the clock

**Files:** create `crates/nest-core/src/clock.rs`; modify `lib.rs` to `pub mod clock`.

**Produces:**
```rust
pub struct DeviceId(pub u64);                       // Copy, Ord, Hash, serde
pub struct Stamp { pub wall_ms: u64, pub counter: u32, pub device: DeviceId } // derives Ord in this field order
pub const MAX_SKEW_MS: u64 = 86_400_000;
pub enum ClockError { TooFarAhead { stamp: Stamp, now_ms: u64 } }
pub struct Clock { /* last: Stamp */ }
impl Clock {
    pub fn new(device: DeviceId, last: Option<Stamp>) -> Self;
    pub fn tick(&mut self, now_ms: u64) -> Stamp;
    pub fn observe(&mut self, remote: Stamp, now_ms: u64) -> Result<(), ClockError>;
}
```

- [ ] **Step 1:** Write failing tests: `tick_is_strictly_increasing_even_if_wall_clock_goes_backwards`; `same_millisecond_bumps_counter` (two ticks at 1000 give counter 0 then 1); `observe_remote_ahead_makes_next_tick_larger`; `observe_rejects_stamp_more_than_24h_ahead` (remote `wall_ms = now + MAX_SKEW_MS + 1` gives `Err(TooFarAhead)` and the clock is unchanged).
- [ ] **Step 2:** Run `cargo test -p nest-core clock`; expect FAIL (module missing).
- [ ] **Step 3:** Implement as above. `tick` uses `max(now_ms, last.wall_ms)` and bumps the counter when equal.
- [ ] **Step 4:** Tests pass; `./dev check`; commit `feat(core): hybrid logical clock`.

### Task 4: Last-write-wins field

**Files:** create `crates/nest-core/src/field.rs`.

**Consumes:** `Stamp`. **Produces:**
```rust
pub struct Lww<T> { pub value: T, pub stamp: Stamp }   // Clone, PartialEq, serde
impl<T: Clone + PartialEq> Lww<T> {
    pub fn new(value: T, stamp: Stamp) -> Self;
    pub fn set(&mut self, value: T, stamp: Stamp);       // applies only if stamp > self.stamp
    pub fn merge(&mut self, other: &Lww<T>) -> bool;     // true if self changed
}
```

- [ ] **Step 1:** Failing tests: `higher_stamp_wins_either_way_round` (merge a into b equals merge b into a); `merge_is_idempotent`; `equal_stamps_keep_existing_value`.
- [ ] **Step 2:** Run `cargo test -p nest-core field`; expect FAIL.
- [ ] **Step 3:** Implement; `./dev check`; commit `feat(core): last-write-wins field`.

### Task 5: Records, `Household` and merge

**Files:** create `crates/nest-core/src/model.rs`.

**Consumes:** `Clock`, `Stamp`, `Lww`. **Produces:**
```rust
pub struct RecordId(pub u64);                              // Copy, Ord, serde
pub enum Person { A, B }
pub struct EventDraft { pub title: String, pub start_ms: i64, pub end_ms: i64, pub all_day: bool,
                        pub zone: String, pub notes: String, pub location: String,
                        pub recurrence: Option<Recurrence> }
pub struct TaskDraft  { pub title: String, pub notes: String, pub done: bool,
                        pub due: Option<String> /* "YYYY-MM-DD" */, pub assignee: Option<Person> }
pub enum ModelError { EmptyTitle, EndBeforeStart, TooFarAhead(ClockError) }
pub struct Household { /* events, tasks: BTreeMap<RecordId, ..>; names: [Lww<String>; 2] */ }  // Default, Clone, serde
impl Household {
    pub fn upsert_event(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId, d: EventDraft) -> Result<(), ModelError>;
    pub fn delete_event(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId);
    pub fn upsert_task(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId, d: TaskDraft) -> Result<(), ModelError>;
    pub fn delete_task(&mut self, clock: &mut Clock, now_ms: u64, id: RecordId);
    pub fn live_events(&self) -> Vec<(RecordId, EventDraft)>;   // excludes deleted; sorted by start
    pub fn live_tasks(&self) -> Vec<(RecordId, TaskDraft)>;
    pub fn merge(&mut self, other: &Household);
    pub fn max_stamp(&self) -> Option<Stamp>;
    pub fn check_skew(&self, now_ms: u64) -> Result<(), ClockError>;  // any stamp > now + MAX_SKEW_MS
}
```
`Recurrence` is defined in Task 6; define a placeholder `pub struct Recurrence;` here and replace it there. Each record stores one `Lww` per field plus `deleted: Lww<bool>`; `upsert_*` stamps only fields whose value changed.

- [ ] **Step 1:** Failing tests: `empty_title_is_rejected`; `end_before_start_is_rejected`; `edits_to_different_fields_both_survive_a_merge` (two replicas change title and location respectively, merge both ways, equal and both changes present); `merge_is_commutative_associative_idempotent` (three replicas); `delete_then_later_edit_resurrects`; `edit_then_later_delete_hides` (Review Focus 3); `json_round_trip_equals`; `check_skew_rejects_a_year_ahead_replica` (Review Focus 1).
- [ ] **Step 2:** Run `cargo test -p nest-core model`; expect FAIL.
- [ ] **Step 3:** Implement. Validation lives in the `upsert_*` functions, before any stamp is taken.
- [ ] **Step 4:** Tests pass; `./dev check`; commit `feat(core): shared calendar and task model with merge`.

### Task 6: Recurrence

**Files:** create `crates/nest-core/src/recurrence.rs`; replace the placeholder `Recurrence`; add `jiff` with `tzdb-bundle-always` to `nest-core`.

**Produces:**
```rust
pub enum Frequency { Daily, Weekly, Monthly, Yearly }
pub struct Recurrence { pub freq: Frequency, pub until_ms: Option<i64> }
pub fn occurrences_between(start_ms: i64, zone: &str, rule: &Recurrence,
                           from_ms: i64, to_ms: i64) -> Result<Vec<i64>, RecurrenceError>;
```
Occurrences keep the local wall-clock time of `start_ms` in `zone`; the first is `start_ms` itself.

- [ ] **Step 1:** Failing tests: `weekly_0900_stays_0900_local_across_spring_forward` (zone `Europe/Lisbon`, 2027-03-27 09:00 start, next weekly is 2027-04-03 09:00 local, i.e. 08:00 UTC); `monthly_on_the_31st_uses_last_day_of_short_months` (Jan 31 gives Feb 28 in 2027); `yearly_feb_29_falls_on_feb_28_in_common_years`; `until_is_inclusive_and_stops_the_series`; `unknown_zone_is_an_error`.
- [ ] **Step 2:** Run `cargo test -p nest-core recurrence`; expect FAIL.
- [ ] **Step 3:** Implement with `jiff::Zoned`, advancing from the original start each time (not from the previous occurrence) so month-end clamping does not drift.
- [ ] **Step 4:** Tests pass; `./dev check` (licence check covers `jiff`); commit `feat(core): simple recurrence`.

### Task 7: Persist the household and settings

**Files:** modify `crates/nest-core/src/lib.rs` (replace `AppState`); create `settings.rs`; modify `nest-ui/src/lib.rs` and `tests/ui.rs` minimally so the demo UI still builds (it shows the live event count).

**Produces:**
```rust
pub struct Settings { pub device: DeviceId, pub me: Person, pub hub_addr: String,
                      pub key_hex: String, pub last_sync_ms: Option<u64>, pub last_stamp: Option<Stamp> }
impl Store {
    pub fn load_household(&self) -> Result<Household, StoreError>;
    pub fn save_household(&self, h: &Household) -> Result<(), StoreError>;
    pub fn load_settings(&self) -> Result<Settings, StoreError>;   // first run: random device id via getrandom
    pub fn save_settings(&self, s: &Settings) -> Result<(), StoreError>;
}
```
Settings are stored in a second file `settings.json` through the same `Persist` machinery (the `Store` takes a file name).

- [ ] **Step 1:** Port the existing four tests to the household (`first_run_is_empty`, `household_round_trips`, `corrupt_file_is_reported_not_overwritten`) and add `settings_first_run_creates_a_device_id_that_persists`.
- [ ] **Step 2:** Run `cargo test -p nest-core`; expect FAIL.
- [ ] **Step 3:** Implement; update `self_check` to open the store and round-trip an empty household. Keep the atomic write.
- [ ] **Step 4:** `./dev check`; commit `feat(core): persist household and settings`.

### Task 8: Encrypted sync transport

**Files:** modify `crates/nest-sync/src/lib.rs`; dependencies `nest-core`, `snow`.

**Produces:**
```rust
pub const PROTOCOL_VERSION: u8 = 1;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
pub enum SyncError { Io(std::io::Error), Timeout, Crypto, Protocol(String), Rejected(String) }
/// Client: connect, send `mine`, return the hub's merged reply. Timeout covers connect and the whole exchange.
pub fn request(addr: &str, key: &[u8; 32], mine: &Household, timeout: Duration) -> Result<Household, SyncError>;
/// Hub side: accept one connection, decrypt, hand the client's household to `handle`, send the reply.
pub fn serve_one(listener: &TcpListener, key: &[u8; 32], timeout: Duration,
                 handle: &mut dyn FnMut(Household) -> Result<Household, String>) -> Result<(), SyncError>;
```
Pattern: `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`, frames length-prefixed, first byte `PROTOCOL_VERSION`.

- [ ] **Step 1:** Failing loopback tests (hub on a thread, port 0): `round_trip_returns_the_handlers_household`; `wrong_key_fails_and_handler_is_never_called` (Review Focus 4); `garbage_bytes_do_not_crash_serve_one` (returns `Err`, next call still works); `oversized_frame_header_is_rejected_without_allocating` (length prefix of `MAX_FRAME + 1`); `unreachable_address_times_out_within_the_limit` (address `10.255.255.1:9`, timeout 1 s, test asserts under 3 s; Review Focus 5); `handler_rejection_reaches_the_client_as_Rejected`.
- [ ] **Step 2:** Run `cargo test -p nest-sync`; expect FAIL.
- [ ] **Step 3:** Implement with blocking sockets and `set_read_timeout`/`set_write_timeout`; bound every read by the frame cap.
- [ ] **Step 4:** `./dev check`; commit `feat(sync): encrypted full-state exchange`.

### Task 9: The Pi hub

**Files:** modify `crates/nest-hub/src/main.rs`; create `packaging/pi/nest-hub.service`, `docs/hub.md`.

**Consumes:** `serve_one`, `Store`, `Household::merge`, `check_skew`.

Command line: `nest-hub --listen 0.0.0.0:7878 --data-dir <dir> --key-file <file>` (key file holds 64 hex characters; `nest-hub --new-key` prints a fresh key). The hub handles connections one at a time; its handler checks skew against the hub's own clock, merges, saves, then replies with the merged household.

- [ ] **Step 1:** Failing integration test in `crates/nest-hub/tests/hub.rs` (hub as a library function `run_once`): `two_clients_converge_through_the_hub` (A adds an event, syncs; B adds a task, syncs; A syncs again; both see both); `late_sync_does_not_lose_older_edits` (B edits at t=10 offline, A syncs at t=20, B syncs at t=30, A syncs again: A has B's edit); `skewed_client_is_rejected_and_hub_data_unchanged`.
- [ ] **Step 2:** Run `cargo test -p nest-hub`; expect FAIL.
- [ ] **Step 3:** Implement `main` and `run_once`; write the systemd unit (restart on failure, runs as an unprivileged user) and `docs/hub.md` (key generation, build for `aarch64-unknown-linux-gnu` on the Pi or by cross-compiling, install, `systemctl enable --now`).
- [ ] **Step 4:** On the real Pi: deploy, enable, check `systemctl status` shows active and a client sync from the desktop build succeeds. Commit `feat(hub): Raspberry Pi sync service`.

### Task 10: UI shell, view models and settings

**Files:** modify `ui/app.slint` into a tab shell (Calendar, Tasks, Settings); create `ui/settings.slint`, `src/viewmodel.rs`; modify `src/lib.rs`.

**Produces:** `viewmodel::events_for_day(&Household, day: (i32,u8,u8), zone: &str) -> Vec<EventRow>` and `viewmodel::task_rows(&Household) -> Vec<TaskRow>` (Slint structs generated from `app.slint`), used by Tasks 11 to 13. The settings screen edits `me`, the two names, `hub_addr` and `key_hex`, and shows "Last synced: <time>" or "Never synced".

- [ ] **Step 1:** Failing headless tests in `tests/ui.rs`: `settings_persist_across_restarts`; `last_sync_text_says_never_on_first_run`.
- [ ] **Step 2:** Run `cargo test -p nest-ui`; expect FAIL.
- [ ] **Step 3:** Implement the shell, settings screen and callbacks. The tab bar sits at the bottom, with touch targets of at least 48 px.
- [ ] **Step 4:** `./dev check`; `./dev run` shows three tabs; commit `feat(ui): app shell and settings`.

### Task 11: Calendar views and event editor

**Files:** create `ui/calendar.slint`, `ui/event_editor.slint`; modify `viewmodel.rs`.

Month grid with a dot on days that have events, tapping a day shows its day list, plus a week strip. Editor fields are those of `EventDraft`; recurrence is a dropdown (none/daily/weekly/monthly/yearly) with an optional end date. Saving calls `Household::upsert_event` with the local clock, then `save_household`.

- [ ] **Step 1:** Failing headless tests: `adding_an_event_shows_it_on_that_day`; `editing_title_keeps_other_fields`; `saving_an_empty_title_shows_an_error_and_stores_nothing`; `weekly_event_appears_on_each_week_of_the_month`; `deleting_removes_it_from_the_day_list`.
- [ ] **Step 2:** Run `cargo test -p nest-ui`; expect FAIL.
- [ ] **Step 3:** Implement; month math goes through `jiff`, not hand-written.
- [ ] **Step 4:** `./dev check`; run the desktop app and add an event by hand; commit `feat(ui): calendar and event editor`.

### Task 12: Task list

**Files:** create `ui/tasks.slint`; modify `viewmodel.rs`.

List with a checkbox, due date and assignee name; add/edit/delete; done items sort last.

- [ ] **Step 1:** Failing headless tests: `adding_a_task_lists_it`; `checking_a_task_marks_it_done_and_sorts_it_last`; `assignee_name_comes_from_the_household_names`.
- [ ] **Step 2:** Run `cargo test -p nest-ui`; expect FAIL.
- [ ] **Step 3:** Implement; `./dev check`; commit `feat(ui): shared task list`.

### Task 13: Sync client in the app

**Files:** create `src/sync_client.rs`; modify `src/lib.rs`, `app.slint` (sync status line, pull-to-refresh button).

**Consumes:** `request`, `Settings`, `Household::{merge, check_skew}`, `Clock::observe`.

Sync runs on a worker thread against a clone of the household; the result returns through `slint::invoke_from_event_loop`. Edits made while a sync runs are merged, never overwritten. Triggers: app start, the refresh button, and a 60 s timer while the previous attempt failed (covers rejoining home Wi-Fi). Timeout 3 s. Errors show as a status line ("Cannot reach home hub", "Clock is far off", "Wrong key").

- [ ] **Step 1:** Failing tests (headless UI against an in-process hub from Task 9): `sync_at_start_pulls_the_partners_events`; `unreachable_hub_shows_error_and_keeps_local_data` (Review Focus 5); `edit_made_during_sync_survives`; `skewed_hub_reply_is_rejected_and_nothing_is_merged` (Review Focus 1); `last_synced_time_updates_only_on_success`.
- [ ] **Step 2:** Run `cargo test -p nest-ui`; expect FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `./dev check`; run two desktop instances with different `*_DATA_DIR` against the real Pi and confirm they converge; commit `feat(ui): background sync with the home hub`.

### Task 14: Mobile permissions and end-to-end on both phones

**Files:** modify `android/app/src/main/AndroidManifest.xml`, `ios/Sources/Info.plist`, `docs/ios-install.md`.

- [ ] **Step 1:** Add `INTERNET` and `ACCESS_NETWORK_STATE` to the Android manifest; allow cleartext traffic to the home network only if the platform blocks plain TCP (document why). Add `NSLocalNetworkUsageDescription` to the iOS plist ("Syncs your shared calendar with the hub at home").
- [ ] **Step 2:** Build and install on both phones (Task 2 procedure). On each, enter the hub address and key, add an event on the Android phone and a task on the iPhone, sync both.
- [ ] **Step 3:** Verification: each phone shows the other's item within one sync; with the Pi unplugged, both apps still open and edit, and show an error; after plugging it back in, sync succeeds and nothing is lost. Record the results in `docs/ios-install.md`. Commit `feat: mobile network permissions`.

---

## Self-review

- **Spec coverage:** calendar and tasks (Tasks 5, 11, 12), merge and tombstones (5), recurrence (6), storage (7), sync, pairing key and skew rule (8, 9, 13), Pi delivery (9), iOS refresh proof and fallback (2), mirroring and reminders (deferred, stated at the top). Month/week/day: the week view is the "week strip" in Task 11 and the day view the day list.
- **Spec change made while planning:** sync is full-state, because stamp-cursor delta sync loses late edits. The design doc is updated.
- **Types:** `Stamp`, `Clock`, `Household`, `Settings`, `request`/`serve_one` signatures are used identically in every consuming task.
