//! What is written in text boxes, in the files that have no place for a box.

use std::sync::Arc;

use wordcraft_doc::para::{Float, GroupChild, InlineObject, ShapeKind};
use wordcraft_doc::{Block, CharProps, Document, Paragraph, PartKind, Table, para_block};

use crate::export;

fn words(text: &str) -> Paragraph {
    Paragraph::with_text(text, CharProps::default())
}

fn shape(story: Option<u32>, float: Float) -> InlineObject {
    InlineObject::Shape {
        kind: ShapeKind::Rectangle,
        w: 100.0,
        h: 40.0,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        float,
        story,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

/// `text` with `object` in the middle of it.
fn around(object: InlineObject, text: &str, look: &CharProps) -> Paragraph {
    let mut p = words(text);
    p.insert_object(text.len() / 2, object, look).unwrap();
    p
}

fn text_box(doc: &mut Document, blocks: Vec<Paragraph>) -> u32 {
    doc.add_part(PartKind::TextBox, blocks.into_iter().map(para_block).collect())
}

/// How often each of `all` is in the file, and whether they come in this order.
fn said(doc: &Document, ext: &str, all: &[&str]) -> (Vec<usize>, bool) {
    let file = String::from_utf8(export(ext, doc).unwrap().unwrap()).unwrap();
    let places: Vec<_> = all.iter().filter_map(|word| file.find(word)).collect();
    (all.iter().map(|word| file.matches(word).count()).collect(), places.is_sorted())
}

const WITHOUT_BOXES: [&str; 4] = ["txt", "md", "html", "tex"];

#[test]
fn the_text_of_boxes_follows_the_paragraph_they_are_at() {
    let mut doc = Document::new();
    let plain = CharProps::default();
    let inner = text_box(&mut doc, vec![words("InsideTheBox")]);
    let outer = text_box(&mut doc, vec![words("FirstLine"), around(shape(Some(inner), Float::default()), "SecondLine", &plain), words("ThirdLine")]);
    let member = text_box(&mut doc, vec![words("InTheGroup")]);
    let group = InlineObject::Group {
        w: 100.0,
        h: 100.0,
        float: Float::default(),
        ch_w: 100.0,
        ch_h: 100.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj: shape(Some(member), Float::default()) }],
        canvas: None,
    };
    let in_cell = text_box(&mut doc, vec![words("InTheCell")]);
    let mut table = Table::new(1, 2, 200.0);
    table.rows[0].cells[0].blocks = vec![para_block(around(shape(Some(in_cell), Float::default()), "CellText", &plain))];
    table.rows[0].cells[1].blocks = vec![para_block(words("NextCell"))];
    doc.body = vec![
        para_block(around(shape(Some(outer), Float::default()), "Anchor", &plain)),
        para_block(around(group, "Second", &plain)),
        Arc::new(Block::Table(table)),
        para_block(words("TheEnd")),
    ];
    let order =
        ["Anchor", "FirstLine", "SecondLine", "InsideTheBox", "ThirdLine", "Second", "InTheGroup", "CellText", "InTheCell", "NextCell", "TheEnd"];
    let times: Vec<_> = order.iter().map(|word| order.iter().filter(|other| other.contains(word)).count()).collect();
    for ext in WITHOUT_BOXES {
        let (found, _) = said(&doc, ext, &order);
        assert_eq!(found, times, "{ext}");
        // («Second» is the beginning of another one.)
        let alone: Vec<_> = order.into_iter().filter(|word| *word != "Second").collect();
        assert!(said(&doc, ext, &alone).1, "{ext}");
    }
}

#[test]
fn a_box_that_is_not_seen_says_nothing() {
    let hidden = Float { hidden: true, ..Float::default() };
    let deleted = CharProps { del: Some(0), ..CharProps::default() };
    let unseen = CharProps { hidden: Some(true), ..CharProps::default() };
    let plain = CharProps::default();
    for (float, look, times) in [(Float::default(), &plain, 1), (hidden, &plain, 0), (Float::default(), &deleted, 0), (Float::default(), &unseen, 0)]
    {
        let mut doc = Document::new();
        let id = text_box(&mut doc, vec![words("InTheBox")]);
        doc.body = vec![para_block(around(shape(Some(id), float), "Anchor", look))];
        for ext in WITHOUT_BOXES {
            assert_eq!(said(&doc, ext, &["Anchor", "InTheBox"]).0, [1, times], "{ext}, {look:?}");
        }
    }
}

/// A box that is in itself, which only a broken file has, ends.
#[test]
fn a_box_in_itself_is_written_once() {
    let mut doc = Document::new();
    let id = text_box(&mut doc, vec![words("")]);
    let blocks = vec![para_block(around(shape(Some(id), Float::default()), "InTheBox", &CharProps::default()))];
    doc.parts.get_mut(&id).unwrap().blocks = blocks;
    doc.body = vec![para_block(around(shape(Some(id), Float::default()), "Anchor", &CharProps::default()))];
    for ext in WITHOUT_BOXES {
        assert_eq!(said(&doc, ext, &["Anchor", "InTheBox"]), (vec![1, 1], true), "{ext}");
    }
}
