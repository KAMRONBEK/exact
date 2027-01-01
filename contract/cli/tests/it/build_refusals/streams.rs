//! Which targets open a declared stream, and what they refuse.
use super::*;

#[test]
fn every_target_but_android_opens_a_websocket_source() {
    let app = App::new();
    let source = r#"type Update = {
  message: string,
}
source updates() -> Update:
  url "wss://example.test/updates"

component App:
  resource value = updates() as shape Update else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value.message}`
"#;
    app.write("app.contract", source);
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.test","name":"Test"},
          "grants":["net.websocket wss://example.test"],
          "event_streams":{"value":{"on_event":"record","idle_ms":30000}}}"#,
    );
    let run = |target| {
        let mut args = PLAIN.to_vec();
        args.extend(["--target", target]);
        app.run(&args)
    };
    let publish = || {
        let path = app.0.join("app.contract");
        contract::compile_path_mapped_with_omissions_and_warnings(&path, false, &mut Vec::new())
    };
    assert_eq!(publish().unwrap().0.fetches.len(), 1);
    for target in ["ios", "macos", "android", "linux", "windows"] {
        assert!(run(target).status.success(), "{target}");
    }
    std::fs::remove_file(app.0.join("out.plan")).unwrap();
    let errors = diagnostics(&run("tvos"), 1);
    assert_eq!(errors[0]["id"], "source-line", "{errors:?}");
    assert_eq!(errors[0]["line"], 4);
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("an iOS, macOS, Android, Linux or Windows build"));
    assert!(!app.0.join("out.plan").exists());
    // A browser cannot set a request header.
    let header = |line: &str| {
        let line = format!("/updates\"\n  header {line}\n");
        app.write("app.contract", &source.replace("/updates\"\n", &line));
    };
    header(r#""Authorization" "Bearer key""#);
    for target in ["ios", "macos", "android", "linux", "windows"] {
        assert!(run(target).status.success(), "{target}");
    }
    let refused = publish().err().unwrap();
    assert!((refused[0].message).contains("A browser cannot set `Authorization`"));
    header(r#""Sec-WebSocket-Key" "key""#);
    assert_eq!(diagnostics(&run("ios"), 1)[0]["id"], "source-line");
    let protocol = r#""Sec-WebSocket-Protocol" "prices""#;
    header(protocol);
    assert!(run("ios").status.success());
    header(&format!("{protocol}\n  header {protocol}"));
    let errors = diagnostics(&run("ios"), 1);
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("is written twice"), "{message}");
}

#[test]
fn a_target_without_a_stream_reader_refuses_the_declaration() {
    let app = App::new();
    let source = r#"source updates() -> string:
  url "https://example.test/updates"
component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value}`
"#;
    app.write("app.contract", source);
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},
      "event_streams":{"value":{"on_event":"record"}}}"#;
    app.write("app.json", manifest);
    for target in ["ios", "macos", "android", "linux", "windows", "web"] {
        let mut args = PLAIN.to_vec();
        args.extend(["--target", target]);
        let run = app.run(&args);
        assert!(run.status.success(), "{target}: {run:?}");
    }
    let errors = diagnostics(&app.run(PLAIN), 1);
    assert_eq!(errors[0]["id"], "event-stream-target");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("answers once"));
    // A name outside the root component is an error on a native target too.
    app.write("app.json", &manifest.replace("\"value\"", "\"other\""));
    let mut args = PLAIN.to_vec();
    args.extend(["--target", "ios"]);
    let errors = diagnostics(&app.run(&args), 1);
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("must select one declared root resource"));
}

/// Only a web page has a server to complete the path of `origin serving`.

#[test]
fn a_native_stream_needs_an_absolute_address() {
    let app = App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.test","name":"Test"},
          "event_streams":{"value":{"on_event":"record"}}}"#,
    );
    let write = |address: &str, gate: &str| {
        let source = format!(
            r#"type Page = {{ platform: string }}
source updates() -> string:
  {address}
component App:
  resource page = exactPage() as shape Page
  derive web = page.platform == "web"
  state open = true
  resource value = updates(){gate} as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${{count}} ${{value}}`
"#
        );
        app.write("app.contract", &source);
    };
    let run = |address: &str, gate: &str, target: &str| {
        write(address, gate);
        app.run(&[PLAIN, &["--target", target]].concat())
    };
    let path = "origin serving\n  url \"/updates\"";
    let full = "url \"https://example.test/updates\"";
    for target in ["ios", "macos", "android", "linux", "windows"] {
        assert!(run(full, "", target).status.success(), "{target}");
        for gate in ["", " when open", " when open || web"] {
            let errors = diagnostics(&run(path, gate, target), 1);
            assert_eq!(errors[0]["id"], "source-line", "{target}{gate}: {errors:?}");
            assert_eq!(errors[0]["line"], 3);
            let message = errors[0]["message"].as_str().unwrap();
            assert!(message.contains("write an absolute `url`"), "{message}");
        }
        // The gate never opens the stream here.
        for gate in [" when web", " when open && page.platform == \"web\""] {
            let run = run(path, gate, target);
            assert!(run.status.success(), "{target}{gate}: {run:?}");
        }
    }
    for address in [path, full] {
        write(address, "");
        let entry = app.0.join("app.contract");
        contract::compile_path_mapped_with_omissions(&entry, false).unwrap();
    }
}

#[test]
fn the_accept_header_of_a_stream_selects_ndjson_and_nothing_else() {
    let app = App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.test","name":"Test"},
          "event_streams":{"value":{"on_event":"record"}}}"#,
    );
    let rows = |header: &str| {
        let source = format!(
            r#"source updates(kind: string) -> string:
  url "https://example.test/updates"
{header}component App:
  resource value = updates("application/x-ndjson") as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${{count}} ${{value}}`
"#
        );
        let plan = contract::compile(&source).unwrap();
        contract::Manifest::read(&app.0)
            .unwrap()
            .native_streams(&plan, true, false)
    };
    assert_eq!(rows("").unwrap(), "value record - - 60000 0 0");
    let ndjson = rows("  header \"accept\" \"Application/X-NDJSON\"\n");
    assert_eq!(ndjson.unwrap(), "value record - - 60000 0 1");
    // The build chooses the reader, so an argument cannot name the format.
    for value in ["application/json", "{kind}"] {
        let refusal = rows(&format!("  header \"Accept\" \"{value}\"\n")).unwrap_err();
        assert!(refusal.contains("`application/x-ndjson`"), "{refusal}");
    }
}

#[test]
fn a_stream_with_a_second_source_is_refused_by_name() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"source updates() -> string:
  url "https://example.test/updates"
source saved() -> string:
  url "https://example.test/saved"
component App:
  resource value = updates() as shape string else saved()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value}`
"#,
    );
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.test","name":"Test"},
          "event_streams":{"value":{"on_event":"record"}}}"#,
    );
    for target in ["web", "ios"] {
        let mut args = PLAIN.to_vec();
        args.extend(["--target", target]);
        let errors = diagnostics(&app.run(&args), 1);
        assert_eq!(errors[0]["line"], 6, "{errors:?}");
        let message = errors[0]["message"].as_str().unwrap();
        assert!(
            message.contains("`value` has a second source after `else`"),
            "{message}"
        );
    }
}
