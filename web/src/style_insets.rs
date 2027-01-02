//! What a CSS length reads: percentages, containers and the insets of regions and safe areas.
use super::styles::*;
use cssparser::{Parser, ParserInput, Token};
use exact_kernel_style::style::env::{Edge, InlineInset, Region, KEYBOARD_BOTTOM, LOCAL_PREFIX};
use exact_kernel_style::StyleId;
use std::borrow::Cow;

#[derive(Default)]
pub(super) struct LengthReads {
    pub(super) percent: bool,
    local_inset: u32,
    container: bool,
    invalid: Option<String>,
}

impl LengthReads {
    pub(super) fn of(css: &str) -> Self {
        let mut reads = Self::default();
        reads.record(&mut Parser::new(&mut ParserInput::new(css)));
        reads
    }

    fn record(&mut self, parser: &mut Parser<'_, '_>) {
        while let Ok(token) = parser.next() {
            let var = match token {
                Token::Dimension { unit, .. } => {
                    self.container |=
                        exact_kernel_style::style::calc::ContainerUnit::parse(unit).is_some();
                    continue;
                }
                Token::Percentage { .. } => {
                    self.percent = true;
                    continue;
                }
                Token::Function(name) => name.eq_ignore_ascii_case("var"),
                Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                    false
                }
                _ => continue,
            };
            let _ = parser.parse_nested_block(|nested| {
                if var {
                    let invalid = match nested.try_parse(|p| p.expect_ident_cloned()) {
                        Ok(name)
                            if name == KEYBOARD_BOTTOM || name
                                .strip_prefix(LOCAL_PREFIX)
                                .and_then(Edge::from_name)
                                .is_some() =>
                        {
                            self.local_inset |= 1;
                            None
                        }
                        Ok(name) => {
                            if let Some((source, _)) = name.strip_prefix("--").and_then(InlineInset::parse) {
                                self.local_inset |= inline_bit(source);
                                None
                            } else if exact_kernel_style::style::env::window_inset(&name).is_some()
                                || exact_kernel_style::style::env::BAR_INSETS.contains(&name.as_ref())
                            {
                                // Leave the fallback intact for measurements the browser doesn't supply.
                                None
                            } else if let Some((region, edge)) = name.strip_prefix('-').and_then(Region::from_name) {
                                self.local_inset |= region_bit(region, edge);
                                None
                            } else {
                                Some(format!("unmapped custom property {name}; use a declared token or an Exact local inset"))
                            }
                        }
                        Err(_) => Some("var() needs a custom property name".into()),
                    };
                    if self.invalid.is_none() {
                        self.invalid = invalid;
                    }
                }
                self.record(nested);
                Ok::<_, cssparser::ParseError<'_, ()>>(())
            });
        }
    }
}

// Bit zero selects the ordinary owner rules. Other bits request a region alias.
fn region_bit(region: Region, edge: Edge) -> u32 {
    2 << (region as u8 * 4 + edge as u8)
}

// Bits 1 through 20 select physical region aliases. The next six
// select direction-sensitive aliases at owner and direction boundaries.
const INLINE: u32 = 1 << 21;
fn inline_bit(source: InlineInset) -> u32 {
    match source {
        InlineInset::SafeArea => INLINE,
        InlineInset::Region(r) => INLINE << (1 + r as u8),
        // The browser reports neither, so the fallback of `var()` counts.
        InlineInset::Window { .. } | InlineInset::Container => 0,
    }
}

pub(crate) fn reads_local_inset(css: &str) -> u32 {
    LengthReads::of(css).local_inset
}

/// The local insets that any of `texts` reads, or all of them when a text that can name an inset
/// is not a custom property value.
pub(crate) fn custom_local_insets<'a>(texts: impl Iterator<Item = &'a str>) -> u32 {
    let mut read = 0;
    for text in texts {
        let names = text.contains("--exact-")
            || (text.as_bytes().windows(4)).any(|w| w.eq_ignore_ascii_case(b"var("));
        if !names {
            continue;
        }
        // A template can split an inset name across strings. Never feed an unbounded fragment to
        // the recursive CSS reader.
        if !contract_lower::dataset::custom_value(text) {
            return u32::MAX;
        }
        read |= reads_local_inset(text);
    }
    read
}

enum LengthEnd {
    Boundary,
    OpenComment,
    Invalid,
}

// A separator must have the same token boundary after a length as it has alone.
// CSS Syntax treats EOF as an implicit end for comments and nested values.
fn length_end(css: &str) -> LengthEnd {
    let probe = format!("{css};");
    let mut input = ParserInput::new(&probe);
    let mut parser = Parser::new(&mut input);
    while let Ok(token) = parser.next_including_whitespace_and_comments().cloned() {
        let at_end = parser.position().byte_index() == probe.len();
        match token {
            Token::Semicolon if at_end => return LengthEnd::Boundary,
            Token::Comment(_) if at_end => return LengthEnd::OpenComment,
            Token::Semicolon => break,
            token if token.is_parse_error() => break,
            _ => {}
        }
    }
    LengthEnd::Invalid
}

pub(crate) fn length_template(shape: &str) -> Option<Cow<'_, str>> {
    // The parser can fold the sample to a single length. The page writes
    // the original expression, so its final delimiter must survive too.
    if !matches!(length_end(shape), LengthEnd::Boundary) {
        return None;
    }
    if !shape.contains("-exact-") {
        return Some(Cow::Borrowed(shape));
    }
    let mut css = String::with_capacity(shape.len());
    exact_kernel_style::style::env::browser_css_text(shape, &mut css);
    Some(Cow::Owned(css))
}

pub(super) fn comparison_css(
    plan: &crate::plan::Plan,
    id: StyleId,
    mut css: String,
) -> Result<String, String> {
    let property = css_name(id);
    let end = match length_end(&css) {
        LengthEnd::OpenComment => {
            css.push_str("*/");
            length_end(&css)
        }
        end => end,
    };
    if !matches!(end, LengthEnd::Boundary) {
        return Err(format!(
            "{property}: close the CSS function, block or string before the end of the length"
        ));
    }
    let reads = LengthReads::of(&css);
    if let Some(reason) = reads.invalid {
        return Err(format!("{property}: {reason}"));
    }
    if reads.container {
        plan.facts.container_units.set(true);
    }
    if reads.local_inset != 0 {
        let selected = &plan.facts.local_insets;
        selected.set(selected.get() | reads.local_inset);
    }
    Ok(css)
}

// The browser lifts these elements out of a container that may have cleared its edges.
const TOP_LAYER: &str = ":where(:modal,:popover-open)";

/// Returns whether a selector reads direction from the inline style.
pub(crate) fn local_insets(
    css: &mut String,
    selector: &str,
    selected: u32,
    sheet: Option<&str>,
) -> bool {
    use std::fmt::Write;
    write!(css, "{selector},{TOP_LAYER}{{").unwrap();
    for edge in Edge::ALL.map(Edge::name) {
        write!(css, "{LOCAL_PREFIX}{edge}:env(safe-area-inset-{edge});").unwrap();
    }
    region_aliases(css, selected);
    write!(css, "{KEYBOARD_BOTTOM}:env(keyboard-inset-height,0px);}}").unwrap();
    if let Some(sheet) = sheet {
        // The compact sheet starts below the unsafe band. The centered card clears all edges.
        write!(css, ":where([data-route-modal]{sheet}){{").unwrap();
        write!(css, "{LOCAL_PREFIX}top:0px;").unwrap();
        for edge in ["right", "bottom", "left"] {
            write!(
                css,
                "{LOCAL_PREFIX}{edge}:var(--sheet-clear,env(safe-area-inset-{edge},0px));"
            )
            .unwrap();
        }
        region_aliases(css, selected);
        css.push('}');
    }
    let logical = selected >= INLINE;
    if logical {
        inline_insets(css, selector, selected, sheet);
    }
    logical
}

// A sheet may inherit direction but supply a different safe area. A child
// can do the reverse. Rebind aliases only at those two kinds of boundary.
fn inline_insets(css: &mut String, root: &str, selected: u32, sheet: Option<&str>) {
    use std::fmt::Write;
    let mut boundaries = root.to_string();
    if let Some(sheet) = sheet {
        write!(boundaries, ",[data-route-modal]{sheet}").unwrap();
    }
    for style in [false, true] {
        for (dir, rtl) in [("ltr", 0), ("rtl", 1)] {
            let selector = if style {
                format!("[style*='direction:{dir}'],[style*='direction: {dir}']")
            } else {
                format!("[dir={dir}],[dir=auto]:dir({dir})")
            };
            write!(css, ":where({selector}){{--exact-inline-rtl:{rtl}}}").unwrap();
            write!(boundaries, ",{selector}").unwrap();
        }
    }
    write!(css, ":where({boundaries}),{TOP_LAYER}{{").unwrap();
    for source in std::iter::once(InlineInset::SafeArea).chain(Region::ALL.map(InlineInset::Region))
    {
        if selected & inline_bit(source) == 0 {
            continue;
        }
        let prefix = source.prefix();
        for (side, ltr, rtl) in [("start", "left", "right"), ("end", "right", "left")] {
            write!(css, "--{prefix}{side}:calc((1 - var(--exact-inline-rtl,0))*var({LOCAL_PREFIX}{ltr}) + var(--exact-inline-rtl,0)*var({LOCAL_PREFIX}{rtl}));").unwrap();
        }
    }
    css.push('}');
}

// Inherited custom properties have already resolved var() at their declaring element.
fn region_aliases(css: &mut String, selected: u32) {
    use std::fmt::Write;
    for region in Region::ALL {
        for edge in Edge::ALL {
            if selected & region_bit(region, edge) != 0 {
                let name = edge.name();
                write!(css, "-{}{name}:var({LOCAL_PREFIX}{name});", region.prefix()).unwrap();
            }
        }
    }
}
