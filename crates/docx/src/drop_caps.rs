//! The large letters that paragraphs begin with (`w:framePr/@w:dropCap`, ECMA-376 Part 1 §17.3.1.11).
//!
//! In a file they are a paragraph of their own, in a frame: letters as large as they are to be shown,
//! in one line that is as high as those beside it. The shared writer makes that paragraph of the
//! first letter, but as small as the others, and it is shown as small as that too. So the shared
//! model gets a character that stands for the letters ([`DropCaps::put`]), and what is written gets
//! the letters back in its place, with their size and their line ([`restore`]).

use std::cell::RefCell;

use craft_xml::{El, Node};
use wordcraft_doc::props::DropCapLetter;
use wordcraft_doc::{Document, Paragraph};

use crate::charts::{element, put};
use crate::presets::{Edit, changed_package};

/// The first of the characters that stand for a drop cap, one for each: a plane for private use.
const FIRST: u32 = 0xF_0000;
/// As many as there can be: the last two of a plane are no characters.
const MOST: usize = 0xFFFD;

/// The letters of one drop cap, and how they stand.
pub(crate) struct DropCap {
    letters: String,
    stand: DropCapLetter,
}

/// The drop caps of the document being written, in the order of their characters.
#[derive(Default)]
pub(crate) struct DropCaps(RefCell<Vec<DropCap>>);

impl DropCaps {
    /// How many bytes at the beginning of `p`, a paragraph of `doc`, are a drop cap, and the
    /// character that goes in their place.
    pub(crate) fn put(&self, doc: &Document, p: &Paragraph) -> Option<(usize, char)> {
        // (One that only its style has isn't written as any.)
        let (len, stand) = p.props.drop_cap.filter(|lines| *lines > 0).and_then(|_| doc.drop_cap_letter(p))?;
        let mut all = self.0.borrow_mut();
        let sign = u32::try_from(all.len()).ok().filter(|_| all.len() < MOST).and_then(|n| char::from_u32(FIRST + n))?;
        all.push(DropCap { letters: p.text.get(..len)?.to_string(), stand });
        Some((len, sign))
    }

    pub(crate) fn take(self) -> Vec<DropCap> {
        self.0.into_inner()
    }
}

/// A package just written with its drop caps as they are to be shown; `bytes` when it has none.
pub(crate) fn restore_package(bytes: Vec<u8>, caps: &[DropCap]) -> Vec<u8> {
    use craft_zip::Compression;

    if caps.is_empty() {
        return bytes;
    }
    let compression = |stored| if stored { Compression::Stored } else { Compression::Deflated };
    changed_package(&bytes, |text| restore(text, caps), compression).unwrap_or(bytes)
}

/// `text`, some markup of the shared writer, with the letters of `caps` where the characters that
/// stand for them are. `None` when there are none.
pub(crate) fn restore(text: &str, caps: &[DropCap]) -> Option<String> {
    if caps.is_empty() {
        return None;
    }
    let cap_of = |c: char| u32::from(c).checked_sub(FIRST).and_then(|n| caps.get(n as usize));
    let mut edit = Edit::new(text);
    let mut from = 0;
    while let Some((at, sign, cap)) = text.get(from..)?.char_indices().find_map(|(i, c)| cap_of(c).map(|cap| (from + i, c, cap))) {
        from = at + sign.len_utf8();
        let before = text.get(..at)?;
        let start = ["<w:p>", "<w:p "].iter().filter_map(|tag| before.rfind(tag)).max();
        let end = text.get(from..)?.find("</w:p>").map(|i| from + i + "</w:p>".len());
        let (Some(start), Some(end)) = (start, end) else { continue };
        let Some(mut paragraph) = text.get(start..end).and_then(element) else { continue };
        enlarge(&mut paragraph, sign, cap);
        edit.replace(start, end, &paragraph.to_xml());
        from = end;
    }
    edit.finish()
}

/// Gives the paragraph of `sign` the letters it stands for.
fn enlarge(paragraph: &mut El, sign: char, cap: &DropCap) {
    let twips = |points: f32| (points * 20.0).round() as i64;
    if let Some(look) = paragraph.child_mut("w:pPr").filter(|look| look.child("w:framePr").is_some()) {
        if look.child("w:keepNext").is_none() {
            put(look, element("<w:keepNext/>"), &["w:keepLines", "w:pageBreakBefore", "w:framePr"]);
        }
        let mut spacing = look.child("w:spacing").cloned().unwrap_or_else(|| El::new("w:spacing"));
        for old in ["w:afterLines", "w:afterAutospacing"] {
            spacing.remove_attr(old);
        }
        spacing.set_attr("w:after", 0);
        spacing.set_attr("w:line", twips(cap.stand.line).clamp(1, 31_680));
        spacing.set_attr("w:lineRule", "exact");
        look.children.retain(|n| !matches!(n, Node::El(e) if e.name == "w:spacing" || e.name == "w:textAlignment"));
        const BEHIND_SPACING: [&str; 6] = ["w:ind", "w:contextualSpacing", "w:mirrorIndents", "w:suppressOverlap", "w:jc", "w:textDirection"];
        const BEHIND: [&str; 7] = ["w:textboxTightWrap", "w:outlineLvl", "w:divId", "w:cnfStyle", "w:rPr", "w:sectPr", "w:pPrChange"];
        put(look, Some(spacing), &[&BEHIND_SPACING[..], &BEHIND[..]].concat());
        put(look, element("<w:textAlignment w:val=\"baseline\"/>"), &BEHIND);
    }
    each_run(paragraph, &mut |run| {
        if !run.elements().any(|t| is_text(t) && t.text().contains(sign)) {
            return;
        }
        if run.child("w:rPr").is_none() {
            run.children.insert(0, Node::El(El::new("w:rPr")));
        }
        if let Some(look) = run.child_mut("w:rPr") {
            look.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.name.as_str(), "w:position" | "w:sz" | "w:szCs")));
            let half = |points: f32| (points * 2.0).round() as i64;
            let size = half(cap.stand.size).clamp(2, 3276);
            let stand = [("position", half(cap.stand.raise).clamp(-3168, 3168)), ("sz", size), ("szCs", size)];
            const BEHIND: [&str; 13] = [
                "w:highlight",
                "w:u",
                "w:effect",
                "w:bdr",
                "w:shd",
                "w:fitText",
                "w:vertAlign",
                "w:rtl",
                "w:cs",
                "w:em",
                "w:lang",
                "w:eastAsianLayout",
                "w:specVanish",
            ];
            for (name, value) in stand.into_iter().filter(|(name, value)| *name != "position" || *value != 0) {
                put(look, element(&format!("<w:{name} w:val=\"{value}\"/>")), &BEHIND);
            }
        }
        for text in run.elements_mut().filter(|e| is_text(e)) {
            let whole = text.text().replace(sign, &cap.letters);
            text.children = vec![Node::Text(whole)];
        }
    });
}

/// The text of a run, or what was one before it was deleted with changes tracked.
fn is_text(e: &El) -> bool {
    matches!(e.name.as_str(), "w:t" | "w:delText")
}

/// The runs of a paragraph, those of a link or a tracked change too.
fn each_run(parent: &mut El, change: &mut dyn FnMut(&mut El)) {
    for e in parent.elements_mut() {
        if e.name == "w:r" { change(e) } else { each_run(e, change) }
    }
}

#[cfg(test)]
mod tests;
