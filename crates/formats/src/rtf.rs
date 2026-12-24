//! Rich Text Format (`.rtf`), read and written.
//!
//! The words are those of the specification, version 1.9.1, and of the files that Word and
//! LibreOffice write.

mod date;
mod esc;
mod names;
mod read;
#[cfg(test)]
mod tests;
mod write;

use wordcraft_doc::Document;

use crate::to_shared;

pub fn import(bytes: &[u8]) -> Result<Document, String> {
    crate::conversion_can_be_done()?;
    read::import(bytes)
}

/// The same for one that goes into another document, whose styles of the same names may look otherwise: the text says all of its look itself.
pub fn import_to_insert(bytes: &[u8]) -> Result<Document, String> {
    let mut doc = import(bytes)?;
    read::told::tell(&mut doc);
    Ok(doc)
}

pub fn parse(bytes: &[u8]) -> Result<crate::model::Flow, String> {
    let shared = to_shared(&import(bytes)?)?;
    Ok(craft_flow::from_doc(&shared))
}

pub fn export(doc: &Document) -> Result<String, String> {
    crate::conversion_can_be_done()?;
    Ok(write::export(doc))
}
