# Household sync app: design

Status: draft, awaiting approval. Date: 2026-12-20.

## Intent and why

Two people share a home. One has an Android phone, the other an iPhone. Their own calendars are
private and live in Google/iCloud. They need the events and tasks they share to be on both phones,
and today the only options are syncing through a third-party service or paying for one.

They want their own solution: a small mobile app, with no cloud service and no hosted web server,
that keeps a shared calendar and a shared to-do list in step between the two phones. The phones
sync when they are on the home network, through a Raspberry Pi that is always on at home.

The "why" that decides trade-offs: **privacy and independence** (no third party sees the data, no
subscription), with **maintainability, readability and lightness** as the engineering priorities.
This is a personal tool for two people, never published.

## Goals

- Shared calendar (events) and shared to-do list, usable offline on each phone.
- Sync between the two phones automatically when both are able to reach the Pi on the home network.
- Android and iOS from one Rust + Slint codebase, built from the `nest` template.
- Small, readable code: someone returning after a year can understand the merge logic in one sitting.
- Light app: small binary, software rendering, few dependencies.
- Later stage: mirror joint events into each phone's own calendar (Google/Apple Calendar).

## Non-goals

- Publishing to any app store; supporting more than two people (nothing should block it, but it is not designed for).
- Syncing while away from home (a VPN could add this later; out of scope).
- Reading or syncing the users' private calendars. Only events created in this app, or marked joint, ever leave a phone.
- Full iCalendar compatibility (recurrence rules, invitations, attendees).
- Desktop and web as products. The starter produces them; they are not targets here.

## Anti-goals (a failure even if it technically works)

- Any dependence on a paid or hosted service.
- A sync design nobody can reason about: merge behaviour must be explainable in a few sentences and covered by unit tests.
- Data loss on conflict: an edit must never silently vanish without the rule that dropped it being obvious.
- Heavy dependencies (async runtimes, embedded databases, CRDT frameworks) added for convenience.

## Constraints

- Stack: Rust + Slint, bootstrapped from `nest` (`./dev init`). GPL-3.0-or-later; dependencies must be GPL-compatible (enforced by `./dev check`).
- `core` stays pure logic with `forbid(unsafe_code)`; `ui` never imported by `core`.
- iOS has no paid developer account. Installs use a free Apple ID, which expires after 7 days. Re-signing is automated with SideStore or AltStore (unofficial tools), with manual Xcode signing as the fallback. **Proving this refresh loop works is an early milestone, before heavy investment in iOS features.** It gates iOS work only: Android-first development continues in parallel. If the refresh tools stop working, the fallback is manual re-signing from the developer's Mac with Xcode once a week. The developer works on a Mac, so Xcode is available.
- iOS suspends apps in the background and cannot accept incoming connections, so sync is client-initiated, while the app is running, against the Pi.
- Android installs by APK directly; no signing constraint.
- Mobile CI is not provided by the starter; mobile builds run locally with `./dev android` and `./dev ios`.

## Approaches considered

**Data and merge**
- A. Hand-written last-write-wins per field, with a hybrid logical clock and delete markers (~300 lines in `core`). Readable, tiny, testable. *Chosen.*
- B. CRDT library (Automerge, Loro). Robust, but opaque when it misbehaves, heavy on phones. Rejected as overkill for two users.
- C. Append-only change log replayed into state. Auditable, but needs compaction. Kept as the fallback if A proves too lossy.

**Where joint events appear**
1. Inside the user's existing calendar app only. 2. Only inside this app. 3. Both.
Chosen: **start with 2** (own calendar and to-do views), **add mirroring (3) later**. Reason: Slint has no wrapper for Android's Calendar provider or iOS EventKit, so mirroring needs native bridge code, which is the riskiest part and should not block the core.

**Framework**: Flutter/React Native were rejected by the user in favour of Rust + Slint.

**Sync topology**: direct phone-to-phone was rejected because iOS cannot accept connections or run in the background. A Pi as an always-on replica was chosen.

**iOS signing**: free-account sideloading with auto-refresh chosen over weekly manual Xcode signing, a PWA (no calendar access, and needs an HTTPS server), and EU alternative marketplaces (still need a developer account, as far as known).

## Design

### Architecture

Workspace crates:
- `core`: data model (events, tasks), merge rules, sync protocol messages, recurrence expansion. No I/O beyond the existing `Persist` trait. Fully unit-tested.
- `ui`: Slint screens, platform entry points (starter layout). Calls into `core`; owns the sync client's scheduling.
- `hub`: the program that runs on the Pi. It is **just another replica** that uses the same `core` merge code and has no special logic. Cross-compiled for Linux ARM.
- Transport code lives where both `ui` and `hub` can use it (a small `sync` crate or a module in `core` without I/O; builder's call).

### Data model and merge

- Each record (event, task) has a stable id and a set of fields. Each field stores its value plus a hybrid-logical-clock stamp and the id of the device that wrote it. On merge, the higher stamp wins per field; ties break on device id.
- Deleting writes a delete marker (tombstone) with a stamp; a later edit than the delete wins.
- Both phones and the Pi hold the full data set. Merge is commutative, associative and idempotent: syncing in any order, any number of times, converges.
- Storage: the starter's atomic JSON file (`Persist`). All data is held in memory. No SQLite.

### Calendar content

- Events: title, start, end or all-day, notes, location, optional recurrence. Times are stored in UTC with the IANA zone name.
- Recurrence: daily, weekly, monthly, yearly only, with optional end date, implemented in `core`. No full iCalendar RRULE.
- Tasks: title, notes, done flag, optional due date, optional assignee (one of the two people).

### Sync

- Blocking sockets (`std::net`), no async runtime.
- The Pi is reachable at a fixed hostname or address configured on each phone.
- One round trip per sync, **full state both ways**: the client sends its whole household data, the Pi merges it into its own and replies with the merged whole, and the client merges that reply. Both sides use the same merge function. Data is small at two users (well under a few MB). *(Author's call, corrected during planning: "send only what is newer than the last stamp seen" loses changes when a phone syncs late, because its older stamps fall below the other side's cursor. Delta sync can return later with a hub-side revision counter if size ever matters.)*
- A sync is rejected, and nothing is applied, if any incoming stamp is more than 24 hours ahead of the receiver's clock, so a phone with a wrong clock cannot make its edits win forever.
- Everything created in the app is shared in v1. There is no private/joint flag until mirroring exists. Private events stay in each person's own calendar app. *(Author's call.)*
- Deletes are kept as markers permanently; no compaction. *(Author's call.)*
- The Pi address is a hostname or IP typed into settings. "On the home network" simply means a connection to the Pi succeeds within a short timeout; there is no Wi-Fi detection. iOS asks for local-network permission on first use. A router reservation for the Pi is recommended. *(Author's call.)*
- One pairing key for the whole household, shared by both phones and the Pi. Rotating it is the revocation mechanism. The Pi stores its data in the same JSON file format; backing up means copying that file. *(Author's call.)*
- Adding one small, well-known crypto crate (for example `snow` or RustCrypto parts) is not a violation of the "no heavy dependencies" rule. *(Author's call.)*
- Triggered when the app opens, when connectivity to the home network is regained while the app is running, and by manual pull-to-refresh.
- Security: a pairing key shared once between each phone and the Pi (entered or scanned at setup). All messages are encrypted and authenticated with it, so others on the Wi-Fi cannot read or inject events. The exact scheme (for example a Noise pattern with a pre-shared key) is the builder's call, within the rule "small and well-known".

### UI

- Slint with the software renderer (already configured for mobile in the starter).
- Screens: month/week/day calendar, event editor, task list, settings (device name, Pi address, pairing key, last sync status).
- Always visible: when the last successful sync happened, so a stale phone is noticeable.

### Delivery

- Android: APK installed directly.
- iOS: free-account install, refreshed automatically by SideStore or AltStore; the refresh helper may run on the Pi or a Mac.
- Pi: a Raspberry Pi 4 running 64-bit Linux (target `aarch64-unknown-linux-gnu`, or musl for a fully static binary; builder's call). `hub` is run as a systemd service.
- iOS refresh helper: the Pi is capable hardware for it (it is always on and 64-bit), so the plan is to run the AltStore/SideStore helper there; the Mac remains the fallback. Whether a Linux-side helper works reliably is part of the early iOS milestone.

## Staged outline (builder to refine)

1. Bootstrap from `nest`; prove the iOS free-account install and automatic refresh.
2. `core`: model, merge, recurrence, with tests.
3. Calendar and to-do UI against local data.
4. `hub` and sync protocol; both phones sync through the Pi.
5. Polish: notifications/reminders if feasible, settings, error states.
6. Later: mirror joint events into Google/Apple Calendar through native bridges.

## Left to the builder

- Exact crate boundaries for the transport code, and the choice of crates (time handling, encryption).
- Wire format and the cryptographic construction, within the constraints above.
- Pairing UX (typing a key versus scanning a QR code).
- Whether and how reminders/notifications work given background limits on iOS.
- App name and branding (set in `./dev init`).

## Calls made by the author, for the user to check

- Month/week/day views, task assignee and due dates are proposed scope, not discussed.
- Recurrence limited to four simple frequencies.
- Pi address configured by hand on each phone rather than discovered.
- Reminders listed as "if feasible" because of iOS background limits.
