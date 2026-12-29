# Snack for iOS

A native app (Swift, UIKit and SwiftUI) around Snack's Rust engine. iOS 17 or newer, iPhone and
iPad.

It has run in a simulator (iOS 27), but not on a phone yet, so expect some rough edges.

## Build

Needs Xcode 16 or newer and Rust with the iOS target:

```sh
rustup target add aarch64-apple-ios
```

Xcode builds the engine by itself (`build-rust.sh`), always in release mode. Without signing:

```sh
xcodebuild -project ios/Snack.xcodeproj -scheme Snack -configuration Release \
  -destination generic/platform=iOS -derivedDataPath ios/build CODE_SIGNING_ALLOWED=NO build
```

## Sign it yourself

Apple only lets apps on a phone that are signed with an Apple ID. There are two ways.

### Build it in Xcode

The easy one, and a free Apple ID is enough.

1. Xcode > Settings > Accounts: add your Apple ID. A free one works; its apps expire after 7 days.
2. Create `ios/Local.xcconfig` (git ignores it). The team ID is the "Organizational Unit" of your
   Apple Development certificate in Keychain Access, or on developer.apple.com under Membership:

   ```
   DEVELOPMENT_TEAM = <your team ID>
   PRODUCT_BUNDLE_IDENTIFIER = <a unique name, e.g. org.example.you.snack>
   ```

   Or choose the team under Signing & Capabilities in Xcode. That changes the project file; do not
   commit it.
3. On the phone: Settings > Privacy & Security > Developer Mode > on, then restart it.
4. Connect the phone, trust the Mac, open `ios/Snack.xcodeproj`, choose the phone at the top and
   press Run (⌘R).
5. With a free Apple ID, the first start is refused. Allow it under Settings > General > VPN &
   Device Management.

### An unsigned `.ipa`

Releases have none; [GitHub can build one](#simulator-and-github). Signing it needs a Mac with Xcode, a certificate, and a provisioning profile for
your bundle identifier that names your phone. With a paid account you make the profile on
developer.apple.com; with a free one Xcode makes it when you run any app with that identifier.
These steps are not tested yet:

```sh
unzip snack-ios-unsigned.ipa
cp <your>.mobileprovision Payload/Snack.app/embedded.mobileprovision
plutil -replace CFBundleIdentifier -string <your bundle identifier> Payload/Snack.app/Info.plist
security cms -D -i <your>.mobileprovision > profile.plist
plutil -extract Entitlements xml1 -o entitlements.plist profile.plist
security find-identity -v -p codesigning      # shows the name for the next line
codesign --force --sign "Apple Development: <you>" --entitlements entitlements.plist Payload/Snack.app
xcrun devicectl list devices
xcrun devicectl device install app --device <your phone> Payload/Snack.app
```

## Simulator and GitHub

For a simulator, first `rustup target add aarch64-apple-ios-sim`.

`.github/workflows/ios.yml` builds an unsigned `.ipa`, only when started by hand: Actions >
iOS app > Run workflow. The file is on the page of that run, in a zip. GitHub sometimes has no Mac
free; then run it again.

## Test

Both run on the Mac, in a new folder, without an account:

```sh
sh scripts/check-mobile.sh   # the engine host, and its C interface with address and thread checks
sh ios/test.sh               # the app's logic with the real engine
```

## How it is put together

- `Snack/Engine`: the C interface in Swift, events, Keychain, DNS. The engine's protocol is in
  [docs/mobile.md](../docs/mobile.md).
- `Snack/AppModel.swift`: the state all views show. `AppDelegate.swift`: background, network,
  notifications.
- `Snack/Panels`: the login or the three panels, and how they slide.
- `Snack/Chat`: transcript, message cells, text field. Row heights are computed, not guessed, so
  the text stays in place when older messages arrive.
- `Snack/Images`: scaled-down images with a bounded cache, moving GIFs, the full-screen viewer.
- `Snack/Views`: login, sidebar, people, header, in SwiftUI.

Grouping, dividers, unread marks, links, mentions and nearly all texts come from Rust. The app does
layout and gestures.

`build-icon.sh` makes the app icon from `icon/snack.svg`.

## Behavior worth knowing

- Swipe right for conversations, left for people. Long-press a message to copy, quote or select.
- `@` in the text field completes a nickname; again for the next one. On a hardware keyboard:
  Return sends, Shift-Return starts a line, Tab completes.
- In the background Snack stays connected for about 20 seconds, then disconnects properly. It
  reconnects and catches up when it is opened again.
- Passwords are in the Keychain, on this device only. History and settings are in the app's folder
  and part of device backups. Images are in the cache folder, at most 200 MB.
- Messages over 60 lines are cut and open in full in a sheet.

## Limits

- No alerts while the app is not running, see below.
- Images can be viewed and shared, not sent. Snack cannot upload files on the desktop either.
- One window on iPad.
- English only. Not prepared for the App Store (no privacy manifest, no store pages).

## What push would need

iOS suspends the app, so only Apple's push service can wake it:

- a paid developer account, the push entitlement and an APNs key
- a server that gets events from the XMPP server (XEP-0357) and sends them to Apple. It must know
  the device token, and should send no message text
- an XMPP server with XEP-0357 (Prosody `mod_cloud_notify`, ejabberd `mod_push`)
- XEP-0357 in the engine: register the token after login, disable it at logout
- better, a notification extension that fetches the message, with the history in a shared app group
