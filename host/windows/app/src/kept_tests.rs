use super::*;
use exact_kept_store::Records;
use exact_windows::{Display, Http, Input, Program, Targets};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

#[allow(dead_code)]
#[path = "../../../linux/src/http_tests.rs"]
mod http_tests;
use http_tests::{caught_fault, Server};

const WAIT: Duration = Duration::from_secs(20);

fn source(server: &str) -> String {
    format!(
        r#"api shop:
  url "{server}"
  source buy(item: string) -> number:
    post "/orders/{{operation}}"
    header "Idempotency-Key" "{{operation}}"
    body json
component App:
  state problem = ""
  mutation bought as shape number
    keep 5m
    on failed(e):
      problem = e.code
  action buy:
    send bought = shop.buy("ticket")
  view:
    column:
      button "Buy" testId="buy" press=buy
      text `${{bought ?? 0}}` testId="order"
      text (operation(bought)?.id ?? "") testId="id"
      text (pending(bought) ? "pending" : "") testId="pending"
      text problem testId="problem"
      text (operation(bought)?.state ?? "") testId="state"
"#
    )
}

struct Home {
    disk: tempfile::TempDir,
    app: App,
    data: PathBuf,
}
impl Home {
    fn new() -> Self {
        let disk = tempfile::tempdir().unwrap();
        let suffix: String = disk
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let app = App {
            id: format!("test.exact.kept{suffix}"),
            ..Default::default()
        };
        #[cfg(windows)]
        let data = folder(&app).unwrap();
        #[cfg(not(windows))]
        let data = app.data_dir(disk.path());
        Self { disk, app, data }
    }
    fn operations(&self) -> PathBuf {
        self.data.join("state/operations")
    }
    fn start(&self, server: &Server, mode: &str, seed: &str) -> Process {
        Process::start(self, server, mode, seed)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        if self.data.exists() {
            std::fs::remove_dir_all(&self.data).unwrap();
        }
    }
}

struct Process {
    child: Child,
    lines: mpsc::Receiver<String>,
    reader: Option<std::thread::JoinHandle<()>>,
    trace: Vec<String>,
    ended: bool,
}
impl Process {
    fn start(home: &Home, server: &Server, mode: &str, seed: &str) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        #[cfg(not(windows))]
        command.env("LOCALAPPDATA", home.disk.path());
        let mut child = command
            .args(["--exact", "kept_tests::child", "--nocapture"])
            .env("EXACT_WINDOWS_KEPT_HOME", home.disk.path())
            .env("EXACT_WINDOWS_KEPT_ID", &home.app.id)
            .env("EXACT_WINDOWS_KEPT_MODE", mode)
            .env("EXACT_WINDOWS_KEPT_SEED", seed)
            .env("EXACT_WINDOWS_KEPT_SERVER", server.url(""))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if let Ok(line) = line {
                    if send.send(line).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            child,
            lines,
            reader: Some(reader),
            trace: Vec::new(),
            ended: false,
        }
    }
    fn line(&mut self, prefix: &str) -> String {
        let end = Instant::now() + WAIT;
        loop {
            let line = self
                .lines
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| {
                    panic!(
                        "child {}: {prefix}: {e}; trace={:?}; status={:?}",
                        self.child.id(),
                        self.trace,
                        self.child.try_wait()
                    )
                });
            self.trace.push(line.clone());
            if let Some(value) = line.strip_prefix(prefix) {
                return value.into();
            }
        }
    }
    fn kill(&mut self) {
        // Child::kill uses TerminateProcess on Windows. No destructor saves the record.
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
        self.ended = true;
        self.reader.take().unwrap().join().unwrap();
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if !self.ended {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if std::thread::panicking() {
            self.trace.extend(self.lines.try_iter());
            eprintln!("child {}: {:?}", self.child.id(), self.trace);
        }
    }
}

fn emit(text: &str) {
    println!("kept:{text}");
    std::io::stdout().flush().unwrap();
}

// This boundary stops after the engine has saved its mark and before the ordinary sender runs.
struct BeforeWire {
    _http: Box<dyn Http>,
    operations: PathBuf,
}
impl Http for BeforeWire {
    fn submit(
        &mut self,
        work: &exact_engine_api::Work<exact_core_engine::Capability>,
        _: exact_linux::HttpAnswer,
    ) {
        let id = work.url.rsplit('/').next().unwrap();
        let text = std::fs::read_to_string(self.operations.join(id)).unwrap();
        let record = exact_kept::decode(&text).unwrap();
        assert_eq!(record.id, id);
        assert!(record.may_have);
        assert!(work
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("Idempotency-Key") && value == id));
        emit(&format!("saved {id}"));
        loop {
            std::thread::park();
        }
    }
}

struct Provider {
    page: Standard,
    before_wire: bool,
    operations: PathBuf,
}
impl Calls for Provider {
    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        self.page.call(source, args, answer);
    }
}
impl Sources for Provider {
    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;
    fn answers_http(&self, plan: &Plan) -> bool {
        self.page.answers_http(plan)
    }
    fn kept_folder(&self) -> Result<PathBuf, String> {
        Ok(self.operations.clone())
    }
    fn http(
        &self,
        plan: &Plan,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Option<Box<dyn Http>>, String> {
        let http = self.page.http(plan, wake)?.unwrap();
        Ok(Some(if self.before_wire {
            Box::new(BeforeWire {
                _http: http,
                operations: self.operations.clone(),
            })
        } else {
            http
        }))
    }
}

// The faulty store writes the same files but takes no lease.
struct Unlocked {
    folder: PathBuf,
    random: exact_kept_store::Memory,
}
impl Records for Unlocked {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        std::fs::read_dir(&self.folder)?
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let id = entry.file_name().to_str()?.to_owned();
                (id.len() == 36)
                    .then(|| std::fs::read_to_string(entry.path()).map(|text| (id, text)))
            })
            .collect()
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        std::fs::write(self.folder.join(id), text)
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        match std::fs::remove_file(self.folder.join(id)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.random.random()
    }
}

fn tick(display: &mut Display<Provider>) {
    display.dispatch(Input::Tick, |frame, _| Ok(frame)).unwrap();
}

#[test]
fn child() {
    let Some(home) = std::env::var_os("EXACT_WINDOWS_KEPT_HOME") else {
        return;
    };
    let mode = std::env::var("EXACT_WINDOWS_KEPT_MODE").unwrap();
    let seed = std::env::var("EXACT_WINDOWS_KEPT_SEED").unwrap();
    let app = App {
        id: std::env::var("EXACT_WINDOWS_KEPT_ID").unwrap(),
        ..Default::default()
    };
    let plan = contract::compile(&source(
        &std::env::var("EXACT_WINDOWS_KEPT_SERVER").unwrap(),
    ))
    .unwrap();
    let runner = exact_windows_api::admit(&plan, &app).unwrap();
    let package =
        exact_windows_api::encode(&app, &plan, &exact_windows_api::Art::default()).unwrap();
    let (_, plan, mut page) = check(&package, runner).unwrap();
    let data = folder(&app).unwrap();
    if let Ok(Some(folder)) = saved::Folder::open(data.join("state")) {
        page.keep(folder, |why| panic!("unexpected form warning: {why}"))
            .unwrap();
    }
    let lasting = page.kept_folder().unwrap();
    assert_eq!(lasting, data.join("state/operations"));
    let operations = if seed == "temporary" {
        PathBuf::from(home).join(format!("temporary-{}", std::process::id()))
    } else {
        lasting
    };
    let calls = Provider {
        page,
        before_wire: mode == "saved",
        operations: operations.clone(),
    };
    let program = Program::admit_with(plan, "/", &calls).unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut display = Display::start(
        &program,
        calls,
        (400, 480),
        96,
        Targets::default(),
        move || {
            let _ = wake.send(());
        },
    )
    .unwrap();
    if seed == "no-lock" {
        program.app().set_kept_store(Box::new(Unlocked {
            folder: operations,
            random: exact_kept_store::Memory::new(71),
        }));
    }
    let origin = Instant::now();
    display
        .host
        .lend_clock(Box::new(move || origin.elapsed().as_secs_f64() * 1000.))
        .unwrap();
    let until = Instant::now() + WAIT;
    while display.host.surface_engine().kept_storage_waits() {
        assert!(Instant::now() < until, "storage did not open");
        let _ = wakes.recv_timeout(Duration::from_millis(100));
        tick(&mut display);
    }
    emit("ready");
    if mode != "inspect" {
        display
            .host
            .press(display.host.find("buy").unwrap())
            .unwrap();
    }
    loop {
        tick(&mut display);
        let id = display.host.text("id").unwrap_or_default();
        let problem = display.host.text("problem").unwrap_or_default();
        let pending = display.host.text("pending").unwrap_or_default();
        if !display.host.surface_engine().kept_storage_waits() && pending.is_empty() {
            let value = if problem.is_empty() {
                display.host.text("order").unwrap()
            } else {
                problem
            };
            emit(&format!("terminal {value}"));
            loop {
                std::thread::park();
            }
        }
        assert!(
            Instant::now() < until,
            "order did not settle: {id}, {problem}, {pending}"
        );
        let now = origin.elapsed().as_secs_f64() * 1000.;
        let wait = display.host.deadline().map_or(WAIT, |at| {
            Duration::from_secs_f64(((at - now).max(0.) / 1000.).min(20.))
        });
        let _ = wakes.recv_timeout(wait.min(until.saturating_duration_since(Instant::now())));
        display
            .host
            .wake(origin.elapsed().as_secs_f64() * 1000.)
            .unwrap();
    }
}

fn recover(mode: &str, seed: &str) {
    let home = Home::new();
    let server = Server::open();
    let mut first = home.start(&server, mode, seed);
    first.line("kept:ready");
    let id = if mode == "saved" {
        first.line("kept:saved ")
    } else {
        server.next_order()
    };
    first.kill();
    let before = server.order_attempts().len();
    if mode == "saved" {
        assert_eq!(before, 0, "bytes left before the first process ended");
    }
    let mut next = home.start(&server, "inspect", seed);
    let shown = next.line("kept:terminal ");
    assert_eq!(shown, "1", "the relaunched page must show the answer");
    next.kill();
    let attempts = server.order_attempts();
    assert!(
        attempts.len() > before,
        "the new process did not settle the saved request"
    );
    assert!(
        attempts.iter().all(|seen| seen == &id),
        "more than one order: {attempts:?}"
    );
    assert!(home.operations().join(&id).is_file());
}

#[test]
fn killed_after_the_server_applies_the_order_recovers_one_id() {
    recover("submit", "");
}
#[test]
fn killed_after_save_before_any_byte_recovers_one_id() {
    recover("saved", "");
}
#[test]
fn a_temporary_folder_loses_the_operation_and_is_caught() {
    caught_fault("temporary operations folder", || {
        recover("saved", "temporary")
    });
}

#[test]
fn an_unwritable_folder_reports_storage_and_sends_nothing() {
    let home = Home::new();
    let server = Server::open();
    std::fs::create_dir_all(home.data.join("state")).unwrap();
    std::fs::write(home.operations(), b"not a directory").unwrap();
    let mut child = home.start(&server, "submit", "");
    assert!(child.line("kept:terminal ").eq("storage"));
    child.kill();
    assert!(server.order_attempts().is_empty());
}

fn second_process(seed: &str) {
    let home = Home::new();
    let server = Server::open();
    let mut first = home.start(&server, "saved", "");
    first.line("kept:saved ");
    let mut next = home.start(&server, "submit", seed);
    let result = next.line("kept:terminal ");
    assert!(
        result.eq("storage"),
        "second process sends nothing: {result}"
    );
    next.kill();
    assert!(first.child.try_wait().unwrap().is_none());
    first.kill();
    assert!(server.order_attempts().is_empty());
}
#[test]
fn the_second_process_cannot_send_and_an_ignored_lock_is_caught() {
    second_process("");
    caught_fault("folder lease ignored", || second_process("no-lock"));
}

#[test]
fn kept_folders_use_local_app_data_for_release_and_development() {
    #[cfg(not(windows))]
    if std::env::var_os("EXACT_WINDOWS_FOLDER_TEST").is_none() {
        let local = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kept_tests::kept_folders_use_local_app_data_for_release_and_development",
                "--nocapture",
            ])
            .env("LOCALAPPDATA", local.path())
            .env("EXACT_WINDOWS_FOLDER_TEST", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    for (dev, space) in [(false, "apps"), (true, "dev")] {
        let mut page = Standard::default();
        page.app = Some(App {
            id: "test.exact.orders".into(),
            dev,
            ..Default::default()
        });
        let expected = local
            .join("Exact")
            .join(space)
            .join("test.exact.orders/state/operations");
        assert_eq!(page.kept_folder().unwrap(), expected, "dev={dev}");
        assert_eq!(
            page.kept_folder().unwrap(),
            expected,
            "a reload keeps its folder"
        );
    }
}

#[test]
fn a_plan_without_kept_mutations_never_asks_for_a_folder() {
    struct NoFolder;
    impl Calls for NoFolder {
        fn call(&mut self, _: &str, _: &[Value], _: Answer) {
            panic!("no app call");
        }
    }
    impl Sources for NoFolder {
        const NAMES: &'static [&'static str] = &[];
        fn kept_folder(&self) -> Result<PathBuf, String> {
            panic!("unused kept folder");
        }
    }
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert!(!plan.has_kept_mutations());
    Display::with_calls(plan, NoFolder, (200, 100), 96, || {}).unwrap();
}

fn resume_clock(resumed: bool) {
    use std::sync::atomic::{AtomicI64, Ordering};
    let home = Home::new();
    let server = Server::open();
    let plan = contract::compile(&source(&server.url(""))).unwrap();
    let runner = exact_windows_api::admit(&plan, &home.app).unwrap();
    let bytes =
        exact_windows_api::encode(&home.app, &plan, &exact_windows_api::Art::default()).unwrap();
    let (_, plan, mut page) = check(&bytes, runner).unwrap();
    page.keep(
        saved::Folder::open(home.data.join("state"))
            .unwrap()
            .unwrap(),
        |_| {},
    )
    .unwrap();
    let operations = page.kept_folder().unwrap();
    let calls = Provider {
        page,
        before_wire: false,
        operations,
    };
    let program = Program::admit_with(plan, "/", &calls).unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut display = Display::start(
        &program,
        calls,
        (400, 480),
        96,
        Targets::default(),
        move || {
            let _ = wake.send(());
        },
    )
    .unwrap();
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let sample = clock.clone();
    display
        .host
        .surface_engine()
        .set_kept_clock(Box::new(move || sample.load(Ordering::Relaxed)));
    let until = |display: &mut Display<Provider>, done: fn(&mut Display<Provider>) -> bool| {
        let end = Instant::now() + WAIT;
        loop {
            tick(display);
            if done(display) {
                break;
            }
            assert!(Instant::now() < end, "clock check did not settle");
            let _ = wakes.recv_timeout(Duration::from_millis(100));
        }
    };
    until(&mut display, |d| {
        !d.host.surface_engine().kept_storage_waits()
    });
    display
        .host
        .press(display.host.find("buy").unwrap())
        .unwrap();
    until(&mut display, |d| {
        d.host.text("state").as_deref() == Some("checking")
            && !d.host.surface_engine().kept_storage_waits()
    });
    clock.fetch_add(300_001, Ordering::Relaxed);
    if resumed {
        display.dispatch(Input::Tick, |frame, _| Ok(frame)).unwrap();
        until(&mut display, |d| {
            !d.host.surface_engine().kept_storage_waits()
        });
    }
    assert_eq!(
        display.host.text("state").as_deref(),
        Some("lost"),
        "resume must sample wall time before the retry timer fires"
    );
    drop(display);
    assert_eq!(server.order_attempts().len(), 1);
}

#[test]
fn resume_samples_time_at_once_and_a_missing_wake_is_caught() {
    resume_clock(true);
    caught_fault("resume without a wake", || resume_clock(false));
}

#[test]
fn two_windows_keep_one_store_and_share_the_answer() {
    let home = Home::new();
    let server = Server::open();
    let plan = contract::compile(&source(&server.url(""))).unwrap();
    let runner = exact_windows_api::admit(&plan, &home.app).unwrap();
    let package =
        exact_windows_api::encode(&home.app, &plan, &exact_windows_api::Art::default()).unwrap();
    let (_, plan, mut page) = check(&package, runner).unwrap();
    page.keep(
        saved::Folder::open(home.data.join("state"))
            .unwrap()
            .unwrap(),
        |_| {},
    )
    .unwrap();
    let operations = page.kept_folder().unwrap();
    let calls = Provider {
        page,
        before_wire: false,
        operations,
    };
    let program = Program::admit_with(plan, "/", &calls).unwrap();
    let (wake, wakes) = mpsc::channel();
    let mut first = Display::start(
        &program,
        calls,
        (400, 480),
        96,
        Targets::default(),
        move || {
            let _ = wake.send(());
        },
    )
    .unwrap();
    let origin = Instant::now();
    first
        .host
        .lend_clock(Box::new(move || origin.elapsed().as_secs_f64() * 1000.))
        .unwrap();
    let end = Instant::now() + WAIT;
    loop {
        tick(&mut first);
        if !first.host.surface_engine().kept_storage_waits() {
            break;
        }
        assert!(Instant::now() < end);
        let _ = wakes.recv_timeout(Duration::from_millis(100));
    }
    first.host.press(first.host.find("buy").unwrap()).unwrap();
    loop {
        first
            .host
            .wake(origin.elapsed().as_secs_f64() * 1000.)
            .unwrap();
        tick(&mut first);
        if first.host.text("order").as_deref() == Some("1")
            && !first.host.surface_engine().kept_storage_waits()
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "the first window did not hear its answer"
        );
        let _ = wakes.recv_timeout(Duration::from_millis(100));
    }
    let (_, _, page) = check(&package, runner).unwrap();
    let invalid = home.data.join("not-a-folder");
    std::fs::write(&invalid, b"unavailable").unwrap();
    let calls = Provider {
        page,
        before_wire: false,
        operations: invalid,
    };
    let mut second =
        Display::start(&program, calls, (400, 480), 96, Targets::default(), || {}).unwrap();
    tick(&mut first);
    tick(&mut second);
    assert_eq!(second.host.text("order").as_deref(), Some("1"));
    let attempts = server.order_attempts();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], attempts[1]);
}
