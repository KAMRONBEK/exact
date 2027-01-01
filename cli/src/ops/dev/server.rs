//! Local HTTP dev server with run-unique generations, `routes.json` resolution,
//! and response-only reload injection so `exact-static-web` stays untouched (LLP 1199 D4).

use super::{runs, views::Views, watch::InputWatch};
use exact_op::Verdict;
use rustix::event::{poll, PollFd, PollFlags};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{self, BufRead, BufReader, Cursor, ErrorKind, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

#[cfg(not(windows))]
use std::io::{pipe as shutdown_pair, PipeReader as Stop, PipeWriter as Wake};
#[cfg(windows)]
use std::net::{TcpStream as Stop, TcpStream as Wake};

// Winsock can wait only on sockets. Reserve both ends before serving so
// shutdown still works when the process can't open another descriptor.
#[cfg(windows)]
fn shutdown_pair() -> std::io::Result<(Stop, Wake)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let wake = TcpStream::connect(listener.local_addr()?)?;
    let (stop, peer) = listener.accept()?;
    if peer != wake.local_addr()? {
        return Err(std::io::Error::other("unexpected shutdown peer"));
    }
    Ok((stop, wake))
}

// Each visible page holds one for its reload poll, and WebKit opens a spare one for a page that loads.
const MAX_CONNECTIONS: usize = 64;
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_HEADER_LINE: usize = 8 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_RETAINED_SCRIPT_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, serde::Deserialize)]
pub struct RouteRow {
    #[serde(alias = "url")]
    pub pattern: String,
    pub document: Option<String>,
    #[serde(default)]
    param_map: String,
    pub status: Option<u16>,
    pub redirect: Option<String>,
}

#[derive(Clone, Debug)]
struct IosRevision {
    revision: String,
    plan: Vec<u8>,
    sites: Vec<u8>,
    ibc: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default)]
struct ActiveState {
    policies: runs::Policies,
    translation: Option<Box<(String, String)>>,
    revision: String,
    retained: Vec<PathBuf>,
    ios_revisions: Vec<Arc<IosRevision>>,
    routes: Vec<RouteRow>,
    error_html: Option<String>,
    /// Set when the pages load previews from an origin of their own.
    previews: Option<PreviewOrigin>,
    /// Set when the views of the site load apart.
    views: Option<Views>,
}

/// The origin that serves the frames of a gallery with `web_previews.paths`.
#[derive(Clone, Debug)]
enum PreviewOrigin {
    /// On this port of the address that the browser used.
    Port(u16),
    /// Behind a reverse proxy.
    Public(String),
}

impl PreviewOrigin {
    fn at(&self, host: &str) -> String {
        match self {
            Self::Port(port) => format!("http://{host}:{port}"),
            Self::Public(origin) => origin.clone(),
        }
    }
}

impl ActiveState {
    fn version(&self, ios: bool) -> &str {
        if ios {
            // A web build can finish without publishing an iOS manifest.
            self.ios_revisions.last().map_or("", |r| &r.revision)
        } else {
            &self.revision
        }
    }
}

struct Publication {
    ios_requested: Option<AtomicBool>,
    active: Mutex<Arc<ActiveState>>,
    changed: Condvar,
}

pub struct BuildOutcome {
    pub source_paths: Vec<PathBuf>,
    pub passed: bool,
    pub revision: String,
    pub summary: String,
    pub warnings: Vec<String>,
    /// The site and its warnings are what the last build reported.
    pub repeated: bool,
    /// A newer save replaced this build before it was published.
    pub superseded: bool,
}

pub struct DevServer {
    app: PathBuf,
    run_id: String,
    run_root: PathBuf,
    bound: SocketAddr,
    public_url: String,
    /// Serve the pages of a release build, whose routes load as they do when published.
    release: bool,
    generation: u64,
    session: exact_static_web::DevSession,
    ios: Option<Box<ios_preview::Worker>>,
    ios_enabled: bool,
    force_ios: bool,
    state: Arc<Publication>,
    warnings: Vec<String>,
    /// The last error reported while the previous site stayed up.
    last_unpublished_error: Option<String>,
    /// The last build that passed, if it was not published.
    unshown: Option<PathBuf>,
    workers: Vec<(Wake, JoinHandle<()>)>,
    /// The port of the preview origin, which stays the same once a page has needed it.
    preview_port: Option<u16>,
    preview_origin: Option<String>,
    /// `EXACT_DEV_PUBLIC_URL` names the page.
    proxied: bool,
}

impl DevServer {
    pub fn bind(
        app: PathBuf,
        requested_port: Option<u16>,
        lan: bool,
        release: bool,
    ) -> Result<Self, String> {
        let mode = std::env::var("EXACT_DEV_EMIT_IOS").ok();
        Self::bind_with_ios(app, requested_port, lan, release, mode.as_deref())
    }

    fn bind_with_ios(
        app: PathBuf,
        requested_port: Option<u16>,
        lan: bool,
        release: bool,
        mode: Option<&str>,
    ) -> Result<Self, String> {
        let address = if lan {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = match requested_port {
            Some(port) => bind_port(address, port)
                .map_err(|e| format!("cannot bind {address}:{port}: {e}"))?,
            None => bind_range(address, 8765, 8864)?,
        };
        let bound = listener
            .local_addr()
            .map_err(|e| format!("read bound address: {e}"))?;
        let override_url = address_variable("EXACT_DEV_PUBLIC_URL")?;
        let public_url = public_url_for(bound.port(), override_url.as_deref())?;
        let proxied = public_url != public_url_for(bound.port(), None)?;
        let preview_url = address_variable("EXACT_DEV_PREVIEW_URL")?;
        let preview_origin = preview_origin_for(&public_url, preview_url.as_deref())?;

        let public = proxied.then_some(public_url.as_str());
        if let Err(why) = origins::check_policy_hosts(public, preview_origin.as_deref()) {
            if exact_static_web::uses_preview_paths(&app) {
                return Err(why);
            }
        }

        let run_id = runs::run_id();
        let web_root = super::dev_cache(&app, "dev-web");
        let run_root = web_root.join(format!("run-{run_id}"));
        fs::create_dir_all(&run_root).map_err(|e| format!("create {}: {e}", run_root.display()))?;
        let ended = runs::ended(&web_root);
        let (kept, policies) = runs::take(&app, &ended, &run_root, release)
            .map(|(site, policies)| (Some(site), policies))
            .unwrap_or_default();
        for run in ended {
            let _ = fs::remove_dir_all(run);
        }

        let state = Arc::new(Publication {
            ios_requested: match mode {
                Some("1") => Some(AtomicBool::new(true)),
                Some("on-demand") => Some(AtomicBool::new(false)),
                _ => None,
            },
            changed: Condvar::new(),
            active: Mutex::new(Arc::new(ActiveState {
                revision: format!("{run_id}-0"),
                ..ActiveState::default()
            })),
        });
        let worker = serve(listener, Arc::clone(&state), None)?;

        let mut server = Self {
            app,
            run_id,
            run_root,
            bound,
            public_url,
            release,
            generation: 0,
            session: exact_static_web::DevSession::with_surfaces(crate::web_surfaces::compile),
            ios: None,
            ios_enabled: false,
            force_ios: false,
            state,
            warnings: Vec::new(),
            last_unpublished_error: None,
            unshown: None,
            workers: vec![worker],
            preview_port: None,
            preview_origin,
            proxied,
        };
        if let Some(site) = kept {
            let previews = server.serve_previews(&site)?;
            let mut active = server.state.active.lock().unwrap();
            let active = Arc::make_mut(&mut active);
            active.previews = previews;
            active.policies = policies;
            active.routes = read_routes(&site);
            active.retained.push(site);
        }
        Ok(server)
    }

    /// Give `site` a second origin if its pages load previews from one.
    fn serve_previews(&mut self, site: &Path) -> Result<Option<PreviewOrigin>, String> {
        if !exact_static_web::needs_dev_origin(site) {
            return Ok(None);
        }
        let port = match self.preview_port {
            Some(port) => port,
            None => {
                let public = self.proxied.then_some(self.public_url.as_str());
                origins::check_policy_hosts(public, self.preview_origin.as_deref())?;
                let address = if self.bound.ip().is_loopback() {
                    Ipv4Addr::LOCALHOST
                } else {
                    Ipv4Addr::UNSPECIFIED
                };
                let next = self.bound.port().saturating_add(1);
                let listener = bind_range(address, next, next.saturating_add(99))
                    .or_else(|_| TcpListener::bind((address, 0)))
                    .map_err(|e| format!("cannot serve previews on {address}: {e}"))?;
                let port = listener
                    .local_addr()
                    .map_err(|e| format!("read bound address: {e}"))?
                    .port();
                let editors: Arc<str> =
                    origins::editor_origins(self.bound, &self.public_url)?.into();
                let worker = serve(
                    listener,
                    Arc::clone(&self.state),
                    Some(Arc::clone(&editors)),
                )?;
                self.workers.push(worker);
                eprintln!("exact dev: serving previews on port {port}");
                eprintln!("exact dev: editor origins: {editors}");
                if self.proxied && self.preview_origin.is_none() {
                    eprintln!("exact dev: to show them through the proxy, set EXACT_DEV_PREVIEW_URL to the public origin of that port");
                }
                *self.preview_port.insert(port)
            }
        };
        Ok(Some(match &self.preview_origin {
            Some(origin) => PreviewOrigin::Public(origin.clone()),
            None => PreviewOrigin::Port(port),
        }))
    }

    pub fn print_lan(&self) -> Result<(), String> {
        if self.preview_port.is_none() {
            for host in origins::lan_hosts()? {
                eprintln!("exact dev: on the LAN, use http://{host}:{}/", self.port());
            }
        }
        Ok(())
    }

    pub fn url(&self) -> &str {
        &self.public_url
    }

    pub fn port(&self) -> u16 {
        self.bound.port()
    }

    /// Whether a site is up, which the last run can have left before the first build ends.
    pub fn serves(&self) -> bool {
        !self.state.active.lock().unwrap().retained.is_empty()
    }

    pub fn rebuilds(&self) -> u64 {
        self.generation
    }

    pub fn initial_build(&mut self) -> BuildOutcome {
        let mut first = self.refresh();
        self.advance_ios(true);
        first.repeated = false;
        first
    }

    /// Build again and reload every open page.
    #[cfg(test)]
    pub fn rebuild(&mut self) -> BuildOutcome {
        self.publish(true, None, || false)
    }

    /// Build again, and reload the open pages only if the site changed. A change to a file that
    /// the site does not use leaves them, and what is typed in them, as they are.
    pub fn refresh(&mut self) -> BuildOutcome {
        self.publish(false, None, || false)
    }

    /// Refresh after a save, or rebuild if a person asked for it. The site stays as it is if a
    /// newer save has replaced this one.
    pub fn refresh_inputs(&mut self, inputs: &mut InputWatch) -> BuildOutcome {
        let only = inputs
            .changed()
            .filter(|paths| paths.len() == 1)
            .and_then(|paths| paths.first().cloned());
        let asked = inputs.changed().is_none();
        self.publish(asked, only.as_deref(), || inputs.superseded())
    }

    fn publish(
        &mut self,
        force: bool,
        changed: Option<&Path>,
        superseded: impl FnOnce() -> bool,
    ) -> BuildOutcome {
        self.ios_enabled = false;
        self.generation += 1;
        let gen = self.generation;
        let started = SystemTime::now();
        let mut revision = format!("{}-{gen}", self.run_id);
        let out = self.run_root.join(format!("gen-{gen}"));
        let policies;
        let mut views;
        let active = Arc::clone(&self.state.active.lock().unwrap());
        let edit = changed
            .filter(|_| {
                !self.release
                    && active.error_html.is_none()
                    && self.last_unpublished_error.is_none()
            })
            .and_then(|path| {
                let old = active.retained.last()?;
                let (tag, paths) = self.session.publish_translation(old, &out, path)?;
                let file = format!("exact-texts/{tag}.json");
                let same =
                    same_file::is_same_file(old.join(&file), out.join(&file)).unwrap_or(false);
                let (translation, summary) = if same {
                    // Keep the previous notification for a page that has yet to take it.
                    revision.clone_from(&active.revision);
                    (active.translation.clone(), "Updated provenance.json".into())
                } else {
                    let change = Some(Box::new((active.revision.clone(), tag)));
                    (change, format!("Updated {file}"))
                };
                Some((paths, translation, summary))
            });
        let (translation, source_paths, passed, keep_page, mut warnings, mut summary) =
            if let Some((paths, translation, summary)) = edit {
                // A page that has shown the new words can still take a view that is saved later.
                policies = active.policies.clone();
                views = active.views.as_ref().map(|views| views.at(&revision));
                let warnings = self.warnings.clone();
                (translation, paths, true, false, warnings, summary)
            } else {
                let (mut envelope, source_paths) =
                    self.session.build_observed(&exact_static_web::Build {
                        app: self.app.clone(),
                        out: out.clone(),
                        development: !self.release,
                        fragment: None,
                    });
                if self.release {
                    // This worker would keep a stored copy of the site at this address after the server stops.
                    let _ = fs::remove_file(out.join("exact-offline.js"));
                }
                let passed = envelope.verdict == Verdict::Pass;
                let keep_page = !passed
                    && (envelope.findings.iter().any(|f| f.budget.is_some())
                        || !envelope.findings.is_empty()
                            && envelope.findings.iter().all(|f| f.id == "web.app-code"));
                if !passed {
                    super::explain_shapes(&self.app, "web", &mut envelope.findings);
                }
                let mut warnings: Vec<_> =
                    envelope.findings.iter().map(exact_diag::render).collect();
                // Wording edits keep the compiler's warnings. Other findings need a fresh build.
                if !warnings.is_empty() {
                    self.session.forget_translation();
                }
                let compiler = envelope.result["layout_warnings"].as_array();
                let compiler = compiler.into_iter().flatten().filter_map(|w| w.as_str());
                warnings.extend(compiler.map(|warning| format!("warning: {warning}")));
                policies = runs::document_policies(&out, &envelope.result);
                views = passed
                    .then(|| Views::read(&envelope.result, &revision))
                    .flatten();
                (
                    None,
                    source_paths,
                    passed,
                    keep_page,
                    warnings,
                    envelope.text,
                )
            };
        // A translation is written in a few milliseconds and reloads no page, so it never waits.
        if translation.is_none() && superseded() {
            // The next translation edit would start from this build instead of the published one.
            self.session.forget_translation();
            if passed {
                self.keep_unshown(Some(out));
            } else {
                let _ = fs::remove_dir_all(&out);
            }
            return BuildOutcome {
                source_paths,
                passed,
                revision: active.revision.clone(),
                summary,
                warnings,
                repeated: true,
                superseded: true,
            };
        }
        let mut next = ActiveState {
            policies: policies.clone(),
            translation,
            retained: active.retained.clone(),
            ios_revisions: active.ios_revisions.clone(),
            ..ActiveState::default()
        };
        let same = if passed {
            let shown = active.retained.last();
            !force
                && active.error_html.is_none()
                && active.policies == next.policies
                && shown.is_some_and(|shown| same_tree(shown, &out).unwrap_or(false))
        } else {
            let _ = fs::remove_dir_all(&out);
            if !warnings.is_empty() {
                summary = warnings.join("\n\n");
                warnings.clear();
            }
            next.error_html = Some(render_error_page(&summary));
            !force && next.error_html == active.error_html
        };
        // Keep the current site on a compiler budget or app code refusal (LLP 1199 D4)
        // or when we cannot replace the placeholder origin in the new pages.
        let mut keep_site = keep_page && !active.retained.is_empty() && active.error_html.is_none();
        let publish_web = !same;
        if !publish_web {
            next.previews.clone_from(&active.previews);
            // The site of the last run came without its views.
            let known = active.views.clone();
            next.views = known.or_else(|| Some(views.as_ref()?.at(&active.revision)));
        } else if passed {
            match self.serve_previews(&out) {
                Ok(previews) => next.previews = previews,
                Err(why) => {
                    self.session.forget_translation();
                    self.keep_unshown(Some(out.clone()));
                    summary = why;
                    warnings.clear();
                    keep_site = true;
                }
            }
        }
        if keep_site {
            let repeated =
                !force && self.last_unpublished_error.as_deref() == Some(summary.as_str());
            self.last_unpublished_error = Some(summary.clone());
            return BuildOutcome {
                source_paths,
                passed: false,
                revision: active.revision.clone(),
                summary,
                warnings,
                repeated,
                superseded: false,
            };
        }
        self.last_unpublished_error = None;
        let repeated = !publish_web && warnings == self.warnings;
        self.warnings.clone_from(&warnings);
        // A refused build leaves the assets of the last good one in use.
        if passed {
            self.keep_unshown((!publish_web).then(|| out.clone()));
        }
        if !publish_web {
            revision.clone_from(&active.revision);
        }
        let mut shown = active.retained.last().cloned();
        let learned = active.views.is_none() && next.views.is_some();
        if publish_web || learned {
            next.revision.clone_from(&revision);
            if !publish_web {
                next.routes.clone_from(&active.routes);
            } else if passed {
                next.routes = read_routes(&out);
                let shown = active.retained.last().filter(|_| !force);
                if let (Some(shown), Some(before), Some(views)) = (shown, &active.views, &mut views)
                {
                    views.follow(before, shown, &out);
                }
                next.views = views;
                next.retained.push(out);
            }
            let expired = (next.retained.len() > 2).then(|| next.retained.remove(0));
            shown = next.retained.last().cloned();
            *self.state.active.lock().unwrap() = Arc::new(next);
            self.state.changed.notify_all();
            if let Some(dir) = expired {
                let _ = fs::remove_dir_all(dir);
            }
        }
        self.ios_enabled = passed;
        self.force_ios = force;
        if let Some(site) = shown.filter(|_| passed) {
            runs::keep(
                &self.app,
                &self.run_root,
                &site,
                self.release,
                &source_paths,
                started,
                policies,
            );
        }
        BuildOutcome {
            source_paths,
            passed,
            revision,
            summary,
            warnings,
            repeated,
            superseded: false,
        }
    }

    /// The assets of the next build are links to the last one, so that stays until then.
    fn keep_unshown(&mut self, out: Option<PathBuf>) {
        let old = std::mem::replace(&mut self.unshown, out);
        let _ = old.map(fs::remove_dir_all);
    }

    pub fn shutdown(&mut self) {
        self.stop_ios();
        for (wake, worker) in self.workers.drain(..) {
            // Closing the write end wakes poll.
            drop(wake);
            let _ = worker.join();
        }
    }
}

impl Drop for DevServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn bind_port(address: Ipv4Addr, port: u16) -> io::Result<TcpListener> {
    // On macOS a wildcard bind can succeed while another listener receives
    // the requests for localhost on that port.
    if address.is_unspecified() && port != 0 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    }
    TcpListener::bind((address, port))
}

fn bind_range(address: Ipv4Addr, from: u16, to: u16) -> Result<TcpListener, String> {
    let mut last = None;
    for port in from..=to {
        match bind_port(address, port) {
            Ok(listener) => return Ok(listener),
            Err(err) => last = Some(err),
        }
    }
    Err(format!(
        "no free port on {address} in {from}..={to}: {}",
        last.map_or_else(|| "unavailable".into(), |e| e.to_string())
    ))
}

/// Whether two folders hold the same files with the same bytes.
pub(super) fn same_tree(a: &Path, b: &Path) -> io::Result<bool> {
    if !a.is_dir() || !b.is_dir() {
        // Unchanged assets are hard links to the previous build.
        return Ok(same_file::is_same_file(a, b)? || fs::read(a)? == fs::read(b)?);
    }
    let names = |dir| -> io::Result<BTreeSet<_>> {
        let entries = fs::read_dir(dir)?;
        entries.map(|entry| Ok(entry?.file_name())).collect()
    };
    let entries = names(a)?;
    let mut same = entries == names(b)?;
    for name in entries {
        same = same && same_tree(&a.join(&name), &b.join(&name))?;
    }
    Ok(same)
}

fn read_routes(dir: &Path) -> Vec<RouteRow> {
    let Ok(text) = fs::read_to_string(dir.join("routes.json")) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|item| serde_json::from_value::<RouteRow>(item).ok())
            .filter(|row| row.document.is_some() || row.redirect.is_some())
            .collect(),
        serde_json::Value::Object(map) => map
            .into_iter()
            .filter_map(|(pattern, doc)| {
                Some(RouteRow {
                    pattern,
                    document: Some(doc.as_str()?.to_string()),
                    param_map: String::new(),
                    status: None,
                    redirect: None,
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

struct ConnectionGuard(Arc<AtomicUsize>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_slot(active: &Arc<AtomicUsize>) -> Option<ConnectionGuard> {
    active
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < MAX_CONNECTIONS).then_some(n + 1)
        })
        .ok()?;
    Some(ConnectionGuard(Arc::clone(active)))
}

fn serve(
    listener: TcpListener,
    state: Arc<Publication>,
    editors: Option<Arc<str>>,
) -> Result<(Wake, JoinHandle<()>), String> {
    let bound = listener
        .local_addr()
        .map_err(|e| format!("read bound address: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("configure listener: {e}"))?;
    let (stop, wake) = shutdown_pair().map_err(|e| format!("create shutdown pair: {e}"))?;
    let worker = thread::spawn(move || serve_loop(listener, bound, state, editors, stop));
    Ok((wake, worker))
}

fn serve_loop(
    listener: TcpListener,
    bound: SocketAddr,
    state: Arc<Publication>,
    editors: Option<Arc<str>>,
    stop: Stop,
) {
    let active = Arc::new(AtomicUsize::new(0));
    let mut fds = [
        PollFd::new(&listener, PollFlags::IN),
        PollFd::new(&stop, PollFlags::IN),
    ];
    while rustix::io::retry_on_intr(|| poll(&mut fds, None)).is_ok() {
        if !fds[1].revents().is_empty() {
            break;
        }
        // A browser would show a refusal as the page, so it waits in the listener's queue.
        // An idle connection gives up its place within seconds.
        let Some(guard) = try_acquire_slot(&active) else {
            thread::sleep(Duration::from_millis(5));
            continue;
        };
        match listener.accept() {
            Ok((stream, peer)) => {
                if !accepts_peer(bound, peer.ip()) {
                    continue;
                }
                let _ = stream.set_nonblocking(false);
                let state = Arc::clone(&state);
                let editors = editors.clone();
                let _ = thread::Builder::new().spawn(move || {
                    let _guard = guard;
                    handle_connection(stream, bound, &state, editors.as_deref());
                });
            }
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn lan_ip(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if ip.is_private() || ip.is_link_local())
}

fn accepts_peer(bound: SocketAddr, peer: IpAddr) -> bool {
    bound.ip().is_loopback() || peer.is_loopback() || lan_ip(peer)
}

fn without_port(authority: &str, port: u16) -> Option<&str> {
    authority
        .strip_suffix(&format!(":{port}"))
        .or_else(|| (port == 80).then_some(authority))
}

// Keep the loopback aliases interchangeable. A LAN origin must name the same IP as Host.
fn dev_host(bound: SocketAddr, authority: &str) -> Option<IpAddr> {
    let host = without_port(authority, bound.port())?;
    if host.eq_ignore_ascii_case("localhost") || matches!(host, "127.0.0.1" | "[::1]") {
        return Some(Ipv4Addr::LOCALHOST.into());
    }
    let ip = host.parse().ok()?;
    (bound.ip().is_unspecified() && lan_ip(ip)).then_some(ip)
}

fn origin_host(bound: SocketAddr, origin: &str) -> Option<IpAddr> {
    let (scheme, authority) = origin.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    dev_host(bound, authority)
}

fn is_header_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn strip_http_crlf(line: &str) -> Result<&str, (u16, &'static str)> {
    let Some(without_lf) = line.strip_suffix('\n') else {
        return Err((400, "truncated HTTP header line"));
    };
    let trimmed = without_lf.strip_suffix('\r').unwrap_or(without_lf);
    if trimmed.contains('\r') {
        return Err((400, "bare CR in HTTP header line"));
    }
    Ok(trimmed)
}

fn read_bounded_line(
    reader: &mut BufReader<&TcpStream>,
    max_bytes: usize,
    deadline: Instant,
) -> Result<String, (u16, &'static str)> {
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1);
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err((408, "request timed out"));
        };
        if remaining.is_zero() {
            return Err((408, "request timed out"));
        }
        let _ = reader.get_ref().set_read_timeout(Some(remaining));
        let avail = match reader.fill_buf() {
            Ok([]) => return Err((400, "truncated HTTP header")),
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                return Err((408, "request timed out"));
            }
            Err(_) => return Err((400, "read error")),
        };
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > max_bytes {
                reader.consume(take);
                return Err((431, "request header too large"));
            }
            buf.extend_from_slice(&avail[..take]);
            reader.consume(take);
            return String::from_utf8(buf).map_err(|_| (400, "request header must be UTF-8"));
        }
        let take = avail.len().min(limit.saturating_sub(buf.len()));
        buf.extend_from_slice(&avail[..take]);
        reader.consume(take);
        if buf.len() > max_bytes {
            return Err((431, "request header too large"));
        }
    }
}

struct Request {
    /// The address in the browser, without its port.
    host: String,
    target: String,
    head: bool,
    range: Option<String>,
}

fn parse_request(
    stream: &TcpStream,
    bound: SocketAddr,
    previews: bool,
    deadline: Instant,
) -> Result<Request, (u16, &'static str)> {
    let mut reader = BufReader::new(stream);
    let line = read_bounded_line(&mut reader, MAX_HEADER_LINE, deadline)?;
    let mut total_headers = line.len();
    let req_line = strip_http_crlf(&line)?;
    if req_line.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err((400, "control character in request line"));
    }
    let mut parts = req_line.split(' ');
    let Some(method) = parts.next().filter(|m| !m.is_empty()) else {
        return Err((400, "missing HTTP method"));
    };
    let Some(target) = parts.next().filter(|t| !t.is_empty()) else {
        return Err((400, "missing HTTP request target"));
    };
    let Some(version) = parts
        .next()
        .filter(|v| matches!(*v, "HTTP/1.0" | "HTTP/1.1"))
    else {
        return Err((400, "unsupported HTTP version"));
    };
    if parts.next().is_some() || version.is_empty() {
        return Err((400, "malformed HTTP request line"));
    }

    let mut host: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut fetch_site: Option<String> = None;
    let mut framed = false;
    let mut range = None;
    let mut allow_range = method == "GET";
    let mut headers = 0usize;
    loop {
        let remaining = MAX_HEADER_BYTES.saturating_sub(total_headers);
        let header = read_bounded_line(&mut reader, remaining.min(MAX_HEADER_LINE), deadline)?;
        total_headers += header.len();
        let trimmed = strip_http_crlf(&header)?;
        if trimmed.is_empty() {
            break;
        }
        headers += 1;
        if headers > MAX_HEADERS {
            return Err((431, "too many headers"));
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            return Err((400, "malformed header"));
        };
        if k.is_empty() || !k.bytes().all(is_header_token) {
            return Err((400, "malformed header name"));
        }
        if v.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) {
            return Err((400, "control character in header value"));
        }
        let val = v.trim_matches([' ', '\t']);
        if k.eq_ignore_ascii_case("host") {
            if host.is_some() {
                return Err((400, "duplicate Host header"));
            }
            host = Some(val.to_string());
        } else if k.eq_ignore_ascii_case("origin") {
            if origin.is_some() {
                return Err((403, "duplicate Origin header"));
            }
            origin = Some(val.to_string());
        } else if k.eq_ignore_ascii_case("sec-fetch-site") {
            if fetch_site.is_some() {
                return Err((403, "duplicate Sec-Fetch-Site header"));
            }
            fetch_site = Some(val.to_string());
        } else if k.eq_ignore_ascii_case("sec-fetch-dest") {
            framed = val.eq_ignore_ascii_case("iframe");
        } else if k.eq_ignore_ascii_case("range") {
            allow_range &= range.is_none();
            range = Some(val.to_owned());
        } else if k.eq_ignore_ascii_case("if-range") {
            // Development responses carry no validators.
            allow_range = false;
        }
    }

    let Some(host) = host else {
        return Err((400, "missing Host header"));
    };
    let Some(ip) = dev_host(bound, &host) else {
        return Err((403, "Host must name this dev server"));
    };
    if origin.is_some_and(|value| origin_host(bound, &value) != Some(ip)) {
        return Err((403, "Origin must match this dev server"));
    }
    if let Some(site_val) = fetch_site.as_deref() {
        // The page that frames a preview is on another port of the same host.
        let ok = site_val.eq_ignore_ascii_case("same-origin")
            || site_val.eq_ignore_ascii_case("none")
            || previews && framed && site_val.eq_ignore_ascii_case("same-site");
        if !ok {
            return Err((403, "cross-site dev server request refused"));
        }
    }
    if !matches!(method, "GET" | "HEAD") {
        return Err((405, reason_phrase(405)));
    }
    Ok(Request {
        host: without_port(&host, bound.port())
            .unwrap_or(&host)
            .to_owned(),
        target: target.to_owned(),
        head: method == "HEAD",
        range: range.filter(|_| allow_range),
    })
}

fn handle_connection(
    mut stream: TcpStream,
    bound: SocketAddr,
    state: &Publication,
    editors: Option<&str>,
) {
    let previews = editors.is_some();
    let deadline = Instant::now() + IO_TIMEOUT;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let request = match parse_request(&stream, bound, previews, deadline) {
        Ok(parsed) => parsed,
        Err((status, msg)) => return write_text(&mut stream, status, msg, false),
    };
    let head = request.head;
    let raw_target = request.target.as_str();
    let (path, previous) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let hidden = previous.ends_with("&hidden");
    let previous = previous.strip_suffix("&hidden").unwrap_or(previous);
    let updates = previous.strip_suffix("&texts");
    let previous = updates.unwrap_or(previous);
    let ios = path == "/__exact_dev/ios/version";
    if ios && !head && !previews {
        if let Some(requested) = &state.ios_requested {
            requested.store(true, Ordering::Relaxed);
        }
    }
    let version = ios || path == "/__exact_dev/version";
    let state = {
        let mut active = state.active.lock().unwrap();
        if version && !head && !hidden {
            (active, _) = state
                .changed
                .wait_timeout_while(active, Duration::from_millis(400), |s| {
                    s.version(ios) == previous
                })
                .unwrap();
        }
        active.clone()
    };
    if version {
        if !ios && updates.is_some() {
            if let Some(edit) = &state.translation {
                if edit.0 == previous {
                    return write_text(
                        &mut stream,
                        200,
                        &format!("{} {}", state.revision, edit.1),
                        head,
                    );
                }
            }
        }
        return write_text(&mut stream, 200, state.version(ios), head);
    }
    if path == "/__exact_dev/views" {
        return match state.views.as_ref().and_then(|v| v.answer(previous)) {
            Some(answer) => write_text(&mut stream, 200, &answer, head),
            None => write_text(&mut stream, 404, "Not Found", head),
        };
    }
    let mut resolved = resolve_request(&state, raw_target);
    let mut policy = match &mut resolved {
        Resolved::File(_, HTML, _, _, policy) => policy.take(),
        _ => None,
    };
    if let Some(origin) = &state.previews {
        resolved = resolved.with_previews(&origin.at(&request.host));
        if let (Some(editors), Some(policy)) = (editors, &mut policy) {
            *policy = exact_static_web::preview_policy(policy, editors);
        }
    }
    let page = (state.revision.as_str(), policy.as_deref());
    let _ = match resolved {
        Resolved::Redirect { status, location } => {
            if location.bytes().any(|b| b < 0x20 || b == 0x7f) {
                return write_text(&mut stream, 500, "Invalid redirect location", head);
            }
            let extra = format!("Location: {location}\r\n");
            write_headers(&mut stream, status, TEXT, 0, &extra)
        }
        Resolved::File(status, kind, file, size, _) => {
            request.send(&mut stream, page, status, kind, file, size)
        }
        Resolved::Inline(status, kind, bytes) => {
            let size = bytes.len() as u64;
            request.send(&mut stream, page, status, kind, Cursor::new(bytes), size)
        }
    };
}

enum Resolved {
    Redirect { status: u16, location: String },
    File(u16, &'static str, fs::File, u64, Option<String>),
    Inline(u16, &'static str, Vec<u8>),
}

impl Resolved {
    fn with_previews(self, origin: &str) -> Self {
        let Self::File(status, HTML, mut file, _, _) = self else {
            return self;
        };
        let mut page = String::new();
        match file.read_to_string(&mut page) {
            Ok(_) => {
                let page = page.replace(exact_static_web::DEV_ORIGIN, origin);
                Self::Inline(status, HTML, page.into_bytes())
            }
            Err(error) => Self::Inline(500, TEXT, error.to_string().into_bytes()),
        }
    }
}

#[path = "ios_preview.rs"]
mod ios_preview;
#[cfg(test)]
use ios_preview::compile_ios_revision;

fn resolve_ios_revision(revisions: &[Arc<IosRevision>], raw_path: &str) -> Option<Resolved> {
    let rest = raw_path.strip_prefix("/__exact_dev/ios/")?;
    let (rev_id, artifact) = rest.split_once('/')?;
    let rev = revisions.iter().rev().find(|r| r.revision == rev_id)?;
    match artifact {
        "manifest.json" => {
            let ibc = rev
                .ibc
                .as_ref()
                .map(|_| format!("/__exact_dev/ios/{rev_id}/ios.ibc"));
            let body = serde_json::json!({
                "revision": rev.revision,
                "plan": format!("/__exact_dev/ios/{rev_id}/ios.plan"),
                "sites": format!("/__exact_dev/ios/{rev_id}/ios.sites"),
                "ibc": ibc,
            })
            .to_string()
            .into_bytes();
            Some(Resolved::Inline(
                200,
                "application/json; charset=utf-8",
                body,
            ))
        }
        "ios.plan" => Some(Resolved::Inline(
            200,
            "application/octet-stream",
            rev.plan.clone(),
        )),
        "ios.sites" => Some(Resolved::Inline(
            200,
            "application/octet-stream",
            rev.sites.clone(),
        )),
        "ios.ibc" => rev
            .ibc
            .as_ref()
            .map(|bytes| Resolved::Inline(200, "application/octet-stream", bytes.clone())),
        _ => None,
    }
}

fn resolve_request(state: &ActiveState, raw_target: &str) -> Resolved {
    let raw_path = raw_target.split('?').next().unwrap_or("/");
    if raw_path.starts_with("/__exact_dev/ios/") {
        return resolve_ios_revision(&state.ios_revisions, raw_path)
            .unwrap_or_else(|| Resolved::Inline(404, TEXT, b"Not Found".to_vec()));
    }
    // A document can reach its development scripts after a rebuild. Only immutable
    // scripts named by their own digest can come from a previous publication.
    let retained_script = |dirs: &[PathBuf]| {
        let hash = raw_path.strip_prefix("/regions/")?.strip_suffix(".js")?;
        if hash.len() != 43
            || !hash
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        dirs.iter().rev().find_map(|dir| {
            let (file, size) = open_confined_file(dir, &raw_path[1..])?;
            // Only a retained script needs a verified snapshot before sending.
            if size > MAX_RETAINED_SCRIPT_BYTES {
                return None;
            }
            let mut body = Vec::new();
            file.take(size).read_to_end(&mut body).ok()?;
            (exact_static_web::chunk_api::digest(&body) == hash)
                .then_some(Resolved::Inline(200, JAVASCRIPT, body))
        })
    };
    if let Some(html) = &state.error_html {
        return retained_script(&state.retained)
            .unwrap_or_else(|| Resolved::Inline(500, HTML, html.as_bytes().to_vec()));
    }
    let Some((dir, previous)) = state.retained.split_last() else {
        return Resolved::Inline(503, TEXT, b"Building...".to_vec());
    };
    let routes = &state.routes;
    let file = |name: &str, status| {
        let (file, size) = open_confined_file(dir, name)?;
        let kind = content_type_for(Path::new(name));
        let policy = state
            .policies
            .as_ref()
            .and_then(|rows| rows.get(name))
            .cloned();
        Some(Resolved::File(status, kind, file, size, policy))
    };
    let serve = |row: &RouteRow| match &row.redirect {
        Some(target) => Some(Resolved::Redirect {
            status: row.status.unwrap_or(308),
            location: row.location(raw_target, target)?,
        }),
        None => file(row.document.as_deref()?, row.status.unwrap_or(200)),
    };
    let exact = routes.iter().find(|r| r.pattern == raw_path);
    if let Some(response) = exact.and_then(serve) {
        return response;
    }

    let path = exact_location::decode_url(raw_path.trim_start_matches('/'), false);
    let rel = if path.is_empty() { "index.html" } else { &path };
    let ext = Path::new(rel).extension().unwrap_or_default();
    let html = ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm");
    let direct = || file(rel, 200).or_else(|| retained_script(previous));
    let pattern = || match_pattern(routes, raw_path).and_then(serve);
    // As in static publication, an escaped slash belongs to the parameter.
    if html || raw_path.contains("%2F") || raw_path.contains("%2f") {
        pattern().or_else(direct)
    } else {
        direct().or_else(pattern)
    }
    .or_else(|| file(&format!("{}/index.html", rel.trim_end_matches('/')), 200))
    .or_else(|| file("404.html", 404))
    .unwrap_or_else(|| {
        let page = b"<!doctype html><html><body><h1>404 Not Found</h1></body></html>";
        Resolved::Inline(404, HTML, page.to_vec())
    })
}

impl RouteRow {
    fn location(&self, raw: &str, target: &str) -> Option<String> {
        // Escaped literal aliases name a document and already have a final URL.
        if self.document.is_some() {
            return Some(target.to_owned());
        }
        let map: Vec<_> = self
            .param_map
            .split(',')
            .filter_map(|p| p.split_once('='))
            .collect();
        let rule = exact_location::Redirect {
            from_pattern: &self.pattern,
            to_route: target,
            param_map: &map,
            status: self.status.unwrap_or(308),
        };
        let (url, status) =
            exact_location::RedirectTable::rewrite(&[rule], raw, |_| Ok(target)).ok()?;
        status.map(|_| url)
    }
}

fn match_pattern<'a>(routes: &'a [RouteRow], path: &str) -> Option<&'a RouteRow> {
    fn parts(path: &str) -> impl Iterator<Item = &str> {
        path.split('/').filter(|s| !s.is_empty())
    }
    routes.iter().find(|row| {
        let mut request = parts(path);
        row.pattern.contains(':')
            && parts(&row.pattern)
                .all(|p| request.next().is_some_and(|r| p.starts_with(':') || p == r))
            && request.next().is_none()
    })
}

fn open_confined_file(base: &Path, relative: &str) -> Option<(fs::File, u64)> {
    if relative.contains(['\\', '\0']) {
        return None;
    }
    let canon_base = fs::canonicalize(base).ok()?;
    let mut path = canon_base.clone();
    let mut has_segment = false;
    for comp in Path::new(relative).components() {
        match comp {
            Component::Normal(part) => {
                path.push(part);
                let meta = fs::symlink_metadata(&path).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                has_segment = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if !has_segment {
        return None;
    }
    let canon_target = fs::canonicalize(&path).ok()?;
    if !canon_target.starts_with(&canon_base) {
        return None;
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86")))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0o0400000); // O_NOFOLLOW on x86/x86_64 Linux
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0o0100000); // O_NOFOLLOW on aarch64 Linux
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0x0100); // O_NOFOLLOW on macOS
    }
    let file = opts.open(&path).ok()?;
    let meta = file.metadata().ok()?;
    meta.is_file().then_some((file, meta.len()))
}

fn reload_script(revision: &str) -> String {
    // A rebuild can finish between serving the page and its first poll.
    // A page that has not asked for a changed view takes the view's new address and stays.
    format!(
        "<script>(()=>{{let url='/__exact_dev/version?{revision}';\
         const views=async()=>{{const page=document.body.exactViews;\
         const r=page&&await fetch(url.replace('version','views'),{{cache:'no-store'}});\
         const next=r?.ok&&await r.json();\
         if(!next||Object.keys(next.paths).some(n=>n in page.loads&&next.paths[n]!==page.paths[n]))return;\
         page.take(next.paths);return next.revision}};\
         (async function watch(){{try{{\
         const hidden=document.hidden;\
         const r=await fetch(url+'&texts'+(hidden?'&hidden':''),{{cache:'no-store'}});\
         if(r.ok){{let [next,tag]=(await r.text()).split(' ');\
         if(!url.endsWith('?'+next)){{\
         if(tag?dispatchEvent(new CustomEvent('exact-texts',{{detail:tag,cancelable:true}})):!(next=await views()))return location.reload();\
         url='/__exact_dev/version?'+next}}}}\
         if(r.ok && !hidden) return void watch()\
         }}catch{{}}setTimeout(watch,400)}})()}})()</script>"
    )
}

fn render_error_page(diagnostics: &str) -> String {
    let escaped = diagnostics
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Build failed</title>\
         <style>body{{font-family:ui-monospace,monospace;padding:24px;background:#161618;color:#f5f5f7}}\
         h1{{color:#ff6961;font-size:18px}}pre{{white-space:pre-wrap;line-height:1.45}}</style></head>\
         <body><h1>Exact dev: build failed</h1><pre>{escaped}</pre></body></html>"
    )
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => HTML,
        Some("js" | "mjs") => JAVASCRIPT,
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("wasm") => "application/wasm",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        _ => "application/octet-stream",
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        416 => "Range Not Satisfiable",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

const TEXT: &str = "text/plain; charset=utf-8";
const HTML: &str = "text/html; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";

fn write_text(stream: &mut TcpStream, status: u16, body: &str, head: bool) {
    if write_headers(stream, status, TEXT, body.len() as u64, "").is_ok() && !head {
        let _ = stream.write_all(body.as_bytes());
    }
}

fn write_headers(
    stream: &mut TcpStream,
    status: u16,
    kind: &str,
    len: u64,
    extra: &str,
) -> io::Result<()> {
    let reason = reason_phrase(status);
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n"
    );
    stream.write_all(header.as_bytes())
}

// Ignore malformed and multipart ranges. An empty span is unsatisfiable.
fn byte_range(value: &str, size: u64) -> Option<std::ops::Range<u64>> {
    let (unit, bounds) = value.split_once('=')?;
    let (first, last) = bounds.split_once('-')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    // A decimal beyond u64 is past the end of any file.
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<u64>().unwrap_or(u64::MAX))
    };
    Some(match (first, last) {
        ("", "") => return None,
        ("", suffix) => size.saturating_sub(number(suffix)?)..size,
        (start, "") => number(start)?..size,
        (start, end) => number(start)?..size.min(number(end)?.saturating_add(1)),
    })
}

impl Request {
    fn send(
        &self,
        stream: &mut TcpStream,
        (revision, policy): (&str, Option<&str>),
        status: u16,
        kind: &str,
        mut body: impl Read + Seek,
        size: u64,
    ) -> io::Result<()> {
        if kind == HTML {
            let script = reload_script(revision);
            let mut headers = String::new();
            if let Some(policy) = policy {
                let body = script
                    .strip_prefix("<script>")
                    .unwrap()
                    .strip_suffix("</script>")
                    .unwrap();
                let hash = exact_static_web::chunk_api::inline_digest(body.as_bytes());
                let policy =
                    policy.replacen("script-src ", &format!("script-src 'sha256-{hash}' "), 1);
                if policy.contains(['\r', '\n']) {
                    return Err(io::Error::other("Invalid document policy"));
                }
                headers = format!("Content-Security-Policy: {policy}\r\n");
            }
            write_headers(stream, status, kind, size + script.len() as u64, &headers)?;
            if !self.head {
                inject_reload(stream, body, size, &script)?;
            }
            return Ok(());
        }
        let range = self
            .range
            .as_deref()
            .filter(|_| status == 200)
            .and_then(|v| byte_range(v, size));
        let accept = if status == 200 {
            "Accept-Ranges: bytes\r\n"
        } else {
            ""
        };
        let len = if let Some(span) = range {
            if span.is_empty() {
                let headers = format!("{accept}Content-Range: bytes */{size}\r\n");
                return write_headers(stream, 416, kind, 0, &headers);
            }
            let len = span.end - span.start;
            let headers = format!(
                "{accept}Content-Range: bytes {}-{}/{size}\r\n",
                span.start,
                span.end - 1
            );
            body.seek(SeekFrom::Start(span.start))?;
            write_headers(stream, 206, kind, len, &headers)?;
            len
        } else {
            write_headers(stream, status, kind, size, accept)?;
            size
        };
        if !self.head {
            io::copy(&mut body.take(len), stream)?;
        }
        Ok(())
    }
}

fn inject_reload(
    stream: &mut TcpStream,
    mut body: impl Read,
    size: u64,
    script: &str,
) -> io::Result<()> {
    // Generated pages end in </body></html>. Only the final buffer needs editing.
    let mut tail = [0; 8192];
    let prefix = size.saturating_sub(tail.len() as u64);
    io::copy(&mut body.by_ref().take(prefix), stream)?;
    let tail = &mut tail[..(size - prefix) as usize];
    body.read_exact(tail)?;
    let tag = b"</body>";
    let at = tail
        .windows(tag.len())
        .rposition(|w| w == tag)
        .unwrap_or(tail.len());
    stream.write_all(&tail[..at])?;
    stream.write_all(script.as_bytes())?;
    stream.write_all(&tail[at..])
}

#[path = "origins.rs"]
mod origins;
use origins::{address_variable, preview_origin_for, public_url_for};

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
