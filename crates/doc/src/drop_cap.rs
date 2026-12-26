//! The large letters a paragraph begins with, as a file has them and as they are here.
//!
//! In a file they are a paragraph of their own: large letters in a frame, in one line that is as high
//! as those beside it. Here they belong to the text they begin, in its size, so that they are letters
//! like the others when the drop cap goes; [`ParaProps::drop_cap_letter`](crate::ParaProps) keeps what
//! the file said.

use crate::CharProps;
use crate::para::{OBJ, Run};
use crate::props::{DropCapLetter, LineSpacing};
use crate::{Document, Paragraph};

/// More letters than that at the beginning are no drop cap.
const MOST: usize = 32;
/// About how high a line is, and a capital letter, in parts of the size of the letters.
const LINE: f32 = 1.15;
const CAPITAL: f32 = 0.7;
/// Where the feet of the letters are in a line whose height is given, and in one that is as high as
/// they need, in parts of the line and of their size.
const FEET_OF_LINE: f32 = 0.8;
const FEET: f32 = 0.9;

impl Paragraph {
    /// Joins a drop cap of `letters` characters to the text it begins, as the file's joining of the
    /// frame and the paragraph after it has them. The count is the one of the frame: the letters can
    /// have the format of the text behind them, so the runs can't tell them apart. Letters without a
    /// size of their own get a size of zero, which the layout works out from the lines.
    pub fn settle_drop_cap_of(&mut self, letters: usize) {
        let stands = |p: &CharProps| (p.size, p.size_cs, p.position, p.spacing);
        if self.props.drop_cap.unwrap_or(0) == 0 {
            return;
        }
        let Some(end) = self.text.char_indices().nth(letters).map(|(i, _)| i) else { return };
        let Some(letter_count) = u8::try_from(letters).ok().filter(|n| (1..=MOST).contains(&usize::from(*n))) else { return };
        let own = stands(self.props_at(0));
        let text = stands(self.props_of_char(end));
        let (size, raise) = match own.0.filter(|size| size.is_finite() && *size > 0.0) {
            Some(size) => (size, own.2.filter(|p| p.is_finite()).unwrap_or(0.0)),
            None => (0.0, 0.0),
        };
        // The runs that begin in the letters take the text's format: the letters are the text's now.
        let mut at = 0;
        for run in self.runs.iter_mut() {
            if at >= end {
                break;
            }
            (run.props.size, run.props.size_cs, run.props.position, run.props.spacing) = text;
            at += run.len;
        }
        self.props.drop_cap_letter = Some(DropCapLetter { letters: letter_count, size, line: 0.0, raise });
        self.normalize();
        self.touch();
    }

    /// Gives the letters of a drop cap that a file had in a size and a place of their own those of
    /// the text behind them, and keeps their own in the paragraph's properties.
    pub fn settle_drop_cap(&mut self) {
        let stands = |r: &Run| (r.props.size, r.props.size_cs, r.props.position, r.props.spacing);
        if self.props.drop_cap.unwrap_or(0) == 0 {
            return;
        }
        let Some(own) = self.runs.first().map(stands) else { return };
        let large = self.runs.iter().take_while(|r| stands(r) == own).count();
        let (Some(size), Some(text)) = (own.0.filter(|size| size.is_finite() && *size > 0.0), self.runs.get(large).map(stands)) else { return };
        let len: usize = self.runs.iter().take(large).map(|r| r.len).sum();
        let letters = self.text.get(..len).map_or(0, |t| t.chars().count());
        let Some(letters) = u8::try_from(letters).ok().filter(|n| (1..=MOST).contains(&usize::from(*n))) else { return };
        for run in self.runs.iter_mut().take(large) {
            (run.props.size, run.props.size_cs, run.props.position, run.props.spacing) = text;
        }
        let raise = own.2.filter(|p| p.is_finite()).unwrap_or(0.0);
        self.props.drop_cap_letter = Some(DropCapLetter { letters, size, line: 0.0, raise });
        self.normalize();
        self.touch();
    }
}

impl Document {
    /// The large letters that `p` begins with, how many bytes of its text they are and how a file
    /// has them stand; about so where neither the file nor the layout said. `None` without any.
    pub fn drop_cap_letter(&self, p: &Paragraph) -> Option<(usize, DropCapLetter)> {
        let look = self.styles.resolve_para(&p.props);
        let own = look.drop_cap_letter;
        let most = own.map_or(1, |own| usize::from(own.letters));
        let letters: Vec<char> = p.text.chars().take(most).take_while(|c| !c.is_whitespace() && !c.is_control() && *c != OBJ).collect();
        let len: usize = letters.iter().map(|c| c.len_utf8()).sum();
        if look.drop_cap == 0 || len == 0 || len >= p.text.len() {
            return None;
        }
        let size = self.styles.resolve_char(p.props.style.as_deref(), &p.runs.first()?.props).size;
        let line = match look.line_spacing {
            LineSpacing::Multiple(lines) => size * LINE * lines,
            LineSpacing::AtLeast(points) => points.max(size * LINE),
            LineSpacing::Exactly(points) => points,
        };
        // From the top of the letters of the first line to the feet of those of the last.
        let (lines, before) = (f32::from(look.drop_cap), line * f32::from(look.drop_cap - 1));
        let known = own.unwrap_or(DropCapLetter { letters: 1, size: 0.0, line: 0.0, raise: 0.0 });
        let height = if known.line > 0.0 { known.line } else { line * lines };
        let (large, raise) = match known.size > 0.0 {
            true => (known.size, known.raise),
            false => (size + before / CAPITAL, (height * FEET_OF_LINE - before - size * FEET).min(0.0)),
        };
        let letters = u8::try_from(letters.len()).unwrap_or(u8::MAX);
        Some((len, DropCapLetter { letters, size: large, line: height, raise }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CharProps;

    /// A paragraph as its two in a file are put together: `letters` of `size`, and the text.
    fn joined(letters: &str, size: f32, raise: f32) -> Paragraph {
        let mut p = Paragraph::with_text(letters, CharProps { size: Some(size), position: Some(raise), bold: Some(true), ..Default::default() });
        p.append(Paragraph::with_text("nce upon a time", CharProps { size: Some(12.0), ..Default::default() }));
        p.props.drop_cap = Some(3);
        p
    }

    #[test]
    fn letters_take_the_size_of_their_text_and_keep_their_own_beside_it() {
        for letters in ["O", "\u{201c}O"] {
            let mut p = joined(letters, 57.5, -5.0);
            p.settle_drop_cap();
            assert_eq!(p.props.drop_cap_letter, Some(DropCapLetter { letters: letters.chars().count() as u8, size: 57.5, line: 0.0, raise: -5.0 }));
            let first = p.props_at(0).clone();
            assert_eq!((first.size, first.position, first.bold), (Some(12.0), None, Some(true)));
            // Once is enough.
            let settled = p.clone();
            p.settle_drop_cap();
            assert_eq!(p, settled);
        }
    }

    #[test]
    fn a_letter_without_a_size_of_its_own_is_as_high_as_its_lines() {
        let mut p = joined("O", 12.0, 0.0);
        for run in &mut p.runs {
            run.props = CharProps::default();
        }
        p.normalize();
        p.settle_drop_cap();
        assert_eq!(p.props.drop_cap_letter, None);
        let doc = Document::new();
        let told = |lines: u8| {
            let mut p = p.clone();
            p.props.drop_cap = Some(lines);
            doc.drop_cap_letter(&p).unwrap()
        };
        let ((len, two), (_, four)) = (told(2), told(4));
        assert_eq!((len, two.letters), (1, 1));
        assert!(two.size < four.size && two.line * 2.0 == four.line && four.raise <= 0.0, "{two:?} {four:?}");
        assert!(four.size > four.line, "{four:?}");
        // One without text behind it isn't any.
        let mut alone = Paragraph::with_text("O", CharProps::default());
        alone.props.drop_cap = Some(3);
        assert_eq!(doc.drop_cap_letter(&alone), None);
    }

    #[test]
    fn letters_of_a_frame_are_counted_where_it_is_joined() {
        // The letters have the format of the text behind them, so the count comes from the join.
        let mut p = Paragraph::with_text("\u{201c}A", CharProps::default());
        p.append(Paragraph::with_text("lpha text", CharProps { size: Some(12.0), ..Default::default() }));
        p.props.drop_cap = Some(2);
        p.settle_drop_cap_of(2);
        assert_eq!(p.props.drop_cap_letter, Some(DropCapLetter { letters: 2, size: 0.0, line: 0.0, raise: 0.0 }));
        assert_eq!(p.props_at(0).size, Some(12.0), "the letters take the text's size");
        let doc = Document::new();
        assert_eq!(doc.drop_cap_letter(&p).map(|(len, own)| (len, own.letters)), Some(("\u{201c}A".len(), 2)));
        // A count that leaves no text behind is no drop cap.
        let mut alone = Paragraph::with_text("\u{201c}A", CharProps::default());
        alone.props.drop_cap = Some(2);
        alone.settle_drop_cap_of(2);
        assert_eq!(alone.props.drop_cap_letter, None);
    }

    #[test]
    fn a_letter_that_a_file_sized_keeps_its_size() {
        let mut p = joined("O", 40.0, -3.0);
        p.settle_drop_cap();
        let doc = Document::new();
        let (_, told) = doc.drop_cap_letter(&p).unwrap();
        assert_eq!((told.size, told.raise), (40.0, -3.0));
        assert!(told.line > 0.0);
        p.props.drop_cap_letter = Some(DropCapLetter { line: 41.5, ..told });
        assert_eq!(doc.drop_cap_letter(&p).unwrap().1.line, 41.5);
    }
}
