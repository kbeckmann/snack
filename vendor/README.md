# Vendored code

Third-party code built from this folder instead of crates.io.

Rules:

- Each crate is imported unmodified, in its own commit.
- Changes come in later commits, one per fix. Commit messages name the source.
- `Cargo.toml` points at the copy (`[patch.crates-io]` or a path), in a separate commit.

To update a crate: import the new release unmodified, then replay its patch commits.
Drop patches that upstream now has.

A crate we change gets a `+patched` version (e.g. `0.14.0+patched`), so `Cargo.lock`
and `cargo tree` show it is not the published release. `+` is build metadata: it still
matches `^0.14.0`. A `-patched` pre-release would not, and Cargo would use crates.io.

## Crates

| Folder | Version | Why | SHA-256 of the release archive |
|---|---|---|---|
| `iced_winit/` | 0.14.1+patched | Our patches and backports | `7589888c8e951899cc688247a69933bb7a0511f0b4b2e122ac3fcd5dacb37f72` |
| `iced_graphics/` | 0.14.0+patched | Our patches and backports | `234ca1c2cec4155055f68fa5fad1b5242c496ac8238d80a259bca382fb44a102` |
| `iced_runtime/` | 0.14.0+patched | Backports | `d1889b819ce4c06674183242e336c8d49465665441396914dc07cc86f44fa8d4` |
| `iced_wgpu/` | 0.14.0+patched | Our patches and backports | `ff144a999b0ca0f8a10257934500060240825c42e950ec0ebee9c8ae30561c13` |
| `lilt/` | 0.8.1+patched | Small; iced animations | `f67562e5eff6b20553fa9be1c503356768420994e28f67e3eafe6f41910e57ad` |
| `cryoglyph/` | 0.1.0 | Small; iced text atlas | `08bc795bdbccdbd461736fb163930a009da6597b226d6f6fce33e7a8eb6ec519` |
| `window_clipboard/` | 0.5.1 | Small; clipboard | `d5654226305eaf2dde8853fb482861d28e5dcecbbd40cb88e8393d94bb80d733` |
| `clipboard_macos/` | 0.1.1 | Small; clipboard | `9b7f4aaa047ba3c3630b080bb9860894732ff23e2aee290a418909aa6d5df38f` |
| `clipboard_wayland/` | 0.2.2 | Small; clipboard | `003f886bc4e2987729d10c1db3424e7f80809f3fc22dbc16c685738887cb37b8` |
| `clipboard_x11/` | 0.4.3+patched | Small; clipboard | `bd63e33452ffdafd39924c4f05a5dd1e94db646c779c6bd59148a3d95fff5ad4` |
| `block/` | 0.1.6+patched | Fix for future Rust | `0d8c1fef690941d3e7788d328517591fecc684c084084702d6ff1641e993699a` |
| `basic-toml/` | 0.1.10+patched | Small; settings format | `ba62675e8242a4c4e806d12f11d136e626e6c8361d6b829310732241652a178a` |
| `libxmpp/` | 0.3.1+patched | Our XMPP extensions | `100116e3e79e0271951bd710c6301e0408c4d67ea206ca82b81ac077b208a9c8` |
| `sqlite/` | SQLite 3.54.1 | Database, built by `build.rs` | see below |

Hashes are of the crates.io release archives. Licenses are kept in each folder; the iced crates are
MIT (see the iced repository), `block` is MIT (its `Cargo.toml`; no license file).

iced sources: 0.14.1 is iced commit `38237dd294da`, the 0.14.0 crates are `3997291f318a`.

## Upstream backports

Fixes from iced's development branch (0.15), taken early. Each names the iced pull request
and its upstream commit.

| Crate | Fix | Upstream |
|---|---|---|
| iced_runtime | Input after a closing overlay is no longer dropped | #3460, `9a6009ef914e` |
| iced_winit | Failing GPU surface no longer spins the CPU | #3478, `0e911834a42a` |
| iced_winit | Outdated UI is rebuilt during redraw | #3444, `8d1955dc1092` |
| iced_graphics | No crash when the caret line has no layout | #3491, `a3395464373b` |
| iced_wgpu | Never pick 10-bit or half-float surface formats | `ed36c6e107bb`; #3508, `3cbdacc3b084` |
| iced_wgpu | Use the GPU's real texture size limit | #3350, `e22dcf7f44fe` |

Adapted to 0.14:

- #3460: its test uses the 0.14 API. It fails without the fix.
- #3478: 0.14 has no `Occluded` error, so that part is left out.
- #3491: 0.14's `Editor` trait cannot return "no selection"; the caret goes to the origin for that frame.

## Our patches

iced_winit:

- `src/gestures.rs`, `src/conversion.rs`: pass trackpad pinches and scroll phases to Snack
  (`iced_winit::gestures`), for pinch-to-zoom and rubber-band scrolling.
- `src/lib.rs`: frame pacing log. `SNACK_FRAME_LOG=1` writes one line per frame to
  `~/Library/Logs/snack-energy/frames-<pid>.log`.
- `src/lib.rs`: `try_recv` instead of the deprecated `try_next`.
- `src/perf.rs`, `src/lib.rs`: performance counters. `SNACK_PERF=1` logs one line per second (target
  `snack::perf`, also `~/Library/Logs/snack-energy/perf-<pid>.log`): animation fps over the animation's
  own duration and missed refreshes, per-frame work (prep/draw/submit) apart from the wait for vsync,
  input-to-frame latency, app update and view time, main-thread work share, wakeups, CPU and memory.
  Field meanings are in the file's header.
- `src/activation.rs`, `src/lib.rs`: window activation log, to find slow Cmd-Tab. Target `snack::activation`:
  focus and occlusion changes, first redraw and first frame after focus (debug); main-thread stalls and
  drawable waits of 50 ms or more (warn).
- `src/lib.rs`, `src/window.rs`: no drawing while the window is covered (`Occluded`); one redraw when it
  shows again. A covered window's frames are never shown, so getting the next drawable blocked for 1 s.
  After losing focus, frames wait up to 150 ms until macOS reports whether the window is covered.

iced_graphics:

- `src/compositor.rs`: `compositor::timing`, where the compositor notes when it got a surface texture,
  for the performance counters.
- `src/layer.rs`: a nested clip is intersected with its parent. The transcript's rubber band drew outside its box.
- `src/text/editor.rs`:
  - The composer's height counts every line, so it no longer shrinks while scrolling.
  - Scrolling stops when the last line reaches the bottom.
  - A caret at a line end after typing gets the right affinity, so Up no longer jumps to the start.
  - Up and Down move one visual row and keep the caret's x, like native text views. Randomized tests in the same file.
- `src/image.rs`: photo rotation comes from `image`'s own EXIF support, replacing `kamadak-exif`.

iced_wgpu:

- `src/window/compositor.rs`: note when `present` got its surface texture (`compositor::timing`), so the
  performance counters can tell the wait for vsync apart from rendering work.
- `src/window/compositor.rs`: three drawables instead of two (`desired_maximum_frame_latency: 2`), so a frame
  presented as the window gets covered cannot stall the next one for 1 s.
- `src/image/cache.rs`: upload buffers are freed after each image instead of kept for good. A few photos left 200 MB.
- `src/image/raster.rs`: images over 2 megapixels are freed as soon as they are no longer drawn, not when the
  next image loads.

Small crates, to build without warnings:

- lilt: compare custom easing functions with `std::ptr::fn_addr_eq`.
- clipboard_x11: `u32::MAX` instead of `std::u32::MAX`.
- basic-toml: no deprecated `std::f64` constants; explicit `Cow<'_, str>`.
- block: `Class` is an opaque struct, not an empty enum (rust-lang/rust#74840); `extern` items name the `"C"` ABI.

## SQLite

`sqlite/` is the SQLite 3.54.1 amalgamation (`sqlite3.c`, `sqlite3.h`), unmodified. Copied
from `libsqlite3-sys` 0.40.0, which Snack used before. `build.rs` compiles it;
`src/sqlite.rs` binds it.

- Source id: `2026-10-16 14:45:20 555e07ef33f69a0957d24d8e555b702464a131d6f1607f4c3c1e4551e8e6ca76`
- SHA-256: `sqlite3.c` `0c657666d819f261cc4007526ad57e1669de9949df7a8ea847aa284a2bf0ee52`, `sqlite3.h` `d6c84557261893439b341d2e6c35187ae3ea24fbfd843ad94616f72d89242b8c`
- License: public domain.

## libxmpp

libxmpp 0.3.1, imported unmodified from crates.io
(source: https://github.com/mikaelsahlstrom/libxmpp/tree/4415bd9e1bd0cea801257604aa62eb932661afd2).
Its manifests, lockfile, docs and tests are kept, so it can be compared with the release.

Test it on its own:

```sh
cargo test --manifest-path vendor/libxmpp/Cargo.toml --locked --target-dir target/libxmpp
```

Our changes:

- XEP-0313 archive queries and RSM paging. Archive results count toward XEP-0198.
- XEP-0359 stanza ids on room and direct messages, for archive deduplication.
- Hashing (SHA-1/256/512, HMAC) and random bytes from `ring`, instead of `sha1`, `sha2`, `hmac` and `getrandom`.
- No dead-code warnings.
- quick-xml 0.41 (the version Wayland's build also uses). Attribute values use `normalized_value`, which follows the XML 1.0 rule for line breaks and tabs.
- `set_srv_lookup`: the application can answer the SRV lookup, for phones, which do not list their nameservers.
- Many fixes: XML framing and namespaces, TLS/SASL and binding checks, stream errors,
  IQ replies, room lifecycle, discovery replies, stream-management acks.
- Sends can wait for a stream ack, or a server ping when acks are not supported. The ping
  only shows the connection works, not that the message arrived.

The public API grows: message events carry stanza and origin ids; there are new events,
errors and room/send APIs. Code that matches on these enums may need changes.

### TLS expiry policy

Snack accepts an expired server certificate if it would be valid at its expiry time: full
chain, hostname and handshake checks still run, and each acceptance logs a warning. This is
in its own commit, so it can be left out where strict expiry checks are needed.
