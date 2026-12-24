// Drawing shapes and text boxes read from `\shp` (#6212): the shape's own description,
// `\shpinst`, is read, and its `\shprslt` copy (for readers without shapes) is not.

use super::*;
use craft_wordmodel::fill::Fill;
use craft_wordmodel::para::{Anchor, FloatAlign, ShapeKind, Wrap};

/// The document's shapes, in order: kind, size, fill, outline, placement and text.
/// (kind, width, height, fill, line colour, float, text) of each shape.
type ShapeRow = (ShapeKind, f32, f32, Option<Fill>, Option<Rgb>, craft_wordmodel::para::Float, String);

fn shapes(d: &Document) -> Vec<ShapeRow> {
    d.body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.objects.iter())
        .filter_map(|o| match o {
            InlineObject::Shape { kind, w, h, fill, stroke, float, story, .. } => {
                let text = story
                    .and_then(|id| d.parts.get(&id))
                    .map(|p| p.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                Some((*kind, *w, *h, fill.clone(), *stroke, float.clone(), text))
            }
            _ => None,
        })
        .collect()
}

/// A text box as Word writes one: shape type 202 with its text in `\shptxt`, and an old-style
/// drawing object holding the same text in `\shprslt`.
const TEXT_BOX: &str = r"{\rtf1\ansi Before\par
{\shp{\*\shpinst\shpleft0\shptop0\shpright5000\shpbottom1400\shpbxcolumn\shpbxignore\shpbypara\shpbyignore\shpwr1\shpwrk0\shpfblwtxt0\shpz2
{\sp{\sn shapeType}{\sv 202}}{\sp{\sn fillColor}{\sv 16445672}}
{\shptxt \pard\plain Boxed note\par}}
{\shprslt{\*\do\dobxcolumn\dobypara\dptxbx{\dptxbxtext \pard\plain Boxed note\par}\dpx0\dpy0\dpxsize5000\dpysize1400}}}
After\par}";

#[test]
fn a_text_box_is_read_with_its_text_fill_and_wrapping() {
    let d = import(TEXT_BOX.as_bytes()).unwrap();
    let s = shapes(&d);
    assert_eq!(s.len(), 1, "{s:?}");
    let (kind, w, h, fill, stroke, float, text) = &s[0];
    assert_eq!(*kind, ShapeKind::TextBox);
    // Twips to points.
    assert_eq!((*w, *h), (250.0, 70.0));
    // `fillColor` is 0x00BBGGRR.
    assert_eq!(*fill, Some(Fill::solid(Rgb(232, 240, 250))));
    // A line unless `fLine` turns it off: Word's black hairline.
    assert_eq!(*stroke, Some(Rgb::BLACK));
    assert_eq!(float.wrap, Wrap::TopAndBottom);
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Column, Anchor::Paragraph));
    assert_eq!((float.x, float.y), (0.0, 0.0));
    assert_eq!(text, "Boxed note");
    // Its text is in the box, once: not also in the body.
    assert!(!d.plain_text(craft_wordmodel::StoryRef::Body).contains("Boxed"), "{}", d.plain_text(craft_wordmodel::StoryRef::Body));
}

#[test]
fn text_box_column_controls_do_not_change_the_body_section() {
    let rtf = TEXT_BOX
        .replace(r"\rtf1\ansi Before", r"\rtf1\ansi\sectd\cols2\colsx720\colno1\colw3000\colsr720\colno2\colw5640 Before")
        .replace(r"\shptxt \pard\plain Boxed note", r"\shptxt \pard\plain\colno1\colw9000\colsr50 Boxed note");
    let body_update = rtf.replace(r"After\par", r"\colw5680 After\par");
    for (input, second_width) in [(&rtf, 282.0), (&body_update, 284.0)] {
        let doc = import(input.as_bytes()).unwrap();
        let sections = doc.sections();
        assert_eq!(sections.len(), 1);
        let columns = &sections[0].1.columns;
        assert_eq!((columns.count, columns.space), (2, 36.0));
        assert_eq!(columns.widths, [(150.0, 36.0), (second_width, 0.0)]);
        let imported = shapes(&doc);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].0, ShapeKind::TextBox);
        assert_eq!(imported[0].6, "Boxed note");
    }
}

#[test]
fn an_arrow_in_a_shape_field_is_read_in_line() {
    // Word writes a shape in line with text as a SHAPE field whose result is the shape, then a
    // picture of it for readers without shapes.
    let rtf = r"{\rtf1\ansi {\field\fldedit\fldlock{\*\fldinst SHAPE  \\* MERGEFORMAT }{\fldrslt
{\shp{\*\shpinst\shpleft0\shptop0\shpright2400\shpbottom800\shpbxcolumn\shpbxignore\shpbypara\shpbyignore\shpwr3\shpwrk0\shpfblwtxt0
{\sp{\sn shapeType}{\sv 13}}{\sp{\sn fillColor}{\sv 42495}}{\sp{\sn posrelh}{\sv 3}}{\sp{\sn posrelv}{\sv 3}}{\sp{\sn fPseudoInline}{\sv 1}}
{\sp{\sn fLine}{\sv 0}}}
{\shprslt{\*\do\dobxcolumn\dobypara\dppolygon\dppolycount3\dpptx0\dppty0\dpptx2400\dppty400\dpptx0\dppty800\dpx0\dpy0\dpxsize2400\dpysize800}}}}}
caption\par}";
    let d = import(rtf.as_bytes()).unwrap();
    let s = shapes(&d);
    assert_eq!(s.len(), 1, "{s:?}");
    let (kind, w, h, fill, stroke, float, _) = &s[0];
    assert_eq!(*kind, ShapeKind::Arrow);
    assert_eq!((*w, *h), (120.0, 40.0));
    assert_eq!(*fill, Some(Fill::solid(Rgb(255, 165, 0))));
    assert_eq!(*stroke, None);
    assert_eq!(float.wrap, Wrap::Inline);
    assert!(d.plain_text(craft_wordmodel::StoryRef::Body).contains("caption"));
}

#[test]
fn a_shape_behind_text_is_placed_on_the_page() {
    let rtf = r"{\rtf1\ansi {\shp{\*\shpinst\shpleft1440\shptop2880\shpright4320\shpbottom4320\shpbxpage\shpbypage\shpwr3\shpfblwtxt1
{\sp{\sn shapeType}{\sv 3}}{\sp{\sn posh}{\sv 2}}{\sp{\sn fFilled}{\sv 0}}{\sp{\sn lineColor}{\sv 255}}{\sp{\sn lineWidth}{\sv 25400}}
{\sp{\sn fFlipH}{\sv 1}}}}Text\par}";
    let d = import(rtf.as_bytes()).unwrap();
    let s = shapes(&d);
    assert_eq!(s.len(), 1, "{s:?}");
    let (kind, w, h, fill, stroke, float, _) = &s[0];
    assert_eq!(*kind, ShapeKind::Ellipse);
    assert_eq!((*w, *h), (144.0, 72.0));
    assert_eq!(*fill, None);
    assert_eq!(*stroke, Some(Rgb(255, 0, 0)));
    assert_eq!(float.wrap, Wrap::BehindText);
    assert_eq!((float.h_rel, float.v_rel), (Anchor::Page, Anchor::Page));
    assert_eq!((float.x, float.y), (72.0, 144.0));
    assert_eq!(float.h_align, Some(FloatAlign::Center));
    assert!(float.flip_h);
    let width = d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
        InlineObject::Shape { stroke_width, .. } => Some(*stroke_width),
        _ => None,
    });
    assert_eq!(width, Some(2.0));
}

#[test]
fn truncated_and_hostile_shapes_do_not_crash() {
    for rtf in [
        r"{\rtf1 Before\par{\shp{\*\shpinst{\shptxt Inside",
        r"{\rtf1 Before\par{\shp{\*\shpinst\shpleft-2147483648\shpright2147483647{\sp{\sn shapeType}{\sv 202}}{\shptxt A\par}}}}",
        r"{\rtf1 Before\par{\shp{\*\shpinst{\sp{\sn shapeType}{\sv 99999999999999999999}}{\sp{\sn fillColor}{\sv -5}}}}}",
        r"{\rtf1 Before\par{\shp{\*\shpinst{\sp{\sn shapeType}{\sv 202}}{\shptxt {\shp{\*\shpinst{\sp{\sn shapeType}{\sv 202}}{\shptxt deeper\par}}}\par}}}}",
        r"{\rtf1 Before\par{\footnote{\shp{\*\shpinst{\sp{\sn shapeType}{\sv 202}}{\shptxt in a note\par}}}}}",
    ] {
        let d = import(rtf.as_bytes()).unwrap();
        assert!(d.plain_text(craft_wordmodel::StoryRef::Body).contains("Before"), "{rtf}");
    }
    // A shape too large for a page is held to Word's largest.
    let d = import(r"{\rtf1 {\shp{\*\shpinst\shpleft-2147483648\shpright2147483647\shpbottom100{\sp{\sn shapeType}{\sv 1}}}}}".as_bytes()).unwrap();
    assert!(shapes(&d).iter().all(|s| s.1 <= 1584.0 && s.2 >= 1.0));
}

#[test]
fn the_flow_reader_is_unchanged() {
    // The public flow reader, `parse`, asks for no shapes: the box's text is left out as before.
    let f = parse(TEXT_BOX.as_bytes()).unwrap();
    let all: String = f.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p.text()) } else { None }).collect();
    assert!(!all.contains("Boxed"), "{all}");
    assert!(f.blocks.iter().all(|b| match b {
        FBlock::Para(p) => p.inlines.iter().all(|i| !matches!(i, Inline::Shape { .. })),
        FBlock::Table(_) => true,
    }));
}
