# Nest PWA

The supported Nest client is a local-first browser PWA served by `nest-hub`.
The hub serves these public files and the authenticated JSON API from one
same-origin HTTP listener. Household state and the pairing key remain in the
browser's IndexedDB; the hub is authoritative only after a successful merge.

## Run locally

From the repository root:

```sh
KEY=$(cargo run -q -p nest-hub -- --new-key)
printf '%s\n' "$KEY" > /tmp/nest-pwa.key

cargo run -p nest-hub -- \
  --listen 127.0.0.1:8787 \
  --data-dir /tmp/nest-pwa \
  --key-file /tmp/nest-pwa.key \
  --web-root web
```

Open <http://127.0.0.1:8787/> and enter the key in the pairing-key field.
The key is stored only in this browser profile's IndexedDB and sent in the
`Authorization` header. It is never in the URL or static files.

`127.0.0.1` is a secure context, so service workers work over local HTTP. A
LAN browser needs HTTPS: put a local reverse proxy such as Caddy in front of
the loopback hub and keep the PWA and `/api/*` on the same origin. Never expose
the hub's HTTP port directly to the public internet.

## Browser acceptance checklist

Run `scripts/check-pwa.sh` for the static contract and
`scripts/browser-smoke.sh` for a real Firefox/Chromium shell load when the
browser is installed. The smoke check is intentionally small; the following
manual sequence covers offline and merge behavior:

1. Load `/` online and confirm the page is controlled by the `nest-pwa-v2`
   service worker.
2. Save the pairing key and create a task or event. Reload and confirm it is
   still present.
3. Stop the hub or use browser offline mode. Reload from the shell cache and
   create/edit records. Confirm the local-save status remains visible.
4. Attempt sync while offline or with a wrong key. Confirm the rendered state
   and IndexedDB state remain unchanged.
5. Restart the hub, sync successfully, and confirm the merged state is
   returned and persisted.
6. Exercise a concurrent different-field edit and an existing record ID above
   `2^53`. Both fields must survive and the ID must remain unique.
7. Upgrade from an existing `nest-pwa-spike-v1` shell. Confirm stale shell
   caches are deleted while IndexedDB household/key state remains.

## Storage and compatibility

The IndexedDB database remains named `nest-pwa-spike` so existing spike users
can migrate in place. The object store is `state`, key `client`, and the
current state shape is:

```text
{ household, pairingKey, device, lastSync, schemaVersion }
```

`schemaVersion` is currently `2`. Device IDs and `Stamp.device` values remain
decimal strings in browser state; `BigInt` preserves record IDs and wire
conversion restores the Rust JSON number form.

The service worker caches only the shell. `/api/*` responses are never cached,
and the browser writes local edits before every sync attempt. Push
notifications, background sync, and app-store packaging are out of scope.
