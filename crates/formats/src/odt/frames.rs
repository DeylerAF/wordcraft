//! Where a frame that stands on a page is measured from.
//!
//! The style of a frame may place it from its paragraph (`style:horizontal-rel="paragraph"`) though
//! the frame is anchored to the page and has none. LibreOffice measures it from the edges of the
//! paper then; the shared reader did from those of the text, a margin further in.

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
}

/// The styles of a file's frames, and what the frames that have them are anchored to.
#[derive(Default)]
pub(super) struct Frames {
    styles: HashMap<String, Style>,
    open: Option<(String, Style)>,
    on_pages: HashSet<String>,
    elsewhere: HashSet<String>,
}

impl Frames {
    /// Is there a style that places a frame from its paragraph?
    pub(super) fn any(&self) -> bool {
        self.styles.values().any(|style| style.relative.contains(&Some(true)))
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

    /// An element of the text.
    pub(super) fn used(&mut self, attrs: &Attrs) {
        let (Some(style), Some(anchor)) = (attrs.get("draw:style-name"), attrs.get("text:anchor-type")) else { return };
        let users = if anchor.trim() == "page" { &mut self.on_pages } else { &mut self.elsewhere };
        if !users.contains(style) && users.len() < MAX_STYLES {
            users.insert(style.to_string());
        }
    }

    /// Does a style, or the nearest it comes from that says so, place a frame from its paragraph?
    fn is_relative(&self, style: &Style, way: usize) -> bool {
        let mut at = Some(style);
        for _ in 0..MAX_PARENTS {
            let Some(style) = at else { break };
            if let Some(said) = style.relative.get(way).copied().flatten() {
                return said;
            }
            at = style.parent.as_ref().and_then(|p| self.styles.get(p));
        }
        false
    }

    /// Has the styles that only frames on pages use place them from the page.
    pub(super) fn finish(&self, parts: &mut [Part]) {
        for style in self.on_pages.difference(&self.elsewhere).filter_map(|name| self.styles.get(name)).filter(|s| s.automatic) {
            let (Some(props), Some(part)) = (&style.props, parts.get_mut(style.part)) else { continue };
            for (way, name) in RELATIONS.into_iter().enumerate() {
                if self.is_relative(style, way) {
                    part.set_attr(props, name, "page");
                }
            }
        }
    }
}
