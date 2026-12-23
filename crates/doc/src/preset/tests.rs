use super::*;
use crate::connector::ShapeExtra;
use crate::para::{Float, InlineObject};

fn preset(name: &str, adjust: &[f64]) -> Preset {
    Preset::new(name, adjust).unwrap()
}

/// How many times the filled pieces of `p` go around (`x`, `y`): what the non-zero rule paints.
fn winding(p: &Preset, rect: [f32; 4], x: f64, y: f64) -> i32 {
    path(&p.pieces(rect).into_iter().filter(|p| p.fill.is_some()).flat_map(|p| p.segs).collect::<Vec<_>>()).winding(Point::new(x, y))
}

fn path(segs: &[PathSeg]) -> BezPath {
    let at = |x: f32, y: f32| (f64::from(x), f64::from(y));
    let mut p = BezPath::new();
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => p.move_to(at(x, y)),
            PathSeg::Line(x, y) => p.line_to(at(x, y)),
            PathSeg::Cubic(a, b, c, d, e, f) => p.curve_to(at(a, b), at(c, d), at(e, f)),
            PathSeg::Close => p.close_path(),
        }
    }
    p
}

#[test]
fn every_preset_of_the_catalogue_is_drawn_at_any_size() {
    let mut seen = 0;
    for (name, label, group) in names() {
        seen += 1;
        assert!(!label.is_empty() && !group.is_empty(), "{name}");
        assert_eq!(index_of(name).and_then(at_index), Some(name));
        let p = preset(name, &[]);
        assert_eq!(p.label(), label);
        for (w, h) in [(90.0, 60.0), (20.0, 200.0), (300.0, 4.0)] {
            let pieces = p.pieces([10.0, 20.0, w, h]);
            assert!(!pieces.is_empty(), "{name} {w} {h}");
            assert!(pieces.iter().all(|k| k.stroke || k.fill.is_some()), "{name}");
            let f = p.freeform(w, h, 1.0);
            assert!(!f.paths.is_empty() && f.paths.iter().flat_map(|k| &k.pts).flatten().all(|v| v.is_finite()), "{name}");
            let [x, y, tw, th] = p.text_box(w, h);
            assert!([x, y, tw, th].iter().all(|v| v.is_finite()) && tw >= 0.0 && th >= 0.0, "{name}: {:?}", [x, y, tw, th]);
        }
        // Whatever numbers a file has.
        for hostile in [vec![f64::NAN; 9], vec![f64::INFINITY; 3], vec![1e300; 40], vec![-1e300; 8], vec![0.0; 8]] {
            let p = Preset::new(name, &hostile).unwrap();
            assert!(p.adjust.len() <= MAX_ADJUST && p.adjust.iter().all(|v| v.is_finite()), "{name}");
            for (w, h) in [(90.0, 60.0), (0.0, 0.0), (f32::NAN, f32::INFINITY), (-5.0, 1e30)] {
                p.pieces([0.0, 0.0, w, h]);
                p.freeform(w, h, 1.0);
                p.outline(w, h);
                assert!(p.grips(w, h).iter().all(|(x, y)| !x.is_nan() && !y.is_nan()), "{name}");
            }
        }
    }
    assert!(seen > 170, "{seen}");
    // Nor is a text box one: `prst="textBox"` would be an invalid file.
    for name in ["noSuchShape", "textBox", ""] {
        assert_eq!(Preset::new(name, &[]), None);
    }
    assert!(names().all(|(name, ..)| name != "textBox"));
    assert_eq!(at_index(10_000), None);
}

#[test]
fn the_kinds_wordcraft_draws_are_presets_too() {
    use ShapeKind::*;
    let kinds = [
        Rectangle,
        RoundedRectangle,
        Ellipse,
        FlowchartOr,
        Triangle,
        RightTriangle,
        Diamond,
        Line,
        Arrow,
        ArrowLeft,
        ArrowUp,
        ArrowDown,
        Star,
        Heart,
        Frame,
        StraightConnector,
        ElbowConnector,
        CurvedConnector,
    ];
    for kind in kinds {
        let p = of_kind(kind, None).unwrap();
        assert_eq!(own_kind(&p.name, &p.adjust), Some((kind, None)), "{kind:?}");
        assert!(!p.pieces([0.0, 0.0, 50.0, 40.0]).is_empty(), "{kind:?}");
    }
    assert_eq!(of_kind(Freeform, None), None);
    assert_eq!(of_kind(TextBox, None), of_kind(Rectangle, None));
    assert_eq!(of_kind(RoundedRectangle, Some(3_565)).unwrap().adjust, [3_565.0]);
    assert_eq!(own_kind("roundRect", &[3_565.2]), Some((RoundedRectangle, Some(3_565))));
    assert_eq!(own_kind("roundRect", &[9e9]), Some((RoundedRectangle, Some(50_000))));
    assert_eq!(own_kind("frame", &[]), Some((Frame, None)));
    // An arrow, a star or a triangle with proportions of its own is not WordCraft's.
    assert_eq!(own_kind("rightArrow", &[50_000.0, 50_000.0]), Some((Arrow, None)));
    assert_eq!(own_kind("rightArrow", &[30_000.0, 80_000.0]), None);
    assert_eq!(own_kind("star5", &[40_000.0]), None);
    assert_eq!(own_kind("triangle", &[0.0]), None);
    assert_eq!(own_kind("wedgeRectCallout", &[]), None);
    assert_eq!(own_kind("flowChartProcess", &[]), None);
}

#[test]
fn a_ring_keeps_its_hole_when_everything_that_goes_around_is_painted() {
    let at = [5.0, 5.0, 100.0, 100.0];
    let ring = preset("donut", &[]);
    assert_eq!(winding(&ring, at, 55.0, 55.0), 0);
    assert_ne!(winding(&ring, at, 10.0, 55.0), 0);
    // The bar of the forbidden sign is part of it; the halves beside it are holes.
    let sign = preset("noSmoking", &[]);
    assert_ne!(winding(&sign, at, 55.0, 55.0), 0);
    assert_eq!(winding(&sign, at, 72.0, 38.0), 0);
    assert_eq!(winding(&preset("frame", &[]), at, 55.0, 55.0), 0);
    // And what its shadow is cast by has the hole too.
    assert_eq!(path(&ring.silhouette(at)).winding(Point::new(55.0, 55.0)), 0);
    assert_ne!(path(&ring.silhouette(at)).winding(Point::new(10.0, 55.0)), 0);
}

#[test]
fn the_faces_of_a_solid_are_shaded_and_cast_one_shadow() {
    let can = preset("can", &[]);
    let at = [0.0, 0.0, 80.0, 100.0];
    let fills: Vec<Option<f32>> = can.pieces(at).iter().map(|p| p.fill).collect();
    assert!(fills.contains(&Some(0.0)) && fills.iter().flatten().any(|s| *s != 0.0), "{fills:?}");
    // Lid and body wind the same way: nothing between them is left out.
    let shadow = path(&can.silhouette(at));
    for y in [3.0, 12.0, 25.0, 60.0, 95.0] {
        assert_ne!(shadow.winding(Point::new(40.0, y)), 0, "{y}");
    }
}

#[test]
fn lines_and_brackets_have_ends_and_solids_do_not() {
    let open = |name: &str| preset(name, &[]).pieces([0.0, 0.0, 60.0, 60.0]).iter().any(|p| p.stroke && p.open);
    for name in ["arc", "leftBracket", "rightBrace", "bracePair", "borderCallout1"] {
        assert!(open(name), "{name}");
    }
    for name in ["wedgeRectCallout", "star8", "donut", "flowChartDecision"] {
        assert!(!open(name), "{name}");
    }
    assert!(preset("straightConnector1", &[]).is_open());
    assert!(!preset("cloud", &[]).is_open());
}

#[test]
fn every_value_of_a_preset_has_a_yellow_point() {
    let (w, h) = (120.0, 80.0);
    let mut wrong = Vec::new();
    for (name, ..) in names() {
        let p = preset(name, &[]);
        let grips = p.grips(w, h);
        // The tip of a callout and the points of a line are two values each.
        let pairs = grips.iter().enumerate().filter(|(i, _)| matches!(p.pulls(w, h)[*i].1, Pull::Tip | Pull::Leader(_))).count();
        if grips.len() + pairs != p.values().len() {
            wrong.push(format!("{name}: {} points, {} values", grips.len(), p.values().len()));
        }
        for (i, at) in grips.iter().enumerate() {
            // Let go where it is, nothing changes.
            let same = p.with_grip(w, h, i, *at).unwrap();
            let still = |a: &Preset, b: &Preset| {
                let far = |(a, b): (&Point, &Point)| a.distance(*b) > 0.1;
                a.corners(w, h, None).unwrap().iter().zip(b.corners(w, h, None).unwrap().iter()).filter(|k| far(*k)).count() == 0
            };
            if !still(&same, &p) {
                wrong.push(format!("{name} {i} at rest: {:?} is not {:?}", same.values(), p.values()));
            }
            for (j, other) in grips.iter().enumerate().skip(i + 1) {
                if (at.0 - other.0).hypot(at.1 - other.1) < 1.0 {
                    wrong.push(format!("{name}: points {i} and {j} are in the same place"));
                }
            }
        }
        assert_eq!(p.with_grip(w, h, grips.len(), (1.0, 1.0)), None, "{name}");
        if !grips.is_empty() {
            assert_eq!(p.with_grip(w, h, 0, (f32::NAN, 1.0)), None, "{name}");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_corner_follows_the_pointer_as_far_as_the_shape_lets_it() {
    // The head of a double arrow, half of the shorter side long: dragged to 30, then too far, then
    // back again from where it stopped.
    let p = preset("leftRightArrow", &[]);
    let (w, h) = (120.0, 80.0);
    let head = p.pulls(w, h).iter().position(|(_, pull)| matches!(pull, Pull::Corner { value: 1, .. })).unwrap();
    let place = |p: &Preset| p.grips(w, h)[head];
    let (x, y) = place(&p);
    let left = x < w / 2.0;
    let along = |v: f32| if left { (v, y) } else { (w - v, y) };
    let near = |p: &Preset, v: f32| (place(p).0 - along(v).0).abs() < 0.1;
    assert!(near(&p, 40.0), "{:?}", place(&p));
    let short = p.with_grip(w, h, head, along(30.0)).unwrap();
    assert!(near(&short, 30.0), "{short:?} {:?}", place(&short));
    let long = p.with_grip(w, h, head, along(400.0)).unwrap();
    assert!(near(&long, 60.0), "{long:?} {:?}", place(&long));
    let back = long.with_grip(w, h, head, along(20.0)).unwrap();
    assert!(near(&back, 20.0), "{back:?} {:?}", place(&back));
    let none = p.with_grip(w, h, head, along(-50.0)).unwrap();
    assert!(near(&none, 0.0), "{none:?} {:?}", place(&none));
    assert!(near(&none.with_grip(w, h, head, along(20.0)).unwrap(), 20.0));
}

#[test]
fn the_tip_of_a_callout_goes_where_it_is_dragged() {
    for name in ["wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout"] {
        let p = preset(name, &[]).with_grip(100.0, 60.0, 0, (150.0, 90.0)).unwrap();
        assert_eq!(p.adjust[..2], [100_000.0, 100_000.0], "{name}");
        let near = p.freeform(100.0, 60.0, 1.0).paths.iter().flat_map(|k| &k.pts).any(|[x, y]| (x - 150.0).abs() < 0.5 && (y - 90.0).abs() < 0.5);
        assert!(near, "{name}");
    }
    // A line callout: the end of its line, by its last two values.
    let line = preset("borderCallout1", &[]);
    assert_eq!(line.grips(100.0, 60.0).len(), 2);
    let line = line.with_grip(100.0, 60.0, 1, (-30.0, 90.0)).unwrap();
    assert_eq!(line.values()[2..], [150_000.0, -30_000.0]);
    let end = line.grips(100.0, 60.0)[1];
    assert!((end.0 + 30.0).abs() < 0.01 && (end.1 - 90.0).abs() < 0.01, "{end:?}");
}

#[test]
fn a_star_reaches_the_sides_of_its_frame_as_in_word() {
    let pts: Vec<[f32; 2]> = of_kind(ShapeKind::Star, None).unwrap().freeform(200.0, 100.0, 1.0).paths.remove(0).pts;
    assert_eq!(pts.len(), 10);
    let reach = |i: usize, f: fn(f32, f32) -> f32| pts.iter().map(|p| p[i]).reduce(f).unwrap();
    for (got, want) in [(reach(0, f32::min), 0.0), (reach(0, f32::max), 200.0), (reach(1, f32::min), 0.0), (reach(1, f32::max), 100.0)] {
        assert!((got - want).abs() < 0.2, "{got} {want}: {pts:?}");
    }
}

#[test]
fn text_goes_around_a_callout_with_its_tip() {
    let p = preset("wedgeRectCallout", &[-100_000.0, 20_000.0]);
    let outline = p.outline(100.0, 50.0).unwrap();
    let left = outline.iter().map(|p| p.0).fold(1.0f32, f32::min);
    assert!((left + 0.5).abs() < 0.01, "{outline:?}");
    // Drawn in several pieces: what encloses them.
    let smile = preset("smileyFace", &[]).outline(80.0, 80.0).unwrap();
    assert!(smile.len() >= 8 && smile.len() <= crate::wrap::MAX_DERIVED_POINTS);
    assert!(smile.iter().all(|(x, y)| (-0.01..=1.01).contains(x) && (-0.01..=1.01).contains(y)), "{smile:?}");
    assert_eq!(p.outline(0.0, 50.0), None);
}

#[test]
fn a_resized_preset_is_worked_out_again() {
    let p = preset("homePlate", &[]);
    let mut shape = InlineObject::Shape {
        kind: ShapeKind::Freeform,
        w: 100.0,
        h: 40.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Float::default(),
        story: None,
        freeform: Some(std::sync::Arc::new(p.freeform(100.0, 40.0, 0.5))),
        effects: Default::default(),
        extra: ShapeExtra { preset: Some(std::sync::Arc::new(p.clone())), ..Default::default() },
    };
    shape.set_size(300.0, 40.0);
    let InlineObject::Shape { freeform: Some(f), .. } = &shape else { panic!("{shape:?}") };
    assert_eq!(**f, p.freeform(300.0, 40.0, 0.5));
    // Its point is as long as before: half of the shorter side.
    assert!(f.paths[0].pts.contains(&[280.0, 0.0]), "{f:?}");
}

#[test]
fn a_document_saved_before_there_were_presets_reads_the_same() {
    let extra: ShapeExtra = serde_json::from_str("{}").unwrap();
    assert_eq!(extra, ShapeExtra::default());
    let extra = ShapeExtra { preset: Some(std::sync::Arc::new(preset("rightArrow", &[30_000.0, 80_000.0]))), ..Default::default() };
    let text = serde_json::to_string(&extra).unwrap();
    assert_eq!(text, r#"{"preset":{"name":"rightArrow","adjust":[30000.0,80000.0]}}"#);
    assert_eq!(serde_json::from_str::<ShapeExtra>(&text).unwrap(), extra);
    assert!(!extra.is_empty());
}
