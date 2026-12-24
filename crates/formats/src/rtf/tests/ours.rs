//! What the shared reader and writer do not do, or do in another way.

use wordcraft_doc::para::NoteKind;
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
