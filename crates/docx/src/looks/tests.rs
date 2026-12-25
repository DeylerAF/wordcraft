use super::*;
use crate::presets::{LIMITS, MAX_PART};
use crate::{ReadOptions, read_with, read_xml, write, write_flat};
use craft_zip::{Archive, Compression, Writer};
use wordcraft_doc::para::{Float, GroupChild, InlineObject};
use wordcraft_doc::preset::Preset;
use wordcraft_doc::{Document, Paragraph, para_block};

const NS: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#
);
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The theme's Accent 2.
const ACCENT: &str = "C00000";
const RECTANGLE: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
const BORDER: &str =
    r#"<a:ln w="76200"><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="50000"/></a:schemeClr></a:solidFill><a:miter lim="800000"/></a:ln>"#;
const SHADOW: &str = r#"<a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000" algn="tl" rotWithShape="0"><a:prstClr val="black"><a:alpha val="40000"/></a:prstClr></a:outerShdw><a:reflection stA="50000" endPos="30000"/></a:effectLst>"#;

/// A PNG of one pixel; only its bytes matter here.
fn png() -> Vec<u8> {
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0".to_vec()
}

/// `pic:pic` with these shape properties after its place.
fn pic(look: &str) -> String {
    format!(
        r#"<pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="1" name="p"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr bwMode="auto"><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm>{look}</pic:spPr></pic:pic>"#
    )
}

/// A run with an inline picture with these shape properties, as Word writes it.
fn picture(look: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="1270000" cy="635000"/><wp:docPr id="1" name="p"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">{}</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
        pic(look)
    )
}

fn package(body: &str) -> Vec<u8> {
    let mut w = Writer::new();
    let mut add = |name: &str, bytes: &[u8]| w.add(name, bytes, Compression::Deflated).unwrap();
    let part = |name: &str, kind: &str| {
        format!(r#"<Override PartName="/word/{name}.xml" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>"#)
    };
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>{}{}</Types>"#,
        part("document", "wordprocessingml.document.main"),
        part("theme/theme1", "theme")
    );
    add("[Content_Types].xml", types.as_bytes());
    let relationships = |list: &[(&str, &str)]| {
        let list: String = list
            .iter()
            .enumerate()
            .map(|(i, (kind, target))| format!(r#"<Relationship Id="rId{}" Type="{RELS}/{kind}" Target="{target}"/>"#, i + 1))
            .collect();
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#)
    };
    add("_rels/.rels", relationships(&[("officeDocument", "word/document.xml")]).as_bytes());
    let own = [("image", "media/image1.png"), ("theme", "theme/theme1.xml"), ("aFChunk", "chunk.bin")];
    add("word/_rels/document.xml.rels", relationships(&own).as_bytes());
    add("word/media/image1.png", &png());
    add("word/chunk.bin", b"a chunk");
    let slots = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    let colors: String = slots
        .map(|slot| {
            let hex = if slot == "accent2" { ACCENT } else { "102030" };
            format!(r#"<a:{slot}><a:srgbClr val="{hex}"/></a:{slot}>"#)
        })
        .concat();
    let theme =
        format!(r#"<a:theme xmlns:a="{DML}" name="T"><a:themeElements><a:clrScheme name="T">{colors}</a:clrScheme></a:themeElements></a:theme>"#);
    add("word/theme/theme1.xml", theme.as_bytes());
    add("word/document.xml", format!("<w:document {NS}><w:body><w:p>{body}</w:p></w:body></w:document>").as_bytes());
    w.finish().unwrap()
}

fn main_part(bytes: &[u8]) -> String {
    let mut a = Archive::open(bytes, LIMITS).unwrap();
    String::from_utf8(a.read("word/document.xml", MAX_PART).unwrap().unwrap()).unwrap()
}

/// The look of each picture of the document's first paragraph, the members of a group too.
fn looks(doc: &Document) -> Vec<Option<PictureLook>> {
    let paragraph = doc.body.iter().find_map(|b| b.as_para()).unwrap();
    let look = |o: &InlineObject| match o {
        InlineObject::Image { float, .. } => Some(float.look.as_deref().cloned()),
        _ => None,
    };
    let members = |o: &InlineObject| match o {
        InlineObject::Group { children, .. } => children.iter().filter_map(|c| look(&c.obj)).collect(),
        _ => Vec::from_iter(look(o)),
    };
    paragraph.objects.iter().flat_map(members).collect()
}

/// A document with an inline picture for each of `looks`.
fn document(looks: &[PictureLook]) -> Document {
    let mut doc = Document::new();
    let media = doc.add_media(png(), "png");
    let mut paragraph = Paragraph::new();
    for (i, look) in looks.iter().enumerate() {
        let float = Float { look: Some(Arc::new(look.clone())), ..Default::default() };
        let picture = InlineObject::Image {
            media: media.clone(),
            w: 60.0,
            h: 40.0,
            alt: String::new(),
            float,
            crop: [0.0; 4],
            fx: Default::default(),
            ole: None,
        };
        paragraph.insert_object(i * wordcraft_doc::para::OBJ.len_utf8(), picture, &Default::default()).unwrap();
    }
    doc.body = vec![para_block(paragraph)];
    doc
}

#[test]
fn a_border_and_a_shadow_stay_as_they_were_read() {
    let look = format!("{RECTANGLE}<a:noFill/>{BORDER}{SHADOW}");
    let doc = crate::read(&package(&picture(&look))).unwrap();
    let [Some(read)] = &looks(&doc)[..] else { panic!("{:?}", looks(&doc)) };
    // Accent 2 at half its lightness.
    assert_eq!(read.drawn_line(), Some((Rgb(0x60, 0, 0), 6.0)));
    let shadow = read.effects.shadow.unwrap();
    assert_eq!((shadow.color, shadow.transparency, shadow.blur, shadow.distance, shadow.angle), (Rgb::BLACK, 60.0, 4.0, 3.0, 45.0));
    assert_eq!((&read.shape, &read.fill), (&None, &None));

    let saved = write(&doc).unwrap();
    let text = main_part(&saved);
    assert!(text.contains(&format!("{look}</pic:spPr>")), "the look is as it was, after the picture's place: {text}");
    assert_eq!(text.matches("<a:prstGeom").count(), 1, "in the place of the writer's: {text}");
    assert_eq!(looks(&crate::read(&saved).unwrap()), looks(&doc));
}

#[test]
fn a_picture_that_is_only_itself_has_no_look() {
    for nothing in [
        String::new(),
        RECTANGLE.to_string(),
        format!(r#"{RECTANGLE}<a:noFill/><a:ln w="9525"><a:noFill/><a:miter lim="800000"/></a:ln><a:effectLst/>"#),
        format!(r#"{RECTANGLE}<a:ln w="9525"/>"#),
        format!(r#"{RECTANGLE}<a:extLst><a:ext uri="{{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}}"/></a:extLst>"#),
    ] {
        let doc = crate::read(&package(&picture(&nothing))).unwrap();
        assert_eq!(looks(&doc), [None], "{nothing}");
        assert!(!main_part(&write(&doc).unwrap()).contains("softEdge"), "{nothing}");
    }
}

#[test]
fn a_line_is_read_with_its_corners_its_parts_and_its_paint() {
    let gradient = r#"<a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="0"><a:schemeClr val="accent2"><a:alpha val="25000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#;
    let line = |attributes: &str, inside: &str| {
        let body = picture(&format!(r#"{RECTANGLE}<a:ln w="38100"{attributes}>{inside}</a:ln>"#));
        looks(&crate::read(&package(&body)).unwrap()).remove(0)
    };
    let plain = line("", r#"<a:solidFill><a:srgbClr val="010203"/></a:solidFill>"#).unwrap();
    assert_eq!((plain.join, plain.compound, plain.cap), (LineJoin::Round, LineCompound::Single, LineCap::Flat), "what a file leaves out");
    let read = line(r#" cap="sq" cmpd="tri""#, &format!("{gradient}<a:bevel/>")).unwrap();
    assert_eq!((read.join, read.compound, read.cap), (LineJoin::Bevel, LineCompound::Triple, LineCap::Square));
    let Some(Fill::Gradient(read)) = read.line else { panic!("{read:?}") };
    let stops: Vec<_> = read.stops.iter().map(|s| (s.pos, s.color, s.transparency)).collect();
    assert_eq!(stops, [(0.0, Rgb(0xC0, 0, 0), 75.0), (100.0, Rgb(0, 0, 0xFF), 0.0)]);
    assert_eq!(read.kind, GradientKind::Linear { angle: 90.0, scaled: false });
    // One that can't be seen.
    let clear = line("", r#"<a:solidFill><a:srgbClr val="010203"><a:alpha val="0"/></a:srgbClr></a:solidFill>"#);
    assert_eq!(clear.unwrap().line, None);
}

/// A shadow that lies on the ground is not the picture's outline moved aside: it is kept, and none
/// is drawn.
#[test]
fn a_slanted_shadow_is_kept_and_not_drawn() {
    let shadow = |more: &str| {
        let color = r#"<a:prstClr val="black"><a:alpha val="40000"/></a:prstClr>"#;
        format!(
            r#"<a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000" {more} algn="bl" rotWithShape="0">{color}</a:outerShdw></a:effectLst>"#
        )
    };
    for (more, drawn) in [(r#"sx="102000" sy="102000""#, true), (r#"sy="23000" kx="-1200000""#, false), (r#"sx="90000" sy="-19000""#, false)] {
        let doc = crate::read(&package(&picture(&shadow(more)))).unwrap();
        let read = looks(&doc).remove(0).unwrap();
        assert_eq!(read.effects.shadow.is_some(), drawn, "{more}");
        assert!(main_part(&write(&doc).unwrap()).contains(more), "{more}");
    }
}

/// The number that a picture carries while it is read is the radius of its soft edges: those a
/// file gives a picture aren't one.
#[test]
fn soft_edges_are_not_taken_for_a_number() {
    let soft = r#"<a:effectLst><a:softEdge rad="25400"/></a:effectLst>"#;
    let nothing = r#"<a:effectLst><a:softEdge rad="1"/></a:effectLst>"#;
    // What refers to a part isn't kept, and there is nothing else.
    let textured = r#"<a:blipFill><a:blip r:embed="rId1"/></a:blipFill>"#;
    let body = [picture(BORDER), picture(&format!("{RECTANGLE}{soft}")), picture(textured), picture(nothing)].concat();
    let doc = crate::read(&package(&body)).unwrap();
    let read = looks(&doc);
    let soft_edges = |i: usize| read[i].as_ref().and_then(|look| look.effects.soft_edge);
    assert!(read[0].as_ref().is_some_and(|look| look.drawn_line().is_some()) && soft_edges(0).is_none());
    assert!(read[1].as_ref().is_some_and(|look| look.drawn_line().is_none()) && soft_edges(1) == Some(2.0));
    assert_eq!(read[2], None);
    assert!(soft_edges(3).is_some_and(|radius| radius < 0.01));
    assert!(main_part(&write(&doc).unwrap()).contains(soft));
}

#[test]
fn a_kept_look_declares_the_namespaces_it_needs() {
    let hidden = r#"<a:extLst><a:ext uri="{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}"><a14:hiddenFill><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a14:hiddenFill></a:ext></a:extLst>"#;
    let doc = crate::read(&package(&picture(&format!("{RECTANGLE}{BORDER}{hidden}")))).unwrap();
    let saved = main_part(&write(&doc).unwrap());
    let kept = saved.split("<a:extLst").find(|part| part.contains("a14:hiddenFill")).unwrap();
    assert!(kept.starts_with(r#" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#), "{kept}");
    // Another prefix for DrawingML, and one that isn't declared for it.
    let renamed = BORDER.replace("a:", "d:").replacen("<d:ln", &format!(r#"<d:ln xmlns:d="{DML}""#), 1);
    let read = looks(&crate::read(&package(&picture(&renamed))).unwrap());
    assert!(read[0].as_ref().is_some_and(|look| look.drawn_line() == Some((Rgb(0x60, 0, 0), 6.0))), "{read:?}");
    let other = BORDER.replace("a:", "x:").replacen("<x:ln", r#"<x:ln xmlns:x="urn:other""#, 1);
    assert_eq!(looks(&crate::read(&package(&picture(&other))).unwrap()), [None]);
}

#[test]
fn a_look_given_in_the_program_is_saved() {
    let effects = ShapeEffects { shadow: Some(Shadow::default()), glow: Some(Glow::default()), soft_edge: Some(4.0) };
    let bordered = PictureLook {
        dash: LineDash::DashDot,
        cap: LineCap::Round,
        join: LineJoin::Miter,
        compound: LineCompound::ThickThin,
        ..PictureLook::bordered(Rgb(1, 2, 3), 4.5)
    };
    let given = [
        PictureLook { effects, ..Default::default() },
        PictureLook { dash: LineDash::Custom(vec![(200_000, 50_000)]), ..bordered.clone() },
        PictureLook { shape: Preset::new("snip2DiagRect", &[0.0, 25_000.0]), join: LineJoin::Bevel, ..bordered },
        PictureLook { fill: Some(Fill::Solid { color: Rgb(4, 5, 6), transparency: 25.0 }), ..Default::default() },
    ];
    let saved = write(&document(&given)).unwrap();
    let read: Vec<PictureLook> = looks(&crate::read(&saved).unwrap()).into_iter().map(|look| look.unwrap()).collect();
    let drawn = |look: &PictureLook| PictureLook { markup: Default::default(), ..look.clone() };
    assert_eq!(read.iter().map(drawn).collect::<Vec<_>>(), given);
    // One that lost its line since it was read is saved without it.
    let mut doc = crate::read(&package(&picture(&format!("{BORDER}{SHADOW}")))).unwrap();
    let mut look = looks(&doc).remove(0).unwrap();
    look.change_line(None, Some(0.0));
    let paragraph = doc.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path(vec![0])).unwrap();
    paragraph.object_at_mut(0).unwrap().float_mut().unwrap().look = Some(Arc::new(look));
    let text = main_part(&write(&doc).unwrap());
    assert!(!text.contains("<a:ln") && text.contains(SHADOW), "{text}");
}

#[test]
fn a_saved_style_is_still_that_style() {
    use wordcraft_doc::picture_look::STYLES;
    let given = STYLES.map(|name| PictureLook::styled(name).unwrap());
    let read = looks(&crate::read(&write(&document(&given)).unwrap()).unwrap());
    let names: Vec<_> = read.iter().map(|look| look.as_ref().and_then(PictureLook::style)).collect();
    assert_eq!(names, STYLES.map(Some));
}

#[test]
fn members_of_a_group_keep_theirs() {
    let [plain, bordered] = [Default::default(), PictureLook::bordered(Rgb(1, 2, 3), 3.0)].map(|look| document(&[look]));
    let member = |doc: &Document, x: f32| {
        let obj = doc.body.iter().find_map(|b| b.as_para()).unwrap().objects[0].clone();
        GroupChild { x, y: 0.0, obj }
    };
    let children = vec![member(&bordered, 0.0), member(&plain, 100.0)];
    let mut doc = plain;
    let group = InlineObject::Group { w: 160.0, h: 40.0, float: Float::default(), ch_w: 160.0, ch_h: 40.0, children, canvas: None };
    let mut paragraph = Paragraph::new();
    paragraph.insert_object(0, group, &Default::default()).unwrap();
    doc.body = vec![para_block(paragraph)];
    let read = looks(&crate::read(&write(&doc).unwrap()).unwrap());
    let lines: Vec<_> = read.iter().map(|look| look.as_ref().and_then(PictureLook::drawn_line)).collect();
    assert_eq!(lines, [Some((Rgb(1, 2, 3), 3.0)), None]);
}

#[test]
fn a_word_xml_file_keeps_them() {
    let doc = crate::read(&package(&picture(&format!("{RECTANGLE}{BORDER}{SHADOW}")))).unwrap();
    let text = write_flat(&doc).unwrap();
    assert_eq!(looks(&read_xml(&text).unwrap()), looks(&doc));
    assert!(looks(&doc)[0].is_some());
}

/// The pictures of a chunk come after those of the document it is in.
#[test]
fn the_pictures_of_a_chunk_keep_theirs() {
    let look = PictureLook::bordered(Rgb(1, 2, 3), 3.0);
    let chunk = document(std::slice::from_ref(&look));
    let import = |_: &crate::AltChunk| Some(chunk.clone());
    let body = format!(r#"{}</w:p><w:altChunk r:id="rId3"/><w:p>"#, picture(BORDER));
    let doc = read_with(&package(&body), &ReadOptions { chunks: Some(&import), ..Default::default() }).unwrap();
    let all: Vec<_> = doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects).filter_map(|o| o.frame()?.2.look.clone()).collect();
    let lines: Vec<_> = all.iter().map(|look| look.drawn_line()).collect();
    assert_eq!(lines, [Some((Rgb(0x60, 0, 0), 6.0)), look.drawn_line()]);
}

#[test]
fn broken_markup_is_left_to_the_reader() {
    let whole = picture(BORDER);
    for end in 0..whole.len() {
        let keeps = Keeps::default();
        if let Some(text) = whole.get(..end) {
            let _ = mark(text, &keeps);
            let _ = restore(text, &[Arc::new(PictureLook::bordered(Rgb::BLACK, 1.0))]);
        }
    }
    assert_eq!(mark("<pic:spPr></x></y></pic:spPr>", &Keeps::default()), None);
}
