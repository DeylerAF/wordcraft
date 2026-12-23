//! A floating object of a header, a footer or a text box is drawn over all of its text, as one of
//! the page is (#5534): the background of the paragraphs after its anchor covered it. The objects
//! over the text, and those behind it, go in their stacking order whatever paragraph they are
//! anchored to.

use super::{lay, rect_shape};
use crate::{Placed, StoryRef};
use wordcraft_doc::para::{Anchor, Float, InlineObject, Wrap};
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, Document, Paragraph, PartKind, Path, para_block};

fn float(wrap: Wrap, z: u32) -> Float {
    Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 200.0, z, ..Default::default() }
}

/// Three shaded paragraphs, an object of its own in each: over the text, behind it, and over it
/// but lower than the first.
fn blocks() -> Vec<std::sync::Arc<Block>> {
    let objects = [(50.0, float(Wrap::InFrontOfText, 9)), (60.0, float(Wrap::BehindText, 5)), (70.0, float(Wrap::Square, 2))];
    let of = |(w, float): (f32, Float)| {
        let mut p = Paragraph::with_text("text", Default::default());
        p.props.shading = Some(Rgb(200, 220, 240));
        p.insert_object(0, rect_shape(w, 90.0, float), &Default::default()).unwrap();
        para_block(p)
    };
    objects.into_iter().map(of).collect()
}

/// What is drawn, in order: the widths of the shapes, and 0 for text and backgrounds.
fn drawn(items: &[Placed]) -> Vec<i32> {
    let mut out: Vec<i32> = items
        .iter()
        .filter_map(|item| match item {
            Placed::Shape { rect, .. } => Some(rect.w.round() as i32),
            Placed::Lines { .. } | Placed::Fill { .. } => Some(0),
            _ => None,
        })
        .collect();
    out.dedup();
    out
}

#[test]
fn the_objects_of_a_header_are_over_all_of_its_text() {
    crate::test_fonts();
    let mut d = Document::from_text("body");
    let (head, foot) = (d.add_part(PartKind::Header, blocks()), d.add_part(PartKind::Footer, blocks()));
    d.last_section.headers.default = Some(head);
    d.last_section.footers.default = Some(foot);
    let l = lay(&d);
    assert_eq!(drawn(&l.pages[0].header), [60, 0, 70, 50]);
    assert_eq!(drawn(&l.pages[0].footer), [60, 0, 70, 50]);
}

#[test]
fn the_objects_of_a_text_box_are_over_all_of_its_text() {
    crate::test_fonts();
    let mut d = Document::from_text("body");
    let id = d.add_part(PartKind::TextBox, blocks());
    let mut shape = rect_shape(400.0, 400.0, float(Wrap::Square, 1));
    if let InlineObject::Shape { story, .. } = &mut shape {
        *story = Some(id);
    }
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(0, shape, &Default::default()).unwrap();
    let items = &lay(&d).pages[0].items;
    let at = items.iter().position(|i| matches!(i, Placed::Shape { rect, .. } if rect.w > 300.0)).unwrap();
    assert_eq!(drawn(&items[at + 1..]), [60, 0, 70, 50]);
}
