use super::super::{dev_tests::http_request, server::DevServer};
use super::*;
use std::net::TcpStream;

const PAGE: &str = "component App:\n  view:\n    text \"Milk\"\n";

fn app() -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"com.example.warm","name":"Warm"}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    fs::write(app.path().join("app.contract"), PAGE).unwrap();
    app
}

fn start(app: &Path, release: bool) -> DevServer {
    DevServer::bind(app.into(), Some(0), false, release).unwrap()
}

fn home(server: &DevServer) -> (u16, String) {
    let stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    let (status, _, body) = http_request(stream, "GET", "/", "");
    (status, body)
}

/// Stop a run as if its process had ended.
fn end(app: &Path, server: DevServer) {
    drop(server);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    child.wait().unwrap();
    let own = format!("run-{}-", std::process::id());
    for run in fs::read_dir(app.join(".exact/dev-web")).unwrap().flatten() {
        let name = run.file_name().into_string().unwrap();
        if let Some(at) = name.strip_prefix(&own) {
            fs::rename(
                run.path(),
                run.path().with_file_name(format!("run-{pid}-{at}")),
            )
            .unwrap();
        }
    }
}

#[test]
fn a_restart_serves_the_last_site_before_it_builds() {
    let app = app();
    let mut server = start(app.path(), false);
    assert_eq!(home(&server).0, 503);
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    end(app.path(), server);

    let mut server = start(app.path(), false);
    let (status, page) = home(&server);
    assert!(status == 200 && page.contains("Milk"), "{status} {page}");
    // The build that confirms the site reloads no page.
    let version = |server: &DevServer| {
        let stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        http_request(stream, "GET", "/__exact_dev/version", "").2
    };
    let opened = version(&server);
    let confirmed = server.refresh();
    assert!(confirmed.passed, "{}", confirmed.summary);
    assert_eq!(version(&server), opened);

    // Each start leaves the site to the next one, also a start that ended before its build.
    for _ in 0..2 {
        end(app.path(), server);
        server = start(app.path(), false);
        assert_eq!(home(&server).0, 200);
    }
}

#[test]
fn a_restart_builds_first_after_an_edit_or_for_another_flavor() {
    let app = app();
    let run = |release| {
        let mut server = start(app.path(), release);
        let status = home(&server).0;
        let built = server.refresh();
        assert!(built.passed, "{}", built.summary);
        end(app.path(), server);
        status
    };
    assert_eq!(run(false), 503);
    assert_eq!(run(true), 503);
    assert_eq!(run(true), 200);
    fs::write(
        app.path().join("app.contract"),
        PAGE.replace("Milk", "Eggs"),
    )
    .unwrap();
    assert_eq!(run(true), 503);
}

#[test]
fn a_kept_site_depends_on_the_settings_and_lookups_of_its_build() {
    let app = app();
    let outside = tempfile::tempdir().unwrap();
    let lookup = outside.path().join("shared.contract");
    let lookups = BTreeSet::from([lookup.clone()]);
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"com.example.warm","name":"Warm"},"env":["API_URL"]}"#,
    )
    .unwrap();
    let key = |variables: &[(&str, &str)]| {
        let variables = variables.iter().map(|(k, v)| ((*k).into(), (*v).into()));
        inputs(app.path(), false, &lookups, None, variables).unwrap()
    };
    let first = key(&[("API_URL", "https://a.example"), ("SHLVL", "1")]);
    assert_eq!(
        key(&[("API_URL", "https://a.example"), ("SHLVL", "2")]),
        first
    );
    assert_ne!(key(&[("API_URL", "https://b.example")]), first);
    assert_ne!(
        key(&[("API_URL", "https://a.example"), ("EXACT_X", "1")]),
        first
    );
    let set = [("API_URL", "https://a.example")];
    fs::write(app.path().join(".env.local"), "OTHER=1").unwrap();
    let with_file = key(&set);
    assert_ne!(with_file, first);
    fs::write(&lookup, PAGE).unwrap();
    assert_ne!(key(&set), with_file);
}

#[test]
fn a_source_saved_during_the_build_keeps_no_site() {
    let app = app();
    let none = BTreeSet::new();
    let at = fs::metadata(app.path().join("app.contract")).unwrap();
    let at = at.modified().unwrap();
    let step = std::time::Duration::from_secs(1);
    let key = |before| inputs(app.path(), false, &none, Some(before), std::iter::empty());
    assert!(key(at + step).is_some());
    assert!(key(at).is_none());
}

#[test]
fn a_restart_rejects_a_replacement_with_the_same_size_and_time() {
    let app = app();
    let mut server = start(app.path(), false);
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    end(app.path(), server);
    let path = app.path().join("app.contract");
    let staged = app.path().join("next");
    fs::write(&staged, PAGE.replace("Milk", "Eggs")).unwrap();
    super::super::dev_tests::replace_preserving_time(&staged, &path);
    let mut server = start(app.path(), false);
    assert_eq!(home(&server).0, 503);
    assert!(server.refresh().passed);
    assert!(home(&server).1.contains("Eggs"));
}

/// `exact dev 2>dev.txt` in the app's folder writes to a file that the walk of its sources finds.
#[cfg(unix)]
#[test]
fn a_restart_serves_the_last_site_when_the_app_holds_the_messages() {
    const APP: &str = "EXACT_TEST_MESSAGES_APP";
    let Some(app) = std::env::var_os(APP) else {
        let app = app();
        let messages = app.path().join("dev.txt");
        let test = Command::new(std::env::current_exe().unwrap())
            .args(["--nocapture", "--exact"])
            .arg(std::thread::current().name().unwrap())
            .env(APP, app.path())
            .stdout(Stdio::null())
            .stderr(fs::File::create(&messages).unwrap())
            .status()
            .unwrap();
        let messages = fs::read_to_string(messages).unwrap();
        assert!(messages.contains("serving") && test.success(), "{messages}");
        return;
    };
    let app = Path::new(&app);
    let mut server = start(app, false);
    assert!(server.refresh().passed);
    eprintln!("serving");
    end(app, server);
    assert_eq!(home(&start(app, false)).0, 200);
}

/// The record leaves out a file that the walk of the app's folder would report, and the walk does
/// not go behind a link.
#[cfg(unix)]
#[test]
fn a_restart_sees_a_linked_folder_and_an_edit_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let (app, shared) = (temp.join("app"), temp.join("shared"));
    let runs = ["one", "two", "three"].map(|name| temp.join(name));
    for folder in [&app, &shared].into_iter().chain(&runs) {
        fs::create_dir(folder).unwrap();
    }
    let word = shared.join("word.ts");
    fs::write(app.join("app.contract"), PAGE).unwrap();
    fs::write(&word, "one").unwrap();
    let keep = |run: &Path| {
        fs::create_dir_all(run.join("gen-1")).unwrap();
        let lookups = [app.join("lib/word.ts")];
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        super::keep(&app, run, &run.join("gen-1"), false, &lookups, later, None);
    };
    let take = |from: &Path, to: &Path| take(&app, &[from.to_owned()], to, false);
    let [one, two, three] = &runs;
    keep(one);
    std::os::unix::fs::symlink("../shared", app.join("lib")).unwrap();
    assert_eq!(take(one, three), None, "the link is new");
    keep(two);
    fs::write(&word, "three").unwrap();
    assert_eq!(take(two, three), None, "the file behind the link changed");
    keep(two);
    assert!(take(two, three).is_some(), "nothing changed");
}

#[test]
fn package_workers_inherit_the_page_policy_even_before_the_restart_build() {
    let app = app();
    let write = |name: &str, text| fs::write(app.path().join(name), text).unwrap();
    write(
        "app.contract",
        "component App:\n  resource x = greet() as shape string\n  view:\n    text x\n",
    );
    fs::create_dir_all(app.path().join("node_modules/words")).unwrap();
    write("node_modules/words/index.ts", "export const word = 'hello'");
    write(
        "app.ts",
        "import {word} from 'words'\nexport function greet() { return word }",
    );
    let check = |server: &DevServer| {
        let stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        let (status, headers, body) = http_request(stream, "GET", "/", "");
        assert_eq!(status, 200);
        let policy = headers
            .lines()
            .find(|s| s.starts_with("Content-Security-Policy: "))
            .expect("missing policy");
        assert!(policy.contains("worker-src 'self' blob:"));
        assert!(!policy.contains("unsafe-"));
        let script = body
            .rsplit_once("<script>")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let hash = exact_static_web::chunk_api::inline_digest(script.as_bytes());
        assert!(policy.contains(&format!("'sha256-{hash}'")));
    };
    let mut server = start(app.path(), false);
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    check(&server);
    end(app.path(), server);
    check(&start(app.path(), false));

    // A release preview can change just the HTTP header, leaving all files identical.
    let mut server = start(app.path(), true);
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    write(
        "app.json",
        r#"{"app":{"id":"com.example.warm","name":"Warm"},"host":{"web":{"csp":{"connect-src":["https://tools.example"]}}}}"#,
    );
    let changed = server.refresh();
    assert!(changed.passed, "{}", changed.summary);
    let stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    let (_, headers, _) = http_request(stream, "GET", "/", "");
    assert!(headers.contains("https://tools.example"), "{headers}");
    assert_ne!(changed.revision, first.revision);
}
