//! What a web page keeps of itself when it is read as a document.

use super::*;

/// The language of a page is that of the document, and a save names it again.
#[test]
fn a_page_keeps_its_language() {
    let saved = |html: &str| export(&import_on(html, &|_| None, &SectionProps::default()).unwrap()).unwrap();
    let names = |html: &str, lang: &str| saved(html).contains(&format!("<html lang=\"{lang}\">"));
    assert!(names("<!doctype html>\n<!-- a page -->\n<HTML class=x LANG='es-CR'><p>Hola</p></html>", "es-CR"));
    assert!(names("<html xml:lang=fr><p>Bonjour</p></html>", "fr"));
    for none in ["<p lang=fr>Bonjour</p>", "<html lang=\"\"><p>a</p></html>", "<html lang='a\"b'><p>a</p></html>"] {
        assert!(names(none, "en-US") || names(none, "en"), "{}", saved(none));
    }
}

/// Code on a page has the font of code, as in a browser, unless the page gives it one.
#[test]
fn the_code_of_a_page_is_in_the_font_of_code() {
    let font = |style: &str, page: &str| {
        let html = format!("<html><head><style>{style}</style></head><body>{page}</body></html>");
        let doc = import_page(&html, &|_| None).unwrap();
        let of = |block: &Block| match block {
            Block::Para(para) if para.text.contains("code") => para.runs.first().map(|run| run.props.font.clone()),
            Block::Table(table) => table.rows[0].cells[0].blocks.iter().find_map(|block| match &**block {
                Block::Para(para) if para.text.contains("code") => para.runs.first().map(|run| run.props.font.clone()),
                _ => None,
            }),
            _ => None,
        };
        doc.body.iter().find_map(|block| of(block)).unwrap()
    };
    assert_eq!(font("", "<pre>code</pre>"), None);
    assert_eq!(font("body { font-family: Arial }", "<p>Text</p><pre>code</pre>"), None);
    assert_eq!(font("body { font-family: Arial } pre { font-family: Verdana }", "<p>Text</p><pre>code</pre>").as_deref(), Some("Verdana"));
    assert_eq!(font("", "<table><tr><td><pre>code</pre></td></tr></table>"), None);
}
