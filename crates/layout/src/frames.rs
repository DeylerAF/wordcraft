//! Text frames (`w:framePr`). Paragraphs one after another in the same frame are its text: they are laid out in a box of their
//! own, which is placed as a floating object is, and the text beside it goes around it as the frame says.
//!
//! A frame of the body goes to its place on the page ([`Kind::Page`]), or with the paragraph or the table after it ([`Kind::Text`]), like a
//! floating object anchored there. One that no text follows on its page stays in the text flow ([`Kind::Flow`]), where Word
//! draws it too: below the text before it. So does one higher than the page, of which Word shows only what the page holds, and
//! every frame in the views without pages. Frames are placed one by one: two that say the same place cover each other.
//!
//! In a table cell and in a text box there are no frames: their paragraphs are in line with the text there.

use std::ops::Range;

use super::boxes::{BoxContext, BoxInput, BoxLayout, InFrame, border_room, fit_item, frame_float, layout_box, natural_width};
use super::ctx::Ctx;
use super::floats::{AnchoredFloat, WrapArea, float_rect, floating, join_area, place_waiting, wrap_area};
use super::flow::{add_items, add_notes, notes_on_line, starts_away};
use super::notes::para_notes;
use super::page::{PageBuilder, PageFrame, page_frame};
use super::para::{CellText, FAR};
use super::placed::Placed;
use super::table_flow::table_page_break_before;
use super::{
    Anchor, Arc, Block, Blocks, Counters, Document, Float, FloatAlign, HashMap, ParaLayout, Paragraph, Path, Rect, StoryRef, ViewMode, Wrap,
};
use wordcraft_doc::props::TextFrame;

/// The frames of the body in a layout pass.
#[derive(Default)]
pub(crate) struct Frames {
    /// Whether a style of the document puts its paragraphs in a frame. Most documents have none, and then a paragraph's styles
    /// need not be looked at to know that it is in no frame.
    by_style: bool,
    /// The frames, in the order of the document. None in the views without pages.
    runs: Vec<Run>,
    /// Those placed with a paragraph, laid out, by its block.
    waiting: HashMap<usize, Vec<Arc<FrameBox>>>,
}

impl Frames {
    pub(crate) fn new(doc: &Document) -> Self {
        let by_style = doc.styles.default_para.frame.is_some() || doc.styles.styles.iter().any(|s| s.para.frame.is_some());
        Frames { by_style, ..Default::default() }
    }

    /// The frame that `block` is in, by its place in [`Frames::runs`].
    fn run_of(&self, block: usize) -> Option<usize> {
        let next = self.runs.partition_point(|run| run.blocks.start <= block);
        next.checked_sub(1).filter(|i| self.runs.get(*i).is_some_and(|run| run.blocks.contains(&block)))
    }
}

/// Paragraphs of the body one after another in the same frame.
struct Run {
    blocks: Range<usize>,
    frame: TextFrame,
    kind: Kind,
    /// Whether the first of them starts a new page, and the frame with it.
    new_page: bool,
}

/// Where a frame of the body goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// At a place on the page.
    Page,
    /// With the paragraph or the table after it, which is this block.
    Text(usize),
    /// Where its paragraphs are in the text flow.
    Flow,
}

/// Find the frames of the body and where each goes.
pub(crate) fn find(ctx: &mut Ctx) {
    if flows(ctx) {
        return;
    }
    let mut runs = Vec::new();
    let mut at = 0;
    while at < ctx.doc.body.len() {
        let Some((frame, end)) = frame_at(ctx, &ctx.doc.body, at) else {
            at += 1;
            continue;
        };
        // A paragraph with a page break before it begins another frame like it, on the new page.
        while at < end {
            let next = (at + 1..end).find(|block| new_page(ctx, *block)).unwrap_or(end);
            runs.push(Run { blocks: at..next, frame: frame.clone(), kind: Kind::Flow, new_page: new_page(ctx, at) });
            at = next;
        }
    }
    // From the last one back: the paragraph after a frame is also the one after the frames right before it.
    let mut next: Option<(usize, Option<usize>)> = None;
    for run in runs.iter_mut().rev() {
        let end = run.blocks.end;
        let after = match next {
            _ if ends_section(ctx, end) => None,
            Some((first, after)) if first == end => after,
            _ => text_at(ctx, end),
        };
        run.kind = kind_of(&run.frame, after);
        // A frame in the text flow parts those before it from the paragraph after it, and so does one on a page of its own.
        next = Some((run.blocks.start, after.filter(|_| run.kind != Kind::Flow && !run.new_page)));
    }
    ctx.frames.runs = runs;
}

/// Where the frame `fr` goes, `after` being the paragraph after it. One anchored to the page or its margins is at the top of
/// them when it says no place down.
fn kind_of(fr: &TextFrame, after: Option<usize>) -> Kind {
    match (fr.v_anchor.as_str(), after) {
        ("page" | "margin", _) => Kind::Page,
        (_, Some(at)) => Kind::Text(at),
        (_, None) => Kind::Flow,
    }
}

/// Whether body block `block` is a paragraph with a page break before it.
fn new_page(ctx: &Ctx, block: usize) -> bool {
    ctx.doc.body.get(block).and_then(|b| b.as_para()).is_some_and(|p| ctx.doc.styles.resolve_para(&p.props).page_break_before)
}

/// Whether the body paragraph before block `end` ends a section.
fn ends_section(ctx: &Ctx, end: usize) -> bool {
    end.checked_sub(1).and_then(|last| ctx.doc.body.get(last)).and_then(|b| b.as_para()).is_some_and(|p| p.section.is_some())
}

/// The body block `at` if it is a paragraph or a table that a frame can be placed with: one that shows something, and that does not
/// start on another page or column than the text before it, where the frame stays.
fn text_at(ctx: &Ctx, at: usize) -> Option<usize> {
    let p = match ctx.doc.body.get(at).map(|b| &**b)? {
        Block::Para(p) => p,
        Block::Table(t) => return (t.props.float.is_none() && !table_page_break_before(ctx.doc, t)).then_some(at),
    };
    let shows_nothing = ctx.quiet_marks.binary_search(&at).is_ok()
        || ctx.stacked_marks.binary_search(&at).is_ok()
        || (ctx.mark_hidden(p, None) && ctx.text_hidden(p, None));
    (!shows_nothing && !starts_away(ctx, p)).then_some(at)
}

/// The frame that paragraph `p` is in.
pub(crate) fn frame_of(ctx: &Ctx, p: &Paragraph) -> Option<TextFrame> {
    let may_be = ctx.frames.by_style || p.props.frame.is_some();
    may_be.then(|| ctx.doc.styles.resolve_para(&p.props).frame).flatten()
}

/// Whether block `at` of `blocks`, in a cell with the text of `table`, is a paragraph in a frame. A paragraph before it whose mark
/// is hidden has no space after it then, though the framed one does not go on from its last line (Word).
pub(crate) fn begins_at(ctx: &Ctx, blocks: &Blocks, at: usize, table: Option<&CellText>) -> bool {
    let p = blocks.get(at).and_then(|b| b.as_para());
    p.is_some_and(|p| ctx.doc.styles.resolve_para_in(&p.props, table.map(|t| &t.para)).frame.is_some())
}

/// The frame that block `first` of `blocks` is in, and the block after the last one of it: paragraphs one after another with the
/// same frame properties are in one frame (ECMA-376 Part 1, 17.3.1.11). One that ends a section ends its frame.
pub(crate) fn frame_at(ctx: &Ctx, blocks: &Blocks, first: usize) -> Option<(TextFrame, usize)> {
    let mut p = blocks.get(first)?.as_para()?;
    let frame = frame_of(ctx, p)?;
    let mut end = first + 1;
    while p.section.is_none()
        && let Some(next) = blocks.get(end).and_then(|b| b.as_para()).filter(|next| frame_of(ctx, next).as_ref() == Some(&frame))
    {
        (p, end) = (next, end + 1);
    }
    Some((frame, end))
}

/// Whether the view shows the body without pages to place frames on: each stays in the text flow. The pages of the reading view
/// are as wide as the window, where a place on the printed page means nothing (#8533).
pub(crate) fn flows(ctx: &Ctx) -> bool {
    !matches!(ctx.opts.view, ViewMode::Print)
}

/// Whether body block `block` begins a frame placed apart, and a new page with it.
pub(crate) fn begins_page(ctx: &Ctx, block: usize) -> bool {
    let run = ctx.frames.run_of(block).and_then(|i| ctx.frames.runs.get(i));
    run.is_some_and(|run| run.new_page && run.kind != Kind::Flow && run.blocks.start == block)
}

/// Whether body block `block` is a paragraph in a frame placed apart from the text flow: it takes no room there.
pub(crate) fn placed_apart(ctx: &Ctx, block: usize) -> bool {
    ctx.frames.run_of(block).and_then(|i| ctx.frames.runs.get(i)).is_some_and(|run| run.kind != Kind::Flow)
}

/// The text of a frame: some of the paragraphs of a story ([`BoxInput`] says what the rest is).
pub(crate) struct FrameText<'a> {
    pub(crate) story: StoryRef,
    pub(crate) blocks: &'a Blocks,
    pub(crate) prefix: &'a [u32],
    /// Which of `blocks` are in the frame.
    pub(crate) range: Range<usize>,
    pub(crate) depth: usize,
    /// The page that the frame is on, when it is known.
    pub(crate) page: Option<PageFrame<'a>>,
}

impl FrameText<'_> {
    /// Whether a floating object is anchored in the text.
    fn has_floats(&self) -> bool {
        let mut paragraphs = self.blocks.get(self.range.clone()).unwrap_or_default().iter().filter_map(|b| b.as_para());
        paragraphs.any(|p| p.objects.iter().any(|o| floating(o).is_some()))
    }

    /// Lay the text out in the frame `fr`, `width` wide, with the frame's corner at `corner`: its floating objects are placed from there.
    fn lay(&self, ctx: &mut Ctx, fr: &TextFrame, width: f32, corner: (f32, f32)) -> BoxLayout {
        let blocks: Blocks = self.blocks.get(self.range.clone()).unwrap_or_default().to_vec();
        let frame = self.page.map(|f| PageFrame { origin: (f.origin.0 + corner.0, f.origin.1 + corner.1), ..f });
        let input = BoxInput {
            story: self.story,
            blocks: &blocks,
            prefix: self.prefix,
            width,
            context: BoxContext::Other,
            depth: self.depth,
            frame,
            in_frame: Some(InFrame { first: self.range.start, height: fr.h }),
        };
        layout_box(ctx, input)
    }
}

/// Most times that the text of a frame is laid out again for its own floating objects: a frame placed from its height (aligned to
/// the bottom or the middle) moves when its text does, and its objects with it.
const MAX_RELAYOUTS: usize = 4;

/// Lay out `text` in the frame `fr`, which `place` puts on the page by its size, in a column `width` wide: where the frame is, and
/// its text from the frame's corner. The lists and the equations of the text are counted once.
pub(crate) fn lay_out(ctx: &mut Ctx, text: &FrameText, fr: &TextFrame, width: f32, place: impl Fn(f32, f32) -> Rect) -> (Rect, BoxLayout) {
    let start = (ctx.counters.clone(), ctx.eq_count);
    let lay = |ctx: &mut Ctx, w: f32, at: Rect| {
        (ctx.counters, ctx.eq_count) = start.clone();
        text.lay(ctx, fr, w, (at.x, at.y))
    };
    let mut w = fr.w.unwrap_or(width).clamp(1.0, 1584.0);
    let mut at = place(w, fr.h.unwrap_or(0.0));
    let mut laid = lay(ctx, w, at);
    if fr.w.is_none() && text.range.len() == 1 {
        // Without a width of its own it is as wide as its text when that is one line, and else as wide as the column.
        let one_line = laid.paragraphs(text.story).next().filter(|pl| pl.lines.len() == 1);
        let fitted = one_line.map_or(w, |pl| natural_width(pl).clamp(1.0, 1584.0));
        if (fitted - w).abs() > 0.01 {
            w = fitted;
            at = place(w, height(fr, &laid));
            laid = lay(ctx, w, at);
        }
    }
    let mut rect = place(w, height(fr, &laid));
    if text.has_floats() {
        let settled = |rect: Rect, at: Rect| (rect.x - at.x).abs() < 0.01 && (rect.y - at.y).abs() < 0.01;
        for _ in 0..MAX_RELAYOUTS {
            if settled(rect, at) {
                break;
            }
            at = rect;
            laid = lay(ctx, w, at);
            rect = place(w, height(fr, &laid));
        }
        // Still moving (its text going back and forth around an object): the frame stays where it ended up, as high as its text
        // is there.
        if !settled(rect, at) {
            laid = lay(ctx, w, rect);
            rect.h = height(fr, &laid);
        }
    }
    cut(&mut laid, fr, text.story, rect);
    (rect, laid)
}

/// How high the frame `fr` is with its text laid out as `laid`: the space after its last paragraph is in it.
fn height(fr: &TextFrame, laid: &BoxLayout) -> f32 {
    fr.h.map_or(laid.height, |h| if fr.h_exact { h } else { h.max(laid.height) })
}

/// Cut the text off at the edges of the frame `fr` at `rect`, as Word does: at its top and its bottom, which cuts through a line of
/// a frame of an exact height or through letters higher than their line, and at its sides with the borders of the text and the
/// distance from the text beside it. Letters of a drop cap reach below a frame that has no exact height. The floating objects of
/// the text are placed apart from it and stay whole.
fn cut(laid: &mut BoxLayout, fr: &TextFrame, story: StoryRef, rect: Rect) {
    if fr.h_exact && laid.height > rect.h + 0.01 {
        leave_out(laid, rect.h);
    }
    let (left, right) = border_sides(laid, story);
    let apart = if fr.h_space.is_finite() { fr.h_space.clamp(0.0, 1584.0) } else { 0.0 };
    let height = if fr.cap.is_some() && !fr.h_exact { FAR } else { rect.h };
    for item in &mut laid.items {
        if let Placed::Lines { story: of, para, l0, x, y, .. } = item
            && *of == story
        {
            let top = para.lines.get(*l0).map_or(0.0, |line| line.top);
            let edges = Rect::new(-left - apart - *x, top - *y, rect.w + left + right + 2.0 * apart, height);
            Arc::make_mut(para).cut = Some(edges);
        }
    }
}

/// Leave out of `laid` what begins below `height`, but for its floating objects.
fn leave_out(laid: &mut BoxLayout, height: f32) {
    let behind = laid.layers.behind;
    let mut object = vec![false; laid.items.len()];
    for r in std::iter::once(0..behind).chain(laid.layers.over.iter().map(|(_, r)| behind + r.start..behind + r.end)) {
        object.get_mut(r).unwrap_or_default().fill(true);
    }
    let mut left = Vec::with_capacity(laid.items.len());
    // How many of the items before each one are left, and before the end.
    let mut place = Vec::with_capacity(laid.items.len() + 1);
    for (item, object) in std::mem::take(&mut laid.items).into_iter().zip(object) {
        place.push(left.len());
        left.extend(if object { Some(item) } else { begun_above(item, height) });
    }
    place.push(left.len());
    let now = |i: usize| place.get(behind + i).map_or(0, |n| n.saturating_sub(behind));
    laid.layers.over.iter_mut().for_each(|(_, r)| *r = now(r.start)..now(r.end));
    laid.items = left;
}

/// What of `item`, of the text of a frame `height` high, begins inside it: its lines that do, the whole of them.
fn begun_above(item: Placed, height: f32) -> Option<Placed> {
    let Placed::Lines { story, path, para, l0, l1, x, y, turn } = item else { return fit_item(item, height, &mut true) };
    let top = para.lines.get(l0)?.top;
    let begin = para.lines.get(l0..l1.min(para.lines.len()))?.iter().take_while(|line| y + line.top - top < height - 0.01).count();
    (begin > 0).then_some(Placed::Lines { story, path, para, l0, l1: l0 + begin, x, y, turn })
}

/// Where a frame `w` by `h` goes with the paragraph whose top is at `y` in the column `col` (left edge, width).
pub(crate) fn frame_rect(page: Option<PageFrame>, (col, y): ((f32, f32), f32), (w, h): (f32, f32), (fr, float): (&TextFrame, &Float)) -> Rect {
    let mut r = float_rect(page, col, y, w, h, float);
    // The letters of a drop cap that are placed on the page stand in its margin, beside the text: at the left, or at the right when
    // they are aligned there. Any others are at the column's edge ([`frame_float`]).
    if let Some(page) = page.filter(|_| fr.cap.is_some() && float.h_rel == Anchor::Page && fr.x.abs() < 0.06) {
        let gap = if fr.h_space.is_finite() { fr.h_space.clamp(0.0, 1584.0) } else { 0.0 };
        let (left, right) = page.text_sides();
        match PageFrame::h_align(Some(&page), float.h_align) {
            None | Some(FloatAlign::Start) => r.x = left - r.w - gap,
            Some(FloatAlign::End) => r.x = right + gap,
            Some(_) => {}
        }
    }
    page.map_or(r, |page| kept_on(r, &page))
}

/// The frame at `r` moved onto the page as far as it reaches past an edge of it, but for the right one: Word leaves it there.
pub(crate) fn kept_on(mut r: Rect, page: &PageFrame) -> Rect {
    let (left, top) = (-page.sides().2 - page.origin.0, -page.origin.1);
    r.x = r.x.max(left);
    r.y = r.y.min(top + page.sect.page_h - r.h).max(top);
    r
}

/// How far down the text has to go on for the frame of `float` at `r` to be beside it. An offset down does not count: a frame may be in
/// the margin below the text for that.
fn needs(r: Rect, float: &Float) -> f32 {
    r.bottom() - float.y.max(0.0)
}

/// How far the borders of the frame's text reach past its left and right sides.
fn border_sides(laid: &BoxLayout, story: StoryRef) -> (f32, f32) {
    laid.paragraphs(story)
        .filter_map(|pl| pl.rp.borders.map(|b| (b, pl.rp.visual_indents())))
        .fold((0.0f32, 0.0f32), |(l, r), (b, (il, ir))| (l.max(border_room(b.left) - il), r.max(border_room(b.right) - ir)))
}

/// What the text around a frame at `rect` keeps clear of: the frame with the borders of its text (`sides`) and its distances from
/// the text. `None` for one that the text runs under.
pub(crate) fn frame_area(rect: Rect, float: &Float, laid: &BoxLayout, story: StoryRef) -> Option<WrapArea> {
    let (left, right) = border_sides(laid, story);
    wrap_area(rect.inset(-left, 0.0, -right, 0.0), float, None)
}

/// Place the frame `fr` with the text `text` in a box `width` wide (a header, a note) whose text is at `y`: where it is, and its
/// text from its corner.
pub(crate) fn in_box(ctx: &mut Ctx, text: &FrameText, fr: &TextFrame, (width, y): (f32, f32)) -> (Rect, BoxLayout) {
    let float = frame_float(fr);
    lay_out(ctx, text, fr, width, |w, h| frame_rect(text.page, ((0.0, width), y), (w, h), (fr, &float)))
}

/// A frame of the body that is placed with the paragraph after it, laid out.
pub(crate) struct FrameBox {
    blocks: Range<usize>,
    frame: TextFrame,
    float: Float,
    size: (f32, f32),
    laid: BoxLayout,
    /// Where its lists and its equations count from, for laying it out again.
    start: (Counters, u32),
    /// Whether its text depends on where it is: it holds a floating object or shows the page's number.
    moves: bool,
}

/// The key of frame `k` of those placed with a paragraph, among the floating objects of the paragraph.
fn key(k: usize) -> usize {
    usize::MAX - k
}

/// Take the body paragraph `block` out of the text flow with the rest of its text frame, when it is the first of one: the frame is
/// placed on the page, or left for the paragraph after it. Whether it is out of the flow: `false` for one in no frame, or in one
/// that stays in the flow. The text of the body starts at `body_top` on a new page.
pub(crate) fn take_out(ctx: &mut Ctx, pb: &mut PageBuilder, block: usize, body_top: f32) -> bool {
    let Some((i, run)) = ctx.frames.run_of(block).and_then(|i| Some((i, ctx.frames.runs.get(i)?))) else { return false };
    if run.kind == Kind::Flow || run.blocks.start < block {
        return run.kind != Kind::Flow;
    }
    let (frame, blocks, kind) = (run.frame.clone(), run.blocks.clone(), run.kind);
    if run.new_page && !pb.at_page_top() {
        pb.new_page(block, body_top);
    }
    let start = (ctx.counters.clone(), ctx.eq_count);
    let apart = match kind {
        Kind::Page => put_on_page(ctx, pb, &frame, blocks),
        // Laid out with the first one of those that go with the same paragraph.
        Kind::Text(_) if i.checked_sub(1).and_then(|before| ctx.frames.runs.get(before)).is_some_and(|before| before.kind == kind) => return true,
        Kind::Text(at) => leave_for(ctx, pb, i, at),
        Kind::Flow => false,
    };
    if !apart {
        // It is higher than a page, alone or with those after it.
        (ctx.counters, ctx.eq_count) = start;
        if let Some(run) = ctx.frames.runs.get_mut(i) {
            run.kind = Kind::Flow;
        }
    }
    apart
}

fn body_text<'a>(ctx: &Ctx<'a>, page: PageFrame<'a>, range: Range<usize>) -> FrameText<'a> {
    FrameText { story: StoryRef::Body, blocks: &ctx.doc.body, prefix: &[], range, depth: 0, page: Some(page) }
}

/// Put the frame `fr` with the body blocks `range` at its place on the page. One that shows more text than a page has room for
/// stays in the flow, where the text goes on on the next one.
fn put_on_page(ctx: &mut Ctx, pb: &mut PageBuilder, fr: &TextFrame, range: Range<usize>) -> bool {
    let at = (range.start, key(0));
    let here = pb.pages.len().saturating_sub(1);
    // An earlier page that keeps room for it: the text before it went on to this one for that, and with it the frame's own
    // paragraphs. It is where its room is.
    let earlier = pb.early.iter().filter(|(page, v)| **page < here && v.iter().any(|(b, k, _)| (*b, *k) == at)).map(|(page, _)| *page).max();
    let mut frame = page_frame(pb, ctx.mirror);
    if let Some(page) = earlier.and_then(|page| pb.pages.get(page)) {
        frame.number = page.number;
    }
    let float = frame_float(fr);
    (ctx.fields.page, ctx.fields.page_format) = (frame.number, pb.page_format);
    let text = body_text(ctx, frame, range);
    let (col, y) = ((pb.col_x(), pb.col_w()), pb.y);
    let (rect, laid) = lay_out(ctx, &text, fr, col.1, |w, h| frame_rect(Some(frame), (col, y), (w, h), (fr, &float)));
    if laid.height.min(rect.h) > pb.sect.page_h {
        return false;
    }
    if let Some(page) = earlier {
        // Columns that are balanced are laid out several times, but the pages before them stay: it is there already then.
        let first = Path::top(at.0);
        let there = |it: &Placed| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == first);
        if !pb.pages.get(page).is_some_and(|p| p.items.iter().any(there)) {
            put(ctx, pb, page, laid, rect);
        }
        ctx.floats_above.insert(at, None);
        return true;
    }
    let area = frame_area(rect, &float, &laid, StoryRef::Body);
    let own: Vec<WrapArea> = laid.wraps.iter().map(|a| moved(a, rect)).collect();
    put(ctx, pb, here, laid, rect);
    // The body text wraps around it as its wrap mode says, and around its floating objects as theirs say: the text after it, and
    // the text before it on the page once the page is laid out again with the frame known from its start.
    let known = |a: &&WrapArea| (a.0.y < pb.y - 0.5 || in_columns_before(pb, a)) && has_room_beside(pb, a);
    let above = area.as_ref().filter(known).map(|a| (here, a.clone()));
    ctx.floats_above.insert(at, above);
    if let Some(area) = area {
        pb.framed.push(area.0);
        join_area(pb, at, area);
    }
    // They obstruct the page's top as the frame does: a page they reach into is not fresh.
    pb.framed.extend(own.iter().map(|a| a.0));
    pb.excl.extend(own);
    true
}

/// Whether the wrap area `area` of a frame reaches into the columns before the current one, whose text is laid out.
pub(crate) fn in_columns_before(pb: &PageBuilder, area: &WrapArea) -> bool {
    let left = pb.sect.margin_left + pb.sect.gutter;
    let reaches = |(x, w): &(f32, f32)| area.0.x < left + x + w - 0.5 && area.0.right() > left + x + 0.5;
    area.0.bottom() > pb.top && pb.cols.iter().take(pb.col).any(reaches)
}

/// Whether the text laid out before a frame on the page still has room there beside, above and below its wrap area `area`. If not,
/// the text runs under the frame, rather than going on to the next page with the frame.
fn has_room_beside(pb: &PageBuilder, area: &WrapArea) -> bool {
    let (x0, x1) = (pb.col_x(), pb.col_x() + pb.col_w());
    let text = pb.y - pb.top;
    if pb.col > 0 || text <= 0.5 {
        return pb.col > 0;
    }
    // Text beside it needs an inch at least; else the whole width of the column is taken.
    let (left, right) = ((area.0.x - x0).max(0.0), (x1 - area.0.right()).max(0.0));
    let beside = if area.1 { 0.0 } else { [left, right].into_iter().filter(|w| *w >= 72.0).sum::<f32>() };
    let covered = (area.0.bottom().min(pb.orig_bottom) - area.0.y.max(pb.top)).max(0.0);
    let taken = covered * (1.0 - (beside / (x1 - x0).max(1.0)).min(1.0));
    // The lines beside it do not fill their room to the last point, and the paragraphs there may need a line more.
    let lost = (covered * 0.15 + 24.0).min(text * 0.15);
    text + taken + lost <= pb.orig_bottom - pb.top
}

/// The wrap area `area` of a box, on the page of the box at `rect`.
pub(crate) fn moved(area: &WrapArea, rect: Rect) -> WrapArea {
    let mut a = area.clone();
    (a.0.x, a.0.y) = (a.0.x + rect.x, a.0.y + rect.y);
    a
}

/// Lay the frame at `first` of [`Frames::runs`] out, and those right after it that go with the same paragraph, which is at `at`.
/// `false` when one is higher than the page: the first one then stays in the flow, where its text goes on on the next page.
fn leave_for(ctx: &mut Ctx, pb: &mut PageBuilder, first: usize, at: usize) -> bool {
    (ctx.fields.page, ctx.fields.page_format) = (pb.number, pb.page_format);
    let page = page_frame(pb, ctx.mirror);
    let (col, y) = ((pb.col_x(), pb.col_w()), pb.y);
    let from = ctx.frames.runs.get(first).map_or(0, |run| run.blocks.start);
    // Those before it that have been left for the paragraph: a frame with a place on the page is between them.
    let mut waiting: Vec<_> = ctx.frames.waiting.get(&at).into_iter().flatten().filter(|f| f.blocks.start < from).cloned().collect();
    for i in first.. {
        let Some(run) = ctx.frames.runs.get(i).filter(|run| run.kind == Kind::Text(at)) else { break };
        crate::work::steps(1);
        let (frame, blocks, start) = (run.frame.clone(), run.blocks.clone(), (ctx.counters.clone(), ctx.eq_count));
        let float = frame_float(&frame);
        let text = body_text(ctx, page, blocks.clone());
        let (rect, laid) = lay_out(ctx, &text, &frame, col.1, |w, h| frame_rect(Some(page), (col, y), (w, h), (&frame, &float)));
        if rect.h > pb.sect.page_h {
            return false;
        }
        let moves = !laid.wraps.is_empty() || text.has_floats() || laid.paragraphs(StoryRef::Body).any(|pl| pl.has_page_fields);
        waiting.push(Arc::new(FrameBox { blocks, frame, float, size: (rect.w, rect.h), laid, start, moves }));
    }
    ctx.frames.waiting.insert(at, waiting);
    true
}

/// A frame placed with a paragraph: its key among the paragraph's floating objects, and where it is.
pub(crate) struct Waiting {
    pub(crate) key: usize,
    pub(crate) rect: Rect,
    frame: Arc<FrameBox>,
}

impl Waiting {
    /// What the text keeps clear of with the frame at `rect`.
    pub(crate) fn area(&self, rect: Rect) -> Option<WrapArea> {
        frame_area(rect, &self.frame.float, &self.frame.laid, StoryRef::Body)
    }
}

/// Whether frames are placed with body paragraph `block`.
pub(crate) fn beside(ctx: &Ctx, block: usize) -> bool {
    ctx.frames.waiting.contains_key(&block)
}

/// Where the frames placed with the body paragraph at `block` go with its top at `top` in the current column.
pub(crate) fn waiting_at(ctx: &Ctx, pb: &PageBuilder, block: usize, top: f32) -> Vec<Waiting> {
    let Some(waiting) = ctx.frames.waiting.get(&block).filter(|_| !pb.web) else { return Vec::new() };
    let page = page_frame(pb, ctx.mirror);
    let col = (pb.col_x(), pb.col_w());
    let known = pb.early.get(&pb.pages.len().saturating_sub(1)).map_or(&[][..], |v| v.get(..pb.seeded).unwrap_or_default());
    let place = |(k, f): (usize, &Arc<FrameBox>)| {
        let rect = frame_rect(Some(page), (col, top), f.size, (&f.frame, &f.float));
        let mut at = Waiting { key: key(k), frame: f.clone(), rect };
        // The text before it goes around it, and has taken the paragraph down for that: the frame stays where it was.
        let seed = known.iter().find(|(b, k, _)| (*b, *k) == (block, at.key)).map(|(.., area)| area.0.y);
        if let Some((seed, area)) = seed.zip(at.area(rect)) {
            at.rect.y += seed - area.0.y;
        }
        at
    };
    waiting.iter().enumerate().map(place).collect()
}

/// Place the frames that are placed with the table at `block`, which begins where the text is now: a table narrower than the room
/// beside them stands there, any other goes below them. They go to the next page with it when they do not fit on this one.
pub(crate) fn before_table(ctx: &mut Ctx, pb: &mut PageBuilder, block: usize, body_top: f32) {
    if pb.web || !beside(ctx, block) {
        return;
    }
    if !pb.at_page_top() && room(ctx, pb, block, pb.y) > pb.bottom + 0.01 {
        pb.advance(block, body_top);
    }
    let rects = place_waiting(ctx, pb, block, pb.y);
    draw(ctx, pb, block, &rects);
}

/// How far down the page the text has to go on for the frames placed with the body paragraph at `block` to be beside it with its
/// top at `top`. Those that the text runs under do not count.
pub(crate) fn room(ctx: &Ctx, pb: &PageBuilder, block: usize, top: f32) -> f32 {
    let frames = waiting_at(ctx, pb, block, top);
    let around = frames.iter().filter(|w| w.frame.float.wrap != Wrap::InFrontOfText);
    around.map(|w| needs(w.rect, &w.frame.float)).fold(top, f32::max)
}

/// The footnotes that the frames placed with body paragraph `block` refer to, in order.
pub(crate) fn notes(ctx: &Ctx, block: usize) -> Vec<u32> {
    let frames = ctx.frames.waiting.get(&block).into_iter().flatten();
    frames.flat_map(|f| framed_paragraphs(ctx.doc, &f.laid.items)).flat_map(|(p, pl)| para_notes(ctx.doc, p, &pl)).map(|(_, id)| id).collect()
}

/// The body paragraphs that `items` show, with their layouts.
fn framed_paragraphs<'a>(doc: &'a Document, items: &[Placed]) -> Vec<(&'a Paragraph, Arc<ParaLayout>)> {
    let paragraph = |it: &Placed| match it {
        Placed::Lines { story: StoryRef::Body, path, para, .. } => {
            let block = *path.0.first()? as usize;
            Some((doc.body.get(block)?.as_para()?, para.clone()))
        }
        _ => None,
    };
    items.iter().filter_map(paragraph).collect()
}

/// Draw the frames placed with body paragraph `block` where `rects` has them.
pub(crate) fn draw(ctx: &mut Ctx, pb: &mut PageBuilder, block: usize, rects: &HashMap<usize, AnchoredFloat>) {
    let Some(waiting) = ctx.frames.waiting.get(&block).filter(|_| !pb.web).cloned() else { return };
    let here = pb.pages.len().saturating_sub(1);
    for (k, f) in waiting.iter().enumerate() {
        let Some(rect) = rects.get(&key(k)).map(|r| r.rect()) else { continue };
        let mut laid = f.laid.clone();
        if f.moves {
            // Its objects are placed from where it is now, and its page is known.
            (ctx.fields.page, ctx.fields.page_format) = (pb.number, pb.page_format);
            let now = (std::mem::replace(&mut ctx.counters, f.start.0.clone()), std::mem::replace(&mut ctx.eq_count, f.start.1));
            laid = body_text(ctx, page_frame(pb, ctx.mirror), f.blocks.clone()).lay(ctx, &f.frame, rect.w, (rect.x, rect.y));
            cut(&mut laid, &f.frame, StoryRef::Body, rect);
            (ctx.counters, ctx.eq_count) = now;
        }
        let own: Vec<WrapArea> = laid.wraps.iter().map(|a| moved(a, rect)).collect();
        put(ctx, pb, here, laid, rect);
        pb.excl.extend(own);
    }
}

/// Put the text of a frame, laid out as `laid`, on page `page` (by index) at `rect`, with the footnotes that it refers to. As with
/// a piece of the text flow, what is behind the text goes to the front of the page's items, and its floating objects are over the
/// text laid out later.
fn put(ctx: &mut Ctx, pb: &mut PageBuilder, page: usize, laid: BoxLayout, rect: Rect) {
    for (p, pl) in framed_paragraphs(ctx.doc, &laid.items) {
        let notes = para_notes(ctx.doc, p, &pl);
        let mut new_notes = Vec::new();
        for line in &pl.lines {
            new_notes.extend(notes_on_line(ctx, pb, line, &notes, &new_notes));
        }
        add_notes(pb, new_notes, &notes, pl.lines.last().map_or(0, |line| line.c1));
    }
    let (behind, items, over) = laid.parts(rect);
    add_items(pb, page, behind, items, over);
}
