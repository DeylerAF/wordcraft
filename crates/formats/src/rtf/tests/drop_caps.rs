//! Drop caps, whose letters are in a frame of their own: the frame holds all of them. A drop cap is in the text with `\pvpara` and in the
//! margin with `\phpg`; RTF's own defaults (a column, the paragraph's margin) are not that place, so a file without them is a frame.

use wordcraft_doc::{Block, Paragraph};

fn paragraphs(doc: &wordcraft_doc::Document) -> Vec<Paragraph> {
    doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.clone()) } else { None }).collect()
}

#[test]
fn letters_as_large_as_the_text_are_all_of_the_frame() {
    let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Calibri;}}\pard\plain\f0\phpg\pvpara\dropcapli2\dropcapt2\sl-560\slmult0\sa0\sb0 {\fs28 \u8220?A}\par\pard\plain\f0\fs28\sl276\slmult1\sa160 lpha text after the drop cap.\par}";
    let doc = crate::rtf::import(rtf).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "\u{201c}Alpha text after the drop cap.");
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
}

/// Each letter keeps its size, its place, its font and its colour, in a copy too.
#[test]
fn letters_of_several_looks_keep_each_its_own() {
    use wordcraft_doc::props::{CharProps, OtherLetters};

    let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Calibri;}{\f1 Georgia;}{\f2 Arial;}}{\colortbl;\red192\green0\blue0;}\pard\plain\pvpara\dropcapli3\dropcapt1\sl-842\slmult0\sa0\sb0 {\f1\fs40\up20\cf1 \u8220?}{\f1\fs115 A}{\f2\fs115 l}\par\pard\plain\f0\fs28\sl276\slmult1\sa160 pha text after the drop cap.\par}";
    let first = crate::rtf::import(rtf).unwrap();
    let copy = crate::rtf::import(crate::rtf::export(&first).unwrap().as_bytes()).unwrap();
    for (doc, which) in [(&first, "the file"), (&copy, "its copy")] {
        let p = paragraphs(doc).remove(0);
        assert_eq!(p.text, "\u{201c}Alpha text after the drop cap.", "{which}");
        let own = p.props.drop_cap_letter.clone().unwrap();
        assert_eq!((own.letters, own.size, own.raise), (3, 57.5, 0.0), "{which}");
        assert_eq!(own.others, [OtherLetters { at: 0, text: "\u{201c}".into(), size: Some(20.0), raise: 10.0 }], "{which}");
        assert_eq!(p.props.drop_cap_font.as_deref(), Some("Georgia"), "{which}");
        let look = |text: &str| -> CharProps { p.props_at(p.text.find(text).unwrap() + text.len()).clone() };
        assert!(look("\u{201c}").color.is_some() && look("A").color.is_none(), "{which}: {:?}", p.runs);
        assert_eq!(look("l").font.as_deref(), Some("Arial"), "{which}");
        assert_eq!((look("\u{201c}").size, look("A").size, look("l").size), (Some(14.0), Some(14.0), Some(14.0)), "{which}");
    }
}

/// The paragraphs of a document in short: the drop cap of a frame, or of the text, and the text. (An object is a `|`.)
fn outline(doc: &wordcraft_doc::Document) -> Vec<String> {
    let cap = |p: &Paragraph| match (&p.props.frame, p.props.drop_cap) {
        (Some(frame), _) => frame.cap.map(|cap| format!("[{}{}] ", cap.lines, if cap.margin { " margin" } else { "" })),
        (None, Some(lines)) => Some(format!("{lines}{}: ", if p.props.drop_cap_margin == Some(true) { " margin" } else { "" })),
        (None, None) => None,
    };
    paragraphs(doc).iter().map(|p| cap(p).unwrap_or_default() + &p.text.replace('\u{fffc}', "|")).collect()
}

fn file(body: &str) -> String {
    format!(r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 Calibri;}}}}{body}}}")
}

/// What a frame holds and what comes behind it: the same in a copy, and in a copy of the copy.
#[test]
fn a_frame_and_the_text_behind_it_are_what_they_were_in_a_copy() {
    let cap = |inside: &str| format!(r"\pard\plain\pvpara\dfrmtxtx0\dropcapli3\dropcapt1\wraparound\sl-842\slmult0\sa0 {{\fs115 {inside}}}\par");
    let text = r"\pard\plain\fs24 lpha text\par";
    let cases: Vec<(String, Vec<&str>)> = vec![
        (cap("A") + text, vec!["3: Alpha text"]),
        (cap(r"{\*\bkmkstart a}{\*\bkmkend a}A") + text, vec!["3: ||Alpha text"]),
        (cap(r"\u8220?\line A") + text, vec!["[3] \u{201c}\nA", "lpha text"]),
        (cap(r"\'ab A") + text, vec!["[3] \u{ab} A", "lpha text"]),
        (cap(r"\'ab\~A") + text, vec!["3: \u{ab}\u{a0}Alpha text"]),
        // Two in a row that are one frame, one before an empty paragraph, and one at the end.
        (cap(r"\u8220?") + &cap("A") + text, vec!["[3] \u{201c}", "[3] A", "lpha text"]),
        (cap("A") + r"\pard\plain\par" + text, vec!["[3] A", "", "lpha text"]),
        (text.to_string() + &cap("A"), vec!["lpha text", "[3] A"]),
        // One that says where it is, and one in the margin whose kind comes first.
        (cap("A").replace(r"\pvpara", r"\phcol\posx120\pvpara\posy40\absw600") + text, vec!["[3] A", "lpha text"]),
        (cap("A").replace(r"\dropcapli3\dropcapt1", r"\phpg\dropcapt2\dropcapli2") + text, vec!["2 margin: Alpha text"]),
        // In the margin from the text's place (margin with no page) Word draws the letters inside the text: a frame.
        (cap("A").replace(r"\dropcapli3\dropcapt1", r"\dropcapt2\dropcapli2") + text, vec!["[2 margin] A", "lpha text"]),
        // A frame that is no drop cap.
        (cap("A").replace(r"\dropcapli3\dropcapt1", "") + text, vec!["A", "lpha text"]),
    ];
    for (body, expected) in cases {
        let first = crate::rtf::import(file(&body).as_bytes()).unwrap();
        assert_eq!(outline(&first), expected, "{body}");
        let copy = crate::rtf::export(&first).unwrap();
        let second = crate::rtf::import(copy.as_bytes()).unwrap();
        assert_eq!(outline(&second), expected, "a copy: {copy}");
        assert_eq!(crate::rtf::export(&second).unwrap(), copy, "a copy of the copy");
    }
}

/// The text keeps the mark, the number and the look of its paragraph, and a frame that says where it is all of its words.
#[test]
fn the_text_behind_a_drop_cap_keeps_what_its_paragraph_has() {
    let list = r"{\*\listtable{\list\listtemplateid1{\listlevel\levelnfc0\levelstartat1{\leveltext\'02\'00.;}{\levelnumbers\'01;}\fi-360\li720}\listid7}}{\*\listoverridetable{\listoverride\listid7\listoverridecount0\ls1}}{\*\revtbl{Unknown;}{Someone;}}";
    let body = r"\pard\plain\pvpara\dropcapli3\dropcapt1\wraparound\sl-842\slmult0\sa0 {\fs115 A}\par\pard\plain\ls1\ilvl0\fi-360\li720\qj\fs24 lpha text{\revised\revauth1\b\par}\pard\plain Next\par";
    let mut doc = crate::rtf::import(file(&format!("{list}{body}")).as_bytes()).unwrap();
    for copy in ["the file", "its copy", "the copy of the copy"] {
        let p = paragraphs(&doc).remove(0);
        assert_eq!((p.text.as_str(), p.props.drop_cap), ("Alpha text", Some(3)), "{copy}");
        assert_eq!((p.mark.bold, p.mark.ins.is_some()), (Some(true), true), "{copy}: {:?}", p.mark);
        assert!(p.props.numbering.is_some_and(|n| n.num != 0) && p.props.align == Some(wordcraft_doc::Align::Justify), "{copy}: {:?}", p.props);
        let own = p.props.drop_cap_letter.clone().unwrap();
        assert_eq!((own.size, own.line), (57.5, 42.1), "{copy}");
        doc = crate::rtf::import(crate::rtf::export(&doc).unwrap().as_bytes()).unwrap();
    }
    let placed = r"\pard\plain\phcol\posx120\pvpara\posy40\absw600\dropcapli3\dropcapt1\wraparound A\par\pard\plain lpha\par";
    let doc = crate::rtf::import(file(placed).as_bytes()).unwrap();
    let copy = crate::rtf::import(crate::rtf::export(&doc).unwrap().as_bytes()).unwrap();
    let frame = |doc: &wordcraft_doc::Document| paragraphs(doc).remove(0).props.frame.unwrap();
    assert_eq!((frame(&doc).w, frame(&doc).x, frame(&doc).y), (Some(30.0), 6.0, 2.0));
    assert_eq!(frame(&copy), frame(&doc));
}

/// In a right-to-left paragraph the letters are at the right with `\posxr`, and they are joined so; the margin's come from the
/// page with `\phpg`. Each is written in the same place again.
#[test]
fn right_to_left_and_margin_letters_are_joined_and_written_where_word_has_them() {
    let right = file(
        r"\pard\plain\rtlpar\pvpara\phcol\posxr\dropcapli2\dropcapt1\wraparound\sl-560\slmult0\sa0 {\fs115 A}\par\pard\plain\rtlpar\fs24 lpha text\par",
    );
    let doc = crate::rtf::import(right.as_bytes()).unwrap();
    assert_eq!(outline(&doc), ["2: Alpha text"]);
    let copy = crate::rtf::export(&doc).unwrap();
    assert!(copy.contains(r"\posxr"), "{copy}");
    assert_eq!(outline(&crate::rtf::import(copy.as_bytes()).unwrap()), ["2: Alpha text"]);
    let margin =
        file(r"\pard\plain\pvpara\phpg\posx0\dropcapli2\dropcapt2\wraparound\sl-560\slmult0\sa0 {\fs115 A}\par\pard\plain\fs24 lpha text\par");
    let doc = crate::rtf::import(margin.as_bytes()).unwrap();
    assert_eq!(outline(&doc), ["2 margin: Alpha text"]);
    assert!(crate::rtf::export(&doc).unwrap().contains(r"\phpg"));
}
