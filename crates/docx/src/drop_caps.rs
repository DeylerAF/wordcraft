//! The large letters that paragraphs begin with (`w:framePr/@w:dropCap`, ECMA-376 Part 1 §17.3.1.11).
//!
//! In a file they are a paragraph of their own, in a frame. The shared reader would join them to the
//! text behind them and forget what that text's paragraph had of its own, and the shared writer would
//! make them as small as the text. So they go through both as the paragraph in a frame that they are:
//! [`mark`] and [`restore`] change the markup, and the document's model puts them to their text and
//! parts them from it ([`wordcraft_doc::Document::join_drop_caps`],
//! [`wordcraft_doc::Document::split_drop_cap`]). A frame of the shared model has no place for the drop
//! cap that it is, so that goes along in its distance from the text above and below ([`SIGN`]).

use wordcraft_doc::ParaProps;
use wordcraft_doc::props::{FrameCap, TextFrame};

use crate::presets::{Edit, Kind, Tag, Tags, changed_package};

/// The distance above and below, in twips, from which on it stands for a drop cap: no text is as far from a frame. One of so
/// many lines, in the text or in the margin, has the next [`STEP`] of them for its own distance. (The shared model has room for
/// 31,680 twips, 22 inches: a plain frame can be 584 points from the text, and a drop cap 50.)
const SIGN: i64 = 11_680;
const STEP: i64 = 1_000;
/// As many lines as a drop cap can have.
const LINES: u8 = 10;

/// The distance that stands for `cap`, a frame that is `space` twips from the text above and below.
fn sign(cap: FrameCap, space: i64) -> i64 {
    let kind = i64::from(cap.lines.clamp(1, LINES) - 1) * 2 + i64::from(cap.margin);
    SIGN + STEP * kind + space.clamp(0, STEP - 1)
}

/// The drop cap that a distance stands for, and the frame's own distance.
fn told(space: i64) -> Option<(FrameCap, i64)> {
    let space = space.checked_sub(SIGN).filter(|space| *space >= 0)?;
    let lines = u8::try_from(space / STEP / 2 + 1).ok().filter(|lines| *lines <= LINES)?;
    Some((FrameCap { lines, margin: space / STEP % 2 == 1 }, space % STEP))
}

fn twips(points: f32) -> i64 {
    (points * 20.0).round() as i64
}

/// A frame out of the shared model, with the drop cap that it is.
pub(crate) fn from_shared(frame: &mut TextFrame) {
    if let Some((cap, space)) = told(twips(frame.v_space)) {
        frame.cap = Some(cap);
        frame.v_space = space as f32 / 20.0;
    }
}

/// A frame for the shared model of a package that [`restore`] goes over.
pub(crate) fn to_shared(frame: &mut TextFrame) {
    let space = twips(frame.v_space);
    let space = frame.cap.take().map_or(space.min(SIGN - 1), |cap| sign(cap, space));
    frame.v_space = space as f32 / 20.0;
}

/// The paragraph properties of a style for the shared model of such a package. A drop cap of a style isn't one there: the
/// whole paragraph would be in its frame, so each paragraph of the style says its own.
pub(crate) fn style_to_shared(props: &mut ParaProps) {
    props.drop_cap = None;
    if let Some(frame) = &mut props.frame {
        to_shared(frame);
    }
}

/// `text`, some markup for the shared reader, with each drop cap of a paragraph or a style as a plain frame that carries the
/// sign of it. `None` when there is none.
pub(crate) fn mark(text: &str) -> Option<String> {
    if !text.contains("framePr") {
        return None;
    }
    let mut edit = Edit::new(text);
    // The elements around a tag.
    let mut open: Vec<&str> = Vec::new();
    for tag in (Tags { text, at: 0 }) {
        if tag.name == "framePr" && matches!(open.as_slice(), [.., "p" | "style", "pPr"]) {
            let of = |name: &str| tag.attrs().find(|(key, _)| local(key) == name).map(|(_, value)| value);
            let space = of("vSpace").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
            let cap = of("dropCap").filter(|kind| matches!(*kind, "drop" | "margin")).map(|kind| {
                let lines = of("lines").and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(3).clamp(1, LINES);
                FrameCap { lines, margin: kind == "margin" }
            });
            // Word's own defaults are written out, so that the shared reader, which has them as the page, reads the place it has.
            let anchors = anchors(&tag);
            match cap {
                Some(cap) => edit.replace(tag.start, tag.end, &frame(&tag, &anchors, Some(sign(cap, space)), false)),
                None if space >= SIGN => edit.replace(tag.start, tag.end, &frame(&tag, &anchors, Some(SIGN - 1), false)),
                None if !anchors.is_empty() => edit.replace(tag.start, tag.end, &with_anchors(&tag, &anchors)),
                None => {}
            }
        }
        match tag.kind {
            Kind::Open => open.push(tag.name),
            Kind::Close => drop(open.pop()),
            Kind::Empty => {}
        }
    }
    edit.finish()
}

/// `text`, some markup of the shared writer, with the frames that carry the sign of a drop cap as drop caps. `None` when
/// there are none.
pub(crate) fn restore(text: &str) -> Option<String> {
    if !text.contains("framePr") {
        return None;
    }
    let mut edit = Edit::new(text);
    for tag in (Tags { text, at: 0 }).filter(|tag| tag.name == "framePr") {
        let space = tag.attrs().find(|(key, _)| local(key) == "vSpace").and_then(|(_, v)| v.trim().parse::<i64>().ok());
        let Some((cap, space)) = space.and_then(told) else { continue };
        let kind = if cap.margin { "margin" } else { "drop" };
        let own = format!(r#" {p}dropCap="{kind}" {p}lines="{}""#, cap.lines, p = prefix(&tag));
        edit.replace(tag.start, tag.end, &frame(&tag, &own, Some(space).filter(|space| *space > 0), true));
    }
    edit.finish()
}

/// The anchors that a frame lacks, as Word has them when a file says nothing: the text for the column (`hAnchor`) and the
/// margin for the paragraph (`vAnchor`). Vertical position is a different matter and stays as the file has it.
fn anchors(tag: &Tag) -> String {
    let (p, has) = (prefix(tag), |name: &str| tag.attrs().any(|(key, _)| local(key) == name));
    let mut out = String::new();
    if !has("hAnchor") {
        out.push_str(&format!(r#" {p}hAnchor="text""#));
    }
    if !has("vAnchor") {
        out.push_str(&format!(r#" {p}vAnchor="margin""#));
    }
    out
}

/// The tag of a frame with `anchors` before its own attributes, which stay as they are.
fn with_anchors(tag: &Tag, anchors: &str) -> String {
    let colon = if tag.prefix.is_empty() { "" } else { ":" };
    let mut out = format!("<{}{colon}{}{anchors}", tag.prefix, tag.name);
    for (key, value) in tag.attrs() {
        out.push_str(&format!(r#" {key}="{}""#, value.replace('"', "&quot;")));
    }
    out + if tag.kind == Kind::Empty { "/>" } else { ">" }
}

/// The tag of a frame with `first` before its own attributes, and `space` as its distance above and below. What only a drop
/// cap has goes (`cap`: the frame's x and y of zero are then Word's own and go too), and so does a place that is none.
fn frame(tag: &Tag, first: &str, space: Option<i64>, cap: bool) -> String {
    let colon = if tag.prefix.is_empty() { "" } else { ":" };
    let mut out = format!("<{}{colon}{}{first}", tag.prefix, tag.name);
    for (key, value) in tag.attrs() {
        let none = matches!(local(key), "x" | "y") && value == "0" && cap;
        if !none && !matches!(local(key), "dropCap" | "lines" | "vSpace") {
            out.push_str(&format!(r#" {key}="{}""#, value.replace('"', "&quot;")));
        }
    }
    if let Some(space) = space {
        out.push_str(&format!(r#" {}vSpace="{space}""#, prefix(tag)));
    }
    out + if tag.kind == Kind::Empty { "/>" } else { ">" }
}

/// The name of an attribute without its prefix.
fn local(key: &str) -> &str {
    key.rsplit_once(':').map_or(key, |(_, name)| name)
}

/// The prefix that the attributes of a frame have, with its colon.
fn prefix(tag: &Tag) -> String {
    let of_attrs = tag.attrs().find_map(|(key, _)| key.split_once(':').filter(|(prefix, _)| *prefix != "xmlns"));
    let prefix = of_attrs.map_or(tag.prefix, |(prefix, _)| prefix);
    if prefix.is_empty() { String::new() } else { format!("{prefix}:") }
}

/// A package just written with its drop caps; `bytes` when it has none.
pub(crate) fn restore_package(bytes: Vec<u8>) -> Vec<u8> {
    use craft_zip::Compression;

    let compression = |stored| if stored { Compression::Stored } else { Compression::Deflated };
    changed_package(&bytes, restore, compression).unwrap_or(bytes)
}

#[cfg(test)]
mod tests;
