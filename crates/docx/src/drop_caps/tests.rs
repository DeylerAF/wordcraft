use craft_xml::El;
use wordcraft_doc::props::{DropCapLetter, OtherLetters, Rgb, TextColor};
use wordcraft_doc::{Block, CharProps, Document, Paragraph, PartKind, para_block};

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
    assert_eq!(restore(&text), None, "nothing is left of how they went through the shared model");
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
        assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(1));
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
    let own = DropCapLetter { letters: 2, size: 61.5, line: 52.0, raise: -7.5, others: Vec::new() };
    if let Ok(p) = doc.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path::top(0)) {
        p.props.drop_cap_letter = Some(own.clone());
        p.props.drop_cap_font = Some("Georgia".into());
    }
    let bytes = crate::write(&doc).unwrap();
    let root = markup(&bytes, "word/document.xml");
    let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
    assert_eq!(p.find("w:t").unwrap().text(), "\u{201c}O");
    assert_eq!(p.find("w:spacing").and_then(|e| e.attr("w:line")), Some("1040"));
    let back = body(&crate::read(&bytes).unwrap()).remove(0);
    assert_eq!(back.text, "\u{201c}Once,\u{201d} it began");
    assert_eq!(back.props.drop_cap_letter, Some(own));
    assert_eq!((back.props.drop_cap, back.props.drop_cap_font.as_deref()), (Some(4), Some("Georgia")));
    assert_eq!(back.runs.len(), 1);
}

/// A document of another program: a frame of `letters`, each a run with its look, and the text behind it.
fn framed(letters: &str, text: &str) -> Vec<u8> {
    let main = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let frame = r#"<w:framePr w:dropCap="drop" w:lines="3" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/><w:spacing w:after="0" w:line="842" w:lineRule="exact"/>"#;
    let body = format!("<w:p><w:pPr>{frame}</w:pPr>{letters}</w:p><w:p>{text}</w:p>");
    let mut zip = craft_zip::Writer::new();
    let document = format!(r#"<w:document xmlns:w="{main}"><w:body>{body}</w:body></w:document>"#);
    zip.add("word/document.xml", document.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    zip.finish().unwrap()
}

/// The letters of the frame in a file, each run with its half points, its raise and what else its look has.
fn looks(bytes: &[u8]) -> Vec<(String, Option<String>, Option<String>, Vec<String>)> {
    let root = markup(bytes, "word/document.xml");
    let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
    let value = |run: &El, name: &str| run.child("w:rPr").and_then(|look| look.child(name)).and_then(|e| e.attr("w:val")).map(str::to_string);
    let rest = |run: &El| -> Vec<String> {
        let of_look = run.child("w:rPr").into_iter().flat_map(|look| look.elements());
        let known = ["w:sz", "w:szCs", "w:position"];
        of_look.filter(|e| !known.contains(&e.name.as_str())).map(|e| e.attr("w:val").or(e.attr("w:ascii")).unwrap_or(&e.name).to_string()).collect()
    };
    let run = |run: &El| (run.find("w:t").unwrap().text().into_owned(), value(run, "w:sz"), value(run, "w:position"), rest(run));
    p.find_all("w:r").map(run).collect()
}

/// Letters that do not look alike: each run of the frame keeps its size, its place, its colour and its font in a copy, and
/// in a copy of the copy.
#[test]
fn letters_of_several_looks_keep_each_its_own() {
    let run = |text: &str, look: &str| format!("<w:r><w:rPr>{look}</w:rPr><w:t>{text}</w:t></w:r>");
    let font = |name: &str| format!(r#"<w:rFonts w:ascii="{name}" w:hAnsi="{name}"/>"#);
    let (large, small, red) = (r#"<w:sz w:val="115"/>"#, r#"<w:sz w:val="40"/>"#, r#"<w:color w:val="C00000"/>"#);
    let quote = "\u{201c}";
    let look = |text: &str, size: Option<&str>, raise: Option<&str>, rest: &[&str]| {
        (text.to_string(), size.map(str::to_string), raise.map(str::to_string), rest.iter().map(|r| r.to_string()).collect::<Vec<_>>())
    };
    let cases = [
        (run(quote, large) + &run("A", small), vec![look(quote, Some("115"), None, &[]), look("A", Some("40"), None, &[])]),
        (run(quote, small) + &run("A", large), vec![look(quote, Some("40"), None, &[]), look("A", Some("115"), None, &[])]),
        (run(quote, "") + &run("A", large), vec![look(quote, None, None, &[]), look("A", Some("115"), None, &[])]),
        (run(quote, large) + &run("A", ""), vec![look(quote, Some("115"), None, &[]), look("A", None, None, &[])]),
        (
            run(quote, &format!("{red}{large}")) + &run("A", large),
            vec![look(quote, Some("115"), None, &["C00000"]), look("A", Some("115"), None, &[])],
        ),
        (run(quote, &format!("<w:b/>{large}")) + &run("A", large), vec![look(quote, Some("115"), None, &["w:b"]), look("A", Some("115"), None, &[])]),
        (
            run(quote, &format!("{}{large}", font("Arial"))) + &run("A", &format!("{}{large}", font("Courier New"))),
            vec![look(quote, Some("115"), None, &["Arial"]), look("A", Some("115"), None, &["Courier New"])],
        ),
        (
            run(quote, &format!(r#"<w:position w:val="20"/>{small}"#)) + &run("A", &format!(r#"<w:position w:val="-6"/>{large}"#)) + &run("l", small),
            vec![look(quote, Some("40"), Some("20"), &[]), look("A", Some("115"), Some("-6"), &[]), look("l", Some("40"), None, &[])],
        ),
    ];
    let text = r#"<w:r><w:t xml:space="preserve">lpha text after the drop cap</w:t></w:r>"#;
    for (letters, expected) in cases {
        let doc = crate::read(&framed(&letters, text)).unwrap();
        let own = body(&doc).remove(0);
        assert!(own.text.starts_with('\u{201c}') && own.text.ends_with("lpha text after the drop cap"), "{letters}: {:?}", own.text);
        assert!(own.runs.iter().all(|run| run.props.size.is_none() && run.props.position.is_none()), "{letters}: {:?}", own.runs);
        let copy = crate::write(&doc).unwrap();
        assert_eq!(looks(&copy), expected, "{letters}");
        let back = crate::read(&copy).unwrap();
        assert_eq!(body(&back).remove(0).props.drop_cap_letter, own.props.drop_cap_letter, "{letters}");
        assert_eq!(looks(&crate::write(&back).unwrap()), expected, "{letters}: the copy of the copy");
        // Nothing of them is left in the text, and nothing of the text is with them.
        let root = markup(&copy, "word/document.xml");
        let texts: Vec<String> = root.find_all("w:p").map(|p| p.find_all("w:t").map(|t| t.text().into_owned()).collect()).collect();
        assert_eq!(texts[1], "lpha text after the drop cap", "{letters}");
    }
}

/// Letters of a complex script have the size that a look has for those, alone and beside one of another size.
#[test]
fn letters_of_a_complex_script_keep_their_size() {
    let run = |text: &str, look: &str| format!("<w:r><w:rPr>{look}</w:rPr><w:t>{text}</w:t></w:r>");
    let text = run("\u{5dc}\u{5d5}\u{5dd} \u{5dc}\u{5db}\u{5dc}", "<w:rtl/>");
    let (large, small) = (r#"<w:szCs w:val="115"/><w:rtl/>"#, r#"<w:szCs w:val="60"/><w:rtl/>"#);
    let of_both = r#"<w:sz w:val="115"/><w:szCs w:val="115"/>"#;
    let cases = [
        (run("\u{5e9}", large), vec![("\u{5e9}", "115")]),
        (run("\u{5e9}", of_both), vec![("\u{5e9}", "115")]),
        (run("\u{ab}", small) + &run("\u{5e9}", large), vec![("\u{ab}", "60"), ("\u{5e9}", "115")]),
    ];
    for (letters, sizes) in cases {
        let mut bytes = framed(&letters, &text);
        for copy in ["a copy", "a copy of the copy"] {
            bytes = crate::write(&crate::read(&bytes).unwrap()).unwrap();
            let root = markup(&bytes, "word/document.xml");
            let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
            let size = |run: &El, name: &str| run.find(name).and_then(|e| e.attr("w:val")).map(str::to_string);
            let of = |run: &El| (run.find("w:t").unwrap().text().into_owned(), size(run, "w:szCs"), size(run, "w:sz"));
            let told: Vec<_> = sizes.iter().map(|(text, size)| (text.to_string(), Some(size.to_string()), Some(size.to_string()))).collect();
            assert_eq!(p.find_all("w:r").map(of).collect::<Vec<_>>(), told, "{copy} of {letters}");
        }
    }
}

/// What a look was before a tracked change is the last thing in it.
#[test]
fn the_look_of_a_letter_has_its_parts_in_their_order() {
    let change = r#"<w:rPrChange w:id="1" w:author="Someone" w:date="2026-01-01T00:00:00Z"><w:rPr/></w:rPrChange>"#;
    let letter = format!(r#"<w:r><w:rPr><w:position w:val="-10"/><w:sz w:val="115"/>{change}</w:rPr><w:t>O</w:t></w:r>"#);
    let bytes = framed(&letter, "<w:r><w:t>nce upon a time</w:t></w:r>");
    let root = markup(&crate::write(&crate::read(&bytes).unwrap()).unwrap(), "word/document.xml");
    let p = root.find_all("w:p").find(|p| p.find("w:framePr").is_some()).unwrap();
    let names: Vec<&str> = letters(p).elements().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["w:position", "w:sz", "w:szCs", "w:rPrChange"]);
}

/// Letters that are in a link are in it in their frame too.
#[test]
fn letters_in_a_link_of_their_own_keep_it() {
    let mut doc = document([paragraph("\u{201c}Alpha text", 3)]);
    let quote = "\u{201c}".len();
    let link = "https://example.com/?a=1&b=2";
    if let Ok(p) = doc.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path::top(0)) {
        let others = vec![OtherLetters { at: 0, text: "\u{201c}".into(), size: Some(20.0), raise: 0.0 }];
        p.props.drop_cap_letter = Some(DropCapLetter { letters: 2, size: 57.5, line: 42.0, raise: 0.0, others });
        p.format(quote, quote + 1, &|look| look.link = Some(link.into())).unwrap();
        p.format(0, quote, &|look| look.color = Some(TextColor::Rgb(Rgb(0xC0, 0, 0)))).unwrap();
    }
    let bytes = crate::write(&doc).unwrap();
    let root = markup(&bytes, "word/document.xml");
    let of = |p: &El, name: &str| -> String { p.find_all(name).flat_map(|e| e.find_all("w:t")).map(|t| t.text().into_owned()).collect() };
    let texts: Vec<_> = root.find_all("w:p").map(|p| (of(p, "w:r"), of(p, "w:hyperlink"))).collect();
    assert_eq!(texts, [("\u{201c}A".to_string(), "A".to_string()), ("lpha text".to_string(), String::new())]);
    let back = body(&crate::read(&bytes).unwrap()).remove(0);
    assert_eq!((back.text.as_str(), back.props_of_char(quote).link.as_deref()), ("\u{201c}Alpha text", Some(link)));
    assert_eq!(back.props_of_char(quote + 1).link, None);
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
    assert_eq!((restore(&flat), flat.matches("w:dropCap=\"drop\" w:lines=\"2\"").count()), (None, 2));
}

#[test]
fn a_paragraph_that_is_only_a_letter_has_none() {
    let bytes = crate::write(&document([paragraph("O", 3)])).unwrap();
    assert!(markup(&bytes, "word/document.xml").find("w:framePr").is_none());
}

/// A drop cap goes through the shared model as a frame that carries what it is, and comes out as it was.
#[test]
fn a_drop_cap_is_a_frame_with_a_sign_and_one_again() {
    let of = |frame: &str| format!("<w:p><w:pPr>{frame}</w:pPr><w:r><w:t>Hello</w:t></w:r></w:p>");
    let around = r#"w:wrap="around" w:vAnchor="text" w:hAnchor="text""#;
    // (In a file, with the sign, and in the file again.)
    let cases = [
        (
            format!(r#"<w:framePr w:dropCap="drop" w:lines="1" {around}/>"#),
            format!(r#"<w:framePr {around} w:vSpace="11680"/>"#),
            format!(r#"<w:framePr w:dropCap="drop" w:lines="1" {around}/>"#),
        ),
        (
            format!(r#"<w:framePr w:hSpace="180" w:lines="10" w:dropCap='margin' w:vSpace="900" {around} w:x="0" w:y="0"></w:framePr>"#),
            format!(r#"<w:framePr w:hSpace="180" {around} w:x="0" w:y="0" w:vSpace="31580"></w:framePr>"#),
            format!(r#"<w:framePr w:dropCap="margin" w:lines="10" w:hSpace="180" {around} w:vSpace="900"></w:framePr>"#),
        ),
        // A frame that doesn't say of how many lines is one of three.
        (
            r#"<w:framePr w:dropCap="drop" w:w="600" w:y="1"/>"#.into(),
            r#"<w:framePr w:hAnchor="text" w:vAnchor="margin" w:w="600" w:y="1" w:vSpace="15680"/>"#.into(),
            r#"<w:framePr w:dropCap="drop" w:lines="3" w:hAnchor="text" w:vAnchor="margin" w:w="600" w:y="1"/>"#.into(),
        ),
        (
            r#"<w:framePr dropCap="drop" lines="2"/>"#.into(),
            r#"<w:framePr w:hAnchor="text" w:vAnchor="margin" w:vSpace="13680"/>"#.into(),
            r#"<w:framePr w:dropCap="drop" w:lines="2" w:hAnchor="text" w:vAnchor="margin"/>"#.into(),
        ),
    ];
    for (file, signed, again) in cases {
        assert_eq!(mark(&of(&file)), Some(of(&signed)), "{file}");
        assert_eq!(restore(&of(&signed)), Some(of(&again)), "{file}");
    }
    // So does the one of a style; what a change of the format did away with isn't one that there is.
    let style = |frame: &str| format!(r#"<w:styles><w:style w:styleId="a"><w:pPr>{frame}</w:pPr></w:style></w:styles>"#);
    let drop = r#"<w:framePr w:dropCap="drop" w:lines="2"/>"#;
    assert_eq!(mark(&style(drop)), Some(style(r#"<w:framePr w:hAnchor="text" w:vAnchor="margin" w:vSpace="13680"/>"#)));
    assert_eq!(mark(&of(&format!("<w:pPrChange><w:pPr>{drop}</w:pPr></w:pPrChange>"))), None);
    // A frame that is no drop cap has no sign, whatever it says; its anchors are written out, and nothing else changes.
    for plain in [r#"<w:framePr w:dropCap="none" w:lines="2" w:wrap="around"/>"#, r#"<w:framePr w:wrap="around" w:vSpace="11679"/>"#] {
        let anchored = plain.replacen("<w:framePr ", r#"<w:framePr w:hAnchor="text" w:vAnchor="margin" "#, 1);
        assert_eq!((mark(&of(plain)), restore(&of(plain))), (Some(of(&anchored)), None), "{plain}");
    }
    assert_eq!(mark(&of(r#"<w:framePr w:vSpace="24000"/>"#)), Some(of(r#"<w:framePr w:hAnchor="text" w:vAnchor="margin" w:vSpace="11679"/>"#)));
    // Nothing that a file says breaks its markup.
    let quoted = mark(&of(r#"<w:framePr w:wrap='a"b' w:dropCap="drop"/>"#)).unwrap();
    assert!(craft_xml::parse(quoted.replace("w:", "").as_bytes()).is_ok(), "{quoted}");
}
