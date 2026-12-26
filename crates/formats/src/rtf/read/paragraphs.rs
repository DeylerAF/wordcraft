//! The paragraphs, as they end.

use std::sync::Arc;

use wordcraft_doc::para::Run;
use wordcraft_doc::props::{LineSpacing, NumChange, ParaProps, PropChange};
use wordcraft_doc::{Block, InlineObject, Paragraph, RevisionKind};

use super::Reader;
use super::state::{Open, ParaState};
use super::styles::list_over;

/// Most letters of the large ones at the beginning of a paragraph, in bytes.
const MAX_LETTER: usize = 16;

impl Reader {
    /// Ends the paragraph being read, and puts it where it goes.
    pub(super) fn end_paragraph(&mut self) {
        self.end_paragraph_in(self.table_depth());
    }

    /// The same, in the cell being read of the table `depth` deep.
    pub(super) fn end_paragraph_in(&mut self, depth: usize) {
        let open = std::mem::take(&mut self.story.open);
        let par = self.st.par.clone();
        let paragraph = self.paragraph(open, &par);
        self.close_tables(depth);
        self.story.paragraphs += 1;
        self.story.just_ended = true;
        self.mark = None;
        self.closed = None;
        self.after_shape = false;
        let paragraph = match self.join_letter(paragraph, depth) {
            Some(paragraph) => paragraph,
            None => return,
        };
        self.place(Block::Para(paragraph), depth);
    }

    /// Holds a paragraph that is the large first letter of the one that comes, and gives that one
    /// with it.
    fn join_letter(&mut self, mut paragraph: Paragraph, depth: usize) -> Option<Paragraph> {
        match self.story.letter.take() {
            None if paragraph.props.drop_cap.is_some() && !paragraph.text.is_empty() && paragraph.text.len() <= MAX_LETTER => {
                self.story.letter = Some(Box::new(paragraph));
                return None;
            }
            Some(letter) if paragraph.props.drop_cap.is_none() => {
                let base = self.style_look(&paragraph.props.style);
                let font = letter.runs.first().and_then(|run| run.props.font.clone()).filter(|font| *font != base.1.font);
                let props = ParaProps {
                    drop_cap: letter.props.drop_cap,
                    drop_cap_margin: letter.props.drop_cap_margin,
                    drop_cap_distance: letter.props.frame.as_ref().map(|frame| frame.h_space).filter(|space| *space > 0.0),
                    drop_cap_font: font,
                    ..std::mem::take(&mut paragraph.props)
                };
                let line = letter.props.line_spacing;
                // The frame's letters are all of its text, whatever size they say.
                let letters = letter.text.chars().count();
                let mut whole = *letter;
                // Letters in a font that is not the one of the first keep it.
                let of_first = whole.runs.first().and_then(|run| run.props.font.clone());
                for run in whole.runs.iter_mut().filter(|run| run.props.font == of_first) {
                    run.props.font = None;
                }
                whole.append(paragraph);
                whole.props = props;
                whole.settle_drop_cap_of(letters);
                if let (Some(own), Some(LineSpacing::Exactly(height))) = (&mut whole.props.drop_cap_letter, line) {
                    own.line = height;
                }
                return Some(whole);
            }
            // two in a row: the first is a paragraph of its own
            Some(letter) => {
                self.place(Block::Para(*letter), depth);
                return self.join_letter(paragraph, depth);
            }
            None => {}
        }
        Some(paragraph)
    }

    /// A place with a name, where it begins or where it ends.
    pub(super) fn bookmark(&mut self, name: &str, start: bool) {
        if !name.is_empty() {
            let (name, look) = (name.to_string(), self.look());
            self.put(if start { InlineObject::BookmarkStart { name } } else { InlineObject::BookmarkEnd { name } }, &look);
        }
    }

    /// Lets go of a large first letter that no paragraph came after.
    pub(super) fn end_letter(&mut self) {
        if let Some(letter) = self.story.letter.take() {
            self.story.blocks.push(Arc::new(Block::Para(*letter)));
        }
    }

    /// The paragraph of what was read, over its style.
    fn paragraph(&mut self, open: Open, par: &ParaState) -> Paragraph {
        self.settle_styles();
        let style = self.styles.para(par.style);
        let mark = self.look();
        let mut props = self.para_over(par, &style);
        if let Some(old) = self.st.old_par.clone() {
            let before = self.styles.para(old.style);
            let before = self.para_over(&old, &before);
            let change = self.st.par_change;
            if let Some(rev) = self.revision(RevisionKind::Format, change) {
                if before.numbering != props.numbering {
                    props.num_change = Some(Box::new(NumChange { rev, original: String::new() }));
                }
                props.fmt_change = PropChange::boxed(rev, before);
            }
        }
        let runs = open.runs.iter().map(|(len, words)| Run { len: *len, props: self.letters_over(words, &style) }).collect();
        let mark = self.letters_over(&mark, &style);
        let mut paragraph = Paragraph::new();
        (paragraph.text, paragraph.runs, paragraph.objects) = (open.text, runs, open.objects);
        (paragraph.props, paragraph.mark) = (props, mark);
        paragraph.normalize();
        paragraph
    }

    /// The words of a paragraph over the style `style`.
    fn para_over(&mut self, par: &ParaState, style: &Option<String>) -> ParaProps {
        let look = self.style_look(style);
        let said = self.said_list(par);
        let numbering = list_over(said, look.0.numbering);
        let indents = self.indents(numbering, &look.0, style.as_deref());
        ParaProps { style: style.clone(), ..self.para_words(&par.props, &look.0, numbering, indents) }
    }
}
