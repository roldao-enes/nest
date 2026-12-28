# Packaging the Nest PWA hub

Nest is distributed as an HTTP hub plus the static `web/` PWA. There are no
desktop, Android, or iOS packages.

## Local checks

```sh
./dev doctor
./dev check
scripts/check-pwa.sh
```

The supported release target is Raspberry Pi OS 64-bit (Bookworm/Debian 12)
on `aarch64`. Build the hub with:

```sh
rustup target add aarch64-unknown-linux-gnu
cargo build --release -p nest-hub --target aarch64-unknown-linux-gnu
```

Stage these files on the Pi:

```text
/usr/local/bin/nest-hub
/usr/local/share/nest-web/       # public PWA assets, read-only
/etc/nest-hub.key                # root:nest, mode 0640
/var/lib/nest-hub/               # nest:nest, mode 0750
/etc/systemd/system/nest-hub.service
```

Do not include household data or a pairing key in release archives. See
[`pi-pwa.md`](pi-pwa.md) for installation and reverse-proxy configuration.

## Release contents

Release automation publishes the hub binary, the `web/` directory, the Pi
systemd unit, checksums, and the runbooks. `cargo-deny` is run when available.
The package must pass `./dev check` and `scripts/check-pwa.sh`.
