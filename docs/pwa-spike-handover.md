# Historical: PWA spike handover

> Superseded by `docs/superpowers/specs/2026-12-23-pwa-only-design.md` and
> `docs/superpowers/plans/2026-12-23-pwa-only.md`. This document records the
> pre-PWA-only spike and is not an active deployment guide.

**Status:** local spike complete and validated; **not deployment-ready**.
**Branch:** `feat/local-pwa-serving` (not merged or pushed).
**Date:** 2026-12-23.

This document is the handover from the local-first PWA spike to the work needed for a
deployment-ready implementation. The spike proved the same-origin hub + browser flow.
The next owner must decide which parts stay as technology choices and which parts are
replaced or hardened before real devices or the Raspberry Pi are exposed.

## 1. Current state

### What the spike does

`nest-hub` can now optionally serve both the static PWA shell and the JSON sync API from
one same-origin HTTP listener while continuing to serve the existing TCP/Noise sync
protocol on its existing listener:

```sh
nest-hub --listen 127.0.0.1:7878 \
  --data-dir /tmp/nest-spike \
  --key-file /tmp/nest-spike.key \
  --web-listen 127.0.0.1:8787 \
  --web-root web-spike
```

- `GET /api/health` returns `200 {"status":"ok"}` without auth and without exposing the key.
- `POST /api/sync` requires `Authorization: Bearer <64 hex characters>`, accepts a full
  serialized `Household`, checks clock skew with the existing 24-hour rule, calls the same
  `handle_household` merge/save path as native sync, and returns the merged household.
- Static files are served from `--web-root` with traversal and symlink escape rejection,
  MIME types, `Cache-Control: no-cache`, and `X-Content-Type-Options: nosniff`.
- The browser client keeps `{ household, pairingKey, device, lastSync }` in IndexedDB,
  saves edits before sync attempts, uses relative `/api/*` URLs, and contains no key in
  the static files.
- The service worker caches only the application shell. `/api/*` responses are never
  cached; household data lives in IndexedDB.
- Record IDs are kept as string map keys and allocated with `BigInt`; `Stamp.device` is
  stored as a decimal string in browser state and converted to a number only on the wire,
  preserving full `u64`/`u128` precision through JavaScript JSON.

### Files and commits

Commits on `feat/local-pwa-serving`:

| Commit | Purpose |
| --- | --- |
| `17bf75c` | `feat(hub): configure same-origin web serving` — optional CLI flags and validation |
| `17e55a2` | `feat(hub): serve PWA and browser sync API` — web adapter, combined serving loop, tests |
| `474908b` | `fix(hub): polish temporary web adapter` — clippy cleanup and manifest MIME type |
| `3a1f79b` | `feat(web): add offline PWA spike client` — static shell, model helpers, service worker |
| `90270df` | `docs: document PWA spike acceptance and Pi transition` — spike README and hub docs |

Relevant paths:

- `crates/nest-hub/src/lib.rs` — `WebConfig`, `--web-listen`/`--web-root` parsing, shared
  `handle_household` path.
- `crates/nest-hub/src/main.rs` — opens `WebAssets`, binds the HTTP server, runs
  `serve_web_and_sync`.
- `crates/nest-hub/src/web.rs` — temporary `tiny_http` adapter, static serving, API
  handlers, and web unit/integration tests.
- `crates/nest-hub/Cargo.toml` / `Cargo.lock` — `tiny_http = "0.12"`,
  `serde_json = "1"`.
- `crates/nest-sync/src/lib.rs` — extracted public `serve_connected` so the combined loop
  can hand an accepted TCP stream to the unchanged Noise server code.
- `web-spike/` — `index.html`, `app.js`, `model.js`, `styles.css`, `sw.js`,
  `manifest.webmanifest`, `icon.svg`, `README.md`.
- `docs/hub.md` — optional web mode and local-spike/HTTPS caveats.

There is an existing untracked file `docs/superpowers/plans/2026-12-22-pwa-spike.md` from
before this implementation. It was intentionally left untouched. Do not overwrite or
delete it without the owner's decision.

## 2. Architecture and invariants

### Request flow

1. Browser edits mutate the serialized household in memory.
2. The edited state is written to IndexedDB before any network attempt.
3. `POST /api/sync` sends the **full household** as JSON with the pairing key in the
   `Authorization` header.
4. Hub authenticates, checks body size, parses JSON, checks clock skew, loads the stored
   household, calls `Household::merge`, saves, and returns the merged household.
5. Browser saves the merged household to IndexedDB and re-renders only after success.
   Any network, HTTP, auth, parse, or storage failure leaves the previous state intact.

### Invariants to preserve

- `crates/nest-core` stays pure logic: no UI or browser APIs.
- There is one merge implementation: `Household::merge`. Do not add a second CRDT or
  browser-side merge implementation.
- The existing TCP/Noise sync protocol and pairing key stay compatible.
- Rejected or failed HTTP requests must never modify hub state.
- The PWA and `/api/*` stay on one origin by default. There are intentionally **no CORS
  headers**; adding permissive CORS would make the pairing key and household API easier
  to reach from a different origin.
- Browser edits are persisted before syncing; never make the network the first write.
- Never put the pairing key in URLs, static assets, logs, or referrer-bearing links.
- Static web root must contain only public assets. Do not serve repository docs,
  `HANDOVER.md`, key files, or data files from `--web-root`.
- New Rust/Slint source files carry the GPL-3.0-or-later SPDX header; dependencies must
  remain GPL-compatible.
- Run `./dev check` before every commit. Commits are Conventional Commits because the
  release workflow derives versions from them.

## 3. What has been validated

### Automated hub tests

`cargo test -p nest-hub web` passes 9 tests covering:

- health route and static assets without CORS headers;
- path traversal rejection including percent-encoded attempts;
- missing/malformed/wrong-key auth, malformed JSON, wrong shapes, wrong methods, unknown
  routes, and store unchanged on rejection;
- oversized sync body rejection and store unchanged;
- successful merge/save/round-trip and second request seeing persisted state;
- clock-skew rejection with store unchanged;
- combined HTTP + native Noise serving from one store.

`./dev check` passed locally (formatting, clippy, workspace tests, branding, SPDX check).
`cargo-deny` was not installed on the development machine, so the licence check was
skipped locally; CI or a machine with `cargo-deny` must run it.

### Browser validation performed

A temporary headless Firefox 162.0.2 (Linux) Marionette script exercised:

- first load online, service worker installed/active/controlling, shell cache populated;
- hub stopped, offline navigation/reload served from the service worker cache;
- event and task creation offline, persisted in IndexedDB, surviving another reload;
- failed sync leaving DOM, IndexedDB, and hub state unchanged;
- hub restart, sync success, merged event/task visible and persisted on the hub;
- editing an existing record with a scoped record ID above `2^53` without duplicates;
- concurrent different-field edit (browser title edit + second-client location edit)
  merging both fields correctly;
- wrong 64-hex key rejected with both local and hub state unchanged.

The browser script was an ephemeral `/tmp` test harness and is **not committed** to the
repository. A repeatable browser test is still a gap.

### Not validated

- Raspberry Pi hardware or `aarch64` builds/services.
- Android/iOS installation, standalone launch, or mobile browser service-worker control.
- HTTPS tunnel/reverse proxy setup.
- Real browser network-offline mode (the local test stopped the hub; the manual checklist
  in `web-spike/README.md` covers the browser offline toggle).
- Large households, concurrent/multiple clients under load, slow clients, or hostile
  request patterns.
- Push notifications, background sync, or app-store/PWA packaging.

## 4. Deployment blockers and work items

Prioritize these roughly in order. Each item includes a concrete direction and exit
criteria.

### 4.1 Server concurrency and DoS resistance (highest risk)

**Current limitation:** `serve_web_and_sync` runs one thread that polls both listeners.
`handle_request` reads the request body synchronously and `serve_connected` can hold the
thread for up to the 5-second Noise timeout. A slow HTTP client, a large body, a
concurrent native sync, or a stuck connection can delay all other clients. There are no
HTTP read/write deadlines or connection/header limits beyond `tiny_http` defaults.

Also, `Store` uses `Rc<dyn Persist>` and is not `Send`, which is why the combined loop is
single-threaded. `serve_web` exists as an unused public helper; `main` uses
`serve_web_and_sync`. Reconcile this during the hardening work.

**Recommended direction:**

- Decide between:
  1. a small worker pool/thread-per-connection for HTTP where the store is accessed via
     a single owner actor/channel, or
  2. refactor `Store`/`Persist` to be `Send + Sync` (e.g. `Arc<Mutex<...>>` or a
     backend abstraction) so HTTP and Noise handlers run on independent threads.
- Add explicit HTTP header/body read timeouts, maximum header size, connection limits,
  and graceful shutdown.
- Ensure a slow or malformed client cannot block native sync or another web request.
- Keep the request body cap (currently 4 MiB) and enforce it before buffering too much.

**Exit criteria:** tests or a load harness showing concurrent HTTP sync + native sync,
slow client timeout, oversized body, and graceful shutdown; no store corruption under
simultaneous requests.

### 4.2 HTTP server and security hardening

**Current limitation:** the adapter uses `tiny_http` 0.12 synchronously, returns only a
few security headers, has no TLS, no rate limiting, no structured error/audit logging,
and compares the decoded bearer key with ordinary array equality.

**Recommended direction:**

- Prefer terminating TLS in front of a loopback-bound hub (Caddy, nginx, or equivalent)
  rather than adding TLS to `nest-hub`; the app shell and `/api/*` must share the same
  HTTPS origin.
- Add security headers appropriate to the static shell (`Content-Security-Policy`,
  `Referrer-Policy`, `X-Frame-Options`/frame-ancestors, and `Permissions-Policy` as
  needed). Keep `X-Content-Type-Options: nosniff` and `Cache-Control: no-store` on API.
- Add authentication failure throttling/rate limiting for `/api/sync` and consider a
  constant-time key comparison.
- Decode/validate `Authorization` strictly; support only one well-formed bearer header;
  never log tokens or request bodies.
- Decide whether to replace `tiny_http` with a maintained HTTP stack or harden the
  current minimal adapter. If replacing, preserve the same-origin/no-CORS default and
  GPL-compatible dependency policy.
- Add `HEAD` support or explicitly document GET-only static behavior.
- Add structured operational logging and a clear readiness/health check without leaking
  secrets or filesystem paths to clients.

**Exit criteria:** security review checklist, headers verified by tests, rate-limit and
malformed-request tests, no secret leakage in logs, and an explicit binding/TLS
document.

### 4.3 Mobile HTTPS, installation, and real-device validation

**Current limitation:** service workers require a secure context. `127.0.0.1` works over
local HTTP, but a phone opening a plain-HTTP LAN address will not be installable. The
manifest currently uses only an SVG icon, and mobile install/launch was not tested.

**Recommended direction:**

- Define a supported HTTPS deployment: local CA/self-signed cert with trust steps, a
  local reverse proxy, or a tunnel that explicitly preserves one origin for the PWA and
  `/api/*`. Do not expose the HTTP API directly to the public internet.
- Add PNG icons (at least 192x192 and 512x512, plus maskable and Apple touch icon if
  needed), confirm manifest identity/id, `start_url`, scope, and theme metadata.
- Test Android Chrome and iOS Safari: install/add to home screen, standalone launch,
  service worker control, offline reload, IndexedDB persistence, reconnect, and
  wrong-key/sync failure behavior.
- Document how users enter or receive the pairing key securely; never use a query
  parameter for it.
- Record platform limitations (push/background sync are explicitly out of scope).

**Exit criteria:** repeatable HTTPS local-network setup plus a pass/fail device matrix
with browser versions and observed limitations.

### 4.4 Pairing key lifecycle and threat model

**Current limitation:** one shared 32-byte key stored in `/etc/nest-hub.key` and in each
browser's IndexedDB grants full household read/write access. There is no device
revocation, rotation flow, or rate limit. The honest threat model is "trusted local
network plus HTTPS, key secrecy is the boundary."

**Recommended direction:**

- Write down the threat model explicitly (LAN exposure, lost phone, stolen key, hostile
  browser origin, reverse-proxy mistakes).
- Decide whether a single shared pairing key is sufficient or whether per-device keys /
  revocation / rotation are required for deployment. If needed, design pairing UX and
  migration without breaking existing native Noise clients unnecessarily.
- Ensure key files are `0640` root:nest (or stricter), never committed, never logged, and
  never served from `web-root`.
- Consider browser storage protection expectations (OS profile encryption, clearing site
  data) and an explicit "forget key/local data" UX.

**Exit criteria:** documented threat model and key rotation/recovery procedure; tests for
wrong/malformed key and auth failure; no key exposure in logs, URLs, or static files.

### 4.5 Shared model logic and API versioning

**Current limitation:** `web-spike/model.js` reimplements clock ticking, scoped record ID
allocation, task/event normalization, and upsert behavior in JavaScript. The hub remains
authoritative for merge, but browser logic can drift from `nest-core` as fields change.
The HTTP endpoint is unversioned (`/api/sync`), and cached service-worker clients may
outlive a hub/schema change.

**Recommended direction:**

- Pick a long-term UI/model strategy:
  - keep a plain JS frontend but add golden JSON fixtures/parity tests against Rust
    `nest-core` behavior, or
  - move model logic into a shared WASM/FFI boundary (for example Slint WASM or a small
    Rust/WASM model module) so the browser does not duplicate Rust logic.
- Add API/schema version negotiation or a versioned endpoint, and define behavior when a
  cached old client talks to a newer hub or vice versa.
- Decide a migration path for IndexedDB state versions and any future household fields.
- Expand browser-side coverage (delete/tombstones, name fields, recurrence, clock edge
  cases, device-ID precision) if the plain web UI is kept.

**Exit criteria:** a single-source-of-truth decision recorded, parity tests in CI, and a
documented client/hub compatibility/migration policy.

### 4.6 Sync payload limits and scaling

**Current limitation:** every sync sends the full household; the hub accepts at most
4 MiB and holds the single store during merge/save. `Household::sync_chunks` already
exists for the native protocol but the web endpoint does not use it. Tombstones remain
in the household, and a growing history will eventually approach the body cap.

**Recommended direction:**

- Measure realistic household sizes and define supported maximums.
- Consider chunked sync using the existing core chunking, compression at the reverse
  proxy, or a compact wire representation, while preserving full-state merge semantics.
- Define clear client behavior for `413`/too-large payloads and ensure local edits remain
  safe.
- Consider tombstone retention/compaction only if it cannot break offline replicas.

**Exit criteria:** documented size limits, test coverage near/over the cap, and a
sync strategy that remains correct for two offline clients editing independently.

### 4.7 PWA production behavior

**Current limitation:** service-worker cache name is manually versioned
(`nest-pwa-spike-v1`), `skipWaiting`/`clients.claim` are enabled, navigation fallback
assumes a root-hosted app, manifest icons are SVG-only, `navigator.onLine` is only a
heuristic, and there is no explicit IndexedDB migration/quota UX. The UI is a minimal
create/edit task/event proof and lacks delete, names, recurrence editing, and richer
conflict/sync status.

**Recommended direction:**

- Add build-time asset hashing/versioning and a deliberate update strategy (cache name,
  stale asset cleanup, update prompt or controlled activation). Verify an update from v1
  to v2 while offline and online.
- Make shell precache list derive from the build output to avoid forgetting assets.
- Decide whether to keep or replace the plain HTML/JS UI with Slint WASM or a production
  web frontend; do not let two divergent UIs silently duplicate domain logic.
- Add IndexedDB schema version/migration and quota/error handling; expose a clear
  "local data is saved but sync failed" state and retry UX.
- Add missing production UX fields/actions if the web client is the chosen direction.
- Document that `/api/*` must remain uncached by the service worker.

**Exit criteria:** update flow tested, install/offline/reconnect tested on target
browsers, manifest icons validated, and IndexedDB migration/error paths covered.

### 4.8 Pi packaging, operations, and release integration

**Current limitation:** `packaging/pi/nest-hub.service` is still TCP-only. There is no
installed web asset directory, no CI browser test, no Pi/ARM validation, and no
documented web-mode rollback/proxy setup.

**Recommended direction:**

- Decide whether web mode becomes part of the packaged Pi service; if so:
  - install `web-spike` (or the production web build) to a read-only directory such as
    `/usr/local/share/nest-web`;
  - add `--web-listen 127.0.0.1:<port> --web-root /usr/local/share/nest-web` to
    `ExecStart`;
  - run an HTTPS reverse proxy/tunnel on the Pi's LAN interface and keep the hub HTTP
    port loopback-only;
  - update `docs/hub.md` and `docs/packaging.md` with full install/upgrade/backup
    instructions and verify `aarch64` builds.
- Include web build outputs in release packaging only after asset versioning is stable.
- Add CI coverage for `cargo-deny`, web adapter tests, and (ideally) a headless browser
  smoke/offline test using a maintained test dependency or a committed harness.
- Verify systemd hardening still works with read-only web assets and only the data dir
  writable.

**Exit criteria:** reproducible Pi install from a clean image, HTTPS phone access
validated, service restart/upgrade/rollback tested, and backup/restore unaffected except
for the documented static asset path.

### 4.9 Error handling, observation, and operations

**Recommended direction:**

- Add graceful shutdown on signals and close listeners cleanly if deploying as a service.
- Ensure hub store errors are logged without leaking household contents or keys; return
  safe client errors.
- Add basic metrics or at least structured request/failure logs suitable for `journalctl`.
- Document backup/restore already present in `docs/hub.md`; include key backup and
  browser-side data implications.

## 5. Suggested delivery phases

1. **Decide product direction and deployment model**
   - Plain PWA vs Slint WASM vs other frontend.
   - Pi HTTPS reverse-proxy/tunnel approach; loopback binding.
   - Single shared key vs per-device auth; scale expectations.
2. **Harden the hub**
   - Concurrency/timeouts, graceful shutdown, auth/rate-limit/security headers, API
     versioning, tests for malformed/slow/concurrent requests.
3. **Harden the client**
   - Asset build/versioning, manifest/PNG icons, IndexedDB migrations, update flow,
     model parity strategy, remaining UI fields.
4. **Deploy and validate**
   - Pi service packaging, HTTPS setup, Android/iOS matrix, offline/failure/conflict
     drills, backup/restore.
5. **Make it routine**
   - Commit browser test, CI checks, release packaging, runbooks, threat model and
     compatibility policy.

## 6. Useful commands

Local hub and PWA:

```sh
KEY=$(cargo run -q -p nest-hub -- --new-key)
printf '%s\n' "$KEY" > /tmp/nest-spike.key
cargo run -p nest-hub -- \
  --listen 127.0.0.1:7878 \
  --data-dir /tmp/nest-spike \
  --key-file /tmp/nest-spike.key \
  --web-listen 127.0.0.1:8787 \
  --web-root web-spike
# open http://127.0.0.1:8787/
```

Verification:

```sh
cargo test -p nest-hub web
./dev check
```

Expected current test status: 9 web tests pass; full `./dev check` passes locally.
Remember to run `./dev check` before every commit. The manual acceptance checklist is in
`web-spike/README.md`.

## 7. Owner decisions needed before calling it deployment-ready

- Is the target product a plain web PWA, Slint WASM, or another frontend?
- What is the supported deployment exposure: LAN-only behind a local HTTPS reverse proxy,
  or a remote tunnel/VPN? Which Android/iOS versions must work?
- Is a single shared pairing key acceptable, or are per-device keys/revocation required?
- What household size/sync latency is acceptable, and do push notifications or
  background sync belong in a later phase?
- Should web serving stay optional off by default in `nest-hub`, or become part of the
  default Pi service once validated?

## 8. Definition of deployment-ready

The spike can be considered deployment-ready only when:

- [ ] Hub concurrency/timeout/DoS behavior is tested and does not block native sync.
- [ ] HTTPS deployment is documented and tested with the PWA and API on one origin.
- [ ] Android and iOS install/offline/reconnect behavior is validated and recorded.
- [ ] Pairing key threat model, storage, rotation/recovery, and rate limiting are decided.
- [ ] Security headers, auth failure handling, and secret-safe logging are covered by tests.
- [ ] API and IndexedDB compatibility/migration strategy is documented and tested.
- [ ] Browser model behavior has parity protection against `nest-core`.
- [ ] PWA build/versioning/update flow and complete manifest icons are in place.
- [ ] Pi packaging/runbook is updated and verified on `aarch64` hardware or equivalent.
- [ ] Automated browser coverage (offline, reload, failed sync, conflict merge) runs in CI
      or a documented release gate.
- [ ] `./dev check` and `cargo-deny` licence checks pass before merge.

Until all of those are satisfied, describe this as a local PWA spike, not a production
deployment.
