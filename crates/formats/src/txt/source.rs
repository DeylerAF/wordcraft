//! The text file a document was read from: how it writes its letters and which lines it has, for a save to
//! leave what nobody changed as it was.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use encoding_rs::Encoding;
use wordcraft_doc::Document;

use super::{LINE_END, UTF32_BE_BOM, UTF32_LE_BOM, decode, said, utf32};

/// How a text file writes its letters: with a byte order mark or not, in units of some size or in a code
/// page.
#[derive(Clone, Copy)]
pub(super) struct Letters {
    pub marked: bool,
    pub units: Units,
}

#[derive(Clone, Copy)]
pub(super) enum Units {
    Utf8,
    Utf16 { little: bool },
    Utf32 { little: bool },
    Page(&'static Encoding),
}

/// The marks are tried in this order: that of UTF-32 begins with that of UTF-16.
const WIDE: [Units; 4] =
    [Units::Utf32 { little: true }, Units::Utf32 { little: false }, Units::Utf16 { little: true }, Units::Utf16 { little: false }];

impl Letters {
    /// What every program reads right.
    const PLAIN: Letters = Letters { marked: true, units: Units::Utf8 };

    /// Those of a file with these bytes, of which the reader made `text`.
    fn of(bytes: &[u8], text: &str) -> Option<Letters> {
        let page = || Encoding::for_label(craft_mime::detect::legacy_label(bytes).as_bytes()).map(Units::Page);
        let marked = WIDE.into_iter().chain([Units::Utf8]).map(|units| Letters { marked: true, units });
        let bare = std::iter::once(Units::Utf8).chain(std::iter::once_with(page).flatten()).chain(WIDE);
        let mut ways = marked.chain(bare.map(|units| Letters { marked: false, units }));
        ways.find(|letters| letters.read(bytes).is_some_and(|read| read == text))
    }

    pub fn mark(self) -> &'static [u8] {
        match self.units {
            _ if !self.marked => &[],
            Units::Utf8 => &[0xEF, 0xBB, 0xBF],
            Units::Utf16 { little: true } => &[0xFF, 0xFE],
            Units::Utf16 { little: false } => &[0xFE, 0xFF],
            Units::Utf32 { little: true } => UTF32_LE_BOM,
            Units::Utf32 { little: false } => UTF32_BE_BOM,
            Units::Page(_) => &[],
        }
    }

    /// The text of a file with these bytes; none without their mark.
    fn read(self, bytes: &[u8]) -> Option<String> {
        let bytes = bytes.strip_prefix(self.mark())?;
        Some(match self.units {
            Units::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Units::Utf16 { little } => {
                let unit = |unit: &[u8; 2]| if little { u16::from_le_bytes(*unit) } else { u16::from_be_bytes(*unit) };
                String::from_utf16_lossy(&bytes.as_chunks::<2>().0.iter().map(unit).collect::<Vec<_>>())
            }
            Units::Utf32 { little } => utf32(bytes, little),
            Units::Page(page) => page.decode_without_bom_handling(bytes).0.into_owned(),
        })
    }

    /// `text` in them, without the mark; none when they lack one of its letters.
    pub fn write(self, text: &str) -> Option<Vec<u8>> {
        Some(match self.units {
            Units::Utf8 => text.into(),
            Units::Utf16 { little } => text.encode_utf16().flat_map(|unit| if little { unit.to_le_bytes() } else { unit.to_be_bytes() }).collect(),
            Units::Utf32 { little } => {
                text.chars().map(u32::from).flat_map(|unit| if little { unit.to_le_bytes() } else { unit.to_be_bytes() }).collect()
            }
            Units::Page(page) => match page.encode(text) {
                (bytes, _, false) => bytes.into_owned(),
                _ => return None,
            },
        })
    }

    /// The bytes of each line of a file, without those of its end.
    fn lines(self, bytes: &[u8]) -> Vec<&[u8]> {
        let ends = ["\r\n", "\n", "\r"].map(|end| self.write(end).unwrap_or_default());
        let unit = match self.units {
            Units::Utf8 | Units::Page(_) => 1,
            Units::Utf16 { .. } => 2,
            Units::Utf32 { .. } => 4,
        };
        let mut lines = Vec::new();
        let (mut line, mut at) = (bytes.strip_prefix(self.mark()).unwrap_or(bytes), 0);
        while let Some(rest) = line.get(at..).filter(|rest| !rest.is_empty()) {
            match ends.iter().find_map(|end| rest.strip_prefix(end.as_slice())) {
                Some(after) => {
                    lines.extend(line.get(..at));
                    (line, at) = (after, 0);
                }
                None => at += unit,
            }
        }
        lines.push(line);
        lines
    }
}

/// The lines of a text and what ends each: nothing after the last one.
pub(super) fn lines_of(text: &str) -> impl Iterator<Item = (&str, &'static str)> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let ends = text.find(['\r', '\n']).and_then(|at| {
            let (line, after) = text.split_at(at);
            ["\r\n", "\n", "\r"].into_iter().find_map(|end| Some((line, end, after.strip_prefix(end)?)))
        });
        let (line, end, after) = ends.map_or((text, "", None), |(line, end, after)| (line, end, Some(after)));
        rest = after;
        Some((line, end))
    })
}

/// The text file a document was read from.
pub(super) struct Source<'a> {
    bytes: &'a [u8],
    text: String,
    letters: Letters,
    /// What ends most of its lines.
    end: &'static str,
}

impl<'a> Source<'a> {
    /// The one `doc` was read from, when it was of this format.
    pub fn of(doc: &'a Document, format: &str) -> Option<Source<'a>> {
        let bytes = doc.kept.of(format)?.file.as_deref()?;
        let text = decode(bytes);
        let letters = Letters::of(bytes, &text).unwrap_or(Letters::PLAIN);
        let count = |of: &str| lines_of(&text).filter(|(_, end)| *end == of).count();
        let end = ["\r\n", "\n", "\r"].into_iter().map(|end| (count(end), end)).max_by_key(|(count, _)| *count);
        let end = end.filter(|(count, _)| *count > 0).map_or(LINE_END, |(_, end)| end);
        Some(Source { bytes, text, letters, end })
    }

    /// `text`, with `\n` between its lines, written as the file is.
    pub fn with_text(&self, text: &str) -> Vec<u8> {
        let text = text.replace('\n', self.end);
        let bytes = self.letters.write(&text).map(|bytes| [self.letters.mark(), &bytes].concat());
        read_again(bytes, &text)
    }

    /// The file with the lines `now` and `after` at the end, with `\n` where a line ends inside one of them. A
    /// line of the file that says the same stays as it is, one that was changed keeps its end, and a new one
    /// ends as the one before it and has its breaks as that one.
    pub fn with_lines(&self, now: &[Cow<str>], after: &str) -> Vec<u8> {
        let lines: Vec<_> = lines_of(&self.text).collect();
        let was: Vec<_> = lines.iter().map(|(line, _)| said(line)).collect();
        if after.is_empty() && was == now {
            return self.bytes.into();
        }
        let raw = Some(self.letters.lines(self.bytes)).filter(|raw| raw.len() == lines.len()).unwrap_or_default();
        let mut text = String::with_capacity(self.text.len());
        let mut bytes = Some(self.letters.mark().to_vec());
        let mut put = |says: &str, own: Option<&[u8]>| {
            text.push_str(says);
            let own = own.map(Cow::from).or_else(|| self.letters.write(says).map(Cow::from));
            match (&mut bytes, own) {
                (Some(bytes), Some(own)) => bytes.extend_from_slice(&own),
                _ => bytes = None,
            }
        };
        let mut end = self.end;
        // The breaks inside a line that had them as vertical tabs stay so.
        let mut tabbed = false;
        for (at, (line, place)) in now.iter().zip(places(&was, now)).enumerate() {
            if at > 0 {
                put(end, None);
            }
            let own = place.line().and_then(|line| lines.get(line));
            end = own.map(|(_, end)| *end).filter(|end| !end.is_empty()).unwrap_or(end);
            tabbed = own.map_or(tabbed, |(own, _)| own.contains('\u{000B}'));
            match (place, own) {
                (Place::Same(at), Some((line, _))) => put(line, raw.get(at).copied()),
                _ => put(&line.replace('\n', if tabbed { "\u{000B}" } else { end }), None),
            }
        }
        put(&after.replace('\n', end), None);
        read_again(bytes, &text)
    }
}

/// `bytes` when a reader makes `text` of them, else the text in the letters that every program reads right: a
/// code page writes some of the letters it lacks as others, and a file that does not say its encoding may look
/// like one in another after a change.
fn read_again(bytes: Option<Vec<u8>>, text: &str) -> Vec<u8> {
    bytes.filter(|bytes| decode(bytes) == text).unwrap_or_else(|| [Letters::PLAIN.mark(), text.as_bytes()].concat())
}

/// What a line of a document is to the file it was read from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// This line of the file, which says the same.
    Same(usize),
    /// Another in the place of this one.
    Instead(usize),
    New,
}

impl Place {
    fn line(self) -> Option<usize> {
        match self {
            Place::Same(line) | Place::Instead(line) => Some(line),
            Place::New => None,
        }
    }
}

/// What each line of `now` is to those of the file, `was`.
fn places(was: &[Cow<str>], now: &[Cow<str>]) -> Vec<Place> {
    // The lines that say the same have the same number.
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut numbered = Vec::with_capacity(was.len() + now.len());
    for line in was.iter().chain(now) {
        let next = numbers.len();
        numbered.push(*numbers.entry(line).or_insert(next));
    }
    let (was, now) = numbered.split_at(was.len());
    let stay = stay(was, now);
    let mut places = vec![Place::New; now.len()];
    let mut free = vec![true; was.len()];
    for (line, at) in &stay {
        (places[*at], free[*line]) = (Place::Same(*line), false);
    }
    // A line that was moved is one of those that did not stay.
    let mut moved: HashMap<usize, VecDeque<usize>> = HashMap::new();
    for (line, says) in was.iter().enumerate().filter(|(line, _)| free[*line]) {
        moved.entry(*says).or_default().push_back(line);
    }
    for (place, says) in places.iter_mut().zip(now).filter(|(place, _)| **place == Place::New) {
        if let Some(line) = moved.get_mut(says).and_then(VecDeque::pop_front) {
            (*place, free[line]) = (Place::Same(line), false);
        }
    }
    // The changed ones take the places of those that are gone between the same two lines.
    let mut from = (0, 0);
    for (line, at) in stay.into_iter().chain([(was.len(), now.len())]) {
        let gone = (from.0..line).filter(|line| free[*line]);
        for (place, line) in places[from.1..at].iter_mut().filter(|place| **place == Place::New).zip(gone) {
            *place = Place::Instead(line);
        }
        from = (line + 1, at + 1);
    }
    places
}

/// The lines of `was` that are in `now` in the same order, each with its place there: the first ones and the
/// last ones that are the same, and between them those that both have once, which part the rest in pieces to
/// look at in the same way.
fn stay(was: &[usize], now: &[usize]) -> Vec<(usize, usize)> {
    let mut stay = Vec::new();
    let mut pieces = vec![(0..was.len(), 0..now.len())];
    // The most that a file made to be parted without end may take. The lines not looked at are found by what
    // they say.
    let mut work = (was.len() + now.len()).saturating_mul(64);
    while let Some((mut a, mut b)) = pieces.pop() {
        while !a.is_empty() && !b.is_empty() && was[a.start] == now[b.start] {
            stay.push((a.start, b.start));
            (a.start, b.start) = (a.start + 1, b.start + 1);
        }
        while !a.is_empty() && !b.is_empty() && was[a.end - 1] == now[b.end - 1] {
            (a.end, b.end) = (a.end - 1, b.end - 1);
            stay.push((a.end, b.end));
        }
        let size = a.len() + b.len();
        if a.is_empty() || b.is_empty() || work < size {
            continue;
        }
        work -= size;
        let (line_of, place_of) = (once(was, a.clone()), once(now, b.clone()));
        let both = |at: usize| Some(((*line_of.get(&now[at])?)?, (*place_of.get(&now[at])?)?));
        let anchors = rising(&b.clone().filter_map(both).collect::<Vec<_>>());
        if !anchors.is_empty() {
            for (line, at) in anchors.iter().copied().chain([(a.end, b.end)]) {
                pieces.push((a.start..line, b.start..at));
                (a.start, b.start) = (line + 1, at + 1);
            }
            stay.extend(anchors);
        }
    }
    stay.sort_unstable();
    stay
}

/// Where each number in `range` of `all` is, or none when it is there more than once.
fn once(all: &[usize], range: Range<usize>) -> HashMap<usize, Option<usize>> {
    let mut once = HashMap::new();
    for at in range {
        once.entry(all[at]).and_modify(|at| *at = None).or_insert(Some(at));
    }
    once
}

/// The most of these pairs whose first numbers grow as the second ones do.
fn rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // The lowest pair that ends a row of each length, and the one before each pair in its row.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = Vec::with_capacity(pairs.len());
    for (at, (line, _)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].0 < *line);
        before.push(length.checked_sub(1).map(|last| ends[last]));
        match ends.get_mut(length) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut row: Vec<_> = std::iter::successors(ends.last().copied(), |at| before[*at]).map(|at| pairs[at]).collect();
    row.reverse();
    row
}

#[cfg(test)]
mod tests;
