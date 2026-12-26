//! A drop cap whose letters have no size of their own: the frame holds all of them.

use wordcraft_doc::{Block, Paragraph};

fn paragraphs(doc: &wordcraft_doc::Document) -> Vec<Paragraph> {
    doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.clone()) } else { None }).collect()
}

#[test]
fn letters_without_a_size_of_their_own_are_all_of_the_frame() {
    let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Calibri;}}\pard\plain\f0\dropcapli2\dropcapt2\sl560\slmult0\sa0\sb0 \u8220?A\par\pard\plain\f0\fs24\sl276\slmult1\sa160 lpha text after the drop cap.\par}";
    let doc = crate::rtf::import(rtf).unwrap();
    let p = paragraphs(&doc).remove(0);
    assert_eq!(p.text, "\u{201c}Alpha text after the drop cap.");
    assert_eq!(p.props.drop_cap_letter.as_ref().map(|own| own.letters), Some(2), "{:?}", p.props);
}

/// Each letter keeps its size, its place, its font and its colour, in a copy too.
#[test]
fn letters_of_several_looks_keep_each_its_own() {
    use wordcraft_doc::props::{CharProps, OtherLetters};

    let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Calibri;}{\f1 Georgia;}{\f2 Arial;}}{\colortbl;\red192\green0\blue0;}\pard\plain\dropcapli3\dropcapt1\sl-842\slmult0\sa0\sb0 {\f1\fs40\up20\cf1 \u8220?}{\f1\fs115 A}{\f2\fs115 l}\par\pard\plain\f0\fs28\sl276\slmult1\sa160 pha text after the drop cap.\par}";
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
