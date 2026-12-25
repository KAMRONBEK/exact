//! The terminal profile (LLP 1101 D2): a terminal entry is checked against
//! the schema's `terminal` column before it compiles, so a row a terminal
//! cannot draw is an error the author sees while writing, never a silent
//! degradation at run time.
//!
//! Each style row the schema marks `cell` takes lengths only in cells (`ch`
//! a column, `lh` a row), a percentage, `auto` or 0 (D3); `admit` and
//! `quantize` rows take what they take everywhere; a row with no mark is
//! refused. The tags a terminal draws nothing for are refused by name.

use super::CompileError;
use contract_lower::tags::{attr_valued, AttrTarget};
use contract_syntax::{Attr, Expr, File, Node, Span};
use cssparser::{ParseError, Parser, ParserInput, Token};
use exact_forma::Value;
use exact_kernel_style::style::{calc, cells, metrics::Column, scale, sides};
use exact_kernel_style::StyleId;
use std::collections::HashMap;
use std::sync::OnceLock;

/// How a terminal entry admits a style row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Lengths in cells only.
    Cell,
    /// As everywhere.
    Admit,
    /// Approximated by the host (colour depth, weight, border widths).
    Quantize,
}

/// The schema's `terminal` column, by row name.
fn column() -> &'static HashMap<String, Admission> {
    static COLUMN: OnceLock<HashMap<String, Admission>> = OnceLock::new();
    COLUMN.get_or_init(|| {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../kernel/tables/schema.json"))
                .expect("the schema is JSON");
        schema["styles"]
            .as_array()
            .expect("styles")
            .iter()
            .filter_map(|row| {
                let admission = match row["terminal"].as_str()? {
                    "cell" => Admission::Cell,
                    "admit" => Admission::Admit,
                    "quantize" => Admission::Quantize,
                    other => panic!("schema: unknown terminal admission {other:?}"),
                };
                Some((row["field"].as_str()?.to_string(), admission))
            })
            .collect()
    })
}

/// How a terminal entry admits a row; `None` is refused.
pub fn admission(row: StyleId) -> Option<Admission> {
    column().get(row.name()).copied()
}

/// Tags with no terminal form, and why.
fn refused_tag(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "canvas" => "a terminal has no canvas",
        "video" | "audio" => "a terminal plays no media",
        "iframe" => "a terminal embeds no page",
        "svg" => "a terminal draws no vector graphics",
        "picture" => "a terminal draws one image, not a set of sources: write `image` (kitty, iTerm2 or half-blocks, as the terminal allows)",
        _ => return None,
    })
}

fn refusal(id: &str, message: String, span: Span) -> CompileError {
    CompileError {
        pass: "terminal",
        id: id.into(),
        message,
        span,
        file: None,
        related: Box::new([]),
    }
}

/// Let the kernel check grammar, types and nesting limits. Inspect the
/// written units too, since a pair of pixel terms could have canceled.
fn cell_calculation(text: &str) -> bool {
    fn units<'i>(p: &mut Parser<'i, '_>) -> Result<(), ParseError<'i, ()>> {
        while let Ok(token) = p.next() {
            match token {
                Token::Dimension { unit, .. }
                    if !unit.eq_ignore_ascii_case("ch") && !unit.eq_ignore_ascii_case("lh") =>
                {
                    return Err(p.new_custom_error(()))
                }
                Token::Function(name)
                    if name.eq_ignore_ascii_case("env") || name.eq_ignore_ascii_case("var") =>
                {
                    return Err(p.new_custom_error(()))
                }
                Token::Function(_) | Token::ParenthesisBlock => p.parse_nested_block(units)?,
                _ => {}
            }
        }
        Ok(())
    }
    matches!(calc::parse(text), Ok(Some(_)))
        && units(&mut Parser::new(&mut ParserInput::new(text))).is_ok()
}

/// A literal or a folded length. Base names left in a folded expression
/// take their values from the terminal column.
fn literal_length(part: &str) -> bool {
    matches!(
        part,
        "0" | "auto" | "none" | "min-content" | "max-content" | "fit-content"
    ) || part.ends_with('%')
        || cells::parse(part).is_some()
        || scale::is_base(part)
        || (part.contains('(')
            && scale::substitute(part, Column::Terminal)
                .is_some_and(|text| cell_calculation(&text)))
}

struct Scope<'a> {
    styles: HashMap<&'a str, &'a [Attr]>,
    tokens: HashMap<&'a str, &'a [Value]>,
}

impl Scope<'_> {
    fn cell_length(&self, part: &str) -> bool {
        // Every axis combination must work, including overrides of base names.
        let cells = |values: &&[Value]| {
            values
                .iter()
                .all(|v| matches!(v, Value::Length(length) if literal_length(&length.css())))
        };
        if let Some(values) = self.tokens.get(part) {
            return cells(values);
        }
        literal_length(part)
            && scale::named_in(part)
                .iter()
                .all(|name| self.tokens.get(name).is_none_or(cells))
    }

    /// The literal lengths in `value` that are not in cells.
    fn non_cells(&self, value: &Expr, out: &mut Vec<String>) {
        match value {
            Expr::Typed(inner, ..) => self.non_cells(inner, out),
            Expr::Number(n, _) if *n != 0.0 => out.push(format!("{n}")),
            Expr::Str(text, _) => out.extend(
                sides::values(text)
                    .into_iter()
                    .filter(|p| !self.cell_length(p))
                    .map(str::to_string),
            ),
            Expr::Ternary(_, yes, no, _) => {
                self.non_cells(yes, out);
                self.non_cells(no, out);
            }
            _ => {}
        }
    }

    fn check_attrs(&self, tag: &str, attrs: &[Attr], errors: &mut Vec<CompileError>) {
        for a in attrs {
            let Some(AttrTarget::Styles(rows)) = attr_valued(&a.name, &a.value) else {
                continue;
            };
            for row in rows.iter() {
                match admission(*row) {
                    None => {
                        let instead = match row {
                            StyleId::Fit => ". A cell has one size: cut a long line off with `white-space=\"nowrap\" overflow=\"hidden\" text-overflow=\"ellipsis\"`",
                            _ => "",
                        };
                        errors.push(refusal(
                            "terminal-refused",
                            format!(
                                "`{}` on `{tag}`: a terminal entry cannot draw `{}`{instead}",
                                a.name,
                                row.name().replace('_', "-")
                            ),
                            a.span,
                        ));
                        break;
                    }
                    Some(Admission::Cell) => {
                        let mut bad = Vec::new();
                        self.non_cells(&a.value, &mut bad);
                        if let Some(first) = bad.first() {
                            errors.push(refusal(
                            "terminal-length",
                            format!(
                                "`{}={first}` on `{tag}`: a terminal length is in cells — `Nch` (columns), `Nlh` (rows), a percentage, `auto` or 0; a number is pixels",
                                a.name
                            ),
                            a.span,
                        ));
                            break;
                        }
                    }
                    Some(Admission::Admit | Admission::Quantize) => {}
                }
            }
        }
    }

    fn walk(&self, nodes: &[Node], errors: &mut Vec<CompileError>) {
        for n in Node::walk(nodes) {
            let Node::Element {
                tag, attrs, span, ..
            } = n
            else {
                continue;
            };
            if let Some(why) = refused_tag(tag) {
                errors.push(refusal(
                    "terminal-tag",
                    format!("`{tag}` in a terminal entry: {why}"),
                    *span,
                ));
            }
            // The ordinary compiler reports malformed or missing classes.
            if let Ok(Some((_, rows))) =
                contract_lower::style_class_rows(attrs, &|name| self.styles.get(name).copied(), &[])
            {
                self.check_attrs(tag, &rows, errors);
            }
            self.check_attrs(tag, attrs, errors);
        }
    }
}

/// Every refusal in a terminal entry, in source order.
pub(super) fn check(file: &File) -> Result<(), Vec<CompileError>> {
    contract_lower::check_collection_port(file).map_err(CompileError::from)?;
    let mut errors = Vec::new();
    // A caller can supply a pixel length where a component reads a prop.
    // Check its actual view, including only the fills it renders. Definitions
    // with no caller still need their literal declarations checked.
    let (expanded, _) = contract_syntax::inline::expand_typed(file);
    let design = contract_lower::lint_folding(file);
    let scope = Scope {
        styles: file
            .styles
            .iter()
            .filter(|s| s.params.is_empty())
            .map(|s| (s.name.as_str(), s.attrs.as_slice()))
            .collect(),
        tokens: design
            .iter()
            .flat_map(|d| &d.tokens)
            .map(|t| (t.name.as_str(), t.values.as_slice()))
            .collect(),
    };
    scope.walk(&expanded.root.view, &mut errors);
    let used: std::collections::HashSet<_> = expanded
        .instances
        .iter()
        .map(|instance| instance.component.as_str())
        .collect();
    for c in &file.components {
        if !used.contains(c.name.as_str()) {
            scope.walk(&c.view, &mut errors);
        }
    }
    let mut seen = std::collections::HashSet::new();
    errors.retain(|e| seen.insert((e.span, e.id.clone(), e.message.clone())));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(src: &str) -> Vec<String> {
        let file = contract_syntax::parse(src).expect("parses");
        check(&file)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    #[test]
    fn cells_pass_and_pixels_shadows_and_canvases_are_refused() {
        let ok = "component A\n  view\n    column padding=\"0 1ch\" gap=\"1lh\" width=\"50%\" min-height=0 color=\"#fff\" font-weight=700\n      text \"hi\" margin-left=\"auto\"\n";
        // The base scale's names are cells in the terminal's column (stage 11 B2).
        assert_eq!(ids("component A\n  view\n    column padding=\"space.lg\" gap=\"space.sm\"\n      text \"hi\"\n"), Vec::<String>::new());
        assert_eq!(ids(ok), Vec::<String>::new());
        let bad = "component A\n  view\n    column padding=16 box-shadow=\"0 1px #000\"\n      text \"hi\" font-size=20 margin=\"1lh 2px\"\n      canvas width=\"1ch\"\n";
        assert_eq!(
            ids(bad),
            [
                "terminal-length",
                "terminal-refused",
                "terminal-refused",
                "terminal-length",
                "terminal-tag"
            ]
        );
    }

    /// A windowed row's margin is a length before layout. A terminal's line is one row.
    #[test]
    fn a_windowed_row_takes_a_margin_in_lines() {
        let list = "component A\n  view\n    list virtualized=true height=\"10lh\" width=\"20ch\"\n      for x in range(40) key=x\n        column height=\"1lh\" margin-bottom=\"calc(1lh)\"\n          text `${x}`\n";
        crate::compile_terminal(list).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn every_admitted_row_names_a_schema_row() {
        assert!(column().len() >= 70, "the schema's terminal column is read");
        for name in column().keys() {
            assert!(StyleId::from_name(name).is_some(), "{name}");
        }
        assert_eq!(admission(StyleId::PaddingTop), Some(Admission::Cell));
        assert_eq!(admission(StyleId::BoxShadow), None);
    }
}
