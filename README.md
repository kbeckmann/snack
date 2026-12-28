# Snack

Desktop XMPP client, built with iced and libxmpp.

## Features

- Login with SRV discovery, STARTTLS, SASL, saved credentials, auto-reconnect.
- Rooms, direct messages, nick completion, desktop notifications.
- Searchable history per account; local and server archive (XEP-0313) paging, offline catch-up.
- Deduplication by stanza id (XEP-0359), with a content/time fallback.
- Drafts per conversation, kept across restarts.
- Outgoing queue, replayed after reconnects and restarts.
- Composer undo/redo; text selection across messages; whole-message copy.
- Inline image previews and a full-window viewer.
- macOS app bundle and Dock icon.
- Native iOS and Android apps on the same engine, new and not tried much yet.

## Install

Take a file from the repository's **Releases** page, or build it yourself:

| System | File | From source |
| --- | --- | --- |
| Linux x86_64, ARM64 | `snack-linux-x86_64`, `snack-linux-aarch64` | [Building](#building-and-testing) |
| Windows x86_64 | `snack-windows-x86_64.exe` | [Building](#building-and-testing) |
| macOS | none | [Building](#building-and-testing), then `scripts/pack-macos-app.sh` |
| Android 11+, 64-bit ARM | `snack-android-arm64.apk` | [Sign it yourself](android/README.md#sign-it-yourself) |
| iOS 17+ | `snack-ios-unsigned.ipa` | [Sign it yourself](ios/README.md#sign-it-yourself) |

- Linux: `chmod +x` the file, then run it.
- Android: open the APK on the phone and allow the source. You can also replace its signature with
  your own.
- iOS: Apple only lets signed apps in, so the file does not install as it is. The easiest way is to
  build it in Xcode with a free Apple ID. The file is added some time after a release is out.

A name with `-testkey` means the APK was signed with a key made for that build only: remove the
installed Snack first, which deletes its history and login.

## Keyboard and selection

Use Cmd on macOS and Ctrl on other platforms for the primary shortcuts.

| Action | Shortcut or gesture |
| --- | --- |
| Send | Enter |
| Insert newline | Shift-Enter or Alt-Enter (also Ctrl-Enter on macOS) |
| Undo / redo input | Cmd/Ctrl-Z / Cmd/Ctrl-Shift-Z (also Ctrl-Y on Windows and Linux) |
| Find in the current conversation | Cmd/Ctrl-F from any focused widget |
| Search all open conversations | Enable **All rooms** in the find bar |
| Next / previous find match | Enter / Shift-Enter in the find bar |
| Previous / next conversation | Alt-Up / Alt-Down |
| Close a direct conversation | Cmd/Ctrl-W, from the composer or the transcript; rooms are only left with their **Leave** button |
| Return to typing from the transcript | Tab |
| Select part of one or more messages | Drag through message bodies |
| Select whole messages | Cmd/Ctrl-click a message to show its checked checkbox; then use checkboxes and Shift-click to adjust the range |
| Quote a message in the composer | Double-click its body, timestamp, or nickname |
| Copy selected messages or text | Cmd/Ctrl-C; whole-message copies include timestamp and nickname and exit selection mode |
| Clear selection or close find | Escape |
| Open a URL | Click it; dragging across it selects text instead |

### Editing in the composer

The composer follows each platform's text-field shortcuts. Alt-Up/Down switch conversations.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Move / select by word | Alt-Left/Right (+Shift) | Ctrl-Left/Right (+Shift) |
| Line start / end | Cmd-Left/Right (+Shift) | Home / End (+Shift) |
| Start / end of the message | Cmd-Up/Down (+Shift) | Ctrl-Home/End (+Shift) |
| Extend the selection to a point | Shift-click | Shift-click |
| Select to start / end | Shift-Up on the first line, Shift-Down on the last, Shift-Home/End | Ctrl-Shift-Home/End |
| Paragraph | Alt-Shift-Up/Down selects | Ctrl-Up/Down (+Shift) |
| Delete word | Alt-Backspace / Alt-Delete | Ctrl-Backspace / Ctrl-Delete |
| Delete to line start | Cmd-Backspace | Shift-Home, then Backspace |
| Clipboard | Cmd-X/C/V | Ctrl-X/C/V, Shift-Delete, Ctrl-Insert, Shift-Insert |

On macOS, Home/End and Page Up/Down scroll without moving the caret.

## Terminal interface

`snack --tui` runs Snack in the terminal, without a window, GPU or display server. It uses the same profile, history, drafts and queue as the window, so only one of the two can run at a time.

| Action | Key |
| --- | --- |
| List and run any action: switch, join, leave, message a member, disconnect… | Ctrl-K, then type part of its name |
| Send / insert newline | Enter / Alt-Enter (Shift-Enter where the terminal reports it) |
| Complete a nickname | Tab / Shift-Tab |
| Bring back an earlier message to send again / forward | Up / Down |
| Previous / next conversation | Alt-Up / Alt-Down |
| Join a room | Ctrl-N |
| Find; previous / next match; all rooms | Ctrl-F; Up / Down; Tab |
| Scroll; back to the newest message | Mouse wheel or Page Up / Page Down; Escape |
| Browse messages | Ctrl-P, then Up/Down, Space selects, C copies, R quotes, O opens a link, V views an image, Escape leaves |
| Delete word / to line start; undo / redo | Ctrl-W / Ctrl-U; Ctrl-Z / Ctrl-Y |
| Redraw / quit | Ctrl-L / Ctrl-Q or Ctrl-C |

- Ctrl-W deletes a word here. Close a direct conversation with the `[x]` by its name, or from the top of the Ctrl-K list.
- Images show below their message, sharp in Ghostty and kitty, else as colored blocks where the terminal has 24-bit color (`COLORTERM=truecolor`). In tmux, sharp images need `set -g allow-passthrough on`. V in browse mode shows one full size. GIFs stay still. As in the window, the linked server sees your IP address; `NO_COLOR=1` turns images and colors off.
- Desktop notifications need a terminal that reports focus. In tmux: `set -g focus-events on`.
- Click a conversation to open it, a name to message that person, a link or image to open it, `[«]` and `[»]` to show or hide the side lists, and the bottom line for all actions.
- Drag over text to copy it, or over several messages to copy them whole. Double-click copies one message. Hold Shift to select as the terminal does. In tmux, the mouse needs `set -g mouse on`.
- Copying uses the terminal's clipboard (OSC 52), in tmux through `tmux load-buffer -w`.
- Log lines are dropped unless stderr is redirected: `snack --tui 2>snack.log`.
- On Windows it opens its own console window. This is type-checked but has not been run.

## Image previews

- For each `http(s)` link in a shown message, Snack sends a HEAD request (at most three at a time).
- PNG, JPEG, GIF, WebP and BMP up to 25 MB are downloaded and shown as a thumbnail. The link stays in the text.
- Click a thumbnail to view it full-window. Click outside, press Esc or use ✕ to close.
- Cache: the platform cache folder (`~/Library/Caches/org.snack.snack/images` on macOS).
- The linked server sees your IP address.

## Storage

- One instance per profile. Starting Snack again focuses the running window. An OS lock guards the shared data and is released on exit or crash.
- History: SQLite in the app-data folder. Drafts: the config folder, saved on switch and close.
- Upgrades migrate history without changing message ids.
- Open direct chats come back after a restart. Closing one moves it to **Earlier** in the sidebar; clicking it, or a new message, reopens it.
- If saving fails on close, the window stays open with retry buttons. **Close without saving** may lose unsaved updates; queued messages survive.
- If settings cannot be read, login pauses and the file is not overwritten. Fix it and **Retry loading settings**, or **Back up settings and start fresh**.

## Passwords

- macOS: encrypted with a Secure Enclave key, unlocked with Touch ID (or the Mac password). Works only on that Mac. A password from an older version's keychain item is moved on first use.
- Linux: Secret Service through `secret-tool` (libsecret).
- Windows: Credential Manager.
- Removing auto-login saves the setting first, then deletes the password. If the keyring is locked, **Retry password cleanup** appears, and the cleanup is kept across restarts.
- If the keyring cannot be read at startup, use **Retry saved login** or type the password.

## Sending

- Messages are written to a local queue (synced to disk) before sending.
- Rooms replay the queue after joining, direct messages after connecting.
- A message leaves the queue only after the server acks it (XEP-0198), or after a ping round trip on servers without acks. The ping only shows the connection works.
- Neither proves the recipient got it. A lost ack can cause a duplicate send; stanza ids help deduplicate.
- Server errors mark a message as rejected.
- Without local storage, online sends still work but are not retried; offline sends keep the text in the composer.

## Notifications

- Shown only while the window is not focused, with short plain-text previews. A busy notification service can drop some; messages are never delayed by it.
- macOS: sent as Snack when run as `snack.app` (or once one has been opened), otherwise as the launching app, e.g. Terminal. Turn on **Allow notifications** for it in System Settings → Notifications.
- Linux: `notify-send`; `gdbus` checks whether the server renders markup.
- Windows: PowerShell toasts.

## TLS policy

Snack accepts an expired server certificate if it would be valid at its expiry time. Chain,
hostname and handshake checks still run, and each acceptance logs a warning. See
[vendor/README.md](vendor/README.md).

## Dependencies

- Only foundational, widely used crates: iced, tokio, rustls and ring, image, serde, chrono.
- SQLite is built from `vendor/sqlite`. Small helpers are our own code.
- Some crates are vendored, with our patches and fixes backported from iced 0.15.
- [docs/dependencies.md](docs/dependencies.md): every package and why it is there.
- [vendor/README.md](vendor/README.md): vendored code, upstream backports, our patches.
- [docs/compile-times.md](docs/compile-times.md): build time per package.

## Building and testing

Rust 1.89 or newer.

```sh
cargo test --locked
cargo test --manifest-path vendor/libxmpp/Cargo.toml --locked --target-dir target/libxmpp
cargo build --release --locked
```

- Tests need no XMPP account and never touch your saved data.
- Linux and Windows type-check from macOS: `rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-msvc`, then `sh scripts/check-other-targets.sh`.
- Debug builds optimize dependencies but not Snack, so it stays debuggable.

Package for macOS:

```sh
bash scripts/pack-macos-app.sh
open snack.app
```

Icons and their scripts are in `icon/`.

The iOS app is in `ios/`; see [ios/README.md](ios/README.md). It runs the same engine through a
C interface ([docs/mobile.md](docs/mobile.md)). `sh scripts/check-mobile.sh` and `sh ios/test.sh`
test it on a Mac.

The Android app is in `android/` and uses the same interface; see
[android/README.md](android/README.md). `sh android/test.sh` tests it on a Mac.

`SNACK_PROFILE_DIR=<folder>` keeps settings, history, drafts and the lock in that folder, e.g. to run a second build next to your normal one.

## Measuring energy use

`scripts/measure-energy.py` reads macOS's per-process energy, CPU and wakeup counters (no root needed). Run two builds at once, each with its own profile, so they see the same traffic:

```sh
SNACK_PROFILE_DIR=/tmp/snack-b ./target/release/snack &
scripts/measure-energy.py -d 600 old=<pid> new=<pid>
```

It prints power (mW), CPU time, wakeups per second and memory; `--csv` keeps every sample. `scripts/catch-cpu-bursts.sh` captures a `sample` profile when Snack's CPU use passes a threshold.

## Profiling

- `SNACK_PERF=1`: one line per second with fps, frame work, input latency, CPU and memory. Fields are explained in `vendor/iced_winit/src/perf.rs`.
- `RUST_LOG=snack::activation=debug`: window focus timeline. Warns when the main thread blocks 50 ms or more.
- `scripts/profile-activation.sh [seconds]`: samples a running Snack every 1 ms, then writes flamegraphs (main thread, all threads) and lists the busiest and the blocked stacks. Build with `cargo build --profile profiling` for readable stacks.

## License

MIT, see [LICENSE](LICENSE). Vendored code keeps its own licenses; see [vendor/README.md](vendor/README.md).
