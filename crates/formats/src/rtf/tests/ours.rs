//! What the shared reader and writer do not do, or do in another way.

use wordcraft_doc::fill::Fill;
use wordcraft_doc::para::{Anchor, Float, FloatAlign, NoteKind, ShapeKind, Wrap};
use wordcraft_doc::props::{Align, CharProps, LineSpacing, Rgb, TextColor, VMerge, VertAlign};
use wordcraft_doc::section::{NumFormat, SectionStart};
use wordcraft_doc::{Block, Document, InlineObject, Paragraph, PartKind, StyleKind, Table};

/// A file whose words are all it means, as those of Word.
fn read(rtf: &str) -> Document {
    crate::rtf::import(rtf.as_bytes()).unwrap()
}

/// `body` in a file with a table of fonts, one of colours and three styles.
fn file(body: &str) -> String {
    format!(
        r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0\froman Times New Roman;}}{{\f1\fswiss Arial;}}}}{{\colortbl;\red255\green0\blue0;\red0\green0\blue255;}}{{\stylesheet{{\s0 Normal;}}{{\s1\sb240\sa120\outlinelevel0\f1\fs32\b\sbasedon0 heading 1;}}{{\*\cs10\additive\b\cf1 Strong;}}}}{body}}}"
    )
}

fn write(doc: &Document) -> String {
    crate::rtf::export(doc).unwrap()
}

fn again(doc: &Document) -> Document {
    read(&write(doc))
}

fn paras(doc: &Document) -> Vec<&Paragraph> {
    doc.body.iter().filter_map(|block| if let Block::Para(p) = &**block { Some(p) } else { None }).collect()
}

fn tables(doc: &Document) -> Vec<&Table> {
    doc.body.iter().filter_map(|block| if let Block::Table(t) = &**block { Some(t) } else { None }).collect()
}

/// The words of the first letters of a paragraph.
fn first(p: &Paragraph) -> &CharProps {
    &p.runs.first().unwrap().props
}

/// Those of the letter that is at `at`.
fn at(p: &Paragraph, at: usize) -> &CharProps {
    let mut end = 0;
    let run = p.runs.iter().find(|run| {
        end += run.len;
        at < end
    });
    &run.unwrap().props
}

/// What is written of a document without what every writing changes: its number and its hour.
fn settled(doc: &Document) -> String {
    let mut text = write(doc);
    for word in ["{\\revtim", "{\\creatim"] {
        while let Some(at) = text.find(word) {
            let end = at + text[at..].find('}').unwrap() + 1;
            text.replace_range(at..end, "");
        }
    }
    if let Some(at) = text.find("\\version") {
        let end = at + text[at..].find('}').unwrap();
        text.replace_range(at..end, "");
    }
    text
}

#[test]
fn styles_of_letters_are_kept_and_their_letters_name_them() {
    let doc = read(&file(r"\pard\plain Plain {\cs10\b\cf1 strong} and {\cs10\b\i\cf1 slanted}\par"));
    let strong = doc.styles.find("Strong").unwrap();
    assert_eq!((strong.kind, strong.chr.bold, strong.chr.color), (StyleKind::Character, Some(true), Some(TextColor::Rgb(Rgb(255, 0, 0)))));
    let p = paras(&doc)[0];
    // what the style says is not said again
    assert_eq!(p.runs[1].props, CharProps { style: Some(strong.id.clone()), ..CharProps::default() });
    assert_eq!(p.runs[3].props, CharProps { style: Some(strong.id.clone()), italic: Some(true), ..CharProps::default() });
    let back = again(&doc);
    assert_eq!(back.styles.find("Strong").unwrap().chr, strong.chr);
    assert_eq!(paras(&back)[0].runs, p.runs);
}

#[test]
fn a_wrap_word_makes_no_frame_and_a_frame_takes_the_wrap_of_its_words() {
    // Word writes \wrapdefault on every paragraph, framed or not: such a paragraph is no frame,
    // and its space before is kept (a frame in a table cell lost it)
    let plain = read(&file(r"\pard\wrapdefault\sb100 Plain\par\pard\overlay\sb100 Also\par"));
    let [a, b] = paras(&plain)[..] else { panic!("{:?}", plain.body) };
    assert_eq!((a.props.frame.is_none(), b.props.frame.is_none()), (true, true));
    assert_eq!((a.props.space_before, b.props.space_before), (Some(5.0), Some(5.0)));
    // a frame gets the wrap whichever of its words comes first
    let framed = read(&file(r"\pard\wrapdefault\absw1000\dfrmtxt100 Before\par\pard\absw1000\overlay Overlaid\par\pard\absw1000 Plain frame\par"));
    let wraps: Vec<Option<&str>> = paras(&framed).iter().map(|p| p.props.frame.as_ref().map(|f| f.wrap.as_str())).collect();
    assert_eq!(wraps, [Some("auto"), Some("none"), Some("around")]);
}

#[test]
fn a_frame_word_the_reader_does_not_use_makes_no_frame() {
    // \absnoovrlp and \posrelh start like frame words but the reader does not use them: the
    // paragraphs they are in must stay unframed, and only the \absw paragraph is a frame
    let doc = read(&file(r"\pard\sb100 Plain\par\pard\absnoovrlp Overlap word\par\pard\posrelh Relative\par\pard\absw1000 Frame\par"));
    let frames: Vec<bool> = paras(&doc).iter().map(|p| p.props.frame.is_some()).collect();
    assert_eq!(frames, [false, false, false, true]);
}

#[test]
fn what_the_words_do_not_say_is_the_default_and_in_files_of_libreoffice_as_in_the_style() {
    let body = r"\pard\plain\s1 Said nothing\par\pard\plain\s1\sb240\sa120\f1\fs32\b Said all\par";
    let word = read(&file(body));
    let [bare, whole] = paras(&word)[..] else { panic!("{:?}", word.body) };
    assert_eq!((bare.props.space_before, bare.props.space_after), (Some(0.0), Some(0.0)));
    assert_eq!((first(bare).bold, first(bare).size, first(bare).font.as_deref()), (Some(false), Some(12.0), Some("Times New Roman")));
    assert_eq!((whole.props.space_before, whole.props.space_after, first(whole)), (None, None, &CharProps::default()));
    // the level of a heading is its style's either way
    assert!(word.styles.resolve_para(&bare.props).outline_level == Some(0));

    let office = read(&file(&format!(r"{{\*\generator LibreOffice/25.8.4.2$Linux_X86_64;}}{body}")));
    let bare = paras(&office)[0];
    assert_eq!((bare.props.space_before, bare.props.space_after, first(bare)), (None, None, &CharProps::default()));
}

#[test]
fn a_heading_has_the_level_of_its_name_and_a_style_on_it_may_have_none() {
    let doc = read(
        r"{\rtf1{\stylesheet{\s0 Normal;}{\s2\b\sbasedon0 heading 2;}{\s3\b\sbasedon2 Contents;}{\s4\b\outlinelevel1\sbasedon2 Below;}}\pard\plain\s2\b Two\par\pard\plain\s2\b\outlinelevel9 None\par}",
    );
    let level = |name: &str| {
        let id = doc.styles.find(name).unwrap().id.clone();
        doc.styles.resolve_para(&wordcraft_doc::ParaProps { style: Some(id), ..Default::default() }).outline_level
    };
    assert_eq!([level("heading 2"), level("Contents"), level("Below")], [Some(1), None, Some(1)]);
    let [two, none] = paras(&doc)[..] else { panic!("{:?}", doc.body) };
    assert_eq!(doc.styles.resolve_para(&two.props).outline_level, Some(1));
    assert_eq!(doc.styles.resolve_para(&none.props).outline_level, None);
    let back = again(&doc);
    assert_eq!(back.styles.resolve_para(&paras(&back)[1].props).outline_level, None);
}

#[test]
fn a_field_has_the_look_of_its_code() {
    let doc =
        read(&file(r#"\pard\plain At {\field{\*\fldinst {\b\cf2 DATE \\@ "d MMM"}}{\fldrslt {\i 5 Dec}}} noon {\field{\*\fldinst {\i PAGE}}}\par"#));
    let p = paras(&doc)[0];
    let look = |wanted: fn(&InlineObject) -> bool| {
        let (place, _) = p.objects_with_offsets().find(|(_, object)| wanted(object)).unwrap();
        at(p, place).clone()
    };
    let start = look(|object| matches!(object, InlineObject::FieldStart { .. }));
    assert_eq!((start.bold, start.color), (Some(true), Some(TextColor::Rgb(Rgb(0, 0, 255)))));
    // the number of a page that was never shown
    assert_eq!(look(|object| matches!(object, InlineObject::Field { .. })).italic, Some(true));
    assert_eq!(settled(&again(&doc)), settled(&doc));
}

#[test]
fn the_numbers_of_endnotes_are_small_roman_ones_unless_the_words_say_others() {
    let format = |words: &str| read(&file(&format!("{words}\\pard\\plain A\\par"))).settings.endnote_pr.num_fmt;
    assert_eq!([format(r"\aftnnrlc"), format(r"\aftnnar"), format("")], [None, Some(NumFormat::Decimal), None]);
    let doc = again(&read(&file(r"\aftnnar\sectd\saftnnar\pard\plain A\par")));
    assert_eq!((doc.settings.endnote_pr.num_fmt, doc.last_section.endnote_pr.num_fmt), (Some(NumFormat::Decimal), Some(NumFormat::Decimal)));
}

#[test]
fn the_room_inside_a_cell_is_kept() {
    // Word says that above with the word of the left side, and the other way round
    let all = r"\clpadl20\clpadfl3\clpadt40\clpadft3\clpadb60\clpadfb3\clpadr80\clpadfr3";
    let doc =
        read(&file(&format!(r"\trowd\trgaph108{all}\cellx3000\clpadt100\clpadft3\cellx6000\pard\plain\intbl A\cell B\cell\row\pard\plain\par")));
    let cells = |doc: &Document| tables(doc)[0].rows[0].cells.iter().map(|c| (c.props.margins, c.props.partial_margins)).collect::<Vec<_>>();
    let expected = [(Some([1.0, 2.0, 3.0, 4.0]), None), (None, Some([None, Some(5.0), None, None]))];
    assert_eq!(cells(&doc), expected);
    assert_eq!(cells(&again(&doc)), expected);
}

#[test]
fn a_table_ends_where_the_words_say_when_the_next_stands_elsewhere() {
    let row = |first: &str, words: &str| format!(r"\trowd{first}{words}\cellx3000\pard\plain\intbl A\cell\row");
    let two = |words: &str| {
        let body = format!(r"{}{}\pard\plain\par", row(r"\irow0\lastrow", r"\trftsWidth3\trwWidth3000"), row(r"\irow0\lastrow", words));
        tables(&read(&file(&body))).iter().map(|t| t.rows.len()).collect::<Vec<_>>()
    };
    assert_eq!(two(r"\trqc\trftsWidth3\trwWidth3000"), [1, 1]);
    // the rows of some files all say that they are the first and the last one
    assert_eq!(two(r"\trftsWidth3\trwWidth3000"), [2]);
}

#[test]
fn the_lines_around_a_page_are_as_far_from_its_text_as_they_say() {
    let words = r"\sectd\pgwsxn12240\pghsxn15840\marglsxn1440\margrsxn1440\margtsxn1440\margbsxn1440\pgbrdrt\brdrs\brdrw20\brsp480\pgbrdrl\brdrs\brdrw20\brsp1200";
    let lines = |doc: &Document| {
        let b = doc.last_section.page_borders.unwrap();
        (b.top.unwrap().space, b.left.unwrap().space)
    };
    let from_text = read(&file(&format!(r"{words}\pgbrdropt32\pard\plain A\par")));
    assert_eq!(lines(&from_text), (24.0, 60.0));
    let doc = read(&file(&format!(r"{words}\pard\plain A\par")));
    // the document has them from the edges
    assert_eq!(lines(&doc), (48.0, 12.0));
    assert_eq!(lines(&again(&doc)), (48.0, 12.0));
}

#[test]
fn a_page_is_turned_only_when_the_section_does_not_say_its_size() {
    let page = |words: &str| {
        let s = read(&file(&format!(r"{words}\pard\plain A\par"))).last_section.clone();
        (s.page_w, s.page_h)
    };
    assert_eq!(page(r"\paperw12240\paperh15840\landscape"), (792.0, 612.0));
    assert_eq!(page(r"\paperw15840\paperh12240\landscape"), (792.0, 612.0));
    // a page that is turned but not wide, as some documents have it
    let mut doc = read(&file(r"\pard\plain A\par"));
    (doc.last_section.page_w, doc.last_section.page_h, doc.last_section.landscape) = (612.0, 792.0, true);
    let back = again(&doc);
    assert_eq!((back.last_section.page_w, back.last_section.page_h), (612.0, 792.0));
}

#[test]
fn a_text_that_goes_into_another_document_says_its_look() {
    let styles = r"{\stylesheet{\s0\sa200\f1\fs20 Normal;}{\s1\sbasedon0\qc\sb120\f1\fs40\b\cf1 heading 1;}}";
    let text = r"\pard\plain\s1\qc\sb120\sa200\f1\fs40\b\cf1 Title\par\pard\plain\s0\sa200\f1\fs20 Text {\i more}\par";
    let bytes = [r"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}{\f1 Georgia;}}{\colortbl;\red200\green0\blue0;}", styles, text, "}"].concat();
    let whole = crate::rtf::import(bytes.as_bytes()).unwrap();
    assert_eq!(whole.body[0].as_para().unwrap().runs[0].props, wordcraft_doc::props::CharProps::default());
    let doc = crate::rtf::import_to_insert(bytes.as_bytes()).unwrap();
    let (title, text) = (doc.body[0].as_para().unwrap(), doc.body[1].as_para().unwrap());
    let letters = &title.runs[0].props;
    assert_eq!((letters.font.as_deref(), letters.size, letters.bold), (Some("Georgia"), Some(20.0), Some(true)));
    assert_eq!(letters.color, Some(TextColor::Rgb(Rgb(200, 0, 0))));
    assert_eq!((title.props.align, title.props.space_before, title.props.space_after), (Some(Align::Center), Some(6.0), Some(10.0)));
    assert_eq!((text.runs[0].props.italic, text.runs[1].props.italic, text.runs[1].props.size), (None, Some(true), Some(10.0)));
    assert_eq!((text.props.align, text.props.line_spacing), (None, Some(LineSpacing::Multiple(1.0))));
}

#[test]
fn what_may_be_changed_in_a_document_is_kept() {
    for mode in ["trackedChanges", "comments", "forms", "readOnly"] {
        let mut doc = read(&file(r"\pard\plain A\par"));
        assert_eq!(doc.settings.protection, None);
        doc.settings.protection = Some(mode.to_string());
        assert_eq!(again(&doc).settings.protection.as_deref(), Some(mode));
    }
    // one that is said and not in force
    assert_eq!(read(&file(r"\readprot\enforceprot0\pard\plain A\par")).settings.protection, None);
}

#[test]
fn what_is_behind_the_pages_is_kept() {
    let mut doc = read(&file(r"\pard\plain A\par"));
    let png = {
        let mut bytes = Vec::new();
        let image = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 220, 240]));
        image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    };
    doc.media.insert("image1.png".into(), std::sync::Arc::new(png));
    let settings = &mut doc.settings;
    settings.page_color = Some(Rgb(255, 250, 240));
    settings.page_picture = Some(wordcraft_doc::PagePicture { media: "image1.png".into(), fill_type: "tile".into(), title: String::new() });
    settings.watermark =
        Some(wordcraft_doc::Watermark { text: "COPY — 2".into(), diagonal: true, size: Some([400.0, 90.0]), ..Default::default() });
    let back = again(&doc);
    let (is, was) = (&back.settings, &doc.settings);
    assert_eq!((is.page_color, is.page_picture.as_ref().unwrap().fill_type.as_str()), (was.page_color, "tile"));
    // a picture alone gives the page no colour
    let mut bare = doc.clone();
    (bare.settings.page_color, bare.settings.watermark) = (None, None);
    for kind in ["frame", "center", "tile"] {
        bare.settings.page_picture.as_mut().unwrap().fill_type = kind.into();
        let is = again(&bare).settings;
        assert_eq!((is.page_color, is.page_picture.unwrap().fill_type.as_str(), is.watermark), (None, kind, None));
    }
    let (is, was) = (is.watermark.as_ref().unwrap(), was.watermark.as_ref().unwrap());
    assert_eq!((&is.text, &is.font, is.color, is.diagonal, is.semitransparent, is.size), (&was.text, &was.font, was.color, true, true, was.size));
    // it is in a header of its own, once
    assert_eq!(write(&doc).matches("gtextUNICODE").count(), 1);
}

#[test]
fn numbers_of_many_digits_halves_of_letters_and_utf_8_are_read() {
    let texts = |doc: &Document| paras(doc).iter().map(|p| p.text.clone()).collect::<Vec<_>>();
    let doc = read(&file(r"\pard\plain\fs000000000000040 Large\par\pard\plain\fs99999999999999999999 All\par"));
    assert_eq!((texts(&doc), first(paras(&doc)[0]).size), (vec!["Large".to_string(), "All".to_string()], Some(20.0)));
    // half a letter goes with the half after it, and with no other
    let doc = read(&file(r"\pard\plain a\u-10179?b\par\pard\plain\u-10179?\u-8704?\par\pard\plain\u-10179?\par\pard\plain c\par"));
    assert_eq!(texts(&doc), ["a\u{FFFD}b", "\u{1F600}", "\u{FFFD}", "c"]);
    // they may be in two groups, each with its look
    let doc = read(&file(r"\pard\plain a{\b\u-10179?}{\b\u-8704?}b{\u-10179?}c\par"));
    assert_eq!(texts(&doc), ["a\u{1F600}b\u{FFFD}c"]);
    // a document in UTF-8, whose font has the plain letters of Windows
    let utf8 = r"{\rtf1\ansi\ansicpg65001\deff0{\fonttbl{\f0\fcharset0 Arial;}{\f1\fcharset204 Arial Cyr;}}\pard\plain\f0 \'c3\'a9 é ñ\par\pard\plain\f1 \'e6\par}";
    assert_eq!(texts(&read(utf8)), ["é é ñ", "ж"]);
    // and one that says that of its letters
    let own = utf8.replace(r"\f0\fcharset0 Arial", r"\f0\fcharset0\cpg1252 Arial").replace(r"\'c3\'a9 é ñ", r"\'e9");
    assert_eq!(texts(&read(&own)), ["é", "ж"]);
}

/// The shapes of a document: what they are, their left, top, width and height, and their look.
fn drawn(doc: &Document) -> Vec<(ShapeKind, [f32; 4], Option<Rgb>, Option<Rgb>)> {
    let objects = paras(doc).into_iter().flat_map(|p| &p.objects);
    let shapes = objects.filter_map(|object| match object {
        InlineObject::Shape { kind, w, h, float, stroke, fill, .. } => {
            let fill = fill.as_ref().and_then(|fill| if let Fill::Solid { color, .. } = fill { Some(*color) } else { None });
            Some((*kind, [float.x, float.y, *w, *h], *stroke, fill))
        }
        _ => None,
    });
    shapes.collect()
}

#[test]
fn the_drawings_of_word_95_are_read() {
    let doc = read(&file(concat!(
        r"\pard\plain Before {\*\do\dobxpage\dobypara\dodhgt8192\dptxbx\dptxbxmar72{\dptxbxtext\pard\plain In the box\par}\dpx1440\dpy720\dpxsize2880\dpysize1440",
        r"\dpfillbgcr255\dpfillbgcg255\dpfillbgcb0\dpfillpat1\dplinew30\dplinecor0\dplinecog0\dplinecob255}after\par",
        r"\pard\plain Group {\*\do\dobxcolumn\dobypara\dodhgt8193\dpgroup\dpcount3\dpx1000\dpy200\dpxsize4000\dpysize2000",
        r"\dprect\dpx0\dpy0\dpxsize2000\dpysize1000\dpfillpat0\dpfillbgcr1\dplinew15\dplinecor255\dplinecog0\dplinecob0",
        r"\dpellipse\dpx2000\dpy1000\dpxsize2000\dpysize1000\dplinehollow\dpfillbggray128\dpfillpat1",
        r"\dpline\dpptx2000\dppty0\dpptx0\dppty1000\dpx0\dpy0\dpxsize2000\dpysize1000\dplinew15\dplinecor0\dplinecog0\dplinecob0",
        r"\dpendgroup\dpx0\dpy0\dpxsize0\dpysize0}\par",
        r"\pard\plain Nothing {\*\do\dobxcolumn\dobypara\dodhgt1}here\par",
        r"\pard\plain Last {\*\do\dobxcolumn\dpx200\dpy400\dpxsize600\dpysize800\dprect}\par",
    )));
    let texts: Vec<&str> = paras(&doc).iter().map(|p| p.text.trim_matches('\u{FFFC}')).collect();
    assert_eq!(texts[2], "Nothing here");
    let shapes = drawn(&doc);
    let blue = Some(Rgb(0, 0, 255));
    assert_eq!(shapes[0], (ShapeKind::TextBox, [72.0, 36.0, 144.0, 72.0], blue, Some(Rgb(255, 255, 0))));
    assert_eq!(shapes[1], (ShapeKind::Rectangle, [50.0, 10.0, 100.0, 50.0], Some(Rgb(255, 0, 0)), None));
    assert_eq!(shapes[2], (ShapeKind::Ellipse, [150.0, 60.0, 100.0, 50.0], None, Some(Rgb(128, 128, 128))));
    assert_eq!((shapes[3].0, shapes[3].1, shapes.len()), (ShapeKind::Line, [50.0, 10.0, 100.0, 50.0], 5));
    assert_eq!(shapes[4].1, [10.0, 20.0, 30.0, 40.0], "its place before what it is");
    let objects: Vec<_> = paras(&doc).into_iter().flat_map(|p| &p.objects).collect();
    let InlineObject::Shape { float, story: Some(story), stroke_width, .. } = objects[0] else { panic!("no box") };
    assert_eq!((float.h_rel, float.v_rel, float.wrap), (Anchor::Page, Anchor::Paragraph, Wrap::InFrontOfText));
    assert_eq!((doc.parts[story].blocks[0].as_para().unwrap().text.as_str(), *stroke_width), ("In the box", 1.5));
    let InlineObject::Shape { float, .. } = objects[3] else { panic!("no line") };
    assert!(float.flip_h && !float.flip_v);
    // one that another copies is that one
    let twice = r"\pard\plain{\shp{\*\shpinst\shpleft0\shptop0\shpright200\shpbottom200{\sp{\sn shapeType}{\sv 1}}}{\shprslt{\*\do\dprect\dpxsize200\dpysize200}}}\par";
    assert_eq!(drawn(&read(&file(twice))).len(), 1);
}

#[test]
fn a_picture_that_is_cut_and_one_on_the_page_are_said_for_both_programs() {
    let png = {
        let mut bytes = Vec::new();
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 20, 40]));
        image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    };
    let picture = |crop: [f32; 4], float: Float| {
        let mut doc = read(&file(r"\pard\plain\par"));
        doc.media.insert("image1.png".into(), std::sync::Arc::new(png.clone()));
        let object =
            InlineObject::Image { media: "image1.png".into(), w: 90.0, h: 60.0, alt: String::new(), float, crop, fx: Default::default(), ole: None };
        let mut p = Paragraph::default();
        p.insert_object(0, object, &CharProps::default()).unwrap();
        doc.body = vec![wordcraft_doc::para_block(p)];
        doc
    };
    let of = |doc: &Document| match &paras(doc)[0].objects[..] {
        [InlineObject::Image { w, h, crop, float, .. }] => ([*w, *h], *crop, float.clone()),
        other => panic!("{other:?}"),
    };
    let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.06);
    let cut = [0.25, 0.1, 0.0, 0.3];
    for (crop, words) in [([0.0; 4], r"\picscalex100\picscaley100"), (cut, r"\picscalex200\picscaley200")] {
        let doc = picture(crop, Float { wrap: Wrap::Inline, ..Float::default() });
        assert!(write(&doc).contains(words));
        let (size, is, _) = of(&again(&doc));
        assert!(near(&size, &[90.0, 60.0]) && near(&is, &crop), "{size:?} {is:?}");
    }
    let on_page = Float { wrap: Wrap::Square, h_rel: Anchor::Page, v_rel: Anchor::Margin, x: 40.0, y: 30.0, ..Float::default() };
    let doc = picture([0.0; 4], on_page);
    assert!(write(&doc).contains(r"\shpbxpage\shpbxignore\shpbymargin\shpbyignore\shpwr2"));
    let (size, _, float) = of(&again(&doc));
    assert!(near(&[size[0], size[1], float.x, float.y], &[90.0, 60.0, 40.0, 30.0]), "{size:?} {float:?}");
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Page, Anchor::Margin));
    // no word is for the other margins: what stands in one is measured from the paper
    let in_margins = Float {
        wrap: Wrap::Square,
        h_rel: Anchor::RightMargin,
        v_rel: Anchor::BottomMargin,
        h_align: Some(FloatAlign::End),
        y: 5.0,
        ..Float::default()
    };
    let doc = picture([0.0; 4], in_margins);
    let page = &doc.last_section;
    let (_, _, float) = of(&again(&doc));
    assert!(near(&[float.x, float.y], &[page.page_w - 90.0, page.page_h - page.margin_bottom + 5.0]), "{float:?}");
    assert_eq!((float.h_rel, float.v_rel, float.h_align), (Anchor::Page, Anchor::Page, None));
}

#[test]
fn only_a_group_says_its_place_in_words() {
    let sp = |name: &str, value: i32| format!(r"{{\sp{{\sn {name}}}{{\sv {value}}}}}");
    let member = |kind: i32, at: [i32; 4]| {
        let names = ["relLeft", "relTop", "relRight", "relBottom"];
        let place: String = names.iter().zip(at).map(|(name, at)| sp(name, at)).collect();
        format!(r"{{\shp{{\*\shpinst{place}{}}}}}", sp("shapeType", kind))
    };
    let group: String =
        ["groupLeft", "groupTop", "groupRight", "groupBottom"].iter().zip([0, 0, 4000, 2000]).map(|(name, at)| sp(name, at)).collect();
    let words = format!(
        r"\pard\plain{{\shpgrp{{\*\shpinst\shpleft1000\shptop1000\shpright5000\shpbottom3000\shpbxcolumn\shpbypara\shpwr3{group}{}{}}}}}\par",
        member(1, [0, 0, 2000, 1000]),
        member(3, [2500, 1200, 4000, 2000])
    );
    let doc = read(&file(&words));
    let (written, back) = (write(&doc), again(&doc));
    assert_eq!((written.matches(r"\shpleft").count(), written.matches(r"\shpwrk").count(), written.matches("relLeft").count()), (1, 1, 2));
    for doc in [&doc, &back] {
        let [InlineObject::Group { w, h, children, .. }] = &paras(doc)[0].objects[..] else { panic!("no group") };
        assert_eq!((*w, *h, children.len()), (200.0, 100.0, 2));
        let place = |child: &wordcraft_doc::para::GroupChild| match child.obj {
            InlineObject::Shape { w, h, .. } => [child.x, child.y, w, h],
            _ => [0.0; 4],
        };
        assert_eq!(children.iter().map(place).collect::<Vec<_>>(), [[0.0, 0.0, 100.0, 50.0], [125.0, 60.0, 75.0, 40.0]]);
    }
}

/// A document with one of everything that the words have.
const WHOLE: &str = concat!(
    r"{\*\listtable{\list\listtemplateid1\listhybrid{\listlevel\levelnfc0\levelnfcn0\leveljc0\levelfollow0\levelstartat3\leveltext{\leveltext\'02\'00.;}{\levelnumbers\'01;}\fi-360\li720\lin720}",
    r"{\listlevel\levelnfc4\levelnfcn4\leveljc0\levelfollow0\levelstartat1{\leveltext\'02\'01);}{\levelnumbers\'01;}\fi-360\li1440\lin1440}{\listname ;}\listid7}}{\*\listoverridetable{\listoverride\listid7\listoverridecount0\ls1}}",
    r"\paperw12240\paperh15840\margl1440\margr1440\margt1440\margb1440\facingp\sectd\titlepg\headery720\footery720\cols2\colsx720\linebetcol",
    r"{\headerl\pard\plain\ql Left {\field{\*\fldinst PAGE}{\fldrslt 2}}\par}{\headerr\pard\plain\qr Right\par}{\headerf\pard\plain\qc First\par}{\footerr\pard\plain Foot\par}",
    r"\pard\plain\s1\sb240\sa120\keepn\outlinelevel0\f1\fs32\b Title\par",
    r"\pard\plain\qj\fi360\li720\ri360\lin720\rin360\sb120\sa60\sl360\slmult1\tx1440\tqr\tldot\tx8640 Words, {\b bold}, {\i\ul under}, {\strike\cf1 red}, {\super up}{\sub down}, {\highlight2 marked}, {\scaps small}, {\expndtw40 wide}.\tab End\par",
    r"\pard\plain\brdrt\brdrs\brdrw10\brsp20\brdrb\brdrdb\brdrw30\brsp20\cbpat2 Lines around\par",
    r"\pard\plain{\listtext\tab}\ls1\ilvl0\fi-360\li720\lin720 Third\par\pard\plain\ls1\ilvl1\fi-360\li1440\lin1440 Below\par",
    r"\pard\plain Note{\super\chftn}{\footnote\pard\plain\fs20{\super\chftn} Under the page}, end{\super\chftn}{\footnote\ftnalt\pard\plain\fs20{\super\chftn} Behind the text}.\par",
    r"\pard\plain {\*\atrfstart 1}Said{\*\atrfend 1}{\*\atnid AB}{\*\atnauthor Ann}\chatn{\*\annotation{\*\atnref 1}\pard\plain Why?\par} so\par",
    r"{\*\revtbl{Unknown;}{Ann;}}\pard\plain Old {\deleted\revauthdel1\revdttmdel1073741824 gone}{\revised\revauth1\revdttm1073741824 new}\par",
    r"\trowd\irow0\irowband0\trgaph108\trleft0\trhdr\trbrdrt\brdrs\brdrw10\trbrdrl\brdrs\brdrw10\trbrdrb\brdrs\brdrw10\trbrdrr\brdrs\brdrw10\trbrdrh\brdrs\brdrw10\trbrdrv\brdrs\brdrw10\trautofit1",
    r"\clvmgf\clvertalc\clcbpat1\cellx2000\clvertalt\cellx5000\pard\plain\intbl Tall\cell Wide\cell\row",
    r"\trowd\irow1\irowband1\lastrow\trgaph108\trleft0\trbrdrt\brdrs\brdrw10\trbrdrl\brdrs\brdrw10\trbrdrb\brdrs\brdrw10\trbrdrr\brdrs\brdrw10\trbrdrh\brdrs\brdrw10\trbrdrv\brdrs\brdrw10\trautofit1",
    r"\clvmrg\cellx2000\cellx3500\cellx5000\pard\plain\intbl\cell One\cell Two\cell\row",
    r"\pard\plain{\*\bkmkstart here}Marked{\*\bkmkend here}, {\field{\*\fldinst{HYPERLINK ",
    "\"https://example.org/a\"",
    r"}}{\fldrslt a link}}\par",
    r"\pard\plain{\shp{\*\shpinst\shpleft100\shptop100\shpright2100\shpbottom1100\shpbxcolumn\shpbypara\shpwr2\shpwrk0\shpfblwtxt0\shpz1{\sp{\sn shapeType}{\sv 2}}{\sp{\sn fillColor}{\sv 65280}}{\sp{\sn lineWidth}{\sv 25400}}{\sp{\sn rotation}{\sv 1966080}}{\shptxt\pard\plain In it\par}}}Beside\par",
    r"\sect\sectd\sbkpage\pgwsxn15840\pghsxn12240\lndscpsxn\vertalc\pgnrestart\pgnstarts5\pgnlcrm\pard\plain\rtlpar\qr{\rtlch\af0\afs28\ab \'d9 }\par\pard\plain\page Last\par",
);

#[test]
fn a_document_that_was_written_once_is_written_the_same_ever_after() {
    let doc = read(&file(WHOLE));
    let (one, two) = (settled(&doc), settled(&again(&doc)));
    let differs = one.lines().zip(two.lines()).find(|(a, b)| a != b);
    assert_eq!(differs, None);
    assert_eq!(one.len(), two.len());
}

#[test]
fn a_document_with_one_of_everything_is_read_whole() {
    for doc in [read(&file(WHOLE)), again(&read(&file(WHOLE)))] {
        let texts: Vec<&str> = paras(&doc).iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts[0], "Title");
        let [.., last] = texts[..] else { panic!("no text") };
        assert_eq!(last, "\u{c}Last");
        let body = paras(&doc)[1];
        assert_eq!(
            (body.props.align, body.props.indent_left, body.props.indent_right, body.props.indent_first),
            (Some(Align::Justify), Some(36.0), Some(18.0), Some(18.0))
        );
        assert_eq!((body.props.line_spacing, body.props.tabs.as_ref().map(Vec::len)), (Some(LineSpacing::Multiple(1.5)), Some(2)));
        assert!(body.runs.iter().any(|run| run.props.vert_align == Some(VertAlign::Subscript)));
        // the list goes on from its third
        let third = paras(&doc)[3].props.numbering.unwrap();
        assert_eq!((third.level, doc.numbering.level(third.num, 0).unwrap().start), (0, 3));
        let notes: Vec<NoteKind> = paras(&doc)[5]
            .objects
            .iter()
            .filter_map(|object| if let InlineObject::NoteRef { kind, .. } = object { Some(*kind) } else { None })
            .collect();
        assert_eq!(notes, [NoteKind::Footnote, NoteKind::Endnote]);
        assert_eq!(doc.comments.values().map(|c| (c.author.as_str(), c.initials.as_str())).collect::<Vec<_>>(), [("Ann", "AB")]);
        let kinds = |kind: PartKind| doc.parts.values().filter(|part| part.kind == kind).count();
        assert_eq!([kinds(PartKind::Header), kinds(PartKind::Footer), kinds(PartKind::TextBox)], [3, 1, 1]);
        let table = tables(&doc)[0];
        assert_eq!(
            table.rows.iter().map(|row| row.cells.iter().map(|c| c.props.span).collect()).collect::<Vec<Vec<u32>>>(),
            [vec![1, 2], vec![1, 1, 1]]
        );
        assert_eq!((table.rows[0].cells[0].props.vmerge, table.rows[1].cells[0].props.vmerge), (VMerge::Restart, VMerge::Continue));
        assert!(table.rows[0].props.header && !table.rows[1].props.header);
        let shape = paras(&doc).iter().flat_map(|p| &p.objects).find_map(|object| {
            if let InlineObject::Shape { w, h, fill, float, .. } = object { Some((*w, *h, fill.is_some(), float.rot)) } else { None }
        });
        assert_eq!(shape, Some((100.0, 50.0, true, 30.0)));
        let s = &doc.last_section;
        assert_eq!(
            (s.page_w, s.page_h, s.page_num_start, s.page_num_format, s.start),
            (792.0, 612.0, Some(5), NumFormat::LowerRoman, SectionStart::NextPage)
        );
        assert!(paras(&doc).iter().any(|p| p.props.bidi == Some(true)));
    }
}
