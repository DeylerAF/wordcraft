//! Lists and headings placed in the way of OpenDocument 1.0 and 1.1: a level has a space before its
//! label, a room for the label and a distance after it (`text:space-before`,
//! `text:min-label-width`, `text:min-label-distance`).
//!
//! The label starts after the space, the text after the room or, where the label is wider than it,
//! at the distance from the label; the other lines start after the room. So where the text of the
//! first line starts depends on each label: a tab stop of the paragraph has it. A paragraph's own
//! indents are added to those of its list.
//!
//! In the later way a level says what follows its label: a tab, a space or nothing. The shared
//! reader and writer (`craft-odf`) take it for a tab always, so it goes through them at the end of
//! the label ([`followed`]).

use std::collections::HashMap;
use std::sync::Arc;

use wordcraft_doc::Document;
use wordcraft_doc::numbering::{Level as DocLevel, LevelSuffix};
use wordcraft_doc::section::NumFormat;

use super::part::Attrs;

/// The levels of a list.
pub(super) const LEVELS: usize = 10;
/// The room, points, between a label that ends where its text starts and that text.
const LEAST_ROOM: f32 = 2.0;
/// How wide a digit is in the size of the letters, by what the name of a font has in it; and in
/// any other.
const DIGITS: [(&str, f32); 10] = [
    ("dejavu", 0.636),
    ("vera", 0.636),
    ("verdana", 0.636),
    ("tahoma", 0.546),
    ("mono", 0.6),
    ("courier", 0.6),
    ("sans", DIGIT),
    ("serif", 0.5),
    ("roman", 0.5),
    ("times", 0.5),
];
pub(super) const DIGIT: f32 = 0.556;

/// How wide a digit of the font `name` is.
pub(super) fn digit_of(name: &str) -> f32 {
    let name = name.to_ascii_lowercase();
    DIGITS.iter().find(|(part, _)| name.contains(part)).map_or(DIGIT, |(_, width)| *width)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Start,
    Center,
    End,
}

/// The spaces of a level placed the old way, points.
#[derive(Clone, Copy, Debug)]
struct Spaces {
    space: f32,
    room: f32,
    distance: f32,
    side: Side,
}

/// What stands at the end of a label's text for what follows it: a space, nothing, or a tab stop of
/// the level's own, its place in tenths of a point after [`STOPS`]. One letter, because the shared
/// reader keeps few of a long end.
const SPACE: char = '\u{F8E0}';
const NOTHING: char = '\u{F8E1}';
const STOPS: u32 = 0x10_0000;
const MAX_STOP: u32 = 15_840;

/// What follows a label, as the end of its text: `by`, and the tab stop of the level.
fn followed(by: LevelSuffix, tab: Option<f32>) -> Option<char> {
    match by {
        LevelSuffix::Tab => char::from_u32(STOPS + tab.filter(|at| at.is_finite()).map(|at| ((at * 10.0).round().max(0.0) as u32).min(MAX_STOP))?),
        LevelSuffix::Space => Some(SPACE),
        LevelSuffix::Nothing => Some(NOTHING),
    }
}

/// What [`followed`] says with `letter`.
fn follows(letter: char) -> Option<(LevelSuffix, Option<f32>)> {
    match letter {
        SPACE => Some((LevelSuffix::Space, None)),
        NOTHING => Some((LevelSuffix::Nothing, None)),
        _ => {
            let at = u32::from(letter).checked_sub(STOPS).filter(|at| *at <= MAX_STOP)?;
            Some((LevelSuffix::Tab, Some(at as f32 / 10.0)))
        }
    }
}

/// Takes what [`followed`] said out of the text of a label.
pub(super) fn take_followed(text: &mut String) -> Option<(LevelSuffix, Option<f32>)> {
    let said = text.chars().next_back().and_then(follows)?;
    text.pop();
    Some(said)
}

/// The end of the label of a level as its `style:list-level-label-alignment` says what follows it;
/// `None` where that is a tab to its indent.
pub(super) fn followed_as(attrs: &Attrs) -> Option<char> {
    let tab = attrs.length("text:list-tab-stop-position").filter(|at| (at - attrs.length("fo:margin-left").unwrap_or(0.0)).abs() >= 0.5);
    match attrs.get("text:label-followed-by").map(str::trim) {
        Some("space") => followed(LevelSuffix::Space, None),
        Some("nothing") => followed(LevelSuffix::Nothing, None),
        _ => followed(LevelSuffix::Tab, tab.filter(|at| *at > 0.0)),
    }
}

/// Runs `change` on every level of a document's lists.
fn each_level(doc: &mut Document, change: impl Fn(&mut DocLevel)) {
    let numbering = Arc::make_mut(&mut doc.numbering);
    numbering.abstracts.iter_mut().flat_map(|list| &mut list.levels).for_each(&change);
    numbering.nums.iter_mut().flat_map(|num| &mut num.level_overrides).for_each(|(_, level)| change(level));
}

/// Gives the levels of a document that was read what follows their labels.
pub(super) fn read(doc: &mut Document) {
    if doc.numbering.abstracts.iter().flat_map(|list| &list.levels).any(|level| level.text.chars().next_back().and_then(follows).is_some()) {
        each_level(doc, |level| {
            if let Some((suffix, tab)) = take_followed(&mut level.text) {
                (level.suffix, level.tab) = (suffix, tab);
            }
        });
    }
}

/// Has the levels of a document say what follows their labels in the text of these.
pub(super) fn mark(doc: &mut Document) {
    let says = |level: &DocLevel| level.suffix != LevelSuffix::Tab || level.tab.is_some_and(|at| at > 0.0 && (at - level.indent).abs() >= 0.5);
    each_level(doc, |level| {
        if says(level) && !matches!(level.format, NumFormat::Bullet | NumFormat::None) {
            level.text.extend(followed(level.suffix, level.tab));
        }
    });
}

/// Where a level has its text (`margin`), how far its label hangs left of it, and where the text
/// of the first line starts when that is not at the margin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) margin: f32,
    pub(super) hang: f32,
    pub(super) text: Option<f32>,
}

/// A list's or the outline's level.
#[derive(Clone, Debug)]
pub(super) struct Level {
    /// From 0.
    pub(super) at: usize,
    /// How many levels' numbers its label shows, 0 for none.
    pub(super) numbers: usize,
    format: NumFormat,
    around: (String, String),
    /// How wide its bullet is, in the size of its letters.
    bullet: Option<f32>,
    start: u32,
    spaces: Option<Spaces>,
    /// Its place in the file: placed the later way that of all its labels, else of its first one.
    pub(super) written: Option<Place>,
}

impl Level {
    pub(super) fn of(name: &str, attrs: &Attrs) -> Option<Level> {
        let at = attrs.get("text:level")?.trim().parse::<usize>().ok()?.checked_sub(1).filter(|l| *l < LEVELS)?;
        let bullet = !(name.ends_with("-number") || name == "text:outline-level-style");
        let format = attrs.get("style:num-format").map(str::trim).filter(|f| !bullet && !f.is_empty());
        let shown = attrs.get("text:display-levels").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, at + 1);
        let affix = |name: &str| attrs.get(name).unwrap_or_default().chars().take(64).collect::<String>();
        Some(Level {
            at,
            numbers: if format.is_some() { shown } else { 0 },
            format: match format {
                Some("a") => NumFormat::LowerLetter,
                Some("A") => NumFormat::UpperLetter,
                Some("i") => NumFormat::LowerRoman,
                Some("I") => NumFormat::UpperRoman,
                _ => NumFormat::Decimal,
            },
            around: (affix("style:num-prefix"), affix("style:num-suffix")),
            bullet: bullet.then(|| match attrs.get("text:bullet-char").and_then(|c| c.chars().next()) {
                Some('•' | '-' | '*' | '·') => 0.36,
                Some('–' | '▪' | '◦' | '\u{F0B7}' | '\u{F0A7}') => 0.48,
                _ => 0.6,
            }),
            start: attrs.get("text:start-value").and_then(|v| v.trim().parse().ok()).unwrap_or(1),
            spaces: None,
            written: None,
        })
    }

    /// Takes the spaces of the level's properties, unless they place it the later way or do not
    /// say. In letters of `size` points and digits `digit` wide a label that has no room to end at
    /// the right of it starts at the left.
    pub(super) fn properties(&mut self, properties: &Attrs, size: f32, digit: f32) {
        if properties.get("text:list-level-position-and-space-mode").map(str::trim) == Some("label-alignment") {
            return;
        }
        let of = |name: &str| properties.length(name);
        let (space, room, distance) = (of("text:space-before"), of("text:min-label-width"), of("text:min-label-distance"));
        if space.is_none() && room.is_none() && distance.is_none() {
            return;
        }
        let (space, room, distance) = (space.unwrap_or(0.0), room.unwrap_or(0.0).max(0.0), distance.unwrap_or(0.0).max(0.0));
        let side = match properties.get("fo:text-align").map(str::trim) {
            Some("end" | "right") if self.width(&[self.start; LEVELS], None, size, digit) + distance <= room => Side::End,
            Some("center") => Side::Center,
            _ => Side::Start,
        };
        self.spaces = Some(Spaces { space, room, distance, side });
    }

    /// Takes the place that its `style:list-level-label-alignment` gives it.
    pub(super) fn aligned(&mut self, attrs: &Attrs) {
        let of = |name: &str| attrs.length(name).unwrap_or(0.0);
        self.written = Some(Place { margin: of("fo:margin-left"), hang: -of("fo:text-indent"), text: None });
    }

    /// The end of its label's text.
    pub(super) fn end(&self) -> &str {
        &self.around.1
    }

    pub(super) fn is_placed(&self) -> bool {
        self.spaces.is_some()
    }

    pub(super) fn starts_at_the_left(&self) -> bool {
        self.spaces.is_some_and(|s| s.side == Side::Start)
    }

    /// About how wide its label is with the numbers `values` of the levels, in letters of `size`
    /// points. The numbers of the levels above are as `list` writes them.
    fn width(&self, values: &[u32; LEVELS], list: Option<&Levels>, size: f32, digit: f32) -> f32 {
        if let Some(bullet) = self.bullet {
            return bullet * size;
        }
        let of = |text: &str| -> f32 { text.chars().map(letter).sum() };
        let first = (self.at + 1).saturating_sub(self.numbers);
        let numbers = (first..=self.at).filter(|_| self.numbers > 0).map(|at| {
            let format = list.and_then(|l| l.get(at)?.as_ref()).map_or(self.format, |l| l.format);
            of(&format.format(values.get(at).copied().unwrap_or(1).clamp(1, 32_767)))
        });
        let numbers: f32 = numbers.sum();
        let dots = self.numbers.saturating_sub(1) as f32 * letter('.');
        (of(&self.around.0) + numbers + dots + of(&self.around.1)) * digit * size
    }

    /// Where its label and text go with the numbers `values`; `None` when it is not placed the old
    /// way.
    pub(super) fn place(&self, values: &[u32; LEVELS], list: Option<&Levels>, size: f32, digit: f32) -> Option<Place> {
        let Spaces { space, room, distance, side } = self.spaces?;
        let margin = space + room;
        Some(match side {
            Side::End => Place { margin, hang: distance.max(LEAST_ROOM), text: None },
            Side::Center => Place { margin, hang: room / 2.0, text: None },
            Side::Start => {
                let wide = self.width(values, list, size, digit) + distance;
                Place { margin, hang: room, text: (wide > room).then_some(space + wide.max(1.0)) }
            }
        })
    }

    /// The place of its first label.
    pub(super) fn first_place(&self, size: f32, digit: f32) -> Option<Place> {
        self.place(&[self.start; LEVELS], None, size, digit)
    }

    /// How far in a heading without a number starts.
    pub(super) fn unnumbered_indent(&self, size: f32, digit: f32) -> f32 {
        let Some(Spaces { space, room, distance, .. }) = self.spaces else { return 0.0 };
        let bare = self.around.0.is_empty() && self.around.1.is_empty();
        space + if bare { 0.0 } else { (self.width(&[1; LEVELS], None, size, digit) + distance).max(room) }
    }
}

/// The levels of a list.
pub(super) type Levels = [Option<Level>; LEVELS];

/// About how wide a letter of a label is, in digits.
fn letter(c: char) -> f32 {
    match c {
        '.' | ',' | ':' | ';' | ' ' | '\'' | 'i' | 'j' | 'l' => 0.5,
        '(' | ')' | '[' | ']' | '-' | 'f' | 'r' | 't' | 'I' => 0.65,
        'm' => 1.55,
        'w' => 1.35,
        'M' | 'W' => 1.7,
        c if c.is_uppercase() => 1.35,
        _ => 1.0,
    }
}

/// A list of the text that is open.
#[derive(Debug)]
struct Open {
    /// Its style, empty where it names none.
    style: String,
    /// The value its numbering was given, and how many items came since.
    base: Option<u32>,
    items: Option<u32>,
    /// Is the label of an item still to come?
    label: bool,
}

/// The lists around the text being read, and what they have counted.
#[derive(Default)]
pub(super) struct Counting {
    /// `None` for what is a text of its own: a table, a box, a note.
    open: Vec<Option<Open>>,
    /// Where the lists of a style and depth that ended were.
    last: HashMap<(String, usize), (Option<u32>, Option<u32>)>,
    headings: [u32; LEVELS],
}

/// Where a paragraph is: the style of its list (empty for the outline, and where it names none),
/// its level, its numbers so far, and whether it has the label.
pub(super) struct Item {
    pub(super) list: String,
    pub(super) level: usize,
    pub(super) label: bool,
    counted: [(Option<u32>, u32); LEVELS],
}

impl Item {
    /// The numbers of the levels of the list `levels`.
    pub(super) fn values(&self, levels: &Levels) -> [u32; LEVELS] {
        let mut out = [1; LEVELS];
        for ((out, (base, items)), level) in out.iter_mut().zip(&self.counted).zip(levels) {
            let start = base.or(level.as_ref().map(|l| l.start)).unwrap_or(1);
            *out = start.saturating_add(*items);
        }
        out
    }
}

impl Counting {
    pub(super) fn own_text(&mut self) {
        self.open.push(None);
    }

    pub(super) fn end(&mut self) {
        let Some(Some(list)) = self.open.pop() else { return };
        let depth = self.depth();
        if self.last.len() < 20_000 {
            self.last.insert((list.style, depth), (list.base, list.items));
        }
    }

    /// How many lists are open in the text being read.
    fn depth(&self) -> usize {
        self.open.iter().rev().take_while(|l| l.is_some()).count()
    }

    pub(super) fn list(&mut self, attrs: &Attrs) {
        let around = self.open.last().and_then(Option::as_ref).map(|l| l.style.clone());
        let style = attrs.owned("text:style-name").or(around).unwrap_or_default();
        let goes_on = attrs.get("text:continue-numbering") == Some("true") || attrs.get("text:continue-list").is_some();
        let before = if goes_on { self.last.get(&(style.clone(), self.depth())).copied() } else { None };
        let (base, items) = before.unwrap_or_default();
        self.open.push(Some(Open { style, base, items, label: false }));
    }

    pub(super) fn item(&mut self, attrs: &Attrs) {
        let Some(Some(list)) = self.open.last_mut() else { return };
        list.label = true;
        match attrs.get("text:start-value").and_then(|v| v.trim().parse().ok()) {
            Some(value) => (list.base, list.items) = (Some(value), Some(0)),
            None => list.items = Some(list.items.map_or(0, |n| n.saturating_add(1))),
        }
    }

    /// Where the paragraph that starts is, when it is in a list; its item has had its label then.
    pub(super) fn paragraph(&mut self) -> Option<Item> {
        let level = self.depth().checked_sub(1)?;
        let mut counted = [(None, 0); LEVELS];
        let lists = self.open.iter().skip(self.open.len() - level - 1).flatten();
        for (slot, list) in counted.iter_mut().zip(lists) {
            *slot = (list.base, list.items.unwrap_or(0));
        }
        let list = self.open.last_mut()?.as_mut()?;
        let label = std::mem::take(&mut list.label);
        Some(Item { list: list.style.clone(), level, label, counted })
    }

    /// Where a heading of the level `level` is in the outline.
    pub(super) fn heading(&mut self, level: usize, attrs: &Attrs) -> Option<Item> {
        if level >= LEVELS {
            return None;
        }
        let label = attrs.get("text:is-list-header") != Some("true");
        if label {
            let value = attrs.get("text:start-value").and_then(|v| v.trim().parse::<u32>().ok());
            for (at, count) in self.headings.iter_mut().enumerate().skip(level) {
                *count = if at > level { 0 } else { value.unwrap_or_else(|| count.saturating_add(1)) };
            }
        }
        Some(Item { list: String::new(), level, label, counted: self.headings.map(|n| (None, n.saturating_sub(1))) })
    }
}
