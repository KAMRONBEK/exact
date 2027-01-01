//! A `translate` with a length that reads the viewport: `0 min(50vh, 320px)`.
//!
//! [`space::translate`](super::space::translate) holds a `translate` of pixels and percentages as
//! numbers. A viewport unit or a math function has no such form: its value waits for the sizes of
//! the viewport and the box, so each axis stays a [`Dimension`].

use super::calc::{self, Node, Unit};
use super::{css, Dimension, StyleId, StyleValue, StyleValueError, ViewportUnit};

/// Why a calculation in a `translate` is refused.
const UNITS: &str = "a calculation in `translate` takes px, percentages of the box and viewport lengths (vw, vh, vmin, vmax, svh, lvh, dvh, …)";
const COUNT: &str =
    "a `translate` with a calculation or a viewport length takes one or two lengths, for x and y";

/// A `translate` with at least one calculated axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Offset {
    /// x and y. A percentage is of the box itself.
    pub axes: [Dimension; 2],
}

impl Offset {
    /// The offset that `text` holds, or why its calculation is refused. `None` for a text without
    /// a calculation, which [`space::translate`](super::space::translate) reads.
    pub fn read(text: &str) -> Option<Result<Self, &'static str>> {
        let words = words(text);
        words
            .iter()
            .any(|word| calculated(word))
            .then(|| Self::parse(&words))
    }

    fn parse(words: &[&str]) -> Result<Self, &'static str> {
        let (x, y) = match *words {
            [x] => (x, "0"),
            [x, y] => (x, y),
            _ => return Err(COUNT),
        };
        Ok(Self {
            axes: [axis(x)?, axis(y)?],
        })
    }

    /// The x and y in CSS.
    pub fn css(&self) -> String {
        let mut out = String::new();
        css::dimension_into(&mut out, &self.axes[0]);
        out.push(' ');
        css::dimension_into(&mut out, &self.axes[1]);
        out
    }
}

/// Check a `translate` that has a calculation. `None` for any other row or value.
#[doc(hidden)]
pub fn check(style: StyleId, value: &StyleValue) -> Option<Result<(), StyleValueError>> {
    use StyleId::{Translate, TranslatePercent, TranslateZ};
    let StyleValue::Text(text) = value else {
        return None;
    };
    let read = matches!(style, Translate | TranslatePercent | TranslateZ)
        .then(|| Offset::read(text))??;
    Some(match read {
        Ok(_) => Ok(()),
        Err(reason) => Err(StyleValueError::BadComparison { style, reason }),
    })
}

/// The values between the white space outside parentheses.
fn words(text: &str) -> Vec<&str> {
    let mut depth = 0usize;
    text.split(|c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && matches!(c, '\t' | '\n' | '\u{c}' | '\r' | ' ')
    })
    .filter(|word| !word.is_empty())
    .collect()
}

fn calculated(word: &str) -> bool {
    word.contains('(') || viewport(word).is_some()
}

/// A lone viewport length.
fn viewport(word: &str) -> Option<Dimension> {
    ViewportUnit::ALL.into_iter().find_map(|unit| {
        let at = word.len().checked_sub(unit.name().len())?;
        let (number, name) = (word.get(..at)?, word.get(at..)?);
        let number = name
            .eq_ignore_ascii_case(unit.name())
            .then(|| super::parse_css_f32(number))??;
        Some(Dimension::Viewport(unit, number))
    })
}

fn axis(word: &str) -> Result<Dimension, &'static str> {
    if let Some(percent) = word.strip_suffix('%') {
        return super::parse_css_f32(percent)
            .map(Dimension::Percent)
            .ok_or(UNITS);
    }
    if let Some(length) = viewport(word) {
        return Ok(length);
    }
    if let Some(px) = super::parse_pixel_length(word) {
        return Ok(Dimension::Points(px));
    }
    match calc::parse(word) {
        Ok(Some(length)) if taken(&length) => Ok(length),
        Err(calc::Refused::Comparison(reason)) => Err(reason),
        _ => Err(UNITS),
    }
}

/// Whether the two axes of a box and the viewport supply every basis.
pub fn taken(length: &Dimension) -> bool {
    fn node(tree: &Node) -> bool {
        match tree {
            Node::Value(_, unit) => {
                matches!(
                    unit,
                    Unit::Number | Unit::Percent | Unit::Px | Unit::Viewport(_)
                )
            }
            Node::Sum(of) | Node::Product(of) | Node::Min(of) | Node::Max(of) => {
                of.iter().all(node)
            }
            Node::Negate(of) | Node::Invert(of) => node(of),
            Node::Clamp(of) => of.iter().flatten().all(node),
            Node::Env(_) => false,
        }
    }
    match length {
        Dimension::Points(_)
        | Dimension::Percent(_)
        | Dimension::Calc(..)
        | Dimension::Viewport(..) => true,
        Dimension::Compare(tree) => tree.node().is_some_and(node),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn css(text: &str) -> String {
        Offset::read(text).unwrap().unwrap().css()
    }

    #[test]
    fn a_calculated_axis_keeps_its_lengths() {
        for (text, printed) in [
            ("0 50vh", "0px 50vh"),
            ("-10VW", "-10vw 0px"),
            ("0 min(50vh, 320px)", "0px min(50vh, 320px)"),
            (
                "calc(100% + 2vw)\tclamp(1px, 50%, 10vmin)",
                "calc(100% + 2vw) clamp(1px, 50%, 10vmin)",
            ),
            ("min(100px,50%) 3px", "min(100px, 50%) 3px"),
        ] {
            assert_eq!(css(text), printed, "{text}");
        }
    }

    #[test]
    fn a_text_without_a_calculation_is_the_plain_readers() {
        for text in ["10px 50%", "0", "none", "", "1rem 0", "1cqw", "vh"] {
            assert_eq!(Offset::read(text), None, "{text}");
        }
    }

    #[test]
    fn other_units_and_shapes_are_refused_with_the_reason() {
        for (text, why) in [
            ("0 calc(1rem + 5px)", UNITS),
            ("env(safe-area-inset-top)", UNITS),
            ("min(10cqw, 5px)", UNITS),
            ("50vh 1rem", UNITS),
            ("1vw 2vw 3vw", COUNT),
            ("min(50vh, 10)", calc::refusal::UNITLESS),
        ] {
            assert_eq!(Offset::read(text), Some(Err(why)), "{text}");
        }
    }
}
