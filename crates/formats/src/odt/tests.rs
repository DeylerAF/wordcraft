//! What LibreOffice settles in an OpenDocument text that leaves it open, measured with files of a
//! few lines, and what the shared reader and writer pass over, read and written.

use std::sync::Arc;

use craft_odf::{Limits, Package};
use wordcraft_doc::numbering::LevelSuffix;
use wordcraft_doc::para::{Anchor, COLUMN_BREAK, Float, InlineObject};
use wordcraft_doc::props::{Border, BorderStyle, Borders, Rgb, TabAlign, TabLeader, TabStop};
use wordcraft_doc::section::SectionProps;
use wordcraft_doc::styles::{Style, StyleKind};
use wordcraft_doc::{Block, CharProps, Document, Paragraph, PartKind, para_block};

use super::{export, export_flat, import, import_flat, settle};

/// The parts of a flat text, each empty or the elements that go in it.
#[derive(Clone, Copy, Default)]
struct Text<'a> {
    settings: &'a str,
    styles: &'a str,
    automatic: &'a str,
    masters: &'a str,
    body: &'a str,
}

/// The default paragraph style, Standard and a page of 10 by 12 cm with its margins.
const BASE: &str = r#"<style:default-style style:family="paragraph"><style:text-properties fo:font-size="12pt"/></style:default-style><style:style style:name="Standard" style:family="paragraph"/>"#;
const PAGE: &str = r#"<style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="10cm" fo:page-height="12cm" fo:margin="1cm"/></style:page-layout>"#;
const MASTER: &str = r#"<style:master-page style:name="Standard" style:page-layout-name="pm1"/>"#;

impl Text<'_> {
    fn flat(&self) -> String {
        let settings = match self.settings {
            "" => String::new(),
            items => {
                let items: String = items
                    .split_whitespace()
                    .filter_map(|item| item.split_once('='))
                    .map(|(name, on)| format!(r#"<config:config-item config:name="{name}" config:type="boolean">{on}</config:config-item>"#))
                    .collect();
                format!(
                    r#"<office:settings><config:config-item-set config:name="ooo:configuration-settings">{items}</config:config-item-set></office:settings>"#
                )
            }
        };
        let masters = if self.masters.is_empty() { MASTER } else { self.masters };
        let page = if self.automatic.contains("<style:page-layout ") { "" } else { PAGE };
        format!(
            r#"<?xml version="1.0"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" xmlns:ooo="http://openoffice.org/2004/office" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">{settings}<office:styles>{BASE}{}</office:styles><office:automatic-styles>{page}{}</office:automatic-styles><office:master-styles>{masters}</office:master-styles><office:body><office:text>{}</office:text></office:body></office:document>"#,
            self.styles, self.automatic, self.body
        )
    }

    fn open(&self) -> Document {
        import_flat(self.flat().as_bytes()).unwrap()
    }
}

fn cm(v: f32) -> f32 {
    v * 72.0 / 2.54
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.06
}

fn para(blocks: &[Arc<Block>], at: usize) -> &Paragraph {
    blocks.get(at).and_then(|b| b.as_para()).unwrap()
}

/// The left indent of a paragraph and that of its first line, with those of its list: over those of
/// its style where the paragraph itself is in the list, under them where the style is.
fn indents(doc: &Document, at: usize) -> (f32, f32) {
    let p = para(&doc.body, at);
    let rp = doc.styles.resolve_para(&p.props);
    let level = rp.numbering.as_ref().and_then(|n| doc.numbering.level(n.num, n.level));
    let of = |own: fn(&wordcraft_doc::ParaProps) -> Option<f32>, list: fn(&wordcraft_doc::numbering::Level) -> f32| {
        let style = || doc.styles.chain(p.props.style.as_deref()?).into_iter().rev().find_map(|s| own(&s.para));
        let list = level.map(list);
        own(&p.props).or_else(|| if p.props.numbering.is_some() { list.or_else(style) } else { style().or(list) }).unwrap_or(0.0)
    };
    (of(|p| p.indent_left, |l| l.indent), of(|p| p.indent_first, |l| -l.hanging))
}

/// Where the tab stops of a body paragraph are, from the margin.
fn stops(doc: &Document, at: usize) -> Vec<f32> {
    doc.styles.resolve_para(&para(&doc.body, at).props).tabs.iter().map(|t| t.pos).collect()
}

fn header_of<'a>(doc: &'a Document, sec: &SectionProps) -> &'a [Arc<Block>] {
    sec.headers.default.and_then(|id| doc.parts.get(&id)).map(|p| p.blocks.as_slice()).unwrap_or_default()
}

fn footer_of<'a>(doc: &'a Document, sec: &SectionProps) -> &'a [Arc<Block>] {
    sec.footers.default.and_then(|id| doc.parts.get(&id)).map(|p| p.blocks.as_slice()).unwrap_or_default()
}

/// Saved and opened again, as a package and as a flat file.
fn saved(doc: &Document) -> [(&'static str, Document); 2] {
    let package = import(&export(doc).unwrap()).unwrap();
    [("odt", package), ("fodt", import_flat(&export_flat(doc).unwrap()).unwrap())]
}

#[test]
fn a_page_that_names_no_margins_has_two_centimetres_of_them() {
    let margins = |layout: &str| {
        let automatic = format!(r#"<style:page-layout style:name="pm1">{layout}</style:page-layout>"#);
        let s = Text { automatic: &automatic, body: "<text:p>a</text:p>", ..Text::default() }.open().last_section;
        [s.margin_top, s.margin_bottom, s.margin_left, s.margin_right]
    };
    let size = r#"fo:page-width="15cm" fo:page-height="20cm""#;
    let all = |found: [f32; 4], wanted: [f32; 4]| found.into_iter().zip(wanted).all(|(f, w)| near(f, cm(w)));
    assert!(all(margins(&format!("<style:page-layout-properties {size}/>")), [2.0; 4]));
    assert!(all(margins(""), [2.0; 4]), "a layout without properties");
    assert!(all(margins(&format!(r#"<style:page-layout-properties {size} fo:margin="1cm"/>"#)), [1.0; 4]), "one for all sides");
    let some = margins(&format!(r#"<style:page-layout-properties {size} fo:margin-top="1cm" fo:margin-left="0cm"/>"#));
    assert!(all(some, [1.0, 2.0, 0.0, 2.0]), "{some:?}");
    let both = margins(&format!(r#"<style:page-layout-properties {size} fo:margin="3cm" fo:margin-left="1cm"/>"#));
    assert!(all(both, [3.0, 3.0, 1.0, 3.0]), "{both:?}");
    // the room a page keeps inside lines it does not have
    let kept =
        margins(&format!(r#"<style:page-layout-properties {size} fo:margin="1cm" fo:margin-top = '2cm' fo:padding="0.5cm" fo:border="none"/>"#));
    assert!(all(kept, [2.5, 1.5, 1.5, 1.5]), "{kept:?}");
    let kept = margins(&format!(r#"<style:page-layout-properties {size} fo:padding-left="0.5cm"/>"#));
    assert!(all(kept, [2.0, 2.0, 2.5, 2.0]), "{kept:?}");
    // a length that is none of paper
    let odd = margins(&format!(r#"<style:page-layout-properties {size} fo:margin-top="2em" fo:margin-left="10%" fo:margin-right="1cm"/>"#));
    assert!(all(odd, [2.0, 2.0, 2.0, 1.0]), "{odd:?}");
}

/// A list as OpenOffice wrote it before its version 3 (`text:space-before` and so on), and
/// paragraphs of it with indents of their own.
#[test]
fn a_list_placed_the_old_way_keeps_its_place() {
    let level = |at: usize, properties: &str| {
        format!(
            r#"<text:list-level-style-number text:level="{at}" style:num-suffix="." style:num-format="1"><style:list-level-properties {properties}/></text:list-level-style-number>"#
        )
    };
    let old = format!(
        r#"<text:list-style style:name="L1">{}{}{}</text:list-style>"#,
        level(1, r#"text:space-before="1cm" text:min-label-width="0.8cm""#),
        level(2, r#"text:space-before="2cm" text:min-label-width="1cm" text:min-label-distance="0.2cm" fo:text-align="end""#),
        level(3, r#"text:space-before="3cm" text:min-label-width="0.1cm" text:min-label-distance="0.3cm""#),
    );
    let new = r#"<text:list-style style:name="L2"><text:list-level-style-number text:level="1" style:num-suffix="." style:num-format="1"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:margin-left="2cm" fo:text-indent="-0.5cm"/></style:list-level-properties></text:list-level-style-number></text:list-style>"#;
    let own = r#"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:margin-left="0.5cm" fo:text-indent="0.3cm"/></style:style>"#;
    let body = r#"<text:list text:style-name="L1"><text:list-item><text:p>one</text:p><text:list><text:list-item><text:p>two</text:p><text:list><text:list-item><text:p>three</text:p></text:list-item></text:list></text:list-item></text:list></text:list-item><text:list-item><text:p text:style-name="P1">own</text:p></text:list-item></text:list><text:list text:style-name="L2"><text:list-item><text:p>new</text:p></text:list-item><text:list-item><text:p text:style-name="P1">own</text:p></text:list-item></text:list><text:p text:style-name="P1">out</text:p>"#;
    let mut doc = Text { automatic: &format!("{old}{new}{own}"), body, ..Text::default() }.open();
    for turn in 0..3 {
        let at = |i: usize| indents(&doc, i);
        assert!(near(at(0).0, cm(1.8)) && near(at(0).1, -cm(0.8)), "{turn} the room of the label: {:?}", at(0));
        assert!(near(at(1).0, cm(3.0)) && near(at(1).1, -cm(0.2)), "{turn} a label at the right of its room: {:?}", at(1));
        // a label wider than its room: the other lines start after the room, the text of the first
        // at the distance from the label
        assert!(near(at(2).0, cm(3.1)) && near(at(2).1, -cm(0.1)), "{turn} {:?}", at(2));
        let [stop] = stops(&doc, 2)[..] else { panic!("{turn} {:?}", stops(&doc, 2)) };
        assert!(stop > cm(3.3) + 6.0 && stop < cm(3.3) + 12.0, "{turn} {stop}");
        // the indents of the paragraph and of the list together, only where the list is of the old kind
        assert!(near(at(3).0, cm(2.3)) && near(at(3).1, cm(0.3 - 0.8)), "{turn} {:?}", at(3));
        assert!(near(at(4).0, cm(2.0)) && near(at(4).1, -cm(0.5)), "{turn} {:?}", at(4));
        assert!(near(at(5).0, cm(0.5)) && near(at(5).1, cm(0.3)), "{turn} {:?}", at(5));
        assert!(near(at(6).0, cm(0.5)) && near(at(6).1, cm(0.3)), "{turn} {:?}", at(6));
        doc = import(&export(&doc).unwrap()).unwrap();
    }
}

/// Where the text starts depends on each label: "10." needs more room than "9.".
#[test]
fn a_wide_label_moves_the_text_after_it() {
    let list = |level: &str| format!(r#"<text:list-style style:name="L1">{level}</text:list-style>"#);
    let level = |format: &str| {
        list(&format!(
            r#"<text:list-level-style-number text:level="1" style:num-suffix="." style:num-format="{format}"><style:list-level-properties text:min-label-width="0.5cm"/></text:list-level-style-number>"#
        ))
    };
    let items = |how_many: usize, first: &str| {
        let rest: String = (1..how_many).map(|i| format!("<text:list-item><text:p>{i}</text:p></text:list-item>")).collect();
        format!(r#"<text:list text:style-name="L1"><text:list-item{first}><text:p>a</text:p></text:list-item>{rest}</text:list>"#)
    };
    let open = |automatic: &str, body: &str| Text { automatic, body, ..Text::default() }.open();
    let doc = open(&level("1"), &items(12, ""));
    let found: Vec<usize> = (0..12).filter(|i| !stops(&doc, *i).is_empty()).collect();
    assert_eq!(found, [9, 10, 11], "the ones with two digits");
    let ten = stops(&doc, 9);
    assert!(ten.len() == 1 && ten[0] > cm(0.5) && ten[0] < cm(0.5) + 6.0, "{ten:?}");
    // a list that starts further on, one that goes on, a paragraph without a label, and letters
    let doc = open(&level("1"), &items(2, r#" text:start-value="9""#));
    assert!(stops(&doc, 0).is_empty() && stops(&doc, 1).len() == 1);
    let more = items(2, "").replace("<text:list ", r#"<text:list text:continue-numbering="true" "#);
    let doc = open(&level("1"), &(items(9, "") + "<text:p>between</text:p>" + &more));
    assert!(stops(&doc, 8).is_empty() && stops(&doc, 10).len() == 1, "{:?}", stops(&doc, 10));
    let body = items(1, r#" text:start-value="10""#).replace("<text:p>a</text:p>", "<text:p>a</text:p><text:p>and more</text:p>");
    let doc = open(&level("1"), &body);
    assert!(stops(&doc, 0).len() == 1 && stops(&doc, 1).is_empty());
    let doc = open(&level("i"), &items(8, ""));
    let found: Vec<usize> = (0..8).filter(|i| !stops(&doc, *i).is_empty()).collect();
    assert_eq!(found, [6, 7], "vii and viii");
}

/// The first line indent of a paragraph with a label does not count where the settings do not say
/// that it does, and a file without settings is new.
#[test]
fn the_first_line_of_a_labelled_paragraph_is_as_the_settings_say() {
    let old = r#"<text:list-style style:name="L1"><text:list-level-style-number text:level="1" style:num-format="1"><style:list-level-properties text:min-label-width="1cm"/></text:list-level-style-number></text:list-style>"#;
    let new = r#"<text:list-style style:name="L2"><text:list-level-style-number text:level="1" style:num-format="1"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:margin-left="2cm" fo:text-indent="-1cm"/></style:list-level-properties></text:list-level-style-number></text:list-style>"#;
    let own = r#"<style:style style:name="P1" style:family="paragraph"><style:paragraph-properties fo:margin-left="1cm" fo:text-indent="-0.5cm"/></style:style>"#;
    let list = |name: &str| {
        format!(
            r#"<text:list text:style-name="{name}"><text:list-item><text:p text:style-name="P1">a</text:p><text:p text:style-name="P1">b</text:p></text:list-item></text:list>"#
        )
    };
    let (automatic, body) = (format!("{old}{new}{own}"), list("L1") + &list("L2"));
    let named = "IgnoreFirstLineIndentInNumbering=";
    for (settings, counts) in [("", true), ("AddParaTableSpacing=true", false), (&format!("{named}true"), false), (&format!("{named}false"), true)] {
        let mut doc = Text { automatic: &automatic, body: &body, settings, ..Text::default() }.open();
        for turn in 0..2 {
            let at = |i: usize| indents(&doc, i);
            let first = if counts { -0.5 } else { 0.0 };
            assert!(near(at(0).0, cm(2.0)) && near(at(0).1, cm(first - 1.0)), "{settings} {turn}: {:?}", at(0));
            assert!(near(at(1).0, cm(2.0)) && near(at(1).1, cm(-0.5)), "{settings} {turn}, no label: {:?}", at(1));
            assert!(near(at(2).0, cm(1.0)) && near(at(2).1, cm(first)), "{settings} {turn}, the later way: {:?}", at(2));
            doc = import(&export(&doc).unwrap()).unwrap();
        }
    }
}

/// A tab, a space or nothing follows a label, and the tab may have a stop of its own.
#[test]
fn what_follows_a_label_is_kept() {
    let level = |at: usize, how: &str| {
        format!(
            r#"<text:list-level-style-number text:level="{at}" style:num-suffix=")" style:num-format="1"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment {how} fo:margin-left="{at}cm" fo:text-indent="-0.5cm"/></style:list-level-properties></text:list-level-style-number>"#
        )
    };
    let automatic = format!(
        r#"<text:list-style style:name="L1">{}{}{}{}</text:list-style>"#,
        level(1, r#"text:label-followed-by="listtab" text:list-tab-stop-position="1cm""#),
        level(2, r#"text:label-followed-by="space""#),
        level(3, r#"text:label-followed-by="nothing""#),
        level(4, r#"text:label-followed-by="listtab" text:list-tab-stop-position="6cm""#),
    );
    let inner = |name: &str, inside: &str| format!("<text:list-item><text:p>{name}</text:p>{inside}</text:list-item>");
    let nested = ["four", "three", "two"].iter().fold(String::new(), |inside, name| format!("<text:list>{}</text:list>", inner(name, &inside)));
    let body = format!(r#"<text:list text:style-name="L1">{}</text:list>"#, inner("one", &nested));
    let mut doc = Text { automatic: &automatic, body: &body, ..Text::default() }.open();
    for turn in 0..3 {
        let num = para(&doc.body, 0).props.numbering.unwrap().num;
        let said: Vec<_> = (0..4).map(|l| doc.numbering.level(num, l).map(|l| (l.text.clone(), l.suffix, l.tab.map(f32::round))).unwrap()).collect();
        let text = |n: u8| format!("%{n})");
        let wanted = [
            (text(1), LevelSuffix::Tab, None),
            (text(2), LevelSuffix::Space, None),
            (text(3), LevelSuffix::Nothing, None),
            (text(4), LevelSuffix::Tab, Some(170.0)),
        ];
        assert_eq!(said, wanted, "{turn}");
        let bytes = export(&doc).unwrap();
        let content = String::from_utf8(Package::open(&bytes, &Limits::DEFAULT).unwrap().read("content.xml").unwrap().unwrap()).unwrap();
        assert!(!content.contains(['\u{F8E0}', '\u{F8E1}']) && content.matches("list-tab-stop-position").count() == 1, "{content}");
        doc = import(&bytes).unwrap();
    }
}

#[test]
fn headings_placed_the_old_way_keep_their_places() {
    let headings = r#"<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="1"/><style:style style:name="Heading_20_2" style:display-name="Heading 2" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="2"><style:paragraph-properties fo:margin-top="6pt"/></style:style>"#;
    let body = r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">a</text:h><text:h text:style-name="Heading_20_2" text:outline-level="2">b</text:h>"#;
    let open =
        |outline: &str| Text { styles: &format!("{headings}<text:outline-style>{outline}</text:outline-style>"), body, ..Text::default() }.open();
    // Without a number there is no label: the heading itself is indented.
    let doc = open(
        r#"<text:outline-level-style text:level="1" style:num-format=""><style:list-level-properties text:min-label-distance="0.381cm"/></text:outline-level-style><text:outline-level-style text:level="2" style:num-format=""><style:list-level-properties text:space-before="1cm" text:min-label-width="0.5cm"/></text:outline-level-style>"#,
    );
    assert!(near(indents(&doc, 0).0, 0.0) && near(indents(&doc, 1).0, cm(1.0)), "{:?}", indents(&doc, 1));
    // With numbers: the levels a heading shows are the ones that have a number.
    let doc = open(
        r#"<text:outline-level-style text:level="1" style:num-format=""><style:list-level-properties/></text:outline-level-style><text:outline-level-style text:level="2" style:num-format="1" text:display-levels="2"><style:list-level-properties text:space-before="0.5cm" text:min-label-width="1cm"/></text:outline-level-style>"#,
    );
    let h2 = doc.styles.resolve_para(&para(&doc.body, 1).props);
    let level = h2.numbering.as_ref().and_then(|n| doc.numbering.level(n.num, n.level)).unwrap();
    assert_eq!(level.text, "%2", "not the dot of a number that is not there");
    assert!(near(indents(&doc, 1).0, cm(1.5)) && near(indents(&doc, 1).1, -cm(1.0)), "{:?}", indents(&doc, 1));
}

#[test]
fn what_the_settings_of_a_text_leave_open_is_as_in_libreoffice() {
    let says = |settings: &str| {
        let text = Text { settings, body: "<text:p>a</text:p>", ..Text::default() };
        let doc = text.open();
        for (ext, again) in saved(&doc) {
            let of = |d: &Document| (d.settings.sum_paragraph_spacing, d.settings.odf.as_ref().is_some_and(|o| o.tabs_from_indent));
            assert_eq!(of(&again), of(&doc), "{ext} {settings}");
        }
        (doc.settings.sum_paragraph_spacing, doc.settings.odf.is_some_and(|o| o.tabs_from_indent))
    };
    // The space between two paragraphs is that of both, and a tab stop is measured from the indent.
    assert_eq!(says(""), (true, true), "no settings at all");
    assert_eq!(says("AddExternalLeading=true"), (true, true), "others");
    assert_eq!(says("AddParaTableSpacing=false"), (false, true));
    assert_eq!(says("AddParaTableSpacing=false TabsRelativeToIndent=false"), (false, false));
    assert_eq!(says("TabsRelativeToIndent=false AddParaTableSpacing=true"), (true, false));
}

const BANDS: &str = r#"<style:master-page style:name="Standard" style:page-layout-name="pm1"><style:header><text:p text:style-name="MP1">H</text:p><text:p>I</text:p></style:header><style:footer><text:p>F</text:p></style:footer></style:master-page>"#;

/// A page whose header and footer have the bands `header` and `footer`.
fn banded(header: &str, footer: &str) -> Document {
    import_flat(banded_text(header, footer).as_bytes()).unwrap()
}

fn banded_text(header: &str, footer: &str) -> String {
    let automatic = format!(
        r#"<style:style style:name="MP1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:margin-left="0.5cm"/></style:style><style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="10cm" fo:page-height="12cm" fo:margin="1cm"/><style:header-style><style:header-footer-properties {header}</style:header-style><style:footer-style><style:header-footer-properties {footer}</style:footer-style></style:page-layout>"#
    );
    Text { automatic: &automatic, masters: BANDS, body: "<text:p>a</text:p>", ..Text::default() }.flat()
}

fn shapes(blocks: &[Arc<Block>]) -> Vec<(&InlineObject, &Float)> {
    let objects = blocks.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects);
    objects.filter_map(|o| Some((o, o.frame()?.2))).collect()
}

#[test]
fn a_band_as_tall_as_its_text_gives_it_its_look() {
    let doc = banded(
        r##"fo:min-height="0cm" fo:margin-bottom="0.3cm" fo:background-color="#ffeecc" fo:border-bottom="1pt solid #ff0000" fo:padding="0.1cm" fo:margin-left="0.2cm"/>"##,
        r#"fo:min-height="0cm" fo:margin-top="0.3cm"/>"#,
    );
    let head = header_of(&doc, &doc.last_section);
    let (first, last) = (para(head, 0), para(head, 1));
    let shade = |p: &Paragraph| doc.styles.resolve_para(&p.props).shading;
    assert_eq!((shade(first), shade(last)), (Some(Rgb(0xff, 0xee, 0xcc)), Some(Rgb(0xff, 0xee, 0xcc))));
    let below = |p: &Paragraph| doc.styles.resolve_para(&p.props).borders.and_then(|b| b.bottom).filter(Border::is_visible);
    assert!(below(first).is_none(), "the line is under the last one");
    let line = below(last).unwrap();
    assert!(line.color == Some(Rgb(0xff, 0, 0)) && near(line.width, 1.0) && near(line.space, cm(0.1)), "{line:?}");
    // the margin of the band is added to the one of the paragraph
    let left = |p: &Paragraph| doc.styles.resolve_para(&p.props).indent_left;
    assert!(near(left(first), cm(0.7)) && near(left(last), cm(0.2)), "{} {}", left(first), left(last));
    assert!(shapes(head).is_empty());
    assert!(shade(para(footer_of(&doc, &doc.last_section), 0)).is_none());
}

#[test]
fn a_band_taller_than_its_text_is_a_shape_behind_it() {
    let doc = banded(
        r##"fo:min-height="4cm" fo:margin-bottom="1cm" fo:background-color="#ffeecc" fo:border-bottom="2pt solid #0000ff"/>"##,
        r#"fo:min-height="3cm" fo:margin-top="1cm"/>"#,
    );
    let head = header_of(&doc, &doc.last_section);
    let drawn = shapes(head);
    let boxes: Vec<[f32; 4]> = drawn.iter().map(|(o, f)| [f.x, f.y, o.frame().unwrap().0, o.frame().unwrap().1]).collect();
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    let is = |found: [f32; 4], wanted: [f32; 4]| found.into_iter().zip(wanted).all(|(f, w)| near(f, w));
    assert!(is(boxes[0], [cm(1.0), cm(1.0), cm(8.0), cm(3.0)]), "the band without its spacing: {boxes:?}");
    assert!(is(boxes[1], [cm(1.0), cm(4.0) - 2.0, cm(8.0), 2.0]), "the line at its bottom: {boxes:?}");
    assert!(drawn.iter().all(|(_, f)| f.h_rel == Anchor::Page && f.v_rel == Anchor::Page));
    assert!(doc.styles.resolve_para(&para(head, 0).props).shading.is_none());
    // The text of a footer starts at the top of its band: what is left of it is below the text.
    let foot = doc.styles.resolve_para(&para(footer_of(&doc, &doc.last_section), 0).props);
    assert!(foot.space_after > cm(2.0) - 20.0 && foot.space_after < cm(2.0) - 10.0, "{}", foot.space_after);
}

#[test]
fn the_picture_of_a_band_is_not_that_of_the_page() {
    let picture =
        r#"><style:background-image xlink:href="Pictures/some.png" xlink:type="simple" style:repeat="stretch"/></style:header-footer-properties>"#;
    let picture = |repeat: &str| picture.replace("stretch", repeat);
    let open = |header: &str| {
        let package = super::package_of(banded_text(header, r#"fo:min-height="0cm"/>"#).as_bytes()).unwrap();
        let (mut all, mut out) = (Package::open(&package, &Limits::DEFAULT).unwrap(), craft_zip::Writer::new());
        for name in all.names().map(str::to_string).collect::<Vec<_>>() {
            out.add(&name, &all.read(&name).unwrap().unwrap(), craft_zip::Compression::Stored).unwrap();
        }
        out.add("Pictures/some.png", &crate::tests::png(), craft_zip::Compression::Stored).unwrap();
        import(&out.finish().unwrap()).unwrap()
    };
    let doc = open(&format!(r#"fo:min-height="3cm" fo:margin-bottom="0cm"{}"#, picture("stretch")));
    assert!(doc.settings.page_picture.is_none(), "{:?}", doc.settings.page_picture);
    let drawn = shapes(header_of(&doc, &doc.last_section));
    let [(InlineObject::Image { w, h, .. }, float)] = drawn.as_slice() else { panic!("{} objects", drawn.len()) };
    assert!(near(*w, cm(8.0)) && near(*h, cm(3.0)) && near(float.x, cm(1.0)) && near(float.y, cm(1.0)), "{w} {h} {float:?}");
    // A small picture that would be needed many times is left out, and is not the page's either.
    let doc = open(&format!(r#"fo:min-height="3cm" fo:margin-bottom="0cm"{}"#, picture("repeat")));
    assert!(doc.settings.page_picture.is_none() && shapes(header_of(&doc, &doc.last_section)).is_empty());
}

const CHAPTERS: &str = r##"<style:style style:name="Heading" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:keep-together="always"/></style:style><style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Heading" style:default-outline-level="1"><style:paragraph-properties fo:break-before="page" fo:background-color="#ddeeff" fo:border-left="none" fo:border-right="none" fo:border-top="none" fo:border-bottom="3pt double #112233" fo:padding="0.1cm" fo:widows="0" fo:orphans="0"><style:tab-stops><style:tab-stop style:position="8cm" style:type="right" style:leader-style="dotted" style:leader-text="."/></style:tab-stops></style:paragraph-properties></style:style><style:style style:name="Own" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="page" fo:keep-together="always"/></style:style>"##;

#[test]
fn heading_styles_say_all_they_said() {
    let automatic = r#"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Heading_20_1"><style:paragraph-properties fo:break-before="auto" fo:border="none"/></style:style>"#;
    let body = r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">a</text:h><text:h text:style-name="P1" text:outline-level="1">b</text:h><text:p text:style-name="Own">c</text:p><table:table><table:table-column/><table:table-row><table:table-cell><text:h text:style-name="P1" text:outline-level="1">d</text:h></table:table-cell></table:table-row></table:table>"#;
    let mut doc = Text { styles: CHAPTERS, automatic, body, ..Text::default() }.open();
    for (turn, flat) in [(0, false), (1, true), (2, false)] {
        let heading = doc.styles.get("Heading1").unwrap().para.clone();
        assert_eq!((heading.page_break_before, heading.keep_lines, heading.widow_control), (Some(true), Some(true), Some(false)), "{turn}");
        assert_eq!(heading.shading, Some(Rgb(0xdd, 0xee, 0xff)), "{turn}");
        let line = heading.borders.unwrap().bottom.unwrap();
        // 3 pt are the two lines and the gap in the file, and each of them in the document
        assert!(line.style == BorderStyle::Double && near(line.width, 1.0) && line.color == Some(Rgb(0x11, 0x22, 0x33)), "{turn} {line:?}");
        let stop = heading.tabs.as_ref().and_then(|t| t.first().copied()).unwrap();
        assert!(near(stop.pos, cm(8.0)) && stop.align == TabAlign::Right && stop.leader == TabLeader::Dot, "{turn} {stop:?}");
        let own = &doc.styles.styles.iter().find(|s| s.name == "Own").unwrap().para;
        assert_eq!((own.page_break_before, own.keep_lines), (Some(true), Some(true)), "{turn}");
        // a heading that takes the page break and the lines of its style away, in a table too
        let of = |p: &Paragraph| doc.styles.resolve_para(&p.props);
        assert!(of(para(&doc.body, 0)).page_break_before && of(para(&doc.body, 2)).page_break_before, "{turn}");
        let Block::Table(table) = &*doc.body[3] else { panic!("{turn}: no table") };
        for p in [para(&doc.body, 1), para(&table.rows[0].cells[0].blocks, 0)] {
            let rp = of(p);
            assert!(!rp.page_break_before && !rp.borders.is_some_and(|b| b.any_visible()), "{turn}");
            assert!(p.props.tabs.as_ref().is_none_or(|t| t.iter().all(|t| t.pos < cm(9.0))), "{turn}: a mark is left {:?}", p.props.tabs);
        }
        doc = if flat { import_flat(&export_flat(&doc).unwrap()).unwrap() } else { import(&export(&doc).unwrap()).unwrap() };
    }
}

#[test]
fn the_styles_of_a_word_document_are_written_with_all_they_have() {
    let mut doc = Document::new();
    let line = Border { style: BorderStyle::Single, width: 1.5, color: Some(Rgb(1, 2, 3)), space: 4.0 };
    let styles = Arc::make_mut(&mut doc.styles);
    let title = styles.get_mut("Title").unwrap();
    title.para.borders = Some(Borders { bottom: Some(line), ..Borders::default() });
    title.para.bidi = Some(true);
    title.para.tabs = Some(vec![TabStop { pos: 100.0, align: TabAlign::Center, leader: TabLeader::None }]);
    let mut own = Style { id: "Chapter".into(), name: "Chapter & more".into(), kind: StyleKind::Paragraph, ..Style::default() };
    own.para.page_break_before = Some(true);
    own.para.widow_control = Some(false);
    // as one of a Word file that does not say it is the document's own
    let given = Style { id: "Given".into(), name: "Given".into(), builtin: true, ..own.clone() };
    styles.styles.extend([own, given]);
    let styled = |id: &str| {
        let mut p = Paragraph::with_text("x", CharProps::default());
        p.props.style = Some(id.into());
        para_block(p)
    };
    doc.body = vec![styled("Title"), styled("Chapter"), styled("Given")];
    for (ext, again) in saved(&doc) {
        let title = &again.styles.get("Title").unwrap().para;
        let bottom = title.borders.unwrap().bottom.unwrap();
        assert!(near(bottom.width, 1.5) && near(bottom.space, 4.0) && bottom.color == line.color, "{ext} {bottom:?}");
        assert_eq!(title.bidi, Some(true), "{ext}");
        assert!(
            title.tabs.as_ref().is_some_and(|t| t.len() == 1 && near(t[0].pos, 100.0) && t[0].align == TabAlign::Center),
            "{ext} {:?}",
            title.tabs
        );
        for name in ["Chapter & more", "Given"] {
            let own = &again.styles.styles.iter().find(|s| s.name == name).unwrap().para;
            assert_eq!((own.page_break_before, own.widow_control), (Some(true), Some(false)), "{ext} {name}");
        }
    }
}

/// What a named style of the file says and none of a document can: its paragraphs say it.
/// The headings of a document keep their lines together, those of a file only where it says so.
#[test]
fn a_heading_that_does_not_keep_its_lines_together_does_not_start_to() {
    let styles = r#"<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="1"/>"#;
    let body = r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">a</text:h>"#;
    let doc = Text { styles, body, ..Text::default() }.open();
    let keeps = |doc: &Document| doc.styles.resolve_para(&para(&doc.body, 0).props).keep_lines;
    assert!(!keeps(&doc));
    for (ext, again) in saved(&doc) {
        assert!(!keeps(&again), "{ext}");
    }
}

/// A cell that says nothing of the room inside it has none; one of Word's has a little, and says so
/// when it is saved.
#[test]
fn a_cell_has_the_room_its_file_says() {
    let automatic = r#"<style:style style:name="C1" style:family="table-cell"><style:table-cell-properties fo:padding="0.2cm"/></style:style>"#;
    let body = r#"<table:table><table:table-column table:number-columns-repeated="2"/><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell table:style-name="C1"><text:p>b</text:p></table:table-cell></table:table-row></table:table>"#;
    let rooms = |doc: &Document| -> Vec<f32> {
        let Some(Block::Table(t)) = doc.body.iter().map(|b| &**b).find(|b| matches!(b, Block::Table(_))) else { panic!("no table") };
        let of_table = t.props.cell_margins.map_or(5.4, |m| m[1]);
        t.rows[0].cells.iter().map(|c| c.props.margins.map_or(of_table, |m| m[1])).collect()
    };
    let mut doc = Text { automatic, body, ..Text::default() }.open();
    for turn in 0..3 {
        let found = rooms(&doc);
        assert!(near(found[0], 0.0) && near(found[1], cm(0.2)), "{turn} {found:?}");
        doc = import(&export(&doc).unwrap()).unwrap();
    }
    let mut word = Document::new();
    word.body = vec![Arc::new(Block::Table(wordcraft_doc::Table::new(1, 2, 200.0))), para_block(Paragraph::new())];
    let found = rooms(&import(&export(&word).unwrap()).unwrap());
    assert!(near(found[0], 5.4), "{found:?}");
}

#[test]
fn what_only_a_paragraph_can_say_is_passed_down_to_it() {
    let styles = r#"<style:style style:name="Aside" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="column"/></style:style><style:style style:name="Last" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-after="page"/></style:style><style:style style:name="Drop" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties><style:drop-cap style:lines="3" style:length="1"/></style:paragraph-properties></style:style>"#;
    let automatic = r#"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Aside"><style:paragraph-properties fo:text-align="end"/></style:style><style:style style:name="P2" style:family="paragraph" style:parent-style-name="Aside"><style:paragraph-properties fo:break-before="auto"/></style:style>"#;
    let body = r#"<text:p>a</text:p><text:p text:style-name="Aside">b</text:p><text:p text:style-name="P1">c</text:p><text:p text:style-name="P2">d</text:p><text:p text:style-name="Last">e</text:p><text:p text:style-name="Standard">f</text:p><text:p text:style-name="Drop">Go</text:p>"#;
    let doc = Text { styles, automatic, body, ..Text::default() }.open();
    let text: Vec<String> = doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.to_string()).collect();
    let at = |what: &str| text.iter().position(|t| t.trim_start_matches(COLUMN_BREAK) == what).unwrap();
    assert!(
        text[at("b")].starts_with(COLUMN_BREAK) && text[at("c")].starts_with(COLUMN_BREAK) && !text[at("d")].starts_with(COLUMN_BREAK),
        "{text:?}"
    );
    let last = para(&doc.body, at("e"));
    let next = doc.styles.resolve_para(&para(&doc.body, at("f")).props);
    assert!(last.text.contains('\u{000C}') || next.page_break_before, "{text:?}");
    assert!(para(&doc.body, at("Go")).props.drop_cap.is_some(), "{:?}", para(&doc.body, at("Go")).props);
}

/// A drop cap is of as many letters as its file says, or of its first word, whoever says so: the paragraph's own style, one
/// that it comes from, or the one that it has. The tab stops that carry the count are no part of the document.
#[test]
fn a_drop_cap_has_the_letters_its_file_says() {
    let drop = |length: &str| format!(r#"<style:drop-cap style:lines="3" {length} style:distance="0.1cm"/>"#);
    let style = |name: &str, parent: &str, inside: &str| {
        format!(
            r#"<style:style style:name="{name}" style:family="paragraph"{parent}><style:paragraph-properties>{inside}</style:paragraph-properties></style:style>"#
        )
    };
    let (standard, of_named) = (r#" style:parent-style-name="Standard""#, r#" style:parent-style-name="Two""#);
    let tabs = r#"<style:tab-stops><style:tab-stop style:position="3cm"/></style:tab-stops>"#;
    let styles = style("Two", standard, &(tabs.to_string() + &drop(r#"style:length="2""#)));
    let automatic = [
        style("P1", standard, &drop(r#"style:length="1""#)),
        style("P2", standard, &drop("")),
        style("P3", standard, &drop(r#"style:length="3""#)),
        style("P4", standard, &(tabs.to_string() + &drop(r#"style:length="word""#))),
        style("P5", of_named, ""),
        style("P6", of_named, r#"<style:drop-cap/>"#),
        style("P7", "", &drop(r#"style:length="4000000000""#)),
        style("P8", standard, &drop(r#"style:length="2""#)),
    ]
    .concat();
    let names = ["P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "Two"];
    let bookmark = r#"<text:bookmark-start text:name="a"/><text:bookmark-end text:name="a"/>"#;
    let paragraph = |name: &&str| {
        let mark = if *name == "P8" { bookmark } else { "" };
        format!(r#"<text:p text:style-name="{name}">{mark}Once upon a time there was a letter.</text:p>"#)
    };
    let body: String = names.iter().map(paragraph).collect();
    let mut doc = Text { styles: &styles, automatic: &automatic, body: &body, ..Text::default() }.open();
    let caps = |doc: &Document| -> Vec<(Option<u8>, Option<u8>, Vec<f32>)> {
        let of = |at: usize| {
            let (p, stops) = (para(&doc.body, at), stops(doc, at));
            (p.props.drop_cap, p.props.drop_cap_letter.as_ref().map(|own| own.letters), stops.iter().map(|stop| stop.round()).collect())
        };
        (0..names.len()).map(of).collect()
    };
    let (three, tab) = (Some(3), vec![85.0]);
    let expected = [
        (three, None, vec![]),
        (three, None, vec![]),
        (three, Some(3), vec![]),
        (three, Some(4), tab.clone()),
        (three, Some(2), tab.clone()),
        (None, None, tab.clone()),
        (three, Some(32), vec![]),
        (three, Some(2), vec![]),
        (three, Some(2), tab),
    ];
    for turn in 0..3 {
        assert_eq!(caps(&doc), expected, "{turn}");
        for (ext, again) in saved(&doc) {
            assert_eq!(caps(&again), expected, "{turn} {ext}");
        }
        let flat = String::from_utf8(export_flat(&doc).unwrap()).unwrap();
        for (length, times) in [("1", 2), ("2", 3), ("3", 1), ("4", 1)] {
            let found = flat.matches(&format!(r#"style:length="{length}""#)).count();
            assert!(found >= 1 && found <= times, "{length}: {found}");
        }
        assert!(!flat.contains("1500pt") && !flat.contains("style:type=\"center\""), "{flat}");
        doc = import(&export(&doc).unwrap()).unwrap();
    }
}

/// The width of a double line in the file is that of its lines and gap together, and that of each
/// in the document.
#[test]
fn a_double_line_is_as_wide_as_it_was() {
    let automatic = r##"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:border="4.5pt double #000000" fo:padding="0.1cm"/></style:style><style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:border="4.5pt solid #000000" fo:padding="0.1cm"/></style:style>"##;
    let body = r#"<text:p text:style-name="P1">a</text:p><text:p text:style-name="P2">b</text:p>"#;
    let doc = Text { automatic, body, ..Text::default() }.open();
    let top = |doc: &Document, at: usize| doc.styles.resolve_para(&para(&doc.body, at).props).borders.unwrap().top.unwrap();
    assert!(near(top(&doc, 0).width, 1.5) && top(&doc, 0).style == BorderStyle::Double, "{:?}", top(&doc, 0));
    assert!(near(top(&doc, 1).width, 4.5), "{:?}", top(&doc, 1));
    for (ext, again) in saved(&doc) {
        assert!(near(top(&again, 0).width, 1.5) && near(top(&again, 1).width, 4.5), "{ext}");
    }
    let flat = String::from_utf8(export_flat(&doc).unwrap()).unwrap();
    assert!(flat.contains("4.500pt double") || flat.contains("4.50pt double"), "the file says all of it");
}

/// LibreOffice measures a frame that stands on a page from the edges of the paper, though its
/// style places it from a paragraph.
#[test]
fn a_frame_on_a_page_is_measured_from_the_paper() {
    let style = |name: &str| {
        format!(
            r#"<style:style style:name="{name}" style:family="graphic"><style:graphic-properties style:horizontal-pos="from-left" style:horizontal-rel="paragraph" style:vertical-pos="from-top" style:vertical-rel="paragraph" style:wrap="run-through"/></style:style>"#
        )
    };
    let automatic = format!("{}{}", style("fr1"), style("fr2"));
    let frame = |name: &str, anchor: &str| {
        format!(
            r#"<draw:frame draw:style-name="{name}" {anchor} svg:x="1.5cm" svg:y="2cm" svg:width="2cm" svg:height="1cm"><draw:text-box><text:p>x</text:p></draw:text-box></draw:frame>"#
        )
    };
    let body = format!(
        "{}<text:p>{}a</text:p>",
        frame("fr1", r#"text:anchor-type="page" text:anchor-page-number="1""#),
        frame("fr2", r#"text:anchor-type="paragraph""#)
    );
    let doc = Text { automatic: &automatic, body: &body, ..Text::default() }.open();
    let mut found: Vec<(Anchor, Anchor)> = shapes(&doc.body).iter().map(|(_, f)| (f.h_rel, f.v_rel)).collect();
    found.sort_by_key(|(h, _)| *h != Anchor::Page);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], (Anchor::Page, Anchor::Page));
    assert_ne!(found[1].1, Anchor::Page, "the one of the paragraph stays with it");
}

/// A text box that is a drawing grows with its text unless its style says that it does not, and
/// one that is a frame only when it has a least height itself.
#[test]
fn a_text_box_that_is_a_drawing_grows_with_its_text() {
    let style = |name: &str, says: &str| {
        format!(r#"<style:style style:name="{name}" style:family="graphic"><style:graphic-properties {says} style:wrap="parallel"/></style:style>"#)
    };
    let least = r#"fo:min-height="0.5cm""#;
    let automatic = [style("g1", least), style("g2", &format!(r#"{least} draw:auto-grow-height="false""#)), style("g3", "")].concat();
    let frame = |name: &str| {
        format!(
            r#"<draw:frame draw:style-name="{name}" text:anchor-type="paragraph" svg:x="1cm" svg:y="1cm" svg:width="2cm" svg:height="1cm"><draw:text-box><text:p>{name}</text:p></draw:text-box></draw:frame>"#
        )
    };
    let body = format!("<text:p>{}{}{}a</text:p>", frame("g1"), frame("g2"), frame("g3"));
    let doc = Text { automatic: &automatic, body: &body, ..Text::default() }.open();
    let grows = |doc: &Document| {
        shapes(&doc.body)
            .iter()
            .filter_map(|(object, _)| match object {
                InlineObject::Shape { h, story, .. } => {
                    let part = doc.parts.get(&(*story)?)?;
                    Some((para(&part.blocks, 0).text.clone(), near(*h, cm(1.0)), part.body.auto_fit))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let wanted = [("g1", true), ("g2", false), ("g3", false)].map(|(name, grows)| (name.to_string(), true, grows));
    assert_eq!(grows(&doc), wanted);
    for (ext, again) in saved(&doc) {
        assert_eq!(grows(&again), wanted, "{ext}");
    }
}

/// The first files of the format called two of its namespaces by other names.
#[test]
fn the_first_names_of_the_namespaces_are_known() {
    let text = Text { styles: CHAPTERS, body: r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">a</text:h>"#, ..Text::default() };
    let old = text.flat().replace("urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0", "http://www.w3.org/1999/XSL/Format");
    let old = old.replace("urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0", "http://www.w3.org/2000/svg");
    let doc = import_flat(old.as_bytes()).unwrap();
    assert_eq!(doc.styles.get("Heading1").unwrap().para.page_break_before, Some(true));
    assert!(near(doc.last_section.margin_left, cm(1.0)));
}

/// What a library of XML makes of a file that it saves: every namespace by a prefix of its own.
#[test]
fn a_file_with_other_prefixes_is_read_the_same() {
    let list = r#"<text:list-style style:name="L"><text:list-level-style-bullet text:level="1" text:bullet-char="•"><style:list-level-properties text:space-before="1cm" text:min-label-width="0.5cm"/></text:list-level-style-bullet></text:list-style>"#;
    let body = r#"<!-- <text:p> --><text:list text:style-name="L"><text:list-item><text:p>a &gt; b</text:p></text:list-item></text:list><text:p text:style-name='Standard'>c<text:tab/>d</text:p>"#;
    let usual = Text { settings: "AddParaTableSpacing=false", automatic: list, body, ..Text::default() }.flat();
    let prefixes = ["office", "style", "text", "table", "draw", "fo", "svg", "xlink", "config", "ooo"];
    let other = prefixes.iter().enumerate().fold(usual.clone(), |xml, (n, prefix)| {
        let new = format!("ns{n}");
        [("<", ":"), ("</", ":"), (" ", ":"), ("xmlns:", "=")]
            .iter()
            .fold(xml, |xml, (before, after)| xml.replace(&format!("{before}{prefix}{after}"), &format!("{before}{new}{after}")))
    });
    // one of them may be the one without a prefix
    let bare = usual.replace("xmlns:text=", "xmlns=").replace("<text:", "<").replace("</text:", "</");
    let bare =
        bare.replace(" text:", " t:").replace("<office:document ", r#"<office:document xmlns:t="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#);
    let read = |xml: &str| {
        let doc = import_flat(xml.as_bytes()).unwrap();
        let s = &doc.last_section;
        let page = [s.page_w, s.page_h, s.margin_left, s.margin_top];
        let texts: Vec<String> = doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect();
        (page, texts, indents(&doc, 0), doc.settings.clone())
    };
    let wanted = read(&usual);
    assert!(near(wanted.0[0], cm(10.0)) && near(wanted.0[2], cm(1.0)) && near(wanted.2.0, cm(1.5)), "{wanted:?}");
    assert_eq!(wanted.1, ["a > b", "c\td"]);
    assert!(other.contains("<ns0:document ") && !other.contains("<style:"));
    assert_eq!(read(&other), wanted);
    assert_eq!(read(&bare), wanted);
}

/// A library of XML may name a namespace twice, and leaves out those of nothing in the part.
#[test]
fn a_part_that_names_a_namespace_twice_or_not_at_all_is_read_the_same() {
    let styles = r#"<style:style style:name="Aside" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="column"/></style:style>"#;
    let text = Text {
        settings: "AddParaTableSpacing=false",
        styles,
        body: r#"<text:p>a</text:p><text:p text:style-name="Aside">b</text:p>"#,
        ..Text::default()
    };
    let usual = text.flat();
    let texts = |doc: &Document| (0..2).map(|at| para(&doc.body, at).text.clone()).collect::<Vec<_>>();
    let wanted = texts(&text.open());
    assert!(wanted[1].starts_with(COLUMN_BREAK), "{wanted:?}");
    let office = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0""#;
    let twice = usual.replace(office, &format!("{} {office} {}", office.replace("office=", "n="), office.replace("office=", "m=")));
    for (from, to) in [("<office:", "<n:"), ("</office:", "</m:")] {
        assert_eq!(texts(&import_flat(twice.replace(from, to).replace(to, from).as_bytes()).unwrap()), wanted, "{to}");
    }
    let named = twice.replace("<office:body>", "<n:body>").replace("</office:body>", "</m:body>");
    assert_eq!(texts(&import_flat(named.as_bytes()).unwrap()), wanted);
    // the text has nothing of `fo:` until its paragraph starts a column itself
    let package = super::package_of(usual.as_bytes()).unwrap();
    let mut read = Package::open(&package, &Limits::DEFAULT).unwrap();
    let content = String::from_utf8(read.read("content.xml").unwrap().unwrap()).unwrap();
    let fo = r#" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;
    let start = content.find("<office:automatic-styles").unwrap();
    let end = content.find("<office:body").unwrap();
    let bare = format!("{}<office:automatic-styles/>{}", content[..start].replace(fo, ""), &content[end..]);
    assert!(!bare.contains("fo:") && content.contains(fo));
    let settings = String::from_utf8(read.read("settings.xml").unwrap().unwrap()).unwrap();
    let of_other = [("<config:", "<ns1:"), ("</config:", "</ns1:"), (" config:", " ns1:"), ("xmlns:config=", "xmlns:ns1=")];
    let settings = of_other.iter().fold(settings, |xml, (from, to)| xml.replace(from, to));
    let doc = import(&super::part::rebuilt(&package, &[("content.xml", Some(bare)), ("settings.xml", Some(settings))], false).unwrap()).unwrap();
    assert_eq!(texts(&doc), wanted);
    assert!(!doc.settings.sum_paragraph_spacing, "what its settings say is read");
}

/// What settings leave out is as it was before there was one, and in a text without any as it is
/// today: the ones made for it say it all.
#[test]
fn a_text_without_settings_says_what_it_was_laid_out_by() {
    let settings = |says: &str| {
        let doc = Text { settings: says, body: "<text:p>a</text:p>", ..Text::default() }.open();
        let package = export(&doc).unwrap();
        String::from_utf8(Package::open(&package, &Limits::DEFAULT).unwrap().read("settings.xml").unwrap().unwrap()).unwrap()
    };
    let says = |xml: &str, name: &str| {
        let at = xml.find(&format!("config:name=\"{name}\""))?;
        xml[at..].split_once('>').and_then(|(_, rest)| rest.split_once('<')).map(|(value, _)| value.to_string())
    };
    let none = settings("");
    for (name, on) in [
        ("AddParaSpacingToTableCells", "true"),
        ("AddParaTableSpacing", "true"),
        ("UseFormerLineSpacing", "false"),
        ("FootnoteInColumnToPageEnd", "false"),
    ] {
        assert_eq!(says(&none, name).as_deref(), Some(on), "{name}");
    }
    let some = settings("AddExternalLeading=true");
    assert_eq!((says(&some, "AddExternalLeading").as_deref(), says(&some, "AddParaSpacingToTableCells")), (Some("true"), None));
}

/// Word's titles leave no room between two of them; those of a file do, unless it says so.
#[test]
fn titles_that_follow_each_other_keep_the_room_between_them() {
    let of = |says: &str, parent: &str| {
        let styles = format!(
            r#"<style:style style:name="Up" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties {parent}/></style:style><style:style style:name="Title" style:family="paragraph" style:parent-style-name="Up"><style:paragraph-properties {says}/></style:style>"#
        );
        let doc = Text { styles: &styles, body: r#"<text:p text:style-name="Title">a</text:p>"#, ..Text::default() }.open();
        let leaves = |doc: &Document| doc.styles.resolve_para(&para(&doc.body, 0).props).contextual_spacing;
        for (ext, again) in saved(&doc) {
            assert_eq!(leaves(&again), leaves(&doc), "{ext} {says} {parent}");
        }
        leaves(&doc)
    };
    let above = r#"fo:margin-top="12pt""#;
    assert!(!of(above, "") && !of(&format!(r#"{above} style:contextual-spacing="false""#), ""));
    assert!(of(&format!(r#"{above} style:contextual-spacing="true""#), ""));
    // it goes with the room above and below: what the parent says holds where the style names none of them
    let parent = r#"fo:margin-top="12pt" style:contextual-spacing="true""#;
    assert!(of(r#"fo:text-align="center""#, parent) && !of(above, parent));
}

/// The section after a break goes on with the headers of the one before it, and a page style of
/// OpenDocument has its own.
#[test]
fn the_pages_after_a_break_keep_their_headers() {
    let mut doc = Document::new();
    let text = |text: &str| vec![para_block(Paragraph::with_text(text, CharProps::default()))];
    let (top, first, foot) =
        (doc.add_part(PartKind::Header, text("Top")), doc.add_part(PartKind::Header, text("First")), doc.add_part(PartKind::Footer, text("Foot")));
    let mut p = Paragraph::with_text("one", CharProps::default());
    let mut section = SectionProps { title_page: true, ..SectionProps::default() };
    (section.headers.default, section.headers.first) = (Some(top), Some(first));
    p.section = Some(Box::new(section));
    let mut q = Paragraph::with_text("two", CharProps::default());
    let mut section = SectionProps::default();
    section.footers.default = Some(foot);
    q.section = Some(Box::new(section));
    doc.body = vec![para_block(p), para_block(q), text("three").remove(0)];
    doc.last_section.title_page = true;
    let says = |blocks: &[Arc<Block>]| blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect::<String>();
    for (kind, back) in saved(&doc) {
        let sections = back.sections();
        let bands: Vec<_> = sections.iter().map(|(_, s)| (says(header_of(&back, s)), says(footer_of(&back, s)))).collect();
        let of = |header: &str, footer: &str| (header.to_string(), footer.to_string());
        assert_eq!(bands, [of("Top", ""), of("Top", "Foot"), of("Top", "Foot")], "{kind}");
    }
}

/// A file that says everything is read as it is, and what cannot be read is refused as before.
#[test]
fn a_file_that_leaves_nothing_open_is_not_touched() {
    let mut doc = Document::new();
    doc.body = vec![para_block(Paragraph::with_text("plain", CharProps::default()))];
    let bytes = export(&doc).unwrap();
    assert!(settle::package(&bytes).package.is_none());
    for bad in [&b""[..], b"PK\x03\x04", b"<office:document/>"] {
        assert!(settle::package(bad).package.is_none());
        assert!(import(bad).is_err());
    }
}

/// A table set in from the margin, or reaching out past it, stands where its file says, with the room above it that
/// the file says, and does so again when it was saved.
#[test]
fn tables_stand_where_their_file_says() {
    let open = |said: &str| {
        let wide = if said.contains("7in") { "3.5in" } else { "2in" };
        let automatic = format!(
            r#"<style:style style:name="T" style:family="table"><style:table-properties {said}/></style:style><style:style style:name="T.A" style:family="table-column"><style:table-column-properties style:column-width="{wide}"/></style:style>"#
        );
        let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
        let row = format!("<table:table-row>{}{}</table:table-row>", cell("One"), cell("Two"));
        let columns = r#"<table:table-column table:style-name="T.A" table:number-columns-repeated="2"/>"#;
        let body = format!(r#"<table:table table:style-name="T">{columns}{row}</table:table><text:p>After</text:p>"#);
        Text { automatic: &automatic, body: &body, ..Text::default() }.open()
    };
    let table_of = |doc: &Document| doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).expect("the table");
    for (said, indent, above) in [
        (r#"style:width="4in" table:align="left""#, None, None),
        (r#"style:width="4in" fo:margin-left="1in" fo:margin-top="0.25in" table:align="left""#, Some(72.0), Some(18.0)),
        (r#"style:width="4in" fo:margin-left="1in" fo:margin-right="1.5in" table:align="margins""#, Some(72.0), None),
        (r#"style:width="7in" fo:margin-left="-0.25in" fo:margin-right="-0.25in" table:align="margins""#, Some(-18.0), None),
        // set in on the right alone it is as wide as it says, and where it was
        (r#"style:width="4in" fo:margin-left="0in" fo:margin-right="2.5in" table:align="margins""#, None, None),
        (r#"style:width="4in" fo:margin-left="1in" table:align="center""#, None, None),
        (r#"style:width="4in" fo:margin-top="750pt" table:align="left""#, None, Some(750.0)),
    ] {
        let mut doc = open(said);
        for round in 0..3 {
            let table = table_of(&doc);
            assert_eq!((table.props.indent, table.props.space_before), (indent, above), "{said}, saved {round} times");
            let wide: f32 = table.grid.iter().sum();
            let named = if said.contains("7in") { 504.0 } else { 288.0 };
            assert!((wide - named).abs() < 0.5, "{said}: {wide}");
            doc = import(&export(&doc).unwrap()).unwrap();
        }
    }
    // LibreOffice reads the place in the table's own properties
    let bytes = export(&open(r#"style:width="4in" fo:margin-left="1in" fo:margin-top="0.25in" table:align="margins""#)).unwrap();
    let content = Package::open(&bytes, &Limits::DEFAULT).unwrap().read("content.xml").unwrap().unwrap();
    let content = String::from_utf8(content).unwrap();
    assert!(content.contains(r#"fo:margin-left="72.00pt""#) && content.contains(r#"fo:margin-top="18.00pt""#), "{content}");
    assert!(content.contains(r#"table:align="left""#) && !content.contains(r#"table:align="margins""#), "{content}");
}

/// In a document of Word 2010 the text of a table's first cell stands at the margin, and the table's edge outside.
#[test]
fn a_table_of_an_older_word_document_reaches_out_past_the_margin() {
    let mut table = wordcraft_doc::Table::new(1, 2, 400.0);
    table.props.indent = Some(0.0);
    table.props.cell_margins = Some([0.0, 5.4, 0.0, 5.4]);
    let mut doc = Document::new();
    doc.body = vec![Arc::new(Block::Table(table)), para_block(Paragraph::default())];
    let left = |doc: &Document| {
        let bytes = export(doc).unwrap();
        let content = Package::open(&bytes, &Limits::DEFAULT).unwrap().read("content.xml").unwrap().unwrap();
        String::from_utf8(content).unwrap().split("fo:margin-left=\"").nth(1).map(|v| v.split('"').next().unwrap().to_string())
    };
    assert_eq!(left(&doc), None, "from Word 2013 its edge is at the margin");
    doc.settings.compat_mode = Some(14);
    assert_eq!(left(&doc).as_deref(), Some("-5.40pt"));
}

/// A picture with a bitmap of it after it in its frame, as LibreOffice writes an SVG, comes back with both and leaves
/// with its bitmap. An SVG goes to a Word file too.
#[test]
fn a_picture_keeps_what_it_is_a_bitmap_of() {
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    // a drawing, and the first bytes of a metafile of LibreOffice, of a TIFF and of a picture of a format unknown here
    let kinds = [
        (
            "svg",
            "PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyMCIgaGVpZ2h0PSIxMCI+PHJlY3Qgd2lkdGg9IjIwIiBoZWlnaHQ9IjEwIiBmaWxsPSIjYzAzIi8+PC9zdmc+",
        ),
        ("svm", "VkNMTVRGAQAxAAAA"),
        ("tif", "SUkqAAgAAAA="),
        ("", "AAECAwQFBgc="),
    ];
    let image = |data: &str| format!("<draw:image><office:binary-data>{data}</office:binary-data></draw:image>");
    let frame =
        |inside: &str| format!(r#"<text:p>a<draw:frame text:anchor-type="as-char" svg:width="2cm" svg:height="1cm">{inside}</draw:frame></text:p>"#);
    let kept =
        |doc: &Document| doc.media.iter().find(|(name, _)| wordcraft_docx::is_source(name)).map(|(name, source)| (name.clone(), source.clone()));
    for (ending, source) in kinds {
        let body = frame(&format!("{}{}", image(source), image(PNG)));
        let doc = Text { body: &body, ..Text::default() }.open();
        let first = kept(&doc);
        assert_eq!(first.as_ref().map(|(name, _)| name.rsplit_once('.').unwrap().1), Some(ending).filter(|ending| !ending.is_empty()));
        for (ext, again) in saved(&doc) {
            assert_eq!(kept(&again), first, "{ending} in {ext}");
        }
        let package = export(&doc).unwrap();
        let mut package = Package::open(&package, &Limits::DEFAULT).unwrap();
        let content = String::from_utf8(package.read("content.xml").unwrap().unwrap()).unwrap();
        let ends = |name: &str| {
            content.match_indices("<draw:image ").filter(|(at, _)| content[*at..].split('"').nth(1).is_some_and(|path| path.ends_with(name))).count()
        };
        assert_eq!((ends(".png"), content.matches("<draw:image ").count()), (1, 1 + usize::from(!ending.is_empty())), "{content}");
        let word = wordcraft_docx::read(&wordcraft_docx::write(&doc).unwrap()).unwrap();
        assert_eq!(kept(&word), first.filter(|_| ending == "svg"), "{ending}");
        // without its bitmap there is no place for it
        let mut without = doc.clone();
        without.body = vec![para_block(Paragraph::with_text("a", CharProps::default()))];
        let without = export(&without).unwrap();
        assert!(ending.is_empty() || !Package::open(&without, &Limits::DEFAULT).unwrap().names().any(|name| name.ends_with(ending)));
    }
    // a frame with an object has its replacement picture, which is no source of anything
    let object = format!(
        r#"<text:p><draw:frame text:anchor-type="as-char" svg:width="2cm" svg:height="1cm"><draw:object-ole/>{}{}</draw:frame></text:p>"#,
        image(kinds[1].1),
        image(PNG)
    );
    assert_eq!(kept(&Text { body: &object, ..Text::default() }.open()), None);
}
