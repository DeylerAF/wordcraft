//! The drawings of Word 6 and 95 (`\do`): boxes with text, rectangles, ovals, arcs and lines, each
//! said in words. What they say is put as the properties of the shapes of today.

use wordcraft_doc::para::Anchor;

use super::Reader;
use super::shapes::Shape;

/// Most points of one, and most groups in groups.
const MAX_POINTS: usize = 4_096;
const MAX_DEPTH: usize = 16;
/// The 12700ths of a point in a twentieth of one.
const UNITS: i64 = 635;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Old {
    /// Nothing yet, or the end of a group.
    #[default]
    None,
    Group,
    Line,
    Rectangle,
    Box,
    Oval,
    Arc,
    Points,
}

/// A drawing as its words say it.
#[derive(Clone, Debug, Default)]
pub(super) struct OldShape {
    kind: Old,
    /// Where the groups around it stand.
    groups: Vec<(i32, i32)>,
    at: (i32, i32),
    size: (i32, i32),
    points: Vec<(i32, i32)>,
    closed: bool,
    round: bool,
    flip: (bool, bool),
    line: [i32; 3],
    width: Option<i32>,
    no_line: bool,
    /// How it is dashed, by the number of the properties of today.
    dash: i64,
    fill: [Option<i32>; 3],
    clear: bool,
    /// The room inside a box, in twips.
    room: Option<i32>,
}

/// A color as the properties have it.
fn color([red, green, blue]: [i32; 3]) -> i64 {
    let part = |n: i32| i64::from(n.clamp(0, 255));
    part(red) | part(green) << 8 | part(blue) << 16
}

impl OldShape {
    /// What it is among the shapes of today; none when nothing is drawn.
    fn number(&self) -> Option<i64> {
        Some(match self.kind {
            Old::None | Old::Group => return None,
            Old::Line => 20,
            Old::Rectangle | Old::Box if self.round => 2,
            Old::Rectangle => 1,
            Old::Box => 202,
            Old::Oval => 3,
            Old::Arc => 19,
            Old::Points => 0,
        })
    }

    /// Its place, its size and its properties, put in `shape`. Whether it draws anything.
    fn settle(self, shape: &mut Shape) -> bool {
        let Some(number) = self.number() else { return false };
        let (mut left, mut top) = self.at;
        for (x, y) in &self.groups {
            (left, top) = (left.saturating_add(*x), top.saturating_add(*y));
        }
        shape.rect = [left, top, left.saturating_add(self.size.0.max(0)), top.saturating_add(self.size.1.max(0))];
        // one of today without these words stands in front of the text, and so does this
        shape.wrap = 3;
        let props = &mut shape.props;
        let mut flip = self.flip;
        match (self.kind, self.points.as_slice()) {
            (Old::Line, [from, to, ..]) => flip = (from.0 > to.0, from.1 > to.1),
            (Old::Points, points) => {
                let list: String = points.iter().map(|(x, y)| format!(";({x},{y})")).collect();
                props.set("pVertices", format!("8;{}{list}", points.len()));
                props.set("geoRight", self.size.0.max(1));
                props.set("geoBottom", self.size.1.max(1));
                props.set("shapePath", i64::from(self.closed));
            }
            _ => {}
        }
        props.set("shapeType", number);
        for (name, on) in [("fFlipH", flip.0), ("fFlipV", flip.1)] {
            if on {
                props.set(name, 1);
            }
        }
        props.set("fLine", i64::from(!self.no_line));
        props.set("lineColor", color(self.line));
        if let Some(width) = self.width {
            props.set("lineWidth", i64::from(width.clamp(0, 31_680)) * UNITS);
        }
        if self.dash > 0 {
            props.set("lineDashing", self.dash);
        }
        let filled = !self.clear && self.fill.iter().any(Option::is_some);
        props.set("fFilled", i64::from(filled));
        if filled {
            props.set("fillColor", color(self.fill.map(|part| part.unwrap_or(0))));
        }
        if let Some(room) = self.room {
            for name in ["dxTextLeft", "dyTextTop", "dxTextRight", "dyTextBottom"] {
                props.set(name, i64::from(room.clamp(0, 31_680)) * UNITS);
            }
        }
        true
    }

    /// A word of how it looks.
    fn look(&mut self, w: &str, n: i32) {
        match w {
            "dpx" => self.at.0 = n,
            "dpy" => self.at.1 = n,
            "dpxsize" => self.size.0 = n,
            "dpysize" => self.size.1 = n,
            "dpptx" if self.points.len() < MAX_POINTS => self.points.push((n, 0)),
            "dppty" => {
                if let Some(point) = self.points.last_mut() {
                    point.1 = n;
                }
            }
            "dppolygon" => self.closed = true,
            "dproundr" => self.round = true,
            "dparcflipx" => self.flip.0 = true,
            "dparcflipy" => self.flip.1 = true,
            "dptxbxmar" => self.room = Some(n),
            "dplinecor" => self.line[0] = n,
            "dplinecog" => self.line[1] = n,
            "dplinecob" => self.line[2] = n,
            "dplinegray" => self.line = [n; 3],
            "dplinew" => self.width = Some(n),
            "dplinehollow" => self.no_line = true,
            "dplinedash" => self.dash = 6,
            "dplinedot" => self.dash = 5,
            "dplinedado" => self.dash = 8,
            "dplinedadodo" => self.dash = 4,
            "dpfillbgcr" => self.fill[0] = Some(n),
            "dpfillbgcg" => self.fill[1] = Some(n),
            "dpfillbgcb" => self.fill[2] = Some(n),
            "dpfillbggray" => self.fill = [Some(n); 3],
            "dpfillpat" => self.clear = n == 0,
            _ => {}
        }
    }
}

impl Reader {
    /// A word of an old drawing. Each kind of one begins another, from the same place.
    pub(super) fn old_shape_word(&mut self, w: &str, n: i32) {
        let kind = match w {
            "dpgroup" => Old::Group,
            "dpendgroup" => Old::None,
            "dpline" => Old::Line,
            "dprect" => Old::Rectangle,
            "dptxbx" => Old::Box,
            "dpellipse" => Old::Oval,
            "dparc" => Old::Arc,
            "dppolyline" => Old::Points,
            _ => {
                let Some(shape) = self.shapes.last_mut() else { return };
                match w {
                    "dobxpage" => shape.from.0 = Some(Anchor::Page),
                    "dobxmargin" => shape.from.0 = Some(Anchor::Margin),
                    "dobxcolumn" => shape.from.0 = Some(Anchor::Column),
                    "dobypage" => shape.from.1 = Some(Anchor::Page),
                    "dobymargin" => shape.from.1 = Some(Anchor::Margin),
                    "dobypara" => shape.from.1 = Some(Anchor::Paragraph),
                    "dodhgt" => shape.order = n,
                    _ => {
                        if let Some(old) = &mut shape.old {
                            old.look(w, n);
                        }
                    }
                }
                return;
            }
        };
        let Some(shape) = self.shapes.last_mut() else { return };
        let Some(old) = &mut shape.old else { return };
        // the first of a drawing, or the one after a group: what was said before it is of it
        if old.kind == Old::None && kind != Old::None {
            old.kind = kind;
            return;
        }
        let (before, from, order, mut groups) = (old.kind, shape.from, shape.order, old.groups.clone());
        if before == Old::Group && groups.len() < MAX_DEPTH {
            groups.push(old.at);
        }
        if kind == Old::None {
            groups.pop();
        }
        self.end_shape();
        let old = OldShape { kind, groups, ..OldShape::default() };
        let mut shape = Shape::default();
        (shape.said, shape.from, shape.order, shape.old) = (true, from, order, Some(old));
        self.shapes.push(shape);
    }

    /// Makes the drawing being read, when it is an old one, one of today. False for one that
    /// shows nothing.
    pub(super) fn settle_old_shape(shape: &mut Shape) -> bool {
        shape.old.take().is_none_or(|old| old.settle(shape))
    }
}
