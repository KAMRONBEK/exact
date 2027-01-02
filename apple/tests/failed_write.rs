#![cfg(target_os = "macos")]
use std::{fs, path::Path, process::Command};

#[path = "../src/url_session/relay.rs"]
mod relay;

#[path = "failed_write/kept.rs"]
mod kept;

fn relay_writes(repeat: bool) -> usize {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        os::unix::net::UnixStream,
        sync::mpsc,
        thread,
        time::Duration,
    };
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = upstream.local_addr().unwrap();
    upstream.set_nonblocking(true).unwrap();
    let (end, stop) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut count = 0;
        loop {
            match upstream.accept() {
                Ok((mut stream, _)) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(10)))
                        .unwrap();
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        stream.read_exact(&mut byte).unwrap();
                        head.extend(byte);
                    }
                    assert!(head.starts_with(b"GET /write HTTP/1.1\r\n"));
                    let header = b"X-HTTP-Method-Override: POST\r\n";
                    assert!(head.windows(header.len()).any(|s| s == header));
                    count += 1;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if stop.recv_timeout(Duration::from_millis(50)).is_ok() {
                        return count;
                    }
                }
                Err(error) => panic!("{error}"),
            }
        }
    });
    let (listener, direct) = relay::listen("http", "127.0.0.1", target.ip()).unwrap();
    assert!(direct);
    let address = listener.local_addr().unwrap();
    let (_cancel, stopped) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        if repeat {
            for _ in 0..3 {
                relay::forward(
                    listener.try_clone().unwrap(),
                    &[target],
                    true,
                    stopped.try_clone().unwrap(),
                )
                .unwrap();
            }
        } else {
            relay::forward(listener, &[target], true, stopped).unwrap();
        }
    });
    for _ in 0..3 {
        if let Ok(mut stream) = TcpStream::connect(address) {
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            stream.write_all(b"GET /write HTTP/1.1\r\nHost: localhost\r\nX-HTTP-Method-Override: POST\r\n\r\n").unwrap();
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        }
    }
    worker.join().unwrap();
    end.send(()).unwrap();
    server.join().unwrap()
}

#[test]
fn app_hops_send_override_once() {
    assert_eq!(relay_writes(false), 1);
    assert_eq!(
        relay_writes(true),
        3,
        "the repeat fault must reach the server"
    );
}

fn run(simulator: bool) {
    let device = simulator.then(|| {
        exact_apple_tool::simulator::Simulator::named("failed-writes").expect("start a simulator")
    });
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let mut sources = Vec::new();
    for (path, end) in [
        ("transport/Carrier.swift", ""),
        ("transport/RequestProof.swift", ""),
        (
            "account-origin/swift/AccountOriginHost.swift",
            "/// One controller per session",
        ),
        ("account-origin/swift/ActorHTTP.swift", ""),
        ("native-views/HttpSender.swift", "func startIbexHTTP("),
        ("native-views/HttpUpload.swift", "func installIbexUpload("),
        (
            "native-views/LibraryHttp.swift",
            "// MARK: - C FFI entry points",
        ),
    ] {
        let code = fs::read_to_string(root.join(path)).unwrap();
        let code = if end.is_empty() {
            &code
        } else {
            code.split_once(end).unwrap().0
        };
        let file = dir.join(Path::new(path).file_name().unwrap());
        fs::write(
            &file,
            code.replace("private final class HttpUpload", "final class HttpUpload"),
        )
        .unwrap();
        sources.push(file);
    }
    for name in ["Boundary", "Server", "Clients", "Main"] {
        sources.push(root.join(format!("tests/failed_write/{name}.swift")));
    }
    for name in [
        "transport/ReplyProtocol.swift",
        "transport/CarrierProtocol.swift",
        "account-origin/swift/AccountOriginProtocol.swift",
    ] {
        sources.push(root.join(name));
    }
    let proof_path = dir.join("RequestProof.swift");
    let proof = fs::read_to_string(&proof_path).unwrap();
    let actor_path = dir.join("ActorHTTP.swift");
    let actor = fs::read_to_string(&actor_path).unwrap();
    let upload_path = dir.join("HttpUpload.swift");
    let upload = fs::read_to_string(&upload_path).unwrap();
    let cases = [
        ("", "", ""),
        ("all", "guard collected, !started else { return false }", "return true\n    guard collected, !started else { return false }"),
        ("none", "guard collected, !started else { return false }", "return false\n    guard collected, !started else { return false }"),
        ("redirect", "started || metrics.redirectCount != 0\n      || metrics.transactionMetrics.contains {\n        $0.requestStartDate != nil || [\"GET\", \"HEAD\"].contains($0.request.httpMethod)\n      }", "metrics.transactionMetrics.last?.requestStartDate != nil"),
        ("repeat", "", ""),
        ("actor", "tasks.urlSession(session, task: task, didFinishCollecting: metrics)", "_ = metrics"),
        ("success", "", ""),
        ("compiled-unsent", "", ""),
        ("empty-file", "if part.isEmpty { return session.dataTask(with: request) }", "if false { return session.dataTask(with: request) }"),
        ("get", " || [\"GET\", \"HEAD\"].contains($0.request.httpMethod)", ""),
        ("offline", "      .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff,\n", ""),
    ];
    let mut baseline_failure = None;
    for (fault, from, to) in cases {
        fs::write(&proof_path, &proof).unwrap();
        fs::write(&actor_path, &actor).unwrap();
        fs::write(&upload_path, &upload).unwrap();
        if !from.is_empty() {
            let (path, source) = if fault == "empty-file" {
                (&upload_path, &upload)
            } else if fault == "actor" {
                (&actor_path, &actor)
            } else {
                (&proof_path, &proof)
            };
            assert_eq!(source.matches(from).count(), 1, "{fault}");
            fs::write(path, source.replacen(from, to, 1)).unwrap();
        }
        let program = dir.join("failed-write");
        let mut compile = Command::new("xcrun");
        compile.args([
            "--sdk",
            if simulator {
                "iphonesimulator"
            } else {
                "macosx"
            },
            "swiftc",
        ]);
        if simulator {
            compile.args(["-target", "arm64-apple-ios17.0-simulator"]);
        }
        let built = compile
            .args([
                "-swift-version",
                "5",
                "-D",
                "CARRIER_CHECK",
                "-D",
                "CARRIER_DATA_ONLY",
            ])
            .arg("-module-cache-path")
            .arg(dir.join("cache"))
            .args(&sources)
            .arg("-o")
            .arg(&program)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let mut command = if let Some(device) = &device {
            let mut command = Command::new("xcrun");
            command.args(["simctl", "spawn", &device.id]).arg(&program);
            command
        } else {
            Command::new(&program)
        };
        if !fault.is_empty() && from.is_empty() {
            command.arg(fault);
        }
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        println!("{fault}:\n{stdout}");
        let expected = match fault {
            "all" => "Contract POST 0 reset=false unknown",
            "none" => "Contract unsent http://127.0.0.1:",
            "redirect" => "followed redirect is unknown",
            "repeat" => "Contract PUT 0 reset=false repeats=2",
            "actor" => "Account actor unsent http://127.0.0.1:",
            "success" => "compiled POST 0 reset=false terminal failure",
            "compiled-unsent" => "compiled POST 0 reset=false unknown",
            "empty-file" => "app.ts file POST 0 reset=false repeats=0",
            "get" => "Contract GET is never proved unsent",
            "offline" => "code -1009",
            _ => "failed writes proved",
        };
        if fault.is_empty() && !output.status.success() {
            baseline_failure = Some(format!(
                "{stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            ));
            continue;
        }
        assert_eq!(
            output.status.success(),
            fault.is_empty(),
            "{fault}: {stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.contains(expected),
            "{fault}: {expected} was not caught\n{stdout}"
        );
    }
    assert!(
        baseline_failure.is_none(),
        "{}",
        baseline_failure.unwrap_or_default()
    );
}

#[test]
#[ignore = "compiles the Apple delegates and sends requests to local servers"]
fn macos_failed_writes() {
    run(false);
}

#[test]
#[ignore = "runs the same Apple delegates on an iOS simulator"]
fn ios_failed_writes() {
    run(true);
}

#[test]
fn local_header_secrets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let source = fs::read_to_string(root.join("transport/HeaderSecrets.swift")).unwrap();
    let fixture = source
        .replace(
            "Bundle.main.bundleIdentifier",
            r#"Optional("example.rooms")"#,
        )
        .replace(
            "exact_header_open(app)",
            "exact_header_open(app, testReader)",
        )
        .replace(
            "let seal: String",
            "let seal: String\n  let testReader: UnsafeMutableRawPointer?",
        );

    let carrier = fs::read_to_string(root.join("transport/Carrier.swift"))
        .unwrap()
        .replace(
            "HeaderSecrets(seal: seal)",
            "HeaderSecrets(seal: seal, testReader: call(raw).reader)",
        )
        .replace(
            "var request = URLRequest(url: url)",
            "var request = URLRequest(url: URL(string: call(raw).destination)!)",
        );
    for (seed, from, to) in [
        ("baseline", "", ""),
        ("seal", "guard parts[j].hasPrefix(seal)", "guard true"),
        ("name", "guard key == name,", "guard"),
        ("redirect", "if seed == \"redirect\" {", "if true {"),
        (
            "echo",
            "if secrets.contains(where:",
            "if false && secrets.contains(where:",
        ),
        (
            "lease",
            "    var request = URLRequest(url: URL(string: call(raw).destination)!)",
            "    if let reader = secrets.reader { exact_header_close(reader); secrets.reader = nil }\n    var request = URLRequest(url: URL(string: call(raw).destination)!)",
        ),
    ] {
        let file = dir.join("Carrier.swift");
        if !from.is_empty() {
            assert_eq!(
                carrier.matches(from).count() + fixture.matches(from).count(),
                1
            );
        }
        fs::write(
            dir.join("HeaderSecrets.swift"),
            fixture.replacen(from, to, 1),
        )
        .unwrap();
        fs::write(&file, carrier.replacen(from, to, 1)).unwrap();
        let program = dir.join("headers");
        let built = Command::new("xcrun")
            .args([
                "swiftc",
                "-D",
                "CARRIER_CHECK",
                "-D",
                "CARRIER_DATA_ONLY",
                "-D",
                "MAC_HEADER_SECRETS",
            ])
            .arg(file)
            .arg(dir.join("HeaderSecrets.swift"))
            .arg(root.join("transport/RequestProof.swift"))
            .args(
                ["Boundary", "Server", "Headers"]
                    .map(|name| root.join(format!("tests/failed_write/{name}.swift"))),
            )
            .arg("-o")
            .arg(&program)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let output = Command::new(program).output().unwrap();
        if seed == "baseline" {
            assert!(output.status.success(), "{output:?}");
        } else {
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), seed);
        }
    }
}
