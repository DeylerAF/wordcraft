//! HTML import and export via `craft-html`.

use wordcraft_doc::{Block, Blocks, Document, Paragraph, SectionProps};

pub use craft_html::doc::{ImageLoader, PAGE_FONT, css_len_pt, decode, decode_as, decode_entity, esc, export_flow, parse, parse_with, unescape};

use crate::{from_shared, shared_section, to_shared};

mod text_breaks;
pub use text_breaks::keep_text_breaks;
#[cfg(test)]
mod page_tests;

pub fn import(html: &str) -> Result<Document, String> {
    from_shared(craft_html::doc::import(html)).map(code_in_its_font)
}

pub fn import_page(html: &str, images: ImageLoader<'_>) -> Result<Document, String> {
    in_its_language(from_shared(craft_html::doc::import_page(html, images))?, html)
}

pub fn import_with(html: &str, images: ImageLoader<'_>) -> Result<Document, String> {
    from_shared(craft_html::doc::import_with(html, images)).map(code_in_its_font)
}

pub fn import_on(html: &str, images: ImageLoader<'_>, page: &SectionProps) -> Result<Document, String> {
    in_its_language(from_shared(craft_html::doc::import_on(html, images, &shared_section(page)?))?, html)
}

/// `doc` with the code of a page (`<pre>`) in the font of the style for code. It was given the font of the text around it,
/// which browsers do not give it. A font of its own stays.
fn code_in_its_font(mut doc: Document) -> Document {
    fn each(blocks: &mut Blocks, change: &mut dyn FnMut(&mut Paragraph)) {
        for block in blocks.iter_mut() {
            match std::sync::Arc::make_mut(block) {
                Block::Para(para) => change(para),
                Block::Table(table) => table.rows.iter_mut().flat_map(|row| &mut row.cells).for_each(|cell| each(&mut cell.blocks, change)),
            }
        }
    }
    let is_code = |para: &Paragraph| para.props.style.as_deref() == Some("Code");
    if !doc.body.iter().any(|block| matches!(&**block, Block::Para(para) if is_code(para)) || matches!(&**block, Block::Table(_))) {
        return doc;
    }
    let mut of_text = vec![PAGE_FONT.to_string()];
    each(&mut doc.body, &mut |para| {
        if !is_code(para) {
            of_text.extend(para.runs.first().and_then(|run| run.props.font.clone()).filter(|font| !of_text.contains(font)));
        }
    });
    each(&mut doc.body, &mut |para| {
        if is_code(para) {
            let looks = para.runs.iter_mut().map(|run| &mut run.props).chain([&mut para.mark]);
            looks.filter(|look| look.font.as_ref().is_some_and(|font| of_text.contains(font))).for_each(|look| look.font = None);
        }
    });
    doc
}

/// `doc` in the language that the page it was read from names, which a save writes again.
fn in_its_language(doc: Document, html: &str) -> Result<Document, String> {
    let mut doc = code_in_its_font(doc);
    let mut tags = craft_html::Lexer::new(html).filter_map(|token| if let craft_html::Token::Start(tag) = token { Some(tag) } else { None });
    let named = tags.next().filter(|tag| tag.name == "html").and_then(|tag| tag.attr("lang").or_else(|| tag.attr("xml:lang")));
    let is_one =
        |lang: &String| lang.starts_with(|at: char| at.is_ascii_alphabetic()) && lang.chars().all(|at| at.is_ascii_alphanumeric() || at == '-');
    if let Some(lang) = named.filter(is_one) {
        std::sync::Arc::make_mut(&mut doc.styles).default_chr.lang = Some(lang);
    }
    Ok(doc)
}

pub fn export(doc: &Document) -> Result<String, String> {
    Ok(craft_html::doc::export(&to_shared(&doc.with_letters_in_text().with_boxes_in_text())?))
}

pub fn export_fragment(doc: &Document) -> Result<String, String> {
    Ok(craft_html::doc::export_fragment(&to_shared(&doc.with_letters_in_text())?))
}
