use super::*;
use wordcraft_doc::para::{Float, InlineObject};
use wordcraft_doc::picfx::PicFx;
use wordcraft_doc::{Blocks, CharProps, Document, Paragraph, PartKind, para_block};

/// A PNG of one pixel; only its bytes matter here.
fn png(red: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0".to_vec();
    bytes.push(red);
    bytes
}

fn svg(color: &str) -> Arc<Vec<u8>> {
    Arc::new(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><circle cx="4" cy="4" r="4" fill="{color}"/></svg>"#).into_bytes())
}

fn picture(media: &str, fx: PicFx) -> InlineObject {
    InlineObject::Image { media: media.into(), w: 36.0, h: 36.0, alt: String::new(), float: Float::default(), crop: [0.0; 4], fx, ole: None }
}

fn paragraph(objects: Vec<InlineObject>) -> Blocks {
    let mut p = Paragraph::default();
    for object in objects.into_iter().rev() {
        p.insert_object(0, object, &CharProps::default()).unwrap();
    }
    vec![para_block(p)]
}

/// A document with an icon in its text twice, once see-through, a photo, and the icon in its header.
fn document() -> Document {
    let mut doc = Document::default();
    let icon = doc.add_media(png(1), "png");
    let photo = doc.add_media(png(2), "png");
    let clear = PicFx { transparency: 40_000, ..Default::default() };
    doc.body = paragraph(vec![picture(&icon, PicFx::default()), picture(&photo, PicFx::default()), picture(&icon, clear)]);
    let header = doc.add_part(PartKind::Header, paragraph(vec![picture(&icon, PicFx::default())]));
    doc.last_section.headers.default = Some(header);
    doc.media.insert(key(&png(1)), svg("red"));
    doc
}

fn part(package: &[u8], name: &str) -> String {
    Package::open(package).unwrap().text(name).unwrap()
}

#[test]
fn an_icon_keeps_the_vector_graphics_it_comes_from() {
    let doc = document();
    let bytes = crate::write(&doc).unwrap();
    let names = Package::open(&bytes).unwrap().names;
    assert_eq!(names.iter().filter(|n| n.ends_with(".svg")).count(), 1, "{names:?}");
    // Each time it is drawn, and the photo doesn't take it.
    let text = part(&bytes, "word/document.xml");
    assert_eq!((text.matches("<a:blip ").count(), text.matches("svgBlip").count()), (3, 2));
    assert!(text.contains(r#"<a:alphaModFix amt="60000"/><a:extLst>"#), "{text}");
    let header = names.iter().find(|n| n.starts_with("word/header") && part(&bytes, n).contains("svgBlip"));
    assert!(header.is_some(), "{names:?}");
    assert_eq!(part(&bytes, "[Content_Types].xml").matches(r#"Extension="svg""#).count(), 1);

    let back = crate::read(&bytes).unwrap();
    assert_eq!(back.media.get(&key(&png(1))), Some(&svg("red")));
    assert_eq!(back.media.len(), 3);
    // And again, from what was read.
    assert_eq!(crate::read(&crate::write(&back).unwrap()).unwrap().media, back.media);
}

#[test]
fn a_picture_put_in_place_of_an_icon_is_shown() {
    let mut doc = document();
    let other = doc.add_media(png(3), "png");
    doc.body = paragraph(vec![picture(&other, PicFx::default())]);
    let bytes = crate::write(&doc).unwrap();
    assert!(!part(&bytes, "word/document.xml").contains("svgBlip"));
    // The header's is there still.
    assert_eq!(crate::read(&bytes).unwrap().media.values().filter(|b| b.starts_with(b"<svg")).count(), 1);
}

#[test]
fn a_document_without_vector_graphics_is_written_as_it_was() {
    let mut doc = document();
    doc.media.remove(&key(&png(1)));
    let bytes = crate::write(&doc).unwrap();
    assert!(!Package::open(&bytes).unwrap().names.iter().any(|n| n.ends_with(".svg")));
    assert!(!part(&bytes, "[Content_Types].xml").contains("svg"));
}

#[test]
fn a_target_is_found_from_the_part_that_names_it() {
    assert_eq!(resolved("word/document.xml", "media/a.svg").as_deref(), Some("word/media/a.svg"));
    assert_eq!(resolved("word/document.xml", "/word/media/a.svg").as_deref(), Some("word/media/a.svg"));
    assert_eq!(resolved("word/x/y.xml", "../media/./a.svg").as_deref(), Some("word/media/a.svg"));
    assert_eq!(resolved("word/document.xml", "../../../a.svg"), None);
    assert_eq!(resolved("word/document.xml", "https://example.org/a.svg"), None);
    assert_eq!(rels_of("word/document.xml").as_deref(), Some("word/_rels/document.xml.rels"));
    assert_eq!(rels_of("one.xml").as_deref(), Some("_rels/one.xml.rels"));
    assert_eq!(rels_of("word/_rels/document.xml"), None);
}

#[test]
fn markup_that_is_cut_short_or_has_extensions_is_left_alone() {
    let with: HashMap<&str, (String, &str)> = HashMap::from([("rId1", ("rId1svg".to_string(), "word/media/a.png"))]);
    let told = |text: &str| tell(text, &with, &mut HashSet::new());
    assert_eq!(told(r#"<a:blip r:embed="rId1"><a:lum"#), None);
    assert_eq!(told(r#"<a:blip r:embed="rId1"><a:extLst/></a:blip>"#), None);
    assert_eq!(told(r#"<a:blip r:embed="rId2"/>"#), None);
    assert_eq!(told(r#"<a:blip r:link="rId1"/>"#), None);
    let new = told(r#"<x:blip q:embed='rId1' />"#).unwrap();
    assert!(new.starts_with("<x:blip q:embed='rId1'><x:extLst>") && new.contains(r#" q:embed="rId1svg"/>"#) && new.ends_with("</x:blip>"), "{new}");
    assert!(pairs(r#"<a:blip r:embed="1"/><asvg:svgBlip r:embed="2"/><a:blip r:embed="#).is_empty());
}
