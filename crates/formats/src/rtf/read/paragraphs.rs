//! The paragraphs, as they end.

use wordcraft_doc::para::Run;
use wordcraft_doc::props::{NumChange, ParaProps, PropChange};
use wordcraft_doc::{Block, InlineObject, Paragraph, RevisionKind};

use super::Reader;
use super::state::{Open, ParaState};
use super::styles::list_over;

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
        self.place(Block::Para(paragraph), depth);
    }

    /// A place with a name, where it begins or where it ends.
    pub(super) fn bookmark(&mut self, name: &str, start: bool) {
        if !name.is_empty() {
            let (name, look) = (name.to_string(), self.look());
            self.put(if start { InlineObject::BookmarkStart { name } } else { InlineObject::BookmarkEnd { name } }, &look);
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
