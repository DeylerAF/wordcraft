use std::sync::Arc;

use wordcraft_doc::chart::{ChartAxis, ChartSeries, ChartSpec, ChartType, LegendPos};
use wordcraft_doc::graphic::{Graphic, GraphicKind};
use wordcraft_doc::para::{Float, InlineObject};
use wordcraft_doc::{Block, CharProps, Document, Paragraph, Rgb, para_block};

use super::*;

const KINDS: [ChartType; 9] = [
    ChartType::Column,
    ChartType::ColumnStacked,
    ChartType::Bar,
    ChartType::BarStacked,
    ChartType::Line,
    ChartType::Area,
    ChartType::Pie,
    ChartType::Doughnut,
    ChartType::Scatter,
];

/// A document with a paragraph for each chart.
fn document(charts: impl IntoIterator<Item = ChartSpec>) -> Document {
    let block = |spec: ChartSpec| {
        let graphic = Graphic { kind: GraphicKind::Chart, w: 300.0, h: 200.0, chart: Some(Arc::new(spec)), ..Default::default() };
        let mut p = Paragraph::default();
        let object = InlineObject::Graphic { w: 300.0, h: 200.0, alt: String::new(), float: Float::default(), graphic: Arc::new(graphic) };
        p.insert_object(0, object, &CharProps::default()).unwrap();
        para_block(p)
    };
    let mut doc = Document::default();
    doc.body = charts.into_iter().map(block).collect();
    doc
}

/// The charts of a document, in order.
fn graphics(doc: &Document) -> Vec<Arc<Graphic>> {
    let paragraphs = doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p) } else { None });
    let graphic = |o: &InlineObject| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.clone()) } else { None };
    paragraphs.flat_map(|p| p.live_objects().into_iter().filter_map(graphic)).collect()
}

fn read_back(bytes: &[u8]) -> Vec<Option<ChartSpec>> {
    graphics(&crate::read(bytes).unwrap()).iter().map(|g| g.chart.as_deref().cloned()).collect()
}

fn part(package: &[u8], name: &str) -> String {
    Package::open(package).unwrap().text(name).unwrap()
}

/// The document `bytes` with one of its parts changed.
fn with_part(bytes: &[u8], name: &str, change: impl Fn(&str) -> String) -> Vec<u8> {
    let (old, mut package) = (part(bytes, name), Package::open(bytes).unwrap());
    let new = change(&old);
    assert_ne!(new, old);
    package.with(HashMap::from([(name.to_string(), new)]), std::iter::empty(), &HashSet::new()).unwrap()
}

/// A chart of `kind` in which every setting says something.
fn full(kind: ChartType) -> ChartSpec {
    let values = vec![Some(3.25), None, Some(-1.0), Some(6.0)];
    let one = |name: &str| ChartSeries::new(kind, name.into(), values.clone());
    let red = Some(Rgb(0xC0, 0x10, 0x20));
    let marks = |on: bool| (on || kind == ChartType::Scatter).then_some(on);
    let series = vec![
        one("Plain"),
        ChartSeries { fill: red, line_w: Some(2.25), no_line: false, markers: Some(true), smooth: true, ..one("Red & round") },
        ChartSeries { fill: red, no_line: true, markers: Some(true), labels: Some(false), ..one("Marks alone") },
        ChartSeries { no_fill: true, line_w: Some(4.0), no_line: false, markers: marks(false), labels: Some(true), ..one("Wide") },
        ChartSeries { line_w: Some(1.0), no_line: true, fmt: Some("0.00 \"x\"".into()), ..one("") },
        ChartSeries { no_line: false, ..one("A line") },
        ChartSeries { fmt: Some("0%".into()), ..one("The seventh") },
        ChartSeries { fmt: Some("0%".into()), ..one("<Last>") },
    ];
    let smooth = matches!(kind, ChartType::Line | ChartType::Scatter);
    let axis = |title: &str, line| ChartAxis {
        title: Some(title.into()),
        min: Some(-2.0),
        max: Some(8.0),
        fmt: Some("0.0".into()),
        gridlines: true,
        labels: true,
        line,
    };
    let axes = if matches!(kind, ChartType::Pie | ChartType::Doughnut) { Default::default() } else { (axis("Along", true), axis("Up", false)) };
    let category = |mut axis: ChartAxis| {
        if kind != ChartType::Scatter {
            (axis.min, axis.max) = (None, None);
        }
        axis
    };
    ChartSpec {
        kind,
        categories: ["1", "2.5", "", "4"].map(String::from).to_vec(),
        series: series.into_iter().map(|s| ChartSeries { smooth: s.smooth && smooth, markers: s.markers.filter(|_| smooth), ..s }).collect(),
        title: Some("Boxes & crates".into()),
        legend: Some(LegendPos::Right),
        data_labels: true,
        cat_axis: category(axes.0),
        val_axis: axes.1,
    }
}

#[test]
fn a_chart_made_here_can_be_edited_again() {
    let mut charts: Vec<ChartSpec> = KINDS.into_iter().flat_map(|kind| [ChartSpec::sample(kind), full(kind)]).collect();
    charts.push(ChartSpec { title: Some("No numbers".into()), ..ChartSpec::default() });
    charts.push(ChartSpec { categories: Vec::new(), series: vec![ChartSeries::default()], ..ChartSpec::default() });
    let bytes = crate::write(&document(charts.clone())).unwrap();
    for (was, is) in charts.iter().zip(read_back(&bytes)) {
        // What the shared writer makes of it, which leaves out what a kind of chart doesn't have.
        let alone = craft_docx::write(&crate::to_shared_model(&document([was.clone()])).unwrap()).unwrap();
        assert_eq!(is, read_back(&alone)[0], "{:?}", was.kind);
        assert!(is.is_some() || was.series.is_empty(), "{:?}", was.kind);
    }
    // Nothing of the file goes with it, so that another save has one workbook a chart again.
    let again = crate::write(&crate::read(&bytes).unwrap()).unwrap();
    let names = |bytes: &[u8]| Package::open(bytes).unwrap().names.into_iter().collect::<HashSet<_>>();
    assert_eq!(names(&again), names(&bytes));
}

#[test]
fn a_chart_says_its_look_and_has_its_numbers() {
    let spec = ChartSpec::sample(ChartType::Column);
    let bytes = crate::write(&document([spec.clone(), ChartSpec::sample(ChartType::Pie)])).unwrap();
    let text = part(&bytes, "word/charts/chart1.xml");
    let root = craft_xml::parse(text.as_bytes()).unwrap();
    assert!(root.child("c:txPr").is_some() && root.child("c:externalData").is_some());
    assert!(root.find("c:majorGridlines").is_some_and(|lines| lines.find("a:solidFill").is_some()));
    assert!(root.find("c:strLit").is_none() && root.find("c:numLit").is_none());
    let relations = part(&bytes, "word/charts/_rels/chart1.xml.rels");
    assert!(relations.contains("../embeddings/Microsoft_Excel_Worksheet1.xlsx"), "{relations}");
    assert_eq!(part(&bytes, "[Content_Types].xml").matches("Extension=\"xlsx\"").count(), 1);

    // Each series names its cells, and they have its numbers.
    let book = Package::open(&bytes).unwrap().bytes("word/embeddings/Microsoft_Excel_Worksheet1.xlsx").unwrap();
    let sheet = part(&book, "xl/worksheets/sheet1.xml");
    let names: Vec<_> = root.find_all("c:f").map(|f| f.text().into_owned()).collect();
    assert_eq!(names.len(), 3 * spec.series.len());
    for (i, s) in spec.series.iter().enumerate() {
        let column = letters(i + 1);
        assert!(names.contains(&format!("Sheet1!${column}$2:${column}$5")), "{names:?}");
        assert!(sheet.contains(&format!("<c r=\"{column}1\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t>", s.name)), "{sheet}");
        for (row, v) in s.values.iter().enumerate() {
            assert!(sheet.contains(&format!("<c r=\"{column}{}\"><v>{}</v></c>", row + 2, v.unwrap())), "{sheet}");
        }
    }
}

#[test]
fn a_line_has_the_colour_of_its_series() {
    let mut spec = ChartSpec::sample(ChartType::Line);
    spec.series[1].fill = Some(Rgb(0x12, 0x34, 0x56));
    let (text, _) = dressed(&String::from_utf8(crate::chart_xml(&spec)).unwrap()).unwrap();
    let root = craft_xml::parse(text.as_bytes()).unwrap();
    let lines: Vec<String> = root.find_all("c:ser").map(|s| s.path(&["c:spPr", "a:ln", "a:solidFill"]).unwrap().to_xml()).collect();
    assert!(lines[0].contains("accent1") && lines[1].contains("123456") && lines[2].contains("accent3"), "{lines:?}");
}

/// A chart, or a workbook, that isn't as it was written may say more than the model holds.
#[test]
fn a_chart_that_was_changed_is_kept_as_it_is() {
    let bytes = crate::write(&document([ChartSpec::sample(ChartType::Bar)])).unwrap();
    let (chart, workbook) = ("word/charts/chart1.xml", "word/embeddings/Microsoft_Excel_Worksheet1.xlsx");
    let bold = with_part(&bytes, chart, |text| text.replacen("b=\"0\"", "b=\"1\"", 1));
    let taken = HashSet::from([workbook.to_string()]);
    let other = Package::open(&bytes).unwrap().with(HashMap::new(), std::iter::once((workbook, &b"another"[..])), &taken).unwrap();
    for changed in [&bold, &other] {
        let doc = crate::read(changed).unwrap();
        let graphic = &graphics(&doc)[0];
        assert!(graphic.chart.is_none() && graphic.source.is_some());
        let saved = crate::write(&doc).unwrap();
        let books = |bytes: &[u8]| {
            let mut package = Package::open(bytes).unwrap();
            let names: Vec<String> = package.names.iter().filter(|n| n.ends_with(".xlsx")).cloned().collect();
            names.iter().map(|n| package.bytes(n).unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(books(&saved), books(changed));
        let name = Package::open(&saved).unwrap().names.into_iter().find(|n| n.starts_with(CHARTS) && n.ends_with(".xml")).unwrap();
        assert_eq!(part(&saved, &name), part(changed, chart));
    }
}

#[test]
fn a_chart_of_another_program_gets_no_look() {
    let text = String::from_utf8(crate::chart_xml(&ChartSpec::sample(ChartType::Area))).unwrap();
    assert!(dressed(&text).is_some());
    for (from, to) in [
        ("<c:roundedCorners val=\"0\"/>", ""),
        ("<c:cat><c:strLit>", "<c:cat><c:strRef>"),
        ("<c:layout/>", "<c:layout/><c:spPr><a:noFill/></c:spPr><c:txPr/>"),
    ] {
        assert!(text.contains(from));
        assert!(dressed(&text.replacen(from, to, 1)).is_none(), "{to}");
    }
}

#[test]
fn columns_have_the_names_of_a_sheet() {
    assert_eq!([0, 25, 26, 51, 52, 701, 702].map(letters), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
}
