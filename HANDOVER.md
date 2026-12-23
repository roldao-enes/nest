# Nest project handover

Nest is now a PWA-only household application. The supported runtime is the
single-process HTTP hub in `crates/nest-hub`, backed by pure household logic
in `crates/nest-core` and serving the static client in `web/`.

## Current architecture

- `nest-core` owns clocks, records, merge semantics, and file persistence.
- `nest-hub` serves `/`, `GET /api/health`, and authenticated
  `POST /api/sync`.
- `web/` stores browser state in IndexedDB and caches only the application
  shell in a service worker.
- The pairing key is a shared 32-byte secret stored in the browser profile
  and `/etc/nest-hub.key`.
- The Pi baseline is Raspberry Pi OS 64-bit Bookworm/Debian 12 on `aarch64`.

## Local validation

```sh
./dev check
scripts/check-pwa.sh
cargo test -p nest-hub
```

The local server command and browser checklist are in
[`docs/hub.md`](docs/hub.md) and [`web/README.md`](web/README.md).

## Remaining deployment gates

Physical Pi installation, HTTPS reverse-proxy validation, and Chromium/Firefox
LAN browser checks must be performed on the target hardware. Record results in
[`docs/browser-compatibility.md`](docs/browser-compatibility.md); do not claim
those checks passed from a development machine.
