//! What an OpenDocument text leaves open and LibreOffice, where most such files are made and read,
//! settles in its own way (measured), put into the file's own words before the shared reader
//! (`craft-odf`) sees them.
//!
//! - **Margins.** A page layout that names no margins has 2 cm of them, not none.
//! - **Labels.** A list level may say where its label goes in the way of OpenDocument 1.0 and 1.1
//!   (`text:space-before`, `text:min-label-width`, `text:min-label-distance`): every file of
//!   OpenOffice before 3.0 does, and other programs still do. The label starts after the space, the
//!   text after the label's room or, where the label is wider than it, at the distance from the
//!   label. The shared reader knows only the later way (`style:list-level-label-alignment`), and
//!   gave such lists and headings the places of a new list. In the old way a paragraph's own
//!   indents are added to the list's; in the later one they take their place.
//! - **Settings.** The space between two paragraphs is that of both together, and tab stops are
//!   measured from the indent, where the file does not say otherwise.
//! - **Bands.** The background and the lines of a header or footer itself ([`super::bands`]).
//! - **Frames.** Those on a page are measured from its edges ([`super::frames`]).
//! - **Looks.** What a named style says that no style of the document can hold is said by its
//!   paragraphs, and a double line has the width it has in Word ([`super::looks`]).

use std::collections::HashMap;
use std::ops::Range;

use craft_odf::units::{border, length_pt, percent};
use craft_odf::{Limits, NAMESPACES, Package};
use craft_xml::{Canonical, Event, Options};

use super::bands::{Bands, Pictures, SIDES};
use super::frames::Frames;
use super::lists::{Counting, DIGIT, Item, LEVELS, Level, Levels, digit_of, followed_as};
use super::looks::{MARK, NO_LINES, Says, Start, letters_mark, scale_double_lines, stop_of};
use super::part::{Attrs, Part, named_as_today, named_as_usual, names_what_is_put_in, rebuilt, usual_prefixes};
use super::places::Places;

/// The margin of a page that names none.
pub(super) const PAGE_MARGIN: &str = "2cm";
/// The most styles of a file looked at, and the most made for the paragraphs of its lists.
const MAX_STYLES: usize = 20_000;
const MAX_MADE: usize = 4_000;
/// The most styles between a style and the one it takes a property from.
const MAX_PARENTS: usize = 32;

/// The settings of a text that say how it is laid out, and what holds where a file does not name
/// them.
const SETTINGS: [&str; 2] = ["AddParaTableSpacing", TABS];
/// Tab stops are measured from the indent.
const TABS: &str = "TabsRelativeToIndent";
/// A paragraph with a label has no first line indent of its own. This one is settled in the text,
/// and off in what is saved, where every paragraph has the indents it is seen with.
const NO_FIRST: &str = "IgnoreFirstLineIndentInNumbering";
/// What LibreOffice takes for on in a text that has no settings at all, and then what for off: it
/// is as of today there, while a setting that some settings leave out is as it was before there was
/// one. So the settings made for such a text name them all.
const ASSUMED: &str = "AddExternalLeading AddParaLineSpacingToTableCells AddParaSpacingToTableCells AddParaTableSpacingAtStart \
    AdjustTableLineHeightsToGridHeight AlignTabStopPosition AutoFirstLineIndentDisregardLineSpace CollapseEmptyCellPara \
    DropCapPunctuation EmptyDbFieldHidesPara IgnoreHiddenCharsForLineCalculation PropLineSpacingShrinksFirstLine TabOverflow";
const ASSUMED_OFF: &str = "AddFrameOffsets AddVerticalFrameOffsets ApplyParagraphMarkFormatToEmptyLineAtEndOfParagraph ApplyParagraphMarkFormatToNumbering \
    ApplyTextAttrToEmptyLineAtEndOfParagraph BackgroundParaOverDrawings BalanceSpacesAndIdeographicSpaces \
    ClipAsCharacterAnchoredWriterFlyFrames ClippedPictures ConsiderTextWrapOnObjPos ContinuousEndnotes DisableOffPagePositioning \
    DoNotCaptureDrawObjsOnPage DoNotJustifyLinesWithManualBreak DoNotResetParaAttrsForNumFont FootnoteInColumnToPageEnd \
    ForceTopAlignmentInCellWithFloatingAnchor FrameAutowidthWithMorePara GutterAtTop HeaderSpacingBelowLastPara \
    HiddenParagraphMarkPerLineProperties HyphenateURLs IgnoreTabsAndBlanksForLineCalculation InvertBorderSpacing \
    IsKernAsianPunctuation JustifyLinesWithShrinking ListLabelAlignmentIgnoresDirection MathBaselineAlignment MinRowHeightInclBorder \
    MsWordCompGridMetrics MsWordCompMinLineHeightByFly MsWordCompTrailingBlanks MsWordUlTrailSpace NoClippingWithWrapPolygon \
    NoGapAfterNoteNumber NoNumberingShowFollowBy OutlineLevelYieldsNumbering PaintHellOverHeaderFooter SmallCapsPercentage66 \
    StylesNoDefault SubtractFlysAnchoredAtFlys SurroundTextWrapSmall TabAtLeftIndentForParagraphsInList TabOverMargin TabOverSpacing \
    TableRowKeep TreatSingleColumnBreakAsPageBreak UnbreakableNumberings UnxForceZeroExtLeading UseFormerLineSpacing \
    UseFormerObjectPositioning UseFormerTextWrapping UseOldNumbering UseOldPrinterMetrics UseVariableWidthNBSP";

/// A file settled.
#[derive(Default)]
pub(super) struct Settled {
    /// The package with what its settings, its styles and its text leave open; `None` when there is nothing
    /// to settle.
    pub(super) package: Option<Vec<u8>>,
    /// Its `styles.xml` as it is then.
    pub(super) styles: Vec<u8>,
    /// Where its tables stand.
    pub(super) places: Places,
}

pub(super) fn package(bytes: &[u8]) -> Settled {
    let part = |name: &str| Package::open(bytes, &Limits::DEFAULT).and_then(|mut p| p.read(name)).ok().flatten().unwrap_or_default();
    let (mut styles, mut content, own) = (part("styles.xml"), part("content.xml"), part("settings.xml"));
    // a file that cannot be read, or not without its password, is the shared reader's to refuse
    if content.is_empty() {
        return Settled { styles, ..Settled::default() };
    }
    let renamed = [&mut styles, &mut content].map(|part| {
        let today = named_as_today(part);
        let usual = named_as_usual(part).map(|usual| *part = usual).is_some();
        // what is settled is put in with names that a part may not know
        names_what_is_put_in(part) || usual || today
    });
    let usual = named_as_usual(&own);
    let own = usual.as_deref().unwrap_or(&own);
    let mut settings = std::str::from_utf8(own).ok().and_then(settings).unwrap_or_default();
    if settings.settled.is_none() && usual.is_some() {
        settings.settled = std::str::from_utf8(own).ok().map(str::to_string);
    }
    let mut pictures = |path: &str| Some(part(path.trim_start_matches("./"))).filter(|b| !b.is_empty());
    let (changed, places) = match (std::str::from_utf8(&styles), std::str::from_utf8(&content)) {
        (Ok(styles), Ok(content)) => settle(&[styles, content], &settings, &mut pictures).unwrap_or_default(),
        _ => Default::default(),
    };
    let mut changed = changed.into_iter();
    let mut new_of = |part: &[u8], renamed: bool| {
        let settled = changed.next().flatten();
        settled.or_else(|| std::str::from_utf8(part).ok().filter(|_| renamed).map(str::to_string))
    };
    let new = [("styles.xml", new_of(&styles, renamed[0])), ("content.xml", new_of(&content, renamed[1])), ("settings.xml", settings.settled)];
    if new.iter().all(|(_, xml)| xml.is_none()) {
        return Settled { styles, ..Settled::default() };
    }
    match rebuilt(bytes, &new, false) {
        Some(package) => {
            let [(_, settled), ..] = new;
            Settled { package: Some(package), styles: settled.map_or(styles, String::into_bytes), places }
        }
        None => Settled { styles, ..Settled::default() },
    }
}

/// What a file's settings say.
#[derive(Default)]
struct Set {
    /// Them with those of [`SETTINGS`] that they do not name on, as they are for LibreOffice then,
    /// and [`NO_FIRST`] off; `None` where they name them all so.
    settled: Option<String>,
    /// Is [`NO_FIRST`] on? It is where there are settings and they do not say.
    no_first: bool,
    /// Is [`TABS`] off?
    tabs_from_margin: bool,
}

fn settings(xml: &str) -> Option<Set> {
    let names = Canonical::new(NAMESPACES);
    let options = Options::canonical(&names);
    let (mut root, mut set, mut named) = (None, None, [false; SETTINGS.len()]);
    let (mut item, mut first, mut tabs) = (String::new(), None::<(bool, Range<usize>)>, true);
    let mut events = options.events(xml.as_bytes());
    while let Some(event) = events.next().ok()? {
        match event {
            Event::Text(value) => {
                let on = value.trim() == "true";
                match item.as_str() {
                    NO_FIRST if first.is_none() => first = Some((on, events.span())),
                    TABS => tabs = on,
                    _ => {}
                }
            }
            Event::End { .. } => item.clear(),
            Event::Start { name, attrs } => {
                let attrs = Attrs(&attrs);
                let called = attrs.get("config:name").unwrap_or_default();
                match name.as_ref() {
                    "office:settings" => root = root.or(Some(events.span())),
                    "config:config-item-set" if called.ends_with(":configuration-settings") => set = set.or(Some(events.span())),
                    "config:config-item" => {
                        item = called.to_string();
                        if let Some(slot) = SETTINGS.iter().position(|s| *s == called).and_then(|i| named.get_mut(i)) {
                            *slot = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let new = |name: &str, on: bool| format!("<config:config-item config:name=\"{name}\" config:type=\"boolean\">{on}</config:config-item>");
    let mut missing: String = SETTINGS.iter().zip(named).filter(|(_, named)| !named).map(|(name, _)| new(name, true)).collect();
    let out = |settled: Option<String>, no_first: bool| Some(Set { settled, no_first, tabs_from_margin: !tabs });
    let mut part = Part::new(xml);
    if let Some(set) = &set {
        match &first {
            Some((true, at)) => part.replace(at.clone(), "false".to_string()),
            Some(_) => {}
            None => missing.push_str(&new(NO_FIRST, false)),
        }
        if !missing.is_empty() {
            part.add_child(set, "config:config-item-set", &missing);
        }
        return out(part.done(), first.is_none_or(|(on, _)| on));
    }
    missing.push_str(&new(NO_FIRST, false));
    missing.extend(ASSUMED.split_whitespace().map(|name| new(name, true)));
    missing.extend(ASSUMED_OFF.split_whitespace().map(|name| new(name, false)));
    let set = format!(
        "<config:config-item-set xmlns:config=\"urn:oasis:names:tc:opendocument:xmlns:config:1.0\" xmlns:ooo=\"http://openoffice.org/2004/office\" \
         config:name=\"ooo:configuration-settings\">{missing}</config:config-item-set>"
    );
    if let Some(root) = &root {
        part.add_child(root, "office:settings", &set);
        return out(part.done(), false);
    }
    let office = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" office:version=\"1.3\"";
    let whole = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-settings {office}><office:settings>{set}</office:settings></office:document-settings>"
    );
    out(Some(whole), false)
}

/// The parts of a file (its styles, then its text) settled, each `None` where nothing changes in
/// it, and where its tables stand. `None` for them all where a part cannot be read, or names things in
/// prefixes of its own.
fn settle(parts: &[&str], settings: &Set, pictures: &mut Pictures) -> Option<(Vec<Option<String>>, Places)> {
    let mut parts: Vec<Part> = parts.iter().map(|text| Part::new(text)).collect();
    let mut known = Known { no_first: settings.no_first, tabs_from_margin: settings.tabs_from_margin, ..Known::default() };
    for i in 0..parts.len() {
        let mut reading = Reading { part: i, ..Reading::default() };
        let names = Canonical::new(NAMESPACES);
        let options = Options::canonical(&names);
        let mut events = options.events(parts.get(i)?.text.as_bytes());
        let mut root = true;
        while let Some(event) = events.next().ok()? {
            let at = events.span();
            match event {
                Event::Start { .. } if std::mem::take(&mut root) => {
                    if !usual_prefixes(parts.get(i)?.text.get(at)?) {
                        return None;
                    }
                }
                // the text is looked at only where the styles say something that its paragraphs or
                // frames need to
                Event::Start { name, .. } if name == "office:body" && !known.asks_the_text() => break,
                Event::Start { name, attrs } => reading.start(&name, &Attrs(&attrs), &at, &mut known, &mut parts),
                Event::End { name } => {
                    reading.end(&name, &at, &mut known, &mut parts);
                    if !reading.body {
                        reading.bands.end(&name, &at, &known, (&mut parts, i), pictures);
                    }
                }
                _ => {}
            }
        }
        reading.finish(&mut parts);
    }
    known.frames.finish(&mut parts);
    Some((parts.into_iter().map(Part::done).collect(), known.places))
}

/// A size of letters: points, or a share of the size of the style's parent.
#[derive(Clone, Copy, Debug)]
enum Size {
    Points(f32),
    Share(f32),
}

/// What is needed of a paragraph style.
#[derive(Clone, Debug, Default)]
pub(super) struct Para {
    parent: Option<String>,
    list: Option<String>,
    /// Its margins by [`super::bands::SIDES`], and the indent of its first line.
    margins: [Option<f32>; 4],
    first: Option<f32>,
    size: Option<Size>,
    /// How wide a digit of its font is.
    digit: Option<f32>,
    /// The chapter level it is the heading of.
    outline: Option<usize>,
    says: Says,
    automatic: bool,
    /// The part it is in, its start tag, the start tag of its paragraph properties and all of it.
    part: usize,
    tag: Range<usize>,
    props: Option<Range<usize>>,
    whole: Range<usize>,
}

impl Para {
    fn left(&self) -> Option<f32> {
        self.margins.get(2).copied().flatten()
    }

    /// Has an automatic style say what it gets from, or takes from, the named one it comes from in
    /// what the shared reader keeps of it.
    fn over_named(&self, known: &Known, part: &mut Part) {
        let named = self.parent.as_deref().unwrap_or_default();
        let (mut put, mut children, mut marks) = known.passed_down(named, &self.says);
        if self.says.lines == Some(false) && known.inherited(named, |p| p.says.lines) == Some(true) {
            put.push(("fo:padding".to_string(), NO_LINES.to_string()));
        }
        let stays = self.says.start.is_some_and(|start| start != Start::Page);
        if stays && known.inherited(named, |p| p.says.start) == Some(Start::Page) {
            marks.push_str(&format!("<style:tab-stop style:position=\"{MARK}pt\"/>"));
        }
        if !marks.is_empty() {
            match &self.says.stops {
                Some(stops) => part.add_child(stops, "style:tab-stops", &marks),
                None => children.push_str(&format!("<style:tab-stops>{marks}</style:tab-stops>")),
            }
        }
        match &self.props {
            Some(props) => {
                put.iter().for_each(|(name, value)| part.set_attr(props, name, value));
                if !children.is_empty() {
                    part.add_child(props, "style:paragraph-properties", &children);
                }
            }
            None if put.is_empty() && children.is_empty() => {}
            None => part.add_child(&self.tag, "style:style", &properties_of(&put, &children)),
        }
    }
}

/// The element of a style's paragraph properties with the attributes `put` and `children`.
fn properties_of(put: &[(String, String)], children: &str) -> String {
    let attrs: String = put.iter().map(|(name, value)| format!(" {name}=\"{}\"", craft_xml::esc_attr(value))).collect();
    format!("<style:paragraph-properties{attrs}>{children}</style:paragraph-properties>")
}

/// What of a file's styles is known so far.
#[derive(Default)]
pub(super) struct Known {
    /// The levels of the lists, the outline's under an empty name.
    lists: HashMap<String, Levels>,
    /// See [`Set`].
    no_first: bool,
    tabs_from_margin: bool,
    paras: HashMap<String, Para>,
    /// The size of the default paragraph style's letters, and how wide a digit is in them.
    size: Option<f32>,
    digit: Option<f32>,
    /// Is there a named style with something that its paragraphs have to say themselves?
    passes_down: bool,
    frames: Frames,
    places: Places,
}

impl Known {
    fn asks_the_text(&self) -> bool {
        let stops = || self.paras.values().any(|p| p.automatic && p.says.stops.is_some());
        let lists = || self.lists.values().flatten().flatten().any(|l| self.no_first || l.is_placed());
        self.passes_down || self.frames.any() || lists() || (!self.lists.is_empty() && stops())
    }

    /// What the named style `named` says that a paragraph of it has to say itself, unless `own`
    /// does: attributes and children of its paragraph properties, and the tab stops that mark how
    /// many letters the drop cap has of either.
    fn passed_down(&self, named: &str, own: &Says) -> (Vec<(String, String)>, String, String) {
        let marks = |(cap, letters): &(String, u8)| {
            let marks = letters_mark(*letters).filter(|_| !cap.is_empty());
            marks.iter().flatten().filter_map(stop_of).collect::<String>()
        };
        let mut put = Vec::new();
        if !self.passes_down {
            return (put, String::new(), own.drop_cap.as_ref().map(marks).unwrap_or_default());
        }
        if own.start.is_none() && self.inherited(named, |p| p.says.start) == Some(Start::Column) {
            put.push(("fo:break-before".to_string(), "column".to_string()));
        }
        if own.page_after.is_none() && self.inherited(named, |p| p.says.page_after) == Some(true) {
            put.push(("fo:break-after".to_string(), "page".to_string()));
        }
        let of_style = if own.drop_cap.is_none() { self.inherited(named, |p| p.says.drop_cap.clone()) } else { None };
        let marks = own.drop_cap.as_ref().or(of_style.as_ref()).map(marks).unwrap_or_default();
        (put, of_style.unwrap_or_default().0, marks)
    }

    pub(super) fn para(&self, style: Option<&str>) -> Option<&Para> {
        self.paras.get(style?)
    }

    /// The margin of a style at a side ([`super::bands::SIDES`]).
    pub(super) fn margin(&self, style: &str, side: usize) -> f32 {
        self.inherited(style, |p| p.margins.get(side).copied().flatten()).unwrap_or(0.0)
    }

    /// About how tall a line of a style is, `line` times its letters, with the space around it.
    pub(super) fn height_of(&self, style: &str, line: f32) -> f32 {
        self.size_of(style) * line + self.margin(style, 0) + self.margin(style, 1)
    }

    /// The first of a paragraph style and the ones it comes from that says `what`.
    fn inherited<T>(&self, style: &str, what: impl Fn(&Para) -> Option<T>) -> Option<T> {
        let mut at = self.paras.get(style);
        for _ in 0..MAX_PARENTS {
            let para = at?;
            if let Some(found) = what(para) {
                return Some(found);
            }
            at = para.parent.as_ref().and_then(|p| self.paras.get(p));
        }
        None
    }

    /// The size of a style's letters, points.
    fn size_of(&self, style: &str) -> f32 {
        let (mut share, mut at) = (1.0, self.paras.get(style));
        for _ in 0..MAX_PARENTS {
            let Some(para) = at else { break };
            match para.size {
                Some(Size::Points(size)) => return size * share,
                Some(Size::Share(of)) => share *= of,
                None => {}
            }
            at = para.parent.as_ref().and_then(|p| self.paras.get(p));
        }
        self.size.unwrap_or(12.0) * share
    }

    /// The indents of its own (left, first line) that a paragraph of style `style` adds to its
    /// list's; `None` when it has none, and nothing that would take the list's place.
    fn own_indents(&self, style: &str) -> Option<(f32, f32)> {
        let para = self.paras.get(style)?;
        let left = self.margin(style, 2);
        let first = self.inherited(style, |p| p.first).unwrap_or(0.0);
        let stated = para.automatic && (para.left().is_some() || para.first.is_some());
        (stated || left != 0.0 || first != 0.0).then_some((left, first))
    }

    /// Puts in `put` what a paragraph of style `style` that is `item` of a list says of its place:
    /// in a list placed the old way its own indents and the list's together, and where the text
    /// after its label starts when that is not at the margin.
    fn placed(&self, item: &Item, style: &str, put: &mut Put) {
        let named = Some(&item.list).filter(|l| !l.is_empty()).cloned();
        let list = named.or_else(|| self.inherited(style, |p| p.list.clone())).unwrap_or_default();
        let Some(levels) = self.lists.get(&list) else { return };
        let Some(Some(level)) = levels.get(item.level) else { return };
        // an indent of the first line that does not count
        let no_first = item.label && self.no_first;
        let Some(written) = level.written else { return };
        let mut set = |name: &str, value: f32| put.attrs.push((name.to_string(), format!("{value:.2}pt")));
        let own = self.own_indents(style);
        if !level.is_placed() {
            let automatic = self.para(Some(style)).filter(|p| p.automatic);
            if no_first && automatic.and_then(|p| p.first).is_some_and(|first| first != 0.0) {
                set("fo:text-indent", 0.0);
            }
            // its tab stops are measured from an indent that only the list says
            if own.is_none() && !self.tabs_from_margin && automatic.is_some_and(|p| p.says.stops.is_some()) {
                set("fo:margin-left", written.margin);
                set("fo:text-indent", if item.label { -written.hang } else { 0.0 });
            }
            return;
        }
        let place = level.place(&item.values(levels), Some(levels), self.size_of(style), self.digit.unwrap_or(DIGIT)).unwrap_or(written);
        let (left, first) = own.unwrap_or_default();
        let first = if no_first { 0.0 } else { first };
        let text = place.text.unwrap_or(place.margin) + first;
        let moved = item.label && (text - place.margin).abs() >= 0.5;
        if own.is_some() || moved {
            set("fo:margin-left", place.margin + left);
            set("fo:text-indent", if item.label { first - place.hang } else { first });
        }
        if moved {
            let from = if self.tabs_from_margin { 0.0 } else { place.margin + left };
            put.stops.push_str(&format!("<style:tab-stop style:position=\"{:.2}pt\"/>", text + left - from));
        }
    }
}

/// What a paragraph's style lacks: attributes of its paragraph properties (names and values),
/// children of them, and tab stops.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Put {
    pub(super) attrs: Vec<(String, String)>,
    pub(super) children: String,
    pub(super) stops: String,
}

impl Put {
    pub(super) fn is_empty(&self) -> bool {
        self.attrs.is_empty() && self.children.is_empty() && self.stops.is_empty()
    }
}

/// Where the reading of a part is.
#[derive(Default)]
struct Reading {
    part: usize,
    automatic: bool,
    /// The page layout being read, until its properties are.
    layout: Option<Range<usize>>,
    /// The list style being read: its name, empty for the outline's.
    list: Option<String>,
    level: Option<Level>,
    level_tag: Range<usize>,
    /// Which levels of that list have a number.
    numbered: [bool; LEVELS],
    /// The paragraph style being read, and its name; the default one has none.
    para: Option<(Option<String>, Para)>,
    /// Is the style being read one of a table?
    table: bool,
    /// Where the automatic styles end: the end tag, or the whole of an empty element.
    automatic_end: Option<Range<usize>>,
    body: bool,
    counting: Counting,
    /// The styles made for paragraphs, by their style and what it lacks.
    made: HashMap<(String, Put), String>,
    new_styles: String,
    bands: Bands,
}

impl Reading {
    fn start(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>, known: &mut Known, parts: &mut [Part]) {
        if self.body {
            return self.start_text(name, attrs, at, known, parts);
        }
        let Some(part) = parts.get_mut(self.part) else { return };
        self.bands.start(name, attrs, at, part);
        known.frames.start(name, attrs, at, (self.part, self.automatic));
        scale_double_lines(name, part, attrs, at, 1.0 / 3.0);
        match name {
            "office:body" => self.body = true,
            "office:automatic-styles" => {
                self.automatic = true;
                self.automatic_end = part.is_empty_element(at).then(|| at.clone());
            }
            "style:page-layout" => self.layout = Some(at.clone()),
            "style:page-layout-properties" => {
                if self.layout.take().is_some() {
                    margins(attrs).iter().for_each(|(name, value)| part.set_attr(at, name, value));
                }
            }
            "text:list-style" => (self.list, self.numbered) = (attrs.owned("style:name"), Default::default()),
            "text:outline-style" => (self.list, self.numbered) = (Some(String::new()), Default::default()),
            "text:list-level-style-number" | "text:list-level-style-bullet" | "text:list-level-style-image" | "text:outline-level-style" => {
                (self.level, self.level_tag) = (Level::of(name, attrs), at.clone());
                self.shown_levels(attrs, at, part);
            }
            "style:list-level-properties" => self.level_properties(attrs, at, known, parts),
            "style:list-level-label-alignment" => {
                let Some(level) = &mut self.level else { return };
                level.aligned(attrs);
                if let Some(end) = followed_as(attrs).filter(|_| level.numbers > 0) {
                    part.set_attr(&self.level_tag, "style:num-suffix", &format!("{}{end}", level.end()));
                }
            }
            "style:style" | "style:default-style" if attrs.get("style:family") == Some("paragraph") => self.start_style(name, attrs, at),
            "style:style" | "style:default-style" => self.table = name == "style:style" && attrs.get("style:family") == Some("table"),
            "style:table-properties" if self.table => known.places.settle(attrs, at, part),
            "style:paragraph-properties" => {
                if let Some((_, para)) = &mut self.para {
                    para.margins = SIDES.map(|side| attrs.length(&format!("fo:margin-{side}")));
                    para.first = attrs.length("fo:text-indent");
                    para.props = Some(at.clone());
                    para.says.properties(attrs);
                }
            }
            "style:drop-cap" => {
                if let Some((_, para)) = &mut self.para {
                    para.says.set_drop_cap(attrs);
                }
            }
            "style:tab-stops" => {
                if let Some((_, para)) = &mut self.para {
                    para.says.stops = Some(at.clone());
                }
            }
            "style:text-properties" => {
                if let Some((_, para)) = &mut self.para {
                    para.digit = attrs.get("fo:font-family").or_else(|| attrs.get("style:font-name")).map(digit_of);
                    para.size = attrs.get("fo:font-size").and_then(|v| match percent(v) {
                        Some(share) if v.contains('%') => Some(Size::Share(share as f32 / 100.0)),
                        _ => length_pt(v).map(|v| Size::Points(v as f32)),
                    });
                }
            }
            _ => {}
        }
    }

    fn start_style(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>) {
        let level = |v: &str| v.trim().parse::<usize>().ok().and_then(|l| l.checked_sub(1)).filter(|l| *l < LEVELS);
        let para = Para {
            parent: attrs.owned("style:parent-style-name"),
            list: attrs.owned("style:list-style-name").filter(|l| !l.is_empty()),
            outline: attrs.get("style:default-outline-level").and_then(level),
            automatic: self.automatic,
            part: self.part,
            tag: at.clone(),
            ..Para::default()
        };
        let named = if name == "style:style" { attrs.owned("style:name") } else { None };
        self.para = Some((named, para));
    }

    /// A level that shows the numbers of the ones above it leaves out those that have none, with
    /// their dots.
    fn shown_levels(&mut self, attrs: &Attrs, at: &Range<usize>, part: &mut Part) {
        let Some(level) = &mut self.level else { return };
        if let Some(slot) = self.numbered.get_mut(level.at) {
            *slot = level.numbers > 0;
        }
        let above = self.numbered.iter().take(level.at).rev().take_while(|n| **n).count();
        if level.numbers > above + 1 && attrs.get("text:display-levels").is_some() {
            level.numbers = above + 1;
            part.set_attr(at, "text:display-levels", &level.numbers.to_string());
        }
    }

    /// The place of the level being read, written the later way.
    fn level_properties(&mut self, attrs: &Attrs, at: &Range<usize>, known: &Known, parts: &mut [Part]) {
        let (Some(list), Some(level)) = (&self.list, &mut self.level) else { return };
        let headings: Vec<(&String, &Para)> = known.paras.iter().filter(|(_, p)| p.outline == Some(level.at)).collect();
        let size = match (list.is_empty(), headings.first()) {
            (true, Some((heading, _))) => known.size_of(heading),
            _ => known.size.unwrap_or(12.0),
        };
        let digit = known.digit.unwrap_or(DIGIT);
        level.properties(attrs, size, digit);
        let Some(place) = level.first_place(size, digit) else { return };
        if list.is_empty() && level.numbers == 0 {
            // a heading without a number has no label to place: it is indented itself
            let indent = level.unnumbered_indent(size, digit);
            if indent >= 0.5 {
                for para in headings.iter().map(|(_, p)| p).filter(|p| p.left().is_none()) {
                    let Some(part) = parts.get_mut(para.part) else { continue };
                    match &para.props {
                        Some(props) => part.add_attrs(props, format!(" fo:margin-left=\"{indent:.2}pt\"")),
                        None => part.add_child(&para.tag, "style:style", &format!("<style:paragraph-properties fo:margin-left=\"{indent:.2}pt\"/>")),
                    }
                }
            }
            return;
        }
        level.written = Some(place);
        let Some(part) = parts.get_mut(self.part) else { return };
        let label = format!("<style:list-level-label-alignment fo:margin-left=\"{:.2}pt\" fo:text-indent=\"{:.2}pt\"/>", place.margin, -place.hang);
        part.add_child(at, "style:list-level-properties", &label);
        if level.starts_at_the_left() && attrs.get("fo:text-align").is_some() {
            part.set_attr(at, "fo:text-align", "start");
        }
    }

    fn end(&mut self, name: &str, at: &Range<usize>, known: &mut Known, parts: &mut [Part]) {
        if self.body {
            if own_text(name) || name == "text:list" {
                self.counting.end();
            }
            return;
        }
        match name {
            "office:automatic-styles" => {
                self.automatic = false;
                self.automatic_end.get_or_insert_with(|| at.clone());
            }
            "style:page-layout" => {
                if let (Some(tag), Some(part)) = (self.layout.take(), parts.get_mut(self.part)) {
                    let all: String = margins(&Attrs(&[])).iter().map(|(name, value)| format!(" {name}=\"{value}\"")).collect();
                    let properties = format!("<style:page-layout-properties{all}/>");
                    part.add_child(&tag, "style:page-layout", &properties);
                }
            }
            "text:list-style" | "text:outline-style" => self.list = None,
            "text:list-level-style-number" | "text:list-level-style-bullet" | "text:list-level-style-image" | "text:outline-level-style" => {
                if let (Some(list), Some(level)) = (&self.list, self.level.take())
                    && known.lists.len() < MAX_STYLES
                    && let Some(slot) = known.lists.entry(list.clone()).or_default().get_mut(level.at)
                {
                    *slot = Some(level);
                }
            }
            "style:style" | "style:default-style" => {
                known.frames.end(name);
                let Some((name, mut para)) = self.para.take() else { return };
                para.whole = para.tag.start..at.end;
                if name.as_deref().is_none_or(|n| n == "Standard") {
                    known.digit = para.digit.or(known.digit);
                }
                match name {
                    Some(name) if known.paras.len() < MAX_STYLES => {
                        if let (true, Some(part)) = (para.automatic, parts.get_mut(self.part)) {
                            para.over_named(known, part);
                        }
                        known.passes_down |= !para.automatic && para.says.is_for_paragraphs();
                        known.paras.insert(name, para);
                    }
                    Some(_) => {}
                    None => {
                        if let Some(Size::Points(size)) = para.size {
                            known.size = Some(size);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// An element of the text: a paragraph of a list placed the old way whose place is not the
    /// level's gets a style that says it, and one of a named style what that one passes down.
    fn start_text(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>, known: &mut Known, parts: &mut [Part]) {
        known.frames.used(name, attrs, at, parts.get_mut(self.part));
        if own_text(name) {
            return self.counting.own_text();
        }
        let item = match name {
            "text:list" => return self.counting.list(attrs),
            "text:list-item" => return self.counting.item(attrs),
            "text:p" | "text:h" => self.counting.paragraph().or_else(|| {
                // a paragraph in the style of a heading is one too
                let said = attrs.get("text:outline-level").and_then(|v| v.trim().parse::<usize>().ok()?.checked_sub(1)).filter(|_| name == "text:h");
                let level = said.or_else(|| known.inherited(attrs.get("text:style-name")?, |p| p.outline))?;
                self.counting.heading(level, attrs)
            }),
            _ => return,
        };
        let style = attrs.get("text:style-name").unwrap_or("Standard");
        let mut put = Put::default();
        if known.para(Some(style)).is_some_and(|p| !p.automatic) {
            (put.attrs, put.children, put.stops) = known.passed_down(style, &Says::default());
        }
        if let Some(item) = &item {
            known.placed(item, style, &mut put);
        }
        if put.is_empty() {
            return;
        }
        let key = (style.to_string(), put);
        let made = match self.made.get(&key) {
            Some(made) => made.clone(),
            None if self.made.len() < MAX_MADE => {
                let made = format!("{style}_s{}", self.made.len() + 1);
                let Some(new) = styled(known.para(Some(style)), style, &made, &key.1, parts) else { return };
                self.new_styles.push_str(&new);
                self.made.insert(key, made.clone());
                made
            }
            None => return,
        };
        if let Some(part) = parts.get_mut(self.part) {
            part.name_style(at, &made);
        }
    }

    /// Puts the styles made among the part's automatic ones.
    fn finish(self, parts: &mut [Part]) {
        let (Some(end), Some(part)) = (self.automatic_end, parts.get_mut(self.part)) else { return };
        let new = self.new_styles + &self.bands.new_styles;
        if new.is_empty() {
            return;
        }
        if part.is_empty_element(&end) {
            part.add_child(&end, "office:automatic-styles", &new);
        } else {
            part.replace(end.start..end.start, new);
        }
    }
}

/// Is `name` an element with a text of its own, whose paragraphs are not of the text around it?
pub(super) fn own_text(name: &str) -> bool {
    matches!(name, "table:table" | "draw:text-box" | "draw:custom-shape" | "text:note" | "office:annotation")
}

/// The margins of a page layout that it does not name, and those of the sides without a line where
/// it keeps some room inside: the shared reader looks at that room only where there is a line.
fn margins(attrs: &Attrs) -> Vec<(String, String)> {
    let of = |side: &str| {
        let name = format!("fo:margin-{side}");
        let line = attrs.side("fo:border", side).is_some_and(|line| !border(line).is_none());
        let room = attrs.side("fo:padding", side).and_then(length_pt).filter(|v| *v > 0.0 && !line);
        let margin = attrs.side("fo:margin", side).filter(|v| length_pt(v).is_some_and(|v| v >= 0.0)).unwrap_or(PAGE_MARGIN);
        match room {
            Some(room) => Some((name, format!("{:.2}pt", length_pt(margin)? + room))),
            // one in a unit that says no length of paper is none
            None => attrs.get(&name).is_none_or(|own| length_pt(own).is_none()).then(|| (name, margin.to_string())),
        }
    };
    SIDES.into_iter().filter_map(of).collect()
}

/// A paragraph style like the one named `name`, called `made` and with what is in `put`: a copy of
/// an automatic style, one that comes from any other.
pub(super) fn styled(para: Option<&Para>, name: &str, made: &str, put: &Put, parts: &[Part]) -> Option<String> {
    let of_its_own = para.filter(|p| p.automatic).and_then(|p| p.says.stops.as_ref()).filter(|_| !put.stops.is_empty());
    let stops =
        if put.stops.is_empty() || of_its_own.is_some() { String::new() } else { format!("<style:tab-stops>{}</style:tab-stops>", put.stops) };
    let children = stops + &put.children;
    let Some(para) = para.filter(|p| p.automatic) else {
        let (made, parent) = (craft_xml::esc_attr(made), craft_xml::esc_attr(name));
        let properties = properties_of(&put.attrs, &children);
        return Some(format!(
            "<style:style style:name=\"{made}\" style:family=\"paragraph\" style:parent-style-name=\"{parent}\">{properties}</style:style>"
        ));
    };
    let mut copy = parts.get(para.part)?.piece(para.whole.clone())?;
    let inside = |r: &Range<usize>| -> Option<Range<usize>> { Some(r.start.checked_sub(para.whole.start)?..r.end.checked_sub(para.whole.start)?) };
    let tag = inside(&para.tag)?;
    copy.set_attr(&tag, "style:name", made);
    if let Some(own) = of_its_own.and_then(inside) {
        copy.add_child(&own, "style:tab-stops", &put.stops);
    }
    match para.props.as_ref().and_then(inside) {
        Some(props) => {
            for (name, value) in &put.attrs {
                // the attribute goes, with any change made in it
                copy.drop_attr(&props, name);
                copy.add_attrs(&props, format!(" {name}=\"{}\"", craft_xml::esc_attr(value)));
            }
            if !children.is_empty() {
                copy.add_child(&props, "style:paragraph-properties", &children);
            }
        }
        None => copy.add_child(&tag, "style:style", &properties_of(&put.attrs, &children)),
    }
    copy.done()
}
