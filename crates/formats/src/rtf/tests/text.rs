use super::*;
use crate::rtf::date::{dttm_to_iso, iso_to_dttm};
use crate::rtf::esc::esc;
use craft_wordmodel::props::CharProps;

fn texts(f: &Flow) -> Vec<String> {
    f.blocks
        .iter()
        .map(|b| match b {
            FBlock::Para(p) => format!("{:?}:{}", p.kind, p.text()),
            FBlock::Table(t) => {
                format!("table{}x{}:{}", t.rows.len(), t.cols(), t.rows.iter().flatten().map(|c| c.text()).collect::<Vec<_>>().join("|"))
            }
        })
        .collect()
}

#[test]
fn basic_reader() {
    let rtf = br#"{\rtf1\ansi{\fonttbl{\f0 Arial;}{\f1 Courier New;}}{\colortbl;\red255\green0\blue0;}{\stylesheet{\s0 Normal;}{\s1 heading 1;}}
{\info{\title My Doc}{\author Ann}}
\pard\s1 Head\par
\pard Plain {\b bold} \i it\i0  {\cf1 red} caf\'e9 \u8364? and\line next\tab x\par
{\*\unknown skip me}{\field{\*\fldinst{HYPERLINK "http://a.b"}}{\fldrslt{link}}}\par
\trowd\cellx100\cellx200 \pard\intbl a\cell b\cell\row
\pard after\par}"#;
    let f = parse(rtf).unwrap();
    assert_eq!(f.meta.title, "My Doc");
    assert_eq!(f.meta.author, "Ann");
    let t = texts(&f);
    assert_eq!(t[0], "Heading(1):Head");
    assert_eq!(t[1], "Normal:Plain bold it red café € and\nnext\tx");
    assert_eq!(t[2], "Normal:link");
    assert_eq!(t[3], "table1x2:a|b");
    assert_eq!(t[4], "Normal:after");
    let FBlock::Para(p) = &f.blocks[1] else { panic!() };
    assert!(p.inlines.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "bold" && f.bold)));
    assert!(p.inlines.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "red" && f.color == Some(Rgb(255, 0, 0)))));
    let FBlock::Para(l) = &f.blocks[2] else { panic!() };
    assert!(matches!(&l.inlines[0], Inline::Text(_, f) if f.link.as_deref() == Some("http://a.b")));
}

#[test]
fn rtl_paragraphs_read_and_write_their_direction() {
    // Word writes an RTL paragraph as `\rtlpar` (`\ltrpar` for LTR); reading it keeps the
    // direction as w:bidi on the document paragraph, and export writes it back.
    let rtf = br#"{\rtf1\ansi\pard\rtlpar RTL\par\pard\ltrpar LTR\par\pard plain\par}"#;
    let flow = parse(rtf).unwrap();
    let paras: Vec<&Para> = flow.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect();
    assert!(paras[0].rtl, "rtlpar sets the direction");
    assert!(!paras[1].rtl && !paras[2].rtl, "ltrpar and no word: not RTL");
    // \rtldir and \ltrdir, which some writers used for paragraphs, are read too.
    let old = parse(br#"{\rtf1\ansi\pard\rtldir RTL\par\pard\ltrdir LTR\par}"#).unwrap();
    let old: Vec<&Para> = old.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect();
    assert!(old[0].rtl && !old[1].rtl, "rtldir and ltrdir are read");
    // \pard resets the direction.
    let reset = parse(br#"{\rtf1\ansi\pard\rtlpar A\par\pard B\par}"#).unwrap();
    let reset: Vec<&Para> = reset.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect();
    assert!(reset[0].rtl && !reset[1].rtl, "pard resets the direction");
    // Import keeps it as bidi on the document paragraph.
    let bidi = |d: &Document| {
        d.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.props.bidi.unwrap_or(false)) } else { None }).collect::<Vec<_>>()
    };
    let doc = import(rtf).unwrap();
    assert_eq!(bidi(&doc), [true, false, false]);
    // Export writes \rtlpar once, and not the \rtldir.
    let out = export(&doc);
    assert_eq!(out.matches("\\rtlpar").count(), 1, "{out}");
    assert!(!out.contains("rtldir"), "{out}");
    assert_eq!(bidi(&import(out.as_bytes()).unwrap()), [true, false, false]);
}

#[test]
fn rtl_paragraph_styles_carry_their_direction() {
    // Word often writes the direction in the style: `{\s1\rtlpar RTL;}` then `\pard\s1`.
    let rtf = br#"{\rtf1\ansi{\stylesheet{\s0 Normal;}{\s1\rtlpar RTL;}{\s2\sbasedon1 Child;}{\s3\sbasedon1\ltrpar Back;}}
\pard\s1 A\par\pard\s2 B\par\pard\s3 C\par\pard\s1\ltrpar D\par\pard\s0\rtlpar E\par\pard F\par}"#;
    let flow = parse(rtf).unwrap();
    let rtl: Vec<bool> = flow.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p.rtl) } else { None }).collect();
    // A: style. B: inherited from the base style. C: the style overrides its base. D: direct
    // \ltrpar beats the style. E: direct \rtlpar on Normal. F: \pard drops direct formatting.
    assert_eq!(rtl, [true, true, false, false, true, false]);
}

#[test]
fn tracked_rtl_to_ltr_change_from_a_document_keeps_the_old_direction() {
    use craft_wordmodel::props::{CharProps, ParaProps, PropChange};
    use craft_wordmodel::{Revision, RevisionKind};
    // Document origin (not RTF): now LTR, before RTL.
    let mut p = craft_wordmodel::Paragraph::with_text("A", CharProps::default());
    p.props.bidi = Some(false);
    p.props.fmt_change = PropChange::boxed(0, ParaProps { bidi: Some(true), ..Default::default() });
    let doc = doc_with(vec![p], vec![Revision::new(RevisionKind::Format, "Bob", "2025-01-02T08:05:00Z")]);
    let flow = model::from_doc_tracked(&doc);
    let Some(FBlock::Para(fp)) = flow.blocks.first() else { panic!("no paragraph") };
    assert!(!fp.rtl);
    assert!(fp.fmt_change.as_deref().expect("change").old.rtl, "snapshot keeps RTL");
    let rtf = export(&doc);
    assert!(rtf.contains("{\\*\\oldpprops"), "{rtf}");
    let back = import(rtf.as_bytes()).unwrap();
    let p = doc_paras(&back)[0];
    assert_ne!(p.props.bidi, Some(true), "current direction is LTR");
    let change = p.props.fmt_change.as_deref().expect("change read back");
    assert_eq!(change.old.bidi, Some(true));
    // Reject restores RTL.
    assert_eq!(change.old.formatting().bidi, Some(true));
}

#[test]
fn stylesheet_names_take_unicode_escapes() {
    // \u116?=t \u105?=i \u116?=t \u108?=l \u101?=e — how Word writes a non-Latin style name.
    let rtf = br"{\rtf1\ansi{\stylesheet{\s0 Normal;}{\s2 \u116?\u105?\u116?\u108?\u101?;}}\pard\s2 T\par}";
    let f = parse(rtf).unwrap();
    assert_eq!(texts(&f)[0], "Title:T");
}

#[test]
fn stylesheet_names_take_negative_escapes() {
    // 't' as a signed 16-bit escape: 116 - 65536 = -65420.
    let rtf = br"{\rtf1\ansi{\stylesheet{\s0 Normal;}{\s2 \u-65420?\u105?\u116?\u108?\u101?;}}\pard\s2 T\par}";
    let f = parse(rtf).unwrap();
    assert_eq!(texts(&f)[0], "Title:T");
}

#[test]
fn stylesheet_names_honour_the_uc_fallback_count() {
    // \uc2: two fallback bytes follow each \uN? — here a second `?`.
    let rtf = br"{\rtf1\ansi{\stylesheet{\s0 Normal;}{\s2 \uc2\u116??\u105??\u116??\u108??\u101??;}}\pard\s2 T\par}";
    let f = parse(rtf).unwrap();
    assert_eq!(texts(&f)[0], "Title:T");
}

#[test]
fn a_malformed_hex_escape_leaves_no_stray_text() {
    // A `\'` that is not followed by two hex digits is malformed: the escape itself goes, any
    // hex digits of a truncated pair go with it, and everything else — non-hex bytes, `}` —
    // is read as what it is. `\'gZ` keeps "gZ" as text; `\'4}` keeps the closing brace.
    let rtf = br"{\rtf1\ansi \'gZok\par}";
    let f = parse(rtf).unwrap();
    assert_eq!(texts(&f)[0], "Normal:gZok");

    // The bytes after a truncated pair must not swallow the group's closing brace or the next
    // control word: the group and its destination state end where they should. Paragraph text
    // alone would not show that: `survivor` reads the same inside the bold group, so the run's
    // formatting is checked too.
    let rtf = br"{\rtf1\ansi{\b \'4}survivor\par}";
    let f = parse(rtf).unwrap();
    assert!(texts(&f).iter().any(|t| t.contains("survivor")), "{:?}", texts(&f));
    let survivor_bold = f.blocks.iter().find_map(|b| match b {
        FBlock::Para(p) => p.inlines.iter().find_map(|i| match i {
            Inline::Text(t, fmt) if t.contains("survivor") => Some(fmt.bold),
            _ => None,
        }),
        FBlock::Table(_) => None,
    });
    assert_eq!(survivor_bold, Some(false), "survivor must not be inside the bold group: {:?}", f.blocks);
    // The truncated pair's hex digit goes with the escape: no stray "4" is left in the text.
    assert!(!texts(&f).iter().any(|t| t.contains('4')), "{:?}", texts(&f));

    // A leading `+` is not a hex digit: `\'+4` is no escape: it stays text, not the byte 0x04.
    let rtf = br"{\rtf1\ansi \'+4z\par}";
    let f = parse(rtf).unwrap();
    assert_eq!(texts(&f)[0], "Normal:+4z");

    let rtf = br"{\rtf1\ansi{\'}}after\par}";
    let f = parse(rtf).unwrap();
    assert!(texts(&f).iter().any(|t| t.contains("after")), "{:?}", texts(&f));

    // A hex digit that starts a valid pair with the byte after it is part of the escape:
    // \'4} reads '4' as the escape's byte and leaves `}` to close the group.
    let rtf = br"{\rtf1\ansi\'4}x\par}";
    let f = parse(rtf).unwrap();
    assert!(texts(&f).iter().any(|t| t.contains('x') && !t.contains('}')), "{:?}", texts(&f));
}

#[test]
fn unicode_fallback_uses_the_declared_count() {
    for (rtf, expected) in [
        (br"{\rtf1\uc18\u8804less than or equal rest}".as_slice(), "≤ rest"),
        (br"{\rtf1\uc10\u233\'30\'31\'32\'33\'34\'35\'36\'37\'38\'39 rest}", "é rest"),
        (br"{\rtf1\uc2\u8804\:ab rest}", "≤b rest"),
        (br"{\rtf1\uc18\u8804\:12345678901234567 rest}", "≤ rest"),
        (br"{\rtf1\uc1\u8804\:ab rest}", "≤ab rest"),
        (br"{\rtf1\uc0\u8804\:ab rest}", "≤ab rest"),
        (br"{\rtf1\uc9\u233abcdefgh\par VISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc1\u233\pard VISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc1\u233\cell VISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc1\u233\row VISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc0\u233\par VISIBLE}", "é\nVISIBLE"),
        (b"{\\rtf1\\uc9\\u233abcdefgh\\\nVISIBLE}", "éVISIBLE"),
        (b"{\\rtf1\\uc9\\u233abcdefgh\\\rVISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc9\u233abcdefgh\*VISIBLE}", "éVISIBLE"),
        (b"{\\rtf1\\uc0\\u233\\\nVISIBLE}", "é\nVISIBLE"),
        (b"{\\rtf1\\uc0\\u233\\\rVISIBLE}", "é\nVISIBLE"),
        (br"{\rtf1\uc0\u233\*VISIBLE}", "éVISIBLE"),
        (br"{\rtf1\uc0\u233X}", "éX"),
        (br"{\rtf1\uc1\u233?X}", "éX"),
        (br"{\rtf1{\uc2147483647\u233?}X}", "éX"),
        (br"{\rtf1\uc-1\u233X}", "éX"),
    ] {
        let doc = import(rtf).unwrap();
        assert_eq!(doc.plain_text(craft_wordmodel::StoryRef::Body).trim(), expected, "{rtf:?}");
    }
}

#[test]
fn unicode_fallback_info_words_preserve_following_metadata() {
    for (rtf, title, body) in [
        (br"{\rtf1{\info{\title\uc9\u233abcdefgh\info X}{\author Alice}} Text}".as_slice(), "éX", "Text"),
        (br"{\rtf1{\info{\title\uc1\u233\info X}{\author Alice}} Text}", "éX", "Text"),
        (br"{\rtf1{\info{\title\uc0\u233X}{\author Alice}} Text}", "éX", "Text"),
        (br"{\rtf1\uc0\u233{\info{\title Plain}{\author Alice}}Text}", "Plain", "éText"),
    ] {
        let doc = import(rtf).unwrap();
        assert_eq!(doc.core.title, title, "{rtf:?}");
        assert_eq!(doc.core.creator, "Alice", "{rtf:?}");
        assert_eq!(doc.plain_text(craft_wordmodel::StoryRef::Body).trim(), body, "{rtf:?}");
    }
}

#[test]
fn unicode_fallback_in_revision_authors_counts_control_words() {
    for (rtf, expected) in [
        (br"{\rtf1{\*\revtbl{Unknown;}{\uc9\u233abcdefgh\par Zed;}}{\revised\revauth1 text}}".as_slice(), "éZed"),
        (br"{\rtf1{\*\revtbl{Unknown;}{\uc0\u233\par Zed;}}{\revised\revauth1 text}}", "éZed"),
    ] {
        let doc = import(rtf).unwrap();
        assert_eq!(doc.revisions.first().map(|r| r.author.as_str()), Some(expected), "{rtf:?}");
    }
}

#[test]
fn paragraph_borders() {
    // A heading with a grey rule under it, as hh.ru résumés write their section titles.
    let rtf = br"{\rtf1\ansi{\colortbl;\red0\green0\blue0;\red216\green216\blue216;}
\pard\brdrb\brdrs\brdrw10\brdrcf2 Section\par
\pard Body\par
\pard\brdrt\brdrdb\brdrl\brdrs\brdrr\brdrs Boxed\par
\pard\brdrb\brdrs\par}";
    let f = parse(rtf).unwrap();
    let paras: Vec<&Para> = f.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect();
    let b = paras[0].borders.unwrap();
    let bottom = b.bottom.unwrap();
    assert_eq!((bottom.width, bottom.color), (0.5, Some(Rgb(216, 216, 216))));
    assert!(b.top.is_none());
    assert_eq!(paras[0].kind, Kind::Normal);
    // \pard resets them.
    assert!(paras[1].borders.is_none());
    let b = paras[2].borders.unwrap();
    assert_eq!(b.top.map(|x| x.style), Some(craft_wordmodel::props::BorderStyle::Double));
    assert!(b.left.is_some() && b.right.is_some() && b.bottom.is_none());
    // An empty paragraph with only a bottom border is still a rule.
    assert_eq!(paras[3].kind, Kind::Rule);
    // The document's paragraph carries them.
    let d = import(rtf).unwrap();
    let first = d.body.iter().find_map(|b| if let craft_wordmodel::Block::Para(p) = &**b { Some(p) } else { None }).unwrap();
    assert!(first.props.borders.and_then(|b| b.bottom).is_some());
    // Paragraph borders round-trip through export and import.
    let exported = export(&d);
    assert!(exported.contains("\\brdrb\\brdrs\\brdrw10\\brdrcf1"), "{exported}");
    let back = import(exported.as_bytes()).unwrap();
    let first = back.body.iter().find_map(|b| if let craft_wordmodel::Block::Para(p) = &**b { Some(p) } else { None }).unwrap();
    let b = first.props.borders.unwrap().bottom.unwrap();
    assert_eq!((b.style, b.width, b.color), (craft_wordmodel::props::BorderStyle::Single, 0.5, Some(Rgb(216, 216, 216))));
}

/// A header or footer belongs to a section, not to a note or comment: inside one it is skipped,
/// as a note inside a header is. The body keeps its text and the note or comment's reference,
/// whether the header word shares the note's group or sits in a group of its own
/// (storytold/wordcraft#6304).
#[test]
fn a_header_inside_a_note_or_comment_is_skipped() {
    use craft_wordmodel::PartKind;
    let cases: [(&[u8], &str, &str); 4] = [
        (br"{\rtf1 Body{\footnote\header X}More}", "Footnote:", ""),
        (br"{\rtf1 Body{\footnote \pard Note{\footerl X}\par}More}", "Footnote:Note", ""),
        (br"{\rtf1 Body{\*\annotation\header X}More}", "", ""),
        (br"{\rtf1 Body{\*\annotation \pard Remark{\headerf X}\par}More}", "", "Remark"),
    ];
    let story = |bl: &Blocks| bl.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text().trim().to_string()).collect::<Vec<_>>().join("|");
    for (rtf, note, comment) in cases {
        let src = String::from_utf8_lossy(rtf);
        let d = import(rtf).unwrap();
        let body: Vec<_> = d.body.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(body.len(), 1, "{src}");
        assert_eq!(body[0].plain_text().trim(), "BodyMore", "{src}");
        let refs = body[0].objects.iter().filter(|o| matches!(o, InlineObject::NoteRef { .. } | InlineObject::CommentStart { .. })).count();
        assert_eq!(refs, 1, "{src}");
        let notes: Vec<String> = d
            .parts
            .values()
            .filter(|p| matches!(p.kind, PartKind::Footnote | PartKind::Endnote))
            .map(|p| format!("{:?}:{}", p.kind, story(&p.blocks)))
            .collect();
        let comments: Vec<String> = d.comments.values().filter_map(|c| d.parts.get(&c.part)).map(|p| story(&p.blocks)).collect();
        assert_eq!(notes, if note.is_empty() { vec![] } else { vec![note.to_string()] }, "{src}");
        assert_eq!(comments, if note.is_empty() { vec![comment.to_string()] } else { vec![] }, "{src}");
        assert!(!d.parts.values().any(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)), "{src}");
        assert_eq!((d.last_section.headers, d.last_section.footers), Default::default(), "{src}");
    }
}

#[test]
fn headers_and_footers() {
    let rtf = br"{\rtf1\ansi\titlepg
{\header \pard\qr Running head\par}
{\headerf \pard First head {\b bold}\par}
{\footer \pard Page \chpgn\par}
\pard Body text\par
\trowd\cellx2000\pard\intbl cell\cell\row
\pard after\par}";
    let d = import(rtf).unwrap();
    let s = &d.last_section;
    assert!(s.title_page);
    let text = |id: Option<u32>| {
        let p = id.and_then(|id| d.parts.get(&id)).unwrap();
        p.blocks
            .iter()
            .filter_map(|b| if let craft_wordmodel::Block::Para(p) = &**b { Some(p.text.clone()) } else { None })
            .collect::<Vec<_>>()
            .join("|")
    };
    assert_eq!(text(s.headers.default), "Running head");
    assert_eq!(text(s.headers.first), "First head bold");
    assert!(text(s.footers.default).starts_with("Page"));
    assert!(s.footers.first.is_none() && s.headers.even.is_none());
    // The body keeps only its own text, and its table survives the header groups.
    let f = parse(rtf).unwrap();
    let t = texts(&f);
    assert_eq!(t, ["Normal:Body text", "table1x1:cell", "Normal:after"]);
    // Without \titlepg there is no separate first page.
    let d = import(br"{\rtf1\ansi{\headerf x\par} y\par}").unwrap();
    assert!(!d.last_section.title_page && d.last_section.headers.first.is_some());
    // An unterminated header still ends, and the body text after it isn't lost.
    assert!(import(br"{\rtf1\ansi{\header x").is_ok());
}

#[test]
fn unicode_escapes_in_font_names() {
    // Ordinary fallback, hex fallback and \uc0 all give "Café Sans"; the fallback is not kept.
    for name in [r"Caf\u233? Sans", r"Caf\u233\'e9 Sans", r"\uc0 Caf\u233  Sans", r"\uc2 Caf\u233\'e9\'e9 Sans"] {
        let rtf = format!(r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 {name};}}{{\f1 \u923?ambda;}}}}\plain x {{\f1 y}}\par}}");
        let d = import(rtf.as_bytes()).unwrap();
        assert_eq!(d.styles.default_chr.font.as_deref(), Some("Café Sans"), "{name}");
        // A body run in a Unicode-named font keeps that name.
        let f = parse(rtf.as_bytes()).unwrap();
        let y_font = f.blocks.iter().find_map(|b| match b {
            FBlock::Para(p) => p.inlines.iter().find_map(|i| match i {
                Inline::Text(t, fmt) if t.trim() == "y" => fmt.font.clone(),
                _ => None,
            }),
            FBlock::Table(_) => None,
        });
        assert_eq!(y_font.as_deref(), Some("Λambda"), "{name}");
        // Our export writes font names as `\uN?`; reading it back gives the same name.
        let back = import(export(&d).as_bytes()).unwrap();
        assert_eq!(back.styles.default_chr.font.as_deref(), Some("Café Sans"), "{name}");
    }
}

#[test]
fn narrow_grid_columns_keep_their_width() {
    // Rows' edges a few points apart, as in a form exported from a spreadsheet. The table stays as
    // wide as its source, through an export and back too.
    let rtf = br"{\rtf1\ansi
\trowd\cellx400\cellx800 \pard\intbl a\cell b\cell\row
\trowd\cellx80\cellx480\cellx800 \pard\intbl c\cell d\cell e\cell\row
\pard after\par}";
    let table = |doc: &Document| match doc.body.iter().find_map(|b| if let craft_wordmodel::Block::Table(t) = &**b { Some(t.clone()) } else { None })
    {
        Some(t) => t,
        None => panic!("no table"),
    };
    let doc = import(rtf).unwrap();
    let t = table(&doc);
    assert_eq!(t.grid, [4.0, 16.0, 4.0, 16.0]);
    assert_eq!(t.rows[0].cells.iter().map(|c| c.props.width).collect::<Vec<_>>(), [Some(20.0), Some(20.0)]);
    assert_eq!(table(&import(export(&doc).as_bytes()).unwrap()).grid, t.grid);
}

/// The table of `rtf`'s flow and every row's column spans; checks the spans fit the grid.
fn grid_of(rtf: &[u8]) -> (Vec<f32>, Vec<Vec<u32>>) {
    let f = parse(rtf).unwrap();
    let FBlock::Table(t) = &f.blocks[0] else { panic!("no table") };
    let spans: Vec<Vec<u32>> = t.rows.iter().map(|r| r.iter().map(|c| c.colspan).collect()).collect();
    assert!(!t.widths.is_empty(), "the table kept no grid");
    assert_eq!(t.cols(), t.widths.len(), "spans {spans:?} don't fit {} grid columns", t.widths.len());
    assert!(t.widths.iter().all(|&w| w > 1.0), "a grid column under a point: {:?}", t.widths);
    (t.widths.clone(), spans)
}

/// Width in points of the first `n` grid columns.
fn first_cols(widths: &[f32], n: u32) -> f32 {
    widths.iter().take(n as usize).sum()
}

#[test]
fn table_grid_survives_more_than_63_edges() {
    // A form exported from a spreadsheet: a wide title over rows whose middle edge moves by
    // 100 twips, 80 distinct edges in all. The grid used to be dropped, giving equal columns.
    let mut rtf = String::from(r"{\rtf1\ansi\trowd\cellx6000\cellx8000\pard\intbl Title\cell Codes\cell\row");
    for k in 1..80 {
        rtf.push_str(&format!(r"\trowd\cellx{}\cellx8000\pard\intbl a\cell b\cell\row", k * 100));
    }
    rtf.push_str(r"\pard\par}");
    let (widths, spans) = grid_of(rtf.as_bytes());
    assert!(widths.len() <= 63, "{} grid columns", widths.len());
    assert!((widths.iter().sum::<f32>() - 400.0).abs() < 0.01, "the table keeps its 400 pt");
    // The title keeps its 300 pt, within a grid column's merge.
    let title = first_cols(&widths, spans[0][0]);
    assert!((title - 300.0).abs() <= 5.0, "title {title} pt");
    // The staircase still climbs: the 60th row's first cell is about 300 pt wide too.
    assert!((first_cols(&widths, spans[60][0]) - 300.0).abs() <= 5.0);

    // The same through import: the document table has the grid, not equal columns.
    let d = import(rtf.as_bytes()).unwrap();
    let t = d.body.iter().find_map(|b| if let craft_wordmodel::Block::Table(t) = &**b { Some(t) } else { None }).unwrap();
    assert_eq!(t.grid.len(), widths.len());
    let w = t.rows[0].cells[0].props.width.unwrap();
    assert!((w - 300.0).abs() <= 5.0, "title cell {w} pt");
}

#[test]
fn table_grid_survives_a_zero_width_cell_and_a_missing_cellx() {
    // A zero-width cell (two edges at 3000) in one row: the other rows keep their grid.
    let (widths, spans) = grid_of(
        br"{\rtf1\ansi
\trowd\cellx6000\cellx9000 \pard\intbl Title\cell b\cell\row
\trowd\cellx2000\cellx2000\cellx9000 \pard\intbl a\cell\cell c\cell\row
\pard\par}",
    );
    assert_eq!(first_cols(&widths, spans[0][0]), 300.0);
    assert_eq!(spans[1].len(), 3, "the zero-width cell is kept: {spans:?}");
    assert_eq!(first_cols(&widths, spans[1][0]), 100.0, "the cell before it keeps its width");

    // A row with a third cell but only two `\cellx`.
    let (widths, spans) = grid_of(
        br"{\rtf1\ansi
\trowd\cellx6000\cellx9000 \pard\intbl Title\cell b\cell\row
\trowd\cellx2000\cellx6000 \pard\intbl a\cell b\cell extra\cell\row
\pard\par}",
    );
    assert_eq!(first_cols(&widths, spans[0][0]), 300.0);
    assert_eq!(spans[1].len(), 3);
    assert_eq!(first_cols(&widths, spans[1][0]), 100.0);
}

#[test]
fn table_grid_merges_edges_a_few_twips_apart() {
    // Two rows that mean the same 3000-twip edge, 5 twips apart: one grid column, not one of
    // a quarter point (which the document model refuses, so the table got equal columns).
    let (widths, spans) = grid_of(
        br"{\rtf1\ansi
\trowd\cellx3000\cellx9000 \pard\intbl a\cell b\cell\row
\trowd\cellx3005\cellx9000 \pard\intbl c\cell d\cell\row
\pard\par}",
    );
    assert_eq!(widths.len(), 2, "{widths:?}");
    assert_eq!(spans, [[1, 1], [1, 1]]);
    assert_eq!(widths.iter().sum::<f32>(), 450.0);
}

/// `edges` as one table row, a cell for each.
fn rtf_row(edges: &[usize]) -> String {
    let cells: String = edges.iter().map(|e| format!(r"\cellx{e}")).collect();
    format!(r"\trowd{cells}\pard\intbl {}\row", r"x\cell ".repeat(edges.len()))
}

#[test]
fn table_grid_keeps_a_column_for_each_cell_of_the_widest_row() {
    // 64 evenly spaced edges: merging by a common gap halves them to 32 columns, too few for a
    // row of 33 or more cells, and the table lost its grid.
    let edges: Vec<usize> = (1..=64).map(|k| k * 100).collect();
    for cells in [33, 40, 50, 62] {
        let wide: Vec<usize> = edges.iter().copied().take(cells).chain([6400]).collect();
        let rest: Vec<usize> = edges.iter().copied().skip(cells - 1).collect();
        let rtf = format!(r"{{\rtf1\ansi {}{}\pard\par}}", rtf_row(&wide), rtf_row(&rest));
        let (widths, spans) = grid_of(rtf.as_bytes());
        assert!((cells + 1..=63).contains(&widths.len()), "{cells} cells, {} grid columns", widths.len());
        assert_eq!(spans[0].len(), cells + 1, "every cell is kept");
        assert_eq!(widths.iter().sum::<f32>(), 320.0, "the table keeps its 320 pt");
    }
}

#[test]
fn table_grid_keeps_narrow_columns_at_their_width() {
    // Columns under 6 pt that no row needs keep their 3 pt: import no longer widens them, so the
    // table keeps its 60 pt.
    let mut rtf = String::from(r"{\rtf1\ansi ");
    for k in 1..=20 {
        rtf.push_str(&rtf_row(&[k * 60, 1200]));
    }
    rtf.push_str(r"\pard\par}");
    let (widths, _) = grid_of(rtf.as_bytes());
    assert_eq!(widths, [3.0; 20], "{widths:?}");
    let d = import(rtf.as_bytes()).unwrap();
    let t = d.body.iter().find_map(|b| if let craft_wordmodel::Block::Table(t) = &**b { Some(t) } else { None }).unwrap();
    assert_eq!(t.grid.iter().sum::<f32>(), 60.0, "{:?}", t.grid);

    // A row that needs them keeps them, narrow as they are.
    let (widths, spans) = grid_of(format!(r"{{\rtf1\ansi {}\pard\par}}", rtf_row(&[60, 120, 180])).as_bytes());
    assert_eq!(widths, [3.0, 3.0, 3.0]);
    assert_eq!(spans, [[1, 1, 1]]);
}

#[test]
fn code_pages_from_ansicpg_and_font_charsets() {
    // The document's code page: Russian RTF as accounting systems write it.
    let f =
        parse(br"{\rtf1\ansi\ansicpg1251\deff0{\fonttbl{\f0 Times New Roman;}}\f0 \'cf\'f0\'e8\'e2\'e5\'f2, \'b8\'eb\'ea\'e0 \'b9 5\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:Привет, ёлка № 5"]);
    // Font charsets switch inside a Windows-1252 document: Western, Cyrillic, Central
    // European, then back to the first font.
    let f = parse(
        br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0 Arial;}{\f1\fcharset204 Arial CYR;}{\f2\fcharset238 Arial CE;}}\f0 caf\'e9 {\f1 \'c4\'e0} \f2 \'a3\'f3d\'9f \f0 na\'efve\par}",
    )
    .unwrap();
    assert_eq!(texts(&f), ["Normal:café Да Łódź naïve"]);
    // The default font's charset applies before any \f; an explicit \cpg wins over \fcharset.
    let f = parse(br"{\rtf1\ansi\deff1{\fonttbl{\f1\fcharset204 Times;}{\f2\fcharset0\cpg1253 Greek;}}\'cc\'e8\'f0 \f2 \'c1\'e2\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:Мир Αβ"]);
    // Raw 8-bit text (not escaped) follows the same code page.
    let f = parse(b"{\\rtf1\\ansi\\ansicpg1251 \xc4\xee\xec\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:Дом"]);
    // #1653: a Macintosh document (LibreOffice's fdo85889-mac.rtf) is Mac OS Roman, and so is
    // a font with the Mac charset in a Windows document.
    let f = parse(br"{\rtf1\mac \deff0{\fonttbl{\f0\fmodern Helvetica;}}\pard\f0\fs20 \'f1\'f2\'f3\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:ÒÚÛ"]);
    let f = parse(br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}{\f1\fcharset77 Geneva;}}caf\'e9 {\f1 caf\'8e \'d2ok\'d3}\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café café “ok”"]);
    // \fcharset255 is the standard OEM character set (CP437).
    let f = parse(br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}{\f1\fcharset255 Terminal;}}caf\'e9 {\f1 caf\'82}\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café café"]);
    // DOS documents: `\pc` is code page 437, `\pca` 850; a font can name one with `\cpg`.
    let f = parse(br"{\rtf1\pc\deff0{\fonttbl{\f0 Courier;}}caf\'82 \'a0 la carte\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café á la carte"]);
    let f = parse(br"{\rtf1\pca\deff0{\fonttbl{\f0 Courier;}{\f1\cpg437 Courier;}}\'9d {\f1 \'9d}\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:Ø ¥"]);
    // A code page number out of range is ignored, not truncated to another one.
    let f = parse(br"{\rtf1\ansi\ansicpg65973 caf\'e9\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café"]);
    // The OEM charset (255) is DOS code page 437, like 254.
    let f = parse(br"{\rtf1\ansi\deff0{\fonttbl{\f0\fcharset255 Courier New;}}\f0 caf\'82\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café"]);
}

/// #1653: the East Asian code pages (932 Shift-JIS, 936 GBK, 949 UHC, 950 Big5) decode their
/// bytes as a run, so a lead byte and its trail byte decode together, escaped or raw.
#[test]
fn east_asian_multibyte_code_pages() {
    // Japanese `\ansicpg932` (CP932: 日 = 93 fa, 本 = 96 7b, 語 = 8c ea).
    let f = parse(br"{\rtf1\ansi\ansicpg932 \'93\'fa\'96\'7b\'8c\'ea\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日本語"]);
    // Raw 8-bit text (not `\'hh`), and raw bytes mixed with one escaped byte: RTF can't carry a
    // raw `{`, `}` or `\`, so 本's trail byte 7b is written `\'7b` here.
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x8a\xbf\x8e\x9a\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:漢字"]);
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x93\xfa\x96\\'7b\x8c\xea\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日本語"]);
    // A font names the code page with `\fcharset128` or with `\cpg932`, and `\f0` selects it.
    let f = parse(br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fcharset128 MS Mincho;}}\f0 \'93\'fa\'96\'7b\'8c\'ea\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日本語"]);
    let f = parse(br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\cpg932 MS Mincho;}}\f0 \'93\'fa\'96\'7b\'8c\'ea\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日本語"]);
    // Raw 8-bit bytes in the font table (the font's name) decode in the document's code page.
    let d = import(b"{\\rtf1\\ansi\\ansicpg932\\deff0{\\fonttbl{\\f0\\fcharset128 \x96\xbe\x92\xa9;}}\\f0 x\\par}").unwrap();
    assert_eq!(d.styles.default_chr.font.as_deref(), Some("明朝"));
    // Korean `\ansicpg949` (UHC: 한국어 = c7 d1 b1 b9 be ee).
    let f = parse(br"{\rtf1\ansi\ansicpg949 \'c7\'d1\'b1\'b9\'be\'ee\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:한국어"]);
    // Simplified Chinese `\ansicpg936` (GBK: 中文 = d6 d0 ce c4).
    let f = parse(br"{\rtf1\ansi\ansicpg936 \'d6\'d0\'ce\'c4\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:中文"]);
    // Traditional Chinese `\ansicpg950` (Big5: 中文 = a4 a4 a4 e5).
    let f = parse(br"{\rtf1\ansi\ansicpg950 \'a4\'a4\'a4\'e5\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:中文"]);
    // `\uN?` escapes still decode alongside multibyte text (`\u26412?` is 本, its `?` fallback
    // skipped by `\uc1`).
    let f = parse(br"{\rtf1\ansi\ansicpg932 \'93\'fa\u26412?\'8c\'ea x\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日本語 x"]);
    // An invalid sequence decodes as U+FFFD, as Word writes it, and doesn't lose the rest.
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x93\\par after\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:\u{FFFD}", "Normal:after"]);
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x93\xfa\x93 x\x96\x8c\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日\u{FFFD} x膜"]);
}

/// The decoder never sniffs a BOM: the code page is named by `\ansicpg`, `\cpg` or `\fcharset`,
/// so a run that starts `EF BB BF` is a character pair and a lead byte, not a UTF-8 BOM (which
/// would switch the rest of the document to UTF-8 and garble it).
#[test]
fn a_bom_like_byte_triple_is_text_in_a_multibyte_code_page() {
    // GBK EF BB = 锘, then BF B5 = 康; UHC EF BB = 癤, then BF C0 = 오; Big5 EF BB = 嚜, then
    // BF 40 = 濃.
    let f = parse(br"{\rtf1\ansi\ansicpg936 \'ef\'bb\'bf\'b5\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:锘康"]);
    let f = parse(br"{\rtf1\ansi\ansicpg949 \'ef\'bb\'bf\'c0\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:癤오"]);
    let f = parse(br"{\rtf1\ansi\ansicpg950 \'ef\'bb\'bf\'40\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:嚜濃"]);
}

/// A multibyte run longer than any fixed buffer keeps every character: the streaming decoder
/// holds a lead byte and its trail byte together across decode steps instead of cutting the
/// character at a buffer size (the review's finding on the byte-capped flush).
#[test]
fn a_long_multibyte_run_never_splits_a_character() {
    let mut bytes = b"{\\rtf1\\ansi\\ansicpg932 ".to_vec();
    bytes.push(b'A');
    // 2048 × あ (CP932 82 a0) is 4096 bytes after the one ASCII byte: a fixed 4096-byte buffer
    // would flush with the last あ's lead byte in one step and its trail byte in the next.
    for _ in 0..2048 {
        bytes.extend_from_slice(&[0x82, 0xA0]);
    }
    bytes.extend_from_slice(b"\\par}");
    let f = parse(&bytes).unwrap();
    let expected: String = std::iter::once('A').chain((0..2048).map(|_| 'あ')).collect();
    assert_eq!(texts(&f), [format!("Normal:{expected}")]);
}

/// A lead byte with no trail byte at the end of the document becomes U+FFFD, as Word writes a
/// malformed sequence — the streaming decoder is finalised, not left holding it.
#[test]
fn an_incomplete_lead_byte_at_the_end_is_replacement() {
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x93}").unwrap();
    assert_eq!(texts(&f), ["Normal:\u{FFFD}"]);
}

/// #1653: a code page switch (`\f`, `\fcharset`, `\cpg`, `\ansicpg`), a group end and the end
/// of the document decode the multibyte bytes read so far, before the new code page applies.
#[test]
fn multibyte_code_page_switches_flush_pending_bytes() {
    // Japanese (932) → ASCII → Cyrillic (`\fcharset204` with `\cpg1251`): each run decodes in
    // its own code page, the last bytes before the switch included.
    let f = parse(
        br"{\rtf1\ansi\ansicpg932\deff0{\fonttbl{\f0 MS Mincho;}{\f1\fcharset204\cpg1251 Arial CYR;}}\f0 \'93\'fa\'96\'7b\'8c\'ea mixed \f1 \'cf\'f0\'e8\'e2\'e5\'f2\par}",
    )
    .unwrap();
    assert_eq!(texts(&f), ["Normal:日本語 mixed Привет"]);
    // A group end flushes: the group's 932 bytes decode before the outer 1252 text.
    let f = parse(br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0 Arial;}{\f1\fcharset128 MS Mincho;}}\f0 {\f1 \'93\'fa\'96\'7b\'8c\'ea}caf\'e9\par}")
        .unwrap();
    assert_eq!(texts(&f), ["Normal:日本語café"]);
    // An `\ansicpg` switch mid-document flushes too.
    let f = parse(br"{\rtf1\ansi\ansicpg932 \'93\'fa\ansicpg1251 \'cf\'f0\'e8\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:日При"]);
    // A run left open at the end of the document isn't lost.
    let f = parse(b"{\\rtf1\\ansi\\ansicpg932 \x93\xfa").unwrap();
    assert_eq!(texts(&f), ["Normal:日"]);
}

/// A Windows-1252 document (the default) reads exactly as before: high bytes one at a time.
#[test]
fn windows_1252_text_is_unchanged() {
    let f = parse(b"{\\rtf1\\ansi\\ansicpg1252 caf\xe9 na\xefve \x93quoted\x94 \\'80 5\\'b0\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:café naïve “quoted” € 5°"]);
    // No `\ansicpg`: the default is 1252; the byte values of an East Asian code page keep
    // their 1252 meaning.
    let f = parse(b"{\\rtf1\\ansi \xe9\\'92\\'93 \\'fa\\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:é’“ ú"]);
}

#[test]
fn shppict_imports_one_image_and_skips_legacy_duplicate() -> Result<(), String> {
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([40, 80, 160, 255]));
    let mut png = Vec::new();
    pixels.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
    let pict = format!("{{\\pict\\pngblip\\picwgoal1440\\pichgoal720 {hex}}}");
    // Also use a supported PNG as the legacy duplicate: it must still be skipped.
    for legacy in [format!("{{\\pict\\wmetafile8 {hex}}}"), pict.clone()] {
        for picture in [format!("{{\\*\\shppict{pict}}}"), pict.clone()] {
            let f = parse(format!("{{\\rtf1\\ansi Before{picture}{{\\nonshppict{legacy}}}After\\par}}").as_bytes())?;
            let images: Vec<_> = f
                .blocks
                .iter()
                .filter_map(|b| match b {
                    FBlock::Para(p) => Some(&p.inlines),
                    FBlock::Table(_) => None,
                })
                .flatten()
                .filter_map(|i| match i {
                    Inline::Image(img) => Some(img),
                    _ => None,
                })
                .collect();
            assert_eq!(images.len(), 1, "{picture}");
            let img = images.first().ok_or("missing picture")?;
            assert_eq!(img.data.as_ref(), &png);
            assert_eq!(img.ext, "png");
            assert_eq!((img.w, img.h), (72.0, 36.0));
            assert_eq!(texts(&f), vec!["Normal:BeforeAfter"]);
        }
    }
    // Recognizing shppict must not resurrect pictures inside skipped destinations.
    for dest in ["nonshppict", "unknown"] {
        let f = parse(format!("{{\\rtf1{{\\*\\{dest}{{\\*\\shppict{pict}}}}}Before\\par}}").as_bytes())?;
        assert_eq!(texts(&f), vec!["Normal:Before"]);
        assert!(f.blocks.iter().all(|b| match b {
            FBlock::Para(p) => p.inlines.iter().all(|i| !matches!(i, Inline::Image(_))),
            FBlock::Table(_) => false,
        }));
    }
    Ok(())
}

#[test]
fn unicode_in_info_bookmarks_and_field_instructions() {
    // #435: `\uN` (with its `\ucN` fallback skipped) decodes in every text destination.
    let rtf = br#"{\rtf1\ansi\uc1{\info{\title Caf\u233?}{\author Caf\u233\'3f}}{\*\bkmkstart caf\u233?}{\*\bkmkend caf\u233?}{\field{\*\fldinst{HYPERLINK "https://example.test/caf\u233?"}}{\fldrslt{link}}}\par Caf\u233?\par}"#;
    let f = parse(rtf).unwrap();
    assert_eq!(f.meta.title, "Café");
    assert_eq!(f.meta.author, "Café");
    let inl: Vec<&Inline> = f.blocks.iter().flat_map(|b| if let FBlock::Para(p) = b { p.inlines.iter().collect() } else { vec![] }).collect();
    assert!(inl.iter().any(|i| matches!(i, Inline::Anchor(n) if n == "café")), "{inl:?}");
    assert!(inl.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "link" && f.link.as_deref() == Some("https://example.test/café"))), "{inl:?}");
    assert_eq!(texts(&f).last().map(String::as_str), Some("Normal:Café"));
}

/// A hand-written RTF with tracked changes: Alice inserts "added ", Bob deletes "gone", and
/// "both" is inserted by Alice then deleted by Bob.
pub(crate) const TRACKED: &[u8] = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}{\*\revtbl {Unknown;}{Alice;}{Bob;}}
\pard Keep {\revised\revauth1\revdttm-1480361314 added }text{\deleted\revauthdel2\revdttmdel-2016341499  gone} end{\revised\revauth1\revdttm-1480361314\deleted\revauthdel2\revdttmdel-2016341499  both}.\par}";

/// A revision's (author, date).
type Stamp = (String, String);

/// (text, insertion (author, date), deletion (author, date)) of each run of the first paragraph.
fn tracked_runs(doc: &Document) -> Vec<(String, Option<Stamp>, Option<Stamp>)> {
    let rev = |i: Option<u32>, kind: craft_wordmodel::RevisionKind| {
        i.map(|i| {
            let r = doc.revisions.get(i as usize).unwrap();
            assert_eq!(r.kind, kind);
            (r.author.clone(), r.date.clone())
        })
    };
    let Some(craft_wordmodel::Block::Para(p)) = doc.body.first().map(|b| &**b) else { panic!("no paragraph") };
    p.run_ranges()
        .map(|(r, cp)| {
            (p.text[r].to_string(), rev(cp.ins, craft_wordmodel::RevisionKind::Insert), rev(cp.del, craft_wordmodel::RevisionKind::Delete))
        })
        .collect()
}

fn expected_tracked() -> Vec<(String, Option<(String, String)>, Option<(String, String)>)> {
    let a = Some(("Alice".to_string(), "2024-03-15T10:30:00Z".to_string()));
    let b = Some(("Bob".to_string(), "2025-01-02T08:05:00Z".to_string()));
    vec![
        ("Keep ".into(), None, None),
        ("added ".into(), a.clone(), None),
        ("text".into(), None, None),
        (" gone".into(), None, b.clone()),
        (" end".into(), None, None),
        (" both".into(), a, b),
        (".".into(), None, None),
    ]
}

#[test]
fn tracked_changes_import_with_authors_and_dates() {
    let doc = import(TRACKED).unwrap();
    assert_eq!(tracked_runs(&doc), expected_tracked());
    // One revision per (kind, author, date).
    assert_eq!(doc.revisions.len(), 2);
}

#[test]
fn tracked_changes_survive_export_and_import() {
    let doc = import(TRACKED).unwrap();
    let rtf = export(&doc);
    assert!(rtf.contains("{\\*\\revtbl {Unknown;}{Alice;}{Bob;}}"), "{rtf}");
    assert!(rtf.contains("\\deleted\\revauthdel2\\revdttmdel-2016341499"), "{rtf}");
    let back = import(rtf.as_bytes()).unwrap();
    assert_eq!(tracked_runs(&back), expected_tracked());
}

#[test]
fn plain_text_export_still_drops_deleted_text() {
    // Only RTF keeps the deletions: the shared flow for other formats leaves them out.
    let doc = import(TRACKED).unwrap();
    let flow = model::from_doc(&doc);
    assert_eq!(texts(&flow), vec!["Normal:Keep added text end."]);
}

#[test]
fn dttm_converts_to_and_from_iso() {
    assert_eq!(dttm_to_iso(-1480361314i32 as u32).as_deref(), Some("2024-03-15T10:30:00Z"));
    assert_eq!(dttm_to_iso(-2016341499i32 as u32).as_deref(), Some("2025-01-02T08:05:00Z"));
    assert_eq!(iso_to_dttm("2024-03-15T10:30:00Z"), Some(-1480361314i32 as u32));
    assert_eq!(iso_to_dttm("2025-01-02T08:05:59.123+02:00"), Some(-2016341499i32 as u32));
    assert_eq!(iso_to_dttm("2000-02-29T00:00:00Z").and_then(dttm_to_iso).as_deref(), Some("2000-02-29T00:00:00Z"));
    // Zero, out-of-range fields and impossible days are no date.
    assert_eq!(dttm_to_iso(0), None);
    assert_eq!(dttm_to_iso(13 << 16 | 1 << 11 | 100 << 20), None);
    assert_eq!(dttm_to_iso(2 << 16 | 30 << 11 | 101 << 20), None);
    assert_eq!(dttm_to_iso(1 << 16 | 1 << 11 | 100 << 20 | 60), None);
    assert_eq!(iso_to_dttm(""), None);
    assert_eq!(iso_to_dttm("1899-12-31T00:00:00Z"), None);
    assert_eq!(iso_to_dttm("2024-02-30T00:00:00Z"), None);
    assert_eq!(iso_to_dttm("2024-1é-01T00:00:00Z"), None);
    assert_eq!(iso_to_dttm("2024-03-15"), iso_to_dttm("2024-03-15T00:00:00Z"));
}

#[test]
fn hostile_revision_tables_and_indices() {
    // An author index past the table, a negative one, and a malformed table.
    let rtf = br"{\rtf1{\*\revtbl {Unknown;}{Ann}{;}{\b;}}{\revised\revauth99999999 a}{\deleted\revauthdel-5\revdttmdel4294967295 b}{\revised\revauth1 c}\par}";
    let doc = import(rtf).unwrap();
    let runs = tracked_runs(&doc);
    assert_eq!(runs.first().and_then(|r| r.1.clone()), Some(("Unknown".to_string(), String::new())));
    assert_eq!(runs.get(1).and_then(|r| r.2.clone()), Some(("Unknown".to_string(), String::new())));
    assert_eq!(runs.get(2).and_then(|r| r.1.clone()), Some(("Ann".to_string(), String::new())));
    // A huge table is capped, and indices past the cap are "Unknown".
    let mut rtf = String::from("{\\rtf1{\\*\\revtbl ");
    for i in 0..20_000 {
        rtf.push_str(&format!("{{A{i};}}"));
    }
    rtf.push_str("}{\\revised\\revauth15000 x}{\\revised\\revauth9999 y}\\par}");
    let doc = import(rtf.as_bytes()).unwrap();
    let runs = tracked_runs(&doc);
    assert_eq!(runs.first().and_then(|r| r.1.clone()).map(|a| a.0).as_deref(), Some("Unknown"));
    assert_eq!(runs.get(1).and_then(|r| r.1.clone()).map(|a| a.0).as_deref(), Some("A9999"));
    // Unterminated table and revision words outside the body never panic.
    for bad in [&br"{\rtf1{\*\revtbl {Al"[..], br"{\rtf1{\*\revtbl \revised\deleted{x}}y\par}", br"{\rtf1\revauth\revdttm\deleted"] {
        let _ = import(bad);
    }
}

#[test]
fn unicode_author_names_survive_import_and_round_trip() {
    // `\uN` in the author table: "José" and "Дмитрий" (not "Jos?" / "???????").
    let rtf = br"{\rtf1\uc1{\*\revtbl {Unknown;}{Jos\u233?;}{\u1044?\u1084?\u1080?\u1090?\u1088?\u1080?\u1081?;}}{\revised\revauth1 a}{\deleted\revauthdel2 b}\par}";
    let authors = |d: &Document| tracked_runs(d).into_iter().map(|r| (r.1.map(|a| a.0), r.2.map(|a| a.0))).collect::<Vec<_>>();
    let want = vec![(Some("José".to_string()), None), (None, Some("Дмитрий".to_string()))];
    let doc = import(rtf).unwrap();
    assert_eq!(authors(&doc), want);
    let back = import(export(&doc).as_bytes()).unwrap();
    assert_eq!(authors(&back), want);
}

#[test]
fn pard_keeps_revision_marks() {
    // Revision marks are character formatting: `\pard` resets paragraph formatting only.
    let rtf = br"{\rtf1{\*\revtbl {Unknown;}{Bob;}}\deleted\revauthdel1 gone\par\pard more\par}";
    let doc = import(rtf).unwrap();
    let Some(craft_wordmodel::Block::Para(p)) = doc.body.get(1).map(|b| &**b) else { panic!("no second paragraph") };
    assert_eq!(p.text, "more");
    let del = p.props_of_char(0).del.and_then(|i| doc.revisions.get(i as usize));
    assert_eq!(del.map(|r| (r.kind, r.author.as_str())), Some((craft_wordmodel::RevisionKind::Delete, "Bob")));
}

/// The body's paragraphs.
fn doc_paras(doc: &Document) -> Vec<&craft_wordmodel::Paragraph> {
    doc.body
        .iter()
        .filter_map(|b| match &**b {
            craft_wordmodel::Block::Para(p) => Some(p),
            _ => None,
        })
        .collect()
}

/// A document of `paras` with `revisions`.
fn doc_with(paras: Vec<craft_wordmodel::Paragraph>, revisions: Vec<craft_wordmodel::Revision>) -> Document {
    let mut doc = Document::new();
    doc.body = paras.into_iter().map(craft_wordmodel::para_block).collect();
    doc.revisions = revisions;
    doc
}

/// Kind, author and date of revision `i`.
fn rev_of(doc: &Document, i: Option<u32>) -> Option<(craft_wordmodel::RevisionKind, String, String)> {
    i.and_then(|i| doc.revisions.get(i as usize)).map(|r| (r.kind, r.author.clone(), r.date.clone()))
}

#[test]
fn character_formatting_change_round_trips() {
    use craft_wordmodel::props::{CharProps, PropChange};
    use craft_wordmodel::{Revision, RevisionKind};
    // "Bold" was made bold by Alice; before, it was plain italic.
    let old = CharProps { italic: Some(true), ..Default::default() };
    let cp = CharProps { bold: Some(true), fmt_change: PropChange::boxed(0, old), ..Default::default() };
    let doc =
        doc_with(vec![craft_wordmodel::Paragraph::with_text("Bold", cp)], vec![Revision::new(RevisionKind::Format, "Alice", "2024-03-15T10:30:00Z")]);
    let rtf = export(&doc);
    assert!(rtf.contains("\\crauth1\\crdate-1480361314"), "{rtf}");
    assert!(rtf.contains("{\\*\\oldcprops"), "{rtf}");
    let back = import(rtf.as_bytes()).unwrap();
    let paras = doc_paras(&back);
    let p = paras.first().unwrap();
    assert_eq!(p.text, "Bold");
    let cp = p.props_of_char(0);
    assert_eq!(cp.bold, Some(true));
    let change = cp.fmt_change.as_deref().expect("formatting change read back");
    assert_eq!(rev_of(&back, Some(change.rev)), Some((RevisionKind::Format, "Alice".into(), "2024-03-15T10:30:00Z".into())));
    assert_eq!(change.old.italic, Some(true));
    assert_ne!(change.old.bold, Some(true));
}

#[test]
fn a_tracked_format_change_on_hidden_text_keeps_the_old_style_hidden() {
    use craft_wordmodel::props::{CharProps, PropChange};
    use craft_wordmodel::{Revision, RevisionKind};
    // "Secret" was already hidden when Alice made it bold; it stays hidden.
    let old = CharProps { hidden: Some(true), ..Default::default() };
    let cp = CharProps { bold: Some(true), hidden: Some(true), fmt_change: PropChange::boxed(0, old), ..Default::default() };
    let doc = doc_with(
        vec![craft_wordmodel::Paragraph::with_text("Secret", cp)],
        vec![Revision::new(RevisionKind::Format, "Alice", "2024-03-15T10:30:00Z")],
    );
    let rtf = export(&doc);
    let back = import(rtf.as_bytes()).unwrap();
    let paras = doc_paras(&back);
    let p = paras.first().unwrap();
    let cp = p.props_of_char(0);
    assert_eq!(cp.hidden, Some(true), "{rtf}");
    let change = cp.fmt_change.as_deref().expect("formatting change read back");
    assert_eq!(change.old.hidden, Some(true), "{rtf}\nold={:?}", change.old);
}

#[test]
fn paragraph_formatting_change_round_trips() {
    use craft_wordmodel::props::{CharProps, ParaProps, PropChange};
    use craft_wordmodel::{Align, Revision, RevisionKind};
    // Bob centred a right-aligned paragraph.
    let mut p = craft_wordmodel::Paragraph::with_text("Centred", CharProps::default());
    p.props.align = Some(Align::Center);
    p.props.fmt_change = PropChange::boxed(0, ParaProps { align: Some(Align::Right), ..Default::default() });
    let doc = doc_with(vec![p], vec![Revision::new(RevisionKind::Format, "Bob", "2025-01-02T08:05:00Z")]);
    let rtf = export(&doc);
    assert!(rtf.contains("{\\*\\oldpprops"), "{rtf}");
    assert!(rtf.contains("\\prauth1\\prdate-2016341499"), "{rtf}");
    let back = import(rtf.as_bytes()).unwrap();
    let paras = doc_paras(&back);
    let p = paras.first().unwrap();
    assert_eq!(p.text, "Centred");
    assert_eq!(p.props.align, Some(Align::Center));
    let change = p.props.fmt_change.as_deref().expect("paragraph formatting change read back");
    assert_eq!(rev_of(&back, Some(change.rev)), Some((RevisionKind::Format, "Bob".into(), "2025-01-02T08:05:00Z".into())));
    assert_eq!(change.old.align, Some(Align::Right));
}

/// A tracked paragraph formatting change keeps the old formatting's widow control: a paragraph
/// that had it off keeps it off when the change is rejected, rather than the writer putting
/// `\widctlpar` in `\oldpprops` and turning it on.
#[test]
fn old_paragraph_formatting_keeps_its_widow_control() {
    use craft_wordmodel::props::{CharProps, ParaProps, PropChange};
    use craft_wordmodel::{Align, Revision, RevisionKind};
    // Bob centred a paragraph whose widow control was off before and after.
    let mut p = craft_wordmodel::Paragraph::with_text("Centred", CharProps::default());
    p.props.align = Some(Align::Center);
    p.props.widow_control = Some(false);
    p.props.fmt_change = PropChange::boxed(0, ParaProps { align: Some(Align::Right), widow_control: Some(false), ..Default::default() });
    let doc = doc_with(vec![p], vec![Revision::new(RevisionKind::Format, "Bob", "2025-01-02T08:05:00Z")]);
    let rtf = export(&doc);
    assert!(rtf.contains("{\\*\\oldpprops"), "{rtf}");
    let back = import(rtf.as_bytes()).unwrap();
    let p = doc_paras(&back)[0];
    assert_eq!(p.props.widow_control, Some(false), "the paragraph keeps widow control off");
    let change = p.props.fmt_change.as_deref().expect("paragraph formatting change read back");
    assert_eq!(change.old.widow_control, Some(false), "the old formatting keeps widow control off");
    assert_eq!(change.old.formatting().widow_control, Some(false), "Reject does not turn it on");
}

#[test]
fn paragraph_mark_revisions_round_trip() {
    use craft_wordmodel::props::CharProps;
    use craft_wordmodel::{Revision, RevisionKind};
    // Bob deleted the mark after "One" (joining it to "Two"); Alice inserted the one after "Two".
    let mut one = craft_wordmodel::Paragraph::with_text("One", CharProps::default());
    one.mark.del = Some(0);
    let mut two = craft_wordmodel::Paragraph::with_text("Two", CharProps::default());
    two.mark.ins = Some(1);
    let three = craft_wordmodel::Paragraph::with_text("Three", CharProps::default());
    let doc = doc_with(
        vec![one, two, three],
        vec![
            Revision::new(RevisionKind::Delete, "Bob", "2025-01-02T08:05:00Z"),
            Revision::new(RevisionKind::Insert, "Alice", "2024-03-15T10:30:00Z"),
        ],
    );
    let rtf = export(&doc);
    let back = import(rtf.as_bytes()).unwrap();
    let paras = doc_paras(&back);
    let texts: Vec<&str> = paras.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts.get(..3), Some(&["One", "Two", "Three"][..]), "{rtf}");
    let marks: Vec<_> = paras.iter().take(3).map(|p| (rev_of(&back, p.mark.ins), rev_of(&back, p.mark.del))).collect();
    assert_eq!(
        marks,
        vec![
            (None, Some((RevisionKind::Delete, "Bob".into(), "2025-01-02T08:05:00Z".into()))),
            (Some((RevisionKind::Insert, "Alice".into(), "2024-03-15T10:30:00Z".into())), None),
            (None, None),
        ],
        "{rtf}"
    );
}

#[test]
fn paragraph_that_was_a_list_item_gets_its_old_list_back_on_reject() {
    use model::{FmtChange, ListInfo};
    // Alice took the paragraph out of a numbered list: it is no list item now, but was one.
    let mark = RevMark { author: "Alice".into(), date: "2024-03-15T10:30:00Z".into(), id: None };
    let old = Para { list: Some(ListInfo { ordered: true, level: 0, start: 1, ..Default::default() }), ..Default::default() };
    let mut item = Para { fmt_change: Some(Box::new(FmtChange { mark, old })), ..Default::default() };
    item.push_text("Item", &Fmt::default());
    let flow = Flow { blocks: vec![FBlock::Para(item)], meta: Meta::default() };
    let doc = model::to_doc(&flow);
    let paras = doc_paras(&doc);
    let p = paras.first().unwrap();
    assert!(p.props.numbering.is_none());
    let change = p.props.fmt_change.as_deref().expect("change kept");
    assert!(change.old.formatting().numbering.is_some(), "Reject restores the list");
}

#[test]
fn numbered_item_made_bulleted_gets_its_numbered_list_back_on_reject() {
    use model::{FmtChange, ListInfo};
    let mark = RevMark { author: "Alice".into(), date: "2024-03-15T10:30:00Z".into(), id: None };
    let old = Para { list: Some(ListInfo { ordered: true, level: 0, start: 1, ..Default::default() }), ..Default::default() };
    let mut item = Para {
        list: Some(ListInfo { ordered: false, level: 0, start: 1, ..Default::default() }),
        fmt_change: Some(Box::new(FmtChange { mark, old })),
        ..Default::default()
    };
    item.push_text("Item", &Fmt::default());
    let flow = Flow { blocks: vec![FBlock::Para(item)], meta: Meta::default() };
    let doc = model::to_doc(&flow);
    let paras = doc_paras(&doc);
    let p = paras.first().unwrap();
    let change = p.props.fmt_change.as_deref().expect("change kept");
    let (now, was) = (p.props.numbering.unwrap(), change.old.formatting().numbering.unwrap());
    assert_ne!(now.num, was.num, "the old list is a list of its own");
}

#[test]
fn heading_formatting_change_has_no_style_formatting_in_the_old_formatting() {
    // A heading's runs repeat its style's bold and size; the old formatting does too.
    let rtf = br"{\rtf1{\stylesheet{\s0 Normal;}{\s1 heading 1;}}{\*\revtbl {Unknown;}{Alice;}}
\pard\s1\b\fs32 {\i\crauth1{\*\oldcprops \plain\b\fs32}Head}\par}";
    let doc = import(rtf).unwrap();
    let paras = doc_paras(&doc);
    let cp = paras.first().unwrap().props_of_char(0);
    let old = cp.fmt_change.as_deref().map(|c| c.old.clone()).expect("change kept");
    assert_eq!((old.bold, old.size), (cp.bold, cp.size));
}

/// The text runs of `rtf`'s paragraphs, in order, with their formatting.
fn text_runs(rtf: &[u8]) -> Vec<(String, Fmt)> {
    let f = parse(rtf).unwrap();
    f.blocks
        .iter()
        .filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None })
        .flat_map(|p| p.inlines.iter())
        .filter_map(|i| if let Inline::Text(t, f) = i { Some((t.clone(), f.clone())) } else { None })
        .collect()
}

/// The formatting of the run whose text is `t`.
fn run_fmt<'a>(runs: &'a [(String, Fmt)], t: &str) -> &'a Fmt {
    runs.iter().find(|r| r.0 == t).map(|r| &r.1).unwrap_or_else(|| panic!("no run {t:?} in {runs:?}"))
}

#[test]
fn heading_runs_are_compared_with_the_files_heading_style() {
    // Word writes resolved values: a 13 pt bold Heading 2 has `\b\fs26` in its stylesheet
    // entry and on its runs. Only what differs from the entry is direct formatting.
    let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Times New Roman;}}{\stylesheet{\ql \f0\fs24 Normal;}
{\s2\ql \keepn\outlinelevel1 \b\fs26 \sbasedon0 \snext0 heading 2;}{\s3\ql \keepn\b0\fs24 \sbasedon0 \snext0 heading 3;}}
\pard\s2\b\fs26 Head\par
\pard\s2\b\fs40 Big\par
\pard\s3\b\fs24 Bolded\par}";
    let runs = text_runs(rtf);
    let head = run_fmt(&runs, "Head");
    assert_eq!((head.size, head.bold), (None, false));
    let big = run_fmt(&runs, "Big");
    assert_eq!((big.size, big.bold), (Some(20.0), false));
    // Heading 3 isn't bold in this file: the bold is the user's.
    let bolded = run_fmt(&runs, "Bolded");
    assert_eq!((bolded.size, bolded.bold), (None, true));
}

#[test]
fn a_style_chain_without_a_size_has_rtfs_default_size() {
    // The entries carry formatting words but no `\fs`: the style's size is RTF's 12 pt.
    let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Times New Roman;}}{\stylesheet{\s0\f0 Normal;}{\s2\sbasedon0\b heading 2;}}
\pard\s2\b\fs24 Twelve\par
\pard\s2\b\fs40 Twenty\par}";
    let runs = text_runs(rtf);
    let twelve = run_fmt(&runs, "Twelve");
    assert_eq!((twelve.size, twelve.bold), (None, false));
    let twenty = run_fmt(&runs, "Twenty");
    assert_eq!((twenty.size, twenty.bold), (Some(20.0), false));
}

#[test]
fn a_code_paragraph_round_trips_without_a_direct_code_font() {
    // WordCraft's Code entry has no `\f` (the code font is on the paragraph): the code font
    // stands in for the style's.
    let mut code = Para { kind: Kind::Code, ..Default::default() };
    code.push_text("let x", &Fmt::default());
    let flow = Flow { blocks: vec![FBlock::Para(code)], meta: Meta::default() };
    let rtf = export(&model::to_doc(&flow));
    let runs = text_runs(rtf.as_bytes());
    let f = run_fmt(&runs, "let x");
    assert_eq!((f.size, f.bold, f.code, f.font.as_deref()), (None, false, false, None), "{rtf}");
}

#[test]
fn a_stylesheet_entry_without_a_number_is_normal() {
    // An entry without `\sN` is style 0; it doesn't replace the entry before it.
    let rtf = br"{\rtf1\ansi{\stylesheet{\s2\b\fs26 heading 2;}{\b0\fs30 Normal;}}
\pard\s2\b\fs26 Head\par
\pard\s2\b\fs30 Other\par}";
    let runs = text_runs(rtf);
    let head = run_fmt(&runs, "Head");
    assert_eq!((head.size, head.bold), (None, false));
    let other = run_fmt(&runs, "Other");
    assert_eq!((other.size, other.bold), (Some(15.0), false));
}

#[test]
fn pard_inside_oldcprops_keeps_the_words_before_it() {
    let doc = import(br"{\rtf1{\*\revtbl {Unknown;}{Alice;}}{\b{\*\oldcprops \i\crauth1\pard\b0}x}\par}").unwrap();
    let paras = doc_paras(&doc);
    let cp = paras.first().unwrap().props_of_char(0);
    let c = cp.fmt_change.as_deref().expect("change kept");
    assert_eq!(c.old.italic, Some(true));
    assert_ne!(c.old.bold, Some(true));
    assert_eq!(rev_of(&doc, Some(c.rev)).map(|r| r.1).as_deref(), Some("Alice"));
}

#[test]
fn a_section_break_under_a_deletion_has_a_deleted_mark() {
    let rtf = br"{\rtf1{\*\revtbl {Unknown;}{Bob;}}\deleted\revauthdel1 one\sect\pard\plain two\par}";
    let doc = import(rtf).unwrap();
    let paras = doc_paras(&doc);
    assert_eq!(paras.first().map(|p| p.text.as_str()), Some("one"));
    assert_eq!(rev_of(&doc, paras.first().and_then(|p| p.mark.del)).map(|r| r.1).as_deref(), Some("Bob"));
}

#[test]
fn hostile_formatting_revisions_never_panic() {
    let text = |rtf: &[u8]| import(rtf).map(|d| doc_paras(&d).iter().map(|p| p.text.clone()).collect::<Vec<_>>());
    // Old properties without an author: the text is kept and nothing else appears.
    assert_eq!(text(br"{\rtf1{\*\oldcprops \b}x\par}").unwrap().first().map(String::as_str), Some("x"));
    // Huge and negative indices and dates.
    let doc =
        import(br"{\rtf1{\b\crauth2147483647\crdate4294967295{\*\oldcprops \i}x}\pard\prauth-5\prdate4294967295{\*\oldpprops \qc}y\par}").unwrap();
    let paras = doc_paras(&doc);
    let author = |i: Option<u32>| rev_of(&doc, i).map(|r| r.1);
    assert_eq!(paras.first().map(|p| p.text.as_str()), Some("xy"));
    assert_eq!(author(paras.first().and_then(|p| p.props_of_char(0).fmt_change.as_deref().map(|c| c.rev))).as_deref(), Some("Unknown"));
    // Structure inside old properties is ignored: no paragraphs, cells or text come from it.
    assert_eq!(text(br"{\rtf1\pard{\*\oldpprops \pard\qc\par\cell\row\trowd\cellx100 junk}z\par}").unwrap().first().map(String::as_str), Some("z"));
    assert_eq!(text(br"{\rtf1{\b\crauth1{\*\oldcprops {\*\oldcprops \i}\par x}y}\par}").unwrap().first().map(String::as_str), Some("y"));
    // Border words in old properties don't edit the cell border being defined.
    let f = parse(br"{\rtf1\ansi\trowd\clbrdrt\brdrs\brdrw10{\*\oldpprops \brdrdb\brdrw120\brdrcf1}\cellx2000\pard\intbl a\cell\row}").unwrap();
    let FBlock::Table(t) = &f.blocks[0] else { panic!() };
    let top = t.rows[0][0].borders.and_then(|b| b.top).unwrap();
    assert_eq!((top.style, top.width, top.color), (craft_wordmodel::props::BorderStyle::Single, 0.5, None));
    // Unterminated groups and deep nesting.
    for bad in [
        &br"{\rtf1\pard\prauth1\prdate5{\*\oldpprops \pard\qc"[..],
        br"{\rtf1{\crauth1{\*\oldcprops \b",
        br"{\rtf1\crauth\crdate\prauth\prdate{\*\oldcprops}{\*\oldpprops}",
    ] {
        let _ = import(bad);
    }
    let mut deep = String::from("{\\rtf1\\crauth1");
    for _ in 0..20_000 {
        deep.push_str("{\\*\\oldcprops \\b");
    }
    deep.push_str(" x\\par}");
    let _ = import(deep.as_bytes());
}

#[test]
fn sections_keep_their_page_columns_numbering_and_headers() {
    // A4 portrait → landscape restarting at 1 with its own header → continuous two columns
    // → portrait. A `\sectd` inside a footer group is the footer's, not the body's.
    let rtf = br"{\rtf1\ansi\paperw11906\paperh16838\margl1134\margr1134
\sectd\headery708\footery708
{\header \pard One head\par}
{\footer \pard Page {\field{\*\fldinst PAGE}{\fldrslt 1}}\sectd\par}
\pard First\par\sect
\sectd\lndscpsxn\pgwsxn16838\pghsxn11906\headery708\pgnrestart\pgnstarts1\pgnlcrm\titlepg
{\header \pard Two head\par}
{\headerf \pard Two first\par}
{\footer \pard Two foot\sectd\lndscpsxn\par}
\pard Second\par
\trowd\cellx2000\pard\intbl cell\cell\row
\pard{\sect}
\sectd\lndscpsxn\pgwsxn16838\pghsxn11906\headery708\sbknone\pgnrestart\cols2\colsx567\linebetcol
\pard Third\sect
\sectd\headery708\sbkodd
\pard Fourth\par}";
    let d = import(rtf).unwrap();
    let secs = d.sections();
    assert_eq!(secs.len(), 4, "{secs:?}");
    let s: Vec<&craft_wordmodel::SectionProps> = secs.iter().map(|(_, s)| *s).collect();
    assert_section_geometry(&s);
    assert_section_breaks_and_layout(&s);
    assert_section_headers_and_footers(&d, &s);
    assert_section_body_boundaries(&d, &secs);
    assert_section_page_defaults();
}

fn assert_section_geometry(s: &[&craft_wordmodel::SectionProps]) {
    // Page size and orientation; the document's margins apply to every section.
    for (i, land) in [(0, false), (1, true), (2, true), (3, false)] {
        assert_eq!(s[i].landscape, land, "section {i}");
        let (w, h) = if land { (841.9, 595.3) } else { (595.3, 841.9) };
        assert!((s[i].page_w - w).abs() < 0.1 && (s[i].page_h - h).abs() < 0.1, "section {i}: {} x {}", s[i].page_w, s[i].page_h);
        assert!((s[i].margin_left - 56.7).abs() < 0.1, "section {i}");
        assert!((s[i].header - 35.4).abs() < 0.1, "section {i}");
    }
}

fn assert_section_breaks_and_layout(s: &[&craft_wordmodel::SectionProps]) {
    use craft_wordmodel::section::{NumFormat, SectionStart};
    assert_eq!(
        s.iter().map(|s| s.start).collect::<Vec<_>>(),
        [SectionStart::NextPage, SectionStart::NextPage, SectionStart::Continuous, SectionStart::OddPage]
    );
    // Columns.
    assert_eq!(s[2].columns.count, 2);
    assert!((s[2].columns.space - 28.35).abs() < 0.01 && s[2].columns.separator);
    assert_eq!(s[0].columns.count, 1);
    assert_eq!(s[3].columns.count, 1);
    // Page numbering: restart at 1 (lower roman) in 2 and 3; section 4 carries on.
    assert_eq!(s.iter().map(|s| s.page_num_start).collect::<Vec<_>>(), [None, Some(1), Some(1), None]);
    assert_eq!(s[1].page_num_format, NumFormat::LowerRoman);
    assert_eq!(s[0].page_num_format, NumFormat::Decimal);
    assert!(!s[0].title_page && s[1].title_page && !s[3].title_page);
}

fn assert_section_headers_and_footers(d: &craft_wordmodel::Document, s: &[&craft_wordmodel::SectionProps]) {
    let text = |id: Option<u32>| {
        let p = id.and_then(|id| d.parts.get(&id)).unwrap();
        p.blocks
            .iter()
            .filter_map(|b| if let craft_wordmodel::Block::Para(p) = &**b { Some(p.text.clone()) } else { None })
            .collect::<Vec<_>>()
            .join("|")
    };
    assert_eq!(text(s[0].headers.default), "One head");
    assert!(text(s[0].footers.default).starts_with("Page"));
    assert_eq!(text(s[1].headers.default), "Two head");
    assert_eq!(text(s[1].headers.first), "Two first");
    assert_eq!(text(s[1].footers.default), "Two foot");
    assert!(s[0].headers.first.is_none());
    for i in [2, 3] {
        assert_eq!((s[i].headers, s[i].footers), Default::default(), "section {i}");
    }
}

fn assert_section_body_boundaries(d: &craft_wordmodel::Document, secs: &[(usize, &craft_wordmodel::SectionProps)]) {
    // Each section ends on its own paragraph, after the text it holds.
    let body_text = |i: usize| match d.body.get(i).map(|b| &**b) {
        Some(craft_wordmodel::Block::Para(p)) => p.text.clone(),
        _ => "<table>".into(),
    };
    assert_eq!(body_text(secs[0].0 - 1), "First");
    assert_eq!(body_text(secs[1].0 - 1), "<table>");
    assert_eq!(body_text(secs[2].0), "Third");
    assert_eq!(body_text(secs[3].0), "Fourth");
}

fn assert_section_page_defaults() {
    // A landscape document default doesn't turn a section that gives its own portrait page.
    let d = import(br"{\rtf1\ansi\paperw16838\paperh11906\landscape\sectd a\sect\sectd\pgwsxn11906\pghsxn16838 b\par}").unwrap();
    let secs = d.sections();
    assert_eq!(secs.len(), 2);
    assert!(secs[0].1.landscape && secs[0].1.page_w > secs[0].1.page_h, "{:?}", secs[0].1);
    assert!(!secs[1].1.landscape && secs[1].1.page_w < secs[1].1.page_h, "{:?}", secs[1].1);
}

#[test]
fn export_keeps_a_single_sections_formatting() {
    use craft_wordmodel::SectionProps;
    let mut d = craft_wordmodel::Document::from_text("a\nb");
    d.last_section = SectionProps { title_page: true, ..Default::default() };
    d.last_section.columns.count = 2;
    d.last_section.columns.space = 20.0;
    let back = import(export(&d).as_bytes()).unwrap();
    assert_eq!(back.sections().len(), 1);
    assert_eq!(back.last_section.columns.count, 2);
    assert!(back.last_section.title_page);
}

#[test]
fn export_keeps_a_section_that_ends_the_body() {
    use craft_wordmodel::{Block, SectionProps};
    let mut d = craft_wordmodel::Document::from_text("a\nb");
    let s1 = SectionProps { landscape: true, page_w: 792.0, page_h: 612.0, ..Default::default() };
    if let Some(Block::Para(p)) = d.body.get_mut(1).map(std::sync::Arc::make_mut) {
        p.section = Some(Box::new(s1));
    }
    d.last_section.columns.count = 3;
    let back = import(export(&d).as_bytes()).unwrap();
    let secs = back.sections();
    assert_eq!(secs.len(), 2);
    assert!(secs[0].1.landscape);
    assert_eq!(secs[1].1.columns.count, 3);
}

#[test]
fn rejects_non_rtf() {
    assert!(parse(b"hello").is_err());
    assert!(parse(b"{\\rtf1").is_ok());
}

#[test]
fn escapes() {
    assert_eq!(esc("a{b}\\c\té😀"), "a\\{b\\}\\\\c\\tab \\u233?\\u-10179?\\u-8704?");
    assert_eq!(esc("col1\u{000E}col2"), "col1\\column col2");
}

#[test]
fn column_break_import() {
    let f = parse(br"{\rtf1\ansi \pard a\column b\par}").unwrap();
    assert_eq!(texts(&f), ["Normal:a\u{000E}b"]);
}

#[test]
fn variable_columns_ignore_invalid_indexes_and_story_local_words() {
    let rtf = br"{\rtf1\ansi
\sectd\cols2\colsx600\linebetcol\colno1\colw3000\colsr720\colno46\colw500\colsr500\colno2\colw5640
{\header \colno1\colw9000\colsr50 Head\par}
{\footer \colno2\colw8000 Foot\par}
First\column Second\sect
\sectd\sbknone\cols2\colsx720 Equal left\column Equal right\par}";
    let imported = import(rtf).unwrap();
    let sections = imported.sections();
    assert_eq!(sections.len(), 2);
    assert!(sections[0].1.headers.default.is_some() && sections[0].1.footers.default.is_some());
    let written = export(&imported);
    assert!(written.contains("\\colno1\\colw3000\\colsr720\\colno2\\colw5640\\colsr0"), "{written}");
    assert_eq!(written.matches("\\colno").count(), 2);

    for doc in [imported, import(written.as_bytes()).unwrap()] {
        let sections = doc.sections();
        assert_eq!(sections.len(), 2);
        let first = sections[0].1;
        assert_eq!(first.columns.widths, [(150.0, 36.0), (282.0, 0.0)]);
        assert_eq!((first.columns.count, first.columns.space, first.columns.separator), (2, 30.0, true));
        let second = sections[1].1;
        assert!(second.columns.widths.is_empty());
        assert_eq!((second.columns.count, second.columns.space, second.columns.separator), (2, 36.0, false));
        assert_eq!(second.start, craft_wordmodel::section::SectionStart::Continuous);
    }
}

/// A link with a quote in it survives export and import: the writer stores it as `%22`.
#[test]
fn a_quote_in_a_link_round_trips() {
    let rtf = br#"{\rtf1\ansi{\field{\*\fldinst{HYPERLINK "http://a.b/x%22y"}}{\fldrslt{link}}}\par}"#;
    let link = |d: &Document| d.body.iter().find_map(|b| b.as_para()?.runs.iter().find_map(|r| r.props.link.clone()));
    let d = import(rtf).unwrap();
    assert_eq!(link(&d).as_deref(), Some(r#"http://a.b/x"y"#));
    let exported = export(&d);
    assert!(exported.contains("x%22y"), "{exported}");
    assert_eq!(link(&import(exported.as_bytes()).unwrap()).as_deref(), Some(r#"http://a.b/x"y"#));
}

/// Backslashes in a link survive export and import, a trailing one and two in a row too.
#[test]
fn backslashes_in_a_link_round_trip() {
    let link = |d: &Document| d.body.iter().find_map(|b| b.as_para()?.runs.iter().find_map(|r| r.props.link.clone()));
    for target in [r"docs\", r"a\\b", r"..\up\f.doc"] {
        let mut d = import(br#"{\rtf1\ansi{\field{\*\fldinst{HYPERLINK "x"}}{\fldrslt{link}}}\par}"#).unwrap();
        for b in d.body.iter_mut() {
            if let craft_wordmodel::Block::Para(p) = std::sync::Arc::make_mut(b) {
                p.runs.iter_mut().filter(|r| r.props.link.is_some()).for_each(|r| r.props.link = Some(target.into()));
            }
        }
        assert_eq!(link(&d).as_deref(), Some(target));
        let exported = export(&d);
        assert_eq!(link(&import(exported.as_bytes()).unwrap()).as_deref(), Some(target), "{exported}");
    }
}

#[test]
fn distributed_alignment_round_trips() {
    let rtf = br"{\rtf1\ansi\pard\qd Distributed\par\pard\qj Justified\par}";
    let flow = parse(rtf).unwrap();
    let p0 = match &flow.blocks[0] {
        FBlock::Para(p) => p.align,
        _ => panic!("expected para"),
    };
    let p1 = match &flow.blocks[1] {
        FBlock::Para(p) => p.align,
        _ => panic!("expected para"),
    };
    assert_eq!(p0, Some(Align::Distribute));
    assert_eq!(p1, Some(Align::Justify));

    let doc = import(rtf).unwrap();
    let exported = export(&doc);
    assert!(exported.contains("\\qd"), "expected \\qd in: {exported}");
    assert!(exported.contains("\\qj"), "expected \\qj in: {exported}");
}

#[test]
fn rtf_backslash_space_and_special_breaks() {
    let rtf = br"{\rtf1\ansi A\ B\~C\zwbo D\softline E\softpage F\par}";
    let doc = import(rtf).unwrap();
    let p = doc.body.first().unwrap().as_para().unwrap();
    assert_eq!(p.text, "A\u{00A0}B\u{00A0}C\u{200B}D\nE\u{000C}F");
}

#[test]
fn compound_borders_round_trip() {
    use craft_wordmodel::props::BorderStyle;
    let lines = [
        ("brdrtnthsg", BorderStyle::ThinThickSmallGap),
        ("brdrthtnsg", BorderStyle::ThickThinSmallGap),
        ("brdrtnthtnsg", BorderStyle::ThinThickThinSmallGap),
        ("brdrtnthmg", BorderStyle::ThinThickMediumGap),
        ("brdrthtnmg", BorderStyle::ThickThinMediumGap),
        ("brdrtnthtnmg", BorderStyle::ThinThickThinMediumGap),
        ("brdrtnthlg", BorderStyle::ThinThickLargeGap),
        ("brdrthtnlg", BorderStyle::ThickThinLargeGap),
        ("brdrtnthtnlg", BorderStyle::ThinThickThinLargeGap),
    ];
    let body: String = lines.iter().map(|(w, _)| format!("\\pard\\brdrt\\{w}\\brdrw30 {w}\\par\n")).collect();
    let rtf = format!("{{\\rtf1\\ansi\n{body}}}");
    let tops = |d: &craft_wordmodel::Document| -> Vec<Option<BorderStyle>> {
        d.body
            .iter()
            .filter_map(|b| b.as_para())
            .filter(|p| !p.plain_text().is_empty())
            .map(|p| p.props.borders.and_then(|b| b.top).map(|t| t.style))
            .collect()
    };
    let want: Vec<Option<BorderStyle>> = lines.iter().map(|(_, s)| Some(*s)).collect();
    let d = import(rtf.as_bytes()).unwrap();
    assert_eq!(tops(&d), want);
    let back = import(export(&d).as_bytes()).unwrap();
    assert_eq!(tops(&back), want);
}

/// Original RTF: only the previous paragraph properties carry spacing and borders.
fn prior_layout_document(words: &str) -> Document {
    let rtf = format!(
        r"{{\rtf1\ansi{{\colortbl;\red17\green89\blue203;}}{{\*\revtbl{{Unknown;}}{{Alice;}}}}
\pard\qc\prauth1\prdate-2014675576{{\*\oldpprops\pard\ql{words}}}Changed\par\pard\ql Neighbor\par}}"
    );
    import(rtf.as_bytes()).unwrap()
}

fn prior_props(doc: &Document) -> &craft_wordmodel::props::ParaProps {
    &doc.body[0].as_para().unwrap().props.fmt_change.as_deref().unwrap().old
}

/// Imported old exact spacing below the supported minimum retains the exact rule on save.
#[test]
fn prior_exact_spacing_below_the_supported_minimum_keeps_its_rule() {
    use craft_wordmodel::props::LineSpacing;
    for value in [0.0, 0.01, 0.05, 0.65, 0.7] {
        let mut doc = prior_layout_document("");
        let craft_wordmodel::Block::Para(p) = Arc::make_mut(&mut doc.body[0]) else { panic!("expected paragraph") };
        p.props.fmt_change.as_deref_mut().unwrap().old.line_spacing = Some(LineSpacing::Exactly(value));
        for _ in 0..2 {
            doc = import(export(&doc).as_bytes()).unwrap();
            assert_eq!(prior_props(&doc).line_spacing, Some(LineSpacing::Exactly(0.7)), "{value}");
            assert_eq!(doc.body[0].as_para().unwrap().props.line_spacing, None);
            assert_eq!(doc.body[1].as_para().unwrap().text, "Neighbor");
        }
    }
}

/// Prior visible borders stay inside oldpprops and retain their colour and geometry.
#[test]
fn saving_keeps_prior_paragraph_borders() {
    let mut doc = prior_layout_document(r"\brdrt\brdrs\brdrw20\brdrcf1\brdrr\brdrdb\brdrw30\brdrcf1");
    let expected = prior_props(&doc).borders;
    let borders = expected.unwrap();
    assert_eq!(borders.top.unwrap().color, Some(Rgb(17, 89, 203)));
    assert_eq!(borders.top.unwrap().width, 1.0);
    assert_eq!(borders.top.unwrap().space, 0.0);
    assert!(borders.right.is_some());
    for _ in 0..2 {
        doc = import(export(&doc).as_bytes()).unwrap();
        assert_eq!(prior_props(&doc).borders, expected);
        assert_eq!(doc.body[0].as_para().unwrap().props.borders, None, "old borders stay out of the current paragraph");
        assert_eq!(doc.body[1].as_para().unwrap().props.borders, None);
    }
}

#[test]
fn metadata_creation_date_ignores_other_date_destinations() {
    let flow = parse(br"{\rtf1\ansi{\info{\creatim\yr2026{\revtim\yr1999}{\b\mo11}\dy19}}Body}").unwrap();
    assert_eq!(flow.meta.created, "2026-11-19T00:00:00Z");
    assert_eq!(texts(&flow), ["Normal:Body"]);
}

#[test]
fn metadata_text_controls_keep_punctuation_and_use_the_selected_font_code_page() {
    let flow =
        parse(br"{\rtf1\ansi{\fonttbl{\f0\fcharset0 Arial;}{\f1\fcharset204 Cyrillic;}}{\info{\title A\emdash {\f1 \'e0\plain \'e0}}}\f0 Body}")
            .unwrap();
    assert_eq!(flow.meta.title, "A—аà");
    assert_eq!(texts(&flow), ["Normal:Body"]);
}

/// The character properties of the run holding byte `at` of the paragraph's text.
fn props_at(p: &craft_wordmodel::Paragraph, at: usize) -> CharProps {
    let mut from = 0;
    for r in &p.runs {
        if at < from + r.len {
            return r.props.clone();
        }
        from += r.len;
    }
    CharProps::default()
}

/// The first paragraph of the body.
fn first_para(d: &Document) -> &craft_wordmodel::Paragraph {
    d.body.iter().find_map(|b| b.as_para()).expect("a paragraph")
}

#[test]
fn hidden_text_stays_in_the_paragraph_marked_hidden_through_a_save() {
    let d = import(br"{\rtf1\ansi Alpha {\v Beta }Gamma\par}").unwrap();
    for d in [d.clone(), import(export(&d).as_bytes()).unwrap()] {
        let p = first_para(&d);
        assert_eq!(p.text, "Alpha Beta Gamma");
        assert_eq!(props_at(p, 7).hidden, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 1).hidden, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 12).hidden, Some(true), "{:?}", p.runs);
    }
}

/// The hidden state ends with the hidden run, even when the visible run after it has the same
/// formatting.
#[test]
fn hidden_state_ends_before_a_visible_run_with_the_same_formatting() {
    let d = import(br"{\rtf1\ansi\pard {\v Beta }Gamma\par}").unwrap();
    for d in [d.clone(), import(export(&d).as_bytes()).unwrap()] {
        let p = first_para(&d);
        assert_eq!(p.text, "Beta Gamma");
        assert_eq!(props_at(p, 1).hidden, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 7).hidden, Some(true), "{:?}", p.runs);
    }
}

/// A run in a monospaced font keeps its font.
#[test]
fn a_run_in_a_monospaced_font_keeps_its_font() {
    use craft_wordmodel::props::CharProps;
    let doc = doc_with(
        vec![craft_wordmodel::Paragraph::with_text("code", CharProps { font: Some("Courier New".into()), ..Default::default() })],
        Vec::new(),
    );
    let rtf = export(&doc);
    assert!(rtf.contains("Courier New"), "{rtf}");
}

/// A picture in a run hidden by its character style stays out of the saved file, as one in
/// directly hidden text does: the writer has no hidden state for a picture, so it would show.
#[test]
fn a_picture_in_a_style_hidden_run_is_not_exported() -> Result<(), String> {
    use craft_wordmodel::styles::{Style, StyleKind};
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([40, 80, 160, 255]));
    let mut png = Vec::new();
    pixels.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
    let src = format!("{{\\rtf1\\ansi Vis A {{\\pict\\pngblip\\picwgoal1440\\pichgoal720 {hex}}} B End\\par}}");
    let d = import(src.as_bytes())?;
    assert!(export(&d).contains("\\pict"), "a visible picture is written");
    let mut p = first_para(&d).clone();
    for r in &mut p.runs {
        r.props.style = Some("Hidden".into());
    }
    let mut styles = (*d.styles).clone();
    styles.upsert(Style {
        id: "Hidden".into(),
        name: "Hidden".into(),
        kind: StyleKind::Character,
        chr: CharProps { hidden: Some(true), ..Default::default() },
        ..Default::default()
    });
    let mut doc = d.clone();
    doc.body = vec![craft_wordmodel::para_block(p)];
    doc.styles = std::sync::Arc::new(styles);
    let rtf = export(&doc);
    assert!(rtf.contains("\\v "), "the hidden text is written as hidden: {rtf}");
    assert!(!rtf.contains("\\pict"), "the hidden picture is not written: {rtf}");
    Ok(())
}

#[test]
fn hidden_text_does_not_leak_into_following_mixed_formatting() {
    let d = import(br"{\rtf1\ansi\pard {\b Alpha }{\v\i Beta }{\b Gamma }Delta\par}").unwrap();
    for d in [d.clone(), import(export(&d).as_bytes()).unwrap()] {
        let p = first_para(&d);
        assert_eq!(p.text, "Alpha Beta Gamma Delta");
        assert_eq!(props_at(p, 7).hidden, Some(true), "{:?}", p.runs);
        assert_eq!(props_at(p, 7).italic, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 1).hidden, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 12).hidden, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 12).italic, Some(true), "{:?}", p.runs);
        assert_ne!(props_at(p, 18).hidden, Some(true), "{:?}", p.runs);
    }
}

/// A tracked change that is not a font change does not record one on a monospaced run.
#[test]
fn a_tracked_change_on_a_monospaced_run_records_no_font_change() {
    use craft_wordmodel::props::PropChange;
    use craft_wordmodel::{Revision, RevisionKind};
    let rev = vec![Revision::new(RevisionKind::Format, "Alice", "2024-03-15T10:30:00Z")];
    let cp = CharProps {
        bold: Some(true),
        font: Some("Consolas".into()),
        fmt_change: PropChange::boxed(0, CharProps { font: Some("Consolas".into()), ..Default::default() }),
        ..Default::default()
    };
    let rtf = export(&doc_with(vec![craft_wordmodel::Paragraph::with_text("mono", cp)], rev));
    let start = rtf.find("\\oldcprops").expect("old properties");
    let old = &rtf[start..start + rtf[start..].find('}').expect("group end")];
    assert!(!old.contains("\\f"), "the old properties say nothing of the font: {rtf}");
    assert!(!rtf.contains("Courier New"), "{rtf}");
}

/// A note reference in hidden text is not exported with its note.
#[test]
fn a_footnote_in_hidden_text_is_not_exported() {
    let mut d = import(br"{\rtf1\ansi A{\super\chftn}{\footnote\pard\plain\fs20 {\super\chftn} SECRET\par} B\par}").unwrap();
    assert!(export(&d).contains("SECRET"), "a visible note is written");
    let mut p = first_para(&d).clone();
    for r in &mut p.runs {
        r.props.hidden = Some(true);
    }
    d.body = vec![craft_wordmodel::para_block(p)];
    let rtf = export(&d);
    assert!(!rtf.contains("SECRET") && !rtf.contains("\\footnote"), "{rtf}");
}

/// Exact raises and lowers are positions, not superscript/subscript: `\up10` and `\dn8` carry
/// `w:position` 5 and -4 points, while `\super`/`\sub` stay vertical alignment (#7132).
/// A run's props by its text (the run containing the needle), via `run_ranges` — `props_at` on
/// the needle's first byte can land on the previous run's boundary.
#[test]
fn up_and_dn_are_positions_not_superscript() {
    let d = import(br"{\rtf1\ansi {\up10 Raised} {\dn8 Lowered} {\super Super} {\sub Sub}}").unwrap();
    let p = d.body[0].as_para().unwrap();
    let props = |needle: &str| -> craft_wordmodel::props::CharProps {
        p.run_ranges().find(|(r, _)| p.text[r.clone()].contains(needle)).map(|(_, props)| props.clone()).expect(needle)
    };
    let raised = props("Raised");
    assert_eq!(raised.position, Some(5.0), "{raised:?}");
    assert_eq!(raised.vert_align, None, "a raise is not superscript");
    let lowered = props("Lowered");
    assert_eq!(lowered.position, Some(-4.0), "{lowered:?}");
    assert_eq!(lowered.vert_align, None, "a lower is not subscript");
    assert_eq!(props("Super").vert_align, Some(craft_wordmodel::props::VertAlign::Superscript), "super stays superscript");
    assert_eq!(props("Sub").vert_align, Some(craft_wordmodel::props::VertAlign::Subscript), "sub stays subscript");
}

/// A bare `\up` or `\dn` (no parameter) defaults to six half-points — the same ±3 pt raise
/// `\super`/`\sub` produce — while `\up0`/`\dn0` stay resets.
#[test]
fn bare_up_and_dn_default_to_three_points() {
    let d = import(br"{\rtf1\ansi {\up Raised} {\dn Dropped} {\up0 Flat}}").unwrap();
    let p = d.body[0].as_para().unwrap();
    let props = |needle: &str| -> craft_wordmodel::props::CharProps {
        p.run_ranges().find(|(r, _)| p.text[r.clone()].contains(needle)).map(|(_, props)| props.clone()).expect(needle)
    };
    assert_eq!(props("Raised").position, Some(3.0), "{:?}", props("Raised"));
    assert_eq!(props("Dropped").position, Some(-3.0), "{:?}", props("Dropped"));
    assert_eq!(props("Flat").position, None, "{:?}", props("Flat"));
}

/// `\nosupersub` returns an exact raise or lower to the baseline, as it did when `\up`/`\dn`
/// were read as superscript/subscript.
#[test]
fn nosupersub_clears_an_exact_baseline_shift() {
    let d = import(br"{\rtf1\ansi\up10 Raised\nosupersub Flat \dn8 Lowered\nosupersub Back}").unwrap();
    let p = d.body[0].as_para().unwrap();
    let props = |needle: &str| -> craft_wordmodel::props::CharProps {
        p.run_ranges().find(|(r, _)| p.text[r.clone()].contains(needle)).map(|(_, props)| props.clone()).expect(needle)
    };
    assert_eq!(props("Raised").position, Some(5.0), "{:?}", props("Raised"));
    assert_eq!(props("Flat").position, None, "{:?}", props("Flat"));
    assert_eq!(props("Lowered").position, Some(-4.0), "{:?}", props("Lowered"));
    assert_eq!(props("Back").position, None, "{:?}", props("Back"));
}
