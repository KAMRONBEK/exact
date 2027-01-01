//! `exact dev`: local web development server with live reload and interactive
//! platform shortcuts, including human iOS Simulator targets (LLP 1199).

mod android;
#[cfg(test)]
mod interactive_tests;
mod ios;
mod macos;
mod phone;
mod preview;
mod runs;
pub(crate) mod server;
mod sharing;
mod simulators;
mod terminal;
mod views;
pub(super) mod watch;

use exact_apple_tool::build::app_code;
use exact_apple_tool::{
    build::resident::{InteractiveHost, Publication, Resident},
    interactive::{self, HumanSimulator},
};
use exact_diag::{ids, Diagnostic};
use exact_macos::build::{self, BuildError};
use exact_op::{Next, Outcome, Request, Verdict};
use serde_json::{json, Value};
#[cfg(test)]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use macos::MacosRunner;
use runs::{pid_alive, prune as prune_stale_runs, run_id};
use server::DevServer;
use sharing::Sharing;
use simulators::{resolve_simulator, simulator_json, simulator_label};
use terminal::TerminalGuard;
use watch::{poll_interval, Input, InputWatch, SourceTarget};

const DEV_SESSION: &str = "dev-interactive";

pub fn run(request: &Request) -> Outcome {
    run_with(request, |wait, delay| (wait(delay), Instant::now()))
}

fn run_with(
    request: &Request,
    mut tick: impl FnMut(&dyn Fn(Duration) -> Input, Duration) -> (Input, Instant),
) -> Outcome {
    let app = request.cwd.clone();
    if !app.join("app.contract").is_file() {
        return Outcome::refused(vec![Diagnostic::new(
            ids::DEV_NO_APP,
            "no `app.contract` in the current directory",
        )
        .lost("The development launcher did not start.")
        .expected("a directory containing `app.contract`")
        .fix(super::help::step("dev", "See `exact dev` usage"))]);
    }

    if let Err(why) = phone::check(request) {
        return Outcome::refused(vec![refused(why.to_string(), None)]);
    }
    let host = request.host;
    let (ios_share, mac_share) = match Sharing::pair(request) {
        Ok(sharing) => sharing,
        Err(why) => return Outcome::refused(vec![refused(why, None)]),
    };
    let preview = request.string("preview");
    if preview.is_some() && !matches!(host, Some("ios" | "macos")) {
        return Outcome::refused(vec![refused(
            "To open a named preview, use exact dev macos --preview <name> or exact dev ios --preview <name>.",
            None,
        )]);
    }
    let release = request.flag("release");
    if release && !matches!(host, None | Some("web")) {
        return Outcome::refused(vec![refused(
            "Use --release with exact dev web. It serves the web pages of a release build.",
            None,
        )]);
    }
    let data_dir = match request.string("data-dir") {
        None => None,
        Some(_) if host != Some("macos") || request.flag("once") => {
            return Outcome::refused(vec![refused(
                "Use --data-dir with exact dev macos without --once so the app opens.",
                None,
            )]);
        }
        Some("") => return Outcome::refused(vec![refused("Give --data-dir a folder.", None)]),
        Some(path) => match checked_directory(&app.join(path)) {
            Ok(folder) => Some(folder),
            Err(reason) => return Outcome::refused(vec![refused(reason, None)]),
        },
    };
    if host == Some("linux") {
        return super::linux::dev(request);
    }
    if host == Some("windows") {
        return super::windows::dev(request);
    }
    let pick = request.flag("pick");
    let once = request.flag("once");
    let port = request.integer("port").map(|p| p as u16);
    let lan = request.flag("lan");
    let sim_arg = request.string("sim");
    let can_tty = !request.flag("no-interactive")
        && !once
        && !request.flag("json")
        && terminal::interactive_tty();

    if pick && (!can_tty || matches!(host, Some("web" | "macos" | "android"))) {
        let reason = match host {
            Some("web") => "`--pick` selects an iOS Simulator and cannot be combined with host `web`",
            Some("macos") => {
                "`--pick` selects an iOS Simulator and cannot be combined with host `macos`"
            }
            Some("android") => {
                "`--pick` selects an iOS Simulator and cannot be combined with host `android`"
            }
            _ => "`--pick` requires an interactive terminal (cannot be used with `--once`, `--json`, `--no-interactive`, or non-TTY stdio)",
        };
        return Outcome::refused(vec![refused(reason, Some("--sim <udid|name>"))]);
    }

    if once {
        return run_once(request);
    }

    let mut ios = IosRunner::new(app.clone());

    let mut phone = None;
    let mut ios_host = None;
    if host == Some("ios") && !request.flag("phone") {
        ios.preview = preview.map(str::to_owned);
        match ios.choose(sim_arg, pick, can_tty.then_some(&mut None)) {
            Ok(chosen) => ios_host = chosen,
            Err(err) => return Outcome::refused(ios_refusals(request, err)),
        }
    }

    let start_web = |inputs: &mut InputWatch, open: bool| -> Result<DevServer, String> {
        let mut server = DevServer::bind(app.clone(), port, lan, release)?;
        // The site of the last run is up while the first build confirms it.
        let warm = server.serves();
        if warm {
            eprintln!("exact dev: serving {} from the last run", server.url());
            if open {
                open_browser(server.url());
            }
        }
        let first = server.initial_build();
        if !warm {
            eprintln!("exact dev: serving {}", server.url());
        }
        if lan {
            eprintln!(
                "exact dev: on the LAN, use http://<this computer's IPv4 address>:{}/",
                server.port()
            );
        }
        report_build(inputs, first);
        if open && !warm {
            open_browser(server.url());
        }
        Ok(server)
    };

    // A save during startup must still be visible to the first poll.
    let mut inputs = InputWatch::excluding(&app, data_dir.as_deref());
    inputs.opens(host);
    // These start no web server unless the person presses `w` (`LLP 1258.002` D1).
    let native = matches!(host, Some("ios" | "macos" | "android"));
    let mut last_poll = Instant::now();
    let mut interval = poll_interval(false, native, Duration::ZERO);

    let mut server: Option<DevServer> = if native {
        None
    } else {
        match start_web(&mut inputs, host == Some("web")) {
            Ok(server) => Some(server),
            Err(err) => return Outcome::refused(vec![refused(err, None)]),
        }
    };

    let mut term = if can_tty {
        match TerminalGuard::enter() {
            Ok(guard) if guard.is_raw() => Some(guard),
            Ok(_) => None,
            Err(err) => {
                eprintln!("exact dev: interactive keys unavailable ({err})");
                None
            }
        }
    } else {
        None
    };
    let interactive = term.is_some();

    let mut macos = MacosRunner::new(app.clone());
    let mut android = android::AndroidRunner::new(app.clone());
    macos.sharing = Some(mac_share);
    ios.sharing = Some(ios_share);
    ios.keys = interactive;
    let mut last_mac = host == Some("macos");
    if host == Some("macos") {
        macos.data_dir = data_dir;
        macos.preview = preview.map(str::to_owned);
    }
    let launch = match host {
        Some("ios") => {
            ios::observe(&mut inputs, &ios);
            if request.flag("phone") {
                phone::Phone::launch(request)
                    .map(|running| {
                        phone = Some(running);
                        ios.generation += 1;
                    })
                    .map_err(|why| vec![refused(why.to_string(), None)])
            } else {
                ios.stamp_and_launch(ios_host)
                    .map_err(|err| ios_refusals(request, err))
            }
        }
        Some("macos") => macos
            .launch(&mut inputs)
            .map_err(|err| macos_refusals(request, err)),
        Some("android") => android.launch(&mut inputs),
        _ => Ok(()),
    };
    if let Err(refusals) = launch {
        return Outcome::refused(refusals);
    }

    if interactive {
        print_keybar(phone.is_some());
    }

    let mut missing = None;
    let wait = watch::input(&app, interactive, macos.data_dir.as_deref());
    loop {
        let mut manual = false;
        let delay = if interactive {
            Duration::from_millis(100)
        } else {
            interval
                .saturating_sub(last_poll.elapsed())
                .min(Duration::from_millis(200))
        };
        let (input, now) = tick(&wait, delay);
        let due = input.scan_due(last_poll, interval);
        if input == Input::Timeout && !due {
            continue;
        }
        let Some(input) = input.for_app(&app, &mut missing, now) else {
            last_poll = now;
            continue;
        };
        if input == Input::Closed {
            break;
        }
        if let Input::Key(key) = input {
            if phone.is_none() || phone::acts(key) {
                match key {
                    b'q' | 0x03 => break,
                    b'w' => {
                        if let Some(s) = server.as_ref() {
                            let url = s.url();
                            eprintln!("exact dev: opening {url}");
                            open_browser(url);
                        } else {
                            match start_web(&mut inputs, true) {
                                Ok(s) => server = Some(s),
                                Err(err) => eprintln!("exact dev (web): {err}"),
                            }
                        }
                    }
                    b'r' => manual = true,
                    b'm' => {
                        inputs.opens(Some("macos"));
                        if let Err(err) = macos.launch(&mut inputs) {
                            report_macos_error(request, err);
                        } else {
                            last_mac = true;
                        }
                    }
                    key @ (b'i' | b'I') => {
                        inputs.opens(Some("ios"));
                        let chosen = ios.choose(sim_arg, key == b'I', Some(&mut term));
                        if ios.active_sim.is_some() {
                            ios::observe(&mut inputs, &ios);
                        }
                        if let Err(err) = chosen.and_then(|host| ios.stamp_and_launch(host)) {
                            report_ios_error(request, err);
                        } else {
                            last_mac = false;
                        }
                    }
                    b'a' => {
                        let sharing = if last_mac {
                            &mut macos.sharing
                        } else {
                            &mut ios.sharing
                        };
                        let sharing = sharing.as_mut().expect("set above");
                        if let Err(err) = sharing.toggle_input() {
                            eprintln!("exact dev (agent input): {err}");
                        }
                    }
                    b'l' => {
                        if let Err(err) = ios.toggle_logs() {
                            eprintln!("exact dev (logs): {err}");
                        }
                    }
                    b'?' => print_keybar(phone.is_some()),
                    _ => {}
                }
            }
        }

        if manual || due {
            last_poll = Instant::now();
            let mut scan = last_poll;
            if let Some(server) = &mut server {
                server.collect_ios(&mut inputs);
            }
            let admitted = inputs.rebuild(manual, |inputs| {
                // A save during the build that a person asked for starts another, which is a save's.
                let manual = inputs.changed().is_none();
                // A log of this output can be one of the watched files.
                if interactive || server.is_none() {
                    eprintln!("exact dev: rebuilding...");
                }
                if let Some(s) = server.as_mut() {
                    let built = s.refresh_inputs(inputs);
                    let superseded = built.superseded;
                    report_build(inputs, built);
                    // The other hosts would build the same old sources.
                    if superseded {
                        return;
                    }
                }
                if ios.active_sim.is_some() || phone.is_some() {
                    ios::observe(inputs, &ios);
                }
                if let Some(phone) = &mut phone {
                    ios.generation += 1;
                    if let Err(error) = phone.reload(request, inputs) {
                        eprintln!("exact dev (iPhone): {error} Press r or restart the command to rebuild.");
                    }
                }
                if manual && ios.store.is_none() {
                    ios.running = None;
                }
                if let Err(err) = ios.reload(Some(inputs)) {
                    report_ios_error(request, err);
                }
                inputs.observe(SourceTarget::Ios, ios.code_files.clone(), false);
                if let Err(err) = macos.rebuild(inputs, manual) {
                    report_macos_error(request, err);
                }
                for refusal in android.reload(inputs).err().into_iter().flatten() {
                    eprint!("{}", exact_diag::render(&refusal));
                }
                scan = Instant::now();
            });
            if let Some(server) = &mut server {
                server.advance_ios(admitted);
            }
            interval = poll_interval(
                server.is_some(),
                macos.active || android.active || phone.is_some() || ios.active_sim.is_some(),
                scan.elapsed(),
            );
        }
    }

    ios.stop_logs();
    macos.stop();
    drop(term);
    let url = server.as_ref().map(|s| s.url().to_owned());
    let rebuilds = server.as_ref().map_or(
        macos.generation + ios.generation + android.generation,
        DevServer::rebuilds,
    );
    drop(server);
    let url_note = url.as_ref().map(|u| format!(" ({u})")).unwrap_or_default();
    let text = format!("exact dev: stopped after {rebuilds} build(s){url_note}\n");
    dev_result(
        host,
        url,
        rebuilds,
        ios.active_sim.as_ref(),
        interactive,
        text,
    )
}

fn dev_result(
    host: Option<&str>,
    url: Option<String>,
    rebuilds: u64,
    simulator: Option<&HumanSimulator>,
    interactive: bool,
    text: String,
) -> Outcome {
    let result = json!({
        "url": url,
        "host": host,
        "rebuilds": rebuilds,
        "simulator": simulator.map(simulator_json),
        "interactive": interactive,
    });
    Outcome::new(result, text)
}

/// A change of host changes the bundle's name. Leave no earlier build for a script to open.
fn remove_older_hosts(cache: &Path, built: &Path) {
    for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
        let path = entry.path();
        let resources = path.join("Contents/Resources");
        // Only a bundle that Exact built holds a plan.
        let ours = path.extension().is_some_and(|e| e == "app")
            && ["plan.bin", "origin.plan"]
                .iter()
                .any(|plan| resources.join(plan).is_file());
        if ours && path.file_name() != built.file_name() {
            if let Err(error) = fs::remove_dir_all(&path) {
                eprintln!(
                    "exact dev (macOS): could not remove {}: {error}",
                    path.display()
                );
            }
        }
    }
}

// The gate fingerprints even ignored files below declared app inputs.
pub(crate) fn dev_cache(app: &Path, host: &str) -> PathBuf {
    for apps in app.ancestors().filter(|path| path.ends_with("apps")) {
        let root = apps.parent().unwrap();
        if root.join("loop/tables/units.toml").is_file()
            && root.join("cli/tables/operations.toml").is_file()
        {
            let relative = app.strip_prefix(root).unwrap();
            let own = contract::variant().unwrap_or_default();
            return root
                .join("target")
                .join(host)
                .join(relative)
                .join(own)
                .join("host");
        }
    }
    app.join(".exact").join(contract::for_variant(host))
}

fn run_once(request: &Request) -> Outcome {
    let app = request.cwd.as_path();
    let host = request.host;
    let sim_arg = request.string("sim");
    if host == Some("ios") {
        let mut runner = IosRunner::new(app.to_owned());
        runner.preview = request.string("preview").map(str::to_owned);
        let host = match runner.preflight(io::stderr()) {
            Ok(host) => host,
            Err(error) => return Outcome::refused(ios_refusals(request, error)),
        };
        let choice = resolve_simulator(app, &host, sim_arg, false, None)
            .and_then(|sim| sim.ok_or_else(|| "no iOS Simulator selected".into()));
        let (sim, remember) = match choice {
            Ok(choice) => choice,
            Err(err) => return Outcome::refused(vec![refused(err, Some("--sim <udid|name>"))]),
        };
        eprintln!("exact dev (iOS): building for {}...", simulator_label(&sim));
        return stamp_ios_once(request, &sim, remember, |out| {
            if matches!(host, InteractiveHost::Resident) {
                return runner.build_resident(out).map(|_| None);
            }
            let bundle = runner
                .modules
                .build(&host, app, out, runner.preview.as_deref(), false)?
                .bundle;
            Ok(Some(bundle).filter(|bundle| !bundle.starts_with(out)))
        });
    }
    if host == Some("macos") {
        let cache = dev_cache(app, "dev-macos");
        let product =
            match build::build_dev_selection(app, &cache, None, None, request.string("preview")) {
                Ok(product) => product.bundle,
                Err(err) => return Outcome::refused(macos_refusals(request, err)),
            };
        remove_older_hosts(&cache, &product);
        let text = format!("exact dev --once: macOS dev host build passed. To open the app, leave out --once.\nApp: {}\n", product.display());
        return dev_result(host, None, 1, None, false, text);
    }

    if host == Some("android") {
        let runner = android::AndroidRunner::new(app.to_owned());
        let apk = match runner.build_once() {
            Ok(apk) => apk,
            Err(refusals) => return Outcome::refused(refusals),
        };
        let text = format!(
            "exact dev --once: Android dev APK build passed. To install and open the app, leave out --once.\nApp: {}\n",
            apk.display()
        );
        return dev_result(host, None, 1, None, false, text);
    }

    let out_dir = dev_cache(app, "dev-web").join(format!("once-{}", run_id()));
    let request = exact_static_web::Build {
        app: app.to_path_buf(),
        out: out_dir.clone(),
        development: !request.flag("release"),
        fragment: None,
    };
    let mut session = exact_static_web::DevSession::with_surfaces(crate::web_surfaces::compile);
    let mut envelope = exact_static_web::build_dev(&request, &mut session);
    let _ = fs::remove_dir_all(&out_dir);
    if envelope.verdict != Verdict::Pass {
        if envelope.findings.is_empty() {
            return Outcome::refused(vec![refused(envelope.text, None)]);
        }
        explain_shapes(app, "web", &mut envelope.findings);
        return Outcome::refused(envelope.findings);
    }

    let text = "exact dev --once: web build passed. For its files, run `exact build web`.\n";
    dev_result(host, None, 1, None, false, text.into())
}

/// `stamp` builds into a temporary folder, or answers where the app stays.
fn stamp_ios_once(
    request: &Request,
    sim: &HumanSimulator,
    remember: bool,
    stamp: impl FnOnce(&Path) -> exact_apple_tool::Result<Option<PathBuf>>,
) -> Outcome {
    let build = tempfile::tempdir()
        .map_err(Into::into)
        .and_then(|out| stamp(out.path()));
    let stays = match build {
        Ok(stays) => stays,
        Err(error) => return Outcome::refused(ios_refusals(request, error)),
    };
    if remember {
        let _ = interactive::write_remembered(&request.cwd, &sim.udid);
    }
    let target = simulator_label(sim);
    let mut text = format!("exact dev --once: iOS build passed for {target}. It installed no app: one on the Simulator or under .exact/dev-ios/run-* is from an earlier run.\n");
    if let Some(bundle) = stays {
        text += &format!("App: {}\n", bundle.display());
    }
    let mut out = dev_result(Some("ios"), None, 1, Some(sim), false, text);
    let mut argv = ["exact", "dev", "ios"].map(String::from).to_vec();
    if let Some(name) = request.string("preview") {
        argv.extend(["--preview".to_owned(), name.to_owned()]);
    }
    out.next.push(Next {
        argv,
        why: "Build, install and open the app".into(),
        applicability: exact_diag::Applicability::None,
    });
    out
}

/// The app on the Simulator, while it has every change except ones to `app.rs`.
struct InstalledAppCode {
    container: PathBuf,
    identifier: String,
    manifest: serde_json::Value,
    sources: Vec<String>,
    direct: Vec<(String, String)>,
    /// The digest of its library.
    code: String,
}

pub(super) fn direct_fingerprint(app: &Path) -> Result<Vec<(String, String)>, String> {
    let mut sigs: Vec<_> = app_code::direct::inspect(app)?
        .functions
        .into_iter()
        .map(|f| {
            let digest = f.digest();
            (f.name, digest)
        })
        .collect();
    sigs.sort();
    Ok(sigs)
}

fn listener_socket(dir: &Option<tempfile::TempDir>) -> Option<PathBuf> {
    dir.as_ref().map(|dir| dir.path().join("edit"))
}

struct IosRunner {
    kotlin: app_code::KotlinNativeDevCompiler,
    preview: Option<String>,
    store: Option<preview::Store>,
    app: PathBuf,
    run_root: PathBuf,
    generation: u64,
    current: Option<Publication>,
    /// Where the running app listens, for a host with a listener.
    listener: Option<tempfile::TempDir>,
    /// Whether that app takes a save in place.
    accepts_edits: bool,
    edit_key: Option<String>,
    /// Whether a person can press `r`. Without a terminal, a save that needs a new launch gets it.
    keys: bool,
    /// How the app's session reaches the running app.
    sharing: Option<Sharing>,
    modules: ios::Modules,
    watch: interactive::WatchApp,
    current_dir: Option<PathBuf>,
    /// The last launch, acknowledged socket save or approval for the HTTP poller.
    running: Option<String>,
    installed: Option<InstalledAppCode>,
    /// What `app.rs` was last compiled from. Some files can lie outside the app.
    code_files: Vec<PathBuf>,
    active_sim: Option<HumanSimulator>,
    warned_split: bool,
    /// Why the last build linked the whole app.
    whole: Option<String>,
    launched_pid: Option<u32>,
    log_child: Option<Child>,
    logs_enabled: bool,
}

impl IosRunner {
    fn new(app: PathBuf) -> Self {
        let run_root = dev_cache(&app, "dev-ios").join(format!("run-{}", run_id()));
        Self {
            kotlin: Default::default(),
            app,
            run_root,
            preview: None,
            store: None,
            generation: 0,
            current: None,
            listener: None,
            accepts_edits: false,
            edit_key: None,
            keys: false,
            sharing: None,
            modules: ios::Modules::default(),
            watch: interactive::WatchApp::default(),
            current_dir: None,
            running: None,
            installed: None,
            code_files: Vec::new(),
            active_sim: None,
            warned_split: false,
            whole: None,
            launched_pid: None,
            log_child: None,
            logs_enabled: false,
        }
    }

    fn build_resident(&self, out: &Path) -> exact_apple_tool::Result<Publication> {
        Resident::launch_selection(DEV_SESSION, out, &self.app, self.preview.as_deref())
    }

    fn warn_split(&mut self, omitted: bool, mut warnings: impl Write) -> io::Result<()> {
        if omitted && !self.warned_split {
            let message = super::release::split_warning(exact_apple_stamp::SdkTarget::Simulator);
            writeln!(warnings, "exact dev (iOS) warning: {message}")?;
        }
        self.warned_split = omitted;
        Ok(())
    }

    fn preflight(&mut self, mut warnings: impl Write) -> exact_apple_tool::Result<InteractiveHost> {
        let mut preview =
            Resident::preflight_selection(DEV_SESSION, &self.app, self.preview.as_deref())?;
        let omitted = if preview.uses_split && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
            if self.preview.is_some() {
                return Err("The installed iOS host cannot open a named preview with a split view. Use a CLI built from an Exact checkout or omit --preview to open the app.".into());
            }
            // Only a checkout can compile the resident host from source.
            preview.host = InteractiveHost::Modules;
            !self.modules.split_presenter(&self.app)?
        } else {
            false
        };
        if omitted && preview.reads_split {
            let remedy = super::release::split_pack_help(exact_apple_stamp::SdkTarget::Simulator);
            return Err(
                format!("splitCollapsed needs a host with the split presenter. {remedy}").into(),
            );
        }
        self.warn_split(omitted, &mut warnings)?;
        let whole = match &preview.host {
            InteractiveHost::Standalone(why) => Some(why.clone()),
            _ => None,
        };
        if let Some(why) = whole.as_ref().filter(|_| whole != self.whole) {
            writeln!(warnings, "exact dev (iOS): Linking a standalone app. {why}")?;
        }
        self.whole = whole;
        Ok(preview.host)
    }

    // `None` means that the picker was cancelled.
    fn choose(
        &mut self,
        sim_arg: Option<&str>,
        force_pick: bool,
        term: Option<&mut Option<TerminalGuard>>,
    ) -> exact_apple_tool::Result<Option<InteractiveHost>> {
        let host = self.preflight(io::stderr())?;
        let choice = resolve_simulator(&self.app, &host, sim_arg, force_pick, term)?;
        let Some((chosen, remember)) = choice else {
            eprintln!("exact dev: simulator selection cancelled");
            return Ok(None);
        };
        if remember {
            let _ = interactive::write_remembered(&self.app, &chosen.udid);
        }
        let moved = self.active_sim.as_ref();
        if moved.is_some_and(|sim| sim.udid != chosen.udid) {
            // What is open there says nothing about the new one.
            self.close_preview();
            self.stop_logs();
            (self.installed, self.running) = (None, None);
            (self.launched_pid, self.listener) = (None, None);
        }
        self.active_sim = Some(chosen);
        Ok(Some(host))
    }

    /// Without `inputs`, a person asked for the build.
    fn reload(&mut self, mut inputs: Option<&mut InputWatch>) -> exact_apple_tool::Result<()> {
        if self.active_sim.is_none() {
            return Ok(());
        }
        // The HTTP client owns automatic reloads. A manual rebuild clears running.
        if self.current.is_some()
            && self.running.is_some()
            && self.listener.is_none()
            && self.launched_pid.is_some_and(pid_alive)
        {
            return Ok(());
        }
        if let Some(result) = self.reload_app_code(inputs.as_deref_mut()) {
            return result;
        }
        let host = self.preflight(io::stderr());
        if host.is_err() {
            self.installed = None;
        }
        let host = host?;
        let changed = inputs.as_deref().and_then(InputWatch::changed);
        let reset = self.store.is_some() && changed.is_none();
        let saved = inputs.filter(|_| self.running.is_some());
        self.stamp(Some(host), saved, self.running.is_some(), reset)
    }

    /// Compiles `app.rs` alone if nothing else changed, puts the library into the installed app
    /// and starts that again at its page. `None` means that the app needs a whole build.
    fn reload_app_code(
        &mut self,
        inputs: Option<&mut InputWatch>,
    ) -> Option<exact_apple_tool::Result<()>> {
        let inputs = inputs?;
        let changed = inputs.changed()?;
        let (sim, installed) = (self.active_sim.clone()?, self.installed.as_ref()?);
        let only_code = changed.iter().all(|path| self.code_files.contains(path));
        if !only_code || changed.is_empty() || app_code::file(&self.app).is_none() {
            return None;
        }
        self.launched_pid.filter(|pid| pid_alive(*pid))?;
        let refused = |why| Some(Err(exact_apple_tool::Failure::check(why)));
        match app_code::sources(&self.app) {
            Ok(sources) if sources == installed.sources => {}
            Ok(_) => return None,
            Err(why) => return refused(why),
        }
        match direct_fingerprint(&self.app) {
            Ok(direct) if direct == installed.direct => {}
            Ok(_) => return None,
            Err(why) => return refused(why),
        }
        let work = self.run_root.join("app-code");
        let built = app_code::Build::for_simulator(&self.app, &installed.manifest, work);
        let built = match built.compile_bundle_for_edit(Some(&mut self.kotlin)) {
            Ok(built) => built,
            Err(why) => return refused(why),
        };
        let code = exact_toolchain::digest(&fs::read(&built.library).ok()?);
        if inputs.superseded() {
            self.code_files = built.files;
            return Some(Ok(()));
        }
        let same = code == installed.code;
        let (container, identifier) = (installed.container.clone(), installed.identifier.clone());
        // Without a full success below, the next build is a whole one.
        let mut installed = self.installed.take()?;
        installed.code = code;
        self.code_files = built.files;
        if same {
            self.installed = Some(installed);
            eprintln!("exact dev (iOS): nothing in the app changed, so it keeps running");
            return Some(Ok(()));
        }
        let current = self.current.as_ref()?;
        let url = self.listener.as_ref();
        let url = url.and_then(|dir| ios::current_url(dir.path()));
        let url = match url {
            Some(url) => url,
            None => {
                interactive::launch_details(&self.app, &current.bundle)
                    .ok()?
                    .0
            }
        };
        let listener = make_listener(self.listener.is_some()).ok()?;
        let socket = listener_socket(&listener);
        ios::replace_dylib(&built.library, &container).ok()?;
        let pid =
            interactive::relaunch_with_edits(&sim, &identifier, &url, socket.as_deref()).ok()?;
        (self.listener, self.launched_pid) = (listener, pid);
        // The next whole build compares itself with this bundle.
        if ios::replace_dylib(&built.library, &current.bundle).is_ok() {
            self.running = bundle_digest(&current.bundle);
            self.installed = Some(installed);
        }
        if self.logs_enabled {
            if let Err(err) = self.restart_logs() {
                return Some(Err(err.into()));
            }
        }
        eprintln!("{}", running_ios(&identifier, &sim, pid));
        if let Some(sharing) = &mut self.sharing {
            sharing.opened(socket);
        }
        Some(Ok(()))
    }

    fn stamp_and_launch(&mut self, host: Option<InteractiveHost>) -> exact_apple_tool::Result<()> {
        self.stamp(host, None, false, false)
    }

    fn stamp(
        &mut self,
        host: Option<InteractiveHost>,
        saved: Option<&mut InputWatch>,
        saving: bool,
        reset: bool,
    ) -> exact_apple_tool::Result<()> {
        let Some((sim, host)) = self.active_sim.clone().zip(host) else {
            return Ok(());
        };
        prune_stale_runs(self.run_root.parent().unwrap());
        fs::create_dir_all(&self.run_root)
            .map_err(|e| format!("create {}: {e}", self.run_root.display()))?;
        self.generation += 1;
        let generation = tempfile::Builder::new()
            .prefix("gen-")
            .tempdir_in(&self.run_root)?;
        let gen_dir = generation.path();
        eprintln!(
            "exact dev (iOS): building for {} ({})...",
            sim.name,
            sim.os_label()
        );
        // A reset always launches a fresh database. Stamp its replacement just once.
        let stage_reset = reset && self.store.as_ref().is_some_and(preview::Store::memory);
        let (mut bundle, mut identifier, publication, setup) = match host {
            InteractiveHost::Resident => {
                let publication = self.build_resident(gen_dir)?;
                let (bundle, id) = (publication.bundle.clone(), publication.identifier.clone());
                (bundle, id, Some(publication), None)
            }
            linked => {
                let built = self.modules.build(
                    &linked,
                    &self.app,
                    gen_dir,
                    self.preview.as_deref(),
                    stage_reset,
                )?;
                (built.bundle, built.identifier, None, built.setup)
            }
        };
        if saved.is_some_and(InputWatch::superseded) {
            return Ok(());
        }
        let mut candidate = preview::prepare(
            &self.app,
            setup.as_ref().map(|(name, _)| name.as_str()),
            self.store.as_ref(),
            reset,
            preview::Target::Simulator(&sim),
        )
        .map_err(|why| match &setup {
            Some((_, location)) => format!("{location}: {why}"),
            None => why,
        })?;
        self.code_files = ios::code_files(&self.app, &self.run_root, publication.is_none());
        let mut display = setup
            .as_ref()
            .map(|_| fs::read(bundle.join("preview.json")))
            .transpose()?;
        let mut built = if setup.is_some() {
            ios::setup_digest(&bundle)
        } else {
            bundle_digest(&bundle)
        };
        let open = self.launched_pid.filter(|pid| pid_alive(*pid));
        // A test can have started the app again itself. A save that changes nothing leaves it alone.
        if candidate.is_none()
            && (saving || open.is_some())
            && built.is_some()
            && built == self.running
            && self.keep_display(display.as_deref())
        {
            self.follow_watch(&sim, &bundle);
            // `exact close ios` can have let the app go.
            if !saving {
                self.share_current();
            }
            return Ok(());
        }
        let live = Resident::live_server(
            self.preview.is_some(),
            bundle.join("canvas-drawers.json").is_file(),
        );
        let edit_key = ios::edit_key(&bundle, live.is_some());
        let mut restart_url = None;
        if let Some(pid) = open.filter(|_| saving) {
            if let Some(listener) = &self.listener {
                let current = self.current.as_ref().and_then(ios::bundle);
                let next = publication.as_ref().and_then(ios::bundle);
                if self.edit_key != edit_key || ios::needs_restart(current, next) {
                    restart_url = ios::current_url(listener.path());
                } else if self.edit_key.is_some() || (self.current.is_some() && self.accepts_edits)
                {
                    let result = if edit_key.is_some() {
                        ios::publish_linked(listener.path(), &bundle, live.as_deref())
                            .map(|()| self.running = built.clone())
                    } else {
                        ios::publish(
                            listener.path(),
                            current,
                            next,
                            &mut self.running,
                            built.clone(),
                        )
                    };
                    match result {
                        Ok(()) => {
                            self.follow_watch(&sim, &bundle);
                            let status = if live.is_some() {
                                "approved the save for HTTP reload"
                            } else {
                                "published the save in place"
                            };
                            eprintln!("exact dev (iOS): {status} [pid {pid}]");
                            return Ok(());
                        }
                        Err(why) if self.preview.is_some() => {
                            eprintln!("exact dev (iOS): {why} Reopening the selected preview.");
                        }
                        Err(why) if !self.keys => {
                            eprintln!(
                                "exact dev (iOS): {why} Opening the app again with this save."
                            );
                            restart_url = ios::current_url(listener.path());
                        }
                        Err(why) => {
                            return Err(format!(
                                "{why} The app keeps running without this save. Press r to open it again with the save."
                            )
                            .into());
                        }
                    }
                }
            }
        }
        // Compare a save under the live identifier first. Only a changed preview
        // needs another identifier to keep the old database available until setup succeeds.
        if !stage_reset
            && self.store.is_some()
            && candidate
                .as_ref()
                .or(self.store.as_ref())
                .is_some_and(preview::Store::memory)
        {
            let staged = self.modules.build(
                &InteractiveHost::Modules,
                &self.app,
                &gen_dir.join("staged"),
                self.preview.as_deref(),
                true,
            )?;
            if staged.setup != setup {
                return Err("The preview setup changed during the build. Save again.".into());
            }
            // A suspended preview cannot answer the snapshot request.
            if candidate.is_none() && open.is_some() {
                exact_apple_tool::simulator::simctl(&["launch", &sim.udid, &identifier])?;
            }
            bundle = staged.bundle;
            identifier = staged.identifier;
            display = Some(fs::read(bundle.join("preview.json"))?);
            built = ios::setup_digest(&bundle);
        }
        let handoff = preview::Handoff::stage(&mut candidate, self.store.as_ref())?;
        let store = candidate.as_ref().or(self.store.as_ref());
        if candidate.is_none() || handoff.is_some() {
            interactive::boot_and_raise(&sim)?;
        }
        let listener = make_listener(
            cfg!(unix)
                && (edit_key.is_some()
                    || setup.is_some()
                    || publication.is_some() && live.is_none()),
        )?;
        let edits = if let (Some(dir), Some(origin)) = (&listener, live) {
            ios::authorize_live(dir.path(), &bundle, &origin)?;
            Some(dir.path().join("live.json"))
        } else {
            listener_socket(&listener)
        };
        let (pid, accepts_edits) = if let Some(store) = store {
            let launch = interactive::launch_preview(
                &sim,
                &bundle,
                &identifier,
                store.folder.path(),
                edits.as_deref(),
            )
            .and_then(|pid| {
                if let Some(handoff) = handoff {
                    let (name, location) = setup.as_ref().unwrap();
                    handoff
                        .finish(candidate.as_mut().unwrap())
                        .map_err(|why| format!("{location}: Preview setup {name}: {why}"))?;
                }
                Ok(pid)
            });
            self.modules
                .installed_preview(&sim.udid, &identifier, launch.is_ok());
            (launch?, false)
        } else {
            let (default_url, accepts_edits) = interactive::launch_details(&self.app, &bundle)?;
            let url = restart_url.unwrap_or(default_url);
            let pid =
                interactive::launch_with_edits(&sim, &bundle, &identifier, &url, edits.as_deref())?;
            (pid, accepts_edits)
        };
        if candidate.is_some() {
            self.store = candidate;
        }
        if let Some(store) = &mut self.store {
            store.display = display;
        }
        self.listener = listener;
        self.accepts_edits = accepts_edits;
        self.edit_key = edit_key;
        self.installed = publication
            .as_ref()
            .filter(|_| bundle.join(app_code::IOS_BUNDLED).is_file())
            .and_then(|pub_| {
                let container = interactive::app_container(&sim, &identifier).ok()?;
                let sources = app_code::sources(&self.app).ok()?;
                let direct = direct_fingerprint(&self.app).ok()?;
                let code = fs::read(bundle.join(app_code::IOS_BUNDLED)).ok()?;
                Some(InstalledAppCode {
                    container,
                    identifier: identifier.clone(),
                    manifest: pub_.manifest().json.clone(),
                    sources,
                    direct,
                    code: exact_toolchain::digest(&code),
                })
            });

        // Swap the live publication only after stamp, install, and launch succeed so the
        // previous generation stays locked until replaced and no directory deadlock occurs.
        let previous_dir = self.current_dir.replace(generation.keep());
        self.current = publication;
        self.running = built;
        if let Some(old) = previous_dir {
            let _ = fs::remove_dir_all(old);
        }
        self.launched_pid = pid;
        if self.logs_enabled {
            self.restart_logs()?;
        }
        eprintln!("{}", running_ios(&identifier, &sim, pid));
        self.share_current();
        self.follow_watch(&sim, &bundle);
        Ok(())
    }

    fn keep_display(&mut self, display: Option<&[u8]>) -> bool {
        let change = self
            .store
            .as_mut()
            .zip(display)
            .filter(|(store, next)| store.display.as_deref() != Some(*next));
        let Some((store, next)) = change else {
            eprintln!("exact dev (iOS): nothing in the app changed, so it is not opened again");
            return true;
        };
        let Some(dir) = &self.listener else {
            return false;
        };
        if let Err(why) = ios::publish_display(dir.path(), next) {
            eprintln!("exact dev (iOS): {why} Reopening the selected preview.");
            return false;
        }
        store.display = Some(next.to_vec());
        eprintln!("exact dev (iOS): updated the open preview");
        true
    }

    fn share_current(&mut self) {
        if let Some(sharing) = &mut self.sharing {
            // Only the resident host accepts session commands.
            sharing.opened(
                self.current
                    .as_ref()
                    .and_then(|_| listener_socket(&self.listener)),
            );
        }
    }

    fn follow_watch(&mut self, sim: &HumanSimulator, phone: &Path) {
        let out = self.run_root.join("watch");
        let line = self.watch.follow(&self.app, sim, phone, &out, pid_alive);
        if let Some(line) = line {
            eprintln!("exact dev (iOS): {line}");
        }
    }

    fn close_preview(&mut self) {
        if let (Some(sim), Some(_store)) = (&self.active_sim, self.store.take()) {
            self.modules.close_preview(&sim.udid);
        }
    }

    fn toggle_logs(&mut self) -> Result<(), String> {
        if self.logs_enabled {
            self.logs_enabled = false;
            self.stop_logs();
            eprintln!("exact dev: iOS logs off");
            Ok(())
        } else {
            if self.active_sim.is_none() {
                return Err("launch iOS first with `i` before streaming logs".into());
            }
            self.logs_enabled = true;
            self.restart_logs()?;
            eprintln!("exact dev: iOS logs on");
            Ok(())
        }
    }

    fn restart_logs(&mut self) -> Result<(), String> {
        self.stop_logs();
        let Some(ref sim) = self.active_sim else {
            return Ok(());
        };
        let child = interactive::spawn_log_stream(&sim.udid, self.launched_pid)
            .map_err(|e| e.to_string())?;
        self.log_child = Some(child);
        Ok(())
    }

    fn stop_logs(&mut self) {
        if let Some(mut child) = self.log_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn make_listener(enabled: bool) -> io::Result<Option<tempfile::TempDir>> {
    enabled
        .then(|| {
            let mut builder = tempfile::Builder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(fs::Permissions::from_mode(0o700));
            }
            builder.prefix("exact-edit-").tempdir_in("/tmp")
        })
        .transpose()
}

/// A build that makes what is running came from an edit to a file the app does not use.
fn bundle_digest(bundle: &Path) -> Option<String> {
    digest_without(bundle, Path::new(""))
}

fn digest_without(bundle: &Path, file: &Path) -> Option<String> {
    let except = bundle.join(file);
    let files = exact_engine_carrier::contents(bundle).into_iter();
    let read = files
        .filter(|path| path.is_file() && *path != except)
        .map(|path| {
            let name = path.strip_prefix(bundle).ok()?.to_owned();
            Some((name, exact_toolchain::digest(&fs::read(path).ok()?)))
        });
    let read = read.collect::<Option<Vec<_>>>()?;
    Some(exact_toolchain::digest(format!("{read:?}").as_bytes()))
}

/// The development host's bundle ID is not the one in `app.json`, and `simctl` needs it.
fn running_ios(identifier: &str, sim: &HumanSimulator, pid: Option<u32>) -> String {
    let pid = pid.map_or_else(String::new, |p| format!(" [pid {p}]"));
    let target = simulator_label(sim);
    format!("exact dev (iOS): running {identifier} on {target}{pid}")
}

impl Drop for IosRunner {
    fn drop(&mut self) {
        self.stop_logs();
        self.close_preview();
    }
}

pub(super) const DATA_DIR: &str = "EXACT_MAC_DEVELOPMENT_DATA";

fn checked_directory(path: &Path) -> Result<PathBuf, String> {
    let check = || -> io::Result<PathBuf> {
        let folder = path.canonicalize()?;
        if folder.to_str().is_none() {
            return Err(io::Error::other("the path must be UTF-8"));
        }
        fs::read_dir(&folder)?;
        tempfile::tempfile_in(&folder)?.write_all(&[0])?;
        Ok(folder)
    };
    check().map_err(|e| {
        format!(
            "--data-dir {}: {e}. Choose an existing folder you can read and write.",
            path.display()
        )
    })
}

/// Name the shapes that no longer fit the app's backend, as `exact check` does.
fn explain_shapes(app: &Path, host: &str, findings: &mut Vec<Diagnostic>) {
    super::check::shapes::explain(app, &app.join("app.contract"), Some(host), findings);
}

fn report_ios_error(request: &Request, error: exact_apple_tool::Failure) {
    use exact_apple_tool::Failure::{Admission, DevelopmentHost, Internal, ResidentSwift};
    if matches!(
        error,
        Admission(_) | DevelopmentHost(_) | ResidentSwift { .. } | Internal(_)
    ) || super::check::shapes::refuses_types(&error.to_string())
    {
        for refusal in ios_refusals(request, error) {
            eprint!("{}", exact_diag::render(&refusal));
        }
    } else {
        eprintln!("exact dev (iOS): {error}");
    }
}

/// For an app that the target cannot run, give the findings of `exact check ios`. They name the
/// line and the repair. The host knows only that it cannot run the app.
fn ios_refusals(request: &Request, error: exact_apple_tool::Failure) -> Vec<Diagnostic> {
    let app = &request.cwd;
    if let exact_apple_tool::Failure::Internal(log) = &error {
        if let Some(d) = crate::module_error(app, log, &request.argv) {
            return vec![d];
        }
    }
    use exact_apple_tool::Failure::{DevelopmentHost, Environment, ResidentSwift, Usage};
    if matches!(error, Environment(_) | ResidentSwift { .. } | Usage(..)) {
        return vec![launch_refusal(app, error)];
    }
    if request.host == Some("ios") && request.string("preview").is_some() {
        let mut found = match error {
            exact_apple_tool::Failure::Admission(findings) | DevelopmentHost(findings) => findings,
            error => vec![launch_refusal(app, error)],
        };
        explain_shapes(app, "ios", &mut found);
        return found;
    }
    let argv = ["check", "ios"].map(String::from);
    let mut found = crate::parse::parse(&crate::grammar(), &argv, app)
        .map(|(op, request)| (op.handler)(&request).findings)
        .unwrap_or_default();
    found.retain(|finding| finding.severity == exact_diag::Severity::Error);
    if found.is_empty() {
        found = match error {
            DevelopmentHost(named) => named,
            error => vec![launch_refusal(app, error)],
        };
    }
    found
}

fn report_macos_error(request: &Request, error: BuildError) {
    if matches!(
        error,
        BuildError::Source(_)
            | BuildError::Presentation(_)
            | BuildError::Tool(_)
            | BuildError::GroupIdentity(_)
            | BuildError::GroupProfile(_)
            | BuildError::ExternalSigning
    ) {
        for refusal in macos_refusals(request, error) {
            eprint!("{}", exact_diag::render(&refusal));
        }
    } else {
        eprintln!("exact dev (macOS): {error}");
    }
}

fn macos_refusals(request: &Request, error: BuildError) -> Vec<Diagnostic> {
    let mut found = match error {
        BuildError::Source(findings) => findings,
        error @ (BuildError::Presentation(_)
        | BuildError::GroupProfile(_)
        | BuildError::GroupIdentity(_)
        | BuildError::ExternalSigning) => {
            super::release::macos_refusal(request, true, error).findings
        }
        BuildError::Tool(log) => {
            vec![crate::module_error(&request.cwd, &log, &request.argv)
                .unwrap_or_else(|| refused(log, None))]
        }
        error => vec![refused(error.to_string(), None)],
    };
    explain_shapes(&request.cwd, "macos", &mut found);
    found
}

const SIMULATOR_BUILD: &str = "exact build ios --sdk simulator --profile direct";

/// Why no prebuilt host of `exact dev ios` runs an app with its own module, by the plan of its
/// build, and the first setting to blame. The check names the `styles` with their lines, in
/// warnings of their own. Otherwise, whether that build links from source and takes no host pack.
pub(super) fn module_refusal(app: &Path, styles: bool) -> Result<bool, (String, Option<String>)> {
    use exact_apple_stamp::classify::{module_supplies, NativeReason};
    let argv = SIMULATOR_BUILD.split(' ').skip(1).chain(["--plan"]);
    let argv: Vec<_> = argv.map(String::from).collect();
    // An app can select the same provider and lose its link by adding a video.
    let plan = crate::parse::parse(&crate::grammar(), &argv, app)
        .ok()
        .filter(|(_, request)| request.flag("plan"))
        .map(|(op, request)| (op.handler)(&request).result)
        .unwrap_or(Value::Null);
    let standalone = plan["state"] == "prepared";
    if plan["module_link"] == true || standalone {
        return Ok(standalone);
    }
    let mut blockers: Vec<NativeReason> =
        serde_json::from_value(plan["native_reasons"].clone()).unwrap_or_default();
    blockers.retain(|r| !module_supplies(r, true, true));
    let count = blockers.len();
    blockers.retain(|r| styles || r.kind != "uikit_style_unsupported");
    if blockers.is_empty() && count > 0 {
        return Ok(false);
    }
    let mut message = String::from(
        "The prebuilt hosts of `exact dev ios` cannot run this app with its own module.",
    );
    if blockers.is_empty() {
        message.push_str(" The module SDK lacks its audio, another package or a part of its page.");
    }
    for reason in &blockers {
        message.push_str(&format!(" {}.", reason.detail.trim_end_matches('.')));
    }
    Err((message, blockers.into_iter().find_map(|r| r.key)))
}

fn launch_refusal(app: &Path, error: exact_apple_tool::Failure) -> Diagnostic {
    use exact_diag::{Applicability, Fix};
    let exact_apple_tool::Failure::ResidentSwift {
        provider,
        bundle,
        identifier,
    } = error
    else {
        return refused(error.to_string(), None);
    };
    let lost = "The development launcher did not complete.";
    let standalone = match module_refusal(app, true) {
        Ok(standalone) => standalone,
        Err((message, setting)) => {
            return Diagnostic::new(ids::DEV_REFUSED, message)
                .actual(setting.unwrap_or(provider))
                .lost(lost)
                .fix(Fix::command(
                    "Check the standalone simulator build",
                    Applicability::None,
                    SIMULATOR_BUILD.split(' ').chain(["--plan", "--json"]),
                ));
        }
    };
    let output = format!(
        ".exact/build/{}/simulator/{bundle}",
        contract::for_variant("ios")
    );
    let mut guidance = String::from(
        "The prebuilt iOS development host cannot load this provider. With Xcode and one booted simulator, run these commands in order from the app directory.",
    );
    if !standalone && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none() {
        guidance.push_str(
            " For a source checkout, add `--host-pack <simulator-pack-directory>` to the build command.",
        );
    }
    let command =
        |title, argv: &[&str]| Fix::command(title, Applicability::None, argv.iter().copied());
    let build: Vec<_> = SIMULATOR_BUILD.split(' ').collect();
    Diagnostic::new(ids::DEV_REFUSED, guidance)
        .actual(provider)
        .lost(lost)
        .fix(command("Build the standalone app", &build))
        .fix(command(
            "Install the app",
            &["xcrun", "simctl", "install", "booted", &output],
        ))
        .fix(command(
            "Launch the app",
            &["xcrun", "simctl", "launch", "booted", &identifier],
        ))
}

fn stamped_bundle_id(app: &Path) -> Option<String> {
    let mut value: Value = serde_json::from_slice(&fs::read(app.join("app.json")).ok()?).ok()?;
    contract::apply_variant(&mut value).ok()?;
    let id = value
        .pointer("/app/id")
        .or_else(|| value.get("id"))?
        .as_str()?;
    Some(format!("org.exact.skeleton.{id}.development.{DEV_SESSION}"))
}

fn open_browser(url: &str) {
    let command = match std::env::consts::OS {
        "macos" => "open",
        "linux" => "xdg-open",
        "windows" => "explorer.exe",
        _ => return,
    };
    let _ = Command::new(command)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn report_build(inputs: &mut InputWatch, outcome: server::BuildOutcome) {
    inputs.observe(SourceTarget::Web, outcome.source_paths, outcome.passed);
    if outcome.repeated {
        return;
    }
    if outcome.passed {
        eprintln!("exact dev (web): built ({})", outcome.revision);
        for warning in &outcome.warnings {
            eprintln!("{warning}");
        }
    } else {
        eprintln!(
            "exact dev (web): build failed ({})\n{}",
            outcome.revision, outcome.summary
        );
    }
}

fn print_keybar(phone: bool) {
    if phone {
        return eprintln!("{}", phone::KEYS);
    }
    eprintln!("keys: w web · i iOS · I pick sim · m macOS · r reload · a agent input for last app · l logs · ? keys · q quit");
}

fn refused(message: impl Into<String>, hint: Option<&str>) -> Diagnostic {
    let mut diag = Diagnostic::new(ids::DEV_REFUSED, message.into())
        .lost("The development launcher did not complete.");
    if let Some(flag) = hint {
        diag = diag.expected(flag);
    }
    diag.fix(super::help::step("dev", "See `exact dev` options"))
}

#[cfg(test)]
#[path = "dev_tests.rs"]
mod dev_tests;
