# Changelog

All notable changes to the `thorvg` crate are documented here. The
format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

While the crate is pre-`1.0`, breaking changes bump the **minor**
version (`0.y`), per SemVer's `0.x` rule.

The companion `thorvg-sys` FFI crate is versioned independently — see
[`thorvg-sys/CHANGELOG.md`](../thorvg-sys/CHANGELOG.md).

## [0.7.0] - 2026-12-12

Tracks **ThorVG 1.1.4** via `thorvg-sys 0.5.0`. A **minor** (breaking)
bump:

- **`draw(false)` redraws only what changed** on a `SwCanvas` created
  with `EngineOption::Default` (the default) or `SmartRender`, because
  the bundled engine is now built with partial rendering. Code compiles
  unchanged but can render differently, so check this one by hand.
- `Picture::load_data_static` and `Picture::load_raw_static` take
  `&'static mut` buffers, and `load_data_static` requires a trailing
  NUL byte (see Fixed).
- `BorrowedGradient` gains a `Conic` variant and becomes
  `#[non_exhaustive]`, which breaks exhaustive matches on it.
- The `thorvg-sys` dependency crosses its breaking `0.4 → 0.5` boundary
  (re-exposed through `Paint::raw` / `Paint::into_raw`).

Everything else is additive. See **Migrating from 0.6** below.

### Migrating from 0.6

**Canvases that draw with `draw(false)`.** On a `SwCanvas` created with
`EngineOption::Default` or `EngineOption::SmartRender`, `draw(false)`
used to clear nothing: paints were drawn over whatever the target held.
It now clears the areas that changed since the previous draw to
transparent, repaints them, and leaves the rest of the target alone. The
first draw after `set_target` still paints everything without clearing.

- Nothing changes if you draw with `draw(true)` or `render()`, if the
  canvas uses `EngineOption::None` or `EngineOption::Aliased`, or on
  `GlCanvas` / `WgCanvas`.
- You are affected if you call `draw(false)` more than once on the same
  target and paint into it yourself (a background, an overlay), modify
  it between draws (say, converting its pixels in place for a display),
  or rely on earlier frames staying visible.
- To keep the 0.6 behaviour, create the canvas with
  `EngineOption::None`:

  ```rust
  let mut canvas = engine.sw_canvas(EngineOption::None)?;
  ```

- To benefit, draw with `draw(false)` and, between `draw` and `sync`,
  copy only `canvas.dirty_regions()?` to the screen. Draws that change
  little of the target then also rasterize less.

**`Picture::load_data_static`.** It takes `&'static mut [u8]` ending in
a NUL byte. For read-only data such as `include_bytes!`, switch to
`load_data`, which copies:

```rust
// 0.6
pic.load_data_static(include_bytes!("logo.svg"), MimeType::Svg, None)?;
// 0.7
pic.load_data(include_bytes!("logo.svg"), MimeType::Svg, None)?;
```

To keep handing thorvg the buffer without a copy, give it a writable
one that it keeps for good:

```rust
let mut buf = bytes.to_vec();
buf.push(0);
pic.load_data_static(buf.leak(), MimeType::Svg, None)?;
```

**`Picture::load_raw_static`.** It takes `&'static mut [u32]`, for
example from `Vec::leak` or a `StaticCell`; thorvg may convert the
pixels in place. For read-only data, switch to `load_raw`, which
copies.

**Matches on `BorrowedGradient`.** Add a wildcard arm, and a
`BorrowedGradient::Conic(_)` arm if you read conic gradients.

**Direct `thorvg-sys` users** (for example through `Paint::raw`). Bump
`thorvg-sys` to `0.5` together with `thorvg`: `thorvg-sys` declares
`links = "thorvg"`, so Cargo rejects a dependency graph that holds both
`0.4` and `0.5`. In the raw API, `tvg_picture_set_asset_resolver` takes
a fourth argument, `fallback` (`true` keeps the previous behaviour), and
matches on `Tvg_Type` or `Tvg_Colorspace` need the new variants.

**Behaviour changes that need no code change:**

- `set_asset_resolver` and `clear_asset_resolver` on a picture that is
  already loaded still return `Error::InsufficientCondition`, but leave
  the installed closure in place, as thorvg keeps calling it. They used
  to drop it (see Fixed).
- A loaded picture with an asset resolver that is handed to a canvas or
  scene leaks its closure.
- `Text::glyph_metrics` measures a character missing from the font as
  the font's missing-glyph box instead of returning
  `Error::InvalidArguments`.
- From the engine: `Picture::set_size` called after the picture's first
  draw now takes effect, and a picture's `Paint::bounds` and
  `Paint::bounds_obb` account for `Picture::set_origin`.

### Added

- **`ConicGradient`** and **`Thorvg::conic_gradient`** — a gradient
  that sweeps one full turn clockwise around a center point, starting
  at a given angle (`set_conic` / `conic`). Applied with
  **`Shape::set_conic_gradient`**, **`Shape::set_stroke_conic_gradient`**
  and **`Text::set_conic_gradient`**; read back through
  **`BorrowedGradient::Conic`** / **`BorrowedConicGradient`**.
  **`PaintType::ConicGradient`** reports the new kind (`PaintType` is
  `#[non_exhaustive]`, so this is additive), as proposed in [#15] by
  [@BenjaminHalko].
- **`MotionBlur`** and **`Scene::add_motion_blur_effect`** — a centered
  linear motion blur scene effect, with the same construction styles as
  `DropShadow`.
- **`Region`** and **`dirty_regions`** on `SwCanvas`, `GlCanvas`,
  `WgCanvas` and the `Canvas` trait — the regions the current draw
  repaints, readable between `draw` and `sync`, for copying only the
  changed parts of the target to the screen. `Canvas` is sealed, so the
  new trait method is additive.
- **`ColorSpace::XBGR8888`** / **`ColorSpace::XRGB8888`** — opaque
  32-bit formats. `Picture::load_raw` draws such an image over the
  pixels it covers without blending; `WgCanvas` accepts `XBGR8888` as a
  surface target. The software canvas rejects both as a target with
  `Error::NotSupported`.
- **`Picture::set_overriding_asset_resolver`** — an asset resolver that
  is asked before ThorVG resolves the asset itself.
- **`Picture::load_pixels_static`** — raw image data whose rows are
  padded to a stride, without copying.
- **`Text::glyph_count`** — the number of glyphs in the laid-out text.

All of these but `load_pixels_static` are marked experimental upstream.

### Changed

- **Partial rendering.** The bundled engine is built with partial
  rendering, so `draw(false)` on a `SwCanvas` created with
  `EngineOption::Default` or `SmartRender` clears and repaints only what
  changed since the previous draw (see Migrating from 0.6). The
  `EngineOption`, `draw`, `dirty_regions` and `set_target` docs describe
  it; the `EngineOption` docs had claimed partial redraw was already on
  with `Default`, which was not true of the vendored build.
- **`thorvg-sys` dependency `0.4.0` → `0.5.0`** (now bundles ThorVG
  1.1.4), as requested in [#15] by [@BenjaminHalko]. It also brings
  NEON on aarch64 ([#14]), `THORVG_SRC` ([#13]) and a fix for clang++
  targeting MSVC ([#11]) by [@BenjaminHalko], and a fix for ARM Linux
  cross builds ([#8]) by [@chojs23]; see the
  [`thorvg-sys` changelog](../thorvg-sys/CHANGELOG.md).
- **`BorrowedGradient` is `#[non_exhaustive]`** and has a new `Conic`
  variant. Its docs had called the set of gradient kinds closed;
  ThorVG added one, and a later release may add more.
- **`Picture::set_asset_resolver`** documents the order ThorVG has
  always used: it resolves an image itself (embedded data, then the
  referenced file) and asks the closure only when that fails. The docs
  had said the closure came first.
- **`Text::glyph_metrics`** measures a character the font lacks as its
  missing-glyph box (ThorVG 1.1.4) instead of returning
  `Error::InvalidArguments`.

### Fixed

- **`Picture::load_data_static` and `Picture::load_raw_static` were
  unsound.** ThorVG modifies a buffer it borrows: the Lottie loader
  parses JSON in place, and raw images are converted to the canvas's
  channel order or premultiplied in place. The SVG and Lottie loaders
  also read borrowed input up to a NUL byte, past the end of the slice.
  Through a `&'static [u8]` such as `include_bytes!` data this was
  undefined behaviour, and a segfault when the data sat in read-only
  memory. Both now take `&'static mut` buffers, and `load_data_static`
  requires the data to end with a NUL byte, rejecting it with
  `Error::InvalidArguments` otherwise. Read-only data goes through
  `load_data` / `load_raw`, which copy.
- **Replacing or clearing an asset resolver after loading freed the
  closure ThorVG still called.** ThorVG refuses the change once the
  picture is loaded, but `set_asset_resolver` and
  `clear_asset_resolver` dropped the installed closure anyway, so the
  next asset resolution used freed memory. The closure is now dropped
  only once ThorVG has let go of it: after it accepts the change, or
  after the picture is destroyed. A loaded picture handed to a canvas or
  scene keeps its resolver in ThorVG, so its closure is leaked rather
  than freed.

Inherited from the engine bump: six Lottie security advisories
(GHSA-7m5w-c3mj-r673, high; GHSA-p53f-r8c4-vfpf, medium;
GHSA-p88x-f767-g2qp, GHSA-ggr5-pgqr-5hmh, GHSA-72m2-xw35-rrv3 and
GHSA-693j-3439-j9m5, low), CPU gradient and scene effect fixes, a
picture size set after the first draw being ignored, and Lottie, SVG
and text fixes. See the `thorvg-sys` 0.5.0 changelog for details.

## [0.6.0] - 2026-10-13

Tracks **ThorVG 1.1.2** via `thorvg-sys 0.4.0`. The crate's own API is
purely additive, but this is a **minor** (breaking) bump: `thorvg`
re-exposes `thorvg-sys` handle types through the `Paint::raw` /
`Paint::into_raw` escape hatches, so moving the `thorvg-sys` dependency
across its breaking `0.3 → 0.4` boundary is breaking for downstream code
that also uses `thorvg-sys` directly.

### Added

- **`Video`** and **`Thorvg::video`** — experimental video playback
  behind the new **`video`** feature (off by default). The video decodes
  into a `Picture` it owns: load an MP4 into it, add a `duplicate` to a
  canvas, and drive it with `play` / `pause` / `stop` / `seek`,
  `set_loop`, `set_volume`, `set_muted`, `time` and `duration`. ThorVG
  ships a backend only for macOS / iOS (AVFoundation); elsewhere
  `Thorvg::video` returns `Error::NotSupported`.
- **`MimeType::Mp4`** — for loading video from memory.
- **`Paint::set_user_data`** / **`Paint::user_data`** and
  **`BorrowedPaint::user_data`** — attach an application-defined tag to
  a paint and read it back, including while walking a scene with the
  `Accessor`. Exposed as a plain `usize` rather than a pointer: ThorVG
  never frees or copies the slot, so a tag keyed into your own storage
  is the only shape that is safe without leaking or dangling.
- **`LottieAnimation::set_volume`** / **`LottieAnimation::volume`** —
  master volume applied to all media assets; reaches the audio resolver
  through `AudioInfo::volume`.
- **`LottieAnimation::expressions_supported`** — whether the linked
  engine evaluates Lottie expressions.
- **`LottieAnimation::tween_to`** / **`LottieAnimation::tween_go`** —
  dynamic tweening from the current frame toward a target (added
  upstream in ThorVG 1.1.0, previously unwrapped).
- **`Paint::intersects_region`** — hit-test variant that can exclude
  hidden paints (added upstream in ThorVG 1.1.0, previously
  unwrapped).
- **`Error::SystemError`** — maps the new `TVG_RESULT_SYSTEM_ERROR`
  (`Error` is `#[non_exhaustive]`, so this is additive).

### Changed

- **`thorvg-sys` dependency `0.3.1` → `0.4.0`** (now bundles ThorVG
  1.1.2).
- **Picture loading reports each loader's own result** (ThorVG
  preserves it instead of collapsing failures). Behavioural change for
  callers matching on errors: malformed data passed to
  `Picture::load_data` now returns `Error::InvalidArguments` (was
  `Error::NotSupported`), and a path with a recognised extension whose
  loader is not compiled in now returns `Error::NotSupported` (was
  `Error::InvalidArguments`). The `# Errors` docs of `Picture::load*`
  and `Thorvg::load_font_from_str` are updated to match.
- `Shape::cubic_to` documents upstream's new warning: rendering is not
  guaranteed when it is the first path command.

### Fixed

- **Use-after-free when dropping an `Animation` / `LottieAnimation`
  whose picture has an asset resolver.** `Drop` deleted the C animation
  (freeing its picture) before the borrowed picture wrapper unregistered
  the resolver on the freed handle. Found by AddressSanitizer; it
  crashed the Windows test run intermittently. The resolver is now
  detached first. Affects every release since `set_asset_resolver` was
  added. `Video` uses the same order.
- **Memory corruption when an asset resolver returns data for a font.**
  ThorVG routes font requests (Lottie text layers) through the picture
  asset resolver with a text object as the target, and the resolver
  trampoline loaded the returned bytes into it as if it were a picture.
  Font requests are now declined before reaching the closure and left
  to ThorVG's built-in font resolution; the closure only sees image
  assets, as documented. Surfaced as an intermittent
  `STATUS_ACCESS_VIOLATION` in the Windows test run.

Inherited from the engine bump: a JPEG-loader heap overflow, Lottie and
SVG malformed-input hardening, a clip / mask use-after-free, several
loader memory leaks, and Lottie matte, opacity, trim-path and gradient
rendering fixes. See the `thorvg-sys` 0.4.0 changelog for details.

## [0.5.1] - 2026-08-17

Tracks **ThorVG 1.1.0** via `thorvg-sys 0.3.1`. A **patch**
(non-breaking) bump: the crate's own API is unchanged, and `thorvg-sys`
stays within `0.3`, so the `Paint::raw` / `Paint::into_raw` escape
hatches keep re-exposing a compatible `thorvg-sys` for downstream code
that also depends on it directly.

### Fixed

Inherited from the engine bump, all on the CPU (software) path:

- Outdated gradient fill on transform-only updates.
- Hit-test miss on retained axis-aligned shapes.
- Lottie point-text vertical alignment.

### Changed

- **`Text::line_count`, `Picture::set_filter` and `Accessor::get_name`
  are no longer documented as experimental.** ThorVG 1.1.0 promoted all
  three from `@note Experimental API` to `@since 1.1`, so the "the API
  may change" caveat has been dropped from their rustdoc. Signatures and
  behaviour are unchanged. `WgCanvas`'s context-based target and
  `Picture::set_asset_resolver` remain experimental upstream and keep
  their caveats.
- **Test fonts follow upstream.** ThorVG 1.1.0 removed `Arial.ttf` and
  `NanumGothicCoding.ttf` from its test resources, so the integration
  tests that borrow a TTF from the vendored tree now use the
  `PublicSans-Regular.ttf` that replaced them. Test-only; no effect on
  the published API.

## [0.5.0] - 2026-07-10

Tracks **ThorVG 1.0.7** via `thorvg-sys 0.3.0`. The crate's own API is
purely additive, but this is a **minor** (breaking) bump: `thorvg`
re-exposes `thorvg-sys` handle types through the `Paint::raw` /
`Paint::into_raw` escape hatches, so moving the `thorvg-sys` dependency
across its breaking `0.2 → 0.3` boundary is breaking for downstream code
that also uses `thorvg-sys` directly.

### Added

- **`Text::glyph_metrics_iter`** — iterates the `GlyphMetrics` of every
  glyph in a string, pairing each with its byte `Range<usize>` in the
  source. The spans come from ThorVG 1.0.7's new glyph-metrics cursor
  (the engine's own UTF-8 segmentation), so this maps metrics back to
  source positions for hit-testing and caret placement, and allocates a
  single `CString` rather than one per character.
- **`ColorSpace::Grayscale8`** — single 8-bit grayscale channel.
- **`WgContext`** and **`WgCanvas::set_target_with_context`** (with the
  `WgContextTarget` parameter struct) — set a WebGPU canvas target from
  an explicit instance / adapter / device context.

### Changed

- **`thorvg-sys` dependency `0.2.1` → `0.3.0`** (now bundles ThorVG
  1.0.7).
- Corrected the `WgTarget::colorspace` documentation: as of ThorVG
  1.0.7 `tvg_wgcanvas_set_target` accepts `ColorSpace::ABGR8888` in
  addition to `ColorSpace::ABGR8888S`.

## [0.4.2] - 2026-06-15

Documentation-only release. No code, API, or behavior change — a patch
bump so the revised docs render on [docs.rs](https://docs.rs/thorvg).

### Documentation

- Reviewed every public item against the ThorVG C API (`thorvg_capi.h`
  contracts and `tvgCapi.cpp` behavior) and corrected inaccuracies in
  error conditions, parameter units/ranges, ownership/lifetime claims,
  defaults, and experimental status. Notable fixes: `TextMetrics::advance`
  is the vertical line advance (not a horizontal run advance); the `Scene`
  drop-shadow default direction claim was removed; `Shape` stroke defaults,
  the empty-dash-slice error, and circular trim-path wrapping are now
  documented.
- Normalized the rustdoc to one style — terse summaries, `# Errors` /
  `# Safety` / `# Panics` sections, intra-doc links, sharpened safety and
  reliability contracts, and a per-module link to the upstream
  [C API docs](https://www.thorvg.org/c-native).

## [0.4.1] - 2026-06-15

Portability and documentation fixes. No API change — a patch bump.

### Fixed

- **Windows (MSVC) build.** Path-command decoding no longer depends on
  bindgen's enum repr: the `TVG_PATH_COMMAND_*` constants are `c_uint` on
  most targets but `c_int` on MSVC, which broke the `match` (E0308).
- **Three broken rustdoc intra-doc links** (`Thorvg::load_font`,
  `BorrowedPaint`, `BorrowedPaint::paint_type`).

### Changed

- **Depends on `thorvg-sys` 0.2.1**, which carries the MSVC and
  system-library (pkg-config) build fixes.

## [0.4.0] - 2026-06-15

Tracks **ThorVG 1.0.6** (via `thorvg-sys` 0.2). Picks up the upstream
API changes that affect the safe surface.

### Changed (breaking)

- **Depends on `thorvg-sys` 0.2** (bundling ThorVG 1.0.6).

### Added

- **`LottieAnimation::set_audio_resolver` / `clear_audio_resolver`** and the
  **`AudioInfo`** borrowed view — safe wrappers over ThorVG 1.0.6's new
  Lottie audio-resolver callback, for synchronizing external audio
  playback with the animation timeline. The closure is heap-stored and
  unregistered on drop (same ownership model as the asset resolver).
  Experimental upstream.
- **`EngineOption::Aliased`** — re-introduced upstream in ThorVG 1.0.6
  (disables anti-aliased rendering). Marked experimental by upstream.
  The `EngineOption` enum is `#[non_exhaustive]`, so this is additive.

### Removed (breaking)

- **`LottieAnimation::assign`** — the underlying experimental
  `tvg_lottie_animation_assign` C API was removed in ThorVG 1.0.6.

## [0.3.0] - 2026-06-13

A large API-hardening and ergonomics release. The headline themes are
type-safety (enums and parameter structs replacing primitives), a
shared color module, sealed traits, lifetime-correct borrowed views,
and a sweep of memory-safety fixes around FFI ownership.

### Changed (breaking)

- **Colors are now typed.** `Text::set_color` / `set_outline` take
  `Rgb`; `Shape` fill/stroke and gradient `ColorStop` take `Rgba`.
  Raw `u8` channel arguments are gone. `Rgb`/`Rgba` live in a shared
  `color` module, which now also hosts `ColorSpace`.
- **`EngineOption` is a plain enum** (`None` / `Default` / `SmartRender`)
  matching the C++ engine's exact-equality semantics, instead of a
  bitflags newtype.
- **`Shape` paint order** is a `PaintOrder` enum (`FillThenStroke` /
  `StrokeThenFill`) instead of a `bool`.
- **Shape primitives take parameter structs** — `Rect` and `Circle`
  (with builders and `Default`) replace long positional argument lists.
- **Scene effects take parameter structs** — `GaussianBlur`,
  `DropShadow`, `Tint`, and `Tritone` (builders + `Default`); blur
  direction and border are now enums rather than ints. Effect methods
  were renamed for consistency.
- **Factory methods return `Result`** across paint/scene/picture/text/
  animation/saver/accessor/gradient, instead of panicking or returning
  bare handles on allocation failure.
- **`set_mask` / `set_clip` consume the paint by value**, modelling the
  ownership transfer to the C engine (prevents double-free / leaks).
- **`Canvas::push` and `Scene::push` renamed to `add`** for C API parity.
- **`Picture::load_data` takes a typed `MimeType` enum** instead of a
  string.
- **Font-loading API moved from `Text` to `Thorvg`** (it is engine-global
  state, not per-text).
- **`Thorvg::init` signature is gated on the `threads` feature.**
- **`Paint` and `Canvas` are now sealed traits** — they cannot be
  implemented downstream.
- **`from_raw` conversions are exhaustive** for `PaintType` and
  `MaskMethod`, and `Shape` enums (`FillRule`, `StrokeCap`, `StrokeJoin`)
  are exhaustive.

### Added

- Typed `Path` / `PathCommand` / `Segment` model; `Shape::path` returns
  it and `Shape::append_path` closes the round-trip. `Segments` now
  implements `size_hint`.
- `Text::text` getter (C parity).
- `Shape::set_stroke_radial_gradient` (C parity).
- Chainable `Matrix` transform combinators.
- `Point::new` plus rounded-out ergonomics and enum-variant docs.
- `GlCanvas` / `WgCanvas` GPU target builders for API parity (the
  vendored build still strips the GPU engine).
- Safe, closure-based `Picture::set_asset_resolver`; `BorrowedAccessor`
  and `BorrowedPaint` are passed into `for_each` visitors.
- `impl From<NulError> for Error`, so `CString` construction works with
  `?`.
- Gradient kinds are enumerated in `PaintType`.

### Fixed

- Memory leaks in `Paint::set_clip` / `set_mask` and a leaked gradient
  handle in `Shape` (now exposed as a `BorrowedGradient` view). Leaks are
  memory-safe; the related *double-free* is listed under Security below.
- `Paint`'s mask getter called the wrong C API; replaced with the correct
  one.
- `Animation::picture` and `Picture::get_paint` now return stable borrows
  (`&Picture` / `BorrowedPaint`) instead of a rebuilt wrapper / raw
  handle — clearer ownership. (Neither was unsound in prior releases.)
- Hardened the newly safe, closure-based `Picture::set_asset_resolver`
  (new in this release, see Added) so its trampoline pointer stays stable
  across moves of the picture.

### Security

Several FFI-ownership and bounds bugs that were **unsound — reachable
from safe code without `unsafe`** — are fixed in this release. All of
them affect published versions **≤ 0.2.0** (the APIs date back to the
initial release) and are fixed in `0.3.0`; users should upgrade.
`0.1.0` and `0.1.1` were already yanked.

- **Use-after-free in `Saver::save_animation`.**
- **Dangling input buffers** — `Picture::load_data` / `Picture::load_raw`
  and `Text::load_font_data` did not tie the borrowed slice's lifetime to
  the consuming object, so the engine could read freed memory after the
  slice was dropped. The buffer lifetime is now enforced by the type
  system.
- **Out-of-bounds read in `Picture::load_raw`** — the pixel-buffer length
  was not validated against the declared `width × height`; now
  bounds-checked.
- **Out-of-bounds write in `SwCanvas::set_target`** — the target buffer
  size computation could overflow and accept an undersized buffer; now
  overflow-checked.
- **Double-free via `Paint::set_clip` / `set_mask`** — these took the
  clipper/mask by reference while the engine took ownership, so the Rust
  wrapper and the engine could both free it. They now consume the paint
  by value.
- **Undefined behaviour on panic across FFI** — a panic in a user closure
  passed to `Accessor::for_each` unwound through an `extern "C"`
  trampoline (UB). Such closures are now wrapped in `catch_unwind` under
  `std`; the `no_std` panic policy is documented.

### Removed

- The unused, unsafe `Accessor::set` raw-FFI escape hatch.

### Deprecated

- `Gradient::get_transform` — renamed to `transform` for consistency
  with `Paint::transform`.

## [0.2.0] - 2026-05-28

- Renamed the internal `thorvg-sys` re-export from `ffi` to `sys`,
  changing public API signatures.

## [0.1.2] - 2026-05-28

- README / metadata fixes for crates.io rendering.

## [0.1.0] - 2026-05-23

Initial release of the safe `thorvg` bindings.

- **`Send` for all handle types** — `SwCanvas`, `GlCanvas`, `WgCanvas`,
  `Animation`, `Picture`, `Shape`, `Scene`, `Text`, `Saver`, and
  `Accessor`. Each exclusively owns its heap-allocated ThorVG handle, and
  the C++ library guards shared global state with internal mutexes. All
  types remain `!Sync`; the `Thorvg` engine guard is `!Send + !Sync`.
- **`LottieAnimation::load_data(data)`** — load from a JSON byte slice.
- **`LottieAnimation::load_file(path)`** *(requires `std`)* — load from a
  file path.
- **`LottieAnimation::set_size(w, h)`** — delegate to
  `picture().set_size()`.
- **`SwCanvas::render()` / `GlCanvas::render()` / `WgCanvas::render()`** —
  `update()` + `draw(true)` + `sync()` in one call.
- **Feature-gated loaders** — `lottie`, `svg`, `png`, `fonts`,
  `expressions`, `threads`, `file-io` pass through to `thorvg-sys`.
- Removed `EngineOption::Aliased` (dropped upstream in ThorVG 1.0.5).

[0.7.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.7.0
[0.6.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.6.0
[0.5.1]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.5.1
[0.5.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.5.0
[0.4.2]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.4.2
[0.4.1]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.4.1
[0.4.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.4.0
[0.3.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.3.0
[0.2.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.2.0
[0.1.2]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.1.2
[0.1.0]: https://github.com/goyox86/thorvg-rs/releases/tag/thorvg-v0.1.0

[#8]: https://github.com/goyox86/thorvg-rs/pull/8
[#11]: https://github.com/goyox86/thorvg-rs/pull/11
[#13]: https://github.com/goyox86/thorvg-rs/pull/13
[#14]: https://github.com/goyox86/thorvg-rs/pull/14
[#15]: https://github.com/goyox86/thorvg-rs/issues/15
[@BenjaminHalko]: https://github.com/BenjaminHalko
[@chojs23]: https://github.com/chojs23
