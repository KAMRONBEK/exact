use super::run;
use serde_json::json;
use sha2::{Digest, Sha256};

#[test]
fn migration_updates_fit_and_record_copies_together() {
    let source = br#"shape Row
  id: string
  label: string

fn relabel(r: Row) -> Row = Row(r, label="next")

component App
  state item = Row(id="1", label="hello")
  view
    text item.label -exact-fit="shrink"
"#;
    let (out, dir) = run(
        "exact migrate app.contract --write",
        &[("app.contract", source)],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let after = std::fs::read_to_string(dir.0.join("app.contract")).unwrap();
    assert!(after.contains(r#"text-fit="shrink 50%""#), "{after}");
    assert!(after.contains(r#"r with { label: "next" }"#), "{after}");
    let checked = exact_cli::run(&["check".into(), "app.contract".into()], &dir.0);
    assert_eq!(checked.exit_code, 0, "{:?}", checked.findings);
}

#[test]
fn migration_refuses_a_computed_fit_without_writing() {
    let source =
        b"component App\n  state fit = \"shrink\"\n  view\n    text \"Title\" -exact-fit=fit\n";
    let (out, dir) = run(
        "exact migrate app.contract --write",
        &[("app.contract", source)],
    );
    assert_eq!(out.exit_code, 1);
    assert!(out.findings[0].message.contains("[syntax-migrate-fit]"));
    assert_eq!(std::fs::read(dir.0.join("app.contract")).unwrap(), source);
}

#[test]
fn migration_checklist_inspects_the_named_project_without_writing() {
    let old = b"shape Entry\n  id: string\n\ncomponent App\n  view\n    text \"Hello\"\n";
    let copy = b"type Entry = { id: string }\ncomponent App:\n  state entry = Entry(id=\"a\")\n  derive next = Entry(entry, id=\"b\")\n  view:\n    text next.id\n";
    let manifest = br#"{
        "app": {"id": "example.diary", "name": "Diary"},
        "intents": {"tools": {"log": {
            "title": "Log",
            "apple": {"systemImage": "pencil", "openOnFailure": true, "tool": "log"},
            "parameters": {"meal": {"title": "Meal", "prompt": "Which meal?"}}
        }}}
    }"#;
    let digest = format!("{:x}", Sha256::digest(manifest));
    let (out, dir) = run(
        "exact migrate port --from-exact2",
        &[
            ("port/app.json", manifest),
            ("port/.shells/app-source.sha256", digest.as_bytes()),
            (
                "port/.shells/app.json",
                br#"{"app":{"id":"example.diary","name":"Diary"}}"#,
            ),
            ("port/views/welcome.contract", old),
            ("port/copy.contract", copy),
            ("port/broken.contract", b"component :\n"),
            (
                "port/current.contract",
                b"component App:\n  view:\n    text \"Hi\"\n",
            ),
            (
                "port/modules/speech/module.contract",
                b"module:\n  async transcribe() -> string\n",
            ),
            ("port/views/.vendor/sub/module.contract", b"module:\n"),
            ("port/node_modules/old.contract", old),
            ("outside.contract", old),
        ],
    );
    let steps = out.result["checklist"].as_array().unwrap();
    let steps = steps
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    for keyword in [
        "defer fetch",
        "release fetch",
        "stored secret",
        "restore",
        "expect request",
        "scrollIntoView",
        "expect layout",
        "auth.web.origin",
        "auth.web.additionalClients",
        "auth.apple.additionalClients",
    ] {
        assert!(steps.contains(keyword), "{keyword}: {steps}");
    }
    assert!(!steps.contains(".vendor"), "{steps}");
    assert!(!steps.contains("speech/module.contract"), "{steps}");
    let manifest_steps: Vec<_> = steps
        .lines()
        .filter(|s| s.starts_with("app.json"))
        .collect();
    assert_eq!(manifest_steps.len(), 1, "{steps}");
    assert!(
        manifest_steps.iter().all(|step| !step.contains("Replace")),
        "{steps}"
    );
    assert!(
        manifest_steps[0].starts_with("app.json#/intents/tools/log/apple/tool: "),
        "{steps}"
    );
    assert_eq!(
        std::fs::read(dir.0.join("port/app.json")).unwrap(),
        manifest
    );
    assert!(steps.contains("views/welcome.contract: ready"), "{steps}");
    assert!(steps.contains("broken.contract:1:"), "{steps}");
    assert!(steps.contains("copy.contract: ready"), "{steps}");
    assert_eq!(
        std::fs::read(dir.0.join("port/copy.contract")).unwrap(),
        copy
    );
    assert!(steps.contains("current.contract: unchanged"), "{steps}");
    for absent in ["outside.contract", "node_modules"] {
        assert!(!steps.contains(absent), "{steps}");
    }
    assert_eq!(
        std::fs::read(dir.0.join("port/views/welcome.contract")).unwrap(),
        old
    );
}

/// `exact check` accepts an app on exactly the hosts that the checklist names for its data.
#[test]
fn migration_agrees_with_check_about_data() {
    const ALL: [&str; 6] = ["web", "ios", "macos", "android", "linux", "windows"];
    let app = json!({"id": "org.example.books", "name": "Books"});
    let rows = |types: &str, order: &str, state: &str, control: &str| {
        format!(
            "{types}type Book = {{ id: string, title: string }}\n\
             collection books: Book key id origin:\n  order (title)\n{order}\
             component App:\n{state}  view:\n    column:\n{control}\
             \x20     list virtualized=true height=384 estimated-item-height=48:\n\
             \x20       for b in books:\n          row height=48:\n            text b.title\n"
        )
    };
    let account = "type Account = { state: string, subject: string, error: string }\n";
    let partition = "  partition account keep-sealed\n";
    let signed_in = "  resource account = exactAccount() as shape Account\n";
    let auth = json!({"app": app, "auth": {
        "kind": "oauth2-pkce",
        "issuer": "https://id.example.com",
        "authorizationEndpoint": "https://id.example.com/authorize",
        "tokenEndpoint": "https://id.example.com/token",
        "clientId": "books",
        "scopes": ["openid"],
        "callback": "org.example.books:/oauth",
        "secret": "auth.access_token"
    }});
    let stream = |scheme: &str, grants: &[&str]| {
        let source = format!(
            "source feed() -> string:\n  url \"{scheme}://example.com/feed\"\n\
             component App:\n  resource last = feed() as shape string\n  state log = \"\"\n\
             \x20 action record:\n    log = last\n  view:\n    text log\n"
        );
        let manifest = json!({
            "app": app,
            "grants": grants,
            "event_streams": {"last": {"on_event": "record"}}
        });
        (manifest, source)
    };
    let (events, sse) = stream("https", &[]);
    let (sockets, websocket) = stream("wss", &["net.websocket wss://example.com"]);
    let plain = json!({ "app": app });
    let cases = [
        (
            "collection: the web, macOS, Linux, Android and standalone iOS admit local rows.",
            &plain,
            rows("", "", "", ""),
            &["web", "ios", "macos", "android", "linux"][..],
        ),
        (
            "iOS, macOS and Linux admit account rows.",
            &auth,
            rows(account, partition, signed_in, ""),
            &["ios", "macos", "linux"],
        ),
        (
            "On Linux, the windows of an app share its local rows.",
            &plain,
            rows(
                "routes nav:\n  home \"/\"\n",
                "",
                "  action another:\n    openWindow(path(\"home\"))\n",
                "      button \"Another\" press=another\n",
            ),
            // Android opens the second window, which then closes.
            &["web", "ios", "macos", "android", "linux"],
        ),
        (
            "On macOS and iPad, an app can open several windows over local or account rows.",
            &auth,
            rows(
                &format!("routes nav:\n  home \"/\"\n{account}"),
                partition,
                &format!("{signed_in}  action another:\n    openWindow(path(\"home\"))\n"),
                "      button \"Another\" press=another\n",
            ),
            &["ios", "macos"],
        ),
        (
            "persist: declare root settings on all six hosts.",
            &plain,
            "component App:\n  state units = \"metric\" persist\n  view:\n    text units\n".into(),
            &ALL,
        ),
        (
            "streams: all six hosts support declared SSE, NDJSON and WebSocket streams",
            &events,
            sse,
            &ALL,
        ),
        (
            "streams: all six hosts support declared SSE, NDJSON and WebSocket streams",
            &sockets,
            websocket,
            &ALL,
        ),
    ];
    for (claim, manifest, source, hosts) in cases {
        let manifest = manifest.to_string();
        let (out, dir) = run(
            "exact migrate --from-exact2",
            &[
                ("app.json", manifest.as_bytes()),
                ("app.contract", source.as_bytes()),
            ],
        );
        let accepted: Vec<_> = ALL
            .into_iter()
            .filter(|host| exact_cli::run(&["check".into(), (*host).into()], &dir.0).exit_code == 0)
            .collect();
        assert_eq!(accepted, hosts, "{claim}\n{source}");
        let steps = out.result["checklist"].as_array().unwrap();
        assert!(
            steps.iter().any(|s| s.as_str().unwrap().contains(claim)),
            "{claim}: {steps:?}"
        );
    }
}
