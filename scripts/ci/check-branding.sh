#!/usr/bin/env bash
# Verifies Android and iOS launcher branding uses the Nest artwork and app.env identity.
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/lib.sh

fail() { echo "branding check failed: $*" >&2; exit 1; }

[ -f packaging/icon.svg ] || fail "missing packaging/icon.svg"
grep -q "fill=\"$APP_ACCENT\"" packaging/icon.svg \
  || fail "packaging/icon.svg does not use APP_ACCENT ($APP_ACCENT)"
if grep -q '<text' packaging/icon.svg; then
  fail "packaging/icon.svg must not contain text"
fi

manifest=android/app/src/main/AndroidManifest.xml
[ -f "$manifest" ] || fail "missing AndroidManifest.xml"
icon_ref="$(sed -n 's/.*android:icon="@\([^"]*\)".*/\1/p' "$manifest" | head -1)"
[ -n "$icon_ref" ] || fail "AndroidManifest does not declare android:icon"
[ "$icon_ref" = "mipmap/ic_launcher" ] \
  || fail "unexpected Android launcher icon reference: $icon_ref"
grep -q "android:label=\"$APP_DISPLAY_NAME\"" "$manifest" \
  || fail "Android label does not match APP_DISPLAY_NAME"
grep -q "applicationId = \"$APP_BUNDLE_ID\"" android/app/build.gradle.kts \
  || fail "Android applicationId does not match APP_BUNDLE_ID"

res=android/app/src/main/res
adaptive="$res/mipmap-anydpi-v26/ic_launcher.xml"
[ -s "$adaptive" ] || fail "missing adaptive launcher icon XML"
grep -q '@color/ic_launcher_background' "$adaptive" \
  || fail "adaptive icon does not reference its background color"
grep -q '@mipmap/ic_launcher_foreground' "$adaptive" \
  || fail "adaptive icon does not reference its foreground"
[ -s "$res/values/colors.xml" ] || fail "missing launcher colors.xml"
grep -q ">$APP_ACCENT<" "$res/values/colors.xml" \
  || fail "launcher background color does not match APP_ACCENT"
for density in mdpi:48 hdpi:72 xhdpi:96 xxhdpi:144 xxxhdpi:192; do
  name="${density%%:*}"
  [ -s "$res/mipmap-$name/ic_launcher.png" ] \
    || fail "missing $name legacy launcher icon"
  [ -s "$res/mipmap-$name/ic_launcher_foreground.png" ] \
    || fail "missing $name adaptive foreground"
done

project=ios/project.yml
[ -f "$project" ] || fail "missing ios/project.yml"
grep -q 'Sources/Assets.xcassets' "$project" \
  || fail "iOS project does not include Assets.xcassets"
grep -q 'ASSETCATALOG_COMPILER_APPICON_NAME: AppIcon' "$project" \
  || fail "iOS project does not select AppIcon"
grep -q "PRODUCT_BUNDLE_IDENTIFIER: $APP_BUNDLE_ID" "$project" \
  || fail "iOS bundle id does not match APP_BUNDLE_ID"
grep -q "CFBundleDisplayName</key><string>$APP_DISPLAY_NAME</string>" ios/Sources/Info.plist \
  || fail "iOS display name does not match APP_DISPLAY_NAME"

appicon=ios/Sources/Assets.xcassets/AppIcon.appiconset
[ -s "$appicon/Contents.json" ] || fail "missing iOS AppIcon Contents.json"
grep -q '"filename"' "$appicon/Contents.json" \
  || fail "iOS AppIcon Contents.json lists no icon files"
while IFS= read -r name; do
  [ -s "$appicon/$name" ] || fail "missing iOS icon $name"
done < <(grep -oE '"filename"[[:space:]]*:[[:space:]]*"[^"]+"' "$appicon/Contents.json" \
  | sed 's/.*"\([^"]*\)"$/\1/')

echo "Branding check passed: Android and iOS reference the Nest mark and app.env identity."
