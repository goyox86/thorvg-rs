//! Color types shared across the public API.
//!
//! [`Rgb`] and [`Rgba`] are general-purpose 8-bit-per-channel value
//! types used by every part of the crate that names a color: shape
//! fill and stroke, scene effect parameters
//! ([`DropShadow`](crate::DropShadow), [`Tint`](crate::Tint),
//! [`Tritone`](crate::Tritone)), and any future color-bearing API.
//! Both are plain `Copy` PODs with `pub` fields, so struct-literal,
//! `..Default::default()`, and `new` construction all work.
//!
//! [`ColorSpace`] describes the pixel layout of a rendering buffer and
//! is named by the canvas `set_target` APIs.
//!
//! Wraps the [`ThorVG` C API](https://www.thorvg.org/c-native).

use thorvg_sys as sys;

/// An 8-bit-per-channel RGB color.
///
/// A plain `Copy` POD with `pub` fields, so struct-literal
/// construction (`Rgb { r, g, b }`), [`Default`], and [`Rgb::new`]
/// all work. Channel values range `0..=255`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Creates an [`Rgb`] from its red, green, and blue channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// An 8-bit-per-channel RGB color with an alpha channel.
///
/// A plain `Copy` POD with `pub` fields, so struct-literal
/// construction (`Rgba { r, g, b, a }`), [`Default`], and
/// [`Rgba::new`] all work. Channel values range `0..=255`, where
/// `a == 0` is fully transparent and `a == 255` is fully opaque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha (opacity) channel.
    pub a: u8,
}

impl Rgba {
    /// Creates an [`Rgba`] from its red, green, blue, and alpha
    /// channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// Pixel layout of a rendering buffer.
///
/// Names the byte order and alpha convention of a canvas target
/// buffer or of raw image data; passed to the canvas `set_target` APIs
/// and to [`Picture::load_raw`](crate::Picture::load_raw). The `A…8888`
/// variants are 32-bit-per-pixel formats where the `S` suffix denotes
/// straight (non-premultiplied) alpha and the unsuffixed variants use
/// premultiplied alpha; the `X…8888` variants are 32-bit opaque formats
/// whose top byte is unused; [`Grayscale8`](Self::Grayscale8) is a
/// single 8-bit channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColorSpace {
    /// Channels in alpha, blue, green, red order; premultiplied alpha.
    ABGR8888,
    /// Channels in alpha, red, green, blue order; premultiplied alpha.
    ARGB8888,
    /// Channels in alpha, blue, green, red order; straight
    /// (non-premultiplied) alpha.
    ABGR8888S,
    /// Channels in alpha, red, green, blue order; straight
    /// (non-premultiplied) alpha.
    ARGB8888S,
    /// Single 8-bit grayscale channel, one byte per pixel. (since
    /// `ThorVG` 1.0.7)
    Grayscale8,
    /// Opaque color in unused, blue, green, red order; the top byte is
    /// not treated as alpha.
    ///
    /// Accepted by [`Picture::load_raw`](crate::Picture::load_raw),
    /// where the image overwrites the pixels it fully covers instead
    /// of blending onto them (the top byte is copied through as is),
    /// and by the [`WgCanvas`](crate::WgCanvas) surface target. The
    /// software canvas rejects it as a target with
    /// [`Error::NotSupported`](crate::Error::NotSupported).
    ///
    /// *Experimental in `ThorVG` (since 1.1.3); the API may change.*
    XBGR8888,
    /// Opaque color in unused, red, green, blue order; the top byte is
    /// not treated as alpha.
    ///
    /// Accepted by [`Picture::load_raw`](crate::Picture::load_raw),
    /// where the image overwrites the pixels it fully covers instead
    /// of blending onto them (the top byte is copied through as is).
    /// The software canvas rejects it as a target with
    /// [`Error::NotSupported`](crate::Error::NotSupported).
    ///
    /// *Experimental in `ThorVG` (since 1.1.3); the API may change.*
    XRGB8888,
}

impl ColorSpace {
    pub(crate) fn to_raw(self) -> sys::Tvg_Colorspace {
        match self {
            ColorSpace::ABGR8888 => sys::Tvg_Colorspace::TVG_COLORSPACE_ABGR8888,
            ColorSpace::ARGB8888 => sys::Tvg_Colorspace::TVG_COLORSPACE_ARGB8888,
            ColorSpace::ABGR8888S => sys::Tvg_Colorspace::TVG_COLORSPACE_ABGR8888S,
            ColorSpace::ARGB8888S => sys::Tvg_Colorspace::TVG_COLORSPACE_ARGB8888S,
            ColorSpace::Grayscale8 => sys::Tvg_Colorspace::TVG_COLORSPACE_GRAYSCALE8,
            ColorSpace::XBGR8888 => sys::Tvg_Colorspace::TVG_COLORSPACE_XBGR8888,
            ColorSpace::XRGB8888 => sys::Tvg_Colorspace::TVG_COLORSPACE_XRGB8888,
        }
    }
}
