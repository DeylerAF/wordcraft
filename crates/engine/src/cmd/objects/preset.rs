//! The shapes of the gallery: which one a command asks for, a shape changed for another, its
//! yellow points, and text typed in it.

use wordcraft_doc::graphic::PathSeg;
use wordcraft_doc::para::ShapeKind;
use wordcraft_doc::preset::{self, Preset};
use wordcraft_doc::props::{Align, TextColor};
use wordcraft_doc::{CharProps, Paragraph, PartKind, para_block};
use wordcraft_layout::hit::ObjectHit;

use super::select::{edit_obj, selected, selected_or_text_box};
use super::{CmdError, CmdResult, InlineObject, Pos, Rgb, Selection, Session, StoryRef, VAlign, Value, json, p};

/// The shape a command asks for.
pub(crate) enum Asked {
    /// A text box, or a freeform: no preset has them.
    Kind(ShapeKind),
    Preset(Preset),
}

impl Asked {
    /// `kind` is a name of the engine's own (`roundedRectangle`) or a preset's (`wedgeRectCallout`,
    /// DrawingML's names); `adjust` the preset's adjust values.
    pub(crate) fn from(v: &Value) -> Result<Asked, CmdError> {
        let name = match v.get("kind") {
            None | Some(Value::Null) => "rectangle",
            Some(k) => k.as_str().ok_or_else(|| CmdError::Params("`kind`: the name of a shape".into()))?,
        };
        let adjust: Vec<f64> = match v.get("adjust") {
            None | Some(Value::Null) => Vec::new(),
            Some(a) => a
                .as_array()
                .and_then(|a| a.iter().map(Value::as_f64).collect())
                .ok_or_else(|| CmdError::Params("`adjust`: a list of numbers".into()))?,
        };
        let own = serde_json::from_value::<ShapeKind>(json!(name)).ok();
        let named = match own {
            Some(kind) => match preset::of_kind(kind, None) {
                Some(p) if kind != ShapeKind::TextBox => Some(p.name),
                _ => return Ok(Asked::Kind(kind)),
            },
            None => Some(name.to_string()),
        };
        named.and_then(|n| Preset::new(&n, &adjust)).map(Asked::Preset).ok_or_else(|| CmdError::Params(format!("unknown shape `{name}`")))
    }

    /// The kind a shape made of it has.
    pub(crate) fn kind(&self) -> ShapeKind {
        match self {
            Asked::Kind(kind) => *kind,
            Asked::Preset(p) => preset::own_kind(&p.name, &p.adjust).map_or(ShapeKind::Freeform, |(kind, _)| kind),
        }
    }

    /// Whether it is a line, without an inside to fill.
    pub(crate) fn is_open(&self) -> bool {
        match self {
            Asked::Kind(kind) => kind.is_open(),
            Asked::Preset(p) => self.kind().is_open() || p.is_open(),
        }
    }

    /// Make shape `o` this one, at the size it has.
    pub(crate) fn put(&self, o: &mut InlineObject) {
        match self {
            Asked::Preset(p) => preset::give(o, p.clone()),
            Asked::Kind(new) => {
                if let InlineObject::Shape { kind, extra, .. } = o {
                    *kind = *new;
                    (extra.corner, extra.preset) = (None, None);
                }
            }
        }
        if let InlineObject::Shape { extra, .. } = o {
            // A geometry kept from a file is no longer this shape's.
            extra.odf_geometry = None;
        }
    }
}

/// `shape.change`.
pub(super) fn change_shape(s: &mut Session, v: &Value) -> CmdResult {
    let asked = Asked::from(v)?;
    super::select::with_obj(s, |o| asked.put(o))
}

/// The selected shape with its preset, when it has yellow points: not a connector, whose ends are
/// what is dragged, nor a member of a canvas, which the layout doesn't tell apart.
fn adjustable(s: &Session) -> Option<(Pos, Preset)> {
    if crate::cmd::canvas::active_member(s).is_some() {
        return None;
    }
    let (pos, o) = selected_or_text_box(s)?;
    let InlineObject::Shape { kind, .. } = &o else { return None };
    if kind.is_open() {
        return None;
    }
    Some((pos, preset::of_shape(&o)?))
}

/// The yellow points of the selected shape, which change its proportions when they are dragged
/// (`shape.adjust`): the page it is on and where each one is there, in points. `None` when no
/// shape is selected, or it has none.
pub fn yellow_points(s: &mut Session, page_hint: usize) -> Option<(usize, Vec<(f32, f32)>)> {
    let (pos, preset) = adjustable(s)?;
    let hit = s.layout().object(&pos, page_hint)?;
    let (rect, spin) = (hit.rect, hit.spin);
    let centre = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let points: Vec<(f32, f32)> =
        preset.grips(rect.w, rect.h).into_iter().map(|(x, y)| spin.apply(centre.0, centre.1, rect.x + x, rect.y + y)).collect();
    (!points.is_empty()).then_some((hit.page, points))
}

/// A shape with one of its yellow points somewhere else.
pub struct Bent {
    /// Its adjust values then: what `shape.adjust` takes as `values`.
    pub values: Vec<f64>,
    /// The lines it is drawn with then, on its page, in points.
    pub outline: Vec<PathSeg>,
}

/// The selected shape as it would be with its yellow point `point` at a place of its page, to show
/// it while the point is dragged: nothing changes in the document.
pub fn bent(s: &mut Session, page_hint: usize, point: usize, to: (f32, f32)) -> Option<Bent> {
    let (pos, preset) = adjustable(s)?;
    let hit = s.layout().object(&pos, page_hint)?;
    let new = dragged(&preset, &hit, point, to)?;
    let rect = hit.rect;
    let on_page = |x: f32, y: f32| hit.spin.apply(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, x, y);
    let lines = new.pieces([rect.x, rect.y, rect.w, rect.h]).into_iter().filter(|piece| piece.stroke);
    let outline = lines
        .flat_map(|piece| piece.segs)
        .map(|seg| match seg {
            PathSeg::Move(x, y) => {
                let (x, y) = on_page(x, y);
                PathSeg::Move(x, y)
            }
            PathSeg::Line(x, y) => {
                let (x, y) = on_page(x, y);
                PathSeg::Line(x, y)
            }
            PathSeg::Cubic(ax, ay, bx, by, x, y) => {
                let ((ax, ay), (bx, by), (x, y)) = (on_page(ax, ay), on_page(bx, by), on_page(x, y));
                PathSeg::Cubic(ax, ay, bx, by, x, y)
            }
            PathSeg::Close => PathSeg::Close,
        })
        .collect();
    Some(Bent { values: new.values(), outline })
}

/// `preset`, drawn where `hit` says, with its yellow point `point` dragged to a place of the page.
fn dragged(preset: &Preset, hit: &ObjectHit, point: usize, (x, y): (f32, f32)) -> Option<Preset> {
    let rect = hit.rect;
    let (x, y) = hit.spin.unapply(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, x, y);
    preset.with_grip(rect.w, rect.h, point, (x - rect.x, y - rect.y))
}

/// Guard returning `None` when the selected shape has yellow points.
pub(super) fn has_points(s: &Session) -> Option<&'static str> {
    match adjustable(s) {
        Some((_, p)) if !p.grips(100.0, 100.0).is_empty() => None,
        Some(_) => Some("this shape has no points to drag"),
        None => Some("select a shape first"),
    }
}

/// `shape.adjust`: a yellow point dragged to a place on the page, or the adjust values as given.
pub(super) fn drag_point(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, preset) = adjustable(s).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
    let new = if v.get("values").is_some() {
        let values = v.get("values").and_then(Value::as_array).and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>());
        Preset::new(&preset.name, &values.ok_or_else(|| CmdError::Params("`values`: a list of numbers".into()))?)
    } else {
        let (Some(point), Some(x), Some(y)) = (p::u64(v, "point"), p::f32(v, "x"), p::f32(v, "y")) else {
            return Err(CmdError::Params("`point`, `x` and `y`, or `values`".into()));
        };
        let hint = p::u64(v, "page").map_or(s.page_hint, |n| usize::try_from(n).unwrap_or(usize::MAX));
        let hit = s.layout().object(&pos, hint).ok_or_else(|| CmdError::Failed("the shape isn't on a page".into()))?;
        usize::try_from(point).ok().and_then(|i| dragged(&preset, &hit, i, (x, y)))
    };
    let new = new.ok_or_else(|| CmdError::Params("this shape has no such point".into()))?;
    let asked = Asked::Preset(new);
    let o = edit_obj(s, &pos, |o| asked.put(o))?;
    let values = preset::of_shape(&o).map(|p| p.values()).unwrap_or_default();
    Ok(json!({"values": values}))
}

/// Guard returning `None` when the selected shape can have text: any but a line or ink.
pub(super) fn can_hold_text(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Shape { story: Some(_), .. })) => None,
        // As in Word: no text box inside a text box.
        Some(_) if matches!(s.sel.focus.story, StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox)) => {
            Some("a shape inside a text box can't have text")
        }
        Some((_, InlineObject::Shape { kind, freeform, .. })) if !kind.is_open() && !freeform.as_ref().is_some_and(|f| f.is_ink()) => None,
        _ => Some("select a shape first"),
    }
}

/// `shape.addText`: the caret goes into the selected shape's text, which it gets if it had none:
/// in the middle of it, light on a dark fill, as Word writes in shapes.
pub(super) fn add_text(s: &mut Session, _: &Value) -> CmdResult {
    let (pos, o) = selected(s).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
    let InlineObject::Shape { story, fill, .. } = &o else { return Err(CmdError::Disabled("select a shape first".into())) };
    let id = match story {
        Some(id) => *id,
        None => {
            let dark = fill.as_ref().is_some_and(|f| f.main_color().luma() < 128.0);
            let props = CharProps { color: dark.then_some(TextColor::Rgb(Rgb::WHITE)), ..Default::default() };
            let mut line = Paragraph::with_text("", props.clone());
            line.mark = props;
            line.props.align = Some(Align::Center);
            let id = s.doc.try_add_part(PartKind::TextBox, vec![para_block(line)])?;
            if let Some(part) = s.doc.parts.get_mut(&id) {
                part.body.anchor = VAlign::Center;
            }
            edit_obj(s, &pos, |o| {
                if let InlineObject::Shape { story, .. } = o {
                    *story = Some(id);
                }
            })?;
            id
        }
    };
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

#[cfg(test)]
mod tests;
