use super::{adb, run, tools};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

const PACKAGE: &str = "dev.exact.kept.process";
const PORT: &str = "tcp:47981";
const FOLDER: &str = "no_backup/operations-development";

struct Installed;
impl Drop for Installed {
    fn drop(&mut self) {
        let _ = adb().args(["shell", "am", "force-stop", PACKAGE]).output();
        let _ = adb().args(["uninstall", PACKAGE]).output();
        let _ = adb().args(["reverse", "--remove", PORT]).output();
    }
}

struct Server {
    port: u16,
    answer: Arc<AtomicBool>,
    ids: Arc<Mutex<BTreeSet<String>>>,
    calls: mpsc::Receiver<String>,
    stop: mpsc::Sender<()>,
    worker: Option<std::thread::JoinHandle<()>>,
}

fn order(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if !line.ends_with("\r\n") {
        return None;
    }
    assert_eq!(line, "POST /orders HTTP/1.1\r\n");
    let (mut id, mut length) = (None, 0);
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        if !line.ends_with("\r\n") {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("Idempotency-Key") {
                id = Some(value.trim().to_owned());
            }
            if key.eq_ignore_ascii_case("Content-Length") {
                length = value.trim().parse().unwrap();
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    assert_eq!(body, br#"{"item":"ticket"}"#);
    Some(id.expect("one id accompanies every order"))
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let answer = Arc::new(AtomicBool::new(false));
        let ids = Arc::new(Mutex::new(BTreeSet::new()));
        let (sent, calls) = mpsc::channel();
        let (stop, stopping) = mpsc::channel();
        let (reply, orders) = (answer.clone(), ids.clone());
        let worker = std::thread::spawn(move || {
            loop {
                let (mut stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if stopping.recv_timeout(Duration::from_millis(50)).is_ok() {
                            break;
                        }
                        continue;
                    }
                    Err(e) => panic!("accept: {e}"),
                };
                // On macOS the connection inherits the listener's mode, and a read would not wait.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let Some(id) = order(&stream) else {
                    continue;
                };
                orders.lock().unwrap().insert(id.clone());
                if reply.load(Ordering::SeqCst) {
                    let body = format!("\"order:{id}\"");
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
                // Like writes_once, finish the work and close without answering.
                drop(stream);
                let _ = sent.send(id);
            }
        });
        Self {
            port,
            answer,
            ids,
            calls,
            stop,
            worker: Some(worker),
        }
    }

    fn connect(&self) {
        run(adb().args(["reverse", PORT, &format!("tcp:{}", self.port)]));
    }

    fn finish(mut self) -> BTreeSet<String> {
        self.stop.send(()).unwrap();
        self.worker.take().unwrap().join().unwrap();
        self.ids.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.stop.send(());
            let ended = worker.join();
            if !std::thread::panicking() {
                ended.unwrap();
            }
        }
    }
}

fn shell(args: &[&str]) -> String {
    run(adb().arg("shell").args(args))
}
fn private(command: &str) -> String {
    shell(&["run-as", PACKAGE, "sh", "-c", &format!("'{command}'")])
}

#[track_caller]
fn until(label: &str, mut ready: impl FnMut() -> bool) {
    let bound = Instant::now() + Duration::from_secs(40);
    loop {
        if ready() {
            return;
        }
        assert!(Instant::now() < bound, "{label}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn launch() -> String {
    shell(&[
        "am",
        "start",
        "-W",
        "-n",
        &format!("{PACKAGE}/exact.android.ExactActivity"),
    ]);
    until("the app never presents Ready", || {
        screen().contains("Ready")
    });
    let pid = shell(&["pidof", PACKAGE]).trim().to_owned();
    assert!(pid.parse::<u32>().is_ok(), "one app process: {pid}");
    pid
}

fn screen() -> String {
    shell(&["dumpsys", "activity", PACKAGE])
}
fn press(id: &str) {
    // "background" is the app's word for a press it did not deliver: its window has no
    // focus yet.
    let mut shown = String::new();
    until("the app never comes to the front", || {
        shown = shell(&["dumpsys", "activity", PACKAGE, "press", id]);
        !shown.contains("press background")
    });
    assert!(shown.contains("press done"), "{shown}");
}

/// The record writes each of its texts in hexadecimal.
#[track_caller]
fn holds(id: &str) {
    let text = private(&format!("cat {FOLDER}/{id}"));
    let hex: String = id.bytes().map(|byte| format!("{byte:02x}")).collect();
    assert!(
        text.lines().any(|line| line == format!("id={hex}")),
        "{text}"
    );
}
fn record() -> String {
    let mut found = None;
    until("the order never reaches its lasting folder", || {
        let files = private(&format!("ls {FOLDER}"));
        found = files
            .lines()
            .find(|line| line.len() == 36)
            .map(str::to_owned);
        found.is_some()
    });
    let id = found.unwrap();
    holds(&id);
    id
}

fn kill(pid: &str, method: &str) {
    match method {
        "out-of-memory" => press("fill"),
        "force-stop" => {
            shell(&["am", "force-stop", PACKAGE]);
        }
        "kill-9" => {
            shell(&["run-as", PACKAGE, "kill", "-9", pid]);
        }
        "am-kill" => {
            shell(&["input", "keyevent", "KEYCODE_HOME"]);
            until("the app stays in front", || {
                shell(&["dumpsys", "activity", "activities"])
                    .lines()
                    .any(|line| {
                        // Android 10 names it mResumedActivity.
                        (line.contains("topResumedActivity") || line.contains("mResumedActivity"))
                            && line.contains("ActivityRecord")
                            && !line.contains(PACKAGE)
                    })
            });
        }
        _ => unreachable!(),
    }
    until("the process survives the kill", || {
        if method == "am-kill" {
            // It ends only a process that Android already counts as in the background.
            shell(&["am", "kill", PACKAGE]);
        }
        let out = adb().args(["shell", "pidof", PACKAGE]).output().unwrap();
        out.stdout.is_empty()
    });
    if method == "out-of-memory" {
        if super::android_level() < 30 {
            // Android 10 keeps no record. `am_kill` lists the kills that are not for want of memory.
            let killed = format!("Process {pid} exited due to signal 9 ");
            until("the system does not end the app for its memory", || {
                shell(&["logcat", "-d", "-s", "Zygote:I"]).contains(&killed)
            });
            let events = shell(&["logcat", "-d", "-b", "events", "-s", "am_kill:I"]);
            assert!(!events.contains(&format!("[0,{pid},")), "{events}");
            println!("{killed}");
            return;
        }
        // Android records a kill by its own daemon as LOW_MEMORY, and one by the kernel as signal 9.
        let mut end = String::new();
        until("Android records no end for want of memory", || {
            let ends = shell(&["dumpsys", "activity", "exit-info", PACKAGE]);
            let record = ends
                .lines()
                .skip_while(|line| !line.contains(&format!(" pid={pid} ")));
            end = record
                .skip(1)
                .take(2)
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ");
            end.contains("(LOW_MEMORY)") || end.contains("status=9 ")
        });
        println!("{end}");
    }
    println!("{method} ended PID {pid}");
}

#[test]
#[ignore = "builds and kills the real Android app on rel-droid"]
fn a_kept_order_survives_process_death() {
    super::require_http_engine();
    let name = run(adb().args(["emu", "avd", "name"]));
    assert!(
        name.lines().any(|line| line == "rel-droid"),
        "use only rel-droid: {name}"
    );
    if shell(&["getprop", "sys.boot_completed"]).trim() != "1" {
        tools::unavailable("rel-droid is not booted");
    }
    // A system dialog about another app would keep the focus.
    shell(&["settings", "put", "global", "hide_error_dialogs", "1"]);
    survives_process_death();
}

/// It changes no setting of the phone, and takes its memory as a large game does.
#[test]
#[ignore = "builds and kills the real Android app on the phone of ANDROID_SERIAL"]
fn a_kept_order_survives_process_death_on_a_phone() {
    assert_ne!(
        shell(&["getprop", "ro.boot.qemu"]).trim(),
        "1",
        "use a phone"
    );
    survives_process_death();
}

fn survives_process_death() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let stage = tempfile::tempdir().unwrap();
    let app = stage.path();
    fs::write(app.join("app.contract"), include_str!("kept/app.contract")).unwrap();
    fs::write(app.join("app.rs"), include_str!("kept/app.rs")).unwrap();
    fs::write(
        app.join("app.json"),
        format!(r#"{{"app":{{"id":"{PACKAGE}","name":"Kept order"}}}}"#),
    )
    .unwrap();
    let apk = app.join("app.apk");
    run(Command::new("sh")
        .current_dir(&root)
        .arg("android/hybrid/build.sh")
        .arg(app)
        .args([
            "--profile",
            "host-dev",
            "--core",
            "--all-features",
            "--allow-cleartext",
            "--abis",
            "arm64-v8a",
            "--out",
        ])
        .arg(&apk));
    run(adb().args(["install", "-r"]).arg(&apk));
    let _installed = Installed;
    // The screen may have gone off during the build.
    shell(&["input", "keyevent", "KEYCODE_WAKEUP"]);
    shell(&["wm", "dismiss-keyguard"]);
    for method in ["force-stop", "kill-9", "am-kill", "out-of-memory"] {
        // Android 10 refuses this signal from `run-as`.
        if method == "kill-9" && super::android_level() < 30 {
            continue;
        }
        for before_bytes in [false, true] {
            shell(&["pm", "clear", PACKAGE]);
            let server = Server::new();
            server.connect();
            let pid = launch();
            if before_bytes {
                run(adb().args(["reverse", "--remove", PORT]));
            }
            press("buy");
            let id = record();
            if before_bytes {
                until("the refused connection does not become waiting", || {
                    screen().contains("waiting")
                });
                assert!(server.ids.lock().unwrap().is_empty());
            } else {
                assert_eq!(
                    server.calls.recv_timeout(Duration::from_secs(20)).unwrap(),
                    id
                );
            }
            kill(&pid, method);
            if before_bytes && method == "force-stop" {
                run(adb().args(["install", "-r"]).arg(&apk));
            }
            // Cache eviction is the lasting-folder seed: the order must remain.
            private("rm -rf cache/*");
            holds(&id);
            server.answer.store(true, Ordering::SeqCst);
            server.connect();
            let next_pid = launch();
            assert_ne!(pid, next_pid);
            until("the person never sees the order after relaunch", || {
                screen().contains(&format!("order:{id}"))
            });
            assert_eq!(*server.ids.lock().unwrap(), BTreeSet::from([id.clone()]));
            println!("{method}, before_bytes={before_bytes}: one order, id {id}, answer presented");
            kill(&next_pid, "force-stop");
        }
    }
    shell(&["pm", "clear", PACKAGE]);
    let server = Server::new();
    server.connect();
    private("mkdir -p no_backup; chmod 500 no_backup");
    let pid = launch();
    press("buy");
    until("the unwritable folder never reports storage", || {
        screen().contains("storage")
    });
    kill(&pid, "force-stop");
    assert!(server.finish().is_empty());
    private("chmod 700 no_backup");
}
