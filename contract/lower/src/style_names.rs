//! The style names an author writes, each with its kind (LLP 1081 D8):
//! the one table `tags::attr` reads for a style attribute, and the table
//! `tests::every_name_is_its_kind` checks against LLP 1081 D1's spelling rule.
//!
//! Provenance is `css <document>` (a CSS Working Group document, or the
//! Compat Standard), `browser <engine> <revision>` (a browser's own prefixed
//! name, checked at that revision), or `exact <LLP>` (a name Exact invents,
//! spelled `-exact-`). This is Contract's spelling over the generated
//! `StyleId`s; `kernel/tables/schema.json` declares the rows.

use crate::tags::AttrTarget;
use exact_kernel_style::StyleId;

macro_rules! define_style_names {
    ($(($name:literal, $prov:literal, $target:expr),)*) => {
        const NAMES: &[&str] = &[$($name,)*];
        /// `(name, provenance, what it lowers to)`.
        #[rustfmt::skip]
        pub const STYLE_NAMES: &[(&str, &str, AttrTarget)] = &[
            $(($name, $prov, $target),)*
        ];
    };
}

// Keep each index below half full, with zero marking the end of a probe.
pub(crate) const fn slots(count: usize) -> usize {
    (count * 2 + 1).next_power_of_two()
}

const fn bucket(name: &str, size: usize) -> usize {
    let bytes = name.as_bytes();
    let n = bytes.len();
    if n == 0 {
        return 0;
    }
    (n * 31 + bytes[0] as usize * 17 + bytes[n / 2] as usize * 7 + bytes[n - 1] as usize) % size
}

pub(crate) const fn index<const N: usize>(names: &[&str]) -> [u16; N] {
    let mut rows = [0; N];
    let mut row = 0;
    while row < names.len() {
        let mut at = bucket(names[row], N);
        while rows[at] != 0 {
            at = (at + 1) % N;
        }
        rows[at] = (row + 1) as u16;
        row += 1;
    }
    rows
}

pub(crate) fn find(name: &str, names: &[&str], rows: &[u16]) -> Option<usize> {
    let mut at = bucket(name, rows.len());
    while rows[at] != 0 {
        let i = rows[at] as usize - 1;
        if names[i] == name {
            return Some(i);
        }
        at = (at + 1) % rows.len();
    }
    None
}

// Build one index per fixed vocabulary. A hit still compares the full spelling.
macro_rules! contains {
    ($names:path, $name:expr) => {{
        use $crate::style_names::{find, index, slots};
        const NAMES: &[&str] = &$names;
        static ROWS: [u16; slots(NAMES.len())] = index(NAMES);
        find($name, NAMES, &ROWS).is_some()
    }};
}
pub(crate) use contains;

pub(crate) fn position(name: &str) -> Option<usize> {
    static ROWS: [u16; slots(NAMES.len())] = index(NAMES);
    find(name, NAMES, &ROWS)
}

/// The target of a style attribute, if `name` is one.
pub fn lookup(name: &str) -> Option<AttrTarget> {
    Some(STYLE_NAMES[position(name)?].2.clone())
}

include!("style_rows.rs");

/// Why a literal `n` written as `name` is no value of the press family's
/// numeric rows, if it is not.
pub(crate) fn press_refusal(rows: &[StyleId], n: f64, name: &str) -> Option<String> {
    // @ref LLP 1061 D1 — a press that makes a node vanish or flip is a
    // typo, not a feel.
    if rows.contains(&StyleId::PressScale) && n <= 0.0 {
        return Some(format!(
            "`{name}` takes a positive scale (0.97 is a button's, 1 is none)"
        ));
    }
    // @ref LLP 1061 D7 — a share of the node's own opacity.
    (rows.contains(&StyleId::PressOpacity) && !(0.0..=1.0).contains(&n)).then(|| {
        format!("`{name}` takes a share of the node's own opacity, from 0 to 1 (0.65 is iOS's dim, 1 is none)")
    })
}

/// The old spellings an author may still write inside a value, each with
/// what it became (LLP 1081 D2): a property named in a `transition` or
/// keyframe list, the spring, two keywords, the platform colour function and
/// CSS's two-keyword decoration. Literal values are checked
/// against this before the kernel's parser, whose errors are generic, so the
/// refusal can name the replacement.
pub const RENAMED_TOKENS: &[(&str, &str)] = &[
    ("tint-color", "-exact-tint-color"),
    ("exit-animation", "-exact-exit-animation"),
    ("layout-transition", "-exact-layout-transition"),
    ("drag-timeline", "-exact-drag-timeline"),
    ("symbol-rendering", "-exact-symbol-rendering"),
    ("symbol-palette", "-exact-symbol-palette"),
    ("symbol-scale", "-exact-symbol-scale"),
    ("symbol-variant", "-exact-symbol-variant"),
    ("view-that-fits", "-exact-view-that-fits"),
    ("symbol-value", "-exact-symbol-value"),
    ("symbol-effect", "-exact-symbol-effect"),
    ("press-haptic", "-exact-press-haptic"),
    ("content-transition", "-exact-content-transition"),
    ("scroll-edge-effect", "-exact-scroll-edge-effect"),
    ("hover-effect", "-exact-hover-effect"),
    ("smart-invert", "-exact-smart-invert"),
    ("spring(", "-exact-spring("),
    ("-apple-continuous", "-exact-continuous"),
    ("-apple-system-fill", "-exact-fill"),
    ("platform-color(", "-exact-platform-color("),
    ("underline-line-through", "underline line-through"),
    ("clock(", "-exact-clock("),
];

/// Whether `rows` is where `RENAMED_TOKENS[i]` would be an old spelling:
/// the property names and the spring in a transition list, the corner
/// keyword in `corner-shape`, the decoration in `text-decoration-line`, and
/// the colour names in any row but those that hold an author's own names
/// (grid lines, font families, keyframes and timeline names: D5).
fn applies(i: usize, rows: &[StyleId]) -> bool {
    let any = |ids: &[StyleId]| rows.iter().any(|r| ids.contains(r));
    match RENAMED_TOKENS[i].0 {
        "-apple-continuous" => any(&[StyleId::CornerShape]),
        "underline-line-through" => any(&[StyleId::TextDecorationLine]),
        "clock(" => any(&[StyleId::AnimationTimeline]),
        "-apple-system-fill" | "platform-color(" => !any(&[
            StyleId::GridTemplateColumns,
            StyleId::GridTemplateRows,
            StyleId::GridColumn,
            StyleId::GridRow,
            StyleId::FontFamily,
            StyleId::Animation,
            StyleId::AnimationTimeline,
            StyleId::TimelineScope,
            StyleId::DragTimeline,
            StyleId::ScrollTimelineName,
            StyleId::ViewTimelineName,
        ]),
        _ => any(&[StyleId::Transition, StyleId::LayoutTransition]),
    }
}

/// The first old spelling in `value` where `rows` would read one, as a
/// whole token (ignoring case), and what it became (LLP 1081 D2).
pub fn renamed_token(value: &str, rows: &[StyleId]) -> Option<(&'static str, &'static str)> {
    let bytes = value.as_bytes();
    if bytes.len() < 6 {
        return None;
    }
    if !bytes.contains(&b'-') && !bytes.contains(&b'(') {
        return None;
    }
    // A URL holds an author's reference. Its contents are never style tokens.
    let mut lower = if bytes.iter().any(u8::is_ascii_uppercase) {
        std::borrow::Cow::Owned(value.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    while let Some(at) = lower.find("url(") {
        let end = lower[at..].find(')').map_or(lower.len(), |e| at + e + 1);
        lower.to_mut().replace_range(at..end, " ");
    }
    let word = |c: Option<char>| {
        c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '#'))
    };
    (0..RENAMED_TOKENS.len())
        .filter(|&i| applies(i, rows))
        .map(|i| RENAMED_TOKENS[i])
        .find(|(old, _)| {
            lower.match_indices(old).any(|(at, _)| {
                let before = lower[..at].chars().next_back();
                let after = lower[at + old.len()..].chars().next();
                !word(before) && (old.ends_with('(') || !word(after))
            })
        })
}

#[test]
fn every_style_name_resolves_to_its_only_row() {
    let mut names = std::collections::HashSet::new();
    for (name, _, target) in STYLE_NAMES {
        assert!(names.insert(name), "duplicate style {name}");
        assert_eq!(lookup(name).as_ref(), Some(target), "{name}");
    }
    for (name, target) in crate::vocab::attrs_ref() {
        let style = matches!(
            target,
            AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand
        );
        assert_eq!(crate::tags::style(name), style, "{name}");
    }
    assert!(lookup("testId").is_none());
}
