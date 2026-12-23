#!/usr/bin/env bash
# Check active project documentation for removed client/transport instructions.
set -euo pipefail
cd "$(dirname "$0")/.."

files=(
  README.md
  AGENTS.md
  CLAUDE.md
  HANDOVER.md
  docs/hub.md
  docs/packaging.md
  docs/releasing.md
  docs/pi-pwa.md
  docs/threat-model.md
  docs/browser-compatibility.md
  docs/how-to-run.md
  web/README.md
)

grep -q '^# Historical: PWA spike handover$' docs/pwa-spike-handover.md || {
  echo "documentation check failed: spike handover is not marked historical" >&2
  exit 1
}

for pattern in \
  'web-spike' \
  'nest-sync' \
  'nest-ui' \
  '--web-listen' \
  './dev android' \
  './dev ios' \
  'TCP/Noise' \
  'Slint application' \
  'Desktop workflow'; do
  if grep -n -F -- "$pattern" "${files[@]}"; then
    echo "documentation check failed: stale active reference $pattern" >&2
    exit 1
  fi
done

echo "Active documentation checks passed."
