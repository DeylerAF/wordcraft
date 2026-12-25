//! A paragraph's shading and borders: along its rows, and only where floating objects leave them
//! room ([`crate::para::Band`]).

use wordcraft_doc::props::Border;
use wordcraft_geom::Rect;

use crate::para::{Line, ParaLayout};
use crate::{Placed, display};

const NEAR: f32 = 0.01;

/// Some rows of a paragraph with the same room: from `top` to `bottom`, what its shading and
/// borders have there from left to right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rows {
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) spans: Vec<(f32, f32)>,
}

/// The rows of `pl` from line `first` to line `last`, the first of them at `(x, y)`, with the room
/// above and below them down from `top` and up from `bottom`, between `sides`: the outer edges of
/// what is drawn, which reach past the paragraph's own (`own`).
pub(crate) fn rows(
    pl: &ParaLayout,
    (first, last): (&Line, &Line),
    (x, y): (f32, f32),
    (top, bottom): (f32, f32),
    (own, sides): ((f32, f32), (f32, f32)),
) -> Vec<Rows> {
    let (from, to) = (first.top, last.top + last.height);
    let mut rows: Vec<Rows> = Vec::new();
    let mut add = |top: f32, bottom: f32, spans: Vec<(f32, f32)>| {
        if bottom <= top + NEAR {
            return;
        }
        match rows.last_mut() {
            Some(above) if above.spans == spans => above.bottom = bottom,
            _ => rows.push(Rows { top, bottom, spans }),
        }
    };
    let out = |(a, b): (f32, f32)| (if a <= own.0 + NEAR { sides.0 } else { a }, if b >= own.1 - NEAR { sides.1 } else { b });
    let mut done = from;
    for band in pl.bands.iter().filter(|b| b.bottom > from + NEAR && b.top < to - NEAR) {
        add(done, band.top, vec![sides]);
        add(band.top.max(done), band.bottom.min(to), band.spans.iter().map(|(a, b)| out((a + x, b + x))).collect());
        done = band.bottom.min(to);
    }
    add(done, to, vec![sides]);
    // A paragraph without height has its room all the same.
    if rows.is_empty() {
        rows.push(Rows { top: from, bottom: to, spans: vec![sides] });
    }
    for r in &mut rows {
        (r.top, r.bottom) = (r.top - from + y, r.bottom - from + y);
    }
    if let Some(r) = rows.first_mut() {
        r.top = top;
    }
    if let Some(r) = rows.last_mut() {
        r.bottom = bottom;
    }
    rows
}

/// The rectangles that fill `rows`, each as large as it can be, so that they lie over one another
/// where they meet and no edge shows between them.
pub(crate) fn fills(rows: &[Rows]) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        for &(left, right) in &row.spans {
            let holds = |r: &&Rows| r.spans.iter().any(|(a, b)| *a <= left + NEAR && *b >= right - NEAR);
            let above = rows.get(..i).unwrap_or_default().iter().rev().take_while(holds).last().unwrap_or(row);
            let below = rows.get(i..).unwrap_or_default().iter().take_while(holds).last().unwrap_or(row);
            let rect = Rect::new(left, above.top, right - left, below.bottom - above.top);
            if !out.contains(&rect) {
                out.push(rect);
            }
        }
    }
    out
}

/// The visible lines of a border box with corners `(x0, y0)` and `(x1, y1)` (`[top, bottom, left,
/// right]`) around `rows`, ending square as Word draws them: a top or bottom line runs on over half
/// the side line it meets, or half its own width where there is none, so single-line boxes close at
/// the corners; a side line runs on to the outer edge of the top or bottom line it meets, or by half
/// its own width where there is none, unless the box goes on there (`joined`: at the top, at the
/// bottom). Each stops where the rows do that it goes along: a side line has no part beside rows
/// that end before it.
pub(crate) fn rules(items: &mut Vec<Placed>, (x0, y0, x1, y1): (f32, f32, f32, f32), sides: [Option<Border>; 4], joined: [bool; 2], rows: &[Rows]) {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
    let [top, bottom, left, right] = sides.map(|b| b.filter(Border::is_visible));
    let half = |t: &Border| display::rule_width(t) / 2.0;
    // Which of a span's ends are the paragraph's.
    let edges = |(a, b): (f32, f32)| (a <= x0 + NEAR, b >= x1 - NEAR);
    for (t, y, row) in [(top, y0, first), (bottom, y1, last)] {
        let Some(t) = t else { continue };
        let over = |side: Option<Border>| half(&side.unwrap_or(t));
        for &span in &row.spans {
            let ends = edges(span);
            let (a, b) = (if ends.0 { x0 - over(left) } else { span.0 }, if ends.1 { x1 + over(right) } else { span.1 });
            items.push(Placed::Rule { x0: a, y0: y, x1: b, y1: y, border: t });
        }
    }
    for (t, x, at_left) in [(left, x0, true), (right, x1, false)] {
        let Some(t) = t else { continue };
        let end = |o: Option<Border>, joined: bool| if joined { 0.0 } else { half(&o.unwrap_or(t)) };
        let along = |r: &Rows| r.spans.iter().any(|s| if at_left { edges(*s).0 } else { edges(*s).1 });
        let mut i = 0;
        while let Some(run) = rows.get(i..).filter(|r| !r.is_empty()) {
            let n = run.iter().take_while(|r| along(r)).count();
            if let (Some(from), Some(to)) = (run.first(), n.checked_sub(1).and_then(|k| run.get(k))) {
                let a = if i == 0 { y0 - end(top, joined[0]) } else { from.top };
                let b = if i + n == rows.len() { y1 + end(bottom, joined[1]) } else { to.bottom };
                items.push(Placed::Rule { x0: x, y0: a, x1: x, y1: b, border: t });
            }
            i += n.max(1);
        }
    }
}
