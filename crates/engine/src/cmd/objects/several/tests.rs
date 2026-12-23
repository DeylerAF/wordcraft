use serde_json::json;
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::{Pos, StoryRef};
use wordcraft_geom::Rect;

use super::super::{object_selection, picked_objects};
use super::{lined_up, spread};
use crate::{CmdError, Session};

/// Three shapes of a page, in two paragraphs, with their frames there: all of them picked.
fn three() -> Session {
    let mut s = Session::new(wordcraft_doc::Document::new());
    s.run("text.insert", &json!({"text": "One"})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Two"})).unwrap();
    for (x, y, w, h) in [(100, 300, 60, 40), (220, 360, 80, 80), (400, 330, 20, 30)] {
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("insert.shape", &json!({"kind": "rectangle", "width": w, "height": h})).unwrap();
        s.run("arrange.wrap", &json!({"wrap": "inFrontOfText"})).unwrap();
        s.run("arrange.bounds", &json!({"page": 0, "x": x, "y": y})).unwrap();
    }
    for index in [0, 1, 2] {
        s.run("select.addObject", &json!({"index": index})).unwrap();
    }
    assert_eq!(picked_objects(&s).len(), 3);
    s
}

/// The frames of the shapes of the body, from the left to the right.
fn frames(s: &mut Session) -> Vec<Rect> {
    let layout = s.layout();
    let mut all: Vec<Rect> = super::super::select::all_objects(s).into_iter().filter_map(|(pos, _)| Some(layout.object(&pos, 0)?.rect)).collect();
    all.sort_by(|a, b| a.x.total_cmp(&b.x));
    all
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn picked_objects_move_together() {
    let mut s = three();
    let (before, undo) = (frames(&mut s), s.undo_depth());
    s.run("arrange.nudge", &json!({"dx": 10, "dy": -5})).unwrap();
    let after = frames(&mut s);
    assert!(before.iter().zip(&after).all(|(a, b)| near(a.x + 10.0, b.x) && near(a.y - 5.0, b.y)), "{before:?} {after:?}");
    assert_eq!((picked_objects(&s).len(), s.undo_depth()), (3, undo + 1), "still picked, and one step to undo");
    // One of them alone.
    let one = object_selection(&s).unwrap().0;
    s.run("select.range", &json!({"anchor": one, "focus": Pos { off: one.off + 3, ..one.clone() }})).unwrap();
    s.run("arrange.nudge", &json!({"dx": 1})).unwrap();
    assert_eq!(after.iter().zip(&frames(&mut s)).filter(|(a, b)| !near(a.x, b.x)).count(), 1);
}

#[test]
fn picked_objects_are_lined_up_and_spread() {
    let of = |value: &str| {
        let mut s = three();
        s.run("arrange.alignSelected", &json!({"value": value})).unwrap();
        assert_eq!(picked_objects(&s).len(), 3);
        frames(&mut s)
    };
    let all = |value: &str, side: fn(&Rect) -> f32, at: f32| of(value).iter().for_each(|r| assert!(near(side(r), at), "{value} {r:?}"));
    all("left", |r| r.x, 100.0);
    all("center", |r| r.x + r.w / 2.0, 260.0);
    all("right", Rect::right, 420.0);
    all("top", |r| r.y, 300.0);
    all("middle", |r| r.y + r.h / 2.0, 370.0);
    all("bottom", Rect::bottom, 440.0);
    // The gaps left between 100 and 420 by 160 of shapes: 80 each.
    let [a, b, c] = of("horizontally")[..] else { panic!() };
    assert!(near(a.x, 100.0) && near(b.x, 240.0) && near(c.x, 400.0), "{a:?} {b:?} {c:?}");
    assert!(near(a.y, 300.0) && near(b.y, 360.0) && near(c.y, 330.0));
    // From the top the first, the last and the second: 140 of room for 150, so they overlap.
    let [a, b, c] = of("vertically")[..] else { panic!() };
    assert!(near(a.y, 300.0) && near(c.y, 335.0) && near(b.y, 360.0), "{a:?} {b:?} {c:?}");

    let mut s = three();
    assert!(matches!(s.run("arrange.alignSelected", &json!({"value": "x"})), Err(CmdError::Params(_))));
    s.run("caret.docEnd", &json!({})).unwrap();
    assert!(s.why_disabled("arrange.alignSelected").is_some());
}

#[test]
fn the_places_are_worked_out_from_the_ends() {
    assert_eq!(lined_up(&[(10.0, 5.0), (30.0, 10.0)], 1.0), [25.0, 0.0]);
    assert_eq!(spread(&[(50.0, 10.0), (0.0, 10.0), (12.0, 10.0)]), [0.0, 0.0, 13.0]);
    // Two have nothing between them to share out.
    assert_eq!(spread(&[(5.0, 1.0), (0.0, 1.0)]), [0.0, 0.0]);
    assert!(lined_up(&[], 0.5).is_empty() && spread(&[]).is_empty());
}

#[test]
fn picked_objects_are_copied_cut_and_deleted_together() {
    let count = |s: &Session| super::super::select::all_objects(s).len();
    for id in ["text.delete", "text.backspace"] {
        let mut s = three();
        let undo = s.undo_depth();
        s.run(id, &json!({})).unwrap();
        assert_eq!((count(&s), picked_objects(&s).len(), s.undo_depth()), (0, 0, undo + 1), "{id}");
        assert_eq!(s.doc.plain_text(StoryRef::Body).trim_end(), "One\nTwo");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(count(&s), 3);
    }
    let mut s = three();
    s.run("edit.copy", &json!({})).unwrap();
    assert_eq!((count(&s), picked_objects(&s).len()), (3, 3), "a copy takes nothing away");
    let before = frames(&mut s);
    s.run("edit.cut", &json!({})).unwrap();
    assert_eq!(count(&s), 0);
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    assert_eq!(count(&s), 3);
    // As far from each other as they were.
    let after = frames(&mut s);
    let by = (after[0].x - before[0].x, after[0].y - before[0].y);
    assert!(before.iter().zip(&after).all(|(a, b)| near(a.x + by.0, b.x) && near(a.y + by.1, b.y) && near(a.w, b.w)), "{before:?} {after:?}");
}

#[test]
fn a_copied_text_box_brings_its_text() {
    let mut s = three();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("insert.textBox", &json!({"text": "Inside"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    for index in 0..4 {
        s.run("select.addObject", &json!({"index": index})).unwrap();
    }
    assert_eq!(picked_objects(&s).len(), 4);
    s.run("edit.copy", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    let boxes: Vec<u32> = super::super::select::all_objects(&s)
        .into_iter()
        .filter_map(|(_, o)| if let InlineObject::Shape { story, .. } = o { story } else { None })
        .collect();
    assert_eq!(boxes.len(), 2);
    assert_ne!(boxes[0], boxes[1]);
    assert!(boxes.iter().all(|id| s.doc.plain_text(StoryRef::Part(*id)).trim() == "Inside"));
}
