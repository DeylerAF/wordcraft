//! The groups: what begins and ends with each, and where the text of one goes.

use std::sync::Arc;

use super::state::{Band, Change, CommentWord, Dest, MAX_ENTRIES, MAX_GROUPS, MAX_NAME, Pages, State};
use super::{End, Reader};

/// Destinations with nothing for a document.
const LEFT_OUT: [&str; 60] = [
    "pntext",
    "listtext",
    "nonshppict",
    "xe",
    "tc",
    "tcn",
    "txe",
    "rxe",
    "private",
    "comment",
    "operator",
    "hlinkbase",
    "revtime",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "xmlnstbl",
    "rsidtbl",
    "mmathPr",
    "pgdsctbl",
    "filetbl",
    "listpicture",
    "userprops",
    "docvar",
    "objdata",
    "objclass",
    "objname",
    "objalias",
    "objsect",
    "objtime",
    "fontemb",
    "fontfile",
    "panose",
    "falt",
    "mhtmltag",
    "htmltag",
    "pnseclvl",
    "pgptbl",
    "nonesttables",
    "ftnsep",
    "ftnsepc",
    "ftncn",
    "aftnsep",
    "aftnsepc",
    "aftncn",
    "defchp",
    "defpap",
    "wgrffmtfilter",
    "oldsprops",
    "oldtprops",
    "levelnumbers",
    "liststylename",
    "template",
    "nextfile",
    "password",
    "passwordhash",
    "xmlopen",
    "atntime",
    "blipuid",
];

/// The programs whose words are only what a paragraph changes in its style.
const PARTIAL: [&str; 4] = ["LibreOffice", "OpenOffice", "Collabora", "NeoOffice"];

impl Dest {
    /// Whether what is read there is letters, so that some may stand for others.
    pub(super) fn has_letters(self) -> bool {
        !matches!(self, Dest::Skip | Dest::Colors | Dest::InfoRoot | Dest::Time(_) | Dest::Lists | Dest::Overrides | Dest::Pict | Dest::Shape)
    }

    /// Whether what is read there is the name, or the text, that the group is.
    fn is_text(self) -> bool {
        matches!(
            self,
            Dest::Info(_)
                | Dest::ListName
                | Dest::LevelText
                | Dest::PnBefore
                | Dest::PnAfter
                | Dest::BookmarkStart
                | Dest::BookmarkEnd
                | Dest::Comment(_)
                | Dest::ShapeName
                | Dest::ShapeValue
        )
    }
}

impl Reader {
    pub(super) fn open(&mut self) {
        self.finish_decoder();
        if self.stack.len() >= MAX_GROUPS {
            self.deeper += 1;
            return;
        }
        self.stack.push(self.st.clone());
        self.st.begins = self.story.open.place();
        if std::mem::take(&mut self.st.both) {
            self.st.unicode = Some(std::mem::replace(&mut self.st.dest, Dest::Skip));
        }
    }

    pub(super) fn close(&mut self) {
        self.finish_decoder();
        self.skip = 0;
        // the other half of a letter of the text may be in the next group
        if self.st.dest != Dest::Body {
            self.high = None;
        }
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let depth = self.depth();
        while depth > 0 && self.ends.last().is_some_and(|(at, _)| *at >= depth) {
            if let Some((_, end)) = self.ends.pop() {
                self.end(end);
            }
        }
        // the last entry of a table may end with the group and nothing else
        match self.st.dest {
            Dest::Fonts => self.end_font(),
            Dest::Styles => self.end_style(),
            Dest::Authors => self.end_author(),
            _ => {}
        }
        let begins = self.st.begins;
        if self.st.dest == Dest::Body {
            self.closed = Some((begins, self.story.open.place()));
        }
        if let Some(outer) = self.stack.pop() {
            self.st = outer;
        }
    }

    /// Ends `end` with the group being read.
    pub(super) fn at_end(&mut self, end: End) {
        self.ends.push((self.depth(), end));
    }

    fn end(&mut self, end: End) {
        match end {
            End::Story => self.end_story(),
            End::Field => self.end_field(),
            End::Pict => self.end_pict(),
            End::Text(dest) => self.end_text(dest),
            End::Level(over) => self.end_level(over),
            End::List => self.end_list(),
            End::Shape => self.end_shape(),
            End::Nested(outer) => (self.story.row, self.story.cell) = *outer,
            End::Pn => {
                let pn = self.lists.pn.take().map(Arc::new);
                self.outer(|outer| outer.par.pn = pn);
            }
            End::OldChar => {
                let (old, change) = (self.st.old.take(), self.st.change);
                self.outer(|outer| (outer.old, outer.change) = (old, change));
            }
            End::OldPara => {
                let (old, inner) = (Arc::new(self.st.par.clone()), self.st.par_change);
                self.outer(|outer| {
                    outer.old_par = Some(old);
                    // who changed it is said in there, or beside it
                    if inner != Change::default() {
                        outer.par_change = inner;
                    }
                });
            }
        }
    }

    /// Changes the state of the group around this one.
    fn outer(&mut self, change: impl FnOnce(&mut State)) {
        if let Some(outer) = self.stack.last_mut() {
            change(outer);
        }
    }

    pub(super) fn goes_to(&mut self, dest: Dest) {
        self.st.dest = dest;
        if dest.is_text() {
            self.name.clear();
            self.at_end(End::Text(dest));
        }
    }

    /// A word that says where the text of its group goes; false for any other.
    pub(super) fn destination(&mut self, w: &str, starred: bool, first: bool) -> bool {
        if LEFT_OUT.contains(&w) {
            self.st.dest = Dest::Skip;
            return true;
        }
        let known = match self.st.dest {
            Dest::Body => self.body_destination(w) || self.text_destination(w),
            Dest::InfoRoot if first => {
                self.goes_to(match w {
                    "title" => Dest::Info(0),
                    "author" => Dest::Info(1),
                    "subject" => Dest::Info(2),
                    "keywords" => Dest::Info(3),
                    "doccomm" => Dest::Info(4),
                    "category" => Dest::Info(5),
                    "creatim" => Dest::Time(false),
                    "revtim" => Dest::Time(true),
                    _ => Dest::Skip,
                });
                if matches!(self.st.dest, Dest::Time(_)) {
                    self.time = (0, 1, 1, 0, 0);
                    self.at_end(End::Text(self.st.dest));
                }
                true
            }
            Dest::Lists | Dest::List | Dest::Level | Dest::Overrides => self.list_destination(w),
            Dest::Pn => {
                match w {
                    "pntxtb" => self.goes_to(Dest::PnBefore),
                    "pntxta" => self.goes_to(Dest::PnAfter),
                    _ => return false,
                }
                true
            }
            Dest::Code | Dest::ShapeValue => self.text_destination(w),
            // what is no text of its own is none of the document's title either
            Dest::Info(_) if first && matches!(w, "fonttbl" | "colortbl" | "stylesheet" | "pict" | "object") => {
                self.st.dest = Dest::Skip;
                true
            }
            Dest::Time(_) if first && w.ends_with("tim") => {
                self.st.dest = Dest::Skip;
                true
            }
            Dest::Pict | Dest::PictProps | Dest::Shape => self.drawing_destination(w),
            _ => false,
        };
        // a style of letters, of a section or of a table is said this way, and is no unknown one
        let entry = self.st.dest == Dest::Styles && matches!(w, "cs" | "ds" | "ts" | "s");
        if !known && starred && first && !entry {
            self.st.dest = Dest::Skip;
        }
        known || (starred && first && !entry)
    }

    fn list_destination(&mut self, w: &str) -> bool {
        match w {
            "list" | "listoverride" => {
                self.begin_list();
                self.st.dest = Dest::List;
                self.at_end(End::List);
            }
            "listlevel" | "lfolevel" => {
                let over = w == "lfolevel";
                self.begin_level(over);
                self.st.dest = Dest::Level;
                self.at_end(End::Level(over));
            }
            "leveltext" => self.goes_to(Dest::LevelText),
            "listname" => self.goes_to(Dest::ListName),
            _ => return false,
        }
        true
    }

    /// The tables in front of the text, and what of the text is a text of its own.
    fn body_destination(&mut self, w: &str) -> bool {
        match w {
            "fonttbl" => self.goes_to(Dest::Fonts),
            "colortbl" => {
                (self.color, self.st.dest) = (None, Dest::Colors);
                self.colors.clear();
            }
            "stylesheet" => {
                self.goes_to(Dest::Styles);
                self.st.plain();
                self.st.pard();
            }
            "info" => self.goes_to(Dest::InfoRoot),
            "generator" => self.goes_to(Dest::Info(6)),
            "listtable" => self.goes_to(Dest::Lists),
            "listoverridetable" => self.goes_to(Dest::Overrides),
            "revtbl" => {
                self.name.clear();
                self.goes_to(Dest::Authors);
            }
            "bkmkstart" => self.goes_to(Dest::BookmarkStart),
            "bkmkend" => self.goes_to(Dest::BookmarkEnd),
            "atrfstart" => self.goes_to(Dest::Comment(CommentWord::Start)),
            "atrfend" => self.goes_to(Dest::Comment(CommentWord::End)),
            "atnid" => self.goes_to(Dest::Comment(CommentWord::Initials)),
            "atnauthor" => self.goes_to(Dest::Comment(CommentWord::Author)),
            "atndate" => {
                self.time = (0, 1, 1, 0, 0);
                self.goes_to(Dest::Comment(CommentWord::Date));
            }
            "atnref" => self.goes_to(Dest::Comment(CommentWord::Reference)),
            "atnparent" => self.goes_to(Dest::Comment(CommentWord::Parent)),
            "footnote" => self.begin_note(),
            "annotation" => self.begin_comment(),
            "header" | "headerl" | "headerr" | "headerf" | "footer" | "footerl" | "footerr" | "footerf" => {
                let pages = match w.as_bytes().get(6) {
                    Some(b'f') => Pages::First,
                    Some(b'l') => Pages::Even,
                    _ => Pages::All,
                };
                self.begin_band(Band { footer: w.starts_with("footer"), pages });
            }
            "pn" => {
                self.begin_pn();
                self.st.dest = Dest::Pn;
                self.at_end(End::Pn);
            }
            "nesttableprops" => {
                let outer = (std::mem::take(&mut self.story.row), std::mem::take(&mut self.story.cell));
                self.at_end(End::Nested(Box::new(outer)));
            }
            "oldcprops" => {
                self.st.old = Some(Arc::default());
                self.st.dest = Dest::OldChar;
                self.at_end(End::OldChar);
            }
            "oldpprops" => {
                self.st.pard();
                self.st.dest = Dest::OldPara;
                self.at_end(End::OldPara);
            }
            _ => return false,
        }
        true
    }

    /// The parts of the text that are not letters.
    fn text_destination(&mut self, w: &str) -> bool {
        match w {
            "field" => {
                if self.begin_field() {
                    self.at_end(End::Field);
                }
            }
            "fldinst" => self.begin_code(),
            "fldrslt" => self.begin_result(),
            _ => return self.drawing_destination(w),
        }
        true
    }

    pub(super) fn end_font(&mut self) {
        let name = std::mem::take(&mut self.name);
        let name = name.trim();
        if name.len() > MAX_NAME && !std::mem::replace(&mut self.said[0], true) {
            log::warn!("RTF import: font names longer than {MAX_NAME} bytes are dropped; that text keeps the default font");
        }
        if !name.is_empty() && name.len() <= MAX_NAME && self.fonts.len() < MAX_ENTRIES {
            self.fonts.insert(self.font.0, name.to_string());
            if let Some(page) = self.font.1 {
                self.font_pages.insert(self.font.0, page);
            }
        }
        self.font.1 = None;
    }

    pub(super) fn end_author(&mut self) {
        let name = std::mem::take(&mut self.name);
        if !name.trim().is_empty() && self.authors.len() < 10_000 {
            self.authors.push(name.trim().to_string());
        }
    }

    /// Ends a group that is a name or a text.
    fn end_text(&mut self, dest: Dest) {
        let text = std::mem::take(&mut self.name);
        let core = &mut self.doc.core;
        match dest {
            Dest::Info(which) => {
                let text = text.trim().to_string();
                match which {
                    0 => core.title = text,
                    1 => core.creator = text,
                    2 => core.subject = text,
                    3 => core.keywords = text,
                    4 => core.description = text,
                    5 => core.category = text,
                    // the program that wrote the file
                    _ => self.partial = PARTIAL.iter().any(|name| text.contains(name)),
                }
            }
            Dest::Time(saved) if self.time.0 > 0 => {
                let date = super::date::iso_date(self.time);
                if saved { core.modified = date } else { core.created = date }
            }
            Dest::ListName => self.lists.name(text.trim().trim_end_matches(';')),
            Dest::LevelText => self.lists.level_text(&text),
            Dest::PnBefore | Dest::PnAfter => self.lists.pn_text(dest == Dest::PnBefore, text),
            Dest::BookmarkStart | Dest::BookmarkEnd => self.bookmark(text.trim(), dest == Dest::BookmarkStart),
            Dest::Comment(word) => self.comment_word(word, text.trim()),
            Dest::ShapeName => self.shape_name(text.trim()),
            Dest::ShapeValue => self.shape_value(text),
            _ => {}
        }
    }
}
