# Dependencies

Every package Snack builds, why it is there, and what could still go. Regenerated on
2026-11-29 from `cargo tree -e normal,build` for each target; download counts and
descriptions are from crates.io.

The rule: depend only on foundational, widely used projects (tokio, rustls/ring,
SQLite, image decoding, iced and its windowing/GPU stack, serde, chrono). Small
helpers are Snack's own code; small or patched crates are vendored in `vendor/`.

## Counts

Distinct packages built per target, Snack itself not counted.

| Target | Before this sweep | Now |
|---|---|---|
| macOS | 184 | 177 |
| Linux | 218 | 212 |
| Windows | 193 | 173 |

The first sweep had already cut macOS from 341 crate versions; see docs/compile-times.md.

Vendored crates are counted (they are packages to Cargo) but are Snack's code to maintain. Those
Snack changes carry `+patched` versions (e.g. `iced_wgpu 0.14.0+patched`); see vendor/README.md.

## Recent changes

- **Android app.** No new crates, and no libraries: the app uses Android's own classes and ships only the Kotlin standard library (Apache 2.0). Google's Android plugin and JetBrains' Kotlin plugin build it; `android/gradle/verification-metadata.xml` pins what they download.
- **iOS app.** No new packages. The `mobile` feature leaves out iced's widgets, renderer, wgpu and winit, and keeps `iced_core`, `iced_futures` and `iced_runtime` for tasks and subscriptions: 86 packages. JSON for the C interface is our own code (`src/mobile/json.rs`). The app uses only Apple's frameworks.
- **Terminal interface.** `snack --tui` adds no packages. Raw mode, keys, signals and colors are our own code (`src/tui/term.rs`), on libc and Microsoft's windows crate, which were already built. Key decoding follows crossterm. unicode-width was already built too.
- **One GPU backend per platform.** iced's `wgpu` feature built Metal, Vulkan, DX12, OpenGL and WebGPU everywhere. With `wgpu-bare`, Snack builds Metal on macOS, DX12 on Windows and Vulkan with an OpenGL fallback on Linux. Windows dropped the Vulkan and OpenGL stacks.
- **SQLite without rusqlite.** The SQLite amalgamation is vendored and compiled by `build.rs` with rusqlite's bundled options; `src/sqlite.rs` (about 500 lines) covers what the history database uses, with rusqlite's behavior. Gone: rusqlite, libsqlite3-sys, fallible-iterator, fallible-streaming-iterator, vcpkg, and pkg-config outside Linux. Checked against a real history database.
- **Random numbers from ring.** Snack and libxmpp no longer use getrandom directly; ring's `SystemRandom` was already there for TLS.
- **iced_winit 0.14.1.** Upstream now has our busy-loop fix; our other patches were replayed.
- **Fixes backported from iced 0.15.** Dropped input after a closing overlay, CPU spin on GPU surface errors, stale redraws, a text editor crash, HDR surface formats, texture size limits. iced_runtime and iced_wgpu are vendored for this. Pull requests and upstream commits are listed in vendor/README.md.
- **Windows toasts and links through WinRT.** Microsoft's `windows` 0.101 crate shows toasts under Snack's own app ID and opens links through the system launcher, in process. Windows builds only; it adds 13 Windows-only packages. wgpu still builds its own `windows` 0.58.
- **`+patched` versions** mark vendored crates that differ from their release.
- **Crate updates.** All crates on their newest compatible release at least two weeks old; libxmpp moved to quick-xml 0.41, so Linux builds one copy.

## Snack's direct dependencies

| Package | Why |
|---|---|
| basic-toml | Vendored 0.1.10+patched: settings format. |
| cc | Compiles vendor/sqlite (direct build dependency). |
| chrono | Timestamps and local time (direct). |
| iced | The UI toolkit (direct). |
| iced_winit | Vendored 0.14.1+patched: gestures, frame log, try_recv; backports #3478, #3444. |
| image | Decodes previews (direct). |
| libxmpp | Vendored 0.3.1+patched: XMPP client with Snack's extensions. |
| log | Logging facade used everywhere (direct). |
| objc2 | Objective-C runtime (direct: notifications, app activation). |
| objc2-app-kit | AppKit bindings (direct). |
| objc2-foundation | Foundation bindings (direct). |
| ring | Crypto: TLS, SHA, HMAC, random bytes (direct). |
| serde | Settings and XMPP stanza (de)serialization (direct). |
| tokio | Snack's async runtime (also iced's executor). |
| tokio-rustls | TLS streams on tokio (direct: HTTP previews; libxmpp). |
| unicode-normalization | NFD/NFKC for mentions and SASLprep (direct). |
| unicode-properties | General categories for mention word boundaries (direct). |
| unicode-width | Column widths of characters in the terminal interface. |
| webpki-roots | Mozilla's CA roots, so no OS trust store is needed. |
| wgpu | GPU API (direct, to pick one backend per platform). |
| windows | Windows only: Microsoft's bindings for toasts, the Start menu shortcut and app ID, and opening links (src/windows_shell.rs). |

## Options not taken

Each is possible; none is free. Package savings are per platform.

| Option | Removes | Cost |
|---|---|---|
| Patch image to drop color management | moxcms, pxfm (~8 s build) | Maintain a patched copy of image |
| Patch swash to the newer skrifa | second read-fonts, skrifa, font-types (~10 s build) | Port swash to a newer font API |
| Wayland-only Linux | x11rb, x11rb-protocol, x11-dl, as-raw-xcb-connection, gethostname, clipboard_x11 | No X11 sessions |
| Vulkan-only Linux | glow, khronos-egl | No GPUs without Vulkan drivers |
| Own date/time code | chrono, iana-time-zone | 300+ call sites, time zones |
| Own base64 | base64 | ~60 lines and tests |
| Own stringprep | stringprep | RFC 3454 tables |
| Hand-written XML parsing in libxmpp | serde, serde_core, serde_derive (with own settings format, basic-toml too) | 35 stanza types |
| iced 0.15 (wgpu 30, cosmic-text 0.19, arboard) | block, objc, malloc_buf, the vendored clipboard crates, duplicate font crates, most backports | Port our iced patches and widgets |

## TLS, certificates and crypto

Encrypted XMPP connections and HTTPS image previews. rustls and ring are the standard pure-Rust TLS stack; ring also provides Snack's SHA-256, HMAC and random numbers.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| getrandom | all | ahash, ring | OS randomness for ring (0.2); also winit's ahash (0.3) and cc's job server (0.4). | 2798M | Keep |
| ring | all | Snack, libxmpp, rustls, rustls-webpki | Crypto: TLS, SHA, HMAC, random bytes (direct). | 960M | Keep (direct) |
| rustls | all | tokio-rustls | Rustls is a modern TLS library written in Rust. | 1186M | Keep |
| rustls-pki-types | all | rustls, rustls-webpki, webpki-roots | Shared types for the rustls PKI ecosystem | 738M | Keep |
| rustls-webpki | all | rustls | Web PKI X.509 Certificate Verification. | 1042M | Keep |
| subtle | all | rustls | Pure-Rust traits and utilities for constant-time cryptographic implementations. | 932M | Keep |
| tokio-rustls | all | Snack, libxmpp | TLS streams on tokio (direct: HTTP previews; libxmpp). | 998M | Keep (direct) |
| untrusted | all | ring, rustls-webpki | Safe, fast, zero-panic, zero-crashing, zero-allocation parsing of untrusted inputs in Rust… | 1031M | Keep |
| webpki-roots | all | Snack, libxmpp | Mozilla's CA roots, so no OS trust store is needed. | 986M | Keep (direct) |
| zeroize | all | rustls, rustls-pki-types | Securely clear secrets from memory with a simple trait built on stable Rust primitives whi… | 948M | Keep |

## Async runtime and networking

tokio drives the XMPP connection, HTTP fetches and timers; iced runs its tasks on it. mio and socket2 are tokio's OS I/O layer.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| bytes | all | iced_core, iced_runtime, tokio | Types and traits for working with bytes | 1355M | Keep |
| libc | Linux, macOS | core-foundation, core-graphics, core-graphics-types … | Raw FFI bindings to platform libraries like libc. | 2089M | Keep |
| mio | all | tokio | Lightweight non-blocking I/O. | 1337M | Keep |
| pin-project-lite | all | futures-util, tokio, tracing | A lightweight version of pin-project written with declarative macros. | 1335M | Keep |
| socket2 | all | tokio | Utilities for handling networking sockets with a maximal amount of configuration possible … | 1573M | Keep |
| tokio | all | Snack, iced_futures, libxmpp, tokio-rustls | Snack's async runtime (also iced's executor). | 1262M | Keep (direct) |
| tokio-macros | all | tokio | Tokio's proc macros. | 1037M | Keep |

## XMPP protocol

The vendored libxmpp client: XML stream parsing, SASL login (base64, SASLprep), address normalization (stringprep) and Unicode text handling for mentions.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| base64 | all | libxmpp | encodes and decodes base64 as bytes or utf8 | 2099M | Keep; could be ~60 lines of own code |
| libxmpp | all | Snack | Vendored 0.3.1+patched: XMPP client with Snack's extensions. | 0k | Vendored |
| memchr | all | futures-util, quick-xml | Provides extremely fast (uses SIMD on x86_64, aarch64 and wasm32) routines for 1, 2 or 3 b… | 1847M | Keep |
| quick-xml | all | libxmpp, wayland-scanner | High performance xml reader and writer | 589M | Keep |
| stringprep | all | libxmpp | An implementation of the stringprep algorithm | 291M | Keep; RFC 3454 tables are not worth rewriting |
| tinyvec | all | fontdb, unicode-normalization | `tinyvec` provides 100% safe vec-like data structures. | 960M | Keep |
| tinyvec_macros | all | tinyvec | Some macros for tiny containers | 793M | Keep |
| unicode-bidi | all | cosmic-text, stringprep | Implementation of the Unicode Bidirectional Algorithm | 609M | Keep |
| unicode-normalization | all | Snack, libxmpp, stringprep | NFD/NFKC for mentions and SASLprep (direct). | 718M | Keep (direct) |
| unicode-properties | all | Snack, stringprep | General categories for mention word boundaries (direct). | 274M | Keep (direct) |

## Settings and storage

Settings are TOML through serde; the chat history is SQLite, compiled from vendor/sqlite and bound by src/sqlite.rs (no package).

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| basic-toml | all | Snack | Vendored 0.1.10+patched: settings format. | 82M | Vendored |
| serde | all | Snack, basic-toml, libxmpp, quick-xml | Settings and XMPP stanza (de)serialization (direct). | 1807M | Keep (direct) |
| serde_core | all | serde | Serde traits only, with no support for derive -- use the `serde` crate instead | 951M | Keep |
| serde_derive | all | serde | Macros 1.1 implementation of #[derive(Serialize, Deserialize)] | 1719M | Keep |

## Time

chrono handles timestamps, durations and local time for message times; iana-time-zone finds the system time zone.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| chrono | all | Snack | Timestamps and local time (direct). | 1035M | Keep; own code possible but 300+ call sites |
| iana-time-zone | Linux, macOS | chrono | get the IANA time zone for the current system | 868M | Keep with chrono |
| num-traits | all | chrono, euclid, half … | Numeric traits for generic mathematics | 1312M | Keep |

## Image decoding

Inline previews and the lightbox: the image crate with exactly five decoders (PNG, JPEG, GIF, WebP, BMP). moxcms and pxfm are image's mandatory color management.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| adler2 | all | miniz_oxide | A simple clean-room implementation of the Adler-32 checksum | 730M | Keep |
| bytemuck | all | font-types, harfrust, iced_graphics … | A crate for mucking around with piles of bytes. | 510M | Keep |
| bytemuck_derive | all | bytemuck | derive proc-macros for `bytemuck` | 202M | Keep |
| byteorder-lite | all | image, image-webp | Library for reading/writing numbers in big-endian and little-endian. | 178M | Keep |
| color_quant | all | gif, image | Color quantization library to reduce n colors to 256 colors. | 176M | Keep |
| crc32fast | all | flate2, png | Fast, SIMD-accelerated CRC32 (IEEE) checksum computation | 930M | Keep |
| fdeflate | all | png | Fast specialized deflate implementation | 250M | Keep |
| flate2 | all | png | DEFLATE compression and decompression exposed as Read/BufRead/Write streams. Supports mini… | 908M | Keep |
| gif | all | image | GIF de- and encoder | 192M | Keep |
| image | all | Snack, iced, iced_graphics | Decodes previews (direct). | 271M | Keep (direct) |
| image-webp | all | image | WebP encoding and decoding in pure Rust | 122M | Keep |
| miniz_oxide | all | flate2, png | DEFLATE compression and decompression library rewritten in Rust based on miniz | 1191M | Keep |
| moxcms | all | image | Color management; mandatory in image 0.25. | 147M | Option: remove by patching image (~8 s build time) |
| png | all | image | PNG decoding and encoding library in pure Rust | 341M | Keep |
| pxfm | all | moxcms | Math for moxcms. | 143M | Option: goes with moxcms |
| quick-error | all | image-webp | Error macro used by image-webp. | 494M | Keep |
| simd-adler32 | all | fdeflate, miniz_oxide | A SIMD-accelerated Adler-32 hash algorithm implementation. | 589M | Keep |
| weezl | all | gif | Fast LZW compression and decompression. | 206M | Keep |
| zune-core | all | image, zune-jpeg | Core utilities for image processing in the zune family of crates | 178M | Keep |
| zune-jpeg | all | image | A fast, correct and safe jpeg decoder | 181M | Keep |

## GUI framework (iced)

iced is the UI toolkit: widgets, layout, events and rendering. Its parts and their small helpers.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| bitflags | all | calloop, core-graphics, core-graphics-types … | A macro to generate structures which behave like bitflags. | 2403M | Keep |
| clipboard-win | Windows | window_clipboard | Provides simple way to interact with Windows clipboard. | 84M | Keep |
| clipboard_macos | macOS | window_clipboard | Vendored. macOS clipboard. | 2M | Vendored |
| clipboard_wayland | Linux | window_clipboard | Vendored. Wayland clipboard. | 3M | Vendored |
| clipboard_x11 | Linux | window_clipboard | Vendored 0.4.3+patched: X11 clipboard. | 3M | Option: Wayland-only Linux |
| error-code | Windows | clipboard-win | Error code | 81M | Keep |
| futures | all | iced_futures, iced_wgpu | An implementation of futures and streams featuring zero allocations, composability, and it… | 986M | Keep |
| futures-channel | all | futures, futures-util | Channels for asynchronous communication using futures-rs. | 1140M | Keep |
| futures-core | all | futures, futures-channel, futures-util | The core traits and types in for the `futures` library. | 1222M | Keep |
| futures-io | all | futures, futures-util | The `AsyncRead`, `AsyncWrite`, `AsyncSeek`, and `AsyncBufRead` traits for the futures-rs l… | 1082M | Keep |
| futures-macro | all | futures-util | The futures-rs procedural macro implementations. | 1019M | Keep |
| futures-sink | all | futures, futures-channel, futures-util | The asynchronous `Sink` trait for the futures-rs library. | 1140M | Keep |
| futures-task | all | futures, futures-util | Tools for working with tasks. | 1204M | Keep |
| futures-util | all | futures | Common utilities and extension traits for the futures-rs library. | 1207M | Keep |
| glam | all | iced_core, iced_wgpu | A simple and fast 3D math library for games and graphics | 204M | Keep |
| half | all | iced_graphics, naga | Half-precision floating point f16 and bf16 types for Rust implementing the IEEE 754-2008 s… | 606M | Keep |
| iced | all | Snack | The UI toolkit (direct). | 4M | Keep (direct) |
| iced_core | all | iced, iced_debug, iced_futures … | The essential ideas of iced | 4M | Keep |
| iced_debug | all | iced, iced_wgpu, iced_winit | A pluggable API for debugging iced applications | 1M | Keep |
| iced_futures | all | iced, iced_debug, iced_graphics … | Commands, subscriptions, and future executors for iced | 4M | Keep |
| iced_graphics | all | iced_program, iced_renderer, iced_wgpu | Vendored 0.14.0+patched: clip fix, editor fixes, EXIF via image; backport #3491. | 4M | Vendored |
| iced_program | all | iced_winit | The definition of an iced program | 1M | Keep |
| iced_renderer | all | iced, iced_widget | The official renderer for iced | 3M | Keep |
| iced_runtime | all | iced, iced_program | Vendored 0.14.0+patched: backport #3460 (dropped input). | 3M | Vendored |
| iced_wgpu | all | iced_renderer | Vendored 0.14.0+patched: backports #3508, #3350 (surface format, size limits). | 3M | Vendored |
| iced_widget | all | iced | The built-in widgets for iced | 3M | Keep |
| iced_winit | all | Snack, iced | Vendored 0.14.1+patched: gestures, frame log, try_recv; backports #3478, #3444. | 4M | Vendored |
| lilt | all | iced_core | Vendored 0.8.1+patched: widget animations. | 2M | Vendored |
| raw-window-handle | all | iced_graphics, iced_runtime, wgpu … | Interoperability library for Rust Windowing applications. | 147M | Keep |
| rustc-hash | all | cosmic-text, cryoglyph, iced_core … | A speedy, non-cryptographic hashing algorithm used by rustc | 1091M | Keep |
| slab | all | calloop, futures-util | Pre-allocated storage for a uniform data type | 1206M | Keep |
| smol_str | all | cosmic-text, iced_core, winit | small-string optimized string type with O(1) clone | 166M | Keep |
| thiserror | all | calloop, clipboard_x11, gpu-allocator … | derive(Error) | 1976M | Keep |
| thiserror-impl | all | thiserror | Implementation detail of the `thiserror` crate | 1976M | Keep |
| unicode-segmentation | all | cosmic-text, iced_graphics, iced_widget … | This crate provides Grapheme Cluster, Word and Sentence boundaries according to Unicode St… | 726M | Keep |
| web-time | all | iced_core, lilt | Drop-in replacement for std::time for Wasm in browsers | 365M | Keep |
| window_clipboard | all | iced_winit | Vendored. Clipboard. | 4M | Vendored |

## Windowing (winit) and platform glue

winit opens the window and delivers input on each platform: AppKit through objc2 on macOS, Win32 on Windows, Wayland and X11 on Linux.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| ab_glyph | Linux | sctk-adwaita | API for loading, scaling, positioning and rasterizing OpenType font glyphs. | 58M | Keep |
| ab_glyph_rasterizer | Linux | ab_glyph | Coverage rasterization for lines, quadratic & cubic beziers | 59M | Keep |
| ahash | Linux | winit | A non-cryptographic hash function using AES-NI for high performance | 954M | Keep |
| arrayref | Linux | tiny-skia, tiny-skia-path | Macros to take array references of slices | 329M | Keep |
| as-raw-xcb-connection | Linux | x11rb | Trait to facilitate interoperatibility with libxcb C API | 45M | Option: Wayland-only Linux |
| block2 | macOS | objc2-foundation, winit | Apple's C language extension of blocks | 158M | Keep |
| calloop | Linux | calloop-wayland-source, smithay-client-toolkit, winit | A callback-based event loop | 88M | Keep |
| calloop-wayland-source | Linux | smithay-client-toolkit | A wayland-rs client event source for callloop | 68M | Keep |
| core-foundation | macOS | core-graphics, core-graphics-types, winit | Bindings to Core Foundation for macOS | 592M | Keep |
| core-foundation-sys | macOS | core-foundation, iana-time-zone | Bindings to Core Foundation for macOS | 536M | Keep |
| core-graphics | macOS | winit | Bindings to Core Graphics for macOS | 107M | Keep |
| core-graphics-types | macOS | core-graphics, metal, wgpu-hal | Bindings for some fundamental Core Graphics types | 97M | Keep |
| cursor-icon | all | smithay-client-toolkit, wayland-csd-frame, winit | Cross platform cursor icon type | 52M | Keep |
| dispatch | macOS | objc2-foundation | Rust wrapper for Apple's Grand Central Dispatch. | 47M | Keep |
| dlib | Linux | wayland-sys, xkbcommon-dl | Helper macros for handling manually loading optional system libraries. | 84M | Keep |
| downcast-rs | Linux | wayland-backend | Trait object downcasting support using only safe Rust. It supports type parameters, associ… | 226M | Keep |
| dpi | all | winit | Types for handling UI scaling | 84M | Keep |
| foreign-types | macOS | core-graphics, metal | A framework for Rust wrappers over C APIs | 535M | Keep |
| foreign-types-macros | macOS | foreign-types | An internal crate used by foreign-types | 101M | Keep |
| foreign-types-shared | macOS | foreign-types | An internal crate used by foreign-types | 534M | Keep |
| gethostname | Linux | x11rb | gethostname for all platforms | 167M | Option: Wayland-only Linux |
| libloading | Linux, Windows | ash, dlib, khronos-egl … | Bindings around the platform's dynamic library loading primitives with greatly improved me… | 676M | Keep |
| linux-raw-sys | Linux | rustix | Generated bindings for Linux's userspace API | 1404M | Keep |
| memmap2 | all | fontdb, sctk-adwaita, smithay-client-toolkit … | Cross-platform Rust API for memory-mapped file IO | 456M | Keep |
| objc-sys | macOS | objc2 | Raw bindings to the Objective-C runtime and ABI | 51M | Keep |
| objc2 | macOS | Snack, block2, clipboard_macos, objc2-app-kit … | Objective-C runtime (direct: notifications, app activation). | 179M | Keep (direct) |
| objc2-app-kit | macOS | Snack, clipboard_macos, winit | AppKit bindings (direct). | 100M | Keep (direct) |
| objc2-encode | macOS | objc2 | Objective-C type-encoding representation and parsing | 148M | Keep |
| objc2-foundation | macOS | Snack, clipboard_macos, objc2-app-kit, winit | Foundation bindings (direct). | 141M | Keep (direct) |
| owned_ttf_parser | Linux | ab_glyph | ttf-parser plus support for owned data | 69M | Keep |
| percent-encoding | Linux | winit | Percent encoding and decoding | 1172M | Keep |
| polling | Linux | calloop | Portable interface to epoll, kqueue, event ports, and IOCP | 307M | Keep |
| rustix | Linux | calloop, calloop-wayland-source, gethostname … | Safe Rust bindings to POSIX/Unix/Linux/Winsock-like syscalls | 1490M | Keep |
| scoped-tls | Linux | wayland-backend | Library implementation of the standard library's old `scoped_thread_local!` macro for prov… | 239M | Keep |
| sctk-adwaita | Linux | winit | Adwaita-like SCTK Frame | 37M | Keep |
| smithay-client-toolkit | Linux | sctk-adwaita, smithay-clipboard, winit | Toolkit for making client wayland applications. | 84M | Keep |
| smithay-clipboard | Linux | clipboard_wayland | Provides access to the wayland clipboard for client applications. | 32M | Keep |
| strict-num | Linux | tiny-skia-path | A collection of bounded numeric types | 76M | Keep |
| tiny-skia | Linux | sctk-adwaita | A tiny Skia subset ported to Rust. | 79M | Keep |
| tiny-skia-path | Linux | tiny-skia | A tiny-skia Bezier path implementation | 82M | Keep |
| tracing | all | calloop, iced_winit, winit | Application-level tracing for Rust. | 1114M | Keep |
| tracing-attributes | all | tracing | Procedural macro attributes for automatically instrumenting functions. | 974M | Keep |
| tracing-core | all | tracing | Core primitives for application-level tracing. | 1124M | Keep |
| version_check | all | ahash, slotmap | Tiny crate to check the version of the installed/running rustc. | 1310M | Keep |
| wayland-backend | Linux | calloop-wayland-source, smithay-client-toolkit, smithay-clipboard … | Low-level bindings to the Wayland protocol | 76M | Keep |
| wayland-client | Linux | calloop-wayland-source, smithay-client-toolkit, wayland-cursor … | Bindings to the standard C implementation of the wayland protocol, client side. | 98M | Keep |
| wayland-csd-frame | Linux | smithay-client-toolkit | Common trait and types for wayland CSD interop | 42M | Keep |
| wayland-cursor | Linux | smithay-client-toolkit | Bindings to libwayland-cursor. | 63M | Keep |
| wayland-protocols | Linux | smithay-client-toolkit, wayland-protocols-experimental, wayland-protocols-misc … | Generated API for the officials wayland protocol extensions | 104M | Keep |
| wayland-protocols-experimental | Linux | smithay-client-toolkit | Generated API for experimental wayland protocol extensions | 19M | Keep |
| wayland-protocols-misc | Linux | smithay-client-toolkit | Generated API for misc and deprecated wayland protocol extensions | 21M | Keep |
| wayland-protocols-plasma | Linux | winit | Generated API for the Plasma wayland protocol extensions | 46M | Keep |
| wayland-protocols-wlr | Linux | smithay-client-toolkit | Generated API for the WLR wayland protocol extensions | 78M | Keep |
| wayland-scanner | Linux | smithay-client-toolkit, wayland-client, wayland-protocols … | Wayland Scanner for generating rust APIs from XML wayland protocol files. | 98M | Keep |
| wayland-sys | Linux | wayland-backend | FFI bindings to the various libwayland-*.so libraries. You should only need this crate if … | 109M | Keep |
| winit | all | iced_winit | Cross-platform window creation library. | 71M | Keep |
| x11-dl | Linux | winit | X11 library bindings for Rust | 91M | Option: Wayland-only Linux |
| x11rb | Linux | clipboard_x11, winit | Rust bindings to X11 | 98M | Option: Wayland-only Linux |
| x11rb-protocol | Linux | x11rb | Rust bindings to X11 | 96M | Option: Wayland-only Linux |
| xcursor | Linux | wayland-cursor | A library for loading XCursor themes | 55M | Keep |
| xkbcommon-dl | Linux | winit | Dynamically loaded xkbcommon and xkbcommon-x11 Rust bindings. | 43M | Keep |
| xkeysym | Linux | smithay-client-toolkit, xkbcommon-dl | A library for working with X11 keysyms | 54M | Keep |
| zerocopy | all | ahash, half | Zerocopy makes zero-cost memory manipulation effortless. We write "unsafe" so you don't ha… | 1222M | Keep |
| zerocopy-derive | all | zerocopy | Custom derive for traits from the zerocopy crate | 821M | Keep |

## GPU rendering (wgpu)

wgpu draws the UI through the platform's GPU API: Metal on macOS, DX12 on Windows, Vulkan with an OpenGL fallback on Linux. naga translates its shaders.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| arrayvec | all | naga, tiny-skia, wgpu … | A vector with fixed capacity, backed by an array (it can be stored on the stack too). Impl… | 738M | Keep |
| ash | Linux | wgpu-hal | Vulkan bindings for Rust | 57M | Keep |
| bit-set | all | naga, wgpu-core, wgpu-hal | A set of bits | 565M | Keep |
| bit-vec | all | bit-set, wgpu-core | A vector of bits | 628M | Keep |
| block | macOS | metal, wgpu-hal | Vendored 0.1.6+patched: Objective-C blocks for Metal; fixed for future Rust. | 48M | Vendored |
| codespan-reporting | all | naga | Beautiful diagnostic reporting for text-based programming languages | 179M | Keep |
| document-features | all | wgpu, wgpu-core | Extract documentation for the feature flags from comments in Cargo.toml | 225M | Keep |
| equivalent | all | indexmap | Traits for key comparison in maps. | 1141M | Keep |
| foldhash | all | hashbrown | A fast, non-cryptographic, minimally DoS-resistant hashing algorithm. | 912M | Keep |
| glow | Linux | wgpu-hal | GL on Whatever: a set of bindings to run GL (Open GL, OpenGL ES, and WebGL) anywhere, and … | 64M | Option: Vulkan-only Linux |
| gpu-alloc | Linux | wgpu-hal | Implementation agnostic memory allocator for Vulkan like APIs | 32M | Keep |
| gpu-alloc-types | Linux | gpu-alloc | Core types of gpu-alloc crate | 31M | Keep |
| gpu-allocator | Windows | wgpu-hal | Memory allocator for GPU memory in Vulkan and DirectX 12 | 36M | Keep |
| gpu-descriptor | Linux | wgpu-hal | Implementation agnostic descriptor allocator for Vulkan like APIs | 42M | Keep |
| gpu-descriptor-types | Linux | gpu-descriptor | Core types of gpu-descriptor crate | 41M | Keep |
| hashbrown | all | gpu-descriptor, indexmap, naga … | A Rust port of Google's SwissTable hash map | 3300M | Keep |
| hexf-parse | all | naga | Parses hexadecimal floats (see also hexf) | 44M | Keep |
| indexmap | all | naga, wgpu-core | A hash table with consistent order and fast iteration. | 1997M | Keep |
| khronos-egl | Linux | wgpu-hal | Rust bindings for EGL | 49M | Option: Vulkan-only Linux |
| litrs | all | document-features | Parse and inspect Rust literals (i.e. tokens in the Rust programming language representing… | 235M | Keep |
| lock_api | all | parking_lot | Wrappers to create fully-featured Mutex and RwLock types. Compatible with no_std. | 1254M | Keep |
| malloc_buf | macOS | objc | Structs for handling malloc'd memory passed to Rust. | 51M | Keep |
| metal | macOS | wgpu-hal | Rust bindings for Metal | 32M | Keep |
| naga | all | wgpu-core, wgpu-hal | Shader translator and validator. Part of the wgpu project | 62M | Keep |
| objc | macOS | metal, wgpu-hal | Objective-C Runtime bindings and wrapper for Rust. | 51M | Keep |
| ordered-float | Linux, Windows | wgpu-hal | Wrappers for total ordering on floats | 576M | Keep |
| parking_lot | all | wgpu-core, wgpu-hal | More compact and efficient implementations of the standard synchronization primitives. | 1343M | Keep |
| parking_lot_core | all | parking_lot | An advanced API for creating custom synchronization primitives. | 1376M | Keep |
| paste | macOS | metal | Macros for all your token pasting needs | 640M | Keep |
| presser | Windows | gpu-allocator | A crate to help you copy things into raw buffers without invoking spooky action at a dista… | 32M | Keep |
| profiling | all | wgpu, wgpu-core, wgpu-hal | This crate provides a very thin abstraction over other profiler crates. | 107M | Keep |
| range-alloc | Windows | wgpu-hal | Generic range allocator | 28M | Keep |
| renderdoc-sys | Linux, Windows | wgpu-hal | Low-level bindings to the RenderDoc API | 49M | Keep |
| scopeguard | all | lock_api | A RAII scope guard that will run a given closure when it goes out of scope, even if the co… | 1206M | Keep |
| spirv | Linux | naga | Rust definition of SPIR-V structs and enums | 52M | Keep |
| static_assertions | all | wgpu | Compile-time assertions to ensure that invariants are met. | 642M | Keep |
| unicode-width | all | codespan-reporting | Determine displayed width of `char` and `str` types according to Unicode Standard Annex #1… | 1021M | Keep |
| wgpu | all | Snack, cryoglyph, iced_wgpu | GPU API (direct, to pick one backend per platform). | 56M | Keep (direct) |
| wgpu-core | all | wgpu | Core implementation logic of wgpu, the cross-platform, safe, pure-rust graphics API | 57M | Keep |
| wgpu-core-deps-apple | macOS | wgpu-core | Feature unification helper crate for Apple platforms | 18M | Keep |
| wgpu-core-deps-windows-linux-android | Linux, Windows | wgpu-core | Feature unification helper crate for the Windows/Linux/Android platforms | 30M | Keep |
| wgpu-hal | all | wgpu, wgpu-core, wgpu-core-deps-apple … | Hardware abstraction layer for wgpu, the cross-platform, safe, pure-rust graphics API | 56M | Keep |
| wgpu-types | all | wgpu, wgpu-core, wgpu-hal | Common types and utilities for wgpu, the cross-platform, safe, pure-rust graphics API | 58M | Keep |
| windows | Windows | gpu-allocator, wgpu-hal | Rust for Windows | 434M | Keep |
| windows-core | Windows | wgpu-hal, windows | Core type support for COM and Windows | 582M | Keep |
| windows-implement | Windows | windows-core | The implement macro for the Windows crates | 419M | Keep |
| windows-interface | Windows | windows-core | The interface macro for the Windows crates | 411M | Keep |
| windows-result | Windows | windows-core, windows-strings | Windows error handling | 509M | Keep |
| windows-strings | Windows | windows-core | Windows string types | 463M | Keep |

## Text layout and fonts

cosmic-text shapes and lays out text with system fonts; cryoglyph caches glyphs in a GPU texture atlas.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| core_maths | all | harfrust, read-fonts, ttf-parser | Extension trait for full float functionality in `#[no_std]` backed by `libm`. | 78M | Keep |
| cosmic-text | all | cryoglyph, iced_graphics | Pure Rust multi-line text handling | 14M | Keep |
| cryoglyph | all | iced_wgpu | Vendored. GPU glyph atlas for text. | 1M | Vendored |
| etagere | all | cryoglyph | Dynamic 2D texture atlas allocation using the shelf packing algorithm. | 11M | Keep |
| euclid | all | etagere, guillotiere | Geometry primitives | 112M | Keep |
| font-types | all | read-fonts | Two versions, as above. | 56M | Option: one version by patching swash |
| fontconfig-parser | Linux | fontdb | fontconfig file parser in pure Rust | 38M | Keep |
| fontdb | all | cosmic-text | A simple, in-memory font database with CSS-like queries. | 51M | Keep |
| guillotiere | all | iced_wgpu | A dynamic 2D texture atlas allocator with fast deallocation. | 25M | Keep |
| harfrust | all | cosmic-text | A complete HarfBuzz shaping algorithm port to Rust. | 25M | Keep |
| libm | all | core_maths, naga, num-traits | libm in pure Rust | 635M | Keep |
| linebender_resource_handle | all | cosmic-text | Raw resource handle for immutable blobs with dynamic lifetimes. | 27M | Keep |
| lru | all | cryoglyph | A LRU cache implementation | 472M | Keep |
| rangemap | all | cosmic-text | Map and set data structures whose keys are stored as ranges. Contiguous and overlapping ra… | 56M | Keep |
| read-fonts | all | harfrust, skrifa | Two versions: swash and harfrust disagree. | 63M | Option: one version by patching swash |
| roxmltree | Linux | fontconfig-parser | Represent an XML as a read-only tree. | 118M | Keep |
| self_cell | all | cosmic-text | Safe-to-use proc-macro-free self-referential structs in stable Rust. | 101M | Keep |
| skrifa | all | cosmic-text, swash | Two versions: swash and harfrust disagree. | 60M | Option: one version by patching swash |
| slotmap | all | fontdb | Slotmap data structure | 144M | Keep |
| svg_fmt | all | etagere, guillotiere | Very simple debugging utilities to dump shapes in SVG format. | 24M | Keep |
| swash | all | cosmic-text | Font introspection, complex text shaping and glyph rendering. | 21M | Keep |
| sys-locale | all | cosmic-text | Small and lightweight library to obtain the active system locale | 48M | Keep |
| ttf-parser | all | fontdb, owned_ttf_parser | A high-level, safe, zero-allocation font parser for TrueType, OpenType, and AAT. | 149M | Keep |
| unicode-linebreak | all | cosmic-text | Implementation of the Unicode Line Breaking Algorithm | 140M | Keep |
| unicode-script | all | cosmic-text | This crate exposes the Unicode `Script` and `Script_Extension` properties from [UAX #24](h… | 70M | Keep |
| yazi | all | swash | DEFLATE/zlib compression and decompression. | 20M | Keep |
| zeno | all | swash | High performance, low level 2D path rasterization. | 20M | Keep |

## Build tools and macro support

Used only while compiling: procedural macros (derive, async tests), C compilation for SQLite and ring, and feature detection.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| autocfg | all | num-traits | Automatic cfg for Rust compiler features | 1646M | Keep |
| cc | all | Snack, ring, wayland-backend | Compiles vendor/sqlite (direct build dependency). | 1609M | Keep (direct) |
| cfg_aliases | all | naga, wgpu, wgpu-core … | A tiny utility to help save you a lot of effort with long winded `#[cfg()]` checks. | 735M | Keep |
| find-msvc-tools | all | cc | Find windows-specific tools, read MSVC versions from the registry and from COM interfaces | 770M | Keep |
| pkg-config | Linux | wayland-sys, x11-dl | A library to run the pkg-config system tool at build time in order to be used in Cargo bui… | 1006M | Keep |
| proc-macro2 | all | bytemuck_derive, foreign-types-macros, futures-macro … | A substitute implementation of the compiler's `proc_macro` API to decouple token-based lib… | 2064M | Keep |
| quote | all | bytemuck_derive, foreign-types-macros, futures-macro … | Quasi-quoting macro quote!(...) | 2075M | Keep |
| shlex | all | cc | Split a string into shell words, like Python's shlex. | 1181M | Keep |
| syn | all | bytemuck_derive, foreign-types-macros, futures-macro … | Parser for Rust source code | 3256M | Keep |
| unicode-ident | all | naga, proc-macro2, syn | Determine whether characters have the XID_Start or XID_Continue properties according to Un… | 1817M | Keep |

## Small platform and language helpers

Tiny, ubiquitous helpers that many of the crates above share.

| Package | Platforms | Pulled in by | What it is | Downloads | Verdict |
|---|---|---|---|---|---|
| cfg-if | all | ahash, crc32fast, getrandom … | A macro to ergonomically define an item depending on a large number of #[cfg] parameters. … | 1870M | Keep |
| log | all | Snack, calloop, cosmic-text, fontdb … | Logging facade used everywhere (direct). | 1625M | Keep (direct) |
| once_cell | all | ahash, naga, read-fonts … | Single assignment cells and lazy values. | 1621M | Keep |
| smallvec | all | harfrust, parking_lot_core, wayland-backend … | 'Small vector' optimization: store up to a small number of items on the stack | 1551M | Keep |
| windows-link | Windows | chrono, libloading, parking_lot_core … | Linking for Windows | 612M | Keep |
| windows-sys | Windows | mio, socket2, tokio … | Rust for Windows | 2036M | Keep |
| windows-targets | Windows | windows, windows-core, windows-result … | Import libs for Windows | 1302M | Keep |
| windows_x86_64_msvc | Windows | windows-targets | Import lib for Windows | 1359M | Keep |
