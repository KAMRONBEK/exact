//! Contract calls to native module sources and sends.

const HEAD: &str = "use getCurrentPosition, geolocationStatus, GeolocationPosition, GeolocationStatus from \"@exact/geolocation\"\n";

fn locate(call: &str) -> String {
    format!(
        "component App\n  mutation located as shape GeolocationPosition\n  action locate\n    send located = {call}\n  view\n    button press=locate\n      text \"go\"\n"
    )
}

#[test]
fn fmt_keeps_a_dotted_keyword_tight() {
    let src = format!(
        "{HEAD}{}",
        locate("getCurrentPosition(maximumAge=600000, apple.desiredAccuracy=\"threeKilometers\")")
    );
    let out = contract_syntax::fmt::format(&src).unwrap();
    assert!(
        out.contains("apple.desiredAccuracy=\"threeKilometers\""),
        "{out}"
    );
}

fn bell_app(name: &str) -> crate::diagnostics::App {
    let app = crate::diagnostics::App::new(name);
    app.write(
        "app.json",
        r#"{"app":{"id":"com.example.reader","name":"Reader"},"packages":{"@fixture/bell":{}}}"#,
    );
    app.write(
        "node_modules/@fixture/bell/package.json",
        include_str!("../bell/package.json"),
    );
    app.write(
        "node_modules/@fixture/bell/exact.json",
        include_str!("../bell/exact.json"),
    );
    for (path, contents) in [
        ("apple/exact.json", include_str!("../bell/apple/exact.json")),
        ("web/exact.json", include_str!("../bell/web/exact.json")),
        ("apple/Bell.swift", include_str!("../bell/apple/Bell.swift")),
        ("web/index.js", include_str!("../bell/web/index.js")),
    ] {
        app.write(&format!("node_modules/@fixture/bell/{path}"), contents);
    }
    app
}

#[test]
fn only_a_used_module_name_consumes_the_fetch_grant() {
    let app = bell_app("bell-fetch");
    let path = app.write(
        "app.contract",
        r#"use bellStatus, BellStatus from "@fixture/bell"
component App:
  resource bell = bellStatus() as shape BellStatus else empty()
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#,
    );
    app.write(
        "app.ts",
        r#"export const grants = "net.fetch https://api.example.test";
export function probe() { return typeof fetch; }"#,
    );
    for (name, warnings) in [("bellStatus", 0), ("ring", 1)] {
        let mut interface: serde_json::Value =
            serde_json::from_str(include_str!("../bell/exact.json")).unwrap();
        let row = interface["names"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["source"] == name || row["send"] == name)
            .unwrap();
        row["grants"] = serde_json::json!(["net.fetch"]);
        app.write(
            "node_modules/@fixture/bell/exact.json",
            &interface.to_string(),
        );
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert_eq!(
            report
                .diagnostics
                .iter()
                .filter(|d| d.error.id == "grant-stateless-fetch")
                .count(),
            warnings,
            "{name}"
        );
    }
    app.write("http.ts", r#"export { fetch } from "exact:http";"#);
    for module in ["exact:http", "./http"] {
        app.write(
            "app.ts",
            &format!(
                r#"export const grants = "net.fetch https://api.example.test";
import {{ fetch }} from "{module}";
export function probe() {{ return typeof fetch; }}"#
            ),
        );
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert!(
            !report
                .diagnostics
                .iter()
                .any(|d| d.error.id == "grant-stateless-fetch"),
            "{module}"
        );
    }
}

#[test]
fn module_call_repairs_use_the_local_alias() {
    let app = bell_app("bell-alias");
    for (body, id, repair) in [
        (
            "resource last = chime(tag=\"hello\") as shape BellStatus",
            "contract-module-kind",
            "send m = chime(…)",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = chime(tag=\"hello\")",
            "contract-module-answers",
            "`chime(…)`",
        ),
        (
            "mutation last as shape BellStatus\n  action go\n    send last = checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
        (
            "action go\n    checkBell()",
            "contract-module-kind",
            "resource r = checkBell(…)",
        ),
    ] {
        let src=format!("use bellStatus as checkBell, ring as chime, BellStatus from \"@fixture/bell\"\ncomponent App\n  {body}\n  view\n    text \"hello\"\n");
        let path = app.write("app.contract", &src);
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, id, "{error:?}");
        assert!(error.message.contains(repair), "{error:?}");
    }
}

#[test]
fn android_refuses_the_http_import_through_a_relative_module() {
    let app = crate::diagnostics::App::new("android-http");
    let path = app.write(
        "app.contract",
        r#"component App:
  mutation saved as shape string
  action persist:
    send saved = save()
  view:
    button "Save" press=persist
"#,
    );
    app.write("api.ts", r#"export { fetch } from "exact:http";"#);
    let mut session = contract::CompileSession::default();
    for spec in ["exact:http", "./api"] {
        app.write(
            "app.ts",
            &format!(
                r#"import {{ fetch }} from "{spec}";
export const grants = "net.fetch https://api.example.test";
export function save() {{ return fetch("https://api.example.test", "POST"); }}"#
            ),
        );
        for host in ["ios", "macos", "android"] {
            let result = session.check_target(&path, Some(host), &mut Default::default());
            if host == "android" {
                let errors = result.err().expect("Android has no HTTP transport");
                assert!(
                    errors
                        .iter()
                        .any(|e| e.id == "contract-module-target-unsupported"
                            && e.message.contains("exact:http")),
                    "{errors:?}"
                );
            } else {
                assert!(result.is_ok(), "{host}: {:?}", result.err());
            }
        }
    }
}

#[test]
fn only_a_read_can_be_a_one_shot_module_resource() {
    let app = crate::diagnostics::App::new("module-read");
    app.write(
        "app.json",
        r#"{"app":{"id":"sample.cards","name":"Cards"},"packages":["local/item-code","local/cards"]}"#,
    );
    app.write(
        "modules/item-code/module.contract",
        "module:\n  async normalize(value: string) -> string\n",
    );
    app.write(
        "modules/cards/module.contract",
        r#"type SearchPage = { title: string }
module:
  read searchCards(deckID: string, query: string, offset: number) -> SearchPage
  present pickDeck() -> string
"#,
    );
    let compile = |body: &str| {
        let path = app.write(
            "app.contract",
            &format!(
                r#"use normalize from "local/item-code"
use searchCards, SearchPage, pickDeck from "local/cards"
component App:
  state deckID = "birds"
  state query = "red"
  state offset = 0
  {body}
  view:
    text query
"#
            ),
        );
        contract::compile_path(&path)
    };
    let read = "searchCards(deckID=deckID, query=query, offset=offset)";
    let resource = format!("resource page = {read} as shape SearchPage");
    let send =
        "mutation code as shape string\n  action submit:\n    send code = normalize(value=query)";
    let plan = compile(&format!("{resource}\n  {send}")).unwrap();
    let search = plan
        .modules
        .iter()
        .find(|m| plan.str(m.declared) == "searchCards")
        .unwrap();
    assert!(!search.send && !search.live);
    assert_eq!(plan.resources[0].args.len, 1);
    for (body, id, repair) in [
        (
            "resource code = normalize(value=query) as shape string".into(),
            "contract-module-kind",
            "send m = normalize",
        ),
        (
            "resource deck = pickDeck() as shape string".into(),
            "contract-module-kind",
            "send m = pickDeck",
        ),
        (
            format!("mutation page as shape SearchPage\n  action submit:\n    send page = {read}"),
            "contract-module-kind",
            "resource r = searchCards",
        ),
        (
            format!("action submit:\n    {read}"),
            "contract-module-kind",
            "resource r = searchCards",
        ),
        (
            resource.replace("SearchPage", "string"),
            "contract-module-answers",
            "SearchPage",
        ),
        (
            resource.replace(", offset=offset", ""),
            "contract-module-argument",
            "offset",
        ),
        (
            resource.replace(read, "searchCards(deckID, query, offset)"),
            "contract-module-positional",
            "name=value",
        ),
    ] {
        let error = compile(&body).unwrap_err();
        assert_eq!(error.id, id, "{body}: {error:?}");
        assert!(error.message.contains(repair), "{body}: {error:?}");
    }
    app.write(
        "app.ts",
        r#"export {searchCards as search} from "local/cards";"#,
    );
    let error = compile(&resource).unwrap_err();
    assert_eq!(error.id, "contract-module-kind");
    assert!(error.message.contains("searchCards") && error.message.contains("resource"));
}

/// Compiles an app whose local module has one read and one call.
fn typescript_beside_a_read(
    name: &str,
    source: &str,
    files: &[(&str, &str)],
) -> Result<(), String> {
    let app = crate::diagnostics::App::new(name);
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    app.write(
        "modules/cards/module.contract",
        "module:\n  read lookup(key: string) -> string\n  async save(key: string) -> string\n",
    );
    for (path, text) in files {
        app.write(path, text);
    }
    let entry = app.write(
        "app.contract",
        &format!("component App:\n  resource result = {source}(\"a\") as shape string\n  view:\n    text result\n"),
    );
    match contract::compile_path(&entry) {
        Ok(plan) => {
            assert!(plan
                .modules
                .iter()
                .all(|m| plan.str(m.declared) != "lookup"));
            Ok(())
        }
        Err(error) => {
            assert_eq!(error.id, "contract-module-kind", "{error:?}");
            Err(error.message)
        }
    }
}

const READ_IN_TYPESCRIPT: &str = "Use `lookup` from `local/cards` as a Contract resource. TypeScript can call only `async` and `present` operations.";

#[test]
fn a_namespace_import_refuses_only_the_read_it_reaches() {
    let app = |body: &str| {
        let text = format!(
            "import * as cards from \"local/cards\";\nexport async function run(key:string) {{ {body} }}\n"
        );
        typescript_beside_a_read("module-namespace", "run", &[("app.ts", &text)])
    };
    app("return cards.save({key});").unwrap();
    for body in [
        "return cards.lookup({key});",
        "return cards[\"lookup\"]({key});",
        "const {lookup} = cards; return lookup({key});",
    ] {
        assert_eq!(app(body).unwrap_err(), READ_IN_TYPESCRIPT, "{body}");
    }
    // A parameter hides the namespace.
    app("const f = (cards:{lookup:string}) => cards.lookup; return f({lookup:key});").unwrap();
}

#[test]
fn an_export_star_refuses_only_the_read_it_reaches() {
    let app = |helper: &str, text: &str| {
        typescript_beside_a_read(
            "module-star",
            "run",
            &[("helper.ts", helper), ("app.ts", text)],
        )
    };
    let star = "export * from \"local/cards\";";
    let call = |name: &str| {
        format!("import {{{name}}} from \"./helper\";\nexport async function run(key:string) {{ return {name}({{key}}); }}")
    };
    app(star, &call("save")).unwrap();
    assert_eq!(app(star, &call("lookup")).unwrap_err(), READ_IN_TYPESCRIPT);
    let namespace = "import * as helper from \"./helper\";\nexport async function run(key:string) { return helper.lookup({key}); }";
    assert_eq!(app(star, namespace).unwrap_err(), READ_IN_TYPESCRIPT);
    // The helper's own export wins over the star.
    let own = format!("{star}\nexport function lookup(row:{{key:string}}) {{ return row.key; }}");
    app(&own, &call("lookup")).unwrap();
    // Contract can also ask `app.ts` for a name that only its star supplies.
    let run = "export async function run(key:string) { return key; }";
    let text = format!("{star}\n{run}");
    app("", &text).unwrap();
    let error = typescript_beside_a_read("module-star", "lookup", &[("app.ts", &text)]);
    assert_eq!(error.unwrap_err(), READ_IN_TYPESCRIPT);
}

#[test]
fn a_saved_read_must_still_select_a_read_before_linking() {
    use exact_module_schema::{local, Target};
    let app = crate::diagnostics::App::new("module-stale-read");
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    let entry = app.write(
        "app.contract",
        "use lookup from \"local/cards\"\ncomponent App:\n  resource result = lookup() as shape string\n  view:\n    text result\n",
    );
    let declare = |member| {
        app.write(
            "modules/cards/module.contract",
            &format!("module:\n  {member}\n"),
        );
    };
    declare("read lookup() -> string");
    let plan = contract::compile_path(&entry).unwrap();
    let expect_stale = |why: String| {
        assert!(
            why.contains("local/cards.lookup") && why.contains("Recompile"),
            "{why}"
        );
    };
    for (target, file) in [
        (Target::Linux, "linux/lib.rs"),
        (Target::Android, "android/Cards.kt"),
        (Target::Web, "web/index.mjs"),
    ] {
        app.write(&format!("modules/cards/{file}"), "// provider");
        declare("read lookup() -> string");
        local::inspect(&app.0, &plan, target).unwrap();
        for member in [
            "async lookup() -> string",
            "read other() -> string",
            "stream lookup: string latest-value",
            "value lookup: string",
        ] {
            declare(member);
            let schema = local::interface(&app.0, "local/cards").unwrap();
            expect_stale(local::check_operation_modes(&plan, &schema).unwrap_err());
            expect_stale(local::inspect(&app.0, &plan, target).unwrap_err());
        }
    }
}

#[test]
fn stream_options_are_named_and_checked_before_target_admission() {
    let app = crate::diagnostics::App::new("stream-keys");
    app.write(
        "app.json",
        r#"{"app":{"id":"test.deck","name":"Deck"},"packages":["local/meter"]}"#,
    );
    app.write(
        "modules/meter/web/index.mjs",
        "export function observeDeck() {}",
    );
    app.write(
        "modules/meter/module.contract",
        "type DeckPage = { title: string }
module:
  stream observeDeck(deckID: string, search: string, sort: string): DeckPage latest-value",
    );
    let source = r#"use observeDeck, DeckPage from "local/meter"
component App:
  state visible = true
  state deckID = "birds"
  state search = "red"
  state sort = "title"
  resource page = observeDeck(deckID=deckID, search=search, sort=sort) when visible as shape DeckPage else empty()
  view:
    text page.title
"#;
    let path = app.write("app.contract", source);
    let plan = contract::compile_path(&path).unwrap();
    assert!(plan.modules[0].live);
    assert_eq!(plan.resources[0].args.len, 1);
    let wire: serde_json::Value =
        serde_json::from_str(plan.str(plan.modules[0].substitute)).unwrap();
    assert_eq!(wire["schemaWire"]["sort"]["wire"]["kind"], "string");
    assert_eq!(wire["stream"]["kind"], "latest-value");
    let mut session = contract::CompileSession::default();
    for host in ["ios", "macos", "android", "web", "linux"] {
        let errors = session
            .check_target(&path, Some(host), &mut Default::default())
            .err()
            .unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.id == "contract-module-target-unsupported"
                    && e.message.contains("observeDeck")
                    && e.message.contains("read")
                    && e.message.contains(host)),
            "{host}: {errors:?}"
        );
    }
    for (args, id, repair) in [
        (
            "deckID=deckID, search=search",
            "contract-module-argument",
            "sort",
        ),
        (
            "deckID, search, sort",
            "contract-module-positional",
            "name=value",
        ),
    ] {
        app.write(
            "app.contract",
            &source.replace("deckID=deckID, search=search, sort=sort", args),
        );
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, id, "{error:?}");
        assert!(error.message.contains(repair), "{error:?}");
    }
    for (key, clause) in [
        (
            "cursor ?? sort",
            "pages cursor: string next row => some(row.title) limit 3",
        ),
        ("id", "for id in [sort] key=id"),
    ] {
        let aggregate = source
            .replace(
                "sort=sort) when visible as shape DeckPage else empty()",
                &format!("sort={key}) {clause} as shape DeckPage"),
            )
            .replace("page.title", "page.length");
        app.write("app.contract", &aggregate);
        let error = contract::compile_path(&path).unwrap_err();
        assert_eq!(error.id, "contract-module-kind", "{error:?}");
        assert!(error.message.contains("observeDeck") && error.message.contains("read"));
    }
}

#[test]
fn a_package_stream_answers_no_page_or_list_member() {
    let app = crate::diagnostics::App::new("package-stream-clauses");
    app.write(
        "app.json",
        r#"{"app":{"id":"test.level","name":"Level"},"packages":["@exact/media"],"grants":["media.microphone"],"apple":{"permissions":{"NSMicrophoneUsageDescription":"Show the input level."}},"permissions":{"android.permission.RECORD_AUDIO":"Show the input level."}}"#,
    );
    let source = r#"use audioLevel from "@exact/media"
component App:
  resource level = audioLevel() CLAUSE as shape number
  view:
    text `${level}`
"#;
    for host in ["ios", "macos", "android"] {
        for (clause, refused) in [
            ("", false),
            ("for id in [1, 2] key=id", true),
            ("pages cursor: number next row => none limit 3", true),
        ] {
            let mut app_source = source.replace("CLAUSE", clause);
            if refused {
                app_source = app_source.replace("${level}", "${level.length}");
            }
            let path = app.write("app.contract", &app_source);
            let checked = contract::CompileSession::default().check_target(
                &path,
                Some(host),
                &mut Default::default(),
            );
            let errors = checked.err().unwrap_or_default();
            assert_eq!(!errors.is_empty(), refused, "{host} {clause}: {errors:?}");
            assert!(
                errors
                    .iter()
                    .all(|e| e.id == "contract-module-kind" && e.message.contains("audioLevel")),
                "{host} {clause}: {errors:?}"
            );
        }
    }
}

#[test]
fn secrets_check_the_entry_grants_and_account_reservations_at_each_call() {
    let app = crate::diagnostics::App::new("secrets");
    let path = app.write(
        "app.contract",
        r#"source profile() -> string:
  url "https://api.example.test/me"
  header "Authorization" "Bearer {secret:session}"
component App:
  resource answer = probe() as shape string else empty()
  view:
    text answer
"#,
    );
    app.write(
        "app.json",
        include_str!("../../../tests/fixtures/account/app.json"),
    );
    app.write(
        "app.ts",
        r#"export const grants = `secret.keep totp.entries
secret.keep session
secret.hold temporary
secret.keep auth.access_token`;
export { probe } from "./keys";"#,
    );
    let mut session = contract::CompileSession::default();
    for op in ["read", "write", "remove"] {
        for (name, reason) in [
            ("session", "secret-name-header"),
            ("auth.access_token", "auth.secret"),
            ("temporary", "secret.hold"),
            ("other", "secret.keep"),
        ] {
            let extra = if op == "write" { ", '[]'" } else { "" };
            let keys = app
                .write(
                    "keys.ts",
                    &format!(
                        r#"import {{ {op} as useKey }} from "exact:secrets";
export async function probe() {{
  await useKey("{name}"{extra});
  return "ok";
}}"#
                    ),
                )
                .canonicalize()
                .unwrap();
            let errors = session
                .check_target(&path, None, &mut Default::default())
                .err()
                .expect(name);
            let e = &errors[0];
            assert_eq!(e.file.as_deref(), Some(keys.as_path()), "{e:?}");
            assert_eq!(e.span.line, 3, "{e:?}");
            assert!(e.id == reason || e.message.contains(reason), "{e:?}");
        }
    }
}

#[test]
fn secrets_are_refused_at_the_import_on_each_shipping_host() {
    let app = crate::diagnostics::App::new("secret-target");
    let path = app.write("app.contract", "component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n");
    app.write(
        "app.ts",
        "export const grants = 'secret.keep totp.entries';\nexport { probe } from './keys';",
    );
    let keys = app
        .write(
            "keys.ts",
            r#"function local(read: Function) { read("other"); }
import * as keys from "exact:secrets";
export async function probe() { return await keys.read("totp.entries") ?? ""; }"#,
        )
        .canonicalize()
        .unwrap();
    let mut session = contract::CompileSession::default();
    assert!(session
        .check_target(&path, None, &mut Default::default())
        .is_ok());
    for &host in contract::MODULE_TARGETS {
        let errors = session
            .check_target(&path, Some(host), &mut Default::default())
            .err()
            .expect(host);
        let e = &errors[0];
        assert_eq!(e.file.as_deref(), Some(keys.as_path()), "{e:?}");
        assert_eq!(e.span.line, 2, "{e:?}");
        assert!(
            e.message.contains(host)
                && e.message.contains("exact:secrets")
                && e.message.contains("Remove"),
            "{e:?}"
        );
    }
}
