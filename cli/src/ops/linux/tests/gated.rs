//! An app.ts function that only another platform's Contract calls.
use super::super::{api, app_code::tests::delivery, compile, debian_dependencies};
use crate::ops::windows;
use serde_json::{json, Value};

const ID: &str = "org.example.gate";

/// The page calls `phone` on iOS alone, and `MORE` and `SHOWN` are for every platform.
const APP: &str = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  MORE
  view:
    main:
      if page.platform == "ios":
        Phone()
      SHOWN
component Phone:
  resource label = phone() as shape string
  view:
    text label
"#;
const PHONE: &str = r#"import { isSupported } from '@exact/passkeys';
import { setAppBadge } from '@exact/notifications';
import { writeText } from '@exact/clipboard';
import { read } from 'exact:secrets';
export const grants = 'secret.keep login';
export async function phone(): Promise<string> {
  await setAppBadge({ count: 1 });
  await writeText({ text: 'x' });
  return String(await isSupported()) + await read('login');
}
"#;
const SHARED: &str = "export async function shared(): Promise<string> { return 'everywhere'; }\n";

fn app(more: &str, shown: &str, script: &str, rows: Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = json!({
        "app": { "id": ID, "name": "Gate" },
        "packages": ["@exact/passkeys", "@exact/notifications", "@exact/clipboard"],
        "grants": ["passkeys", "notifications.deliver", "clipboard.write"],
        "config": { "@exact/passkeys": { "passkeys.rpId": "example.com" } }
    });
    let rows = rows.as_object().unwrap().clone();
    manifest.as_object_mut().unwrap().extend(rows);
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.contract",
        &APP.replace("MORE", more).replace("SHOWN", shown),
    );
    write("app.ts", script);
    write("app.json", &manifest.to_string());
    if manifest.pointer("/host/linux/updates").is_some() {
        write("delivery.json", &delivery(ID));
    }
    dir
}

fn built(dir: &tempfile::TempDir) -> (api::App, exact_plan::Plan) {
    let release = api::delivery::Release {
        version: "1.0.0",
        build_number: None,
    };
    let (app, plan, _) = compile(dir.path(), false, Some(release)).unwrap();
    (app, plan)
}

const TITLE: &str = "resource title = shared() as shape string";

#[test]
fn a_desktop_runs_no_script_for_the_functions_of_another_platform() {
    let actor = json!({ "scope": "session-reset", "sources": ["phone"] });
    let updates = json!({ "linux": { "updates": { "mode": "nextLaunch" } } });
    for (rows, signed) in [
        (json!({}), false),
        (json!({ "dataActor": actor }), false),
        (json!({ "host": updates }), true),
        (json!({ "host": updates, "dataActor": actor }), true),
    ] {
        let dir = app("", "text \"hi\"", PHONE, rows.clone());
        let found = crate::run(&["check".into(), "linux".into()], dir.path()).findings;
        let refused: Vec<_> = found.iter().filter(|d| d.id == "check.finding").collect();
        assert!(refused.is_empty(), "{rows}: {refused:?}");
        let (app, plan) = built(&dir);
        assert!(app.payload.is_none() && app.data_actor.is_empty(), "{rows}");
        assert!(plan.modules.is_empty(), "{rows}");
        assert!(!debian_dependencies(&app, &plan, false).contains("libsecret"));
        if signed {
            let bytes = api::encode_update(&app, &plan).unwrap();
            api::delivery::package::decode(&bytes, app.provider(&plan), ID).unwrap();
        }
    }
    // A live window takes updates too.
    let live = json!({ "linux": { "updates": { "mode": "live", "slots": {} } } });
    let version = "type App = { version: string }\n";
    let dir = app(
        "resource app = exactDelivery() as shape App",
        "text app.version",
        PHONE,
        json!({ "host": live }),
    );
    let path = dir.path().join("app.contract");
    let page = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{version}{page}")).unwrap();
    let (app, plan) = built(&dir);
    assert_eq!(app.provider(&plan), api::Provider::Live);
}

#[test]
fn a_window_beside_packages_reads_no_secret_of_another_platform() {
    let kinds = "use clipboardKinds, ClipboardKinds from \"@exact/clipboard\"";
    let kind = "resource kinds = clipboardKinds() as shape ClipboardKinds";
    let remind = "use scheduleLocal from \"@exact/notifications\"";
    let action = "action remind:\n    scheduleLocal(id=\"r\", title=\"Read\")";
    let tools = exact_js_ts_build::Tools::resolve().is_ok();
    for (import, member, shown) in [
        (kinds, kind, "text (kinds.text ? \"yes\" : \"no\")"),
        (remind, action, "button \"Remind\" press=remind"),
    ] {
        for shared in [false, true] {
            if shared && !tools {
                continue;
            }
            // The grant alone asks for a store too.
            let granted = PHONE.replace("import { read } from 'exact:secrets';\n", "");
            let granted = granted.replace(" + await read('login')", "");
            let dir = match shared {
                false => app(member, shown, &granted, json!({})),
                true => app(
                    &format!("{TITLE}\n  {member}"),
                    &format!("text title\n      {shown}"),
                    &format!("{PHONE}{SHARED}"),
                    json!({}),
                ),
            };
            let path = dir.path().join("app.contract");
            let page = std::fs::read_to_string(&path).unwrap();
            std::fs::write(&path, format!("{import}\n{page}")).unwrap();
            let (app, plan) = built(&dir);
            let provider = app.provider(&plan);
            assert_eq!(provider, api::Provider::Providers, "{import} {shared}");
        }
    }
}

#[test]
fn a_windows_page_links_the_engine_only_for_its_own_functions() {
    let frame =
        r#"iframe src="https://example.com/map" sandbox="" aria-label="Map" width=100 height=40"#;
    for shown in ["text \"hi\"", frame] {
        let dir = app("", shown, PHONE, json!({}));
        let package = windows::compile(dir.path(), false).unwrap();
        assert!(!package.app.script, "{shown}");
        assert!(package.app.module.is_empty(), "{shown}");
        let found = crate::run(&["check".into(), "windows".into()], dir.path()).findings;
        let refused: Vec<_> = found.iter().filter(|d| d.id == "check.finding").collect();
        assert!(refused.is_empty(), "{shown}: {refused:?}");
    }
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let shown = format!("text title\n      {frame}");
        let dir = app(TITLE, &shown, &format!("{PHONE}{SHARED}"), json!({}));
        let package = windows::compile(dir.path(), false).unwrap();
        assert!(package.app.script && !package.app.module.is_empty());
    }
}

#[test]
fn the_client_keeps_only_the_functions_of_its_platform() {
    if let Err(error) = exact_js_ts_build::Tools::resolve() {
        eprintln!("Skipping the client without TypeScript tools: {error:?}");
        return;
    }
    let sources = json!({ "scope": "session-reset", "sources": ["phone", "shared"] });
    let script = format!("{PHONE}{SHARED}");
    let rows = json!({ "dataActor": sources });
    let dir = app(TITLE, "text title", &script, rows.clone());
    let (found, plan) = built(&dir);
    assert_eq!(found.data_actor, ["shared"]);
    assert_eq!(exact_core_plan::app_sources(&plan), ["shared"]);
    let package = api::encode(&found, &plan).unwrap();
    api::script::decode_actor(&package).unwrap();
    // A function that no platform's Contract calls is still a mistake.
    let stray = format!("{script}export function stray() {{ return 1; }}\n");
    let dir = app(TITLE, "text title", &stray, rows);
    let why = compile(dir.path(), true, None).err().unwrap();
    assert!(why.contains("stray"), "{why}");
}
