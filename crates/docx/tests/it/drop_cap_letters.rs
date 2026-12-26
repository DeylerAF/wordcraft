//! Drop caps, whose letters are in a frame of their own in a file (`w:framePr/@w:dropCap`, ECMA-376 Part 1 §17.3.1.11): they are as
//! many as the frame holds, and put to the text behind them where Word draws them beside it as large as they are here.

use wordcraft_doc::{Block, Paragraph};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// A package whose first paragraph is a drop cap of two lines with `runs` in it, followed by `text`. Word draws a drop cap in the
/// margin only from the page's edge (`hAnchor="page"`): from the text's it is drawn inside the text, and then it stays a frame.
fn package(runs: &str, text: &str) -> Vec<u8> {
    package_in_line(r#" w:line="560" w:lineRule="exact""#, runs, text)
}

/// [`package`] with this line in the frame.
fn package_in_line(line: &str, runs: &str, text: &str) -> Vec<u8> {
    package_of(&format!(
        r#"<w:p><w:pPr><w:framePr w:dropCap="margin" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="page"/><w:spacing w:after="0"{line}/></w:pPr>{runs}</w:p><w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    ))
}

/// A package with this body.
fn package_of(body: &str) -> Vec<u8> {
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

/// The letters with the size that a file gives them.
const LARGE: &str = r#"<w:rPr><w:sz w:val="115"/></w:rPr>"#;

#[test]
fn letters_are_all_of_the_frame() {
    // (As large as the text, so that nothing but the frame tells them.)
    let bytes = package(r#"<w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t xml:space="preserve">&#8220;A</w:t></w:r>"#, "lpha text after the drop cap.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "\u{201c}Alpha text after the drop cap.");
    assert_eq!(p.props.drop_cap, Some(2));
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
    assert_eq!(doc.drop_cap_letter(&p).map(|(len, _)| len), Some("\u{201c}A".len()));
    assert_eq!(p.runs.len(), 1, "the letters are the text's own runs again");
}

/// Word draws letters that say no size as large as the text, and makes a frame without an exact line as high as its letters: they
/// are no letters as high as the lines beside them, so they stay in their frame, and a copy has it as it was.
#[test]
fn letters_without_a_size_or_an_exact_line_stay_in_their_frame() {
    let exact = r#" w:line="560" w:lineRule="exact""#;
    for (line, look, size) in [(exact, "", None), ("", LARGE, Some(57.5)), (r#" w:line="560" w:lineRule="atLeast""#, LARGE, Some(57.5))] {
        let mut bytes = package_in_line(line, &format!("<w:r>{look}<w:t>A</w:t></w:r>"), "lpha text after the drop cap.");
        for copy in ["the file", "its copy"] {
            let p = paragraphs(&wordcraft_docx::read(&bytes).unwrap());
            assert_eq!((p[0].text.as_str(), p[0].props_at(1).size, p[1].props.drop_cap), ("A", size, None), "{copy}");
            let cap = p[0].props.frame.as_ref().and_then(|frame| frame.cap).unwrap();
            assert_eq!((cap.lines, cap.margin), (2, true), "{copy}");
            let saved = wordcraft_docx::write(&wordcraft_docx::read(&bytes).unwrap()).unwrap();
            let xml = document_xml(&saved);
            let frame = xml.split("<w:framePr").nth(1).unwrap();
            assert!(frame.contains("w:dropCap=\"margin\"") && frame.contains("w:lines=\"2\""), "{copy}: {frame}");
            assert_eq!(xml.contains("w:lineRule=\"exact\""), size.is_none(), "{copy}: {xml}");
            bytes = saved;
        }
    }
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
fn a_frame_of_letters_is_written_as_the_frame_it_was_and_stays_so() {
    let bytes = package(&format!(r#"<w:r>{LARGE}<w:t xml:space="preserve">&#8220;A</w:t></w:r>"#), "lpha text after the drop cap.");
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
    let bytes = package(&format!(r#"<w:r>{LARGE}<w:t xml:space="preserve">A&#769;</w:t></w:r>"#), "lpha text after the drop cap.");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "A\u{301}lpha text after the drop cap.");
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
    assert_eq!(doc.drop_cap_letter(&p).map(|(len, _)| len), Some("A\u{301}".len()));
}

const FRAME: &str = r#"<w:framePr w:dropCap="drop" w:lines="3" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/><w:spacing w:after="0" w:line="842" w:lineRule="exact"/>"#;

/// A paragraph that holds a drop cap: `inside` its frame, with its letters in their size.
fn cap(inside: &str) -> String {
    let inside = inside.replace("<w:r><w:t", &format!("<w:r>{LARGE}<w:t"));
    format!("<w:p><w:pPr>{FRAME}</w:pPr>{inside}</w:p>")
}

fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

/// The body of a written package in short: each paragraph in brackets with the drop cap of its frame, what it holds in
/// order, and what its mark has.
fn outline(bytes: &[u8]) -> String {
    let root = craft_xml::parse(document_xml(bytes).as_bytes()).unwrap();
    let mut out = String::new();
    tell(root.find("w:body").unwrap(), &mut out);
    out
}

fn tell(e: &craft_xml::El, out: &mut String) {
    let of = |name: &str| e.attr(name).unwrap_or("");
    let group = |open: &str, out: &mut String| {
        out.push_str(open);
        e.elements().for_each(|inner| tell(inner, out));
        out.push(']');
    };
    match e.name.as_str() {
        "w:p" => {
            let look = e.child("w:pPr");
            let frame = look.and_then(|look| look.child("w:framePr"));
            let cap = frame.and_then(|f| Some(format!("{} {}: ", f.attr("w:dropCap")?, f.attr("w:lines")?)));
            group(&format!("[{}", cap.unwrap_or_default()), out);
            let mark = look.and_then(|look| look.child("w:rPr"));
            // (How large the letters are is no matter here.)
            let names = mark.into_iter().flat_map(|mark| mark.elements()).map(|e| e.name.trim_start_matches("w:"));
            let mark: Vec<&str> = names.filter(|name| matches!(*name, "ins" | "del" | "b")).collect();
            if !mark.is_empty() {
                out.push_str(&format!("({})", mark.join(" ")));
            }
        }
        "w:tbl" => group("[table ", out),
        "w:sdt" => group("[control ", out),
        "w:ins" | "w:del" => group(&format!("[{} ", e.name.trim_start_matches("w:")), out),
        "w:t" | "w:delText" => out.push_str(&e.text()),
        "w:br" => out.push('/'),
        "w:sym" => out.push_str(of("w:char")),
        "w:bookmarkStart" | "w:bookmarkEnd" => out.push('|'),
        "w:commentRangeStart" | "w:commentRangeEnd" => out.push('^'),
        "w:pPr" | "w:rPr" | "w:sectPr" | "w:sdtPr" | "w:tblPr" | "w:tcPr" | "w:trPr" | "w:tblGrid" => {}
        _ => e.elements().for_each(|inner| tell(inner, out)),
    }
}

/// What a frame holds and what the text behind it has of its own: the same in a copy, and in a copy of the copy.
#[test]
fn a_frame_and_the_text_behind_it_are_what_they_were_in_a_copy() {
    let text = || run("lpha text");
    let mark = r#"<w:rPr><w:ins w:id="7" w:author="Someone" w:date="2026-01-01T00:00:00Z"/><w:b/></w:rPr>"#;
    let bookmark = |inside: &str| format!(r#"<w:bookmarkStart w:id="1" w:name="a"/>{inside}<w:bookmarkEnd w:id="1"/>"#);
    let control = |inside: &str| format!(r#"<w:sdt><w:sdtPr><w:id w:val="5"/><w:text/></w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>"#);
    let deleted = r#"<w:del w:id="3" w:author="Someone" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>X</w:delText></w:r></w:del>"#;
    let table = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"3000\"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}<w:p>{}</w:p></w:tc></w:tr></w:tbl>",
        cap(&run("A")),
        text()
    );
    // (The body, the same body in short, and the text of its first paragraph here.)
    let cases = [
        // The mark of the text's paragraph, and the change that brought it.
        (format!("{}<w:p><w:pPr>{mark}</w:pPr>{}</w:p>", cap(&run("A")), text()), "[drop 3: A][lpha text](ins b)", "Alpha text"),
        // A bookmark before the letter, around it and around the paragraph.
        (format!("{}<w:p>{}</w:p>", cap(&(bookmark("") + &run("A"))), text()), "[drop 3: ||A][lpha text]", "\u{fffc}\u{fffc}Alpha text"),
        (format!("{}<w:p>{}</w:p>", cap(&bookmark(&run("A"))), text()), "[drop 3: |A|][lpha text]", "\u{fffc}A\u{fffc}lpha text"),
        (
            format!(r#"{}<w:p>{}<w:bookmarkEnd w:id="1"/></w:p>"#, cap(&format!(r#"<w:bookmarkStart w:id="1" w:name="a"/>{}"#, run("A"))), text()),
            "[drop 3: |A][lpha text|]",
            "\u{fffc}Alpha text\u{fffc}",
        ),
        // A line break among the letters: they are no letters of one line.
        (
            format!("{}<w:p>{}</w:p>", cap(&(run("\u{201c}") + "<w:r><w:br/></w:r>" + &run("A"))), text()),
            "[drop 3: \u{201c}/A][lpha text]",
            "\u{201c}\nA",
        ),
        // A gap that is no break is one of French.
        (format!("{}<w:p>{}</w:p>", cap(&run("\u{ab}\u{a0}A")), text()), "[drop 3: \u{ab}\u{a0}A][lpha text]", "\u{ab}\u{a0}Alpha text"),
        (format!("{}<w:p>{}</w:p>", cap(&run("\u{ab} A")), text()), "[drop 3: \u{ab} A][lpha text]", "\u{ab} A"),
        // Letters of a font of symbols, where there are other drop caps.
        (
            format!("{}<w:p>{}</w:p>{}<w:p>{}</w:p>", cap(&run("A")), run("\u{f0001} \u{f0002}"), cap(&run("\u{f0001}B")), text()),
            "[drop 3: A][\u{f0001} \u{f0002}][drop 3: \u{f0001}B][lpha text]",
            "A\u{f0001} \u{f0002}",
        ),
        // Nothing that they could begin: a table, an empty paragraph, another drop cap, the end.
        (cap(&run("A")) + &table + "<w:p/>", "[drop 3: A][table [drop 3: A][lpha text]][]", "A"),
        (cap(&run("A")) + "<w:p/>" + &cap(&run("B")) + &cap(&run("C")), "[drop 3: A][][drop 3: B][drop 3: C]", "A"),
        // Two paragraphs in one frame.
        (cap(&run("\u{201c}")) + &cap(&run("A")) + &format!("<w:p>{}</w:p>", text()), "[drop 3: \u{201c}][drop 3: A][lpha text]", "\u{201c}"),
        // A content control around the letter, and one around both paragraphs.
        (format!("{}<w:p>{}</w:p>", cap(&control(&run("A"))), text()), "[drop 3: [control A]][lpha text]", "\u{fffc}A\u{fffc}lpha text"),
        (control(&format!("{}<w:p>{}</w:p>", cap(&run("A")), text())), "[control [drop 3: A][lpha text]]", "\u{fffc}Alpha text\u{fffc}"),
        // A letter that was deleted with changes tracked, before the one that is there.
        (format!("{}<w:p>{}</w:p>", cap(&(deleted.to_string() + &run("A"))), text()), "[drop 3: [del X]A][lpha text]", "XAlpha text"),
    ];
    for (body, expected, first) in cases {
        let doc = wordcraft_docx::read(&package_of(&body)).unwrap();
        let block = doc.body.first().unwrap();
        assert_eq!(block.as_para().map(|p| p.text.as_str()), Some(first), "{expected}");
        let copy = wordcraft_docx::write(&doc).unwrap();
        assert_eq!(outline(&copy), expected);
        let again = wordcraft_docx::write(&wordcraft_docx::read(&copy).unwrap()).unwrap();
        assert_eq!(document_xml(&again), document_xml(&copy), "{expected}: the copy of the copy");
    }
}

/// A package with these parts beside its document, each with the kind of its relationship.
fn package_with(body: &str, parts: &[(&str, &str, String)]) -> Vec<u8> {
    let mut zip = craft_zip::Writer::new();
    let mut add = |name: &str, text: String| zip.add(name, text.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    add("word/document.xml", format!(r#"<w:document xmlns:w="{W}" xmlns:v="urn:schemas-microsoft-com:vml"><w:body>{body}</w:body></w:document>"#));
    let kinds = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relation =
        |(i, (name, kind, _)): (usize, &(&str, &str, String))| format!(r#"<Relationship Id="rId{i}" Type="{kinds}/{kind}" Target="{name}"/>"#);
    let relations: String = parts.iter().enumerate().map(relation).collect();
    let of = "http://schemas.openxmlformats.org/package/2006/relationships";
    add("word/_rels/document.xml.rels", format!(r#"<Relationships xmlns="{of}">{relations}</Relationships>"#));
    for (name, _, text) in parts {
        add(&format!("word/{name}"), text.clone());
    }
    zip.finish().unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = craft_zip::Archive::open(bytes, craft_zip::Limits { max_entries: 10_000, max_total_bytes: 64 << 20 }).unwrap();
    String::from_utf8(zip.read(name, 16 << 20).unwrap().unwrap()).unwrap()
}

/// A style that is one of drop caps: its paragraph is in a frame as it is, and keeps its style.
#[test]
fn a_drop_cap_of_a_style_stays_in_its_style() {
    let style = format!(
        r#"<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:styleId="Initial"><w:name w:val="Initial"/><w:pPr>{FRAME}</w:pPr><w:rPr><w:sz w:val="115"/></w:rPr></w:style></w:styles>"#
    );
    let body = format!(r#"<w:p><w:pPr><w:pStyle w:val="Initial"/></w:pPr>{}</w:p><w:p>{}</w:p>"#, run("A"), run("lpha text"));
    let mut bytes = package_with(&body, &[("styles.xml", "styles", style)]);
    for copy in ["the file", "its copy"] {
        let doc = wordcraft_docx::read(&bytes).unwrap();
        let letter = paragraphs(&doc).remove(0);
        assert_eq!((letter.text.as_str(), letter.props.style.as_deref(), &letter.props.frame), ("A", Some("Initial"), &None), "{copy}");
        let look = doc.styles.resolve_para(&letter.props);
        let cap = look.frame.and_then(|frame| frame.cap).map(|cap| (cap.lines, cap.margin));
        assert_eq!((cap, look.drop_cap), (Some((3, false)), 0), "{copy}");
        bytes = wordcraft_docx::write(&doc).unwrap();
        assert!(!document_xml(&bytes).contains("framePr"), "{copy}");
        assert!(part(&bytes, "word/styles.xml").contains(r#"<w:framePr w:dropCap="drop" w:lines="3" w:wrap="around""#), "{copy}");
    }

    // One that a style here gives its paragraphs is in a frame of the letters, not of the paragraphs.
    let mut doc = wordcraft_docx::read(&package_of(&format!("<w:p>{}</w:p>", run("Alpha text")))).unwrap();
    if let Some(normal) = std::sync::Arc::make_mut(&mut doc.styles).get_mut("Normal") {
        normal.para.drop_cap = Some(2);
    }
    let bytes = wordcraft_docx::write(&doc).unwrap();
    assert_eq!((outline(&bytes).as_str(), part(&bytes, "word/styles.xml").contains("framePr")), ("[drop 2: A][lpha text]", false));
}

/// The drop caps of a header are ones like those of the text. In a text box Word draws the letters on a line of their own above the
/// text, so there they stay in their frame.
#[test]
fn drop_caps_are_read_in_every_part() {
    let story = |p: &str| {
        format!("{}<w:p>{}</w:p>", cap(&format!(r#"<w:bookmarkStart w:id="1" w:name="a"/><w:bookmarkEnd w:id="1"/>{}"#, run(p))), run("lpha text"))
    };
    let box_of = |inside: String| {
        format!(
            r#"<w:r><w:pict><v:shape style="width:200pt;height:80pt"><v:textbox><w:txbxContent>{inside}</w:txbxContent></v:textbox></v:shape></w:pict></w:r>"#
        )
    };
    let body = format!(
        r#"<w:p>{}</w:p><w:sectPr><w:headerReference xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" w:type="default" r:id="rId0"/></w:sectPr>"#,
        box_of(story("A"))
    );
    let header = format!(r#"<w:hdr xmlns:w="{W}">{}</w:hdr>"#, story("B"));
    let mut bytes = package_with(&body, &[("header1.xml", "header", header)]);
    for copy in ["the file", "its copy"] {
        let doc = wordcraft_docx::read(&bytes).unwrap();
        let whole = |blocks: &wordcraft_doc::Blocks| -> Vec<(String, Option<u8>, Option<u8>)> {
            let of_frame = |p: &Paragraph| p.props.frame.as_ref().and_then(|frame| frame.cap).map(|cap| cap.lines);
            blocks.iter().filter_map(|b| b.as_para()).map(|p| (p.text.clone(), p.props.drop_cap, of_frame(p))).collect()
        };
        let mut all: Vec<_> = doc.parts.values().map(|part| whole(&part.blocks)).filter(|part| !part.is_empty()).collect();
        all.sort();
        let in_box = vec![("\u{fffc}\u{fffc}A".to_string(), None, Some(3)), ("lpha text".to_string(), None, None)];
        assert_eq!(all, [in_box, vec![("\u{fffc}\u{fffc}Blpha text".to_string(), Some(3), None)]], "{copy}");
        bytes = wordcraft_docx::write(&doc).unwrap();
    }
}

/// So are those of another file that is part of this one.
#[test]
fn drop_caps_of_a_chunk_are_drop_caps() {
    let body = r#"<w:altChunk xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId0"/><w:p/>"#;
    let bytes = package_with(body, &[("chunk.html", "aFChunk", "<p>Alpha text</p>".into())]);
    let import = |_: &wordcraft_docx::AltChunk| {
        let mut doc = wordcraft_docx::read(&package_of(&format!("{}<w:p>{}</w:p>", cap(&run("A")), run("lpha text")))).unwrap();
        doc.join_drop_caps();
        Some(doc)
    };
    let doc = wordcraft_docx::read_with(&bytes, &wordcraft_docx::ReadOptions { chunks: Some(&import), ..Default::default() }).unwrap();
    let first = paragraphs(&doc).remove(0);
    assert_eq!((first.text.as_str(), first.props.drop_cap, first.props.frame), ("Alpha text", Some(3), None));
}

/// The paragraph of a drop cap's letters and the one behind them, with the frame's markup and the paragraphs' own.
fn caps_of(frame: &str, paragraph: &str) -> Vec<u8> {
    package_of(&format!(
        r#"<w:p><w:pPr>{paragraph}<w:framePr {frame}/><w:spacing w:after="0" w:line="560" w:lineRule="exact"/></w:pPr><w:r>{LARGE}<w:t>A</w:t></w:r></w:p><w:p><w:pPr>{paragraph}</w:pPr><w:r><w:t xml:space="preserve">lpha text after the drop cap.</w:t></w:r></w:p>"#
    ))
}

/// A frame that says nothing of its anchors is one at the column and in the margin, as Word has it: no drop cap is joined from it.
#[test]
fn a_frame_that_says_no_anchor_is_one_in_the_margin_and_stays_a_frame() {
    let bytes = caps_of(r#"w:dropCap="drop" w:lines="2" w:wrap="around""#, "");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let paras = paragraphs(&doc);
    assert_eq!(paras.len(), 2);
    let frame = paras[0].props.frame.clone().unwrap();
    assert_eq!((frame.h_anchor.as_str(), frame.v_anchor.as_str()), ("text", "margin"));
    assert_eq!(paras[0].props.drop_cap, None);
}

/// A drop cap in the margin is joined from `hAnchor="page"`, and it is written there again, with the text's indents.
#[test]
fn a_drop_cap_in_the_margin_is_joined_and_written_from_the_page() {
    let bytes = caps_of(r#"w:dropCap="margin" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="page""#, "");
    let doc = wordcraft_docx::read(&bytes).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!((p.text.as_str(), p.props.drop_cap, p.props.drop_cap_margin), ("Alpha text after the drop cap.", Some(2), Some(true)));
    let xml = document_xml(&wordcraft_docx::write(&doc).unwrap());
    let frame = xml.split("<w:framePr").nth(1).unwrap();
    assert!(frame.contains("w:hAnchor=\"page\"") && frame.contains("w:dropCap=\"margin\""), "{frame}");
    let back = paragraphs(&wordcraft_docx::read(&wordcraft_docx::write(&doc).unwrap()).unwrap()).remove(0);
    assert_eq!((back.props.drop_cap, back.props.drop_cap_margin), (Some(2), Some(true)));
}

/// In a right-to-left paragraph the letters are at the right only with `xAlign="right"`: with it they are joined and written
/// with it again; without it they stay a frame at the left.
#[test]
fn right_to_left_letters_are_joined_only_where_word_draws_them_at_the_right() {
    let bidi = "<w:bidi/>";
    let right = caps_of(r#"w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text" w:xAlign="right""#, bidi);
    let doc = wordcraft_docx::read(&right).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!((p.text.as_str(), p.props.drop_cap), ("Alpha text after the drop cap.", Some(2)));
    let xml = document_xml(&wordcraft_docx::write(&doc).unwrap());
    assert!(xml.split("<w:framePr").nth(1).unwrap().contains("w:xAlign=\"right\""), "{xml}");
    let left = caps_of(r#"w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text""#, bidi);
    assert_eq!(paragraphs(&wordcraft_docx::read(&left).unwrap()).len(), 2);
}
