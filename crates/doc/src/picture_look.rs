//! What a picture is drawn with besides its pixels: the line around it, the fill behind it, its
//! shadow, glow and soft edges, and the shape it is cut to (the shape properties of a picture,
//! `pic:spPr`, ECMA-376 Part 1 §20.2.2.6 and §20.1.2.2.35).

use serde::{Deserialize, Serialize};

use crate::connector::LineCap;
use crate::effects::{Shadow, ShapeEffects};
use crate::fill::Fill;
use crate::line_dash::LineDash;
use crate::preset::Preset;
use crate::props::Rgb;

/// The widest line, points (`ST_LineWidth`, ECMA-376 Part 1 §20.1.10.35: 20,116,800 EMU).
pub const MAX_LINE: f32 = 1584.0;
/// How wide a line of no width is drawn, points: one pixel of a screen, as Word draws it.
pub const HAIRLINE: f32 = 0.75;
/// The styles a picture can be given, each a look of its own (see [`PictureLook::styled`]).
pub const STYLES: [&str; 5] = ["simpleFrame", "thickFrame", "rounded", "softEdge", "shadow"];

/// The look of a picture. Kept in its [`Float`](crate::para::Float) when it has one, inline or
/// floating.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PictureLook {
    /// What the line around the picture is painted with; `None`: no line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<Fill>,
    /// How thick the line is, points. It stands outside the picture, its inner edge on the
    /// picture's edge (a shape's outline is centred on its edge).
    pub width: f32,
    #[serde(skip_serializing_if = "LineDash::is_solid")]
    pub dash: LineDash,
    #[serde(skip_serializing_if = "LineCap::is_flat")]
    pub cap: LineCap,
    /// The corners of the line.
    #[serde(skip_serializing_if = "LineJoin::is_round")]
    pub join: LineJoin,
    /// The thinner lines it is made of.
    #[serde(skip_serializing_if = "LineCompound::is_single")]
    pub compound: LineCompound,
    /// What shows through the picture's transparent parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(skip_serializing_if = "ShapeEffects::is_empty")]
    pub effects: ShapeEffects,
    /// The shape the picture is cut to; `None`: its whole rectangle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Preset>,
    #[serde(skip_serializing_if = "LookMarkup::is_empty")]
    pub markup: LookMarkup,
}

/// How a line turns a corner (`a:round`, `a:bevel`, `a:miter`, ECMA-376 Part 1 §20.1.8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineJoin {
    /// As Word draws the corners of a line that says nothing about them.
    #[default]
    Round,
    Bevel,
    Miter,
}

impl LineJoin {
    pub fn is_round(&self) -> bool {
        *self == LineJoin::Round
    }
}

/// The lines a line is made of, side by side (`ST_CompoundLine`, ECMA-376 Part 1 §20.1.10.15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineCompound {
    #[default]
    Single,
    Double,
    /// The thick one outside.
    ThickThin,
    /// The thick one inside.
    ThinThick,
    Triple,
}

impl LineCompound {
    pub fn is_single(&self) -> bool {
        *self == LineCompound::Single
    }

    /// Its `a:ln/@cmpd`.
    pub fn ooxml(self) -> &'static str {
        match self {
            LineCompound::Single => "sng",
            LineCompound::Double => "dbl",
            LineCompound::ThickThin => "thickThin",
            LineCompound::ThinThick => "thinThick",
            LineCompound::Triple => "tri",
        }
    }

    /// Where each of its lines begins and ends across its width, from 0 at its outer edge to 1 at
    /// its inner one, as Word shares it out.
    pub fn parts(self) -> &'static [(f32, f32)] {
        match self {
            LineCompound::Single => &[(0.0, 1.0)],
            LineCompound::Double => &[(0.0, 1.0 / 3.0), (2.0 / 3.0, 1.0)],
            LineCompound::ThickThin => &[(0.0, 0.6), (0.8, 1.0)],
            LineCompound::ThinThick => &[(0.0, 0.2), (0.4, 1.0)],
            LineCompound::Triple => &[(0.0, 1.0 / 6.0), (1.0 / 3.0, 2.0 / 3.0), (5.0 / 6.0, 1.0)],
        }
    }
}

/// The DrawingML a look was read from, piece by piece: saved back as it was, with what isn't
/// drawn (a reflection, a bevel) or known by its value only (a theme colour). Whoever changes a
/// part of the look empties that part's piece. Empty: the file has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LookMarkup {
    /// `a:prstGeom` or `a:custGeom`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shape: String,
    /// `a:solidFill` and the other fills.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fill: String,
    /// `a:ln`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// `a:effectLst` or `a:effectDag`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub effects: String,
    /// `a:scene3d`, `a:sp3d` and `a:extLst`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rest: String,
}

impl LookMarkup {
    pub fn is_empty(&self) -> bool {
        [&self.shape, &self.fill, &self.line, &self.effects, &self.rest].into_iter().all(String::is_empty)
    }

    /// How long it is, bytes.
    pub fn len(&self) -> usize {
        [&self.shape, &self.fill, &self.line, &self.effects, &self.rest].into_iter().map(String::len).sum()
    }
}

impl PictureLook {
    /// A look with a line and nothing else.
    pub fn bordered(color: Rgb, width: f32) -> PictureLook {
        let mut look = PictureLook::default();
        look.change_line(Some(color), Some(width));
        look
    }

    /// The look of the style `name` (one of [`STYLES`]).
    pub fn styled(name: &str) -> Option<PictureLook> {
        // Lengths as a file has them, so that a saved style is still that style.
        let points = |emu: f32| emu / 12_700.0;
        let frame = |color| PictureLook { cap: LineCap::Square, join: LineJoin::Miter, ..PictureLook::bordered(color, points(88_900.0)) };
        let effects = |effects| PictureLook { effects, ..PictureLook::default() };
        Some(match name {
            // White, with a shadow to tell it from the page.
            "simpleFrame" => {
                let shadow = Shadow { angle: 90.0, blur: points(55_000.0), distance: points(18_000.0), ..Shadow::default() };
                PictureLook { effects: ShapeEffects { shadow: Some(shadow), ..Default::default() }, ..frame(Rgb::WHITE) }
            }
            "thickFrame" => PictureLook { compound: LineCompound::ThickThin, ..frame(Rgb::BLACK) },
            "rounded" => PictureLook { shape: Preset::new("roundRect", &[12_000.0]), ..PictureLook::default() },
            "softEdge" => effects(ShapeEffects { soft_edge: Some(points(112_500.0)), ..Default::default() }),
            "shadow" => {
                let far = Shadow {
                    color: Rgb(0x33, 0x33, 0x33),
                    transparency: 35.0,
                    blur: points(292_100.0),
                    distance: points(139_700.0),
                    ..Shadow::default()
                };
                effects(ShapeEffects { shadow: Some(far), ..Default::default() })
            }
            _ => return None,
        })
    }

    /// The style it is one of, with whatever line a style without one was given since.
    pub fn style(&self) -> Option<&'static str> {
        STYLES.into_iter().find(|name| {
            PictureLook::styled(name).is_some_and(|style| {
                let line = style.line.is_none() || (&style.line, style.width, style.compound) == (&self.line, self.width, self.compound);
                line && style.effects == self.effects && style.shape == self.shape && style.fill == self.fill
            })
        })
    }

    /// Nothing more than the picture itself.
    pub fn is_plain(&self) -> bool {
        self.line.is_none() && self.fill.is_none() && self.effects.is_empty() && self.shape.is_none() && self.markup.is_empty()
    }

    /// Whether anything of it is drawn: what a file has of it may be nothing a page shows.
    pub fn is_drawn(&self) -> bool {
        self.line.is_some() || self.fill.is_some() || !self.effects.is_empty() || self.shape.is_some()
    }

    /// How far its line, shadow and glow stand out from the picture on each side (left, top,
    /// right, bottom), points.
    pub fn reach(&self) -> [f32; 4] {
        let line = self.line_width();
        self.effects.extent().map(|effects| line + effects)
    }

    /// The line's one colour (a gradient's in the middle) and the width it is drawn at, points.
    pub fn drawn_line(&self) -> Option<(Rgb, f32)> {
        let width = if self.width.is_finite() && self.width > 0.0 { self.width.min(MAX_LINE) } else { HAIRLINE };
        self.line.as_ref().map(|fill| (fill.main_color(), width))
    }

    /// How far the line stands out from the picture, points: 0 without one.
    pub fn line_width(&self) -> f32 {
        self.drawn_line().map_or(0.0, |(_, width)| width)
    }

    /// Changes the colour or the width (points; 0: no line) of the line, and nothing else of it. A
    /// picture without one gets it, black and [`HAIRLINE`] wide where that isn't said.
    pub fn change_line(&mut self, color: Option<Rgb>, width: Option<f32>) {
        let width = width.filter(|w| w.is_finite()).or_else(|| self.drawn_line().map(|(_, w)| w)).unwrap_or(HAIRLINE);
        self.width = width.clamp(0.0, MAX_LINE);
        self.line = match (self.width > 0.0, color) {
            (false, _) => None,
            (true, Some(color)) => Some(Fill::solid(color)),
            (true, None) => self.line.take().or_else(|| Some(Fill::solid(Rgb::BLACK))),
        };
        self.markup.line.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::Shadow;

    #[test]
    fn a_line_shows_with_any_width() {
        let look = PictureLook::bordered(Rgb(1, 2, 3), 6.0);
        assert_eq!(look.drawn_line(), Some((Rgb(1, 2, 3), 6.0)));
        assert!(!look.is_plain() && look.is_drawn());
        assert_eq!(PictureLook::default().drawn_line(), None);
        assert!(PictureLook::default().is_plain() && !PictureLook::default().is_drawn());
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(PictureLook { width, ..look.clone() }.drawn_line(), Some((Rgb(1, 2, 3), HAIRLINE)), "{width}");
        }
        assert_eq!(PictureLook { width: 1e9, ..look }.line_width(), MAX_LINE);
    }

    #[test]
    fn the_lines_of_a_line_reach_from_its_outer_edge_to_the_picture() {
        for compound in [LineCompound::Single, LineCompound::Double, LineCompound::ThickThin, LineCompound::ThinThick, LineCompound::Triple] {
            let parts = compound.parts();
            assert_eq!((parts.first().map(|p| p.0), parts.last().map(|p| p.1)), (Some(0.0), Some(1.0)), "{compound:?}");
            assert!(parts.iter().all(|(from, to)| from < to) && parts.windows(2).all(|w| w[0].1 < w[1].0), "{compound:?}");
        }
        let thick = |compound: LineCompound| compound.parts().iter().map(|(from, to)| to - from).collect::<Vec<_>>();
        assert!(thick(LineCompound::ThickThin)[0] > thick(LineCompound::ThickThin)[1]);
        assert!(thick(LineCompound::ThinThick)[0] < thick(LineCompound::ThinThick)[1]);
    }

    #[test]
    fn it_reaches_as_far_as_its_shadow_from_its_line() {
        let shadow = Shadow { distance: 10.0, angle: 0.0, blur: 4.0, ..Shadow::default() };
        let look = PictureLook { effects: ShapeEffects { shadow: Some(shadow), ..Default::default() }, ..PictureLook::bordered(Rgb::BLACK, 3.0) };
        let [left, top, right, bottom] = look.reach();
        assert!((right - 15.0).abs() < 0.02 && (top - 5.0).abs() < 0.02 && (bottom - 5.0).abs() < 0.02, "{:?}", look.reach());
        assert_eq!(left, 3.0, "the shadow is on the other side");
    }

    #[test]
    fn a_changed_line_is_not_saved_as_it_was_read() {
        let markup = LookMarkup { line: "<a:ln/>".into(), effects: "<a:effectLst/>".into(), ..Default::default() };
        let mut look = PictureLook { dash: LineDash::Dash, markup, ..PictureLook::bordered(Rgb::BLACK, 1.0) };
        look.change_line(Some(Rgb::WHITE), Some(2.0));
        assert_eq!((look.drawn_line(), &look.dash), (Some((Rgb::WHITE, 2.0)), &LineDash::Dash));
        assert!(look.markup.line.is_empty() && !look.markup.effects.is_empty(), "the rest stays as it was read");
        look.change_line(None, Some(3.0));
        assert_eq!(look.drawn_line(), Some((Rgb::WHITE, 3.0)), "the colour it had");
        look.change_line(Some(Rgb::BLACK), None);
        assert_eq!(look.drawn_line(), Some((Rgb::BLACK, 3.0)), "the width it had");
        look.change_line(None, Some(0.0));
        assert_eq!(look.drawn_line(), None);
        look.change_line(None, None);
        assert_eq!(look.drawn_line(), Some((Rgb::BLACK, HAIRLINE)));
    }

    #[test]
    fn each_style_is_a_look_of_its_own() {
        for name in STYLES {
            let look = PictureLook::styled(name).unwrap();
            assert!(look.is_drawn() && look.markup.is_empty(), "{name}");
            assert_eq!(look.style(), Some(name));
            // A line around a style without one leaves it that style; another line is another frame.
            let framed = look.line.is_some();
            let mut bordered = look;
            bordered.change_line(Some(Rgb(1, 2, 3)), Some(2.0));
            assert_eq!(bordered.style(), (!framed).then_some(name));
        }
        assert_eq!((PictureLook::styled("none"), PictureLook::default().style()), (None, None));
        assert_eq!(PictureLook::bordered(Rgb::BLACK, 1.0).style(), None);
    }

    #[test]
    fn a_look_is_the_same_after_json() {
        let look = PictureLook { shape: Preset::new("ellipse", &[]), ..PictureLook::bordered(Rgb(9, 8, 7), 3.0) };
        let json = serde_json::to_string(&look).unwrap();
        assert!(!json.contains("markup"), "{json}");
        assert_eq!(serde_json::from_str::<PictureLook>(&json).unwrap(), look);
        assert!(serde_json::from_str::<PictureLook>("{}").unwrap().is_plain());
    }
}
