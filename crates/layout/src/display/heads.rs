//! Arrowheads: what stands at the ends of a line (`a:headEnd` and `a:tailEnd`, ECMA-376
//! §20.1.8.38 and §20.1.8.57), each kind as Word draws it.

use kurbo::{BezPath, Cap, Join};
use wordcraft_doc::connector::{ArrowKind, ArrowStyle, LineCap};

use super::objects::path_stroke_width;
use super::outline::{segments, stroked};
use super::{Draw, Paint, PathSeg, Rgb};

/// Where the notch in the back of a stealth arrowhead is, along its length from the tip.
const NOTCH: f32 = 0.6;
/// How far an open arrowhead's legs reach to each side, for its width: they stand at 30° to the
/// line when it is as long as it is wide.
const LEG_REACH: f32 = 0.577_350_3;
/// How far along to its corner a quarter circle's curve is held.
const QUARTER: f32 = 0.552_284_8;

/// An arrowhead at the end `tip` of a line `stroke_width` wide, where the line runs along unit
/// vector `dir`: as long and as wide as `style` makes it ([`ArrowStyle::dims`]).
///
/// A triangle, a stealth arrowhead and an open one point at the line's end; a diamond and an oval
/// stand on it, half of them past it. The legs of an open one are as thick as the line, with round
/// ends.
pub(super) fn arrowhead(tip: (f32, f32), (dx, dy): (f32, f32), stroke_width: f32, style: ArrowStyle, color: Rgb) -> Draw {
    let (len, wide) = style.dims(stroke_width);
    // The point `back` along the line from its end, `side` points to one side of it.
    let at = |back: f32, side: f32| (tip.0 - dx * back - dy * side, tip.1 - dy * back + dx * side);
    let (reach, half) = (len / 2.0, wide / 2.0);
    let segs = match style.kind {
        ArrowKind::Triangle => polygon(&[at(0.0, 0.0), at(len, half), at(len, -half)]),
        ArrowKind::Stealth => polygon(&[at(0.0, 0.0), at(len, half), at(len * NOTCH, 0.0), at(len, -half)]),
        ArrowKind::Diamond => polygon(&[at(-reach, 0.0), at(0.0, half), at(reach, 0.0), at(0.0, -half)]),
        ArrowKind::Oval => {
            let quarter = |(b0, s0): (f32, f32), (b1, s1): (f32, f32)| {
                // From one of its four ends to the next, held towards the corner between them.
                let (corner_back, corner_side) = (b0 + b1, s0 + s1);
                let (ax, ay) = at(b0 + (corner_back - b0) * QUARTER, s0 + (corner_side - s0) * QUARTER);
                let (bx, by) = at(b1 + (corner_back - b1) * QUARTER, s1 + (corner_side - s1) * QUARTER);
                let (x, y) = at(b1, s1);
                PathSeg::Cubic(ax, ay, bx, by, x, y)
            };
            let ends = [(-reach, 0.0), (0.0, half), (reach, 0.0), (0.0, -half), (-reach, 0.0)];
            let (x, y) = at(-reach, 0.0);
            let mut segs = vec![PathSeg::Move(x, y)];
            segs.extend(ends.windows(2).filter_map(|w| Some(quarter(*w.first()?, *w.last()?))));
            segs.push(PathSeg::Close);
            segs
        }
        ArrowKind::Arrow => {
            let width = path_stroke_width(stroke_width);
            let back = legs_meet(width, (len, wide));
            let point = |(x, y): (f32, f32)| (f64::from(x), f64::from(y));
            let mut legs = BezPath::new();
            legs.move_to(point(at(back + len, wide * LEG_REACH)));
            legs.line_to(point(at(back, 0.0)));
            legs.line_to(point(at(back + len, -wide * LEG_REACH)));
            segments(&stroked(&legs, f64::from(width), Join::Miter, Cap::Round, (&[], 0.0)))
        }
    };
    Draw::Path { segs, fill: Some(Paint::solid(color)), stroke: None, stroke_width: 0.0, dash: Vec::new(), cap: Default::default() }
}

fn polygon(corners: &[(f32, f32)]) -> Vec<PathSeg> {
    let step = |(i, &(x, y)): (usize, &(f32, f32))| if i == 0 { PathSeg::Move(x, y) } else { PathSeg::Line(x, y) };
    corners.iter().enumerate().map(step).chain([PathSeg::Close]).collect()
}

/// How far back from the line's end the legs of an open arrowhead `len` long and `wide` wide meet,
/// `width` thick each, for the point between them to be on it.
fn legs_meet(width: f32, (len, wide): (f32, f32)) -> f32 {
    let side = wide * LEG_REACH;
    width / 2.0 * len.hypot(side) / side.max(f32::EPSILON)
}

/// How far short of its end a line `stroke_width` wide with `cap` ends stops, so that none of its
/// stroke shows outside the arrowhead (#6767): where the head is as wide as the stroke, or where
/// the legs of an open one meet, plus what the cap reaches past the end. A head is at least twice
/// as wide as its line, so this is inside the head; never past its base. Under a diamond or an
/// oval, which stand on the end, the line runs to it.
pub(super) fn arrow_inset(stroke_width: f32, style: ArrowStyle, cap: LineCap) -> f32 {
    let width = path_stroke_width(stroke_width);
    let (len, wide) = style.dims(stroke_width);
    let reach = if cap == LineCap::Flat { 0.0 } else { width / 2.0 };
    match style.kind {
        ArrowKind::Triangle | ArrowKind::Stealth => (len * width / wide.max(f32::EPSILON) + reach).clamp(0.0, len),
        ArrowKind::Arrow => legs_meet(width, (len, wide)) + reach,
        ArrowKind::Diamond | ArrowKind::Oval => 0.0,
    }
}

#[cfg(test)]
mod tests;
