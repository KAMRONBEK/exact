//! Direct setup requests against a supplied or a per-test server.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const SESSION: &str = "session=fixture-session-value";

/// Answers until the process ends, and reports the target, `Cookie` and `Authorization` of each request.
fn server() -> (String, Receiver<[String; 3]>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = channel();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            answer(connection.unwrap(), &seen);
        }
    });
    (origin, requests)
}

fn answer(mut connection: TcpStream, seen: &Sender<[String; 3]>) {
    connection
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&connection);
    let [mut target, mut cookie, mut authorization] = [const { String::new() }; 3];
    let mut length = 0;
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        match line.split_once(": ") {
            _ if target.is_empty() => target = line.split(' ').nth(1).unwrap().into(),
            Some((name, value)) => match name.to_ascii_lowercase().as_str() {
                "cookie" => cookie = value.into(),
                "authorization" => authorization = value.into(),
                "content-length" => length = value.parse().unwrap(),
                _ => {}
            },
            None => {}
        }
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
    let (status, cookies) = match target.as_str() {
        "/sign-in" => (
            "204 No Content",
            format!(
                "Set-Cookie: {SESSION}; Path=/; Secure; HttpOnly\r\n\
                 Set-Cookie: admin=1; Path=/admin\r\n\
                 Set-Cookie: old=1; Path=/; Max-Age=0\r\n"
            ),
        ),
        _ if cookie == SESSION => ("201 Created", String::new()),
        _ => ("401 Unauthorized", String::new()),
    };
    write!(
        connection,
        "HTTP/1.1 {status}\r\n{cookies}Content-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    seen.send([target, cookie, authorization]).unwrap();
}

fn run(origin: &str, tests: &str, arguments: &[&str]) -> Output {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.contract", "component App:\n  view:\n    text \"OK\"\n");
    write("app.test.contract", tests);
    write(
        "app.json",
        r#"{"app":{"id":"example.shop","name":"Shop"},"commands":{"server":["unused-server"]}}"#,
    );
    Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app.path())
        .env("EXACT_TEST_SERVER", origin)
        .env("EXACT_TEST_PERSONAS", r#"{"courier":"fixture-courier"}"#)
        .arg("test")
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn each_name_keeps_its_cookies_for_one_test() {
    let (origin, requests) = server();
    let tests = r#"test "A shopper sees the order":
  request POST "/sign-in" {"user": "ada", "password": "fixture"} as shopper
  request POST "/orders" {"item": "Tea"} as shopper expect 201
  request POST "/orders" {"item": "Tea"} as courier expect 401
  request POST "/orders" {"item": "Tea"} expect 401
  reload
  request POST "/orders" {"item": "Tea"} as shopper expect 201
  request POST "/sign-in" as courier
  request POST "/orders" {"item": "Tea"} as courier expect 201
  expect no requests

test "The next test starts signed out":
  request POST "/orders" {"item": "Tea"} as shopper expect 401

test "A request without a name keeps no cookie":
  request POST "/sign-in"
  request POST "/orders" {"item": "Tea"} expect 401
"#;
    let out = run(&origin, tests, &[]);
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let courier = "Bearer fixture-courier";
    let want = [
        ["/sign-in", "", ""],
        ["/orders", SESSION, ""],
        ["/orders", "", courier],
        ["/orders", "", ""],
        ["/orders", SESSION, ""],
        ["/sign-in", "", courier],
        ["/orders", SESSION, courier],
        ["/orders", "", ""],
        ["/sign-in", "", ""],
        ["/orders", "", ""],
    ];
    assert_eq!(requests.try_iter().collect::<Vec<_>>(), want);
}

#[test]
fn a_failed_request_names_its_cookies_without_their_values() {
    let (origin, _requests) = server();
    let tests = r#"test "A second order is refused":
  request POST "/sign-in" as shopper
  request POST "/orders" as shopper expect 409
"#;
    for arguments in [&[][..], &["--json"]] {
        let out = run(&origin, tests, arguments);
        assert!(!out.status.success());
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said);
        assert!(
            said.contains("received 201. The request as shopper sent these cookies: session"),
            "{said}"
        );
        assert!(!said.contains("fixture-session-value"), "{said}");
    }
}

const ROOMS: &str = r#"type Room = { name: string }
component App:
  state rooms: string[5] = []
  state failedToJoin = false
  tool getRoom reads "The current room" = getRoom
    returns Room(name="Tea")
  tool reset writes "Reset" = reset
  tool joinRoom writes "Join a room" = join
    returns rooms.length
    fails when failedToJoin
    available when rooms.length < 2
  action getRoom
  action reset:
    rooms = []
  action join(name: string):
    let invalid = name == ""
    failedToJoin = invalid
    if !invalid:
      rooms = rooms.concat([name])
  view:
    text `Rooms ${rooms.length}` testId="title"
"#;

const CASES: &str = r#"test "Join a room" on macos, web:
  at "/"
  request POST "/rooms" {"name":"Tea"} expect 201
  call tool "joinRoom" with {"name":"Tea"} returns 1
  call tool "getRoom" with {} returns {"name":"Tea"}
  expect state rooms != []
  clock until state rooms == ["Tea"] within 100
  expect text "title" == "Rooms 1"
  call tool "joinRoom" with {"name":""} expect failure returns 1
  expect state failedToJoin != false
  reload
  request POST "/rooms" {"name":"Tea"} expect 409

test "Fresh rooms" on macos, web:
  request POST "/rooms" {"name":"Tea"} expect 201
  clock until state rooms == [] within 100
"#;

#[test]
fn a_target_runs_declared_tools_and_owns_one_server_per_case() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.contract", ROOMS);
    write("app.test.contract", CASES);
    write(
        "app.json",
        r#"{"app":{"name":"Rooms","id":"example.rooms"},"commands":{"server":["bun","server.js","two words"]}}"#,
    );
    write(
        "server.js",
        r#"
if (process.argv[2] !== "two words") process.exit(1)
let created = false
const server = Bun.serve({hostname: "127.0.0.1", port: 0, async fetch(req) {
  if (req.method !== "POST" || new URL(req.url).pathname !== "/rooms" ||
      (await req.json()).name !== "Tea") return new Response(null, {status: 400})
  const status = created ? 409 : 201
  created = true
  return new Response(null, {status})
}})
console.log(server.url.origin)
"#,
    );
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .env_remove("EXACT_TEST_SERVER")
            .arg("test")
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert_eq!(output.status.success(), success, "{text}");
        text
    };
    let text = run(&["--target", "macos", "--target", "web"], true);
    for platform in ["macos", "web"] {
        assert!(
            text.contains(&format!("{platform}: 2 tests, 0 failed")),
            "{text}"
        );
    }
    let text = run(&["--chrome", "platform"], false);
    assert!(text.contains("exact test --target macos"), "{text}");
    write(
        "app.test.contract",
        "test \"address\":\n  type \"app\" \"/room\"\n",
    );
    let text = run(&[], false);
    assert!(text.contains("at \"/"), "{text}");
    write("server.js", "console.log('https://example.org')");
    write(
        "app.test.contract",
        "test \"server\":\n  request POST \"/rooms\"\n",
    );
    let text = run(&[], false);
    assert!(
        text.contains("commands.server") && text.contains("loopback"),
        "{text}"
    );
}

#[test]
fn calling_a_tool_checks_the_declaration_and_the_committed_outcome() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), ROOMS).unwrap();
    for (step, why) in [
        (r#"call tool "reset" with {} returns 0"#, "no `returns`"),
        (
            r#"call tool "join" with {"name":"Tea"}"#,
            "no declared tool",
        ),
        (r#"call tool "joinRoom" with {}"#, "missing"),
        (
            r#"call tool "joinRoom" with {"name":42,"name":"Tea"}"#,
            r#"duplicate JSON member "name""#,
        ),
        (
            r#"call tool "getRoom" with {} returns {"name":42,"name":"Tea"}"#,
            r#"duplicate JSON member "name""#,
        ),
        (
            r#"call tool "joinRoom" with {"name":"Tea","extra":0}"#,
            "extra",
        ),
        (
            r#"call tool "joinRoom" with {"name":42}"#,
            "argument \"name\"",
        ),
        (r#"call tool "joinRoom" with {"name":""}"#, "expect failure"),
        (
            r#"call tool "joinRoom" with {"name":"Tea"} expect failure"#,
            "succeeded",
        ),
        (
            r#"call tool "joinRoom" with {"name":"Tea"} returns 2"#,
            "returned",
        ),
        (
            r#"call tool "joinRoom" with {"name":"Tea"}
  call tool "joinRoom" with {"name":"Bread"}
  call tool "joinRoom" with {"name":"Third"} expect failure"#,
            "available when",
        ),
    ] {
        std::fs::write(
            app.path().join("app.test.contract"),
            format!("test \"rooms\":\n  {step}\n"),
        )
        .unwrap();
        let out = exact_cli::run(&["test".into()], app.path());
        assert_ne!(out.exit_code, 0, "{step}");
        assert!(
            out.findings
                .iter()
                .any(|finding| finding.message.contains(why)),
            "{step}: {:?}",
            out.findings
        );
    }
}

#[cfg(unix)]
#[test]
fn a_failed_case_stops_the_listener_started_by_a_wrapper() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.contract", ROOMS);
    write(
        "app.test.contract",
        "test \"wrapper\":\n  request POST \"/rooms\" expect 409\n",
    );
    write(
        "app.json",
        r#"{"app":{"name":"Rooms","id":"example.rooms"},"commands":{"server":["sh","-c","echo private server log >&2; bun server.js 2>/dev/null & wait"]}}"#,
    );
    write(
        "server.js",
        r#"const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch() { return new Response(null, {status: 201}) }
})
await Bun.write("address", server.url.host)
console.log(server.url.origin)
setTimeout(() => process.exit(1), 15000)
"#,
    );
    let out = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app.path())
        .env_remove("EXACT_TEST_SERVER")
        .arg("test")
        .output()
        .unwrap();
    let text = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
    assert!(text.contains("received 201"), "{text}");
    let addr = std::fs::read_to_string(app.path().join("address")).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(&addr).is_ok() {
        assert!(
            std::time::Instant::now() < deadline,
            "still listening on {addr}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!text.contains("private server log"), "{text}");
}
