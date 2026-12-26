//! Which lines are beside the letters of a drop cap whose height a file says, and where they begin (as Word draws files with
//! the same letters).

use super::{in_wrap_test_font, lay};
use crate::{DocLayout, Placed};
use wordcraft_doc::props::{DropCapLetter, LineSpacing, ParaProps};
use wordcraft_doc::{Document, Paragraph, Path, para_block};

const LINE: f32 = 15.0;

fn paragraph(text: &str, set: impl Fn(&mut ParaProps)) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    (p.props.line_spacing, p.props.space_before, p.props.space_after) = (Some(LineSpacing::Exactly(LINE)), Some(0.0), Some(0.0));
    set(&mut p.props);
    p
}

fn document(paragraphs: Vec<Paragraph>) -> Document {
    crate::test_fonts();
    let mut d = Document::new();
    in_wrap_test_font(&mut d);
    d.body = paragraphs.into_iter().map(para_block).collect();
    d
}

/// Letters of 50 pt in a line `line` high.
fn letters(line: f32) -> impl Fn(&mut ParaProps) {
    move |p| {
        p.drop_cap = Some(3);
        p.drop_cap_letter = Some(DropCapLetter { letters: 1, size: 50.0, line, raise: 0.0, others: Vec::new() });
    }
}

/// Where the text of each line of the body paragraph `block` begins, from the column's edge.
fn starts(l: &DocLayout, block: usize) -> Vec<f32> {
    let of_block = |it: &Placed| match it {
        Placed::Lines { path, para, x, .. } if *path == Path::top(block) => {
            let letters = para.drop_cap.map_or(0, |(n, ..)| n);
            let first = |line: &crate::para::Line| line.cl_left(line.c0.max(letters)).unwrap_or(f32::NAN) + x - l.pages[0].body.x;
            Some(para.lines.iter().map(first).collect())
        }
        _ => None,
    };
    l.pages[0].items.iter().find_map(of_block).unwrap()
}

fn text() -> String {
    "The lines of this paragraph go around its large first letter as far as it goes. ".repeat(6)
}

/// A line is beside the letters as long as it begins above the end of their line, by however little.
#[test]
fn a_line_that_begins_above_the_letters_end_is_beside_them() {
    for (line, beside) in [(45.0, 3), (45.05, 4), (59.9, 4), (60.0, 4), (60.05, 5), (14.0, 1)] {
        let l = lay(&document(vec![paragraph(&text(), letters(line))]));
        let starts = starts(&l, 0);
        assert_eq!(starts.iter().filter(|x| **x > 10.0).count(), beside, "{line}: {starts:?}");
        assert!(starts[..beside].iter().all(|x| (x - starts[0]).abs() < 0.1), "{starts:?}");
    }
}

/// A paragraph that ends beside its letters leaves the room to the next one, whose lines begin beside them too.
#[test]
fn the_next_paragraph_goes_on_beside_the_letters_of_a_short_one() {
    for (line, beside) in [(45.0, 2), (45.05, 3), (75.0, 4)] {
        let l = lay(&document(vec![paragraph("Short", letters(line)), paragraph(&text(), |_| {})]));
        assert_eq!(starts(&l, 0).len(), 1);
        let after = starts(&l, 1);
        assert_eq!(after.iter().filter(|x| **x > 10.0).count(), beside, "{line}: {after:?}");
    }
}

/// The letters stand where the first line would begin; the other lines begin at their edge, the first one its indent further.
#[test]
fn the_first_line_indent_counts_for_the_letters_and_for_the_line_beside_them() {
    let l = lay(&document(vec![paragraph(&text(), |p| {
        letters(45.0)(p);
        p.indent_first = Some(20.0);
    })]));
    let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.clone()) } else { None }).unwrap();
    let letter = para.lines[0].cl_left(0).unwrap() + para.glyphs[para.clusters[0].g0 as usize].dx;
    assert!((letter - 20.0).abs() < 0.1, "the letter is at {letter}");
    let edge = 20.0 + para.drop_cap_w;
    let expected = [edge + 20.0, edge, edge, 0.0];
    let starts = starts(&l, 0);
    assert!(starts.iter().zip(expected).all(|(x, e)| (x - e).abs() < 0.1), "{starts:?} should be {expected:?}");
}
