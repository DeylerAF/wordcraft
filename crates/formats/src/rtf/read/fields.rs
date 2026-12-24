//! The fields: a code, and what it showed last.
//!
//! One that the page tells is kept with its last text, which is drawn as one piece. Any other has
//! its last text between a mark where it begins and one where it ends, so that it wraps and may
//! have all that a text has. A link is of the letters.

use std::sync::Arc;

use wordcraft_doc::InlineObject;
use wordcraft_doc::link;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::CharProps;

use super::state::{Dest, Place};
use super::{Reader, State};

/// Most fields in fields; what is deeper is only its text.
const MAX_OPEN: usize = 32;

/// A field that is being read.
#[derive(Default)]
pub(super) struct OpenField {
    code: String,
    /// The look of the code's first letter, which is that of the field.
    look: Option<Arc<CharProps>>,
    /// The field whose code it is in the middle of.
    outer: Option<usize>,
    in_code: bool,
    /// It is in hidden text, whatever its own words say.
    hidden: bool,
    /// Where its text begins, and in which paragraph.
    from: Option<(Place, u64)>,
    /// Its beginning is marked in the text.
    marked: bool,
    locked: bool,
    dirty: bool,
}

enum What {
    /// The page tells it.
    Paged,
    Link(Option<String>),
    /// It asks or keeps something, and shows nothing.
    Silent,
    Other,
    Nothing,
}

fn what(code: &str) -> What {
    let name = code.split_whitespace().next().unwrap_or_default();
    let is = |names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
    if name.is_empty() {
        What::Nothing
    } else if is(&["PAGE", "NUMPAGES", "SECTIONPAGES", "SECTION", "PAGEREF"]) {
        What::Paged
    } else if is(&["HYPERLINK"]) {
        // a quote in an address is told as a letter of one
        What::Link(link::hyperlink_target(code).map(|target| target.replace("%22", "\"")).filter(|target| link::is_safe_href(target)))
    } else if is(&["SHAPE"]) {
        // what is around a drawing in the text
        What::Nothing
    } else if is(&["ASK", "SET"]) {
        What::Silent
    } else {
        What::Other
    }
}

impl Reader {
    /// Begins a field, unless there are too many around it.
    pub(super) fn begin_field(&mut self) -> bool {
        let hidden = self.st.chr.hidden == Some(true);
        let fields = &mut self.story.fields;
        if fields.len() >= MAX_OPEN {
            self.st.field = None;
            return false;
        }
        fields.push(OpenField { outer: self.st.field, in_code: self.st.dest == Dest::Code, hidden, ..OpenField::default() });
        self.st.field = Some(fields.len() - 1);
        true
    }

    fn field(&mut self) -> Option<&mut OpenField> {
        self.st.field.and_then(|at| self.story.fields.get_mut(at))
    }

    pub(super) fn begin_code(&mut self) {
        self.st.dest = if self.field().is_some() { Dest::Code } else { Dest::Skip };
    }

    pub(super) fn code(&mut self, text: &str, most: usize) {
        let first = self.field().is_some_and(|field| field.look.is_none()) && !text.trim().is_empty();
        let look = if first { Some(self.look()) } else { None };
        if let Some(field) = self.field().filter(|field| field.code.len() + text.len() <= most) {
            field.code.push_str(text);
            field.look = look.or(field.look.take());
        }
    }

    pub(super) fn field_word(&mut self, w: &str) {
        if let Some(field) = self.field() {
            match w {
                "fldlock" => field.locked = true,
                "flddirty" => field.dirty = true,
                _ => {}
            }
        }
    }

    /// Begins what a field showed last.
    pub(super) fn begin_result(&mut self) {
        let from = (self.story.open.place(), self.story.paragraphs);
        let Some(field) = self.field() else { return };
        if field.in_code {
            // it is a part of the code around it
            let outer = field.outer;
            (self.st.dest, self.st.field) = (Dest::Code, outer);
            return;
        }
        field.from = Some(from);
        let (code, look, hidden) = (field.code.trim().to_string(), field.look.clone(), field.hidden);
        self.st.dest = Dest::Body;
        match what(&code) {
            What::Link(target) => self.chr().link = target,
            What::Silent => self.st.dest = Dest::Skip,
            What::Other if self.st.dest == Dest::Body => {
                let look = self.field_look(look, hidden);
                if let Some(field) = self.field() {
                    field.marked = true;
                    let start = InlineObject::FieldStart { instr: code, locked: field.locked, dirty: field.dirty };
                    self.story.open.object(start, &look);
                }
            }
            _ => {}
        }
    }

    /// The look of a field: that of its code, hidden when the field is and only then.
    fn field_look(&mut self, of_code: Option<Arc<CharProps>>, hidden: bool) -> Arc<CharProps> {
        let look = of_code.unwrap_or_else(|| self.look());
        if (look.hidden == Some(true)) == hidden {
            return look;
        }
        Arc::new(CharProps { hidden: hidden.then_some(true), ..(*look).clone() })
    }

    pub(super) fn end_field(&mut self) {
        let Some(field) = self.story.fields.pop() else { return };
        if field.in_code {
            return;
        }
        let instr = field.code.trim().to_string();
        let look = self.field_look(field.look.clone(), field.hidden);
        let object = |result: String| InlineObject::Field {
            instr: instr.clone(),
            result,
            locked: field.locked,
            dirty: field.dirty,
            code: false,
            form: String::new(),
        };
        match (what(&instr), field.from) {
            _ if field.marked => self.story.open.object(InlineObject::FieldEnd, &look),
            _ if self.st.dest != Dest::Body => {}
            (What::Paged, Some((from, paragraph))) if paragraph == self.story.paragraphs => {
                let shown = self.story.open.cut(from);
                let text = !shown.text.contains(OBJ);
                if text {
                    let look = shown.runs.first().filter(|_| !field.hidden).map_or(look, |(_, look)| look.clone());
                    self.story.open.object(object(shown.text), &look);
                } else {
                    self.story.open.append(shown);
                }
            }
            (What::Paged | What::Other, None) => self.story.open.object(object(String::new()), &look),
            _ => return,
        }
        self.story.just_ended = false;
    }

    /// A word that is a field: the number of the page, the date.
    pub(super) fn counter(&mut self, instr: &str) {
        if self.st.dest == Dest::Body {
            let look = self.look();
            let field =
                InlineObject::Field { instr: instr.into(), result: String::new(), locked: false, dirty: false, code: false, form: String::new() };
            self.put(field, &look);
        }
    }

    /// Puts an object in the text.
    pub(super) fn put(&mut self, object: InlineObject, look: &Arc<CharProps>) {
        self.story.open.object(object, look);
        self.story.just_ended = false;
    }

    /// What a story of its own begins with.
    pub(super) fn fresh(&mut self) {
        let uc = self.st.uc;
        self.st = State { uc, ..State::default() };
    }
}
