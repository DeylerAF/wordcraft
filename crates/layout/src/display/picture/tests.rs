use super::*;
use wordcraft_doc::effects::{Glow, Shadow};
use wordcraft_doc::fill::Fill;
use wordcraft_doc::line_dash::LineDash;
use wordcraft_doc::picture_look::LineCompound;

const RECT: Rect = Rect { x: 100.0, y: 100.0, w: 80.0, h: 50.0 };
const RED: Rgb = Rgb(200, 0, 0);

fn picture() -> Draw {
    Draw::Image {
        rect: RECT,
        media: "p.png".into(),
        crop: [0.0; 4],
        link: Some("https://example.com/".into()),
        alpha: 1.0,
        alt: "a boat".into(),
        fx: Default::default(),
        decorative: false,
    }
}

fn drawn(look: &PictureLook) -> Vec<Draw> {
    picture_draws(&Document::new(), picture(), Some(look), Spin::default())
}

/// What a page shows at (`x`, `y`): how much of it the picture covers, and each colour under or
/// over it, in the order they are drawn.
#[derive(Debug, Default, PartialEq)]
struct Shown {
    picture: f32,
    colors: Vec<(Rgb, f32)>,
}

impl Shown {
    fn line(&self) -> bool {
        self.colors.iter().any(|(c, a)| *c == RED && *a > 0.99)
    }

    /// How much of the page `color` covers.
    fn cover(&self, color: Rgb) -> f32 {
        1.0 - self.colors.iter().filter(|(c, _)| *c == color).map(|(_, a)| 1.0 - a).product::<f32>()
    }
}

fn at(draws: &[Draw], x: f32, y: f32) -> Shown {
    let mut shown = Shown::default();
    look_at(draws, (x, y), &mut shown);
    shown
}

fn look_at(draws: &[Draw], (x, y): (f32, f32), shown: &mut Shown) {
    let inside = |segs: &[PathSeg]| seg_path(segs).contains(kurbo::Point::new(f64::from(x), f64::from(y)));
    for draw in draws {
        match draw {
            Draw::Path { segs, fill: Some(paint), .. } if inside(segs) => shown.colors.push(paint.at(x, y)),
            Draw::Image { rect, alpha, .. } if rect.contains(wordcraft_geom::Point::new(x, y)) => {
                shown.picture = 1.0 - (1.0 - shown.picture) * (1.0 - alpha);
            }
            Draw::Cut { segs, items } if inside(segs) => look_at(items, (x, y), shown),
            _ => {}
        }
    }
}

fn pictures(draws: &[Draw]) -> Vec<&Draw> {
    let mut out = Vec::new();
    for draw in draws {
        match draw {
            Draw::Cut { items, .. } => out.extend(pictures(items)),
            Draw::Image { .. } => out.push(draw),
            _ => {}
        }
    }
    out
}

#[test]
fn a_picture_without_a_look_is_only_its_pixels() {
    let nothing =
        PictureLook { markup: wordcraft_doc::picture_look::LookMarkup { rest: "<a:scene3d/>".into(), ..Default::default() }, ..Default::default() };
    for look in [None, Some(&nothing)] {
        let draws = picture_draws(&Document::new(), picture(), look, Spin::default());
        assert!(matches!(draws.as_slice(), [Draw::Image { alpha: 1.0, .. }]), "{draws:?}");
    }
}

#[test]
fn a_line_stands_outside_the_picture_with_round_corners() {
    let look = PictureLook::bordered(RED, 6.0);
    let draws = drawn(&look);
    for (x, y) in [(97.0, 125.0), (183.0, 125.0), (140.0, 97.0), (140.0, 153.0), (94.5, 125.0)] {
        assert_eq!((at(&draws, x, y).line(), at(&draws, x, y).picture), (true, 0.0), "{x} {y}");
    }
    assert_eq!((at(&draws, 101.0, 125.0).line(), at(&draws, 101.0, 125.0).picture), (false, 1.0));
    assert_eq!(at(&draws, 93.5, 125.0), Shown::default(), "past the line");
    // The corner is a quarter circle of half the width, unless the file says otherwise.
    let corner = |join| at(&drawn(&PictureLook { join, ..look.clone() }), 94.4, 94.4).line();
    assert_eq!([LineJoin::Round, LineJoin::Bevel, LineJoin::Miter].map(corner), [false, false, true]);
    let cut = |join| at(&drawn(&PictureLook { join, ..look.clone() }), 95.2, 95.2).line();
    assert_eq!([LineJoin::Round, LineJoin::Bevel, LineJoin::Miter].map(cut), [true, false, true]);
    // What is drawn last lies on top: the picture over the bit of the line that reaches in under it.
    assert!(matches!(draws.last(), Some(Draw::Image { .. })));
}

#[test]
fn a_line_of_several_lines_leaves_gaps() {
    let shown = |compound: LineCompound| {
        let draws = drawn(&PictureLook { compound, ..PictureLook::bordered(RED, 30.0) });
        // From the picture's edge outwards, every 2.5 points.
        (0..12).map(|i| if at(&draws, 100.0 - 1.25 - 2.5 * i as f32, 125.0).line() { '#' } else { '.' }).collect::<String>()
    };
    assert_eq!(shown(LineCompound::Single), "############");
    assert_eq!(shown(LineCompound::Double), "####....####");
    assert_eq!(shown(LineCompound::ThickThin), "##...#######", "the thick one outside");
    assert_eq!(shown(LineCompound::ThinThick), "#######...##");
    assert_eq!(shown(LineCompound::Triple), "##..####..##");
}

#[test]
fn dashes_begin_at_the_bottom_left_corner_and_go_up() {
    let look = PictureLook { dash: LineDash::Dash, ..PictureLook::bordered(RED, 4.0) };
    let draws = drawn(&look);
    // Dashes of 16 points 12 apart along the middle of the line, which begins at (98, 152).
    for (up, on) in [(1.0, true), (15.0, true), (17.0, false), (27.0, false), (29.0, true), (43.0, true), (45.0, false)] {
        assert_eq!(at(&draws, 98.0, 152.0 - up).line(), on, "{up}");
    }
    // A square end is part of its dash, not more of it.
    let square = drawn(&PictureLook { cap: LineCap::Square, ..look });
    assert_eq!([1.0, 14.0, 17.0, 27.0, 29.0].map(|up| at(&square, 98.0, 152.0 - up).line()), [true, true, false, false, true]);
}

#[test]
fn a_picture_is_cut_to_its_shape_and_the_line_follows_it() {
    let ellipse = PictureLook { shape: Preset::new("ellipse", &[]), ..PictureLook::bordered(RED, 4.0) };
    let draws = drawn(&ellipse);
    assert_eq!(at(&draws, 140.0, 125.0), Shown { picture: 1.0, colors: Vec::new() });
    assert_eq!(at(&draws, 102.0, 102.0), Shown::default(), "a corner of the rectangle");
    assert_eq!([97.0, 95.0].map(|x| at(&draws, x, 125.0).line()), [true, false]);
    // A hole has its line inside it.
    let frame = PictureLook { shape: Preset::new("frame", &[20_000.0]), ..PictureLook::bordered(RED, 4.0) };
    let draws = drawn(&frame);
    assert_eq!(at(&draws, 105.0, 125.0), Shown { picture: 1.0, colors: Vec::new() }, "the frame is 10 points wide");
    assert_eq!((at(&draws, 112.0, 125.0).line(), at(&draws, 112.0, 125.0).picture), (true, 0.0));
    assert_eq!(at(&draws, 140.0, 125.0), Shown::default());
    assert!(at(&draws, 98.0, 125.0).line());
    // A lighter face of a solid is the picture with white over it.
    let can = drawn(&PictureLook { shape: Preset::new("can", &[]), ..Default::default() });
    let (lid, side) = (at(&can, 140.0, 105.0), at(&can, 140.0, 135.0));
    assert_eq!((lid.picture, side.picture), (1.0, 1.0));
    assert!(lid.cover(Rgb::WHITE) > 0.2 && side.colors.is_empty(), "{lid:?} {side:?}");
}

/// The line of a shape without an inside runs on both sides of its path; the edges inside a cube
/// are no more than parts of the line around it.
#[test]
fn the_line_of_a_bracket_runs_on_both_sides_of_it() {
    let width = |name: &str, y: f32| {
        let draws = drawn(&PictureLook { shape: Preset::new(name, &[]), ..PictureLook::bordered(RED, 4.0) });
        (0..400).filter(|i| at(&draws, 90.0 + *i as f32 / 10.0, y).line()).count() as f32 / 10.0
    };
    let (bracket, cube) = (width("leftBracket", 125.0), width("cube", 145.0));
    assert!((bracket - 8.0).abs() < 0.3 && (cube - 4.0).abs() < 0.3, "{bracket} {cube}");
}

#[test]
fn a_shadow_begins_at_the_edge_of_the_line() {
    let shadow = Shadow { color: Rgb(1, 1, 1), transparency: 0.0, blur: 0.0, distance: 10.0, angle: 0.0, rot_with_shape: false };
    let look = |line: f32| PictureLook {
        effects: ShapeEffects { shadow: Some(shadow), ..Default::default() },
        ..if line > 0.0 { PictureLook::bordered(RED, line) } else { PictureLook::default() }
    };
    let end = |line: f32| (0..40).map(|i| 180.5 + i as f32).take_while(|x| at(&drawn(&look(line)), *x, 125.0).cover(shadow.color) > 0.5).last();
    assert_eq!((end(0.0), end(5.0)), (Some(189.5), Some(194.5)));
    // It keeps its side of the page when the picture turns: drawn in the turned frame, it is the
    // other way there.
    let turned = picture_draws(&Document::new(), picture(), Some(&look(0.0)), Spin::new(180.0, false, false));
    assert_eq!([95.0, 185.0].map(|x| at(&turned, x, 125.0).cover(shadow.color) > 0.5), [true, false]);
}

#[test]
fn a_glow_fades_out_around_the_shape() {
    let glow = Glow { color: Rgb(0, 9, 0), size: 12.0, transparency: 0.0 };
    let effects = ShapeEffects { glow: Some(glow), ..Default::default() };
    for shape in [None, Preset::new("ellipse", &[])] {
        let draws = drawn(&PictureLook { shape, effects, ..Default::default() });
        let away = [1.0, 6.0, 11.0, 14.0].map(|by| at(&draws, 100.0 - by, 125.0).cover(glow.color));
        assert!(away[0] > away[1] && away[1] > away[2] && away[3] == 0.0, "{away:?}");
    }
}

#[test]
fn soft_edges_fade_the_picture_and_its_line_together() {
    let soft = |radius: f32, line: f32| PictureLook {
        effects: ShapeEffects { soft_edge: Some(radius), ..Default::default() },
        ..if line > 0.0 { PictureLook::bordered(RED, line) } else { PictureLook::default() }
    };
    let draws = drawn(&soft(10.0, 0.0));
    let inside = |draws: &[Draw], by: f32| at(draws, 100.0 + by, 125.0).picture;
    assert_eq!(inside(&draws, 2.0), 0.0, "the outermost part is gone");
    assert!((inside(&draws, 8.6) - 0.5).abs() < 0.15, "{}", inside(&draws, 8.6));
    assert!(inside(&draws, 19.0) > 0.99);
    // With a line the fade begins at the line's outer edge.
    let bordered = drawn(&soft(10.0, 12.0));
    assert!(at(&bordered, 90.0, 125.0).cover(RED) < 0.2 && inside(&bordered, 8.0) > 0.99);
    // A picture smaller than its fades is never whole.
    let faint = inside(&drawn(&soft(25.0, 0.0)), 40.0);
    assert!(faint > 0.0 && faint < 0.5, "{faint}");
    // However often it is drawn, it is one picture to a reader.
    let described =
        pictures(&draws).into_iter().filter(|d| matches!(d, Draw::Image { alt, link: Some(_), decorative: false, .. } if alt == "a boat"));
    assert!(pictures(&draws).len() > 1);
    assert_eq!(described.count(), 1);
}

#[test]
fn a_fill_shows_behind_the_picture_in_its_shape() {
    let fill = Some(Fill::Solid { color: Rgb(0, 0, 9), transparency: 50.0 });
    let draws = drawn(&PictureLook { fill, shape: Preset::new("ellipse", &[]), ..Default::default() });
    assert!((at(&draws, 140.0, 125.0).cover(Rgb(0, 0, 9)) - 0.5).abs() < 0.01);
    assert_eq!(at(&draws, 102.0, 102.0), Shown::default());
}

#[test]
fn the_shadow_of_a_see_through_picture_is_that_of_its_pixels() {
    // Two opaque bars, a quarter of the picture each, with nothing between them.
    let png = image::RgbaImage::from_fn(80, 50, |x, _| image::Rgba([9, 9, 9, if (x / 20) % 2 == 0 { 255 } else { 0 }]));
    let png = wordcraft_geom::picture::encode_format(&png.into(), image::ImageFormat::Png).unwrap();
    let mut doc = Document::new();
    let media = doc.add_media(png, "png");
    let mut picture = picture();
    if let Draw::Image { media: key, .. } = &mut picture {
        *key = media;
    }
    let shadow = Shadow { color: Rgb(1, 1, 1), transparency: 0.0, blur: 0.0, distance: 0.0, angle: 0.0, rot_with_shape: false };
    let effects = ShapeEffects { shadow: Some(shadow), ..Default::default() };
    let bars = |look: &PictureLook| {
        let draws = picture_draws(&doc, picture.clone(), Some(look), Spin::default());
        [110.0, 130.0, 150.0, 170.0].map(|x| at(&draws, x, 125.0).cover(shadow.color) > 0.5)
    };
    let plain = PictureLook { effects, ..Default::default() };
    assert_eq!(bars(&plain), [true, false, true, false]);
    assert_eq!(bars(&plain), [true, false, true, false], "looked up the second time");
    // With something behind it, all of it casts the shadow.
    assert_eq!(bars(&PictureLook { fill: Some(Fill::solid(RED)), ..plain.clone() }), [true; 4]);
    assert_eq!(bars(&PictureLook { line: Some(Fill::solid(RED)), ..plain }), [true; 4]);
}

#[test]
fn hostile_looks_are_drawn_as_far_as_they_go() {
    for (width, w) in [(f32::NAN, 80.0), (1e30, 80.0), (5.0, 0.0), (5.0, f32::NAN)] {
        let look = PictureLook {
            width,
            dash: LineDash::Custom(vec![(1, 1)]),
            shape: Preset::new("star5", &[1e9]),
            effects: ShapeEffects { glow: Some(Glow { size: f32::INFINITY, ..Glow::default() }), soft_edge: Some(1e9), ..Default::default() },
            ..PictureLook::bordered(RED, 1.0)
        };
        let mut picture = picture();
        if let Draw::Image { rect, .. } = &mut picture {
            rect.w = w;
        }
        picture_draws(&Document::new(), picture, Some(&look), Spin::default());
    }
}
