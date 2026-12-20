#!/usr/bin/env bash
# Generates the Xcode project and, with `build`, builds it for the simulator.
# Needs full Xcode, XcodeGen (brew install xcodegen) and: rustup target add aarch64-apple-ios
#   ./scripts/ios.sh          # generate ios/<Name>.xcodeproj, then open it in Xcode
#   ./scripts/ios.sh build    # command-line build (simulator, no signing)
# Shipping to TestFlight needs an Apple developer team: see docs/releasing.md.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
[ "$(uname -s)" = Darwin ] || { echo "iOS builds need a Mac." >&2; exit 1; }
command -v xcodegen >/dev/null || { echo "Install XcodeGen: brew install xcodegen" >&2; exit 1; }
rustup target list --installed | grep -q '^aarch64-apple-ios$' || { echo "Run: rustup target add aarch64-apple-ios" >&2; exit 1; }

xcodegen generate --spec ios/project.yml --project ios
proj="$(ls -d ios/*.xcodeproj | head -1)"
if [ "${1:-}" = build ]; then
  xcodebuild -project "$proj" -scheme "$(basename "$proj" .xcodeproj)" -sdk iphoneos \
    -configuration Release CODE_SIGNING_ALLOWED=NO MARKETING_VERSION="$APP_VERSION" build
else
  open "$proj"
fi
