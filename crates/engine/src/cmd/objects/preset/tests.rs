use serde_json::json;
use wordcraft_doc::graphic::PathSeg;
use wordcraft_doc::para::{InlineObject, ShapeKind, Wrap};
use wordcraft_doc::preset;
use wordcraft_doc::props::{Align, Rgb, TextColor, VAlign};
use wordcraft_layout::Placed;

use super::{super::select, bent, yellow_points};
use crate::{CmdError, Session};

fn new() -> Session {
    Session::new(wordcraft_doc::Document::new())
}

fn with(kind: &str, adjust: &[i32]) -> Session {
    let mut s = new();
    s.run("insert.shape", &json!({"kind": kind, "adjust": adjust, "width": 120, "height": 60})).unwrap();
    s
}

/// The selected shape's kind, its corner and its preset.
fn shape(s: &Session) -> (ShapeKind, Option<u32>, Option<(String, Vec<f64>)>) {
    match select::selected_or_text_box(s) {
        Some((_, InlineObject::Shape { kind, extra, .. })) => {
            (kind, extra.corner, extra.preset.as_deref().map(|p| (p.name.clone(), p.adjust.clone())))
        }
        o => panic!("{o:?}"),
    }
}

fn named(name: &str, adjust: &[f64]) -> (ShapeKind, Option<u32>, Option<(String, Vec<f64>)>) {
    (ShapeKind::Freeform, None, Some((name.to_string(), adjust.to_vec())))
}

fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.2 && (a.1 - b.1).abs() < 0.2
}

#[test]
fn any_shape_of_the_gallery_can_be_inserted_and_saved() {
    let mut s = new();
    for (name, ..) in preset::names() {
        s.run("insert.shape", &json!({"kind": name, "width": 40, "height": 30})).unwrap();
        let want = match preset::own_kind(name, &[]) {
            Some((kind, _)) => (kind, None, None),
            None => named(name, &[]),
        };
        assert_eq!(shape(&s), want, "{name}");
        // A line has nothing to fill.
        let filled = matches!(select::selected(&s), Some((_, InlineObject::Shape { fill: Some(_), .. })));
        assert_eq!(filled, !preset::Preset::new(name, &[]).unwrap().is_open(), "{name}");
    }
    let kinds = |d: &wordcraft_doc::Document| -> Vec<Option<String>> {
        let objects = d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter());
        objects.map(|o| preset::of_shape(o).map(|p| p.name)).collect()
    };
    let saved = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
    let nearest = |n: &Option<String>| match n.as_deref() {
        // The three connectors there are.
        Some("bentConnector2" | "bentConnector4" | "bentConnector5") => Some("bentConnector3".to_string()),
        Some("curvedConnector2" | "curvedConnector4" | "curvedConnector5") => Some("curvedConnector3".to_string()),
        _ => n.clone(),
    };
    assert_eq!(kinds(&saved).iter().map(nearest).collect::<Vec<_>>(), kinds(&s.doc).iter().map(nearest).collect::<Vec<_>>());
    // The engine's own names, as before, with a preset's values.
    assert_eq!(shape(&with("roundedRectangle", &[3565])), (ShapeKind::RoundedRectangle, Some(3565), None));
    assert_eq!(shape(&with("arrow", &[])), (ShapeKind::Arrow, None, None));
    assert_eq!(shape(&with("arrow", &[30_000, 80_000])), named("rightArrow", &[30_000.0, 80_000.0]));
    assert_eq!(shape(&with("textBox", &[])), (ShapeKind::TextBox, None, None));
    for wrong in [json!({"kind": "blob"}), json!({"kind": 3}), json!({"kind": "star8", "adjust": "9"}), json!({"kind": "star8", "adjust": ["9"]})] {
        assert!(matches!(new().run("insert.shape", &wrong), Err(CmdError::Params(_))), "{wrong}");
    }
}

#[test]
fn a_shape_is_changed_for_any_other_in_its_place() {
    let mut s = with("roundRect", &[9_000]);
    let size = |s: &Session| select::selected(s).and_then(|(_, o)| o.frame().map(|(w, h, _)| (w, h)));
    let before = size(&s);
    s.run("shape.change", &json!({"kind": "wedgeEllipseCallout"})).unwrap();
    assert_eq!(shape(&s), named("wedgeEllipseCallout", &[]));
    assert_eq!(size(&s), before);
    let Some((_, InlineObject::Shape { freeform: Some(f), .. })) = select::selected(&s) else { panic!() };
    assert_eq!((f.w, f.h), (120.0, 60.0));
    s.run("shape.change", &json!({"kind": "can", "adjust": [40_000]})).unwrap();
    assert_eq!(shape(&s), named("can", &[40_000.0]));
    s.run("shape.change", &json!({"kind": "frame"})).unwrap();
    assert_eq!(shape(&s), (ShapeKind::Frame, None, None));
    assert!(matches!(select::selected(&s), Some((_, InlineObject::Shape { freeform: None, .. }))));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(shape(&s), named("can", &[40_000.0]));
    assert!(matches!(s.run("shape.change", &json!({"kind": "blob"})), Err(CmdError::Params(_))));
}

#[test]
fn yellow_points_change_the_shape_where_they_are_dragged() {
    let mut s = with("wedgeRectCallout", &[]);
    s.run("arrange.bounds", &json!({"page": 0, "x": 200, "y": 300, "width": 120, "height": 60})).unwrap();
    let (page, points) = yellow_points(&mut s, 0).unwrap();
    assert_eq!((page, points.len()), (0, 1));
    // The tip comes 20833 to the left of the middle and 62500 below it.
    assert!(close(points[0], (200.0 + 60.0 - 25.0, 300.0 + 30.0 + 37.5)), "{points:?}");
    let undo = s.undo_depth();
    s.run("shape.adjust", &json!({"point": 0, "x": 350, "y": 280, "page": 0})).unwrap();
    assert!(close(yellow_points(&mut s, 0).unwrap().1[0], (350.0, 280.0)));
    assert_eq!(s.undo_depth(), undo + 1);
    assert_eq!(shape(&s).2.unwrap().1, [75_000.0, -83_333.0]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(shape(&s), named("wedgeRectCallout", &[]));

    // While it is dragged the shape is shown as it would be, and nothing changes.
    let (doc, undo) = (s.doc.clone(), s.undo_depth());
    let shown = bent(&mut s, 0, 0, (350.0, 280.0)).unwrap();
    assert_eq!(shown.values, [75_000.0, -83_333.0]);
    let there = |seg: &PathSeg| matches!(*seg, PathSeg::Line(x, y) if close((x, y), (350.0, 280.0)));
    assert!(shown.outline.iter().any(there), "{:?}", shown.outline);
    assert!(s.doc == doc && s.undo_depth() == undo);
    assert!(bent(&mut s, 0, 1, (0.0, 0.0)).is_none() && bent(&mut new(), 0, 0, (0.0, 0.0)).is_none());

    // Turned and mirrored, the point is where the shape shows it.
    s.run("shape.rotation", &json!({"degrees": 90, "flipH": true})).unwrap();
    let shown = bent(&mut s, 0, 0, (310.0, 250.0)).unwrap();
    assert!(shown.outline.iter().any(|seg| matches!(*seg, PathSeg::Line(x, y) if close((x, y), (310.0, 250.0)))), "{:?}", shown.outline);
    s.run("shape.adjust", &json!({"point": 0, "x": 310, "y": 250, "page": 0})).unwrap();
    assert!(close(yellow_points(&mut s, 0).unwrap().1[0], (310.0, 250.0)));
    let now = shape(&s).2.unwrap().1;
    assert!(now.iter().zip(&shown.values).all(|(a, b)| (a - b).abs() < 1.0), "{now:?} {:?}", shown.values);

    // A kind of the engine's own that keeps one value, and one that becomes a preset with its own.
    let mut s = with("roundedRectangle", &[]);
    let at = yellow_points(&mut s, 0).unwrap().1[0];
    s.run("shape.adjust", &json!({"point": 0, "x": at.0 + 12.0, "y": at.1})).unwrap();
    assert!(matches!(shape(&s), (ShapeKind::RoundedRectangle, Some(c), None) if (36_000..38_000).contains(&c)), "{:?}", shape(&s));
    let mut s = with("arrow", &[]);
    assert_eq!(yellow_points(&mut s, 0).unwrap().1.len(), 2);
    s.run("shape.adjust", &json!({"values": [20_000, 50_000]})).unwrap();
    assert_eq!(shape(&s), named("rightArrow", &[20_000.0, 50_000.0]));
    s.run("shape.adjust", &json!({"values": [50_000, 50_000]})).unwrap();
    assert_eq!(shape(&s), (ShapeKind::Arrow, None, None));

    // What has none.
    for kind in ["rectangle", "ellipse", "straightConnector", "line"] {
        let mut s = with(kind, &[]);
        assert!(yellow_points(&mut s, 0).is_none() && s.why_disabled("shape.adjust").is_some(), "{kind}");
    }
    assert!(yellow_points(&mut new(), 0).is_none());
    let mut s = with("star8", &[]);
    for wrong in [json!({}), json!({"point": 0}), json!({"point": 9, "x": 1, "y": 1}), json!({"values": "x"})] {
        assert!(matches!(s.run("shape.adjust", &wrong), Err(CmdError::Params(_))), "{wrong}");
    }
}

#[test]
fn text_goes_into_a_shape_and_stays_inside_it() {
    let mut s = with("ellipse", &[]);
    assert_eq!(s.why_disabled("shape.addText"), None);
    s.run("shape.addText", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Look"})).unwrap();
    let story = s.sel.focus.story;
    let p = s.doc.para_at(&s.sel.focus).unwrap().clone();
    assert_eq!((p.plain_text().as_str(), p.props.align), ("Look", Some(Align::Center)));
    // The default fill is dark.
    assert_eq!(p.props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));
    let wordcraft_doc::StoryRef::Part(id) = story else { panic!("{story:?}") };
    assert_eq!(s.doc.parts[&id].body.anchor, VAlign::Center);
    // It is laid out in the rectangle the ellipse holds, and in the middle of it.
    let place = |s: &mut Session| {
        let layout = s.layout();
        let hit = layout.text_box(id, 0).unwrap().rect;
        let lines = layout.pages[0].items.iter().find_map(|it| match it {
            Placed::Lines { story, x, y, para, .. } if *story == wordcraft_doc::StoryRef::Part(id) => Some((*x, *y, para.lines[0].height)),
            _ => None,
        });
        (hit, lines.unwrap())
    };
    let (rect, (x, y, height)) = place(&mut s);
    let inset = rect.w * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
    assert!((x - (rect.x + inset + 7.2)).abs() < 0.2, "{x} in {rect:?}");
    assert!((y + height / 2.0 - (rect.y + rect.h / 2.0)).abs() < 4.0, "{y} {height} in {rect:?}");
    // Again on a shape with text: the caret goes to its end, and nothing else changes.
    let pos = s.text_box_anchor(id).unwrap();
    select::select_object(&mut s, &wordcraft_doc::Pos { off: 0, ..pos });
    let undo = s.undo_depth();
    s.run("shape.addText", &json!({})).unwrap();
    assert_eq!((s.sel.focus.story, s.sel.focus.off, s.doc.parts.len()), (story, 4, 1));
    assert!(s.undo_depth() <= undo + 1);
    // It survives saving, in a shape only the catalogue has too.
    s.run("shape.change", &json!({"kind": "cloudCallout"})).unwrap();
    let d = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
    let o = &d.body[0].as_para().unwrap().objects[0];
    let InlineObject::Shape { story: Some(id), .. } = o else { panic!("{o:?}") };
    assert_eq!(preset::of_shape(o).unwrap().name, "cloudCallout");
    assert_eq!((d.plain_text(wordcraft_doc::StoryRef::Part(*id)).trim(), d.parts[id].body.anchor), ("Look", VAlign::Center));
    // Lines can't have any.
    for kind in ["line", "elbowConnector"] {
        assert!(with(kind, &[]).why_disabled("shape.addText").is_some(), "{kind}");
    }
}

#[test]
fn a_shape_that_fits_its_text_has_room_for_it_inside_its_outline() {
    let mut s = with("flowChartDecision", &[]);
    s.run("shape.addText", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Several words that need a few lines in it"})).unwrap();
    let wordcraft_doc::StoryRef::Part(id) = s.sel.focus.story else { panic!() };
    let before = s.layout().text_box(id, 0).unwrap().rect;
    s.doc.parts.get_mut(&id).unwrap().body.auto_fit = true;
    s.doc.para_mut(s.sel.focus.story, &s.sel.focus.path.clone()).unwrap().touch();
    let pos = s.text_box_anchor(id).unwrap();
    s.doc.para_mut(pos.story, &pos.path).unwrap().touch();
    let after = s.layout().text_box(id, 0).unwrap().rect;
    assert!(after.h > before.h, "{before:?} {after:?}");
    // The text's rectangle in a diamond is half as wide and half as tall as the shape.
    let layout = s.layout();
    let bottom = layout.pages[0].items.iter().filter_map(|it| match it {
        Placed::Lines { story: wordcraft_doc::StoryRef::Part(n), y, para, l1, .. } if *n == id => {
            Some(y + para.lines[*l1 - 1].top + para.lines[*l1 - 1].height)
        }
        _ => None,
    });
    let bottom = bottom.fold(0.0f32, f32::max);
    assert!(bottom <= after.y + after.h * 0.75 - 3.6 + 0.5, "{bottom} in {after:?}");
}

#[test]
fn text_runs_beside_the_outline_of_a_preset() {
    // An arrow that is nearly all head: text wrapped tight comes closer to it above and below the
    // tip than its frame lets it.
    let lines = |wrap: &str| {
        let mut s = new();
        s.run("insert.shape", &json!({"kind": "rightArrow", "adjust": [10_000, 100_000], "width": 300, "height": 300})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": wrap})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": 72, "y": 72, "width": 300, "height": 300})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "word ".repeat(400)})).unwrap();
        let p = s.doc.body[0].as_para().unwrap();
        assert!(matches!(&p.objects[0], InlineObject::Shape { float, .. } if float.wrap != Wrap::Inline));
        s.layout().pages[0].items.iter().map(|it| if let Placed::Lines { l0, l1, .. } = it { l1 - l0 } else { 0 }).sum::<usize>()
    };
    assert!(lines("tight") < lines("square"));
}
