//! The reader.
//!
//! RTF says a look whole at every place, whatever the style's entry in the stylesheet says: what
//! the words of a paragraph and of its letters do not say is what `\pard` and `\plain` give. So
//! the words are gathered as they come, and where a paragraph ends they are told as what they
//! change in its style. LibreOffice says only what changes, and is read so.
//!
//! The way through the bytes, the code pages and the limits come from craft-rtf (MIT OR
//! Apache-2.0), which reads a file into a simpler model.

mod fields;
mod groups;
mod letters;
mod lists;
mod look;
mod notes;
mod old_shapes;
mod over;
mod paragraphs;
mod pictures;
mod sections;
mod shapes;
mod state;
mod styles;
mod tables;
pub(super) mod told;
mod words;

use std::collections::HashMap;

use wordcraft_doc::props::Rgb;
use wordcraft_doc::section::SectionProps;
use wordcraft_doc::{Block, Document, Paragraph, RevisionKind};

use super::{date, names};
use state::{Aside, Dest, MAX_PICT, Place, Section, State, Story};

/// What ends with the group it began in.
enum End {
    Story,
    Field,
    Pict,
    /// A text of its own, which is of the destination it was read in.
    Text(Dest),
    /// A level of a list, or what a list has of its own in one.
    Level(bool),
    List,
    Pn,
    /// The definitions of a row in a cell, over those of the row around it.
    Nested(Box<(tables::RowDef, tables::CellDef)>),
    Shape,
    OldChar,
    OldPara,
}

struct Reader {
    doc: Document,
    st: State,
    /// The states of the groups around this one.
    stack: Vec<State>,
    /// How many groups there are inside the innermost of them.
    deeper: usize,
    /// What ends with a group, by the depth of the group.
    ends: Vec<(usize, End)>,
    /// How many letters are still to be left out after a `\u`.
    skip: usize,
    /// The letters of more than one byte that are being read.
    decoder: Option<(u16, encoding_rs::Decoder)>,
    /// The first half of a letter that `\u` says in two.
    high: Option<u16>,
    /// The code page of the document, its font and its language.
    ansi: Option<u16>,
    default_font: i32,
    language: Option<String>,
    fonts: HashMap<i32, String>,
    font_pages: HashMap<i32, u16>,
    font: (i32, Option<u16>),
    colors: Vec<Option<Rgb>>,
    color: Option<(u8, u8, u8)>,
    authors: Vec<String>,
    revisions: HashMap<(RevisionKind, i32, u32), u32>,
    /// The name, or the text, that the group being read is.
    name: String,
    time: (u32, u32, u32, u32, u32),
    styles: styles::Styles,
    /// What the words of a paragraph do not say is as in its style.
    partial: bool,
    lists: lists::Lists,
    story: Story,
    asides: Vec<Aside>,
    /// The text of the group that ended last, from where to where.
    closed: Option<(Place, Place)>,
    /// The mark of a note that comes, at a place of the paragraph.
    mark: Option<(Place, std::sync::Arc<wordcraft_doc::CharProps>)>,
    notes: notes::Notes,
    /// What the sections begin with, and the one being read.
    page: SectionProps,
    section: Section,
    sections: usize,
    /// Whether two paragraphs keep the larger of the spaces between them.
    larger_space: bool,
    pict: pictures::Pict,
    shapes: Vec<shapes::Shape>,
    /// A shape was read, and what comes may be the picture of it for others.
    after_shape: bool,
    /// Whether it was said that a name of a font, or of a style, was too long.
    said: [bool; 2],
}

impl Reader {
    fn new() -> Reader {
        let mut doc = Document::new();
        doc.body.clear();
        let page = sections::blank_page();
        Reader {
            doc,
            st: State::default(),
            stack: Vec::new(),
            deeper: 0,
            ends: Vec::new(),
            skip: 0,
            decoder: None,
            high: None,
            ansi: None,
            default_font: 0,
            language: None,
            fonts: HashMap::new(),
            font_pages: HashMap::new(),
            font: (0, None),
            colors: Vec::new(),
            color: None,
            authors: Vec::new(),
            revisions: HashMap::new(),
            name: String::new(),
            time: (0, 1, 1, 0, 0),
            styles: styles::Styles::default(),
            partial: false,
            lists: lists::Lists::default(),
            story: Story::default(),
            asides: Vec::new(),
            closed: None,
            mark: None,
            notes: notes::Notes::default(),
            section: Section { props: page.clone(), ..Section::default() },
            page,
            sections: 0,
            larger_space: false,
            pict: pictures::Pict::default(),
            shapes: Vec::new(),
            after_shape: false,
            said: [false; 2],
        }
    }

    /// Reads the file from its first group on.
    fn read(&mut self, bytes: &[u8]) {
        let mut at = 0;
        let (mut first, mut starred) = (false, false);
        while let Some(&byte) = bytes.get(at) {
            match byte {
                b'{' | b'}' => {
                    if byte == b'{' {
                        self.open()
                    } else {
                        self.close()
                    }
                    (first, starred) = (byte == b'{', false);
                    at += 1;
                }
                b'\\' => {
                    let Some(&next) = bytes.get(at + 1) else { break };
                    if next == b'*' {
                        // for a reader that knows no Unicode a symbol is one letter
                        if self.skip > 0 && self.st.dest.has_letters() {
                            self.skip -= 1;
                        }
                        starred = true;
                        at += 2;
                        continue;
                    }
                    at = if next.is_ascii_alphabetic() { self.control(bytes, at + 1, starred, first) } else { self.symbol(bytes, at, next) };
                    (first, starred) = (false, false);
                }
                b'\r' | b'\n' | 0 => at += 1,
                _ => {
                    let rest = bytes.get(at..).unwrap_or_default();
                    let len = rest.iter().position(|b| matches!(b, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)).unwrap_or(rest.len());
                    self.run(rest.get(..len).unwrap_or_default());
                    at += len.max(1);
                    first = false;
                }
            }
        }
    }

    /// A word at `at`, after its backslash. Gives where the next thing begins.
    fn control(&mut self, bytes: &[u8], at: usize, starred: bool, first: bool) -> usize {
        let count =
            |from: usize, most: usize, is: fn(&u8) -> bool| bytes.get(from..).unwrap_or_default().iter().take(most).take_while(|b| is(b)).count();
        let after = at + count(at, 32, u8::is_ascii_alphabetic);
        let word = std::str::from_utf8(bytes.get(at..after).unwrap_or_default()).unwrap_or_default();
        let minus = bytes.get(after) == Some(&b'-');
        let digits = after + usize::from(minus);
        let end = digits + count(digits, usize::MAX, u8::is_ascii_digit);
        let more = |n: i64, digit: &u8| (n * 10 + i64::from(digit & 15)).min(1 << 40);
        let number = bytes.get(digits..end).filter(|digits| !digits.is_empty()).map(|digits| digits.iter().fold(0, more));
        let number = number.map(|n| {
            // a date is thirty-two bits, and some say it without a sign
            let wraps = matches!(word, "revdttm" | "revdttmdel" | "crdate" | "prdate") && n > i64::from(i32::MAX) && n <= i64::from(u32::MAX);
            let n = if minus { -n } else { n - if wraps { 1 << 32 } else { 0 } };
            n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        });
        let mut next = if number.is_some() { end } else { after };
        next += usize::from(bytes.get(next) == Some(&b' '));
        if word == "bin" {
            let len = usize::try_from(number.unwrap_or(0)).unwrap_or(0);
            let end = next.saturating_add(len).min(bytes.len());
            if let Some(data) = bytes.get(next..end).filter(|d| self.st.dest == Dest::Pict && self.pict.data.len() + d.len() <= MAX_PICT) {
                self.pict.data.extend_from_slice(data);
            }
            return end;
        }
        // for a reader that knows no Unicode a word is one letter
        if self.skip > 0 && self.st.dest.has_letters() {
            self.skip -= 1;
            return next;
        }
        self.word(word, number, starred, first);
        next
    }

    /// The symbol `symbol` after the backslash at `at`. Gives where the next thing begins.
    fn symbol(&mut self, bytes: &[u8], at: usize, symbol: u8) -> usize {
        if symbol == b'\'' {
            let digit = |i: usize| bytes.get(at + 2 + i).and_then(|b| char::from(*b).to_digit(16));
            return match (digit(0), digit(1)) {
                (Some(high), Some(low)) => {
                    self.byte((high * 16 + low) as u8);
                    at + 4
                }
                // what is not two digits is none of it, and all but a digit is read as what it is
                (high, _) => at + 2 + usize::from(high.is_some()),
            };
        }
        if self.skip > 0 {
            self.skip -= 1;
            return at + 2;
        }
        match symbol {
            b'~' | b' ' => self.letter('\u{00A0}'),
            b'-' => self.letter('\u{00AD}'),
            b'_' => self.letter('\u{2011}'),
            b'\n' | b'\r' => self.word("par", None, false, false),
            b'\\' | b'{' | b'}' => self.letter(char::from(symbol)),
            _ => {}
        }
        at + 2
    }

    /// How deep the group being read is.
    fn depth(&self) -> usize {
        self.stack.len()
    }

    /// Ends what the file left open, and gives the document.
    fn finish(mut self) -> Document {
        while self.deeper > 0 || !self.stack.is_empty() {
            self.close();
        }
        self.finish_decoder();
        while !self.asides.is_empty() {
            self.end_story();
        }
        self.settle_styles();
        let ended = self.story.just_ended && self.story.open.is_empty();
        if !self.story.open.is_empty() || (self.story.blocks.is_empty() && self.story.tables.is_empty() && !ended) {
            self.end_paragraph();
        }
        self.close_tables(0);
        let mut doc = self.doc;
        doc.body = self.story.blocks;
        // A file whose last word ends a section ends its last one there.
        let last = doc.body.last_mut().and_then(|b| match std::sync::Arc::make_mut(b) {
            Block::Para(p) => p.section.take(),
            Block::Table(_) => None,
        });
        doc.last_section = last.map_or_else(|| self.section.done(), |section| *section);
        if doc.body.is_empty() {
            doc.body.push(std::sync::Arc::new(Block::Para(Paragraph::new())));
        }
        doc.settings.compat_mode = Some(15);
        doc.settings.sum_paragraph_spacing = !self.larger_space;
        self.notes.settle(&mut doc);
        doc.join_drop_caps();
        doc.ensure_nonempty();
        doc
    }
}

pub(super) fn import(bytes: &[u8]) -> Result<Document, String> {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
    let Some(bytes) = bytes.get(start..).filter(|b| b.starts_with(b"{\\rtf")) else {
        return Err("not an RTF document (it doesn't start with {\\rtf)".into());
    };
    let mut reader = Reader::new();
    reader.read(bytes);
    Ok(reader.finish())
}
