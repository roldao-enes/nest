# How to run Nest locally

This guide runs both the Nest hub and its HTTPS reverse proxy on this desktop,
then lets a phone on the same network open and install the PWA.

## Start the hub on the desktop

From the repository root:

```sh
mkdir -p .local/nest/data
./dev hub --new-key > .local/nest/key
chmod 600 .local/nest/key
```

Keep this command running in a terminal on the desktop:

```sh
./dev hub \
  --listen 127.0.0.1:8787 \
  --data-dir .local/nest/data \
  --key-file .local/nest/key \
  --web-root web
```

For a quick desktop-only check, open <http://127.0.0.1:8787/> and enter the
key:

```sh
cat .local/nest/key
```

## Open the PWA on a phone

The hub should stay on loopback. Put Caddy in front of it on the same desktop
so the phone reaches the PWA over HTTPS:

```sh
./dev hub \
  --listen 127.0.0.1:8787 \
  --data-dir .local/nest/data \
  --key-file .local/nest/key \
  --web-root web
```

In a second desktop terminal, install Caddy using your operating system's
package manager, then copy the example configuration:

```sh
cp packaging/pi/nest.Caddyfile.example .local/nest/Caddyfile
```

Start Caddy (binding HTTPS port 443 may require root privileges):

```sh
sudo caddy run --config .local/nest/Caddyfile
```

Find the desktop's LAN address:

```sh
hostname -I
```

The phone and desktop must be on the same Wi-Fi/LAN. `nest.local` must resolve
to the desktop's LAN address. Use one of these:

- advertise `nest.local` with mDNS/Avahi on the host;
- add `nest.local` to the router's local DNS;
- use another LAN hostname and replace `nest.local` in both the Caddyfile and
  the URL below.

For a browser running on the desktop itself, add this local mapping:

```sh
echo '127.0.0.1 nest.local' | sudo tee -a /etc/hosts
```

On the phone, use router DNS or mDNS/Avahi instead; the phone's `nest.local`
entry must point to the desktop's LAN address, not `127.0.0.1`.

Do not use the hub's raw `http://HOST_LAN_IP:8787/` address for installation.
That address can display the page, but Android does not treat it as an
installable secure context.

### Trust Caddy's local certificate on Android

The example uses Caddy's local certificate authority. Locate its root
certificate on the host. For a system service it is commonly under
`/var/lib/caddy/.local/share/caddy/pki/authorities/local/root.crt`; for a
user-run Caddy process it is commonly under
`~/.local/share/caddy/pki/authorities/local/root.crt`; and when Caddy is run
with `sudo` it is commonly under
`/root/.local/share/caddy/pki/authorities/local/root.crt`. If needed, find it
with:

```sh
find ~/.local/share/caddy /var/lib/caddy /root/.local/share/caddy \
  -name root.crt 2>/dev/null
```

Transfer `root.crt` to the phone, open Android's security settings, choose the
option to install a certificate from storage, and install it as a CA
certificate. The exact menu name varies by Android version. Return to Chrome,
open `https://nest.local/`, and confirm there is no certificate warning.

Installing the CA is required for this local-only setup. A certificate warning
means the browser does not trust Caddy yet; it is not an installability
manifest error.

## Health check

With Caddy running, check the proxied endpoint from the host:

```sh
curl --cacert PATH_TO/root.crt \
  --resolve nest.local:443:HOST_LAN_IP \
  https://nest.local/api/health
```

Expected response:

```json
{"status":"ok"}
```

## Android installability checklist

On the phone:

1. Open `https://nest.local/` in Chrome without a certificate warning.
2. Confirm the page, manifest, `icon-192.png`, `icon-512.png`, and `sw.js` load
   from the same HTTPS origin.
3. Reload once and confirm the page is controlled by the Nest service worker.
4. Open Chrome's menu and confirm **Install app** or **Add to Home screen** is
   offered.
5. Launch the installed Nest icon and confirm it opens the HTTPS URL without
   browser chrome.

If Nest was previously opened over HTTP, clear that origin's site data and
unregister its service worker in Chrome's site settings before testing HTTPS.
The HTTP and HTTPS origins have separate storage and service-worker
registrations.

## Troubleshooting

- **`nest.local` does not load:** verify the phone and host are on the same
  non-isolated Wi-Fi, then verify that `nest.local` resolves to the host's LAN
  address. Guest Wi-Fi, VPNs, client isolation, and host firewalls can block
  this connection.
- **Certificate warning:** install the Caddy `root.crt` CA on Android and
  reopen Chrome. Do not bypass the warning; Chrome will not treat the page as
  a trusted installable origin.
- **Connection refused on HTTPS:** confirm Caddy is running and allowed to
  bind port 443. The hub itself should be listening on `127.0.0.1:8787`.
- **The page loads but no install action appears:** confirm the address starts
  with `https://`, reload after the service worker controls the page, and
  remove any old HTTP site registration before trying again.
- **The API fails while the page loads:** use the HTTPS `/api/health` check
  above; the proxy must forward `/api/*` to the same loopback hub without a
  path rewrite.

## Important limitations

The Caddy local CA is intended for a trusted household LAN. For a deployment
with a publicly resolvable domain, use a publicly trusted certificate instead.
Never expose the hub's HTTP port directly to the public internet.
