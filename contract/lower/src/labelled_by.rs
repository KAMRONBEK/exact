//! Bind row titles and descriptions when compiling a scene. HTML resolves the original ID list
//! in the browser, and Linux and Windows resolve that of a description at run time.
use crate::a11y_merge::{
    a11y_visibility, as_string_expr, join_two, mark_aria_hidden, A11yVisibility,
};
use crate::button_spinner::{narrow_progress, spinner_as_image};
use crate::components_styles::free_names;
use crate::repeats::Repeats;
use contract_syntax::{Attr, BinOp, Component, Expanded, Expr, File, Node, Span, VisitSpans};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Whether an element in the view takes its name or its description from other elements.
pub(crate) fn has_reference(full: &Expanded, describes: bool) -> bool {
    crate::repeats::held(full).any(|node| refers(node, describes))
}

fn refers(node: &Node, describes: bool) -> bool {
    matches!(node, Node::Element { attrs, .. } if attr(attrs, "aria-labelledby").is_some()
        || describes && attr(attrs, "aria-describedby").is_some())
}

/// Whether the host reads a description from `aria-description` alone.
pub(crate) fn describes(platform: Option<&str>) -> bool {
    matches!(platform, Some("android" | "ios" | "macos"))
}

impl crate::Lowerer<'_> {
    pub(super) fn scene_view<'n>(&self, nodes: &'n [Node]) -> Cow<'n, [Node]> {
        let describes = describes(self.cx.shortcut_platform);
        let mut view = Cow::Borrowed(nodes);
        if self.cx.native_scene && Node::walk(nodes).any(|node| refers(node, describes)) {
            bind(
                view.to_mut(),
                0,
                &Place::new(),
                describes,
                None,
                &mut Vec::new(),
            );
        }
        self.cx.ios_hints.apply(&mut view);
        view
    }

    /// The components of `called` to expand, so that each control has the name it has on the
    /// expanded page. A body and the children of a call are lowered apart, so neither can name a
    /// control in the other, and a body sees the props of an ID and not the values of a call.
    pub(crate) fn labelled_apart(
        &self,
        called: &[Component],
        kept: &BTreeSet<&str>,
        full: &Expanded,
    ) -> BTreeSet<String> {
        let describes = describes(self.cx.shortcut_platform);
        if kept.is_empty() || !self.cx.native_scene || !has_reference(full, describes) {
            return BTreeSet::new();
        }
        Calls::read(called, kept, full, describes).apart
    }
}

/// Whether the title of a control, or another element with its ID, can be in a body that the type
/// pass left unexpanded. The control cannot: a component with an `aria-` attribute is always
/// expanded. The page has one call of such a component expanded, which shows the IDs that the body
/// writes, but not those that the other calls pass.
pub(crate) fn is_hidden(file: &File, full: &Expanded, describes: bool) -> bool {
    if full.unexpanded.is_empty() || !has_reference(full, describes) {
        return false;
    }
    let called = reached(file, &full.unexpanded);
    called.iter().any(|c| writes_id(c))
        && (passes_id(file, &called, &referenced(&full.root.view, describes))
            || Calls::read(&[], &BTreeSet::new(), full, describes).missing)
}

/// Whether a call of one of the components `called` can write one of these IDs: it passes one as a
/// literal, or an ID depends on a value that only the expanded page shows.
fn passes_id(file: &File, called: &[&Component], ids: &BTreeSet<&str>) -> bool {
    let writes: BTreeMap<_, _> = (called.iter())
        .map(|c| (c.name.as_str(), id_names(c)))
        .collect();
    (file.components.iter())
        .flat_map(|c| Node::walk(&c.view))
        .any(|node| {
            let Node::Use { name, args, .. } = node else {
                return false;
            };
            let props = writes.get(name.as_str());
            args.iter()
                .filter(|arg| props.is_some_and(|props| props.contains(&arg.name)))
                .any(|arg| match untyped(&arg.value) {
                    Expr::Str(id, _) => ids.contains(id.as_str()),
                    _ => true,
                })
        })
}

/// The names that an `id` in the body depends on.
fn id_names(c: &Component) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut next: Vec<_> = Node::walk(&c.view)
        .filter_map(|node| match node {
            Node::Element { attrs, .. } => attr(attrs, "id"),
            _ => None,
        })
        .collect();
    while let Some(value) = next.pop() {
        for name in free_names(value) {
            if !names.contains(&name) {
                next.extend(c.derives.iter().filter(|d| d.name == name).map(|d| &d.expr));
                names.insert(name);
            }
        }
    }
    names
}

/// The literal IDs that the elements in the view refer to.
fn referenced(nodes: &[Node], describes: bool) -> BTreeSet<&str> {
    Node::walk(nodes)
        .filter_map(|node| match node {
            Node::Element { attrs, .. } => Some(attrs),
            _ => None,
        })
        .flat_map(|attrs| {
            let described = attr(attrs, "aria-describedby").filter(|_| describes);
            attr(attrs, "aria-labelledby").into_iter().chain(described)
        })
        .filter_map(|e| match untyped(e) {
            Expr::Str(ids, _) => Some(ids.split_ascii_whitespace()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// These components and those that they call.
fn reached<'a>(file: &'a File, names: &BTreeSet<String>) -> Vec<&'a Component> {
    let find = |name: &str| file.components.iter().find(|c| c.name == name);
    let mut found: Vec<_> = names.iter().filter_map(|name| find(name)).collect();
    let mut next = 0;
    while let Some(c) = found.get(next) {
        next += 1;
        for node in Node::walk(&c.view) {
            if let Node::Use { name, .. } = node {
                if !found.iter().any(|c| c.name == *name) {
                    found.extend(find(name));
                }
            }
        }
    }
    found
}

/// Whether the component writes an `id`.
fn writes_id(c: &Component) -> bool {
    Node::walk(&c.view)
        .any(|node| matches!(node, Node::Element { attrs, .. } if attr(attrs, "id").is_some()))
}

/// The calls around an element that stay calls, outermost first: the component, which call of
/// it, and whether the element is one of its children.
type Place = Vec<(String, u32, bool)>;

/// What `bind` needs to find such calls in the expanded page.
struct Calls<'a> {
    kept: &'a BTreeSet<&'a str>,
    full: &'a Expanded,
    apart: BTreeSet<String>,
    /// Whether a control has a reference to an ID that is not beside it.
    missing: bool,
    /// How many calls that the type pass left unexpanded were read.
    unexpanded: u32,
}

/// An element with the ID that a reference names.
#[derive(Clone)]
struct Title {
    text: Option<Expr>,
    hint: bool,
    control: bool,
    place: Place,
    span: Span,
}

/// The reference of one control.
struct Link {
    /// The control and the attribute that takes the texts.
    control: (Span, &'static str),
    place: Place,
    /// For each ID of the reference, its elements.
    ids: Vec<Vec<Title>>,
}

impl Link {
    /// The titles that give the text, in order. An ID of two elements names neither. Part of a
    /// name can mislead, but each text of a description helps without the others.
    fn titles(&self) -> Vec<&Title> {
        let mut known: Vec<_> = (self.ids.iter())
            .map(|titles| match &titles[..] {
                [title] => title.text.is_some().then_some(title),
                _ => None,
            })
            .collect();
        if self.control.1 == "aria-description" {
            known.retain(Option::is_some);
        }
        known.into_iter().collect::<Option<_>>().unwrap_or_default()
    }

    fn spans(&self) -> Vec<Span> {
        self.titles().iter().map(|title| title.span).collect()
    }
}

impl<'a> Calls<'a> {
    fn read(
        called: &[Component],
        kept: &'a BTreeSet<&'a str>,
        full: &'a Expanded,
        describes: bool,
    ) -> Self {
        let mut calls = Calls {
            kept,
            full,
            apart: BTreeSet::new(),
            missing: false,
            unexpanded: 0,
        };
        let page = Place::new();
        let (mut view, mut links) = (full.root.view.clone(), Vec::new());
        bind(&mut view, 0, &page, describes, Some(&mut calls), &mut links);
        let mut bodies: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for c in called.iter().filter(|c| kept.contains(c.name.as_str())) {
            let (mut view, mut links) = (c.view.clone(), Vec::new());
            bind(&mut view, 0, &page, describes, None, &mut links);
            for link in links {
                let body = bodies.entry((c.name.as_str(), link.control)).or_default();
                body.push(link.spans());
            }
        }
        for link in &links {
            calls.missing |= link.ids.iter().any(Vec::is_empty);
            let apart: Vec<_> = (link.ids.iter())
                .filter(|titles| titles.len() > 1 || titles.iter().any(|t| t.text.is_some()))
                .flatten()
                .filter(|title| title.place != link.place)
                .collect();
            for title in &apart {
                calls.join(&title.place, &link.place);
            }
            let body = link.place.iter().rev().find(|(_, _, child)| !child);
            if let (true, Some((name, ..))) = (apart.is_empty(), body) {
                let known = bodies.get(&(name.as_str(), link.control));
                if known.is_some_and(|known| known.iter().any(|k| *k != link.spans())) {
                    calls.apart.insert(name.clone());
                }
            }
        }
        calls
    }

    /// The place of an element of the instance `to` in one of the instance `from` at `place`.
    fn place(&self, place: &Place, from: u32, to: u32) -> Place {
        let mut place = place.clone();
        if from != to {
            let instance = |at: u32| &self.full.instances[at as usize];
            let up = |at| std::iter::successors(Some(at), |&at| instance(at).parent);
            let (left, entered): (Vec<_>, Vec<_>) = (up(from).collect(), up(to).collect());
            let out = left.iter().filter(|at| !entered.contains(at));
            let into = entered.iter().rev().filter(|at| !left.contains(at));
            let steps = out.map(|&at| (at, true)).chain(into.map(|&at| (at, false)));
            place.extend(steps.filter_map(|(at, child)| {
                let name = &instance(at).component;
                (self.kept.contains(name.as_str())).then(|| (name.clone(), at, child))
            }));
        }
        place
    }

    /// Expand each call around only one of the two elements.
    fn join(&mut self, title: &Place, control: &Place) {
        let common = title
            .iter()
            .zip(control)
            .take_while(|(a, b)| a == b)
            .count();
        let apart = title[common..].iter().chain(&control[common..]);
        self.apart.extend(apart.map(|(name, ..)| name.clone()));
    }
}

fn attr<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a Expr> {
    attrs
        .iter()
        .rev()
        .find(|a| a.name == name)
        .map(|a| &a.value)
}

/// The value of an attribute without the type of the prop that it came through.
pub(super) fn untyped(mut e: &Expr) -> &Expr {
    while let Expr::Typed(value, ..) = e {
        e = value;
    }
    e
}

/// An ID as written. A computed one is known by its expression.
fn id_of(e: &Expr) -> String {
    match untyped(e) {
        Expr::Str(id, _) => id.clone(),
        e => {
            let mut e = e.clone();
            e.visit_spans(&mut |span| *span = Span::default());
            format!("{e:?}")
        }
    }
}

#[derive(Default)]
struct Found<'a> {
    /// The elements with each ID.
    titles: BTreeMap<String, Vec<Title>>,
    /// Bind each arm once all enclosing titles are known, including those after the `if`.
    arms: Vec<(&'a mut [Node], u32, Place)>,
    /// The ids that an interest invoker can name in its own component.
    by_instance: BTreeMap<(u32, String), Vec<Title>>,
    /// A title can read a view binding outside the control's scope.
    lets: Vec<(&'a str, &'a Expr)>,
    /// The attributes of each element with a reference, whether that is one to a name, whether
    /// a `label` is around the element, its place and its span.
    controls: Vec<(&'a mut Vec<Attr>, bool, bool, Place, Span, u32)>,
}

struct Scope<'a> {
    titles: BTreeMap<String, Vec<Title>>,
    outer: Option<&'a Scope<'a>>,
}

// Collect before binding so forward references work and a chain never follows a second ID.
// With `calls`, the nodes are those of the expanded page, and `place` and `inside` say where
// they stand. Each reference is added to `links`.
fn bind(
    nodes: &mut [Node],
    inside: u32,
    place: &Place,
    describes: bool,
    calls: Option<&mut Calls>,
    links: &mut Vec<Link>,
) {
    bind_scope(nodes, inside, place, describes, calls, links, None);
}

fn bind_scope(
    nodes: &mut [Node],
    inside: u32,
    place: &Place,
    describes: bool,
    mut calls: Option<&mut Calls>,
    links: &mut Vec<Link>,
    outer: Option<&Scope>,
) {
    fn collect<'a>(
        nodes: &'a mut [Node],
        found: &mut Found<'a>,
        in_label: bool,
        inside: u32,
        place: &Place,
        describes: bool,
        mut calls: Option<&mut Calls>,
        links: &mut Vec<Link>,
    ) {
        for node in nodes {
            let hint = describes
                && matches!(node, Node::Element { attrs, .. } if crate::menu_rows::hint(attrs));
            let hint_text = hint
                .then(|| crate::a11y_merge::hint_text(node).ok().flatten())
                .flatten();
            let (tag, attrs, positional, children, instance, span) = match node {
                Node::Let {
                    name, value, body, ..
                } => {
                    found.lets.push((name, value));
                    let calls = calls.as_deref_mut();
                    collect(
                        body, found, in_label, inside, place, describes, calls, links,
                    );
                    found.lets.pop();
                    continue;
                }
                Node::WithStyle { body, .. } => {
                    let calls = calls.as_deref_mut();
                    collect(
                        body, found, in_label, inside, place, describes, calls, links,
                    );
                    continue;
                }
                Node::Element {
                    tag,
                    attrs,
                    positional,
                    children,
                    instance,
                    span,
                } => (tag, attrs, positional, children, *instance, *span),
                Node::Use { name, children, .. } => {
                    let Some(known) = calls.as_deref_mut() else {
                        bind(children, inside, place, describes, None, links);
                        continue;
                    };
                    let mut place = place.clone();
                    if known.kept.contains(name.as_str()) {
                        known.unexpanded += 1;
                        place.push((name.clone(), u32::MAX - known.unexpanded, true));
                    }
                    collect(
                        children,
                        found,
                        in_label,
                        inside,
                        &place,
                        describes,
                        Some(known),
                        links,
                    );
                    continue;
                }
                Node::When { .. } => {
                    for arm in node.child_lists_mut() {
                        found.arms.push((arm, inside, place.clone()));
                    }
                    continue;
                }
                _ => {
                    for body in node.child_lists_mut() {
                        bind(body, inside, place, describes, calls.as_deref_mut(), links);
                    }
                    continue;
                }
            };
            let place = match &calls {
                Some(calls) => calls.place(place, inside, instance),
                None => Place::new(),
            };
            let inside = instance;
            let kind = crate::warnings::names::kind(tag, attrs);
            if let Some(id) = attr(attrs, "id").map(id_of) {
                let text = if hint {
                    hint_text.as_ref().map(flat)
                } else if let Some((_, by_content)) = kind {
                    own_name(attrs, children, by_content, span, &id)
                } else if children.is_empty()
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
                let text = text.map(|mut text| {
                    for &(name, value) in found.lets.iter().rev() {
                        if free_names(&text).contains(name) {
                            text = Expr::Let {
                                name: name.into(),
                                value: Box::new(value.clone()),
                                body: Box::new(text),
                                span,
                            };
                        }
                    }
                    text
                });
                let title = Title {
                    text,
                    place: place.clone(),
                    span,
                    hint,
                    control: kind.is_some(),
                };
                if let Some(local) = found.by_instance.get_mut(&(instance, id.clone())) {
                    local.push(title.clone());
                }
                let titles = found.titles.entry(id).or_default();
                // Two show that the ID is not one element's. More count only for the warning.
                if titles.len() < 2 || titles.iter().all(|title| title.span != span) {
                    titles.push(title);
                }
            }
            let named = kind.is_some() && attr(attrs, "aria-labelledby").is_some();
            if named || describes && attr(attrs, "aria-describedby").is_some() {
                let place = place.clone();
                found
                    .controls
                    .push((attrs, named, in_label, place, span, instance));
            }
            let in_label = in_label || tag == "label";
            let calls = calls.as_deref_mut();
            collect(
                children, found, in_label, inside, &place, describes, calls, links,
            );
        }
    }
    let mut found = Found::default();
    if describes {
        for node in Node::walk(nodes) {
            if let Node::Element {
                attrs, instance, ..
            } = node
            {
                if let Some(id) = crate::menu_rows::literal(attrs, "interestfor") {
                    found.by_instance.entry((*instance, id.into())).or_default();
                }
            }
        }
    }
    collect(
        nodes,
        &mut found,
        false,
        inside,
        place,
        describes,
        calls.as_deref_mut(),
        links,
    );
    let scope = Scope {
        titles: found.titles,
        outer,
    };
    for (arm, inside, place) in found.arms {
        bind_scope(
            arm,
            inside,
            &place,
            describes,
            calls.as_deref_mut(),
            links,
            Some(&scope),
        );
    }
    for (attrs, named, in_label, place, span, instance) in found.controls {
        let mut refer = |from, to, in_label| {
            let ids = references(attrs, from, &scope, &found.by_instance, instance)?;
            let link = Link {
                control: (span, to),
                place: place.clone(),
                ids,
            };
            write(attrs, from, &link, in_label);
            links.push(link);
            Some(())
        };
        if named {
            refer("aria-labelledby", "aria-label", in_label);
        }
        if describes {
            refer("aria-describedby", "aria-description", false);
        }
    }
}

/// On a return to a control, read its own name without following the reference again.
fn own_name(
    attrs: &[Attr],
    children: &[Node],
    by_content: bool,
    span: Span,
    id: &str,
) -> Option<Expr> {
    let Expr::Str(ids, _) = untyped(attr(attrs, "aria-labelledby")?) else {
        return None;
    };
    if !ids.split_ascii_whitespace().any(|word| word == id) {
        return None;
    }
    let label = attr(attrs, "aria-label").map(flat);
    if !by_content || matches!(&label, Some(Expr::Str(s, _)) if !s.is_empty()) {
        return label;
    }
    let caption = crate::a11y_merge::caption(children, span).map(|e| flat(&e));
    match (label, caption) {
        (Some(name), Some(text)) => Some(fallback(name, text)),
        (name, text) => name.or(text),
    }
}

/// The elements that each ID in the attribute `from` names.
fn references(
    attrs: &[Attr],
    from: &str,
    scope: &Scope,
    by_instance: &BTreeMap<(u32, String), Vec<Title>>,
    instance: u32,
) -> Option<Vec<Vec<Title>>> {
    let reference = attr(attrs, from)?;
    let own = attr(attrs, "id").map(id_of);
    let hint = crate::menu_rows::literal(attrs, "interestfor");
    let named = |id: &str| {
        if from == "aria-describedby" && hint == Some(id) {
            let choices = by_instance
                .get(&(instance, id.into()))
                .map_or(&[][..], Vec::as_slice);
            // Keep collisions for the repeated-id diagnostic.
            return match choices {
                [t] if !t.hint => Vec::new(),
                _ => choices.to_vec(),
            };
        }
        // An arm and its enclosing view appear together. Keep every match for the warning.
        let mut found: Vec<_> = std::iter::successors(Some(scope), |s| s.outer)
            .filter_map(|s| s.titles.get(id))
            .flatten()
            .cloned()
            .collect();
        if let [title] = found.as_mut_slice() {
            if title.control && (from != "aria-labelledby" || own.as_deref() != Some(id)) {
                title.text = None;
            }
        }
        found
    };
    Some(match untyped(reference) {
        Expr::Str(ids, _) => (ids.split_ascii_whitespace()).map(named).collect(),
        _ => vec![named(&id_of(reference))],
    })
}

/// Writes the texts of a reference, the attribute `from`, into the attribute that takes them.
fn write(attrs: &mut Vec<Attr>, from: &str, link: &Link, in_label: bool) {
    let Some(span) = attr(attrs, from).map(Expr::span) else {
        return;
    };
    let to = link.control.1;
    let texts = link.titles().into_iter().filter_map(|t| t.text.clone());
    let Some(value) = texts.reduce(|a, b| join_two(a, b, " ", span)) else {
        return;
    };
    if matches!(&value, Expr::Str(s, _) if s.is_empty()) {
        return;
    }
    // Keep an empty reference until the wrapping label can supply its title.
    // Elsewhere an absent string lets the scene read the current caption.
    if let Some(own) = attrs.iter_mut().rev().find(|a| a.name == to) {
        own.value = fallback(value, own.value.clone());
    } else {
        attrs.push(Attr {
            name: to.into(),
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

pub(super) fn fallback(value: Expr, other: Expr) -> Expr {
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
            vec![text, string(space), string(" ")].into(),
            span,
        );
    }
    let list = Expr::Call("split".into(), vec![text, string(" ")].into(), span);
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
    let filtered = Expr::Call("filter".into(), vec![list, nonempty].into(), span);
    Expr::Call("join".into(), vec![filtered, string(" ")].into(), span)
}

/// `lower-repeated-id` warns once at each declaration of an ambiguous name or description ID.
pub(crate) fn repeated(expanded: &Expanded, repeats: &Repeats, out: &mut Vec<crate::LowerError>) {
    let mut nodes = repeats.walk(&expanded.root.view);
    if !nodes.any(|node| refers(node, true)) {
        return;
    }
    let (mut view, mut links) = (expanded.root.view.clone(), Vec::new());
    bind(&mut view, 0, &Place::new(), true, None, &mut links);
    let mut seen = BTreeSet::new();
    let ids = links.iter().flat_map(|link| &link.ids);
    for titles in ids.filter(|titles| titles.len() > 1) {
        for title in titles {
            if seen.insert(title.span) {
                out.push(crate::LowerError {
                    id: "lower-repeated-id",
                    message: "Several elements on the page have this `id`, so a control that refers to it can get the wrong name or none. Give each its own, as in id=`title-${name}`, and refer to that".into(),
                    span: title.span,
                });
            }
        }
    }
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
                .filter(|name| cx.android_target && !matches!(*name, "checkbox" | "range"))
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
            if control != Some("button") {
                return Ok(None);
            }
            let face = crate::grouped::unsheet(children);
            let shown = face.as_deref().unwrap_or(children);
            let spinner = if self.cx.shortcut_platform == Some("web") {
                narrow_progress(shown)
            } else {
                spinner_as_image(shown)?
            };
            return Ok(spinner.or(face));
        }
        let mut children = children.to_vec();
        let (mut title, mut input) = (None, None);
        collect_label(&mut children, &mut title, &mut input, &self.cx)?;
        let Some(attrs) = input else {
            return crate::err("lower-attr-tag", REMEDY, span);
        };
        // The name check validates both the caption and the explicit name
        // at each call. A blank sibling contributes no fallback.
        let Some(title) = title.filter(|t| !matches!(t, Expr::Str(s, _) if s.is_empty())) else {
            if attr(attrs, "aria-label").is_some() {
                return Ok(Some(children));
            }
            return crate::err("lower-attr-tag", REMEDY, span);
        };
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
