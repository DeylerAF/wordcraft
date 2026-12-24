//! A document that goes into another one. There a style that both have is the other's, so the
//! text says itself what the styles of its own file say of it.

use std::sync::Arc;

use wordcraft_doc::props::{CharProps, ParaProps};
use wordcraft_doc::resolve::{ResolvedChar, ResolvedPara};
use wordcraft_doc::styles::StyleSheet;
use wordcraft_doc::{Block, Document, Paragraph};

/// Tables in tables past this many are left as they are.
const DEEPEST: usize = 64;

/// What a look has and a bare one has not, as words, where nothing is said.
macro_rules! tell {
    ($words:ident, $is:ident, $bare:expr, $($field:ident)*) => {
        $(if $words.$field.is_none() && $is.$field != $bare.$field { $words.$field = Some($is.$field.clone()); })*
    };
}

struct Teller<'a> {
    styles: &'a StyleSheet,
    para: ResolvedPara,
    letters: ResolvedChar,
}

impl Teller<'_> {
    fn letters(&self, style: Option<&str>, words: &mut CharProps) {
        let is = self.styles.resolve_char(style, words);
        tell!(words, is, self.letters, bold italic underline strike double_strike color vert_align caps small_caps hidden spacing scale);
        tell!(words, is, self.letters, position kern emphasis outline shadow emboss engrave);
        words.shading = words.shading.or(is.shading);
        words.underline_color = words.underline_color.or(is.underline_color);
        words.border = words.border.or(is.border);
        words.font_ea = words.font_ea.take().or(is.font_ea);
        words.font_cs = words.font_cs.take().or((is.font_cs != is.font).then_some(is.font_cs));
        words.size_cs = words.size_cs.or((is.size_cs != is.size).then_some(is.size_cs));
        words.font = words.font.take().or(Some(is.font));
        words.size = words.size.or(Some(is.size));
    }

    fn para(&self, p: &mut Paragraph) {
        let style = p.props.style.clone();
        for words in p.runs.iter_mut().map(|run| &mut run.props).chain([&mut p.mark]) {
            self.letters(style.as_deref(), words);
        }
        let is = self.styles.resolve_para(&p.props);
        let words: &mut ParaProps = &mut p.props;
        tell!(words, is, self.para, align indent_right contextual_spacing mirror_indents keep_next keep_lines page_break_before bidi);
        tell!(words, is, self.para, suppress_hyphens suppress_line_numbers);
        // a list has its own
        if is.numbering.is_none() {
            tell!(words, is, self.para, indent_left indent_first);
        }
        // these are none, and single lines, where a file does not say them
        if !is.before_auto {
            words.space_before = words.space_before.or(Some(is.space_before));
        }
        if !is.after_auto {
            words.space_after = words.space_after.or(Some(is.space_after));
        }
        words.space_before_auto = words.space_before_auto.or(is.before_auto.then_some(true));
        words.space_after_auto = words.space_after_auto.or(is.after_auto.then_some(true));
        words.line_spacing = words.line_spacing.or(Some(is.line_spacing));
        words.shading = words.shading.or(is.shading);
        words.borders = words.borders.or(is.borders);
        if words.tabs.is_none() && !is.tabs.is_empty() {
            words.tabs = Some(is.tabs);
        }
    }

    fn blocks(&self, blocks: &mut [Arc<Block>], depth: usize) {
        for block in blocks {
            match Arc::make_mut(block) {
                Block::Para(p) => self.para(p),
                Block::Table(t) if depth < DEEPEST => {
                    t.rows.iter_mut().flat_map(|row| &mut row.cells).for_each(|cell| self.blocks(&mut cell.blocks, depth + 1));
                }
                Block::Table(_) => {}
            }
        }
    }
}

pub(in crate::rtf) fn tell(doc: &mut Document) {
    let styles = doc.styles.clone();
    let bare = (ResolvedPara::from(&ParaProps::default(), "Normal"), ResolvedChar::from(&CharProps::default()));
    let teller = Teller { styles: &styles, para: bare.0, letters: bare.1 };
    teller.blocks(&mut doc.body, 0);
    for part in doc.parts.values_mut() {
        teller.blocks(&mut part.blocks, 0);
    }
}
