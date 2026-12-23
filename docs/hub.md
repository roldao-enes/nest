# The household sync hub

The hub is a small service that runs on a Raspberry Pi on the home network. It is just
another replica of the household: when a phone syncs, the hub checks the phone's clock,
merges the phone's data into its own copy, saves it to disk and replies with the merged
household. Phones talk to it over the pairing key; anyone without the key is dropped
before the hub touches its data.

The service listens on TCP port 7878, handles one connection at a time (each connection
has a 5-second budget), and is managed by systemd under the unprivileged `nest` user.

## Generate a key

A pairing key is 64 hex characters (32 random bytes). Print a fresh one:

```sh
nest-hub --new-key
```

Use the same key on the Pi (in `/etc/nest-hub.key`) and in each phone's settings. Keep it
private: it is the only thing protecting the household data on the network.

## Build

Build the hub for a 64-bit Raspberry Pi (`aarch64-unknown-linux-gnu`).

### On the Pi

```sh
rustup target add aarch64-unknown-linux-gnu
cargo build --release -p nest-hub
```

The binary is `target/release/nest-hub`.

### Cross-compiling from another Linux machine

```sh
rustup target add aarch64-unknown-linux-gnu
# Debian/Ubuntu cross linker:
sudo apt install gcc-aarch64-linux-gnu
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
  cargo build --release -p nest-hub --target aarch64-unknown-linux-gnu
```

The binary is `target/aarch64-unknown-linux-gnu/release/nest-hub`.

### Static binary with musl (optional)

If the Pi's glibc is older than your build machine's, or you want one file that runs on
any 64-bit Linux, build for `aarch64-unknown-linux-musl` instead:

```sh
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-musl-gcc \
  cargo build --release -p nest-hub --target aarch64-unknown-linux-musl
```

This needs an `aarch64-linux-musl` cross linker (for example the `aarch64-linux-musl-cross`
toolchain or `rustup`'s `musl` tools) set via `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER`.
The resulting binary is `target/aarch64-unknown-linux-musl/release/nest-hub` and has no
shared-library dependencies.

## Install on the Pi

Copy the `nest-hub` binary, the systemd unit (`packaging/pi/nest-hub.service`) and this
guide to the Pi, then on the Pi:

```sh
# 1. Unprivileged service user and data directory.
sudo useradd --system --no-create-home --shell /usr/sbin/nologin nest
sudo install -d -o nest -g nest -m 0750 /var/lib/nest-hub

# 2. Install the binary.
sudo install -m 0755 nest-hub /usr/local/bin/nest-hub

# 3. Create the key file, readable only by root and the service group.
sudo sh -c 'umask 077; /usr/local/bin/nest-hub --new-key > /etc/nest-hub.key'
sudo chown root:nest /etc/nest-hub.key
sudo chmod 640 /etc/nest-hub.key

# 4. Install the systemd unit.
sudo install -m 0644 packaging/pi/nest-hub.service /etc/systemd/system/nest-hub.service
```

The unit file is installed from `packaging/pi/nest-hub.service` and runs
`/usr/local/bin/nest-hub` with
`--listen 0.0.0.0:7878 --data-dir /var/lib/nest-hub --key-file /etc/nest-hub.key`.
It restarts on failure and runs with basic hardening (`NoNewPrivileges`, read-only
system directories, writable access only to the data directory).

## Enable and check

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now nest-hub
systemctl status nest-hub
```

`systemctl status` should show `active (running)`. Follow the logs with:

```sh
journalctl -u nest-hub -f
```

The log shows the listening address and any dropped connection (wrong key, garbage,
protocol error, timeout or a client that disconnected). The hub stays up and its data is
untouched when a connection is rejected.

In the phone app's settings, enter the Pi's address (`<pi-ip>:7878`) and the key printed
by `nest-hub --new-key`. Sync once from each phone; the hub then holds the merged
household and both phones converge on the next syncs.

## Optional browser/PWA spike

The hub can also serve the experimental browser client and its `/api/*` routes from one
same-origin HTTP listener, without changing the TCP/Noise listener:

```sh
nest-hub --listen 0.0.0.0:7878 --data-dir /var/lib/nest-hub --key-file /etc/nest-hub.key \
  --web-listen 127.0.0.1:8787 --web-root /path/to/web-spike
```

This is local-spike functionality, not a production web deployment or part of the
current systemd unit. The browser needs HTTPS outside `localhost` for service workers;
put a TLS reverse proxy or tunnel in front of the web listener and keep the pairing key
private. See [`../web-spike/README.md`](../web-spike/README.md) for the local acceptance
checklist, current results, and the later Pi configuration step. Pi and phone validation
are not complete.

## Backup

The whole household lives in one file: `household.json` in the data directory, i.e.
`/var/lib/nest-hub/household.json`. It is written atomically (a temporary file renamed
into place), so a copy taken at any time is a complete state. To back it up:

```sh
sudo cp /var/lib/nest-hub/household.json ~/nest-household-backup.json
```

Back up `/etc/nest-hub.key` separately (and keep it private) if you want to restore the
pairing without re-entering the key on every phone. To restore, stop the service, put
the file back as `nest:nest` with mode `0640`, and start it again.
