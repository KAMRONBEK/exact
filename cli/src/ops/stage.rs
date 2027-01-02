//! What the desktop hosts share: a prebuilt program, copied beside an app's data
//! and started as a child (LLP 1271.001 D5).
use super::dev::watch::{self, InputWatch};
use exact_apple_tool::build as shared;
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// The Vulkan library that holds an app's Rust drawers, its games and their shaders (LLP 1009).
pub(super) struct Surfaces {
    pub(super) rows: std::collections::BTreeMap<String, String>,
    given: shared::GivenToSurfaces,
}

impl Surfaces {
    /// `games` says whether the host draws the games of `worlds`. Such a host links only the rows
    /// that a canvas of `plan` names.
    pub(super) fn new(
        map: &contract::SourceMap,
        plan: &exact_plan::Plan,
        games: bool,
    ) -> Result<Self, String> {
        let root = map.compiled_app_root();
        let manifest = contract::Manifest::read(root)?;
        let mut rows = shared::worlds(&manifest.json).map_err(|e| e.to_string())?;
        rows.retain(|_, row| games || row.contains("::"));
        if let Some(why) = shared::canvas_refusals(plan, &rows).into_iter().next() {
            return Err(why);
        }
        if games {
            let mounted = plan.surfaces.iter();
            rows.retain(|name, _| {
                mounted
                    .clone()
                    .any(|surface| plan.str(surface.name) == name)
            });
        }
        Ok(Self {
            rows,
            given: shared::given_to_surfaces(plan, map),
        })
    }

    /// `models` says whether the page loads models into the games.
    pub(super) fn write(
        &self,
        sdk: &Path,
        root: &Path,
        models: bool,
        out: &Path,
        file: &Path,
    ) -> Result<BTreeSet<PathBuf>, String> {
        let (built, read) = shared::linux_library(sdk, root, &self.rows, &self.given, models, out)
            .map_err(|e| e.to_string())?;
        std::fs::copy(built, file).map_err(|e| e.to_string())?;
        Ok(read)
    }
}

/// Checks the compiled sources and services used by the desktop plan.
pub(super) fn check_app_code(
    root: &Path,
    host: exact_library_build::Host,
    plan: &exact_plan::Plan,
) -> Result<Option<exact_library_build::DesktopAppCode>, String> {
    let manifest = match std::fs::read(root.join("app.json")) {
        Ok(raw) => serde_json::from_slice::<serde_json::Value>(&raw)
            .map_err(|e| format!("app.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Value::Null,
        Err(e) => return Err(format!("app.json: {e}")),
    };
    exact_library_build::check_desktop(root, host, &manifest, &exact_core_plan::app_sources(plan))
}

/// Links the desktop library and returns the files to watch, including C headers.
pub(super) fn build_app_code(
    root: &Path,
    work: &Path,
    host: exact_library_build::Host,
    plan: &exact_plan::Plan,
    release: bool,
    out_lib: &Path,
) -> Result<BTreeSet<PathBuf>, String> {
    build_with_entries(root, work, host, plan, release, out_lib, Default::default())
}

pub(super) fn build_with_entries(
    root: &Path,
    work: &Path,
    host: exact_library_build::Host,
    plan: &exact_plan::Plan,
    release: bool,
    out_lib: &Path,
    entries: std::collections::BTreeMap<String, PathBuf>,
) -> Result<BTreeSet<PathBuf>, String> {
    let manifest = match std::fs::read(root.join("app.json")) {
        Ok(raw) => serde_json::from_slice::<serde_json::Value>(&raw)
            .map_err(|e| format!("app.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Value::Null,
        Err(e) => return Err(format!("app.json: {e}")),
    };
    let host_name = (host != exact_library_build::Host::Hostless).then_some(host.id());
    let langs = exact_library_build::detect_all_for(root, host)?;
    let plans = if langs.iter().any(|(l, _)| l.needs_plans()) {
        let mut plans = contract::app_code_plans(root, Some(plan), host_name)?;
        plans.provider_entries = entries;
        Some(plans)
    } else {
        None
    };
    let sdk = exact_apple_tool::root();
    let files = exact_library_build::build_shared(
        root,
        &sdk,
        work,
        host,
        exact_toolchain_api::TARGET,
        &manifest,
        plans.as_ref(),
        release,
        out_lib,
    )?;
    let mut watched: BTreeSet<PathBuf> = files.into_iter().collect();
    if root.join("app.c").is_file() {
        watched.extend(exact_library_build::c_headers(
            root,
            &sdk,
            exact_toolchain_api::TARGET,
            &[],
        ));
    }
    if root.join("app.cpp").is_file() {
        watched.extend(exact_library_build::cpp_headers(
            root,
            &sdk,
            exact_toolchain_api::TARGET,
            &[],
        ));
    }
    Ok(watched)
}

/// Inspects `app.rs` direct functions and Contract table schemas for `app.ts` compilation.
pub(super) fn direct_surface(
    host: exact_library_build::Host,
    root: &Path,
    uses_direct: bool,
) -> Result<Option<exact_js_ts_build::direct::DirectSurface>, String> {
    if !uses_direct {
        return Ok(None);
    }
    let inspected = exact_library_build::direct::inspect(root, host)?;
    Ok(Some(exact_js_ts_build::direct::DirectSurface {
        tables: inspected.tables,
        functions: inspected.functions,
    }))
}

/// Adds compiled app-code entry file (and C headers) to watched desktop inputs.
pub(super) fn watch_app_code_files(host: exact_library_build::Host, app: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sdk = exact_apple_tool::root();
    if let Ok(found) = exact_library_build::detect_all_for(app, host) {
        for (lang, path) in found {
            files.push(path);
            if lang == exact_library_build::Language::C {
                files.extend(exact_library_build::c_headers(
                    app,
                    &sdk,
                    exact_toolchain_api::TARGET,
                    &[],
                ));
            } else if lang == exact_library_build::Language::Cpp {
                files.extend(exact_library_build::cpp_headers(
                    app,
                    &sdk,
                    exact_toolchain_api::TARGET,
                    &[],
                ));
            }
        }
    }
    files
}

/// The program installed beside `exact`, and what it answers to `--protocol`.
pub(super) fn installed(program: &str) -> (PathBuf, Option<String>) {
    let Ok(exe) = std::env::current_exe() else {
        return (program.into(), None);
    };
    let path = exe.with_file_name(program);
    let output = Command::new(&path).arg("--protocol").output();
    let answer = output
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    (path, answer)
}

/// Start `command` and wait for `ready`, which it prints after its first frame.
/// It closes when its standard input ends.
pub(super) fn launch(command: &mut Command, limit: Duration, host: &str) -> Result<Child, String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_line(&mut line);
        let _ = sender.send(line);
        // An in-process reload can report another first frame.
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    if receiver
        .recv_timeout(limit)
        .is_ok_and(|s| s.trim() == "ready")
    {
        return Ok(child);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(format!("{host} desktop did not present its first frame"))
}

/// One build of an app that `develop` can show.
pub(super) trait Product {
    fn launch(&self, root: &Path) -> Result<Child, String>;
    /// Whether two copies can run at once. Otherwise the old one closes first.
    fn overlaps(&self) -> bool;
    /// Whether the window of this build already shows what `next` would.
    fn same(&self, _next: &Self) -> bool {
        false
    }
    /// The files that only this build could tell are its inputs.
    fn read(&self) -> BTreeSet<PathBuf> {
        BTreeSet::new()
    }
    /// Why the open window must stay as it is.
    fn held(&self) -> Option<&'static str> {
        None
    }
}

/// How long a window has to save and end after its standard input does. A collection takes
/// up to ten seconds to report what it could not save.
const LIMIT: Duration = Duration::from_secs(30);

/// Close a window and wait until it has ended. Returns nothing when it did not end in
/// time and was stopped.
fn close(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>, String> {
    drop(child.stdin.take());
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(Some(status));
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    child.wait().map_err(|e| e.to_string())?;
    Ok(None)
}

/// The open window, and the build it shows.
struct Shown<P> {
    child: Child,
    product: P,
    builds: u64,
    /// The last reason an edit was not shown.
    refused: Option<String>,
}

/// Show the app and replace it after each saved change that builds.
/// Returns the number of completed builds when the person closes the window.
pub(super) fn develop<P: Product>(
    root: &Path,
    host: &str,
    inputs: InputWatch,
    current: P,
    build: impl Fn() -> Result<P, String>,
) -> Result<u64, String> {
    let idle = watch::idle(root);
    develop_with(root, host, inputs, current, build, || {
        idle(Duration::from_millis(180));
        Instant::now()
    })
}

fn develop_with<P: Product>(
    root: &Path,
    host: &str,
    mut inputs: InputWatch,
    current: P,
    build: impl Fn() -> Result<P, String>,
    mut tick: impl FnMut() -> Instant,
) -> Result<u64, String> {
    inputs.built(current.read());
    let mut shown = Shown {
        child: current.launch(root)?,
        product: current,
        builds: 1,
        refused: None,
    };
    let mut missing = None;
    loop {
        let now = tick();
        let status = if exact_session::folder_gone(root, &mut missing, now) {
            Some(close(&mut shown.child, LIMIT)?.ok_or_else(|| {
                format!("{host} window did not close after the app folder disappeared")
            })?)
        } else if missing.is_some() {
            shown.child.try_wait().map_err(|e| e.to_string())?
        } else {
            let build = |_: &mut Child| build();
            let open = |next: &P, _: &mut Child| next.launch(root);
            shown.follow(host, &mut inputs, build, open, |line| eprintln!("{line}"))?
        };
        if let Some(status) = status {
            return if status.success() {
                Ok(shown.builds)
            } else {
                Err(format!("{host} host exited {status}"))
            };
        }
    }
}

impl<P: Product> Shown<P> {
    /// Look for a saved change once and show it. Returns the window's status when the
    /// person has closed it. A window closed during a build must not come back.
    fn follow(
        &mut self,
        host: &str,
        inputs: &mut InputWatch,
        mut build: impl FnMut(&mut Child) -> Result<P, String>,
        mut open: impl FnMut(&P, &mut Child) -> Result<Child, String>,
        mut say: impl FnMut(&str),
    ) -> Result<Option<ExitStatus>, String> {
        let closed = |child: &mut Child| child.try_wait().map_err(|e| e.to_string());
        if let Some(status) = closed(&mut self.child)? {
            return Ok(Some(status));
        }
        let next = loop {
            let mut changed = false;
            inputs.rebuild(false, |_| changed = true);
            if !changed {
                return Ok(None);
            }
            let next = build(&mut self.child);
            let superseded = inputs.superseded();
            if let Ok(next) = &next {
                inputs.built(next.read());
            }
            if let Some(status) = closed(&mut self.child)? {
                return Ok(Some(status));
            }
            if !superseded {
                break next;
            }
        };
        let next = next.and_then(|next| match self.product.held().or(next.held()) {
            Some(why) => Err(why.to_owned()),
            None => Ok(next),
        });
        let next = match next {
            Ok(next) => next,
            Err(why) => {
                self.refuse(why, say);
                return Ok(None);
            }
        };
        if self.product.same(&next) {
            self.builds += 1;
            if self.refused.take().is_some() {
                say(&format!("The {host} window is up to date."));
            }
            return Ok(None);
        }
        let overlaps = next.overlaps();
        let candidate = match overlaps.then(|| open(&next, &mut self.child)).transpose() {
            Ok(opened) => opened,
            Err(why) => {
                self.refuse(why, say);
                return Ok(None);
            }
        };
        // The person can also close the old window while the new one opens.
        let mut ended = closed(&mut self.child)?;
        if ended.is_none() {
            let status = close(&mut self.child, LIMIT)?;
            if status.is_none() {
                say(&format!(
                    "The old {host} window did not end and was stopped. Its last change may be missing."
                ));
            }
            ended = status.filter(|status| !status.success());
        }
        if ended.is_some() {
            if let Some(mut opened) = candidate {
                close(&mut opened, LIMIT)?;
            }
            return Ok(ended);
        }
        match candidate.map_or_else(|| open(&next, &mut self.child), Ok) {
            Ok(replacement) => {
                self.child = replacement;
                self.product = next;
                self.builds += 1;
                self.refused = None;
            }
            Err(why) => {
                self.refuse(why, say);
                self.child = open(&self.product, &mut self.child)?;
            }
        }
        Ok(None)
    }

    /// A terminal's output can itself be a watched file, so say each reason once.
    fn refuse(&mut self, why: String, mut say: impl FnMut(&str)) {
        if self.refused.as_ref() != Some(&why) {
            if let Some(refusal) = contract::budget::host_refusal(&why) {
                say(exact_diag::render(&refusal).trim_end());
            } else {
                say(&why);
            }
        }
        self.refused = Some(why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        fs,
        io::{self, Write},
    };

    const CHILD: &str = "EXACT_STAGE_TEST_CHILD";

    /// The test `name`, started again in place of an app's window.
    fn window(name: &str) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("ops::stage::tests::{name}")])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }

    struct Page<'a>(String, &'a Cell<u32>, PathBuf);

    impl Product for Page<'_> {
        fn launch(&self, _: &Path) -> Result<Child, String> {
            self.1.set(self.1.get() + 1);
            Ok(window(
                "seeded_a_window_closed_during_a_build_ends_the_preview",
            ))
        }
        fn overlaps(&self) -> bool {
            true
        }
        fn same(&self, next: &Self) -> bool {
            self.0 == next.0
        }
        fn read(&self) -> BTreeSet<PathBuf> {
            BTreeSet::from([self.2.clone()])
        }
    }

    #[test]
    fn a_missing_app_pauses_builds_then_closes_the_window() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        let entry = app.join("app.contract");
        fs::create_dir(&app).unwrap();
        fs::write(&entry, "one").unwrap();
        let mut inputs = InputWatch::new(&app);
        inputs.watch_data(|_| Ok(BTreeSet::new()));
        let opened = Cell::new(0);
        let first = Page("one".into(), &opened, entry.clone());
        let build = || {
            Ok(Page(
                fs::read_to_string(&entry).unwrap(),
                &opened,
                entry.clone(),
            ))
        };
        let start = Instant::now();
        let mut times = [0, 59, 60, 119, 120].into_iter();
        let tick = || {
            let second = times.next().expect("the preview should have ended");
            match second {
                0 | 60 => fs::remove_dir_all(&app).unwrap(),
                59 => {
                    fs::create_dir(&app).unwrap();
                    fs::write(&entry, "second").unwrap();
                }
                _ => {}
            }
            start + Duration::from_secs(second)
        };
        let builds = develop_with(&app, "desktop", inputs, first, build, tick).unwrap();
        assert_eq!(times.next(), None);
        assert_eq!((builds, opened.get()), (2, 2));
        assert!(!app.exists());
    }

    #[test]
    fn seeded_a_window_closed_during_a_build_ends_the_preview() {
        if std::env::var_os(CHILD).is_some() {
            io::copy(&mut io::stdin(), &mut io::sink()).unwrap();
            std::process::exit(0);
        }
        let app = tempfile::tempdir().unwrap();
        let entry = app.path().join("app.contract");
        // The watch leaves out hidden files, so only a build can tell of this one.
        let hidden = app.path().join(".depth");
        fs::write(&entry, "one").unwrap();
        let mut inputs = InputWatch::new(app.path());
        inputs.watch_data(|_| Ok(BTreeSet::new()));
        let (opened, replaced) = (Cell::new(0), Cell::new(false));
        let first = Page("one".into(), &opened, hidden.clone());
        let mut shown = Shown {
            child: first.launch(app.path()).unwrap(),
            product: first,
            builds: 1,
            refused: None,
        };
        let mut said = Vec::new();
        let mut save = |text: &str, leave: &str| {
            let file = if text == "hidden" { &hidden } else { &entry };
            fs::write(file, text).unwrap();
            if shown.child.try_wait().unwrap().is_some() {
                shown.child = shown.product.launch(app.path()).unwrap();
            }
            let person = |now, child: &mut Child| {
                if leave == now {
                    close(child, Duration::MAX).unwrap();
                }
            };
            let build = |child: &mut Child| {
                person("build", child);
                if text == "early" && !replaced.replace(true) {
                    fs::write(&entry, "late").unwrap();
                    return Ok(Page("early".into(), &opened, hidden.clone()));
                }
                match fs::read_to_string(file).unwrap().trim() {
                    "budget" => Err(concat!(
                        "app.contract:4:7 [compile-budget] Compilation stopped at phase=expand ",
                        "pass=0 with expansion sites observed=2 limit=1 unit=sites. Reduce repeated content."
                    ).into()),
                    "broken" => Err("app.contract:1:1".into()),
                    text => Ok(Page(text.into(), &opened, hidden.clone())),
                }
            };
            let open = |next: &Page, child: &mut Child| {
                person("open", child);
                next.launch(app.path())
            };
            let say = |line: &str| said.push(line.to_owned());
            let end = shown.follow("Windows", &mut inputs, build, open, say);
            (end.unwrap().is_some(), shown.builds, opened.get())
        };
        assert_eq!(save("budget", ""), (false, 1, 1));
        assert_eq!(save("broken", ""), (false, 1, 1));
        assert_eq!(save("broken ", ""), (false, 1, 1));
        // An edit that leaves the app as it was leaves the window too.
        assert_eq!(save("one", ""), (false, 2, 1));
        assert_eq!(save("second", ""), (false, 3, 2));
        assert_eq!(save("hidden", ""), (false, 4, 3));
        // A save during the build replaces it, so only the window of that save opens.
        assert_eq!(save("early", ""), (false, 5, 4));
        // Identical bytes need no build. A whitespace edit builds the same product.
        assert_eq!(save("late", ""), (false, 5, 4));
        assert_eq!(save("late ", ""), (false, 6, 4));
        assert_eq!(save("three", "build"), (true, 6, 4));
        assert_eq!(save("fourth", "open"), (true, 6, 6));
        assert!(said.remove(0).contains("exact explain compile-budget"));
        assert_eq!(
            said,
            ["app.contract:1:1", "The Windows window is up to date."]
        );
    }

    #[test]
    fn seeded_a_window_that_does_not_end_is_stopped() {
        if std::env::var_os(CHILD).is_some() {
            io::stdout().write_all(b"open\n").unwrap();
            io::stdout().flush().unwrap();
            loop {
                thread::park();
            }
        }
        let mut child = window("seeded_a_window_that_does_not_end_is_stopped");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().ends_with("open")));
        assert!(close(&mut child, Duration::from_millis(1))
            .unwrap()
            .is_none());
        assert!(child.try_wait().unwrap().is_some());
    }
}
