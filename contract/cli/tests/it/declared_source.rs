//! LLP 1162.001: a `source` declared in `app.contract` is checked, written to
//! the plan's `fetches` table, and left out of the data module's types.

use crate::scratch::Scratch;

const APP: &str = r#"shape Current
  temperature_2m: number

shape Ack
  id: string

source weather(latitude: number, place: string) as shape Current
  url "https://API.example.test:443/v1?lat={latitude}&q={place}"
  header "X-Key" "k-{place}"
  pointer "/current"

source save(title: string) as shape Ack
  url "https://api.example.test/items"
  method "POST"
  body json

component App
  resource now = weather(1, "a") as shape Current
  resource other = loadOther() as shape Current
  mutation saved as shape Ack
  action add
    send saved = save("Milk")
  view
    text `${now.temperature_2m} ${other.temperature_2m}`
"#;

#[test]
fn a_declaration_is_written_to_the_plan_with_its_origin() {
    let plan = contract::compile(APP).unwrap();
    let row = plan.fetch_named("weather").expect("the declared row");
    assert_eq!(plan.str(row.method), "GET");
    assert_eq!(plan.str(row.origin), "https://api.example.test");
    assert_eq!(plan.str(row.pointer), "/current");
    let params: Vec<_> = plan.fetch_parts(row.params).map(|(n, _)| n).collect();
    assert_eq!(params, ["latitude", "place"]);
    let headers: Vec<_> = plan.fetch_parts(row.headers).collect();
    assert_eq!(headers, [("X-Key", "k-{place}")]);
    let save = plan.fetch_named("save").unwrap();
    assert_eq!(
        (plan.str(save.method), plan.str(save.body)),
        ("POST", "json")
    );
    assert!(plan.fetch_named("loadOther").is_none());
    assert_eq!(
        exact_runner::grants::declared(&plan),
        ["net.fetch https://api.example.test"]
    );
    // The data module answers `loadOther` alone.
    let types = contract::typescript(&plan).unwrap();
    assert!(types.contains("loadOther"), "{types}");
    assert!(
        !types.contains("weather") && !types.contains("\"save\""),
        "{types}"
    );
}

fn refused(src: &str) -> String {
    match contract::compile(src) {
        Ok(_) => panic!("compiled:\n{src}"),
        Err(e) => format!("{} {}", e.id, e.message),
    }
}

#[test]
fn a_declaration_that_names_no_origin_or_disagrees_with_its_call_is_refused() {
    let head = "shape S\n  n: number\n";
    let view = "component App\n  resource r = s(1) as shape S\n  view\n    text `${r.n}`\n";
    for (decl, expected) in [
        ("source s(x: number) as shape S\n  url \"https://{x}/a\"\n", "origin is written out"),
        ("source s(x: number) as shape S\n  url \"/a/{x}\"\n", "absolute"),
        ("source s(x: number) as shape S\n  url \"ftp://a.test/{x}\"\n", "`https` or `http`"),
        ("source s(x: number) as shape S\n  url \"https://a.test/{y}\"\n", "names no parameter"),
        ("source s(x: number) as shape S\n  url \"https://a.test/{secret:t}\"\n", "never the URL"),
        ("source s(x: number) as shape S\n  method \"GET\"\n", "needs a `url`"),
        ("source s(x: number) as shape S\n  url \"https://a.test/\"\n  body json\n", "name its `method`"),
        ("source s(x: number) as shape S\n  url \"https://a.test/\"\n  graphql \"{ a }\"\n  method \"POST\"\n", "takes no `method`"),
        ("source s(x: number) as shape S\n  url \"https://a.test/\"\n  header \"Origin\" \"x\"\n", "browser sets itself"),
        ("source s(x: number) as shape S\n  url \"https://a.test/\"\n  pointer \"data\"\n", "JSON Pointer"),
        ("source s(x: string) as shape S\n  url \"https://a.test/{x}\"\n", "type-source-declared"),
    ] {
        let message = refused(&format!("{head}{decl}{view}"));
        assert!(message.contains(expected), "{decl}→ {message}");
    }
    // A record goes in a body, never a URL.
    let message = refused(&format!(
        "{head}source s(x: S) as shape S\n  url \"https://a.test/{{x}}\"\ncomponent App\n  resource r = s(S(n=1)) as shape S\n  view\n    text `${{r.n}}`\n"
    ));
    assert!(message.contains("body json"), "{message}");
}

#[test]
fn a_declaration_outside_the_root_file_is_refused() {
    let dir = Scratch::new(format!("exact-declared-root-{}", std::process::id()));
    std::fs::write(
        dir.join("app.contract"),
        "use Card from \"./card.contract\"\ncomponent App\n  view\n    Card()\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("card.contract"),
        "shape S\n  n: number\nsource s() as shape S\n  url \"https://a.test/\"\ncomponent Card\n  view\n    text \"card\"\n",
    )
    .unwrap();
    let error = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(error.id, "contract-source-root", "{}", error.message);
}

/// A call's argument is typed by the declared parameter it fills: a member
/// literal for an enum, and `none` or `[]` for a typed option or list.
#[test]
fn a_call_argument_takes_its_declared_parameter_type() {
    use crate::source::{boxed, NoData};
    let enums = r#"shape R
  n: number

source search(kind: enum<"a", "b">) as shape R
  url "https://api.example.com/s?k={kind}"

source save(kind: enum<"a", "b">) as shape R
  url "https://api.example.com/save"
  method "POST"
  body json

component App
  resource r = search("a") as shape R else empty()
  mutation m as shape R
  action go
    send m = save("b")
  view
    text `${r.n}`
"#;
    let plan = contract::compile(enums).unwrap_or_else(|e| panic!("{} {}", e.id, e.message));
    contract::bake(plan, boxed(NoData)).unwrap();
    let typed = |param: &str, arg: &str| {
        format!(
            "shape R\n  n: number\n\nsource search({param}) as shape R\n  url \"https://api.example.com/s\"\n  method \"POST\"\n  body json\n\ncomponent App\n  resource r = search({arg}) as shape R else empty()\n  view\n    text `${{r.n}}`\n"
        )
    };
    for (param, arg) in [
        ("tag: option<string>", "none"),
        ("ids: string[]", "[]"),
        ("ids: option<string[]>", "some([])"),
    ] {
        if let Err(e) = contract::compile(&typed(param, arg)) {
            panic!("search({arg}) with `{param}`: {} {}", e.id, e.message);
        }
    }
    // A literal that is no member, or a dynamic string, is still refused.
    let message = refused(&enums.replace("search(\"a\")", "search(\"z\")"));
    assert!(message.contains("type-source-declared"), "{message}");
    let message = refused(
        &enums
            .replace("  mutation m", "  state q: string = \"a\"\n  mutation m")
            .replace("search(\"a\")", "search(q)"),
    );
    assert!(message.contains("type-source-declared"), "{message}");
}

#[test]
fn a_declaration_formats_unchanged() {
    assert_eq!(contract_syntax::fmt::format(APP).unwrap(), APP);
}

#[test]
fn a_declared_source_admits_reordered_and_subset_enum_arguments() {
    let dir = Scratch::new(format!("exact-declared-enum-order-{}", std::process::id()));
    let push_src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/push");
    let push_dst = dir.join("node_modules/@exact/push");
    std::fs::create_dir_all(push_dst.parent().unwrap()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(push_src.canonicalize().unwrap(), &push_dst).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(push_src.canonicalize().unwrap(), &push_dst).unwrap();

    let app_path = dir.join("app.contract");
    std::fs::write(
        &app_path,
        r#"use pushPermissionState, PushPermissionStatus from "@exact/push"

shape Ack
  ok: bool

source report(state: enum<"granted", "prompt", "denied", "unknown">) as shape Ack
  url "https://api.example.test/push?state={state}"

source reportOpt(state: option<enum<"granted", "prompt", "denied", "unknown">>) as shape Ack
  url "https://api.example.test/push"
  method "POST"
  body json

component App
  resource push = pushPermissionState() as shape PushPermissionStatus
  resource reported = report(push.state) as shape Ack
  resource reportedOpt = reportOpt(some(push.state)) as shape Ack
  view
    text `${reported.ok} ${reportedOpt.ok}`
"#,
    )
    .unwrap();
    contract::compile_path(&app_path).unwrap_or_else(|e| panic!("expected compile: {e}"));

    // Subset enum (non-prefix) is admitted; extra member or plain string is still refused.
    let subset_ok = r#"shape Ack
  ok: bool
shape Status
  state: enum<"denied">
source report(state: enum<"granted", "prompt", "denied", "unknown">) as shape Ack
  url "https://api.example.test/push?state={state}"
component App
  resource status = loadStatus() as shape Status
  resource reported = report(status.state) as shape Ack
  view
    text `${reported.ok}`
"#;
    contract::compile(subset_ok).unwrap_or_else(|e| panic!("expected subset compile: {e}"));

    let extra_member = r#"shape Ack
  ok: bool
shape Status
  state: enum<"granted", "other">
source report(state: enum<"granted", "prompt", "denied", "unknown">) as shape Ack
  url "https://api.example.test/push?state={state}"
component App
  resource status = loadStatus() as shape Status
  resource reported = report(status.state) as shape Ack
  view
    text `${reported.ok}`
"#;
    assert!(refused(extra_member).contains("type-source-declared"));

    let wide_string = r#"shape Ack
  ok: bool
shape Status
  state: string
source report(state: enum<"granted", "prompt", "denied", "unknown">) as shape Ack
  url "https://api.example.test/push?state={state}"
component App
  resource status = loadStatus() as shape Status
  resource reported = report(status.state) as shape Ack
  view
    text `${reported.ok}`
"#;
    assert!(refused(wide_string).contains("type-source-declared"));
}

/// A route's `pages=` call and a resource's placeholder call take their
/// arguments' types from the declared parameters, as a resource's own call
/// does: a member of an enum parameter is that enum there too.
#[test]
fn pages_and_placeholder_calls_take_their_declared_parameter_types() {
    let pages = |arg: &str| {
        format!(
            "source ids(kind: enum<\"a\", \"b\">) as shape string[]\n  url \"https://api.example.com/ids?k={{kind}}\"\n\nroutes nav\n  home \"/\"\n  item \"/item/:id\" render=build pages=ids({arg})\n\ncomponent App\n  view\n    text \"a\"\n"
        )
    };
    if let Err(e) = contract::compile(&pages("\"a\"")) {
        panic!("pages=ids(\"a\"): {} {}", e.id, e.message);
    }
    let message = refused(&pages("\"z\""));
    assert!(message.contains("type-source-declared"), "{message}");
    // A number or a bool is no member of the enum either.
    let message = refused(&pages("1"));
    assert!(message.contains("type-source-declared"), "{message}");

    let placeholder = |arg: &str| {
        format!(
            "shape R\n  n: number\n\nsource search(kind: enum<\"a\", \"b\">) as shape R\n  url \"https://api.example.com/s?k={{kind}}\"\n\ncomponent App\n  resource r = search(\"a\") as shape R else search({arg})\n  view\n    text `${{r.n}}`\n"
        )
    };
    if let Err(e) = contract::compile(&placeholder("\"b\"")) {
        panic!("else search(\"b\"): {} {}", e.id, e.message);
    }
    let message = refused(&placeholder("\"z\""));
    assert!(message.contains("type-source-declared"), "{message}");
}

#[test]
fn a_resource_argument_whose_state_resolves_later_still_reports_branch_errors() {
    let src = r#"shape R
  n: number

source search(kind: enum<"a", "b">) as shape R
  url "https://api.example.com/s?k={kind}"

component App
  state pick = none
  resource r = search(match pick { case some(v) => v, case none => "a" }) as shape R else empty()
  action set(v)
    pick = some(v)
  view
    column
      button press=set(1)
        text "Set"
      text `${r.n}`
"#;
    let error = contract::compile(src).unwrap_err();
    assert_eq!(error.id, "type-branches", "{}", error.message);
}
