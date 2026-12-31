//! Local documents (LLP 1253.002 D1 and D4 and LLP 1231.000 D20).
pub use exact_core_plan::frame_partition as kept;
use exact_core_plan::vocab::{NodeType, PropId, StyleId};
use exact_core_plan::{frame_veto, FRAME_EVENTS};
use exact_plan::EventKind::{Close, Load, Message, Navigate, Navigateerror, Newwindow};
use exact_plan::{BindingKind, EventKind, Opcode, Plan, StrId};
use std::{fs, path::Path};

pub fn selected(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .any(|n| n.node_type == NodeType::WebView as u8)
}

/// An image operation and the argument the reader supplies. The key of the
/// native props record is the statically selected source name.
pub fn illustration(plan: &Plan, node: &exact_plan::NodesRow) -> Option<(String, String)> {
    use exact_core_plan::{node_bindings, BindingKey};
    if node.node_type != NodeType::WebView as u8 {
        return None;
    }
    let b = node_bindings(plan, node).find(|b| b.is_prop(PropId::NativeViewProps))?;
    let key = exact_plan::bytecode::instructions_of(plan.code_at(b.expr))
        .next()?
        .ok()?;
    if key.op != Opcode::Str {
        return None;
    }
    let m = plan.module_named(plan.str(StrId(key.args[0] as u32)))?;
    if !m.send || !plan.str(m.package).starts_with("local/") {
        return None;
    }
    let meta: serde_json::Value = serde_json::from_str(plan.str(m.substitute)).ok()?;
    let path = meta["readerArguments"].as_array()?.last()?.as_str()?;
    Some((
        format!("{}.{}", plan.str(m.package), plan.str(m.declared)),
        path.into(),
    ))
}

/// The first action follows its reader in the same branch, even with no box.
pub fn selection(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .filter(|n| n.node_type == NodeType::WebView as u8)
        .any(|reader| {
            plan.nodes.iter().any(|n| {
                n.parent == reader.parent
                    && n.arm == reader.arm
                    && n.surface == reader.surface
                    && reader.order.checked_add(1) == Some(n.order)
                    && exact_core_plan::node_bindings(plan, &n).any(|binding| {
                        exact_core_plan::native_tables::binding_uses_menu_placement(
                            plan,
                            &binding,
                            "selection",
                        )
                    })
            })
        })
}

/// Whether an `iframe` of the app shows web pages.
pub fn web_pages(plan: &Plan) -> bool {
    let mut nodes = plan.nodes.iter();
    nodes.any(|n| n.node_type == NodeType::WebView as u8 && web_page(plan, &n))
}

/// Whether an `iframe` can only ever show HTTPS addresses that the app names.
pub fn web_page(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_core_plan::{binding_closed_values, node_bindings, BindingKey};
    let secure = |value: exact_plan::Value| {
        let url = exact_core_fetch::normalized_request_url(value.as_str()?)?;
        url.starts_with("https://").then_some(())
    };
    let mut sources = node_bindings(plan, node).filter(|b| b.is_prop(PropId::Src));
    sources.any(|b| binding_closed_values(plan, &b, secure).is_some())
}

/// Whether an `iframe` names an HTML file of the app, which a package then has to hold.
pub fn names_file(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    let source = setting(plan, node, PropId::Src).flatten();
    source.is_some_and(|src| !html_data(src)) && !web_page(plan, node)
}

/// Whether controls of the app cover an edge of an `iframe`.
pub fn covered(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .any(|node| node.node_type == NodeType::WebView as u8 && covers(plan, &node).is_some())
}

/// The first `scroll-padding` of an `iframe`, by its CSS name.
fn covers(plan: &Plan, node: &exact_plan::NodesRow) -> Option<&'static str> {
    use exact_core_plan::{node_bindings, BindingKey};
    let edges = [
        (StyleId::ScrollPaddingTop, "scroll-padding-top"),
        (StyleId::ScrollPaddingRight, "scroll-padding-right"),
        (StyleId::ScrollPaddingBottom, "scroll-padding-bottom"),
        (StyleId::ScrollPaddingLeft, "scroll-padding-left"),
    ];
    node_bindings(plan, node).find_map(|b| {
        edges
            .iter()
            .find(|edge| b.is_style(edge.0))
            .map(|edge| edge.1)
    })
}

fn refuse_cover(
    plan: &Plan,
    node: &exact_plan::NodesRow,
    refuse: &dyn Fn(&str) -> String,
) -> Result<(), String> {
    covers(plan, node).map_or(Ok(()), |edge| {
        Err(refuse(&format!(
            "cannot keep its document clear of a control over it. Remove `{edge}` and put the control beside the iframe"
        )))
    })
}

/// Whether an `iframe` of the app needs AndroidX WebKit: storage of its own, or messages from
/// a web page.
pub fn tabs(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node.node_type == NodeType::WebView as u8
            && [PropId::Partition, PropId::MessageOrigins]
                .into_iter()
                .any(|prop| setting(plan, &node, prop).is_some())
    })
}

/// A setting of the `iframe`, with its text if that is a literal.
fn setting<'a>(
    plan: &'a Plan,
    node: &exact_plan::NodesRow,
    prop: PropId,
) -> Option<Option<&'a str>> {
    use exact_core_plan::{node_bindings, BindingKey};
    let binding = node_bindings(plan, node).find(|b| b.is_prop(prop))?;
    Some(binding.direct_text(plan))
}

/// Whether this document also reports attempts to leave without a press.
pub fn reports_all(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    setting(plan, node, PropId::FrameNavigation) == Some(Some("all"))
}

/// An address that `navigate` can go to, as a browser writes it.
pub fn page_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("about:blank") {
        return Some("about:blank".into());
    }
    exact_core_fetch::normalized_request_url(text)
}

/// How a host shows web pages in an `iframe`, beside the documents of the app.
#[derive(Clone, Copy)]
pub struct Web {
    /// The words of `sandbox` that it knows beside `allow-scripts`.
    pub allows: &'static [&'static str],
    /// It tells the app where a page goes, with the events of `FRAME_EVENTS` after `load`.
    pub moves: bool,
}

/// Keys are one-based declaration numbers. Computed sources may
/// supply HTML data at runtime but never add files to this catalogue.
/// A document with scripts needs a message or link handler.
/// Web pages are not in the catalogue.
pub fn documents(
    plan: &Plan,
    app: &Path,
    origin: bool,
    host: &str,
    events: &[EventKind],
    web: Option<Web>,
) -> Result<Vec<(usize, String)>, String> {
    let mut docs = Vec::new();
    if !selected(plan) {
        return Ok(docs);
    }
    let root = app
        .canonicalize()
        .map_err(|e| format!("{host} iframe app directory: {e}"))?;
    let refuse = |reason: &str| format!("{host} iframe {reason}.");
    if origin {
        return Err(refuse("requires native Core"));
    }
    if root.join("delivery.json").is_file() {
        return Err(format!("{host} iframe documents must ship with their plan. Remove delivery.json and distribute a new app bundle when the document changes."));
    }
    // A page of the web refuses the last two with a reason of its own.
    let moves = web.is_some_and(|web| web.moves);
    let of_pages = [
        &FRAME_EVENTS[..if moves { FRAME_EVENTS.len() } else { 1 }],
        &[Message, Close],
    ]
    .concat();
    for (index, node) in plan.nodes.iter().enumerate() {
        if node.node_type != NodeType::WebView as u8 {
            continue;
        }
        if !matches!(host, "macOS" | "iOS") {
            refuse_cover(plan, &node, &refuse)?;
        }
        let page = web.filter(|_| web_page(plan, &node));
        if matches!(host, "macOS" | "iOS") && web_page(plan, &node) {
            let page = frame(
                plan,
                node,
                &[Load, Navigate, Message, Close],
                false,
                &refuse,
            )?;
            if page.messages || page.closes {
                return Err(refuse(
                    "exchanges messages only with local documents. Remove `message=` and `close=` from the web page",
                ));
            }
            if setting(plan, &node, PropId::NativeViewProps).is_some() {
                return Err(refuse("cannot use `fetch=` on a web page. Remove `fetch=`"));
            }
            if !page.navigates || !matches!(page.sandbox, Some("" | "allow-scripts")) {
                return Err(refuse(
                    r#"with an HTTPS address needs `navigate=` and sandbox="" or sandbox="allow-scripts""#,
                ));
            }
            use exact_core_plan::{node_bindings, BindingKey};
            if exact_core_plan::presentation::fits_document(plan, &node)
                || !node_bindings(plan, &node).any(|binding| binding.is_style(StyleId::Height))
            {
                return Err(refuse(FITS));
            }
            continue;
        }
        let mut heard = node.handlers.iter().map(|id| plan.handler(id).event);
        if let Some(event) = heard.find(|e| {
            moves && page.is_none() && FRAME_EVENTS[1..].contains(e) && !events.contains(e)
        }) {
            return Err(refuse(&format!(
                "reports `{}=` only of a web page. Give the iframe an https:// address, or remove the handler",
                event.name()
            )));
        }
        let Frame {
            messages,
            closes,
            navigates,
            loses,
            sandbox,
            src,
        } = frame(
            plan,
            node,
            if page.is_some() { &of_pages } else { events },
            false,
            &refuse,
        )?;
        if setting(plan, &node, PropId::NativeViewProps).is_some() {
            if !matches!(host, "macOS" | "iOS") {
                return Err(refuse(FETCH));
            }
            if illustration(plan, &node).is_none() || sandbox != Some("") || messages || closes {
                return Err(refuse(
                    r#"requires a local image operation and sandbox="" without message= or close= for `fetch=`"#,
                ));
            }
        }
        if let Some(web) = page {
            if exact_core_plan::presentation::fits_document(plan, &node) {
                return Err(refuse(FITS));
            }
            let known = |token| token == "allow-scripts" || web.allows.contains(&token);
            if messages || closes || !sandbox.is_some_and(|s| s.split_ascii_whitespace().all(known))
            {
                let words = [&["allow-scripts"], web.allows].concat().join(", ");
                return Err(refuse(&format!(
                    r#"with a web page needs sandbox="", which can hold {words}, and no `message=` or `close=`. Only a document of the app exchanges messages"#
                )));
            }
            continue;
        }
        if loses && (sandbox != Some("") || messages || closes) {
            return Err(refuse(
                r#"supports `navigateerror=` only on passive documents. Use sandbox="" without `message=` or `close=`, or remove `navigateerror=`"#,
            ));
        }
        if host == "macOS" && closes && !messages {
            return Err(refuse(
                r#"needs `message=` with sandbox="allow-scripts" for `close=`. Add the message handler or remove `close=`"#,
            ));
        }
        match sandbox {
            Some("") if !messages && !closes => {}
            Some("allow-scripts") if messages || navigates => {}
            _ if !events.contains(&Message) => {
                return Err(refuse(
                    r#"needs sandbox="" for a passive document, or sandbox="allow-scripts" with `navigate=` to report pressed links"#,
                ));
            }
            _ => {
                return Err(refuse(
                    r#"needs sandbox="" for a passive document, or sandbox="allow-scripts" with a message handler or `navigate=` for a local interactive document"#,
                ));
            }
        }
        let Some(src) = src else {
            // Computed sources can only supply HTML data. They never name bundle files.
            continue;
        };
        if html_data(src) {
            continue;
        }
        let path = src
            .strip_prefix("app:/")
            .or_else(|| src.strip_prefix('/'))
            .unwrap_or(src);
        let path = path.strip_prefix("./").unwrap_or(path);
        if path.contains([':', '?', '#', '\\'])
            || path.split('/').any(|s| matches!(s, "" | "." | ".."))
            || !matches!(
                Path::new(path).extension().and_then(|e| e.to_str()),
                Some("html" | "htm")
            )
        {
            return Err(refuse(match web.is_some() {
                true => "requires an HTTPS address, a local HTML file inside the app directory or a data:text/html source",
                false => "requires a local HTML file inside the app directory or a data:text/html source",
            }));
        }
        let file = root
            .join(path)
            .canonicalize()
            .map_err(|e| refuse(&format!("cannot read {src:?} ({e})")))?;
        if !file.starts_with(&root) || !file.is_file() {
            return Err(refuse("must resolve to a file inside the app directory"));
        }
        let body = fs::read_to_string(file)
            .map_err(|e| refuse(&format!("requires UTF-8 HTML at {src:?} ({e})")))?;
        docs.push((index + 1, body));
    }
    Ok(docs)
}

struct Frame<'a> {
    messages: bool,
    closes: bool,
    navigates: bool,
    loses: bool,
    sandbox: Option<&'a str>,
    src: Option<&'a str>,
}

fn frame<'a>(
    plan: &'a Plan,
    node: exact_plan::NodesRow,
    handlers: &[EventKind],
    tabs: bool,
    refuse: impl Fn(&str) -> String,
) -> Result<Frame<'a>, String> {
    let literal = |expr| {
        exact_core_plan::direct(&plan.read_code_at(expr).0, Opcode::Str)
            .map(|id| plan.str(StrId(id)))
    };
    let mut messages = false;
    let mut closes = false;
    let mut navigates = false;
    let mut loses = false;
    for id in node.handlers.iter() {
        let event = plan.handler(id).event;
        if !handlers.contains(&event) {
            return Err(refuse(&format!(
                "does not support the `{}=` handler. Remove it from the iframe",
                event.name()
            )));
        }
        if event == EventKind::Scroll {
            let handler = plan.handler(id);
            if plan.action(handler.action).params.len > handler.args.len + 2 {
                return Err(refuse(
                    "reports `scroll=` as two numbers. Take `left` and `top` without a `ScrollEvent`",
                ));
            }
        }
        navigates |= event == Navigate;
        loses |= event == Navigateerror;
        messages |= event == Message;
        closes |= event == Close;
    }
    let mut src = None;
    let mut sandbox = None;
    for binding in node.bindings.iter().map(|id| plan.binding(id)) {
        if binding.kind != BindingKind::Prop {
            continue;
        }
        match PropId::from_wire(binding.id) {
            Some(PropId::Src) => src = Some(literal(binding.expr)),
            Some(PropId::FrameNavigation) => {
                if literal(binding.expr) != Some("all") || frame_veto(plan, node) != Some(true) {
                    return Err(refuse(
                        r#"takes `-exact-navigation="all"` with a `navigate=` action that calls `preventDefault()` before any branch. Add that action or remove `-exact-navigation`"#,
                    ));
                }
            }
            Some(PropId::Sandbox) => sandbox = literal(binding.expr),
            Some(prop @ (PropId::ScrollLeft | PropId::ScrollTop))
                if !handlers.contains(&EventKind::Scroll) =>
            {
                return Err(refuse(&format!(
                    "always opens its document at the start. Remove `{}`",
                    prop.name()
                )));
            }
            Some(prop)
                if [
                    "partition",
                    "messageOrigins",
                    "zoom",
                    "name",
                    "appleAllowsBackForwardNavigationGestures",
                    "appleAllowsMagnification",
                    "appleInactiveSchedulingPolicy",
                ]
                .iter()
                .any(|key| PropId::from_name(key) == Some(prop))
                    && !(tabs && matches!(prop, PropId::Partition | PropId::MessageOrigins)) =>
            {
                return Err(refuse(&format!(
                    "cannot use browser or partition settings. Remove `{}`",
                    prop.name()
                )));
            }
            _ => {}
        }
    }
    Ok(Frame {
        messages,
        closes,
        navigates,
        loses,
        sandbox,
        src: src.ok_or_else(|| refuse("requires a source"))?,
    })
}

/// A slot can expand to several declarations of the same bundled page.
/// Check each declaration before sharing the immutable files between them.
pub fn bundled_entry(plan: &Plan) -> Result<(Vec<usize>, &str), String> {
    let mut sites = Vec::new();
    let mut entry = None;
    for (index, node) in plan.nodes.iter().enumerate() {
        if node.node_type != NodeType::WebView as u8 {
            continue;
        }
        let src = bundled_source(plan, node)?;
        if entry.is_some_and(|first| first != src) {
            return Err("Bundled iframes must use the same entry.".into());
        }
        entry = Some(src);
        sites.push(index + 1);
    }
    Ok((sites, entry.ok_or("The bundled page requires an iframe.")?))
}

fn bundled_source(plan: &Plan, node: exact_plan::NodesRow) -> Result<&str, String> {
    let page = frame(plan, node, &[Load, Message], false, |reason| {
        format!("Bundled iframe {reason}.")
    })?;
    let mut tokens = page.sandbox.unwrap_or_default().split_ascii_whitespace();
    let ok_sandbox = matches!(
        (tokens.next(), tokens.next(), tokens.next()),
        (Some("allow-scripts"), Some("allow-same-origin"), None)
            | (Some("allow-same-origin"), Some("allow-scripts"), None)
    );
    if !page.messages || !ok_sandbox {
        return Err(r#"A bundled page needs sandbox="allow-scripts allow-same-origin", a message handler and no close handler."#.into());
    }
    page.src
        .ok_or_else(|| "The bundled page requires a literal source.".into())
}

fn html_data(src: &str) -> bool {
    src.split_once(',').is_some_and(|(header, _)| {
        header.eq_ignore_ascii_case("data:text/html")
            || header.eq_ignore_ascii_case("data:text/html;charset=utf-8")
            || header.eq_ignore_ascii_case("data:text/html;base64")
            || header.eq_ignore_ascii_case("data:text/html;charset=utf-8;base64")
    })
}

pub(crate) fn android(plan: &Plan, node: exact_plan::NodesRow) -> Result<(), String> {
    use exact_core_plan::{binding_closed_values, node_bindings, BindingKey};
    let refuse = |reason: &str| format!("Android iframe {reason}.");
    if setting(plan, &node, PropId::NativeViewProps).is_some() {
        return Err(refuse(FETCH));
    }
    refuse_cover(plan, &node, &refuse)?;
    let partition = setting(plan, &node, PropId::Partition);
    let origins = setting(plan, &node, PropId::MessageOrigins);
    let hears = exact_core_plan::handles(plan, &node, Message);
    if hears && origins.is_none() {
        return Err(refuse(
            r#"takes `message=` only from the web pages that the app trusts. Name their origins, as in messageOrigins="https://pay.example.com""#,
        ));
    }
    let opens = exact_core_plan::handles(plan, &node, Newwindow);
    if partition.is_none() && opens {
        return Err(refuse(
            r#"opens no window without storage of its own. Add a `partition`, or remove `newwindow=`"#,
        ));
    }
    let events = [&FRAME_EVENTS[..], &[Message, Newwindow]].concat();
    let page = frame(plan, node, &events, true, refuse)?;
    let veto = frame_veto(plan, node).ok_or_else(|| refuse(DECIDES))?;
    if veto && ((page.sandbox.is_none() && partition.is_none()) || opens || origins.is_some()) {
        return Err(refuse(VETO));
    }
    let names = node_bindings(plan, &node).filter(|b| b.is_prop(PropId::Partition));
    let unkept = |name: exact_plan::Value| name.as_str().and_then(kept).is_none();
    if names.into_iter().any(|b| {
        let mut closed = false;
        binding_closed_values(plan, &b, |name| {
            closed |= unkept(name);
            Some(())
        });
        // The app computes some names. Those written beside them are known here.
        closed || exact_core_plan::written_results(plan, b.expr).any(unkept)
    }) {
        return Err(refuse(
            r#"keeps the cookies and storage of a partition across launches. Write its name after `persist:`, as in partition="persist:work". A name has 1 to 64 of A-Z a-z 0-9 . _ -"#,
        ));
    }
    if let Some(origins) = origins {
        if !hears {
            return Err(refuse(
                "hears no message. Add `message=` or remove `messageOrigins`",
            ));
        }
        if partition.is_none() && page.sandbox != Some("allow-scripts") {
            return Err(refuse(
                r#"runs no script that could send a message. Add sandbox="allow-scripts" or a `partition`"#,
            ));
        }
        let mut names = origins
            .unwrap_or_default()
            .split_ascii_whitespace()
            .peekable();
        if names.peek().is_none() || !names.all(trusted) {
            return Err(refuse(
                r#"needs each origin in `messageOrigins` as a literal such as https://pay.example.com, in lowercase, with no path. Put a space between two. HTTP works for localhost only"#,
            ));
        }
    }
    let tab = partition.or(origins).is_some();
    for b in node_bindings(plan, &node) {
        if b.is_prop(PropId::Sandbox) && !matches!(b.direct_text(plan), Some("" | "allow-scripts"))
        {
            return Err(refuse(r#"requires sandbox="" or sandbox="allow-scripts""#));
        }
        if b.is_prop(PropId::Src)
            && binding_closed_values(plan, &b, |v| {
                let src = v.as_str()?;
                (html_data(src) && !tab
                    // A message names its page on one line.
                    || !(tab && src.contains('\n'))
                        && exact_core_fetch::normalized_request_url(src)
                            .is_some_and(|url| url.starts_with("https://")))
                .then_some(())
            })
            .is_none()
        {
            return Err(refuse(if veto {
                VETO
            } else if tab {
                "with a `partition` or `messageOrigins` requires a checked `src`. Use an HTTPS address on one line"
            } else {
                "requires a checked `src`. Use an HTTPS address or a data:text/html page"
            }));
        }
    }
    Ok(())
}

/// Whether the text is an origin that no other host on the network can speak for.
fn trusted(origin: &str) -> bool {
    let local = origin
        .strip_prefix("http://localhost")
        .is_some_and(|port| port.is_empty() || port.starts_with(':'));
    // No wildcard and no user name, which are no part of an origin.
    (origin.starts_with("https://") || local)
        && !origin.contains(['*', '@'])
        && exact_core_fetch::normalized_request_url(origin)
            .is_some_and(|url| url.strip_suffix('/') == Some(origin))
}

const FETCH: &str =
    "cannot use `fetch=`. Put the pictures into the page as data: addresses on this host";

const FITS: &str = r#"takes its height only from a document of the app. Give a web page a `height` and remove `frame-sizing="content-height"`"#;

const VETO: &str = r#"takes `preventDefault()` on a sandboxed HTTPS or data:text/html page or an HTTPS page with a `partition`. Omit `newwindow=` and `messageOrigins` or remove `preventDefault()`"#;

const DECIDES: &str =
    "must decide before `navigate=` runs. Move `preventDefault()` before any branch or remove it";

// Lowering appends a third argument to iframe posts and emits None for
// an omitted ignoreCache. Canvas posts have only the text and surface name.
pub(crate) fn android_command(plan: &Plan) -> Option<String> {
    for action in plan.actions.iter() {
        let mut last = None;
        for op in exact_plan::bytecode::instructions_of(plan.code_at(action.body)).flatten() {
            if op.op == Opcode::Command {
                match plan.str(StrId(op.args[0] as u32)) {
                    "reload" if op.args[1] != 0 && last != Some(Opcode::None) => {
                        return Some("cannot use `ignoreCache`. Call `reload(id)`".into())
                    }
                    "postMessage" if op.args[1] == 3 => {
                        return Some(
                            "cannot receive `postMessage`. Remove the call or name a canvas".into(),
                        )
                    }
                    _ => {}
                }
            }
            last = Some(op.op);
        }
    }
    None
}
