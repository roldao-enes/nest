# Nest HTTP hub

`nest-hub` is the always-on replica for the Nest PWA. It serves the public
browser shell and the authenticated JSON sync API from one HTTP origin. The
hub has no native client or TCP sync listener.

The supported deployment target is Raspberry Pi OS 64-bit (Bookworm/Debian 12)
on `aarch64`. Bind the hub to loopback and put a local HTTPS reverse proxy in
front of it for LAN browsers.

## Generate a key

```sh
nest-hub --new-key
```

The output is 64 hex characters (32 random bytes). Keep it private: it grants
full household read/write access. Never put it in a URL, static asset, log, or
request body.

## Run locally

```sh
KEY=$(cargo run -q -p nest-hub -- --new-key)
printf '%s\n' "$KEY" > /tmp/nest-pwa.key

cargo run -p nest-hub -- \
  --listen 127.0.0.1:8787 \
  --data-dir /tmp/nest-pwa \
  --key-file /tmp/nest-pwa.key \
  --web-root web
```

Open <http://127.0.0.1:8787/> and enter the key. `GET /api/health` is public;
`POST /api/sync` requires `Authorization: Bearer <64 hex characters>`. The
hub accepts complete household snapshots up to 4 MiB, checks the existing
24-hour clock-skew rule, calls `Household::merge`, saves atomically, and
returns the merged household.

The hub runs as one small process and does not create HTTP worker threads.
Malformed, oversized, unauthorized, or failed requests do not mutate the
stored household.

## Build for the Pi

```sh
rustup target add aarch64-unknown-linux-gnu
cargo build --release -p nest-hub --target aarch64-unknown-linux-gnu
```

Cross-compiling requires an `aarch64-linux-gnu` linker. The resulting binary
is `target/aarch64-unknown-linux-gnu/release/nest-hub`.

## Install

See [`pi-pwa.md`](pi-pwa.md) for the complete Pi install, systemd, HTTPS,
backup, upgrade, and rollback runbook. The systemd unit uses:

```text
--listen 127.0.0.1:8787
--data-dir /var/lib/nest-hub
--key-file /etc/nest-hub.key
--web-root /usr/local/share/nest-web
```

The web directory is read-only. Only `/var/lib/nest-hub` is writable by the
service account.

## Backup

The household is stored in `/var/lib/nest-hub/household.json` and written
atomically. Back up that file and `/etc/nest-hub.key` separately:

```sh
sudo cp /var/lib/nest-hub/household.json ~/nest-household-backup.json
sudo cp /etc/nest-hub.key ~/nest-hub.key.backup
```

Keep both backups private. Browser IndexedDB replicas are not included in the
Pi backup; each browser must sync again after a restore.
