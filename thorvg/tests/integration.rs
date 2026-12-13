//! Integration tests for the public `thorvg` API.
//!
//! These are black-box tests: they depend on the crate exactly as a
//! downstream user does (`use thorvg::*`) and touch only the public
//! surface — none reach into crate-private items, which is why they
//! live here rather than in `#[cfg(test)]` modules inside `src/`.
//!
//! # Why a single file (not one per source module)
//!
//! Cargo compiles and links **each** `tests/*.rs` as its own separate
//! test binary.  This crate links `thorvg-sys`, which statically
//! embeds the entire ThorVG C++ engine — a large archive.  Splitting
//! these tests across several `tests/` files would relink that whole
//! engine once per file, multiplying link time for no benefit.
//! Keeping every test in this one file links the engine exactly once.
//! (It also gives the cross-cutting tests — canvas + shape + scene,
//! trait dispatch, ownership transfer between paint types — a single
//! natural home, and lets the `threads`-feature gate below cover the
//! whole suite with one attribute.)
//!
//! `extern crate alloc;` is retained so the test bodies keep the
//! `alloc::`-qualified paths from when this suite was an in-crate
//! `#![no_std]` module; `alloc` is available unchanged inside the
//! `std`-linked test binary.
#![cfg(feature = "threads")]
#![allow(clippy::cast_precision_loss)]

extern crate alloc;

use alloc::vec;
use thorvg::*;

// ── Engine & Version ───────────────────────────────────────────────

#[test]
fn test_init_and_version() {
    let _engine = Thorvg::init(0).expect("Failed to init ThorVG");
    let (major, _minor, _micro, version_str) = Thorvg::version().expect("Failed to get version");
    assert!(major >= 1);
    assert!(!version_str.is_empty());
}

// `Thorvg::init` takes a thread count only when the `threads` feature is
// enabled; without it, the signature collapses to `init()` so callers cannot
// request a count the engine cannot honor.
#[test]
fn test_init_signature_with_threads() {
    let engine = Thorvg::init(0).expect("init(0) should succeed");
    drop(engine);
    let _engine = Thorvg::init(2).expect("init(2) should succeed");
}

// ── Canvas Lifecycle ───────────────────────────────────────────────

#[test]
fn test_canvas_create_destroy() {
    let engine = Thorvg::init(0).unwrap();
    // Canvas should be created and dropped without issues
    let canvas = engine.sw_canvas(EngineOption::Default);
    assert!(canvas.is_ok());
    // Implicit drop here
}

#[test]
fn test_canvas_trait_generic_dispatch() {
    // The `Canvas` trait lets generic code accept any canvas type.
    // Verify that dispatch through the trait actually reaches the
    // underlying C functions on the concrete `SwCanvas` impl.
    fn finalise<C: Canvas>(c: &mut C) -> Result<()> {
        c.draw(true)?;
        c.sync()
    }

    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 50 * 50];
    unsafe { canvas.set_target(&mut buffer, 50, 50, 50, ColorSpace::ABGR8888) }.unwrap();

    let mut shape = engine.shape().unwrap();
    shape.append_rect(Rect::new(0.0, 0.0, 25.0, 25.0)).unwrap();
    shape.set_fill_color(Rgba::new(0, 255, 0, 255)).unwrap();
    canvas.add(shape).unwrap();

    // The trait-bound function compiles only because `SwCanvas`
    // implements `Canvas`; the inherent methods (`draw`, `sync`)
    // would not be reachable through `<C as Canvas>` otherwise.
    finalise(&mut canvas).unwrap();

    assert!(buffer.iter().any(|&px| px != 0));
}

#[test]
fn test_engine_option_round_trip() {
    // `EngineOption` mirrors the C++ `enum struct EngineOption`
    // exactly: mutually-exclusive values, compared by the engine by
    // value rather than as a bitmask.  Verify the derived `Default`
    // matches the `Default` variant and that every variant reaches the
    // engine end-to-end (the C ABI accepts it and the engine returns a
    // non-null canvas).  `Aliased` was re-introduced upstream in
    // ThorVG 1.0.6.
    assert_eq!(EngineOption::default(), EngineOption::Default);

    let engine = Thorvg::init(0).unwrap();
    for opt in [
        EngineOption::None,
        EngineOption::Default,
        EngineOption::SmartRender,
        EngineOption::Aliased,
    ] {
        assert!(engine.sw_canvas(opt).is_ok(), "sw_canvas rejected {opt:?}");
    }
}

#[test]
fn test_canvas_draw_shape() {
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let (width, height) = (100u32, 100u32);
    let mut buffer = vec![0u32; (width * height) as usize];

    unsafe { canvas.set_target(&mut buffer, width, width, height, ColorSpace::ABGR8888) }.unwrap();

    let mut shape = engine.shape().unwrap();
    shape
        .append_rect(Rect::new(10.0, 10.0, 50.0, 50.0))
        .unwrap();
    shape.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();

    canvas.add(shape).unwrap(); // ownership transferred
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();

    assert!(
        buffer.iter().any(|&px| px != 0),
        "Expected non-empty render output"
    );
}

#[test]
fn test_canvas_clear_all() {
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 100 * 100];
    unsafe { canvas.set_target(&mut buffer, 100, 100, 100, ColorSpace::ABGR8888) }.unwrap();

    // Push multiple shapes
    for _ in 0..5 {
        let mut s = engine.shape().unwrap();
        s.append_rect(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
        s.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
        canvas.add(s).unwrap();
    }

    // Clear all — should not double-free anything
    canvas.clear().unwrap();

    // Canvas should still be usable after clearing
    let mut s = engine.shape().unwrap();
    s.append_rect(Rect::new(0.0, 0.0, 50.0, 50.0)).unwrap();
    s.set_fill_color(Rgba::new(0, 255, 0, 255)).unwrap();
    canvas.add(s).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();
}

#[test]
fn test_sw_canvas_set_target_rejects_stride_below_width() {
    // `stride` is the row pitch; it must be `>= width` or rows would
    // overlap.  The wrapper rejects this before handing the buffer to
    // thorvg so the failure mode is a clean `InvalidArguments` instead
    // of an in-engine out-of-bounds write.
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 100 * 100];
    let err = unsafe { canvas.set_target(&mut buffer, 50, 100, 100, ColorSpace::ABGR8888) }
        .expect_err("stride < width must be rejected");
    assert_eq!(err, Error::InvalidArguments);
}

#[test]
fn test_sw_canvas_set_target_rejects_undersized_buffer() {
    // `stride * height` exceeds the buffer length — must be rejected
    // before reaching the C engine.
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 10]; // only 10 pixels
    let err = unsafe { canvas.set_target(&mut buffer, 100, 100, 100, ColorSpace::ABGR8888) }
        .expect_err("undersized buffer must be rejected");
    assert_eq!(err, Error::InvalidArguments);
}

#[test]
fn test_sw_canvas_set_target_rejects_stride_height_overflow() {
    // `stride * height` would overflow `u32`; the u64-checked
    // multiplication in the wrapper must catch this rather than wrap
    // around and pass an artificially small "needed" size.
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 100];
    let err = unsafe {
        canvas.set_target(
            &mut buffer,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            ColorSpace::ABGR8888,
        )
    }
    .expect_err("u32 overflow on stride*height must be rejected");
    assert_eq!(err, Error::InvalidArguments);
}

// ── Shape Ownership ────────────────────────────────────────────────

#[test]
fn test_shape_ownership_transfer_to_canvas() {
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 100 * 100];
    unsafe { canvas.set_target(&mut buffer, 100, 100, 100, ColorSpace::ABGR8888) }.unwrap();

    let mut shape = engine.shape().unwrap();
    shape.append_rect(Rect::new(0.0, 0.0, 50.0, 50.0)).unwrap();
    shape.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();

    // Transfer ownership — shape should NOT be freed by Rust
    canvas.add(shape).unwrap();
    // shape is consumed, canvas owns it, drop of canvas frees it
}

#[test]
fn test_shape_ownership_transfer_to_scene() {
    let engine = Thorvg::init(0).unwrap();
    let mut scene = engine.scene().unwrap();

    let mut s1 = engine.shape().unwrap();
    s1.append_rect(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
    s1.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();

    let mut s2 = engine.shape().unwrap();
    s2.append_circle(Circle::new(50.0, 50.0, 20.0)).unwrap();
    s2.set_fill_color(Rgba::new(0, 0, 255, 255)).unwrap();

    scene.add(s1).unwrap();
    scene.add(s2).unwrap();

    // Scene dropped here — must free both shapes without double-free
}

#[test]
fn test_shape_not_transferred_is_freed() {
    let engine = Thorvg::init(0).unwrap();
    // Shape created but never pushed to canvas/scene — Rust must free it
    let mut shape = engine.shape().unwrap();
    shape
        .append_rect(Rect::new(0.0, 0.0, 100.0, 100.0))
        .unwrap();
    shape.set_fill_color(Rgba::new(255, 255, 0, 255)).unwrap();
    shape.set_stroke_width(3.0).unwrap();
    shape.set_stroke_color(Rgba::new(0, 0, 0, 255)).unwrap();
    // Dropped here — must be freed by Paint::rel
}

// ── Gradient Ownership ─────────────────────────────────────────────

#[test]
fn test_gradient_ownership_transfer_to_shape() {
    let engine = Thorvg::init(0).unwrap();

    let mut grad = engine.linear_gradient().unwrap();
    grad.set_bounds(0.0, 0.0, 100.0, 100.0).unwrap();
    grad.set_color_stops(&[
        ColorStop { offset: 0.0, color: Rgba::new(255, 0, 0, 255) },
        ColorStop { offset: 1.0, color: Rgba::new(0, 0, 255, 255) },
    ])
    .unwrap();

    let mut shape = engine.shape().unwrap();
    shape
        .append_rect(Rect::new(0.0, 0.0, 100.0, 100.0))
        .unwrap();
    // Gradient ownership transferred to shape
    shape.set_linear_gradient(grad).unwrap();
    // Shape dropped here — must free gradient too
}

#[test]
fn test_gradient_not_transferred_is_freed() {
    let engine = Thorvg::init(0).unwrap();
    // Gradient created but never given to a shape
    let mut grad = engine.radial_gradient().unwrap();
    grad.set_radial(50.0, 50.0, 30.0, 50.0, 50.0, 0.0).unwrap();
    grad.set_color_stops(&[
        ColorStop { offset: 0.0, color: Rgba::new(255, 255, 255, 255) },
        ColorStop { offset: 1.0, color: Rgba::new(0, 0, 0, 255) },
    ])
    .unwrap();
    // Dropped here — must be freed by gradient_del
}

#[test]
fn test_gradient_duplicate() {
    let engine = Thorvg::init(0).unwrap();

    let mut grad = engine.linear_gradient().unwrap();
    grad.set_bounds(0.0, 0.0, 200.0, 200.0).unwrap();
    grad.set_color_stops(&[
        ColorStop { offset: 0.0, color: Rgba::new(255, 0, 0, 255) },
        ColorStop { offset: 0.5, color: Rgba::new(0, 255, 0, 255) },
        ColorStop { offset: 1.0, color: Rgba::new(0, 0, 255, 255) },
    ])
    .unwrap();

    let dup = grad.duplicate();
    assert!(dup.is_some());

    let dup = dup.unwrap();
    let (x1, y1, x2, y2) = dup.bounds().unwrap();
    assert!((x1 - 0.0).abs() < f32::EPSILON);
    assert!((y1 - 0.0).abs() < f32::EPSILON);
    assert!((x2 - 200.0).abs() < f32::EPSILON);
    assert!((y2 - 200.0).abs() < f32::EPSILON);

    // Both original and duplicate dropped here — must not double-free
}

// ── Scene Lifecycle ────────────────────────────────────────────────

#[test]
fn test_scene_nested_drop() {
    let engine = Thorvg::init(0).unwrap();

    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 200 * 200];
    unsafe { canvas.set_target(&mut buffer, 200, 200, 200, ColorSpace::ABGR8888) }.unwrap();

    // Scene containing shapes, pushed to canvas
    let mut scene = engine.scene().unwrap();
    for i in 0..10 {
        let mut s = engine.shape().unwrap();
        s.append_circle(Circle::new(i as f32 * 20.0, 50.0, 10.0))
            .unwrap();
        s.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
        scene.add(s).unwrap();
    }
    canvas.add(scene).unwrap();

    canvas.draw(true).unwrap();
    canvas.sync().unwrap();
    // Canvas dropped → Scene dropped → 10 Shapes dropped, no double-free
}

#[test]
fn test_scene_clear_and_reuse() {
    let engine = Thorvg::init(0).unwrap();

    let mut scene = engine.scene().unwrap();

    // Add shapes
    for _ in 0..5 {
        let mut s = engine.shape().unwrap();
        s.append_rect(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
        scene.add(s).unwrap();
    }

    // Clear all shapes
    scene.clear().unwrap();

    // Scene should still be usable
    let mut s = engine.shape().unwrap();
    s.append_rect(Rect::new(0.0, 0.0, 50.0, 50.0)).unwrap();
    scene.add(s).unwrap();
}

// ── Paint Properties ───────────────────────────────────────────────

#[test]
fn test_shape_fill_color_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.set_fill_color(Rgba::new(100, 150, 200, 255)).unwrap();
    assert_eq!(shape.fill_color().unwrap(), Rgba::new(100, 150, 200, 255));
}

#[test]
fn test_shape_stroke_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.append_circle(Circle::new(50.0, 50.0, 30.0)).unwrap();
    shape.set_stroke_width(3.0).unwrap();
    shape.set_stroke_color(Rgba::new(0, 255, 0, 255)).unwrap();
    shape.set_stroke_cap(StrokeCap::Round).unwrap();
    shape.set_stroke_join(StrokeJoin::Bevel).unwrap();
    shape.set_stroke_miterlimit(8.0).unwrap();

    assert!((shape.stroke_width().unwrap() - 3.0).abs() < f32::EPSILON);
    assert_eq!(shape.stroke_color().unwrap(), Rgba::new(0, 255, 0, 255));
    assert_eq!(shape.stroke_cap().unwrap(), StrokeCap::Round);
    assert_eq!(shape.stroke_join().unwrap(), StrokeJoin::Bevel);
    assert!((shape.stroke_miterlimit().unwrap() - 8.0).abs() < f32::EPSILON);
}

#[test]
fn test_shape_fill_rule_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    assert_eq!(shape.fill_rule().unwrap(), FillRule::NonZero);
    shape.set_fill_rule(FillRule::EvenOdd).unwrap();
    assert_eq!(shape.fill_rule().unwrap(), FillRule::EvenOdd);
}

#[test]
fn test_shape_set_paint_order_accepts_both_orders() {
    // `set_paint_order` takes a `PaintOrder` (no C getter exists);
    // verify both variants reach the engine without error.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.set_paint_order(PaintOrder::StrokeThenFill).unwrap();
    shape.set_paint_order(PaintOrder::FillThenStroke).unwrap();
}

#[test]
fn test_paint_opacity_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.set_opacity(128).unwrap();
    assert_eq!(shape.opacity().unwrap(), 128);
}

#[test]
fn test_paint_visibility_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    assert!(shape.visible());
    shape.set_visible(false).unwrap();
    assert!(!shape.visible());
    shape.set_visible(true).unwrap();
    assert!(shape.visible());
}

#[test]
fn test_paint_transform_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    let m = Matrix {
        e11: 2.0,
        e12: 0.5,
        e13: 10.0,
        e21: 0.0,
        e22: 3.0,
        e23: 20.0,
        e31: 0.0,
        e32: 0.0,
        e33: 1.0,
    };
    shape.set_transform(&m).unwrap();
    let got = shape.transform().unwrap();
    assert!((got.e11 - 2.0).abs() < f32::EPSILON);
    assert!((got.e12 - 0.5).abs() < f32::EPSILON);
    assert!((got.e13 - 10.0).abs() < f32::EPSILON);
    assert!((got.e22 - 3.0).abs() < f32::EPSILON);
    assert!((got.e23 - 20.0).abs() < f32::EPSILON);
}

// ── Matrix combinators ─────────────────────────────────────────────
//
// These cross-check our pure-Rust `Matrix` builders against the matrix
// thorvg itself composes from its incremental `Paint` ops, so the two
// paths can never silently diverge (e.g. a flipped rotation sign).

/// Asserts two matrices agree element-wise within an f32 tolerance.
/// thorvg's trig (`cosf`/`sinf`) and ours (`libm`) may differ in the
/// last bits, so exact equality is not appropriate for rotations.
fn assert_matrix_close(got: &Matrix, want: &Matrix) {
    const TOL: f32 = 1e-4;
    for (g, w, name) in [
        (got.e11, want.e11, "e11"),
        (got.e12, want.e12, "e12"),
        (got.e13, want.e13, "e13"),
        (got.e21, want.e21, "e21"),
        (got.e22, want.e22, "e22"),
        (got.e23, want.e23, "e23"),
        (got.e31, want.e31, "e31"),
        (got.e32, want.e32, "e32"),
        (got.e33, want.e33, "e33"),
    ] {
        assert!((g - w).abs() < TOL, "{name}: got {g}, want {w}");
    }
}

#[test]
fn test_matrix_default_is_identity() {
    // What: `Default` returns the identity matrix.
    // Why trustworthy: pure value check against the `IDENTITY` constant,
    // no FFI involved. Guards the cheap-but-easy-to-break promise that
    // `Matrix::default()` is a usable neutral element for the
    // combinators below (they all start from it).
    assert_eq!(Matrix::default(), Matrix::IDENTITY);
}

#[test]
fn test_matrix_translate_matches_thorvg() {
    // What: our `translate` builder equals the matrix thorvg composes
    // for the same translation.
    // Why trustworthy: the expected value is not hard-coded — it is read
    // back from thorvg via `shape.transform()` after `shape.translate`,
    // so the engine itself is the oracle. If our element placement
    // (translation in e13/e23) ever disagreed with thorvg, this fails.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.translate(10.0, 20.0).unwrap();
    let thorvg_m = shape.transform().unwrap();
    assert_matrix_close(&Matrix::default().translate(10.0, 20.0), &thorvg_m);
}

#[test]
fn test_matrix_scale_matches_thorvg() {
    // What: our `scale` builder equals thorvg's scale matrix.
    // Why trustworthy: oracle is `shape.transform()` after a real
    // `shape.scale`, not a constant. Note `Paint::scale` is uniform, so
    // we pass equal axes here; the non-uniform path is exercised by the
    // composition/round-trip tests.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.scale(2.5).unwrap();
    let thorvg_m = shape.transform().unwrap();
    assert_matrix_close(&Matrix::default().scale(2.5, 2.5), &thorvg_m);
}

#[test]
fn test_matrix_rotate_matches_thorvg() {
    // What: our `rotate` builder equals thorvg's rotation matrix — the
    // single most drift-prone op (sign, degrees-vs-radians, sin/cos
    // placement).
    // Why trustworthy: the oracle is thorvg's own `tvg::rotate` output,
    // surfaced through `shape.transform()`. Because our trig comes from
    // `libm` and thorvg's from system `cosf`/`sinf`, exact equality is
    // wrong here — `assert_matrix_close` tolerates last-bit float
    // differences while still failing on any convention mismatch (a
    // flipped sign moves an element by ~2·sin, far above tolerance).
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.rotate(30.0).unwrap();
    let thorvg_m = shape.transform().unwrap();
    assert_matrix_close(&Matrix::default().rotate(30.0), &thorvg_m);
}

#[test]
fn test_matrix_scale_then_rotate_matches_thorvg() {
    // What: our combinator composition `scale(..).rotate(..)` equals
    // thorvg's composed result.
    // Why trustworthy: this is the test that pins multiply *order*.
    // Single-op tests pass even if `multiply` swapped its operands,
    // because identity·X == X·identity hides the bug. Scale and rotate
    // do not commute, so composing them is what actually distinguishes
    // R·S from S·R. The oracle is thorvg's `update()`, which always
    // applies scale then rotate to the 2×2 block (tvgPaint.h)
    // regardless of call order — matching our `scale(..).rotate(..)`.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.scale(1.5).unwrap();
    shape.rotate(40.0).unwrap();
    let thorvg_m = shape.transform().unwrap();
    assert_matrix_close(&Matrix::default().scale(1.5, 1.5).rotate(40.0), &thorvg_m);
}

#[test]
fn test_matrix_combinator_roundtrips_through_thorvg() {
    // What: a fully hand-composed matrix survives `set_transform` ->
    // `transform` unchanged.
    // Why trustworthy: this isolates the FFI marshalling from the math.
    // `set_transform` marks the paint user-overridden, so thorvg's
    // `update()` returns early and hands our matrix back verbatim — any
    // transposed or mismapped field in `to_raw`/`from_raw` shows up as a
    // mismatch. Uses a non-uniform scale and a non-trivial chain so all
    // nine elements are non-default.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    let m = Matrix::default()
        .translate(5.0, -3.0)
        .rotate(25.0)
        .scale(2.0, 0.5);
    shape.set_transform(&m).unwrap();
    assert_matrix_close(&shape.transform().unwrap(), &m);
}

#[test]
fn test_paint_id_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.set_id(42).unwrap();
    assert_eq!(shape.id(), 42);
}

#[test]
fn test_paint_type() {
    let engine = Thorvg::init(0).unwrap();
    let shape = engine.shape().unwrap();
    assert_eq!(shape.paint_type().unwrap(), PaintType::Shape);

    let scene = engine.scene().unwrap();
    assert_eq!(scene.paint_type().unwrap(), PaintType::Scene);

    let picture = engine.picture().unwrap();
    assert_eq!(picture.paint_type().unwrap(), PaintType::Picture);

    let text = engine.text().unwrap();
    assert_eq!(text.paint_type().unwrap(), PaintType::Text);
}

#[test]
fn test_gradient_type_roundtrip() {
    let engine = Thorvg::init(0).unwrap();

    let linear = engine.linear_gradient().unwrap();
    assert_eq!(linear.gradient_type().unwrap(), PaintType::LinearGradient);

    let radial = engine.radial_gradient().unwrap();
    assert_eq!(radial.gradient_type().unwrap(), PaintType::RadialGradient);

    let conic = engine.conic_gradient().unwrap();
    assert_eq!(conic.gradient_type().unwrap(), PaintType::ConicGradient);
}

// ── Gradient Properties ────────────────────────────────────────────

#[test]
fn test_linear_gradient_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.linear_gradient().unwrap();
    grad.set_bounds(10.0, 20.0, 300.0, 400.0).unwrap();
    let (x1, y1, x2, y2) = grad.bounds().unwrap();
    assert!((x1 - 10.0).abs() < f32::EPSILON);
    assert!((y1 - 20.0).abs() < f32::EPSILON);
    assert!((x2 - 300.0).abs() < f32::EPSILON);
    assert!((y2 - 400.0).abs() < f32::EPSILON);
}

#[test]
fn test_radial_gradient_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.radial_gradient().unwrap();
    grad.set_radial(100.0, 120.0, 50.0, 10.0, 20.0, 5.0)
        .unwrap();
    let (cx, cy, r, fx, fy, fr) = grad.radial().unwrap();
    assert!((cx - 100.0).abs() < f32::EPSILON);
    assert!((cy - 120.0).abs() < f32::EPSILON);
    assert!((r - 50.0).abs() < f32::EPSILON);
    assert!((fx - 10.0).abs() < f32::EPSILON);
    assert!((fy - 20.0).abs() < f32::EPSILON);
    assert!((fr - 5.0).abs() < f32::EPSILON);
}

#[test]
fn test_conic_gradient_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.conic_gradient().unwrap();
    // Fresh gradient: center at the origin, starting at 3 o'clock.
    assert_eq!(grad.conic().unwrap(), (0.0, 0.0, 0.0));
    grad.set_conic(100.0, 120.0, 45.0).unwrap();
    let (cx, cy, angle) = grad.conic().unwrap();
    assert!((cx - 100.0).abs() < f32::EPSILON);
    assert!((cy - 120.0).abs() < f32::EPSILON);
    assert!((angle - 45.0).abs() < f32::EPSILON);
}

#[test]
fn test_conic_gradient_duplicate() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.conic_gradient().unwrap();
    grad.set_conic(10.0, 20.0, 90.0).unwrap();
    grad.set_color_stops(&[
        ColorStop::new(0.0, Rgba::new(255, 0, 0, 255)),
        ColorStop::new(1.0, Rgba::new(0, 0, 255, 255)),
    ])
    .unwrap();

    let dup = grad.duplicate().unwrap();
    assert_eq!(dup.gradient_type().unwrap(), PaintType::ConicGradient);
    assert_eq!(dup.conic().unwrap(), (10.0, 20.0, 90.0));
    assert_eq!(dup.color_stops().unwrap(), grad.color_stops().unwrap());
}

#[test]
fn test_shape_conic_gradient_borrowed_view() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    assert!(shape.gradient().unwrap().is_none());

    let stops = [
        ColorStop::new(0.0, Rgba::new(255, 0, 0, 255)),
        ColorStop::new(1.0, Rgba::new(0, 0, 255, 255)),
    ];
    let mut fill = engine.conic_gradient().unwrap();
    fill.set_conic(50.0, 60.0, 30.0).unwrap();
    fill.set_color_stops(&stops).unwrap();
    shape.set_conic_gradient(fill).unwrap();

    let mut stroke = engine.conic_gradient().unwrap();
    stroke.set_conic(5.0, 6.0, 270.0).unwrap();
    shape.set_stroke_conic_gradient(stroke).unwrap();

    match shape.gradient().unwrap() {
        Some(BorrowedGradient::Conic(g)) => {
            assert_eq!(g.conic().unwrap(), (50.0, 60.0, 30.0));
            assert_eq!(g.color_stops().unwrap(), stops);
        }
        other => panic!("expected a conic fill gradient, got {other:?}"),
    }
    match shape.stroke_gradient().unwrap() {
        Some(BorrowedGradient::Conic(g)) => {
            assert_eq!(g.conic().unwrap(), (5.0, 6.0, 270.0));
        }
        other => panic!("expected a conic stroke gradient, got {other:?}"),
    }
}

#[test]
fn test_conic_gradient_renders_clockwise_from_angle() {
    // Red at offset 0 fading to blue at offset 1 over one clockwise
    // turn. A point a quarter turn past the start is mostly red; a
    // point three quarters past it is mostly blue. Sampling away from
    // the seam (where 1.0 meets 0.0) keeps the check robust to
    // anti-aliasing.
    fn render(angle: f32) -> Vec<u32> {
        let engine = Thorvg::init(0).unwrap();
        let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
        let mut buffer = vec![0u32; 64 * 64];
        unsafe { canvas.set_target(&mut buffer, 64, 64, 64, ColorSpace::ABGR8888) }.unwrap();

        let mut grad = engine.conic_gradient().unwrap();
        grad.set_conic(32.0, 32.0, angle).unwrap();
        grad.set_color_stops(&[
            ColorStop::new(0.0, Rgba::new(255, 0, 0, 255)),
            ColorStop::new(1.0, Rgba::new(0, 0, 255, 255)),
        ])
        .unwrap();
        let mut shape = engine.shape().unwrap();
        shape.append_rect(Rect::new(0.0, 0.0, 64.0, 64.0)).unwrap();
        shape.set_conic_gradient(grad).unwrap();
        canvas.add(shape).unwrap();
        canvas.draw(true).unwrap();
        canvas.sync().unwrap();
        drop(canvas);
        buffer
    }
    // ABGR8888: red in the low byte, blue in bits 16..24.
    let rb = |buf: &[u32], x: usize, y: usize| {
        let px = buf[y * 64 + x];
        (px & 0xff, (px >> 16) & 0xff)
    };

    // Start at 3 o'clock: clockwise (y down) reaches 6 o'clock first.
    let buf = render(0.0);
    let (r, b) = rb(&buf, 32, 56); // 6 o'clock, offset 0.25
    assert!(r > b, "6 o'clock should be mostly red: r={r} b={b}");
    let (r, b) = rb(&buf, 32, 8); // 12 o'clock, offset 0.75
    assert!(b > r, "12 o'clock should be mostly blue: r={r} b={b}");

    // Start at 6 o'clock: 9 o'clock is a quarter turn in.
    let buf = render(90.0);
    let (r, b) = rb(&buf, 8, 32); // 9 o'clock, offset 0.25
    assert!(r > b, "9 o'clock should be mostly red: r={r} b={b}");
    let (r, b) = rb(&buf, 56, 32); // 3 o'clock, offset 0.75
    assert!(b > r, "3 o'clock should be mostly blue: r={r} b={b}");
}

#[test]
fn test_text_conic_gradient() {
    let engine = Thorvg::init(0).unwrap();
    let mut text = engine.text().unwrap();
    let mut grad = engine.conic_gradient().unwrap();
    grad.set_conic(0.0, 0.0, 0.0).unwrap();
    text.set_conic_gradient(grad).unwrap();
}

#[test]
fn test_gradient_spread_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.linear_gradient().unwrap();
    assert_eq!(grad.spread().unwrap(), FillSpread::Pad);
    grad.set_spread(FillSpread::Reflect).unwrap();
    assert_eq!(grad.spread().unwrap(), FillSpread::Reflect);
    grad.set_spread(FillSpread::Repeat).unwrap();
    assert_eq!(grad.spread().unwrap(), FillSpread::Repeat);
}

#[test]
fn test_gradient_color_stops_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut grad = engine.linear_gradient().unwrap();
    let stops = [
        ColorStop { offset: 0.0, color: Rgba::new(10, 20, 30, 40) },
        ColorStop { offset: 0.5, color: Rgba::new(100, 110, 120, 130) },
        ColorStop { offset: 1.0, color: Rgba::new(200, 210, 220, 230) },
    ];
    grad.set_color_stops(&stops).unwrap();
    let got = grad.color_stops().unwrap();
    assert_eq!(got.len(), 3);
    for (a, b) in stops.iter().zip(got.iter()) {
        assert!((a.offset - b.offset).abs() < f32::EPSILON);
        assert_eq!(a.color, b.color);
    }
}

// ── Stroke Dash Roundtrip ──────────────────────────────────────────

#[test]
fn test_stroke_dash_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.set_stroke_width(2.0).unwrap();
    shape.set_stroke_dash(&[10.0, 5.0, 3.0], 2.5).unwrap();

    let (pattern, offset) = shape.stroke_dash().unwrap();
    assert_eq!(pattern.len(), 3);
    assert!((pattern[0] - 10.0).abs() < f32::EPSILON);
    assert!((pattern[1] - 5.0).abs() < f32::EPSILON);
    assert!((pattern[2] - 3.0).abs() < f32::EPSILON);
    assert!((offset - 2.5).abs() < f32::EPSILON);
}

// ── Path Segments ──────────────────────────────────────────────────

#[test]
fn test_path_segments_size_hint_tracks_remaining_commands() {
    // Each command yields exactly one segment, so `size_hint`'s upper
    // bound is the remaining command count; the lower bound stays 0
    // because a malformed path can stop early.
    let path = Path {
        commands: vec![PathCommand::MoveTo, PathCommand::LineTo, PathCommand::Close],
        points: vec![Point::new(0.0, 0.0), Point::new(10.0, 10.0)],
    };
    let mut it = path.segments();
    assert_eq!(it.size_hint(), (0, Some(3)));
    it.next();
    assert_eq!(it.size_hint(), (0, Some(2)));
    // A well-formed path yields one segment per command.
    assert_eq!(path.segments().count(), 3);
}

// ── Picture Lifecycle ──────────────────────────────────────────────

#[test]
fn test_picture_create_destroy() {
    let engine = Thorvg::init(0).unwrap();
    let _pic = engine.picture().unwrap();
    // Dropped without loading — should not crash
}

#[test]
fn test_picture_load_svg_from_memory() {
    let engine = Thorvg::init(0).unwrap();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><rect width=\"100\" height=\"100\" fill=\"red\"/></svg>";
    let mut pic = engine.picture().unwrap();
    pic.load_data(svg, MimeType::Svg, None).unwrap();
    let (w, h) = pic.size().unwrap();
    assert!(w > 0.0);
    assert!(h > 0.0);
}

// ── Animation Lifecycle ────────────────────────────────────────────

#[test]
fn test_animation_create_destroy() {
    let engine = Thorvg::init(0).unwrap();
    let _anim = engine.animation().unwrap();
    // Dropped without loading — should not crash
}

// ── Saver Lifecycle ────────────────────────────────────────────────

#[test]
fn test_saver_create_destroy() {
    let engine = Thorvg::init(0).unwrap();
    let _saver = engine.saver().unwrap();
    // Dropped without saving — should not crash
}

#[test]
fn test_saver_save_animation_ownership_transfer() {
    // A fresh Animation has totalFrame == 0, which makes
    // Saver::save_animation hit the InsufficientCondition path and
    // delete the underlying handle (refCnt == 1).  The binding must
    // consume the Animation so Rust's Drop doesn't double-free on
    // the now-freed C handle.  Under ASan, the pre-fix `&Animation`
    // signature triggered a heap-use-after-free here.
    let engine = Thorvg::init(0).unwrap();
    let mut saver = engine.saver().unwrap();
    let anim = engine.animation().unwrap();
    let r = saver.save_animation_to_str(anim, "/tmp/thorvg-rs-test.gif", 100, 30);
    assert!(r.is_err()); // InsufficientCondition — no frames loaded
    // `anim` was moved into the call; no Drop runs on freed memory.
}

// ── Text API ───────────────────────────────────────────────────────

#[test]
fn test_text_get_text_round_trips_set_text() {
    // `text()` wraps `tvg_text_get_text`; a freshly-created object has
    // no text set, and after `set_text` the getter returns a copy of
    // what was assigned.
    let engine = Thorvg::init(0).unwrap();
    let mut text = engine.text().unwrap();
    assert_eq!(text.text(), None);

    text.set_text("Hello, ThorVG").unwrap();
    assert_eq!(text.text().as_deref(), Some("Hello, ThorVG"));
}

#[test]
fn test_text_set_color_and_outline_accept_rgb() {
    // `set_color` / `set_outline` take `Rgb` (text is RGB-only, no
    // alpha).  Verify both reach the engine without error.
    let engine = Thorvg::init(0).unwrap();
    let mut text = engine.text().unwrap();
    text.set_color(Rgb::new(255, 128, 0)).unwrap();
    text.set_outline(2.0, Rgb::new(0, 0, 0)).unwrap();
}

#[test]
fn test_glyph_metrics_iter_walks_every_glyph_with_byte_ranges() {
    // `glyph_metrics_iter` yields one item per glyph, pairing metrics
    // with the glyph's byte span in the source string. The spans come
    // from the engine's `next` cursor (thorvg 1.0.7) and must tile the
    // input contiguously so that `&s[range]` recovers each glyph.
    static FONT: &[u8] =
        include_bytes!("../../thorvg-sys/thorvg/test/resources/PublicSans-Regular.ttf");
    let engine = Thorvg::init(0).unwrap();
    engine
        .load_font_data_static("PublicSans", FONT, None)
        .unwrap();

    let mut text = engine.text().unwrap();
    text.set_font("PublicSans").unwrap();
    text.set_size(24.0).unwrap();

    // Mix ASCII and a 2-byte codepoint to exercise variable-width UTF-8.
    let s = "Aé1";
    let items: alloc::vec::Vec<_> = text
        .glyph_metrics_iter(s)
        .unwrap()
        .map(|r| r.unwrap())
        .collect();

    // One item per Unicode scalar; ranges tile the string with no gaps.
    assert_eq!(items.len(), s.chars().count());
    let mut cursor = 0;
    for (metrics, range) in &items {
        assert_eq!(range.start, cursor, "ranges must be contiguous");
        assert!(range.end > range.start, "each glyph consumes >= 1 byte");
        // The span is a valid char boundary sliceable back to one char.
        assert_eq!(s[range.clone()].chars().count(), 1);
        assert!(metrics.advance >= 0.0);
        cursor = range.end;
    }
    assert_eq!(cursor, s.len(), "ranges must cover the whole string");

    // The single-glyph API agrees with the first iterator item.
    let first = text.glyph_metrics("A").unwrap();
    assert_eq!(first.advance, items[0].0.advance);
}

#[test]
fn test_text_glyph_count() {
    static FONT: &[u8] =
        include_bytes!("../../thorvg-sys/thorvg/test/resources/PublicSans-Regular.ttf");
    let engine = Thorvg::init(0).unwrap();
    engine
        .load_font_data_static("PublicSans", FONT, None)
        .unwrap();

    let mut text = engine.text().unwrap();
    text.set_text("Aé 1\nb").unwrap();
    assert_eq!(text.glyph_count(), 0, "no font, no layout");

    text.set_font("PublicSans").unwrap();
    text.set_size(24.0).unwrap();
    // Five displayed scalars (`A`, `é`, space, `1`, `b`); the line
    // break is not a glyph.
    assert_eq!(text.glyph_count(), 5);
}

#[test]
fn test_glyph_metrics_iter_rejects_interior_nul() {
    // The whole string is turned into a CString up front, so an
    // interior NUL fails immediately rather than mid-iteration.
    let engine = Thorvg::init(0).unwrap();
    let text = engine.text().unwrap();
    assert!(text.glyph_metrics_iter("a\0b").is_err());
}

// ── Text font loading ──────────────────────────────────────────────

#[test]
fn test_load_font_data_owned_buffer_is_safe() {
    // load_font_data takes &[u8] (no lifetime tie) and passes
    // copy=true to thorvg, so the caller's buffer can drop
    // immediately after the call.  Under ASan, any subsequent
    // text-render attempt would dereference the Vec's freed pages
    // and trip heap-use-after-free if the copy hadn't happened.
    let engine = Thorvg::init(0).unwrap();
    let font_bytes: alloc::vec::Vec<u8> =
        include_bytes!("../../thorvg-sys/thorvg/test/resources/PublicSans-Regular.ttf").to_vec();
    engine
        .load_font_data("PublicSans-Owned", &font_bytes, None)
        .unwrap();
    drop(font_bytes); // C side has its own copy — no dangling reference.
}

#[test]
fn test_load_font_data_static_zero_copy() {
    // load_font_data_static requires &'static [u8].  include_bytes!
    // returns &'static [u8; N], so it coerces to &'static [u8] and
    // thorvg can borrow the buffer for the engine's lifetime
    // without copying.
    static FONT: &[u8] =
        include_bytes!("../../thorvg-sys/thorvg/test/resources/PublicSans-Regular.ttf");
    let engine = Thorvg::init(0).unwrap();
    engine
        .load_font_data_static("PublicSans-Static", FONT, None)
        .unwrap();
}

// ── Accessor Lifecycle ─────────────────────────────────────────────

#[test]
fn test_accessor_create_destroy() {
    let engine = Thorvg::init(0).unwrap();
    let _acc = engine.accessor().unwrap();
}

#[test]
fn test_accessor_generate_id() {
    let _engine = Thorvg::init(0).unwrap();
    let id = Accessor::generate_id("test_layer");
    assert!(id.is_some());
    let id2 = Accessor::generate_id("test_layer");
    assert_eq!(id, id2); // Same name → same hash
    let id3 = Accessor::generate_id("other_layer");
    assert_ne!(id, id3); // Different name → different hash
}

#[test]
fn test_accessor_for_each_borrowed_views() {
    // The closure receives BorrowedAccessor + BorrowedPaint, so the
    // safe wrapper alone is enough to inspect visited nodes — no
    // direct thorvg-sys dependency required for id / paint_type
    // queries.  Also exercises that BorrowedAccessor::get_name is
    // callable from inside the closure (the borrow that the old
    // `Accessor::get_name(&self)` API conflicted with).
    let engine = Thorvg::init(0).unwrap();
    let mut acc = engine.accessor().unwrap();

    // Build a tiny scene: parent with one shape child.
    let mut parent = engine.scene().unwrap();
    let mut child = engine.shape().unwrap();
    child.append_rect(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
    parent.add(child).unwrap();

    let mut visited: alloc::vec::Vec<PaintType> = alloc::vec::Vec::new();
    acc.for_each(&parent, |view, paint| {
        // Calling get_name through the BorrowedAccessor is now
        // possible inside the closure.  Returns None for an
        // unnamed paint, which is the expected behaviour here.
        let _ = view.get_name(0);
        visited.push(paint.paint_type().unwrap_or(PaintType::Undefined));
        true
    })
    .unwrap();

    // Visits both the parent scene and the child shape.
    assert!(visited.contains(&PaintType::Scene));
    assert!(visited.contains(&PaintType::Shape));
}

// ── Error Handling ─────────────────────────────────────────────────

#[test]
fn test_invalid_picture_load() {
    let engine = Thorvg::init(0).unwrap();
    let mut pic = engine.picture().unwrap();
    let result = pic.load_from_str("/nonexistent/path.svg");
    assert!(result.is_err());
    // Picture should still be droppable after error
}

#[test]
fn test_shape_stroke_color_without_stroke() {
    let engine = Thorvg::init(0).unwrap();
    let shape = engine.shape().unwrap();
    // Getting stroke color without setting stroke should return error
    let result = shape.stroke_color();
    assert!(result.is_err());
}

// ── Clipping ───────────────────────────────────────────────────────

#[test]
fn test_clip_lifecycle() {
    let engine = Thorvg::init(0).unwrap();

    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 100 * 100];
    unsafe { canvas.set_target(&mut buffer, 100, 100, 100, ColorSpace::ABGR8888) }.unwrap();

    let mut shape = engine.shape().unwrap();
    shape
        .append_rect(Rect::new(0.0, 0.0, 100.0, 100.0))
        .unwrap();
    shape.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();

    let mut clipper = engine.shape().unwrap();
    clipper
        .append_circle(Circle::new(50.0, 50.0, 30.0))
        .unwrap();
    shape.set_clip(clipper).unwrap();

    canvas.add(shape).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();
    // Clipper and shape are cleaned up properly
}

// ── Asset resolver ─────────────────────────────────────────────────

#[test]
fn test_asset_resolver_install_replace_clear() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicUsize, Ordering};

    let engine = Thorvg::init(0).unwrap();
    let mut pic = engine.picture().unwrap();

    let calls = Arc::new(AtomicUsize::new(0));

    // Install
    let calls_clone = Arc::clone(&calls);
    pic.set_asset_resolver(move |_src| {
        calls_clone.fetch_add(1, Ordering::SeqCst);
        None // we don't actually load anything here
    })
    .unwrap();

    // Replace (the previous closure's Box must drop cleanly)
    let calls_clone = Arc::clone(&calls);
    pic.set_asset_resolver(move |_src| {
        calls_clone.fetch_add(10, Ordering::SeqCst);
        None
    })
    .unwrap();

    // Clear
    pic.clear_asset_resolver().unwrap();

    // Drop the picture — Picture::Drop must unregister even when
    // no resolver remains installed (resolver is None, so the
    // drop path simply skips the C-side detach).
    drop(pic);

    // We didn't trigger any actual asset loads here; just verify
    // the install/replace/clear/drop machinery runs without UAF.
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

/// Upstream Lottie test asset that references one external image
/// (`image/logo.png`) and one external font (`font/SentyCloud.ttf`).
/// The Lottie builder invokes the installed resolver while resolving
/// these references during a frame update, which is what drives the
/// monomorphized `resolver_trampoline::<F>` end-to-end.
///
/// SVG-based tests can't exercise this path: the SVG loader doesn't
/// use the asset resolver at all (see `tvgLottieBuilder.cpp:965` for
/// the only call site).
const LOTTIE_RESOLVER_JSON: &[u8] =
    include_bytes!("../../thorvg-sys/thorvg/test/resources/resolver.json");

#[test]
fn test_asset_resolver_invoked_during_lottie_render() {
    // Exercises the *actual* trampoline body: the Lottie builder
    // calls back into Rust while resolving the image asset, so we
    // observe both that the closure ran and that the `src` string
    // round-tripped across the FFI boundary intact.
    use alloc::string::String;
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let seen_srcs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    let calls_clone = Arc::clone(&calls);
    let seen_clone = Arc::clone(&seen_srcs);
    lottie
        .picture_mut()
        .set_asset_resolver(move |src| {
            calls_clone.fetch_add(1, Ordering::SeqCst);
            seen_clone.lock().unwrap().push(String::from(src));
            None // signal "not resolved"
        })
        .unwrap();

    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();

    // Advance to a frame to trigger the builder — that's when the
    // image asset reference is resolved (`updateImage` in
    // tvgLottieBuilder.cpp).
    let total = lottie.total_frame().unwrap();
    let _ = lottie.set_frame(total * 0.5);

    // Drive a draw so the build phase definitely runs.
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 800 * 800];
    unsafe { canvas.set_target(&mut buffer, 800, 800, 800, ColorSpace::ABGR8888) }.unwrap();
    // The picture is owned by the animation; push a duplicate so we
    // don't transfer ownership away from `lottie`.  If `duplicate`
    // isn't available we just skip the draw — `set_frame` above is
    // often enough on its own.
    let _ = canvas.draw(true);
    let _ = canvas.sync();

    assert!(
        calls.load(Ordering::SeqCst) >= 1,
        "resolver trampoline should have been called at least once"
    );
    let seen = seen_srcs.lock().unwrap().clone();
    // The image asset path is built from the asset's `u` + `p`
    // fields (`"image/"` + `"logo.png"`); thorvg may also prepend a
    // path separator depending on `resource_path`, so just check
    // for the filename to stay robust to that detail.
    assert!(
        seen.iter().any(|s| s.ends_with("logo.png")),
        "resolver should have seen the image asset path, got: {seen:?}"
    );
}

#[test]
fn test_asset_resolver_kept_when_change_refused_after_load() {
    // Once a picture is loaded, ThorVG refuses to replace or clear its
    // resolver and keeps calling the one it has: the Lottie builder
    // resolves the image asset lazily, on `set_frame`. The original
    // closure must therefore stay alive, and it must be the one called.
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicUsize, Ordering};

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    let original = Arc::new(AtomicUsize::new(0));
    let replacement = Arc::new(AtomicUsize::new(0));

    let counter = Arc::clone(&original);
    lottie
        .picture_mut()
        .set_asset_resolver(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            None
        })
        .unwrap();
    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();

    let counter = Arc::clone(&replacement);
    let r = lottie.picture_mut().set_asset_resolver(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        None
    });
    assert_eq!(r, Err(Error::InsufficientCondition));
    assert_eq!(
        lottie.picture_mut().clear_asset_resolver(),
        Err(Error::InsufficientCondition)
    );

    let total = lottie.total_frame().unwrap();
    let _ = lottie.set_frame(total * 0.5);
    assert!(original.load(Ordering::SeqCst) >= 1);
    assert_eq!(replacement.load(Ordering::SeqCst), 0);
}

#[test]
fn test_asset_resolver_freed_only_when_thorvg_lets_go() {
    // The closure holds `token`, so the strong count shows whether the
    // closure is still alive.
    use alloc::sync::Arc;

    let engine = Thorvg::init(0).unwrap();
    let token = Arc::new(());
    let with_resolver = |loaded: bool| {
        let t = Arc::clone(&token);
        let mut pic = engine.picture().unwrap();
        pic.set_asset_resolver(move |_| {
            let _ = &t;
            None
        })
        .unwrap();
        if loaded {
            pic.load_data(LOTTIE_RESOLVER_JSON, MimeType::Lottie, None).unwrap();
        }
        pic
    };

    // Handed to a scene before loading: thorvg detaches the resolver,
    // so the closure is freed.
    let mut scene = engine.scene().unwrap();
    scene.add(with_resolver(false)).unwrap();
    assert_eq!(Arc::strong_count(&token), 1);

    // Handed to a scene after loading: thorvg keeps the resolver, so
    // the closure must stay alive.
    scene.add(with_resolver(true)).unwrap();
    assert_eq!(Arc::strong_count(&token), 2);

    // Dropping a loaded, owned picture destroys it first, then frees
    // the closure.
    drop(with_resolver(true));
    assert_eq!(Arc::strong_count(&token), 2);

    // An animation frees its picture's closure once it has deleted the
    // picture.
    let mut lottie = engine.lottie_animation().unwrap();
    let t = Arc::clone(&token);
    lottie
        .picture_mut()
        .set_asset_resolver(move |_| {
            let _ = &t;
            None
        })
        .unwrap();
    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();
    assert_eq!(Arc::strong_count(&token), 3);
    drop(lottie);
    assert_eq!(Arc::strong_count(&token), 2);
}

#[cfg(feature = "std")]
#[test]
fn test_asset_resolver_order() {
    // The fixture's image is `image/logo.png` under the resource path.
    // With the file in place, ThorVG resolves it itself, so the default
    // resolver is never asked while an overriding one is asked first.
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicUsize, Ordering};

    let dir = std::env::temp_dir().join(format!("thorvg-rs-resolver-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("image")).unwrap();
    std::fs::write(dir.join("image/logo.png"), include_bytes!("assets/logo.png")).unwrap();
    let rpath = dir.to_str().unwrap();

    let engine = Thorvg::init(0).unwrap();
    let mut calls = [0, 0];
    for (overriding, calls) in [false, true].into_iter().zip(&mut calls) {
        let mut lottie = engine.lottie_animation().unwrap();
        let counter = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&counter);
        let resolver = move |_: &str| {
            c.fetch_add(1, Ordering::SeqCst);
            None
        };
        let pic = lottie.picture_mut();
        if overriding {
            pic.set_overriding_asset_resolver(resolver).unwrap();
        } else {
            pic.set_asset_resolver(resolver).unwrap();
        }
        pic.load_data(LOTTIE_RESOLVER_JSON, MimeType::Lottie, Some(rpath)).unwrap();
        let total = lottie.total_frame().unwrap();
        let _ = lottie.set_frame(total * 0.5);
        *calls = counter.load(Ordering::SeqCst);
    }
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(calls[0], 0, "default resolver: ThorVG found the file itself");
    assert!(calls[1] >= 1, "overriding resolver: asked before ThorVG");
}

#[test]
fn test_asset_resolver_returns_bytes_path() {
    // Same as above, but the resolver returns `Some(bytes)` so the
    // trampoline takes the success branch and forwards the payload
    // into `tvg_picture_load_data` from inside the C callback.
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use core::sync::atomic::{AtomicUsize, Ordering};

    // A real PNG so the inner `tvg_picture_load_data` call inside
    // the trampoline succeeds and we cover the
    // `r == TVG_RESULT_SUCCESS` branch.  The fixture lives under
    // `thorvg/tests/assets/` (CC0; see the README in that dir).
    const LOGO_PNG: &[u8] = include_bytes!("assets/logo.png");

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = Arc::clone(&calls);
    let srcs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let srcs_clone = Arc::clone(&srcs);
    lottie
        .picture_mut()
        .set_asset_resolver(move |src| {
            calls_clone.fetch_add(1, Ordering::SeqCst);
            srcs_clone.lock().unwrap().push(alloc::string::String::from(src));
            Some((Vec::from(LOGO_PNG), MimeType::Png))
        })
        .unwrap();

    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();
    let total = lottie.total_frame().unwrap();
    let _ = lottie.set_frame(total * 0.5);

    assert!(
        calls.load(Ordering::SeqCst) >= 1,
        "resolver trampoline (Some branch) should have been called"
    );
    // The fixture also declares a font; its request targets a Text
    // paint and must never reach the closure (loading PNG bytes into a
    // Text corrupted it, crashing intermittently on Windows).
    let srcs = srcs.lock().unwrap();
    assert!(
        srcs.iter().all(|s| s.ends_with("logo.png")),
        "only image assets should reach the resolver, got {srcs:?}"
    );
}

#[cfg(feature = "std")]
#[test]
fn test_asset_resolver_panic_is_caught() {
    // The monomorphized `invoke_resolver::<F>` wraps the user
    // closure in `catch_unwind` under `std`.  A panic inside the
    // closure must be absorbed and surface as a "not resolved"
    // return rather than unwinding across the C++ frame (UB).
    //
    // We can't directly assert "no UB happened", but if the
    // catch_unwind guard regresses this test process aborts.
    //
    // NOTE: upstream behaviour is that
    // `tvg_picture_set_asset_resolver` returns `InsufficientCondition`
    // *after* a successful load (see testLottie.cpp:324), so we must
    // not touch the resolver again post-load — the Picture's `Drop`
    // takes care of unregistration.
    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();

    lottie
        .picture_mut()
        .set_asset_resolver(|_src| -> Option<(alloc::vec::Vec<u8>, MimeType)> {
            panic!("intentional panic from test resolver");
        })
        .unwrap();

    // Drives the trampoline; the panic must be caught inside it.
    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();
    let total = lottie.total_frame().unwrap();
    let _ = lottie.set_frame(total * 0.5);

    // Animation (and the picture it owns) dropping at end of scope
    // must run the resolver's `Drop` without UAF.
}

// ── Audio resolver ─────────────────────────────────────────────────

#[test]
fn test_audio_resolver_install_replace_clear() {
    // Mirror of `test_asset_resolver_install_replace_clear` for the
    // Lottie audio resolver (new in ThorVG 1.0.6): exercises the
    // install / replace / clear / drop machinery — heap-boxing, type
    // erasure, and the `Drop`-time C-side unregister that guards against
    // use-after-free.
    //
    // This loads a fixture with no audio layer, so the callback never
    // runs and the counter stays at zero — what we verify here is purely
    // that the registration lifecycle is sound. The trampoline body is
    // driven end-to-end in `test_audio_resolver_invoked_for_audio_layer`.
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicUsize, Ordering};

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();

    // Before load there is no loader, so the C API rejects registration
    // with `InsufficientCondition` (see `LottieAnimation::resolver`).
    // This pins the documented "load first" ordering requirement.
    assert_eq!(
        lottie.set_audio_resolver(|_info: &AudioInfo| {}),
        Err(Error::InsufficientCondition)
    );

    lottie.load_data(LOTTIE_RESOLVER_JSON).unwrap();

    let calls = Arc::new(AtomicUsize::new(0));

    // Install
    let calls_clone = Arc::clone(&calls);
    lottie
        .set_audio_resolver(move |_info: &AudioInfo| {
            calls_clone.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();

    // Replace (the previous closure's Box must drop cleanly)
    let calls_clone = Arc::clone(&calls);
    lottie
        .set_audio_resolver(move |_info: &AudioInfo| {
            calls_clone.fetch_add(10, Ordering::SeqCst);
        })
        .unwrap();

    // Clear
    lottie.clear_audio_resolver().unwrap();

    // Drop the animation — `Drop` must unregister cleanly even though no
    // resolver remains installed (the detach path simply no-ops).
    drop(lottie);

    // The fixture has no audio layer, so the callback never fired.
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

/// Minimal hand-authored Lottie with a single embedded-audio layer
/// (`ty: 6`) referencing an asset whose `p` is a `data:audio/mpeg`
/// base64 payload decoding to the bytes `ABC`. Upstream ships no
/// audio-layer fixture, so this is the only thing that drives the
/// audio trampoline body end-to-end.
const LOTTIE_AUDIO_JSON: &[u8] = include_bytes!("assets/audio_layer.json");

#[test]
fn test_audio_resolver_invoked_for_audio_layer() {
    // Exercises the real `audio_trampoline` body and every `AudioInfo`
    // accessor.  The engine runs tasks inline under `init(0)`, so each
    // `set_frame` drives the builder (and thus `updateAudio`) before it
    // returns.  The layer is active on `[0, 120)`, and `updateAudio`
    // fires the resolver on every activation transition, so stepping
    // across the out-point and back yields an active→inactive→active
    // sequence.
    use alloc::string::String;
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Snap {
        active: bool,
        embedded: bool,
        size: u32,
        mime: Option<String>,
        data: Option<Vec<u8>>,
        source: Option<String>,
    }

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    lottie.load_data(LOTTIE_AUDIO_JSON).unwrap();

    let snaps: Arc<Mutex<Vec<Snap>>> = Arc::new(Mutex::new(Vec::new()));
    let snaps_c = Arc::clone(&snaps);
    lottie
        .set_audio_resolver(move |info: &AudioInfo| {
            snaps_c.lock().unwrap().push(Snap {
                active: info.is_active(),
                embedded: info.is_embedded(),
                size: info.size(),
                mime: info.mime_type().map(String::from),
                data: info.embedded_data().map(<[u8]>::to_vec),
                source: info.source().map(String::from),
            });
        })
        .unwrap();

    // The composition spans [0, 120) but the audio layer ends at 60, so
    // frame 90 is in-range yet past the layer's out-point.  (The builder
    // clamps the frame to the composition range, so a frame beyond 120
    // would just snap back inside the active window.)
    // 30 -> active, 90 -> inactive, 30 -> active again.
    let _ = lottie.set_frame(30.0);
    let _ = lottie.set_frame(90.0);
    let _ = lottie.set_frame(30.0);

    let got = snaps.lock().unwrap().clone();
    assert!(!got.is_empty(), "audio resolver never fired");

    // An activation must report the embedded payload verbatim: `ABC`
    // (3 bytes), MIME `mpeg`, embedded, and no path-style `source`.
    assert!(
        got.iter().any(|s| s.active
            && s.embedded
            && s.size == 3
            && s.mime.as_deref() == Some("mpeg")
            && s.data.as_deref() == Some(b"ABC")
            && s.source.is_none()),
        "expected an active embedded-audio callback, got {} calls",
        got.len()
    );
    // Stepping past the out-point must report a deactivation.
    assert!(
        got.iter().any(|s| !s.active),
        "expected a deactivation callback when stepping past the out-point"
    );
}

#[test]
fn test_audio_resolver_panic_is_caught() {
    // The audio counterpart to `test_asset_resolver_panic_is_caught`:
    // the monomorphized `invoke_audio::<F>` wraps the closure in
    // `catch_unwind` under `std`, so a panic inside the resolver must be
    // absorbed at the `extern "C"` boundary rather than unwinding across
    // the C++ frame that called it (UB).  If the guard regresses, the
    // unwind crosses the FFI boundary and the test process aborts.
    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    lottie.load_data(LOTTIE_AUDIO_JSON).unwrap();

    lottie
        .set_audio_resolver(|_info: &AudioInfo| {
            panic!("intentional panic from test audio resolver");
        })
        .unwrap();

    // Drives the trampoline (frame 30 activates the audio layer); the
    // panic must be caught inside it.
    let _ = lottie.set_frame(30.0);

    // Surviving to here means the panic was absorbed.  The animation must
    // still be usable afterwards.
    assert!(lottie.total_frame().unwrap() > 0.0);
}

// ── Masking ────────────────────────────────────────────────────────

#[test]
fn test_mask_getter_round_trip() {
    // After set_mask, mask() must return the same target handle and
    // method.  Under the pre-fix `mask_method(&P)` API the C side
    // wrote through the supplied `target.raw()` pointer, corrupting
    // the target paint's vtable — ASan would have flagged the
    // resulting `tvg_paint_get_type` virtual dispatch as
    // heap-buffer-overflow on the BorrowedPaint side.
    let engine = Thorvg::init(0).unwrap();

    let mut paint = engine.shape().unwrap();
    paint
        .append_rect(Rect::new(0.0, 0.0, 100.0, 100.0))
        .unwrap();

    assert!(paint.mask().is_none(), "no mask before set_mask");

    let mut mask_shape = engine.shape().unwrap();
    mask_shape
        .append_circle(Circle::new(50.0, 50.0, 30.0))
        .unwrap();
    paint.set_mask(mask_shape, MaskMethod::Alpha).unwrap();

    let (got, method) = paint.mask().expect("mask should be set");
    assert_eq!(method, MaskMethod::Alpha);
    assert_eq!(got.paint_type().unwrap(), PaintType::Shape);
}

// ── Full Render Pipeline ───────────────────────────────────────────

#[test]
fn test_full_pipeline_scene_with_effects() {
    let engine = Thorvg::init(0).unwrap();

    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 200 * 200];
    unsafe { canvas.set_target(&mut buffer, 200, 200, 200, ColorSpace::ABGR8888) }.unwrap();

    let mut scene = engine.scene().unwrap();

    let mut s1 = engine.shape().unwrap();
    s1.append_rect(Rect::new(10.0, 10.0, 80.0, 80.0).corner_radius(5.0))
        .unwrap();
    s1.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
    scene.add(s1).unwrap();

    let mut s2 = engine.shape().unwrap();
    s2.append_circle(Circle::new(120.0, 50.0, 30.0)).unwrap();
    s2.set_fill_color(Rgba::new(0, 0, 255, 255)).unwrap();
    scene.add(s2).unwrap();

    scene
        .add_gaussian_blur_effect(GaussianBlur {
            sigma: 2.0,
            direction: BlurDirection::Both,
            border: BlurBorder::Duplicate,
            quality: 50,
        })
        .unwrap();
    scene.translate(10.0, 10.0).unwrap();

    canvas.add(scene).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();

    assert!(buffer.iter().any(|&px| px != 0));
}

#[test]
fn test_motion_blur_params_builder() {
    assert_eq!(MotionBlur::default(), MotionBlur::new());
    let mb = MotionBlur::new().distance(12.0).angle(45.0).quality(80);
    assert_eq!(
        mb,
        MotionBlur {
            distance: 12.0,
            angle: 45.0,
            quality: 80,
        }
    );
}

#[test]
fn test_scene_motion_blur_spreads_along_angle() {
    // A full-height red bar at x = 24..40. A horizontal motion blur
    // of length 16 smears it 8 px to each side, so x = 20 picks up
    // color; a vertical blur leaves that column empty.
    fn render(blur: Option<MotionBlur>) -> Vec<u32> {
        let engine = Thorvg::init(0).unwrap();
        let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
        let mut buffer = vec![0u32; 64 * 32];
        unsafe { canvas.set_target(&mut buffer, 64, 64, 32, ColorSpace::ABGR8888) }.unwrap();
        let mut scene = engine.scene().unwrap();
        let mut bar = engine.shape().unwrap();
        bar.append_rect(Rect::new(24.0, 0.0, 16.0, 32.0)).unwrap();
        bar.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
        scene.add(bar).unwrap();
        if let Some(blur) = blur {
            scene.add_motion_blur_effect(blur).unwrap();
        }
        canvas.add(scene).unwrap();
        canvas.draw(true).unwrap();
        canvas.sync().unwrap();
        drop(canvas);
        buffer
    }
    let at = |buf: &[u32]| buf[16 * 64 + 20];

    assert_eq!(at(&render(None)), 0);
    let horizontal = MotionBlur::new().distance(16.0).angle(0.0).quality(100);
    assert_ne!(at(&render(Some(horizontal))), 0);
    let vertical = MotionBlur::new().distance(16.0).angle(90.0).quality(100);
    assert_eq!(at(&render(Some(vertical))), 0);
}

// ── Dirty regions ──────────────────────────────────────────────────

#[test]
fn test_canvas_dirty_regions_lifecycle() {
    let engine = Thorvg::init(0).unwrap();
    for option in [EngineOption::SmartRender, EngineOption::None] {
        let mut canvas = engine.sw_canvas(option).unwrap();
        // No target, no draw: outside the draw..sync window.
        assert_eq!(canvas.dirty_regions(), Err(Error::InsufficientCondition));

        let mut buffer = vec![0u32; 80 * 60];
        unsafe { canvas.set_target(&mut buffer, 80, 80, 60, ColorSpace::ABGR8888) }.unwrap();
        let mut shape = engine.shape().unwrap();
        shape.append_rect(Rect::new(5.0, 7.0, 10.0, 12.0)).unwrap();
        shape.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
        canvas.add(shape).unwrap();

        canvas.update().unwrap();
        assert_eq!(canvas.dirty_regions(), Err(Error::InsufficientCondition));
        canvas.draw(true).unwrap();
        // The first draw after setting a target repaints everything.
        let full = Region { x_min: 0, y_min: 0, x_max: 80, y_max: 60 };
        assert_eq!(canvas.dirty_regions().unwrap(), [full]);
        assert_eq!((full.width(), full.height()), (80, 60));
        // Reachable through the trait as well.
        assert_eq!(Canvas::dirty_regions(&canvas).unwrap(), [full]);
        canvas.sync().unwrap();
        assert_eq!(canvas.dirty_regions(), Err(Error::InsufficientCondition));
    }
}

#[test]
fn test_partial_rendering_redraws_only_what_changed() {
    // A red square moves 16px right between two draws while a blue one
    // stays put, over a green background painted into the target
    // directly. A third draw follows with nothing changed.
    const GREEN: u32 = 0xff00_ff00;
    const RED: u32 = 0xff00_00ff;
    const BLUE: u32 = 0xffff_0000;
    struct Run {
        second: Vec<Region>,
        third: Vec<Region>,
        px: Vec<u32>,
    }
    fn run(option: EngineOption, clear: bool) -> Run {
        let engine = Thorvg::init(0).unwrap();
        let mut canvas = engine.sw_canvas(option).unwrap();
        let mut buffer = vec![GREEN; 64 * 64];
        unsafe { canvas.set_target(&mut buffer, 64, 64, 64, ColorSpace::ABGR8888) }.unwrap();
        let mut fixed = engine.shape().unwrap();
        fixed.append_rect(Rect::new(48.0, 48.0, 8.0, 8.0)).unwrap();
        fixed.set_fill_color(Rgba::new(0, 0, 255, 255)).unwrap();
        canvas.add(fixed).unwrap();
        let mut mover = engine.shape().unwrap();
        mover.append_rect(Rect::new(0.0, 0.0, 8.0, 8.0)).unwrap();
        mover.set_fill_color(Rgba::new(255, 0, 0, 255)).unwrap();
        let mover_raw = mover.raw();
        canvas.add(mover).unwrap();

        canvas.draw(clear).unwrap();
        canvas.sync().unwrap();
        // SAFETY: the canvas owns the shape and keeps it alive.
        unsafe { thorvg_sys::tvg_paint_translate(mover_raw, 16.0, 0.0) };
        canvas.update().unwrap();
        canvas.draw(clear).unwrap();
        let mut second = canvas.dirty_regions().unwrap();
        second.sort_by_key(|r| (r.x_min, r.y_min));
        canvas.sync().unwrap();
        canvas.update().unwrap();
        canvas.draw(clear).unwrap();
        let third = canvas.dirty_regions().unwrap();
        canvas.sync().unwrap();
        drop(canvas);
        Run { second, third, px: buffer }
    }
    let at = |px: &[u32], x: usize, y: usize| px[y * 64 + x];
    let full = Region { x_min: 0, y_min: 0, x_max: 64, y_max: 64 };

    // Partial rendering: only the old and new squares are cleared and
    // repainted. The old square's area is cleared to transparent, so the
    // background there is lost; everything else is left untouched.
    for option in [EngineOption::Default, EngineOption::SmartRender] {
        let r = run(option, false);
        let old = Region { x_min: 0, y_min: 0, x_max: 8, y_max: 8 };
        let new = Region { x_min: 16, y_min: 0, x_max: 24, y_max: 8 };
        assert_eq!(r.second, [old, new], "{option:?}");
        assert!(r.third.is_empty(), "{option:?}: nothing changed, got {:?}", r.third);
        assert_eq!(at(&r.px, 2, 2), 0, "{option:?}: old square cleared");
        assert_eq!(at(&r.px, 18, 2), RED, "{option:?}");
        assert_eq!(at(&r.px, 50, 50), BLUE, "{option:?}");
        assert_eq!(at(&r.px, 30, 40), GREEN, "{option:?}: background kept");
    }

    // `draw(true)` repaints the whole target every time.
    let r = run(EngineOption::Default, true);
    assert_eq!(r.second, [full]);
    assert_eq!(r.third, [full]);
    assert_eq!(at(&r.px, 2, 2), 0);
    assert_eq!(at(&r.px, 30, 40), 0, "whole target cleared");
    assert_eq!(at(&r.px, 18, 2), RED);

    // Without partial rendering `draw(false)` clears nothing: the moved
    // square leaves a trail over the background.
    for option in [EngineOption::None, EngineOption::Aliased] {
        let r = run(option, false);
        assert_eq!(r.second, [full], "{option:?}");
        assert_eq!(r.third, [full], "{option:?}");
        assert_eq!(at(&r.px, 2, 2), RED, "{option:?}: trail");
        assert_eq!(at(&r.px, 18, 2), RED, "{option:?}");
        assert_eq!(at(&r.px, 30, 40), GREEN, "{option:?}");
    }
}

// ── Opaque color spaces ────────────────────────────────────────────

#[test]
fn test_load_raw_opaque_colorspaces() {
    // An X…8888 image overwrites the pixels it fully covers instead of
    // blending onto them, and its top byte is not treated as alpha.
    // Draw over an opaque green background without clearing it.
    fn render(pixel: u32, cs: ColorSpace) -> u32 {
        const OPAQUE_GREEN_ABGR: u32 = 0xff00_ff00;
        let engine = Thorvg::init(0).unwrap();
        let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
        let mut buffer = vec![OPAQUE_GREEN_ABGR; 4 * 4];
        unsafe { canvas.set_target(&mut buffer, 4, 4, 4, ColorSpace::ABGR8888) }.unwrap();
        let mut picture = engine.picture().unwrap();
        picture.load_raw(&[pixel; 4 * 4], 4, 4, cs).unwrap();
        canvas.add(picture).unwrap();
        canvas.draw(false).unwrap();
        canvas.sync().unwrap();
        drop(canvas);
        buffer[5]
    }

    // Red with a zero top byte: copied as-is (XRGB is reordered to the
    // target's ABGR layout first).
    assert_eq!(render(0x0000_00ff, ColorSpace::XBGR8888), 0x0000_00ff);
    assert_eq!(render(0x00ff_0000, ColorSpace::XRGB8888), 0x0000_00ff);
    // The same bytes as ABGR8888 blend onto the green instead.
    assert_ne!(render(0x0000_00ff, ColorSpace::ABGR8888), 0x0000_00ff);
}

#[test]
fn test_load_data_static_requires_nul_terminator() {
    let engine = Thorvg::init(0).unwrap();
    let svg: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"/>"#;

    let mut pic = engine.picture().unwrap();
    let unterminated = svg.to_vec().leak();
    assert_eq!(
        pic.load_data_static(unterminated, MimeType::Svg, None),
        Err(Error::InvalidArguments)
    );
    assert_eq!(
        pic.load_data_static(alloc::vec::Vec::new().leak(), MimeType::Svg, None),
        Err(Error::InvalidArguments)
    );

    let mut terminated = svg.to_vec();
    terminated.push(0);
    pic.load_data_static(terminated.leak(), MimeType::Svg, None).unwrap();
    assert_eq!(pic.size().unwrap(), (8.0, 4.0));
}

#[test]
fn test_load_data_static_lottie_parses_in_place() {
    // The Lottie loader parses a borrowed buffer in place: the reason
    // `load_data_static` takes `&'static mut`.
    const LOTTIE: &[u8] = include_bytes!("../../thorvg-sys/thorvg/test/resources/test.lot");
    let engine = Thorvg::init(0).unwrap();
    let mut buf = LOTTIE.to_vec();
    buf.push(0);
    let buf: &'static mut [u8] = buf.leak();
    let (ptr, len) = (buf.as_ptr(), buf.len());

    let mut pic = engine.picture().unwrap();
    pic.load_data_static(buf, MimeType::Lottie, None).unwrap();
    let (w, h) = pic.size().unwrap();
    assert!(w > 0.0 && h > 0.0);
    // SAFETY: the leaked buffer is never freed, and thorvg is not
    // running while it is read here.
    let after = unsafe { core::slice::from_raw_parts(ptr, len) };
    assert_ne!(&after[..len - 1], LOTTIE);
}

#[test]
fn test_load_raw_static_converts_in_place() {
    // A straight-alpha buffer is premultiplied in place when drawn:
    // the reason `load_raw_static` takes `&'static mut`.
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut target = vec![0u32; 16];
    unsafe { canvas.set_target(&mut target, 4, 4, 4, ColorSpace::ABGR8888) }.unwrap();

    let pixels: &'static mut [u32] = vec![0x8000_00ffu32; 16].leak();
    let ptr = pixels.as_ptr();
    let mut pic = engine.picture().unwrap();
    pic.load_raw_static(pixels, 4, 4, ColorSpace::ABGR8888S).unwrap();
    canvas.add(pic).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();

    // SAFETY: the leaked buffer is never freed, and drawing finished.
    let first = unsafe { ptr.read() };
    assert_eq!(first >> 24, 0x80, "alpha kept");
    assert!(
        (0x7f..=0x80).contains(&(first & 0xff)),
        "red premultiplied by alpha 0x80 in place, got {first:#010x}"
    );
}

#[test]
fn test_load_pixels_static_strided() {
    // 2x2 opaque image in rows of 3: the padding column must not show.
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut target = vec![0u32; 4];
    unsafe { canvas.set_target(&mut target, 2, 2, 2, ColorSpace::ABGR8888) }.unwrap();

    const RED: u32 = 0xff00_00ff;
    const PAD: u32 = 0xffff_0000;
    let mut pic = engine.picture().unwrap();
    assert_eq!(
        pic.load_pixels_static(vec![RED; 5].leak(), 3, 2, 2, ColorSpace::ABGR8888),
        Err(Error::InvalidArguments),
        "shorter than stride * h"
    );
    assert_eq!(
        pic.load_pixels_static(vec![RED; 6].leak(), 1, 2, 2, ColorSpace::ABGR8888),
        Err(Error::InvalidArguments),
        "stride below width"
    );
    pic.load_pixels_static(
        vec![RED, RED, PAD, RED, RED, PAD].leak(),
        3,
        2,
        2,
        ColorSpace::ABGR8888,
    )
    .unwrap();
    canvas.add(pic).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();
    drop(canvas);
    assert_eq!(target, [RED; 4]);
}

#[test]
fn test_sw_canvas_rejects_opaque_colorspace_target() {
    let engine = Thorvg::init(0).unwrap();
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 4 * 4];
    for cs in [ColorSpace::XBGR8888, ColorSpace::XRGB8888] {
        let r = unsafe { canvas.set_target(&mut buffer, 4, 4, 4, cs) };
        assert_eq!(r, Err(Error::NotSupported));
    }
}

// ── Paint user data ────────────────────────────────────────────────

#[test]
fn test_paint_user_data_roundtrip() {
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    assert_eq!(shape.user_data(), 0);

    shape.set_user_data(usize::MAX).unwrap();
    assert_eq!(shape.user_data(), usize::MAX);
    shape.set_user_data(7).unwrap();
    assert_eq!(shape.user_data(), 7);

    // ThorVG leaves the slot behind on duplicate.
    let dup = shape.duplicate().unwrap();
    assert_eq!(dup.user_data(), 0);
}

#[test]
fn test_paint_user_data_via_accessor() {
    let engine = Thorvg::init(0).unwrap();
    let mut scene = engine.scene().unwrap();
    let mut shape = engine.shape().unwrap();
    shape.append_rect(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
    shape.set_user_data(0xC0FFEE).unwrap();
    scene.add(shape).unwrap();

    let mut acc = engine.accessor().unwrap();
    let mut seen = alloc::vec::Vec::new();
    acc.for_each(&scene, |_, paint| {
        seen.push(paint.user_data());
        true
    })
    .unwrap();
    assert!(seen.contains(&0xC0FFEE), "accessor saw tags {seen:?}");
}

// ── Lottie volume & capabilities ───────────────────────────────────

#[test]
fn test_lottie_expressions_supported_matches_features() {
    let _engine = Thorvg::init(0).unwrap();
    assert_eq!(
        LottieAnimation::expressions_supported(),
        cfg!(all(feature = "lottie", feature = "expressions"))
    );
}

#[test]
fn test_lottie_volume_requires_loaded_animation() {
    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    assert_eq!(lottie.set_volume(0.5), Err(Error::InsufficientCondition));
    assert!(lottie.volume().abs() < f32::EPSILON);
}

#[test]
fn test_lottie_master_volume_scales_audio() {
    use alloc::sync::Arc;
    use std::sync::Mutex;

    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    lottie.load_data(LOTTIE_AUDIO_JSON).unwrap();
    assert!((lottie.volume() - 1.0).abs() < f32::EPSILON);

    let volumes: Arc<Mutex<alloc::vec::Vec<f32>>> = Arc::default();
    let volumes_c = Arc::clone(&volumes);
    lottie
        .set_audio_resolver(move |info: &AudioInfo| {
            if info.is_active() {
                volumes_c.lock().unwrap().push(info.volume());
            }
        })
        .unwrap();

    // Each activation (inactive -> active) reports the effective volume.
    let _ = lottie.set_frame(30.0);
    lottie.set_volume(0.5).unwrap();
    assert!((lottie.volume() - 0.5).abs() < f32::EPSILON);
    let _ = lottie.set_frame(90.0);
    let _ = lottie.set_frame(30.0);

    let got = volumes.lock().unwrap().clone();
    assert!(got.len() >= 2, "expected two activations, got {got:?}");
    let (full, half) = (got[0], got[got.len() - 1]);
    assert!(full > 0.0, "unmuted layer reported volume {full}");
    assert!((half - full * 0.5).abs() < 1e-3, "master volume not applied: {got:?}");
}

// ── Video ──────────────────────────────────────────────────────────

/// Whether this build links a `ThorVG` video backend.
const HAS_VIDEO: bool = cfg!(all(feature = "video", any(target_os = "macos", target_os = "ios")));

/// 1 s, 16x16, 10 fps, solid red H.264 clip (see `assets/README.md`).
const RED_MP4: &[u8] = include_bytes!("assets/red_1s.mp4");

#[test]
fn test_video_unsupported_without_backend() {
    let engine = Thorvg::init(0).unwrap();
    let video = engine.video();
    if HAS_VIDEO {
        assert!(video.is_ok());
    } else {
        assert_eq!(video.unwrap_err(), Error::NotSupported);
    }
}

#[test]
fn test_video_unloaded_state() {
    if !HAS_VIDEO {
        return;
    }
    let engine = Thorvg::init(0).unwrap();
    let mut video = engine.video().unwrap();
    assert_eq!(video.play(), Err(Error::InsufficientCondition));
    assert_eq!(video.seek(0.0), Err(Error::InsufficientCondition));
    assert_eq!(video.set_volume(2.0), Err(Error::InvalidArguments));
    assert!(video.duration().abs() < f32::EPSILON);
    assert!(!video.is_looping());
    assert!(!video.is_muted());
}

#[test]
fn test_video_load_and_render_first_frame() {
    if !HAS_VIDEO {
        return;
    }
    let engine = Thorvg::init(0).unwrap();
    let mut video = engine.video().unwrap();
    video.picture_mut().load_data(RED_MP4, MimeType::Mp4, None).unwrap();
    assert!((video.duration() - 1.0).abs() < 0.1, "duration {}", video.duration());

    video.set_loop(true).unwrap();
    assert!(video.is_looping());
    video.set_muted(true).unwrap();
    assert!(video.is_muted());
    video.set_volume(0.25).unwrap();
    assert!((video.volume() - 0.25).abs() < f32::EPSILON);
    assert_eq!(video.seek(5.0), Err(Error::InvalidArguments));
    video.seek(0.5).unwrap();

    // The loader decodes a still frame on load, so it renders without
    // playback. Red in ABGR8888 is 0xff0000ff; allow codec drift.
    let mut canvas = engine.sw_canvas(EngineOption::Default).unwrap();
    let mut buffer = vec![0u32; 16 * 16];
    unsafe { canvas.set_target(&mut buffer, 16, 16, 16, ColorSpace::ABGR8888) }.unwrap();
    let mut frame = video.picture().duplicate().unwrap();
    frame.set_size(16.0, 16.0).unwrap();
    canvas.add(frame).unwrap();
    canvas.draw(true).unwrap();
    canvas.sync().unwrap();
    let px = buffer[8 * 16 + 8];
    let (r, g, b) = (px & 0xff, (px >> 8) & 0xff, (px >> 16) & 0xff);
    assert!(r > 200 && g < 60 && b < 60, "centre pixel {px:#010x} is not red");

    video.play().unwrap();
    video.pause().unwrap();
    video.stop().unwrap();
}

// ── Loader error contract ──────────────────────────────────────────

#[test]
fn test_picture_load_error_codes() {
    // ThorVG 1.1.2 preserves each loader's result: malformed input is
    // `InvalidArguments`, a recognised format whose loader is not
    // compiled in (JPEG never is) is `NotSupported`.
    let engine = Thorvg::init(0).unwrap();
    let mut pic = engine.picture().unwrap();
    assert_eq!(pic.load_data(b"garbage!", MimeType::Png, None), Err(Error::InvalidArguments));
    assert_eq!(pic.load_data(b"garbage!", MimeType::Jpg, None), Err(Error::NotSupported));
    assert_eq!(pic.load_from_str("/nonexistent/x.jpg"), Err(Error::NotSupported));
    assert_eq!(pic.load_from_str("/nonexistent/x.png"), Err(Error::InvalidArguments));
    assert_eq!(pic.load_from_str("/nonexistent/x.xyz"), Err(Error::InvalidArguments));
}

// ── Hit-testing & dynamic tweening ─────────────────────────────────

#[test]
fn test_paint_intersects_region_requires_update() {
    // Hit-testing needs the paint updated on a canvas; a fresh shape
    // misses in both modes.
    let engine = Thorvg::init(0).unwrap();
    let mut shape = engine.shape().unwrap();
    shape.append_rect(Rect::new(0.0, 0.0, 32.0, 32.0)).unwrap();
    assert!(!shape.intersects_region(8, 8, 1, 1, false));
    assert!(!shape.intersects_region(8, 8, 1, 1, true));
}

#[test]
fn test_lottie_tween_to_and_go() {
    let engine = Thorvg::init(0).unwrap();
    let mut lottie = engine.lottie_animation().unwrap();
    assert_eq!(lottie.tween_to(1.0), Err(Error::InsufficientCondition));

    lottie.load_data(LOTTIE_AUDIO_JSON).unwrap();
    // `tween_go` needs a target from `tween_to` first.
    assert_eq!(lottie.tween_go(0.5), Err(Error::InsufficientCondition));
    lottie.tween_to(60.0).unwrap();
    lottie.tween_go(0.5).unwrap();
    lottie.tween_go(1.0).unwrap();
}
