//! What is cut off at an edge: the text of a frame, the letters of a drop cap, the text of a table cell. Word doesn't draw what of
//! them is outside, where they are higher than their line, or further left or right than their paragraph's own place.

use super::{in_wrap_test_font, lay};
use crate::{Arc, DocLayout, Rect, display};
use display::Draw;
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::props::{DropCapLetter, HeightRule, LineSpacing, ParaProps, TextFrame};
use wordcraft_doc::section::Columns;
use wordcraft_doc::{Block, CharProps, Document, Paragraph, Table, para_block};

fn paragraph(text: &str, size: f32, set: impl Fn(&mut ParaProps)) -> Paragraph {
    let mut p = Paragraph::with_text(text, CharProps { size: Some(size), ..Default::default() });
    p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
    (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
    set(&mut p.props);
    p
}

fn document(blocks: Vec<Arc<Block>>) -> Document {
    crate::test_fonts();
    let mut d = Document::new();
    in_wrap_test_font(&mut d);
    d.body = blocks;
    d
}

/// Every piece of text on page `page`, with the area it is cut off at (the innermost).
fn texts(d: &Document, l: &DocLayout, page: usize) -> Vec<(String, Option<Rect>)> {
    fn walk(draws: &[Draw], cut: Option<Rect>, out: &mut Vec<(String, Option<Rect>)>) {
        for draw in draws {
            match draw {
                Draw::Clip { rect, items } => walk(items, Some(*rect), out),
                Draw::Glyphs { text, .. } => out.push((text.trim_end().to_string(), cut)),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&display::page_display(d, &l.pages[page], &display::DisplayOptions::default()), None, &mut out);
    out
}

#[track_caller]
fn cut_of(texts: &[(String, Option<Rect>)], name: &str) -> Option<Rect> {
    texts.iter().find(|(text, _)| text.starts_with(name)).unwrap_or_else(|| panic!("{name} is not drawn: {texts:?}")).1
}

#[track_caller]
fn same(a: Rect, b: Rect) {
    let near = |a: f32, b: f32| (a - b).abs() < 0.06;
    assert!(near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h), "{a:?} should be {b:?}");
}

/// A frame cuts its text off at its top and its bottom, and at the sides where the text beside it begins.
#[test]
fn a_frame_cuts_its_text_off() {
    let frame = |h: Option<f32>, h_space: f32| TextFrame {
        w: Some(150.0),
        h,
        h_exact: h.is_some(),
        h_anchor: "text".into(),
        v_anchor: "text".into(),
        wrap: "around".into(),
        h_space,
        v_space: 10.0,
        ..Default::default()
    };
    for (h, h_space, high, second) in
        [(None, 0.0, 40.0, true), (None, 9.0, 40.0, true), (Some(30.0), 9.0, 30.0, true), (Some(20.0), 9.0, 20.0, false)]
    {
        let framed = |text: &str| para_block(paragraph(text, 48.0, |p| p.frame = Some(frame(h, h_space))));
        let d = document(vec![framed("HT"), framed("Second"), para_block(paragraph("Beside", 11.0, |_| {}))]);
        let l = lay(&d);
        let texts = texts(&d, &l, 0);
        let edges = Rect::new(l.pages[0].body.x - h_space, l.pages[0].body.y, 150.0 + 2.0 * h_space, high);
        same(cut_of(&texts, "HT").unwrap(), edges);
        // A line that begins inside a frame of an exact height is there, as far as the frame goes.
        assert_eq!(texts.iter().any(|(text, _)| text == "Second"), second, "{h:?}: {texts:?}");
        if second {
            same(cut_of(&texts, "Second").unwrap(), edges);
        }
        assert_eq!(cut_of(&texts, "Beside"), None);
    }
}

/// The letters of a drop cap end at the top of the text beside them, where an accent may be, and not at the bottom.
#[test]
fn a_drop_cap_is_cut_off_above_its_lines() {
    let own = DropCapLetter { letters: 1, size: 57.5, line: 59.5, raise: 0.0, others: Vec::new() };
    for (own, distance) in [(Some(own), 0.0), (None, 6.0)] {
        let words = format!("É{}", "l texto sigue junto a la letra. ".repeat(12));
        let p = paragraph(&words, 11.0, |p| (p.drop_cap, p.drop_cap_letter, p.drop_cap_distance) = (Some(3), own.clone(), Some(distance)));
        let d = document(vec![para_block(p)]);
        let l = lay(&d);
        let texts = texts(&d, &l, 0);
        let cut = cut_of(&texts, "É").expect("the letter is cut off");
        let body = l.pages[0].body;
        let width =
            l.pages[0].items.iter().find_map(|it| if let crate::Placed::Lines { para, .. } = it { Some(para.drop_cap_w) } else { None }).unwrap();
        same(Rect { h: 0.0, ..cut }, Rect::new(body.x - distance, body.y, width + 2.0 * distance, 0.0));
        assert!(cut.h > 1000.0, "not below: {cut:?}");
        assert_eq!(cut_of(&texts, "l texto"), None);
    }
}

fn table(cells: Vec<Vec<Paragraph>>) -> Table {
    let mut t = Table::new(1, cells.len(), 100.0 * cells.len() as f32);
    (t.props.fixed, t.props.cell_margins) = (true, Some([10.0, 5.0, 10.0, 5.0]));
    for (cell, paragraphs) in t.rows[0].cells.iter_mut().zip(cells) {
        cell.blocks = paragraphs.into_iter().map(para_block).collect();
    }
    t
}

/// A cell cuts off what is higher or lower than its text's place, and what is further left or right than the cell. What stays
/// inside is drawn as it is.
#[test]
fn a_cell_cuts_its_text_off() {
    let plain = |text: &str| paragraph(text, 11.0, |_| {});
    let d = document(vec![
        Arc::new(Block::Table(table(vec![
            vec![paragraph("HT", 48.0, |_| {}), plain("under it")],
            vec![paragraph("Left", 11.0, |p| p.indent_left = Some(-6.0)), paragraph("Edge", 11.0, |p| p.indent_left = Some(-4.0))],
            // The letters of the last line reach below it, those of the line before don't leave the cell.
            vec![plain("one"), paragraph("jg", 24.0, |_| {}), paragraph("jj", 24.0, |_| {})],
        ]))),
        para_block(plain("After")),
    ]);
    let l = lay(&d);
    let texts = texts(&d, &l, 0);
    let cell = |k: usize| super::cell_rect(&l, 0, 0, k).unwrap();
    let area = |k: usize| cell(k).inset(0.0, 10.0, 0.0, 10.0);
    for (name, k) in [("HT", 0), ("Left", 1), ("jj", 2)] {
        same(cut_of(&texts, name).unwrap_or_else(|| panic!("{name} is not cut off")), area(k));
    }
    for name in ["under it", "Edge", "one", "jg", "After"] {
        assert_eq!(cut_of(&texts, name), None, "{name}");
    }
}

/// A picture wider than its cell ends where the cell does.
#[test]
fn a_cell_cuts_a_wide_picture_off() {
    let mut d = document(Vec::new());
    let media = d.add_media(vec![0u8; 8], "png");
    let picture = |w: f32| {
        let mut p = paragraph("", 11.0, |p| p.line_spacing = None);
        let image = InlineObject::Image {
            media: media.clone(),
            w,
            h: 30.0,
            crop: [0.0; 4],
            alt: String::new(),
            float: Default::default(),
            ole: None,
            fx: Default::default(),
        };
        p.insert_object(0, image, &Default::default()).unwrap();
        p
    };
    d.body = vec![Arc::new(Block::Table(table(vec![vec![picture(200.0)], vec![picture(80.0)]])))];
    let l = lay(&d);
    let draws = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
    let cuts: Vec<Rect> = draws.iter().filter_map(|draw| if let Draw::Clip { rect, .. } = draw { Some(*rect) } else { None }).collect();
    let [cut] = cuts[..] else { panic!("one picture is cut off: {cuts:?}") };
    same(cut, super::cell_rect(&l, 0, 0, 0).unwrap().inset(0.0, 10.0, 0.0, 10.0));
}

/// A heading row of an exact height is on a page once for each column the table goes on in: each has its text.
#[test]
fn a_heading_row_repeated_on_a_page_is_cut_off_where_it_is() {
    let mut t = table(vec![vec![paragraph("Heading", 11.0, |_| {}), paragraph("more", 11.0, |_| {}), paragraph("and more", 11.0, |_| {})]]);
    t.rows[0].props = wordcraft_doc::props::RowProps { header: true, height: Some(36.0), height_rule: HeightRule::Exact, ..Default::default() };
    let row = table(vec![vec![paragraph("Row", 11.0, |_| {})]]).rows.remove(0);
    t.rows.extend(std::iter::repeat_n(row, 30));
    let mut d = document(vec![Arc::new(Block::Table(t))]);
    d.last_section.columns = Columns { count: 2, ..d.last_section.columns.clone() };
    let l = lay(&d);
    let cuts: Vec<Rect> = texts(&d, &l, 0).into_iter().filter(|(text, _)| text == "Heading").filter_map(|(_, cut)| cut).collect();
    let [left, right] = cuts[..] else { panic!("a heading in each column, cut off: {cuts:?}") };
    assert!((left.y - right.y).abs() < 0.01 && right.x > left.right(), "{left:?} {right:?}");
}
