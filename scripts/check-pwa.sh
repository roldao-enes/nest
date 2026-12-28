#!/usr/bin/env bash
# Static contract checks for the dependency-free PWA shell.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
  echo "PWA check failed: $*" >&2
  exit 1
}

for file in index.html app.js model.js sw.js styles.css manifest.webmanifest icon.svg \
  icon-192.png icon-512.png icon-maskable-512.png apple-touch-icon.png; do
  [ -s "web/$file" ] || fail "missing web/$file"
done

[ -s packaging/pi/nest.Caddyfile.example ] || fail "missing packaging/pi/nest.Caddyfile.example"
grep -q 'https://nest.local' packaging/pi/nest.Caddyfile.example || fail "Caddy hostname missing"
grep -q 'tls internal' packaging/pi/nest.Caddyfile.example || fail "Caddy local TLS missing"
grep -q 'reverse_proxy 127.0.0.1:8787' packaging/pi/nest.Caddyfile.example || fail "Caddy upstream missing"

grep -q '<title>Nest</title>' web/index.html || fail "production title missing"
! grep -qi 'PWA spike\|desktop\|android\|ios' web/index.html web/app.js web/model.js web/sw.js \
  web/manifest.webmanifest || fail "stale client wording remains"
grep -q 'nest-pwa-v2' web/sw.js || fail "versioned shell cache missing"
grep -q 'url.pathname.startsWith("/api/")' web/sw.js || fail "API cache bypass missing"
grep -q 'const DB_VERSION = 2' web/app.js || fail "IndexedDB schema version missing"
grep -q 'const DB_NAME = "nest-pwa-spike"' web/app.js || fail "migration database name changed"
grep -q 'request.onblocked' web/app.js || fail "blocked IndexedDB upgrade handling missing"
grep -q 'db.onversionchange' web/app.js || fail "IndexedDB version-change handling missing"
grep -q 'schemaVersion !== undefined' web/app.js || fail "state migration validation missing"
grep -q 'BigInt' web/model.js || fail "lossless record-id handling missing"

python3 - <<'PY'
import json
from pathlib import Path

manifest = json.loads(Path("web/manifest.webmanifest").read_text())
assert manifest["id"] == "./"
assert manifest["start_url"] == "./"
assert manifest["scope"] == "./"
assert {icon["sizes"] for icon in manifest["icons"]} >= {"192x192", "512x512"}
PY

echo "PWA shell checks passed."
