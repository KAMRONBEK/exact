//! Extend Taffy's track grammar with the kernel's length calculations.

use super::*;
use cssparser::{ParseError, Token};
use taffy::{CssParseResult, FromCss};

// Carry the wire's calculation limits through Taffy's generic parser.
#[derive(Debug)]
struct Parsed<T, const CANONICAL: bool>(T);

pub(super) fn tracks(
    text: &str,
    canonical: bool,
) -> Option<TaffyTracks<String, GridTrackComponent>> {
    if canonical {
        template::<true>(text)
    } else {
        template::<false>(text)
    }
}

fn template<const CANONICAL: bool>(text: &str) -> Option<TaffyTracks<String, GridTrackComponent>> {
    let parsed = text
        .parse::<TaffyTracks<String, Parsed<GridTrackComponent, CANONICAL>>>()
        .ok()?;
    Some(TaffyTracks {
        tracks: parsed.tracks.into_iter().map(|p| p.0).collect(),
        line_names: parsed.line_names,
    })
}

impl<const CANONICAL: bool> FromCss for Parsed<GridTrackComponent, CANONICAL> {
    fn from_css<'i>(parser: &mut Parser<'i>) -> CssParseResult<'i, Self> {
        if parser
            .try_parse(|p| p.expect_function_matching("repeat"))
            .is_ok()
        {
            return parser.parse_nested_block(|p| {
                let count = match TaffyRepeatCount::from_css(p)? {
                    TaffyRepeatCount::Count(n) => GridRepeatCount::Count(n),
                    TaffyRepeatCount::AutoFill => GridRepeatCount::AutoFill,
                    TaffyRepeatCount::AutoFit => GridRepeatCount::AutoFit,
                };
                p.expect_comma()?;
                let tracks = TaffyTracks::<String, Parsed<GridTrack, CANONICAL>>::from_css(p)?;
                Ok(Self(GridTrackComponent::Repeat(GridRepeat {
                    count,
                    tracks: tracks.tracks.into_iter().map(|p| p.0).collect(),
                    line_names: tracks.line_names,
                })))
            });
        }
        Parsed::<GridTrack, CANONICAL>::from_css(parser)
            .map(|p| Self(GridTrackComponent::Single(p.0)))
    }
}

impl<const CANONICAL: bool> FromCss for Parsed<GridTrack, CANONICAL> {
    fn from_css<'i>(parser: &mut Parser<'i>) -> CssParseResult<'i, Self> {
        if parser
            .try_parse(|p| p.expect_function_matching("minmax"))
            .is_ok()
        {
            return parser.parse_nested_block(|p| {
                let min = if let Ok(c) = p.try_parse(calculation::<CANONICAL>) {
                    GridTrackMin::Calc(c)
                } else {
                    min_from_taffy(taffy::MinTrackSizingFunction::from_css(p)?.expand())
                        .ok_or_else(|| ParseError::custom("unsupported minimum"))?
                };
                p.expect_comma()?;
                let max = if let Ok(c) = p.try_parse(calculation::<CANONICAL>) {
                    GridTrackMax::Calc(c)
                } else {
                    match max_from_taffy(taffy::MaxTrackSizingFunction::from_css(p)?.expand()) {
                        Some(GridTrackMaxExpanded::Track(max)) => max,
                        _ => return Err(ParseError::custom("unsupported maximum")),
                    }
                };
                Ok(Self(GridTrack::MinMax(min, max)))
            });
        }
        // A bare absolute length in `fit-content()` is px, as a track is (Taffy takes only px and %).
        if let Ok(limit) = parser.try_parse(fit_content_absolute) {
            return Ok(Self(GridTrack::FitContent(GridFitContent::Points(limit))));
        }
        if let Ok(c) = parser.try_parse(calculation::<CANONICAL>) {
            return Ok(Self(GridTrack::Calc(c)));
        }
        track_from_taffy(TrackSizingFunction::from_css(parser)?)
            .map(Self)
            .ok_or_else(|| ParseError::custom("unsupported track"))
    }
}

/// `fit-content(<absolute-length>)` as px. A negative limit is invalid (CSS Grid 2 §7.2.1
/// takes a non-negative length-percentage), and a calculated one stays refused.
fn fit_content_absolute<'i>(p: &mut Parser<'i>) -> CssParseResult<'i, f32> {
    p.expect_function_matching("fit-content")?;
    p.parse_nested_block(|p| {
        let start = p.position();
        let px = match p.next()?.clone() {
            Token::Dimension { unit, .. } if non_negative(p.slice_from(start), &unit) => {
                super::super::calc::absolute_px(&unit)
                    .zip(raw_number(p.slice_from(start), &unit))
                    .map(|(per, n)| (n * per) as f32 + 0.0) // `-0in` is 0px, not -0px
            }
            _ => None,
        };
        // Finite after narrowing to f32 px: `1e38in` is finite as f64 and overflows as f32.
        let px = px
            .filter(|px| px.is_finite())
            .ok_or_else(|| ParseError::custom("expected an absolute length"))?;
        p.expect_exhausted()?;
        Ok(px)
    })
}

/// The number of a dimension token's source text, in f64: the token's own `f32` value rounds
/// a tiny negative such as `-1e-46in` to `-0.0`.
fn raw_number(text: &str, unit: &str) -> Option<f64> {
    text.trim()
        .get(..text.trim().len().checked_sub(unit.len())?)?
        .parse()
        .ok()
}

/// A bare track length is not negative; `-0` is zero.
fn non_negative(text: &str, unit: &str) -> bool {
    raw_number(text, unit).is_some_and(|n| n >= 0.0)
}

const MATH: [&str; 4] = ["calc", "min", "max", "clamp"];

fn calculation<'i, const CANONICAL: bool>(p: &mut Parser<'i>) -> CssParseResult<'i, Comparison> {
    let start = p.position();
    let text = match p.next()?.clone() {
        // `rem` and viewport lengths resolve through `Env`, as calculations do;
        // absolute lengths become px there, as Taffy takes only px.
        // CSS Grid 2 §7.2.1 refuses a bare negative track length; only an explicit
        // math function like `calc(-3rem)` clamps to zero at used-value time.
        Token::Dimension { unit, .. }
            if non_negative(p.slice_from(start), &unit)
                && (unit.eq_ignore_ascii_case("rem")
                    || super::super::calc::ABSOLUTE
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&unit))
                    || crate::ViewportUnit::ALL
                        .into_iter()
                        .any(|u| !u.is_container() && u.name().eq_ignore_ascii_case(&unit))) =>
        {
            format!("calc({})", p.slice_from(start).trim())
        }
        Token::Function(name) if MATH.iter().any(|m| name.eq_ignore_ascii_case(m)) => {
            p.parse_nested_block(|p| {
                while p.next_including_whitespace_and_comments().is_ok() {}
                Ok(())
            })?;
            p.slice_from(start).to_string()
        }
        _ => return Err(ParseError::custom("expected a length calculation")),
    };
    super::super::calc::grid(&text, CANONICAL).ok_or_else(|| {
        ParseError::custom("expected a px, absolute, rem, viewport or % calculation")
    })
}

#[cfg(test)]
mod absolute_length_tests {
    use super::*;

    #[test]
    fn absolute_length_tracks_resolve_to_px() {
        for (value, css) in [
            ("1in 1fr", "calc(96px) 1fr"),
            ("2.54cm 1fr", "calc(96px) 1fr"),
            ("72pt 1fr", "calc(96px) 1fr"),
            ("6pc", "calc(96px)"),
            ("25.4mm", "calc(96px)"),
            ("101.6Q", "calc(96px)"),
            ("calc(1in) 1fr", "calc(96px) 1fr"),
            ("minmax(1in, 1fr)", "minmax(calc(96px), 1fr)"),
            ("repeat(2, 1IN)", "repeat(2, calc(96px))"),
            ("min(1cm, 20px)", "calc(20px)"),
        ] {
            for id in [StyleId::GridTemplateColumns, StyleId::GridTemplateRows] {
                let mut style = StyleProps::default();
                style
                    .set_dynamic(id, &StyleValue::Text(value.into()))
                    .expect(value);
                let tracks = if id == StyleId::GridTemplateColumns {
                    &style.rare.grid_template_columns
                } else {
                    &style.rare.grid_template_rows
                };
                assert_eq!(tracks.css(), css, "{value}");
                assert_eq!(
                    GridTracks::parse_wire(css).as_ref(),
                    Some(tracks),
                    "{value}"
                );
            }
        }
        // CSS Grid 2 §7.2.1: `fit-content()` takes a non-negative length-percentage, so a bare
        // absolute length is px there too, for a literal and a bound value alike.
        for (value, css) in [
            ("fit-content(1in)", "fit-content(96px)"),
            ("fit-content(1IN) 1fr", "fit-content(96px) 1fr"),
            ("fit-content(2.54cm)", "fit-content(96px)"),
            ("fit-content(72pt)", "fit-content(96px)"),
            ("fit-content(0mm)", "fit-content(0px)"),
            ("fit-content(0in)", "fit-content(0px)"),
            ("fit-content(-0in)", "fit-content(0px)"),
            (
                "repeat(2, fit-content(6pc))",
                "repeat(2, fit-content(96px))",
            ),
        ] {
            for id in [StyleId::GridTemplateColumns, StyleId::GridTemplateRows] {
                let mut style = StyleProps::default();
                style
                    .set_dynamic(id, &StyleValue::Text(value.into()))
                    .expect(value);
                let tracks = if id == StyleId::GridTemplateColumns {
                    &style.rare.grid_template_columns
                } else {
                    &style.rare.grid_template_rows
                };
                assert_eq!(tracks.css(), css, "{value}");
                assert_eq!(GridTracks::parse(value).as_ref(), Some(tracks), "{value}");
                assert_eq!(
                    GridTracks::parse_wire(css).as_ref(),
                    Some(tracks),
                    "{value}"
                );
            }
        }
        // A negative or calculated limit stays refused.
        for value in [
            "fit-content(-1in)",
            "fit-content(1e38in)",
            "fit-content(-1e-46in)",
            "fit-content(calc(1in))",
            "fit-content(1in 2in)",
        ] {
            assert!(GridTracks::parse(value).is_none(), "{value}");
        }
        // CSS Grid 2 §7.2.1: a bare negative track length is refused, absolute units included;
        // only an explicit `calc(-1in)` is valid, and it clamps to 0.
        for value in [
            "-1in",
            "-2.54cm 1fr",
            "minmax(-1in, 1fr)",
            "repeat(2, -1in)",
            "-1pt",
            "-0.5pc",
            "-1e-46in",
            "minmax(-1e-46in, 1fr)",
        ] {
            for id in [StyleId::GridTemplateColumns, StyleId::GridTemplateRows] {
                let mut style = StyleProps::default();
                assert!(
                    style
                        .set_dynamic(id, &StyleValue::Text(value.into()))
                        .is_err(),
                    "bare negative track must be refused: {value}"
                );
            }
        }
        for value in [
            "calc(-1in)",
            "minmax(calc(-1in), 1fr)",
            "repeat(2, calc(-1cm))",
        ] {
            let mut style = StyleProps::default();
            style
                .set_dynamic(
                    StyleId::GridTemplateColumns,
                    &StyleValue::Text(value.into()),
                )
                .unwrap_or_else(|e| panic!("explicit calc() stays valid: {value}: {e:?}"));
        }
        for value in ["2em", "2ch", "10cqw", "1lh"] {
            let mut style = StyleProps::default();
            assert!(
                style
                    .set_dynamic(
                        StyleId::GridTemplateColumns,
                        &StyleValue::Text(value.into())
                    )
                    .is_err(),
                "{value}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Dimension, StyleId, StyleProps, StyleValue, StyleValueError};

    #[test]
    fn a_lone_rem_or_viewport_track_or_position_is_the_rows_own() {
        let parse = |id: StyleId, text: &str| {
            let mut style = StyleProps::default();
            style.set_dynamic(id, &StyleValue::Text(text.into()))?;
            Ok::<_, StyleValueError>(style)
        };
        for (id, text, want_css) in [
            (StyleId::GridTemplateColumns, "12rem", "calc(12rem)"),
            (StyleId::GridTemplateColumns, "50vw", "calc(50vw)"),
            (StyleId::GridTemplateRows, "2REM", "calc(2rem)"),
            (StyleId::GridTemplateRows, "10dvh", "calc(10dvh)"),
        ] {
            let style = parse(id, text).unwrap_or_else(|e| panic!("{id:?} {text}: {e:?}"));
            let tracks = if id == StyleId::GridTemplateColumns {
                &style.rare.grid_template_columns
            } else {
                &style.rare.grid_template_rows
            };
            assert_eq!(tracks.css(), want_css, "{id:?} {text}");
            assert!(parse(id, &format!("{text} 0")).is_ok(), "{id:?} {text} 0");
        }
        // CSS Images 3 §4.6: a single object-position length sets X and leaves Y at 50%.
        for text in ["1rem", "10vw", "-1rem", "10cqw"] {
            let style = parse(StyleId::ObjectPosition, text)
                .unwrap_or_else(|e| panic!("ObjectPosition {text}: {e:?}"));
            let pos = &style.object_position;
            assert_eq!(pos.y, Dimension::Percent(50.0), "{text}: y stays 50%");
            assert_eq!(pos.css(), format!("{text} 50%"), "{text}");
            assert!(
                parse(StyleId::ObjectPosition, &format!("{text} 0")).is_ok(),
                "ObjectPosition {text} 0"
            );
        }
        // CSS Grid 2 §7.2.1 refuses bare negative track lengths, while explicit calc() clamps to 0.
        for text in ["-3rem", "-10vw", "minmax(-3rem, 1fr)", "repeat(2, -10vw)"] {
            assert!(
                parse(StyleId::GridTemplateColumns, text).is_err(),
                "bare negative track must be refused: {text}"
            );
        }
        for text in ["calc(-3rem)", "calc(-10vw)"] {
            assert!(
                parse(StyleId::GridTemplateColumns, text).is_ok(),
                "explicit negative calc() track stays valid: {text}"
            );
        }
        // Tracks refuse `em` and container units; object-position refuses `em`.
        for text in ["2em", "10cqw"] {
            assert!(parse(StyleId::GridTemplateColumns, text).is_err(), "{text}");
        }
        assert!(parse(StyleId::ObjectPosition, "2em").is_err());
    }
}
