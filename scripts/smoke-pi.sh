#!/usr/bin/env bash
# Build and exercise the host hub with the same staged PWA layout as a Pi install.
set -euo pipefail
cd "$(dirname "$0")/.."

binary="$(mktemp)"
data="$(mktemp -d)"
web_root="$(mktemp -d)"
key_file="$(mktemp)"
port="$((20000 + RANDOM % 20000))"
cleanup() {
  if [ -n "${hub_pid:-}" ]; then kill "$hub_pid" 2>/dev/null || true; wait "$hub_pid" 2>/dev/null || true; fi
  rm -f "$binary" "$key_file"
  rm -rf "$data" "$web_root"
}
trap cleanup EXIT

cargo build --release --locked -p nest-hub
cp target/release/nest-hub "$binary"
chmod +x "$binary"
cp -a web/. "$web_root/"
"$binary" --new-key >"$key_file"
"$binary" --listen "127.0.0.1:$port" --data-dir "$data" --key-file "$key_file" \
  --web-root "$web_root" >/tmp/nest-hub-smoke.log 2>&1 &
hub_pid=$!

for _ in $(seq 1 50); do
  curl -fsS "http://127.0.0.1:$port/api/health" >/dev/null && break
  sleep 0.1
done
curl -fsS "http://127.0.0.1:$port/index.html" | grep -q '<title>Nest</title>'
curl -fsS "http://127.0.0.1:$port/api/health" | grep -q '"status":"ok"'

key="$(cat "$key_file")"
body='{"events":{},"tasks":{},"names":[{"value":"","stamp":{"wall_ms":0,"counter":0,"device":0}},{"value":"","stamp":{"wall_ms":0,"counter":0,"device":0}}]}'
curl -fsS -X POST "http://127.0.0.1:$port/api/sync" \
  -H "Authorization: Bearer $key" -H 'Content-Type: application/json' \
  --data-binary "$body" | grep -q '"events"'

echo "Pi hub/PWA smoke test passed."
