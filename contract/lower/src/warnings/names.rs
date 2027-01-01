//! A control with no accessible name does not compile (LLP 1172.024 V11).
//!
//! A control is an element a person presses, edits or picks with: a `button`, a `link`, a
//! text field (`input` of a text type, `textarea`), a checkbox or switch, a radio button, a slider
//! (`range`), a date or time picker, a file picker, a `select` and each of its `option`s, and any
//! element with a written widget role. Its name
//! is the first of: a non-empty `aria-labelledby`; a non-empty `aria-label`; a wrapping `label`; and, for a
//! button, a link, an option and a role named from its content, that content: a text that is not the empty string, or
//! an image with a non-empty `alt`, anywhere inside it. Nothing else names it: a
//! `placeholder` is gone once the field holds text and is no `accessibilityLabel` on
//! UIKit, and a symbol's own name is the glyph's ("plus"), not what the control does, and
//! nothing on the web. This is WAI-ARIA's accessible name computation (accname 1.2 §4.3,
//! steps 2B, 2C and 2F; HTML-AAM's `alt` for an image) cut to what UIKit also carries as
//! a control's `accessibilityLabel`. A control hidden from assistive technology
//! (`aria-hidden`) needs none. A name the compiler cannot see is accepted: a text or label
//! bound to state (whether it is empty at run time is the walk's to read), and an
//! unexpanded slot. A call left unexpanded gives what its component does with the blank
//! texts and the children of that call. A drawn shape takes its activation from a named control around it.

use super::calls::Calls;
use super::described::{Body, Described, Finding, Place};
use super::BOXES;
use crate::repeats::{Known, Once, Repeats};
use crate::LowerError;
use contract_syntax::{
    Attr, Binding, Binds, Component, Expanded, Expr, File, Node, Span, TemplatePart,
};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Why a control has no name, one diagnostic id each, in the order a better name wins: a
/// control's name is `None` of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Unnamed {
    /// It shows only an image with no name: drawn, and read as nothing.
    Image,
    /// Nothing names it.
    Nothing,
}

/// WAI-ARIA 1.2's widget roles a person acts on (§5.3.2, without `progressbar` and
/// `tabpanel`, which take no input): a written one makes any element a control.
pub(super) const WIDGETS: &[&str] = &[
    "button",
    "checkbox",
    "gridcell",
    "link",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "row",
    "scrollbar",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];

/// The widget roles named from their content (WAI-ARIA 1.2 §5.2.8.4).
const FROM_CONTENT: &[&str] = &[
    "button",
    "checkbox",
    "gridcell",
    "link",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "row",
    "switch",
    "tab",
    "treeitem",
];

/// The kind of control a `tag` element is, and whether its content names it; `None` for
/// one that is no control. A written widget role makes any element one.
pub(crate) fn kind(tag: &str, attrs: &[Attr]) -> Option<(&'static str, bool)> {
    classify(tag, attrs).ok()
}

pub(super) fn classify<'a>(
    tag: &str,
    attrs: &'a [Attr],
) -> Result<(&'static str, bool), Option<&'a str>> {
    Ok(match tag {
        "button" => ("button", true),
        "link" => ("link", true),
        "summary" => ("disclosure", true),
        "option" => ("picker row", true),
        "textarea" => ("text field", false),
        // The field and each token already have names. There is no separate picker.
        "select"
            if contract_syntax::select_multiple(tag, attrs)
                && super::literal(attrs, "toolbarPlacement") == Some("search") =>
        {
            return Err(None)
        }
        "select" => ("picker", false),
        // A hidden input is no control: nothing shows it or reads it.
        "input"
            if super::literal(attrs, "type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) =>
        {
            return Err(None)
        }
        "input" => match contract_syntax::input_control(tag, attrs) {
            None => ("text field", false),
            Some("checkbox") => ("checkbox or switch", false),
            Some("radio") => ("radio button", false),
            Some("range") if contract_syntax::stepper(attrs).is_some() => ("stepper", false),
            Some("range") => ("slider", false),
            Some("file") => ("file picker", false),
            Some(_) => ("date or time picker", false),
        },
        _ => return widget(attrs),
    })
}

// A row can be purely structural. A computed role on a pressed element
// can also clear the role in one state. Check every arm we can see.
fn widget(attrs: &[Attr]) -> Result<(&'static str, bool), Option<&str>> {
    let value = &attrs
        .iter()
        .rev()
        .find(|a| a.name == "role")
        .ok_or(None)?
        .value;
    let pressed = super::has(attrs, "press");
    let computed = !matches!(value, Expr::Str(..));
    if computed && !pressed {
        return Err(None);
    }
    let (mut kind, mut cleared) = (None, None);
    crate::roles::literals(value, &mut |text, _| -> Result<_, Option<&str>> {
        let (role, by_content) = match text {
            None => ("control", true),
            Some(text) => {
                let role = crate::roles::applied(text);
                if computed && (text.trim().is_empty() || role == Some("none")) {
                    cleared = Some(text);
                    return Ok(());
                }
                let role = role
                    .filter(|r| WIDGETS.contains(r) && (*r != "row" || pressed))
                    .ok_or(Some(text))?;
                (role, FROM_CONTENT.contains(&role))
            }
        };
        // One result that content cannot name asks for a written name.
        if kind.is_none_or(|(_, named)| named && !by_content) {
            kind = Some((role, by_content));
        }
        Ok(())
    })?;
    kind.ok_or(cleared)
}

fn hidden_mark(tag: &str, attrs: &[Attr]) -> bool {
    !matches!(tag, "input" | "svg")
        && !crate::svg::is_element(tag)
        && attrs
            .iter()
            .rev()
            .find(|a| a.name == "aria-hidden")
            .is_some_and(|a| {
                matches!(a.value, Expr::Bool(true, _))
                    || matches!(&a.value, Expr::Str(s, _) if s == "true")
            })
}

/// How a text is blank.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Blank {
    /// The empty string.
    Empty,
    /// Only white space.
    Space,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Label {
    #[default]
    Outside,
    ReadingTitle,
    ReadingCaption,
    Named,
    VisualOnly,
    Missing,
}

/// A child can supply its own ink even when the row's colour is transparent.
fn transparent_ink(attrs: &[Attr], inherited: bool) -> bool {
    let Some(color) = attrs.iter().rev().find(|a| a.name == "color") else {
        return inherited;
    };
    let value = match crate::labelled_by::untyped(&color.value) {
        Expr::None(_) => return inherited,
        Expr::Str(value, _) => value,
        _ => return false,
    };
    match exact_color::parse(value) {
        Some(exact_color::Parsed::Legacy(c, _)) => c.a == 0.0,
        Some(exact_color::Parsed::Wide(c)) => c.alpha == 0.0,
        _ => {
            inherited
                && exact_kernel_style::StyleValue::text_unsets(
                    value,
                    exact_kernel_style::StyleId::TextColor,
                )
        }
    }
}

/// What a call left unexpanded decides about the names in the body of its component.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Call<'a> {
    /// The inputs and derives that are blank.
    blank: BTreeMap<&'a str, Blank>,
    /// Why the fill gives no text under opaque and transparent inherited ink.
    /// Only the visual caption distinguishes the two.
    fill: [Option<Unnamed>; 2],
    label: Label,
    transparent: bool,
    in_header: bool,
    /// Whether the call stands in a hidden element.
    pub(super) hidden: bool,
    /// Whether the call stands in a control.
    pub(super) control: bool,
}

impl<'a> Call<'a> {
    /// The same call in a list below `node`, where `binds` can hold the name of an input.
    fn below(&self, node: &'a Node, binds: Binds<'_>) -> Self {
        let mut call = self.clone();
        call.blank.retain(|name, _| !binds.contains(name));
        if let Node::Let { name, value, .. } = node {
            call.blank
                .extend(self.blank(value).map(|blank| (name.as_str(), blank)));
        }
        if let Node::Element { tag, attrs, .. } = node {
            call.in_header |= tag == "header";
            call.transparent = transparent_ink(attrs, self.transparent);
        }
        call
    }

    /// Adds the blank ones of a component's derives. One can read a later one.
    fn derive(&mut self, derives: &'a [Binding]) {
        loop {
            let known = self.blank.len();
            let blank: Vec<_> = (derives.iter())
                .filter_map(|d| Some((d.name.as_str(), self.blank(&d.expr)?)))
                .collect();
            self.blank.extend(blank);
            if self.blank.len() == known {
                return;
            }
        }
    }

    /// How a value is blank, or `None` for one with other text or that the compiler cannot read.
    pub(super) fn blank(&self, value: &Expr) -> Option<Blank> {
        self.blank_in(value, &mut Vec::new())
    }

    /// The same inside `lets`, the names bound around the value and whether each is blank.
    fn blank_in<'e>(
        &self,
        value: &'e Expr,
        lets: &mut Vec<(&'e str, Option<Blank>)>,
    ) -> Option<Blank> {
        let text = |v: &str| match v {
            "" => Some(Blank::Empty),
            v => v.trim().is_empty().then_some(Blank::Space),
        };
        match value {
            Expr::Str(v, _) => text(v),
            Expr::Ident(name, _) => match lets.iter().rev().find(|(bound, _)| bound == name) {
                Some((_, blank)) => *blank,
                None => self.blank.get(name.as_str()).copied(),
            },
            // The inliner gives an enum literal its type, and binds a derive that is read twice.
            Expr::Typed(value, ..) => self.blank_in(value, lets),
            Expr::Let {
                name, value, body, ..
            } => {
                let blank = self.blank_in(value, lets);
                lets.push((name, blank));
                let blank = self.blank_in(body, lets);
                lets.pop();
                blank
            }
            Expr::Template(parts, _) => parts.iter().try_fold(Blank::Empty, |all, p| {
                let part = match p {
                    TemplatePart::Text(t) => text(t),
                    TemplatePart::Expr(e) => self.blank_in(e, lets),
                };
                part.map(|part| all.max(part))
            }),
            _ => None,
        }
    }

    /// Whether the last written `name` is there and not blank.
    pub(super) fn given(&self, attrs: &[Attr], name: &str) -> bool {
        (attrs.iter().rev().find(|a| a.name == name))
            .is_some_and(|a| self.blank(&a.value).is_none())
    }

    /// Whether an element names itself.
    pub(super) fn own(&self, attrs: &[Attr]) -> bool {
        self.given(attrs, "aria-labelledby") || self.given(attrs, "aria-label")
    }
}

fn hidden(attrs: &[Attr]) -> bool {
    let hidden = attrs.iter().rev().find(|a| a.name == "aria-hidden");
    hidden.is_some_and(|a| match &a.value {
        Expr::Bool(b, _) => *b,
        Expr::Str(v, _) => v != "false",
        _ => true,
    })
}

/// A fill uses the caller's bindings and the context at the slot in the body.
#[derive(Default)]
struct Cover {
    hidden: bool,
    control: bool,
    transparent: bool,
}

pub(super) struct Names<'a> {
    calls: Calls<'a>,
    /// The components that draw their children.
    drawing: BTreeSet<&'a str>,
    /// What a call gives as content.
    contents: BTreeMap<(&'a str, Call<'a>), Option<Unnamed>>,
    /// What the children of a call give as content, by the first of them.
    fills: BTreeMap<(*const Node, Call<'a>), Option<Unnamed>>,
    walked: BTreeSet<Body<'a>>,
    seen: BTreeSet<Span>,
    out: Vec<LowerError>,
    described: Described<'a>,
    covering: BTreeMap<Body<'a>, Cover>,
    once: Once<'a, (Call<'a>, Place<'a>)>,
    /// What [`Names::content`] found in a list that several places hold.
    held: Known<'a, (bool, Call<'a>), Option<Unnamed>>,
    #[cfg(test)]
    visits: usize,
}

/// The refusals of V11 over the expanded root and the calls left in it, once for each place an
/// element is written, whichever use of it draws it so: a control with no name
/// (`lower-control-unnamed`), one that shows only an image with no name
/// (`lower-control-image-unnamed`), and `press` on an element that is no control
/// (`lower-press-not-control`). Each names the edit. With them, the images and dialogs that
/// nothing describes ([`super::described`]).
pub(crate) fn refusals(
    file: &File,
    expanded: &Expanded,
    repeats: &Repeats,
) -> (Vec<LowerError>, Vec<Finding>) {
    let names = Names::read(file, expanded, repeats);
    (names.out, names.described.findings(&expanded.instances))
}

impl<'a> Names<'a> {
    fn read(file: &'a File, expanded: &'a Expanded, repeats: &'a Repeats) -> Self {
        let mut names = Names {
            calls: Calls::new(file, expanded),
            drawing: BTreeSet::new(),
            contents: BTreeMap::new(),
            fills: BTreeMap::new(),
            walked: BTreeSet::new(),
            seen: BTreeSet::new(),
            out: Vec::new(),
            described: Described::default(),
            covering: BTreeMap::new(),
            once: Once::new(repeats),
            held: Known::new(repeats),
            #[cfg(test)]
            visits: 0,
        };
        if !expanded.unexpanded.is_empty() {
            names.drawing = file.child_renderers();
        }
        let mut page = Call::default();
        page.derive(&expanded.root.derives);
        names.walk(&expanded.root.view, &page, &(0, None));
        names
    }

    fn walk(&mut self, nodes: &'a [Node], at: &Call<'a>, place: &Place<'a>) {
        if !self.once.first(nodes, || (at.clone(), place.clone())) {
            return;
        }
        for node in nodes {
            let mut inside = place.clone();
            if let Node::Element {
                tag,
                positional,
                attrs,
                children,
                span,
                instance,
            } = node
            {
                if place.1.is_none() {
                    inside.0 = *instance;
                }
                // Nothing in a `datalist` shows by itself, and an `option` there can be only a value.
                if tag == "datalist" {
                    continue;
                }
                self.described.element((tag, attrs, *span), at, &inside);
                let refused = match classify(tag, attrs) {
                    Ok(_) if at.label != Label::Outside && crate::controls::labelable(tag) => {
                        // An ID reference can resolve to nothing. A hidden caption
                        // cannot then supply the fallback that a visible one can.
                        match at.label {
                            Label::Missing => Some((
                                "lower-attr-tag",
                                "Give the `label` a visible text title alongside its control.".into(),
                            )),
                            Label::VisualOnly if !at.given(attrs, "aria-label") => Some((
                                "lower-control-unnamed",
                                "Give this control a nonempty `aria-label` or expose the title of its wrapping `label`.".into(),
                            )),
                            _ => None,
                        }
                    }
                    Ok(control) => self.unnamed(control, positional, attrs, children, at),
                    // The option rows expose a bound list's primary action.
                    Err(_) if tag == "list" && super::has(attrs, "bind") => None,
                    Err(_) if !super::has(attrs, "press") || hidden_mark(tag, attrs) => None,
                    Err(None) => Some((
                        "lower-press-not-control",
                        format!(
                            "`press` on a `{tag}`, which is no control: a screen reader is not told it can be pressed. Make it a `button` holding this content, with text inside it or an `aria-label` for its name"
                        ),
                    )),
                    Err(Some(role)) => Some(("lower-press-not-control", format!(
                        "`press` on a `{tag}` can have `role=\"{role}\"`, which is no widget. Give it a widget role such as `option`, or use a `button`"
                    ))),
                };
                if let Some((id, message)) = refused.filter(|_| self.seen.insert(*span)) {
                    self.out.push(LowerError {
                        id,
                        message,
                        span: *span,
                    });
                }
            }
            if let Some((c, call, fill)) = self.call(node, at) {
                let body = Rc::new((c.name.as_str(), call));
                self.described.call(&body, node.span(), place);
                if self.walked.insert(body.clone()) {
                    self.walk(&c.view, &body.1, &(0, Some(body.clone())));
                }
                if self.drawing.contains(c.name.as_str()) {
                    let mut at = at.clone();
                    if let Some(cover) = self.covering.get(&body) {
                        at.hidden |= cover.hidden;
                        at.control |= cover.control;
                        at.transparent = cover.transparent;
                    }
                    self.walk(fill, &at, place);
                }
                continue;
            }
            if let (Node::Children { .. }, Some(body)) = (node, &place.1) {
                let cover = self.covering.entry(body.clone()).or_default();
                cover.hidden |= at.hidden;
                cover.control |= at.control;
                cover.transparent |= at.transparent;
            }
            for (list, binds) in node.scoped_child_lists() {
                let mut at = at.below(node, binds);
                if matches!(node, Node::Element { tag, .. } if tag == "label") {
                    // Read through retained calls and fills, as for button content.
                    at.label = Label::ReadingTitle;
                    if self.content(list, false, &at).is_none() {
                        at.label = Label::Named;
                    } else {
                        at.label = Label::ReadingCaption;
                        at.label = if self.gives(node, false, &at).is_none() {
                            Label::VisualOnly
                        } else {
                            Label::Missing
                        };
                    }
                }
                self.cover(node, &mut at);
                self.walk(list, &at, &inside);
            }
        }
    }

    /// The component that `node` calls, what the call decides there and the children it passes.
    /// The type pass keeps only calls of components without a computed attribute, a role or a
    /// default, so their bodies read here as they do expanded.
    fn call(
        &mut self,
        node: &'a Node,
        at: &Call<'a>,
    ) -> Option<(&'a Component, Call<'a>, &'a [Node])> {
        let Node::Use { args, .. } = node else {
            return None;
        };
        let (c, fill) = self.calls.read(node)?;
        let blank = (args.iter()).filter_map(|a| Some((a.name.as_str(), at.blank(&a.value)?)));
        // The wrapper can change the colour before it draws the caller's children.
        let content = if at.label == Label::ReadingCaption && !fill.is_empty() {
            let mut caller = at.clone();
            [false, true].map(|transparent| {
                caller.transparent = transparent;
                self.fill(fill, &caller)
            })
        } else {
            [self.fill(fill, at); 2]
        };
        let mut call = Call {
            blank: blank.collect(),
            fill: content,
            label: at.label,
            transparent: at.transparent,
            in_header: at.in_header,
            hidden: at.hidden,
            control: at.control,
        };
        call.derive(&c.derives);
        Some((c, call, fill))
    }

    /// What the children of a call give as content, read once however deep the calls nest.
    fn fill(&mut self, nodes: &'a [Node], at: &Call<'a>) -> Option<Unnamed> {
        let Some(first) = nodes.first() else {
            return Some(Unnamed::Nothing);
        };
        let key = (std::ptr::from_ref(first), at.clone());
        if let Some(known) = self.fills.get(&key) {
            return *known;
        }
        let gives = self.content(nodes, false, at);
        self.fills.insert(key, gives);
        gives
    }

    /// Why `nodes` give no name as content, or `None` when one of them does. An `if`, `for` or
    /// `match` gives what its best arm does; a slot and an element this walk does not know are
    /// given the benefit of the doubt.
    pub(super) fn content(
        &mut self,
        nodes: &'a [Node],
        in_svg: bool,
        at: &Call<'a>,
    ) -> Option<Unnamed> {
        let key = self.held.key(nodes, || (in_svg, at.clone()));
        if let Some(known) = self.held.get(&key) {
            return known;
        }
        let gives = (nodes.iter().map(|node| self.gives(node, in_svg, at)))
            .min()
            .unwrap_or(Some(Unnamed::Nothing));
        self.held.set(key, gives);
        gives
    }

    fn gives(&mut self, node: &'a Node, in_svg: bool, at: &Call<'a>) -> Option<Unnamed> {
        #[cfg(test)]
        {
            self.visits += 1;
        }
        match node {
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                ..
            } => match tag.as_str() {
                _ if matches!(at.label, Label::ReadingTitle | Label::ReadingCaption) => {
                    use crate::a11y_merge::{a11y_visibility, A11yVisibility};
                    if crate::controls::labelable(tag) {
                        return Some(Unnamed::Nothing);
                    }
                    let mut next;
                    let at = if at.label == Label::ReadingCaption {
                        if attrs.iter().any(|a| {
                            crate::anatomy::slot::hides_caption(
                                &a.name,
                                crate::labelled_by::untyped(&a.value),
                            )
                        }) {
                            return Some(Unnamed::Nothing);
                        }
                        next = at.clone();
                        next.transparent = transparent_ink(attrs, at.transparent);
                        &next
                    } else if matches!(a11y_visibility(attrs), A11yVisibility::Hidden) {
                        return Some(Unnamed::Nothing);
                    } else {
                        at
                    };
                    if tag == "text"
                        && (at.label == Label::ReadingTitle || !at.transparent)
                        && positional.first().is_some_and(|v| at.blank(v).is_none())
                    {
                        None
                    } else {
                        self.content(children, false, at)
                    }
                }
                _ if at.own(attrs) => None,
                "text" | "p" | "strong" | "em" | "tspan" => match positional.first() {
                    Some(v) => at.blank(v).map(|_| Unnamed::Nothing),
                    None => self.content(children, in_svg, at),
                },
                "image" => (!at.given(attrs, "alt")).then_some(Unnamed::Image),
                // An `svg`'s shapes are drawn and read as nothing; its `text` is words.
                "svg" => self.content(children, true, at).min(Some(Unnamed::Image)),
                "blockquote" | "ul" | "ol" | "li" => self.content(children, in_svg, at),
                t if BOXES.contains(&t) || in_svg => self.content(children, in_svg, at),
                _ => None,
            },
            Node::Use { .. } => {
                let (c, call, _) = self.call(node, at)?;
                let key = (c.name.as_str(), call);
                if let Some(known) = self.contents.get(&key) {
                    return *known;
                }
                let gives = self.content(&c.view, in_svg, &key.1);
                self.contents.insert(key, gives);
                gives
            }
            Node::Children { .. } => at.fill[usize::from(at.transparent)],
            node => (node.scoped_child_lists())
                .map(|(list, binds)| self.content(list, in_svg, &at.below(node, binds)))
                .min()
                .unwrap_or(Some(Unnamed::Nothing)),
        }
    }

    /// The refusal for a `tag` element that is a control with no name.
    fn unnamed(
        &mut self,
        kind: (&'static str, bool),
        positional: &[Expr],
        attrs: &[Attr],
        children: &'a [Node],
        at: &Call<'a>,
    ) -> Option<(&'static str, String)> {
        let (kind, from_content) = kind;
        // HTML requires text in an `option`, which every host's menu shows. A name is not shown.
        let shown = kind == "picker row" && !hidden(attrs);
        // The host names a button that has a system role.
        if hidden(attrs)
            || (at.own(attrs) && !shown)
            || (at.in_header && super::has(attrs, crate::menus::BUTTON_ROLE))
        {
            return None;
        }
        let why = match positional.first() {
            _ if !from_content => Unnamed::Nothing,
            Some(v) if at.blank(v).is_none() => return None,
            _ => self.content(children, false, at)?,
        };
        Some(match why {
        Unnamed::Image => ("lower-control-image-unnamed", format!(
            "this {kind} shows only an image with no name: the web reads it as just \"{kind}\", and VoiceOver by the symbol's own name, not what it does. Name it: `aria-label=\"Add\"` on it, beside its `image`"
        )),
        Unnamed::Nothing if shown => ("lower-control-unnamed", "this picker row shows no text, and the menu draws nothing else of it: an `aria-label` only replaces the text for a screen reader. Give it text (`option \"Archived\" value=\"archived\"`)".into()),
        Unnamed::Nothing if from_content => ("lower-control-unnamed", format!(
            "this {kind} has no name: it holds no text and writes no `aria-label`, so it is blank to a person and just \"{kind}\" to VoiceOver. Give it text (a `text \"Save\"` inside it), or `aria-label=\"Save\"`"
        )),
        Unnamed::Nothing => ("lower-control-unnamed", format!(
            "this {kind} has no name: nothing labels it{}, so VoiceOver reads just \"{kind}\" and a person on a screen reader cannot tell what it sets. Give it `aria-label=\"…\"` saying what it sets (`aria-label=\"Email\"`), or `aria-labelledby` with the `id` of the `text` that labels it",
            if at.given(attrs, "placeholder") { " (a `placeholder` is no name: it is gone once the field holds text, and VoiceOver does not read it as the label)" } else { "" },
        )),
    })
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
