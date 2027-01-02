//! Tests of the staged bundle, its plan and the reuse of a built host.

use crate::select::dynamic_dev_selection;
use std::fs;

#[cfg(target_os = "macos")]
#[test]
fn bundle_plan_keeps_source_and_delivery_digests_distinct() {
    use sha2::{Digest, Sha256};

    let source = format!(
        "component App:\n  view:\n    text \"{}\"\n",
        "repeated text ".repeat(4096)
    );
    let plan = contract::compile(&source).unwrap();
    let raw = plan.encode();
    let (frame, digest) = crate::bundle_plan::encode(&plan, None);
    assert_eq!(digest, format!("{:x}", Sha256::digest(&raw)));
    assert!(raw.len() - frame.len() >= 32 * 1024);
    assert_eq!(&frame[..8], b"EXACTZ1\0");
    assert_eq!(
        crate::build::decode_bundled_plan(&frame).unwrap().encode(),
        raw
    );
    let mut truncated = frame.clone();
    truncated[8..16].copy_from_slice(&(raw.len() as u64 - 1).to_le_bytes());
    assert!(crate::build::decode_bundled_plan(&truncated).is_err());
    assert_eq!(&frame[8..16], &(raw.len() as u64).to_le_bytes());

    let dir = tempfile::tempdir().unwrap();
    crate::build::delivery::record(
        dir.path(),
        Some(b"{}"),
        "plan.bin",
        &frame,
        None,
        None,
        None,
    )
    .unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("delivery-assets.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["plan.bin"]["bytes"], frame.len());
    assert_eq!(manifest["vectors.bin"]["bytes"], 4);
    assert_eq!(
        manifest["plan.bin"]["sha256"],
        serde_json::json!(Sha256::digest(&frame).as_slice())
    );

    let envelope = b"origin";
    assert_eq!(
        crate::bundle_plan::encode(&plan, Some(envelope)),
        (Vec::new(), format!("{:x}", Sha256::digest(envelope)))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn delivery_records_the_host_features_a_plan_selects() {
    let mut config = crate::build::MacosAppConfig::defaults_for("linked");
    // Menu titles and window appearance belong to the installed bundle.
    config.lang = "ja".to_owned();
    config.window.hidden_title = true;
    config.window.auto_hide_toolbar = true;
    config.window.ideal_width = Some(900.);
    config.window.ideal_height = Some(700.);
    config.window.background = Some([0xf8fafc, 0x0f172a]);
    let features = |source: &str, config: &crate::build::MacosAppConfig| {
        let plan = contract::compile(source).unwrap();
        let selected = crate::select::select_for_plan(&plan, config, true);
        crate::links::updates::host_features(&selected, &plan)
    };
    let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
    let view = |body: &str| features(&format!("component App:\n  view:\n    {body}\n"), &config);
    let text = view(r#"text "Hello""#);
    let tooltip = view(r#"text "Hello" href="/hello" title="Greeting""#);
    assert!(has(&tooltip, "tooltips") && !has(&text, "tooltips"));
    assert!(!has(&tooltip, "link_titles"));
    for setting in [
        "menu_titles",
        "hidden_title",
        "window_background",
        "ideal_window_size",
        "auto_hide_toolbar",
    ] {
        assert!(!has(&text, setting), "{setting}");
    }
    let controls = view(
        "column:\n      button \"Go\"\n      input type=\"password\" appearance=\"none\" outline=\"none\" aria-label=\"Password\"",
    );
    assert!(has(&controls, "field") && !has(&controls, "first_click"));
    assert!(!has(&controls, "password_field") && !has(&controls, "bare_field"));
    for build in ["core.development", "core.debug_info", "styled_measure"] {
        assert!(!has(&text, build) && !has(&tooltip, build), "{build}");
    }

    // An installed app without the code would drop the text, so the plan must ask for it.
    let subtitle = features(include_str!("../tests/subtitle/app.contract"), &config);
    assert!(has(&subtitle, "header_subtitle") && !has(&text, "header_subtitle"));

    // The plan names a drawing and a font stack by number, so the app has to take the drawings
    // from the update, and the update has to keep the app's font table.
    let drawn = view("svg width=24 height=24 viewBox=\"0 0 24 24\":\n      path d=\"M5 12h14\"");
    assert!(has(&drawn, "vectors-file") && !has(&text, "vectors-file"));
    let table = |family: &str| {
        let list = view(&format!("text \"Hello\" font-family=\"{family}\""));
        let table = list
            .into_iter()
            .find(|n| n.starts_with("file:font-stacks.json#"));
        table.unwrap()
    };
    assert_ne!(table("Georgia, serif"), table("Courier, monospace"));
    assert!(!text.iter().any(|n| n.starts_with("file:")));

    // An installed app without the code would read the reordered items by frame.
    let ordered = view("column:\n      text \"Hello\" order=-1");
    assert!(has(&ordered, "item_order") && !has(&text, "item_order"));

    // A pan handler needs the engine's presentation table, which pointer input alone lacks.
    let pointer = |event: &str, arguments: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action track({arguments}):\n    n = n + 1\n  view:\n    column width=200 height=200 {event}=track:\n      text \"Hello\"\n"
        );
        features(&source, &config)
    };
    let capture = pointer("pointerdowncapture", "");
    let press = pointer("pointerdown", "");
    assert!(has(&capture, "pointer") && has(&capture, "down_capture"));
    assert!(!has(&press, "down_capture"));
    let pan = pointer("pan", "dx: number, dy: number");
    assert!(has(&press, "pointer") && has(&pan, "pointer"));
    let tables = |list: &[String]| list.iter().filter(|n| n.starts_with("tables.")).count();
    assert!(tables(&pan) > tables(&press), "{pan:?} {press:?}");

    // An installed app that does not time its video would drop every `timeupdate`.
    let video = |event: &str, arguments: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action heard({arguments}):\n    n = n + 1\n  view:\n    video \"https://media.example/clip.mp4\" {event}=heard\n"
        );
        features(&source, &config)
    };
    let (play, ticks) = (video("play", ""), video("timeupdate", "seconds: number"));
    assert!(has(&play, "video_reports") && !has(&play, "video_ticks"));
    assert!(has(&ticks, "video_reports") && has(&ticks, "video_ticks"));

    // A native store answers calls that the bytecode of a build without it must implement.
    assert!(!has(&text, "store"));
    config.store = true;
    let stored = features("component App:\n  view:\n    text \"Hello\"\n", &config);
    assert!(has(&stored, "store"), "{stored:?}");
}

#[test]
fn a_bundle_carries_the_icon_of_app_json() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    // One black pixel.
    let png = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x00\x00\x00\x00:~\x9bU\x00\x00\x00\x0aIDATx\x9cc`\x00\x00\x00\x02\x00\x01H\xaf\xa4q\x00\x00\x00\x00IEND\xaeB`\x82";
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(app.join("assets/icon.png"), png).unwrap();
    let source = "component App:\n  view:\n    text \"Hello\"\n";
    fs::write(app.join("app.contract"), source).unwrap();
    let config = crate::build::MacosAppConfig::defaults_for("icon");
    for (icons, listed) in [("[]", false), (r#"[{"src":"assets/icon.png"}]"#, true)] {
        let json = format!(r#"{{"app":{{"id":"test.icon","name":"Icon"}},"icons":{icons}}}"#);
        fs::write(app.join("app.json"), json).unwrap();
        let contents = tempfile::tempdir().unwrap();
        fs::create_dir(contents.path().join("Resources")).unwrap();
        let compiled = crate::build::compile_presented_app(app, None, false).unwrap();
        compiled.stage(app, contents.path(), &config).unwrap();
        let plist = fs::read_to_string(contents.path().join("Info.plist")).unwrap();
        let key = "<key>CFBundleIconFile</key>\n  <string>ExactAppIcon.icns</string>";
        assert_eq!(plist.contains(key), listed, "{plist}");
        let icon = contents.path().join("Resources/ExactAppIcon.icns");
        assert_eq!(icon.is_file(), listed);
    }
}

/// Stage a plan with vectors and long text, and return its directory and encoded bytes.
/// Only a Mac compresses the staged plan.
#[cfg(target_os = "macos")]
fn staged_bundle_plan() -> (tempfile::TempDir, crate::build::PresentedApp, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("../tests/bound_vectors.contract");
    fs::write(
        dir.path().join("app.contract"),
        source.replace("Dynamic icon", &"repeated text ".repeat(4096)),
    )
    .unwrap();
    let compiled = crate::build::compile_presented_app(dir.path(), None, false).unwrap();
    let raw = compiled.plan.encode();
    fs::create_dir(dir.path().join("Resources")).unwrap();
    let config = crate::build::MacosAppConfig::defaults_for("reader");
    compiled.stage(dir.path(), dir.path(), &config).unwrap();
    (dir, compiled, raw)
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_bundle_plan_links_one_reader_and_lends_its_bytes() {
    let (dir, compiled, raw) = staged_bundle_plan();
    let config = crate::build::MacosAppConfig::defaults_for("reader");
    let dedicated = crate::build::select_for_plan(&compiled.plan, &config, true);
    let (_, fixed) = crate::links::emit_with_updates(&dedicated, false, false, compiled.framed());
    let (_, reusable) = crate::build::emit_links(&dynamic_dev_selection(&config.minimum_os));
    for links in [fixed, reusable] {
        assert_eq!(links.matches(crate::bundle_plan::READER).count(), 1);
    }
    let staged = |name: &str| fs::read(dir.path().join("Resources").join(name)).unwrap();
    assert_eq!(staged("plan.bin"), compiled.plan_bytes);
    assert_eq!(
        staged("vectors.bin"),
        exact_vector::bake_uikit(&compiled.plan).unwrap()
    );
    let plist = fs::read_to_string(dir.path().join("Info.plist")).unwrap();
    assert!(plist.contains(&format!(
        "<key>ExactPlanSHA256</key><string>{}</string>",
        compiled.plan_digest
    )));
    let bytes: &'static [u8] = raw.leak();
    let mapped =
        exact_plan::input::PlanInput::decode_mapped::<{ exact_plan::table_id::ALL_MASK }>(bytes)
            .unwrap();
    let decoded = mapped.plan();
    let range = bytes.as_ptr_range();
    assert!(decoded.strings.is_lent());
    assert!(decoded.strings.iter().all(|s| range.contains(&s.as_ptr())));
    let code = decoded.code_bytes();
    assert_eq!(decoded.code_owned_bytes(), 0);
    assert!(matches!(code, std::borrow::Cow::Borrowed(_)));
    if !code.is_empty() {
        assert!(range.contains(&code.as_ptr()));
    }
    if !decoded.data.is_empty() {
        assert!(range.contains(&decoded.data.as_ptr()));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_swift_bundle_plan_decoder() {
    use std::process::Command;

    let (dir, _, raw) = staged_bundle_plan();
    let bin = dir.path().join("decoder");
    let resources = dir.path().join("Resources");
    fs::write(resources.join("plain"), &raw).unwrap();
    assert!(Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "swiftc",
            "swift/BundlePlan.swift",
            "tests/BundlePlanTests.swift",
            "-o"
        ])
        .arg(&bin)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(bin)
        .current_dir(&resources)
        .status()
        .unwrap()
        .success());
    let cached = fs::read(resources.join("plan-cache/exact-plan.expl")).unwrap();
    assert_eq!(cached, raw);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_keeps_the_raw_plan_when_framing_would_grow_it() {
    let plan = contract::compile("component Hello:\n  view:\n    text \"Hello world\"\n").unwrap();
    let (bytes, _) = crate::bundle_plan::encode(&plan, None);
    assert_eq!(bytes, plan.encode());
    let selected = crate::build::select_for_plan(
        &plan,
        &crate::build::MacosAppConfig::defaults_for("hello"),
        true,
    );
    let (_, raw) = crate::links::emit_with_updates(&selected, false, false, false);
    assert!(!raw.contains("import Compression"));
    let (_, updated) = crate::links::emit_with_updates(&selected, true, false, false);
    assert!(updated.contains("import Compression"));

    // The header and savings allowance leave only one byte for LZFSE.
    let tight = vec![0x41; 32 * 1024 + 17];
    assert_eq!(crate::bundle_plan::compress(tight.clone()), tight);
}

#[test]
fn mac_release_pictures_follow_image_sources() {
    let config = crate::build::MacosAppConfig::defaults_for("Pictures");
    for (name, local) in [("assets/mark.png", true), ("symbol:star", false)] {
        let plan =
            contract::compile(&format!("component App:\n  view:\n    image \"{name}\"\n")).unwrap();
        let selected = crate::build::select_for_plan(&plan, &config, true);
        for delivery in [false, true] {
            let (_, swift) = crate::links::emit_with_updates(&selected, delivery, false, false);
            assert_eq!(
                swift.contains("func macReleasePicture("),
                delivery && local,
                "{name}"
            );
        }
    }
}

#[test]
fn mac_update_signs_only_the_pictures_its_plan_can_display() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("assets")).unwrap();
    fs::create_dir_all(root.join("ExactImages/assets")).unwrap();
    let png = b"\x89PNG\r\n\x1a\n";
    let baked = "ExactImages/assets/mark.svg.3x.png";
    for name in ["assets/cover", "assets/other.png", baked] {
        fs::write(root.join(name), png).unwrap();
    }
    fs::write(root.join("assets/notes"), "notes").unwrap();
    for (source, local, all) in [
        (r#"".//assets/mark.svg""#, true, false),
        ("(name)", true, true),
        ("`https://example.com/${name}.png`", false, false),
        ("`assets/${name}.png`", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state name = ""
  action edit(v: string):
    name = v
  view:
    column:
      input value=name input=edit aria-label="Image"
      image {source} alt=""
"#
        ))
        .unwrap();
        crate::build::delivery::record(
            root,
            Some(b"{}"),
            "plan.bin",
            &plan.encode(),
            None,
            None,
            Some(&plan),
        )
        .unwrap();
        let files: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("delivery-assets.json")).unwrap()).unwrap();
        let config = crate::build::MacosAppConfig::defaults_for("Pictures");
        let selected = crate::build::select_for_plan(&plan, &config, true);
        assert_eq!(selected.release_pictures, local, "{source}: {files}");
        assert_eq!(files[baked].is_object(), local);
        assert_eq!(files["assets/cover"].is_object(), all);
        assert_eq!(files["assets/other.png"].is_object(), all);
        assert!(files["assets/notes"].is_null());
    }
}

/// The numbers of an update's plan point into the drawings of the same release.
#[test]
fn a_mac_app_with_updates_draws_from_the_release_it_runs() {
    let source = "component App:\n  view:\n    svg width=24 height=24 viewBox=\"0 0 24 24\":\n      path d=\"M5 12h14\"\n";
    let plan = contract::compile(source).unwrap();
    let config = crate::build::MacosAppConfig::defaults_for("drawn");
    let selected = crate::build::select_for_plan(&plan, &config, true);
    for delivery in [false, true] {
        let (_, swift) = crate::links::emit_with_updates(&selected, delivery, false, false);
        assert!(swift.contains("MacVectorStore(data: macVectorData())"));
        let (_, read) = swift.split_once("func macVectorData() -> Data {").unwrap();
        let (read, _) = read.split_once("\n}\n").unwrap();
        let release = read.find("DeliveryHost.planFile(\"vectors.bin\"");
        let bundle = read.find("Bundle.main").unwrap();
        assert_eq!(release.is_some_and(|at| at < bundle), delivery, "{read}");
        // The host reads the file with the plan and drops a release that lacks it.
        let pinned = swift
            .contains("func deliveryPlanFiles(_: DeliveryHost) -> [String] { [\"vectors.bin\"] }");
        assert_eq!(pinned, delivery);
    }
}

#[test]
fn source_apps_share_the_dynamic_template_only_when_writable() {
    let temp = tempfile::tempdir().unwrap();
    let ws = temp.path();
    let template = |path: &str| {
        crate::build::publish::template_workspace(ws, &ws.join(path))
            .unwrap()
            .0
    };
    let shared = template("target/dev-macos/apps/hello/host");
    assert_eq!(shared, template("target/dev-macos/apps/group/alerts/host"));
    let local = "external/.exact/dev-macos";
    assert_eq!(template(local), ws.join(local));
    fs::create_dir_all(ws.join("loop/tables")).unwrap();
    fs::write(ws.join("loop/tables/units.toml"), "").unwrap();
    assert_eq!(template(local), shared);
    let sibling = "linked/target/dev-macos/apps/group/alerts/host";
    assert_eq!(template(sibling), ws.join(sibling));
    for marker in ["loop/tables/units.toml", "cli/tables/operations.toml"] {
        let file = ws.join("linked").join(marker);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }
    assert_eq!(template(sibling), shared);
    for path in [
        "target/dev-macos/apps-copy",
        "external/custom",
        "linked/target/dev-macos/apps/group/custom",
    ] {
        assert_eq!(template(path), ws.join(path));
    }
    fs::remove_dir_all(&shared).unwrap();
    fs::write(&shared, "occupied").unwrap();
    assert_eq!(template(local), ws.join(local));
    assert_eq!(fs::read_to_string(shared).unwrap(), "occupied");
}

#[test]
fn a_local_collection_skips_the_file_share_reader() {
    use crate::build::{compile_presented_app, MacosAppConfig};
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Page = { canShareFiles: bool }
type Word = { id: string }
collection words: Word key id origin:
  order (id)
component App:
  resource page = exactPage() as shape Page
  action export:
    if page.canShareFiles:
      share(files=["app:/data/words.csv"])
    else:
      share(text="Words")
  view:
    column:
      button "Share" press=export
      list virtualized=true height=384 estimated-item-height=48:
        for word in words:
          row height=48:
            text word.id
"#,
    )
    .unwrap();
    let app = compile_presented_app(dir.path(), None, true).unwrap();
    let selected = app.select(&mut MacosAppConfig::defaults_for("Words"), true);
    assert!(selected.origin && selected.account.is_none() && selected.share);
    assert!(!selected.archive_plan.share_files);
}

#[test]
fn compiled_plan_and_app_bindings_decide_reuse() {
    use crate::build::{compatibility::requirements, compile_presented_app, MacosAppConfig};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let mut app = compile_presented_app(dir, None, false).unwrap();
    let mut config = MacosAppConfig::defaults_for("hello");
    let (compatible, report) = requirements(&app, &config, dir, false);
    assert!(compatible, "{report}");
    assert!(requirements(&app, &config, dir, true).1["missing"] == serde_json::json!(["worlds"]));
    for (file, text, binding) in [
        ("delivery.json", "", "delivery"),
        ("app.ts", "import { read } from \"exact:secrets\";\nexport const grants = \"secret.keep totp.entries\";\nexport const probe = () => read(\"totp.entries\");\n", "secrets"),
    ] {
        fs::write(dir.join(file), text).unwrap();
        let (_, report) = requirements(&app, &config, dir, false);
        assert_eq!(report["missing"], serde_json::json!([binding]));
        fs::remove_file(dir.join(file)).unwrap();
    }
    let actor = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("app.json", r#"{"app":{"id":"org.example.hello","name":"Hello"},"dataActor":{"scope":"session-reset","sources":["notes"]}}"#),
        ("app.ts", "export function notes() { return 1; }\n"),
        ("app.contract", "component App:\n  resource count = notes() as shape number\n  view:\n    text `${count}`\n"),
    ] {
        fs::write(actor.path().join(file), text).unwrap();
    }
    let kept = compile_presented_app(actor.path(), None, false).unwrap();
    let (_, report) = requirements(&kept, &config, actor.path(), false);
    let missing = report["missing"].as_array().unwrap();
    assert!(missing.contains(&"data_actor".into()), "{report}");
    config.store = true;
    config.launch.push("Launch.swift".into());
    config.workspace = Some(
        serde_json::from_value(serde_json::json!({
            "panes": ["a","b"], "dividers": ["d"], "rows": "r",
            "documentField": "f", "documentTitle": "t"
        }))
        .unwrap(),
    );
    app.origin_envelope = Some(vec![]);
    assert_eq!(
        requirements(&app, &config, dir, false).1["missing"],
        serde_json::json!(["launch", "origin", "store", "workspace_bindings"])
    );
}

#[test]
fn wakelock_requires_a_standalone_window_in_check_and_build() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = "component App:\n  view:\n    column wakelock=\"screen\":\n      text \"Play\"\n";
    fs::write(app.join("app.contract"), source).unwrap();
    let compiled = crate::build::compile_presented_app(app, None, false).unwrap();
    let plan = &compiled.plan;
    crate::admit_plan(plan, app, false).unwrap();
    let config = crate::build::MacosAppConfig::defaults_for("Wake");
    let (compatible, report) =
        crate::build::compatibility::requirements(&compiled, &config, app, false);
    assert!(!compatible, "{report}");
    assert_eq!(report["missing"], serde_json::json!(["core.wakelock"]));

    let origin = crate::admit_plan(plan, app, true).unwrap_err();
    assert_eq!(origin[0].key.as_deref(), Some("prop.wakelock"));

    fs::write(app.join("app.json"), r#"{"app":{"id":"dev.exact.wake","name":"Wake"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
    let check = crate::admit_plan(plan, app, false).unwrap_err();
    let Err(crate::build::BuildError::Presentation(build)) =
        crate::build::compile_presented_app(app, None, false)
    else {
        panic!("a world has no wake reader");
    };
    assert_eq!(check, build.refusals);
    assert_eq!(check, origin);
}

#[test]
fn only_an_intact_template_with_the_same_native_inputs_is_reusable() {
    use crate::build::compatibility::{mismatch, seal};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let exe = dir.join("host");
    fs::write(&exe, b"host").unwrap();
    let key = json!({"target":"mac", "minimum_os":"14", "plan_format":"a", "provided":["field"],
        "sdk":"1", "swift":"2", "clang":"3", "builder":"b", "inputs":"c", "archive":"d"});
    assert!(mismatch(dir, &exe, &key).is_some());
    seal(dir, &exe, &key).unwrap();
    assert_eq!(mismatch(dir, &exe, &key), None);
    for field in key.as_object().unwrap().keys() {
        let mut changed = key.clone();
        changed[field] = json!("changed");
        assert_eq!(mismatch(dir, &exe, &changed), Some(field.as_str()));
    }
    fs::write(&exe, b"edit").unwrap();
    assert!(mismatch(dir, &exe, &key).is_some());
    fs::write(dir.join(".host-key"), b"legacy").unwrap();
    assert!(mismatch(dir, &exe, &key).is_some());
}

#[test]
fn page_zoom_template_provides_the_command_and_popover_transform() {
    let mut host = dynamic_dev_selection("14.0");
    for enabled in [true, false] {
        assert_eq!(host.capabilities().contains("page_zoom"), enabled);
        let (_, swift) = crate::build::emit_links(&host);
        assert_eq!(
            swift.contains(include_str!("../swift/PageZoom.swift")),
            enabled
        );
        // An app with fields links the view around a popover's content without zoom too.
        assert!(swift.contains(include_str!("../swift/PagePopovers.swift")));
        host.page_zoom = false;
    }
}

#[test]
fn missing_native_features_prevent_reuse() {
    let host = dynamic_dev_selection("14.0");
    assert!(host.video);
    assert!(host.dialog_commands);
    assert!(host.field_selection);
    assert_eq!(host.archive_plan.uikit, Default::default());
    assert!(host.archive_plan.appkit_host);
    assert!(host.capabilities().contains("core.bound_path"));
    assert!(host.capabilities().contains("core.select_control"));
    assert!(host.capabilities().contains("vector_metrics"));
    assert!(host.capabilities().contains("vector_dashes"));
    assert!(host.capabilities().contains("vector_loops"));
    let mut app = host.clone();
    app.dialog_commands = false;
    assert!(app.capabilities().is_subset(&host.capabilities()));
    app.prepare_editor = true;
    app.archive_plan.wakelock = true;
    app.archive_plan.mac_table = true;
    let missing = app
        .capabilities()
        .difference(&host.capabilities())
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        missing,
        ["core.mac_table", "core.wakelock", "prepare_editor"]
    );
    assert!(app.widen(&crate::MacosAppConfig::defaults_for("trial")));
    assert_eq!(app.archive_plan.uikit, Default::default());
    assert!(app.capabilities().contains("core.mac_table"));
    app.reader_navigations.push(1);
    assert!(app.capabilities().contains("reader"));
}

#[test]
fn native_snapshot_tracks_rust_and_manifest_changes_even_at_restored_mtime() {
    use crate::build::compatibility::{prepare_archive, rust_inputs};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("lib.rs");
    let path = "rust-core-dynamic/custom/host.a";
    let archive = root.join(path);
    let record = serde_json::json!({"manifest": {"archive_path": path}});
    fs::write(root.join(".host-key"), record.to_string()).unwrap();
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    let deps = archive.with_extension("d");
    use sha2::Digest;
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let read = || rust_inputs(&deps, root, later).map(|h| h.finalize());
    assert!(read().is_none());
    fs::write(&file, "one").unwrap();
    fs::write(&deps, format!("host.a: {}\n", file.display())).unwrap();
    let stamp = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::open(&file).unwrap().set_modified(stamp).unwrap();
    assert!(rust_inputs(&deps, root, std::time::UNIX_EPOCH).is_none());
    let first = read().unwrap();
    fs::write(root.join("Cargo.toml"), "changed").unwrap();
    let second = read().unwrap();
    assert_ne!(first, second);
    fs::write(&archive, b"old").unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(archive.exists());
    let replacement = root.join("replacement");
    fs::write(&replacement, "two").unwrap();
    fs::File::open(&replacement)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    fs::rename(&replacement, &file).unwrap();
    assert_ne!(read().unwrap(), second);
    // Keep the changed input strictly newer than the archive even on coarse clocks.
    fs::File::open(&archive)
        .unwrap()
        .set_modified(stamp + std::time::Duration::from_secs(1))
        .unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(!archive.exists(), "Cargo can reuse an older replacement");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&archive, b"unknown").unwrap();
    fs::write(root.join(".host-key"), "{}").unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(
        !archive.exists(),
        "a legacy record cannot identify the archive"
    );
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&deps, format!("host.a: {}\n", file.display())).unwrap();
    fs::remove_file(file).unwrap();
    assert!(read().is_none());
    fs::write(&deps, "broken").unwrap();
    assert!(read().is_none());
}

#[test]
fn a_provider_free_app_can_share_compilers_without_a_reusable_host() {
    let packages = crate::build::local::Packages::default();
    assert!(packages.shares_compiler_work());
    assert!(!packages.can_reuse_host());
}

fn widget_app() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("app.json"), r#"{"app":{"name":"Shelf","id":"org.example.shelf"},"host":{"macos":{"minimumOS":"14.0","widgetBundle":"Widgets"}}}"#).unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  view:\n    text \"Shelf\"\n",
    )
    .unwrap();
    let folder = root.join("Widgets");
    let color = folder.join("Assets.xcassets/Cover.colorset");
    fs::create_dir_all(&color).unwrap();
    fs::write(color.join("Contents.json"), r#"{"colors":[{"idiom":"universal","color":{"color-space":"srgb","components":{"red":"1","green":"0","blue":"0","alpha":"1"}}}],"info":{"version":1,"author":"xcode"}}"#).unwrap();
    fs::write(
        folder.join("Bundle.swift"),
        "@main struct BundleEntry { static func main() {} }",
    )
    .unwrap();
    tmp
}

#[test]
fn mac_widgets_require_a_dedicated_development_app() {
    use crate::build::{compatibility::requirements, compile_presented_app, MacosAppConfig};
    let tmp = widget_app();
    let app = compile_presented_app(tmp.path(), None, false).unwrap();
    let config = MacosAppConfig::defaults_for("Shelf");
    let (shared, report) = requirements(&app, &config, tmp.path(), false);
    assert!(!shared, "{report}");
}

#[test]
fn widget_plan_requires_a_separate_profile_for_a_provisioned_group() {
    use exact_toolchain_api::DistributionProfile::{AppStore, Direct};
    let tmp = widget_app();
    let file = tmp.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["categories"] = serde_json::json!(["productivity"]);
    let mut options = crate::MacosBuildOptions {
        release: true,
        signing_identity: Some("A".repeat(64)),
        provisioning_profiles: vec!["Mac.provisionprofile".into()],
        ..Default::default()
    };
    for group in [
        None,
        Some("ABC1234567.notes"),
        Some("group.org.example.notes"),
    ] {
        if let Some(id) = group {
            manifest["host"]["macos"]["appGroups"] = serde_json::json!([id]);
        }
        fs::write(&file, manifest.to_string()).unwrap();
        let mut plan = |profile, count| {
            options
                .provisioning_profiles
                .resize(count, "Widget.provisionprofile".into());
            options.profile = Some(profile);
            let mut blockers = Vec::new();
            crate::build::record_signing_plan(
                &mut serde_json::json!({}),
                tmp.path(),
                &options,
                false,
                &mut blockers,
            )
            .unwrap();
            blockers.join(" ")
        };
        let store = plan(AppStore, 1);
        assert!(
            store.contains("host.macos.widgetBundle")
                && store.contains("profile")
                && !store.contains("--unsigned"),
            "{store}"
        );
        let direct = plan(Direct, 1);
        let pair = plan(Direct, 2);
        assert_eq!(
            pair.is_empty(),
            group.is_some_and(|g| g.starts_with("group.")),
            "{pair}"
        );
        if let Some(id) = group.filter(|id| id.starts_with("group.")) {
            assert!(
                direct.contains("host.macos.widgetBundle") && direct.contains(id),
                "{direct}"
            );
        } else {
            assert!(direct.is_empty(), "{direct}");
        }
    }
}

#[test]
fn widget_plan_refuses_a_host_pack() {
    let tmp = widget_app();
    let error = crate::build::record_signing_plan(
        &mut serde_json::json!({}),
        tmp.path(),
        &Default::default(),
        true,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("host.macos.widgetBundle needs a dedicated build"),
        "{error}"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a release app and signs a disk image"]
fn release_widget_bundle() {
    use std::process::Command;
    let tmp = widget_app();
    let out = tmp.path().join("out");
    let app = crate::build::build_app(
        tmp.path(),
        &crate::MacosBuildOptions {
            release: true,
            out_dir: Some(out.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let path = "Contents/PlugIns/ExactWidgets.appex";
    let widget = app.bundle.join(path);
    assert!(widget.join("Contents/Resources/Assets.car").is_file());
    let listing = Command::new("unzip")
        .arg("-Z1")
        .arg(app.dsym_archive.as_ref().unwrap())
        .output()
        .unwrap();
    assert!(listing.status.success());
    assert!(String::from_utf8(listing.stdout)
        .unwrap()
        .lines()
        .any(|path| path == "ExactWidgets.dSYM/Contents/Resources/DWARF/ExactWidgets"));
    let image = crate::package::package_dmg(&app, &out, Some("-")).unwrap();
    let mount = tmp.path().join("mounted");
    assert!(Command::new("hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(&mount)
        .arg(image.dmg)
        .status()
        .unwrap()
        .success());
    let staged = mount.join(app.bundle.file_name().unwrap());
    let verified = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&staged)
        .status();
    let signature = Command::new("codesign")
        .args(["-dvv", "--entitlements", ":-"])
        .arg(staged.join(path))
        .output();
    assert!(Command::new("hdiutil")
        .arg("detach")
        .arg(mount)
        .status()
        .unwrap()
        .success());
    assert!(verified.unwrap().success());
    let signature = signature.unwrap();
    assert!(String::from_utf8_lossy(&signature.stdout).contains("com.apple.security.app-sandbox"));
    assert!(String::from_utf8_lossy(&signature.stderr).contains("runtime"));
    let list = Command::new("unzip")
        .arg("-Z1")
        .arg(app.dsym_archive.unwrap())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&list.stdout).contains("ExactWidgets.dSYM/"));
}

#[cfg(target_os = "macos")]
#[test]
fn mac_release_checks_credentials_before_loading_the_native_archive() {
    use crate::package::{Notary, ReleaseOptions};
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("app.contract"),
        "component App:\n  view:\n    text \"Shelf\"\n",
    )
    .unwrap();
    let missing = tmp.path().join("missing");
    let options = crate::MacosBuildOptions {
        release: true,
        signing_identity: Some("Test".into()),
        provisioning_profiles: vec![missing.clone()],
        ..Default::default()
    };
    let error = |notary| {
        let release = ReleaseOptions {
            host_pack: Some(&missing),
            notary,
            ..Default::default()
        };
        crate::build::build_artifacts(tmp.path(), &options, &release)
            .unwrap_err()
            .to_string()
    };
    for invalid in [
        Notary::Profile(" ".into()),
        Notary::Key {
            path: " ".into(),
            id: "ID".into(),
            issuer: None,
        },
        Notary::Key {
            path: missing.clone(),
            id: " ".into(),
            issuer: None,
        },
        Notary::Key {
            path: missing.clone(),
            id: "ID".into(),
            issuer: Some("".into()),
        },
    ] {
        let reason = error(Some(invalid));
        assert!(reason.contains("blank"), "{reason}");
    }
    let profile = error(None);
    let key = error(Some(Notary::Key {
        path: missing.clone(),
        id: "private-id".into(),
        issuer: None,
    }));
    assert!(
        profile.contains("profile file") && key.contains("--notary-key"),
        "{profile} / {key}"
    );
}

fn contract_widget_fixture(dir: &std::path::Path) -> serde_json::Value {
    let file = dir.join("app.json");
    let manifest = serde_json::json!({
        "app":{"name":"Shelf","id":"org.example.shelf"},
        "widgets":[{"kind":"reading","families":["systemSmall","accessoryRectangular"],
          "component":"Reading", "props":"Props", "refresh":"values","preview":{"title":"empty"}}]
    });
    fs::write(&file, manifest.to_string()).unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"type Props = { title: string }
type Entry = { date: number, props: Props }
component App:
  state label = "First"
  derive values = [Entry(date=1, props=Props(title=label))]
  view:
    text label
component Reading:
  props:
    title: string
  view:
    text title
"#,
    )
    .unwrap();
    manifest
}

#[cfg(target_os = "macos")]
#[test]
fn mac_profile_pins_the_widget_helper_and_app_to_one_certificate() {
    check_widget_signer("Developer ID Application: José Test (ABC1234567)", true);
    check_widget_signer("Apple Development: José Test (ABC1234567)", false);
}

#[cfg(target_os = "macos")]
fn check_widget_signer(identity: &str, developer_id: bool) {
    use crate::build::{compile_presented_app, widgets};
    use std::{path::Path, process::Command};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    contract_widget_fixture(dir);
    let config = crate::MacosAppConfig::load(dir).unwrap();
    let compiled = compile_presented_app(dir, None, true).unwrap();
    let manifest = contract::Manifest::read(dir).unwrap();
    let id = config.bundle_id.as_str();
    let group = widgets::group(&manifest, &compiled.packages, id).unwrap();
    let groups = [group.as_str()];
    let app = dir.join("Shelf.app");
    let contents = app.join("Contents");
    let profile = dir.join("Shelf.provisionprofile");
    let extension = dir.join("Widgets.provisionprofile");
    let plan = root.path().join("plan.plist");
    fs::write(
        &plan,
        crate::plist::module_entitlements(&Default::default(), id, false, &groups),
    )
    .unwrap();
    let mut driver = Command::new("/usr/bin/python3");
    driver
        .args([
            "-IB",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../cli/tests/build_ios/development.py"
            ),
            "mac",
        ])
        .arg(&profile)
        .arg(&extension)
        .arg(identity);
    let options = crate::MacosBuildOptions {
        release: true,
        signing_identity: Some(identity.into()),
        provisioning_profiles: vec![extension.clone(), profile.clone()],
        ..Default::default()
    };
    let widget = widgets::entitlements(
        &compiled.packages,
        &contents,
        &config,
        &groups,
        Some(&group),
        dir,
        &options,
    )
    .unwrap()
    .unwrap();
    let mut signer =
        super::super::MacSigner::prepare(&options, id, &plan, &contents, Some(&widget), || driver)
            .unwrap();
    let bundle = contents.join("PlugIns/ExactWidgets.appex");
    assert_eq!(
        fs::read(bundle.join("Contents/embedded.provisionprofile")).unwrap(),
        fs::read(&extension).unwrap()
    );
    assert_eq!(
        fs::read(contents.join("embedded.provisionprofile")).unwrap(),
        fs::read(&profile).unwrap()
    );
    let expected = fs::read_to_string(profile.with_extension("sha1")).unwrap();
    let mut release = crate::package::ReleaseOptions::default();
    super::super::signing::resolve_notary(
        &mut signer,
        &options,
        &mut release,
        Ok(Some(crate::package::Notary::Profile("Shelf".into()))),
    )
    .unwrap();
    assert_eq!(release.notary.is_some(), developer_id);
    let helper = contents.join("Helpers/speech");
    let mut calls = Vec::new();
    let mut record = |cmd: &mut Command, _: &str| {
        let args: Vec<_> = cmd.get_args().collect();
        if args[0] == "--force" {
            assert_eq!(args[1], "--sign");
            assert_eq!(args[2], expected.as_str());
            calls.push(Path::new(args.last().unwrap()).to_owned());
        }
        Ok(())
    };
    signer
        .sign(
            &app,
            id,
            Some(&helper),
            Some(&plan),
            Some(&widget),
            &groups,
            &mut record,
        )
        .unwrap();
    assert_eq!(calls, [bundle.clone(), helper, app.clone()]);
    for target in [&bundle, &app] {
        let embedded = target.join("Contents/embedded.provisionprofile");
        let moved = target.join("displaced");
        fs::rename(&embedded, &moved).unwrap();
        let error = signer
            .sign(
                &app,
                id,
                None,
                Some(&plan),
                Some(&widget),
                &groups,
                |_, _| panic!("codesign ran without a profile"),
            )
            .unwrap_err();
        assert!(
            error.to_string().contains("embedded.provisionprofile"),
            "{error}"
        );
        fs::rename(moved, embedded).unwrap();
    }
}

#[test]
fn contract_widget_selects_a_dedicated_mac_session_and_shared_group() {
    use crate::build::{compatibility::requirements, compile_presented_app, record_signing_plan};
    use crate::{MacosAppConfig, MacosBuildOptions};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let file = dir.join("app.json");
    let mut manifest = contract_widget_fixture(dir);
    let app = compile_presented_app(dir, None, false).unwrap();
    let mut config = MacosAppConfig::load(dir).unwrap();
    let (shared, report) = requirements(&app, &config, dir, false);
    assert!(
        !shared
            && report["missing"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "widgets"),
        "{report}"
    );
    let selection = app.select(&mut config, true);
    assert!(config.url_schemes.iter().any(|s| s == "exact3"));
    assert!(selection.archive_plan.uikit.widget_values);
    assert!(!selection.worker_engine && !selection.no_std);
    let options = MacosBuildOptions {
        unsigned: true,
        release: true,
        ..Default::default()
    };
    let mut plan = serde_json::json!({});
    let mut blockers = Vec::new();
    record_signing_plan(&mut plan, dir, &options, false, &mut blockers).unwrap();
    assert!(blockers.is_empty(), "{blockers:?}");
    assert!(plan["entitlements"]
        .as_str()
        .unwrap()
        .contains("group.org.example.shelf.widgets"));
    let error = record_signing_plan(&mut plan, dir, &options, true, &mut blockers).unwrap_err();
    assert!(error.to_string().contains("dedicated build"), "{error}");

    #[cfg(target_os = "macos")]
    {
        let dev = crate::build::build_dev_selection(dir, &dir.join("dev"), None, None, None)
            .err()
            .unwrap();
        let release = MacosBuildOptions {
            release: true,
            ..Default::default()
        };
        record_signing_plan(&mut plan, dir, &release, false, &mut blockers).unwrap();
        assert_eq!(blockers, [dev.to_string()]);
        assert!(dev.to_string().contains("shared App Group"));
        blockers.clear();
    }
    let pair = MacosBuildOptions {
        unsigned: false,
        signing_identity: Some("identity".into()),
        provisioning_profiles: vec!["App".into(), "Widget".into()],
        ..options.clone()
    };
    record_signing_plan(&mut plan, dir, &pair, false, &mut blockers).unwrap();
    assert!(blockers.is_empty(), "{blockers:?}");
    #[cfg(target_os = "macos")]
    {
        let incomplete = MacosBuildOptions {
            signing_identity: Some("A".repeat(64)),
            provisioning_profiles: vec![file.clone()],
            ..pair.clone()
        };
        let result = crate::build::build_with_notary_defaults(
            dir,
            incomplete,
            &mut Default::default(),
            Err("invalid notary defaults"),
        );
        let error = result.err().unwrap();
        assert!(error.to_string().contains("need two profiles"), "{error}");
    }
    manifest["host"] = serde_json::json!({"macos":{"appGroups":["ABC1234567.shared"]}});
    fs::write(&file, manifest.to_string()).unwrap();
    let signed = MacosBuildOptions {
        unsigned: false,
        signing_identity: Some("identity".into()),
        ..options
    };
    record_signing_plan(&mut plan, dir, &signed, false, &mut blockers).unwrap();
    assert!(blockers.is_empty(), "{blockers:?}");
    let xml = plan["entitlements"].as_str().unwrap();
    assert!(
        xml.contains("ABC1234567.org.example.shelf.widgets") && xml.contains("ABC1234567.shared")
    );
    let profile = MacosBuildOptions {
        signing_identity: Some("A".repeat(64)),
        provisioning_profiles: vec!["Mac.provisionprofile".into()],
        ..signed.clone()
    };
    record_signing_plan(&mut plan, dir, &profile, false, &mut blockers).unwrap();
    assert!(blockers.is_empty(), "{blockers:?}");
    manifest["host"]["macos"]["appGroups"] =
        serde_json::json!(["ABC1234567.shared", "group.org.example.shared"]);
    fs::write(&file, manifest.to_string()).unwrap();
    record_signing_plan(&mut plan, dir, &profile, false, &mut blockers).unwrap();
    assert!(blockers.is_empty(), "{blockers:?}");
    manifest["host"]["macos"]["widgetBundle"] = "Widgets".into();
    fs::write(&file, manifest.to_string()).unwrap();
    let error = record_signing_plan(&mut plan, dir, &signed, false, &mut blockers).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("host.macos.widgetBundle names `Widgets`, which holds no Swift file"),
        "{error}"
    );
}

#[test]
fn a_standalone_widget_only_needs_a_second_profile_for_its_own_grants() {
    use crate::{build::record_signing_plan, MacosBuildOptions};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut app = serde_json::json!({
        "app":{"name":"Shelf", "id":"org.example.shelf"},
        "host":{"macos":{"appGroups":["group.org.example.unrelated"]}},
        "widgets":[{"kind":"reading","families":["systemSmall"],"component":"Book",
          "props":"Props","refresh":"reading","preview":{"title":"Book"}}]
    });
    fs::write(
        dir.join("app.contract"),
        r#"type Props = { title: string }
component App
  view
    text "Shelf"
component Book
  props
    title: string
  view
    text title
"#,
    )
    .unwrap();
    let plan = |app: &serde_json::Value, options: &MacosBuildOptions| {
        fs::write(dir.join("app.json"), app.to_string()).unwrap();
        let mut plan = serde_json::json!({});
        let mut blockers = Vec::new();
        record_signing_plan(&mut plan, dir, options, false, &mut blockers).unwrap();
        (plan["entitlements"].as_str().unwrap().to_owned(), blockers)
    };
    let profile = MacosBuildOptions {
        release: true,
        signing_identity: Some("A".repeat(64)),
        provisioning_profiles: vec!["Mac.provisionprofile".into()],
        ..Default::default()
    };
    fs::write(
        dir.join("app.ts"),
        "export function reading(now: number) { return [{date: now, props: {title:'Book'}}] }",
    )
    .unwrap();
    let (xml, blockers) = plan(&app, &profile);
    assert!(blockers.is_empty(), "{blockers:?}");
    assert!(xml.contains("group.org.example.unrelated"));
    assert!(!xml.contains("keychain-access-groups") && !xml.contains("org.example.shelf.widgets"));

    app.as_object_mut().unwrap().remove("host");
    app["widgets"][0]["requiresSecrets"] = true.into();
    fs::write(dir.join("app.ts"), r#"import { read } from "exact:secrets"
import { fetch } from "exact:http"
export const grants = `secret.keep token
net.fetch https://api.example.test`
export async function reading(now: number) {
  const token = await read("token")
  if (!token) return []
  const reply = fetch("https://api.example.test/book", {headers: {Authorization: "Bearer " + token}})
  return [{date: now, props: {title: String(reply.status)}}]
}"#).unwrap();
    #[cfg(target_os = "macos")]
    {
        let (_, release) = plan(
            &app,
            &MacosBuildOptions {
                release: true,
                ..Default::default()
            },
        );
        let dev = crate::build::build_dev_selection(dir, &dir.join("dev"), None, None, None)
            .err()
            .unwrap();
        assert_eq!(release, [dev.to_string()]);
    }
    let (_, blockers) = plan(&app, &profile);
    assert!(
        blockers.iter().any(|b| b.contains("two profiles")),
        "{blockers:?}"
    );
    let (xml, blockers) = plan(
        &app,
        &MacosBuildOptions {
            release: true,
            unsigned: true,
            ..Default::default()
        },
    );
    assert!(blockers.is_empty(), "{blockers:?}");
    assert!(
        xml.contains("keychain-access-groups")
            && xml.contains("$(AppIdentifierPrefix)org.example.shelf")
    );
    assert!(!xml.contains("application-groups") && !xml.contains("network.client"));
}

#[test]
fn standalone_widget_shares_native_sources_and_public_settings() {
    let mut failures = Vec::new();
    for provider in ["store.rs", "app.rs", "api"] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut manifest = serde_json::json!({
            "app":{"name":"Shelf","id":"org.example.shelf"},
            "widgets":[{"kind":"reading","families":["systemSmall"],"component":"Book",
                "props":"Props","refresh":"reading","preview":{"title":"Book"}}]
        });
        let mut source = String::new();
        let mut call = "currentBook() as shape Props else empty()";
        let mut title = "'Book'";
        match provider {
            "store.rs" => {
                manifest["host"] =
                    serde_json::json!({"macos":{"store":true,"storeSources":["currentBook"]}});
                fs::write(dir.join(provider), "").unwrap();
            }
            "app.rs" => fs::write(
                dir.join(provider),
                "exact_app::export!(Shelf: currentBook);",
            )
            .unwrap(),
            _ => {
                manifest["env"] = serde_json::json!(["SHELF_API_BASE", "SHELF_TITLE"]);
                fs::write(
                    dir.join(".env"),
                    "SHELF_API_BASE=https://books.example\nSHELF_TITLE=Books",
                )
                .unwrap();
                source.push_str(
                    r#"app App uses [http("https://books.example")]
api shelf:
  url "{env:SHELF_API_BASE}"
  source title() -> string:
    get "/title"
"#,
                );
                call = "shelf.title()";
                title =
                    "(import.meta.env.SHELF_TITLE ?? '') + (import.meta.env.SHELF_API_BASE ?? '')";
            }
        }
        source.push_str(&format!(
            r#"type Props = {{ title: string }}
component App:
  resource book = {call}
  view:
    text "Shelf"
component Book:
  props:
    title: string
  view:
    text title
"#
        ));
        fs::write(dir.join("app.contract"), source).unwrap();
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
        fs::write(dir.join("app.ts"), format!("export function reading(now: number) {{ return [{{date: now, props: {{title: {title}}}}}] }}")).unwrap();
        let (plan, map, _, _) = crate::build::compile_mapped_app(None, dir, None).unwrap();
        if let Err(errors) = crate::admit::check_macos_plan(&plan, dir, Some(&map), false, true) {
            failures.push(format!("{provider}: {}", errors[0].message));
        }
        if provider == "store.rs" {
            let config = crate::MacosAppConfig::load(dir).unwrap();
            let selected = crate::select::select_for_plan(&plan, &config, true);
            if selected.archive_plan.ibex_carrier {
                failures.push("Only the widget should load bytecode".into());
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_compiled_stream_or_refresh_needs_direct_access_to_the_list_session() {
    use super::super::{compile_presented_app, select_session, MacosAppConfig};

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let manifest = serde_json::json!({"app":{"name":"Room","id":"dev.exact.room"}});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"component Room:
  resource status = statusText() as shape string
  view:
    list virtualized=true height=100:
      for i in range(8) key=i:
        text `Row ${i} ${status}`
"#,
    )
    .unwrap();
    for (body, worker) in [
        ("fn example() {}", true),
        (
            "fn example() { exact_app::refresh(\"statusText\"); }",
            false,
        ),
        (
            "fn example() { let _: Option<exact_app::Stream<String>> = None; }",
            false,
        ),
        (
            "impl Room { fn status_text(&self) {} fn unused(&self, out: exact_app::Stream<String>) {} }",
            true,
        ),
        (
            "impl Room { fn status_text(&self, out: exact_app::Stream<String>) {} }",
            false,
        ),
    ] {
        let src = format!("exact_app::export!(Room: statusText);\n{body}");
        fs::write(dir.join("app.rs"), src).unwrap();
        let app = compile_presented_app(dir, None, true).unwrap();
        let mut config = MacosAppConfig::load(dir).unwrap();
        let plan = select_session(&app, &mut config, true, dir, &manifest).unwrap();
        assert_eq!(plan.worker_engine, worker, "{body}");
    }
}

#[test]
fn native_measurement_selects_the_direct_mac_session() {
    use crate::build::{compile_presented_app, core_archive_recipe, MacosAppConfig};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let provider = root.join("modules/apple");
    fs::create_dir_all(&provider).unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.wrap","name":"Wrap"},"modules":["wrap-field"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        r#"component App:
  view:
    column:
      wrap-field width=130
      list virtualized=true height=240 estimated-item-height=48:
        for i in range(80) key=i:
          row height=48:
            text i
"#,
    )
    .unwrap();
    for (source, measure) in [
        (
            "Field.factory(measureAtWidth: fit) { _, events in Field(events) }",
            true,
        ),
        (
            "func measureAtWidth(_ width: CGFloat) -> CGFloat { width }",
            false,
        ),
        ("", false),
    ] {
        fs::write(provider.join("Field.swift"), source).unwrap();
        let app = compile_presented_app(root, None, true).unwrap();
        let mut config = MacosAppConfig::load(root).unwrap();
        config.worker_engine = true;
        let selected = app.select(&mut config, true);
        let plan = &selected.archive_plan;
        assert_eq!(plan.native_measure, measure, "{source}");
        assert_eq!(selected.worker_engine, !measure, "{source}");
        if measure {
            let (_, swift) = crate::build::emit_links(&selected);
            assert!(swift.contains("let macWindowOpensAtCreation = false"));
            assert!(
                swift.contains("let updateNativeDestination = exact_session_native_destination")
            );
        }
        let args = core_archive_recipe("out", plan, Some("links.rs")).unwrap();
        assert_eq!(args.join(" ").contains("exact_native_measure"), measure);
    }
}

#[test]
fn a_collection_without_bytecode_skips_imported_streams() {
    use crate::{
        build::compile_presented_app, calls::compile_mapped, select::Session, MacosAppConfig,
    };
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir_all(app.join("modules/meter/macos")).unwrap();
    for (name, text) in [
        ("app.json", r#"{"app":{"id":"org.example.words","name":"Words"},"packages":["local/meter"]}"#),
        ("modules/meter/module.contract", "module:\n  stream readings: string lossless(2)\n"),
        ("modules/meter/macos/Meter.swift", "final class MeterModule: ExactModule {}\n"),
        ("app.ts", "import { readings } from 'local/meter';\nasync function* read() { for await (const value of readings()) yield value; }\n"),
        ("app.contract", r#"type Word = { id: string }
collection words: Word key id origin:
  order (id)
component App:
  view:
    list virtualized=true height=96 estimated-item-height=48:
      for word in words:
        row height=48:
          text word.id
"#),
    ] {
        fs::write(app.join(name), text).unwrap();
    }
    let mut compiled = compile_presented_app(app, None, true).unwrap();
    let mut config = MacosAppConfig::load(app).unwrap();
    assert!(compiled.map.imports_module_stream());
    let provider = |session| {
        compile_mapped(
            &compiled.plan,
            app,
            Some(&compiled.map),
            &config,
            session,
            true,
            None,
        )
    };
    assert!(provider(Session::Origin).unwrap().ibc.is_none());
    assert!(provider(Session::Account)
        .err()
        .unwrap()
        .message
        .contains("Contract resource"));
    let mut selected = compiled.select(&mut config, true);
    compiled
        .packages
        .select_mac_streams(&mut selected.archive_plan);
    assert!(selected.origin && !selected.archive_plan.ibex_carrier);
    assert!(!selected.archive_plan.script_streams);
}
