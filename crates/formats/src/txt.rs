//! Plain text: UTF-8 (with or without BOM, and with some broken bytes), UTF-16 and UTF-32 LE/BE (BOM or
//! sniffed), else the legacy encoding the bytes look like (GBK/GB18030, Big5, Shift_JIS, EUC-KR, Windows code
//! pages…; #778), Windows-1252 when nothing fits better.
//! Export writes the lines nobody changed as the file had them, and all of it in the file's encoding and
//! with its line ends ([`source`]); a document that comes from no text file is UTF-8 with the line ends of
//! the system.
//! List paragraphs get their label and a tab, table cells are separated by tabs; footnotes and endnotes
//! follow the text as `[mark] note`.

use std::borrow::Cow;
use std::sync::Arc;

use wordcraft_doc::kept::{Kept, KeptXml};
use wordcraft_doc::para::{COLUMN_BREAK, LINE_BREAK, OBJ, PAGE_BREAK};
use wordcraft_doc::{CharProps, Document, Paragraph, para_block};

pub use wordcraft_doc::encoding::cp1252;

use crate::model::{FBlock, FlowOpts, Fmt, Inline, ListCounter, from_doc_with, part_flow};

#[cfg(test)]
mod legacy_oracle_tests;
pub(crate) mod source;

use source::Source;

const UTF32_LE_BOM: &[u8] = &[0xFF, 0xFE, 0x00, 0x00];
const UTF32_BE_BOM: &[u8] = &[0x00, 0x00, 0xFE, 0xFF];

fn utf32(b: &[u8], le: bool) -> String {
    let (units, tail) = b.as_chunks::<4>();
    units
        .iter()
        .map(|c| {
            let u = if le { u32::from_le_bytes(*c) } else { u32::from_be_bytes(*c) };
            char::from_u32(u).unwrap_or('\u{FFFD}')
        })
        .chain((!tail.is_empty()).then_some(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn decode_utf32_bom(b: &[u8]) -> Option<String> {
    if let Some(rest) = b.strip_prefix(UTF32_LE_BOM) {
        return Some(utf32(rest, true));
    }
    b.strip_prefix(UTF32_BE_BOM).map(|rest| utf32(rest, false))
}

// Detection is shared with the other Craft apps. WordCraft's `cp1252` and encoding_rs agree on
// every byte (pinned by `legacy_oracle_tests`), so a Windows-1252 guess needs no local mapping.
pub use craft_mime::detect::legacy;

/// Does `b` look like plain text ([`craft_mime::detect::is_text`])? A UTF-32 BOM counts as text.
pub fn is_text(b: &[u8]) -> bool {
    b.starts_with(UTF32_LE_BOM) || b.starts_with(UTF32_BE_BOM) || craft_mime::detect::is_text(b)
}

/// Decode text bytes: UTF-32 first, then UTF-8 with some broken bytes, then
/// [`craft_mime::detect::decode`] (other BOMs, UTF-16 without BOM, UTF-8, the legacy encoding the bytes look
/// like).
pub fn decode(b: &[u8]) -> String {
    let sniffed = || unmarked_utf32(b).map(|little| utf32(b, little)).or_else(|| broken_utf8(b));
    decode_utf32_bom(b).or_else(sniffed).unwrap_or_else(|| craft_mime::detect::decode(b))
}

/// Whether `b` is UTF-32 without a BOM, which has a zero byte or two in every letter: `Some(true)`
/// little-endian, `Some(false)` big-endian.
fn unmarked_utf32(b: &[u8]) -> Option<bool> {
    let (units, []) = b.get(..b.len().min(512))?.as_chunks::<4>() else { return None };
    // A letter of the first planes: a unit of UTF-16 text would have to be a control character for that.
    let letter = |unit: u32| (0x09..0x4_0000).contains(&unit) && char::from_u32(unit).is_some();
    let of = |read: fn([u8; 4]) -> u32| units.iter().all(|unit| letter(read(*unit)));
    (!units.is_empty() && b.len().is_multiple_of(4)).then_some(())?;
    if of(u32::from_le_bytes) { Some(true) } else { of(u32::from_be_bytes).then_some(false) }
}

/// UTF-8 of which some bytes are broken, with U+FFFD for them: a legacy encoding gives four letters of UTF-8
/// for each thing that is none only by chance.
fn broken_utf8(b: &[u8]) -> Option<String> {
    let marks: [&[u8]; 3] = [&[0xEF, 0xBB, 0xBF], &[0xFF, 0xFE], &[0xFE, 0xFF]];
    if marks.iter().any(|mark| b.starts_with(mark)) || b.contains(&0) {
        return None;
    }
    let (mut letters, mut broken) = (0_usize, 0_usize);
    for chunk in b.utf8_chunks() {
        letters += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        broken += usize::from(!chunk.invalid().is_empty());
    }
    (broken > 0 && letters / 4 >= broken).then(|| String::from_utf8_lossy(b).into_owned())
}

/// Decode bytes in a named encoding (a WHATWG label such as `gbk`, `gb18030`, `big5`,
/// `shift_jis`, `euc-kr`, `utf-16le`, `windows-1251`); `None` when the label isn't known.
/// The generic `utf-32` label honors either BOM and defaults to little-endian without one.
pub fn decode_as(b: &[u8], label: &str) -> Option<String> {
    let clean = label.trim().to_ascii_lowercase();
    match clean.as_str() {
        "utf-32" => return Some(decode_utf32_bom(b).unwrap_or_else(|| utf32(b, true))),
        "utf-32le" => return Some(utf32(b.strip_prefix(UTF32_LE_BOM).unwrap_or(b), true)),
        "utf-32be" => return Some(utf32(b.strip_prefix(UTF32_BE_BOM).unwrap_or(b), false)),
        _ => {}
    }
    let enc = encoding_rs::Encoding::for_label(clean.as_bytes())?;
    Some(enc.decode(b).0.into_owned())
}

/// The line end of a text that comes from no file: the one the system's other programs write.
pub const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The file a document was read from, for a save in the same `format` to write what nobody changed as
/// it was (see [`Kept`]).
pub fn keep(doc: &mut Document, format: &str, bytes: &[u8]) {
    doc.kept = Kept::new(KeptXml { format: format.into(), file: Some(Arc::new(bytes.into())), ..Default::default() });
}

/// The text of the file of `format` that `doc` was read from, with `\n` between its lines.
pub(crate) fn text_of(doc: &Document, format: &str) -> Option<String> {
    Some(Source::of(doc, format)?.text().replace("\r\n", "\n"))
}

/// `text`, with `\n` between its lines, as the file of `format` that `doc` was read from writes it: in its
/// encoding, with its line ends, and with the bytes of the lines that say the same.
pub(crate) fn as_the_file(text: &str, doc: &Document, format: &str) -> Vec<u8> {
    match Source::of(doc, format) {
        Some(source) => source.with_lines(&text.split('\n').map(Cow::from).collect::<Vec<_>>(), ""),
        None => text.into(),
    }
}

/// A document with one paragraph per line, with vertical tabs as manual line breaks. It keeps the file
/// (see [`keep`]).
pub fn import(bytes: &[u8]) -> Document {
    let mut doc = read(&decode(bytes));
    keep(&mut doc, FORMAT, bytes);
    doc
}

/// The name of plain text in what a document keeps of its file.
const FORMAT: &str = "txt";

fn read(text: &str) -> Document {
    let mut doc = Document::new();
    doc.body = source::lines_of(text).map(|(line, _)| para_block(Paragraph::with_text(&said(line), CharProps::default()))).collect();
    doc
}

/// A line of a text file as its paragraph says it: a vertical tab is a line break, and the other control
/// characters, but those of the breaks and the tab, have no place there.
fn said(line: &str) -> Cow<'_, str> {
    let stays = |c: &char| !(c.is_control() || *c == OBJ) || matches!(*c, '\t' | PAGE_BREAK | COLUMN_BREAK);
    if line.chars().all(|c| stays(&c)) {
        return line.into();
    }
    line.chars().map(|c| if c == '\u{000B}' { LINE_BREAK } else { c }).filter(|c| stays(c) || *c == LINE_BREAK).collect()
}

/// [`import`] onto `page`: plain text gives no page size (#1381).
pub fn import_on(bytes: &[u8], page: &wordcraft_doc::SectionProps) -> Document {
    let mut doc = import(bytes);
    doc.last_section = page.clone();
    doc
}

/// `starts` (body level only) says which of `blocks` begin a paragraph of the document rather
/// than continue one after a page break inside it.
fn blocks_text(blocks: &[FBlock], starts: &[bool], out: &mut Vec<String>, lists: &mut ListCounter, depth: usize) {
    for (i, b) in blocks.iter().enumerate() {
        match b {
            FBlock::Para(p) => {
                let mut line = String::new();
                match p.list {
                    Some(li) => {
                        line.push_str(&"\t".repeat(li.level as usize));
                        line.push_str(&lists.label(li));
                        line.push('\t');
                    }
                    None => lists.reset(),
                }
                // A column break stays the U+000E `import` reads as one (#9695).
                line.push_str(&p.shown_text().replace('\u{000C}', ""));
                // A page break is the form feed `import` reads as one. One inside a paragraph
                // stays inside its line, so the paragraph it split comes back whole; one
                // between paragraphs starts the next line, keeping them apart.
                if depth == 0 && p.page_break {
                    line.insert(0, '\u{000C}');
                    if !starts.get(i).copied().unwrap_or(true)
                        && let Some(prev) = out.last_mut()
                    {
                        prev.push_str(&line);
                        continue;
                    }
                }
                out.push(line);
            }
            FBlock::Table(t) => {
                lists.reset();
                let cols = t.cols();
                for row in &t.rows {
                    let mut cells: Vec<String> = Vec::new();
                    for c in row {
                        if c.covered || depth > 8 {
                            cells.push(String::new());
                        } else {
                            let mut parts = Vec::new();
                            blocks_text(&c.blocks, &[], &mut parts, &mut ListCounter::default(), depth + 1);
                            parts.retain(|part| !part.is_empty());
                            // Flatten structural separators while preserving spaces typed in the cell.
                            cells.push(
                                parts
                                    .join(" ")
                                    .replace("\r\n", " ")
                                    .replace(['\t', '\r', '\n', '\u{000B}', '\u{000E}', '\u{0085}', '\u{2028}', '\u{2029}'], " "),
                            );
                        }
                        for _ in 1..c.colspan.clamp(1, 63) {
                            cells.push(String::new());
                        }
                    }
                    cells.resize(cols, String::new());
                    out.push(cells.join("\t"));
                }
            }
        }
    }
}

/// A note's text on one line: its paragraphs and cells apart by a space.
fn note_text(blocks: &[FBlock]) -> String {
    let mut lines = Vec::new();
    blocks_text(blocks, &[], &mut lines, &mut ListCounter::default(), 1);
    let text = lines.join(" ").replace('\u{000E}', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Puts the mark of each note reference in the text as `[mark]` and adds its `[mark] note` line to
/// `notes`. Footnotes and endnotes share one numbering, so no two automatic marks are the same; a
/// custom mark takes a number too, as in the layout.
fn mark_notes(blocks: &mut [FBlock], notes: &mut Vec<String>) {
    for b in blocks {
        match b {
            FBlock::Para(p) => {
                for i in &mut p.inlines {
                    if let Inline::Note { custom, blocks, .. } = i {
                        // A reference whose note isn't in the document (a copied fragment has only
                        // the body) has no text to show: it leaves no mark and no note.
                        let mark = if blocks.is_empty() {
                            String::new()
                        } else {
                            let mark = if custom.is_empty() { format!("[{}]", notes.len() + 1) } else { format!("[{custom}]") };
                            notes.push(format!("{mark} {}", note_text(blocks)));
                            mark
                        };
                        *i = Inline::Text(mark, Fmt::default());
                    }
                }
            }
            FBlock::Table(t) => {
                for c in t.rows.iter_mut().flatten().filter(|c| !c.covered) {
                    mark_notes(&mut c.blocks, notes);
                }
            }
        }
    }
}

/// The text of `doc` as the text file it was read from writes it, or in UTF-8 with the line ends of the
/// system; a page break is a form feed and a column break U+000E. The notes follow the text after an
/// empty line.
pub fn export(doc: &Document) -> Result<Vec<u8>, String> {
    export_with(doc, "")
}

/// [`export`] with `after`, which has `\n` between its lines, at the end.
pub(crate) fn export_with(doc: &Document, after: &str) -> Result<Vec<u8>, String> {
    let doc_text = doc.with_letters_in_text();
    let whole = doc_text.with_boxes_in_text();
    let lines = lines(&whole)?;
    Ok(match Source::of(doc, FORMAT) {
        Some(source) => source.with_lines(&lines, after),
        None => (lines.join("\n") + after).replace('\n', LINE_END).into_bytes(),
    })
}

/// Whether the body of `doc` is nothing but text: paragraphs with no look of their own. The language of the
/// words, which is there for their spelling, is none.
fn only_text(doc: &Document) -> bool {
    let bare = |look: &CharProps| *look == CharProps { lang: look.lang.clone(), no_proof: look.no_proof, ..CharProps::default() };
    doc.body.iter().all(|block| {
        block.as_para().is_some_and(|p| {
            p.props.is_empty() && p.section.is_none() && p.objects.is_empty() && bare(&p.mark) && p.runs.iter().all(|run| bare(&run.props))
        })
    })
}

/// The lines of `doc` as a text file has them, those of the notes at the end. A line break inside a
/// paragraph is `\n`.
fn lines(doc: &Document) -> Result<Vec<Cow<'_, str>>, String> {
    // Only text is what it says, unless its style numbers it.
    if only_text(doc) && doc.styles.para_style_props("Normal").0.numbering.is_none() {
        crate::conversion_can_be_done()?;
        return Ok(doc.body.iter().filter_map(|block| block.as_para()).map(|p| p.text.as_str().into()).collect());
    }
    let shared = wordcraft_docx::to_shared_model(doc).map_err(|e| e.to_string())?;
    let opts = FlowOpts { notes: true, ..Default::default() };
    let mut flow = from_doc_with(&shared, opts);
    // The flow splits a paragraph at each page break inside it, the same as two paragraphs with a
    // break starting the second: which flow paragraphs start one of the document's tells them apart.
    let starts: Vec<bool> = shared
        .body
        .iter()
        .flat_map(|b| {
            let pieces = match &**b {
                craft_wordmodel::Block::Para(_) => part_flow(&shared, &vec![b.clone()], opts).len().max(1),
                craft_wordmodel::Block::Table(_) => 1,
            };
            std::iter::once(true).chain(std::iter::repeat_n(false, pieces - 1))
        })
        .collect();
    let starts = if starts.len() == flow.blocks.len() { starts } else { Vec::new() };
    let mut notes = Vec::new();
    mark_notes(&mut flow.blocks, &mut notes);
    let mut lines = Vec::new();
    blocks_text(&flow.blocks, &starts, &mut lines, &mut ListCounter::default(), 0);
    if !notes.is_empty() {
        lines.push(String::new());
        lines.extend(notes);
    }
    Ok(lines.into_iter().map(Cow::from).collect())
}

#[cfg(test)]
mod tests {
    use super::source::{Letters, Units};
    use super::*;
    use crate::model::{Cell, Para};
    use encoding_rs::Encoding;
    use wordcraft_doc::{Block, SectionProps, Table};

    #[test]
    fn utf32_marks_one_incomplete_trailing_unit() {
        for (bom, label, scalar) in [(UTF32_LE_BOM, "utf-32le", 0x1f30d_u32.to_le_bytes()), (UTF32_BE_BOM, "utf-32be", 0x1f30d_u32.to_be_bytes())] {
            let bytes = [bom, &scalar].concat();
            assert_eq!(decode(&bytes), "🌍");
            for len in 1..=3 {
                let truncated = [bytes.as_slice(), &scalar[..len]].concat();
                assert_eq!(decode(&truncated), "🌍�");
                assert_eq!(decode_as(&truncated[4..], label).as_deref(), Some("🌍�"));
            }
        }
    }

    #[test]
    fn test_utf32_bom_decode_and_sniffing() {
        let mut u32le = vec![0xFF, 0xFE, 0x00, 0x00];
        for c in "Hello 🦀".chars() {
            u32le.extend((c as u32).to_le_bytes());
        }
        assert!(is_text(&u32le));
        assert_eq!(decode(&u32le), "Hello 🦀");
        assert_eq!(decode_as(&u32le, "utf-32"), Some("Hello 🦀".into()));
        assert_eq!(decode_as(&u32le, "utf-32le"), Some("Hello 🦀".into()));
        assert_eq!(decode_as(&u32le[4..], "utf-32"), Some("Hello 🦀".into()));

        let mut u32be = vec![0x00, 0x00, 0xFE, 0xFF];
        for c in "World 🌍".chars() {
            u32be.extend((c as u32).to_be_bytes());
        }
        assert!(is_text(&u32be));
        assert_eq!(decode(&u32be), "World 🌍");
        assert_eq!(decode_as(&u32be, "utf-32"), Some("World 🌍".into()));
        assert_eq!(decode_as(&u32be, "utf-32be"), Some("World 🌍".into()));
    }

    #[test]
    fn test_import_preserves_soft_breaks() {
        let page = SectionProps { page_w: 432.0, ..Default::default() };
        let doc = import_on(b"A\x0BB\nC\x0CD\x0EE\r\nF", &page);
        let first = format!("A{LINE_BREAK}B");
        let second = format!("C{PAGE_BREAK}D{COLUMN_BREAK}E");
        assert_eq!(doc.body.len(), 3);
        assert_eq!(doc.body[0].as_para().map(|p| p.text.as_str()), Some(first.as_str()));
        assert_eq!(doc.body[1].as_para().map(|p| p.text.as_str()), Some(second.as_str()));
        assert_eq!(doc.body[2].as_para().map(|p| p.text.as_str()), Some("F"));
        assert_eq!(doc.last_section, page);
    }

    #[test]
    fn imported_vertical_tab_round_trips_as_docx_line_break() -> Result<(), wordcraft_docx::DocxError> {
        let doc = import(b"A\x0BB\nC");
        let reopened = wordcraft_docx::read(&wordcraft_docx::write(&doc)?)?;
        let first = format!("A{LINE_BREAK}B");
        assert_eq!(reopened.body.len(), 2);
        assert_eq!(reopened.body[0].as_para().map(|p| p.text.as_str()), Some(first.as_str()));
        assert_eq!(reopened.body[1].as_para().map(|p| p.text.as_str()), Some("C"));
        Ok(())
    }

    /// #9695: a page break was saved as a paragraph end and a column break was dropped, so a
    /// .txt opened and saved lost both breaks.
    #[test]
    fn page_and_column_breaks_survive_a_plain_text_save_and_reopen() {
        let doc = import(b"A\x0CB\nC\x0ED\nE");
        let reopened = import(&export(&doc).unwrap());
        let texts = |d: &Document| d.body.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>();
        assert_eq!(texts(&reopened), texts(&doc));
    }

    /// What `change` makes of the file with these bytes.
    fn after(bytes: &[u8], change: impl FnOnce(&mut Vec<String>)) -> Vec<u8> {
        let mut doc = import(bytes);
        let mut lines: Vec<String> = doc.body.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect();
        change(&mut lines);
        doc.body = lines.iter().map(|line| para_block(Paragraph::with_text(line, CharProps::default()))).collect();
        export(&doc).unwrap()
    }

    fn in_units(text: &str, units: Units, marked: bool) -> Vec<u8> {
        let letters = Letters { marked, units };
        [letters.mark(), &letters.write(text).unwrap()].concat()
    }

    #[test]
    fn what_nobody_changed_is_written_as_it_was() {
        let page = |page: &'static Encoding, text: &str| in_units(text, Units::Page(page), false);
        let word = "día, año\r\n2 €\r\n";
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("nothing", b"".to_vec()),
            ("an empty line", b"\n".to_vec()),
            ("empty lines", b"\n\n\r\n\n".to_vec()),
            ("one line", b"We meet on Monday.".to_vec()),
            ("lf", b"One\nTwo\n".to_vec()),
            ("crlf", b"One\r\nTwo\r\n".to_vec()),
            ("cr", b"One\rTwo\r".to_vec()),
            ("no end after the last", b"One\r\nTwo".to_vec()),
            ("every end", b"One\nTwo\r\nThree\rFour\n\r\nTwo\n".to_vec()),
            ("colours of a terminal", b"\x1b[31mred\x1b[0m\nplain\x07\nred\n".to_vec()),
            ("breaks", b"A\x0BB\nC\x0CD\x0EE\r\n\x0C\nF\x0C\n\x0CG\x0C\x0C\n\x0B\n\x0E".to_vec()),
            ("spaces", b"  a\tb  \n\t\n \n\tc\t\t\n".to_vec()),
            ("marked", in_units("día\n", Units::Utf8, true)),
            ("utf-16le", in_units(word, Units::Utf16 { little: true }, true)),
            ("utf-16be", in_units(word, Units::Utf16 { little: false }, true)),
            ("utf-16le without a mark", in_units("Monday\r\n🌍\r\n", Units::Utf16 { little: true }, false)),
            ("utf-16be without a mark", in_units("Monday\r\n🌍\r\n", Units::Utf16 { little: false }, false)),
            ("utf-32le", in_units("día 🌍\n", Units::Utf32 { little: true }, true)),
            ("utf-32be", in_units("día 🌍\n", Units::Utf32 { little: false }, true)),
            ("windows-1252", page(encoding_rs::WINDOWS_1252, word)),
            ("windows-1251", page(encoding_rs::WINDOWS_1251, "Привет, как дела?\r\nВстреча в понедельник.\r\n")),
            ("shift_jis", page(encoding_rs::SHIFT_JIS, "こんにちは世界\r\n今日は月曜日です\r\n")),
            ("gbk", page(encoding_rs::GBK, "你好,世界。\r\n今天天气很好\r\n")),
        ];
        for (name, bytes) in files {
            assert_eq!(export(&import(&bytes)).unwrap(), bytes, "{name}: {:?}", decode(&bytes));
        }
    }

    #[test]
    fn a_change_leaves_the_other_lines_alone() {
        let file = b"One\x07\nTwo\r\nThree\nTwo\nLast\x07";
        let changed = |change: fn(&mut Vec<String>)| after(file, change);
        assert_eq!(changed(|lines| lines[1] = "Second".into()), b"One\x07\nSecond\r\nThree\nTwo\nLast\x07");
        assert_eq!(changed(|lines| lines.insert(1, "New".into())), b"One\x07\nNew\nTwo\r\nThree\nTwo\nLast\x07");
        assert_eq!(changed(|lines| lines.insert(2, "New".into())), b"One\x07\nTwo\r\nNew\r\nThree\nTwo\nLast\x07");
        assert_eq!(changed(|lines| lines.push("New".into())), b"One\x07\nTwo\r\nThree\nTwo\nLast\x07\nNew");
        assert_eq!(changed(|lines| lines.truncate(2)), b"One\x07\nTwo");
        assert_eq!(changed(|lines| drop(lines.remove(0))), b"Two\r\nThree\nTwo\nLast\x07");
        assert_eq!(changed(|lines| lines.rotate_left(1)), b"Two\r\nThree\nTwo\nLast\x07\nOne\x07");
        // The equal lines after a changed one keep their own ends.
        assert_eq!(after(b"A\nA\r\nB\r\n", |lines| lines[0] = "Z".into()), b"Z\nA\r\nB\r\n");
        assert_eq!(after(b"\n\r\n\nZ", |lines| lines[0] = "x".into()), b"x\n\r\n\nZ");
        // A line break inside a paragraph ends a line as the others do.
        assert_eq!(after(b"One\nTwo", |lines| lines[0] = "1\n2".into()), b"1\n2\nTwo");
        assert_eq!(after(b"One\r\nTwo", |lines| lines[0] = "1\n2".into()), b"1\r\n2\r\nTwo");
        assert_eq!(after(b"A\x0BB\nC\n", |lines| lines[1] = "D".into()), b"A\x0BB\nD\n");
        // Where the file has them as vertical tabs, they stay so.
        assert_eq!(after(b"A\x0BB\nC\n", |lines| lines[0] = "A\nBb\nE".into()), b"A\x0BBb\x0BE\nC\n");
        // Also in what is behind a line that was parted; a new line has them as the one before it.
        let parted = |lines: &mut Vec<String>| drop(lines.splice(..1, ["One".into(), "\ntwo\nthree".into()]));
        assert_eq!(after(b"One\x0Btwo\x0Bthree\nfour\x0Bfive\n", parted), b"One\n\x0Btwo\x0Bthree\nfour\x0Bfive\n");
        assert_eq!(after(b"A\x0BB\nC\n", |lines| lines.insert(2, "D\nE".into())), b"A\x0BB\nC\nD\nE\n");
    }

    /// Whatever the file: one changed line changes nothing else.
    #[test]
    fn one_changed_line_is_all_that_changes() {
        let mut seed = 11_u32;
        let mut next = |below: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % below
        };
        let ways = [(Units::Utf8, false), (Units::Utf8, true), (Units::Utf16 { little: true }, true), (Units::Utf32 { little: false }, true)];
        for _ in 0..2_000 {
            let mut pieces = Vec::new();
            for _ in 0..next(9) {
                pieces.push(["", "a", "b", "a\x07", "día", "\x0Ba", "a\x0C", "🌍 "][next(8)]);
                pieces.push(["\n", "\n", "\r\n", "\r"][next(4)]);
            }
            pieces.push(["", "a", "b\x07"][next(3)]);
            let file = pieces.concat();
            let mut pieces: Vec<&str> = source::lines_of(&file).flat_map(|(line, end)| [line, end]).collect();
            let (units, marked) = ways[next(4)];
            let line = next(pieces.len() / 2);
            let changed = after(&in_units(&file, units, marked), |lines| lines[line] = "changed".into());
            pieces[line * 2] = "changed";
            assert_eq!(changed, in_units(&pieces.concat(), units, marked), "{file:?} {line}");
        }
    }

    #[test]
    fn a_letter_the_encoding_does_not_have_makes_the_file_utf_8() {
        let old = in_units("Pequeño día\r\n", Units::Page(encoding_rs::WINDOWS_1252), false);
        assert_eq!(after(&old, |lines| lines[0] += ", 2 €"), b"Peque\xF1o d\xEDa, 2 \x80\r\n");
        assert_eq!(after(&old, |lines| lines[0] += " 🌍"), "\u{FEFF}Pequeño día 🌍\r\n".as_bytes());
        // Shift_JIS has a backslash where it lacks the yen sign, and another dash for the minus sign.
        let old = in_units("こんにちは世界\r\n今日は月曜日です\r\n", Units::Page(encoding_rs::SHIFT_JIS), false);
        for letter in ["¥", "−"] {
            assert_eq!(after(&old, |lines| lines[0] = letter.into()), format!("\u{FEFF}{letter}\r\n今日は月曜日です\r\n").as_bytes(), "{letter}");
        }
    }

    /// What is read as U+FFFD, or not at all, stays in the lines nobody changed.
    #[test]
    fn broken_bytes_stay_where_they_are() {
        let two = |little| Units::Utf16 { little };
        let half = [in_units("día\n", two(true), true), vec![0x3C, 0xD8], in_units("🌍\nEnd", two(true), false)].concat();
        let odd = [in_units("Monday\nEnd", two(false), true), vec![0x3C]].concat();
        let marked = b"\xEF\xBB\xBFMonday\xFF\nEnd".to_vec();
        // One byte that is no UTF-8 does not make the file one of another encoding.
        let bare = ["Año, día, mañana, sí".as_bytes(), b"\xFF\nEnd"].concat();
        for bytes in [&half, &odd, &marked, &bare] {
            assert_eq!(&export(&import(bytes)).unwrap(), bytes);
        }
        assert_eq!(after(&half, |lines| lines[2] = "→".into()), [&half[..half.len() - 6], &in_units("→", two(true), false)].concat());
        assert_eq!(after(&odd, |lines| lines[0] = "Ø".into()), [&in_units("Ø\nEnd", two(false), true)[..], &[0x3C]].concat());
        assert_eq!(after(&marked, |lines| lines[1] = "→".into()), b"\xEF\xBB\xBFMonday\xFF\n\xE2\x86\x92");
        assert_eq!(decode(&bare), "Año, día, mañana, sí\u{FFFD}\nEnd");
        assert_eq!(after(&bare, |lines| lines[1] = "→".into()), [&bare[..bare.len() - 3], "→".as_bytes()].concat());
        // Too little to tell is read as before.
        assert_eq!(decode(b"a\xC3\xB1o \xFF"), craft_mime::detect::decode(b"a\xC3\xB1o \xFF"));
    }

    #[test]
    fn utf_32_needs_no_mark() {
        for little in [true, false] {
            let four = Units::Utf32 { little };
            let bytes = in_units("día 🌍\nEnd", four, false);
            assert_eq!(decode(&bytes), "día 🌍\nEnd");
            assert_eq!(after(&bytes, |lines| lines[1] = "Fin".into()), in_units("día 🌍\nFin", four, false));
            // Not what is one letter for each two bytes.
            let bytes = in_units("a\nb\n", Units::Utf16 { little }, false);
            assert_eq!(decode(&bytes), "a\nb\n");
        }
    }

    /// The text of a document goes the short way when it is nothing else, and that way says the same.
    #[test]
    fn only_text_is_written_as_the_flow_writes_it() {
        let letters = (0..=0xFFFF_u32).chain(0x1_F300..0x1_F320).filter_map(char::from_u32).filter(|c| !matches!(c, '\r' | '\n'));
        let text = letters.map(|c| format!("a{c}b{c}\n")).collect::<String>() + "\x0C\n\x0Ca\x0Cb\x0C\n\x0Ba\x0B\n \t \n";
        let mut doc = read(&text);
        assert!(only_text(&doc));
        let short: Vec<String> = lines(&doc).unwrap().into_iter().map(Cow::into_owned).collect();
        // One word that is bold is not only text.
        doc.body.push(para_block(Paragraph::with_text("bold", CharProps { bold: Some(true), ..Default::default() })));
        assert!(!only_text(&doc));
        let long = lines(&doc).unwrap();
        assert_eq!(long.len(), short.len() + 1);
        for (short, long) in short.iter().zip(&long) {
            assert_eq!(short, long, "{:?}", short.chars().nth(1).map(u32::from));
        }
    }

    #[test]
    fn a_new_text_has_the_line_ends_of_the_system_and_what_follows_it_those_of_the_file() {
        let doc = Document::from_text("One\nTwo");
        assert_eq!(export(&doc).unwrap(), format!("One{LINE_END}Two").as_bytes());
        assert_eq!(export_with(&doc, "\nEnd").unwrap(), format!("One{LINE_END}Two{LINE_END}End").as_bytes());
        let file = in_units("Uno\rdos", Units::Utf16 { little: true }, true);
        assert_eq!(export_with(&import(&file), "\nEnd").unwrap(), in_units("Uno\rdos\rEnd", Units::Utf16 { little: true }, true));
    }

    /// A form feed starting a line is a page break between two paragraphs: saved, it stays on
    /// its own line rather than joining the paragraph before it.
    #[test]
    fn a_page_break_between_paragraphs_keeps_them_apart_on_save() {
        let doc = import(b"A\n\x0CB");
        let reopened = import(&export(&doc).unwrap());
        let texts = |d: &Document| d.body.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>();
        assert_eq!(texts(&reopened), texts(&doc));
    }

    #[test]
    fn test_txt_export_preserves_spaces_inside_table_cells() {
        let paragraph = |text| para_block(Paragraph::with_text(text, CharProps::default()));
        let mut table = Table::new(2, 2, 200.0);
        table.rows[0].cells[0].blocks = vec![paragraph("  A\u{00A0}B  C\tD\nE\u{000E}F"), paragraph("G\u{2009}H  ")];
        table.rows[0].cells[1].blocks = vec![paragraph("Right")];
        table.rows[1].cells[1].blocks = vec![paragraph("Last")];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];

        assert_eq!(export(&doc).unwrap(), format!("  A\u{00A0}B  C D E F G\u{2009}H  \tRight{LINE_END}\tLast").as_bytes());
    }

    #[test]
    fn txt_table_export_flattens_record_separators_without_adding_spaces_for_empty_paragraphs() {
        let paragraph = |text| para_block(Paragraph::with_text(text, CharProps::default()));
        let mut nested = Table::new(1, 2, 40.0);
        nested.rows[0].cells[0].blocks = vec![paragraph("p")];
        nested.rows[0].cells[1].blocks = vec![paragraph("q")];
        let mut table = Table::new(2, 3, 200.0);
        table.rows[0].cells[0].blocks = vec![paragraph("A"), paragraph(""), paragraph("B"), paragraph("")];
        table.rows[0].cells[1].blocks = vec![paragraph("X"), std::sync::Arc::new(Block::Table(nested)), paragraph("")];
        table.rows[0].cells[2].blocks = vec![paragraph("  C\u{00A0}D  E\u{0085}F\u{2028}G\u{2029}H\tI\nJ\u{000E}K  ")];
        table.rows[1].cells[1].blocks = vec![paragraph("L"), paragraph("  "), paragraph("R")];
        table.rows[1].cells[2].blocks = vec![paragraph("End")];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];

        assert_eq!(export(&doc).unwrap(), format!("A B\tX p q\t  C\u{00A0}D  E F G H I J K  {LINE_END}\tL    R\tEnd").as_bytes());
    }

    #[test]
    fn test_table_export_colspan_covered_and_newline_cleaning() {
        let mut t = crate::model::FTable::default();
        let mut c1 = Cell { colspan: 2, ..Default::default() };
        let mut p1 = Para::default();
        p1.push_text("Merged\r\nHeader\tItem\rWith\u{000B}Breaks", &Fmt::default());
        c1.blocks.push(FBlock::Para(p1));

        let mut c2 = Cell::default();
        let mut p2 = Para::default();
        p2.push_text("Col 3", &Fmt::default());
        c2.blocks.push(FBlock::Para(p2));

        let c3 = Cell { covered: true, ..Default::default() };

        let mut c4 = Cell::default();
        let mut p4 = Para::default();
        p4.push_text("Row 2 Col 2", &Fmt::default());
        c4.blocks.push(FBlock::Para(p4));

        let mut c5 = Cell::default();
        let mut p5 = Para::default();
        p5.push_text("Row 2 Col 3", &Fmt::default());
        c5.blocks.push(FBlock::Para(p5));

        t.rows.push(vec![c1, c2]);
        t.rows.push(vec![c3, c4, c5]);

        let mut out = Vec::new();
        let blocks = vec![FBlock::Table(t)];
        blocks_text(&blocks, &[], &mut out, &mut ListCounter::default(), 0);

        assert_eq!(out.len(), 2);
        // The second field pads the two-column span of the first cell.
        assert_eq!(out[0], "Merged Header Item With Breaks\t\tCol 3");
        // Row 2: Covered cell is empty -> "\tRow 2 Col 2\tRow 2 Col 3"
        assert_eq!(out[1], "\tRow 2 Col 2\tRow 2 Col 3");
    }
}
