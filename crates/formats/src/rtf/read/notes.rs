//! The stories beside the text: notes, comments, headers and footers.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wordcraft_doc::para::{NoteKind, OBJ};
use wordcraft_doc::props::{CharProps, VertAlign};
use wordcraft_doc::{Block, Blocks, Comment, Document, InlineObject, Paragraph, PartKind};

use super::state::{Aside, Band, CommentWord, Dest, Kind, MAX_NOTE_BLOCKS, MAX_NOTES, Pages, Place, Remark, Story};
use super::{End, Reader, date};

/// Most letters of a mark of a note that is not its number.
const MAX_MARK: usize = 10;
/// Most stories in stories.
const MAX_STORIES: usize = 16;

#[derive(Default)]
pub(super) struct Notes {
    notes: usize,
    /// The comments here by the numbers of the file.
    ids: HashMap<i64, u32>,
    comments: u32,
    /// The ones whose text is marked.
    marked: HashSet<u32>,
    /// What was said of the comment that comes.
    next: Remark,
    parents: Vec<(u32, i64)>,
}

impl Notes {
    /// The comment here with the number `n` of the file, a new one when it was not met.
    fn id(&mut self, n: Option<i64>) -> Option<u32> {
        if let Some(known) = n.and_then(|n| self.ids.get(&n)) {
            return Some(*known);
        }
        let id = self.comments;
        if id as usize >= MAX_NOTES {
            return None;
        }
        self.comments += 1;
        if let Some(n) = n {
            self.ids.insert(n, id);
        }
        Some(id)
    }

    /// Ties the answers to what they answer, and takes the marks away of comments without a text.
    pub(super) fn settle(&self, doc: &mut Document) {
        for (id, parent) in &self.parents {
            let parent = self.ids.get(parent).copied().filter(|parent| parent != id && doc.comments.contains_key(parent));
            if let Some(comment) = doc.comments.get_mut(id) {
                comment.parent = parent;
            }
        }
        let known: HashSet<u32> = doc.comments.keys().copied().collect();
        if (0..self.comments).all(|id| known.contains(&id)) {
            return;
        }
        drop_marks(&mut doc.body, &known, 0);
    }
}

fn drop_marks(blocks: &mut Blocks, known: &HashSet<u32>, depth: usize) {
    let unknown =
        |object: &InlineObject| matches!(object, InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } if !known.contains(id));
    for block in blocks.iter_mut() {
        match Arc::make_mut(block) {
            Block::Para(p) => {
                let places: Vec<usize> = p.objects_with_offsets().filter(|(_, object)| unknown(object)).map(|(at, _)| at).collect();
                for at in places.into_iter().rev() {
                    if p.delete(at, at + OBJ.len_utf8()).is_err() {
                        break;
                    }
                }
            }
            Block::Table(t) if depth < MAX_STORIES => {
                t.rows.iter_mut().flat_map(|row| &mut row.cells).for_each(|cell| drop_marks(&mut cell.blocks, known, depth + 1));
            }
            Block::Table(_) => {}
        }
    }
}

impl Reader {
    /// Sets the story aside and begins one of its own, which ends with the group.
    fn begin_story(&mut self, kind: Kind) {
        let outer = std::mem::take(&mut self.story);
        self.asides.push(Aside { kind, outer });
        self.fresh();
        self.at_end(End::Story);
    }

    /// Whether a note or a comment may stand where the text is being read.
    fn takes_notes(&self) -> bool {
        self.notes.notes < MAX_NOTES && self.asides.is_empty()
    }

    /// `\chftn`: in a note its own mark, and in the text that of the note that comes.
    pub(super) fn note_mark(&mut self) {
        let look = self.look();
        match self.asides.last().map(|aside| &aside.kind) {
            Some(Kind::Note { endnote, part, .. }) => {
                let own = InlineObject::NoteRef { kind: note_kind(*endnote), id: *part, custom: String::new() };
                self.put(own, &look);
            }
            _ => self.mark = Some((self.story.open.place(), look)),
        }
    }

    pub(super) fn begin_note(&mut self) {
        if !self.takes_notes() {
            self.st.dest = Dest::Skip;
            return;
        }
        let at = self.story.open.place();
        let (custom, chr) = match self.mark.take().filter(|(place, _)| *place == at) {
            Some((_, chr)) => (String::new(), chr),
            None => self
                .own_mark()
                .unwrap_or_else(|| (String::new(), Arc::new(CharProps { vert_align: Some(VertAlign::Superscript), ..CharProps::default() }))),
        };
        self.notes.notes += 1;
        let part = self.doc.add_part(PartKind::Footnote, Blocks::new());
        self.begin_story(Kind::Note { endnote: false, chr, custom, part });
    }

    /// The mark of a note that is not its number: the raised letters just before it, or those of
    /// a group that ended there. They are taken from the text.
    fn own_mark(&mut self) -> Option<(String, Arc<CharProps>)> {
        let open = &mut self.story.open;
        let (len, chr) = open.runs.last().cloned()?;
        let raised = chr.vert_align == Some(VertAlign::Superscript) || chr.position.is_some_and(|up| up > 0.0);
        let from = match self.closed.filter(|(_, to)| *to == open.place()) {
            _ if raised => open.text.len().checked_sub(len)?,
            Some((from, _)) => from.text,
            None => return None,
        };
        let mark = open.text.get(from..)?;
        if mark.trim().is_empty() || mark.contains(OBJ) || mark.chars().count() > MAX_MARK {
            return None;
        }
        let place = Place { text: from, objects: open.objects.len() };
        Some((open.cut(place).text, chr))
    }

    /// `\ftnalt`: the note being read is at the end.
    pub(super) fn is_endnote(&mut self) {
        if let Some(Aside { kind: Kind::Note { endnote, part, .. }, .. }) = self.asides.last_mut() {
            *endnote = true;
            if let Some(part) = self.doc.parts.get_mut(part) {
                part.kind = PartKind::Endnote;
            }
        }
    }

    pub(super) fn begin_comment(&mut self) {
        if !self.takes_notes() {
            self.st.dest = Dest::Skip;
            return;
        }
        let remark = std::mem::take(&mut self.notes.next);
        self.begin_story(Kind::Comment(remark));
    }

    /// A word of a comment, whose group ends.
    pub(super) fn comment_word(&mut self, word: CommentWord, text: &str) {
        let number = text.parse::<i64>().ok();
        let look = self.look();
        match word {
            CommentWord::Start | CommentWord::End if !self.asides.is_empty() => return,
            CommentWord::Start => {
                if let Some(id) = number.and_then(|n| self.notes.id(Some(n))).filter(|id| self.notes.marked.insert(*id)) {
                    self.put(InlineObject::CommentStart { id }, &look);
                }
                return;
            }
            CommentWord::End => {
                if let Some(id) = number.and_then(|n| self.notes.ids.get(&n)).copied() {
                    self.put(InlineObject::CommentEnd { id }, &look);
                }
                return;
            }
            _ => {}
        }
        let remark = match self.asides.last_mut().map(|aside| &mut aside.kind) {
            Some(Kind::Comment(remark)) => remark,
            _ => &mut self.notes.next,
        };
        match word {
            CommentWord::Initials => remark.initials = text.to_string(),
            CommentWord::Author => remark.author = text.to_string(),
            CommentWord::Date => {
                remark.date = match number {
                    Some(n) => date::dttm_to_iso(n as u32).unwrap_or_default(),
                    None if self.time.0 > 0 => date::iso_date(self.time),
                    None => String::new(),
                }
            }
            CommentWord::Reference => remark.id = number,
            CommentWord::Parent => remark.parent = number,
            CommentWord::Start | CommentWord::End => {}
        }
    }

    pub(super) fn begin_band(&mut self, band: Band) {
        if !self.asides.is_empty() {
            self.st.dest = Dest::Skip;
            return;
        }
        self.begin_story(Kind::Band(band));
    }

    /// Begins the text of a shape.
    pub(super) fn begin_shape_text(&mut self) {
        if self.asides.len() >= MAX_STORIES {
            self.st.dest = Dest::Skip;
            return;
        }
        self.begin_story(Kind::Shape);
    }

    /// Ends the story being read, and goes on with the one set aside for it.
    pub(super) fn end_story(&mut self) {
        // its last paragraph ends with it, unless the words that end one were the last ones
        if !self.story.open.is_empty() || !self.story.just_ended {
            self.end_paragraph();
        }
        self.close_tables(0);
        self.end_letter();
        let Some(Aside { kind, outer }) = self.asides.pop() else { return };
        let Story { mut blocks, .. } = std::mem::replace(&mut self.story, outer);
        if !matches!(blocks.last().map(|block| &**block), Some(Block::Para(_))) {
            blocks.push(Arc::new(Block::Para(Paragraph::new())));
        }
        match kind {
            Kind::Band(Band { footer, pages }) => {
                let part = self.doc.add_part(if footer { PartKind::Footer } else { PartKind::Header }, blocks);
                let section = &mut self.section.props;
                let set = if footer { &mut section.footers } else { &mut section.headers };
                match pages {
                    Pages::All => set.default = Some(part),
                    Pages::First => set.first = Some(part),
                    Pages::Even => set.even = Some(part),
                }
            }
            Kind::Note { endnote, chr, custom, part } => {
                blocks.truncate(MAX_NOTE_BLOCKS);
                let mark = |custom: String| InlineObject::NoteRef { kind: note_kind(endnote), id: part, custom };
                begin_with_mark(&mut blocks, mark(String::new()), part, &self.letters_over(&chr, &None));
                if let Some(part) = self.doc.parts.get_mut(&part) {
                    part.blocks = blocks;
                }
                self.put(mark(custom), &chr);
            }
            Kind::Comment(remark) => self.end_comment(remark, blocks),
            Kind::Shape => {
                let part = self.doc.add_part(PartKind::TextBox, blocks);
                self.shape_story(part);
            }
        }
    }

    fn end_comment(&mut self, remark: Remark, mut blocks: Blocks) {
        blocks.truncate(MAX_NOTE_BLOCKS);
        let Some(id) = self.notes.id(remark.id) else { return };
        let part = self.doc.add_part(PartKind::Comment, blocks);
        let Remark { author, initials, date, parent, .. } = remark;
        self.doc.comments.insert(id, Comment { author, initials, date, part, ..Comment::default() });
        self.notes.parents.extend(parent.map(|parent| (id, parent)));
        // one that is of no text in particular is of the place it stands at
        if self.notes.marked.insert(id) {
            let look = self.look();
            self.put(InlineObject::CommentStart { id }, &look);
            self.put(InlineObject::CommentEnd { id }, &look);
        }
    }
}

fn note_kind(endnote: bool) -> NoteKind {
    if endnote { NoteKind::Endnote } else { NoteKind::Footnote }
}

/// Puts the mark of a note in front of its text, unless that has it.
fn begin_with_mark(blocks: &mut Blocks, mark: InlineObject, part: u32, look: &CharProps) {
    let has = |p: &Paragraph| p.objects.iter().any(|object| matches!(object, InlineObject::NoteRef { id, .. } if *id == part));
    if blocks.iter().any(|block| matches!(&**block, Block::Para(p) if has(p))) {
        return;
    }
    if let Some(first) = blocks.first_mut()
        && let Block::Para(p) = Arc::make_mut(first)
        && p.insert_object(0, mark, look).is_err()
    {
        // the note has no number in front of its text
    }
}
