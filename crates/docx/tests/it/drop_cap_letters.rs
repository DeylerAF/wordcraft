//! A drop cap whose letters have no size of their own: in a frame (`w:framePr/@w:dropCap`, ECMA-376
//! Part 1 §17.3.1.11) they are as many as the frame holds, whatever size they say.

use wordcraft_doc::{Block, Paragraph};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// A package whose first paragraph is a drop cap of two lines with `runs` in it, followed by `text`.
fn package(runs: &str, text: &str) -> Vec<u8> {
    let body = format!(
        r#"<w:p><w:pPr><w:framePr w:dropCap="margin" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/><w:spacing w:after="0" w:line="560" w:lineRule="exact"/></w:pPr>{runs}</w:p><w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    );
    let mut zip = craft_zip::Writer::new();
    zip.add(
        "word/document.xml",
        format!(r#"<w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#).as_bytes(),
        craft_zip::Compression::Deflated,
    )
    .unwrap();
    zip.finish().unwrap()
}

fn paragraphs(doc: &wordcraft_doc::Document) -> Vec<Paragraph> {
    doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.clone()) } else { None }).collect()
}

#[test]
fn letters_without_a_size_are_all_of_the_frame() {
    let bytes = package(r#"<w:r><w:t xml:space="preserve">&#8220;A</w:t></w:r>"#, "lpha text after the drop cap.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "\u{201c}Alpha text after the drop cap.");
    assert_eq!(p.props.drop_cap, Some(2));
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
    assert_eq!(doc.drop_cap_letter(&p).map(|(len, _)| len), Some("\u{201c}A".len()));
    assert_eq!(p.runs.len(), 1, "the letters are the text's own runs again");
}

#[test]
fn letters_of_several_runs_and_sizes_are_all_of_the_frame() {
    let runs = r#"<w:r><w:rPr><w:sz w:val="115"/></w:rPr><w:t>&#8220;</w:t></w:r><w:r><w:t>Th</w:t></w:r>"#;
    let bytes = package(runs, "e rest of the paragraph.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "\u{201c}The rest of the paragraph.");
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(3), "{:?}", p.props);
}

/// The paragraphs of a written package's body, as markup.
fn document_xml(bytes: &[u8]) -> String {
    let mut zip = craft_zip::Archive::open(bytes, craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    String::from_utf8(zip.read("word/document.xml", 16 << 20).unwrap().unwrap()).unwrap()
}

#[test]
fn a_frame_of_letters_without_a_size_is_written_as_the_frame_it_was_and_stays_so() {
    let bytes = package(r#"<w:r><w:t xml:space="preserve">&#8220;A</w:t></w:r>"#, "lpha text after the drop cap.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let saved = wordcraft_docx::write(&doc).unwrap();
    let xml = document_xml(&saved);
    let frame = xml.split("<w:framePr").nth(1).unwrap();
    assert!(frame.contains("w:dropCap=\"margin\"") && frame.contains("w:lines=\"2\""), "{frame}");
    assert!(xml.contains("<w:t>\u{201c}A</w:t>") || xml.contains("<w:t xml:space=\"preserve\">\u{201c}A</w:t>"), "{xml}");
    let back = wordcraft_docx::read(&saved).unwrap();
    let p = paragraphs(&back).remove(0);
    assert_eq!((p.text.as_str(), p.props.drop_cap_letter.as_ref().map(|own| own.letters)), ("\u{201c}Alpha text after the drop cap.", Some(2)));
    // A second save changes nothing more.
    assert_eq!(document_xml(&wordcraft_docx::write(&back).unwrap()), xml);
}

#[test]
fn a_letter_with_a_combining_mark_is_two_letters() {
    // "A" and a combining acute accent, then a letter that is not a drop cap of its own.
    let bytes = package(r#"<w:r><w:t xml:space="preserve">A&#769;</w:t></w:r>"#, "lpha text after the drop cap.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "A\u{301}lpha text after the drop cap.");
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
    assert_eq!(doc.drop_cap_letter(&p).map(|(len, _)| len), Some("A\u{301}".len()));
}
