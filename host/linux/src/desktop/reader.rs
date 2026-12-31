//! The pages of each `iframe`, in web views of WebKitGTK (LLP 1231.000 D20).
use super::{api, backend::Surface, entry, Action};
use crate::host::asks::{self, Ask, Told};
use exact_core_engine::CoreEngine;
use exact_core_plan::{
    frame_veto, handles, node_bindings, vocab::PropId, BindingKey, FRAME_EVENTS,
};
use exact_plan::{EventKind, NodesId};
use futures_channel::oneshot;
use gtk4::{glib, prelude::*, Label, Widget};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, HashMap, VecDeque},
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex,
    },
};
use tabs::Frame;
use webkit::WebKit;
#[cfg(feature = "guest-trial")]
mod bundle;
mod moves;
mod tabs;
mod webkit;

#[derive(Clone)]
enum Page {
    /// HTML of the app. With `links` the app hears presses, and with `all` also automatic steps.
    Document {
        html: Arc<str>,
        scripts: bool,
        links: bool,
        all: bool,
    },
    /// An address on the web with its `sandbox`. It keeps cookies with `allow-same-origin`. The
    /// app can listen to where the page goes. With `asks`, it decides that, and with `waits` a step
    /// waits for its action.
    Web {
        sandbox: Arc<str>,
        listens: bool,
        asks: bool,
        waits: bool,
    },
    #[cfg(feature = "guest-trial")]
    Bundle(Arc<bundle::Bundle>),
}

/// The documents that the package holds, by the number of their declaration.
#[derive(Default)]
pub struct Documents(HashMap<u32, Page>);

impl crate::Http for Documents {
    fn documents(&self) -> Option<&Documents> {
        Some(self)
    }
}

impl Documents {
    /// Nothing for an app without an `iframe`.
    pub(super) fn installed(
        plan: &exact_plan::Plan,
        documents: BTreeMap<u32, String>,
    ) -> Option<Self> {
        exact_core_link::reader::selected(plan).then(|| {
            let page = |(site, html): (u32, String)| (site, document(plan, site, html));
            Self(documents.into_iter().map(page).collect())
        })
    }

    pub(super) fn packet(
        &self,
        host: &Surface<'_>,
        visit: u64,
        node: u32,
        pixels: i32,
    ) -> Option<Box<Packet>> {
        let scene = host.view.snapshot;
        let width = scene.item(node)?.node.width;
        if pixels <= 0 || width <= 0. {
            return None;
        }
        let (target, resource, source) = host.engine.webview_grant(node)?;
        let page = self.0.get(&resource).cloned().or_else(|| {
            let plan = host.engine.plan();
            let site = plan.node(NodesId(resource - 1));
            if exact_core_link::reader::web_page(plan, &site) {
                let listens = FRAME_EVENTS[1..].iter().any(|&e| handles(plan, &site, e));
                let sandbox = sandbox(plan, resource).into();
                let veto = frame_veto(plan, site);
                return Some(Page::Web {
                    sandbox,
                    listens,
                    asks: veto != Some(false),
                    waits: veto.is_none(),
                });
            }
            Some(document(plan, resource, inline(&source)?))
        });
        let page = page.filter(|page| match page {
            Page::Document { html, .. } => !html.contains('\0'),
            Page::Web { .. } => true,
            #[cfg(feature = "guest-trial")]
            Page::Bundle(bundle) => bundle.0.entry == *source,
        });
        let grant = Grant {
            visit,
            session: scene.header.session,
            target,
            resource,
            source,
        };
        Some(Box::new(Packet {
            grant,
            size: Size { width, pixels },
            page,
        }))
    }
}

fn document(plan: &exact_plan::Plan, site: u32, html: String) -> Page {
    let node = plan.node(NodesId(site - 1));
    Page::Document {
        html: html.into(),
        scripts: scripts(sandbox(plan, site)),
        links: handles(plan, &node, EventKind::Navigate),
        all: exact_core_link::reader::reports_all(plan, &node),
    }
}

/// The literal that the check asks for.
fn sandbox(plan: &exact_plan::Plan, site: u32) -> &str {
    let node = plan.node(NodesId(site - 1));
    let mut bindings = node_bindings(plan, &node);
    let sandbox = bindings.find(|b| b.is_prop(PropId::Sandbox));
    sandbox
        .and_then(|b| b.direct_text(plan))
        .unwrap_or_default()
}

fn has(sandbox: &str, token: &str) -> bool {
    sandbox.split_ascii_whitespace().any(|t| t == token)
}

fn scripts(sandbox: &str) -> bool {
    has(sandbox, "allow-scripts")
}

fn inline(url: &str) -> Option<String> {
    let (header, payload) = url.split_once(',')?;
    if payload.contains('\0') {
        return None;
    }
    let header = header.to_ascii_lowercase();
    let mime = header.strip_suffix(";base64").unwrap_or(&header);
    if !matches!(mime, "data:text/html" | "data:text/html;charset=utf-8") {
        return None;
    }
    let bytes = glib::Uri::unescape_bytes(payload, None).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    if text.contains('\0') {
        return None;
    }
    if header == mime {
        return Some(text.to_owned());
    }
    let decoded = glib::base64_decode(text);
    if decoded.contains(&0) || glib::base64_encode(&decoded) != text {
        return None;
    }
    String::from_utf8(decoded).ok()
}

pub(super) struct Packet {
    grant: Grant,
    page: Option<Page>,
    size: Size,
}

#[derive(Clone)]
pub(super) struct Grant {
    visit: u64,
    session: u64,
    target: exact_scene::Target,
    resource: u32,
    source: Arc<str>,
}

#[derive(Clone, Copy, PartialEq)]
struct Size {
    width: f32,
    pixels: i32,
}

impl Grant {
    // A sibling can advance the scene revision without replacing the document.
    fn same(&self, next: &Self) -> bool {
        self.visit == next.visit
            && self.session == next.session
            && self.target.node == next.target.node
            && self.target.generation == next.target.generation
            && self.resource == next.resource
            && self.source == next.source
    }

    pub(super) fn current(&self, host: &Surface<'_>, visit: u64) -> bool {
        let scene = host.view.snapshot;
        self.visit == visit
            && self.session == scene.header.session
            && host.engine.webview_policy(self.session, self.target) == Some(self.resource)
            && host
                .engine
                .webview_source_matches(self.session, self.target, &self.source)
    }
}

/// A page has loaded, or a document of the app has a height at the width of its box.
pub(crate) struct Measurement {
    pub(super) grant: Grant,
    delivered: std::sync::Weak<AtomicBool>,
    size: Option<(f32, f32)>,
}

impl Measurement {
    pub(crate) fn apply(self, engine: &mut CoreEngine) -> Result<bool, String> {
        let Some(delivered) = self.delivered.upgrade() else {
            return Ok(false);
        };
        let g = self.grant;
        let first = match self.size {
            None => true,
            Some((width, height)) => {
                let (node, resource) = (g.target, g.resource);
                if !engine
                    .webview_size_for_source(g.session, node, resource, &g.source, width, height)
                {
                    return Ok(false);
                }
                !delivered.swap(true, Ordering::Relaxed)
            }
        };
        if first {
            engine.webview_loaded(g.session, g.target, g.resource, &g.source)?;
        }
        Ok(true)
    }
}

/// What a page has for the app.
enum Said {
    /// A text of a document, or none once the document has ended its messages.
    Text(Option<String>),
    /// What a page of the web did. A later report can take the place of one that waits.
    Moved(Arc<Mutex<Option<Report>>>),
}

/// The second gets whether a step that waits for the action may go on. Without an answer it may not.
type Report = (Told, Option<oneshot::Sender<bool>>);

pub(super) struct Message {
    grant: Grant,
    active: std::sync::Weak<AtomicBool>,
    said: Said,
    _slot: Arc<()>,
}

impl Message {
    pub(super) fn current(&self, surface: &Surface<'_>, visit: u64) -> bool {
        self.grant.current(surface, visit)
    }

    /// Whether the person pressed a link of the page.
    pub(super) fn pressed(&self) -> bool {
        match &self.said {
            Said::Moved(report) => {
                let report = report.lock().unwrap();
                report.as_ref().is_some_and(|(told, _)| told.pressed())
            }
            Said::Text(_) => false,
        }
    }

    pub(super) fn apply(self, engine: &mut CoreEngine) -> Result<(), String> {
        let Some(_mount) = self.active.upgrade() else {
            return Ok(());
        };
        let g = self.grant;
        let (session, target, resource, source) = (g.session, g.target, g.resource, &*g.source);
        match self.said {
            Said::Text(Some(text)) => {
                engine.webview_message(session, target, resource, source, &text)
            }
            Said::Text(None) => engine.webview_closed(session, target, resource, source),
            Said::Moved(report) => {
                let Some((told, answer)) = report.lock().unwrap().take() else {
                    return Ok(());
                };
                let goes = told.report(engine, (session, target, resource, source))?;
                if let Some(answer) = answer {
                    let _ = answer.send(goes);
                }
                Ok(())
            }
        }
    }
}

const MISSING: &str = "To show this page, install libwebkitgtk-6.0-4 (webkitgtk6.0 on Fedora).";
const UNSAFE: &str = "This page needs bubblewrap, and a system that lets it start a sandbox.";
const FAILED: &str = "This page did not load.";
const REFUSED: &str = "This document is unavailable. Use a bundled HTML file or an HTML data URL.";

/// What all windows of an app share for their pages. WebKit starts with the first page.
pub(super) struct App {
    /// Where pages with `allow-same-origin` keep their cookies and storage.
    folder: Option<PathBuf>,
    library: &'static str,
    webkit: OnceCell<Result<Rc<WebKit>, &'static str>>,
    private: OnceCell<glib::Object>,
    kept: OnceCell<glib::Object>,
    browse: Box<dyn Fn(&str)>,
}

impl App {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            library: "libwebkitgtk-6.0.so.4",
            webkit: OnceCell::new(),
            private: OnceCell::new(),
            kept: OnceCell::new(),
            browse: Box::new(entry::launch),
        }
    }

    pub fn shared(app: &api::App) -> Rc<Self> {
        Rc::new(Self::new(
            super::data_dir(app).ok().map(|dir| dir.join("web")),
        ))
    }

    fn webkit(&self) -> Result<Rc<WebKit>, &'static str> {
        let open = || {
            let webkit = WebKit::open(self.library).map_err(|error| {
                eprintln!("{MISSING} {error}");
                MISSING
            })?;
            // WebKit ends the process when it cannot start its sandbox.
            if !sandboxed() {
                eprintln!("{UNSAFE}");
                return Err(UNSAFE);
            }
            // GTK takes a session without a font resolution to have 96 dots per inch. WebKit
            // would give its pages no width.
            let settings = gtk4::Settings::default().filter(|s| s.gtk_xft_dpi() <= 0);
            settings.inspect(|settings| settings.set_gtk_xft_dpi(96 * 1024));
            webkit.keep_context();
            Ok(Rc::new(webkit))
        };
        self.webkit.get_or_init(open).clone()
    }

    fn network(&self, webkit: &WebKit, keep: bool) -> Option<&glib::Object> {
        if !keep {
            return Some(self.private.get_or_init(|| webkit.network(None)));
        }
        let folder = self.folder.as_ref()?;
        // The database of the cookies needs its folder.
        std::fs::create_dir_all(folder).ok()?;
        let folder = folder.to_str()?;
        Some(self.kept.get_or_init(|| webkit.network(Some(folder))))
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new(None)
    }
}

fn sandboxed() -> bool {
    if cfg!(test) {
        return true;
    }
    let usr = ["--unshare-user", "--ro-bind", "/usr", "/usr"];
    let links = [
        "--symlink",
        "usr/lib",
        "lib",
        "--symlink",
        "usr/lib64",
        "lib64",
    ];
    std::env::var_os("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").is_none()
        && std::process::Command::new("/usr/bin/bwrap")
            .args(usr.iter().chain(&links).chain(&["--", "/usr/bin/true"]))
            .status()
            .is_ok_and(|status| status.success())
}

pub(super) struct Mount {
    root: Frame,
    tx: Sender<Action>,
    app: Rc<App>,
    load: Option<Rc<Load>>,
}

impl Mount {
    pub(super) fn new(tx: Sender<Action>, app: Rc<App>) -> Self {
        let root = Frame::new();
        root.set_overflow(gtk4::Overflow::Hidden);
        root.add_css_class("exact-reader");
        root.connect_realize(|root| {
            const KEYS: &str = "exact-readers";
            let window = root.root().and_downcast::<gtk4::Window>();
            if let Some(window) = window.filter(|window| !window.has_css_class(KEYS)) {
                window.add_css_class(KEYS);
                tabs::traversal(&window);
            }
        });
        Self {
            root,
            tx,
            app,
            load: None,
        }
    }
    pub(super) fn widget(&self) -> Widget {
        self.root.clone().upcast()
    }

    pub(super) fn present(&mut self, packet: Option<&Packet>) {
        if let (Some(load), Some(p)) = (&self.load, packet) {
            if load.grant.same(&p.grant) {
                load.resize(p.size);
                return;
            }
        }
        self.load = None;
        self.root.clear();
        if let Some(Packet { grant, page, size }) = packet {
            self.open(grant.clone(), page.clone(), *size);
        }
    }

    fn open(&mut self, grant: Grant, page: Option<Page>, size: Size) {
        let address = grant.source.to_string();
        self.open_at(grant, page, size, address);
    }

    /// Open the page again, at an address that the app asked for since it named the source.
    fn again(&mut self, load: &Load, address: String) {
        self.load = None;
        self.root.clear();
        self.open_at(
            load.grant.clone(),
            load.page.clone(),
            load.size.get(),
            address,
        );
    }

    fn open_at(&mut self, grant: Grant, page: Option<Page>, size: Size, address: String) {
        // A read-only document is one tab stop until `stops` finds a link in it. The view of any
        // other page takes the focus itself.
        self.root
            .set_focusable(matches!(page, Some(Page::Document { scripts: false, .. })));
        let load = Rc::new(Load {
            root: self.root.clone(),
            tx: self.tx.clone(),
            app: self.app.clone(),
            grant,
            page,
            size: Cell::new(size),
            serial: Cell::new(0),
            ready: Cell::new(false),
            site: moves::Site::new(address),
            moves: moves::Moves::default(),
            content: OnceCell::new(),
            delivered: RefCell::default(),
            failed: Cell::new(false),
            closed: Cell::new(false),
            posts: RefCell::default(),
        });
        match (load.page.clone(), self.app.webkit()) {
            (None, _) => load.refuse(REFUSED),
            (_, Err(reason)) => load.refuse(reason),
            (Some(page), Ok(webkit)) => {
                let weak = Rc::downgrade(&load);
                glib::spawn_future_local(async move {
                    if start(webkit, &weak, page).await.is_none() {
                        refuse(&weak);
                    }
                });
            }
        }
        self.load = Some(load);
    }

    /// Do what an action asks of the page.
    pub(super) fn ask(&mut self, ask: Ask) {
        let Some(load) = self.load.clone() else {
            return;
        };
        if !matches!(ask, Ask::Post(_)) {
            load.drops();
        }
        match (ask, &load.page) {
            (Ask::Post(text), Some(Page::Document { scripts: true, .. })) => load.post(text),
            (Ask::Reload { whole }, Some(Page::Web { .. })) if !load.failed.get() => {
                if let (Some(view), Ok(webkit)) = (load.view(), self.app.webkit()) {
                    load.restore(&webkit);
                    if load.asks() {
                        load.lift(&webkit, &load.address());
                    }
                    webkit.reload(&view, whole);
                }
            }
            // A document has no cache. To load it again is to open another one.
            (Ask::Reload { .. }, _) => self.again(&load, load.site.asked()),
            (ask, Some(Page::Web { .. })) => self.travel(&load, ask),
            _ => {}
        }
    }
}

// Replacement drops the last strong reference. Resizing keeps focus
// and selection in the guest and cancels only the old measurement.
struct Load {
    root: Frame,
    tx: Sender<Action>,
    app: Rc<App>,
    grant: Grant,
    page: Option<Page>,
    size: Cell<Size>,
    serial: Cell<u64>,
    ready: Cell<bool>,
    site: moves::Site,
    moves: moves::Moves,
    /// What the view of a web page may load.
    content: OnceCell<glib::Object>,
    // Only the mount owns this receipt. A queued report cannot outlive the
    // document, even if its replacement has the same source and generation.
    delivered: RefCell<Arc<AtomicBool>>,
    failed: Cell<bool>,
    /// The document has closed itself, or its process has ended.
    closed: Cell<bool>,
    /// Texts of the app until the document asks for them, and its request until there is one.
    posts: RefCell<(VecDeque<String>, Option<webkit::Reply>)>,
}
impl Load {
    fn web(&self) -> bool {
        matches!(self.page, Some(Page::Web { .. }))
    }

    /// Whether the app decides about each step of the page.
    fn asks(&self) -> bool {
        matches!(self.page, Some(Page::Web { asks: true, .. }))
    }

    /// Whether a page of the web runs its scripts.
    fn scripts(&self) -> bool {
        matches!(&self.page, Some(Page::Web { sandbox, .. }) if has(sandbox, "allow-scripts"))
    }

    /// Whether a step waits for the action of the app.
    fn waits(&self) -> bool {
        matches!(self.page, Some(Page::Web { waits: true, .. }))
    }

    fn resize(self: &Rc<Self>, size: Size) {
        if self.size.replace(size) == size {
            return;
        }
        if let Some(child) = self.root.first_child() {
            if let Some(label) = child.downcast_ref::<Label>() {
                self.measure_label(label);
            } else if self.ready.get() && !self.web() {
                measure(&child, self);
            }
        }
    }

    fn report(&self, height: Option<i32>) {
        let _ = self.tx.send(Action::Measured(Box::new(Measurement {
            grant: self.grant.clone(),
            delivered: Arc::downgrade(&self.delivered.borrow()),
            size: height.map(|h| (self.size.get().width, h.max(1) as f32)),
        })));
    }

    fn post(&self, text: String) {
        let mut posts = self.posts.borrow_mut();
        if self.failed.get() || self.closed.get() || posts.0.len() == 64 {
            return;
        }
        posts.0.push_back(text);
        self.answer(&mut posts);
    }

    fn tell(&self, said: Said, slot: Arc<()>) {
        let _ = self.tx.send(Action::Message(Box::new(Message {
            grant: self.grant.clone(),
            active: Arc::downgrade(&self.delivered.borrow()),
            said,
            _slot: slot,
        })));
    }

    /// End the messages of a document with scripts. It stays in its box if it closed itself.
    fn close(&self) {
        let scripts = matches!(self.page, Some(Page::Document { scripts: true, .. }));
        if scripts && !self.closed.replace(true) {
            self.posts.take();
            self.tell(Said::Text(None), Arc::default());
        }
    }

    fn answer(&self, (texts, asked): &mut (VecDeque<String>, Option<webkit::Reply>)) {
        if texts.is_empty() {
            return;
        }
        if let Some(reply) = asked.take() {
            reply.give(&texts.pop_front().unwrap());
        }
    }

    fn refuse(&self, reason: &str) {
        if self.failed.replace(true) {
            return;
        }
        self.drops();
        // Cancel pending body measurements. A refusal label only reports size.
        self.delivered.replace(Arc::new(AtomicBool::new(true)));
        self.root.clear();
        let label = Label::new(Some(reason));
        label.set_wrap(true);
        label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        label.set_xalign(0.);
        label.set_yalign(0.);
        self.root.show(&label);
        self.measure_label(&label);
    }

    fn measure_label(&self, label: &Label) {
        // The app gives the box of a web page its size.
        if !self.web() {
            let pixels = self.size.get().pixels;
            let vertical = gtk4::Orientation::Vertical;
            self.report(Some(label.measure(vertical, pixels).1));
        }
    }
}

fn refuse(owner: &Weak<Load>) {
    if let Some(load) = owner.upgrade() {
        load.refuse(if load.web() { FAILED } else { REFUSED });
    }
}

const RULE: &[u8] = br#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}},{"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}}]"#;
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'; script-src";

async fn start(webkit: Rc<WebKit>, owner: &Weak<Load>, page: Page) -> Option<()> {
    let app = owner.upgrade()?.app.clone();
    match page {
        Page::Document {
            html,
            scripts,
            links,
            ..
        } => {
            let policy = format!(
                "{POLICY} {}",
                if scripts { "'unsafe-inline'" } else { "'none'" }
            );
            let content = webkit.content();
            let rule = glib::Bytes::from_static(RULE);
            webkit.restrict(&content, rule).await?;
            if scripts {
                listen(&webkit, &content, owner, "null", false)?;
            }
            let forms = links.then(asks::Forms::new);
            if let Some(forms) = forms {
                webkit.add_script(&content, &forms.script(""), WORLD);
            }
            let network = app.network(&webkit, false)?;
            let guest = Guest {
                scripts,
                ..Guest::new(network, &content, &policy)
            };
            let view = prepare(&webkit, owner, guest)?;
            navigation(&webkit, &view, owner, "about:blank".into(), forms);
            view.set_can_focus(scripts);
            // Standards mode keeps body metrics independent of the old viewport.
            webkit.load_html(
                &view,
                &format!(
                    r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="{policy}">{html}"#
                ),
            );
        }
        Page::Web { sandbox, waits, .. } => {
            let network = app.network(&webkit, has(&sandbox, "allow-same-origin"))?;
            let content = webkit.content();
            if waits {
                let page = owner.clone();
                webkit.hear(&content, "steps", WORLD, move |address| {
                    page.upgrade().inspect(|load| load.moves.names(&address));
                })?;
                webkit.add_script(&content, moves::STEPS, WORLD);
            }
            // The page gets the flags that the attribute gives a frame.
            let policy = format!("sandbox {sandbox}");
            let guest = Guest {
                scripts: scripts(&sandbox),
                web: true,
                ..Guest::new(network, &content, &policy)
            };
            let view = prepare(&webkit, owner, guest)?;
            let load = owner.upgrade()?;
            load.watch(&webkit, &view, content);
            navigation(&webkit, &view, owner, String::new(), None);
            webkit.load(&view, &load.site.asked());
        }
        #[cfg(feature = "guest-trial")]
        Page::Bundle(bundle) => bundle.open(webkit, owner).await?,
    }
    Some(())
}

/// Start a blank guest before launching a worker or displaying the page edition.
/// No application page or message channel exists during this check.
#[cfg(feature = "page-activities")]
pub(super) fn check_process() -> Result<(), String> {
    gtk4::init().map_err(|e| e.to_string())?;
    let webkit = App::default().webkit()?;
    let probe = async {
        let content = webkit.content();
        let rule = glib::Bytes::from_static(RULE);
        webkit.restrict(&content, rule).await?;
        let network = webkit.network(None);
        let policy = format!("{POLICY} 'none'");
        let view = webkit.view(&Guest::new(&network, &content, &policy).properties(&webkit))?;
        let answer = webkit.evaluate(&view, "1", None).await?;
        (answer == 1.).then_some(())
    };
    glib::MainContext::default()
        .block_on(glib::future_with_timeout(
            std::time::Duration::from_secs(30),
            probe,
        ))
        .ok()
        .flatten()
        .ok_or_else(|| {
            "Cannot start WebKit. Check the Linux browser installation and relaunch.".into()
        })
}

/// What a web view may do. Everything that a page could ask of the person is off.
struct Guest<'a> {
    network: &'a glib::Object,
    content: &'a glib::Object,
    policy: &'a str,
    scripts: bool,
    web: bool,
    context: Option<&'a glib::Object>,
}

impl<'a> Guest<'a> {
    fn new(network: &'a glib::Object, content: &'a glib::Object, policy: &'a str) -> Self {
        Self {
            network,
            content,
            policy,
            scripts: false,
            web: false,
            context: None,
        }
    }

    fn properties(&self, webkit: &WebKit) -> Vec<(&'static str, glib::Value)> {
        let settings = webkit.settings();
        for (name, on) in [
            ("enable-javascript-markup", self.scripts),
            ("enable-media", self.web),
            ("enable-page-cache", self.web),
            ("enable-html5-local-storage", self.web),
            ("enable-webgl", self.web),
            ("enable-webrtc", false),
            ("enable-media-stream", false),
            ("allow-file-access-from-file-urls", false),
            ("allow-universal-access-from-file-urls", false),
            ("allow-modal-dialogs", false),
            ("javascript-can-open-windows-automatically", false),
        ] {
            settings.set_property(name, on);
        }
        let mut properties = vec![
            ("settings", settings.to_value()),
            ("network-session", self.network.to_value()),
            ("user-content-manager", self.content.to_value()),
            ("default-content-security-policy", self.policy.to_value()),
        ];
        properties.extend(
            self.context
                .map(|context| ("web-context", context.to_value())),
        );
        properties
    }
}

fn prepare(webkit: &Rc<WebKit>, owner: &Weak<Load>, guest: Guest<'_>) -> Option<Widget> {
    let view = webkit.view(&guest.properties(webkit))?;
    let load = owner.upgrade()?;
    // WebKit refuses what a handler takes and leaves unanswered.
    for signal in [
        "permission-request",
        "context-menu",
        "run-file-chooser",
        "authenticate",
        "script-dialog",
        "enter-fullscreen",
    ] {
        view.connect_local(signal, false, |_| Some(true.to_value()));
    }
    let process = owner.clone();
    view.connect_local("web-process-terminated", false, move |_| {
        refuse(&process);
        // The refusal has cancelled every report before this one.
        process.upgrade().inspect(|load| {
            load.close();
            load.crashes();
        });
        None
    });
    let done = owner.clone();
    view.connect_local("close", false, move |_| {
        done.upgrade().inspect(|load| load.close());
        None
    });
    let (failed, lost) = (owner.clone(), webkit.clone());
    view.connect_local("load-failed", false, move |values| {
        match failed.upgrade().filter(|load| load.web()) {
            Some(load) => {
                let address = values[2].get::<String>().unwrap_or_default();
                load.breaks(&lost, address, &values[3].get::<glib::Error>().unwrap());
            }
            None => refuse(&failed),
        }
        Some(true.to_value())
    });
    let (ready, committed) = (owner.clone(), webkit.clone());
    view.connect_local("load-changed", false, move |values| {
        let load = ready.upgrade().filter(|load| !load.failed.get())?;
        let event = webkit::number(&values[1]);
        if load.web() {
            load.passes(&committed, &values[0].get::<Widget>().unwrap(), event);
        } else if event == webkit::FINISHED && !load.ready.replace(true) {
            let view = values[0].get::<Widget>().unwrap();
            measure(&view, &load);
            if load.root.is_focusable() {
                glib::spawn_future_local(stops(committed.clone(), ready.clone(), view));
            }
        }
        None
    });
    load.root.show(&view);
    Some(view)
}

/// Let Tab into a read-only document that has something to focus, such as a link.
async fn stops(webkit: Rc<WebKit>, owner: Weak<Load>, view: Widget) {
    const FIND: &str = "Number([...document.querySelectorAll('*')].some(e => e.tabIndex >= 0))";
    let found = webkit.evaluate(&view, FIND, Some("exact.measure")).await;
    let load = owner.upgrade().filter(|load| !load.failed.get());
    if let Some(load) = load.filter(|_| found == Some(1.)) {
        let focused = load.root.has_focus();
        view.set_can_focus(true);
        load.root.set_focusable(false);
        if focused {
            view.grab_focus();
        }
    }
}

/// The `scheme://host` or `scheme://host:port` of an address on the web.
fn origin(address: &str) -> Option<String> {
    let url = glib::Uri::parse(address, glib::UriFlags::SCHEME_NORMALIZE).ok()?;
    let (scheme, host) = (url.scheme(), url.host()?);
    let web = matches!(scheme.as_str(), "http" | "https") && !host.is_empty();
    let host = match host.contains(':') {
        true => format!("[{host}]"),
        false => host.into(),
    };
    let port = match url.port() {
        -1 => String::new(),
        port => format!(":{port}"),
    };
    web.then(|| format!("{scheme}://{host}{port}").to_ascii_lowercase())
}

fn secure(address: &str) -> bool {
    origin(address).is_some_and(|origin| origin.starts_with("https:"))
}

/// The page stays at its own address. A link that the person presses opens in their browser when
/// it leads elsewhere.
fn navigation(
    webkit: &Rc<WebKit>,
    view: &Widget,
    owner: &Weak<Load>,
    expected: String,
    forms: Option<asks::Forms>,
) {
    let first = Cell::new(true);
    let (webkit, owner) = (webkit.clone(), owner.clone());
    let (opens, window) = (webkit.clone(), owner.clone());
    view.connect_local("create", false, move |values| {
        if let Some(load) = window.upgrade().filter(|load| !load.failed.get()) {
            open(&opens, &load, &opens.action(&values[1]));
        }
        Some(None::<Widget>.to_value())
    });
    view.connect_local("decide-policy", false, move |values| {
        let decision = values[1].get::<glib::Object>().unwrap();
        let kind = webkit::number(&values[2]);
        let allow = |allow| {
            webkit.decide(&decision, allow);
            Some(true.to_value())
        };
        let Some(load) = owner.upgrade().filter(|load| !load.failed.get()) else {
            return allow(false);
        };
        let home = |address: &str| load.site.admits(address);
        if kind == webkit::RESPONSE {
            let response = webkit.response(&decision);
            let address = response.address.unwrap_or_default();
            if response.main {
                load.moves.status.set(response.status);
            }
            return allow(match load.web() {
                true => !response.main || (response.supported && home(&address)),
                false => response.main && response.supported && address == expected,
            });
        }
        let step = webkit.step(&decision);
        if kind == webkit::NAVIGATION && first.replace(false) {
            let asked = load.web() || step.address == expected;
            if !asked || step.redirect || step.gesture {
                return allow(false);
            }
            let (answer, result) = oneshot::channel();
            let grant = Box::new(load.grant.clone());
            let _ = load.tx.send(Action::Approve(grant, answer));
            let (webkit, current) = (webkit.clone(), owner.clone());
            glib::spawn_future_local(async move {
                let approved = result.await.unwrap_or(false)
                    && current.upgrade().is_some_and(|load| !load.failed.get());
                webkit.decide(&decision, approved);
                if !approved {
                    refuse(&current);
                }
            });
            return Some(true.to_value());
        }
        if kind == webkit::NEW_WINDOW && load.web() {
            open(&webkit, &load, &step);
            return allow(false);
        }
        let web = origin(&step.address).is_some();
        if let Some(forms) = forms.filter(|_| web) {
            let all = kind == webkit::NAVIGATION
                && matches!(load.page, Some(Page::Document { all: true, .. }));
            // Only the isolated form observer knows the action without the fields.
            let to = if step.link || (all && !step.form && !step.history && !step.again) {
                forms.navigation(step.address, step.gesture, all)
            } else if step.gesture {
                forms.sent(&step.address)
            } else {
                None
            };
            if let Some(to) = to {
                load.presses(to);
            }
            return allow(false);
        }
        let asks = load.asks();
        if step.gesture && step.link && web && !asks && !(load.web() && home(&step.address)) {
            (load.app.browse)(&step.address);
            return allow(false);
        }
        // A place in the document is no other page.
        if !load.web() && kind == webkit::NAVIGATION && moves::within(&expected, &step.address) {
            return allow(true);
        }
        let inside = web || step.address.starts_with("about:");
        if !(load.web() && kind == webkit::NAVIGATION && inside) {
            return allow(false);
        }
        // The page can go back to a site where the app has taken it before.
        let back = step.history && !asks && !home(&step.address);
        if back && load.recalls(&webkit, &step.address) {
            load.leaves(&webkit, &step.address, true);
        }
        if load.site.opens() {
            let ours = load.site.asks_for(&step);
            if ours && asks && step.redirect {
                if load.waits() {
                    load.holds(&webkit, "redirect", step.address, Some(decision));
                    return Some(true.to_value());
                }
                load.presses(format!("redirect\n{}", step.address));
                load.turns(&webkit, step.address);
                return allow(false);
            }
            return allow(ours && home(&step.address));
        }
        if asks {
            // A frame in the page is empty without this step too.
            if step.address.starts_with("about:blank") {
                return allow(false);
            }
            let kind = step.kind();
            if load.waits() && kind != webkit::BACK && load.moves.named(&step.address) {
                load.holds(&webkit, kind, step.address, Some(decision));
                return Some(true.to_value());
            }
            if load.waits() && kind == "form" && !load.scripts() {
                load.finds(&webkit, step, decision);
                return Some(true.to_value());
            }
            load.moves.starts(step);
        } else {
            let link = (step.gesture && step.link).then_some(step.address);
            load.moves.link.replace(link);
        }
        if load.site.waits(&decision) {
            return Some(true.to_value());
        }
        allow(true)
    });
}

/// Show the new window of a page with `allow-popups` in the browser of the person, once they have
/// pressed something. A form that posts what they wrote opens nothing, since an address leaves it out.
/// An app that decides gets each of them instead.
fn open(webkit: &Rc<WebKit>, load: &Rc<Load>, step: &webkit::Step) {
    if load.asks() {
        if step.gesture && origin(&step.address).is_some() {
            load.decides(webkit, step.kind(), step.address.clone());
        }
        return;
    }
    let allowed =
        matches!(&load.page, Some(Page::Web { sandbox, .. }) if has(sandbox, "allow-popups"));
    if allowed && step.gesture && step.get && origin(&step.address).is_some() {
        (load.app.browse)(&step.address);
    }
}

/// The scripts of the host run apart from those of the page.
const WORLD: &str = "exact.page";

const LISTENER: &str = r#"
(() => {
    if (location.origin !== 'ORIGIN' || (SECURE && !isSecureContext)) return;
    const { page: channel, posts } = window.webkit.messageHandlers;
    if (posts) addEventListener('DOMContentLoaded', async () => {
        try {
            for (;;) {
                const data = await posts.postMessage('');
                dispatchEvent(new MessageEvent('message', { data }));
            }
        } catch {}
    });
    const encoder = new TextEncoder();
    let start = performance.now(), count = 0;
    addEventListener('message', event => {
        if (!event.isTrusted || event.source !== window || event.origin !== 'ORIGIN'
            || typeof event.data !== 'string' || event.data.length > 4096
            || encoder.encode(event.data).length > 4096) return;
        const now = performance.now();
        if (now - start >= 1000) { start = now; count = 0; }
        if (++count <= 64) channel.postMessage(event.data);
    });
})();
"#;

fn listen(
    webkit: &WebKit,
    content: &glib::Object,
    owner: &Weak<Load>,
    origin: &str,
    secure: bool,
) -> Option<()> {
    let current = |owner: &Weak<Load>| {
        let load = owner.upgrade()?;
        (!load.failed.get() && !load.closed.get()).then_some(load)
    };
    // Only GTK allocates slots. Dropping a queued action on any worker path
    // returns its slot, including discarded actions from a previous visit.
    let slots = Arc::new(());
    let page = owner.clone();
    webkit.hear(content, "page", WORLD, move |bytes| {
        let Some(load) = current(&page) else {
            return;
        };
        if bytes.len() > 4096 || Arc::strong_count(&slots) > 64 {
            return;
        }
        if let Ok(text) = std::str::from_utf8(&bytes) {
            load.tell(Said::Text(Some(text.into())), slots.clone());
        }
    })?;
    if !secure {
        let page = owner.clone();
        webkit.answer(content, "posts", WORLD, move |reply| {
            if let Some(load) = current(&page) {
                let mut posts = load.posts.borrow_mut();
                posts.1 = Some(reply);
                load.answer(&mut posts);
            }
        })?;
    }
    let script = LISTENER.replace("ORIGIN", origin);
    webkit.add_script(
        content,
        &script.replace("SECURE", &secure.to_string()),
        WORLD,
    );
    Some(())
}

fn measure(view: &Widget, load: &Rc<Load>) {
    let Ok(webkit) = load.app.webkit() else {
        return;
    };
    let serial = load.serial.get() + 1;
    load.serial.set(serial);
    let owner = Rc::downgrade(load);
    let active = move |load: &Rc<Load>| !load.failed.get() && load.serial.get() == serial;
    view.add_tick_callback(move |view, _| {
        let Some(load) = owner.upgrade().filter(active) else {
            return glib::ControlFlow::Break;
        };
        if view.width() != load.size.get().pixels {
            return glib::ControlFlow::Continue;
        }
        let current = owner.clone();
        let ratio = webkit.evaluate(
            view,
            r#"(() => {
                if (!innerWidth || !Number.isFinite(devicePixelRatio)) return NaN;
                const body = document.body;
                if (!body) return 1 / innerWidth;
                const bottom = parseFloat(getComputedStyle(body).marginBottom) || 0;
                const height = body.getBoundingClientRect().top + scrollY
                    + Math.max(body.scrollHeight, body.offsetHeight) + bottom;
                return Math.max(1, Math.ceil(height)) / innerWidth;
            })()"#,
            Some("exact.measure"),
        );
        glib::spawn_future_local(async move {
            let ratio = ratio.await;
            if let Some(load) = current.upgrade().filter(active) {
                match ratio.and_then(|ratio| height(ratio, load.size.get().pixels)) {
                    Some(h) => load.report(Some(h)),
                    None => load.refuse(REFUSED),
                }
            }
        });
        glib::ControlFlow::Break
    });
}

// WebKit scales CSS pixels with the display font DPI. Convert its
// body-to-viewport ratio back into GTK logical pixels.
fn height(ratio: f64, pixels: i32) -> Option<i32> {
    let h = (ratio * f64::from(pixels)).round();
    (1.0..=f64::from(i32::MAX)).contains(&h).then_some(h as i32)
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
