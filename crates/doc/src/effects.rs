//! Shape effects (DrawingML `a:effectLst`, ECMA-376 Part 1 §20.1.8): an outer shadow, a glow and
//! soft edges. Lengths are points, angles degrees, transparencies percent (0 = opaque).
//!
//! Renderers approximate the blurs with [`Band`]s: copies of the shape's silhouette, grown or
//! shrunk by steps and overlaid with partial opacity, so the screen and PDF output (which has no
//! blur filter) match.

use serde::{Deserialize, Serialize};

use crate::para::ShapeKind;
use crate::props::Rgb;

/// Largest blur radius, points.
pub const MAX_BLUR: f32 = 100.0;
/// Largest shadow distance, points.
pub const MAX_DISTANCE: f32 = 200.0;
/// Largest glow size, points.
pub const MAX_GLOW: f32 = 150.0;
/// Largest soft-edge radius, points.
pub const MAX_SOFT_EDGE: f32 = 100.0;

/// The effects on a shape. Empty (the default) draws the shape plainly.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeEffects {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<Glow>,
    /// Soft-edge radius, points: the shape fades out over this distance inside its outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft_edge: Option<f32>,
}

/// An outer shadow: a blurred copy of the shape's silhouette cast `distance` points away in
/// direction `angle` (degrees clockwise from the positive x axis, y pointing down).
///
/// `rot_with_shape` (DrawingML `rotWithShape`, true when absent) says whether that direction is
/// the shape's own, turning with it when it is rotated or flipped, or the page's. Word's shadow
/// presets write `rotWithShape="0"`: the light stays put as the shape turns.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shadow {
    pub color: Rgb,
    pub transparency: f32,
    pub blur: f32,
    pub distance: f32,
    pub angle: f32,
    pub rot_with_shape: bool,
}

impl Default for Shadow {
    /// "Offset: Bottom Right".
    fn default() -> Self {
        Shadow { color: Rgb::BLACK, transparency: 60.0, blur: 4.0, distance: 3.0, angle: 45.0, rot_with_shape: false }
    }
}

/// A glow: a soft band of colour `size` points wide around the shape's outline.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Glow {
    pub color: Rgb,
    pub size: f32,
    pub transparency: f32,
}

impl Default for Glow {
    fn default() -> Self {
        Glow { color: Rgb(0x15, 0x60, 0x82), size: 5.0, transparency: 60.0 }
    }
}

fn clamp(v: f32, lo: f32, hi: f32, dflt: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { dflt }
}

/// The outer-shadow presets (no perspective shadows): id, label.
pub const SHADOW_PRESETS: [(&str, &str); 9] = [
    ("offsetBottomRight", "Offset: Bottom Right"),
    ("offsetBottom", "Offset: Bottom"),
    ("offsetBottomLeft", "Offset: Bottom Left"),
    ("offsetRight", "Offset: Right"),
    ("offsetCenter", "Offset: Center"),
    ("offsetLeft", "Offset: Left"),
    ("offsetTopRight", "Offset: Top Right"),
    ("offsetTop", "Offset: Top"),
    ("offsetTopLeft", "Offset: Top Left"),
];

impl Shadow {
    /// A preset by id (see [`SHADOW_PRESETS`]).
    pub fn preset(id: &str) -> Option<Shadow> {
        let d = Shadow::default();
        let angle = match id {
            "offsetBottomRight" => 45.0,
            "offsetBottom" => 90.0,
            "offsetBottomLeft" => 135.0,
            "offsetLeft" => 180.0,
            "offsetTopLeft" => 225.0,
            "offsetTop" => 270.0,
            "offsetTopRight" => 315.0,
            "offsetRight" => 0.0,
            "offsetCenter" => return Some(Shadow { distance: 0.0, blur: 5.0, ..d }),
            _ => return None,
        };
        Some(Shadow { angle, ..d })
    }
    /// Finite, in range.
    pub fn sanitized(self) -> Shadow {
        let angle = clamp(self.angle, -1e6, 1e6, 45.0).rem_euclid(360.0);
        Shadow {
            color: self.color,
            transparency: clamp(self.transparency, 0.0, 100.0, 60.0),
            blur: clamp(self.blur, 0.0, MAX_BLUR, 0.0),
            distance: clamp(self.distance, 0.0, MAX_DISTANCE, 0.0),
            angle: if angle.is_finite() && angle < 360.0 { angle } else { 0.0 },
            rot_with_shape: self.rot_with_shape,
        }
    }
    /// The shadow's offset from the shape, points (x right, y down).
    pub fn offset(&self) -> (f32, f32) {
        let s = self.sanitized();
        let a = s.angle.to_radians();
        (s.distance * a.cos(), s.distance * a.sin())
    }
    /// Opacity 0..1.
    pub fn opacity(&self) -> f32 {
        1.0 - self.sanitized().transparency / 100.0
    }
    /// The steps it fades out by. Measured in Word: the silhouette blurred with a third of the
    /// blur radius.
    pub fn bands(&self) -> Vec<Band> {
        Band::blurred(0.0, self.sanitized().blur / 3.0, self.opacity())
    }
}

impl Glow {
    /// Finite, in range.
    pub fn sanitized(self) -> Glow {
        Glow { color: self.color, size: clamp(self.size, 0.0, MAX_GLOW, 0.0), transparency: clamp(self.transparency, 0.0, 100.0, 60.0) }
    }
    /// Opacity 0..1.
    pub fn opacity(&self) -> f32 {
        1.0 - self.sanitized().transparency / 100.0
    }
    /// The steps it fades out by. Measured in Word: half as strong 0.45 of its size out from the
    /// silhouette, and blurred with a sixth of it.
    pub fn bands(&self) -> Vec<Band> {
        let size = self.sanitized().size;
        Band::blurred(size * 0.45, size / 6.0, self.opacity())
    }
}

impl ShapeEffects {
    pub fn is_empty(&self) -> bool {
        self.shadow.is_none() && self.glow.is_none() && self.soft_edge.is_none()
    }
    /// Finite, in range; zero-size glows and soft edges dropped.
    pub fn sanitized(self) -> ShapeEffects {
        ShapeEffects {
            shadow: self.shadow.map(Shadow::sanitized),
            glow: self.glow.map(Glow::sanitized).filter(|g| g.size > 0.0),
            soft_edge: self.soft_edge.map(|r| clamp(r, 0.0, MAX_SOFT_EDGE, 0.0)).filter(|r| *r > 0.0),
        }
    }
    /// How far the effects reach beyond the shape's frame on each side (left, top, right,
    /// bottom), points — what `wp:effectExtent` records.
    pub fn extent(&self) -> [f32; 4] {
        let e = self.sanitized();
        let mut out = [0.0f32; 4];
        if let Some(g) = e.glow {
            out = [g.size; 4];
        }
        if let Some(s) = e.shadow {
            let (dx, dy) = s.offset();
            let r = s.blur / 2.0;
            let reach = [r - dx, r - dy, r + dx, r + dy];
            for (o, v) in out.iter_mut().zip(reach) {
                *o = o.max(v.max(0.0));
            }
        }
        out.map(|v| (v * 100.0).round() / 100.0)
    }
}

/// One step of a silhouette's blurred edge: a copy of the silhouette, filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// How much further out its edges are, points (negative: further in).
    pub grow: f32,
    /// How far the corners of a rectangle are rounded, points: two blurred edges meet in a curve.
    pub corner: f32,
    /// The opacity it is filled with, 0..1.
    pub alpha: f32,
}

impl Band {
    /// The steps of a silhouette whose edges are moved out by `middle` points, round its corners,
    /// and then blurred (a Gaussian blur of standard deviation `sigma`): overlaid in any order, in
    /// one colour, they go from nothing outside to `opacity` inside.
    pub fn blurred(middle: f32, sigma: f32, opacity: f32) -> Vec<Band> {
        let (middle, sigma) = (clamp(middle, -1000.0, 1000.0, 0.0), clamp(sigma, 0.0, 1000.0, 0.0));
        let opacity = clamp(opacity, 0.0, 1.0, 0.0);
        if opacity <= 0.0 {
            return Vec::new();
        }
        if sigma < 0.05 {
            return vec![Band { grow: middle, corner: middle.max(0.0), alpha: opacity }];
        }
        // The fade is about four deviations wide.
        let n = ((sigma * 4.0).ceil() as usize).clamp(4, 24);
        let nf = n as f32;
        (1..=n)
            .map(|m| {
                // The m-th step from the outside stands where the blurred edge is this strong.
                let level = (m as f32 - 0.5) / nf;
                let edge = quantile(level);
                // In a corner two edges fade at once: there the same strength is further in, by
                // what rounding the corner takes off along each of them.
                let corner = (quantile(level.sqrt()) - edge) / (1.0 - std::f32::consts::FRAC_1_SQRT_2);
                Band { grow: middle - sigma * edge, corner: middle.max(0.0) + (sigma * corner).max(0.0), alpha: step_alpha(opacity, m, nf) }
            })
            .collect()
    }

    /// The steps the edges of a shape with soft edges of `radius` fade out by, inside its outline;
    /// `side` is its shorter side. Measured in Word: half as strong 0.92 of the radius in, and
    /// blurred with a third of it. Where the fades of two opposite edges meet, the shape never
    /// gets to be whole.
    pub fn soft(radius: f32, side: f32, opacity: f32) -> Vec<Band> {
        let radius = clamp(radius, 0.0, MAX_SOFT_EDGE, 0.0);
        let (middle, sigma) = (0.92 * radius, radius / 3.0);
        let one = if sigma > 0.0 { reached((clamp(side, 0.0, 1e6, 0.0) / 2.0 - middle) / sigma) } else { 1.0 };
        Band::blurred(-middle, sigma, opacity * ((2.0 * one - 1.0) / one).max(0.0))
    }

    /// The kind and the corner (in 100000ths of the shorter side) that this copy of a `kind` shape
    /// with `corner` has, `w` × `h` points grown: a rectangle's is a rounded rectangle.
    pub fn outline(&self, kind: ShapeKind, corner: Option<u32>, (w, h): (f32, f32)) -> (ShapeKind, Option<u32>) {
        let side = w.min(h);
        if !matches!(kind, ShapeKind::Rectangle | ShapeKind::TextBox) || self.corner <= 0.0 || side.is_nan() || side <= 0.0 {
            return (kind, corner);
        }
        let share = (self.corner / side * 100_000.0).min(crate::connector::MAX_CORNER as f32);
        (ShapeKind::RoundedRectangle, Some(share as u32))
    }
}

/// The factors of the logistic curve 1 / (1 + exp(-(CUBIC z³ + LINEAR z))), which is within 0.0002
/// of what a normal distribution has reached `z` standard deviations from its middle.
const CUBIC: f32 = 0.07056;
const LINEAR: f32 = 1.5976;

/// How much of a normal distribution is reached `z` standard deviations from its middle, 0..1.
fn reached(z: f32) -> f32 {
    let z = clamp(z, -6.0, 6.0, 0.0);
    1.0 / (1.0 + (-(CUBIC * z * z * z + LINEAR * z)).exp())
}

/// Where a normal distribution has reached `level` (0..1), in standard deviations from its middle:
/// [`reached`] the other way round.
fn quantile(level: f32) -> f32 {
    let level = level.clamp(1e-4, 1.0 - 1e-4);
    let (a, b) = (LINEAR / CUBIC, (level / (1.0 - level)).ln() / CUBIC);
    2.0 * (a / 3.0).sqrt() * ((1.5 * b / a * (3.0 / a).sqrt()).asinh() / 3.0).sinh()
}

/// The opacity of the `m`-th of `n` copies laid over one another, so that `m` of them together
/// cover with `opacity`·m/n.
fn step_alpha(opacity: f32, m: usize, n: f32) -> f32 {
    let before = 1.0 - opacity * (m as f32 - 1.0) / n;
    let after = 1.0 - opacity * m as f32 / n;
    let alpha = if before > 0.0 { 1.0 - after / before } else { 1.0 };
    alpha.clamp(0.0, 1.0)
}

/// Bands approximating a blurred edge: `(grow, alpha)` pairs. Each is a copy of the silhouette
/// grown outward by `grow` points (negative shrinks it), filled with opacity `alpha`; overlaid in
/// any order, in one colour, they ramp linearly from `opacity` at `from` to nothing at `to`.
pub fn bands(from: f32, to: f32, opacity: f32) -> Vec<(f32, f32)> {
    let (from, to) = (clamp(from, -1000.0, 1000.0, 0.0), clamp(to, -1000.0, 1000.0, 0.0));
    let opacity = clamp(opacity, 0.0, 1.0, 0.0);
    if opacity <= 0.0 {
        return Vec::new();
    }
    let span = (to - from).max(0.0);
    if span < 0.25 {
        return vec![((from + to) / 2.0, opacity)];
    }
    let n = ((span / 1.5).ceil() as usize).clamp(3, 12);
    let nf = n as f32;
    (1..=n)
        .map(|m| {
            // The m-th band from the outside.
            (to - span * (m as f32 - 0.5) / nf, step_alpha(opacity, m, nf))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_ramp_to_the_requested_opacity() {
        for (from, to, o) in [(-2.0, 2.0, 0.4), (-5.0, 0.0, 1.0), (0.0, 8.0, 0.6)] {
            let b = bands(from, to, o);
            assert!(b.iter().all(|(g, a)| *g > from && *g < to && (0.0..=1.0).contains(a)));
            let covered = 1.0 - b.iter().map(|(_, a)| 1.0 - a).product::<f32>();
            assert!((covered - o).abs() < 1e-4, "{covered} vs {o}");
        }
        assert_eq!(bands(0.0, 0.0, 0.5), vec![(0.0, 0.5)]);
        assert!(bands(f32::NAN, f32::INFINITY, f32::NAN).is_empty());
    }

    #[test]
    fn a_blurred_edge_is_half_as_strong_where_it_was() {
        let (middle, sigma) = (3.0, 5.0);
        let bands = Band::blurred(middle, sigma, 0.8);
        let at = |x: f32| 1.0 - bands.iter().filter(|b| b.grow > x).map(|b| 1.0 - b.alpha).product::<f32>();
        assert!((at(middle) - 0.4).abs() < 0.03, "{}", at(middle));
        assert!((at(middle - 4.0 * sigma) - 0.8).abs() < 1e-4 && at(middle + 4.0 * sigma) == 0.0);
        // One deviation in and out, as a normal distribution has it.
        assert!((at(middle - sigma) - 0.8 * 0.841).abs() < 0.03 && (at(middle + sigma) - 0.8 * 0.159).abs() < 0.03);
        assert!(bands.windows(2).all(|w| w[0].grow > w[1].grow && w[0].corner > w[1].corner), "rounder further out");
        assert_eq!(Band::blurred(1.0, 0.0, 0.5), vec![Band { grow: 1.0, corner: 1.0, alpha: 0.5 }]);
        assert_eq!(Band::blurred(-1.0, 0.0, 0.5), vec![Band { grow: -1.0, corner: 0.0, alpha: 0.5 }]);
        assert!(Band::blurred(f32::NAN, f32::INFINITY, f32::NAN).is_empty());
        assert!(Band::blurred(0.0, 5.0, 1.0).iter().all(|b| b.grow.is_finite() && b.corner.is_finite()));
    }

    #[test]
    fn a_rectangles_copies_have_round_corners() {
        let band = Band { grow: 2.0, corner: 5.0, alpha: 1.0 };
        assert_eq!(band.outline(ShapeKind::Rectangle, None, (50.0, 20.0)), (ShapeKind::RoundedRectangle, Some(25_000)));
        assert_eq!(band.outline(ShapeKind::Rectangle, None, (50.0, 8.0)).1, Some(crate::connector::MAX_CORNER));
        assert_eq!(band.outline(ShapeKind::Ellipse, None, (50.0, 20.0)), (ShapeKind::Ellipse, None));
        let sharp = Band { corner: 0.0, ..band };
        assert_eq!(sharp.outline(ShapeKind::Rectangle, None, (50.0, 20.0)), (ShapeKind::Rectangle, None));
    }

    #[test]
    fn effects_fade_where_word_has_them() {
        let half = |bands: &[Band], opacity: f32| {
            let mut left = 1.0;
            bands
                .iter()
                .find(|b| {
                    left *= 1.0 - b.alpha;
                    1.0 - left >= opacity / 2.0
                })
                .map(|b| b.grow)
        };
        let shadow = Shadow { blur: 12.0, ..Shadow::default() };
        assert!(half(&shadow.bands(), shadow.opacity()).is_some_and(|at| at.abs() < 1.0), "a shadow's edge stays where it is");
        let glow = Glow { size: 20.0, transparency: 0.0, ..Glow::default() };
        assert!(half(&glow.bands(), 1.0).is_some_and(|at| at > 5.0 && at < 15.0), "a glow is half as strong half way out");
        assert!(half(&Band::soft(10.0, 100.0, 1.0), 1.0).is_some_and(|at| at < -5.0 && at > -11.0), "soft edges fade inside the outline");
        let most = |radius: f32, side: f32| {
            let shown = Band::soft(radius, side, 1.0).into_iter().filter(|b| b.grow > -side / 2.0);
            1.0 - shown.map(|b| 1.0 - b.alpha).product::<f32>()
        };
        assert!(most(10.0, 100.0) > 0.99, "whole in the middle");
        assert!((0.1..0.3).contains(&most(25.0, 50.0)), "a fifth of it where the fades meet: {}", most(25.0, 50.0));
        assert!((-20..=20).all(|z| (quantile(reached(z as f32 / 10.0)) - z as f32 / 10.0).abs() < 1e-2));
    }

    #[test]
    fn hostile_numbers_are_clamped() {
        let s = Shadow { color: Rgb::BLACK, transparency: f32::NAN, blur: 1e9, distance: -4.0, angle: -90.0, rot_with_shape: false }.sanitized();
        assert_eq!((s.transparency, s.blur, s.distance, s.angle), (60.0, MAX_BLUR, 0.0, 270.0));
        let e = ShapeEffects { shadow: None, glow: Some(Glow { size: 1e9, ..Glow::default() }), soft_edge: Some(-1.0) }.sanitized();
        assert_eq!(e.glow.map(|g| g.size), Some(MAX_GLOW));
        assert_eq!(e.soft_edge, None);
        let e = ShapeEffects { glow: Some(Glow { size: f32::INFINITY, ..Glow::default() }), ..Default::default() }.sanitized();
        assert!(e.is_empty(), "a non-finite size is no glow");
        let (dx, dy) = Shadow::preset("offsetBottomRight").unwrap().offset();
        assert!(dx > 2.0 && dy > 2.0);
    }
}
