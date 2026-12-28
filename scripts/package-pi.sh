#!/usr/bin/env bash
# Stage the Raspberry Pi hub and public PWA assets without secrets or data.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh

target="${TARGET:-aarch64-unknown-linux-gnu}"
out="${OUT_DIR:-dist/pi}"
stage="$out/nest-hub-$APP_VERSION-$target"
if [ "$target" = "aarch64-unknown-linux-gnu" ]; then
  export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="${CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER:-aarch64-linux-gnu-gcc}"
fi

rustup target list --installed | grep -qx "$target" || {
  echo "missing Rust target $target; run: rustup target add $target" >&2
  exit 1
}

cargo build --release --locked -p "$APP_HUB_CRATE" --target "$target"
rm -rf "$stage"
mkdir -p "$stage/usr/local/bin" "$stage/usr/local/share/nest-web" "$stage/etc/systemd/system"
install -m 0755 "target/$target/release/$APP_BIN" "$stage/usr/local/bin/$APP_BIN"
cp -a web/. "$stage/usr/local/share/nest-web/"
install -m 0644 packaging/pi/nest-hub.service "$stage/etc/systemd/system/"

if find "$stage" -type f \( -name '*.key' -o -name 'household.json' \) | grep -q .; then
  echo "package contains secret or household data" >&2
  exit 1
fi

tarball="$out/$APP_BIN-$APP_VERSION-$target.tar.gz"
tar -C "$out" -czf "$tarball" "$(basename "$stage")"
sha256sum "$tarball" > "$tarball.sha256"
echo "staged $stage"
echo "wrote $tarball"
