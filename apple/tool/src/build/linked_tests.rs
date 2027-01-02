use super::*;

/// A bundle that a build has staged, and the one that an earlier build published.
fn slot(dir: &Path, build: &str) -> Slot {
    let stage = dir.join(build);
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join("app.plan"), build).unwrap();
    Slot {
        record: dir.join(RECORD),
        map: dir.join("link.map"),
        published: dir.join("published"),
        stage,
        #[cfg(target_os = "macos")]
        editor: None,
    }
}

fn digests(rows: &[(&str, &str)]) -> Digests {
    let row = |(name, text): &(&str, &str)| (name.to_string(), digest(text.as_bytes()));
    rows.iter().map(row).collect()
}

/// Link `text` into the staged bundle and publish it.
fn link(slot: &Slot, inputs: &Digests, text: &str) {
    let staged = files(&slot.stage, &Default::default()).unwrap();
    fs::create_dir_all(slot.stage.join("Example.bundle")).unwrap();
    fs::create_dir_all(slot.stage.join("_CodeSignature")).unwrap();
    for file in [
        "App",
        "Example.bundle/words",
        "_CodeSignature/CodeResources",
    ] {
        fs::write(slot.stage.join(file), text).unwrap();
    }
    fs::write(&slot.map, text).unwrap();
    slot.record(inputs.clone(), &staged, &Default::default())
        .unwrap();
    let _ = fs::remove_dir_all(&slot.published);
    fs::rename(&slot.stage, &slot.published).unwrap();
}

#[test]
fn a_build_takes_the_last_link_only_while_every_input_is_the_same() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let first = digests(&[("Meter.swift", "ready"), ("app.json", "{}")]);
    let start = slot(dir, "first");
    let why = |slot: &Slot, inputs: Result<Digests>| slot.restore(&inputs).unwrap();
    assert!(why(&start, Ok(first.clone()))
        .unwrap()
        .contains("no earlier link"));
    link(&start, &first, "linked");

    let next = slot(dir, "second");
    for (inputs, reason) in [
        (
            digests(&[("Meter.swift", "changed"), ("app.json", "{}")]),
            "Meter.swift",
        ),
        (digests(&[("app.json", "{}")]), "Meter.swift"),
        (
            digests(&[
                ("Icon.png", ""),
                ("Meter.swift", "ready"),
                ("app.json", "{}"),
            ]),
            "Icon.png",
        ),
    ] {
        assert_eq!(why(&next, Ok(inputs)).unwrap(), format!("{reason} changed"));
    }
    assert_eq!(
        why(&next, Err("Icon.png: denied".into())).unwrap(),
        "Icon.png: denied"
    );
    assert_eq!(
        files(&next.stage, &Default::default()).unwrap(),
        digests(&[("app.plan", "second")])
    );

    assert_eq!(why(&next, Ok(first.clone())), None);
    let rows = [
        ("App", "linked"),
        ("Example.bundle/words", "linked"),
        ("app.plan", "second"),
    ];
    assert_eq!(
        files(&next.stage, &Default::default()).unwrap(),
        digests(&rows)
    );

    let third = slot(dir, "third");
    fs::remove_file(&third.map).unwrap();
    let error = why(&third, Ok(first.clone())).unwrap();
    assert!(error.contains("another link.map"), "{error}");
    fs::write(&third.map, "linked").unwrap();
    fs::write(third.published.join("App"), "another").unwrap();
    assert!(why(&third, Ok(first.clone()))
        .unwrap()
        .contains("another App"));
    assert_eq!(
        files(&third.stage, &Default::default()).unwrap(),
        digests(&[("app.plan", "third")])
    );
}

#[test]
fn a_provider_reuses_only_the_same_rust_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let object = dir.path().join("world-table-isolated.o");
    fs::write(&object, "first").unwrap();
    let inputs = || drawing_inputs(true, true, Some(&object));
    let first = slot(dir.path(), "first");
    link(&first, &inputs().unwrap(), "executable");
    let same = slot(dir.path(), "same");
    assert_eq!(same.restore(&inputs()).unwrap(), None);
    fs::write(&object, "second").unwrap();
    let next = slot(dir.path(), "changed");
    assert_eq!(
        next.restore(&inputs()).unwrap().as_deref(),
        Some("the Rust drawing changed")
    );
    assert!(drawing_inputs(true, false, Some(&object)).is_err());
    assert!(drawing_inputs(true, true, None).is_err());
}

#[test]
fn a_file_saved_during_the_link_leaves_no_record() {
    let read = |text| Ok(digests(&[("Meter.swift", text)]));
    let denied = || Err("Meter.swift: denied".into());
    assert_eq!(unchanged(read("one"), read("one")), read("one").ok());
    for (before, after) in [
        (read("one"), read("two")),
        (read("one"), denied()),
        (denied(), read("one")),
    ] {
        assert_eq!(unchanged(before, after), None);
    }
}

#[test]
fn a_link_that_changes_a_staged_file_leaves_no_record() {
    let temp = tempfile::tempdir().unwrap();
    let slot = slot(temp.path(), "first");
    let staged = files(&slot.stage, &Default::default()).unwrap();
    fs::write(slot.stage.join("app.plan"), "linked").unwrap();
    slot.record(Digests::new(), &staged, &Default::default())
        .unwrap();
    assert!(!slot.record.exists());
}

#[test]
fn the_link_reads_the_assets_and_modules_but_the_compiled_sources() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    for file in [
        "app.contract",
        "app.ts",
        "assets/icon.png",
        "modules/meter/ios/Meter.swift",
        "modules/meter/ios/Resources/words.json",
        "modules/meter/notes.md",
        "node_modules/left/index.js",
        "scripts/bench.swift",
        "bench.swift",
        ".exact/build",
    ] {
        fs::create_dir_all(app.join(file).parent().unwrap()).unwrap();
        fs::write(app.join(file), file).unwrap();
    }
    let mut inputs = Digests::new();
    app_files(app, &mut inputs).unwrap();
    let names: Vec<_> = inputs.keys().map(String::as_str).collect();
    let [icon, swift, words] = names[..] else {
        panic!("{names:?}")
    };
    assert!(icon.ends_with("icon.png") && swift.ends_with(".swift") && words.ends_with(".json"));
    #[cfg(unix)]
    {
        for link in ["modules/shared", "modules"] {
            let link = app.join(link);
            let _ = fs::remove_dir_all(&link);
            std::os::unix::fs::symlink(app.join("assets"), &link).unwrap();
            let error = app_files(app, &mut inputs).unwrap_err().to_string();
            assert!(error.contains("symbolic link"), "{error}");
        }
    }
}

#[test]
fn a_provider_for_another_platform_is_no_input() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let read = [
        "modules/apple/Hatches.swift",
        "modules/meter/apple/Meter.swift",
        "modules/meter/ios/Resources/web/page.html",
        "modules/web/ios/Page.swift",
    ];
    let other = [
        "modules/meter/android/Meter.kt",
        "modules/meter/linux/lib.rs",
        "modules/meter/macos/Meter.swift",
        "modules/meter/web/index.mjs",
        "modules/meter/windows/lib.rs",
    ];
    for file in read.iter().chain(&other) {
        fs::create_dir_all(app.join(file).parent().unwrap()).unwrap();
        fs::write(app.join(file), "first").unwrap();
    }
    let mut inputs = Digests::new();
    app_files(app, &mut inputs).unwrap();
    assert_eq!(inputs, digests(&read.map(|file| (file, "first"))));
}

#[test]
fn an_icon_in_a_skipped_folder_is_an_input() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let icon = "node_modules/brand/icon.png";
    fs::create_dir_all(app.join(icon).parent().unwrap()).unwrap();
    fs::write(app.join(icon), "first").unwrap();
    let manifest = serde_json::json!({"icons": [{"src": icon}], "app": {"name": "Meter"}});
    let mut inputs = Digests::new();
    app_files(app, &mut inputs).unwrap();
    assert!(inputs.is_empty());
    named_files(app, &manifest, &mut inputs).unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[icon], digest(b"first"));
    #[cfg(unix)]
    {
        let linked = app.join("node_modules/brand/linked.png");
        std::os::unix::fs::symlink(app.join(icon), linked).unwrap();
        let manifest = serde_json::json!({"icons": [{"src": "node_modules/brand/linked.png"}]});
        assert!(named_files(app, &manifest, &mut inputs).is_err());
    }
}

#[test]
fn a_widget_bundles_sources_and_assets_are_link_inputs() {
    let app = tempfile::tempdir().unwrap();
    let mut manifest = contract::Manifest::default();
    let files = [
        ("ios/Widgets/Widget.swift", "first"),
        ("ios/Widgets/Art.xcassets/Contents.json", "{}"),
    ];
    for (name, contents) in files {
        let path = app.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    for bundle in [
        serde_json::json!("ios/Widgets"),
        serde_json::json!({"folder":"ios/Widgets", "product":"ShelfKit"}),
    ] {
        manifest.json = serde_json::json!({"host": {"ios": {"widgetBundle": bundle}}});
        let mut inputs = Digests::new();
        widget_inputs(app.path(), &manifest, &mut inputs).unwrap();
        assert_eq!(inputs, digests(&files));
    }
}

#[test]
fn an_edited_widget_is_an_input_and_the_app_beside_it_is_not() {
    let app = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "example.card", "name": "Card"},
        "widgets": [{"kind": "card", "families": ["systemSmall"], "component": "Card",
            "props": "Props", "refresh": "card", "preview": {"title": "Card"}}]
    });
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let plans = |widget: &str, screen: &str| {
        let source = format!(
            "component Card\n  props\n    title: string\n  view\n    text title{widget}\ntype Props = {{ title: string }}\ncomponent App\n  view\n    text \"{screen}\"\n"
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let mut inputs = Digests::new();
        widget_inputs(app.path(), &manifest, &mut inputs).unwrap();
        inputs
    };
    let first = plans("", "One");
    assert_eq!(first.keys().collect::<Vec<_>>(), ["the widget card"]);
    assert_eq!(first, plans("", "Two"));
    assert_ne!(first, plans(" font-weight=700", "Two"));
}

#[test]
fn an_app_whose_link_reads_further_is_linked_each_time() {
    let part = |further: Further, own: &core_product::Selected, manifest: serde_json::Value| {
        further.part(own, &manifest)
    };
    let (none, core) = (Further::default, core_product::Selected::default());
    let empty = || serde_json::json!({});
    assert_eq!(part(none(), &core, empty()), None);
    let mut watched = core_product::Selected::default();
    watched.watch = Some(contract::WatchEntry {
        source: "watch.contract".into(),
        component: "Watch".into(),
        sync: Vec::new(),
        independent: true,
        watch_state: Vec::new(),
        secrets: Vec::new(),
    });
    let further = |name: &str| Further {
        uniform: name == "the uniform renderer",
        canvas: name == "canvas",
        queries: name == "query",
        served: name == "collection",
        share: false,
        delivery: name == "delivery.json",
        ordered: name == "EXACT_APPLE_ORDER_FILE",
    };
    for (found, name) in [
        (part(none(), &watched, empty()), "watch"),
        (
            part(none(), &core, serde_json::json!({"controls": []})),
            "control",
        ),
        (
            part(none(), &core, serde_json::json!({"share_target": {}})),
            "share",
        ),
        (part(further("canvas"), &core, empty()), "canvas"),
        (part(further("query"), &core, empty()), "query"),
        (part(further("collection"), &core, empty()), "collection"),
        (
            part(further("delivery.json"), &core, empty()),
            "delivery.json",
        ),
        (
            part(further("EXACT_APPLE_ORDER_FILE"), &core, empty()),
            "EXACT_APPLE_ORDER_FILE",
        ),
    ] {
        assert!(
            found.is_some_and(|part| part.contains(name)),
            "{name}: {found:?}"
        );
    }
}

#[test]
fn the_phone_host_uses_the_target_sdk() {
    let root = root();
    let app = root.join("apps/hello");
    for (simulator, sdk) in [(false, "iphoneos"), (true, "iphonesimulator")] {
        assert_eq!(phone_inputs(&root, &app, simulator).unwrap().1, sdk);
    }
}

#[test]
fn the_phone_host_ignores_edits_even_in_hello() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let app = root.join("apps/hello");
    fs::create_dir_all(&app).unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "first").unwrap();
    crate::run_in(&root, "git", &strings(&["init", "-q"])).unwrap();
    crate::run_in(&root, "git", &strings(&["add", "-A"])).unwrap();
    let key = || checkout(&root, &phone_inputs(&root, &app, false).unwrap().0).unwrap();
    let first = key();
    fs::write(source, "edited").unwrap();
    assert_eq!(key(), first);
    fs::write(root.join("Host.swift"), "edited").unwrap();
    assert_ne!(key(), first);
}

#[test]
fn the_checkout_key_follows_each_edit_that_git_shows() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let app = root.join("apps/meter");
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let git = |args: &[&str]| crate::run_in(&root, "git", &strings(args)).unwrap();
    git(&["init", "-q"]);
    write(".gitignore", "target/\n");
    write("apple/App.swift", "one");
    write("apps/meter/app.contract", "one");
    write("docs/guide.md", "one");
    git(&["add", "-A"]);
    let key = || checkout(&root, std::slice::from_ref(&app)).unwrap();
    let mut last = key();
    for (file, text, counts) in [
        ("apps/meter/app.contract", "two", false),
        ("apps/meter/new.contract", "one", false),
        ("docs/guide.md", "two", false),
        ("target/App.o", "one", false),
        ("apple/App.swift", "two", true),
        ("apple/App.swift", "six", true),
        ("apple/New.swift", "one", true),
        ("apple/New.swift", "two", true),
    ] {
        write(file, text);
        let now = key();
        assert_eq!(now != last, counts, "{file}: {text}");
        last = now;
    }
    fs::remove_file(root.join("apple/App.swift")).unwrap();
    assert_ne!(key(), last);
    git(&["add", "-A"]);
    last = key();
    // Git names these folders as one path each.
    write("clone/.git/HEAD", "ref: refs/heads/main\n");
    write("clone/.git/objects/info/none", "");
    write("clone/.git/refs/none", "");
    assert_ne!(key(), last);
    #[cfg(unix)]
    {
        last = key();
        std::os::unix::fs::symlink(temp.path(), root.join("node_modules")).unwrap();
        assert_ne!(key(), last);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_running_program_has_the_uuid_of_its_file() {
    let file = std::env::current_exe().unwrap().display().to_string();
    let named = crate::run("xcrun", &strings(&["dwarfdump", "--uuid", &file])).unwrap();
    let digits = |text: &str| text.replace('-', "").to_lowercase();
    let uuid = digits(named.split(' ').nth(1).unwrap());
    assert_eq!(program().unwrap(), uuid);
}

/// A development app keeps running while its link has the same inputs.
#[test]
fn unchanged_transport_code_compiles_to_the_same_archive() {
    let dir = tempfile::tempdir().unwrap();
    let sdk = strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]);
    let sdk = sdk_tool("xcrun", &sdk).unwrap();
    let triple = "arm64-apple-ios18.0-simulator";
    let [first, second] = [(); 2]
        .map(|()| fs::read(transport::archive(dir.path(), &sdk, triple, true).unwrap()).unwrap());
    assert!(first == second);
}

#[test]
fn restoring_a_link_keeps_only_the_current_extension() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let first = slot(temp.path(), "first");
    let path = PathBuf::from("PlugIns/Keyboard.appex");
    let products = extensions::Staged::from([(
        path.clone(),
        extensions::Receipt {
            id: "org.example.editor.keyboard".into(),
            sha256: "first".into(),
        },
    )]);
    fs::create_dir_all(first.stage.join(&path))?;
    fs::write(first.stage.join(path.join("dictionary")), "first")?;
    let staged = files(&first.stage, &products)?;
    assert_eq!(staged, digests(&[("app.plan", "first")]));
    fs::write(first.stage.join("App"), "linked")?;
    fs::write(&first.map, "map")?;
    first.record(Digests::new(), &staged, &products)?;
    fs::rename(first.stage, first.published)?;
    let next = slot(temp.path(), "next");
    let keys = next.stage.join("PlugIns/Keys.appex");
    fs::create_dir_all(&keys)?;
    fs::write(keys.join("dictionary"), "second")?;
    assert_eq!(next.restore(&Ok(Digests::new()))?, None);
    assert!(!next.stage.join(path).exists());
    assert_eq!(fs::read_to_string(keys.join("dictionary"))?, "second");
    assert_eq!(fs::read_to_string(next.stage.join("App"))?, "linked");
    Ok(())
}

#[test]
fn rebuilding_replaces_the_previous_ios_resources() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Palette.app");
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({"host":{"ios":{"resources":{"Gallery":"levels"}}}});
    fs::create_dir(dir.path().join("levels")).unwrap();
    let file = dir.path().join("levels/first");
    for value in ["one", "two"] {
        fs::write(&file, value).unwrap();
        publication::prepare_bundle(&bundle).unwrap();
        exact_apple_stamp::stamp::ios_resources(dir.path(), &manifest, Some(&bundle)).unwrap();
        assert_eq!(
            fs::read_to_string(bundle.join("Gallery/first")).unwrap(),
            value
        );
    }
    publication::prepare_bundle(&bundle).unwrap();
    assert!(!bundle.join("Gallery").exists());
}

#[test]
fn directory_resource_edits_invalidate_the_link() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("levels")).unwrap();
    for resources in [
        serde_json::json!({"Gallery":"levels"}),
        serde_json::json!([{"from":"levels","to":"Gallery"}]),
    ] {
        let manifest = serde_json::json!({"host":{"ios":{"resources":resources}}});
        let inputs = |text| {
            fs::write(dir.path().join("levels/first"), text).unwrap();
            let mut files = Digests::new();
            named_files(dir.path(), &manifest, &mut files).unwrap();
            files
        };
        assert_ne!(inputs("one"), inputs("two"));
    }
}

#[test]
fn staged_resources_must_be_data_and_leave_bundle_entries_intact() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Palette.app");
    publication::prepare_bundle(&bundle).unwrap();
    fs::write(bundle.join("Straße"), "existing").unwrap();
    let mut manifest = contract::Manifest::default();
    manifest.name = "My Palette".into();
    for (name, contents) in [
        ("STRASSE/file", "data"),
        ("MyPalette", "data"),
        ("Gallery/script", "#!/bin/sh"),
    ] {
        fs::write(dir.path().join("input"), contents).unwrap();
        manifest.json = serde_json::json!({"host":{"ios":{"resources":{(name):"input"}}}});
        assert!(
            exact_apple_stamp::stamp::ios_resources(dir.path(), &manifest, Some(&bundle)).is_err(),
            "{name}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_phone_save_refuses_a_changed_manifest_without_linking() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let out = root.join("build");
    fs::create_dir(&out).unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let manifest = serde_json::json!({"app":{"id":"org.example.phone","name":"First"}});
    let mut inputs = Digests::from(tools(&[root.canonicalize().unwrap()], "iphoneos").unwrap());
    named_files(root, &manifest, &mut inputs).unwrap();
    inputs.insert("what the app uses".into(), "old".into());
    let old = Linked {
        inputs,
        ..Default::default()
    };
    fs::write(out.join(RECORD), serde_json::to_vec(&old).unwrap()).unwrap();
    fs::write(
        root.join("app.json"),
        manifest.to_string().replace("First", "Next"),
    )
    .unwrap();
    let error = actor::save_phone(root, &out, false)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("app.json changed") && error.contains("rebuild"),
        "{error}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_phone_link_identifies_the_compiled_app_code() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource title = titleText() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    let build = app_code::Build {
        app,
        manifest: &serde_json::json!({}),
        work: app.join("work"),
        target: catalogue::target(false),
        minimum: "16.0",
        plan: None,
    };
    let read = |title: &str| {
        let code = r#"#include "exact_types.h"
typedef struct { int unused; } Page;
static void titleText(Page *app, exact_call *call) {
    (void)app;
    exact_answer_titleText(call, exact_str_lit("TITLE"));
}
EXACT_EXPORT(Page, titleText);
"#;
        fs::write(app.join("app.c"), code.replace("TITLE", title)).unwrap();
        app_code_digest(&build).unwrap()
    };
    let first = read("first");
    assert_eq!(read("first"), first);
    assert_ne!(read("second"), first);
}
