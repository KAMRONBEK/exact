use super::*;

#[test]
fn only_a_word_edit_can_update_the_open_page() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"com.example.words","name":"Words"}}"#,
    )
    .unwrap();
    let source = include_str!("../../../../apps/web-fixture/texts/app.contract");
    let contract = root.join("app.contract");
    fs::write(
        &contract,
        source.replace("column:", r#"column width="100%" padding=8:"#),
    )
    .unwrap();
    let strings = root.join("strings");
    fs::create_dir(&strings).unwrap();
    let en = r#"{"count":"{n} items","add":"Add"}"#;
    let de = r#"{"count":"{n} Dinge","add":"Mehr"}"#;
    fs::write(strings.join("en.json"), en).unwrap();
    fs::write(strings.join("de.json"), de).unwrap();
    let mut server = DevServer::bind(root, Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    assert!(first
        .warnings
        .iter()
        .any(|w| w.contains("lower-width-padding")));
    let mut save = |tag: &str, text: &str| {
        let path = strings.join(format!("{tag}.json"));
        if text.is_empty() {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, text).unwrap();
        }
        let old = server.state.active.lock().unwrap().revision.clone();
        let outcome = server.publish(false, Some(&path), || false);
        let version = request(
            &server,
            "GET",
            &format!("/__exact_dev/version?{old}&texts"),
            "",
        )
        .2;
        (outcome, version)
    };
    let (updated, version) = save("de", &de.replace("Mehr", "Weiter"));
    assert_eq!(version, format!("{} de", updated.revision));
    let (updated, version) = save("en", &en.replace("Add", "More"));
    assert_eq!(version, format!("{} en", updated.revision));
    assert_eq!(updated.warnings, first.warnings);
    let extra = r#"{"count":"{n} items","add":"Add","extra":"Word"}"#;
    let (added, version) = save("en", extra);
    assert!(added.passed, "{}", added.summary);
    assert_eq!(version, added.revision);
    let (unused, _) = save("en", &extra.replace("Word", "Another"));
    assert_eq!(unused.revision, added.revision);
    let (used, version) = save("en", &extra.replace("Add", "More"));
    assert_eq!(version, format!("{} en", used.revision));
    for (tag, text, pass) in [
        ("fr", de, true),
        ("fr", "", true),
        ("en", &en.replace("Add", "{who}"), false),
        ("en", en, true),
        ("de", r#"{"count":"{n} Dinge"}"#, true),
        ("de", r#"{"count":"{wrong} Dinge"}"#, false),
        ("de", "{", false),
        ("de", de, true),
    ] {
        let (result, version) = save(tag, text);
        assert_eq!(result.passed, pass, "{}", result.summary);
        assert_eq!(version, result.revision);
    }

    // An unread bound input produces a publisher warning that needs a fresh build.
    fs::write(
        &contract,
        format!("{source}      input value=count.toString() aria-label=\"Count\"\n"),
    )
    .unwrap();
    let warned = server.refresh();
    assert!(warned.passed, "{}", warned.summary);
    assert!(warned
        .warnings
        .iter()
        .any(|w| w.contains("web.control-readonly")));
    let path = strings.join("en.json");
    fs::write(&path, en.replace("Add", "More")).unwrap();
    let full = server.publish(false, Some(&path), || false);
    assert!(full.passed, "{}", full.summary);
    assert_eq!(full.warnings, warned.warnings);
    assert!(server.state.active.lock().unwrap().translation.is_none());
}

fn split_page() -> String {
    let (mut routes, mut views) = (String::new(), String::new());
    for page in 1..8 {
        routes += &format!("  page{page} \"/page{page}\" render=client\n");
        views += &format!("      if top(nav).name == \"page{page}\":\n        column:\n");
        for row in 0..12 {
            views += &format!("          text `Page {page} row {row} ${{n + {row}}}`\n");
        }
    }
    format!(
        "routes nav:\n  home \"/\" render=client\n{routes}\ncomponent App:\n  state n = 0\n  action visit(url: string):\n    nav = push(nav, url)\n  view:\n    main navigationKey=top(nav).id.toString() navigate=visit:\n      text `Total ${{n}}`\n{views}"
    )
}

/// A page keeps its state through a save of a view that it has not loaded (LLP 1243.001 D6).
#[test]
fn a_saved_view_reaches_the_open_pages_without_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.views","name":"Views"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let source = split_page();
    let save = |text: &str| fs::write(app.join("app.contract"), text).unwrap();
    save(&source);
    let mut server = DevServer::bind(app.clone(), Some(0), false, false).unwrap();
    let ask = |server: &DevServer, revision: &str| {
        let (status, _, body) =
            request(server, "GET", &format!("/__exact_dev/views?{revision}"), "");
        (status == 200).then(|| serde_json::from_str::<serde_json::Value>(&body).unwrap())
    };
    let first = server.rebuild();
    assert!(first.passed, "{}", first.summary);
    let shown = ask(&server, &first.revision).unwrap();

    // Text, and an element that renumbers every later view.
    let edited = source.replace("Page 3 row 1 ", "Page 3 edited ");
    let added = edited.replace(
        "          text `Page 3 row 2 ",
        "          text \"Added\"\n          text `Page 3 row 2 ",
    );
    for text in [&edited, &added] {
        save(text);
        let next = server.refresh();
        let answer = ask(&server, &first.revision).expect("the page takes the view");
        assert_eq!(answer["revision"], next.revision.as_str());
        assert_ne!(answer["paths"]["page3"], shown["paths"]["page3"]);
        assert_eq!(answer["paths"]["page2"], shown["paths"]["page2"]);
    }

    // A start serves the last run's site before it has built, and learns the views from the build.
    let mut active = ActiveState::default();
    {
        let shown = server.state.active.lock().unwrap();
        active.revision.clone_from(&shown.revision);
        active.retained.clone_from(&shown.retained);
    }
    let started = active.revision.clone();
    *server.state.active.lock().unwrap() = Arc::new(active);
    assert_eq!(server.refresh().revision, started);
    save(&edited);
    server.refresh();
    assert!(ask(&server, &started).is_some());

    save(&added.replace("Total ", "Sum "));
    let shared = server.refresh();
    assert_eq!(ask(&server, &first.revision), None);
    let forced = server.rebuild();
    assert_eq!(ask(&server, &shared.revision), None);

    save("component App:");
    assert!(!server.refresh().passed);
    assert_eq!(ask(&server, &forced.revision), None);
    save(&source);
    assert!(server.refresh().passed);
    assert_eq!(ask(&server, &forced.revision), None);
}

#[test]
fn moving_a_provider_keeps_the_open_page_and_updates_its_source_positions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.counter","name":"Counter"}}"#,
    )
    .unwrap();
    let save = |local: &str, part: &str| {
        let app = r#"component App:
  members "./counter.contract"
  provide:
    add
  view:
    Counter()

component Counter:
  inject:
    count: number
    add: action
  view:
    button `${count}` press=add
"#;
        fs::write(
            root.join("app.contract"),
            app.replace("    add\n", &format!("    add\n{local}")),
        )
        .unwrap();
        fs::write(
            root.join("counter.contract"),
            format!(
                "members App:\n  state count = 0\n  action add:\n    count = count + 1\n{part}"
            ),
        )
        .unwrap();
    };
    save("", "  provide:\n    count\n");
    let mut server = DevServer::bind(root.clone(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let updates = format!("/__exact_dev/views?{}", first.revision);
    let original: serde_json::Value =
        serde_json::from_str(&request(&server, "GET", &updates, "").2).unwrap();
    save("    count\n", "");
    let moved = server.refresh();
    assert!(moved.passed, "{}", moved.summary);
    let (status, _, body) = request(&server, "GET", &updates, "");
    assert_eq!(status, 200, "{body}");
    let answer: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer["revision"], moved.revision);
    // A page that has yet to see the save can still ask for the old positions.
    for (revision, line) in [(original, 13), (answer, 14)] {
        let path = revision["paths"]["$sites"].as_str().unwrap();
        let (status, _, sites) = request(&server, "GET", &format!("/{path}"), "");
        assert_eq!(status, 200);
        let sites: serde_json::Value = serde_json::from_str(&sites).unwrap();
        assert_eq!(sites[0]["position"][0], line);
    }

    save("    count = count + 1\n", "");
    let changed = server.refresh();
    assert!(changed.passed, "{}", changed.summary);
    assert_eq!(request(&server, "GET", &updates, "").0, 404);
}

#[test]
fn moving_a_provider_on_the_second_route_updates_the_open_page() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"test.orders","name":"Orders"}}"#,
    );
    let source = r#"routes nav:
  home "/" Home render=build
  orders "/orders" Orders render=build
source load() -> string:
  url "https://orders.example/latest"
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
component Orders:
  members "./orders.contract"
  view:
    Details()
component Details:
  inject:
    latest: string
  view:
    text latest
"#;
    let members = "members Orders:\n  resource latest = load() as shape string else empty()\n";
    let binding = "  provide:\n    latest\n";
    write("app.contract", source);
    write("orders.contract", &format!("{members}{binding}"));
    let mut server = DevServer::bind(root.clone(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let updates = format!("/__exact_dev/views?{}", first.revision);
    let positions = |server: &DevServer| {
        let (status, _, body) = request(server, "GET", &updates, "");
        assert_eq!(status, 200, "{body}");
        let answer: serde_json::Value = serde_json::from_str(&body).unwrap();
        let path = answer["paths"]["$sites"].as_str().unwrap();
        assert!(request(server, "GET", "/orders", "").2.contains(path));
        path.to_owned()
    };
    let old = positions(&server);
    write("orders.contract", members);
    write(
        "app.contract",
        &source.replace(
            "  view:\n    Details()",
            &format!("{binding}  view:\n    Details()"),
        ),
    );
    let moved = server.refresh();
    assert!(moved.passed, "{}", moved.summary);
    assert_ne!(old, positions(&server));
}

/// The policy is a response header, so an open page has to load again to get a new one.
#[test]
fn a_changed_policy_reloads_an_open_page_whose_files_stay_the_same() {
    check_policy_change(false);
}

#[test]
fn a_changed_policy_reloads_a_split_page_whose_files_stay_the_same() {
    check_policy_change(true);
}

fn check_policy_change(split: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    let manifest = |origin: &str| {
        let csp = serde_json::json!({"connect-src": [origin]});
        let app = serde_json::json!({"id": "test.policy", "name": "Policy"});
        let manifest = serde_json::json!({
            "app": app,
            "web_routes": {"client_shell": split},
            "host": {"web": {"csp": csp}}
        });
        write("app.json", &manifest.to_string());
    };
    manifest("https://one.example");
    let source = if split {
        split_page()
            .replace(
                "  state n",
                "  resource x = greet() as shape string\n  state n",
            )
            .replace("Total ", "${x} ")
    } else {
        "component App:\n  state n = 0\n  resource x = greet() as shape string\n  action add:\n    n = n + 1\n  view:\n    button `${x} ${n}` press=add\n".to_owned()
    };
    write("app.contract", &source);
    fs::create_dir_all(root.join("node_modules/words")).unwrap();
    write("node_modules/words/index.ts", "export const word = 'hello'");
    write(
        "app.ts",
        "import {word} from 'words'\nexport function greet() { return word }",
    );
    let mut server = DevServer::bind(root.clone(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let updates = format!("/__exact_dev/views?{}", first.revision);
    let paths = request(&server, "GET", &updates, "").2;
    assert_eq!(paths.contains("page3"), split);
    let edit = if split {
        source.replace("Page 3 row 1 ", "Page 3 edited ")
    } else {
        format!("// Moves every position.\n{source}")
    };
    write("app.contract", &edit);
    let saved = server.refresh();
    assert!(saved.passed, "{}", saved.summary);
    assert_ne!(saved.revision, first.revision);
    assert_eq!(request(&server, "GET", &updates, "").0, 200);

    manifest("https://two.example");
    let changed = server.refresh();
    assert!(changed.passed, "{}", changed.summary);
    assert_ne!(changed.revision, saved.revision);
    let (_, headers, _) = request(&server, "GET", "/", "");
    assert!(headers.contains("https://two.example"), "{headers}");
    assert_eq!(request(&server, "GET", &updates, "").0, 404);
}

#[test]
fn an_unchanged_language_sends_no_body_on_reload() {
    let site = tempfile::tempdir().unwrap();
    let words = site.path().join("exact-texts");
    fs::create_dir(&words).unwrap();
    let path = words.join("de.json");
    fs::write(&path, "first").unwrap();
    let server = serve_files(site.path());
    let read = |headers| request(&server, "GET", "/exact-texts/de.json", headers);
    let (code, headers, text) = read("");
    assert_eq!((code, text.as_str()), (200, "first"));
    assert!(headers.contains("Cache-Control: private, no-cache"));
    let tag = headers
        .lines()
        .find_map(|s| s.strip_prefix("ETag: "))
        .unwrap();
    let header = format!("If-None-Match: {tag}\r\n");
    let (code, headers, text) = read(&header);
    assert_eq!((code, text.as_str()), (304, ""));
    assert!(!headers.contains("Content-Length:"));
    let repeated = format!("{header}If-None-Match: \"older\"\r\n");
    for headers in [&header, &repeated] {
        let (code, _, text) = request(&server, "GET", "/exact-texts/de.json?v=1", headers);
        assert_eq!((code, text.as_str()), (304, ""), "{headers}");
    }
    fs::write(path, "other").unwrap();
    let (code, _, text) = read(&header);
    assert_eq!((code, text.as_str()), (200, "other"));
}
