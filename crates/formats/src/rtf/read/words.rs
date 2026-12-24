//! The words, each where it means something.

use wordcraft_doc::para::{COLUMN_BREAK, LINE_BREAK, PAGE_BREAK};

use super::state::{Dest, Line, MAX_OLD_WORDS};
use super::{Reader, names};

/// The words that are a letter.
const LETTERS: [(&str, char); 19] = [
    ("tab", '\t'),
    ("line", LINE_BREAK),
    ("softline", LINE_BREAK),
    ("emdash", '—'),
    ("endash", '–'),
    ("bullet", '•'),
    ("lquote", '‘'),
    ("rquote", '’'),
    ("ldblquote", '“'),
    ("rdblquote", '”'),
    ("emspace", '\u{2003}'),
    ("enspace", '\u{2002}'),
    ("qmspace", '\u{2005}'),
    ("zwj", '\u{200D}'),
    ("zwnj", '\u{200C}'),
    ("zwbo", '\u{200B}'),
    ("zwnbo", '\u{2060}'),
    ("ltrmark", '\u{200E}'),
    ("rtlmark", '\u{200F}'),
];

/// The sides of a page, of a row and of a cell, in the order of the borders.
const SIDES: [&str; 6] = ["t", "l", "b", "r", "h", "v"];

fn side(word: &str, start: &str) -> Option<usize> {
    let side = word.strip_prefix(start)?;
    SIDES.iter().position(|s| *s == side)
}

impl Reader {
    /// The word `w`, with its number. `first` in its group, and `starred` when a reader that does
    /// not know it is to leave the group out.
    pub(super) fn word(&mut self, w: &str, p: Option<i32>, starred: bool, first: bool) {
        // Another word may change the code page, and one that ends a paragraph has the letters
        // before it in front.
        self.finish_decoder();
        match w {
            "upr" => return self.st.both = true,
            "ud" => {
                if let Some(dest) = self.st.unicode.take() {
                    self.st.dest = dest;
                }
                return;
            }
            _ => {}
        }
        if self.st.dest == Dest::Skip || self.destination(w, starred, first) {
            return;
        }
        let n = p.unwrap_or(0);
        if self.st.dest.has_letters() && self.letter_word(w, n) {
            return;
        }
        match self.st.dest {
            Dest::Body => self.body_word(w, p),
            Dest::Fonts => self.font_table_word(w, n),
            Dest::Colors => {
                let part = n.clamp(0, 255) as u8;
                let color = match w {
                    "red" | "green" | "blue" => self.color.get_or_insert((0, 0, 0)),
                    _ => return,
                };
                match w {
                    "red" => color.0 = part,
                    "green" => color.1 = part,
                    _ => color.2 = part,
                }
            }
            Dest::Styles => self.style_word(w, p),
            Dest::Info(_) if w == "f" => self.st.code_page = self.font_pages.get(&n).copied(),
            Dest::Info(_) if w == "plain" => self.st.code_page = None,
            Dest::InfoRoot if w == "version" => self.doc.core.revision = u32::try_from(n).unwrap_or(0),
            Dest::Lists | Dest::List | Dest::Level | Dest::Overrides => self.list_word(w, p),
            Dest::Pn => self.pn_word(w, p),
            Dest::Code | Dest::BookmarkStart | Dest::BookmarkEnd => {
                self.char_word(w, p);
            }
            Dest::Pict | Dest::PictProps => self.pict_word(w, n),
            Dest::Shape => self.shape_word(w, n),
            Dest::OldChar => self.old_word(w, p),
            Dest::OldPara => {
                if w == "pard" {
                    self.st.pard();
                } else if !self.para_word(w, p) {
                    self.line_word(w, n);
                }
            }
            _ if self.is_time() => self.time_word(w, n),
            _ => {}
        }
    }

    /// A word that is a letter.
    fn letter_word(&mut self, w: &str, n: i32) -> bool {
        match w {
            "u" => self.unicode(n),
            "uc" => self.st.uc = usize::try_from(n).unwrap_or(0).min(64),
            _ => {
                let Some((_, letter)) = LETTERS.iter().find(|(word, _)| *word == w) else { return false };
                self.letter(*letter);
            }
        }
        true
    }

    fn time_word(&mut self, w: &str, n: i32) {
        let n = n.clamp(0, 9999) as u32;
        match w {
            "yr" => self.time.0 = n,
            "mo" => self.time.1 = n,
            "dy" => self.time.2 = n,
            "hr" => self.time.3 = n,
            "min" => self.time.4 = n,
            _ => {}
        }
    }

    fn font_table_word(&mut self, w: &str, n: i32) {
        let page = |n: i32| u16::try_from(n).ok().filter(|page| craft_codepage::is_text_code_page(*page));
        match w {
            "f" => {
                self.end_font();
                self.font = (n, None);
                self.st.code_page = None;
            }
            "fcharset" => self.font.1 = craft_codepage::charset_code_page(n),
            "cpg" => self.font.1 = page(n).or(self.font.1),
            _ => return,
        }
        // its name is in the font's own code page
        self.st.code_page = self.font.1;
    }

    /// A word of the look letters had before it was changed.
    fn old_word(&mut self, w: &str, p: Option<i32>) {
        if matches!(w, "crauth" | "crdate") {
            self.char_word(w, p);
        } else if let Some(old) = self.st.old.as_mut() {
            let old = std::sync::Arc::make_mut(old);
            if old.len() < MAX_OLD_WORDS {
                old.push((w.to_string(), p));
            }
        }
    }

    fn body_word(&mut self, w: &str, p: Option<i32>) {
        let n = p.unwrap_or(0);
        match w {
            "par" => return self.end_paragraph(),
            "cell" => return self.end_cell(1),
            "nestcell" => return self.end_cell(self.table_depth().max(2)),
            "row" => return self.end_row(1),
            "nestrow" => return self.end_row(self.story.tables.len().max(2)),
            "sect" => return self.end_section(),
            "page" | "softpage" => return self.letter(PAGE_BREAK),
            "column" | "softcol" => return self.letter(COLUMN_BREAK),
            "plain" => return self.st.plain(),
            "pard" => return self.st.pard(),
            "chftn" => return self.note_mark(),
            "ftnalt" => return self.is_endnote(),
            "chpgn" => return self.counter("PAGE"),
            "sectnum" => return self.counter("SECTION"),
            "chdate" | "chdpl" | "chdpa" => return self.counter("DATE"),
            "chtime" => return self.counter("TIME"),
            "fldlock" | "flddirty" | "fldedit" => return self.field_word(w),
            _ => {}
        }
        if self.char_word(w, p) || self.line_side(w) || self.line_word(w, n) || self.para_word(w, p) {
            return;
        }
        if self.table_word(w, n) || self.section_word(w, p) {
            return;
        }
        self.document_word(w, p);
    }

    /// The side of a page, a row or a cell whose line the words that come describe.
    fn line_side(&mut self, w: &str) -> bool {
        let line = side(w, "clbrdr")
            .filter(|s| *s < 4)
            .map(Line::Cell)
            .or_else(|| side(w, "trbrdr").map(Line::Row))
            .or_else(|| side(w, "pgbrdr").filter(|s| *s < 4).map(Line::Page));
        let line = match w {
            "chbrdr" => return false,
            // the lines from corner to corner of a cell
            "cldglu" | "cldgll" => Some(Line::Para(0)),
            _ => line,
        };
        if let Some(line) = line {
            self.st.border = Some(line);
            // said and not described, there is none
            match line {
                Line::Cell(_) | Line::Row(_) => self.no_line(),
                _ => {}
            }
        }
        line.is_some()
    }

    /// A word of the whole document.
    fn document_word(&mut self, w: &str, p: Option<i32>) {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        let text_page = |n: i32| u16::try_from(n).ok().filter(|page| craft_codepage::is_text_code_page(*page));
        let settings = &mut self.doc.settings;
        match w {
            "ansicpg" => self.ansi = text_page(n).or(self.ansi),
            "mac" if self.ansi.is_none() => self.ansi = Some(craft_codepage::MAC_ROMAN_CODE_PAGE),
            "pc" if self.ansi.is_none() => self.ansi = Some(437),
            "pca" if self.ansi.is_none() => self.ansi = Some(850),
            "deff" => self.default_font = n,
            "deflang" => self.language = u32::try_from(n).ok().and_then(super::names::language).map(str::to_string),
            "widowctrl" => self.styles.widow = on,
            "htmautsp" => self.larger_space = on,
            "deftab" if n > 0 => settings.default_tab = super::look::points(n),
            "facingp" => settings.even_odd_headers = on,
            "margmirror" => settings.mirror_margins = on,
            "gutterprl" => settings.gutter_at_top = on,
            "revisions" => settings.track_changes = on,
            "revprot" | "annotprot" | "formprot" | "readprot" if on => {
                settings.protection = names::PROTECTIONS.iter().find(|(.., word)| *word == w).map(|(mode, ..)| (*mode).to_string());
            }
            "enforceprot" if !on => settings.protection = None,
            "hyphauto" => settings.auto_hyphenation = on,
            "hyphhotz" if n > 0 => settings.hyphenation_zone = super::look::points(n),
            "hyphcaps" => settings.hyphenate_caps = on,
            "hyphconsec" => settings.consecutive_hyphen_limit = u32::try_from(n).unwrap_or(0),
            _ => {
                self.document_note_word(w, n);
            }
        }
    }
}
