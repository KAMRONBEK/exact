//! Local documents (LLP 1253.002 D1 and D4 and LLP 1231.000 D20).
use exact_core_plan::vocab::{NodeType, PropId};
use exact_plan::EventKind::{Close, Load, Message, Navigate};
use exact_plan::{BindingKind, EventKind, Opcode, Plan, StrId};
use std::{fs, path::Path};

pub fn selected(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .any(|n| n.node_type == NodeType::WebView as u8)
}

/// Keys are one-based declaration numbers. Computed sources may
/// supply HTML data at runtime but never add files to this catalogue.
pub fn documents(
    plan: &Plan,
    app: &Path,
    origin: bool,
    host: &str,
    interactive: bool,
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
    let handlers: &[_] = if interactive {
        &[Load, Message, Close, Navigate]
    } else {
        &[Load]
    };
    for (index, node) in plan.nodes.iter().enumerate() {
        if node.node_type != NodeType::WebView as u8 {
            continue;
        }
        let Frame {
            messages,
            closes,
            navigates,
            sandbox,
            src,
        } = frame(plan, node, handlers, &refuse)?;
        if navigates && (sandbox != Some("") || messages || closes) {
            return Err(refuse(
                r#"supports `navigate=` only on passive documents. Use sandbox="" without `message=` or `close=`. For scripts, remove `navigate=` and use sandbox="allow-scripts" with `message=`"#,
            ));
        }
        match sandbox {
            Some("") if !messages && !closes => {}
            Some("allow-scripts") if messages => {}
            _ if !interactive => return Err(refuse("requires an explicit empty sandbox")),
            _ => {
                return Err(format!(
                    r#"{host} iframe needs sandbox="" for a passive document, or sandbox="allow-scripts" with a message handler for a local interactive document."#
                ))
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
            return Err(refuse(
                "requires a local HTML file inside the app directory or a data:text/html source",
            ));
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
    sandbox: Option<&'a str>,
    src: Option<&'a str>,
}

fn frame<'a>(
    plan: &'a Plan,
    node: exact_plan::NodesRow,
    handlers: &[EventKind],
    refuse: impl Fn(&str) -> String,
) -> Result<Frame<'a>, String> {
    let literal = |expr| {
        exact_core_plan::direct(&plan.read_code_at(expr).0, Opcode::Str)
            .map(|id| plan.str(StrId(id)))
    };
    let mut messages = false;
    let mut closes = false;
    let mut navigates = false;
    for id in node.handlers.iter() {
        let event = plan.handler(id).event;
        if !handlers.contains(&event) {
            return Err(refuse(&format!(
                "does not support the `{}=` handler. Remove it from the iframe",
                event.name()
            )));
        }
        navigates |= event == Navigate;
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
            Some(PropId::Sandbox) => sandbox = literal(binding.expr),
            Some(prop)
                if [
                    "partition",
                    "zoom",
                    "name",
                    "appleAllowsBackForwardNavigationGestures",
                    "appleAllowsMagnification",
                    "appleInactiveSchedulingPolicy",
                ]
                .iter()
                .any(|key| PropId::from_name(key) == Some(prop)) =>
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
    let page = frame(plan, node, &[Load, Message], |reason| {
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
    use exact_core_plan::{binding_closed_values, node_bindings, BindingKey, FRAME_EVENTS};
    let refuse = |reason: &str| format!("Android iframe {reason}.");
    if frame(plan, node, &FRAME_EVENTS, refuse)?.navigates && vetoes(plan, node) {
        return Err(refuse(
            "follows a link after `navigate=` runs. Remove `preventDefault()` from its action",
        ));
    }
    for b in node_bindings(plan, &node) {
        if b.is_prop(PropId::Sandbox) && !matches!(b.direct_text(plan), Some("" | "allow-scripts"))
        {
            return Err(refuse(r#"requires sandbox="" or sandbox="allow-scripts""#));
        }
        if b.is_prop(PropId::Src)
            && binding_closed_values(plan, &b, |v| {
                let src = v.as_str()?;
                (html_data(src)
                    || exact_core_fetch::normalized_request_url(src)
                        .is_some_and(|url| url.starts_with("https://")))
                .then_some(())
            })
            .is_none()
        {
            return Err(refuse(
                "requires a checked `src`. Use an HTTPS address or a data:text/html page",
            ));
        }
    }
    Ok(())
}

fn vetoes(plan: &Plan, node: exact_plan::NodesRow) -> bool {
    node.handlers
        .iter()
        .map(|id| plan.handler(id))
        .filter(|h| h.event == Navigate)
        .flat_map(|h| {
            exact_plan::bytecode::instructions_of(plan.code_at(plan.action(h.action).body))
        })
        .flatten()
        .any(|op| {
            op.op == Opcode::Command && plan.str(StrId(op.args[0] as u32)) == "preventDefault"
        })
}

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
