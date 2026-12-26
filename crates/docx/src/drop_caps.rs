//! The large letters that paragraphs begin with (`w:framePr/@w:dropCap`, ECMA-376 Part 1 §17.3.1.11).
//!
//! In a file they are a paragraph of their own, in a frame: letters as large as they are to be shown,
//! in one line that is as high as those beside it. The shared writer makes that paragraph of the
//! first letter, but as small as the others, and it is shown as small as that too. So the shared
//! model gets a character that stands for the letters, or one for each piece of them that looks alike
//! ([`DropCaps::put`]), and what is written gets the letters back in its place, with their size and
//! their line ([`restore`]).

use std::cell::RefCell;
use std::ops::Range;

use craft_xml::{El, Node};
use wordcraft_doc::{Document, Paragraph};

use crate::charts::{element, put};
use crate::presets::{Edit, changed_package};

/// The first of the characters that stand for a drop cap, one for each: a plane for private use.
const FIRST: u32 = 0xF_0000;
/// As many as there can be: the last two of a plane are no characters.
const MOST: usize = 0xFFFD;

/// Letters of a drop cap that look alike, and how they stand.
pub(crate) struct DropCap {
    letters: String,
    /// Their size; `None` = the one their style says.
    size: Option<f32>,
    raise: f32,
    /// The height of the line they are in.
    line: f32,
    /// Whether they are in the font of the letters before them, when that is not the one of the text.
    in_font: bool,
    /// Whether they are behind others of the same drop cap.
    behind: bool,
}

/// The drop caps of the document being written, in the order of their characters.
#[derive(Default)]
pub(crate) struct DropCaps(RefCell<Vec<DropCap>>);

impl DropCaps {
    /// The pieces of the drop cap that `p`, a paragraph of `doc`, begins with: how many bytes each is, and the
    /// character that goes in its place.
    pub(crate) fn put(&self, doc: &Document, p: &Paragraph) -> Vec<(usize, char)> {
        // (One that only its style has isn't written as any.)
        let Some((len, own)) = p.props.drop_cap.filter(|lines| *lines > 0).and_then(|_| doc.drop_cap_letter(p)) else { return Vec::new() };
        let mut all = self.0.borrow_mut();
        let pieces = p.letters_alike(len, Some(&own));
        if all.len() + pieces.len() > MOST {
            return Vec::new();
        }
        let sign = |n: usize| u32::try_from(n).ok().and_then(|n| char::from_u32(FIRST + n));
        let mut signs = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let (Some(sign), Some(letters)) = (sign(all.len()), p.text.get(piece.range.clone())) else { break };
            let (size, raise) = piece.other.map_or((Some(own.size), own.raise), |other| (other.size, other.raise));
            let behind = piece.range.start > 0;
            all.push(DropCap { letters: letters.to_string(), size, raise, line: own.line, in_font: piece.in_font, behind });
            signs.push((piece.range.len(), sign));
        }
        signs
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
        if cap.behind {
            // Letters whose run could not go to the others: they are the first ones of the text.
            edit.replace(at, from, &escaped(&cap.letters));
            continue;
        }
        let before = text.get(..at)?;
        let start = ["<w:p>", "<w:p "].iter().filter_map(|tag| before.rfind(tag)).max();
        let end = text.get(from..)?.find("</w:p>").map(|i| from + i + "</w:p>".len());
        let (Some(start), Some(end)) = (start, end) else { continue };
        let Some(mut paragraph) = text.get(start..end).and_then(element) else { continue };
        enlarge(&mut paragraph, sign, cap);
        let behind = letters_behind(text, end, &cap_of);
        for (mut run, sign, cap) in behind.letters {
            enlarge_run(&mut run, sign, cap);
            let font = paragraph.find("w:r").and_then(|first| first.child("w:rPr")).and_then(|look| look.child("w:rFonts"));
            if let (Some(font), Some(look)) = (font.filter(|_| cap.in_font), run.child_mut("w:rPr")) {
                look.children.retain(|n| !matches!(n, Node::El(e) if e.name == "w:rFonts"));
                let place = usize::from(look.elements().next().is_some_and(|e| e.name == "w:rStyle"));
                look.children.insert(place, Node::El(font.clone()));
            }
            paragraph.children.push(Node::El(run));
        }
        edit.replace(start, end, &paragraph.to_xml());
        from = end;
        for (place, rest) in behind.places {
            edit.replace(place.start, place.end, &rest);
            from = place.end;
        }
    }
    edit.finish()
}

/// `text` as the text of an element has it.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// What the letters behind the first ones of a drop cap are in the markup, where they begin the text after its paragraph.
#[derive(Default)]
struct Behind<'a> {
    /// A run for each piece that looks alike, the character in it and the letters that stands for.
    letters: Vec<(El, char, &'a DropCap)>,
    /// Where they were, and what is left there.
    places: Vec<(Range<usize>, String)>,
}

/// The letters behind the first ones of the drop cap whose paragraph ends at `end`. Those that are not in a run of the
/// paragraph's own, as in a tracked change or a link, stay where they are, and so do those after them.
fn letters_behind<'a>(text: &str, end: usize, cap_of: &impl Fn(char) -> Option<&'a DropCap>) -> Behind<'a> {
    let mut behind = Behind::default();
    let mut from = end;
    while let Some(start) = text.get(from..).and_then(|rest| ["<w:r>", "<w:r "].iter().filter_map(|tag| rest.find(tag)).min()).map(|i| from + i) {
        // Before the run there is nothing but marks, as that of a bookmark, and the beginning of the paragraph.
        let before = text.get(from..start).unwrap_or("");
        let marks = match before.rsplit_once("</w:pPr>") {
            _ if from > end => before,
            Some((_, marks)) => marks,
            None => before.split_once('>').map_or("", |(_, marks)| marks),
        };
        let alone = marks.is_empty() || marks.starts_with('<') && marks.split_inclusive('>').all(|mark| mark.ends_with("/>"));
        let Some(stop) = text.get(start..).and_then(|rest| rest.find("</w:r>")).map(|i| start + i + "</w:r>".len()).filter(|_| alone) else { break };
        let Some(mut run) = text.get(start..stop).and_then(element) else { break };
        let first = run.children.iter().position(|n| matches!(n, Node::El(e) if e.name != "w:rPr"));
        let Some((first, said)) = first.and_then(|at| match run.children.get(at) {
            Some(Node::El(e)) if is_text(e) => Some((at, e.text().into_owned())),
            _ => None,
        }) else {
            break;
        };
        let signs: Vec<(char, &DropCap)> = said.chars().map_while(|c| cap_of(c).filter(|cap| cap.behind).map(|cap| (c, cap))).collect();
        if signs.is_empty() {
            break;
        }
        let say = |run: &mut El, text: String| {
            if let Some(Node::El(e)) = run.children.get_mut(first) {
                e.children = vec![Node::Text(text)];
            }
        };
        let mut letter = run.clone();
        letter.children.truncate(first + 1);
        for (sign, cap) in &signs {
            say(&mut letter, sign.to_string());
            behind.letters.push((letter.clone(), *sign, cap));
        }
        let rest: String = said.chars().skip(signs.len()).collect();
        let whole = rest.is_empty() && run.children.len() == first + 1;
        say(&mut run, rest);
        behind.places.push((start..stop, if whole { String::new() } else { run.to_xml() }));
        if !whole {
            break;
        }
        from = stop;
    }
    behind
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
        spacing.set_attr("w:line", twips(cap.line).clamp(1, 31_680));
        spacing.set_attr("w:lineRule", "exact");
        look.children.retain(|n| !matches!(n, Node::El(e) if e.name == "w:spacing" || e.name == "w:textAlignment"));
        const BEHIND_SPACING: [&str; 6] = ["w:ind", "w:contextualSpacing", "w:mirrorIndents", "w:suppressOverlap", "w:jc", "w:textDirection"];
        const BEHIND: [&str; 7] = ["w:textboxTightWrap", "w:outlineLvl", "w:divId", "w:cnfStyle", "w:rPr", "w:sectPr", "w:pPrChange"];
        put(look, Some(spacing), &[&BEHIND_SPACING[..], &BEHIND[..]].concat());
        put(look, element("<w:textAlignment w:val=\"baseline\"/>"), &BEHIND);
    }
    each_run(paragraph, &mut |run| {
        if has_text_of(run, sign) {
            enlarge_run(run, sign, cap);
        }
    });
}

/// Whether a run has `sign` in its text.
fn has_text_of(run: &El, sign: char) -> bool {
    run.elements().any(|t| is_text(t) && t.text().contains(sign))
}

/// Gives the run of `sign` the letters it stands for, of their size and in their place.
fn enlarge_run(run: &mut El, sign: char, cap: &DropCap) {
    const BEHIND: [&str; 15] = [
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
        "w:oMath",
        "w:rPrChange",
    ];
    let half = |points: f32| (points * 2.0).round() as i64;
    let size = cap.size.map(|size| half(size).clamp(2, 3276));
    let raise = Some(half(cap.raise).clamp(-3168, 3168)).filter(|raise| *raise != 0);
    if run.child("w:rPr").is_none() {
        run.children.insert(0, Node::El(El::new("w:rPr")));
    }
    if let Some(look) = run.child_mut("w:rPr") {
        look.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.name.as_str(), "w:position" | "w:sz" | "w:szCs")));
        for (name, value) in [("position", raise), ("sz", size), ("szCs", size)] {
            if let Some(value) = value {
                put(look, element(&format!("<w:{name} w:val=\"{value}\"/>")), &BEHIND);
            }
        }
    }
    for text in run.elements_mut().filter(|e| is_text(e)) {
        let whole = text.text().replace(sign, &cap.letters);
        text.children = vec![Node::Text(whole)];
    }
}

/// The first of the characters that tell the shared reader how many letters a drop cap has: the
/// character `COUNT_FIRST + n` stands for `n` letters at the beginning of the paragraph it joins.
const COUNT_FIRST: u32 = 0xF_0000;
/// The most letters a frame can have to be marked: the shared reader joins a frame of at most
/// sixteen bytes to its paragraph, and the mark takes four of them.
const MARK_MOST: usize = 12;

/// `text`, some markup of the shared reader, with the count of letters where each drop cap of a
/// frame is marked ([`mark_paragraph`]). `None` when none is.
pub(crate) fn mark_letters(text: &str) -> Option<String> {
    let mut edit = Edit::new(text);
    let mut from = 0;
    while let Some(at) = text.get(from..)?.find("<w:framePr ").map(|i| from + i) {
        from = at + "<w:framePr ".len();
        let before = text.get(..at)?;
        let start = ["<w:p>", "<w:p "].iter().filter_map(|tag| before.rfind(tag)).max();
        let end = text.get(from..)?.find("</w:p>").map(|i| from + i + "</w:p>".len());
        let (Some(start), Some(end)) = (start, end) else { continue };
        let Some(mut paragraph) = text.get(start..end).and_then(element) else { continue };
        if mark_paragraph(&mut paragraph) {
            edit.replace(start, end, &paragraph.to_xml());
            from = end;
        }
    }
    edit.finish()
}

/// Marks the first text of a frame paragraph that is a drop cap of letters only: plain runs of
/// text, two to twelve characters with no space in them. `false` when it isn't one.
fn mark_paragraph(paragraph: &mut El) -> bool {
    // Only the values the reader joins as a drop cap ("drop" and "margin"): a frame that is
    // `none` or says anything else gets no mark, which would stay in its text.
    let frame = paragraph.child("w:pPr").and_then(|look| look.child("w:framePr"));
    if !matches!(frame.and_then(|frame| frame.attr("w:dropCap")), Some("drop" | "margin")) {
        return false;
    }
    if paragraph.elements().any(|e| !matches!(e.name.as_str(), "w:pPr" | "w:r")) {
        return false;
    }
    let (mut letters, mut bytes) = (0, 0);
    for run in paragraph.elements().filter(|e| e.name == "w:r") {
        for e in run.elements() {
            match e.name.as_str() {
                "w:rPr" => {}
                "w:t" => {
                    let text = e.text();
                    if text.chars().any(|c| c.is_whitespace() || c.is_control() || u32::from(c) >= COUNT_FIRST) {
                        return false;
                    }
                    letters += text.chars().count();
                    bytes += text.len();
                }
                _ => return false,
            }
        }
    }
    let Some(mark) = char::from_u32(COUNT_FIRST + letters as u32).filter(|_| (2..=MARK_MOST).contains(&letters) && bytes <= MARK_MOST) else {
        return false;
    };
    let mut marked = false;
    for t in paragraph.elements_mut().filter(|e| e.name == "w:r").flat_map(|run| run.elements_mut().filter(|e| e.name == "w:t")) {
        if !marked {
            t.children = vec![Node::Text(format!("{mark}{}", t.text()))];
            marked = true;
        }
    }
    marked
}

/// Takes the mark of a joined drop cap ([`mark_letters`]) out of its text and runs, and gives the
/// number of its letters. `None` for a paragraph without one.
pub(crate) fn take_letters(paragraph: &mut Paragraph) -> Option<usize> {
    let mark = paragraph.text.chars().next().filter(|c| (COUNT_FIRST + 2..=COUNT_FIRST + MARK_MOST as u32).contains(&u32::from(*c)))?;
    let letters = (u32::from(mark) - COUNT_FIRST) as usize;
    paragraph.text.drain(..mark.len_utf8());
    let mut cut = mark.len_utf8();
    for run in paragraph.runs.iter_mut() {
        if cut == 0 {
            break;
        }
        let taken = run.len.min(cut);
        run.len -= taken;
        cut -= taken;
    }
    paragraph.runs.retain(|run| run.len > 0);
    Some(letters)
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
