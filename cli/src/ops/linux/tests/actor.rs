use super::super::{actor, api, compile};
use serde_json::{json, Value};
use std::path::Path;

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
        "app": { "id": "org.example.notes", "name": "Notes" },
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
    contract.replace("    column:\n", "    column:\n      text hello\n")
}

/// The features and the entry of the program that a build links for `app`.
fn program(app: &api::App, plan: &exact_plan::Plan) -> (Vec<&'static str>, String) {
    assert!(super::super::app_code::links(app, plan, false));
    super::super::app_code::app_code_host(app, plan, false).unwrap()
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

#[test]
fn what_cannot_stand_beside_the_client_is_named_with_the_remedy() {
    let why = |contract: &str, script: &str, more: Value| {
        let dir = app(contract, script, more);
        built(dir.path(), true).err().unwrap_or_default()
    };
    let updates = json!({ "host": { "linux": { "updates": { "mode": "nextLaunch" } } } });
    assert_eq!(
        why(APP, NOTES, updates),
        actor::refusal("`host.linux.updates`")
    );
    let drags = format!("{APP}      link href=\"/\" draggable=true dataTransfer=DataTransfer(text=\"Milk\") width=99 height=70:
        text \"Milk\"\n");
    assert_eq!(
        why(&drags, NOTES, json!({})),
        actor::refusal("drag and drop")
    );
    let policy = KEEPER.replace("secret.keep note", "secret.keep note user-presence");
    let why = why(APP, &policy, json!({}));
    assert!(why.contains("Remove the policy from its"), "{why}");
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
