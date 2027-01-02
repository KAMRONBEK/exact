//! The list chooses its sheet once, after class expansion (LLP 1245.000 S3).

use super::{err, is, m, metric, mv, n, s, Attr, Expr, LowerError, Node, Span, StyleId};

/// `listStyle`'s styles (LLP 1084 D2), UIKit's three list appearances.
const STYLES: [&str; 3] = ["inset-grouped", "grouped", "plain"];

/// What `listStyle` asks for: a style and the words after it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Look {
    pub style: &'static str,
    pub sidebar: bool,
    /// Less space between the sections, with the space beside a label as it is.
    pub compact: bool,
    /// Rows that keep to the readable width of their pane, where the platform has one.
    pub readable: bool,
}

pub(super) fn look(written: &str, span: Span, sidebars: bool) -> Result<Look, LowerError> {
    let refuse = |message: String| err("lower-grouped-list", message, span);
    let mut words = written.split_ascii_whitespace();
    let first = words.next().unwrap_or_default();
    let sidebar = first == "sidebar";
    if sidebar && words.next().is_some() {
        return refuse(r#"Write `listStyle="sidebar"` alone without modifiers."#.into());
    }
    let first = if sidebar { "inset-grouped" } else { first };
    let Some(style) = STYLES.into_iter().find(|style| *style == first) else {
        return refuse(format!(
            "`listStyle=\"{written}\"` is not a list style; styles: {}{} or `none` for rows of your own drawing",
            STYLES.join(", "), if sidebars { ", sidebar," } else { "," }
        ));
    };
    let mut look = Look {
        style,
        sidebar,
        compact: false,
        readable: false,
    };
    for word in words {
        let (asked, fits, remedy) = match word {
            "compact" => (
                &mut look.compact,
                style != "plain",
                "`compact` brings the sections of an `inset-grouped` or `grouped` list closer together, and a `plain` list has no space between them",
            ),
            "readable" => (
                &mut look.readable,
                style == "plain",
                "`readable` keeps the rows of a `plain` list to the readable width, and a card has margins of its own",
            ),
            _ => {
                return refuse(format!(
                    "`{word}` in `listStyle=\"{written}\"` is not a list style's word: write `compact` after `inset-grouped` or `grouped`, or `readable` after `plain`"
                ))
            }
        };
        if !fits {
            return refuse(format!("{remedy}: write `listStyle=\"{style}\"`"));
        }
        if std::mem::replace(asked, true) {
            return refuse(format!("write `{word}` once in `listStyle=\"{written}\"`"));
        }
    }
    Ok(look)
}

/// The margins a windowed section chooses according to its header or footer.
/// Only the sheet can write these names.
pub(crate) fn section_margins(value: &Expr) -> Option<[&Expr; 2]> {
    let Expr::Ternary(_, label, bare, _) = value else {
        return None;
    };
    let named = |e: &Expr, names: &[&str]| matches!(e, Expr::Str(v, _) if names.iter().any(|name| *v == metric(name)));
    (named(label, &["section-bottom-footer"])
        && named(bare, &["section-bottom", "compact-section-bottom"])
        || named(label, &["section-top-header"])
            && named(bare, &["section-top", "compact-section-top"]))
    .then_some([&**label, &**bare])
}

/// The space that a list itself leaves around its sections. A class or a media query that sets
/// none leaves it as it is.
pub(crate) fn list_space(look: Look, children: &[Node], span: Span) -> Vec<(StyleId, Expr)> {
    let mut space = Vec::new();
    if look.style == "plain" {
        return space;
    }
    // UIKit leaves space after the final footer, outside the section margins.
    space.push((StyleId::PaddingBottom, mv("list-bottom", span)));
    // No section made by a loop or a condition is known to be the first, so each has the compact
    // margin. The list then holds the rest of the space above the first card.
    let made = !matches!(children.first(), None | Some(Node::Element { .. }));
    if look.compact && made && !Node::walk(children).any(|n| is(n, "header")) {
        space.push((StyleId::PaddingTop, mv("compact-list-top", span)));
    }
    space
}

pub(crate) const CARD_INSET: &str = "cardInset";

#[derive(Clone, Copy)]
pub(crate) struct Sheet {
    pub look: Look,
    inset: Option<(f64, Span)>,
    /// The rows and labels of a Mac's source list ([`source_list`]).
    pub(super) source: bool,
    /// Its host puts each section in a slot of its own, where no margin collapses.
    pub(super) windowed: bool,
}

impl Sheet {
    /// The sheet of the list that a shared body puts around the `children` of its calls. The
    /// body admits no `cardInset` there.
    pub(crate) fn around_children(look: Look, host: Option<&str>, windowed: bool) -> Self {
        Self {
            look,
            inset: None,
            source: host == Some("macos") && look.sidebar,
            windowed,
        }
    }
}

pub(crate) fn sheet(
    tag: &str,
    attrs: &[Attr],
    host: Option<&str>,
) -> Result<Option<Sheet>, LowerError> {
    let sidebars = matches!(host, None | Some("ios" | "macos"));
    let look = super::looks_for(tag, attrs, sidebars)?;
    let source = host == Some("macos") && look.is_some_and(|look| look.sidebar);
    let style = look.map(|look| look.style);
    let windowed = crate::collection::is_virtual_list(tag, attrs);
    let mut inset = None;
    if let Some(a) = attrs.iter().rev().find(|a| a.name == CARD_INSET) {
        if !matches!(style, Some("inset-grouped" | "grouped")) {
            return err(
                "lower-grouped-list",
                "`cardInset` sets the side margins of section cards. Use `list listStyle=\"inset-grouped\"` or remove `cardInset`.",
                a.span,
            );
        }
        if matches!(&a.value, Expr::Str(value, _) if value == "automatic") {
            return Ok(look.map(|look| Sheet {
                look,
                inset: None,
                source,
                windowed,
            }));
        }
        let Some(value) =
            crate::values::numeric_literal(&a.value).filter(|v| *v >= 0. && v.is_finite())
        else {
            return err(
                "lower-grouped-list",
                "Write a nonnegative number literal such as `cardInset=8`, or use `cardInset=\"automatic\"` for platform margins.",
                a.span,
            );
        };
        inset = Some((value, a.span));
    }
    Ok(look.map(|look| Sheet {
        look,
        inset: inset.filter(|_| look.style == "inset-grouped"),
        source,
        windowed,
    }))
}

impl Look {
    /// The style and its words, for `exact inspect`. `None` for a style alone.
    pub(crate) fn variant(self) -> Option<&'static str> {
        match self.style {
            "inset-grouped" if self.compact => Some("inset-grouped compact"),
            "grouped" if self.compact => Some("grouped compact"),
            _ => self.readable.then_some("plain readable"),
        }
    }
}

/// Align the labels of a full-width list. Keep the row itself wide for presses and swipes.
pub(super) fn align(nodes: &mut [Node], inset: &str) {
    let insets = [
        "row-inset",
        "row-padding-end",
        "label-inset-plain",
        "swipe-padding",
        "button-padding-start",
        "button-padding-end",
    ]
    .map(metric);
    for node in nodes {
        if let Node::Element { tag, attrs, .. } = node {
            // A swiped disclosure already pads its summary and indents its body.
            if tag == "details" {
                attrs.retain(|a| a.name != "ua:padding-left");
            }
            for a in attrs.iter_mut().filter(|a| a.name.starts_with(super::MARK)) {
                if let Expr::Str(value, _) = &mut a.value {
                    if insets.contains(value) {
                        *value = inset.into();
                    }
                }
            }
        }
        for list in node.child_lists_mut() {
            align(list, inset);
        }
    }
}

/// AppKit source lists have no card, separator or disclosure.
pub(super) fn source_list(nodes: &mut [Node], chevron: &impl Fn(&Node) -> bool) {
    const SIZES: &[(&str, f64)] = &[
        ("separator-gap", 0.0),
        ("card-inset", 10.0),
        ("card-radius", 0.0),
        ("row-inset", 8.0),
        ("row-padding-end", 8.0),
        ("label-inset", 18.0),
        ("header-padding-bottom", 5.0),
        ("section-top-first", 10.0),
        ("section-top-header-first", 10.0),
        ("section-top", 13.0),
        ("section-top-header", 13.0),
        ("section-bottom", 0.0),
        ("section-bottom-footer", 0.0),
        ("symbol-gap", 0.0),
    ];
    fn sized(at: Span, small: f64, medium: f64, large: f64) -> Expr {
        let choose = |name: &str, value, other: Expr| {
            Expr::Ternary(
                Expr::Call(name.into(), Default::default(), at).into(),
                Expr::Number(value, at).into(),
                other.into(),
                at,
            )
        };
        let regular = choose("@sidebarLarge", large, Expr::Number(medium, at));
        choose("@sidebarSmall", small, regular)
    }
    fn resize(value: &mut Expr) {
        match value {
            Expr::Ternary(_, a, b, _) => {
                resize(a);
                resize(b);
                // The space around a label that comes and goes is one size, which a window needs.
                if let (Expr::Number(x, _), Expr::Number(y, _)) = (&**a, &**b) {
                    if x == y {
                        *value = (**a).clone();
                    }
                }
            }
            Expr::Str(name, span) => {
                if let Some((_, size)) = SIZES.iter().find(|(size, _)| *name == metric(size)) {
                    *value = Expr::Number(*size, *span);
                } else if ["cell-min-height", "row-min-height", "stack-min-height"]
                    .iter()
                    .any(|key| *name == metric(key))
                {
                    *value = sized(*span, 25., 32., 40.);
                } else if *name == metric("row-padding-block")
                    || *name == metric("stack-padding-block")
                {
                    *value = sized(*span, 5., 8., 10.);
                } else if *name == metric("symbol-width") {
                    *value = sized(*span, 16., 19., 24.);
                } else if *name == metric("symbol-height") {
                    *value = sized(*span, 14., 16., 20.);
                } else if *name == super::BODY {
                    *value = sized(*span, 11., 13., 15.);
                } else if *name == metric("card-fill") {
                    *name = "transparent".into();
                } else if *name == metric("header-font") {
                    *name = super::SUBHEADLINE.into();
                } else if *name == metric("header-color") {
                    *name = super::SECONDARY.into();
                }
            }
            _ => {}
        }
    }
    for node in nodes {
        if let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = node
        {
            attrs.retain(|a| a.name != super::SEPARATED);
            for a in attrs.iter_mut().filter(|a| a.name.starts_with(super::MARK)) {
                resize(&mut a.value);
            }
            // The selection says where the link leads.
            if tag == "link" && children.len() > 1 {
                children.pop_if(|last| super::actions::ends_in(last, chevron));
            }
        }
        for list in node.child_lists_mut() {
            source_list(list, chevron);
        }
    }
}

impl Sheet {
    /// The metric for a section's margin on a side without a label.
    pub(super) fn gap(self, side: &'static str) -> &'static str {
        match side {
            "section-top" if self.look.compact => "compact-section-top",
            "section-bottom" if self.look.compact => "compact-section-bottom",
            _ => side,
        }
    }

    /// Whether a label is a prominent heading. A plain list has none.
    pub(super) fn heads(self, label: &[Node]) -> bool {
        self.look.style != "plain" && super::messages::prominent(label)
    }

    pub(super) fn margin(self, side: &str, edge: &str, span: Span) -> Attr {
        match self.inset {
            Some((amount, source)) => n(side, amount, source),
            None => m(side, edge, span),
        }
    }

    pub(super) fn padding(self, side: &str, span: Span) -> Attr {
        if let Some((amount, source)) = self.inset {
            let value = exact_kernel_style::style::metrics::grouped_label(amount);
            return s(side, &value, source);
        }
        let edge = match self.look.style {
            "inset-grouped" => "label-inset",
            "grouped" => "label-inset-edge",
            _ => "label-inset-plain",
        };
        m(side, edge, span)
    }
}
