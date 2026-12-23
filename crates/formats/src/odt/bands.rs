//! The look of a header's or a footer's band.
//!
//! In LibreOffice the band itself has a background, borders and a height
//! (`style:header-footer-properties`): a line under the header is drawn that way. Word has nothing of
//! the kind, and the shared reader passes over all of it but a picture, which it takes for the
//! page's. So the look is put where Word would have it: on the paragraphs of the header where the
//! band is as tall as they are, and where it is taller, in shapes behind them that have the band's
//! place on the page. The text of a footer starts at the top of its band, where Word's ends at the
//! bottom: the room left in the band is the space below its last paragraph.

use std::collections::HashMap;
use std::ops::Range;

use craft_odf::units::{border, length_pt, rgb};
use craft_xml::esc_attr;
use wordcraft_geom::picture;

use super::looks::scaled;
use super::part::{Attrs, Part};
use super::settle::{Known, PAGE_MARGIN, Put, own_text, styled};

/// The sides of a band as their attributes end.
pub(super) const SIDES: [&str; 4] = ["top", "bottom", "left", "right"];
/// The most layouts of pages looked at, the most paragraphs of a header, the most styles made.
const MAX_LAYOUTS: usize = 256;
const MAX_PARAS: usize = 200;
const MAX_MADE: usize = 1_000;
/// The height of a line of text in its letters' size, and of a row of a table in points: a little
/// more than most fonts need.
const LINE: f32 = 1.25;
const ROW: f32 = 15.0;
/// A tile at most this wide, in points, is pulled along the band instead of repeated.
const THIN: f32 = 12.0;

/// A picture of the file by its path.
pub(super) type Pictures<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

/// What a band is filled with.
#[derive(Clone, Debug, PartialEq)]
enum Fill {
    Color(String),
    /// Attributes of a shape's style, for what a paragraph cannot have.
    Drawn(String),
    /// A picture by its path, and how it is repeated (`style:repeat`).
    Picture(String, String),
}

/// A header's or footer's band as its page layout says.
#[derive(Clone, Debug, Default)]
struct Band {
    fill: Option<Fill>,
    /// The lines of its [`SIDES`] as written, and the room inside them, points.
    lines: [Option<String>; 4],
    padding: [f32; 4],
    /// Its height without the spacing to the text, and its own margins left and right.
    height: f32,
    aside: [f32; 2],
}

/// A page layout that gives its bands a look.
#[derive(Clone, Debug, Default)]
struct Layout {
    page: Option<(f32, f32)>,
    /// From the edges of the paper to the text and its bands, by [`SIDES`].
    edges: [f32; 4],
    bands: [Band; 2],
}

/// A header or footer being read.
struct Open {
    footer: bool,
    /// The paragraphs of its own: their start tags and their styles.
    paras: Vec<(Range<usize>, Option<String>)>,
    rows: usize,
    /// How many tables, boxes and notes are open in it.
    inside: usize,
}

/// The bands of a file's headers and footers.
#[derive(Default)]
pub(super) struct Bands {
    layouts: HashMap<String, Layout>,
    /// The pictures fills are named after (`draw:fill-image`).
    images: HashMap<String, String>,
    layout: Option<(String, Layout)>,
    /// The band whose properties are being read: 0 the header's, 1 the footer's.
    band: Option<usize>,
    /// Where the picture of a band starts, until it ends.
    picture: Option<usize>,
    /// The layout of the master page being read.
    master: Option<Layout>,
    open: Option<Open>,
    made: usize,
    pub(super) new_styles: String,
}

impl Bands {
    pub(super) fn start(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>, part: &mut Part) {
        if let Some(open) = &mut self.open {
            return open.start(name, attrs, at);
        }
        match name {
            "draw:fill-image" => {
                if let (Some(name), Some(href)) = (attrs.owned("draw:name"), attrs.owned("xlink:href"))
                    && self.images.len() < MAX_LAYOUTS
                {
                    self.images.insert(name, href);
                }
            }
            "style:page-layout" => self.layout = attrs.owned("style:name").map(|name| (name, Layout::default())),
            "style:page-layout-properties" => {
                if let Some((_, layout)) = &mut self.layout {
                    layout.page = attrs.length("fo:page-width").zip(attrs.length("fo:page-height"));
                    layout.edges = SIDES.map(|side| {
                        let margin = attrs.side("fo:margin", side).and_then(length_pt).or_else(|| length_pt(PAGE_MARGIN)).unwrap_or(0.0);
                        let line = attrs.side("fo:border", side).map(border).filter(|b| !b.is_none()).and_then(|b| b.width).unwrap_or(0.0);
                        margin as f32 + line as f32 + attrs.side("fo:padding", side).and_then(length_pt).unwrap_or(0.0) as f32
                    });
                }
            }
            "style:header-style" => self.band = Some(0),
            "style:footer-style" => self.band = Some(1),
            "style:header-footer-properties" => {
                if let (Some((_, layout)), Some(i)) = (&mut self.layout, self.band)
                    && let Some(band) = layout.bands.get_mut(i)
                {
                    *band = Band::of(attrs, i == 1, &self.images);
                }
            }
            "style:background-image" => self.background(attrs, at, part),
            "style:master-page" => self.master = attrs.get("style:page-layout-name").and_then(|name| self.layouts.get(name)).cloned(),
            _ if self.master.is_some() => {
                let footer = match name {
                    "style:header" | "style:header-left" | "style:header-first" => false,
                    "style:footer" | "style:footer-left" | "style:footer-first" => true,
                    _ => return,
                };
                self.open = Some(Open { footer, paras: Vec::new(), rows: 0, inside: 0 });
            }
            _ => {}
        }
    }

    /// A band's picture: taken out of the layout, where the shared reader sees the page's.
    fn background(&mut self, attrs: &Attrs, at: &Range<usize>, part: &mut Part) {
        let (Some((_, layout)), Some(i)) = (&mut self.layout, self.band) else { return };
        if part.is_empty_element(at) {
            part.replace(at.clone(), String::new());
        } else {
            self.picture = Some(at.start);
        }
        if let (Some(href), Some(band)) = (attrs.owned("xlink:href").filter(|h| !h.trim().is_empty()), layout.bands.get_mut(i))
            && !matches!(band.fill, Some(Fill::Drawn(_)))
        {
            band.fill = Some(Fill::Picture(href, attrs.owned("style:repeat").unwrap_or_default()));
        }
    }

    pub(super) fn end(&mut self, name: &str, at: &Range<usize>, known: &Known, parts: (&mut [Part], usize), pictures: &mut Pictures) {
        if let Some(open) = &mut self.open {
            if own_text(name) {
                open.inside = open.inside.saturating_sub(1);
            } else if name.starts_with("style:header") || name.starts_with("style:footer") {
                self.close(known, parts, pictures);
            }
            return;
        }
        match name {
            "style:background-image" => {
                if let (Some(start), Some(part)) = (self.picture.take(), parts.0.get_mut(parts.1)) {
                    part.replace(start..at.end, String::new());
                }
            }
            "style:header-style" | "style:footer-style" => self.band = None,
            "style:page-layout" => {
                if let Some((name, layout)) = self.layout.take()
                    && layout.bands.iter().any(Band::is_seen) | layout.bands.last().is_some_and(|footer| footer.height > 0.0)
                    && self.layouts.len() < MAX_LAYOUTS
                {
                    self.layouts.insert(name, layout);
                }
            }
            "style:master-page" => self.master = None,
            _ => {}
        }
    }

    /// Gives a header or footer that ends its band's look.
    fn close(&mut self, known: &Known, (parts, at): (&mut [Part], usize), pictures: &mut Pictures) {
        let (Some(open), Some(layout)) = (self.open.take(), &self.master) else { return };
        let Some(band) = layout.bands.get(usize::from(open.footer)) else { return };
        let Some((first, _)) = open.paras.first() else { return };
        let left = band.height - open.height(known);
        // where its text is taller than what its layout says, the band grows with it
        let grows = left < -1.0;
        let last = open.paras.len() - 1;
        for (i, (tag, style)) in open.paras.iter().enumerate() {
            let style = style.as_deref().unwrap_or("Standard");
            let mut put = if grows { band.of_paragraph(i == 0, i == last) } else { Vec::new() };
            let below = if open.footer && i == last { left - band.inside(0) - band.inside(1) } else { 0.0 };
            for (side, more) in band.around(i == 0, below, grows).into_iter().enumerate().filter(|(_, more)| *more >= 0.5) {
                if let Some(name) = SIDES.get(side) {
                    put.push((format!("fo:margin-{name}"), format!("{:.2}pt", known.margin(style, side) + more)));
                }
            }
            if put.is_empty() || self.made >= MAX_MADE {
                continue;
            }
            self.made += 1;
            let made = format!("{style}_band{}", self.made);
            let put = Put { attrs: put, ..Put::default() };
            let Some(new) = styled(known.para(Some(style)), style, &made, &put, parts) else { continue };
            self.new_styles.push_str(&new);
            if let Some(part) = parts.get_mut(at) {
                part.name_style(tag, &made);
            }
        }
        if grows || !band.is_seen() || self.made >= MAX_MADE || !parts.get(at).is_some_and(|part| part.names_drawings()) {
            return;
        }
        let Some(place) = layout.place(open.footer) else { return };
        let (styles, shapes) = band.drawn(place, &mut self.made, pictures);
        self.new_styles.push_str(&styles);
        if let Some(part) = parts.get_mut(at)
            && !shapes.is_empty()
        {
            part.add_child(first, "text:p", &shapes);
        }
    }
}

impl Open {
    fn start(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>) {
        if own_text(name) {
            self.inside += 1;
        } else if name == "table:table-row" {
            self.rows += 1;
        } else if name == "text:p" && self.inside == 0 && self.paras.len() < MAX_PARAS {
            self.paras.push((at.clone(), attrs.owned("text:style-name")));
        }
    }

    /// About how tall what it holds is.
    fn height(&self, known: &Known) -> f32 {
        let paras: f32 = self.paras.iter().map(|(_, style)| known.height_of(style.as_deref().unwrap_or("Standard"), LINE)).sum();
        paras + self.rows as f32 * ROW
    }
}

impl Layout {
    /// Where on the page a band is: x, y, width and height; `None` where the paper has no size.
    fn place(&self, footer: bool) -> Option<[f32; 4]> {
        let (w, h) = self.page?;
        let [top, bottom, left, right] = self.edges;
        let band = self.bands.get(usize::from(footer))?;
        let [before, after] = band.aside;
        let width = w - left - right - before - after;
        let y = if footer { h - bottom - band.height } else { top };
        (width > 0.0 && band.height > 0.0 && y > 0.0).then_some([left + before, y, width, band.height])
    }
}

impl Band {
    fn of(attrs: &Attrs, footer: bool, images: &HashMap<String, String>) -> Band {
        let length = |name: &str| attrs.length(name).filter(|v| *v >= 0.0);
        let spacing = length(if footer { "fo:margin-top" } else { "fo:margin-bottom" }).unwrap_or(0.0);
        let height = length("fo:min-height").or_else(|| length("svg:height")).unwrap_or(0.0);
        let color = || attrs.get("draw:fill-color").or_else(|| attrs.get("fo:background-color")).filter(|c| rgb(c).is_some()).map(str::to_string);
        let named = |name: &str| attrs.get(name).map(|v| format!(" {name}=\"{}\"", esc_attr(v))).unwrap_or_default();
        let fill = match attrs.get("draw:fill").map(str::trim) {
            Some("none") => None,
            Some("gradient" | "hatch") => {
                let names = ["draw:fill", "draw:fill-gradient-name", "draw:fill-hatch-name", "draw:fill-color", "draw:opacity"];
                Some(Fill::Drawn(names.iter().map(|n| named(n)).collect()))
            }
            Some("bitmap") => attrs
                .get("draw:fill-image-name")
                .and_then(|name| images.get(name))
                .map(|href| Fill::Picture(href.clone(), attrs.owned("style:repeat").unwrap_or_default())),
            Some(_) => color().map(Fill::Color),
            None => attrs.get("fo:background-color").filter(|c| rgb(c).is_some()).map(|c| Fill::Color(c.to_string())),
        };
        Band {
            fill,
            lines: SIDES.map(|side| attrs.side("fo:border", side).filter(|b| !border(b).is_none()).map(str::to_string)),
            padding: SIDES.map(|side| attrs.side("fo:padding", side).and_then(length_pt).map_or(0.0, |v| (v as f32).clamp(0.0, 200.0))),
            height: (height - spacing).max(0.0),
            aside: ["fo:margin-left", "fo:margin-right"].map(|name| length(name).unwrap_or(0.0)),
        }
    }

    /// Is there anything of it to see?
    fn is_seen(&self) -> bool {
        self.fill.is_some() || self.lines.iter().any(Option::is_some)
    }

    /// The room between the band and its text at a side: its line and what it keeps inside it.
    fn inside(&self, side: usize) -> f32 {
        let line = self.lines.get(side).and_then(Option::as_ref).and_then(|l| border(l).width).unwrap_or(0.0) as f32;
        line + self.padding.get(side).copied().unwrap_or(0.0)
    }

    /// What is added to the margins of one of its paragraphs, by [`SIDES`]: the band's own margins,
    /// what it keeps inside where its look is not the paragraph's, and `below` what is left of it.
    fn around(&self, first: bool, below: f32, grows: bool) -> [f32; 4] {
        let inside = |side: usize| if grows { 0.0 } else { self.inside(side) };
        let [before, after] = self.aside;
        [if first { inside(0) } else { 0.0 }, below, before + inside(2), after + inside(3)]
    }

    /// The attributes that give one of its paragraphs the look.
    fn of_paragraph(&self, first: bool, last: bool) -> Vec<(String, String)> {
        let mut put = Vec::new();
        if let Some(Fill::Color(color)) = &self.fill {
            put.push(("fo:background-color".to_string(), color.clone()));
        }
        for (i, side) in SIDES.iter().enumerate() {
            let has = match i {
                0 => first,
                1 => last,
                _ => true,
            };
            if let (true, Some(Some(line)), Some(room)) = (has, self.lines.get(i), self.padding.get(i)) {
                put.push((format!("fo:border-{side}"), scaled(line, 1.0 / 3.0).unwrap_or_else(|| line.clone())));
                put.push((format!("fo:padding-{side}"), format!("{room:.2}pt")));
            }
        }
        put
    }

    /// Its look as shapes behind the text at `place`: their styles, and the shapes.
    fn drawn(&self, place: [f32; 4], made: &mut usize, pictures: &mut Pictures) -> (String, String) {
        let [x, y, w, h] = place;
        let (mut styles, mut shapes) = (String::new(), String::new());
        let mut add = |look: &str, element: &str, [x, y, w, h]: [f32; 4], child: &str| {
            *made += 1;
            let name = format!("Band_{made}");
            styles.push_str(&format!(
                "<style:style style:name=\"{name}\" style:family=\"graphic\"><style:graphic-properties style:wrap=\"run-through\" \
                 style:run-through=\"background\" style:horizontal-pos=\"from-left\" style:horizontal-rel=\"page\" style:vertical-pos=\"from-top\" \
                 style:vertical-rel=\"page\" fo:margin-left=\"0pt\" fo:margin-right=\"0pt\" fo:margin-top=\"0pt\" fo:margin-bottom=\"0pt\"{look}/></style:style>"
            ));
            shapes.push_str(&format!(
                "<{element} text:anchor-type=\"paragraph\" draw:style-name=\"{name}\" svg:x=\"{x:.2}pt\" svg:y=\"{y:.2}pt\" svg:width=\"{w:.2}pt\" \
                 svg:height=\"{h:.2}pt\">{child}</{element}>"
            ));
        };
        match &self.fill {
            Some(Fill::Color(color)) => {
                add(&format!(" draw:stroke=\"none\" draw:fill=\"solid\" draw:fill-color=\"{color}\""), "draw:rect", place, "");
            }
            Some(Fill::Drawn(look)) => add(&format!(" draw:stroke=\"none\"{look}"), "draw:rect", place, ""),
            Some(Fill::Picture(href, repeat)) => {
                if let Some((clip, size)) = pictures(href).and_then(|bytes| shown_of(&bytes, repeat, w, h)) {
                    let image = format!(
                        "<draw:image xlink:href=\"{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                        esc_attr(href)
                    );
                    add(&format!(" fo:border=\"none\" fo:padding=\"0pt\"{clip}"), "draw:frame", [x, y, size.0, size.1], &image);
                }
            }
            None => {}
        }
        for (i, line) in self.lines.iter().enumerate() {
            let Some(line) = line.as_ref().map(|l| border(l)) else { continue };
            let width = line.width.unwrap_or(0.75).clamp(0.05, 12.0) as f32;
            let look = format!(" draw:stroke=\"none\" draw:fill=\"solid\" draw:fill-color=\"#{:06x}\"", line.color.unwrap_or(0));
            let third = width / 3.0;
            let strokes = if line.style == "double" { vec![(0.0, third), (2.0 * third, third)] } else { vec![(0.0, width)] };
            for (from, width) in strokes {
                let at = match i {
                    0 => [x, y + from, w, width],
                    1 => [x, y + h - from - width, w, width],
                    2 => [x + from, y, width, h],
                    _ => [x + w - from - width, y, width, h],
                };
                add(&look, "draw:rect", at, "");
            }
        }
        (styles, shapes)
    }
}

/// How a picture that fills a band `w` by `h` points is shown: the attribute that cuts it, and the
/// size of what is left; `None` for a small tile, which would be needed many times.
fn shown_of(bytes: &[u8], repeat: &str, w: f32, h: f32) -> Option<(String, (f32, f32))> {
    if repeat == "stretch" {
        return Some((String::new(), (w, h)));
    }
    let (across, down) = picture::dimensions(bytes)?;
    let (wide, tall) = picture::natural_size(bytes, across, down);
    let once = repeat == "no-repeat";
    if !once && (tall + 0.5 < h || (wide + 0.5 < w && wide > THIN)) {
        return None;
    }
    let size = (if wide <= THIN && !once { w } else { wide.min(w) }, tall.min(h));
    let cut = |whole: f32, shown: f32| (whole - shown).max(0.0);
    Some((format!(" fo:clip=\"rect(0pt, {:.2}pt, {:.2}pt, 0pt)\"", cut(wide, size.0), cut(tall, size.1)), size))
}
