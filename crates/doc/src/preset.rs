//! Preset shapes: the shapes of Word's gallery (callouts, block arrows, flowchart symbols, stars,
//! banners, equation shapes, action buttons…), named as DrawingML names them (ECMA-376
//! §20.1.10.56).
//!
//! [`ShapeKind`] has the few shapes WordCraft draws itself. Any other preset of the catalogue is a
//! [`ShapeKind::Freeform`] with its [`Preset`] beside it
//! ([`crate::connector::ShapeExtra::preset`]): the name and adjust values it is saved with, and
//! drawn from at whatever size it has. The same geometry is kept as the shape's
//! [`Freeform`], for the file formats that know no presets.

use std::sync::Arc;

use craft_drawingml::preset::{self as catalogue, FillMode, Geometry, Handle, SubPath};
use kurbo::{BezPath, PathEl, Point, Shape as _, Vec2};
use serde::{Deserialize, Serialize};

use crate::freeform::{FreePath, Freeform, MAX_PATHS, MAX_POINTS};
use crate::graphic::PathSeg;
use crate::para::{InlineObject, ShapeKind};

/// Most adjust values a preset keeps: none has more than eight.
pub const MAX_ADJUST: usize = 16;
/// Largest adjust value kept (hostile files): PowerPoint and Word write 32-bit numbers.
const MAX_VALUE: f64 = 2.0e9;
/// How far a flattened curve may be from the true one, points.
const FLAT: f64 = 0.1;
/// The one shape of the gallery that is no preset of DrawingML's.
const TEXT_BOX: &str = "textBox";
/// The largest side a preset is worked out at, points.
const MAX_SIDE: f32 = 1.0e5;

/// A preset shape: its DrawingML name (`wedgeRectCallout`) and its adjust values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    /// In the order of its `adj1`, `adj2`…, in the file's units (100000ths of a side, 60000ths of
    /// a degree). The preset's own values stand for the ones left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adjust: Vec<f64>,
}

/// One piece of a preset as it is drawn: an outline, whether it is filled (with the shape's fill
/// made lighter or darker, as the lid of a can is) and whether the shape's line runs along it.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub segs: Vec<PathSeg>,
    /// The share of white (positive) or of black (negative) mixed into the fill; `None` for a
    /// piece that isn't filled.
    pub fill: Option<f32>,
    pub stroke: bool,
    /// Its line has two ends (where a line's arrowheads go).
    pub open: bool,
}

/// The names of the presets a shape may take, each with its label and the group of the gallery it
/// is in, in the gallery's order.
pub fn names() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    catalogue::CATALOG.iter().filter(|p| p.name != TEXT_BOX).map(|p| (p.name, p.label, p.category.label()))
}

/// The place of preset `name` in the catalogue, and back: a number that stands for it.
pub fn index_of(name: &str) -> Option<usize> {
    catalogue::CATALOG.iter().position(|p| p.name == name)
}

/// The preset at place `index` of the catalogue.
pub fn at_index(index: usize) -> Option<&'static str> {
    catalogue::CATALOG.get(index).map(|p| p.name)
}

/// The kind of shape WordCraft draws itself that is preset `name` with these `adjust` values, and
/// its corner ([`crate::connector::ShapeExtra::corner`]). `None` for the presets only the
/// catalogue has, and for a kind whose own values WordCraft doesn't keep.
pub fn own_kind(name: &str, adjust: &[f64]) -> Option<(ShapeKind, Option<u32>)> {
    let defaults = catalogue::adjust_defaults(name);
    let plain = adjust.iter().enumerate().all(|(i, v)| defaults.get(i).is_none_or(|d| (v - d).abs() < 0.5));
    let corner = || adjust.first().filter(|v| v.is_finite()).map(|v| v.round().clamp(0.0, f64::from(crate::connector::MAX_CORNER)) as u32);
    let kind = match name {
        "roundRect" => return Some((ShapeKind::RoundedRectangle, corner())),
        "frame" => return Some((ShapeKind::Frame, corner())),
        "rect" => ShapeKind::Rectangle,
        "ellipse" => ShapeKind::Ellipse,
        "rtTriangle" => ShapeKind::RightTriangle,
        "diamond" => ShapeKind::Diamond,
        "heart" => ShapeKind::Heart,
        "flowChartOr" => ShapeKind::FlowchartOr,
        "line" => ShapeKind::Line,
        "straightConnector1" => ShapeKind::StraightConnector,
        "bentConnector3" => ShapeKind::ElbowConnector,
        "curvedConnector3" => ShapeKind::CurvedConnector,
        "triangle" if plain => ShapeKind::Triangle,
        "rightArrow" if plain => ShapeKind::Arrow,
        "leftArrow" if plain => ShapeKind::ArrowLeft,
        "upArrow" if plain => ShapeKind::ArrowUp,
        "downArrow" if plain => ShapeKind::ArrowDown,
        "star5" if plain => ShapeKind::Star,
        _ => return None,
    };
    Some((kind, None))
}

/// The preset a shape of `kind` is, with its `corner`; `None` for a freeform.
pub fn of_kind(kind: ShapeKind, corner: Option<u32>) -> Option<Preset> {
    let corner = || corner.map(f64::from).into_iter().collect();
    let (name, adjust) = match kind {
        ShapeKind::Freeform => return None,
        ShapeKind::Rectangle | ShapeKind::TextBox => ("rect", Vec::new()),
        ShapeKind::RoundedRectangle => ("roundRect", corner()),
        ShapeKind::Frame => ("frame", corner()),
        ShapeKind::Ellipse => ("ellipse", Vec::new()),
        ShapeKind::FlowchartOr => ("flowChartOr", Vec::new()),
        ShapeKind::Triangle => ("triangle", Vec::new()),
        ShapeKind::RightTriangle => ("rtTriangle", Vec::new()),
        ShapeKind::Diamond => ("diamond", Vec::new()),
        ShapeKind::Line => ("line", Vec::new()),
        ShapeKind::Arrow => ("rightArrow", Vec::new()),
        ShapeKind::ArrowLeft => ("leftArrow", Vec::new()),
        ShapeKind::ArrowUp => ("upArrow", Vec::new()),
        ShapeKind::ArrowDown => ("downArrow", Vec::new()),
        ShapeKind::Star => ("star5", Vec::new()),
        ShapeKind::Heart => ("heart", Vec::new()),
        ShapeKind::StraightConnector => ("straightConnector1", Vec::new()),
        ShapeKind::ElbowConnector => ("bentConnector3", Vec::new()),
        ShapeKind::CurvedConnector => ("curvedConnector3", Vec::new()),
    };
    Some(Preset { name: name.into(), adjust })
}

/// The preset shape `object` is drawn as: the one it keeps, or the one its kind is. `None` for a
/// freeform drawn by hand, and for what isn't a shape.
pub fn of_shape(object: &InlineObject) -> Option<Preset> {
    let InlineObject::Shape { kind, extra, .. } = object else { return None };
    match &extra.preset {
        Some(p) if *kind == ShapeKind::Freeform => Some(Preset::clone(p)),
        _ => of_kind(*kind, extra.corner),
    }
}

/// Make shape `object` this preset at the size it has: of the kind WordCraft has for it, or a
/// freeform that keeps the preset. Nothing else of the shape changes.
pub fn give(object: &mut InlineObject, preset: Preset) {
    let InlineObject::Shape { kind, w, h, freeform, extra, .. } = object else { return };
    if let Some((own, corner)) = own_kind(&preset.name, &preset.adjust) {
        (*kind, *freeform) = (own, None);
        (extra.corner, extra.preset) = (corner, None);
    } else {
        // What a file says of its line's opacity stays.
        let alpha = freeform.as_ref().filter(|f| !f.is_ink()).map_or(1.0, |f| f.alpha);
        (*kind, *freeform) = (ShapeKind::Freeform, Some(Arc::new(preset.freeform(*w, *h, alpha))));
        (extra.corner, extra.preset) = (None, Some(Arc::new(preset)));
    }
}

/// Where the text of shape `object` goes when it is drawn `w` × `h`: x, y, width and height from
/// the frame's corner, inside its outline (an ellipse's in the rectangle it holds) and mirrored
/// as the shape is. `None` when the text has the whole frame.
pub fn text_area(object: &InlineObject, w: f32, h: f32) -> Option<[f32; 4]> {
    let InlineObject::Shape { kind, float, .. } = object else { return None };
    if matches!(kind, ShapeKind::Rectangle | ShapeKind::TextBox) || kind.is_open() {
        return None;
    }
    let [x, y, wide, tall] = of_shape(object)?.text_box(w, h);
    // Half a turn is both mirrors.
    let half = (float.rot.rem_euclid(360.0) - 180.0).abs() < 0.5;
    let x = if float.flip_h != half { w - x - wide } else { x };
    let y = if float.flip_v != half { h - y - tall } else { y };
    Some([x, y, wide, tall])
}

/// The callouts whose tip may be dragged anywhere: `adj1` and `adj2` are its place from the
/// middle of the shape.
fn has_tip(name: &str) -> bool {
    matches!(name, "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" | "cloudCallout")
}

/// The callouts with a line to what they talk about: their values are the points of the line, two
/// by two, down and across.
fn has_leader(name: &str) -> bool {
    let rest = ["accentBorderCallout", "borderCallout", "accentCallout", "callout"].iter().find_map(|p| name.strip_prefix(p));
    rest.is_some_and(|n| matches!(n, "1" | "2" | "3"))
}

impl Preset {
    /// Preset `name` with these adjust values, made safe whatever file or command they came from.
    /// `None` for a name the catalogue doesn't have.
    pub fn new(name: &str, adjust: &[f64]) -> Option<Preset> {
        let info = catalogue::info(name).filter(|i| i.name != TEXT_BOX)?;
        let value = |v: &f64| if v.is_finite() { v.round().clamp(-MAX_VALUE, MAX_VALUE) } else { 0.0 };
        Some(Preset { name: info.name.into(), adjust: adjust.iter().take(MAX_ADJUST).map(value).collect() })
    }

    /// Its name in the gallery (English).
    pub fn label(&self) -> &'static str {
        catalogue::info(&self.name).map_or("Shape", |i| i.label)
    }

    /// Its adjust values with the preset's own in the place of those left out, as many as the
    /// preset has.
    pub fn values(&self) -> Vec<f64> {
        let defaults = catalogue::adjust_defaults(&self.name);
        let n = self.adjust.len().max(defaults.len()).min(MAX_ADJUST);
        (0..n).map(|i| self.adjust.get(i).or_else(|| defaults.get(i)).copied().unwrap_or(0.0)).collect()
    }

    /// Whether the preset is a line without an inside: an arc, a bracket, a brace.
    pub fn is_open(&self) -> bool {
        self.geometry(100.0, 100.0).is_some_and(|g| g.is_open())
    }

    fn geometry(&self, w: f32, h: f32) -> Option<Geometry> {
        catalogue::build(&self.name, side(w), side(h), &self.adjust)
    }

    /// The preset in the frame `rect` (x, y, width, height), in the order its pieces are drawn.
    pub fn pieces(&self, [x, y, w, h]: [f32; 4]) -> Vec<Piece> {
        let Some(g) = self.geometry(w, h) else { return Vec::new() };
        let shade = |m: FillMode| match m {
            FillMode::None => None,
            FillMode::Norm => Some(0.0),
            FillMode::Lighten => Some(0.4),
            FillMode::LightenLess => Some(0.2),
            FillMode::Darken => Some(-0.4),
            FillMode::DarkenLess => Some(-0.2),
        };
        g.paths
            .iter()
            .filter(|p| p.stroke || p.fill != FillMode::None)
            .map(|p| Piece { segs: segments(&wound(p), x, y), fill: shade(p.fill), stroke: p.stroke, open: is_open(&p.path) })
            .filter(|p| !p.segs.is_empty())
            .collect()
    }

    /// Everything the shape's fill covers in the frame `rect`, as one path: what casts its shadow.
    pub fn silhouette(&self, [x, y, w, h]: [f32; 4]) -> Vec<PathSeg> {
        let Some(g) = self.geometry(w, h) else { return Vec::new() };
        let faces = g.paths.iter().filter(|p| p.fill != FillMode::None).map(wound);
        // All the same way around, so that two faces one over the other don't cancel out.
        faces.flat_map(|p| segments(&if p.area() < 0.0 { p.reverse_subpaths() } else { p }, x, y)).collect()
    }

    /// Where its text goes in a `w` × `h` frame: x, y, width, height from the frame's corner.
    pub fn text_box(&self, w: f32, h: f32) -> [f32; 4] {
        let whole = [0.0, 0.0, w, h];
        let Some(r) = self.geometry(w, h).map(|g| g.text_rect) else { return whole };
        let r = [r.x0, r.y0, r.width(), r.height()].map(|v| v as f32);
        if r.iter().all(|v| v.is_finite()) && r[2] >= 0.0 && r[3] >= 0.0 { r } else { whole }
    }

    /// The outline text is wrapped around, in unit coordinates (0..1 across a `w` × `h` frame):
    /// the shape's own when it is drawn in one piece, else what encloses all its pieces. `None`
    /// when that is the frame.
    pub fn outline(&self, w: f32, h: f32) -> Option<Vec<(f32, f32)>> {
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
            return None;
        }
        // Text doesn't follow a curve more closely than this.
        let paths = self.flattened(w, h, f64::from(w.max(h)) / 200.0);
        let unit = |p: &[f32; 2]| (p[0] / w, p[1] / h);
        match paths.as_slice() {
            [] => None,
            [one] if one.closed && one.pts.len() >= 3 && one.pts.len() <= crate::wrap::MAX_WRAP_POINTS => Some(one.pts.iter().map(unit).collect()),
            all => crate::wrap::hull(all.iter().flat_map(|p| p.pts.iter().map(unit))),
        }
    }

    /// The preset at `w` × `h` as paths of straight pieces, for what knows no presets.
    pub fn freeform(&self, w: f32, h: f32, alpha: f32) -> Freeform {
        Freeform { w, h, paths: self.flattened(w, h, FLAT), alpha, ink: None, order: None }.sanitized()
    }

    /// Its contours in straight pieces no further than `tolerance` from the curves; those that
    /// aren't filled are left open.
    fn flattened(&self, w: f32, h: f32, tolerance: f64) -> Vec<FreePath> {
        let mut paths: Vec<FreePath> = Vec::new();
        for sub in self.geometry(w, h).iter().flat_map(|g| &g.paths).filter(|p| p.stroke || p.fill != FillMode::None) {
            for part in contours(&wound(sub)).into_iter().take(MAX_PATHS.saturating_sub(paths.len())) {
                let mut pts: Vec<[f32; 2]> = Vec::new();
                let mut closed = false;
                kurbo::flatten(part, tolerance, |el| match el {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => pts.push([p.x as f32, p.y as f32]),
                    PathEl::ClosePath => closed = true,
                    PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
                });
                pts.dedup();
                if closed && pts.len() > 2 && pts.first() == pts.last() {
                    pts.pop();
                }
                pts.truncate(MAX_POINTS);
                if !pts.is_empty() {
                    paths.push(FreePath { pts, closed: closed && sub.fill != FillMode::None });
                }
            }
        }
        paths
    }

    /// The yellow points that change the preset's values, in a `w` × `h` frame at the origin.
    pub fn grips(&self, w: f32, h: f32) -> Vec<(f32, f32)> {
        self.pulls(w, h).iter().map(|(at, _)| (at.x as f32, at.y as f32)).collect()
    }

    /// The preset once its yellow point `grip` (as [`Preset::grips`] numbers them) is dragged to
    /// `to`, in the frame's own points. `None` when it has no such point.
    pub fn with_grip(&self, w: f32, h: f32, grip: usize, to: (f32, f32)) -> Option<Preset> {
        if !(to.0.is_finite() && to.1.is_finite()) {
            return None;
        }
        let (width, height) = (side(w), side(h));
        let (_, pull) = self.pulls(w, h).into_iter().nth(grip)?;
        let to = Point::new(f64::from(to.0), f64::from(to.1));
        let share = |v: f64, of: f64| v / of.max(1e-6) * 100_000.0;
        let mut values = self.values();
        let mut set = |i: usize, v: f64| {
            if let Some(slot) = values.get_mut(i) {
                *slot = v;
            }
        };
        match pull {
            Pull::Tip => {
                set(0, share(to.x - width / 2.0, width));
                set(1, share(to.y - height / 2.0, height));
            }
            Pull::Leader(i) => {
                set(i, share(to.y, height));
                set(i + 1, share(to.x, width));
            }
            Pull::Handle(handle) => set(handle.index, handle.value_at(to)),
            Pull::Corner { value, corner } => set(value, self.value_near(w, h, (value, corner), to)?),
        }
        Preset::new(&self.name, &values)
    }

    /// Each yellow point with what dragging it does: the catalogue's, and for the values it has
    /// none for, the corner of the shape they move most.
    fn pulls(&self, w: f32, h: f32) -> Vec<(Point, Pull)> {
        let values = self.values();
        let (width, height) = (side(w), side(h));
        if has_leader(&self.name) {
            let share = |v: f64, of: f64| v / 100_000.0 * of;
            let ends = values.as_chunks::<2>().0.iter().enumerate();
            return ends.map(|(i, [y, x])| (Point::new(share(*x, width), share(*y, height)), Pull::Leader(i * 2))).collect();
        }
        let handles = self.geometry(w, h).map(|g| g.handles).unwrap_or_default();
        let mut free = vec![true; values.len()];
        let mut out: Vec<(Point, Pull)> = Vec::new();
        for handle in handles {
            let tip = handle.index == 0 && has_tip(&self.name);
            for slot in free.iter_mut().skip(handle.index).take(if tip { 2 } else { 1 }) {
                *slot = false;
            }
            if handle.pos.is_finite() {
                out.push((handle.pos, if tip { Pull::Tip } else { Pull::Handle(handle) }));
            }
        }
        if free.contains(&true) {
            let near = |p: &Point| out.iter().any(|(q, _): &(Point, Pull)| p.distance(*q) < 1.0);
            // Chosen as the preset comes, so that a point stays on its corner while the shape
            // changes, unless the shape is then drawn with other corners.
            let own = Preset { name: self.name.clone(), adjust: Vec::new() };
            let same = |p: &Preset| p.corners(w, h, None).map(|c| c.len());
            let chosen = if same(&own) == same(self) { own.chosen_corners(w, h, &free, near) } else { self.chosen_corners(w, h, &free, near) };
            let at = self.corners(w, h, None).unwrap_or_default();
            out.extend(chosen.into_iter().filter_map(|(value, corner)| Some((*at.get(corner)?, Pull::Corner { value, corner }))));
        }
        out
    }

    /// For each value that is `free`, the corner of the shape that shows it best: one that follows
    /// it and no other value, away from the points `taken` already.
    fn chosen_corners(&self, w: f32, h: f32, free: &[bool], taken: impl Fn(&Point) -> bool) -> Vec<(usize, usize)> {
        let at = self.corners(w, h, None).unwrap_or_default();
        // How far each value moves each corner, as a share of the most it moves one.
        let reach = |i: usize| {
            let slopes = self.hold(w, h, i).and_then(|v| self.slopes(w, h, i, v));
            let moved: Vec<f64> = slopes.map(|s| s.iter().map(|d| d.hypot()).collect()).unwrap_or_default();
            let most = moved.iter().copied().fold(0.0, f64::max);
            if most > 0.0 { moved.iter().map(|m| m / most).collect() } else { Vec::new() }
        };
        let reach: Vec<Vec<f64>> = (0..free.len()).map(reach).collect();
        let of = |i: usize, corner: usize| reach.get(i).and_then(|r| r.get(corner)).copied().unwrap_or(0.0);
        let mut out: Vec<(usize, usize)> = Vec::new();
        for value in (0..free.len()).filter(|i| free.get(*i) == Some(&true)) {
            let score = |(corner, p): (usize, &Point)| {
                let others: f64 = (0..free.len()).filter(|i| *i != value).map(|i| of(i, corner)).sum();
                let beside = out.iter().filter_map(|(_, c)| at.get(*c)).any(|q| p.distance(*q) < 1.0);
                (of(value, corner) >= 0.05 && !beside && !taken(p)).then(|| (of(value, corner) - others / 2.0, corner))
            };
            let best = at.iter().enumerate().filter_map(score).reduce(|a, b| if b.0 > a.0 + 1e-6 { b } else { a });
            out.extend(best.map(|(_, corner)| (value, corner)));
        }
        out
    }

    /// Every corner of the shape, in the order it is drawn; with value `with.0` changed to `with.1`.
    fn corners(&self, w: f32, h: f32, with: Option<(usize, f64)>) -> Option<Vec<Point>> {
        let mut values = self.values();
        if let Some((i, v)) = with {
            *values.get_mut(i)? = v;
        }
        values.iter_mut().for_each(|v| *v = near_zero(*v));
        let g = catalogue::build(&self.name, side(w), side(h), &values)?;
        let points: Vec<Point> = g.paths.iter().flat_map(|p| p.path.elements()).filter_map(PathEl::end_point).collect();
        points.iter().all(|p| p.is_finite()).then_some(points)
    }

    /// How each corner moves when value `i`, at `v`, grows by one. `None` where it moves none: past
    /// the end of the value's range.
    fn slopes(&self, w: f32, h: f32, i: usize, v: f64) -> Option<Vec<Vec2>> {
        let v = near_zero(v);
        let here = self.corners(w, h, Some((i, v)))?;
        // On both sides: a value at the end of its range moves the shape one way only.
        let towards = |step: f64| {
            let there = self.corners(w, h, Some((i, v + step)))?;
            let moved: Vec<Vec2> = there.iter().zip(&here).map(|(a, b)| (*a - *b) / step).collect();
            (there.len() == here.len()).then_some(moved)
        };
        let most = |m: &Vec<Vec2>| m.iter().map(|d| d.hypot2()).fold(0.0, f64::max);
        let steeper = [towards(1.0), towards(-1.0)].into_iter().flatten().reduce(|a, b| if most(&b) > most(&a) { b } else { a })?;
        (most(&steeper) > 1e-14).then_some(steeper)
    }

    /// Value `i` where a point can take hold of it: the value itself, or the end of its range when
    /// it is past it, where the shape is the same (some presets come like that).
    fn hold(&self, w: f32, h: f32, i: usize) -> Option<f64> {
        let v = *self.values().get(i)?;
        let live = |v: f64| self.slopes(w, h, i, v).is_some();
        if live(v) {
            return Some(v);
        }
        let own = catalogue::adjust_defaults(&self.name).get(i).copied().unwrap_or(0.0);
        [own, own / 2.0, 0.0].into_iter().find(|v| live(*v)).map(|inside| last_live(inside, v, live))
    }

    /// The value that brings a corner of the shape as near `to` as it goes.
    fn value_near(&self, w: f32, h: f32, (value, corner): (usize, usize), to: Point) -> Option<f64> {
        let start = self.hold(w, h, value)?;
        let at = |v: f64| self.corners(w, h, Some((value, v)));
        let drawn = at(start)?.len();
        // Where the corner is and how it moves, as long as the shape is drawn with the same corners.
        let place = |v: f64| {
            let here = at(v).filter(|c| c.len() == drawn)?.get(corner).copied()?;
            Some((here, self.slopes(w, h, value, v)?.get(corner).copied().filter(|d| d.hypot2() > 1e-14)?))
        };
        let mut v = start;
        for _ in 0..12 {
            let Some((here, d)) = place(v) else { break };
            let step = (to - here).dot(d) / d.hypot2();
            v = (v + step).clamp(-MAX_VALUE, MAX_VALUE);
            if step.abs() < 1.0 {
                break;
            }
        }
        // Past the end of its range the value moves nothing any more: the end itself, so that the
        // point can be dragged back from there.
        Some(if place(v).is_some() { v } else { last_live(start, v, |v| place(v).is_some()) })
    }
}

/// A value to measure at in the place of 0, where many shapes are drawn with a point less: a corner
/// rounded by nothing, an arc of half a turn.
fn near_zero(v: f64) -> f64 {
    if v == 0.0 { 2.0 } else { v }
}

/// The last value from `inside` towards `outside` that is still `live`.
fn last_live(mut inside: f64, mut outside: f64, live: impl Fn(f64) -> bool) -> f64 {
    let back = (inside - outside).signum();
    for _ in 0..40 {
        let middle = (inside + outside) / 2.0;
        if live(middle) {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    // Values are whole numbers: the one inside, not the one it would be rounded to.
    if back > 0.0 { inside.ceil() } else { inside.floor() }
}

/// What dragging a yellow point changes.
enum Pull {
    /// The tip of a callout, anywhere: values 0 and 1.
    Tip,
    /// A point of a callout's line, anywhere: value `.0` down and the next one across.
    Leader(usize),
    Handle(Handle),
    /// The value that moves this corner of the shape ([`Preset::corners`]).
    Corner {
        value: usize,
        corner: usize,
    },
}

/// A side a preset can be worked out at.
fn side(v: f32) -> f64 {
    f64::from(if v.is_finite() { v.clamp(0.0, MAX_SIDE) } else { 0.0 })
}

/// Whether a path has a piece that isn't closed.
fn is_open(path: &BezPath) -> bool {
    let mut drawing = false;
    for el in path {
        match el {
            PathEl::MoveTo(_) if drawing => return true,
            PathEl::MoveTo(_) => {}
            PathEl::ClosePath => drawing = false,
            _ => drawing = true,
        }
    }
    drawing
}

/// Each contour of a path, from its move.
fn contours(path: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = Vec::new();
    let mut start = Point::ZERO;
    let mut done = false;
    for el in path {
        match el {
            PathEl::MoveTo(p) => {
                start = p;
                out.push(BezPath::from_vec(vec![el]));
            }
            // Drawn on from where the last contour was closed.
            _ if done && el != PathEl::ClosePath => out.push(BezPath::from_vec(vec![PathEl::MoveTo(start), el])),
            _ => {
                if let Some(last) = out.last_mut() {
                    last.push(el);
                }
            }
        }
        done = el == PathEl::ClosePath;
    }
    out
}

/// The path of `sub` wound so that the even-odd holes it has are holes under the non-zero rule
/// too, the only one a page is painted with: a contour inside another turns the other way.
fn wound(sub: &SubPath) -> BezPath {
    if !sub.even_odd {
        return sub.path.clone();
    }
    let parts = contours(&sub.path);
    let mut out = BezPath::new();
    for (i, part) in parts.iter().enumerate() {
        let inside = part.elements().first().and_then(PathEl::end_point);
        let depth = parts.iter().enumerate().filter(|(j, other)| *j != i && inside.is_some_and(|p| other.contains(p))).count();
        let turned = if (part.area() >= 0.0) == (depth % 2 == 0) { part.clone() } else { part.reverse_subpaths() };
        out.extend(turned.iter());
    }
    out
}

/// A path at (`x`, `y`) in the pieces a page is drawn with.
fn segments(path: &BezPath, x: f32, y: f32) -> Vec<PathSeg> {
    let at = |p: Point| (x + p.x as f32, y + p.y as f32);
    let mut from = Point::ZERO;
    let mut out = Vec::new();
    for el in path {
        match el {
            PathEl::MoveTo(p) => {
                let (px, py) = at(p);
                out.push(PathSeg::Move(px, py));
            }
            PathEl::LineTo(p) => {
                let (px, py) = at(p);
                out.push(PathSeg::Line(px, py));
            }
            PathEl::QuadTo(c, p) => {
                let (a, b, end) = (at(from + (c - from) * (2.0 / 3.0)), at(p + (c - p) * (2.0 / 3.0)), at(p));
                out.push(PathSeg::Cubic(a.0, a.1, b.0, b.1, end.0, end.1));
            }
            PathEl::CurveTo(c, d, p) => {
                let (a, b, end) = (at(c), at(d), at(p));
                out.push(PathSeg::Cubic(a.0, a.1, b.0, b.1, end.0, end.1));
            }
            PathEl::ClosePath => out.push(PathSeg::Close),
        }
        from = el.end_point().unwrap_or(from);
    }
    let finite = |s: &PathSeg| match *s {
        PathSeg::Move(a, b) | PathSeg::Line(a, b) => a.is_finite() && b.is_finite(),
        PathSeg::Cubic(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
        PathSeg::Close => true,
    };
    if out.iter().all(finite) { out } else { Vec::new() }
}

#[cfg(test)]
mod tests;
