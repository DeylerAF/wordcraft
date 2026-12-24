use super::*;
use craft_zip::{Compression, Writer};
use std::sync::Arc;

const NS: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#
);

/// A theme whose format scheme has a gradient, a thin line and a picture fill, and an object default.
const THEME: &str = concat!(
    r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" name="Crafted">"#,
    r#"<a:themeElements><a:clrScheme name="Crafted"><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="2E75B6"/></a:accent1></a:clrScheme>"#,
    r#"<a:fontScheme name="Crafted"><a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme>"#,
    r#"<a:fmtScheme name="Crafted"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#,
    r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#,
    r#"<a:blipFill rotWithShape="1"><a:blip r:embed="rId9"/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>"#,
    r#"</a:fillStyleLst><a:lnStyleLst><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln>"#,
    r#"<a:ln w="25400" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln>"#,
    r#"<a:ln w="38100" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln></a:lnStyleLst>"#,
    r#"<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>"#,
    r#"<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>"#,
    r#"</a:themeElements><a:objectDefaults><a:spDef><a:spPr/><a:bodyPr/><a:lstStyle/><a:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef></a:style></a:spDef></a:objectDefaults><a:extraClrSchemeLst/></a:theme>"#,
);

/// Two styles: `Quote` has a gallery priority and the flags Word writes for it, and no hidden flag.
const STYLES: &str = concat!(
    r#"<w:styles "#,
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
    r#"<w:docDefaults/>"#,
    r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/>"#,
    r#"<w:uiPriority w:val="29"/><w:unhideWhenUsed/><w:qFormat/><w:pPr><w:spacing w:before="200"/></w:pPr></w:style>"#,
    r#"</w:styles>"#,
);

fn package() -> Vec<u8> {
    package_with(THEME)
}

/// The package of [`package`] with `theme` as its theme part.
fn package_with(theme: &str) -> Vec<u8> {
    let mut w = Writer::new();
    let mut add = |name: &str, text: &str| w.add(name, text.as_bytes(), Compression::Deflated).unwrap();
    add(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
    );
    add(
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
    );
    add(
        "word/_rels/document.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/></Relationships>"#,
    );
    add("word/document.xml", &format!("<w:document {NS}><w:body><w:p><w:r><w:t>Text</w:t></w:r></w:p></w:body></w:document>"));
    add("word/styles.xml", STYLES);
    add("word/theme/theme1.xml", theme);
    w.finish().unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut a = Archive::open(bytes, LIMITS).unwrap();
    String::from_utf8(a.read(name, MAX_PART).unwrap().unwrap()).unwrap()
}

/// The text of the `w:style` with `id` in a styles part.
fn style_text<'a>(styles: &'a str, id: &str) -> &'a str {
    let at = styles.find(&format!(r#"w:styleId="{id}""#)).unwrap();
    let end = styles[at..].find("</w:style>").unwrap();
    &styles[at..at + end]
}

#[test]
fn style_flags_the_writer_drops_come_back() {
    let doc = crate::read(&package()).unwrap();
    let written = crate::write(&doc).unwrap();
    let styles = part(&written, "word/styles.xml");
    let quote = style_text(&styles, "Quote");
    assert!(quote.contains(r#"<w:uiPriority w:val="29"/><w:unhideWhenUsed/><w:qFormat/>"#), "{quote}");
}

#[test]
fn a_changed_flag_is_written_as_the_model_has_it() {
    let mut doc = crate::read(&package()).unwrap();
    let sheet = Arc::make_mut(&mut doc.styles);
    sheet.styles.iter_mut().find(|s| s.id == "Quote").unwrap().quick = false;
    let written = crate::write(&doc).unwrap();
    let styles = part(&written, "word/styles.xml");
    let quote = style_text(&styles, "Quote");
    assert!(!quote.contains("qFormat"), "{quote}");
    assert!(quote.contains("unhideWhenUsed/>"), "the unchanged flag is still the file's: {quote}");
}

#[test]
fn format_scheme_is_written_back_with_its_picture_fill_as_a_colour() {
    let doc = crate::read(&package()).unwrap();
    let written = crate::write(&doc).unwrap();
    let theme = part(&written, "word/theme/theme1.xml");
    assert!(theme.contains(r#"w="9525""#), "the file's line width is kept");
    assert!(theme.contains("gradFill"), "the gradient is kept");
    assert!(theme.contains("<a:spDef>"), "the object defaults are kept");
    assert!(!theme.contains("blipFill"), "a picture fill is saved as a colour fill");
    assert!(!theme.contains("rId9"), "no relationship is left pointing nowhere");
}

#[test]
fn another_theme_gives_the_writers_scheme() {
    let mut doc = crate::read(&package()).unwrap();
    doc.settings.theme_name = "Other".into();
    let written = crate::write(&doc).unwrap();
    let theme = part(&written, "word/theme/theme1.xml");
    assert!(!theme.contains("gradFill"), "the effects of the old theme are dropped");
    assert!(!theme.contains("<a:spDef>"));
}

#[test]
fn template_keeps_the_same() {
    let doc = crate::read(&package()).unwrap();
    let written = crate::write_as(&doc, crate::Flavor::Template).unwrap();
    let theme = part(&written, "word/theme/theme1.xml");
    assert!(theme.contains("gradFill"), "the gradient is kept in a template");
    let styles = part(&written, "word/styles.xml");
    assert!(style_text(&styles, "Quote").contains("unhideWhenUsed/>"));
}

#[test]
fn flat_package_keeps_the_same() {
    let doc = crate::read(&package()).unwrap();
    let flat = String::from_utf8(crate::write_flat(&doc).unwrap()).unwrap();
    assert!(flat.contains("gradFill"));
    assert!(flat.contains("unhideWhenUsed/>"));
    assert!(!flat.contains("blipFill"));
}

#[test]
fn a_greater_than_sign_in_the_scheme_name_keeps_the_scheme_whole() {
    // `>` is legal unescaped inside an attribute value: the declarations go after the value.
    let theme = THEME.replace(r#"<a:fmtScheme name="Crafted">"#, r#"<a:fmtScheme name="Cr > afted">"#);
    let doc = crate::read(&package_with(&theme)).unwrap();
    let written = crate::write(&doc).unwrap();
    let text = part(&written, "word/theme/theme1.xml");
    assert!(text.contains(r#"<a:fmtScheme name="Cr > afted" xmlns:r="#), "{text}");
    assert!(text.contains("gradFill"), "the scheme is kept: {text}");
}

#[test]
fn a_default_namespace_theme_keeps_its_scheme_in_drawingml() {
    // The same theme with DrawingML as the default namespace and no `a:` prefix.
    let theme = THEME
        .replace(
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
            r#"<theme xmlns="http://schemas.openxmlformats.org/drawingml/2006/main""#,
        )
        .replace("a:", "");
    let doc = crate::read(&package_with(&theme)).unwrap();
    let written = crate::write(&doc).unwrap();
    let text = part(&written, "word/theme/theme1.xml");
    assert!(text.contains(r#"<fmtScheme name="Crafted" xmlns="http://schemas.openxmlformats.org/drawingml/2006/main""#), "{text}");
    assert!(text.contains("gradFill"), "the scheme is kept: {text}");
}

#[test]
fn a_copied_theme_takes_the_scheme_its_name_has() {
    let src = crate::read(&package()).unwrap();
    let mut to = Document::new();
    to.settings.theme_name = src.settings.theme_name.clone();
    copy_format_scheme(&mut to, &src);
    let copied = part(&crate::write(&to).unwrap(), "word/theme/theme1.xml");
    assert!(copied.contains("gradFill"), "the copy keeps the file's scheme: {copied}");

    // A copy from a document with no kept scheme drops the one `to` had.
    copy_format_scheme(&mut to, &Document::new());
    let dropped = part(&crate::write(&to).unwrap(), "word/theme/theme1.xml");
    assert!(!dropped.contains("gradFill"), "{dropped}");

    // Another theme name gives the writer's scheme.
    copy_format_scheme(&mut to, &src);
    to.settings.theme_name = "Other".into();
    let other = part(&crate::write(&to).unwrap(), "word/theme/theme1.xml");
    assert!(!other.contains("gradFill"), "{other}");
}
