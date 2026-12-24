//! The writer.
//!
//! RTF says a look whole at every place: a paragraph says all it has, whatever its style's entry
//! in the stylesheet says. So the words of each paragraph and run are those of its look worked
//! out, what `\pard` and `\plain` give already left out, unless its style has something else.

mod lists;
mod objects;
mod sections;
mod styles;
mod tables;
mod text;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;

use wordcraft_doc::numbering::Counters;
use wordcraft_doc::para::{COLUMN_BREAK, PAGE_BREAK};
use wordcraft_doc::props::{CharProps, ParaProps, Rgb};
use wordcraft_doc::resolve::ResolvedChar;
use wordcraft_doc::section::SectionProps;
use wordcraft_doc::{Block, Blocks, Document, Paragraph};

use super::date::{date_words, iso_to_dttm};
use super::esc::{Interned, esc, esc_font, font_key};
use super::names;

/// The program that a file says wrote it.
const GENERATOR: &str = "WordCraft";
/// Most tables in tables, and most stories in stories, that are written.
const MAX_DEPTH: usize = 18;

/// The words of a look, as they are put together.
#[derive(Default)]
struct Words(String);

impl Words {
    fn word(&mut self, word: &str) {
        self.0.push('\\');
        self.0.push_str(word);
    }
    fn number(&mut self, word: &str, n: i64) {
        // Writing to a String never fails.
        let _ = write!(self.0, "\\{word}{n}");
    }
    /// `on` or `off`, as it is.
    fn switch(&mut self, is: bool, on: &str, off: &str) {
        self.word(if is { on } else { off });
    }
}

/// A length in twentieths of a point.
fn twips(points: f32) -> i64 {
    if points.is_finite() { (f64::from(points.clamp(-31_680.0, 31_680.0)) * 20.0).round() as i64 } else { 0 }
}

fn half_points(points: f32) -> i64 {
    if points.is_finite() { (points.clamp(-1638.0, 1638.0) * 2.0).round() as i64 } else { 0 }
}

/// Where blocks are written.
#[derive(Clone, Copy)]
struct Place<'t> {
    /// How deep in tables.
    depth: usize,
    /// What the style of the table around them gives their paragraphs and their letters.
    table: Option<&'t (ParaProps, CharProps)>,
    /// How wide the text may be.
    width: f32,
    /// The room above and below that the tables next to it leave.
    room: (f32, f32),
}

/// What the tables before and after the block `at` leave between them and it: a table of a file of
/// OpenDocument has room around it, one of RTF has none.
fn room(blocks: &Blocks, at: usize) -> (f32, f32) {
    let table = |i: Option<usize>| match i.and_then(|i| blocks.get(i)).map(|b| &**b) {
        Some(Block::Table(t)) => (t.props.space_before.unwrap_or(0.0).max(0.0), t.props.space_after.unwrap_or(0.0).max(0.0)),
        _ => (0.0, 0.0),
    };
    (table(at.checked_sub(1)).1, table(at.checked_add(1)).0)
}

/// What ends a paragraph.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Par,
    Cell,
    /// A cell of a table in a table.
    Nested,
    Section,
    /// The end of the story does.
    Story,
}

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    fonts: Interned<String, String>,
    colors: Interned<Rgb, Rgb>,
    authors: Interned<String, String>,
    /// The styles, by id, in the order of their numbers.
    styles: Interned<String, String>,
    /// The lists (`Num::id`), in the order of theirs.
    lists: Interned<u32, u32>,
    /// Whether a footnote and an endnote were written.
    notes: [bool; 2],
    /// The comments whose text was written.
    annotated: HashSet<u32>,
    /// The parts being written, the innermost last.
    open: Vec<u32>,
    /// The fields that began in the story being written and have not ended.
    fields: usize,
    counters: Counters,
    /// The numbers of the shapes written.
    shapes: usize,
    /// Which headers have the watermark: those of all the pages, of the left ones, of the first.
    marked: [bool; 3],
    /// The section being written, how wide the text is there, and which of its columns it is in,
    /// as far as its own breaks tell.
    section: &'a SectionProps,
    width: f32,
    column: usize,
    /// What `\plain` gives.
    plain: ResolvedChar,
}

/// The whole text of a file with `doc`.
pub(super) fn export(doc: &Document) -> String {
    let font = doc.styles.default_chr.font.clone().unwrap_or_else(|| wordcraft_doc::styles::BODY_FONT.to_string());
    let plain = CharProps { font: Some(font.clone()), size: Some(12.0), lang: Some("en-US".into()), ..CharProps::default() };
    let mut writer = Writer {
        doc,
        out: String::new(),
        fonts: Interned::new(),
        colors: Interned::new(),
        authors: Interned::new(),
        styles: Interned::new(),
        lists: Interned::new(),
        notes: [false; 2],
        annotated: HashSet::new(),
        open: Vec::new(),
        fields: 0,
        counters: Counters::default(),
        shapes: 0,
        marked: [false; 3],
        section: &doc.last_section,
        width: doc.last_section.text_width(),
        column: 0,
        plain: ResolvedChar::from(&plain),
    };
    writer.font(&font);
    writer.style("Normal");
    writer.body();
    writer.whole()
}

impl<'a> Writer<'a> {
    fn font(&mut self, name: &str) -> i64 {
        self.fonts.insert(font_key(name), || name.to_string()) as i64
    }

    /// The place of a colour in the table, whose first is the automatic one.
    fn color(&mut self, color: Rgb) -> i64 {
        self.colors.insert(color, || color) as i64 + 1
    }

    /// The number of a style; one the document does not have is Normal.
    fn style(&mut self, id: &str) -> i64 {
        let id = if self.doc.styles.get(id).is_some() { id } else { "Normal" };
        self.styles.insert(id.to_string(), || id.to_string()) as i64
    }

    /// The number of a list, from 1.
    fn list(&mut self, num: u32) -> i64 {
        self.lists.insert(num, || num) as i64 + 1
    }

    /// Who made the tracked change `rev`, and when: `by` and `at` with their numbers. The first of
    /// the authors is an unknown one.
    fn revision(&mut self, rev: u32, by: &str, at: &str, w: &mut Words) {
        let Some(revision) = usize::try_from(rev).ok().and_then(|i| self.doc.revisions.get(i)) else { return w.number(by, 0) };
        let author = revision.author.trim();
        let who = if author.is_empty() { 0 } else { self.authors.insert(author.to_string(), || author.to_string()) as i64 + 1 };
        w.number(by, who);
        if let Some(date) = iso_to_dttm(&revision.date) {
            w.number(at, i64::from(date as i32));
        }
    }

    fn body(&mut self) {
        let doc = self.doc;
        let sections: Vec<&SectionProps> = doc.sections().into_iter().map(|(_, s)| s).collect();
        let mut sections = sections.into_iter();
        let Some(first) = sections.next() else { return };
        self.section(first);
        let last = doc.body.len();
        for (i, block) in doc.body.iter().enumerate() {
            let columns = self.section.column_boxes();
            let width = columns.get(self.column % columns.len().max(1)).map_or(self.section.text_width(), |(_, width)| *width);
            let place = Place { depth: 0, table: None, width, room: room(&doc.body, i) };
            match &**block {
                Block::Para(p) if p.section.is_some() => {
                    // the last section is that of the document, and has no paragraph of its own
                    let Some(next) = sections.next() else {
                        self.paragraph(p, place, End::Par);
                        continue;
                    };
                    self.paragraph(p, place, End::Section);
                    self.counters.section_break(&doc.numbering);
                    self.section(next);
                    if i + 1 == last {
                        self.empty(place, End::Par);
                    }
                }
                Block::Para(p) => {
                    self.paragraph(p, place, End::Par);
                    for c in p.text.chars() {
                        match c {
                            PAGE_BREAK => self.column = 0,
                            COLUMN_BREAK => self.column += 1,
                            _ => {}
                        }
                    }
                }
                Block::Table(t) => {
                    self.table(t, place);
                    if i + 1 == last {
                        self.empty(place, End::Par);
                    }
                }
            }
        }
        self.end_fields(0);
    }

    /// The blocks of a story or of a cell, whose last paragraph ends with `last`. The room of
    /// `place` is above the first and below the last.
    fn blocks(&mut self, blocks: &Blocks, place: Place, last: End) {
        let fields = std::mem::take(&mut self.fields);
        for (i, block) in blocks.iter().enumerate() {
            let is_last = i + 1 == blocks.len();
            let (above, below) = room(blocks, i);
            let (first, under) = (if i == 0 { place.room.0 } else { 0.0 }, if is_last { place.room.1 } else { 0.0 });
            let place = Place { room: (above + first, below + under), ..place };
            match &**block {
                Block::Para(p) => self.paragraph(p, place, if is_last { last } else { End::Par }),
                Block::Table(t) => {
                    self.table(t, place);
                    if is_last {
                        self.empty(place, last);
                    }
                }
            }
        }
        if blocks.is_empty() {
            self.empty(place, last);
        }
        self.end_fields(0);
        self.fields = fields;
    }

    fn empty(&mut self, place: Place, end: End) {
        self.paragraph(&Paragraph::new(), place, end);
    }

    /// The text of the part `id`, with `room` above and below, unless it is being written already
    /// or is too deep.
    fn story(&mut self, id: u32, width: f32, room: (f32, f32), last: End) {
        let place = Place { depth: 0, table: None, width, room };
        let Some(part) = self.doc.parts.get(&id).filter(|_| !self.open.contains(&id) && self.open.len() < MAX_DEPTH) else {
            return self.empty(place, last);
        };
        self.open.push(id);
        let (counters, outer) = (std::mem::take(&mut self.counters), self.width);
        self.blocks(&part.blocks, place, last);
        (self.counters, self.width) = (counters, outer);
        self.open.pop();
    }

    /// The tables in front of the text, and all of it. What an entry of one names may be new to
    /// the ones written before it here, which come first in the file.
    fn whole(mut self) -> String {
        let body = std::mem::take(&mut self.out);
        let styles = self.stylesheet();
        let lists = self.list_tables();
        let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\deflang1033\\deflangfe1033\\uc1\n{\\fonttbl");
        for (i, name) in self.fonts.items.iter().enumerate() {
            let symbol = wordcraft_doc::symbol_fonts::is_symbol_font(name);
            let family = if is_mono(name) { "\\fmodern\\fprq1" } else { "\\fnil" };
            let _ = write!(out, "{{\\f{i}{family}\\fcharset{} {};}}", if symbol { 2 } else { 0 }, esc_font(name));
        }
        out.push_str("}\n{\\colortbl;");
        for c in &self.colors.items {
            let _ = write!(out, "\\red{}\\green{}\\blue{};", c.0, c.1, c.2);
        }
        let _ = write!(out, "}}\n{{\\*\\generator {GENERATOR};}}\n{styles}\n{lists}");
        if !self.authors.items.is_empty() {
            out.push_str("{\\*\\revtbl {Unknown;}");
            for author in &self.authors.items {
                let _ = write!(out, "{{{};}}", esc(&author.replace(';', ",")));
            }
            out.push_str("}\n");
        }
        self.info(&mut out);
        self.settings(&mut out);
        out.push_str(&body);
        out.push_str("}\n");
        out
    }

    fn info(&self, out: &mut String) {
        let core = &self.doc.core;
        out.push_str("{\\info");
        let texts = [
            ("title", &core.title),
            ("author", &core.creator),
            ("operator", &core.last_modified_by),
            ("subject", &core.subject),
            ("keywords", &core.keywords),
            ("category", &core.category),
            ("doccomm", &core.description),
        ];
        for (word, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
            let _ = write!(out, "{{\\{word} {}}}", esc(text));
        }
        for (word, date) in [("creatim", &core.created), ("revtim", &core.modified)] {
            if let Some(date) = date_words(date) {
                let _ = write!(out, "{{\\{word}{date}}}");
            }
        }
        if core.revision > 0 {
            let _ = write!(out, "\\version{}", core.revision);
        }
        out.push_str("}\n");
    }
}

fn is_mono(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["mono", "courier", "consolas", "menlo", "code", "terminal", "fixed"].iter().any(|part| name.contains(part))
}

/// Whether the letters `props` of the document are hidden, by themselves or by their style.
fn is_hidden(doc: &Document, props: &CharProps) -> bool {
    props.hidden.unwrap_or_else(|| {
        let of_style = |id: &String| doc.styles.chain(id).iter().rev().find_map(|s| s.chr.hidden);
        props.style.as_ref().and_then(of_style).unwrap_or(false)
    })
}

/// A picture of the document.
fn media<'d>(doc: &'d Document, key: &str) -> Option<&'d Arc<Vec<u8>>> {
    doc.media.get(key).filter(|bytes| !bytes.is_empty())
}
