//! The stylesheet.

use std::collections::HashMap;
use std::sync::Arc;

use wordcraft_doc::props::{CharProps, NumRef, ParaProps};
use wordcraft_doc::resolve::{ResolvedChar, ResolvedPara};
use wordcraft_doc::styles::{Style, StyleKind, StyleSheet, UNNAMED_FONT};

use super::state::{MAX_ENTRIES, MAX_NAME, ParaState};
use super::{Reader, names, over};

/// The number of no style.
const NONE: i32 = 222;
/// The size of letters that do not say theirs.
const SIZE: f32 = 12.0;

/// An entry, as the file has it.
#[derive(Clone, Debug, Default)]
struct Entry {
    number: i32,
    kind: StyleKind,
    /// Of a section or of a table, which are left out.
    other: bool,
    name: String,
    based_on: Option<i32>,
    next: Option<i32>,
    linked: Option<i32>,
    chr: Arc<CharProps>,
    par: ParaState,
    quick: bool,
    hidden: bool,
    locked: bool,
    priority: Option<u32>,
}

/// The look of a style: of its paragraphs and of their letters.
pub(super) type Look = Arc<(ResolvedPara, ResolvedChar)>;

#[derive(Default)]
pub(super) struct Styles {
    /// Whether `\pard` keeps lines from being alone on a page.
    pub(super) widow: bool,
    entries: Vec<Entry>,
    now: Entry,
    /// The styles here, by the numbers of the paragraphs' and of the letters'.
    paras: HashMap<i32, String>,
    chars: HashMap<i32, String>,
    settled: bool,
    /// What `\plain` gives.
    plain: Option<Arc<ResolvedChar>>,
    looks: HashMap<Option<String>, Look>,
    letters: HashMap<(Option<String>, String), Arc<ResolvedChar>>,
}

impl Styles {
    /// The style of the paragraphs with the number `n`; none is the one there is without any.
    pub(super) fn para(&self, n: i32) -> Option<String> {
        self.paras.get(&n).filter(|id| *id != "Normal").cloned()
    }

    fn letters(&self, n: &str) -> Option<String> {
        n.parse().ok().and_then(|n| self.chars.get(&n)).filter(|id| *id != "DefaultParagraphFont").cloned()
    }
}

/// The list of a paragraph over `of_style`, the one its style has: none when it is that one.
pub(super) fn list_over(said: Option<NumRef>, of_style: Option<NumRef>) -> Option<NumRef> {
    match (said, of_style) {
        (None, Some(_)) => Some(NumRef { num: 0, level: 0 }),
        (said, of_style) => said.filter(|said| of_style != Some(*said)),
    }
}

impl Reader {
    /// A word of an entry.
    pub(super) fn style_word(&mut self, w: &str, p: Option<i32>) {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        let now = &mut self.styles.now;
        match w {
            "s" | "cs" | "ds" | "ts" => {
                now.number = n;
                now.other = matches!(w, "ds" | "ts");
                now.kind = if w == "cs" { StyleKind::Character } else { StyleKind::Paragraph };
            }
            "tsrowd" => now.other = true,
            "sbasedon" => now.based_on = Some(n).filter(|n| *n != NONE),
            "snext" => now.next = Some(n),
            "slink" => now.linked = Some(n),
            "sqformat" => now.quick = on,
            "ssemihidden" => now.hidden = on,
            "slocked" => now.locked = on,
            "spriority" => now.priority = u32::try_from(n).ok(),
            _ => {
                if !self.char_word(w, p) && !self.line_word(w, n) {
                    self.para_word(w, p);
                }
            }
        }
    }

    /// Ends an entry, whose name was the last of it.
    pub(super) fn end_style(&mut self) {
        let name = std::mem::take(&mut self.name);
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if name.len() > MAX_NAME && !std::mem::replace(&mut self.said[1], true) {
            log::warn!("RTF import: style names longer than {MAX_NAME} bytes are cut short");
        }
        let now = std::mem::take(&mut self.styles.now);
        if !now.other && self.styles.entries.len() < MAX_ENTRIES {
            let name = name.chars().take(MAX_NAME).collect();
            self.styles.entries.push(Entry { name, chr: self.st.chr.clone(), par: self.st.par.clone(), ..now });
        }
    }

    /// Makes the styles of the document of the file's, at the first text there is: what an entry
    /// names, a list for one, may come after it.
    pub(super) fn settle_styles(&mut self) {
        if std::mem::replace(&mut self.styles.settled, true) {
            return;
        }
        let font = self.fonts.get(&self.default_font).cloned().unwrap_or_else(|| UNNAMED_FONT.to_string());
        let lang = self.language.clone().unwrap_or_else(|| "en-US".to_string());
        let mut sheet = StyleSheet::empty();
        sheet.default_chr = CharProps { font: Some(font), size: Some(SIZE), lang: Some(lang), ..CharProps::default() };
        sheet.default_para = ParaProps { widow_control: Some(self.styles.widow), ..ParaProps::default() };
        sheet.default_para_present = true;
        let plain = Arc::new(ResolvedChar::from(&sheet.default_chr));
        self.styles.plain = Some(plain.clone());

        let new = StyleSheet::builtin();
        let entries = std::mem::take(&mut self.styles.entries);
        for entry in &entries {
            let name = names::style_here(&entry.name);
            let known = new.find(&name).filter(|style| style.kind == entry.kind);
            let id = known.map(|style| style.id.clone()).filter(|id| sheet.get(id).is_none()).unwrap_or_else(|| sheet.new_id(&name));
            let numbers = if entry.kind == StyleKind::Character { &mut self.styles.chars } else { &mut self.styles.paras };
            numbers.insert(entry.number, id.clone());
            sheet.styles.push(Style {
                default: id == "Normal",
                builtin: known.is_some() || names::is_builtin(&name),
                kind: entry.kind,
                quick: entry.quick,
                hidden: entry.hidden,
                locked: entry.locked,
                priority: entry.priority,
                id,
                name,
                ..Style::default()
            });
        }
        self.doc.styles = Arc::new(sheet);
        self.settle_lists();
        let mut done = vec![false; entries.len()];
        for at in 0..entries.len() {
            self.settle_entry(&entries, at, &mut done, 0);
        }
        let sheet = Arc::make_mut(&mut self.doc.styles);
        if !sheet.styles.iter().any(|style| style.quick) {
            sheet.add_default_gallery();
        } else if sheet.get("Normal").is_none()
            && let Some(normal) = new.get("Normal")
        {
            sheet.styles.push(normal.clone());
        }
        (self.styles.looks, self.styles.letters) = (HashMap::new(), HashMap::new());
    }

    /// Gives the style of an entry its look, after the one it is based on.
    fn settle_entry(&mut self, entries: &[Entry], at: usize, done: &mut [bool], depth: usize) {
        let Some(entry) = entries.get(at).filter(|_| depth < 64) else { return };
        if done.get_mut(at).is_none_or(|done| std::mem::replace(done, true)) {
            return;
        }
        let place = |n: Option<i32>, kind: StyleKind| entries.iter().position(|e| Some(e.number) == n && e.kind == kind).filter(|other| *other != at);
        let based_on = place(entry.based_on, entry.kind);
        if let Some(base) = based_on {
            self.settle_entry(entries, base, done, depth + 1);
        }
        let id = |sheet: &StyleSheet, at: Option<usize>| at.and_then(|at| sheet.styles.get(at)).map(|style| style.id.clone());
        let sheet = &self.doc.styles;
        let linked = place(entry.linked, StyleKind::Character).or_else(|| place(entry.linked, StyleKind::Paragraph));
        let next = place(entry.next, StyleKind::Paragraph);
        let (based_on, linked, next) = (id(sheet, based_on), id(sheet, linked), id(sheet, next));
        let (para, chr) = if entry.kind == StyleKind::Character {
            (ParaProps::default(), CharProps { style: None, ..(*entry.chr).clone() })
        } else {
            let (para, chr) = match &based_on {
                Some(base) => sheet.para_style_props(base),
                None => (sheet.default_para.clone(), sheet.default_chr.clone()),
            };
            let (para, chr) = (ResolvedPara::from(&para, based_on.as_deref().unwrap_or("Normal")), ResolvedChar::from(&chr));
            let said = entry.par.list.and_then(|(list, level)| self.listed(list, level));
            let numbering = list_over(said, para.numbering);
            let indents = self.indents(numbering, &para, based_on.as_deref());
            let plain = self.plain();
            let mut words = self.para_words(&entry.par.props, &para, numbering, indents);
            // a heading is one of its level, said or not
            let unsaid = entry.par.props.outline_level.is_none();
            let level =
                names::heading(&entry.name).or((!self.partial).then_some(9)).filter(|level| unsaid && para.outline_level.unwrap_or(9) != *level);
            words.outline_level = words.outline_level.or(level);
            (words, self.char_words(&entry.chr, &chr, &plain))
        };
        if let Some(style) = Arc::make_mut(&mut self.doc.styles).styles.get_mut(at) {
            (style.para, style.chr, style.based_on, style.linked, style.next) = (para, chr, based_on, linked, next);
        }
    }

    pub(super) fn plain(&self) -> Arc<ResolvedChar> {
        self.styles.plain.clone().unwrap_or_else(|| Arc::new(ResolvedChar::from(&CharProps::default())))
    }

    /// The look of the paragraphs of a style.
    pub(super) fn style_look(&mut self, style: &Option<String>) -> Look {
        self.settle_styles();
        if let Some(known) = self.styles.looks.get(style) {
            return known.clone();
        }
        let sheet = &self.doc.styles;
        let para = sheet.resolve_para(&ParaProps { style: style.clone(), ..ParaProps::default() });
        let look = Arc::new((para, sheet.resolve_char(style.as_deref(), &CharProps::default())));
        self.styles.looks.insert(style.clone(), look.clone());
        look
    }

    /// The words of letters over a look, as the file means them.
    fn char_words(&self, words: &CharProps, base: &ResolvedChar, plain: &ResolvedChar) -> CharProps {
        if self.partial { over::said_chars(words, base, plain) } else { over::chars(words, base, plain) }
    }

    /// The same for those of a paragraph.
    pub(super) fn para_words(&self, words: &ParaProps, base: &ResolvedPara, numbering: Option<NumRef>, indents: over::Indents) -> ParaProps {
        let over = if self.partial { over::said_para } else { over::para };
        over(words, base, numbering, indents)
    }

    /// The words of letters in a paragraph of the style `of`, over that and over their own.
    pub(super) fn letters_over(&mut self, words: &CharProps, of: &Option<String>) -> CharProps {
        let own = words.style.as_deref().and_then(|n| self.styles.letters(n));
        let look = self.style_look(of);
        let plain = self.plain();
        let mut out = match &own {
            None => self.char_words(words, &look.1, &plain),
            Some(style) => {
                let key = (of.clone(), style.clone());
                let base = self.styles.letters.get(&key).cloned().unwrap_or_else(|| {
                    Arc::new(self.doc.styles.resolve_char(of.as_deref(), &CharProps { style: Some(style.clone()), ..CharProps::default() }))
                });
                self.styles.letters.insert(key, base.clone());
                self.char_words(words, &base, &plain)
            }
        };
        out.style = own;
        if let Some(change) = &words.fmt_change {
            let old = self.letters_over(&change.old, of);
            out.fmt_change = wordcraft_doc::props::PropChange::boxed(change.rev, old);
        }
        out
    }

    /// Where a paragraph of the look `of` begins without saying it, with `numbering` of its own.
    /// As the text is laid out: the list's place, unless its style gives the list and its own.
    pub(super) fn indents(&self, numbering: Option<NumRef>, of: &ResolvedPara, style: Option<&str>) -> over::Indents {
        let list = |n: NumRef| self.doc.numbering.level(n.num, n.level).map(|level| (level.indent, -level.hanging));
        let by_style = (of.indent_left, of.indent_first);
        match (numbering, of.numbering) {
            (Some(own), _) if own.num == 0 => (0.0, 0.0),
            (Some(own), _) => list(own).unwrap_or(by_style),
            (None, Some(of_style)) => {
                let (left, first) = self.doc.styles.indents_over_list(style.unwrap_or("Normal"));
                let list = list(of_style).unwrap_or(by_style);
                (if left { by_style.0 } else { list.0 }, if first { by_style.1 } else { list.1 })
            }
            (None, None) => by_style,
        }
    }
}
