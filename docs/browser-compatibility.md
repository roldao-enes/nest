# Browser compatibility gate

The supported deployment baseline is Chromium and Firefox on the household LAN,
opening the PWA through the HTTPS reverse-proxy origin on Raspberry Pi OS
Bookworm/aarch64. The browser must support service workers, IndexedDB, ES
modules, `structuredClone`, and `BigInt`.

## Release checklist

Record browser name/version, Pi OS version, proxy, and date for each run:

| Browser | Version | Install/standalone | Offline reload | Failed sync preserves data | Reconnect/merge | Result |
|---|---|---|---|---|---|---|
| Chromium | | | | | | Not run |
| Firefox | | | | | | Not run |

Run `scripts/check-pwa.sh` and `scripts/browser-smoke.sh`, then run the
checklist in `web/README.md`: first load and service-worker control,
offline reload, IndexedDB persistence, failed/wrong-key sync, reconnect,
conflict merge, and a record ID above `2^53`.

`scripts/check-pwa.sh` verifies the static PWA contract in every development
checkout. Physical Pi/HTTPS/browser results must be recorded here before a
release is described as deployment-ready.
