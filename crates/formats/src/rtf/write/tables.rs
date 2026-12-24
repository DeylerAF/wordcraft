//! Tables: RTF has rows and no table, and no styles that a reader could be sure to apply, so each
//! row says where it stands and how its cells look.

use wordcraft_doc::Table;
use wordcraft_doc::para::{Anchor, FloatAlign};
use wordcraft_doc::props::{Align, Border, BorderStyle, Borders, CharProps, HeightRule, ParaProps, Rgb, TableFloat, TextDirection, VAlign, VMerge};
use wordcraft_doc::styles::{PartSet, TablePart, TableStyleProps, part_borders};
use wordcraft_doc::table::Row;

use super::{End, MAX_DEPTH, Place, Words, Writer, twips};

/// The room inside the cells of a table that says nothing of it: above, left, below, right.
const ROOM: [f32; 4] = [0.0, 5.4, 0.0, 5.4];

/// What the style of its table and the table give a cell.
struct Look {
    fill: Option<Rgb>,
    /// Its four lines; one that is not there has none.
    borders: Borders,
    v_align: Option<VAlign>,
    /// What they give the paragraphs in it, and the letters.
    text: (ParaProps, CharProps),
}

/// A table as it is written.
struct Shape {
    style: Option<TableStyleProps>,
    columns: usize,
    /// The right end of each column, from the edge of the table.
    ends: Vec<f32>,
    /// The edge of the table from where the text starts.
    edge: f32,
    room: [f32; 4],
}

impl Shape {
    /// Where the column `at` starts.
    fn start(&self, at: usize) -> f32 {
        at.checked_sub(1).and_then(|i| self.ends.get(i).or(self.ends.last())).copied().unwrap_or(0.0)
    }
}

/// The first of `lines` that is said.
fn first_of(lines: [Option<Border>; 4]) -> Option<Border> {
    lines.into_iter().flatten().next()
}

/// The look of the cell `ci` of the row `ri`.
fn look(t: &Table, shape: &Shape, (ri, ci): (usize, usize)) -> Option<Look> {
    let row = t.rows.get(ri)?;
    let cell = row.cells.get(ci)?;
    let (rows, columns, at, span) = (t.rows.len(), shape.columns, t.grid_col(ri, ci), cell.span());
    let mut text = (shape.style.as_ref().map(|s| s.para.clone()).unwrap_or_default(), CharProps::default());
    let (mut fill, mut v_align, mut parts) = (None, None, Vec::new());
    if let Some(style) = &shape.style {
        let bands = (style.parts.band_size.unwrap_or(0), style.parts.col_band_size.unwrap_or(0));
        for part in PartSet::of_cell(&t.props.look, bands, (ri, rows), (at, span, columns)).iter() {
            let of = style.part(part);
            (fill, v_align) = (of.fill.or(fill), of.v_align.or(v_align));
            text.0.align = of.align.or(text.0.align);
            text.1.overlay(&of.chr);
            if let Some(borders) = of.borders.filter(|_| part != TablePart::WholeTable) {
                parts.push((part, borders));
            }
        }
    }
    let mut whole = shape.style.as_ref().and_then(|s| s.parts.borders).unwrap_or_default();
    if let Some(own) = t.props.borders {
        whole.overlay(&own);
    }
    let own = cell.props.borders.unwrap_or_default();
    let of_row = row.props.exceptions.as_ref().and_then(|e| e.borders).unwrap_or_default();
    let (first, last) = (at == row.first_grid(), at + span >= columns.saturating_sub(row.grid_after()));
    let of_parts = part_borders(&parts, (ri, rows), (first, last));
    let pick = |is_end: bool, end: Option<Border>, inner: Option<Border>| if is_end { end } else { inner };
    let (top, bottom) = (ri == 0, ri + 1 == rows);
    let borders = Borders {
        top: first_of([own.top, pick(top, of_row.top, of_row.between), of_parts.top, pick(top, whole.top, whole.between)]),
        bottom: first_of([own.bottom, pick(bottom, of_row.bottom, of_row.between), of_parts.bottom, pick(bottom, whole.bottom, whole.between)]),
        left: first_of([own.left, pick(first, of_row.left, of_row.inside_v), of_parts.left, pick(first, whole.left, whole.inside_v)]),
        right: first_of([own.right, pick(last, of_row.right, of_row.inside_v), of_parts.right, pick(last, whole.right, whole.inside_v)]),
        ..Borders::default()
    };
    Some(Look { fill: cell.props.shading.or(fill), borders, v_align: cell.props.valign.or(v_align), text })
}

impl Writer<'_> {
    fn shape(&self, t: &Table, place: Place) -> Shape {
        let style = t.props.style.as_deref().and_then(|id| self.doc.styles.table_style(id));
        let of_row = |r: &Row| r.first_grid() + r.cells.iter().map(|c| c.span()).sum::<usize>() + r.grid_after();
        let columns = t.rows.iter().map(of_row).max().unwrap_or(0).max(t.grid.len()).max(1);
        let room = t.props.cell_margins.or(style.as_ref().and_then(|s| s.parts.cell_margins)).unwrap_or(ROOM);
        // In older documents of Word the text of the first cell stands at the margin, and its
        // edge outside it.
        let in_text = self.doc.settings.effective_compat_mode() >= 15 || place.depth > 0;
        let out = if in_text || t.props.float.is_some() { 0.0 } else { room[1] };
        let share = if in_text { place.width } else { place.width + room[1] + room[3] };
        let above_none = |w: &f32| w.is_finite() && *w > 0.0;
        let whole = match (t.props.width_pct.filter(above_none), t.props.width.filter(above_none)) {
            (Some(pct), _) => Some(share * pct / 100.0),
            (None, width) => width,
        };
        let said: f32 = t.grid.iter().take(columns).sum();
        // a grid that is not one: all the columns are as wide
        let is_grid = t.grid.len() >= columns && t.grid.iter().all(above_none) && said.is_finite();
        let scale = whole.map_or(1.0, |whole| if is_grid { whole / said } else { 1.0 });
        let each = whole.unwrap_or(share).max(1.0) / columns as f32;
        let mut at = 0.0;
        let ends = (0..columns)
            .map(|i| {
                at += if is_grid { t.grid.get(i).copied().unwrap_or(0.0) * scale } else { each };
                at
            })
            .collect();
        Shape { style, columns, ends, edge: t.props.indent.unwrap_or(0.0) - out, room }
    }

    pub(super) fn table(&mut self, t: &Table, place: Place) {
        let shape = self.shape(t, place);
        let depth = place.depth + 1;
        self.apart(t, place);
        for (ri, row) in t.rows.iter().enumerate() {
            let looks: Vec<Look> = (0..row.cells.len()).filter_map(|ci| look(t, &shape, (ri, ci))).collect();
            if depth > MAX_DEPTH || looks.is_empty() {
                // too deep to be a table: its text
                for cell in &row.cells {
                    self.blocks(&cell.blocks, place, End::Par);
                }
                continue;
            }
            let mut w = Words(String::from("\\trowd"));
            self.row_words(t, ri, &shape, &mut w);
            for (ci, look) in looks.iter().enumerate() {
                self.cell_words(t, (ri, ci), look, &shape, &mut w);
            }
            if depth == 1 {
                self.out.push_str(&w.0);
                self.out.push('\n');
            }
            let end = if depth == 1 { End::Cell } else { End::Nested };
            for (ci, (cell, look)) in row.cells.iter().zip(&looks).enumerate() {
                let at = t.grid_col(ri, ci);
                let [_, left, _, right] = cell.props.resolved_margins(shape.room);
                let width = (shape.start(at + cell.span()) - shape.start(at) - left - right).max(1.0);
                let place = Place { depth, table: Some(&look.text), width, room: (0.0, 0.0) };
                if cell.props.vmerge == VMerge::Continue {
                    self.empty(Place { table: None, ..place }, end);
                } else {
                    self.blocks(&cell.blocks, place, end);
                }
            }
            if depth == 1 {
                self.out.push_str("\\row\n");
            } else {
                self.out.push_str(&format!("{{\\*\\nesttableprops{}\\nestrow}}{{\\nonesttables\\par}}\n", w.0));
            }
        }
    }

    /// Two tables one after the other are one in RTF. With room between them they are two, and a
    /// line of that height is.
    fn apart(&mut self, t: &Table, place: Place) {
        let room = place.room.0 + t.props.space_before.unwrap_or(0.0).max(0.0);
        if place.room.0 > 0.0 && room >= 0.5 {
            let mut w = Words(String::from("\\pard\\plain"));
            self.in_table(place, &mut w);
            w.number("sl", -twips(room).max(20));
            w.number("slmult", 0);
            w.number("fs", 2);
            self.out.push_str(&w.0);
            self.out.push_str("\\par\n");
        }
    }

    fn row_words(&mut self, t: &Table, ri: usize, shape: &Shape, w: &mut Words) {
        let Some(row) = t.rows.get(ri) else { return };
        w.number("irow", ri as i64);
        w.number("irowband", ri as i64);
        if ri + 1 == t.rows.len() {
            w.word("lastrow");
        }
        w.word(if t.props.bidi_visual { "rtlrow" } else { "ltrrow" });
        if t.props.bidi_visual {
            w.word("taprtl");
        }
        w.word(match t.props.align {
            Some(Align::Center) => "trqc",
            Some(Align::Right) => "trqr",
            _ => "trql",
        });
        let [top, left, bottom, right] = shape.room;
        w.number("trgaph", twips((left + right) / 2.0));
        w.number("trleft", twips(shape.edge + shape.start(row.first_grid())));
        match (row.props.height, row.props.height_rule) {
            (Some(height), HeightRule::Exact) => w.number("trrh", -twips(height)),
            (Some(height), HeightRule::AtLeast) => w.number("trrh", twips(height)),
            _ => {}
        }
        if row.props.header {
            w.word("trhdr");
        }
        if row.props.cant_split {
            w.word("trkeep");
        }
        w.number("trautofit", i64::from(!t.props.fixed));
        // three is a width in twips, two one in fiftieths of a hundredth
        match (t.props.width_pct, t.props.width) {
            (Some(part), _) => {
                w.number("trftsWidth", 2);
                w.number("trwWidth", (f64::from(part) * 50.0).round() as i64);
            }
            (None, Some(width)) => {
                w.number("trftsWidth", 3);
                w.number("trwWidth", twips(width));
            }
            _ => w.number("trftsWidth", 1),
        }
        for (side, length) in [("l", left), ("t", top), ("b", bottom), ("r", right)] {
            w.number(&format!("trpadd{side}"), twips(length));
            w.number(&format!("trpaddf{side}"), 3);
        }
        if let Some(float) = &t.props.float {
            float_words(float, w);
        }
    }

    fn cell_words(&mut self, t: &Table, (ri, ci): (usize, usize), look: &Look, shape: &Shape, w: &mut Words) {
        let Some(cell) = t.rows.get(ri).and_then(|r| r.cells.get(ci)) else { return };
        match cell.props.vmerge {
            VMerge::None => {}
            VMerge::Restart => w.word("clvmgf"),
            VMerge::Continue => w.word("clvmrg"),
        }
        w.word(match look.v_align.unwrap_or(VAlign::Top) {
            VAlign::Top => "clvertalt",
            VAlign::Center => "clvertalc",
            VAlign::Bottom => "clvertalb",
        });
        let b = &look.borders;
        for (word, line) in [("clbrdrt", b.top), ("clbrdrl", b.left), ("clbrdrb", b.bottom), ("clbrdrr", b.right)] {
            w.word(word);
            // a line of no width, as a file of Word may have, is the thinnest one
            match line.filter(|l| l.style != BorderStyle::None) {
                Some(line) => self.border_words(Border { space: 0.0, ..line }, w),
                None => w.word("brdrnone"),
            }
        }
        if let Some(fill) = look.fill {
            let fill = self.color(fill);
            w.number("clcbpat", fill);
        }
        w.word(match cell.props.text_direction {
            TextDirection::Horizontal => "cltxlrtb",
            TextDirection::Down => "cltxtbrl",
            TextDirection::Up => "cltxbtlr",
        });
        if let Some([top, left, bottom, right]) = cell.props.margins.map(|sides| sides.map(Some)).or(cell.props.partial_margins) {
            // Word calls the room at the top that of the left, and the other way round
            for (side, length) in [("l", top), ("t", left), ("b", bottom), ("r", right)] {
                if let Some(length) = length {
                    w.number(&format!("clpad{side}"), twips(length));
                    w.number(&format!("clpadf{side}"), 3);
                }
            }
        }
        if cell.props.no_wrap {
            w.word("clNoWrap");
        }
        if cell.props.hide_mark {
            w.word("clhidemark");
        }
        let at = t.grid_col(ri, ci);
        let end = shape.start(at + cell.span());
        w.number("clftsWidth", 3);
        w.number("clwWidth", twips(end - shape.start(at)));
        w.number("cellx", twips(shape.edge + end));
    }
}

/// Where a table that the text goes around stands.
fn float_words(float: &TableFloat, w: &mut Words) {
    w.word(match float.h_rel {
        Anchor::Page => "tphpg",
        Anchor::Margin => "tphmrg",
        _ => "tphcol",
    });
    match float.h_align {
        Some(FloatAlign::Start) => w.word("tposxl"),
        Some(FloatAlign::Center) => w.word("tposxc"),
        Some(FloatAlign::End) => w.word("tposxr"),
        Some(FloatAlign::Inside) => w.word("tposxi"),
        Some(FloatAlign::Outside) => w.word("tposxo"),
        None => w.number(if float.x < 0.0 { "tposnegx" } else { "tposx" }, twips(float.x)),
    }
    w.word(match float.v_rel {
        Anchor::Page => "tpvpg",
        Anchor::Margin => "tpvmrg",
        _ => "tpvpara",
    });
    match float.v_align {
        Some(FloatAlign::Start) => w.word("tposyt"),
        Some(FloatAlign::Center) => w.word("tposyc"),
        Some(FloatAlign::End) => w.word("tposyb"),
        Some(FloatAlign::Inside) => w.word("tposyin"),
        Some(FloatAlign::Outside) => w.word("tposyout"),
        None => w.number(if float.y < 0.0 { "tposnegy" } else { "tposy" }, twips(float.y)),
    }
    for (side, length) in ["Left", "Top", "Right", "Bottom"].into_iter().zip(float.dist) {
        w.number(&format!("tdfrmtxt{side}"), twips(length));
    }
    if !float.overlap {
        w.number("tabsnoovrlp", 1);
    }
}
