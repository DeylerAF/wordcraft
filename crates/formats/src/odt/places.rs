//! Where a table stands, which the shared reader and writer (`craft-odf`) pass over: a table set in from the
//! margin, or reaching out past it, stood at the margin when its file was opened, and in the file that was saved.
//!
//! They do carry the room above a table. On the way through them, in both directions, a table that does not stand
//! at the margin has the number of its [`Place`] there: more room than any page has ([`FROM`]).

use wordcraft_doc::props::Align;
use wordcraft_doc::{Document, Table};

use super::part::{Attrs, Part};

/// The room, points, that stands for the first place, and how many places there are for the ones after it: the
/// shared reader and writer take no more room than 1584 points.
const FROM: f32 = 700.0;
const MOST: usize = 800;
/// Less than this, points, is no distance from the margin.
const LEAST: f32 = 0.05;
/// The room inside the cells of a table that names none, left and right.
const ROOM: f32 = 5.4;

/// Where a table stands: how far in from the margin its edge is, and the room above it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    indent: f32,
    above: Option<f32>,
    /// How wide it is, where its file says it in points: the shared reader takes one wider than the text for
    /// one as wide as it.
    wide: Option<f32>,
}

/// The places of the tables of a document, each once.
#[derive(Clone, Debug, Default)]
pub(super) struct Places(Vec<Place>);

impl Places {
    /// The room above a table that stands for `place`; `None` where there is no number left for it.
    fn number(&mut self, place: Place) -> Option<f32> {
        let at = self.0.iter().position(|p| *p == place).unwrap_or_else(|| {
            self.0.push(place);
            self.0.len() - 1
        });
        (at < MOST).then_some(FROM + at as f32)
    }

    fn of(&self, room: f32) -> Option<Place> {
        let at = (room - FROM).round();
        if at < 0.0 { None } else { self.0.get(at as usize).copied() }
    }

    /// A table style of a file that is opened (`at`, its table properties). One between its own margins
    /// (`table:align="margins"`) is as wide as they leave it, which its width says: it stands on the left then.
    pub(super) fn settle(&mut self, attrs: &Attrs, at: &std::ops::Range<usize>, part: &mut Part) {
        let side = |side: &str| attrs.side("fo:margin", side).and_then(craft_odf::units::length_pt).map_or(0.0, |v| v as f32);
        let above = attrs.length("fo:margin-top");
        let between = match attrs.get("table:align").map(str::trim) {
            Some("left") => false,
            Some("center" | "right") => return self.keep_room(above, at, part),
            _ => true,
        };
        let (left, right) = (side("left"), side("right"));
        let set_in = left.abs() >= LEAST || (between && right.abs() >= LEAST);
        let to_the_left = attrs.get("style:writing-mode").is_some_and(|mode| mode.trim().starts_with("rl"));
        if !set_in || to_the_left || (between && attrs.length("style:width").is_none_or(|w| w <= 0.0)) {
            return self.keep_room(above, at, part);
        }
        let wide = attrs.length("style:width").filter(|w| *w > 0.0 && attrs.get("style:rel-width").is_none());
        if let Some(room) = self.number(Place { indent: left.clamp(-1584.0, 1584.0), above, wide }) {
            part.set_attr(at, "fo:margin-top", &format!("{room}pt"));
            part.set_attr(at, "table:align", "left");
        }
    }

    /// Room above a table that would be taken for the number of a place gets one.
    fn keep_room(&mut self, above: Option<f32>, at: &std::ops::Range<usize>, part: &mut Part) {
        if above.is_some_and(|v| v > FROM - 1.0)
            && let Some(room) = self.number(Place { above, ..Place::default() })
        {
            part.set_attr(at, "fo:margin-top", &format!("{room}pt"));
        }
    }

    /// Puts a table that was read in its place.
    pub(super) fn read(&self, table: &mut Table) {
        if let Some(place) = table.props.space_before.and_then(|room| self.of(room)) {
            table.props.space_before = place.above;
            table.props.indent = Some(place.indent).filter(|v| v.abs() >= LEAST);
            if place.wide.is_some() && table.props.width_pct == Some(100.0) {
                (table.props.width, table.props.width_pct) = (place.wide, None);
            }
        }
    }

    /// The table styles of a file that was written (`at`, its table properties) with the places of their tables.
    pub(super) fn dress(&self, attrs: &Attrs, at: &std::ops::Range<usize>, part: &mut Part) {
        let Some(place) = attrs.length("fo:margin-top").and_then(|room| self.of(room)) else { return };
        match place.above {
            Some(above) => part.set_attr(at, "fo:margin-top", &format!("{above:.2}pt")),
            None => part.drop_attr(at, "fo:margin-top"),
        }
        if place.indent != 0.0 {
            part.set_attr(at, "fo:margin-left", &format!("{:.2}pt", place.indent));
            if attrs.get("table:align") == Some("margins") {
                part.set_attr(at, "table:align", "left");
            }
        }
    }
}

/// A document as the shared writer is given it, its tables with the numbers of their places.
pub(super) fn mark(doc: &mut Document) -> Places {
    let mut places = Places::default();
    let (styles, old) = (std::sync::Arc::clone(&doc.styles), doc.settings.effective_compat_mode() < 15);
    super::each_table(doc, &mut |table, depth| {
        let above = table.props.space_before.filter(|v| v.is_finite() && *v > 0.0);
        // before Word 2013 the text of the first cell stands at the margin, and the edge of the table outside it
        let room = || {
            let style = table.props.style.as_deref().and_then(|id| styles.table_style(id));
            let whole = table.props.cell_margins.or(style.as_ref().and_then(|s| s.parts.cell_margins)).unwrap_or([0.0, ROOM, 0.0, ROOM]);
            let first = table.rows.first().and_then(|r| r.cells.first()).map_or(whole, |cell| cell.props.resolved_margins(whole));
            if table.props.indent.is_some() || style.is_some() { first[1] } else { 0.0 }
        };
        let aligned = matches!(table.props.align, Some(Align::Center | Align::Right));
        let out = if old && depth == 0 { room() } else { 0.0 };
        let indent = table.props.indent.unwrap_or(0.0) - out;
        let set_in = !aligned && !table.props.bidi_visual && indent.is_finite() && indent.abs() >= LEAST;
        if set_in || above.is_some_and(|v| v > FROM - 1.0) {
            let indent = if set_in { indent.clamp(-1584.0, 1584.0) } else { 0.0 };
            if let Some(room) = places.number(Place { indent, above, wide: None }) {
                table.props.space_before = Some(room);
            }
        }
    });
    places
}
