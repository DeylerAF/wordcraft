//! The words of a look: of letters, of a paragraph, of lines. They are the same ones in the text,
//! in the entries of the stylesheet, in the levels of the lists and in what there was before a
//! change, and each of those is a group with a state of its own.

use std::sync::Arc;

use wordcraft_doc::props::{
    Align, Border, BorderStyle, Borders, CharProps, FrameCap, Highlight, LineSpacing, ParaProps, Rgb, TabAlign, TabLeader, TabStop, TextAlignment,
    TextColor, TextFrame, Underline, VertAlign,
};

use super::Reader;
use super::names;
use super::state::{Line, Script, side_of};

const TOP: u8 = 1;
const LEFT: u8 = 2;
const BOTTOM: u8 = 4;
const RIGHT: u8 = 8;
const BETWEEN: u8 = 16;

/// Most tab stops of a paragraph.
const MAX_TABS: usize = 64;
/// The furthest a length goes, in points: Word's own limit.
const FAR: f32 = 1584.0;

/// `n` twips in points.
pub(super) fn points(n: i32) -> f32 {
    (n as f32 / 20.0).clamp(-FAR, FAR)
}

/// What is seen of a pattern of `strength` hundredths of a hundredth of `ink` on `paper`.
pub(super) fn blend(strength: i32, ink: Option<Rgb>, paper: Option<Rgb>) -> Option<Rgb> {
    if strength <= 0 {
        return paper;
    }
    let part = (strength.min(10_000) as f32) / 10_000.0;
    let (ink, paper) = (ink.unwrap_or(Rgb::BLACK), paper.unwrap_or(Rgb::WHITE));
    let mix = |a: u8, b: u8| (f32::from(a) * part + f32::from(b) * (1.0 - part)).round() as u8;
    Some(Rgb(mix(ink.0, paper.0), mix(ink.1, paper.1), mix(ink.2, paper.2)))
}

impl Reader {
    /// The colour of the table's number `n`; none is the one there is without saying any.
    pub(super) fn color(&self, n: i32) -> Option<Rgb> {
        usize::try_from(n).ok().and_then(|n| self.colors.get(n)).copied().flatten()
    }

    pub(super) fn chr(&mut self) -> &mut CharProps {
        Arc::make_mut(&mut self.st.chr)
    }

    pub(super) fn par(&mut self) -> &mut ParaProps {
        Arc::make_mut(&mut self.st.par.props)
    }

    /// A word of the look of letters; false for any other.
    pub(super) fn char_word(&mut self, w: &str, p: Option<i32>) -> bool {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        // of the letters of a complex script when the run is one
        let own = if self.st.chr.rtl == Some(true) { Script::Complex } else { Script::Latin };
        match w {
            // the number of their style, until the paragraph ends
            "cs" => self.chr().style = Some(n.to_string()),
            "f" | "af" => self.font_word(w == "f", n, own),
            "fs" | "afs" => {
                let size = (n > 0).then(|| (n as f32 / 2.0).clamp(1.0, 1638.0));
                match if w == "fs" { own } else { self.st.script } {
                    Script::Latin => self.chr().size = size,
                    Script::Complex => self.chr().size_cs = size,
                    _ => {}
                }
            }
            "b" | "ab" => match if w == "b" { own } else { self.st.script } {
                Script::Latin => self.chr().bold = Some(on),
                Script::Complex => self.chr().bold_cs = Some(on),
                _ => {}
            },
            "i" | "ai" => match if w == "i" { own } else { self.st.script } {
                Script::Latin => self.chr().italic = Some(on),
                Script::Complex => self.chr().italic_cs = Some(on),
                _ => {}
            },
            "cf" => self.chr().color = Some(self.color(n).map_or(TextColor::Auto, TextColor::Rgb)),
            "ltrch" => {
                self.st.script = Script::Latin;
                self.chr().rtl = None;
            }
            "rtlch" => {
                self.st.script = Script::Complex;
                self.chr().rtl = Some(true);
            }
            "loch" => self.st.script = Script::Latin,
            "hich" => self.st.script = Script::High,
            "dbch" => self.st.script = Script::Asian,
            "lang" | "langnp" | "langfe" | "langfenp" | "alang" => self.language_word(w, n),
            "noproof" => self.chr().no_proof = Some(on),
            "strike" => self.chr().strike = Some(on),
            "striked" => self.chr().double_strike = Some(on),
            "caps" => self.chr().caps = Some(on),
            "scaps" => self.chr().small_caps = Some(on),
            "outl" => self.chr().outline = Some(on),
            "shad" => self.chr().shadow = Some(on),
            "embo" => self.chr().emboss = Some(on),
            "impr" => self.chr().engrave = Some(on),
            "v" => self.chr().hidden = Some(on),
            "webhidden" => self.chr().web_hidden = Some(on),
            "ulc" => self.chr().underline_color = self.color(n),
            "super" => self.chr().vert_align = Some(if on { VertAlign::Superscript } else { VertAlign::Baseline }),
            "sub" => self.chr().vert_align = Some(if on { VertAlign::Subscript } else { VertAlign::Baseline }),
            "nosupersub" => {
                let chr = self.chr();
                (chr.vert_align, chr.position) = (Some(VertAlign::Baseline), None);
            }
            // half points, and six of them when it does not say how many
            "up" => self.chr().position = Some((p.unwrap_or(6) as f32 / 2.0).clamp(-FAR, FAR)),
            "dn" => self.chr().position = Some((-p.unwrap_or(6) as f32 / 2.0).clamp(-FAR, FAR)),
            "expnd" => self.chr().spacing = Some((n as f32 / 4.0).clamp(-FAR, FAR)),
            "expndtw" => self.chr().spacing = Some(points(n)),
            "charscalex" => self.chr().scale = Some(if n > 0 { (n as f32).clamp(1.0, 600.0) } else { 100.0 }),
            "kerning" => self.chr().kern = Some((n.max(0) as f32 / 2.0).min(FAR)),
            "highlight" => self.highlight_word(n),
            "cb" | "chcbpat" | "chcfpat" | "chshdng" => {
                match w {
                    "chshdng" => self.st.shade.0 = n,
                    "chcfpat" => self.st.shade.1 = n,
                    _ => self.st.shade.2 = n,
                }
                let (strength, ink, paper) = self.st.shade;
                self.chr().shading = blend(strength, self.color(ink), self.color(paper));
            }
            "chbrdr" => {
                self.st.border = Some(Line::Char);
                self.chr().border = None;
            }
            "cgrid" => self.chr().snap_to_grid = (!on).then_some(false),
            "revised" => self.st.ins.on = on,
            "deleted" => self.st.del.on = on,
            "revauth" => self.st.ins.author = n,
            "revauthdel" => self.st.del.author = n,
            // the date is thirty-two bits, said with a sign or without one
            "revdttm" => self.st.ins.date = n as u32,
            "revdttmdel" => self.st.del.date = n as u32,
            "crauth" => self.st.change.author = n,
            "crdate" => self.st.change.date = n as u32,
            _ => return self.mark_word(w, on),
        }
        true
    }

    /// The lines under the letters and the marks over them, each of which has a word.
    fn mark_word(&mut self, w: &str, on: bool) -> bool {
        if let Some(kind) = names::underline(w) {
            self.chr().underline = Some(if on { kind } else { Underline::None });
            return true;
        }
        if let Some((_, mark)) = names::EMPHASIS.iter().find(|(word, _)| *word == w) {
            self.chr().emphasis = Some(*mark);
            return true;
        }
        false
    }

    fn font_word(&mut self, says: bool, n: i32, own: Script) {
        if says {
            self.st.code_page = self.font_pages.get(&n).copied();
        }
        let Some(name) = self.fonts.get(&n).cloned() else { return };
        let script = self.st.script;
        let chr = self.chr();
        match if says { own } else { script } {
            Script::Latin => chr.font = Some(name.clone()),
            Script::Complex => chr.font_cs = Some(name.clone()),
            _ => {}
        }
        if script == Script::Asian {
            chr.font_ea = Some(name);
        }
    }

    fn language_word(&mut self, w: &str, n: i32) {
        // the one that means that nothing is to be checked
        if n == 1024 {
            if w == "lang" {
                self.chr().no_proof = Some(true);
            }
            return;
        }
        let Some(tag) = u32::try_from(n).ok().and_then(names::language).map(str::to_string) else { return };
        let chr = self.chr();
        match w {
            "alang" => chr.lang_bidi = Some(tag),
            "langfe" | "langfenp" => chr.lang_ea = Some(tag),
            _ => chr.lang = Some(tag),
        }
    }

    /// `\highlight`: one of the colours there are for it, else the colour behind the letters.
    fn highlight_word(&mut self, n: i32) {
        let color = self.color(n);
        let known = Highlight::ALL.iter().find(|h| h.rgb().is_some() && h.rgb() == color).copied();
        let chr = self.chr();
        match (color, known) {
            (None, _) => chr.highlight = Some(Highlight::None),
            (_, Some(known)) => chr.highlight = Some(known),
            (Some(color), None) => chr.shading = Some(color),
        }
    }

    /// The side of a paragraph that `side` is, which after `\rtlpar` is said of the page.
    fn side(&mut self, side: Align) {
        let align = match (self.st.par.props.bidi, side) {
            (Some(true), Align::Left) => Align::Right,
            (Some(true), Align::Right) => Align::Left,
            _ => side,
        };
        self.par().align = Some(align);
    }

    /// A word of the look of a paragraph; false for any other.
    pub(super) fn para_word(&mut self, w: &str, p: Option<i32>) -> bool {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        let rtl = self.st.par.props.bidi == Some(true);
        match w {
            "s" => self.st.par.style = n,
            "ql" => self.side(Align::Left),
            "qr" => self.side(Align::Right),
            "qc" => self.par().align = Some(Align::Center),
            "qj" | "qk" => self.par().align = Some(Align::Justify),
            "qd" | "qt" => self.par().align = Some(Align::Distribute),
            // some writers say it of a paragraph with the word of a table or a section
            "rtlpar" | "rtldir" => self.par().bidi = Some(true),
            "ltrpar" | "ltrdir" => self.par().bidi = Some(false),
            "fi" => self.par().indent_first = Some(points(n)),
            "li" if rtl => self.par().indent_right = Some(points(n)),
            "ri" if rtl => self.par().indent_left = Some(points(n)),
            "li" | "lin" => self.par().indent_left = Some(points(n)),
            "ri" | "rin" => self.par().indent_right = Some(points(n)),
            "sb" => self.par().space_before = Some(points(n).max(0.0)),
            "sa" => self.par().space_after = Some(points(n).max(0.0)),
            "sbauto" => self.par().space_before_auto = Some(on),
            "saauto" => self.par().space_after_auto = Some(on),
            "sl" | "slmult" => {
                match w {
                    "sl" => self.st.par.line.0 = n,
                    _ => self.st.par.line.1 = on,
                }
                self.par().line_spacing = Some(match self.st.par.line {
                    (0 | 1000, _) => LineSpacing::Multiple(1.0),
                    (n, true) => LineSpacing::Multiple((n.unsigned_abs() as f32 / 240.0).clamp(0.06, 132.0)),
                    (n, false) if n < 0 => LineSpacing::Exactly(points(n.saturating_neg())),
                    (n, false) => LineSpacing::AtLeast(points(n)),
                });
            }
            "contextualspace" => self.par().contextual_spacing = Some(on),
            "indmirror" => self.par().mirror_indents = Some(on),
            "adjustright" => self.par().adjust_right_indent = Some(on),
            "keep" => self.par().keep_lines = Some(on),
            "keepn" => self.par().keep_next = Some(on),
            "pagebb" => self.par().page_break_before = Some(on),
            "widctlpar" => self.par().widow_control = Some(on),
            "nowidctlpar" => self.par().widow_control = Some(false),
            // 9 is that of none
            "outlinelevel" => self.par().outline_level = u8::try_from(n).ok().filter(|n| *n <= 9),
            "noline" => self.par().suppress_line_numbers = Some(on),
            "hyphpar" => self.par().suppress_hyphens = Some(!on),
            "nosnaplinegrid" => self.par().snap_to_grid = Some(false),
            "nocwrap" => self.par().kinsoku = Some(false),
            "nowwrap" => self.par().word_wrap = Some(false),
            "nooverflow" => self.par().overflow_punct = Some(false),
            "toplinepunct" => self.par().top_line_punct = Some(on),
            "aspalpha" => self.par().auto_space_de = Some(on),
            "aspnum" => self.par().auto_space_dn = Some(on),
            "cbpat" | "cfpat" | "shading" => {
                match w {
                    "shading" => self.st.par.shade.0 = n,
                    "cfpat" => self.st.par.shade.1 = n,
                    _ => self.st.par.shade.2 = n,
                }
                let (strength, ink, paper) = self.st.par.shade;
                self.par().shading = blend(strength, self.color(ink), self.color(paper));
            }
            "intbl" => self.st.par.table = on,
            "itap" => self.st.par.depth = usize::try_from(n).ok(),
            "ls" => self.st.par.list = Some((n, self.st.par.list.map_or(0, |(_, level)| level))),
            "ilvl" => self.st.par.list = Some((self.st.par.list.map_or(-1, |(list, _)| list), n.clamp(0, 8) as u8)),
            "prauth" => self.st.par_change.author = n,
            "prdate" => self.st.par_change.date = n as u32,
            _ => return self.tab_word(w, n) || self.side_word(w) || self.frame_word(w, n) || self.letter_place_word(w),
        }
        true
    }

    fn tab_word(&mut self, w: &str, n: i32) -> bool {
        let (align, leader) = &mut self.st.tab;
        match w {
            "tx" | "tb" => {
                let align = if w == "tb" { TabAlign::Bar } else { *align };
                let stop = TabStop { pos: points(n), align, leader: *leader };
                self.st.tab = (TabAlign::Left, TabLeader::None);
                let tabs = self.par().tabs.get_or_insert_default();
                if tabs.len() < MAX_TABS {
                    tabs.push(stop);
                }
            }
            "tqr" => *align = TabAlign::Right,
            "tqc" => *align = TabAlign::Center,
            "tqdec" => *align = TabAlign::Decimal,
            "tql" => *align = TabAlign::Left,
            "tldot" => *leader = TabLeader::Dot,
            "tlmdot" => *leader = TabLeader::MiddleDot,
            "tlhyph" => *leader = TabLeader::Hyphen,
            "tlul" | "tlth" | "tleq" => *leader = TabLeader::Underscore,
            _ => return false,
        }
        true
    }

    /// Which lines of the paragraph the words that come describe.
    fn side_word(&mut self, w: &str) -> bool {
        self.st.border = Some(Line::Para(match w {
            "brdrt" => TOP,
            "brdrl" => LEFT,
            "brdrb" => BOTTOM,
            "brdrr" => RIGHT,
            "brdrbtw" => BETWEEN,
            "box" => TOP | LEFT | BOTTOM | RIGHT,
            // the one beside the text, which is none here
            "brdrbar" => 0,
            _ => return false,
        }));
        true
    }

    /// Where the letters of a line are when they are not all as high.
    fn letter_place_word(&mut self, w: &str) -> bool {
        self.par().text_alignment = Some(match w {
            "faauto" => return true,
            "fahang" => TextAlignment::Top,
            "facenter" => TextAlignment::Center,
            "faroman" => TextAlignment::Baseline,
            "favar" | "fafixed" => TextAlignment::Bottom,
            _ => return false,
        });
        true
    }

    /// The frame around a paragraph, that of a drop cap too.
    fn frame_word(&mut self, w: &str, n: i32) -> bool {
        // the words the match below sets a frame with; a word that starts like one of them but is
        // not in the list (\absnoovrlp, \posrelh) must not make a frame, so the list comes first.
        // Keep it in step with the match.
        const FRAME_WORDS: &[&str] = &[
            "absw",
            "absh",
            "abslock",
            "phmrg",
            "phpg",
            "phcol",
            "pvmrg",
            "pvpg",
            "pvpara",
            "posx",
            "posnegx",
            "posy",
            "posnegy",
            "posxl",
            "posxc",
            "posxr",
            "posxi",
            "posxo",
            "posyt",
            "posyc",
            "posyb",
            "posyil",
            "posyin",
            "posyout",
            "dfrmtxt",
            "dfrmtxtx",
            "dfrmtxty",
            "dropcapli",
            "dropcapt",
        ];
        let at = points(n);
        // Word writes a wrap word on every paragraph, framed or not, so it makes no frame by
        // itself: it is kept until a frame word makes one, and a frame is what its wrap is.
        let wrap = match w {
            "nowrap" => Some("notBeside"),
            "overlay" => Some("none"),
            "wrapdefault" => Some("auto"),
            "wraparound" => Some("around"),
            "wraptight" => Some("tight"),
            "wrapthrough" => Some("through"),
            _ => None,
        };
        if let Some(wrap) = wrap {
            self.st.par.frame_wrap = Some(wrap);
            if let Some(frame) = self.par().frame.as_mut() {
                frame.wrap = wrap.into();
            }
            return true;
        }
        if !FRAME_WORDS.contains(&w) {
            return false;
        }
        let wrap = self.st.par.frame_wrap.unwrap_or("around");
        // RTF's own defaults: the column for the frame's x and the paragraph's margin for its y, where a file says nothing.
        let frame = self.par().frame.get_or_insert_with(|| TextFrame {
            h_anchor: "text".into(),
            v_anchor: "margin".into(),
            wrap: wrap.into(),
            ..TextFrame::default()
        });
        match w {
            "absw" => frame.w = (n > 0).then_some(at),
            "absh" => (frame.h, frame.h_exact) = ((n != 0).then_some(at.abs()), n < 0),
            "phmrg" => frame.h_anchor = "margin".into(),
            "phpg" => frame.h_anchor = "page".into(),
            "phcol" => frame.h_anchor = "text".into(),
            "pvmrg" => frame.v_anchor = "margin".into(),
            "pvpg" => frame.v_anchor = "page".into(),
            "pvpara" => frame.v_anchor = "text".into(),
            "posx" | "posnegx" => (frame.x, frame.x_align) = (at, None),
            "posy" | "posnegy" => (frame.y, frame.y_align) = (at, None),
            "posxl" => frame.x_align = Some("left".into()),
            "posxc" => frame.x_align = Some("center".into()),
            "posxr" => frame.x_align = Some("right".into()),
            "posxi" => frame.x_align = Some("inside".into()),
            "posxo" => frame.x_align = Some("outside".into()),
            "posyt" => frame.y_align = Some("top".into()),
            "posyc" => frame.y_align = Some("center".into()),
            "posyb" => frame.y_align = Some("bottom".into()),
            "posyil" => frame.y_align = Some("inline".into()),
            "posyin" => frame.y_align = Some("inside".into()),
            "posyout" => frame.y_align = Some("outside".into()),
            "abslock" => frame.anchor_lock = Some(n != 0),
            "dfrmtxt" => (frame.h_space, frame.v_space) = (at.max(0.0), at.max(0.0)),
            "dfrmtxtx" => frame.h_space = at.max(0.0),
            "dfrmtxty" => frame.v_space = at.max(0.0),
            // The drop cap says how many lines it has and whether it is in the margin, in either order.
            "dropcapli" => match u8::try_from(n).ok().filter(|n| (1..=10).contains(n)) {
                Some(lines) => frame.cap = Some(FrameCap { lines, margin: frame.cap.is_some_and(|cap| cap.margin) }),
                None => frame.cap = None,
            },
            "dropcapt" => frame.cap = Some(FrameCap { lines: frame.cap.map_or(3, |cap| cap.lines), margin: n == 2 }),
            _ => return false,
        }
        true
    }

    /// A word that says how the line that is being described is.
    pub(super) fn line_word(&mut self, w: &str, n: i32) -> bool {
        if let Some(style) = names::line_style(w) {
            // these say something more of a line that is there
            let more = matches!(w, "brdrsh" | "brdrframe");
            let none = style == BorderStyle::None;
            // a cell without a line says so, over the lines of its table
            let of_table = matches!(self.st.border, Some(Line::Cell(_) | Line::Row(_)));
            self.each_line(|line| {
                let there = line.filter(|line| line.style != BorderStyle::None);
                if none {
                    *line = of_table.then_some(NO_LINE);
                } else if !(more && there.is_some()) {
                    *line = Some(Border { style, ..there.unwrap_or(Border::single(0.5)) });
                }
            });
            return true;
        }
        match w {
            "brdrw" => {
                let width = (n as f32 / 20.0).clamp(0.25, 12.75);
                self.each_line(|line| line.iter_mut().for_each(|line| line.width = width));
            }
            "brsp" => {
                // those of a page are as far as its text
                let most = if matches!(self.st.border, Some(Line::Page(_))) { 720.0 } else { 31.0 };
                let space = points(n).clamp(0.0, most);
                self.each_line(|line| line.iter_mut().for_each(|line| line.space = space));
            }
            "brdrcf" => {
                let color = self.color(n);
                self.each_line(|line| line.iter_mut().for_each(|line| line.color = color));
            }
            _ => return false,
        }
        true
    }

    fn each_line(&mut self, change: impl Fn(&mut Option<Border>)) {
        let one = |borders: &mut Borders, side: usize| {
            if let Some(line) = side_of(borders, side) {
                change(line);
            }
        };
        match self.st.border {
            None => {}
            Some(Line::Char) => change(&mut self.chr().border),
            Some(Line::Para(sides)) => {
                let borders = self.par().borders.get_or_insert_default();
                (0..5).filter(|side| sides & (1 << side) != 0).for_each(|side| one(borders, side));
            }
            Some(Line::Cell(side)) => one(&mut self.story.cell.borders, side),
            Some(Line::Row(side)) => one(&mut self.story.row.borders, side),
            Some(Line::Page(side)) => one(self.section.props.page_borders.get_or_insert_default(), side),
        }
    }
}

/// A line that says that there is none, over a look that has one.
pub(super) const NO_LINE: Border = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0 };
