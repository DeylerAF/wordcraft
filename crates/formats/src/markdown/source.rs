//! A Markdown file written after an edit: what nobody changed stays as the file has it. A document has no
//! place for everything such a file says (a picture in another file is its alternative text, a task and a
//! footnote are the letters they are written with, a comment and the language of some code are nothing at
//! all), so a text written from the document alone would lose it, also in parts that nobody touched.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::Range;

use extras::{codes, extras, is_tag, letters_only, pictures};

use crate::model::{FBlock, Fmt, Inline, Kind, Para};
use crate::txt::source::{Place, places};

/// How many bytes are read, at most, to find where the changes go in the lines of the file: nobody should have
/// to wait for a save. What is left then is written anew.
const WORK: usize = 1 << 27;

/// How many times a paragraph is looked for that is two in the document: one that is four is so after the second time.
const PASSES: usize = 3;

/// How many pairs of changed blocks are compared, at most, to find which one became which.
const PAIRS: usize = 1 << 13;

/// `anew`, the text written from a document alone, as the file it was read from says it, `was`: a part that
/// says the same stays as it is there, and a changed one keeps what is around the change. With it, whether all
/// that a document has no place for is still there. None when the two cannot be compared part by part. Both have
/// `\n` at the end of a line.
pub(super) fn keep(was: &str, anew: &str) -> Option<(String, bool)> {
    thread_local! {
        /// The last answer: a save asks whether anything is lost before it writes the same text.
        static LAST: RefCell<Option<[String; 2]>> = const { RefCell::new(None) };
        static KEPT: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
    }
    if LAST.with_borrow(|last| last.as_ref().is_some_and(|last| *last == [was, anew])) {
        return KEPT.with_borrow(Clone::clone);
    }
    let kept = kept(was, anew);
    LAST.set(Some([was.into(), anew.into()]));
    KEPT.set(kept.clone());
    kept
}

fn kept(was: &str, anew: &str) -> Option<(String, bool)> {
    let written = |text: &str| super::export(&super::import_all(text).ok()?).ok();
    let now = blocks(anew);
    let done = |edit: &Edit| {
        let out = edit.text()?;
        let says = blocks(&written(&out)?);
        // of some lists a reader makes another one than was written: as long as it makes the same of both
        (says == now || says == blocks(&written(anew)?)).then(|| {
            let keeps = !edit.loses(&out);
            (out, keeps)
        })
    };
    let before = written(was)?;
    if before == anew {
        return Some((was.into(), true));
    }
    let edit = Edit::of(was, blocks(&before), anew, &now)?;
    let whole = done(&edit);
    // a paragraph that is two now, or two that are one, are so in the file first
    let (mut parted, mut next) = (None, edit.parted_and_joined());
    for left in (0..PASSES).rev() {
        let Some((text, before)) = next.take().and_then(|text| written(&text).map(|before| (text, before))) else { break };
        if before == anew {
            parted = Some((text, true));
            break;
        }
        let Some(edit) = Edit::of(&text, blocks(&before), anew, &now) else { break };
        next = edit.parted_and_joined().filter(|_| left > 0);
        if next.is_none() {
            parted = done(&edit);
        }
    }
    // the one of both that has more of the file
    let has = |(out, keeps): &(String, bool)| {
        let mut lines: HashMap<&str, usize> = HashMap::new();
        out.lines().for_each(|line| *lines.entry(line).or_insert(0) += 1);
        let mut there = 0;
        for line in was.lines() {
            if let Some(left) = lines.get_mut(line).filter(|left| **left > 0) {
                (*left, there) = (*left - 1, there + 1);
            }
        }
        (*keeps, there)
    };
    match (whole, parted) {
        (Some(whole), Some(parted)) => Some(if has(&parted) < has(&whole) { whole } else { parted }),
        (whole, parted) => whole.or(parted),
    }
}

/// What is in a text.
fn blocks(text: &str) -> Vec<Block> {
    let found = craft_markdown::parse(text).blocks;
    let mut out = Vec::with_capacity(found.len());
    // of a text without any it makes an empty paragraph
    if found != [FBlock::Para(Para::default())] {
        found.iter().for_each(|block| Block::of(block, &mut out));
    }
    out
}

/// What is in the text that a document read from this one is written as.
fn again(text: &str) -> Vec<Block> {
    blocks(&super::as_read(&craft_markdown::export(&craft_markdown::import(text))))
}

/// A paragraph, a line of some code or a row of a table.
#[derive(Clone, Debug, Default, PartialEq)]
struct Block {
    what: What,
    /// What else it is: the level of a heading, the sides that the cells of a row are aligned to...
    kind: String,
    item: Option<Item>,
    /// The first number of its list.
    start: u32,
    /// Of a further paragraph of an item, the level of this.
    further: Option<u8>,
    /// Its text, in pieces of one look.
    runs: Vec<(String, Fmt)>,
}

/// An item of a list: whether this is numbered, and the item's level in it.
type Item = (bool, u8);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum What {
    #[default]
    Text,
    Code,
    /// The first row of a table.
    Head,
    Row,
}

/// After the text of each cell of a row.
const CELL: char = '\u{1F}';

impl Block {
    fn of(block: &FBlock, out: &mut Vec<Block>) {
        match block {
            FBlock::Para(para) => {
                let mut one = Block { kind: format!("{:?}", para.kind), further: para.item, ..Default::default() };
                match para.list {
                    Some(list) => {
                        one.item = Some((list.ordered, list.level));
                        one.start = list.start;
                    }
                    None if para.kind == Kind::Code => one.what = What::Code,
                    None => {}
                }
                one.add(para);
                out.push(one);
            }
            FBlock::Table(table) => {
                for (at, row) in table.rows.iter().enumerate() {
                    let mut one = Block { what: if at == 0 { What::Head } else { What::Row }, ..Default::default() };
                    for cell in row {
                        for block in &cell.blocks {
                            if let FBlock::Para(para) = block {
                                one.kind.push_str(&format!("{:?} ", para.align));
                                one.add(para);
                            }
                        }
                        one.put(CELL.encode_utf8(&mut [0; 4]), &Fmt::default());
                    }
                    out.push(one);
                }
            }
        }
    }

    fn add(&mut self, para: &Para) {
        for inline in &para.inlines {
            match inline {
                Inline::Text(text, look) => self.put(text, look),
                Inline::Figure(text) => self.put(text, &Fmt::default()),
                Inline::Image(picture) => self.put(&picture.alt, &Fmt::default()),
                _ => {}
            }
        }
    }

    fn put(&mut self, text: &str, look: &Fmt) {
        match self.runs.last_mut().filter(|(_, last)| last == look) {
            Some((last, _)) => last.push_str(text),
            None if text.is_empty() => {}
            None => self.runs.push((text.into(), look.clone())),
        }
    }

    fn text(&self) -> String {
        self.runs.iter().map(|(text, _)| text.as_str()).collect()
    }

    /// How each of its letters looks.
    fn looks(&self) -> Vec<Look> {
        self.runs.iter().flat_map(|(text, look)| text.chars().map(|_| Look::of(look))).collect()
    }

    /// All of it in one text, which two blocks have only when they are the same.
    fn says(&self) -> String {
        let mut out = format!("{:?} {} {:?} {} {:?}", self.what, self.kind, self.item, self.start, self.further);
        for (text, look) in &self.runs {
            // nearly all of them have none
            let look = if *look == Fmt::default() { String::new() } else { format!("{look:?}") };
            out.extend(["\n", text, "\0", &look]);
        }
        out
    }

    /// Whether it is what another one is but for its place in a list.
    fn is(&self, other: &Block) -> bool {
        (self.what, &self.kind, &self.runs) == (other.what, &other.kind, &other.runs)
    }

    /// Whether `next` is in one list, some code or a table with this one.
    fn is_with(&self, next: &Block) -> bool {
        let is_listed = |block: &Block| block.item.is_some() || block.further.is_some();
        self.goes_on(next) || is_listed(self) && is_listed(next)
    }

    /// Whether `next` goes on with what this one is, with no empty line between them: a list, some code or a table.
    fn goes_on(&self, next: &Block) -> bool {
        match next.what {
            What::Text => self.item.is_some() && next.item.is_some(),
            What::Code => self.what == What::Code,
            What::Head => false,
            What::Row => matches!(self.what, What::Head | What::Row),
        }
    }
}

/// How a letter looks: what a sign beside it says, and the rest.
#[derive(Clone, PartialEq)]
struct Look {
    signs: [bool; 4],
    rest: Fmt,
}

impl Look {
    const SIGNS: [&str; 4] = ["~~", "**", "*", "`"];

    fn of(look: &Fmt) -> Look {
        let rest = Fmt { strike: false, bold: false, italic: false, code: false, ..look.clone() };
        Look { signs: [look.strike, look.bold, look.italic, look.code], rest }
    }

    /// The signs of what only one of both has.
    fn toggled(&self, other: &Look) -> Vec<&'static str> {
        let both = self.signs.iter().zip(&other.signs).zip(Look::SIGNS);
        both.filter(|((is, other), _)| is != other).map(|(_, sign)| sign).collect()
    }
}

/// A text in parts that a reader takes one by one as it takes them in the whole.
struct Text<'a> {
    text: &'a str,
    /// The lines that say where links lead, by the names of these.
    links: HashMap<String, &'a str>,
    parts: Vec<Part>,
    /// How many bytes may still be read (see [`WORK`]).
    work: Cell<usize>,
}

/// The bytes of a part, with the empty lines after it, and its blocks. A part without any is a comment or says
/// where links lead.
#[derive(Default)]
struct Part {
    bytes: Range<usize>,
    blocks: Range<usize>,
    /// See [`Text::lines`].
    lines: OnceCell<Option<Vec<Range<usize>>>>,
}

impl<'a> Text<'a> {
    fn of(text: &'a str) -> Option<Text<'a>> {
        let (starts, links) = parted(text);
        let mut out = Text { text, links, parts: Vec::with_capacity(starts.len() + 1), work: Cell::new(WORK) };
        let whole = blocks(text);
        for end in starts.into_iter().chain([text.len()]) {
            let (start, from) = out.parts.last().map_or((0, 0), |part| (part.bytes.end, part.blocks.end));
            // one that a reader takes in another way there goes with the one before it, or on to the next start
            let before = out.parts.last().map(|part| (part.bytes.start, part.blocks.start));
            for (start, from) in [Some((start, from)), before].into_iter().flatten() {
                let found = out.read(&[text.get(start..end)?])?;
                let to = from + found.len();
                if whole.get(from..to) == Some(&found) {
                    out.parts.truncate(out.parts.partition_point(|part| part.bytes.start < start));
                    out.parts.push(Part { bytes: start..end, blocks: from..to, ..Default::default() });
                    break;
                }
            }
        }
        (out.parts.last()?.bytes.end == text.len() && out.blocks() == whole.len()).then_some(out)
    }

    /// A piece of the text after the lines that say where the links in it lead.
    fn with_links(&self, piece: &str) -> String {
        let named = |rest: &str| self.links.get(&name(rest.split(']').next()?)).copied();
        let mut links: Vec<&str> = piece.split('[').skip(1).filter_map(named).collect();
        links.sort_unstable();
        links.dedup();
        links.iter().flat_map(|link| [link, "\n"]).chain([piece]).collect()
    }

    /// What is in a piece of the text, while there is some work left.
    fn read(&self, piece: &[&str]) -> Option<Vec<Block>> {
        self.take(piece.iter().map(|piece| piece.len()).sum())?;
        Some(blocks(&self.with_links(&piece.concat())))
    }

    /// Takes the reading of so many bytes from the work that is left, while there is that much.
    fn take(&self, bytes: usize) -> Option<()> {
        self.work.set(self.work.get().checked_sub(bytes + (1 << 10))?);
        Some(())
    }

    fn blocks(&self) -> usize {
        self.parts.last().map_or(0, |part| part.blocks.end)
    }

    fn part_of(&self, block: usize) -> Option<usize> {
        let part = self.parts.partition_point(|part| part.blocks.end <= block);
        self.parts.get(part).filter(|found| found.blocks.contains(&block)).map(|_| part)
    }

    fn part(&self, part: &Part) -> &'a str {
        self.text.get(part.bytes.clone()).unwrap_or("")
    }

    /// The bytes of each block's lines in the text of a part, with the empty ones after them. The line that opens
    /// some code goes with the first of its lines.
    fn lines<'b>(&self, part: &'b Part) -> Option<&'b [Range<usize>]> {
        let find = || {
            let starts = if part.blocks.len() < 2 {
                vec![0]
            } else {
                [false, true].iter().find_map(|all| self.marked(part, *all)).or_else(|| self.one_by_one(part))?
            };
            let ends = starts.iter().skip(1).copied().chain([part.bytes.len()]);
            (starts.len() == part.blocks.len()).then(|| starts.iter().copied().zip(ends).map(|(start, end)| start..end).collect())
        };
        part.lines.get_or_init(find).as_deref()
    }

    /// Where the blocks of a part start, seen from where a letter comes out that is put in its lines: in those that say that
    /// they are an item or a row, or in `all` of them. None when a block has no such line, or when they say something else then.
    fn marked(&self, part: &Part, all: bool) -> Option<Vec<usize>> {
        let (mut lines, mut text) = (Vec::new(), String::new());
        // some code that is open, and where it starts when its first line, which it goes with, was not there yet
        let (mut code, mut opened) = (None, None);
        let (mut at, mut comment) = (0, false);
        for line in self.part(part).split_inclusive('\n') {
            let rest = line.trim_start_matches([' ', '\t', '>']);
            let bare = rest.trim();
            let (mut mark, mut is_marked) = (opening(line), false);
            if let Some(signs) = code {
                (mark, is_marked) = (line.len() - rest.len(), all && !closes(bare, signs));
                if closes(bare, signs) {
                    (code, opened) = (None, None);
                }
            } else if let Some(signs) = Some(fence(line.get(mark..)?.trim())).filter(|(_, length)| *length > 0) {
                (code, opened) = (Some(signs), Some(at));
            } else {
                let is_open = comment || bare.starts_with("<!--");
                comment = is_open && !line.contains("-->");
                // a line of signs only is one under a heading or the first row of a table, and one that says where a link leads
                // is not seen
                let is_link = bare.starts_with('[') && bare.contains("]:");
                let is_text = bare.contains(char::is_alphanumeric) && !bare.starts_with('<') && !is_link && !is_open;
                let is_row =
                    rest.len() + mark == line.len() && rest.starts_with('|') && bare.contains(|at| !matches!(at, '|' | ':' | '-' | ' ' | '\t'));
                if is_row {
                    // a letter before the spaces of a cell would make them some of its text
                    mark += rest.len() - rest.trim_start_matches(['|', ' ', '\t']).len();
                }
                is_marked =
                    number(line).is_some() || !line.get(..mark)?.trim_matches([' ', '\t', '>', '\n']).is_empty() || is_text && (all || mark > 0);
            }
            let (mark, says) = line.split_at_checked(mark)?;
            text.extend([mark, if is_marked { MARK } else { "" }, says]);
            if is_marked {
                lines.push(opened.take().unwrap_or(at));
            }
            at += line.len();
        }
        let (mut lines, mut starts) = (lines.into_iter(), Vec::new());
        let mut found = self.read(&[&text])?;
        for block in &mut found {
            let text = block.text();
            text.split_once(MARK).filter(|(before, _)| before.trim_matches([' ', '\t', '>']).is_empty())?;
            starts.push(lines.next()?);
            // the lines after its first one go on with it
            for _ in 1..text.matches(MARK).count() {
                lines.next()?;
            }
            for (text, look) in std::mem::take(&mut block.runs) {
                block.put(&text.replace(MARK, ""), &look);
            }
        }
        // what is before the first one goes with it
        *starts.first_mut()? = 0;
        (lines.next().is_none() && found == self.read(&[self.part(part)])?).then_some(starts)
    }

    /// Where the blocks of a part start, found by reading its lines one after another.
    fn one_by_one(&self, part: &Part) -> Option<Vec<usize>> {
        let text = self.part(part);
        let mut starts = vec![0];
        let (mut last, mut end) = (0, 0);
        // some code that is open, and where its first line is when no block of it was found yet
        let (mut code, mut opened) = (None, None);
        for line in text.split_inclusive('\n') {
            let bare = line.trim_start_matches([' ', '\t', '>']).trim();
            match code {
                Some(signs) if closes(bare, signs) => (code, opened) = (None, None),
                Some(_) => {}
                None if fence(bare).1 > 0 => (code, opened) = (Some(fence(bare)), Some(end)),
                None => {}
            }
            // without its end, after which code that is not closed yet would have another line
            let found = self.read(&[text.get(..end + line.trim_end_matches('\n').len())?])?.len();
            // the code of an item is some of its text, and starts nothing
            if found == last && opened.is_some_and(|start| start < end) && !bare.is_empty() {
                opened = None;
            }
            if found > last {
                last = found;
                let start = opened.take().unwrap_or(end);
                starts.resize(found.max(starts.len()), start);
            }
            end += line.len();
        }
        Some(starts)
    }

    /// The lines of one block.
    fn lines_of(&self, block: usize) -> Option<&'a str> {
        let part = self.parts.get(self.part_of(block)?)?;
        self.part(part).get(self.lines(part)?.get(block - part.blocks.start)?.clone())
    }

    /// The lines of some blocks that follow each other.
    fn lines_from(&self, blocks: Range<usize>) -> Option<&'a str> {
        let at = |block: usize| {
            let part = self.parts.get(self.part_of(block)?)?;
            let lines = if block == part.blocks.start { 0 } else { self.lines(part)?.get(block - part.blocks.start)?.start };
            Some(part.bytes.start + lines)
        };
        let end = if blocks.end < self.blocks() { at(blocks.end)? } else { self.text.len() };
        self.text.get(at(blocks.start)?..end)
    }
}

/// Where the parts of a text after the first one start, each after an empty line and not inside a list, some code
/// or a comment, and the lines that say where links lead.
fn parted(text: &str) -> (Vec<usize>, HashMap<String, &str>) {
    let (mut starts, mut links) = (Vec::new(), HashMap::new());
    let (mut code, mut comment, mut list, mut empty) = (None, false, false, true);
    // whether the last line that is not empty is some code told by its indent, which goes on after an empty one
    let mut deep = false;
    // whether the line before is one of some text, which such a line goes on with
    let mut open = false;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let (says, start) = (line.trim(), at);
        at += line.len();
        let indent = line.len() - line.trim_start().len();
        let within = std::mem::take(&mut open);
        if comment {
            comment = !line.contains("-->");
        } else if let Some(open) = code {
            code = (!closes(says, open)).then_some(open);
        } else if !says.is_empty() {
            let item = opening(line) > indent && !says.starts_with(['#', '>']);
            let goes_on = std::mem::replace(&mut deep, !list && (line.starts_with("    ") || line.starts_with('\t')));
            if empty && start > 0 && (indent < 2 && !line.starts_with('\t') || !list) && !(list && item) && !(goes_on && deep) {
                starts.push(start);
                list = false;
            }
            list |= item;
            code = Some(fence(says)).filter(|(_, length)| *length > 0);
            comment = says.starts_with("<!--") && !line.contains("-->");
            open = code.is_none() && !comment && !says.starts_with(['#', '<']);
            if let Some((named, _)) = says.strip_prefix('[').and_then(|says| says.split_once("]:")).filter(|_| !within && blocks(line).is_empty()) {
                links.entry(name(named)).or_insert(line);
                open = false;
            }
        }
        empty = says.is_empty();
    }
    (starts, links)
}

/// The name of a link as names are compared.
fn name(link: &str) -> String {
    link.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The sign that opens some code and how long it is, or 0.
pub(super) fn fence(line: &str) -> (char, usize) {
    let sign = line.chars().next().filter(|sign| matches!(sign, '`' | '~')).unwrap_or(' ');
    let length = line.chars().take_while(|at| *at == sign).count();
    let opens = length >= 3 && sign != ' ' && !(sign == '`' && line.trim_start_matches(sign).contains(sign));
    (sign, if opens { length } else { 0 })
}

pub(super) fn closes(line: &str, (sign, length): (char, usize)) -> bool {
    line.chars().all(|at| at == sign) && line.len() >= length
}

/// How many bytes of a line are before its text: its indent, and what says that it is an item, a heading or a
/// quote with the spaces after that.
fn opening(line: &str) -> usize {
    let text = line.trim_start();
    let digits = text.len() - text.trim_start_matches(|at: char| at.is_ascii_digit()).len();
    let mark = match text.as_bytes().get(digits) {
        Some(b'.' | b')') if digits > 0 => digits + 1,
        Some(b'-' | b'*' | b'+' | b'>') if digits == 0 => 1,
        Some(b'#') if digits == 0 => text.len() - text.trim_start_matches('#').len(),
        _ => 0,
    };
    let after = text.get(mark..).unwrap_or("");
    let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
    let marked = mark > 0 && (spaces > 0 || after.trim().is_empty() || text.starts_with('>'));
    line.len() - text.len() + if marked { mark + spaces } else { 0 }
}

/// A text without the empty lines at its end, and these with the end of its last line.
fn trimmed(text: &str) -> (&str, &str) {
    let last = text.trim_end().len();
    let end = text.get(last..).and_then(|rest| rest.find('\n')).map_or(text.len(), |at| last + at);
    text.split_at_checked(end).unwrap_or((text, ""))
}

/// A document that was read from a file and changed.
struct Edit<'a> {
    file: Text<'a>,
    /// The text written from the document alone.
    new: Text<'a>,
    /// The blocks of the file, as a text written anew would have them.
    before: Vec<Block>,
    now: &'a [Block],
    /// What each block of the document is to those of the file.
    places: Vec<Place>,
}

impl<'a> Edit<'a> {
    /// None when the file cannot be taken block by block. `before` is what is in it.
    fn of(was: &'a str, before: Vec<Block>, anew: &'a str, now: &'a [Block]) -> Option<Edit<'a>> {
        let (file, new) = (Text::of(was)?, Text::of(anew)?);
        let says = |blocks: &[Block]| blocks.iter().map(|block| Cow::from(block.says())).collect::<Vec<_>>();
        let mut places = places(&says(&before), &says(now));
        pair(&mut places, &before, now);
        (before.len() == file.blocks()).then_some(Edit { file, new, before, now, places })
    }

    /// Whether something of the file that a document has no place for is not in `text`, which is written for it now. What
    /// went with a block that was taken out of the document is not lost, but for the comments: nobody saw them there.
    fn loses(&self, text: &str) -> bool {
        let has = extras(text);
        let mut lost = extras(self.file.text);
        lost.retain(|one, times| {
            *times = times.saturating_sub(has.get(one).copied().unwrap_or(0));
            *times > 0
        });
        if letters_only(self.file.text, text) {
            return true;
        }
        if lost.is_empty() {
            return false;
        }
        let mut places = vec![None; self.before.len()];
        for (at, own) in self.places.iter().enumerate().filter_map(|(at, place)| Some((at, place.line()?))) {
            places[own] = Some(at);
        }
        let changed: Vec<String> =
            self.now.iter().zip(&self.places).filter(|(_, place)| !matches!(place, Place::Same(_))).map(|(now, _)| now.text()).collect();
        let is_in = |words: &str| !words.trim().is_empty() && changed.iter().any(|text| text.contains(words.trim()));
        for (own, block) in self.before.iter().enumerate() {
            let Some(lines) = self.file.lines_of(own) else { continue };
            let is_whole_gone = match places[own] {
                Some(at) if matches!(self.places[at], Place::Same(_)) => continue,
                Some(_) => false,
                // some code goes with its last line, and what two paragraphs that are one now say is still there
                None if block.what == What::Code => {
                    let beside =
                        |on: &mut dyn Iterator<Item = usize>| on.take_while(|at| self.before[*at].what == What::Code).any(|at| places[at].is_some());
                    !beside(&mut (0..own).rev()) && !beside(&mut (own + 1..self.before.len()))
                }
                None => !is_in(&block.text()) && !pictures(lines).any(|(words, _)| is_in(words)),
            };
            let went = match is_whole_gone {
                true => extras(lines).into_iter().filter(|(one, _)| !one.starts_with("<!--")).collect(),
                // a picture went with its words, and so did the code in an item
                false => {
                    let gone = pictures(lines).filter(|(words, _)| !words.trim().is_empty() && !is_in(words)).map(|(_, all)| all);
                    let codes = codes(lines).into_iter().filter(|(says, _)| block.what == What::Text && !says.lines().any(is_in));
                    gone.chain(codes.map(|(_, open)| open)).flat_map(extras).collect::<Vec<_>>()
                }
            };
            for (one, times) in went {
                lost.entry(one).and_modify(|left| *left = left.saturating_sub(times));
            }
        }
        lost.values().any(|times| *times > 0)
    }

    /// The file with each paragraph that is two in the document as two, and with each two that are one there as one.
    fn parted_and_joined(&self) -> Option<String> {
        if self.before.len() == self.now.len() && !self.places.contains(&Place::New) {
            return None;
        }
        let mut out = self.file.text.to_string();
        let mut is_other = false;
        let mut places = vec![None; self.before.len()];
        for (at, own) in self.places.iter().enumerate().filter_map(|(at, place)| Some((at, place.line()?))) {
            places[own] = Some(at);
        }
        // from the last one on, so that the places of the ones before stay
        for own in (0..self.before.len()).rev() {
            let Some(at) = places[own].filter(|at| matches!(self.places[*at], Place::Instead(_))) else { continue };
            let is_gone = |own: usize| places.get(own).is_some_and(Option::is_none);
            let joined = |first: usize| (is_gone(first) || is_gone(first + 1)).then(|| self.joined(first, at)).flatten();
            let made = self.parted(own, at).or_else(|| joined(own)).or_else(|| joined(own.checked_sub(1)?));
            if let Some((bytes, text)) = made.filter(|(bytes, _)| bytes.end <= out.len() && out.is_char_boundary(bytes.end)) {
                out.replace_range(bytes, &text);
                is_other = true;
            }
        }
        (is_other && extras(&out) == extras(self.file.text)).then_some(out)
    }

    /// The bytes of the file that a block has, and its text as the two paragraphs that it is in the document from `at` on,
    /// or from the one before.
    fn parted(&self, own: usize, at: usize) -> Option<(Range<usize>, String)> {
        let is_new = |at: usize| self.places.get(at) == Some(&Place::New);
        let was = self.before[own].text();
        let (part, bytes) = self.bytes(own)?;
        let lines = self.alone(part, own - part.blocks.start)?;
        for first in [Some(at), at.checked_sub(1)].into_iter().flatten().filter(|first| is_new(*first) || is_new(first + 1)) {
            let (Some(one), Some(other)) = (self.now.get(first), self.now.get(first + 1)) else { continue };
            if [&self.before[own], one, other].iter().any(|block| block.what != What::Text || block.runs.is_empty()) {
                continue;
            }
            // more can be typed where they part, and the first letter becomes a capital with that
            let first = |text: &str| text.chars().next().map_or(0, char::len_utf8);
            let (text, capital) = (one.text(), first(&was));
            let is_so = first(&text) == capital && was.get(..capital).map(str::to_uppercase).as_deref() == text.get(..capital);
            let skip = if is_so { capital } else { 0 };
            let start = skip + same(was.get(skip..)?.chars(), text.get(skip..)?.chars());
            let end = was.len() - same(was.chars().rev(), other.text().chars().rev());
            if start == 0 || end == was.len() || end > start && !was.get(start..end)?.trim().is_empty() {
                continue;
            }
            let end = end.min(start);
            let (text, after) = trimmed(&lines.text);
            let mark = text.get(..opening(text))?;
            let between = match mark.trim_start().chars().next() {
                Some('>') => format!("\n{}\n{mark}", mark.trim_end()),
                Some('#') => "\n\n".to_string(),
                // another paragraph of an item is as far in as this one
                None => format!("\n\n{mark}"),
                Some(_) => format!("\n{mark}"),
            };
            for near in [12, 1] {
                for place in self.offsets(&lines, was.split_at_checked(end)?, near).into_iter().filter(|place| *place <= text.len()) {
                    let out = [text.get(..place)?.trim_end(), between.as_str(), text.get(place..)?.trim_start()].concat();
                    self.file.take(2 * (lines.around.len() + out.len()))?;
                    let read = again(&self.file.with_links(&[&lines.around, out.as_str()].concat()));
                    let says = |at: usize, words: &str, now: &Block| {
                        let is_so = |read: &Block| {
                            let is_there = read.kind != now.kind || (read.item, read.further) == (now.item, now.further);
                            is_there && read.text().trim() == words.trim()
                        };
                        read.get(lines.blocks + at).is_some_and(is_so)
                    };
                    if read.len() == lines.blocks + 2 && says(0, was.get(..end)?, one) && says(1, was.get(end..)?, other) {
                        return Some((bytes, out + after));
                    }
                }
            }
        }
        None
    }

    /// The bytes of the file that a block and the one after it have, and their text as the one paragraph that they are in
    /// the document at `at`.
    fn joined(&self, first: usize, at: usize) -> Option<(Range<usize>, String)> {
        let (one, other, now) = (self.before.get(first)?, self.before.get(first + 1)?, self.now.get(at)?);
        if [one, other, now].iter().any(|block| block.what != What::Text || block.runs.is_empty()) {
            return None;
        }
        // more can be typed where they meet
        let (says, before, after) = (now.text(), one.text(), other.text());
        if says.len() < before.len() + after.len() || !says.starts_with(&before) || !says.ends_with(&after) {
            return None;
        }
        let ((part, bytes), (_, next)) = (self.bytes(first)?, self.bytes(first + 1)?);
        let around = self.alone(part, first - part.blocks.start)?;
        let (text, _) = trimmed(self.file.text.get(bytes.clone())?);
        let lines = self.file.text.get(next.clone())?;
        // nothing is between them that has no block
        self.file.text.get(bytes.start + text.len()..next.start)?.trim().is_empty().then_some(())?;
        let out = [text, lines.get(opening(lines)..)?].concat();
        let read = self.file.read(&[&around.around, &out])?;
        let is_one = read.len() == around.blocks + 1 && read.last()?.text() == before + &after;
        is_one.then_some((bytes.start..next.end, out))
    }

    /// The part that a block of the file is in, and its bytes there with the empty lines after them.
    fn bytes(&self, own: usize) -> Option<(&Part, Range<usize>)> {
        let part = self.file.parts.get(self.file.part_of(own)?)?;
        let lines = self.file.lines(part)?.get(own - part.blocks.start)?;
        Some((part, part.bytes.start + lines.start..part.bytes.start + lines.end))
    }

    fn text(&self) -> Option<String> {
        let mut out = String::new();
        // the first part of the file that was not looked at yet, and the first block of the document
        let (mut next, mut at) = (0, 0);
        for run in self.parts().chunk_by(PartialEq::eq) {
            let blocks = at..at + run.len();
            at = blocks.end;
            let own = run.first().copied().flatten();
            if let Some(own) = own {
                self.without_blocks(&mut out, next..own);
                next = next.max(own + 1);
            }
            let own = own.and_then(|own| self.file.parts.get(own));
            if let Some(kept) = own.and_then(|own| self.part(own, blocks.clone())) {
                put(&mut out, &self.after_a_list(kept, blocks)?);
                continue;
            }
            // what goes on with each other in it is looked at by itself then
            let start = blocks.start;
            let mut from = start;
            for one in self.now.get(blocks)?.chunk_by(Block::is_with) {
                let blocks = from..from + one.len();
                from = blocks.end;
                let kept = own.and_then(|own| self.piece(own, blocks.clone()));
                let anew = || self.lines(None, blocks.clone()).or_else(|| self.new.lines_from(blocks.clone()).map(str::to_string));
                let says = self.after_a_list(kept.or_else(anew)?, blocks)?;
                // two of one quote stay in it
                let is_first = from == start + one.len();
                if own.is_none() || is_first || !quoted(&mut out, &says) {
                    put(&mut out, &says);
                } else {
                    out.push_str(&says);
                }
            }
        }
        self.without_blocks(&mut out, next..self.file.parts.len());
        // the file ends as it did
        out.truncate(out.trim_end().len());
        out.push_str(self.file.text.get(self.file.text.trim_end().len()..)?);
        Some(out)
    }

    /// `says`, the text of some blocks. Code that is told by its indent would be more of a list that is before it now, so it
    /// gets signs around it.
    fn after_a_list(&self, says: String, run: Range<usize>) -> Option<String> {
        let Some(last) = run.start.checked_sub(1).filter(|last| self.now[*last].item.is_some()) else { return Some(says) };
        let was_so = self.places[last].line().zip(self.places[run.start].line()).is_some_and(|(last, first)| last + 1 == first);
        let now = self.now.get(run)?;
        let is_code = says.starts_with([' ', '\t']) && now.iter().all(|line| line.what == What::Code);
        Some(if is_code && !was_so { fenced(now) } else { says })
    }

    /// The comments and the lines of links among some parts of the file, whatever became of the others.
    fn without_blocks(&self, out: &mut String, parts: Range<usize>) {
        for part in self.file.parts.get(parts).unwrap_or_default().iter().filter(|part| part.blocks.is_empty()) {
            put(out, self.file.part(part));
        }
    }

    /// The part of the file that each block of the document goes in: its own, or that of the list, the code or
    /// the table that a new one goes on with.
    fn parts(&self) -> Vec<Option<usize>> {
        let mut parts: Vec<_> = self.places.iter().map(|place| self.file.part_of(place.line()?)).collect();
        for at in 1..parts.len() {
            if parts[at].is_none() && self.now[at - 1].is_with(&self.now[at]) {
                parts[at] = parts[at - 1];
            }
        }
        for at in (1..parts.len()).rev() {
            if parts[at - 1].is_none() && self.now[at - 1].is_with(&self.now[at]) {
                parts[at - 1] = parts[at];
            }
        }
        parts
    }

    /// The lines of a part of the file with these blocks of the document in it.
    fn part(&self, part: &Part, run: Range<usize>) -> Option<String> {
        let text = self.file.part(part);
        if self.places.get(run.clone())?.iter().copied().eq(part.blocks.clone().map(Place::Same)) {
            return Some(text.into());
        }
        let (_, end) = trimmed(text);
        let out = match self.code(text, self.now.get(run.clone())?) {
            Some(code) => code,
            None => self.lines(Some(part), run.clone())?,
        } + end;
        self.checked(part, run, out)
    }

    /// Some blocks of the document that go on with each other, with the lines of a part of the file that have only them.
    fn piece(&self, part: &Part, run: Range<usize>) -> Option<String> {
        let now = self.now.get(run.clone())?;
        let code = || {
            let is_code = |block: &usize| self.before.get(*block).is_some_and(|block| block.what == What::Code);
            let place = self.places.get(run.clone())?.iter().find_map(|place| place.line()).filter(is_code)?;
            let first = place - (part.blocks.start..place).rev().take_while(is_code).count();
            let last = place + (place + 1..part.blocks.end).take_while(is_code).count();
            let lines = self.file.lines(part)?;
            let bytes = lines.get(first - part.blocks.start)?.start..lines.get(last - part.blocks.start)?.end;
            self.code(self.file.part(part).get(bytes)?, now)
        };
        let out = code().or_else(|| self.lines(Some(part), run.clone()))?;
        self.checked(part, run, out)
    }

    /// Some lines made for some blocks of the document of a part of the file, if they say what these do.
    fn checked(&self, part: &Part, run: Range<usize>, out: String) -> Option<String> {
        let (now, text) = (self.now.get(run.clone())?, self.file.part(part));
        let read = again(&self.file.with_links(&out));
        // alone a list can start with another number than it does after what is before it: a comment does not end a list
        let but_starts = |one: &[Block], other: &[Block]| {
            one.len() == other.len() && one.iter().zip(other).all(|(one, other)| *one == Block { start: one.start, ..other.clone() })
        };
        let own = || again(&self.file.with_links(text));
        // or a reader makes the same of these lines as of those written anew
        let as_anew = || self.new.lines_from(run.clone()).is_some_and(|new| read == again(&self.new.with_links(new)));
        (read == now || as_anew() || but_starts(&read, now) && self.before.get(part.blocks.clone()).is_some_and(|before| own() != before))
            .then_some(out)
    }

    /// Some code of the file with other lines: it keeps the signs around it, and its language with them.
    fn code(&self, text: &str, now: &[Block]) -> Option<String> {
        let (text, _) = trimmed(text);
        let (open, rest) = text.split_once('\n')?;
        // its indent, and the signs of the quote that it is in
        let marked = |line: &str| line.len() - line.trim_start_matches([' ', '\t', '>']).len();
        let (indent, open) = open.split_at_checked(marked(open))?;
        let (sign, length) = Some(fence(open.trim())).filter(|(_, length)| *length > 0)?;
        let close = rest.lines().last().filter(|line| line.get(marked(line)..).is_some_and(|line| closes(line.trim(), (sign, length))))?;
        now.iter().all(|line| line.what == What::Code).then_some(())?;
        let lines: Vec<String> = now.iter().map(Block::text).collect();
        // as many more of them as a line needs that would close the code
        let inside = lines.iter().map(|line| fence(line.trim())).filter(|(other, _)| *other == sign).map(|(_, length)| length + 1);
        let more = sign.to_string().repeat(inside.max().unwrap_or(0).saturating_sub(length));
        let lines = lines.iter().flat_map(|line| ["\n", if line.is_empty() { indent.trim_end() } else { indent }, line.as_str()]);
        Some([indent, more.as_str(), open].into_iter().chain(lines).chain(["\n", close, more.as_str()]).collect())
    }

    /// Some blocks of the document one by one: those of this part of the file with their lines, a changed one with
    /// the change in them, and the others as they are written anew.
    fn lines(&self, part: Option<&Part>, run: Range<usize>) -> Option<String> {
        let own = Own::of(&self.file, part)?;
        let (mut out, mut last) = (String::new(), None);
        let mut marks: Vec<Mark> = Vec::new();
        let mut at = run.start;
        while at < run.end {
            let now = &self.now[at];
            let place = part.and_then(|part| Some(self.places[at].line()? - part.blocks.start));
            let mut gap = "";
            if !out.is_empty() {
                let goes_on = self.now[at - 1].goes_on(now);
                // two that went on with each other and do not now have an empty line between them
                let parted = part.zip(place).is_some_and(|(part, place)| {
                    let own = part.blocks.start + place;
                    own > 0 && self.before[own - 1].goes_on(&self.before[own])
                });
                // an empty item under another one, whose sign would be more of the text of that one
                let is_as_it_was = place.zip(last).is_some_and(|(place, last)| place == last + 1) && matches!(self.places[at], Place::Same(_));
                let is_under =
                    !is_as_it_was && now.runs.is_empty() && now.item.zip(self.now[at - 1].item).is_some_and(|((_, level), (_, over))| level > over);
                gap = match place {
                    _ if is_under => "\n\n",
                    Some(place) if place > 0 && (goes_on || last == Some(place - 1) && !parted) => own.gap(place - 1)?,
                    _ if goes_on => own.usual,
                    _ => "\n\n",
                };
            }
            let mut end = at + 1;
            let says = match (self.places[at], place) {
                (Place::Same(_), Some(place)) => own.text.get(own.lines.get(place)?.clone()).map(Cow::from),
                (Place::Instead(_), Some(place)) => self.changed(part?, place, now).map(Cow::from),
                _ => None,
            };
            let says = match says {
                Some(says) => says,
                None if now.what == What::Code && part.is_none() => {
                    end += self.now[end..run.end].iter().take_while(|next| next.what == What::Code).count();
                    // by itself: beside some other code it is one with it in the text written from the document alone
                    fenced(&self.now[at..end]).into()
                }
                None => self.anew(at, part, place, &marks)?.into(),
            };
            let (says, _) = trimmed(&says);
            if gap != "\n\n" || !quoted(&mut out, says) {
                out.push_str(gap);
            }
            match now.item {
                Some(item) => {
                    let starts = part.zip(place).is_some_and(|(part, place)| self.starts(part, place, now));
                    out.push_str(&own.numbered(says, (place, starts), item, self.new.lines_of(at)?, &mut marks)?);
                }
                None => out.push_str(says),
            }
            (last, at) = (place, end);
        }
        Some(out)
    }

    /// Whether an item of a part was the first one of its list, and that starts with the same number now.
    fn starts(&self, part: &Part, own: usize, now: &Block) -> bool {
        let Some((was, before)) = self.before.get(part.blocks.clone()).and_then(|blocks| Some((blocks.get(own)?, blocks.get(..own)?))) else {
            return false;
        };
        let last = before.iter().rev().filter_map(|block| block.item).find(|last| was.item.is_some_and(|item| last.1 <= item.1));
        was.start == now.start && was.item == now.item && last.is_none_or(|last| Some(last) != was.item)
    }

    /// A block of the document as the text written anew has it, but marked as the items before it are, and without
    /// the signs before letters that say the same without them. `part` is the one that it is put in, and `place` says
    /// which one of its blocks it was before it changed.
    fn anew(&self, at: usize, part: Option<&Part>, place: Option<usize>, marks: &[Mark]) -> Option<String> {
        let (beside, was) = (part.map_or("", |part| self.file.part(part)), part.zip(place));
        let now = &self.now[at];
        let plain = now.text();
        if now.what == What::Code {
            // of code without signs around it, which is told by its indent
            return Some([beside.get(..beside.len() - beside.trim_start().len())?, &plain].concat());
        }
        let (lines, _) = trimmed(self.new.lines_of(at)?);
        let (first, rest) = lines.split_once('\n').unwrap_or((lines, ""));
        let (mark, says) = first.split_at_checked(opening(first))?;
        let own = mark.trim_start();
        // an item that changed keeps its sign
        let kept = was.filter(|(part, place)| now.item.is_some() && self.before[part.blocks.start + place].item == now.item);
        let kept = kept.and_then(|(part, place)| self.file.part(part).get(self.file.lines(part)?.get(place)?.clone()));
        // or the one that the items of its level have in this list, and one of another kind is as far in as they are
        let usual = || {
            let (part, place) = (part?, place.unwrap_or(0));
            let marks = |is_like: &dyn Fn(Item) -> bool| {
                let is_like = |own: &usize| self.before[part.blocks.start + own].item.is_some_and(is_like);
                let own = (place..part.blocks.len()).chain((0..place).rev()).find(is_like)?;
                let lines = self.file.part(part).get(self.file.lines(part)?.get(own)?.clone())?;
                lines.get(..opening(lines)).filter(|mark| !mark.trim().is_empty())
            };
            let beside = || {
                marks(&|item| now.item.is_some_and(|now| now.1 == item.1)).map(|mark| [&mark[..mark.len() - mark.trim_start().len()], own].concat())
            };
            marks(&|item| now.item == Some(item)).map(str::to_string).or_else(beside)
        };
        let mark = match (now.item, now.item.and_then(|item| marks.iter().rev().find(|mark| mark.item.1 <= item.1))) {
            _ if kept.is_some_and(|kept| opening(kept) > 0) => kept.and_then(|kept| kept.get(..opening(kept)))?.into(),
            (Some(item), Some(last)) if last.item == item => last.text.clone(),
            // one of another kind beside it, or one in it
            (Some(item), Some(last)) if last.item.1 == item.1 => last.text.get(..last.text.len() - last.text.trim_start().len())?.to_owned() + own,
            (Some(_), Some(last)) => usual().unwrap_or_else(|| " ".repeat(last.text.len()) + own),
            (Some((ordered, 0)), None) if opening(beside) > 0 && number(beside).is_some() == ordered => beside.get(..opening(beside))?.into(),
            _ => mark.into(),
        };
        let same = || rest.is_empty() && now.what == What::Text && blocks(&[own, &plain].concat()) == blocks(&[own, says].concat());
        let body = match was.and_then(|(part, place)| self.marked_anew(part, place, own, now)) {
            Some(body) => body,
            None if same() => plain,
            None => [says, if rest.is_empty() { "" } else { "\n" }, rest].concat(),
        };
        let (first, rest) = body.split_once('\n').unwrap_or((&body, ""));
        let indent = " ".repeat(mark.len());
        let mut out = mark + first;
        out.truncate(if now.item.is_some() && body.is_empty() { out.trim_end().len() } else { out.len() });
        for line in rest.lines() {
            out.extend(if now.item.is_some() { ["\n", &indent, line.trim_start()] } else { ["\n", "", line] });
        }
        Some(out)
    }

    /// The text of a block of a part as the file has it, with the change that the document made to it, after another
    /// sign than the block had: that of a heading, a quote or an item.
    fn marked_anew(&self, part: &Part, own: usize, sign: &str, now: &Block) -> Option<String> {
        if now.what != What::Text || self.before.get(part.blocks.start + own)?.what != What::Text {
            return None;
        }
        let was = self.alone(part, own)?.text;
        let (text, _) = trimmed(was.get(opening(&was)..)?);
        let one = text.lines().map(|line| line.trim_matches([' ', '\t', '>'])).collect::<Vec<_>>().join(" ");
        // the line under a heading goes, and a heading has one line
        let above = text.rsplit_once('\n').filter(|(_, line)| line.trim().trim_matches(['=', '-']).is_empty()).map(|(above, _)| above);
        let ways = [Some(text), above, Some(one.as_str())];
        ways.into_iter().flatten().find_map(|text| {
            let text = [sign, text].concat();
            let lines = Lines { text, around: String::new(), blocks: 0 };
            let before = self.says(&lines, &lines.text)?;
            self.edited(lines, &before, now)?.strip_prefix(sign).map(str::to_string)
        })
    }

    /// The lines of a block of a part with the change that the document made to its text or to how this looks.
    fn changed(&self, part: &Part, own: usize, now: &Block) -> Option<String> {
        let before = self.before.get(part.blocks.start + own)?;
        // the sign of an item goes with it, and so does how far in it is
        (before.item == now.item).then(|| self.edited(self.alone(part, own)?, before, now)).flatten()
    }

    /// Some lines that say `before`, with as little in them changed as makes them say `now`.
    fn edited(&self, mut lines: Lines, before: &Block, now: &Block) -> Option<String> {
        if before.is(now) {
            return Some(lines.text);
        }
        if (before.what, now.what) == (What::Code, What::Code) {
            // a line of some code is in the file as it is, after its indent and the signs of a quote
            let (was, says) = (before.text(), now.text());
            let is_it = |line: &str| line.strip_suffix(was.as_str()).is_some_and(|mark| mark.chars().all(|sign| matches!(sign, ' ' | '\t' | '>')));
            let mut found =
                lines.text.lines().scan(0, |at, line| Some((std::mem::replace(at, *at + line.len() + 1), line))).filter(|(_, line)| is_it(line));
            let (Some((at, line)), None) = (found.next(), found.next()) else { return None };
            let end = at + line.len();
            return Some([lines.text.get(..end - was.len())?, &says, lines.text.get(end..)?].concat());
        }
        let mut found = before.clone();
        if before.text() != now.text() {
            (lines.text, found) = self.retyped(&lines, &before.text(), now)?;
        }
        while !found.is(now) {
            (lines.text, found) = self.relooked(&lines, &found, now)?;
        }
        Some(lines.text)
    }

    /// What these lines say now.
    fn says(&self, lines: &Lines, text: &str) -> Option<Block> {
        self.file.take(2 * (lines.around.len() + text.len()))?;
        let mut read = again(&self.file.with_links(&[&lines.around, text].concat()));
        read.pop().filter(|_| read.len() == lines.blocks)
    }

    /// Some lines with the letters in them changed, whatever these look like then if there is no way to give them their look.
    fn retyped(&self, lines: &Lines, was: &str, now: &Block) -> Option<(String, Block)> {
        let says = now.text();
        let start = same(was.chars(), says.chars());
        let end = |start: usize| Some(same(was.get(start..)?.chars().rev(), says.get(start..)?.chars().rev()));
        // of a word that is typed or taken out with a space, this can be the one before it or the one after it, and one
        // of them can be in some bold text and the other one beside it
        let sooner = start - was.get(..start)?.chars().next_back().map_or(0, char::len_utf8);
        let other = (sooner < start && end(sooner)? == end(start)? + start - sooner).then_some(sooner);
        let mut second = None;
        for start in [Some(start), other].into_iter().flatten() {
            match self.retyped_at(lines, was, now, start, end(start)?) {
                Some(found) if found.1.is(now) => return Some(found),
                found => second = second.or(found),
            }
        }
        second
    }

    /// The same for the letters that are after the first `start` bytes and before the last `end` ones.
    fn retyped_at(&self, lines: &Lines, was: &str, now: &Block, start: usize, end: usize) -> Option<(String, Block)> {
        let says = now.text();
        let typed = says.get(start..says.len() - end)?;
        let (from, to) = (was.split_at_checked(start)?, was.split_at_checked(was.len() - end)?);
        let escaped = craft_markdown::escape(typed).replace("\\\n", "\n").replace('\n', "\\\n");
        // this reader takes a tag for letters and others do not show it: one that is not in the file is some letters
        let tags = typed.match_indices('<').map(|(at, _)| &typed[at..]).filter(|tag| is_tag(tag));
        let has_tag = tags.filter_map(|tag| tag.split_inclusive('>').next()).any(|tag| !self.file.text.contains(tag));
        let ways = if has_tag { [escaped.as_str(), typed] } else { [typed, escaped.as_str()] };
        let mut other = None;
        // the first of these places that makes the lines say what the document does
        let mut with = |starts: &[usize], ends: &[usize]| {
            for start in starts {
                for end in if from == to { std::slice::from_ref(start) } else { ends } {
                    for typed in ways {
                        let out = [lines.text.get(..*start)?, typed, lines.text.get((*start).max(*end)..)?].concat();
                        // nor is the end of some code left without its start
                        if opens_code(&out) && !opens_code(&lines.text) {
                            continue;
                        }
                        match self.says(lines, &out) {
                            Some(read) if read.is(now) => return Some((out, read)),
                            Some(read) if other.is_none() && read.what == now.what && read.text() == says => other = Some((out, read)),
                            _ => {}
                        }
                    }
                }
            }
            None
        };
        let mut unseen = Vec::new();
        // the more letters beside a place are looked at, the fewer places there are
        for near in [12, 3, 1] {
            let mut starts = self.offsets(lines, from, near);
            let mut ends = if from == to { Vec::new() } else { self.offsets(lines, to, near) };
            if from == to {
                // in the words of a picture only when there is no place beside it
                let (inside, beside) = starts.into_iter().partition(|at| is_unseen(&lines.text[..*at]));
                unseen.extend::<Vec<_>>(inside);
                starts = beside;
            } else {
                // as little as can be is taken out: not the sign of a row or an item before the letters
                starts.sort_by_key(|at| std::cmp::Reverse(*at));
                ends.sort_unstable();
            }
            if let Some(found) = with(&starts, &ends) {
                return Some(found);
            }
        }
        unseen.sort_unstable();
        unseen.dedup();
        with(&unseen, &[]).or(other)
    }

    /// Some lines with signs put in or taken out so that the first letters which look otherwise in the document look
    /// as they do there.
    fn relooked(&self, lines: &Lines, was: &Block, now: &Block) -> Option<(String, Block)> {
        [3, 1].into_iter().find_map(|near| self.relooked_near(lines, was, now, near))
    }

    fn relooked_near(&self, lines: &Lines, was: &Block, now: &Block, near: usize) -> Option<(String, Block)> {
        let text = was.text();
        let (old, new) = (was.looks(), now.looks());
        let left = |read: &Block| read.looks().iter().zip(&new).map(|(is, new)| is.toggled(new).len()).sum::<usize>();
        // the look of a space is not that of the letters beside it in all writings
        let all = || old.iter().zip(&new).zip(text.chars()).enumerate();
        let first = all()
            .find(|(_, ((old, new), letter))| old != new && !letter.is_whitespace())
            .or_else(|| all().find(|(_, ((old, new), _))| old != new))?
            .0;
        let signs = old.get(first)?.toggled(new.get(first)?);
        let alike = all().skip(first).take_while(|(_, ((old, new), letter))| letter.is_whitespace() || old.toggled(new) == signs);
        let end = alike.filter(|(at, (_, letter))| *at == first || !letter.is_whitespace()).last()?.0 + 1;
        let at = |letter: usize| text.char_indices().nth(letter).map_or(text.len(), |(at, _)| at);
        let ways = |place: usize| Some(ways(&lines.text, &self.offsets(lines, text.split_at_checked(place)?, near), &signs));
        let (first, end) = (at(first), at(end));
        // where a look ends before the letters or goes on after them, the space between them is on its other side
        let (before, after) = (text.get(..first)?.trim_end().len(), text.len() - text.get(end..)?.trim_start().len());
        let beside = |place: usize, other: usize| if place == other { Some(Vec::new()) } else { ways(other) };
        let starts = [ways(first)?, beside(first, before)?].concat();
        let ends = [ways(end)?, beside(end, after)?].concat();
        let mut best = (left(was), None);
        for (start, open) in &starts {
            for (end, close) in ends.iter().filter(|(end, _)| start.end <= end.start) {
                let out = [lines.text.get(..start.start)?, open, lines.text.get(start.end..end.start)?, close, lines.text.get(end.end..)?].concat();
                let Some(read) = self.says(lines, &out).filter(|read| read.what == now.what && read.text() == text) else { continue };
                let still = left(&read);
                if still < best.0 && read.looks().iter().zip(&new).all(|(is, new)| is.rest == new.rest) {
                    best = (still, Some((out, read)));
                }
                if still == 0 {
                    return best.1;
                }
            }
        }
        best.1
    }

    /// The lines of a block of a part, and what is needed to read them alone.
    fn alone(&self, part: &Part, own: usize) -> Option<Lines> {
        let (text, lines) = (self.file.part(part), self.file.lines(part)?);
        let blocks = self.before.get(part.blocks.clone())?;
        let block = blocks.get(own)?;
        let mut around = Vec::new();
        // an item of this level or a deeper one is not around it
        let mut level = block.item.map(|(_, level)| level).or(block.further.map(|level| level + 1)).unwrap_or(0);
        for (at, before) in blocks.iter().enumerate().take(own).rev() {
            match before.item.filter(|item| item.1 < level) {
                Some(item) => level = item.1,
                None if block.what == What::Row && before.what == What::Head => {}
                None => continue,
            }
            around.push(text.get(lines.get(at)?.clone())?);
            if level == 0 {
                break;
            }
        }
        around.reverse();
        let above = around.len();
        // a further paragraph of an item is one for the empty line before it
        if block.further.is_some() && around.last().is_some_and(|last| !last.ends_with("\n\n")) {
            around.push("\n");
        }
        Some(Lines { text: text.get(lines.get(own)?.clone())?.into(), blocks: above, around: around.concat() })
    }

    /// Where in the lines of a block the first of these two pieces of its text ends and the other begins, looking
    /// for that many letters beside each place. There can be a few such places: a letter after a word in bold can
    /// be before the signs that end it or after them.
    fn offsets(&self, lines: &Lines, (before, after): (&str, &str), near: usize) -> Vec<usize> {
        let left =
            before.char_indices().rev().take(near).take_while(|(_, at)| *at != CELL).last().map_or("", |(at, _)| before.get(at..).unwrap_or(""));
        let right = after.char_indices().take(near).take_while(|(_, at)| *at != CELL).last();
        let right = right.map_or("", |(at, letter)| after.get(..at + letter.len_utf8()).unwrap_or(""));
        let first = opening(&lines.text);
        // text without any signs is what the file has
        let (says, _) = trimmed(lines.text.get(first..).unwrap_or(""));
        if !before.contains(CELL) && says.strip_prefix(before).is_some_and(|rest| rest == after) {
            return vec![first + before.len()];
        }
        let is_beside = |at: &usize| {
            let (rest, next) = lines.text.split_at_checked(*at).unwrap_or_default();
            // where the text starts or ends it can be before or after a picture, whose words are in its signs
            let space = char::is_whitespace;
            let starts = left.is_empty() && !next.starts_with(space) && (*at == first || rest.trim_end().ends_with('|'));
            let ends = right.is_empty() && !rest.ends_with(space) && (next.trim().is_empty() || next.trim_start().starts_with('|'));
            !left.is_empty() && begins(rest.chars().rev(), left.chars().rev())
                || !right.is_empty() && begins(next.chars(), right.chars())
                || left.is_empty() && right.is_empty()
                || starts
                || ends
        };
        let places: Vec<usize> = lines.text.char_indices().map(|(at, _)| at).chain([lines.text.len()]).filter(is_beside).collect();
        // where in the text a letter comes out that is put at such a place, if it is seen there
        let out = |at: usize| {
            let (rest, next) = lines.text.split_at_checked(at)?;
            self.file.read(&[&lines.around, rest, MARK, next])?.get(lines.blocks)?.text().find(MARK)
        };
        // of many places the ones in the middle are looked at first: letters come out in the order of the file
        let (mut from, mut to) = (0, places.len());
        while to - from > 8 {
            let middle = from + (to - from) / 2;
            match places.get(middle..to).unwrap_or_default().iter().enumerate().find_map(|(more, at)| Some((middle + more, out(*at)?))) {
                Some((at, found)) if found < before.len() => from = at + 1,
                Some((_, found)) if found == before.len() => break,
                _ => to = middle,
            }
        }
        if to - from > 8 {
            // there are some of them on both sides of the middle
            let middle = from + (to - from) / 2;
            let is_it = |at: &&usize| out(**at).is_none_or(|found| found == before.len());
            let back = places.get(from..middle).unwrap_or_default().iter().rev().take_while(is_it).count();
            let on = places.get(middle..to).unwrap_or_default().iter().take_while(is_it).count();
            (from, to) = (middle - back, middle + on);
        }
        places.get(from..to).unwrap_or_default().iter().copied().filter(|at| out(*at) == Some(before.len())).collect()
    }
}

/// The lines of a block, with the empty ones after them.
struct Lines {
    text: String,
    /// The lines of the items that this one is in, or of the first row of its table, and how many blocks they are.
    around: String,
    blocks: usize,
}

/// The lines of a part of the file.
struct Own<'a> {
    text: &'a str,
    lines: &'a [Range<usize>],
    /// What is between two blocks that go on with each other.
    usual: &'a str,
    /// How much the number of an item is more than that of the one before it, if that is the same in all of them.
    step: Option<u32>,
}

impl<'a> Own<'a> {
    fn of(file: &'a Text, part: Option<&'a Part>) -> Option<Own<'a>> {
        let Some(part) = part else { return Some(Own { text: "", lines: &[], usual: "\n", step: Some(1) }) };
        let mut own = Own { text: file.part(part), lines: file.lines(part)?, usual: "\n", step: None };
        if own.lines.len() > 1 {
            own.usual = own.gap(0)?;
        }
        own.step = own.steps();
        Some(own)
    }

    /// The end of the lines of a block and the empty ones after them.
    fn gap(&self, block: usize) -> Option<&'a str> {
        Some(trimmed(self.text.get(self.lines.get(block)?.clone())?).1)
    }

    fn steps(&self) -> Option<u32> {
        let mut last: Vec<(usize, u32)> = Vec::new();
        let mut step = None;
        for lines in self.lines {
            let line = self.text.get(lines.clone())?;
            let indent = line.len() - line.trim_start().len();
            last.retain(|(level, _)| *level <= indent);
            let Some(number) = number(line) else { continue };
            if let Some((_, before)) = last.last().filter(|(level, _)| *level == indent) {
                let more = number.checked_sub(*before)?;
                (*step.get_or_insert(more) == more).then_some(())?;
            }
            last.retain(|(level, _)| *level < indent);
            last.push((indent, number));
        }
        Some(step.unwrap_or(1))
    }

    /// The lines of an item with the number it has in its list now. `new` are its lines as they are written anew;
    /// `marks` gets its mark, and `starts` says whether the item starts its list with the number it had there.
    fn numbered(&self, says: &str, (place, starts): (Option<usize>, bool), item: Item, new: &str, marks: &mut Vec<Mark>) -> Option<String> {
        marks.retain(|mark| mark.item.1 <= item.1);
        let before = marks.last().filter(|mark| mark.item == item).and_then(|mark| number(&mark.text));
        let mut out = says.to_string();
        if let (true, Some(was)) = (item.0, number(says)) {
            let is = match (before, self.step) {
                (Some(before), Some(step)) => before.saturating_add(step),
                (Some(before), None) if place.is_none() => before.saturating_add(1),
                (Some(_), None) => was,
                (None, _) if starts => was,
                (None, _) => number(new)?,
            };
            let indent = says.len() - says.trim_start().len();
            let digits = says.trim_start().bytes().take_while(u8::is_ascii_digit).count();
            // one with zeros before it keeps as many digits
            let zeros = if says.trim_start().starts_with('0') { digits } else { 0 };
            out.replace_range(indent..indent + digits, &format!("{is:0zeros$}"));
        }
        marks.retain(|mark| mark.item.1 < item.1);
        let mark = out.get(..opening(&out))?;
        // that of an empty item has no space after it
        let space = if mark.ends_with([' ', '\t']) { "" } else { " " };
        marks.push(Mark { item, text: [mark, space].concat() });
        Some(out)
    }
}

/// The number that a line of a list starts with.
fn number(line: &str) -> Option<u32> {
    let text = line.trim_start();
    let end = text.find(|at: char| !at.is_ascii_digit()).unwrap_or(text.len());
    text.get(end..)?.starts_with(['.', ')']).then(|| text.get(..end)?.parse().ok()).flatten()
}

/// What is before the text of an item of a list, with its indent and the spaces after the sign or the number.
struct Mark {
    item: Item,
    text: String,
}

/// Whether what comes after `before` is in the words of a picture or in a tag, which nobody sees where the picture is
/// shown: what is typed beside them goes before or after all of it.
fn is_unseen(before: &str) -> bool {
    [("![", ']'), ("<", '>')].iter().any(|(open, close)| before.rfind(open).is_some_and(|at| !before[at..].contains(*close)))
}

/// What can be done at one of some places in a text to give the letters after it these signs or to take them away.
fn ways(text: &str, places: &[usize], signs: &[&str]) -> Vec<(Range<usize>, String)> {
    let all = signs.concat();
    let mut out = Vec::new();
    if let (Some(first), Some(last)) = (places.iter().min(), places.iter().max()) {
        let between = text.get(*first..*last).unwrap_or("");
        let gone = signs.iter().copied().chain([all.as_str()]).flat_map(|sign| [sign.to_string(), sign.replace('*', "_")]);
        out.extend(gone.filter(|sign| !sign.is_empty()).flat_map(|sign| {
            let found = between.match_indices(&sign).map(|(at, _)| first + at..first + at + sign.len());
            found.map(|bytes| (bytes, String::new())).collect::<Vec<_>>()
        }));
    }
    let back = signs.iter().rev().copied().collect();
    for sign in [all.clone(), back].into_iter().chain(signs.iter().map(|sign| sign.to_string())) {
        out.extend(places.iter().map(|at| (*at..*at, sign.clone())));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|way| seen.insert(way.clone()));
    out
}

/// A letter that no text has, to see where one that is put somewhere comes out.
const MARK: &str = "\u{F8F0}";

/// Whether some letters of a file begin with these ones of a text, in which a line's end and what follows it is a space.
fn begins(file: impl Iterator<Item = char>, letters: impl Iterator<Item = char>) -> bool {
    let mut file = file.peekable();
    letters.into_iter().all(|letter| {
        let found = file.next_if(|is| *is == letter || letter == ' ' && *is == '\n').is_some();
        while found && letter == ' ' && file.next_if(|is| is.is_whitespace()).is_some() {}
        found
    })
}

/// How many bytes the first letters that are the same in both take.
fn same(one: impl Iterator<Item = char>, other: impl Iterator<Item = char>) -> usize {
    one.zip(other).take_while(|(one, other)| one == other).map(|(letter, _)| letter.len_utf8()).sum()
}

/// Whether some code in these lines has no end.
fn opens_code(text: &str) -> bool {
    let sign = |line: &'_ str| line.get(opening(line)..).unwrap_or(line).trim().to_string();
    let next = |code: Option<(char, usize)>, line: &str| match (code, sign(line)) {
        (Some(signs), line) => Some(signs).filter(|signs| !closes(&line, *signs)),
        (None, line) => Some(fence(&line)).filter(|(_, length)| *length > 0),
    };
    text.lines().fold(None, next).is_some()
}

/// Some lines of code between signs of their own.
fn fenced(lines: &[Block]) -> String {
    let lines: Vec<String> = lines.iter().map(Block::text).collect();
    let longest = lines.iter().map(|line| fence(line.trim())).filter(|(sign, _)| *sign == '`').map(|(_, length)| length + 1).max();
    let sign = "`".repeat(longest.unwrap_or(0).max(3));
    format!("{sign}\n{}\n{sign}", lines.join("\n"))
}

/// Among some blocks of the file that are not in the document as they were and some of this that are not in the file, finds
/// which one became which by their text: of two paragraphs one can be taken out and the other one changed.
fn pair(places: &mut [Place], before: &[Block], now: &[Block]) {
    let is_same = |place: &Place| matches!(place, Place::Same(_));
    let mut at = 0;
    while at < places.len() {
        let run = places[at..].iter().take_while(|place| !is_same(place)).count();
        let first = at.checked_sub(1).and_then(|last| places[last].line()).map_or(0, |last| last + 1);
        let next = places.get(at + run).and_then(|next| next.line()).unwrap_or(before.len());
        let was = before.get(first..next).unwrap_or_default();
        if run > 0 && !was.is_empty() && (run, was.len()) != (1, 1) && run * was.len() <= PAIRS {
            let found = alike(was, &now[at..at + run]);
            places[at..at + run].iter_mut().zip(found).for_each(|(place, own)| *place = own.map_or(Place::New, |own| Place::Instead(first + own)));
        }
        at += run + 1;
    }
}

/// For each of some blocks, the one of the others that it is most like, in their order.
fn alike(was: &[Block], now: &[Block]) -> Vec<Option<usize>> {
    let text = |blocks: &[Block]| blocks.iter().map(Block::text).collect::<Vec<_>>();
    let (old, new) = (text(was), text(now));
    let like = |own: usize, at: usize| {
        let (one, other) = (&old[own], &new[at]);
        let start = same(one.chars(), other.chars());
        let end = same(one[start..].chars().rev(), other[start..].chars().rev());
        // any two are better than none, and two that are one are of the kind of the first one
        let is_kind = (was[own].what, &was[own].kind, was[own].item.is_some()) == (now[at].what, &now[at].kind, now[at].item.is_some());
        (start + end) * 1000 / one.len().max(other.len()).max(1) + 1000 * usize::from(is_kind) + 100 * usize::from(was[own].item == now[at].item) + 1
    };
    // the best that can be had of the blocks from two of them on
    let mut best = vec![vec![0; now.len() + 1]; was.len() + 1];
    let mut likes = vec![vec![0; now.len()]; was.len()];
    for own in (0..was.len()).rev() {
        for at in (0..now.len()).rev() {
            likes[own][at] = like(own, at);
            best[own][at] = (likes[own][at] + best[own + 1][at + 1]).max(best[own + 1][at]).max(best[own][at + 1]);
        }
    }
    let (mut own, mut found) = (0, vec![None; now.len()]);
    let mut at = 0;
    while own < was.len() && at < now.len() {
        if best[own][at] == likes[own][at] + best[own + 1][at + 1] {
            found[at] = Some(own);
            (own, at) = (own + 1, at + 1);
        } else if best[own][at] == best[own + 1][at] {
            own += 1;
        } else {
            at += 1;
        }
    }
    found
}

/// Puts the empty line of a quote at the end of a text when `next` goes on with the quote that this ends with.
fn quoted(out: &mut String, next: &str) -> bool {
    let is_quote = |line: &str| line.trim_start().starts_with('>');
    let is_empty = |line: &str| line.chars().all(|at| matches!(at, '>' | ' ' | '\t'));
    let end = out.rsplit('\n').take_while(|line| is_empty(line)).map(|line| line.len() + 1).sum::<usize>();
    let Some(text) = out.len().checked_sub(end) else { return false };
    let is_so = out.get(..text).is_some_and(|text| is_quote(text.rsplit('\n').next().unwrap_or(""))) && is_quote(next);
    if is_so {
        out.truncate(text);
        out.push_str("\n>\n");
    }
    is_so
}

/// Adds a part to a text, with an empty line before it.
fn put(out: &mut String, part: &str) {
    let last = out.trim_end().len();
    let ends = out.get(last..).unwrap_or("").matches('\n').count();
    if last > 0 {
        out.push_str("\n\n".get(ends.min(2)..).unwrap_or(""));
    }
    out.push_str(part);
}

mod extras;
#[cfg(test)]
mod tests;
