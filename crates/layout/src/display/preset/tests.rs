use wordcraft_doc::connector::ShapeExtra;
use wordcraft_doc::effects::{Glow, Shadow, ShapeEffects};
use wordcraft_doc::fill::Fill;
use wordcraft_doc::para::ShapeKind;

use super::super::DisplayOptions;
use super::super::objects::shape_draws;
use super::*;

const RECT: Rect = Rect { x: 100.0, y: 200.0, w: 90.0, h: 60.0 };
const FILL: Rgb = Rgb(100, 0, 200);
const LINE: Rgb = Rgb(1, 2, 3);

/// The draws of `name` at [`RECT`], filled and outlined, as `change` leaves how it looks.
fn drawn(name: &str, change: impl Fn(&mut ShapeEffects, &mut ShapeExtra, &mut Option<Fill>)) -> Vec<Draw> {
    let mut effects = ShapeEffects::default();
    let mut extra = ShapeExtra { preset: Some(std::sync::Arc::new(Preset::new(name, &[]).unwrap())), ..Default::default() };
    let mut fill = Some(Fill::solid(FILL));
    change(&mut effects, &mut extra, &mut fill);
    let (fill, extra) = (fill.as_ref(), &extra);
    let spin = Default::default();
    let look = ShapeLook { kind: ShapeKind::Freeform, fill, stroke: Some(LINE), stroke_width: 2.0, effects, freeform: None, extra, spin };
    let mut out = Vec::new();
    shape_draws(RECT, &look, &DisplayOptions::default(), &mut out);
    out
}

/// Each path's colour and opacity, and whether it has a line.
fn paints(draws: &[Draw]) -> Vec<(Option<(Rgb, f32)>, bool)> {
    draws
        .iter()
        .map(|d| match d {
            Draw::Path { fill, stroke, .. } => (fill.as_ref().map(|p| p.at(0.0, 0.0)), *stroke == Some(LINE)),
            d => panic!("{d:?}"),
        })
        .collect()
}

fn points(d: &Draw) -> Vec<(f32, f32)> {
    let Draw::Path { segs, .. } = d else { panic!("{d:?}") };
    segs.iter()
        .filter_map(|s| match *s {
            PathSeg::Move(x, y) | PathSeg::Line(x, y) | PathSeg::Cubic(_, _, _, _, x, y) => Some((x, y)),
            PathSeg::Close => None,
        })
        .collect()
}

#[test]
fn the_faces_of_a_solid_have_their_shades() {
    let can = drawn("can", |_, _, _| {});
    let lighter = Rgb(162, 102, 222);
    assert_eq!(paints(&can), [(Some((FILL, 1.0)), true), (Some((lighter, 1.0)), true)]);
    let inside = |(x, y): &(f32, f32)| (RECT.x - 0.01..=RECT.right() + 0.01).contains(x) && (RECT.y - 0.01..=RECT.bottom() + 0.01).contains(y);
    assert!(can.iter().all(|d| points(d).iter().all(inside)));
    // Without a fill only the lines are left.
    assert_eq!(paints(&drawn("can", |_, _, fill| *fill = None)), [(None, true), (None, true)]);
}

#[test]
fn a_filled_preset_casts_one_shadow_and_glows() {
    let shadow = Shadow { distance: 10.0, angle: 0.0, blur: 0.0, transparency: 40.0, color: Rgb(9, 9, 9), ..Default::default() };
    let draws = drawn("donut", |fx, _, _| fx.shadow = Some(shadow));
    assert_eq!(paints(&draws), [(Some((Rgb(9, 9, 9), 0.6)), false), (Some((FILL, 1.0)), true)]);
    // Moved to the right, and as wide as the line makes the shape.
    let reach = |d: &Draw| points(d).iter().map(|p| p.0).fold(0.0, f32::max);
    assert!((reach(&draws[0]) - (RECT.right() + 11.0)).abs() < 0.01, "{}", reach(&draws[0]));
    let glow = drawn("donut", |fx, _, _| fx.glow = Some(Glow { size: 6.0, ..Default::default() }));
    assert!(glow.len() > 3 && paints(&glow).last() == Some(&(Some((FILL, 1.0)), true)));
    // Edges that fade: the fill alone, in bands, without the line.
    let soft = drawn("donut", |fx, _, _| fx.soft_edge = Some(5.0));
    assert!(soft.len() > 2 && paints(&soft).iter().all(|(fill, line)| fill.is_some_and(|f| f.0 == FILL) && !line));
    assert!(paints(&soft)[0].0.unwrap().1 < 0.5);
}

#[test]
fn the_line_of_a_callout_has_the_arrowheads() {
    let plain = drawn("borderCallout1", |_, _, _| {});
    let both = drawn("borderCallout1", |_, extra, _| (extra.arrow_start, extra.arrow_end) = (true, true));
    // The box has none.
    assert_eq!((plain.len(), both.len()), (2, 4));
    assert_eq!(points(&plain[0]), points(&both[0]));
    let ends = points(&plain[1]);
    let (start, end) = (ends[0], *ends.last().unwrap());
    assert_eq!((points(&both[2])[0], points(&both[3])[0]), (start, end), "the tips are where the line ended");
    let short = points(&both[1]);
    let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    assert!(far(short[0], *short.last().unwrap()) < far(start, end) - 3.5, "the line stops inside them");
    // An arc has two ends as well, and each points along the curve.
    let arc = drawn("arc", |_, extra, _| extra.arrow_end = true);
    let Some(Draw::Path { segs, fill: Some(_), stroke: None, .. }) = arc.last() else { panic!("{arc:?}") };
    let PathSeg::Move(x, y) = segs[0] else { panic!("{segs:?}") };
    assert!((x - RECT.right()).abs() < 0.01 && (y - (RECT.y + 30.0)).abs() < 0.01, "{x} {y}");
    let base = points(arc.last().unwrap())[1..].iter().map(|p| p.1).fold(f32::MAX, f32::min);
    assert!(base < y - 5.0, "it points down");
}
