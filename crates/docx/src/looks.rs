//! What the pictures of a package are drawn with besides their pixels: the line around a picture,
//! its effects, the shape it is cut to (its shape properties, `pic:spPr`, ECMA-376 Part 1
//! §20.2.2.6).
//!
//! The shared reader and writer know the place, the turn and the soft edges of those properties,
//! and so a picture lost its border by being saved. They are read here from the markup, which the
//! shared reader gets with a number in their place, as the radius of the picture's soft edges
//! ([`mark`]); what is written gets the same numbers, and the properties back in their place
//! ([`restore`]).
//!
//! The properties of a picture are kept as they were read, colours by their names and all, when
//! some of them draw something. Those that refer to another part aren't, nor those of a strict
//! package, whose values are written in another way.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use craft_drawingml::color::{ColorScheme, Rgba};
use craft_drawingml::part::NoSource;
use craft_drawingml::style::{
    ColorRef, Compound, Dash, Fill as DmlFill, Gradient as DmlGradient, GradientFlip as DmlFlip, GradientShape, LineCap as DmlCap,
    LineJoin as DmlJoin,
};
use craft_drawingml::{read, xmlx};
use craft_xml::{El, Local};
use wordcraft_doc::connector::LineCap;
use wordcraft_doc::effects::{Glow, Shadow, ShapeEffects};
use wordcraft_doc::fill::{Fill, Gradient, GradientFlip, GradientKind, PathShape};
use wordcraft_doc::line_dash::{DASH_PERCENT, LineDash};
use wordcraft_doc::picture_look::{LineCompound, LineJoin, LookMarkup, PictureLook};
use wordcraft_doc::props::Rgb;
use wordcraft_doc::wordart::GradStop;

use crate::presets::{self, Edit, Kind, Tag, Tags};
use crate::scheme::DML;

/// The longest shape properties kept of one picture, bytes.
const MAX_LOOK_BYTES: usize = 64 * 1024;
/// The shared model's largest radius of a picture's soft edges, EMU: as many looks as there can be.
const MAX_LOOKS: usize = 1_270_000;
/// The width of a line whose markup gives none, points (`a:ln/@w` is 9,525 EMU).
const DEFAULT_WIDTH: f64 = 0.75;
/// English Metric Units in a point.
const EMU: f32 = 12_700.0;

/// The look of one of the pictures being read.
pub(crate) enum Kept {
    /// As the markup has it: what its colours are is known once the theme is read.
    Markup(LookMarkup),
    /// That of a document put in its place (an alternative format chunk).
    Look(Arc<PictureLook>),
}

/// The looks of the pictures being read; a picture's number is its place here, from 1 on.
pub(crate) type Keeps = RefCell<Vec<Kept>>;

/// The number that a picture with `look` carries, which `keeps` holds from now on.
pub(crate) fn keep(keeps: &Keeps, look: Kept) -> Option<u32> {
    let mut keeps = keeps.borrow_mut();
    if keeps.len() >= MAX_LOOKS {
        return None;
    }
    keeps.push(look);
    u32::try_from(keeps.len()).ok()
}

/// `text`, some markup, with a number in place of the shape properties of each picture that has
/// some, which `keeps` then holds. `None` when no picture has any.
pub(crate) fn mark(text: &str, keeps: &Keeps) -> Option<String> {
    if !text.contains("pic:spPr") {
        return None;
    }
    let budget = Cell::new(xmlx::MAX_COPIED_NS_BYTES);
    let mut edit = Edit::new(text);
    let mut scope = Scope::default();
    let mut tags = Tags { text, at: 0 };
    while let Some(tag) = tags.next() {
        scope.pass(&tag);
        if (tag.prefix, tag.name, tag.kind) != ("pic", "spPr", Kind::Open) {
            continue;
        }
        let Some(properties) = Properties::read(&mut tags) else { break };
        let Properties { place, effects, close } = &properties;
        let look = text.get(tag.start..close.end).and_then(|raw| look_markup(raw, &scope.declarations(), &budget));
        scope.pass(close);
        let number = look.and_then(|look| keep(keeps, Kept::Markup(look)));
        if number.is_none() && !effects {
            continue;
        }
        let place = place.and_then(|(start, end)| text.get(start..end)).unwrap_or("");
        let number = number.map_or_else(String::new, |n| format!(r#"<a:effectLst xmlns:a="{DML}"><a:softEdge rad="{n}"/></a:effectLst>"#));
        edit.replace(tag.end, close.start, &format!("{place}{number}"));
    }
    edit.finish()
}

/// Where the parts of a picture's shape properties are.
struct Properties<'a> {
    /// Its place and size (`a:xfrm`).
    place: Option<(usize, usize)>,
    /// Whether they have effects, which the shared reader reads.
    effects: bool,
    close: Tag<'a>,
}

impl<'a> Properties<'a> {
    /// The properties that `tags` is just inside of, up to where they end.
    fn read(tags: &mut Tags<'a>) -> Option<Properties<'a>> {
        let (mut place, mut effects, mut depth) = (None, false, 0usize);
        for tag in tags {
            if depth == 0 && tag.kind == Kind::Close {
                return Some(Properties { place, effects, close: tag });
            }
            if depth == 0 && tag.name == "xfrm" {
                place = Some((tag.start, tag.end));
            }
            effects |= tag.name == "effectLst";
            match tag.kind {
                Kind::Open => depth += 1,
                Kind::Close => depth -= 1,
                Kind::Empty => {}
            }
            if depth == 0
                && tag.name == "xfrm"
                && let Some((_, end)) = &mut place
            {
                *end = tag.end;
            }
        }
        None
    }
}

/// The namespaces declared around the tag a scan is at.
#[derive(Default)]
struct Scope<'a> {
    depth: usize,
    /// How deep, the attribute (`xmlns:a`) and the namespace of each declaration.
    declared: Vec<(usize, &'a str, &'a str)>,
}

impl<'a> Scope<'a> {
    fn pass(&mut self, tag: &Tag<'a>) {
        match tag.kind {
            Kind::Open => {
                self.depth += 1;
                if tag.declares() {
                    let declared = tag.attrs().filter(|(key, _)| key.starts_with("xmlns"));
                    self.declared.extend(declared.map(|(key, uri)| (self.depth, key, uri)));
                }
            }
            Kind::Close => {
                self.declared.truncate(self.declared.iter().rposition(|(depth, ..)| *depth < self.depth).map_or(0, |last| last + 1));
                self.depth = self.depth.saturating_sub(1);
            }
            Kind::Empty => {}
        }
    }

    /// What each prefix means here, as the attributes that declare them.
    fn declarations(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (_, key, uri) in self.declared.iter().rev() {
            // (An escaped name would be escaped again.)
            if !uri.contains('&') && out.iter().all(|(known, _)| known != key) {
                out.push((key.to_string(), uri.to_string()));
            }
        }
        out
    }
}

/// What `raw`, the shape properties of a picture, draws it with, in a part with these namespace
/// declarations. `None` when that is only the picture itself.
fn look_markup(raw: &str, declarations: &[(String, String)], budget: &Cell<usize>) -> Option<LookMarkup> {
    let properties = xmlx::parse(raw.as_bytes()).ok()?;
    let namespace = |el: &El| {
        let key = if el.prefix().is_empty() { "xmlns".to_string() } else { format!("xmlns:{}", el.prefix()) };
        let outer = declarations.iter().find(|(known, _)| *known == key).map(|(_, uri)| uri.as_str());
        el.attr(&key).or_else(|| properties.attr(&key)).or(outer).map(str::to_string)
    };
    // What is written has `a` for DrawingML already.
    let mut needed: Vec<(String, String)> = xmlx::ns_decls(&properties);
    needed.extend(declarations.iter().filter(|(key, _)| !properties.has_attr(key)).cloned());
    needed.retain(|(key, uri)| !(key == "xmlns:a" && uri == DML));

    let mut out = LookMarkup::default();
    let mut drawn = false;
    for part in properties.elements() {
        let (slot, draws) = match part.local() {
            "prstGeom" => (&mut out.shape, part.attr_local("prst") != Some("rect")),
            "custGeom" => (&mut out.shape, true),
            "noFill" => (&mut out.fill, false),
            "solidFill" | "gradFill" | "pattFill" => (&mut out.fill, true),
            "ln" => (&mut out.line, !matches!(read::line(&mut NoSource, part).fill, None | Some(DmlFill::None))),
            "effectLst" | "effectDag" => (&mut out.effects, part.elements().next().is_some()),
            "scene3d" | "sp3d" => (&mut out.rest, true),
            "extLst" => (&mut out.rest, false),
            _ => continue,
        };
        if namespace(part).as_deref() == Some(DML) && !xmlx::has_rel_refs(part) {
            slot.push_str(&xmlx::keep_with(part, &[&needed], Some(budget)));
            drawn |= draws;
        }
    }
    (drawn && out.len() <= MAX_LOOK_BYTES).then_some(out)
}

/// The looks that `keeps` holds, their colours those of a document with this theme (its twelve
/// colours, from Dark 1 on).
pub(crate) fn resolved(keeps: Vec<Kept>, theme: &[craft_wordmodel::props::Rgb]) -> Vec<Arc<PictureLook>> {
    let color = |i: usize| theme.get(i).map_or(Rgba::BLACK, |c| Rgba { r: c.0, g: c.1, b: c.2, a: u8::MAX });
    let theme = ColorScheme::new("", std::array::from_fn(color));
    let look = |kept| match kept {
        Kept::Look(look) => look,
        Kept::Markup(markup) => Arc::new(look_of(markup, &theme)),
    };
    keeps.into_iter().map(look).collect()
}

/// What `markup` draws a picture with, in a document whose theme has these colours.
fn look_of(markup: LookMarkup, theme: &ColorScheme) -> PictureLook {
    let element = |piece: &str| if piece.is_empty() { None } else { xmlx::parse(piece.as_bytes()).ok() };
    let mut look = PictureLook::default();
    if let Some(line) = element(&markup.line).map(|ln| read::line(&mut NoSource, &ln)) {
        look.line = line.fill.as_ref().and_then(|fill| fill_of(fill, theme));
        look.width = line.width.unwrap_or(DEFAULT_WIDTH) as f32;
        look.dash = match &line.dash {
            Some(Dash::Preset { name }) => LineDash::from_ooxml(name),
            Some(Dash::Custom { pattern }) => LineDash::Custom(pattern.iter().map(|(dash, space)| (dash_units(*dash), dash_units(*space))).collect()),
            None => LineDash::Solid,
        };
        look.cap = match line.cap {
            Some(DmlCap::Square) => LineCap::Square,
            Some(DmlCap::Round) => LineCap::Round,
            Some(DmlCap::Flat) | None => LineCap::Flat,
        };
        look.join = match line.join {
            Some(DmlJoin::Round) | None => LineJoin::Round,
            Some(DmlJoin::Bevel) => LineJoin::Bevel,
            Some(DmlJoin::Miter) => LineJoin::Miter,
        };
        look.compound = match line.compound {
            Some(Compound::Single) | None => LineCompound::Single,
            Some(Compound::Double) => LineCompound::Double,
            Some(Compound::ThickThin) => LineCompound::ThickThin,
            Some(Compound::ThinThick) => LineCompound::ThinThick,
            Some(Compound::Triple) => LineCompound::Triple,
        };
    }
    look.fill = element(&markup.fill).and_then(|fill| read::fill_el(&mut NoSource, &fill)).and_then(|fill| fill_of(&fill, theme));
    if let Some(effects) = element(&markup.effects).filter(|e| e.is(Local("effectLst"))).map(|e| read::effects(&e)) {
        look.effects = ShapeEffects {
            // (One laid on the ground is drawn nowhere near: better none.)
            shadow: effects.outer_shadow.filter(stands).map(|s| {
                let (color, transparency) = rgb(&s.color, theme);
                Shadow { color, transparency, blur: s.blur as f32, distance: s.dist as f32, angle: s.dir as f32, rot_with_shape: s.rotate_with_shape }
            }),
            glow: effects.glow.map(|g| {
                let (color, transparency) = rgb(&g.color, theme);
                Glow { color, size: g.radius as f32, transparency }
            }),
            soft_edge: effects.soft_edge.map(|radius| radius as f32),
        }
        .sanitized();
    }
    look.shape = presets::first_preset(&markup.shape).filter(|preset| preset.name != "rect");
    look.markup = markup;
    look
}

/// Whether a shadow is the picture's outline as it is, not one scaled or slanted to lie on the
/// ground.
fn stands(shadow: &craft_drawingml::style::Shadow) -> bool {
    let whole = |scale: f64| (0.8..=1.2).contains(&scale);
    whole(shadow.sx) && whole(shadow.sy) && shadow.kx.abs() < 1.0 && shadow.ky.abs() < 1.0
}

/// A length of a dash, times the line's width, in the units of [`LineDash::Custom`].
fn dash_units(times: f64) -> u32 {
    (times * f64::from(DASH_PERCENT)).round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// `color` in a document with this theme, and how transparent it is, percent.
fn rgb(color: &ColorRef, theme: &ColorScheme) -> (Rgb, f32) {
    let c = color.resolve(theme, None);
    (Rgb(c.r, c.g, c.b), (100.0 - color.alpha() * 100.0) as f32)
}

/// What `fill` paints with in a document with this theme, a pattern in the colour of its lines;
/// `None` for what can't be seen, and for a fill that comes from elsewhere.
fn fill_of(fill: &DmlFill, theme: &ColorScheme) -> Option<Fill> {
    let solid = |color: &ColorRef| {
        let (color, transparency) = rgb(color, theme);
        (transparency < 100.0).then_some(Fill::Solid { color, transparency })
    };
    match fill {
        DmlFill::Solid { color } => solid(color),
        DmlFill::Gradient(gradient) => Fill::Gradient(Arc::new(gradient_of(gradient, theme))).sanitized(),
        DmlFill::Pattern(pattern) => solid(&pattern.fg),
        DmlFill::None | DmlFill::Picture(_) | DmlFill::Group | DmlFill::Background => None,
    }
}

fn gradient_of(gradient: &DmlGradient, theme: &ColorScheme) -> Gradient {
    let percent = |insets: [f64; 4]| insets.map(|v| (v * 100.0) as f32);
    let stops = gradient.sorted_stops().into_iter().map(|stop| {
        let (color, transparency) = rgb(&stop.color, theme);
        GradStop { pos: (stop.pos * 100.0) as f32, color, transparency }
    });
    Gradient {
        stops: stops.collect(),
        kind: match &gradient.shape {
            Some(GradientShape::Linear { angle, scaled }) => GradientKind::Linear { angle: *angle as f32, scaled: *scaled },
            Some(GradientShape::Path { path, focus }) => {
                let shape = match path.as_str() {
                    "circle" => PathShape::Circle,
                    "rect" => PathShape::Rect,
                    _ => PathShape::Shape,
                };
                GradientKind::Path { shape, focus: percent(*focus) }
            }
            None => GradientKind::Linear { angle: 0.0, scaled: false },
        },
        tile: (gradient.tile != [0.0; 4]).then(|| percent(gradient.tile)),
        rot_with_shape: gradient.rotate_with_shape.unwrap_or(true),
        flip: match gradient.flip {
            None | Some(DmlFlip::None) => GradientFlip::None,
            Some(DmlFlip::X) => GradientFlip::X,
            Some(DmlFlip::Y) => GradientFlip::Y,
            Some(DmlFlip::Xy) => GradientFlip::Xy,
        },
    }
}

/// A package just written with the looks of its pictures, `looks` by their numbers.
pub(crate) fn restore_package(bytes: Vec<u8>, looks: &[Arc<PictureLook>]) -> Vec<u8> {
    use craft_zip::Compression;

    if looks.is_empty() {
        return bytes;
    }
    let compression = |stored| if stored { Compression::Stored } else { Compression::Deflated };
    presets::changed_package(&bytes, |text| restore(text, looks), compression).unwrap_or(bytes)
}

/// `text`, some markup just written, with the shape properties of the pictures that carry the
/// number of one of `looks`. `None` when none does.
pub(crate) fn restore(text: &str, looks: &[Arc<PictureLook>]) -> Option<String> {
    if looks.is_empty() || !text.contains("softEdge") {
        return None;
    }
    let mut edit = Edit::new(text);
    let mut tags = Tags { text, at: 0 };
    while let Some(tag) = tags.next() {
        if (tag.prefix, tag.name, tag.kind) != ("pic", "spPr", Kind::Open) {
            continue;
        }
        // The writer's rectangle, then the number.
        let (mut start, mut look) = (tag.end, None);
        for inner in tags.by_ref() {
            match (inner.name, inner.kind) {
                ("spPr", Kind::Close) => break,
                ("prstGeom", Kind::Open) => start = inner.start,
                ("softEdge", Kind::Empty) => {
                    let number = inner.attr("rad").and_then(|n| n.parse::<usize>().ok());
                    look = number.and_then(|n| n.checked_sub(1)).and_then(|i| looks.get(i));
                }
                ("effectLst", Kind::Close) => {
                    if let Some(look) = look.take() {
                        edit.replace(start, inner.end, &properties(look));
                    }
                }
                _ => {}
            }
        }
    }
    edit.finish()
}

/// The shape properties of a picture with `look`, after its place: what they were read from, and
/// for what was changed since, what is drawn.
fn properties(look: &PictureLook) -> String {
    let markup = &look.markup;
    let part = |kept: &str, new: &dyn Fn() -> String| if kept.is_empty() { new() } else { kept.to_string() };
    let shape = part(&markup.shape, &|| {
        look.shape.as_ref().map_or_else(|| r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.to_string(), |p| presets::preset_geometry("a", p))
    });
    let fill = part(&markup.fill, &|| look.fill.as_ref().map(solid_fill).unwrap_or_default());
    let line = part(&markup.line, &|| line(look));
    let effects = part(&markup.effects, &|| effects(&look.effects));
    [&shape, &fill, &line, &effects, &markup.rest].into_iter().map(String::as_str).collect()
}

fn emu(points: f32) -> i64 {
    if points.is_finite() { (points * EMU).round() as i64 } else { 0 }
}

fn color(Rgb(r, g, b): Rgb, transparency: f32) -> String {
    let hex = format!("{r:02X}{g:02X}{b:02X}");
    let opacity = ((100.0 - transparency.clamp(0.0, 100.0)) * 1000.0).round() as i64;
    if opacity == 100_000 {
        format!(r#"<a:srgbClr val="{hex}"/>"#)
    } else {
        format!(r#"<a:srgbClr val="{hex}"><a:alpha val="{opacity}"/></a:srgbClr>"#)
    }
}

/// The `a:solidFill` of `fill`: that is all the program gives a picture itself.
fn solid_fill(fill: &Fill) -> String {
    let transparency = if let Fill::Solid { transparency, .. } = fill { *transparency } else { 0.0 };
    format!("<a:solidFill>{}</a:solidFill>", color(fill.main_color(), transparency))
}

/// The `a:ln` of a look; none for one without a line, which a picture hasn't either.
fn line(look: &PictureLook) -> String {
    let Some(fill) = &look.line else { return String::new() };
    let dash = match (&look.dash, look.dash.ooxml()) {
        (LineDash::Solid, _) => String::new(),
        (_, Some(name)) => format!(r#"<a:prstDash val="{name}"/>"#),
        (LineDash::Custom(stops), None) => {
            let stops: String = stops.iter().map(|(dash, space)| format!(r#"<a:ds d="{dash}" sp="{space}"/>"#)).collect();
            format!("<a:custDash>{stops}</a:custDash>")
        }
        (_, None) => String::new(),
    };
    let join = match look.join {
        LineJoin::Round => "<a:round/>",
        LineJoin::Bevel => "<a:bevel/>",
        LineJoin::Miter => r#"<a:miter lim="800000"/>"#,
    };
    let (cap, compound, width) = (look.cap.ooxml(), look.compound.ooxml(), emu(look.line_width()));
    format!(r#"<a:ln w="{width}" cap="{cap}" cmpd="{compound}">{}{dash}{join}</a:ln>"#, solid_fill(fill))
}

/// The `a:effectLst` of these effects, in the order of the schema; none for none.
fn effects(effects: &ShapeEffects) -> String {
    let effects = effects.sanitized();
    let mut out = String::new();
    if let Some(glow) = effects.glow {
        out.push_str(&format!(r#"<a:glow rad="{}">{}</a:glow>"#, emu(glow.size), color(glow.color, glow.transparency)));
    }
    if let Some(shadow) = effects.shadow {
        out.push_str(&format!(
            r#"<a:outerShdw blurRad="{}" dist="{}" dir="{}" algn="ctr" rotWithShape="{}">{}</a:outerShdw>"#,
            emu(shadow.blur),
            emu(shadow.distance),
            (shadow.angle * 60_000.0).round() as i64,
            u8::from(shadow.rot_with_shape),
            color(shadow.color, shadow.transparency)
        ));
    }
    if let Some(radius) = effects.soft_edge {
        out.push_str(&format!(r#"<a:softEdge rad="{}"/>"#, emu(radius)));
    }
    if out.is_empty() { out } else { format!("<a:effectLst>{out}</a:effectLst>") }
}

#[cfg(test)]
mod tests;
