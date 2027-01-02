use crate::delivery::{files, inputs, stage_assets, stage_delivery, JAVA};
use crate::delivery_fixture::{app_with, key, now, signed_root, DAY};
use crate::Product;

/// `package-apk.sh` first copies each picture, sound and video of the app's `assets` folder.
#[test]
fn an_apk_holds_the_files_that_the_app_lists_for_android() {
    let dir = tempfile::tempdir().unwrap();
    let (app, stage) = (dir.path().join("app"), dir.path().join("stage"));
    let write = |file: &std::path::Path| {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "data").unwrap();
    };
    let tape = "assets/tape/1.mp3";
    let words = [
        "assets/words/en.txt",
        "assets/words/.note",
        "assets/one.json",
        tape,
    ];
    for file in words {
        write(&app.join(file));
    }
    write(&stage.join(format!("app_{tape}")));
    let staged = |manifest: &str| {
        std::fs::write(app.join("app.json"), manifest).unwrap();
        stage_assets(&app, &stage).unwrap();
        Vec::from_iter(files(&stage).unwrap().into_keys())
    };
    let own = r#"{"app":{"id":"org.example.words","name":"Words"}"#;
    let tape = format!("app_{tape}");
    assert_eq!(staged(&format!("{own}}}")), [tape.as_str()]);
    let own =
        format!(r#"{own},"assets":["assets/words"],"host":{{"web":{{"assets":["assets/tape"]}},"#);
    let listed = ["app_assets/one.json", "app_assets/words/en.txt"];
    assert_eq!(
        staged(&format!(
            r#"{own}"android":{{"assets":["assets/one.json"]}}}}}}"#
        )),
        listed
    );
}

#[test]
fn apps_without_delivery_json_keep_their_inputs() {
    let workspace = crate::workspace().unwrap();
    let app = tempfile::tempdir().unwrap();
    assert_eq!(
        inputs(&workspace, Product::Hello, app.path()).unwrap(),
        None
    );
    assert_eq!(
        inputs(&workspace, Product::Hello, &workspace.join("apps/hello")).unwrap(),
        None,
        "Hello carries no delivery.json, so its APK inputs are unchanged"
    );
}

#[test]
fn delivery_json_selects_the_java_source_and_the_asset() {
    let workspace = crate::workspace().unwrap();
    let app = app_with(&signed_root(&key(), now() - DAY));
    let opted = inputs(&workspace, Product::Hello, app.path())
        .unwrap()
        .unwrap();
    assert_eq!(opted.java, workspace.join(JAVA));
    assert!(opted.java.is_file());
    let stored: exact_delivery::DeliveryBootstrap =
        serde_json::from_slice(&opted.bootstrap).unwrap();
    assert_eq!(stored.origin, "https://updates.example/app");
    assert_eq!(
        inputs(&workspace, Product::Reference, app.path()).unwrap(),
        None
    );
}

#[test]
fn opted_in_hello_is_measured_against_its_own_row() {
    let ledger = crate::ledger::Ledger::read(include_str!("../../ledger.toml")).unwrap();
    let hello = ledger.row(Product::Hello);
    let plain = hello.ceiling;
    let opted = ledger.hello_delivery.ceiling;
    assert_eq!(plain.plan, 4096, "plain Hello keeps its plan ceiling");
    // A bootstrap of a few KiB fits beside the plan, and the verifier and its entries fit
    // beside the library.
    assert!(opted.plan >= plain.plan + 8192, "{opted:?}");
    assert!(opted.library > plain.library && opted.dex > plain.dex && opted.apk > plain.apk);
    let bootstrap = vec![b' '; 5 * 1024];
    let measured = crate::Sizes {
        plan: hello.measured.plan + bootstrap.len() as u64,
        ..hello.measured
    };
    assert!(
        measured.check(plain).is_err(),
        "plain row refuses a 5 KiB bootstrap"
    );
    measured.check(opted).unwrap();
    assert!(ledger.hello_delivery.measured.check(plain).is_err());
}

#[test]
fn seeded_forged_or_expired_delivery_json_is_refused() {
    let workspace = crate::workspace().unwrap();
    let root = signed_root(&key(), now() - DAY);
    let signature = root.trim_end().rfind(' ').unwrap() + 1;
    let flipped = if &root[signature..=signature] == "0" {
        "1"
    } else {
        "0"
    };
    let forged = format!("{}{flipped}{}", &root[..signature], &root[signature + 1..]);
    let expired = signed_root(&key(), now() - 200 * DAY);
    for (root, reason) in [(forged, "InsufficientSignatures"), (expired, "RootExpired")] {
        let app = app_with(&root);
        let error = inputs(&workspace, Product::Hello, app.path()).unwrap_err();
        assert!(
            error.contains("invalid") && error.contains(reason),
            "expected {reason}, got {error}"
        );
        println!("seed refused: {error}");
    }
}

/// The staged files of an app whose APK would hold a plan, bytecode and one image.
struct Staged {
    app: tempfile::TempDir,
    dir: tempfile::TempDir,
}

const FACTS: &str =
    "cleartext=0\nopen-url=0\nlive-updates=0\ndrawn=\nimages=1\nvideo=0\nmaterial-sp=14,16\n";

impl Staged {
    fn new() -> Self {
        let app = app_with(&signed_root(&key(), now() - DAY));
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("assets/app.plan", "plan"),
            ("assets/app.ibc", "code"),
            ("assets/exact-origin.txt", "not from the plan"),
            ("assets/app_assets/art/logo.png", "logo"),
            ("dex/classes.dex", "dex"),
            ("lib/arm64-v8a/libexact_android.so", "library"),
            ("modules/AndroidManifest.xml", "manifest"),
            ("modules/calls.kt", "calls"),
            ("modules/resources.zip", "not listed"),
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self { app, dir }
    }

    fn stage(&self, facts: &str) -> crate::Result<()> {
        let path = |name| self.dir.path().join(name);
        std::fs::write(path("facts"), facts).unwrap();
        stage_delivery(
            self.app.path(),
            self.dir.path(),
            &path("facts"),
            &path("modules"),
        )
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.path().join("assets").join(name)).unwrap()
    }

    fn set(&self, field: &str, value: serde_json::Value) {
        let path = self.app.path().join("delivery.json");
        let source = std::fs::read(&path).unwrap();
        let mut json: serde_json::Value = serde_json::from_slice(&source).unwrap();
        json[field] = value;
        std::fs::write(&path, json.to_string()).unwrap();
    }

    fn change(&self, from: &str, to: &str) {
        let path = self.app.path().join("delivery.json");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{text}");
        std::fs::write(&path, text.replace(from, to)).unwrap();
    }
}

fn digest(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    exact_delivery::encode_hex(digest.as_ref().try_into().unwrap())
}

#[test]
fn a_hybrid_apk_gets_the_digests_of_its_plan_files_and_the_features_it_links() {
    let staged = Staged::new();
    let images = staged.dir.path().join("assets/ExactImages");
    std::fs::create_dir(&images).unwrap();
    std::fs::write(images.join("logo.svg.png"), b"drawing").unwrap();
    std::fs::write(staged.dir.path().join("assets/app.collection"), b"records").unwrap();
    staged.stage(FACTS).unwrap();
    let embedded: std::collections::BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&staged.read("delivery-assets.json")).unwrap();
    let names: Vec<_> = embedded.keys().collect();
    assert_eq!(names, ["app.collection", "app.ibc", "app.plan"]);
    let plan = &embedded["app.plan"];
    assert_eq!(exact_delivery::encode_hex(plan.sha256), digest(b"plan"));
    assert_eq!(plan.bytes, 4);

    let (bootstrap, _) =
        exact_delivery::DeliveryBootstrap::parse_for_launch(&staged.read("delivery.json")).unwrap();
    let linked: Vec<_> = bootstrap.linked_capabilities.iter().collect();
    let short = |bytes| digest(bytes)[..16].to_owned();
    let calls = format!("calls.kt {}\n", short(b"calls"));
    let expected = [
        "host.android.v1".into(),
        "host.android.v1.collection".into(),
        format!(
            "host.android.v1.file:ExactImages/logo.svg.png#{}",
            short(b"drawing")
        ),
        format!(
            "host.android.v1.file:assets/art/logo.png#{}",
            short(b"logo")
        ),
        "host.android.v1.images".into(),
        format!("host.android.v1.manifest:{}", short(b"manifest")),
        "host.android.v1.material-sp:14,16".into(),
        format!("host.android.v1.modules:{}", short(calls.as_bytes())),
        format!("host.android.v1.plan:{}", digest(b"plan")),
        format!("host.android.v1.plan:app.collection#{}", digest(b"records")),
        format!("host.android.v1.plan:app.ibc#{}", digest(b"code")),
        format!(
            "host.android.v1.schema:{:016x}{:016x}",
            exact_plan::FORMAT_DIGEST,
            exact_schema::SCHEMA_DIGEST
        ),
    ];
    assert_eq!(linked, expected.iter().collect::<Vec<_>>());
}

#[test]
fn an_apk_without_a_manifest_of_its_own_says_so() {
    let staged = Staged::new();
    std::fs::remove_file(staged.dir.path().join("modules/AndroidManifest.xml")).unwrap();
    staged.stage(FACTS).unwrap();
    let json = String::from_utf8(staged.read("delivery.json")).unwrap();
    assert!(
        json.contains(r#""host.android.v1.manifest:none""#),
        "{json}"
    );
}

#[test]
fn a_build_refuses_a_list_that_the_device_could_not_read() {
    let staged = Staged::new();
    for image in 0..1000 {
        let path = format!("assets/app_assets/art/{image}.png");
        std::fs::write(staged.dir.path().join(path), b"image").unwrap();
    }
    let error = staged.stage(FACTS).unwrap_err();
    assert!(error.contains("a line for each image"), "{error}");
}

#[test]
fn the_device_reads_every_file_that_an_update_replaces() {
    let host =
        include_str!("../../hybrid/app/src/main/java/exact/android/delivery/ReleaseWindows.kt");
    let files = crate::delivery::feature_host().files.iter();
    let names: Vec<_> = files
        .filter(|file| file.asset != exact_delivery::ANDROID_COLLECTION.asset)
        .map(|file| format!("{:?}", file.asset))
        .collect();
    let list = format!("val PLAN_FILES = listOf({})", names.join(", "));
    assert!(host.contains(&list), "{list}");
    let records =
        include_str!("../../hybrid/app/src/main/java/exact/android/collection/Collection.kt");
    let file = format!(
        "const val COLLECTION_FILE = {:?}",
        exact_delivery::ANDROID_COLLECTION.asset
    );
    assert!(records.contains(&file), "{file}");
    let client =
        include_str!("../../hybrid/app/src/main/java/exact/android/delivery/ExactDelivery.kt");
    assert!(client.contains("if (COLLECTION) PLAN_FILES + COLLECTION_FILE else PLAN_FILES"));
}

#[test]
fn a_change_to_any_file_makes_another_apk() {
    let staged = Staged::new();
    let id = || {
        staged.stage(FACTS).unwrap();
        let (bootstrap, _) =
            exact_delivery::DeliveryBootstrap::parse_for_launch(&staged.read("delivery.json"))
                .unwrap();
        bootstrap.embedded_bundle_id.unwrap()
    };
    let mut last = id();
    assert_eq!(id(), last, "the files the build writes must not change it");
    let map = staged.dir.path().join("assets/app.plan.map.json");
    std::fs::write(&map, br#"{"svgImages":["assets/logo.svg"]}"#).unwrap();
    assert_eq!(id(), last, "the build-only map never enters the APK");
    std::fs::remove_file(map).unwrap();
    for name in [
        "assets/app.ibc",
        "dex/classes.dex",
        "lib/arm64-v8a/libexact_android.so",
    ] {
        std::fs::write(staged.dir.path().join(name), b"changed").unwrap();
        let next = id();
        assert_ne!(next, last, "{name}");
        last = next;
    }
    staged.set("targets_seq_floor", 4.into());
    assert_ne!(id(), last, "delivery.json");
}

#[test]
fn a_hybrid_build_refuses_by_name_what_an_update_cannot_serve() {
    let refusal = |staged: &Staged, facts: &str| {
        let error = staged.stage(facts).unwrap_err();
        let written = staged.dir.path().join("assets/delivery.json").exists();
        assert!(!written, "{error}");
        error
    };
    let staged = Staged::new();
    let error = refusal(&staged, &FACTS.replace("open-url=0", "open-url=1"));
    assert!(error.contains("openURL"), "{error}");
    let error = refusal(&staged, &FACTS.replace("live-updates=0", "live-updates=1"));
    assert!(error.contains("live activities"), "{error}");
    let error = refusal(&staged, &FACTS.replace("drawn=", "drawn=surfaces"));
    assert!(error.contains("a world or surfaces"), "{error}");
    let error = refusal(&staged, &FACTS.replace("drawn=", "draws="));
    assert!(error.contains("needs drawn=<value>"), "{error}");
    let requests = staged.dir.path().join("assets/launch.exls");
    std::fs::write(requests, b"requests").unwrap();
    let error = refusal(&staged, FACTS);
    assert!(error.contains("requests that start at launch"), "{error}");

    let staged = Staged::new();
    staged.change("android-arm64", "ios-arm64");
    let error = refusal(&staged, FACTS);
    assert!(error.contains("target \"android-arm64\""), "{error}");

    let format = exact_plan::FORMAT_VERSION;
    for (field, wrong) in [("plan_format", format + 1), ("runtime_abi", 2)] {
        let staged = Staged::new();
        staged.set(field, wrong.into());
        let error = refusal(&staged, FACTS);
        let needs = format!("Sign one for plan format {format} and runtime ABI 1");
        assert!(error.contains(&needs), "{field}: {error}");
    }
}

#[test]
fn a_hybrid_build_refuses_host_features_the_author_declares() {
    let staged = Staged::new();
    staged.set(
        "linked_capabilities",
        serde_json::json!(["host.android.v1.video"]),
    );
    let error = staged.stage(FACTS).unwrap_err();
    assert!(
        error.contains("cannot declare host capabilities"),
        "{error}"
    );
}

#[test]
fn a_local_origin_needs_a_build_that_allows_cleartext() {
    let staged = Staged::new();
    staged.change("https://updates.example", "http://127.0.0.1:8787");
    let error = staged.stage(FACTS).unwrap_err();
    assert!(error.contains("--allow-cleartext"), "{error}");
    staged
        .stage(&FACTS.replace("cleartext=0", "cleartext=1"))
        .unwrap();
}

#[test]
fn an_svg_without_a_viewport_uses_the_default_size_only_for_load_events_with_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let stage = app.join("out");
    std::fs::create_dir(&stage).unwrap();
    std::fs::create_dir(app.join("assets")).unwrap();
    std::fs::write(
        app.join("assets/plain.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="9" height="9"/></svg>"#,
    )
    .unwrap();
    for (params, expected) in [("", (9, 9)), ("(e: ImageLoadEvent)", (300, 150))] {
        let source = format!(
            r#"component App:
  state ready = false
  action loaded{params}:
    ready = true
  view:
    image "assets/plain.svg" alt="" load=loaded
"#
        );
        std::fs::write(app.join("app.contract"), source).unwrap();
        build_android_plan(app, &stage);
        stage_assets(app, &stage).unwrap();
        let png = std::fs::read(stage.join("ExactImages/plain.svg.png")).unwrap();
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert_eq!((width, height), expected);
    }
}

fn build_android_plan(app: &std::path::Path, stage: &std::path::Path) {
    let status = contract::build_command::run(&[
        app.join("app.contract").display().to_string(),
        "--target".into(),
        "android".into(),
        "-o".into(),
        stage.join("app.plan").display().to_string(),
    ]);
    assert_eq!(status, std::process::ExitCode::SUCCESS);
}

#[test]
fn apk_stages_only_the_svg_drawings_selected_by_images() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let stage = app.join("stage/assets");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.pictures","name":"Pictures"}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use Badge from "./badge.contract"
component App:
  view:
    column:
      Badge(icon="./assets/work.SVG")
      Badge()
"#,
    )
    .unwrap();
    std::fs::write(
        app.join("badge.contract"),
        r#"component Badge(icon: string = "assets/home.svg"):
  view:
    row:
      image icon alt=icon
      image "assets/star.svg" alt=""
"#,
    )
    .unwrap();
    std::fs::create_dir(app.join("assets")).unwrap();
    let names = ["work.SVG", "home.svg", "star.svg", "unused.svg"];
    for (i, name) in names.iter().enumerate() {
        let width = 8 + i;
        let drawing = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="8">
            <rect width="8" height="8" fill="red"/>
        </svg>"#
        );
        std::fs::write(app.join("assets").join(name), drawing).unwrap();
    }
    let (plan, _, drawings) = crate::windows_host::compile_for(app, None, true, false).unwrap();
    let windows = crate::windows_host::stage(app, app, &plan, &drawings).unwrap();
    build_android_plan(app, &stage);
    stage_assets(app, &stage).unwrap();
    let images = stage.join("ExactImages");
    assert_eq!(files(&images).unwrap().len(), 3);
    for (i, name) in names[..3].iter().enumerate() {
        let png = std::fs::read(images.join(format!("{name}.png"))).unwrap();
        let other = windows
            .join("assets/ExactImages")
            .join(format!("{name}.png"));
        assert_eq!(std::fs::read(other).unwrap(), png);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            8 + i as u32
        );
    }
    std::fs::remove_file(app.join("assets/home.svg")).unwrap();
    let error = crate::windows_host::compile(app, None, true).err().unwrap();
    assert!(error.contains("badge.contract:1:32"), "{error}");
    std::fs::write(stage.join("app.plan"), b"changed").unwrap();
    assert!(stage_assets(app, &stage)
        .unwrap_err()
        .contains("another plan"));
}

#[test]
fn signed_updates_pin_the_merged_manifest_without_compiled_code() {
    let staged = Staged::new();
    let merged = staged.dir.path().join("kotlin-aars");
    std::fs::create_dir(&merged).unwrap();
    std::fs::write(merged.join("AndroidManifest.xml"), b"merged").unwrap();
    staged.stage(FACTS).unwrap();
    let json = String::from_utf8(staged.read("delivery.json")).unwrap();
    let pin = format!("host.android.v1.manifest:{}", &digest(b"merged")[..16]);
    assert!(json.contains(&pin), "{json}");
    let app = staged.app.path();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.manifest","name":"Manifest"},"code":{"kotlin":{"libraries":["probe.aar","second.aar"]}}}"#,
    )
    .unwrap();
    std::fs::write(app.join("probe.aar"), b"library").unwrap();
    std::fs::write(app.join("second.aar"), b"second").unwrap();
    staged.stage(FACTS).unwrap();
    let json = String::from_utf8(staged.read("delivery.json")).unwrap();
    assert!(json.contains(&format!("{pin}#")));
    std::fs::write(app.join("probe.aar"), b"changed").unwrap();
    staged.stage(FACTS).unwrap();
    let updated = String::from_utf8(staged.read("delivery.json")).unwrap();
    let pins = |text: &str| {
        let bootstrap: serde_json::Value = serde_json::from_str(text).unwrap();
        bootstrap["linked_capabilities"].clone()
    };
    assert_ne!(pins(&json), pins(&updated));
    let config = std::fs::read_to_string(app.join("app.json")).unwrap();
    std::fs::rename(app.join("probe.aar"), app.join("other.aar")).unwrap();
    std::fs::write(
        app.join("app.json"),
        config.replace("probe.aar", "other.aar"),
    )
    .unwrap();
    staged.stage(FACTS).unwrap();
    let renamed = String::from_utf8(staged.read("delivery.json")).unwrap();
    std::fs::write(
        app.join("app.json"),
        config
            .replace("libraries", "dependencies")
            .replace(r#"probe.aar","second.aar"#, "dev.test:a:1"),
    )
    .unwrap();
    let missing = staged.stage(FACTS).unwrap_err();
    assert!(missing.contains("exact dev android"), "{missing}");
    assert_ne!(pins(&updated), pins(&renamed));
}

#[test]
fn signed_updates_pin_a_sibling_library_with_and_without_a_kotlin_call() {
    let staged = Staged::new();
    let root = staged.app.path();
    let app = root.join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::copy(root.join("delivery.json"), app.join("delivery.json")).unwrap();
    std::fs::write(root.join("net.aar"), b"library").unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.manifest","name":"Manifest"},"code":{"kotlin":{"libraries":["../net.aar"]}}}"#,
    ).unwrap();
    std::fs::write(
        app.join("app.kt"),
        r#"import exact.app.*
class App { fun label(): String = "ok" }
val exactApp = exactExport(::App, "label")
"#,
    )
    .unwrap();
    let stage = staged.dir.path();
    std::fs::create_dir(stage.join("kotlin-aars")).unwrap();
    let facts = stage.join("facts");
    let pin = |called: bool| {
        let contract = if called {
            "component App:\n  resource b = label() as shape string\n  view:\n    text b\n"
        } else {
            "component App:\n  view:\n    text \"ok\"\n"
        };
        std::fs::write(app.join("app.contract"), contract).unwrap();
        build_android_plan(&app, &stage.join("assets"));
        std::fs::write(&facts, format!("{FACTS}app-code={}\n", u8::from(called))).unwrap();
        stage_delivery(&app, stage, &facts, &stage.join("modules")).unwrap();
        let bootstrap: exact_delivery::DeliveryBootstrap =
            serde_json::from_slice(&staged.read("delivery.json")).unwrap();
        assert_eq!(
            bootstrap
                .linked_capabilities
                .iter()
                .any(|c| c.starts_with(exact_delivery::ANDROID_APP_CODE)),
            called
        );
        bootstrap
            .linked_capabilities
            .into_iter()
            .find(|c| c.starts_with("host.android.v1.manifest:"))
            .unwrap()
    };
    let first = pin(true);
    assert_eq!(first, pin(false));
    std::fs::write(root.join("net.aar"), b"changed").unwrap();
    assert_ne!(first, pin(false));
}
