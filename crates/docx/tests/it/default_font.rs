//! The font of a file that names none. Word reads each half of `w:docDefaults` on its own: an element that is there gives Times New
//! Roman for what it leaves out (#10367), a missing `w:rPrDefault` (or no `w:docDefaults`, or no styles part) gives Calibri 12 pt, and
//! Arial for Arabic and Hebrew.
use wordcraft_doc::Document;
use wordcraft_doc::props::CharProps;

/// A package whose document, styles and font table name no font, with the given `w:docDefaults`.
fn package(doc_defaults: &str) -> Vec<u8> {
    package_of(doc_defaults, str::to_string)
}

/// [`package`] with the markup of its document, its styles and its font table changed by `markup`.
fn package_of(doc_defaults: &str, markup: impl Fn(&str) -> String) -> Vec<u8> {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable" Target="fontTable.xml"/></Relationships>"#;
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}"><w:body><w:p><w:r><w:t>Plain text</w:t></w:r></w:p></w:body></w:document>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}">{doc_defaults}<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#
    );
    let fonts = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:fonts xmlns:w="{W}"/>"#);
    let [doc, styles, fonts] = [doc, styles, fonts].map(|xml| markup(&xml));
    let mut zw = craft_zip::Writer::new();
    for (name, body) in [
        ("_rels/.rels", root),
        ("word/_rels/document.xml.rels", rels),
        ("word/document.xml", doc.as_str()),
        ("word/styles.xml", styles.as_str()),
        ("word/fontTable.xml", fonts.as_str()),
    ] {
        zw.add(name, body.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    }
    zw.finish().unwrap()
}

/// The font of the first run of the first paragraph, as layout and the font box see it.
fn first_run_font(d: &Document) -> (String, String) {
    let p = d.body.iter().find_map(|b| b.as_para()).expect("a paragraph");
    let run = p.runs.first().map(|r| r.props.clone()).unwrap_or_default();
    let c = d.styles.resolve_char(p.props.style.as_deref(), &run);
    (c.font, c.font_cs)
}

#[test]
fn an_empty_rpr_default_opens_in_times_new_roman() {
    // The element is there, so what it leaves out is Times New Roman, as Word shows it.
    let tnr = "Times New Roman".to_string();
    for defaults in [
        "<w:docDefaults><w:rPrDefault/></w:docDefaults>",
        "<w:docDefaults><w:rPrDefault><w:rPr/></w:rPrDefault><w:pPrDefault><w:pPr/></w:pPrDefault></w:docDefaults>",
    ] {
        let d = wordcraft_docx::read(&package(defaults)).unwrap();
        assert_eq!(first_run_font(&d), (tnr.clone(), tnr.clone()), "{defaults}");
        // Saving and reopening keeps it.
        let again = wordcraft_docx::read(&wordcraft_docx::write(&d).unwrap()).unwrap();
        assert_eq!(first_run_font(&again), (tnr.clone(), tnr.clone()), "{defaults} after a save");
    }
}

#[test]
fn a_missing_rpr_default_opens_in_calibri() {
    // Word shows a file whose `w:docDefaults` has no `w:rPrDefault` (or has no `w:docDefaults`) in Calibri, and keeps that after a save.
    let fonts = ("Calibri".to_string(), "Arial".to_string());
    for defaults in ["<w:docDefaults/>", "<w:docDefaults><w:pPrDefault/></w:docDefaults>"] {
        let d = wordcraft_docx::read(&package(defaults)).unwrap();
        assert_eq!(first_run_font(&d), fonts, "{defaults}");
        let again = wordcraft_docx::read(&wordcraft_docx::write(&d).unwrap()).unwrap();
        assert_eq!(first_run_font(&again), fonts, "{defaults} after a save");
    }
}

#[test]
fn a_new_document_keeps_its_own_default_font() {
    let d = Document::new();
    let new_font = d.styles.resolve_char(None, &CharProps::default()).font;
    let opened = wordcraft_docx::read(&package("<w:docDefaults/>")).unwrap();
    assert_ne!(new_font, first_run_font(&opened).0, "a new document is not drawn in the fallback for files that name no font");
}

/// The defaults of a file are its own whatever prefix its markup has, also with none.
#[test]
fn defaults_with_another_prefix_or_none_are_the_files_own() {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let says = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Georgia" w:hAnsi="Georgia"/><w:sz w:val="26"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="60"/></w:pPr></w:pPrDefault></w:docDefaults>"#;
    let half = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="26"/></w:rPr></w:rPrDefault></w:docDefaults>"#;
    for (defaults, font, after) in [(says, "Georgia", 3.0), (half, "Times New Roman", 8.0)] {
        for (tags, attributes, declared) in [("w:", "w:", ""), ("x:", "x:", ""), ("", "x:", r#"xmlns="W" "#)] {
            let markup = |xml: &str| {
                let xml = xml.replace("</w:", &format!("</{tags}")).replace("<w:", &format!("<{tags}"));
                let xml = xml.replace(" w:", &format!(" {attributes}"));
                xml.replace(&format!("xmlns:w=\"{W}\""), &format!("{}xmlns:{}=\"{W}\"", declared.replace('W', W), attributes.trim_end_matches(':')))
            };
            let d = wordcraft_docx::read(&package_of(defaults, markup)).unwrap();
            let look = |d: &Document| (first_run_font(d).0, d.styles.default_chr.size, d.styles.default_para.space_after);
            assert_eq!(look(&d), (font.to_string(), Some(13.0), Some(after)), "{tags:?} {defaults}");
            let again = wordcraft_docx::read(&wordcraft_docx::write(&d).unwrap()).unwrap();
            assert_eq!(look(&again), look(&d), "{tags:?} {defaults} after a save");
        }
    }
}
