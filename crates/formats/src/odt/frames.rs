//! Where a frame that stands on a page is measured from, and which text boxes grow.
//!
//! The style of a frame may place it from its paragraph (`style:horizontal-rel="paragraph"`) though
//! the frame is anchored to the page and has none. LibreOffice measures it from the edges of the
//! paper then; the shared reader did from those of the text, a margin further in.
//!
//! A text box that is a drawing says in its style that it grows with its text: a least height, and
//! no word that it does not. The shared reader looks for one in the box itself, as the frames of a
//! text have it, and cut the text that needed more room.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::part::{Attrs, Part};

/// The most styles of frames looked at, and the most a style comes from.
const MAX_STYLES: usize = 20_000;
const MAX_PARENTS: usize = 32;
/// The two ways a frame is placed.
const RELATIONS: [&str; 2] = ["style:horizontal-rel", "style:vertical-rel"];

/// What is needed of a frame's style.
#[derive(Default)]
struct Style {
    parent: Option<String>,
    automatic: bool,
    /// The part it is in, and the start tag of its properties.
    part: usize,
    props: Option<Range<usize>>,
    /// By [`RELATIONS`]: is it placed from a paragraph?
    relative: [Option<bool>; 2],
    /// Does a text box of it grow with its text?
    grows: Option<bool>,
}

/// The styles of a file's frames, and what the frames that have them are anchored to.
#[derive(Default)]
pub(super) struct Frames {
    styles: HashMap<String, Style>,
    open: Option<(String, Style)>,
    on_pages: HashSet<String>,
    elsewhere: HashSet<String>,
    /// The height of the frame being read, whose text box grows.
    growing: Option<String>,
}

impl Frames {
    /// Is there a style that places a frame from its paragraph, or lets it grow?
    pub(super) fn any(&self) -> bool {
        self.styles.values().any(|style| style.relative.contains(&Some(true)) || style.grows == Some(true))
    }

    /// An element of the styles.
    pub(super) fn start(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>, (part, automatic): (usize, bool)) {
        match name {
            "style:style" => {
                let style = Style { parent: attrs.owned("style:parent-style-name"), automatic, part, ..Style::default() };
                self.open = attrs.owned("style:name").filter(|_| attrs.get("style:family") == Some("graphic")).map(|name| (name, style));
            }
            "style:graphic-properties" => {
                if let Some((_, style)) = &mut self.open {
                    style.props = Some(at.clone());
                    style.relative = RELATIONS.map(|name| attrs.get(name).map(|v| matches!(v.trim(), "paragraph" | "char" | "line")));
                    let said = attrs.get("draw:auto-grow-height").map(|v| v.trim() == "true");
                    style.grows = said.or(attrs.get("fo:min-height").map(|_| true));
                }
            }
            _ => {}
        }
    }

    pub(super) fn end(&mut self, name: &str) {
        if name == "style:style"
            && let Some((name, style)) = self.open.take()
            && self.styles.len() < MAX_STYLES
        {
            self.styles.insert(name, style);
        }
    }

    /// An element of the text, whose start tag is at `at` in `part`.
    pub(super) fn used(&mut self, name: &str, attrs: &Attrs, at: &Range<usize>, part: Option<&mut Part>) {
        match name {
            "draw:frame" => {
                let grows = attrs.get("draw:style-name").and_then(|s| self.styles.get(s)).is_some_and(|s| self.nearest(s, |s| s.grows) == Some(true));
                self.growing = attrs.owned("svg:height").filter(|_| grows);
            }
            "draw:text-box" => {
                if let (Some(height), None, Some(part)) = (self.growing.take(), attrs.get("fo:min-height"), part) {
                    part.set_attr(at, "fo:min-height", &height);
                }
            }
            _ => {}
        }
        let (Some(style), Some(anchor)) = (attrs.get("draw:style-name"), attrs.get("text:anchor-type")) else { return };
        let users = if anchor.trim() == "page" { &mut self.on_pages } else { &mut self.elsewhere };
        if !users.contains(style) && users.len() < MAX_STYLES {
            users.insert(style.to_string());
        }
    }

    /// What a style, or the nearest it comes from that says so, says of `what`.
    fn nearest(&self, style: &Style, what: impl Fn(&Style) -> Option<bool>) -> Option<bool> {
        let mut at = Some(style);
        for _ in 0..MAX_PARENTS {
            let style = at?;
            if let Some(said) = what(style) {
                return Some(said);
            }
            at = style.parent.as_ref().and_then(|p| self.styles.get(p));
        }
        None
    }

    /// Has the styles that only frames on pages use place them from the page.
    pub(super) fn finish(&self, parts: &mut [Part]) {
        for style in self.on_pages.difference(&self.elsewhere).filter_map(|name| self.styles.get(name)).filter(|s| s.automatic) {
            let (Some(props), Some(part)) = (&style.props, parts.get_mut(style.part)) else { continue };
            for (way, name) in RELATIONS.into_iter().enumerate() {
                if self.nearest(style, |s| s.relative.get(way).copied().flatten()) == Some(true) {
                    part.set_attr(props, name, "page");
                }
            }
        }
    }
}
