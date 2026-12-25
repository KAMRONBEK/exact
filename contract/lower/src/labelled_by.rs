//! Bind row titles when compiling a scene. HTML resolves the original ID list in the browser.
use crate::a11y_merge::{
    a11y_visibility, as_string_expr, join_two, mark_aria_hidden, A11yVisibility,
};
use contract_syntax::{Attr, BinOp, Expr, Node, Span};
use std::borrow::Cow;
use std::collections::BTreeMap;

impl crate::Lowerer<'_> {
    pub(super) fn scene_view<'n>(&self, nodes: &'n [Node]) -> Cow<'n, [Node]> {
        let has_reference = |node: &Node| match node {
            Node::Element { attrs, .. } => {
                matches!(attr(attrs, "aria-labelledby"), Some(Expr::Str(..)))
            }
            _ => false,
        };
        if self.cx.native_scene && Node::walk(nodes).any(has_reference) {
            let mut view = nodes.to_vec();
            bind(&mut view);
            Cow::Owned(view)
        } else {
            Cow::Borrowed(nodes)
        }
    }
}

fn attr<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a Expr> {
    attrs
        .iter()
        .rev()
        .find(|a| a.name == name)
        .map(|a| &a.value)
}

// A branch or repeated row has its own locals and copies of the IDs. Collect
// before binding so forward references work and a chain never follows a second ID.
fn bind(nodes: &mut [Node]) {
    fn collect<'a>(
        nodes: &'a mut [Node],
        titles: &mut BTreeMap<String, Option<Expr>>,
        controls: &mut Vec<(&'a mut Vec<Attr>, bool)>,
        in_label: bool,
    ) {
        for node in nodes {
            let Node::Element {
                tag,
                attrs,
                positional,
                children,
                ..
            } = node
            else {
                for body in node.child_lists_mut() {
                    bind(body);
                }
                continue;
            };
            let kind = crate::warnings::names::kind(tag, attrs);
            if let Some(Expr::Str(id, _)) = attr(attrs, "id") {
                let text = if kind.is_none()
                    && children.is_empty()
                    && crate::tags::tag(tag).and_then(|t| t.positional)
                        == Some(exact_kernel_style::PropId::Text)
                {
                    positional.first().map(|e| {
                        let content = flat(e);
                        match attr(attrs, "aria-label") {
                            Some(label) => fallback(flat(label), content),
                            None => content,
                        }
                    })
                } else {
                    None
                };
                titles
                    .entry(id.clone())
                    .and_modify(|t| *t = None)
                    .or_insert(text);
            }
            if kind.is_some() && matches!(attr(attrs, "aria-labelledby"), Some(Expr::Str(..))) {
                controls.push((attrs, in_label));
            }
            collect(children, titles, controls, in_label || tag == "label");
        }
    }
    let mut titles = BTreeMap::new();
    let mut controls = Vec::new();
    collect(nodes, &mut titles, &mut controls, false);
    for (attrs, in_label) in controls {
        let Some(Expr::Str(ids, span)) = attr(attrs, "aria-labelledby") else {
            continue;
        };
        let span = *span;
        let Some(parts) = ids
            .split_ascii_whitespace()
            .map(|id| titles.get(id)?.clone())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let Some(value) = parts.into_iter().reduce(|a, b| join_two(a, b, " ", span)) else {
            continue;
        };
        if matches!(&value, Expr::Str(s, _) if s.is_empty()) {
            continue;
        }
        // Keep an empty reference until the wrapping label can supply its title.
        // Elsewhere an absent string lets the scene read the current caption.
        if let Some(label) = attrs.iter_mut().rev().find(|a| a.name == "aria-label") {
            label.value = fallback(value, label.value.clone());
        } else {
            attrs.push(Attr {
                name: "aria-label".into(),
                value: if in_label {
                    value
                } else {
                    fallback(value, Expr::None(span))
                },
                span,
                written: false,
            });
        }
    }
}

fn fallback(value: Expr, other: Expr) -> Expr {
    if let Expr::Str(ref s, _) = value {
        return if s.is_empty() { other } else { value };
    }
    let span = value.span();
    let name = "$title".to_string();
    let title = Expr::Ident(name.clone(), span);
    let empty = Expr::Binary(
        BinOp::Eq,
        Box::new(title.clone()),
        Box::new(Expr::Str(String::new(), span)),
        span,
    );
    Expr::Let {
        name,
        value: Box::new(value),
        body: Box::new(Expr::Ternary(
            Box::new(empty),
            Box::new(other),
            Box::new(title),
            span,
        )),
        span,
    }
}

fn flat(e: &Expr) -> Expr {
    let span = e.span();
    match e {
        Expr::Str(s, _) => Expr::Str(
            s.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
            span,
        ),
        Expr::Ternary(test, a, b, _) => {
            Expr::Ternary(test.clone(), Box::new(flat(a)), Box::new(flat(b)), span)
        }
        _ => words(as_string_expr(e, span), span),
    }
}

fn words(mut text: Expr, span: Span) -> Expr {
    let string = |s: &str| Expr::Str(s.to_owned(), span);
    for space in ["\t", "\r", "\n", "\x0c"] {
        text = Expr::Call(
            "replaceAll".into(),
            vec![text, string(space), string(" ")],
            span,
        );
    }
    let list = Expr::Call("split".into(), vec![text, string(" ")], span);
    let word = "$word".to_string();
    let nonempty = Expr::Arrow {
        params: vec![word.clone()],
        body: Box::new(Expr::Binary(
            BinOp::Ne,
            Box::new(Expr::Ident(word, span)),
            Box::new(string("")),
            span,
        )),
        span,
    };
    let filtered = Expr::Call("filter".into(), vec![list, nonempty], span);
    Expr::Call("join".into(), vec![filtered, string(" ")], span)
}

const REMEDY: &str = "Give each setting a separate `label` containing its title and one control. Put links and buttons outside it.";

// Walk only the title and static containers. A select's choices never name it.
fn collect_label<'a>(
    nodes: &'a mut [Node],
    title: &mut Option<Expr>,
    control: &mut Option<&'a mut Vec<Attr>>,
    cx: &crate::cx::LowerCx,
) -> Result<(), crate::LowerError> {
    use crate::warnings::names::kind;
    for node in nodes {
        let Node::Element {
            tag,
            attrs,
            positional,
            children,
            span,
            ..
        } = node
        else {
            return crate::err("lower-attr-tag", REMEDY, node.span());
        };
        let span = *span;
        if crate::controls::labelable(tag) && kind(tag, attrs).is_some() {
            if control.is_some() {
                return crate::err(
                    "lower-attr-tag",
                    format!("Multiple controls in one label. {REMEDY}"),
                    span,
                );
            }
            if let Some(name) = contract_syntax::input_control(tag, attrs)
                .filter(|name| cx.android_target && *name != "checkbox")
            {
                return crate::err("lower-attr-tag", format!("Android cannot present a labeled `{name}` control. Use named buttons for the choices."), span);
            }
            *control = Some(attrs);
            continue;
        }
        if tag == "label"
            || kind(tag, attrs).is_some()
            || attrs
                .iter()
                .any(|a| matches!(a.name.as_str(), "press" | "href"))
        {
            return crate::err(
                "lower-attr-tag",
                format!("A label cannot contain `{tag}` here. {REMEDY}"),
                span,
            );
        }
        let visibility = a11y_visibility(attrs);
        let mut own = None;
        if tag == "text" && !matches!(visibility, A11yVisibility::Hidden) {
            own = positional.first().map(flat);
            if cx.native_scene {
                mark_aria_hidden(attrs, children, span);
            }
        }
        collect_label(children, &mut own, control, cx)?;
        let own = match (own, visibility) {
            (None, _) | (_, A11yVisibility::Hidden) => continue,
            (Some(text), A11yVisibility::Visible) => text,
            (Some(text), A11yVisibility::Conditional(shown)) => Expr::Ternary(
                Box::new(shown),
                Box::new(text),
                Box::new(Expr::Str(String::new(), span)),
                span,
            ),
        };
        *title = Some(match title.take() {
            Some(first) => join_two(first, own, " ", span),
            None => own,
        });
    }
    Ok(())
}

impl crate::Lowerer<'_> {
    pub(super) fn control_children(
        &self,
        tag: &str,
        control: Option<&str>,
        children: &[Node],
        span: Span,
    ) -> Result<Option<Vec<Node>>, crate::LowerError> {
        if tag != "label" {
            return Ok((control == Some("button"))
                .then(|| crate::grouped::unsheet(children))
                .flatten());
        }
        let mut children = children.to_vec();
        let (mut title, mut input) = (None, None);
        collect_label(&mut children, &mut title, &mut input, &self.cx)?;
        let (Some(title), Some(attrs)) = (title, input) else {
            return crate::err("lower-attr-tag", REMEDY, span);
        };
        if matches!(&title, Expr::Str(s, _) if s.is_empty()) {
            return crate::err(
                "lower-control-unnamed",
                "Give the `label` a nonempty text title.",
                span,
            );
        }
        if self.cx.native_scene {
            if let Some(label) = attrs.iter_mut().rev().find(|a| a.name == "aria-label") {
                label.value = fallback(flat(&label.value), title);
            } else {
                attrs.push(Attr {
                    name: "aria-label".into(),
                    value: title,
                    span,
                    written: false,
                });
            }
        }
        Ok(Some(children))
    }
}
