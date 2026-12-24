//! What the whole document has (its paper, its notes) and what each section has.

use std::fmt::Write as _;

use wordcraft_doc::props::{Border, TextDirection};
use wordcraft_doc::section::{DocGridType, HeaderSet, LineNumberRestart, NoteOptions, NotePos, NoteRestart, PageVAlign, SectionProps, SectionStart};

use super::{End, Words, Writer, names, twips};

/// Most columns whose widths are said.
const MAX_COLUMNS: usize = 45;

/// The words of the paper and its margins, the ones of a section with their own end.
fn paper(s: &SectionProps, end: &str, w: &mut Words) {
    let (width, height) = if end.is_empty() { ("paperw", "paperh") } else { ("pgw", "pgh") };
    for (word, length) in [
        (width, s.page_w),
        (height, s.page_h),
        ("margl", s.margin_left),
        ("margr", s.margin_right),
        ("margt", s.margin_top),
        ("margb", s.margin_bottom),
        ("gutter", s.gutter),
    ] {
        w.number(&format!("{word}{end}"), twips(length));
    }
    if s.page_w > s.page_h {
        w.word(if end.is_empty() { "landscape" } else { "lndscpsxn" });
    }
}

/// How the notes of a kind are numbered and where they are, in the words of the document or, with
/// `s` before them, of a section.
fn notes(options: NoteOptions, endnote: bool, start: &str, w: &mut Words) {
    let kind = if endnote { "aftn" } else { "ftn" };
    let number = names::NOTE_NUMBERS.iter().find(|(_, format)| *format == options.num_fmt).map_or("ar", |(end, _)| end);
    w.word(&format!("{start}{kind}n{number}"));
    w.number(&format!("{start}{kind}start"), i64::from(options.num_start));
    let restart = match options.num_restart {
        NoteRestart::Continuous => "rstcont",
        NoteRestart::EachSect => "restart",
        NoteRestart::EachPage if endnote => "rstcont",
        NoteRestart::EachPage => "rstpg",
    };
    w.word(&format!("{start}{kind}{restart}"));
}

impl<'a> Writer<'a> {
    /// The settings of the document. The words of its paper are those of its last section, as in a
    /// file of Word.
    pub(super) fn settings(&mut self, out: &mut String) {
        let doc = self.doc;
        let s = &doc.settings;
        let mut w = Words::default();
        paper(&doc.last_section, "", &mut w);
        let switches = [
            (s.even_odd_headers, "facingp"),
            (s.mirror_margins, "margmirror"),
            (s.gutter_at_top, "gutterprl"),
            (s.track_changes, "revisions"),
            (!s.sum_paragraph_spacing, "htmautsp"),
            (true, "widowctrl"),
        ];
        for (_, word) in switches.into_iter().filter(|(is, _)| *is) {
            w.word(word);
        }
        if let Some((_, level, word)) = names::PROTECTIONS.iter().find(|(mode, ..)| s.protection.as_deref() == Some(mode)) {
            w.word(word);
            w.number("enforceprot", 1);
            w.number("protlevel", i64::from(*level));
        }
        w.number("deftab", twips(s.default_tab));
        if s.auto_hyphenation {
            w.number("hyphauto", 1);
            w.number("hyphhotz", twips(s.hyphenation_zone));
            w.number("hyphcaps", i64::from(s.hyphenate_caps));
            w.number("hyphconsec", i64::from(s.consecutive_hyphen_limit));
        }
        let (foot, end) = (doc.note_options(&doc.last_section, false), doc.note_options(&doc.last_section, true));
        w.word(if foot.pos == NotePos::BeneathText { "ftntj" } else { "ftnbj" });
        w.word(if end.pos == NotePos::SectEnd { "aendnotes" } else { "aenddoc" });
        // with both kinds of note in it, each says which it is
        if self.notes == [true; 2] {
            w.number("fet", 2);
        }
        notes(foot, false, "", &mut w);
        notes(end, true, "", &mut w);
        w.number("viewkind", 1);
        let picture =
            s.page_picture.as_ref().and_then(|p| self.size_of(&p.media).and_then(|size| Some((p, size, self.pict(&p.media, size, [0.0; 4], "")?))));
        if s.page_color.is_some() || picture.is_some() {
            w.number("viewbksp", 1);
            let _ = write!(
                out,
                "{{\\*\\background{{\\shp{{\\*\\shpinst\\shpleft0\\shptop0\\shpright0\\shpbottom0\\shpfhdr0\\shpbxmargin\\shpbymargin\\shpwr0\\shpwrk0\\shpfblwtxt1\\shpz0\\shplid1025"
            );
            let color = s.page_color.map(|color| ("fillColor", super::objects::colorref(color)));
            for (name, value) in [("shapeType", 1), ("fFilled", 1), ("fLine", 0), ("fBackground", 1)].into_iter().chain(color) {
                let _ = write!(out, "{{\\sp{{\\sn {name}}}{{\\sv {value}}}}}");
            }
            if let Some((picture, (w, h), pict)) = picture {
                let kind = if picture.fill_type == "tile" { 2 } else { 3 };
                let _ = write!(out, "{{\\sp{{\\sn fillType}}{{\\sv {kind}}}}}{{\\sp{{\\sn fillBlip}}{{\\sv {pict}}}}}");
                // one that is not stretched says how large it is
                if picture.fill_type == "center" {
                    let (w, h) = ((w * 12700.0).round() as i64, (h * 12700.0).round() as i64);
                    for (name, value) in [("fillDztype", 1), ("fillWidth", w), ("fillHeight", h)] {
                        let _ = write!(out, "{{\\sp{{\\sn {name}}}{{\\sv {value}}}}}");
                    }
                }
            }
            out.push_str("}}}\n");
        }
        out.push_str(&w.0);
        out.push('\n');
    }

    /// The words of a section, and its headers and footers.
    pub(super) fn section(&mut self, s: &'a SectionProps) {
        (self.section, self.column) = (s, 0);
        let mut w = Words(String::from("\\sectd"));
        w.word(match s.start {
            SectionStart::Continuous => "sbknone",
            SectionStart::NextColumn => "sbkcol",
            SectionStart::NextPage => "sbkpage",
            SectionStart::EvenPage => "sbkeven",
            SectionStart::OddPage => "sbkodd",
        });
        w.word(if s.rtl { "rtlsect" } else { "ltrsect" });
        paper(s, "sxn", &mut w);
        w.number("headery", twips(s.header));
        w.number("footery", twips(s.footer));
        columns(s, &mut w);
        self.page_words(s, &mut w);
        let (foot, end) = (self.doc.note_options(s, false), self.doc.note_options(s, true));
        notes(foot, false, "s", &mut w);
        notes(end, true, "s", &mut w);
        if s.no_endnote != Some(true) {
            w.word("endnhere");
        }
        self.out.push_str(&w.0);
        self.out.push('\n');
        self.headers(&s.headers, "header", (0.0, s.header_gap));
        self.headers(&s.footers, "footer", (s.footer_gap, 0.0));
    }

    fn page_words(&mut self, s: &SectionProps, w: &mut Words) {
        w.word(match s.valign {
            PageVAlign::Top => "vertalt",
            PageVAlign::Center => "vertalc",
            PageVAlign::Justify => "vertalj",
            PageVAlign::Bottom => "vertalb",
        });
        if let Some(n) = s.page_num_start {
            w.word("pgnrestart");
            w.number("pgnstarts", i64::from(n));
        }
        let number = names::NUMBERS.iter().find(|(_, format)| *format == s.page_num_format).map_or("dec", |(end, _)| end);
        w.word(&format!("pgn{number}"));
        if s.title_page {
            w.word("titlepg");
        }
        match s.text_direction {
            TextDirection::Horizontal => {}
            TextDirection::Down => w.number("stextflow", 1),
            TextDirection::Up => w.number("stextflow", 2),
        }
        if let Some(lines) = &s.line_numbers {
            w.number("linemod", i64::from(lines.count_by.max(1)));
            w.number("linex", twips(lines.distance));
            w.number("linestarts", i64::from(lines.start));
            w.word(match lines.restart {
                LineNumberRestart::Page => "lineppage",
                LineNumberRestart::Section => "linerestart",
                LineNumberRestart::Continuous => "linecont",
            });
        }
        if let Some(b) = &s.page_borders {
            for (word, line) in [("pgbrdrt", b.top), ("pgbrdrl", b.left), ("pgbrdrb", b.bottom), ("pgbrdrr", b.right)] {
                if let Some(line) = line.filter(Border::is_visible) {
                    w.word(word);
                    self.border_words(line, w);
                }
            }
            w.number("pgbrdropt", 32);
        }
        match &s.doc_grid {
            Some(grid) if grid.kind != DocGridType::Default => {
                w.number("sectlinegrid", twips(grid.line_pitch));
                w.word(match grid.kind {
                    DocGridType::LinesAndChars => "sectspecifycl",
                    DocGridType::SnapToChars => "sectspecifygenN",
                    _ => "sectspecifyl",
                });
                if grid.kind != DocGridType::Lines {
                    w.number("sectexpand", i64::from(grid.char_space));
                }
            }
            _ => w.word("sectdefaultcl"),
        }
    }

    /// The headers, or the footers, that a section has and does not take from the one before. The
    /// room a file of OpenDocument has between them and the text is of their paragraphs.
    fn headers(&mut self, set: &HeaderSet, word: &str, room: (f32, f32)) {
        let width = self.section.text_width();
        // the first pages, the left ones and the right ones
        let facing = self.doc.settings.even_odd_headers;
        let ends = [
            (set.even.filter(|_| facing), "l", facing),
            (set.default, if facing { "r" } else { "" }, true),
            (set.first, "f", self.section.title_page),
        ];
        for (at, (part, end, shown)) in ends.into_iter().enumerate() {
            // the watermark is in every header there is, and in one of its own on pages without any
            let own = part.is_none() && shown && !self.marked.get(at).copied().unwrap_or(true);
            let mark = if word == "header" && (own || part.is_some()) { self.watermark() } else { None };
            if part.is_none() && mark.is_none() {
                continue;
            }
            if let Some(marked) = self.marked.get_mut(at).filter(|_| mark.is_some()) {
                *marked = true;
            }
            self.out.push_str(&format!("{{\\{word}{end} "));
            if let Some(mark) = mark {
                self.out.push_str(&format!("\\pard\\plain {mark}"));
            }
            match part {
                Some(id) => self.story(id, width, room, End::Par),
                None => self.out.push_str("\\par"),
            }
            self.out.push_str("}\n");
        }
    }
}

fn columns(s: &SectionProps, w: &mut Words) {
    let columns = &s.columns;
    if columns.count <= 1 {
        return;
    }
    w.number("cols", i64::from(columns.count));
    w.number("colsx", twips(columns.space));
    let many = usize::try_from(columns.count).unwrap_or(usize::MAX);
    if many <= MAX_COLUMNS && columns.widths.len() == many && columns.widths.iter().all(|(width, _)| twips(*width) > 0) {
        for (i, (width, gap)) in columns.widths.iter().enumerate() {
            w.number("colno", i as i64 + 1);
            w.number("colw", twips(*width));
            w.number("colsr", twips(*gap));
        }
    }
    if columns.separator {
        w.word("linebetcol");
    }
}
