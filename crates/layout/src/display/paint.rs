use super::pathfield::{PathField, Turn};
use super::{Rect, Rgb, Spin};
use wordcraft_doc::effects::Band;
use wordcraft_doc::para::ShapeKind;

/// How an area is painted: one colour or a gradient (page points), opacities 0..1.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Rgb, f32),
    /// A linear gradient from `p0` to `p1`; stops are (offset 0..1, colour, opacity).
    Linear {
        p0: (f32, f32),
        p1: (f32, f32),
        stops: Vec<(f32, Rgb, f32)>,
    },
    /// A circular gradient out from `c` to radius `r`; stops as [`Paint::Linear`]'s.
    Radial {
        c: (f32, f32),
        r: f32,
        stops: Vec<(f32, Rgb, f32)>,
    },
    /// A path gradient that isn't one of these (Word's `circle` off its centre, `rect` and `shape`
    /// paths): the place of a point on the stops is its position in `field`.
    Field {
        field: PathField,
        stops: Vec<(f32, Rgb, f32)>,
    },
}

impl Paint {
    /// Opaque `c`.
    pub fn solid(c: Rgb) -> Paint {
        Paint::Solid(c, 1.0)
    }
    /// This paint with every opacity times `a` (soft edges' bands).
    pub fn faded(&self, a: f32) -> Paint {
        let fade = |s: &Vec<(f32, Rgb, f32)>| s.iter().map(|(o, c, x)| (*o, *c, x * a)).collect();
        match self {
            Paint::Solid(c, x) => Paint::Solid(*c, x * a),
            Paint::Linear { p0, p1, stops } => Paint::Linear { p0: *p0, p1: *p1, stops: fade(stops) },
            Paint::Radial { c, r, stops } => Paint::Radial { c: *c, r: *r, stops: fade(stops) },
            Paint::Field { field, stops } => Paint::Field { field: *field, stops: fade(stops) },
        }
    }
    /// This paint with `share` of white mixed into every colour, or of black when negative: the
    /// lighter and darker faces of a solid.
    pub fn shaded(&self, share: f32) -> Paint {
        let share = if share.is_finite() { share.clamp(-1.0, 1.0) } else { 0.0 };
        let to = if share > 0.0 { 255.0 } else { 0.0 };
        let mix = |v: u8| (f32::from(v) + (to - f32::from(v)) * share.abs()).round() as u8;
        let shade = |c: &Rgb| Rgb(mix(c.0), mix(c.1), mix(c.2));
        let stops = |s: &Vec<(f32, Rgb, f32)>| s.iter().map(|(o, c, x)| (*o, shade(c), *x)).collect();
        match self {
            Paint::Solid(c, x) => Paint::Solid(shade(c), *x),
            Paint::Linear { p0, p1, stops: s } => Paint::Linear { p0: *p0, p1: *p1, stops: stops(s) },
            Paint::Radial { c, r, stops: s } => Paint::Radial { c: *c, r: *r, stops: stops(s) },
            Paint::Field { field, stops: s } => Paint::Field { field: *field, stops: stops(s) },
        }
    }
    /// Inset soft-edge paints of a shape whose shorter side is `side`. Solid bands composite to the
    /// fill's target opacity.
    pub fn soft_bands(&self, radius: f32, side: f32) -> Vec<(Band, Paint)> {
        let radius = radius.min(side / 2.0).max(0.0);
        match self {
            Paint::Solid(color, alpha) => {
                let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
                Band::soft(radius, side, alpha).into_iter().map(|band| (band, Paint::Solid(*color, band.alpha))).collect()
            }
            _ => Band::soft(radius, side, 1.0).into_iter().map(|band| (band, self.faded(band.alpha))).collect(),
        }
    }
    /// The colour and opacity this paint gives the point (`x`, `y`): stops blended, padded past
    /// the ends.
    pub fn at(&self, x: f32, y: f32) -> (Rgb, f32) {
        let (stops, t) = match self {
            Paint::Solid(c, a) => return (*c, *a),
            Paint::Linear { p0, p1, stops } => {
                let d = (p1.0 - p0.0, p1.1 - p0.1);
                (stops, ((x - p0.0) * d.0 + (y - p0.1) * d.1) / (d.0 * d.0 + d.1 * d.1).max(1e-6))
            }
            Paint::Radial { c, r, stops } => (stops, (x - c.0).hypot(y - c.1) / r.max(1e-6)),
            Paint::Field { field, stops } => (stops, field.position(x, y)),
        };
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return (Rgb::BLACK, 0.0) };
        let t = if t.is_finite() { t } else { 0.0 };
        let Some(i) = stops.iter().position(|s| s.0 >= t) else { return (last.1, last.2) };
        let Some(a) = i.checked_sub(1).and_then(|j| stops.get(j)) else { return (first.1, first.2) };
        let b = &stops[i];
        let f = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
        let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round().clamp(0.0, 255.0) as u8;
        (Rgb(mix(a.1.0, b.1.0), mix(a.1.1, b.1.1), mix(a.1.2, b.1.2)), a.2 + (b.2 - a.2) * f)
    }
}

impl Paint {
    /// The pixel size a [`Paint::Field`] is sampled at (for a picture of it): 2 pixels to the point
    /// for a small frame, at most 256 pixels on its longest side. `None` for the other paints.
    pub fn field_size(&self) -> Option<(usize, usize)> {
        let Paint::Field { field, .. } = self else { return None };
        let frame = field.frame()?;
        let long = frame.w.max(frame.h);
        if !(long.is_finite() && long > 0.0) {
            return Some((1, 1));
        }
        let scale = (256.0 / long).min(2.0);
        let side = |v: f32| ((v * scale).ceil().clamp(1.0, 256.0)) as usize;
        Some((side(frame.w), side(frame.h)))
    }

    /// The colours of a [`Paint::Field`] sampled at `w` x `h` pixel centres of its frame, row by row
    /// from the top left, as non-premultiplied RGBA bytes with each colour passed through `ink`.
    /// `None` for the other paints, and when the samples would not fit a picture.
    pub fn field_rgba(&self, w: usize, h: usize, ink: impl Fn(Rgb) -> Rgb) -> Option<Vec<u8>> {
        let Paint::Field { field, .. } = self else { return None };
        let frame = field.frame()?;
        if w == 0 || h == 0 || w > 256 || h > 256 {
            return None;
        }
        let mut out = Vec::with_capacity(w * h * 4);
        for j in 0..h {
            let y = frame.y + frame.h * (j as f32 + 0.5) / h as f32;
            for i in 0..w {
                let x = frame.x + frame.w * (i as f32 + 0.5) / w as f32;
                let (c, a) = self.at(x, y);
                let c = ink(c);
                let a = if a.is_finite() { a.clamp(0.0, 1.0) } else { 1.0 };
                out.extend([c.0, c.1, c.2, (a * 255.0).round() as u8]);
            }
        }
        Some(out)
    }
}

/// [`paint_for_shape`] for a picture, a picture's outline or a canvas, which are rectangles.
pub fn paint_for(fill: &wordcraft_doc::fill::Fill, frame: Rect) -> Option<Paint> {
    paint_for_shape(fill, frame, ShapeKind::Rectangle)
}

/// How fill `fill` paints a shape of `kind` in its frame `frame` (#1500). A linear gradient runs
/// across the frame at its angle (`scaled`: the angle of the frame squashed to a square). A path
/// gradient runs out from its focus rectangle: to the circle around the frame (`circle`), to the
/// sides of the frame (`rect`), or to the outline of an ellipse or a rectangle (`shape`; for another
/// outline it is circles about the focus). `tileRect` and `flip` are kept but not drawn. `None` for no
/// fill.
pub fn paint_for_shape(fill: &wordcraft_doc::fill::Fill, frame: Rect, kind: ShapeKind) -> Option<Paint> {
    use wordcraft_doc::fill::{Fill, GradientKind, PathShape};
    let g = match fill.sanitized()? {
        Fill::Solid { color, transparency } => return Some(Paint::Solid(color, 1.0 - transparency / 100.0)),
        Fill::Gradient(g) => g,
    };
    let stops = blended(g.stops.iter().map(|s| (s.pos / 100.0, s.color, 1.0 - s.transparency / 100.0)).collect());
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    Some(match g.kind {
        GradientKind::Linear { angle, scaled } => {
            let (s, c) = angle.to_radians().sin_cos();
            // Scaled: the isolines of the square's gradient stretched with the frame.
            let (dx, dy) = if scaled && frame.w > 0.0 && frame.h > 0.0 { (c / frame.w, s / frame.h) } else { (c, s) };
            let len = dx.hypot(dy);
            let (dx, dy) = if len > 0.0 && len.is_finite() { (dx / len, dy / len) } else { (1.0, 0.0) };
            let half = (frame.w * dx.abs() + frame.h * dy.abs()) / 2.0;
            Paint::Linear { p0: (cx - dx * half, cy - dy * half), p1: (cx + dx * half, cy + dy * half), stops }
        }
        GradientKind::Path { shape, focus: [l, t, r, b] } => {
            let (mut x0, mut y0) = (frame.x + frame.w * l / 100.0, frame.y + frame.h * t / 100.0);
            let (mut x1, mut y1) = (frame.right() - frame.w * r / 100.0, frame.bottom() - frame.h * b / 100.0);
            // An inverted focus (the insets overlap) is the point between them.
            if x1 < x0 {
                (x0, x1) = ((x0 + x1) / 2.0, (x0 + x1) / 2.0);
            }
            if y1 < y0 {
                (y0, y1) = ((y0 + y1) / 2.0, (y0 + y1) / 2.0);
            }
            let focus = Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0));
            let frame = Rect::new(frame.x, frame.y, frame.w.max(0.0), frame.h.max(0.0));
            let field = |field| Paint::Field { field, stops: stops.clone() };
            match (shape, kind) {
                (PathShape::Rect, _) => field(PathField::Rect { focus, frame, turn: None }),
                (PathShape::Shape, ShapeKind::Ellipse) => field(PathField::Ellipse { focus, frame, turn: None }),
                (PathShape::Shape, ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::TextBox) => {
                    field(PathField::Rect { focus, frame, turn: None })
                }
                (PathShape::Circle, _) => circle_paint(focus, frame, stops),
                // An outline we don't know: circular from the centre of the focus, as before.
                (PathShape::Shape, _) => {
                    let c = (focus.x + focus.w / 2.0, focus.y + focus.h / 2.0);
                    let corners = [(frame.x, frame.y), (frame.right(), frame.y), (frame.x, frame.bottom()), (frame.right(), frame.bottom())];
                    let r = corners.iter().map(|(x, y)| (x - c.0).hypot(y - c.1)).fold(0.0f32, f32::max);
                    Paint::Radial { c, r: r.max(0.01), stops }
                }
            }
        }
    })
}

/// A `circle` path: radial from the centre of the frame to its corners when the focus is the point
/// there, else two circles (see [`PathField::Circles`]).
fn circle_paint(focus: Rect, frame: Rect, stops: Vec<(f32, Rgb, f32)>) -> Paint {
    let centre = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let big = frame.w.hypot(frame.h) / 2.0;
    let fc = (focus.x + focus.w / 2.0, focus.y + focus.h / 2.0);
    let at_centre = (fc.0 - centre.0).abs() <= 1e-4 * (1.0 + frame.w.abs()) && (fc.1 - centre.1).abs() <= 1e-4 * (1.0 + frame.h.abs());
    if focus.w == 0.0 && focus.h == 0.0 && at_centre {
        return Paint::Radial { c: centre, r: big.max(0.01), stops };
    }
    // The focus is at most on the circle around the frame, where Word has one in a corner.
    let (dx, dy) = (fc.0 - centre.0, fc.1 - centre.1);
    let dist = dx.hypot(dy);
    let k = if dist > big { big / dist } else { 1.0 };
    let from = (centre.0 + dx * k, centre.1 + dy * k);
    let r0 = focus.w.hypot(focus.h) / 2.0;
    // A focus with all of the frame in it is the first colour, and leaves no room for the others.
    if let Some((_, color, alpha)) = stops.first().filter(|_| r0 >= (big + dist * k) * 0.9999) {
        return Paint::Solid(*color, *alpha);
    }
    Paint::Field { field: PathField::Circles { from, r0, to: centre, r1: big }, stops }
}

/// [`paint_for_shape`] for a shape that is drawn turned by `spin` (all the turns it is drawn inside):
/// a gradient that doesn't turn with its shape (`rotWithShape`) runs in its direction on the page,
/// across the box that the turned frame covers there.
pub(super) fn paint_in(fill: &wordcraft_doc::fill::Fill, frame: Rect, spin: Spin, kind: ShapeKind) -> Option<Paint> {
    let stays = matches!(fill, wordcraft_doc::fill::Fill::Gradient(g) if !g.rot_with_shape) && !spin.is_identity();
    if !stays {
        return paint_for_shape(fill, frame, kind);
    }
    let back = |(x, y): (f32, f32)| spin.unapply(frame.x + frame.w / 2.0, frame.y + frame.h / 2.0, x, y);
    Some(match paint_for_shape(fill, spin.bounds(frame), kind)? {
        Paint::Linear { p0, p1, stops } => Paint::Linear { p0: back(p0), p1: back(p1), stops },
        Paint::Radial { c, r, stops } => Paint::Radial { c: back(c), r, stops },
        Paint::Field { field, stops } => {
            let turn = Some(Turn { spin, frame });
            let field = match field {
                PathField::Circles { from, r0, to, r1 } => PathField::Circles { from: back(from), r0, to: back(to), r1 },
                PathField::Rect { focus, frame, .. } => PathField::Rect { focus, frame, turn },
                PathField::Ellipse { focus, frame, .. } => PathField::Ellipse { focus, frame, turn },
            };
            Paint::Field { field, stops }
        }
        solid => solid,
    })
}

/// How far a gradient of two colours has come from the first to the second at each sixteenth of
/// its way, the colours mixed as light. Measured in Word and in PowerPoint: black to white is 105,
/// 186 and 238 at its quarters.
const RAMP: [f32; 17] =
    [0.0, 0.0205, 0.0469, 0.0878, 0.1431, 0.2143, 0.2989, 0.3972, 0.5, 0.6028, 0.7011, 0.7857, 0.8569, 0.9122, 0.9531, 0.9795, 1.0];

/// The stops of a gradient so that mixing each two evenly, as the painters do, gives the colours
/// Word draws. It mixes evenly itself when there are more than two, when one isn't at its end, and
/// when they aren't equally opaque; two colours that share all of the way follow [`RAMP`].
fn blended(stops: Vec<(f32, Rgb, f32)>) -> Vec<(f32, Rgb, f32)> {
    let [(from, a, opacity), (to, b, other)] = *stops.as_slice() else { return stops };
    if from > 0.0 || to < 1.0 || opacity != other || a == b {
        return stops;
    }
    let light = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let mix = |a: u8, b: u8, share: f32| {
        let v = light(a) + (light(b) - light(a)) * share;
        let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    let steps = (RAMP.len() - 1) as f32;
    let stop = |(i, &share): (usize, &f32)| (i as f32 / steps, Rgb(mix(a.0, b.0, share), mix(a.1, b.1, share), mix(a.2, b.2, share)), opacity);
    RAMP.iter().enumerate().map(stop).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Solid,
    Dotted,
    Dashed,
    Double,
    /// Three thin lines side by side (a `triple` border).
    Triple,
    Wave,
    /// Word's border patterns (paragraph, cell and table borders): dots one width on, one off;
    /// dashes three on, one off; dash and dot.
    BorderDotted,
    BorderDashed,
    BorderDotDash,
}

impl Stroke {
    /// Dash and gap lengths, alternately, in line widths; `None` for the strokes that aren't
    /// dashed.
    pub fn dashes(self) -> Option<&'static [f32]> {
        match self {
            Stroke::Dotted => Some(&[1.0, 2.0]),
            Stroke::Dashed => Some(&[4.0, 2.0]),
            Stroke::BorderDotted => Some(&[1.0, 1.0]),
            Stroke::BorderDashed => Some(&[3.0, 1.0]),
            Stroke::BorderDotDash => Some(&[3.0, 1.0, 1.0, 1.0]),
            Stroke::Solid | Stroke::Double | Stroke::Triple | Stroke::Wave => None,
        }
    }
}
