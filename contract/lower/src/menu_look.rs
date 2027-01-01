//! How a menu stands and looks where the app's page draws it: on the web and Android. iOS, macOS,
//! Linux and Windows present a `role="menu"` popover as a menu of their own, so the same source
//! there needs nothing. A menu or an item with a look of its own gets none of these rows, and a menu
//! with a place of its own keeps that.

use crate::menu_rows::literal;
use crate::{Lowerer, IMPLIED};
use contract_syntax::{Attr, Expr, Node, Span};
use contract_types::{Scope, Ty};

type Rows = &'static [(&'static str, &'static str)];

/// Below the opener, from its leading edge, as an Android menu without a `position-area` of its
/// own that names a box (`CoreEngine::popover_area`).
const PLACE: Rows = &[("position-area", "block-end span-inline-end")];

/// Android moves a menu to the side that has room by itself.
const WEB_PLACE: Rows = &[(
    "position-try-fallbacks",
    "flip-block, flip-inline, flip-block flip-inline",
)];

/// The background is the host's own for a popover without one.
const MENU: Rows = &[
    ("width", "max-content"),
    ("max-width", "100%"),
    ("padding", "4px"),
    ("border", "1px solid -exact-separator"),
    ("border-radius", "12px"),
];

const ITEM: Rows = &[
    ("appearance", "none"),
    ("padding", "10px 12px"),
    ("border-radius", "8px"),
    ("text-align", "start"),
    (":hover background-color", "rgba(128, 128, 128, 0.18)"),
    (":active background-color", "rgba(128, 128, 128, 0.3)"),
];

/// The mark and the symbols of an item stand before its words.
const LINE: Rows = &[
    ("display", "flex"),
    ("align-items", "center"),
    ("gap", "8px"),
];

fn attrs_of(rows: Rows, span: Span) -> impl Iterator<Item = Attr> {
    rows.iter().map(move |(name, value)| Attr {
        name: (*name).into(),
        value: Expr::Str((*value).into(), span),
        span,
        written: IMPLIED,
    })
}

/// Whether the author gave the element a look beyond what `except` names.
fn styled(attrs: &[Attr], except: &[&str]) -> bool {
    attrs.iter().any(|a| {
        let name = a.name.as_str();
        !except.contains(&name)
            && (matches!(name, "class" | "style" | "buttonStyle")
                || name.starts_with([':', '-'])
                || crate::tags::style(name))
    })
}

const PLACED: &[&str] = &[
    "position-area",
    "position-try-fallbacks",
    "position",
    "inset",
    "inset-block",
    "inset-inline",
    "inset-inline-start",
    "inset-inline-end",
    "top",
    "right",
    "bottom",
    "left",
];

impl Lowerer<'_> {
    /// A menu's attributes and children with the look of a menu.
    pub(crate) fn menu_look(
        &self,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
        scope: &Scope,
    ) -> Option<(Vec<Attr>, Vec<Node>)> {
        let web = match self.cx.shortcut_platform {
            Some("web") => true,
            Some("android") => false,
            _ => return None,
        };
        // A `dialog` can open as a modal one too.
        let popover = tag != "dialog" && attrs.iter().any(|a| a.name == "popover");
        if !popover || literal(attrs, "role") != Some("menu") {
            return None;
        }
        // Rows of a class that this pass cannot read are refused where they are lowered.
        let class = self.class_rows(attrs).ok().flatten().map(|(_, rows)| rows);
        let mut said = class.iter().flatten().chain(attrs);
        let mut rows = Vec::new();
        if !said.any(|a| PLACED.contains(&a.name.as_str())) {
            rows.extend(attrs_of(PLACE, span));
            rows.extend(attrs_of(if web { WEB_PLACE } else { &[] }, span));
        }
        if !styled(attrs, &[PLACED, &["position-anchor", "margin"]].concat()) {
            rows.extend(attrs_of(MENU, span));
        }
        rows.extend(attrs.iter().cloned());
        let mut children = children.to_vec();
        self.menu_items(&mut children, scope);
        Some((rows, children))
    }

    fn menu_items(&self, nodes: &mut [Node], scope: &Scope) {
        for node in nodes {
            if let Node::Element {
                tag,
                attrs,
                children,
                span,
                instance,
                ..
            } = node
            {
                if tag == "button" && !styled(attrs, &["color", "font", "font-weight", "font-size"])
                {
                    let checked = (attrs.iter().rfind(|a| a.name == "aria-checked"))
                        .and_then(|a| self.menu_mark(&a.value, scope));
                    attrs.splice(0..0, attrs_of(ITEM, *span));
                    let drawn = |n: &Node| matches!(n, Node::Element { tag, .. } if tag == "image");
                    let symbols = children.iter().take_while(|n| drawn(n)).count();
                    if checked.is_some() || symbols > 0 {
                        attrs.splice(0..0, attrs_of(LINE, *span));
                        // A title over its subtitle.
                        if children.len() > symbols + 1 {
                            let words = children.split_off(symbols);
                            children.push(element(
                                "column",
                                Vec::new(),
                                vec![(crate::system_spacing::WRAPPER, Expr::Bool(true, *span))],
                                words,
                                *span,
                                *instance,
                            ));
                        }
                    }
                    if let Some(shown) = checked {
                        children.insert(0, mark(shown, *span, *instance));
                    }
                }
                if literal(attrs, "role") != Some("group")
                    || attrs.iter().any(|a| a.name == "popover")
                {
                    continue;
                }
            }
            for list in node.child_lists_mut() {
                self.menu_items(list, scope);
            }
        }
    }

    /// Whether the mark of an item shows, where the state is a boolean.
    fn menu_mark(&self, checked: &Expr, scope: &Scope) -> Option<Expr> {
        let shown = crate::values::aria_bool_literal(checked).unwrap_or_else(|| checked.clone());
        let ty = contract_types::infer(&shown, scope, &self.types.shapes);
        matches!(ty, Ok(Ty::Bool)).then_some(shown)
    }
}

/// `text "✓"`, which keeps its room while it does not show.
fn mark(shown: Expr, span: Span, instance: u32) -> Node {
    let shade = |opacity| Box::new(Expr::Number(opacity, span));
    let opacity = Expr::Ternary(Box::new(shown), shade(1.), shade(0.), span);
    let rows = vec![
        ("aria-hidden", Expr::Bool(true, span)),
        ("opacity", opacity),
    ];
    element(
        "text",
        vec![Expr::Str("✓".into(), span)],
        rows,
        Vec::new(),
        span,
        instance,
    )
}

fn element(
    tag: &str,
    positional: Vec<Expr>,
    attrs: Vec<(&str, Expr)>,
    children: Vec<Node>,
    span: Span,
    instance: u32,
) -> Node {
    let attr = |(name, value): (&str, Expr)| Attr {
        name: name.into(),
        value,
        span,
        written: IMPLIED,
    };
    Node::Element {
        tag: tag.into(),
        positional,
        attrs: attrs.into_iter().map(attr).collect(),
        children: children.into(),
        span,
        instance,
    }
}
