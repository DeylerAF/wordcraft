//! The vector source of a picture in a package (`asvg:svgBlip`, [MS-ODRAWXML] §2.3.2.1).
//!
//! An icon, or any other picture of Word that is vector graphics, is in a package twice: as the
//! picture its markup names, for older programs, and as the SVG it comes from, which an extension
//! of the same `a:blip` names and Word draws in place of the other. The shared reader and writer
//! know the first one only. The SVG is kept among the document's media under a name that comes
//! from the bytes of its picture ([`key`]), so that it goes where the picture goes and never with
//! another one, and is written beside it again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use craft_zip::{Archive, Compression, Writer};

use crate::presets::{Edit, Kind, LIMITS, MAX_PART, Tag, Tags};

/// How the names of vector sources among a document's media begin.
const PREFIX: &str = "vector-";
const EXTENSION: &str = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";
const NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";

/// The name the vector source of the picture `bytes` has among a document's media.
fn key(bytes: &[u8]) -> String {
    source_stem(bytes) + "svg"
}

/// The name that what the picture `bytes` comes from has among a document's media, up to the ending
/// that says its format: FNV-1a of the picture, and its length. Word knows an SVG there, and an
/// OpenDocument file other formats too.
pub fn source_stem(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{PREFIX}{hash:016x}-{:x}.", bytes.len())
}

/// Whether what a document keeps under `name` is what one of its pictures comes from, and no picture that it shows.
pub fn is_source(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// The vector sources of the pictures of the package `bytes`, each with the name it is kept under.
pub(crate) fn read(bytes: &[u8]) -> Vec<(String, Arc<Vec<u8>>)> {
    sources(bytes).unwrap_or_default()
}

fn sources(bytes: &[u8]) -> Option<Vec<(String, Arc<Vec<u8>>)>> {
    let mut package = Package::open(bytes)?;
    let mut found: BTreeMap<String, Arc<Vec<u8>>> = BTreeMap::new();
    for part in package.markup() {
        let Some(text) = package.text(&part).filter(|text| text.contains("svgBlip")) else { continue };
        let Some(rels) = rels_of(&part).and_then(|name| package.text(&name)) else { continue };
        let targets: HashMap<String, String> = relations(&rels).filter_map(|r| Some((r.id.to_string(), resolved(&part, r.target)?))).collect();
        for (picture, vector) in pairs(&text) {
            let (Some(picture), Some(vector)) = (targets.get(picture), targets.get(vector)) else { continue };
            let Some(name) = package.bytes(picture).map(|b| key(&b)) else { continue };
            if !found.contains_key(&name)
                && let Some(svg) = package.bytes(vector)
            {
                found.insert(name, Arc::new(svg));
            }
        }
    }
    Some(found.into_iter().collect())
}

/// The relations of each picture of `text` that has a vector source, and of that.
fn pairs(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut picture = None;
    for tag in (Tags { text, at: 0 }) {
        match (tag.name, tag.kind) {
            ("blip", Kind::Open) => picture = embed(&tag).map(|(_, id)| id),
            ("blip", _) => picture = None,
            ("svgBlip", Kind::Open | Kind::Empty) => out.extend(picture.zip(embed(&tag).map(|(_, id)| id))),
            _ => {}
        }
    }
    out
}

/// The relation a picture's tag names, and the prefix it does so with.
fn embed<'a>(tag: &Tag<'a>) -> Option<(&'a str, &'a str)> {
    tag.attrs().find_map(|(key, id)| key.strip_suffix(":embed").map(|prefix| (prefix, id)))
}

/// The package `bytes`, just written, with the vector sources that `media`, its document's, has for
/// its pictures.
pub(crate) fn write(bytes: Vec<u8>, media: &BTreeMap<String, Arc<Vec<u8>>>) -> Vec<u8> {
    if !media.keys().any(|name| name.starts_with(PREFIX)) {
        return bytes;
    }
    with_sources(&bytes, media).unwrap_or(bytes)
}

fn with_sources(bytes: &[u8], media: &BTreeMap<String, Arc<Vec<u8>>>) -> Option<Vec<u8>> {
    let mut package = Package::open(bytes)?;
    let mut taken: HashSet<String> = package.names.iter().map(|name| name.to_ascii_lowercase()).collect();
    // The part of each picture that has a source, and the part and the bytes of that.
    let mut vectors: BTreeMap<String, (String, Arc<Vec<u8>>)> = BTreeMap::new();
    for part in package.names.clone() {
        if !part.contains("/media/") {
            continue;
        }
        let Some(source) = package.bytes(&part).and_then(|b| media.get(&key(&b))) else { continue };
        let stem = part.rsplit_once('.').map_or(part.as_str(), |(stem, _)| stem);
        let free = std::iter::once(format!("{stem}.svg"))
            .chain((2..).map(|n| format!("{stem}-{n}.svg")))
            .find(|name| !taken.contains(&name.to_ascii_lowercase()))?;
        taken.insert(free.to_ascii_lowercase());
        vectors.insert(part, (free, source.clone()));
    }
    let mut changed: HashMap<String, String> = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    for part in package.markup() {
        let Some(rels_part) = rels_of(&part) else { continue };
        let Some(rels) = package.text(&rels_part) else { continue };
        // A relation to a picture with a source, and what the one to the source is called.
        let ids: HashSet<&str> = relations(&rels).map(|r| r.id).collect();
        let with: HashMap<&str, (String, &str)> = relations(&rels)
            .filter_map(|r| {
                let picture = resolved(&part, r.target)?;
                let (picture, _) = vectors.get_key_value(&picture)?;
                let id =
                    std::iter::once(format!("{}svg", r.id)).chain((2..).map(|n| format!("{}svg{n}", r.id))).find(|id| !ids.contains(id.as_str()))?;
                Some((r.id, (id, picture.as_str())))
            })
            .collect();
        if with.is_empty() {
            continue;
        }
        let Some(text) = package.text(&part) else { continue };
        let mut told: HashSet<&str> = HashSet::new();
        let Some(new) = tell(&text, &with, &mut told) else { continue };
        let mut edit = Edit::new(&rels);
        for r in relations(&rels) {
            let Some((id, picture)) = with.get(r.id).filter(|_| told.contains(r.id)) else { continue };
            let Some((vector, _)) = vectors.get(*picture) else { continue };
            let file = vector.rsplit('/').next().unwrap_or(vector);
            let folder = r.target.rsplit_once('/').map_or(String::new(), |(folder, _)| format!("{folder}/"));
            let prefix = if r.prefix.is_empty() { String::new() } else { format!("{}:", r.prefix) };
            edit.replace(r.end, r.end, &format!(r#"<{prefix}Relationship Id="{id}" Type="{}" Target="{folder}{file}"/>"#, r.kind));
            used.insert(vector.clone());
        }
        changed.insert(rels_part, edit.finish()?);
        changed.insert(part, new);
    }
    if used.is_empty() {
        return None;
    }
    let types = package.text("[Content_Types].xml")?;
    if let Some(types_with) = typed(&types, "svg", "image/svg+xml") {
        changed.insert("[Content_Types].xml".to_string(), types_with);
    }
    let added = vectors.values().filter(|(name, _)| used.contains(name)).map(|(name, source)| (name.as_str(), source.as_slice()));
    package.with(changed, added, &HashSet::new())
}

/// `text` with an extension in each `a:blip` whose picture has a source in `with`, and in `told`
/// the relations of those pictures. `None` when there are none.
fn tell<'a>(text: &str, with: &HashMap<&'a str, (String, &str)>, told: &mut HashSet<&'a str>) -> Option<String> {
    let mut edit = Edit::new(text);
    let mut tags = Tags { text, at: 0 };
    while let Some(tag) = tags.next() {
        if tag.name != "blip" || tag.kind == Kind::Close {
            continue;
        }
        let Some((r, id)) = embed(&tag) else { continue };
        let Some((id, (vector, _))) = with.get_key_value(id) else { continue };
        let a = if tag.prefix.is_empty() { String::new() } else { format!("{}:", tag.prefix) };
        let extension =
            format!(r#"<{a}extLst><{a}ext uri="{EXTENSION}"><asvg:svgBlip xmlns:asvg="{NAMESPACE}" {r}:embed="{vector}"/></{a}ext></{a}extLst>"#);
        if tag.kind == Kind::Empty {
            let open = text.get(tag.start..tag.end)?.strip_suffix("/>")?.trim_end();
            edit.replace(tag.start, tag.end, &format!("{open}>{extension}</{a}blip>"));
            told.insert(id);
            continue;
        }
        // After its effects; one with extensions of its own is left as it is.
        let mut own = false;
        for inner in tags.by_ref() {
            own |= inner.name == "extLst";
            if inner.name == "blip" && inner.kind == Kind::Close {
                if !own {
                    edit.replace(inner.start, inner.start, &extension);
                    told.insert(id);
                }
                break;
            }
        }
    }
    edit.finish()
}

/// The types of a package with the one of its parts that end in `extension`; `None` when it has it.
pub(crate) fn typed(types: &str, extension: &str, content: &str) -> Option<String> {
    let mut first = None;
    for tag in (Tags { text: types, at: 0 }) {
        match tag.name {
            "Types" if tag.kind == Kind::Open => first = Some((tag.end, tag.prefix)),
            "Default" if tag.attr("Extension").is_some_and(|e| e.eq_ignore_ascii_case(extension)) => return None,
            _ => {}
        }
    }
    let (at, prefix) = first?;
    let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix}:") };
    let mut edit = Edit::new(types);
    edit.replace(at, at, &format!(r#"<{prefix}Default Extension="{extension}" ContentType="{content}"/>"#));
    edit.finish()
}

/// A package being read.
pub(crate) struct Package<'a> {
    archive: Archive<'a>,
    /// The names of its parts, in order.
    pub(crate) names: Vec<String>,
    /// Where each one is; names are told apart whatever their capitals.
    at: HashMap<String, usize>,
}

impl<'a> Package<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Option<Self> {
        let mut archive = Archive::open(bytes, LIMITS).ok()?;
        if archive.has_duplicate_names() {
            return None;
        }
        let mut names = Vec::new();
        let mut at = HashMap::new();
        for i in 0..archive.len() {
            if archive.entry_is_dir(i).ok()? == Some(true) {
                continue;
            }
            let name = archive.virtual_entry_name(i).ok()??;
            at.insert(name.to_ascii_lowercase(), i);
            names.push(name);
        }
        Some(Package { archive, names, at })
    }

    /// The names of its parts of markup.
    pub(crate) fn markup(&self) -> Vec<String> {
        self.names.iter().filter(|name| name.len() > 4 && name.to_ascii_lowercase().ends_with(".xml")).cloned().collect()
    }

    pub(crate) fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let at = *self.at.get(&name.to_ascii_lowercase())?;
        self.archive.read_virtual_index(at, MAX_PART).ok()?
    }

    pub(crate) fn text(&mut self, name: &str) -> Option<String> {
        String::from_utf8(self.bytes(name)?).ok()
    }

    /// The package with the texts of `changed` in place of the parts of those names, without those of
    /// `left_out`, and with the parts `added` behind the others.
    pub(crate) fn with<'b>(
        &mut self,
        mut changed: HashMap<String, String>,
        added: impl Iterator<Item = (&'b str, &'b [u8])>,
        left_out: &HashSet<String>,
    ) -> Option<Vec<u8>> {
        let mut out = Writer::new();
        for name in self.names.clone().into_iter().filter(|name| !left_out.contains(name)) {
            let how = if self.archive.is_stored(&name) == Some(true) { Compression::Stored } else { Compression::Deflated };
            match changed.remove(&name) {
                Some(new) => out.add(&name, new.as_bytes(), how).ok()?,
                None => out.add(&name, &self.bytes(&name)?, how).ok()?,
            }
        }
        for (name, bytes) in added {
            out.add(name, bytes, Compression::Deflated).ok()?;
        }
        out.finish().ok()
    }
}

/// The part that has the relations of `part`.
pub(crate) fn rels_of(part: &str) -> Option<String> {
    let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
    (!folder.ends_with("_rels")).then(|| if folder.is_empty() { format!("_rels/{name}.rels") } else { format!("{folder}/_rels/{name}.rels") })
}

/// The part that `target`, said by a relation of `part`, is; `None` when it is out of the package.
pub(crate) fn resolved(part: &str, target: &str) -> Option<String> {
    if target.contains(':') {
        return None;
    }
    let mut path: Vec<&str> = if target.starts_with('/') { Vec::new() } else { part.split('/').collect() };
    path.pop();
    for step in target.trim_start_matches('/').split('/') {
        match step {
            "" | "." => {}
            ".." => {
                path.pop()?;
            }
            step => path.push(step),
        }
    }
    Some(path.join("/"))
}

/// A relation, and where it ends in the text that says it.
pub(crate) struct Relation<'a> {
    prefix: &'a str,
    pub(crate) id: &'a str,
    kind: &'a str,
    pub(crate) target: &'a str,
    end: usize,
}

/// The relations in `text` to parts of the package.
pub(crate) fn relations(text: &str) -> impl Iterator<Item = Relation<'_>> {
    (Tags { text, at: 0 })
        .filter(|tag| tag.name == "Relationship" && tag.kind == Kind::Empty && tag.attr("TargetMode") != Some("External"))
        .filter_map(|tag| {
            Some(Relation { prefix: tag.prefix, id: tag.attr("Id")?, kind: tag.attr("Type")?, target: tag.attr("Target")?, end: tag.end })
        })
}

#[cfg(test)]
mod tests;
