# The engine for phone apps

`src/mobile/` runs Snack's engine without a window and offers it through a C interface,
[`include/snack.h`](../include/snack.h). The iOS app (`ios/`) is the first client. Nothing in the
interface belongs to iOS; an Android app can use it through JNI.

**Android has never been compiled or run.** What a port needs is at the end.

Build it with `--no-default-features --features mobile`. The features `desktop` (default) and
`mobile` exclude each other. `mobile` leaves out iced's widgets, renderer, wgpu and winit.

## Functions

| Function | Use |
|---|---|
| `snack_abi_version` | Compare with `SNACK_ABI_VERSION` first. |
| `snack_start` | Starts the engine with a configuration and a callback. One per process. |
| `snack_send` | Queues an action. |
| `snack_reply` | Answers a request event. |
| `snack_stop` | Asks the engine to save and disconnect. The `stopped` event follows. |
| `snack_free` | Stops if needed, waits, frees. No callback comes afterwards. |
| `snack_bytes_free` | Frees the error message of `snack_start`. |

Configuration: `{"data_dir": "/…", "cache_dir": "/…", "log": "info"}`. Both paths are absolute;
missing folders are created. `log` takes `RUST_LOG`-style filters.

### Threads

- The engine has its own thread. All functions can be called from any thread, and return at once,
  except `snack_free`.
- The callback runs on the engine's thread or another one, also several at a time, and before
  `snack_start` has returned. State events (1 to 7 and 11) come in order from one thread. Do little
  in it: hand the data to the app's main thread.
- `snack_send`, `snack_reply` and `snack_stop` are allowed in the callback. `snack_free` is not: it
  waits for running callbacks. On the engine's thread it is refused, elsewhere it would hang.
- `snack_free` can take some seconds. Do not call it on the main thread, and do not hold a lock
  that the callback needs. No other call may use the engine during or after it. Requests should
  still be answered until `stopped`; an unanswered secret request waits 30 seconds.

### Memory

- Data passed in is copied before the function returns. Data in the callback is valid only during
  the call.
- The error of `snack_start` is the only memory the app must free.
- `context` must stay valid until `snack_free` returns.
- A Rust panic never crosses the interface. On the engine's thread it ends the engine with
  `stopped` and an error.

### Versions

The number rises only when an old app would misunderstand the engine. New events, actions and fields
can appear without that, so ignore what you do not know.

## Encoding

JSON in UTF-8, always one object. Times are milliseconds since 1970. Text positions and lengths count
UTF-16 units, as Swift and Java do. `jid` is an address. `color` is an index into the eight avatar
colors of `src/ui/style.rs`.

`view` counts the conversations opened. Events and actions about the open conversation carry it, and
actions for an earlier one are ignored.

A `button` is `{"title", "action"}`. Send the action back as it is.

## Events

An event is sent when its content changes, at most every 16 ms, and not in the background.

| No. | Event | Content |
|---|---|---|
| 1 | session | `phase` (`login`, `connecting`, `connected`, `closing`), `jid`, `name`, `initials`, `color`, `reconnecting`, `login`, `join` (`joining`, `error`), `notices` (`id`, `text`, `danger`, `buttons`) |
| 2 | sidebar | `server`, `unread`, `groups` (`id`, `title`, `kind`: `rooms`, `chats`, `earlier`; `rows`: `jid`, `title`, `kind`: `room`, `pending`, `chat`, `earlier`; `unread`, `active`, `initials`, `color`, and `detail`, `failed` or `time`) |
| 3 | conversation | `view`, `kind` (`none`, `room`, `chat`), `title`, `detail` (the topic or address), and unless `none`: `jid`, `notices`, `initials`, `color`, `placeholder`, `members` |
| 4 | transcript | see below |
| 5 | members | `view`, `members` (`name`, `initials`, `color`, `presence`: `online`, `away`, `busy`; `detail`, `me`, `jid` or null) |
| 6 | composer | `view`, `seq`, `text`, `cursor` |
| 7 | find | `open`, and if so `query`, `all`, `result`, `count`, `error` |
| 8 | notify | `conversation`, `title`, `body`: show an alert |
| 9 | open_url | `url` |
| 10 | copy | `text`: put it on the clipboard |
| 11 | scroll | `view`, `to`: `bottom`, or `row` with `row` (a key) and `token`; answer the latter with `found` |
| 12 | log | `level` (1 error to 5 trace), `target`, `text`. Can name people and rooms |
| 13 | stopped | `error` or null. The last event |

`login` has `jid`, `remember`, `blocked` (the settings cannot be read, so no login yet), `unlocking`
(the saved password is being read), `saved`, `error`, `retype` (the password was refused),
`messages` and `buttons`.

### Transcript

`{"view", "base", "revision", "count", "segments"}`. Segments make the new list of `count` rows from
the one with revision `base`: `[start, count]` copies old rows, `{"rows": […]}` holds new ones. Base 0
starts from nothing. If `base` is not the revision you have, send `resync`.

Rows have a unique key `k` and a type `t`:

| `t` | Content |
|---|---|
| `message` | `id`, `head` (starts a group: show avatar, name and time), `from`, `service` (from the room itself), `me`, `initials`, `color`, `time`, `body`, `links` and `mentions` (`[start, length]`), `mention`, `images` (`url`, `path`, `width`, `height`), `badge` (such as "sending…"), `failed`, `hit` (0, 1 found, 2 current) |
| `event` | `time`, `text`: who came or went |
| `day` | `time` |
| `new`, `history` | `text`: a divider |
| `older` | More messages are being loaded |

Image files are the originals: scale them down, and turn them by their EXIF orientation.

### Requests

Answer each with `snack_reply` and its `request` number.

| No. | Request | Content | Answer |
|---|---|---|---|
| 20 | secret_get | `service`, `user` | the secret, or status 1 if there is none |
| 21 | secret_set | `service`, `user`, `secret` | empty |
| 22 | secret_delete | `service`, `user` | empty, or status 1 |
| 23 | lookup_srv | `name` | a list of `host`, `port`, `priority`, `weight`; status 2 if nobody answered |

With status 2 the data can be a message for the user.

## Actions

`{"a": name, …}`

| Actions | Fields |
|---|---|
| `login` | `jid`, `password`, `remember` |
| `cancel_login`, `saved_login`, `forget_login`, `disconnect`, `reconnect` | |
| `retry_cleanup`, `retry_config`, `recover_config`, `save`, `clean` | only from buttons |
| `select`, `reopen`, `start_chat`, `retry_join` | `jid` |
| `close` | `jid`: leaves a room, drops one that could not be joined, closes a chat |
| `member_chat` | `view`, `name`, `jid` |
| `join` | `jid`, `save` (join at every login) |
| `dismiss_join` | |
| `compose`, `send` | a draft: `view`, `seq`, `text`, `cursor` |
| `complete` | a draft, `backward` |
| `quote` | a draft, `id` of the message |
| `copy_rejected`, `discard_rejected` | `token`; only from buttons |
| `scrolled` | `view`, `bottom`, `top`: whether the end, or the start, is near |
| `found` | `token`, `bottom` |
| `find_open`, `find_close`, `find_next`, `find_previous` | |
| `find` | `query` |
| `find_all` | `all` |
| `image_missing` | `url`: its file is gone |
| `covered` | `covered`: a panel hides the messages, so new ones are unread |
| `background`, `pause` | |
| `foreground` | `away_ms` |
| `network`, `time_zone`, `low_memory`, `resync` | |

### Drafts

The engine keeps the drafts. Send `compose` after every change, with a higher `seq` each time. Apply a
`composer` event if its `view` is new or its `seq` is the latest you sent; otherwise something was
typed since. After `send`, wait for it before accepting more text.

### Life in the background

Send `background` when the app leaves the screen: the engine saves, stops publishing and alerts for
new messages. Send `pause` shortly before the system stops the app: it disconnects and stays offline.
`foreground` connects again, or checks the connection after a short absence. `network` checks it after
a change of network.

## Porting to Android

What fits already: the engine and the interface know no Apple types, and everything the system
decides comes from the app. Texts, grouping and colors are in Rust. Row deltas, drafts and requests
work the same way in Kotlin.

What is needed:

- The NDK, `rustup target add aarch64-linux-android` (and others), and a `cdylib`:
  `cargo rustc --lib --no-default-features --features mobile --crate-type cdylib --target …`
- A thin JNI layer in C or Kotlin: attach the calling thread to the JVM in the callback, copy bytes
  to a `byte[]`, post to the main looper. Let new threads detach.
- Keystore-backed storage for the secret requests.
- `DnsResolver.rawQuery` (API 29) for `lookup_srv`. Status 2 falls back to the domain on port 5222.
- `filesDir` and `cacheDir`; intents for links; notification channels.
- `ConnectivityManager` for `network`; a foreground service to stay connected, or push.
- `onTrimMemory` for `low_memory`; `ACTION_TIMEZONE_CHANGED` for `time_zone`.

To check, because it was only read:

- `cfg(unix)` includes Android. In the shared code that is file permissions, folder syncing and
  `localtime_r`. Desktop code (`secret-tool`, `xdg-open`, D-Bus, wgpu) depends on the `desktop`
  feature.
- `build.rs` compiles SQLite with `cc`, which needs the NDK's clang (`cargo-ndk` or `CC_…`).
- bionic reads the time zone from a system property, and `tzset` after a change may need it.
- Shared files are flushed with `fsync`; `F_FULLFSYNC` is for Apple systems only.
- ring and tokio support Android; the versions used here were not tried.
