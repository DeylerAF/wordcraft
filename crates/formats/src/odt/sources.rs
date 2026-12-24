//! What a picture of a file is a bitmap of. A frame may offer one picture in several formats, in order of preference
//! (ODF 1.3 §10.4.2): an SVG drawing, a metafile of LibreOffice, a TIFF or a PDF, and after it a bitmap of it for the
//! programs that do not know the first. The shared reader takes the first one that it draws, and the shared writer
//! knows no other.
//!
//! The other one is kept among the document's media under a name that comes from its picture, as the SVG of a Word
//! file is ([`wordcraft_docx::source_stem`]), so that it goes where the picture goes and never with another one (an
//! SVG goes to a Word file too), and is written before it again.

use std::collections::BTreeMap;
use std::sync::Arc;

use craft_odf::{Limits, NAMESPACES, Package};
use craft_xml::{Canonical, Event, Options};
use wordcraft_doc::Document;

use super::part::{Attrs, Part, rebuilt};

const PARTS: [&str; 2] = ["styles.xml", "content.xml"];
/// How far into a picture its first element is looked for.
const HEAD: usize = 4096;

type Media = Vec<(String, Arc<Vec<u8>>)>;

/// The formats that are kept: how the names of their files end, and their media types.
const KINDS: [(&str, &str); 4] = [("svg", "image/svg+xml"), ("svm", ""), ("tif", "image/tiff"), ("pdf", "application/pdf")];

/// How the name of a file with this picture ends, for one that is kept.
fn ending(picture: &[u8]) -> Option<&'static str> {
    let svg = || {
        let head = String::from_utf8_lossy(&picture[..picture.len().min(HEAD)]);
        head.trim_start_matches('\u{feff}').trim_start().starts_with('<') && (head.contains("<svg") || head.contains(":svg"))
    };
    match picture {
        [b'V', b'C', b'L', b'M', b'T', b'F', ..] => Some("svm"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Some("tif"),
        [b'%', b'P', b'D', b'F', ..] => Some("pdf"),
        _ => svg().then_some("svg"),
    }
}

/// Does the shared reader take this picture?
fn is_drawn(picture: &[u8]) -> bool {
    craft_metafile::is_metafile(picture) || craft_flow::sniff_image(picture).is_some()
}

/// What the pictures of a file are bitmaps of, each under its name among the media.
pub(super) fn read(package: &[u8]) -> Media {
    sources(package).unwrap_or_default()
}

fn sources(package: &[u8]) -> Option<Media> {
    let mut package = Package::open(package, &Limits::DEFAULT).ok()?;
    let mut found = BTreeMap::new();
    for part in PARTS {
        let Some(xml) = package.read(part).ok().flatten() else { continue };
        for paths in frames(&xml).unwrap_or_default() {
            let mut source = None;
            for path in paths {
                let Some(picture) = package.read(path.trim_start_matches("./")).ok().flatten() else { continue };
                if !is_drawn(&picture) {
                    source.get_or_insert(picture);
                    continue;
                }
                if let Some((source, ending)) = source.and_then(|source: Vec<u8>| ending(&source).map(|ending| (source, ending))) {
                    found.entry(format!("{}{ending}", wordcraft_docx::source_stem(&picture))).or_insert_with(|| Arc::new(source));
                }
                break;
            }
        }
    }
    Some(found.into_iter().collect())
}

/// The paths of the pictures of each frame that has several and is nothing but them.
fn frames(xml: &[u8]) -> Option<Vec<Vec<String>>> {
    let names = Canonical::new(NAMESPACES);
    let options = Options::canonical(&names);
    let mut events = options.events(xml);
    let mut out = Vec::new();
    // the pictures of each open frame, none for one of an object
    let mut open: Vec<Option<Vec<String>>> = Vec::new();
    while let Some(event) = events.next().ok()? {
        match event {
            Event::Start { name, attrs } => match name.as_str() {
                "draw:frame" => open.push(Some(Vec::new())),
                "draw:image" => {
                    if let (Some(Some(frame)), Some(path)) = (open.last_mut(), Attrs(&attrs).owned("xlink:href")) {
                        frame.push(path);
                    }
                }
                "draw:object" | "draw:object-ole" | "draw:plugin" | "draw:applet" | "draw:floating-frame" => {
                    if let Some(frame) = open.last_mut() {
                        *frame = None;
                    }
                }
                _ => {}
            },
            Event::End { name } if name == "draw:frame" => out.extend(open.pop().flatten().filter(|paths| paths.len() > 1)),
            _ => {}
        }
    }
    Some(out)
}

/// A package that the shared writer made, with what its pictures are bitmaps of before them.
pub(super) fn write(bytes: Vec<u8>, doc: &Document) -> Vec<u8> {
    if !doc.media.keys().any(|name| wordcraft_docx::is_source(name)) {
        return bytes;
    }
    with_sources(&bytes, doc).unwrap_or(bytes)
}

fn with_sources(bytes: &[u8], doc: &Document) -> Option<Vec<u8>> {
    let mut package = Package::open(bytes, &Limits::DEFAULT).ok()?;
    let names = Canonical::new(NAMESPACES);
    let options = Options::canonical(&names);
    // by the path of each picture, the path, the media type and the bytes of what it is a bitmap of
    let mut found: BTreeMap<String, Option<(String, &str, &[u8])>> = BTreeMap::new();
    let mut new: Vec<(String, Vec<u8>)> = Vec::new();
    for name in PARTS {
        let Some(xml) = package.read(name).ok().flatten() else { continue };
        let xml = std::str::from_utf8(&xml).ok()?;
        let mut part = Part::new(xml);
        let mut events = options.events(xml.as_bytes());
        while let Some(event) = events.next().ok()? {
            let at = events.span();
            let Event::Start { name, attrs } = event else { continue };
            let Some(path) = Attrs(&attrs).owned("xlink:href").filter(|_| name == "draw:image") else { continue };
            let source = found.entry(path.clone()).or_insert_with(|| {
                let picture = package.read(&path).ok().flatten()?;
                let stem = wordcraft_docx::source_stem(&picture);
                let (name, source) = doc.media.range(stem.clone()..).next()?;
                let (ending, media_type) = KINDS.into_iter().find(|(ending, _)| name.strip_prefix(stem.as_str()) == Some(ending))?;
                let free = path.rsplit_once('.').map_or(path.as_str(), |(before, _)| before);
                Some((format!("{free}.{ending}"), media_type, source.as_slice()))
            });
            if let Some((path, media_type, _)) = source {
                let kind = if media_type.is_empty() { String::new() } else { format!(r#" draw:mime-type="{media_type}""#) };
                let path = craft_xml::esc_attr(path);
                part.replace(
                    at.start..at.start,
                    format!(r#"<draw:image xlink:href="{path}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"{kind}/>"#),
                );
            }
        }
        new.extend(part.done().map(|xml| (name.to_string(), xml.into_bytes())));
    }
    let found: Vec<(String, &str, &[u8])> = found.into_values().flatten().collect();
    if found.is_empty() {
        return None;
    }
    let manifest = String::from_utf8(package.read(craft_odf::MANIFEST_PATH).ok().flatten()?).ok()?;
    let end = manifest.rfind("</manifest:manifest>")?;
    let entry = |(path, media_type, _): &(String, &str, &[u8])| {
        format!(r#"<manifest:file-entry manifest:full-path="{}" manifest:media-type="{media_type}"/>"#, craft_xml::esc_attr(path))
    };
    let entries: String = found.iter().map(entry).collect();
    new.push((craft_odf::MANIFEST_PATH.to_string(), format!("{}{entries}{}", manifest.get(..end)?, manifest.get(end..)?).into_bytes()));
    new.extend(found.into_iter().map(|(path, _, source)| (path, source.to_vec())));
    let new: Vec<(&str, Option<Vec<u8>>)> = new.iter().map(|(name, part)| (name.as_str(), Some(part.clone()))).collect();
    rebuilt(bytes, &new, true)
}
