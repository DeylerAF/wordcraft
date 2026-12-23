//! Preset shapes as they are drawn: the pieces the catalogue gives them, each with its shade of
//! the shape's fill, over the shape's shadow and glow.

use super::objects::{ShapeLook, arrow_inset, arrowhead, path_stroke_width, shorten_ends};
use super::{Draw, Paint, PathSeg, Rect, Rgb};
use wordcraft_doc::effects::{ShapeEffects, bands};
use wordcraft_doc::preset::Preset;

/// The draws of `preset` at `rect`, filled with `fill`.
pub(super) fn preset_draws(rect: Rect, preset: &Preset, look: &ShapeLook, fill: Option<Paint>, out: &mut Vec<Draw>) {
    let ShapeLook { stroke, stroke_width, effects, extra, .. } = *look;
    let width = path_stroke_width(stroke_width);
    let pieces = preset.pieces([rect.x, rect.y, rect.w, rect.h]);
    if let Some(fill) = fill.as_ref().filter(|_| pieces.iter().any(|p| p.fill.is_some()))
        && effect_draws(rect, preset, fill, (effects, stroke.map_or(0.0, |_| width / 2.0)), out)
    {
        return;
    }
    for piece in pieces {
        let paint = fill.as_ref().zip(piece.fill).map(|(f, share)| f.shaded(share));
        let line = stroke.filter(|_| piece.stroke);
        if paint.is_none() && line.is_none() {
            continue;
        }
        let mut segs = piece.segs;
        let mut heads = Vec::new();
        if let Some(color) = line.filter(|_| piece.open) {
            segs = with_heads(segs, look, color, &mut heads);
        }
        out.push(Draw::Path {
            segs,
            fill: paint,
            stroke: line,
            stroke_width: width,
            dash: extra.dash.pattern_with_cap(width, extra.cap),
            cap: extra.cap,
        });
        out.extend(heads);
    }
}

/// The shadow and glow behind a filled preset, which reach `line` further than its outline, and
/// its fill when its edges are soft: then that is all there is to draw, and this is true.
fn effect_draws(rect: Rect, preset: &Preset, fill: &Paint, (effects, line): (ShapeEffects, f32), out: &mut Vec<Draw>) -> bool {
    let fx = effects.sanitized();
    let mut band = |grow: f32, (dx, dy): (f32, f32), paint: Paint| {
        let (w, h) = (rect.w + 2.0 * grow, rect.h + 2.0 * grow);
        if w > 0.0 && h > 0.0 {
            let segs = preset.silhouette([rect.x - grow + dx, rect.y - grow + dy, w, h]);
            out.push(Draw::Path { segs, fill: Some(paint), stroke: None, stroke_width: 0.0, dash: Vec::new(), cap: Default::default() });
        }
    };
    if let Some(s) = fx.shadow {
        for (grow, alpha) in bands(-s.blur / 2.0, s.blur / 2.0, s.opacity()) {
            band(grow + line, s.offset(), Paint::Solid(s.color, alpha));
        }
    }
    if let Some(g) = fx.glow {
        for (grow, alpha) in bands(0.0, g.size, g.opacity()) {
            band(grow + line, (0.0, 0.0), Paint::Solid(g.color, alpha));
        }
    }
    let Some(radius) = fx.soft_edge else { return false };
    for (grow, paint) in fill.soft_bands(radius.min(rect.w.min(rect.h) / 2.0).max(0.0)) {
        band(grow, (0.0, 0.0), paint);
    }
    true
}

/// `segs` with the arrowheads `look` has at the ends of its open lines (the line of a callout, an
/// arc, a bracket), which go into `heads`: each line stops inside its head.
fn with_heads(segs: Vec<PathSeg>, look: &ShapeLook, color: Rgb, heads: &mut Vec<Draw>) -> Vec<PathSeg> {
    let extra = look.extra;
    if !(extra.arrow_start || extra.arrow_end) {
        return segs;
    }
    let mut out = Vec::with_capacity(segs.len());
    let starts = segs.iter().enumerate().filter(|(_, s)| matches!(s, PathSeg::Move(..))).map(|(i, _)| i);
    let ends = starts.clone().skip(1).chain([segs.len()]);
    for (from, to) in starts.zip(ends) {
        let mut line = segs.get(from..to).unwrap_or_default().to_vec();
        if let Some([start, end]) = line_ends(&line) {
            let inset = |on: bool, style| if on { arrow_inset(look.stroke_width, style, extra.cap) } else { 0.0 };
            shorten_ends(&mut line, [(inset(extra.arrow_start, extra.start_style), start.1), (inset(extra.arrow_end, extra.end_style), end.1)]);
            for (on, (tip, dir), style) in [(extra.arrow_start, start, extra.start_style), (extra.arrow_end, end, extra.end_style)] {
                if on {
                    heads.push(arrowhead(tip, dir, look.stroke_width, style, color));
                }
            }
        }
        out.extend(line);
    }
    out
}

/// The start and the end of an open line, each with the direction it points away from the line
/// (a unit vector). `None` for a closed one, or one without length.
fn line_ends(line: &[PathSeg]) -> Option<[((f32, f32), (f32, f32)); 2]> {
    let mut points: Vec<(f32, f32)> = Vec::new();
    for s in line {
        match *s {
            PathSeg::Move(x, y) | PathSeg::Line(x, y) => points.push((x, y)),
            PathSeg::Cubic(a, b, c, d, e, f) => points.extend([(a, b), (c, d), (e, f)]),
            PathSeg::Close => return None,
        }
    }
    let end = |tip: (f32, f32), before: &mut dyn Iterator<Item = (f32, f32)>| {
        let far = before.map(|p| (tip.0 - p.0, tip.1 - p.1)).find(|(dx, dy)| dx.hypot(*dy) > 1e-3)?;
        let len = far.0.hypot(far.1);
        len.is_finite().then(|| (tip, (far.0 / len, far.1 / len)))
    };
    Some([end(*points.first()?, &mut points.iter().skip(1).copied())?, end(*points.last()?, &mut points.iter().rev().skip(1).copied())?])
}

#[cfg(test)]
mod tests;
