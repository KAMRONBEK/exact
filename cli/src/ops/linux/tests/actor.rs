use super::super::{actor, api, app_code::tests::delivery, compile};
use serde_json::{json, Value};
use std::path::Path;

const ID: &str = "org.example.notes";

const APP: &str = r#"routes nav:
  home "/"
component App:
  mutation saved as shape number
  action add:
    send saved = addNote("Milk")
  action leave:
    nav = reset(nav, path("home"))
  view:
    column:
      button "Add" press=add
      button "Sign out" press=leave
"#;
const NOTES: &str = "const store: string[] = [];
export function addNote(text: string): number { return store.push(text); }";
const KEEPER: &str = r#"import { write } from "exact:secrets";
export const grants = "secret.keep note";
export async function addNote(text: string): Promise<number> { await write("note", text); return 1; }"#;

fn app(contract: &str, script: &str, more: Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = json!({
        "app": { "id": ID, "name": "Notes" },
        "dataActor": { "scope": "session-reset", "sources": ["addNote"] }
    });
    let rows = manifest.as_object_mut().unwrap();
    rows.extend(more.as_object().unwrap().clone());
    rows.retain(|_, row| !row.is_null());
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write("app.contract", contract);
    write("app.ts", script);
    write("app.json", &manifest.to_string());
    dir
}

fn built(root: &Path, dev: bool) -> Result<(api::App, exact_plan::Plan), String> {
    let release = api::delivery::Release {
        version: "1.0.0",
        build_number: None,
    };
    let (app, plan, _) = compile(root, dev, (!dev).then_some(release))?;
    Ok((app, plan))
}

#[test]
fn an_app_that_keeps_a_client_gets_its_own_presenter() {
    let uniform = json!({ "renderer": "uniform" });
    for (script, more) in [(NOTES, json!({})), (KEEPER, json!({})), (NOTES, uniform)] {
        let dir = app(APP, script, more);
        for dev in [true, false] {
            let (app, plan) = built(dir.path(), dev).unwrap();
            assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
            assert_eq!(app.data_actor, ["addNote"]);
            let package = api::encode(&app, &plan).unwrap();
            api::script::decode_actor(&package).unwrap();
            let depends = super::super::debian_dependencies(&app, &plan, false);
            assert!(depends.contains("libsecret-1-0"), "{depends}");
            let ordinary = api::Provider::ScriptHttp;
            api::script::decode_sending::<false>(&package, ordinary).unwrap_err();
        }
    }
    let dir = app(APP, NOTES, json!({ "dataActor": null }));
    let (app, plan) = built(dir.path(), true).unwrap();
    assert_eq!(app.provider(&plan), api::Provider::Script);
    assert!(app.data_actor.is_empty());
}

const GREETER: &str = r#"use exact_app::Error;
#[derive(Default)]
struct Notes;
exact_app::export!(Notes: greeting; size);
fn size(text: &str) -> f64 { text.len() as f64 }
impl Notes {
    async fn greeting(&self) -> Result<String, Error> { Ok("Hi".into()) }
}
"#;

/// `APP` with a source for app.rs.
fn greeted(contract: &str) -> String {
    let resource = "  resource hello = greeting() as shape string else empty()\n  mutation saved";
    let contract = contract.replace("  mutation saved", resource);
    contract.replace(
        "      button \"Add\"",
        "      text hello\n      button \"Add\"",
    )
}

/// The features and the entry of the program that a build links for `app`.
fn program(app: &api::App, plan: &exact_plan::Plan) -> (Vec<&'static str>, String) {
    assert!(super::super::app_code::links(app, plan, false));
    super::super::app_code::app_code_host(app, plan, false).unwrap()
}

#[test]
fn an_actor_and_compiled_sources_share_the_linux_release_presenter() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app-library/suite/resource");
    let contract = greeted(APP).replace("greeting()", "greet(\"hi\")");
    for ext in ["rs", "c", "cpp", "zig", "lsr", "blood", "swift", "kt"] {
        let dir = app(&contract, NOTES, json!({}));
        let file = format!("app.{ext}");
        std::fs::copy(suite.join(&file), dir.path().join(&file)).unwrap();
        let (app, plan) = built(dir.path(), false).unwrap_or_else(|why| panic!("{file}: {why}"));
        assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
        assert_eq!(app.app_code.as_ref().unwrap().sources, ["greet"]);
        let package = api::encode(&app, &plan).unwrap();
        api::script::decode_actor(&package).unwrap();
        let (features, entry) = program(&app, &plan);
        assert_eq!(features, ["desktop-script-app-code", "script-actor"]);
        assert_eq!(entry, "exact_linux::desktop::script::actor::run()");
    }
}

#[test]
fn the_client_and_app_rs_each_answer_their_own_sources() {
    let sizing = r#"import { size } from "exact:app";
let total = 0;
export function addNote(text: string): number { return total += size(text); }"#;
    for script in [NOTES, KEEPER, sizing] {
        let dir = app(&greeted(APP), script, json!({}));
        std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
        for dev in [true, false] {
            let (app, plan) = built(dir.path(), dev).unwrap();
            assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
            assert_eq!(app.app_code.as_ref().unwrap().sources, ["greeting"]);
            let package = api::encode(&app, &plan).unwrap();
            api::script::decode_actor(&package).unwrap();
            let (features, entry) = program(&app, &plan);
            assert_eq!(features, ["desktop-script-app-code", "script-actor"]);
            assert_eq!(entry, "exact_linux::desktop::script::actor::run()");
        }
    }
    let both =
        json!({ "dataActor": { "scope": "session-reset", "sources": ["addNote", "greeting"] } });
    let dir = app(&greeted(APP), NOTES, both);
    std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
    let why = built(dir.path(), true).err().unwrap();
    assert!(
        why.contains("`greeting`") && why.contains("app.rs"),
        "{why}"
    );
}

fn collected(contract: &str) -> String {
    let contract = contract.replace(
        "component App:",
        "type Note = { id: string }
collection list: Note key id origin:
  order (id)
component App:",
    );
    contract.replace(
        "      button \"Add\"",
        "      list virtualized=true height=200 estimated-item-height=48:
        for n in list:
          row height=48:
            text n.id
      button \"Add\"",
    )
}

#[test]
fn the_client_keeps_its_window_beside_a_collection() {
    for script in [NOTES, KEEPER] {
        let dir = app(&collected(APP), script, json!({}));
        for dev in [true, false] {
            let (app, plan) = built(dir.path(), dev).unwrap();
            let provider = app.provider(&plan);
            assert_eq!(provider, api::Provider::OriginScriptActor);
            let package = api::encode(&app, &plan).unwrap();
            api::origin::decode_actor(&package).unwrap();
            api::origin::decode_sending(&package).map(drop).unwrap_err();
            let depends = super::super::debian_dependencies(&app, &plan, false);
            for needed in ["libsecret-1-0", "ca-certificates"] {
                assert!(depends.contains(needed), "{depends}");
            }
        }
    }
    let plain = app(&collected(APP), NOTES, json!({ "dataActor": null }));
    let (found, plan) = built(plain.path(), true).unwrap();
    assert_eq!(found.provider(&plan), api::Provider::OriginScript);

    let dir = app(&greeted(&collected(APP)), NOTES, json!({}));
    std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
    let (found, plan) = built(dir.path(), true).unwrap();
    assert_eq!(found.provider(&plan), api::Provider::OriginScriptActor);
    let package = api::encode(&found, &plan).unwrap();
    api::origin::decode_app_code::<false>(&package, true).unwrap();
    let (features, entry) = program(&found, &plan);
    assert!(features.contains(&"script-actor") && features.contains(&"origin"));
    let run = "exact_linux::desktop::app_code::run_origin::<false, true>(true)";
    assert_eq!(entry, run);
}

/// Build `contract` with an app.rs that uses two services, and with one that uses none.
fn links_services(contract: &str) {
    let used = r#"{
        exact_app::sleep(std::time::Duration::from_millis(1)).await;
        Ok(format!("{:?}", exact_app::life::state()))
    }"#;
    let code = GREETER.replace(r#"{ Ok("Hi".into()) }"#, used);
    let linked = ["app-code-life", "app-code-timers"];
    for (code, services, needs) in [
        (GREETER, &[][..], &[][..]),
        (&code, &["timers", "life"], &linked),
    ] {
        let dir = app(contract, NOTES, json!({}));
        std::fs::write(dir.path().join("app.rs"), code).unwrap();
        let (app, plan) = built(dir.path(), true).unwrap();
        assert_eq!(app.app_code.as_ref().unwrap().services, services);
        let (features, _) = program(&app, &plan);
        let found: Vec<_> = features
            .into_iter()
            .filter(|f| linked.contains(f))
            .collect();
        assert_eq!(found, needs);
    }
}

#[test]
fn the_host_of_the_client_links_the_services_of_app_rs() {
    links_services(&greeted(APP));
}

#[test]
fn the_host_of_the_client_beside_a_collection_links_the_services_of_app_rs() {
    links_services(&greeted(&collected(APP)));
}

/// A build links what an installed presenter must have.
#[test]
fn the_host_of_app_rs_beside_the_client_has_the_parts_of_the_window() {
    let pane = APP.replace(
        "    column:\n",
        "    row:\n      aside toolbarPlacement=\"sidebar\" aria-label=\"Places\":\n        text \"Places\"\n",
    );
    let turned = collected(APP)
        .replace("component App:", "type Screen = { orientationAngle: number }\ncomponent App:\n  resource screen = exactViewport() as shape Screen")
        .replace("    column:\n", "    column:\n      text `${screen.orientationAngle}`\n");
    for (contract, parts) in [
        (APP.to_owned(), &[][..]),
        (pane, &["custom-sidebar"]),
        (turned, &["orientation"]),
    ] {
        let plain = app(&contract, NOTES, json!({}));
        let (installed, plan) = built(plain.path(), true).unwrap();
        let needs = super::super::parts(&installed, &plan);
        let needs: Vec<_> = needs.iter().map(super::super::feature).collect();
        assert_eq!(needs, parts);

        let dir = app(&greeted(&contract), NOTES, json!({}));
        std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
        let (linked, plan) = built(dir.path(), true).unwrap();
        let (features, _) = program(&linked, &plan);
        let named = ["custom-sidebar", "orientation"];
        let found: Vec<_> = features.into_iter().filter(|f| named.contains(f)).collect();
        assert_eq!(found, parts);
    }
}

/// `contract` with `names` of `package`, which `state` reads.
fn using(contract: &str, package: &str, names: &str, state: &str) -> String {
    let source = format!("use {names} from \"{package}\"\n{contract}");
    source.replacen(
        "  mutation saved",
        &format!("  {state}\n  mutation saved"),
        1,
    )
}

#[test]
fn the_client_shares_its_window_with_packages() {
    let near = "resource near = nearbyServices(type=\"_speaker._tcp\") as shape NearbyServices";
    let kinds = "resource kinds = clipboardKinds() as shape ClipboardKinds";
    let icon = "resource icon = appIcon() as shape AppIcon";
    let badge = APP.replace("    send saved", "    setAppBadge(count=1)\n    send saved");
    let network = "nearbyServices, NearbyServices";
    let clipboard = "clipboardKinds, ClipboardKinds";
    let sent = using(APP, "@exact/clipboard", clipboard, kinds);
    for (contract, package) in [
        (
            using(APP, "@exact/local-network", network, near),
            "@exact/local-network",
        ),
        (
            using(APP, "@exact/app-icon", "appIcon, AppIcon", icon),
            "@exact/app-icon",
        ),
        (collected(&sent), "@exact/clipboard"),
        (greeted(&sent), "@exact/clipboard"),
        (sent, "@exact/clipboard"),
        (
            format!("use setAppBadge from \"@exact/notifications\"\n{badge}"),
            "@exact/notifications",
        ),
    ] {
        let grants = match package {
            "@exact/local-network" => vec!["net.dns-sd _speaker._tcp"],
            "@exact/notifications" => vec!["notifications.deliver"],
            _ => Vec::new(),
        };
        let more = json!({ "packages": [package], "grants": grants });
        let dir = app(&contract, KEEPER, more);
        if contract.contains("greeting()") {
            std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
        }
        let (app, plan) = built(dir.path(), true).unwrap_or_else(|why| panic!("{package}: {why}"));
        assert_eq!(app.provider(&plan), api::Provider::Providers, "{package}");
        assert_eq!(app.data_actor, ["addNote"], "{package}");
        super::super::tests::open(&app, &plan, dir.path()).unwrap();
        let (features, lock) = super::super::providers::linked_for(dir.path(), &app, &plan);
        assert!(features.contains("script-actor"), "{features}");
        assert!(lock.contains("actor-"), "{lock}");
        let depends = super::super::debian_dependencies(&app, &plan, false);
        assert!(depends.contains("libsecret-1-0"), "{depends}");
    }
}

const CARD: &str = r#"      link href="/" draggable=true dataTransfer=DataTransfer(text="Milk") width=99 height=70:
        text "Milk"
"#;

#[test]
fn a_drag_beside_the_client_needs_a_part_of_its_presenter() {
    let parts = |contract: &str| {
        let dir = app(contract, NOTES, json!({}));
        let (app, plan) = built(dir.path(), true).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
        api::script::decode_actor(&api::encode(&app, &plan).unwrap()).unwrap();
        super::super::parts(&app, &plan)
    };
    let drags = (api::TRANSFERS, api::TRANSFERS_REPAIR);
    assert!(!parts(APP).contains(&drags));
    assert!(parts(&format!("{APP}{CARD}")).contains(&drags));
    // A link drags what app.ts saved, with its grant.
    let file = CARD.replace(
        r#"text="Milk""#,
        r#"files=["app:/data/list.txt"], names=["List.txt"]"#,
    );
    let granted = KEEPER.replace(
        "\"secret.keep note\"",
        "`secret.keep note\nfs.read app:/data`",
    );
    for (script, line) in [(KEEPER, None), (&granted, Some("fs.read app:/data"))] {
        let dir = app(&format!("{APP}{file}"), script, json!({}));
        match built(dir.path(), true) {
            Ok((app, _)) => assert_eq!(Some(app.drag_reads.as_str()), line),
            Err(why) => assert!(line.is_none() && why.contains("fs.read app:/data"), "{why}"),
        }
    }
}

#[test]
fn signed_updates_carry_the_client_alone_and_beside_app_rs() {
    use super::super::app_code;
    use api::delivery::package;
    let updates = json!({ "host": { "linux": { "updates": { "mode": "nextLaunch" } } } });
    for code in [false, true] {
        let contract = if code { greeted(APP) } else { APP.into() };
        let dir = app(&contract, KEEPER, updates.clone());
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("delivery.json", &delivery(ID));
        if code {
            write("app.rs", GREETER);
        }
        let (app, plan) = built(dir.path(), false).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
        assert_eq!(app_code::links(&app, &plan, true), code);
        if code {
            let (features, entry) = app_code::app_code_host(&app, &plan, true).unwrap();
            let linked = ["desktop-script-app-code", "script-actor", "signed-network"];
            assert_eq!(features, linked);
            assert!(entry.contains("updates::run_installed"), "{entry}");
        } else {
            let (runner, _, needs) = super::super::presenter(&app, &plan, true);
            assert_eq!(runner, "exact-linux-updates");
            assert!(needs.contains(&(api::CLIENT, api::CLIENT_REPAIR)));
        }
        let bytes = api::encode_update(&app, &plan).unwrap();
        package::decode(&bytes, api::Provider::ScriptActor, ID).unwrap();
    }
}

#[test]
fn a_document_store_and_the_client_each_answer_their_own_sources() {
    let fieldbook = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/fieldbook");
    let read = |name: &str| std::fs::read_to_string(fieldbook.join(name)).unwrap();
    let contract = read("app.contract");
    let manifest: Value = serde_json::from_str(&read("app.json")).unwrap();
    let store = &manifest["host"]["linux"]["store"];
    let script = read("app.ts");
    let build_with = |script: &str, source: Option<&str>, code: bool, updates: bool| {
        let mut more = json!({
            "host": { "linux": { "store": store } },
            "dataActor": source.map(|name| json!({ "scope": "session-reset", "sources": [name] }))
        });
        if updates {
            more["host"]["linux"]["updates"] = json!({ "mode": "nextLaunch" });
        }
        let contract = if code {
            let resource =
                "  resource hello = greeting() as shape string else empty()\n  mutation saved";
            contract.replacen("  mutation saved", resource, 1)
        } else {
            contract.clone()
        };
        let dir = app(&contract, script, more);
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("store.rs", &read("store.rs"));
        write("writing.ts", &read("writing.ts"));
        write("delivery.json", &delivery(ID));
        if code {
            write("app.rs", GREETER);
        }
        built(dir.path(), false)
    };
    let build_as = |source: Option<&str>, code, updates| build_with(&script, source, code, updates);
    let build = |source: &str, code: bool| build_as(Some(source), code, false);
    for code in [false, true] {
        let (app, plan) = build("writingStats", code).unwrap();
        assert_eq!(app.provider(&plan).base(), api::Provider::Documents);
        assert_eq!(app.app_code.is_some(), code);
        let needs = super::super::parts(&app, &plan);
        assert!(needs.contains(&(api::CLIENT, api::CLIENT_REPAIR)));
        if code {
            let (features, _) = program(&app, &plan);
            assert!(features.contains(&"script-actor"), "{features:?}");
        }
    }
    let why = build("saveNote", false).err().unwrap();
    assert!(why.contains("which the document store answers"), "{why}");
    for (source, code) in [
        (Some("writingStats"), false),
        (Some("writingStats"), true),
        (None, true),
        (None, false),
    ] {
        let why = build_as(source, code, true).err().unwrap();
        let repair = "Remove `host.linux.store` or `host.linux.updates`";
        assert!(why.contains(repair), "{source:?} {code}: {why}");
    }
    let asks = "import { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\n";
    let ask = "= (...text) => { fetch(\"https://a.test/\", {}); return analyze(...text); };";
    let sends = format!("{asks}{}", script.replace("= analyze;", ask));
    let why = build_with(&sends, None, false, false).err().unwrap();
    let repair =
        "Beside a document store or native modules, name the functions of app.ts in `dataActor`";
    assert!(why.contains(repair), "{why}");
    build_with(&sends, Some("writingStats"), false, false).unwrap();
}

#[test]
fn what_cannot_stand_beside_the_client_is_named_with_the_remedy() {
    let why = |contract: &str, script: &str, more: Value| {
        let dir = app(contract, script, more);
        built(dir.path(), true).err().unwrap_or_default()
    };
    let live = json!({ "host": { "linux": { "updates": { "mode": "live", "slots": {} } } } });
    let dir = app(APP, NOTES, live);
    std::fs::write(dir.path().join("delivery.json"), delivery(ID)).unwrap();
    let refused = built(dir.path(), false).err().unwrap();
    assert!(refused.contains("Use mode nextLaunch"), "{refused}");
    let dragged = greeted(&format!("{APP}{CARD}"));
    let dir = app(&dragged, NOTES, json!({}));
    std::fs::write(dir.path().join("app.rs"), GREETER).unwrap();
    let refused = built(dir.path(), true).err().unwrap();
    assert!(refused.contains("compiled app code"), "{refused}");
    let module = json!({ "rust": { "module": { "package": "sample-logic" } } });
    assert_eq!(why(APP, NOTES, module), actor::refusal("`rust.module`"));
    let policy = KEEPER.replace("secret.keep note", "secret.keep note user-presence");
    let why = why(APP, &policy, json!({}));
    assert!(why.contains("Remove the policy from its"), "{why}");
}

/// A release of `source` that takes signed updates at the `next` launch, or else while it runs,
/// without a client.
fn updated(source: &str, next: bool, more: Value) -> Result<(), String> {
    let mut rows = more;
    let updates = match next {
        true => json!({ "mode": "nextLaunch" }),
        false => json!({ "mode": "live", "slots": {} }),
    };
    rows["host"] = json!({ "linux": { "updates": updates } });
    if !next {
        rows["dataActor"] = Value::Null;
    }
    let dir = app(source, NOTES, rows);
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write("delivery.json", &delivery(ID));
    if !source.contains("addNote") {
        std::fs::remove_file(dir.path().join("app.ts")).unwrap();
    }
    if source.contains("greeting()") {
        write("app.rs", GREETER);
    }
    built(dir.path(), false).map(drop)
}

#[test]
fn a_refusal_in_a_live_window_names_what_the_client_may_have() {
    let drag = CARD.replace("      ", "");
    let drag = drag.trim_end().replace("\n", "\n      ");
    for (action, view) in [
        ("close()", r#"button "Hide" press=run -exact-menu="status""#),
        (
            "seen = \"more\"",
            r#"view popover="auto" id="more" role="dialog" aria-label="More":
        button "Hide" popovertarget="more" popovertargetaction="hide"
      button "More" popovertarget="more""#,
        ),
        (
            "showPopover(\"more\")",
            r#"view popover="auto" id="more" role="menu" aria-label="More":
        button "One" role="menuitem"
      button "More" press=run"#,
        ),
        ("removeAllRanges()", r#"button "Clear" press=run"#),
        (
            "seen = \"down\"",
            "view width=90 height=90 pointerdown=run:\n        text seen",
        ),
        ("seen = \"still\"", &drag),
    ] {
        let page = |first: &str, last: &str| {
            format!("{first}  state seen = \"\"\n  action run:\n    {action}\n{last}      {view}\n")
        };
        let live = page(
            "type App = { version: string }\ncomponent App:\n  resource app = exactDelivery() as shape App\n",
            "  view:\n    column:\n      text app.version\n",
        );
        let refused = updated(&live, false, json!({})).expect_err(&live);
        assert!(refused.contains("signed updates"), "{live}\n{refused}");
        assert!(refused.contains("`dataActor`"), "{live}\n{refused}");
        let kept = page(
            "component App:\n  mutation saved as shape number\n  action add:\n    send saved = addNote(\"Milk\")\n",
            "  view:\n    column:\n      button \"Add\" press=add\n",
        );
        updated(&kept, true, json!({})).unwrap_or_else(|why| panic!("{kept}\n{why}"));
    }
}

#[test]
fn signed_updates_keep_streams_links_and_context_menus_beside_app_code() {
    let stream = format!("source feed() -> string:\n  url \"https://example.com/feed\"\n{}", APP.replace(
        "  mutation saved",
        "  resource event = feed() as shape string else empty()\n  action record:\n    nav = reset(nav, path(\"home\"))\n  mutation saved",
    ));
    let rows = json!({ "event_streams": { "event": { "on_event": "record" } } });
    let opens = APP.replace(
        "    send saved",
        "    openURL(\"https://example.com/\")\n    send saved",
    );
    let asks = APP.replace("    column:", "    column contextmenu=add:");
    for (source, rows) in [(stream, rows), (opens, json!({})), (asks, json!({}))] {
        updated(&source, true, rows.clone()).unwrap();
        // Compiled code opens the same windows without a client.
        let mut rows = rows;
        rows["dataActor"] = Value::Null;
        updated(&greeted(&source), true, rows).unwrap();
    }
}

#[test]
fn signed_updates_refuse_a_canvas_that_rust_draws() {
    let canvas = APP.replace(
        "    column:\n",
        "    column:\n      canvas surface=meter width=100 height=40\n",
    );
    let surfaces = json!({ "surfaces": { "meter": "meter::Meter" } });
    let plain = json!({ "surfaces": { "meter": "meter::Meter" }, "dataActor": null });
    let page =
        "component App:\n  view:\n    column:\n      canvas surface=meter width=100 height=40\n";
    for (source, rows) in [(canvas.as_str(), surfaces), (page, plain)] {
        let refused = updated(source, true, rows).expect_err("the update has no surface.so");
        assert!(refused.contains("signed updates"), "{refused}");
        assert!(refused.contains("canvas"), "{refused}");
    }
    // An installed app also refuses an update that names one.
    let named = json!({ "surfaces": { "meter": "meter::Meter" }, "dataActor": null });
    let dir = app(page, NOTES, named);
    std::fs::remove_file(dir.path().join("app.ts")).unwrap();
    let (drawn, plan) = built(dir.path(), false).unwrap();
    assert!(drawn.surfaces.is_some());
    let update = api::encode_update(&drawn, &plan).unwrap();
    let opened = api::delivery::package::decode(&update, api::Provider::Plain, ID);
    assert_eq!(opened.map(drop).unwrap_err(), api::surfaces::REFUSAL);
}

#[test]
fn kept_secrets_need_the_client_in_each_kind_of_build() {
    let check = |more: Value, release: bool| {
        let dir = app(APP, KEEPER, more);
        let mut args = vec!["check".to_owned(), "linux".into()];
        args.extend(release.then(|| "--release".into()));
        let found = crate::run(&args, dir.path()).findings;
        found.into_iter().map(|d| d.message).collect::<Vec<_>>()
    };
    // Another system refuses a release build before it reads the app.
    let releases = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    for release in [false, true].into_iter().filter(|r| !r || releases) {
        assert_eq!(check(json!({}), release), Vec::<String>::new());
        let refused = check(json!({ "dataActor": null }), release);
        let remedy = "name the sources that use the secret in `dataActor`";
        assert!(
            refused.iter().any(|why| why.contains(remedy)),
            "{refused:?}"
        );
    }
}
