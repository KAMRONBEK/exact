//! A heading's text style (LLP 1115 D3, LLP 1115.000 D12.2), and the font of a heading and of a
//! button's label in an app that Exact draws (LLP 1172.023.007 D4).

use contract_syntax::Node;
use exact_kernel_style::StyleId;
use exact_plan::BindingsRow;

/// How many texts are directly among an element's children, by the arm with the most. A button
/// with one has a label, and a button with more is a row or a card.
pub(crate) fn texts(nodes: &[Node]) -> usize {
    let one = |node: &Node| match node {
        Node::Element { tag, attrs, .. } => {
            usize::from(tag == "text" && !crate::drawn::is_subtitle(attrs))
        }
        Node::When {
            then, otherwise, ..
        } => texts(then).max(texts(otherwise)),
        Node::Match { some, none, .. } => texts(&some.1).max(texts(none)),
        Node::MatchArms { arms, .. } => {
            let arms = arms.iter().map(|arm| texts(&arm.body));
            arms.max().unwrap_or(0)
        }
        Node::Each { body, .. } => 2 * texts(body),
        Node::Let { body, .. } | Node::WithStyle { body, .. } => texts(body),
        _ => 0,
    };
    nodes.iter().map(one).sum()
}

impl crate::Lowerer<'_> {
    /// @ref LLP 1115 D3 — a heading takes its level's platform text style.
    /// iOS, macOS and Material keep its weight and leading. The web, neutral and
    /// terminal looks add title emphasis through metrics. Authored rows win.
    /// Literal level choices select their styles; other expressions use 2.
    pub(crate) fn heading_style(
        &mut self,
        tag: &str,
        attrs: &[contract_syntax::Attr],
        scope: &crate::Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<(), crate::LowerError> {
        use contract_syntax::Expr;
        if tag != "text" {
            return Ok(());
        }
        let role = attrs
            .iter()
            .rev()
            .find(|a| a.name == "role")
            .map(|a| &a.value);
        let heading = role.filter(|role| {
            crate::roles::results(role).any(|arm| match arm {
                Expr::Str(word, _) => word == "heading",
                Expr::None(_) => false,
                _ => true,
            })
        });
        let label = self.labels && !crate::drawn::is_subtitle(attrs);
        if heading.is_none() && !label {
            return Ok(());
        }
        // Release the text style when a computed role stops naming a heading.
        let implied = |value: Expr| match heading {
            Some(role) if !matches!(role, Expr::Str(..)) => {
                let span = role.span();
                let active = Expr::Binary(
                    contract_syntax::BinOp::Eq,
                    Box::new(role.clone()),
                    Box::new(Expr::Str("heading".into(), span)),
                    span,
                );
                Expr::choice(active, value, Expr::None(span), span)
            }
            _ => value,
        };
        // The platform draws a bar, an alert and a menu, with the text in them.
        if self.cx.drawn_controls && !self.in_header && self.menu_parent.is_none() {
            let title = if label || matches!(heading, Some(Expr::Str(..))) {
                self.fixed(true, "-exact-title")
            } else {
                self.expr_code(
                    &implied(Expr::Str("-exact-title".into(), Default::default())),
                    scope,
                    locals,
                )?
            };
            bindings.push(crate::style_row(StyleId::FontFamily, title, crate::IMPLIED));
        }
        if heading.is_none() {
            return Ok(());
        }
        let style = |level: f64| {
            let name = match level {
                1.0 => "title1",
                3.0 => "title3",
                n if n >= 4.0 => "headline",
                _ => "title2",
            };
            let weight = match name {
                "title1" | "title2" => Some("-exact-heading-title-weight"),
                "title3" => Some("-exact-heading-small-title-weight"),
                _ => None,
            };
            (name, weight)
        };
        // The level's literal leaves, each mapped; `None` when one is computed.
        fn leaves(e: &Expr, f: &dyn Fn(f64) -> Expr) -> Option<Expr> {
            Some(match e {
                Expr::Number(n, _) => f(*n),
                Expr::Str(v, _) => f(v.trim().parse().ok()?),
                Expr::Ternary(c, yes, no, span) => {
                    Expr::choice(c.clone(), leaves(yes, f)?, leaves(no, f)?, *span)
                }
                _ => return None,
            })
        }
        let level = attrs
            .iter()
            .find(|a| a.name == "aria-level")
            .map(|a| &a.value);
        // A fixed heading can be a navigation title, which requires an explicit
        // level. For a computed role the scene defaults to 2 only while it is a heading.
        if level.is_none() && matches!(heading, Some(Expr::Str(..))) {
            let expr = self.expr_code(&Expr::Number(2.0, Default::default()), scope, locals)?;
            let level = exact_kernel_style::PropId::AccessibilityHeadingLevel;
            bindings.push(crate::prop_row(level, expr, crate::IMPLIED));
        }
        let span = level.map_or_else(Default::default, |l| l.span());
        let two = Expr::Number(2.0, span);
        let level = level
            .filter(|l| leaves(l, &|_| two.clone()).is_some())
            .unwrap_or(&two);
        let size = leaves(level, &|n| {
            Expr::Str(format!("-exact-{}", style(n).0), span)
        })
        .expect("literal leaves");
        let mut weight = leaves(level, &|n| match style(n).1 {
            Some(w) => Expr::Str(w.into(), span),
            None => Expr::None(span),
        })
        .expect("literal leaves");
        // Keep the absence test separate from the heading level: a font's
        // match or let binding must not capture names in that level.
        fn font_absent(font: &Expr) -> Expr {
            let span = font.span();
            match font {
                Expr::None(_) => Expr::Bool(true, span),
                Expr::Ternary(cond, yes, no, tspan) => match (font_absent(yes), font_absent(no)) {
                    (Expr::Bool(a, _), Expr::Bool(b, _)) if a == b => Expr::Bool(a, span),
                    (yes, no) => Expr::choice(cond.clone(), yes, no, *tspan),
                },
                Expr::Match {
                    subject,
                    var,
                    some,
                    none,
                    span: mspan,
                } => match (font_absent(some), font_absent(none)) {
                    (Expr::Bool(a, _), Expr::Bool(b, _)) if a == b => Expr::Bool(a, span),
                    (some, none) => Expr::Match {
                        subject: subject.clone(),
                        var: var.clone(),
                        some: contract_syntax::Part::new(some),
                        none: contract_syntax::Part::new(none),
                        span: *mspan,
                    },
                },
                Expr::Let {
                    name,
                    value,
                    body,
                    span: lspan,
                } => match font_absent(body) {
                    b @ Expr::Bool(_, _) => b,
                    body => Expr::Let {
                        name: name.clone(),
                        value: value.clone(),
                        body: Box::new(body),
                        span: *lspan,
                    },
                },
                _ => Expr::Bool(false, span),
            }
        }
        if !matches!(weight, Expr::None(_)) {
            if let Some(font) = attrs.iter().rev().find(|a| a.name == "font") {
                weight = match font_absent(&font.value) {
                    Expr::Bool(false, _) => Expr::None(span),
                    Expr::Bool(true, _) => weight,
                    absent => Expr::choice(absent, weight, Expr::None(span), span),
                };
            }
        }
        let expr = self.expr_code(&implied(size), scope, locals)?;
        bindings.push(crate::style_row(StyleId::FontSize, expr, crate::IMPLIED));
        // The style is the heading's as a `font` shorthand names one: its
        // weight and leading beat an inherited one (LLP 1115.000 D12.2).
        let marked = self.expr_code(&implied(Expr::Bool(true, span)), scope, locals)?;
        bindings.push(crate::prop_row(
            exact_kernel_style::PropId::FontShorthand,
            marked,
            crate::IMPLIED,
        ));
        if !matches!(weight, Expr::None(_)) {
            let expr = self.expr_code(&implied(weight), scope, locals)?;
            bindings.push(crate::style_row(StyleId::FontWeight, expr, crate::IMPLIED));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "headings_tests.rs"]
mod tests;
