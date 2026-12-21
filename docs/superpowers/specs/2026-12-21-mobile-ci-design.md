# Mobile-only CI design

## Intent

Nest is intended to run on Android and iOS, so CI and release automation should validate and
package those targets rather than building desktop applications that are not shipped. The
workflow should remain convenient for pull requests and preserve downloadable build artifacts.

## Goals

- Run shared Rust, formatting, lint, test, branding, SPDX, and license checks once.
- Build an Android debug APK on Ubuntu using the repository's existing `./dev android` command.
- Build an unsigned iOS simulator artifact on macOS using `./dev ios build`.
- Upload Android and iOS outputs as CI artifacts.
- Publish Android/iOS artifacts from `main` snapshots and version tags.
- Keep release versioning and Conventional Commit checks working.

## Non-goals

- Signing APKs or iOS applications.
- Uploading to Google Play or the App Store.
- Running physical-device or simulator UI tests.
- Changing the Rust or mobile application code.
- Supporting Linux, Windows, or desktop macOS packages in CI.

## Constraints

- Android requires Android SDK/NDK and Gradle setup on the Ubuntu runner.
- iOS builds require macOS and Xcode; the existing command builds for the simulator without
  signing.
- The existing `app.env` remains the source of application identity.
- `./dev check` must pass before completion.

## Approaches

1. **One mobile workflow with shared checks and platform jobs (selected).** Replace
   `.github/workflows/desktop.yml` with `mobile.yml`; run shared checks once, then independent
   Android and iOS jobs. This keeps the workflow surface small while using the correct runner
   for each target.
2. **Separate Android and iOS workflows.** This would isolate platform permissions and future
   store publishing, but adds coordination and duplicates workflow-level maintenance before
   signing or publishing is needed.
3. **Keep the desktop workflow and alter only its matrix.** This is the smallest edit, but leaves
   desktop-oriented naming, release assumptions, and packaging structure in place.

## Design

The mobile workflow will trigger on pushes, pull requests, tags matching `v*`, and manual
dispatch. A shared `check` job runs on Ubuntu 22.04. A separate license job remains on Ubuntu.
The Android job runs after shared validation, installs/configures the Android toolchain as
needed, runs `./dev android`, and uploads `dist/android/*.apk`. The iOS job runs on macOS after
shared validation, installs XcodeGen as needed, runs `./dev ios build`, and uploads the generated
unsigned simulator build output.

The release job will download both platform artifacts and publish them on merges to `main` and
version tags. `release.yml` will dispatch `mobile.yml` instead of `desktop.yml`. Desktop package
matrix entries and desktop-only documentation will be removed or rewritten to describe mobile
artifacts.

The builder should confirm the exact iOS output path and the least brittle GitHub Actions setup
for Android SDK/NDK before implementation, using the existing scripts rather than adding a new
build system.
