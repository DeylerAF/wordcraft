//! The large letters a paragraph begins with, as a file has them and as they are here.
//!
//! In a file they are a paragraph of their own: large letters in a frame, in one line that is as high
//! as those beside it. Here they belong to the text they begin, in its size, so that they are letters
//! like the others when the drop cap goes; [`ParaProps::drop_cap_letter`](crate::ParaProps) keeps what
//! the file said.

use std::ops::Range;

use crate::CharProps;
use crate::bidi::is_complex_script;
use crate::para::{OBJ, Run};
use crate::props::{DropCapLetter, LineSpacing, OtherLetters};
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

/// Letters at the beginning of a paragraph, its drop cap, that look alike ([`Paragraph::letters_alike`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LettersAlike<'a> {
    /// Where they are in the text, in bytes.
    pub range: Range<usize>,
    /// Their size and place, when they are not those of the drop cap.
    pub other: Option<&'a OtherLetters>,
    /// Whether they are in the font of the drop cap: one that has none of its own.
    pub in_font: bool,
}

/// The size and the place of `letters` in a frame: `None` as size where only the style says one. Those of a
/// complex script have the size that a look has for them.
fn stand(letters: &str, p: &CharProps) -> (Option<f32>, f32) {
    let complex = p.rtl == Some(true) || p.cs == Some(true) || letters.chars().any(is_complex_script);
    let size = if complex { p.size_cs.or(p.size) } else { p.size };
    (size.filter(|size| size.is_finite() && *size > 0.0), p.position.filter(|p| p.is_finite()).unwrap_or(0.0))
}

impl Paragraph {
    /// The first `len` bytes, the letters of a drop cap that stands as `own` says, in pieces that look
    /// alike, each in one run.
    pub fn letters_alike<'a>(&self, len: usize, own: Option<&'a DropCapLetter>) -> Vec<LettersAlike<'a>> {
        let letters = self.text.get(..len).unwrap_or("");
        let mut parts: Vec<(Range<usize>, Option<&'a OtherLetters>)> = Vec::new();
        let mut done = 0;
        for other in own.map_or(&[][..], |own| &own.others).iter().filter(|other| !other.text.is_empty()) {
            // Where they were, or behind those before them when some were typed there or taken away.
            let was = letters.char_indices().nth(usize::from(other.at)).map(|(i, _)| i);
            let still = was.filter(|at| *at >= done && letters.get(*at..).is_some_and(|rest| rest.starts_with(&other.text)));
            let now = || letters.get(done..).and_then(|rest| rest.find(&other.text)).map(|at| done + at);
            let Some(at) = still.or_else(now) else { continue };
            parts.push((done..at, None));
            done = at + other.text.len();
            parts.push((at..done, Some(other)));
        }
        parts.push((done..letters.len(), None));
        let font = self.runs.first().map(|run| &run.props.font);
        let mut out = Vec::new();
        for (run, props) in self.run_ranges().take_while(|(run, _)| run.start < letters.len()) {
            for (part, other) in &parts {
                let range = run.start.max(part.start)..run.end.min(part.end);
                if !range.is_empty() {
                    out.push(LettersAlike { range, other: *other, in_font: Some(&props.font) == font });
                }
            }
        }
        out
    }

    /// Joins a drop cap of `letters` characters to the text it begins, as the file's joining of the
    /// frame and the paragraph after it has them. The count is the one of the frame: the letters can
    /// have the format of the text behind them, so the runs can't tell them apart. Letters without a
    /// size of their own get a size of zero, which the layout works out from the lines. Where they are of
    /// several sizes, the drop cap has the largest, and the others keep theirs beside it.
    pub fn settle_drop_cap_of(&mut self, letters: usize) {
        let stands = |p: &CharProps| (p.size, p.size_cs, p.position, p.spacing);
        if self.props.drop_cap.unwrap_or(0) == 0 {
            return;
        }
        let Some(end) = self.text.char_indices().nth(letters).map(|(i, _)| i) else { return };
        let Some(letter_count) = u8::try_from(letters).ok().filter(|n| (1..=MOST).contains(&usize::from(*n))) else { return };
        let text = stands(self.props_of_char(end));
        let own: Vec<(Range<usize>, (Option<f32>, f32))> = self
            .run_ranges()
            .take_while(|(run, _)| run.start < end)
            .map(|(run, props)| (run.start..run.end.min(end), props))
            .map(|(range, props)| (range.clone(), stand(self.text.get(range).unwrap_or(""), props)))
            .collect();
        let largest = own.iter().filter(|(_, (size, _))| size.is_some()).map(|(_, own)| *own).reduce(|a, b| if b.0 > a.0 { b } else { a });
        let mut others: Vec<OtherLetters> = Vec::new();
        for (range, (size, raise)) in own.into_iter().filter(|(_, own)| largest.is_some_and(|largest| *own != largest)) {
            let (Some(before), Some(own)) = (self.text.get(..range.start), self.text.get(range)) else { continue };
            let at = before.chars().count();
            match others.last_mut() {
                Some(last) if (last.size, last.raise) == (size, raise) && usize::from(last.at) + last.text.chars().count() == at => {
                    last.text.push_str(own)
                }
                _ => others.push(OtherLetters { at: u8::try_from(at).unwrap_or(u8::MAX), text: own.to_string(), size, raise }),
            }
        }
        let (size, raise) = largest.map_or((0.0, 0.0), |(size, raise)| (size.unwrap_or(0.0), raise));
        // The runs that begin in the letters take the text's format: the letters are the text's now.
        let mut at = 0;
        for run in self.runs.iter_mut() {
            if at >= end {
                break;
            }
            (run.props.size, run.props.size_cs, run.props.position, run.props.spacing) = text;
            at += run.len;
        }
        self.props.drop_cap_letter = Some(DropCapLetter { letters: letter_count, size, line: 0.0, raise, others });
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
        let Some(first) = self.runs.first() else { return };
        let large = self.runs.iter().take_while(|r| stands(r) == stands(first)).count();
        let len: usize = self.runs.iter().take(large).map(|r| r.len).sum();
        let letters = self.text.get(..len).unwrap_or("");
        let ((Some(size), raise), Some(text)) = (stand(letters, &first.props), self.runs.get(large).map(stands)) else { return };
        let Some(letters) = u8::try_from(letters.chars().count()).ok().filter(|n| (1..=MOST).contains(&usize::from(*n))) else { return };
        for run in self.runs.iter_mut().take(large) {
            (run.props.size, run.props.size_cs, run.props.position, run.props.spacing) = text;
        }
        self.props.drop_cap_letter = Some(DropCapLetter { letters, size, line: 0.0, raise, others: Vec::new() });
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
        let most = own.as_ref().map_or(1, |own| usize::from(own.letters));
        let letters: Vec<char> = p.text.chars().take(most).take_while(|c| !c.is_whitespace() && !c.is_control() && *c != OBJ).collect();
        let len: usize = letters.iter().map(|c| c.len_utf8()).sum();
        if look.drop_cap == 0 || len == 0 || len >= p.text.len() {
            return None;
        }
        let text = self.styles.resolve_char(p.props.style.as_deref(), &p.runs.first()?.props);
        let size = if letters.iter().any(|c| text.uses_complex(*c)) { text.size_cs } else { text.size };
        let line = match look.line_spacing {
            LineSpacing::Multiple(lines) => size * LINE * lines,
            LineSpacing::AtLeast(points) => points.max(size * LINE),
            LineSpacing::Exactly(points) => points,
        };
        // From the top of the letters of the first line to the feet of those of the last.
        let (lines, before) = (f32::from(look.drop_cap), line * f32::from(look.drop_cap - 1));
        let known = own.unwrap_or(DropCapLetter { letters: 1, size: 0.0, line: 0.0, raise: 0.0, others: Vec::new() });
        let height = if known.line > 0.0 { known.line } else { line * lines };
        let (large, raise) = match known.size > 0.0 {
            true => (known.size, known.raise),
            false => (size + before / CAPITAL, (height * FEET_OF_LINE - before - size * FEET).min(0.0)),
        };
        let letters = u8::try_from(letters.len()).unwrap_or(u8::MAX);
        Some((len, DropCapLetter { letters, size: large, line: height, raise, others: known.others }))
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
            assert_eq!(
                p.props.drop_cap_letter,
                Some(DropCapLetter { letters: letters.chars().count() as u8, size: 57.5, line: 0.0, raise: -5.0, others: Vec::new() })
            );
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
        assert_eq!(p.props.drop_cap_letter, Some(DropCapLetter { letters: 2, size: 0.0, line: 0.0, raise: 0.0, others: Vec::new() }));
        assert_eq!(p.props_at(0).size, Some(12.0), "the letters take the text's size");
        let doc = Document::new();
        assert_eq!(doc.drop_cap_letter(&p).map(|(len, own)| (len, own.letters)), Some(("\u{201c}A".len(), 2)));
        // A count that leaves no text behind is no drop cap.
        let mut alone = Paragraph::with_text("\u{201c}A", CharProps::default());
        alone.props.drop_cap = Some(2);
        alone.settle_drop_cap_of(2);
        assert_eq!(alone.props.drop_cap_letter, None);
    }

    /// Letters of several looks, as `(text, size, raise)`, joined to a text of 12 points.
    fn of_several(letters: &[(&str, Option<f32>, Option<f32>)]) -> Paragraph {
        let mut p = Paragraph::new();
        for (text, size, position) in letters {
            p.append(Paragraph::with_text(text, CharProps { size: *size, position: *position, ..Default::default() }));
        }
        p.append(Paragraph::with_text("nce upon a time", CharProps { size: Some(12.0), ..Default::default() }));
        p.props.drop_cap = Some(3);
        p.settle_drop_cap_of(letters.iter().map(|(text, ..)| text.chars().count()).sum());
        p
    }

    #[test]
    fn letters_of_several_sizes_keep_theirs_beside_the_largest() {
        let other = |at, text: &str, size, raise| OtherLetters { at, text: text.into(), size, raise };
        type Case<'a> = (&'a [(&'a str, Option<f32>, Option<f32>)], (f32, f32), Vec<OtherLetters>);
        let cases: [Case; 5] = [
            (&[("\u{201c}", Some(20.0), None), ("O", Some(57.5), Some(-5.0))], (57.5, -5.0), vec![other(0, "\u{201c}", Some(20.0), 0.0)]),
            (&[("O", Some(57.5), None), ("\u{2019}", None, None)], (57.5, 0.0), vec![other(1, "\u{2019}", None, 0.0)]),
            // (Two runs that stand alike are one.)
            (
                &[("\u{ab}", Some(20.0), Some(9.0)), ("\u{a0}", Some(20.0), Some(9.0)), ("O", Some(40.0), None), ("\u{bb}", Some(20.0), Some(9.0))],
                (40.0, 0.0),
                vec![other(0, "\u{ab}\u{a0}", Some(20.0), 9.0), other(3, "\u{bb}", Some(20.0), 9.0)],
            ),
            (&[("Th", Some(40.0), None), ("e", Some(40.0), None)], (40.0, 0.0), Vec::new()),
            (&[("Th", None, None), ("e", None, None)], (0.0, 0.0), Vec::new()),
        ];
        for (letters, (size, raise), others) in cases {
            let p = of_several(letters);
            let own = p.props.drop_cap_letter.clone().unwrap();
            assert_eq!((own.size, own.raise, &own.others), (size, raise, &others), "{letters:?}");
            assert!(p.runs.iter().all(|run| (run.props.size, run.props.position) == (Some(12.0), None)), "{letters:?}: they are the text's");
        }
    }

    #[test]
    fn letters_alike_are_told_by_their_runs_and_by_what_a_file_said() {
        let mut p = of_several(&[("\u{201c}", Some(20.0), None), ("On", Some(57.5), None)]);
        let own = p.props.drop_cap_letter.clone().unwrap();
        let pieces = |p: &Paragraph| -> Vec<(String, Option<f32>, bool)> {
            let len = p.text.char_indices().nth(3).unwrap().0;
            let piece = |a: LettersAlike| (p.text[a.range].to_string(), a.other.and_then(|other| other.size), a.in_font);
            p.letters_alike(len, Some(&own)).into_iter().map(piece).collect()
        };
        assert_eq!(pieces(&p), [("\u{201c}".to_string(), Some(20.0), true), ("On".to_string(), None, true)]);
        // Another colour and another font are pieces of their own.
        let look = |props: &mut CharProps| props.font = Some("Georgia".into());
        p.format("\u{201c}O".len(), "\u{201c}On".len(), &look).unwrap();
        assert_eq!(pieces(&p), [("\u{201c}".to_string(), Some(20.0), true), ("O".to_string(), None, true), ("n".to_string(), None, false)]);
        // What was typed in the place of a letter is as large as the others.
        let after = |text: &str| Paragraph { props: p.props.clone(), ..Paragraph::with_text(text, CharProps::default()) };
        assert_eq!(pieces(&after("\u{2018}On upon")), [("\u{2018}On".to_string(), None, true)]);
        // A smaller letter stays one where others were typed before it or taken away.
        assert_eq!(
            pieces(&after("X\u{201c}Once")),
            [("X".to_string(), None, true), ("\u{201c}".to_string(), Some(20.0), true), ("O".to_string(), None, true)]
        );
        let two = of_several(&[("\u{201c}", Some(20.0), None), ("A", Some(57.5), None), ("n", Some(40.0), None)]);
        let own = two.props.drop_cap_letter.clone().unwrap();
        let sizes = |text: &str| -> Vec<(String, Option<f32>)> {
            let (p, len) = (after(text), text.char_indices().nth(3).unwrap().0);
            p.letters_alike(len, Some(&own)).into_iter().map(|a| (text[a.range].to_string(), a.other.and_then(|other| other.size))).collect()
        };
        assert_eq!(sizes("\u{201c}nce upon"), [("\u{201c}".to_string(), Some(20.0)), ("n".to_string(), Some(40.0)), ("c".to_string(), None)]);
        assert_eq!(sizes("And so"), [("A".to_string(), None), ("n".to_string(), Some(40.0)), ("d".to_string(), None)]);
    }

    #[test]
    fn letters_of_a_complex_script_have_the_size_that_a_look_has_for_them() {
        // (The letters, their look, the size of the drop cap and of a smaller one in it.)
        let look = |size, size_cs| CharProps { size, size_cs, ..Default::default() };
        let of = |pieces: &[(&str, CharProps)]| {
            let mut p = Paragraph::new();
            for (text, props) in pieces {
                p.append(Paragraph::with_text(text, props.clone()));
            }
            p.append(Paragraph::with_text("\u{5dc}\u{5d5}\u{5dd}", look(Some(11.0), Some(14.0))));
            p.props.drop_cap = Some(3);
            p
        };
        let two = [("\u{ab}", CharProps { rtl: Some(true), ..look(Some(11.0), Some(30.0)) }), ("\u{5e9}", look(Some(11.0), Some(57.5)))];
        let mut p = of(&two);
        p.settle_drop_cap_of(2);
        let own = p.props.drop_cap_letter.clone().unwrap();
        assert_eq!((own.size, own.others.first().map(|other| other.size)), (57.5, Some(Some(30.0))));
        assert_eq!((p.props_at(0).size, p.props_at(0).size_cs), (Some(11.0), Some(14.0)), "the letters are the text's");
        let mut one = of(&two[1..]);
        one.settle_drop_cap();
        assert_eq!(one.props.drop_cap_letter.map(|own| own.size), Some(57.5));
        // Without one for them they have that of the others.
        let mut plain = of(&[("\u{5e9}", look(Some(57.5), None))]);
        plain.settle_drop_cap();
        assert_eq!(plain.props.drop_cap_letter.map(|own| own.size), Some(57.5));
        // As high as their lines, it is the size of the text of their script that counts.
        let mut lines = Paragraph::with_text("\u{5e9}\u{5dc}\u{5d5}\u{5dd}", look(Some(11.0), Some(28.0)));
        lines.props.drop_cap = Some(3);
        let (_, own) = Document::new().drop_cap_letter(&lines).unwrap();
        assert!(own.size > 28.0 * 3.0, "{own:?}");
    }

    #[test]
    fn a_letter_that_a_file_sized_keeps_its_size() {
        let mut p = joined("O", 40.0, -3.0);
        p.settle_drop_cap();
        let doc = Document::new();
        let (_, told) = doc.drop_cap_letter(&p).unwrap();
        assert_eq!((told.size, told.raise), (40.0, -3.0));
        assert!(told.line > 0.0);
        p.props.drop_cap_letter = Some(DropCapLetter { line: 41.5, ..told.clone() });
        assert_eq!(doc.drop_cap_letter(&p).unwrap().1.line, 41.5);
    }
}
