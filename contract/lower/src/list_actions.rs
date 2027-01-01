//! The press and its terminal send commit together. Only the runner can
//! settle the mutation. The view projects that outcome at the captured keys
//! in the originating list, even when a button has since been recycled.
use crate::{err, expr, prop_row, LowerError, Lowerer, IMPLIED};
use contract_syntax::{Attr, BinOp, Expr, MutationMode, Node, Span, Stmt};
use contract_types::{Scope, Ty};
use exact_kernel_style::PropId;
use exact_plan::{
    asm::Asm, ActionsId, ArmsId, BindingsRow, Code, MutationsId, Opcode, SlotsId, Stdlib, TypesId,
    Value,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const PENDING: &str = "@listPending";

#[derive(Default)]
pub(super) struct ListActions {
    /// Two copies of a component share their spans, so an element's copy is part of its key.
    pub captures: BTreeMap<(Span, u32), (ActionsId, Option<ArmsId>)>,
    // Without a menu binding the list selection supplies the component lifetime.
    unbound: Vec<(SlotsId, SlotsId)>,
    swipe_items: BTreeMap<(Span, u32), Vec<SwipeButton>>,
    /// The bound state and private capture share a component lifetime.
    pub targets: BTreeMap<(Span, u32), MenuTargets>,
    buttons: BTreeMap<(Span, u32), MenuButton>,
    /// The copy of the element that is being lowered.
    pub instance: u32,
    pub row: Option<(ArmsId, Expr)>,
    pub actions: BTreeMap<ActionsId, Invocation>,
}

pub(super) struct MenuTargets {
    pub state: SlotsId,
    capture: SlotsId,
    list: (Span, u32),
}

struct MenuButton {
    capture: SlotsId,
    context_only: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Invocation {
    target: SlotsId,
    ty: TypesId,
    pub(super) mutation: Option<MutationsId>,
}

impl Invocation {
    pub fn start(self, asm: &mut Asm) {
        asm.load_param(0)
            .field(0)
            .call(Stdlib::First)
            .simple(Opcode::Unwrap)
            .load_param(1);
        if self.mutation.is_none() {
            // Both Apple hosts clamp requests before the start to the closed
            // position. Alternate -0.25 and 0 so another synchronous press
            // moves the row again without an intervening pending frame. In a
            // right-to-left row -0.25 lies past the start, too little to see.
            asm.number(-0.25)
                .load_slot(self.target)
                .field(2)
                .simple(Opcode::Sub);
        }
        asm.record(self.ty).store_slot(self.target);
    }
}

impl Lowerer<'_> {
    pub(super) fn declare_list_action(
        &mut self,
        index: usize,
        writes: &mut Vec<SlotsId>,
    ) -> Result<Invocation, LowerError> {
        let action = &self.root.actions[index];
        let effects = action.effects();
        let mut sends = effects.iter().filter(|e| e.send);
        let send = sends.next();
        let invalid = send.is_some_and(|send| {
            sends.next().is_some()
                || !matches!(action.body.last(), Some(Stmt::Send { .. }))
                || self.root.mutations[self.mutation_names[send.target]].mode
                    != MutationMode::Newest
                || effects.iter().any(|e| !e.send && e.target == send.target)
                || self.root.actions.iter().enumerate().any(|(i, a)| {
                    i != index && a.effects().iter().any(|other| other.target == send.target)
                })
        });
        if invalid || self.has_local_effect(&action.body) {
            return err("lower-handler-type", format!("`{}` takes a `ListActionEvent`. Write one terminal `send` directly at the end of this action. Give it its own mutation. Omit `queue`, `parallel`, local effects and other writes to that mutation, or use a synchronous confirmation action.", action.name), action.span);
        }
        let mutation = send.map(|e| self.mutations[self.mutation_names[e.target]]);
        let sync = mutation.is_none();
        // A synchronous turn has no outstanding work. Its last target can be
        // shared across all confirmations, including two on the same row.
        if sync {
            if let Some(previous) = self
                .list_actions
                .actions
                .values()
                .find(|a| a.mutation.is_none())
            {
                writes.push(previous.target);
                return Ok(*previous);
            }
        }
        let record = if sync { "@list/confirmation" } else { "@list" };
        let ty = if let Some(&ty) = self.ty_ids.get(record) {
            ty
        } else {
            let key = self.ty_id(&Ty::String)?;
            let number = self.ty_id(&Ty::Number)?;
            let mut fields = vec![("key", key), ("list", number)];
            if sync {
                fields.push(("offset", number));
            }
            let ty = self.b.record(record, &fields);
            self.ty_ids.insert(record.into(), ty);
            ty
        };
        let mut init = Asm::new();
        init.str(self.b.str("")).number(-1.);
        if sync {
            init.number(0.);
        }
        init.record(ty);
        let empty = self.b.code(init);
        let name = if sync {
            "@list".into()
        } else {
            format!("@list/{}", action.name)
        };
        let target = self.b.slot(&name, ty, empty);
        if let Some(sites) = &mut self.sites {
            sites.list_action.get_or_insert(action.span);
            sites.slots.push(crate::Declared {
                name,
                ..sites.actions[index].clone()
            });
        }
        writes.push(target);
        Ok(Invocation {
            target,
            ty,
            mutation,
        })
    }

    pub(super) fn list_event(
        &mut self,
        tag: &str,
        ai: usize,
        span: Span,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<Vec<Code>, LowerError> {
        if let Some(button) = self
            .list_actions
            .buttons
            .get(&(span, self.list_actions.instance))
        {
            let slot = button.capture;
            let mut event = Asm::new();
            event.load_slot(slot).field(0);
            // Row presses carry a nonnegative arm. A menu carries the complement
            // of its snapshot slot until dispatch validates the mounted list.
            return Ok(vec![
                self.b.code(event),
                self.b.constant(&Value::Number(-1. - f64::from(slot.0))),
            ]);
        }
        let Some((list, key)) = self.list_actions.row.clone().filter(|_| {
            tag == "button" && self.list_actions.actions.contains_key(&self.actions[ai])
        }) else {
            return err("lower-handler-type", "Use a `ListActionEvent` on a button in a keyed list row, or in the `role=\"menu\"` that a `list` with `bind` names in `contextPopover`. Elsewhere, pass the key explicitly to an action taking a string.", span);
        };
        let mut asm = Asm::new();
        let ty = expr::compile(self, &mut asm, &key, scope, &mut locals)?;
        if !ty.is_string() {
            return err("lower-handler-type", "A `ListActionEvent` needs string keys. Use a string key or pass the row key to a button action explicitly.", span);
        }
        asm.list(1).record(self.ty_ids["ListActionEvent"]);
        Ok(vec![
            self.b.code(asm),
            self.b.constant(&Value::Number(list.0.into())),
        ])
    }

    fn invocation<'a>(&self, attrs: &'a [Attr]) -> Option<(&'a Attr, Invocation)> {
        let press = attrs.iter().rfind(|a| a.name == "press")?;
        let (_, _, i, _) = self.handler_target(press).ok()?;
        Some((press, *self.list_actions.actions.get(&self.actions[i])?))
    }

    fn targeted(
        &mut self,
        asm: &mut Asm,
        invocation: Invocation,
        list: f64,
        key: &Expr,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<(), LowerError> {
        let other = asm.label();
        let end = asm.label();
        asm.load_slot(invocation.target)
            .field(1)
            .number(list)
            .simple(Opcode::Eq)
            .jump_if_false(other);
        asm.load_slot(invocation.target).field(0);
        expr::compile(self, asm, key, scope, &mut locals)?;
        asm.simple(Opcode::Eq).jump(end);
        asm.place(other).bool(false).place(end);
        Ok(())
    }

    pub(super) fn list_button_attrs(&self, attrs: &[Attr]) -> Option<Vec<Attr>> {
        let (press, invocation) = self.invocation(attrs)?;
        let span = press.span;
        let menu = self
            .list_actions
            .buttons
            .get(&(span, self.list_actions.instance));
        let context_only = menu.is_some_and(|b| b.context_only);
        if !context_only
            && (invocation.mutation.is_none()
                || (self.list_actions.row.is_none() && menu.is_none()))
        {
            return None;
        }
        let mut rows = attrs.to_vec();
        if context_only {
            // The native menu presents this action. A row's separate VoiceOver
            // action would repeat the label and availability of the last opening.
            crate::a11y_merge::mark_aria_hidden(&mut rows, &[], span);
        }
        let Some(mutation) = invocation.mutation else {
            return Some(rows);
        };
        // A second send would retire the first request, even on another row.
        // A row variable can shadow the mutation name, so keep its resolved ID.
        let pending = Expr::Call(
            PENDING.into(),
            vec![Expr::Number(mutation.0.into(), span)].into(),
            span,
        );
        if let Some(a) = rows.iter_mut().rfind(|a| a.name == "disabled") {
            a.value = Expr::Binary(
                BinOp::Or,
                Box::new(pending),
                Box::new(a.value.clone()),
                span,
            );
        } else {
            rows.push(Attr {
                name: "disabled".into(),
                value: pending,
                written: IMPLIED,
                span,
            });
        }
        Some(rows)
    }

    pub(super) fn list_binding(
        &mut self,
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
        locals: u16,
    ) -> Result<Option<BindingsRow>, LowerError> {
        let Some((list, key)) = self.list_actions.row.clone() else {
            return Ok(None);
        };
        let Some(content) = attrs.iter().rfind(|a| a.name == "swipeContent") else {
            return Ok(None);
        };
        if crate::swipe_rows::closes_on_press(attrs) {
            return Ok(None);
        }
        let is_content = crate::swipe_rows::content_matcher(&content.value);
        let mut actions = BTreeMap::new();
        let mut stack: Vec<_> = children.iter().collect();
        while let Some(node) = stack.pop() {
            match node {
                Node::Each { .. } => continue,
                Node::Element { tag, attrs, .. } => {
                    if tag == "scroll" || tag == "list" || is_content(attrs) {
                        continue;
                    }
                    if tag == "button" {
                        if let Some((_, action)) = self.invocation(attrs) {
                            // Check a synchronous confirmation last so a settled
                            // write cannot hide its next close request.
                            actions.insert((action.mutation.is_none(), action.target.0), action);
                        }
                    }
                }
                _ => {}
            }
            stack.extend(node.children());
        }
        if actions.is_empty() {
            return Ok(None);
        }
        if let Some(a) = attrs.iter().rfind(|a| a.name == "scrollLeft") {
            return err("lower-handler-type", "Omit `scrollLeft` on a swipe row with a `ListActionEvent`. Its action closes the row when it finishes.", a.span);
        }
        let generated = attrs
            .iter()
            .any(|a| a.name == "swipeTrailing" && !a.written);
        let mut asm = Asm::new();
        let pending = asm.label();
        let end = asm.label();
        // The generated row tells UIKit to leave Delete revealed on release.
        if generated && actions.values().any(|a| a.mutation.is_some()) {
            asm.number(0.).simple(Opcode::Some);
        } else {
            asm.simple(Opcode::None);
        }
        // Keep the settled request on the stack until every matching action
        // has been checked. A pending write always takes precedence.
        for action in actions.values().copied() {
            let next = asm.label();
            self.targeted(&mut asm, action, list.0.into(), &key, scope, locals)?;
            asm.jump_if_false(next);
            if let Some(m) = action.mutation {
                self.mutation_read(&mut asm, m, Opcode::PendingMutation)
                    .simple(Opcode::Not)
                    .jump_if_false(pending);
                asm.simple(Opcode::Pop).number(0.);
            } else {
                asm.simple(Opcode::Pop).load_slot(action.target).field(2);
            }
            asm.simple(Opcode::Some).place(next);
        }
        asm.jump(end)
            .place(pending)
            .simple(Opcode::Pop)
            .simple(Opcode::None)
            .place(end);
        Ok(Some(prop_row(
            PropId::ScrollLeft,
            self.b.code(asm),
            IMPLIED,
        )))
    }
}

pub(super) struct SwipeButton {
    pub node: Node,
    pub refusal: Option<LowerError>,
}

// A button can be shared only if moving it to a row preserves what it reads.
// Keep the refusal on the candidate until a swipe actually asks for its ID.
#[derive(Clone, Default)]
struct MenuScope<'a> {
    locals: Vec<&'a str>,
    enclosing: Vec<&'a Node>,
    gated: bool,
    context_only: bool,
    depth: usize,
}

impl<'a> MenuScope<'a> {
    fn descend(&self, node: &'a Node, stack: &mut Vec<(&'a Node, Self)>) {
        let fieldset = matches!(node, Node::Element { tag, attrs, .. }
            if tag == "fieldset" && attrs.iter().any(|a| a.name == "disabled"));
        for (children, binds) in node.scoped_child_lists() {
            for (child, gated) in crate::fieldset::grouped(children, fieldset) {
                let mut inner = self.clone();
                if !matches!(node, Node::Let { .. } | Node::WithStyle { .. }) {
                    inner.depth += 1;
                }
                if gated || !fieldset {
                    inner.enclosing.push(node);
                }
                inner.gated |= gated;
                inner.locals.extend(binds.iter());
                stack.push((child, inner));
            }
        }
    }

    fn reads_targets(&self, lower: &Lowerer<'_>, scope: &Scope, target: &str, e: &Expr) -> bool {
        let mut names = lower.reads(e, scope).1;
        for node in self.enclosing.iter().rev() {
            if let Node::Let { name, value, .. } = node {
                if names.remove(name) {
                    names.extend(lower.reads(value, scope).1);
                }
            }
        }
        names.contains(target)
    }

    fn check_placement(&self, attrs: &[Attr], opener: Option<&Span>) -> Result<(), LowerError> {
        if !self.context_only {
            return Ok(());
        }
        if let Some(&span) = opener {
            return err(
                "lower-attr-value",
                "A menu that reads its `bind` keys opens on its list. Give any other `popovertarget` or `commandfor` opener a separate menu and name it with a literal id.",
                span,
            );
        }
        for a in attrs {
            match a.name.as_str() {
                "-exact-menu" if matches!(&a.value, Expr::Str(v, _) if v == "none") => continue,
                "aria-hidden"
                    if matches!(&a.value, Expr::Bool(true, _))
                        || matches!(&a.value, Expr::Str(v, _) if v == "true") =>
                {
                    continue
                }
                "-exact-menu" | "aria-keyshortcuts" | "aria-hidden" => {
                    return err(
                        "lower-attr-value",
                        format!("This button reads the context menu’s `bind` keys. Remove `{}` or put it on a button independent of those keys.", a.name),
                        a.span,
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn refusal(&self, button: &Node) -> Option<LowerError> {
        if self.context_only {
            return Some(LowerError {
                id: "lower-attr-value",
                message: "SwipeActions cannot share a button that reads the menu’s `bind` keys. Put a separate button beside the swipe content.".into(),
                span: button.span(),
            });
        }
        let read = Node::walk(std::slice::from_ref(button))
            .flat_map(Node::exprs)
            .find_map(|expr| {
                contract_syntax::first_free(expr, &|_, _| false, &mut |name| {
                    self.locals.contains(&name)
                })
            });
        if let Some((name, span)) = read {
            let written = name.split('#').next().unwrap();
            return Some(LowerError {
                id: "lower-attr-value",
                message: format!("SwipeActions cannot share a button that reads the local binding `{written}`. Use component state or a prop, or put a separate button beside the swipe content."),
                span,
            });
        }
        self.gated.then(|| LowerError {
            id: "lower-attr-value",
            message: "SwipeActions cannot share a menu button disabled by a fieldset. Move the menu outside the fieldset and put the disabled condition on the button.".into(),
            span: button.span(),
        })
    }
}

impl Lowerer<'_> {
    pub(super) fn swipe_items(&self, span: Span, instance: u32) -> &[SwipeButton] {
        self.list_actions
            .swipe_items
            .get(&(span, instance))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    // The list and its menu can be lowered in either order. Once both have
    // arms, check that a capture can reach the state from the list itself.
    pub(super) fn own_menu_captures(&mut self) -> Result<(), LowerError> {
        for &(capture, selection) in &self.list_actions.unbound {
            if let Some(owner) = self.b.plan().slot(selection).owner {
                self.b.set_slot_owner(capture, owner);
            }
        }
        for (&(span, _), menu) in &self.list_actions.targets {
            let Some(owner) = self.b.plan().slot(menu.state).owner else {
                continue;
            };
            let (_, origin) = self.list_actions.captures[&menu.list];
            if self.b.plan().frame_cut(origin, Some(owner)).is_none() {
                return err("lower-attr-type", "The list cannot reach the menu’s `bind` state. Put the list and menu together in the component that declares that state.", span);
            }
            self.b.set_slot_owner(menu.capture, owner);
        }
        Ok(())
    }

    fn menu_targets(
        &mut self,
        menu: &Node,
        capture: SlotsId,
        list: (Span, u32),
    ) -> Result<Option<SlotsId>, LowerError> {
        let Node::Element {
            attrs, instance, ..
        } = menu
        else {
            return Ok(None);
        };
        let Some(bind) = attrs.iter().find(|a| a.name == "bind") else {
            return Ok(None);
        };
        let invalid = || LowerError {
            id: "lower-attr-type",
            message: "Give each menu its own `string[]` state for `bind`.".into(),
            span: bind.span,
        };
        let Expr::Ident(name, _) = &bind.value else {
            return Err(invalid());
        };
        let Some(&Ok(i)) = self.slot_names.get(name.as_str()) else {
            return Err(invalid());
        };
        let target = self.slots[i];
        let strings = self.ty_id(&Ty::List(Box::new(Ty::String)))?;
        let targets = &mut self.list_actions.targets;
        if self.b.plan().slot(target).ty != strings
            || targets.values().any(|other| other.state == target)
        {
            return Err(invalid());
        }
        targets.insert(
            (bind.span, *instance),
            MenuTargets {
                state: target,
                capture,
                list,
            },
        );
        Ok(Some(target))
    }

    // A unique menu id can be used across components. When another element
    // shares its id, give the list menu and its references a local name on
    // both hosts, just as we do for accessibility actions.
    fn local_list_menus<'a>(&mut self, view: &'a [Node]) -> BTreeSet<(&'a str, u32)> {
        let elements = || {
            Node::walk(view).filter_map(|n| match n {
                Node::Element {
                    tag,
                    attrs,
                    instance,
                    ..
                } => Some((tag, attrs, *instance)),
                _ => None,
            })
        };
        let lists: BTreeSet<_> = elements()
            .filter(|(tag, attrs, _)| *tag == "list" && attrs.iter().any(|a| a.name == "bind"))
            .filter_map(|(_, attrs, instance)| {
                Some((crate::menus::literal(attrs, "contextPopover")?, instance))
            })
            .collect();
        let mut local = BTreeSet::new();
        for (_, attrs, instance) in elements() {
            if crate::menus::literal(attrs, "role") == Some("menu")
                && (attrs.iter().any(|a| a.name == "bind")
                    || crate::menus::literal(attrs, "id")
                        .is_some_and(|id| lists.contains(&(id, instance))))
            {
                self.hint_ids.declare(view);
                if let Some(id) =
                    crate::menus::literal(attrs, "id").filter(|id| self.hint_ids.repeated(id))
                {
                    local.insert((id, instance));
                }
            }
        }
        if !local.is_empty() {
            for (_, attrs, instance) in elements() {
                for a in attrs
                    .iter()
                    .filter(|a| a.name == "contextPopover" || crate::menu_rows::names_ids(&a.name))
                {
                    let Expr::Str(value, _) = &a.value else {
                        continue;
                    };
                    for id in value
                        .split_ascii_whitespace()
                        .filter(|id| local.contains(&(*id, instance)))
                    {
                        self.hint_ids.qualify(a.span, id, false);
                    }
                }
            }
        }
        local
    }

    // Resolve the popover before lowering either sibling. The menu can precede its list.
    pub(super) fn list_menus(&mut self, view: &[Node], scope: &Scope) -> Result<(), LowerError> {
        if self.list_actions.actions.is_empty() {
            return Ok(());
        }
        let local = self.local_list_menus(view);
        let owner = |id, instance| local.contains(&(id, instance)).then_some(instance);
        let mut nodes: Vec<_> = view.iter().map(|n| (n, MenuScope::default())).collect();
        let mut menus = BTreeMap::new();
        let mut lists = Vec::new();
        let mut openers = BTreeMap::new();
        let mut unknown_opener = None;
        while let Some((node, outer)) = nodes.pop() {
            outer.descend(node, &mut nodes);
            let Node::Element {
                tag,
                attrs,
                children,
                span,
                instance,
                ..
            } = node
            else {
                continue;
            };
            let literal = |name| crate::menus::literal(attrs, name);
            if let Some(target) = crate::menu_rows::opener(attrs, true) {
                crate::roles::literals(target, &mut |id, at| {
                    if let Some(id) = id {
                        openers.insert((id, owner(id, *instance)), at);
                    } else {
                        unknown_opener = Some(at);
                    }
                    Ok::<_, LowerError>(())
                })?;
            }
            if tag == "list" && attrs.iter().any(|a| a.name == "bind") {
                if let Some(menu) = literal("contextPopover") {
                    lists.push((menu, attrs, children, (*span, *instance)));
                }
            } else if literal("role") == Some("menu") {
                if let Some(id) = literal("id") {
                    let key = (id, owner(id, *instance));
                    if menus.insert(key, (node, attrs, outer)).is_some() && key.1.is_some() {
                        return err("lower-attr-value", format!("Two menus in this component use `{id}`. Give each list menu a unique id and use it in `contextPopover`."), *span);
                    }
                }
            }
        }
        for (name, attrs, children, site) in lists {
            let span = site.0;
            let key = (name, owner(name, site.1));
            let Some((menu, menu_attrs, outer)) = menus.get(&key) else {
                continue;
            };
            let [Node::Each { body, .. }] = children.as_slice() else {
                continue;
            };
            let [Node::Element {
                attrs: row,
                span: row_span,
                instance: row_instance,
                ..
            }] = body.as_slice()
            else {
                continue;
            };
            let binding = menu_attrs.iter().find_map(|a| match &a.value {
                Expr::Ident(target, _) if a.name == "bind" => Some(target),
                _ => None,
            });
            let reads_targets = |context: &MenuScope<'_>, e: &Expr| {
                binding.is_some_and(|name| context.reads_targets(self, scope, name, e))
            };
            let mut buttons = Vec::new();
            let mut candidates = Vec::new();
            let swipes = row.iter().any(|a| a.name == "swipeContent");
            let mut items = Vec::new();
            let mut outer = outer.clone();
            if binding.is_some() {
                let reads = |e: &Expr| reads_targets(&outer, e);
                outer.context_only = outer.enclosing.iter().any(|node| match node {
                    Node::Let { .. } => false,
                    Node::Element { attrs, .. } => attrs.iter().any(|a| {
                        matches!(
                            a.name.as_str(),
                            "disabled" | "display" | "aria-hidden" | "inert" | "visibility"
                        ) && reads(&a.value)
                    }),
                    _ => node.exprs().any(reads),
                }) || menu_attrs
                    .iter()
                    .any(|a| a.name != "bind" && reads(&a.value));
            }
            outer.descend(menu, &mut items);
            while let Some((node, mut context)) = items.pop() {
                if binding.is_some() && !matches!(node, Node::Let { .. }) {
                    context.context_only |= node.exprs().any(|e| reads_targets(&context, e));
                }
                if let Node::Element {
                    tag,
                    attrs,
                    instance,
                    children: content,
                    ..
                } = node
                {
                    if tag == "button" {
                        if binding.is_some() {
                            context.context_only |= Node::walk(content)
                                .flat_map(Node::exprs)
                                .any(|e| reads_targets(&context, e));
                            context.check_placement(
                                attrs,
                                openers.get(&key).or(unknown_opener.as_ref()),
                            )?;
                        }
                        if let Some((press, _)) = self.invocation(attrs) {
                            buttons.push(((press.span, *instance), context.context_only));
                            if swipes && crate::menus::literal(attrs, "id").is_some() {
                                let refusal = context.refusal(node);
                                if refusal.is_some() || context.depth == outer.depth + 1 {
                                    candidates.push(SwipeButton {
                                        node: node.clone(),
                                        refusal,
                                    });
                                }
                            }
                        }
                        continue;
                    }
                    if tag == "list" {
                        continue;
                    }
                }
                context.descend(node, &mut items);
            }
            if buttons.is_empty() {
                continue;
            }
            if !self
                .row_key(children, scope)
                .is_some_and(|key| key.is_string())
            {
                return err("lower-handler-type","A `ListActionEvent` in a menu needs string keys. Use a string key and bind the list to its string selection.",span);
            }
            if attrs.iter().chain(row).any(|a| a.name == "contextmenu")
                || row.iter().any(|a| a.name == "contextPopover")
            {
                return err("lower-handler-type","A `ListActionEvent` in the menu of a list takes its keys when the menu opens. Remove `contextmenu`, and write `contextPopover` on the list alone.",span);
            }
            if !candidates.is_empty() {
                self.list_actions
                    .swipe_items
                    .insert((*row_span, *row_instance), candidates);
            }
            let event = self.ty_ids["ListActionEvent"];
            let number = self.ty_id(&Ty::Number)?;
            let title = format!("@listMenu/{name}");
            let ty = self.b.record(
                &title,
                &[("event", event), ("slot", number), ("generation", number)],
            );
            let mut empty = Asm::new();
            empty
                .list(0)
                .record(event)
                .number(-1.)
                .number(-1.)
                .record(ty);
            let init = self.b.code(empty);
            let slot = self.b.slot(&title, ty, init);
            let mut capture = Asm::new();
            capture.load_param(0).store_slot(slot);
            let mut writes = vec![slot];
            if let Some(target) = self.menu_targets(menu, slot, site)? {
                // Project the opening without letting later state writes retarget a press.
                capture.load_param(0).field(0).field(0).store_slot(target);
                writes.push(target);
            } else if matches!(menu, Node::Element { instance, .. } if *instance == site.1) {
                if let Some(Expr::Ident(name, _)) =
                    attrs.iter().find(|a| a.name == "bind").map(|a| &a.value)
                {
                    if let Some(&Ok(i)) = self.slot_names.get(name.as_str()) {
                        self.list_actions.unbound.push((slot, self.slots[i]));
                    }
                }
            }
            let code = self.b.code(capture);
            let action = self.b.action(&title, &[("@listMenu", ty)], &writes, code);
            if let Some(sites) = &mut self.sites {
                let site = || crate::Declared {
                    name: title.clone(),
                    span,
                    instance: 0,
                    component: None,
                };
                sites.slots.push(site());
                sites.actions.push(site());
            }
            for site in [site, (*row_span, *row_instance)] {
                self.list_actions.captures.insert(site, (action, None));
            }
            for (button, context_only) in buttons {
                let command = MenuButton {
                    capture: slot,
                    context_only,
                };
                if self.list_actions.buttons.insert(button, command).is_some() {
                    return err(
                        "lower-handler-type",
                        "Two lists name this menu in `contextPopover`. Give each list with `bind` its own menu for a `ListActionEvent`.",
                        span,
                    );
                }
            }
        }
        Ok(())
    }
}
