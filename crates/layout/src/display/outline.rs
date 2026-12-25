//! Lines made into the areas they cover, for what a stroke along a path can't show: corners and
//! ends of their own, a line that stands beside its path.

use kurbo::{BezPath, Cap, Join, Shape as _, StrokeOpts};

use super::{Draw, Paint, PathSeg};

/// How far a corner's point may reach, in line widths (`a:miter/@lim`, what Office writes).
pub(super) const MITER_LIMIT: f64 = 8.0;
/// How closely a curve is followed by the outlines made of it, points.
pub(super) const TOLERANCE: f64 = 0.05;
/// The most dashes a line is drawn with: one of more is drawn whole.
const MAX_DASHES: f64 = 20_000.0;

/// What a line `width` wide along `path` covers, in `dashes` (dash and gap in turn; none: whole)
/// that begin `offset` into them.
pub(super) fn stroked(path: &BezPath, width: f64, join: Join, cap: Cap, (dashes, offset): (&[f64], f64)) -> BezPath {
    let period: f64 = dashes.iter().sum();
    let fits = period > 0.0 && path.perimeter(1.0) / period * dashes.len() as f64 <= MAX_DASHES;
    let style = kurbo::Stroke::new(width).with_join(join).with_miter_limit(MITER_LIMIT).with_caps(cap);
    let style = if fits { style.with_dashes(offset, dashes) } else { style };
    kurbo::stroke(path.iter(), &style, &StrokeOpts::default(), TOLERANCE)
}

/// `path` filled with `paint`, without a line.
pub(super) fn filled(path: &BezPath, paint: Paint) -> Draw {
    Draw::Path { segs: segments(path), fill: Some(paint), stroke: None, stroke_width: 0.0, dash: Vec::new(), cap: Default::default() }
}

/// `path` in the pieces a page is drawn with.
pub(super) fn segments(path: &BezPath) -> Vec<PathSeg> {
    let at = |p: kurbo::Point| (p.x as f32, p.y as f32);
    let mut from = kurbo::Point::ZERO;
    let mut out = Vec::with_capacity(path.elements().len());
    for el in path {
        let cubic = |a: kurbo::Point, b: kurbo::Point, c: kurbo::Point| {
            let ((ax, ay), (bx, by), (cx, cy)) = (at(a), at(b), at(c));
            PathSeg::Cubic(ax, ay, bx, by, cx, cy)
        };
        out.push(match el {
            kurbo::PathEl::MoveTo(p) => PathSeg::Move(at(p).0, at(p).1),
            kurbo::PathEl::LineTo(p) => PathSeg::Line(at(p).0, at(p).1),
            kurbo::PathEl::QuadTo(a, p) => {
                let c = kurbo::QuadBez::new(from, a, p).raise();
                cubic(c.p1, c.p2, c.p3)
            }
            kurbo::PathEl::CurveTo(a, b, p) => cubic(a, b, p),
            kurbo::PathEl::ClosePath => PathSeg::Close,
        });
        from = el.end_point().unwrap_or(from);
    }
    out
}
