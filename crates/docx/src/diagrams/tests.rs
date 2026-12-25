use std::sync::Arc;

use wordcraft_doc::graphic::{Graphic, GraphicKind};
use wordcraft_doc::para::{Float, InlineObject};
use wordcraft_doc::smart_art::{SmartArtColors, SmartArtItem, SmartArtLayout, SmartArtSpec};
use wordcraft_doc::{Block, CharProps, Document, Paragraph, Rgb, para_block};

use super::*;

/// The axes the standard has.
const AXES: [&str; 13] =
    ["none", "self", "ch", "des", "desOrSelf", "par", "ancst", "ancstOrSelf", "followSib", "precedSib", "follow", "preced", "root"];

fn spec(layout: SmartArtLayout, items: &[(&str, u8)]) -> SmartArtSpec {
    let items = items.iter().map(|(text, level)| SmartArtItem::new(*text, *level)).collect();
    SmartArtSpec { layout, items, colors: SmartArtColors::ALL[1] }.sanitized()
}

/// Each layout, with nodes in others, two of the same text and one without any.
fn specs() -> Vec<SmartArtSpec> {
    let mut colored = spec(SmartArtLayout::Matrix, &[("One", 0), ("Two", 0), ("Three", 0), ("Four", 0)]);
    colored.items[1].color = Some(Rgb(200, 30, 60));
    let nested = [("One", 0), ("Two", 0), ("in two", 1), ("deeper", 2), ("also in two", 1), ("Two", 0), ("", 0)];
    SmartArtLayout::ALL.into_iter().map(|l| spec(l, &nested)).chain([colored]).chain(SmartArtLayout::ALL.map(SmartArtSpec::sample)).collect()
}

/// The document with a diagram for each of `specs`, as a file.
fn written(specs: &[SmartArtSpec]) -> Vec<u8> {
    let block = |spec: &SmartArtSpec| {
        let graphic = Graphic { kind: GraphicKind::Diagram, w: 400.0, h: 250.0, smart_art: Some(Arc::new(spec.clone())), ..Default::default() };
        let mut p = Paragraph::default();
        let object = InlineObject::Graphic { w: 400.0, h: 250.0, alt: String::new(), float: Float::default(), graphic: Arc::new(graphic) };
        p.insert_object(0, object, &CharProps::default()).unwrap();
        para_block(p)
    };
    let mut doc = Document::default();
    doc.body = specs.iter().map(block).collect();
    crate::write(&doc).unwrap()
}

fn read_back(bytes: &[u8]) -> Vec<Option<SmartArtSpec>> {
    let doc = crate::read(bytes).unwrap();
    let paragraphs = doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p) } else { None });
    let of = |o: &InlineObject| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.smart_art.as_deref().cloned()) } else { None };
    paragraphs.flat_map(|p| p.live_objects().into_iter().filter_map(of).collect::<Vec<_>>()).collect()
}

fn all(bytes: &[u8]) -> Vec<Diagram> {
    let found = std::cell::RefCell::new(Vec::new());
    changed(bytes, |d| {
        found.borrow_mut().push(Diagram { names: d.names.clone(), parts: d.parts.clone(), size: d.size });
        // Something changed for each, so that none is met twice.
        Some(vec![d.parts.data.clone()])
    });
    found.into_inner()
}

fn points<'a>(d: &'a Diagram, kind: &'a str) -> impl Iterator<Item = &'a El> {
    d.parts.data.child("dgm:ptLst").unwrap().children("dgm:pt").filter(move |p| p.attr("type").unwrap_or("node") == kind)
}

fn links<'a>(d: &'a Diagram, kind: &'a str) -> impl Iterator<Item = (&'a str, &'a str, u32)> {
    let all = d.parts.data.child("dgm:cxnLst").unwrap().children("dgm:cxn").filter(move |c| c.attr("type") == Some(kind));
    all.map(move |c| (c.attr("srcId").unwrap(), c.attr("destId").unwrap(), c.attr_u32(if kind == "presOf" { "destOrd" } else { "srcOrd" }).unwrap()))
}

fn letters(e: &El) -> String {
    e.find_all("a:t").map(El::deep_text).collect()
}

#[test]
fn a_diagram_stays_one_that_can_be_edited() {
    let specs = specs();
    let bytes = written(&specs);
    assert_eq!(read_back(&bytes), specs.iter().cloned().map(Some).collect::<Vec<_>>());
    // A second save says the same.
    let again = crate::write(&crate::read(&bytes).unwrap()).unwrap();
    let parts = |bytes: &[u8]| all(bytes).into_iter().map(|d| d.parts).collect::<Vec<_>>();
    assert_eq!(parts(&bytes).len(), specs.len());
    assert!(parts(&bytes) == parts(&again));
}

#[test]
fn every_shape_is_shown_by_a_point_and_every_node_by_a_shape() {
    for (d, spec) in all(&written(&specs())).iter().zip(specs()) {
        let shapes: Vec<&El> = d.parts.drawing.child("dsp:spTree").unwrap().children("dsp:sp").collect();
        let (root, own): (Vec<&El>, Vec<&El>) = points(d, "pres").partition(|p| p.child_attr("dgm:prSet", "presStyleLbl").is_none());
        let id = |e: &El| e.attr("modelId").unwrap().to_string();
        let [root] = root.as_slice() else { panic!("{:?}: {} points above the others", spec.layout, root.len()) };
        // The shapes in order, all of the first point.
        assert_eq!(own.iter().map(|p| id(p)).collect::<Vec<_>>(), shapes.iter().map(|s| id(s)).collect::<Vec<_>>(), "{:?}", spec.layout);
        let parts: Vec<_> = links(d, "presParOf").map(|(from, to, at)| (from.to_string(), to.to_string(), at)).collect();
        assert_eq!(parts, shapes.iter().zip(0..).map(|(s, at)| (id(root), id(s), at)).collect::<Vec<_>>());
        // Each paragraph of a shape is the text of the node it shows there.
        let nodes: HashMap<String, String> = points(d, "node").map(|p| (id(p), letters(p))).collect();
        for shape in &shapes {
            let shown: Vec<_> = links(d, "presOf").filter(|(_, to, _)| *to == id(shape)).map(|(from, _, at)| (at, nodes[from].clone())).collect();
            let text = |p: &El| letters(p).trim_start_matches("• ").to_string();
            let paragraphs = shape.child("dsp:txBody").map(|t| t.children("a:p").map(text).collect::<Vec<_>>()).unwrap_or_default();
            assert_eq!(shown, (0..).zip(paragraphs).collect::<Vec<_>>(), "{:?}", spec.layout);
        }
        let shown: HashSet<&str> = links(d, "presOf").map(|(from, ..)| from).collect();
        assert!(nodes.keys().all(|n| shown.contains(n.as_str())), "{:?}", spec.layout);
    }
}

#[test]
fn the_layout_places_the_shapes_where_they_are_drawn() {
    for d in all(&written(&specs())) {
        let first = d.parts.layout.child("dgm:layoutNode").unwrap();
        let choice = first.child("dgm:choose").unwrap();
        let (drawn, other) = (choice.child("dgm:if").unwrap(), choice.child("dgm:else").unwrap());
        assert_eq!(drawn.attr_u32("val"), Some(points(&d, "node").count() as u32));
        assert!(other.child("dgm:alg").is_some(), "the layout for other numbers of nodes is still there");
        let limits = drawn.child("dgm:constrLst").unwrap();
        for (i, shape) in d.parts.drawing.child("dsp:spTree").unwrap().children("dsp:sp").enumerate() {
            let frame = shape.path(&["dsp:spPr", "a:xfrm"]).unwrap();
            let is = |kind: &str| {
                let one =
                    limits.children("dgm:constr").find(|c| c.attr("type") == Some(kind) && c.attr("forName") == Some(&format!("shape{}", i + 1)));
                one.unwrap().attr_f64("fact").unwrap()
            };
            let of = |part: &str, name: &str| frame.child(part).unwrap().attr_f64(name).unwrap();
            for (kind, part, name, whole) in
                [("l", "a:off", "x", d.size.0), ("t", "a:off", "y", d.size.1), ("w", "a:ext", "cx", d.size.0), ("h", "a:ext", "cy", d.size.1)]
            {
                assert!((is(kind) * whole - of(part, name)).abs() < 10.0, "{kind} of shape {i}");
            }
        }
        for axis in d.parts.layout.descendants().filter_map(|e| e.attr("axis")) {
            assert!(axis.split(' ').all(|a| AXES.contains(&a)), "{axis}");
        }
    }
}

#[test]
fn a_diagram_another_program_has_changed_stays_as_it_is() {
    let bytes = written(&[spec(SmartArtLayout::Process, &[("One", 0), ("Two", 0)])]);
    let mut package = Package::open(&bytes).unwrap();
    let data = package.text("word/diagrams/data1.xml").unwrap();
    // A point that shows something of another program, and one that says more than ours.
    for new in [
        data.replace("type=\"pres\"", "type=\"pres\" cxnId=\"0\""),
        data.replacen("-000000400001}\" type=\"pres\"", "-0BADCAFE0000}\" type=\"pres\"", 1),
    ] {
        assert_ne!(new, data);
        let other = package.with(HashMap::from([("word/diagrams/data1.xml".to_string(), new.clone())]), std::iter::empty(), &HashSet::new()).unwrap();
        assert!(read(&other).is_none());
        assert_eq!(read_back(&other), [None]);
        let again = crate::write(&crate::read(&other).unwrap()).unwrap();
        let kept = craft_xml::parse(new.as_bytes()).unwrap();
        for list in ["dgm:ptLst", "dgm:cxnLst"] {
            assert!(all(&again)[0].parts.data.child(list) == kept.child(list), "{list}");
        }
    }
}
