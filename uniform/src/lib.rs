//! The uniform renderer (LLP 1172.023.007): the scene's display list as GPU frames that
//! give the same picture on every device.
//!
//! [`lower`] turns a display list into a [`Page`] in device pixels, on the CPU, so every
//! device is given the same numbers. [`Renderer`] keeps a page and turns it into `gpu/device`
//! frames.
#![forbid(unsafe_code)]
mod again;
mod atlas;
mod blur;
mod border;
mod bytes;
mod colours;
mod copy;
mod cover;
mod forced;
mod gradient;
mod letter;
mod lines;
mod links;
mod looks;
mod lower;
mod outline;
mod parts;
mod picture;
mod pose;
mod preview;
mod quick;
mod reader;
mod render;
mod rest;
mod rows;
mod rules;
mod run_boxes;
mod runs;
mod said;
mod shade;
mod shadow;
mod texts;
mod tiles;
mod vector;
mod wash;
mod whole;
mod workers;

pub use again::{Again, Stand, Stood, again};
pub use atlas::{Lettering, forget_letters};
pub use border::{Border, Covering, Part as BorderPart, Pattern};
pub use bytes::Bytes;
pub use colours::{Colours, Use, in_scene};
pub use copy::{COPY_WGSL, Copier, Pull};
pub use cover::uncover;
pub use exact_uniform_text::{Face, GlyphKey};
pub use gradient::{Gradient, Ramp};
pub use letter::{Letter, LetterKey};
pub use lines::Lines;
pub use links::{link_bytes, mark_links};
pub use looks::{Change, Live, Look, Other, State, To, hovered};
pub use lower::{
    Apart, Corners, Fade, Glyph, Group, Image, Item, Lack, Outlined, Page, Posed, Quad, Scheme,
    Shape, lower,
};
pub use outline::Outline;
pub use picture::{Enlarged, Picture, Pictures, RasterKey, before};
pub use pose::{POSE_WGSL, Pose, Poser};
pub use preview::Card;
pub use quick::{QuickMap, QuickSet};
pub use reader::{Drawn, Kept, Known, Reader, Sheet};
pub use render::{PAGE_WGSL, Renderer, vertex_layout};
pub use rest::{Manner, lower_rest};
pub use rows::{RowLine, outlined};
pub use runs::{Lettered, Letters};
pub use said::Said;
pub use shade::Shade;
pub use shadow::{Blurred, Shadow};
pub use texts::Texts;
pub use tiles::{Layer, LayerKey, Memory, Place, Plan, Port, SPARE, Shows, Tile, Tiles};
pub use vector::Vectors;
pub use wash::Wash;
pub use whole::{Spans, Whole};
pub use workers::{Encoded, Source, Workers};

#[cfg(test)]
mod tests;
