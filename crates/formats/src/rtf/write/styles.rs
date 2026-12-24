//! The stylesheet: the styles that are used, those they name, and the ones the document has of its
//! own or has changed.

use wordcraft_doc::props::{CharProps, ParaProps};
use wordcraft_doc::styles::{Style, StyleKind, StyleSheet};

use super::text::Scripts;
use super::{Words, Writer, esc_font, names};

/// Most styles that are written without being used.
const MAX_UNUSED: usize = 2000;

impl Writer<'_> {
    pub(super) fn stylesheet(&mut self) -> String {
        let doc = self.doc;
        let new = StyleSheet::builtin();
        let own = |s: &&Style| matches!(s.kind, StyleKind::Paragraph | StyleKind::Character) && new.get(&s.id) != Some(*s);
        for style in doc.styles.styles.iter().filter(own).take(MAX_UNUSED) {
            self.style(&style.id);
        }
        let mut out = String::from("{\\stylesheet");
        let mut at = 0;
        // the ones an entry names come after it
        while let Some(id) = self.styles.items.get(at).cloned() {
            if let Some(style) = doc.styles.get(&id) {
                let entry = self.entry(style, at);
                out.push_str(&entry);
            }
            at += 1;
        }
        out.push('}');
        out
    }

    fn entry(&mut self, style: &Style, number: usize) -> String {
        let doc = self.doc;
        let mut w = Words::default();
        let letters = style.kind == StyleKind::Character;
        if letters {
            w.0.push_str("\n{\\*");
            w.number("cs", number as i64);
            w.word("additive");
            let mut set = CharProps::default();
            for style in doc.styles.chain(&style.id).iter().filter(|s| s.kind == StyleKind::Character) {
                set.overlay(&style.chr);
            }
            self.set_words(&set, &mut w);
        } else {
            w.0.push_str("\n{");
            w.number("s", number as i64);
            let look = self.look(&ParaProps { style: Some(style.id.clone()), ..ParaProps::default() }, None);
            let pard = Self::pard();
            self.para_words(&look, &pard, None, &mut w);
            self.list_words(look.numbering, None, &mut w);
            let look = doc.styles.resolve_char(Some(&style.id), &CharProps::default());
            let plain = self.plain.clone();
            self.char_words(&look, &plain, None, Scripts::ALL, &mut w);
        }
        let known = |id: &Option<String>| id.as_deref().filter(|id| doc.styles.get(id).is_some()).map(str::to_string);
        if let Some(id) = known(&style.based_on) {
            let number = self.style(&id);
            w.number("sbasedon", number);
        }
        if let Some(id) = known(&style.next).filter(|_| !letters) {
            let number = self.style(&id);
            w.number("snext", number);
        }
        if let Some(id) = known(&style.linked) {
            let number = self.style(&id);
            w.number("slink", number);
        }
        if style.hidden {
            w.word("ssemihidden");
        }
        if style.locked {
            w.word("slocked");
        }
        if style.quick {
            w.word("sqformat");
        }
        if let Some(priority) = style.priority {
            w.number("spriority", i64::from(priority.min(99)));
        }
        format!("{} {};}}", w.0, esc_font(&names::style_in_file(&style.name)))
    }
}
