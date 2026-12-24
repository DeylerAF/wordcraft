//! Paragraphs, runs of letters, and what stands among them.

use wordcraft_doc::numbering::LevelSuffix;
use wordcraft_doc::para::{COLUMN_BREAK, NoteKind, OBJ, PAGE_BREAK, PTabAlign};
use wordcraft_doc::props::{Align, Border, CharProps, LineSpacing, NumRef, ParaProps, TabAlign, TabLeader, TabStop, TextColor, VertAlign};
use wordcraft_doc::resolve::{ResolvedChar, ResolvedPara};
use wordcraft_doc::{InlineObject, Paragraph, bidi, link};

use super::{End, Place, Words, Writer, esc, half_points, is_hidden, iso_to_dttm, names, twips};

/// Most of a paragraph's tab stops that are written for the ones it has without saying them.
const MAX_STOPS: u16 = 40;

/// About how high a line is, and a capital letter, in parts of the size of the letters.
const LINE: f32 = 1.15;
const CAPITAL: f32 = 0.7;
/// Where the feet of the letters are in a line whose height is given, and in one that is as high as
/// they need, in parts of the line and of their size.
const FEET_OF_LINE: f32 = 0.8;
const FEET: f32 = 0.9;

/// The kinds of letters that have fonts of their own.
#[derive(Clone, Copy)]
pub(super) struct Scripts {
    complex: bool,
    asian: bool,
}

impl Scripts {
    pub(super) const NONE: Scripts = Scripts { complex: false, asian: false };
    pub(super) const ALL: Scripts = Scripts { complex: true, asian: true };

    fn of(text: &str) -> Scripts {
        Scripts { complex: text.chars().any(bidi::is_complex_script), asian: text.chars().any(is_asian) }
    }
}

/// Whether `c` takes the font of the letters of East Asia.
fn is_asian(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

/// Whether something of a look has to be said: what the words before give is something else, or
/// its style has something else.
macro_rules! differs {
    ($look:expr, $from:expr, $style:expr, $($field:ident),+) => {
        $($look.$field != $from.$field || $style.is_some_and(|s| s.$field != $look.$field))||+
    };
}

impl Writer<'_> {
    /// The words of the look `c` of letters, where `from` is what the words before them give and
    /// `style` what their style has. `scripts` says which of the fonts that are not those of Latin
    /// letters matter.
    pub(super) fn char_words(&mut self, c: &ResolvedChar, from: &ResolvedChar, style: Option<&ResolvedChar>, scripts: Scripts, w: &mut Words) {
        self.font_words(c, from, style, scripts, w);
        self.line_words(c, from, style, w);
        self.color_words(c, from, style, w);
        let switches = [
            (differs!(c, from, style, caps), c.caps, "caps", "caps0"),
            (differs!(c, from, style, small_caps), c.small_caps, "scaps", "scaps0"),
            (differs!(c, from, style, hidden), c.hidden, "v", "v0"),
            (differs!(c, from, style, outline), c.outline, "outl", "outl0"),
            (differs!(c, from, style, shadow), c.shadow, "shad", "shad0"),
            (differs!(c, from, style, emboss), c.emboss, "embo", "embo0"),
            (differs!(c, from, style, engrave), c.engrave, "impr", "impr0"),
        ];
        for (_, is, on, off) in switches.into_iter().filter(|(said, ..)| *said) {
            w.switch(is, on, off);
        }
        if differs!(c, from, style, vert_align) {
            w.word(match c.vert_align {
                VertAlign::Baseline => "nosupersub",
                VertAlign::Superscript => "super",
                VertAlign::Subscript => "sub",
            });
        }
        if differs!(c, from, style, position) {
            w.number(if c.position < 0.0 { "dn" } else { "up" }, half_points(c.position.abs()));
        }
        if differs!(c, from, style, spacing) {
            w.number("expnd", (f64::from(c.spacing) * 4.0).round() as i64);
            w.number("expndtw", twips(c.spacing));
        }
        if differs!(c, from, style, scale) {
            w.number("charscalex", c.scale.round() as i64);
        }
        if differs!(c, from, style, kern) {
            w.number("kerning", half_points(c.kern));
        }
        if differs!(c, from, style, emphasis) {
            w.word(names::EMPHASIS.iter().find(|(_, mark)| *mark == c.emphasis).map_or("accnone", |(word, _)| word));
        }
        if differs!(c, from, style, lang)
            && let Some(lang) = c.lang.as_deref().and_then(names::lcid)
        {
            w.number("lang", i64::from(lang));
            w.number("langnp", i64::from(lang));
        }
        if differs!(c, from, style, no_proof) {
            w.switch(c.no_proof, "noproof", "noproof0");
        }
    }

    /// The fonts, the sizes and the weights: those of the letters, and those of a complex script
    /// (`\af`…), which change places in letters that are said to be of one.
    fn font_words(&mut self, c: &ResolvedChar, from: &ResolvedChar, style: Option<&ResolvedChar>, scripts: Scripts, w: &mut Words) {
        let is_complex = c.rtl || c.cs;
        let other = [(&c.font_cs, c.size_cs, c.bold_cs, c.italic_cs), (&c.font, c.size, c.bold, c.italic)];
        let [associated, own] = if is_complex { [other[1], other[0]] } else { other };
        let of_style = style.is_some_and(|s| (&s.font_cs, s.size_cs, s.bold_cs, s.italic_cs) != other[0]);
        if is_complex || scripts.complex || of_style {
            w.word(if is_complex { "ltrch" } else { "rtlch" });
            let font = self.font(associated.0);
            w.number("af", font);
            w.number("afs", half_points(associated.1));
            w.switch(associated.2, "ab", "ab0");
            w.switch(associated.3, "ai", "ai0");
            w.word(if is_complex { "rtlch" } else { "ltrch" });
        }
        if (scripts.asian && c.font_ea != from.font_ea || style.is_some_and(|s| s.font_ea != c.font_ea))
            && let Some(name) = &c.font_ea
        {
            let font = self.font(name);
            w.word("dbch");
            w.number("af", font);
            w.word("loch");
        }
        if is_complex || differs!(c, from, style, font) {
            let font = self.font(own.0);
            w.number("f", font);
        }
        if is_complex || differs!(c, from, style, size) {
            w.number("fs", half_points(own.1));
        }
        if differs!(c, from, style, bold) || (is_complex && own.2) {
            w.switch(own.2, "b", "b0");
        }
        if differs!(c, from, style, italic) || (is_complex && own.3) {
            w.switch(own.3, "i", "i0");
        }
    }

    fn line_words(&mut self, c: &ResolvedChar, from: &ResolvedChar, style: Option<&ResolvedChar>, w: &mut Words) {
        if differs!(c, from, style, underline) {
            w.word(names::underline_word(c.underline));
        }
        if differs!(c, from, style, underline_color) {
            let color = c.underline_color.map_or(0, |color| self.color(color));
            w.number("ulc", color);
        }
        if differs!(c, from, style, strike) {
            w.switch(c.strike, "strike", "strike0");
        }
        if differs!(c, from, style, double_strike) {
            w.number("striked", i64::from(c.double_strike));
        }
        if differs!(c, from, style, border) {
            w.word("chbrdr");
            match c.border {
                Some(border) => self.border_words(border, w),
                None => w.word("brdrnone"),
            }
        }
    }

    fn color_words(&mut self, c: &ResolvedChar, from: &ResolvedChar, style: Option<&ResolvedChar>, w: &mut Words) {
        if differs!(c, from, style, color) {
            let color = match c.color {
                TextColor::Auto => 0,
                TextColor::Rgb(color) => self.color(color),
            };
            w.number("cf", color);
        }
        if differs!(c, from, style, highlight) {
            let color = c.highlight.map_or(0, |color| self.color(color));
            w.number("highlight", color);
        }
        if differs!(c, from, style, shading) {
            let color = c.shading.map_or(0, |color| self.color(color));
            w.number("chcbpat", color);
        }
    }

    /// How a line is drawn, after the word that says which one it is.
    pub(super) fn border_words(&mut self, border: Border, w: &mut Words) {
        w.word(names::line_word(border.style));
        w.number("brdrw", twips(border.width).clamp(5, 255));
        if border.space > 0.0 {
            w.number("brsp", twips(border.space));
        }
        if let Some(color) = border.color {
            let color = self.color(color);
            w.number("brdrcf", color);
        }
    }

    /// The words of the look `p` of a paragraph, its list and its style apart.
    pub(super) fn para_words(&mut self, p: &ResolvedPara, from: &ResolvedPara, style: Option<&ResolvedPara>, w: &mut Words) {
        if differs!(p, from, style, bidi) {
            w.switch(p.bidi, "rtlpar", "ltrpar");
        }
        if differs!(p, from, style, align, bidi) {
            w.word(match p.align.visual(p.bidi) {
                Align::Left => "ql",
                Align::Center => "qc",
                Align::Right => "qr",
                Align::Justify => "qj",
                Align::Distribute => "qd",
            });
        }
        if differs!(p, from, style, indent_left, indent_right, indent_first, bidi) {
            let (left, right) = p.visual_indents();
            w.number("fi", twips(p.indent_first));
            w.number("li", twips(left));
            w.number("ri", twips(right));
            w.number("lin", twips(p.indent_left));
            w.number("rin", twips(p.indent_right));
        }
        self.spacing_words(p, from, style, w);
        let switches = [
            (p.contextual_spacing, "contextualspace"),
            (p.mirror_indents, "indmirror"),
            (p.keep_lines, "keep"),
            (p.keep_next, "keepn"),
            (p.page_break_before, "pagebb"),
            (p.widow_control, "widctlpar"),
            (!p.widow_control, "nowidctlpar"),
            (p.suppress_line_numbers, "noline"),
            (p.suppress_hyphens, "hyphpar0"),
            (p.adjust_right_indent, "adjustright"),
            (!p.kinsoku, "nocwrap"),
            (!p.word_wrap, "nowwrap"),
            (!p.overflow_punct, "nooverflow"),
            (p.auto_space_de, "aspalpha"),
            (p.auto_space_dn, "aspnum"),
            (!p.snap_to_grid, "nosnaplinegrid"),
        ];
        // these have no word for what a paragraph has not
        for (_, word) in switches.into_iter().filter(|(is, _)| *is) {
            w.word(word);
        }
        if differs!(p, from, style, outline_level) {
            w.number("outlinelevel", p.outline_level.map_or(9, i64::from));
        }
        for stop in &p.tabs {
            tab_words(stop, w);
        }
        self.box_words(p, style, w);
        frame_words(p, w);
    }

    fn spacing_words(&mut self, p: &ResolvedPara, from: &ResolvedPara, style: Option<&ResolvedPara>, w: &mut Words) {
        if differs!(p, from, style, space_before, before_auto) {
            w.number("sb", twips(p.space_before));
            // only where it is, or its style has it: LibreOffice reads any of them as automatic
            if p.before_auto || style.is_some_and(|s| s.before_auto) {
                w.number("sbauto", i64::from(p.before_auto));
            }
        }
        if differs!(p, from, style, space_after, after_auto) {
            w.number("sa", twips(p.space_after));
            if p.after_auto || style.is_some_and(|s| s.after_auto) {
                w.number("saauto", i64::from(p.after_auto));
            }
        }
        if differs!(p, from, style, line_spacing) {
            let (height, of_lines) = match p.line_spacing {
                LineSpacing::Multiple(lines) => ((f64::from(lines) * 240.0).round() as i64, 1),
                LineSpacing::AtLeast(points) => (twips(points), 0),
                // none is said of a line of no height
                LineSpacing::Exactly(points) => (-twips(points).max(14), 0),
            };
            w.number("sl", height);
            w.number("slmult", of_lines);
        }
    }

    /// The lines around a paragraph and the colour behind it.
    fn box_words(&mut self, p: &ResolvedPara, style: Option<&ResolvedPara>, w: &mut Words) {
        let has = p.borders.unwrap_or_default();
        let of_style = style.and_then(|s| s.borders).unwrap_or_default();
        let sides = [
            ("brdrt", has.top, of_style.top),
            ("brdrl", has.left, of_style.left),
            ("brdrb", has.bottom, of_style.bottom),
            ("brdrr", has.right, of_style.right),
            ("brdrbtw", has.between, of_style.between),
        ];
        for (word, line, of_style) in sides {
            if let Some(line) = line.filter(Border::is_visible) {
                w.word(word);
                self.border_words(line, w);
            } else if of_style.is_some_and(|line| line.is_visible()) {
                w.word(word);
                w.word("brdrnone");
            }
        }
        if p.shading.is_some() || style.is_some_and(|s| s.shading.is_some()) {
            let color = p.shading.map_or(0, |color| self.color(color));
            w.number("cbpat", color);
        }
    }

    /// The look of a paragraph as the page has it: with the indents of its list, and the spaces a
    /// file of OpenDocument keeps inside lines that are not there.
    pub(super) fn look(&self, p: &ParaProps, table: Option<&ParaProps>) -> ResolvedPara {
        let styles = &self.doc.styles;
        let mut look = styles.resolve_para_in(p, table);
        let set = |points: Option<f32>, chars: Option<f32>| points.is_some() || chars.is_some_and(|c| c != 0.0);
        let own = (set(p.indent_left, p.indent_left_chars), set(p.indent_first, p.indent_first_chars));
        if let Some(level) = look.numbering.and_then(|n| self.doc.numbering.level(n.num, n.level)) {
            let of_style = if p.numbering.is_some() { (false, false) } else { styles.indents_over_list(p.style.as_deref().unwrap_or("Normal")) };
            if !own.0 && !of_style.0 {
                look.indent_left = level.indent;
            }
            if !own.1 && !of_style.1 {
                look.indent_first = -level.hanging;
            }
        } else if p.numbering.is_some_and(|n| n.num == 0) {
            if !own.0 {
                look.indent_left = 0.0;
            }
            if !own.1 {
                look.indent_first = 0.0;
            }
        }
        if self.doc.settings.odf.is_some() {
            let [top, left, bottom, right] = look.padding;
            let (start, end) = if look.bidi { (right, left) } else { (left, right) };
            look.space_before += top;
            look.space_after += bottom;
            look.indent_left += start;
            look.indent_right += end;
        }
        look
    }

    /// What `\pard` gives.
    pub(super) fn pard() -> ResolvedPara {
        let own = ParaProps { widow_control: Some(false), ..ParaProps::default() };
        wordcraft_doc::styles::StyleSheet::empty().resolve_para(&own)
    }

    pub(super) fn list_words(&mut self, now: Option<NumRef>, of_style: Option<NumRef>, w: &mut Words) {
        match now {
            Some(n) => {
                let list = self.list(n.num);
                w.number("ls", list);
                w.number("ilvl", i64::from(n.level.min(8)));
            }
            None if of_style.is_some() => w.number("ls", 0),
            None => {}
        }
    }

    /// The label of a paragraph of a list, for a reader that makes none of its own.
    fn label(&mut self, p: &Paragraph, n: NumRef, table: Option<&CharProps>) {
        let Some((label, level)) = self.counters.next_label(&self.doc.numbering, n.num, n.level) else { return };
        let mark = CharProps { ins: None, del: None, fmt_change: None, link: None, hidden: None, ..p.mark.clone() };
        let look = self.doc.styles.resolve_char_in(p.props.style.as_deref(), table, &mark.overlaid(&level.chr));
        let mut w = Words::default();
        let plain = self.plain.clone();
        self.char_words(&look, &plain, None, Scripts::of(&label), &mut w);
        let after = match level.suffix {
            LevelSuffix::Tab => "\\tab ",
            LevelSuffix::Space => " ",
            LevelSuffix::Nothing => "",
        };
        self.out.push_str(&format!("{{\\listtext\\pard\\plain{} {}{after}}}", w.0, esc(&label)));
    }

    pub(super) fn paragraph(&mut self, p: &Paragraph, place: Place, end: End) {
        if let Some((letter, rest)) = self.large_letter(p) {
            let (above, below) = place.room;
            self.paragraph(&letter, Place { room: (above, 0.0), ..place }, End::Par);
            return self.paragraph(&rest, Place { room: (0.0, below), ..place }, end);
        }
        let doc = self.doc;
        self.width = place.width;
        let (of_table, letters) = place.table.map_or((None, None), |(p, c)| (Some(p), Some(c)));
        let id = p.props.style.as_deref().unwrap_or("Normal");
        let mut look = self.look(&p.props, of_table);
        let style = self.look(&ParaProps { style: p.props.style.clone(), ..ParaProps::default() }, None);
        look.space_before += place.room.0;
        look.space_after += place.room.1;
        self.stops(p, place.width, &mut look);
        let mut w = Words(String::from("\\pard\\plain"));
        self.in_table(place, &mut w);
        let number = self.style(id);
        w.number("s", number);
        let pard = Self::pard();
        self.para_words(&look, &pard, Some(&style), &mut w);
        self.list_words(look.numbering, style.numbering, &mut w);
        if let Some(change) = &p.props.fmt_change {
            let old = self.look(&change.old, of_table);
            let mut before = Words::default();
            self.para_words(&old, &pard, Some(&look), &mut before);
            self.list_words(old.numbering, look.numbering, &mut before);
            w.0.push_str(&format!("{{\\*\\oldpprops{}}}", before.0));
            self.revision(change.rev, "prauth", "prdate", &mut w);
        }
        self.out.push_str(&w.0);
        self.out.push(' ');
        if let Some(n) = look.numbering {
            self.label(p, n, letters);
        }
        let of_style = doc.styles.resolve_char_in(p.props.style.as_deref(), letters, &CharProps::default());
        self.runs(p, letters, &of_style);
        self.end(p, letters, &of_style, end);
        self.out.push('\n');
    }

    /// A paragraph that begins with a large letter as the two it is in RTF: the letter in a frame of
    /// its own, as high as its lines, and the rest.
    fn large_letter(&self, p: &Paragraph) -> Option<(Paragraph, Paragraph)> {
        let look = self.doc.styles.resolve_para(&p.props);
        let first = p.text.chars().next().filter(|c| !c.is_whitespace() && !matches!(*c, OBJ | PAGE_BREAK | COLUMN_BREAK))?;
        if look.drop_cap == 0 || look.numbering.is_some() || p.text.len() == first.len_utf8() {
            return None;
        }
        let mut letter = p.clone();
        let mut rest = letter.split_off(first.len_utf8()).ok()?;
        rest.props.drop_cap = Some(0);
        rest.section = p.section.clone();
        letter.section = None;
        let size = self.doc.styles.resolve_char(p.props.style.as_deref(), &letter.runs.first()?.props).size;
        let line = match look.line_spacing {
            LineSpacing::Multiple(lines) => size * LINE * lines,
            LineSpacing::AtLeast(points) => points.max(size * LINE),
            LineSpacing::Exactly(points) => points,
        };
        // from the top of the letters of the first line to the feet of those of the last
        let (lines, before) = (f32::from(look.drop_cap), line * f32::from(look.drop_cap - 1));
        let large = size + before / CAPITAL;
        let lower = before + size * FEET - line * lines * FEET_OF_LINE;
        for props in letter.runs.iter_mut().map(|r| &mut r.props).chain([&mut letter.mark]) {
            props.size = Some((large * 2.0).round() / 2.0);
            props.position = Some(-(lower.max(0.0) * 2.0).round() / 2.0);
            if look.drop_cap_font.is_some() {
                props.font.clone_from(&look.drop_cap_font);
            }
        }
        letter.props.drop_cap = Some(look.drop_cap);
        letter.props.line_spacing = Some(LineSpacing::Exactly(line * lines));
        letter.props.keep_next = Some(true);
        Some((letter, rest))
    }

    pub(super) fn in_table(&mut self, place: Place, w: &mut Words) {
        if place.depth > 0 {
            w.word("intbl");
        }
        if place.depth > 1 {
            w.number("itap", place.depth as i64);
        }
    }

    /// The tab stops as RTF has them, all of them measured from the margin. A tab to a place of
    /// the line becomes one to a stop of its paragraph.
    fn stops(&self, p: &Paragraph, width: f32, look: &mut ResolvedPara) {
        let every = self.doc.settings.default_tab;
        if self.doc.settings.odf.is_some_and(|odf| odf.tabs_from_indent) && look.indent_left.abs() > 0.05 {
            let from = look.indent_left;
            look.tabs.iter_mut().for_each(|t| t.pos += from);
            // and so are the ones a paragraph has that says none
            if ((look.numbering.is_some() && look.indent_first > -1.0) || p.text.contains('\t')) && every.is_finite() && every >= 1.0 {
                let last = look.tabs.last().map_or(from, |t| t.pos);
                let stops = (1..=MAX_STOPS).map(|n| from + every * n as f32).filter(|pos| *pos > last + 0.5 && *pos < width);
                look.tabs.extend(stops.map(|pos| TabStop { pos, align: TabAlign::Left, leader: TabLeader::None }));
            }
        }
        for object in &p.objects {
            let InlineObject::PositionalTab { align, leader, .. } = object else { continue };
            let (pos, align) = match align {
                PTabAlign::Left => continue,
                PTabAlign::Center => (width / 2.0, TabAlign::Center),
                PTabAlign::Right => (width, TabAlign::Right),
            };
            if pos > 0.0 && !look.tabs.iter().any(|t| (t.pos - pos).abs() < 0.5) {
                look.tabs.push(TabStop { pos, align, leader: *leader });
            }
        }
        look.tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    }

    /// The paragraph's mark: what ends it, in the look and with the tracked change it has.
    fn end(&mut self, p: &Paragraph, table: Option<&CharProps>, of_style: &ResolvedChar, end: End) {
        let word = match end {
            End::Par => "\\par",
            End::Cell => "\\cell",
            End::Nested => "\\nestcell",
            End::Section => "\\sect",
            End::Story => return,
        };
        let mark = CharProps { link: None, ..p.mark.clone() };
        let words = self.run_words(&mark, p.props.style.as_deref(), table, of_style, Scripts::NONE);
        if words.is_empty() {
            self.out.push_str(word);
        } else {
            self.out.push_str(&format!("{{{words}{word}}}"));
        }
        if end == End::Nested {
            self.out.push_str("{\\nonesttables\\par}");
        }
    }

    /// The words of a run: its tracked changes and its look.
    fn run_words(&mut self, props: &CharProps, style: Option<&str>, table: Option<&CharProps>, of_style: &ResolvedChar, scripts: Scripts) -> String {
        let styles = &self.doc.styles;
        let look = styles.resolve_char_in(style, table, props);
        let mut w = Words::default();
        if let Some(change) = &props.fmt_change {
            let old = CharProps { link: props.link.clone(), ins: None, del: None, ..change.old.clone() };
            let old = styles.resolve_char_in(style, table, &old);
            let mut before = Words::default();
            self.char_words(&old, &look, None, scripts, &mut before);
            self.revision(change.rev, "crauth", "crdate", &mut before);
            w.0.push_str(&format!("{{\\*\\oldcprops{}}}", before.0));
        }
        if let Some(rev) = props.ins {
            w.word("revised");
            self.revision(rev, "revauth", "revdttm", &mut w);
        }
        if let Some(rev) = props.del {
            w.word("deleted");
            self.revision(rev, "revauthdel", "revdttmdel", &mut w);
        }
        let mut of_style = of_style.clone();
        if let Some(id) = props.style.as_deref().filter(|id| self.doc.styles.get(id).is_some()) {
            let number = self.style(id);
            w.number("cs", number);
            of_style = self.doc.styles.resolve_char_in(style, table, &CharProps { style: Some(id.to_string()), ..CharProps::default() });
        }
        let plain = self.plain.clone();
        self.char_words(&look, &plain, Some(&of_style), scripts, &mut w);
        w.0
    }

    fn runs(&mut self, p: &Paragraph, table: Option<&CharProps>, of_style: &ResolvedChar) {
        let style = p.props.style.as_deref();
        let mut opened: Option<String> = None;
        for (range, props) in p.run_ranges() {
            let Some(text) = p.text.get(range.clone()) else { continue };
            let words = self.run_words(props, style, table, of_style, Scripts::of(text));
            let hidden = is_hidden(self.doc, props);
            let link = props.link.as_ref().filter(|l| link::is_safe_href(l));
            let mut at = range.start;
            for piece in text.split_inclusive(OBJ) {
                let letters = piece.strip_suffix(OBJ);
                let shown = letters.unwrap_or(piece);
                if !shown.is_empty() {
                    self.link(link, &mut opened);
                    self.out.push_str(&group(&words, &esc(shown)));
                }
                at += piece.len();
                if letters.is_some()
                    && let Some(object) = p.object_at(at - OBJ.len_utf8())
                {
                    // the groups of a link and of a field that begins or ends inside it would cross
                    let keeps = !matches!(object, InlineObject::FieldStart { .. } | InlineObject::FieldEnd);
                    self.link(link.filter(|_| keeps), &mut opened);
                    self.object(object, &words, hidden);
                }
            }
        }
        self.link(None, &mut opened);
    }

    /// Ends the link that is open and begins `wanted`, unless they are the same.
    fn link(&mut self, wanted: Option<&String>, opened: &mut Option<String>) {
        if wanted == opened.as_ref() {
            return;
        }
        if opened.take().is_some() {
            self.out.push_str("}}");
        }
        if let Some(target) = wanted {
            // In a field's quotes `\\` is one backslash, and a quote is told as `%22`.
            let quoted = |t: &str| esc(&t.replace('\\', "\\\\").replace('"', "%22"));
            let (address, place) = target.split_once('#').map_or((target.as_str(), None), |(a, p)| (a, Some(p)));
            let mut code = String::from("HYPERLINK");
            if !address.is_empty() || place.is_none() {
                code.push_str(&format!(" \"{}\"", quoted(address)));
            }
            if let Some(place) = place {
                code.push_str(&format!(" {} \"{}\"", esc("\\l"), quoted(place)));
            }
            self.out.push_str(&format!("{{\\field{{\\*\\fldinst {{{code}}}}}{{\\fldrslt "));
            *opened = Some(target.clone());
        }
    }

    /// Ends the fields of this story that are open, but `keep` of them.
    pub(super) fn end_fields(&mut self, keep: usize) {
        while self.fields > keep {
            self.out.push_str("}}");
            self.fields -= 1;
        }
    }

    fn object(&mut self, object: &InlineObject, words: &str, hidden: bool) {
        let text = |t: &str| if t.is_empty() { String::new() } else { group(words, &esc(t)) };
        let field = |instr: &str, locked: bool, dirty: bool| {
            let state = [(locked, "\\fldlock"), (dirty, "\\flddirty")].into_iter().filter(|(is, _)| *is).map(|(_, w)| w).collect::<String>();
            format!("{{\\field{state}{{\\*\\fldinst {}}}{{\\fldrslt ", group(words, &esc(instr)))
        };
        match object {
            InlineObject::Field { instr, result, locked, dirty, .. } => {
                let code = field(instr, *locked, *dirty);
                self.out.push_str(&format!("{code}{}}}}}", text(result)));
            }
            InlineObject::FieldStart { instr, locked, dirty } => {
                self.out.push_str(&field(instr, *locked, *dirty));
                self.fields += 1;
            }
            InlineObject::FieldEnd => {
                if self.fields > 0 {
                    self.end_fields(self.fields - 1);
                }
            }
            InlineObject::NoteRef { kind, id, custom } => self.note(*kind, *id, custom, words, hidden),
            InlineObject::BookmarkStart { name } => self.out.push_str(&format!("{{\\*\\bkmkstart {}}}", esc(name))),
            InlineObject::BookmarkEnd { name } => self.out.push_str(&format!("{{\\*\\bkmkend {}}}", esc(name))),
            InlineObject::CommentStart { id } if self.open.is_empty() => self.out.push_str(&format!("{{\\*\\atrfstart {id}}}")),
            InlineObject::CommentEnd { id } if self.open.is_empty() => self.comment(*id),
            InlineObject::Equation { linear, .. } => self.out.push_str(&text(linear)),
            InlineObject::Ruby { base, .. } => self.out.push_str(&text(base)),
            InlineObject::PositionalTab { .. } => self.out.push_str(&format!("{{{words}\\tab}}")),
            _ if object.is_drawing() && !hidden => self.drawing(object, words),
            _ => {}
        }
    }

    /// The mark of a note and, where it stands in the text, the note.
    fn note(&mut self, kind: NoteKind, id: u32, custom: &str, words: &str, hidden: bool) {
        let mark = if custom.is_empty() { format!("{{{words}\\chftn}}") } else { group(words, &esc(custom)) };
        if self.open.last() == Some(&id) {
            return self.out.push_str(&mark);
        }
        // a note of a note is none, and one in hidden text goes with it
        if hidden || !self.open.is_empty() || !self.doc.parts.contains_key(&id) {
            return;
        }
        let endnote = kind == NoteKind::Endnote;
        self.notes[usize::from(endnote)] = true;
        self.out.push_str(&format!("{mark}{{\\footnote{}\n", if endnote { "\\ftnalt" } else { "" }));
        self.story(id, 468.0, (0.0, 0.0), End::Story);
        self.out.push('}');
    }

    /// The end of the text a comment is about; the first time, the comment as well.
    fn comment(&mut self, id: u32) {
        self.out.push_str(&format!("{{\\*\\atrfend {id}}}"));
        let Some(comment) = self.doc.comments.get(&id) else { return };
        if !self.annotated.insert(id) {
            return;
        }
        self.out.push_str(&format!(
            "{{\\*\\atnid {}}}{{\\*\\atnauthor {}}}\\chatn{{\\*\\annotation{{\\*\\atnref {id}}}",
            esc(&comment.initials),
            esc(&comment.author)
        ));
        if let Some(date) = iso_to_dttm(&comment.date) {
            self.out.push_str(&format!("{{\\*\\atndate {}}}", date as i32));
        }
        if let Some(parent) = comment.parent {
            self.out.push_str(&format!("{{\\*\\atnparent {parent}}}"));
        }
        self.out.push('\n');
        self.story(comment.part, 468.0, (0.0, 0.0), End::Story);
        self.out.push('}');
    }
}

/// `text`, which is RTF already, with the look `words` say.
fn group(words: &str, text: &str) -> String {
    if words.is_empty() { format!("{{{text}}}") } else { format!("{{{words} {text}}}") }
}

/// A tab stop: what it does to the text, what fills the gap, and where it is.
pub(super) fn tab_words(stop: &TabStop, w: &mut Words) {
    match stop.leader {
        TabLeader::None => {}
        TabLeader::Dot => w.word("tldot"),
        TabLeader::Hyphen => w.word("tlhyph"),
        TabLeader::Underscore => w.word("tlul"),
        TabLeader::MiddleDot => w.word("tlmdot"),
    }
    match stop.align {
        TabAlign::Left | TabAlign::Clear => {}
        TabAlign::Center => w.word("tqc"),
        TabAlign::Right => w.word("tqr"),
        TabAlign::Decimal => w.word("tqdec"),
        TabAlign::Bar => return w.number("tb", twips(stop.pos)),
    }
    w.number("tx", twips(stop.pos));
}

/// The place of a frame around the paragraph, or of its large first letter.
fn frame_words(p: &ResolvedPara, w: &mut Words) {
    if p.drop_cap > 0 {
        w.word("pvpara");
        w.number("dfrmtxtx", twips(p.drop_cap_distance));
        w.number("dropcapli", i64::from(p.drop_cap));
        w.number("dropcapt", if p.drop_cap_margin { 2 } else { 1 });
        w.word("wraparound");
    }
    let Some(frame) = &p.frame else { return };
    if let Some(width) = frame.w {
        w.number("absw", twips(width));
    }
    if let Some(height) = frame.h {
        w.number("absh", if frame.h_exact { -twips(height) } else { twips(height) });
    }
    w.word(match frame.h_anchor.as_str() {
        "margin" => "phmrg",
        "page" => "phpg",
        _ => "phcol",
    });
    match frame.x_align.as_deref() {
        Some("center") => w.word("posxc"),
        Some("right") => w.word("posxr"),
        Some("inside") => w.word("posxi"),
        Some("outside") => w.word("posxo"),
        Some("left") => w.word("posxl"),
        _ => w.number(if frame.x < 0.0 { "posnegx" } else { "posx" }, twips(frame.x)),
    }
    w.word(match frame.v_anchor.as_str() {
        "margin" => "pvmrg",
        "page" => "pvpg",
        _ => "pvpara",
    });
    match frame.y_align.as_deref() {
        Some("top") => w.word("posyt"),
        Some("center") => w.word("posyc"),
        Some("bottom") => w.word("posyb"),
        Some("inside") => w.word("posyin"),
        Some("outside") => w.word("posyout"),
        Some("inline") => w.word("posyil"),
        _ => w.number(if frame.y < 0.0 { "posnegy" } else { "posy" }, twips(frame.y)),
    }
    w.number("dfrmtxtx", twips(frame.h_space));
    w.number("dfrmtxty", twips(frame.v_space));
    match frame.wrap.as_str() {
        "none" => w.word("overlay"),
        "notBeside" => w.word("nowrap"),
        "tight" => w.word("wraptight"),
        "through" => w.word("wrapthrough"),
        "around" => w.word("wraparound"),
        _ => w.word("wrapdefault"),
    }
}
