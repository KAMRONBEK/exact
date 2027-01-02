//! Buttons native by default, with one static admission rule (LLP 1104 D1, D2).
//! Reuse the explicit native check; a default refusal becomes a bare box.

use crate::{err, ButtonSite, LowerError, Lowerer};
use contract_syntax::{Attr, Component, Expr, Node, Span};
use contract_types::{Scope, Ty};
use exact_kernel_style::StyleId;
use exact_plan::{asm::Asm, Code, Opcode, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::button_spinner::{spinner_as_image, takes_spinner};
use crate::controls::literals;
use crate::repeats::{Once, Repeats};
use crate::tags::rows;

/// Rows that place, size or show a native button without changing its face.
/// `display` is here because admission (`check_native_button`) takes only the
/// button's own `flex` or `none`.
fn preserves_face(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        Display
            | Opacity
            | PressHaptic
            | Width
            | Height
            | MinWidth
            | MinHeight
            | MaxWidth
            | MaxHeight
            | MarginTop
            | MarginRight
            | MarginBottom
            | MarginLeft
            | MarginInlineStart
            | MarginInlineEnd
            | AlignSelf
            | FlexGrow
            | FlexShrink
            | FlexBasis
            | PositionType
            | Top
            | Right
            | Bottom
            | Left
            | InsetInlineStart
            | InsetInlineEnd
            | AspectRatio
            | ZIndex
            | GridColumn
            | GridRow
    )
}

/// The control's tint, which the platform applies to its own button (LLP 1104
/// D3's table: `tintColor`), so it preserves no authored appearance.
fn tint(id: StyleId) -> bool {
    id == StyleId::AccentColor
}

/// Each button that leaves its look to the compiler.
pub(crate) fn undecided(view: &[Node]) -> impl Iterator<Item = &Node> {
    Node::walk(view).filter(|n| undecided_button(n))
}

/// Whether every button inside `node` that leaves its look to the compiler is a box.
pub(crate) fn boxes_buttons(node: &Node) -> bool {
    matches!(node, Node::Element { tag, .. } if matches!(tag.as_str(), "canvas" | "button"))
}

/// The components that draw their `children` where a button is a box.
fn boxing_children(components: &[Component]) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for c in components {
            let mut pending: Vec<_> = c.view.iter().map(|n| (n, false)).collect();
            while let Some((node, boxed)) = pending.pop() {
                if let Node::When {
                    cond,
                    then,
                    otherwise,
                    ..
                } = node
                {
                    if let Some(taken) = contract_syntax::inline::settled(cond) {
                        let arm = if taken { then } else { otherwise };
                        pending.extend(arm.iter().map(|n| (n, boxed)));
                        continue;
                    }
                }
                if boxed && matches!(node, Node::Children { .. } | Node::Slot { .. }) {
                    found.insert(c.name.as_str());
                    break;
                }
                let inner = boxed || boxes_buttons(node) || boxes_fill(node, &found);
                pending.extend(node.children().map(|n| (n, inner)));
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn boxes_fill(node: &Node, boxing: &BTreeSet<&str>) -> bool {
    matches!(node, Node::Use { name, .. } if boxing.contains(name.as_str()))
}

fn undecided_button(node: &Node) -> bool {
    let decided = |a: &Attr| a.name == "appearance";
    matches!(node, Node::Element { tag, attrs, .. } if tag == "button" && !attrs.iter().any(decided))
}

impl Lowerer<'_> {
    /// The shared components that a page can expand instead.
    pub(crate) fn expandable<'a>(
        &self,
        prepared: &'a crate::components::Prepared,
        full: &contract_syntax::Expanded,
    ) -> BTreeSet<&'a str> {
        // Such a page has nothing smaller to fall back to.
        let keyed = self.file.vnext().is_some_and(|v| v.keep_keyed_calls);
        let shared = prepared.defs.keys().map(|(name, _)| name.as_str());
        shared
            .filter(|name| !full.too_large && !keyed && !full.task_frames.contains_key(*name))
            .collect()
    }

    /// Those that hold a button whose look one of their calls changes. A text
    /// or a label that is blank there, or an arm that it settles, can decide between the
    /// platform's button and a box, and a shared body draws one of them. Those that change only
    /// because a call is inside a `canvas` or a `button` come second, whether or not they are in
    /// `kept`.
    pub(crate) fn drawn_apart(
        &mut self,
        prepared: &crate::components::Prepared,
        full: &contract_syntax::Expanded,
        kept: &BTreeSet<&str>,
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        let shares = |c: &str| prepared.defs.keys().any(|(name, _)| name == c);
        let mut shared: BTreeMap<Span, Vec<(&str, Option<bool>)>> = BTreeMap::new();
        for c in &prepared.called {
            if shares(&c.name) {
                for button in undecided(&c.view) {
                    let (span, look, _) = self.look(button, false);
                    shared.entry(span).or_default().push((&c.name, look));
                }
            }
        }
        let mut apart = self.boxes_a_native_child(prepared, kept);
        let mut in_box = BTreeSet::new();
        if shared.is_empty() {
            return (apart, in_box);
        }
        let repeats = Repeats::of(&full.root.view, full.repeats);
        let mut once = Once::new(&repeats);
        let mut pending: Vec<_> = full.root.view.iter().map(|n| (n, false)).collect();
        while let Some((node, boxed)) = pending.pop() {
            let inner = boxed || boxes_buttons(node);
            let children = node.child_lists().into_iter();
            let unread = children.filter(|list| once.first(list, || inner));
            pending.extend(unread.flatten().map(|n| (n, inner)));
            let bodies = shared.get(&node.span()).filter(|_| undecided_button(node));
            for &(name, drawn) in bodies.into_iter().flatten() {
                let (_, look, instance) = self.look(node, false);
                let caller = |&at: &u32| full.instances[at as usize].parent;
                let mut within = std::iter::successors(Some(instance), caller);
                if !within.any(|at| full.instances[at as usize].component == name) {
                    continue;
                }
                if look != drawn && kept.contains(name) {
                    apart.insert(name.to_owned());
                } else if boxed && self.look(node, true).1 != drawn {
                    // A shared caller would hold the call that has to expand.
                    let callers = std::iter::successors(Some(instance), caller)
                        .map(|at| &full.instances[at as usize].component)
                        .filter(|c| shares(c) && !self.cx.in_box.contains(*c));
                    in_box.extend(callers.cloned());
                }
            }
        }
        (apart, in_box)
    }

    /// Those in `kept` with a call that hands them a native button to draw where it is a box. The
    /// children of a shared call are lowered where the call is written.
    fn boxes_a_native_child(
        &mut self,
        prepared: &crate::components::Prepared,
        kept: &BTreeSet<&str>,
    ) -> BTreeSet<String> {
        let file = self.file;
        let mut boxing = boxing_children(&file.components);
        boxing.retain(|name| kept.contains(name));
        let mut apart = BTreeSet::new();
        if boxing.is_empty() {
            return apart;
        }
        let mut native = BTreeSet::new();
        loop {
            let before = native.len();
            for c in &file.components {
                if self.draws_native(&c.view, &native) {
                    native.insert(c.name.as_str());
                }
            }
            if native.len() == before {
                break;
            }
        }
        let bodies = prepared
            .called
            .iter()
            .filter(|c| kept.contains(c.name.as_str()));
        let views = std::iter::once(&prepared.expanded.root).chain(bodies);
        for node in views.flat_map(|c| Node::walk(&c.view)) {
            if let Node::Use { name, children, .. } = node {
                if boxes_fill(node, &boxing) && self.draws_native(children, &native) {
                    apart.insert(name.clone());
                }
            }
        }
        apart
    }

    /// Whether `nodes` hold a button that is the platform's on a page, or a call to a component
    /// in `native`, which holds one.
    fn draws_native(&mut self, nodes: &[Node], native: &BTreeSet<&str>) -> bool {
        Node::walk(nodes).any(|node| match node {
            Node::Use { name, .. } => native.contains(name.as_str()),
            _ => undecided_button(node) && self.look(node, false).1 == Some(true),
        })
    }

    /// Where a button is written, whether it is the platform's there or, if `boxed`, in a node that
    /// makes it a box (`None` if it is refused), and its instance.
    fn look(&mut self, button: &Node, boxed: bool) -> (Span, Option<bool>, u32) {
        let Node::Element {
            tag,
            attrs,
            children,
            span,
            instance,
            ..
        } = button
        else {
            unreachable!("`undecided` gives elements")
        };
        let omitted = self.without_inherited(attrs);
        let own = omitted.as_deref().unwrap_or(attrs);
        let site = self.class_rows(own).and_then(|class| {
            let class = class.map(|(_, rows)| rows).unwrap_or_default();
            let context = boxed.then_some("a `canvas` or a `button`");
            self.button_appearance(tag, &class, own, children, context, *span)
        });
        (
            *span,
            site.ok().and_then(|(button, _)| button).map(|b| b.native),
            *instance,
        )
    }

    /// Decide from authored class-then-own rows, before any grouped-list UA
    /// sheet. A sheet is not author CSS and cannot disable native appearance.
    pub(crate) fn button_appearance(
        &mut self,
        tag: &str,
        class: &[Attr],
        own: &[Attr],
        children: &[Node],
        context: Option<&str>,
        span: Span,
    ) -> Result<(Option<ButtonSite>, Option<Vec<Node>>), LowerError> {
        if tag != "button" {
            return Ok((None, None));
        }
        let attrs: Vec<_> = class.iter().chain(own).cloned().collect();
        let explicit = match attrs.iter().rev().find(|a| a.name == "appearance") {
            None => None,
            Some(a) => match &a.value {
                Expr::Str(v, _) if v == "auto" || v == "none" => Some(v.as_str()),
                _ => return err("lower-appearance", "a `button`'s `appearance` is a literal: `\"auto\"` (the platform's own button) or `\"none\"` (the bare box). To switch between them, write `if` with two buttons", a.span),
            },
        };
        if explicit == Some("none") {
            return Ok((
                Some(ButtonSite {
                    native: false,
                    bare_reason: None,
                    migrate: false,
                }),
                None,
            ));
        }
        let disabled = attrs.iter().find_map(|a| {
            rows(a)
                .into_iter()
                .find(|id| crate::fields::disables(*id))
                .map(|id| {
                    let longhand = crate::vocab::style_longhand(id)
                        .expect("a disabling row has a CSS longhand")
                        .to_string();
                    // The reason names the longhand; the edit, what the author wrote.
                    (longhand, a.name.clone())
                })
        });
        let symbol = if explicit == Some("auto") || context.is_none() && disabled.is_none() {
            self.bar_symbol(&attrs, children)?
        } else {
            None
        };
        let children = symbol.as_deref().unwrap_or(children);
        let face = crate::grouped::unsheet(children);
        let children = face.as_deref().unwrap_or(children);
        let shown = crate::controls::shown(children);
        let children = shown.as_deref().unwrap_or(children);
        // UIKit and AppKit draw the buttons of a bar.
        let in_bar = match self.cx.shortcut_platform {
            Some("ios") => self.in_header || self.in_bottom_toolbar,
            Some("macos") => self.in_header || self.in_window_toolbar,
            _ => false,
        };
        let spinner = if in_bar || takes_spinner(&attrs) {
            spinner_as_image(children)?
        } else {
            None
        };
        let children = spinner.as_deref().unwrap_or(children);
        if let Some(a) = attrs.iter().rev().find(|a| a.name == "-exact-corner-style") {
            if literals(&a.value).is_some_and(|values| values.contains(&"circle")) {
                let unsupported = |host: &str| !matches!(host, "ios" | "macos");
                if !self.cx.every_arm
                    && self.cx.named_host.map_or_else(
                        || self.cx.targets.iter().any(|t| unsupported(&t.name)),
                        unsupported,
                    )
                {
                    return err(
                        "lower-button-style-attr",
                        r#"`-exact-corner-style="circle"` needs iOS or macOS. Omit `-exact-corner-style` on this host."#,
                        a.span,
                    );
                }
                if self.in_header
                    || self.in_bottom_toolbar
                    || crate::controls::face_counts(self, children, false)?
                        .iter()
                        .any(|&face| face != (0, 1))
                {
                    return err(
                        "lower-button-style-attr",
                        r#"`-exact-corner-style="circle"` needs a button outside a system bar with one symbol image and no text. Omit `-exact-corner-style` for other buttons."#,
                        a.span,
                    );
                }
            }
        }
        let timed = crate::motion::attrs(&attrs, crate::theme::motion_tokens(&self.cx));
        let timed = timed.as_deref().unwrap_or(&attrs);
        let composed = self.compose_animation(timed)?;
        let checked = composed.as_deref().unwrap_or(timed);
        if explicit == Some("auto") {
            self.check_native_button(checked, children, span)?;
            return Ok((
                Some(ButtonSite {
                    native: true,
                    bare_reason: None,
                    migrate: false,
                }),
                symbol,
            ));
        }
        let titles = attrs.iter().find(|a| a.name == "-exact-sizing-titles");
        let bare = if let Some(context) = context {
            Some((Bare::Place, context.to_owned()))
        } else if let Some((longhand, written)) = disabled {
            Some((Bare::Drops(written), longhand))
        } else {
            match self.check_native_button(checked, children, span) {
                Ok(()) if self.fits_own_face(&attrs, children)? => Some((
                    Bare::Face,
                    "a `button` with `text-fit` is the platform's own only with a `buttonStyle` or `appearance=\"auto\"`".to_owned(),
                )),
                Ok(()) => None,
                // Only the list of titles is refused, so the button stays native.
                Err(e) if titles.is_some_and(|a| a.span == e.span) => return Err(e),
                Err(e) => {
                    let kind = match e.id {
                        "lower-button-content" | "lower-button-style-attr" => Bare::Face,
                        "lower-button-style" => Bare::Style,
                        _ => Bare::Place,
                    };
                    Some((kind, e.message))
                }
            }
        };
        if let Some((kind, reason)) = &bare {
            if let Some(style) = attrs.iter().find(|a| a.name == "buttonStyle") {
                return err(
                    "lower-button-style",
                    button_style_edit(kind, reason, titles.is_some()),
                    style.span,
                );
            }
            if let (Bare::Face, Some(titles)) = (kind, titles) {
                return err("lower-button-style-attr", reason.clone(), titles.span);
            }
        }
        let bare_reason = bare.map(|(_, reason)| reason);
        let native = bare_reason.is_none();
        let migrate = native
            && self.sites.is_some()
            && (attrs
                .iter()
                .any(|a| rows(a).iter().any(|id| !preserves_face(*id) && !tint(*id)))
                || self.styled_button_face(children, false)?);
        Ok((
            Some(ButtonSite {
                native,
                bare_reason,
                migrate,
            }),
            symbol,
        ))
    }

    /// Whether a button that names no native look shrinks its title. Every host shrinks a text in a
    /// box, and only some shrink the title of the platform's button.
    fn fits_own_face(&self, attrs: &[Attr], children: &[Node]) -> Result<bool, LowerError> {
        let fits = |attrs: &[Attr]| attrs.iter().any(|a| rows(a).contains(&StyleId::Fit));
        if attrs.iter().any(|a| a.name == "buttonStyle") {
            return Ok(false);
        }
        if fits(attrs) {
            return Ok(true);
        }
        for node in Node::walk(children) {
            if let Node::Element { attrs, .. } = node {
                let class = self.class_rows(attrs)?;
                if fits(attrs) || class.is_some_and(|(_, rows)| fits(&rows)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn styled_button_face(&self, nodes: &[Node], styled_text: bool) -> Result<bool, LowerError> {
        for node in nodes {
            // A tab's badge is the author's own box, drawn as written.
            if crate::controls::is_badge(node) {
                continue;
            }
            if let Node::Element { tag, attrs, .. } = node {
                if styled_text && tag == "text" {
                    return Ok(true);
                }
                let omitted = self.without_inherited(attrs);
                let attrs = omitted.as_deref().unwrap_or(attrs);
                let class = self
                    .class_rows(attrs)?
                    .map(|(_, rows)| rows)
                    .unwrap_or_default();
                if class.iter().chain(attrs).any(|a| !rows(a).is_empty()) {
                    return Ok(true);
                }
                continue;
            }
            let styled_text = styled_text
                || matches!(node, Node::WithStyle { attrs, .. }
                    if attrs.iter().any(|a| !self.inherited_attr(a)));
            for list in node.child_lists() {
                if self.styled_button_face(list, styled_text)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

impl Lowerer<'_> {
    /// Record a native button that can show a second `text` under the first. A menu's row and an
    /// alert's action have their own rules for it.
    pub(crate) fn subtitle_site(
        &mut self,
        class: &[Attr],
        own: &[Attr],
        children: &[Node],
    ) -> Result<(), LowerError> {
        let mut attrs = class.iter().chain(own).rev();
        let direction = attrs.find(|a| a.name == "flex-direction");
        let Some(direction) =
            direction.filter(|a| !matches!(&a.value, Expr::Str(v, _) if v == "row"))
        else {
            return Ok(());
        };
        let panel = matches!(
            self.menu_parent,
            None | Some(crate::menu_rows::Parent::Popover)
        );
        if !panel || self.sites.is_none() {
            return Ok(());
        }
        let face = crate::grouped::unsheet(children);
        let children = face.as_deref().unwrap_or(children);
        let shown = crate::controls::shown(children);
        let children = shown.as_deref().unwrap_or(children);
        let spinner = spinner_as_image(children)?;
        let children = spinner.as_deref().unwrap_or(children);
        let tab = own.iter().any(|a| a.name == "aria-controls");
        let faces = crate::controls::face_counts(self, children, tab)?;
        if faces.iter().any(|face| face.0 > 1) {
            let sites = self.sites.as_mut().unwrap();
            sites.button_subtitles.insert(direction.span);
        }
        Ok(())
    }

    /// `-exact-sizing-titles`, the titles the native button around this caption can show. The
    /// caption carries them, one to a line, as the width candidates a live time also has, so each
    /// is measured as it is. A caption in a branch reads them from there. A blank first title says
    /// that the button's size and titles are not all written out, so captured metrics may cover
    /// only some of its states.
    pub(crate) fn sizing_titles(
        &mut self,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<Option<Code>, LowerError> {
        let Some((a, known)) = self.sizing_titles.clone() else {
            return Ok(None);
        };
        if let Expr::List(titles, _) = &a.value {
            let literal: Vec<_> = titles.iter().map(crate::values::constant_text).collect();
            if literal.iter().flatten().any(|t| t.contains(['\n', '\r'])) {
                return err(
                    "lower-attr-type",
                    "each title in `-exact-sizing-titles` is one line",
                    a.span,
                );
            }
            if let Some(mut titles) = literal.into_iter().collect::<Option<Vec<_>>>() {
                titles.retain(|title| !title.trim().is_empty());
                if titles.is_empty() {
                    return Ok(None);
                }
                if !known {
                    titles.insert(0, String::new());
                }
                return Ok(Some(self.b.constant(&Value::str(&titles.join("\n")))));
            }
        }
        let mut asm = Asm::new();
        asm.str(self.b.str("\n"));
        let ty = crate::expr::compile(self, &mut asm, &a.value, scope, &mut locals)?;
        if !matches!(&ty, Ty::List(t) | Ty::BoundedList(t, _) if t.is_string()) {
            return err(
                "lower-attr-type",
                format!("`-exact-sizing-titles` is a list of strings, the titles the button can show; got `{ty}`"),
                a.span,
            );
        }
        asm.str(self.b.str("\n"));
        asm.call(exact_plan::Stdlib::Join);
        asm.simple(Opcode::Concat);
        Ok(Some(self.b.code(asm)))
    }
}

/// Whether each caption at `node` stands in the button or in an `if` there. No name is bound
/// on the way, so the button's list means the same in the caption's scope.
pub(crate) fn plain_caption(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => tag == "text",
        Node::When { .. } => node.children().all(plain_caption),
        _ => false,
    }
}

/// Whether a button's size and captions are written out, each side of a choice included.
pub(crate) fn known_face(attrs: &[Attr], children: &[Node]) -> bool {
    let size = attrs.iter().rfind(|a| a.name == "-exact-control-size");
    size.is_some_and(|a| literals(&a.value).is_some()) && children.iter().all(known_caption)
}

fn known_caption(node: &Node) -> bool {
    match node {
        Node::Element { positional, .. } => positional.iter().all(|t| literals(t).is_some()),
        _ => node.children().all(known_caption),
    }
}

/// The literal value of `name` among `attrs`, the last written.
fn literal<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a str> {
    match &attrs.iter().rev().find(|a| a.name == name)?.value {
        Expr::Str(v, _) => Some(v),
        _ => None,
    }
}

impl Lowerer<'_> {
    /// The `appearance: none` a `role="radiogroup"` takes when one of its
    /// radios paints itself, decided here once, as LLP 1104 D2 decides a
    /// button: a radio whose class or own rows write a background, border
    /// or radius on any arm (CSS UI 4 §7.2.1's disabling rows) makes the
    /// group the author's drawn control on every host, never the
    /// platform's segmented one (LLP 1115: what the author writes wins).
    /// None when the group says its own `appearance` or no radio paints.
    pub(crate) fn painted_radio_group(
        &self,
        attrs: &[Attr],
        class: &[Attr],
        children: &[Node],
        span: Span,
    ) -> Result<Option<Attr>, LowerError> {
        let all = || class.iter().chain(attrs);
        if literal(attrs, "role") != Some("radiogroup") || all().any(|a| a.name == "appearance") {
            return Ok(None);
        }
        if !self.paints_a_radio(children)? {
            return Ok(None);
        }
        // Written, as the author's paint is what asked for it: every host
        // keeps a group whose `appearance: none` is written as authored.
        Ok(Some(Attr {
            name: "appearance".into(),
            value: Expr::Str("none".into(), span),
            span,
            written: true,
        }))
    }

    /// Whether a `button role="radio"` among `nodes` (through `if`, `for`
    /// and `match`, the children a group's control is made of) writes a
    /// disabling row.
    fn paints_a_radio(&self, nodes: &[Node]) -> Result<bool, LowerError> {
        for node in nodes {
            let paints = match node {
                Node::Element { tag, attrs, .. }
                    if tag == "button" && literal(attrs, "role") == Some("radio") =>
                {
                    let omitted = self.without_inherited(attrs);
                    let attrs = omitted.as_deref().unwrap_or(attrs);
                    let class = self.class_rows(attrs)?.map(|(_, r)| r).unwrap_or_default();
                    class
                        .iter()
                        .chain(attrs)
                        .any(|a| rows(a).into_iter().any(crate::fields::disables))
                }
                Node::Element { .. } | Node::Use { .. } | Node::Children { .. } => false,
                node => {
                    let mut hit = false;
                    for list in node.child_lists() {
                        if self.paints_a_radio(list)? {
                            hit = true;
                            break;
                        }
                    }
                    hit
                }
            };
            if paints {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Why a default button is bare (LLP 1116.014 D1): the edit that fixes it
/// depends on which.
enum Bare {
    /// The face or an attribute on it: a native button's own.
    Face,
    /// An attribute of the button, as written, that CSS UI 4 §7.2.1 says
    /// drops the platform's appearance.
    Drops(String),
    /// Where it stands, or an attribute a native button lacks.
    Place,
    /// `buttonStyle` itself, which names its fix.
    Style,
}

/// A `buttonStyle` on a bare button: the edit that keeps the native button,
/// when there is one, then the edit that makes the custom face knowingly
/// custom, then why it is bare. A custom face takes no `-exact-sizing-titles` either.
fn button_style_edit(kind: &Bare, reason: &str, titles: bool) -> String {
    let custom = if titles {
        "for a custom face, remove `buttonStyle` and `-exact-sizing-titles` (or write `appearance=\"none\"` without them)"
    } else {
        "for a custom face, remove `buttonStyle` (or write `appearance=\"none\"` without it)"
    };
    match kind {
        // The reason leads: for the face it names the edit that keeps what
        // the attribute was for (LLP 1116.018).
        Bare::Face => format!(
            "{reason}. A native button's face is `text`s and a symbol `image`, the symbol sized by `font-size` on the `image` (`font-size=\"-exact-title3\"`); {custom}"
        ),
        Bare::Drops(written) => format!(
            "to keep the native button, remove `{written}` (it drops the platform's appearance); {custom}"
        ),
        Bare::Place => format!("{custom}. This button is bare: {reason}"),
        Bare::Style => reason.to_owned(),
    }
}
