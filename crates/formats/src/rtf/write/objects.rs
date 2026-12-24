//! Pictures, shapes, text boxes and groups of them.
//!
//! A picture in the line is a `\pict`. Everything else is a shape (`\shp`): its place in words of
//! its own and all the rest in named properties, those of the drawings of Office (MS-ODRAW).

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::Arc;

use wordcraft_doc::connector::{ArrowKind, ArrowSize, ArrowStyle, ShapeExtra};
use wordcraft_doc::fill::{Fill, GradientKind};
use wordcraft_doc::freeform::Freeform;
use wordcraft_doc::line_dash::LineDash;
use wordcraft_doc::para::{Anchor, Float, FloatAlign, GroupChild, ShapeKind, Wrap, WrapText};
use wordcraft_doc::props::{Rgb, TextVert, VAlign};
use wordcraft_doc::{InlineObject, PartKind, TEXT_BOX_INSET, TextBody};

use super::{End, Writer, esc, media, names, twips};

/// The units of a drawing in a point, of its angles in a degree, and the whole of a share.
const EMUS: f64 = 12_700.0;
const ONE: f64 = 65_536.0;
/// The type of a shape that is a picture.
const PICTURE: u32 = 75;
/// Most pictures and shapes in groups in groups.
const MAX_GROUPS: usize = 8;
/// The number of the first shape, less one.
const FIRST_SHAPE: usize = 1025;
/// A shape's points are kept in the units of its frame, this many a point.
const FINE: f32 = 20.0;
/// Letters that are a shape, drawn as wide as it is.
const TEXT_SHAPE: u32 = 136;
/// How round the corners are of a shape that does not say it, in hundred thousandths of its side.
const CORNER: u32 = 16_667;

fn emus(points: f32) -> i64 {
    if points.is_finite() { (f64::from(points.clamp(-31_680.0, 31_680.0)) * EMUS).round() as i64 } else { 0 }
}

/// A colour as a property has it.
pub(super) fn colorref(c: Rgb) -> i64 {
    i64::from(c.0) | i64::from(c.1) << 8 | i64::from(c.2) << 16
}

/// The properties of a shape, as they are put together.
#[derive(Default)]
struct Props(String);

impl Props {
    fn number(&mut self, name: &str, value: i64) {
        self.text(name, &value.to_string());
    }
    fn switch(&mut self, name: &str, on: bool) {
        self.number(name, i64::from(on));
    }
    /// `value` is RTF already.
    fn text(&mut self, name: &str, value: &str) {
        // Writing to a String never fails.
        let _ = write!(self.0, "{{\\sp{{\\sn {name}}}{{\\sv {value}}}}}");
    }
}

/// How a picture is kept, its bytes, and its size in the units of its kind.
struct Picture<'a> {
    word: &'static str,
    data: Cow<'a, [u8]>,
    size: (i64, i64),
}

/// Most pixels of a picture that is made one of another kind, and most bytes that may take.
const MAX_PIXELS: u64 = 100_000_000;
const MAX_DECODED: u64 = 512 << 20;

/// A picture of a kind RTF does not have (GIF, BMP, TIFF, WebP…) as a PNG.
fn to_png(data: &[u8]) -> Option<(Vec<u8>, (u32, u32))> {
    let reader = || image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok();
    let (w, h) = reader()?.into_dimensions().ok()?;
    if u64::from(w).saturating_mul(u64::from(h)) > MAX_PIXELS {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(MAX_DECODED);
    let mut reader = reader()?;
    reader.limits(limits);
    let mut out = Vec::new();
    reader.decode().ok()?.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some((out, (w, h)))
}

fn pixels(data: &[u8]) -> (i64, i64) {
    wordcraft_geom::picture::dimensions(data).map_or((1, 1), |(w, h)| (i64::from(w), i64::from(h)))
}

/// `data`, a picture of the document of the kind `ext`, to be shown `w` by `h`.
fn picture<'a>(data: &'a [u8], ext: &str, (w, h): (f32, f32)) -> Option<Picture<'a>> {
    let hundredths = |points: f32| (f64::from(points) * 2540.0 / 72.0).round() as i64;
    let size = (hundredths(w), hundredths(h));
    let found = match ext {
        "png" => Picture { word: "pngblip", data: data.into(), size: pixels(data) },
        "jpg" | "jpeg" => Picture { word: "jpegblip", data: data.into(), size: pixels(data) },
        // what it is says its start: a file may call one by the name of the other
        "emf" | "wmf" if data.starts_with(&[1, 0, 0, 0]) => Picture { word: "emfblip", data: data.into(), size },
        "emf" | "wmf" => {
            // RTF has it without the header that says its size
            let data = if data.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) { data.get(22..)? } else { data };
            Picture { word: "wmetafile8", data: data.into(), size }
        }
        _ => {
            let (data, (w, h)) = to_png(data)?;
            Picture { word: "pngblip", data: data.into(), size: (i64::from(w), i64::from(h)) }
        }
    };
    (!found.data.is_empty()).then_some(found)
}

/// A shape to write: what it is, how big and where, its properties, its text.
struct Drawn<'a> {
    kind: u32,
    size: (f32, f32),
    float: &'a Float,
    props: Props,
    story: Option<u32>,
}

impl Writer<'_> {
    /// The group of a picture shown `w` by `h`, of which `crop` is cut off.
    pub(super) fn pict(&mut self, key: &str, (w, h): (f32, f32), crop: [f32; 4], alt: &str) -> Option<String> {
        let doc = self.doc;
        let bytes: &Arc<Vec<u8>> = media(doc, key)?;
        let ext = key.rsplit_once('.').map_or("", |(_, ext)| ext).to_ascii_lowercase();
        let [left, top, right, bottom] = crop.map(|c| if c.is_finite() { c.clamp(-0.95, 0.95) } else { 0.0 });
        // its size is that of the whole picture
        let (whole_w, whole_h) = (w / (1.0 - left - right).max(0.05), h / (1.0 - top - bottom).max(0.05));
        let picture = picture(bytes, &ext, (whole_w, whole_h))?;
        let mut out = String::with_capacity(picture.data.len() * 2 + picture.data.len() / 32 + 256);
        out.push_str("{\\pict");
        if !alt.is_empty() {
            let _ = write!(out, "{{\\*\\picprop{{\\sp{{\\sn wzDescription}}{{\\sv {}}}}}}}", esc(alt));
        }
        // one that is cut is said half as large and shown at twice that: LibreOffice takes what is
        // cut from the size only where the scale is not 100
        let cut = [left, top, right, bottom].iter().any(|cut| *cut != 0.0);
        let (scale, share) = if cut { (200, 0.5) } else { (100, 1.0) };
        let (whole_w, whole_h) = (whole_w * share, whole_h * share);
        let _ = write!(out, "\\picscalex{scale}\\picscaley{scale}");
        for (word, cut) in [("piccropl", left * whole_w), ("piccropr", right * whole_w), ("piccropt", top * whole_h), ("piccropb", bottom * whole_h)]
        {
            let _ = write!(out, "\\{word}{}", twips(cut));
        }
        let (pw, ph) = picture.size;
        let _ = writeln!(out, "\\picw{pw}\\pich{ph}\\picwgoal{}\\pichgoal{}\\{}", twips(whole_w), twips(whole_h), picture.word);
        for line in picture.data.chunks(64) {
            for byte in line {
                let _ = write!(out, "{byte:02x}");
            }
            out.push('\n');
        }
        out.push('}');
        Some(out)
    }

    /// A drawing where it is anchored. A chart or a diagram has no place in RTF.
    pub(super) fn drawing(&mut self, object: &InlineObject, words: &str) {
        if let InlineObject::Image { media, w, h, alt, float, crop, .. } = object
            && float.wrap == Wrap::Inline
            && float.rot == 0.0
            && !float.flip_h
            && !float.flip_v
        {
            if let Some(pict) = self.pict(media, (*w, *h), *crop, alt) {
                self.out.push_str(&format!("{{{words}{pict}}}"));
            }
            return;
        }
        if let Some(shape) = self.shape_of(object, 0) {
            self.out.push_str(&format!("{{{words}{shape}}}"));
        }
    }

    /// The `\shp`, or the `\shpgrp`, of an object that may be in `depth` groups.
    fn shape_of(&mut self, object: &InlineObject, depth: usize) -> Option<String> {
        match object {
            InlineObject::Image { media, w, h, alt, float, crop, .. } => {
                let mut props = Props::default();
                let pict = self.pict(media, (*w, *h), [0.0; 4], "")?;
                for (name, cut) in ["cropFromLeft", "cropFromTop", "cropFromRight", "cropFromBottom"].into_iter().zip(crop) {
                    if *cut != 0.0 {
                        props.number(name, (f64::from(*cut) * ONE).round() as i64);
                    }
                }
                props.text("pib", &pict);
                props.switch("fLine", false);
                props.switch("fFilled", false);
                let alt = if alt.is_empty() { &float.alt.text } else { alt };
                describe(alt, &mut props);
                Some(self.shp(Drawn { kind: PICTURE, size: (*w, *h), float: &self.on_paper(float, (*w, *h)), props, story: None }, None))
            }
            InlineObject::Shape { kind, w, h, fill, stroke, stroke_width, float, story, freeform, extra, .. } => {
                let mut props = Props::default();
                let number = geometry(*kind, (*w, *h), freeform.as_deref(), extra, &mut props);
                fill_props(fill.as_ref(), &mut props);
                line_props(*stroke, *stroke_width, extra, &mut props);
                describe(&float.alt.text, &mut props);
                let story = story.filter(|id| self.doc.parts.contains_key(id));
                if let Some(body) = story.and_then(|id| self.doc.parts.get(&id)).filter(|p| p.kind == PartKind::TextBox).map(|p| &p.body) {
                    text_props(body, &mut props);
                }
                Some(self.shp(Drawn { kind: number, size: (*w, *h), float, props, story }, None))
            }
            InlineObject::Group { w, h, float, ch_w, ch_h, children, .. } if depth < MAX_GROUPS => {
                let mut props = Props::default();
                for (name, at) in [("groupLeft", 0.0), ("groupTop", 0.0), ("groupRight", *ch_w), ("groupBottom", *ch_h)] {
                    props.number(name, twips(at));
                }
                describe(&float.alt.text, &mut props);
                let members: String = children.iter().filter_map(|child| self.member(child, depth + 1)).collect();
                Some(self.shp(Drawn { kind: 0, size: (*w, *h), float, props, story: None }, Some(&members)))
            }
            _ => None,
        }
    }

    /// A member of a group, whose place is in the units of the group.
    fn member(&mut self, child: &GroupChild, depth: usize) -> Option<String> {
        let (w, h, _) = child.obj.frame()?;
        let place = [("relLeft", child.x), ("relTop", child.y), ("relRight", child.x + w), ("relBottom", child.y + h)];
        let mut props = Props::default();
        for (name, at) in place {
            props.number(name, twips(at));
        }
        let shape = self.shape_of(&child.obj, depth)?;
        // the words of a place are not for a member: LibreOffice goes by them and draws it smaller
        let (head, rest) = shape.split_once("\\shpleft")?;
        let (_, rest) = rest.split_once("\\shplid")?;
        let (number, rest) = rest.split_at(rest.find('{')?);
        Some(format!("{head}\\shplid{number}{}{rest}", props.0))
    }

    /// Where a drawing stands from its anchor. For one that is aligned with it, where that puts
    /// it: LibreOffice does not align a picture.
    fn place(&self, float: &Float, (w, h): (f32, f32)) -> (f32, f32) {
        let s = self.section;
        let across = match float.h_rel {
            Anchor::Page => s.page_w,
            Anchor::Column | Anchor::Paragraph | Anchor::Character => self.width,
            Anchor::LeftMargin | Anchor::InsideMargin => s.margin_left,
            Anchor::RightMargin | Anchor::OutsideMargin => s.margin_right,
            _ => s.text_width(),
        };
        let down = match float.v_rel {
            Anchor::Page => s.page_h,
            Anchor::Margin => s.page_h - s.margin_top - s.margin_bottom,
            Anchor::TopMargin | Anchor::InsideMargin => s.margin_top,
            Anchor::BottomMargin | Anchor::OutsideMargin => s.margin_bottom,
            _ => h,
        };
        let at = |align: Option<FloatAlign>, offset: f32, room: f32| match align {
            None => offset,
            Some(FloatAlign::Start | FloatAlign::Inside) => 0.0,
            Some(FloatAlign::Center) => room / 2.0,
            Some(FloatAlign::End | FloatAlign::Outside) => room,
        };
        (at(float.h_align, float.x, across - w), at(float.v_align, float.y, down - h))
    }

    /// Where a picture stands, from the edges of the paper when it does from a margin that no word
    /// of a place is for ([`place_words`]).
    fn on_paper<'f>(&self, float: &'f Float, size: (f32, f32)) -> Cow<'f, Float> {
        let s = self.section;
        let across = match float.h_rel {
            Anchor::RightMargin | Anchor::OutsideMargin => Some(s.page_w - s.margin_right),
            Anchor::InsideMargin => Some(0.0),
            _ => None,
        };
        let down = match float.v_rel {
            Anchor::BottomMargin | Anchor::OutsideMargin => Some(s.page_h - s.margin_bottom),
            Anchor::InsideMargin => Some(0.0),
            _ => None,
        };
        if float.wrap == Wrap::Inline || (across.is_none() && down.is_none()) {
            return Cow::Borrowed(float);
        }
        let (x, y) = self.place(float, size);
        let mut float = float.clone();
        if let Some(from) = across {
            (float.h_rel, float.h_align, float.x) = (Anchor::Page, None, from + x);
        }
        if let Some(from) = down {
            (float.v_rel, float.v_align, float.y) = (Anchor::Page, None, from + y);
        }
        Cow::Owned(float)
    }

    /// How large a picture is by itself, in points.
    pub(super) fn size_of(&self, key: &str) -> Option<(f32, f32)> {
        let bytes = media(self.doc, key)?;
        let (w, h) = wordcraft_geom::picture::dimensions(bytes)?;
        Some(wordcraft_geom::picture::natural_size(bytes, w, h))
    }

    /// The letters behind every page.
    pub(super) fn watermark(&mut self) -> Option<String> {
        let mark = self.doc.settings.watermark.as_ref().filter(|mark| !mark.text.trim().is_empty())?;
        let [w, h] = mark.frame(self.section.page_w, self.section.page_h);
        let float = Float {
            wrap: Wrap::BehindText,
            h_rel: Anchor::Margin,
            v_rel: Anchor::Margin,
            h_align: Some(FloatAlign::Center),
            v_align: Some(FloatAlign::Center),
            rot: if mark.diagonal { 315.0 } else { 0.0 },
            outside_cell: true,
            ..Float::default()
        };
        let mut props = Props::default();
        props.text("gtextUNICODE", &esc(&mark.text));
        props.text("gtextFont", &esc(&mark.font));
        props.number("gtextSize", 65_536);
        props.switch("fGtext", true);
        props.number("fillColor", colorref(mark.color));
        if mark.semitransparent {
            props.number("fillOpacity", 32_768);
        }
        props.switch("fFilled", true);
        props.switch("fLine", false);
        props.text("wzName", "PowerPlusWaterMarkObject");
        Some(self.shp(Drawn { kind: TEXT_SHAPE, size: (w, h), float: &float, props, story: None }, None))
    }

    /// A shape, or with `members` a group of them.
    fn shp(&mut self, drawn: Drawn<'_>, members: Option<&str>) -> String {
        let Drawn { kind, size: (w, h), float, mut props, story } = drawn;
        self.shapes += 1;
        let number = FIRST_SHAPE + self.shapes;
        let inline = float.wrap == Wrap::Inline;
        let (left, top) = if inline { (0.0, 0.0) } else { self.place(float, (w, h)) };
        let mut out = String::from(if members.is_some() { "{\\shpgrp{\\*\\shpinst" } else { "{\\shp{\\*\\shpinst" });
        for (word, at) in [("shpleft", left), ("shptop", top), ("shpright", left + w), ("shpbottom", top + h)] {
            let _ = write!(out, "\\{word}{}", twips(at));
        }
        let in_header = self.open.iter().any(|id| self.doc.parts.get(id).is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)));
        let _ = write!(out, "\\shpfhdr{}", i64::from(in_header));
        out.push_str(&place_words(float, !inline && kind == PICTURE));
        let _ = write!(out, "\\shpz{}\\shplid{number}", float.z.min(i32::MAX as u32));
        if members.is_none() {
            props.number("shapeType", i64::from(kind));
        }
        place_props(float, inline, &mut props);
        out.push_str(&props.0);
        if let Some(id) = story {
            let outer = std::mem::take(&mut self.out);
            self.story(id, w.max(1.0), (0.0, 0.0), End::Par);
            let text = std::mem::replace(&mut self.out, outer);
            let _ = write!(out, "{{\\shptxt {text}}}");
        }
        out.push_str(members.unwrap_or_default());
        out.push_str("}}");
        out
    }
}

fn describe(text: &str, props: &mut Props) {
    if !text.is_empty() {
        props.text("wzDescription", &esc(text));
    }
}

/// What a shape's place is measured from, and how the text goes around it. The first is in its
/// properties, which go before these words (`\shpbxignore`); LibreOffice places a `picture` by the
/// words alone, and takes them for another thing in what is none.
fn place_words(float: &Float, picture: bool) -> String {
    let across = match float.h_rel {
        Anchor::Page | Anchor::LeftMargin if picture => "page",
        Anchor::Margin if picture => "margin",
        _ => "column",
    };
    let down = match float.v_rel {
        Anchor::Page | Anchor::TopMargin if picture => "page",
        Anchor::Margin if picture => "margin",
        _ => "para",
    };
    let wrap = match float.wrap {
        Wrap::TopAndBottom => 1,
        Wrap::Square => 2,
        Wrap::Tight => 4,
        Wrap::Through => 5,
        Wrap::Inline | Wrap::InFrontOfText | Wrap::BehindText => 3,
    };
    let side = match float.wrap_text {
        _ if float.wrap != Wrap::Square => 0,
        WrapText::BothSides => 0,
        WrapText::Left => 1,
        WrapText::Right => 2,
        WrapText::Largest => 3,
    };
    let below = i32::from(float.wrap == Wrap::BehindText);
    format!("\\shpbx{across}\\shpbxignore\\shpby{down}\\shpbyignore\\shpwr{wrap}\\shpwrk{side}\\shpfblwtxt{below}")
}

fn place_props(float: &Float, inline: bool, props: &mut Props) {
    let aligned = |align: Option<FloatAlign>| match align {
        None => 0,
        Some(FloatAlign::Start) => 1,
        Some(FloatAlign::Center) => 2,
        Some(FloatAlign::End) => 3,
        Some(FloatAlign::Inside) => 4,
        Some(FloatAlign::Outside) => 5,
    };
    let (from_h, from_v) = if inline { (Anchor::Character, Anchor::Line) } else { (float.h_rel, float.v_rel) };
    let h = match from_h {
        Anchor::Page => 1,
        Anchor::Column | Anchor::Paragraph => 2,
        Anchor::Character | Anchor::Line => 3,
        Anchor::LeftMargin => 4,
        Anchor::RightMargin => 5,
        Anchor::InsideMargin => 6,
        Anchor::OutsideMargin => 7,
        _ => 0,
    };
    let v = match from_v {
        Anchor::Page => 1,
        Anchor::Paragraph | Anchor::Column => 2,
        Anchor::Line | Anchor::Character => 3,
        Anchor::TopMargin => 4,
        Anchor::BottomMargin => 5,
        Anchor::InsideMargin => 6,
        Anchor::OutsideMargin => 7,
        _ => 0,
    };
    props.number("posh", if inline { 0 } else { aligned(float.h_align) });
    props.number("posrelh", h);
    props.number("posv", if inline { 0 } else { aligned(float.v_align) });
    props.number("posrelv", v);
    if inline {
        props.switch("fPseudoInline", true);
    }
    for (name, distance) in
        [("dxWrapDistLeft", float.dist), ("dyWrapDistTop", float.dist_top), ("dxWrapDistRight", float.dist), ("dyWrapDistBottom", float.dist_bottom)]
    {
        props.number(name, emus(distance));
    }
    if float.rot != 0.0 && float.rot.is_finite() {
        props.number("rotation", (f64::from(float.rot) * ONE).round() as i64);
    }
    for (name, on) in
        [("fFlipH", float.flip_h), ("fFlipV", float.flip_v), ("fHidden", float.hidden), ("fBehindDocument", float.wrap == Wrap::BehindText)]
    {
        if on {
            props.switch(name, true);
        }
    }
    props.switch("fLayoutInCell", !float.outside_cell);
}

/// The number of a kind of shape, with what its outline needs: the points of one that has no
/// number, and how round the corners are of one that has them round.
fn geometry(kind: ShapeKind, (w, h): (f32, f32), freeform: Option<&Freeform>, extra: &ShapeExtra, props: &mut Props) -> u32 {
    if let Some(preset) = &extra.preset {
        if let Some(number) = names::preset_number(&preset.name).filter(|_| preset.adjust.is_empty()) {
            return number;
        }
        points(&preset.freeform(w.max(1.0), h.max(1.0), 1.0), props);
        return 0;
    }
    match (kind, freeform) {
        (ShapeKind::Freeform, Some(freeform)) => {
            points(freeform, props);
            return 0;
        }
        (ShapeKind::RoundedRectangle, _) => {
            let corner = extra.corner.unwrap_or(CORNER).min(50_000);
            props.number("adjustValue", (f64::from(corner) * 21_600.0 / 100_000.0).round() as i64);
        }
        _ => {}
    }
    names::shape_number(kind)
}

/// The points of an outline and how they are joined: a step (a move, lines, the end of a figure)
/// is a number whose highest bits are its kind.
fn points(outline: &Freeform, props: &mut Props) {
    let (mut points, mut steps) = (Vec::new(), Vec::new());
    for path in &outline.paths {
        let Some(lines) = path.pts.len().checked_sub(1).filter(|n| *n > 0) else { continue };
        points.extend(path.pts.iter().map(|[x, y]| format!("({},{})", (x * FINE).round() as i64, (y * FINE).round() as i64)));
        steps.push(0x4000);
        let mut left = lines;
        while left > 0 {
            let some = left.min(0x1FFF);
            steps.push(some);
            left -= some;
        }
        if path.closed {
            steps.push(0x6001);
        }
        steps.push(0x8000);
    }
    for (name, at) in [("geoLeft", 0.0), ("geoTop", 0.0), ("geoRight", outline.w), ("geoBottom", outline.h)] {
        props.number(name, (at * FINE).round() as i64);
    }
    props.number("shapePath", 4);
    props.text("pVerticies", &format!("8;{};{}", points.len(), points.join(";")));
    let steps: Vec<String> = steps.iter().map(usize::to_string).collect();
    props.text("pSegmentInfo", &format!("2;{};{}", steps.len(), steps.join(";")));
}

fn opacity(transparency: f32) -> i64 {
    (f64::from(1.0 - transparency.clamp(0.0, 100.0) / 100.0) * ONE).round() as i64
}

fn fill_props(fill: Option<&Fill>, props: &mut Props) {
    match fill {
        None => {}
        Some(Fill::Solid { color, transparency }) => {
            props.number("fillColor", colorref(*color));
            if *transparency > 0.0 {
                props.number("fillOpacity", opacity(*transparency));
            }
        }
        Some(Fill::Gradient(gradient)) => {
            let (Some(first), Some(mut last)) = (gradient.stops.first(), gradient.stops.last()) else { return props.switch("fFilled", false) };
            // one that goes to a colour in the middle and comes back
            let back = matches!(gradient.stops.as_slice(), [a, mid, b] if a.color == b.color && (mid.pos - 50.0).abs() < 1.0);
            if let Some(mid) = gradient.stops.get(1).filter(|_| back) {
                last = mid;
            }
            props.number("fillColor", colorref(first.color));
            props.number("fillBackColor", colorref(last.color));
            props.number("fillOpacity", opacity(first.transparency));
            props.number("fillBackOpacity", opacity(last.transparency));
            match gradient.kind {
                // no angle is from the top to the bottom, and they turn the other way
                GradientKind::Linear { angle, .. } => {
                    props.number("fillType", 7);
                    props.number("fillAngle", (f64::from((90.0 - angle).rem_euclid(360.0)) * ONE).round() as i64);
                }
                GradientKind::Path { .. } => props.number("fillType", 6),
            }
            props.number("fillFocus", if back { 50 } else { 100 });
            if gradient.stops.len() > 2 && !back {
                let stops = gradient.stops.iter().map(|s| format!("({},{})", colorref(s.color), (f64::from(s.pos) / 100.0 * ONE).round() as i64));
                props.text("fillShadeColors", &format!("8;{};{}", gradient.stops.len(), stops.collect::<Vec<_>>().join(";")));
            }
        }
    }
    props.switch("fFilled", fill.is_some());
}

fn line_props(color: Option<Rgb>, width: f32, extra: &ShapeExtra, props: &mut Props) {
    props.switch("fLine", color.is_some());
    let Some(color) = color else { return };
    props.number("lineColor", colorref(color));
    props.number("lineWidth", emus(width.max(0.0)));
    let dash = match extra.dash {
        LineDash::Solid | LineDash::Custom(_) => 0,
        LineDash::SystemDash => 1,
        LineDash::SystemDot => 2,
        LineDash::SystemDashDot => 3,
        LineDash::SystemDashDotDot => 4,
        LineDash::Dot => 5,
        LineDash::Dash => 6,
        LineDash::LongDash => 7,
        LineDash::DashDot => 8,
        LineDash::LongDashDot => 9,
        LineDash::LongDashDotDot => 10,
    };
    if dash > 0 {
        props.number("lineDashing", dash);
    }
    for (is, end, style) in [(extra.arrow_start, "Start", extra.start_style), (extra.arrow_end, "End", extra.end_style)] {
        if is {
            head_props(end, style, props);
        }
    }
}

fn head_props(end: &str, style: ArrowStyle, props: &mut Props) {
    let kind = match style.kind {
        ArrowKind::Triangle => 1,
        ArrowKind::Stealth => 2,
        ArrowKind::Diamond => 3,
        ArrowKind::Oval => 4,
        ArrowKind::Arrow => 5,
    };
    let size = |size: ArrowSize| match size {
        ArrowSize::Small => 0,
        ArrowSize::Medium => 1,
        ArrowSize::Large => 2,
    };
    props.number(&format!("line{end}Arrowhead"), kind);
    props.number(&format!("line{end}ArrowWidth"), size(style.width));
    props.number(&format!("line{end}ArrowLength"), size(style.length));
}

fn text_props(body: &TextBody, props: &mut Props) {
    let inset = body.inset.unwrap_or(TEXT_BOX_INSET);
    for (name, room) in ["dxTextLeft", "dyTextTop", "dxTextRight", "dyTextBottom"].into_iter().zip(inset) {
        props.number(name, i64::from(room));
    }
    props.number(
        "anchorText",
        match body.anchor {
            VAlign::Top => 0,
            VAlign::Center => 1,
            VAlign::Bottom => 2,
        },
    );
    let flow = match body.vert {
        TextVert::Horz => 0,
        TextVert::Vert => 3,
        TextVert::Vert270 => 2,
        TextVert::Stacked => 5,
    };
    if flow > 0 {
        props.number("txflTextFlow", flow);
    }
    props.switch("fFitShapeToText", body.auto_fit);
}
