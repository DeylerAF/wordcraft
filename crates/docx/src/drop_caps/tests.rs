use wordcraft_doc::{Block, CharProps, PartKind, para_block};

use super::*;

fn paragraph(text: &str, lines: u8) -> Paragraph {
    let mut p = Paragraph::with_text(text, CharProps { size: Some(12.0), italic: Some(true), ..Default::default() });
    p.props.drop_cap = Some(lines);
    p
}

fn document(paragraphs: impl IntoIterator<Item = Paragraph>) -> Document {
    let mut doc = Document::default();
    doc.body = paragraphs.into_iter().map(para_block).collect();
    doc
}

fn markup(bytes: &[u8], part: &str) -> El {
    let text = crate::vectors::Package::open(bytes).unwrap().text(part).unwrap();
    assert!(!text.chars().any(|c| u32::from(c) >= FIRST), "{text}");
    craft_xml::parse(text.as_bytes()).unwrap()
}

/// The paragraphs of a document's body.
fn body(doc: &Document) -> Vec<Paragraph> {
    doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.clone()) } else { None }).collect()
}

/// How the letters of a paragraph look.
fn letters(p: &El) -> &El {
    p.find("w:r").and_then(|run| run.child("w:rPr")).unwrap()
}

fn half_points(look: &El, name: &str) -> f32 {
    look.child(name).and_then(|e| e.attr("w:val")).map_or(0.0, |v| v.parse::<f32>().unwrap() / 2.0)
}

#[test]
fn a_drop_cap_is_as_large_in_the_file_as_it_is_to_be_shown() {
    let doc = document([paragraph("Once upon a time", 3), paragraph("Then", 2)]);
    let bytes = crate::write(&doc).unwrap();
    let root = markup(&bytes, "word/document.xml");
    let framed: Vec<&El> = root.find_all("w:p").filter(|p| p.find("w:framePr").is_some()).collect();
    assert_eq!(framed.iter().map(|p| p.find("w:t").unwrap().text().into_owned()).collect::<Vec<_>>(), ["O", "T"]);
    for p in &framed {
        let look = p.child("w:pPr").unwrap();
        let spacing = look.child("w:spacing").unwrap();
        assert_eq!((spacing.attr("w:lineRule"), spacing.attr("w:after")), (Some("exact"), Some("0")));
        let names: Vec<&str> = look.elements().map(|e| e.name.as_str()).collect();
        let place = |name: &str| names.iter().position(|n| *n == name).unwrap();
        assert!(place("w:keepNext") < place("w:framePr") && place("w:spacing") < place("w:textAlignment"), "{names:?}");
        // The letter fills its line, and stands on the last of those beside it.
        let (letter, line) = (letters(p), spacing.attr("w:line").unwrap().parse::<f32>().unwrap() / 20.0);
        assert!(half_points(letter, "w:sz") > line && half_points(letter, "w:position") <= 0.0);
        assert!(letter.child("w:i").is_some());
    }

    // It's one of the letters of its text again.
    let back = crate::read(&bytes).unwrap();
    for (p, text) in body(&back).iter().zip(["Once upon a time", "Then"]) {
        assert_eq!((p.text.as_str(), p.runs.len(), p.props_at(0).size), (text, 1, Some(12.0)));
        assert_eq!(p.props.drop_cap_letter.map(|own| own.letters), Some(1));
        assert_eq!(p.props.line_spacing, None);
    }
    let again = markup(&crate::write(&back).unwrap(), "word/document.xml");
    let sizes = |root: &El| root.find_all("w:sz").map(|e| e.attr("w:val").unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(sizes(&again), sizes(&root));
}

/// A quotation mark before the letter, each a run of its own, as Word has them.
#[test]
fn the_letters_of_another_program_keep_their_size() {
    let mut doc = document([paragraph("\u{201c}Once,\u{201d} it began", 4)]);
    let own = DropCapLetter { letters: 2, size: 61.5, line: 52.0, raise: -7.5 };
    if let Ok(p) = doc.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path::top(0)) {
        p.props.drop_cap_letter = Some(own);
        p.props.drop_cap_font = Some("Georgia".into());
    }
    let bytes = crate::write(&doc).unwrap();
    let root = markup(&bytes, "word/document.xml");
    let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
    assert_eq!(p.find("w:t").unwrap().text(), "\u{201c}O");
    assert_eq!(p.find("w:spacing").and_then(|e| e.attr("w:line")), Some("1040"));
    let back = body(&crate::read(&bytes).unwrap()).remove(0);
    assert_eq!(back.text, "\u{201c}Once,\u{201d} it began");
    // (The height of the line is that of the lines beside it: the layout knows it.)
    assert_eq!(back.props.drop_cap_letter, Some(DropCapLetter { line: 0.0, ..own }));
    assert_eq!((back.props.drop_cap, back.props.drop_cap_font.as_deref()), (Some(4), Some("Georgia")));
    assert_eq!(back.runs.len(), 1);
}

#[test]
fn drop_caps_are_written_in_every_part_and_as_one_file() {
    let mut doc = document([paragraph("Body text", 2)]);
    let header = doc.add_part(PartKind::Header, vec![para_block(paragraph("Header text", 2))]);
    doc.last_section.headers.default = Some(header);
    let bytes = crate::write(&doc).unwrap();
    let names = crate::vectors::Package::open(&bytes).unwrap().names;
    let header = names.iter().find(|n| n.starts_with("word/header")).unwrap();
    for (part, letter) in [("word/document.xml", "B"), (header.as_str(), "H")] {
        let root = markup(&bytes, part);
        let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
        assert_eq!((p.find("w:t").unwrap().text().as_ref(), half_points(letters(p), "w:sz") > 12.0), (letter, true));
    }
    let flat = String::from_utf8(crate::write_flat(&doc).unwrap()).unwrap();
    assert!(!flat.chars().any(|c| u32::from(c) >= FIRST));
    assert_eq!(flat.matches("w:lineRule=\"exact\"").count(), 2);
}

#[test]
fn a_paragraph_that_is_only_a_letter_has_none() {
    let bytes = crate::write(&document([paragraph("O", 3)])).unwrap();
    assert!(markup(&bytes, "word/document.xml").find("w:framePr").is_none());
}

#[test]
fn a_frame_that_is_no_drop_cap_is_not_marked() {
    // `dropCap="none"` is a plain frame: the reader joins no drop cap to it, so nothing may take
    // the count's mark out of the text later. A `drop` frame of the same text is marked.
    let frame = r#"<w:p><w:pPr><w:framePr w:dropCap="none" w:lines="2" w:wrap="around"/></w:pPr><w:r><w:t>Hello</w:t></w:r></w:p>"#;
    assert_eq!(super::mark_letters(frame), None);
    let drop = frame.replace("none", "drop");
    assert!(super::mark_letters(&drop).is_some());
}
