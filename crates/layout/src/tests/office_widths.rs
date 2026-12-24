//! Text in a font of Windows or Office that isn't installed: another font draws it, but its lines
//! end where they end in Word, because each letter takes the room it has in the font asked for.

use wordcraft_fonts::word::{Resolved, Widths, missing_widths, resolve};

use super::*;

const SIZE: f32 = 20.0;

/// `text` in `font`, without kerning.
fn para_in(text: &str, font: &str, format: &dyn Fn(&mut CharProps)) -> Arc<ParaLayout> {
    crate::test_fonts();
    let mut d = Document::from_text(text);
    let chr = &mut Arc::make_mut(&mut d.styles).default_chr;
    (chr.font, chr.size, chr.kern) = (Some(font.into()), Some(SIZE), Some(0.0));
    format(chr);
    let l = lay(&d);
    let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.clone()) } else { None });
    para.unwrap()
}

fn widths_of(font: &str, bold: bool) -> (Resolved, Widths) {
    crate::test_fonts();
    let face = resolve(font, bold, false);
    assert!(face.substituted, "the test needs {font} missing");
    (face, missing_widths(font, bold, false, &face).unwrap())
}

#[test]
fn a_letter_of_a_missing_office_font_takes_the_room_it_has_in_that_font() {
    for (font, bold) in [("Aptos", false), ("Georgia", false), ("Verdana", true)] {
        let (_, own) = widths_of(font, bold);
        let text = "Wine añd ink, 1988 – “Ágil”";
        let para = para_in(text, font, &|c| c.bold = Some(bold));
        assert_eq!(para.clusters.len(), text.chars().count());
        for (c, cl) in text.chars().zip(&para.clusters) {
            let room = own.of(c).unwrap() * SIZE;
            assert!((cl.adv - room).abs() < 0.01, "{font} {c}: {} is not {room}", cl.adv);
            // The letter the other font draws stands in the middle of it.
            let face = para.styles[cl.style as usize].face;
            let drawn = face.advance(face.glyph_for(c)) as f32 / face.upem as f32 * SIZE;
            let glyph = para.glyphs[cl.g0 as usize];
            assert!((glyph.dx - (room - drawn) / 2.0).abs() < 0.01, "{font} {c}");
        }
    }
}

#[test]
fn fonts_drawn_in_the_same_one_end_their_lines_where_their_own_letters_do() {
    let first_line = |font: &str| para_in(&"A line of plain words that goes on for a while. ".repeat(8), font, &|_| ()).lines[0].c1;
    let ((segoe, _), (verdana, _)) = (widths_of("Segoe UI", false), widths_of("Verdana", false));
    assert_eq!(segoe.face, verdana.face, "both are drawn in the same font here");
    assert!(first_line("Verdana") < first_line("Segoe UI"), "Verdana is the wider one");
}

#[test]
fn a_missing_office_font_has_no_ligatures_of_the_font_that_draws_it() {
    let (georgia, own) = widths_of("Georgia", false);
    assert_eq!(georgia.face.family, "Source Serif 4", "a font that draws fi as one letter");
    let para = para_in("fi", "Georgia", &|_| ());
    assert_eq!(para.glyphs.len(), 2);
    let room: Vec<f32> = "fi".chars().map(|c| own.of(c).unwrap() * SIZE).collect();
    assert!(para.clusters.iter().zip(room).all(|(cl, room)| (cl.adv - room).abs() < 0.01), "each letter has its own width");
    assert_eq!(para_in("fi", "Source Serif 4", &|_| ()).glyphs.len(), 1);
}

#[test]
fn what_the_text_asks_for_is_added_to_the_widths_of_a_missing_office_font() {
    let (_, own) = widths_of("Aptos", false);
    let adv = |text: &str, format: &dyn Fn(&mut CharProps)| para_in(text, "Aptos", format).clusters[0].adv;
    let of = |c: char| own.of(c).unwrap() * SIZE;
    let close = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    close(adv("m", &|c| c.scale = Some(200.0)), 2.0 * of('m'));
    close(adv("m", &|c| c.spacing = Some(3.0)), of('m') + 3.0);
    close(adv("m", &|c| c.caps = Some(true)), of('M'));
    // Kerning moves the letters as in the font that draws them.
    let kerned = para_in("AV", "Aptos", &|c| c.kern = Some(1.0));
    assert!(kerned.clusters[0].kern < 0.0);
    close(kerned.clusters[0].adv, of('A') + kerned.clusters[0].kern);
}
