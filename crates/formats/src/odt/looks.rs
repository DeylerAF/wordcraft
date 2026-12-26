//! What a paragraph style says that the shared reader and writer (`craft-odf`) pass over.
//!
//! They carry the letters and the spacing of every style, but no page break, and of the styles of
//! headings, titles and quotations neither lines nor background: a report whose chapters start on
//! a page of their own because "Heading 1" says so ran on without a break, opened or saved. Here
//! the document's styles get what the file's say ([`read`]), and the file's what the document's do
//! ([`write`]).
//!
//! Three things of a named style have no place in a style of Word: a break after the paragraph, a
//! break before it to the next column and a drop cap. Its paragraphs get them themselves
//! ([`Says`], used by [`super::settle`]). A paragraph that takes a page break of its style away
//! says so in both kinds of file, but not in the shared model: a tab stop far beyond any paper
//! ([`MARK`]) carries it through. So do two of other kinds how many letters a drop cap has
//! ([`letters_mark`]): there it is always one.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use craft_odf::units::{border, length_pt, rgb};
use craft_odf::{Limits, NAMESPACES, Package};
use craft_xml::{Canonical, El, Event, Options, esc_attr};
use wordcraft_doc::numbering::LevelSuffix;
use wordcraft_doc::props::{Border, BorderStyle, Borders, DropCapLetter, ParaProps, Rgb, TabAlign, TabLeader, TabStop};
use wordcraft_doc::styles::{Style, StyleKind, StyleSheet};
use wordcraft_doc::{Block, Document, Paragraph};

use super::bands::SIDES;
use super::part::{Attrs, Part, rebuilt};
use super::places::Places;

/// The styles that a document has under other names: the file's name, and the document's.
const KINDS: [(&str, &str); 9] = [
    ("Heading_20_1", "Heading1"),
    ("Heading_20_2", "Heading2"),
    ("Heading_20_3", "Heading3"),
    ("Heading_20_4", "Heading4"),
    ("Heading_20_5", "Heading5"),
    ("Heading_20_6", "Heading6"),
    ("Title", "Title"),
    ("Quotations", "Quote"),
    ("Preformatted_20_Text", "Code"),
];
/// The tab stop, points, of a paragraph that does not start a page though its style does, and the
/// least of the ones taken for it: an indent may have been added to it on the way.
pub(super) const MARK: f32 = 1500.0;
const MARKS_FROM: f32 = 1200.0;
/// How far the second of the tab stops that count the letters of a drop cap is behind the first, and
/// the most letters that it counts.
const COUNTS_FROM: f32 = 10.0;
const MAX_LETTERS: u8 = 32;
/// The room, points, that keeps the lines of a style away from a paragraph without any.
pub(super) const NO_LINES: &str = "0.01pt";
/// The most styles looked at, the most a style comes from, and the most tab stops of one.
const MAX_STYLES: usize = 20_000;
const MAX_PARENTS: usize = 32;
const MAX_TABS: usize = 64;
/// How deep the tables of a document are looked into.
const MAX_DEPTH: usize = 32;

/// Where a paragraph starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Start {
    /// Where the one before it ends.
    Below,
    Page,
    Column,
}

impl Start {
    fn of(value: &str) -> Start {
        match value.trim() {
            "page" | "even-page" | "odd-page" => Start::Page,
            "column" => Start::Column,
            _ => Start::Below,
        }
    }
}

/// What a paragraph style of the file says of what is in this module.
#[derive(Clone, Debug, Default)]
pub(super) struct Says {
    pub(super) start: Option<Start>,
    /// Does what follows it start a page?
    pub(super) page_after: Option<bool>,
    /// Its drop cap as an element, empty where it has none, and how many letters that is of
    /// ([`letters_mark`]).
    pub(super) drop_cap: Option<(String, u8)>,
    /// Has it lines on any side?
    pub(super) lines: Option<bool>,
    /// The start tag of its own tab stops.
    pub(super) stops: Option<Range<usize>>,
}

impl Says {
    pub(super) fn properties(&mut self, attrs: &Attrs) {
        self.start = attrs.get("fo:break-before").map(Start::of);
        self.page_after = attrs.get("fo:break-after").map(|v| Start::of(v) == Start::Page);
        let mut lines = attrs.0.iter().filter(|(name, _)| is_border(name)).map(|(_, v)| !border(v).is_none()).peekable();
        self.lines = lines.peek().is_some().then(|| lines.any(|seen| seen));
    }

    pub(super) fn set_drop_cap(&mut self, attrs: &Attrs) {
        let lines = attrs.get("style:lines").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(1);
        let stated: String = attrs.0.iter().map(|(name, value)| format!(" {name}=\"{}\"", esc_attr(value))).collect();
        let letters = match attrs.get("style:length").map(str::trim) {
            Some("word") => 0,
            length => length.and_then(|v| v.parse::<u32>().ok()).map_or(1, |n| n.clamp(1, u32::from(MAX_LETTERS)) as u8),
        };
        self.drop_cap = Some(if lines > 1 { (format!("<style:drop-cap{stated}/>"), letters) } else { Default::default() });
    }

    /// Does it say something that only a paragraph can in the document?
    pub(super) fn is_for_paragraphs(&self) -> bool {
        self.start == Some(Start::Column) || self.page_after == Some(true) || self.drop_cap.as_ref().is_some_and(|(d, _)| !d.is_empty())
    }
}

fn is_border(name: &str) -> bool {
    matches!(name, "fo:border" | "fo:border-top" | "fo:border-bottom" | "fo:border-left" | "fo:border-right")
}

/// The width of a double line is that of its two lines and the gap together in an OpenDocument
/// file, and that of each of the three in Word's and in the document: a border with that width
/// made `by` times as large, `None` for any that is not double.
pub(super) fn scaled(line: &str, by: f64) -> Option<String> {
    line.split_whitespace().find(|t| *t == "double")?;
    let width = border(line).width?;
    let is_width = |t: &str| length_pt(t).is_some() || matches!(t, "thin" | "medium" | "thick");
    let words = line.split_whitespace().map(|t| if is_width(t) { format!("{:.3}pt", width * by) } else { t.to_string() });
    Some(words.collect::<Vec<_>>().join(" "))
}

/// The same for the lines of the element `name` at `at`: a paragraph's, a cell's, a page's or
/// those around letters. That of a frame is a single one in the document and stays as wide as it is.
pub(super) fn scale_double_lines(name: &str, part: &mut Part, attrs: &Attrs, at: &Range<usize>, by: f64) {
    if !matches!(name, "style:paragraph-properties" | "style:text-properties" | "style:table-cell-properties" | "style:page-layout-properties") {
        return;
    }
    for (name, value) in attrs.0.iter().filter(|(name, _)| is_border(&name.replace("loext:", "fo:"))) {
        if let Some(value) = scaled(value, by) {
            part.set_attr(at, name, &value);
        }
    }
}

/// Gives the styles of a document that was read what the file's styles say. `root` is the file's
/// `styles.xml`.
pub(super) fn read(doc: &mut Document, root: &El) {
    let Some(list) = root.child("office:styles") else { return };
    let paragraph = |s: &&El| s.attr("style:family") == Some("paragraph");
    let styles: Vec<(&str, &El)> =
        list.children("style:style").filter(paragraph).filter_map(|s| Some((s.attr("style:name")?, s))).take(MAX_STYLES).collect();
    let by_name: HashMap<&str, &El> = styles.iter().copied().collect();
    let from_indent = doc.settings.odf.as_ref().is_some_and(|odf| odf.tabs_from_indent);
    let sheet = Arc::make_mut(&mut doc.styles);
    for (name, style) in &styles {
        let shown = style.attr("style:display-name").map_or_else(|| name.replace("_20_", " "), str::to_string);
        if let Some((canonical, id)) = kind_of(name, &shown) {
            // the style named so goes before one that is only shown so
            if (*name == canonical || !by_name.contains_key(canonical))
                && let Some(st) = sheet.get_mut(id)
            {
                read_properties(&chain_of(style, &by_name), true, from_indent, &mut st.para);
            }
        } else if let Some(st) = sheet.styles.iter_mut().find(|st| st.kind == StyleKind::Paragraph && !st.builtin && st.name == shown) {
            read_properties(style.child("style:paragraph-properties").as_slice(), false, from_indent, &mut st.para);
        }
    }
}

/// The style of a document that the file's style `name`, shown as `shown`, is.
fn kind_of(name: &str, shown: &str) -> Option<(&'static str, &'static str)> {
    let plain = |n: &str| n.replace("_20_", " ").to_ascii_lowercase();
    let (name, shown) = (plain(name), plain(shown));
    KINDS.into_iter().find(|(file, _)| plain(file) == name || plain(file) == shown)
}

/// The paragraph properties of a style and the ones it comes from, the nearest first; `Standard`
/// is what every paragraph of the document has and is left out.
fn chain_of<'a>(style: &'a El, by_name: &HashMap<&str, &'a El>) -> Vec<&'a El> {
    let (mut out, mut at) = (Vec::new(), Some(style));
    for _ in 0..MAX_PARENTS {
        let Some(style) = at.filter(|s| s.attr("style:name") != Some("Standard")) else { break };
        out.extend(style.child("style:paragraph-properties"));
        at = style.attr("style:parent-style-name").and_then(|p| by_name.get(p)).copied();
    }
    out
}

/// What the properties in `chain` say, the nearest first: of a `kind`'s style everything the shared
/// reader passes over, of any other what it does for those too.
fn read_properties(chain: &[&El], kind: bool, from_indent: bool, to: &mut ParaProps) {
    let nearest = |name: &str| chain.iter().find_map(|pp| pp.attr(name)).map(str::trim);
    if let Some(start) = nearest("fo:break-before").map(Start::of) {
        to.page_break_before = Some(start == Start::Page);
    }
    match nearest("fo:keep-together") {
        Some(keep) => to.keep_lines = Some(keep == "always"),
        // of a kind the document has a look of its own, which is not the file's
        None if kind => to.keep_lines = to.keep_lines.map(|_| false),
        None => {}
    }
    // the room it leaves out between two paragraphs of its own is one thing with the room above and below: a style
    // that names one of them has what its parent says of the others no more
    let spaced = chain
        .iter()
        .find(|pp| ["style:contextual-spacing", "fo:margin-top", "fo:margin-bottom", "fo:margin"].iter().any(|name| pp.attr(name).is_some()));
    match spaced.map(|pp| pp.attr("style:contextual-spacing").is_some()) {
        Some(true) => {}
        Some(false) if nearest("style:contextual-spacing") == Some("true") => to.contextual_spacing = Some(false),
        // nor is that of the look a kind has in the document
        None if !kind => {}
        _ => to.contextual_spacing = to.contextual_spacing.map(|_| false),
    }
    let lines = |name: &str| nearest(name).and_then(|v| v.parse::<u32>().ok());
    if let (Some(alone), _) | (None, Some(alone)) = (lines("fo:widows"), lines("fo:orphans")) {
        to.widow_control = Some(alone > 0 || lines("fo:orphans").is_some_and(|v| v > 0));
    }
    if !kind {
        return;
    }
    let bordered = |pp: &&&El| SIDES.iter().any(|side| side_of(pp, "fo:border", side).or_else(|| side_of(pp, "fo:padding", side)).is_some());
    if let Some(borders) = chain.iter().find(bordered).map(|pp| borders_of(pp)).filter(Borders::takes_room) {
        to.borders = Some(borders);
    }
    if let Some(color) = nearest("fo:background-color").and_then(rgb) {
        to.shading = Some(Rgb((color >> 16) as u8, (color >> 8) as u8, color as u8));
    }
    match nearest("style:writing-mode") {
        Some("rl-tb" | "rl" | "tb-rl") => to.bidi = Some(true),
        Some("lr-tb" | "lr" | "tb-lr") => to.bidi = None,
        _ => {}
    }
    if let Some(stops) = chain.iter().find_map(|pp| pp.child("style:tab-stops")) {
        let indent = if from_indent { to.indent_left.unwrap_or(0.0) } else { 0.0 };
        let tabs: Vec<TabStop> = stops.children("style:tab-stop").filter_map(|t| tab_of(t, indent)).take(MAX_TABS).collect();
        to.tabs = Some(tabs).filter(|t| !t.is_empty());
    }
}

fn side_of<'a>(pp: &'a El, name: &str, side: &str) -> Option<&'a str> {
    pp.attr(&format!("{name}-{side}")).or_else(|| pp.attr(name))
}

fn borders_of(pp: &El) -> Borders {
    let side = |side: &str| {
        let line = side_of(pp, "fo:border", side).map(border).filter(|b| !b.is_none());
        let space = side_of(pp, "fo:padding", side).and_then(length_pt).unwrap_or(0.0) as f32;
        let Some(line) = line else { return Some(Border { style: BorderStyle::None, width: 0.0, color: None, space }) };
        let style = match line.style.as_str() {
            "double" => BorderStyle::Double,
            "dotted" => BorderStyle::Dotted,
            "dashed" | "fine-dashed" => BorderStyle::Dashed,
            "dot-dash" | "dash-dot" | "dot-dot-dash" | "dash-dot-dot" => BorderStyle::DotDash,
            "wave" => BorderStyle::Wave,
            _ => BorderStyle::Single,
        };
        let color = line.color.map(|c| Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
        Some(Border { style, width: line.width.unwrap_or(0.75).clamp(0.05, 12.0) as f32, color, space: space.clamp(0.0, 31.0) })
    };
    Borders { top: side("top"), bottom: side("bottom"), left: side("left"), right: side("right"), ..Borders::default() }
}

/// A `style:tab-stop`, `indent` added to its place.
fn tab_of(stop: &El, indent: f32) -> Option<TabStop> {
    let pos = stop.attr("style:position").and_then(length_pt)? as f32 + indent;
    let align = match stop.attr("style:type").map(str::trim) {
        Some("center") => TabAlign::Center,
        Some("right") => TabAlign::Right,
        Some("char") => TabAlign::Decimal,
        _ => TabAlign::Left,
    };
    let drawn = stop.attr("style:leader-style").map_or("none", str::trim);
    let leader = match (drawn, stop.attr("style:leader-text").and_then(|t| t.chars().next())) {
        ("none", _) => TabLeader::None,
        (_, Some('.')) => TabLeader::Dot,
        (_, Some('-')) => TabLeader::Hyphen,
        (_, Some('_')) => TabLeader::Underscore,
        (_, Some('·')) => TabLeader::MiddleDot,
        ("dotted", _) => TabLeader::Dot,
        ("dash" | "long-dash", _) => TabLeader::Hyphen,
        _ => TabLeader::Underscore,
    };
    (pos.is_finite() && pos.abs() < MARKS_FROM).then_some(TabStop { pos, align, leader })
}

fn is_mark(stop: &TabStop) -> bool {
    stop.pos > MARKS_FROM
}

/// The tab stops that say how many letters a drop cap has, 0 for its first word: one in the middle of
/// its text and one at its end, as far behind it as they are many. Of one letter there is nothing to say.
pub(super) fn letters_mark(letters: u8) -> Option<[TabStop; 2]> {
    let stop = |align, pos| TabStop { pos, align, leader: TabLeader::None };
    (letters != 1).then(|| [stop(TabAlign::Center, MARK), stop(TabAlign::Right, MARK + COUNTS_FROM + f32::from(letters))])
}

/// What the tab stops at `marks`, each with its kind, say of the letters of a drop cap.
fn letters_marked(marks: impl Iterator<Item = (TabAlign, f32)>) -> Option<u8> {
    let (mut from, mut to) = (None, None);
    for (align, pos) in marks.filter(|(_, pos)| *pos > MARKS_FROM) {
        match align {
            TabAlign::Center => from = Some(pos),
            TabAlign::Right => to = Some(pos),
            _ => {}
        }
    }
    let letters = (to? - from? - COUNTS_FROM).round();
    (0.0..=f32::from(MAX_LETTERS)).contains(&letters).then_some(letters as u8)
}

/// Runs `change` on the paragraphs of a document, in its tables, headers, notes and boxes too, that
/// are `wanted`: only what holds one is copied to be changed.
fn change_paragraphs(doc: &mut Document, wanted: &dyn Fn(&Paragraph) -> bool, change: &dyn Fn(&mut Paragraph)) {
    fn holds(block: &Block, wanted: &dyn Fn(&Paragraph) -> bool, depth: usize) -> bool {
        match block {
            Block::Para(p) => wanted(p),
            Block::Table(t) => depth < MAX_DEPTH && t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|b| holds(b, wanted, depth + 1)),
        }
    }
    fn walk(blocks: &mut [Arc<Block>], wanted: &dyn Fn(&Paragraph) -> bool, change: &dyn Fn(&mut Paragraph), depth: usize) {
        for block in blocks {
            if !holds(block, wanted, depth) {
                continue;
            }
            match Arc::make_mut(block) {
                Block::Para(p) => change(p),
                Block::Table(t) => {
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        walk(&mut cell.blocks, wanted, change, depth + 1);
                    }
                }
            }
        }
    }
    walk(&mut doc.body, wanted, change, 0);
    for part in doc.parts.values_mut() {
        walk(&mut part.blocks, wanted, change, 0);
    }
}

/// Takes the [`MARK`]s of a document that was read out of it.
pub(super) fn unmark(doc: &mut Document) {
    change_paragraphs(doc, &|p| p.props.tabs.as_ref().is_some_and(|t| t.iter().any(is_mark)), &|p| {
        let Some(mut tabs) = p.props.tabs.take() else { return };
        if tabs.iter().any(|t| is_mark(t) && t.align == TabAlign::Left) {
            p.props.page_break_before = Some(false);
        }
        if let Some(letters) = letters_marked(tabs.iter().map(|t| (t.align, t.pos)))
            && p.props.drop_cap.is_some()
        {
            // As large as their lines, whatever size they have in the text.
            let mut own = DropCapLetter { letters: MAX_LETTERS, size: 0.0, line: 0.0, raise: 0.0, others: Vec::new() };
            own.letters = match letters {
                0 => p.drop_cap_letters(Some(&own)).and_then(|(_, n)| u8::try_from(n).ok()).unwrap_or(1),
                letters => letters,
            };
            p.props.drop_cap_letter = Some(own).filter(|own| own.letters > 1);
        }
        tabs.retain(|t| !is_mark(t));
        p.props.tabs = Some(tabs).filter(|t| !t.is_empty());
    });
}

/// The document as the shared writer is given it: a paragraph that takes the page break or the
/// lines of its style away says so in what that writer keeps.
pub(super) fn mark(doc: Cow<Document>) -> Document {
    let styles = Arc::clone(&doc.styles);
    let breaks = |p: &Paragraph| p.props.page_break_before == Some(false) && of_style(&styles, p, |s| s.para.page_break_before) == Some(true);
    let shows = |b: &Borders| Borders { between: None, inside_v: None, ..*b }.any_visible();
    let lines =
        |p: &Paragraph| p.props.borders.as_ref().is_some_and(|b| !shows(b)) && of_style(&styles, p, |s| s.para.borders).is_some_and(|b| shows(&b));
    // the tab stops of a file of this kind are measured from the indent, which only the list may say
    let from_indent = doc.settings.odf.as_ref().is_some_and(|odf| odf.tabs_from_indent);
    let numbering = Arc::clone(&doc.numbering);
    let list = |p: &Paragraph| {
        let stops = from_indent && p.props.indent_left.is_none() && p.props.tabs.as_ref().is_some_and(|t| !t.is_empty());
        let num = p.props.numbering.as_ref().filter(|_| stops)?;
        numbering.level(num.num, num.level).map(|level| (level.indent, level.hanging))
    };
    // How many letters its drop cap has. (A file can count a space and what is behind it too.)
    let letters = |p: &Paragraph| {
        let own = p.props.drop_cap_letter.as_ref().filter(|own| own.letters > 1 && p.props.drop_cap.is_some_and(|lines| lines > 1))?;
        letters_mark(own.letters.min(MAX_LETTERS))
    };
    let wanted = |p: &Paragraph| breaks(p) || lines(p) || list(p).is_some() || letters(p).is_some();
    let mut out = doc.into_owned();
    super::lists::mark(&mut out);
    change_paragraphs(&mut out, &wanted, &|p| {
        if let Some((left, hanging)) = list(p) {
            p.props.indent_left = Some(left);
            p.props.indent_first.get_or_insert(-hanging);
        }
        if lines(p) {
            let room = Some(Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.01 });
            p.props.borders = Some(Borders { top: room, bottom: room, left: room, right: room, ..Borders::default() });
        }
        if breaks(p) {
            p.props.tabs.get_or_insert_default().push(TabStop { pos: MARK, align: TabAlign::Left, leader: TabLeader::None });
        }
        if let Some(mark) = letters(p) {
            p.props.tabs.get_or_insert_default().extend(mark);
        }
    });
    out
}

/// What the style of a paragraph, or the nearest it comes from, says.
fn of_style<T>(styles: &StyleSheet, p: &Paragraph, what: impl Fn(&Style) -> Option<T>) -> Option<T> {
    styles.chain(p.props.style.as_deref()?).into_iter().rev().find_map(what)
}

/// A package that the shared writer made with what it left out of the styles, and its tables where they stand.
pub(super) fn write(bytes: Vec<u8>, doc: &Document, places: &Places) -> Vec<u8> {
    let dressed = |name: &str| {
        let part = Package::open(&bytes, &Limits::DEFAULT).and_then(|mut p| p.read(name)).ok().flatten()?;
        dress(std::str::from_utf8(&part).ok()?, doc, places)
    };
    let new = [("styles.xml", dressed("styles.xml")), ("content.xml", dressed("content.xml"))];
    if new.iter().all(|(_, xml)| xml.is_none()) {
        return bytes;
    }
    rebuilt(&bytes, &new, true).unwrap_or(bytes)
}

/// Attributes of an element, and its children.
type Properties = (Vec<(&'static str, String)>, String);

/// A paragraph style being read back.
#[derive(Default)]
struct Written {
    /// What its paragraph properties lack.
    lacks: Properties,
    tag: Range<usize>,
    props: Option<Range<usize>>,
    stops: Option<Range<usize>>,
    drop_cap: Option<Range<usize>>,
    marks: Vec<(Range<usize>, TabAlign, f32)>,
    /// The tab stops that are no [`MARK`]s.
    others: usize,
}

/// The XML of a part with what the shared writer left out; `None` when it left out nothing.
fn dress(xml: &str, doc: &Document, places: &Places) -> Option<String> {
    let mut part = Part::new(xml);
    let names = Canonical::new(NAMESPACES);
    let options = Options::canonical(&names);
    let mut events = options.events(xml.as_bytes());
    let (mut named, mut style, mut label) = (false, None::<Written>, None);
    while let Some(event) = events.next().ok()? {
        let at = events.span();
        match event {
            Event::Start { name, attrs } => {
                let attrs = Attrs(&attrs);
                scale_double_lines(&name, &mut part, &attrs, &at, 3.0);
                match (name.as_ref(), &mut style) {
                    ("office:body", _) => break,
                    ("office:styles", _) => named = true,
                    ("style:table-properties", _) => places.dress(&attrs, &at, &mut part),
                    ("text:list-level-style-number" | "text:outline-level-style", _) => {
                        let mut end = attrs.owned("style:num-suffix").unwrap_or_default();
                        label = super::lists::take_followed(&mut end);
                        if label.is_some() {
                            part.set_attr(&at, "style:num-suffix", &end);
                        }
                    }
                    ("text:list-level-style-bullet" | "text:list-level-style-image", _) => label = None,
                    ("style:list-level-label-alignment", _) => {
                        // the writer puts a tab stop at the indent of every level, where the text of
                        // a paragraph with other indents would stop
                        let (by, tab) = label.take().unwrap_or_default();
                        match tab {
                            Some(tab) => part.set_attr(&at, "text:list-tab-stop-position", &format!("{tab:.2}pt")),
                            None => part.drop_attr(&at, "text:list-tab-stop-position"),
                        }
                        match by {
                            LevelSuffix::Tab => {}
                            LevelSuffix::Space => part.set_attr(&at, "text:label-followed-by", "space"),
                            LevelSuffix::Nothing => part.set_attr(&at, "text:label-followed-by", "nothing"),
                        }
                    }
                    ("style:style", slot) if attrs.get("style:family") == Some("paragraph") => {
                        let lacks = if named { lacks(&attrs, &doc.styles) } else { Default::default() };
                        *slot = Some(Written { lacks, tag: at, ..Written::default() });
                    }
                    ("style:paragraph-properties", Some(style)) => style.props = Some(at),
                    ("style:tab-stops", Some(style)) => style.stops = Some(at),
                    ("style:tab-stop", Some(style)) => match attrs.length("style:position").filter(|v| *v > MARKS_FROM) {
                        Some(pos) => {
                            let align = match attrs.get("style:type") {
                                Some("center") => TabAlign::Center,
                                Some("right") => TabAlign::Right,
                                _ => TabAlign::Left,
                            };
                            style.marks.push((at, align, pos));
                        }
                        None => style.others += 1,
                    },
                    ("style:drop-cap", Some(style)) => style.drop_cap = Some(at),
                    _ => {}
                }
            }
            Event::End { name } => match (name.as_ref(), &mut style) {
                ("office:styles", _) => named = false,
                ("style:tab-stops", Some(Written { stops: Some(stops), .. })) => stops.end = at.end,
                ("style:style", slot) => {
                    if let Some(style) = slot.take() {
                        style.finish(&mut part);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    part.done()
}

impl Written {
    fn finish(self, part: &mut Part) {
        let (attrs, children) = self.lacks;
        let Some(props) = self.props else {
            if !attrs.is_empty() || !children.is_empty() {
                let attrs: String = attrs.iter().map(|(name, value)| format!(" {name}=\"{value}\"")).collect();
                let props = format!("<style:paragraph-properties{attrs}>{children}</style:paragraph-properties>");
                part.add_child(&self.tag, "style:style", &props);
            }
            return;
        };
        attrs.iter().for_each(|(name, value)| part.set_attr(&props, name, value));
        if !children.is_empty() && self.stops.is_none() {
            part.add_child(&props, "style:paragraph-properties", &children);
        }
        if self.marks.is_empty() {
            return;
        }
        if self.marks.iter().any(|(_, align, _)| *align == TabAlign::Left) {
            part.set_attr(&props, "fo:break-before", "auto");
        }
        if let (Some(cap), Some(letters)) = (&self.drop_cap, letters_marked(self.marks.iter().map(|(_, align, pos)| (*align, *pos)))) {
            part.set_attr(cap, "style:length", &letters.to_string());
        }
        match self.stops {
            Some(stops) if self.others == 0 => part.replace(stops, String::new()),
            _ => self.marks.into_iter().for_each(|(mark, ..)| part.replace(mark, String::new())),
        }
    }
}

/// What the paragraph properties of the style that starts with `attrs` lack of what the document's
/// style says: attributes, and children.
fn lacks(attrs: &Attrs, styles: &StyleSheet) -> Properties {
    let Some(name) = attrs.get("style:name").filter(|n| *n != "Standard") else { return Default::default() };
    let kind = KINDS.into_iter().find(|(file, _)| *file == name).map(|(_, id)| id);
    let chain: Vec<&Style> = match kind {
        // the shared writer gives these all they have, whatever they come from
        Some(id) => styles.chain(id).into_iter().rev().filter(|s| s.id != "Normal").collect(),
        None => {
            let shown = attrs.get("style:display-name").unwrap_or(name);
            let own = |s: &&Style| s.kind == StyleKind::Paragraph && s.name == shown && !KINDS.iter().any(|(_, id)| *id == s.id);
            styles.styles.iter().filter(own).take(1).collect()
        }
    };
    let mut out = Vec::new();
    let mut put = |name: &'static str, value: Option<&str>| out.extend(value.map(|value| (name, value.to_string())));
    let nearest = |what: fn(&ParaProps) -> Option<bool>| chain.iter().find_map(|s| what(&s.para));
    put("fo:break-before", nearest(|p| p.page_break_before).map(|on| if on { "page" } else { "auto" }));
    put("fo:keep-together", nearest(|p| p.keep_lines).map(|on| if on { "always" } else { "auto" }));
    let alone = nearest(|p| p.widow_control).map(|on| if on { "2" } else { "0" });
    put("fo:orphans", alone);
    put("fo:widows", alone);
    if kind.is_none() {
        return (out, String::new());
    }
    put("style:writing-mode", nearest(|p| p.bidi).filter(|on| *on).map(|_| "rl-tb"));
    if let Some(Rgb(r, g, b)) = chain.iter().find_map(|s| s.para.shading) {
        put("fo:background-color", Some(&format!("#{r:02x}{g:02x}{b:02x}")));
    }
    if let Some(borders) = chain.iter().find_map(|s| s.para.borders).filter(Borders::takes_room) {
        let sides = [
            ("fo:border-top", "fo:padding-top", borders.top),
            ("fo:border-bottom", "fo:padding-bottom", borders.bottom),
            ("fo:border-left", "fo:padding-left", borders.left),
            ("fo:border-right", "fo:padding-right", borders.right),
        ];
        for (side, room, line) in sides {
            let line = line.unwrap_or_default();
            put(side, Some(&line_of(&line)));
            put(room, Some(&format!("{:.2}pt", line.space.clamp(0.0, 1584.0))));
        }
    }
    let tabs = chain.iter().find_map(|s| s.para.tabs.as_deref()).unwrap_or_default();
    let stops: String = tabs.iter().filter_map(stop_of).collect();
    (out, if stops.is_empty() { stops } else { format!("<style:tab-stops>{stops}</style:tab-stops>") })
}

fn line_of(line: &Border) -> String {
    if !line.is_visible() {
        return "none".to_string();
    }
    let (style, times) = match line.style {
        BorderStyle::Double | BorderStyle::Triple => ("double", 3.0),
        BorderStyle::Dotted => ("dotted", 1.0),
        BorderStyle::Dashed => ("dashed", 1.0),
        BorderStyle::DotDash => ("dot-dash", 1.0),
        _ => ("solid", 1.0),
    };
    let Rgb(r, g, b) = line.color.unwrap_or(Rgb(0, 0, 0));
    format!("{:.2}pt {style} #{r:02x}{g:02x}{b:02x}", (line.width * times).clamp(0.05, 36.0))
}

pub(super) fn stop_of(stop: &TabStop) -> Option<String> {
    let kind = match stop.align {
        TabAlign::Left => "",
        TabAlign::Center => " style:type=\"center\"",
        TabAlign::Right => " style:type=\"right\"",
        TabAlign::Decimal => " style:type=\"char\" style:char=\".\"",
        TabAlign::Bar | TabAlign::Clear => return None,
    };
    let leader = match stop.leader {
        TabLeader::None => "",
        TabLeader::Dot => " style:leader-style=\"dotted\" style:leader-text=\".\"",
        TabLeader::Hyphen => " style:leader-style=\"solid\" style:leader-text=\"-\"",
        TabLeader::Underscore => " style:leader-style=\"solid\" style:leader-text=\"_\"",
        TabLeader::MiddleDot => " style:leader-style=\"dotted\" style:leader-text=\"·\"",
    };
    stop.pos.is_finite().then(|| format!("<style:tab-stop style:position=\"{:.2}pt\"{kind}{leader}/>", stop.pos))
}
