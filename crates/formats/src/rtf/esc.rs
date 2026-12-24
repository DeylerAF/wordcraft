//! Text escaped for RTF, and tables written in the order their entries were first used.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt::Write;
use std::hash::Hash;

const LINE_BREAK: char = '\n';
const PAGE_BREAK: char = '\u{000C}';
const COLUMN_BREAK: char = '\u{000E}';

/// RTF-escapes text: `\`, `{` and `}` escaped; tab, line, page and column breaks, the
/// non-breaking space, the soft hyphen and the non-breaking hyphen as their control words;
/// everything past ASCII as `\uN?` (UTF-16 code units as signed 16-bit numbers, with a `?`
/// fallback, so the file needs `\uc1`, the default). Other ASCII control characters are
/// dropped. U+000B and U+2028 are line breaks too.
pub(super) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    push_esc(&mut o, s);
    o
}

/// [`esc`], appended to `o`.
pub(super) fn push_esc(o: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '{' => o.push_str("\\{"),
            '}' => o.push_str("\\}"),
            '\t' => o.push_str("\\tab "),
            LINE_BREAK | '\u{000B}' | '\u{2028}' => o.push_str("\\line "),
            PAGE_BREAK => o.push_str("\\page "),
            COLUMN_BREAK => o.push_str("\\column "),
            '\u{00A0}' => o.push_str("\\~"),
            '\u{00AD}' => o.push_str("\\-"),
            '\u{2011}' => o.push_str("\\_"),
            c if c.is_ascii_control() => {}
            c if c.is_ascii() => o.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    // Writing to a String never fails.
                    let _ = write!(o, "\\u{}?", *u as i16);
                }
            }
        }
    }
}

/// [`esc`] for a `\fonttbl` name: `;` would end the entry, so it is written `\'3b`, and control
/// characters, which [`esc`] writes as `\line` or `\tab`, are dropped.
pub(super) fn esc_font(name: &str) -> String {
    esc(&name.replace(char::is_control, "")).replace(';', "\\'3b")
}

/// A table written in the order its entries were first used (`\fonttbl`, `\colortbl`,
/// `\revtbl`), with an index from each entry's key to its place, so that a lookup doesn't scan
/// the table: a document can use thousands of fonts or colours.
pub(super) struct Interned<T, K> {
    pub(super) items: Vec<T>,
    index: HashMap<K, usize>,
}

impl<T, K: Eq + Hash> Interned<T, K> {
    pub(super) fn new() -> Self {
        Interned { items: Vec::new(), index: HashMap::new() }
    }

    /// The place of the entry with `key`.
    pub(super) fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        self.index.get(key).copied()
    }

    /// The place of the entry with `key`, adding `item()` at the end when there is none: one
    /// lookup in the index either way.
    pub(super) fn insert(&mut self, key: K, item: impl FnOnce() -> T) -> usize {
        match self.index.entry(key) {
            Entry::Occupied(e) => *e.get(),
            Entry::Vacant(e) => {
                self.items.push(item());
                let i = self.items.len() - 1;
                e.insert(i);
                i
            }
        }
    }
}

/// A font table's key for `name`: RTF writers match font names without regard to ASCII case,
/// and the table keeps the first spelling.
pub(super) fn font_key(name: &str) -> String {
    name.to_ascii_lowercase()
}
