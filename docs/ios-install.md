# Installing Nest on the phones

This guide covers installing the app on the Android phone and the iPhone, and keeping the
iOS install alive with a free Apple ID. App identity (name, bundle id) comes from
`app.env`; the commands below use `nest` / `com.nunoenes.nest`.

Run `./dev doctor` first to see which of these steps this machine can build.

## Android

The Android shell is `android/`; `./dev android` builds the Rust library for
`aarch64-linux-android` and packages it into an APK.

Prerequisites:

- Rust target: `rustup target add aarch64-linux-android`
- Android NDK, with `ANDROID_NDK_ROOT` set to its directory
- Android SDK platform 36, under `ANDROID_HOME` (defaults to `$HOME/Library/Android/sdk`)
- Gradle 9.1 on `PATH`

Build and install:

```sh
./dev android
# -> dist/android/nest-<version>-debug.apk
adb install -r dist/android/nest-<version>-debug.apk
```

Or copy the APK to the phone and open it, allowing installs from unknown sources for the
file manager.

`./dev android release` builds an unsigned release APK
(`dist/android/nest-<version>-release.apk`); sign it as described in
[releasing.md](releasing.md).

Expected result: the app opens to the tabbed UI (Calendar, Tasks, Settings). Sync is
configured in Settings with the hub address and pairing key from [hub.md](hub.md).

## iOS

The iOS shell is `ios/`; `./dev ios` regenerates `ios/Nest.xcodeproj` with XcodeGen and
opens it in Xcode. `./dev ios build` only builds for the simulator without signing.

Prerequisites:

- A Mac with full Xcode
- XcodeGen: `brew install xcodegen`
- Rust target: `rustup target add aarch64-apple-ios`
- An iPhone running iOS 17 or later (deployment target is 17.0)

Generate and sign with a free Apple ID:

```sh
./dev ios
```

1. In Xcode select the **Nest** target, then **Signing & Capabilities**.
2. Tick **Automatically manage signing** and choose your personal team (free Apple ID).
   If Xcode reports the bundle id is taken, change **Bundle Identifier** to something
   unique for your account.
3. Connect the iPhone by cable and trust the computer on the phone. On iOS 16 and later,
   enable **Developer Mode** (Settings -> Privacy & Security -> Developer Mode) and
   restart the phone when prompted.
4. Select the iPhone as the run destination and press **Run**. If the phone asks, trust
   the developer certificate under Settings -> General -> VPN & Device Management.

Expected result: the app opens on the iPhone. A build signed with a free Apple ID is
provisioned for 7 days; the refresh loop below is what keeps it launching after that.

## iOS refresh loop (free Apple ID)

Free-Apple-ID installs expire after 7 days. To avoid a weekly manual Xcode re-sign, use
SideStore (or AltStore) with its refresh helper running on the Raspberry Pi; if the
Linux-side helper is unreliable, run the helper on the Mac instead.

The refresh setup and its observed results are recorded when the install is performed:

- Refresh tool and version: _to be recorded_
- Host for the refresh helper (Pi or Mac): _to be recorded_
- Pairing/helper steps actually performed: _to be recorded_
- Exact setup notes: _to be recorded_

Fallback if the refresh loop does not work: re-sign manually from the Mac with Xcode
once a week (`./dev ios`, select the phone, **Run**).

## Verification record

Each step from the plan is recorded here once it has been performed on the physical
phones. Do not mark a step done from a simulator or a host build.

| Check | Status | Date | Notes |
|-------|--------|------|-------|
| Android APK installs and opens | Not yet performed | | |
| iOS build signs with free Apple ID, installs and opens | Not yet performed | | |
| Refresh helper installed on Pi (or Mac) | Not yet performed | | |
| App refreshes itself after day 5-6 | Not yet performed | | |
| App still launches after day 8 with no manual action | Not yet performed | | |
| Android/iOS local-network sync succeeds between phones and the Pi | Not yet performed | | |
