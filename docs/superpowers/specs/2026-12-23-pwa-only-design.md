# Nest PWA-only Design

## Intent

Nest is becoming a browser-first household application hosted by `nest-hub` on
this machine and, later, on a Raspberry Pi. The PWA is the only supported
client. The hub serves the application shell and the authenticated JSON sync
API from one origin, so a browser can work offline and synchronize the full
household state when connected.

The existing spike proved the local browser flow. This change turns that
direction into the repository's product architecture instead of retaining
native clients and transports as parallel implementations.

## Goals

- Make the PWA the only Nest client and document it as the supported product.
- Keep `nest-core` as the single source of truth for household data and merge
  semantics.
- Run one HTTP server in `nest-hub` for static assets and `/api/*`.
- Preserve safe full-household sync, IndexedDB-first edits, same-origin
  requests, and the pairing-key boundary.
- Harden the HTTP path for a loopback-bound Pi deployment: bounded request
  bodies, safe static file resolution, security headers, strict authentication,
  rate limiting, safe errors, and clean operational documentation.
- Provide a reproducible Pi/systemd installation with read-only web assets and
  an HTTPS reverse-proxy boundary documented separately from the hub.
- Remove obsolete native clients, native sync transport, platform packaging,
  and their active documentation.

## Non-goals

- Android or iOS native applications, app-store packaging, or native platform
  validation.
- Slint desktop support or desktop installers.
- Reintroducing TCP/Noise sync or maintaining compatibility with native clients.
- Push notifications, background sync, app-store PWA packaging, or a public
  internet deployment.
- Per-device credentials, revocation, or a multi-user authorization system.
  The deployment threat model remains one trusted household pairing key behind
  HTTPS.
- Replacing the plain HTML/CSS/JavaScript client with Slint WASM or a frontend
  framework.

## Product architecture

```text
Browser PWA
  ├─ application shell from the hub's HTTP listener
  ├─ household + pairing key + device state in IndexedDB
  └─ relative /api/health and /api/sync requests
             │
             ▼
nest-hub HTTP listener (loopback on Pi)
  ├─ public static PWA assets
  ├─ unauthenticated health check
  └─ authenticated full-household merge/save API
             │
             ▼
nest-core Household + Store
```

The hub has no TCP/Noise listener. There is no HTTP worker pool and no
cross-thread store sharing: the HTTP adapter remains a deliberately small,
single-process server. Request limits and bounded reads prevent malformed or
oversized requests from consuming unbounded memory. HTTPS is terminated by a
local reverse proxy such as Caddy; the proxy and hub share the PWA origin from
the browser's perspective.

## Repository shape

Retain:

- `crates/nest-core` for pure household logic and persistence.
- `crates/nest-hub` for the HTTP server, CLI, pairing key, API, and Pi runtime.
- `web/` as the supported PWA asset directory.
- Pi packaging and documentation needed to install, upgrade, back up, and
  proxy the hub.

Remove:

- `crates/nest-sync` and all TCP/Noise protocol code.
- `crates/nest-ui`, Slint source, desktop binaries, and desktop packaging.
- `android/`, `ios/`, mobile build scripts, mobile-only assets, and mobile
  installation instructions.
- Stale native-client plans and spike wording that presents native clients or
  the old transport as supported.

The old untracked PWA spike plan is not overwritten. Historical design records
may remain when they are clearly historical; active README, agent guidance,
hub, packaging, release, and PWA documentation must describe the PWA-only
architecture.

This is a deliberate breaking migration away from native and desktop clients;
native installation compatibility and native local-state import are not
requirements. Existing browser spike state should remain usable: the
production PWA will retain the IndexedDB database identity where practical and
introduce explicit schema migrations rather than silently discarding household
data or the pairing key. A coordinated service-worker/cache cutover is
acceptable; already-cached spike clients do not require a separate API
compatibility promise.

## CLI and deployment

The hub exposes one HTTP serving mode with:

```text
nest-hub --listen <address> --data-dir <dir> --key-file <file> --web-root <dir>
nest-hub --new-key
```

`--listen` binds the HTTP listener. The default Pi service binds it to
`127.0.0.1`; an HTTPS reverse proxy exposes the browser-facing address. The
web root is canonicalized and is never allowed to escape through traversal or
symlinks. The service account can read the key and web assets but writes only
the state directory.

The Pi service installs the PWA under a read-only path such as
`/usr/local/share/nest-web`, passes that path to the hub, and retains systemd
hardening. Documentation covers key permissions, reverse proxy setup, backup
and restore, upgrades, rollback, and the fact that browser IndexedDB data is
local to each browser profile.

## HTTP and browser behavior

- `GET /api/health` is public and returns only readiness status.
- `POST /api/sync` accepts a complete serialized `Household` and requires one
  strict `Authorization: Bearer <64 hex characters>` header.
- Authentication failures use constant-time key comparison and are throttled
  without logging secrets or request bodies.
- API responses are `no-store`; static assets use a deliberate cache/update
  policy and security headers. No CORS headers are added.
- Body size, request method, path, and static file resolution are validated
  before state mutation.
- Failed authentication, parsing, clock checks, storage, and network writes
  leave the hub and browser state unchanged.
- The service worker caches only the application shell and never caches API
  responses. IndexedDB has an explicit schema version and local-data/error
  handling.
- The PWA has complete manifest metadata and install icons, and its update
  behavior is documented and testable without a Node build dependency.

## Verification

- Rust workspace tests cover API auth, malformed/oversized requests, security
  headers, rate limiting, static traversal, merge persistence, and shutdown.
- PWA checks cover shell loading, service-worker cache/update behavior,
  IndexedDB persistence/migration, failed sync, reconnect, and large record
  identifiers. A repeatable browser gate is documented or committed using the
  available headless browser tooling.
- `./dev check` remains the required repository gate; `cargo-deny` is run when
  installed.
- ARM/aarch64 compilation is checked where toolchains are available. Physical
  Pi and HTTPS/device validation remain deployment gates and are recorded as
  such rather than claimed locally. The supported hardware/software baseline
  is Raspberry Pi OS 64-bit (Bookworm/Debian 12) on `aarch64`, with Chromium
  and Firefox as the supported LAN browser clients.

## Approaches considered

1. **Keep native clients and add a production PWA.** Rejected: it retains
   duplicate UI/transport paths, native packaging burden, and conflicts with
   the PWA-only product decision.
2. **Use independent HTTP and Noise worker pools with a thread-safe Store.**
   Rejected: Noise is no longer a product requirement, and the extra
   concurrency architecture expands the risk for a small Pi deployment.
3. **Single-process HTTP-only hub with a plain PWA.** Chosen: it matches the
   product direction, keeps the core merge path, minimizes Pi resource use,
   and is straightforward to secure behind a local HTTPS proxy.

## Open builder calls

- Preserve the existing `tiny_http` adapter initially unless its limits block
  the required timeout and security behavior; replacing it is not necessary
  for the PWA-only cut.
- Use a static `web/` directory and shell cache versioning rather than adding
  a JavaScript package manager or build service.
- Keep the shared pairing key for this release and make its threat model and
  recovery procedure explicit.
