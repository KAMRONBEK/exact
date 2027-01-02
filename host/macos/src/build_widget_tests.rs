//! Tests of a bundle with widgets, its two profiles and its signature.

use std::fs;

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
