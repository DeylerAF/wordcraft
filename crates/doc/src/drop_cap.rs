//! The large letters a paragraph begins with, as a file has them and as they are here.
//!
//! In a file they are a paragraph of their own: large letters in a frame, in one line that is as high
//! as those beside it. Here they belong to the text they begin, in its size, so that they are letters
//! like the others when the drop cap goes; [`ParaProps::drop_cap_letter`](crate::ParaProps) keeps what
//! the file said. A reader leaves them in their frame ([`TextFrame::cap`]) and has them put to their
//! text at the end ([`Document::join_drop_caps`]), and a writer parts them from it again
//! ([`Document::split_drop_cap`]).

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use crate::bidi::is_complex_script;
use crate::para::{InlineObject, OBJ, Run};
use crate::props::{DropCapLetter, FrameCap, LineSpacing, NumRef, OtherLetters, TextAlignment, TextFrame};
use crate::resolve::MAX_DROP_CAP_DISTANCE;
use crate::styles::StyleSheet;
use crate::{Block, Blocks, CharProps, Document, ParaProps, Paragraph, PartKind, para_block};

/// More letters than that at the beginning are no drop cap.
const MOST: usize = 32;
/// How far tables in tables are looked into.
const MAX_DEPTH: usize = 16;
/// About how high a line is, and a capital letter, in parts of the size of the letters.
const LINE: f32 = 1.15;
const CAPITAL: f32 = 0.7;
/// Where the feet of the letters are in a line whose height is given, and in one that is as high as
/// they need, in parts of the line and of their size.
const FEET_OF_LINE: f32 = 0.8;
const FEET: f32 = 0.9;
/// The largest letters and the highest line that a file can have, and how far it can raise a letter, in points.
const MAX_SIZE: f32 = 1638.0;
const MAX_LINE: f32 = 1584.0;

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

/// Whether an object only marks a place in the text, as where a bookmark begins: it is in the way of no letters.
fn marks_a_place(object: &InlineObject) -> bool {
    use InlineObject as O;

    matches!(
        object,
        O::BookmarkStart { .. } | O::BookmarkEnd { .. } | O::CommentStart { .. } | O::CommentEnd { .. } | O::PermStart { .. } | O::PermEnd { .. }
    )
}

/// What a content control has at its ends.
fn bounds_a_control(object: &InlineObject) -> bool {
    matches!(object, InlineObject::ControlStart { .. } | InlineObject::ControlEnd)
}

impl Paragraph {
    /// How far the first `most` letters reach, in bytes, and how many they are: those before the first space, break or
    /// object. Marks of places, as those of a bookmark, are passed over before the letters and among them; so is the
    /// beginning of a content control around them alone, or around whole paragraphs. What ends right behind the last
    /// letter ends with it. `None` without a letter.
    fn first_letters(&self, most: usize) -> Option<(usize, usize)> {
        use InlineObject as O;

        let (mut len, mut count) = (0, 0);
        // The controls that began among them, and whether each is one of whole paragraphs.
        let mut open: Vec<bool> = Vec::new();
        let mut objects = self.objects.iter();
        for (at, c) in self.text.char_indices() {
            let end = at + c.len_utf8();
            if c != OBJ {
                // (French sets a space that is no break inside its quotation marks.)
                let gap = c.is_whitespace() && (count == 0 || !matches!(c, '\u{a0}' | '\u{202f}'));
                if count == most || gap || c.is_control() {
                    break;
                }
                (len, count) = (end, count + 1);
                continue;
            }
            match objects.next() {
                Some(O::ControlStart { control }) if count < most => open.push(control.block),
                Some(O::ControlEnd) => {
                    if open.pop().is_some() && count > 0 || count > 0 && len == at {
                        len = end;
                    }
                }
                Some(O::BookmarkEnd { .. } | O::CommentEnd { .. } | O::PermEnd { .. }) if count > 0 && len == at => len = end,
                Some(object) if marks_a_place(object) => {}
                _ => break,
            }
        }
        (count > 0 && (open.is_empty() || self.controls_go_on(len, open))).then_some((len, count))
    }

    /// Whether the content controls `open` at `from`, each with whether it is one of whole paragraphs, go on to the end of the
    /// paragraph or past it: around the letters of a drop cap and the text behind them there can be no other.
    fn controls_go_on(&self, from: usize, mut open: Vec<bool>) -> bool {
        let rest = self.text.get(from..).unwrap_or("");
        let mut objects = self.objects.iter().skip(self.objects_before(from));
        let mut inner = 0_usize;
        for (at, _) in rest.char_indices().filter(|(_, c)| *c == OBJ) {
            match objects.next() {
                Some(InlineObject::ControlStart { .. }) => inner += 1,
                Some(InlineObject::ControlEnd) if inner > 0 => inner -= 1,
                Some(InlineObject::ControlEnd) => {
                    if open.pop() != Some(true) || self.has_text_from(from + at) {
                        return false;
                    }
                    if open.is_empty() {
                        break;
                    }
                }
                _ => {}
            }
        }
        true
    }

    /// Whether there is more than marks from byte `from` on.
    fn has_text_from(&self, from: usize) -> bool {
        let rest = self.text.get(from..).unwrap_or("");
        rest.chars().any(|c| c != OBJ)
            || !rest.is_empty() && self.objects.iter().skip(self.objects_before(from)).any(|o| !marks_a_place(o) && !bounds_a_control(o))
    }

    /// Whether it begins with a letter that could be a drop cap: past the marks before it, and with no content control
    /// around it that goes on behind it.
    pub fn begins_with_letter(&self) -> bool {
        self.first_letters(1).is_some()
    }

    /// The letters that are the paragraph's drop cap when it has one, standing as `own` says ([`ParaProps::drop_cap_letter`]):
    /// how far they reach, in bytes, and how many they are. One letter, or as many as the file had. `None` where the
    /// paragraph begins with no letter, and where no text comes behind them.
    pub fn drop_cap_letters(&self, own: Option<&DropCapLetter>) -> Option<(usize, usize)> {
        let most = own.map_or(1, |own| usize::from(own.letters));
        self.first_letters(most).filter(|(len, _)| self.has_text_from(*len))
    }

    /// The first `len` bytes, the letters of a drop cap that stands as `own` says, in pieces that look
    /// alike, each in one run and without a mark in it.
    pub fn letters_alike<'a>(&self, len: usize, own: Option<&'a DropCapLetter>) -> Vec<LettersAlike<'a>> {
        // The letters alone, and where each is in the text.
        let places: Vec<(usize, char)> = self.text.get(..len).unwrap_or("").char_indices().filter(|(_, c)| *c != OBJ).collect();
        let letters: String = places.iter().map(|(_, c)| c).collect();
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
        let first = places.first().map(|(at, _)| &self.props_of_char(*at).font);
        let mut out: Vec<LettersAlike> = Vec::new();
        // The run and the part of the piece being put together.
        let mut last = None;
        let mut runs = self.run_ranges().enumerate();
        let mut run = runs.next();
        for ((at, c), (i, _)) in places.iter().zip(letters.char_indices()) {
            while run.as_ref().is_some_and(|(_, (range, _))| range.end <= *at) {
                run = runs.next();
            }
            let Some((n, (_, props))) = &run else { break };
            let Some((part, (_, other))) = parts.iter().enumerate().find(|(_, (range, _))| range.contains(&i)) else { continue };
            let end = at + c.len_utf8();
            match out.last_mut() {
                Some(piece) if piece.range.end == *at && last == Some((*n, part)) => piece.range.end = end,
                _ => out.push(LettersAlike { range: *at..end, other: *other, in_font: Some(&props.font) == first }),
            }
            last = Some((*n, part));
        }
        out
    }

    /// Gives the first `count` letters, which reach to byte `len` and were in a frame of their own, the format of the text
    /// behind them, and keeps their own in the paragraph's properties. The count is the one of the frame: the letters can
    /// have the format of the text behind them, so the runs can't tell them apart. Where they are of several sizes, the drop cap has the
    /// largest, and the others keep theirs beside it. `line` is the height of the frame's line, 0 when it isn't known.
    fn settle_letters(&mut self, (len, count): (usize, usize), line: f32) {
        let stands = |p: &CharProps| (p.size, p.size_cs, p.position, p.spacing);
        let Some(count) = u8::try_from(count).ok().filter(|n| (1..=MOST).contains(&usize::from(*n))) else { return };
        let text = stands(self.props_of_char(self.first_of_text(len)));
        let mut others: Vec<OtherLetters> = Vec::new();
        let own: Vec<(Range<usize>, (Option<f32>, f32))> = self
            .letters_alike(len, None)
            .into_iter()
            .map(|piece| (piece.range.clone(), stand(self.text.get(piece.range.clone()).unwrap_or(""), self.props_of_char(piece.range.start))))
            .collect();
        let largest = own.iter().filter(|(_, (size, _))| size.is_some()).map(|(_, own)| *own).reduce(|a, b| if b.0 > a.0 { b } else { a });
        for (range, (size, raise)) in own.into_iter().filter(|(_, own)| largest.is_some_and(|largest| *own != largest)) {
            let (Some(before), Some(own)) = (self.text.get(..range.start), self.text.get(range)) else { continue };
            let at = before.chars().filter(|c| *c != OBJ).count();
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
            if at >= len {
                break;
            }
            (run.props.size, run.props.size_cs, run.props.position, run.props.spacing) = text;
            at += run.len;
        }
        self.props.drop_cap_letter = Some(DropCapLetter { letters: count, size, line, raise, others });
        self.normalize();
        self.touch();
    }

    /// Where the text goes on behind byte `from`, past the marks and the objects that are there.
    pub fn first_of_text(&self, from: usize) -> usize {
        self.text.get(from..).and_then(|rest| rest.find(|c| c != OBJ)).map_or(from, |at| from + at)
    }

    /// Gives the letters of a drop cap that a file had in a size and a place of their own those of
    /// the text behind them, and keeps their own in the paragraph's properties. For a paragraph that a
    /// reader joined itself: how many the letters are is told by their look alone.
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

/// Takes the drop cap (and its options) off a paragraph's properties.
pub(crate) fn clear_drop_cap(props: &mut ParaProps) {
    *props = std::mem::take(props).with_drop_cap_of(&ParaProps::default());
}

impl ParaProps {
    /// These properties with the drop cap of `other`, or without any where it has none. The letters are a paragraph of their
    /// own in a file: the format of the text behind them says nothing of them.
    pub fn with_drop_cap_of(self, other: &ParaProps) -> ParaProps {
        ParaProps {
            drop_cap: other.drop_cap,
            drop_cap_margin: other.drop_cap_margin,
            drop_cap_distance: other.drop_cap_distance,
            drop_cap_font: other.drop_cap_font.clone(),
            drop_cap_letter: other.drop_cap_letter.clone(),
            ..self
        }
    }
}

/// Whether a frame has the size and the place that a drop cap gives it, so that no more is to be known of it, and whether Word
/// draws the letters where we show them. Word draws a drop cap in the text at the column's left edge (`hAnchor` text, margin or
/// none) and one in the margin (`dropCap="margin"`) only from the page's; a right-to-left paragraph's letters are at its right
/// only with `xAlign="right"`, and without it at the left, so that they stay a frame.
fn stands_as_drop_cap(frame: &TextFrame, cap: FrameCap, rtl: bool) -> bool {
    // (Word tells a frame at the height of its paragraph by a twentieth of a point.)
    let moved = [frame.x, frame.y].into_iter().any(|by| by.abs() > 0.05) || frame.y_align.is_some();
    let side = matches!((rtl, frame.x_align.as_deref()), (false, None) | (true, Some("right")));
    let place = if cap.margin { frame.h_anchor == "page" } else { matches!(frame.h_anchor.as_str(), "text" | "margin" | "") };
    let sized = frame.w.is_some() || frame.h.is_some() || frame.v_space > 0.0;
    !moved && side && place && frame.v_anchor == "text" && !sized && !matches!(frame.wrap.as_str(), "none" | "notBeside")
}

/// Whether the paragraph of a drop cap's `letters` looks like the one of the `text` behind them, but for what makes it the
/// one of a drop cap: together they have the style, the borders, the shading and the number of the text.
fn paragraphs_alike(letters: &ParaProps, text: &ParaProps, styles: &StyleSheet) -> bool {
    let style = |props: &ParaProps| props.style.clone().unwrap_or_else(|| "Normal".into());
    let (a, b) = (styles.resolve_para(letters), styles.resolve_para(text));
    // Word draws the letters beside the text where the text's indents and space before put them: their own would move them.
    let same = |x: f32, y: f32| (x - y).abs() <= 0.05;
    let indents = same(a.indent_left, b.indent_left)
        && same(a.indent_right, b.indent_right)
        && same(a.indent_first, b.indent_first)
        && same(a.space_before, b.space_before);
    style(letters) == style(text)
        && a.borders == b.borders
        && a.shading == b.shading
        && (a.numbering.is_none() || b.numbering.is_some())
        && a.bidi == b.bidi
        && indents
}

/// The height of the line that the `letters` of a drop cap in a frame stand in, when it is exact.
fn exact_line(letters: &Paragraph, styles: &StyleSheet) -> Option<f32> {
    match styles.resolve_para(&letters.props).line_spacing {
        LineSpacing::Exactly(height) if height.is_finite() && height > 0.0 => Some(height),
        _ => None,
    }
}

/// Whether one of the first `len` bytes of `letters` says how large it is.
fn sized(letters: &Paragraph, len: usize) -> bool {
    let size = |piece: LettersAlike| stand(letters.text.get(piece.range.clone()).unwrap_or(""), letters.props_of_char(piece.range.start)).0;
    letters.letters_alike(len, None).into_iter().any(|piece| size(piece).is_some())
}

/// The letters of a drop cap in a frame that hold nothing else, and the text that they could begin: how far the letters reach, in
/// bytes, and how many they are.
fn begins(letters: &Paragraph, text: &Paragraph, styles: &StyleSheet) -> Option<(usize, usize)> {
    let look = styles.resolve_para(&text.props);
    let apart = letters.section.is_some() || look.drop_cap > 0 || look.frame.is_some() || !text.has_text_from(0);
    letters.first_letters(MOST).filter(|(len, _)| !apart && !letters.has_text_from(*len))
}

/// The paragraph that the letters of a drop cap in a frame and the text behind them are together. `None` where they can't be
/// one: there is more in the frame than letters, `text` is none that they could begin, or something of the frame would be gone.
/// Word draws letters that say no size as large as the text, and makes a frame with any other than an exact line as high as the
/// letters are, whatever number of lines it says; the space after them is in the frame too, so that more lines are beside it.
/// They stay in their frame, where that is so.
fn joined(letters: &Paragraph, text: &Paragraph, styles: &StyleSheet) -> Option<Paragraph> {
    let frame = letters.props.frame.as_ref()?;
    let cap = frame.cap?;
    if !stands_as_drop_cap(frame, cap, styles.resolve_para(&text.props).bidi) || !paragraphs_alike(&letters.props, &text.props, styles) {
        return None;
    }
    let at = begins(letters, text, styles).filter(|(len, _)| sized(letters, *len))?;
    let line = exact_line(letters, styles).filter(|_| styles.resolve_para(&letters.props).space_after.abs() <= 0.05)?;
    Some(with_drop_cap(letters, text, (frame, cap), at, line))
}

/// `text` with the `letters` of the drop cap `cap` before it, which reach to byte `len`, are `count` and stand in a line `line`
/// high, 0 when that isn't known.
fn with_drop_cap(letters: &Paragraph, text: &Paragraph, (frame, cap): (&TextFrame, FrameCap), (len, count): (usize, usize), line: f32) -> Paragraph {
    let mut whole = letters.clone();
    let mut props = text.props.clone();
    props.drop_cap = Some(cap.lines);
    props.drop_cap_margin = cap.margin.then_some(true);
    props.drop_cap_distance = Some(frame.h_space).filter(|d| d.is_finite() && *d > 0.0).map(|d| d.min(MAX_DROP_CAP_DISTANCE));
    // A letter in a font of its own: that is the drop cap's, and the letter itself is in the text's, so that it has it when
    // the drop cap goes. Letters in a font that is not the one of the first keep it.
    let font = whole.props_of_char(whole.first_of_text(0)).font.clone();
    let of_text = text.props_of_char(text.first_of_text(0)).font.clone();
    if font.is_some() && font != of_text {
        whole.runs.iter_mut().filter(|run| run.props.font == font).for_each(|run| run.props.font.clone_from(&of_text));
        props.drop_cap_font = font;
    }
    whole.append(text.clone());
    (whole.props, whole.mark) = (props, text.mark.clone());
    whole.settle_letters((len, count), line);
    whole
}

/// The paragraph of a drop cap's `letters` and of the text behind them for a file that has no frames: whatever is particular in
/// the frame goes, and the word is whole. Letters that say no size are as large as the text, so they are no drop cap there.
fn together(letters: &Paragraph, text: &Paragraph, styles: &StyleSheet) -> Option<Paragraph> {
    let frame = letters.props.frame.as_ref()?;
    let (cap, at) = (frame.cap?, begins(letters, text, styles)?);
    if sized(letters, at.0) {
        return Some(with_drop_cap(letters, text, (frame, cap), at, exact_line(letters, styles).unwrap_or(0.0)));
    }
    let mut whole = letters.clone();
    whole.append(text.clone());
    (whole.props, whole.mark) = (text.props.clone(), text.mark.clone());
    Some(whole)
}

/// Whether a block is the paragraph of a drop cap in a frame.
fn holds_cap(block: &Block) -> bool {
    block.as_para().and_then(|p| p.props.frame.as_ref()).is_some_and(|frame| frame.cap.is_some())
}

/// How the letters of a drop cap in a frame and the text behind them are put together: [`joined`] or [`together`].
type Join = fn(&Paragraph, &Paragraph, &StyleSheet) -> Option<Paragraph>;

/// Puts the letters of drop caps to their text in `blocks`, but not in the tables there: in a cell a frame is a line of the
/// text, so that Word draws the letters above it.
fn join_in(blocks: &mut Blocks, styles: &StyleSheet, join: Join) {
    if !blocks.iter().any(|block| holds_cap(block)) {
        return;
    }
    let framed = |block: Option<&Arc<Block>>| block.and_then(|block| block.as_para()).and_then(|p| styles.resolve_para(&p.props).frame);
    let mut out = Blocks::with_capacity(blocks.len());
    for block in std::mem::take(blocks) {
        let letters = out.last().filter(|last| holds_cap(last)).and_then(|last| last.as_para());
        let whole = letters.zip(block.as_para()).and_then(|(letters, text)| join(letters, text, styles));
        // Paragraphs in frames that are alike are in one: the letters are not all of it.
        let alone = || framed(out.len().checked_sub(2).and_then(|before| out.get(before))).is_none_or(|before| Some(before) != framed(out.last()));
        match whole.filter(|_| alone()) {
            Some(whole) => {
                out.pop();
                out.push(para_block(whole));
            }
            None => out.push(block),
        }
    }
    *blocks = out;
}

/// Whether there is a drop cap in a frame in `blocks` or in a table there.
fn has_cap(blocks: &[Arc<Block>], depth: usize) -> bool {
    blocks.iter().any(|block| match &**block {
        Block::Para(_) => holds_cap(block),
        Block::Table(t) => depth < MAX_DEPTH && t.rows.iter().flat_map(|row| &row.cells).any(|cell| has_cap(&cell.blocks, depth + 1)),
    })
}

/// [`together`] in `blocks` and in the tables there.
fn put_together(blocks: &mut Blocks, styles: &StyleSheet, depth: usize) {
    join_in(blocks, styles, together);
    for block in blocks.iter_mut().filter(|block| block.as_para().is_none() && has_cap(std::slice::from_ref(block), depth)) {
        if let Block::Table(t) = Arc::make_mut(block) {
            t.rows.iter_mut().flat_map(|row| &mut row.cells).for_each(|cell| put_together(&mut cell.blocks, styles, depth + 1));
        }
    }
}

impl Document {
    /// The document for a file that has no frames: the letters of a drop cap that are in a frame of their own
    /// ([`TextFrame::cap`]) begin the text behind them, so that the word is whole.
    pub fn with_letters_in_text(&self) -> Cow<'_, Document> {
        if !has_cap(&self.body, 0) && !self.parts.values().any(|part| has_cap(&part.blocks, 0)) {
            return Cow::Borrowed(self);
        }
        let mut whole = self.clone();
        put_together(&mut whole.body, &self.styles, 0);
        whole.parts.values_mut().for_each(|part| put_together(&mut part.blocks, &self.styles, 0));
        Cow::Owned(whole)
    }

    /// Puts the letters of the drop caps that a reader left in frames of their own ([`TextFrame::cap`]) before the text that
    /// each begins. Where that can't be, the frame stays, and it stays a drop cap for a file.
    pub fn join_drop_caps(&mut self) {
        let styles = self.styles.clone();
        join_in(&mut self.body, &styles, joined);
        // (In a text box they are lines of the text too.)
        self.parts.values_mut().filter(|part| part.kind != PartKind::TextBox).for_each(|part| join_in(&mut part.blocks, &styles, joined));
        self.glossary.iter_mut().for_each(|block| join_in(&mut block.blocks, &styles, joined));
        for notes in [&mut self.footnote_separators, &mut self.endnote_separators] {
            let all = [&mut notes.separator, &mut notes.continuation_separator, &mut notes.continuation_notice];
            all.into_iter().flatten().for_each(|blocks| join_in(blocks, &styles, joined));
        }
    }

    /// A paragraph that begins with a drop cap as the two it is in a file: the letters in a frame of their own, as large as
    /// they are to be shown and in one line that is as high as those beside it, and the text. `None` without any.
    pub fn split_drop_cap(&self, p: &Paragraph) -> Option<(Paragraph, Paragraph)> {
        let (len, own) = self.drop_cap_letter(p)?;
        let look = self.styles.resolve_para(&p.props);
        let (of_style, _) = self.styles.para_style_props(p.props.style.as_deref().unwrap_or("Normal"));
        let half = |points: f32| (points * 2.0).round() / 2.0;
        let mut letters = p.clone();
        let mut text = letters.split_off(len).ok()?;
        (text.mark, text.section, letters.section) = (p.mark.clone(), p.section.clone(), None);
        for props in [&mut letters.props, &mut text.props] {
            clear_drop_cap(props);
            // (What the style says is said again: that there is none.)
            props.drop_cap = of_style.drop_cap.filter(|lines| *lines > 0).map(|_| 0);
            props.frame = of_style.frame.as_ref().map(|_| TextFrame { w: Some(0.0), h: Some(0.0), ..TextFrame::default() });
        }
        for piece in p.letters_alike(len, Some(&own)) {
            let (size, raise) = piece.other.map_or((Some(own.size), own.raise), |other| (other.size, other.raise));
            let size = size.map(|size| half(size).clamp(1.0, MAX_SIZE));
            let raise = Some(half(raise).clamp(-MAX_LINE, MAX_LINE)).filter(|raise| *raise != 0.0);
            let font = look.drop_cap_font.as_ref().filter(|_| piece.in_font);
            let own_look = |props: &mut CharProps| {
                (props.size, props.size_cs, props.position) = (size, size, raise);
                if let Some(font) = font {
                    props.font = Some(font.clone());
                }
            };
            letters.format(piece.range.start, piece.range.end, &own_look).ok()?;
        }
        // The mark goes with the last letter: with what it looks like, and with the change that brought it or took it away.
        let last = letters.text.char_indices().rfind(|(_, c)| *c != OBJ).map_or(0, |(at, _)| at);
        letters.mark = CharProps { fmt_change: None, ..letters.props_of_char(last).unlinked() };
        let own_props = &mut letters.props;
        let cap = FrameCap { lines: look.drop_cap, margin: look.drop_cap_margin };
        own_props.frame = Some(TextFrame::of_drop_cap(cap, look.drop_cap_distance));
        // The letters stand as the text does: in the margin from the page's edge, at the right in a right-to-left paragraph,
        // with the text's indents and space before (what [`stands_as_drop_cap`] asks of them).
        if let Some(frame) = own_props.frame.as_mut() {
            frame.h_anchor = if cap.margin { "page" } else { "text" }.into();
            frame.x_align = look.bidi.then(|| "right".into());
        }
        (own_props.indent_left, own_props.indent_right, own_props.indent_first) =
            (Some(look.indent_left), Some(look.indent_right), Some(look.indent_first));
        own_props.space_before = Some(look.space_before);
        own_props.line_spacing = Some(LineSpacing::Exactly(own.line.clamp(0.05, MAX_LINE)));
        own_props.keep_next = Some(true);
        own_props.text_alignment = Some(TextAlignment::Baseline);
        own_props.space_after = Some(0.0);
        own_props.space_after_lines = of_style.space_after_lines.map(|_| 0.0);
        own_props.space_after_auto = of_style.space_after_auto.map(|_| false);
        // What there is one of is the text's: its number, the page that it begins and the change of its format.
        own_props.numbering = of_style.numbering.map(|_| NumRef { num: 0, level: 0 });
        own_props.page_break_before = of_style.page_break_before.map(|_| false);
        (own_props.num_change, own_props.fmt_change) = (None, None);
        Some((letters, text))
    }

    /// The large letters that `p` begins with, how many bytes of its text they are and how a file
    /// has them stand; about so where neither the file nor the layout said. `None` without any.
    pub fn drop_cap_letter(&self, p: &Paragraph) -> Option<(usize, DropCapLetter)> {
        let look = self.styles.resolve_para(&p.props);
        let own = look.drop_cap_letter;
        let (len, count) = p.drop_cap_letters(own.as_ref()).filter(|_| look.drop_cap > 0)?;
        let letters = || p.text.get(..len).unwrap_or("").chars().filter(|c| *c != OBJ);
        // (The letters are as large as their lines, and these are of the text: a size of their own says nothing of them.)
        let text = self.styles.resolve_char(p.props.style.as_deref(), p.props_of_char(p.first_of_text(len)));
        let size = if letters().any(|c| text.uses_complex(c)) { text.size_cs } else { text.size };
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
        let letters = u8::try_from(count).unwrap_or(u8::MAX);
        Some((len, DropCapLetter { letters, size: large, line: height, raise, others: known.others }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContentControl;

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

    /// The paragraph of a drop cap of three lines as a file has it: its letters in a frame.
    fn in_frame(letters: Paragraph) -> Paragraph {
        let frame = TextFrame::of_drop_cap(FrameCap { lines: 3, margin: false }, 0.0);
        let line_spacing = Some(LineSpacing::Exactly(41.5));
        let props = ParaProps { frame: Some(frame), line_spacing, space_after: Some(0.0), ..letters.props.clone() };
        Paragraph { props, ..letters }
    }

    /// The letters `text` of a drop cap as a file has them: as large as their lines are high.
    fn large(text: &str) -> Paragraph {
        Paragraph::with_text(text, CharProps { size: Some(57.5), ..Default::default() })
    }

    fn document(blocks: impl IntoIterator<Item = Paragraph>) -> Document {
        let mut doc = Document::new();
        doc.body = blocks.into_iter().map(para_block).collect();
        doc
    }

    /// What is in the body of `doc` when its drop caps are put to their text.
    fn together(mut doc: Document) -> Vec<Paragraph> {
        doc.join_drop_caps();
        doc.body.iter().filter_map(|block| block.as_para()).cloned().collect()
    }

    #[test]
    fn letters_of_a_frame_are_counted_where_it_is_joined() {
        // The letters have the format of the text behind them, so the count comes from the join.
        let text = Paragraph::with_text("lpha text", CharProps { size: Some(12.0), ..Default::default() });
        let letters = in_frame(Paragraph::with_text("\u{201c}A", CharProps { size: Some(12.0), ..Default::default() }));
        let p = together(document([letters.clone(), text])).remove(0);
        assert_eq!(p.text, "\u{201c}Alpha text");
        assert_eq!(p.props.drop_cap_letter, Some(DropCapLetter { letters: 2, size: 12.0, line: 41.5, raise: 0.0, others: Vec::new() }));
        assert_eq!((p.props.drop_cap, p.props.frame.is_none(), p.props.line_spacing), (Some(3), true, None));
        assert_eq!(p.props_at(0).size, Some(12.0), "the letters take the text's size");
        let doc = Document::new();
        assert_eq!(doc.drop_cap_letter(&p).map(|(len, own)| (len, own.letters)), Some(("\u{201c}A".len(), 2)));
        // Without text behind them they stay in their frame.
        for behind in [None, Some(Paragraph::new()), Some(Paragraph { section: Some(Box::default()), ..Paragraph::new() })] {
            let alone = together(document([letters.clone()].into_iter().chain(behind)));
            assert_eq!(alone.first(), Some(&letters));
        }
    }

    /// Letters of several looks, as `(text, size, raise)`, joined to a text of 12 points.
    fn of_several(letters: &[(&str, Option<f32>, Option<f32>)]) -> Paragraph {
        let mut p = Paragraph::new();
        for (text, size, position) in letters {
            p.append(Paragraph::with_text(text, CharProps { size: *size, position: *position, ..Default::default() }));
        }
        let text = Paragraph::with_text("nce upon a time", CharProps { size: Some(12.0), ..Default::default() });
        together(document([in_frame(p), text])).remove(0)
    }

    #[test]
    fn letters_of_several_sizes_keep_theirs_beside_the_largest() {
        let other = |at, text: &str, size, raise| OtherLetters { at, text: text.into(), size, raise };
        type Case<'a> = (&'a [(&'a str, Option<f32>, Option<f32>)], (f32, f32), Vec<OtherLetters>);
        let cases: [Case; 4] = [
            (&[("\u{201c}", Some(20.0), None), ("O", Some(57.5), Some(-5.0))], (57.5, -5.0), vec![other(0, "\u{201c}", Some(20.0), 0.0)]),
            (&[("O", Some(57.5), None), ("\u{2019}", None, None)], (57.5, 0.0), vec![other(1, "\u{2019}", None, 0.0)]),
            // (Two runs that stand alike are one.)
            (
                &[("\u{ab}", Some(20.0), Some(9.0)), ("\u{a0}", Some(20.0), Some(9.0)), ("O", Some(40.0), None), ("\u{bb}", Some(20.0), Some(9.0))],
                (40.0, 0.0),
                vec![other(0, "\u{ab}\u{a0}", Some(20.0), 9.0), other(3, "\u{bb}", Some(20.0), 9.0)],
            ),
            (&[("Th", Some(40.0), None), ("e", Some(40.0), None)], (40.0, 0.0), Vec::new()),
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
            (in_frame(p), Paragraph::with_text("\u{5dc}\u{5d5}\u{5dd}", look(Some(11.0), Some(14.0))))
        };
        // Those that a reader joined itself.
        let settled = |(mut p, text): (Paragraph, Paragraph)| {
            (p.props.frame, p.props.drop_cap) = (None, Some(3));
            p.append(text);
            p.settle_drop_cap();
            p.props.drop_cap_letter.map(|own| own.size)
        };
        let two = [("\u{ab}", CharProps { rtl: Some(true), ..look(Some(11.0), Some(30.0)) }), ("\u{5e9}", look(Some(11.0), Some(57.5)))];
        let (letters, text) = of(&two);
        let p = together(document([letters, text])).remove(0);
        let own = p.props.drop_cap_letter.clone().unwrap();
        assert_eq!((own.size, own.others.first().map(|other| other.size)), (57.5, Some(Some(30.0))));
        assert_eq!((p.props_at(0).size, p.props_at(0).size_cs), (Some(11.0), Some(14.0)), "the letters are the text's");
        assert_eq!(settled(of(&two[1..])), Some(57.5));
        // Without one for them they have that of the others.
        assert_eq!(settled(of(&[("\u{5e9}", look(Some(57.5), None))])), Some(57.5));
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

    /// A paragraph of `text` with `objects` at the places of its object characters.
    fn with_objects(text: &str, objects: Vec<InlineObject>) -> Paragraph {
        let mut p = Paragraph::new();
        let mut objects = objects.into_iter();
        for c in text.chars() {
            let end = p.len();
            match c {
                OBJ => p.insert_object(end, objects.next().unwrap(), &CharProps::default()).unwrap(),
                _ => drop(p.insert_text(end, &c.to_string(), &CharProps::default()).unwrap()),
            }
        }
        p
    }

    fn control(block: bool) -> InlineObject {
        InlineObject::ControlStart { control: Box::new(ContentControl { block, ..ContentControl::default() }) }
    }

    /// Which letters are the drop cap: those before the first gap or object, whatever marks are among them.
    #[test]
    fn marks_and_controls_are_in_the_way_of_letters_only_where_they_part_them() {
        let start = || InlineObject::BookmarkStart { name: "a".into() };
        let end = || InlineObject::BookmarkEnd { name: "a".into() };
        let (comment, field) =
            (|| InlineObject::CommentStart { id: 1 }, InlineObject::FieldStart { instr: "PAGE".into(), locked: false, dirty: false });
        let ends = || InlineObject::ControlEnd;
        // (The text, its objects, how many letters a file said, and those that they are.)
        let cases: Vec<(&str, Vec<InlineObject>, u8, Option<&str>)> = vec![
            ("Once", vec![], 1, Some("O")),
            ("\u{201c}Once", vec![], 2, Some("\u{201c}O")),
            ("\u{ab}\u{a0}Once", vec![], 3, Some("\u{ab}\u{a0}O")),
            ("\u{ab} Once", vec![], 3, Some("\u{ab}")),
            (" Once", vec![], 1, None),
            ("\tOnce", vec![], 1, None),
            ("O", vec![], 1, None),
            ("\u{fffc}\u{fffc}Once", vec![start(), end()], 1, Some("\u{fffc}\u{fffc}O")),
            ("\u{fffc}O\u{fffc}nce", vec![start(), end()], 1, Some("\u{fffc}O\u{fffc}")),
            ("\u{fffc}Once\u{fffc}", vec![start(), end()], 1, Some("\u{fffc}O")),
            ("O\u{fffc}nce\u{fffc}", vec![start(), end()], 1, Some("O")),
            ("\u{201c}\u{fffc}O\u{fffc}nce", vec![comment(), start()], 2, Some("\u{201c}\u{fffc}O")),
            // Nothing but marks behind it.
            ("\u{fffc}O\u{fffc}", vec![start(), end()], 1, None),
            ("O\u{fffc}\u{fffc}", vec![start(), end()], 1, None),
            // A control around the letters alone, around the paragraph, and around some of its text.
            ("\u{fffc}O\u{fffc}nce", vec![control(false), ends()], 1, Some("\u{fffc}O\u{fffc}")),
            ("\u{fffc}Once\u{fffc}", vec![control(true), ends()], 1, Some("\u{fffc}O")),
            ("\u{fffc}Once", vec![control(true)], 1, Some("\u{fffc}O")),
            ("\u{fffc}Once\u{fffc} upon", vec![control(false), ends()], 1, None),
            ("\u{fffc}Once\u{fffc}", vec![control(false), ends()], 1, None),
            ("O\u{fffc}nce\u{fffc}", vec![control(false), ends()], 1, Some("O")),
            ("\u{fffc}\u{fffc}O\u{fffc}nce\u{fffc}", vec![control(true), control(false), ends(), ends()], 1, Some("\u{fffc}\u{fffc}O\u{fffc}")),
            // What shows is no mark.
            ("\u{fffc}Once", vec![field], 1, None),
        ];
        for (text, objects, letters, expected) in cases {
            let p = with_objects(text, objects);
            let own = DropCapLetter { letters, size: 0.0, line: 0.0, raise: 0.0, others: Vec::new() };
            let found = p.drop_cap_letters(Some(&own)).map(|(len, count)| (&p.text[..len], count));
            assert_eq!(found, expected.map(|text| (text, text.chars().filter(|c| *c != OBJ).count())), "{text:?}");
        }
    }

    #[test]
    fn letters_alike_have_no_marks_in_them() {
        let start = InlineObject::BookmarkStart { name: "a".into() };
        let mut p = with_objects("\u{201c}\u{fffc}Once", vec![start]);
        let len = "\u{201c}\u{fffc}O".len();
        let texts = |p: &Paragraph, own: Option<&DropCapLetter>| -> Vec<(String, bool)> {
            p.letters_alike(len, own).into_iter().map(|a| (p.text[a.range].to_string(), a.other.is_some())).collect()
        };
        assert_eq!(texts(&p, None), [("\u{201c}".to_string(), false), ("O".to_string(), false)]);
        let others = vec![OtherLetters { at: 1, text: "O".into(), size: Some(20.0), raise: 0.0 }];
        let own = DropCapLetter { letters: 2, size: 40.0, line: 0.0, raise: 0.0, others };
        assert_eq!(texts(&p, Some(&own)), [("\u{201c}".to_string(), false), ("O".to_string(), true)]);
        // They look alike in one run, too.
        p.format(0, p.len(), &|look| look.bold = Some(true)).unwrap();
        assert_eq!(texts(&p, None).len(), 2);
    }

    /// The two paragraphs of a file and the one they are here: nothing of either is lost.
    #[test]
    fn a_paragraph_is_two_in_a_file_and_the_same_one_again() {
        let look = |size| CharProps { size: Some(size), font: Some("Carlito".into()), ..Default::default() };
        let mut p = Paragraph::with_text("\u{201c}Once upon a time", look(12.0));
        p.insert_object(3, InlineObject::BookmarkStart { name: "a".into() }, &look(12.0)).unwrap();
        let end = p.len();
        p.insert_object(end, InlineObject::BookmarkEnd { name: "a".into() }, &look(12.0)).unwrap();
        p.mark = CharProps { bold: Some(true), ins: Some(Default::default()), ..look(12.0) };
        p.section = Some(Box::default());
        let others = vec![OtherLetters { at: 0, text: "\u{201c}".into(), size: Some(20.0), raise: 9.0 }];
        p.props = ParaProps {
            numbering: Some(NumRef { num: 4, level: 1 }),
            page_break_before: Some(true),
            space_after: Some(8.0),
            align: Some(crate::Align::Justify),
            drop_cap: Some(4),
            drop_cap_margin: Some(true),
            drop_cap_distance: Some(6.0),
            drop_cap_font: Some("Georgia".into()),
            drop_cap_letter: Some(DropCapLetter { letters: 2, size: 57.5, line: 42.0, raise: -5.5, others }),
            ..ParaProps::default()
        };
        let doc = document([p.clone()]);
        let (letters, text) = doc.split_drop_cap(&p).unwrap();
        assert_eq!((letters.text.as_str(), text.text.as_str()), ("\u{201c}\u{fffc}O", "nce upon a time\u{fffc}"));
        // The text has what there is one of, and its own mark.
        assert_eq!(
            (&text.mark, &text.section, text.props.numbering, text.props.page_break_before),
            (&p.mark, &p.section, p.props.numbering, Some(true))
        );
        assert_eq!((text.props.drop_cap, &text.props.drop_cap_letter, &text.props.frame), (None, &None, &None));
        assert_eq!((letters.section.is_none(), letters.props.numbering, letters.props.page_break_before), (true, None, None));
        let own = &letters.props;
        assert_eq!((own.space_after, own.line_spacing, own.keep_next), (Some(0.0), Some(LineSpacing::Exactly(42.0)), Some(true)));
        assert_eq!((own.align, own.text_alignment), (Some(crate::Align::Justify), Some(TextAlignment::Baseline)));
        let frame = own.frame.clone().unwrap();
        assert_eq!((frame.cap, frame.h_space, frame.wrap.as_str()), (Some(FrameCap { lines: 4, margin: true }), 6.0, "around"));
        let looks: Vec<_> = [0, 6].into_iter().map(|at| letters.props_of_char(at)).map(|l| (l.size, l.size_cs, l.position, l.font.clone())).collect();
        let font = Some("Georgia".to_string());
        assert_eq!(looks, [(Some(20.0), Some(20.0), Some(9.0), font.clone()), (Some(57.5), Some(57.5), Some(-5.5), font.clone())]);
        // Its mark looks like the last letter, and no change of the text's mark is one of it.
        assert_eq!((letters.mark.size, &letters.mark.font, &letters.mark.ins), (Some(57.5), &font, &None));

        let back = together(document([letters, text])).remove(0);
        assert_eq!((&back.text, &back.runs, &back.objects, &back.props), (&p.text, &p.runs, &p.objects, &p.props));
        assert_eq!((&back.mark, &back.section), (&p.mark, &p.section));
    }

    /// A drop cap that only the style of a paragraph has is told in the file, and the text behind the letter has none.
    #[test]
    fn a_drop_cap_of_a_style_is_one_of_the_letters_alone() {
        let mut doc = document([Paragraph::with_text("Once upon a time", CharProps::default())]);
        if let Some(normal) = Arc::make_mut(&mut doc.styles).get_mut("Normal") {
            normal.para = ParaProps { drop_cap: Some(2), space_after_lines: Some(1.0), page_break_before: Some(true), ..normal.para.clone() };
        }
        let p = doc.body.first().and_then(|block| block.as_para()).cloned().unwrap();
        let (letters, text) = doc.split_drop_cap(&p).unwrap();
        for props in [&letters.props, &text.props] {
            assert_eq!(doc.styles.resolve_para(props).drop_cap, 0);
        }
        let look = doc.styles.resolve_para(&letters.props);
        assert_eq!((look.space_lines, look.page_break_before), ([0.0, 0.0], false));
        assert!(look.frame.is_some_and(|frame| frame.cap == Some(FrameCap { lines: 2, margin: false })));
        assert!(doc.styles.resolve_para(&text.props).frame.is_none());
    }

    /// Frames that a drop cap here would lose something of stay as they are, and drop caps for a file.
    #[test]
    fn a_frame_that_is_more_than_the_letters_of_its_text_stays_one() {
        let text = || Paragraph::with_text("nce upon a time", CharProps::default());
        let letters = |text: &str| in_frame(large(text));
        let framed = |change: &dyn Fn(&mut TextFrame)| {
            let mut p = letters("O");
            p.props.frame.iter_mut().for_each(change);
            p
        };
        let formatted = |props: ParaProps| {
            let ParaProps { frame, line_spacing, space_after, .. } = letters("O").props;
            Paragraph { props: ParaProps { frame, line_spacing, space_after, ..props }, ..letters("O") }
        };
        let in_line = |line_spacing| Paragraph { props: ParaProps { line_spacing, ..letters("O").props }, ..letters("O") };
        let line = Some(crate::props::Border::single(0.5));
        let borders = Some(crate::props::Borders { top: line, ..Default::default() });
        let stay = [
            // Word draws those that say no size as large as the text, and a frame without an exact line is as high as its letters.
            in_frame(Paragraph::with_text("O", CharProps::default())),
            in_line(None),
            in_line(Some(LineSpacing::AtLeast(41.5))),
            // The space after them is in the frame.
            Paragraph { props: ParaProps { space_after: Some(8.0), ..letters("O").props }, ..letters("O") },
            letters("\u{201c}\nO"),
            letters("\u{201c} O"),
            letters(&"O".repeat(33)),
            letters(""),
            in_frame(with_objects("\u{fffc}", vec![InlineObject::BookmarkStart { name: "a".into() }])),
            Paragraph { section: Some(Box::default()), ..letters("O") },
            framed(&|frame| frame.w = Some(30.0)),
            framed(&|frame| frame.y = -6.0),
            framed(&|frame| frame.x_align = Some("right".into())),
            framed(&|frame| frame.wrap = "none".into()),
            formatted(ParaProps { style: Some("Initial".into()), ..ParaProps::default() }),
            formatted(ParaProps { shading: Some(crate::Rgb(200, 200, 200)), ..ParaProps::default() }),
            formatted(ParaProps { borders, ..ParaProps::default() }),
            formatted(ParaProps { numbering: Some(NumRef { num: 1, level: 0 }), ..ParaProps::default() }),
        ];
        for (i, p) in stay.into_iter().enumerate() {
            assert!(together(document([p.clone(), text()])) == [p, text()], "frame {i}");
        }
        // One at the height of its paragraph, as Word tells it, is a drop cap.
        assert_eq!(together(document([framed(&|frame| frame.y = 0.05), text()])).len(), 1);

        // What comes behind them begins with no letters of theirs.
        let own = Paragraph { props: ParaProps { drop_cap: Some(2), ..ParaProps::default() }, ..text() };
        for behind in [own, letters("T"), in_frame(text())] {
            assert_eq!(together(document([letters("O"), behind.clone()])), [letters("O"), behind]);
        }
        // Two paragraphs that are in one frame, and a drop cap behind the text of another.
        assert_eq!(together(document([letters("\u{201c}"), letters("O"), text()])).len(), 3);
        assert_eq!(together(document([letters("O"), text(), letters("O"), text()])).len(), 2);
    }

    /// Word draws a drop cap beside its text from the column's left edge, and one in the margin only from the page's, so
    /// only those two places join; a right-to-left paragraph's letters are at the right only with `xAlign="right"`; and the
    /// letters' paragraph has the text's indents and space before, or it stays a frame.
    #[test]
    fn the_side_and_the_place_of_a_letter_are_the_ones_word_draws() {
        let text = |bidi: bool| {
            let props = ParaProps { bidi: Some(bidi), indent_left: Some(18.0), space_before: Some(6.0), ..ParaProps::default() };
            Paragraph { props, ..Paragraph::with_text("nce upon a time", CharProps::default()) }
        };
        let letters = |bidi: bool, change: &dyn Fn(&mut TextFrame, &mut ParaProps)| {
            let mut p = letters_of(bidi);
            let (mut frame, mut props) = (p.props.frame.take().unwrap_or_default(), p.props.clone());
            change(&mut frame, &mut props);
            p.props = ParaProps { frame: Some(frame), ..props };
            p
        };
        fn letters_of(bidi: bool) -> Paragraph {
            let props = ParaProps {
                bidi: Some(bidi),
                indent_left: Some(18.0),
                space_before: Some(6.0),
                space_after: Some(0.0),
                line_spacing: Some(LineSpacing::Exactly(41.5)),
                frame: Some(TextFrame::of_drop_cap(FrameCap { lines: 3, margin: false }, 0.0)),
                ..ParaProps::default()
            };
            Paragraph { props, ..large("O") }
        }
        let margin = |frame: &mut TextFrame, _: &mut ParaProps| {
            frame.cap = Some(FrameCap { lines: 3, margin: true });
            frame.h_anchor = "page".into();
        };
        let right = |frame: &mut TextFrame, _: &mut ParaProps| frame.x_align = Some("right".into());
        let joins = [
            letters(false, &|_, _| {}),
            letters(false, &|frame, _| frame.h_anchor = "margin".into()),
            letters(false, &|frame, _| frame.h_anchor = String::new()),
            letters(false, &margin),
            letters(true, &right),
            letters(true, &|frame, _| {
                right(frame, &mut ParaProps::default());
                frame.h_anchor = "page".into();
                frame.cap = Some(FrameCap { lines: 3, margin: true });
            }),
        ];
        for (i, letters) in joins.into_iter().enumerate() {
            let bidi = letters.props.bidi == Some(true);
            let back = together(document([letters.clone(), text(bidi)]));
            assert_eq!(back.len(), 1, "join {i}");
            assert_eq!(
                back[0].props.drop_cap_margin.is_some(),
                letters.props.frame.as_ref().and_then(|f| f.cap).is_some_and(|c| c.margin),
                "join {i}"
            );
        }
        let stay = [
            letters(false, &|frame, _| frame.h_anchor = "page".into()),
            letters(false, &|frame, _| frame.v_anchor = "margin".into()),
            letters(false, &|frame, _| frame.v_anchor = String::new()),
            letters(false, &|frame, _| {
                frame.cap = Some(FrameCap { lines: 3, margin: true });
                frame.h_anchor = "text".into();
            }),
            letters(false, &|frame, _| {
                frame.cap = Some(FrameCap { lines: 3, margin: true });
                frame.h_anchor = "margin".into();
            }),
            letters(true, &|_, _| {}),
            letters(false, &right),
            letters(true, &|frame, _| frame.h_anchor = "page".into()),
            letters(false, &|_, props| props.indent_left = Some(4.0)),
            letters(false, &|_, props| props.indent_first = Some(4.0)),
            letters(false, &|_, props| props.indent_right = Some(4.0)),
            letters(false, &|_, props| props.space_before = Some(0.0)),
        ];
        for (i, letters) in stay.into_iter().enumerate() {
            let bidi = letters.props.bidi == Some(true);
            let back = together(document([letters.clone(), text(bidi)]));
            assert!(back.len() == 2 && back[0] == letters, "stay {i}");
        }
    }

    /// What a joined drop cap is written from: the margin's letters stand at the page's edge, and a right-to-left paragraph's at
    /// the right, each with the text's indents and space before; they join again as they were.
    #[test]
    fn a_letters_paragraph_stands_as_its_text_does() {
        let text = Paragraph {
            props: ParaProps { bidi: Some(true), indent_left: Some(18.0), indent_right: Some(3.0), space_before: Some(6.0), ..ParaProps::default() },
            ..Paragraph::with_text("nce upon a time", CharProps::default())
        };
        let p = Paragraph {
            props: ParaProps { drop_cap: Some(3), drop_cap_margin: Some(true), ..text.props.clone() },
            ..Paragraph::with_text("Once upon a time", CharProps::default())
        };
        let (letters, rest) = document([p.clone()]).split_drop_cap(&p).unwrap();
        let frame = letters.props.frame.clone().unwrap();
        assert_eq!(
            (frame.h_anchor.as_str(), frame.x_align.as_deref(), frame.cap),
            ("page", Some("right"), Some(FrameCap { lines: 3, margin: true }))
        );
        let own = &letters.props;
        assert_eq!((own.indent_left, own.indent_right, own.indent_first, own.space_before), (Some(18.0), Some(3.0), Some(0.0), Some(6.0)));
        assert_eq!(rest.props.indent_left, Some(18.0));
        let back = together(document([letters, rest]));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].props.drop_cap_margin, Some(true));
    }

    /// Everywhere but in cells and text boxes: Word draws the letters there on a line of their own, above the text.
    #[test]
    fn drop_caps_are_put_to_their_text_where_word_draws_them_beside_it() {
        let blocks = || -> Blocks {
            [in_frame(large("O")), Paragraph::with_text("nce upon a time", CharProps::default())].into_iter().map(para_block).collect()
        };
        let in_cell = |blocks: Blocks| {
            let mut table = crate::Table::new(1, 1, 200.0);
            table.rows[0].cells[0].blocks = blocks;
            Arc::new(Block::Table(table))
        };
        let table = in_cell([vec![in_cell(blocks())], blocks()].concat());
        let mut doc = Document::new();
        doc.body = [blocks(), vec![table.clone()]].concat();
        let [header, text_box] = [PartKind::Header, PartKind::TextBox].map(|kind| doc.add_part(kind, blocks()));
        doc.glossary = vec![crate::BuildingBlock { blocks: blocks(), ..Default::default() }];
        doc.footnote_separators.continuation_notice = Some(blocks());
        doc.join_drop_caps();
        let whole = |blocks: &[Arc<Block>]| {
            assert_eq!(blocks.len(), 1);
            assert_eq!(blocks[0].as_para().map(|p| (p.text.as_str(), p.props.drop_cap)), Some(("Once upon a time", Some(3))));
        };
        whole(&doc.body[..1]);
        assert_eq!(doc.body[1..], [table]);
        whole(&doc.parts[&header].blocks);
        assert_eq!(doc.parts[&text_box].blocks, blocks());
        whole(&doc.glossary[0].blocks);
        whole(doc.footnote_separators.continuation_notice.as_ref().unwrap());
    }

    /// A file without frames has the letters in the text, whatever is particular in their frame, so that the word is whole: in
    /// cells and text boxes too. As large as the text they are only its first letters.
    #[test]
    fn a_file_without_frames_has_the_letters_in_the_text() {
        let text = || Paragraph::with_text("nce upon a time", CharProps::default());
        let framed = |letters: Paragraph, change: &dyn Fn(&mut ParaProps)| {
            let mut p = in_frame(letters);
            change(&mut p.props);
            p
        };
        let moved = |props: &mut ParaProps| props.frame.as_mut().unwrap().x = 40.0;
        let loose = |props: &mut ParaProps| props.line_spacing = None;
        let plain = Paragraph::with_text("O", CharProps::default());
        for (letters, cap) in [(framed(large("O"), &moved), Some(3)), (framed(large("O"), &loose), Some(3)), (framed(plain, &loose), None)] {
            let mut doc = document([letters.clone(), text()]);
            let mut table = crate::Table::new(1, 1, 200.0);
            table.rows[0].cells[0].blocks = doc.body.clone();
            doc.body.push(Arc::new(Block::Table(table)));
            let text_box = doc.add_part(PartKind::TextBox, doc.body[..2].to_vec());
            let before = doc.clone();
            doc.join_drop_caps();
            assert_eq!(doc, before, "the document keeps the frame");
            let whole = doc.with_letters_in_text();
            let cell = whole.body[1].as_table().unwrap().rows[0].cells[0].blocks.clone();
            for blocks in [&whole.body[..1], &cell, &whole.parts[&text_box].blocks] {
                let p = blocks[0].as_para().unwrap();
                assert_eq!((blocks.len(), p.text.as_str(), p.props.drop_cap, &p.props.frame), (1, "Once upon a time", cap, &None));
            }
        }
        // Without letters in a frame it is the document itself.
        assert!(matches!(document([text()]).with_letters_in_text(), Cow::Borrowed(_)));
        // A frame with more than letters, or without a text that they begin, stays.
        for blocks in [vec![framed(large("O"), &moved)], vec![framed(large("Once upon"), &moved), text()]] {
            let doc = document(blocks);
            assert_eq!(*doc.with_letters_in_text(), doc);
        }
    }
}
