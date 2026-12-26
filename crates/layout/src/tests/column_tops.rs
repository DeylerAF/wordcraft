//! Text that goes on in the next column, or on the next page, goes around what stands at the very top there, as text that begins
//! there does: beside it, below it, or in the column after it where it leaves no room.

use super::{assert_contiguous, in_wrap_test_font, lay, rect_shape, shown_and_ranges};
use crate::{DocLayout, Placed, Rect, StoryRef, hit};
use wordcraft_doc::para::{Anchor, Float, InlineObject, ShapeKind, Wrap};
use wordcraft_doc::props::{LineSpacing, Rgb, TextFrame};
use wordcraft_doc::{Document, Paragraph, Path, Pos, para_block};

/// How high a line of these documents is, points. A column has room for 46 of them.
const LINE: f32 = 14.0;
/// Where the two columns of these documents start, and how wide they are.
const COLUMNS: [f32; 2] = [72.0, 324.0];
const WIDTH: f32 = 216.0;
const TOP: f32 = 72.0;

/// What stands in the way of the text.
#[derive(Clone, Copy, Debug)]
enum What {
    Shape(Wrap),
    /// A text frame that wraps the text as this says.
    Frame(&'static str),
}

impl What {
    /// Whether text goes only above and below it.
    fn alone(self) -> bool {
        matches!(self, What::Shape(Wrap::TopAndBottom) | What::Frame("notBeside"))
    }

    /// A paragraph with it at `r` on the page.
    fn at(self, r: Rect) -> Paragraph {
        match self {
            What::Shape(wrap) => {
                let float = Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Page, x: r.x, y: r.y, ..Default::default() };
                let mut p = paragraph("Anchor");
                p.insert_object(0, rect_shape(r.w, r.h, float), &Default::default()).unwrap();
                p
            }
            What::Frame(wrap) => {
                let mut p = paragraph("Framed");
                let (w, h) = (Some(r.w), Some(r.h));
                let (h_anchor, v_anchor, wrap) = ("page".into(), "page".into(), wrap.into());
                p.props.frame = Some(TextFrame { w, h, x: r.x, y: r.y, h_anchor, v_anchor, wrap, ..Default::default() });
                p
            }
        }
    }
}

const ALL: [What; 4] = [What::Shape(Wrap::Square), What::Shape(Wrap::TopAndBottom), What::Frame("around"), What::Frame("notBeside")];

fn paragraph(text: &str) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props.line_spacing = Some(LineSpacing::Exactly(LINE));
    (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
    p
}

fn words(n: usize) -> Paragraph {
    paragraph(&(0..n).map(|i| format!("word{i}")).collect::<Vec<_>>().join(" "))
}

fn doc(columns: u32, paragraphs: Vec<Paragraph>) -> Document {
    crate::test_fonts();
    let mut d = Document::new();
    in_wrap_test_font(&mut d);
    d.body = paragraphs.into_iter().map(para_block).collect();
    d.last_section.columns.count = columns;
    d
}

/// Where the lines of body paragraph `block` are on page `page` between the left edges `from` and `to`.
fn lines(l: &DocLayout, page: usize, block: usize, (from, to): (f32, f32)) -> Vec<Rect> {
    let of_story = hit::page_lines(&l.pages[page], StoryRef::Body);
    let here = of_story.iter().filter(|h| h.path == &Path::top(block) && h.left > from - 0.5 && h.left < to - 0.5);
    here.map(|h| Rect::new(h.left, h.top, h.right - h.left, h.bottom - h.top)).collect()
}

/// All the text of body paragraph `block` is there, once.
#[track_caller]
fn all_there(d: &Document, l: &DocLayout, block: usize) {
    let (_, ranges) = shown_and_ranges(l, block as u32);
    assert_contiguous(&ranges, d.para(StoryRef::Body, &Path::top(block)).map_or(0, Paragraph::len));
}

/// `lines` start at the top `TOP` and leave out `r`, `what` being there.
#[track_caller]
fn around(lines: &[Rect], r: Rect, what: What) {
    for line in lines {
        let beside = line.y + 0.1 < r.bottom() && line.bottom() - 0.1 > r.y;
        assert!(!beside || !what.alone(), "{what:?}: {line:?} is beside it at {r:?}");
        assert!(!beside || line.x > r.right() - 0.1 || line.right() < r.x + 0.1, "{what:?}: {line:?} runs over it at {r:?}");
    }
    let expected = if what.alone() && r.y < TOP + LINE { r.bottom() } else { TOP };
    let first = lines.first().unwrap_or_else(|| panic!("{what:?}: no line is there"));
    assert!((first.y - expected).abs() < 0.6, "{what:?}: the text goes on at {} and not at {expected}", first.y);
}

/// The lines of a paragraph that goes on in the next column ran over what was at its very top: the place where the paragraph is
/// broken and the top of the object were the same, and the rest was not broken again for it.
#[test]
fn a_paragraph_goes_on_around_what_is_at_the_top_of_the_next_column() {
    for what in ALL {
        for down in [0.0, 5.0, 20.0] {
            let r = Rect::new(COLUMNS[1], TOP + down, 100.0, 100.0);
            let d = doc(2, vec![what.at(r), words(700)]);
            let l = lay(&d);
            all_there(&d, &l, 1);
            around(&lines(&l, 0, 1, (COLUMNS[1], 612.0)), r, what);
            let first = lines(&l, 0, 1, (0.0, COLUMNS[1]));
            assert!(first.iter().all(|line| line.x < COLUMNS[0] + 0.1), "{what:?}: the first column is as it was");
            assert!(first.windows(2).all(|two| (two[1].y - two[0].bottom()).abs() < 0.1), "{what:?}: with a line below the other");
        }
    }
}

/// On the next page too, where what a later paragraph has there is known only when the page is laid out again.
#[test]
fn a_paragraph_goes_on_around_what_is_at_the_top_of_the_next_page() {
    for what in ALL {
        let r = Rect::new(COLUMNS[0], TOP, 200.0, 100.0);
        let d = doc(1, vec![words(700), what.at(r), paragraph("After")]);
        let l = lay(&d);
        all_there(&d, &l, 0);
        around(&lines(&l, 1, 0, (0.0, 612.0)), r, what);
    }
}

/// A shape with an outline that begins above the column, as high as the lines before: those are in another column, and stay.
#[test]
fn an_outline_above_the_next_column_does_not_move_the_lines_before() {
    let mut p = What::Shape(Wrap::Tight).at(Rect::new(COLUMNS[1] - 40.0, TOP - 30.0, 140.0, 140.0));
    let Some(InlineObject::Shape { kind, .. }) = p.objects.first_mut() else { panic!("a shape") };
    *kind = ShapeKind::Ellipse;
    let d = doc(2, vec![p, words(700)]);
    let l = lay(&d);
    all_there(&d, &l, 1);
    let (first, second) = (lines(&l, 0, 1, (0.0, COLUMNS[1] - 40.0)), lines(&l, 0, 1, (COLUMNS[1], 612.0)));
    assert!(first.iter().skip(8).all(|line| line.x < COLUMNS[0] + 0.1 && line.w > WIDTH * 0.6), "the first column: {first:?}");
    // The outline is widest at 112 and ends at 182.
    let at = |y: f32| second.iter().find(|line| line.y <= y && line.bottom() > y).unwrap_or_else(|| panic!("a line at {y}: {second:?}"));
    assert!(at(112.0).x > COLUMNS[1] + 95.0, "beside the outline where it is widest: {second:?}");
    assert!(at(TOP + 2.0).x > COLUMNS[1] + 60.0 && at(TOP + 2.0).x < at(112.0).x, "less at the top: {second:?}");
    assert!((at(200.0).x - COLUMNS[1]).abs() < 0.1, "and at the start of the column below it: {second:?}");
}

/// What fills a column sends the text to the next one, whether the paragraph goes on there or begins there. It ran over it, or
/// had a line below the column.
#[test]
fn the_text_leaves_a_column_that_is_full() {
    for what in ALL {
        let r = Rect::new(COLUMNS[1], TOP, WIDTH, 648.0);
        let fillers = (0..45).map(|i| paragraph(&format!("Line {i}")));
        for before in [Vec::new(), fillers.collect()] {
            let block = before.len() + 1;
            let first = std::iter::once(what.at(r)).chain(before);
            let d = doc(2, first.chain([words(700)]).collect());
            let l = lay(&d);
            all_there(&d, &l, block);
            let there = lines(&l, 0, block, (COLUMNS[1], 612.0));
            assert!(there.is_empty(), "{what:?}: nothing is over it: {there:?}");
            let on = lines(&l, 1, block, (0.0, COLUMNS[1]));
            assert!(on.first().is_some_and(|line| (line.y - TOP).abs() < 0.1), "{what:?}: the text goes on on the next page: {on:?}");
        }
    }
}

/// An object of the paragraph itself that fills the column goes with the text and does not send it on for ever.
#[test]
fn a_paragraph_with_an_object_that_fills_a_page_is_there_once() {
    for (at, wrap) in [(0, Wrap::TopAndBottom), (0, Wrap::Square), (3000, Wrap::TopAndBottom), (3000, Wrap::Square)] {
        for v_rel in [Anchor::Paragraph, Anchor::Page] {
            let mut p = words(1000);
            let y = if v_rel == Anchor::Page { TOP } else { 0.0 };
            let float = Float { wrap, h_rel: Anchor::Column, v_rel, x: 0.0, y, ..Default::default() };
            p.insert_object(at, rect_shape(468.0, 648.0, float), &Default::default()).unwrap();
            let d = doc(1, vec![p, paragraph("After")]);
            let l = lay(&d);
            all_there(&d, &l, 0);
            assert!(l.pages.len() <= 4, "{wrap:?} at {at} from {v_rel:?}: {} pages", l.pages.len());
            assert_eq!(l.caret(&Pos::body(1, 0)).map(|c| c.page), Some(l.pages.len() - 1), "{wrap:?} at {at} from {v_rel:?}");
        }
    }
}

/// The shading of a paragraph that goes on in the next column leaves out what is at the top there, and the lines before keep theirs
/// whole: what is beside the text in one column is not beside it in another.
#[test]
fn the_shading_of_a_paragraph_is_as_wide_as_its_lines_in_each_column() {
    let color = Rgb(200, 220, 240);
    let fills = |l: &DocLayout, from: f32, to: f32| -> Vec<Rect> {
        let of = |it: &Placed| match it {
            Placed::Fill { rect, color: c } if *c == color && rect.x > from - 0.5 && rect.x < to => Some(*rect),
            _ => None,
        };
        l.pages[0].items.iter().filter_map(of).collect()
    };
    for (what, outline) in [(ALL[0], false), (ALL[1], false), (ALL[2], false), (ALL[3], false), (What::Shape(Wrap::Tight), true)] {
        let r = if outline { Rect::new(COLUMNS[1], TOP - 40.0, 100.0, 140.0) } else { Rect::new(COLUMNS[1], TOP, 100.0, 100.0) };
        let mut at_top = what.at(r);
        if let (true, Some(InlineObject::Shape { kind, .. })) = (outline, at_top.objects.first_mut()) {
            *kind = ShapeKind::Ellipse;
        }
        let mut shaded = words(700);
        shaded.props.shading = Some(color);
        let l = lay(&doc(2, vec![at_top, shaded]));
        let before = fills(&l, COLUMNS[0], COLUMNS[1] - 1.0);
        let [before] = before.as_slice() else { panic!("{what:?}: one band in the first column: {before:?}") };
        let text = lines(&l, 0, 1, (0.0, COLUMNS[1]));
        assert!((before.x - COLUMNS[0]).abs() < 0.1 && (before.w - WIDTH).abs() < 0.1, "{what:?}: as wide as the column: {before:?}");
        assert!((before.bottom() - text.last().unwrap().bottom()).abs() < 0.1, "{what:?}: down to its last line: {before:?}");
        let after = fills(&l, COLUMNS[1], 612.0);
        assert!(!after.is_empty());
        for fill in &after {
            let covers = !outline && fill.inset(0.1, 0.1, 0.1, 0.1).intersects(&r);
            assert!(!covers, "{what:?}: {fill:?} is over what is at the top");
        }
        for line in lines(&l, 0, 1, (COLUMNS[1], 612.0)) {
            // An outline takes a little more or less of a line than of its shading, which is as high as the line.
            let near = if outline { 1.0 } else { 0.1 };
            let behind = |fill: &Rect| fill.y < line.y + 0.1 && fill.bottom() > line.bottom() - 0.1 && (fill.x - line.x).abs() < near;
            assert!(after.iter().any(behind), "{what:?}: {line:?} has its shading: {after:?}");
        }
    }
}
