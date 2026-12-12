//! Scenes: grouping paints and applying post-processing effects.
//!
//! Wraps the [`ThorVG` C API](https://www.thorvg.org/c-native).

use crate::color::{Rgb, Rgba};
use crate::error::{Error, Result};
use crate::paint::Paint;
use thorvg_sys as sys;

/// Axis along which a [`Scene::add_gaussian_blur_effect`] blur is applied.
///
/// Maps to the raw `int direction` parameter of the underlying C call
/// `tvg_scene_add_effect_gaussian_blur`, whose documented values are:
///
/// | C value | Variant                          |
/// |---------|----------------------------------|
/// | `0`     | [`Both`](Self::Both)             |
/// | `1`     | [`Horizontal`](Self::Horizontal) |
/// | `2`     | [`Vertical`](Self::Vertical)     |
///
/// `ThorVG`'s C API takes a bare `int` here — there is no `Tvg_*`
/// typedef — so the wrapper carries the encoding rather than
/// re-exporting a C enum. The header documents the full set, so this
/// enum mirrors it exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum BlurDirection {
    /// Blur on both axes.
    Both = 0,
    /// Blur along the horizontal axis only.
    Horizontal = 1,
    /// Blur along the vertical axis only.
    Vertical = 2,
}

impl BlurDirection {
    fn to_raw(self) -> core::ffi::c_int {
        self as core::ffi::c_int
    }
}

/// Edge-sampling behavior for [`Scene::add_gaussian_blur_effect`].
///
/// Maps to the raw `int border` parameter of the underlying C call
/// `tvg_scene_add_effect_gaussian_blur`:
///
/// | C value | Variant                        |
/// |---------|--------------------------------|
/// | `0`     | [`Duplicate`](Self::Duplicate) |
/// | `1`     | [`Wrap`](Self::Wrap)           |
///
/// The C header documents both values, so this enum mirrors it exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum BlurBorder {
    /// Replicates the edge pixel when the kernel reaches outside the
    /// scene bounds.
    Duplicate = 0,
    /// Wraps the sampling window around to the opposite edge.
    Wrap = 1,
}

impl BlurBorder {
    fn to_raw(self) -> core::ffi::c_int {
        self as core::ffi::c_int
    }
}

/// Parameters for [`Scene::add_gaussian_blur_effect`].
///
/// Mirrors the layout of
/// `tvg_scene_add_effect_gaussian_blur(scene, sigma, direction, border, quality)`,
/// bundling the four arguments into one value with the same builder
/// ergonomics as [`DropShadow`].
///
/// The same three construction styles as [`DropShadow`] are supported
/// (struct literal, `..Default::default()`, builder).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaussianBlur {
    /// Blur radius (sigma). Must be `> 0` or the engine rejects the
    /// effect with [`Error::InvalidArguments`].
    pub sigma: f64,
    /// Axis (or axes) the kernel sweeps.
    pub direction: BlurDirection,
    /// Edge-sampling behavior outside the scene bounds.
    pub border: BlurBorder,
    /// Blur quality level, in `0..=100`.
    pub quality: u8,
}

impl GaussianBlur {
    /// Returns a blur with sensible defaults that render.
    ///
    /// | Field       | Value                     |
    /// |-------------|---------------------------|
    /// | `sigma`     | `2.0`                     |
    /// | `direction` | [`BlurDirection::Both`]   |
    /// | `border`    | [`BlurBorder::Duplicate`] |
    /// | `quality`   | `50`                      |
    ///
    /// `sigma` is non-zero so the effect actually renders (the engine
    /// rejects `sigma <= 0`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sigma: 2.0,
            direction: BlurDirection::Both,
            border: BlurBorder::Duplicate,
            quality: 50,
        }
    }

    /// Sets the blur radius (sigma). Must be `> 0`.
    #[must_use]
    pub const fn sigma(mut self, sigma: f64) -> Self {
        self.sigma = sigma;
        self
    }

    /// Sets the axis (or axes) the blur sweeps.
    #[must_use]
    pub const fn direction(mut self, direction: BlurDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Sets the edge-sampling behavior.
    #[must_use]
    pub const fn border(mut self, border: BlurBorder) -> Self {
        self.border = border;
        self
    }

    /// Sets the blur quality level, in `0..=100`.
    #[must_use]
    pub const fn quality(mut self, quality: u8) -> Self {
        self.quality = quality;
        self
    }
}

impl Default for GaussianBlur {
    fn default() -> Self {
        Self::new()
    }
}

/// Parameters for [`Scene::add_drop_shadow_effect`].
///
/// Mirrors the layout of
/// `tvg_scene_add_effect_drop_shadow(scene, r, g, b, a, angle, distance, sigma, quality)`,
/// grouping the four RGBA ints into a single [`Rgba`] so the call
/// site no longer needs eight positional arguments.
///
/// Three construction styles are supported:
///
/// ```ignore
/// // 1. Struct literal (all fields explicit):
/// DropShadow {
///     color: Rgba::new(0, 0, 0, 150),
///     angle: 135.0,
///     distance: 8.0,
///     sigma: 4.0,
///     quality: 80,
/// }
///
/// // 2. Default + field override:
/// DropShadow { angle: 135.0, ..Default::default() }
///
/// // 3. Builder:
/// DropShadow::new().angle(135.0).distance(8.0)
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropShadow {
    /// Shadow color, `0..=255` per channel. The alpha channel acts as
    /// the shadow opacity.
    pub color: Rgba,
    /// Shadow direction in degrees, in `0.0..=360.0`.
    pub angle: f64,
    /// Distance of the shadow from the original object, in user units.
    pub distance: f64,
    /// Gaussian blur sigma for the shadow. Must be `> 0`.
    pub sigma: f64,
    /// Blur quality level, in `0..=100`.
    pub quality: u8,
}

impl DropShadow {
    /// Returns a shadow with sensible defaults that the engine
    /// accepts (opaque black, modest offset and blur).
    ///
    /// | Field      | Value                                    |
    /// |------------|------------------------------------------|
    /// | `color`    | `Rgba::new(0, 0, 0, 255)` (opaque black) |
    /// | `angle`    | `0.0`                                    |
    /// | `distance` | `4.0`                                    |
    /// | `sigma`    | `2.0`                                    |
    /// | `quality`  | `50`                                     |
    ///
    /// `sigma` is non-zero so the effect actually renders (the engine
    /// rejects `sigma <= 0`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            color: Rgba::new(0, 0, 0, 255),
            angle: 0.0,
            distance: 4.0,
            sigma: 2.0,
            quality: 50,
        }
    }

    /// Sets the shadow color.
    #[must_use]
    pub const fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    /// Sets the shadow direction in degrees, in `0.0..=360.0`.
    #[must_use]
    pub const fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    /// Sets the distance of the shadow from the source object.
    #[must_use]
    pub const fn distance(mut self, distance: f64) -> Self {
        self.distance = distance;
        self
    }

    /// Sets the Gaussian blur sigma. Must be `> 0`.
    #[must_use]
    pub const fn sigma(mut self, sigma: f64) -> Self {
        self.sigma = sigma;
        self
    }

    /// Sets the blur quality level, in `0..=100`.
    #[must_use]
    pub const fn quality(mut self, quality: u8) -> Self {
        self.quality = quality;
        self
    }
}

impl Default for DropShadow {
    fn default() -> Self {
        Self::new()
    }
}

/// Parameters for [`Scene::add_motion_blur_effect`].
///
/// Mirrors the layout of
/// `tvg_scene_add_effect_motion_blur(scene, distance, angle, quality)`.
/// The same three construction styles as [`DropShadow`] are supported
/// (struct literal, `..Default::default()`, builder).
///
/// *Experimental in `ThorVG` (since 1.1.3); the API may change.*
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlur {
    /// Total blur length in scene-local units, centered on the
    /// content. Negative values are treated as `0.0`, which disables
    /// the blur.
    pub distance: f64,
    /// Blur direction in degrees, clockwise from the positive x-axis.
    /// The blur is symmetric, so `a` and `a + 180.0` are equivalent.
    /// The scene's transform applies to the blur direction.
    pub angle: f64,
    /// Blur quality level, in `0..=100`; higher values take more
    /// samples along the blur. Values above `100` are treated as
    /// `100`.
    pub quality: u8,
}

impl MotionBlur {
    /// Returns a horizontal motion blur with sensible defaults that
    /// render.
    ///
    /// | Field      | Value  |
    /// |------------|--------|
    /// | `distance` | `8.0`  |
    /// | `angle`    | `0.0`  |
    /// | `quality`  | `50`   |
    #[must_use]
    pub const fn new() -> Self {
        Self {
            distance: 8.0,
            angle: 0.0,
            quality: 50,
        }
    }

    /// Sets the total blur length in scene-local units.
    #[must_use]
    pub const fn distance(mut self, distance: f64) -> Self {
        self.distance = distance;
        self
    }

    /// Sets the blur direction in degrees, clockwise from the
    /// positive x-axis.
    #[must_use]
    pub const fn angle(mut self, angle: f64) -> Self {
        self.angle = angle;
        self
    }

    /// Sets the blur quality level, in `0..=100`.
    #[must_use]
    pub const fn quality(mut self, quality: u8) -> Self {
        self.quality = quality;
        self
    }
}

impl Default for MotionBlur {
    fn default() -> Self {
        Self::new()
    }
}

/// Parameters for [`Scene::add_tritone_effect`].
///
/// Mirrors the layout of
/// `tvg_scene_add_effect_tritone(scene, shadow_r, shadow_g, shadow_b, midtone_r, midtone_g, midtone_b, highlight_r, highlight_g, highlight_b, blend)`,
/// grouping the three RGB triplets into named [`Rgb`] fields.
///
/// The same three construction styles as [`DropShadow`] are supported
/// (struct literal, `..Default::default()`, builder).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tritone {
    /// Color the darkest scene pixels map to.
    pub shadow: Rgb,
    /// Color the mid-brightness scene pixels map to.
    pub midtone: Rgb,
    /// Color the brightest scene pixels map to.
    pub highlight: Rgb,
    /// Blend factor between the original color and the tritone
    /// palette, in `0..=255`.
    pub blend: u8,
}

impl Tritone {
    /// Returns a neutral tritone palette:
    ///
    /// | Field       | Value                            |
    /// |-------------|----------------------------------|
    /// | `shadow`    | `Rgb::new(0, 0, 0)` (black)      |
    /// | `midtone`   | `Rgb::new(128, 128, 128)` (gray) |
    /// | `highlight` | `Rgb::new(255, 255, 255)` (white)|
    /// | `blend`     | `128`                            |
    #[must_use]
    pub const fn new() -> Self {
        Self {
            shadow: Rgb::new(0, 0, 0),
            midtone: Rgb::new(128, 128, 128),
            highlight: Rgb::new(255, 255, 255),
            blend: 128,
        }
    }

    /// Sets the shadow tone.
    #[must_use]
    pub const fn shadow(mut self, shadow: Rgb) -> Self {
        self.shadow = shadow;
        self
    }

    /// Sets the midtone.
    #[must_use]
    pub const fn midtone(mut self, midtone: Rgb) -> Self {
        self.midtone = midtone;
        self
    }

    /// Sets the highlight tone.
    #[must_use]
    pub const fn highlight(mut self, highlight: Rgb) -> Self {
        self.highlight = highlight;
        self
    }

    /// Sets the blend factor between the original color and the
    /// tritone palette, in `0..=255`.
    #[must_use]
    pub const fn blend(mut self, blend: u8) -> Self {
        self.blend = blend;
        self
    }
}

impl Default for Tritone {
    fn default() -> Self {
        Self::new()
    }
}

/// Parameters for [`Scene::add_tint_effect`].
///
/// Mirrors the layout of
/// `tvg_scene_add_effect_tint(scene, black_r, black_g, black_b, white_r, white_g, white_b, intensity)`,
/// grouping the two RGB endpoints into named [`Rgb`] fields.
///
/// The same three construction styles as [`DropShadow`] are supported
/// (struct literal, `..Default::default()`, builder).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    /// Color the darkest scene pixels map to.
    pub black: Rgb,
    /// Color the brightest scene pixels map to.
    pub white: Rgb,
    /// Tint intensity, in `0.0..=100.0`. `0.0` leaves the original
    /// colors untouched; `100.0` is full tint.
    pub intensity: f64,
}

impl Tint {
    /// Returns a neutral grayscale tint:
    ///
    /// | Field       | Value                            |
    /// |-------------|----------------------------------|
    /// | `black`     | `Rgb::new(0, 0, 0)` (black)      |
    /// | `white`     | `Rgb::new(255, 255, 255)` (white)|
    /// | `intensity` | `50.0`                           |
    #[must_use]
    pub const fn new() -> Self {
        Self {
            black: Rgb::new(0, 0, 0),
            white: Rgb::new(255, 255, 255),
            intensity: 50.0,
        }
    }

    /// Sets the color the darkest scene pixels map to.
    #[must_use]
    pub const fn black(mut self, black: Rgb) -> Self {
        self.black = black;
        self
    }

    /// Sets the color the brightest scene pixels map to.
    #[must_use]
    pub const fn white(mut self, white: Rgb) -> Self {
        self.white = white;
        self
    }

    /// Sets the tint intensity, in `0.0..=100.0`.
    #[must_use]
    pub const fn intensity(mut self, intensity: f64) -> Self {
        self.intensity = intensity;
        self
    }
}

impl Default for Tint {
    fn default() -> Self {
        Self::new()
    }
}

/// A scene that groups multiple paint objects.
///
/// Paints are rendered in the order they are added; add them
/// back-to-front for the intended layering.
///
/// Post-processing effects (Gaussian blur, drop shadow, fill, tint,
/// tritone) are applied after the scene is rendered, cumulatively and
/// in the order they are added. [`clear_effects`](Self::clear_effects)
/// removes them all.
///
/// The lifetime `'eng` ties this scene to a [`Thorvg`](crate::Thorvg) engine
/// instance. Create scenes via [`Thorvg::scene()`](crate::Thorvg::scene).
pub struct Scene<'eng> {
    raw: sys::Tvg_Paint,
    owned: bool,
    _engine: core::marker::PhantomData<&'eng ()>,
}

// SAFETY: Same rationale as other `ThorVG` handle types — exclusive
// ownership of a C heap object; global state is mutex-protected.
unsafe impl Send for Scene<'_> {}

impl Scene<'_> {
    /// Creates a new Scene object.
    pub(crate) fn new() -> Result<Self> {
        let raw = unsafe { sys::tvg_scene_new() };
        if raw.is_null() {
            return Err(Error::FailedAllocation);
        }
        Ok(Self {
            raw,
            owned: true,
            _engine: core::marker::PhantomData,
        })
    }

    /// Appends a paint object to the end of the scene.
    ///
    /// Ownership of `paint` is transferred to the scene.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// paint handle.
    pub fn add<P: Paint>(&mut self, paint: P) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_scene_add(self.raw, paint.into_raw()) })
    }

    /// Inserts a paint object immediately before another paint already
    /// in the scene.
    ///
    /// Ownership of `target` is transferred to the scene. `at` must be
    /// a paint that is already part of this scene.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects either
    /// handle (for example, if `at` is not present in the scene).
    pub fn insert<P: Paint, Q: Paint>(&mut self, target: P, at: &Q) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_scene_insert(self.raw, target.into_raw(), at.raw()) })
    }

    /// Removes a single paint from the scene.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// paint handle.
    pub fn remove<P: Paint>(&mut self, paint: &P) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_scene_remove(self.raw, paint.raw()) })
    }

    /// Removes all paints from the scene.
    ///
    /// Wraps `tvg_scene_remove` with a null paint, which the C API
    /// interprets as "remove every paint".
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// request.
    pub fn clear(&mut self) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_scene_remove(self.raw, core::ptr::null_mut()) })
    }

    /// Removes all previously added scene effects.
    ///
    /// Restores the scene to its un-post-processed state.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// request.
    pub fn clear_effects(&mut self) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_scene_clear_effects(self.raw) })
    }

    /// Adds a Gaussian blur effect to the scene's effect pipeline.
    ///
    /// See [`GaussianBlur`] for the parameter layout. The effect is
    /// applied after the scene is rendered.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// parameters (notably `sigma <= 0`).
    pub fn add_gaussian_blur_effect(&mut self, params: GaussianBlur) -> Result<()> {
        let GaussianBlur {
            sigma,
            direction,
            border,
            quality,
        } = params;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_gaussian_blur(
                self.raw,
                sigma,
                direction.to_raw(),
                border.to_raw(),
                i32::from(quality),
            )
        })
    }

    /// Adds a drop shadow effect to the scene's effect pipeline.
    ///
    /// See [`DropShadow`] for the parameter layout. The effect is
    /// applied after the scene is rendered.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// parameters (notably `sigma <= 0`).
    pub fn add_drop_shadow_effect(&mut self, params: DropShadow) -> Result<()> {
        let DropShadow {
            color: Rgba { r, g, b, a },
            angle,
            distance,
            sigma,
            quality,
        } = params;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_drop_shadow(
                self.raw,
                i32::from(r),
                i32::from(g),
                i32::from(b),
                i32::from(a),
                angle,
                distance,
                sigma,
                i32::from(quality),
            )
        })
    }

    /// Adds a fill color effect, overriding the scene's content color.
    ///
    /// Each channel of `color` is in `0..=255`; the alpha channel acts
    /// as the fill opacity. The effect is applied after the scene is
    /// rendered.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// parameters.
    pub fn add_fill_effect(&mut self, color: Rgba) -> Result<()> {
        let Rgba { r, g, b, a } = color;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_fill(
                self.raw,
                i32::from(r),
                i32::from(g),
                i32::from(b),
                i32::from(a),
            )
        })
    }

    /// Adds a tint effect to the scene's effect pipeline.
    ///
    /// See [`Tint`] for the parameter layout. The effect is applied
    /// after the scene is rendered.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// parameters.
    pub fn add_tint_effect(&mut self, params: Tint) -> Result<()> {
        let Tint {
            black,
            white,
            intensity,
        } = params;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_tint(
                self.raw,
                i32::from(black.r),
                i32::from(black.g),
                i32::from(black.b),
                i32::from(white.r),
                i32::from(white.g),
                i32::from(white.b),
                intensity,
            )
        })
    }

    /// Adds a tritone color effect to the scene's effect pipeline.
    ///
    /// See [`Tritone`] for the parameter layout. The effect is applied
    /// after the scene is rendered.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if the engine rejects the
    /// parameters.
    pub fn add_tritone_effect(&mut self, params: Tritone) -> Result<()> {
        let Tritone {
            shadow,
            midtone,
            highlight,
            blend,
        } = params;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_tritone(
                self.raw,
                i32::from(shadow.r),
                i32::from(shadow.g),
                i32::from(shadow.b),
                i32::from(midtone.r),
                i32::from(midtone.g),
                i32::from(midtone.b),
                i32::from(highlight.r),
                i32::from(highlight.g),
                i32::from(highlight.b),
                i32::from(blend),
            )
        })
    }

    /// Adds a linear motion blur effect to the scene's effect pipeline.
    ///
    /// See [`MotionBlur`] for the parameter layout. The blur is
    /// centered: it spreads the content `distance / 2` units both ways
    /// along `angle`. The effect is applied after the scene is
    /// rendered.
    ///
    /// *Experimental in `ThorVG` (since 1.1.3); the API may change.*
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the engine rejects the request. Out-of-
    /// range parameters are clamped by the engine rather than
    /// rejected.
    pub fn add_motion_blur_effect(&mut self, params: MotionBlur) -> Result<()> {
        let MotionBlur {
            distance,
            angle,
            quality,
        } = params;
        Error::from_raw(unsafe {
            sys::tvg_scene_add_effect_motion_blur(self.raw, distance, angle, i32::from(quality))
        })
    }
}

impl crate::paint::sealed::Sealed for Scene<'_> {}

impl Paint for Scene<'_> {
    fn raw(&self) -> sys::Tvg_Paint {
        self.raw
    }

    fn into_raw(mut self) -> sys::Tvg_Paint {
        self.owned = false;
        self.raw
    }

    unsafe fn from_raw_paint(raw: sys::Tvg_Paint) -> Self {
        Self {
            raw,
            owned: true,
            _engine: core::marker::PhantomData,
        }
    }
}

impl Drop for Scene<'_> {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                sys::tvg_paint_rel(self.raw);
            }
        }
    }
}

impl core::fmt::Debug for Scene<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Scene").finish_non_exhaustive()
    }
}
