use super::{
    Draw, Fill, FillRule, LineCap, NormalizedF32, Paint, Path, PathBuilder, Rect, Rgb, ShapeKind, Size, Stroke, Surface, Transform, krilla, rgb,
};
use wordcraft_doc::effects::Band;
use wordcraft_layout::display::PathField;

/// Largest page side we write (200", the PDF limit).
const MAX_SIDE: f32 = 14_400.0;

/// Add the segments of a kurbo path to a krilla path.
pub(crate) fn append_path(pb: &mut PathBuilder, path: &kurbo::BezPath) {
    let f = |v: f64| v as f32;
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(p) => pb.move_to(f(p.x), f(p.y)),
            kurbo::PathEl::LineTo(p) => pb.line_to(f(p.x), f(p.y)),
            kurbo::PathEl::QuadTo(a, p) => pb.quad_to(f(a.x), f(a.y), f(p.x), f(p.y)),
            kurbo::PathEl::CurveTo(a, b, p) => pb.cubic_to(f(a.x), f(a.y), f(b.x), f(b.y), f(p.x), f(p.y)),
            kurbo::PathEl::ClosePath => pb.close(),
        }
    }
}

pub(crate) fn clamp_side(v: f32) -> f32 {
    if v.is_finite() { v.clamp(3.0, MAX_SIDE) } else { 612.0 }
}

pub(crate) fn norm(v: f32) -> NormalizedF32 {
    NormalizedF32::new(if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }).unwrap_or(NormalizedF32::ONE)
}

pub(crate) fn fill(c: Rgb, alpha: f32) -> Fill {
    Fill { paint: rgb::Color::new(c.0, c.1, c.2).into(), opacity: norm(alpha), rule: FillRule::NonZero }
}

/// A fill in paint `p`: a colour with its opacity, or a gradient whose stops carry theirs.
pub(crate) fn paint_fill(p: &Paint) -> Fill {
    let stops = |stops: &[(f32, Rgb, f32)]| -> Vec<krilla::paint::Stop> {
        stops
            .iter()
            .map(|(o, c, a)| krilla::paint::Stop { offset: norm(*o), color: rgb::Color::new(c.0, c.1, c.2).into(), opacity: norm(*a) })
            .collect()
    };
    let paint: krilla::paint::Paint = match p {
        Paint::Solid(c, a) => return fill(*c, *a),
        Paint::Linear { p0, p1, stops: st } => krilla::paint::LinearGradient {
            x1: p0.0,
            y1: p0.1,
            x2: p1.0,
            y2: p1.1,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        Paint::Radial { c, r, stops: st } => krilla::paint::RadialGradient {
            fx: c.0,
            fy: c.1,
            fr: 0.0,
            cx: c.0,
            cy: c.1,
            cr: *r,
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        // Word's circle from a focus off the centre: a two-point radial gradient.
        Paint::Field { field: PathField::Circles { from, r0, to, r1 }, stops: st } => krilla::paint::RadialGradient {
            fx: from.0,
            fy: from.1,
            fr: *r0,
            cx: to.0,
            cy: to.1,
            cr: outside(*from, *r0, *to, *r1),
            transform: Transform::default(),
            spread_method: krilla::paint::SpreadMethod::Pad,
            stops: stops(st),
            anti_alias: true,
        }
        .into(),
        // A picture field is drawn by [`fill_picture`]; this fills nothing.
        Paint::Field { .. } => return fill(Rgb::BLACK, 0.0),
    };
    Fill { paint, opacity: NormalizedF32::ONE, rule: FillRule::NonZero }
}

/// The radius of the last circle, about `to`, of a fade between two: `r1`, and a hair more where the first one, of radius
/// `r0` about `from`, touches it from inside, as it does with its focus in a corner of the shape. All the circles between
/// two that touch go through that point. A reader of the file can find no way out of it, and paints all of the shape in the
/// last colour.
fn outside(from: (f32, f32), r0: f32, to: (f32, f32), r1: f32) -> f32 {
    const HAIR: f32 = 1e-4;
    let reach = (to.0 - from.0).hypot(to.1 - from.1) + r0;
    if (reach - r1).abs() <= r1 * HAIR { r1.max(reach) * (1.0 + HAIR) } else { r1 }
}

/// Whether `p` is a path field that the PDF draws as a picture (a rectangle's or an ellipse's), not as
/// a gradient.
pub(crate) fn is_picture_field(p: &Paint) -> bool {
    matches!(p, Paint::Field { field, .. } if !matches!(field, PathField::Circles { .. }))
}

/// The fill to set for a path in paint `p` (`None` for none): a picture field is drawn into `path`
/// by [`fill_picture`] instead and leaves no fill behind.
pub(crate) fn fill_for(s: &mut Surface, p: Option<&Paint>, path: &Path) -> Option<Fill> {
    match p {
        Some(p) if is_picture_field(p) => {
            fill_picture(s, p, path);
            None
        }
        Some(p) => Some(paint_fill(p)),
        None => None,
    }
}

/// Fills `path` with a picture of a rectangle's or an ellipse's path field `p`: its colours sampled
/// at the pixels of its frame, laid over the frame and clipped to `path`. Nothing when `p` has no
/// picture.
pub(crate) fn fill_picture(s: &mut Surface, p: &Paint, path: &Path) {
    let Paint::Field { field, .. } = p else { return };
    let (Some(frame), Some((w, h))) = (field.frame(), p.field_size()) else { return };
    let Some(rgba) = p.field_rgba(w, h, |c| c) else { return };
    let Some(size) = Size::from_wh(frame.w, frame.h) else { return };
    let img = krilla::image::Image::from_rgba8(rgba, w as u32, h as u32);
    s.push_clip_path(path, &FillRule::NonZero);
    s.push_transform(&Transform::from_translate(frame.x, frame.y));
    s.draw_image(img, size);
    s.pop();
    s.pop();
}

pub(crate) fn ok(v: f32) -> bool {
    v.is_finite() && v.abs() < 1e6
}

pub(crate) fn rect_path(r: &Rect) -> Option<Path> {
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.push_rect(krilla::geom::Rect::from_xywh(r.x, r.y, r.w, r.h)?);
    pb.finish()
}

/// What a [`Draw::Clip`] or a [`Draw::Cut`] keeps its items in, the box around that, and the
/// items. `None` for any other draw, and when nothing of its items can show.
pub(crate) fn clipping(d: &Draw) -> Option<(Path, Rect, &[Draw])> {
    match d {
        Draw::Clip { rect, items } => Some((rect_path(rect)?, *rect, items)),
        Draw::Cut { segs, items } => {
            let path = wordcraft_layout::display::seg_path(segs);
            let area = kurbo::Shape::bounding_box(&path);
            if ![area.x0, area.y0, area.x1, area.y1].into_iter().all(|v| ok(v as f32)) {
                return None;
            }
            let mut pb = PathBuilder::new();
            append_path(&mut pb, &path);
            Some((pb.finish()?, Rect::new(area.x0 as f32, area.y0 as f32, area.width() as f32, area.height() as f32), items))
        }
        _ => None,
    }
}

/// `r` grown by `g` points on every side and moved by (`dx`, `dy`).
pub(crate) fn grown(r: &Rect, g: f32, dx: f32, dy: f32) -> Rect {
    Rect { x: r.x - g + dx, y: r.y - g + dy, w: r.w + 2.0 * g, h: r.h + 2.0 * g }
}

/// The copy of a shape that `band` is, in its frame `grown` already.
pub(crate) fn band_path(band: &Band, (kind, corner): (ShapeKind, Option<u32>), grown: &Rect) -> Option<Path> {
    let (kind, corner) = band.outline(kind, corner, (grown.w, grown.h));
    shape_path(kind, grown, corner)
}

/// A shape's shadow and glow, behind it: bands of its silhouette (the same approximation of a
/// blur as the raster renderer, see [`Band`]).
pub(crate) fn shape_effects(
    s: &mut Surface,
    (kind, corner): (ShapeKind, Option<u32>),
    rect: &Rect,
    fx: &wordcraft_doc::effects::ShapeEffects,
    (filled, stroked, sw): (bool, bool, f32),
) {
    let sw = if sw.is_finite() { sw.clamp(0.25, 200.0) } else { 0.75 };
    let silhouette = |s: &mut Surface, c: Rgb, band: &Band, dx: f32, dy: f32| {
        let (a, g) = (band.alpha, band.grow);
        if filled {
            let grow = g + if stroked { sw / 2.0 } else { 0.0 };
            if let Some(p) = band_path(band, (kind, corner), &grown(rect, grow, dx, dy)) {
                s.set_stroke(None);
                s.set_fill(Some(fill(c, a)));
                s.draw_path(&p);
            }
        } else if sw + 2.0 * g > 0.05
            && let Some(p) = shape_path(kind, &grown(rect, 0.0, dx, dy), corner)
        {
            s.set_fill(None);
            s.set_stroke(Some(Stroke { paint: rgb::Color::new(c.0, c.1, c.2).into(), width: sw + 2.0 * g, opacity: norm(a), ..Default::default() }));
            s.draw_path(&p);
        }
    };
    if let Some(sh) = fx.shadow {
        let (dx, dy) = sh.offset();
        for band in sh.bands() {
            silhouette(s, sh.color, &band, dx, dy);
        }
    }
    if let Some(gl) = fx.glow {
        for band in gl.bands() {
            silhouette(s, gl.color, &band, 0.0, 0.0);
        }
    }
    s.set_fill(None);
    s.set_stroke(None);
}

/// Outline of a basic shape in a rectangle (same geometry as the raster renderer); `corner` is a
/// rounded rectangle's ([`wordcraft_doc::connector::ShapeExtra::corner`]).
pub(crate) fn shape_path(kind: ShapeKind, r: &Rect, corner: Option<u32>) -> Option<Path> {
    let flat_ok = kind.is_open() && r.w.max(r.h) > 0.0 && r.w.min(r.h) >= 0.0;
    if !(ok(r.x) && ok(r.y) && ok(r.w) && ok(r.h)) || !(flat_ok || r.w > 0.0 && r.h > 0.0) {
        return None;
    }
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (cx, cy) = (x0 + r.w / 2.0, y0 + r.h / 2.0);
    let mut pb = PathBuilder::new();
    let poly = |pb: &mut PathBuilder, pts: &[(f32, f32)]| {
        for (i, (x, y)) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(*x, *y);
            } else {
                pb.line_to(*x, *y);
            }
        }
        pb.close();
    };
    const K: f32 = 0.552_284_8;
    // Word goes round an ellipse from its left end, up first, which its dashes show.
    let ellipse = |pb: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32| {
        pb.move_to(cx - rx, cy);
        pb.cubic_to(cx - rx, cy - ry * K, cx - rx * K, cy - ry, cx, cy - ry);
        pb.cubic_to(cx + rx * K, cy - ry, cx + rx, cy - ry * K, cx + rx, cy);
        pb.cubic_to(cx + rx, cy + ry * K, cx + rx * K, cy + ry, cx, cy + ry);
        pb.cubic_to(cx - rx * K, cy + ry, cx - rx, cy + ry * K, cx - rx, cy);
        pb.close();
    };
    match kind {
        // A freeform is drawn from its own paths; without them, its frame.
        // (Word goes round a rectangle from its bottom left corner up, which its dashes show.)
        ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Freeform => poly(&mut pb, &[(x0, y1), (x0, y0), (x1, y0), (x1, y1)]),
        ShapeKind::RoundedRectangle => {
            let rad = wordcraft_doc::connector::corner_radius(corner, r.w, r.h);
            let k = rad * (1.0 - K);
            pb.move_to(x0 + rad, y0);
            pb.line_to(x1 - rad, y0);
            pb.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + rad);
            pb.line_to(x1, y1 - rad);
            pb.cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1);
            pb.line_to(x0 + rad, y1);
            pb.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - rad);
            pb.line_to(x0, y0 + rad);
            pb.cubic_to(x0, y0 + k, x0 + k, y0, x0 + rad, y0);
            pb.close();
        }
        ShapeKind::Ellipse => ellipse(&mut pb, cx, cy, r.w / 2.0, r.h / 2.0),
        ShapeKind::FlowchartOr => {
            ellipse(&mut pb, cx, cy, r.w / 2.0, r.h / 2.0);
            pb.move_to(x0, cy);
            pb.line_to(x1, cy);
            pb.move_to(cx, y0);
            pb.line_to(cx, y1);
        }
        ShapeKind::Triangle => poly(&mut pb, &[(cx, y0), (x1, y1), (x0, y1)]),
        ShapeKind::RightTriangle => poly(&mut pb, &[(x0, y0), (x1, y1), (x0, y1)]),
        ShapeKind::Diamond => poly(&mut pb, &[(cx, y0), (x1, cy), (cx, y1), (x0, cy)]),
        // DrawingML's `line`: top-left to bottom-right (flips give the other directions).
        ShapeKind::Line => {
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
        }
        // Connectors are drawn as paths (`Draw::Path`); this is their frame's diagonal.
        ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector => {
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
        }
        ShapeKind::Arrow | ShapeKind::ArrowLeft | ShapeKind::ArrowUp | ShapeKind::ArrowDown => {
            let pts: Vec<(f32, f32)> =
                wordcraft_doc::wrap::arrow_outline(kind, r.w, r.h).iter().map(|&(u, v)| (x0 + u * r.w, y0 + v * r.h)).collect();
            poly(&mut pb, &pts)
        }
        // As the catalogue of presets has them.
        ShapeKind::Star | ShapeKind::Heart => {
            for piece in wordcraft_doc::preset::of_kind(kind, None)?.pieces([x0, y0, r.w, r.h]) {
                append_path(&mut pb, &wordcraft_layout::display::seg_path(&piece.segs));
            }
        }
        // The outer rectangle and the hole wound the other way: a hole under either fill rule.
        ShapeKind::Frame => {
            poly(&mut pb, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
            let t = wordcraft_doc::connector::frame_width(corner, r.w, r.h);
            let (i0, j0, i1, j1) = (x0 + t, y0 + t, x1 - t, y1 - t);
            if i1 > i0 && j1 > j0 {
                poly(&mut pb, &[(i0, j0), (i0, j1), (i1, j1), (i1, j0)]);
            }
        }
    }
    pb.finish()
}

/// Map the document cap to the PDF backend for both shape and path outlines.
pub(crate) fn pdf_line_cap(cap: wordcraft_doc::connector::LineCap) -> LineCap {
    match cap {
        wordcraft_doc::connector::LineCap::Flat => LineCap::Butt,
        wordcraft_doc::connector::LineCap::Square => LineCap::Square,
        wordcraft_doc::connector::LineCap::Round => LineCap::Round,
    }
}
