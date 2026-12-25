use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[path = "../support/ui.rs"]
mod ui;

#[test]
#[ignore = "presents the system share sheet between two standalone apps"]
fn a_share_survives_the_sender_and_opens_once() -> Result<()> {
    let fixtures = root().join("apple/tool/tests/simulator/share");
    let build =
        |name: &str| build::build_simulator_app(name, &fixtures.join(name).join("app.contract"));
    let sender = build("sender")?;
    let reader = build("reader")?;
    let app = tempfile::tempdir()?;
    let dir = app.path();
    for file in ["app.json", "app.contract"] {
        fs::copy(fixtures.join("league").join(file), dir.join(file))?;
    }
    fs::copy(fixtures.join("league/share.ts"), dir.join("parse.ts"))?;
    fs::write(dir.join("share.ts"), include_str!("share/faults.ts"))?;
    let league = build::build_simulator_app("league", &dir.join("app.contract"))?;
    assert!(!sender.bundle.join("PlugIns").exists());
    for (app, handles) in [(&league, true), (&reader, false)] {
        let extension = app.bundle.join("PlugIns/ExactShare.appex");
        let plist = extension.join("Info.plist");
        let json = exact_apple_tool::run(
            "plutil",
            &exact_apple_tool::strings(&["-convert", "json", "-o", "-", plist.to_str().unwrap()]),
        )?;
        let info: Value = serde_json::from_str(&json)?;
        assert_eq!(
            info["ExactShareHandler"].as_str(),
            handles.then_some("submitShared")
        );
        assert_eq!(info["ExactShareField"].as_str(), handles.then_some("text"));
        assert_eq!(extension.join("share.ibc").is_file(), handles);
        let binary = fs::read(extension.join("ExactShare"))?;
        assert_eq!(binary.windows(9).any(|s| s == b"share.ibc"), handles);
    }
    let mut device = Simulator::named_for_automation("share-text")?;
    for app in [&league, &reader, &sender] {
        device.install(app)?;
    }
    let result = ["testReceiveText", "testReceiveLink"]
        .into_iter()
        .try_for_each(|test| ui::run_xctest(&device, test, include_str!("share/Observe.swift")));
    device.delete()?;
    result
}

/// Reads one request and answers by the text that it carries.
fn answer(mut stream: TcpStream, seen: &Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    let request = loop {
        let n = stream.read(&mut chunk)?;
        bytes.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        // The body is one JSON object.
        if n == 0 || text.ends_with('}') {
            break text;
        }
    };
    let (head, body) = request.split_once("\r\n\r\n").unwrap_or((&request, ""));
    let mut lines = head.lines();
    let line = lines.next().unwrap_or_default().to_owned();
    let field = |name: &str| {
        let mut fields = head.lines().filter_map(|line| line.split_once(": "));
        let found = fields.find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map_or("", |(_, value)| value).to_owned()
    };
    let (token, kind) = (field("authorization"), field("content-type"));
    seen.lock()
        .unwrap()
        .push(format!("{line} {token} {kind} {body}"));
    let (status, extra, reply) = match body {
        _ if body.contains("Throw") => ("401 Unauthorized", "", String::new()),
        _ if body.contains("Practice") => ("409 Conflict", "", String::new()),
        _ if body.contains("Multiline") => ("307 Moved", "location: /elsewhere\r\n", String::new()),
        _ if body.contains("Oversized") => ("200 OK", "", "x".repeat(65 << 10)),
        _ if body.contains("Timeout") => {
            // Hold the connection past the sheet's 10 seconds.
            std::thread::sleep(std::time::Duration::from_secs(15));
            return Ok(());
        }
        _ => ("200 OK", "", r#"{"rank":2,"of":4}"#.to_owned()),
    };
    let length = reply.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n{extra}\r\n{reply}"
    )
}

#[test]
#[ignore = "posts from the system share sheet to a server on this Mac"]
fn a_share_posts_once_and_shows_the_answer() -> Result<()> {
    let fixtures = root().join("apple/tool/tests/simulator/share");
    let server = TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port().to_string();
    let app = tempfile::tempdir()?;
    let module = "modules/session/ios/Session.swift";
    fs::create_dir_all(app.path().join(module).parent().unwrap())?;
    for file in [
        "app.json",
        "app.contract",
        "modules/session/module.contract",
        module,
    ] {
        fs::copy(fixtures.join("ranking").join(file), app.path().join(file))?;
    }
    let handler = fs::read_to_string(fixtures.join("ranking/share.ts"))?;
    fs::write(app.path().join("share.ts"), handler.replace("4173", &port))?;
    let ranking = build::build_simulator_app("ranking", &app.path().join("app.contract"))?;
    let sender =
        build::build_simulator_app("sender", &fixtures.join("sender").join("app.contract"))?;

    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || answer(stream, &log));
        }
    });
    let mut device = Simulator::named_for_automation("share-post")?;
    device.install(&ranking)?;
    device.install(&sender)?;
    let result = ui::run_xctest(&device, "testPostText", include_str!("share/Observe.swift"));
    device.delete()?;
    result?;
    // The share before sign-in sends nothing. Every other share sends once.
    let score = "Puzzle 0:39 + 5% & #place café";
    let texts = [
        score,
        "Throw",
        "Practice 0:39",
        "Multiline",
        "Oversized",
        "Timeout",
    ];
    let expected = texts.map(|text| {
        let body = json!({ "text": text });
        format!("POST /scores HTTP/1.1 Bearer token-1 application/json {body}")
    });
    assert_eq!(*seen.lock().unwrap(), expected);
    Ok(())
}
