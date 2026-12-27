use wordcraft_doc::{Block as DocBlock, Blocks, CharProps, Document, Paragraph, Pos, para_block};

use super::*;
use crate::markdown::{loses_the_file, with_levels};
use crate::{export, import};

const FILE: &str = r#"---
title: Notes
tags: [a, b]
---

# Project ![badge](https://img.example/b.svg)
The first line, with a [link][ref], `code` and a ![photo](photos/a.jpg "The photo") of it.

<!-- a comment for the people who edit this

with an empty line -->

* one
* two **words** more
  - [ ] open task
  - [x] done task
* three

3) third
4) fourth

| Name | Count |
|:-----|------:|
| a    | 1     |
| b\|c | 2     |

```rust
fn main() {}

fn other() {}
```

A note.[^1] H~2~O, *slanted* and __strong__ words, ~~gone~~.

<details><summary>More</summary>

Hidden text.

</details>

Setext
------

Line one  
line two

***

[^1]: The note.

[ref]: https://example.org/page "Title"
"#;

/// `file` with a change made to the document that was read from it.
fn changed(file: &str, change: impl FnOnce(&mut Document)) -> String {
    let mut doc = import("md", file.as_bytes()).unwrap().unwrap();
    change(&mut doc);
    String::from_utf8(export("md", &doc).unwrap().unwrap()).unwrap()
}

fn paragraphs_of<'a>(blocks: &'a mut Blocks, all: &mut Vec<&'a mut Paragraph>) {
    for block in blocks.iter_mut() {
        match std::sync::Arc::make_mut(block) {
            DocBlock::Para(para) => all.push(para),
            DocBlock::Table(table) => table.rows.iter_mut().flat_map(|row| &mut row.cells).for_each(|cell| paragraphs_of(&mut cell.blocks, all)),
        }
    }
}

/// Types `text` after the first `letters` of a document, or takes the last of them away.
fn typed(file: &str, letters: &str, text: &str) -> String {
    changed(file, |doc| {
        let mut all = Vec::new();
        paragraphs_of(&mut doc.body, &mut all);
        let para = all.into_iter().find(|para| para.text.contains(letters)).unwrap_or_else(|| panic!("no «{letters}»"));
        let at = para.text.find(letters).unwrap();
        let end = at + letters.len();
        if text.is_empty() {
            return para.delete(end - 1, end).unwrap();
        }
        let look = para.props_at(end).clone();
        para.insert_text(end, text, &look).unwrap();
    })
}

fn block_of(doc: &Document, text: &str) -> usize {
    let says = |block: &DocBlock| matches!(block, DocBlock::Para(para) if para.text.contains(text));
    doc.body.iter().position(|block| says(block)).unwrap()
}

#[test]
fn a_file_that_was_not_edited_stays_as_it_is() {
    assert_eq!(changed(FILE, |_| {}), FILE);
}

/// Wherever a letter is typed, only that letter is new in the file.
#[test]
fn a_typed_letter_is_all_that_changes() {
    for (says, in_file) in [
        ("Project", None),
        ("first line", None),
        ("a link", Some("a [link")),
        ("code", None),
        ("of it.", None),
        ("on", Some("* on")),
        ("words", None),
        ("words mo", Some("words** mo")),
        ("open", None),
        ("done task", None),
        ("fourth", None),
        ("Name", None),
        ("b|", Some("b\\|")),
        ("fn main", None),
        ("A note.", None),
        ("H~2~O", None),
        ("slanted", None),
        ("strong", None),
        ("strong wo", Some("strong__ wo")),
        ("gone", None),
        ("Hidden", None),
        ("Setext", None),
        ("Line one", None),
        ("The note", None),
    ] {
        let in_file = in_file.unwrap_or(says);
        let now = typed(FILE, says, "Z");
        assert_eq!(now, FILE.replacen(in_file, &format!("{in_file}Z"), 1), "after «{says}»");
        // and one that is taken away is all that goes, with the sign that made it a letter
        let gone = in_file.strip_suffix("\\|").unwrap_or(&in_file[..in_file.len() - 1]);
        assert_eq!(typed(FILE, says, ""), FILE.replacen(in_file, gone, 1), "the last of «{says}»");
    }
    // What is typed after a picture goes behind it.
    let picture = "![photo](photos/a.jpg \"The photo\")";
    assert_eq!(typed(FILE, "a photo", "Z"), FILE.replacen(picture, &format!("{picture}Z"), 1));
    assert_eq!(typed(FILE, "a photo", ""), FILE.replacen("![photo]", "![phot]", 1));
    let alone = "![shot](one.png \"Shot\")";
    assert_eq!(typed(&format!("Text.\n\n{alone}\n"), "shot", " here"), format!("Text.\n\n{alone} here\n"));
    assert_eq!(typed(&format!("[{alone}](two.html)\n"), "sho", "r"), "[![short](one.png \"Shot\")](two.html)\n");
}

/// Signs that Markdown would read are written so that they are letters, and the others as they were typed.
#[test]
fn typed_signs_are_letters() {
    let line = |text: &str| typed("Say this.\n\nMore.\n", "Say", text);
    assert_eq!(line(" 2 * 3 [x] #1"), "Say 2 * 3 [x] #1 this.\n\nMore.\n");
    assert_eq!(line(" *so*"), "Say \\*so\\* this.\n\nMore.\n");
    assert_eq!(typed("| a |\n| - |\n| b |\n", "b", "|c"), "| a |\n| - |\n| b\\|c |\n");
}

/// A new item is marked as those of its list.
#[test]
fn a_new_item_goes_in_its_list() {
    let split = |file: &str, after: &str, text: &str| {
        changed(file, |doc| {
            let at = Pos::body(block_of(doc, after), after.len());
            let next = doc.split_paragraph(&at).unwrap();
            doc.insert_text(&next, text, &CharProps::default()).unwrap();
        })
    };
    let with = |line: &str, new: &str| FILE.replacen(line, &format!("{line}{new}"), 1);
    assert_eq!(split(FILE, "one", "new"), with("* one\n", "* new\n"));
    assert_eq!(split(FILE, "three", "new"), with("* three\n", "* new\n"));
    assert_eq!(split(FILE, "[ ] open task", "[ ] another"), with("  - [ ] open task\n", "  - [ ] another\n"));
    assert_eq!(split(FILE, "fourth", "fifth"), with("4) fourth\n", "5) fifth\n"));
    assert_eq!(split(FILE, "fn main() {}", "// more"), with("fn main() {}\n", "// more\n"));
    // and a paragraph after one that has an empty line after it
    assert_eq!(split(FILE, "Hidden text.", "More of it."), with("Hidden text.\n", "\nMore of it.\n"));
}

/// The numbers of a list go on counting, unless they do not count in the file.
#[test]
fn the_items_of_a_list_are_counted_as_the_file_counts_them() {
    let new = |file: &str, before: &str| {
        changed(file, |doc| {
            let at = block_of(doc, before);
            let mut item = doc.body[at].as_para().unwrap().clone();
            item.delete(0, item.text.len()).unwrap();
            item.insert_text(0, "new", &CharProps::default()).unwrap();
            doc.body.insert(at, para_block(item));
        })
    };
    let without = |file: &str, text: &str| changed(file, |doc| drop(doc.body.remove(block_of(doc, text))));
    let list = "1) one\n2) *two*\n   - [ ] in it\n3) three\n";
    assert_eq!(new(list, "two"), "1) one\n2) new\n3) *two*\n   - [ ] in it\n4) three\n");
    assert_eq!(new(list, "one"), "1) new\n2) one\n3) *two*\n   - [ ] in it\n4) three\n");
    assert_eq!(without(list, "one"), "1) *two*\n   - [ ] in it\n2) three\n");
    assert_eq!(new("1. one\n1. *two*\n1. three\n", "three"), "1. one\n1. *two*\n1. new\n1. three\n");
    assert_eq!(new("2. one\n5. *two*\n7. three\n", "three"), "2. one\n5. *two*\n6. new\n7. three\n");
}

/// Of two lists beside each other none goes into the other when all of both changes.
#[test]
fn lists_beside_each_other_stay_so() {
    let slanted = |file: &str| {
        changed(file, |doc| {
            let mut all = Vec::new();
            paragraphs_of(&mut doc.body, &mut all);
            all.into_iter().flat_map(|para| &mut para.runs).for_each(|run| run.props.italic = Some(true));
        })
    };
    assert_eq!(slanted("* one\n\n1) two\n\n<!-- why -->\n"), "* *one*\n\n1) *two*\n\n<!-- why -->\n");
    assert_eq!(slanted("- a\n  1. b\n  - c\n- d\n"), "- *a*\n  1. *b*\n  - *c*\n- *d*\n");
}

/// The rows of a table are looked at one by one: a picture in one stays when another one changes.
#[test]
fn a_row_that_changes_leaves_the_others() {
    let table = "Name | Picture\n:--- | ---:\nOne | ![shot](one.png)\nTwo  | [here][a]\n\n[a]: https://example.org/a_(b)\n";
    assert_eq!(typed(table, "Two", "Z"), table.replace("Two", "TwoZ"));
    assert_eq!(typed(table, "shot", "Z"), table.replace("(one.png)", "(one.png)Z"));
    let row = |change: fn(&mut Vec<wordcraft_doc::Row>)| {
        changed(table, |doc| {
            let DocBlock::Table(table) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!() };
            change(&mut table.rows);
        })
    };
    assert_eq!(row(|rows| drop(rows.remove(2))), table.replace("Two  | [here][a]\n", ""));
    assert_eq!(row(|rows| rows.insert(1, rows[2].clone())), table.replace("One |", "| Two | [here](<https://example.org/a_(b)>) |\nOne |"));
}

/// Code with the signs in it that end code gets longer ones around it, and keeps its language.
#[test]
fn code_that_would_end_early_gets_longer_signs() {
    assert_eq!(typed("~~~sh\necho\n~~~\n", "echo", "\nmore"), "~~~sh\necho\nmore\n~~~\n");
    let new = changed("  ```md\n  a\n  ```\n", |doc| {
        let mut line = doc.body[0].as_para().unwrap().clone();
        line.insert_text(1, "\u{60}\u{60}\u{60}", &CharProps::default()).unwrap();
        line.delete(0, 1).unwrap();
        doc.body.insert(1, para_block(line));
    });
    assert_eq!(new, "  ````md\n  a\n  ```\n  ````\n");
}

/// A large file takes a moment, whatever is changed in it.
#[test]
fn large_files_are_written_in_a_moment() {
    let items: String = (0..4_000).map(|at| format!("* item {at} [link{at}]\n")).collect();
    let links: String = (0..4_000).map(|at| format!("[link{at}]: https://example.org/{at}\n")).collect();
    let rows: String = (0..3_000).map(|at| format!("| {at} | cell {at} |\n")).collect();
    let paragraphs: String = (0..4_000).map(|at| format!("Paragraph {at} with a [link{at}].\n\n")).collect();
    let file = format!("{paragraphs}{items}\n| a | b |\n| - | - |\n{rows}\n{links}");
    let began = std::time::Instant::now();
    assert_eq!(typed(&file, "item 2000 ", "Z"), file.replace("item 2000 ", "item 2000 Z"));
    let one = began.elapsed();
    let all = changed(&file, |doc| {
        let mut all = Vec::new();
        paragraphs_of(&mut doc.body, &mut all);
        for para in all {
            para.insert_text(0, "Z", &CharProps::default()).unwrap();
        }
    });
    let every = began.elapsed() - one;
    println!("{one:?} for one letter, {every:?} for one in each");
    for kept in ["[link", "\nZParagraph ", "\n* Zitem ", " | Zcell "] {
        assert_eq!(all.matches(kept).count(), file.matches(&kept.replace('Z', "")).count(), "{kept}");
    }
    assert!(cfg!(coverage) || (one.as_secs() < 20 && every.as_secs() < 60), "{one:?} for one letter, {every:?} for one in each");
}

/// What goes takes nothing else with it, and what is new is written where it is.
#[test]
fn blocks_come_and_go() {
    let without = |text: &str| changed(FILE, |doc| drop(doc.body.remove(block_of(doc, text))));
    assert_eq!(without("one"), FILE.replace("* one\n", ""));
    assert_eq!(without("done task"), FILE.replace("  - [x] done task\n", ""));
    assert_eq!(without("Hidden text."), FILE.replace("Hidden text.\n\n", ""));
    assert_eq!(without("fn main"), FILE.replace("fn main() {}\n", ""));
    let new = |at: usize, text: &str| changed(FILE, |doc| doc.body.insert(at, para_block(Paragraph::with_text(text, CharProps::default()))));
    assert_eq!(new(0, "Before all."), FILE.replace("# Project", "Before all.\n\n# Project"));
    let last = import("md", FILE.as_bytes()).unwrap().unwrap().body.len();
    assert_eq!(new(last, "After all."), FILE.replace("[ref]:", "After all.\n\n[ref]:"));
    assert_eq!(
        changed(FILE, |doc| doc.body.clear()).lines().filter(|line| !line.is_empty()).count(),
        7,
        "what is before the text, the comment and the link"
    );
}

/// A look that a part got is written, and the parts beside it stay.
#[test]
fn a_part_that_cannot_be_followed_is_written_anew_alone() {
    let bold = changed(FILE, |doc| {
        let at = block_of(doc, "Hidden");
        doc.format_range(&Pos::body(at, 0), &Pos::body(at, 6), &|look| look.bold = Some(true)).unwrap();
    });
    assert_eq!(bold, FILE.replace("Hidden", "**Hidden**"));
    let heading = changed("One.\n\n* a\n* b\n", |doc| {
        let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!() };
        para.props.style = Some("Heading2".into());
    });
    assert_eq!(heading, "## One.\n\n* a\n* b\n");
}

/// `file` with a look given to these letters of the document or taken from them.
fn looks(file: &str, letters: &str, look: impl Fn(&mut CharProps)) -> String {
    changed(file, |doc| {
        let at = block_of(doc, letters);
        let from = doc.body[at].as_para().unwrap().text.find(letters).unwrap();
        doc.format_range(&Pos::body(at, from), &Pos::body(at, from + letters.len()), &look).unwrap();
    })
}

/// Only the signs of a look come and go: the pictures, the comments, the tags and the lines of its paragraph stay.
#[test]
fn a_look_changes_nothing_else_of_its_paragraph() {
    let file = "Start <!-- why --> of a ![shot](one.png \"Shot\") with <kbd>K</kbd>,\na [link][ref] and **strong *slanted* words**\nto the end.\n\n[ref]: a.html\n";
    let bold = |letters: &str| looks(file, letters, |look| look.bold = Some(true));
    let plain = |letters: &str| looks(file, letters, |look| look.bold = None);
    assert_eq!(bold("Start"), file.replace("Start", "**Start**"));
    assert_eq!(bold("shot"), file.replace("![shot](one.png \"Shot\")", "**![shot](one.png \"Shot\")**"));
    assert_eq!(bold("a link"), file.replace("a [link][ref]", "**a [link][ref]**"));
    assert_eq!(bold(" and "), file.replace("and **strong", "**and strong"));
    assert_eq!(plain("strong slanted words"), file.replace("**", ""));
    assert_eq!(plain("words"), file.replace(" words**", "** words"));
    assert_eq!(looks(file, "strong", |look| look.italic = Some(true)), file.replace("strong *slanted*", "*strong* *slanted*"));
    assert_eq!(looks(file, "end", |look| look.strike = Some(true)), file.replace("end", "~~end~~"));
    // all of it, also in a list
    let all = |file: &str| {
        changed(file, |doc| {
            let mut all = Vec::new();
            paragraphs_of(&mut doc.body, &mut all);
            all.into_iter().flat_map(|para| &mut para.runs).for_each(|run| run.props.italic = Some(true));
        })
    };
    assert_eq!(all("One ![a](b.png)\ntwo <!-- c -->\nthree\n"), "*One ![a](b.png)\ntwo <!-- c -->\nthree*\n");
    assert_eq!(all("-   One <!-- c -->\n    more\n-   two\n"), "-   *One <!-- c -->\n    more*\n-   *two*\n");
    // and letters typed at the same time
    let both = changed(file, |doc| {
        doc.insert_text(&Pos::body(0, 0), "New ", &CharProps::default()).unwrap();
        let at = doc.body[0].as_para().unwrap().text.find("end").unwrap();
        doc.format_range(&Pos::body(0, at), &Pos::body(0, at + 3), &|look| look.bold = Some(true)).unwrap();
        doc.format_range(&Pos::body(0, 0), &Pos::body(0, 3), &|look| look.italic = Some(true)).unwrap();
    });
    assert_eq!(both, format!("*New* {}", file.replace("end", "**end**")));
}

/// A paragraph that becomes another kind of one keeps what it says.
#[test]
fn a_paragraph_of_another_kind_keeps_its_text() {
    let styled = |file: &str, style: &str| {
        changed(file, |doc| {
            let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!() };
            para.props.style = Some(style.into());
        })
    };
    assert_eq!(styled("A ![shot](one.png)\nand <!-- c --> more.\n", "Heading2"), "## A ![shot](one.png) and <!-- c --> more.\n");
    assert_eq!(styled("A [link][a]\n======\n\n[a]: b.html\n", "Heading2"), "## A [link][a]\n\n[a]: b.html\n");
    assert_eq!(styled("# A ![shot](one.png)\n", "Normal"), "A ![shot](one.png)\n");
    // the comment before some code is not part of it
    assert_eq!(styled("<!-- note -->\n\n    code one\n\nAfter\n", "Heading2"), "<!-- note -->\n\n## code one\n\nAfter\n");
}

/// What a file says of itself before its text is not in the document and stays, whatever happens to the text.
#[test]
fn what_is_before_the_text_stays() {
    let yaml = "---\ntitle: Notes\ntags:\n  - a\n\n# why\ndate: 2026-01-02\n---\n";
    let toml = "+++\ntitle = \"Notes\"\n[more]\n+++\n\n";
    for front in [yaml, toml, "---\nkey:\n...\n", "\u{FEFF}---\r\nkey: 1\r\n---\r\n\r\n"] {
        let end = if front.contains('\r') { "\r\n" } else { "\n" };
        let file = format!("{front}One.{end}{end}Two.{end}");
        let doc = import("md", file.as_bytes()).unwrap().unwrap();
        assert_eq!(doc.body.len(), 2, "{front:?}");
        assert_eq!(changed(&file, |_| {}), file);
        assert_eq!(typed(&file, "One", "Z"), file.replace("One", "OneZ"));
        let new = changed(&file, |doc| drop(doc.split_paragraph(&Pos::body(0, 0)).unwrap()));
        assert!(new.starts_with(front) && new.contains("One."), "{new:?}");
        assert!(changed(&file, |doc| doc.body.clear()).starts_with(front.trim_end()), "{front:?}");
        assert!(changed(&file, |doc| doc.body = import("txt", b"1. a").unwrap().unwrap().body).starts_with(front), "{front:?}");
    }
    let (_, lines) = crate::markdown::import_on_with_lines(&format!("{yaml}title: Notes\n"), &Document::new().last_section).unwrap();
    assert_eq!(lines, [yaml.lines().count()]);
    // a line and a heading are none, also when they come to the start of the text
    for text in ["---\n\nkey: 1\n\n---\n", "---\nJust words\n---\n", "---\nkey: 1\n", "Text.\n\n---\nkey: 1\n---\n"] {
        assert_eq!(crate::markdown::front(text).0, "", "{text}");
    }
    let now = changed("Text.\n\n---\nkey: 1\n---\n\nMore.\n", |doc| drop(doc.body.remove(0)));
    assert_eq!(import("md", now.as_bytes()).unwrap().unwrap().body.len(), 3, "{now}");
}

/// The bytes of the file stay too: its encoding, the ends of its lines, and those of a line that has another.
#[test]
fn a_file_keeps_its_letters_and_line_ends() {
    let mut doc = import("md", b"# T\xEDtulo\r\n\r\n* uno\r\n* dos\n* tres\r\n").unwrap().unwrap();
    let at = block_of(&doc, "tres");
    doc.insert_text(&Pos::body(at, 4), "X", &CharProps::default()).unwrap();
    let now = export("md", &doc).unwrap().unwrap();
    assert_eq!(now, b"# T\xEDtulo\r\n\r\n* uno\r\n* dos\n* tresX\r\n", "{}", String::from_utf8_lossy(&now));
}

/// Whatever was changed, a reader finds the text that the document has.
#[test]
fn the_file_says_what_the_document_says() {
    let mut seed = 11_u32;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    for round in 0..400 {
        let mut doc = import("md", FILE.as_bytes()).unwrap().unwrap();
        for _ in 0..1 + next(3) {
            let at = next(doc.body.len());
            match next(4) {
                0 => drop(doc.body.remove(at)),
                1 => doc.body.insert(at, para_block(Paragraph::with_text("- *new* [ ] #", CharProps::default()))),
                2 => {
                    let block = doc.body.remove(at);
                    let to = next(doc.body.len() + 1);
                    doc.body.insert(to, block);
                }
                _ => {
                    if let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[at]) {
                        para.insert_text(0, ["1. ", "Z", "`"][next(3)], &CharProps::default()).unwrap();
                    }
                }
            }
            doc.ensure_nonempty();
        }
        let now = String::from_utf8(export("md", &doc).unwrap().unwrap()).unwrap();
        let read = import("md", now.as_bytes()).unwrap().unwrap();
        assert_eq!(blocks(&crate::markdown::export(&read).unwrap()), blocks(&crate::markdown::export(&doc).unwrap()), "round {round}:\n{now}");
    }
}

/// The numbers of a list stay as they are written, also those with zeros before them.
#[test]
fn numbers_keep_their_digits() {
    for file in
        ["1. a\n02. b\n03. c\n\nother\n", "0. a\n1. b\n2. c\n", "0012. a\n0013. b\n0014. c\n", "007) a\n008) b\n009) c\n010) d\n", "9. a\n10. b\n"]
    {
        for letter in ["a", "b"] {
            assert_eq!(looks(file, letter, |look| look.bold = Some(true)), file.replacen(letter, &format!("**{letter}**"), 1));
        }
    }
    let longer = changed("08. a\n09. b\n", |doc| {
        doc.insert_text(&Pos::body(1, 1), " and", &CharProps::default()).unwrap();
        doc.split_paragraph(&Pos::body(1, 1)).unwrap();
    });
    assert_eq!(longer, "08. a\n09. b\n10. and\n");
}

/// A line in some text that looks like one which says where a link leads is a part of the text.
#[test]
fn a_line_like_a_link_in_some_text_stays() {
    let file = "Para one.\n[a]: http://x.example\nPara two.\n\n[b]: http://y.example\n[c]: http://z.example\n\nTo [b] and [c].\n";
    assert_eq!(looks(file, "two", |look| look.bold = Some(true)), file.replace("two", "**two**"));
    assert_eq!(looks(file, "and", |look| look.bold = Some(true)), file.replace("and", "**and**"));
}

/// The place of a change is found in a long paragraph of the same words too.
#[test]
fn a_long_paragraph_of_the_same_words_is_followed() {
    let file = format!("<!-- why -->\n\n*So*, {}the end.\n", "word ".repeat(4000));
    for at in [4, 10004, 19999] {
        let bold = changed(&file, |doc| doc.format_range(&Pos::body(0, at), &Pos::body(0, at + 4), &|look| look.bold = Some(true)).unwrap());
        let from = at + "<!-- why -->\n\n**".len();
        assert_eq!(bold, [&file[..from], "**", &file[from..from + 4], "**", &file[from + 4..]].concat());
    }
}

/// Code keeps its signs also beside something else in one part of the file, and what is around such a part stays.
#[test]
fn code_in_a_quote_and_beside_a_list_stays() {
    let typed = |file: &str, letters: &str| {
        changed(file, |doc| {
            let at = block_of(doc, letters);
            let from = doc.body[at].as_para().unwrap().text.find(letters).unwrap();
            doc.insert_text(&Pos::body(at, from + letters.len()), "Z", &CharProps::default()).unwrap();
        })
    };
    for (file, letters) in [
        ("> Said:\n>\n> ```sh\n> one\n> two\n> ```\n\nAfter.\n", "two"),
        ("> Said:\n>\n> ```sh\n> one\n> two\n> ```\n\n~~~\nmore\n  of it\n~~~\n- [x] a task\n", "of it"),
        ("~~~\none\n  two\n~~~\n- [x] a task\n- another\n", "one"),
        ("<!-- why -->\n\n    one\n    two\n\n    three\n\nAfter.\n", "After."),
        ("<!-- why -->\n\n    one\n    two\n\n    three\n\nAfter.\n", "three"),
        ("1. one\n   - two\n     more\n\n   further\n   text\n", "text"),
        ("1) one\n2) two\n\n<!-- why -->\n\n3. three\n1. four\n5. five\n", "five"),
    ] {
        assert_eq!(typed(file, letters), file.replacen(letters, &format!("{letters}Z"), 1));
    }
}

/// A part of the file that is two now, one of them something else, keeps what is in each of them, and the document says
/// whether something was lost.
#[test]
fn a_part_that_is_two_now_keeps_both() {
    let styled = |file: &str, letters: &str, style: Option<&str>| {
        let mut doc = import("md", file.as_bytes()).unwrap().unwrap();
        let at = block_of(&doc, letters);
        let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[at]) else { panic!() };
        para.props.style = style.map(str::to_string);
        para.props.numbering = None;
        (String::from_utf8(export("md", &doc).unwrap().unwrap()).unwrap(), !crate::markdown::loses_the_file(&doc))
    };
    for (file, letters, style, says, keeps) in [
        // the list goes on with its signs, its picture and its link
        (
            "* one\n* two\n* ![shot](a.png) and [b][b]\n\n[b]: c.html\n",
            "one",
            Some("Heading2"),
            "## one\n\n* two\n* ![shot](a.png) and [b][b]\n\n[b]: c.html\n",
            true,
        ),
        // code that is beside some other one, and cannot be told by its indent any more
        ("![shot](a.png)\n\n~~~sh\none\n~~~\n\n    two\n    \n", "two", Some("Code"), "![shot](a.png)\n\n~~~sh\none\n~~~\n\n    two\n    \n", true),
        // the code keeps its language
        ("```sh\none\ntwo\nthree\n```\n", "three", None, "```sh\none\ntwo\n```\n\nthree\n", true),
    ] {
        assert_eq!(styled(file, letters, style), (says.to_string(), keeps), "{file}");
    }
}

/// Code beside some other code is written by itself, and all else stays.
#[test]
fn code_beside_code_is_written_by_itself() {
    let file = "![shot](a.png)\n\n~~~sh\none\n~~~\n\n    two\n    three\n\nAfter <!-- c -->.\n";
    let empty = changed(file, |doc| {
        let at = block_of(doc, "three");
        doc.delete_range(&Pos::body(at, 0), &Pos::body(at, 5)).unwrap();
    });
    assert_eq!(empty, "![shot](a.png)\n\n~~~sh\none\n~~~\n\n```\ntwo\n\n```\n\nAfter <!-- c -->.\n");
}

/// An empty item under another one is an item when the file is read again, and code is no part of a list that comes before it.
#[test]
fn an_empty_item_and_code_after_a_list_stay_what_they_are() {
    let list = "* one ![shot](a.png)\n    * two\n* three\n\nText.\n\n1. more\n   1. four\n\n[a]: b.html\n";
    let emptied = changed(list, |doc| {
        for letters in ["two", "four"] {
            let at = block_of(doc, letters);
            doc.delete_range(&Pos::body(at, 0), &Pos::body(at, letters.len())).unwrap();
        }
    });
    assert_eq!(emptied, "* one ![shot](a.png)\n\n    *\n* three\n\nText.\n\n1. more\n\n   1.\n\n[a]: b.html\n");
    let file = "- one <!-- c -->\n\nText.\n\n    two\n    three\n";
    let joined = changed(file, |doc| drop(doc.body.remove(1)));
    assert_eq!(joined, "- one <!-- c -->\n\n```\ntwo\nthree\n```\n");
    let apart = "- one\n\n<!-- c -->\n\n    two\n    three\n";
    assert_eq!(typed(apart, "one", "Z"), apart.replace("one", "oneZ"));
}

/// What is typed over all the text of a cell or an item takes nothing else away, and an item that is parted leaves no half
/// of the code in it behind.
#[test]
fn what_is_typed_over_takes_only_the_letters() {
    let over = |file: &str, letters: &str, with: &str| {
        changed(file, |doc| {
            let mut all = Vec::new();
            paragraphs_of(&mut doc.body, &mut all);
            for para in all {
                if let Some(at) = para.text.find(letters) {
                    let look = para.props_at(at + letters.len()).clone();
                    para.delete(at, at + letters.len()).unwrap();
                    para.insert_text(at, with, &look).unwrap();
                }
            }
        })
    };
    let table = "| a | b |\n|---|---|\n| Pear | 3 |\n| **x** | `y` |\n";
    assert_eq!(over(table, "Pear", "Plum"), table.replace("Pear", "Plum"));
    assert_eq!(over(table, "3", "4"), table.replace('3', "4"));
    let item = "- item:\n\n  ```rust\n  x = 1\n  ```\n\n- tail\n";
    let parted = changed(item, |doc| {
        doc.split_paragraph(&Pos::body(0, 5)).unwrap();
    });
    assert_eq!(parted.matches("```").count() % 2, 0, "{parted}");
    assert_eq!(import("md", parted.as_bytes()).unwrap().unwrap().body.len(), 3, "{parted}");
}

/// A word that is typed after one in bold and looks like this goes in with its space, and one that is taken out goes with it.
#[test]
fn a_word_typed_after_a_bold_one_is_between_its_signs() {
    for (file, at, with, says) in [
        ("_so p1_ and ~~gone~~ ![a](b.png)\n", 5, " more", "_so p1 more_ and ~~gone~~ ![a](b.png)\n"),
        ("Some **bold** and ![a](b.png)\n", 9, " more", "Some **bold more** and ![a](b.png)\n"),
        ("Some **bold** and ![a](b.png)\n", 13, " more", "Some **bold** and more ![a](b.png)\n"),
    ] {
        let typed = changed(file, |doc| {
            let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!() };
            let look = para.props_at(at).clone();
            para.insert_text(at, with, &look).unwrap();
        });
        assert_eq!(typed, says);
    }
    let gone = changed("Some **bold more** and ![a](b.png)\n", |doc| {
        doc.delete_range(&Pos::body(0, 9), &Pos::body(0, 14)).unwrap();
    });
    assert_eq!(gone, "Some **bold** and ![a](b.png)\n");
}

/// The document read from a file, with `change` made to the paragraph with this number, and whether the text it is saved
/// as lacks something of the file.
fn edited(file: &str, at: usize, change: impl FnOnce(&mut Paragraph)) -> (String, bool) {
    let mut lost = false;
    let text = changed(file, |doc| {
        let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[at]) else { panic!() };
        change(para);
        lost = loses_the_file(doc);
    });
    (text, lost)
}

fn no_item(para: &mut Paragraph) {
    para.props.numbering = None;
}

/// An item that is a paragraph now keeps its picture, and so does what is beside it in its list or its quote.
#[test]
fn an_item_that_is_a_paragraph_now_keeps_what_it_says() {
    for (file, at, says) in [
        ("+ one\n+ two ![a](b.png)\n+ last\n", 1, "+ one\n\ntwo ![a](b.png)\n\n+ last\n"),
        ("+ one\n+ two ![a](b.png)\n  + three\n+ last\n", 1, "+ one\n\ntwo ![a](b.png)\n\n+ three\n+ last\n"),
        ("> text\n>\n> - one\n> - two\n>\n> ```rust\n> code\n> ```\n", 1, "> text\n>\n> one\n>\n> - two\n>\n> ```rust\n> code\n> ```\n"),
    ] {
        assert_eq!(edited(file, at, no_item), (says.to_string(), false));
    }
}

/// Of two that were beside each other the one that is left keeps its own lines, also when it changed too.
#[test]
fn a_block_after_one_that_was_taken_out_keeps_its_lines() {
    let gone = |file: &str| {
        let mut lost = false;
        let text = changed(file, |doc| {
            doc.body.remove(1);
            let DocBlock::Para(para) = std::sync::Arc::make_mut(&mut doc.body[1]) else { panic!() };
            para.insert_text(0, "New ", &Default::default()).unwrap();
            lost = loses_the_file(doc);
        });
        (text, lost)
    };
    assert_eq!(gone("a\n\nsome words\n\nother ![a](b.png)\n"), ("a\n\nNew other ![a](b.png)\n".into(), false));
    assert_eq!(gone("* a\n* some words\n  * other ![a](b.png)\n"), ("* a\n  * New other ![a](b.png)\n".into(), false));
}

/// What only the file says is lost with a word that nobody took out, and not with the paragraph that it was in.
#[test]
fn what_went_with_its_paragraph_is_not_lost() {
    let file = "one ![a picture](b.png) two\n\n<!-- a note -->\n\n- three ![c](d.png)\n- four\n";
    let mut doc = import("md", file.as_bytes()).unwrap().unwrap();
    doc.body.remove(0);
    assert!(!loses_the_file(&doc));
    let (text, lost) = edited(file, 0, |para| {
        let at = para.text.find("a picture").unwrap();
        para.delete(at, at + "a picture".len()).unwrap();
    });
    assert_eq!((text.contains("b.png"), lost), (false, false));
    // a comment is, for nobody saw that it was there
    let mut doc = import("md", b"some <!-- why --> words\n\n- one\n").unwrap().unwrap();
    doc.body.remove(0);
    assert!(loses_the_file(&doc));
}

/// An item of a deeper level that is not in another one is an item, and not some code.
#[test]
fn an_item_without_the_one_above_it_is_an_item() {
    let written = with_levels("text\n\n    - one\n        - two\\\n          more\n    - three\n\n- a\n        - b\n    - c\n");
    assert_eq!(written, "text\n\n- one\n    - two\\\n      more\n- three\n\n- a\n    - b\n    - c\n");
    for same in
        ["- a\n    - b\n\n      more\n        1. c\n\n          more\n    - d\n\n```\n    - code\n```\n", "> - a\n>     - b\n\n10. a\n    - b\n"]
    {
        assert_eq!(with_levels(same), same);
    }
    assert_eq!(with_levels("> text\n\n>     - a\n>     - b\n\n    - c\n"), "> text\n\n> - a\n> - b\n\n- c\n");
}

/// A line that ends in the middle of a paragraph is typed as one.
#[test]
fn a_line_break_is_typed_beside_a_picture() {
    let (text, lost) = edited("one two ![a](b.png)\n", 0, |para| {
        para.insert_text(3, "\n", &Default::default()).unwrap();
    });
    assert_eq!((text.as_str(), lost), ("one\\\ntwo ![a](b.png)\n", false));
}

/// A list with code, further paragraphs and a deeper list in its items keeps these when an item or a paragraph of it
/// comes or goes.
#[test]
fn a_list_keeps_what_is_in_its_other_items() {
    let file = "1. first ![a](b.png)\n\n   More text here.\n\n3. Run this:\n\n       npm start\n\n4. Done.\n";
    let parted = |at: usize, letters: usize| {
        changed(file, |doc| {
            doc.split_paragraph(&Pos::body(at, letters)).unwrap();
        })
    };
    assert_eq!(parted(1, 9), file.replace("text here", "text\n\n   here"));
    assert_eq!(parted(0, 5), file.replace("first !", "first\n1. !"));
    // an item goes, and what was in it is in the one before then: it is as far in as the others there
    let file = "- a\n    - b\n        - c\n    - d\n- e\n    - f\n\n        ```sh\n        run\n        ```\n- g\n";
    let gone = changed(file, |doc| {
        doc.body.remove(1);
    });
    assert_eq!(gone, file.replace("    - b\n        - c\n", "    - c\n"));
}

/// What goes on with an item after a tab is of its list.
#[test]
fn a_paragraph_after_a_tab_is_in_its_list() {
    let file = "Text.\n\n1. one\n2. two\n\n\tmore\n\n> a\n> b\n\nEnd";
    assert_eq!(typed(file, "Text", "s"), file.replace("Text", "Texts"));
}

/// A tag that is typed is some letters, as this reader shows it, and one that was there stays a tag.
#[test]
fn a_typed_tag_is_letters() {
    let file = "Say this.\n\nMore <b>text</b>.\n";
    assert_eq!(typed(file, "Say", " <name>"), file.replace("Say", "Say \\<name\\>"));
    assert_eq!(typed(file, "text", " here"), file.replace("text", "text here"));
}

/// What is typed is no sign that a task or a footnote was lost.
#[test]
fn typed_brackets_are_not_lost_tasks() {
    let (_, lost) = edited("Text.\n\n- [x] done\n", 0, |para| {
        para.insert_text(0, "[x](y)", &Default::default()).unwrap();
    });
    assert!(!lost);
}

/// Spaces before the text of an item are not written: with them its other paragraphs would not be in it.
#[test]
fn an_item_starts_with_its_text() {
    assert_eq!(with_levels("1.   a\n\n   b\n-      c\n- \n"), "1. a\n\n   b\n- c\n- \n");
}

/// The lines of a list, of headings right above their text and of a table are found in one reading, however many there are,
/// and what is written on a line with something else stays there.
#[test]
fn every_block_has_its_lines() {
    let typed_in = |file: &str| assert_eq!(typed(file, "word 7", "s"), file.replacen("word 7", "word 7s", 1), "{}", &file[..file.len().min(80)]);
    let many = |one: &str| (0..3_000).map(|at| one.replace('N', &at.to_string())).collect::<String>();
    typed_in(&many("- word N\n  2026. more of it\n"));
    typed_in(&many("# word N\ntext N\n"));
    typed_in(&many("word N\n====\n```sh\n- run N\n\n  more\n```\n"));
    typed_in(&["| a | b |\n|--|--|\n", &many("|   word N | |\n")].concat());
    // a rule that is read as empty items, some code without lines, and a comment before a list
    typed_in("- word 6\n- - -\n- word 7\n");
    typed_in("1. one\n\n   ```\n   ```\n2. word 7\n\n   > a\n   >\n   > b\n");
    typed_in("<!-- why -->\n- one\n- word 7\n");
}

/// An empty item that comes first under another one is an item, with the sign of the others there.
#[test]
fn an_empty_item_is_as_far_in_as_the_others() {
    let file = "+ a\n+ b\n    + nested word\n\nSee [t][r].\n\n[r]: b.html\n";
    let parted = changed(file, |doc| drop(doc.split_paragraph(&Pos::body(2, 0)).unwrap()));
    assert_eq!(parted, file.replace("    + nested", "\n    +\n    + nested"));
}

/// Another paragraph of an item after a deeper one, code in an item that has no end, and an item that is of a lesser level
/// now leave the rest of their list as it was.
#[test]
fn a_list_stays_beside_what_changed_in_it() {
    let below = "- item\n  - sub\n    - deep\n\n    more word\n\n[^n]: note\n";
    assert_eq!(typed(below, "word", "s"), below.replace("word", "words"));
    let open = "- a\n  ```\n  code\n- b\n";
    assert_eq!(typed(open, "b", "c"), open.replace("- b", "- bc"));
    let deep = "1. a\n    1. b\n        - c\n        - d\n    2. e\n2. f\n\n    ```sh\n    run\n    ```\n";
    let gone = changed(deep, |doc| drop(doc.body.remove(1)));
    assert_eq!(gone, "1. a\n    - c\n    - d\n    1. e\n2. f\n\n    ```sh\n    run\n    ```\n");
}

/// The document has the code of an item as lines of its text: that they are code is lost with the item, but not when the
/// person takes them out.
#[test]
fn code_in_an_item_is_lost_with_the_item() {
    let file = "- first\n\n  ```\n  code\n  ```\n- second\n";
    let (text, lost) = edited(file, 0, no_item);
    assert_eq!((text.as_str(), lost), ("first\\\ncode\n\n- second\n", true));
    let (text, lost) = edited(file, 0, |para| para.delete(5, 10).unwrap());
    assert_eq!((text.as_str(), lost), ("- first\n- second\n", false));
    assert!(!edited(file, 1, no_item).1);
}
