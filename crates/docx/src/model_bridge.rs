//! Bounded conversion between craft-wordmodel and WordCraft's document model.

use std::collections::HashMap;
use std::sync::Arc;

use craft_docx::DocxError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use wordcraft_doc::picture_look::PictureLook;

pub(crate) fn convert<T, U>(value: T) -> Result<U, DocxError>
where
    T: Serialize,
    U: DeserializeOwned,
{
    let bytes = serde_json::to_vec(&value).map_err(|error| DocxError::Xml(format!("shared model conversion: {error}")))?;
    drop(value);
    serde_json::from_slice(&bytes).map_err(|error| DocxError::Xml(format!("shared model conversion: {error}")))
}

pub(crate) fn convert_ref<T, U>(value: &T) -> Result<U, DocxError>
where
    T: Serialize + ?Sized,
    U: DeserializeOwned,
{
    let bytes = serde_json::to_vec(value).map_err(|error| DocxError::Xml(format!("shared model conversion: {error}")))?;
    serde_json::from_slice(&bytes).map_err(|error| DocxError::Xml(format!("shared model conversion: {error}")))
}

fn migrate_change_slot<T>(
    style_slot: &mut Option<Box<wordcraft_doc::props::PropChange<T>>>,
    prop_slot: &mut Option<Box<wordcraft_doc::props::PropChange<T>>>,
) {
    if style_slot.is_none() {
        *style_slot = prop_slot.take();
    } else {
        *prop_slot = None;
    }
}

fn styles_from_shared(styles: craft_wordmodel::styles::StyleSheet) -> Result<wordcraft_doc::styles::StyleSheet, DocxError> {
    let mut sheet: wordcraft_doc::styles::StyleSheet = convert(styles)?;
    for st in &mut sheet.styles {
        migrate_change_slot(&mut st.para_change, &mut st.para.fmt_change);
        migrate_change_slot(&mut st.chr_change, &mut st.chr.fmt_change);
        if let Some(frame) = &mut st.para.frame {
            crate::drop_caps::from_shared(frame);
        }
    }
    Ok(sheet)
}

fn styles_to_shared(styles: &wordcraft_doc::styles::StyleSheet, marks: Marks) -> Result<craft_wordmodel::styles::StyleSheet, DocxError> {
    let mut styles = std::borrow::Cow::Borrowed(styles);
    let of_drop_cap = |props: &wordcraft_doc::ParaProps| props.frame.is_some() || props.drop_cap.is_some();
    if matches!(marks, Marks::Marked(..)) && styles.styles.iter().any(|style| of_drop_cap(&style.para)) {
        for style in &mut styles.to_mut().styles {
            crate::drop_caps::style_to_shared(&mut style.para);
        }
    }
    let mut sheet: craft_wordmodel::styles::StyleSheet = convert_ref(styles.as_ref())?;
    for st in &mut sheet.styles {
        if st.para_change.is_none() && st.para.fmt_change.is_some() {
            st.para_change = st.para.fmt_change.clone();
        }
        if st.chr_change.is_none() && st.chr.fmt_change.is_some() {
            st.chr_change = st.chr.fmt_change.clone();
        }
    }
    Ok(sheet)
}

// ---------------------------------------------------------------------------
// From Shared Model -> WordCraft Document
// ---------------------------------------------------------------------------

/// What goes along with the parts of a document out of the shared model.
struct Carried {
    /// The graphics converted already, by the address of the shared one.
    graphics: HashMap<usize, Arc<wordcraft_doc::graphic::Graphic>>,
    /// The looks of the pictures that carry their number, from 1 on ([`crate::looks`]).
    looks: Vec<Arc<PictureLook>>,
    /// Whether the letters of a drop cap that the shared reader joined to its text itself were a paragraph of their own.
    joined: bool,
}

fn blocks_from_shared(source: craft_wordmodel::Blocks, carried: &mut Carried) -> Result<wordcraft_doc::Blocks, DocxError> {
    source
        .into_iter()
        .map(|block| {
            let block = Arc::try_unwrap(block).unwrap_or_else(|shared| (*shared).clone());
            block_value_from_shared(block, carried).map(Arc::new)
        })
        .collect()
}

fn block_value_from_shared(source: craft_wordmodel::Block, carried: &mut Carried) -> Result<wordcraft_doc::Block, DocxError> {
    match source {
        craft_wordmodel::Block::Para(paragraph) => paragraph_value_from_shared(paragraph, carried).map(wordcraft_doc::Block::Para),
        craft_wordmodel::Block::Table(table) => table_value_from_shared(table, carried).map(wordcraft_doc::Block::Table),
    }
}

fn paragraph_value_from_shared(source: craft_wordmodel::para::Paragraph, carried: &mut Carried) -> Result<wordcraft_doc::para::Paragraph, DocxError> {
    let craft_wordmodel::para::Paragraph { text, runs, props, mark, objects, section, .. } = source;
    let mut paragraph = wordcraft_doc::para::Paragraph::new();
    paragraph.text = text;
    paragraph.runs =
        runs.into_iter().map(|run| Ok(wordcraft_doc::para::Run { len: run.len, props: convert(run.props)? })).collect::<Result<_, DocxError>>()?;
    paragraph.props = convert(props)?;
    paragraph.mark = convert(mark)?;
    paragraph.objects = objects.into_iter().map(|o| object_value_from_shared(o, carried)).collect::<Result<_, _>>()?;
    paragraph.section = section.map(|section| convert(*section).map(Box::new)).transpose()?;
    if let Some(frame) = &mut paragraph.props.frame {
        crate::drop_caps::from_shared(frame);
    }
    if carried.joined {
        paragraph.settle_drop_cap();
    }
    Ok(paragraph)
}

fn object_value_from_shared(
    source: craft_wordmodel::para::InlineObject,
    carried: &mut Carried,
) -> Result<wordcraft_doc::para::InlineObject, DocxError> {
    use craft_wordmodel::para::InlineObject as Source;
    use wordcraft_doc::para::InlineObject as Target;

    match source {
        Source::Image { media, w, h, alt, float, crop, fx, ole } => Ok(Target::Image {
            media,
            w,
            h,
            alt,
            float: wordcraft_doc::para::Float { look: look_of(&fx, carried), ..convert(float)? },
            crop,
            fx: convert(fx)?,
            ole: ole.map(|o| convert(Arc::try_unwrap(o).unwrap_or_else(|s| (*s).clone())).map(Arc::new)).transpose()?,
        }),
        Source::Graphic { w, h, alt, float, graphic } => {
            let key = Arc::as_ptr(&graphic) as usize;
            let graphic = if let Some(cached) = carried.graphics.get(&key) {
                Arc::clone(cached)
            } else {
                let converted: Arc<wordcraft_doc::graphic::Graphic> = Arc::new(convert(Arc::try_unwrap(graphic).unwrap_or_else(|s| (*s).clone()))?);
                carried.graphics.insert(key, Arc::clone(&converted));
                converted
            };
            Ok(Target::Graphic { w, h, alt, float: convert(float)?, graphic })
        }
        Source::Group { w, h, float, ch_w, ch_h, children, canvas } => Ok(Target::Group {
            w,
            h,
            float: convert(float)?,
            ch_w,
            ch_h,
            children: group_children_from_shared(children, carried)?,
            canvas: canvas.map(convert).transpose()?,
        }),
        other => convert(other).map(named_shape),
    }
}

/// The look of the picture with these corrections, whose soft edges are its number.
fn look_of(fx: &craft_wordmodel::picfx::PicFx, carried: &Carried) -> Option<Arc<PictureLook>> {
    let place = usize::try_from(fx.soft_edge_emu?).ok()?.checked_sub(1)?;
    carried.looks.get(place).cloned()
}

/// A shape whose freeform stands for a preset ([`crate::presets`]) as that preset: the kind
/// WordCraft has for it, or the preset with its geometry at the shape's size.
fn named_shape(mut object: wordcraft_doc::para::InlineObject) -> wordcraft_doc::para::InlineObject {
    use wordcraft_doc::para::{InlineObject, ShapeKind};

    let preset = match &object {
        InlineObject::Shape { kind: ShapeKind::Freeform, freeform: Some(f), .. } => crate::presets::stood_for(f),
        _ => None,
    };
    if let Some(preset) = preset {
        wordcraft_doc::preset::give(&mut object, preset);
    }
    object
}

/// A group's members. The shared reader keeps a hyperlinked nested group whole; WordCraft's
/// text box, layout and edit code looks one level deep, so lift its members into this group
/// (their offsets composed, scaled from the nested group's child space), as the reader does for
/// an unlinked one. The nested group's own link is dropped.
// lean: nested groups are flattened until WordCraft supports them (follow-up issue).
fn group_children_from_shared(
    children: Vec<craft_wordmodel::para::GroupChild>,
    carried: &mut Carried,
) -> Result<Vec<wordcraft_doc::para::GroupChild>, DocxError> {
    let mut out = Vec::with_capacity(children.len());
    for c in children {
        let (x, y) = (c.x, c.y);
        match object_value_from_shared(c.obj, carried)? {
            wordcraft_doc::para::InlineObject::Group { w, h, ch_w, ch_h, children, .. } => {
                let (kx, ky) = (if ch_w > 0.0 { w / ch_w } else { 1.0 }, if ch_h > 0.0 { h / ch_h } else { 1.0 });
                // `children` is already flat: the recursion converted the nested group first.
                out.extend(children.into_iter().map(|m| wordcraft_doc::para::GroupChild { x: x + m.x * kx, y: y + m.y * ky, obj: m.obj }));
            }
            obj => out.push(wordcraft_doc::para::GroupChild { x, y, obj }),
        }
    }
    Ok(out)
}

fn table_value_from_shared(source: craft_wordmodel::table::Table, carried: &mut Carried) -> Result<wordcraft_doc::table::Table, DocxError> {
    Ok(wordcraft_doc::table::Table {
        props: convert(source.props)?,
        grid: source.grid,
        rows: source.rows.into_iter().map(|r| row_value_from_shared(r, carried)).collect::<Result<_, _>>()?,
        controls: convert(source.controls)?,
    })
}

fn row_value_from_shared(source: craft_wordmodel::table::Row, carried: &mut Carried) -> Result<wordcraft_doc::table::Row, DocxError> {
    Ok(wordcraft_doc::table::Row {
        props: convert(source.props)?,
        cells: source.cells.into_iter().map(|c| cell_value_from_shared(c, carried)).collect::<Result<_, _>>()?,
        controls: convert(source.controls)?,
    })
}

fn cell_value_from_shared(source: craft_wordmodel::table::Cell, carried: &mut Carried) -> Result<wordcraft_doc::table::Cell, DocxError> {
    Ok(wordcraft_doc::table::Cell {
        props: convert(source.props)?,
        blocks: blocks_from_shared(source.blocks, carried)?,
        controls: convert(source.controls)?,
    })
}

fn part_value_from_shared(source: craft_wordmodel::Part, carried: &mut Carried) -> Result<wordcraft_doc::Part, DocxError> {
    Ok(wordcraft_doc::Part { kind: convert(source.kind)?, blocks: blocks_from_shared(source.blocks, carried)?, body: convert(source.body)? })
}

fn glossary_value_from_shared(source: craft_wordmodel::BuildingBlock, carried: &mut Carried) -> Result<wordcraft_doc::BuildingBlock, DocxError> {
    Ok(wordcraft_doc::BuildingBlock {
        name: source.name,
        gallery: source.gallery,
        category: source.category,
        description: source.description,
        guid: source.guid,
        style: source.style,
        types: source.types,
        behaviors: source.behaviors,
        blocks: blocks_from_shared(source.blocks, carried)?,
    })
}

fn note_separators_from_shared(source: craft_wordmodel::NoteSeparators, carried: &mut Carried) -> Result<wordcraft_doc::NoteSeparators, DocxError> {
    let craft_wordmodel::NoteSeparators { separator, continuation_separator, continuation_notice } = source;
    let mut blocks = |b: Option<craft_wordmodel::Blocks>| b.map(|b| blocks_from_shared(b, carried)).transpose();
    Ok(wordcraft_doc::NoteSeparators {
        separator: blocks(separator)?,
        continuation_separator: blocks(continuation_separator)?,
        continuation_notice: blocks(continuation_notice)?,
    })
}

fn missing_pictures_from_shared(source: craft_wordmodel::MissingPictures) -> Result<wordcraft_doc::MissingPictures, DocxError> {
    let mut target = wordcraft_doc::MissingPictures::default();
    target.truncated = source.truncated;
    target.total = source.total;
    target.main = source.main;
    target.part_names = source.part_names;
    target.media_parts = source.media_parts;
    for item in source.list {
        target.list.push(convert(item)?);
    }
    Ok(target)
}

/// Converts the shared reader's model without copying the full document or its embedded media.
pub fn from_shared_model(source: craft_wordmodel::Document) -> Result<wordcraft_doc::Document, DocxError> {
    from_shared(source, Carried { graphics: HashMap::new(), looks: Vec::new(), joined: false })
}

/// [`from_shared_model`] of a package whose pictures carry the numbers of these looks
/// ([`crate::looks`]), and whose drop caps are frames ([`crate::drop_caps`]).
pub(crate) fn from_shared_marked(source: craft_wordmodel::Document, looks: Vec<Arc<PictureLook>>) -> Result<wordcraft_doc::Document, DocxError> {
    let mut document = from_shared(source, Carried { graphics: HashMap::new(), looks, joined: true })?;
    document.join_drop_caps();
    Ok(document)
}

fn from_shared(mut source: craft_wordmodel::Document, mut carried: Carried) -> Result<wordcraft_doc::Document, DocxError> {
    let mut fit_state = None;
    let fit_key = source.passthrough.keys().find(|k| k.eq_ignore_ascii_case(crate::fit::PART)).cloned();
    if let Some(key) = fit_key
        && let Some(xml_bytes) = source.passthrough.get(&key)
        && let Some(state) = crate::fit::read_from_bytes(xml_bytes)
    {
        fit_state = Some(state);
        source.passthrough.remove(&key);
    }

    let craft_wordmodel::Document {
        body,
        last_section,
        parts,
        styles,
        numbering,
        comments,
        revisions,
        settings,
        core,
        sources,
        custom_props,
        footnote_separators,
        endnote_separators,
        media,
        passthrough,
        glossary,
        missing_pictures,
        ..
    } = source;

    let mut document = wordcraft_doc::Document::new();
    document.body = blocks_from_shared(body, &mut carried)?;
    document.last_section = convert(last_section)?;
    document.parts = parts.into_iter().map(|(id, part)| Ok((id, part_value_from_shared(part, &mut carried)?))).collect::<Result<_, DocxError>>()?;
    document.styles = Arc::new(styles_from_shared((*styles).clone())?);
    document.numbering = Arc::new(convert((*numbering).clone())?);
    document.comments = convert(comments)?;
    document.revisions = convert(revisions)?;
    // Shared settings omit the field when unset; app snapshots missing it default to the current mode.
    let compat_mode = settings.compat_mode;
    document.settings = convert(settings)?;
    document.settings.compat_mode = compat_mode;
    document.core = convert(core)?;
    document.sources = convert(sources)?;
    document.custom_props = convert(custom_props)?;
    document.footnote_separators = note_separators_from_shared(footnote_separators, &mut carried)?;
    document.endnote_separators = note_separators_from_shared(endnote_separators, &mut carried)?;
    document.media = media;
    document.passthrough = passthrough;
    document.glossary = glossary.into_iter().map(|g| glossary_value_from_shared(g, &mut carried)).collect::<Result<_, _>>()?;
    document.missing_pictures = missing_pictures_from_shared(missing_pictures)?;
    document.fit_state = fit_state;
    Ok(document)
}

// ---------------------------------------------------------------------------
// To Shared Model (from WordCraft Document)
// ---------------------------------------------------------------------------

/// The number that a picture with this look gets; `None` when there are no more.
pub(crate) type Number<'a> = &'a dyn Fn(Arc<PictureLook>) -> Option<u32>;

/// The two paragraphs that one with a drop cap is in a package: its letters, and the text behind them.
pub(crate) type Split<'a> = &'a dyn Fn(&wordcraft_doc::Paragraph) -> Option<(wordcraft_doc::Paragraph, wordcraft_doc::Paragraph)>;

/// How what the shared model has no place for goes into it.
#[derive(Clone, Copy)]
enum Marks<'a> {
    /// Preset shapes as the freeforms they are drawn as, and pictures without their looks: for the
    /// formats that know neither.
    Plain,
    /// Preset shapes as freeforms that stand for them, which [`crate::presets`] makes presets again
    /// in the package written from the model, pictures with the numbers of their looks, which
    /// [`crate::looks`] puts back in it, and the letters of drop caps in frames that carry the sign of
    /// one, which [`crate::drop_caps`] makes drop caps again.
    Marked(Number<'a>, Split<'a>),
}

fn blocks_to_shared(source: &wordcraft_doc::Blocks, marks: Marks) -> Result<craft_wordmodel::Blocks, DocxError> {
    let mut out = craft_wordmodel::Blocks::with_capacity(source.len());
    for block in source {
        let two = match marks {
            Marks::Marked(_, split) => block.as_para().and_then(split),
            Marks::Plain => None,
        };
        match two {
            Some((letters, text)) => {
                for paragraph in [&letters, &text] {
                    out.push(Arc::new(craft_wordmodel::Block::Para(paragraph_value_to_shared(paragraph, marks)?)));
                }
            }
            None => out.push(Arc::new(block_value_to_shared(block, marks)?)),
        }
    }
    Ok(out)
}

fn block_value_to_shared(source: &wordcraft_doc::Block, marks: Marks) -> Result<craft_wordmodel::Block, DocxError> {
    match source {
        wordcraft_doc::Block::Para(paragraph) => paragraph_value_to_shared(paragraph, marks).map(craft_wordmodel::Block::Para),
        wordcraft_doc::Block::Table(table) => table_value_to_shared(table, marks).map(craft_wordmodel::Block::Table),
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn sanitize_para_props(mut props: wordcraft_doc::ParaProps) -> wordcraft_doc::ParaProps {
    if let Some(ls) = &mut props.line_spacing {
        match ls {
            wordcraft_doc::props::LineSpacing::Multiple(v) => *v = finite(*v),
            wordcraft_doc::props::LineSpacing::Exactly(v) => *v = finite(*v),
            wordcraft_doc::props::LineSpacing::AtLeast(v) => *v = finite(*v),
        }
    }
    for field in [&mut props.indent_left, &mut props.indent_right, &mut props.indent_first, &mut props.space_before, &mut props.space_after] {
        if let Some(v) = field
            && !v.is_finite()
        {
            *v = 0.0;
        }
    }
    props
}

fn sanitize_char_props(mut props: wordcraft_doc::CharProps) -> wordcraft_doc::CharProps {
    for field in [&mut props.size, &mut props.spacing] {
        if let Some(v) = field
            && !v.is_finite()
        {
            *v = 0.0;
        }
    }
    props
}

fn paragraph_value_to_shared(source: &wordcraft_doc::para::Paragraph, marks: Marks) -> Result<craft_wordmodel::para::Paragraph, DocxError> {
    let mut paragraph = craft_wordmodel::para::Paragraph::new();
    paragraph.text = source.text.clone();
    paragraph.runs = source
        .runs
        .iter()
        .map(|run| Ok(craft_wordmodel::para::Run { len: run.len, props: convert(sanitize_char_props(run.props.clone()))? }))
        .collect::<Result<_, DocxError>>()?;
    let mut props = sanitize_para_props(source.props.clone());
    if let (Some(frame), Marks::Marked(..)) = (&mut props.frame, marks) {
        crate::drop_caps::to_shared(frame);
    }
    paragraph.props = convert(props)?;
    paragraph.mark = convert(sanitize_char_props(source.mark.clone()))?;
    paragraph.objects = source.objects.iter().map(|o| object_value_to_shared(o, marks)).collect::<Result<_, _>>()?;
    paragraph.section = source.section.as_ref().map(|section| convert_ref(section.as_ref()).map(Box::new)).transpose()?;
    Ok(paragraph)
}

fn object_value_to_shared(source: &wordcraft_doc::para::InlineObject, marks: Marks) -> Result<craft_wordmodel::para::InlineObject, DocxError> {
    use craft_wordmodel::para::InlineObject as Target;
    use wordcraft_doc::para::InlineObject as Source;

    match source {
        Source::Image { media, w, h, alt, float, crop, fx, ole } => {
            let mut float = float.clone();
            let look = float.look.take();
            let mut fx: craft_wordmodel::picfx::PicFx = convert_ref(fx)?;
            if let (Some(look), Marks::Marked(number, _)) = (look, marks) {
                fx.soft_edge_emu = number(look);
            }
            Ok(Target::Image {
                media: media.clone(),
                w: finite(*w),
                h: finite(*h),
                alt: alt.clone(),
                float: convert(float)?,
                crop: [finite(crop[0]), finite(crop[1]), finite(crop[2]), finite(crop[3])],
                fx,
                ole: ole.as_ref().map(|o| convert_ref(o.as_ref()).map(Arc::new)).transpose()?,
            })
        }
        Source::Group { w, h, float, ch_w, ch_h, children, canvas } => Ok(Target::Group {
            w: *w,
            h: *h,
            float: convert_ref(float)?,
            ch_w: *ch_w,
            ch_h: *ch_h,
            children: children.iter().map(|c| group_child_value_to_shared(c, marks)).collect::<Result<_, _>>()?,
            canvas: canvas.as_ref().map(convert_ref).transpose()?,
        }),
        Source::Shape { kind: wordcraft_doc::para::ShapeKind::Freeform, w, h, freeform, extra, .. }
            if matches!(marks, Marks::Marked(..)) && extra.preset.is_some() =>
        {
            let alpha = freeform.as_ref().map_or(1.0, |f| f.alpha);
            let named = extra.preset.as_deref().and_then(|p| crate::presets::stand_in(p, *w, *h, alpha));
            let mut shape = source.clone();
            if let (Source::Shape { freeform, .. }, Some(named)) = (&mut shape, named) {
                *freeform = Some(Arc::new(named));
            }
            convert(shape)
        }
        other => convert_ref(other),
    }
}

fn group_child_value_to_shared(source: &wordcraft_doc::para::GroupChild, marks: Marks) -> Result<craft_wordmodel::para::GroupChild, DocxError> {
    Ok(craft_wordmodel::para::GroupChild { link: None, x: source.x, y: source.y, obj: object_value_to_shared(&source.obj, marks)? })
}

fn table_value_to_shared(source: &wordcraft_doc::table::Table, marks: Marks) -> Result<craft_wordmodel::table::Table, DocxError> {
    Ok(craft_wordmodel::table::Table {
        props: convert_ref(&source.props)?,
        grid: source.grid.clone(),
        rows: source.rows.iter().map(|r| row_value_to_shared(r, marks)).collect::<Result<_, _>>()?,
        controls: convert_ref(&source.controls)?,
    })
}

fn row_value_to_shared(source: &wordcraft_doc::table::Row, marks: Marks) -> Result<craft_wordmodel::table::Row, DocxError> {
    Ok(craft_wordmodel::table::Row {
        props: convert_ref(&source.props)?,
        cells: source.cells.iter().map(|c| cell_value_to_shared(c, marks)).collect::<Result<_, _>>()?,
        controls: convert_ref(&source.controls)?,
    })
}

fn cell_value_to_shared(source: &wordcraft_doc::table::Cell, marks: Marks) -> Result<craft_wordmodel::table::Cell, DocxError> {
    Ok(craft_wordmodel::table::Cell {
        props: convert_ref(&source.props)?,
        blocks: blocks_to_shared(&source.blocks, marks)?,
        controls: convert_ref(&source.controls)?,
    })
}

fn part_value_to_shared(source: &wordcraft_doc::Part, marks: Marks) -> Result<craft_wordmodel::Part, DocxError> {
    Ok(craft_wordmodel::Part { kind: convert_ref(&source.kind)?, blocks: blocks_to_shared(&source.blocks, marks)?, body: convert_ref(&source.body)? })
}

fn glossary_value_to_shared(source: &wordcraft_doc::BuildingBlock, marks: Marks) -> Result<craft_wordmodel::BuildingBlock, DocxError> {
    Ok(craft_wordmodel::BuildingBlock {
        name: source.name.clone(),
        gallery: source.gallery.clone(),
        category: source.category.clone(),
        description: source.description.clone(),
        guid: source.guid.clone(),
        style: source.style.clone(),
        types: source.types.clone(),
        behaviors: source.behaviors.clone(),
        blocks: blocks_to_shared(&source.blocks, marks)?,
    })
}

fn missing_pictures_to_shared(source: &wordcraft_doc::MissingPictures) -> Result<craft_wordmodel::MissingPictures, DocxError> {
    let mut target = craft_wordmodel::MissingPictures::default();
    target.truncated = source.truncated;
    target.total = source.total;
    target.main = source.main.clone();
    target.part_names = source.part_names.clone();
    target.media_parts = source.media_parts.clone();
    for item in &source.list {
        target.list.push(convert_ref(item)?);
    }
    Ok(target)
}

fn note_separators_to_shared(source: &wordcraft_doc::NoteSeparators, marks: Marks) -> Result<craft_wordmodel::NoteSeparators, DocxError> {
    let blocks = |b: &Option<wordcraft_doc::Blocks>| b.as_ref().map(|b| blocks_to_shared(b, marks)).transpose();
    Ok(craft_wordmodel::NoteSeparators {
        separator: blocks(&source.separator)?,
        continuation_separator: blocks(&source.continuation_separator)?,
        continuation_notice: blocks(&source.continuation_notice)?,
    })
}

/// Converts a WordCraft document to the shared model for serialization.
pub fn to_shared_model(source: &wordcraft_doc::Document) -> Result<craft_wordmodel::Document, DocxError> {
    to_shared(source, Marks::Plain)
}

/// Converts a WordCraft document to the shared model for a package whose preset shapes and picture
/// looks are put back afterwards ([`crate::presets::restore_package`],
/// [`crate::looks::restore_package`]); `number` keeps each look. The letters of its drop caps are paragraphs of their own
/// ([`crate::drop_caps`]).
pub(crate) fn to_shared_marked(source: &wordcraft_doc::Document, number: Number) -> Result<craft_wordmodel::Document, DocxError> {
    // (Looking up the style of each paragraph is only for documents that have one with a drop cap.)
    let has = |props: &wordcraft_doc::ParaProps| props.drop_cap.is_some_and(|lines| lines > 0);
    let styled = has(&source.styles.default_para) || source.styles.styles.iter().any(|style| has(&style.para));
    let split = |p: &wordcraft_doc::Paragraph| if styled || has(&p.props) { source.split_drop_cap(p) } else { None };
    to_shared(source, Marks::Marked(number, &split))
}

fn to_shared(source: &wordcraft_doc::Document, marks: Marks) -> Result<craft_wordmodel::Document, DocxError> {
    let mut document = craft_wordmodel::Document::new();
    document.body = blocks_to_shared(&source.body, marks)?;
    document.last_section = convert_ref(&source.last_section)?;
    document.parts = source.parts.iter().map(|(&id, part)| Ok((id, part_value_to_shared(part, marks)?))).collect::<Result<_, DocxError>>()?;
    document.styles = Arc::new(styles_to_shared(source.styles.as_ref(), marks)?);
    document.numbering = Arc::new(convert_ref(source.numbering.as_ref())?);
    document.comments = convert_ref(&source.comments)?;
    document.revisions = convert_ref(&source.revisions)?;
    document.settings = convert_ref(&source.settings)?;
    document.core = convert_ref(&source.core)?;
    document.sources = convert_ref(&source.sources)?;
    document.custom_props = convert_ref(&source.custom_props)?;
    document.footnote_separators = note_separators_to_shared(&source.footnote_separators, marks)?;
    document.endnote_separators = note_separators_to_shared(&source.endnote_separators, marks)?;
    document.media = source.media.clone();
    document.passthrough = source.passthrough.clone();
    document.glossary = source.glossary.iter().map(|g| glossary_value_to_shared(g, marks)).collect::<Result<_, _>>()?;
    document.missing_pictures = missing_pictures_to_shared(&source.missing_pictures)?;

    // Handle fit_state preservation through custom XML passthrough
    if let Some(fit) = &source.fit_state {
        keep_store(&mut document, crate::fit::PART, crate::fit::write(fit)?);
    }

    Ok(document)
}

/// Adds one of our own custom XML stores to the package: its bytes as a passthrough part, and the
/// relationship that reaches it from the package and the main document, so the reader finds it.
fn keep_store(document: &mut craft_wordmodel::Document, part: &str, xml: Vec<u8>) {
    const CUSTOM_XML_ROOTS: &str = "wordcraft:customXml.roots";
    const EMBEDDED_PARTS: &str = "wordcraft:embedded.parts";
    document.passthrough.insert(part.into(), Arc::new(xml));
    push_line(document, EMBEDDED_PARTS, &format!("P\t{part}\tapplication/xml\n"), part);
    push_line(
        document,
        CUSTOM_XML_ROOTS,
        &format!("D\thttp://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml\t{part}\n"),
        part,
    );
}

/// Appends `line` to the passthrough manifest `key` unless it already names `part`.
fn push_line(document: &mut craft_wordmodel::Document, key: &str, line: &str, part: &str) {
    let text = match document.passthrough.get(key) {
        Some(existing) => {
            let mut text = String::from_utf8_lossy(existing).to_string();
            if !text.contains(part) {
                text.push_str(line);
            }
            text
        }
        None => line.to_string(),
    };
    document.passthrough.insert(key.into(), Arc::new(text.into_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(objects: Vec<craft_wordmodel::para::InlineObject>) -> craft_wordmodel::Document {
        let mut source = craft_wordmodel::Document::new();
        let mut para = craft_wordmodel::para::Paragraph::new();
        para.objects = objects;
        source.body = vec![Arc::new(craft_wordmodel::Block::Para(para))];
        source
    }

    fn objects(doc: &wordcraft_doc::Document) -> Vec<wordcraft_doc::para::InlineObject> {
        doc.body.first().and_then(|b| b.as_para()).map(|p| p.objects.clone()).unwrap_or_default()
    }

    fn chart_object(spec: craft_wordmodel::chart::ChartSpec) -> craft_wordmodel::para::InlineObject {
        let graphic = craft_wordmodel::graphic::Graphic { chart: Some(Arc::new(spec)), ..Default::default() };
        craft_wordmodel::para::InlineObject::Graphic { w: 100.0, h: 60.0, alt: String::new(), float: Default::default(), graphic: Arc::new(graphic) }
    }

    fn charts(doc: &wordcraft_doc::Document) -> Vec<Option<wordcraft_doc::chart::ChartSpec>> {
        objects(doc)
            .iter()
            .filter_map(|o| match o {
                wordcraft_doc::para::InlineObject::Graphic { graphic, .. } => Some(graphic.chart.as_deref().cloned()),
                _ => None,
            })
            .collect()
    }

    /// A picture frame shape opens as a frame and keeps its own border width.
    #[test]
    fn a_frame_shape_keeps_its_kind_and_border_width() {
        let shape = |kind| craft_wordmodel::para::InlineObject::Shape {
            kind,
            w: 40.0,
            h: 30.0,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float: Default::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: craft_wordmodel::connector::ShapeExtra { corner: Some(2604), ..Default::default() },
        };
        let doc = from_shared_model(doc_with(vec![shape(craft_wordmodel::para::ShapeKind::Frame)])).expect("from_shared_model");
        let found = objects(&doc);
        let [wordcraft_doc::para::InlineObject::Shape { kind, w, extra, .. }] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!((*kind, *w, extra.corner), (wordcraft_doc::para::ShapeKind::Frame, 40.0, Some(2604)));
    }

    /// A chart's series formatting and axis settings survive the trip through this model, so
    /// saving writes the chart part the reader read.
    #[test]
    fn chart_formatting_survives_the_bridge() {
        use craft_wordmodel::chart::{ChartSpec, ChartType};
        let mut formatted = ChartSpec::sample(ChartType::Line);
        formatted.series[0].fill = Some(craft_wordmodel::props::Rgb(0x12, 0x34, 0x56));
        formatted.series[0].line_w = Some(2.5);
        formatted.series[1].smooth = true;
        formatted.series[1].markers = Some(true);
        formatted.series[2].labels = Some(true);
        formatted.series[2].fmt = Some("0.0".into());
        formatted.val_axis.title = Some("Sales".into());
        formatted.val_axis.min = Some(0.0);
        formatted.cat_axis.gridlines = true;
        let mut scatter_lines = ChartSpec::sample(ChartType::Scatter);
        scatter_lines.series[0].no_line = false;
        let all = [formatted, ChartSpec::sample(ChartType::Scatter), ChartSpec::sample(ChartType::Pie), scatter_lines];
        let doc = from_shared_model(doc_with(all.iter().cloned().map(chart_object).collect())).expect("from_shared_model");
        assert!(charts(&doc).iter().all(Option::is_some));
        let back = to_shared_model(&doc).expect("to_shared_model");
        let back: Vec<ChartSpec> = back
            .body
            .first()
            .and_then(|b| b.as_para())
            .map(|p| {
                p.objects
                    .iter()
                    .filter_map(|o| match o {
                        craft_wordmodel::para::InlineObject::Graphic { graphic, .. } => graphic.chart.as_deref().cloned(),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(back, all);
    }

    /// A scatter chart this model makes is written as markers without lines, the same part the
    /// shared model writes for its own new scatter chart.
    #[test]
    fn a_new_scatter_chart_is_written_without_lines() {
        let local = wordcraft_doc::chart::ChartSpec::sample(wordcraft_doc::chart::ChartType::Scatter);
        assert!(!local.series.is_empty() && local.series.iter().all(|s| s.no_line));
        assert_eq!(
            crate::chart_xml(&local),
            craft_docx::chart_xml(&craft_wordmodel::chart::ChartSpec::sample(craft_wordmodel::chart::ChartType::Scatter)).into_bytes()
        );
        for kind in wordcraft_doc::chart::ChartType::ALL {
            let local = wordcraft_doc::chart::ChartSpec::sample(kind);
            let shared: craft_wordmodel::chart::ChartSpec = convert_ref(&local).expect("convert");
            assert_eq!(shared, craft_wordmodel::chart::ChartSpec::sample(shared.kind), "{kind:?}");
        }
    }

    #[test]
    fn bridges_nested_stories_and_moves_media_both_directions() {
        let mut source = craft_wordmodel::Document::new();
        let long_text = "x".repeat(1 << 16);
        let mut body_para = craft_wordmodel::para::Paragraph::with_text(&long_text, Default::default());
        body_para.objects.push(craft_wordmodel::para::InlineObject::Group {
            w: 32.0,
            h: 24.0,
            float: Default::default(),
            ch_w: 64.0,
            ch_h: 48.0,
            children: vec![craft_wordmodel::para::GroupChild {
                link: None,
                x: 4.0,
                y: 6.0,
                obj: craft_wordmodel::para::InlineObject::Field {
                    instr: "PAGE".into(),
                    result: "7".into(),
                    locked: true,
                    dirty: false,
                    code: false,
                    form: String::new(),
                },
            }],
            canvas: None,
        });
        let cell = craft_wordmodel::table::Cell::with_text("nested cell");
        let table = craft_wordmodel::table::Table {
            rows: vec![craft_wordmodel::table::Row { cells: vec![cell], ..Default::default() }],
            ..Default::default()
        };
        source.body = vec![Arc::new(craft_wordmodel::Block::Para(body_para)), Arc::new(craft_wordmodel::Block::Table(table))];
        source.parts.insert(
            12,
            craft_wordmodel::Part {
                kind: craft_wordmodel::PartKind::TextBox,
                blocks: vec![craft_wordmodel::para_block(craft_wordmodel::para::Paragraph::with_text("part story", Default::default()))],
                ..Default::default()
            },
        );
        source.settings.compat_mode = Some(11);
        let image = Arc::new(vec![0x5a; 1 << 16]);
        source.media.insert("image1.png".into(), image.clone());

        let doc = from_shared_model(source).expect("from_shared_model");
        assert_eq!(doc.body.len(), 2);
        assert_eq!(doc.body[0].as_para().map(|p| p.text.as_str()), Some(long_text.as_str()));
        assert!(Arc::ptr_eq(doc.media.get("image1.png").expect("media"), &image));

        let back = to_shared_model(&doc).expect("to_shared_model");
        assert_eq!(back.body.len(), 2);
        assert_eq!(back.body[0].as_para().map(|p| p.text.as_str()), Some(long_text.as_str()));
        assert!(Arc::ptr_eq(back.media.get("image1.png").expect("media"), &image));
    }
}
