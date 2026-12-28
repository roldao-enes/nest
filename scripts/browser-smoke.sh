#!/usr/bin/env bash
# Run a real browser smoke check against the static PWA shell.
set -euo pipefail
cd "$(dirname "$0")/.."

browser="${BROWSER:-firefox}"
command -v "$browser" >/dev/null || {
  echo "browser smoke skipped: $browser is not installed"
  exit 0
}

port="$((24000 + RANDOM % 10000))"
cache_dir="${XDG_CACHE_HOME:-$HOME/.cache}"
mkdir -p "$cache_dir"
temp_dir="$(mktemp -d "$cache_dir/nest-browser-smoke.XXXXXX")"
profile="$temp_dir/profile"
output="$temp_dir/output"
mkdir -p "$profile"
cleanup() {
  if [ -n "${server_pid:-}" ]; then kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; fi
  rm -rf "$temp_dir"
}
trap cleanup EXIT

python3 -m http.server "$port" --bind 127.0.0.1 --directory web >/dev/null 2>&1 &
server_pid=$!
ready=0
for _ in $(seq 1 50); do
  if curl -fsS "http://127.0.0.1:$port/" >/dev/null; then
    ready=1
    break
  fi
  sleep 0.1
done
[ "$ready" -eq 1 ] || {
  echo "browser smoke failed: static server did not start" >&2
  exit 1
}

timeout 20 "$browser" --headless --new-instance --no-remote --profile "$profile" \
  --screenshot "$output.png" "http://127.0.0.1:$port/"
[ -s "$output.png" ]
grep -q '<title>Nest</title>' web/index.html
grep -q 'Shared household' web/index.html
echo "Browser PWA smoke test passed."
