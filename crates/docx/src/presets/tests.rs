use super::*;
use wordcraft_doc::para::{Float, InlineObject, ShapeKind, Wrap};
use wordcraft_doc::{CharProps, Document, Paragraph, PartKind, para_block};

const NS: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" "#,
    r#"xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" "#,
    r#"xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" "#,
    r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#
);

/// A shape 78 × 72 pt with `geometry`, as Word writes one; `inside` is its text.
fn drawing(id: usize, geometry: &str, kind: &str, inside: &str) -> String {
    format!(
        r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="990600" cy="914400"/><wp:docPr id="{id}" name="Shape {id}"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp>{kind}<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="990600" cy="914400"/></a:xfrm>{geometry}<a:solidFill><a:srgbClr val="9DC3E6"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></a:ln></wps:spPr>{inside}<wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice></mc:AlternateContent></w:r>"#
    )
}

fn shape(id: usize, preset: &str, guides: &[(&str, i64)]) -> String {
    let guides: String = guides.iter().map(|(n, v)| format!(r#"<a:gd name="{n}" fmla="val {v}"/>"#)).collect();
    drawing(id, &format!(r#"<a:prstGeom prst="{preset}"><a:avLst>{guides}</a:avLst></a:prstGeom>"#), "<wps:cNvSpPr/>", "")
}

fn package(body: &str) -> Vec<u8> {
    let mut w = Writer::new();
    let mut add = |name: &str, text: &str| w.add(name, text.as_bytes(), Compression::Deflated).unwrap();
    add(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
    );
    add(
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
    );
    add("word/document.xml", &format!("<w:document {NS}><w:body><w:p>{body}</w:p></w:body></w:document>"));
    w.finish().unwrap()
}

fn mark_package(bytes: &[u8]) -> Option<Vec<u8>> {
    changed_package(bytes, mark, |_| Compression::Stored)
}

fn main_part(bytes: &[u8]) -> String {
    let mut a = Archive::open(bytes, LIMITS).unwrap();
    String::from_utf8(a.read("word/document.xml", MAX_PART).unwrap().unwrap()).unwrap()
}

/// Each shape's kind, and its preset's name and values when it has one.
fn shapes(doc: &Document) -> Vec<(ShapeKind, Option<(String, Vec<f64>)>)> {
    let paragraph = doc.body.iter().find_map(|b| b.as_para()).unwrap();
    let of = |o: &InlineObject| match o {
        InlineObject::Shape { kind, extra, .. } => Some((*kind, extra.preset.as_deref().map(|p| (p.name.clone(), p.adjust.clone())))),
        _ => None,
    };
    let members = |o: &InlineObject| match o {
        InlineObject::Group { children, .. } => children.iter().filter_map(|c| of(&c.obj)).collect(),
        _ => Vec::from_iter(of(o)),
    };
    paragraph.objects.iter().flat_map(members).collect()
}

/// The names of the presets a part has, in order.
fn presets_in(xml: &str) -> Vec<&str> {
    xml.split(r#"<a:prstGeom prst=""#).skip(1).filter_map(|t| t.split('"').next()).collect()
}

#[test]
fn every_preset_keeps_its_name_through_a_save() {
    let all: Vec<&str> = preset::names().map(|n| n.0).collect();
    let body: String = all.iter().enumerate().map(|(i, name)| shape(i + 1, name, &[])).collect();
    let doc = crate::read(&package(&body)).unwrap();
    let read = shapes(&doc);
    assert_eq!(read.len(), all.len());
    for ((kind, preset), name) in read.iter().zip(&all) {
        match preset::own_kind(name, &[]) {
            // Read by the shared reader, as before; a line connector is one of its three.
            Some((own, _)) => assert_eq!((kind, preset), (&own, &None), "{name}"),
            None if name.contains("Connector") => {}
            None => assert_eq!((kind, preset), (&ShapeKind::Freeform, &Some((name.to_string(), Vec::new()))), "{name}"),
        }
    }
    let saved = crate::write(&doc).unwrap();
    let xml = main_part(&saved);
    let connectors = |n: &&&str| !n.contains("Connector");
    assert_eq!(presets_in(&xml).iter().filter(connectors).collect::<Vec<_>>(), all.iter().filter(connectors).collect::<Vec<_>>());
    assert!(!xml.contains("custGeom"), "nothing stands for a preset any more");
    assert_eq!(shapes(&crate::read(&saved).unwrap()), read);
}

#[test]
fn a_preset_keeps_its_own_proportions() {
    let body = [
        shape(1, "wedgeRectCallout", &[("adj1", -60_000), ("adj2", 40_000)]),
        shape(2, "rightArrow", &[("adj1", 30_000), ("adj2", 80_000)]),
        shape(3, "homePlate", &[("adj", 21_000)]),
        shape(4, "blockArc", &[("adj1", 21_599_999), ("adj2", 0), ("adj3", 12_345)]),
        // One value of two: the file relies on the preset's own for the other.
        shape(5, "chevron", &[]),
        shape(6, "leftRightArrow", &[("adj2", 12_000)]),
        shape(7, "star8", &[("adj", 9_999)]),
        shape(8, "pentagon", &[("hf", 105_146), ("vf", 110_557)]),
        shape(9, "star5", &[("adj", 30_000), ("hf", 105_146), ("vf", 110_557)]),
        shape(10, "roundRect", &[("adj", 3_565)]),
    ]
    .concat();
    let doc = crate::read(&package(&body)).unwrap();
    let named = |name: &str, values: &[f64]| (ShapeKind::Freeform, Some((name.to_string(), values.to_vec())));
    let want = [
        named("wedgeRectCallout", &[-60_000.0, 40_000.0]),
        named("rightArrow", &[30_000.0, 80_000.0]),
        named("homePlate", &[21_000.0]),
        named("blockArc", &[21_599_999.0, 0.0, 12_345.0]),
        named("chevron", &[]),
        named("leftRightArrow", &[50_000.0, 12_000.0]),
        named("star8", &[9_999.0]),
        named("pentagon", &[]),
        named("star5", &[30_000.0]),
        (ShapeKind::RoundedRectangle, None),
    ];
    assert_eq!(shapes(&doc), want);
    let saved = crate::write(&doc).unwrap();
    assert_eq!(shapes(&crate::read(&saved).unwrap()), want);
    let xml = main_part(&saved);
    for guides in [
        r#"prst="homePlate"><a:avLst><a:gd name="adj" fmla="val 21000"/></a:avLst>"#,
        r#"prst="wedgeRectCallout"><a:avLst><a:gd name="adj1" fmla="val -60000"/><a:gd name="adj2" fmla="val 40000"/></a:avLst>"#,
        r#"prst="chevron"><a:avLst/>"#,
        r#"prst="star5"><a:avLst><a:gd name="adj" fmla="val 30000"/><a:gd name="hf" fmla="val 105146"/><a:gd name="vf" fmla="val 110557"/></a:avLst>"#,
    ] {
        assert!(xml.contains(guides), "{guides}\n{xml}");
    }
    // The shape is drawn at its size, with its fill and line.
    let InlineObject::Shape { w, h, fill, stroke, freeform: Some(f), .. } = &doc.body[0].as_para().unwrap().objects[0] else { panic!() };
    assert!(fill.is_some() && stroke.is_some());
    assert_eq!((f.w, f.h), (*w, *h));
    assert_eq!(f.paths[0].pts.len(), 7);
}

#[test]
fn text_groups_headers_and_flat_files_keep_the_presets_too() {
    let words = "<wps:txbx><w:txbxContent><w:p><w:r><w:t>Look here</w:t></w:r></w:p></w:txbxContent></wps:txbx>";
    let callout = r#"<a:prstGeom prst="cloudCallout"><a:avLst/></a:prstGeom>"#;
    let ellipse = r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#;
    let rectangle = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
    // A shape inside the text of a text box; the box itself has a shape of its own.
    let inner = format!("<wps:txbx><w:txbxContent><w:p>{}</w:p></w:txbxContent></wps:txbx>", shape(9, "wave", &[]));
    let group = r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="1270000" cy="1270000"/><wp:docPr id="20" name="Group"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="1270000" cy="1270000"/></a:xfrm></wpg:grpSpPr><wps:wsp><wps:cNvPr id="21" name="a"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="635000" cy="635000"/></a:xfrm><a:prstGeom prst="flowChartDocument"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp><wps:wsp><wps:cNvPr id="22" name="b"/><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="635000" y="635000"/><a:ext cx="635000" cy="635000"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp></wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;
    let body = [
        drawing(1, callout, "<wps:cNvSpPr/>", words),
        drawing(2, ellipse, r#"<wps:cNvSpPr txBox="1"/>"#, words),
        drawing(3, rectangle, r#"<wps:cNvSpPr txBox="1"/>"#, &inner),
        group.to_string(),
    ]
    .concat();
    let want = vec![
        (ShapeKind::Freeform, Some(("cloudCallout".to_string(), Vec::new()))),
        // A text box that was given another shape: it was read as a rectangle.
        (ShapeKind::Ellipse, None),
        (ShapeKind::TextBox, None),
        (ShapeKind::Freeform, Some(("flowChartDocument".to_string(), Vec::new()))),
        (ShapeKind::Ellipse, None),
    ];
    let mut doc = crate::read(&package(&body)).unwrap();
    assert_eq!(shapes(&doc), want);
    let text = |doc: &Document| doc.parts.values().filter(|p| p.kind == PartKind::TextBox).count();
    assert_eq!(text(&doc), 3);
    // One in a header.
    let mut line = Paragraph::with_text("", CharProps::default());
    let star = Preset::new("star8", &[]).unwrap();
    let object = InlineObject::Shape {
        kind: ShapeKind::Freeform,
        w: 30.0,
        h: 30.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Float { wrap: Wrap::Inline, ..Default::default() },
        story: None,
        freeform: Some(std::sync::Arc::new(star.freeform(30.0, 30.0, 1.0))),
        effects: Default::default(),
        extra: wordcraft_doc::connector::ShapeExtra { preset: Some(std::sync::Arc::new(star)), ..Default::default() },
    };
    line.insert_object(0, object, &CharProps::default()).unwrap();
    let header = doc.add_part(PartKind::Header, vec![para_block(line)]);
    doc.last_section.headers.default = Some(header);

    let in_header = |doc: &Document| {
        let id = doc.last_section.headers.default.unwrap();
        doc.parts[&id].blocks[0]
            .as_para()
            .unwrap()
            .objects
            .iter()
            .any(|o| matches!(o, InlineObject::Shape { extra, .. } if extra.preset.as_deref().is_some_and(|p| p.name == "star8")))
    };
    let wave = |doc: &Document| {
        let has = |o: &InlineObject| matches!(o, InlineObject::Shape { extra, .. } if extra.preset.as_deref().is_some_and(|p| p.name == "wave"));
        doc.parts.values().flat_map(|p| &p.blocks).filter_map(|b| b.as_para()).any(|p| p.objects.iter().any(has))
    };
    let check = |again: &Document, what: &str| {
        assert_eq!(shapes(again), want, "{what}");
        assert_eq!(text(again), 3, "{what}");
        assert!(in_header(again) && wave(again), "{what}");
    };
    check(&crate::read(&crate::write(&doc).unwrap()).unwrap(), "docx");
    let flat = crate::write_flat(&doc).unwrap();
    assert!(!String::from_utf8_lossy(&flat).contains("custGeom"));
    check(&crate::read_xml(&flat).unwrap(), "flat");
    let locked = crate::encrypt(&crate::write(&doc).unwrap(), "secret").unwrap();
    assert!(crate::read(&locked).is_err());
    check(&crate::read_with_password(&locked, Some("secret")).unwrap(), "encrypted");
}

#[test]
fn only_the_geometry_of_a_shape_is_touched() {
    // A picture's frame, a connector, a shape drawn by hand, one worked out by a formula, a name
    // nobody knows, and words that look like markup.
    let picture = r#"<pic:pic><pic:spPr><a:prstGeom prst="cloud"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>"#;
    let connector = r#"<wps:wsp><wps:cNvCnPr/><wps:spPr><a:prstGeom prst="bentConnector5"><a:avLst/></a:prstGeom></wps:spPr></wps:wsp>"#;
    let drawn = r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:custGeom><a:pathLst><a:path w="9" h="9"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="9" y="9"/></a:lnTo></a:path></a:pathLst></a:custGeom></wps:spPr></wps:wsp>"#;
    let formula = r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="chevron"><a:avLst><a:gd name="adj" fmla="*/ w 1 2"/></a:avLst></a:prstGeom></wps:spPr></wps:wsp>"#;
    let unknown = r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="blob"/></wps:spPr></wps:wsp>"#;
    let comment = r#"<!-- <wps:wsp><wps:spPr><a:prstGeom prst="wave"/></wps:spPr></wps:wsp> --><![CDATA[<wps:wsp><a:prstGeom prst="wave"/>]]>"#;
    for text in [picture, connector, drawn, formula, unknown, comment] {
        assert_eq!(mark(text), None, "{text}");
        assert_eq!(restore(text), None, "{text}");
    }
    // The rest of the text stays as it was, whatever its quotes and prefixes.
    let odd = r#"<x a='>'/><s:wsp  id = "1 > 0" ><s:cNvSpPr/><s:spPr><prstGeom prst='wave' ></prstGeom><y/></s:spPr></s:wsp>é"#;
    let marked = mark(odd).unwrap();
    assert!(
        marked.starts_with(r#"<x a='>'/><s:wsp  id = "1 > 0" ><s:cNvSpPr/><s:spPr><custGeom>"#)
            && marked.ends_with("</custGeom><y/></s:spPr></s:wsp>é"),
        "{marked}"
    );
    assert_eq!(restore(&marked).unwrap(), odd.replace("<prstGeom prst='wave' ></prstGeom>", r#"<prstGeom prst="wave"><avLst/></prstGeom>"#));
    // Markup cut short, or that isn't markup.
    for broken in [
        "<wps:wsp><a:prstGeom",
        "<wps:wsp><a:prstGeom prst=\"wave\">",
        "<",
        "<!--",
        "prstGeom custGeom <",
        "<wps:wsp><a:prstGeom prst=wave/>",
        "<a:custGeom>",
    ] {
        assert_eq!(mark(broken), None, "{broken}");
        assert_eq!(restore(broken), None, "{broken}");
    }
}

#[test]
fn a_stand_in_says_exactly_which_preset_it_is() {
    for (name, ..) in preset::names() {
        for values in
            [vec![], vec![0.0], vec![-1.0, 9_999.0, 10_000.0, -10_001.0], vec![21_599_999.0, -16_667.0, 2.0e9, -2.0e9, 1.0, 7.0, 50_000.0, 100_000.0]]
        {
            let p = Preset::new(name, &values).unwrap();
            let f = stand_in(&p, 70.0, 0.0, 0.5).unwrap();
            assert_eq!(stood_for(&f), Some(p.clone()), "{name} {values:?}");
            // And in markup.
            let text = custom_geometry("a", &packed(&p).unwrap());
            assert_eq!(restore(&text).unwrap(), preset_geometry("a", &p));
        }
    }
    // A drawing that isn't one of ours.
    let drawn = |pts: Vec<[f32; 2]>, closed| Freeform { w: 9.0, h: 9.0, paths: vec![FreePath { pts, closed }], ..Default::default() };
    assert_eq!(stood_for(&drawn(vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], true)), None);
    assert_eq!(stood_for(&drawn(vec![[60.0, 0.0], MARK], false)), None);
    assert_eq!(stood_for(&drawn(vec![[6_000.0, 0.0], MARK], true)), None);
    assert_eq!(stood_for(&drawn(vec![[60.0, 2.0], MARK], true)), None);
    assert_eq!(stood_for(&drawn(vec![[f32::NAN, 0.0], MARK], true)), None);
}

#[test]
fn a_package_without_presets_is_left_alone() {
    let plain = package("<w:r><w:t>Nothing drawn</w:t></w:r>");
    assert_eq!(mark_package(&plain), None);
    assert_eq!(restore_package(plain.clone()), plain);
    assert_eq!(mark_package(b"not a package"), None);
    assert_eq!(restore_package(b"PK\x03\x04".to_vec()), b"PK\x03\x04");
    let known = package(&shape(1, "rect", &[]));
    assert_eq!(mark_package(&known), None);
}
