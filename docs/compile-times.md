# Compile times

Measured on 2026-11-29 on the `flatten` branch: a clean release build on an
Apple Silicon Mac (2 super, 4 performance, 6 efficiency cores), one package
at a time so each time stands alone:

```sh
CARGO_TARGET_DIR=.tmp/timings-target cargo build --release --locked --timings -j 1
```

Cargo writes the per-unit report to `cargo-timings/cargo-timing.html` in the
target directory. A package's time below adds up its library, build script
and build script run. A normal parallel build overlaps them on all cores, so
it finishes much sooner than the sum.

**Total: 191 s of compile time, 245 units in 185 packages.**

## Dependency counts

| Target | Before flattening | After |
|---|---|---|
| macOS | 341 | 195 |
| Linux | 426 | 236 |
| Windows | 357 | 206 |
| `Cargo.lock`, all platforms | 601 | 384 |

## Slowest packages

| # | Package | Time |
|---|---|---|
| 1 | snack | 22.3s |
| 2 | naga | 13.6s |
| 3 | read-fonts | 11.8s |
| 4 | wgpu-core | 11.2s |
| 5 | skrifa | 10.3s |
| 6 | libsqlite3-sys | 8.9s |
| 7 | image | 8.6s |
| 8 | rustls | 6.4s |
| 9 | libxmpp | 5.2s |
| 10 | swash | 5.1s |
| 11 | moxcms | 5.0s |
| 12 | harfrust | 4.7s |
| 13 | iced_graphics | 3.8s |
| 14 | syn | 3.6s |
| 15 | tokio | 3.3s |
| 16 | pxfm | 3.3s |
| 17 | cosmic-text | 3.0s |
| 18 | wgpu | 2.9s |
| 19 | ring | 2.7s |
| 20 | iced_wgpu | 2.4s |
| 21 | zerocopy | 1.9s |
| 22 | wgpu-hal | 1.9s |
| 23 | metal | 1.7s |
| 24 | ttf-parser | 1.6s |
| 25 | winit | 1.6s |
| 26 | objc2-foundation | 1.6s |
| 27 | objc2-app-kit | 1.5s |
| 28 | libm | 1.3s |
| 29 | iced_widget | 1.1s |
| 30 | chrono | 1.1s |

The other 155 packages take under 1 s each, 38 s together.

## By area

| Area | Time | Notes |
|---|---|---|
| Fonts and text | ~38 s | read-fonts and skrifa are built twice: swash uses 0.35/0.37, harfrust 0.41/0.44 |
| wgpu and GPU | ~33 s | naga 13.6 s and wgpu-core 11.2 s; iced's renderer |
| Snack | 22 s | one crate, so it compiles on essentially one core |
| Image decoding | ~19 s | image, plus moxcms and pxfm for color profiles |
| TLS and crypto | ~10 s | rustls, ring |
| SQLite | 9 s | C compile in libsqlite3-sys's build script |
| Everything else | ~60 s | many small packages |

## Options

1. One version of read-fonts and skrifa would save about 10 s. It needs a swash
   release on the newer versions, or a patched swash.
2. moxcms and pxfm (about 8 s) are a fixed dependency of image; removing them
   means patching or vendoring image.
3. Splitting Snack into a few crates (UI, storage, XMPP) would let them build in
   parallel and speed up rebuilds after small changes.
4. wgpu (about 33 s) is the cost of iced's GPU renderer.
