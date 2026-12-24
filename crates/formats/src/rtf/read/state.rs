//! What is kept while a file is read: the state each group begins with and gives back, the
//! paragraph being read, and the stories set aside while another is.

use std::sync::Arc;

use wordcraft_doc::numbering::Level;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::{Border, CharProps, ParaProps, TabAlign, TabLeader};
use wordcraft_doc::section::SectionProps;
use wordcraft_doc::{Blocks, InlineObject};

use super::fields::OpenField;
use super::tables::{CellDef, RowDef, Rows};

/// Deepest nesting of groups that is followed; what is deeper shares the innermost state.
pub(super) const MAX_GROUPS: usize = 512;
/// Largest picture that is read, in bytes.
pub(super) const MAX_PICT: usize = 64 << 20;
/// Most notes, and most comments, that are read, and most blocks of the text of each.
pub(super) const MAX_NOTES: usize = 5_000;
pub(super) const MAX_NOTE_BLOCKS: usize = 500;
pub(super) const MAX_SECTIONS: usize = 10_000;
/// Most entries of a table of the file: its fonts, colours, styles, lists, authors.
pub(super) const MAX_ENTRIES: usize = 4096;
/// Most letters of a name.
pub(super) const MAX_NAME: usize = 256;
/// Most words that are kept of the look a run had before it was changed.
pub(super) const MAX_OLD_WORDS: usize = 64;

/// Where the text of a group goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Dest {
    #[default]
    Body,
    Skip,
    Fonts,
    Colors,
    Styles,
    InfoRoot,
    /// A text of the document's information.
    Info(u8),
    /// When it was made (false) or saved (true).
    Time(bool),
    Lists,
    List,
    ListName,
    Level,
    LevelText,
    Overrides,
    Authors,
    /// The old numbering of a paragraph, and the text before and after its number.
    Pn,
    PnBefore,
    PnAfter,
    /// The code of a field.
    Code,
    Pict,
    PictProps,
    BookmarkStart,
    BookmarkEnd,
    /// A word of a comment that has a text.
    Comment(CommentWord),
    /// The look of letters, or of a paragraph, before it was changed.
    OldChar,
    OldPara,
    /// The description of a shape, and the name and the value of one of its properties.
    Shape,
    ShapeName,
    ShapeValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommentWord {
    Start,
    End,
    Initials,
    Author,
    Date,
    Reference,
    Parent,
}

/// Of which letters the next words of a look are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Script {
    #[default]
    Latin,
    High,
    Complex,
    Asian,
}

/// A tracked change: its author's number in the file, and when it was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Change {
    pub(super) on: bool,
    pub(super) author: i32,
    pub(super) date: u32,
}

/// The words of the look letters had before it was changed: only what was changed, as in a file
/// of Word, so they are said again over the look of each run.
pub(super) type OldWords = Vec<(String, Option<i32>)>;

/// The line that is being described.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Char,
    /// The sides of a paragraph, one bit each, in the order of [`side_of`].
    Para(u8),
    Cell(usize),
    Row(usize),
    Page(usize),
}

/// The old numbering of a paragraph (`\pn`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pn {
    pub(super) level: Level,
    pub(super) before: String,
    pub(super) after: String,
}

/// What a paragraph is, as its words say.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ParaState {
    pub(super) props: Arc<ParaProps>,
    /// Its style's number.
    pub(super) style: i32,
    /// Its list and level.
    pub(super) list: Option<(i32, u8)>,
    pub(super) pn: Option<Arc<Pn>>,
    /// `\sl` and `\slmult`, which say one thing together.
    pub(super) line: (i32, bool),
    /// The strength, the ink and the paper of its shading.
    pub(super) shade: (i32, i32, i32),
    pub(super) table: bool,
    pub(super) depth: Option<usize>,
    /// The wrap of a frame that a frame word makes later in the paragraph (`\wrapdefault` and the others).
    pub(super) frame_wrap: Option<&'static str>,
}

/// The state of a group.
#[derive(Clone, Debug)]
pub(super) struct State {
    pub(super) dest: Dest,
    /// What the words say of the letters.
    pub(super) chr: Arc<CharProps>,
    pub(super) script: Script,
    pub(super) shade: (i32, i32, i32),
    pub(super) ins: Change,
    pub(super) del: Change,
    pub(super) old: Option<Arc<OldWords>>,
    pub(super) change: Change,
    pub(super) par: ParaState,
    pub(super) old_par: Option<Arc<ParaState>>,
    pub(super) par_change: Change,
    /// How many letters stand for a reader that knows no Unicode after each `\u`.
    pub(super) uc: usize,
    /// The code page of the font, when it has one.
    pub(super) code_page: Option<u16>,
    pub(super) tab: (TabAlign, TabLeader),
    pub(super) border: Option<Line>,
    /// The field this is a part of.
    pub(super) field: Option<usize>,
    /// In `\upr`: its first group is for readers without Unicode, and what `\ud` has goes here.
    pub(super) both: bool,
    pub(super) unicode: Option<Dest>,
    /// Where in the paragraph the group begins.
    pub(super) begins: Place,
}

impl Default for State {
    fn default() -> Self {
        State {
            dest: Dest::Body,
            chr: Arc::default(),
            script: Script::Latin,
            shade: (0, 0, 0),
            ins: Change::default(),
            del: Change::default(),
            old: None,
            change: Change::default(),
            par: ParaState::default(),
            old_par: None,
            par_change: Change::default(),
            uc: 1,
            code_page: None,
            tab: (TabAlign::Left, TabLeader::None),
            border: None,
            field: None,
            both: false,
            unicode: None,
            begins: Place::default(),
        }
    }
}

impl State {
    /// `\plain`: letters without any look. A link is of its field, not of the letters.
    pub(super) fn plain(&mut self) {
        self.chr = Arc::new(CharProps { link: self.chr.link.clone(), ..CharProps::default() });
        (self.script, self.shade, self.code_page) = (Script::Latin, (0, 0, 0), None);
        (self.ins, self.del, self.old, self.change) = (Change::default(), Change::default(), None, Change::default());
    }

    /// `\pard`: a paragraph without any look.
    pub(super) fn pard(&mut self) {
        self.par = ParaState::default();
        (self.old_par, self.par_change) = (None, Change::default());
        (self.tab, self.border) = ((TabAlign::Left, TabLeader::None), None);
    }
}

/// A place in the paragraph being read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) text: usize,
    pub(super) objects: usize,
}

/// The paragraph being read.
#[derive(Clone, Debug, Default)]
pub(super) struct Open {
    pub(super) text: String,
    pub(super) runs: Vec<(usize, Arc<CharProps>)>,
    pub(super) objects: Vec<InlineObject>,
}

impl Open {
    pub(super) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(super) fn place(&self) -> Place {
        Place { text: self.text.len(), objects: self.objects.len() }
    }

    pub(super) fn push(&mut self, text: &str, chr: &Arc<CharProps>) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some((len, same)) if Arc::ptr_eq(same, chr) || same == chr => *len += text.len(),
            _ => self.runs.push((text.len(), chr.clone())),
        }
    }

    pub(super) fn object(&mut self, object: InlineObject, chr: &Arc<CharProps>) {
        self.objects.push(object);
        self.text.push(OBJ);
        self.runs.push((OBJ.len_utf8(), chr.clone()));
    }

    /// Takes away what stands after `place`, and gives it.
    pub(super) fn cut(&mut self, place: Place) -> Open {
        let at = place.text.min(self.text.len());
        if !self.text.is_char_boundary(at) {
            return Open::default();
        }
        let mut rest =
            Open { text: self.text.split_off(at), runs: Vec::new(), objects: self.objects.split_off(place.objects.min(self.objects.len())) };
        let mut start = 0;
        for (len, chr) in std::mem::take(&mut self.runs) {
            let end = start + len;
            let before = at.clamp(start, end) - start;
            if before > 0 {
                self.runs.push((before, chr.clone()));
            }
            if len > before {
                rest.runs.push((len - before, chr));
            }
            start = end;
        }
        rest
    }

    pub(super) fn append(&mut self, rest: Open) {
        self.text.push_str(&rest.text);
        self.runs.extend(rest.runs);
        self.objects.extend(rest.objects);
    }
}

/// A story being read: the text of the document, a header, a note, a text box.
#[derive(Default)]
pub(super) struct Story {
    pub(super) blocks: Blocks,
    pub(super) open: Open,
    /// The tables it is in the middle of, each in a cell of the one before.
    pub(super) tables: Vec<Rows>,
    pub(super) row: RowDef,
    pub(super) cell: CellDef,
    pub(super) fields: Vec<OpenField>,
    /// How many paragraphs have ended.
    pub(super) paragraphs: u64,
    /// The words that end a paragraph were the last ones.
    pub(super) just_ended: bool,
    /// The large first letter of the paragraph that comes.
    pub(super) letter: Option<Box<wordcraft_doc::Paragraph>>,
}

/// Which header or footer: one of the footers, and of which pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Band {
    pub(super) footer: bool,
    pub(super) pages: Pages,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pages {
    All,
    First,
    Even,
}

/// What a story that is not that of the document is.
#[derive(Clone, Debug)]
pub(super) enum Kind {
    Band(Band),
    /// A note, whose mark in the text has this look, or is the text itself.
    Note {
        endnote: bool,
        chr: Arc<CharProps>,
        custom: String,
        part: u32,
    },
    Comment(Remark),
    Shape,
}

/// What is known of a comment.
#[derive(Clone, Debug, Default)]
pub(super) struct Remark {
    pub(super) author: String,
    pub(super) initials: String,
    pub(super) date: String,
    pub(super) id: Option<i64>,
    pub(super) parent: Option<i64>,
}

/// A story set aside while another is read, which began at the group of this depth.
pub(super) struct Aside {
    pub(super) kind: Kind,
    pub(super) outer: Story,
}

/// A line's side of four, in the order of the borders.
pub(super) fn side_of(borders: &mut wordcraft_doc::props::Borders, side: usize) -> Option<&mut Option<Border>> {
    match side {
        0 => Some(&mut borders.top),
        1 => Some(&mut borders.left),
        2 => Some(&mut borders.bottom),
        3 => Some(&mut borders.right),
        4 => Some(&mut borders.between),
        5 => Some(&mut borders.inside_v),
        _ => None,
    }
}

/// The words of the section that is being read.
#[derive(Clone, Debug, Default)]
pub(super) struct Section {
    pub(super) props: SectionProps,
    /// The column that is being described, from none.
    pub(super) column: Option<usize>,
    pub(super) widths: Vec<(Option<f32>, Option<f32>)>,
    pub(super) restarts: bool,
    pub(super) first: Option<u32>,
    /// Its page is not that of the document.
    pub(super) own_page: bool,
    /// The lines around its pages are measured from the edges of the paper, not from the text.
    pub(super) from_edges: bool,
}
