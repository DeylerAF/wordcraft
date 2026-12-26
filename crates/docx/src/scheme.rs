//! What a file says of its theme's format scheme and of the flags of its styles, which the shared
//! writer does not keep.
//!
//! The format scheme (`a:fmtScheme`, with `a:objectDefaults` and `a:extraClrSchemeLst`) holds the
//! fills, lines and effects that shapes refer to by index, so the writer's minimal scheme changes
//! how every untouched shape is drawn. The style flags (`w:semiHidden`, `w:unhideWhenUsed`,
//! `w:qFormat`, `w:locked`, `w:uiPriority`, `w:hidden`) decide which styles the gallery and the
//! Styles pane offer, and the writer derives some of them from the model's fewer booleans.
//!
//! Both are read from the package when it is read ([`read`]) and kept in the document as their XML,
//! and written back in place of the writer's ones ([`restore_package`], [`patch_markup`]).
//!
//! Rules of the kept format scheme:
//! - It is kept while the theme's name is the name the file gave it. Picking another theme in the
//!   program (which sets the name) gives the document the writer's own scheme: the effects belong
//!   to the theme. Changing a colour or a font keeps it, as Word keeps the effects when only the
//!   colours change.
//! - A picture fill of it refers to a relationship of the theme, which is not kept, so it is saved
//!   as a colour fill of the shape's colour in the same place: the indices of the styles stay right.
//! - A scheme too long to keep (a hostile file), or whose `a:` prefix or default namespace is not
//!   DrawingML, or that still refers to a relationship, is not kept. A kept scheme whose root has
//!   DrawingML as its default namespace gets that declaration too, since its names are unprefixed.
//!
//! Rules of the kept style flags: a style is matched by its id. A flag group is written back as it
//! was read while the model still holds the value it was read with; a flag the program changed is
//! written as the model says it now is.

use std::collections::{BTreeMap, HashMap};

use craft_zip::Archive;
use serde::{Deserialize, Serialize};
use wordcraft_doc::Document;

use crate::presets::{Edit, Kind, LIMITS, MAX_PART, Tags};

/// The passthrough key of the kept format scheme (JSON of [`ThemeKeep`]).
pub(crate) const THEME_KEY: &str = "wordcraft:theme.scheme";
/// The passthrough key of the kept style flags (JSON of [`StyleKeeps`]).
pub(crate) const STYLES_KEY: &str = "wordcraft:styles.flags";

const THEME_PART: &str = "word/theme/theme1.xml";
const STYLES_PART: &str = "word/styles.xml";
/// The longest XML kept of one part of the theme, in bytes.
const MAX_SCHEME_BYTES: usize = 64 * 1024;
/// The most styles whose flags are kept.
const MAX_STYLES: usize = 10_000;
pub(crate) const DML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The theme's format scheme as the file wrote it.
#[derive(Debug, Serialize, Deserialize)]
struct ThemeKeep {
    /// The theme's name as the document held it when it was read.
    name: String,
    /// `a:fmtScheme`, with the namespace declarations its prefixes need.
    format_scheme: String,
    /// `a:objectDefaults`, when the file had some worth keeping.
    object_defaults: Option<String>,
    /// `a:extraClrSchemeLst`, when the file had some worth keeping.
    extra_colour_schemes: Option<String>,
}

/// The flags of one style as the file wrote them, with the values the model held when read.
#[derive(Debug, Default, Serialize, Deserialize)]
struct StyleFlags {
    hidden: bool,
    quick: bool,
    locked: bool,
    priority: Option<u32>,
    /// The flag elements as the file wrote them, by slot (see [`SLOTS`]).
    slots: [String; SLOTS],
}

/// The kept flags of every style, by id.
#[derive(Debug, Default, Serialize, Deserialize)]
struct StyleKeeps {
    styles: BTreeMap<String, StyleFlags>,
}

/// The slots of the style-level flag elements, in the order the schema gives them (`CT_Style`):
/// `w:hidden`, `w:uiPriority`, `w:semiHidden` with `w:unhideWhenUsed`, `w:qFormat`, `w:locked`.
const SLOTS: usize = 5;

/// The slot a style-level flag element is in, `None` for an element that is not one.
fn slot_of(name: &str) -> Option<usize> {
    match name {
        "hidden" => Some(0),
        "uiPriority" => Some(1),
        "semiHidden" | "unhideWhenUsed" => Some(2),
        "qFormat" => Some(3),
        "locked" => Some(4),
        _ => None,
    }
}

/// Whether the slot of each flag is as the file had it: the slots that the model's `hidden` (the
/// writer derives `w:semiHidden` and `w:unhideWhenUsed` from it), `priority`, `quick` and `locked`
/// govern.
fn unchanged(model: &wordcraft_doc::Style, kept: &StyleFlags) -> [bool; SLOTS] {
    let hidden = model.hidden == kept.hidden;
    [hidden, model.priority == kept.priority, hidden, model.quick == kept.quick, model.locked == kept.locked]
}

/// Keep the format scheme and the style flags of the package `bytes` (as read, not decrypted again)
/// in `doc`.
pub(crate) fn read(bytes: &[u8], doc: &mut Document) {
    let theme = part_text(bytes, THEME_PART);
    let styles = part_text(bytes, STYLES_PART);
    read_parts(theme.as_deref(), styles.as_deref(), doc);
}

/// Keep the format scheme and the style flags of the Flat OPC file `text` in `doc`.
pub(crate) fn read_flat(text: &str, doc: &mut Document) {
    read_parts(flat_part(text, THEME_PART), flat_part(text, STYLES_PART), doc);
}

/// Keep what the theme part `theme` and the styles part `styles` say, when they are there.
fn read_parts(theme: Option<&str>, styles: Option<&str>, doc: &mut Document) {
    if let Some(keep) = theme.and_then(|text| theme_keep(text, doc))
        && let Ok(json) = serde_json::to_vec(&keep)
    {
        doc.passthrough.insert(THEME_KEY.into(), std::sync::Arc::new(json));
    }
    if let Some(text) = styles {
        let keeps = StyleKeeps { styles: style_flags(text, doc) };
        if let Ok(json) = serde_json::to_vec(&keeps) {
            doc.passthrough.insert(STYLES_KEY.into(), std::sync::Arc::new(json));
        }
    }
}

/// Give `to` the kept format scheme of `from`, for a theme copied from it. The kept scheme is used
/// only while the theme's name is the one the file gave, so the copied name decides.
pub fn copy_format_scheme(to: &mut Document, from: &Document) {
    to.passthrough.remove(THEME_KEY);
    if let Some(kept) = from.passthrough.get(THEME_KEY) {
        to.passthrough.insert(THEME_KEY.into(), std::sync::Arc::clone(kept));
    }
}

/// The package `bytes` with the format scheme and the style flags of `doc` written back.
pub(crate) fn restore_package(bytes: Vec<u8>, doc: &Document) -> Vec<u8> {
    if !doc.passthrough.contains_key(THEME_KEY) && !doc.passthrough.contains_key(STYLES_KEY) {
        return bytes;
    }
    crate::presets::changed_package(
        &bytes,
        |text| patch_markup(text, doc),
        |stored| {
            if stored { craft_zip::Compression::Stored } else { craft_zip::Compression::Deflated }
        },
    )
    .unwrap_or(bytes)
}

/// `text`, some markup of the package (a theme or a styles part, or a flat package), with the kept
/// format scheme and style flags of `doc` written back; `None` when nothing changes.
pub(crate) fn patch_markup(text: &str, doc: &Document) -> Option<String> {
    let mut out: Option<String> = None;
    if let Some(keep) = doc.passthrough.get(THEME_KEY).and_then(|b| serde_json::from_slice::<ThemeKeep>(b).ok())
        && keep.name == doc.settings.theme_name
        && text.contains("themeElements")
    {
        out = patch_theme(text, &keep).or(out);
    }
    if let Some(keeps) = doc.passthrough.get(STYLES_KEY).and_then(|b| serde_json::from_slice::<StyleKeeps>(b).ok())
        && text.contains("styles")
    {
        let base = out.clone().unwrap_or_else(|| text.to_string());
        out = patch_styles(&base, &keeps, doc).or(out);
    }
    out
}

/// The text of the part `name` of the package `bytes`.
pub(crate) fn part_text(bytes: &[u8], name: &str) -> Option<String> {
    let mut archive = Archive::open(bytes, LIMITS).ok()?;
    if archive.has_duplicate_names() {
        return None;
    }
    for i in 0..archive.len() {
        let entry = archive.virtual_entry_name(i).ok()??;
        if entry == name {
            let data = archive.read_virtual_index(i, MAX_PART).ok()??;
            return String::from_utf8(data).ok();
        }
    }
    None
}

/// The XML of the part `name` (a package part name) of the Flat OPC file `text`, as its
/// `pkg:xmlData` holds it.
pub(crate) fn flat_part<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    const OPEN: &str = "<pkg:xmlData>";
    const CLOSE: &str = "</pkg:xmlData>";
    let at = text.find(&format!("pkg:name=\"/{name}\""))?;
    let rest = text.get(at..)?;
    let start = rest.find(OPEN)? + OPEN.len();
    let body = rest.get(start..)?;
    body.get(..body.find(CLOSE)?)
}

/// The byte range of the first element `name` (any prefix) of `text`, from its start tag to its
/// end tag.
fn element_span(text: &str, name: &str) -> Option<(usize, usize)> {
    let tags = Tags { text, at: 0 };
    let mut start = None;
    for tag in tags {
        if tag.name != name {
            continue;
        }
        match tag.kind {
            Kind::Empty => return Some((tag.start, tag.end)),
            Kind::Open if start.is_none() => start = Some(tag.start),
            Kind::Close => return start.map(|s| (s, tag.end)),
            Kind::Open => {}
        }
    }
    None
}

/// The namespace declarations of the root element of `text`: the prefixed ones, and the default
/// one under the empty prefix.
fn root_declarations(text: &str) -> Vec<(String, String)> {
    let mut tags = Tags { text, at: 0 };
    let Some(root) = tags.next() else { return Vec::new() };
    root.attrs()
        .filter_map(|(key, value)| {
            if key == "xmlns" {
                return Some((String::new(), value.to_string()));
            }
            let prefix = key.strip_prefix("xmlns:")?;
            Some((prefix.to_string(), value.to_string()))
        })
        .collect()
}

/// The prefixes of `decls` that name the relationships namespace.
fn relationship_prefixes(decls: &[(String, String)]) -> Vec<String> {
    decls.iter().filter(|(_, uri)| uri == RELATIONSHIPS).map(|(p, _)| p.clone()).collect()
}

/// Whether some tag of `frag` has an attribute of a relationship prefix.
fn refers_to_relationship(frag: &str, prefixes: &[String]) -> bool {
    let mut tags = Tags { text: frag, at: 0 };
    tags.any(|tag| tag.attrs().any(|(key, _)| key.split_once(':').is_some_and(|(p, _)| prefixes.iter().any(|rel| rel == p))))
}

/// `raw`, a whole element, with the namespace declarations of the root `decls` added to its start
/// tag (those it declares itself are left as they are). The empty prefix is the default namespace.
fn with_declarations(raw: &str, decls: &[(String, String)]) -> Option<String> {
    // The start tag ends at the first `>` outside an attribute value, which may hold a `>`.
    let start = Tags { text: raw, at: 0 }.next()?;
    let open_end = start.end.checked_sub(1)?;
    let (head, tail) = raw.split_at(open_end);
    // An empty element ends its start tag with `/`, which stays last.
    let (head, slash) = match head.strip_suffix('/') {
        Some(rest) => (rest, "/"),
        None => (head, ""),
    };
    let declared: Vec<&str> = start.attrs().map(|(key, _)| key).collect();
    let mut out = String::with_capacity(raw.len() + 256);
    out.push_str(head);
    for (prefix, uri) in decls {
        let key = if prefix.is_empty() { "xmlns".to_string() } else { format!("xmlns:{prefix}") };
        if prefix == "a" || declared.contains(&key.as_str()) {
            continue;
        }
        out.push_str(&format!(" {key}=\"{uri}\""));
    }
    out.push_str(slash);
    out.push_str(tail);
    Some(out)
}

/// The fragment of `text` (one element, from its start tag to its end tag) with the declarations
/// of its root, or `None` when it cannot be kept: a relationship it still refers to, or the
/// `a:` prefix not meaning DrawingML.
fn kept_fragment(text: &str, span: (usize, usize), decls: &[(String, String)], replace_pictures: bool) -> Option<String> {
    let raw = text.get(span.0..span.1)?;
    if raw.len() > MAX_SCHEME_BYTES {
        return None;
    }
    let frag = with_declarations(raw, decls)?;
    let frag = if replace_pictures { replace_picture_fills(&frag)? } else { frag };
    let prefixes = relationship_prefixes(decls);
    let own = relationship_prefixes(&root_declarations(&frag));
    let all: Vec<String> = prefixes.into_iter().chain(own).collect();
    if refers_to_relationship(&frag, &all) || frag.len() > MAX_SCHEME_BYTES {
        return None;
    }
    Some(frag)
}

/// `frag` with each picture fill of its fill lists (`a:fillStyleLst`, `a:bgFillStyleLst`) saved as
/// a colour fill of the shape's colour.
fn replace_picture_fills(frag: &str) -> Option<String> {
    let mut edit = Edit::new(frag);
    let mut stack: Vec<&str> = Vec::new();
    // The start and depth of the picture fill being read, when it is an entry of a list.
    let mut open: Option<(usize, usize)> = None;
    let tags = Tags { text: frag, at: 0 };
    for tag in tags {
        let in_list = matches!(stack.last(), Some(&"fillStyleLst") | Some(&"bgFillStyleLst"));
        match tag.kind {
            Kind::Empty => {
                if in_list && tag.name == "blipFill" {
                    edit.replace(tag.start, tag.end, &colour_fill(tag.prefix));
                }
            }
            Kind::Open => {
                if in_list && tag.name == "blipFill" && open.is_none() {
                    open = Some((tag.start, stack.len()));
                }
                stack.push(tag.name);
            }
            Kind::Close => {
                stack.pop();
                if let Some((start, depth)) = open
                    && tag.name == "blipFill"
                    && depth == stack.len()
                {
                    edit.replace(start, tag.end, &colour_fill(tag.prefix));
                    open = None;
                }
            }
        }
    }
    Some(edit.finish().unwrap_or_else(|| frag.to_string()))
}

/// The colour fill that stands in for a picture fill: the shape's own colour, written with the
/// prefix the file uses for DrawingML.
fn colour_fill(prefix: &str) -> String {
    let p = if prefix.is_empty() { String::new() } else { format!("{prefix}:") };
    format!("<{p}solidFill><{p}schemeClr val=\"phClr\"/></{p}solidFill>")
}

/// The kept format scheme of the theme of `text`, or `None` when there is none to keep.
fn theme_keep(text: &str, doc: &Document) -> Option<ThemeKeep> {
    let decls = root_declarations(text);
    // The `a:` prefix, and the default namespace the scheme's unprefixed names would take, must
    // mean DrawingML, or the scheme's references would mean something else.
    if decls.iter().any(|(p, uri)| (p == "a" || p.is_empty()) && uri != DML) {
        return None;
    }
    let scheme = kept_fragment(text, element_span(text, "fmtScheme")?, &decls, true)?;
    let object_defaults = element_span(text, "objectDefaults").and_then(|s| kept_fragment(text, s, &decls, false));
    let extra_colour_schemes = element_span(text, "extraClrSchemeLst").and_then(|s| kept_fragment(text, s, &decls, false));
    Some(ThemeKeep { name: doc.settings.theme_name.clone(), format_scheme: scheme, object_defaults, extra_colour_schemes })
}

/// `text`, the theme part as the writer wrote it, with the kept scheme in place of its own.
fn patch_theme(text: &str, keep: &ThemeKeep) -> Option<String> {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    edits.push(replace_span(text, "fmtScheme", Some(keep.format_scheme.clone()))?);
    if let Some(od) = &keep.object_defaults {
        edits.extend(replace_span(text, "objectDefaults", Some(od.clone())));
    }
    if let Some(ex) = &keep.extra_colour_schemes {
        edits.extend(replace_span(text, "extraClrSchemeLst", Some(ex.clone())));
    }
    splice(text, edits)
}

fn replace_span(text: &str, name: &str, with: Option<String>) -> Option<(usize, usize, String)> {
    let (start, end) = element_span(text, name)?;
    Some((start, end, with?))
}

/// `text` with each edit `(start, end, new)` applied; the edits must not overlap.
fn splice(text: &str, mut edits: Vec<(usize, usize, String)>) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (start, end, new) in edits {
        out.push_str(text.get(done..start)?);
        out.push_str(&new);
        done = end;
    }
    out.push_str(text.get(done..)?);
    Some(out)
}

/// The longest XML of one style's flags kept, in bytes; a longer one (a hostile file) is not kept.
const MAX_FLAG_BYTES: usize = 4096;

/// The id the reader gives a paragraph style whose file id it does not keep: the English ids of
/// the contents styles, for a file that names them in another language (the reader's `toc` rule).
fn canonical_id(name: &str) -> Option<String> {
    let lower = name.trim().to_ascii_lowercase();
    if lower == "toc heading" {
        return Some("TOCHeading".into());
    }
    let level: u8 = lower.strip_prefix("toc ")?.parse().ok()?;
    (1..=9).contains(&level).then(|| format!("TOC{level}"))
}

/// The styles of `doc` by id, the first of each id (the one a lookup by id finds).
fn styles_by_id(doc: &Document) -> HashMap<&str, &wordcraft_doc::Style> {
    let mut map = HashMap::with_capacity(doc.styles.styles.len());
    for style in &doc.styles.styles {
        map.entry(style.id.as_str()).or_insert(style);
    }
    map
}

/// The flags of every style of `text` (the styles part), by the id the model gives it, with the
/// values `doc` holds.
fn style_flags(text: &str, doc: &Document) -> BTreeMap<String, StyleFlags> {
    let mut out = BTreeMap::new();
    let by_id = styles_by_id(doc);
    let mut depth = 0usize;
    // The file's id, its depth, whether it is a paragraph style, and its name, of the style being read.
    let mut style: Option<(String, usize, bool)> = None;
    let mut name: Option<String> = None;
    let mut slots: [String; SLOTS] = Default::default();
    // The slot and start of a flag element that is not empty, and the depth it opened at.
    let mut open: Option<(usize, usize, usize)> = None;
    let tags = Tags { text, at: 0 };
    for tag in tags {
        let level = depth;
        match tag.kind {
            Kind::Open | Kind::Empty => {
                if tag.prefix == "w" && tag.name == "style" && style.is_none() && tag.kind == Kind::Open {
                    if let Some(id) = tag.attr("w:styleId").filter(|i| !i.is_empty()) {
                        let paragraph = tag.attr("w:type").is_none_or(|t| t == "paragraph");
                        style = Some((id.to_string(), level, paragraph));
                        name = None;
                        slots = Default::default();
                    }
                } else if let Some((_, style_level, _)) = &style
                    && level == style_level + 1
                    && tag.prefix == "w"
                {
                    if tag.name == "name" {
                        name = tag.attr("w:val").map(str::to_string);
                    }
                    if let Some(slot) = slot_of(tag.name) {
                        if tag.kind == Kind::Empty {
                            if let Some(group) = slots.get_mut(slot) {
                                group.push_str(text.get(tag.start..tag.end).unwrap_or(""));
                            }
                        } else {
                            open = Some((slot, tag.start, level));
                        }
                    }
                }
                if tag.kind == Kind::Open {
                    depth += 1;
                }
            }
            Kind::Close => {
                depth = depth.saturating_sub(1);
                if let Some((slot, start, opened)) = open
                    && opened == depth
                {
                    if let Some(group) = slots.get_mut(slot) {
                        group.push_str(text.get(start..tag.end).unwrap_or(""));
                    }
                    open = None;
                }
                let closes_style = matches!(&style, Some((_, at, _)) if *at == depth) && tag.name == "style";
                if closes_style && let Some((id, _, paragraph)) = style.take() {
                    let fits = slots.iter().all(|s| s.len() <= MAX_FLAG_BYTES);
                    let model_id =
                        if by_id.contains_key(id.as_str()) { Some(id) } else { name.as_deref().filter(|_| paragraph).and_then(canonical_id) };
                    if let Some(model) = model_id.and_then(|m| by_id.get(m.as_str()).map(|s| (m, *s))) {
                        let (id, model) = model;
                        if fits && out.len() < MAX_STYLES && !out.contains_key(&id) {
                            out.insert(
                                id,
                                StyleFlags {
                                    hidden: model.hidden,
                                    quick: model.quick,
                                    locked: model.locked,
                                    priority: model.priority,
                                    slots: std::mem::take(&mut slots),
                                },
                            );
                        }
                    }
                }
            }
        }
    }
    out
}

/// A `w:style` of the styles part as the writer wrote it: its id, its flag elements (slot, start,
/// end), and where a flag goes when there is none.
struct StyledSpan {
    id: String,
    flags: Vec<(usize, usize, usize)>,
    insert_at: usize,
}

/// The children of a `w:style` that come before its flags in the schema.
const BEFORE_FLAGS: [&str; 6] = ["name", "aliases", "basedOn", "next", "link", "autoRedefine"];

fn styled_spans(text: &str) -> Vec<StyledSpan> {
    let mut out: Vec<StyledSpan> = Vec::new();
    let mut depth = 0usize;
    // The style being read, its depth, and the start of its first child that comes after the flags'
    // place (its `pPr`, `rPr`…), when one has come.
    let mut current: Option<(StyledSpan, usize, Option<usize>)> = None;
    let mut open: Option<(usize, usize, usize)> = None;
    let tags = Tags { text, at: 0 };
    for tag in tags {
        let level = depth;
        match tag.kind {
            Kind::Open | Kind::Empty => {
                if tag.prefix == "w" && tag.name == "style" && current.is_none() && tag.kind == Kind::Open {
                    if let Some(id) = tag.attr("w:styleId").filter(|i| !i.is_empty()) {
                        current = Some((StyledSpan { id: id.to_string(), flags: Vec::new(), insert_at: tag.end }, level, None));
                    }
                } else if let Some((span, style_level, first_other)) = current.as_mut()
                    && level == *style_level + 1
                {
                    let slot = if tag.prefix == "w" { slot_of(tag.name) } else { None };
                    if let Some(slot) = slot {
                        if tag.kind == Kind::Empty {
                            span.flags.push((slot, tag.start, tag.end));
                        } else {
                            open = Some((slot, tag.start, level));
                        }
                    } else if !BEFORE_FLAGS.contains(&tag.name) && first_other.is_none() {
                        *first_other = Some(tag.start);
                    }
                }
                if tag.kind == Kind::Open {
                    depth += 1;
                }
            }
            Kind::Close => {
                depth = depth.saturating_sub(1);
                if let Some((slot, start, opened)) = open
                    && opened == depth
                {
                    if let Some((span, _, _)) = current.as_mut() {
                        span.flags.push((slot, start, tag.end));
                    }
                    open = None;
                }
                let closes_style = matches!(&current, Some((_, at, _)) if *at == depth) && tag.name == "style";
                if closes_style && let Some((mut span, _, first_other)) = current.take() {
                    span.insert_at = first_other.unwrap_or(tag.start);
                    out.push(span);
                }
            }
        }
    }
    out
}

/// `text`, the styles part as the writer wrote it, with the kept flags of the styles it still has
/// in place of its own. A slot whose model value changed since the file was read keeps what the
/// writer wrote.
fn patch_styles(text: &str, keeps: &StyleKeeps, doc: &Document) -> Option<String> {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let by_id = styles_by_id(doc);
    for span in styled_spans(text) {
        let Some(kept) = keeps.styles.get(&span.id) else { continue };
        let Some(model) = by_id.get(span.id.as_str()) else { continue };
        let same = unchanged(model, kept);
        let mut written: [String; SLOTS] = Default::default();
        for (slot, start, end) in &span.flags {
            let (Some(group), Some(part)) = (written.get_mut(*slot), text.get(*start..*end)) else { return None };
            group.push_str(part);
        }
        let mut group = String::new();
        for (slot, same) in same.iter().enumerate() {
            let (Some(kept_slot), Some(written_slot)) = (kept.slots.get(slot), written.get(slot)) else { return None };
            group.push_str(if *same { kept_slot } else { written_slot });
        }
        if span.flags.is_empty() {
            if !group.is_empty() {
                edits.push((span.insert_at, span.insert_at, group));
            }
            continue;
        }
        // The first flag takes the group, the others go.
        let mut flags = span.flags;
        flags.sort_by_key(|f| f.1);
        for (i, (_, start, end)) in flags.iter().enumerate() {
            edits.push((*start, *end, if i == 0 { group.clone() } else { String::new() }));
        }
    }
    splice(text, edits)
}

#[cfg(test)]
mod tests;
