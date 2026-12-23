# Raspberry Pi PWA deployment

This runbook targets Raspberry Pi OS 64-bit (Bookworm/Debian 12) on
`aarch64`. The hub is loopback-only; Caddy, nginx, or another local reverse
proxy terminates HTTPS and serves the PWA/API origin to LAN browsers.

## Install

```sh
sudo useradd --system --no-create-home --shell /usr/sbin/nologin nest
sudo install -d -o nest -g nest -m 0750 /var/lib/nest-hub
sudo install -d -o root -g root -m 0755 /usr/local/share/nest-web
sudo install -m 0755 nest-hub /usr/local/bin/nest-hub
sudo cp -a web/. /usr/local/share/nest-web/
sudo chown -R root:root /usr/local/share/nest-web
sudo chmod -R a-w /usr/local/share/nest-web

sudo sh -c 'umask 077; /usr/local/bin/nest-hub --new-key > /etc/nest-hub.key'
sudo chown root:nest /etc/nest-hub.key
sudo chmod 0640 /etc/nest-hub.key

sudo install -m 0644 packaging/pi/nest-hub.service \
  /etc/systemd/system/nest-hub.service
sudo systemctl daemon-reload
sudo systemctl enable --now nest-hub
```

Check:

```sh
curl http://127.0.0.1:8787/api/health
systemctl status nest-hub
journalctl -u nest-hub -f
```

The response is only `{"status":"ok"}`. Logs must not contain pairing keys,
authorization headers, request bodies, or household contents.

## HTTPS reverse proxy

Configure the proxy with one HTTPS origin for both the PWA and `/api/*`.
Forward only to `127.0.0.1:8787`; do not expose that HTTP port on the LAN.
For Caddy, the conceptual configuration is:

```text
nest.home.example {
    reverse_proxy 127.0.0.1:8787
}
```

Use a trusted local CA or another trust method supported by the household's
Chromium/Firefox clients. Do not use a query parameter or URL fragment to
transfer the pairing key.

## Upgrade and rollback

Copy the new binary and `web/` tree to a temporary staging directory, stop
the service, replace `/usr/local/bin/nest-hub` and the read-only web tree,
then restart. Keep the prior binary and web tree until health and browser
checks pass. Roll back both together if the API/schema or shell update fails.

The browser retains `nest-pwa-spike` IndexedDB data and migrates its state
schema in place. A browser cache rollback must be coordinated with the hub
binary; API responses are never cached by the service worker.

## Backup and recovery

Back up:

```sh
sudo cp /var/lib/nest-hub/household.json /secure-backup/
sudo cp /etc/nest-hub.key /secure-backup/
```

Restore both files with the service stopped, preserve ownership/modes, and
restart. Browser replicas are not stored on the Pi; after recovery, open the
PWA and sync each browser profile. If the key is lost, generate a new key and
replace it on the Pi and in each browser profile.
