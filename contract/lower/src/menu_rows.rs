//! Menu row positions and the `lower-menu-row-popover` note.
//! The note describes a row of a menu (`role="menu"`) whose `popovertarget`
//! names a popover that is no menu. exact3's menu rule opens it as if by the menu's own
//! invoker, so the menu closing as its row is chosen doesn't take it along: the note says
//! where it opens, and blames nothing. Only rows the source settles: literal ids, roles,
//! targets and actions (`commandfor` as well as `popovertarget`); a confirmation is the
//! platform's own.

use crate::labelled_by::untyped;
use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::inline::settled;
use contract_syntax::Nodes;
use contract_syntax::{Attr, Expanded, Expr, Node, Owner, Span, Stmt, UnOp};
use std::collections::{BTreeMap, BTreeSet};

fn has(attrs: &[Attr], name: &str) -> bool {
    attrs.iter().any(|a| a.name == name)
}

/// An attribute's value when it is a string literal (the last one written).
pub(crate) fn literal<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a str> {
    match attrs
        .iter()
        .rev()
        .find(|a| a.name == name)
        .map(|a| &a.value)
    {
        Some(Expr::Str(s, _)) => Some(s.as_str()),
        _ => None,
    }
}

/// A popover and its immediate sections can each supply native menu rows (LLP 1021 D3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parent {
    /// `role="menu"`, or a popover whose role is not known here.
    Menu,
    /// Any other popover.
    Popover,
    Section,
    Alert,
}

impl Parent {
    pub(crate) fn popover(self) -> bool {
        matches!(self, Self::Menu | Self::Popover)
    }

    /// Menu container state for this element's children, and the button context
    /// restriction (if any) inherited by its children.
    pub(crate) fn step(
        parent: Option<Self>,
        tag: &str,
        control: Option<&str>,
        button: bool,
        attrs: &[Attr],
    ) -> (Option<Self>, Option<&'static str>) {
        let next = if ((tag == "dialog" || has(attrs, "popover"))
            && literal(attrs, "role") == Some("alertdialog"))
            || (parent == Some(Self::Alert) && literal(attrs, "alertPart") == Some("actions"))
        {
            Some(Self::Alert)
        } else if has(attrs, "popover") {
            let panel = literal(attrs, "role").map_or(!has(attrs, "role"), |role| role != "menu");
            Some(if panel { Self::Popover } else { Self::Menu })
        } else if parent.is_some_and(Self::popover)
            && !button
            && literal(attrs, "role") == Some("group")
        {
            Some(Self::Section)
        } else {
            None
        };
        // A nested popover or section supplies its own rows; it is no row of its parent's.
        let menu_row =
            matches!(parent, Some(Self::Menu | Self::Popover | Self::Section)) && next.is_none();
        (
            next,
            crate::controls::button_context(tag, control, menu_row),
        )
    }
}

/// What a popover is, as far as its source says.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A literal `role="menu"`, or a confirmation (`alertdialog`, a `dialog`): the platform's own.
    Menu,
    /// No role, or a literal one of another kind: the rule's.
    Other,
    /// A role the source doesn't settle: no note.
    Unknown,
}

/// Each popover's literal id, and what it is.
fn popovers<'a>(nodes: impl Iterator<Item = &'a Node>, out: &mut BTreeMap<&'a str, Kind>) {
    for n in nodes {
        let Node::Element { tag, attrs, .. } = n else {
            continue;
        };
        if let (true, Some(id)) = (
            has(attrs, "popover") || tag == "dialog",
            literal(attrs, "id"),
        ) {
            let kind = match (tag.as_str(), has(attrs, "role"), literal(attrs, "role")) {
                ("dialog", ..) | (_, _, Some("menu" | "alertdialog")) => Kind::Menu,
                (_, false, _) | (_, true, Some(_)) => Kind::Other,
                (_, true, None) => Kind::Unknown,
            };
            // Two arms that say different things leave it unsettled.
            let settled = *out.entry(id).or_insert(kind);
            if settled != kind {
                out.insert(id, Kind::Unknown);
            }
        }
    }
}

/// The literal id a button opens, as HTML resolves its invocation:
/// `commandfor` with a showing `command` before `popovertarget` without
/// `hide`; none for a hide, a value the source doesn't settle, or neither.
fn opens(attrs: &[Attr]) -> Option<&str> {
    match opener(attrs, false)? {
        Expr::Str(id, _) => Some(id),
        _ => None,
    }
}

/// Notes describe definite openings. A list must also check each possible
/// opening when the command or its target depends on a condition.
pub(super) fn opener(attrs: &[Attr], possible: bool) -> Option<&Expr> {
    let value = |name: &str| {
        attrs
            .iter()
            .rfind(|a| a.name == name)
            .map(|a| untyped(&a.value))
    };
    let shows = |e: &Expr, command: bool| {
        let opens = |e: &Expr| match e {
            Expr::Str(v, _) if command => {
                v.eq_ignore_ascii_case("show-popover") || v.eq_ignore_ascii_case("toggle-popover")
            }
            Expr::Str(v, _) => !v.eq_ignore_ascii_case("hide"),
            _ => possible,
        };
        if possible {
            crate::roles::results(e).any(opens)
        } else {
            opens(e)
        }
    };
    // An empty `commandfor` names nothing, and HTML falls back to `popovertarget`.
    if let Some(target) = value("commandfor") {
        if !matches!(target, Expr::Str(s, _) if s.is_empty()) {
            return shows(value("command")?, true).then_some(target);
        }
    }
    let target = value("popovertarget")?;
    value("popovertargetaction")
        .is_none_or(|e| shows(e, false))
        .then_some(target)
}

/// The notes for `nodes`, the root's view.
pub(crate) fn notes(nodes: &[Node], repeats: &Repeats, out: &mut Vec<LowerError>) {
    let mut ids = BTreeMap::new();
    popovers(repeats.walk(nodes), &mut ids);
    // Only a popover makes a menu.
    if !ids.is_empty() {
        walk(nodes, false, &ids, &mut Once::new(repeats), out);
    }
}

fn walk(
    nodes: &[Node],
    in_menu: bool,
    ids: &BTreeMap<&str, Kind>,
    once: &mut Once<bool>,
    out: &mut Vec<LowerError>,
) {
    if !once.first(nodes, || in_menu) {
        return;
    }
    for n in nodes {
        match n {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                if let (true, "button", Some(target)) = (in_menu, tag.as_str(), opens(attrs)) {
                    if ids.get(target) == Some(&Kind::Other) {
                        out.push(LowerError {
                            id: "lower-menu-row-popover",
                            message: format!("note: this menu row's `{target}` opens from the menu's own invoker (the button that opened the menu, or the node its context menu opened on), not nested in the menu, so it stays open as the menu closes on choose, unless it is written inside the menu"),
                            span: n.span(),
                        });
                    }
                }
                let menu =
                    in_menu || has(attrs, "popover") && literal(attrs, "role") == Some("menu");
                walk(children, menu, ids, once, out);
            }
            node => {
                for list in node.child_lists() {
                    walk(list, in_menu, ids, once, out);
                }
            }
        }
    }
}

// Inlining erases the component boundary. Qualify colliding hint ids and their
// local references together before either host sees the flattened plan.
#[derive(Default)]
pub(crate) struct HintIds {
    declared: BTreeMap<String, bool>,
    /// The names to qualify in an attribute, and whether the arm is part of the name.
    local: BTreeMap<Span, BTreeMap<String, bool>>,
}

/// The attributes whose words are ids.
pub(crate) fn names_ids(attr: &str) -> bool {
    matches!(
        attr,
        "interestfor"
            | "id"
            | "aria-actions"
            | "aria-details"
            | "aria-describedby"
            | "aria-labelledby"
            | "aria-controls"
            | "aria-activedescendant"
            | "popovertarget"
            | "commandfor"
            | "list"
    )
}

impl HintIds {
    /// Collect the literal ids of the expanded view, once.
    pub(crate) fn declare(&mut self, view: &[Node]) {
        if !self.declared.is_empty() {
            return;
        }
        for node in Node::walk(view) {
            if let Node::Element { attrs, .. } = node {
                if let Some(id) = literal(attrs, "id") {
                    self.declared
                        .entry(id.into())
                        .and_modify(|duplicate| *duplicate = true)
                        .or_insert(false);
                }
            }
        }
    }

    pub(crate) fn repeated(&self, id: &str) -> bool {
        self.declared.get(id) == Some(&true)
    }

    pub(crate) fn qualify(&mut self, attr: Span, id: &str, by_arm: bool) {
        let names = self.local.entry(attr).or_default();
        names.insert(id.to_owned(), by_arm);
    }

    pub(crate) fn scoped(
        &self,
        attr: &Attr,
        instance: u32,
        arm: Option<exact_plan::ArmsId>,
    ) -> Option<Attr> {
        let names = self.local.get(&attr.span)?;
        let Expr::Str(value, span) = untyped(&attr.value) else {
            return None;
        };
        let mut words = Vec::new();
        for word in value.split_ascii_whitespace() {
            let mut id = word.to_owned();
            if let Some(&by_arm) = names.get(word) {
                let arm = arm.filter(|_| by_arm);
                id = format!("{word}@{instance}.{}", arm.map_or(0, |a| a.0 + 1));
                while self.declared.contains_key(&id) {
                    id.push('_');
                }
            }
            words.push(id);
        }
        Some(Attr {
            value: Expr::Str(words.join(" "), *span),
            ..attr.clone()
        })
    }
}

pub(crate) fn hint(attrs: &[Attr]) -> bool {
    match literal(attrs, "popover") {
        Some("hint") => true,
        Some("manual") => literal(attrs, "role") == Some("tooltip"),
        _ => false,
    }
}

/// UIKit has no hover panel. Only an explicit opener needs the popover in the scene.
#[derive(Default)]
pub(crate) struct IosHints {
    panels: BTreeMap<Span, BTreeSet<u32>>,
}

impl IosHints {
    pub(crate) fn apply(&self, view: &mut std::borrow::Cow<'_, [Node]>) {
        if !self.panels.is_empty() {
            self.filter(view.to_mut());
        }
    }

    fn filter(&self, nodes: &mut Vec<Node>) {
        nodes.retain_mut(|node| {
            if let Node::Element {
                attrs,
                span,
                instance,
                ..
            } = node
            {
                attrs.retain(|a| a.name != "interestfor");
                if let Some(copies) = self.panels.get(span) {
                    if !copies.contains(instance) {
                        return false;
                    }
                    if literal(attrs, "role") == Some("tooltip") {
                        attrs.retain(|a| a.name != "role");
                    }
                    // An explicit tap opens an ordinary panel with the authored dismissal rule.
                    if let Some(mode) = attrs.iter_mut().rfind(|a| a.name == "popover") {
                        if matches!(&mode.value, Expr::Str(s, _) if s == "hint") {
                            mode.value = Expr::Str("auto".into(), mode.value.span());
                        }
                    }
                }
            }
            for (body, _) in node.scoped_child_lists_mut() {
                self.filter(body);
            }
            true
        });
    }
}

#[derive(Default)]
struct Openers {
    targets: usize,
    buttons: Vec<Span>,
    show: bool,
    hide: bool,
}

// Unique ids are page-wide. An action or button naming a repeated id
// can only open the panel in its own component instance.
fn openers<'a>(ex: &'a Expanded, ids: &HintIds) -> BTreeMap<(u32, &'a str), Openers> {
    let mut opened = BTreeMap::<_, Openers>::new();
    let owner = |instance, id| if ids.repeated(id) { instance } else { 0 };
    for node in Node::walk(&ex.root.view) {
        let Node::Element {
            attrs, instance, ..
        } = node
        else {
            continue;
        };
        if let Some(id) = literal(attrs, "id") {
            opened
                .entry((owner(*instance, id), id))
                .or_default()
                .targets += 1;
        }
        if let Some(id) = opens(attrs) {
            let entry = opened.entry((owner(*instance, id), id)).or_default();
            entry.buttons.extend(
                attrs
                    .iter()
                    .filter(|a| matches!(a.name.as_str(), "commandfor" | "popovertarget"))
                    .map(|a| a.span),
            );
        }
    }
    for (action, &instance) in ex.root.actions.iter().zip(&ex.action_instances) {
        let mut pending = vec![action.body.as_slice()];
        while let Some(body) = pending.pop() {
            for stmt in body {
                pending.extend(stmt.blocks());
                let Stmt::Command { name, args, .. } = stmt else {
                    continue;
                };
                let Some(Expr::Str(id, _)) = args.first().map(untyped) else {
                    continue;
                };
                let entry = opened
                    .entry((owner(instance, id), id.as_str()))
                    .or_default();
                match name.as_str() {
                    "showPopover" | "togglePopover" => entry.show = true,
                    "hidePopover" => entry.hide = true,
                    _ => {}
                }
            }
        }
    }
    opened
}

/// The state or request that would lose its owning arm with the hint.
fn local_declaration<'a>(target: &Node, ex: &'a Expanded) -> Option<&'a str> {
    let tags: BTreeSet<_> = Node::walk(std::slice::from_ref(target))
        .filter_map(|node| match node {
            Node::Each { tag, .. }
            | Node::When { tag, .. }
            | Node::Match { tag, .. }
            | Node::MatchArms { tag, .. } => Some(*tag),
            _ => None,
        })
        .collect();
    if tags.is_empty() {
        return None;
    }
    let states = ex
        .root
        .states
        .iter()
        .zip(&ex.owners)
        .map(|(s, owner)| (&s.name, owner));
    let requests = ex.requests.iter().map(|(name, (owner, _))| (name, owner));
    states.chain(requests).find_map(|(name, owner)| {
        matches!(owner, Owner::Arm { tag, .. } if tags.contains(tag))
            .then(|| name.split('#').next().unwrap())
    })
}

/// An interest target must exist whenever its invoker does. Each arm and
/// keyed row has its own set of ids, even in a shared component body.
pub(crate) fn interest(
    ex: &Expanded,
    ids: &mut HintIds,
    cx: &mut crate::cx::LowerCx,
) -> Result<Option<Span>, LowerError> {
    let view = &ex.root.view[..];
    let platform = cx.shortcut_platform;
    if !Node::walk(view)
        .any(|n| matches!(n, Node::Element { attrs, .. } if has(attrs, "interestfor")))
    {
        return Ok(None);
    }
    ids.declare(view);
    let explicit = (platform == Some("ios")).then(|| openers(ex, ids));
    let mut scopes = vec![view];
    let mut first = None;
    while let Some(scope) = scopes.pop() {
        let mut pending: Vec<_> = scope.iter().collect();
        let mut targets = BTreeMap::new();
        let mut invokers = Vec::new();
        let mut local_openers = BTreeSet::new();
        let mut references = Vec::new();
        while let Some(node) = pending.pop() {
            if matches!(
                node,
                Node::Each { .. } | Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. }
            ) {
                scopes.extend(node.child_lists());
                continue;
            }
            pending.extend(node.child_lists().flatten());
            let Node::Element {
                tag,
                attrs,
                instance,
                ..
            } = node
            else {
                continue;
            };
            if explicit.is_some() {
                if let Some(id) = opens(attrs) {
                    local_openers.insert((instance, id));
                }
            }
            if let Some(id) = literal(attrs, "id") {
                targets
                    .entry((instance, id))
                    .and_modify(|unique| *unique = None)
                    .or_insert(hint(attrs).then_some(node));
            }
            for attr in attrs {
                if names_ids(&attr.name) {
                    if let Expr::Str(value, _) = &attr.value {
                        references.extend(
                            value
                                .split_ascii_whitespace()
                                .map(|name| ((instance, name), attr.span)),
                        );
                    }
                }
            }
            if let Some(attr) = attrs.iter().find(|a| a.name == "interestfor") {
                invokers.push((instance, tag, attr, literal(attrs, "aria-describedby")));
            }
        }
        let mut hints = BTreeMap::new();
        for (instance, tag, attr, description) in invokers {
            let name = match &attr.value {
                Expr::Str(id, _) if !id.is_empty() && !id.contains(char::is_whitespace) => {
                    Some(id.as_str())
                }
                _ => None,
            };
            let Some((name, target)) = name
                .filter(|_| matches!(tag.as_str(), "button" | "link"))
                .and_then(|id| Some((id, targets.get(&(instance, id)).copied().flatten()?)))
            else {
                let name = name.unwrap_or("tip");
                return crate::err(
                    "lower-attr-value",
                    format!(
                        r#"Write `interestfor="{name}"` on a button or link and give one popover in the same component, branch and row `id="{name}" popover="hint"`. Use matching literal ids."#
                    ),
                    attr.span,
                );
            };
            let mut qualify = ids.repeated(name);
            let mut by_arm = true;
            if let Some(open) = &explicit {
                let owner = if qualify { *instance } else { 0 };
                let entry = &open[&(owner, name)];
                qualify &= !entry.show && !entry.hide;
                by_arm = entry.targets > 1;
                let button = if by_arm {
                    local_openers.contains(&(instance, name))
                } else {
                    !entry.buttons.is_empty()
                };
                let copies = cx.ios_hints.panels.entry(target.span()).or_default();
                if entry.show || button {
                    copies.insert(*instance);
                    // Literal commands use the authored id. Buttons can follow a qualified id.
                    if qualify && !by_arm {
                        for &span in &entry.buttons {
                            ids.qualify(span, name, false);
                        }
                    }
                } else {
                    if entry.hide {
                        return crate::err("lower-attr-value", format!("iOS omits this `interestfor` hint. Remove `hidePopover(\"{name}\")` or add a button with `popovertarget=\"{name}\"` to open the panel."), target.span());
                    }
                    if let Some(local) = local_declaration(target, ex) {
                        return crate::err("lower-attr-value", format!("iOS leaves this `interestfor` hint out of the scene. Move the state or request `{local}` outside the hint and pass its value in."), target.span());
                    }
                }
            }
            if platform == Some("android") {
                for child in Node::walk(std::slice::from_ref(target)) {
                    if let Node::Element {
                        tag, attrs, span, ..
                    } = child
                    {
                        let text = matches!(tag.as_str(), "text" | "p" | "strong" | "em" | "time");
                        if !(text || matches!(tag.as_str(), "view" | "box" | "column" | "row"))
                            || ["press", "href", "tabindex", "contextmenu", "contextPopover"]
                                .iter()
                                .any(|key| has(attrs, key))
                        {
                            return crate::err("lower-attr-value", "Android hints show text only. Put text in the popover that `interestfor` names.", *span);
                        }
                    }
                }
            }
            let described =
                description.is_some_and(|ids| ids.split_ascii_whitespace().any(|id| id == name));
            if crate::labelled_by::describes(platform) && (described || platform == Some("android"))
            {
                match crate::a11y_merge::hint_text(target) {
                    Err(e) if described => return crate::err("lower-attr-value", "An `interestfor` description cannot read a `for` loop. Give the popover an `aria-label` for `aria-describedby`.", e.span),
                    Ok(text) if text.as_ref().is_none_or(|t| matches!(t, Expr::Str(s, _) if s.trim().is_empty())) =>
                        return crate::err("lower-attr-value", "Give the popover named by `interestfor` visible text or an `aria-label` that describes the control.", target.span()),
                    _ => {}
                }
            }
            first.get_or_insert(attr.span);
            if qualify {
                hints.insert((instance, name), by_arm);
            }
        }
        for (key, span) in references {
            if let Some(&by_arm) = hints.get(&key) {
                ids.qualify(span, key.1, by_arm);
            }
        }
    }
    Ok(first)
}

/// The boolean that `expr` names, and whether an odd number of `!` negates it. Inlining a
/// component can wrap its prop in a type or put a negated argument under another `!`.
fn indicator_condition(mut expr: &Expr) -> Option<(&str, bool)> {
    let mut negated = false;
    loop {
        match expr {
            Expr::Ident(name, _) => return Some((name, negated)),
            Expr::Typed(inner, ..) => expr = inner,
            Expr::Unary(UnOp::Not, inner, _) => {
                negated = !negated;
                expr = inner;
            }
            _ => return None,
        }
    }
}

/// Whether a branch that can show holds a node that takes the button's symbol slot.
fn shows_symbol(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element { tag, .. } if tag == "image" || tag == "progress" => true,
        Node::When {
            cond,
            then,
            otherwise,
            ..
        } => match settled(cond) {
            Some(true) => shows_symbol(then),
            Some(false) => shows_symbol(otherwise),
            None => shows_symbol(then) || shows_symbol(otherwise),
        },
        node => node.child_lists().any(shows_symbol),
    })
}

pub(super) const INDICATOR: &str = "-exact-menu-indicator";

impl crate::Lowerer<'_> {
    pub(super) fn menu_indicator(
        &self,
        a: &Attr,
        attrs: &[Attr],
        native: bool,
        children: &[Node],
        instance: u32,
    ) -> Result<Option<Vec<Node>>, LowerError> {
        let span = a.span;
        let refuse = |reason: &str| LowerError {
            id: "lower-attr-tag",
            message: format!("`{INDICATOR}` {reason}"),
            span,
        };
        if !matches!(self.cx.shortcut_platform, None | Some("ios" | "macos")) {
            return Err(refuse("requires iOS or macOS. Omit it on this host."));
        }
        let menu = opens(attrs).is_some_and(|id| {
            let mut targets = Node::walk(self.reveal_view)
                .filter_map(|node| match node {
                    Node::Element { attrs, .. } if literal(attrs, "id") == Some(id) => Some(attrs),
                    _ => None,
                })
                .peekable();
            targets.peek().is_some()
                && targets
                    .all(|attrs| has(attrs, "popover") && literal(attrs, "role") == Some("menu"))
        });
        if self.in_header || self.in_bottom_toolbar {
            return Err(refuse("needs a page button. Omit it in a native bar."));
        }
        if !native
            || !menu
            || matches!(
                self.menu_parent,
                Some(Parent::Menu | Parent::Section | Parent::Alert)
            )
            || has(attrs, "commandfor")
            || has(attrs, "contextPopover")
        {
            return Err(refuse("needs a native button whose popovertarget opens a popover with role=\"menu\". Omit the indicator on other buttons."));
        }
        let direction = attrs.iter().rev().find(|a| a.name == "flex-direction");
        if direction
            .and_then(|a| crate::controls::literals(&a.value))
            .is_some_and(|arms| arms.contains(&"column"))
        {
            return Err(refuse(
                r#"needs a horizontal button. Remove "column" from its flex-direction."#,
            ));
        }
        let visible = |e: &Expr| match e {
            Expr::Str(s, _) if s == "visible" => Ok(true),
            Expr::Str(s, _) if matches!(s.as_str(), "automatic" | "hidden") => Ok(false),
            _ => Err(refuse(
                "takes \"automatic\", \"visible\" or \"hidden\", or a choice of two.",
            )),
        };
        let (condition, yes, no) = match &a.value {
            Expr::Ternary(cond, t, f, _) => {
                let (yes, no) = (visible(t)?, visible(f)?);
                match settled(cond) {
                    Some(first) => (None, if first { yes } else { no }, false),
                    None => (Some(cond.as_ref()), yes, no),
                }
            }
            value => (None, visible(value)?, false),
        };
        if let Some(cond) = condition {
            if indicator_condition(cond).is_none() {
                return Err(refuse("does not accept compound conditions. Derive a boolean and use its name or its negation."));
            }
            if yes != no && has(attrs, "-exact-sizing-titles") {
                return Err(refuse("changes the button's symbol. Remove `-exact-sizing-titles` or use a fixed indicator."));
            }
        }
        if !yes && !no {
            return Ok(None);
        }
        // The native caption measures its symbol and gap together. Keep an icon-only
        // alternative in the same region so the button never has two symbols.
        let arrow = Node::Element {
            tag: "image".into(),
            positional: vec![Expr::Str("symbol:sf/chevron.down".into(), span)],
            attrs: Vec::new(),
            children: Nodes::new(),
            instance,
            span,
        };
        let mut face = children.to_vec();
        let check = |nodes: &[Node]| {
            if shows_symbol(nodes) {
                Err(refuse(
                    "uses the button's symbol. Show only text when the indicator is visible.",
                ))
            } else {
                Ok(())
            }
        };
        if let Some(cond) = condition.filter(|_| yes != no) {
            if let [Node::When {
                cond: branch,
                then,
                otherwise,
                ..
            }] = face.as_mut_slice()
            {
                if let Some(((_, invert), (_, reversed))) = indicator_condition(cond)
                    .zip(indicator_condition(branch))
                    .filter(|((x, _), (y, _))| x == y)
                {
                    let shown = if yes ^ invert ^ reversed {
                        then
                    } else {
                        otherwise
                    };
                    check(shown)?;
                    shown.push(arrow);
                    return Ok(Some(face));
                }
            }
            check(children)?;
            let (then, otherwise) = if yes {
                (vec![arrow], vec![])
            } else {
                (vec![], vec![arrow])
            };
            face.push(Node::When {
                // No authored slot can refer to this generated region.
                tag: u32::MAX,
                cond: cond.clone(),
                then: then.into(),
                otherwise: otherwise.into(),
                span,
            });
        } else {
            check(children)?;
            face.push(arrow);
        }
        Ok(Some(face))
    }
}
