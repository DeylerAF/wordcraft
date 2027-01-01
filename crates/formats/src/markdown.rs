//! Markdown import and export via `craft-markdown`.

use wordcraft_doc::{Block, Document, SectionProps};

pub use craft_markdown::{Refs, escape, parse, parse_inlines};

mod source;

use crate::{from_shared, shared_section, to_shared};

/// The document that a file with this text is, without what stands before it (see [`front`]).
pub fn import(text: &str) -> Result<Document, String> {
    import_all(front(text).1)
}

fn import_all(text: &str) -> Result<Document, String> {
    from_shared(craft_markdown::import(text))
}

/// [`import`] onto `page`.
pub fn import_on(text: &str, page: &SectionProps) -> Result<Document, String> {
    from_shared(craft_markdown::import_on(front(text).1, &shared_section(page)?))
}

/// What a file says of itself before its text (its title, its date, its tags...) in lines of YAML or TOML, and the
/// rest. Nothing of the first is in the document.
fn front(text: &str) -> (&str, &str) {
    let mark = text.len() - text.trim_start_matches('\u{FEFF}').len();
    let mut at = mark;
    let mut open = None;
    for line in text.get(mark..).unwrap_or("").split_inclusive('\n') {
        let says = line.trim_end();
        at += line.len();
        let Some(sign) = open else {
            match says {
                "---" | "+++" => open = Some(says),
                _ => break,
            }
            continue;
        };
        if says == sign || sign == "---" && says == "..." {
            let rest = text.get(at..).unwrap_or("");
            let empty: usize = rest.split_inclusive('\n').take_while(|line| line.trim().is_empty()).map(str::len).sum();
            return text.split_at_checked(at + empty).unwrap_or(("", text));
        }
        // a line in Markdown can be the same as the one that opens it
        let first = at == mark + sign.len() + 1 + line.len();
        let names =
            |sign: &str| says.split_once(sign).is_some_and(|(name, after)| !name.trim().is_empty() && (after.is_empty() || after.starts_with(' ')));
        let is_one = match sign {
            "---" => says.starts_with([' ', '\t', '#']) || says.starts_with("- ") || says == "-" || names(":"),
            _ => true,
        };
        if first && (says.is_empty() || says.starts_with("- ")) || !says.is_empty() && !is_one {
            break;
        }
    }
    ("", text)
}

/// [`import_on`] returning the document and the 0-based starting line of each top-level block.
pub fn import_on_with_lines(text: &str, page: &SectionProps) -> Result<(Document, Vec<usize>), String> {
    let doc = import_on(text, page)?;
    let src_lines: Vec<&str> = text.strip_prefix('\u{FEFF}').unwrap_or(text).lines().collect();
    let mut out = Vec::with_capacity(doc.body.len());
    let mut cursor = front(text).0.lines().count();
    for block in &doc.body {
        let needle = match block.as_ref() {
            Block::Para(p) => p.text.split_whitespace().next().unwrap_or(""),
            Block::Table(t) => t
                .rows
                .first()
                .and_then(|r| r.cells.first())
                .and_then(|c| c.blocks.first())
                .and_then(|b| match b.as_ref() {
                    Block::Para(p) => p.text.split_whitespace().next(),
                    _ => None,
                })
                .unwrap_or(""),
        };
        let mut found = cursor;
        if !needle.is_empty() {
            if let Some(rel) = src_lines[cursor..].iter().position(|l| l.contains(needle)) {
                found = cursor + rel;
                cursor = found + 1;
                if matches!(block.as_ref(), Block::Table(_)) {
                    while src_lines.get(cursor).is_some_and(|l| l.trim_start().starts_with('|')) {
                        cursor += 1;
                    }
                }
            }
        } else if cursor >= src_lines.len() {
            found = src_lines.len();
        } else if let Some(rel) = src_lines[cursor..].iter().position(|l| !l.trim().is_empty()) {
            found = cursor + rel;
            cursor = found + 1;
        }
        out.push(found.min(src_lines.len()));
    }
    Ok((doc, out))
}

pub fn export(doc: &Document) -> Result<String, String> {
    Ok(as_read(&craft_markdown::export(&to_shared(&doc.with_letters_in_text().with_boxes_in_text())?)))
}

/// What the writer of the library made, with its lists so that they are read as they were.
fn as_read(text: &str) -> String {
    with_empty_items(&with_levels(text))
}

/// `text` with each item of a list right under the one that it is in. A document can have an item of the second level
/// after a paragraph, or one of the third level in one of the first: so far in, it is some code or more text of what is
/// before it.
fn with_levels(text: &str) -> String {
    /// How far in an item was written, how far in its text was, and how far in the item is now.
    type Item = (usize, usize, usize);
    let mut out = String::with_capacity(text.len());
    let mut code = None;
    let (mut open, mut was_quoted): (Vec<Item>, bool) = (Vec::new(), false);
    for line in text.split_inclusive('\n') {
        if let Some(signs) = code {
            code = Some(signs).filter(|signs| !source::closes(line.trim(), *signs));
            out.push_str(line);
            continue;
        }
        code = Some(source::fence(line.trim())).filter(|(_, length)| *length > 0);
        let (quote, rest) = line.split_at(if line.starts_with("> ") { 2 } else { 0 });
        let says = rest.trim_start_matches(' ');
        let indent = rest.len() - says.len();
        let number = says.trim_start_matches(|at: char| at.is_ascii_digit());
        let sign = match number.len() == says.len() {
            true => says.strip_prefix('-'),
            false => number.strip_prefix('.'),
        };
        let item = sign.filter(|after| after.trim_end_matches('\n').is_empty() || after.starts_with(' ')).map(|after| says.len() - after.len());
        if !says.trim().is_empty() && (item.is_none() && indent == 0 || was_quoted == quote.is_empty()) {
            open.clear();
        }
        if !says.trim().is_empty() {
            was_quoted = !quote.is_empty();
        }
        let now = match item {
            Some(sign) => {
                open.retain(|(over, ..)| *over < indent);
                let now = 4 * open.len();
                open.push((indent, indent + sign + 1, now));
                now
            }
            // more of the text of an item, or a further paragraph of it
            None => open.iter().rfind(|(_, text, _)| *text <= indent).map_or(indent, |(was, _, now)| indent - was + now),
        };
        out.push_str(quote);
        out.extend(std::iter::repeat_n(' ', now));
        // with more than one space after its sign, what goes on with the item would not be as far in as its text
        match item.map(|sign| says.split_at(sign)) {
            Some((sign, text)) if text.starts_with("  ") => out.extend([sign, " ", text.trim_start_matches(' ')]),
            _ => out.push_str(says),
        }
    }
    out
}

/// `text` with an empty line before each empty item that is under another one: without it the sign of the item is taken
/// for the line under a heading, or for more text of the other one.
fn with_empty_items(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // the signs that the code around a line is between, and how far in the line before begins
    let (mut code, mut last) = (None, None);
    for line in text.split_inclusive('\n') {
        let says = line.trim();
        let indent = line.len() - line.trim_start().len();
        let is_number = |number: &str| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit());
        let is_empty_item = says == "-" || says.strip_suffix('.').is_some_and(is_number);
        match code {
            Some(signs) => code = Some(signs).filter(|signs| !source::closes(says, *signs)),
            None if is_empty_item && last.is_some_and(|last| last < indent) => out.push('\n'),
            None => code = Some(source::fence(says)).filter(|(_, length)| *length > 0),
        }
        last = (code.is_none() && !says.is_empty()).then_some(indent);
        out.push_str(line);
    }
    out
}

/// The Markdown of `doc`, with what nobody changed as the file it was read from has it (see [`source`]).
pub fn text(doc: &Document) -> Result<String, String> {
    let anew = export(doc)?;
    let Some(was) = crate::txt::text_of(doc, crate::MARKDOWN) else { return Ok(anew) };
    let (front, was) = front(&was);
    Ok([front, &source::keep(was, &anew).map(|(kept, _)| kept).filter(|kept| is_all_text(front, kept)).unwrap_or(anew)].concat())
}

/// Whether nothing at the start of `text` is taken for what a file says of itself.
fn is_all_text(before: &str, text: &str) -> bool {
    !before.is_empty() || front(text).0.is_empty()
}

/// Whether [`text`] writes some of the file that `doc` was read from anew, without what the document has no place for,
/// where nobody changed that.
pub fn loses_the_file(doc: &Document) -> bool {
    let Some(was) = crate::txt::text_of(doc, crate::MARKDOWN) else { return false };
    let (front, was) = front(&was);
    !export(doc).is_ok_and(|anew| source::keep(was, &anew).is_some_and(|(kept, is_all)| is_all && is_all_text(front, &kept)))
}

/// `doc` was read again from `text`, which takes the place of what is in the file it came from.
pub fn take_text(doc: &mut Document, text: &str) {
    if doc.kept.get().is_none_or(|kept| kept.format == crate::MARKDOWN) {
        let bytes = crate::txt::as_the_file(&text.replace("\r\n", "\n"), doc, crate::MARKDOWN);
        crate::txt::keep(doc, crate::MARKDOWN, &bytes);
    }
}
