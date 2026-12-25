//! Pictures as they are drawn: cut to the shape they are given, over their shadow and glow, with
//! the fill behind them, the line around them and their soft edges ([`PictureLook`]), the way
//! Word draws them.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use kurbo::{Affine, BezPath, Cap, Join, Shape as _, Vec2};
use wordcraft_doc::connector::LineCap;
use wordcraft_doc::effects::{Band, ShapeEffects};
use wordcraft_doc::picture_look::{LineJoin, PictureLook};
use wordcraft_doc::preset::{Piece, Preset};

use super::objects::effects_in;
use super::outline::{MITER_LIMIT, TOLERANCE, filled, segments, stroked};
use super::{Document, Draw, Paint, PathSeg, Rect, Rgb, Spin, paint_for, seg_path};

/// How far the line reaches in under the picture's edge, points, so that no hairline of the page
/// shows between the two.
const TUCK: f32 = 0.2;

/// The draws of `picture` (a [`Draw::Image`]) with `look`, before any turn; `spin` is all the
/// turns it is then drawn inside.
pub(super) fn picture_draws(doc: &Document, picture: Draw, look: Option<&PictureLook>, spin: Spin) -> Vec<Draw> {
    let Draw::Image { rect, media, crop, .. } = &picture else { return vec![picture] };
    let Some(look) = look.filter(|look| look.is_drawn()) else { return vec![picture] };
    let rect = *rect;
    let effects = effects_in(look.effects, spin).sanitized();
    let pieces = look.shape.as_ref().map(|shape| shape.pieces([rect.x, rect.y, rect.w, rect.h])).unwrap_or_default();
    let cover = if effects.is_empty() {
        Cover::Frame(rect)
    } else {
        match &look.shape {
            Some(shape) => Cover::Outline(rect, silhouette(shape, rect)),
            None if look.line.is_some() || look.fill.is_some() => Cover::Frame(rect),
            None => doc.media.get(media).and_then(|bytes| opaque_outline(bytes, *crop, rect)).map_or(Cover::Frame(rect), |o| Cover::Outline(rect, o)),
        }
    };
    let mut out = shadows(&cover, look, &effects);
    let body = Body { picture: &picture, rect, look, pieces: &pieces };
    match effects.soft_edge {
        None => body.draws(1.0, true, &mut out),
        Some(radius) => soft_edges(&cover, &body, radius, &mut out),
    }
    out
}

/// What a picture covers of its rectangle: what casts its shadow.
enum Cover {
    /// All of it.
    Frame(Rect),
    /// The shape it is cut to, or its opaque pixels.
    Outline(Rect, BezPath),
}

impl Cover {
    /// Its outline with the edges `grow` further out (further in when negative), a rectangle's
    /// corners rounded by `corner`. `None` when nothing is left of it.
    fn grown(&self, grow: f32, corner: f32) -> Option<BezPath> {
        match self {
            Cover::Frame(rect) => frame(*rect, grow, corner, false),
            Cover::Outline(_, path) if grow > 0.0 => {
                let ring = stroked(path, 2.0 * f64::from(grow), Join::Round, Cap::Butt, (&[], 0.0));
                // Both the same way around, or they would cancel out where they overlap.
                let mut out = if ring.area() * path.area() < 0.0 { path.reverse_subpaths() } else { path.clone() };
                out.extend(ring);
                Some(out)
            }
            Cover::Outline(rect, path) => {
                let (w, h) = (rect.w + 2.0 * grow, rect.h + 2.0 * grow);
                let centre = Vec2::new(f64::from(rect.x + rect.w / 2.0), f64::from(rect.y + rect.h / 2.0));
                (w > 0.0 && h > 0.0).then(|| {
                    let scale = Affine::scale_non_uniform(f64::from(w / rect.w), f64::from(h / rect.h));
                    Affine::translate(centre) * scale * Affine::translate(-centre) * path.clone()
                })
            }
        }
    }

    /// Its shorter side.
    fn side(&self) -> f32 {
        let (Cover::Frame(rect) | Cover::Outline(rect, _)) = self;
        rect.w.min(rect.h)
    }
}

/// The shadow and the glow of a picture that covers `cover`, from the outer edge of its line.
fn shadows(cover: &Cover, look: &PictureLook, effects: &ShapeEffects) -> Vec<Draw> {
    let line = look.line_width();
    // The corners a round line has already.
    let round = if look.join.is_round() { line / 2.0 } else { 0.0 };
    let mut out = Vec::new();
    let mut fade = |bands: Vec<Band>, offset: (f32, f32), color: Rgb| {
        for band in bands {
            let Some(path) = cover.grown(line + band.grow, round + band.corner) else { continue };
            let moved = Affine::translate((f64::from(offset.0), f64::from(offset.1))) * path;
            out.push(filled(&moved, Paint::Solid(color, band.alpha)));
        }
    };
    if let Some(s) = effects.shadow {
        fade(s.bands(), s.offset(), s.color);
    }
    if let Some(g) = effects.glow {
        fade(g.bands(), (0.0, 0.0), g.color);
    }
    out
}

/// `body` fading out towards its edges: the same draws over one another, each cut a little
/// further in than the last.
fn soft_edges(cover: &Cover, body: &Body<'_>, radius: f32, out: &mut Vec<Draw>) {
    let line = body.look.line_width();
    if radius <= 0.0 {
        return body.draws(1.0, true, out);
    }
    let steps = Band::soft(radius, cover.side() + 2.0 * line, 1.0);
    let copies: Vec<(f32, BezPath)> = steps.iter().filter_map(|band| Some((band.alpha, cover.grown(line + band.grow, band.corner)?))).collect();
    let last = copies.len().saturating_sub(1);
    for (i, (alpha, path)) in copies.into_iter().enumerate() {
        let mut items = Vec::new();
        body.draws(alpha, i == last, &mut items);
        out.push(Draw::Cut { segs: segments(&path), items });
    }
}

/// The picture itself with its fill and its line.
struct Body<'a> {
    picture: &'a Draw,
    rect: Rect,
    look: &'a PictureLook,
    /// The pieces of the shape it is cut to; none for its whole rectangle.
    pieces: &'a [Piece],
}

impl Body<'_> {
    /// Its draws, `alpha` opaque. Only when `described` one of them has the picture's description
    /// and its link: it is one picture however often it is drawn.
    fn draws(&self, alpha: f32, described: bool, out: &mut Vec<Draw>) {
        let fill = self.look.fill.as_ref().and_then(|fill| paint_for(fill, self.rect)).map(|paint| paint.faded(alpha));
        let line = self.line().map(|(paint, width)| (paint.faded(alpha), width));
        if self.pieces.is_empty() {
            out.extend(fill.zip(frame(self.rect, 0.0, 0.0, false)).map(|(paint, path)| filled(&path, paint)));
            out.extend(
                line.into_iter()
                    .flat_map(|(paint, width)| frame_line(self.rect, self.look, width).into_iter().map(move |p| filled(&p, paint.clone()))),
            );
            out.push(self.picture(alpha, described));
            return;
        }
        let shape_open = self.look.shape.as_ref().is_some_and(Preset::is_open);
        let last = self.pieces.iter().rposition(|piece| piece.fill.is_some());
        for (i, piece) in self.pieces.iter().enumerate() {
            if let Some((paint, width)) = line.as_ref().filter(|_| piece.stroke) {
                let open = shape_open || (piece.fill.is_none() && ends_loose(&piece.segs));
                out.push(filled(&shape_line(&seg_path(&piece.segs), self.look, *width, open), paint.clone()));
            }
            let Some(shade) = piece.fill else { continue };
            out.extend(fill.as_ref().map(|paint| filled(&seg_path(&piece.segs), paint.shaded(shade))));
            let mut items = vec![self.picture(alpha, described && last == Some(i))];
            if shade != 0.0 {
                let tint = if shade > 0.0 { Rgb::WHITE } else { Rgb::BLACK };
                items.push(filled(&seg_path(&piece.segs), Paint::Solid(tint, shade.abs() * alpha)));
            }
            out.push(Draw::Cut { segs: piece.segs.clone(), items });
        }
    }

    /// What its line is painted with, and how wide it is.
    fn line(&self) -> Option<(Paint, f32)> {
        let width = self.look.line_width();
        let Rect { x, y, w, h } = self.rect;
        let outer = Rect::new(x - width, y - width, w + 2.0 * width, h + 2.0 * width);
        Some((paint_for(self.look.line.as_ref()?, outer)?, width))
    }

    fn picture(&self, share: f32, described: bool) -> Draw {
        let mut draw = self.picture.clone();
        if let Draw::Image { alpha, alt, link, decorative, .. } = &mut draw {
            *alpha *= share;
            if !described {
                (*alt, *link, *decorative) = (String::new(), None, true);
            }
        }
        draw
    }
}

/// The line `width` wide around a rectangle: it stands outside, its inner edge on the
/// rectangle's.
fn frame_line(rect: Rect, look: &PictureLook, width: f32) -> Vec<BezPath> {
    // The corners are drawn along the middle of the line, so only what is outside that is round.
    let corner = |out: f32| if look.join == LineJoin::Miter { 0.0 } else { (out - width / 2.0).max(0.0) };
    let bevel = look.join == LineJoin::Bevel;
    let line = |&(from, to): &(f32, f32)| {
        let (outer, inner) = (width * (1.0 - from), width * (1.0 - to));
        if !look.dash.is_solid() {
            let middle = (outer + inner) / 2.0;
            return Some(dashed(&frame(rect, middle, corner(middle), bevel)?, look, outer - inner, width));
        }
        let mut ring = frame(rect, outer, corner(outer), bevel)?;
        let hole = if inner > 0.0 { frame(rect, inner, corner(inner), bevel) } else { frame(rect, -TUCK, 0.0, false) };
        ring.extend(hole?.reverse_subpaths());
        Some(ring)
    };
    look.compound.parts().iter().filter_map(line).collect()
}

/// The line `width` wide along a piece of the shape a picture is cut to: outside it, or on both
/// sides of it when the shape is `open` (a bracket). A line made of several is drawn as one.
fn shape_line(path: &BezPath, look: &PictureLook, width: f32, open: bool) -> BezPath {
    if open {
        return dashed(path, look, 2.0 * width, width);
    }
    dashed(&beside(path, f64::from(width - TUCK) / 2.0), look, width + TUCK, width)
}

/// Whether one of the lines in `segs` ends where nothing was drawn before it, as a bracket does and
/// the edges of a cube, which run into one another, don't.
fn ends_loose(segs: &[PathSeg]) -> bool {
    let mut seen: Vec<(f32, f32)> = Vec::new();
    let mut last = None;
    let loose =
        |seen: &[(f32, f32)], last: Option<(f32, f32)>| last.is_some_and(|(x, y): (f32, f32)| !seen.iter().any(|(a, b)| (a - x).hypot(b - y) < 0.01));
    for seg in segs {
        match *seg {
            PathSeg::Move(x, y) => {
                if loose(&seen, last) {
                    return true;
                }
                seen.extend(last);
                seen.push((x, y));
                last = None;
            }
            PathSeg::Line(x, y) | PathSeg::Cubic(.., x, y) => {
                seen.extend(last);
                last = Some((x, y));
            }
            PathSeg::Close => last = None,
        }
    }
    loose(&seen, last)
}

/// `path` stroked `thick` wide with the dashes, caps and corners of `look`, whose line is `width`
/// wide in all.
fn dashed(path: &BezPath, look: &PictureLook, thick: f32, width: f32) -> BezPath {
    let join = match look.join {
        LineJoin::Round => Join::Round,
        LineJoin::Bevel => Join::Bevel,
        LineJoin::Miter => Join::Miter,
    };
    let cap = match look.cap {
        LineCap::Flat => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    let pattern = look.dash.pattern_with_cap(width, look.cap);
    let offset = f64::from(look.cap.dash_offset(&pattern, width, true));
    let dashes: Vec<f64> = pattern.into_iter().map(f64::from).collect();
    stroked(path, f64::from(thick), join, cap, (&dashes, offset))
}

/// `path` moved `by` to its outer side, its corners pointed: the left of a path that runs
/// clockwise (and so of the holes in it, which run the other way).
fn beside(path: &BezPath, by: f64) -> BezPath {
    let by = if path.area() < 0.0 { -by } else { by };
    let mut out = BezPath::new();
    let mut points: Vec<kurbo::Point> = Vec::new();
    let mut finish = |points: &mut Vec<kurbo::Point>, closed: bool| {
        points.dedup_by(|a, b| a.distance(*b) < 1e-3);
        while closed && points.len() > 1 && points.first().zip(points.last()).is_some_and(|(a, b)| a.distance(*b) < 1e-3) {
            points.pop();
        }
        moved_beside(points, by, closed, &mut out);
        points.clear();
    };
    kurbo::flatten(path.iter(), TOLERANCE, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            finish(&mut points, false);
            points.push(p);
        }
        kurbo::PathEl::ClosePath => finish(&mut points, true),
        el => points.extend(el.end_point()),
    });
    finish(&mut points, false);
    out
}

/// [`beside`] for one run of straight pieces through `points`.
fn moved_beside(points: &[kurbo::Point], by: f64, closed: bool, out: &mut BezPath) {
    let n = points.len();
    if n < 2 {
        return;
    }
    // The way out of the piece from point `i` to the next.
    let outwards = |i: usize| {
        let (a, b) = (points[i % n], points[(i + 1) % n]);
        let along = (b - a) / a.distance(b);
        Vec2::new(along.y, -along.x)
    };
    for (i, p) in points.iter().enumerate() {
        let next = (closed || i + 1 < n).then(|| outwards(i));
        let before = (closed || i > 0).then(|| outwards(i + n - 1));
        let (a, b) = (before.or(next).unwrap_or_default(), next.or(before).unwrap_or_default());
        // Where the two moved pieces meet: far out at a sharp point, at most as far as a corner goes.
        let bend = (1.0 + a.dot(b)).max(2.0 / (MITER_LIMIT * MITER_LIMIT));
        let to = *p + (a + b) / bend * by;
        if i == 0 { out.move_to(to) } else { out.line_to(to) }
    }
    if closed {
        out.close_path();
    }
}

/// `rect` with its edges `grow` further out and its corners rounded by `corner` (`bevel`: cut),
/// from its bottom left corner up, as Word goes round it. `None` when nothing is left of it.
fn frame(rect: Rect, grow: f32, corner: f32, bevel: bool) -> Option<BezPath> {
    let grown = kurbo::Rect::new(f64::from(rect.x), f64::from(rect.y), f64::from(rect.right()), f64::from(rect.bottom()))
        .inflate(f64::from(grow), f64::from(grow));
    let (w, h) = (f64::from(rect.w + 2.0 * grow), f64::from(rect.h + 2.0 * grow));
    if !(w > 0.0 && h > 0.0 && grown.is_finite()) {
        return None;
    }
    let (x0, y0, x1, y1) = (grown.x0, grown.y0, grown.x1, grown.y1);
    let r = f64::from(corner).clamp(0.0, w.min(h) / 2.0);
    let mut out = BezPath::new();
    if r <= 1e-3 {
        out.move_to((x0, y1));
        for p in [(x0, y0), (x1, y0), (x1, y1)] {
            out.line_to(p);
        }
        out.close_path();
        return Some(out);
    }
    // How far along to its corner a quarter circle's curve is held.
    let k = r * (1.0 - 0.552_284_75);
    out.move_to((x0, y1 - r));
    let corners = [
        [(x0, y0 + r), (x0, y0 + k), (x0 + k, y0), (x0 + r, y0)],
        [(x1 - r, y0), (x1 - k, y0), (x1, y0 + k), (x1, y0 + r)],
        [(x1, y1 - r), (x1, y1 - k), (x1 - k, y1), (x1 - r, y1)],
        [(x0 + r, y1), (x0 + k, y1), (x0, y1 - k), (x0, y1 - r)],
    ];
    for [to, a, b, end] in corners {
        out.line_to(to);
        if bevel { out.line_to(end) } else { out.curve_to(a, b, end) }
    }
    out.close_path();
    Some(out)
}

fn silhouette(shape: &Preset, rect: Rect) -> BezPath {
    seg_path(&shape.silhouette([rect.x, rect.y, rect.w, rect.h]))
}

/// A picture whose opaque pixels were looked at: its bytes, its crop, and their edges across it
/// (`None`: all of it is opaque).
type Seen = (Weak<Vec<u8>>, [u32; 4], Option<Arc<Vec<Vec<(f32, f32)>>>>);

/// The pictures looked at last, as a page is drawn again and again.
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// How many of them are kept.
const MAX_SEEN: usize = 64;

/// The outline of the opaque pixels of picture `bytes` cropped to `crop` and drawn in `rect`;
/// `None` when that is `rect`.
fn opaque_outline(bytes: &Arc<Vec<u8>>, crop: [f32; 4], rect: Rect) -> Option<BezPath> {
    let key = crop.map(f32::to_bits);
    // While its weak reference is kept, no other bytes can have the address.
    let same = |(seen, at, _): &&Seen| std::ptr::eq(seen.as_ptr(), Arc::as_ptr(bytes)) && *at == key;
    let known = SEEN.lock().unwrap_or_else(PoisonError::into_inner).iter().find(same).map(|(.., edges)| edges.clone());
    let edges = known.unwrap_or_else(|| {
        let edges = crate::contour::opaque_edges(bytes, crop).map(Arc::new);
        let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|(bytes, ..)| bytes.strong_count() > 0);
        if seen.len() >= MAX_SEEN {
            seen.remove(0);
        }
        seen.push((Arc::downgrade(bytes), key, edges.clone()));
        edges
    })?;
    let mut path = BezPath::new();
    for points in edges.iter() {
        for (i, (u, v)) in points.iter().enumerate() {
            let p = (f64::from(rect.x + u * rect.w), f64::from(rect.y + v * rect.h));
            if i == 0 { path.move_to(p) } else { path.line_to(p) }
        }
        path.close_path();
    }
    Some(path)
}

#[cfg(test)]
mod tests;
