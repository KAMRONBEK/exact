use super::*;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

#[path = "phone.rs"]
mod phone;
use phone::{Device, Link, Phone, Simulator};

const APP: &str = r#"source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
component App:
  state problem = "ready"
  mutation bought as shape string
    keep 5m
    on failed(e):
      problem = e.code
  action buy:
    send bought = buy()
  view:
    column:
      button "Buy" testId="buy" press=buy
      text bought ?? problem
"#;

/// A collection's archive has HTTP entries and a kept folder of its own.
const COLLECTION: &str = r#"type Note = { id: string, title: string }
source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
source thumb() -> Image:
  url "https://shop.example/thumb"
collection notes: Note key id origin:
  order (id)
component App:
  resource photo = thumb()
  mutation bought as shape string
    keep 5m
  action buy:
    send bought = buy()
  action add:
    write added = notes.add(Note(title="One"))
  view:
    column:
      button "Buy" testId="buy" press=buy
      button "Add" testId="add" press=add
      text bought ?? "ready"
      text `picture ${photo.width}`
      image photo.src alt="Thumb" width=40 height=40
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#;

#[test]
fn kept_folders_leave_hello_and_other_clocks_alone() {
    let config = exact_macos::MacosAppConfig::defaults_for("Kept");
    for kept in [false, true] {
        let source = if kept {
            APP
        } else {
            "component App:\n  view:\n    text \"Hello\"\n"
        };
        let plan = contract::compile(source).unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        assert_eq!(selected.archive_plan.kept_mutations, kept);
        assert_eq!(selected.clock, kept);
        assert_eq!(selected.shared_app, kept);
        assert!(!selected.multi_window);
        let args = exact_apple_tool::build::core_archive_recipe(
            "out",
            &selected.archive_plan,
            Some("links.rs"),
        )
        .unwrap()
        .join(" ");
        assert_eq!(args.contains("exact_kept_mutations"), kept);
        let (_, swift) = exact_macos::links::emit_links(&selected);
        assert_eq!(swift.contains("exact_kept_protect"), kept);
        assert_eq!(swift.contains("#selector(MacWakeHost.woke)"), kept);
    }
}

#[test]
fn kept_protection_inherits_and_refuses_the_locked_fault() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stage = tempfile::tempdir().unwrap();
    let source = fs::read_to_string(root.join("transport/KeptProtection.swift")).unwrap();
    let from = "FileProtectionType.completeUntilFirstUserAuthentication";
    assert_eq!(source.matches(from).count(), 1);
    for fault in [false, true] {
        let input = stage.path().join("Protection.swift");
        fs::write(
            &input,
            if fault {
                source.replace(from, "FileProtectionType.complete")
            } else {
                source.clone()
            },
        )
        .unwrap();
        let executable = stage.path().join("protection");
        let compiled = Command::new("xcrun")
            .args(["--sdk", "macosx", "swiftc", "-parse-as-library"])
            .arg(&input)
            .arg(root.join("tests/failed_write/KeptProtectionTest.swift"))
            .arg("-module-cache-path")
            .arg(stage.path().join("cache"))
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let result = Command::new(&executable)
            .arg(stage.path().join(format!("folder-{fault}")))
            .output()
            .unwrap();
        assert_eq!(result.status.success(), !fault, "{result:?}");
        let text = String::from_utf8_lossy(&result.stdout);
        assert!(
            text.contains(if fault {
                "FAIL protection"
            } else {
                "readable after first unlock"
            }),
            "{text}"
        );
        println!("protection fault={fault}: {text}");
    }
}

fn until<T>(label: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < end, "timed out: {label}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Process(Child);
impl Process {
    fn kill(&mut self) {
        self.0.kill().unwrap();
        let result = self.0.wait().unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(result.signal(), Some(9));
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.0.try_wait().unwrap().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct Server {
    _process: Process,
    origin: String,
    report: PathBuf,
    executable: PathBuf,
}
impl Server {
    fn start(dir: &Path) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let executable = dir.join("server");
        let result = Command::new("xcrun")
            .args(["--sdk", "macosx", "swiftc", "-parse-as-library"])
            .arg(root.join("tests/failed_write/Server.swift"))
            .arg(root.join("tests/failed_write/KeptServer.swift"))
            .arg("-module-cache-path")
            .arg(dir.join("swift-cache"))
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report = dir.join("orders.json");
        let mut process = Command::new(&executable)
            .arg(&report)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut origin = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut origin)
            .unwrap();
        Self {
            _process: Process(process),
            origin: origin.trim().into(),
            report,
            executable,
        }
    }
    fn receipt(&self) -> Option<Value> {
        serde_json::from_slice(&fs::read(&self.report).ok()?).ok()
    }
    fn assert_one(&self) {
        let row = self.receipt().unwrap();
        let ids = row["ids"].as_array().unwrap();
        assert_eq!(row["orders"], 1, "{row}");
        assert!(ids.iter().all(|id| id == &ids[0]), "{row}");
        println!("one order, one id: {row}");
    }
    fn metadata(&self, path: &Path, backup: bool) -> Value {
        let result = Command::new(&self.executable)
            .arg(if backup { "backup" } else { "inspect" })
            .arg(path)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        serde_json::from_slice(&result.stdout).unwrap()
    }
}

fn app(dir: &Path, name: &str, contract: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir(&path).unwrap();
    fs::write(path.join("app.contract"), contract).unwrap();
    fs::write(
        path.join("app.json"),
        json!({
            "app": {"id": format!("org.exact.{name}"), "name": "Kept Write"},
            "host": {"ios": {"appTransportSecurity": {"allowsLocalNetworking": true}}},
        })
        .to_string(),
    )
    .unwrap();
    path
}

fn folder(root: &Path) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    for entry in fs::read_dir(root).ok()? {
        let path = entry.ok()?.path();
        if path.file_name().is_some_and(|s| s == "operations") {
            return Some(path);
        }
        if let Some(found) = folder(&path) {
            return Some(found);
        }
    }
    None
}

fn saved(folder: &Path) -> Option<String> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name.len() == 36)
                .then(|| fs::read_to_string(entry.path()).ok())
                .flatten()
        })
}

struct Mac {
    process: Process,
    socket: PathBuf,
}
impl Mac {
    fn launch(executable: &Path, home: &Path, origin: &str, socket: PathBuf) -> Self {
        let child = Command::new(executable)
            .env("CFFIXED_USER_HOME", home)
            .args([
                "--exact-control-socket",
                socket.to_str().unwrap(),
                "--transport-origin",
                origin,
            ])
            .spawn()
            .unwrap();
        let mac = Self {
            process: Process(child),
            socket,
        };
        until("Mac control socket", || {
            UnixStream::connect(&mac.socket).ok()
        });
        mac
    }
    fn call(&self, request: Value) -> Value {
        let mut stream = UnixStream::connect(&self.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        writeln!(stream, "{request}").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    fn sees(&self, text: &str) {
        until(text, || {
            let row = self.call(json!({"op":"show"}));
            row["texts"]
                .as_array()?
                .iter()
                .any(|s| s == text)
                .then_some(())
        });
    }
    fn press(&self) {
        self.press_on("buy");
    }
    fn press_on(&self, id: &str) {
        let reply = self.call(json!({"op":"press","testId":id}));
        assert_eq!(reply["ok"], true, "{reply}");
    }
}

#[test]
#[ignore = "builds and kills the AppKit app against the failed_write server"]
fn macos_kept_writes() {
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let app = app(dir, &format!("kept-mac-{}", std::process::id()), APP);
    let product = exact_macos::build_app(
        &app,
        &exact_macos::MacosBuildOptions {
            out_dir: Some(dir.join("out")),
            ..Default::default()
        },
    )
    .unwrap();
    for mode in ["applied", "unsent", "temporary"] {
        let before_bytes = mode != "applied";
        let server_dir = dir.join(format!("server-{mode}"));
        fs::create_dir(&server_dir).unwrap();
        let server = Server::start(&server_dir);
        let home = dir.join(format!("home-{mode}"));
        fs::create_dir(&home).unwrap();
        let mut first = Mac::launch(
            &product.executable,
            &home,
            if before_bytes {
                "http://127.0.0.1:1"
            } else {
                &server.origin
            },
            dir.join("first.sock"),
        );
        first.sees("ready");
        first.press();
        let operations = until("operations folder", || folder(&home));
        until("saved operation", || saved(&operations));
        let metadata = server.metadata(&operations, false);
        assert_eq!(metadata["excluded"], true, "{metadata}");
        assert_eq!(metadata["mode"], 0o700, "{metadata}");
        assert_eq!(
            metadata["protection"], "NSFileProtectionCompleteUntilFirstUserAuthentication",
            "{metadata}"
        );
        assert!(
            operations.starts_with(home.join("Library/Application Support")),
            "{}",
            operations.display()
        );
        if before_bytes {
            until("proved unsent saved record", || {
                saved(&operations).filter(|s| s.contains("may_have=30\n"))
            });
            assert!(server.receipt().is_none());
        } else {
            until("server applied order", || server.receipt());
        }
        first.process.kill();
        if mode == "temporary" {
            fs::remove_dir_all(&operations).unwrap();
        }
        let mut relaunched = Mac::launch(
            &product.executable,
            &home,
            &server.origin,
            dir.join("again.sock"),
        );
        if mode == "temporary" {
            relaunched.sees("ready");
            assert!(saved(&operations).is_none());
            assert!(server.receipt().is_none());
            println!("caught temporary-folder fault: relaunch has no answer or saved order");
        } else {
            relaunched.sees("order-1");
            server.assert_one();
        }
        relaunched.process.kill();
    }

    let server_dir = dir.join("server-storage");
    fs::create_dir(&server_dir).unwrap();
    let server = Server::start(&server_dir);
    let home = dir.join("storage-home");
    fs::create_dir(&home).unwrap();
    let mut first = Mac::launch(
        &product.executable,
        &home,
        &server.origin,
        dir.join("holder.sock"),
    );
    first.sees("ready");
    let operations = until("locked operations folder", || folder(&home));
    let mut second = Mac::launch(
        &product.executable,
        &home,
        &server.origin,
        dir.join("second.sock"),
    );
    second.sees("ready");
    second.press();
    second.sees("storage");
    assert!(
        server.receipt().is_none(),
        "the second process sent a request"
    );
    second.process.kill();

    fs::remove_file(operations.join("lock")).unwrap();
    let mut no_lock = Mac::launch(
        &product.executable,
        &home,
        &server.origin,
        dir.join("no-lock.sock"),
    );
    no_lock.sees("ready");
    no_lock.press();
    until("no-lock fault reached server", || server.receipt());
    println!("caught no-lock fault: second process sent a request");
    no_lock.process.kill();
    first.process.kill();

    let home = dir.join("unwritable-home");
    fs::create_dir(&home).unwrap();
    let mut prepare = Mac::launch(
        &product.executable,
        &home,
        &server.origin,
        dir.join("prepare.sock"),
    );
    prepare.sees("ready");
    let operations = until("operations folder", || folder(&home));
    until("folder lock", || {
        operations.join("lock").exists().then_some(())
    });
    prepare.process.kill();
    fs::set_permissions(&operations, fs::Permissions::from_mode(0o500)).unwrap();
    let previous = server.receipt();
    let mut blocked = Mac::launch(
        &product.executable,
        &home,
        &server.origin,
        dir.join("blocked.sock"),
    );
    blocked.sees("ready");
    blocked.press();
    blocked.sees("storage");
    assert_eq!(server.receipt(), previous);
    blocked.process.kill();
    fs::set_permissions(&operations, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(server.metadata(&operations, true)["excluded"], false);
    println!("caught backup fault: folder participates in backup");
}

#[test]
#[ignore = "builds and kills an AppKit collection app against the failed_write server"]
fn a_mac_collection_reads_a_picture_and_keeps_a_write() {
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let name = format!("kept-collection-{}", std::process::id());
    let app = app(dir, &name, COLLECTION);
    let product = exact_macos::build_app(
        &app,
        &exact_macos::MacosBuildOptions {
            out_dir: Some(dir.join("out")),
            ..Default::default()
        },
    )
    .unwrap();
    let server = Server::start(dir);
    let home = dir.join("home");
    fs::create_dir(&home).unwrap();
    let launch =
        |name: &str| Mac::launch(&product.executable, &home, &server.origin, dir.join(name));
    let mut first = launch("first.sock");
    first.sees("ready");
    first.sees("picture 7");
    first.press_on("add");
    first.sees("One");
    first.press();
    until("server applied order", || server.receipt());
    first.process.kill();
    let mut second = launch("second.sock");
    second.sees("order-1");
    second.sees("One");
    second.sees("picture 7");
    server.assert_one();
    second.process.kill();
}

fn ios_app(dir: &Path, simulator: bool) -> exact_apple_tool::build::Product {
    use exact_apple_tool::build;
    let app = app(dir, &format!("kept-ios-{}", std::process::id()), APP);
    build::build_app_with_launch_audit(
        build::Options {
            simulator,
            development: true,
            reference: false,
        },
        "kept-write",
        &app.join("app.contract"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/failed_write/KeptAudit.swift"),
    )
    .unwrap()
}

/// Ends the app in `mode`, and finds one order after the relaunch.
fn ends_in(phone: &dyn Phone, dir: &Path, mode: &str) {
    phone.uninstall();
    phone.install();
    let server_dir = dir.join(mode);
    fs::create_dir(&server_dir).unwrap();
    let server = Server::start(&server_dir);
    let link = Link::new(phone.address(), &server.origin);
    let start = |origin: &str, arguments: &[&str]| {
        phone.launch(&[&["--transport-origin", origin], arguments].concat())
    };
    let screen = |pid: i32| {
        let path = phone.read(&format!("Documents/kept-status-{pid}"))?;
        fs::read_to_string(path).ok()
    };
    let shows = |pid: i32, text: &str| {
        until(text, || screen(pid).filter(|s| s.contains(text)));
    };
    let end = |pid: i32| {
        phone.signal(pid, "SIGKILL");
        until("the end of the process", || {
            (!phone.runs(pid)).then_some(())
        });
    };
    let first = match mode {
        "unsent" => start("http://127.0.0.1:1", &["--kept-press"]),
        "storage" => start(&link.origin, &["--kept-press", "--kept-unwritable"]),
        _ => start(&link.origin, &["--kept-press"]),
    };
    // The folder exists for a moment before it is out of backups and protected.
    let folder = until("a protected folder that is out of backups", || {
        let folder = fs::read(phone.read("Documents/kept-folder")?).ok()?;
        let folder: Value = serde_json::from_slice(&folder).ok()?;
        let prepared = folder["excluded"] == true && folder["protection"] == phone.protection();
        prepared.then_some(folder)
    });
    assert_eq!(folder["mode"], 0o700, "{folder}");
    let (_, operations) = (folder["path"].as_str().unwrap())
        .rsplit_once("/Library/")
        .unwrap();
    assert!(operations.starts_with("Application Support/"), "{folder}");
    let record = || saved(&phone.read(&format!("Library/{operations}"))?);
    match mode {
        "storage" => {
            shows(first, "storage");
            assert!(server.receipt().is_none());
            return end(first);
        }
        "unsent" => {
            until("saved before any HTTP byte", || {
                record().filter(|s| s.contains("may_have=30\n"))
            });
            assert!(server.receipt().is_none());
        }
        _ => {
            until("server applied order", || server.receipt());
            assert!(record().is_some());
        }
    }
    if mode == "memory" {
        phone.signal(first, "SIGUSR1");
        until("the system ends the app", || {
            (!phone.runs(first)).then_some(())
        });
        let left = phone.read("Documents/kept-memory").unwrap();
        let left: u64 = fs::read_to_string(left).unwrap().parse().unwrap();
        assert!(left < 256 << 20, "{left} bytes were left");
        println!("the system ended the app with {left} bytes left");
    } else {
        end(first);
    }
    assert!(!screen(first).unwrap().contains("order-1"));
    link.open();
    let second = start(&link.origin, &[]);
    shows(second, "order-1");
    server.assert_one();
    end(second);
}

#[test]
#[ignore = "builds and kills the UIKit app on a simulator"]
fn ios_kept_writes() {
    let stage = tempfile::tempdir().unwrap();
    let device =
        exact_apple_tool::simulator::Simulator::named("kept-writes").expect("start a simulator");
    let phone = Simulator {
        id: device.id.clone(),
        app: ios_app(stage.path(), true),
    };
    for mode in ["applied", "unsent", "storage"] {
        ends_in(&phone, stage.path(), mode);
    }
}

/// Needs the device's UDID in `EXACT_TEST_IPHONE`, the fingerprint of a development certificate in
/// `EXACT_TEST_SIGN_IDENTITY`, and in `EXACT_TEST_PROVISIONING_PROFILE` a wildcard profile with
/// both. Run it in the Mac's desktop session: `codesign` cannot use the login keychain over SSH.
#[test]
#[ignore = "builds and kills the UIKit app on a connected iPhone or iPad"]
fn ios_device_kept_writes() {
    let stage = tempfile::tempdir().unwrap();
    let phone = Device::new(ios_app(stage.path(), false));
    for mode in ["applied", "unsent", "storage", "memory"] {
        ends_in(&phone, stage.path(), mode);
    }
}
