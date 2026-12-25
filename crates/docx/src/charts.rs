//! What the file of a chart made here says of its look and its numbers.
//!
//! The shared writer says what a chart shows and leaves how to the program that opens the file.
//! Word then draws it as the charts of 2007 were: with black grid lines, letters of another size,
//! marks of other shapes and lines without the colour of their series. It has no workbook either,
//! so its numbers can't be changed there. [`write`] adds the look the chart is drawn with here and a
//! workbook with its numbers. [`read`] takes both off again, so that the shared reader knows the
//! chart for one that can be edited, and only from a part that is exactly as [`write`] leaves it:
//! any other one stays as it is.

use std::collections::{HashMap, HashSet};

use craft_xml::{El, Node};

use crate::vectors::{Package, relations, rels_of, resolved, typed};

mod book;
use book::{Book, Column, letters};

const CHARTS: &str = "word/charts/";
const TYPES: &str = "[Content_Types].xml";
const WORKBOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PACKAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/package";

/// The sizes the letters of a chart and those of its title are drawn in, in hundredths of a point.
const LETTERS: u32 = 900;
const TITLE: u32 = 1400;
/// The width a line is drawn in when the chart doesn't say, in EMU.
const LINE: &str = "28575";

/// The package `bytes`, just written, with a look and a workbook for each chart made here.
pub(crate) fn write(bytes: Vec<u8>) -> Vec<u8> {
    with_looks(&bytes).unwrap_or(bytes)
}

fn with_looks(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut package = Package::open(bytes)?;
    let mut taken: HashSet<String> = package.names.iter().map(|name| name.to_ascii_lowercase()).collect();
    let (mut changed, mut added) = (HashMap::new(), Vec::new());
    for part in package.markup().into_iter().filter(|part| part.starts_with(CHARTS)) {
        // One that came with parts of its own is somebody else's.
        let Some(rels) = rels_of(&part).filter(|rels| !taken.contains(&rels.to_ascii_lowercase())) else { continue };
        let Some((text, book)) = package.text(&part).and_then(|text| dressed(&text)) else { continue };
        let name =
            (1..).map(|n| format!("word/embeddings/Microsoft_Excel_Worksheet{n}.xlsx")).find(|name| !taken.contains(&name.to_ascii_lowercase()))?;
        taken.insert(name.to_ascii_lowercase());
        let file = name.rsplit('/').next().unwrap_or(&name);
        let relation = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{PACKAGE}\" Target=\"../embeddings/{file}\"/></Relationships>"
        );
        added.push((rels, relation.into_bytes()));
        added.push((name, book.bytes()?));
        changed.insert(part, text);
    }
    if changed.is_empty() {
        return None;
    }
    if let Some(types) = package.text(TYPES).and_then(|types| typed(&types, "xlsx", WORKBOOK)) {
        changed.insert(TYPES.to_string(), types);
    }
    package.with(changed, added.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())), &HashSet::new())
}

/// `bytes` with each chart [`write`] gave a look as the shared writer left it. `None` when there is none.
pub(crate) fn read(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut package = Package::open(bytes)?;
    let (mut changed, mut left_out) = (HashMap::new(), HashSet::new());
    for part in package.markup().into_iter().filter(|part| part.starts_with(CHARTS)) {
        let Some(rels_part) = rels_of(&part) else { continue };
        let Some(text) = package.text(&part).filter(|text| text.contains("<c:externalData ")) else { continue };
        let Some(rels) = package.text(&rels_part) else { continue };
        let mut own = relations(&rels);
        let (Some(book), None) = (own.next().and_then(|r| resolved(&part, r.target)), own.next()) else { continue };
        let Some(plain) = package.bytes(&book).and_then(|book| undressed(&text, &book)) else { continue };
        changed.insert(part, plain);
        left_out.extend([rels_part, book]);
    }
    (!changed.is_empty()).then(|| package.with(changed, std::iter::empty(), &left_out)).flatten()
}

/// The part `text`, a chart as the shared writer writes it, with its look, and its workbook. `None`
/// for any other part.
fn dressed(text: &str) -> Option<(String, Book)> {
    let plain = craft_xml::parse(text.as_bytes()).ok()?;
    let mut root = plain.clone();
    let book = dress(&mut root)?;
    // Only what can be taken off again.
    let mut again = root.clone();
    undress(&mut again);
    (again == plain).then(|| (document(&root), book))
}

/// The part `text` without its look, when it is one of [`dressed`] with its workbook.
fn undressed(text: &str, workbook: &[u8]) -> Option<String> {
    let whole = craft_xml::parse(text.as_bytes()).ok()?;
    let mut plain = whole.clone();
    undress(&mut plain);
    let mut again = plain.clone();
    let book = dress(&mut again)?;
    (again == whole && book.is(workbook)).then(|| document(&plain))
}

fn document(root: &El) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", root.to_xml())
}

/// An element from its markup.
pub(crate) fn element(xml: &str) -> Option<El> {
    craft_xml::parse(xml.as_bytes()).ok()
}

/// Puts `new` before the first child of `parent` that is named in `before`, or last.
pub(crate) fn put(parent: &mut El, new: Option<El>, before: &[&str]) {
    let Some(new) = new else { return };
    let at = parent.children.iter().position(|n| matches!(n, Node::El(e) if before.contains(&e.name.as_str())));
    parent.children.insert(at.unwrap_or(parent.children.len()), Node::El(new));
}

fn value<'a>(parent: &'a El, name: &str) -> Option<&'a str> {
    parent.child_attr(name, "val")
}

/// A part of the theme's colour of letters, in thousandths of a percent, the rest of it white.
fn grey(part: u32) -> String {
    format!("<a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"{part}\"/><a:lumOff val=\"{}\"/></a:schemeClr></a:solidFill>", 100_000 - part)
}

/// The properties of a thin line of that grey.
fn thin(part: u32) -> Option<El> {
    element(&format!("<c:spPr><a:ln w=\"9525\" cap=\"flat\">{}<a:round/></a:ln></c:spPr>", grey(part)))
}

/// Letters of the ink `fill`.
fn text(fill: &str) -> Option<El> {
    element(&format!(
        "<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{LETTERS}\" b=\"0\">{fill}</a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>"
    ))
}

/// The colour a program gives series `i` of `n` by itself: the accents of the theme in turn, darker
/// and lighter when there are more series than those.
fn automatic(i: usize, n: usize) -> String {
    let groups = (n / 6 + 1) as f64;
    let from_middle = 2.0 * (i / 6) as f64 - (groups - 1.0);
    let part = ((1.0 - 0.7 * from_middle.abs() / (groups + 1.0)) * 100_000.0).round();
    let change = match from_middle {
        d if d < 0.0 => format!("<a:shade val=\"{part}\"/>"),
        d if d > 0.0 => format!("<a:tint val=\"{part}\"/>"),
        _ => String::new(),
    };
    format!("<a:solidFill><a:schemeClr val=\"accent{}\">{change}</a:schemeClr></a:solidFill>", i % 6 + 1)
}

/// Gives the chart `root` its look, and names in it the cells of the workbook that is returned.
/// `None` when it isn't as the shared writer writes one.
fn dress(root: &mut El) -> Option<Book> {
    let parts: Vec<&str> = root.elements().map(|e| e.name.as_str()).collect();
    if parts != ["c:roundedCorners", "c:chart", "c:spPr"] {
        return None;
    }
    let chart = root.child_mut("c:chart")?;
    if let Some(title) = chart.child_mut("c:title") {
        dress_title(title, TITLE, false);
    }
    let mut book = None;
    for part in chart.child_mut("c:plotArea")?.elements_mut() {
        match part.name.as_str() {
            "c:catAx" | "c:valAx" => dress_axis(part),
            name if name.ends_with("Chart") => book = Some(dress_group(part)?),
            _ => {}
        }
    }
    put(root, text(&grey(65_000)), &[]);
    put(root, element("<c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData>"), &[]);
    book
}

/// The letters of a title: bold and large those of the chart's, as the others those of an axis,
/// which are read upwards beside one that stands (`upright`).
fn dress_title(title: &mut El, size: u32, upright: bool) {
    let Some(rich) = title.child_mut("c:tx").and_then(|tx| tx.child_mut("c:rich")) else { return };
    if upright && let Some(body) = rich.child_mut("a:bodyPr") {
        body.set_attr("rot", "-5400000");
        body.set_attr("vert", "horz");
    }
    let bold = u8::from(size == TITLE);
    let letters = |name: &str| format!("<a:{name} sz=\"{size}\" b=\"{bold}\">{}</a:{name}>", grey(65_000));
    for line in rich.elements_mut().filter(|e| e.name == "a:p") {
        for run in line.elements_mut().filter(|e| e.name == "a:r") {
            put(run, element(&letters("rPr")), &["a:t"]);
        }
        put(line, element(&format!("<a:pPr>{}</a:pPr>", letters("defRPr"))), &["a:r"]);
    }
}

fn dress_axis(axis: &mut El) {
    let upright = matches!(value(axis, "c:axPos"), Some("l" | "r"));
    if let Some(lines) = axis.child_mut("c:majorGridlines") {
        put(lines, thin(15_000), &[]);
    }
    if let Some(title) = axis.child_mut("c:title") {
        dress_title(title, LETTERS, upright);
    }
    // One without a line says so already.
    if axis.child("c:spPr").is_none() {
        put(axis, thin(25_000), &["c:crossAx"]);
    }
}

/// The series of a chart and their labels.
fn dress_group(group: &mut El) -> Option<Book> {
    let name = group.name.clone();
    let stacked = value(group, "c:grouping") == Some("stacked");
    let within = matches!(name.as_str(), "c:pieChart" | "c:doughnutChart") || name == "c:barChart" && stacked;
    let all = group.children("c:ser").count();
    let mut book = Book::default();
    for (i, series) in group.elements_mut().filter(|e| e.name == "c:ser").enumerate() {
        if matches!(name.as_str(), "c:lineChart" | "c:scatterChart") {
            dress_line(series, &automatic(i, all), name == "c:scatterChart");
        }
        name_cells(series, i, &mut book)?;
        dress_labels(series, within);
    }
    dress_labels(group, within);
    // A chart without series has nothing to put in a workbook.
    (all > 0).then_some(book)
}

/// The labels in a slice or in a part of a column are white.
fn dress_labels(parent: &mut El, within: bool) {
    if within && let Some(labels) = parent.child_mut("c:dLbls") {
        put(labels, text("<a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>"), &["c:showLegendKey"]);
    }
}

/// The line of a series, in its own colour or `color`, and its marks. `points`: it has marks when
/// it doesn't say.
fn dress_line(series: &mut El, color: &str, points: bool) {
    let own = series.child("c:spPr").and_then(|look| look.child("a:solidFill")).map(El::to_xml);
    let color = own.as_deref().unwrap_or(color);
    if series.child("c:spPr").is_none() {
        put(series, element("<c:spPr/>"), &["c:marker", "c:dLbls", "c:cat", "c:xVal", "c:val", "c:yVal"]);
    }
    if let Some(look) = series.child_mut("c:spPr") {
        if look.child("a:ln").is_none() {
            put(look, element("<a:ln/>"), &[]);
        }
        if let Some(line) = look.child_mut("a:ln").filter(|line| line.child("a:noFill").is_none()) {
            // A width of its own is told from the one it is given by what kind of line it says it is.
            match line.has_attr("w") {
                true => line.set_attr("cmpd", "sng"),
                false => line.set_attr("w", LINE),
            }
            line.set_attr("cap", "rnd");
            put(line, element(color), &[]);
            put(line, element("<a:round/>"), &[]);
        }
    }
    // So are the marks it says it has from those it is given.
    let look = |edge: &str| element(&format!("<c:spPr>{color}<a:ln{edge}><a:noFill/></a:ln></c:spPr>"));
    match series.child_mut("c:marker") {
        Some(marker) if value(marker, "c:symbol") != Some("none") => {
            put(marker, element("<c:size val=\"6\"/>"), &[]);
            put(marker, look(" w=\"9525\""), &[]);
        }
        Some(_) => {}
        None if points => {
            let mut marker = El::new("c:marker");
            put(&mut marker, element("<c:symbol val=\"circle\"/>"), &[]);
            put(&mut marker, element("<c:size val=\"6\"/>"), &[]);
            put(&mut marker, look(""), &[]);
            put(series, Some(marker), &["c:dLbls", "c:xVal", "c:yVal"]);
        }
        None => {}
    }
}

/// Puts the numbers of series `i` into the workbook, and says where they are.
fn name_cells(series: &mut El, i: usize, book: &mut Book) -> Option<()> {
    let head = series.child("c:tx").and_then(|tx| tx.child("c:v")).map(|v| v.text().into_owned());
    let column = i + 1;
    for (names, at) in [(["c:cat", "c:xVal"], 0), (["c:val", "c:yVal"], column)] {
        let data = series.elements_mut().find(|e| names.contains(&e.name.as_str()))?;
        let list = data.elements_mut().next().filter(|e| matches!(e.name.as_str(), "c:strLit" | "c:numLit"))?;
        let numbers = list.name == "c:numLit";
        let cells = cells(list)?;
        let last = cells.len().max(1) + 1;
        if at == 0 && i == 0 || at > 0 {
            let head = if at > 0 { head.clone().unwrap_or_default() } else { String::new() };
            let format = list.child("c:formatCode").map(|code| code.text().into_owned());
            book.columns.push(Column { head, format, numbers, cells });
        } else if book.columns.first().is_none_or(|first| first.cells != cells) {
            return None;
        }
        let (cache, reference) = if numbers { ("c:numCache", "c:numRef") } else { ("c:strCache", "c:strRef") };
        let mut kept = list.clone();
        kept.name = cache.to_string();
        *list = El::new(reference).with_child(cell(&format!("${0}$2:${0}${last}", letters(at)))).with_child(kept);
    }
    if let (Some(head), Some(tx)) = (head, series.child_mut("c:tx")) {
        let cache = El::new("c:strCache")
            .with_child(El::new("c:ptCount").with_attr("val", 1))
            .with_child(El::new("c:pt").with_attr("idx", 0).with_child(El::new("c:v").with_text(head)));
        let named = El::new("c:strRef").with_child(cell(&format!("${}$1", letters(column)))).with_child(cache);
        tx.children = vec![Node::El(named)];
    }
    Some(())
}

/// The reference to some cells of the workbook's sheet.
fn cell(at: &str) -> El {
    El::new("c:f").with_text(format!("{}!{at}", book::SHEET))
}

/// The points of a list, in their places.
fn cells(list: &El) -> Option<Vec<Option<String>>> {
    let count = value(list, "c:ptCount")?.parse::<usize>().ok().filter(|n| *n <= craft_wordmodel::chart::MAX_POINTS)?;
    let mut cells = vec![None; count];
    for point in list.children("c:pt") {
        let place = point.attr("idx").and_then(|i| i.parse::<usize>().ok()).and_then(|i| cells.get_mut(i))?;
        *place = Some(point.child("c:v")?.text().into_owned());
    }
    Some(cells)
}

/// Takes off what [`dress`] adds.
fn undress(e: &mut El) {
    e.children.retain(|n| !matches!(n, Node::El(c) if matches!(c.name.as_str(), "c:txPr" | "c:externalData" | "a:pPr" | "a:rPr")));
    match e.name.as_str() {
        "a:bodyPr" => e.attrs.clear(),
        "c:majorGridlines" => e.children.clear(),
        "c:catAx" | "c:valAx" => {
            e.children
                .retain(|n| !matches!(n, Node::El(c) if c.name == "c:spPr" && c.child("a:ln").is_some_and(|l| l.child("a:solidFill").is_some())));
        }
        "c:tx" => {
            let head = e.path(&["c:strRef", "c:strCache", "c:pt", "c:v"]).cloned();
            if let Some(head) = head {
                e.children = vec![Node::El(head)];
            }
        }
        "c:cat" | "c:xVal" | "c:val" | "c:yVal" => {
            let list = e.elements().find_map(|r| r.child("c:strCache").or_else(|| r.child("c:numCache"))).cloned();
            if let Some(mut list) = list {
                list.name = if list.name == "c:numCache" { "c:numLit" } else { "c:strLit" }.to_string();
                e.children = vec![Node::El(list)];
            }
        }
        "c:lineChart" | "c:scatterChart" => e.elements_mut().filter(|e| e.name == "c:ser").for_each(undress_line),
        _ => {}
    }
    e.elements_mut().for_each(undress);
}

/// The same for [`dress_line`].
fn undress_line(series: &mut El) {
    if let Some(look) = series.child_mut("c:spPr") {
        if let Some(line) = look.child_mut("a:ln") {
            line.children.retain(|n| matches!(n, Node::El(e) if e.name == "a:noFill"));
            line.remove_attr("cap");
            if line.children.is_empty() && line.remove_attr("cmpd").is_none() {
                line.remove_attr("w");
            }
        }
        look.children.retain(|n| !matches!(n, Node::El(e) if e.name == "a:ln" && e.children.is_empty() && e.attrs.is_empty()));
    }
    series.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:spPr" && e.children.is_empty()));
    // Marks it was given go, and those it has lose their look.
    let given = |marker: &El| marker.path(&["c:spPr", "a:ln"]).is_some_and(|edge| !edge.has_attr("w"));
    series.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:marker" && given(e)));
    if let Some(marker) = series.child_mut("c:marker") {
        marker.children.retain(|n| matches!(n, Node::El(e) if e.name == "c:symbol"));
    }
}

#[cfg(test)]
mod tests;
