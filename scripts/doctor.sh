#!/usr/bin/env bash
# Reports the tools needed to build and run the HTTP hub and PWA.
set -uo pipefail
cd "$(dirname "$0")/.."
ok() { printf '  \033[32mok\033[0m   %s\n' "$1"; }
no() { printf '  \033[31mmiss\033[0m %s  ->  %s\n' "$1" "$2"; }
have() { command -v "$1" >/dev/null 2>&1; }
target() { rustup target list --installed 2>/dev/null | grep -q "^$1$"; }

echo "Nest PWA hub ($(uname -s))"
have cargo && ok "cargo $(cargo --version | cut -d' ' -f2)" || no cargo "install Rust: https://rustup.rs"
have cargo-deny && ok cargo-deny || no cargo-deny "cargo install cargo-deny   (optional: licence check)"
target aarch64-unknown-linux-gnu && ok "aarch64 target" \
  || no "aarch64 target" "rustup target add aarch64-unknown-linux-gnu (Pi release builds)"
case "$(uname -s)" in
  Linux)  pkg-config --exists openssl 2>/dev/null && ok "build libraries" || no "build libraries" "install the Rust build prerequisites" ;;
esac
have curl && ok curl || no curl "install curl for local API checks"
have firefox && ok firefox || no firefox "optional: install Firefox for browser acceptance checks"
exit 0
