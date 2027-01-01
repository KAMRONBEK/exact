use super::*;
use contract_syntax::Nodes;

/// Whether a section's `display` only shows or hides it: `"block"` or
/// `"none"`, written or chosen between, or unset (the side of a class choice
/// that sets none).
fn shown_or_hidden(value: &Expr) -> bool {
    match value {
        Expr::Str(v, _) => v == "block" || v == "none",
        Expr::None(_) => true,
        Expr::Ternary(_, yes, no, _) => shown_or_hidden(yes) && shown_or_hidden(no),
        Expr::Let { body, .. } => shown_or_hidden(body),
        _ => false,
    }
}

pub(super) fn section(
    list: inset::Sheet,
    node: &Node,
    position: Option<usize>,
    class: ClassRows<'_>,
    declaration_arms: &HashSet<(u32, u8)>,
) -> Result<Node, LowerError> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = node
    else {
        unreachable!("`over` passes elements")
    };
    let span = *span;
    let style = list.look.style;
    if tag != "section" {
        return err(
            "lower-grouped-list",
            format!("a grouped list holds `section`s, not `{tag}`: put rows in a `section`"),
            span,
        );
    }
    // LLP 1116.017 D3, before the label's check: copied only when one folds.
    let fold = |c: &Node| {
        (is(c, "header") || is(c, "footer"))
            .then(|| messages::fold_label(c, declaration_arms))
            .flatten()
    };
    let folded: Option<Vec<Node>> = children.iter().any(|c| fold(c).is_some()).then(|| {
        children
            .iter()
            .map(|c| fold(c).unwrap_or_else(|| c.clone()))
            .collect()
    });
    let children = folded.as_ref().unwrap_or(children);
    let head = children.iter().take_while(|c| is(c, "header")).count();
    let tail = children[head..]
        .iter()
        .rev()
        .take_while(|c| is(c, "footer"))
        .count();
    if head > 1 || tail > 1 {
        return err(
            "lower-grouped-list",
            "a section has at most one `header` and one `footer`",
            span,
        );
    }
    let (above, footers) = children.split_at(children.len() - tail);
    let (headers, rows) = above.split_at(head);
    let plain = style == "plain";
    let own = class.own(attrs);
    let classed = class
        .expand(&own)?
        .map(|(_, rows)| rows)
        .unwrap_or_default();
    let authored: Vec<_> = classed.iter().chain(own.iter()).cloned().collect();
    let authors = |side| authored.iter().any(|a| tags::rows(a).contains(&side));
    // The margin below a conditional footer, or below the rows without it, is an empty
    // box's: it collapses with the footer's own and through the section. An authored
    // margin of the section replaces both.
    let spaces = (!plain && tail == 1 && !authors(StyleId::MarginBottom)).then(|| {
        ["section-bottom-footer", list.gap("section-bottom")].map(|metric| Node::Element {
            tag: "view".into(),
            positional: Vec::new(),
            attrs: vec![m("margin-bottom", metric, span)],
            children: Nodes::new(),
            span,
            instance: *instance,
        })
    });
    let conditional = |labels: &[Node], spaces| {
        labels
            .first()
            .and_then(|label| messages::conditional_label(label, spaces, declaration_arms))
    };
    let header = conditional(headers, None);
    // `list_space` puts the extra space above the first bare card on the list,
    // outside the scope of a loop or condition that supplies the first section.
    if !list.windowed && list.look.compact && position.is_none() && header.is_some() {
        return err(
            "lower-grouped-list",
            "in a `compact` list that starts with a loop or condition, put a `text` in every case of the `header` or remove `compact`",
            headers[0].span(),
        );
    }
    // A pinned header must be the first child. A windowed section occupies a slot
    // where no margins collapse. In both cases the section chooses its own margin.
    let shown = |node: &Node, tag: &str, side: &str| {
        messages::label_shown(node, declaration_arms).ok_or_else(|| LowerError {
            id: "lower-grouped-list",
            message: format!("the section reads the condition that shows its `{tag}` to choose its margin: move that condition out of the component with its own `state`, `resource` or `mutation`, or set `margin-{side}` on the section"),
            span: node.span(),
        })
    };
    let boxes = spaces.as_ref().filter(|_| !list.windowed);
    let footer = conditional(footers, boxes);
    let moved = footer.is_some() && boxes.is_some();
    let footer_shown = if list.windowed && footer.is_some() && spaces.is_some() {
        let shown = shown(&footers[0], "footer", "bottom")?;
        // In a slot, a margin inside the section adds to the section's own.
        let spaced = Node::walk(footers).find_map(|node| match node {
            Node::Element { attrs, .. } => class
                .written(attrs)
                .into_iter()
                .find(|a| tags::rows(a).contains(&StyleId::MarginBottom)),
            _ => None,
        });
        if let Some(margin) = spaced {
            return err(
                "lower-grouped-list",
                "in a `virtualized` list, a `footer` that comes and goes leaves the space below it to its section: use `padding-bottom` in the `footer`, or set `margin-bottom` on the `section`",
                margin.span,
            );
        }
        Some(shown)
    } else {
        None
    };
    if let Some(stray) = rows.iter().find_map(stray_label) {
        return err(
            "lower-grouped-list",
            messages::stray_message(&stray),
            stray.span,
        );
    }
    // The space around a section is the platform's: UIKit opens an inset or
    // grouped list whose first section has no header with a deeper gap and
    // leaves none beside a header or a footer, whose own padding is the
    // space; the Mac's form spaces a header and a footer by the section. A
    // plain list's sections meet.
    let fixed_top = authored
        .iter()
        .any(|a| tags::rows(a).contains(&StyleId::MarginTop) && !crate::states::unset_in(&a.value));
    let mut sheet = if plain {
        vec![n("margin-top", 0.0, span), n("margin-bottom", 0.0, span)]
    } else {
        let margin = |side, count, shown, with, without| {
            let Some(shown) = shown else {
                return m(side, if count == 1 { with } else { without }, span);
            };
            let value = Expr::Ternary(
                Box::new(shown),
                Box::new(mv(with, span)),
                Box::new(mv(without, span)),
                span,
            );
            attr(side, value, span)
        };
        let header_shown = if header.is_some() && !fixed_top {
            if footer_shown.is_some() {
                return err(
                    "lower-grouped-list",
                    "when a `virtualized` section has both a conditional `header` and a conditional `footer`, set `margin-top` or `margin-bottom` on the `section` so adjacent slots can share the gap",
                    span,
                );
            }
            Some(shown(&headers[0], "header", "top")?)
        } else {
            None
        };
        let (with, without) = if position == Some(0) {
            ("section-top-header-first", "section-top-first")
        } else {
            ("section-top-header", list.gap("section-top"))
        };
        let bottom = if moved {
            n("margin-bottom", 0.0, span)
        } else {
            margin(
                "margin-bottom",
                tail,
                footer_shown,
                "section-bottom-footer",
                list.gap("section-bottom"),
            )
        };
        vec![
            margin("margin-top", head, header_shown, with, without),
            bottom,
            // Where a platform's form has a widest (the Mac's, centred),
            // the section is that wide at most; no row elsewhere.
            m("width", "section-width", span),
            m("max-width", "section-max-width", span),
            m("margin-left", "section-margin-inline", span),
            m("margin-right", "section-margin-inline", span),
        ]
    };
    if list.look.compact && position != Some(0) && !fixed_top && (head == 0 || header.is_some()) {
        sheet.push(m("padding-top", "compact-padding-top", span));
    }
    // `background-color="transparent"` on a section drops its card (§6.2), as
    // Signal's profile and conversation headers sit on the list's background
    // (UIKit's clear cell background). Only that literal: a coloured card or
    // a class's background would draw differently on iOS, which keeps the
    // system's card.
    let mut cardless = false;
    for a in own.iter().filter(|a| a.name == "background-color") {
        match &a.value {
            Expr::Str(v, _) if v == "transparent" => cardless = true,
            _ => {
                return err(
                    "lower-grouped-list",
                    "a section's `background-color` is the literal `\"transparent\"`, which drops its card; the system draws the card otherwise",
                    a.span,
                )
            }
        }
    }
    if cardless {
        // The section's own `background-color` goes, so it hides none of its class's.
        let rest = own.iter().filter(|a| a.name != "background-color");
        let rest: Vec<_> = rest.cloned().collect();
        let paints = |a: &Attr| {
            let rows = crate::anatomy::rows_of(a);
            let background = a.name == "backgroundMaterial"
                || rows.contains(&StyleId::BackgroundColor)
                || rows.contains(&StyleId::BackgroundImage);
            let mut values = Vec::new();
            crate::theme::leaves(&a.value, &mut Vec::new(), &mut values);
            background
                && !values.iter().all(|v| match v {
                    Expr::None(_) => true,
                    Expr::Str(v, _) => v == "transparent" || v == "none",
                    _ => false,
                })
        };
        let painted = class.classed(&rest).into_iter().find(paints);
        if let (Some(a), Some(c)) = (painted, own.iter().find(|a| a.name == "class")) {
            return err(
                "lower-grouped-list",
                format!(
                    "a section without its card takes no `{}` from its `class`: the background would show through",
                    a.name
                ),
                c.span,
            );
        }
    }
    // The platform lays a section out: UIKit's list draws its rows one
    // under another across the card, whatever the kernel would make of a
    // section laid out otherwise. What it draws of the section's own layout
    // is the space above and below it and whether it shows; its text styles
    // reach the rows as they do in any box.
    let shadows: Vec<_> = authored.iter().filter(|a| shadow::is_shadow(a)).collect();
    if cardless && !shadows.is_empty() {
        return err(
            "lower-grouped-list",
            "a section without its card takes no `box-shadow`: the shadow belongs to the card",
            shadows[0].span,
        );
    }
    let drawn = |a: &Attr, row: &StyleId| match row {
        StyleId::MarginTop | StyleId::MarginBottom => true,
        StyleId::Display => shown_or_hidden(&a.value),
        _ => !row.affects_layout() || row.affects_text() || row.inherited(),
    };
    if let Some(a) = own
        .iter()
        .chain(&classed)
        .find(|a| !tags::rows(a).iter().all(|row| drawn(a, row)))
    {
        return err(
            "lower-grouped-list",
            format!(
                "a grouped list's section is laid out by the platform, its rows one under another across the card, so its `{}` would place the rows where the native list cannot draw them; a section takes only `margin-top`, `margin-bottom` and `display=\"none\"` of its own layout: leave the rest to the list, or lay the rows out in a `column` of your own",
                a.name
            ),
            a.span,
        );
    }
    sheet.extend(
        attrs
            .iter()
            .filter(|a| a.name != "background-color")
            .filter(|a| !shadow::moves_to_card(a))
            .map(|a| {
                if !shadows.is_empty() && a.name == "transition" {
                    shadow::transition(a, false)
                } else {
                    a.clone()
                }
            }),
    );
    sheet.push(shadow::mark(false, span));
    // An inset list's card stands in from the list's edges. A grouped
    // list's runs edge to edge where the platform has that shape (UIKit's);
    // where it has one shape for both (the Mac's form), its inset and its
    // corners are the inset list's, and are no row elsewhere.
    let (edge, corner) = match style {
        "inset-grouped" => (
            Some("card-inset"),
            Some(("card-radius", "card-corner-shape")),
        ),
        "grouped" => (
            Some("edge-inset"),
            Some(("edge-radius", "edge-corner-shape")),
        ),
        _ => (None, None),
    };
    let margins = |edge, at| {
        [
            list.margin("margin-left", edge, at),
            list.margin("margin-right", edge, at),
        ]
    };
    let mut label = |node: &Node| {
        let Node::Element {
            tag,
            positional,
            attrs,
            children,
            span,
            instance,
        } = node
        else {
            unreachable!("a header or footer is an element")
        };
        if tag == "view" {
            return Ok(node.clone()); // The footer's spacing box.
        }
        let mut children = children.clone();
        let disclosure = style_disclosure(tag, &mut children);
        if !disclosure
            && !style_header_row(tag, &mut children)
            && !messages::text_label(tag, &children)
        {
            let (message, at) = messages::label(tag, &children, *span);
            return err("lower-grouped-list", message, at);
        }
        let footer = tag == "footer";
        let span = *span;
        let (font, ink, weight) = if list.heads(&children) {
            // The platform chooses the weight on the header. Keep strong's
            // semantics and let it inherit that weight in every branch.
            fn inherit(nodes: &mut [Node]) {
                for node in nodes {
                    if let Node::Element { attrs, span, .. } = node {
                        attrs.push(s("grouped-heading", "true", *span));
                    } else {
                        for branch in node.child_lists_mut() {
                            inherit(branch);
                        }
                    }
                }
            }
            inherit(&mut children);
            ("heading-font", "heading-color", "heading-weight")
        } else {
            ("header-font", "header-color", "header-weight")
        };
        let mut rows = vec![s("box-sizing", "border-box", span)];
        let card = |a: &Attr| {
            a.name == "margin-inline" && matches!(&a.value, Expr::Str(v, _) if v == "-exact-card")
        };
        if let Some(a) = attrs.iter().find(|a| card(a)) {
            let Some(edge) = edge.filter(|_| !list.look.sidebar) else {
                return err(
                    "lower-grouped-list",
                    r#"`margin-inline="-exact-card"` needs a section in an `inset-grouped` or `grouped` list. Remove the margin or change the list style."#,
                    a.span,
                );
            };
            rows.extend(margins(edge, a.span));
        } else {
            rows.extend([
                list.padding("padding-left", span),
                list.padding("padding-right", span),
            ]);
        }
        if disclosure {
            rows.push(s("display", "flex", span));
            rows.push(s("flex-direction", "column", span));
        }
        rows.extend(if footer {
            [
                m("padding-top", "footer-padding-top", span),
                m("padding-bottom", "footer-padding-bottom", span),
                m("font-size", "footer-font", span),
                s("color", SECONDARY, span),
            ]
        } else {
            [
                m("padding-top", "header-padding-top", span),
                m("padding-bottom", "header-padding-bottom", span),
                m("font-size", font, span),
                m("color", ink, span),
            ]
        });
        if !footer {
            rows.push(m("font-weight", weight, span));
        }
        rows.extend(attrs.iter().filter(|a| !card(a)).cloned());
        Ok(Node::Element {
            tag: tag.clone(),
            positional: positional.clone(),
            attrs: rows,
            children,
            span,
            instance: *instance,
        })
    };
    // Plain rows use the list's ground, as UIKit's plain cells and AppKit's table rows do.
    let mut group = vec![if cardless {
        s("background-color", "transparent", span)
    } else if style == "plain" {
        m("background-color", "ground-plain", span)
    } else {
        m("background-color", "card-fill", span)
    }];
    // An inset card's edge where the platform draws one (the web's, on the
    // page's own ground), and a grouped card's at its top and bottom.
    if style == "inset-grouped" && !cardless {
        let edge = [
            ("border-width", "card-edge-width"),
            ("border-style", "card-edge-style"),
        ];
        group.extend(edge.map(|(row, metric)| m(row, metric, span)));
        group.push(m("border-color", "separator", span));
    }
    if style == "grouped" && !cardless {
        group.extend([
            m("border-top-width", "edge-width", span),
            m("border-bottom-width", "edge-width", span),
            s("border-top-style", "solid", span),
            s("border-bottom-style", "solid", span),
            m("border-color", "separator", span),
        ]);
    }
    if let Some(edge) = edge {
        group.extend(margins(edge, span));
    }
    // No card, no card corners to clip a header image to; their curve is the platform's.
    if let Some((radius, shape)) = corner.filter(|_| !cardless) {
        group.extend([
            m("border-radius", radius, span),
            m("corner-shape", shape, span),
        ]);
    }
    // Where a platform's separator stands between two rows and takes no
    // height from either (the Mac's), the rows are that far apart and the
    // separator is drawn in the gap; no row elsewhere, where it is drawn at
    // the foot of the row above it.
    if !cardless {
        group.push(m("row-gap", "separator-gap", span));
    }
    if cardless {
        group.push(crate::system_spacing::wrapper(span));
    }
    group.push(s("overflow", "hidden", span));
    // The card casts the shadow; the section also contains its header and footer.
    if !shadows.is_empty() {
        group.extend(shadow::card(attrs, &authored));
        group.push(shadow::mark(true, span));
    }
    let class = ClassRows {
        follow: if cardless {
            Follow::Never
        } else {
            Follow::on(class.cx.and_then(|cx| cx.shortcut_platform), style)
        },
        ..class
    };
    let classed = |attrs: &[Attr]| class.classed(attrs);
    let mut styled = |n: &Node| {
        Ok(swipe_rows::grouped(n, &classed, &|n| {
            row(n, !cardless, class)
        }))
    };
    let body = rows
        .iter()
        .map(|r| over(r, &mut styled))
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    if let Some(h) = header.as_ref().or(headers.first()) {
        out.push(over(h, &mut label)?);
    }
    out.push(Node::Element {
        tag: "column".into(),
        positional: Vec::new(),
        attrs: group,
        children: body.into(),
        span,
        instance: *instance,
    });
    if let Some(f) = footer.as_ref().or(footers.first()) {
        out.push(over(f, &mut label)?);
    }
    Ok(Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: sheet,
        children: out.into(),
        span,
        instance: *instance,
    })
}

fn style_disclosure(tag: &str, children: &mut [Node]) -> bool {
    let [Node::Element {
        tag: button,
        attrs,
        span,
        ..
    }] = children
    else {
        return false;
    };
    if tag != "header"
        || button != "button"
        || !["aria-expanded", "press"]
            .iter()
            .all(|name| attrs.iter().any(|a| a.name == *name))
    {
        return false;
    }
    let span = *span;
    attrs.splice(
        ..0,
        [
            s("button-context", "grouped-list section header", span),
            n("min-height", 32.0, span),
            s("width", "100%", span),
            s("box-sizing", "border-box", span),
            s("text-align", "start", span),
            n("padding-inline-end", 32.0, span),
        ],
    );
    true
}

/// LLP 1263.004 D1. Only the title is a heading. Its sibling keeps its own role.
fn style_header_row(tag: &str, children: &mut [Node]) -> bool {
    let Some(Node::Element { attrs, span, .. }) = header_title(tag, children) else {
        return false;
    };
    attrs.push(s("grouped-heading", "true", *span));
    true
}

pub(super) fn header_title<'a>(tag: &str, children: &'a mut [Node]) -> Option<&'a mut Node> {
    let [Node::Element {
        tag: row, children, ..
    }] = children
    else {
        return None;
    };
    if tag != "header" || row != "row" {
        return None;
    }
    let [title, spacer, end] = children.as_mut_slice() else {
        return None;
    };
    if !is(title, "text") || !(is(end, "text") || is(end, "select") || is(end, "button")) {
        return None;
    }
    let Node::Element {
        tag,
        attrs,
        children,
        positional,
        ..
    } = spacer
    else {
        return None;
    };
    if tag != "box" || !children.is_empty() || !positional.is_empty() {
        return None;
    }
    let mut layout = attrs
        .iter()
        .filter(|a| !matches!(a.name.as_str(), "aria-hidden" | "testId"));
    let flex = layout.next()?;
    let one = matches!(flex.value, Expr::Number(1.0, _))
        || matches!(&flex.value, Expr::Str(v, _) if v=="1");
    (flex.name == "flex" && one && layout.next().is_none()).then_some(title)
}
