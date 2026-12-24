//! The tables. RTF has rows and no table: rows one after the other are one, and the columns are
//! those between all the edges of their cells.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

use wordcraft_doc::para::{Anchor, FloatAlign};
use wordcraft_doc::props::{Align, Borders, CellProps, HeightRule, RowProps, TableFloat, TableProps, TextDirection, VAlign, VMerge};
use wordcraft_doc::table::{Cell, MAX_COLS, MAX_ROWS, MAX_TABLE_DEPTH, Row, Table};
use wordcraft_doc::{Block, Blocks, Paragraph};

use super::Reader;
use super::look::{NO_LINE, blend, points};
use super::state::{Line, side_of};

/// Columns of a point or less are none.
const NO_COLUMN: i64 = 20;
/// The width of a table that says none, in points.
const WIDTH: f32 = 432.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Merge {
    #[default]
    None,
    First,
    /// With the cell before.
    With,
}

/// What the words say of a cell.
#[derive(Clone, Debug, Default)]
pub(super) struct CellDef {
    /// Where it ends, from the margin.
    right: i32,
    pub(super) borders: Borders,
    vmerge: VMerge,
    hmerge: Merge,
    valign: Option<VAlign>,
    shade: (i32, i32, i32),
    /// The room inside, above and at the left, below and at the right.
    margins: [Option<f32>; 4],
    direction: Option<TextDirection>,
    no_wrap: bool,
    hide_mark: bool,
}

/// What they say of a row.
#[derive(Clone, Debug, Default)]
pub(super) struct RowDef {
    cells: Vec<CellDef>,
    pub(super) borders: Borders,
    left: i32,
    gap: i32,
    align: Option<Align>,
    height: i32,
    header: bool,
    keep: bool,
    rtl: bool,
    fits: bool,
    /// The unit of its width, and how many.
    width: (i32, i32),
    margins: [Option<f32>; 4],
    float: Option<TableFloat>,
    /// It is the first of its table, or the last.
    first: bool,
    last: bool,
}

/// A table that is being read.
#[derive(Default)]
pub(super) struct Rows {
    rows: Vec<(RowDef, Vec<Blocks>)>,
    /// The cells that ended of its last row, and what was read of the next.
    cells: Vec<Blocks>,
    blocks: Blocks,
}

impl Reader {
    /// How many tables the paragraph being read is in.
    pub(super) fn table_depth(&self) -> usize {
        let par = &self.st.par;
        let depth = match par.depth {
            Some(depth) if depth > 1 => depth,
            _ => usize::from(par.table),
        };
        depth.min(MAX_TABLE_DEPTH)
    }

    /// Puts a block in the cell that is being read of the table `depth` deep.
    pub(super) fn place(&mut self, block: Block, depth: usize) {
        let story = &mut self.story;
        while story.tables.len() < depth {
            story.tables.push(Rows::default());
        }
        let blocks = match depth.checked_sub(1).and_then(|at| story.tables.get_mut(at)) {
            Some(table) => &mut table.blocks,
            None => &mut story.blocks,
        };
        blocks.push(Arc::new(block));
    }

    /// Ends the tables that are deeper than `depth`.
    pub(super) fn close_tables(&mut self, depth: usize) {
        while self.story.tables.len() > depth {
            self.finish_row();
            let Some(table) = self.story.tables.pop() else { return };
            for rows in parted(table.rows) {
                if let Some(table) = self.table(rows) {
                    let depth = self.story.tables.len();
                    self.place(Block::Table(table), depth);
                }
            }
        }
    }

    pub(super) fn end_cell(&mut self, depth: usize) {
        self.end_paragraph_in(depth);
        if let Some(table) = self.story.tables.last_mut() {
            let blocks = std::mem::take(&mut table.blocks);
            table.cells.push(blocks);
        }
    }

    pub(super) fn end_row(&mut self, depth: usize) {
        if !self.story.open.is_empty() {
            self.end_cell(depth);
        }
        self.close_tables(depth);
        if self.story.tables.len() == depth {
            self.finish_row();
        }
    }

    /// Ends the row that is being read of the deepest table.
    fn finish_row(&mut self) {
        let row = self.story.row.clone();
        let Some(table) = self.story.tables.last_mut() else { return };
        if !table.blocks.is_empty() {
            let blocks = std::mem::take(&mut table.blocks);
            table.cells.push(blocks);
        }
        let cells = std::mem::take(&mut table.cells);
        if !cells.is_empty() && table.rows.len() < MAX_ROWS {
            table.rows.push((row, cells));
        }
    }

    /// The side whose line comes has none until the words say one.
    pub(super) fn no_line(&mut self) {
        let side = match self.st.border {
            Some(Line::Cell(side)) => side_of(&mut self.story.cell.borders, side),
            Some(Line::Row(side)) => side_of(&mut self.story.row.borders, side),
            _ => None,
        };
        if let Some(side) = side {
            *side = Some(NO_LINE);
        }
    }

    /// A word of a row or of a cell; false for any other.
    pub(super) fn table_word(&mut self, w: &str, n: i32) -> bool {
        let (on, length) = (n != 0, points(n));
        let story = &mut self.story;
        let (row, cell) = (&mut story.row, &mut story.cell);
        match w {
            "trowd" => (*row, *cell) = (RowDef::default(), CellDef::default()),
            "cellx" => {
                let cell = std::mem::take(cell);
                if row.cells.len() < MAX_COLS {
                    row.cells.push(CellDef { right: n, ..cell });
                }
                self.st.border = None;
            }
            "trql" => row.align = Some(Align::Left),
            "trqc" => row.align = Some(Align::Center),
            "trqr" => row.align = Some(Align::Right),
            "trleft" => row.left = n,
            "trgaph" => row.gap = n,
            "trrh" => row.height = n,
            "trhdr" => row.header = true,
            "trkeep" => row.keep = true,
            "trautofit" => row.fits = on,
            "trftsWidth" => row.width.0 = n,
            "trwWidth" => row.width.1 = n,
            "irow" => row.first = n == 0,
            "lastrow" => row.last = true,
            "taprtl" | "rtlrow" => row.rtl = true,
            // the ordinary way, which does not undo the other
            "ltrrow" => {}
            "clvmgf" => cell.vmerge = VMerge::Restart,
            "clvmrg" => cell.vmerge = VMerge::Continue,
            "clmgf" => cell.hmerge = Merge::First,
            "clmrg" => cell.hmerge = Merge::With,
            "clvertalt" => cell.valign = Some(VAlign::Top),
            "clvertalc" => cell.valign = Some(VAlign::Center),
            "clvertalb" => cell.valign = Some(VAlign::Bottom),
            "clshdng" => cell.shade.0 = n,
            "clcfpat" => cell.shade.1 = n,
            "clcbpat" => cell.shade.2 = n,
            "cltxlrtb" | "cltxlrtbv" => cell.direction = Some(TextDirection::Horizontal),
            "cltxtbrl" | "cltxtbrlv" => cell.direction = Some(TextDirection::Down),
            "cltxbtlr" => cell.direction = Some(TextDirection::Up),
            "clNoWrap" => cell.no_wrap = true,
            "clhidemark" => cell.hide_mark = true,
            // Word calls the room above that at the left, and the other way round
            "clpadl" => cell.margins[0] = Some(length.max(0.0)),
            "clpadt" => cell.margins[1] = Some(length.max(0.0)),
            "clpadb" => cell.margins[2] = Some(length.max(0.0)),
            "clpadr" => cell.margins[3] = Some(length.max(0.0)),
            "trpaddt" => row.margins[0] = Some(length.max(0.0)),
            "trpaddl" => row.margins[1] = Some(length.max(0.0)),
            "trpaddb" => row.margins[2] = Some(length.max(0.0)),
            "trpaddr" => row.margins[3] = Some(length.max(0.0)),
            _ if w.starts_with("tp") || w.starts_with("tdfrmtxt") || w == "tabsnoovrlp" => return place_word(row, w, n),
            _ => return ["tr", "cl", "ts", "irow", "tbl"].iter().any(|start| w.starts_with(start)),
        }
        true
    }

    /// The table of the rows `rows`.
    fn table(&self, rows: Vec<(RowDef, Vec<Blocks>)>) -> Option<Table> {
        let first = rows.first()?.0.clone();
        let rows: Vec<(RowDef, Vec<(CellDef, Blocks)>)> = rows.into_iter().map(|(row, cells)| joined(row, cells)).collect();
        let left = rows.iter().map(|(row, _)| row.left).min().unwrap_or(0);
        let columns = Columns::of(&rows, left);
        let lines = |borders: &Borders| borders.any_visible().then_some(*borders);
        let own = lines(&first.borders);
        let gap = points(first.gap).max(0.0);
        let [top, at_left, bottom, at_right] = first.margins;
        let props = TableProps {
            width: (first.width.0 == 3 && first.width.1 > 0).then(|| points(first.width.1)),
            width_pct: (first.width.0 == 2 && first.width.1 > 0).then(|| (first.width.1 as f32 / 50.0).min(600.0)),
            align: first.align.filter(|align| *align != Align::Left),
            indent: Some(points(left)),
            borders: own,
            cell_margins: Some([top.unwrap_or(0.0), at_left.unwrap_or(gap), bottom.unwrap_or(0.0), at_right.unwrap_or(gap)]),
            fixed: !first.fits,
            float: first.float,
            bidi_visual: first.rtl,
            ..TableProps::default()
        };
        let mut table = Table { props, grid: columns.widths(), rows: Vec::with_capacity(rows.len()), ..Table::default() };
        for (at, (row, cells)) in rows.into_iter().enumerate() {
            let (before, spans) = columns.row(at);
            let after = columns.count().saturating_sub(before + spans.iter().sum::<usize>());
            let of_row = lines(&row.borders);
            let exceptions = (of_row != own).then(|| Box::new(TableProps { borders: Some(row.borders), ..TableProps::default() }));
            let props = RowProps {
                height: (row.height != 0).then(|| points(row.height).abs()),
                height_rule: match row.height {
                    0 => HeightRule::Auto,
                    n if n < 0 => HeightRule::Exact,
                    _ => HeightRule::AtLeast,
                },
                header: row.header,
                cant_split: row.keep,
                exceptions,
                grid_before: before as u32,
                w_before: (before > 0).then(|| columns.width(0, before)),
                grid_after: after as u32,
                w_after: (after > 0).then(|| columns.width(columns.count() - after, after)),
                ..RowProps::default()
            };
            let mut from = before;
            let cells = cells.into_iter().zip(&spans).map(|((def, blocks), span)| {
                let width = columns.width(from, *span);
                from += span;
                self.cell(def, blocks, (*span, width), of_row.is_some())
            });
            table.rows.push(Row { props, cells: cells.collect(), ..Row::default() });
        }
        Some(table)
    }

    fn cell(&self, def: CellDef, blocks: Blocks, (span, width): (usize, f32), lines_around: bool) -> Cell {
        let mut borders = def.borders;
        if !lines_around {
            // where the table has no lines a side without one has nothing to say
            for side in [&mut borders.top, &mut borders.left, &mut borders.bottom, &mut borders.right] {
                *side = side.filter(|line| line.is_visible());
            }
        }
        let said = [borders.top, borders.left, borders.bottom, borders.right].iter().any(Option::is_some);
        let (strength, ink, paper) = def.shade;
        let margins = match def.margins {
            [Some(top), Some(left), Some(bottom), Some(right)] => Some([top, left, bottom, right]),
            _ => None,
        };
        let props = CellProps {
            width: Some(width),
            span: span as u32,
            vmerge: def.vmerge,
            shading: blend(strength, self.color(ink), self.color(paper)),
            borders: said.then_some(borders),
            valign: def.valign.filter(|align| *align != VAlign::Top),
            margins,
            partial_margins: Some(def.margins).filter(|sides| margins.is_none() && sides.iter().any(Option::is_some)),
            text_direction: def.direction.unwrap_or_default(),
            no_wrap: def.no_wrap,
            hide_mark: def.hide_mark,
            ..CellProps::default()
        };
        Cell { props, blocks, ..Cell::default() }
    }
}

/// A word of where a table stands that the text goes around.
fn place_word(row: &mut RowDef, w: &str, n: i32) -> bool {
    let float = row.float.get_or_insert(TableFloat {
        h_rel: Anchor::Column,
        v_rel: Anchor::Margin,
        x: 0.0,
        y: 0.0,
        h_align: None,
        v_align: None,
        dist: [0.0; 4],
        overlap: true,
    });
    let length = points(n);
    match w {
        "tphpg" => float.h_rel = Anchor::Page,
        "tphmrg" => float.h_rel = Anchor::Margin,
        "tphcol" => float.h_rel = Anchor::Column,
        "tpvpg" => float.v_rel = Anchor::Page,
        "tpvmrg" => float.v_rel = Anchor::Margin,
        "tpvpara" => float.v_rel = Anchor::Paragraph,
        "tposx" | "tposnegx" => (float.x, float.h_align) = (length, None),
        "tposy" | "tposnegy" => (float.y, float.v_align) = (length, None),
        "tposxl" => float.h_align = Some(FloatAlign::Start),
        "tposxc" => float.h_align = Some(FloatAlign::Center),
        "tposxr" => float.h_align = Some(FloatAlign::End),
        "tposxi" => float.h_align = Some(FloatAlign::Inside),
        "tposxo" => float.h_align = Some(FloatAlign::Outside),
        "tposyt" => float.v_align = Some(FloatAlign::Start),
        "tposyc" => float.v_align = Some(FloatAlign::Center),
        "tposyb" => float.v_align = Some(FloatAlign::End),
        "tposyin" => float.v_align = Some(FloatAlign::Inside),
        "tposyout" => float.v_align = Some(FloatAlign::Outside),
        "tdfrmtxtLeft" => float.dist[0] = length.max(0.0),
        "tdfrmtxtTop" => float.dist[1] = length.max(0.0),
        "tdfrmtxtRight" => float.dist[2] = length.max(0.0),
        "tdfrmtxtBottom" => float.dist[3] = length.max(0.0),
        "tabsnoovrlp" => float.overlap = n == 0,
        _ => {}
    }
    true
}

/// The rows of each table of those one after the other. They are one, unless the words say that it
/// ends and another begins, which stands elsewhere or is as wide as none of it.
fn parted(rows: Vec<(RowDef, Vec<Blocks>)>) -> Vec<Vec<(RowDef, Vec<Blocks>)>> {
    let mut tables: Vec<Vec<(RowDef, Vec<Blocks>)>> = Vec::new();
    for row in rows {
        let place = |row: &RowDef| (row.width, row.align, row.left);
        let same = |(before, _): &(RowDef, Vec<Blocks>)| !(before.last && row.0.first) || place(before) == place(&row.0);
        match tables.last_mut().filter(|table| table.last().is_some_and(same)) {
            Some(table) => table.push(row),
            None => tables.push(vec![row]),
        }
    }
    tables
}

/// The cells of a row with what the words say of each, the merged ones in the one before.
fn joined(row: RowDef, cells: Vec<Blocks>) -> (RowDef, Vec<(CellDef, Blocks)>) {
    let empty = || vec![Arc::new(Block::Para(Paragraph::new()))];
    let missing = row.cells.len().saturating_sub(cells.len());
    let mut out: Vec<(CellDef, Blocks)> = Vec::with_capacity(cells.len() + missing);
    let mut defs = row.cells.clone().into_iter();
    for blocks in cells.into_iter().chain(std::iter::repeat_with(empty).take(missing)) {
        let def = defs.next().unwrap_or_default();
        match out.last_mut().filter(|_| def.hmerge == Merge::With) {
            Some((before, text)) => {
                before.right = def.right;
                let says = |block: &Arc<Block>| !matches!(&**block, Block::Para(p) if p.text.is_empty());
                text.extend(blocks.into_iter().filter(says));
            }
            None => out.push((def, if blocks.is_empty() { empty() } else { blocks })),
        }
    }
    out.truncate(MAX_COLS);
    (row, out)
}

/// The columns of a table, and which of them the cells of each row take.
struct Columns {
    /// Where each ends, in twips from the edge of the table.
    ends: Vec<i32>,
    /// The columns in front of each row, and how many each of its cells takes.
    rows: Vec<(usize, Vec<usize>)>,
}

impl Columns {
    /// Every edge of a cell ends a column. One odd row does not cost the table the others: past
    /// as many columns as there may be, or where they are too narrow, the narrowest go, and a
    /// cell ends at the nearest edge that is left. One that ends before the one in front, or says
    /// no end, has a column all the same.
    fn of(rows: &[(RowDef, Vec<(CellDef, Blocks)>)], left: i32) -> Columns {
        let most = rows.iter().map(|(_, cells)| cells.len()).max().unwrap_or(0).max(1);
        let mut edges: Vec<i32> = rows.iter().flat_map(|(row, cells)| cells.iter().map(|(def, _)| def.right).chain([row.left])).collect();
        edges.iter_mut().for_each(|edge| *edge = edge.saturating_sub(left));
        edges.retain(|edge| *edge > 0);
        edges.sort_unstable();
        edges.dedup();
        let mut ends = coarse_edges(&edges);
        if ends.len() < most {
            let whole = ends.last().copied().filter(|end| *end > 0).unwrap_or((WIDTH * 20.0) as i32);
            ends = (1..=most as i32).map(|i| (i64::from(whole) * i64::from(i) / most as i64) as i32).collect();
        }
        let rows = rows.iter().map(|(row, cells)| {
            let room = ends.len() - cells.len().min(ends.len());
            let before = nearest_edge(&ends, row.left.saturating_sub(left)).min(room);
            let mut at = before;
            let mut stops: Vec<usize> = Vec::with_capacity(cells.len());
            for (def, _) in cells {
                at = nearest_edge(&ends, def.right.saturating_sub(left)).max(at + 1);
                stops.push(at);
            }
            // the ones pushed past the edge of the table move back, each with a column of its own
            let mut limit = ends.len();
            for stop in stops.iter_mut().rev() {
                *stop = (*stop).min(limit);
                limit = stop.saturating_sub(1);
            }
            let mut from = before;
            let spans = stops.into_iter().map(|stop| {
                let span = stop.saturating_sub(from).max(1);
                from = stop;
                span
            });
            (before, spans.collect())
        });
        let rows = rows.collect();
        Columns { ends, rows }
    }

    fn count(&self) -> usize {
        self.ends.len()
    }

    fn row(&self, at: usize) -> (usize, Vec<usize>) {
        self.rows.get(at).cloned().unwrap_or_default()
    }

    /// How wide `span` columns from `from` are.
    fn width(&self, from: usize, span: usize) -> f32 {
        let end = |at: usize| at.checked_sub(1).and_then(|at| self.ends.get(at).or(self.ends.last())).copied().unwrap_or(0);
        (i64::from(end(from + span)) - i64::from(end(from))) as f32 / 20.0
    }

    fn widths(&self) -> Vec<f32> {
        (0..self.count()).map(|at| self.width(at, 1)).collect()
    }
}

/// The edges that are kept of `edges`, which are in order and above none. The narrowest column
/// goes into the next, one at a time, while there are too many or one is too narrow. The last
/// edge is that of the table, and stays.
fn coarse_edges(edges: &[i32]) -> Vec<i32> {
    let n = edges.len();
    // the ones next to each among those still there
    let mut left: Vec<Option<usize>> = (0..n).map(|i| i.checked_sub(1)).collect();
    let mut right: Vec<Option<usize>> = (1..=n).map(|i| (i < n).then_some(i)).collect();
    let mut kept = vec![true; n];
    let at = |i: Option<usize>| i.and_then(|i| edges.get(i)).map_or(0, |edge| i64::from(*edge));
    let width = |i: usize, left: &[Option<usize>]| at(Some(i)) - at(left.get(i).copied().flatten());
    let mut narrowest: BinaryHeap<Reverse<(i64, usize)>> = (0..n).map(|i| Reverse((width(i, &left), i))).collect();
    let mut count = n;
    while count > 1 {
        let Some(Reverse((w, i))) = narrowest.pop() else { break };
        // one that has grown since, or is gone, has a newer entry or none
        if !kept.get(i).copied().unwrap_or(false) || w != width(i, &left) {
            continue;
        }
        if count <= MAX_COLS && w > NO_COLUMN {
            break;
        }
        let last = right.get(i).copied().flatten().is_none();
        let Some(gone) = (if last { left.get(i).copied().flatten() } else { Some(i) }) else { break };
        let before = left.get(gone).copied().flatten();
        let after = right.get(gone).copied().flatten();
        if let Some(slot) = before.and_then(|b| right.get_mut(b)) {
            *slot = after;
        }
        if let Some(a) = after {
            if let Some(slot) = left.get_mut(a) {
                *slot = before;
            }
            narrowest.push(Reverse((width(a, &left), a)));
        }
        if let Some(slot) = kept.get_mut(gone) {
            *slot = false;
        }
        count -= 1;
    }
    edges.iter().zip(&kept).filter(|(_, kept)| **kept).map(|(edge, _)| *edge).collect()
}

/// The number of the edge nearest to `x`, from 1; 0 is the edge of the table.
fn nearest_edge(edges: &[i32], x: i32) -> usize {
    if x <= 0 {
        return 0;
    }
    let p = edges.partition_point(|edge| *edge < x);
    let below = p.checked_sub(1).and_then(|below| edges.get(below)).copied().unwrap_or(0);
    match edges.get(p) {
        Some(above) if i64::from(*above) - i64::from(x) <= i64::from(x) - i64::from(below) => p + 1,
        Some(_) => p,
        None => edges.len(),
    }
}
