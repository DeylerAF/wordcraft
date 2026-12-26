use super::ctx::{Ctx, Joining, page_anchored};
use super::floats::{
    AnchoredFloat, AreaKind, Layer, ObjFrame, ObjectPlacement, WrapArea, align_in, drawing_wrap, drawn_size, float_rect, floating, left_out_objects,
    place_objects, rel_exclusions, wrap_area,
};
use super::flow::again;
use super::frames;
use super::page::{PageFrame, margin_y, stacked};
use super::placed::Placed;
use super::table_flow::below;
use super::{
    Anchor, Arc, Block, Blocks, Border, Document, Float, FloatAlign, HashMap, ParaLayout, Paragraph, Path, Rect, StoryRef, TableFloat, TextDirection,
    Wrap, WrapText, para, para_box, table,
};

/// Cell identity is independent of optional table-style formatting.
pub(crate) enum BoxContext<'a> {
    Other,
    /// Outer cell edges relative to its text origin (not including wrap distances).
    Cell {
        text: Option<&'a para::CellText>,
        left: f32,
        right: f32,
        /// False for a turned text frame: its x axis becomes page y after rotation.
        clamp: bool,
    },
}

pub(crate) struct BoxInput<'a> {
    pub(crate) story: StoryRef,
    pub(crate) blocks: &'a Blocks,
    pub(crate) prefix: &'a [u32],
    pub(crate) width: f32,
    pub(crate) context: BoxContext<'a>,
    pub(crate) depth: usize,
    pub(crate) frame: Option<PageFrame<'a>>,
    /// For the text of a text frame, whose paragraphs are in no frame here.
    pub(crate) in_frame: Option<InFrame>,
}

/// What the text of a text frame has to know of it.
#[derive(Clone, Copy)]
pub(crate) struct InFrame {
    /// Which block of the story (or of the cell) its first one is.
    pub(crate) first: usize,
    /// How high the frame says it is, at least or exactly.
    pub(crate) height: Option<f32>,
}

impl<'a> BoxInput<'a> {
    pub(crate) fn other(story: StoryRef, blocks: &'a Blocks, width: f32, depth: usize, frame: Option<PageFrame<'a>>) -> Self {
        Self { story, blocks, prefix: &[], width, context: BoxContext::Other, depth, frame, in_frame: None }
    }

    pub(crate) fn cell(story: StoryRef, blocks: &'a Blocks, prefix: &'a [u32], width: f32, cell: Option<&'a para::CellText>, depth: usize) -> Self {
        let context = BoxContext::Cell { text: cell, left: 0.0, right: width, clamp: false };
        Self { story, blocks, prefix, width, context, depth, frame: None, in_frame: None }
    }
}

struct ParagraphSpacing<'a> {
    index: usize,
    listed: bool,
    style: &'a str,
    contextual: bool,
    before_auto: bool,
    space_before: f32,
    allow_same_style_space: bool,
    previous_style: Option<&'a (String, bool)>,
    previous_listed: bool,
    previous_after_auto: bool,
    previous_after: &'a mut f32,
    y: &'a mut f32,
    sum_paragraph_spacing: bool,
}

struct TableBlockContext<'ctx, 'state, 'doc> {
    ctx: &'ctx mut Ctx<'doc>,
    story: StoryRef,
    table: &'state wordcraft_doc::Table,
    path: &'state [u32],
    width: f32,
    frame: Option<PageFrame<'state>>,
    in_cell: bool,
    depth: usize,
    y: &'state mut f32,
    items: &'state mut Vec<Placed>,
    exclusions: &'state mut Vec<WrapArea>,
    float_tables: &'state mut Vec<Rect>,
    table_areas: &'state mut Vec<Rect>,
    page_table_wraps: &'state mut Vec<WrapArea>,
    previous_after: &'state mut f32,
    previous_style: &'state mut Option<(String, bool)>,
}

fn paragraph_spacing(input: ParagraphSpacing<'_>) -> (bool, f32) {
    let ParagraphSpacing {
        index,
        listed,
        style,
        contextual,
        before_auto,
        space_before,
        allow_same_style_space,
        previous_style,
        previous_listed,
        previous_after_auto,
        previous_after,
        y,
        sum_paragraph_spacing,
    } = input;
    let contextual = contextual && !allow_same_style_space;
    let mut before = space_before;
    if let Some((previous, previous_contextual)) = previous_style
        && previous == style
        && !allow_same_style_space
    {
        if *previous_contextual {
            *y -= *previous_after;
            before = (before - *previous_after).max(0.0);
            *previous_after = 0.0;
        }
        if contextual {
            before = 0.0;
        }
    }
    if index > 0 && previous_listed && listed {
        if previous_after_auto {
            *y -= *previous_after;
            *previous_after = 0.0;
        }
        if before_auto {
            before = 0.0;
        }
    }
    if before_auto && index == 0 {
        before = 0.0;
    } else if index > 0 && before > 0.0 && *previous_after > 0.0 && !sum_paragraph_spacing {
        before = (before - *previous_after).max(0.0);
    }
    (contextual, before)
}

fn layout_table_block(input: TableBlockContext<'_, '_, '_>) -> bool {
    let TableBlockContext {
        ctx,
        story,
        table: t,
        path,
        width,
        frame,
        in_cell,
        depth,
        y,
        items,
        exclusions,
        float_tables,
        table_areas,
        page_table_wraps,
        previous_after,
        previous_style,
    } = input;
    if depth > 8 {
        return false;
    }
    // Page tables do not contribute to the footer text's intrinsic height.
    if frame.is_none()
        && !in_cell
        && matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == wordcraft_doc::PartKind::Footer))
        && t.props.float.is_some_and(|f| f.v_rel == Anchor::Page)
    {
        return false;
    }
    let layout = table::layout_table(ctx, story, t, path, width, depth + 1, in_cell);
    let (tx, ty) = match t.props.float {
        Some(float) => {
            let place = FloatPlace { shift: table::float_offset_shift(ctx, t), modern: ctx.doc.settings.effective_compat_mode() >= 15 };
            let (rect, area) = box_float_table_rect(frame, width, *y, &layout, &float, place, float_tables);
            exclusions.push((area, false, None, WrapText::BothSides, AreaKind::Table));
            float_tables.push(area);
            table_areas.push(area);
            if float.v_rel == Anchor::Page {
                page_table_wraps.push((area, false, None, WrapText::BothSides, AreaKind::Table));
            }
            (rect.x, rect.y)
        }
        None => (layout.x, below(exclusions, *y, layout.x, layout.x + layout.width)),
    };
    let mut row_y = ty;
    for row in &layout.rows {
        for item in &row.items {
            let mut item = item.clone();
            item.translate(tx, row_y);
            items.push(item);
        }
        row_y += row.height;
    }
    if t.props.float.is_none() {
        *y = row_y;
        *previous_after = 0.0;
        *previous_style = None;
    }
    true
}

/// Whether `story` is a header in a document of Word 2010's layout or older (compatibility mode
/// below 15), whose text keeps its place beside the header's own floating objects (#6805).
fn is_legacy_header(ctx: &Ctx, story: StoryRef) -> bool {
    ctx.doc.settings.effective_compat_mode() < wordcraft_doc::COMPAT_MODE_CURRENT
        && matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == wordcraft_doc::PartKind::Header))
}

/// Whether `story` is a footer in a document of Word 2007 to Word 2010's layout (compatibility
/// modes 12 to 14), whose text keeps its place beside the footer's own floating objects (#6805).
/// Word 2003's layout (mode 11) places them otherwise, not modelled here.
fn is_legacy_footer(ctx: &Ctx, story: StoryRef) -> bool {
    matches!(ctx.doc.settings.effective_compat_mode(), 12..=14)
        && matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == wordcraft_doc::PartKind::Footer))
}

/// How far a top and bottom object at `r` in such a footer, with its distance above, reaches
/// above the footer's text (whose top is 0); zero for one starting lower, which takes no room.
fn legacy_footer_reach_of(float: &wordcraft_doc::para::Float, r: Rect) -> f32 {
    let above = if float.dist_top.is_finite() { float.dist_top.clamp(0.0, 1584.0) } else { 0.0 };
    let top = float.spin().bounds(r).y;
    if float.wrap == Wrap::TopAndBottom && top < 0.0 { (above - top).max(0.0) } else { 0.0 }
}

/// Whether an object wrapped `wrap` leaves a legacy header's or footer's own text in place:
/// Square and Top and Bottom ones in every legacy mode (`legacy`), Tight and Through ones in the
/// mode measured for them (`contours`, mode 14).
fn keeps_legacy_text(legacy: bool, contours: bool, wrap: Wrap) -> bool {
    (legacy && matches!(wrap, Wrap::TopAndBottom | Wrap::Square)) || (contours && matches!(wrap, Wrap::Tight | Wrap::Through))
}

/// Place an object of a legacy footer set at `r`: placed on the page (`frame`), one reaching past
/// its bottom edge is moved up to end there (the box ends the footer distance above it). Returns
/// how far it reaches above the footer's text, measured where it was set.
fn place_legacy_footer_object(frame: Option<PageFrame>, float: &wordcraft_doc::para::Float, r: &mut Rect) -> f32 {
    let reach = legacy_footer_reach_of(float, *r);
    if let Some(frame) = frame {
        let page_bottom = frame.sect.page_h - frame.origin.1;
        if r.bottom() > page_bottom {
            r.y = page_bottom - r.h;
        }
    }
    reach
}

/// Where a top and bottom object at `r` starts and ends for such a header.
/// The distance below it counts (Word: 14.4 pt more for 14.4 pt); the one above neither moves it
/// nor makes the header taller.
fn legacy_reach_of(float: &wordcraft_doc::para::Float, r: Rect) -> Option<(f32, f32)> {
    let below = if float.dist_bottom.is_finite() { float.dist_bottom.clamp(0.0, 1584.0) } else { 0.0 };
    let bounds = float.spin().bounds(r);
    (float.wrap == Wrap::TopAndBottom).then_some((bounds.y, bounds.bottom() + below))
}

/// The bottom of the lowest top and bottom object (`reach`) that starts above `text_bottom`, the
/// end of the header's text with the space after its last paragraph (Word counts an object
/// starting in it). Word also counts one starting a little further down (about 25 pt below one
/// line of text), not modelled here. Zero when there is none.
fn legacy_header_reach(text_bottom: f32, reach: &[(f32, f32)]) -> f32 {
    reach.iter().filter(|(top, _)| *top < text_bottom).map(|(_, bottom)| *bottom).fold(0.0, f32::max)
}

/// Lay out a block list into a free-standing box of `width` (no page breaks): table cells,
/// headers, footers, notes, text boxes. Returns items relative to (0, 0) and the height. `frame`
/// says where the box sits on its page, for floating objects positioned relative to the page or
/// its margins; without it (cells, notes, text boxes) they're positioned in the box.
pub(crate) fn layout_box(ctx: &mut Ctx, input: BoxInput<'_>) -> BoxLayout {
    let BoxInput { story, blocks, prefix, width, context, depth, frame, in_frame } = input;
    // Deletions in balloons leave the body's text only: a header, note or text box keeps its own
    // inline (restored for the story around this box when it's done).
    let outer_hide = std::mem::replace(&mut ctx.hide_deleted, ctx.opts.hides_deleted(story));
    let empty_cell = para::CellText::default();
    let (in_cell, table, cell_edges) = match context {
        BoxContext::Other => (false, None, None),
        BoxContext::Cell { text, left, right, clamp } => (true, Some(text.unwrap_or(&empty_cell)), clamp.then_some((left, right))),
    };
    // Word 16.113.3: the override applies in modes 11/12/14, but not mode 15.
    let allow_same_style_space =
        in_cell && ctx.doc.settings.allow_space_of_same_style_in_table && matches!(ctx.doc.settings.effective_compat_mode(), 11 | 12 | 14);
    let mut items = Vec::new();
    // Which of them are the floating objects'.
    let mut layers = Layers::default();
    // Wrap areas of the box's floating objects.
    let mut excl: Vec<WrapArea> = Vec::new();
    // Areas of the box's floating tables, which other floating tables may have to avoid.
    let mut float_tables: Vec<Rect> = Vec::new();
    // Deepest a floating picture or shape that takes part in the text flow reaches, so the box
    // (a table cell especially) grows to hold it instead of letting it hang past the box's own
    // bottom edge (#3108). Behind-text and in-front-of-text objects don't: a page-anchored logo or
    // watermark behind a cell's text must not stretch its row (see `align_h` in table.rs).
    let mut float_objects_bottom = 0.0f32;
    // A header in a document of Word 2010's layout or older (compatibility mode below 15): its
    // text keeps its place beside its own objects, which wrap nothing, and only a top and bottom
    // object reaching down from the text makes the header taller (#6805). Not in a table cell.
    let legacy_header = !in_cell && is_legacy_header(ctx, story);
    // Contour wraps were measured in mode 14; earlier modes keep using their existing rule.
    let legacy_header_contours = legacy_header && ctx.doc.settings.effective_compat_mode() == 14;
    // Top and bottom objects of such a header: where each starts and ends.
    let mut legacy_reach: Vec<(f32, f32)> = Vec::new();
    // A footer of Word 2007 to 2010's layout: its text stays put too, an object that would run
    // off the page is moved up to end at its edge, and only a top and bottom object starting
    // above the text makes the footer reach higher (#6805).
    let legacy_footer = !in_cell && is_legacy_footer(ctx, story);
    let legacy_footer_contours = legacy_footer && ctx.doc.settings.effective_compat_mode() == 14;
    let mut reach_above = 0.0f32;
    let mut apart: Vec<WrapArea> = Vec::new();
    let mut table_areas = Vec::new();
    let mut page_table_wraps = Vec::new();
    let mut y = 0.0f32;
    let mut prev_after = 0.0f32;
    let mut prev_after_auto = false;
    let mut prev_listed = false;
    let mut prev_style: Option<(String, bool)> = None;
    let mut last_top = 0.0f32;
    let mut mark_top = None;
    // Word has no frames in a text box or a table cell: a framed paragraph there (its style's frame,
    // usually) runs with the text of the box (#2357) or the cell. Nor in a frame.
    let frames = in_frame.is_none()
        && !in_cell
        && !matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == wordcraft_doc::PartKind::TextBox));
    // The bottom of the last paragraph's lines.
    let mut prev_end = 0.0f32;
    // Where the last paragraph, whose mark is hidden, ended: the next one goes on from there.
    let mut joint: Option<Joint> = None;
    let outer_joined = ctx.joined;
    // The block after the last one of the latest text frame.
    let mut framed_to = 0;
    for (i, b) in blocks.iter().enumerate() {
        if i < framed_to {
            continue;
        }
        last_top = y;
        mark_top = None;
        let mut path = prefix.to_vec();
        path.push(in_frame.map_or(0, |f| f.first).saturating_add(i) as u32);
        // A text frame (a footer's page number in a frame, say) is placed apart, like a floating object, and the text after it
        // wraps around it; it takes no room in the flow. The paragraphs one after another in the same frame are its text.
        if frames && let Some((fr, end)) = frames::frame_at(ctx, blocks, i) {
            let text = frames::FrameText { story, blocks, prefix, range: i..end, depth, page: frame };
            let (r, laid) = frames::in_box(ctx, &text, &fr, (width, y));
            excl.extend(frames::frame_area(r, &frame_float(&fr), &laid, story));
            excl.extend(laid.wraps.iter().map(|a| frames::moved(a, r)));
            float_tables.push(r);
            layers.add_box(&mut items, laid, r);
            framed_to = end;
            continue;
        }
        match &**b {
            Block::Para(p) => {
                // A paragraph after one whose mark is hidden goes on from that one's last line
                // (Word, #3986; see `Joint`); one that shows nothing passes the place on.
                let (mark_hidden, shows_nothing, taken) = Joint::arrive(ctx, &mut joint, (i, p), width, table);
                let p = taken.as_ref().map_or(p, |t| &t.para);
                let label = ctx.next_label(p);
                let listed = label.is_some();
                let eq_start = ctx.eq_count;
                let mut pl = ctx.para_labelled(p, width, table, &[], 0.0, label.clone());
                let (ctxl, before) = paragraph_spacing(ParagraphSpacing {
                    index: i,
                    listed,
                    style: &pl.rp.style,
                    contextual: pl.rp.contextual_spacing,
                    before_auto: pl.rp.before_auto,
                    space_before: pl.rp.space_before,
                    allow_same_style_space,
                    previous_style: prev_style.as_ref(),
                    previous_listed: prev_listed,
                    previous_after_auto: prev_after_auto,
                    previous_after: &mut prev_after,
                    y: &mut y,
                    sum_paragraph_spacing: ctx.doc.settings.sum_paragraph_spacing,
                });
                // Paragraph-relative floats start above the effective space before, as in the
                // body path. Keep text and wrap exclusions relative to the text's actual top.
                // A paragraph going on from a shared line has its origin at that line's top.
                let para_top = taken.as_ref().map_or(y, |t| t.joint.top);
                let applied = if i == 0 { before } else { before.max(0.0) };
                y += applied;
                TakenUp::start(taken.as_ref(), &mut y, &mut excl);
                // Floating objects anchored here: place them, then wrap the text around them.
                // One left out of the layout (hidden, or deleted in the final text) takes no room.
                let mut floats = HashMap::new();
                // A header or footer cell's floats placed on the page: no room taken in the cell.
                let mut pinned = HashMap::new();
                let left_out = left_out_objects(ctx.doc, p, table.map(|t| &t.chr), ctx.opts.show_hidden, ctx.hide_deleted);
                for (oi, o) in p.objects.iter().enumerate() {
                    let Some((w, h, float)) = floating(o) else { continue };
                    if left_out(oi) {
                        continue;
                    }
                    let pin = ctx
                        .pin
                        .as_ref()
                        .filter(|pin| in_cell && pin.story == story && float.outside_cell && page_anchored(float))
                        .map(|pin| (pin.sect.clone(), pin.margin_area, pin.number, pin.mirror));
                    if let Some((sect, margin_area, number, mirror)) = pin {
                        let page = PageFrame { sect: &sect, margin_area, origin: (0.0, 0.0), number, mirror };
                        let (w, h) = drawn_size(ctx, Some(&page), o, w, h, float);
                        pinned.insert(oi, float_rect(Some(page), (0.0, width), para_top, w, h, float));
                        continue;
                    }
                    let (w, h) = drawn_size(ctx, frame.as_ref(), o, w, h, float);
                    // Only paragraph-relative placement excludes space-before. Line anchors
                    // and frameless page/margin fallbacks retain the text-top origin.
                    let float_y = if float.v_rel == Anchor::Paragraph { para_top } else { y };
                    let mut r = float_rect(frame, (0.0, width), float_y, w, h, float);
                    // Only move an offset-positioned float when its box crosses the outer
                    // cell edge. Cell text margins and wrap distances do not move the object.
                    if let Some((left, right)) = cell_edges
                        && !float.outside_cell
                        && float.h_align.is_none()
                        && float.wrap != Wrap::InFrontOfText
                    {
                        r.x = keep_in_cell(r.x, r.w, left, right);
                    }
                    // These objects do not reflow the legacy header's own text in Word, nor the legacy footer's.
                    let mut around = &mut excl;
                    if keeps_legacy_text(legacy_header, legacy_header_contours, float.wrap) {
                        legacy_reach.extend(legacy_reach_of(float, r));
                        around = &mut apart;
                    } else if keeps_legacy_text(legacy_footer, legacy_footer_contours, float.wrap) {
                        reach_above = reach_above.max(place_legacy_footer_object(frame, float, &mut r));
                        around = &mut apart;
                    }
                    let outline = ctx.wrap_outline(o, (r.w, r.h));
                    around.extend(wrap_area(r, &drawing_wrap(ctx.doc, float), outline.as_deref().map(Vec::as_slice)));
                    floats.insert(oi, AnchoredFloat::new(r));
                }
                let rel = rel_exclusions(&excl, 0.0, y, applied);
                if !rel.is_empty() {
                    // Its equations are counted once.
                    pl = again(ctx, eq_start, |ctx| ctx.para_labelled(p, width, table, &rel, applied, label));
                }
                TakenUp::clear(taken.as_ref(), &mut excl);
                // Bordered paragraphs: room for their borders, those of a group joined in one box.
                let cell = table.map(|t| &t.para);
                let (above, below) = (joined(ctx.doc, blocks, i, i.checked_sub(1), cell), joined(ctx.doc, blocks, i, Some(i + 1), cell));
                let mut edges = Edges::own(&pl, 0, pl.lines.len()).sharing(&pl);
                if above {
                    edges.top = 0.0;
                }
                if below {
                    edges.bottom = 0.0;
                }
                edges.joined = [above, below];
                // Automatic space after: none after the last paragraph of a cell or box. Nor
                // contextual spacing after a cell's last paragraph in the default style (or an
                // undefined one, formatted as Normal): the end-of-cell mark is a Normal paragraph.
                let last = i + 1 == blocks.len();
                let normal = || pl.rp.style == "Normal" || ctx.doc.styles.get(&pl.rp.style).is_none();
                let no_after =
                    (last && (pl.rp.after_auto || (in_cell && ctxl && normal()))) || (mark_hidden && frames::begins_at(ctx, blocks, i + 1, table));
                let after = if no_after { 0.0 } else { pl.rp.space_after };
                let lead = pl.lines.first().map_or(0.0, |l| l.top.max(0.0)) + edges.top;
                if let Some(frame) = in_frame.filter(|_| last) {
                    let text = pl.lines.first().zip(pl.lines.last()).map_or(0.0, |(a, b)| b.top + b.height - a.top);
                    edges.down = after.max(frame.height.unwrap_or(0.0) - (y + lead + text + edges.bottom)).max(0.0);
                }
                if above {
                    edges.up = (y + lead - prev_end).max(0.0);
                }
                let pushed = items.len();
                prev_end = push_para(&mut items, (story, &path), &pl, (0, pl.lines.len()), (0.0, y + lead), width, edges);
                mark_top = mark_line_top(&pl, y + lead);
                shade_to_cell_edges(items.get_mut(pushed..).unwrap_or_default(), &pl, width, cell_edges);
                joint = Joint::after(&pl, (0, pl.lines.len()), i, (0.0, y + lead), edges.bottom).filter(|_| mark_hidden && !shows_nothing).or(joint);
                // Pictures, shapes and text boxes: drawn, their areas and text boxes' text.
                if !p.objects.is_empty() {
                    let at = ObjFrame {
                        page: frame,
                        col: (0.0, width),
                        para_y: para_top,
                        table_chr: table.map(|t| &t.chr),
                        pinned: Some(&pinned),
                        late: None,
                    };
                    let (back, front) = place_objects(
                        ctx,
                        &ObjectPlacement {
                            story,
                            path: &path,
                            p,
                            pl: &pl,
                            lines: (0, pl.lines.len()),
                            origin: (0.0, y + lead),
                            at: &at,
                            floats: &floats,
                            depth,
                        },
                    );
                    for placed in back.items.iter().chain(&front.items) {
                        if let Placed::Object { rect, spin, wrap, .. } = placed
                            && !matches!(wrap, Wrap::Inline | Wrap::BehindText | Wrap::InFrontOfText)
                        {
                            float_objects_bottom = float_objects_bottom.max(spin.bounds(*rect).bottom());
                        }
                    }
                    let over = Layers::ranges(front.order, 0);
                    layers.add(&mut items, back, front.items, over);
                }
                y += edges.top + pl.height + edges.bottom;
                // One going on from the line of the paragraph before ends below that line (#3986).
                y = TakenUp::end(taken.as_ref(), ctx, (y, after), outer_joined);
                prev_after = after;
                prev_after_auto = pl.rp.after_auto;
                prev_listed = listed;
                prev_style = Some((pl.rp.style.clone(), ctxl));
            }
            Block::Table(t) => {
                if !layout_table_block(TableBlockContext {
                    ctx,
                    story,
                    table: t,
                    path: &path,
                    width,
                    frame,
                    in_cell,
                    depth,
                    y: &mut y,
                    items: &mut items,
                    exclusions: &mut excl,
                    float_tables: &mut float_tables,
                    table_areas: &mut table_areas,
                    page_table_wraps: &mut page_table_wraps,
                    previous_after: &mut prev_after,
                    previous_style: &mut prev_style,
                }) {
                    continue;
                }
            }
        }
    }
    // The objects over the text are over all of it, as on a page: the shading and the lines of the
    // paragraphs after their anchor would cover them. A cell's go with its row.
    // Those of a frame go with the text around it.
    if !in_cell && in_frame.is_none() && !(layers.over.is_empty() && layers.under.is_sorted_by_key(|(z, _)| *z)) {
        let Layers { behind, under, over } = std::mem::take(&mut layers);
        items = stacked(items, &under, behind, over).map(|(_, item)| item).collect();
    }
    y = y.max(legacy_header_reach(y, &legacy_reach));
    let floats_bottom = float_tables.iter().map(|r| r.bottom()).fold(float_objects_bottom, f32::max);
    ctx.hide_deleted = outer_hide;
    ctx.joined = outer_joined;
    BoxLayout {
        items,
        height: y.max(0.0),
        reach_above,
        floats_bottom,
        last_top: last_top.max(0.0),
        mark_top,
        table_areas,
        page_table_wraps,
        layers,
        wraps: excl,
        apart,
    }
}

/// Where the paragraph's last line starts (the paragraph placed at `top`) when that line holds
/// only its mark after a closing line break (`mark_alone`).
fn mark_line_top(pl: &ParaLayout, top: f32) -> Option<f32> {
    let (first, last) = (pl.lines.first()?, pl.lines.last()?);
    mark_alone(pl, pl.lines.len().checked_sub(1)?).then_some(top + last.top - first.top)
}

/// Whether line `k` is the paragraph's last and holds only its mark (and markers such as
/// bookmarks) after a line break: the empty line of `text<w:br/>¶`.
pub(crate) fn mark_alone(pl: &ParaLayout, k: usize) -> bool {
    k + 1 == pl.lines.len()
        && k.checked_sub(1).and_then(|p| pl.lines.get(p)).is_some_and(|p| p.end == para::LineEnd::LineBreak)
        && pl.lines.get(k).and_then(|l| pl.clusters.get(l.c0..l.c1)).is_some_and(|cs| cs.iter().all(|c| c.kind == para::ClKind::Marker))
}

/// The width a text frame without one takes: its widest line, with the paragraph's indents.
pub(crate) fn natural_width(pl: &ParaLayout) -> f32 {
    // The label's line, and the room it needs up to its text past the left indent added below.
    // Found once: `label_line` reads through the first line's clusters.
    let label_room = pl.label.as_ref().map(|lab| (pl.label_line(), lab.text_x - pl.rp.indent_left.max(0.0)));
    let widest = pl
        .lines
        .iter()
        .enumerate()
        .map(|(li, line)| {
            let text = if line.vis.is_empty() {
                pl.x_of(li, line.start).zip(pl.x_of(li, line.stop)).map_or(0.0, |(start, end)| (end - start).abs())
            } else {
                // A logical end caret can sit inside the visual line when its last run reverses.
                let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
                for cluster in &line.vis {
                    let end = cluster.x + cluster.w;
                    left = left.min(cluster.x.min(end));
                    right = right.max(cluster.x.max(end));
                }
                if let Some((_, _, width)) = line.hyphen {
                    let x = line.hyphen_x(width);
                    left = left.min(x);
                    right = right.max(x + width);
                }
                right - left
            };
            let label = label_room.filter(|&(at, _)| at == li).map_or(0.0, |(_, room)| room);
            if li == 0 {
                // The first line reserves its indent again when laid out at the smaller width.
                text + pl.rp.indent_first.max(label).max(0.0)
            } else {
                // After an opening page break the text starts at the left indent, not past the label.
                text.max(label)
            }
        })
        .fold(0.0f32, f32::max);
    widest + pl.rp.indent_left.max(0.0) + pl.rp.indent_right.max(0.0)
}

/// A text frame's placement as a floating object's (`w:framePr` → anchors, alignment, wrap).
pub(crate) fn frame_float(fr: &wordcraft_doc::props::TextFrame) -> Float {
    let anchor = |a: &str, text: Anchor| match a {
        "page" => Anchor::Page,
        "margin" => Anchor::Margin,
        _ => text,
    };
    let align = |a: Option<&str>| match a {
        Some("left" | "top") => Some(FloatAlign::Start),
        Some("center") => Some(FloatAlign::Center),
        Some("right" | "bottom") => Some(FloatAlign::End),
        Some("inside") => Some(FloatAlign::Inside),
        Some("outside") => Some(FloatAlign::Outside),
        _ => None,
    };
    Float {
        wrap: match fr.wrap.as_str() {
            "notBeside" => Wrap::TopAndBottom,
            "none" => Wrap::InFrontOfText,
            "tight" => Wrap::Tight,
            "through" => Wrap::Through,
            _ => Wrap::Square,
        },
        // The letters of a drop cap that are not placed on the page are at the edge of their column.
        h_rel: if fr.cap.is_some() && fr.h_anchor != "page" { Anchor::Column } else { anchor(&fr.h_anchor, Anchor::Column) },
        v_rel: anchor(&fr.v_anchor, Anchor::Paragraph),
        x: fr.x,
        y: fr.y,
        h_align: align(fr.x_align.as_deref()),
        // With the text there is no alignment down the page: the offset counts (17.3.1.11, `yAlign`).
        v_align: align(fr.y_align.as_deref()).filter(|_| matches!(fr.v_anchor.as_str(), "page" | "margin")),
        dist: fr.h_space,
        // Word minds no distance above and below the letters of a drop cap.
        dist_top: if fr.cap.is_some() { 0.0 } else { fr.v_space },
        dist_bottom: if fr.cap.is_some() { 0.0 } else { fr.v_space },
        ..Default::default()
    }
}

/// Which items of a box are its floating objects'. The first `behind` ones are drawn behind the text, `under` saying whose they
/// are; `over` says which of the items after them the objects over the text have. As in [`Layer`], with each object's place in the
/// stack.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layers {
    pub(crate) behind: usize,
    pub(crate) under: Vec<(u64, usize)>,
    pub(crate) over: Vec<(u64, std::ops::Range<usize>)>,
}

impl Layers {
    /// Which items the objects in `order` ([`Layer::order`]) have, the first of them at `from`.
    pub(crate) fn ranges(order: Vec<(u64, usize)>, mut from: usize) -> Vec<(u64, std::ops::Range<usize>)> {
        let range = |(z, n): (u64, usize)| {
            let start = from;
            from = from.saturating_add(n);
            (z, start..from)
        };
        order.into_iter().map(range).collect()
    }

    /// Add what goes behind the text, `back`, and what goes after it, `rest`, to the `items` of the box; `over` says which of the
    /// latter are to be drawn over the text.
    fn add(&mut self, items: &mut Vec<Placed>, back: Layer, rest: Vec<Placed>, over: Vec<(u64, std::ops::Range<usize>)>) {
        let from = items.len().saturating_sub(self.behind);
        self.over.extend(over.into_iter().map(|(z, r)| (z, from.saturating_add(r.start)..from.saturating_add(r.end))));
        self.under.extend(back.order);
        let at = self.behind.min(items.len());
        self.behind += back.items.len();
        items.splice(at..at, back.items);
        items.extend(rest);
    }

    /// Add the items of a box in this one, laid out as `laid`, with its corner at that of `at`.
    fn add_box(&mut self, items: &mut Vec<Placed>, laid: BoxLayout, at: Rect) {
        let (back, rest, over) = laid.parts(at);
        self.add(items, back, rest, over);
    }
}

/// A laid-out box: items relative to its top-left, the height of its text flow, where its
/// floating tables end (a table cell grows to hold them) and where its last block starts (the
/// height without it).
#[derive(Clone)]
pub(crate) struct BoxLayout {
    pub(crate) items: Vec<Placed>,
    pub(crate) table_areas: Vec<Rect>,
    pub(crate) page_table_wraps: Vec<WrapArea>,
    pub(crate) height: f32,
    /// How far the box's own objects reach above its top and take room there: a legacy footer's
    /// top and bottom object set above its text (#6805). The text stays where `height` puts it.
    pub(crate) reach_above: f32,
    pub(crate) floats_bottom: f32,
    pub(crate) last_top: f32,
    /// Where the last paragraph's last line starts when that line holds only the paragraph mark,
    /// after a closing line break (`text<w:br/>¶`).
    pub(crate) mark_top: Option<f32>,
    /// Which of the items are the floating objects', for a text frame, whose items go on among those of the text around it.
    pub(crate) layers: Layers,
    /// What the text of the box keeps clear of: its floating objects.
    pub(crate) wraps: Vec<WrapArea>,
    /// What only the text of the page keeps clear of: the objects that a legacy header's or footer's own text runs over (#6805).
    pub(crate) apart: Vec<WrapArea>,
}

impl BoxLayout {
    /// The paragraphs of `story` in the box as they are laid out (not those in its cells and text boxes).
    pub(crate) fn paragraphs(&self, story: StoryRef) -> impl Iterator<Item = &Arc<ParaLayout>> {
        self.items.iter().filter_map(move |it| match it {
            Placed::Lines { story: of, para, .. } if *of == story => Some(para),
            _ => None,
        })
    }

    /// The items of a text frame with its corner at that of `at`: those behind the text, the others, and which of these are to be
    /// drawn over the text.
    pub(crate) fn parts(self, at: Rect) -> (Layer, Vec<Placed>, Vec<(u64, std::ops::Range<usize>)>) {
        let BoxLayout { mut items, layers, .. } = self;
        for item in &mut items {
            item.translate(at.x, at.y);
        }
        let rest = items.split_off(layers.behind.min(items.len()));
        (Layer { items, order: layers.under }, rest, layers.over)
    }
}

/// How a floating table placed by an offset stands from it.
#[derive(Clone, Copy)]
struct FloatPlace {
    /// How far left of the offset its edge stands ([`table::float_offset_shift`]).
    shift: f32,
    /// Word 2013 layout (compatibility mode 15).
    modern: bool,
}

/// Where floating table `tl` goes in a box `width` wide whose next paragraph starts at `y`, and
/// the area text keeps clear of. Positions relative to the page or its margins need the box's
/// `frame`; without one (a table cell) they're relative to the box.
fn box_float_table_rect(
    frame: Option<PageFrame>,
    width: f32,
    y: f32,
    tl: &table::TableLayout,
    f: &TableFloat,
    place: FloatPlace,
    float_tables: &[Rect],
) -> (Rect, Rect) {
    let h = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    // Across, as laid out before an even page is mirrored (see `float_rect`).
    let page_x = |fr: &PageFrame| {
        let (left, _, shift) = fr.sides();
        match f.h_rel {
            Anchor::Page => Some((-shift, fr.sect.page_w)),
            Anchor::Margin => Some((left - shift, fr.sect.text_width())),
            _ => None,
        }
    };
    let page_y = |fr: &PageFrame| {
        let s = fr.sect;
        match f.v_rel {
            Anchor::Page => Some((0.0, s.page_h)),
            Anchor::Margin => Some(margin_y(fr)),
            _ => None,
        }
    };
    let h_area = frame.and_then(|fr| page_x(&fr).map(|(a, e)| (a - fr.origin.0, e))).unwrap_or((0.0, width));
    // In a cell an offset from the page or margin has nothing to measure from: the table stands
    // where the text is.
    let (v_area, y_off) = match frame.and_then(|fr| page_y(&fr).map(|(a, e)| (a - fr.origin.1, e))) {
        Some(area) => (area, f.y),
        None if matches!(f.v_rel, Anchor::Page | Anchor::Margin) => ((y, 0.0), 0.0),
        None => ((y, 0.0), f.y),
    };
    // Nor is there an area to align in: the table starts where the text is.
    let v_align = if frame.is_none() && matches!(f.v_rel, Anchor::Page | Anchor::Margin) { None } else { f.v_align };
    let x = align_in(h_area, f.x, w, PageFrame::h_align(frame.as_ref(), f.h_align)) - if f.h_align.is_none() { place.shift } else { 0.0 };
    let r = clear_of_float_tables(Rect::new(x, align_in(v_area, y_off, h, v_align), w, h), f, place.modern, h_area.0 - place.shift, float_tables);
    let [dl, dt, dr, db] = f.dist_from_text();
    (r, r.inset(-dl, -dt, -dr, -db))
}

/// Floating table `f` at `r`, moved below the floating tables in its way when it may not
/// overlap them. In Word 2013+ layout (`modern`) one placed by an offset keeps its distance from
/// the text's left edge (`text_left`); before it, it keeps its own left edge, also when its first
/// cell has no left margin.
pub(crate) fn clear_of_float_tables(mut r: Rect, f: &TableFloat, modern: bool, text_left: f32, others: &[Rect]) -> Rect {
    let [dl, dt, dr, db] = f.dist_from_text();
    let keeps_text_distance = modern && f.h_align.is_none() && f.x >= 0.0 && matches!(f.h_rel, Anchor::Margin | Anchor::Column);
    for _ in 0..64 {
        let area = r.inset(-dl, -dt, -dr, -db);
        let Some(below) = others.iter().filter(|o| !f.overlap && o.intersects(&area)).map(|o| o.bottom()).reduce(f32::max) else { break };
        r.y = below + dt;
        if keeps_text_distance {
            r.x = r.x.max(text_left + dl);
        }
    }
    r
}

/// Keep a float's box within the outer cell edges, relative to the cell's text origin.
/// Offsets that fit are unchanged, including those inside the text margins. Wrap distances
/// affect surrounding text only. An oversized object starts at the outer left edge.
pub(crate) fn keep_in_cell(x: f32, w: f32, left: f32, right: f32) -> f32 {
    let left = if left.is_finite() { left } else { 0.0 };
    let end = right - w;
    if !end.is_finite() || end <= left {
        return left;
    }
    // max/min also place a non-finite offset at a finite edge without panicking.
    x.max(left).min(end)
}

/// A text box's default internal margins (Word's: 0.1" left/right, 0.05" top/bottom); a box's
/// own come from its [`wordcraft_doc::TextBody`].
#[cfg(test)]
pub(crate) const BOX_INSET_X: f32 = 7.2;

#[cfg(test)]
pub(crate) const BOX_INSET_Y: f32 = 3.6;

/// Keep what fits in a box `height` tall (items relative to its top): lines that don't fit are
/// dropped (whole lines; a line that only partly fits too) and so is anything starting below.
/// The first line always stays, so even a tiny box shows the start of its text.
pub(crate) fn fit_box(items: Vec<Placed>, height: f32) -> Vec<Placed> {
    let mut kept_line = false;
    items.into_iter().filter_map(|it| fit_item(it, height, &mut kept_line)).collect()
}

/// What fits of `it`, one of the items [`fit_box`] goes through in order; `kept_line` says whether
/// a line of those before it was kept.
pub(crate) fn fit_item(it: Placed, height: f32, kept_line: &mut bool) -> Option<Placed> {
    let limit = height + 0.5;
    if let Some(r) = it.turned_bounds() {
        // Turned text (in a table cell) stays whole.
        return (r.y < limit).then_some(it);
    }
    match it {
        Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
            let top = para.lines.get(l0)?.top;
            let mut end = l0;
            for k in l0..l1 {
                let Some(l) = para.lines.get(k) else { break };
                if y + (l.top - top) + l.height > limit && *kept_line {
                    break;
                }
                end = k + 1;
                *kept_line = true;
            }
            (end > l0).then_some(Placed::Lines { story, path, para, l0, l1: end, x, y, turn })
        }
        Placed::Fill { rect, color } if rect.y < limit => {
            Some(Placed::Fill { rect: Rect::new(rect.x, rect.y, rect.w, rect.h.min(limit - rect.y)), color })
        }
        Placed::Rule { x0, y0, x1, y1, border } if y0.min(y1) < limit => Some(Placed::Rule { x0, y0: y0.min(limit), x1, y1: y1.min(limit), border }),
        Placed::Image { rect, .. }
        | Placed::Shape { rect, .. }
        | Placed::Graphic { rect, .. }
        | Placed::Clip { rect, .. }
        | Placed::Cell { rect, .. }
        | Placed::Object { rect, .. }
            if rect.y < limit =>
        {
            Some(it)
        }
        _ => None,
    }
}

/// Word joins neighbouring paragraphs with the same borders and indents into one box: the top
/// border goes above the first of them only, the bottom one below the last, and the shading and
/// side borders run on through the space between them (`table`: the cell's paragraph properties).
fn border_group(doc: &Document, a: &Paragraph, b: &Paragraph, table: Option<&wordcraft_doc::props::ParaProps>) -> bool {
    // An empty paragraph that ends a section has no borders (see `paragraph_props`), so it is no part of a group.
    if [a, b].iter().any(|p| p.section.is_some() && p.text.is_empty()) {
        return false;
    }
    let (a, b) = (doc.styles.resolve_para_in(&a.props, table), doc.styles.resolve_para_in(&b.props, table));
    // Nor are two in different text frames, or one in a frame and one in the text beside it.
    a.borders.is_some() && a.borders == b.borders && a.indent_left == b.indent_left && a.indent_right == b.indent_right && a.frame == b.frame
}

/// Whether paragraph `i` of `blocks` and the one at `j` are of one border group.
pub(crate) fn joined(doc: &Document, blocks: &Blocks, i: usize, j: Option<usize>, table: Option<&wordcraft_doc::props::ParaProps>) -> bool {
    match (blocks.get(i).map(|b| &**b), j.and_then(|j| blocks.get(j)).map(|b| &**b)) {
        (Some(Block::Para(a)), Some(Block::Para(b))) => border_group(doc, a, b, table),
        _ => false,
    }
}

/// The room a paragraph's top or bottom border takes in the text flow: its distance from the
/// text plus its width (Word).
pub(crate) fn border_room(b: Option<Border>) -> f32 {
    b.filter(Border::is_visible).map_or(0.0, |b| {
        let extent = b.space + b.width;
        if extent.is_finite() { extent.max(0.0) } else { 0.0 }
    })
}

/// How a piece of a paragraph meets the paragraphs around it: the room taken by its top and
/// bottom borders (0: none drawn there — the paragraph goes on from or into one of its border
/// group, or it is split there) and how far its shading and side borders reach up to join the
/// paragraph above in its group, and whether it goes on from the paragraph above and into the one
/// below in that group (its side lines don't run on past those ends). The box of the last
/// paragraph in a text frame goes on `down` over the space after it, and to the end of a frame that is
/// higher than its text, as Word draws it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Edges {
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) up: f32,
    pub(crate) down: f32,
    pub(crate) joined: [bool; 2],
}

impl Edges {
    /// A paragraph on its own: its top and bottom borders at its ends.
    pub(crate) fn own(pl: &ParaLayout, l0: usize, l1: usize) -> Edges {
        let b = pl.rp.borders.unwrap_or_default();
        Edges {
            top: if l0 == 0 { border_room(b.top) } else { 0.0 },
            bottom: if l1 >= pl.lines.len() { border_room(b.bottom) } else { 0.0 },
            up: 0.0,
            down: 0.0,
            joined: [false; 2],
        }
    }

    /// A paragraph going on from the line of the one before, whose mark is hidden (#3986), takes
    /// no room for its borders on that line, nor below it when that line is all it has: the
    /// shared line shows the first paragraph's shading and borders (Word).
    pub(crate) fn sharing(mut self, pl: &ParaLayout) -> Edges {
        if pl.shares_line() {
            self.top = 0.0;
            if pl.lines.len() <= 1 {
                self.bottom = 0.0;
            }
        }
        self
    }
}

/// Where a paragraph whose mark is hidden ends (#3986). Word shows it on one line with the next
/// paragraph: that one's text goes on from where this one's ends, beside it on its last line.
/// Paragraphs that show nothing (an empty one with a hidden mark, say) pass the place on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Joint {
    /// The block that goes on from here.
    pub(crate) next: usize,
    /// The page (the count of pages) and column of the last line (body text only).
    pub(crate) page: usize,
    pub(crate) col: usize,
    /// The last line's top, height and baseline (from its top), the left edge of its column and
    /// the x its text ends at.
    pub(crate) top: f32,
    pub(crate) height: f32,
    baseline: f32,
    left: f32,
    end: f32,
    /// The room under the line for the paragraph's bottom border: what follows the shared line
    /// starts below it.
    room: f32,
}

impl Joint {
    /// After lines `l0..l1` of paragraph layout `pl`, block `block`, the first of them at `y` in
    /// a column whose left edge is at `x`, with `room` under them for its bottom border.
    pub(crate) fn after(pl: &ParaLayout, (l0, l1): (usize, usize), block: usize, (x, y): (f32, f32), room: f32) -> Option<Joint> {
        let li = l1.checked_sub(1)?;
        let (first, last) = (pl.lines.get(l0)?, pl.lines.get(li)?);
        // Right-to-left text runs the other way: its lines aren't joined.
        if pl.rp.bidi || !last.vis.is_empty() {
            return None;
        }
        let end = pl.x_of(li, pl.text_len)?;
        let (top, height, baseline) = (y + last.top - first.top, last.height, last.baseline - last.top);
        Some(Joint { next: block + 1, page: 0, col: 0, top, height, baseline, left: x, end: x + end, room })
    }

    /// Paragraph `p`, block `i`, arriving at `joint`: whether its mark is hidden, whether it shows
    /// nothing, and how it goes on from the place the one before left (if that one's mark was hidden).
    fn arrive(
        ctx: &mut Ctx,
        joint: &mut Option<Joint>,
        (i, p): (usize, &Paragraph),
        width: f32,
        table: Option<&para::CellText>,
    ) -> (bool, bool, Option<TakenUp>) {
        let chr = table.map(|t| &t.chr);
        let mark_hidden = ctx.mark_hidden(p, chr);
        let shows_nothing = mark_hidden && ctx.text_hidden(p, chr);
        let came = joint.take().filter(|j| j.next == i);
        *joint = came.filter(|_| shows_nothing).map(|j| Joint { next: i + 1, ..j });
        let taken = came.filter(|_| !shows_nothing).and_then(|j| j.take_up(ctx, p, width, table));
        (mark_hidden, shows_nothing, taken)
    }

    /// The bottom of the shared line, with the room for the first paragraph's bottom border.
    pub(crate) fn bottom(&self) -> f32 {
        self.top + self.height + self.room
    }

    /// How the next paragraph `q`, laid out `width` wide, goes on from here: how far below the
    /// shared line's top it starts (its first line's text sits on this paragraph's baseline, not
    /// above it), and the areas it keeps clear of: its first line, this paragraph's text, down to
    /// the bottom of that line only; its later lines, the rest of the shared line (a heading's,
    /// taller than the text going on from it), with the room for its bottom border (Word).
    pub(crate) fn fit(&self, ctx: &mut Ctx, q: &Paragraph, width: f32, table: Option<&para::CellText>) -> (f32, Vec<WrapArea>) {
        let eq = ctx.eq_count;
        let probe = again(ctx, eq, |ctx| ctx.para_labelled(q, width, table, &[], 0.0, None));
        let (gap, height) = probe.lines.first().map_or((0.0, self.height), |l| ((self.baseline - (l.baseline - l.top)).max(0.0), l.height));
        let rect = Rect::new(self.left, self.top, (self.end - self.left).max(0.0), (gap + height - 0.01).max(0.01));
        let mut areas = vec![(rect, false, None, WrapText::Right, AreaKind::Joint)];
        // Just below the first row as the line breaker tests it: the breaker tests every row at
        // its estimate (`row_est`), not at the line's height, so the first row never meets this
        // area and every later row, starting lower, does and moves below it. The probe's own first
        // line can be taller than the real one (a large word that wraps off the narrower shared
        // line), so its height can't be used here.
        let below = self.top + gap + probe.row_est + 0.01;
        if self.bottom() > below {
            areas.push((Rect::new(self.left, below, width.max(0.01), self.bottom() - below), true, None, WrapText::BothSides, AreaKind::Joint));
        }
        (gap, areas)
    }

    /// The areas [`Joint::fit`] gave taken out of `excl` again, the paragraph laid out.
    pub(crate) fn unfit(areas: &[WrapArea], excl: &mut Vec<WrapArea>) {
        for area in areas {
            if let Some(k) = excl.iter().position(|a| a.0 == area.0 && a.1 == area.1 && a.2.is_none() && a.3 == area.3) {
                excl.remove(k);
            }
        }
    }

    /// Paragraph `p` of a box `width` wide going on from here, unless a page break comes before
    /// it, it runs right to left, or it is in a text frame, also where frames are in line (Word):
    /// without its space before, as [`Joint::fit`] lays it out.
    fn take_up(self, ctx: &mut Ctx, p: &Paragraph, width: f32, table: Option<&para::CellText>) -> Option<TakenUp> {
        let own = ctx.doc.styles.resolve_para_in(&p.props, table.map(|t| &t.para));
        if own.page_break_before || own.bidi || own.frame.is_some() {
            return None;
        }
        let mut para = p.clone();
        para.props.space_before = Some(0.0);
        para.props.space_before_lines = Some(0.0);
        para.props.space_before_auto = Some(false);
        ctx.joined = Some(Joining::new(para.rev, 0.0));
        let (gap, areas) = self.fit(ctx, &para, width, table);
        Some(TakenUp { joint: self, para, gap, areas })
    }
}

/// A paragraph of a box going on from a [`Joint`]: the paragraph without its space before, how
/// far below the shared line's top it starts and the areas its lines keep clear of.
struct TakenUp {
    joint: Joint,
    para: Paragraph,
    gap: f32,
    areas: Vec<WrapArea>,
}

impl TakenUp {
    /// Where it starts: `y` below the shared line's top, its lines keeping clear of that line.
    fn start(taken: Option<&TakenUp>, y: &mut f32, excl: &mut Vec<WrapArea>) {
        let Some(t) = taken else { return };
        *y = t.joint.top + t.gap;
        excl.extend(t.areas.iter().cloned());
    }

    /// Its lines laid out: the areas they kept clear of come out of `excl`.
    fn clear(taken: Option<&TakenUp>, excl: &mut Vec<WrapArea>) {
        if let Some(t) = taken {
            Joint::unfit(&t.areas, excl);
        }
    }

    /// Where what follows a paragraph ending at `y`, with `after` its space after, starts: below
    /// the shared line at least, with the first paragraph's bottom border. With the copy laid
    /// out, the paragraph's own layouts are its own again (`outer`).
    fn end(taken: Option<&TakenUp>, ctx: &mut Ctx, (y, after): (f32, f32), outer: Option<Joining>) -> f32 {
        let Some(t) = taken else { return y + after };
        ctx.joined = outer;
        y.max(t.joint.bottom()) + after
    }
}

/// In a cell (`cell_edges`), shading that reaches the text column's edge runs on over the cell
/// margin to the cell's edge, so the cell's own fill doesn't show beside it (Word). A side with a
/// border keeps its shading inside the border (Word). Other fills are left alone.
fn shade_to_cell_edges(items: &mut [Placed], pl: &ParaLayout, width: f32, cell_edges: Option<(f32, f32)>) {
    let (Some((left, right)), Some(shade)) = (cell_edges, pl.rp.shading) else { return };
    let b = pl.rp.borders.unwrap_or_default();
    let left = b.left.is_none_or(|l| !l.is_visible()).then_some(left);
    let right = b.right.is_none_or(|r| !r.is_visible()).then_some(right);
    for it in items {
        let Placed::Fill { rect, color } = it else { continue };
        if *color != shade {
            continue;
        }
        let l = match left {
            Some(left) if rect.x <= 0.01 => rect.x.min(left),
            _ => rect.x,
        };
        let r = rect.right();
        let r = match right {
            Some(right) if r >= width - 0.01 => r.max(right),
            _ => r,
        };
        *rect = Rect::new(l, rect.y, r - l, rect.h);
    }
}

/// Paragraph lines plus their shading and borders; returns the bottom of the lines. The
/// shading fills the box out to the borders, the room they take included (Word).
pub(crate) fn push_para(
    items: &mut Vec<Placed>,
    (story, path): (StoryRef, &[u32]),
    pl: &Arc<ParaLayout>,
    (l0, l1): (usize, usize),
    (x, y): (f32, f32),
    width: f32,
    e: Edges,
) -> f32 {
    let (Some(first), Some(last)) = (pl.lines.get(l0), l1.checked_sub(1).and_then(|k| pl.lines.get(k))) else {
        return y;
    };
    let h = last.top + last.height - first.top;
    let lines = Placed::Lines { story, path: Path(path.to_vec()), para: pl.clone(), l0, l1, x, y, turn: TextDirection::Horizontal };
    // The line a paragraph shares with the one before, whose mark is hidden, shows that one's
    // shading and borders: this one's start on its own next line, without a top border (Word, #3986).
    let shared = l0 == 0 && pl.shares_line();
    let Some(own) = pl.lines.get(if shared { 1 } else { l0 }).filter(|_| !shared || l1 > 1) else {
        items.push(lines);
        return y + h;
    };
    let (y_own, e) = if shared { (y + own.top - first.top, Edges { top: 0.0, up: 0.0, ..e }) } else { (y, e) };
    let edges = pl.edges(width);
    let (left, right) = (x + edges.0, x + edges.1);
    let end = y + h + e.down;
    let (top, bottom) = (y_own - e.top - e.up, end + e.bottom);
    let rows = |sides| para_box::rows(pl, (own, last), (x, y_own), (top, bottom), ((left, right), sides));
    // The outer edges of the side borders.
    let sides = pl.rp.borders.unwrap_or_default();
    let (lx, rx) = (left - border_room(sides.left), right + border_room(sides.right));
    if let Some(c) = pl.rp.shading {
        let pad = pl.rp.borders.as_ref().map(|b| b.left.map(|l| l.space).unwrap_or(4.0)).unwrap_or(0.0);
        let sides = (lx.min(left - pad), rx.max(right + pad));
        items.extend(para_box::fills(&rows(sides)).into_iter().map(|rect| Placed::Fill { rect, color: c }));
    }
    items.push(lines);
    if let Some(b) = &pl.rp.borders {
        // All four lines lie beyond their distance from the text (`lx`, `rx`: the side lines'
        // outer edges); `rules` runs the top and bottom over the side lines to those edges.
        let half = |o: Option<Border>| o.filter(Border::is_visible).map_or(0.0, |t| t.width / 2.0);
        let (cl, cr) = (lx + half(b.left), rx - half(b.right));
        let tb = b.top.filter(|t| e.top > 0.0 && t.is_visible());
        let bb = b.bottom.filter(|t| e.bottom > 0.0 && t.is_visible());
        let ty = tb.map_or(top, |t| y_own - t.space - t.width / 2.0);
        let by = bb.map_or(bottom, |t| end + t.space + t.width / 2.0);
        // Open at the top where it goes on over the shared line.
        para_box::rules(items, (cl, ty, cr, by), [tb, bb, b.left, b.right], [e.joined[0] || shared, e.joined[1]], &rows((cl, cr)));
    }
    y + h
}

/// Neighbouring paragraphs with the same shading are one band, as Word draws them (#10496): a
/// paragraph's shading ([`push_para`]: a fill just before its lines, in their shading colour)
/// that starts where the one above it ends, with the same colour and sides, is joined to that one,
/// which reaches down over it. Drawn as two, their anti-aliased edges would meet part way across a
/// pixel row and leave a faint line. Only lines and border rules may come between the two; the
/// items of a clip are joined among themselves. `reading` ([`crate::Page::reading`]) loses the
/// entries of the fills taken out, keeping the order of the rest. The joined fills are marked
/// and taken out together, so a long run of shaded paragraphs (Web view's one page) costs one pass.
pub(crate) fn join_shading(items: &mut Vec<Placed>, reading: &mut Vec<usize>) {
    // How many fills there are from `k` on that are one paragraph's shading, and their colour.
    let shading = |items: &[Placed], k: usize| {
        let Some(Placed::Fill { color, .. }) = items.get(k) else { return None };
        let n = items.get(k..)?.iter().take_while(|it| matches!(it, Placed::Fill { color: c, .. } if c == color)).count();
        matches!(items.get(k + n), Some(Placed::Lines { para, .. }) if para.rp.shading == Some(*color)).then_some((n, *color))
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    // The paragraph shading that the next one may join.
    let mut open: Vec<usize> = Vec::new();
    let mut gone = vec![false; items.len()];
    let mut k = 0;
    while k < items.len() {
        if let Some((n, color)) = shading(items, k) {
            let above = std::mem::take(&mut open);
            for own in k..k + n {
                let Some(Placed::Fill { rect, .. }) = items.get(own) else { continue };
                let rect = *rect;
                let joins = |it: Option<&Placed>| {
                    matches!(it, Some(Placed::Fill { rect: a, color: c })
                        if *c == color && near(a.x, rect.x) && near(a.w, rect.w) && near(a.bottom(), rect.y))
                };
                let Some(o) = above.iter().copied().find(|o| joins(items.get(*o))) else {
                    open.push(own);
                    continue;
                };
                if let (Some(Placed::Fill { rect: a, .. }), Some(g)) = (items.get_mut(o), gone.get_mut(own)) {
                    *a = Rect::new(a.x, a.y, a.w, rect.bottom() - a.y);
                    *g = true;
                    open.push(o);
                }
            }
            k += n;
            continue;
        }
        match items.get_mut(k) {
            Some(Placed::Lines { .. } | Placed::Rule { .. }) => {}
            Some(Placed::Clip { items: inner, .. }) => {
                join_shading(inner, &mut Vec::new());
                open.clear();
            }
            _ => open.clear(),
        }
        k += 1;
    }
    if !gone.contains(&true) {
        return;
    }
    // The reading places of the fills taken out, in order: each one left moves up past those below it.
    let mut out: Vec<usize> = reading.iter().zip(&gone).filter(|(_, g)| **g).map(|(r, _)| *r).collect();
    out.sort_unstable();
    let mut keep = gone.iter().map(|g| !g);
    reading.retain(|_| keep.next().unwrap_or(true));
    reading.iter_mut().for_each(|r| *r = r.saturating_sub(out.partition_point(|o| o < r)));
    let mut keep = gone.iter().map(|g| !g);
    items.retain(|_| keep.next().unwrap_or(true));
}

/// The visible lines of a border box with corners `(x0, y0)` and `(x1, y1)` (`[top, bottom, left,
/// right]`), as [`para_box::rules`] draws them around a whole box.
pub(crate) fn box_rules(items: &mut Vec<Placed>, (x0, y0, x1, y1): (f32, f32, f32, f32), sides: [Option<Border>; 4], joined: [bool; 2]) {
    let all = [para_box::Rows { top: y0, bottom: y1, spans: vec![(x0, x1)] }];
    para_box::rules(items, (x0, y0, x1, y1), sides, joined, &all);
}
