use kurbo::Shape as _;
use wordcraft_doc::connector::ArrowSize;

use super::super::seg_path;
use super::*;

const TIP: (f32, f32) = (100.0, 50.0);
/// To the right and down, a unit vector.
const DIR: (f32, f32) = (0.6, 0.8);
const KINDS: [ArrowKind; 5] = [ArrowKind::Triangle, ArrowKind::Stealth, ArrowKind::Diamond, ArrowKind::Oval, ArrowKind::Arrow];
const SIZES: [ArrowSize; 3] = [ArrowSize::Small, ArrowSize::Medium, ArrowSize::Large];

/// What the head covers, turned so that its line runs along the x axis and ends at the origin.
fn covered(style: ArrowStyle, width: f32) -> BezPath {
    let Draw::Path { segs, fill: Some(Paint::Solid(Rgb::BLACK, _)), stroke: None, .. } = arrowhead(TIP, DIR, width, style, Rgb::BLACK) else {
        panic!("a filled path");
    };
    let turn = kurbo::Affine::rotate(-f64::from(DIR.1).atan2(f64::from(DIR.0)));
    turn * kurbo::Affine::translate((-f64::from(TIP.0), -f64::from(TIP.1))) * seg_path(&segs)
}

fn styles() -> impl Iterator<Item = ArrowStyle> {
    KINDS
        .into_iter()
        .flat_map(|kind| SIZES.into_iter().flat_map(move |width| SIZES.into_iter().map(move |length| ArrowStyle { kind, width, length })))
}

#[test]
fn a_head_points_at_the_end_or_stands_on_it() {
    for style in styles() {
        let (len, wide) = style.dims(3.0);
        let (len, wide) = (f64::from(len), f64::from(wide));
        let b = covered(style, 3.0).bounding_box();
        match style.kind {
            ArrowKind::Diamond | ArrowKind::Oval => {
                assert!((b.x0 + len / 2.0).abs() < 0.01 && (b.x1 - len / 2.0).abs() < 0.01, "{style:?}: {b:?}");
                assert!((b.height() - wide).abs() < 0.01, "{style:?}: {b:?}");
            }
            ArrowKind::Triangle | ArrowKind::Stealth => {
                assert!((b.x0 + len).abs() < 0.01 && b.x1.abs() < 0.01 && (b.height() - wide).abs() < 0.01, "{style:?}: {b:?}");
            }
            // Its legs are the line's width: they reach further back and to the sides.
            ArrowKind::Arrow => assert!(b.x0 < -len && b.x1.abs() < 0.05 && b.height() > wide, "{style:?}: {b:?}"),
        }
        assert!((b.y0 + b.y1).abs() < 0.01, "the same on both sides: {style:?}: {b:?}");
    }
}

#[test]
fn only_a_stealth_head_has_a_notch_and_an_open_one_an_opening() {
    for style in styles() {
        let (len, _) = style.dims(3.0);
        let shape = covered(style, 3.0);
        // On the line, near the back of what points at its end: between the ends of the legs, which
        // are round and as thick as the line.
        let open = style.kind == ArrowKind::Arrow;
        let back = kurbo::Point::new(if open { shape.bounding_box().x0 + 1.5 } else { -f64::from(len) * 0.95 }, 0.0);
        let hollow = matches!(style.kind, ArrowKind::Stealth | ArrowKind::Arrow);
        if !matches!(style.kind, ArrowKind::Diamond | ArrowKind::Oval) {
            assert_eq!(!shape.contains(back), hollow, "{style:?}");
        }
        // The corners of a diamond, which an oval fills more of.
        if style.kind == ArrowKind::Oval {
            let diamond = covered(ArrowStyle { kind: ArrowKind::Diamond, ..style }, 3.0);
            assert!(shape.area().abs() > diamond.area().abs() * 1.5, "{style:?}");
        }
    }
}

/// The stroke stops inside each head, with nothing of the page between the two.
#[test]
fn a_line_runs_into_its_head_whatever_its_kind() {
    let width = 4.0f32;
    for style in styles() {
        let head = covered(style, width);
        for cap in [LineCap::Flat, LineCap::Square, LineCap::Round] {
            let inset = f64::from(arrow_inset(width, style, cap));
            let reach = if cap == LineCap::Flat { 0.0 } else { f64::from(width) / 2.0 };
            for side in [-0.99, 0.0, 0.99] {
                let y = side * f64::from(width) / 2.0;
                // A round cap is that far back at its sides.
                let end = if cap == LineCap::Round { reach * (1.0 - (1.0 - side * side).sqrt()) } else { 0.0 };
                let painted = reach - inset - end;
                assert!(head.contains(kurbo::Point::new(painted - 0.05, y)), "{style:?} {cap:?}: the stroke sticks out at {side}");
                // From there back to where the head ends the line covers it: the head begins ahead of it.
                assert!(head.bounding_box().x0 < painted, "{style:?} {cap:?}");
            }
        }
    }
}

#[test]
fn a_head_without_a_size_is_drawn() {
    for kind in KINDS {
        for width in [0.0, f32::NAN, 1e9] {
            let Draw::Path { segs, .. } = arrowhead(TIP, DIR, width, ArrowStyle { kind, ..Default::default() }, Rgb::BLACK) else { panic!() };
            assert!(seg_path(&segs).is_finite() && !segs.is_empty(), "{kind:?} {width}");
        }
    }
}
