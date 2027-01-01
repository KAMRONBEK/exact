//! HTML's `details` and its `summary`. State holds `open`, so the summary is a pressable that
//! runs the `toggle` action with the event's record. A browser hides the content of a closed
//! disclosure itself. Elsewhere a column that `open` displays holds the content, which stays
//! mounted while it is closed, as in HTML, and the summary shows the platform's symbol.

use super::*;
use contract_syntax::Nodes;

const FORM: &str = "write `details open=expanded toggle=changed:` with `summary \"…\"` as its first child, and set the state with `expanded = e.newState == \"open\"` in `action changed(e: ToggleEvent)`";

const EXPANDED: &str = "aria-expanded";

fn refuse<T>(message: String, span: Span) -> Result<T, LowerError> {
    err("lower-details", message, span)
}

/// Whether the node is a summary, or a condition or loop that holds one.
fn holds_summary(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => tag == "summary",
        Node::Use { .. } => false,
        _ => node.children().any(holds_summary),
    }
}

fn attr(name: &str, value: Expr, span: Span) -> Attr {
    Attr {
        name: name.into(),
        value,
        span,
        written: false,
    }
}

/// Whether the platform draws the indicator after the label, at the far edge.
fn trails(host: Option<&str>) -> bool {
    matches!(host, Some("ios" | "android" | "windows"))
}

/// Material's `expand_more` and `expand_less` as icons that only a plan with a disclosure holds.
const EXPAND_MORE: &str = "icon||0 0 24 24|M16.59 8.59 12 13.17 7.41 8.59 6 10l6 6 6-6Z|";
const EXPAND_LESS: &str = "icon||0 0 24 24|M12 8l-6 6 1.41 1.41L12 10.83l4.59 4.58L18 14Z|";
/// WinUI's `ChevronDown` and `ChevronUp`. The host tells two icons apart by their Apple names.
const CHEVRON_DOWN: &str =
    "icon|chevron.down|0 0 16 16|M3.35 5.65 8 10.3l4.65-4.65.7.7L8 11.7 2.65 6.35Z|";
const CHEVRON_UP: &str =
    "icon|chevron.up|0 0 16 16|M3.35 10.35 8 5.7l4.65 4.65.7-.7L8 4.3 2.65 9.65Z|";

/// The platform's indicator: a symbol that points along the line and turns down when the
/// content shows. The symbol mirrors by writing direction. The symbol of Android and of Windows
/// points down and turns up. As in a browser, a summary that its author lays out with `display`
/// shows none.
fn indicator(host: Option<&str>, open: &Expr, gap: f64, span: Span, instance: u32) -> Node {
    let word = |s: &str| Expr::Str(s.into(), span);
    let number = |name: &str, value| attr(name, Expr::Number(value, span), span);
    let mut attrs = vec![
        attr("alt", word(""), span),
        attr("object-fit", word("contain"), span),
        number("flex-shrink", 0.0),
        number("font-weight", 600.0),
    ];
    let (closed, opened) = match host {
        // The Linux host draws these two as GTK's `pan-end-symbolic` and `pan-down-symbolic`.
        Some("linux") => (
            "sf/arrowtriangle.forward.fill",
            "sf/arrowtriangle.down.fill",
        ),
        Some("android") => (EXPAND_MORE, EXPAND_LESS),
        Some("windows") => (CHEVRON_DOWN, CHEVRON_UP),
        _ => ("sf/chevron.forward", "sf/chevron.down"),
    };
    attrs.extend(match host {
        // UICellAccessory.outlineDisclosure: a cell's chevron in the secondary colour.
        Some("ios") => vec![
            attr("width", word("0.82em"), span),
            attr("height", word("0.82em"), span),
            attr("margin-inline-start", word("auto"), span),
            attr("color", word("-exact-secondary-label"), span),
        ],
        // Material's icon size, in the colour of the label.
        Some("android") => vec![
            number("width", 24.0),
            number("height", 24.0),
            attr("margin-inline-start", word("auto"), span),
        ],
        // WinUI's Expander: a chevron in the colour of the label.
        Some("windows") => vec![
            number("width", 16.0),
            number("height", 16.0),
            attr("margin-inline-start", word("auto"), span),
        ],
        // GtkExpander: the label follows the arrow at once, in the same colour.
        Some("linux") => vec![
            number("width", 16.0),
            number("height", 16.0),
            number("margin-inline-end", -gap),
        ],
        // AppKit's form: the label starts 2 points after the symbol, closer than the row's `gap`.
        _ => vec![
            number("width", 11.0),
            number("height", 11.0),
            number("font-size", 10.0),
            number("margin-inline-end", 2.0 - gap),
            attr("color", word("-exact-tertiary-label"), span),
        ],
    });
    let symbol = Expr::Ternary(
        Box::new(open.clone()),
        Box::new(word(&format!("symbol:{opened}"))),
        Box::new(word(&format!("symbol:{closed}"))),
        span,
    );
    Node::Element {
        tag: "image".into(),
        positional: vec![symbol],
        attrs,
        children: Nodes::new(),
        span,
        instance,
    }
}

/// What `a` is on the disclosure itself: nothing where the summary carries it, and the
/// expanded state in a browser, which draws from it.
pub(super) fn own(tag: &str, a: &Attr, native: bool) -> Option<Option<Attr>> {
    match a.name.as_str() {
        _ if tag != "details" => None,
        "open" if !native => Some(Some(Attr {
            name: EXPANDED.into(),
            ..a.clone()
        })),
        "open" | "toggle" => Some(None),
        _ => None,
    }
}

impl Lowerer<'_> {
    /// The disclosure's children, with the state and its action on the summary.
    pub(super) fn disclosure(
        &self,
        (tag, parent): (&str, Option<&str>),
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
        (span, instance): (Span, u32),
    ) -> Result<Option<Vec<Node>>, LowerError> {
        if tag == "summary" && parent != Some("details") {
            return refuse("Put `summary` directly inside a `details`.".into(), span);
        }
        if tag != "details" {
            return Ok(None);
        }
        let host = self.cx.shortcut_platform;
        if self.profile == Profile::Terminal || host == Some("tvos") {
            return refuse(
                "This host has no `details`. Keep `open` in state, toggle it from a `button` with `aria-expanded=open`, show the content `if open`, and call `focus(\"id\")` for the button when it closes.".into(),
                span,
            );
        }
        let Some((Node::Element { attrs: label, .. }, content)) = children
            .split_first()
            .filter(|(first, _)| holds_summary(first))
        else {
            return refuse(
                format!(
                    "A `details` starts with its `summary`, which names it and opens it: {FORM}."
                ),
                children.first().map_or(span, Node::span),
            );
        };
        if let Some(second) = content.iter().find(|n| holds_summary(n)) {
            return refuse("A `details` has one `summary`.".into(), second.span());
        }
        if let Some(a) = label.iter().find(|a| a.name == "press") {
            return refuse(
                "A `summary` runs the `toggle` of its `details`. Move the action there.".into(),
                a.span,
            );
        }
        if let Some(a) = attrs.iter().chain(label).find(|a| a.name == EXPANDED) {
            return refuse(
                format!("A `details` tells by itself whether it is open. Remove `{EXPANDED}`."),
                a.span,
            );
        }
        let last = |name: &str| attrs.iter().rev().find(|a| a.name == name);
        let (open, toggle) = match (last("open"), last("toggle")) {
            (Some(open), Some(toggle)) => (open, toggle),
            (None, None) if matches!(host, None | Some("web")) => return Ok(None),
            (None, None) => {
                return refuse(
                    format!("Only a browser keeps the state of a `details`. Here the app holds it: {FORM}."),
                    span,
                )
            }
            (open, toggle) => {
                return refuse(
                    format!("`open` and `toggle` of a `details` come together, so that state follows the disclosure: {FORM}."),
                    open.or(toggle).map_or(span, |a| a.span),
                )
            }
        };
        let ty = contract_types::infer(&open.value, scope, &self.types.shapes);
        if let Some(ty) = ty.ok().filter(|ty| *ty != Ty::Bool) {
            return refuse(
                format!("`open` of a `details` is true or false; this is `{ty}`."),
                open.span,
            );
        }
        let (name, args, _, params) = self.handler_target(toggle)?;
        let mut args = args.to_vec();
        if args.len() < params.len() {
            let state = |now: &str, other: &str| {
                let word = |s: &str| Box::new(Expr::Str(s.into(), toggle.span));
                let open = Box::new(open.value.clone());
                Box::new(Expr::Ternary(open, word(now), word(other), toggle.span))
            };
            let field = |name: &str, value| Expr::NamedArg(name.into(), value, toggle.span);
            args.push(Expr::Call(
                "ToggleEvent".into(),
                vec![
                    field("oldState", state("open", "closed")),
                    field("newState", state("closed", "open")),
                ]
                .into(),
                toggle.span,
            ));
        }
        let expanded = attr(EXPANDED, open.value.clone(), open.span);
        let press = Expr::Call(name.to_owned(), args.into(), toggle.span);
        let class = self.class_rows(label)?;
        let mut own = class.iter().flat_map(|(_, rows)| rows).chain(label);
        let laid_out = own.any(|a| a.name == "display");
        let mut children = children.to_vec();
        if let Node::Element { attrs, .. } = &mut children[0] {
            attrs.push(expanded);
            attrs.push(attr("press", press, toggle.span));
        }
        if self.cx.native_scene {
            if let Node::Element {
                attrs, children, ..
            } = &mut children[0]
            {
                attrs.push(attr("role", Expr::Str("button".into(), span), span));
                if host == Some("macos") {
                    // As in a browser, Return opens it too. AppKit leaves Return to the window.
                    let itself = Expr::Str("descendants".into(), span);
                    attrs.push(attr("-exact-return-presses", itself, span));
                }
                let drawn = host.is_some_and(|h| h != "web") && !laid_out;
                let gap = grouped::summary(attrs, drawn, host, span);
                if drawn {
                    let chevron = indicator(host, &open.value, gap, open.span, instance);
                    let at = if trails(host) { children.len() } else { 0 };
                    children.insert(at, chevron);
                }
            }
            let word = |s: &str| Box::new(Expr::Str(s.into(), span));
            let shown = Expr::Ternary(
                Box::new(open.value.clone()),
                word("flex"),
                word("none"),
                span,
            );
            let content = children.split_off(1);
            children.push(Node::Element {
                tag: "column".into(),
                positional: Vec::new(),
                attrs: vec![
                    attr("display", shown, span),
                    crate::system_spacing::wrapper(span),
                ],
                children: content.into(),
                span,
                instance,
            });
        }
        Ok(Some(children))
    }
}
