//! The XML of an OpenDocument file changed in place, by the bytes of what changes: nothing else of
//! it is touched.

use std::ops::Range;

use craft_odf::units::length_pt;
use craft_odf::{Limits, NAMESPACES, Package};

/// The largest length of a style that is used, points (22 inches).
const MAX_LENGTH: f32 = 1584.0;

/// What the first files of the format called two of its namespaces, and what it calls them.
const OLD_NAMES: [(&str, &str); 2] = [
    ("\"http://www.w3.org/1999/XSL/Format\"", "\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\""),
    ("\"http://www.w3.org/2000/svg\"", "\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\""),
];

/// Gives the namespaces that the root element of a part names as the first files did the names of
/// today. Whether there were any.
pub(super) fn named_as_today(part: &mut Vec<u8>) -> bool {
    let Some(from) = part.windows(8).position(|w| w == b"<office:") else { return false };
    let Some(to) = part.iter().skip(from).position(|b| *b == b'>').map(|n| from + n) else { return false };
    let Some(root) = part.get(from..to).and_then(|tag| std::str::from_utf8(tag).ok()) else { return false };
    let new = OLD_NAMES.iter().fold(root.to_string(), |tag, (old, new)| tag.replace(old, new));
    if new == root {
        return false;
    }
    part.splice(from..to, new.into_bytes());
    true
}

/// Does a root element's tag name the namespaces used here by their usual prefixes?
pub(super) fn usual_prefixes(tag: &str) -> bool {
    names(tag, &["fo", "style", "text"])
}

/// Does a root element's tag have the usual namespaces for all of `prefixes`?
fn names(tag: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().all(|prefix| {
        let uri = NAMESPACES.iter().find(|(p, _)| p == prefix).map_or("", |(_, uri)| uri);
        ['"', '\''].iter().any(|quote| tag.contains(&format!("xmlns:{prefix}={quote}{uri}{quote}")))
    })
}

/// A part of the file and what changes in it.
pub(super) struct Part<'a> {
    pub(super) text: &'a str,
    edits: Vec<(Range<usize>, String)>,
}

impl<'a> Part<'a> {
    pub(super) fn new(text: &'a str) -> Part<'a> {
        Part { text, edits: Vec::new() }
    }

    /// What is at `at` with the changes made in it, as a part of its own.
    pub(super) fn piece(&self, at: Range<usize>) -> Option<Part<'a>> {
        let within = |r: &Range<usize>| r.start >= at.start && r.end <= at.end;
        let edits = self.edits.iter().filter(|(r, _)| within(r)).map(|(r, put)| (r.start - at.start..r.end - at.start, put.clone())).collect();
        Some(Part { text: self.text.get(at.clone())?, edits })
    }

    /// The bytes in the part of the attribute `name` of the start tag at `tag`, and of its value.
    fn attr(&self, tag: &Range<usize>, name: &str) -> Option<(Range<usize>, Range<usize>)> {
        let (whole, value) = attr_of(self.text.get(tag.clone())?, name)?;
        let of = |r: Range<usize>| tag.start + r.start..tag.start + r.end;
        Some((of(whole), of(value)))
    }

    /// Gives the attribute `name` of the start tag at `tag` the value `value`, stated or not.
    pub(super) fn set_attr(&mut self, tag: &Range<usize>, name: &str, value: &str) {
        let value = craft_xml::esc_attr(value);
        match self.attr(tag, name) {
            Some((_, at)) => self.replace(at, value.to_string()),
            None => self.add_attrs(tag, format!(" {name}=\"{value}\"")),
        }
    }

    /// Takes the attribute `name` out of the start tag at `tag`.
    pub(super) fn drop_attr(&mut self, tag: &Range<usize>, name: &str) {
        if let Some((whole, _)) = self.attr(tag, name) {
            self.replace(whole, String::new());
        }
    }

    pub(super) fn is_empty_element(&self, tag: &Range<usize>) -> bool {
        self.text.get(tag.clone()).is_some_and(|t| t.ends_with("/>"))
    }

    /// Does the part have the namespaces of drawings by their usual prefixes?
    pub(super) fn names_drawings(&self) -> bool {
        let root = self.text.match_indices('<').find(|(i, _)| !self.text.get(i + 1..).is_some_and(|t| t.starts_with(['?', '!'])));
        let tag = root.and_then(|(i, _)| self.text.get(i..i + self.text.get(i..)?.find('>')?));
        tag.is_some_and(|tag| names(tag, &["draw", "svg", "xlink"]))
    }

    /// Puts `with` in the place of the bytes `at`.
    pub(super) fn replace(&mut self, at: Range<usize>, with: String) {
        self.edits.push((at, with));
    }

    /// Gives the paragraph whose start tag is at `tag` the style `style`.
    pub(super) fn name_style(&mut self, tag: &Range<usize>, style: &str) {
        self.set_attr(tag, "text:style-name", style);
    }

    /// Adds attributes (each after a space) to the start tag at `tag`.
    pub(super) fn add_attrs(&mut self, tag: &Range<usize>, attrs: String) {
        let at = tag.end.saturating_sub(if self.is_empty_element(tag) { 2 } else { 1 });
        self.edits.push((at..at, attrs));
    }

    /// Adds `child` as the first thing in the element `name`, whose start tag is at `tag`.
    pub(super) fn add_child(&mut self, tag: &Range<usize>, name: &str, child: &str) {
        if self.is_empty_element(tag) {
            self.edits.push((tag.end.saturating_sub(2)..tag.end, format!(">{child}</{name}>")));
        } else {
            self.edits.push((tag.end..tag.end, child.to_string()));
        }
    }

    /// The part with its changes made, if there are any.
    pub(super) fn done(mut self) -> Option<String> {
        if self.edits.is_empty() {
            return None;
        }
        // what is put in at a place goes before what takes the place of the text there
        self.edits.sort_by_key(|(at, _)| (at.start, at.end));
        let mut out = String::with_capacity(self.text.len() + self.edits.iter().map(|(_, put)| put.len()).sum::<usize>());
        let mut from = 0;
        for (at, put) in &self.edits {
            // of two that change the same thing the first is made
            if at.start < from {
                continue;
            }
            out.push_str(self.text.get(from..at.start)?);
            out.push_str(put);
            from = at.end;
        }
        out.push_str(self.text.get(from..)?);
        Some(out)
    }
}

/// An element's attributes, their names canonical.
pub(super) struct Attrs<'a>(pub(super) &'a [(String, String)]);

impl Attrs<'_> {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// The value of a property for one side (`fo:margin-left`), else the one for all of them.
    pub(super) fn side(&self, name: &str, side: &str) -> Option<&str> {
        self.get(&format!("{name}-{side}")).or_else(|| self.get(name))
    }

    pub(super) fn owned(&self, name: &str) -> Option<String> {
        self.get(name).map(str::to_string)
    }

    pub(super) fn length(&self, name: &str) -> Option<f32> {
        self.get(name).and_then(length_pt).map(|v| v as f32).filter(|v| v.is_finite()).map(|v| v.clamp(-MAX_LENGTH, MAX_LENGTH))
    }
}

/// Where in a start tag its attribute `name` is, and the value of it without its quotes.
fn attr_of(tag: &str, name: &str) -> Option<(Range<usize>, Range<usize>)> {
    let mut at = tag.find(char::is_whitespace)?;
    // from one attribute to the next, so that nothing in a value is taken for one
    while let Some(eq) = tag.get(at..)?.find('=').map(|n| at + n) {
        let quote = eq + 1 + tag.get(eq + 1..)?.find(['"', '\''])?;
        let from = quote + 1;
        let to = from + tag.get(from..)?.find(tag.get(quote..from)?)?;
        let before = tag.get(at..eq)?;
        if before.trim() == name {
            let start = at + before.len() - before.trim_start().len();
            return Some((start..to + 1, from..to));
        }
        at = to + 1;
    }
    None
}

/// The package `bytes` with some of its parts changed, or new: `compressed` as one that is saved is, or not
/// at all, for one that is only read once more.
pub(super) fn rebuilt(bytes: &[u8], changed: &[(&str, Option<String>)], compressed: bool) -> Option<Vec<u8>> {
    use craft_zip::Compression::{Deflated, Stored};
    let mut package = Package::open(bytes, &Limits::DEFAULT).ok()?;
    let mut names: Vec<String> = package.names().map(str::to_string).collect();
    let more = changed.iter().filter(|(part, xml)| xml.is_some() && !names.iter().any(|n| n == part)).map(|(part, _)| part.to_string());
    names.extend(more.collect::<Vec<_>>());
    let mut out = craft_zip::Writer::new();
    for name in &names {
        // the type of the file goes first and as it is; most pictures are compressed already
        let how = if compressed && name != "mimetype" && !name.starts_with("Pictures/") { Deflated } else { Stored };
        let new = changed.iter().find(|(part, _)| part == name).and_then(|(_, xml)| xml.as_ref());
        match new {
            Some(xml) => out.add(name, xml.as_bytes(), how).ok()?,
            None => out.add(name, &package.read(name).ok()??, how).ok()?,
        }
    }
    out.finish().ok()
}
