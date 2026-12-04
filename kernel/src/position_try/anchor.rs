//! Viewport block insets that query a popover's implicit anchor (LLP 1021 D2).
use crate::{StyleId, StyleProps, StyleValue};
use cssparser::{Parser, Token};

/// Diagnostic prefix for a bound inset that names the literal-only `anchor()` function.
pub const BOUND_ANCHOR: &str = "popover-anchor-inset: anchor() requires a literal inset";

/// Whether a CSS value contains an `anchor(...)` function token (ignoring comments,
/// strings, and dimensions while honoring CSS case-insensitivity and escapes).
pub fn names_anchor(mut text: &str) -> bool {
    let mut parser = Parser::new(text);
    // Bounded by text length: each block descent strictly advances `text`.
    while let Ok(token) = parser.next() {
        match token {
            Token::Function(name) if name.eq_ignore_ascii_case("anchor") => return true,
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock => {
                let next = parser.position().byte_index();
                debug_assert!(next > 0 && next <= text.len());
                text = &text[next..];
                parser = Parser::new(text);
            }
            _ => {}
        }
    }
    false
}

/// Whether a plain inset row received an `anchor()` query reserved for literal anchor rows.
pub fn refuses_bound(row: StyleId, text: &str) -> bool {
    matches!(
        row,
        StyleId::Top | StyleId::Right | StyleId::Bottom | StyleId::Left
    ) && names_anchor(text)
}

/// Whether `value` is a single plain length, `auto`, or CSS clear accepted by `row`.
pub fn plain_inset(row: StyleId, value: &StyleValue<'_>) -> bool {
    debug_assert!(matches!(
        row,
        StyleId::Top | StyleId::Right | StyleId::Bottom | StyleId::Left
    ));
    let measured = crate::style::theme::measured(row, value);
    let value = measured.as_ref().unwrap_or(value);
    match value {
        StyleValue::Number(_) | StyleValue::Auto => {}
        StyleValue::Text(text) => {
            if value.unsets(row) || text.trim().eq_ignore_ascii_case("auto") {
                return true;
            }
            let mut parser = Parser::new(text);
            if !matches!(
                parser.next(),
                Ok(Token::Number { .. } | Token::Dimension { .. } | Token::Ident(_))
            ) || !parser.is_exhausted()
            {
                return false;
            }
        }
        _ => return false,
    }
    StyleProps::default().set_dynamic(row, value).is_ok()
}

/// A literal inset containing one physical block-axis anchor query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorInset {
    /// `anchor(top)` — the anchor's top edge.
    #[default]
    Top,
    /// `anchor(center)` — halfway between the anchor's top and bottom edges.
    Center,
    /// `anchor(bottom)` — the anchor's bottom edge.
    Bottom,
}

impl AnchorInset {
    /// Parse a single CSS `anchor(top | center | bottom)` function token.
    /// Rejects unclosed delimiters, fallbacks, calculations, percentages, and
    /// inline or logical sides.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parser = Parser::new(text);
        let Token::Function(name) = parser.next().ok()? else {
            return None;
        };
        if !name.eq_ignore_ascii_case("anchor") {
            return None;
        }
        let mut inner_end = 0;
        let side = parser
            .parse_nested_block(|inner| -> Result<Self, cssparser::ParseError<()>> {
                let side = match inner.next()? {
                    Token::Ident(word) if word.eq_ignore_ascii_case("top") => Self::Top,
                    Token::Ident(word) if word.eq_ignore_ascii_case("center") => Self::Center,
                    Token::Ident(word) if word.eq_ignore_ascii_case("bottom") => Self::Bottom,
                    _ => return Err(inner.new_error_for_next_token()),
                };
                inner.expect_exhausted()?;
                inner.skip_whitespace();
                inner_end = inner.position().byte_index();
                Ok(side)
            })
            .ok()?;
        // CSS Syntax closes an unclosed function at EOF; require an explicit `)`
        // so serialized CSS cannot swallow following declarations.
        if text.as_bytes().get(inner_end) != Some(&b')') || !parser.is_exhausted() {
            return None;
        }
        Some(side)
    }

    /// Canonical CSS spelling for a browser with implicit-anchor support.
    pub fn css(&self) -> &'static str {
        match self {
            Self::Top => "anchor(top)",
            Self::Center => "anchor(center)",
            Self::Bottom => "anchor(bottom)",
        }
    }
}

/// Whether literal block anchor insets own a popover's placement.
pub fn uses_anchor(style: &StyleProps) -> bool {
    style.mask.has(StyleId::AnchorTop) || style.mask.has(StyleId::AnchorBottom)
}

#[cfg(test)]
#[path = "anchor_tests.rs"]
mod tests;
