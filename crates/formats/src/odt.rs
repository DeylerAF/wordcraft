//! OpenDocument Text (`.odt`, `.ott`, `.fodt`) import and export via `craft-odf`.

use std::sync::Arc;

use wordcraft_doc::para::{InlineObject, PTabAlign, PTabBase};
use wordcraft_doc::props::{TabAlign, TabLeader, TabStop};
use wordcraft_doc::styles::StyleSheet;
use wordcraft_doc::table::MAX_TABLE_DEPTH;
use wordcraft_doc::{Block, Document, PartKind, SectionProps, Table};

use crate::shared_section;

mod bands;
mod frames;
mod lists;
mod looks;
mod part;
mod places;
mod settle;
mod sources;
#[cfg(test)]
mod tests;

pub use craft_odf::text::{CryptError, TEMPLATE_MIME, TEXT_MIME, decrypt, encrypt, is_encrypted};

/// Text room, points, that header and footer bands leave on a page (as Page Setup's margins must).
const MIN_TEXT_ROOM: f32 = 36.0;

/// A shared document opened as a WordCraft one, the bands of its headers and footers as tall as
/// LibreOffice has them ([`take_spacing`]), its pages keeping the text room they leave
/// ([`keep_section_room`]), its text in the font its file says ([`fixed_font`]), its tables where
/// they stand ([`places`]), its pictures with what they are bitmaps of ([`sources`]) and its styles
/// with all that the file's say ([`looks::read`]).
fn from_shared(shared: craft_wordmodel::Document, settled: &settle::Settled, package: &[u8]) -> Result<Document, String> {
    let mut doc = wordcraft_docx::from_shared_model(shared).map_err(|e| e.to_string())?;
    if !doc.media.is_empty() {
        doc.media.extend(sources::read(package));
    }
    let names = craft_xml::Canonical::new(craft_odf::NAMESPACES);
    let root = craft_xml::Options::canonical(&names).parse(&settled.styles).ok();
    let spacings = root.as_ref().map(dynamic_spacings).unwrap_or_default();
    each_section(&mut doc, &mut |sec| {
        take_spacing(sec, &spacings);
        keep_section_room(sec);
    });
    if let Some(font) = root.as_ref().and_then(fixed_font) {
        Arc::make_mut(&mut doc.styles).default_chr.font = Some(font);
    }
    lists::read(&mut doc);
    each_table(&mut doc, &mut |table, _| {
        table.props.cell_margins.get_or_insert([0.0; 4]);
        settled.places.read(table);
    });
    looks::unmark(&mut doc);
    if let Some(root) = &root {
        looks::read(&mut doc, root);
    }
    Ok(doc)
}

/// The font of a file's default paragraph style when it is a monospaced one that its Standard
/// style leaves as it is. The shared reader passes such a font over (to it monospaced text is
/// code), so a document written in one opened in the font of a document that names none, and so
/// did every copy the writer had saved, which puts a document's font there.
fn fixed_font(root: &craft_xml::El) -> Option<String> {
    let styles = root.child("office:styles")?;
    let paragraph = |e: &&craft_xml::El| e.attr("style:family") == Some("paragraph");
    // a font face stands for its family
    let family = |text: &craft_xml::El| {
        let named = text.attr("style:font-name").map(|name| {
            let mut faces = root.children("office:font-face-decls").flat_map(|list| list.children("style:font-face"));
            faces.find(|face| face.attr("style:name") == Some(name)).and_then(|face| face.attr("svg:font-family")).unwrap_or(name).to_string()
        });
        let family = text.attr("fo:font-family").map(str::to_string).or(named)?;
        let family = family.split(',').next().unwrap_or_default().trim().trim_matches(['\'', '"']).to_string();
        (!family.is_empty()).then_some(family)
    };
    let own = |style: &craft_xml::El| style.child("style:text-properties").and_then(family);
    if styles.children("style:style").filter(paragraph).find(|s| s.attr("style:name") == Some("Standard")).and_then(own).is_some() {
        return None;
    }
    let default = styles.children("style:default-style").filter(paragraph).filter_map(own).last()?;
    craft_wordmodel::font_kind::is_mono(&default).then_some(default)
}

/// The most layouts of a file whose bands are looked at ([`dynamic_spacings`]).
const MAX_SPACINGS: usize = 256;

/// The band of a header or footer with dynamic spacing (`style:dynamic-spacing`), in points: the
/// shared reader keeps no trace of its spacing, only the two together.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spacing {
    height: f32,
    spacing: f32,
}

/// The bands with dynamic spacing of a file's page layouts. LibreOffice writes it for every
/// document that comes from a Word one.
fn dynamic_spacings(root: &craft_xml::El) -> Vec<Spacing> {
    let mut out = Vec::new();
    let layouts = root.children("office:automatic-styles").flat_map(|list| list.children("style:page-layout"));
    for layout in layouts.take(MAX_SPACINGS) {
        for (band, gap) in [("style:header-style", "fo:margin-bottom"), ("style:footer-style", "fo:margin-top")] {
            let Some(band) = layout.child(band).and_then(|b| b.child("style:header-footer-properties")) else { continue };
            let length = |name: &str| band.attr(name).and_then(craft_odf::units::length_pt).map(|v| v as f32).filter(|v| *v >= 0.0);
            if band.attr("style:dynamic-spacing").is_some_and(|v| v.trim() == "true")
                && let Some(spacing) = length(gap).filter(|v| *v > 0.0)
            {
                out.push(Spacing { height: length("fo:min-height").or_else(|| length("svg:height")).unwrap_or(0.0), spacing });
            }
        }
    }
    out
}

/// The height of a header's or footer's band has its spacing in it: with `fo:min-height="3cm"` and
/// `fo:margin-bottom="1cm"` LibreOffice starts the text 3 cm below the header's start, not 4
/// (measured, with dynamic spacing or without; a header taller than what the spacing leaves pushes
/// the text down, the spacing kept below it unless it is dynamic). The writer of `craft-odf`
/// writes it so too, but its reader adds the two, so a file made elsewhere had less text on each
/// page than it should, and less again after each save.
fn take_spacing(sec: &mut SectionProps, spacings: &[Spacing]) {
    let of = |gap: f32, room: f32| {
        if gap > 0.0 {
            return gap;
        }
        spacings.iter().find(|s| (s.height + s.spacing - room).abs() < 0.05).map_or(0.0, |s| s.spacing)
    };
    let shown = |set: &wordcraft_doc::section::HeaderSet| set.default.is_some() || set.first.is_some() || set.even.is_some();
    if shown(&sec.headers) {
        let spacing = of(sec.header_gap, sec.margin_top - sec.header);
        // a band lower than its spacing is as tall as that: its text pushes the rest down anyway
        let least = (sec.header + sec.header_gap.max(0.0)).min(sec.margin_top);
        sec.margin_top = (sec.margin_top - spacing).max(least);
    }
    if shown(&sec.footers) {
        let spacing = of(sec.footer_gap, sec.margin_bottom - sec.footer);
        let least = (sec.footer + sec.footer_gap.max(0.0)).min(sec.margin_bottom);
        sec.margin_bottom = (sec.margin_bottom - spacing).max(least);
    }
}

/// Runs `change` on every table of a document, with how many tables it stands in. A cell of a file
/// that says nothing of the room inside it has none, where one of Word's has a little; the ones that
/// do say it keep theirs.
fn each_table(doc: &mut Document, change: &mut dyn FnMut(&mut Table, usize)) {
    fn walk(blocks: &mut [Arc<Block>], change: &mut dyn FnMut(&mut Table, usize), depth: usize) {
        for block in blocks.iter_mut().filter(|b| matches!(***b, Block::Table(_))) {
            if let Block::Table(table) = Arc::make_mut(block) {
                change(table, depth);
                if depth < MAX_TABLE_DEPTH {
                    table.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|cell| walk(&mut cell.blocks, change, depth + 1));
                }
            }
        }
    }
    walk(&mut doc.body, change, 0);
    doc.parts.values_mut().for_each(|part| walk(&mut part.blocks, change, 0));
}

/// Runs `change` on every section of a document.
fn each_section(doc: &mut Document, change: &mut dyn FnMut(&mut SectionProps)) {
    for b in &mut doc.body {
        // only the paragraphs that end a section are copied to be changed
        if b.as_para().is_some_and(|p| p.section.is_some())
            && let Block::Para(p) = &mut *Arc::make_mut(b)
            && let Some(sec) = p.section.as_mut()
        {
            change(sec);
        }
    }
    change(&mut doc.last_section);
}

/// A page's header and footer bands grow its margins, and a band as tall as the page (to fit a
/// full-page picture, #5806) takes all the text's room: every page then draws one line below the
/// paper and the rest of the body is missing from the render and PDF. The bands grow the margins
/// only while the text keeps half an inch (Page Setup's rule for margins): the larger margin, the
/// larger band with it, gives up the excess first, so the smaller band is kept whole. The band's
/// own height is untouched: the header still draws as tall as its content.
///
/// `craft-odf` caps a band at the page's longer side rather than at the room left for text; this
/// is the guard that keeps the text on the page until the shared reader makes the same one.
fn keep_section_room(sec: &mut SectionProps) {
    if !(sec.page_h.is_finite() && sec.margin_top.is_finite() && sec.margin_bottom.is_finite()) {
        return;
    }
    let mut excess = sec.margin_top + sec.margin_bottom - (sec.page_h - MIN_TEXT_ROOM);
    if excess <= 0.0 {
        return;
    }
    let (first, second) = if sec.margin_top >= sec.margin_bottom {
        (&mut sec.margin_top, &mut sec.margin_bottom)
    } else {
        (&mut sec.margin_bottom, &mut sec.margin_top)
    };
    let cut = excess.min(first.max(0.0));
    *first -= cut;
    excess -= cut;
    if excess > 0.0 {
        *second = (*second - excess).max(0.0);
    }
}

pub fn import(bytes: &[u8]) -> Result<Document, String> {
    let settled = settle::package(bytes);
    let package = settled.package.as_deref().unwrap_or(bytes);
    from_shared(craft_odf::text::import(package)?, &settled, package)
}

pub fn import_on(bytes: &[u8], page: &SectionProps) -> Result<Document, String> {
    let settled = settle::package(bytes);
    let package = settled.package.as_deref().unwrap_or(bytes);
    from_shared(craft_odf::text::import_on(package, &shared_section(page)?)?, &settled, package)
}

pub fn import_flat(bytes: &[u8]) -> Result<Document, String> {
    import(&package_of(bytes)?)
}

pub fn import_flat_on(bytes: &[u8], page: &SectionProps) -> Result<Document, String> {
    import_on(&package_of(bytes)?, page)
}

/// A flat file taken apart into a package, as the shared reader does to open one.
fn package_of(flat: &[u8]) -> Result<Vec<u8>, String> {
    let named = part::named_as_usual(flat);
    let flat = named.as_deref().unwrap_or(flat);
    craft_odf::flat::to_package(flat, TEXT_MIME, &craft_odf::Limits::DEFAULT).map_err(|e| format!("FODT: {e}"))
}

/// The shared model an OpenDocument file is written from. ODF's `dc:date` is an instant (a `Z`
/// means UTC), so a tracked change is dated by its UTC time where it is known: its `date` is the
/// local wall-clock time Word writes in `w:date` (#6851). With it the places of its tables, whose
/// numbers it has ([`places`]).
fn odf_model(doc: &Document) -> Result<(craft_wordmodel::Document, places::Places), String> {
    let mut marked = looks::mark(with_ptab_stops(&with_own_bands(doc)));
    let places = places::mark(&mut marked);
    let mut shared = crate::to_shared(&marked)?;
    for r in &mut shared.revisions {
        if let Some(utc) = &r.date_utc {
            r.date = utc.clone();
        }
    }
    Ok((shared, places))
}

/// The document with every section naming its headers and footers. One that names none goes on with
/// those of the section before it, and a page style of OpenDocument has its own or none: without
/// them the pages after a section break lost theirs.
fn with_own_bands(doc: &Document) -> std::borrow::Cow<'_, Document> {
    type Set = wordcraft_doc::section::HeaderSet;
    let section_of = |b: &Arc<Block>| b.as_para().is_some_and(|p| p.section.is_some());
    if !doc.body.iter().any(section_of) {
        return std::borrow::Cow::Borrowed(doc);
    }
    fn go_on(own: &mut Set, before: &mut Set) {
        for (own, before) in [(&mut own.default, &mut before.default), (&mut own.first, &mut before.first), (&mut own.even, &mut before.even)] {
            *own = own.or(*before);
            *before = *own;
        }
    }
    let mut out = doc.clone();
    let (mut headers, mut footers) = (Set::default(), Set::default());
    for block in out.body.iter_mut().filter(|b| section_of(b)) {
        if let Block::Para(p) = Arc::make_mut(block)
            && let Some(section) = p.section.as_deref_mut()
        {
            go_on(&mut section.headers, &mut headers);
            go_on(&mut section.footers, &mut footers);
        }
    }
    go_on(&mut out.last_section.headers, &mut headers);
    go_on(&mut out.last_section.footers, &mut footers);
    std::borrow::Cow::Owned(out)
}

/// The document with a tab stop for each positional tab (`w:ptab`). ODF has no positional tab:
/// one is written as a plain `text:tab`, so without a stop where it lands the text after it moves
/// back to the next default stop and loses its alignment and leader (#7293). As Word does when it
/// saves an ODT, each paragraph that has one gets an ordinary stop at the tab's place (as
/// [`ptab_stop`] works it out), with its alignment and leader. Body paragraphs and those of
/// headers and footers are covered; a positional tab in a table cell or text box, whose width
/// isn't known here, stays a plain tab.
fn with_ptab_stops(doc: &Document) -> std::borrow::Cow<'_, Document> {
    let has_ptab = |b: &Arc<Block>| b.as_para().is_some_and(|p| p.objects.iter().any(|o| matches!(o, InlineObject::PositionalTab { .. })));
    if !doc.body.iter().any(has_ptab) && !doc.parts.values().any(|part| part.blocks.iter().any(has_ptab)) {
        return std::borrow::Cow::Borrowed(doc);
    }
    let mut out = doc.clone();
    let styles = Arc::clone(&doc.styles);
    // A body paragraph is in the section the next section break (or the last section) ends.
    let mut sec = &doc.last_section;
    for i in (0..out.body.len()).rev() {
        if let Some(s) = doc.body[i].as_para().and_then(|p| p.section.as_deref()) {
            sec = s;
        }
        if has_ptab(&out.body[i]) {
            let width = sec.column_boxes().first().map_or_else(|| sec.text_width(), |&(_, w)| w);
            add_ptab_stops(&mut out.body[i], &styles, width);
        }
    }
    let sections: Vec<&SectionProps> =
        doc.body.iter().filter_map(|b| b.as_para().and_then(|p| p.section.as_deref())).chain(std::iter::once(&doc.last_section)).collect();
    for (&id, part) in &mut out.parts {
        if !matches!(part.kind, PartKind::Header | PartKind::Footer) {
            continue;
        }
        let shows = |s: &SectionProps| [&s.headers, &s.footers].iter().any(|h| [h.default, h.first, h.even].contains(&Some(id)));
        let width = sections.iter().copied().find(|s| shows(s)).unwrap_or(&doc.last_section).text_width();
        for b in &mut part.blocks {
            if has_ptab(b) {
                add_ptab_stops(b, &styles, width);
            }
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Adds to paragraph `b`, in a text column `width` points wide, a stop for each of its positional
/// tabs, replacing any stop of its own at the same place.
fn add_ptab_stops(b: &mut Arc<Block>, styles: &StyleSheet, width: f32) {
    let Block::Para(p) = Arc::make_mut(b) else { return };
    let rp = styles.resolve_para(&p.props);
    let stops: Vec<TabStop> = p
        .objects
        .iter()
        .filter_map(|o| match o {
            InlineObject::PositionalTab { align, relative_to, leader } => {
                Some(ptab_stop(*align, *relative_to, *leader, width, (rp.indent_left, rp.indent_right)))
            }
            _ => None,
        })
        .collect();
    let tabs = p.props.tabs.get_or_insert_with(Vec::new);
    for stop in stops {
        // Layout ignores the paragraph's own stops for a positional tab, so a stop of its own at
        // the same place gives way to the positional tab's alignment and leader.
        tabs.retain(|t| (t.pos - stop.pos).abs() >= 0.5);
        tabs.push(stop);
    }
    tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
}

/// Where a positional tab lands in a text column `width` points wide, given the paragraph's left
/// and right indents, as layout places it: the left edge, centre or right edge of the margins or
/// of the indents.
fn ptab_stop(align: PTabAlign, base: PTabBase, leader: TabLeader, width: f32, indents: (f32, f32)) -> TabStop {
    let (lo, hi) = match base {
        PTabBase::Margin => (0.0, width),
        PTabBase::Indent => (indents.0, width - indents.1),
    };
    let (pos, align) = match align {
        PTabAlign::Left => (lo, TabAlign::Left),
        PTabAlign::Center => ((lo + hi) / 2.0, TabAlign::Center),
        PTabAlign::Right => (hi, TabAlign::Right),
    };
    TabStop { pos, align, leader }
}

pub fn export(doc: &Document) -> Result<Vec<u8>, String> {
    let doc = &*doc.with_letters_in_text();
    let (shared, places) = odf_model(doc)?;
    craft_odf::text::export(&shared).map(|bytes| sources::write(looks::write(bytes, doc, &places), doc))
}

pub fn export_template(doc: &Document) -> Result<Vec<u8>, String> {
    let doc = &*doc.with_letters_in_text();
    let (shared, places) = odf_model(doc)?;
    craft_odf::text::export_template(&shared).map(|bytes| sources::write(looks::write(bytes, doc, &places), doc))
}

pub fn export_flat(doc: &Document) -> Result<Vec<u8>, String> {
    craft_odf::flat::from_package(&export(doc)?, &craft_odf::Limits::DEFAULT).map_err(|e| format!("FODT: {e}"))
}
