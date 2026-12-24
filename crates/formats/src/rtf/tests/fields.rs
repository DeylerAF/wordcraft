// Page fields read from RTF (#6222): a page-dependent field whose result is plain text in one
// paragraph comes in as a field, so the layout works out its number; other fields stay their
// result's text. Written by hand from the RTF specification's `\field`, `\fldinst`, `\fldrslt`,
// `\fldlock` and `\chpgn`.

use super::*;
use craft_wordmodel::para::InlineObject;

/// The fields of each paragraph of a story, with the paragraph's text.
/// A paragraph's text with its fields (code, result, locked).
type ParaFields = (String, Vec<(String, String, bool)>);

fn fields_of(blocks: &craft_wordmodel::Blocks) -> Vec<ParaFields> {
    blocks
        .iter()
        .filter_map(|b| if let craft_wordmodel::Block::Para(p) = &**b { Some(p) } else { None })
        .map(|p| {
            let fields = p
                .objects
                .iter()
                .filter_map(|o| match o {
                    InlineObject::Field { instr, result, locked, .. } => Some((instr.clone(), result.clone(), *locked)),
                    _ => None,
                })
                .collect();
            (p.text.clone(), fields)
        })
        .collect()
}

fn footer(d: &craft_wordmodel::Document) -> Vec<ParaFields> {
    let id = d.last_section.footers.default.expect("a footer");
    fields_of(&d.parts[&id].blocks)
}

#[test]
fn a_page_field_in_the_footer_is_a_field_not_its_stored_number() {
    // As Word writes it: the text before the field has the same formatting as its result.
    let rtf = br"{\rtf1\ansi\sectd
{\footerr \pard {\fs16 Pag. }{\field{\*\fldinst {\fs16  PAGE }}{\fldrslt {\fs16 2}}}\sectd \ltrsect{\par}}
\pard One\page Two\par}";
    let d = import(rtf).unwrap();
    let f = footer(&d);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].1, [("PAGE".to_string(), "2".to_string(), false)], "{f:?}");
    // "Pag. " stays text before the field: the result's run did not take it along.
    assert!(f[0].0.starts_with("Pag. "), "{f:?}");
    assert_eq!(f[0].0.matches("Pag. ").count(), 1, "{f:?}");
}

#[test]
fn page_fields_in_the_body_keep_their_code_result_and_lock() {
    let rtf = br#"{\rtf1\ansi
\pard Page {\field{\*\fldinst PAGE \\* roman}{\fldrslt ii}} of {\field\fldlock{\*\fldinst NUMPAGES}{\fldrslt 4}}\par
\pard {\field{\*\fldinst SECTIONPAGES}{\fldrslt }}x\par}"#;
    let d = import(rtf).unwrap();
    let f = fields_of(&d.body);
    assert_eq!(f[0].1, [("PAGE \\* roman".to_string(), "ii".to_string(), false), ("NUMPAGES".to_string(), "4".to_string(), true)], "{f:?}");
    assert!(f[0].0.starts_with("Page ") && f[0].0.contains(" of "), "{f:?}");
    // An empty result is still a field: the layout fills it in.
    assert_eq!(f[1].1, [("SECTIONPAGES".to_string(), String::new(), false)], "{f:?}");
}

#[test]
fn the_page_number_symbol_is_a_page_field() {
    let d = import(br"{\rtf1\ansi{\footer \pard Page \chpgn\par}\pard Body\par}").unwrap();
    let f = footer(&d);
    assert_eq!(f[0].1, [("PAGE".to_string(), String::new(), false)], "{f:?}");
}

#[test]
fn truncated_and_hostile_fields_do_not_crash() {
    for rtf in [
        &br"{\rtf1{\field{\*\fldinst PAGE}{\fldrslt 2"[..],
        br"{\rtf1{\field{\*\fldinst PAGE}{\fldrslt 2}",
        br"{\rtf1{\field\field\field{\*\fldinst PAGE}}}}",
        br"{\rtf1{\field{\fldrslt x}{\*\fldinst PAGE}}\par}",
        br"{\rtf1 a{\field{\*\fldinst PAGE}{\fldrslt 1\par 2}}\par}",
    ] {
        let _ = import(rtf);
    }
    let mut deep = String::from(r"{\rtf1 ");
    for _ in 0..300 {
        deep.push_str(r"{\field{\*\fldinst PAGE}{\fldrslt ");
    }
    deep.push('x');
    let _ = import(deep.as_bytes());
}

#[test]
fn the_flow_reader_keeps_field_results_as_text() {
    // `parse` asks for no fields, as before: the result is the paragraph's text.
    let f = parse(br"{\rtf1\ansi\pard Pag. {\field{\*\fldinst PAGE}{\fldrslt 2}}\par}").unwrap();
    match &f.blocks[0] {
        FBlock::Para(p) => {
            assert!(p.inlines.iter().all(|i| matches!(i, Inline::Text(..))), "{:?}", p.inlines);
            assert_eq!(p.text(), "Pag. 2");
        }
        b => panic!("{b:?}"),
    }
}

#[test]
fn a_tracked_page_symbol_keeps_its_insertion_and_deletion() {
    let rtf = br"{\rtf1\ansi{\*\revtbl{Unknown;}{Ann;}}
\pard Page {\revised\revauth1 \chpgn}\par
\pard Page {\deleted\revauthdel1 \chpgn}\par}";
    let d = import(rtf).unwrap();
    let f = fields_of(&d.body);
    assert_eq!(f[0].1.len(), 1, "{f:?}");
    assert_eq!(f[1].1.len(), 1, "{f:?}");
    // Each field sits in a run carrying its tracked change, so Accept and Reject apply to it.
    let marked = |i: usize, ins: bool| {
        let p = d.body[i].as_para().unwrap();
        p.runs.iter().any(|r| if ins { r.props.ins.is_some() } else { r.props.del.is_some() })
    };
    assert!(marked(0, true), "{:?}", d.body[0].as_para().unwrap().runs);
    assert!(marked(1, false), "{:?}", d.body[1].as_para().unwrap().runs);
}

#[test]
fn empty_page_fields_keep_insertion_and_deletion_marks() {
    for (mark, insertion) in [(r"\revised\revauth1", true), (r"\deleted\revauthdel1", false)] {
        let rtf = format!(r"{{\rtf1\ansi{{\*\revtbl{{Unknown;}}{{Ann;}}}}\pard {{{mark}{{\field{{\*\fldinst PAGE}}{{\fldrslt }}}}}}\par}}");
        let d = import(rtf.as_bytes()).unwrap();
        let fields = fields_of(&d.body);
        assert_eq!(fields[0].1, [("PAGE".into(), String::new(), false)]);
        let p = d.body[0].as_para().unwrap();
        assert_eq!(p.text, "\u{FFFC}", "the sole character is the field marker");
        let props = p.props_at(0);
        assert!(if insertion { props.ins.is_some() } else { props.del.is_some() }, "{mark}: {props:?}");
    }
}

/// Retained hidden text passes the marker replacement: a marker character in it would
/// pair with a real note marker's other half and delete the span between.
#[test]
fn retained_hidden_text_cannot_smuggle_a_note_marker() {
    let d = import(br"{\rtf1\ansi{\v\u-1808?}VISIBLE{\footnote note}\par}").unwrap();
    let p = d.body[0].as_para().unwrap();
    assert!(p.text.contains("VISIBLE"), "the visible text after the hidden marker survives: {:?}", p.text);
    assert_eq!(p.objects.len(), 1, "the note keeps its reference");
}
