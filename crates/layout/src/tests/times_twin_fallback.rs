//! A character Times New Roman's metric twin lacks ("‒", "₽" in Liberation Serif) is drawn from
//! a fallback face, keeping the twin's line height when Times New Roman covers it, while
//! characters Times New Roman lacks too (such as "☐") and real Times New Roman keep the fallback
//! face's height.

use crate::fields::FieldCtx;
use crate::para::{Grid, ParaEnv, layout_para_in};
use crate::{Document, LayoutCache, LayoutOptions, NumeralMode, Placed, layout};

/// Inter under the family name "Tinos" (a metric twin of Times New Roman), from the bundled font
/// so the test needs no installed font, with "₽" (U+20BD) and "‒" (U+2012) unmapped to match a
/// real twin's gaps alongside "Ϸ" (U+03F7) and "☐" (U+2610). Source Sans 3 (the fallback) covers
/// all of them and has a taller line (1.326 em against Inter's 1.21 em).
///
/// Installed into a private [`wordcraft_fonts::FontDb`] rather than `FontDb::global()` so other
/// tests resolving Times New Roman keep the bundled Source Serif 4.
fn fake_tinos(db: &wordcraft_fonts::FontDb) -> &'static str {
    const FAMILY: &str = "Tinos";
    let inter = wordcraft_fonts::word::resolve_in(db, "Inter", false, false).face;
    assert!(!inter.covers('☐'));
    assert!(!inter.covers('Ϸ'));
    let mut data = inter.data().to_vec();
    let u16_at = |d: &[u8], o: usize| u16::from_be_bytes([d[o], d[o + 1]]) as usize;
    let u32_at = |d: &[u8], o: usize| u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
    let table = |d: &[u8], tag: &[u8; 4]| {
        (0..u16_at(d, 4)).map(|i| 12 + 16 * i).find(|&r| &d[r..r + 4] == tag).map(|r| (u32_at(d, r + 8), u32_at(d, r + 12))).unwrap()
    };
    let (name, len) = table(&data, b"name");
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    for (from, to) in [(wide("Inter"), wide(FAMILY)), (b"Inter".to_vec(), FAMILY.as_bytes().to_vec())] {
        for i in name..name + len - from.len() {
            if data[i..i + from.len()] == from[..] {
                data[i..i + from.len()].copy_from_slice(&to);
            }
        }
    }
    // Unmap U+1DCD (combining double circumflex), U+2012 ('‒') and U+20BD ('₽') in cmap format 4 and format 12 subtables.
    let (cmap, _) = table(&data, b"cmap");
    let num_sub = u16_at(&data, cmap + 2);
    for s in 0..num_sub {
        let t = cmap + u32_at(&data, cmap + 4 + 8 * s + 4);
        match u16_at(&data, t) {
            4 => {
                let seg_count = u16_at(&data, t + 6) / 2;
                let end_base = t + 14;
                let start_base = end_base + 2 * seg_count + 2;
                let range_base = start_base + 4 * seg_count;
                for i in 0..seg_count {
                    let s_cp = u16_at(&data, start_base + 2 * i);
                    let e_cp = u16_at(&data, end_base + 2 * i);
                    let r_off_pos = range_base + 2 * i;
                    let r_off = u16_at(&data, r_off_pos);
                    if r_off != 0 {
                        for target in [0x1DCDusize, 0x2012, 0x20BD] {
                            if (s_cp..=e_cp).contains(&target) {
                                let gid_pos = r_off_pos + r_off + 2 * (target - s_cp);
                                data[gid_pos..gid_pos + 2].copy_from_slice(&[0, 0]);
                            }
                        }
                    }
                }
            }
            12 => {
                let mut n = u32_at(&data, t + 12);
                let mut g = 0;
                while g < n {
                    let g_off = t + 16 + 12 * g;
                    let s_cp = u32_at(&data, g_off);
                    let e_cp = u32_at(&data, g_off + 4);
                    if s_cp == e_cp && (s_cp == 0x2012 || s_cp == 0x20BD) {
                        let tail = t + 16 + 12 * n;
                        data.copy_within(g_off + 12..tail, g_off);
                        n -= 1;
                    } else if (s_cp..=e_cp).contains(&0x1DCD) {
                        data[g_off + 4..g_off + 8].copy_from_slice(&0x1DCCu32.to_be_bytes());
                        g += 1;
                    } else {
                        g += 1;
                    }
                }
                data[t + 12..t + 16].copy_from_slice(&(n as u32).to_be_bytes());
            }
            _ => {}
        }
    }
    db.add_font(data);
    FAMILY
}

fn test_env<'a>(doc: &'a Document, fields: &'a FieldCtx) -> ParaEnv<'a> {
    ParaEnv {
        doc,
        width: 468.0,
        label: None,
        fields,
        show_hidden: false,
        field_codes: false,
        hide_deleted: Default::default(),
        table: None,
        proofing: None,
        typing_word: None,
        numeral: NumeralMode::default(),
        exclusions: &[],
        space_before: 0.0,
        eq_number: 0,
        read_line_spacing: None,
        grid: Grid::default(),
        fit_objects: false,
        fitted: &[],
        joined: false,
    }
}

fn para_layout(db: &wordcraft_fonts::FontDb, text: &str, font: &str) -> std::sync::Arc<crate::para::ParaLayout> {
    let chr = wordcraft_doc::CharProps { font: Some(font.into()), size: Some(14.0), ..Default::default() };
    let p = wordcraft_doc::Paragraph::with_text(text, chr);
    let mut doc = Document::new();
    doc.body = vec![wordcraft_doc::para_block(p.clone())];
    let fields = FieldCtx::default();
    let env = test_env(&doc, &fields);
    std::sync::Arc::new(layout_para_in(&p, &env, db))
}

fn line_heights(db: &wordcraft_fonts::FontDb, text: &str, font: &str) -> Vec<f32> {
    para_layout(db, text, font).lines.iter().map(|l| l.height).collect()
}

fn line_height(db: &wordcraft_fonts::FontDb, text: &str, font: &str) -> f32 {
    line_heights(db, text, font)[0]
}

fn field_line_height(db: &wordcraft_fonts::FontDb, result: &str, font: &str) -> f32 {
    let chr = wordcraft_doc::CharProps { font: Some(font.into()), size: Some(14.0), ..Default::default() };
    let mut para = wordcraft_doc::Paragraph::default();
    let obj = wordcraft_doc::para::InlineObject::Field {
        instr: "MERGEFIELD v".into(),
        result: result.into(),
        locked: false,
        dirty: false,
        code: false,
        form: String::new(),
    };
    para.insert_object(0, obj, &chr).unwrap();
    let mut doc = Document::new();
    doc.body = vec![wordcraft_doc::para_block(para.clone())];
    let fields = FieldCtx::default();
    let env = test_env(&doc, &fields);
    layout_para_in(&para, &env, db).lines[0].height
}

#[test]
fn a_twin_fallback_keeps_the_twins_line_height() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    let tinos = fake_tinos(&db);
    let face = wordcraft_fonts::word::resolve_in(&db, tinos, false, false).face;
    assert_eq!(face.family, tinos, "the test font is installed under its own name");
    assert_eq!(
        wordcraft_fonts::word::resolve_in(&db, "Times New Roman", false, false).face.family,
        tinos,
        "Times New Roman resolves to its twin in the private database"
    );
    assert!(!wordcraft_fonts::FontDb::global().has_family(tinos), "the shared font database must not gain the test's Tinos clone");
    assert!(!face.covers('₽') && !face.covers('‒') && !face.covers('Ϸ') && !face.covers('☐') && !face.covers('\u{1DCD}') && !face.covers('\u{0305}'));

    let plain = line_height(&db, "Aa", tinos);
    // Characters Times New Roman covers keep the twin's line height.
    for ch in ['₽', '‒', 'Ϸ'] {
        let h = line_height(&db, &format!("A{ch}a"), tinos);
        assert!((h - plain).abs() < 0.01, "a line with Times-covered '{ch}' is {h} pt, without it {plain} pt");
    }

    // Characters Times New Roman also lacks (such as Misc Symbols ☐) take the fallback face's height.
    let boxed = line_height(&db, "A☐a", tinos);
    assert!(boxed > plain + 1.0, "a line with uncovered '☐' is {boxed} pt, expected taller than {plain} pt");
    assert!((line_height(&db, "A☐a", "Times New Roman") - boxed).abs() < 0.01);

    // A covered fallback and an uncovered fallback sharing the same fallback face do not merge or
    // share a cached StyleRun across lines in either order.
    let forward = line_heights(&db, "A₽\nA☐\nA₽", tinos);
    assert!((forward[0] - plain).abs() < 0.01);
    assert!(forward[1] > plain + 1.0);
    assert!((forward[2] - plain).abs() < 0.01);

    let reverse = line_heights(&db, "A☐\nA₽", tinos);
    assert!(reverse[0] > plain + 1.0);
    assert!((reverse[1] - plain).abs() < 0.01);

    // Adjacent in one line: the uncovered character still raises the line.
    assert!(line_height(&db, "A₽☐a", tinos) > plain + 1.0);

    // A covered fallback base carrying a covered combining mark stays at twin height; with an
    // uncovered combining mark in the same fallback face, the whole cluster stays together for
    // shaping and takes the fallback face's height.
    let covered_cluster = para_layout(&db, "AϷ\u{0305}a", tinos);
    assert!((covered_cluster.lines[0].height - plain).abs() < 0.01, "covered base+mark keeps twin height");
    let mixed_cluster = para_layout(&db, "AϷ\u{1DCD}a", tinos);
    assert!(mixed_cluster.lines[0].height > plain + 1.0, "covered base + uncovered mark takes fallback height");
    assert_eq!(mixed_cluster.clusters.iter().filter(|c| c.start == 1 && c.end == "AϷ\u{1DCD}".len()).count(), 1, "base and mark stay in one cluster");

    // Atomic field results keep twin height when covered-only and retain taller fallback metrics
    // when any component is uncovered.
    assert!((field_line_height(&db, "₽", tinos) - plain).abs() < 0.01);
    assert!(field_line_height(&db, "₽☐", tinos) > plain + 1.0);

    // Real Times New Roman is not a twin, and non-twin fonts always take the fallback's height.
    assert!(!crate::para::is_times_twin("Times New Roman"));
    assert!(crate::para::is_times_twin("Liberation Serif") && crate::para::is_times_twin("Tinos"));
    assert!(line_height(&db, "AϷa", "Inter") > line_height(&db, "Aa", "Inter") + 1.0);
    assert!(line_height(&db, "A☐a", "Inter") > line_height(&db, "Aa", "Inter") + 1.0);
}

/// Source Sans 3 as a font of Arabic letters alone, which the other fonts of the tests lack: each letter
/// from U+0600 to U+06FF has one of its glyphs. Its lines are higher than those of the other fonts.
fn add_arabic_letters(db: &wordcraft_fonts::FontDb) {
    let face = wordcraft_fonts::word::resolve_in(db, "Source Sans 3", false, false).face;
    assert_eq!(face.family, "Source Sans 3");
    let mut data = face.data().to_vec();
    let of = |d: &[u8], o: usize| u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
    let table = |d: &[u8], tag: &[u8; 4]| {
        let record = (0..usize::from(d[5])).map(|i| 12 + 16 * i).find(|&r| &d[r..r + 4] == tag).unwrap();
        (of(d, record + 8), of(d, record + 12))
    };
    let (name, len) = table(&data, b"name");
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    for (from, to) in [(wide("Source Sans 3"), wide("Arabic Letter")), (b"Source Sans 3".to_vec(), b"Arabic Letter".to_vec())] {
        for i in name..name + len - from.len() {
            if data[i..i + from.len()] == from[..] {
                data[i..i + from.len()].copy_from_slice(&to);
            }
        }
    }
    // One table of characters (format 12) with one group: U+0600 to U+06FF are the glyphs from 1 on.
    let (cmap, len) = table(&data, b"cmap");
    let one: Vec<u8> = [0u16, 1, 3, 10, 0, 12, 12, 0].iter().flat_map(|n| n.to_be_bytes()).collect();
    let group = [28u32, 0, 1, 0x0600, 0x06FF, 1].iter().flat_map(|n| n.to_be_bytes());
    let own: Vec<u8> = one.into_iter().chain(group).collect();
    assert!(own.len() <= len);
    data[cmap..cmap + own.len()].copy_from_slice(&own);
    db.add_font(data);
}

/// Arial, Calibri, Tahoma and others have Arabic and Hebrew letters: where one isn't installed and what
/// stands in for it has none, a third font draws them, and the line keeps the height that it has in the
/// font itself, as a line of Latin text does. It had the third font's.
#[test]
fn a_line_of_arabic_is_as_high_as_in_the_font_asked_for() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    add_arabic_letters(&db);
    let line = |text: &str, font: &str| script_line(&db, text, font);
    // Verdana has no Arabic: Word draws them in another font, but keeps Times New Roman's line for
    // them (Verdana's own line is 1.215 em, Times New Roman's 0.933 + 0.216 = 1.149 em; Word, 2026-12-26).
    let (verdana, other) = (line("Aa", "Verdana").0, line("سلام", "Verdana"));
    let times_line = verdana * (0.933 + 0.216) / 1.2153;
    assert!(other.1 && (other.0 - times_line).abs() < 0.05, "{other:?}, Times New Roman's line {times_line}, Latin text {verdana}");
    for font in ["Arial", "Calibri", "Tahoma", "Segoe UI", "Courier New", "Times New Roman", "arial;Verdana"] {
        let latin = line("Aa", font).0;
        for text in ["سلام", "سَلَام", "Aa سلام", "س\u{200C}لام", "١٢٣"] {
            let (arabic, drawn) = line(text, font);
            assert!(drawn, "{font}: {text} is drawn in the font of Arabic letters");
            assert!((arabic - latin).abs() < 0.01, "{font}: {text} is {arabic} pt high, Latin text {latin} pt");
        }
    }
}

/// The height of the first line of `text` set at 14 pt in `font` (complex script too), and whether
/// some of its styles draw the letters in the fallback face "Arabic Letter".
fn script_line(db: &wordcraft_fonts::FontDb, text: &str, font: &str) -> (f32, bool) {
    let named = Some(font.to_string());
    let chr = wordcraft_doc::CharProps { font: named.clone(), font_cs: named, size: Some(14.0), size_cs: Some(14.0), ..Default::default() };
    let p = wordcraft_doc::Paragraph::with_text(text, chr);
    let (doc, fields) = (Document::new(), FieldCtx::default());
    let laid = layout_para_in(&p, &test_env(&doc, &fields), db);
    (laid.lines[0].height, laid.styles.iter().any(|s| s.face.family == "Arabic Letter"))
}

/// Arabic letters in a font of Windows that isn't installed keep that font's line (Word, 2026-12-26):
/// Traditional Arabic's is 1.49 em from one line to the next, Verdana's letters take Times New Roman's
/// 1.149 em. Both are drawn in the same fallback face, so the lines compare as their pitches.
#[test]
fn arabic_letters_of_a_font_of_windows_keep_its_own_line() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    add_arabic_letters(&db);
    let (traditional, drawn) = script_line(&db, "سلام", "Traditional Arabic");
    let (times, _) = script_line(&db, "سلام", "Verdana");
    assert!(drawn && (traditional / times - 1.49 / 1.149).abs() < 0.01, "{traditional} against {times}");
    // Hebrew in a Hebrew font of Windows that isn't installed: David's 0.986 em pitch.
    let (david, _) = script_line(&db, "שלום", "David");
    assert!((david / times - 0.986 / 1.149).abs() < 0.01, "{david} against {times}");
    // Latin text in these fonts has the same lines.
    for (font, line) in [("Traditional Arabic", traditional), ("David", david)] {
        assert!((script_line(&db, "Aa", font).0 - line).abs() < 0.01, "{font}");
    }
}

/// An Arabic or Hebrew font of Windows has Latin letters itself, also where the face that stands in for it has none and a third one
/// draws them. Of other fonts nothing is known, and Cyrillic isn't in them.
#[test]
fn an_arabic_or_hebrew_font_has_latin_letters() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    let stands_in = wordcraft_fonts::word::resolve_in(&db, "Source Sans 3", false, false).face;
    let covers = |asked: &str, c: char| crate::para::asked_covers(asked, stands_in, c);
    assert!(["David", "Traditional Arabic"].iter().all(|font| covers(font, 'a') && covers(font, 'é') && covers(font, '7') && !covers(font, 'Ж')));
    assert!(!covers("Verdana", 'a') && !covers("Some Unknown Face", 'a'));
}

/// A line with Latin text and Arabic letters takes the highest ascent and the deepest descent of its
/// pieces, each in its own font: Verdana's ascent (1.005 em) and Times New Roman's descent (0.216 em,
/// deeper than Verdana's 0.210 em), so 1.221 em against Verdana's 1.215 em. European digits keep Verdana's line.
#[test]
fn a_line_of_latin_and_arabic_takes_the_highest_ascent_and_the_deepest_descent() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    add_arabic_letters(&db);
    let (latin, _) = script_line(&db, "Aa", "Verdana");
    let (mixed, drawn) = script_line(&db, "Aa سلام", "Verdana");
    let expected = (2059.0 + 0.216 * 2048.0) / 2048.0 / (2489.0 / 2048.0);
    assert!(drawn && (mixed / latin - expected).abs() < 0.001, "{mixed} against Latin text {latin}");
    let (digits, _) = script_line(&db, "12 سلام", "Verdana");
    assert!((digits - mixed).abs() < 0.01, "{digits} against {mixed}");
}

/// Text without Arabic or Hebrew letters keeps the line of its own font, whatever the font: Latin, Greek,
/// Cyrillic, digits with punctuation, and a space between them (Word, 2026-12-26).
#[test]
fn text_without_arabic_or_hebrew_letters_keeps_its_font_line() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    add_arabic_letters(&db);
    for font in ["Verdana", "Garamond", "Some Unknown Face"] {
        let (latin, _) = script_line(&db, "Aa", font);
        for text in ["Aa bb", "Γειά σου", "Привет мир", "12, 34.5 (6)"] {
            let (h, drawn) = script_line(&db, text, font);
            assert!(!drawn && (h - latin).abs() < 0.01, "{font}: {text:?} is {h}, Latin text {latin}");
        }
    }
}

/// A zero-width non-joiner between Arabic letters of a font without them takes their line, Times New Roman's, not that of the
/// font (1.215 em in Verdana).
#[test]
fn a_zero_width_character_between_arabic_letters_keeps_their_line() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    add_arabic_letters(&db);
    let (latin, _) = script_line(&db, "Aa", "Verdana");
    for text in ["سلام", "س\u{200C}لام"] {
        let (line, drawn) = script_line(&db, text, "Verdana");
        assert!(drawn && (line / latin - 1.149 / 1.2153).abs() < 0.001, "{text}: {line} against Latin text {latin}");
    }
}

#[test]
fn private_db_east_asian_auto_spacing_uses_supplied_db() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    let tinos = fake_tinos(&db);
    assert!(!wordcraft_fonts::FontDb::global().has_family(tinos));

    let chr = wordcraft_doc::CharProps { font_ea: Some(tinos.into()), size: Some(16.0), ..Default::default() };
    let mut p_on = wordcraft_doc::Paragraph::with_text("日9", chr.clone());
    p_on.props.auto_space_dn = Some(true);
    let mut p_off = wordcraft_doc::Paragraph::with_text("日9", chr);
    p_off.props.auto_space_dn = Some(false);

    let mut doc = Document::new();
    doc.body = vec![wordcraft_doc::para_block(p_on.clone())];
    let fields = FieldCtx::default();
    let env = test_env(&doc, &fields);

    let on = layout_para_in(&p_on, &env, &db);
    let off = layout_para_in(&p_off, &env, &db);
    assert_eq!(on.clusters[0].adv, off.clusters[0].adv, "Tinos in private db lacks '日', so auto-spacing must be suppressed");
}

#[test]
fn atomic_field_multiple_spacing_uses_tallest_component_height() {
    crate::test_fonts();
    let chr = wordcraft_doc::CharProps { font: Some("JetBrains Mono".into()), size: Some(10.0), ..Default::default() };
    let mut text_para = wordcraft_doc::Paragraph::with_text("Aƀ", chr.clone());
    text_para.props.line_spacing = Some(wordcraft_doc::props::LineSpacing::Multiple(1.5));
    let mut text_doc = Document::new();
    text_doc.body = vec![wordcraft_doc::para_block(text_para)];

    let mut field_para = wordcraft_doc::Paragraph::default();
    field_para.props.line_spacing = Some(wordcraft_doc::props::LineSpacing::Multiple(1.5));
    field_para
        .insert_object(
            0,
            wordcraft_doc::para::InlineObject::Field {
                instr: "MERGEFIELD v".into(),
                result: "Aƀ".into(),
                locked: false,
                dirty: false,
                code: false,
                form: String::new(),
            },
            &chr,
        )
        .unwrap();
    let mut field_doc = Document::new();
    field_doc.body = vec![wordcraft_doc::para_block(field_para)];

    let first_height = |doc: &Document| {
        let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
        laid.pages
            .iter()
            .flat_map(|p| &p.items)
            .find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.lines[0].height) } else { None })
            .unwrap()
    };

    let text_h = first_height(&text_doc);
    let field_h = first_height(&field_doc);
    assert!((field_h - text_h).abs() < 0.01, "expected 1.5x atomic field height {field_h} to match plain text {text_h}");
}

#[test]
fn atomic_field_spaces_do_not_raise_the_line() {
    crate::test_fonts();
    // Small complex-script text with a leading or trailing space, which takes the larger Latin
    // size: the space makes neither plain text nor a field result taller.
    let chr = wordcraft_doc::CharProps {
        font: Some("Inter".into()),
        font_cs: Some("Inter".into()),
        size: Some(24.0),
        size_cs: Some(8.0),
        ..Default::default()
    };
    let first_height = |para: wordcraft_doc::Paragraph| {
        let mut doc = Document::new();
        doc.body = vec![wordcraft_doc::para_block(para)];
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        laid.pages
            .iter()
            .flat_map(|p| &p.items)
            .find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.lines[0].height) } else { None })
            .unwrap()
    };
    let latin_h = first_height(wordcraft_doc::Paragraph::with_text("A", chr.clone()));

    for text in ["\u{5E9}\u{5DC}\u{5D5}\u{5DD} ", " \u{5E9}\u{5DC}\u{5D5}\u{5DD}"] {
        let text_h = first_height(wordcraft_doc::Paragraph::with_text(text, chr.clone()));
        assert!(text_h + 1.0 < latin_h, "the complex-script size {text_h} is set apart from the Latin size {latin_h} in {text:?}");

        let mut field_para = wordcraft_doc::Paragraph::default();
        field_para
            .insert_object(
                0,
                wordcraft_doc::para::InlineObject::Field {
                    instr: "MERGEFIELD v".into(),
                    result: text.into(),
                    locked: false,
                    dirty: false,
                    code: false,
                    form: String::new(),
                },
                &chr,
            )
            .unwrap();
        let field_h = first_height(field_para);
        assert!((field_h - text_h).abs() < 0.01, "a field line {field_h} matches the same text {text:?} outside a field {text_h}");
    }
}

#[test]
fn arabic_extended_and_presentation_forms_keep_twin_height_and_lam_alef_cluster() {
    crate::test_fonts();
    let db = wordcraft_fonts::FontDb::test_fonts();
    let tinos = fake_tinos(&db);
    let plain = line_height(&db, "Aa", tinos);

    // Arabic Presentation Forms-A (ﷺ U+FDFA, ﷼ U+FDFC) are covered by Times New Roman, so a
    // metric twin keeps its own line height rather than taking the fallback face's height.
    for ch in ['\u{FDFA}', '\u{FDFC}'] {
        let h = line_height(&db, &format!("A{ch}a"), tinos);
        assert!((h - plain).abs() < 0.01, "expected twin height {plain} for {ch:?}, got {h}");
    }

    // lam + U+08F0 (Arabic Extended-A open fathatan) + alef stays in a single twin-height segment
    // so lam and alef shape together without splitting at U+08F0.
    let lam_alef = para_layout(&db, "\u{0644}\u{08F0}\u{0627}", tinos);
    assert!((lam_alef.lines[0].height - plain).abs() < 0.01, "expected twin height {plain}, got {}", lam_alef.lines[0].height);
    assert_eq!(
        lam_alef.clusters[0].style, lam_alef.clusters[1].style,
        "lam + U+08F0 + alef stays in a single style segment instead of splitting at U+08F0"
    );
}
