# Nest PWA spike

A temporary browser client that proves the local-first flow against `nest-hub` on one
same-origin HTTP server. It is a spike, not production software: there is no public
hosting, account system, push notification support, background sync, or native
replacement.

The existing TCP/Noise sync protocol on port 7878 is unchanged. The hub's optional web
mode serves the static files in this directory at `/` and a small JSON API at `/api/*`.
The browser stores its household in IndexedDB, saves edits before any sync attempt, and
posts its full household to `POST /api/sync` with the existing 32-byte pairing key as a
bearer token. The hub merges it with the existing `Household::merge` code and replies
with the merged household.

## Run locally

From the repository root:

```sh
KEY=$(cargo run -q -p nest-hub -- --new-key)
printf '%s\n' "$KEY" > /tmp/nest-spike.key

cargo run -p nest-hub -- \
  --listen 127.0.0.1:7878 \
  --data-dir /tmp/nest-spike \
  --key-file /tmp/nest-spike.key \
  --web-listen 127.0.0.1:8787 \
  --web-root web-spike
```

Open <http://127.0.0.1:8787/> in a browser (or install/open it from that origin),
paste `$KEY` into the pairing-key field, and choose **Save key**. The key is stored only
in this browser profile's IndexedDB and sent in the `Authorization` header; the static
files do not contain it.

Quick checks from another terminal:

```sh
curl http://127.0.0.1:8787/api/health
# {"status":"ok"}
```

`127.0.0.1` is a secure context, so the service worker and PWA manifest work over local
HTTP. A phone opening a plain-HTTP LAN address is not a secure context: use a temporary
HTTPS tunnel or local HTTPS reverse proxy that presents the PWA and `/api/*` under one
origin. Do not expose the HTTP API directly to the internet or put the pairing key in a
URL.

## Local acceptance checklist

1. Load `/` online with an empty browser profile. Confirm the page shows **Online**, the
   browser controls the page with `nest-pwa-spike-v1` cached, and the manifest is served
   from the same origin.
2. Save the pairing key.
3. Stop `nest-hub` (or switch the browser to offline mode) and reload. The page must
   still load from the service worker cache rather than showing the browser error page.
4. Add/edit an event and a task while offline. Confirm both are rendered and that
   `Sync now` reports a failure without clearing either record.
5. Reload again while offline. Confirm both edits survive from IndexedDB.
6. Start `nest-hub` again and choose **Sync now**. Confirm the status reports a successful
   sync, the merged household still contains the edits, and a second empty sync from
   another client returns the same event and task.
7. Test a wrong 64-hex key. The hub must reject the request and the browser must keep the
   local records and pending edits intact.
8. Test a concurrent different-field merge. Edit an event's title on this browser while
   another client updates the same event's location with a newer stamp; after syncing,
   both changes must be present because the merge is per field.
9. Confirm malformed JSON, missing/incorrect auth, oversized bodies, unknown routes, and
   client stamps more than 24 hours ahead are rejected by the hub without changing
   `household.json`. These are covered by the `nest-hub` web tests.

## Results so far

Local validation on 2026-12-23, Linux, desktop Firefox 162.0.2 in headless mode:

- `GET /api/health`, static files, traversal rejection, auth rejection, malformed JSON,
  oversized bodies, clock-skew rejection, merge/save round trips, and serving HTTP plus
  the native Noise listener from one store all pass in `cargo test -p nest-hub`.
- The browser flow passed with a real service worker and IndexedDB: first load online,
  hub stopped, offline reload of the cached shell, event and task edits saved offline,
  reload preserving both, failed sync leaving local and hub state unchanged, restarting
  the hub and syncing successfully, and a concurrent title/location merge preserving both
  fields.
- Record IDs above JavaScript's safe integer range survived JSON parsing/stringifying and
  could be edited again without creating duplicate records.
- The browser rejected a wrong key without changing local IndexedDB state or hub state.
- `./dev check` passed.

Not yet validated: Raspberry Pi hardware, phone installation on Android/iOS, an HTTPS
tunnel/reverse proxy, install prompts on mobile browsers, push notifications, background
sync, or a production web frontend. Do not describe the spike as production-ready.

## Pi transition (later, configuration/installation only)

The systemd unit in `packaging/pi/nest-hub.service` is still TCP-only. When the browser
flow is ready to try on a Pi, copy `web-spike/` to a read-only location such as
`/usr/local/share/nest-web`, add `--web-listen <addr> --web-root /usr/local/share/nest-web`
to the unit's `ExecStart`, and put an HTTPS-terminating reverse proxy or tunnel in front of
that listener. The existing TCP listener and pairing key stay as they are. That Pi
deployment has not been tested as part of this local spike.

## Browser storage and wire format notes

- IndexedDB database `nest-pwa-spike`, object store `state`, key `client` stores
  `{ household, pairingKey, device, lastSync }`.
- Household JSON uses the existing Rust serde shape. Record-ID map keys are kept as
  strings, and new device-scoped IDs are allocated with `BigInt`.
- `Stamp.device` is stored as a decimal string in browser state and converted to a JSON
  number only when sending to Rust, preserving all 64 bits of device IDs.
- `sw.js` caches only the application shell. `/api/*` responses are never cached; the
  household is always read from IndexedDB and replaced only after a successful sync.
- The HTTP adapter is intentionally temporary and single-threaded. It accepts full
  household snapshots up to 4 MiB, does not add CORS headers, and should be replaced or
  hardened before any non-local deployment.
