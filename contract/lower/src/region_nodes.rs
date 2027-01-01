//! Lowers the nodes that are no elements: calls, conditions, lists and matches.
use super::*;
use contract_syntax::Nodes;

impl Lowerer<'_> {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_other_node(
        &mut self,
        n: &Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
        svg_limit: Option<keyframes::Limit>,
    ) -> Result<(), LowerError> {
        match n {
            Node::Element { .. } => unreachable!("an element has a function of its own"),
            Node::Use {
                name,
                args,
                children,
                span,
            } => self.lower_component_use(
                name, args, children, *span, parent, arm, order, scope, locals, parent_tag,
            ),
            Node::Children { span } => self.lower_component_slot(*span, parent, arm, order),
            // An inlined editor keeps its state and mutation in the key's own arm.
            Node::Each {
                tag, body, span, ..
            } if n.is_keyed_use()
                && !self.sharing.mutation_arms.contains(tag)
                && !matches!(body.as_slice(), [Node::Use { span: call, .. }] if call == span) =>
            {
                if let Some((owner, card)) =
                    crate::components_inputs::text_menu_at(self.file, self.types, *span)
                {
                    let (owner, card) = (owner.declared_name(), card.declared_name());
                    return err(
                        "lower-component-key",
                        format!("`{owner}` takes an action from its caller and has selectable text with a `contextmenu=`. macOS decides from the menu's action, which can depend on the caller, whether to show the text's menu, so a call with `key=` cannot keep it. Write that text beside the action and pass it to `{card}` as `children`, or put the call in `for id in [selected] key=id:` without its own `key=`. Without a selection, set `user-select=\"none\"` on the text."),
                        *span,
                    );
                }
                err(
                    "lower-component-key",
                    "This call cannot keep a component frame for `key=`. Put the display in `for id in [selected] key=id:` and keep any task in the parent with `key=selected`.",
                    *span,
                )
            }
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => self.lower_when_node(
                *tag, cond, then, otherwise, *span, parent, arm, order, scope, locals, parent_tag,
                svg_limit,
            ),
            Node::Each {
                tag,
                var,
                index,
                list,
                key,
                body,
                span,
            } => self.lower_each_node(
                *tag,
                var,
                index.as_deref(),
                list,
                key,
                body,
                *span,
                parent,
                arm,
                order,
                scope,
                locals,
                parent_tag,
            ),
            Node::Match {
                tag,
                subject,
                some,
                none,
                span,
            } => self.lower_match_node(
                *tag, subject, some, none, *span, parent, arm, order, scope, locals, parent_tag,
            ),
            Node::MatchArms {
                tag,
                subject,
                outcome,
                arms,
                span,
            } => self.lower_match_arms(
                *tag,
                subject,
                outcome.as_deref(),
                arms,
                *span,
                parent,
                arm,
                order,
                scope,
                locals,
                parent_tag,
            ),
            Node::Let {
                name,
                value,
                body,
                span,
            } => {
                let mut next_order = order as usize;
                self.lower_let_node(
                    name,
                    value,
                    body,
                    *span,
                    parent,
                    arm,
                    &mut next_order,
                    scope,
                    locals,
                    parent_tag,
                )
            }
            Node::WithStyle { attrs, body, .. } => {
                let mut next_order = order as usize;
                self.lower_with_style_node(
                    attrs,
                    body,
                    parent,
                    arm,
                    &mut next_order,
                    scope,
                    locals,
                    parent_tag,
                )
            }
            Node::Empty(span) | Node::Section { span, .. } | Node::Slot { span, .. } => err(
                "lower-unexpanded-node",
                "pre-expansion vNext node survived into lowering",
                *span,
            ),
            Node::Hole(span) => err(
                "lower-typed-hole",
                "typed hole `?` cannot be lowered into a plan",
                *span,
            ),
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn lower_when_node(
        &mut self,
        tag: u32,
        cond: &Expr,
        then: &[Node],
        otherwise: &[Node],
        span: Span,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
        svg_limit: Option<keyframes::Limit>,
    ) -> Result<(), LowerError> {
        let (arm0, arm1, inner, prev_arm) = self.prepare_when(
            tag, cond, span, parent, arm, order, scope, locals, svg_limit,
        )?;
        let view = self.selects_view(cond).then(|| self.view_start());
        self.nodes_ordered(then, None, Some(arm0), &mut 0, &inner, locals, parent_tag);
        if let Some(old) = prev_arm {
            self.route_arm_name = old;
        }
        if let Some(start) = view {
            self.space_view(start, span);
        }
        self.nodes_ordered(
            otherwise,
            None,
            Some(arm1),
            &mut 0,
            &inner,
            locals,
            parent_tag,
        );
        Ok(())
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn lower_each_node(
        &mut self,
        tag: u32,
        var: &str,
        index: Option<&str>,
        list: &Expr,
        key: &Expr,
        body: &[Node],
        span: Span,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<(), LowerError> {
        let (arm0, inner, prev_entry) = self.prepare_each(
            tag, var, index, list, key, span, parent, arm, order, scope, locals,
        )?;
        let outer = self.list_actions.row.take();
        if !self.list_actions.actions.is_empty()
            && (self.row_depth == 1 && outer.is_none()
                || self.row_depth != 3 && parent_tag == Some("list"))
        {
            self.list_actions.row = Some((arm0, key.clone()));
        }
        let entries = self.enter_entries(var, list);
        self.nodes_ordered(body, None, Some(arm0), &mut 0, &inner, locals, parent_tag);
        if entries {
            self.leave_entries(var);
        }
        self.list_actions.row = outer;
        if let Some(old) = prev_entry {
            self.route_entry_var = old;
        }
        Ok(())
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn lower_match_node(
        &mut self,
        tag: u32,
        subject: &Expr,
        some: &(String, Nodes),
        none: &[Node],
        span: Span,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<(), LowerError> {
        let (arm0, arm1, some_scope, none_scope) = self.prepare_match(
            tag, subject, &some.0, span, parent, arm, order, scope, locals,
        )?;
        self.nodes_ordered(
            &some.1,
            None,
            Some(arm0),
            &mut 0,
            &some_scope,
            locals,
            parent_tag,
        );
        self.nodes_ordered(
            none,
            None,
            Some(arm1),
            &mut 0,
            &none_scope,
            locals,
            parent_tag,
        );
        Ok(())
    }
}
