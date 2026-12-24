//! The lists: what each is (`\listtable`), the ones that number with it (`\listoverridetable`),
//! and the numbering that older files say in each paragraph (`\pn`).

use std::collections::HashMap;
use std::sync::Arc;

use wordcraft_doc::numbering::{AbstractNum, Level, LevelSuffix, Num};
use wordcraft_doc::props::{Align, CharProps, NumRef};
use wordcraft_doc::section::NumFormat;

use super::state::{Dest, MAX_ENTRIES, ParaState, Pn};
use super::{Reader, names};

const LEVELS: usize = 9;
/// A level's style that is not said.
const NO_STYLE: i32 = -1;

#[derive(Default)]
pub(super) struct Lists {
    /// The list, or what numbers with one, that is being read, and its number.
    list: AbstractNum,
    over: Num,
    number: i32,
    /// The number of what numbers with a list.
    ls: i32,
    /// The level being read; its first number, when it says one; the one an override has whole.
    level: Level,
    /// Whether the level says its text.
    has_text: bool,
    start: Option<u32>,
    whole: Option<Level>,
    /// How many levels of the override were read.
    overs: usize,
    in_over: bool,
    /// The lists here by the numbers of the file, and the ones of its paragraphs by theirs.
    lists: HashMap<i32, u32>,
    overrides: Vec<(i32, i32, Num)>,
    nums: HashMap<i32, u32>,
    pub(super) pn: Option<Pn>,
    /// The last list that a paragraph said by itself, and which paragraph that was.
    last_pn: Option<(Arc<Pn>, u32, u64)>,
}

impl Lists {
    /// The list here of the file's `\lsN`.
    fn num(&self, ls: i32) -> Option<u32> {
        self.nums.get(&ls).copied()
    }

    pub(super) fn name(&mut self, name: &str) {
        self.list.name = Some(name.to_string()).filter(|name| !name.is_empty());
    }

    /// The text of a level, whose first letter is how many there are after it, and the ones below
    /// nine the numbers of the levels.
    pub(super) fn level_text(&mut self, text: &str) {
        let mut letters = text.chars();
        let Some(len) = letters.next().map(|len| len as usize) else { return };
        self.has_text = true;
        let mut label: Vec<char> = letters.take(len).collect();
        // what ends the group is no part of a text that says too many
        if label.len() < len && label.last() == Some(&';') {
            label.pop();
        }
        self.level.text = label.into_iter().fold(String::new(), |mut out, c| {
            match u32::from(c) {
                n @ 0..=8 => out.push_str(&format!("%{}", n + 1)),
                _ => out.push(c),
            }
            out
        });
    }

    pub(super) fn pn_text(&mut self, before: bool, text: String) {
        if let Some(pn) = &mut self.pn {
            *(if before { &mut pn.before } else { &mut pn.after }) = text;
        }
    }
}

impl Reader {
    pub(super) fn begin_list(&mut self) {
        let lists = &mut self.lists;
        (lists.list, lists.over) = (AbstractNum::default(), Num::default());
        (lists.number, lists.ls, lists.overs, lists.in_over) = (0, 0, 0, self.st.dest == Dest::Overrides);
    }

    pub(super) fn end_list(&mut self) {
        let lists = &mut self.lists;
        if lists.in_over {
            if lists.overrides.len() < MAX_ENTRIES {
                lists.overrides.push((lists.ls, lists.number, std::mem::take(&mut lists.over)));
            }
            return;
        }
        let list = std::mem::take(&mut lists.list);
        let numbering = Arc::make_mut(&mut self.doc.numbering);
        if list.levels.is_empty() || numbering.abstracts.len() >= MAX_ENTRIES {
            return;
        }
        let id = numbering.abstracts.len() as u32;
        lists.lists.insert(lists.number, id);
        numbering.abstracts.push(AbstractNum { id, ..list });
    }

    pub(super) fn begin_level(&mut self, over: bool) {
        self.lists.start = None;
        if over {
            self.lists.whole = None;
            return;
        }
        (self.lists.level, self.lists.has_text) = (Level { text: String::new(), ..Level::default() }, false);
        self.st.plain();
        self.st.pard();
        self.st.par.style = NO_STYLE;
    }

    pub(super) fn end_level(&mut self, over: bool) {
        let lists = &mut self.lists;
        if over {
            let at = lists.overs as u8;
            lists.overs += 1;
            match (lists.whole.take(), lists.start) {
                _ if usize::from(at) >= LEVELS => {}
                (Some(level), _) => lists.over.level_overrides.push((at, level)),
                (None, Some(start)) => lists.over.start_overrides.push((at, start)),
                (None, None) => {}
            }
            return;
        }
        if !lists.has_text {
            // one that says only its numbers, or that it has a bullet
            let number = if lists.in_over { lists.overs } else { lists.list.levels.len() } + 1;
            lists.level.text = match lists.level.format {
                NumFormat::Bullet => "•".to_string(),
                NumFormat::None => String::new(),
                _ => format!("%{number}."),
            };
        }
        let par = &self.st.par;
        let level = Level {
            indent: par.props.indent_left.unwrap_or(0.0),
            hanging: -par.props.indent_first.unwrap_or(0.0),
            tab: par.props.tabs.as_ref().and_then(|tabs| tabs.first()).map(|tab| tab.pos),
            chr: CharProps { style: None, ..(*self.st.chr).clone() },
            style: (par.style != NO_STYLE).then(|| par.style.to_string()),
            ..std::mem::take(&mut lists.level)
        };
        if lists.in_over {
            lists.whole = Some(level);
        } else if lists.list.levels.len() < LEVELS {
            lists.list.levels.push(level);
        }
    }

    pub(super) fn list_word(&mut self, w: &str, p: Option<i32>) {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        let lists = &mut self.lists;
        match w {
            "listid" => lists.number = n,
            "ls" => lists.ls = n,
            "listsimple" => lists.list.multi_level_type = on.then(|| "singleLevel".to_string()),
            "listhybrid" => lists.list.multi_level_type = Some("hybridMultilevel".to_string()),
            "listrestarthdn" => lists.list.restart_after_section_break = on,
            _ if self.st.dest != Dest::Level => {}
            "levelnfc" | "levelnfcn" => lists.level.format = names::level_format(n),
            "leveljc" | "leveljcn" => {
                lists.level.align = match n {
                    1 => Align::Center,
                    2 => Align::Right,
                    _ => Align::Left,
                }
            }
            "levelfollow" => {
                lists.level.suffix = match n {
                    1 => LevelSuffix::Space,
                    2 => LevelSuffix::Nothing,
                    _ => LevelSuffix::Tab,
                }
            }
            "levelstartat" => {
                lists.level.start = n.clamp(0, 32_767) as u32;
                lists.start = Some(lists.level.start);
            }
            "levellegal" => lists.level.legal = on,
            "levelnorestart" => lists.level.restart = !on,
            _ => {
                if !self.char_word(w, p) {
                    self.para_word(w, p);
                }
            }
        }
    }

    /// Makes the lists of the document of the file's, once its styles are known.
    pub(super) fn settle_lists(&mut self) {
        let numbering = Arc::make_mut(&mut self.doc.numbering);
        for (ls, list, num) in std::mem::take(&mut self.lists.overrides) {
            let Some(abstract_id) = self.lists.lists.get(&list).copied() else { continue };
            let free = |id: &u32| *id > 0 && !numbering.nums.iter().any(|num| num.id == *id);
            let Some(id) = u32::try_from(ls).ok().filter(free) else { continue };
            numbering.nums.push(Num { id, abstract_id, ..num });
            self.lists.nums.insert(ls, id);
        }
        let own = numbering.abstracts.iter_mut().flat_map(|list| &mut list.levels);
        let over = numbering.nums.iter_mut().flat_map(|num| num.level_overrides.iter_mut().map(|(_, level)| level));
        for level in own.chain(over) {
            let style = level.style.take().and_then(|n| n.parse().ok());
            level.style = style.and_then(|n| self.styles.para(n));
        }
    }

    /// The list that the words of a paragraph say.
    pub(super) fn said_list(&mut self, par: &ParaState) -> Option<NumRef> {
        match par.list {
            Some((list, level)) => self.listed(list, level),
            None => par.pn.clone().and_then(|pn| self.old_list(&pn)),
        }
    }

    /// The level `level` of the file's `\lsN`. One without a number or a text is none.
    pub(super) fn listed(&self, list: i32, level: u8) -> Option<NumRef> {
        let num = self.lists.num(list)?;
        let shows = self.doc.numbering.level(num, level).is_some_and(|level| !level.text.is_empty());
        shows.then_some(NumRef { num, level })
    }

    /// The list of a paragraph that says it by itself: that of the one before it, when it says
    /// the same, or a new one.
    fn old_list(&mut self, pn: &Arc<Pn>) -> Option<NumRef> {
        let at = self.story.paragraphs;
        let same = self.lists.last_pn.as_ref().filter(|(last, _, before)| last == pn && *before + 1 == at).map(|(_, num, _)| *num);
        let num = match same {
            Some(num) => num,
            None => {
                let bullet = pn.level.format == NumFormat::Bullet;
                let text = if bullet { pn.before.clone() } else { format!("{}%1{}", pn.before, pn.after) };
                Arc::make_mut(&mut self.doc.numbering).try_add_levels(None, vec![Level { text, ..pn.level.clone() }]).ok()?
            }
        };
        self.lists.last_pn = Some((pn.clone(), num, at));
        Some(NumRef { num, level: 0 })
    }

    pub(super) fn begin_pn(&mut self) {
        let level = Level { indent: 0.0, hanging: 0.0, ..Level::default() };
        self.lists.pn = Some(Pn { level, before: String::new(), after: String::new() });
    }

    pub(super) fn pn_word(&mut self, w: &str, p: Option<i32>) {
        let (on, n) = (p != Some(0), p.unwrap_or(0));
        let (font, color) = (self.fonts.get(&n).cloned(), self.color(n));
        let Some(Pn { level, .. }) = &mut self.lists.pn else { return };
        let format = match w {
            "pnlvlblt" => NumFormat::Bullet,
            "pnlvlcont" => NumFormat::None,
            "pndec" => NumFormat::Decimal,
            "pnucltr" => NumFormat::UpperLetter,
            "pnlcltr" => NumFormat::LowerLetter,
            "pnucrm" => NumFormat::UpperRoman,
            "pnlcrm" => NumFormat::LowerRoman,
            "pnord" => NumFormat::Ordinal,
            "pnordt" => NumFormat::OrdinalText,
            "pncard" => NumFormat::CardinalText,
            _ => level.format,
        };
        level.format = format;
        match w {
            "pnstart" => level.start = n.clamp(0, 32_767) as u32,
            "pnqc" => level.align = Align::Center,
            "pnqr" => level.align = Align::Right,
            "pnf" => level.chr.font = font,
            "pnfs" if n > 0 => level.chr.size = Some((n as f32 / 2.0).clamp(1.0, 1638.0)),
            "pnb" => level.chr.bold = Some(on),
            "pni" => level.chr.italic = Some(on),
            "pncf" => level.chr.color = color.map(wordcraft_doc::props::TextColor::Rgb),
            _ => {}
        }
    }
}
