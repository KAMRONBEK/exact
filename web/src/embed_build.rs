//! First-class `--embed` Web ES-module builder (`LLP 1212.002` D4).
//!
//! Emits a single self-contained `index.js` module exporting `mount(host, opts)`
//! (and optional `customElements.define(tag, ...)`), with ShadowRoot or light-DOM
//! `@scope` isolation, zero `document.currentScript`/`document.head`/`document.body`
//! leaks, `doc = r.getRootNode()` + `r.contains(doc.activeElement)` guarding,
//! light-DOM `instPrefix` ID/IDREF isolation, `composedPath()` click interception +
//! cancelable `exact-navigate` events, and deterministic `AbortController` teardown.

use std::sync::Arc;

use exact_op::Envelope;

use crate::{
    build_for, build_record, census,
    diagnostic::usage,
    drawing,
    plan::Plan,
    projection::Page,
    route_embed::{embed_adapter, light_scope_css, shadow_css, EmbedBuild, HistoryMode},
    Build, ColdEntries,
};

/// Stands for the folder of `index.js` in the address of a published file, until [`beside_module`].
const BESIDE: &str = "/{beside}/";

/// What a script finds by its bare name in its own window. A host in a frame has another window.
const WINDOW: &[&str] = &[
    "Animation",
    "CSS",
    "CSSAnimation",
    "CSSStyleSheet",
    "CSSTransition",
    "Comment",
    "CompositionEvent",
    "CustomEvent",
    "DOMMatrix",
    "DOMPoint",
    "Element",
    "ErrorEvent",
    "Event",
    "HTMLAnchorElement",
    "HTMLDialogElement",
    "HTMLElement",
    "HTMLFormElement",
    "Highlight",
    "Image",
    "ImageData",
    "InputEvent",
    "IntersectionObserver",
    "KeyframeEffect",
    "MessageEvent",
    "MouseEvent",
    "MutationObserver",
    "Node",
    "PointerEvent",
    "ResizeObserver",
    "SVGElement",
    "ShadowRoot",
    "addEventListener",
    "cancelAnimationFrame",
    "devicePixelRatio",
    "dispatchEvent",
    "getComputedStyle",
    "getSelection",
    "innerHeight",
    "innerWidth",
    "matchMedia",
    "removeEventListener",
    "requestAnimationFrame",
    "scrollTo",
    "scrollX",
    "scrollY",
    "visualViewport",
];

/// What the address of a published file starts with.
pub(crate) fn root(plan: &Plan) -> &'static str {
    if plan.facts.route_options.embedded {
        BESIDE
    } else {
        "/"
    }
}

/// The fonts of an embedded app. Their rules stand in the document, because a browser ignores
/// `@font-face` in a shadow root.
#[derive(Clone, Default)]
pub(crate) struct Faces {
    /// Follows the name of each family, and is another one for other files or another folder.
    /// WebKit does not try a second address for one name when the first gave no font.
    pub(crate) mark: String,
    rules: String,
}

/// Name the families after `fonts`, the rules with the names that the app wrote.
pub(crate) fn own_faces(
    plan: &mut Plan,
    assets: &crate::assets::Cache,
    fonts: &str,
) -> Result<(), String> {
    let mark = format!("{} {BESIDE}", &digest(&[fonts])[..8]);
    let mut faces = Faces {
        mark,
        ..Default::default()
    };
    plan.facts.embedded_faces = Some(Arc::new(faces.clone()));
    faces.rules = crate::projection::styles::font_faces(plan, assets)?;
    plan.facts.embedded_faces = Some(Arc::new(faces));
    Ok(())
}

pub(crate) fn digest(parts: &[&str]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    parts.iter().for_each(|part| hasher.update(part));
    format!("{:x}", hasher.finalize())
}

/// Validates an HTML custom-element tag name per the HTML Living Standard.
pub fn valid_custom_element_tag(tag: &str) -> bool {
    const RESERVED: &[&str] = &[
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    let bytes = tag.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_lowercase() || !tag.contains('-') {
        return false;
    }
    if RESERVED.contains(&tag) {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(*b, b'-' | b'.' | b'_'))
}

/// Build a self-contained `--embed` ES module (`index.js` + hashed assets).
pub fn build_embed(options: &Build, embed: &EmbedBuild) -> Envelope {
    build_recorded_embed(options, embed, None)
}

/// Build a recorded `--embed` ES module (`index.js` + hashed assets).
pub fn build_recorded_embed(
    options: &Build,
    embed: &EmbedBuild,
    recording: Option<&build_record::Recording<'_>>,
) -> Envelope {
    if options.fragment.is_some() {
        return usage("--embed cannot be combined with --fragment");
    }
    if let Some(tag) = &embed.custom_element {
        if !valid_custom_element_tag(tag) {
            return usage(format!(
                "--element {tag:?} must be a valid custom element name containing `-`"
            ));
        }
    }
    let mut census = census::Census::default();
    census.embed = Some(embed.clone());
    build_for(
        options,
        recording,
        ColdEntries::Full,
        drawing::Transport::Worker,
        crate::Measure::ExactBrotli,
        &mut census,
    )
}

/// Extract the raw JS body from a `<script>(()=>{...})();</script>` wrapper.
fn unwrap_script(script: &str) -> &str {
    let s = script.trim();
    let s = s
        .strip_prefix("<script>(()=>{")
        .or_else(|| s.strip_prefix("<script>(() => {"))
        .or_else(|| s.strip_prefix("<script>"))
        .unwrap_or(s);
    s.strip_suffix("})();</script>")
        .or_else(|| s.strip_suffix("</script>"))
        .unwrap_or(s)
}

/// Extract embedded JSON payload from `<script type="application/json">...</script>`.
fn unwrap_shape_json(shape_data: &str) -> Option<&str> {
    let (_, rest) = shape_data.split_once('>')?;
    let (json, _) = rest.rsplit_once("</script>")?;
    Some(json)
}

/// A quoted API name and the JSON inserted for shape sites must both survive verbatim.
fn sanitize_embed_body(
    raw_js: &str,
    shape_data: &str,
    history: HistoryMode,
    page_offset: bool,
) -> Result<String, String> {
    // Longer forms precede their prefixes. Each replacement is final.
    let mut rules = vec![
        ("const r=document.currentScript.parentElement;", ""),
        ("document.currentScript.remove();", ""),
        ("document.currentScript.parentElement", "r"),
        ("document.currentScript.previousElementSibling", "r.firstElementChild"),
        ("document.currentScript.previousSibling", "r.firstChild"),
        ("document.currentScript", "null"),
        ("const r=document.body", "const _rb=r"),
        ("document.documentElement.style.colorScheme=", "r.style.colorScheme="),
        ("document.body.exactLaunchScript=", "r._exactLaunch="),
        ("document.activeElement.", "__activeEl()?."),
        ("document.activeElement", "__activeEl()"),
        ("document.getElementById(", "__byId("),
        ("document.querySelectorAll('[popover]:popover-open')", "r.querySelectorAll('[popover]:popover-open')"),
        ("document.head.querySelector(", "r.querySelector("),
        ("document.head.append(", "r.append("),
        ("document.addEventListener('beforetoggle',", "__on(r,'beforetoggle',"),
        ("document.addEventListener?.('visibilitychange',()=>{if(!document.hidden)routeFencePoll();})",
         "__on(document,'visibilitychange',()=>{if(!document.hidden)routeFencePoll();})"),
        ("document.addEventListener('", "__on(document,'"),
        ("r.addEventListener('", "__on(r,'"),
        ("routeSplitMedia.addEventListener('", "__on(routeSplitMedia,'"),
        ("r.querySelector('#'+CSS.escape(id))", "r.querySelector('#'+CSS.escape(instPrefix(id)))"),
        ("const ownId=id", "const ownId=id.replace(__own,'')"),
        ("const name=CSS.escape(id)", "const name=CSS.escape(instPrefix(id))"),
        ("r.getRootNode().getElementById(id)", "__byId(id)"),
        ("target.id!==id&&!root.getElementById(id)", "target.id!==instPrefix(id)&&!__byId(id)"),
        ("target.id=id", "target.id=instPrefix(id)"),
        ("new ResizeObserver(", "new __RO("),
        ("new MutationObserver(", "new __MO("),
        ("new IntersectionObserver(", "__io("),
        // The motion runtime lands a spring at the change of the page's own query. That of a frame
        // can still have the old answer then.
        ("lessMotion=matchMedia(", "lessMotion=globalThis.matchMedia("),
        ("matchMedia(", "__media("),
        ("new BroadcastChannel(", "new __BC("),
    ];
    let shape_sites;
    if let Some(json) = unwrap_shape_json(shape_data) {
        shape_sites = format!("const shapeSites={json};");
        rules.push((
            "const shapeData=document.currentScript.previousElementSibling,shapeSites=JSON.parse(shapeData.textContent);shapeData.remove();",
            &shape_sites,
        ));
    }
    match history {
        HistoryMode::Memory => rules.extend([
            ("routeOnLeave(routeCapture);", ""),
            ("window.scrollTo(", "__noop("),
            ("scrollTo(", "__noop("),
            ("window).scrollTo(", "{scrollTo:__noop}).scrollTo("),
            ("location.replace(", "__noop("),
            ("localStorage.setItem(routeAfKey,raw)", "void 0"),
            ("localStorage.getItem(routeAfKey)", "null"),
        ]),
        // The hash adapter reports arrival. Only the browser can notify the departing entry.
        HistoryMode::Hash => rules.extend([
            ("addEventListener('hashchange',()=>{nav[5]=location.hash.slice(1);patch(r,view());});", ""),
            ("routeOnLeave(routeCapture);", "__on(routeHashNav,'navigate',e=>{if(e.navigationType==='traverse')routeCapture(e)});"),
        ]),
        // The browser cannot target a shadow child or a prefixed light DOM id.
        HistoryMode::Document => rules.extend([
            ("current()!==fresh", "current()!==fresh||location.hash"),
            // The offsets of a `scroll document` begin where the app does (`page-embed.js`).
            ("page=document.scrollingElement", "page=__page"),
            ("port=page?document.scrollingElement", "port=page?__page"),
            ("node=document.scrollingElement", "node=__page"),
            (
                "page?._offsets?.scrollTop??top",
                if page_offset {
                    "saved?top:__page.at(page?._offsets?.scrollTop)"
                } else {
                    // A route that opens at its start leaves any host content above the app in view.
                    "saved?top:scrollY+Math.min(0,r.getBoundingClientRect().top)"
                },
            ),
        ]),
    }

    rewrite_code(raw_js, &rules)
}

/// Put the folder of the module where a string has [`BESIDE`]. The page around the module can be in
/// another folder or on another origin.
fn beside_module(js: String) -> Result<String, String> {
    use oxc_parser::Kind;

    if !js.contains(BESIDE) {
        return Ok(js);
    }
    let arena = oxc_allocator::Allocator::default();
    // HTML attributes and an unquoted `url()` in CSS take the address as it is. A script without
    // an address of its own, as in a bundle of another format, keeps the root of the page.
    let mut out = String::from(
        "const __BESIDE=(()=>{try{return new URL('.',import.meta.url).href.replace(/[&'()]/g,c=>'%'+c.charCodeAt().toString(16));}catch{return '/';}})();\n",
    );
    let mut copied = 0;
    for token in &parse(&arena, &js)?.tokens {
        let (start, end) = (token.start() as usize, token.end() as usize);
        let text = &js[start..end];
        if !text.contains(BESIDE) {
            continue;
        }
        out.push_str(&js[copied..start]);
        copied = end;
        match token.kind() {
            Kind::Str => {
                let quote = &text[..1];
                let parts = text.replace(BESIDE, &format!("{quote}+__BESIDE+{quote}"));
                let empty = format!("{quote}{quote}");
                let parts = parts.strip_prefix(&format!("{empty}+")).unwrap_or(&parts);
                let parts = parts.strip_suffix(&format!("+{empty}")).unwrap_or(parts);
                out.push_str(&format!("({parts})"));
            }
            Kind::NoSubstitutionTemplate
            | Kind::TemplateHead
            | Kind::TemplateMiddle
            | Kind::TemplateTail => out.push_str(&text.replace(BESIDE, "${__BESIDE}")),
            _ => return Err(format!("A file address is outside a string: {text}")),
        }
    }
    out.push_str(&js[copied..]);
    Ok(out)
}

/// Replace the first rule that starts at each code token. Strings and comments stay.
fn rewrite_code(raw_js: &str, rules: &[(&str, &str)]) -> Result<String, String> {
    use oxc_parser::Kind;

    let arena = oxc_allocator::Allocator::default();
    let parsed = parse(&arena, raw_js)?;

    let mut js = String::with_capacity(raw_js.len());
    let mut copied = 0;
    let mut member = false;
    for token in &parsed.tokens {
        let at = token.start() as usize;
        // `node.scrollTo(` and `popup.location.replace(` belong to their receiver.
        let of_receiver = std::mem::replace(
            &mut member,
            matches!(token.kind(), Kind::Dot | Kind::QuestionDot),
        );
        if at < copied
            || of_receiver
            // The name `target` has a kind of its own.
            || !matches!(token.kind(), Kind::Ident | Kind::Target | Kind::Const | Kind::New)
        {
            continue;
        }
        if let Some(&(from, to)) = rules
            .iter()
            .find(|(from, _)| raw_js[at..].starts_with(from))
        {
            js.push_str(&raw_js[copied..at]);
            js.push_str(to);
            copied = at + from.len();
        }
    }
    js.push_str(&raw_js[copied..]);
    Ok(js)
}

/// Read what belongs to one window from that of the host. A name that the code declares is its own.
pub(crate) fn of_host_window(js: &str) -> Result<String, String> {
    use oxc_ast::AstKind;
    use oxc_span::GetSpan;

    let arena = oxc_allocator::Allocator::default();
    let parsed = parse(&arena, js)?;
    let semantic = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program)
        .semantic;
    let (scopes, nodes) = (semantic.scoping(), semantic.nodes());
    let mut edits = Vec::new();
    for (name, uses) in scopes.root_unresolved_references() {
        let name = name.as_str();
        for id in uses {
            let node = scopes.get_reference(*id).node_id();
            let parent = nodes.parent_kind(node);
            let span = nodes.kind(node).span();
            let mut text = match parent {
                AstKind::StaticMemberExpression(member) if name == "globalThis" => {
                    // The hash listener and the reduced motion query explicitly select the page.
                    let property = member.property.name.as_str();
                    if matches!(
                        property,
                        "addEventListener" | "removeEventListener" | "matchMedia"
                    ) || !WINDOW.contains(&property)
                    {
                        continue;
                    }
                    "window".to_owned()
                }
                _ if WINDOW.contains(&name) => format!("window.{name}"),
                _ => continue,
            };
            // A view can pass the scheduler to another function.
            if name == "requestAnimationFrame"
                && !matches!(parent, AstKind::CallExpression(call) if call.callee.span() == span)
            {
                text.push_str(".bind(window)");
            }
            if matches!(parent, AstKind::ObjectProperty(property) if property.shorthand) {
                text = format!("{name}:{text}");
            }
            edits.push((span, text));
        }
    }
    edits.sort_by_key(|(span, _)| span.start);
    let mut out = String::with_capacity(js.len());
    let mut copied = 0;
    for (span, text) in edits {
        out.push_str(&js[copied..span.start as usize]);
        out.push_str(&text);
        copied = span.end as usize;
    }
    out.push_str(&js[copied..]);
    Ok(out)
}

fn parse<'a>(
    arena: &'a oxc_allocator::Allocator,
    js: &'a str,
) -> Result<oxc_parser::ParserReturn<'a>, String> {
    use oxc_parser::{config::TokensParserConfig, ParseOptions, Parser};

    let parsed = Parser::new(arena, js, oxc_span::SourceType::mjs())
        .with_config(TokensParserConfig)
        .with_options(ParseOptions {
            allow_return_outside_function: true,
            ..Default::default()
        })
        .parse();
    match parsed.diagnostics.first() {
        Some(error) => Err(format!("Cannot parse the embedded activation: {error:?}")),
        None => Ok(parsed),
    }
}

// A script running inside a shadow tree has no document.currentScript.
pub(crate) fn fragment_root(id: &str) -> String {
    let host = crate::resource::quote(id);
    format!("document.currentScript?.parentElement??document.getElementById({host}).shadowRoot")
}

pub(crate) fn script_root(fragment: Option<&str>) -> String {
    fragment.map_or_else(
        || crate::projection::props::SCRIPT_ROOT.into(),
        fragment_root,
    )
}

/// The element that holds a fragment, which is the host of a shadow root. It carries what the
/// app's script writes for the whole view.
pub(crate) const FRAGMENT_HOST: &str = "(r.host??r)";

/// The document reports the shadow host while a field inside it has focus.
/// Outside the fragment, keep the document's distinction between the body and another control.
pub(crate) fn fragment_focus(html: &mut String) -> Result<(), String> {
    const FOCUS: &str = "document.activeElement";
    if !html.contains(FOCUS) {
        return Ok(());
    }
    let Some((_, start, end, _)) = crate::tx_lazy::find_main_iife_span(html) else {
        return Ok(());
    };
    let script = &html[start..end];
    let body = rewrite_code(
        script,
        &[
            ("document.activeElement.", "focusHere()?."),
            (FOCUS, "focusHere()"),
        ],
    )?;
    if body != script {
        let helper =
            "function focusHere(){return r.getRootNode().activeElement??document.activeElement;}";
        html.replace_range(start..end, &format!("{helper}{body}"));
    }
    Ok(())
}

/// Format a `--fragment` HTML snippet with its scoped stylesheet. `@scope` without a root takes
/// the parent of the sheet, or the host when that parent is a shadow root.
pub(crate) fn fragment_document(scheme: Option<&str>, layout_css: &str, page_html: &str) -> String {
    // The page around a fixed scheme may have the other one, and its ink with it.
    let scheme = match scheme {
        Some(scheme @ ("light" | "dark")) => format!(";color-scheme:{scheme};color:CanvasText"),
        Some(scheme) => format!(";color-scheme:{scheme}"),
        None => String::new(),
    };
    let style_body = crate::sanitize::escape_inline_style(&format!(
        "@scope{{:scope{{font:1rem system-ui,sans-serif{scheme}}}{layout_css}}}"
    ));
    // Only a script that moves or removes the mount's rows looks for the mark.
    let mark = crate::control_emission::pick(
        page_html.contains(crate::bindings::SHEET),
        " data-exact-sheet",
    );
    format!("<style{mark}>{style_body}</style>{page_html}")
}

/// Bundle a projected root page into a self-contained ES module (`index.js`).
pub(crate) fn bundle_module(
    plan: &Plan,
    page: &Page,
    root_css: &str,
    embed: &EmbedBuild,
    app_id: Option<&str>,
) -> Result<String, String> {
    let (shared_css, urls) = crate::svg_refs::shared_sheet(plan, root_css);
    // Two versions of an app on one page each find their own sheet by it.
    let app_hash = digest(&[&crate::route_window::app_id_hash(plan, app_id), &shared_css]);
    let mut app_hash = app_hash[..16].to_owned();
    if plan.facts.embedded_faces.is_some() {
        // The sheet names the fonts of its folder.
        app_hash.push_str(BESIDE);
    }
    let shadow_sheet = shadow_css(root_css);
    let light_sheet = light_scope_css(&app_hash, &shared_css);
    let markup_len = page.html.len().saturating_sub(page.shape_data.len());
    let markup = &page.html[..markup_len];
    let initial_html_json = serde_json::to_string(markup).unwrap_or_else(|_| "\"\"".into());
    let shadow_css_json = serde_json::to_string(&shadow_sheet).unwrap_or_else(|_| "\"\"".into());
    let light_css_json = serde_json::to_string(&light_sheet).unwrap_or_else(|_| "\"\"".into());
    let app_hash_json = serde_json::to_string(&app_hash).unwrap_or_else(|_| "\"app\"".into());

    let mut raw_body = std::borrow::Cow::Borrowed(unwrap_script(&page.activation));
    if let Some(retry) = page.retry_masks() {
        let script = crate::projection::props::artwork::mask_retry(retry);
        let script = script.replace("/assets/", &format!("{BESIDE}assets/"));
        raw_body.to_mut().push_str(&script);
    }
    raw_body
        .to_mut()
        .push_str(&crate::page_scroll::embed_bar(plan));
    if let Some(press) = crate::press_keys::held(plan, true) {
        raw_body.to_mut().insert_str(0, &press);
    }
    let mut sanitized_body = sanitize_embed_body(
        &raw_body,
        &page.shape_data,
        embed.history,
        crate::page_scroll::offset(plan),
    )?;
    let page_port = crate::page_scroll::embed_port(plan, &sanitized_body);
    // A mount that refuses its first address still holds listeners, and the hash of the window.
    let address = match embed.history {
        HistoryMode::Document => "location.pathname+location.search",
        _ => "routeEmbedAddress()",
    };
    const REFUSED: &str = "r.textContent=JSON.stringify(refusal);return";
    sanitized_body = sanitized_body.replace(
        &format!("{REFUSED};"),
        &format!("{REFUSED} {{destroy,navigate(){{}},url:{address}}};"),
    );
    let retire = if plan.reads_split() {
        // A refused initial URL returns before the platform subscription exists.
        sanitized_body
            .push_str("routeEmbedAc.signal.addEventListener('abort',platformRetire,{once:true});");
        ""
    } else {
        "if(typeof routeSplitCleanup==='function')routeSplitCleanup();"
    };

    let mut setup = match embed.history {
        HistoryMode::Document => {
            "const routeEmbedAc=new AbortController(),routeEmbedRoot=()=>r.getRootNode();\
r.exactDestroy=()=>{routeEmbedAc.abort();};"
                .to_owned()
        }
        mode => embed_adapter(mode, "/"),
    };

    let faces = plan.facts.embedded_faces.as_ref().map(|faces| {
        // A mount that throws returns nothing to destroy, so it ends itself.
        setup.push_str("try{__faces(document,routeEmbedAc.signal);");
        let rules = crate::resource::quote(&faces.rules);
        // A page can mount the app in the document of a frame too, which has fonts of its own.
        format!(
            "const __faceSheets=new WeakMap();\n\
function __faces(doc,signal){{\n\
  let st=__faceSheets.get(doc);\n\
  if(!st){{\n\
    st=doc.createElement('style');\n\
    st.textContent={rules};\n\
    st.mounts=0;\n\
    (doc.head||doc.documentElement).append(st);\n\
    __faceSheets.set(doc,st);\n\
  }}\n\
  st.mounts++;\n\
  signal.addEventListener('abort',()=>{{if(!--st.mounts){{st.remove();__faceSheets.delete(doc);}}}},{{once:true}});\n\
}}\n"
        )
    });
    let fail = crate::control_emission::pick(
        faces.is_some(),
        "  }catch(e){routeEmbedAc.abort();throw e;}\n",
    );
    let faces = faces.unwrap_or_default();

    // A script can add or remove a listener as soon as it runs.
    let mut adapter = String::new();
    if page.command_key {
        adapter.push_str(&crate::shortcuts::init("r"));
    }
    adapter.extend(crate::css_sheet::anchors(plan, "r"));
    adapter.extend(plan.facts.motion.closing_script("r"));
    if !page.activation.is_empty() {
        adapter.extend(plan.facts.motion.layout_script(plan, "r", true));
    }
    if crate::image_decoder::selected(plan) {
        adapter.push_str(&crate::image_decoder::embedded(plan));
    }
    for script in [
        crate::scroll_start::SCRIPT,
        crate::animation_start::SCRIPT,
        crate::scroll_zoom::SCRIPT,
        crate::image_fade::SCRIPT,
        crate::orientation_lock::SCRIPT,
        crate::wakelock::SCRIPT,
        crate::swipes::SCRIPT,
        crate::text_fit::SCRIPT,
        crate::hint_fit::SCRIPT,
        crate::press_keys::ALERT_DEFAULT,
        crate::view_that_fits::SCRIPT,
    ] {
        if script.selected(plan) {
            adapter.push_str(&script.embedded(plan));
        }
    }
    adapter.extend(crate::autofocus::embedded(plan));
    if page.boot.widget_press {
        adapter.push_str(&crate::press_keys::install("r,routeEmbedAc.signal"));
    }
    if page.press_haptic {
        adapter.push(';');
        adapter.push_str(&crate::press_haptic::install(
            "r,routeEmbedAc.signal",
            !plan.disabled_fieldsets().is_empty(),
            page.cold.inert,
        ));
    }

    if page.boot.disclosure {
        adapter.push(';');
        adapter.push_str(&crate::disclosure::install("r,routeEmbedAc.signal"));
    }

    let form_ref = if crate::control::submit::needed(plan) {
        adapter.push_str(&crate::control::submit::install(true));
        ",'form'"
    } else {
        ""
    };
    let navigate_body = if plan.router.is_some() {
        "if(routeEmbedAc.signal.aborted)return;if(typeof turn==='function'&&typeof routeMove==='function'){turn(()=>{nav=routeMove('open',nav,String(url||'/'));});}else if(typeof routeShow==='function'){routeShow(String(url||'/'),true);patch(r,view());}"
    } else {
        "void url;"
    };
    let url_getter = if plan.router.is_some() {
        "return typeof routeTop==='function'?(routeTop()?.[2]||(typeof routeEmbedAddress==='function'?routeEmbedAddress():'/')):'/';"
    } else {
        "return '/';"
    };

    // A mount whose signal has ended never starts, and reports the address that it would open.
    let given = "String(initialUrl||'/').split('#',1)[0]";
    let unopened = match embed.history {
        _ if plan.router.is_none() => "'/'".into(),
        HistoryMode::Document => address.to_owned(),
        HistoryMode::Memory => given.to_owned(),
        HistoryMode::Hash => {
            format!("location.hash.startsWith('#/')?location.hash.slice(1).split('#',1)[0]:{given}")
        }
    };

    // The first layer wins for important declarations, including those in the host page.
    let install = if page.covered || !page.split_style.is_empty() || crate::routes::joined(plan) {
        "prepend"
    } else {
        "appendChild"
    };
    // What `instPrefix` puts before an id that the app wrote (`field_ids::authored_field`).
    let own = crate::control_emission::pick(
        sanitized_body.contains("__own"),
        "const __own=shadow?/(?!)/:new RegExp('^'+instId+'-');\n  ",
    );
    // An observer that starts after `destroy` ends at its first report.
    let intersections = crate::control_emission::pick(
        sanitized_body.contains("__io("),
        "const __io=(run,area)=>{const o=new IntersectionObserver((...a)=>routeEmbedAc.signal.aborted?o.disconnect():run(...a),area);__obs.push(o);return o;};\n  ",
    );
    // A media query outlives the mount, so its listeners end with it.
    let queries = crate::control_emission::pick(
        sanitized_body.contains("__media("),
        "const __media=q=>{const m=window.matchMedia(q),add=m.addEventListener.bind(m);m.addEventListener=(t,f,o)=>add(t,f,{...Object(o),signal:__sig(o?.signal)});return m;};\n  ",
    );
    // The root of this mount has the window's mode, as `body` has in a page of its own.
    let mode = crate::control_emission::optional(!page.root_mode.is_empty(), || {
        let words = crate::resource::quote(&page.root_mode);
        format!("r.dataset.exactMode={words};")
    });
    // The address is that of the page that imports the module, and so are its events.
    let uses = |text: &str| adapter.contains(text) || sanitized_body.contains(text);
    let page_events =
        embed.history != HistoryMode::Memory && (uses("'popstate'") || uses("'hashchange'"));
    let target = crate::control_emission::choose(
        page_events,
        "/^(pop|hash)/.test(t)?globalThis:window",
        "window",
    );
    let remove =
        crate::control_emission::optional(page_events && uses("removeEventListener("), || {
            format!(
                "const removeEventListener=(t,...args)=>({target}).removeEventListener(t,...args);"
            )
        });
    // The names of anchors are those of the whole tree, so the mount is a scope as a row is one.
    let positions = crate::css_sheet::named_positions(plan);
    let anchors = [
        (positions, "container.dataset.exactAnchorRow='';"),
        (
            positions || crate::css_sheet::names_anchors(plan),
            "container.style.anchorScope='all';",
        ),
    ];
    let anchors = anchors.map(|(used, script)| crate::control_emission::pick(used, script));
    let anchors = anchors.concat();
    let native = crate::routes::NATIVE_LINK;
    let external = crate::routes::external_guard(plan, "a");
    // A style can change every frame. Only a new subtree or a change to an id or an
    // IDREF needs the tree walk. A row's URL can be quoted to protect its key.
    // A name that the mount does not hold means an element of the host page.
    let svg = crate::svg_refs::local_references(plan);
    let drawing = crate::control_emission::pick(
        svg,
        r##"const __named=id=>{
  const own=id.startsWith(instId+'-')?id.slice(instId.length+1):id,held=instId+'-'+own;
  return r.querySelector('#'+CSS.escape(held))?held:own;
};
const __url=id=>'url("#'+CSS.escape(__named(id))+'")';
const __drawing=el=>{
  const href=el.ownerSVGElement&&el.getAttribute('href');
  if(href?.startsWith('#')){
    const id=href.slice(1),next=__named(id);
    if(next!==id)el.setAttribute('href','#'+next);
  }
  const css=el.getAttribute('style');
  if(css?.includes('url(')){
    const next=css.replace(/url\(\s*(["']?)#((?:\\[^]|[^\\])*?)\1\s*\)/g,(url,_,text)=>{
      const id=text.replace(/\\(?:([\da-f]{1,6})\s?|([^]))/gi,(_,hex,char)=>hex?String.fromCodePoint('0x'+hex):char);
      return __named(id)===id?url:__url(id);
    });
    if(next!==css)el.setAttribute('style',next);
  }
};
"##,
    );
    let drawings = crate::control_emission::optional(svg, || {
        format!(
            "for(const el of root.querySelectorAll('[style*=\"url(\"],svg [href]'))__drawing(el);\n{urls}"
        )
    });
    let changes = crate::control_emission::choose(
        svg,
        "records=>{for(const {attributeName:name,target} of records){\
         if(name!=='style'&&name!=='href')return __prefixTree(r);__drawing(target);}}",
        "()=>__prefixTree(r)",
    );
    let watched = crate::control_emission::pick(svg, ",'style','href'");
    // The host can stand in a frame, so `document` and `window` are its own in the whole mount.
    // Another module on the page counts its mounts too, so each starts at a place of its own. The
    // ids keep the form that `idref` reserves, `ex` and digits.
    let module = format!(
        "// Exact3 embedded Web module (LLP 1212.002 D4)\n\
let __exactInstSeq=Math.trunc(Math.random()*1e15);\n\
const __SHADOW_CSS={shadow_css_json};\n\
const __LIGHT_CSS={light_css_json};\n\
const __INITIAL_HTML={initial_html_json};\n\
const __APP_HASH={app_hash_json};\n\
{faces}\
const __IDREF_ATTRS=new Set(['aria-actions','aria-details','aria-controls','aria-labelledby','aria-describedby','aria-activedescendant','popovertarget','commandfor','for','data-transformdragfor'{form_ref}]);\n\
export function mount(host,opts={{}}){{\n\
  const {{initialUrl='/',shadow=true,storageKey,signal}}=opts;\n\
  if(signal?.aborted)return {{url:{unopened},navigate(){{}},destroy(){{}}}};\n\
  const document=host.ownerDocument,window=document.defaultView??globalThis,{{ResizeObserver,MutationObserver}}=window;\n\
  const routeEmbedInitUrl=String(initialUrl||'/');\n\
  const routeEmbedStorageKey=typeof storageKey==='string'?storageKey:'';\n\
  const instId='ex'+(++__exactInstSeq);\n\
  const instPrefix=id=>shadow?id:(id?instId+'-'+id:id);\n\
  {own}let container;\n\
  if(shadow){{\n\
    const sr=host.shadowRoot||host.attachShadow({{mode:'open'}});\n\
    sr.textContent='';\n\
    const st=document.createElement('style');\n\
    st.textContent=__SHADOW_CSS;\n\
    sr.appendChild(st);\n\
    container=document.createElement('div');\n\
    container.dataset.exactApp=__APP_HASH;\n\
    container.dataset.exactInst=instId;\n\
    sr.appendChild(container);\n\
  }}else{{\n\
    const rootNode=host.getRootNode();\n\
    const styleHost=rootNode.host?rootNode:(rootNode.querySelector?.('head')||host);\n\
    if(styleHost&&!styleHost.querySelector?.('style[data-exact-scope=\"'+__APP_HASH+'\"]')){{\n\
      const st=document.createElement('style');\n\
      st.setAttribute('data-exact-scope',__APP_HASH);\n\
      st.textContent=__LIGHT_CSS;\n\
      styleHost.{install}(st);\n\
    }}\n\
    container=document.createElement('div');\n\
    container.dataset.exactApp=__APP_HASH;\n\
    container.dataset.exactInst=instId;\n\
    host.appendChild(container);{anchors}\n\
  }}\n\
  const r=container;{mode}\n\
  r.innerHTML=__INITIAL_HTML;\n\
  {drawing}const __prefixTree=root=>{{\n\
    if(shadow||!root||!root.querySelectorAll)return;\n\
    for(const el of root.querySelectorAll('[id]')){{\n\
      const cur=el.getAttribute('id');\n\
      if(cur&&!cur.startsWith(instId+'-'))el.setAttribute('id',instPrefix(cur));\n\
    }}\n\
    for(const attr of __IDREF_ATTRS){{\n\
      for(const el of root.querySelectorAll('['+attr+']')){{\n\
        const cur=el.getAttribute(attr);\n\
        if(!cur)continue;\n\
        const next=cur.split(/\\s+/).map(tok=>tok&&!tok.startsWith(instId+'-')?instPrefix(tok):tok).join(' ');\n\
        if(next!==cur)el.setAttribute(attr,next);\n\
      }}\n\
    }}\n\
  {drawings}}};\n\
  __prefixTree(r);\n\
  const doc=r.getRootNode();\n\
  const __activeEl=()=>{{const a=doc.activeElement;return a&&r.contains(a)?a:null;}};\n\
  const __byId=id=>{{const pid=instPrefix(id);return (typeof doc.getElementById==='function'?doc.getElementById(pid):null)||r.querySelector('[id=\"'+String(pid).replace(/\\\\/g,'\\\\\\\\').replace(/\"/g,'\\\\\"')+'\"]');}};\n\
  const __noop=()=>{{}};\n\
  {page_port}\
  {setup}\n\
  const __obs=[],__chans=[],__timers=new Set(),__ends=[];\n\
  const __retire=()=>{{for(const end of __ends.splice(0))try{{end({{type:'pagehide',persisted:false}});}}catch(e){{console.error(e);}}r.dispatchEvent(new Event('exact-retire'));}};\n\
  signal?.addEventListener('abort',()=>{{__retire();routeEmbedAc.abort(signal.reason);}},{{once:true,signal:routeEmbedAc.signal}});\n\
  const __RO=typeof ResizeObserver==='function'?class extends ResizeObserver{{constructor(cb){{super(cb);__obs.push(this);}}}}:class{{observe(){{}}disconnect(){{}}}};\n\
  const __MO=typeof MutationObserver==='function'?class extends MutationObserver{{constructor(cb){{super(cb);__obs.push(this);}}}}:class{{observe(){{}}disconnect(){{}}}};\n\
  {intersections}{queries}const __BC=typeof BroadcastChannel==='function'?class extends BroadcastChannel{{constructor(n){{super(n);__chans.push(this);}}}}:class{{postMessage(){{}}close(){{}}}};\n\
  const __sig=s=>{{if(!s)return routeEmbedAc.signal;if(typeof AbortSignal!=='undefined'&&typeof AbortSignal.any==='function')return AbortSignal.any([routeEmbedAc.signal,s]);const ac=new AbortController(),end=e=>ac.abort(e?.target?.reason);if(routeEmbedAc.signal.aborted||s.aborted)ac.abort(routeEmbedAc.signal.aborted?routeEmbedAc.signal.reason:s.reason);else{{routeEmbedAc.signal.addEventListener('abort',end,{{once:true,signal:ac.signal}});s.addEventListener('abort',end,{{once:true,signal:ac.signal}});}}return ac.signal;}};\n\
  const __on=(t,ev,fn,opt)=>t?.addEventListener?.(ev,fn,typeof opt==='object'&&opt?{{...opt,signal:__sig(opt.signal)}}:{{capture:!!opt,signal:routeEmbedAc.signal}});\n\
  // What the app ends when its page closes, it ends when its mount does.\n\
  const addEventListener=(t,fn,opt)=>{{if(t==='pagehide')__ends.push(fn);__on({target},t,fn,opt);}};{remove}\n\
  const setTimeout=(fn,ms,...a)=>{{const id=globalThis.setTimeout(()=>{{__timers.delete(id);fn(...a);}},ms);__timers.add(id);return id;}};\n\
  const setInterval=(fn,ms,...a)=>{{const id=globalThis.setInterval(fn,ms,...a);__timers.add(id);return id;}};\n\
  const clearTimeout=id=>{{__timers.delete(id);globalThis.clearTimeout(id);}};\n\
  const clearInterval=id=>{{__timers.delete(id);globalThis.clearInterval(id);}};\n\
  {adapter}\
  if(!shadow){{\n\
    const __idMo=new __MO({changes});\n\
    __idMo.observe(r,{{childList:true,subtree:true,attributes:true,attributeFilter:['id',...__IDREF_ATTRS{watched}]}});\n\
  }}\n\
  const __baseDestroy=r.exactDestroy;\n\
  routeEmbedAc.signal.addEventListener('abort',()=>{{for(const o of __obs)try{{o.disconnect();}}catch{{}}for(const c of __chans)try{{c.close();}}catch{{}}for(const id of __timers)try{{globalThis.clearTimeout(id);globalThis.clearInterval(id);}}catch{{}}__timers.clear();{retire}}},{{once:true}});\n\
  r.addEventListener('click',e=>{{\n\
    if(e.defaultPrevented||e.button!==0||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey)return;\n\
    const path=typeof e.composedPath==='function'?e.composedPath():[e.target];\n\
    const a=path.find(n=>n&&n.nodeType===1&&n.tagName==='A'&&n.hasAttribute('href'));\n\
    if(!a||a.matches('{native}'))return;\n\
    const href=a.getAttribute('href');\n\
    if(!href||!href.startsWith('/')||href.startsWith('//'))return;{external}\n\
    const ev=new CustomEvent('exact-navigate',{{detail:{{url:href}},cancelable:true,bubbles:true,composed:true}});\n\
    if(!host.dispatchEvent(ev))return;\n\
    e.preventDefault();\n\
    navigate(href);\n\
  }},{{signal:routeEmbedAc.signal}});\n\
  {sanitized_body}\n\
  function navigate(url){{{navigate_body}}}\n\
  function destroy(){{__retire();__baseDestroy?.();if(shadow&&host.shadowRoot)host.shadowRoot.textContent='';else r.remove();}}\n\
  return {{destroy,navigate,get url(){{{url_getter}}}}};\n\
{fail}}}\n"
    );

    // The element belongs to the importing page. Only a mount has a host window.
    let mut out = of_host_window(&module)?;
    if let Some(tag) = &embed.custom_element {
        let tag_json = serde_json::to_string(tag).unwrap();
        out.push_str(&format!(
            "if(typeof customElements!=='undefined'&&!customElements.get({tag_json})){{\n\
  customElements.define({tag_json},class extends HTMLElement{{\n\
    connectedCallback(){{this._exact=mount(this,{{initialUrl:this.getAttribute('initial-url')||'/',shadow:this.getAttribute('shadow')!=='false',storageKey:this.getAttribute('storage-key')||undefined}});}}\n\
    disconnectedCallback(){{this._exact?.destroy();this._exact=null;}}\n\
    navigate(url){{return this._exact?.navigate(url);}}\n\
    get url(){{return this._exact?.url??'/';}}\n\
  }});\n\
}}\n"
        ));
    }

    beside_module(out)
}

#[cfg(test)]
#[path = "embed_build_tests.rs"]
mod tests;
