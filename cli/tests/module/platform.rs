//! A local package that only some hosts use (LLP 1258.003 D4).

use exact_module_schema::local::Release;
use exact_op::{Envelope, Verdict};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const PACKAGE: &str = "local/item-entry";
const SOURCE: &str = r#"use item-entry from "local/item-entry"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state code = ""
  action enter(value: string):
    code = value
  view:
    column:
      if page.platform != "android":
        item-entry(prompt="Enter item code", entered=enter, width="100%", height=44)
      text code
"#;
const USE: &str = "item-entry(";

/// The search field of Shop, which needs a grant here and has no provider for Android.
fn shop() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/shop/modules/item-entry");
    let module = dir.path().join("modules/item-entry");
    for file in [
        "ios/ItemEntry.swift",
        "macos/ItemEntry.swift",
        "web/index.mjs",
    ] {
        fs::create_dir_all(module.join(file).parent().unwrap()).unwrap();
        fs::copy(shop.join(file), module.join(file)).unwrap();
    }
    let declared = fs::read_to_string(shop.join("module.contract")).unwrap();
    let declared = declared.replace("module:\n", "module:\n  requires media.camera\n");
    fs::write(module.join("module.contract"), declared).unwrap();
    fs::write(dir.path().join("app.contract"), SOURCE).unwrap();
    manifest(dir.path(), json!({"grants": ["media.camera"]}));
    dir
}

fn manifest(app: &Path, more: Value) {
    let mut all = json!({"app": {"id": "org.example.shop", "name": "Shop"},
        "packages": [PACKAGE],
        "apple": {"permissions": {"NSCameraUsageDescription": "Reads item codes"}}});
    let more = more.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(more);
    fs::write(app.join("app.json"), all.to_string()).unwrap();
}

fn run(app: &Path, line: &str) -> Envelope {
    let args: Vec<_> = line.split(' ').map(str::to_owned).collect();
    exact_cli::run(&args, app)
}

/// What `host` selects, as its receipt has it.
fn release(app: &Path, host: &str) -> Release {
    let out = run(app, &format!("module inspect {host}"));
    assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
    serde_json::from_value(out.result["surface"].clone()).unwrap()
}

fn selects(release: &Release) -> bool {
    let named = release.implementations.contains_key(PACKAGE);
    assert_eq!(named, !release.surface.entries.is_empty(), "{release:?}");
    assert_eq!(named, !release.grants.is_empty(), "{release:?}");
    named
}

#[test]
fn a_host_that_never_shows_a_view_selects_nothing_of_its_package() {
    let dir = shop();
    let app = dir.path();
    for host in ["ios", "macos", "web", "android"] {
        assert_eq!(selects(&release(app, host)), host != "android", "{host}");
    }
    assert_eq!(run(app, "check android").verdict, Verdict::Pass);
    // Only a host that shows the view needs the grant.
    manifest(app, json!({}));
    assert_eq!(run(app, "check android").verdict, Verdict::Pass);
    assert_ne!(run(app, "check ios").verdict, Verdict::Pass);

    fs::write(
        app.join("app.contract"),
        SOURCE.replace("\"android\"", "\"web\""),
    )
    .unwrap();
    assert!(!selects(&release(app, "web")));
}

#[test]
fn a_reachable_view_without_a_provider_is_refused_where_it_is_used() {
    let dir = shop();
    let app = dir.path();
    let source = SOURCE.replace("\"android\"", "\"web\"");
    fs::write(app.join("app.contract"), &source).unwrap();
    let out = run(app, "check android");
    let [finding] = &out.findings[..] else {
        panic!("{:?}", out.findings);
    };
    let range = finding.range.as_ref().unwrap();
    assert_eq!(range.file, "app.contract", "{finding:?}");
    assert_eq!(range.start, source.find(USE).unwrap(), "{finding:?}");
    let message = &finding.message;
    assert!(message.contains("modules/item-entry/android/"), "{message}");
}

#[test]
fn link_keeps_a_package_that_no_arm_of_the_host_uses() {
    let dir = shop();
    let app = dir.path();
    let omitted = release(app, "android");
    let linked = json!({"grants": ["media.camera"], "link": [PACKAGE]});
    manifest(app, linked.clone());
    // Nothing on Android uses it, so app.json is the place to change.
    let out = run(app, "check android");
    assert_eq!(out.text.lines().next(), Some("app.json:0: check.finding"));

    let provider = app.join("modules/item-entry/android/ItemEntry.kt");
    fs::create_dir_all(provider.parent().unwrap()).unwrap();
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/shop/modules/item-entry");
    fs::copy(shop.join("android/ItemEntry.kt"), &provider).unwrap();
    let retained = release(app, "android");
    assert!(selects(&retained));

    // An update shows the view on Android. Only the binary that holds the package takes it.
    manifest(app, json!({"grants": ["media.camera"]}));
    assert!(!selects(&release(app, "android")));
    fs::write(
        app.join("app.contract"),
        SOURCE.replace("\"android\"", "\"web\""),
    )
    .unwrap();
    let update = release(app, "android");
    retained.check(&update).unwrap();
    let refused = omitted.check(&update).unwrap_err();
    assert!(
        refused.contains("is not linked in this artifact"),
        "{refused}"
    );
}

/// A mutation keeps its place on a host whose arms never send to it, and its `then` action goes.
#[test]
fn a_host_that_never_sends_a_call_needs_no_provider_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/tape");
    fs::create_dir_all(module.join("web")).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async cameFrom() -> string\n",
    )
    .unwrap();
    fs::write(
        module.join("web/index.mjs"),
        "export const implementation = () => ({async cameFrom() {return location.href;}});\n",
    )
    .unwrap();
    let named =
        json!({"app": {"id": "org.example.tape", "name": "Tape"}, "packages": ["local/tape"]});
    fs::write(app.join("app.json"), named.to_string()).unwrap();
    let source = r#"use { cameFrom } from "local/tape"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state arrived = false
  state address = ""
  mutation first as shape string
    then ask
    on failed(e):
      address = e.code
  mutation came as shape string then landed
  action start:
    if page.platform == "web":
      send first = cameFrom()
  action ask:
    if page.platform == "web" && !arrived:
      send came = cameFrom()
  action landed:
    arrived = true
    address = came ?? ""
  view:
    column:
      button "Start" press=start
      text address
"#;
    for (source, passes) in [
        (source.to_owned(), true),
        (source.replace("page.platform == \"web\" &&", ""), true),
        (
            source.replace("page.platform == \"web\"", "!arrived"),
            false,
        ),
    ] {
        fs::write(app.join("app.contract"), source).unwrap();
        for host in ["web", "ios", "android"] {
            let out = run(app, &format!("check {host}"));
            let expected = passes || host == "web";
            assert_eq!(
                out.verdict == Verdict::Pass,
                expected,
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn reading_editor_links_only_when_selected() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let path = app.join("app.contract");
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.readings","name":"Readings"}}"#,
    )
    .unwrap();
    fs::write(
        &path,
        "component App:\n  view:\n    textarea aria-label=\"Sentence\"\n",
    )
    .unwrap();
    let before = release(app, "ios");
    let result = run(app, "module install reading-editor");
    assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
    assert_eq!(release(app, "ios"), before);
    let manifest = app.join("app.json");
    let installed = fs::read(&manifest).unwrap();
    let mut seeded: Value = serde_json::from_slice(&installed).unwrap();
    seeded["link"] = json!(["local/reading-editor"]);
    fs::write(&manifest, seeded.to_string()).unwrap();
    assert_ne!(release(app, "ios"), before);
    fs::write(&manifest, installed).unwrap();
    fs::write(
        &path,
        include_str!("../../../modules/schema/src/local/install/reading-editor/readings.contract"),
    )
    .unwrap();
    let selected = release(app, "ios");
    assert_eq!(selected.surface.entries.len(), 1);
    assert_eq!(
        selected.surface.entries.first().unwrap().symbol_name,
        "reading-editor"
    );
    assert_eq!(release(app, "macos").surface.entries.len(), 1);
    for host in ["android", "linux", "windows", "web"] {
        let out = run(app, &format!("check {host}"));
        assert!(
            out.findings.iter().any(|finding| {
                (finding.id == "contract-module-target-unsupported"
                    || finding
                        .message
                        .contains("contract-module-target-unsupported"))
                    && finding.message.contains("local/reading-editor")
            }),
            "{host}: {:?}",
            out.findings
        );
    }
}

#[test]
fn screenshots_need_both_grants_and_a_windows_provider() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let manifest = app.join("app.json");
    let read = "fs.read app:/data/shot.png";
    let create = "fs.write screenshots:/";
    let mut config = json!({
        "app":{"id":"dev.exact.shot","name":"Shot"}, "grants":[read, create]
    });
    fs::write(&manifest, config.to_string()).unwrap();
    let out = run(app, "module install screenshots");
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let guide = include_str!("../../../docs/site/pages/platforms/windows.md");
    let page = guide
        .split("```contract\n")
        .find(|block| block.starts_with("use saveScreenshot "))
        .unwrap();
    fs::write(app.join("app.contract"), page.split_once("```").unwrap().0).unwrap();
    let out = run(app, "check windows");
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
    let out = run(app, "check linux");
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("screenshots")),
        "{out:?}"
    );
    config["packages"] = json!(["local/screenshots"]);
    for (grant, missing) in [(read, create), (create, "fs.read")] {
        config["grants"] = json!([grant]);
        fs::write(&manifest, config.to_string()).unwrap();
        let out = run(app, "check windows");
        assert!(
            out.findings.iter().any(|f| f.message.contains(missing)),
            "{out:?}"
        );
    }

    // A local module can have the same name and serve another purpose.
    for file in ["app.contract", "modules/screenshots/module.contract"] {
        let file = app.join(file);
        let text = fs::read_to_string(&file).unwrap();
        fs::write(file, text.replace("saveScreenshot", "exportImage")).unwrap();
    }
    let provider = app.join("modules/screenshots/windows/app.rs");
    fs::write(provider, "exact_app::export!(Provider: exportImage);\n").unwrap();
    let out = run(app, "check windows");
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
}
