use std::fs;

const LIB: &str = "modules/meter/windows/lib.rs";
const MODULE: &str = "modules/meter/module.contract";
const READ: &str = "module:\n  async read() -> string\n";

/// Compile an app of one module, and take the identity of its program.
fn compiled(manifest: &str, files: &[(&str, &str)]) -> Result<Option<String>, String> {
    let app = tempfile::tempdir().unwrap();
    let manifest = format!(r#"{{"packages":["local/meter"],"app":{{"name":"Meter",{manifest}}}"#);
    for (name, text) in [("app.json", &*manifest)].iter().chain(files) {
        let path = app.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    super::super::compile(app.path(), true).map(|package| package.app.providers)
}

fn page(label: &str, show: bool) -> String {
    format!(
        r#"use read from "local/meter"
component App:
  view:
    Panel(show={show})
component Panel(show: bool):
  mutation reading as shape string
  action start:
    send reading = read()
  view:
    column:
      if show:
        button "{label}" press=start
"#
    )
}

#[test]
fn seeded_the_identity_follows_the_app_and_its_providers() {
    let identity = |id: &str, label: &str, provider: &str| {
        let files = [
            ("app.contract", &*page(label, true)),
            (MODULE, READ),
            (LIB, provider),
        ];
        let identity = compiled(&format!(r#""id":"{id}"}}"#), &files).unwrap();
        identity.expect("a program of its own")
    };
    let first = identity("org.exact.one", "Read", "// one");
    assert_eq!(identity("org.exact.one", "Again", "// one"), first);
    assert_ne!(identity("org.exact.two", "Read", "// one"), first);
    assert_ne!(identity("org.exact.one", "Read", "// two"), first);
}

#[test]
fn seeded_app_ts_calls_a_module_that_carries_bytes() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    const CALL: &str = r#"import { shrink } from "local/meter";
export async function size(): Promise<number> {
  return (await shrink({ image: new Uint8Array(3) })).length;
}
"#;
    let build = |script: &str| {
        let files = [
            (
                "app.contract",
                "component App:\n  mutation size as shape number\n  action go:\n    send size = size()\n  view:\n    button \"Go\" press=go\n",
            ),
            (
                MODULE,
                "module:\n  async shrink(image: bytes) -> bytes\n  stream frames: bytes lossless(2)\n",
            ),
            ("modules/meter/rust/lib.rs", "// The build compiles it."),
            ("app.ts", script),
        ];
        compiled(r#""id":"org.exact.one"}"#, &files)
    };
    assert!(build(CALL).unwrap().is_some());
    const READ: &str = r#"import { frames } from "local/meter";
export async function size(): Promise<number> {
  for await (const frame of frames()) return frame.length;
  return 0;
}
"#;
    assert!(build(READ).unwrap().is_some());
    let sends = CALL
        .replacen("\n", "\nimport { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\n", 1)
        .replace(".length", ".length + fetch(\"https://a.test\").length");
    let error = build(&sends).unwrap_err();
    assert!(
        error.contains("cannot both call a native module"),
        "{error}"
    );
    // The bytecode leaves this import out.
    let unused = CALL.replacen("\n", "\nimport { fetch } from \"exact:http\";\n", 1);
    assert!(build(&unused).unwrap().is_some());
}

#[test]
fn seeded_a_module_is_checked_where_the_page_never_shows_it() {
    let id = r#""id":"org.exact.one"}"#;
    let hidden = [("app.contract", &*page("Read", false)), (MODULE, READ)];
    let error = compiled(id, &hidden).unwrap_err();
    assert!(error.contains(LIB), "{error}");

    let linked = format!(r#"{id},"link":["local/meter"]"#);
    let files = [
        (
            "app.contract",
            "component App:\n  view:\n    text \"Hello\"\n",
        ),
        (
            MODULE,
            "module:\n  view meter-dial:\n    prop paused: boolean = true\n",
        ),
        (LIB, ""),
    ];
    let error = compiled(&linked, &files).unwrap_err();
    assert!(error.contains("cannot show the native views"), "{error}");
}

#[test]
fn seeded_a_shared_rust_provider_brings_its_crates() {
    const SHARED: &str = "modules/meter/rust/lib.rs";
    let id = r#""id":"org.exact.one"}"#;
    let action = page("Read", true);
    let compiled = |page: &str, declaration, others: &[(&str, &str)]| {
        let mut files = vec![
            ("app.contract", page),
            (MODULE, declaration),
            (SHARED, "compile_error!()"),
            (
                "modules/meter/rust/Cargo.toml",
                "[package]\nname = \"meter\"\n",
            ),
        ];
        files.extend(others);
        compiled(id, &files)
    };
    let lock = |text| ("modules/meter/rust/Cargo.lock", text);
    let error = compiled(&action, READ, &[]).unwrap_err();
    assert!(error.contains("Cargo.toml needs a lock"), "{error}");

    let first = compiled(&action, READ, &[lock("version = 4\n")]).unwrap();
    assert!(first.is_some());
    let picture = format!("{action}        image \"app:/data/modules/meter/a\" alt=\"Meter\"\n");
    assert_ne!(
        first,
        compiled(&picture, READ, &[lock("version = 4\n")]).unwrap()
    );
    let other = compiled(&action, READ, &[lock("version = 3\n")]).unwrap();
    assert_ne!(first, other);
    // A provider for Windows alone comes first, and reads no lock.
    assert_ne!(first, compiled(&action, READ, &[(LIB, "")]).unwrap());

    let resource = r#"use read from "local/meter"
component App:
  resource value = read() as shape string
  view:
    text "Read"
"#;
    let stream = "module:\n  stream read: string latest-value\n";
    let streamed = compiled(resource, stream, &[lock("version = 4\n")]).unwrap();
    assert!(streamed.is_some_and(|digest| Some(digest) != first));
    let present = READ.replace("async", "present");
    let error = compiled(&action, &present, &[lock("version = 4\n")]).unwrap_err();
    assert!(error.contains("Windows runs"), "{error}");
}

#[test]
fn windows_modules_leave_cargo_room_for_import_libraries() {
    use super::module_builds;
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path();
    let builds = |root: &std::path::Path| module_builds(root, Some(local)).unwrap();
    let short = std::path::Path::new("app");
    assert_eq!(builds(short).0, short.join("target/exact-windows/modules"));
    let app = local.join("a".repeat(112));
    let (first, lease) = builds(&app);
    assert!(lease.is_some());
    assert!(first.starts_with(local.join("exact/windows")));
    drop(lease);
    assert_ne!(first, builds(&local.join("b".repeat(112))).0);
    assert_eq!(builds(&app).0, first);
    for unusable in [None, Some(short), Some(app.as_path())] {
        let (folder, lease) = module_builds(&app, unusable).unwrap();
        assert!(lease.is_none());
        assert_eq!(folder, app.join("target/exact-windows/modules"));
    }
}

fn guide_block(start: &str) -> &'static str {
    include_str!("../../../../../modules/PACKAGES.md")
        .split("\n```")
        .filter_map(|part| part.split_once('\n'))
        .map(|(_, code)| code)
        .find(|code| code.starts_with(start))
        .unwrap()
}

#[test]
fn a_picture_paste_links_only_the_reader_and_needs_a_read_grant() {
    let source = contract::root::checkout();
    let fixture = source.join("modules/packages/clipboard/tests/paste-picture");
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        guide_block("use readImage,"),
    )
    .unwrap();
    fs::copy(fixture.join("app.json"), app.path().join("app.json")).unwrap();
    let package = super::super::compile(app.path(), false).unwrap();
    let (stage, _) = package.modules.unwrap();
    let schema: exact_module_schema::ModuleSchema =
        serde_json::from_slice(&stage.files[super::IMAGE]).unwrap();
    assert_eq!(schema.operations.len(), 1);
    let read = &schema.operations[0];
    assert_eq!(read.name, "readImage");
    assert!(read.requires_user_activation && read.requires_foreground);
    let (_, manifest) = super::program(
        (&stage, false, false),
        &source,
        package.runner,
        "picture",
        &[],
        None,
    )
    .unwrap();
    assert!(manifest.contains("clipboard-read-image"));
    assert!(!manifest.contains("clipboard-image"));

    let write = fixture.with_file_name("image").join("app.json");
    fs::copy(write, app.path().join("app.json")).unwrap();
    let error = super::super::compile(app.path(), false).err().unwrap();
    assert!(error.contains("clipboard.read"), "{error}");
}

#[test]
fn a_copy_without_an_image_node_packages_the_picture_and_its_provider() {
    let root = contract::root::checkout().join("modules/packages/clipboard/tests/image");
    let package = super::super::compile(&root, false).unwrap();
    let (_, _, art) = exact_windows_api::decode(&package.bytes, package.runner).unwrap();
    let path = "assets/badge.png";
    assert_eq!(art.pictures[path], fs::read(root.join(path)).unwrap());
    let (stage, _) = package.modules.unwrap();
    let schema: exact_module_schema::ModuleSchema =
        serde_json::from_slice(&stage.files[super::IMAGE]).unwrap();
    assert_eq!(schema.operations.len(), 1);
    assert_eq!(schema.operations[0].name, "writeImage");
    assert!(stage.clipboard_write_image && !stage.clipboard_read_image);
}

#[test]
fn only_copy_sources_use_the_clipboard_limits_even_with_a_send_key() {
    let fixture = contract::root::checkout().join("modules/packages/clipboard/tests/image");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    let file = root.join("assets/badge.png");
    fs::copy(fixture.join("assets/badge.png"), &file).unwrap();
    let page = r#"use writeImage from "@exact/clipboard"
component App:
  state first = true
  mutation copied as shape unit parallel
  action copy(id: string):
    send copied = writeImage(source=(first ? "./assets/badge.png" : "assets/other.png")) key=id
  view:
    column:
      button "Copy" press=copy("badge")
"#;
    fs::copy(&file, root.join("assets/other.png")).unwrap();
    let compile = |text: &str| {
        fs::write(
            root.join("app.contract"),
            format!("{page}      text \"{text}\"\n"),
        )
        .unwrap();
        super::super::compile(root, false)
    };
    fs::write(
        root.join("app.contract"),
        format!("{page}      image \"assets/badge.png\" alt=\"Badge\"\n"),
    )
    .unwrap();
    let package = super::super::compile(root, false).unwrap();
    let (_, plan, _) = exact_windows_api::decode(&package.bytes, package.runner).unwrap();
    fs::write(&file, b"custom").unwrap();
    let errors = exact_windows_api::Art::collect_with(root, &plan, |_, _| true)
        .err()
        .expect("writeImage needs a built-in format even for a displayed picture");
    assert!(errors.iter().any(|e| e.message.contains("writeImage")));
    fs::copy(root.join("assets/other.png"), &file).unwrap();
    let unrelated = compile("assets/example.png").err();
    let mut bytes = Vec::new();
    png::Encoder::new(&mut bytes, 2500, 2000)
        .write_header()
        .unwrap()
        .write_image_data(&vec![0; 5_000_000])
        .unwrap();
    fs::write(&file, &bytes).unwrap();
    fs::write(root.join("assets/unused.png"), &bytes).unwrap();
    let large = compile("assets/unused.png");
    assert!(
        unrelated.is_none() && large.is_ok(),
        "{unrelated:?} {:?}",
        large.as_ref().err()
    );
    let package = large.unwrap();
    let (_, _, art) = exact_windows_api::decode(&package.bytes, package.runner).unwrap();
    assert_eq!(art.pictures.len(), 2);
    assert_eq!(art.pictures["assets/badge.png"], bytes);
    fs::File::create(file)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    assert!(compile("example").err().unwrap().contains("64 MiB"));
}

#[test]
fn an_app_with_pictures_on_the_clipboard_also_plays_a_video() {
    let modules = contract::root::checkout().join("modules/packages/clipboard/tests");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("assets")).unwrap();
    fs::copy(
        modules.join("image/assets/badge.png"),
        root.join("assets/badge.png"),
    )
    .unwrap();
    fs::write(root.join("assets/clip.mp4"), b"clip").unwrap();
    for (fixture, names, answer, call, feature) in [
        (
            "image",
            "writeImage",
            "unit parallel",
            "writeImage(source=\"assets/badge.png\")",
            "clipboard-image",
        ),
        (
            "paste-picture",
            "readImage, ClipboardImage",
            "ClipboardImage",
            "readImage()",
            "clipboard-read-image",
        ),
    ] {
        fs::copy(
            modules.join(fixture).join("app.json"),
            root.join("app.json"),
        )
        .unwrap();
        let page = format!(
            r#"use {names} from "@exact/clipboard"
component App:
  mutation answer as shape {answer}
  action run:
    send answer = {call}
  view:
    column:
      video "assets/clip.mp4"
      button "Run" press=run
"#
        );
        fs::write(root.join("app.contract"), page).unwrap();
        let package = super::super::compile(root, false).unwrap();
        assert_eq!(package.runner.name(), "video");
        let (_, _, art) = exact_windows_api::decode(&package.bytes, package.runner).unwrap();
        assert_eq!(art.videos["assets/clip.mp4"], b"clip");
        let (stage, _) = package.modules.unwrap();
        let program = (&stage, false, false);
        let source = contract::root::checkout();
        let (_, manifest) =
            super::program(program, &source, package.runner, "clip", &[], None).unwrap();
        for feature in ["video", feature] {
            assert!(manifest.contains(&format!("{feature:?}")), "{manifest}");
        }
    }
}

#[test]
#[ignore = "builds generated Windows programs with Cargo"]
fn generated_clipboard_programs_compile_with_and_without_a_surface() {
    let source = contract::root::checkout();
    let root = source.join("modules/packages/clipboard/tests/image");
    let package = super::super::compile(&root, false).unwrap();
    let (stage, _) = package.modules.unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for file in ["Cargo.lock", "rust-toolchain.toml"] {
        fs::copy(source.join(file), dir.join(file)).unwrap();
    }
    for (surface, capture) in [(None, false), (Some([1; 32]), false), (Some([1; 32]), true)] {
        let (files, manifest) = super::program(
            (&stage, false, false),
            &source,
            package.runner,
            "picture",
            &[],
            surface.map(|digest| (digest, capture)),
        )
        .unwrap();
        assert!(manifest.contains("clipboard-image"));
        assert_eq!(manifest.contains("surfaces"), surface.is_some());
        assert_eq!(manifest.contains("canvas-capture"), capture);
        fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        for (path, bytes) in files.files {
            let file = dir.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        assert!(std::process::Command::new(env!("CARGO"))
            .args(["check", "--offline", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .status()
            .unwrap()
            .success());
    }
}

#[test]
fn app_icon_uses_the_desktop_provider() {
    let root = contract::root::sdk_root().join("modules/packages/app-icon/tests/settings");
    let package = super::super::compile(&root, true).unwrap();
    let (stage, _) = package.modules.unwrap();
    let (files, _) = super::program(
        (&stage, false, false),
        contract::root::sdk_root(),
        package.runner,
        "icon",
        &[],
        None,
    )
    .unwrap();
    let main = String::from_utf8_lossy(&files.files["src/main.rs"]);
    assert!(main.contains("fixed_icon::package("));
    assert!(files.files.contains_key("src/fixed_icon.rs"));
}

#[test]
fn login_item_links_on_windows() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"name":"Tray","id":"org.exact.tray"},"packages":["@exact/login-item"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        r#"use loginItem, LoginItem, setLoginItem from "@exact/login-item"
component App:
  resource login = loginItem() as shape LoginItem
  mutation saved as shape LoginItem
  action toggle:
    send saved = setLoginItem(enabled=!login.enabled)
  view:
    column:
      button -exact-menu="status" aria-label="Utility" popovertarget="tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        if current(login):
          button press=toggle popovertarget="tools" popovertargetaction="hide" aria-checked=login.enabled:
            text "Start at login"
      if current(login) && !login.launchedAtLogin:
        text "Opened by hand"
"#,
    )
    .unwrap();
    let package = super::super::compile(root, true).unwrap();
    let (stage, _) = package.modules.unwrap();
    let (files, manifest) = super::program(
        (&stage, false, false),
        contract::root::sdk_root(),
        package.runner,
        "login",
        &[],
        None,
    )
    .unwrap();
    let main = String::from_utf8_lossy(&files.files["src/main.rs"]);
    assert!(main.contains("login_item::package("));
    let schema: exact_module_schema::ModuleSchema =
        serde_json::from_slice(&files.files["src/login_item/schema.json"]).unwrap();
    assert_eq!(schema.streams.len(), 1);
    assert_eq!(schema.operations.len(), 2);
    assert!(schema
        .operations
        .iter()
        .all(|op| op.requires_user_activation && !op.requires_foreground));
    assert!(manifest.contains("login-item"));
}

/// The app of the documentation (`docs/site/pages/platforms/windows.md`).
#[test]
fn reminders_link_with_the_apps_name_and_icon() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let guide = include_str!("../../../../../docs/site/pages/platforms/windows.md");
    let section = guide.split("## Show a reminder").nth(1).unwrap();
    let example = section.split("```contract\n").nth(1).unwrap();
    let example = example.split("```").next().unwrap();
    let mut icon = Vec::new();
    let mut header = png::Encoder::new(&mut icon, 1, 1).write_header().unwrap();
    header.write_image_data(&[90]).unwrap();
    header.finish().unwrap();
    fs::write(root.join("icon.png"), &icon).unwrap();
    fs::write(root.join("app.contract"), example).unwrap();
    let link = |id: &str, icons: &str, dev: bool| {
        let manifest = format!(
            r#"{{"app":{{"id":"{id}","name":"My \"Notes\""}},{icons}"packages":["@exact/notifications"],"grants":["notifications.deliver"]}}"#
        );
        fs::write(root.join("app.json"), manifest).unwrap();
        let package = super::super::compile(root, dev).unwrap();
        let (stage, _) = package.modules.unwrap();
        let sdk = contract::root::sdk_root();
        super::program((&stage, false, false), sdk, package.runner, "", &[], None).unwrap()
    };
    let (stage, manifest) = link(
        "com.example.notes",
        r#""icons":[{"src":"icon.png"}],"#,
        false,
    );
    let source = |name: &str| String::from_utf8_lossy(&stage.files[name]).into_owned();
    assert!(manifest.contains(r#""reminders""#), "{manifest}");
    assert!(manifest.contains(r#""toast-activation""#), "{manifest}");
    assert!(!manifest.contains("taskbar-badge"));
    assert!(source("src/main.rs").contains("|active| Ok(vec![reminders::package(active)?"));
    let module = source("src/reminders/mod.rs");
    for part in [
        r#"ID: &str = "com.example.notes""#,
        "Toasts::new(ID, NAME, ICON).with_activation(active)",
        r#"NAME: &str = "My \"Notes\"""#,
        r#"Some(include_bytes!("icon.png"))"#,
    ] {
        assert!(module.contains(part), "{part} in {module}");
    }
    assert!(!module.contains("permission"), "{module}");
    assert!(!module.contains("with_times"), "{module}");
    assert_eq!(stage.files["src/reminders/icon.png"], icon);
    let schema: exact_module_schema::ModuleSchema =
        serde_json::from_slice(&stage.files["src/reminders/schema.json"]).unwrap();
    let mut slices: Vec<_> = schema.slices.iter().map(|slice| &*slice.name).collect();
    slices.sort();
    assert_eq!(slices, ["dismiss", "local"]);

    let (stage, manifest) = link("com.example.notes", "", true);
    assert!(!manifest.contains("toast-identity"));
    assert!(!manifest.contains("toast-activation"));
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    assert!(module.contains(r#""com.example.notes-dev""#), "{module}");
    assert!(module.contains("ICON: Option<&[u8]> = None"), "{module}");

    // An AppUserModelID has at most 128 characters, and so has an app.id.
    let long = format!("com.{}", "n".repeat(124));
    let (stage, _) = link(&long, "", true);
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    let sender = format!("ID: &str = \"{}-dev\"", &long[..124]);
    assert!(module.contains(&sender), "{module}");
    // Only an app that asks links the read of the person's choice.
    let asking = section.split("```contract\n").nth(3).unwrap();
    let asking = asking.split("```").next().unwrap();
    fs::write(root.join("app.contract"), asking).unwrap();
    let (stage, _) = link("com.example.notes", "", true);
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    assert!(
        module.contains(".map(|package| package.with_permission(|_| allowed(ID)))"),
        "{module}"
    );

    let dismiss = r#"use cancelLocal from "@exact/notifications"
component App:
  action clear:
    cancelLocal(id="note-42")
  view:
    button "Clear" press=clear
"#;
    fs::write(root.join("app.contract"), dismiss).unwrap();
    let (stage, manifest) = link("com.example.notes", "", false);
    assert!(manifest.contains(r#""reminders""#));
    assert!(!manifest.contains("toast-activation"));
    assert!(manifest.contains("toast-identity"));
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    assert!(!module.contains("with_activation"));

    // Only an app with a time links the schedule, also beside a number on its icon.
    let timed = section.split("```contract\n").nth(2).unwrap();
    let timed = timed.split("```").next().unwrap();
    let counts = timed.replacen("use ", "use clearAppBadge, ", 1).replacen(
        "    cancelLocal(",
        "    clearAppBadge()\n    cancelLocal(",
        1,
    );
    for source in [timed, &counts] {
        fs::write(root.join("app.contract"), source).unwrap();
        let (stage, _) = link("com.example.notes", "", false);
        let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
        assert!(
            module.contains("Ahead(Toasts::new(ID, NAME, ICON).with_activation(active.clone()))")
        );
        let times = "package.with_times(ahead, LocalTime)";
        assert!(module.contains(times), "{module}");
    }

    let badge = guide_block("use setAppBadge, clearAppBadge");
    fs::write(root.join("app.contract"), badge).unwrap();
    let (stage, manifest) = link("com.example.notes", "", false);
    assert!(manifest.contains("taskbar-badge"));
    assert!(!manifest.contains(r#""reminders""#));
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    assert!(
        module.contains("badge::Badges(badge::set, None)"),
        "{module}"
    );

    let both = badge
        .replace("use setAppBadge", "use scheduleLocal, setAppBadge")
        .replace(
            "    clearAppBadge()",
            "    clearAppBadge()\n    scheduleLocal(id=\"due\", title=\"Review\")",
        );
    fs::write(root.join("app.contract"), both).unwrap();
    let (stage, manifest) = link("com.example.notes", "", false);
    assert!(manifest.contains("taskbar-badge") && manifest.contains(r#""reminders""#));
    let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
    assert!(module.contains("Some(Box::new(Reminders("), "{module}");

    // An app that only asks posts no toast, so it carries neither the sender nor its picture.
    let asks = |source: &str| {
        source
            .replacen("use ", "use notificationStatus, NotificationStatus, ", 1)
            .replacen(
                "  view:",
                "  resource permission = notificationStatus() as shape NotificationStatus\n  view:",
                1,
            )
    };
    let question = "use  from \"@exact/notifications\"\ncomponent App:\n  view:\n    text \"Hi\"\n";
    let question = asks(question).replace("Status,  from", "Status from");
    for (source, counts) in [(question, false), (asks(badge), true)] {
        fs::write(root.join("app.contract"), source).unwrap();
        let icons = r#""icons":[{"src":"icon.png"}],"#;
        let (stage, manifest) = link("com.example.notes", icons, false);
        assert!(!manifest.contains("toast-activation"));
        assert!(manifest.contains("toast-identity"));
        assert_eq!(manifest.contains("taskbar-badge"), counts);
        assert!(manifest.contains(r#""reminders""#), "{manifest}");
        let module = String::from_utf8_lossy(&stage.files["src/reminders/mod.rs"]);
        assert!(module.contains("allowed(ID)"), "{module}");
        assert_eq!(module.contains("badge::set"), counts, "{module}");
        assert!(
            module.contains("Badges(|_: u32| Ok(()), None)") != counts
                && !module.contains("Toasts")
                && !module.contains("ICON"),
            "{module}"
        );
        assert!(!stage.files.contains_key("src/reminders/icon.png"));
    }
}

fn screenshot_program(read: &str) -> super::super::Package {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    for (name, text) in exact_module_schema::local::install::files("screenshots").unwrap() {
        let file = root.join("modules/screenshots").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let page = include_str!("../../../../../docs/site/pages/platforms/windows.md")
        .split("```contract\n")
        .find(|block| block.starts_with("use saveScreenshot "))
        .unwrap();
    fs::write(root.join("app.contract"), page.split_once("```").unwrap().0).unwrap();
    let manifest = serde_json::json!({
        "app":{"id":"dev.exact.shot","name":"Shot"},
        "packages":["local/screenshots"],
        "grants":[read,"fs.write screenshots:/"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    super::super::compile(root, true).unwrap()
}

#[test]
fn screenshots_bind_the_read_grant_to_the_program() {
    let first = screenshot_program("fs.read app:/data/shot.png");
    let other = screenshot_program("fs.read app:/data/other.png");
    assert_ne!(first.app.providers, other.app.providers);
    let (stage, _) = first.modules.unwrap();
    let api = String::from_utf8_lossy(&stage.files["src/provider0/api.rs"]);
    assert!(api.contains("::copy_screenshot;"));
    assert!(api.contains(r#"const READS: &str = "fs.read app:/data/shot.png";"#));
}

#[test]
#[ignore = "builds the installed provider with Windows Cargo"]
fn installed_screenshots_save_to_a_redirected_folder() {
    let package = screenshot_program("fs.read app:/data/shot.png");
    let (stage, _) = package.modules.unwrap();
    let source = contract::root::checkout();
    let (files, manifest) = super::program(
        (&stage, false, false),
        &source,
        package.runner,
        "shot",
        &[],
        None,
    )
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for file in ["Cargo.lock", "rust-toolchain.toml"] {
        fs::copy(source.join(file), dir.join(file)).unwrap();
    }
    fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    for (name, bytes) in files.files {
        let file = dir.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
    let png =
        fs::read(source.join("modules/packages/clipboard/tests/image/assets/badge.png")).unwrap();
    fs::write(dir.join("shot.png"), &png).unwrap();
    let implementation = dir.join("src/provider0/implementation.rs");
    let mut code = fs::read_to_string(&implementation).unwrap();
    code.push_str(
        r#"
#[test]
fn redirected_save() {
    let app = std::env::current_dir().unwrap();
    let folder = app.join("redirected");
    std::fs::create_dir(&folder).unwrap();
    let run = || save(&app, SaveScreenshotArgs {
        path: "app:/data/shot.png".into(),
        destination: "screenshots:/Shot.png".into(),
    }, || Ok(folder.clone())).unwrap();
    assert_eq!(run(), "saved");
    std::fs::write(app.join("shot.png"), b"second").unwrap();
    assert_eq!(run(), "exists");
}
"#,
    );
    fs::write(implementation, code).unwrap();
    let mut cargo = std::process::Command::new(env!("CARGO"));
    cargo.current_dir(dir);
    if cfg!(windows) {
        cargo.args([
            "test",
            "--offline",
            "--",
            "--exact",
            "provider0::implementation::redirected_save",
        ]);
    } else {
        cargo.args([
            "check",
            "--tests",
            "--offline",
            "--target",
            "x86_64-pc-windows-msvc",
        ]);
    }
    assert!(cargo.status().unwrap().success());
    if cfg!(windows) {
        assert_eq!(fs::read(dir.join("redirected/Shot.png")).unwrap(), png);
    }
}

#[test]
fn windows_test_packages_an_unnamed_app() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    let package = super::super::compile_for(app.path(), false, true).unwrap();
    assert!(package.app.providers.is_some());
    assert_eq!(package.app.id, "local.exact.test");
    assert_ne!(
        package.app.id,
        super::super::compile(app.path(), false).unwrap().app.id
    );
}

#[test]
fn windows_test_links_the_picture_cache_runner() {
    let (files, manifest) = super::program(
        (&Default::default(), false, false),
        &contract::root::checkout(),
        super::api::Runner::PictureCache,
        "cache",
        &[],
        None,
    )
    .unwrap();
    assert!(manifest.contains("\"picture-cache\""));
    assert!(std::str::from_utf8(&files.files["src/main.rs"])
        .unwrap()
        .contains("Runner::PictureCache"));
}

#[test]
fn portable_program_includes_only_its_own_package_and_libraries() {
    let source = contract::root::checkout();
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::create_dir_all(root.join("modules/meter/rust")).unwrap();
    fs::write(root.join("app.json"), r#"{"packages":["local/meter"]}"#).unwrap();
    fs::write(root.join(MODULE), READ).unwrap();
    fs::write(root.join("modules/meter/rust/lib.rs"), "").unwrap();
    let target = exact_module_schema::Target::Windows;
    let schema = exact_module_schema::local::load(root, "local/meter", target).unwrap();
    let main = |portable, images, decoder| {
        let mut stage = super::Stage::default();
        assert!(stage
            .load(&schema, target, "digest", "exact_windows_app::modules")
            .unwrap());
        stage.provider_images = images;
        let libraries = [("exact_module_meter.dll".into(), [2; 32], decoder)];
        let (files, manifest) = super::program(
            (&stage, false, portable),
            &source,
            super::api::Runner::Standard,
            "meter",
            &libraries,
            Some(([1; 32], true)),
        )
        .unwrap();
        assert_eq!(
            manifest.contains("provider-images"),
            images && decoder.is_some()
        );
        let code = String::from_utf8(files.files["src/main.rs"].clone()).unwrap();
        assert_eq!(code.contains(r#"&["meter"]"#), images && decoder.is_some());
        code
    };
    assert!(!main(false, true, None).contains("include_bytes!"));
    assert!(!main(false, false, Some("meter")).contains("include_bytes!"));
    let code = main(true, true, Some("meter"));
    syn::parse_file(&code).unwrap();
    let (startup, window) = code.split_once("main(Runner::").unwrap();
    assert!(startup.contains("let library0 = exact_windows_app::modules::shared_library("));
    assert!(window.contains("provider0::package(&library0()?)"));
    for file in ["app.exact", "surface.dll", "exact_module_meter.dll"] {
        assert!(
            code.contains(&format!("include_bytes!({file:?})")),
            "{code}"
        );
    }
}

#[test]
fn app_code_program_for_web_streams_sockets_and_portable_avoids_js_when_standalone() {
    let stage = super::Stage::default();
    let source = contract::root::checkout();
    for (runner, expected_feature) in [
        (super::api::Runner::Web, "\"web-only\""),
        (super::api::Runner::Streams, "\"streams-only\""),
        (super::api::Runner::Sockets, "\"sockets-only\""),
    ] {
        let (_, manifest) = super::program_for(
            (&stage, false, false, false, Some((true, &[][..]))),
            &source,
            runner,
            "id",
            &[],
            None,
        )
        .unwrap();
        assert!(
            manifest.contains(expected_feature)
                && manifest.contains("\"app-code-http\"")
                && !manifest.contains("\"script\""),
            "{runner:?}: {manifest}"
        );
    }

    let (_, with_ts) = super::program_for(
        (&stage, false, false, true, Some((false, &[][..]))),
        &source,
        super::api::Runner::Web,
        "id",
        &[],
        None,
    )
    .unwrap();
    assert!(
        with_ts.contains("\"web\"") && with_ts.contains("\"script-app-code\""),
        "{with_ts}"
    );

    let (files, portable_manifest) = super::program_for(
        (&stage, false, true, false, Some((false, &[][..]))),
        &source,
        super::api::Runner::AppCode,
        "id",
        &[],
        None,
    )
    .unwrap();
    let main = String::from_utf8(files.files["src/main.rs"].clone()).unwrap();
    syn::parse_file(&main).unwrap();
    assert!(
        portable_manifest.contains("\"portable\""),
        "{portable_manifest}"
    );
    assert!(
        portable_manifest.contains("\"app-code\""),
        "{portable_manifest}"
    );
    assert!(main.contains(r#"include_bytes!("app.exact")"#), "{main}");
    assert!(
        main.contains(r#"include_bytes!("exact_app_code.dll")"#),
        "{main}"
    );
}

#[test]
fn release_programs_shorten_source_paths_and_keep_the_renderer_flags() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sdk = root.join("Windows SDK");
    let target = sdk.join("build output");
    let vendor = root.join("Windows vendor");
    fs::create_dir_all(&target).unwrap();
    fs::create_dir(&vendor).unwrap();
    let flags = |release, uniform| {
        let mut cargo = std::process::Command::new("cargo");
        cargo.current_dir(contract::root::checkout());
        super::configure(&mut cargo, release, uniform, &sdk, &target, Some(&vendor)).unwrap();
        cargo
            .get_envs()
            .find(|(name, _)| *name == "CARGO_ENCODED_RUSTFLAGS")
            .and_then(|(_, value)| value?.to_str())
            .expect("Cargo must keep each path in one argument")
            .split('\u{1f}')
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let crt = "-Ctarget-feature=+crt-static";
    let mut uniform = vec![crt];
    uniform.extend(super::UNIFORM_FLAGS.split_whitespace());
    assert_eq!(flags(false, false), [crt]);
    assert_eq!(flags(false, true), uniform);

    let release = flags(true, false);
    assert_eq!(release[0], crt);
    let position = |root: &std::path::Path, label: &str| {
        let rule = format!("--remap-path-prefix={}={label}", root.display());
        release.iter().position(|arg| arg == &rule).expect(label)
    };
    assert!(position(&sdk, "exact") < position(&target, "target"));
    position(&vendor, "cargo");
    assert!(release.iter().any(|flag| flag.ends_with("=rust")));

    let drawn = flags(true, true);
    assert_eq!(drawn[..uniform.len()], uniform);
    assert_eq!(drawn[uniform.len()..], release[1..]);
}

#[test]
fn windows_build_tools_match_the_processor() {
    let arm = super::msvc("aarch64");
    assert_eq!(arm.clang, "CC_aarch64_pc_windows_msvc");
    assert_eq!(
        arm.component,
        "Microsoft.VisualStudio.Component.VC.Tools.ARM64"
    );
    let x64 = super::msvc("x86_64");
    assert_eq!(x64.clang, "CC_x86_64_pc_windows_msvc");
    assert_eq!(
        x64.component,
        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"
    );
}

#[test]
fn plain_windows_tests_name_the_build_prerequisites() {
    let tools = super::missing_tools(&["Rust", super::CPP]);
    assert!(tools.contains("ARM64"), "{tools}");
    let source = super::missing_source(std::path::Path::new("windows-sdk"));
    assert!(
        tools.contains("Windows tests") && source.contains("Windows tests"),
        "{tools} {source}"
    );
    assert!(
        tools.contains("`share`") && source.contains("`share`"),
        "{tools} {source}"
    );
}

fn reader() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let file = |path: &str, text: &str| {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let sdk = dir.path().join("sdk");
    file(
        "sdk/rust-toolchain.toml",
        include_str!("../../../../../rust-toolchain.toml"),
    );
    file("sdk/Cargo.toml", "[workspace]\n");
    file("sdk/Cargo.lock", "version = 4\npackage=[]\n");
    file(
        "sdk/engine/carrier/Cargo.toml",
        "[package]\nname='exact-engine-carrier'\nversion='0.1.0'\n",
    );
    file(
        "sdk/data/seam/Cargo.toml",
        "[package]\nname='exact-data-seam'\nversion='0.1.0'\n",
    );
    file("sdk/data/seam/src/lib.rs", "");
    let seam = super::quoted(&sdk.join("data/seam")).unwrap();
    let abi = super::quoted(&sdk.join("logic/abi")).unwrap();
    file("Cargo.toml", "[workspace]\nresolver='2'\nmembers=['app/data', 'shared']\n[workspace.dependencies]\nshared={path='shared'}\n");
    file(
        "shared/Cargo.toml",
        "[package]\nname='shared'\nversion='0.1.0'\n",
    );
    file("shared/src/lib.rs", "");
    file("app/app.contract", "component App:\n  resource count = articles(1) as shape number\n  view:\n    text count.toString()\n");
    file(
        "app/app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"reader-logic"}}}"#,
    );
    file("app/logic/Cargo.toml", &format!("[package]\nname='reader-logic'\n[lib]\ncrate-type=['cdylib']\n[dependencies]\nreader-data={{path='../data'}}\nexact-logic-abi={{path={abi}}}\n"));
    file(
        "app/logic/src/lib.rs",
        "exact_logic_abi::export!(reader_data::Queries,reader_data::Queries); exact_logic_abi::export_draw!(reader_data::Queries);",
    );
    file("app/data/Cargo.toml", &format!("[package]\nname='reader-data'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nshared.workspace=true\nexact-data-seam={{path={seam}}}\n"));
    file("app/data/src/lib.rs", "pub struct Queries;");
    dir
}

#[test]
fn reader_rebuilds_for_workspace_edits() {
    let dir = reader();
    let app = dir.path().join("app");
    for name in ["shared/src/lib.rs", "Cargo.toml", "Cargo.lock"] {
        let before = super::super::compile(&app, true).unwrap();
        let mut inputs = super::super::watch(&app);
        let file = dir.path().join(name);
        let old = fs::read_to_string(&file).unwrap_or_default();
        fs::write(file, old + "\n").unwrap();
        let mut builds = 0;
        inputs.rebuild(false, |_| builds += 1);
        let after = super::super::compile(&app, true).unwrap();
        let (_, plan) = before.modules.unwrap();
        let changed = super::verify_providers(&app, &plan, &before.app, before.testing).is_err();
        assert_eq!(
            (builds, before.app.providers != after.app.providers, changed),
            (1, true, true),
            "{name}"
        );
    }
}

#[test]
fn reader_builds_with_its_vendored_registry() {
    let dir = reader();
    let app = dir.path().join("app");
    let data = app.join("data");
    fs::create_dir_all(data.join(".cargo")).unwrap();
    fs::write(
        data.join(".cargo/config.toml"),
        r#"
[registries.harbor]
index = "https://harbor.invalid/index"
[source.harbor]
registry = "https://harbor.invalid/index"
replace-with = "vendored"
[source.vendored]
directory = "vendor"
"#,
    )
    .unwrap();
    let tides = data.join("vendor/tides");
    fs::create_dir_all(tides.join("src")).unwrap();
    fs::write(tides.join(".cargo-checksum.json"), r#"{"files":{}}"#).unwrap();
    fs::write(
        tides.join("Cargo.toml"),
        "[package]\nname='tides'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(tides.join("src/lib.rs"), "pub const HIGH:u8=4;").unwrap();
    let file = data.join("Cargo.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(file, text + "tides={version='1',registry='harbor'}\n").unwrap();
    fs::write(data.join("src/lib.rs"), "pub use tides::HIGH;").unwrap();
    let cargo = std::path::Path::new("cargo");
    assert!(std::process::Command::new(cargo)
        .current_dir(&data)
        .args(["generate-lockfile", "--offline"])
        .status()
        .unwrap()
        .success());
    let (mut stage, _) = super::super::compile(&app, true).unwrap().modules.unwrap();
    stage.files.insert(
        "src/main.rs".into(),
        b"fn main(){assert_eq!(reader_data::HIGH,4);}".to_vec(),
    );
    let sdk = stage.queries.as_ref().unwrap().0.sdk.clone();
    let manifest = format!("[package]\nname='reader'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nreader-data={{path={}}}\n", super::quoted(&data).unwrap());
    super::Sdk {
        host: "Windows",
        root: &sdk,
        lock: &fs::read(sdk.join("Cargo.lock")).unwrap(),
        manifest: &manifest,
        plan: &contract::compile_path(&app.join("app.contract")).unwrap(),
        builds: &dir.path().join("builds"),
        key: [0; 32],
    }
    .build(
        &stage,
        cargo,
        false,
        ("reader", &dir.path().join("reader")),
        |cargo, _, _| {
            assert!(cargo.get_args().any(|arg| arg == "--locked"));
            assert!(!cargo.get_args().any(|arg| arg == "--offline"));
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn reader_links_only_the_services_it_grants() {
    let dir = reader();
    let app = dir.path().join("app");
    for grants in [
        "",
        "secret.keep token",
        "fs.read app:/data",
        "secret.keep token\nfs.write app:/tmp",
    ] {
        fs::write(
            app.join("data/src/lib.rs"),
            format!("fn grants(&self) -> &str {{\n    {grants:?}\n}}\n"),
        )
        .unwrap();
        let package = super::super::compile(&app, true).unwrap();
        let (stage, _) = package.modules.unwrap();
        let (files, manifest) = super::program(
            (&stage, false, false),
            &dir.path().join("sdk"),
            package.runner,
            "reader",
            &[],
            None,
        )
        .unwrap();
        let main = std::str::from_utf8(&files.files["src/main.rs"]).unwrap();
        for (service, granted) in [
            ("secrets", grants.contains("secret.keep")),
            ("files", grants.contains("fs.")),
        ] {
            assert_eq!(
                manifest.contains(&format!("query-{service}")),
                granted,
                "{manifest}"
            );
            assert_eq!(
                main.contains(&format!("query_{service}(")),
                granted,
                "{main}"
            );
        }
        if !grants.is_empty() {
            assert!(main.contains(&format!("{grants:?}")), "{main}");
        }
    }
}

#[test]
fn pixels_need_the_modules_clipboard_grant() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let module = root.join("modules/snip");
    fs::create_dir_all(module.join("windows")).unwrap();
    fs::write(
        module.join("windows/lib.rs"),
        guide_block("use super::api::{write_rgba"),
    )
    .unwrap();
    fs::write(root.join("app.contract"), guide_block("use copySelection ")).unwrap();
    fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.shot","name":"Shot"},"packages":["local/snip"],"grants":["clipboard.write"]}"#).unwrap();
    let declaration = guide_block("module:\n  requires clipboard.write\n  async copySelection");
    for granted in [false, true] {
        let source = if granted {
            declaration.to_owned()
        } else {
            declaration.replace("  requires clipboard.write\n", "")
        };
        fs::write(module.join("module.contract"), source).unwrap();
        let package = super::super::compile(root, true).unwrap();
        let (stage, _) = package.modules.unwrap();
        let api = String::from_utf8_lossy(&stage.files["src/provider0/api.rs"]);
        assert_eq!(api.contains("::write_rgba;"), granted);
        let (_, manifest) = super::program(
            (&stage, false, false),
            contract::root::sdk_root(),
            package.runner,
            "pixels",
            &[],
            None,
        )
        .unwrap();
        assert_eq!(manifest.contains("clipboard-rgba"), granted);
        assert!(!manifest.contains("clipboard-image"));
    }
}

#[test]
fn custom_sidebar_selects_the_windows_program_only_for_an_aside() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for (name, sidebar) in [("hello", false), ("custom-sidebar", true)] {
        let package = super::super::compile(&root.join("apps").join(name), false).unwrap();
        assert_eq!(package.modules.is_some(), sidebar, "{name}");
        if let Some((stage, _)) = package.modules {
            let (_, manifest) = super::program(
                (&stage, false, false),
                root,
                package.runner,
                "sidebar",
                &[],
                None,
            )
            .unwrap();
            assert!(manifest.contains("custom-sidebar"));
        }
    }
}

#[test]
fn seeded_only_a_program_that_runs_typescript_needs_clang() {
    use super::api::Runner;
    // The video program has the engine of app.ts in every app.
    assert!(super::needs_clang(Runner::Video, false));
    assert!(super::needs_clang(Runner::Sockets, true));
    assert!(!super::needs_clang(Runner::Sockets, false));
    assert!(!super::needs_clang(Runner::Standard, false));
}

#[test]
fn app_rs_combines_with_rust_queries_surfaces_and_modules_on_windows() {
    let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("logic/src")).unwrap();
    std::fs::create_dir_all(root.join("data/src")).unwrap();
    std::fs::write(
        root.join("data/Cargo.toml"),
        format!(
            "[package]\nname = \"combo-data\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nexact-data-seam = {{ path = {:?} }}\n",
            sdk.join("data/seam")
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("data/src/lib.rs"),
        "#[derive(Default)]\npub struct Reader;\n",
    )
    .unwrap();
    std::fs::write(
        root.join("logic/Cargo.toml"),
        format!(
            "[package]\nname = \"combo-logic\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\ncombo-data = {{ path = \"../data\" }}\nexact-logic-abi = {{ path = {:?} }}\n",
            sdk.join("logic/abi")
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("logic/src/lib.rs"),
        "exact_logic_abi::export!(combo_data::Reader, combo_data::Reader::default()); exact_logic_abi::export_draw!(combo_data::Reader);\n",
    )
    .unwrap();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.win.combo","name":"WinCombo"},"rust":{"module":{"package":"combo-logic"}},"surfaces":{"meter":"meter::Meter"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("app.contract"),
        r#"component App:
  resource a = fromRs() as shape string
  resource b = fromModule() as shape string
  view:
    column:
      text a
      text b
      canvas surface=meter width=100 height=40
"#,
    )
    .unwrap();
    std::fs::write(
        root.join("app.rs"),
        r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: fromRs);
impl App {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs".into()) }
}
"#,
    )
    .unwrap();
    let package = super::super::compile(root, false).unwrap();
    assert!(package.app.app_code.is_some());
    assert!(!package.app.script);
    let (stage, _plan) = package.modules.as_ref().unwrap();
    let (_, query_names) = stage.queries.as_ref().unwrap();
    assert_eq!(query_names, &vec!["fromModule".to_owned()]);
    let (generated, manifest) = super::program_for(
        (stage, false, false, false, Some((false, &[][..]))),
        sdk,
        package.runner,
        package.app.providers.as_deref().unwrap(),
        &[],
        Some(([0; 32], false)),
    )
    .unwrap();
    assert!(manifest.contains("\"queries\""), "{manifest}");
    assert!(manifest.contains("\"app-code\""), "{manifest}");
    assert!(manifest.contains("\"surfaces\""), "{manifest}");
    let main = String::from_utf8_lossy(&generated.files["src/main.rs"]);
    assert!(main.contains("[\"fromModule\"]"), "{main}");
    assert!(!main.contains("\"fromRs\""), "{main}");
}

#[test]
fn multi_language_compiled_apps_combine_on_windows_and_refuse_laser() {
    let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for (file, code) in [
        ("app.cpp", "EXACT_EXPORT(App, fromLang);\n"),
        ("app.zig", "pub const exact_sources = .{\"fromLang\"};\n"),
        ("app.blood", "pub const EXACT_SOURCES: str = \"fromLang\"\n"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("logic/src")).unwrap();
        std::fs::create_dir_all(root.join("data/src")).unwrap();
        std::fs::write(
            root.join("data/Cargo.toml"),
            format!(
                "[package]\nname = \"combo-data\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nexact-data-seam = {{ path = {:?} }}\n",
                sdk.join("data/seam")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("data/src/lib.rs"),
            "#[derive(Default)]\npub struct Reader;\n",
        )
        .unwrap();
        std::fs::write(
            root.join("logic/Cargo.toml"),
            format!(
                "[package]\nname = \"combo-logic\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\ncombo-data = {{ path = \"../data\" }}\nexact-logic-abi = {{ path = {:?} }}\n",
                sdk.join("logic/abi")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("logic/src/lib.rs"),
            "exact_logic_abi::export!(combo_data::Reader, combo_data::Reader::default()); exact_logic_abi::export_draw!(combo_data::Reader);\n",
        )
        .unwrap();
        std::fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"dev.exact.win.mix","name":"WinMix"},"rust":{"module":{"package":"combo-logic"}},"surfaces":{"meter":"meter::Meter"}}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("app.contract"),
            "component App:\n  resource a = fromLang() as shape string\n  resource b = fromModule() as shape string\n  view:\n    column:\n      text a\n      text b\n      canvas surface=meter width=100 height=40\n",
        )
        .unwrap();
        std::fs::write(root.join(file), code).unwrap();
        let package = super::super::compile(root, false).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(package.app.app_code.is_some(), "{file}");
        let (stage, _) = package.modules.as_ref().unwrap();
        let (_, query_names) = stage.queries.as_ref().unwrap();
        assert_eq!(query_names, &vec!["fromModule".to_owned()], "{file}");
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.win.lsr","name":"WinLsr"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("app.contract"),
        "component App:\n  resource a = fromLang() as shape string\n  view:\n    text a\n",
    )
    .unwrap();
    std::fs::write(root.join("app.lsr"), "const EXACT_SOURCES = \"fromLang\"\n").unwrap();
    let err = super::super::compile(root, false)
        .err()
        .expect("app.lsr must be refused on Windows");
    assert!(err.contains("Laser S") && err.contains("Windows"), "{err}");
}

#[test]
fn a_packaged_picture_requires_a_decoder_in_the_built_library() {
    let root = tempfile::tempdir().unwrap();
    let name = "assets/photo.jxl";
    fs::create_dir(root.path().join("assets")).unwrap();
    fs::write(root.path().join(name), b"custom").unwrap();
    let plan = contract::compile(
        r#"component App:
  view:
    image "assets/photo.jxl" alt="Photo"
"#,
    )
    .unwrap();
    let mut stage = super::Stage::default();
    let collect = |stage: &mut super::Stage| super::super::artwork(root.path(), &plan, Some(stage));
    assert!(collect(&mut stage).is_err());
    stage.provider_images = true;
    assert_eq!(collect(&mut stage).unwrap().pictures[name], b"custom");
    let source = contract::root::checkout();
    let build = |decoder| {
        super::program(
            (&stage, false, false),
            &source,
            super::api::Runner::Standard,
            "meter",
            &[("meter.dll".into(), [0; 32], decoder)],
            None,
        )
    };
    let error = build(None).err().unwrap();
    assert!(error.contains(name) && error.contains("IMAGE_DECODER"));
    assert!(build(Some("meter")).is_ok());
}

#[test]
fn clipboard_text_guide_links_only_the_text_reader() {
    let source = contract::root::checkout();
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        guide_block("use readText, ClipboardText"),
    )
    .unwrap();
    fs::copy(
        source.join("modules/packages/clipboard/tests/paste-picture/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    let package = super::super::compile(app.path(), false).unwrap();
    let (stage, _) = package.modules.unwrap();
    let (_, manifest) = super::program(
        (&stage, false, false),
        &source,
        package.runner,
        "text",
        &[],
        None,
    )
    .unwrap();
    assert!(manifest.contains("clipboard-read-text"));
    assert!(!manifest.contains("clipboard-read-image"));
}

mod packages;
mod pictures;
mod refresh;
mod share;
mod sounds;
