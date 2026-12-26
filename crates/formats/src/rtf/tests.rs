//! The tests that the shared reader and writer have and that hold here, through the shared types,
//! and those of what this reader and this writer do besides.

use std::sync::Arc;

use craft_flow::{self as model, FBlock, Flow, Fmt, Inline, Kind, Meta, Para, RevMark};
use craft_wordmodel::{Align, Block, Blocks, Document, InlineObject, Rgb};

mod drop_caps;
mod fields;
mod ours;
mod shapes;
mod text;

fn import(bytes: &[u8]) -> Result<Document, String> {
    crate::to_shared(&super::import(bytes)?)
}

fn parse(bytes: &[u8]) -> Result<Flow, String> {
    super::parse(bytes)
}

fn export(doc: &Document) -> String {
    super::export(&crate::from_shared(doc.clone()).unwrap()).unwrap()
}
