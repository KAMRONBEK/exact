//! What a tag that holds text may have as its children (LLP 1011.002 D1).

use super::*;

/// Refuses a child that is no run of `tag`, and an image in a text with columns.
pub(super) fn check(
    tag: &str,
    positional: &[Expr],
    expanded: &[Attr],
    vertical: Option<&Attr>,
    children: &[Node],
    shared: &crate::components::Compiled<'_>,
) -> Result<(), LowerError> {
    // Regions have no node of their own: a `for`, `if` or `match`
    // among a paragraph's runs produces only its runs (LLP 1011.002
    // D1), as a call of a shared component does. An image in the text is a
    // child of the paragraph or of a `text` in it.
    fn no_run<'n>(
        c: &'n Node,
        images: bool,
        shared: &crate::components::Compiled<'n>,
    ) -> Option<&'n Node> {
        let first = |view: &'n [Node]| view.iter().find_map(|c| no_run(c, images, shared));
        match c {
            Node::Element { tag, .. } => {
                let run = matches!(tag.as_str(), "text" | "strong" | "em" | "time")
                    || images && tag == "image";
                (!run).then_some(c)
            }
            Node::Use { name, .. } => shared.view(name).map_or(Some(c), first),
            Node::Children { .. } => Some(c),
            region => region.children().find_map(|c| no_run(c, images, shared)),
        }
    }
    // A `text` that holds runs, not a string or a `time` value.
    let paragraph =
        tags::paragraph(tag) && positional.is_empty() && !expanded.iter().any(|a| a.name == "text");
    // Columns lay a paragraph's lines out apart, which an image's
    // place is not read from (LLP 1011.002, "Not built").
    fn has_image(c: &Node, shared: &crate::components::Compiled<'_>) -> bool {
        match c {
            Node::Element { tag, .. } if tag == "image" => true,
            Node::Use { name, children, .. } => {
                let mut held = shared.view(name).into_iter().flatten().chain(children);
                held.any(|c| has_image(c, shared))
            }
            Node::Children { .. } => false,
            node => node.children().any(|c| has_image(c, shared)),
        }
    }
    let columns = vertical.or_else(|| {
        expanded
            .iter()
            .find(|a| matches!(a.name.as_str(), "columns" | "column-count" | "column-width"))
    });
    if let Some(a) = columns.filter(|_| children.iter().any(|c| has_image(c, shared))) {
        if a.name == "writing-mode" {
            return err(
                "lower-attr-tag",
                "Move the inline `image` outside the `text` or remove `writing-mode`.",
                a.span,
            );
        }
        return err(
            "lower-attr-tag",
            format!(
                "`{}`: a multi-column `text` holds no `image` in its text",
                a.name
            ),
            a.span,
        );
    }
    if let Some(bad) = children.iter().find_map(|c| no_run(c, paragraph, shared)) {
        return err(
            "lower-leaf-children",
            if paragraph {
                "a text paragraph holds `text`, `strong`, `em` or `time` runs and `image`s"
            } else {
                "this holds `text`, `strong`, `em` or `time` runs; an `image` is the child of a `text` that holds runs alone"
            },
            bad.span(),
        );
    }
    Ok(())
}

pub(super) struct Container {
    pub kind: NodeType,
    pub items: bool,
    pub words: Option<Words>,
}

pub(super) struct Words {
    rows: Vec<BindingsRow>,
    origins: Vec<Origin>,
}

impl Lowerer<'_> {
    /// CSS Flexbox §4 and Grid §6 give the words an anonymous item. A scrolling
    /// paragraph keeps its runs together inside the scrollport.
    pub(super) fn text_container(
        &mut self,
        (tag, node): (&str, NodeType),
        run: bool,
        attrs: &[Attr],
        bindings: &mut Vec<BindingsRow>,
        origins: &mut Option<Vec<Origin>>,
        (scope, locals): (&Scope, u16),
    ) -> Result<Option<Container>, LowerError> {
        if !self.cx.native_scene
            || self.cx.web_target
            || node != NodeType::Text
            || run
            || !matches!(tag, "text" | "p" | "strong" | "em")
        {
            return Ok(None);
        }
        let items = attrs
            .iter()
            .rfind(|a| a.name == "display")
            .is_some_and(|a| {
                roles::results(values::style_input(&a.value)).any(|e| {
                    ["flex", "inline-flex", "grid"]
                        .iter()
                        .any(|word| scroll_bounds::is_keyword(e, word))
                })
            });
        let kind = if crate::overflow::declared_scroll(attrs, false) {
            NodeType::ScrollView
        } else if items {
            NodeType::View
        } else {
            return Ok(None);
        };
        // Flex and grid supply an automatic minimum. A scrolling paragraph
        // needs its longest line unless text-fit shrinks it to the scrollport.
        let minimum = if items {
            None
        } else {
            let fit = attrs
                .iter()
                .rfind(|a| a.name == "text-fit")
                .map(|a| values::style_input(&a.value));
            match fit {
                Some(Expr::Str(s, _)) if !s.trim().eq_ignore_ascii_case("none") => None,
                None | Some(Expr::Str(..)) => Some(self.fixed(true, "min-content")),
                Some(value) => {
                    let at = value.span();
                    let none = Expr::Binary(
                        contract_syntax::BinOp::Eq,
                        Box::new(value.clone()),
                        Box::new(Expr::Str("none".into(), at)),
                        at,
                    );
                    let width = Expr::Ternary(
                        Box::new(none),
                        Box::new(Expr::Str("min-content".into(), at)),
                        Box::new(Expr::Str("auto".into(), at)),
                        at,
                    );
                    Some(self.expr_code(&width, scope, locals)?)
                }
            }
        };
        let words = self.take_words(bindings, origins, items, minimum);
        if words.is_none() {
            if let Some(a) = attrs.iter().find(|a| {
                matches!(
                    a.name.as_str(),
                    "markup" | "decorations" | "truncationchange" | "selectionchange" | "atompress"
                ) || tags::style_rows(&a.name, &a.value)
                    .iter()
                    .any(|id| *id != StyleId::UserSelect && paragraph_style(*id))
            }) {
                return err(
                    "lower-attr-tag",
                    format!("Move `{}` to the child that holds the words. Each child of a flex or grid text is a separate item.", a.name),
                    a.span,
                );
            }
        }
        Ok(Some(Container { kind, items, words }))
    }

    /// The authored box owns the identity and role. Its label inherits the
    /// font and colour and owns the rows that draw the paragraph.
    fn take_words(
        &mut self,
        bindings: &mut Vec<BindingsRow>,
        origins: &mut Option<Vec<Origin>>,
        items: bool,
        minimum: Option<Code>,
    ) -> Option<Words> {
        use exact_kernel_style::PropId;
        let mut words = Words {
            rows: Vec::new(),
            origins: Vec::new(),
        };
        // Hosts can clip a label at its frame even when its longest line contributes
        // to scrollable overflow.
        if let Some(width) = minimum {
            words
                .rows
                .push(style_row(StyleId::MinWidth, width, IMPLIED));
            if origins.is_some() {
                words.origins.push(Origin::Tag);
            }
        }
        let mut role = false;
        // Without words of its own, a flex or grid box keeps every row.
        let has_words = !items
            || bindings
                .iter()
                .any(|b| b.kind == BindingKind::Prop && b.id == PropId::Text as u16);
        for i in (0..bindings.len()).rev() {
            let b = &bindings[i];
            let on_words = if b.kind == BindingKind::Prop {
                role |= b.id == PropId::AccessibilityRole as u16;
                matches!(
                    PropId::from_wire(b.id),
                    Some(
                        PropId::Text
                            | PropId::TextReservation
                            | PropId::Markup
                            | PropId::Decorations
                            | PropId::DecorationStyles
                            | PropId::Atoms
                            | PropId::AtomStyles
                            | PropId::AtomFaces
                    )
                )
            } else {
                StyleId::from_bit(b.id.into()).is_some_and(paragraph_style)
            };
            if on_words && has_words {
                words.rows.push(bindings.remove(i));
                if let Some(all) = origins {
                    words.origins.push(all.remove(i));
                }
            }
        }
        // A host reads on the text itself that a line which shrinks never wraps.
        let style = |row: StyleId| {
            move |b: &&BindingsRow| b.kind == BindingKind::Style && b.id == row as u16
        };
        if words.rows.iter().any(|b| style(StyleId::Fit)(&b)) {
            if let Some(wrap) = bindings.iter().find(style(StyleId::WhiteSpace)) {
                words.rows.push(*wrap);
                if origins.is_some() {
                    words.origins.push(Origin::Tag);
                }
            }
        }
        words.rows.reverse();
        words.origins.reverse();
        if !role {
            bindings.push(prop_row(
                PropId::AccessibilityRole,
                self.fixed(false, "text"),
                IMPLIED,
            ));
            if let Some(all) = origins {
                all.push(Origin::Tag);
            }
        }
        has_words.then_some(words)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn word_node(
        &mut self,
        parent: NodesId,
        arm: Option<ArmsId>,
        words: Words,
        handlers: &[(EventKind, exact_plan::ActionsId, &[Code])],
        attrs: &[Attr],
        span: Span,
        instance: u32,
        competing: &BTreeSet<u16>,
    ) -> NodesId {
        let id = self.b.node(
            NodeType::Text as u8,
            Some(parent),
            arm,
            0,
            &words.rows,
            handlers,
            None,
        );
        if let Some(sites) = &mut self.sites {
            if let Some(authored) = &self.authored_choices {
                // A state has no row that draws the words.
                authored.record(
                    sites,
                    id,
                    self.b.plan(),
                    &words.rows,
                    &words.origins,
                    competing,
                    &[],
                    attrs.iter().find(|attr| attr.name == "class"),
                    &self.styles,
                );
            }
            sites.record_bindings(id, self.b.plan(), attrs, &words.rows, &words.origins);
            let mut site = sites::node_site(
                span,
                self.components.active_instance.unwrap_or(0) + instance,
                Some(parent.0),
                None,
                &words.rows,
                &words.origins,
                Vec::new(),
            );
            site.component_def = self.components.active_def;
            sites.nodes.push(site);
        }
        id
    }
}

pub(super) fn observes_words(event: EventKind) -> bool {
    matches!(
        event,
        EventKind::Selectionchange | EventKind::Truncationchange | EventKind::Atompress
    )
}

fn paragraph_style(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        TextDecorationLine
            | TextDecorationColor
            | TextOverflow
            | LineClamp
            | UserSelect
            | TextBoxTrim
            | Fit
            | AllowsTightening
            | ContentTransition
            | TextShadow
            | TextStrokeWidth
            | TextStrokeColor
    )
}
