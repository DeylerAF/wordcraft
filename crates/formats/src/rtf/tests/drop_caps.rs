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
    assert_eq!(p.props.drop_cap_letter.map(|own| own.letters), Some(2), "{:?}", p.props);
}
