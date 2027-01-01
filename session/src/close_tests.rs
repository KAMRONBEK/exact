use super::*;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread;

const MODE: &str = "EXACT_TEST_CLOSE_WRITER";
const WATCHDOG: Duration = Duration::from_secs(3);
const EXIT_BOUND: Duration = Duration::from_secs(1);

pub(super) fn before_write(stream: &mut UnixStream) {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    println!("close write");
    match mode.as_str() {
        "removed" | "delay" | "detached" | "abort" => thread::sleep(Duration::from_millis(100)),
        "stalled" | "overlong" => fill(stream),
        _ => {}
    }
}

fn fill(stream: &mut UnixStream) {
    // Fill the real socket in the direction the requesting peer never reads.
    stream.set_nonblocking(true).unwrap();
    let bytes = [0; 4096];
    for block in [&bytes[..], &bytes[..1]] {
        let full = (0..4096).any(|_| match stream.write(block) {
            Ok(n) if n > 0 => false,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => true,
            other => panic!("could not fill the socket: {other:?}"),
        });
        assert!(full, "socket did not fill");
    }
    stream.set_nonblocking(false).unwrap();
}

pub(super) fn flushed() {
    if std::env::var_os(MODE).is_some() {
        println!("close flushed");
    }
}

pub(super) fn wait_for_write(
    bound: Duration,
    wait: impl Fn(Duration) -> Result<(), Woke>,
) -> Result<(), Woke> {
    let Ok(mode) = std::env::var(MODE) else {
        return wait(bound);
    };
    if mode == "detached" {
        println!("close wait skipped by seed");
        return Ok(());
    }
    let bound = if mode == "overlong" {
        WATCHDOG * 2
    } else {
        bound
    };
    let measured = || {
        let started = Instant::now();
        let result = wait(bound);
        println!(
            "close wait {result:?} {bound:?} elapsed {:?}",
            started.elapsed()
        );
        result
    };
    let result = measured();
    if mode == "repeated" {
        let _ = measured();
    }
    result
}

fn directory(pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("exact-close-{pid}"))
}

fn run_resident() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let Started::New(handle) =
        start(&directory(std::process::id()), move || core_engine(&app)).unwrap()
    else {
        panic!("the test resident should be new");
    };
    handle.join();
}

struct Resident {
    child: Child,
    dir: PathBuf,
}

impl Resident {
    fn spawn(mode: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "close_tests::close_is_answered_before_the_resident_exits",
                "--nocapture",
                "--quiet",
            ])
            .env(MODE, mode)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let dir = directory(child.id());
        Self { child, dir }
    }

    fn connect(&mut self) -> UnixStream {
        let start = Instant::now();
        loop {
            if let Ok(stream) = UnixStream::connect(socket(&self.dir)) {
                stream.set_read_timeout(Some(WATCHDOG)).unwrap();
                return stream;
            }
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "resident exited before accepting"
            );
            assert!(start.elapsed() < WATCHDOG, "resident did not accept");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn finish(&mut self, bound: Duration) -> Option<String> {
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if start.elapsed() >= bound {
                return None;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let mut stdout = String::new();
        self.child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut stdout)
            .unwrap();
        let status = self.child.wait().unwrap();
        assert!(status.success(), "{status}");
        assert!(!socket(&self.dir).exists());
        Some(stdout)
    }
}

impl Drop for Resident {
    fn drop(&mut self) {
        if self.child.try_wait().unwrap().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_file(socket(&self.dir));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn close_reading(resident: &mut Resident) -> Result<(), String> {
    let mut stream = resident.connect();
    // A refused close must leave this connection usable, with its first sequence intact.
    send(
        &mut stream,
        &Request {
            seq: 2,
            op: Op::Close,
        },
    )
    .unwrap();
    let reply: Reply = api::receive(&mut BufReader::new(&mut stream))
        .unwrap()
        .unwrap();
    assert_eq!(reply.result.unwrap_err().code, Code::OutOfOrder);
    let client = client::Client::over(stream).unwrap();
    assert!(matches!(client.call(Op::Url), Ok(api::Answer::Url(_))));
    assert_eq!(client.checkpoint(), reply.checkpoint);
    match client.call(Op::Close) {
        Ok(api::Answer::Closed(hosts)) if hosts.is_empty() => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

fn idle_connections(resident: &mut Resident, count: usize) -> Vec<client::Client> {
    (1..count)
        .map(|_| {
            let client = client::Client::over(resident.connect()).unwrap();
            assert!(matches!(client.call(Op::Url), Ok(api::Answer::Url(_))));
            client
        })
        .collect()
}

fn check_wait_count(stdout: &str) -> Result<(), usize> {
    match stdout
        .lines()
        .filter(|line| line.starts_with("close wait"))
        .count()
    {
        1 => Ok(()),
        count => Err(count),
    }
}

fn check_work(peers: usize, stdout: &str, wait: &str, flushed: usize) {
    let count = |prefix: &str| {
        stdout
            .lines()
            .filter(|line| line.starts_with(prefix))
            .count()
    };
    assert_eq!(count("close write"), 1, "{stdout}");
    assert_eq!(count("close flushed"), flushed, "{stdout}");
    assert_eq!(check_wait_count(stdout), Ok(()), "{stdout}");
    assert_eq!(count(wait), 1, "{stdout}");
    for line in stdout.lines().filter(|line| line.starts_with("close wait")) {
        println!("{peers} connections, one write, {flushed} flushes, {line}");
    }
}

#[test]
fn close_is_answered_before_the_resident_exits() {
    if std::env::var_os(MODE).is_some() {
        return run_resident();
    }
    for peers in [1, 8] {
        let mut resident = Resident::spawn("delay");
        let _peers = idle_connections(&mut resident, peers);
        assert_eq!(close_reading(&mut resident), Ok(()));
        let stdout = resident.finish(EXIT_BOUND).expect("resident exits");
        check_work(peers, &stdout, "close wait Ok(()) 250ms", 1);
    }
}

#[test]
fn seeded_detached_close_writer_loses_its_reply() {
    let mut resident = Resident::spawn("detached");
    let refused = close_reading(&mut resident).unwrap_err();
    assert!(
        refused.contains("code: Closed") && refused.contains("unexpected end of file"),
        "{refused}"
    );
    let stdout = resident.finish(EXIT_BOUND).expect("resident exits");
    assert!(stdout.contains("close wait skipped by seed"), "{stdout}");
}

fn send_close(resident: &mut Resident) -> UnixStream {
    let mut stream = resident.connect();
    send(
        &mut stream,
        &Request {
            seq: 1,
            op: Op::Close,
        },
    )
    .unwrap();
    stream
}

#[test]
fn a_close_client_that_never_reads_cannot_keep_the_resident_open() {
    for peers in [1, 8] {
        let mut resident = Resident::spawn("stalled");
        let _peers = idle_connections(&mut resident, peers);
        let _unread = send_close(&mut resident);
        let stdout = resident
            .finish(EXIT_BOUND)
            .expect("unread close must time out");
        check_work(peers, &stdout, "close wait Err(Timeout) 250ms", 0);
    }
}

#[test]
fn seeded_overlong_close_wait_keeps_the_resident_open() {
    let mut resident = Resident::spawn("overlong");
    let _unread = send_close(&mut resident);
    assert!(
        resident.finish(EXIT_BOUND).is_none(),
        "the seeded wait must exceed the exit bound"
    );
    assert!(
        !socket(&resident.dir).exists(),
        "the session accepted the close"
    );
}

#[test]
fn seeded_second_close_wait_is_refused_by_the_count() {
    let mut resident = Resident::spawn("repeated");
    assert_eq!(close_reading(&mut resident), Ok(()));
    let stdout = resident.finish(EXIT_BOUND).expect("resident exits");
    assert_eq!(check_wait_count(&stdout), Err(2), "{stdout}");
}

#[test]
fn a_client_that_aborts_its_accepted_close_releases_the_wait() {
    let mut resident = Resident::spawn("abort");
    drop(send_close(&mut resident));
    let stdout = resident.finish(EXIT_BOUND).expect("aborted close must end");
    check_work(1, &stdout, "close wait Err(Disconnected) 250ms", 0);
}

#[test]
fn resident_closes_only_after_a_folder_stays_missing() {
    for remove_app in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        let tree = root.path().join("tree");
        let dir = tree.join("session");
        let away = root.path().join("away");
        std::fs::create_dir(&app).unwrap();
        std::fs::write(
            app.join("app.contract"),
            "component Hello:\n  view:\n    text \"Hello\"\n",
        )
        .unwrap();
        let Started::New(handle) =
            start_app(&dir, &app, Hosts::default(), built_carrier()).unwrap()
        else {
            panic!("fresh session");
        };
        let socket = socket(&dir);
        let client = client::Client::connect(&dir).unwrap();
        let start = Instant::now();
        let check = |seconds| {
            handle
                .inbox
                .send(Msg::CheckFolders(start + Duration::from_secs(seconds)))
                .unwrap();
        };
        let folder = if remove_app { &app } else { &tree };
        std::fs::rename(folder, &away).unwrap();
        check(10);
        client.call(Op::Handles).unwrap();
        std::fs::rename(&away, folder).unwrap();
        check(60);
        client.call(Op::Handles).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        check(70);
        if !remove_app {
            std::fs::rename(&app, &away).unwrap();
            check(90);
        }
        check(129);
        client.call(Op::Handles).unwrap();

        let (tell, answer) = mpsc::channel();
        let wait = Op::Wait {
            host: None,
            until: api::Until::Presented(Some(1000000)),
            within_ms: 120000,
        };
        handle.inbox.send(Msg::Call(1, Ok(wait), tell)).unwrap();
        check(130);
        let refusal = answer.recv_timeout(WATCHDOG).unwrap().result.unwrap_err();
        assert_eq!(refusal.code, Code::Closed);
        assert!(refusal.message.contains("folder"));
        handle.join();
        assert!(!socket.exists());
        assert!(!dir.exists());
        assert!(!app.exists());
    }
}

pub(super) fn remove_before_poll(dir: &Path) -> bool {
    if std::env::var(MODE).as_deref() != Ok("removed") {
        return false;
    }
    assert_eq!(dir, directory(std::process::id()).canonicalize().unwrap());
    std::fs::remove_dir_all(dir).unwrap();
    true
}

#[test]
fn folder_timeout_flushes_the_pending_socket_reply() {
    let mut resident = Resident::spawn("removed");
    let client = client::Client::over(resident.connect()).unwrap();
    let error = client
        .call(Op::Wait {
            host: None,
            until: api::Until::Presented(Some(1000000)),
            within_ms: 120000,
        })
        .unwrap_err();
    assert!(error.message.contains("folder"), "{error:?}");
    resident.finish(EXIT_BOUND).expect("resident exits");
    assert!(!resident.dir.exists());
}

#[test]
fn folder_removal_refuses_handle_waits_before_joining_workers() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("session");
    let app = root.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.contract"),
        "component Hello:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let (started, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    let verify: Verifier = Arc::new(move |_, _, _| {
        started.send(()).unwrap();
        let _ = wait.lock().unwrap().recv_timeout(WATCHDOG * 2);
        api::OpenVerdict {
            result: serde_json::Value::Null,
            text: String::new(),
            findings: vec![],
        }
    });
    let Started::New(session) =
        start_app_verifying(&dir, &app, Hosts::default(), built_carrier(), Some(verify)).unwrap()
    else {
        panic!("fresh session")
    };
    let client = client::Client::connect(&dir).unwrap();
    let api::Answer::Handle(info) = client.call(Op::StartVerify(Default::default())).unwrap()
    else {
        panic!("verify handle")
    };
    ready.recv_timeout(WATCHDOG).unwrap();
    let (tell, answer) = mpsc::channel();
    let op = Op::WaitHandle {
        handle: info.handle,
        within_ms: 120000,
    };
    session.inbox.send(Msg::Call(2, Ok(op), tell)).unwrap();
    std::fs::remove_dir_all(&app).unwrap();
    let now = Instant::now();
    for at in [now, now + Duration::from_secs(60)] {
        session.inbox.send(Msg::CheckFolders(at)).unwrap();
    }
    let reply = answer.recv_timeout(WATCHDOG);
    release.send(()).unwrap();
    session.join();
    let error = reply.unwrap().result.unwrap_err();
    assert_eq!(error.code, Code::Closed);
    assert!(error.message.contains("folder"));
}
