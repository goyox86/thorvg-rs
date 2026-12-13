//! Pictures: loading and displaying SVG, PNG, JPG, Lottie, and raw
//! images.
//!
//! Wraps the [`ThorVG` C API](https://www.thorvg.org/c-native).

use alloc::ffi::CString;

use crate::error::{Error, Result};
use crate::paint::Paint;
use thorvg_sys as sys;

/// Image filtering method used during scaling or transformation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FilterMethod {
    /// Smooth interpolation using surrounding pixels.
    Bilinear,
    /// Fast filtering using nearest-neighbor sampling.
    Nearest,
}

impl FilterMethod {
    fn to_raw(self) -> sys::Tvg_Filter_Method {
        match self {
            FilterMethod::Bilinear => sys::Tvg_Filter_Method::TVG_FILTER_METHOD_BILINEAR,
            FilterMethod::Nearest => sys::Tvg_Filter_Method::TVG_FILTER_METHOD_NEAREST,
        }
    }
}

/// Picture data format passed to [`Picture::load_data`].
///
/// Maps to the mime strings thorvg's loader manager recognises (see
/// `tvgLoaderMgr.cpp`).  Runtime availability of each loader
/// depends on the `thorvg-sys` features enabled (e.g. `svg`,
/// `png`, `lottie`); selecting a format whose loader isn't
/// compiled returns `Error::NonSupport`.
///
/// GIF is intentionally not represented here: thorvg's loader
/// manager has no mime string or extension for it (it is detected
/// by content sniffing only), so there is no mime value a
/// `MimeType::Gif` could carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MimeType {
    /// Scalable Vector Graphics (`svg`, `svg+xml`).
    Svg,
    /// PNG bitmap (`png`).
    Png,
    /// JPEG bitmap (`jpg`, `jpeg`).
    Jpg,
    /// WebP bitmap (`webp`).
    Webp,
    /// Lottie animation (`lot`, `lottie+json`).
    Lottie,
    /// Raw pixel buffer (`raw`).
    Raw,
    /// MP4 video (`mp4`), played through [`Video`](crate::Video).
    ///
    /// Requires the `video` feature on a platform with a `ThorVG` media
    /// backend (macOS / iOS); elsewhere loading reports an error.
    Mp4,
}

impl MimeType {
    fn as_c_str(self) -> &'static core::ffi::CStr {
        match self {
            MimeType::Svg => c"svg",
            MimeType::Png => c"png",
            MimeType::Jpg => c"jpg",
            MimeType::Webp => c"webp",
            MimeType::Lottie => c"lottie+json",
            MimeType::Raw => c"raw",
            MimeType::Mp4 => c"mp4",
        }
    }
}

/// A picture object for loading and displaying images (SVG, PNG, JPG, Lottie, etc.).
///
/// The lifetime `'eng` ties this picture to a [`Thorvg`](crate::Thorvg) engine
/// instance. Create pictures via [`Thorvg::picture()`](crate::Thorvg::picture).
///
/// # Thread Safety
///
/// `Picture` is [`Send`] but not [`Sync`].
pub struct Picture<'eng> {
    raw: sys::Tvg_Paint,
    owned: bool,
    /// Type-erased asset resolver, kept alive for the picture's
    /// lifetime.  The closure lives in its own `Box<F>` on the
    /// heap; `data` is a thin pointer to that allocation, which
    /// thorvg stores verbatim and feeds back to the monomorphized
    /// trampoline.  Moving the `Picture` does not invalidate the
    /// pointer because the closure stays at its heap address.
    /// `None` until [`set_asset_resolver`](Self::set_asset_resolver) is called.
    resolver: Option<ErasedResolver>,
    _engine: core::marker::PhantomData<&'eng ()>,
}

/// Owning, type-erased handle to a heap-allocated resolver closure.
///
/// Avoids the `Box<Box<dyn ...>>` double-indirection a `dyn` resolver
/// would require: each `set_asset_resolver::<F>` call monomorphizes
/// its own trampoline that casts the thin `data` pointer back to
/// `*mut F` directly, and `drop_fn` reconstructs the original
/// `Box<F>` so the right `Drop` runs.
struct ErasedResolver {
    /// Thin pointer to a heap-allocated `F` produced by
    /// `Box::into_raw(Box::<F>::new(...))`.
    data: core::ptr::NonNull<()>,
    /// Reconstructs and drops the original `Box<F>`.  Set to the
    /// monomorphized `drop_resolver::<F>` at construction so the
    /// concrete type is preserved across erasure.
    drop_fn: unsafe fn(core::ptr::NonNull<()>),
}

impl Drop for ErasedResolver {
    fn drop(&mut self) {
        // SAFETY: `data` was produced by `Box::<F>::into_raw` and
        // `drop_fn` was set to `drop_resolver::<F>` for the same
        // `F` at construction time, so the cast inside is sound.
        unsafe { (self.drop_fn)(self.data) }
    }
}

// SAFETY: `set_asset_resolver` requires `F: Send`, so the boxed
// closure behind `data` is `Send`.  `drop_fn` is a plain function
// pointer.
unsafe impl Send for ErasedResolver {}

/// Monomorphized destructor used by [`ErasedResolver`] to drop the
/// original `Box<F>` behind the erased `data` pointer.
unsafe fn drop_resolver<F>(data: core::ptr::NonNull<()>) {
    // SAFETY: caller guarantees `data` originated from
    // `Box::<F>::into_raw` for this same `F`.
    drop(unsafe { alloc::boxed::Box::from_raw(data.as_ptr().cast::<F>()) });
}

// SAFETY: `Picture` exclusively owns (or borrows) a heap-allocated `ThorVG`
// paint handle.  Shared global state is mutex-protected in C++.  Sole
// ownership transfer to another thread is safe.
unsafe impl Send for Picture<'_> {}

impl Picture<'_> {
    /// Creates a new Picture object.
    pub(crate) fn new() -> Result<Self> {
        let raw = unsafe { sys::tvg_picture_new() };
        if raw.is_null() {
            return Err(Error::FailedAllocation);
        }
        Ok(Self {
            raw,
            owned: true,
            resolver: None,
            _engine: core::marker::PhantomData,
        })
    }

    /// Wraps an existing raw paint pointer.
    ///
    /// # Safety
    /// The pointer must be a valid `Tvg_Paint` of type Picture.
    pub(crate) unsafe fn from_raw(raw: sys::Tvg_Paint, owned: bool) -> Self {
        Self {
            raw,
            owned,
            resolver: None,
            _engine: core::marker::PhantomData,
        }
    }

    /// Loads a picture from a file path string.
    ///
    /// The loader is chosen from the file extension. `ThorVG` caches the
    /// decoded data keyed by `path`, so reloading the same file reuses
    /// the cached result.
    ///
    /// # Runtime requirements
    ///
    /// thorvg reads the file with the C runtime (`fopen`/`fread`), so
    /// this requires a working filesystem at runtime even though it
    /// compiles under `no_std`. On bare-metal targets with no libc
    /// filesystem it returns an error; embed the asset and use
    /// [`load_data`](Self::load_data) instead.
    ///
    /// # Errors
    ///
    /// - [`Error::InvalidArguments`] if `path` is empty or contains an
    ///   interior NUL byte, or the file cannot be opened or decoded by
    ///   any loader (including an unrecognised extension).
    /// - [`Error::NotSupported`] if the extension is recognised but its
    ///   loader (or file I/O) was not compiled in.
    pub fn load_from_str(&mut self, path: &str) -> Result<()> {
        let c_path = CString::new(path)?;
        Error::from_raw(unsafe { sys::tvg_picture_load(self.raw, c_path.as_ptr()) })
    }

    /// Loads a picture from a file path.
    ///
    /// Lossy-converts `path` to a string and forwards to
    /// [`load_from_str`](Self::load_from_str).
    ///
    /// # Errors
    ///
    /// Same conditions as [`load_from_str`](Self::load_from_str).
    #[cfg(feature = "std")]
    pub fn load<P: AsRef<std::path::Path>>(&mut self, path: P) -> Result<()> {
        self.load_from_str(&path.as_ref().to_string_lossy())
    }

    /// Loads a picture from memory, copying `data` into thorvg.
    ///
    /// `mime` selects the loader (see [`MimeType`]). `resource_path`
    /// is the base directory for SVG external assets; pass `None`
    /// for self-contained content. Because `copy` is `true`, the
    /// caller's `data` may be freed as soon as this returns.
    ///
    /// To hand thorvg a buffer without copying it, use
    /// [`load_data_static`](Self::load_data_static).
    ///
    /// # Errors
    ///
    /// - [`Error::InvalidArguments`] if `data` is empty or malformed for
    ///   `mime`, or `resource_path` contains an interior NUL byte.
    /// - [`Error::NotSupported`] if the loader for `mime` was not
    ///   compiled in.
    pub fn load_data(
        &mut self,
        data: &[u8],
        mime: MimeType,
        resource_path: Option<&str>,
    ) -> Result<()> {
        load_data_inner(self.raw, data.as_ptr(), data.len(), mime, resource_path, /* copy = */ true)
    }

    /// Loads a picture from memory without copying, handing `data` to
    /// thorvg for good.
    ///
    /// thorvg keeps reading `data` for as long as the picture (or a
    /// duplicate of it) exists, and some loaders modify it: the Lottie
    /// loader parses JSON in place. It also expects the text formats to
    /// be NUL-terminated, so `data` must end with a `0` byte, which is
    /// not part of the content. Hence `&'static mut`: obtain one from
    /// `Box::leak`, or from a `StaticCell`-style cell on embedded
    /// targets. Data in read-only memory, such as `include_bytes!`, has
    /// to be copied, which is what [`load_data`](Self::load_data) does.
    ///
    /// ```
    /// # let engine = thorvg::Thorvg::init(0).unwrap();
    /// # let mut pic = engine.picture().unwrap();
    /// let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
    /// let mut buf = svg.to_vec();
    /// buf.push(0);
    /// pic.load_data_static(buf.leak(), thorvg::MimeType::Svg, None).unwrap();
    /// ```
    ///
    /// # Errors
    ///
    /// - [`Error::InvalidArguments`] if `data` does not end with a `0`
    ///   byte, or for any reason [`load_data`](Self::load_data) gives.
    /// - [`Error::NotSupported`] as for [`load_data`](Self::load_data).
    ///
    /// # Compile-time safety
    ///
    /// ```compile_fail,E0597
    /// let engine = thorvg::Thorvg::init(0).unwrap();
    /// let mut pic = engine.picture().unwrap();
    /// let mut local = vec![0u8; 32];
    /// pic.load_data_static(&mut local, thorvg::MimeType::Svg, None).unwrap();
    /// // error[E0597]: `local` does not live long enough
    /// ```
    pub fn load_data_static(
        &mut self,
        data: &'static mut [u8],
        mime: MimeType,
        resource_path: Option<&str>,
    ) -> Result<()> {
        // The SVG and Lottie loaders `strlen` borrowed input (the copying
        // path appends the terminator itself), so it must carry one.
        let Some((&mut 0, content)) = data.split_last_mut() else {
            return Err(Error::InvalidArguments);
        };
        // `as_mut_ptr`: thorvg may write through this pointer.
        let len = content.len();
        load_data_inner(self.raw, content.as_mut_ptr().cast_const(), len, mime, resource_path, false)
    }

    /// Loads raw image data (a `w` x `h` pixel buffer), copying `data`
    /// into thorvg.
    ///
    /// Each element of `data` is one 32-bit pixel interpreted per `cs`,
    /// laid out row-major with no padding; `data` must therefore hold
    /// at least `w * h` elements. Because `copy` is `true`, the
    /// caller's buffer may be freed as soon as this returns.
    ///
    /// For zero-copy loading of `'static` buffers, use
    /// [`load_raw_static`](Self::load_raw_static).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if `w * h` overflows `u64`
    /// or if `data` is shorter than `w * h` — both checked by the
    /// wrapper before the FFI call, since thorvg's raw loader
    /// `memcpy`s `w * h` pixels unchecked. `ThorVG` additionally returns
    /// [`Error::InvalidArguments`] if `w` or `h` is zero.
    pub fn load_raw(
        &mut self,
        data: &[u32],
        w: u32,
        h: u32,
        cs: crate::ColorSpace,
    ) -> Result<()> {
        load_raw_inner(self.raw, data.as_ptr(), data.len(), w, h, cs, /* copy = */ true)
    }

    /// Loads raw image data without copying, handing `data` to thorvg
    /// for good.
    ///
    /// thorvg keeps reading `data` for as long as the picture (or a
    /// duplicate of it) exists, and converts it in place when its
    /// channel order differs from the canvas's or its alpha is straight
    /// (`*S` colorspaces), so the buffer's contents change. Hence
    /// `&'static mut`: obtain one from `Box::leak`, or from a
    /// `StaticCell`-style cell on embedded targets. Layout requirements
    /// match [`load_raw`](Self::load_raw); for rows with padding, use
    /// [`load_pixels_static`](Self::load_pixels_static).
    ///
    /// # Errors
    ///
    /// Same conditions as [`load_raw`](Self::load_raw).
    pub fn load_raw_static(
        &mut self,
        data: &'static mut [u32],
        w: u32,
        h: u32,
        cs: crate::ColorSpace,
    ) -> Result<()> {
        // `as_mut_ptr`: thorvg may write through this pointer.
        let len = data.len();
        load_raw_inner(self.raw, data.as_mut_ptr().cast_const(), len, w, h, cs, /* copy = */ false)
    }

    /// Loads raw image data whose rows may be padded, without copying,
    /// handing `data` to thorvg for good.
    ///
    /// Rows start `stride` pixels apart, and each holds `w` pixels
    /// followed by padding. `data` must hold `stride * h` elements, the
    /// last row's padding included. Ownership works as in
    /// [`load_raw_static`](Self::load_raw_static): thorvg keeps the
    /// buffer and may convert it in place.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArguments`] if `w` or `h` is zero,
    /// `stride` is less than `w`, or `data` is shorter than
    /// `stride * h`.
    pub fn load_pixels_static(
        &mut self,
        data: &'static mut [u32],
        stride: u32,
        w: u32,
        h: u32,
        cs: crate::ColorSpace,
    ) -> Result<()> {
        // thorvg walks `w` pixels of every row in place; require whole
        // rows so wide SIMD loops stay inside the buffer too.
        let needed = u64::from(stride) * u64::from(h);
        if stride < w || (data.len() as u64) < needed {
            return Err(Error::InvalidArguments);
        }
        Error::from_raw(unsafe {
            sys::tvg_picture_load_pixels(
                self.raw,
                // `as_mut_ptr`: thorvg may write through this pointer.
                data.as_mut_ptr().cast_const(),
                stride,
                w,
                h,
                cs.to_raw(),
                /* user_owned = */ true,
            )
        })
    }

    /// Resizes the picture content to fit `w` x `h`, preserving aspect
    /// ratio.
    ///
    /// A scale factor is computed for each dimension and the smaller of
    /// the two is applied to both, so the content fits within the
    /// requested box without distortion.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn set_size(&mut self, w: f32, h: f32) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_picture_set_size(self.raw, w, h) })
    }

    /// Returns the size of the loaded picture as `(width, height)` in
    /// pixels.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn size(&self) -> Result<(f32, f32)> {
        let (mut w, mut h) = (0.0f32, 0.0f32);
        Error::from_raw(unsafe { sys::tvg_picture_get_size(self.raw, &raw mut w, &raw mut h) })?;
        Ok((w, h))
    }

    /// Sets the normalized origin point, in `0.0..=1.0` coordinates
    /// relative to the picture's bounds.
    ///
    /// `(0.0, 0.0)` is the top-left corner, `(0.5, 0.5)` the center,
    /// and `(1.0, 1.0)` the bottom-right. The origin is the reference
    /// point used when positioning and transforming the picture.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn set_origin(&mut self, x: f32, y: f32) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_picture_set_origin(self.raw, x, y) })
    }

    /// Returns the normalized origin point as `(x, y)`.
    ///
    /// See [`set_origin`](Self::set_origin) for the coordinate
    /// convention.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn origin(&self) -> Result<(f32, f32)> {
        let (mut x, mut y) = (0.0f32, 0.0f32);
        Error::from_raw(unsafe { sys::tvg_picture_get_origin(self.raw, &raw mut x, &raw mut y) })?;
        Ok((x, y))
    }

    /// Sets the image filtering method applied when the picture is
    /// scaled or transformed.
    ///
    /// The default is [`FilterMethod::Bilinear`].
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn set_filter(&mut self, method: FilterMethod) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_picture_set_filter(self.raw, method.to_raw()) })
    }

    /// Enables or disables accessible mode.
    ///
    /// When enabled, the picture maintains an internal mapping of
    /// ID-accessible nodes (such as SVG elements), making
    /// [`get_paint`](Self::get_paint) lookups more efficient.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the underlying engine reports a failure.
    pub fn set_accessible(&mut self, accessible: bool) -> Result<()> {
        Error::from_raw(unsafe { sys::tvg_picture_set_accessible(self.raw, accessible) })
    }

    /// Installs a Rust closure as the external-asset resolver.
    ///
    /// thorvg invokes `resolver` whenever the loaded document
    /// references an external image.  The closure receives the
    /// requested asset src and returns either the resolved bytes
    /// paired with a [`MimeType`], or `None` to signal that the asset
    /// cannot be supplied.
    ///
    /// Only image assets reach the closure. `ThorVG` also routes font
    /// requests (e.g. Lottie text layers) through the resolver, but
    /// those target a text object rather than a picture, so they are
    /// declined and left to `ThorVG`'s built-in font resolution.
    ///
    /// The closure is stored inside this `Picture` and lives for
    /// the picture's lifetime; calling `set_asset_resolver` again
    /// replaces the previous closure (and drops it). A loaded picture
    /// handed to a canvas or scene keeps its resolver in thorvg, so the
    /// closure is then leaked rather than freed.
    ///
    /// *Experimental in `ThorVG`; the API may change.*
    ///
    /// Must be called **before** [`Picture::load`] /
    /// [`Picture::load_from_str`]: installing a resolver after the
    /// document is loaded has no effect on that document's assets, and
    /// thorvg reports it as [`Error::InsufficientCondition`]. thorvg
    /// first resolves each asset itself (embedded data, then the
    /// referenced file) and asks the closure only when that fails. To
    /// ask the closure first, use
    /// [`set_overriding_asset_resolver`](Self::set_overriding_asset_resolver).
    ///
    /// ```ignore
    /// pic.set_asset_resolver(|src| {
    ///     let bytes = my_loader.fetch(src)?;
    ///     Some((bytes, thorvg::MimeType::Png))
    /// })?;
    /// pic.load_from_str("scene.svg")?;
    /// ```
    ///
    /// # Panics
    ///
    /// A panic from `resolver` does not propagate across the C/C++
    /// boundary. Under the `std` feature it is caught and treated as an
    /// unresolved asset (returns `None`); in `no_std` builds, which the
    /// crate docs require to use `panic = "abort"`, the panic aborts
    /// the process.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InsufficientCondition`] if the picture is
    /// already loaded.
    pub fn set_asset_resolver<F>(&mut self, resolver: F) -> Result<()>
    where
        F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
    {
        self.install_asset_resolver(resolver, /* fallback = */ true)
    }

    /// Installs a Rust closure as an external-asset resolver that
    /// thorvg asks before resolving the asset itself.
    ///
    /// thorvg falls back to its own resolution (the referenced file)
    /// only when the closure returns `None`. Embedded asset data is
    /// still loaded without asking the closure. In every other respect
    /// this matches [`set_asset_resolver`](Self::set_asset_resolver):
    /// only image assets reach the closure, it must be installed before
    /// loading, and installing it replaces any previous resolver.
    ///
    /// *Experimental in `ThorVG` (since 1.1.4); the API may change.*
    ///
    /// # Panics
    ///
    /// See [`set_asset_resolver`](Self::set_asset_resolver).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InsufficientCondition`] if the picture is
    /// already loaded.
    pub fn set_overriding_asset_resolver<F>(&mut self, resolver: F) -> Result<()>
    where
        F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
    {
        self.install_asset_resolver(resolver, /* fallback = */ false)
    }

    fn install_asset_resolver<F>(&mut self, resolver: F, fallback: bool) -> Result<()>
    where
        F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
    {
        // Heap-allocate the concrete closure and hand thorvg a thin
        // pointer to it.  No `dyn`, no double box: the monomorphized
        // `resolver_trampoline::<F>` casts the pointer back to
        // `*mut F` and calls `F` directly.
        let boxed: alloc::boxed::Box<F> = alloc::boxed::Box::new(resolver);
        let raw_f: *mut F = alloc::boxed::Box::into_raw(boxed);
        // SAFETY: `Box::into_raw` never returns null.
        let data = unsafe { core::ptr::NonNull::new_unchecked(raw_f.cast::<()>()) };
        let new = ErasedResolver {
            data,
            drop_fn: drop_resolver::<F>,
        };
        // Register the new closure before dropping the old one. thorvg
        // replaces its stored pointer only on success (it refuses once
        // the picture is loaded), so on failure it still points at the
        // old closure, which must stay alive; on success it no longer
        // references the old one.
        Error::from_raw(unsafe {
            sys::tvg_picture_set_asset_resolver(
                self.raw,
                Some(resolver_trampoline::<F>),
                data.as_ptr().cast::<core::ffi::c_void>(),
                fallback,
            )
        })?;
        // SAFETY: `data` now lives in `self.resolver`; `Picture::Drop`
        // unregisters the resolver before that allocation is freed.
        self.resolver = Some(new);
        Ok(())
    }

    /// Drops the resolver closure without unregistering it.
    ///
    /// For an owner that has just destroyed the C picture (an animation
    /// deletes its own), after which thorvg cannot call the closure and
    /// the handle must not be touched.
    pub(crate) fn drop_resolver_after_release(&mut self) {
        self.resolver = None;
    }

    /// Removes any previously installed asset resolver.
    ///
    /// Unregisters the callback from thorvg and drops the stored
    /// closure. Calling this when no resolver is installed is a no-op.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InsufficientCondition`] if the picture is
    /// already loaded; thorvg then keeps the resolver, so the closure
    /// stays installed too.
    pub fn clear_asset_resolver(&mut self) -> Result<()> {
        Error::from_raw(unsafe {
            sys::tvg_picture_set_asset_resolver(self.raw, None, core::ptr::null_mut(), false)
        })?;
        // Only now that thorvg has let go of the pointer (it refuses
        // once the picture is loaded) is it safe to free the closure.
        self.resolver = None;
        Ok(())
    }

    /// Retrieves a paint object from the picture scene by its unique ID.
    ///
    /// The returned [`BorrowedPaint`](crate::paint::BorrowedPaint) is owned
    /// by the picture's scene graph; its lifetime is tied to `&self`, so it
    /// cannot outlive the picture.  Use
    /// [`BorrowedPaint::paint_type`](crate::paint::BorrowedPaint::paint_type)
    /// to dispatch on the runtime type.
    pub fn get_paint(&self, id: u32) -> Option<crate::paint::BorrowedPaint<'_>> {
        let raw = unsafe { sys::tvg_picture_get_paint(self.raw, id) };
        if raw.is_null() {
            None
        } else {
            // SAFETY: `raw` is owned by `self`'s scene graph and is
            // valid for as long as `&self` is borrowed.
            Some(unsafe { crate::paint::BorrowedPaint::from_raw(raw) })
        }
    }
}

impl crate::paint::sealed::Sealed for Picture<'_> {}

impl Paint for Picture<'_> {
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
            resolver: None,
            _engine: core::marker::PhantomData,
        }
    }
}

impl Drop for Picture<'_> {
    fn drop(&mut self) {
        // thorvg keeps a pointer to the resolver closure until the C
        // picture is gone or the resolver is detached, and it refuses to
        // detach once the picture is loaded. Free the closure only after
        // one of the two.
        let resolver = self.resolver.take();
        if self.owned {
            unsafe {
                sys::tvg_paint_rel(self.raw);
            }
            drop(resolver);
        } else if let Some(resolver) = resolver {
            // A canvas or scene owns the C picture now, and it may
            // outlive this wrapper. If thorvg refuses to detach, it may
            // still call the closure: leak it rather than free it.
            let r = unsafe {
                sys::tvg_picture_set_asset_resolver(self.raw, None, core::ptr::null_mut(), false)
            };
            if r != sys::Tvg_Result::TVG_RESULT_SUCCESS {
                core::mem::forget(resolver);
            }
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn load_data_inner(
    raw: sys::Tvg_Paint,
    data: *const u8,
    len: usize,
    mime: MimeType,
    resource_path: Option<&str>,
    copy: bool,
) -> Result<()> {
    let c_rpath = resource_path.map(CString::new).transpose()?;
    let rpath_ptr = c_rpath.as_ref().map_or(core::ptr::null(), |c| c.as_ptr());
    Error::from_raw(unsafe {
        sys::tvg_picture_load_data(
            raw,
            data.cast::<core::ffi::c_char>(),
            len as u32,
            mime.as_c_str().as_ptr(),
            rpath_ptr,
            copy,
        )
    })
}

fn load_raw_inner(
    raw: sys::Tvg_Paint,
    data: *const u32,
    len: usize,
    w: u32,
    h: u32,
    cs: crate::ColorSpace,
    copy: bool,
) -> Result<()> {
    // thorvg's `RawLoader::open` does an unchecked `memcpy` of
    // `w * h * sizeof(u32)` from the supplied pointer (see upstream
    // `tvgRawLoader.cpp`).  Guarantee here that `data` actually has
    // that many elements before crossing the FFI boundary.
    //
    // Same pattern as `SwCanvas::set_target`: compute in `u64` so the
    // `u32 * u32` product cannot wrap and slip a too-small buffer past
    // the check.
    let Some(needed) = u64::from(w).checked_mul(u64::from(h)) else {
        return Err(Error::InvalidArguments);
    };
    if (len as u64) < needed {
        return Err(Error::InvalidArguments);
    }
    Error::from_raw(unsafe { sys::tvg_picture_load_raw(raw, data, w, h, cs.to_raw(), copy) })
}

/// FFI trampoline that bridges thorvg's C callback to the boxed
/// Rust closure stored in [`Picture::resolver`].  Monomorphized on
/// the concrete closure type `F`, so the call site dispatches
/// directly (no `dyn` vtable, no double indirection): `data` is the
/// thin `*mut F` produced by [`Picture::set_asset_resolver`].
unsafe extern "C" fn resolver_trampoline<F>(
    paint: sys::Tvg_Paint,
    src: *const core::ffi::c_char,
    data: *mut core::ffi::c_void,
) -> bool
where
    F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
{
    if data.is_null() || src.is_null() {
        return false;
    }
    // Font requests pass a Text paint; loading picture data into it
    // would reinterpret the Text as a Picture and corrupt it.
    let mut kind = sys::Tvg_Type::TVG_TYPE_UNDEF;
    let r = unsafe { sys::tvg_paint_get_type(paint, &raw mut kind) };
    if r != sys::Tvg_Result::TVG_RESULT_SUCCESS || kind != sys::Tvg_Type::TVG_TYPE_PICTURE {
        return false;
    }
    let f = unsafe { &mut *data.cast::<F>() };
    let src_str = unsafe { core::ffi::CStr::from_ptr(src) }.to_string_lossy();
    // SAFETY: user closure runs in Rust context; a panic here would
    // unwind across the C++ caller above us, which is UB.  Catch and
    // convert to a "not resolved" return.  In `no_std` builds the
    // crate-level docs require `panic = "abort"`, which makes panic
    // termination strictly safer (the process is gone before unwinding
    // could reach the FFI boundary).
    let resolved = invoke_resolver::<F>(f, &src_str);
    let Some((bytes, mime)) = resolved else {
        return false;
    };
    // Copy into thorvg so the consumer's Vec can drop after return.
    #[allow(clippy::cast_possible_truncation)]
    let r = unsafe {
        sys::tvg_picture_load_data(
            paint,
            bytes.as_ptr().cast::<core::ffi::c_char>(),
            bytes.len() as u32,
            mime.as_c_str().as_ptr(),
            core::ptr::null(),
            true,
        )
    };
    r == sys::Tvg_Result::TVG_RESULT_SUCCESS
}

#[cfg(feature = "std")]
fn invoke_resolver<F>(f: &mut F, src: &str) -> Option<(alloc::vec::Vec<u8>, MimeType)>
where
    F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
{
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(src))).unwrap_or(None)
}

#[cfg(not(feature = "std"))]
fn invoke_resolver<F>(f: &mut F, src: &str) -> Option<(alloc::vec::Vec<u8>, MimeType)>
where
    F: FnMut(&str) -> Option<(alloc::vec::Vec<u8>, MimeType)> + Send + 'static,
{
    // `no_std` users are required to build with `panic = "abort"`
    // (see crate docs).  An aborting panic cannot cross the FFI
    // boundary, so no `catch_unwind` is needed.
    f(src)
}

impl core::fmt::Debug for Picture<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Picture").finish_non_exhaustive()
    }
}
