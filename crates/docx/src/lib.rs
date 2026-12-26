//! WordCraft DOCX reader and writer (ECMA-376 / ISO/IEC 29500 WordprocessingML).
//!
//! Delegates file-format parsing and serialization to `craft-docx`, adapting
//! between the shared `craft-wordmodel` and WordCraft's application document model.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod charts;
mod diagrams;
mod drop_caps;
mod fit;
mod looks;
mod model_bridge;
mod presets;
mod scheme;
pub use scheme::copy_format_scheme;
mod unstyled;
mod vectors;

use std::cell::RefCell;
use std::sync::Arc;

use wordcraft_doc::picture_look::PictureLook;

pub use craft_docx::{
    DEFAULT_SPIN_COUNT, DocxError, EmbeddedFont, Flavor, MAX_PASSWORD_CHARS, MAX_SOURCES, MAX_XML_FILE, PASSWORD_REQUIRED, PasswordCheck,
    WRONG_PASSWORD, XmlKind, check_password, check_protection_password, encrypt, encrypt_standard_for_tests, encrypt_with_spin_count, package_title,
    protection_hash, sniff_xml,
};

pub fn decrypt(bytes: &[u8], password: Option<&str>) -> Result<Vec<u8>, DocxError> {
    wordcraft_doc::cfb_guard::check(bytes).map_err(DocxError::Xml)?;
    craft_docx::decrypt(bytes, password)
}

pub fn is_encrypted(bytes: &[u8]) -> bool {
    wordcraft_doc::cfb_guard::check(bytes).is_ok() && craft_docx::is_encrypted(bytes)
}

pub use model_bridge::{from_shared_model, to_shared_model};
pub use vectors::{is_source, source_stem};

/// An alternative format chunk's content, as a [`ChunkImporter`] gets it.
pub struct AltChunk<'a> {
    pub content_type: &'a str,
    pub part: &'a str,
    pub bytes: &'a [u8],
}

/// Turns a chunk into a document; `None` leaves the chunk out.
pub type ChunkImporter<'a> = &'a dyn Fn(&AltChunk) -> Option<wordcraft_doc::Document>;

/// How [`read_with`] reads a package.
#[derive(Clone, Copy, Default)]
pub struct ReadOptions<'a> {
    pub password: Option<&'a str>,
    pub chunks: Option<ChunkImporter<'a>>,
}

/// Read a package into WordCraft's document model.
pub fn read(bytes: &[u8]) -> Result<wordcraft_doc::Document, DocxError> {
    read_with(bytes, &Default::default())
}

/// Read a package with a password.
pub fn read_with_password(bytes: &[u8], password: Option<&str>) -> Result<wordcraft_doc::Document, DocxError> {
    read_with(bytes, &ReadOptions { password, ..Default::default() })
}

/// Read a package with options.
pub fn read_with(bytes: &[u8], opts: &ReadOptions) -> Result<wordcraft_doc::Document, DocxError> {
    let keeps = looks::Keeps::default();
    let bridge_importer = |shared_chunk: &craft_docx::AltChunk| -> Option<craft_wordmodel::Document> {
        let importer = opts.chunks?;
        let chunk = AltChunk { content_type: shared_chunk.content_type, part: shared_chunk.part, bytes: shared_chunk.bytes };
        let doc = importer(&chunk)?;
        match model_bridge::to_shared_marked(&doc, &|look| looks::keep(&keeps, looks::Kept::Look(look)), &|_| Vec::new()) {
            Ok(shared) => Some(shared),
            Err(e) => {
                log::warn!("docx: dropping alt chunk {}: {e}", chunk.part);
                None
            }
        }
    };

    // An encrypted package is opened here, so that its drawings can be looked at too.
    let opened = if is_encrypted(bytes) { Some(decrypt(bytes, opts.password)?) } else { None };
    let bytes = opened.as_deref().unwrap_or(bytes);
    let plain = charts::read(bytes);
    let bytes = plain.as_deref().unwrap_or(bytes);
    let plain = diagrams::read(bytes);
    let bytes = plain.as_deref().unwrap_or(bytes);
    // Read once and thrown away: not worth compressing.
    let marked = presets::changed_package(bytes, |text| marked(text, &keeps), |_| craft_zip::Compression::Stored);
    let shared_opts = craft_docx::ReadOptions {
        password: if opened.is_some() { None } else { opts.password },
        chunks: opts.chunks.as_ref().map(|_| &bridge_importer as craft_docx::ChunkImporter),
    };

    let shared = craft_docx::read_with(marked.as_deref().unwrap_or(bytes), &shared_opts)?;
    let looks = looks::resolved(keeps.take(), &shared.settings.theme_colors);
    let mut doc = model_bridge::from_shared_marked(shared, looks)?;
    scheme::read(bytes, &mut doc);
    unstyled::settle(bytes, &mut doc);
    doc.media.extend(vectors::read(bytes));
    Ok(doc)
}

/// `text`, some markup, with what the shared reader doesn't know in terms it does: the presets of
/// shapes ([`presets::mark`]), the looks of pictures ([`looks::mark`]) and the letters of drop caps
/// ([`drop_caps::mark_letters`]). `None` when it has none.
fn marked(text: &str, keeps: &looks::Keeps) -> Option<String> {
    let presets = presets::mark(text);
    let looks = looks::mark(presets.as_deref().unwrap_or(text), keeps).or(presets);
    drop_caps::mark_letters(looks.as_deref().unwrap_or(text)).or(looks)
}

/// Read a Word XML file (`.xml`).
pub fn read_xml(bytes: &[u8]) -> Result<wordcraft_doc::Document, DocxError> {
    let keeps = looks::Keeps::default();
    let marked = std::str::from_utf8(bytes).ok().and_then(|text| marked(text, &keeps));
    let shared = craft_docx::read_xml(marked.as_ref().map_or(bytes, |text| text.as_bytes()))?;
    let looks = looks::resolved(keeps.take(), &shared.settings.theme_colors);
    let mut doc = model_bridge::from_shared_marked(shared, looks)?;
    if let Ok(text) = std::str::from_utf8(bytes) {
        scheme::read_flat(text, &mut doc);
        unstyled::settle_flat(text, &mut doc);
    }
    Ok(doc)
}

/// What a document has that the shared model doesn't: the looks of its pictures by their numbers, and
/// its drop caps in the order of the characters that stand for them.
struct Marked {
    looks: Vec<Arc<PictureLook>>,
    caps: Vec<drop_caps::DropCap>,
}

/// `doc` for the shared writer, with a number where each picture has a look and a character where
/// each drop cap is, and what they stand for.
fn numbered(doc: &wordcraft_doc::Document) -> Result<(craft_wordmodel::Document, Marked), DocxError> {
    let (looks, caps) = (RefCell::new(Vec::new()), drop_caps::DropCaps::default());
    let number = |look| {
        let mut looks = looks.borrow_mut();
        looks.push(look);
        u32::try_from(looks.len()).ok()
    };
    let shared = model_bridge::to_shared_marked(doc, &number, &|p| caps.put(doc, p))?;
    Ok((shared, Marked { looks: looks.take(), caps: caps.take() }))
}

/// Write a document as `.docx`.
pub fn write(doc: &wordcraft_doc::Document) -> Result<Vec<u8>, DocxError> {
    let (shared, marked) = numbered(doc)?;
    craft_docx::write(&shared).map(|bytes| finished(bytes, doc, &marked))
}

/// Write a document with a specific package flavor.
pub fn write_as(doc: &wordcraft_doc::Document, flavor: Flavor) -> Result<Vec<u8>, DocxError> {
    let (shared, marked) = numbered(doc)?;
    craft_docx::write_as(&shared, flavor).map(|bytes| finished(bytes, doc, &marked))
}

/// Write a Word package with the already-confirmed loss of radio interactivity.
pub fn write_as_flattening_radios(doc: &wordcraft_doc::Document, flavor: Flavor) -> Result<Vec<u8>, DocxError> {
    let (shared, marked) = numbered(doc)?;
    let options = craft_docx::WriteOptions { flatten_radio_controls: true, ..Default::default() };
    craft_docx::write_as_with_options(&shared, flavor, options).map(|bytes| finished(bytes, doc, &marked))
}

/// A package the shared writer wrote of `doc` with what that writer doesn't know: its drop caps, the
/// names of its preset shapes, the looks and the vector sources of its pictures, the looks and the
/// workbooks of its charts, the points of its diagrams, the theme's format scheme and the flags of its
/// styles.
fn finished(bytes: Vec<u8>, doc: &wordcraft_doc::Document, marked: &Marked) -> Vec<u8> {
    let bytes = drop_caps::restore_package(looks::restore_package(presets::restore_package(bytes), &marked.looks), &marked.caps);
    diagrams::write(charts::write(vectors::write(scheme::restore_package(bytes, doc), &doc.media)))
}

/// Write a document as a Flat OPC XML file.
pub fn write_flat(doc: &wordcraft_doc::Document) -> Result<Vec<u8>, DocxError> {
    let (shared, marked) = numbered(doc)?;
    let bytes = craft_docx::write_flat(&shared)?;
    let Ok(text) = std::str::from_utf8(&bytes) else { return Ok(bytes) };
    let text = presets::restore(text).unwrap_or_else(|| text.to_string());
    let text = looks::restore(&text, &marked.looks).unwrap_or(text);
    let text = drop_caps::restore(&text, &marked.caps).unwrap_or(text);
    let text = scheme::patch_markup(&text, doc).unwrap_or(text);
    Ok(text.into_bytes())
}

/// Write a document as Word 2003 XML.
pub fn write_wordml2003(doc: &wordcraft_doc::Document) -> Result<Vec<u8>, DocxError> {
    let shared = to_shared_model(doc)?;
    craft_docx::write_wordml2003(&shared)
}

/// Draw a chart.
pub fn chart_items(spec: &wordcraft_doc::chart::ChartSpec, theme: &[wordcraft_doc::Rgb], w: f32, h: f32) -> Vec<wordcraft_doc::graphic::GraphicItem> {
    let (Ok(shared_spec), Ok(shared_theme)) = (
        model_bridge::convert_ref::<_, craft_wordmodel::chart::ChartSpec>(spec),
        model_bridge::convert_ref::<_, Vec<craft_wordmodel::props::Rgb>>(theme),
    ) else {
        return Vec::new();
    };
    let shared_items = craft_docx::chart_items(&shared_spec, &shared_theme, w, h);
    model_bridge::convert(shared_items).unwrap_or_else(|e| {
        log::warn!("docx: chart items could not be converted: {e}");
        Vec::new()
    })
}

/// Write a chart part.
pub fn chart_xml(spec: &wordcraft_doc::chart::ChartSpec) -> Vec<u8> {
    let Ok(shared_spec) = model_bridge::convert_ref(spec) else {
        return Vec::new();
    };
    craft_docx::chart_xml(&shared_spec).into_bytes()
}

/// Draw SmartArt.
pub fn smart_art_items(
    spec: &wordcraft_doc::smart_art::SmartArtSpec,
    theme: &[wordcraft_doc::Rgb],
    w: f32,
    h: f32,
) -> Vec<wordcraft_doc::graphic::GraphicItem> {
    let (Ok(shared_spec), Ok(shared_theme)) = (
        model_bridge::convert_ref::<_, craft_wordmodel::smart_art::SmartArtSpec>(spec),
        model_bridge::convert_ref::<_, Vec<craft_wordmodel::props::Rgb>>(theme),
    ) else {
        return Vec::new();
    };
    let shared_items = craft_docx::smart_art_items(&shared_spec, &shared_theme, w, h);
    model_bridge::convert(shared_items).unwrap_or_else(|e| {
        log::warn!("docx: smart art items could not be converted: {e}");
        Vec::new()
    })
}

/// Read bibliography sources from a `b:Sources` file.
pub fn read_sources(bytes: &[u8]) -> Result<Sources, DocxError> {
    let shared = craft_docx::read_sources(bytes)?;
    Ok(Sources { sources: model_bridge::convert(shared.sources).map_err(|e| DocxError::Xml(e.to_string()))?, style: shared.style })
}

/// The font files embedded in the document's font table.
pub fn embedded_fonts(doc: &wordcraft_doc::Document) -> Vec<EmbeddedFont> {
    let mut shared = craft_wordmodel::Document::new();
    shared.passthrough = doc.passthrough.clone();
    craft_docx::embedded_fonts(&shared)
}

/// A `b:Sources` document read into the document model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    pub sources: Vec<wordcraft_doc::Source>,
    pub style: Option<String>,
}
