//! The workbook behind a chart: the sheet its numbers are changed in.

use std::fmt::Write as _;

use craft_xml::{esc, esc_attr};
use craft_zip::{Compression, Writer};

use crate::vectors::Package;

pub(super) const SHEET: &str = "Sheet1";
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// A column: its head in the first row, and what stands below, as the chart's part says it.
pub(super) struct Column {
    pub(super) head: String,
    /// The number format of its cells.
    pub(super) format: Option<String>,
    /// They are numbers, not texts.
    pub(super) numbers: bool,
    pub(super) cells: Vec<Option<String>>,
}

/// The categories, or what the points stand at, then the values of each series below its name.
#[derive(Default)]
pub(super) struct Book {
    pub(super) columns: Vec<Column>,
}

/// The name of column `i`: A, B, … Z, AA…
pub(super) fn letters(i: usize) -> String {
    let (mut n, mut name) = (i + 1, Vec::new());
    while n > 0 {
        name.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    name.iter().rev().map(|c| char::from(*c)).collect()
}

impl Book {
    /// The workbook, as a file.
    pub(super) fn bytes(&self) -> Option<Vec<u8>> {
        let mut out = Writer::new();
        for (name, text) in self.parts() {
            out.add(name, text.as_bytes(), Compression::Deflated).ok()?;
        }
        out.finish().ok()
    }

    /// Whether the file `bytes` holds this workbook and nothing else.
    pub(super) fn is(&self, bytes: &[u8]) -> bool {
        let Some(mut package) = Package::open(bytes) else { return false };
        let parts = self.parts();
        package.names.len() == parts.len() && parts.iter().all(|(name, text)| package.text(name).as_ref() == Some(text))
    }

    fn parts(&self) -> [(&'static str, String); 6] {
        let part = |name: &str| format!("application/vnd.openxmlformats-officedocument.spreadsheetml.{name}+xml");
        let relation = |id: u32, kind: &str, target: &str| format!("<Relationship Id=\"rId{id}\" Type=\"{NS_R}/{kind}\" Target=\"{target}\"/>");
        let relations = |all: &str| format!("{HEAD}<Relationships xmlns=\"{NS_RELS}\">{all}</Relationships>");
        let types = format!(
            "{HEAD}<Types xmlns=\"{NS_TYPES}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{}\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"{}\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"{}\"/></Types>",
            part("sheet.main"),
            part("styles"),
            part("worksheet")
        );
        let book = format!(
            "{HEAD}<workbook xmlns=\"{NS}\" xmlns:r=\"{NS_R}\"><sheets><sheet name=\"{SHEET}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
        );
        // The style of each column: one for each number format, after the plain one.
        let mut formats: Vec<&str> = Vec::new();
        let mut styles = Vec::new();
        for column in &self.columns {
            styles.push(match column.format.as_deref().filter(|f| !f.is_empty() && *f != "General") {
                Some(code) => {
                    let known = formats.iter().position(|f| *f == code);
                    known.unwrap_or_else(|| {
                        formats.push(code);
                        formats.len() - 1
                    }) + 1
                }
                None => 0,
            });
        }
        [
            ("[Content_Types].xml", types),
            ("_rels/.rels", relations(&relation(1, "officeDocument", "xl/workbook.xml"))),
            ("xl/workbook.xml", book),
            ("xl/_rels/workbook.xml.rels", relations(&(relation(1, "worksheet", "worksheets/sheet1.xml") + &relation(2, "styles", "styles.xml")))),
            ("xl/styles.xml", styles_xml(&formats)),
            ("xl/worksheets/sheet1.xml", self.sheet_xml(&styles)),
        ]
    }

    fn sheet_xml(&self, styles: &[usize]) -> String {
        let mut x = format!("{HEAD}<worksheet xmlns=\"{NS}\"><sheetData>");
        let names: Vec<String> = (0..self.columns.len()).map(letters).collect();
        let text = |x: &mut String, at: &str, row: usize, t: &str| {
            let _ = write!(x, "<c r=\"{at}{row}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(t));
        };
        x.push_str("<row r=\"1\">");
        for (name, column) in names.iter().zip(&self.columns).filter(|(_, column)| !column.head.is_empty()) {
            text(&mut x, name, 1, &column.head);
        }
        x.push_str("</row>");
        let rows = self.columns.iter().map(|column| column.cells.len()).max().unwrap_or(0);
        for i in 0..rows {
            let row = i + 2;
            let _ = write!(x, "<row r=\"{row}\">");
            for ((name, column), style) in names.iter().zip(&self.columns).zip(styles) {
                let Some(cell) = column.cells.get(i).and_then(Option::as_ref) else { continue };
                match (column.numbers, style) {
                    (false, _) => text(&mut x, name, row, cell),
                    (true, 0) => {
                        let _ = write!(x, "<c r=\"{name}{row}\"><v>{}</v></c>", esc(cell));
                    }
                    (true, style) => {
                        let _ = write!(x, "<c r=\"{name}{row}\" s=\"{style}\"><v>{}</v></c>", esc(cell));
                    }
                }
            }
            x.push_str("</row>");
        }
        x.push_str("</sheetData></worksheet>");
        x
    }
}

/// The least a workbook says of its styles, with a cell format for each of the number formats.
fn styles_xml(formats: &[&str]) -> String {
    let mut x = format!("{HEAD}<styleSheet xmlns=\"{NS}\">");
    if !formats.is_empty() {
        let _ = write!(x, "<numFmts count=\"{}\">", formats.len());
        for (i, code) in formats.iter().enumerate() {
            let _ = write!(x, "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 164 + i, esc_attr(code));
        }
        x.push_str("</numFmts>");
    }
    x.push_str(
        "<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>",
    );
    let _ = write!(x, "<cellXfs count=\"{}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>", formats.len() + 1);
    for i in 0..formats.len() {
        let _ = write!(x, "<xf numFmtId=\"{}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>", 164 + i);
    }
    x.push_str("</cellXfs></styleSheet>");
    x
}
