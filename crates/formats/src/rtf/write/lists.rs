//! The tables of lists: what each list is (`\listtable`), and the ones that number apart with it
//! (`\listoverridetable`).

use wordcraft_doc::numbering::{Level, LevelSuffix, Num};
use wordcraft_doc::props::{Align, CharProps};
use wordcraft_doc::section::NumFormat;

use super::text::Scripts;
use super::{Words, Writer, names, twips};

const LEVELS: usize = 9;
/// Most letters of a label.
const MAX_LABEL: usize = 255;

impl Writer<'_> {
    pub(super) fn list_tables(&mut self) -> String {
        let doc = self.doc;
        let nums: Vec<Option<&Num>> = self.lists.items.iter().map(|id| doc.numbering.num(*id)).collect();
        let mut lists: Vec<u32> = Vec::new();
        for num in nums.iter().flatten() {
            if !lists.contains(&num.abstract_id) {
                lists.push(num.abstract_id);
            }
        }
        if lists.is_empty() {
            return String::new();
        }
        let mut out = String::from("{\\*\\listtable");
        for (i, id) in lists.iter().enumerate() {
            let Some(list) = doc.numbering.abstracts.iter().find(|a| a.id == *id) else { continue };
            let kind = if list.multi_level_type.as_deref() == Some("multilevel") { "" } else { "\\listhybrid" };
            out.push_str(&format!("\n{{\\list\\listtemplateid{}{kind}", i + 1));
            for at in 0..LEVELS {
                let level =
                    list.levels.get(at).cloned().unwrap_or_else(|| Level { format: NumFormat::None, text: String::new(), ..Level::default() });
                out.push_str(&self.level(&level));
            }
            let name = list.name.as_deref().unwrap_or_default();
            out.push_str(&format!("{{\\listname {};}}\\listid{}}}", super::esc_font(name), i + 1));
        }
        out.push_str("}\n{\\*\\listoverridetable");
        for (i, num) in nums.iter().enumerate() {
            let list = num.and_then(|num| lists.iter().position(|id| *id == num.abstract_id)).unwrap_or(0) + 1;
            let levels = num.map(|num| self.overrides(num)).unwrap_or_default();
            let count = if levels.is_empty() { 0 } else { LEVELS };
            out.push_str(&format!("{{\\listoverride\\listid{list}\\listoverridecount{count}{levels}\\ls{}}}", i + 1));
        }
        out.push_str("}\n");
        out
    }

    /// What a list has of its own beside the one it numbers with: nothing, or all its levels.
    fn overrides(&mut self, num: &Num) -> String {
        if num.start_overrides.is_empty() && num.level_overrides.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        for at in 0..LEVELS {
            let is = |level: u8| usize::from(level) == at;
            let start = num.start_overrides.iter().find(|(level, _)| is(*level)).map(|(_, start)| *start);
            let level = num.level_overrides.iter().find(|(level, _)| is(*level)).map(|(_, level)| level);
            out.push_str("{\\lfolevel");
            if let Some(level) = level {
                let level = Level { start: start.unwrap_or(level.start), ..level.clone() };
                out.push_str(&format!("{}\\listoverrideformat{}", if start.is_some() { "\\listoverridestartat" } else { "" }, self.level(&level)));
            } else if let Some(start) = start {
                out.push_str(&format!("\\listoverridestartat\\levelstartat{start}"));
            }
            out.push('}');
        }
        out
    }

    fn level(&mut self, level: &Level) -> String {
        let mut w = Words(String::from("\n{\\listlevel"));
        let number = i64::from(names::level_number(level.format));
        let place = match level.align {
            Align::Center => 1,
            Align::Right => 2,
            _ => 0,
        };
        let after = match level.suffix {
            LevelSuffix::Tab => 0,
            LevelSuffix::Space => 1,
            LevelSuffix::Nothing => 2,
        };
        for (word, n) in [
            ("levelnfc", number),
            ("levelnfcn", number),
            ("leveljc", place),
            ("leveljcn", place),
            ("levelfollow", after),
            ("levelstartat", i64::from(level.start)),
            ("levelspace", 0),
            ("levelindent", 0),
        ] {
            w.number(word, n);
        }
        if level.legal {
            w.number("levellegal", 1);
        }
        if !level.restart || level.restart_after == Some(0) {
            w.number("levelnorestart", 1);
        }
        w.0.push_str(&label(&level.text));
        self.set_words(&level.chr, &mut w);
        if let Some(number) = level.style.as_ref().and_then(|id| self.styles.get(id)) {
            w.number("s", number as i64);
        }
        w.number("fi", -twips(level.hanging));
        w.number("li", twips(level.indent));
        w.number("lin", twips(level.indent));
        if let Some(tab) = level.tab {
            w.word("jclisttab");
            w.number("tx", twips(tab));
        }
        w.0.push('}');
        w.0
    }

    /// The words of what `set` says of letters, and of nothing more.
    pub(super) fn set_words(&mut self, set: &CharProps, w: &mut Words) {
        let mut look = super::ResolvedChar::from(set);
        let mut none = super::ResolvedChar::from(&CharProps::default());
        none.font = String::new();
        none.size = 0.0;
        if set.font.is_none() && set.sym_font.is_none() {
            look.font = String::new();
        }
        if set.size.is_none() {
            look.size = 0.0;
        }
        if set.font_cs.is_none() {
            look.font_cs = look.font.clone();
        }
        if set.size_cs.is_none() {
            look.size_cs = look.size;
        }
        // the font and the size of a complex script are only those that are said
        let complex = (set.font_cs.is_some() || look.font.is_empty()) && (set.size_cs.is_some() || look.size == 0.0);
        let scripts = if complex && !look.font_cs.is_empty() && look.size_cs > 0.0 { Scripts::ALL } else { Scripts::NONE };
        self.char_words(&look, &none, None, scripts, w);
        for (is, word) in
            [(set.bold, "b0"), (set.italic, "i0"), (set.strike, "strike0"), (set.caps, "caps0"), (set.small_caps, "scaps0"), (set.hidden, "v0")]
        {
            if is == Some(false) {
                w.word(word);
            }
        }
        if set.underline == Some(wordcraft_doc::props::Underline::None) {
            w.word("ulnone");
        }
        if set.color == Some(wordcraft_doc::props::TextColor::Auto) {
            w.number("cf", 0);
        }
    }
}

/// The text of a label: how many letters it has and the letters, a level's number standing in it as
/// the number of the level, and where those are.
fn label(text: &str) -> String {
    let (mut letters, mut numbers, mut count) = (String::new(), String::new(), 0_usize);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let level = (c == '%').then(|| chars.peek().and_then(|d| d.to_digit(10)).filter(|d| *d > 0)).flatten();
        let units = c.len_utf16();
        if count + units > MAX_LABEL {
            break;
        }
        count += units;
        match level {
            Some(level) => {
                chars.next();
                letters.push_str(&format!("\\'{:02x}", level - 1));
                numbers.push_str(&format!("\\'{count:02x}"));
            }
            None if c == ';' => letters.push_str("\\'3b"),
            None if c.is_control() => count -= units,
            None => letters.push_str(&super::esc(&c.to_string())),
        }
    }
    format!("{{\\leveltext\\'{count:02x}{letters};}}{{\\levelnumbers{numbers};}}")
}

#[cfg(test)]
mod tests {
    use super::label;

    #[test]
    fn the_text_of_a_label() {
        assert_eq!(label("%1."), "{\\leveltext\\'02\\'00.;}{\\levelnumbers\\'01;}");
        assert_eq!(label("(%1.%2)"), "{\\leveltext\\'05(\\'00.\\'01);}{\\levelnumbers\\'02\\'04;}");
        assert_eq!(label("•"), "{\\leveltext\\'01\\u8226?;}{\\levelnumbers;}");
        assert_eq!(label(""), "{\\leveltext\\'00;}{\\levelnumbers;}");
        assert_eq!(label("5% %1;"), "{\\leveltext\\'055% \\'00\\'3b;}{\\levelnumbers\\'04;}");
        assert!(label(&"é".repeat(400)).starts_with("{\\leveltext\\'ff\\u233?"));
    }
}
