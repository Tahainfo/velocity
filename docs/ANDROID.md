# VELOCITY on Android

The same Rust engine, application core and interface as on Windows, in a thin
Android shell (`apps/desktop/src-tauri/src/android.rs` and the Kotlin files in
`gen/android/app/src/main/java`).

## Install

1. Download the `arm64-v8a` APK (`armeabi-v7a` for old 32-bit phones).
2. Open it. Android asks once to allow installs from your browser or file app.

It needs Android 7 or later and an up-to-date *Android System WebView* or
Chrome, which the Play Store updates on its own.

## Use

- **Share** a link from a browser or video app and choose VELOCITY, or paste it.
- Files are saved in `Download/VELOCITY`. Android lets apps save only inside
  the shared `Download` and `Documents` folders.
- Downloads continue with the screen off, and after the app is swiped away, with
  a notification. Android 15 and later limit this to six hours a day in the
  background. *Force stop* ends everything; the download can be resumed later.
- Some phone makers stop background apps anyway. If that happens, allow
  VELOCITY to run without battery restrictions in the phone's settings.

As on Windows, VELOCITY does not get around DRM, paywalls or sign-ins. Only
download what you are allowed to save. Downloaded APKs are never opened, only
shown in their folder.

## How it differs from the Windows version

| | Windows | Android |
|---|---|---|
| yt-dlp | `yt-dlp.exe` | official yt-dlp release run by a bundled Python |
| FFmpeg | `ffmpeg.exe` | bundled build, started as a program |
| Background | tray icon | foreground service with a notification |
| Own yt-dlp or FFmpeg path | yes | no: Android runs only programs inside the APK |

To answer sooner, yt-dlp is loaded when the app opens and waits up to three
minutes for a link. Links are first checked on the route that yt-dlp uses
without a JavaScript engine (the one the Windows version uses); the full route
follows if that fails, and is used for every download.

yt-dlp is updated with the app. Websites change often, so an old VELOCITY may
stop working on some of them until it is updated.

## Build

CI (`.github/workflows/android.yml`) is the reference. In short, with the
Android SDK, an NDK (`NDK_HOME`) and Java 17 or later:

```sh
rustup target add aarch64-linux-android
# Python from source, needs Docker; about 16 minutes on GitHub's machines, once per processor type
python3 tools/android/build-python.py arm64-v8a tools/android/python
python3 tools/android/fetch-runtime.py
cd apps/desktop && pnpm install
pnpm tauri android build --apk --target aarch64 --split-per-abi
```

`fetch-runtime.py` prepares all three processor types, so it needs the results of
`build-python.py` for `arm64-v8a`, `armeabi-v7a` and `x86_64`. CI builds them once
and keeps them until the script changes.

The app needs a recent Python with a recent OpenSSL: some sites refuse the
connections of older ones with HTTP 403.

## Signing

Android installs an update only if it has the same key as the installed app.
Release APKs are signed with the key in the `ANDROID_SIGNING` repository
secret: base64 of a `.tar.gz` with `velocity.p12` (alias `velocity`) and
`velocity.pass`. Without it, builds get a temporary key and are not published.
If the key is lost, users must uninstall the app before they can update.

## Tests

`tools/android/emulator-test.mjs` drives the app on Android 14 and 16
emulators (x86_64) for every change. It covers:

- a file over several connections, pause and resume, checked by SHA-256
- downloading with the screen off, and after the app is swiped away
- merging separate video and audio, sound only, an Arabic title
- Android replacing the window during a download, 12 times
- links shared by other apps, opening a finished video, the back gesture
- the release build: installation, start, tools and a download over HTTPS

Longer runs on 24 December 2026: about 2,000 clean starts, of which two
gave no answer over the debugging connection (in the one captured fully, the app
itself was idle and healthy), and more than 2 million calls from the page to the app with no lost answer (slowest:
0.2 s). On Android 16 the page stopped responding after about 500,000 calls in
a row, which corresponds to some 35 hours of watching a download on screen.

The rare missing answers had a cause: on 27 December the app was found to freeze, or
the test to use an old page, when Android replaced the window. Fixed in 0.4.1;
`tools/android/hang-test.mjs` repeats that search.

Not covered: real phones, ARM processors, Android 7 to 13 and 15, and YouTube,
which refuses the test machines with a bot check.
