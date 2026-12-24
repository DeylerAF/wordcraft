//! The drawings: shapes, groups of them, and the pictures that the text goes around. What one is
//! its properties say, each a name and a value, and where it stands words do.

use std::collections::HashMap;
use std::sync::Arc;

use wordcraft_doc::connector::{ArrowKind, ArrowSize, ArrowStyle, ShapeExtra};
use wordcraft_doc::effects::ShapeEffects;
use wordcraft_doc::fill::{Fill, Gradient, GradientFlip, GradientKind, PathShape};
use wordcraft_doc::freeform::{FreePath, Freeform, MAX_POINTS};
use wordcraft_doc::line_dash::LineDash;
use wordcraft_doc::para::{Anchor, Float, FloatAlign, GroupChild, MAX_GROUP_CHILDREN, Run, ShapeKind, Wrap, WrapText};
use wordcraft_doc::picfx::PicFx;
use wordcraft_doc::preset::{self, Preset};
use wordcraft_doc::props::{Align, CharProps, ParaProps, Rgb, TextVert, VAlign};
use wordcraft_doc::wordart::GradStop;
use wordcraft_doc::{Block, InlineObject, PagePicture, Paragraph, PartKind, Watermark};

use super::look::points;
use super::old_shapes::OldShape;
use super::pictures::Picture;
use super::state::{Dest, Kind};
use super::{End, Reader, names};

/// Most groups in groups, texts of shapes with shapes among them.
const MAX_DEPTH: usize = 16;
/// Most properties of one.
const MAX_PROPS: usize = 512;
/// Straight pieces of a curve.
const PIECES: usize = 12;
/// The longest side of one, 22 inches, in twentieths of a point.
const LARGEST: f32 = 31_680.0;
/// One, in the numbers that have a part below one.
const ONE: f64 = 65_536.0;

/// The properties of a drawing.
#[derive(Default)]
pub(super) struct Props {
    /// The name of the one whose value comes.
    name: String,
    values: HashMap<String, String>,
}

impl Props {
    pub(super) fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(|value| value.trim()).filter(|value| !value.is_empty())
    }

    fn number(&self, name: &str) -> Option<i64> {
        self.text(name)?.parse().ok()
    }

    pub(super) fn set(&mut self, name: &str, value: impl ToString) {
        self.values.insert(name.to_string(), value.to_string());
    }

    fn is(&self, name: &str) -> Option<bool> {
        self.number(name).map(|n| n != 0)
    }

    /// A length, which they say in the 12700ths of a point.
    fn length(&self, name: &str) -> Option<f32> {
        self.number(name).map(|n| (n as f64 / 12_700.0) as f32).filter(|n| n.abs() < 10_000.0)
    }

    /// A number with a part below one.
    fn part(&self, name: &str) -> Option<f64> {
        self.number(name).map(|n| n as f64 / ONE)
    }

    fn color(&self, name: &str) -> Option<Rgb> {
        color(self.number(name)?)
    }
}

/// A color as the properties say it; the ones of the desktop are not in the file.
fn color(n: i64) -> Option<Rgb> {
    let n = u32::try_from(n).ok().filter(|n| *n <= 0x00FF_FFFF)?;
    let [red, green, blue, _] = n.to_le_bytes();
    Some(Rgb(red, green, blue))
}

/// A drawing as it is read.
#[derive(Default)]
pub(super) struct Shape {
    group: bool,
    /// It is in a group.
    member: bool,
    /// Something was said of it.
    pub(super) said: bool,
    /// Its left, top, right and bottom, in twips.
    pub(super) rect: [i32; 4],
    pub(super) from: (Option<Anchor>, Option<Anchor>),
    /// Where from its properties say.
    ignore: (bool, bool),
    pub(super) wrap: i32,
    side: i32,
    behind: bool,
    pub(super) order: i32,
    pub(super) props: Props,
    /// What the words of Word 6 say of it, when it is one of those.
    pub(super) old: Option<OldShape>,
    picture: Option<Picture>,
    story: Option<u32>,
    children: Vec<GroupChild>,
}

impl Reader {
    /// The groups of a drawing; false for any other.
    pub(super) fn drawing_destination(&mut self, w: &str) -> bool {
        let said = self.shapes.last().is_some_and(|shape| shape.said);
        match (w, self.st.dest) {
            ("sn", Dest::Shape | Dest::PictProps) => self.goes_to(Dest::ShapeName),
            ("sv", Dest::Shape | Dest::PictProps) => self.goes_to(Dest::ShapeValue),
            ("sp", Dest::Shape | Dest::PictProps) | ("shpinst", Dest::Shape) => {}
            ("picprop", Dest::Pict) => self.st.dest = Dest::PictProps,
            ("shptxt" | "dptxbxtext", Dest::Shape) => self.begin_shape_text(),
            ("do", Dest::Body) => {
                self.begin_shape(false);
                if let Some(shape) = self.shapes.last_mut().filter(|_| self.st.dest == Dest::Shape) {
                    shape.old = Some(OldShape::default());
                }
            }
            // what a program that reads no shapes shows
            ("shprslt", Dest::Shape) => self.st.dest = if said { Dest::Skip } else { Dest::Body },
            ("shp" | "shpgrp", Dest::Body | Dest::Shape) => self.begin_shape(w == "shpgrp"),
            ("shp" | "shpgrp" | "pict", Dest::Code) => self.st.dest = Dest::Skip,
            ("pict", Dest::Body | Dest::ShapeValue) => self.begin_pict(),
            ("shppict" | "object" | "result" | "background", Dest::Body | Dest::ShapeValue) => {}
            _ => return false,
        }
        true
    }

    fn begin_shape(&mut self, group: bool) {
        let member = self.st.dest == Dest::Shape;
        if self.shapes.len() >= MAX_DEPTH {
            self.st.dest = Dest::Skip;
            return;
        }
        self.shapes.push(Shape { group, member, ..Shape::default() });
        self.st.dest = Dest::Shape;
        self.at_end(End::Shape);
    }

    /// The properties of what is being read, by the group around that of a name or a value.
    fn props(&mut self) -> Option<&mut Props> {
        match self.stack.last().map(|outer| outer.dest) {
            Some(Dest::PictProps) => Some(&mut self.pict.props),
            _ => self.shapes.last_mut().map(|shape| &mut shape.props),
        }
    }

    pub(super) fn shape_name(&mut self, name: &str) {
        if let Some(props) = self.props() {
            props.name = name.to_string();
        }
    }

    pub(super) fn shape_value(&mut self, value: String) {
        // of one in a group there may be no more than its properties
        if let Some(shape) = self.shapes.last_mut() {
            shape.said = true;
        }
        if let Some(props) = self.props() {
            let name = std::mem::take(&mut props.name);
            if !name.is_empty() && !value.trim().is_empty() && props.values.len() < MAX_PROPS {
                props.values.insert(name, value);
            }
        }
    }

    pub(super) fn shape_picture(&mut self, picture: Picture) {
        if let Some(shape) = self.shapes.last_mut() {
            shape.picture = Some(picture);
        }
    }

    pub(super) fn shape_story(&mut self, part: u32) {
        if let Some(shape) = self.shapes.last_mut() {
            shape.story = Some(part);
        }
    }

    /// A word of where a drawing stands.
    pub(super) fn shape_word(&mut self, w: &str, n: i32) {
        let Some(shape) = self.shapes.last_mut() else { return };
        shape.said = true;
        match w {
            "shpleft" => shape.rect[0] = n,
            "shptop" => shape.rect[1] = n,
            "shpright" => shape.rect[2] = n,
            "shpbottom" => shape.rect[3] = n,
            "shpbxpage" => shape.from.0 = Some(Anchor::Page),
            "shpbxmargin" => shape.from.0 = Some(Anchor::Margin),
            "shpbxcolumn" => shape.from.0 = Some(Anchor::Column),
            "shpbxignore" => shape.ignore.0 = true,
            "shpbypage" => shape.from.1 = Some(Anchor::Page),
            "shpbymargin" => shape.from.1 = Some(Anchor::Margin),
            "shpbypara" => shape.from.1 = Some(Anchor::Paragraph),
            "shpbyignore" => shape.ignore.1 = true,
            "shpwr" => shape.wrap = n,
            "shpwrk" => shape.side = n,
            "shpfblwtxt" => shape.behind = n != 0,
            "shpz" => shape.order = n,
            _ if shape.old.is_some() => self.old_shape_word(w, n),
            _ => {}
        }
    }

    /// How large the drawing `at` of the ones being read is, in points: a member of a group is
    /// measured in the units of that.
    fn size_of(&self, at: usize) -> (f32, f32) {
        let Some(shape) = self.shapes.get(at) else { return (0.0, 0.0) };
        let side = |from: i64, to: i64| to.saturating_sub(from).clamp(0, 1 << 40) as f32;
        if !shape.member {
            let [left, top, right, bottom] = shape.rect.map(i64::from);
            return (side(left, right).min(LARGEST) / 20.0, side(top, bottom).min(LARGEST) / 20.0);
        }
        let of = |name: &str| shape.props.number(name).unwrap_or(0);
        let unit = at.checked_sub(1).map_or((0.05, 0.05), |outer| self.unit_of(outer));
        (side(of("relLeft"), of("relRight")) * unit.0, side(of("relTop"), of("relBottom")) * unit.1)
    }

    /// The unit of the members of the group `at`, in points.
    fn unit_of(&self, at: usize) -> (f32, f32) {
        let Some(shape) = self.shapes.get(at) else { return (0.05, 0.05) };
        let of = |name: &str| shape.props.number(name).unwrap_or(0);
        let whole = (of("groupRight").saturating_sub(of("groupLeft")), of("groupBottom").saturating_sub(of("groupTop")));
        let size = self.size_of(at);
        let unit = |size: f32, whole: i64| if whole > 0 && size > 0.0 { size / whole as f32 } else { 0.05 };
        (unit(size.0, whole.0), unit(size.1, whole.1))
    }

    pub(super) fn end_shape(&mut self) {
        let Some(at) = self.shapes.len().checked_sub(1) else { return };
        if self.shapes.last_mut().is_some_and(|shape| !Self::settle_old_shape(shape)) {
            self.shapes.pop();
            return;
        }
        let size = self.size_of(at);
        let unit = at.checked_sub(1).map_or((0.05, 0.05), |outer| self.unit_of(outer));
        let Some(mut shape) = self.shapes.pop() else { return };
        if !shape.said {
            return;
        }
        if shape.props.is("fBackground") == Some(true) {
            self.background(&shape);
            return;
        }
        let member = shape.member;
        let (left, top) = (shape.props.number("relLeft").unwrap_or(0), shape.props.number("relTop").unwrap_or(0));
        let Some(obj) = self.drawn(&mut shape, size) else { return };
        if !member {
            let look = self.look();
            self.put(obj, &look);
            self.after_shape = true;
        } else if let Some(group) = self.shapes.last_mut().filter(|group| group.children.len() < MAX_GROUP_CHILDREN) {
            let from = |name: &str| group.props.number(name).unwrap_or(0);
            let (x, y) = (left.saturating_sub(from("groupLeft")) as f32 * unit.0, top.saturating_sub(from("groupTop")) as f32 * unit.1);
            group.children.push(GroupChild { x, y, obj });
        }
    }

    /// The color of the page, which files say as a shape.
    fn background(&mut self, shape: &Shape) {
        if shape.props.is("fFilled") != Some(false) {
            // under a picture none is said when there is none
            let color = shape.props.color("fillColor").or(shape.picture.is_none().then_some(Rgb(255, 255, 255)));
            self.doc.settings.page_color = color;
        }
        if let Some(picture) = &shape.picture {
            let fill_type = match (shape.props.number("fillType"), shape.props.number("fillDztype")) {
                (Some(3), Some(1)) => "center",
                (Some(3), _) => "frame",
                _ => "tile",
            };
            self.doc.settings.page_picture = Some(PagePicture { media: picture.media.clone(), fill_type: fill_type.into(), title: String::new() });
        }
    }

    /// The object that a drawing is; none for one that is of the whole document, or shows nothing.
    fn drawn(&mut self, shape: &mut Shape, (w, h): (f32, f32)) -> Option<InlineObject> {
        let props = &shape.props;
        let float = float(shape);
        if shape.group {
            let children = std::mem::take(&mut shape.children);
            return (!children.is_empty()).then_some(InlineObject::Group { w, h, float, ch_w: w, ch_h: h, children, canvas: None });
        }
        if let Some(picture) = shape.picture.take() {
            let cut = |name: &str| props.part(name).unwrap_or(0.0).clamp(-0.95, 0.95) as f32;
            let crop = [cut("cropFromLeft"), cut("cropFromTop"), cut("cropFromRight"), cut("cropFromBottom")];
            let crop = if crop == [0.0; 4] { picture.crop } else { crop };
            let alt = if picture.alt.is_empty() { float.alt.text.clone() } else { picture.alt };
            return Some(InlineObject::Image { media: picture.media, w, h, alt, float, crop, fx: PicFx::default(), ole: None });
        }
        let number = props.number("shapeType");
        if let Some(text) = props.text("gtextUNICODE").map(str::to_string) {
            return self.word_art(shape, &text, (w, h), float);
        }
        let outline = outline(props, (w, h)).filter(|_| matches!(number, None | Some(0)));
        let kind = match number {
            Some(0) if outline.is_none() => ShapeKind::Rectangle,
            // a picture whose bytes are not there
            Some(75) => return None,
            Some(n) => names::shape_kind(n).unwrap_or(ShapeKind::Rectangle),
            None if outline.is_some() => ShapeKind::Freeform,
            None => ShapeKind::Rectangle,
        };
        let line = matches!(kind, ShapeKind::Line | ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector);
        let mut extra = extra(props);
        if kind == ShapeKind::RoundedRectangle {
            extra.corner = props.number("adjustValue").map(|round| (round.clamp(0, 10_800) as f64 * 100_000.0 / 21_600.0).round() as u32);
        }
        if let Some(story) = shape.story {
            self.box_of(story, &shape.props);
        }
        let props = &shape.props;
        let mut object = InlineObject::Shape {
            kind,
            w,
            h,
            fill: if line { None } else { fill(props) },
            stroke: (props.is("fLine") != Some(false)).then(|| props.color("lineColor").unwrap_or(Rgb(0, 0, 0))),
            stroke_width: props.length("lineWidth").unwrap_or(0.75).max(0.0),
            float,
            story: shape.story,
            freeform: outline.map(Arc::new),
            effects: ShapeEffects::default(),
            extra,
        };
        if let Some(preset) = number.filter(|n| names::shape_kind(*n).is_none()).and_then(names::preset_name).and_then(|name| Preset::new(name, &[]))
        {
            preset::give(&mut object, preset);
        }
        Some(object)
    }

    /// Gives the text of a shape the room and the way that the properties say.
    fn box_of(&mut self, story: u32, props: &Props) {
        let Some(part) = self.doc.parts.get_mut(&story) else { return };
        let room = |name: &str, plain: u32| props.number(name).and_then(|n| u32::try_from(n).ok()).map_or(plain, |n| n.min(20_000_000));
        let inset = [room("dxTextLeft", 91_440), room("dyTextTop", 45_720), room("dxTextRight", 91_440), room("dyTextBottom", 45_720)];
        let body = &mut part.body;
        body.inset = (inset != wordcraft_doc::TEXT_BOX_INSET).then_some(inset);
        body.auto_fit = props.is("fFitShapeToText").unwrap_or(false);
        body.anchor = match props.number("anchorText") {
            Some(1 | 4) => VAlign::Center,
            Some(2 | 5 | 7 | 9) => VAlign::Bottom,
            _ => VAlign::Top,
        };
        body.vert = match props.number("txflTextFlow") {
            Some(1 | 3) => TextVert::Vert,
            Some(2) => TextVert::Vert270,
            Some(5) => TextVert::Stacked,
            _ => TextVert::Horz,
        };
    }

    /// Letters drawn as a shape: behind a page they are its watermark, elsewhere a box with them.
    fn word_art(&mut self, shape: &Shape, text: &str, (w, h): (f32, f32), float: Float) -> Option<InlineObject> {
        let props = &shape.props;
        let color = props.color("fillColor").unwrap_or(Rgb(0xC0, 0xC0, 0xC0));
        let font = props.text("gtextFont").map(str::to_string);
        let in_band = self.asides.iter().any(|aside| matches!(aside.kind, Kind::Band(_)));
        if in_band && !shape.member {
            let plain = Watermark::default();
            self.doc.settings.watermark = Some(Watermark {
                text: text.trim_end_matches(['\r', '\n']).chars().take(200).collect(),
                font: font.unwrap_or(plain.font),
                color,
                diagonal: float.rot != 0.0,
                semitransparent: props.part("fillOpacity").is_some_and(|opacity| opacity < 0.95),
                size: (w > 0.0 && h > 0.0).then_some([w, h]),
            });
            return None;
        }
        // as high as the box is, and no wider
        let count = text.chars().count().max(1) as f32;
        let size = (h * 0.8).min(w / (0.55 * count)).clamp(1.0, 400.0);
        let look = CharProps {
            font,
            size: Some((size * 2.0).floor() / 2.0),
            color: Some(wordcraft_doc::props::TextColor::Rgb(color)),
            bold: props.is("gtextFBold").filter(|bold| *bold),
            italic: props.is("gtextFItalic").filter(|italic| *italic),
            ..CharProps::default()
        };
        let mut p = Paragraph::new();
        p.text = text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| !c.is_control() || *c == '\n').collect();
        p.runs = vec![Run { len: p.text.len(), props: look.clone() }];
        p.props = ParaProps { align: Some(Align::Center), space_after: Some(0.0), ..ParaProps::default() };
        p.mark = look;
        p.normalize();
        let story = self.doc.add_part(PartKind::TextBox, vec![Arc::new(Block::Para(p))]);
        if let Some(part) = self.doc.parts.get_mut(&story) {
            (part.body.inset, part.body.anchor) = (Some([0; 4]), VAlign::Center);
        }
        Some(InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w,
            h,
            fill: None,
            stroke: None,
            stroke_width: 0.75,
            float,
            story: Some(story),
            freeform: None,
            effects: ShapeEffects::default(),
            extra: ShapeExtra::default(),
        })
    }
}

/// Where a drawing stands, and how the text goes around it.
fn float(shape: &Shape) -> Float {
    let props = &shape.props;
    let mut float = Float {
        flip_h: props.is("fFlipH").unwrap_or(false),
        flip_v: props.is("fFlipV").unwrap_or(false),
        rot: props.part("rotation").map_or(0.0, |turn| turn.rem_euclid(360.0) as f32),
        hidden: props.is("fHidden").unwrap_or(false),
        ..Float::default()
    };
    if let Some(text) = props.text("wzDescription") {
        float.alt.text = text.to_string();
    }
    if shape.member || props.is("fPseudoInline") == Some(true) {
        return float;
    }
    let behind = props.is("fBehindDocument").unwrap_or(shape.behind);
    float.wrap = match shape.wrap {
        1 => Wrap::TopAndBottom,
        2 => Wrap::Square,
        4 => Wrap::Tight,
        5 => Wrap::Through,
        _ if behind => Wrap::BehindText,
        _ => Wrap::InFrontOfText,
    };
    float.wrap_text = match shape.side {
        1 => WrapText::Left,
        2 => WrapText::Right,
        3 => WrapText::Largest,
        _ => WrapText::BothSides,
    };
    let across = match props.number("posrelh") {
        Some(0) => Some(Anchor::Margin),
        Some(1) => Some(Anchor::Page),
        Some(2) => Some(Anchor::Column),
        Some(3) => Some(Anchor::Character),
        Some(4) => Some(Anchor::LeftMargin),
        Some(5) => Some(Anchor::RightMargin),
        Some(6) => Some(Anchor::InsideMargin),
        Some(7) => Some(Anchor::OutsideMargin),
        _ => None,
    };
    let down = match props.number("posrelv") {
        Some(0) => Some(Anchor::Margin),
        Some(1) => Some(Anchor::Page),
        Some(2) => Some(Anchor::Paragraph),
        Some(3) => Some(Anchor::Line),
        Some(4) => Some(Anchor::TopMargin),
        Some(5) => Some(Anchor::BottomMargin),
        Some(6) => Some(Anchor::InsideMargin),
        Some(7) => Some(Anchor::OutsideMargin),
        _ => None,
    };
    let which = |ignore: bool, word: Option<Anchor>, said: Option<Anchor>| if ignore { said.or(word) } else { word.or(said) };
    float.h_rel = which(shape.ignore.0, shape.from.0, across).unwrap_or(Anchor::Column);
    float.v_rel = which(shape.ignore.1, shape.from.1, down).unwrap_or(Anchor::Paragraph);
    let aligned = |name: &str| match props.number(name) {
        Some(1) => Some(FloatAlign::Start),
        Some(2) => Some(FloatAlign::Center),
        Some(3) => Some(FloatAlign::End),
        Some(4) => Some(FloatAlign::Inside),
        Some(5) => Some(FloatAlign::Outside),
        _ => None,
    };
    (float.h_align, float.v_align) = (aligned("posh"), aligned("posv"));
    (float.x, float.y) = (points(shape.rect[0]), points(shape.rect[1]));
    let distance = |name: &str, plain: f32| props.length(name).unwrap_or(plain).max(0.0);
    float.dist = distance("dxWrapDistLeft", 9.0);
    float.dist_top = distance("dyWrapDistTop", 0.0);
    float.dist_bottom = distance("dyWrapDistBottom", 0.0);
    float.z = u32::try_from(shape.order).unwrap_or(0);
    float.outside_cell = props.is("fLayoutInCell") == Some(false);
    float
}

/// How the line of a shape is, and its ends.
fn extra(props: &Props) -> ShapeExtra {
    let dash = match props.number("lineDashing") {
        Some(1) => LineDash::SystemDash,
        Some(2) => LineDash::SystemDot,
        Some(3) => LineDash::SystemDashDot,
        Some(4) => LineDash::SystemDashDotDot,
        Some(5) => LineDash::Dot,
        Some(6) => LineDash::Dash,
        Some(7) => LineDash::LongDash,
        Some(8) => LineDash::DashDot,
        Some(9) => LineDash::LongDashDot,
        Some(10) => LineDash::LongDashDotDot,
        _ => LineDash::Solid,
    };
    let size = |name: String| match props.number(&name) {
        Some(0) => ArrowSize::Small,
        Some(2) => ArrowSize::Large,
        _ => ArrowSize::Medium,
    };
    let head = |end: &str| {
        let kind = match props.number(&format!("line{end}Arrowhead")) {
            Some(1) => ArrowKind::Triangle,
            Some(2) => ArrowKind::Stealth,
            Some(3) => ArrowKind::Diamond,
            Some(4) => ArrowKind::Oval,
            Some(5) => ArrowKind::Arrow,
            _ => return None,
        };
        Some(ArrowStyle { kind, width: size(format!("line{end}ArrowWidth")), length: size(format!("line{end}ArrowLength")) })
    };
    let (start, end) = (head("Start"), head("End"));
    ShapeExtra {
        dash,
        arrow_start: start.is_some(),
        arrow_end: end.is_some(),
        start_style: start.unwrap_or_default(),
        end_style: end.unwrap_or_default(),
        ..ShapeExtra::default()
    }
}

fn fill(props: &Props) -> Option<Fill> {
    if props.is("fFilled") == Some(false) {
        return None;
    }
    let clear = |name: &str| props.part(name).map_or(0.0, |opacity| ((1.0 - opacity.clamp(0.0, 1.0)) * 100.0) as f32);
    let ink = props.color("fillColor").unwrap_or(Rgb(255, 255, 255));
    let solid = Fill::Solid { color: ink, transparency: clear("fillOpacity") };
    let kind = match props.number("fillType") {
        // no angle is from the top to the bottom, and they turn the other way
        Some(4 | 7 | 8) => GradientKind::Linear { angle: (90.0 - props.part("fillAngle").unwrap_or(0.0)).rem_euclid(360.0) as f32, scaled: false },
        Some(5 | 6) => {
            let to = |name: &str| (props.part(name).unwrap_or(0.0).clamp(0.0, 1.0) * 100.0) as f32;
            let focus = [to("fillToLeft"), to("fillToTop"), 100.0 - to("fillToRight"), 100.0 - to("fillToBottom")];
            let focus = if props.number("fillToLeft").is_some() { focus } else { [50.0; 4] };
            GradientKind::Path { shape: PathShape::Rect, focus }
        }
        _ => return Some(solid),
    };
    let first = GradStop { pos: 0.0, color: ink, transparency: clear("fillOpacity") };
    let last = GradStop { pos: 100.0, color: props.color("fillBackColor").unwrap_or(Rgb(255, 255, 255)), transparency: clear("fillBackOpacity") };
    let stops = shades(props).unwrap_or_else(|| {
        let at = props.number("fillFocus").unwrap_or(0).clamp(-100, 100) as f32;
        let (outer, inner) = if at > 0.0 { (first, last) } else { (last, first) };
        match at.abs() {
            // all the way one way, or there and back
            1.0..100.0 => vec![GradStop { pos: 0.0, ..outer }, GradStop { pos: at.abs(), ..inner }, GradStop { pos: 100.0, ..outer }],
            _ => vec![GradStop { pos: 0.0, ..outer }, GradStop { pos: 100.0, ..inner }],
        }
    });
    Some(Fill::Gradient(Arc::new(Gradient { stops, kind, tile: None, rot_with_shape: true, flip: GradientFlip::default() })))
}

/// The colors of a fill that has more than two, each with its place.
fn shades(props: &Props) -> Option<Vec<GradStop>> {
    let mut stops: Vec<GradStop> = pairs(props.text("fillShadeColors")?)
        .take(64)
        .filter_map(|(ink, at)| Some(GradStop { pos: (at as f64 / ONE * 100.0).clamp(0.0, 100.0) as f32, color: color(ink)?, transparency: 0.0 }))
        .collect();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    (stops.len() > 1).then_some(stops)
}

/// The pairs of a list of them: `8;2;(0,0);(100,0)`.
fn pairs(list: &str) -> impl Iterator<Item = (i64, i64)> + '_ {
    list.split(';').filter_map(|pair| {
        let (a, b) = pair.trim().strip_prefix('(')?.strip_suffix(')')?.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    })
}

/// The outline a shape says point by point, `w` by `h`.
fn outline(props: &Props, (w, h): (f32, f32)) -> Option<Freeform> {
    // the first name is how Word writes it
    let list = props.text("pVerticies").or_else(|| props.text("pVertices"))?;
    let edge = |name: &str, plain: i64| props.number(name).unwrap_or(plain) as f32;
    let (left, top) = (edge("geoLeft", 0), edge("geoTop", 0));
    let (across, down) = ((edge("geoRight", 21_600) - left).max(1.0), (edge("geoBottom", 21_600) - top).max(1.0));
    let mut points = pairs(list).take(MAX_POINTS).map(|(x, y)| [(x as f32 - left) / across * w, (y as f32 - top) / down * h]);
    let steps: Vec<u32> = match props.text("pSegmentInfo") {
        Some(steps) => steps.split(';').skip(2).filter_map(|step| step.trim().parse().ok()).take(MAX_POINTS).collect(),
        // one figure of lines or of curves, open or closed
        None => match props.number("shapePath").unwrap_or(1) {
            0 => vec![0x4000, 0x1FFF, 0x8000],
            2 => vec![0x4000, 0x3FFF, 0x8000],
            3 => vec![0x4000, 0x3FFF, 0x6001, 0x8000],
            _ => vec![0x4000, 0x1FFF, 0x6001, 0x8000],
        },
    };
    let mut paths: Vec<FreePath> = Vec::new();
    let mut path = FreePath::default();
    for step in steps {
        let many = (step & 0x1FFF) as usize;
        match (step >> 13) & 7 {
            0 => path.pts.extend(points.by_ref().take(many.max(1))),
            1 => {
                for _ in 0..many.max(1) {
                    let (Some(a), Some(b), Some(c)) = (points.next(), points.next(), points.next()) else { break };
                    curve(&mut path.pts, a, b, c);
                }
            }
            2 => {
                paths.extend(Some(std::mem::take(&mut path)).filter(|path| path.pts.len() > 1));
                path.pts.extend(points.next());
            }
            3 => path.closed = true,
            // arcs and the like: straight through their points
            5 => path.pts.extend(points.by_ref().take(many & 0xFF)),
            _ => {}
        }
    }
    paths.extend(Some(path).filter(|path| path.pts.len() > 1));
    (!paths.is_empty()).then(|| Freeform { w, h, paths, ..Freeform::default() }.sanitized())
}

/// Goes on from the last of `pts` to `end` in a curve.
fn curve(pts: &mut Vec<[f32; 2]>, a: [f32; 2], b: [f32; 2], end: [f32; 2]) {
    let start = pts.last().copied().unwrap_or(a);
    for i in 1..=PIECES {
        let t = i as f32 / PIECES as f32;
        let u = 1.0 - t;
        let at = |k: fn([f32; 2]) -> f32| u * u * u * k(start) + 3.0 * u * u * t * k(a) + 3.0 * u * t * t * k(b) + t * t * t * k(end);
        pts.push([at(|[x, _]| x), at(|[_, y]| y)]);
    }
}
