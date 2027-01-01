//! The picture that a node shows, and the colour of a symbol.
use super::{Picture, SYMBOL};
use exact_scene::Snapshot;
#[cfg(exact_canvas_images)]
use exact_scene::TextColour;
use std::collections::HashSet;

#[cfg(exact_canvas_images)]
pub(super) fn picture(s: &Snapshot, node: u32) -> Option<Picture> {
    let (row, source) = s.row::<exact_scene::ImageSource>(node)?;
    let style = s.row::<exact_scene::ImageStyle>(node).map(|(r, _)| *r);
    let style = style.unwrap_or_default();
    Some(Picture {
        kind: row.kind,
        source: source.clone(),
        fit: style.fit,
        tint: (style.tint != 0).then_some([style.light, style.dark]),
        stand_in: stand_in(s, node),
    })
}

#[cfg(not(exact_canvas_images))]
pub(super) fn picture(_: &Snapshot, _: u32) -> Option<Picture> {
    None
}

/// Whether the node is an image of this source.
pub fn shows(s: &Snapshot, node: u32, source: &str) -> bool {
    picture(s, node).is_some_and(|picture| picture.source == source)
}

/// The pictures that the images of a scene name, with those that stand in for them.
#[cfg(exact_canvas_images)]
pub fn sources(s: &Snapshot) -> HashSet<String> {
    let images = s.rows::<exact_scene::ImageSource>().keys();
    let pictures = images.filter_map(|node| picture(s, *node as u32));
    let named = pictures.flat_map(|picture| [Some(picture.source), picture.stand_in]);
    named.flatten().collect()
}

#[cfg(not(exact_canvas_images))]
pub fn sources(_: &Snapshot) -> HashSet<String> {
    HashSet::new()
}

/// Gives a symbol without a colour of its own that of a text in its place. Returns the colour's number if it
/// is one of the platform's.
#[cfg(exact_canvas_images)]
pub(super) fn ink_of(s: &Snapshot, node: u32, symbol: &mut Picture) -> u8 {
    let role = symbol_role(s, node, symbol.tint.is_some());
    let own = s.row::<TextColour>(node);
    let own = own.map(|(colour, _)| [colour.light, colour.dark]);
    symbol.tint = symbol
        .tint
        .or(own)
        .or((role != 0).then_some(Default::default()));
    role
}

#[cfg(not(exact_canvas_images))]
pub(super) fn ink_of(_: &Snapshot, _: u32, _: &mut Picture) -> u8 {
    0
}

#[cfg(all(
    exact_canvas_images,
    not(any(target_os = "ios", exact_no_scene_colours))
))]
fn symbol_role(s: &Snapshot, node: u32, tinted: bool) -> u8 {
    let style = s.row::<exact_scene::ImageStyle>(node);
    let own = style.map_or(0, |(style, _)| style.symbol_ink as u8);
    if own != 0 || tinted {
        return own;
    }
    let roles = s.row::<exact_scene::ColourRoles>(node);
    roles.map_or(0, |(roles, _)| roles.symbol_tint as u8)
}

// These hosts draw the symbols themselves.
#[cfg(all(exact_canvas_images, any(target_os = "ios", exact_no_scene_colours)))]
fn symbol_role(_: &Snapshot, _: u32, _: bool) -> u8 {
    0
}

/// Whether the node is an icon of a set, by its name.
pub fn is_symbol(s: &Snapshot, node: u32) -> bool {
    picture(s, node).is_some_and(|picture| picture.kind == SYMBOL)
}

// A scene has the table of these under this condition (`scene/images/generator`), and on Android too. There
// the host shows what stands in for a picture itself.
#[cfg(all(
    exact_canvas_images,
    not(target_os = "android"),
    any(exact_image_fade, not(any(target_os = "ios", exact_no_scene_colours))),
))]
fn stand_in(s: &Snapshot, node: u32) -> Option<String> {
    let (_, source) = s.row::<exact_scene::ImageStandIn>(node)?;
    (!source.is_empty()).then(|| source.clone())
}

#[cfg(all(
    exact_canvas_images,
    any(
        target_os = "android",
        all(not(exact_image_fade), any(target_os = "ios", exact_no_scene_colours)),
    ),
))]
fn stand_in(_: &Snapshot, _: u32) -> Option<String> {
    None
}
