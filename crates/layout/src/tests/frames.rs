//! Text frames (`w:framePr`). Paragraphs one after another in the same frame are one text, in a box of its own: it stands at its
//! place on the page, or with the paragraph after it, and the text beside it goes around it as the frame says.
//!
//! What these tests expect is what Word draws of synthetic files with the same frames (Arial 10 pt, a frame 150 pt wide between
//! two paragraphs of several lines).

use super::{footnote, in_wrap_test_font, lay, rect_shape, shown_and_ranges, text_box_at};
use crate::{Arc, DocLayout, Placed, Rect, StoryRef, hit, layout};
use wordcraft_doc::para::{Anchor, Float, InlineObject, Wrap};
use wordcraft_doc::props::{Align, Border, Borders, FrameCap, LineSpacing, NumRef, TextFrame};
use wordcraft_doc::section::{Columns, SectionStart};
use wordcraft_doc::{Block, Document, Paragraph, PartKind, Path, Pos, Table, para_block};

/// How high a line of these documents is, points.
const LINE: f32 = 14.0;
/// How far the frames of these documents keep the text beside them.
const GAP: f32 = 9.0;

/// A paragraph over several lines, beginning with `name`.
fn long(name: &str) -> String {
    format!("{name} {}", "the quick brown fox jumps over the lazy dog while the wizards of the north write down every word. ".repeat(5).trim_end())
}

/// A document with a paragraph for each text, those with a frame in it: lines [`LINE`] high with no space between paragraphs.
fn doc(paragraphs: &[(&str, Option<&TextFrame>)]) -> Document {
    crate::test_fonts();
    let mut d = Document::new();
    in_wrap_test_font(&mut d);
    Arc::make_mut(&mut d.styles).default_chr.size = Some(11.0);
    d.body = paragraphs.iter().map(|(text, frame)| para_block(paragraph(text, *frame))).collect();
    d
}

fn paragraph(text: &str, frame: Option<&TextFrame>) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props.line_spacing = Some(LineSpacing::Exactly(LINE));
    (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
    p.props.frame = frame.cloned();
    p
}

/// A frame 150 pt wide with the paragraph after it, at the start of its lines.
fn beside_text() -> TextFrame {
    TextFrame { w: Some(150.0), h_anchor: "text".into(), v_anchor: "text".into(), wrap: "around".into(), h_space: GAP, ..Default::default() }
}

/// A frame 150 pt wide at (`x`, `y`) on the page.
fn on_page(x: f32, y: f32) -> TextFrame {
    TextFrame { x, y, h_anchor: "page".into(), v_anchor: "page".into(), ..beside_text() }
}

/// Where the lines of the body paragraph `block` are on page `page`, each as wide as its text.
fn lines(l: &DocLayout, page: usize, block: usize) -> Vec<Rect> {
    let of_story = hit::page_lines(&l.pages[page], StoryRef::Body);
    let of_block = of_story.iter().filter(|h| h.path == &Path::top(block));
    of_block.map(|h| Rect::new(h.left, h.top, h.right - h.left, h.bottom - h.top)).collect()
}

fn first(l: &DocLayout, block: usize) -> Rect {
    let page = l.caret(&Pos::body(block, 0)).unwrap_or_else(|| panic!("paragraph {block} is not laid out")).page;
    *lines(l, page, block).first().unwrap()
}

#[track_caller]
fn near(value: f32, expected: f32, what: &str) {
    assert!((value - expected).abs() < 0.6, "{what}: {value} should be {expected}");
}

/// No line of the paragraph `block` is on a line of the paragraphs `others`.
#[track_caller]
fn apart(l: &DocLayout, block: usize, others: &[usize]) {
    for page in 0..l.pages.len() {
        for a in lines(l, page, block) {
            for b in others.iter().flat_map(|o| lines(l, page, *o)) {
                assert!(!a.inset(0.1, 0.1, 0.1, 0.1).intersects(&b), "a line of paragraph {block} at {a:?} is on one at {b:?}");
            }
        }
    }
}

/// Two paragraphs in a frame are one below the other wherever the frame is: on the page, with the text or in a header. They were
/// drawn at the same place, one over the other.
#[test]
fn paragraphs_in_one_frame_are_one_text() {
    for frame in [on_page(300.0, 200.0), beside_text(), TextFrame { x: 100.0, ..beside_text() }] {
        let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
        let (a, b) = (first(&l, 1), first(&l, 2));
        near(b.y, a.y + LINE, "the second paragraph is below the first");
        near(b.x, a.x, "both start at the frame's edge");
        apart(&l, 3, &[1, 2]);
        apart(&l, 0, &[1, 2]);
    }
    let frame = on_page(300.0, 20.0);
    let mut d = doc(&[("Body", None)]);
    let blocks =
        vec![para_block(paragraph("First", Some(&frame))), para_block(paragraph("Second", Some(&frame))), para_block(paragraph("Text", None))];
    let id = d.add_part(PartKind::Header, blocks);
    d.last_section.headers.default = Some(id);
    let l = lay(&d);
    let header = hit::page_lines(&l.pages[0], StoryRef::Part(id));
    let at = |i: usize| header.iter().find(|h| h.path == &Path::top(i)).map(|h| (h.left, h.top)).unwrap();
    near(at(0).0, 300.0, "the frame's x in a header");
    near(at(0).1, 20.0, "the frame's y in a header");
    near(at(1).1, 20.0 + LINE, "the second paragraph is below the first in a header");
    near(at(1).0, 300.0, "both start at the frame's edge in a header");
}

/// A frame anchored to the text stands at the top of the paragraph after it, whose lines go around it. It took lines of its own
/// in the text.
#[test]
fn the_text_goes_around_the_frame_before_it() {
    let frame = beside_text();
    let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
    let before = *lines(&l, 0, 0).last().unwrap();
    near(first(&l, 1).y, before.bottom(), "the frame is below the paragraph before it");
    let after = lines(&l, 0, 3);
    near(after[0].y, before.bottom(), "the text starts beside the frame");
    near(after[0].x, before.x + 150.0 + GAP, "beside the frame the text keeps its distance");
    near(after[1].x, before.x + 150.0 + GAP, "the second line is beside the frame too");
    near(after[2].x, before.x, "below the frame the text has the whole line");
    near(after[2].y, first(&l, 2).bottom(), "below the frame the text goes on at once");
}

/// Its wrap mode says what the text beside a frame does: `none` runs under it, `notBeside` leaves it lines of its own. On the
/// right, the text is on its left.
#[test]
fn a_frame_says_how_the_text_goes_around_it() {
    let laid = |frame: &TextFrame| lay(&doc(&[("Before", None), ("Framed", Some(frame)), (&long("After"), None)]));
    let edge = 72.0;
    let l = laid(&TextFrame { wrap: "none".into(), x: 200.0, ..beside_text() });
    let (framed, after) = (first(&l, 1), lines(&l, 0, 2));
    near(framed.x, edge + 200.0, "none: the frame is at its x");
    near(framed.y, after[0].y, "none: at the top of its paragraph");
    assert!(after[0].x < framed.x && after[0].right() > framed.right(), "none: the text runs under it: {after:?}");

    let l = laid(&TextFrame { wrap: "notBeside".into(), x: 200.0, ..beside_text() });
    let (framed, after) = (first(&l, 1), lines(&l, 0, 2));
    near(framed.y, first(&l, 0).bottom(), "notBeside: the frame is below the paragraph before it");
    near(after[0].y, framed.bottom(), "notBeside: the text is below the frame");
    near(after[0].x, edge, "notBeside: the text has the whole line");

    let l = laid(&TextFrame { x_align: Some("right".into()), ..beside_text() });
    let (framed, after) = (first(&l, 1), lines(&l, 0, 2));
    near(framed.x, 540.0 - 150.0, "right: the frame ends at the margin");
    near(after[0].y, framed.y, "right: the text is beside it");
    near(after[0].x, edge, "right: the text starts at the margin");
    assert!(after[0].right() <= framed.x - GAP + 0.5, "right: the text keeps its distance: {after:?}");
}

/// A frame without a width is as wide as its text when that is one line, wherever it is aligned. With more than a line of it, or
/// with a second paragraph, it is as wide as the column, and the text goes on below it.
#[test]
fn a_frame_without_a_width_is_as_wide_as_its_one_line() {
    let frame = TextFrame { w: None, ..beside_text() };
    let right = TextFrame { x_align: Some("right".into()), ..frame.clone() };
    let l = lay(&doc(&[("One line", Some(&right)), (&long("After"), None)]));
    near(first(&l, 0).right(), 540.0, "the line ends at the margin");
    near(lines(&l, 0, 1)[0].y, first(&l, 0).y, "the text is beside it");
    let l = lay(&doc(&[("One line", Some(&frame)), (&long("After"), None)]));
    near(lines(&l, 0, 1)[0].x, first(&l, 0).right() + GAP, "at its distance from the line");

    let two = [("One", Some(&right)), ("Two", Some(&right))];
    let with_empty = [("One", Some(&right)), ("", Some(&right))];
    let text = long("Framed");
    let long_one = [(text.as_str(), Some(&right))];
    for framed in [&two[..], &with_empty, &long_one] {
        let after = long("After");
        let all: Vec<(&str, Option<&TextFrame>)> = framed.iter().copied().chain([(after.as_str(), None)]).collect();
        let l = lay(&doc(&all));
        near(first(&l, 0).x, 72.0, "the frame begins at the column's edge");
        let last = (0..framed.len()).flat_map(|block| lines(&l, 0, block)).map(|r| r.bottom()).fold(0.0, f32::max);
        near(first(&l, framed.len()).y, last, "the text is below it");
        near(first(&l, framed.len()).x, 72.0, "and has the whole line");
    }
}

/// The space before a frame's first paragraph is inside it, and so are the larger of the spaces between two of its paragraphs and
/// the one after the last.
#[test]
fn the_spaces_of_a_frames_paragraphs_are_inside_it() {
    let frame = beside_text();
    let mut d = doc(&[("Before", None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
    for block in [1, 2] {
        let p = d.para_mut(StoryRef::Body, &Path::top(block)).unwrap();
        (p.props.space_before, p.props.space_after) = (Some(10.0), Some(20.0));
    }
    let l = lay(&d);
    let after = lines(&l, 0, 3);
    let top = after[0].y;
    near(first(&l, 1).y, top + 10.0, "the space before the first paragraph");
    near(first(&l, 2).y, top + 10.0 + LINE + 20.0, "the larger space between the paragraphs");
    let bottom = top + 10.0 + LINE + 20.0 + LINE + 20.0;
    let below = after.iter().find(|r| r.x < 73.0).expect("the text goes on below the frame");
    assert!(below.y >= bottom - 0.5 && below.y < bottom + LINE, "the text goes on below the frame, which ends at {bottom}: {below:?}");
}

/// A frame is as high as it says when its text is not higher, or when it says that it is exactly so high: the lines that begin below
/// it are left out then.
#[test]
fn a_frame_of_an_exact_height_shows_what_fits() {
    let beside = |l: &DocLayout| lines(l, 0, 2).iter().filter(|r| r.x > 100.0).count();
    for (h, exact, shown, around) in
        [(60.0, false, 1, 5), (10.0, false, 1, 2), (10.0, true, 0, 1), (20.0, true, 1, 2), (28.0, true, 1, 2), (5.0, true, 0, 1)]
    {
        let frame = TextFrame { h: Some(h), h_exact: exact, ..beside_text() };
        let l = lay(&doc(&[("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
        assert_eq!(lines(&l, 0, 0).len(), 1, "{h} {exact}: the first line is there");
        assert_eq!(lines(&l, 0, 1).len(), shown, "{h} {exact}: the second one");
        assert_eq!(beside(&l), around, "{h} {exact}: lines beside the frame");
    }
    // A twentieth of a point counts: a frame that far below the top of its paragraph has a line more beside it.
    let frame = TextFrame { h: Some(28.0), h_exact: true, y: 0.05, ..beside_text() };
    let l = lay(&doc(&[("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
    assert_eq!(beside(&l), 3, "the frame reaches into the third line");
    // What floats in the frame is there whatever its height, each object once.
    let frame = TextFrame { h: Some(10.0), h_exact: true, ..beside_text() };
    let mut d = doc(&[("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
    for (block, wrap) in [(0, Wrap::BehindText), (1, Wrap::InFrontOfText)] {
        let float = Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 40.0, y: 0.0, ..Default::default() };
        d.insert_object(&Pos::body(block, 0), rect_shape(20.0, 10.0, float), &Default::default()).unwrap();
    }
    let l = lay(&d);
    assert_eq!(l.pages[0].items.iter().filter(|it| matches!(it, Placed::Object { .. })).count(), 2);
    assert_eq!((lines(&l, 0, 0).len(), lines(&l, 0, 1).len()), (1, 0));
}

/// Frames are placed one by one: two at the same place cover each other, and the text keeps clear of both. Side by side the text
/// is between them.
#[test]
fn frames_are_not_moved_for_each_other() {
    let a = beside_text();
    let b = TextFrame { w: Some(240.0), ..a.clone() };
    let l = lay(&doc(&[("Wide", Some(&b)), ("One", Some(&a)), ("Two", Some(&a)), (&long("After"), None)]));
    near(first(&l, 1).y, first(&l, 0).y, "the second frame is at the place of the first");
    near(first(&l, 1).x, first(&l, 0).x, "from its left edge");
    let after = lines(&l, 0, 3);
    near(after[0].y, first(&l, 0).y, "the text is beside both");
    near(after[0].x, 72.0 + 240.0 + GAP, "beside the wide one");
    near(after[1].x, 72.0 + 150.0 + GAP, "beside the higher one");
    near(after[2].x, 72.0, "below both");

    let l = lay(&doc(&[("Left", Some(&a)), ("Right", Some(&TextFrame { x: 300.0, ..a.clone() })), (&long("After"), None)]));
    near(first(&l, 1).y, first(&l, 0).y, "side by side both are at the top");
    let after = lines(&l, 0, 2);
    near(after[0].x, 72.0 + 150.0 + GAP, "the text starts between them");
    apart(&l, 2, &[0, 1]);
}

/// A paragraph shorter than the frame beside it leaves the rest of the frame to the next one, whose own frame is at its top even
/// where the first one is. A table goes below the frame.
#[test]
fn the_next_paragraph_goes_on_beside_a_frame() {
    let a = beside_text();
    let b = TextFrame { w: Some(140.0), ..a.clone() };
    let all = [("One", Some(&a)), ("Two", Some(&a)), ("Three", Some(&a)), ("Short", None), ("Next", Some(&b)), (&*long("After"), None)];
    let l = lay(&doc(&all));
    near(first(&l, 5).y, first(&l, 3).bottom(), "the next paragraph is below the one before");
    near(first(&l, 5).x, 72.0 + 150.0 + GAP, "beside its frame");
    near(first(&l, 4).y, first(&l, 5).y, "its own frame is at its top");
    near(first(&l, 4).x, 72.0, "at the column's edge");

    let mut d = doc(&all[..4]);
    let mut t = Table::new(1, 1, 400.0);
    t.rows[0].cells[0].blocks = vec![para_block(paragraph("Cell", None))];
    d.body.push(Arc::new(Block::Table(t)));
    let l = lay(&d);
    let cell = l.caret(&Pos { story: StoryRef::Body, path: Path(vec![4, 0, 0, 0]), off: 0 }).unwrap();
    assert!(cell.top >= first(&l, 2).bottom() - 0.5, "the table is below the frame: {cell:?}");
}

/// A table after a frame stands beside it when there is room, from the frame's edge or at the right as its alignment says, and else
/// below it. The text behind the table goes on beside the frame.
#[test]
fn a_table_after_a_frame_stands_beside_it_or_below() {
    let frame = TextFrame { h: Some(100.0), ..beside_text() };
    let laid = |w: f32, align: Align| {
        let mut d = doc(&[("Before", None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
        let mut t = Table::new(1, 1, w);
        t.props.align = Some(align);
        t.rows[0].cells[0].blocks = vec![para_block(paragraph("Cell", None))];
        d.body.insert(3, Arc::new(Block::Table(t)));
        let l = lay(&d);
        near(first(&l, 1).y, first(&l, 0).bottom(), "the frame is below the text before it");
        near(first(&l, 2).y, first(&l, 1).bottom(), "its paragraphs are one below the other");
        let table = l.pages[0].items.iter().find_map(|it| if let Placed::Cell { rect, .. } = it { Some(*rect) } else { None }).unwrap();
        (first(&l, 1), table, first(&l, 4))
    };
    let (framed, table, after) = laid(250.0, Align::Left);
    near(table.y, framed.y, "a narrow table is beside the frame");
    assert!((72.0 + 150.0..72.0 + 150.0 + 2.0 * GAP).contains(&table.x), "behind the frame's edge: {table:?}");
    near(after.x, 72.0 + 150.0 + GAP, "the text behind it is beside the frame");
    let (framed, table, _) = laid(250.0, Align::Right);
    near(table.y, framed.y, "a narrow table at the right is beside the frame");
    assert!(table.right() > 72.0 + 468.0 - 10.0, "at the right: {table:?}");
    let (framed, table, _) = laid(400.0, Align::Left);
    assert!(table.y >= framed.y + 100.0 - 0.5, "a wide table is below the frame: {table:?}");
    near(table.x, 72.0, "at the column's edge");
}

/// A frame that no text follows stays in the text, where it is: at the end and before the next section. So does one higher than a
/// page.
#[test]
fn a_frame_with_no_text_after_it_stays_in_the_text() {
    let frame = beside_text();
    let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&frame)), ("Second", Some(&frame))]));
    near(first(&l, 1).y, lines(&l, 0, 0).last().unwrap().bottom(), "at the end the frame is below the text");
    near(first(&l, 2).y, first(&l, 1).bottom(), "its paragraphs are one below the other");

    let mut sections = doc(&[("Before", None), ("Framed", Some(&frame)), ("After", None)]);
    let first_section = Box::new(sections.last_section.clone());
    sections.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(first_section);
    let l = lay(&sections);
    let page = |block| l.caret(&Pos::body(block, 0)).unwrap().page;
    assert_eq!((page(0), page(1), page(2)), (0, 0, 1), "a frame that ends a section is on its page");
    near(first(&l, 1).y, first(&l, 0).bottom(), "and below the text before it");

    let many: Vec<(&str, Option<&TextFrame>)> =
        std::iter::once(("Before", None)).chain((0..60).map(|_| ("Framed", Some(&frame)))).chain([("After", None)]).collect();
    let l = lay(&doc(&many));
    let last = l.caret(&Pos::body(60, 0)).unwrap();
    assert_eq!(last.page, 1, "a frame higher than a page goes on on the next one: {last:?}");
    assert_eq!(l.caret(&Pos::body(61, 0)).unwrap().page, 1);

    // With a place on the page it does too when its text is that long, in one paragraph or in several. One that only says to be
    // that high begins at the top of the page.
    let text = long("Framed").repeat(4);
    let l = lay(&doc(&[("Before", None), (&text, Some(&on_page(72.0, 200.0))), ("After", None)]));
    assert_eq!(l.caret(&Pos::body(1, text.len())).unwrap().page, 1, "the whole text is there");
    assert_eq!(l.caret(&Pos::body(2, 0)).unwrap().page, 1);
    let high = TextFrame { h: Some(2000.0), h_exact: true, ..on_page(72.0, 200.0) };
    for framed in [1, 2] {
        let all: Vec<_> = std::iter::once(("Before", None)).chain((0..framed).map(|_| ("Framed", Some(&high)))).chain([("After", None)]).collect();
        let l = lay(&doc(&all));
        near(first(&l, 1).y, 0.0, "a frame of an exact height goes to the top of its page");
        assert_eq!(l.pages.len(), 1);
    }
}

/// A frame that would pass the bottom of the page goes to the next one with its paragraph.
#[test]
fn a_frame_without_room_goes_to_the_next_page_with_its_paragraph() {
    let frame = beside_text();
    // 648 pt of text are 46 lines and 4 pt: 44 lines leave room for the frame's two, 45 do not.
    for (filler, page) in [(44, 0), (45, 1)] {
        let mut all: Vec<(&str, Option<&TextFrame>)> = (0..filler).map(|_| ("Filler", None)).collect();
        let after = long("After");
        all.extend([("First", Some(&frame)), ("Second", Some(&frame)), (after.as_str(), None)]);
        let l = lay(&doc(&all));
        let page_of = |block| l.caret(&Pos::body(block, 0)).unwrap().page;
        assert_eq!([page_of(filler), page_of(filler + 1), page_of(filler + 2)], [page; 3], "after {filler} lines");
        apart(&l, filler + 2, &[filler, filler + 1]);
        // Drawn once, with the first piece of a paragraph that goes on on the next page.
        let drawn = l.pages.iter().flat_map(|p| hit::page_lines(p, StoryRef::Body)).filter(|h| h.path == &Path::top(filler)).count();
        assert_eq!(drawn, 1, "the frame is drawn once after {filler} lines");
    }
}

/// A frame that its offset takes low on the page is there with its paragraph beside or above it, in the margin below the text if
/// need be: the paragraph does not go to the next page for that. It ends at the edge of the page.
#[test]
fn a_frame_low_on_the_page_stays_there_with_its_paragraph() {
    for (down, expected) in [(300.0, 400.0), (590.0, 690.0), (650.0, 750.0), (660.0, 760.0), (700.0, 764.0), (900.0, 764.0)] {
        let frame = TextFrame { y: down, ..beside_text() };
        let l = lay(&doc(&[("Before", None), ("Above", None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
        assert_eq!(l.pages.len(), 1, "{down} down");
        near(first(&l, 4).y, first(&l, 1).bottom(), "the paragraph is below the one before");
        near(first(&l, 2).y, expected, "the frame is as far down as the page goes");
        near(first(&l, 3).y, expected + LINE, "with its second paragraph");
    }
}

/// A page break in the text of a frame ends no page. A paragraph of it with a page break before it begins the new page with the
/// rest of the frame; the first part stays below the text before it. So does a whole frame when the paragraph after it begins a
/// page.
#[test]
fn page_breaks_and_frames() {
    let frame = beside_text();
    let l = lay(&doc(&[("Before", None), ("\u{c}Framed", Some(&frame)), (&long("After"), None)]));
    assert_eq!(l.pages.len(), 1, "a page break in a frame ends no page");
    near(first(&l, 2).y, first(&l, 0).bottom(), "the text is beside the frame");

    let breaks = |block: usize| {
        let mut d = doc(&[("Before", None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
        d.para_mut(StoryRef::Body, &Path::top(block)).unwrap().props.page_break_before = Some(true);
        lay(&d)
    };
    let pages = |l: &DocLayout| (0..4).map(|block| l.caret(&Pos::body(block, 0)).unwrap().page).collect::<Vec<_>>();
    let l = breaks(2);
    assert_eq!(pages(&l), [0, 0, 1, 1], "the second paragraph of the frame begins a page");
    near(first(&l, 1).y, first(&l, 0).bottom(), "the first one is below the text before it");
    near(first(&l, 2).y, 72.0, "the second one is at the top of the next page");
    near(first(&l, 3).y, 72.0, "with the text beside it");
    near(first(&l, 3).x, 72.0 + 150.0 + GAP, "at its distance");
    let l = breaks(1);
    assert_eq!(pages(&l), [0, 1, 1, 1], "the first paragraph of the frame begins a page");
    near(first(&l, 1).y, 72.0, "the frame is at its top");
    near(first(&l, 3).y, 72.0, "with the text beside it");
    let l = breaks(3);
    assert_eq!(pages(&l), [0, 0, 0, 1], "the paragraph after the frame begins a page");
    near(first(&l, 1).y, first(&l, 0).bottom(), "the frame is below the text before it");
    near(first(&l, 3).x, 72.0, "the text has the whole line on its page");
}

/// A frame whose place is off the page is moved to its left edge, its top or its bottom, not to its right one. With a place on the
/// page, with the text, and in the text, where a table comes after it.
#[test]
fn a_frame_stays_on_the_page_but_at_the_right() {
    let on_page = |r: Rect| r.x > -0.1 && r.y > -0.1 && r.bottom() < 792.1;
    let far = [(-300.0, 0.0), (900.0, 0.0), (0.0, -900.0), (0.0, 900.0), (560.0, 0.0), (-80.0, 0.0), (900.0, 900.0)];
    for (x, y) in far {
        for (anchor, left) in [("page", 0.0), ("margin", 72.0), ("text", 72.0)] {
            let frame = TextFrame { x, y, h_anchor: anchor.into(), v_anchor: anchor.into(), ..beside_text() };
            let mut d = doc(&[("Before", None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
            let l = lay(&d);
            for block in [1, 2] {
                let at = first(&l, block);
                assert!(on_page(at), "from {anchor}: paragraph {block} at {at:?} for ({x}, {y})");
                near(at.x, (left + x).max(0.0), "its x");
            }
            near(first(&l, 2).y, first(&l, 1).y + LINE, "both paragraphs are there");

            let mut t = Table::new(1, 1, 300.0);
            t.rows[0].cells[0].blocks = vec![para_block(paragraph("Cell", None))];
            d.body.insert(3, Arc::new(Block::Table(t)));
            let l = lay(&d);
            for block in [1, 2] {
                let at = first(&l, block);
                assert!(on_page(at), "before a table, from {anchor}: paragraph {block} at {at:?} for ({x}, {y})");
                near(at.x, (left + x).max(0.0), "its x before a table");
            }
        }
    }
}

/// An alignment down the page is for a frame with a place on the page: one with the text stands at its offset from the paragraph.
/// `inline` says nothing: the frame is at its offset from the page's top or the margin's.
#[test]
fn a_frame_with_the_text_has_no_alignment_down_the_page() {
    for y_align in ["top", "center", "bottom", "inline"] {
        for (y, down) in [(0.0, 0.0), (0.05, 0.0), (30.0, 30.0)] {
            let frame = TextFrame { y_align: Some(y_align.into()), y, ..beside_text() };
            let l = lay(&doc(&[(&long("Before"), None), ("Framed", Some(&frame)), (&long("After"), None)]));
            near(first(&l, 1).y, lines(&l, 0, 0).last().unwrap().bottom() + down, y_align);
        }
    }
    for (anchor, y_align, expected) in [
        ("margin", Some("bottom"), 720.0 - LINE),
        ("margin", Some("inline"), 72.0),
        ("margin", None, 72.0),
        ("page", Some("inline"), 0.0),
        ("page", None, 0.0),
        ("page", Some("bottom"), 792.0 - LINE),
    ] {
        let frame = TextFrame { y_align: y_align.map(Into::into), x: 100.0, h_anchor: anchor.into(), v_anchor: anchor.into(), ..beside_text() };
        let l = lay(&doc(&[("Before", None), ("Framed", Some(&frame)), (&long("After"), None)]));
        near(first(&l, 1).y, expected, &format!("{anchor} {y_align:?}"));
    }
}

/// Several frames that go with the same paragraph are all there, on its page, at its top.
#[test]
fn the_frames_of_a_paragraph_are_on_its_page() {
    for heights in [[400.0, 400.0, 100.0], [300.0, 300.0, 300.0], [640.0, 640.0, 640.0], [100.0, 700.0, 100.0]] {
        // Each of another width: they are frames of their own.
        let frames: Vec<TextFrame> = (0..3).map(|i| TextFrame { w: Some(150.0 + i as f32), h: Some(heights[i]), ..beside_text() }).collect();
        let l = lay(&doc(&[
            (&long("Before"), None),
            ("One", Some(&frames[0])),
            ("Two", Some(&frames[1])),
            ("Three", Some(&frames[2])),
            (&long("After"), None),
        ]));
        let page = l.caret(&Pos::body(4, 0)).unwrap().page;
        let highest = heights.iter().copied().fold(0.0, f32::max);
        for block in 1..4 {
            assert_eq!(l.caret(&Pos::body(block, 0)).unwrap().page, page, "{heights:?}: frame {block} is on the page of its paragraph");
            let at = first(&l, block);
            let top = first(&l, 4).y.min(792.0 - heights[block - 1]);
            near(at.y, top, &format!("{heights:?}: frame {block} is at the top of its paragraph"));
        }
        assert_eq!(page, usize::from(highest > 648.0 - 5.0 * LINE), "{heights:?}");
        apart(&l, 4, &[1, 2, 3]);
    }
}

/// The text before a frame with a place on the page goes around it like the text after it: it ran under the frame. A frame above
/// its paragraph has the text there go around it too.
#[test]
fn the_text_above_goes_around_a_frame() {
    let on_margin = TextFrame { x: 200.0, y: 30.0, h_anchor: "margin".into(), v_anchor: "margin".into(), ..beside_text() };
    for (frame, at) in [(on_page(272.0, 102.0), (272.0, 102.0)), (on_margin, (272.0, 102.0))] {
        let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
        near(first(&l, 1).x, at.0, "the frame's x");
        near(first(&l, 1).y, at.1, "the frame's y");
        apart(&l, 0, &[1, 2]);
        assert!(lines(&l, 0, 0).iter().any(|r| r.x > at.0 + 150.0), "the text goes on at the right of the frame");
    }
    let above = TextFrame { x: 200.0, y: -40.0, ..beside_text() };
    let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&above)), ("Second", Some(&above)), (&long("After"), None)]));
    // Its place counts from where its paragraph was before the text above went around the frame, which takes it down.
    let plain = lay(&doc(&[(&long("Before"), None), (&long("After"), None)]));
    near(first(&l, 1).y, first(&plain, 1).y - 40.0, "the frame is above its paragraph");
    assert!(first(&l, 3).y > first(&plain, 1).y + 1.0, "the text above goes around it");
    apart(&l, 0, &[1, 2]);
    apart(&l, 3, &[1, 2]);
}

/// The text keeps clear of the borders of a frame, which are as wide as the frame. Two paragraphs with the same borders are in one
/// box.
#[test]
fn the_text_keeps_clear_of_a_frames_borders() {
    let frame = beside_text();
    let mut d = doc(&[("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]);
    for block in [0, 1] {
        let boxed = Borders::all(Border { space: 4.0, ..Border::single(1.0) });
        d.para_mut(StoryRef::Body, &Path::top(block)).unwrap().props.borders = Some(boxed);
    }
    let l = lay(&d);
    let rules = l.pages[0].items.iter().filter_map(|it| match it {
        Placed::Rule { x0, y0, x1, y1, .. } => Some((*x0, *y0, *x1, *y1)),
        _ => None,
    });
    let (across, down): (Vec<_>, Vec<_>) = rules.partition(|(_, y0, _, y1)| y0 == y1);
    assert_eq!(across.len(), 2, "one box around both paragraphs: {across:?}");
    let right = down.iter().map(|r| r.0).fold(0.0f32, f32::max);
    assert!(right > 72.0 + 150.0 && right < 72.0 + 150.0 + 6.0, "the box is as wide as the frame: {right}");
    let beside = lines(&l, 0, 2)[0];
    assert!(beside.x >= right + GAP - 0.6, "the text at {} keeps its distance from the border at {right}", beside.x);
}

/// The letters of a drop cap in a frame of their own (one that was moved or sized, or whose text is not theirs) stand at the
/// column's edge, whatever the file says of the lines beside them or of the margin. Only those with a place on the page stand in
/// its margin, beside the text.
#[test]
fn a_drop_cap_in_a_frame_stands_in_the_text_or_in_the_margin() {
    let cap = |margin, h_anchor: &str| TextFrame {
        w: Some(40.0),
        h: Some(3.0 * LINE),
        cap: Some(FrameCap { lines: 5, margin }),
        h_anchor: h_anchor.into(),
        ..beside_text()
    };
    for margin in [false, true] {
        for h_anchor in ["text", "margin"] {
            let l = lay(&doc(&[("T", Some(&cap(margin, h_anchor))), (&long("he"), None)]));
            let text = lines(&l, 0, 1);
            near(first(&l, 0).x, 72.0, "the letter is at the start of the text");
            for r in &text[..3] {
                near(r.x, 72.0 + 40.0 + GAP, "a line beside the letter");
            }
            near(text[3].x, 72.0, "the line below it");
        }
        for (align, expected) in [(None, 72.0 - 40.0 - GAP), (Some("left"), 72.0 - 40.0 - GAP), (Some("right"), 540.0 + GAP)] {
            let frame = TextFrame { x_align: align.map(Into::into), ..cap(margin, "page") };
            let l = lay(&doc(&[("T", Some(&frame)), (&long("he"), None)]));
            near(first(&l, 0).x, expected, &format!("{align:?}: the letter is in the margin"));
            assert!(lines(&l, 0, 1).iter().all(|r| (r.x - 72.0).abs() < 0.6), "{align:?}: the text beside it keeps the whole line");
        }
    }
    // In the second column the margin is the page's, and the other anchors are the column's edge.
    for (h_anchor, expected) in [("text", 324.0), ("margin", 324.0), ("page", 72.0 - 40.0 - GAP)] {
        let mut d = doc(&[("\u{e}Column", None), ("T", Some(&cap(false, h_anchor))), (&long("he"), None)]);
        d.last_section.columns = wordcraft_doc::section::Columns { count: 2, ..d.last_section.columns };
        let l = lay(&d);
        near(first(&l, 1).x, expected, &format!("{h_anchor} in the second column"));
    }
}

/// The space after the letters of a drop cap is in their frame, so that more lines are beside them, and Word minds no distance
/// that the frame has above and below it, as it does with any other.
#[test]
fn a_drop_caps_frame_has_its_space_after_but_no_distance() {
    let beside = |cap: bool, space_after: f32, v_space: f32| {
        let cap = cap.then_some(FrameCap { lines: 5, margin: false });
        let frame = TextFrame { cap, v_space, ..beside_text() };
        let mut d = doc(&[(&long("Before"), None), ("T", Some(&frame)), (&long("he"), None)]);
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.space_after = Some(space_after);
        let l = lay(&d);
        [0, 2].map(|block| lines(&l, 0, block).iter().filter(|r| r.x > 73.0).count())
    };
    assert_eq!(beside(true, 0.0, 0.0), [0, 1]);
    assert_eq!(beside(true, 10.0, 0.0), [0, 2]);
    assert_eq!(beside(true, 0.0, 20.0), [0, 1]);
    assert_eq!(beside(false, 10.0, 0.0), [0, 2]);
    assert_eq!(beside(false, 0.0, 20.0), [2, 3]);
}

/// The text before a frame with a place on the page goes around it on a page that is nearly full too, where its lines still have
/// room.
#[test]
fn the_text_of_a_nearly_full_page_goes_around_a_frame() {
    let text = long("Before");
    let frame = on_page(300.0, 300.0);
    let full = |paragraphs: usize| {
        let mut all = vec![(text.as_str(), None); paragraphs];
        all.push(("Framed", Some(&frame)));
        lay(&doc(&all))
    };
    let most = (1..).find(|n| full(*n + 1).pages.len() > 1).unwrap();
    let l = full(most);
    let last = lines(&l, 0, most - 1).last().unwrap().bottom();
    assert!(last > 72.0 + 648.0 * 0.87, "the page is nearly full: {last}");
    for block in 0..most {
        apart(&l, block, &[most]);
    }
}

/// Numbers count on through a frame in the order of the document, also where it is laid out again.
#[test]
fn numbers_count_through_a_frame_once() {
    let eq = |s: &str| InlineObject::Equation {
        linear: s.into(),
        display: true,
        math: wordcraft_doc::math::Math { nodes: wordcraft_doc::math::parse_linear(s), ..Default::default() },
    };
    for frame in [beside_text(), on_page(300.0, 300.0), TextFrame { w: None, ..beside_text() }] {
        let mut d = doc(&[("One", None), ("Two", Some(&frame)), ("Three", Some(&frame)), ("Four", None)]);
        let id = Arc::make_mut(&mut d.numbering).add_list(wordcraft_doc::ListKind::Numbered);
        d.format_paragraphs(&Pos::body(0, 0), &Pos::body(3, 4), &|p| p.numbering = Some(NumRef { num: id, level: 0 })).unwrap();
        // An object of its own has the frame laid out again.
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 100.0, y: 0.0, ..Default::default() };
        d.insert_object(&Pos::body(1, 0), rect_shape(20.0, 10.0, float), &Default::default()).unwrap();
        for (s, framed) in [("a=b#", None), ("c=d#", Some(&frame)), ("e=f#", None)] {
            let mut p = paragraph("", framed);
            p.insert_object(0, eq(s), &Default::default()).unwrap();
            d.body.push(para_block(p));
        }
        let l = lay(&d);
        let labels: Vec<String> = (0..4)
            .map(|block| {
                l.pages[0]
                    .items
                    .iter()
                    .find_map(|it| match it {
                        Placed::Lines { story: StoryRef::Body, path, para, .. } if path == &Path::top(block) => {
                            para.label.as_ref().map(|l| l.text.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(labels, ["1.", "2.", "3.", "4."], "in {frame:?}");
        assert_eq!(super::equation_numbers(&l), ["(1)", "(2)", "(3)"], "in {frame:?}");
    }
}

/// The footnotes of a frame are at the bottom of its page, before those of the text beside it, which leaves them room.
#[test]
fn a_frames_footnotes_are_on_its_page() {
    let frame = beside_text();
    let mut d = doc(&[(&long("Before"), None), ("Framed", Some(&frame)), (&long("After"), None)]);
    let in_frame = footnote(&mut d, &Pos::body(1, 6), "A note of the frame.");
    let in_text = footnote(&mut d, &Pos::body(2, 5), "A note of the text.");
    let l = lay(&d);
    let at = |id| l.caret(&d.start_of(StoryRef::Part(id))).expect("the note is placed");
    let (a, b) = (at(in_frame), at(in_text));
    assert_eq!((a.page, b.page), (0, 0));
    assert!(a.top > 600.0 && a.top < b.top, "the frame's note comes first: {a:?} {b:?}");
}

/// What a frame holds is drawn where the frame is: its floating objects in the body and in a header.
#[test]
fn a_frames_objects_go_with_it() {
    let float = |x| Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, y: 5.0, ..Default::default() };
    let objects = |items: &[Placed]| -> Vec<Rect> {
        items
            .iter()
            .filter_map(|it| match it {
                Placed::Object { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect()
    };
    for (frame, at) in [(beside_text(), (72.0, 72.0 + LINE)), (on_page(300.0, 250.0), (300.0, 250.0))] {
        let mut d = doc(&[("Before", None), ("Framed", Some(&frame)), (&long("After"), None)]);
        d.insert_object(&Pos::body(1, 0), rect_shape(30.0, 12.0, float(10.0)), &Default::default()).unwrap();
        let l = lay(&d);
        let drawn = objects(&l.pages[0].items);
        let [r] = drawn.as_slice() else { panic!("one object is drawn: {drawn:?}") };
        near(r.x, at.0 + 10.0, "the object's x in its frame");
        near(r.y, at.1 + 5.0, "the object's y in its frame");
    }
    let mut d = doc(&[("Body", None)]);
    let mut p = paragraph("Framed", Some(&on_page(300.0, 20.0)));
    p.insert_object(0, rect_shape(30.0, 12.0, float(10.0)), &Default::default()).unwrap();
    let id = d.add_part(PartKind::Header, vec![para_block(p), para_block(paragraph("Header", None))]);
    d.last_section.headers.default = Some(id);
    let l = lay(&d);
    let drawn = objects(&l.pages[0].header);
    let [r] = drawn.as_slice() else { panic!("the object of a header's frame is drawn: {drawn:?}") };
    near(r.x, 310.0, "the object's x in a header's frame");
    near(r.y, 25.0, "the object's y in a header's frame");
}

/// A text box anchored in a frame has its text drawn with it, once.
#[test]
fn a_text_box_in_a_frame_is_drawn_once() {
    let frame = beside_text();
    let mut d = doc(&[("Before", None), ("Framed", Some(&frame)), (&long("After"), None)]);
    let float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 200.0, y: 0.0, ..Default::default() };
    let id = text_box_at(&mut d, &Pos::body(1, 0), "Box", 80.0, 30.0, float);
    let l = lay(&d);
    let texts = l.pages[0].items.iter().filter(|it| matches!(it, Placed::Lines { story: StoryRef::Part(p), .. } if *p == id)).count();
    assert_eq!(texts, 1);
}

/// A click goes to the text under it, in the frame or beside it, and the arrow keys find their way out of a frame.
#[test]
fn clicks_and_arrows_find_the_frame_and_the_text_beside_it() {
    let frame = beside_text();
    let l = lay(&doc(&[(&long("Before"), None), ("First", Some(&frame)), ("Second", Some(&frame)), (&long("After"), None)]));
    let middle = |r: Rect| (r.x + 5.0, r.y + r.h / 2.0);
    for block in 1..4 {
        let (x, y) = middle(first(&l, block));
        assert_eq!(l.hit(0, x, y, StoryRef::Body).map(|p| p.path), Some(Path::top(block)), "a click on paragraph {block}");
    }
    let (down, _) = l.vertical(&Pos::body(1, 2), None, 1, 0).unwrap();
    assert_eq!(down.path, Path::top(2), "down goes to the frame's next line");
    let (down, _) = l.vertical(&Pos::body(2, 2), None, 1, 0).unwrap();
    assert_eq!(down.path, Path::top(3), "and then to the text below it");
    let (up, _) = l.vertical(&Pos::body(1, 2), None, -1, 0).unwrap();
    assert_eq!(up.path, Path::top(0), "up goes to the text above it");
}

/// The views without pages show every frame in the text, where its paragraphs are.
#[test]
fn views_without_pages_keep_frames_in_the_text() {
    use crate::{LayoutCache, LayoutOptions, ViewMode};
    for frame in [beside_text(), on_page(300.0, 400.0)] {
        let d = doc(&[("Before", None), ("First", Some(&frame)), ("Second", Some(&frame)), ("After", None)]);
        for view in [ViewMode::Web, ViewMode::Draft] {
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions { view, web_width: 500.0, ..Default::default() });
            let tops: Vec<f32> = (0..4).map(|block| l.caret(&Pos::body(block, 0)).unwrap().top).collect();
            assert!(tops.windows(2).all(|w| w[1] > w[0] + 1.0), "{view:?}: each paragraph is below the one before: {tops:?}");
        }
    }
}

/// There are no frames in a table cell and in a text box: their paragraphs are in line with the text there, whatever they say of
/// their place.
#[test]
fn frames_in_cells_and_text_boxes_are_in_line() {
    for frame in [TextFrame { w: Some(100.0), x: 5.0, ..beside_text() }, on_page(300.0, 400.0)] {
        let mut d = doc(&[("Before", None)]);
        let mut t = Table::new(1, 1, 400.0);
        let blocks = [("First", Some(&frame)), ("Second", Some(&frame)), (&*long("Cell"), None)];
        let blocks: Vec<_> = blocks.iter().map(|(text, frame)| para_block(paragraph(text, *frame))).collect();
        t.rows[0].cells[0].blocks = blocks.clone();
        d.body.push(Arc::new(Block::Table(t)));
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 100.0, y: 400.0, ..Default::default() };
        let id = text_box_at(&mut d, &Pos::body(0, 0), "x", 300.0, 200.0, float);
        d.parts.get_mut(&id).unwrap().blocks = blocks;
        let l = lay(&d);
        for (story, path) in [(StoryRef::Body, vec![1, 0, 0]), (StoryRef::Part(id), vec![])] {
            let at = |i: u32| l.caret(&Pos { story, path: Path(path.iter().copied().chain([i]).collect()), off: 0 }).unwrap();
            for i in [1, 2] {
                near(at(i).top, at(i - 1).top + LINE, "each paragraph is below the one before");
                near(at(i).x, at(0).x, "all start at the same edge");
            }
        }
    }
}

/// The letters of a drop cap in the margin are in that of the page, also when its paragraph is in the second column.
#[test]
fn letters_in_the_margin_are_in_that_of_the_page_from_every_column() {
    for (bidi, text) in [(false, "Once"), (true, "\u{5d0}\u{5d1}\u{5d2}")] {
        let mut d = doc(&[(&long("One"), None), (&format!("\u{e}{text}"), None), (&long(text), None)]);
        d.last_section.columns = Columns { count: 2, ..d.last_section.columns };
        let Block::Para(p) = Arc::make_mut(&mut d.body[2]) else { panic!("a paragraph") };
        (p.props.drop_cap, p.props.drop_cap_margin, p.props.drop_cap_distance) = (Some(3), Some(true), Some(GAP));
        p.props.bidi = Some(bidi);
        let l = lay(&d);
        let (para, x) = l.pages[0]
            .items
            .iter()
            .find_map(|i| if let Placed::Lines { path, para, x, .. } = i { (*path == Path::top(2)).then(|| (para.clone(), *x)) } else { None })
            .unwrap();
        assert!(x > 320.0, "the text is in the second column");
        let letter = x + para.lines[0].cl_left(0).unwrap() + para.glyphs[para.clusters[0].g0 as usize].dx;
        match bidi {
            false => near(letter + para.drop_cap_w, 72.0 - GAP, "left of the first column"),
            true => near(letter, 612.0 - 72.0 + GAP, "right of the last column"),
        }
        near(x + para.drop_cap_cut.expect("cut off above the lines").x, letter - GAP, "it is cut off where it is");
    }
}

/// A frame with a place in the first column reaches the text there, which is laid out before it: that text goes around it.
#[test]
fn the_columns_before_a_frame_go_around_it() {
    let text = long("One").repeat(3);
    let after = long("After");
    let laid = |h_anchor: &str| {
        let frame =
            TextFrame { w: Some(100.0), h: Some(100.0), x: 72.0, y: 200.0, h_anchor: h_anchor.into(), v_anchor: "page".into(), ..beside_text() };
        let mut d = doc(&[(&text, None), ("\u{e}Second", None), ("Framed", Some(&frame)), (&after, None)]);
        d.last_section.columns = wordcraft_doc::section::Columns { count: 2, ..d.last_section.columns };
        lay(&d)
    };
    let l = laid("page");
    assert_eq!(l.pages.len(), 1);
    near(first(&l, 2).x, 72.0, "the frame is in the first column");
    let beside: Vec<Rect> = lines(&l, 0, 0).into_iter().filter(|r| r.y > 200.0 && r.bottom() < 300.0).collect();
    assert!(!beside.is_empty() && beside.iter().all(|r| r.x >= 72.0 + 100.0 + GAP - 0.6), "the text of the first column goes around it: {beside:?}");
    assert!(lines(&l, 0, 3).iter().all(|r| r.x > 320.0 && r.x < 330.0), "the second column has its whole lines");
    // From the text it is in the column of its paragraph.
    near(first(&laid("text"), 2).x, 324.0 + 72.0, "the frame is in the second column");
}

/// The text of a page goes around the frames, the pictures and the shapes of its header and its footer that reach into it, as each
/// says, on every page, and a table goes below them. The header is no taller for them.
#[test]
fn the_text_goes_around_what_headers_and_footers_hold() {
    let body = long("Body").repeat(20);
    let shape = |wrap| {
        let mut p = paragraph("Header", None);
        let float = Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 200.0, y: 300.0, dist: GAP, ..Default::default() };
        p.insert_object(0, rect_shape(150.0, 50.0, float), &Default::default()).unwrap();
        p
    };
    let framed = |wrap: &str| paragraph("Framed", Some(&TextFrame { h: Some(50.0), wrap: wrap.into(), ..on_page(200.0, 300.0) }));
    let cases = [
        ("around", framed("around"), true, false),
        ("notBeside", framed("notBeside"), false, false),
        ("none", framed("none"), true, true),
        ("square", shape(Wrap::Square), true, false),
        ("topAndBottom", shape(Wrap::TopAndBottom), false, false),
        ("in front", shape(Wrap::InFrontOfText), true, true),
    ];
    for kind in [PartKind::Header, PartKind::Footer] {
        for (name, p, beside, under) in &cases {
            let mut d = doc(&[(&body, None)]);
            let id = d.add_part(kind, vec![para_block(p.clone()), para_block(paragraph("Text", None))]);
            let slot = if kind == PartKind::Header { &mut d.last_section.headers } else { &mut d.last_section.footers };
            slot.default = Some(id);
            let l = lay(&d);
            assert!(l.pages.len() > 1, "{name}: more than a page");
            for page in 0..l.pages.len().min(2) {
                let all = lines(&l, page, 0);
                near(all[0].y, 72.0, &format!("{kind:?} {name}: the text starts at the margin"));
                let there: Vec<&Rect> = all.iter().filter(|r| r.bottom() > 301.0 && r.y < 349.0).collect();
                assert_eq!(!there.is_empty(), *beside, "{kind:?} {name}, page {page}: lines beside it: {there:?}");
                let runs_under = there.iter().any(|r| r.x < 340.0 && r.right() > 210.0);
                assert_eq!(runs_under, *under, "{kind:?} {name}, page {page}: lines over it: {there:?}");
                if *beside && !under {
                    assert!(there.iter().any(|r| r.x > 340.0) && there.iter().any(|r| r.x < 73.0), "{kind:?} {name}: on both sides: {there:?}");
                }
            }
        }
    }
    // A table whose first row has no room above it goes below it.
    let mut d = doc(&(0..16).map(|_| ("Line", None)).collect::<Vec<_>>());
    let id = d.add_part(PartKind::Header, vec![para_block(framed("around")), para_block(paragraph("Text", None))]);
    d.last_section.headers.default = Some(id);
    let mut t = Table::new(3, 1, 400.0);
    for row in &mut t.rows {
        row.cells[0].blocks = vec![para_block(paragraph("Cell", None))];
    }
    d.body.push(Arc::new(Block::Table(t)));
    let l = lay(&d);
    let cell = l.caret(&Pos { story: StoryRef::Body, path: Path(vec![16, 0, 0, 0]), off: 0 }).unwrap();
    assert!(cell.page == 0 && cell.top >= 350.0 - 0.5 && cell.top < 370.0, "the table is right below the frame: {cell:?}");
    // One that leaves no room for the text on any page has the text run over it: the document has an end.
    let mut d = doc(&[(&body, None)]);
    let full = TextFrame { w: Some(600.0), h: Some(690.0), wrap: "notBeside".into(), ..on_page(0.0, 80.0) };
    let id = d.add_part(PartKind::Header, vec![para_block(paragraph("Full", Some(&full))), para_block(paragraph("Text", None))]);
    d.last_section.headers.default = Some(id);
    let l = lay(&d);
    assert!(l.pages.len() < 4, "{} pages", l.pages.len());
}

/// Frames go with their paragraphs in columns, also where the text of the columns is balanced: the text is laid out several times
/// for that, and each frame is there once.
#[test]
fn frames_go_with_their_paragraphs_in_columns() {
    let small = TextFrame { w: Some(80.0), ..beside_text() };
    let (a, b, c) = (long("One"), long("Two"), long("Three"));
    let mut d = doc(&[(&a, None), ("First", Some(&small)), (&b, None), ("Second", Some(&small)), ("Third", Some(&small)), (&c, None), ("End", None)]);
    let mut section = d.last_section.clone();
    section.columns = wordcraft_doc::section::Columns { count: 2, ..section.columns };
    d.para_mut(StoryRef::Body, &Path::top(5)).unwrap().section = Some(Box::new(section));
    d.last_section.start = wordcraft_doc::section::SectionStart::Continuous;
    let l = lay(&d);
    for (framed, text) in [(1, 2), (3, 5)] {
        near(first(&l, framed).y, first(&l, text).y, "the frame is at the top of its paragraph");
        near(first(&l, framed).x + 80.0 + GAP, first(&l, text).x, "in the column of its paragraph");
        assert_eq!(lines(&l, 0, framed).len(), 1, "the frame is drawn once");
    }
    near(first(&l, 4).y, first(&l, 3).bottom(), "the frame's paragraphs are one below the other");
    let columns: Vec<f32> = [0, 2, 5].iter().map(|block| lines(&l, 0, *block).last().unwrap().x).collect();
    assert!(columns.iter().any(|x| *x > 300.0) && columns.iter().any(|x| *x < 100.0), "the text is in two columns: {columns:?}");
    apart(&l, 2, &[1]);
    apart(&l, 5, &[3, 4]);
}

/// Whatever a frame says of its place, its size and the text beside it, every paragraph is there once: alone and with others, in
/// one column, in two, and in two that are balanced before the next section, where the text is laid out several times.
#[test]
fn every_paragraph_is_there_once_whatever_the_frames_say() {
    let anchors = [("text", "text"), ("margin", "text"), ("page", "text"), ("text", "margin"), ("page", "page")];
    let sizes = [(Some(60.0), None), (Some(200.0), Some(40.0)), (Some(300.0), Some(700.0)), (None, None)];
    let offsets = [(0.0, 0.0), (100.0, 300.0), (-30.0, -40.0), (250.0, 690.0)];
    let (before, after, last) = (long("Before").repeat(3), long("After").repeat(4), long("Last"));
    for (h_anchor, v_anchor) in anchors {
        for wrap in ["around", "notBeside", "none"] {
            for (w, h) in sizes {
                for (x, y) in offsets {
                    let a = TextFrame { w, h, x, y, h_anchor: h_anchor.into(), v_anchor: v_anchor.into(), wrap: wrap.into(), ..beside_text() };
                    let b = TextFrame { h_space: 0.0, ..a.clone() };
                    for (columns, balanced) in [(1, false), (2, false), (2, true)] {
                        let mut d = doc(&[
                            (&before, None),
                            ("One", Some(&a)),
                            ("Two", Some(&a)),
                            ("Three", Some(&b)),
                            (&after, None),
                            ("Four", Some(&b)),
                            ("Short", None),
                            ("Five", Some(&a)),
                            (&last, None),
                            ("End", None),
                        ]);
                        d.last_section.columns.count = columns;
                        if balanced {
                            let section = Box::new(d.last_section.clone());
                            d.para_mut(StoryRef::Body, &Path::top(8)).unwrap().section = Some(section);
                            d.last_section.start = wordcraft_doc::section::SectionStart::Continuous;
                            d.last_section.columns.count = 1;
                        }
                        let l = lay(&d);
                        for block in 0..d.body.len() {
                            let mut ranges = shown_and_ranges(&l, block as u32).1;
                            // An early page keeps room for a frame that is laid out later.
                            ranges.sort_by_key(|r| r.start);
                            let len = d.para(StoryRef::Body, &Path::top(block)).map_or(0, Paragraph::len);
                            let there = ranges.iter().try_fold(0, |at, r| (r.start == at).then_some(r.end));
                            assert_eq!(there, Some(len), "paragraph {block} in {columns} columns (balanced: {balanced}): {ranges:?} with {a:?}");
                        }
                    }
                }
            }
        }
    }
}

/// The text of a frame that is hidden leaves no gap in the text beside it.
#[test]
fn a_frame_of_hidden_text_takes_no_room() {
    let frame = beside_text();
    let mut d = doc(&[("Before", None), ("Hidden", Some(&frame)), (&long("After"), None)]);
    let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    p.runs[0].props.hidden = Some(true);
    p.mark.hidden = Some(true);
    let l = lay(&d);
    let after = lines(&l, 0, 2);
    near(after[0].x, 72.0, "the text starts at the margin");
    near(after[0].y, 72.0 + LINE, "right below the text before it");
}

/// A row is beside an object when the object begins above the row's end. The row is as high as the line, but without the room that
/// a multiple above one adds below the letters. It is the same for a frame, a picture and a floating table.
#[test]
fn a_row_ends_where_its_line_does_but_for_the_room_of_a_multiple() {
    // Whether the first line goes around a picture `y` below its top.
    let around = |spacing: LineSpacing, y: f32| {
        let mut d = doc(&[(&long("Text"), None)]);
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.line_spacing = Some(spacing);
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 0.0, y, dist: 0.0, ..Default::default() };
        d.insert_object(&Pos::body(0, 0), rect_shape(100.0, 14.0, float), &Default::default()).unwrap();
        first(&lay(&d), 0).x > 72.0 + 50.0
    };
    let own = {
        let mut d = doc(&[("Text", None)]);
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.line_spacing = Some(LineSpacing::Multiple(1.0));
        first(&lay(&d), 0).h
    };
    for (spacing, end) in [
        (LineSpacing::Multiple(1.0), own),
        (LineSpacing::Multiple(2.0), own),
        (LineSpacing::Multiple(0.75), own * 0.75),
        (LineSpacing::AtLeast(30.0), 30.0),
        (LineSpacing::AtLeast(5.0), own),
        (LineSpacing::Exactly(30.0), 30.0),
        (LineSpacing::Exactly(9.0), 9.0),
    ] {
        assert!(around(spacing, end - 0.5), "{spacing:?}: an object that begins above {end} is beside the line");
        assert!(!around(spacing, end + 0.5), "{spacing:?}: one that begins below {end} is not");
    }
}

/// Beside an object a line begins at its edge or at the paragraph's left indent, whichever is further in. A first-line indent is
/// added to that; a hanging first line begins at its own place, or at the object's edge.
#[test]
fn indents_beside_a_frame_count_from_its_edge() {
    let frame = TextFrame { w: Some(20.0), h: Some(40.0), ..beside_text() };
    let edge = 20.0 + GAP;
    for (left, first_line, expected) in [
        (0.0, 0.0, [edge, edge, edge, 0.0]),
        (0.0, 40.0, [edge + 40.0, edge, edge, 0.0]),
        (10.0, 5.0, [edge + 5.0, edge, edge, 10.0]),
        (60.0, 10.0, [70.0, 60.0, 60.0, 60.0]),
        (60.0, -20.0, [40.0, 60.0, 60.0, 60.0]),
        (60.0, -50.0, [edge, 60.0, 60.0, 60.0]),
    ] {
        let mut d = doc(&[("i", Some(&frame)), (&long("After"), None)]);
        let props = &mut d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props;
        (props.indent_left, props.indent_first) = (Some(left), Some(first_line));
        let laid = lines(&lay(&d), 0, 1);
        for (k, x) in expected.iter().enumerate() {
            near(laid[k].x, 72.0 + x, &format!("left {left}, first line {first_line}: line {k}"));
        }
    }
}

/// The borders of the last paragraph in a frame go on to the frame's end when it is higher than its text; one that is lower cuts
/// them off with the text.
#[test]
fn the_borders_of_a_frame_go_on_to_its_end() {
    let laid = |h: Option<f32>, h_exact: bool| {
        let frame = TextFrame { h, h_exact, ..beside_text() };
        let mut d = doc(&[("Framed", Some(&frame)), ("More", Some(&frame)), (&long("After"), None)]);
        for block in [0, 1] {
            let props = &mut d.para_mut(StoryRef::Body, &Path::top(block)).unwrap().props;
            let line = Some(Border { space: 0.0, ..Border::single(0.5) });
            props.borders = Some(Borders { top: line, bottom: line, left: line, right: line, ..Default::default() });
        }
        let l = lay(&d);
        let top = first(&l, 0).y;
        let rules =
            l.pages[0].items.iter().filter_map(|it| if let Placed::Rule { x0, y0, x1, y1, .. } = it { Some((*x0, *y0, *x1, *y1)) } else { None });
        let (across, down): (Vec<_>, Vec<_>) = rules.partition(|r| (r.1 - r.3).abs() < 0.01);
        let ends = |v: Vec<(f32, f32, f32, f32)>| v.iter().map(|r| r.1.max(r.3) - top).fold(0.0, f32::max);
        (ends(across), ends(down))
    };
    for exact in [false, true] {
        let (bottom, sides) = laid(Some(60.0), exact);
        assert!((58.0..62.0).contains(&bottom) && (58.0..62.0).contains(&sides), "exact {exact}: the box ends with the frame: {bottom}, {sides}");
    }
    let (bottom, _) = laid(None, false);
    assert!((2.0 * LINE..2.0 * LINE + 3.0).contains(&bottom), "without a height it ends with the text: {bottom}");
    let (bottom, sides) = laid(Some(20.0), true);
    assert!(bottom < 1.0 && sides < 21.0, "cut off with the text: {bottom}, {sides}");
}

/// A page break inside a frame does nothing: the frame is whole, and the text behind the break is on the line where it is. "Page
/// break before" on one of its paragraphs begins a new page for it and for the text after it.
#[test]
fn page_breaks_of_a_frames_paragraphs() {
    for frame in [on_page(300.0, 400.0), beside_text()] {
        let laid = |break_before: bool| {
            let mut d = doc(&[("Before", None), ("\u{c}Framed", Some(&frame)), (&long("After"), None)]);
            d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(break_before);
            let l = lay(&d);
            let framed = *lines(&l, usize::from(break_before), 1).first().unwrap();
            (
                [0, 1, 2].map(|block| l.caret(&Pos::body(block, 0)).unwrap().page),
                l.pages.len(),
                framed.y,
                lines(&l, usize::from(break_before), 1).len(),
            )
        };
        let (pages, count, y, n) = laid(false);
        assert_eq!((pages, count, n), ([0, 0, 0], 1, 1), "a break inside the frame does nothing");
        let (pages, count, y_after, n) = laid(true);
        assert_eq!((pages, count, n), ([0, 1, 1], 2, 1), "the frame begins a page with the text after it");
        if frame.v_anchor == "page" {
            near(y, 400.0, "the text behind the break is on the frame's first line");
            near(y_after, 400.0, "at the same place on its page");
        }
    }
}

/// The space after a paragraph whose mark is hidden is gone when a framed one follows, which goes on from no line.
#[test]
fn a_frame_follows_a_hidden_mark_without_the_space_after() {
    let frame = beside_text();
    let mut d = doc(&[("Before", None), ("Framed", Some(&frame)), (&long("After"), None)]);
    let before = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    before.props.space_after = Some(30.0);
    near(first(&lay(&d), 1).y, 72.0 + LINE + 30.0, "with a mark the space counts");
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.hidden = Some(true);
    let l = lay(&d);
    near(first(&l, 1).y, 72.0 + LINE, "with a hidden one it does not");
    near(first(&l, 2).y, 72.0 + LINE, "nor for the text beside the frame");
}

/// A frame at a place on the page makes room for itself above, which can push its own paragraph to the next page: the frame stays
/// where its room is. It is drawn there once, also when the columns of that paragraph are balanced, which takes several tries.
#[test]
fn a_frame_left_on_the_page_before_is_drawn_once() {
    let frame = TextFrame { wrap: "notBeside".into(), ..on_page(100.0, 80.0) };
    let mut left_behind = 0;
    for filler in 40..48 {
        let mut texts: Vec<(&str, Option<&TextFrame>)> = vec![("Filler", None); filler];
        let after = long("After");
        texts.extend([("Last", None), ("Before", None), ("Framed", Some(&frame)), (after.as_str(), None), ("End", None)]);
        let mut d = doc(&texts);
        let mut section = d.last_section.clone();
        d.para_mut(StoryRef::Body, &Path::top(filler)).unwrap().section = Some(Box::new(section.clone()));
        (section.start, section.columns) = (SectionStart::Continuous, Columns { count: 2, ..Default::default() });
        d.para_mut(StoryRef::Body, &Path::top(filler + 3)).unwrap().section = Some(Box::new(section));
        d.last_section.start = SectionStart::Continuous;
        let l = lay(&d);
        let drawn: Vec<usize> = (0..l.pages.len()).flat_map(|page| lines(&l, page, filler + 2).into_iter().map(move |_| page)).collect();
        assert_eq!(drawn.len(), 1, "{filler} lines above: the frame is drawn on pages {drawn:?}");
        left_behind += usize::from(drawn[0] < l.caret(&Pos::body(filler + 1, 0)).unwrap().page);
    }
    assert!(left_behind > 0, "setup: the frame stays on the page before its paragraph's");
}
