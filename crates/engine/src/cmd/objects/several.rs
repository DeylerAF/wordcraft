//! Several pictures and shapes picked at once (`select.addObject`): moved together, lined up,
//! copied, cut and deleted.

use wordcraft_doc::edit::Fragment;
use wordcraft_doc::para::Anchor;
use wordcraft_doc::{Block, CharProps, Paragraph};
use wordcraft_geom::Rect;

use super::arrange::{MAX_OFFSET, unalign};
use super::select::{edit_float, picked_objects, select_object, selected_or_text_box};
use super::{CmdError, CmdResult, InlineObject, Pos, Session, Value, json, p, sel_result};

/// The picked objects that have a place of their own on a page, or the text box with the caret.
fn movable(s: &Session) -> Vec<Pos> {
    let mut picks = picked_objects(s);
    if picks.is_empty() {
        picks.extend(selected_or_text_box(s).map(|(pos, _)| pos));
    }
    picks.retain(|pos| object(s, pos).is_some_and(InlineObject::is_floating));
    picks
}

fn object<'a>(s: &'a Session, pos: &Pos) -> Option<&'a InlineObject> {
    s.doc.para_at(pos)?.object_at(pos.off)
}

/// `arrange.nudge`: the picked objects, or the text box with the caret, moved by the same
/// distance.
pub(super) fn nudge(s: &mut Session, v: &Value) -> CmdResult {
    let d = |k| p::f32(v, k).unwrap_or(0.0).clamp(-MAX_OFFSET, MAX_OFFSET);
    let by = (d("dx"), d("dy"));
    if let Some(r) = crate::cmd::canvas::member_nudge(s, by.0, by.1) {
        return r;
    }
    let picks = movable(s);
    if picks.is_empty() {
        return Err(CmdError::Disabled("select a floating picture or shape first".into()));
    }
    for pos in &picks {
        shift(s, pos, by)?;
    }
    let first = picks.first().and_then(|pos| object(s, pos));
    Ok(json!({"object": serde_json::to_value(first).unwrap_or(Value::Null), "count": picks.len()}))
}

fn shift(s: &mut Session, pos: &Pos, (dx, dy): (f32, f32)) -> Result<(), CmdError> {
    unalign(s, pos)?;
    edit_float(s, pos, |f| {
        f.x = (f.x + dx).clamp(-MAX_OFFSET, MAX_OFFSET);
        f.y = (f.y + dy).clamp(-MAX_OFFSET, MAX_OFFSET);
    })?;
    Ok(())
}

/// Guard returning `None` when there are two or more picked objects to line up.
pub(super) fn has_several(s: &Session) -> Option<&'static str> {
    (movable(s).len() < 2).then_some("select two or more floating pictures or shapes first")
}

/// `arrange.alignSelected`: the picked objects of a page lined up by one of their sides or by
/// their middles, or spread between the two at the ends with the same gap between each and the
/// next.
pub(super) fn align_selected(s: &mut Session, v: &Value) -> CmdResult {
    let value = p::str(v, "value").unwrap_or("left").to_string();
    let layout = s.layout();
    let mut found: Vec<(Pos, Rect)> = Vec::new();
    let mut page = None;
    for pos in movable(s) {
        let Some(hit) = layout.object(&pos, s.page_hint) else { continue };
        if *page.get_or_insert(hit.page) == hit.page {
            found.push((pos, hit.bounds()));
        }
    }
    if found.len() < 2 {
        return Err(CmdError::Disabled("select two or more objects of the same page first".into()));
    }
    let across: Vec<(f32, f32)> = found.iter().map(|(_, r)| (r.x, r.w)).collect();
    let down: Vec<(f32, f32)> = found.iter().map(|(_, r)| (r.y, r.h)).collect();
    let still = vec![0.0; found.len()];
    let (dx, dy) = match value.as_str() {
        "left" => (lined_up(&across, 0.0), still),
        "center" => (lined_up(&across, 0.5), still),
        "right" => (lined_up(&across, 1.0), still),
        "top" => (still, lined_up(&down, 0.0)),
        "middle" => (still, lined_up(&down, 0.5)),
        "bottom" => (still, lined_up(&down, 1.0)),
        "horizontally" => (spread(&across), still),
        "vertically" => (still, spread(&down)),
        _ => return Err(CmdError::Params("`value`: left, center, right, top, middle, bottom, horizontally or vertically".into())),
    };
    for ((pos, _), by) in found.iter().zip(dx.into_iter().zip(dy)) {
        if by != (0.0, 0.0) {
            shift(s, pos, by)?;
        }
    }
    Ok(json!({"count": found.len()}))
}

/// How far each of these (its start and its length) goes for the place `share` of the way along
/// it to be the one of all of them together.
fn lined_up(items: &[(f32, f32)], share: f32) -> Vec<f32> {
    let start = items.iter().map(|i| i.0).fold(f32::MAX, f32::min);
    let end = items.iter().map(|i| i.0 + i.1).fold(f32::MIN, f32::max);
    let line = start + (end - start) * share;
    items.iter().map(|(at, long)| line - (at + long * share)).collect()
}

/// How far each of these goes for the gaps between them to be the same, the first and the last
/// one staying where they are.
fn spread(items: &[(f32, f32)]) -> Vec<f32> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    let middle = |i: usize| items.get(i).map_or(0.0, |(at, long)| at + long / 2.0);
    order.sort_by(|a, b| middle(*a).total_cmp(&middle(*b)));
    let item = |i: Option<&usize>| i.and_then(|i| items.get(*i)).copied().unwrap_or_default();
    let (first, last) = (item(order.first()), item(order.last()));
    let filled: f32 = items.iter().map(|i| i.1).sum();
    let gap = (last.0 + last.1 - first.0 - filled) / (items.len().max(2) - 1) as f32;
    let (mut at, mut by) = (first.0, vec![0.0; items.len()]);
    for i in order {
        let (from, long) = item(Some(&i));
        if let Some(by) = by.get_mut(i) {
            *by = at - from;
        }
        at += long + gap;
    }
    by
}

/// Copy, Cut, Delete and Backspace with several objects picked act on all of them. `None`:
/// another command, or no more than one object picked.
pub(crate) fn picked_command(s: &mut Session, id: &str) -> Option<CmdResult> {
    let (copies, deletes) = match id {
        "edit.copy" => (true, false),
        "edit.cut" => (true, true),
        "text.delete" | "text.backspace" | "text.deleteWordBack" | "text.deleteWordForward" => (false, true),
        _ => return None,
    };
    if s.also_selected.is_empty() {
        return None;
    }
    let mut picks = picked_objects(s);
    if picks.len() < 2 {
        return None;
    }
    picks.sort();
    let copied = copies.then(|| copy(s, &picks));
    if !deletes || matches!(copied, Some(Err(_))) {
        return copied;
    }
    let deleted = delete(s, &picks);
    Some(match (copied, deleted) {
        (Some(copied), Ok(_)) => copied,
        (_, deleted) => deleted,
    })
}

/// The picked objects in one paragraph on the clipboard, as far from each other as they are on
/// their page.
fn copy(s: &mut Session, picks: &[Pos]) -> CmdResult {
    let layout = s.layout();
    let (mut parts, mut media) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    let mut line = Paragraph::with_text("", CharProps::default());
    let mut from = None;
    for pos in picks {
        let mut piece = s.doc.copy_range(pos, &Pos { off: pos.off + wordcraft_doc::para::OBJ.len_utf8(), ..pos.clone() });
        parts.append(&mut piece.parts);
        media.append(&mut piece.media);
        let Some(mut object) = object(s, pos).cloned() else { continue };
        // What is counted from a paragraph or a column is counted from those of the first one.
        if let Some(hit) = layout.object(pos, s.page_hint) {
            let (page, origin) = *from.get_or_insert((hit.page, hit.origin));
            if let Some(f) = object.float_mut().filter(|_| hit.page == page) {
                if matches!(f.v_rel, Anchor::Paragraph | Anchor::Line) && f.v_align.is_none() {
                    f.y += hit.origin.y - origin.y;
                }
                if matches!(f.h_rel, Anchor::Column | Anchor::Character) && f.h_align.is_none() {
                    f.x += hit.origin.x - origin.x;
                }
            }
        }
        line.insert_object(line.len(), object, &CharProps::default())?;
    }
    // The boxes they link to are marked, so a cut box pasted back keeps its link (#10051).
    let f = s.doc.with_link_marks(Fragment::new(vec![Block::Para(line)], parts, media));
    let text = f.clipboard_text();
    let r = crate::cmd::edit::copy_result(s, f, text)?;
    if let Some(f) = &s.clipboard {
        s.clip_history.push(f, &s.clipboard_text);
    }
    Ok(r)
}

fn delete(s: &mut Session, picks: &[Pos]) -> CmdResult {
    for pos in picks.iter().rev() {
        select_object(s, pos);
        crate::cmd::delete_selection(s)?;
    }
    s.also_selected.clear();
    crate::cmd::controls::restore_placeholder(s)?;
    sel_result(s)
}

#[cfg(test)]
mod tests;
