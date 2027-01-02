use crate::build::*;

fn account_app(contract: &str) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    let notes = root().join("apps/notes/release");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(notes.join("app.json")).unwrap()).unwrap();
    manifest["host"]["macos"]["keyboardNavigation"] = true.into();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    fs::copy(
        format!("tests/account/{contract}.contract"),
        app.path().join("app.contract"),
    )
    .unwrap();
    app
}

#[test]
fn account_controls_post_to_the_mounted_view() {
    controls_post_to_the_mounted_view("platform");
    let header = controls_post_to_the_mounted_view("uniform");
    assert!(header.contains("exact_account_view_font_ref("));
}

fn controls_post_to_the_mounted_view(renderer: &str) -> String {
    let app = account_app("controls");
    let manifest = app.path().join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["renderer"] = renderer.into();
    fs::write(manifest, json.to_string()).unwrap();
    let presented = compile_presented_app(app.path(), None, false).unwrap();
    let mut config = MacosAppConfig::load(app.path()).unwrap();
    let selected = presented.select(&mut config, false);
    let (header, swift) = emit_links(&selected);
    assert!(swift.contains("exact_session_native_decision("));
    assert!(
        swift.contains("let exact_session_native_decision = exact_account_view_native_decision")
    );
    assert!(header.contains("bool exact_account_view_native("));
    assert!(swift.contains("exact_account_view_native(session, &t, kind, request"));
    assert!(!swift.contains("exact_origin_view_native("));
    header
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the AppKit account archive and its Swift controls"]
fn macos_account_controls_link() {
    let app = with_login_setting(account_app("controls"));
    build_app(
        app.path(),
        &crate::MacosBuildOptions {
            release: true,
            unsigned: true,
            ..Default::default()
        },
    )
    .unwrap();
}

/// The app with a switch above its sign-in that opens it at login.
fn with_login_setting(app: tempfile::TempDir) -> tempfile::TempDir {
    use exact_module_schema::local::login_item::PACKAGE_ID;
    let manifest = app.path().join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["packages"] = serde_json::json!([PACKAGE_ID]);
    fs::write(manifest, json.to_string()).unwrap();
    let path = app.path().join("app.contract");
    let mut source = fs::read_to_string(&path).unwrap();
    let import = format!("use loginItem, setLoginItem, LoginItem from \"{PACKAGE_ID}\"\n");
    let setting = r#"  resource opens = loginItem() as shape LoginItem
  mutation opening as shape LoginItem
  action toggle(enabled: bool):
    send opening = setLoginItem(enabled=enabled)
"#;
    let control = r#"      input type="checkbox" switch checked=opens.enabled input=toggle aria-label="Open at login" testId="toggle"
"#;
    for (at, added) in [
        ("type Note", import.as_str()),
        ("  action ", setting),
        ("      if account.state", control),
    ] {
        let place = source.find(at).unwrap();
        source.insert_str(place, added);
    }
    fs::write(path, source).unwrap();
    app
}

fn login_notes() -> tempfile::TempDir {
    let notes = tempfile::tempdir().unwrap();
    let from = root().join("modules/packages/login-item/tests/notes");
    for name in ["app.contract", "app.json"] {
        fs::copy(from.join(name), notes.path().join(name)).unwrap();
    }
    notes
}

#[test]
fn a_collection_links_the_login_setting() {
    let notes = login_notes();
    let account = with_login_setting(account_app("controls"));
    for app in [&notes, &account] {
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        let mut config = MacosAppConfig::load(app.path()).unwrap();
        let selected = presented.select(&mut config, false);
        assert!(selected.origin && selected.archive_plan.app_modules);
        let (header, swift) = emit_links(&selected);
        for op in ["take", "live", "issuer", "publish", "reply"] {
            assert!(
                header.contains(&format!("exact_origin_modules_{op}(")),
                "{op}"
            );
            let alias = format!("let exact_app_modules_{op} = exact_origin_modules_{op}\n");
            assert_eq!(swift.matches(&alias).count(), 1, "{op}");
        }
        assert!(!header.contains("exact_app_modules_"));
        assert!(!header.contains("exact_origin_modules_retire"));
    }
}

#[test]
fn a_local_collection_accepts_swift_alongside_login_but_still_checks_packages() {
    let notes = login_notes();
    let dir = notes.path();
    let manifest = dir.join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    let module = dir.join("modules/one");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  read status() -> string\n",
    )
    .unwrap();
    fs::write(
        module.join("macos/One.swift"),
        r#"import ExactAppModules
import struct ExactModules.CallContext

final class OneModule: ExactModule {
  func status(context: CallContext, args: LocalOne_StatusArgs) async throws -> String {
    "ready"
  }
}
"#,
    )
    .unwrap();
    json["packages"]
        .as_array_mut()
        .unwrap()
        .push("local/one".into());
    fs::write(&manifest, json.to_string()).unwrap();
    let add = |import: &str, resource: &str| {
        let mixed = source.replace(
            "  resource login",
            &format!("  resource {resource}\n  resource login"),
        );
        fs::write(&entry, format!("use {import}\n{mixed}")).unwrap();
    };
    add(
        r#"status from "local/one""#,
        "label = status() as shape string",
    );
    let (plan, map, origin, _) = compile_mapped_app(None, dir, None).unwrap();
    assert!(origin.is_some());
    crate::admit::check_build_plan(&plan, dir, &map, true, false, false).unwrap();

    let account = with_login_setting(account_app("controls"));
    let path = account.path().join("app.contract");
    let controls = fs::read_to_string(&path).unwrap();
    let controls = controls.replace(
        "  resource opens",
        "  resource label = status() as shape string\n  resource opens",
    );
    fs::write(path, format!("use status from \"local/one\"\n{controls}")).unwrap();
    let manifest_path = account.path().join("app.json");
    let mut account_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    account_json["packages"] = json["packages"].clone();
    fs::write(manifest_path, account_json.to_string()).unwrap();
    fs::rename(dir.join("modules"), account.path().join("modules")).unwrap();
    let error = compile_mapped_app(None, account.path(), None)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("app-owned Swift calls"), "{error}");

    let clipboard = exact_module_schema::local::clipboard::PACKAGE_ID;
    json["packages"][1] = clipboard.into();
    json["grants"] = serde_json::json!(["clipboard.read"]);
    fs::write(&manifest, json.to_string()).unwrap();
    add(
        &format!(r#"clipboardKinds, ClipboardKinds from "{clipboard}""#),
        "kinds = clipboardKinds() as shape ClipboardKinds",
    );
    let error = compile_mapped_app(None, dir, None)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("clipboardKinds") && error.contains("without collections"),
        "{error}"
    );
}

#[test]
fn a_login_setting_does_not_admit_document_windows_in_a_collection() {
    for app in [login_notes(), with_login_setting(account_app("controls"))] {
        let dir = app.path();
        let manifest = dir.join("app.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        json["host"]["macos"]["document"] =
            serde_json::json!({"name":"Note","type":"dev.exact.login.note","extension":"note"});
        fs::write(manifest, json.to_string()).unwrap();
        let (plan, map, origin, account) = compile_mapped_app(None, dir, None).unwrap();
        assert!(origin.is_some());
        let refusal =
            crate::admit::check_build_plan(&plan, dir, &map, true, account.is_some(), false)
                .unwrap_err();
        assert_eq!(refusal[0].key.as_deref(), Some("host.macos.document"));
        assert!(
            refusal[0]
                .message
                .contains("needs a Swift module that calls openDocument"),
            "{refusal:?}"
        );
    }
}

#[test]
fn an_account_control_does_not_admit_other_inputs() {
    let app = account_app("controls");
    let path = app.path().join("app.contract");
    let source = fs::read_to_string(&path).unwrap().replace(
        "  action save:",
        "  action measure(w: number, h: number):\n    volume = w + h\n  action save:",
    );
    for (extra, expected) in [
        (
            r#"input type="date" value="2026-12-23" aria-label="Start""#,
            "Date",
        ),
        (r#"text "Size" resize=measure"#, "geometry observers"),
    ] {
        fs::write(
            &path,
            source.replace(
                "        button \"Save\"",
                &format!("        {extra}\n        button \"Save\""),
            ),
        )
        .unwrap();
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let error = crate::admit::admit_collection(&compiled).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and clicks through the AppKit account product"]
fn account_list_clicks_open_links_and_select_rows() {
    use std::process::Command;
    let app = account_app("links");
    let compiled = compile_presented_app(app.path(), None, true).unwrap();
    let mut config = MacosAppConfig::load(app.path()).unwrap();
    let selected = compiled.select(&mut config, true);
    assert!(selected.archive_plan.account_windows && selected.archive_plan.list_selection);
    let work = compiler_work_dir(app.path()).unwrap();
    let envelope = compiled.origin_envelope.unwrap();
    let (archive, _, _) =
        build_origin(&work, &envelope, selected.clock, &selected.archive_plan).unwrap();
    fs::write(work.join("origin.plan"), envelope).unwrap();
    write_host_headers(&work, &selected, emit_links(&selected), false).unwrap();
    let (sdk, triple, clock) = compile_clock(&work, &config.minimum_os, false).unwrap();
    let mut sources = host_sources(&selected, &work, false);
    let entry = sources
        .iter_mut()
        .find(|p| p.ends_with("App.swift"))
        .unwrap();
    *entry = exact_apple_tool::build::embedded_delegate(entry, &work).unwrap();
    let probe = work.join("ListLinks");
    assert!(Command::new("xcrun")
        .args(swift_driver(&triple, &sdk))
        .args(swift_imports(&work))
        .args(swift_defines(&selected))
        .args(frameworks(&selected))
        .args(sources)
        .args([
            "tests/account/ListLinks.swift",
            "-whole-module-optimization",
            "-Xlinker",
            "-dead_strip"
        ])
        .args([clock, archive])
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(probe)
        .env("HOME", &work)
        .env("CFFIXED_USER_HOME", &work)
        .current_dir(work)
        .arg("--exact-background")
        .status()
        .unwrap()
        .success());
}

#[test]
fn an_account_actor_accepts_separate_compiled_sources_and_refuses_direct_calls() {
    let app = account_app("controls");
    let dir = app.path();
    let manifest = dir.join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["dataActor"] = serde_json::json!({"scope":"session-reset","sources":["score"]});
    fs::write(manifest, json.to_string()).unwrap();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    let mixed = source
        .replace("  resource wall", "  resource points = score() as shape number\n  resource label = fromRs() as shape string\n  resource wall")
        .replace(r#"text "Alerts""#, "text `${label} ${points}`");
    fs::write(entry, mixed).unwrap();
    fs::write(
        dir.join("app.rs"),
        "exact_app::export!(App: fromRs; best);\nfn best() -> f64 { 1.0 }\n",
    )
    .unwrap();
    let script = dir.join("app.ts");
    fs::write(&script, "export function score(): number { return 1 }").unwrap();
    let (plan, map, _, account) = compile_mapped_app(None, dir, None).unwrap();
    assert!(account.is_some());
    let check = || crate::admit::check_build_plan(&plan, dir, &map, true, true, true);
    check().unwrap();
    for (module, binding, expression) in [
        ("exact:app", "best", "best()"),
        ("exact:table", "table", "table.Note([]).length"),
    ] {
        fs::write(
            &script,
            format!("import {{ {binding} }} from '{module}';\nexport function score(): number {{ return {expression} }}"),
        ).unwrap();
        let error = check().unwrap_err();
        let reason = &error[0].message;
        assert!(
            reason.contains(module) && reason.contains("Contract"),
            "{reason}"
        );
    }
}

#[test]
fn an_account_library_with_a_stream_has_no_window_worker() {
    let app = account_app("controls");
    let dir = app.path();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry)
        .unwrap()
        .replace(
            "  resource wall",
            "  resource label = title() as shape string\n  resource wall",
        )
        .replace(r#"text "Alerts""#, "text label");
    fs::write(&entry, &source).unwrap();
    fs::write(
        dir.join("app.cpp"),
        r#"#include "exact_types.hpp"
struct Rooms {
    exact::Task<std::string> title() { co_return "Room"; }
    exact::Task<void> ticks(exact::EveryStream<double> out) { co_await out.send(1.0); }
};
EXACT_EXPORT(Rooms, title, ticks);
"#,
    )
    .unwrap();
    let compiled = contract::compile_path_collection_mapped(&entry).unwrap();
    crate::admit::admit_collection(&compiled).unwrap();
    let presented = compile_presented_app(dir, None, true).unwrap();
    let mut config = MacosAppConfig::load(dir).unwrap();
    let manifest = contract::Manifest::read(dir).unwrap();
    let selected = select_session(&presented, &mut config, true, dir, &manifest.json).unwrap();
    assert!(!selected.archive_plan.app_services.streams);
    assert!(selected.account.is_some() && selected.archive_plan.app_code);
    assert!(!emit_links(&selected).0.contains("calls_pump_frame("));
    let sources = host_sources(&selected, dir, false);
    assert!(!sources
        .iter()
        .any(|p| p.ends_with("StreamFramePacer.swift")));
    assert!(!sources.iter().any(|p| p.ends_with("LibraryServices.swift")));

    fs::write(
        &entry,
        source
            .replace("title() as shape string", "ticks() as shape number")
            .replace("text label", "text `${label}`"),
    )
    .unwrap();
    let compiled = contract::compile_path_collection_mapped(&entry).unwrap();
    crate::admit::admit_collection(&compiled).unwrap();
    let presented = compile_presented_app(dir, None, true).unwrap();
    let selected = select_session(&presented, &mut config, true, dir, &manifest.json).unwrap();
    assert!(selected.archive_plan.app_services.streams);
    let sources = host_sources(&selected, dir, false);
    assert!(sources
        .iter()
        .any(|p| p.ends_with("StreamFramePacer.swift")));
    assert!(!sources.iter().any(|p| p.ends_with("AppWorker.swift")));
    assert!(emit_links(&selected)
        .0
        .contains("exact_account_view_calls_pump_frame("));
}

#[test]
fn a_collection_refuses_a_malformed_update_manifest_before_linking() {
    let app = login_notes();
    let dir = app.path();
    fs::write(dir.join("delivery.json"), "{}").unwrap();
    let (plan, map, origin, _) = compile_mapped_app(None, dir, None).unwrap();
    assert!(origin.is_some());
    let error = crate::admit::check_macos_product(&plan, dir, Some(&map), true, false, true, true)
        .unwrap_err();
    let message = &error[0].message;
    assert!(
        message.contains("fix the signed root or delivery.json fields"),
        "{message}"
    );
    let build = compile_presented_app(dir, None, true).err().unwrap();
    assert!(build.to_string().contains(message), "{build}");
}

#[test]
fn only_the_local_actor_reads_its_own_bearer() {
    for (app, account, anchor) in [
        (login_notes(), false, "  resource login"),
        (account_app("controls"), true, "  resource wall"),
    ] {
        let dir = app.path();
        let manifest = dir.join("app.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        json["dataActor"] = serde_json::json!({"scope":"session-reset","sources":["statusCode"]});
        if !account {
            let notes = fs::read(root().join("apps/notes/release/app.json")).unwrap();
            json["auth"] =
                serde_json::from_slice::<serde_json::Value>(&notes).unwrap()["auth"].clone();
        }
        fs::write(manifest, json.to_string()).unwrap();
        let entry = dir.join("app.contract");
        let source = fs::read_to_string(&entry).unwrap();
        fs::write(
            entry,
            source.replace(
                anchor,
                &format!("  resource code = statusCode() as shape number\n{anchor}"),
            ),
        )
        .unwrap();
        fs::write(
            dir.join("app.ts"),
            r#"import { read } from "exact:secrets"
import { fetch } from "exact:http"
export const grants = "secret.keep chat.session\nnet.fetch https://chat.example.com"
export async function statusCode(): Promise<number> {
  const token = await read("chat.session")
  if (!token) return 401
  const response = await fetch("https://chat.example.com/me", {
    headers: { Authorization: "Bearer " + token }
  })
  return response.status
}
"#,
        )
        .unwrap();
        let (plan, map, _, selected) = compile_mapped_app(None, dir, None).unwrap();
        assert_eq!(selected.is_some(), account);
        let result = crate::admit::check_build_plan(&plan, dir, &map, true, account, true);
        if account {
            let errors = result.unwrap_err();
            assert!(
                errors[0].message.contains("account dataActor"),
                "{errors:?}"
            );
        } else {
            result.unwrap();
            let manifest = contract::Manifest::read(dir).unwrap();
            let refusal = admit_manifest(manifest, &plan, false, false, true, true)
                .err()
                .unwrap();
            assert!(refusal.contains("Omit host packs"), "{refusal}");
        }
    }
}

#[test]
fn a_served_collection_refuses_a_session_actor() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::write(dir.join("app.json"), r#"{"app":{"id":"org.example.products","name":"Products"},"dataActor":{"scope":"session-reset","sources":["count"]}}"#).unwrap();
    fs::write(
        dir.join("app.ts"),
        "export function count(): number { return 1 }",
    )
    .unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"type Product = { id: number }
source products() -> Product[]:
  url "https://products.example/items"
collection items: Product key id from products():
  order (id)
component Products:
  resource n = count() as shape number
  view:
    column:
      text n
      list virtualized=true height=240 estimated-item-height=48:
        for item in items:
          row height=48:
            text item.id
"#,
    )
    .unwrap();
    let failure = compile_presented_app(dir, None, false)
        .err()
        .expect("served actor admitted");
    assert!(
        failure
            .to_string()
            .contains("On macOS use an origin collection"),
        "{failure}"
    );
}
