//! A paragraph of an OpenDocument text that starts a column (`fo:break-before="column"`): the break
//! is before the paragraph, so all of it is in the next column, its space before, its background
//! and its lines too, as LibreOffice shows it (measured on small files with two columns). In a Word
//! document a column break is a character: what is before it, if nothing, is a line of its own in
//! the column it stands in.

use super::lay;
use crate::{DocLayout, Placed, StoryRef};
use wordcraft_doc::OdfLayout;
use wordcraft_doc::para::COLUMN_BREAK;
use wordcraft_doc::props::{Border, BorderStyle, Borders, Rgb};
use wordcraft_doc::section::Columns;
use wordcraft_doc::{Document, Path};

const SHADE: Rgb = Rgb(200, 220, 240);

/// Three paragraphs in two columns of 120 and 300 points, the second with a column break at its
/// start, a background and a line below; `odf` as an OpenDocument text has it.
fn page(odf: bool, columns: Columns) -> DocLayout {
    crate::test_fonts();
    let mut d = Document::from_text(&format!("One\n{COLUMN_BREAK}Two\nThree"));
    d.settings.odf = odf.then(OdfLayout::default);
    d.last_section.columns = columns;
    let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    p.props.space_before = Some(10.0);
    p.props.shading = Some(SHADE);
    let line = Border { style: BorderStyle::Single, width: 1.0, color: None, space: 1.0 };
    p.props.borders = Some(Borders { bottom: Some(line), ..Borders::default() });
    lay(&d)
}

fn unequal() -> Columns {
    Columns { count: 2, widths: vec![(120.0, 20.0), (300.0, 0.0)], ..Columns::default() }
}

/// The lines drawn of paragraph `at` on a page: where each piece starts, and how many it has.
fn pieces(l: &DocLayout, page: usize, at: usize) -> Vec<(f32, f32, usize)> {
    let of = |item: &Placed| match item {
        Placed::Lines { story: StoryRef::Body, path, x, y, l0, l1, .. } if *path == Path::top(at) => Some((*x, *y, l1 - l0)),
        _ => None,
    };
    l.pages[page].items.iter().filter_map(of).collect()
}

fn fills(l: &DocLayout) -> Vec<(f32, f32)> {
    let of = |item: &Placed| match item {
        Placed::Fill { rect, color } if *color == SHADE => Some((rect.x, rect.w)),
        _ => None,
    };
    l.pages[0].items.iter().filter_map(of).collect()
}

#[test]
fn a_paragraph_that_starts_a_column_is_all_in_it() {
    let l = page(true, unequal());
    let (one, two, three) = (pieces(&l, 0, 0), pieces(&l, 0, 1), pieces(&l, 0, 2));
    assert_eq!((one.len(), two.len(), three.len()), (1, 1, 1), "{two:?}");
    assert!((two[0].0 - one[0].0 - 140.0).abs() < 0.1 && two[0].2 == 1, "in the second column, with one line: {two:?}");
    assert!((three[0].0 - two[0].0).abs() < 0.1 && three[0].1 > two[0].1);
    // its background is there only, as wide as that column and the room that its line has beside it
    let fills = fills(&l);
    assert!(fills.iter().all(|(x, w)| (*x - two[0].0).abs() < 5.0 && (*w - 300.0).abs() < 9.0) && fills.len() == 1, "{fills:?}");
}

#[test]
fn a_column_break_of_a_word_document_leaves_its_line() {
    let l = page(false, unequal());
    let (one, two) = (pieces(&l, 0, 0), pieces(&l, 0, 1));
    assert_eq!(two.len(), 2, "a line in each column: {two:?}");
    assert!((two[0].0 - one[0].0).abs() < 0.1 && (two[1].0 - one[0].0 - 140.0).abs() < 0.1, "{two:?}");
    // the box of each piece has the width of its own column
    let mut widths: Vec<f32> = fills(&l).iter().map(|(_, w)| *w).collect();
    widths.sort_by(f32::total_cmp);
    assert!(widths.len() == 2 && (widths[0] - 120.0).abs() < 9.0 && (widths[1] - 300.0).abs() < 9.0, "{widths:?}");
}

#[test]
fn a_paragraph_that_starts_a_column_starts_a_page_where_there_is_one() {
    let l = page(true, Columns::default());
    assert_eq!(l.pages.len(), 2);
    assert_eq!((pieces(&l, 0, 1).len(), pieces(&l, 1, 1).len()), (0, 1));
}

#[test]
fn the_first_paragraph_of_a_column_does_not_leave_it() {
    crate::test_fonts();
    let mut d = Document::from_text(&format!("{COLUMN_BREAK}One\nTwo"));
    d.settings.odf = Some(OdfLayout::default());
    d.last_section.columns = unequal();
    let l = lay(&d);
    let (one, two) = (pieces(&l, 0, 0), pieces(&l, 0, 1));
    assert!(one.len() == 1 && (one[0].0 - two[0].0).abs() < 0.1, "nothing is above it: {one:?} {two:?}");
}
