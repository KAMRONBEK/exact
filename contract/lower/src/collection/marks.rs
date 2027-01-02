//! Fixed views around a virtualized list's keyed loop.
use super::*;

impl Lowerer<'_> {
    pub(super) fn window_body<'a>(
        &self,
        attrs: &[Attr],
        children: &'a [Node],
        span: Span,
    ) -> Result<&'a [Node], LowerError> {
        let body = contract_syntax::inline::window_body(children);
        if body.len() == children.len()
            || !matches!(body, [Node::Each { .. } | Node::Children { .. }])
        {
            return Ok(children);
        }
        if self.cx.refusing_host() == Some("tvos") {
            return err(
                "lower-collection-template",
                "tvOS cannot show a virtualized list with a fixed view. Use a root canvas with text and buttons in rows or columns.",
                span,
            );
        }
        if self.profile == crate::Profile::Terminal {
            return err(
                "lower-collection-template",
                "The terminal cannot place a fixed view beside a virtualized loop. Remove the view and use `reachstart` or `reachend` on the list to load rows.",
                span,
            );
        }
        if literal(attrs, "listStyle").and_then(string) != Some("none") {
            return err("lower-collection-template", "Fixed views beside a virtualized loop need listStyle=\"none\". In a grouped list put the header or footer in its section.", span);
        }
        for (name, reason) in [
            ("display", "horizontal strips"),
            ("direction", "an explicit direction such as right to left"),
            ("keep-mounted", "keep-mounted"),
        ] {
            if self.cx.web_target && name != "display" {
                continue;
            }
            if let Some(a) = literal(attrs, name) {
                return err("lower-collection-template", format!("Fixed views beside a virtualized loop do not support {reason}. Remove `{name}` or move the view outside the list."), a.span);
            }
        }
        if literal(attrs, "height").is_none()
            || attrs.iter().any(|a| {
                matches!(
                    a.name.as_str(),
                    "class" | "scroll-snap-type" | "bind" | "refresh" | "reorderdrop" | "role"
                )
            })
        {
            return err("lower-collection-template", "For a fixed view beside the loop, use a vertical list with `height` and `listStyle=\"none\"`. Remove class, display, scroll snapping, selection, refresh, reordering and role, or put the view outside the list.", span);
        }
        if !crate::scroll_bounds::has_height_limit(attrs.iter())
            && !crate::scroll_bounds::flex_bounds(attrs)
        {
            return err(
                "lower-collection-unbounded",
                "For a fixed view beside the loop, limit the height of the list. Give it a height such as `height=400` or move the view outside the list.",
                span,
            );
        }
        for n in children {
            if let Node::Element {
                attrs,
                children,
                span,
                ..
            } = n
            {
                if !self.cx.web_target {
                    for name in ["testId", "background-color"] {
                        if let Some(a) = literal(attrs, name) {
                            if string(a).is_none() {
                                return err("lower-collection-template", format!("Use a literal `{name}` on a fixed view beside the loop, or put the view in a row."), a.span);
                            }
                        }
                    }
                }
                let valid = children.is_empty()
                    && literal(attrs, "height")
                        .and_then(|a| numeric_literal(&a.value))
                        .is_some_and(|n| n > 0.)
                    && attrs.iter().all(|a| {
                        matches!(
                            a.name.as_str(),
                            "height" | "testId" | "background-color" | "intersect"
                        )
                    });
                if !valid {
                    return err("lower-collection-template", "Beside a virtualized loop use an empty `view` with a positive numeric height, optionally with `intersect`, `testId` and `background-color`. Move other content into a row.", *span);
                }
            }
        }
        Ok(body)
    }

    /// Check what a virtualized list draws: one loop of one element in normal flow.
    pub(crate) fn check_window_rows(
        &self,
        children: &[Node],
        span: Span,
    ) -> Result<(), LowerError> {
        let [Node::Each {
            var, index, body, ..
        }] = children
        else {
            return err(
                "lower-collection-template",
                "A virtualized list needs one direct `for`. Put conditional content inside a row or move it outside the list.",
                span,
            );
        };
        self.check_nested(body, false)?;
        let [Node::Element { tag, attrs, .. }] = body.as_slice() else {
            return err("lower-collection-template", "a `for` in a virtualized list needs exactly one element flow root (wrap conditional or multiple roots in column)", span);
        };
        if tag == "dialog" {
            return err(
                "lower-collection-flow",
                "a virtual row root must participate in normal flow",
                span,
            );
        }
        // An unknown class is the node's own refusal; here it has no rows.
        let mut expanded = attrs.clone();
        if let Some((_, rows)) = self.class_rows(attrs).ok().flatten() {
            expanded.extend(rows);
        }
        self.fold_margin_templates(&mut expanded);
        self.collection_flow(&expanded, attrs.len(), None, [Some(var), index.as_deref()])
    }
}
