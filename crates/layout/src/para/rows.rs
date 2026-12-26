//! What floating objects leave of a paragraph's rows, for its shading and its borders: Word draws
//! both only where the text can go, over the whole height of each row beside an object, and leaves
//! out the room the rows make way for.

use std::collections::VecDeque;

use super::ParaLayout;
use super::grid::{Exclusion, around_line};
use super::lines::wrap_spans;

/// Some of a paragraph's height that floating objects take something of.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    /// Its top and bottom, from the paragraph's own.
    pub top: f32,
    pub bottom: f32,
    /// What is left of it between the paragraph's indents, left to right. Nothing where there is
    /// no row because an object keeps the text above and below it.
    pub spans: Vec<(f32, f32)>,
}

impl ParaLayout {
    /// The paragraph's own edges in a column of `width`: its indents, with the first line's.
    pub(crate) fn edges(&self, width: f32) -> (f32, f32) {
        // Indents are logical: a right-to-left paragraph's start indent (and hanging indent) is on the right.
        let start = self.rp.indent_left.min(self.rp.indent_left + self.rp.indent_first);
        let (left, right) = if self.rp.bidi { (self.rp.indent_right, start) } else { (start, self.rp.indent_right) };
        (left, width - right)
    }
}

/// The bands of a paragraph with shading or borders, from top to bottom, in a column of `width`
/// with `exclusions`. `current`: Word 2013's layout or later.
pub(super) fn bands(pl: &ParaLayout, exclusions: &[Exclusion], width: f32, current: bool) -> Vec<Band> {
    let mut bands: Vec<Band> = Vec::new();
    if exclusions.is_empty() || (pl.rp.shading.is_none() && pl.rp.borders.is_none()) {
        return bands;
    }
    let (left, right) = pl.edges(width);
    let mut end: Option<f32> = None;
    for (line, row) in pl.lines.iter().enumerate().filter(|(_, l)| !l.beside) {
        let exclusions = around_line(exclusions, line);
        let kept_apart = |e: &Exclusion, from: f32| !e.joint && e.bottom > from && e.top < row.top && e.right > left && e.left < right;
        if let Some(from) = end
            && row.top > from + 0.01
            && exclusions.iter().any(|e| kept_apart(e, from))
        {
            bands.push(Band { top: from, bottom: row.top, spans: Vec::new() });
        }
        end = Some(row.top + row.height);
        // Where no room is wide enough the row has the whole width after all.
        let beside: Vec<Exclusion> = exclusions.iter().filter(|e| !e.joint && !e.top_bottom).cloned().collect();
        let Ok(spans) = wrap_spans(&beside, (row.top, row.height, row.height.next_down()), (left, right), (0.0, width), Some(current)) else {
            continue;
        };
        if !whole(&spans, (left, right)) {
            bands.push(Band { top: row.top, bottom: row.top + row.height, spans: spans.into() });
        }
    }
    bands
}

fn whole(spans: &VecDeque<(f32, f32)>, (left, right): (f32, f32)) -> bool {
    matches!(spans.front(), Some((a, b)) if spans.len() == 1 && *a <= left + 0.01 && *b >= right - 0.01)
}
