use super::*;
use serde_json::json;

pub(super) fn plist(identifier: &str, high_refresh: bool, multiple_scenes: bool) -> String {
    let opts = publication::plist_options(
        identifier,
        "Hello",
        high_refresh,
        multiple_scenes,
        Vec::new(),
        &contract::Manifest::default(),
    )
    .unwrap();
    exact_apple_stamp::plist::render_info_plist(&opts)
}

#[test]
fn host_floor_comes_from_minos_not_the_sdk() {
    use dev_host::linked_minimum;
    for version in ["16.0", "17.0", "18.2.1"] {
        let build = format!("  cmd LC_BUILD_VERSION\n    minos {version}\n      sdk 27.3");
        assert_eq!(linked_minimum(&build).unwrap(), version);
    }
    for invalid in ["sdk 27.3", "minos unknown", "minos 16.0\nminos 17.0"] {
        assert!(linked_minimum(invalid).is_err());
    }
}

#[test]
fn seeded_dtxcode_keeps_the_patch_version() {
    use dev_host::xcode_number;
    for (version, number) in [("26.4.1", "2641"), ("27.2", "2720"), ("9.4.1", "0941")] {
        assert_eq!(xcode_number(version), number);
    }
}

#[test]
fn only_hosts_a_person_runs_link_live_transport() {
    use prebuilt::Recipe;
    use ResidentKind::*;
    let template = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let notes = contract::compile_path(&root().join("apps/notes/app.contract")).unwrap();
    assert!(transport::should_link(true, false, &notes));
    assert!(!transport::should_link(false, false, &notes));
    let pack = Recipe::LIVE;
    assert_ne!(pack.cache_recipe(), Recipe::new(Core).cache_recipe());
    assert!(pack.cache_recipe().contains(pack.rust_features().unwrap()));
    assert!(!transport::should_link(true, false, &template));
    for (recipe, live) in [
        (pack, true),
        (Recipe::new(Core), false),
        (Recipe::new(Calls), false),
        (Recipe::new(Canvas), false),
        (Recipe::new(CanvasCalls), false),
    ] {
        assert_eq!(transport::should_link(recipe.live, true, &template), live);
        let rust = recipe.rust_flags(true, None);
        assert_eq!(rust.contains("exact_app_http"), live);
        assert_eq!(rust.contains("exact_root_settings"), live);
        let flags: Vec<_> = recipe.swift_defines().collect();
        assert_eq!(flags.windows(2).any(|w| w == ["-D", "TRANSPORT"]), live);
    }
    let mut links = String::new();
    swift_hooks::SwiftHooks {
        resident: true,
        ..Default::default()
    }
    .emit(&mut links);
    assert!(links.contains("if argument(\"--host-socket\") != nil { return false }"));
}

#[test]
fn manifest_launch_link_defaults_and_refuses_wrong_values() {
    for (manifest, expected) in [
        (json!({}), true),
        (json!({"apple": {}}), true),
        (json!({"apple": {"launchLink": true}}), true),
        (json!({"apple": {"launchLink": false}}), false),
    ] {
        assert_eq!(launch_link(&manifest).unwrap(), expected);
    }
    for value in [json!(null), json!("false"), json!(0), json!([]), json!({})] {
        let error = launch_link(&json!({"apple": {"launchLink": value}}))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("apple.launchLink must be true or false; use false to opt out"),
            "{error}"
        );
    }
    for value in [json!(null), json!(false), json!("off"), json!([])] {
        assert!(launch_link(&json!({"apple": value}))
            .unwrap_err()
            .to_string()
            .contains("apple must be an object"));
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../app.schema.json")).unwrap();
    assert_eq!(
        schema["properties"]["apple"]["properties"]["launchLink"]["type"],
        "boolean"
    );
    assert_eq!(
        schema["properties"]["apple"]["properties"]["launchLink"]["default"],
        true
    );
}

#[test]
fn wrong_manifest_value_refuses_before_compilation() {
    let directory = root().join(format!("target/launch-link/invalid-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("app.json"), json!({"app": {"id": "org.exact.invalid", "name": "Invalid"}, "apple": {"launchLink": "false"}}).to_string()).unwrap();
    let error = build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "hello",
        &directory.join("missing.contract"),
    )
    .unwrap_err();
    fs::remove_dir_all(directory).unwrap();
    let message = error.to_string();
    assert!(
        message.contains("/apple/launchLink")
            && message.contains("Write a value of type \"boolean\"."),
        "{error}"
    );
}

fn prepare_simulator(source: &Path) -> Failure {
    build_preparing(Options::release(true), source, |_| {
        Err("reached prebuild".into())
    })
    .unwrap_err()
}

fn assert_missing_extension(source: &Path, key: &str, extension: &str) {
    let refusal = prepare_simulator(source);
    assert_eq!(refusal.class(), exact_diag::Class::Finding, "{refusal}");
    let message = refusal.to_string();
    assert!(message.contains(extension), "{message}");
    assert!(
        message.contains(&format!("Remove `{key}` from app.json")),
        "{message}"
    );
    let core = build_app_core_from(Options::release(true), "sample", source).unwrap_err();
    assert_eq!(core.class(), exact_diag::Class::Finding, "{core}");
    assert_eq!(core.to_string(), message);
}

#[test]
fn a_widget_that_the_extension_cannot_draw_stops_the_build_before_prebuild() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    let write_view = |view: &str| {
        let app = format!(
            r#"component App:
  view:
    text "Ready"

type SummaryProps = {{ note: string }}
component Summary:
  props:
    note: string
  view:
    column:
      {view}
"#
        );
        fs::write(&source, app).unwrap();
    };
    write_view("text note");
    let write_widgets = |widgets: serde_json::Value| {
        let app =
            json!({"app": {"id": "org.example.sample", "name": "Sample"}, "widgets": widgets});
        fs::write(dir.path().join("app.json"), app.to_string()).unwrap();
    };
    write_widgets(json!([]));
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");

    let mut widget = json!({
        "kind": "sample", "families": ["systemSmall"], "component": "Summary",
        "props": "SummaryProps", "refresh": "refreshSummary", "preview": {"note": "Sample"}
    });
    write_widgets(json!([widget]));
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");
    for (view, place, said) in [
        (
            r#"video "clip.mp4""#,
            ":11:7",
            "`video` has no snapshot drawing",
        ),
        (
            "text note opacity=0.5",
            ":11:17",
            "the iPhone widget does not draw it",
        ),
    ] {
        write_view(view);
        let refusal = prepare_simulator(&source);
        assert_eq!(refusal.class(), exact_diag::Class::Finding, "{refusal}");
        let message = refusal.to_string();
        assert!(
            message.contains(place) && message.contains(said),
            "{message}"
        );
    }
    write_view("text note");

    widget.as_object_mut().unwrap().remove("refresh");
    write_widgets(json!([widget]));
    let invalid = build_app_core_from(Options::release(true), "sample", &source).unwrap_err();
    assert_eq!(invalid.class(), exact_diag::Class::Finding, "{invalid}");
    assert!(
        invalid.to_string().contains("/widgets/0/refresh"),
        "{invalid}"
    );
}

#[test]
fn seeded_ios_share_target_requires_routable_fields() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        r#"routes nav:
  home "/" Home
  share "/share" Share
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Ready"
component Share:
  view:
    column:
      text searchParam(top(nav), "draft")
      text searchParam(top(nav), "link")
      text searchParam(top(nav), "name")
"#,
    )
    .unwrap();
    let path = dir.path().join("app.json");
    let mut app =
        json!({"app": {"id": "com.example.sample", "name": "Sample"}, "host": {"ios": {}}});
    fs::write(&path, app.to_string()).unwrap();
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");

    app["share_target"] = json!({
        "action": "/share", "method": "POST", "enctype": "multipart/form-data",
        "params": {"text": "text"}
    });
    fs::write(&path, app.to_string()).unwrap();
    assert_missing_extension(&source, "share_target", "share extension");

    app["share_target"] = json!({"action": "/share"});
    for params in [
        json!({"url": "link"}),
        json!({"title": "name"}),
        json!({"url": "link", "title": "name"}),
        json!({"url": "link", "text": "draft"}),
        json!({"title": "name", "text": "draft"}),
        json!({"url": "link", "title": "name", "text": "draft"}),
        json!({"text": "draft"}),
    ] {
        app["share_target"]["params"] = params.clone();
        fs::write(&path, app.to_string()).unwrap();
        let prepared = prepare_simulator(&source).to_string();
        assert_eq!(prepared, "reached prebuild", "{params}");
    }
    let mut handled = app.clone();
    handled["share_target"]["handle"] = json!("validate");
    fs::write(&path, handled.to_string()).unwrap();
    assert_missing_extension(&source, "share_target.handle", "share.ts");
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let module = dir.path().join("share.ts");
        let valid = r#"export function validate({draft}: {draft: string}) {
          return {outcome: "refused", message: draft} as const
        }"#;
        for edit in [
            valid.replace("validate", "other"),
            valid.replace("draft", "text"),
            valid.replace("refused", "invalid"),
            valid.replace("message: draft", "message: 4"),
            format!(
                r#"import {{fetch}} from "exact:http"; {}"#,
                valid.replace("message: draft", "message: fetch(draft)")
            ),
        ] {
            fs::write(&module, edit).unwrap();
            assert_missing_extension(&source, "share_target.handle", "share.ts");
        }
        let post = r#"export function validate({draft}: {draft: string}) {
          const headers = [{name: "authorization", value: "Bearer {secret:session}"}];
          return {outcome: "send", request: {url: "https://a.example", headers, body: draft}} as const
        }"#;
        let grants = |lines: &str| format!("export const grants = `{lines}`;\n{post}");
        fs::write(
            &module,
            grants("net.fetch https://a.example\nsecret.keep session"),
        )
        .unwrap();
        assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");
        for (lines, hint) in [
            ("", "send"),
            ("net.fetch https://*.a.example", "one HTTPS origin"),
            ("net.fetch https:", "one HTTPS origin"),
            ("net.fetch http://a.example", "one HTTPS origin"),
            ("secret.keep session", "add `net.fetch`"),
            (
                "net.fetch https://a.example\nsecret.keep session user-presence",
                "a name alone",
            ),
            (
                "net.fetch https://a.example\nstorage.kv drafts",
                "one HTTPS origin",
            ),
        ] {
            fs::write(&module, grants(lines)).unwrap();
            assert_missing_extension(&source, "share_target.handle", hint);
        }
        fs::write(&module, format!("{valid}\nexport const extra = 1")).unwrap();
        assert_missing_extension(
            &source,
            "share_target.handle",
            "share.ts exports undeclared",
        );
        fs::write(
            dir.path().join("parser.ts"),
            "export const label = import.meta.env.SCORE_LABEL;",
        )
        .unwrap();
        fs::write(
            module,
            format!(
                "import {{label}} from './parser'; {}",
                valid.replace("message: draft", "message: label ?? draft")
            ),
        )
        .unwrap();
        assert_missing_extension(&source, "share_target.handle", "Declare SCORE_LABEL");
        handled["env"] = json!(["SCORE_LABEL"]);
        fs::write(&path, handled.to_string()).unwrap();
        assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");
        handled["env"] = json!(["SCORE_LABEL", "UNUSED"]);
        fs::write(&path, handled.to_string()).unwrap();
        assert_missing_extension(&source, "share_target.handle", "Remove unused UNUSED");
        // The phone has no app sources, so only the share handler compiles.
        fs::write(dir.path().join("app.ts"), "export {}").unwrap();
        assert_missing_extension(&source, "share_target.handle", "Remove unused UNUSED");
        handled["share_target"]["params"]["url"] = json!("link");
        fs::write(&path, handled.to_string()).unwrap();
        assert_missing_extension(&source, "share_target.handle", "only params.text");
    }
    app["worlds"] = json!({"world": "exact-game-plant-life"});
    fs::write(&path, app.to_string()).unwrap();
    assert_missing_extension(&source, "share_target", "worlds");
    app.as_object_mut().unwrap().remove("worlds");
    for params in [
        json!({"text": "unknown"}),
        json!({"text": "draft", "url": "unknown"}),
        json!({"text": "draft", "url": "draft"}),
        json!({"text": "draft", "files": [{"name": "files", "accept": ["image/*"]}]}),
        json!({}),
    ] {
        app["share_target"]["params"] = params;
        fs::write(&path, app.to_string()).unwrap();
        assert_missing_extension(&source, "share_target", "share extension");
    }

    app["share_target"]
        .as_object_mut()
        .unwrap()
        .remove("params");
    fs::write(path, app.to_string()).unwrap();
    let invalid = build_app_core_from(Options::release(true), "sample", &source).unwrap_err();
    assert_eq!(invalid.class(), exact_diag::Class::Finding, "{invalid}");
    assert!(
        invalid.to_string().contains("/share_target/params"),
        "{invalid}"
    );
}

#[test]
fn an_app_with_collections_and_a_sign_in_can_take_shares() {
    let club = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/simulator/share/club");
    let compiled = contract::compile_path_ported(&club.join("app.contract")).unwrap();
    let contract::PortCompiled::Collection(compiled) = compiled else {
        panic!("expected collections")
    };
    let plan = compiled.plan.plan();
    let check = |app: &Path| crate::admit::check_ios_product(plan, app, true, true, true, false);
    check(&club).unwrap();
    let app = tempfile::tempdir().unwrap();
    let manifest = fs::read_to_string(club.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    // A claim belongs to a view, and a sign-in replaces the view.
    let (file, mut claimed) = (app.path().join("app.json"), manifest.clone());
    let target = claimed["share_target"].as_object_mut().unwrap();
    target.remove("handle");
    target.insert("claim".into(), json!("acknowledged"));
    fs::write(&file, claimed.to_string()).unwrap();
    let errors = check(app.path()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.key.as_deref() == Some("share_target.claim")
                && e.message.contains("account collection")),
        "{errors:?}"
    );
    manifest["worlds"] = json!({"world": "exact-game-plant-life"});
    fs::write(&file, manifest.to_string()).unwrap();
    let errors = check(app.path()).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.key.as_deref() == Some("share_target")));
}

#[test]
fn a_collection_outside_an_account_takes_no_shares() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        r#"routes nav:
  home "/"
type Score = {
  id: string,
}
collection scores: Score key id origin:
  order (id)
component App:
  view:
    column:
      text searchParam(top(nav), "text")
      list virtualized=true height=384 estimated-item-height=48:
        for score in scores:
          row height=48:
            text score.id
"#,
    )
    .unwrap();
    let manifest = json!({
        "app": {"id": "com.example.scores", "name": "Scores"},
        "share_target": {"action": "/", "params": {"text": "text"}},
    });
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported(&source).unwrap()
    else {
        panic!("expected collections")
    };
    let (plan, _) = origin::admit_ios_collection(&source, compiled).unwrap();
    let checked =
        crate::admit::check_ios_product(&plan, app.path(), true, false, true, false).unwrap_err();
    let built = prepare_simulator(&source);
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert_eq!(checked[0].message, built.to_string());
    assert!(
        built.to_string().contains("collections outside an account"),
        "{built}"
    );
}

#[test]
fn only_a_handler_that_takes_the_token_of_auth_reads_the_login() {
    let manifest = contract::Manifest {
        json: json!({"auth": {"secret": "auth.access_token"},
            "share_target": {"action": "/share", "handle": "submit", "params": {"text": "text"}}}),
        ..Default::default()
    };
    let session = |secrets: &[&str], account: bool| {
        let code = share_target::ShareCode {
            bytecode: vec![],
            origins: vec!["https://a.example:443".into()],
            secrets: secrets.iter().map(|name| name.to_string()).collect(),
        };
        let mut info = json!({});
        share_target::handled(
            &mut info,
            &manifest,
            "com.example.club",
            &code,
            account.then_some("provider"),
        );
        let mut registry = if account {
            "AccountOriginStartup.self".to_owned()
        } else {
            String::new()
        };
        let mut sources = Vec::new();
        share_target::link(
            &manifest.json,
            "com.example.club",
            Some(&code),
            &mut registry,
            &mut sources,
        );
        assert_eq!(
            sources
                .iter()
                .any(|path| path.ends_with("RefreshTime.swift")),
            info.get("ExactShareSession").is_some()
        );
        assert_eq!(
            info.get("ExactShareAccount").is_some(),
            info.get("ExactShareSession").is_some()
        );
        assert_eq!(info.get("ExactShareSecrets").is_some(), !secrets.is_empty());
        info.get("ExactShareSession").cloned()
    };
    let slot = share_target::session_slot("auth.access_token");
    for secrets in [&["auth.access_token"][..], &["other", "auth.access_token"]] {
        let login = json!(["auth.access_token", slot]);
        assert_eq!(session(secrets, true), Some(login));
        assert_eq!(session(secrets, false), None, "`auth` without an account");
    }
    assert_eq!(session(&["other"], true), None);
    assert_eq!(session(&[], true), None);
}

/// An account app without a share target compiles none of the sources of one.
#[test]
fn only_an_account_app_with_a_share_target_takes_the_scene_that_opens_shares() {
    let scene = "func appSceneDelegate() -> AnyClass { AccountOriginStartup.self }\n";
    for (manifest, start, scene_after, compiled) in [
        (json!({}), scene, "AccountOriginStartup.self", false),
        (
            json!({"share_target": {"action": "/", "params": {"text": "t"}}}),
            scene,
            "AccountShare.self",
            true,
        ),
        (
            json!({"share_target": {"action": "/", "params": {"text": "t"}}}),
            "SceneDelegate.self",
            "SceneDelegate.self",
            false,
        ),
    ] {
        let (mut registry, mut sources) = (start.to_owned(), Vec::new());
        share_target::link(
            &manifest,
            "com.example.club",
            None,
            &mut registry,
            &mut sources,
        );
        assert!(registry.contains(scene_after), "{registry}");
        let found = sources
            .iter()
            .any(|path| path.ends_with("AccountShare.swift"));
        assert_eq!(found, compiled, "{sources:?}");
        let names = "let shareNames = [\"\", \"\", \"t\"]\n";
        assert_eq!(registry.contains(names), compiled, "{registry}");
    }
}

/// The name under which auth/oauth/tests/session.rs finds the access token.
#[test]
fn the_share_extension_reads_the_slot_of_the_sign_in() {
    assert_eq!(
        share_target::session_slot("auth.access_token") + "0",
        "auth.slot.1ab196fdd4d9b433.0"
    );
}

#[test]
fn only_device_extensions_require_arm64() {
    let opts = exact_apple_stamp::plist::PlistOptions::minimal("org.example.shelf", "Shelf");
    let device = widgets::extension_info(&opts, false);
    let simulator = widgets::extension_info(&opts, true);
    assert_eq!(device["UIRequiredDeviceCapabilities"], json!(["arm64"]));
    assert!(simulator.get("UIRequiredDeviceCapabilities").is_none());
}

#[test]
fn a_staged_device_product_records_its_own_frameworks() {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};

    let temp = tempfile::tempdir().unwrap();
    let out = temp.path();
    let bundle = out.join("stage/Sample.app");
    fs::create_dir_all(bundle.join("Frameworks/Meter.framework")).unwrap();
    for file in ["stage/Sample.app/Sample", "link.map"] {
        fs::write(out.join(file), "sample").unwrap();
    }
    // The bundle of the last build is still published.
    fs::create_dir_all(out.join("Sample.app/Frameworks/Old.framework")).unwrap();
    let manifest = contract::Manifest::default();
    let id = "org.example.meter";
    let app = Entitlements::new(&manifest, id, SdkTarget::Device, true, false, false);
    publication::record_product(
        out,
        bundle.clone(),
        bundle.join("Sample"),
        id.into(),
        Some((app, &manifest, false)),
        &Default::default(),
    )
    .unwrap();
    let receipt = fs::read(out.join("stage/product.json")).unwrap();
    let receipt: serde_json::Value = serde_json::from_slice(&receipt).unwrap();
    assert_eq!(
        receipt["signing_inputs"]["nested_code"],
        json!(["Frameworks/Meter.framework"])
    );
}

#[test]
fn unsigned_product_separates_app_and_extension_grants() {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};

    let temp = tempfile::tempdir().unwrap();
    let out = temp.path();
    let bundle = out.join("Sample.app");
    let executable = bundle.join("Sample");
    let extension = "PlugIns/ExactShare.appex";
    fs::create_dir_all(bundle.join(extension)).unwrap();
    fs::create_dir_all(bundle.join(widgets::EXTENSION)).unwrap();
    fs::create_dir_all(bundle.join("Watch/Sample.app")).unwrap();
    for file in [
        &executable,
        &bundle.join("Info.plist"),
        &out.join("link.map"),
    ] {
        fs::write(file, "sample").unwrap();
    }
    let id = "org.example.receiver";
    let mut manifest = contract::Manifest::default();
    manifest.json = json!({"share_target":{"action":"/","params":{"text":"body"}},
        "watch":{"source":"watch.contract","component":"Workout","bundleIdSuffix":"watch"},
        "host":{"ios":{"keychainGroups":["org.example.signin"],"appGroups":["group.org.example.shared"]}}});
    let mut app = Entitlements::new(&manifest, id, SdkTarget::Device, true, true, true);
    app.enable_push(true);
    app.enable_apple_sign_in();
    app.associated_domains.push("applinks:example.org".into());
    let mut opts =
        publication::plist_options(id, "Sample", false, false, vec![], &manifest).unwrap();
    opts.languages = vec!["en".into(), "ja".into()];
    let info = |params| share_target::info(&json!({"params": params}), &opts, &app, false);
    let rule = |info: &serde_json::Value| {
        info["NSExtension"]["NSExtensionAttributes"]["NSExtensionActivationRule"].clone()
    };
    let link = "NSExtensionActivationSupportsWebURLWithMaxCount";
    let page = "NSExtensionActivationSupportsWebPageWithMaxCount";
    let text = "NSExtensionActivationSupportsText";
    for (params, parts, activation) in [
        (
            json!({"url": "u"}),
            json!(["url"]),
            json!({link: 1, page: 1}),
        ),
        (
            json!({"title": "t"}),
            json!(["title"]),
            json!({link: 1, page: 1}),
        ),
        (
            json!({"text": "b", "title": "t"}),
            json!(["title", "text"]),
            json!({link: 1, page: 1, text: true}),
        ),
        (
            json!({"text": "b", "url": "u"}),
            json!(["url", "text"]),
            json!({link: 1, page: 1, text: true}),
        ),
    ] {
        let info = info(params);
        assert_eq!(info["ExactShareParts"], parts);
        assert_eq!(rule(&info), activation);
        let script =
            &info["NSExtension"]["NSExtensionAttributes"]["NSExtensionJavaScriptPreprocessingFile"];
        assert_eq!(script, "Page");
    }
    let link = |params, claim: bool| {
        let mut manifest = json!({"share_target": {"action": "/inbox", "params": params}});
        if claim {
            manifest["share_target"]["claim"] = json!("acknowledged");
        }
        let (mut registry, mut sources) = (String::new(), Vec::new());
        share_target::link(&manifest, id, None, &mut registry, &mut sources);
        let names: Vec<_> = (sources.iter().map(|path| path.file_stem().unwrap()))
            .map(|name| name.to_str().unwrap().to_owned())
            .collect();
        (registry, names)
    };
    let group = "let shareGroup = \"group.org.example.receiver.share\"\n";
    let (registry, names) = link(json!({"text": "body"}), false);
    assert_eq!(names, ["Inbox", "Receive"]);
    assert_eq!(
        registry,
        format!("{group}let sharePrefix = \"/inbox?body=\"\n")
    );
    let (registry, names) = link(json!({"text": "b", "url": "u"}), false);
    assert_eq!(names, ["Inbox", "Receive", "Query"]);
    assert_eq!(
        registry,
        format!("let shareNames = [\"u\", \"\", \"b\"]\n{group}let sharePrefix = \"/inbox\"\n")
    );
    let (_, names) = link(json!({"url": "u"}), true);
    assert_eq!(names, ["Inbox", "Receive", "Claim", "Query"]);
    let info = info(json!({"text": "body"}));
    assert!(info.get("ExactShareParts").is_none());
    assert_eq!(rule(&info), json!({text: true}));
    assert_eq!(info["CFBundleIdentifier"], "org.example.receiver.share");
    assert_eq!(info["UIRequiredDeviceCapabilities"], json!(["arm64"]));
    assert_eq!(info["CFBundleDevelopmentRegion"], "en");
    assert_eq!(info["CFBundleLocalizations"], json!(["en", "ja"]));
    assert_eq!(info["ExactShareGroup"], "group.org.example.receiver.share");
    assert_eq!(
        info["NSExtension"]["NSExtensionPointIdentifier"],
        "com.apple.share-services"
    );
    let product = publication::record_product(
        out,
        bundle,
        executable,
        id.into(),
        Some((app.clone(), &manifest, false)),
        &Default::default(),
    )
    .unwrap();
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("product.json")).unwrap()).unwrap();
    let signing = &receipt["signing_inputs"];
    let mut expected = Entitlements::new(
        &Default::default(),
        "org.example.receiver.share",
        SdkTarget::Device,
        true,
        false,
        false,
    );
    let plain = expected.clone();
    let shared = "group.org.example.shared".to_owned();
    expected.application_groups = vec!["group.org.example.receiver.share".into(), shared.clone()];
    let groups = |suffix: &str| {
        [&format!("{id}.{suffix}"), "org.example.signin"]
            .map(|group| format!("$(AppIdentifierPrefix){group}"))
            .to_vec()
    };
    expected.keychain_access_groups = groups("share");
    assert_eq!(signing["entitlements"], json!(app));
    let widget = app.widget_extension(&manifest);
    assert_eq!(
        widget.application_identifier,
        format!("{}.widgets", app.application_identifier)
    );
    assert_eq!(widget.application_groups, [shared]);
    assert_eq!(widget.keychain_access_groups, groups("widgets"));
    let watch = app.watch_app(&manifest);
    assert_eq!(
        watch.application_identifier,
        format!("$(AppIdentifierPrefix){id}.watch")
    );
    assert!(watch.keychain_access_groups.is_empty() && watch.application_groups.is_empty());
    assert_eq!(
        signing["extensions"],
        json!({extension:expected, (widgets::EXTENSION):widget, "Watch/Sample.app":watch})
    );
    let artifacts = publication::outcome(&product).unwrap().artifacts;
    for (file, grants) in [
        ("entitlements.plist", app),
        ("share-entitlements.plist", expected),
        ("widgets-entitlements.plist", widget),
        ("watch-entitlements.plist", watch),
    ] {
        assert_eq!(
            fs::read_to_string(out.join(file)).unwrap(),
            grants.plist(false)
        );
        assert!(
            artifacts.iter().any(|a| Path::new(&a.path).ends_with(file)),
            "{file}"
        );
    }
    let app = Entitlements::new(&manifest, id, SdkTarget::Device, true, true, true);
    // A share.ts with a secret reads the app's own group. The widgets do not.
    let own = app.application_identifier.clone();
    let signed =
        publication::signing_inputs(&product.bundle, &app, &manifest, true, &Default::default())
            .unwrap();
    assert!(signed[Path::new(extension)]
        .keychain_access_groups
        .contains(&own));
    assert!(!signed[Path::new(widgets::EXTENSION)]
        .keychain_access_groups
        .contains(&own));
    let file = fs::read_to_string(out.join("share-entitlements.plist")).unwrap();
    assert!(file.contains(&format!("<string>{own}</string>")), "{file}");
    publication::prepare_bundle(&product.bundle).unwrap();
    assert!(!product.bundle.join(extension).exists());
    assert!(publication::signing_inputs(
        &product.bundle,
        &plain,
        &manifest,
        false,
        &Default::default()
    )
    .unwrap()
    .is_empty());
    assert!(!out.join("share-entitlements.plist").exists());
    assert!(!out.join("widgets-entitlements.plist").exists());
    assert!(!out.join("watch-entitlements.plist").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn simulator_extensions_link_the_declared_keychain_groups() {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};

    let temp = tempfile::tempdir().unwrap();
    let out = temp.path();
    let bundle = out.join("Sample.app");
    let id = "org.example.receiver";
    let mut manifest = contract::Manifest::default();
    manifest.json = json!({"share_target":{"action":"/","params":{"text":"body"}},
        "host":{"ios":{"keychainGroups":["org.example.signin"]}}});
    let app = Entitlements::new(&manifest, id, SdkTarget::Simulator, true, false, false);
    let opts = publication::plist_options(id, "Sample", false, false, vec![], &manifest).unwrap();
    let inputs = swift_link::SwiftLinkInputs {
        staged: &Default::default(),
        uniform: None,
        share_code: None,
        shared_host: false,
        app: "sample",
        app_dir: out,
        manifest: &manifest,
        out,
        bundle: &bundle,
        executable: &bundle.join("Sample"),
        names: &publication::ProductNames::for_build(&manifest, false).unwrap(),
        identifier: id,
        versions: None,
        sdk_name: "iphonesimulator",
        sdk: "sdk",
        triple: "arm64-apple-ios18.0-simulator",
        minimum_os: "18.0",
        combined_simulator: false,
        jobs: None,
        swift_cache_root: out,
        archive_root: out,
        options: Options::development(true),
        platform: "simulator",
        flavor: "development",
        compile_only: false,
        unused: false,
        observed: false,
        launch_marks: false,
        launch_link: false,
        multiple_scenes: false,
        resident: None,
        canvas_product: None,
        origin: None,
        probe: None,
        selected_inputs: None,
        app_worlds: &BTreeMap::new(),
        world_archive: None,
        two_contacts: false,
        delivery_json: None,
        auth: None,
        own: &Default::default(),
        flags: Default::default(),
        hooks: Default::default(),
        keyboard_host: false,
        session_archive: None,
        catalogue: "",
        piece: "",
    };
    for (link_arguments, extension, suffix) in [
        (
            share_target::link_arguments as fn(&_, &_, &_) -> _,
            share_target::EXTENSION,
            "share",
        ),
        (widgets::link_arguments, widgets::EXTENSION, "widgets"),
    ] {
        let (args, sections) = link_arguments(&inputs, &opts, &app).unwrap();
        let args: Vec<_> = args.iter().filter(|arg| *arg != "-Xlinker").collect();
        let entry = args.iter().position(|arg| *arg == "-e").unwrap();
        assert_eq!(args[entry + 1], "_NSExtensionMain", "{suffix}");
        let section = |name: &str| {
            let at = args.iter().position(|arg| *arg == name);
            let at = at.unwrap_or_else(|| panic!("{suffix} links no {name}"));
            assert_eq!(args[at - 2..at], ["-sectcreate", "__TEXT"]);
            String::from_utf8_lossy(&fs::read(args[at + 1]).unwrap()).into_owned()
        };
        let own = format!("{id}.{suffix}");
        let xml = section("__entitlements");
        let (_, groups) = xml.split_once("<key>keychain-access-groups</key>").unwrap();
        let (groups, _) = groups.split_once("</array>").unwrap();
        let groups: Vec<_> = groups
            .split("<string>")
            .skip(1)
            .map(|group| group.split_once("</string>").unwrap().0)
            .collect();
        assert_eq!(groups, [own.as_str(), "org.example.signin"]);
        let der = section("__ents_der");
        assert!(
            der.contains(&own) && der.contains("org.example.signin"),
            "{suffix}"
        );
        assert!(bundle.join(extension).join("Info.plist").is_file());
        sections.remove().unwrap();
    }
}

#[cfg(target_os = "macos")]
#[test]
fn interactive_ios_links_entitlements_for_an_app_with_its_own_swift() {
    use resident::{InteractiveHost, Resident};

    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| {
        let path = app.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "modules/meter/module.contract",
        "module:\n  async read() -> string\n",
    );
    write(
        "modules/meter/ios/Meter.swift",
        "final class MeterModule {}\n",
    );
    let own = r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#;
    let plain = "component App:\n  view:\n    text \"Ready\"\n";
    for (field, value) in [
        ("keychainGroups", "org.example.signin"),
        ("associatedDomains", "applinks:example.org"),
    ] {
        let manifest = json!({"app":{"id":"org.example.meter","name":"Meter"},
            "packages":["local/meter"],"host":{"ios":{(field):[value]}}});
        write("app.json", &manifest.to_string());
        write("app.contract", own);
        let preview = Resident::preflight_interactive("dev", app.path()).unwrap();
        assert!(matches!(preview.host, InteractiveHost::Modules), "{field}");
        // The template takes neither the provider nor the entitlement.
        let refusal = Resident::preflight("dev", app.path()).unwrap_err();
        assert!(
            matches!(refusal, Failure::ResidentSwift { .. }),
            "{refusal}"
        );

        write("app.contract", plain);
        let preview = Resident::preflight_interactive("dev", app.path());
        if cfg!(target_os = "macos") {
            assert!(matches!(
                preview.unwrap().host,
                InteractiveHost::Standalone(_)
            ));
            continue;
        }
        let refusal = preview.unwrap_err();
        let refusal = refusal.to_string();
        assert!(
            refusal.contains(&format!("host.ios.{field}"))
                && refusal.contains("`exact build ios --sdk simulator`"),
            "{refusal}"
        );
    }
}

#[test]
fn two_finger_input_requires_a_declared_world_before_prebuild() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    let entry = "component App:\n  view:\n    text \"Ready\"\n";
    fs::write(&source, entry).unwrap();
    let plan = contract::compile(entry).unwrap();
    let mut app = json!({
        "app": {"id": "org.exact.game", "name": "Game"},
        "worlds": {},
        "apple": {"twoFingerWorlds": ["world"]}
    });
    let path = dir.path().join("app.json");
    fs::write(&path, app.to_string()).unwrap();
    let errors = crate::admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].key.as_deref(), Some("apple.twoFingerWorlds"));
    let build = prepare_simulator(&source).outcome();
    let [finding] = build.findings.as_slice() else {
        panic!("{:?}", build.findings);
    };
    assert_eq!(finding.id, "check.finding");
    assert_eq!(finding.actual, errors[0].key);
    assert_eq!(finding.range, errors[0].range);
    assert_eq!(finding.message, errors[0].message);
    let range = finding.range.as_ref().unwrap();
    assert_eq!(range.file, "app.json");
    assert_eq!(&app.to_string()[range.start..range.end], r#""world""#);

    app["worlds"]["world"] = json!("exact-game-plant-life");
    fs::write(path, app.to_string()).unwrap();
    crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert_eq!(check_worlds(dir.path(), &app).unwrap().1, ["world"]);
}

#[test]
fn worlds_manifest_plist_and_swift_hooks_add_zero_cost_to_hello() {
    // Missing or empty worlds map succeeds with empty map.
    assert!(worlds(&json!({})).unwrap().is_empty());
    assert!(worlds(&json!({"worlds": {}})).unwrap().is_empty());

    // Valid worlds map parses surface -> crate cleanly.
    let parsed = worlds(&json!({"worlds": {"world": "exact-game-plant-life"}})).unwrap();
    assert_eq!(
        parsed.get("world").map(String::as_str),
        Some("exact-game-plant-life")
    );

    // Invalid worlds declarations refuse with actionable errors.
    for bad in [
        json!({"worlds": []}),
        json!({"worlds": {"world": ""}}),
        json!({"worlds": {"world": 42}}),
        json!({"worlds": {"": "exact-game-plant-life"}}),
    ] {
        assert!(worlds(&bad).is_err(), "expected refusal for {bad}");
    }

    // Schema documents the optional worlds object.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../app.schema.json")).unwrap();
    assert_eq!(schema["properties"]["worlds"]["type"], "object");

    // Info.plist emits CADisableMinimumFrameDurationOnPhone ONLY when high_refresh is true.
    let hello_plist = plist("org.exact.hello", false, false);
    assert!(!hello_plist.contains("CADisableMinimumFrameDurationOnPhone"));
    let world_plist = plist("org.exact.plant-life", true, false);
    assert!(world_plist.contains("<key>CADisableMinimumFrameDurationOnPhone</key><true/>"));

    // Info.plist registers a unique per-app URL scheme before the fallback `exact3` scheme
    // so external launchers do not route to a different installed exact3 app.
    assert!(hello_plist.contains("<string>exact3-hello</string><string>exact3</string>"));
    assert!(world_plist.contains("<string>exact3-plant-life</string><string>exact3</string>"));
    assert_eq!(
        publication::app_url_scheme("org.exact.skeleton.tier2-text-tier2.release"),
        "exact3-tier2-text-tier2-release"
    );

    // SwiftHooks emits inline nil for hello (zero codegen), SceneCanvas for 2D canvas,
    // and WorldView for world apps.
    let emit = |hooks: swift_hooks::SwiftHooks| {
        let mut out = String::new();
        hooks.emit(&mut out);
        out
    };
    let hello_hooks = emit(swift_hooks::SwiftHooks::default());
    assert!(hello_hooks.contains("func canvasViewType(_ id: UInt32) -> UIView.Type? { nil }"));
    let canvas_hooks = emit(swift_hooks::SwiftHooks {
        canvas: true,
        ..swift_hooks::SwiftHooks::default()
    });
    assert!(canvas_hooks
        .contains("func canvasViewType(_ id: UInt32) -> UIView.Type? { SceneCanvas.self }"));
    let world_hooks = emit(swift_hooks::SwiftHooks {
        canvas: true,
        worlds: true,
        ..swift_hooks::SwiftHooks::default()
    });
    assert!(world_hooks
        .contains("func canvasViewType(_ id: UInt32) -> UIView.Type? { WorldView.self }"));

    // LLP 1212.003 D2 / P9: UIApplicationSupportsMultipleScenes flips true ONLY on multi-window plans.
    assert!(hello_plist.contains("<key>UIApplicationSupportsMultipleScenes</key><false/>"));
    let multi_plist = plist("org.exact.notes", false, true);
    assert!(multi_plist.contains("<key>UIApplicationSupportsMultipleScenes</key><true/>"));

    let hello_plan = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    assert!(!publication::supports_multiple_scenes(&hello_plan));
    let multi_plan = contract::compile(
        "routes nav\n  home \"/\" Home\n    note \"/notes/:id: uint\" Note window=reuse\n  notfound NotFound\ncomponent App\n  view\n    main\n      outlet\ncomponent Home\n  view\n    text \"Home\"\ncomponent Note\n  props\n    id: number\n  view\n    text `${id}`\ncomponent NotFound\n  props\n    url: string\n  view\n    text url\n",
    )
    .unwrap();
    assert!(publication::supports_multiple_scenes(&multi_plan));
    let bundle = tempfile::tempdir().unwrap();
    assert!(resident::Resident::accepts_edits(
        &hello_plan,
        bundle.path()
    ));
    assert!(!resident::Resident::accepts_edits(
        &multi_plan,
        bundle.path()
    ));
    let mut split_hooks = swift_hooks::SwiftHooks::default();
    split_hooks.configure_window_hosts(&multi_plan, true, true, false, false, false);
    let emitted = emit(split_hooks);
    assert!(emitted.contains("exact_session_create_in_app"));
    assert!(emitted.contains("WeakSessionBox"));
    assert!(emitted.contains("exactDropSessionBox"));
    assert!(!hello_hooks.contains("exact_app_create"));
    assert!(!hello_hooks.contains("ensureSplitHost"));
    assert!(!hello_hooks.contains("ensureWindowHost"));
}

#[test]
fn only_a_plan_that_can_request_a_uikit_scene_supports_several() {
    let supports = |routed: bool, main: &str, child: &str| {
        let routes = if routed {
            "routes nav\n  home \"/\"\n    note \"/note\"\n"
        } else {
            ""
        };
        let source = format!(
            "{routes}component App\n  state place = \"_blank\"\n  action open()\n    {}\n  action follow(url: string)\n    place = url\n  view\n    main {main}\n      {child}\n",
            if child.starts_with("button") { "openWindow(\"/note\")" } else { "place = \"\"" },
        );
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        publication::supports_multiple_scenes(&plan)
    };
    for (child, expected) in [
        // The text of a call is not a call.
        (r#"text "openWindow""#, false),
        (r#"button "Open" press=open"#, true),
        (r#"link "Note" href="/note""#, false),
        (r#"link "Note" href="/note" target="""#, false),
        (r#"link "Note" href="/note" target="_self""#, false),
        (r#"link "Note" href="/note" target="_TOP""#, false),
        // UIKit opens a named target in place.
        (r#"link "Note" href="/note" target="editor""#, false),
        (r#"link "Note" href="/note" target="_BLANK""#, true),
        (r#"link "Note" href="/note" window="reuse""#, true),
        (r#"link "Note" href="/note" target=place"#, true),
        (r#"link "Note" href=place target="_blank""#, true),
        // UIKit hands an external link to the system.
        (
            r#"link "Site" href="https://example.org/" target="_blank""#,
            false,
        ),
        (
            r#"link "Site" href="//example.org/" target="_blank""#,
            false,
        ),
    ] {
        assert_eq!(supports(true, "", child), expected, "{child}");
    }
    let blank = r#"link "Note" href="/note" target="_blank""#;
    assert!(!supports(
        true,
        "navigationKey=`${top(nav).id}` navigate=follow",
        blank
    ));
    // An app without routes has no second screen to open.
    assert!(!supports(false, "", blank));
}

#[test]
fn the_navigation_root_handles_links_in_shared_components() {
    for (handler, opens) in [("navigate=follow", false), ("", true)] {
        let source = format!(
            r#"routes nav
  home "/"
  note "/note"
component App
  action follow(url: string)
    nav = push(nav, url)
  view
    main navigationKey=`${{top(nav).id}}` {handler}
      ReadNote()
      ReadNote()
component ReadNote
  view
    link "Read" href="/note" target="_blank"
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.component_uses.len(), 2);
        assert_eq!(publication::supports_multiple_scenes(&plan), opens);
    }
}

fn linked_plist(json: serde_json::Value) -> Result<String> {
    let manifest = contract::Manifest {
        json,
        ..contract::Manifest::default()
    };
    let opts = publication::plist_options(
        "org.exact.hello",
        "Hello",
        false,
        false,
        Vec::new(),
        &manifest,
    )?;
    Ok(exact_apple_stamp::plist::render_info_plist(&opts))
}

#[test]
fn seeded_linked_device_family_controls_ipad_orientations() {
    let render = |family| {
        linked_plist(json!({
            "orientation": "portrait", "host": {"ios": {"deviceFamily": [family]}}
        }))
        .unwrap()
    };
    let phone = render("iphone");
    assert!(phone.contains("<key>UIDeviceFamily</key><array><integer>1</integer></array>"));
    assert!(!phone.contains("UISupportedInterfaceOrientations~ipad"));
    let tablet = render("ipad");
    assert!(tablet.contains("<key>UIDeviceFamily</key><array><integer>2</integer></array>"));
    assert!(tablet.contains("UISupportedInterfaceOrientations~ipad"));
}

#[test]
fn seeded_linked_local_networking_respects_explicit_transport_settings() {
    let render = |ios| linked_plist(json!({"host": {"ios": ios}})).unwrap();
    let usage =
        "<key>NSLocalNetworkUsageDescription</key><string>Sync music &amp; photos.</string>";
    let local =
        "<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>";
    let plain = render(json!({}));
    assert!(plain.contains(
        "<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>"
    ));
    assert!(!plain.contains("NSAppTransportSecurity"));
    assert!(!plain.contains("NSLocalNetworkUsageDescription"));
    let implied = render(json!({"localNetworking": "Sync music & photos."}));
    assert!(implied.contains(usage) && implied.contains(local));
    let explicit = render(json!({"appTransportSecurity": {"allowsLocalNetworking": true}}));
    assert!(explicit.contains(local));
    assert!(!explicit.contains("NSLocalNetworkUsageDescription"));
    let disabled = render(json!({
        "localNetworking": "Sync music & photos.",
        "appTransportSecurity": {"allowsLocalNetworking": false}
    }));
    assert!(disabled.contains(usage));
    assert!(!disabled.contains("NSAppTransportSecurity"));
    let overridden = render(json!({
        "localNetworking": "Sync music & photos.",
        "appTransportSecurity": {"allowsArbitraryLoads": true}
    }));
    assert!(overridden.contains(usage));
    assert!(!overridden.contains("NSAllowsLocalNetworking"));
    assert!(overridden.contains("<key>NSAllowsArbitraryLoads</key><true/>"));
}

#[test]
fn seeded_linked_local_networking_refuses_invalid_plist_text() {
    let error = linked_plist(json!({"host": {"ios": {"localNetworking": "Bad\u{1}"}}}))
        .unwrap_err()
        .to_string();
    assert!(error.contains("host.ios.localNetworking") && error.contains("U+0001"));
}

#[test]
fn declared_ios_url_schemes_open_the_app_after_its_own() {
    let render = |json| linked_plist(json).unwrap();
    // An app that declares no scheme of its own keeps exactly the Info.plist it had.
    let plain = plist("org.exact.hello", false, false);
    assert_eq!(render(json!({})), plain);
    // open_url.schemes names other apps' schemes to open, never schemes this app answers.
    // The opener reads them back from LSApplicationQueriesSchemes, as in a stamped host.
    let opens = render(json!({"open_url": {"schemes": ["vscode"]}}));
    let queried = "<key>LSApplicationQueriesSchemes</key><array><string>vscode</string></array>\n";
    assert_eq!(opens.replace(queried, ""), plain);
    assert!(opens.contains(queried), "{opens}");
    let declared = render(json!({"host": {"ios": {"urlSchemes": [
        "pocketlab-exact", "EXACT3", "exact3-hello", "Pocketlab-Exact", "lab.v2"
    ]}}}));
    assert!(
        declared.contains(
            "<key>CFBundleURLSchemes</key><array><string>exact3-hello</string><string>exact3</string><string>pocketlab-exact</string><string>lab.v2</string></array>"
        ),
        "{declared}"
    );
    assert_eq!(declared.matches("CFBundleURLTypes").count(), 1);
}

/// Compare the record with the evaluator's actual match arms or membership index.
pub(super) fn check_expression_record(links: &str, bodies: &[Vec<u8>]) {
    let (source, admits) = links.split_once("fn admits_body").unwrap();
    if let Some(line) = admits.lines().find(|s| s.contains("bodies::contains")) {
        let keys = bodies.iter().map(Vec::as_slice).collect();
        let index = exact_core::vm::bodies::encode(&keys).unwrap();
        let lookup = format!(
            "exact_core::vm::bodies::contains::<{}>(&{:?}, b\"{}\", wire)",
            index.hashed,
            index.directory,
            index.data.escape_ascii()
        );
        assert_eq!(line.trim(), lookup);
        return;
    }
    assert!(admits.contains("linked(wire).is_some()"));
    let indexed = source.contains("static BODIES:");
    let mut arms = source
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with("&[") && !line.starts_with("static "));
    for key in bodies {
        let arm = if indexed {
            format!("(b\"{}\", &[", key.escape_ascii())
        } else if key.len() > 256 {
            format!("_ if wire == b\"{}\" => Some(&[", key.escape_ascii())
        } else {
            format!("{key:?} => Some(&[")
        };
        assert_eq!(arms.next(), Some(arm.as_str()));
    }
    assert_eq!(arms.next(), None);
}

#[test]
fn expression_record_matches_generated_links() {
    use exact_plan::{builder::PlanBuilder, TypeKind, Value};
    let check = |plan: &exact_plan::Plan| {
        let links = exact_core_link::emit_uikit(plan, false, false, false, false).unwrap();
        let keys = delivery::linked_bodies(plan, false).unwrap();
        check_expression_record(&links, &keys);
        keys.len()
    };
    let text = contract::compile("component App:\n  view:\n    text \"hi\"\n").unwrap();
    assert_eq!(check(&text), 0);
    let mut builder = PlanBuilder::from_plan(text);
    let number = builder.primitive(TypeKind::Number);
    for i in 0..4097 {
        let value = builder.constant(&Value::Number(i as f64));
        builder.derive(&format!("n{i}"), number, value);
    }
    let mut plan = builder.finish().unwrap();
    assert_eq!(check(&plan), 4098);
    plan.derives.truncate(300);
    assert_eq!(check(&plan), 301);
    plan.derives.truncate(2);
    assert_eq!(check(&plan), 3);
}

#[test]
fn recording_control_requires_background_audio_and_a_collectible_take() {
    let fixture = root().join("modules/packages/media/tests/record-control");
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    fs::copy(fixture.join("app.contract"), &source).unwrap();
    let path = app.path().join("app.json");
    fs::copy(fixture.join("app.json"), &path).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&source, "ios").unwrap()
    else {
        panic!("expected a standalone app")
    };
    crate::admit_ios_plan(&plan, app.path(), false).unwrap();
    assert!(prepare_simulator(&source)
        .to_string()
        .contains("development build"));
    for host in ["android", "web", "macos", "linux", "windows"] {
        let errors = contract::preflight(app.path(), Some(host)).unwrap_err();
        assert!(errors
            .iter()
            .any(|e| e.pointer == "/controls" && e.remedy.contains(host)));
    }
    let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (field, value) in [
        ("/host/ios/minimumOS", json!("17.0")),
        ("/host/ios/backgroundModes", json!([])),
        ("/grants", json!([])),
        ("/controls/0/tool", json!("stopAudioRecording")),
        ("/controls/0/authentication", json!("required")),
    ] {
        let mut bad = valid.clone();
        *bad.pointer_mut(field).unwrap() = value;
        fs::write(&path, bad.to_string()).unwrap();
        assert!(
            crate::admit_ios_plan(&plan, app.path(), false).is_err(),
            "{field}"
        );
    }
    fs::write(path, valid.to_string()).unwrap();
    assert!(resident::admit_manifest(app.path())
        .err()
        .unwrap()
        .to_string()
        .contains("controls"));
    let silent = contract::compile("component App:\n  view:\n    text \"Silent\"\n").unwrap();
    let errors = crate::admit_ios_plan(&silent, app.path(), false).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.message.contains("stopAudioRecording")));
}

#[test]
fn seeded_recording_intent_metadata_must_allow_locked_background_starts() {
    let valid = json!({"actions": {"RecordAudio": {
        "openAppWhenRun": false,
        "authenticationPolicy": 0,
        "isAuthPolExplicit": true,
        "systemProtocols": [
            "com.apple.link.systemProtocol.AudioRecording",
            "com.apple.link.systemProtocol.SessionStarting"
        ]
    }}});
    assert!(widgets::records_in_background(&valid));
    for (field, fault) in [
        ("openAppWhenRun", json!(true)),
        ("authenticationPolicy", json!(1)),
        ("isAuthPolExplicit", json!(false)),
        ("systemProtocols/0", json!("other")),
        ("systemProtocols/1", json!("other")),
        ("systemProtocols", json!(null)),
    ] {
        let mut data = valid.clone();
        *data
            .pointer_mut(&format!("/actions/RecordAudio/{field}"))
            .unwrap() = fault;
        assert!(!widgets::records_in_background(&data), "{field}");
    }
}

#[test]
#[ignore = "links and runs the intent in an installed iOS simulator app"]
fn recording_control_packages_the_button_and_activity() -> Result<()> {
    use crate::simulator::{simctl, Simulator};

    let source = root().join("modules/packages/media/tests/record-control/app.contract");
    let product = build_path(Options::development(true), "record-control", &source, true)?;
    let widget = product.bundle.join(widgets::EXTENSION);
    assert!(widget.join("ExactWidgets").is_file());
    for bundle in [&product.bundle, &widget] {
        let data: serde_json::Value = serde_json::from_slice(&fs::read(
            bundle.join("Metadata.appintents/extract.actionsdata"),
        )?)
        .unwrap();
        let action = &data["actions"]["RecordAudio"];
        assert_eq!(action["title"]["key"], "Record an idea");
        assert_eq!(action["openAppWhenRun"], false);
        assert_eq!(action["authenticationPolicy"], 0);
    }
    let info = run(
        "plutil",
        &strings(&[
            "-p",
            &product.bundle.join("Info.plist").display().to_string(),
        ]),
    )?;
    assert!(info.contains("\"NSSupportsLiveActivities\" => true"));
    assert!(info.contains("\"UIBackgroundModes\"") && info.contains("\"audio\""));

    let mut device = Simulator::named("x-record-control")?;
    device.install(&product)?;
    for (action, state) in [("revoke", "denied"), ("grant", "granted")] {
        simctl(&[
            "privacy",
            &device.id,
            action,
            "microphone",
            &product.identifier,
        ])?;
        let pid = device.start(&product, &[])?;
        let failures = device.tree(&product, &format!("control-{state}-{pid}.json"), pid)?;
        device.stop(pid)?;
        assert_eq!(failures, json!([]), "{action}");
    }
    device.delete()
}

#[test]
fn a_linked_app_starts_in_the_appearance_its_manifest_fixes() {
    let plist = |style: serde_json::Value| {
        let manifest = contract::Manifest {
            json: json!({ "userInterfaceStyle": style }),
            ..Default::default()
        };
        let opts =
            publication::plist_options("org.example.dark", "Dark", false, false, vec![], &manifest)
                .unwrap();
        exact_apple_stamp::plist::render_info_plist(&opts)
    };
    for (style, value) in [("dark", "Dark"), ("light", "Light")] {
        let entry = format!("<key>UIUserInterfaceStyle</key><string>{value}</string>");
        assert!(plist(style.into()).contains(&entry), "{style}");
    }
    for style in ["automatic".into(), serde_json::Value::Null] {
        assert!(!plist(style).contains("UIUserInterfaceStyle"));
    }
}
