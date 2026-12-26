//! The document default font size (`w:docDefaults/w:rPrDefault/w:rPr/w:sz`) across a save and
//! reopen. An unset default is resolved as `DEFAULT_FONT_SIZE`; the writer must say so, because
//! the reader reads an omitted size as 10 pt.
use std::sync::Arc;
use wordcraft_doc::Document;
use wordcraft_doc::props::{CharProps, DEFAULT_FONT_SIZE, LineSpacing};
fn resolved(d: &Document) -> f32 {
    d.styles.resolve_char(None, &CharProps::default()).size
}
fn styles_xml(bytes: &[u8]) -> String {
    let mut archive = craft_zip::Archive::open(bytes, craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();

    String::from_utf8(archive.read("word/styles.xml", 16 << 20).unwrap().unwrap()).unwrap()
}
fn defaults(xml: &str) -> &str {
    xml.split("<w:docDefaults>").nth(1).unwrap().split("</w:docDefaults>").next().unwrap()
}
#[test]
fn an_unset_default_size_keeps_its_effective_size_across_save_and_reopen() {
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).default_chr.size = None;
    assert_eq!(resolved(&d), DEFAULT_FONT_SIZE);
    let bytes = wordcraft_docx::write(&d).unwrap();
    assert!(defaults(&styles_xml(&bytes)).contains(r#"<w:sz w:val="22"/>"#));
    let reopened = wordcraft_docx::read(&bytes).unwrap();
    assert_eq!(resolved(&reopened), DEFAULT_FONT_SIZE);
    // Saving again changes nothing further.
    let again = wordcraft_docx::read(&wordcraft_docx::write(&reopened).unwrap()).unwrap();
    assert_eq!(resolved(&again), DEFAULT_FONT_SIZE);
}
#[test]
fn an_explicit_default_size_is_written_as_it_is() {
    for size in [8.0, 10.0, 11.0, 12.5, 18.0] {
        let mut d = Document::new();
        Arc::make_mut(&mut d.styles).default_chr.size = Some(size);
        let bytes = wordcraft_docx::write(&d).unwrap();
        assert_eq!(resolved(&wordcraft_docx::read(&bytes).unwrap()), size);
    }
}
#[test]
fn a_file_that_omits_the_default_size_is_still_read_as_ten_points() {
    // The reader is unchanged: only what WordCraft writes differs. A package without a size
    // anywhere keeps its established reading.
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p></w:body></w:document>"#;
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr/></w:rPrDefault></w:docDefaults></w:styles>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let mut zw = craft_zip::Writer::new();
    for (name, body) in [("_rels/.rels", root), ("word/document.xml", doc), ("word/_rels/document.xml.rels", rels), ("word/styles.xml", styles)] {
        zw.add(name, body.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    }
    let d = wordcraft_docx::read(&zw.finish().unwrap()).unwrap();
    assert_eq!(d.styles.default_chr.size, Some(10.0));
}
#[test]
fn an_unset_default_size_does_not_take_a_styles_size() {
    // The written default is the resolver's own fallback, not what the Normal style resolves to,
    // so a style that sets a size keeps it and one that does not still falls back to the default.
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).default_chr.size = None;
    if let Some(normal) = Arc::make_mut(&mut d.styles).get_mut("Normal") {
        normal.chr.size = Some(14.0);
    }
    let reopened = wordcraft_docx::read(&wordcraft_docx::write(&d).unwrap()).unwrap();
    assert_eq!(reopened.styles.default_chr.size, Some(DEFAULT_FONT_SIZE));
    assert_eq!(resolved(&reopened), resolved(&d));
}

/// Word shows a file without a styles part, or with no `w:rPrDefault` or `w:pPrDefault`, as Calibri 12 points with 278/240 of a line
/// and 8 points after each paragraph. The model holds those values, so a save writes them and the file looks the same after it.
#[test]
fn a_file_without_styles_is_read_as_one_whose_styles_say_nothing() {
    let doc = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p></w:body></w:document>"#;
    let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults/></w:styles>"#;
    let rels = |target: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="{target}"/></Relationships>"#
        )
    };
    let package = |parts: &[(&str, &str)]| {
        let mut zw = craft_zip::Writer::new();
        zw.add("word/document.xml", doc.as_bytes(), craft_zip::Compression::Deflated).unwrap();
        for (name, body) in parts {
            zw.add(name, body.as_bytes(), craft_zip::Compression::Deflated).unwrap();
        }
        zw.finish().unwrap()
    };
    let word_look = |d: &Document| {
        let line = match d.styles.default_para.line_spacing {
            Some(LineSpacing::Multiple(m)) => m,
            _ => 0.0,
        };
        (d.styles.default_chr.size, d.styles.default_chr.font.clone(), d.styles.default_para.space_after, (line * 240.0).round())
    };
    let calibri = (Some(12.0), Some("Calibri".to_string()), Some(8.0), 278.0);
    let said_nothing = wordcraft_docx::read(&package(&[("word/_rels/document.xml.rels", &rels("styles.xml")), ("word/styles.xml", styles)])).unwrap();
    let none = wordcraft_docx::read(&package(&[])).unwrap();
    assert_eq!(none.styles, said_nothing.styles);
    assert_eq!(word_look(&none), calibri);
    let again = wordcraft_docx::read(&wordcraft_docx::write(&none).unwrap()).unwrap();
    assert_eq!(word_look(&again), calibri);
    // A file whose `w:rPrDefault` and `w:pPrDefault` are there and empty keeps the reading of the empty elements: Times New Roman
    // of 10 points, single spacing with no space after.
    let empty = styles.replace("<w:docDefaults/>", "<w:docDefaults><w:rPrDefault/><w:pPrDefault/></w:docDefaults>");
    let empty = wordcraft_docx::read(&package(&[("word/_rels/document.xml.rels", &rels("styles.xml")), ("word/styles.xml", &empty)])).unwrap();
    assert_eq!((empty.styles.default_chr.size, empty.styles.default_chr.font.clone()), (Some(10.0), None));
    assert_eq!((empty.styles.default_para.space_after, empty.styles.default_para.line_spacing), (None, None));
    // Styles under another name are its styles.
    let sized =
        styles.replace("<w:docDefaults/>", r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="30"/></w:rPr></w:rPrDefault></w:docDefaults>"#);
    let elsewhere = package(&[("word/_rels/document.xml.rels", &rels("looks.xml")), ("word/looks.xml", &sized)]);
    assert_eq!(wordcraft_docx::read(&elsewhere).unwrap().styles.default_chr.size, Some(15.0));
    // A Flat OPC file is read alike.
    let flat = format!(
        r#"<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage"><pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml"><pkg:xmlData><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships></pkg:xmlData></pkg:part><pkg:part pkg:name="/word/document.xml" pkg:contentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"><pkg:xmlData>{doc}</pkg:xmlData></pkg:part></pkg:package>"#
    );
    assert_eq!(wordcraft_docx::read_xml(flat.as_bytes()).unwrap().styles, said_nothing.styles);
}
