//! Zero-layout SVG path, transform, viewBox, paint, colour, and wire ID
//! parsers shared by `exact-kernel` and `exact-vector` (P11, P15, LLP 1221.000 D2.1).

pub mod color;
pub mod ids;
pub mod path;
pub mod transform;
pub mod view_box;

pub use color::{parse_color_value, parse_hex, parse_srgb, top_level_comma, ParsedColor, SvgPaint};
pub use ids::{NodeType, PropId, StyleId, COLOR_ROLES};
pub use path::{
    parse_d, parse_d_authored, parse_d_commands, parse_d_whole, parse_points, AuthoredCommand,
    Path, Seg,
};
pub use transform::{
    apply, invert, is_identity, mul, rotate, scale, translate, Affine, TransformFn, TransformList,
    IDENTITY,
};
pub use view_box::{parse_view_box, view_box_transform, ViewBox};

/// CSS Values 4 §6.2, in pixels per unit.
pub const ABSOLUTE_UNITS: &[(&str, f64)] = &[
    ("px", 1.0),
    ("in", 96.0),
    ("cm", 96.0 / 2.54),
    ("mm", 96.0 / 25.4),
    ("q", 96.0 / 101.6),
    ("pt", 96.0 / 72.0),
    ("pc", 16.0),
];

pub fn pixels_per_unit(unit: &str) -> Option<f64> {
    ABSOLUTE_UNITS
        .iter()
        .find(|(name, _)| unit.eq_ignore_ascii_case(name))
        .map(|&(_, scale)| scale)
}

/// SVG also admits a bare number of user units. Keep the direct rounding
/// of unitless coordinates and scale physical lengths before narrowing.
pub fn absolute_length(text: &str, unitless: bool) -> Option<f32> {
    let n = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    if n.len() == text.len() {
        return if unitless {
            exact_num::css_f32(n)
        } else {
            None
        };
    }
    let value = exact_num::css_f64(n)? * pixels_per_unit(&text[n.len()..])?;
    (value.abs() <= f32::MAX as f64).then_some(value as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_transforms_view_boxes_and_paints() {
        let p = parse_d_whole("M0 0 L10 0 L10 10 Z").expect("valid path");
        assert_eq!(p.0.len(), 4);
        assert_eq!(
            parse_points(" 0,0 10,5 20,0"),
            vec![(0.0, 0.0), (10.0, 5.0), (20.0, 0.0)]
        );

        let tf = TransformList::parse("translate(4px, 2px) scale(2)").expect("valid transform");
        assert_eq!(tf.matrix(), [2.0, 0.0, 0.0, 2.0, 4.0, 2.0]);

        let vb = parse_view_box("0 0 24 24").expect("valid viewBox");
        assert_eq!(
            view_box_transform(Some(vb), Some("xMidYMid meet"), 48.0, 48.0),
            Some([2.0, 0.0, 0.0, 2.0, 0.0, 0.0])
        );

        assert_eq!(SvgPaint::parse("none"), Some(SvgPaint::None));
        assert_eq!(
            SvgPaint::parse("currentColor"),
            Some(SvgPaint::CurrentColor)
        );
        assert_eq!(
            SvgPaint::parse("#ff0088"),
            Some(SvgPaint::Color(ParsedColor::Fixed(0xff00_88ff)))
        );
        assert_eq!(
            SvgPaint::parse("light-dark(#112233, #ddeeff)"),
            Some(SvgPaint::Color(ParsedColor::LightDark(
                0x1122_33ff,
                0xddee_ffff
            )))
        );
        assert_eq!(
            SvgPaint::parse("url(#grad)"),
            Some(SvgPaint::Url("grad".into()))
        );

        assert_eq!(
            NodeType::from_wire(NodeType::Svg as u8),
            Some(NodeType::Svg)
        );
        assert_eq!(PropId::from_wire(PropId::D as u16), Some(PropId::D));
        assert_eq!(StyleId::from_bit(StyleId::Fill as u32), Some(StyleId::Fill));
    }

    #[test]
    fn seeded_malformed_inputs_and_unsupported_paints_are_refused() {
        assert!(parse_d_whole("M0 0 L 2 2 Q").is_none());
        assert!(parse_view_box("0 0 -10 10").is_none());
        assert!(TransformList::parse("translate(10%)").is_none());
        assert_eq!(
            SvgPaint::parse("CanvasText"),
            Some(SvgPaint::Color(ParsedColor::Unsupported("role")))
        );
        assert_eq!(
            SvgPaint::parse("-exact-platform-color(labelColor)"),
            Some(SvgPaint::Color(ParsedColor::Unsupported("platform")))
        );
        assert_eq!(
            SvgPaint::parse("oklch(0.7 0.2 140)"),
            Some(SvgPaint::Color(ParsedColor::Unsupported("wide-gamut")))
        );
        assert_eq!(NodeType::from_wire(255), None);
        assert_eq!(PropId::from_wire(u16::MAX), None);
        assert_eq!(StyleId::from_bit(u32::MAX), None);
    }
}

#[cfg(test)]
mod geometry_tests;
