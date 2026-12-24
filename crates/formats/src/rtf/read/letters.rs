//! The letters: from the bytes and the words of the file to where they go.

use std::sync::Arc;

use encoding_rs::{CoderResult, Encoding};
use wordcraft_doc::para::{COLUMN_BREAK, LINE_BREAK, OBJ, PAGE_BREAK};
use wordcraft_doc::props::{CharProps, PropChange};
use wordcraft_doc::{Revision, RevisionKind};

use super::state::{Change, CommentWord, Dest, MAX_ENTRIES, MAX_NAME, MAX_PICT, OldWords, State};
use super::{Reader, date};

/// Most letters of the value of a property of a shape, whose outline may be one.
const MAX_VALUE: usize = 1 << 20;
/// Most letters of the code of a field.
const MAX_CODE: usize = 4096;
/// Most letters of a text of the document's information.
const MAX_INFO: usize = 64 << 10;

/// The number of UTF-8 among the code pages.
const UTF8: u16 = 65_001;

/// The code page that a file says; none for one that is not known.
pub(super) fn code_page(n: i32) -> Option<u16> {
    u16::try_from(n).ok().filter(|page| *page == UTF8 || craft_codepage::is_text_code_page(*page))
}

/// How a code page with letters of more than one byte is read; none for the others.
fn multibyte(code_page: u16) -> Option<&'static Encoding> {
    if code_page == UTF8 {
        return Some(encoding_rs::UTF_8);
    }
    Encoding::for_label(craft_codepage::multibyte_encoding_name(code_page)?.as_bytes())
}

/// Adds `text` to `to`, as far as `most` letters go.
fn add(to: &mut String, text: &str, most: usize) {
    if to.len() + text.len() <= most {
        to.push_str(text);
    } else {
        to.extend(text.chars().take(most.saturating_sub(to.len())));
    }
}

impl Reader {
    /// The code page of the font of the letters, else that of the document's font, else its own.
    fn code_page(&self) -> u16 {
        self.st.code_page.or_else(|| self.font_pages.get(&self.default_font).copied()).or(self.ansi).unwrap_or(1252)
    }

    /// The code page of the letters of a font of the character set `n`. The plain ones of Windows
    /// say nothing against a document that is in UTF-8.
    pub(super) fn charset(&self, n: i32) -> Option<u16> {
        craft_codepage::charset_code_page(n).map(|page| if page == 1252 { self.ansi.filter(|own| *own == UTF8).unwrap_or(page) } else { page })
    }

    /// A byte that the file says in two digits.
    pub(super) fn byte(&mut self, byte: u8) {
        if self.st.dest == Dest::Pict {
            // digits of a picture, said each as a letter
            return self.digits(&[byte]);
        }
        if self.skip > 0 {
            self.skip -= 1;
        } else if byte == b';' && self.st.dest == Dest::Fonts {
            // said so, it is a part of the font's name
            self.letter(';');
        } else {
            self.decode(&[byte]);
        }
    }

    /// Bytes as they are in the file.
    pub(super) fn run(&mut self, bytes: &[u8]) {
        if self.st.dest == Dest::Pict {
            return self.digits(bytes);
        }
        let skip = self.skip.min(bytes.len());
        self.skip -= skip;
        let bytes = bytes.get(skip..).unwrap_or_default();
        match std::str::from_utf8(bytes) {
            Ok(text) if text.is_ascii() && self.decoder.is_none() => self.text(text),
            _ => self.decode(bytes),
        }
    }

    fn decode(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let page = self.code_page();
        let Some(encoding) = multibyte(page) else {
            self.finish_decoder();
            let text: String = bytes.iter().map(|b| craft_codepage::code_page_byte(page, *b)).collect();
            return self.text(&text);
        };
        if self.decoder.as_ref().is_none_or(|(of, _)| *of != page) {
            self.finish_decoder();
            // The code page is said, and a run that begins as a mark of another does not change it.
            self.decoder = Some((page, encoding.new_decoder_without_bom_handling()));
        }
        self.feed(bytes, false);
    }

    fn feed(&mut self, mut bytes: &[u8], last: bool) {
        let Some((page, mut decoder)) = self.decoder.take() else { return };
        let mut out = String::with_capacity(bytes.len().saturating_mul(2).max(16));
        loop {
            let (result, read, _) = decoder.decode_to_string(bytes, &mut out, last);
            bytes = bytes.get(read..).unwrap_or_default();
            if result != CoderResult::OutputFull {
                break;
            }
            out.reserve(bytes.len().saturating_mul(2).max(16));
        }
        if !last {
            self.decoder = Some((page, decoder));
        }
        if !out.is_empty() {
            self.text(&out);
        }
    }

    /// Ends letters of more than one byte, the last of which may be cut.
    pub(super) fn finish_decoder(&mut self) {
        if self.decoder.is_some() {
            self.feed(&[], true);
        }
    }

    /// The bytes of a picture, two digits each.
    fn digits(&mut self, bytes: &[u8]) {
        for digit in bytes.iter().filter_map(|b| char::from(*b).to_digit(16)) {
            match self.pict.half.take() {
                Some(high) if self.pict.data.len() < MAX_PICT => self.pict.data.push((high * 16 + digit) as u8),
                Some(_) => {}
                None => self.pict.half = Some(digit),
            }
        }
    }

    /// `\uN`, half a letter when it takes two of them.
    pub(super) fn unicode(&mut self, n: i32) {
        let unit = n.rem_euclid(65_536) as u16;
        // a letter never stands for one that is said after it
        self.skip = 0;
        if (0xD800..0xDC00).contains(&unit) {
            self.high = Some(unit);
        } else {
            let whole = match self.high.take() {
                Some(high) if (0xDC00..0xE000).contains(&unit) => char::decode_utf16([high, unit]).next().and_then(Result::ok),
                _ => char::from_u32(u32::from(unit)),
            };
            self.letter(whole.unwrap_or('\u{FFFD}'));
        }
        self.skip = self.st.uc;
    }

    /// A letter that a word or a symbol is.
    pub(super) fn letter(&mut self, c: char) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        self.finish_decoder();
        if self.st.dest == Dest::Fonts {
            return add(&mut self.name, c.encode_utf8(&mut [0; 4]), MAX_NAME + 1);
        }
        self.text(c.encode_utf8(&mut [0; 4]));
    }

    /// Letters, where they go.
    pub(super) fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // half a letter goes with the half right after it, and with no other
        if self.high.take().is_some() {
            self.text("\u{FFFD}");
        }
        match self.st.dest {
            Dest::Body => {
                let look = self.look();
                // a letter that stands for an object, or for nothing, is no letter of a text
                let odd = |c: char| c == OBJ || (c.is_control() && !matches!(c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK));
                if text.contains(odd) {
                    let text: String = text.chars().map(|c| if c == OBJ { '\u{FFFD}' } else { c }).filter(|c| !odd(*c)).collect();
                    self.story.open.push(&text, &look);
                } else {
                    self.story.open.push(text, &look);
                }
                (self.story.just_ended, self.after_shape) = (false, false);
            }
            Dest::Fonts | Dest::Styles | Dest::Authors => {
                for (i, name) in text.split(';').enumerate() {
                    if i > 0 {
                        match self.st.dest {
                            Dest::Fonts => self.end_font(),
                            Dest::Styles => self.end_style(),
                            _ => self.end_author(),
                        }
                    }
                    add(&mut self.name, name, MAX_NAME + 1);
                }
            }
            Dest::Colors => {
                for _ in text.matches(';') {
                    let color = self.color.take().map(|(r, g, b)| wordcraft_doc::props::Rgb(r, g, b));
                    if self.colors.len() < MAX_ENTRIES {
                        self.colors.push(color);
                    }
                }
            }
            Dest::Code => self.code(text, MAX_CODE),
            Dest::ShapeValue => add(&mut self.name, text, MAX_VALUE),
            Dest::Info(_) => add(&mut self.name, text, MAX_INFO),
            Dest::ListName
            | Dest::LevelText
            | Dest::PnBefore
            | Dest::PnAfter
            | Dest::BookmarkStart
            | Dest::BookmarkEnd
            | Dest::Comment(_)
            | Dest::ShapeName => add(&mut self.name, text, MAX_NAME),
            _ => {}
        }
    }

    /// The words of the letters being read, with the changes that are tracked. The style of the
    /// letters is still its number.
    pub(super) fn look(&mut self) -> Arc<CharProps> {
        let State { ins, del, change, .. } = self.st;
        if !ins.on && !del.on && self.st.old.is_none() {
            return self.st.chr.clone();
        }
        let mut look = (*self.st.chr).clone();
        look.ins = ins.on.then(|| self.revision(RevisionKind::Insert, ins)).flatten();
        look.del = del.on.then(|| self.revision(RevisionKind::Delete, del)).flatten();
        if let Some(old) = self.st.old.clone() {
            let before = self.look_before(&old);
            look.fmt_change = self.revision(RevisionKind::Format, change).and_then(|rev| PropChange::boxed(rev, before));
        }
        Arc::new(look)
    }

    /// The words of the letters before they were changed: these ones, with `old` said after them.
    fn look_before(&mut self, old: &OldWords) -> CharProps {
        let outer = std::mem::take(&mut self.st);
        self.st = State { chr: outer.chr.clone(), shade: outer.shade, ..State::default() };
        for (word, number) in old {
            match word.as_str() {
                "plain" => self.st.plain(),
                _ => {
                    self.char_word(word, *number);
                }
            }
        }
        let before = std::mem::replace(&mut self.st, outer);
        CharProps { link: None, ..(*before.chr).clone() }
    }

    /// The number here of a tracked change.
    pub(super) fn revision(&mut self, kind: RevisionKind, change: Change) -> Option<u32> {
        let key = (kind, change.author, change.date);
        if let Some(known) = self.revisions.get(&key) {
            return Some(*known);
        }
        let rev = u32::try_from(self.doc.revisions.len()).ok()?;
        let author = usize::try_from(change.author).ok().and_then(|n| self.authors.get(n)).cloned();
        let author = author.filter(|name| !name.is_empty()).unwrap_or_else(|| "Unknown".to_string());
        self.doc.revisions.push(Revision::new(kind, author, date::dttm_to_iso(change.date).unwrap_or_default()));
        self.revisions.insert(key, rev);
        Some(rev)
    }

    /// Whether the text being read is a date that the file says in words.
    pub(super) fn is_time(&self) -> bool {
        matches!(self.st.dest, Dest::Time(_) | Dest::Comment(CommentWord::Date))
    }
}
