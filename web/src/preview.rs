//! Sandboxed preview frames for standalone web documents (LLP 1241).
use crate::plan::Plan;
use crate::projection::props;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{EventKind, NodesRow};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use url::Url;

/// The source of a local document in `frame-src` and in `web_previews`.
const LOCAL: &str = "data:";
const SELF: &str = "'self'";
/// The `web_previews.paths` of an app that only `exact dev` serves previews for.
const DEV: &str = "dev";
/// Stands in the pages of `exact dev` for the origin of its preview server, which the server
/// writes for each request because it depends on the address that the browser used.
pub const DEV_ORIGIN: &str = "http://exact-dev-preview.invalid";

/// Only an incompatible proxy address needs a check before the first build.
/// Resolve imports and component calls without compiling a plan. A literal
/// frame on another server leaves the declared preview paths unused.
pub fn uses_preview_paths(app: &Path) -> bool {
    use contract_syntax::{Expr, Node};

    if !contract::Manifest::read(app).is_ok_and(|m| m.json["web_previews"]["paths"].is_string()) {
        return false;
    }
    let mut session = contract::CompileSession::for_target(Some("web"));
    let entry = app.join("app.contract");
    let Ok((_, expanded)) = contract::load_program_for_verification(&mut session, &entry) else {
        return false;
    };
    for node in Node::walk_once(&expanded.root.view) {
        let Node::Element { tag, attrs, .. } = node else {
            continue;
        };
        if tag != "iframe" {
            continue;
        }
        if let Some(src) = attrs.iter().find(|attr| attr.name == "src") {
            match &src.value {
                Expr::Str(source, _) if !root_relative(source) => continue,
                _ => return true,
            }
        }
    }
    false
}

/// Whether the pages of a development site load previews from [`DEV_ORIGIN`].
pub fn needs_dev_origin(site: &Path) -> bool {
    let files = std::fs::read_dir(site).into_iter().flatten().flatten();
    files
        .filter(|file| file.file_name().to_string_lossy().starts_with(MODULE))
        .any(|file| {
            std::fs::read_to_string(file.path()).is_ok_and(|text| text.contains("previewPaths"))
        })
}

const MODULE: &str = "exact-preview.";

/// The editor is the sole ancestor of documents served on the preview origin.
pub fn preview_policy(policy: &str, editor: &str) -> String {
    policy.replacen(
        "; frame-ancestors 'self'",
        &format!("; frame-ancestors {editor}"),
        1,
    )
}

pub(crate) struct Deployment {
    paths: String,
    pub editor: String,
}

impl Deployment {
    pub fn record(self, result: &mut Value) {
        // A split reader records the same policies twice. Include the other pages
        // that have a policy of their own, such as a scripted not-found page.
        let documents = result
            .get("reader_policies")
            .or_else(|| result.pointer("/regions/policies"));
        let rows = [documents, result.get("head_policies")]
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .flatten()
            .map(|(file, policy)| {
                let policy = preview_policy(policy.as_str().unwrap(), &self.editor);
                (file.clone(), Value::String(policy))
            })
            .collect();
        result["web_previews"] = json!({"paths": self.paths, "editor": self.editor});
        result["preview_policies"] = Value::Object(rows);
    }
}

/// `web_previews` in the manifest.
struct Policy {
    /// Includes `paths`.
    origins: BTreeSet<String>,
    /// The origin that serves root-relative paths in place of the page's own.
    paths: Option<String>,
}

pub struct Previews {
    origins: BTreeSet<String>,
    paths: Option<String>,
    live: bool,
    messages: bool,
    local_literal: bool,
    local_binding: bool,
}

/// Tells `preview.js`, which can mount a frame first, that the frame's `message` action is
/// attached. Goes after the part that replays the document's early events, because `load` comes
/// before the messages.
const HEARS: &str = "if(row.event[0]==='message'){n._hears?.();n._hears=null;}";

fn hears(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::WebView as u8
        && crate::active::events::handles(plan, node, EventKind::Message)
}

/// Reported on delivery, so a frame without a `message` action never reports. Neither does one that
/// has lost its messages.
const DROPPED: &str = "if (dropped && current()) console.warn(`exact: dropped the oldest ${dropped} of a preview's messages. Exact keeps 32 messages or 64 KiB until the page is ready.`);
        ";

/// The part of `attachEvent` that hands a frame the messages kept for it.
pub(crate) fn attached(plan: &Plan) -> &'static str {
    let mut nodes = plan.view_nodes();
    crate::control_emission::pick(nodes.any(|(_, node)| hears(plan, &node)), HEARS)
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct FrameSizing {
    passive: bool,
    managed: BTreeSet<usize>,
}

impl FrameSizing {
    pub fn record(&mut self, plan: &Plan, site: usize, node: &NodesRow) {
        if managed(plan, node) {
            self.managed.insert(site);
        } else {
            self.passive = true;
        }
    }

    pub fn display(&self, site: usize, css: String) -> String {
        if self.managed.contains(&site) {
            grid_display(css)
        } else {
            css
        }
    }
}

/// Pointer media rules are lowered before admission collects the frame sites.
pub(crate) fn pointer_grid(plan: &Plan, node: &NodesRow) -> bool {
    managed(plan, node)
        && crate::plan::first_prop(plan, node, PropId::Dataset)
            .and_then(|b| crate::expr::dataset::surface_parts(plan, b.expr).ok())
            .is_some_and(|parts| {
                parts.contains(&(contract_lower::dataset::FRAME_SIZING, "content-height"))
            })
}

/// Keep the outer display and visibility. The grid row applies percentage limits once.
pub(crate) fn grid_display(css: String) -> String {
    match css.as_str() {
        "display:unset;" => "display:inline-grid;".into(),
        "display:block;" | "display:flex;" => "display:grid;".into(),
        _ => css,
    }
}

fn url_origin(source: &str) -> Option<String> {
    let url = Url::parse(source).ok()?;
    let loopback = match url.host()? {
        url::Host::Domain(name) => {
            if !name.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }) {
                return None;
            }
            name == "localhost"
        }
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(_) => return None,
    };
    (url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https" || (url.scheme() == "http" && loopback)))
        .then(|| url.origin().ascii_serialization())
}

/// A `data:text/html` page as browsers and the other hosts read it alike, or `None` for another
/// source. In a browser a `#` ends the page, tabs and line breaks fall out of a URL, and text
/// without a charset is not UTF-8. The added tag lets `frame-sizing` measure the page, and the
/// added doctype keeps a short page from filling its frame, as `srcdoc` does. `preview.js` does
/// the same for a bound page.
pub(crate) fn local_document(source: &str) -> Option<String> {
    let (header, body) = source.split_once(',')?;
    let header = header.to_ascii_lowercase();
    let kind = header.strip_prefix("data:text/html")?;
    let bytes = match kind.strip_prefix(";charset=utf-8").unwrap_or(kind) {
        "" => unescape(body),
        ";base64" => {
            use base64::{alphabet, engine::general_purpose::GeneralPurpose, Engine};
            // Match atob: ignore ASCII whitespace and accept omitted padding.
            let mut data: Vec<_> = body.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            if !data.ends_with(b"=") {
                data.resize(data.len().next_multiple_of(4), b'=');
            }
            let config = base64::engine::general_purpose::PAD.with_decode_allow_trailing_bits(true);
            GeneralPurpose::new(&alphabet::STANDARD, config)
                .decode(data)
                .ok()?
        }
        _ => return None,
    };
    let html = String::from_utf8(bytes).ok()?;
    let html = html.strip_prefix('\u{feff}').unwrap_or(&html);
    let (doctype, rest) = match doctype_end(html) {
        0 => ("<!doctype html>", html),
        end => html.split_at(end),
    };
    let mut url = String::from("data:text/html;charset=utf-8,");
    let tag = r#"<meta name="responsive-embedded-sizing" content="allow-origins=*">"#;
    for c in [doctype, tag, rest].into_iter().flat_map(str::chars) {
        match c {
            '%' | '#' | '\t' | '\n' | '\r' => url.push_str(&format!("%{:02X}", c as u32)),
            _ => url.push(c),
        }
    }
    Some(url)
}

/// A percent sign that starts no escape stands for itself, as in a browser.
fn unescape(text: &str) -> Vec<u8> {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
    while let Some(&byte) = bytes.get(at) {
        let escaped = (byte == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(escaped.unwrap_or(byte));
        at += if escaped.is_some() { 3 } else { 1 };
    }
    out
}

/// The length of a doctype with the space and comments before it, or 0.
fn doctype_end(html: &str) -> usize {
    let mut rest = html;
    loop {
        rest = rest.trim_ascii_start();
        match rest.strip_prefix("<!--").and_then(|c| c.split_once("-->")) {
            Some((_, after)) => rest = after,
            None => break,
        }
    }
    rest.get(..9)
        .filter(|start| start.eq_ignore_ascii_case("<!doctype"))
        .and_then(|_| rest.find('>'))
        .map_or(0, |end| html.len() - rest.len() + end + 1)
}

fn value<'a>(plan: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
    let row = crate::plan::first_prop(plan, node, prop)?;
    crate::routes::split::literal_value(plan, row.expr)
}

fn is_local(source: &str) -> bool {
    source
        .get(..LOCAL.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(LOCAL))
}

/// A local literal with a load handler grants permission to this frame alone.
pub(crate) fn marker(plan: &Plan, node: &NodesRow) -> &'static str {
    if value(plan, node, PropId::Src).is_some_and(is_local) {
        LOCAL
    } else {
        ""
    }
}

fn retains_origin(plan: &Plan, node: &NodesRow) -> bool {
    value(plan, node, PropId::Sandbox)
        .is_some_and(|s| s.split_ascii_whitespace().any(|w| w == "allow-same-origin"))
}

pub fn managed(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::WebView as u8
        && (node.handlers.len != 0
            || value(plan, node, PropId::Src).is_none()
            || retains_origin(plan, node))
}

fn declared(policy: &Value, served: bool) -> Result<Policy, &'static str> {
    const FIELDS: &str =
        "Set exactly one of web_previews.origin or a nonempty web_previews.origins list.";
    const CANONICAL: &str = "Each web_previews origin must be a canonical HTTPS or loopback HTTP origin without a path, \"'self'\" for root-relative paths, or \"data:\" for local documents.";
    let entries = match (policy.get("origin"), policy.get("origins")) {
        (Some(origin), None) => std::slice::from_ref(origin),
        (None, Some(serde_json::Value::Array(origins))) if !origins.is_empty() => {
            origins.as_slice()
        }
        (None, None) if policy.get("paths").is_some() => &[],
        _ => return Err(FIELDS),
    };
    let mut origins = entries
        .iter()
        .map(|entry| {
            let text = entry.as_str().ok_or(CANONICAL)?;
            matches!(text, LOCAL | SELF)
                .then(|| text.to_string())
                .or_else(|| url_origin(text).filter(|origin| origin == text))
                .ok_or(CANONICAL)
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let paths = policy.get("paths").map(|p| p.as_str().unwrap_or(""));
    if let Some(editor) = policy.get("editor") {
        let editor = editor.as_str().unwrap_or_default();
        if !editor.starts_with("https://") || url_origin(editor).as_deref() != Some(editor) {
            return Err("Set web_previews.editor to one canonical HTTPS origin without a path, such as https://editor.example.");
        }
        if !paths.is_some_and(|p| p.starts_with("https://") && p != editor) {
            return Err(
                "Set web_previews.paths to an HTTPS origin different from web_previews.editor.",
            );
        }
    }
    let paths = match paths {
        None => None,
        Some(_) if origins.contains(SELF) => {
            return Err("web_previews.paths and \"'self'\" both name the origin of root-relative paths. Remove one of them.");
        }
        Some(text) if text != DEV && url_origin(text).as_deref() != Some(text) => {
            return Err("web_previews.paths must be a canonical HTTPS or loopback HTTP origin without a path, or \"dev\" for previews that only exact dev shows.");
        }
        Some(_) if served => Some(DEV_ORIGIN.to_owned()),
        Some(origin) => Some(origin.to_owned()),
    };
    origins.extend(paths.clone());
    Ok(Policy { origins, paths })
}

fn root_relative(source: &str) -> bool {
    source.starts_with('/')
        && !source.starts_with("//")
        && !source.contains(['\\', '\t', '\r', '\n'])
}

fn frame_origin(
    plan: &Plan,
    site: usize,
    node: &NodesRow,
    policy: Option<&Policy>,
    standalone: bool,
) -> Result<Option<String>, &'static str> {
    let declared = policy.map(|policy| &policy.origins);
    let paths = policy.and_then(|policy| policy.paths.as_ref());
    if !standalone {
        return Err("A preview needs a standalone document to set its frame navigation policy.");
    }
    if props::binding(plan, site, PropId::Partition).is_some() {
        return Err("A partitioned browser tab requires a native browser host. Use a sandboxed preview on web.");
    }
    if props::binding(plan, site, PropId::FrameNavigation).is_some() {
        return Err(
            "Remove `-exact-navigation` on the web. A browser iframe cannot report these attempts.",
        );
    }
    if props::binding(plan, site, PropId::MessageOrigins).is_some() {
        return Err("`messageOrigins` works on Android only. Remove it on the web.");
    }
    for prop in [PropId::ScrollLeft, PropId::ScrollTop] {
        if props::binding(plan, site, prop).is_some() {
            return Err("A preview opens at the start of its page. Remove `scrollLeft` and `scrollTop` from the iframe on the web.");
        }
    }
    let edges = [
        StyleId::ScrollPaddingTop,
        StyleId::ScrollPaddingRight,
        StyleId::ScrollPaddingBottom,
        StyleId::ScrollPaddingLeft,
    ];
    if (edges.into_iter()).any(|edge| crate::plan::first_style(plan, node, edge).is_some()) {
        return Err("A preview scrolls its own page. Remove `scroll-padding` from the iframe on the web and put the control beside it.");
    }
    if props::binding(plan, site, PropId::Src).is_none() {
        return Err("A preview needs a src URL.");
    }
    let sandbox = value(plan, node, PropId::Sandbox).ok_or(
        "A preview needs a literal sandbox policy. Use sandbox=\"\" for a passive document.",
    )?;
    let tokens = sandbox.split_ascii_whitespace().collect::<BTreeSet<_>>();
    if !tokens
        .iter()
        .all(|w| matches!(*w, "allow-scripts" | "allow-forms" | "allow-same-origin"))
    {
        return Err("Preview sandbox tokens may allow scripts, forms and an isolated origin.");
    }
    for id in node.handlers.iter() {
        match plan.handler(id).event {
            EventKind::Load => {}
            EventKind::Navigate => return Err("Web previews cannot report guest links. Remove `navigate=` from the iframe and use a link in the page."),
            EventKind::Scroll => return Err("Web previews cannot report where their page is. Remove `scroll=` from the iframe."),
            EventKind::Message if tokens.contains("allow-scripts") && tokens.contains("allow-same-origin") => {}
            EventKind::Message => return Err("Preview readiness messages need allow-scripts and allow-same-origin on a separately hosted preview."),
            _ => return Err("A preview frame delivers load and message handlers."),
        }
    }
    let source = value(plan, node, PropId::Src);
    let only_local = declared.is_some_and(|o| o.iter().eq([LOCAL]));
    if source.map_or(only_local, is_local) {
        // The document inherits the page's policy, which can refuse its scripts.
        if !tokens.is_empty() {
            return Err("A local document runs no scripts and sends no forms on the web. Use sandbox=\"\", or a hosted page for a preview that needs them.");
        }
        if source.is_some_and(|source| local_document(source).is_none()) {
            return Err("A local document needs a data:text/html source with UTF-8 text, plain or in base64.");
        }
        return Ok(source.map(|_| LOCAL.into()));
    }
    let literal = source
        .map(|s| {
            if let Some(paths) = paths.filter(|_| root_relative(s)) {
                return Ok(paths.clone());
            }
            if root_relative(s) {
                return Ok(SELF.to_owned());
            }
            url_origin(s).ok_or(
                "A preview src must be a root-relative path, an absolute HTTPS or loopback HTTP URL without credentials, or a data:text/html document.",
            )
        })
        .transpose()?;
    let from_paths = match source {
        Some(source) => root_relative(source),
        None => declared.is_some_and(|origins| origins.iter().eq(paths)),
    };
    // A plain iframe would load the path from the page's origin, and without an origin of its own
    // the preview could not load its modules and fonts.
    if paths.is_some() && from_paths && !tokens.contains("allow-same-origin") {
        return Err("Add allow-same-origin to the sandbox. The frame keeps the origin in web_previews.paths, which is not the page's.");
    }
    if paths.is_some_and(|paths| paths == DEV) && (from_paths || source.is_none()) {
        return Err("web_previews.paths is \"dev\", so this build has no origin for its previews. Set it to the origin that serves them, or run exact dev web, which serves its own.");
    }
    match declared {
        Some(origins) if literal.as_ref().is_some_and(|s| !origins.contains(s)) => {
            Err("The preview src must use an origin declared in web_previews.")
        }
        None if literal.as_deref() == Some(SELF) => Ok(literal),
        None if literal.is_none() || tokens.contains("allow-same-origin") => Err(
            "Set web_previews.origin or web_previews.origins in app.json for bound URLs and allow-same-origin frames. For bound data:text/html documents, set web_previews.origin to \"data:\".",
        ),
        _ => Ok(literal),
    }
}

impl Previews {
    pub fn admit(
        plan: &Plan,
        manifest: &serde_json::Value,
        map: &contract::SourceMap,
        app: &Path,
        standalone: bool,
        served: bool,
    ) -> Result<Self, Box<exact_diag::Diagnostic>> {
        let declared = manifest
            .get("web_previews")
            .map(|policy| declared(policy, served))
            .transpose()
            .map_err(|message| {
                let mut error = crate::diagnostic::refusal(
                    crate::diagnostic::INPUT,
                    message,
                    "Check web_previews in app.json.",
                );
                if let Some((_, bytes)) = map.admitted_manifest() {
                    let text = String::from_utf8_lossy(bytes);
                    error.range =
                        Some(exact_diag::Range::in_text("app.json", &text, 0, text.len()));
                }
                Box::new(error)
            })?;
        let mut retained_origin = None;
        let mut has_bound_src = false;
        let mut frames = Self {
            origins: BTreeSet::new(),
            paths: None,
            live: false,
            messages: false,
            local_literal: false,
            local_binding: false,
        };
        for (site, node) in plan
            .view_nodes()
            .filter(|(_, n)| n.node_type == NodeType::WebView as u8)
        {
            let result = frame_origin(plan, site, &node, declared.as_ref(), standalone);
            let origin = result.map_err(|message| {
                let mut error = crate::diagnostic::refusal(
                    crate::diagnostic::STATIC,
                    message,
                    "Use an isolated sandboxed preview or open the URL as a link.",
                );
                error.range = crate::provenance::range(map, site, app).ok();
                Box::new(error)
            })?;
            if retains_origin(plan, &node) {
                retained_origin = Some(site);
            }
            frames.local_literal |= origin.as_deref() == Some(LOCAL) && managed(plan, &node);
            match origin {
                Some(origin) => {
                    frames.origins.insert(origin);
                }
                None => has_bound_src = true,
            }
            frames.live |= managed(plan, &node);
            frames.messages |= hears(plan, &node);
        }
        if has_bound_src {
            let declared = declared.as_ref().map(|policy| &policy.origins);
            let declared = declared.cloned().unwrap_or_default();
            frames.local_binding = declared.contains(LOCAL);
            frames.origins.extend(declared);
        }
        frames.paths = declared
            .and_then(|policy| policy.paths)
            .filter(|paths| frames.origins.contains(paths));
        // Every frame can navigate to any origin in the document's frame-src.
        if let Some(site) = retained_origin.filter(|_| frames.origins.contains(SELF)) {
            let mut error = crate::diagnostic::refusal(
                crate::diagnostic::STATIC,
                "Remove allow-same-origin from all frames when using root-relative previews.",
                "To retain a frame's origin, serve previews on separate origins and omit 'self'.",
            );
            error.range = crate::provenance::range(map, site, app).ok();
            return Err(Box::new(error));
        }
        Ok(frames)
    }

    pub fn separate(&self) -> bool {
        self.paths.is_some()
    }

    pub fn deployment(
        &self,
        manifest: &Value,
        served: bool,
        protected: bool,
    ) -> Result<Option<Box<Deployment>>, Box<exact_diag::Diagnostic>> {
        let Some(paths) = self.paths.as_ref().filter(|_| !served) else {
            return Ok(None);
        };
        let site = manifest["app"]["origin"].as_str();
        if site.and_then(url_origin).as_ref() == Some(paths) {
            return Err(crate::diagnostic::invalid(
                "Set web_previews.paths to an origin different from app.origin.",
                "Serve the previews at an origin of their own, such as https://stories.example.",
            ));
        }
        match manifest["web_previews"]["editor"].as_str() {
            Some(editor) => Ok(Some(Box::new(Deployment {
                paths: paths.clone(),
                editor: editor.to_owned(),
            }))),
            None if protected => Err(crate::diagnostic::invalid(
                "The site's document policy blocks frames on web_previews.paths. Add web_previews.editor to app.json.",
                "Set web_previews.editor to the gallery's HTTPS origin, such as https://editor.example.",
            )),
            _ => Ok(None),
        }
    }

    pub fn document_head(
        &self,
        fit: &FrameSizing,
        development: bool,
        assets: &mut BTreeMap<String, Vec<u8>>,
    ) -> String {
        if self.origins.is_empty() {
            return String::new();
        }
        let list = |local: bool| {
            let origins = self.origins.iter().map(String::as_str);
            let listed = origins.filter(|origin| local || *origin != LOCAL);
            listed.collect::<Vec<_>>().join(" ")
        };
        let origins = list(true);
        let mut head =
            format!(r#"<meta http-equiv="Content-Security-Policy" content="frame-src {origins}">"#);
        let marker = crate::sanitize::escape_inline_style(&format!(
            "[data-{}]",
            contract_lower::dataset::FRAME_SIZING_KEY
        ));
        if fit.passive {
            head.push_str(&format!(
                "<style>iframe{marker}{{frame-sizing:content-height}}</style>"
            ));
        }
        if self.live {
            let part = if fit.managed.is_empty() {
                ""
            } else {
                head.push_str(&format!(
                    "<style>exact-preview:where({marker}){{display:inline-grid;height:max-content;grid:1fr/minmax(0,1fr)!important}}\
                     exact-preview{marker}::part(frame){{frame-sizing:content-height;height:auto;min-height:0;align-self:stretch}}</style>"
                ));
                "element.part.add('frame');"
            };
            let source = include_str!("preview.js");
            // A nested choice goes before the one around it.
            let module =
                crate::routes::select_template(source, "preview.paths", self.paths.is_some());
            let module = crate::routes::select_template(&module, "preview.keep", self.messages);
            let module = crate::routes::select_template(
                &module,
                "preview.relative",
                self.paths.is_some() || self.origins.contains(SELF),
            );
            let local = self.local_literal || self.local_binding;
            let module = crate::routes::select_template(&module, "preview.document", local)
                .replace("/*preview.part*/", part)
                .replace("/*preview.warn*/", if development { DROPPED } else { "" })
                .into_bytes();
            let address = format!("{MODULE}{}.mjs", crate::modules::digest([("", &*module)]));
            let origins = list(self.local_binding);
            let paths = self.paths.as_ref().map_or_else(String::new, |paths| {
                format!(r#" data-preview-paths="{paths}""#)
            });
            head.push_str(&format!(r#"<style>:where(exact-preview[data-exact-preview]){{display:inline-block}}</style><script type="module" src="/{address}" data-preview-origins="{origins}"{paths}></script>"#));
            assets.insert(address, module);
        }
        head
    }
}
