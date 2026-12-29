# Snack for Android

A native app (Kotlin, Android's own views) around Snack's Rust engine. Android 11 (API 30) or
newer, 64-bit ARM, phones and tablets.

It has run in an emulator (Android 17), but hardly on real phones yet, so expect some rough edges.

No dependencies: the app is Snack's code, the engine and the Kotlin standard library. No AndroidX,
no Compose, no Google services.

## Build

Needs, all from Google except Rust:

- Android Studio, for its JDK
- in `~/Library/Android/sdk`: platform 37.2, build tools 37.0.0, NDK 30.0.16248370
- `rustup target add aarch64-linux-android`

```sh
cd android
export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
export ANDROID_HOME="$HOME/Library/Android/sdk"
./gradlew :app:assembleDebug     # app/build/outputs/apk/debug/app-debug.apk
./gradlew :app:assembleRelease   # app/build/outputs/apk/release/app-release-unsigned.apk
./gradlew :app:lintRelease
```

Gradle builds the engine by itself (`build-rust.sh`), always in release mode.

## Run on a phone

1. On the phone: Settings > About phone, tap "Build number" seven times. Then Settings > System >
   Developer options > USB debugging > on.
2. Connect it and allow this computer on the phone.
3. Install:

   ```sh
   "$ANDROID_HOME/platform-tools/adb" install -r app/build/outputs/apk/debug/app-debug.apk
   ```

Or copy the APK to the phone and open it there; Android then asks to allow the source.

What went wrong, if something does:

```sh
adb logcat -s snack AndroidRuntime
```

Snack logs no texts, names or addresses. A debug build shows the engine's lines after
`adb shell setprop log.tag.snack DEBUG`; those can hold private details.

## Sign it yourself

Android only installs signed apps, and updates only with the same key. With a key of your own nobody
else can make an update for your Snack. Use a release for daily use: it is smaller than a debug
build and cannot be debugged.

Make a key once. Keep a copy of the file and its password: without them you cannot update.

```sh
cd android
export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"   # any JDK works
"$JAVA_HOME/bin/keytool" -genkeypair -keystore snack.jks -alias snack \
  -keyalg RSA -keysize 4096 -validity 10000
```

### A build of your own

Write `android/signing.properties` (git ignores it and `snack.jks`):

```
storeFile = snack.jks
storePassword = <password>
keyAlias = snack
keyPassword = <password>
```

Then `./gradlew :app:assembleRelease` makes `app/build/outputs/apk/release/app-release.apk`.

### An APK from the Releases page

This replaces the signature it came with. It needs only the build tools of the Android SDK:

```sh
"$ANDROID_HOME/build-tools/37.0.0/apksigner" sign --ks snack.jks --out snack.apk snack-android-arm64.apk
"$ANDROID_HOME/build-tools/37.0.0/apksigner" verify --print-certs snack.apk
```

### Install it

```sh
"$ANDROID_HOME/platform-tools/adb" install -r <the APK>
```

Or copy it to the phone and open it there. A phone that has Snack with another key, such as a debug
build, must remove it first, which deletes its history and login.

For a new version of your own, raise `versionCode` in `app/build.gradle.kts`, and set `versionName`
as in `Cargo.toml`.

## Builds on GitHub

`.github/workflows/android.yml` builds the APK, only for releases. For
updates to install over each other it needs your key, as two secrets in the repository's settings
(Secrets and variables > Actions):

- `ANDROID_KEYSTORE`: the output of `base64 -i snack.jks`
- `ANDROID_KEYSTORE_PASSWORD`: its password, the same for the store and the key; the alias is `snack`

Without them each build has a throwaway key and is called `-testkey`: it installs, but only after
removing the Snack that is there.

## Test

Both run on the Mac, in a new folder, without a phone or an account:

```sh
sh scripts/check-mobile.sh   # the engine host, and its C interface with address and thread checks
sh android/test.sh           # the JNI layer and the app's logic with the real engine
```

`test.sh` needs a JDK with `jni.h`; Android Studio's has none. It takes the system's, or `JDK`.

## How it is put together

- `core`: everything that needs no Android, so it can be tested on a computer.
  - `bridge.c`, `Native.java`: the JNI layer. It only moves bytes.
  - `engine`: events, actions, JSON. The protocol is in [docs/mobile.md](../docs/mobile.md).
  - Arithmetic for panels, scrolling, zooming and drafts.
- `app`: the rest.
  - `AppModel`: the state all views show. It outlives the activity.
  - `phone`: Keystore, DNS, notifications, background and network.
  - `panels`: the three panels and how they slide.
  - `chat`: transcript, rows, text field. `TranscriptView` is a list of its own: only rows on
    screen have views, and the text stays in place when older messages arrive.
  - `images`: scaled-down images with a bounded cache, the viewer, sharing.
  - `ui`: colors, small parts, login, sidebar, people, dialogs.

Grouping, dividers, unread marks, links, mentions and nearly all texts come from Rust. The app does
layout and gestures.

API 30 is the minimum because the app uses Android's classes directly: insets by type and keyboard
animations are from 30, `DnsResolver` from 29, `ImageDecoder` from 28. Older versions would need
AndroidX or a second way for each.

### The build

- Two plugins: Android 9.5.3 and Kotlin 2.5.0. The Gradle wrapper is pinned by checksum.
- `gradle/verification-metadata.xml` pins every file the build downloads by SHA-256. It was made on
  a Mac. `aapt2` has another file on each system: Linux's is listed with the checksum Google
  publishes beside it, Windows' is missing. After a version change, also update Linux's by hand:

  ```sh
  ./gradlew --no-configuration-cache --rerun-tasks --write-verification-metadata sha256 \
    :app:assembleDebug :app:assembleRelease :app:lintDebug :app:lintRelease :core:testClasspath
  ```

  Look at the changes. Android Studio may want sources that are not listed.
- No build scans and no Kotlin statistics. Kotlin prints a warning about that switch, the only one
  in the build; it is harmless. Android's build statistics follow Android Studio's
  setting (`hasOptedIn` in `~/.android/analytics.settings`).

## Privacy

- Permissions: `INTERNET`, `ACCESS_NETWORK_STATE` (connect again after a change of network),
  `POST_NOTIFICATIONS` (asked once, after the first login). To stay connected: `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_SPECIAL_USE`, `RECEIVE_BOOT_COMPLETED`, `WAKE_LOCK` and
  `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` (asked once).
- The password is encrypted with a key in the phone's Keystore. History, settings and password are
  in no backup and do not move to a new phone.
- Other apps can open Snack, and nothing else. A shared image can be read by the app you pick.
- Keyboards are asked not to learn from what you type. Not all of them listen.
- A locked screen that hides private content shows only "New message".
- Image links are loaded when a message is shown, as on the desktop; whoever runs that server sees
  your address. An `http://` link is loaded unencrypted: the rule against that in Android's settings
  covers Android's network code, not the engine's.

## Behavior worth knowing

- Swipe right for conversations, left for people. Long-press a message to copy, quote or select.
- Back closes what is on top, then goes to the conversations, then leaves.
- `@` in the text field completes a nickname; again for the next one. On a hardware keyboard:
  Return sends, Shift-Return starts a line, Tab completes.
- Snack stays connected in the background, so direct messages and mentions alert. It also starts
  again after a restart of the phone, if the login is saved. Android shows a silent notification
  for it, which you can hide in the system's settings (category "Connection"). Every 15 minutes or
  so it checks the connection, as a sleeping phone does not notice when it is lost.
- Allow "run in background" when asked, or Android may cut the connection of a sleeping phone. Some
  makers have more battery settings that stop apps.
- To save battery, turn off **Stay Connected** in the account menu. Snack then disconnects 8 seconds
  after you leave it (20 before Android 14), and catches up when opened again.
- Images are in the cache folder, at most 200 MB. Android may empty it.
- Messages over 60 lines are cut and open in full in a window.

## Limits

- After "Force stop", or if the server refuses the login, no alerts until Snack is opened again.
- **Servers in the local network do not work on Android 17 and newer.** Apps need the permission
  `ACCESS_LOCAL_NETWORK` there, and Snack does not ask for it; connections time out. This also stops
  image links from reaching devices at home. If your server is at home, add the permission to the
  manifest and allow "Nearby devices" in the app's settings.
- Images can be viewed and shared, not sent. Snack cannot upload files on the desktop either.
- Moving images over 4 million pixels stand still.
- English only. Not prepared for Google Play.

## What push would need

Staying connected needs no push. With push the phone could sleep more, but something else has to
wake the app:

- Google's service (FCM), with a Google project and Google's closed library, or UnifiedPush, with a
  distributor app the user picks. UnifiedPush fits Snack better and needs no library.
- a server that gets events from the XMPP server (XEP-0357) and passes them on, without message text
- an XMPP server with XEP-0357 (Prosody `mod_cloud_notify`, ejabberd `mod_push`)
- XEP-0357 in the engine: register the address after login, disable it at logout
- a receiver in the app that connects for a moment, fetches the message and shows it
