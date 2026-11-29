# Vendored dependencies

`iced_winit/` is the complete, unmodified contents of the published `iced_winit` 0.14.1 crate, used through `[patch.crates-io]`. Subsequent commits carry Snack's fixes separately.

- Release: https://crates.io/crates/iced_winit/0.14.1
- Source: https://github.com/iced-rs/iced/tree/38237dd294da3256c2ac4d3f8288fc73956c91e0/winit
- Archive SHA-256: `7589888c8e951899cc688247a69933bb7a0511f0b4b2e122ac3fcd5dacb37f72`
- License: MIT (see the iced repository).

Local changes:

- `src/gestures.rs`, `src/conversion.rs`: trackpad pinch steps and the phase of each scroll event, which iced's events drop, are passed to Snack through `iced_winit::gestures` for pinch-to-zoom and rubber-band scrolling.
- `src/lib.rs`: opt-in frame pacing log. With `SNACK_FRAME_LOG=1` (e.g. `open --env SNACK_FRAME_LOG=1 snack.app`), each presented frame appends `<start ms> <interval ms> <redraw ms> <present ms> <width> <height>` to `~/Library/Logs/snack-energy/frames-<pid>.log`.
- `src/lib.rs`: the event loop polls its channels with `try_recv` instead of the deprecated `try_next`; a closed channel still ends the loop.
- `src/lib.rs`, `src/window.rs`: a surface that keeps failing to present (lost, outdated or other errors) is recovered at most once a second, without requesting redraws in between, instead of redrawing every window on every frame. Backport of iced-rs/iced#3478 (upstream 0e911834a42a), adapted to 0.14's error variants.
- `src/lib.rs`: a redraw that leaves the interface outdated (widgets invalidated without a message) rebuilds it before drawing again. Backport of iced-rs/iced#3444 (upstream 8d1955dc1092).

`iced_runtime/` is the complete, unmodified contents of the published `iced_runtime` 0.14.0 crate, used through `[patch.crates-io]` to carry fixes backported from iced's development branch. Subsequent commits carry them separately.

- Release: https://crates.io/crates/iced_runtime/0.14.0
- Source: https://github.com/iced-rs/iced/tree/3997291f318a8bc06fa522f5579836fb3feb94df/runtime
- Archive SHA-256: `d1889b819ce4c06674183242e336c8d49465665441396914dc07cc86f44fa8d4`
- License: MIT (see the iced repository).

Backported fixes:

- `src/user_interface.rs`: events after an overlay disappears mid-batch reach the widgets underneath instead of being dropped. iced-rs/iced#3460 (upstream 9a6009ef914e), with its regression test adapted to the 0.14 API.
`iced_wgpu/` is the complete, unmodified contents of the published `iced_wgpu` 0.14.0 crate, used through `[patch.crates-io]` to carry fixes backported from iced's development branch. Subsequent commits carry them separately.

- Release: https://crates.io/crates/iced_wgpu/0.14.0
- Source: https://github.com/iced-rs/iced/tree/3997291f318a8bc06fa522f5579836fb3feb94df/wgpu
- Archive SHA-256: `ff144a999b0ca0f8a10257934500060240825c42e950ec0ebee9c8ae30561c13`
- License: MIT (see the iced repository).

Backported fixes:

- `src/window/compositor.rs`: 10-bit and half-float surface formats (`Rgb10a2Unorm`, `Rgb10a2Uint`, `Rgba16Float`) are never selected. Backport of upstream ed36c6e107bb and iced-rs/iced#3508 (upstream 3cbdacc3b084).
- `src/window/compositor.rs`: the device is requested with the adapter's own texture size limits, so windows larger than 8192 physical pixels work. Backport of iced-rs/iced#3350 (upstream e22dcf7f44fe).
`iced_graphics/` is the complete contents of the published `iced_graphics` 0.14.0 crate, used through `[patch.crates-io]`, with these local changes:

- Release: https://crates.io/crates/iced_graphics/0.14.0
- Archive SHA-256: `234ca1c2cec4155055f68fa5fad1b5242c496ac8238d80a259bca382fb44a102`
- License: MIT (see the iced repository).
- `src/layer.rs`: a nested clipping region is intersected with its parent's. Without this, a scrollable drawn with a translation (the transcript's rubber band) clips to its own translated bounds and draws outside its container.
- `src/text/editor.rs`: `min_bounds` measures every line, not only the lines from the scroll position down. Otherwise the shrink-sized composer got smaller as it scrolled.
- `src/text/editor.rs`: scrolling stops when the last line reaches the bottom. cosmic-text scrolls on until the last line is at the top, so text that fits could scroll out of view.
- `src/text/editor.rs`: before a caret motion, a caret at a line end that typing left with `Affinity::After` gets `Affinity::Before`. cosmic-text found no visual row for it and Up jumped to the start.
- `src/text/editor.rs`: Up and Down move one visual row and keep the caret's x on screen, aiming for the same x across shorter rows, as native text views do. cosmic-text kept a glyph count, so the caret drifted sideways. Every line is laid out, not only the visible ones, so the height and scroll range count all rows. Randomized tests are in the same file.
- `src/text/editor.rs`: a caret on a line without a layout (outside the viewport after a resize) no longer panics. Backport of iced-rs/iced#3491 (upstream a3395464373b), adapted: 0.14's `Editor` trait cannot report no selection, so the caret is placed at the origin and not cached.
- `src/image.rs`, `Cargo.toml`: images are turned upright from the decoder's own EXIF orientation (`image` 0.25), which replaces the `kamadak-exif` dependency.

`basic-toml/` is the complete contents of the published `basic-toml` 0.1.10 crate (Snack's settings file format), used as a path dependency, with one local change: `src/de.rs` and `src/tokens.rs` no longer use the deprecated `std::f64` module constants or an elided `Cow` lifetime, which current Rust warns about.

- Release: https://crates.io/crates/basic-toml/0.1.10
- Archive SHA-256: `ba62675e8242a4c4e806d12f11d136e626e6c8361d6b829310732241652a178a`
- License: MIT or Apache-2.0; retained in `basic-toml/LICENSE-MIT` and `basic-toml/LICENSE-APACHE`.

These small crates inside iced are complete, unmodified copies of their published releases, used through `[patch.crates-io]` so Snack builds them from reviewed sources. Archive SHA-256 values match `Cargo.lock`; each keeps its license file. Local changes, to build without warnings: `lilt/src/animated.rs` compares custom easing functions with `std::ptr::fn_addr_eq` instead of a derived `==` on function pointers; `clipboard_x11/src/lib.rs` uses `u32::MAX` instead of the deprecated `std::u32::MAX`.

| Directory | Release | Archive SHA-256 | License |
|---|---|---|---|
| `lilt/` | lilt 0.8.1 (iced_core animations) | `f67562e5eff6b20553fa9be1c503356768420994e28f67e3eafe6f41910e57ad` | MIT |
| `cryoglyph/` | cryoglyph 0.1.0 (iced_wgpu text) | `08bc795bdbccdbd461736fb163930a009da6597b226d6f6fce33e7a8eb6ec519` | MIT, Apache-2.0 or Zlib |
| `window_clipboard/` | window_clipboard 0.5.1 | `d5654226305eaf2dde8853fb482861d28e5dcecbbd40cb88e8393d94bb80d733` | MIT |
| `clipboard_macos/` | clipboard_macos 0.1.1 | `9b7f4aaa047ba3c3630b080bb9860894732ff23e2aee290a418909aa6d5df38f` | Apache-2.0 |
| `clipboard_wayland/` | clipboard_wayland 0.2.2 | `003f886bc4e2987729d10c1db3424e7f80809f3fc22dbc16c685738887cb37b8` | Apache-2.0 |
| `clipboard_x11/` | clipboard_x11 0.4.3 | `bd63e33452ffdafd39924c4f05a5dd1e94db646c779c6bd59148a3d95fff5ad4` | MIT |

`block/` is the complete contents of the published `block` 0.1.6 crate (Objective-C blocks, used by wgpu's Metal backend through the `metal` crate), used through `[patch.crates-io]`.

- Release: https://crates.io/crates/block/0.1.6
- Archive SHA-256: `0d8c1fef690941d3e7788d328517591fecc684c084084702d6ff1641e993699a`
- License: MIT (declared in its `Cargo.toml`; the release ships no license file).
- `src/lib.rs`: `Class` is an opaque zero-sized `#[repr(C)]` struct instead of an empty enum. Rust is phasing out statics of uninhabited types (rust-lang/rust#74840), which `_NSConcreteStackBlock` was. `extern` blocks and function types also name their ABI (`"C"`, the default) as current Rust asks.

`sqlite/` holds the SQLite 3.54.1 amalgamation (`sqlite3.c`, `sqlite3.h`), unmodified. Snack compiles it in `build.rs` and talks to it through `src/sqlite.rs`. The files are the ones bundled in `libsqlite3-sys` 0.40.0, which Snack used before.

- Release: https://sqlite.org/releaselog/3_54_1.html (source id `2026-10-16 14:45:20 555e07ef33f69a0957d24d8e555b702464a131d6f1607f4c3c1e4551e8e6ca76`)
- SHA-256: `sqlite3.c` `0c657666d819f261cc4007526ad57e1669de9949df7a8ea847aa284a2bf0ee52`, `sqlite3.h` `d6c84557261893439b341d2e6c35187ae3ea24fbfd843ad94616f72d89242b8c`
- License: public domain.

`libxmpp/` is the complete, unmodified contents of the published `libxmpp` 0.3.1 crate at its import commit. Subsequent commits carry Snack's protocol extensions separately.

- Release: https://crates.io/crates/libxmpp/0.3.1
- Source: https://github.com/mikaelsahlstrom/libxmpp/tree/4415bd9e1bd0cea801257604aa62eb932661afd2
- Archive: https://static.crates.io/crates/libxmpp/libxmpp-0.3.1.crate
- Archive SHA-256: `100116e3e79e0271951bd710c6301e0408c4d67ea206ca82b81ac077b208a9c8`
- License: MIT; retained in `libxmpp/LICENSE`.

The packaged Cargo manifests, lockfile, source provenance, documentation, and tests are retained so the import can be compared directly with the release archive. Run library tests with a separate target directory:

```sh
cargo test --manifest-path vendor/libxmpp/Cargo.toml --locked --target-dir target/libxmpp
```

## Local changes

- XEP-0313 archive queries, archive events, and RSM pagination. Archive IQs use the shared counted writer; results and completion stanzas participate in XEP-0198 counters before archive routing.
- XEP-0359 stanza IDs on room and direct messages, selected by the assigning room/account JID for stable archive deduplication.
- SHA-1, SHA-256, SHA-512 and HMAC (SCRAM, entity capabilities, tests) come from `ring`, which rustls already uses, instead of the `sha1`, `sha2` and `hmac` crates.
- Random bytes (SCRAM nonces, DNS query ids, discovery jitter) come from ring's `SystemRandom` instead of the `getrandom` crate.
- Protocol fields that are parsed but only shown in debug output are marked `#[allow(dead_code)]`, and `MucMessage::room_and_nick` is built for tests only, so the crate builds without warnings.

The vendored code also changes XML framing and namespace handling, TLS/SASL and binding validation, server stream-error handling, IQ reply authority and cancellation, room lifecycle management, discovery/capability replies, and stream-management acknowledgement validation. Message sends can wait for a covering stream acknowledgement or a legacy server ping round trip. These changes go beyond the two archive extensions above; compare against the import commit when reviewing or extracting patches.

The `Delay` representation is retained, but the public API is extended: message events carry stanza and origin IDs, additional lifecycle events and error variants are available, and contextual room and confirmed-send APIs are provided. Code that exhaustively matches enums or constructs event variants may require changes. The legacy ping fallback checks connectivity, not recipient delivery or stanza handling.

## TLS expiry policy

Snack retains its expired-server-certificate exception. The verifier repeats full chain and hostname validation at the certificate's expiry boundary and accepts only if that verification succeeds; TLS handshake signatures are still verified. Every accepted expired certificate produces a warning. This policy is kept in its own commit so consumers can omit it when strict current-time certificate validity is required.
