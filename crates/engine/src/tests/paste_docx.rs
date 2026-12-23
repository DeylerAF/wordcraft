//! A copy goes to another window of the program as a Word file: HTML and RTF have no shapes, charts or fields to fill in.

use serde_json::json;
use wordcraft_doc::{Block, Document, InlineObject, Pos, StoryRef};

use super::run;
use crate::cmd::insert::base64_encode;
use crate::cmd::paste::copied_docx;
use crate::{Selection, Session};

/// Another window with `text`, once the copy of `s` is pasted at `at` of its first paragraph.
fn pasted(s: &Session, text: &str, at: usize) -> Session {
    let mut other = Session::new(Document::from_text(text));
    other.set_selection(Selection::caret(Pos::body(0, at)));
    paste(s, &mut other);
    other
}

fn paste(from: &Session, to: &mut Session) {
    let file = base64_encode(&copied_docx(from).unwrap());
    run(to, "edit.paste", json!({"docx": file, "text": "not this", "html": "<p>nor this</p>"}));
}

fn select(s: &mut Session, from: Pos, to: Pos) {
    s.set_selection(Selection { anchor: from, focus: to });
}

fn kinds(s: &Session) -> Vec<&'static str> {
    let paths = s.doc.para_paths(StoryRef::Body);
    let objects = paths.iter().filter_map(|path| s.doc.para(StoryRef::Body, path)).flat_map(|p| p.objects.iter());
    objects
        .map(|object| match object {
            InlineObject::Shape { story, .. } => {
                if story.is_some() {
                    "shape with text"
                } else {
                    "shape"
                }
            }
            InlineObject::Graphic { .. } => "graphic",
            InlineObject::Equation { .. } => "equation",
            _ => "other",
        })
        .collect()
}

#[test]
fn some_words_join_the_paragraph_they_are_pasted_in() {
    let mut s = Session::new(Document::from_text("one two three"));
    select(&mut s, Pos::body(0, 4), Pos::body(0, 7));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copy", json!({}));
    let mut other = pasted(&s, "ab", 1);
    assert_eq!(other.doc.plain_text(StoryRef::Body), "atwob");
    let bold = |at: usize| other.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(at).bold;
    assert_eq!((bold(0), bold(1), bold(4)), (None, Some(true), None));
    run(&mut other, "edit.undo", json!({}));
    assert_eq!(other.doc.plain_text(StoryRef::Body), "ab");
}

#[test]
fn paragraphs_keep_their_styles_and_their_lists() {
    let mut s = Session::new(Document::from_text("Title\nfirst\nsecond\nrest"));
    s.set_selection(Selection::caret(Pos::body(0, 1)));
    run(&mut s, "styles.apply", json!({"style": "Heading 1"}));
    select(&mut s, Pos::body(1, 0), Pos::body(2, 6));
    run(&mut s, "para.numbering", json!({}));
    select(&mut s, Pos::body(0, 0), Pos::body(3, 0));
    run(&mut s, "edit.copy", json!({}));
    let other = pasted(&s, "", 0);
    assert_eq!(other.doc.plain_text(StoryRef::Body), "Title\nfirst\nsecond\n");
    let props = |at: usize| other.doc.para_at(&Pos::body(at, 0)).unwrap().props.clone();
    assert_eq!(props(0).style.as_deref(), Some("Heading1"));
    let (first, second) = (props(1).numbering.unwrap(), props(2).numbering.unwrap());
    assert_eq!(first.num, second.num);
    assert!(other.doc.numbering.nums.iter().any(|num| num.id == first.num), "its list came too");
}

#[test]
fn a_table_and_some_of_its_cells_come_without_a_line_after_them() {
    let mut s = Session::new(Document::from_text(""));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let cell = |row: u32, col: u32| {
        s.doc
            .table(StoryRef::Body, &wordcraft_doc::Path(vec![0]))
            .map(|_| Pos::new(StoryRef::Body, wordcraft_doc::Path(vec![0, row, col, 0]), 0))
            .unwrap()
    };
    let places = [cell(0, 0), cell(0, 1), cell(1, 0), cell(1, 1)];
    for (place, word) in places.iter().zip(["a", "b", "c", "d"]) {
        s.set_selection(Selection::caret(place.clone()));
        run(&mut s, "text.insert", json!({"text": word}));
    }
    run(&mut s, "table.selectTable", json!({}));
    run(&mut s, "edit.copy", json!({}));
    // The same as a paste in the window it was copied in, before the text and after it.
    for at in [0, 5] {
        let blocks = |s: &Session| -> Vec<bool> { s.doc.body.iter().map(|block| matches!(**block, Block::Table(_))).collect() };
        let mut own = Session::new(Document::from_text("after"));
        own.clipboard.clone_from(&s.clipboard);
        own.set_selection(Selection::caret(Pos::body(0, at)));
        run(&mut own, "edit.paste", json!({}));
        let other = pasted(&s, "after", at);
        assert_eq!((blocks(&other), other.doc.plain_text(StoryRef::Body)), (blocks(&own), own.doc.plain_text(StoryRef::Body)), "{at}");
        assert_eq!(blocks(&other).iter().filter(|table| **table).count(), 1);
    }
    // over the cells of another table
    let mut third = Session::new(Document::from_text(""));
    run(&mut third, "insert.table", json!({"rows": 3, "cols": 3}));
    third.set_selection(Selection::caret(places[0].clone()));
    paste(&s, &mut third);
    let tables = third.doc.body.iter().filter(|block| matches!(***block, Block::Table(_))).count();
    assert_eq!(tables, 1, "its rows go in the table there is");
    assert!(third.doc.plain_text(StoryRef::Body).contains('d'));
}

#[test]
fn shapes_charts_and_equations_come_too() {
    let mut s = Session::new(Document::from_text("text"));
    s.set_selection(Selection::caret(Pos::body(0, 4)));
    run(&mut s, "insert.shape", json!({"kind": "star5", "width": 60, "height": 60}));
    run(&mut s, "shape.addText", json!({}));
    run(&mut s, "text.insert", json!({"text": "inside"}));
    let end = s.doc.end_of(StoryRef::Body);
    s.set_selection(Selection::caret(end));
    run(&mut s, "insert.chart", json!({"type": "column"}));
    let end = s.doc.end_of(StoryRef::Body);
    s.set_selection(Selection::caret(end));
    run(&mut s, "insert.equation", json!({"text": "x^2"}));
    let before = kinds(&s);
    assert_eq!(before.len(), 3, "{before:?}");
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    let other = pasted(&s, "", 0);
    assert_eq!(kinds(&other), before);
    let story = other.doc.parts.iter().find(|(_, part)| part.kind == wordcraft_doc::PartKind::TextBox).map(|(id, _)| StoryRef::Part(*id)).unwrap();
    assert_eq!(other.doc.plain_text(story).trim(), "inside");
}

#[test]
fn what_is_no_word_file_is_refused_and_changes_nothing() {
    let mut s = Session::new(Document::from_text("text"));
    for file in ["", "not base64!", &base64_encode(b"PK no file"), &base64_encode(b"plain words")] {
        let before = s.doc.plain_text(StoryRef::Body);
        assert!(s.run("edit.paste", &json!({"docx": file, "text": "words"})).is_err(), "{file}");
        assert_eq!(s.doc.plain_text(StoryRef::Body), before);
    }
}
