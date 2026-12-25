//! Preset shapes in a package (`a:prstGeom`, ECMA-376 §20.1.9.18).
//!
//! The shared reader and writer know the presets with a [`ShapeKind`] of their own; they read any
//! other as the nearest of those, and what they save is that one. So that a callout or a
//! flowchart symbol stays what it is, its geometry is changed in the markup before it is read
//! for a custom one that says which preset it is, with its adjust values ([`packed`]), and
//! changed back after the package is written.
//!
//! [`ShapeKind`]: wordcraft_doc::para::ShapeKind

use craft_zip::{Archive, Compression, Limits, Writer};
use wordcraft_doc::freeform::{FreePath, Freeform};
use wordcraft_doc::preset::{self, Preset};

/// The second point of a custom geometry that stands for a preset, points.
const MARK: [f32; 2] = [8191.0, 4093.0];
/// An adjust value is a point: its ten thousands, and the rest.
const TENS: f64 = 10_000.0;
/// English Metric Units in a point.
const EMU: f64 = 12_700.0;

/// As much of a package as the shared reader takes.
pub(crate) const LIMITS: Limits = Limits { max_entries: 20_000, max_total_bytes: 1024 * 1024 * 1024 };
pub(crate) const MAX_PART: u64 = 256 * 1024 * 1024;

/// The points that stand for `preset`: its place in the catalogue and how many values it has, the
/// mark, and each value.
fn packed(preset: &Preset) -> Option<Vec<[f32; 2]>> {
    let index = preset::index_of(&preset.name)?;
    let values = preset.adjust.iter().map(|v| [(v / TENS).trunc() as f32, (v % TENS) as f32]);
    Some([[index as f32, preset.adjust.len() as f32], MARK].into_iter().chain(values).collect())
}

/// The preset that `points` stand for; `None` for the geometry of any other shape.
fn unpacked(points: &[[f32; 2]]) -> Option<Preset> {
    let near = |a: f32, b: f32| (a - b).abs() < 0.25;
    let [[index, count], mark, values @ ..] = points else { return None };
    if !(near(mark[0], MARK[0]) && near(mark[1], MARK[1]) && near(*count, values.len() as f32) && near(*index, index.round()) && *index > -0.25) {
        return None;
    }
    let values: Vec<f64> = values.iter().map(|[tens, rest]| f64::from(tens.round()) * TENS + f64::from(rest.round())).collect();
    Preset::new(preset::at_index(index.round() as usize)?, &values)
}

/// The freeform that stands for `preset` in the shared model, for a shape `w` × `h` whose line is
/// `alpha` opaque.
pub(crate) fn stand_in(preset: &Preset, w: f32, h: f32, alpha: f32) -> Option<Freeform> {
    let paths = vec![FreePath { pts: packed(preset)?, closed: true }];
    Some(Freeform { w, h, paths, alpha, ink: None, order: None })
}

/// The preset a freeform of the shared model stands for.
pub(crate) fn stood_for(freeform: &Freeform) -> Option<Preset> {
    match freeform.paths.as_slice() {
        [one] if one.closed && !freeform.is_ink() => unpacked(&one.pts),
        _ => None,
    }
}

/// A package just written with its presets as they are named; `bytes` when it has none.
pub(crate) fn restore_package(bytes: Vec<u8>) -> Vec<u8> {
    changed_package(&bytes, restore, |stored| if stored { Compression::Stored } else { Compression::Deflated }).unwrap_or(bytes)
}

/// `bytes` with each part of markup that `change` changes; `None` when it changes none, or when the
/// package can't be read (the shared reader says why).
/// `compression` is told whether an entry was stored uncompressed.
pub(crate) fn changed_package(bytes: &[u8], change: impl Fn(&str) -> Option<String>, compression: impl Fn(bool) -> Compression) -> Option<Vec<u8>> {
    let mut archive = Archive::open(bytes, LIMITS).ok()?;
    if archive.has_duplicate_names() {
        return None;
    }
    let mut changed: std::collections::HashMap<usize, String> = Default::default();
    for i in 0..archive.len() {
        let name = archive.virtual_entry_name(i).ok()??;
        if name.len() < 4 || !name.get(name.len() - 4..).is_some_and(|end| end.eq_ignore_ascii_case(".xml")) {
            continue;
        }
        let part = archive.read_virtual_index(i, MAX_PART).ok()??;
        if let Some(new) = std::str::from_utf8(&part).ok().and_then(&change) {
            changed.insert(i, new);
        }
    }
    if changed.is_empty() {
        return None;
    }
    let mut out = Writer::new();
    for i in 0..archive.len() {
        if archive.entry_is_dir(i).ok()? == Some(true) {
            continue;
        }
        let name = archive.virtual_entry_name(i).ok()??;
        let how = compression(archive.is_stored(&name) == Some(true));
        match changed.remove(&i) {
            Some(new) => out.add(&name, new.as_bytes(), how).ok()?,
            None => out.add(&name, &archive.read_virtual_index(i, MAX_PART).ok()??, how).ok()?,
        }
    }
    out.finish().ok()
}

/// `text`, some markup, with the presets the shared reader doesn't know changed for custom
/// geometries. `None` when there are none.
///
/// Only a shape's own geometry (`wps:wsp`), not a picture's, nor a connector's: the reader takes
/// the nearest of the three connectors it draws, glued ends and all.
pub(crate) fn mark(text: &str) -> Option<String> {
    if !text.contains("prstGeom") {
        return None;
    }
    let mut edit = Edit::new(text);
    // Inside a shape whose geometry hasn't come yet, and whether it is a text box.
    let mut shape: Option<bool> = None;
    let mut tags = Tags { text, at: 0 };
    while let Some(tag) = tags.next() {
        match (tag.name, tag.kind) {
            ("wsp", kind) => shape = (kind == Kind::Open).then_some(false),
            ("cNvSpPr", Kind::Open | Kind::Empty) if shape.is_some() => shape = Some(matches!(tag.attr("txBox"), Some("1" | "true" | "on"))),
            // A connector, or past where the geometry is.
            ("cNvCnPr" | "custGeom" | "style" | "txbx" | "linkedTxbx" | "txbxContent" | "bodyPr", _) => shape = None,
            ("prstGeom", Kind::Open | Kind::Empty) => {
                let Some(text_box) = shape.take() else { continue };
                let Some((preset, end)) = read_preset(&mut tags, &tag) else { continue };
                // The reader makes a rectangle of a text box whatever its shape.
                let known = if text_box { preset.name == "rect" } else { preset::own_kind(&preset.name, &preset.adjust).is_some() };
                if !known && let Some(points) = packed(&preset) {
                    edit.replace(tag.start, end, &custom_geometry(tag.prefix, &points));
                }
            }
            _ => {}
        }
    }
    edit.finish()
}

/// `text`, some markup, with the custom geometries that stand for presets changed back. `None`
/// when there are none.
pub(crate) fn restore(text: &str) -> Option<String> {
    if !text.contains("custGeom") {
        return None;
    }
    let mut edit = Edit::new(text);
    let mut tags = Tags { text, at: 0 };
    while let Some(tag) = tags.next() {
        if tag.name != "custGeom" || tag.kind != Kind::Open {
            continue;
        }
        let mut points: Vec<[f32; 2]> = Vec::new();
        let mut end = None;
        for inner in tags.by_ref() {
            if inner.name == "custGeom" && inner.kind == Kind::Close {
                end = Some(inner.end);
                break;
            }
            // More points than any preset has values: a drawing.
            if inner.name == "pt" && points.len() < preset::MAX_ADJUST + 3 {
                let at = |name: &str| inner.attr(name).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| (v / EMU) as f32);
                points.push([at("x").unwrap_or(f32::NAN), at("y").unwrap_or(f32::NAN)]);
            }
        }
        if let (Some(end), Some(preset)) = (end, unpacked(&points)) {
            edit.replace(tag.start, end, &preset_geometry(tag.prefix, &preset));
        }
    }
    edit.finish()
}

/// The preset of the `a:prstGeom` that begins with `tag`, and where it ends. `None` for a preset
/// the catalogue doesn't have, or one worked out by formulas.
fn read_preset(tags: &mut Tags<'_>, tag: &Tag<'_>) -> Option<(Preset, usize)> {
    let name = tag.attr("prst")?;
    let mut values: Vec<Option<f64>> = Vec::new();
    let mut end = tag.end;
    if tag.kind == Kind::Open {
        end = loop {
            let inner = tags.next()?;
            if inner.name == "prstGeom" {
                break inner.end;
            }
            if inner.name != "gd" || inner.kind == Kind::Close {
                continue;
            }
            // `adj` alone, or `adj1`, `adj2`…; the others (`hf`, `vf`) are the preset's own.
            let Some(number) = inner.attr("name").and_then(|n| n.strip_prefix("adj")) else { continue };
            let i = if number.is_empty() { 0 } else { number.parse::<usize>().ok()?.checked_sub(1)? };
            let value: f64 = inner.attr("fmla")?.trim().strip_prefix("val")?.trim().parse().ok()?;
            if i >= preset::MAX_ADJUST {
                return None;
            }
            if values.len() <= i {
                values.resize(i + 1, None);
            }
            *values.get_mut(i)? = Some(value);
        };
    }
    // Those the file leaves out in the middle are the preset's own.
    let own = Preset::new(name, &[])?.values();
    let values: Vec<f64> = values.iter().enumerate().map(|(i, v)| v.or_else(|| own.get(i).copied()).unwrap_or(0.0)).collect();
    Some((Preset::new(name, &values)?, end))
}

/// The preset of the first `a:prstGeom` of `text`, some markup.
pub(crate) fn first_preset(text: &str) -> Option<Preset> {
    let mut tags = Tags { text, at: 0 };
    let tag = tags.find(|tag| tag.name == "prstGeom")?;
    read_preset(&mut tags, &tag).map(|(preset, _)| preset)
}

fn colon(prefix: &str) -> &str {
    if prefix.is_empty() { "" } else { ":" }
}

/// `a:custGeom` with a closed path through `points`.
fn custom_geometry(prefix: &str, points: &[[f32; 2]]) -> String {
    let p = format!("{prefix}{}", colon(prefix));
    let emu = |v: f32| (f64::from(v) * EMU).round() as i64;
    let mut out = format!(r#"<{p}custGeom><{p}avLst/><{p}gdLst/><{p}ahLst/><{p}cxnLst/><{p}rect l="0" t="0" r="r" b="b"/><{p}pathLst><{p}path>"#);
    for (i, [x, y]) in points.iter().enumerate() {
        let step = if i == 0 { "moveTo" } else { "lnTo" };
        out.push_str(&format!(r#"<{p}{step}><{p}pt x="{}" y="{}"/></{p}{step}>"#, emu(*x), emu(*y)));
    }
    out.push_str(&format!("<{p}close/></{p}path></{p}pathLst></{p}custGeom>"));
    out
}

/// `a:prstGeom` as Word writes it: every adjust value once there is one, by the names the preset
/// gives them.
pub(crate) fn preset_geometry(prefix: &str, preset: &Preset) -> String {
    let p = format!("{prefix}{}", colon(prefix));
    let name = &preset.name;
    if preset.adjust.is_empty() {
        return format!(r#"<{p}prstGeom prst="{name}"><{p}avLst/></{p}prstGeom>"#);
    }
    let values = preset.values();
    // A lone value is `adj`, but for these.
    let numbered =
        values.len() > 1 || matches!(name.as_str(), "bentConnector3" | "curvedConnector3" | "frame" | "mathPlus" | "mathMinus" | "mathMultiply");
    let mut guides: Vec<(String, i64)> =
        values.iter().enumerate().map(|(i, v)| (if numbered { format!("adj{}", i + 1) } else { "adj".to_string() }, v.round() as i64)).collect();
    guides.extend(factors(name).iter().map(|(n, v)| (n.to_string(), *v)));
    let guides: String = guides.iter().map(|(n, v)| format!(r#"<{p}gd name="{n}" fmla="val {v}"/>"#)).collect();
    format!(r#"<{p}prstGeom prst="{name}"><{p}avLst>{guides}</{p}avLst></{p}prstGeom>"#)
}

/// The values of a preset that aren't for changing it, which it has beside the adjust ones: how
/// much its points are stretched to reach its frame.
fn factors(name: &str) -> &'static [(&'static str, i64)] {
    match name {
        "star5" | "pentagon" => &[("hf", 105_146), ("vf", 110_557)],
        "star7" | "heptagon" => &[("hf", 102_572), ("vf", 105_210)],
        "star6" => &[("hf", 115_470)],
        "star10" => &[("hf", 105_146)],
        "hexagon" => &[("vf", 115_470)],
        "decagon" => &[("vf", 105_146)],
        _ => &[],
    }
}

/// A text being changed in places, from its start on.
pub(crate) struct Edit<'a> {
    text: &'a str,
    /// How much of `text` is in `out` already.
    done: usize,
    out: String,
}

impl<'a> Edit<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Edit { text, done: 0, out: String::new() }
    }

    pub(crate) fn replace(&mut self, start: usize, end: usize, new: &str) {
        self.out.push_str(self.text.get(self.done..start).unwrap_or(""));
        self.out.push_str(new);
        self.done = end;
    }

    pub(crate) fn finish(mut self) -> Option<String> {
        if self.done == 0 {
            return None;
        }
        self.out.push_str(self.text.get(self.done..).unwrap_or(""));
        Some(self.out)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Open,
    Close,
    Empty,
}

/// A tag of some markup and where it is in it.
pub(crate) struct Tag<'a> {
    pub(crate) prefix: &'a str,
    /// Its name without the prefix.
    pub(crate) name: &'a str,
    /// What is between the name and the end.
    rest: &'a str,
    pub(crate) kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl<'a> Tag<'a> {
    /// The value of attribute `name`, as written.
    pub(crate) fn attr(&self, name: &str) -> Option<&'a str> {
        self.attrs().find(|(key, _)| *key == name).map(|(_, value)| value)
    }

    /// Whether it may declare a namespace.
    pub(crate) fn declares(&self) -> bool {
        self.rest.contains("xmlns")
    }

    /// Its attributes, with their prefixes, and their values, as written.
    pub(crate) fn attrs(&self) -> impl Iterator<Item = (&'a str, &'a str)> + use<'a> {
        let mut rest = self.rest;
        std::iter::from_fn(move || {
            let (key, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, next) = after.get(1..)?.split_once(quote)?;
            rest = next;
            Some((key.trim(), value))
        })
    }
}

/// The tags of some markup, in order; comments, instructions and character data are skipped.
pub(crate) struct Tags<'a> {
    pub(crate) text: &'a str,
    pub(crate) at: usize,
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let start = self.at + self.text.get(self.at..)?.find('<')?;
            let rest = self.text.get(start..)?;
            let other = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">")].into_iter().find(|(open, _)| rest.starts_with(open));
            if let Some((_, close)) = other {
                self.at = start + rest.find(close)? + close.len();
                continue;
            }
            // Up to the first `>` out of an attribute's value.
            let mut quote = None;
            let long = rest.bytes().position(|b| {
                match quote {
                    Some(q) if b == q => quote = None,
                    None if matches!(b, b'"' | b'\'') => quote = Some(b),
                    _ => {}
                }
                quote.is_none() && b == b'>'
            })?;
            self.at = start + long + 1;
            let inside = rest.get(1..long)?;
            let (inside, kind) = match (inside.strip_prefix('/'), inside.strip_suffix('/')) {
                (Some(name), _) => (name, Kind::Close),
                (None, Some(tag)) => (tag, Kind::Empty),
                (None, None) => (inside, Kind::Open),
            };
            let (full, attrs) = inside.split_at(inside.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inside.len()));
            let (prefix, name) = full.split_once(':').unwrap_or(("", full));
            return Some(Tag { prefix, name, rest: attrs, kind, start, end: self.at });
        }
    }
}

#[cfg(test)]
mod tests;
