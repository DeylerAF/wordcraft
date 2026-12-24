//! The sections, and what the whole document has of the same.

use std::sync::Arc;

use wordcraft_doc::props::TextDirection;
use wordcraft_doc::section::{
    ChapterSep, DocGrid, DocGridType, HeaderSet, LineNumberRestart, LineNumbering, NotePos, NoteProps, NoteRestart, NumFormat, PageVAlign,
    SectionProps, SectionStart,
};
use wordcraft_doc::{Block, Paragraph};

use super::look::points;
use super::state::{MAX_SECTIONS, Section};
use super::{Reader, names};

const MAX_COLUMNS: usize = 45;
/// The most room a margin has, and the least there is for the text, in points.
const MAX_MARGIN: f32 = 720.0;
const LEAST: f32 = 72.0;
const LARGEST: f32 = 1584.0;

/// The page of a file that says nothing of it.
pub(super) fn blank_page() -> SectionProps {
    SectionProps { margin_left: 90.0, margin_right: 90.0, ..SectionProps::default() }
}

/// A word of the paper and its margins, without the end that a section's have.
fn paper_word(s: &mut SectionProps, w: &str, n: i32) -> bool {
    let length = n as f32 / 20.0;
    let side = match w {
        "paperw" | "pgw" => &mut s.page_w,
        "paperh" | "pgh" => &mut s.page_h,
        "margl" => &mut s.margin_left,
        "margr" => &mut s.margin_right,
        "margt" => &mut s.margin_top,
        "margb" => &mut s.margin_bottom,
        "gutter" => &mut s.gutter,
        "headery" => &mut s.header,
        "footery" => &mut s.footer,
        _ => return false,
    };
    let (least, most) = if w.starts_with('p') { (LEAST, LARGEST) } else { (0.0, MAX_MARGIN) };
    // margins may be said below none, which keeps the text where it is over a tall header
    let length = if w.starts_with("marg") { length.abs() } else { length };
    if (least..=most).contains(&length) {
        *side = length;
    }
    true
}

impl Section {
    /// The section as the document has it.
    pub(super) fn done(&self) -> SectionProps {
        let mut s = self.props.clone();
        if s.landscape && s.page_w < s.page_h {
            std::mem::swap(&mut s.page_w, &mut s.page_h);
        }
        s.landscape = s.page_w > s.page_h;
        // margins that leave no room for the text are none
        let plain = SectionProps::default();
        if s.page_w - s.margin_left - s.margin_right < LEAST {
            (s.margin_left, s.margin_right) = (plain.margin_left, plain.margin_right);
        }
        if s.page_h - s.margin_top - s.margin_bottom < LEAST {
            (s.margin_top, s.margin_bottom) = (plain.margin_top, plain.margin_bottom);
        }
        let count = s.columns.count as usize;
        if count > 1
            && let Some(widths) = self.widths.get(..count)
        {
            // one that does not say how wide it is leaves them all as wide
            let gap = |at: usize, gap: Option<f32>| gap.unwrap_or(if at + 1 == count { 0.0 } else { s.columns.space });
            let widths = widths.iter().enumerate().map(|(at, (width, after))| Some(((*width)?, gap(at, *after))));
            s.columns.widths = widths.collect::<Option<Vec<_>>>().unwrap_or_default();
        }
        if let Some(lines) = s.page_borders.as_mut().filter(|_| !self.from_edges) {
            let sides = [
                (&mut lines.top, s.margin_top),
                (&mut lines.left, s.margin_left),
                (&mut lines.bottom, s.margin_bottom),
                (&mut lines.right, s.margin_right),
            ];
            for (line, margin) in sides {
                line.iter_mut().for_each(|line| line.space = (margin - line.space).max(0.0));
            }
        }
        s.page_num_start = self.restarts.then(|| self.first.unwrap_or(1));
        s
    }

    fn column(&mut self) -> Option<&mut (Option<f32>, Option<f32>)> {
        let at = self.column?;
        self.widths.resize(self.widths.len().max(at + 1), (None, None));
        self.widths.get_mut(at)
    }
}

impl Reader {
    /// Ends the section, whose last paragraph is the one being read.
    pub(super) fn end_section(&mut self) {
        self.end_paragraph();
        if !self.asides.is_empty() || !self.story.tables.is_empty() || self.sections + 1 >= MAX_SECTIONS {
            return;
        }
        self.end_letter();
        let props = Box::new(self.section.done());
        if !matches!(self.story.blocks.last().map(|block| &**block), Some(Block::Para(_))) {
            self.story.blocks.push(Arc::new(Block::Para(Paragraph::new())));
        }
        if let Some(Block::Para(p)) = self.story.blocks.last_mut().map(Arc::make_mut) {
            p.section = Some(props);
        }
        self.sections += 1;
        let next = &mut self.section;
        // the next one has the headers of this one until it says its own
        (next.props.headers, next.props.footers) = (HeaderSet::default(), HeaderSet::default());
        (next.restarts, next.first) = (false, None);
    }

    /// A word of a section; false for any other.
    pub(super) fn section_word(&mut self, w: &str, p: Option<i32>) -> bool {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        // the ones in a header, a note or a shape are not of the text's section
        let mut other = Section::default();
        let section = if self.asides.is_empty() { &mut self.section } else { &mut other };
        if w == "sectd" {
            let SectionProps { headers, footers, .. } = section.props.clone();
            *section = Section { props: SectionProps { headers, footers, ..self.page.clone() }, ..Section::default() };
            return true;
        }
        if let Some(paper) = w.strip_suffix("sxn") {
            match paper {
                "lndscp" => section.props.landscape = on,
                _ => {
                    if matches!(paper, "pgw" | "pgh") {
                        // a page of its own has its own way up
                        section.props.landscape &= section.own_page;
                        section.own_page = true;
                    }
                    paper_word(&mut section.props, paper, n);
                }
            }
            return true;
        }
        let s = &mut section.props;
        match w {
            "headery" | "footery" => {
                paper_word(s, w, n);
            }
            "sbknone" => s.start = SectionStart::Continuous,
            "sbkcol" => s.start = SectionStart::NextColumn,
            "sbkpage" => s.start = SectionStart::NextPage,
            "sbkeven" => s.start = SectionStart::EvenPage,
            "sbkodd" => s.start = SectionStart::OddPage,
            "cols" => s.columns.count = n.clamp(1, MAX_COLUMNS as i32) as u32,
            "colsx" => s.columns.space = points(n).max(0.0),
            "colno" => section.column = usize::try_from(n).ok().and_then(|n| n.checked_sub(1)).filter(|at| *at < MAX_COLUMNS),
            "colw" | "colsr" => {
                let length = Some(points(n).max(0.0));
                if let Some(column) = section.column() {
                    *(if w == "colw" { &mut column.0 } else { &mut column.1 }) = length;
                }
            }
            "linebetcol" => s.columns.separator = on,
            "titlepg" => s.title_page = on,
            "rtlsect" => s.rtl = true,
            "ltrsect" => s.rtl = false,
            "vertalt" => s.valign = PageVAlign::Top,
            "vertalc" => s.valign = PageVAlign::Center,
            "vertalj" => s.valign = PageVAlign::Justify,
            "vertalb" | "vertal" => s.valign = PageVAlign::Bottom,
            "pgnrestart" => section.restarts = on,
            "pgncont" => section.restarts = false,
            "pgnstarts" => section.first = Some(n.clamp(0, 32_767) as u32),
            "stextflow" => {
                s.text_direction = match n {
                    1 | 3 => TextDirection::Down,
                    2 => TextDirection::Up,
                    _ => TextDirection::Horizontal,
                };
            }
            "endnhere" => s.no_endnote = None,
            "sectunlocked" => s.form_prot = on.then_some(false),
            "pgbrdropt" => section.from_edges = (n >> 5) & 7 == 1,
            "pgbrdrhead" | "pgbrdrfoot" | "pgbrdrsnap" => {}
            _ => return chapter_word(s, w, n) || lines_word(s, w, n) || grid_word(s, w, n) || self.section_note_word(w, n),
        }
        true
    }

    /// A word of the notes of a section.
    fn section_note_word(&mut self, w: &str, n: i32) -> bool {
        let Some(word) = w.strip_prefix('s') else { return false };
        let (endnote, word) = match (word.strip_prefix("aftn"), word.strip_prefix("ftn")) {
            (Some(word), _) => (true, word),
            (_, Some(word)) => (false, word),
            _ => return false,
        };
        let mut other = NoteProps::default();
        let props = match (self.asides.is_empty(), endnote) {
            (false, _) => &mut other,
            (_, true) => &mut self.section.props.endnote_pr,
            (_, false) => &mut self.section.props.footnote_pr,
        };
        note_word(props, endnote, word, n);
        true
    }

    /// A word of the paper or of the notes of the whole document.
    pub(super) fn document_note_word(&mut self, w: &str, n: i32) {
        if w == "landscape" {
            (self.page.landscape, self.section.props.landscape) = (true, true);
            return;
        }
        if paper_word(&mut self.page, w, n) {
            paper_word(&mut self.section.props, w, n);
            return;
        }
        let settings = &mut self.doc.settings;
        match w {
            "pgnstart" => {
                let first = Some(n.clamp(0, 32_767) as u32);
                (self.section.restarts, self.section.first) = (first != Some(1), first);
            }
            "aendnotes" => settings.endnote_pr.pos = Some(NotePos::SectEnd),
            "aenddoc" => settings.endnote_pr.pos = Some(NotePos::DocEnd),
            _ => match (w.strip_prefix("aftn"), w.strip_prefix("ftn")) {
                (Some(word), _) if !matches!(word, "tj" | "bj") => note_word(&mut settings.endnote_pr, true, word, n),
                (_, Some(word)) => note_word(&mut settings.footnote_pr, false, word, n),
                _ => {}
            },
        }
    }
}

/// A word of the number of the chapter in front of that of the page, and of the page's own.
fn chapter_word(s: &mut SectionProps, w: &str, n: i32) -> bool {
    let Some(word) = w.strip_prefix("pgn") else { return false };
    if let Some((_, format)) = names::NUMBERS.iter().find(|(end, _)| *end == word) {
        (s.page_num_format, s.page_num_set) = (*format, true);
        return true;
    }
    match word {
        "hn" => s.chapter_style = u8::try_from(n).ok().filter(|level| (1..=9).contains(level)),
        "hnsh" => s.chapter_sep = Some(ChapterSep::Hyphen),
        "hnsp" => s.chapter_sep = Some(ChapterSep::Period),
        "hnsc" => s.chapter_sep = Some(ChapterSep::Colon),
        "hnsm" => s.chapter_sep = Some(ChapterSep::EmDash),
        "hnsn" => s.chapter_sep = Some(ChapterSep::EnDash),
        _ => return false,
    }
    true
}

/// A word of the numbers of the lines.
fn lines_word(s: &mut SectionProps, w: &str, n: i32) -> bool {
    let known = matches!(w, "linemod" | "linex" | "linestarts" | "linerestart" | "lineppage" | "linecont");
    if !known || (w == "linemod" && n <= 0) {
        return known;
    }
    // without a step there are none
    if w != "linemod" && s.line_numbers.is_none() {
        return true;
    }
    let lines = s.line_numbers.get_or_insert_with(LineNumbering::default);
    match w {
        "linemod" => lines.count_by = n.clamp(1, 100) as u32,
        "linex" => lines.distance = points(n).max(0.0),
        "linestarts" => lines.start = n.clamp(0, 32_767) as u32,
        "linerestart" => lines.restart = LineNumberRestart::Section,
        "lineppage" => lines.restart = LineNumberRestart::Page,
        _ => lines.restart = LineNumberRestart::Continuous,
    }
    true
}

/// A word of the grid of the lines and the letters.
fn grid_word(s: &mut SectionProps, w: &str, n: i32) -> bool {
    let kind = match w {
        "sectspecifyl" => Some(DocGridType::Lines),
        "sectspecifycl" => Some(DocGridType::LinesAndChars),
        "sectspecifygenN" => Some(DocGridType::SnapToChars),
        "sectdefaultcl" => {
            s.doc_grid = None;
            return true;
        }
        "sectlinegrid" | "sectexpand" => None,
        _ => return false,
    };
    let grid = s.doc_grid.get_or_insert_with(DocGrid::default);
    match (w, kind) {
        (_, Some(kind)) => grid.kind = kind,
        ("sectlinegrid", _) if n > 0 => grid.line_pitch = points(n),
        ("sectexpand", _) => grid.char_space = n,
        _ => {}
    }
    true
}

/// A word of the notes of one kind, without what says which they are.
fn note_word(props: &mut NoteProps, endnote: bool, word: &str, n: i32) {
    if let Some((_, format)) = word.strip_prefix('n').and_then(|end| names::NOTE_NUMBERS.iter().find(|(name, _)| *name == end)) {
        let usual = if endnote { NumFormat::LowerRoman } else { NumFormat::Decimal };
        props.num_fmt = Some(*format).filter(|format| *format != usual);
        return;
    }
    match word {
        "start" => props.num_start = u32::try_from(n).ok().filter(|n| *n > 1),
        "rstcont" => props.num_restart = None,
        "restart" => props.num_restart = Some(NoteRestart::EachSect),
        "rstpg" => props.num_restart = Some(NoteRestart::EachPage),
        "tj" => props.pos = Some(NotePos::BeneathText),
        "bj" => props.pos = None,
        _ => {}
    }
}
