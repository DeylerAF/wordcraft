//! Word's path gradients that no radial gradient draws. Each gives every point a position `t`:
//! 0 at the focus, 1 at the outline. The stops of the gradient then give the colour of `t`, as
//! for the other gradients.
//!
//! Measured from Word for the web (the "fades" round): a `circle` with its focus off the centre is
//! two circles, the first at the focus and the last around the whole frame, and those between go
//! from one to the other as a two-point radial gradient does; a `rect` takes the larger of the
//! horizontal and vertical shares of the way from the focus rectangle to the sides of the frame
//! (a pyramid); a `shape` on an ellipse is the outline scaled about the focus, so its `t` is the
//! share of the way from the focus rectangle to the ellipse along the ray through the point. The
//! same idea as the presentation engine's path gradients (DeckCraft's `pathgrad.rs`, same licence).

use wordcraft_geom::{Point, Rect, Spin};

/// The position `t` of a point in a path gradient that is not a radial one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathField {
    /// `circle` with its focus off the centre: a two-point radial gradient from the circle of
    /// radius `r0` about `from` (the focus rectangle's centre, and its half diagonal) to the circle
    /// of radius `r1` about `to` (the frame's centre, and its half diagonal).
    Circles { from: (f32, f32), r0: f32, to: (f32, f32), r1: f32 },
    /// `rect`: the larger of the horizontal and vertical shares from `focus` to the sides of
    /// `frame`.
    Rect { focus: Rect, frame: Rect, turn: Option<Turn> },
    /// `shape` on an ellipse inscribed in `frame`: the share of the way from `focus` to the ellipse
    /// along the ray through the point.
    Ellipse { focus: Rect, frame: Rect, turn: Option<Turn> },
}

/// The turn of a shape whose gradient doesn't turn with it: `focus` and `frame` of the field lie on
/// the page, and the shape is drawn in `frame`, which `spin` turns about its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub spin: Spin,
    pub frame: Rect,
}

impl Turn {
    /// Where the point of the drawn shape is on the page.
    fn on_page(self, (x, y): (f32, f32)) -> (f32, f32) {
        let r = self.frame;
        self.spin.apply(r.x + r.w / 2.0, r.y + r.h / 2.0, x, y)
    }
}

impl PathField {
    /// The frame that a shape painted with a [`PathField::Rect`] or a [`PathField::Ellipse`] is drawn
    /// in, for a picture of the field; `None` for the circles, which are drawn without one.
    pub fn frame(&self) -> Option<Rect> {
        match *self {
            PathField::Circles { .. } => None,
            PathField::Rect { frame, turn, .. } | PathField::Ellipse { frame, turn, .. } => Some(turn.map_or(frame, |turn| turn.frame)),
        }
    }

    /// The position of (`x`, `y`): 0 at the focus, 1 at the outline and beyond it. A point that
    /// isn't finite is at the focus.
    pub fn position(&self, x: f32, y: f32) -> f32 {
        if !(x.is_finite() && y.is_finite()) {
            return 0.0;
        }
        let place = |turn: Option<Turn>| turn.map_or((x, y), |turn| turn.on_page((x, y)));
        let t = match *self {
            PathField::Circles { from, r0, to, r1 } => circles(from, r0, to, r1, (x, y)),
            PathField::Rect { focus, frame, turn } => rect(focus, frame, place(turn)),
            PathField::Ellipse { focus, frame, turn } => ellipse(focus, frame, place(turn)),
        };
        if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 }
    }
}

/// The share of `d` of `room` (the way from the focus to the side of the frame); a side with no
/// room is reached at once.
fn share(d: f32, room: f32) -> f32 {
    if room > 0.0 { d / room } else { 1.0 }
}

/// Along one axis: how far `v` lies outside the focus span `lo..=hi`, as a share of the way to the
/// frame's side (`edge_lo`, `edge_hi`). Inside the span, 0.
fn axis_share(v: f32, lo: f32, hi: f32, edge_lo: f32, edge_hi: f32) -> f32 {
    if v < lo {
        share(lo - v, lo - edge_lo)
    } else if v > hi {
        share(v - hi, edge_hi - hi)
    } else {
        0.0
    }
}

/// `rect`: the larger of the two axis shares.
fn rect(focus: Rect, frame: Rect, (x, y): (f32, f32)) -> f32 {
    let x = axis_share(x, focus.x, focus.right(), frame.x, frame.right());
    let y = axis_share(y, focus.y, focus.bottom(), frame.y, frame.bottom());
    x.max(y)
}

/// `shape` on an ellipse: the outline of the frame's ellipse scaled about the focus. The ray from
/// the focus rectangle's centre through the point meets the ellipse at `lambda` times the
/// distance to the point; the focus rectangle's edge is at `edge` of it. Word's share is the way
/// from that edge to the outline.
fn ellipse(focus: Rect, frame: Rect, (x, y): (f32, f32)) -> f32 {
    if focus.contains(Point::new(x, y)) {
        return 0.0;
    }
    let (a, b) = (frame.w / 2.0, frame.h / 2.0);
    if !(a > 0.0 && b > 0.0) {
        return 1.0;
    }
    let c = (focus.x + focus.w / 2.0, focus.y + focus.h / 2.0);
    let (vx, vy) = (x - c.0, y - c.1);
    if vx == 0.0 && vy == 0.0 {
        return 0.0;
    }
    // Where the ray leaves the focus rectangle, as a share of the way to the point.
    let kx = if vx != 0.0 { (focus.w / 2.0) / vx.abs() } else { f32::INFINITY };
    let ky = if vy != 0.0 { (focus.h / 2.0) / vy.abs() } else { f32::INFINITY };
    let edge = kx.min(ky).min(1.0);
    // The ellipse about its centre `o`: points `c + lambda * v` on it solve
    // A lambda^2 + 2 B lambda + K = 0.
    let (ox, oy) = (frame.x + a, frame.y + b);
    let (wx, wy) = (c.0 - ox, c.1 - oy);
    let aa = (vx / a).powi(2) + (vy / b).powi(2);
    let bb = (wx * vx) / (a * a) + (wy * vy) / (b * b);
    let kk = (wx / a).powi(2) + (wy / b).powi(2) - 1.0;
    let disc = bb * bb - aa * kk;
    if !(aa > 0.0 && disc >= 0.0) {
        return 1.0;
    }
    let lambda = (-bb + disc.sqrt()) / aa;
    if lambda.is_nan() || lambda <= edge {
        return 1.0;
    }
    ((1.0 - edge) / (lambda - edge)).clamp(0.0, 1.0)
}

/// `circle` from `from` (radius `r0`) to `to` (radius `r1`): the circle of radius `r0 + s (r1 - r0)`
/// about `from + s (to - from)` through the point, with the smallest `s` that gives one. All of these
/// circles go through a focus that is on the last one (a corner of the frame): the smallest `s` gives
/// it the first colour, as Word does.
fn circles(from: (f32, f32), r0: f32, to: (f32, f32), r1: f32, (x, y): (f32, f32)) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (vx, vy) = (x - from.0, y - from.1);
    let dr = r1 - r0;
    let k = vx * vx + vy * vy - r0 * r0;
    // |v - s d|^2 = (r0 + s dr)^2, as a quadratic a s^2 + b s + k = 0.
    let a = dx * dx + dy * dy - dr * dr;
    let b = -2.0 * (vx * dx + vy * dy + r0 * dr);
    let mut disc = b * b - 4.0 * a * k;
    // One root twice, as the centre of a centred focus has, can come out a rounding error below zero.
    let scale = b * b + (4.0 * a * k).abs();
    if disc < 0.0 && -disc <= 1e-5 * scale {
        disc = 0.0;
    }
    if !disc.is_finite() || disc < 0.0 {
        return 1.0;
    }
    // The stable form of both roots: q/a and k/q, so a nearly linear one keeps its precision.
    let q = -0.5 * (b + if b >= 0.0 { disc.sqrt() } else { -disc.sqrt() });
    let mut roots = [f32::NAN; 2];
    if a != 0.0 {
        roots[0] = q / a;
    }
    if q != 0.0 {
        roots[1] = k / q;
    } else if k == 0.0 {
        // The point is the focus: on every circle, the first.
        roots[1] = 0.0;
    }
    roots
        .into_iter()
        .filter(|s| s.is_finite() && r0 + s * dr >= 0.0)
        .fold(None, |best: Option<f32>, s| Some(best.map_or(s, |b| b.min(s))))
        .map_or(1.0, |s| s.max(0.0))
}
