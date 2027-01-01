use std::fs;

#[test]
fn the_store_profile_refuses_a_process_grant() {
    let dir = tempfile::tempdir().unwrap();
    for grant in ["process.run git", "process.run"] {
        fs::write(
            dir.path().join("app.json"),
            format!(r#"{{"app":{{"id":"org.example.site","name":"Site"}},"grants":["{grant}"]}}"#),
        )
        .unwrap();
        let mut options = crate::MacosBuildOptions::default();
        super::configured(dir.path(), &options).unwrap();
        options.profile = Some(exact_toolchain_api::DistributionProfile::AppStore);
        let reason = super::configured(dir.path(), &options)
            .err()
            .unwrap()
            .to_string();
        assert!(
            reason.contains("process.run") && reason.contains("direct"),
            "{reason}"
        );
    }
}

#[test]
fn only_reachable_model_downloads_need_network_access() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let options = crate::MacosBuildOptions {
        profile: Some(exact_toolchain_api::DistributionProfile::AppStore),
        release: true,
        ..Default::default()
    };
    let manifest = serde_json::json!({
        "app":{"id":"org.example.gallery","name":"Gallery"},
        "categories":["productivity"],
        "worlds":{"world":"exact-game-model-preview"}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    for (host, call, downloads) in [
        (
            "macos",
            r#"loadModel("world", "stage", "https://example.org/fox.glb")"#,
            true,
        ),
        (
            "ios",
            r#"loadModel("world", "stage", "https://example.org/fox.glb")"#,
            false,
        ),
        ("macos", r#"unloadModel("world", "stage")"#, false),
    ] {
        let source = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  mutation shown as shape bool
  action preview:
    if page.platform == "{host}":
      send shown = {call}
  view:
    column:
      canvas surface=world() width=100 height=100
      button "Preview" press=preview
"#
        );
        fs::write(app.join("app.contract"), source).unwrap();
        let mut result = serde_json::json!({});
        super::record_signing_plan(&mut result, app, &options, false, &mut vec![]).unwrap();
        let keys = result["entitlements"].as_str().unwrap();
        assert_eq!(keys.contains("network.client"), downloads, "{keys}");
        assert!(!keys.contains("network.server"), "{keys}");
    }
}

#[test]
fn store_sandbox_uses_only_the_app_grants_and_selected_features() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let options = crate::MacosBuildOptions {
        profile: Some(exact_toolchain_api::DistributionProfile::AppStore),
        release: true,
        ..Default::default()
    };
    let plan = |grants, source: &str, view: &str| {
        let manifest = serde_json::json!({
            "app":{"id":"org.example.notes","name":"Notes"},
            "categories":["productivity"], "grants":grants
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(
            app.join("app.contract"),
            format!("component App:\n{source}  view:\n    {view}\n"),
        )
        .unwrap();
        let mut result = serde_json::json!({});
        super::record_signing_plan(&mut result, app, &options, false, &mut vec![]).unwrap();
        result["entitlements"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let plain = plan(vec![], "", "text \"Notes\"");
    assert!(
        plain.contains("<key>com.apple.security.app-sandbox</key><true/>"),
        "{plain}"
    );
    assert_eq!(plain.matches("<key>").count(), 1);
    let files = plan(vec![], "", "input type=\"file\" aria-label=\"Open\"");
    assert!(files.contains("files.user-selected.read-write"));
    assert_eq!(files.matches("<key>").count(), 2);
    let server = plan(vec!["net.listen.loopback"], "", "text \"Server\"");
    assert!(server.contains("network.server"));
    assert_eq!(server.matches("<key>").count(), 2);
    let client = plan(
        vec!["net.fetch https://example.org", "fs.write doc:/"],
        "",
        "text \"Export\"",
    );
    assert!(client.contains("network.client") && client.contains("files.user-selected.read-write"));
    assert_eq!(client.matches("<key>").count(), 3);
    fs::write(
        app.join("app.ts"),
        r#"import { fetch } from "exact:http";
export const grants = "net.fetch https://example.org";
export function fetchNote(): string { return fetch("https://example.org/note"); }
"#,
    )
    .unwrap();
    let http = plan(
        vec![],
        "  resource note = fetchNote() as shape string\n",
        "text note",
    );
    assert!(
        http.contains("network.client") && http.contains("network.server"),
        "{http}"
    );
    assert_eq!(http.matches("<key>").count(), 3);
    fs::remove_file(app.join("app.ts")).unwrap();
    fs::write(
        app.join("app.rs"),
        r#"use exact_app::Error;
#[derive(Default)]
struct Notes;
exact_app::export!(Notes: fetch_note);
impl Notes {
    async fn fetch_note(&self) -> Result<String, Error> { Ok("ok".into()) }
}
"#,
    )
    .unwrap();
    let compiled_plain = plan(
        vec![],
        "  resource note = fetch_note() as shape string\n",
        "text note",
    );
    assert!(
        compiled_plain.contains("<key>com.apple.security.app-sandbox</key><true/>"),
        "{compiled_plain}"
    );
    assert_eq!(compiled_plain.matches("<key>").count(), 1);
    let compiled_http = plan(
        vec!["net.fetch https://example.org"],
        "  resource note = fetch_note() as shape string\n",
        "text note",
    );
    assert!(
        compiled_http.contains("<key>com.apple.security.app-sandbox</key><true/>")
            && compiled_http.contains("<key>com.apple.security.network.client</key><true/>")
            && !compiled_http.contains("network.server"),
        "{compiled_http}"
    );
    assert_eq!(compiled_http.matches("<key>").count(), 2);
}

#[test]
fn store_sandbox_allows_the_google_token_exchange_only_when_linked() {
    use exact_module_schema::local::SIGN_IN;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let options = crate::MacosBuildOptions {
        profile: Some(exact_toolchain_api::DistributionProfile::AppStore),
        release: true,
        ..Default::default()
    };
    let manifest = serde_json::json!({
        "app":{"id":"dev.example.preview","name":"Preview"},
        "categories":["productivity"], "packages":[SIGN_IN], "grants":["signin.google","signin.apple"],
        "config":{(SIGN_IN):{
            "apple.clientId":"dev.example.preview",
            "google.serverClientId":"123-web.apps.googleusercontent.com",
            "google.iosClientId":"123-ios.apps.googleusercontent.com"
        }}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    for (call, linked) in [("signInWithApple", false), ("signInWithGoogle", true)] {
        let source = format!(
            r#"use {{ {call}, SignInCredential }} from "{SIGN_IN}"
component App:
  mutation cred as shape SignInCredential
  action start:
    send cred = {call}(nonce="0123456789abcdef")
  view:
    button("Continue", press=start)
"#
        );
        fs::write(app.join("app.contract"), source).unwrap();
        let mut result = serde_json::json!({});
        super::record_signing_plan(&mut result, app, &options, false, &mut vec![]).unwrap();
        let plist = result["entitlements"].as_str().unwrap();
        assert_eq!(
            plist.contains("<key>com.apple.security.network.client</key><true/>"),
            linked,
            "{plist}"
        );
        assert!(!plist.contains("network.server"), "{plist}");
    }
}

#[test]
fn store_sandbox_excludes_the_relay_and_direct_updates() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.notes","name":"Notes"},"categories":["productivity"],"host":{"macos":{"store":true,"mcpRelay":true}}}"#).unwrap();
    let mut options = crate::MacosBuildOptions::default();
    assert!(super::configured(app, &options).unwrap().mcp_relay);
    options.profile = Some(exact_toolchain_api::DistributionProfile::AppStore);
    options.release = true;
    let config = super::configured(app, &options).unwrap();
    assert!(!config.mcp_relay);
    let mut manifest = contract::Manifest::read(app).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Notes\"\n").unwrap();
    for listener in [false, true] {
        if listener {
            manifest.json["host"]["macos"]["mcpHttp"] = "http://localhost:7391/mcp".into();
        }
        let mut packages = Default::default();
        super::plan::sandbox(&mut packages, &plan, &config, &manifest, None, false);
        assert_eq!(
            packages
                .entitlements
                .contains("com.apple.security.network.server"),
            listener
        );
        assert!(!packages
            .entitlements
            .contains("com.apple.security.network.client"));
    }
    fs::write(app.join("delivery.json"), "{}").unwrap();
    assert!(super::configured(app, &options)
        .unwrap_err()
        .to_string()
        .contains("delivery.json"));
}

#[test]
fn store_plans_refuse_a_widget_before_the_profile_is_supplied() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.notes","name":"Notes"},"categories":["productivity"],"host":{"macos":{"minimumOS":"14.0","widgetBundle":"Widgets"}}}"#).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Notes\"\n",
    )
    .unwrap();
    fs::create_dir(app.join("Widgets")).unwrap();
    fs::write(app.join("Widgets/Bundle.swift"), "").unwrap();
    let options = crate::MacosBuildOptions {
        profile: Some(exact_toolchain_api::DistributionProfile::AppStore),
        release: true,
        ..Default::default()
    };
    let mut blockers = vec![];
    super::record_signing_plan(
        &mut serde_json::json!({}),
        app,
        &options,
        false,
        &mut blockers,
    )
    .unwrap();
    assert_eq!(blockers.len(), 2, "{blockers:?}");
    assert!(blockers[0].contains("host.macos.widgetBundle"));
    assert_eq!(blockers[1], super::STORE_SIGNING);
}

#[cfg(target_os = "macos")]
#[test]
fn mac_store_installer_preserves_the_sandboxed_app() {
    use super::{
        package::{checked, run_tool, sign_app, stage_installer, verify},
        plan,
    };
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Notes.app");
    let contents = bundle.join("Contents");
    fs::create_dir_all(contents.join("MacOS")).unwrap();
    let mut config = crate::MacosAppConfig::defaults_for("Notes");
    config.bundle_id = "org.example.notes".into();
    let mut manifest = contract::Manifest::read(dir.path()).unwrap();
    manifest.json["categories"] = serde_json::json!(["productivity"]);
    plan::store_category(&mut config, &manifest).unwrap();
    fs::write(
        contents.join("Info.plist"),
        crate::plist::render_info_plist(&config).unwrap(),
    )
    .unwrap();
    let binary = contents.join("MacOS").join(config.executable_name());
    let source = dir.path().join("main.c");
    fs::write(&source, "int main(void) { return 0; }").unwrap();
    run_tool!("xcrun", "clang", &source, "-o", &binary => "compile fixture").unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let mut packages = Default::default();
    plan::sandbox(&mut packages, &plan, &config, &manifest, None, false);
    let plist = dir.path().join("sandbox.plist");
    fs::write(
        &plist,
        crate::plist::module_entitlements(&packages, &config.bundle_id, false, &[]),
    )
    .unwrap();
    sign_app(&bundle, &config.bundle_id, None, None, Some(&plist)).unwrap();

    let pkg = bundle.with_extension("pkg");
    // productbuild has no ad hoc signer. Exercise its component mode without the certificate.
    let error = stage_installer(&bundle, "Installer", |cmd, op| {
        if cmd.get_program() == "/usr/bin/productbuild" {
            let args = cmd.get_args().collect::<Vec<_>>();
            return checked(
                Command::new(cmd.get_program()).args(&args[..3]).arg(&pkg),
                op,
            );
        }
        checked(cmd, op)
    })
    .unwrap_err();
    assert!(error.contains("verify installer signature"), "{error}");
    let unpacked = dir.path().join("unpacked");
    checked(
        Command::new("/usr/sbin/pkgutil")
            .arg("--expand-full")
            .arg(pkg)
            .arg(&unpacked),
        "expand fixture",
    )
    .unwrap();
    let component = unpacked.join("org.example.notes.pkg");
    assert!(fs::read_to_string(component.join("PackageInfo"))
        .unwrap()
        .contains("install-location=\"/Applications\""));
    let app = component.join("Payload/Notes.app");
    verify(&app).unwrap();
    let signed =
        run_tool!("codesign", "-d", "--entitlements", "-", "--xml", &app => "read sandbox")
            .unwrap();
    assert!(String::from_utf8_lossy(&signed.stdout).contains("com.apple.security.app-sandbox"));
    let info = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
    assert!(info.contains("public.app-category.productivity"));
}
