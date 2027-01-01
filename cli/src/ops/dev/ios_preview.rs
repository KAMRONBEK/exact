//! The dev loop owns publication. The compiler sees only one generation at a time.
use super::super::watch::HOLD;
use super::*;
use std::sync::mpsc::{self, Receiver, Sender};

struct Completed {
    #[cfg(test)]
    scan_hits: usize,
    started: SystemTime,
    paths: Vec<PathBuf>,
    revision: Option<IosRevision>,
}

pub(super) struct Worker {
    jobs: Sender<String>,
    results: Receiver<Completed>,
    thread: JoinHandle<()>,
    pub(super) generation: u64,
    busy: bool,
    held: Option<Instant>,
    ready: Option<IosRevision>,
}

impl Worker {
    fn start(app: PathBuf) -> io::Result<Self> {
        let (jobs, requests) = mpsc::channel::<String>();
        let (send, results) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("ios-preview".into())
            .spawn(move || {
                let mut compiler = contract::CompileSession::new();
                let mut scripts = exact_js_ts_build::calls::WatchInputs::default();
                for id in requests {
                    let started = SystemTime::now();
                    let (revision, mut paths) = compiler
                        .observe_source_paths(|compiler| compile_ios_revision(compiler, &app, &id));
                    paths.extend(scripts.paths(&app, false));
                    if send
                        .send(Completed {
                            #[cfg(test)]
                            scan_hits: scripts.app_scan_hits(),
                            started,
                            paths,
                            revision,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            jobs,
            results,
            thread,
            generation: 0,
            busy: false,
            held: None,
            ready: None,
        })
    }

    pub(super) fn stop(self) {
        drop(self.jobs);
        let _ = self.thread.join();
    }
}

impl DevServer {
    /// Register imports before the scan so a save during compilation can invalidate the result.
    pub fn collect_ios(&mut self, inputs: &mut InputWatch) {
        let Some(worker) = &mut self.ios else { return };
        if !worker.busy {
            return;
        }
        match worker.results.try_recv() {
            Ok(done) => self.receive_ios(inputs, done),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                eprintln!(
                    "exact dev: iOS compiler stopped. Restart the server to resume previews."
                );
                self.stop_ios();
                self.ios_enabled = false;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn wait_ios(&mut self, inputs: &mut InputWatch) {
        self.wait_ios_after(inputs, |_| {});
    }

    #[cfg(test)]
    pub(super) fn wait_ios_after(
        &mut self,
        inputs: &mut InputWatch,
        edit: impl FnOnce(&mut InputWatch),
    ) {
        let Some(worker) = self.ios.as_ref().filter(|worker| worker.busy) else {
            return;
        };
        let done = worker
            .results
            .recv_timeout(Duration::from_secs(90))
            .unwrap();
        edit(inputs);
        self.receive_ios(inputs, done);
    }

    fn receive_ios(&mut self, inputs: &mut InputWatch, done: Completed) {
        let worker = self.ios.as_mut().unwrap();
        worker.busy = false;
        if worker.generation != 0 {
            inputs.observe_preview(done.paths, done.revision.is_some(), done.started);
            worker.ready = done.revision;
        }
    }

    pub(super) fn stop_ios(&mut self) {
        if let Some(worker) = self.ios.take() {
            worker.stop();
        }
    }

    /// A refused variant stays suspended until a successful web build enables it again.
    pub fn advance_ios(&mut self, admitted: bool) {
        if !admitted {
            self.ios_enabled = false;
        }
        self.advance_ios_at(Instant::now());
    }

    pub(super) fn advance_ios_at(&mut self, now: Instant) {
        if !self.ios_enabled {
            if let Some(worker) = &mut self.ios {
                // An outstanding result from before a refusal cannot cross a recovery.
                worker.generation = 0;
                worker.ready = None;
                worker.held = None;
            }
            return;
        }
        if !self
            .state
            .ios_requested
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            return;
        }
        if self.ios.is_none() {
            match Worker::start(self.app.clone()) {
                Ok(worker) => self.ios = Some(Box::new(worker)),
                Err(err) => {
                    eprintln!("exact dev: cannot start iOS compiler ({err}). Restart the server to retry.");
                    self.ios_enabled = false;
                    return;
                }
            }
        }
        let worker = self.ios.as_mut().unwrap();
        if worker.busy {
            return;
        }
        let newer = worker.generation != self.generation;
        let ready = worker.ready.take();
        if newer {
            worker.generation = self.generation;
            worker.busy = true;
            let _ = worker
                .jobs
                .send(format!("{}-{}", self.run_id, self.generation));
            if ready.is_none() {
                return;
            }
            // A single compiler finishes in order. After the limit, show its latest
            // complete result while the queued save builds.
            let since = *worker.held.get_or_insert(now);
            if now.duration_since(since) < HOLD {
                return;
            }
        }
        worker.held = None;
        if let Some(ios) = ready {
            let mut active = self.state.active.lock().unwrap();
            let revisions = &mut Arc::make_mut(&mut active).ios_revisions;
            if (!newer && self.force_ios)
                || revisions.last().is_none_or(|prev| {
                    prev.plan != ios.plan || prev.ibc != ios.ibc || prev.sites != ios.sites
                })
            {
                revisions.push(Arc::new(ios));
                if revisions.len() > 4 {
                    revisions.remove(0);
                }
                self.state.changed.notify_all();
            }
        }
    }
}

pub(super) fn compile_ios_revision(
    compiler: &mut contract::CompileSession,
    app: &Path,
    revision: &str,
) -> Option<IosRevision> {
    let app_dir = app.canonicalize().ok()?;
    let entry = app_dir.join("app.contract");
    match compiler.compile_path_ported_for_target(&entry, "ios") {
        Ok(contract::PortCompiled::Ordinary(ios_plan, ios_map)) => {
            let (ios_plan, ios_map) =
                exact_apple_tool::build::admit_ios_revision(&entry, ios_plan, ios_map)
                    .inspect_err(|err| {
                        eprintln!("exact dev: skipped iOS revision {revision} ({err})")
                    })
                    .ok()?;
            let plan = ios_plan.encode();
            let sites = ios_map
                .development_table(&plan, &app_dir)
                .inspect_err(|err| eprintln!("exact dev: skipped iOS revision {revision} ({err})"))
                .ok()?;
            match exact_apple_tool::build::resolve_app_bytecode(
                &app_dir, &ios_plan, &ios_map, true, false,
            ) {
                Ok(ibc) => Some(IosRevision {
                    revision: revision.to_owned(),
                    plan,
                    sites,
                    ibc,
                }),
                Err(err) => {
                    eprintln!("exact dev: skipped iOS revision {revision} ({err})");
                    None
                }
            }
        }
        Ok(_) => None,
        Err(errs) => {
            eprintln!(
                "exact dev: skipped iOS revision {revision} ({} errors)",
                errs.len()
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECLARED: &str = r#"{"app":{"id":"org.example.edits","name":"Edits"},"variants":{"test":{"idSuffix":".test","name":"Test"}}}"#;

    #[test]
    fn ios_worker_reuses_the_entry_scan_when_an_import_changes() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().canonicalize().unwrap();
        fs::write(app.join("app.ts"), "import './word';").unwrap();
        // Even after a failed Contract compile, the worker watches the imports for a repair.
        let worker = Worker::start(app.clone()).unwrap();
        for (value, hits) in [("1", 0), ("2", 1)] {
            fs::write(app.join("word.ts"), format!("export const n = {value};")).unwrap();
            worker.jobs.send(value.into()).unwrap();
            let done = worker
                .results
                .recv_timeout(Duration::from_secs(30))
                .unwrap();
            assert!(done.paths.contains(&app.join("word.ts")));
            assert_eq!(done.scan_hits, hits);
        }
        worker.stop();
    }

    #[test]
    fn ios_activation_from_environment() {
        const CHILD: &str = "EXACT_TEST_IOS_MODE";
        let Ok(mode) = std::env::var(CHILD) else {
            for mode in ["", "unknown", "on-demand", "1"] {
                let mut command = std::process::Command::new(std::env::current_exe().unwrap());
                command
                    .arg("ios_activation_from_environment")
                    .env(CHILD, mode)
                    .env_remove("EXACT_DEV_EMIT_IOS");
                if !mode.is_empty() {
                    command.env("EXACT_DEV_EMIT_IOS", mode);
                }
                let output = command.output().unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(
                    output.status.success() && stdout.contains("1 passed"),
                    "{mode:?}: {stdout}"
                );
            }
            return;
        };
        let app = tempfile::tempdir().unwrap();
        fs::write(app.path().join("app.json"), DECLARED).unwrap();
        fs::write(
            app.path().join("app.contract"),
            "component App:\n  view:\n    text \"Start\"\n",
        )
        .unwrap();
        let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
        let built = server.initial_build();
        assert!(built.passed, "{}", built.summary);
        assert_eq!(server.ios.is_some(), mode == "1");
        if mode == "1" {
            return;
        }
        let poll = |port| {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            let (status, _, body) = super::super::super::dev_tests::http_request(
                stream,
                "GET",
                "/__exact_dev/ios/version?old",
                "",
            );
            assert_eq!(status, 200);
            assert!(body.is_empty());
        };
        if mode == "on-demand" {
            fs::write(app.path().join("exact-preview.x.mjs"), "previewPaths").unwrap();
            server.serve_previews(app.path()).unwrap();
            poll(server.preview_port.unwrap());
            server.advance_ios(true);
            assert!(server.ios.is_none());
        }
        poll(server.port());
        server.advance_ios(true);
        assert_eq!(server.ios.is_some(), mode == "on-demand");
    }

    fn preview(app: &Path) -> (DevServer, InputWatch) {
        fs::write(app.join("app.json"), DECLARED).unwrap();
        fs::write(
            app.join("app.contract"),
            "use Card from \"./card.contract\" by platform\ncomponent App:\n  view:\n    Card()\n",
        )
        .unwrap();
        for file in ["card.contract", "card.ios.contract"] {
            fs::write(
                app.join(file),
                "component Card:\n  view:\n    text \"Start\"\n",
            )
            .unwrap();
        }
        let mut server =
            DevServer::bind_with_ios(app.into(), Some(0), false, false, Some("1")).unwrap();
        let built = server.refresh();
        assert!(built.passed, "{}", built.summary);
        server.advance_ios(true);
        (server, InputWatch::new(app))
    }

    #[test]
    fn ios_progresses_during_continuous_saves() {
        let app = tempfile::tempdir().unwrap();
        let (mut server, mut inputs) = preview(app.path());
        let start = Instant::now();
        for second in 0..=2 {
            let edit = format!("component Card:\n  view:\n    text \"Save {second}\"\n");
            server.wait_ios_after(&mut inputs, |_| {
                fs::write(app.path().join("card.contract"), edit).unwrap();
            });
            assert!(server.refresh().passed);
            server.advance_ios_at(start + Duration::from_secs(second));
            let active = server.state.active.lock().unwrap();
            assert_eq!(active.ios_revisions.len(), usize::from(second == 2));
        }
        assert_eq!(server.ios.as_ref().unwrap().generation, 4);
    }

    #[test]
    fn ios_refuses_pending_publication_until_variant_returns() {
        let app = tempfile::tempdir().unwrap();
        let (mut server, mut inputs) = preview(app.path());
        server.wait_ios(&mut inputs);
        let manifest = app.path().join("app.json");
        fs::write(
            &manifest,
            r#"{"app":{"id":"org.example.edits","name":"Edits"}}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let admitted = inputs.rebuild_variant(
                false,
                || Some("test".into()),
                |_| panic!("undeclared variant rebuilt"),
            );
            server.advance_ios(admitted);
            assert!(server.state.active.lock().unwrap().ios_revisions.is_empty());
        }
        fs::write(manifest, DECLARED).unwrap();
        let admitted = inputs.rebuild_variant(
            false,
            || Some("test".into()),
            |_| assert!(server.refresh().passed),
        );
        server.advance_ios(admitted);
        server.wait_ios(&mut inputs);
        server.advance_ios(true);
        assert_eq!(
            server.state.active.lock().unwrap().version(true),
            format!("{}-2", server.run_id)
        );
    }
}
