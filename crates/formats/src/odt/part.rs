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

/// Gives the elements and attributes of a part the prefixes that every program writes, where its
/// root names those namespaces by others: a script that has read a file with a library of XML may
/// save it with `ns0:`, `ns1:` and so on. `None` where it has those, or cannot be read.
pub(super) fn named_as_usual(part: &[u8]) -> Option<Vec<u8>> {
    std::str::from_utf8(part).ok().and_then(with_usual_prefixes).map(String::into_bytes)
}

/// The prefixes of what is put in a part.
const PUT_IN: [&str; 3] = ["fo", "style", "text"];

/// Has the root element of a part name the namespaces of [`PUT_IN`] that it leaves out: a library of
/// XML writes only those that something in the part is of. Whether there were any.
pub(super) fn names_what_is_put_in(part: &mut Vec<u8>) -> bool {
    let Some((at, more)) = std::str::from_utf8(part).ok().and_then(|text| {
        let root = root_of(text)?;
        let tag = text.get(root.clone())?;
        let missing =
            PUT_IN.iter().filter(|prefix| attributes(tag).all(|(name, _)| tag.get(name).is_none_or(|n| n.strip_prefix("xmlns:") != Some(**prefix))));
        let more: String = missing.map(|prefix| format!(" xmlns:{prefix}=\"{}\"", uri_of(prefix))).collect();
        let name = tag.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(tag.len());
        Some((root.start + name, more)).filter(|(_, more)| !more.is_empty())
    }) else {
        return false;
    };
    part.splice(at..at, more.into_bytes());
    true
}

fn uri_of(prefix: &str) -> &'static str {
    NAMESPACES.iter().find(|(p, _)| *p == prefix).map_or("", |(_, uri)| uri)
}

/// The start of the root element's tag in a part, and its end.
fn root_of(text: &str) -> Option<Range<usize>> {
    let (from, _) = text.match_indices('<').find(|(i, _)| !text.get(i + 1..).is_some_and(|t| t.starts_with(['?', '!'])))?;
    Some(from..from + text.get(from..)?.find('>')?)
}

/// The names of a tag's attributes, each with the bytes it is at, and their values.
fn attributes(tag: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    let mut at = tag.find(|c: char| c.is_ascii_whitespace()).unwrap_or(tag.len());
    std::iter::from_fn(move || {
        let rest = tag.get(at..)?;
        let from = at + rest.find(|c: char| !c.is_ascii_whitespace())?;
        let equals = from + tag.get(from..)?.find('=')?;
        let quote = equals + tag.get(equals..)?.find(['"', '\''])?;
        let mark = tag.get(quote..)?.chars().next()?;
        let end = quote + 1 + tag.get(quote + 1..)?.find(mark)?;
        at = end + 1;
        let name = tag.get(from..equals)?.trim_end();
        Some((from..from + name.len(), tag.get(quote + 1..end)?))
    })
}

/// A part with the usual prefixes; `None` where it has them, or where one stands for something else.
fn with_usual_prefixes(text: &str) -> Option<String> {
    let root = text.get(root_of(text)?)?;
    let mut said: Vec<(&str, &str)> = Vec::new();
    for (name, uri) in attributes(root) {
        match root.get(name)? {
            "xmlns" => said.push(("", uri)),
            name => said.extend(name.strip_prefix("xmlns:").map(|prefix| (prefix, uri))),
        }
    }
    let usual = |uri: &str| NAMESPACES.iter().find(|(_, known)| *known == uri).map(|(prefix, _)| *prefix);
    let new: Vec<(&str, &str)> = said.iter().filter_map(|(prefix, uri)| Some((*prefix, usual(uri)?)).filter(|(old, new)| old != new)).collect();
    if new.is_empty() || new.iter().any(|(_, new)| said.iter().any(|(prefix, uri)| prefix == new && *uri != uri_of(new))) {
        return None;
    }
    let of = |prefix: &str| new.iter().find(|(old, _)| *old == prefix).map(|(_, new)| *new);
    // a namespace may be named twice, by its usual prefix too: that one is declared once
    let declared = |prefix: &str| {
        let first = |usual: &str| new.iter().find(|(_, new)| *new == usual).map(|(old, _)| *old);
        of(prefix).filter(|new| first(new) == Some(prefix) && !said.iter().any(|(prefix, _)| prefix == new))
    };
    // the name of an element without a prefix is of the namespace said without one, that of an
    // attribute of none
    let renamed = |name: &str, element: bool| match name.split_once(':') {
        Some(("xmlns", prefix)) => declared(prefix).map(|new| format!("xmlns:{new}")),
        Some((prefix, rest)) => of(prefix).map(|new| format!("{new}:{rest}")),
        None if name == "xmlns" => declared("").map(|new| format!("xmlns:{new}")),
        None if element => of("").map(|new| format!("{new}:{name}")),
        None => None,
    };
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(rest.get(..start)?);
        rest = rest.get(start..)?;
        // what is no tag stays as it is
        let whole = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">")].into_iter().find(|(open, _)| rest.starts_with(open));
        if let Some((_, close)) = whole {
            let end = rest.find(close)? + close.len();
            out.push_str(rest.get(..end)?);
            rest = rest.get(end..)?;
            continue;
        }
        let end = end_of_tag(rest)?;
        let tag = rest.get(..end)?;
        rest = rest.get(end..)?;
        let from = if tag.starts_with("</") { 2 } else { 1 };
        let to = from + tag.get(from..)?.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))?;
        out.push_str(tag.get(..from)?);
        let name = tag.get(from..to)?;
        out.push_str(renamed(name, true).as_deref().unwrap_or(name));
        let mut last = to;
        for (at, _) in attributes(tag) {
            out.push_str(tag.get(last..at.start)?);
            let name = tag.get(at.clone())?;
            out.push_str(renamed(name, false).as_deref().unwrap_or(name));
            last = at.end;
        }
        out.push_str(tag.get(last..)?);
    }
    out.push_str(rest);
    Some(out)
}

/// Where the tag at the start of `text` ends: a value may have a `>`.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, byte) in text.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(at + 1),
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {}
        }
    }
    None
}

/// Does a root element's tag name the namespaces used here by their usual prefixes?
pub(super) fn usual_prefixes(tag: &str) -> bool {
    names(tag, &PUT_IN)
}

/// Does a root element's tag have the usual namespaces for all of `prefixes`?
fn names(tag: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().all(|prefix| {
        let uri = uri_of(prefix);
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
        let tag = root_of(self.text).and_then(|root| self.text.get(root));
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
pub(super) fn rebuilt<T: AsRef<[u8]>>(bytes: &[u8], changed: &[(&str, Option<T>)], compressed: bool) -> Option<Vec<u8>> {
    use craft_zip::Compression::{Deflated, Stored};
    let mut package = Package::open(bytes, &Limits::DEFAULT).ok()?;
    let mut names: Vec<String> = package.names().map(str::to_string).collect();
    let more = changed.iter().filter(|(part, xml)| xml.is_some() && !names.iter().any(|n| n == part)).map(|(part, _)| part.to_string());
    names.extend(more.collect::<Vec<_>>());
    let mut out = craft_zip::Writer::new();
    for name in &names {
        // the type of the file goes first and as it is; most pictures are compressed already
        let small = name.starts_with("Pictures/") && ![".svg", ".svm", ".tif", ".emf", ".wmf", ".bmp"].iter().any(|end| name.ends_with(end));
        let how = if compressed && name != "mimetype" && !small { Deflated } else { Stored };
        let new = changed.iter().find(|(part, _)| part == name).and_then(|(_, new)| new.as_ref());
        match new {
            Some(new) => out.add(name, new.as_ref(), how).ok()?,
            None => out.add(name, &package.read(name).ok()??, how).ok()?,
        }
    }
    out.finish().ok()
}
