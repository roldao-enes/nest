# Packaging the mobile apps

Nest is intended for Android and iOS. Local builds land in `dist/` (git-ignored), and the Mobile
GitHub Actions workflow runs the same entry points for pull requests and releases.

| For | Run it on | Command | Result |
|---|---|---|---|
| Android | A machine with the Android toolchain | `./dev android` | `dist/android/nest-<version>-debug.apk` |
| Android release variant | A machine with the Android toolchain | `./dev android release` | `dist/android/nest-<version>-release.apk` |
| iOS | macOS with Xcode and XcodeGen | `./dev ios` | Generates and opens `ios/Nest.xcodeproj` |
| iOS CI build | macOS with Xcode and XcodeGen | `./dev ios build` | Unsigned `dist/ios/Nest.app` |

Run `./dev doctor` to see which platform prerequisites are missing.

## Android

The Android build needs the `aarch64-linux-android` Rust target, Android SDK platform 36, an
Android NDK, and Gradle 9.1. `./dev android` builds the Rust library and packages a debug APK.
`./dev android release` produces an unsigned release APK.

## iOS

The iOS build needs full Xcode, XcodeGen, and the `aarch64-apple-ios` Rust target. `./dev ios`
generates the Xcode project and opens it for interactive development. `./dev ios build` generates
the project and creates an unsigned app bundle for CI or simulator/device-oriented development.

## CI

`.github/workflows/mobile.yml`:

1. **Check** runs on Ubuntu 22.04 for SPDX headers, branding, formatting, clippy, and workspace
   tests. A separate Ubuntu job checks dependency licences with `cargo-deny`.
2. **Build** runs Android on Ubuntu and iOS on macOS. Both results are kept as downloadable
   artifacts for 14 days, including on pull requests.
3. **Publish**, only if every check and both mobile builds pass:
   - a push to `main` publishes a `v<version>-build.<n>` pre-release with the APK, iOS app, and
     `SHA256SUMS`;
   - a pushed `v*` tag publishes the real GitHub Release with the same mobile artifacts.

The APK is unsigned, and the iOS app is unsigned. Store uploads and signing are intentionally not
automated yet.
