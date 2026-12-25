//! What the file of a diagram made here says of the shapes it is drawn as.
//!
//! The shared writer gives a diagram its nodes, its drawing and a short layout definition, and no
//! points that show the nodes. Word then lays the diagram out again, as another one, and there are
//! programs that don't open the document. [`write`] adds those points, and a layout that places the
//! shapes where they are drawn while the diagram has the nodes it has. [`read`] takes the points off
//! again, so that the shared reader knows the diagram for one that can be edited, and only from a
//! part that is exactly as [`write`] leaves it: any other one stays as it is.

use std::collections::{HashMap, HashSet};

use craft_xml::{El, Node};

use crate::vectors::{Package, relations, rels_of, resolved};

mod points;
use points::Parts;

const DIAGRAMS: &str = "word/diagrams/";

/// The package `bytes`, just written, with the points of each diagram made here.
pub(crate) fn write(bytes: Vec<u8>) -> Vec<u8> {
    changed(&bytes, |diagram| {
        let mut parts = diagram.parts.clone();
        amend(&mut parts.layout);
        let new = points::complete(&parts, diagram.size, &|_| None)?;
        Some(vec![new.data, new.layout, new.drawing])
    })
    .unwrap_or(bytes)
}

/// `bytes` with each diagram [`write`] gave its points as the shared writer left it. `None` when there is none.
pub(crate) fn read(bytes: &[u8]) -> Option<Vec<u8>> {
    changed(bytes, |diagram| {
        let plain = Parts { data: without_points(&diagram.parts.data)?, ..diagram.parts.clone() };
        let again = points::complete(&plain, diagram.size, &|_| None)?;
        (again == diagram.parts).then(|| vec![plain.data])
    })
}

/// A diagram of a document.
struct Diagram {
    /// The names of its parts, as `Parts` has them.
    names: [String; 3],
    parts: Parts,
    /// The size of its frame, in EMU.
    size: (f64, f64),
}

/// `bytes` with what `change` says for the parts of its diagrams, the first of them first.
fn changed(bytes: &[u8], change: impl Fn(&Diagram) -> Option<Vec<El>>) -> Option<Vec<u8>> {
    let mut package = Package::open(bytes)?;
    if !package.names.iter().any(|name| name.starts_with(DIAGRAMS)) {
        return None;
    }
    let mut changed = HashMap::new();
    for part in package.markup().into_iter().filter(|part| part.starts_with("word/") && !part.starts_with(DIAGRAMS)) {
        let Some(text) = package.text(&part).filter(|text| text.contains("<dgm:relIds ")) else { continue };
        let Some(rels) = rels_of(&part).and_then(|rels| package.text(&rels)) else { continue };
        let targets: HashMap<&str, String> = relations(&rels).filter_map(|r| Some((r.id, resolved(&part, r.target)?))).collect();
        let Ok(root) = craft_xml::parse(text.as_bytes()) else { continue };
        for frame in root.find_all("w:drawing").flat_map(El::elements) {
            let Some(diagram) = diagram(&mut package, frame, &targets) else { continue };
            if changed.contains_key(&diagram.names[0]) {
                continue;
            }
            for (name, new) in diagram.names.iter().zip(change(&diagram).unwrap_or_default()) {
                changed.insert(name.clone(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", new.to_xml()));
            }
        }
    }
    (!changed.is_empty()).then(|| package.with(changed, std::iter::empty(), &HashSet::new())).flatten()
}

/// The diagram in the frame `frame` of a part with the relations `targets`.
fn diagram(package: &mut Package, frame: &El, targets: &HashMap<&str, String>) -> Option<Diagram> {
    let ids = frame.path(&["a:graphic", "a:graphicData", "dgm:relIds"])?;
    let size = frame.child("wp:extent")?;
    let mut part = |id: &str| {
        let name = targets.get(id)?;
        Some((name.clone(), craft_xml::parse(package.text(name)?.as_bytes()).ok()?))
    };
    let (data_name, data) = part(ids.attr("r:dm")?)?;
    let (layout_name, layout) = part(ids.attr("r:lo")?)?;
    let (drawing_name, drawing) = part(data.find("dsp:dataModelExt")?.attr("relId")?)?;
    let size = (size.attr_f64("cx")?, size.attr_f64("cy")?);
    Some(Diagram { names: [data_name, layout_name, drawing_name], parts: Parts { data, layout, drawing }, size })
}

/// `data` without what [`points::complete`] adds to it. `None` when it has nothing of it, or something of another program.
fn without_points(data: &El) -> Option<El> {
    let document = data.child("dgm:ptLst")?.children("dgm:pt").find(|p| points::is(p, "type", "doc"))?.attr("modelId")?;
    let prefix = document.get(..document.len().checked_sub(13)?)?;
    let ours = |id: Option<&str>| {
        let number = id.and_then(|id| id.strip_prefix(prefix)).and_then(|id| usize::from_str_radix(id.trim_end_matches('}'), 16).ok());
        number.is_some_and(|n| n > points::FIRST)
    };
    let mut data = data.clone();
    let mut found = false;
    let is_one = |e: &El| matches!(e.attr("type"), Some("pres" | "presOf" | "presParOf"));
    for list in ["dgm:ptLst", "dgm:cxnLst"] {
        let list = data.child_mut(list)?;
        if list.elements().any(|e| is_one(e) && !ours(e.attr("modelId"))) {
            return None;
        }
        let before = list.children.len();
        list.children.retain(|n| !matches!(n, Node::El(e) if is_one(e)));
        found |= list.children.len() < before;
    }
    for p in data.child_mut("dgm:ptLst")?.elements_mut().filter_map(|p| p.child_mut("dgm:t")).flat_map(El::elements_mut) {
        p.children.retain(|n| !matches!(n, Node::El(e) if e.name == "a:pPr"));
        for run in p.elements_mut().filter_map(|r| r.child_mut("a:rPr")) {
            run.children.clear();
        }
    }
    found.then_some(data)
}

/// The shared writer separates the steps of a way to the points of a node by semicolons, and calls one by a name the
/// standard doesn't have: Word then takes the whole definition for damaged.
fn amend(layout: &mut El) {
    if layout.name == "dgm:presOf" && layout.attr("axis") == Some("desc;self") {
        layout.attrs = vec![("axis".into(), "desOrSelf".into()), ("ptType".into(), "node".into())];
    }
    layout.elements_mut().for_each(amend);
}

#[cfg(test)]
mod tests;
