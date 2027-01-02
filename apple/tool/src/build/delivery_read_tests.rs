//! An update keeps the folders and files that the installed app may read.
use super::*;

#[test]
fn an_ios_picture_update_needs_no_installed_drag_grants() {
    let plan = |path: &str| {
        contract::compile(&format!(
            r#"component App:
  view:
    link href="/" draggable=true dataTransfer=DataTransfer(files=["{path}"], names=["A"]):
      text "Drag"
"#
        ))
        .unwrap()
    };
    let prior = plan("assets/a.jpg");
    let fixture = signed::Fixture::new();
    let bundle = tempfile::tempdir().unwrap();
    for path in ["assets/b.png", "app:/tmp/a", "app:/data/a"] {
        let next = plan(path);
        let update = fixture.manifest(&[("hello.plan", &next.encode())]);
        let result = check_ios_update(Some(&prior), &next, &update);
        if path.starts_with("app:/data/") {
            assert!(result.unwrap_err().contains("ExactDragReads.json"));
        } else {
            result.unwrap();
            let data = bootstrap(&signed_root()).to_string().into_bytes();
            record_ios_needs(
                bundle.path(),
                Some(data),
                &next,
                bundle.path(),
                &contract::Manifest::default(),
                false,
                false,
            )
            .unwrap();
        }
    }
}

#[test]
fn an_ios_update_keeps_the_installed_drag_read_folders() {
    check_read_update(false, false);
}

#[test]
fn a_mac_update_keeps_the_installed_drag_read_folders() {
    check_read_update(true, false);
}

#[test]
fn an_update_keeps_the_share_read_folders_on_both_apple_hosts() {
    for mac in [false, true] {
        check_read_update(mac, true);
    }
}

fn check_read_update(mac: bool, share: bool) {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"component App:
  action send:
    share(files=["app:/data/mail/a"])
  view:
    link press=send href="/" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/a"], names=["A"]):
      text "Drag"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let build = |folder| {
        let (drag, send) = if share {
            ("mail", folder)
        } else {
            (folder, "mail")
        };
        let manifest = serde_json::json!({
            "app": {"name":"Words", "id":"org.example.words"},
            "grants": [format!("fs.read app:/data/{send}")]
        });
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let (_, map) = contract::compile_path_mapped(&entry).unwrap();
        fs::write(
            root.join("app.ts"),
            format!(r#"export const grants = "fs.read app:/data/{drag}";"#),
        )
        .unwrap();
        let host = if mac { "macos" } else { "ios" };
        crate::build::stage_file_reads(root, &plan, &map, Some(host)).unwrap();
        let data = bootstrap(&signed_root()).to_string().into_bytes();
        let bytes = if mac {
            record_mac_host(
                &data,
                ["drag_files"],
                root,
                (&plan, &plan.encode()),
                &NO_VECTORS,
            )
            .unwrap()
        } else {
            record_ios_needs(
                root,
                Some(data),
                &plan,
                root,
                &contract::Manifest::default(),
                false,
                false,
            )
            .unwrap()
            .unwrap()
        };
        serde_json::from_slice::<exact_delivery::DeliveryBootstrap>(&bytes)
            .unwrap()
            .linked_capabilities
    };
    let mut fixture = signed::Fixture::new();
    fixture.envelope.plan_format = exact_plan::FORMAT_VERSION;
    fixture.envelope.linked_capabilities = build("mail");
    let asset = if mac { "plan.bin" } else { "hello.plan" };
    let mut update = fixture.manifest(&[(asset, &plan.encode())]);
    update.linked_capabilities = build("mail/a");
    let result = fixture
        .open()
        .stage_update(fixture.signed(1, &update).input(), signed::SCHEMA);
    assert!(result.unwrap_err().to_string().contains(if share {
        "ExactShareReads.json"
    } else {
        "ExactDragReads.json"
    }));
    update.linked_capabilities = build("mail");
    if !mac {
        check_ios_update(None, &plan, &update).unwrap();
    }
    fixture
        .open()
        .stage_update(fixture.signed(2, &update).input(), signed::SCHEMA)
        .unwrap();
}

#[test]
fn an_ios_file_share_update_needs_the_reader_and_grants_for_unguarded_paths() {
    let source = r#"type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  action send:
    share(files=["app:/data/words.csv"])
  view:
    button "Send" press=send
"#;
    let plan = contract::compile(source).unwrap();
    let guarded = source.replace("    share(", "    if page.canShareFiles:\n      share(");
    let prior = contract::compile(&guarded).unwrap();
    let fixture = signed::Fixture::new();
    let mut installed = fixture.manifest(&[("hello.plan", &prior.encode())]);
    installed.linked_capabilities = ios_needs(&prior);
    check_ios_update(None, &prior, &installed).unwrap();

    let mut update = fixture.manifest(&[("hello.plan", &plan.encode())]);
    update.linked_capabilities = installed.linked_capabilities;
    let error = check_ios_update(Some(&prior), &plan, &update).unwrap_err();
    assert!(error.contains("ExactShareReads.json"), "{error}");

    // Quick Look alone can install grants without the share reader.
    update.linked_capabilities.clear();
    update.linked_capabilities.insert(format!(
        "host.ios.v1.file:ExactShareReads.json#{}",
        digest(r#"["app:/data"]"#)
    ));
    let error = check_ios_update(None, &plan, &update).unwrap_err();
    assert!(error.contains("share(files="), "{error}");
    update.linked_capabilities.extend(ios_needs(&plan));
    check_ios_update(None, &plan, &update).unwrap();
}

#[test]
fn an_ios_file_preview_needs_quick_look_and_the_read_table() {
    let before = contract::compile("component App:\n  view:\n    text \"Plan\"\n").unwrap();
    let plan = contract::compile("component App:\n  action read:\n    showFile(\"app:/data/plan.pdf\")\n  view:\n    button \"Read\" press=read\n").unwrap();
    let mut update = signed::Fixture::new().manifest(&[("hello.plan", &plan.encode())]);
    let check =
        |update: &exact_delivery::BundleManifest| check_ios_update(Some(&before), &plan, update);
    assert!(check(&update).unwrap_err().contains("showFile"));
    update.linked_capabilities = ios_needs(&plan);
    assert!(check(&update).unwrap_err().contains("ExactShareReads.json"));
    update.linked_capabilities.insert(format!(
        "host.ios.v1.file:ExactShareReads.json#{}",
        digest("[]")
    ));
    check(&update).unwrap();
}

#[test]
fn an_ios_update_needs_the_share_template_renderer() {
    let source = r##"component App:
  action send:
    share(files=["#report"])
  view:
    column:
      template id="report" width=360:
        text "Today"
      button "Share" press=send
"##;
    let (prior, installed) = drawing(&source.replace("template", "column"));
    let (plan, update) = drawing(source);
    let why = check_ios_update(Some(&prior), &plan, &installed).unwrap_err();
    assert!(why.contains("template") && why.contains("binary"), "{why}");
    check_ios_update(None, &plan, &update).unwrap();

    let mut fixture = signed::Fixture::new();
    fixture.envelope.linked_capabilities = installed.linked_capabilities;
    let mut manifest = fixture.manifest(&[("hello.plan", &plan.encode())]);
    manifest.linked_capabilities = update.linked_capabilities;
    let candidate = fixture.signed(1, &manifest);
    let staged = fixture
        .open()
        .stage_update(candidate.input(), signed::SCHEMA);
    assert!(
        matches!(staged, Err(exact_delivery::Error::Envelope(ref reason))
        if reason == "capability host.ios.v1.share_template"),
        "{staged:?}"
    );
}

#[test]
fn ios_delivery_keeps_compiled_app_code_digest_on_ui_ts_edits_and_refuses_code_edits() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ios.upd","name":"Upd"}}"#,
    )
    .unwrap();
    let write_app = |label: &str, rs_body: &str, ts_body: &str| {
        fs::write(
            app.join("app.contract"),
            format!(
                "component App:\n  resource r = fromRs() as shape string\n  resource t = fromTs() as shape string\n  view:\n    column:\n      text \"{label}\"\n      text r\n      text t\n"
            ),
        )
        .unwrap();
        fs::write(app.join("app.rs"), rs_body).unwrap();
        fs::write(app.join("app.ts"), ts_body).unwrap();
        contract::compile_path(&app.join("app.contract")).unwrap()
    };
    let rs_v1 = r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: fromRs);
impl App {
    async fn from_rs(&self) -> Result<String, Error> { Ok("v1".into()) }
}
"#;
    let plan1 = write_app(
        "Hello v1",
        rs_v1,
        "export function fromTs() { return 'ts1'; }\n",
    );
    let config = serde_json::to_vec(&bootstrap(&signed_root())).unwrap();
    let bundle = tempfile::tempdir().unwrap();
    let manifest = contract::Manifest::read(app).unwrap();
    let record = |plan: &exact_plan::Plan| {
        let bytes = record_ios_needs(
            bundle.path(),
            Some(config.clone()),
            plan,
            app,
            &manifest,
            false,
            true,
        )
        .unwrap()
        .unwrap();
        let cfg: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            cfg.linked_capabilities,
            ios_source_needs(app, plan).unwrap()
        );
        cfg.linked_capabilities
    };
    let stage = |installed: &std::collections::BTreeSet<String>,
                 listed: std::collections::BTreeSet<String>| {
        let mut fixture = signed::Fixture::new();
        fixture.envelope.linked_capabilities = installed.clone();
        let mut update = fixture.manifest(&[("hello.plan", b"plan")]);
        update.linked_capabilities = listed;
        let signed = fixture.signed(1, &update);
        fixture
            .open()
            .stage_update(signed.input(), signed::SCHEMA)
            .map_or_else(|e| e.to_string(), |_| "staged".into())
    };
    let digest1 = exact_library_build::delivery_digest(
        app,
        exact_library_build::Host::Ios,
        &plan1,
        &manifest.json,
    )
    .unwrap()
    .unwrap();
    let installed = record(&plan1);
    assert!(installed.contains(&format!("{}{digest1}", exact_delivery::IOS_APP_CODE)));

    // Editing Contract UI and app.ts keeps the identical compiled app-code digest -> accepted.
    let plan2 = write_app(
        "Hello v2",
        rs_v1,
        "export function fromTs() { return 'ts2'; }\n",
    );
    let digest2 = exact_library_build::delivery_digest(
        app,
        exact_library_build::Host::Ios,
        &plan2,
        &manifest.json,
    )
    .unwrap()
    .unwrap();
    assert_eq!(digest1, digest2);
    assert_eq!(stage(&installed, record(&plan2)), "staged");

    // Editing app.rs changes the digest -> refused by exact-delivery (LLP 1172.014 E7).
    let rs_v2 = rs_v1.replace("\"v1\"", "\"v2\"");
    let plan3 = write_app(
        "Hello v2",
        &rs_v2,
        "export function fromTs() { return 'ts2'; }\n",
    );
    let digest3 = exact_library_build::delivery_digest(
        app,
        exact_library_build::Host::Ios,
        &plan3,
        &manifest.json,
    )
    .unwrap()
    .unwrap();
    assert_ne!(digest1, digest3);
    let err = stage(&installed, record(&plan3));
    assert!(
        err.contains("compiled app code, which only a new binary can change"),
        "{err}"
    );
}
