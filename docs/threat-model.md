# Nest PWA threat model

## Boundary

Nest assumes a trusted household LAN and HTTPS between browsers and the Pi.
The shared 32-byte pairing key is the sole application credential and grants
full household read/write access.

## Protected

- Pairing keys are stored only in `/etc/nest-hub.key` and browser IndexedDB.
- Keys are sent only in the `Authorization` header.
- Static assets contain no household data or key.
- API responses are `no-store`; the service worker never caches `/api/*`.
- No CORS headers allow a different origin to call the API.
- Authentication failures are strict, constant-time compared, and throttled.
- The hub binds loopback-only when deployed on the Pi.

## Out of scope and recovery

An attacker with the pairing key, control of the reverse proxy, or access to a
trusted browser profile can read and modify the household. Lost browsers and
stolen keys require key replacement on the Pi and re-entry in every browser.
Back up the key separately from `household.json`; protect both with filesystem
permissions and a secure backup.

The project does not provide per-device revocation, push notifications,
background sync, public-internet exposure, or account recovery.
