//! Draws a scene as the uniform renderer does (LLP 1172.023.007 D19) in a window of Windows: whole frames
//! with Direct3D 11, which have what the host draws itself too.
#![cfg(target_os = "windows")]
#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]

mod blur;
mod fonts;
mod host;
mod posed;
mod tree;
mod view;

pub use blur::Blur;
pub use exact_uniform::{
    Bytes, Colours, Drawn, Encoded, Known, LetterKey, Lines, Look, Other, Page, Picture, Pose,
    Reader, Scheme, Sheet, State, Use, Vectors, hovered,
};
pub use fonts::{Asked, Packed, Part as TextPart, finish_fonts, letter, shaper};
pub use view::{Part, Patch, Storey, Turned, Update, View};
