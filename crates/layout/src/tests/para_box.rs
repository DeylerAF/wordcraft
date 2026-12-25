//! A paragraph's shading and borders beside floating objects: where its text can go, over the
//! whole height of the rows beside them (Word).

use super::{lay, picture};
use crate::*;
use wordcraft_doc::para::{Anchor, Float, Wrap, WrapText};
use wordcraft_doc::props::{Borders, ParaProps};
use wordcraft_doc::{Pos, para_block};

const SHADE: Rgb = Rgb(0xDD, 0xEB, 0xF7);
/// The left edge of the text column, and its right one.
const COLUMN: (f32, f32) = (72.0, 540.0);

fn boxed(p: &mut ParaProps) {
    let line = Border { space: 4.0, ..Border::single(1.0) };
    p.shading = Some(SHADE);
    p.borders = Some(Borders { top: Some(line), bottom: Some(line), left: Some(line), right: Some(line), ..Default::default() });
}

/// Paragraphs as `look` has them, the first with a picture of 90 × 44 pt at `x`, 20 pt below its top.
fn beside(paragraphs: usize, x: f32, float: Float, look: impl Fn(&mut ParaProps)) -> DocLayout {
    let mut doc = Document::from_text("");
    let text = "Words go beside the picture as far as they can. ".repeat(9);
    doc.body = (0..paragraphs)
        .map(|_| {
            let mut p = Paragraph::with_text(&text, Default::default());
            look(&mut p.props);
            para_block(p)
        })
        .collect();
    let float = Float { h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, y: 20.0, dist: 9.0, ..float };
    doc.insert_object(&Pos::body(0, 0), picture(90.0, 44.0, float), &Default::default()).unwrap();
    lay(&doc)
}

fn square() -> Float {
    Float { wrap: Wrap::Square, ..Default::default() }
}

/// The first paragraph's rows as (top, bottom, what its lines leave free between two of them).
fn rows(l: &DocLayout, i: usize) -> Vec<(f32, f32, Vec<(f32, f32)>)> {
    let mut at = l.pages[0].items.iter().filter_map(|it| if let Placed::Lines { para, x, y, .. } = it { Some((para, *x, *y)) } else { None });
    let (para, x, y) = at.nth(i).unwrap();
    let mut out: Vec<(f32, f32, Vec<(f32, f32)>)> = Vec::new();
    for line in &para.lines {
        let span = (x + line.left, x + line.right);
        match out.last_mut() {
            Some(row) if line.beside => row.2.push(span),
            _ => out.push((y + line.top, y + line.top + line.height, vec![span])),
        }
    }
    out
}

fn shaded(l: &DocLayout, x: f32, y: f32) -> bool {
    l.pages[0].items.iter().any(|it| matches!(it, Placed::Fill { rect, color } if *color == SHADE && rect.contains(Point::new(x, y))))
}

/// The stretches of height that the vertical lines of the borders at `x` take.
fn sides(l: &DocLayout, x: f32) -> Vec<(f32, f32)> {
    let line = |it: &Placed| match it {
        Placed::Rule { x0, x1, y0, y1, .. } if x0 == x1 && (x0 - x).abs() < 1.0 => Some((*y0, *y1)),
        _ => None,
    };
    l.pages[0].items.iter().filter_map(line).collect()
}

#[test]
fn a_shade_is_where_the_text_can_go() {
    let l = beside(1, 180.0, square(), boxed);
    let rows = rows(&l, 0);
    let (gap_left, gap_right) = (COLUMN.0 + 171.0, COLUMN.0 + 279.0);
    let narrow: Vec<_> = rows.iter().filter(|r| r.2.len() == 2).collect();
    assert!(narrow.len() >= 3 && narrow.len() + 2 <= rows.len(), "{rows:?}");
    for (top, bottom, spans) in &rows {
        let middle = (top + bottom) / 2.0;
        for y in [top + 0.1, middle, bottom - 0.1] {
            assert!(
                shaded(&l, COLUMN.0 - 3.0, y) && shaded(&l, gap_left - 0.5, y) && shaded(&l, gap_right + 0.5, y) && shaded(&l, COLUMN.1 + 3.0, y)
            );
            assert_eq!(shaded(&l, (gap_left + gap_right) / 2.0, y), spans.len() == 1, "{y}");
        }
    }
    // The picture takes nothing of the sides.
    let (top, bottom) = (rows[0].0, rows.last().unwrap().1);
    for x in [COLUMN.0 - 4.5, COLUMN.1 + 4.5] {
        let side = sides(&l, x);
        assert!(side.len() == 1 && side[0].0 < top && side[0].1 > bottom, "{side:?}");
    }
}

#[test]
fn a_side_line_ends_where_an_object_takes_the_side() {
    let l = beside(1, 378.0, square(), boxed);
    let rows = rows(&l, 0);
    let narrow: Vec<_> = rows.iter().filter(|r| r.2[0].1 < COLUMN.1 - 1.0).collect();
    let (from, to) = (narrow.first().unwrap().0, narrow.last().unwrap().1);
    let side = sides(&l, COLUMN.1 + 4.5);
    assert_eq!(side.len(), 2, "{side:?}");
    assert!((side[0].1 - from).abs() < 0.01 && (side[1].0 - to).abs() < 0.01, "{side:?} {from} {to}");
    assert_eq!(sides(&l, COLUMN.0 - 4.5).len(), 1);
    assert!(!shaded(&l, COLUMN.1 - 1.0, (from + to) / 2.0) && !shaded(&l, COLUMN.1 + 3.0, (from + to) / 2.0));
    assert!(shaded(&l, COLUMN.0 + 368.0, (from + to) / 2.0));

    // One that keeps no text away takes nothing of them.
    let behind = beside(1, 378.0, Float { wrap: Wrap::BehindText, ..Default::default() }, boxed);
    assert_eq!(sides(&behind, COLUMN.1 + 4.5).len(), 1);
}

#[test]
fn a_line_above_or_below_stops_at_an_object() {
    let under = |p: &mut ParaProps| {
        boxed(p);
        let bottom = p.borders.and_then(|b| b.bottom);
        (p.shading, p.borders) = (None, Some(Borders { bottom, ..Default::default() }));
    };
    let ends = |l: &DocLayout| {
        let line = |it: &Placed| match it {
            Placed::Rule { x0, x1, y0, y1, .. } if y0 == y1 => Some((*x0, *x1)),
            _ => None,
        };
        l.pages[0].items.iter().filter_map(line).collect::<Vec<_>>()
    };
    let mut doc = Document::from_text("A heading");
    let float = Float { h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 378.0, dist: 9.0, ..square() };
    doc.insert_object(&Pos::body(0, 0), picture(90.0, 44.0, float), &Default::default()).unwrap();
    doc.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &under).unwrap();
    let short = ends(&lay(&doc));
    assert_eq!(short.len(), 1);
    assert!((short[0].1 - (COLUMN.0 + 369.0)).abs() < 0.01 && short[0].0 <= COLUMN.0, "{short:?}");
}

#[test]
fn text_on_one_side_has_its_shade_on_one_side() {
    let l = beside(1, 180.0, Float { wrap_text: WrapText::Left, ..square() }, boxed);
    let rows = rows(&l, 0);
    let row = rows.iter().find(|r| r.2[0].1 < COLUMN.1 - 1.0).unwrap();
    let y = (row.0 + row.1) / 2.0;
    assert!(shaded(&l, COLUMN.0 + 1.0, y) && !shaded(&l, COLUMN.1 - 1.0, y));
}

#[test]
fn the_room_an_object_takes_between_rows_has_no_shade() {
    let l = beside(1, 180.0, Float { wrap: Wrap::TopAndBottom, ..Default::default() }, boxed);
    let rows = rows(&l, 0);
    let apart = rows.windows(2).find(|w| w[1].0 > w[0].1 + 1.0).unwrap();
    let y = (apart[0].1 + apart[1].0) / 2.0;
    assert!(!shaded(&l, COLUMN.0 + 1.0, y) && shaded(&l, COLUMN.0 + 1.0, apart[0].1 - 0.1) && shaded(&l, COLUMN.0 + 1.0, apart[1].0 + 0.1));
    assert_eq!(sides(&l, COLUMN.0 - 4.5).len(), 2);
}

/// Paragraphs with one shade are one area, with no edge between them, beside a picture too.
#[test]
fn shaded_paragraphs_beside_an_object_are_one_area() {
    let shade = |p: &mut ParaProps| (p.shading, p.space_before, p.space_after) = (Some(SHADE), Some(0.0), Some(0.0));
    let l = beside(3, 180.0, square(), shade);
    let fills: Vec<Rect> = l.pages[0].items.iter().filter_map(|it| if let Placed::Fill { rect, .. } = it { Some(*rect) } else { None }).collect();
    let edges = rows(&l, 1);
    let (second, third) = (edges[0].0, edges.last().unwrap().1);
    for y in [second, third] {
        // Some fill goes over the edge at both sides of the page.
        for x in [COLUMN.0 + 1.0, COLUMN.1 - 1.0] {
            assert!(fills.iter().any(|r| r.x <= x && r.right() >= x && r.y < y - 1.0 && r.bottom() > y + 1.0), "{x} {y} {fills:?}");
        }
    }
    // Where two of them meet, another lies over the edge.
    let row = rows(&l, 0).into_iter().find(|r| r.2.len() == 2).unwrap();
    assert!(fills.iter().any(|r| r.x <= COLUMN.0 && r.right() < COLUMN.1 && r.y < row.0 - 1.0 && r.bottom() > row.0 + 1.0), "{fills:?}");
}
