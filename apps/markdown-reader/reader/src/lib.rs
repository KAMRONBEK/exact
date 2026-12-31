//! Markdown Reader without its window: a document as flat rows for a virtualized list, the
//! places its links lead to, and the Markdown files under a folder.

#![forbid(unsafe_code)]

mod document;
mod files;
mod highlight;
mod html;
mod links;

pub use document::{parse, Block, Cell, Document, Span};
pub use files::{is_markdown, is_shown, scan, Entry, Scan};
pub use links::{file_at, resolve, Target};
