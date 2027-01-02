use super::*;

const WORKSPACE: &str = "[workspace]\nmembers = [\"app/data\"]\n[workspace.dependencies]\nexact-data-seam = { path = \"sdk/data/seam\" }\ncurve = \"1\"\n";

/// An app in a workspace, whose SDK is absent.
fn app(dir: &Path) {
    let file = |path: &str, text: &str| file(dir, path, text);
    file("Cargo.toml", WORKSPACE);
    file(
        "app/logic/Cargo.toml",
        "[package]\nname = \"app-logic\"\n[lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\napp-data = { path = \"../data\" }\nexact-logic-abi = { path = \"../../sdk/logic/abi\" }\n",
    );
    file(
        "app/logic/src/lib.rs",
        "exact_logic_abi::export!(app_data::Feeds, app_data::Feeds); exact_logic_abi::export_draw!(app_data::Feeds);",
    );
    file("app/data/src/lib.rs", "");
    file(
        "app/app.contract",
        "component App:\n  resource total = twice(1) as shape number\n  view:\n    text total.toString()\n",
    );
    file(
        "app/app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}}}"#,
    );
    file("app/data/Cargo.toml", PLAIN);
}

const PLAIN: &str = "[package]\nname = \"app-data\"\nedition = \"2021\"\n[dependencies]\nexact-data-seam = { path = \"../../sdk/data/seam\" }\n";

fn file(dir: &Path, path: &str, text: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn seeded_only_a_data_crate_with_inputs_of_its_own_brings_a_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("app");
    app(dir.path());
    let file = |path: &str, text: &str| file(dir.path(), path, text);
    file(
        "app/logic/src/lib.rs",
        "exact_logic_abi::export!(app_data::Feeds, app_data::Feeds);",
    );
    let read = || {
        let input = selection(&root, "app-logic")?;
        Ok::<_, String>((input.supply, lock(&input)?))
    };
    // The lock that `cargo test` leaves decides nothing here.
    file("Cargo.lock", "version = 4\n");
    assert_eq!(read().unwrap(), (Supply::Sdk, None));
    let sha256 = exact_delivery::encode_hex(Sha256::digest("version = 4\n").into());
    let own = (Supply::SdkAndApp, Some(sha256));

    let shared = "exact-data-seam.workspace = true\n";
    let inherited = PLAIN.replace(
        "exact-data-seam = { path = \"../../sdk/data/seam\" }\n",
        shared,
    );
    for text in [
        inherited.clone(),
        format!("{inherited}curve.workspace = true\n"),
        format!("{PLAIN}[dev-dependencies]\ncurve = \"1\"\n"),
        PLAIN.replace("edition = \"2021\"", "edition.workspace = true"),
        format!("{PLAIN}[lints]\nworkspace = true\n"),
        format!("{PLAIN}[patch.crates-io]\ncurve = {{ path = \"curve\" }}\n"),
    ] {
        file("app/data/Cargo.toml", &text);
        assert_eq!(read().unwrap(), own, "{text}");
    }
    file("app/data/Cargo.toml", PLAIN);
    for extra in ["app/data/build.rs", ".cargo/config.toml"] {
        file(extra, "");
        assert_eq!(read().unwrap(), own, "{extra}");
        fs::remove_file(dir.path().join(extra)).unwrap();
    }
    let patch = "[patch.crates-io]\ncurve = { path = \"curve\" }\n";
    file("Cargo.toml", &format!("{WORKSPACE}{patch}"));
    assert_eq!(read().unwrap(), own, "{patch}");
    file("Cargo.toml", WORKSPACE);
    let named = "[package.metadata.exact]\ndata-source = \"Feeds\"\n";
    file("app/data/Cargo.toml", &format!("{PLAIN}{named}"));
    assert_eq!(read().unwrap(), (Supply::Sdk, None));

    // The build of a drawing writes the manifest of a plain data crate.
    let export = fs::read_to_string(root.join("logic/src/lib.rs")).unwrap();
    for (drawing, edition, supply) in [
        (false, "2024", Supply::Sdk),
        (true, "2021", Supply::Sdk),
        (true, "2024", Supply::SdkAndApp),
    ] {
        let draws = "exact_logic_abi::export_draw!(app_data::Feeds);";
        let draws = if drawing { draws } else { "" };
        file("app/logic/src/lib.rs", &format!("{export}{draws}"));
        let edition = format!("edition = \"{edition}\"\n[dependencies]");
        file(
            "app/data/Cargo.toml",
            &PLAIN.replace("edition = \"2021\"\n[dependencies]", &edition),
        );
        assert_eq!(read().unwrap().0, supply, "{drawing} {edition}");
    }

    for (text, reason) in [
        (PLAIN.replace("../../sdk/", "../../other/"), "one Rust SDK"),
        (PLAIN.replace("exact-data-seam", "seam"), "exact-data-seam"),
        (
            format!("{PLAIN}[package.metadata.exact]\ndata-source = \"Other\"\n"),
            "data-source",
        ),
    ] {
        file("app/data/Cargo.toml", &text);
        let refused = read().unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
}

#[test]
fn seeded_a_worker_names_the_lock_it_was_built_from() {
    let dir = tempfile::tempdir().unwrap();
    let receipt = |place: &str| {
        let root = dir.path().join(place);
        app(&root);
        file(&root, "app/data/build.rs", "");
        file(&root, "Cargo.lock", "version = 4\n");
        let root = root.join("app");
        let (app, _, _) = super::super::compile(&root, false, None).unwrap();
        (root, app)
    };
    let ((root, app), (_, copy)) = (receipt("one"), receipt("two/deeper"));
    let lock = |app| api::live::receipt(app).unwrap().app_lock.clone();
    assert!(lock(&app).is_some());
    assert_eq!(lock(&app), lock(&copy));

    check_lock(&root, &app).unwrap();
    file(&root, "../Cargo.lock", "version = 4\n# newer\n");
    let refused = check_lock(&root, &app).unwrap_err();
    assert!(refused.contains("Cargo.lock changed"), "{refused}");
    // A lock beside the crate comes before the one of a workspace that does not have it.
    file(&root, "../Cargo.toml", "[workspace]\nmembers = []\n");
    file(&root, "../Cargo.lock", "");
    file(&root, "data/Cargo.lock", "version = 4\n");
    let manifest = format!("{PLAIN}[workspace]\n");
    file(&root, "data/Cargo.toml", &manifest);
    check_lock(&root, &app).unwrap();
}

#[test]
fn seeded_an_edit_outside_the_app_that_decides_its_worker_builds_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = |path: &str, text: &str| file(dir.path(), path, text);
    app(dir.path());
    file("Cargo.toml", "[workspace]\nexclude = [\"sdk\"]\n");
    file("sdk/Cargo.toml", "[workspace]\n");
    file("sdk/Cargo.lock", "version = 4\n");
    let package = |name: &str| format!("[package]\nname = \"{name}\"\n");
    for (folder, name) in [
        ("sdk/engine/carrier", "exact-engine-carrier"),
        ("sdk/data/seam", "exact-data-seam"),
        ("clock", "clock"),
    ] {
        file(&format!("{folder}/Cargo.toml"), &package(name));
        file(&format!("{folder}/src/lib.rs"), "");
    }
    let root = dir.path().join("app");
    let mut watch = super::super::watch(&root);
    let builds = |watch: &mut InputWatch| {
        let mut builds = 0;
        watch.rebuild(false, |_| builds += 1);
        builds
    };
    // The SDK alone builds this crate.
    file("clock/src/lib.rs", "// one\n");
    assert_eq!(builds(&mut watch), 0);
    let clock = "clock = { path = \"../../clock\" }\n";
    file("app/data/Cargo.toml", &format!("{PLAIN}{clock}"));
    assert_eq!(builds(&mut watch), 1);
    for (path, text, expected) in [
        ("clock/src/lib.rs", "mod hour;\n", 1),
        ("clock/src/hour.rs", "", 1),
        ("clock/target/clock.d", "", 0),
        ("notes.txt", "", 0),
        ("clock/Cargo.toml", "[package", 1),
        ("clock/Cargo.toml", "[package]\nname = \"clock\"\n", 1),
        ("Cargo.lock", "version = 4\n", 1),
        ("depth.txt", "10\n", 0),
    ] {
        file(path, text);
        assert_eq!(builds(&mut watch), expected, "{path}");
    }
    // Cargo tells after a build which other files a build script read.
    let depth = BTreeSet::from([dir.path().join("depth.txt")]);
    watch.built(depth.clone());
    assert_eq!(builds(&mut watch), 1, "saved during the build");
    watch.built(depth);
    assert_eq!(builds(&mut watch), 0);
    file("depth.txt", "125\n");
    assert_eq!(builds(&mut watch), 1);
    file("app/data/Cargo.toml", PLAIN);
    watch.built(BTreeSet::new());
    assert_eq!(builds(&mut watch), 1);
    file("clock/src/lib.rs", "");
    assert_eq!(builds(&mut watch), 0);
}

#[cfg(unix)]
#[test]
fn seeded_a_drawing_names_the_sdk_as_its_data_crate_does() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().canonicalize().unwrap();
    app(&top);
    // This configuration keeps the data crate in its place.
    file(&top, "app/.cargo/config.toml", "");
    fs::create_dir(top.join("real")).unwrap();
    std::os::unix::fs::symlink("real", top.join("sdk")).unwrap();
    let selected = selection(&top.join("app"), "app-logic").unwrap();
    let (out, real) = (top.join("out"), top.join("real"));
    super::super::drawing::workspace(&out, &real, &selected, &Default::default(), "", false)
        .unwrap();
    for manifest in ["Cargo.toml", "projector/Cargo.toml"] {
        let text = fs::read_to_string(out.join(manifest)).unwrap();
        let named = text.contains(top.join("sdk/host/linux").to_str().unwrap());
        assert!(named && !text.contains(real.to_str().unwrap()), "{text}");
    }
}

#[test]
fn a_worker_whose_source_keeps_a_secret_needs_a_presenter_that_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let grants = |text: &str| {
        let source = format!("fn grants(&self) -> &str {{\n    {text}\n}}\n");
        file(&root, "data/src/lib.rs", &source);
        let mut product = api::live::describe(&root, &plan, false, "app-logic").unwrap();
        pin(&root, &mut product).map(|()| product)
    };
    let keeps = grants("\"net.fetch https://example.com\\nsecret.keep token\"").unwrap();
    assert_eq!(api::live::grants(&keeps), "secret.keep token");
    let needs = super::super::parts(&keeps, &plan);
    assert!(needs.contains(&(api::live::SECRETS, api::live::SECRETS_REPAIR)));
    let plain = grants("\"\"").unwrap();
    assert!(super::super::parts(&plain, &plan).is_empty());
    assert!(refuse_grants(&root).is_ok());
    assert!(grants("GRANTS").unwrap_err().contains("one string"));
    grants("\"secret.keep token\"").unwrap();
    let refused = refuse_grants(&root).unwrap_err();
    assert!(refused.contains("secret.keep token"), "{refused}");
    assert!(!refused.contains("module") && !refused.contains("clipboard"));
}

#[test]
fn requests_beside_live_queries_select_the_presenter_the_handoff_and_the_certificates() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    let load =
        |method: &str, url: &str| format!("source load() -> string:\n  url \"{url}\"\n{method}");
    let app = |state: &str, shown: &str| {
        format!("component App:\n  state away = false\n  resource total = twice(1) as shape number\n{state}  view:\n    column:\n      text total.toString(){shown}\n")
    };
    let picture = |url: &str| {
        let shown = format!("\n      image \"{url}.png\" width=8 height=8 alt=\"A\"");
        app("", &shown)
    };
    let (web, local) = ("https://team.example/a", "http://127.0.0.1:8080/a");
    let read = "  resource names = load() as shape string\n";
    let send = "  mutation names as shape string\n  action go:\n    send names = load()\n";
    let fade = " opacity=(away ? 0 : 1) transition=\"opacity 1s\"";
    let reads = &[api::live::READS][..];
    let sends = &[api::live::SENDS, api::live::MOTION];
    for (source, needs, keeps, certificates) in [
        (load("", web) + &app(read, ""), reads, false, true),
        (load("", local) + &app(read, ""), reads, false, false),
        (picture(web), reads, false, true),
        (picture(local), reads, false, false),
        (
            load("  method \"POST\"\n", web) + &app(send, fade),
            sends,
            true,
            true,
        ),
        (app("", fade), &[api::live::MOTION], false, false),
    ] {
        file(&root, "app.contract", &source);
        let plan = contract::compile_path(&root.join("app.contract")).unwrap();
        let app = api::live::describe(&root, &plan, false, "app-logic").unwrap();
        let named: Vec<_> = super::super::parts(&app, &plan)
            .into_iter()
            .map(|(part, _)| part)
            .collect();
        assert_eq!(named, needs, "{source}");
        assert_eq!(super::super::keeps(&app, &plan, None), keeps, "{source}");
        let depends = super::super::debian_dependencies(&app, &plan, false);
        assert_eq!(
            depends.contains("ca-certificates"),
            certificates,
            "{source}"
        );
    }
}

#[test]
fn an_app_with_live_queries_keeps_the_pictures_of_its_sources() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(
        &root,
        "app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}},"host":{"linux":{"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#,
    );
    file(
        &root,
        "app.contract",
        r#"source thumb(token: string) -> Image:
  url "https://team.example/a"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  resource total = twice(1) as shape number
  resource cover = thumb("demo")
  view:
    column:
      text total.toString()
      image cover.src width=8 height=8 alt="A"
"#,
    );
    let (app, plan, _) = super::super::compile(&root, false, None).unwrap();
    let parts = super::super::parts(&app, &plan);
    assert!(parts.iter().any(|(part, _)| *part == api::live::READS));
    assert!(parts.contains(&(api::PICTURES, api::PICTURES_REPAIR)));
    // One copy at a time holds the store.
    assert!(super::super::keeps(&app, &plan, None));
    reopen(&root, app, &plan);
}

#[test]
fn linux_live_queries_keep_local_pictures_and_the_clock_with_or_without_clipboard() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    for paste in [false, true] {
        let (import, action, button) = if paste {
            file(
                &root,
                "app.json",
                r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}},"packages":["@exact/clipboard"],"grants":["clipboard.read"]}"#,
            );
            (
                "use readImage, ClipboardImage from \"@exact/clipboard\"\n",
                "  mutation pasted as shape ClipboardImage\n  action paste:\n    send pasted = readImage()\n",
                "      button \"Paste\" press=paste\n",
            )
        } else {
            ("", "", "")
        };
        let source = format!(
            "{import}type Clock = {{ epochAtZero: number }}
type Item = {{ id: string, iconUrl: string }}
component App:
  resource wall = exactTime() as shape Clock
  resource items = listItems() as shape Item[]
{action}  view:
    column:
      text wall.epochAtZero.toString()
{button}      for item in items key=item.id:
        image item.iconUrl width=24 height=24 alt=\"Icon\"
"
        );
        file(&root, "app.contract", &source);
        let (product, plan, _) = super::super::compile(&root, false, None).unwrap();
        assert!(!product.images.remote());
        assert!(!product.images.permits("https://example.org/icon.png"));
        assert_eq!(api::clock(&product, &plan), paste);
        if paste {
            let (features, _) = super::super::providers::services(&product, &plan, false);
            assert!(features.contains("wall-clock"), "{features}");
        }
        reopen(&root, product, &plan);
        file(
            &root,
            "data/src/lib.rs",
            r#"fn grants(&self) -> &str {
    "fs.read\tapp:/data/icons\nfs.write app:/data/output"
}
"#,
        );
        let source = source
            .replace(
                "  view:",
                "  action receive(e: DragEvent):\n    refresh items\n  view:",
            )
            .replace(
                "    column:",
                "    column dropAccept=\"files\" drop=receive:",
            );
        file(&root, "app.contract", &source);
        let (mut saved, plan, _) = super::super::compile(&root, false, None).unwrap();
        if paste {
            let (features, lock) = super::super::providers::services(&saved, &plan, false);
            assert!(features.contains("transfers"), "{features}");
            assert!(lock.starts_with("clock-transfers-files-queries-"), "{lock}");
        }
        reopen(&root, saved.clone(), &plan);
        api::live::open_pictures(&mut saved, &plan, Some(root.clone()));
        let folder = saved.images.folder.unwrap();
        assert_eq!(folder.reads.as_deref(), Some("fs.read\tapp:/data/icons"));
        file(&root, "data/src/lib.rs", "");
    }
}

#[test]
fn linux_live_queries_keep_their_secrets_beside_reminders() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(
        &root,
        "app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    );
    file(
        &root,
        "app.contract",
        r#"use scheduleLocal, cancelLocal, setAppBadge from "@exact/notifications"
component App:
  resource total = twice(1) as shape number
  action notify:
    scheduleLocal(id="done", title="Done")
    setAppBadge(count=1)
  action clear:
    cancelLocal(id="done")
  view:
    column:
      text total.toString()
      button "Notify" press=notify
      button "Clear" press=clear
"#,
    );
    file(
        &root,
        "data/src/lib.rs",
        "fn grants(&self) -> &str {\n    \"secret.keep token\"\n}\n",
    );
    let (product, plan, _) = super::super::compile(&root, false, None).unwrap();
    assert!(api::live::keeps_secrets(&product));
    let (features, lock) = super::super::providers::services(&product, &plan, false);
    assert_eq!(
        features,
        r#"desktop", "notifications", "queries", "query-secrets"#
    );
    assert_eq!(lock, "secrets-queries-Provider.lock");
    reopen(&root, product, &plan);
}

#[test]
fn linux_live_queries_receive_file_drops_in_the_command_window() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(
        &root,
        "app.contract",
        r#"component App:
  resource total = twice(1) as shape number
  state got: Picked[] = []
  action receive(e: DragEvent):
    got = e.files
  view:
    column dropAccept="files" drop=receive height=200:
      text total.toString()
"#,
    );
    let (product, plan, _) = super::super::compile(&root, false, None).unwrap();
    assert_eq!(product.provider(&plan), api::Provider::QueryCommands);
    assert!(super::super::parts(&product, &plan)
        .iter()
        .any(|part| part.0 == "+transfers"));
    reopen(&root, product, &plan);
    let source = fs::read_to_string(root.join("app.contract")).unwrap();
    for (attr, reason) in [
        (r#"transition="opacity 1s""#, "cannot drag"),
        (
            r#"draggable=true dataTransfer=DataTransfer(text="Tea")"#,
            "Remove drag sources",
        ),
    ] {
        let link = format!("      link href=\"/\" {attr}:\n        text \"Tea\"\n");
        file(&root, "app.contract", &(source.clone() + &link));
        let refusal = super::super::compile(&root, false, None).err().unwrap();
        assert!(refusal.contains(reason), "{refusal}");
    }
}

fn reopen(root: &Path, mut product: api::App, plan: &exact_plan::Plan) {
    let worker = root.join(api::live::FILE);
    fs::write(&worker, "queries").unwrap();
    api::live::seal(&mut product, plan, &worker).unwrap();
    super::super::tests::open(&product, plan, &worker).unwrap();
}

#[test]
fn linux_provider_pictures_keep_worker_reads_scoped_beside_a_module() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(&root, "modules/still/linux/lib.rs", "// boundary double");
    file(
        &root,
        "modules/still/module.contract",
        "module:\n  read take() -> string\n",
    );
    file(
        &root,
        "app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"app-logic"}},"packages":["local/still"]}"#,
    );
    file(
        &root,
        "app.contract",
        r#"use take from "local/still"
type Clock = { epochAtZero: number }
component App:
  resource wall = exactTime() as shape Clock
  resource shot = take() as shape string
  resource icon = currentIcon() as shape string
  view:
    column:
      text wall.epochAtZero.toString()
      image shot alt="Photo"
      image icon alt="Icon"
"#,
    );
    for grant in ["fs.read app:/data/icons", "fs.write app:/data/icons", ""] {
        file(
            &root,
            "data/src/lib.rs",
            &format!("fn grants(&self) -> &str {{ \"{grant}\" }}"),
        );
        let (mut product, plan, _) = super::super::compile(&root, false, None).unwrap();
        api::live::open_pictures(&mut product, &plan, Some(root.clone()));
        let folder = product.images.folder.unwrap();
        let grants = exact_grants::GrantSet::parse(folder.reads.as_deref().unwrap()).unwrap();
        let allows = |name: &str| {
            grants.permits(&exact_grants::Operation::FsRead {
                path: format!("app:/data/{name}.png"),
            })
        };
        assert!(allows("modules/still/shot"));
        assert!(!allows("private"), "{grant}");
        assert!(!allows("modules/other/shot"));
        assert_eq!(allows("icons/build"), grant.starts_with("fs.read"));
    }
}

#[test]
fn linux_provider_translations_alone_do_not_link_a_clock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    file(
        root,
        "app.json",
        r#"{"app":{"id":"org.example.live","name":"Live"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    );
    file(root, "strings/en.json", r#"{"title":"Done"}"#);
    file(root, "strings/de.json", r#"{"title":"Fertig"}"#);
    file(
        root,
        "app.contract",
        r#"use scheduleLocal from "@exact/notifications"
component App:
  action notify:
    scheduleLocal(id="done", title="Done")
  view:
    button t("title") press=notify
"#,
    );
    let (product, plan, _) = super::super::compile(root, false, None).unwrap();
    assert!(plan.locale.is_some());
    let (features, lock) = super::super::providers::services(&product, &plan, false);
    assert!(!features.contains("wall-clock"), "{features}");
    assert_eq!(lock, "Provider.lock");
    super::super::tests::open(&product, &plan, root).unwrap();
}

/// Compiled code that answers `word()`.
const WORD: &str = "use exact_app::Error;\n#[derive(Default)]\nstruct App;\nexact_app::export!(App: word);\nimpl App {\n    async fn word(&self) -> Result<String, Error> { Ok(\"one\".into()) }\n}\n";

/// An SDK whose carrier prints what the source of the data crate answers.
fn sdk(dir: &Path) {
    let file = |path: &str, text: &str| file(&dir.join("sdk"), path, text);
    let toolchain = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rust-toolchain.toml");
    file(
        "rust-toolchain.toml",
        &fs::read_to_string(toolchain).unwrap(),
    );
    file("Cargo.toml", "[workspace]\n");
    file("Cargo.lock", "version = 4\n");
    file("kernel/tables/schema.json", "{}");
    let package = |name: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n")
    };
    file("data/seam/Cargo.toml", &package("exact-data-seam"));
    file("data/seam/src/lib.rs", "");
    let seam = "[dependencies]\nexact-data-seam = { path = \"../../data/seam\" }\n";
    let carrier = package("exact-engine-carrier") + seam;
    file("engine/carrier/Cargo.toml", &carrier);
    file(
        "engine/carrier/src/lib.rs",
        r#"pub mod source {
    pub struct Of<T>(std::marker::PhantomData<T>);
    impl<T> Of<T> {
        pub fn new() -> Self { Self(std::marker::PhantomData) }
        pub fn make(&self, source: T) -> T { source }
    }
}
pub fn serve(source: impl Fn() -> u32) { println!("{}", source()); }
"#,
    );
}

#[test]
fn a_build_seals_the_worker_that_answers_beside_compiled_code() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    sdk(dir.path());
    let root = dir.path().join("app");
    file(
        &root,
        "data/src/lib.rs",
        "#[allow(non_upper_case_globals)]\npub const Feeds: Feeds = || 7;\npub type Feeds = fn() -> u32;\n",
    );
    file(&root, "app.rs", WORD);
    let source = "component App:\n  resource total = twice(1) as shape number\n  resource word = word() as shape string\n  view:\n    column:\n      text word\n      text total.toString()\n";
    file(&root, "app.contract", source);
    let (mut product, plan, _) = super::super::compile(&root, false, None).unwrap();
    assert!(product.app_code.is_some());
    let built = build(&root, &product, false).unwrap();
    let built = built.expect("compiled code leaves `twice` to the worker");
    let worker = root.join(api::live::FILE);
    fs::copy(built, &worker).unwrap();
    let answer = Command::new(&worker).output().unwrap();
    assert_eq!(answer.stdout, b"7\n");
    api::live::seal(&mut product, &plan, &worker).unwrap();
    super::super::tests::open(&product, &plan, &worker).unwrap();
}

#[test]
fn compiled_code_beside_live_queries_links_a_window_and_keeps_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(&root, "app.rs", WORD);
    let grants = "fn grants(&self) -> &str {\n    \"secret.keep token\"\n}\n";
    file(&root, "data/src/lib.rs", grants);
    let app = |source: &str, call: &str, look: &str| {
        format!("{source}component App:\n  state away = false\n  resource total = twice(1) as shape number\n  resource word = word() as shape string\n{call}  view:\n    column:\n      text word\n      text total.toString(){look}\n")
    };
    let load = |method: &str| {
        format!("source load() -> string:\n  url \"https://team.example/a\"\n{method}")
    };
    let read = "  resource names = load() as shape string\n";
    let send = "  mutation names as shape string\n  action go:\n    send names = load()\n";
    let fade = " opacity=(away ? 0 : 1) transition=\"opacity 1s\"";
    let timed = "\n      time datetime=1700000300000 format=\"countdown\"";
    use api::Provider::*;
    for (source, provider, features) in [
        (app("", "", ""), Queries, &["queries"][..]),
        (app("", "", timed), TimedQueries, &["query-clock"]),
        (
            app(&load(""), read, fade),
            QueryCommands,
            &["commands", "query-clock", "reads", "query-motion"],
        ),
        (
            app(&load("  method \"POST\"\n"), send, ""),
            QueryCommands,
            &["commands", "query-clock", "sends"],
        ),
    ] {
        file(&root, "app.contract", &source);
        let (product, plan, _) = super::super::compile(&root, false, None).unwrap();
        assert_eq!(product.provider(&plan), provider, "{source}");
        assert_eq!(product.app_code.as_ref().unwrap().sources, ["word"]);
        assert_eq!(api::live::grants(&product), "secret.keep token");
        assert!(receipt(&product).is_some(), "the build has a worker");
        assert!(super::super::app_code::links(&product, &plan, false));
        let (linked, _) = super::super::app_code::app_code_host(&product, &plan, false).unwrap();
        for feature in features.iter().chain(&["app-code", "query-secrets"]) {
            assert!(linked.contains(feature), "{feature}: {linked:?}\n{source}");
        }
    }

    // A crate that answers nothing of the plan brings no worker.
    let alone =
        "component App:\n  resource word = word() as shape string\n  view:\n    text word\n";
    file(&root, "app.contract", alone);
    let (product, _, _) = super::super::compile(&root, false, None).unwrap();
    assert!(receipt(&product).is_none());
}

#[test]
fn compiled_code_and_live_queries_keep_the_worker_beside_packages() {
    let dir = tempfile::tempdir().unwrap();
    app(dir.path());
    let root = dir.path().join("app");
    file(&root, "app.rs", WORD);
    let grants = "fn grants(&self) -> &str {\n    \"secret.keep token\"\n}\n";
    file(&root, "data/src/lib.rs", grants);
    // An input of the data crate's own puts the app's lock into the receipt.
    file(&root, "data/build.rs", "");
    file(dir.path(), "Cargo.lock", "version = 4\n");
    file(&root, "modules/still/linux/lib.rs", "// boundary double");
    let module = "module:\n  read take() -> string\n";
    file(&root, "modules/still/module.contract", module);
    let settings = fs::read_to_string(root.join("app.json")).unwrap();
    let settings = settings.replacen(
        '{',
        r#"{"grants":["clipboard.write"],"packages":["local/still"],"#,
        1,
    );
    file(&root, "app.json", &settings);
    let clipboard = "  action copy:\n    copyText(word)\n";
    let native = "  resource shot = take() as shape string\n";
    let twice = "  resource total = twice(1) as shape number\n";
    // The check of the window before it starts the worker.
    let opens = api::live::beside_modules;
    for (head, part, view) in [
        ("", clipboard, "      button \"Copy\" press=copy\n"),
        (
            "use take from \"local/still\"\n",
            native,
            "      text shot\n",
        ),
    ] {
        let app = |crate_source: &str, shown: &str| {
            format!("{head}component App:\n  resource word = word() as shape string\n{crate_source}{part}  view:\n    column:\n      text word\n{shown}{view}")
        };
        let source = app(twice, "      text total.toString()\n");
        file(&root, "app.contract", &source);
        let (mut product, plan, _) = super::super::compile(&root, false, None).unwrap();
        assert_eq!(product.provider(&plan), api::Provider::Providers);
        assert_eq!(product.app_code.as_ref().unwrap().sources, ["word"]);
        let named = receipt(&product).expect("the build has a worker");
        assert!(named.app_lock.is_some(), "{source}");
        assert_eq!(api::live::grants(&product), "secret.keep token");
        let (features, _) = super::super::providers::services(&product, &plan, false);
        for feature in ["queries", "query-secrets"] {
            assert!(features.contains(feature), "{features}");
        }
        let worker = root.join(api::live::FILE);
        fs::write(&worker, "queries").unwrap();
        api::live::seal(&mut product, &plan, &worker).unwrap();
        super::super::tests::open(&product, &plan, &worker).unwrap();
        assert_eq!(opens(&product, &plan, &worker), Ok(true));
        fs::write(&worker, "another").unwrap();
        assert!(opens(&product, &plan, &worker).is_err());

        // Compiled code that answers every source leaves the crate without a worker.
        file(&root, "app.contract", &app("", ""));
        let (product, plan, _) = super::super::compile(&root, false, None).unwrap();
        assert_eq!(product.provider(&plan), api::Provider::Providers);
        assert!(receipt(&product).is_none(), "{source}");
        assert_eq!(opens(&product, &plan, &worker), Ok(false));
        super::super::tests::open(&product, &plan, &worker).unwrap();
    }
}
