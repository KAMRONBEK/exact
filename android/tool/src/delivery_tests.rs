use crate::delivery::{inputs, stage_delivery, JAVA};
use crate::delivery_fixture::{app_with, key, now, signed_root, DAY};
use crate::Product;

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

const FACTS: &str = "cleartext=0\nopen-url=0\nworld=\nimages=1\nvideo=0\nmaterial-sp=14,16\n";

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
    staged.stage(FACTS).unwrap();
    let embedded: std::collections::BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&staged.read("delivery-assets.json")).unwrap();
    let names: Vec<_> = embedded.keys().collect();
    assert_eq!(names, ["app.ibc", "app.plan"]);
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
        format!(
            "host.android.v1.file:assets/art/logo.png#{}",
            short(b"logo")
        ),
        "host.android.v1.images".into(),
        format!("host.android.v1.manifest:{}", short(b"manifest")),
        "host.android.v1.material-sp:14,16".into(),
        format!("host.android.v1.modules:{}", short(calls.as_bytes())),
        format!("host.android.v1.plan:{}", digest(b"plan")),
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
    let names: Vec<_> = files.map(|file| format!("{:?}", file.asset)).collect();
    let list = format!("val PLAN_FILES = listOf({})", names.join(", "));
    assert!(host.contains(&list), "{list}");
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
    let error = refusal(&staged, &FACTS.replace("world=", "world=orbit"));
    assert!(error.contains("a world"), "{error}");
    let error = refusal(&staged, &FACTS.replace("world=", "worlds="));
    assert!(error.contains("needs world=<value>"), "{error}");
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
