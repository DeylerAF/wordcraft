//! What is written in text boxes, for the files that have no place for a box.

use std::borrow::Cow;

use crate::{Arc, Block, Blocks, BoxBudget, Document, Paragraph, PartKind};

/// How far tables in tables are looked into.
const MAX_DEPTH: usize = 16;

fn says_something(blocks: &[Arc<Block>]) -> bool {
    blocks.iter().any(|block| block.as_para().is_none_or(|p| !p.text.trim().is_empty()))
}

impl Document {
    /// The document for a file that has no text boxes: what is written in a box follows the paragraph that the box is at, and
    /// so does what is in the boxes inside it. A box that isn't shown, or that a tracked change took away, says nothing there.
    pub fn with_boxes_in_text(&self) -> Cow<'_, Document> {
        if !self.parts.values().any(|part| part.kind == PartKind::TextBox && says_something(&part.blocks)) {
            return Cow::Borrowed(self);
        }
        let body = self.boxes_among(&self.body, &mut BoxBudget::default(), 0);
        Cow::Owned(Document { body, ..self.clone() })
    }

    fn boxes_among(&self, blocks: &[Arc<Block>], budget: &mut BoxBudget, depth: usize) -> Blocks {
        let mut out = Blocks::with_capacity(blocks.len());
        for block in blocks {
            match &**block {
                Block::Para(p) => {
                    out.push(block.clone());
                    for id in self.boxes_shown_at(p) {
                        let text = self.parts.get(&id).filter(|part| part.kind == PartKind::TextBox && says_something(&part.blocks));
                        if let Some(part) = text
                            && budget.enter(id)
                        {
                            out.extend(self.boxes_among(&part.blocks, budget, depth));
                            budget.leave();
                        }
                    }
                }
                Block::Table(t) if depth < MAX_DEPTH => {
                    let mut t = t.clone();
                    for cell in t.rows.iter_mut().flat_map(|row| &mut row.cells) {
                        cell.blocks = self.boxes_among(&cell.blocks, budget, depth + 1);
                    }
                    out.push(Arc::new(Block::Table(t)));
                }
                Block::Table(_) => out.push(block.clone()),
            }
        }
        out
    }

    /// The text boxes at `p` that are seen, in the order of the text.
    fn boxes_shown_at(&self, p: &Paragraph) -> Vec<u32> {
        if p.objects.is_empty() {
            return Vec::new();
        }
        let seen = |at: usize| {
            let look = p.props_of_char(at);
            look.del.is_none() && !self.styles.resolve_char(p.props.style.as_deref(), look).hidden
        };
        p.objects_with_offsets().filter(|(at, _)| seen(*at)).flat_map(|(_, object)| object.visible_text_boxes()).collect()
    }
}
