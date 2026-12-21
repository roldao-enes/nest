#!/usr/bin/env bash
# Generates the Xcode project and, with `build`, builds it for the simulator.
# Needs full Xcode, XcodeGen (brew install xcodegen) and the platform Rust target.
#   ./scripts/ios.sh          # generate ios/<Name>.xcodeproj, then open it in Xcode
#   ./scripts/ios.sh build    # command-line build (simulator, no signing)
# Shipping to TestFlight needs an Apple developer team: see docs/releasing.md.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
[ "$(uname -s)" = Darwin ] || { echo "iOS builds need a Mac." >&2; exit 1; }
command -v xcodegen >/dev/null || { echo "Install XcodeGen: brew install xcodegen" >&2; exit 1; }
target=aarch64-apple-ios
spec=ios/project.yml
sdk=iphoneos
if [ "${1:-}" = build ]; then
  target=aarch64-apple-ios-sim
  spec=ios/project-ci.yml
  sdk=iphonesimulator
fi
rustup target list --installed | grep -q "^$target$" || { echo "Run: rustup target add $target" >&2; exit 1; }

xcodegen generate --spec "$spec" --project ios
proj="$(ls -d ios/*.xcodeproj | head -1)"
if [ "${1:-}" = build ]; then
  mkdir -p dist/ios
  derived="dist/ios/derived-data"
  xcodebuild -project "$proj" -scheme "$(basename "$proj" .xcodeproj)" -sdk "$sdk" \
    -configuration Release -derivedDataPath "$derived" CODE_SIGNING_ALLOWED=NO \
    MARKETING_VERSION="$APP_VERSION" build
  app="$(find "$derived/Build/Products" -type d -name '*.app' -print -quit)"
  [ -n "$app" ] || { echo "iOS build did not produce an .app bundle." >&2; exit 1; }
  output="dist/ios/$APP_DISPLAY_NAME.app"
  rm -rf "$output"
  cp -R "$app" "$output"
  rm -rf "$derived"
else
  open "$proj"
fi
