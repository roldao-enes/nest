# How to run Nest locally

This guide runs the Nest HTTP hub on the current machine and lets a phone on
the same network open the PWA.

## Start the hub

From the repository root:

```sh
mkdir -p .local/nest/data
./dev hub --new-key > .local/nest/key
chmod 600 .local/nest/key
```

For browser testing on this machine only, use loopback:

```sh
./dev hub \
  --listen 127.0.0.1:8787 \
  --data-dir .local/nest/data \
  --key-file .local/nest/key \
  --web-root web
```

Open <http://127.0.0.1:8787/> and enter the key:

```sh
cat .local/nest/key
```

## Open the PWA on a phone

The default loopback address is not reachable from another device. Stop the
hub and start it on all network interfaces:

```sh
./dev hub \
  --listen 0.0.0.0:8787 \
  --data-dir .local/nest/data \
  --key-file .local/nest/key \
  --web-root web
```

Find this machine's LAN address:

```sh
hostname -I
```

On the phone, open:

```text
http://HOST_LAN_IP:8787/
```

The phone and host must be on the same Wi-Fi/LAN. Guest Wi-Fi, VPNs, client
isolation, and host firewalls can block this connection.

## Health check

On the host:

```sh
curl http://127.0.0.1:8787/api/health
```

Expected response:

```json
{"status":"ok"}
```

## Important limitations

Binding to `0.0.0.0` is for local network testing only. For a real household
deployment, bind the hub to loopback and put an HTTPS reverse proxy in front
of it. Mobile browsers require HTTPS for full service-worker, offline, and
installable-PWA behavior; plain HTTP over a LAN IP may display the page but
will not provide the complete PWA experience.
