//! Files whose styles say nothing about the document defaults (`w:docDefaults`). Word reads each half on its own. A missing
//! `w:rPrDefault`, or no styles part at all, gives Calibri 12 points, and Arial for Arabic and Hebrew. An element that is there
//! gives what it says, and what it leaves out is Times New Roman of 10 points (the shared reader does that already). A missing
//! `w:pPrDefault` gives 278/240 of a line and 8 points after each paragraph, and an empty one single spacing with no space (also
//! the shared reader's). The values go into the model, so a save writes what Word shows and the file looks the same after it.

use std::sync::Arc;

use craft_xml::{El, Local};
use wordcraft_doc::Document;
use wordcraft_doc::props::LineSpacing;

use crate::scheme::{flat_part, part_text};

/// The font and size of text that a missing `w:rPrDefault` leaves to Word.
const MISSING_FONT: &str = "Calibri";
const MISSING_FONT_CS: &str = "Arial";
const MISSING_SIZE: f32 = 12.0;
/// What a missing `w:pPrDefault` gives: 278/240 of a line and 8 points after.
const MISSING_LINES: f32 = 278.0 / 240.0;
const MISSING_AFTER: f32 = 8.0;

const OFFICE_DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

/// Give `doc`, read from the package `bytes`, the defaults Word gives the halves its styles do not have.
pub(crate) fn settle(bytes: &[u8], doc: &mut Document) {
    match styles_xml(bytes) {
        Some(text) => {
            // Styles that do not parse are the shared reader's error to report: nothing changes here.
            let Ok(root) = craft_xml::parse(text.as_bytes()) else { return };
            fill(doc, root.child(Local("docDefaults")));
        }
        None => leave_plain(doc),
    }
}

/// [`settle`] for the Flat OPC file `text`.
pub(crate) fn settle_flat(text: &str, doc: &mut Document) {
    if !text.contains("<pkg:package") {
        return;
    }
    match flat_part(text, "word/styles.xml").map(|xml| craft_xml::parse(xml.as_bytes())) {
        Some(Ok(root)) => fill(doc, root.child(Local("docDefaults"))),
        Some(Err(_)) => {}
        None if !text.contains("/relationships/styles") => leave_plain(doc),
        None => {}
    }
}

/// Give a document without a styles part the styles of one whose part is there and says nothing, Word's defaults with them (the
/// shared reader gives it the styles of a new document).
fn leave_plain(doc: &mut Document) {
    if let Some(plain) = said_nothing() {
        doc.styles = plain.styles;
    }
}

/// Set the halves of the defaults that `defaults` (the file's `w:docDefaults`, when it has one, whatever its prefix) does not give.
fn fill(doc: &mut Document, defaults: Option<&El>) {
    let has = |name: &str| defaults.is_some_and(|d| d.child(Local(name)).is_some());
    let styles = Arc::make_mut(&mut doc.styles);
    if !has("rPrDefault") {
        styles.default_chr.font = Some(MISSING_FONT.to_string());
        styles.default_chr.font_cs = Some(MISSING_FONT_CS.to_string());
        styles.default_chr.size = Some(MISSING_SIZE);
    }
    if !has("pPrDefault") {
        styles.default_para.line_spacing = Some(LineSpacing::Multiple(MISSING_LINES));
        styles.default_para.space_after = Some(MISSING_AFTER);
        styles.default_para_present = true;
    }
}

/// The XML of the styles part of the package `bytes`, found as the shared reader finds it: the part that the main part's
/// relationship names, or `word/styles.xml` of a main part at the conventional place. `None` when there is none.
fn styles_xml(bytes: &[u8]) -> Option<String> {
    let main = relations(bytes, "").into_iter().find(|(kind, _)| kind == OFFICE_DOC).map(|(_, target)| target);
    let main = main.unwrap_or_else(|| "word/document.xml".to_string());
    let named = relations(bytes, &main).into_iter().find(|(kind, _)| kind == STYLES).and_then(|(_, target)| part_text(bytes, &target));
    named.or_else(|| if main.eq_ignore_ascii_case("word/document.xml") { part_text(bytes, "word/styles.xml") } else { None })
}

/// The internal relationships of the part `part` (`""` for the package): their types and targets, the targets resolved against the
/// part's folder.
fn relations(bytes: &[u8], part: &str) -> Vec<(String, String)> {
    let (dir, file) = match part.rfind('/') {
        Some(i) => (&part[..=i], &part[i + 1..]),
        None => ("", part),
    };
    let rels = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}_rels/{file}.rels") };
    let Some(text) = part_text(bytes, &rels) else { return Vec::new() };
    let Ok(root) = craft_xml::parse(text.as_bytes()) else { return Vec::new() };
    root.elements()
        .filter(|r| r.local() == "Relationship" && !r.attr("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External")))
        .filter_map(|r| Some((r.attr("Type")?.to_string(), resolve(dir, r.attr("Target")?))))
        .collect()
}

fn resolve(dir: &str, target: &str) -> String {
    match target.strip_prefix('/') {
        Some(absolute) => absolute.to_string(),
        None => format!("{dir}{target}"),
    }
}

/// A document of a file whose styles part is there and says nothing.
fn said_nothing() -> Option<Document> {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let mut package = craft_zip::Writer::new();
    for (name, xml) in [
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}"><w:body><w:p/></w:body></w:document>"#)),
        ("word/styles.xml", format!(r#"<w:styles xmlns:w="{W}"/>"#)),
    ] {
        package.add(name, xml.as_bytes(), craft_zip::Compression::Stored).ok()?;
    }
    crate::read(&package.finish().ok()?).ok()
}
