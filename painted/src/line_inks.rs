//! The colour and the place that the lines of a text have of their own.
use exact_scene::Snapshot;

/// What the lines under and through some words look like where the app says so.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineInk {
    pub node: u32,
    /// Where the words end in the paragraph's text, in bytes. They start where those before end.
    pub end: u32,
    /// The colour of the line under the words, in the scene's light and dark column.
    pub under: Option<[u32; 2]>,
    /// That of the line through them.
    pub through: Option<[u32; 2]>,
    /// How far the top of the line under them is below their baseline.
    pub offset: Option<f32>,
}

/// The line around the letters of a text, half of it outside them. All letters are over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub colours: [u32; 2],
}

/// Only the scene of a build whose app colours or moves such a line, or draws one around letters, carries
/// these.
#[cfg(any(
    exact_text_line_ink,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
mod read {
    use super::*;
    use crate::hidden;
    use exact_scene::{Text, TextLineInk, TextStroke};

    /// Those of a paragraph whose lines hold `source`, in the order of its words. The last is the
    /// paragraph's own, for words that are in none of its runs.
    pub(crate) fn line_inks(s: &Snapshot, node: u32, source: &str) -> Vec<LineInk> {
        if s.rows::<TextLineInk>().is_empty() {
            return vec![];
        }
        let mut out = vec![];
        runs(s, node, source, &mut 0, &mut out);
        out.push(ink(s, node, u32::MAX));
        let is_plain = |ink: &LineInk| (ink.under, ink.through, ink.offset) == (None, None, None);
        if out.iter().all(is_plain) {
            out.clear();
        }
        out
    }

    pub(crate) fn stroke(s: &Snapshot, node: u32) -> Option<Stroke> {
        let (row, _) = s.row::<TextStroke>(node)?;
        Some(Stroke {
            width: row.width,
            colours: [row.light, row.dark],
        })
    }

    fn runs(s: &Snapshot, node: u32, source: &str, at: &mut usize, out: &mut Vec<LineInk>) {
        let text = s.row::<Text>(node).map_or("", |(_, text)| text);
        if let Some(from) = source[*at..].find(text).filter(|_| !text.is_empty()) {
            *at += from + text.len();
            out.push(ink(s, node, *at as u32));
        }
        let children = s.item(node).map_or(&[][..], |item| &item.children);
        for &child in children.iter().filter(|child| !hidden(s, **child)) {
            runs(s, child, source, at, out);
        }
    }

    fn ink(s: &Snapshot, node: u32, end: u32) -> LineInk {
        let row = s.row::<TextLineInk>(node).map(|(row, _)| *row);
        let row = row.unwrap_or_default();
        let has = |bit: u32| row.lines & bit != 0;
        LineInk {
            node,
            end,
            under: has(1).then_some([row.underline_light, row.underline_dark]),
            through: has(2).then_some([row.through_light, row.through_dark]),
            offset: has(4).then_some(row.underline_offset),
        }
    }
}

#[cfg(not(any(
    exact_text_line_ink,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
)))]
mod read {
    use super::*;

    pub(crate) fn line_inks(_: &Snapshot, _: u32, _: &str) -> Vec<LineInk> {
        vec![]
    }

    pub(crate) fn stroke(_: &Snapshot, _: u32) -> Option<Stroke> {
        None
    }
}

pub(crate) use read::{line_inks, stroke};
