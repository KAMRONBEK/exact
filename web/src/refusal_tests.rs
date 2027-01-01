use serde_json::json;
use std::{fs, path::Path};

const MARKER: &str = "data-exact-route-requests";
const ICON: &str = "symbol:icon|data-exact-route-requests|0 0 24 24|M0 0H1V1Z|";
const URL: &str = r#"url "https://delivery.example/inventory""#;

fn catalogue() -> String {
    include_str!("../../apps/web-fixture/delivery-turn/startup/app.contract").replace(
        "      link href=\"/other\"",
        r#"      text(match failure(loaded) { case some(f) => `${f.code}|${f.reason}`, case none => "$symbolRow(" }, testId="why")
      link href="/other""#,
    )
}

fn declare(source: &str, field: &str) -> String {
    if field.is_empty() {
        return source.to_owned();
    }
    source.replace(URL, &format!("{URL}\n  refusal {}", json!(field)))
}

#[test]
fn only_a_changing_row_or_symbol_selects_turns() {
    for (view, turns) in [
        (
            "image (n > 0 ? \"symbol:more\" : \"symbol:add\") alt=\"\"",
            true,
        ),
        ("for i in [1, 2] key=i:\n        text `${n}`", true),
        (
            "for i in [1, 2] key=i:\n        button `${i}` press=step",
            true,
        ),
        // Nothing writes these states.
        ("for i in [1, 2] key=i:\n        text fixed", false),
        ("image fixed alt=\"\"", false),
        // The symbol of another state does not reach these images.
        (
            "image (n > 0 ? \"/a.png\" : \"/b.png\") alt=\"\"\n      text shown",
            false,
        ),
        (
            "image (shown == \"symbol:add\" ? \"/a.png\" : \"/b.png\") alt=\"\"",
            false,
        ),
        // The page leaves out this arm.
        (
            "column width=w:\n        if false:\n          for i in [1, 2] key=i:\n            text `${n}`",
            false,
        ),
    ] {
        let source = format!(
            "component App:\n  state n = 0\n  state w = 100\n  state fixed = \"symbol:add\"\n  state shown = \"/a.png\"\n  action step:\n    n = n + 1\n    shown = fixed\n  view:\n    column:\n      button \"Step\" press=step\n      {view}\n"
        );
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{view}: {e:?}"));
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("function turn("), turns, "{view}");
    }
}

#[test]
fn a_loop_shows_a_state_that_nothing_writes_without_a_script() {
    let source = "component App:\n  state word = \"a\"\n  view:\n    column:\n      for i in [1, 2] key=i:\n        text word\n";
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert_eq!(html.matches(">a<").count(), 2, "{html}");
    assert!(!html.contains("<script"), "{html}");
}

#[test]
fn a_symbol_that_a_state_holds_or_a_call_computes_is_drawn() {
    for (action, image) in [
        ("step:\n    shown = \"symbol:add\"", "shown"),
        (
            "step:\n    if n > 0:\n      shown = \"symbol:add\"",
            "shown",
        ),
        (
            "step:\n    n = n + 1",
            "(n > 0 ? \"symbol:more\" : \"symbol:add\").toLowerCase()",
        ),
    ] {
        let source = format!("component App:\n  state n = 0\n  state shown = \"/a.svg\"\n  action {action}\n  view:\n    column:\n      button \"Step\" press=step\n      image {image} alt=\"\"\n");
        for development in [false, true] {
            let (_temp, mut request) = crate::regressions_tests::fixture(&source);
            request.development = development;
            let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{image}: {e:?}"));
            let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
            assert!(html.contains("\"symbol:add\":["), "{html}");
        }
    }
}

#[test]
fn an_address_beside_a_component_with_a_symbol_carries_no_symbol_table() {
    let source = r#"component App:
  state shown = "/a.svg"
  action step:
    shown = "/b.svg"
  view:
    column:
      image (shown == "symbol:add" ? "/a.svg" : "/b.svg") alt="First"
      image (shown == "symbol:more" ? "/b.svg" : "/a.svg") alt="Second"
      Mark(name="symbol:add")
      button "Step" press=step
      image shown alt=""
component Mark(name: string):
  view:
    image name alt=""
"#;
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(!html.contains("$symbols"), "{html}");
}

#[test]
fn refusal_fields_do_not_select_startup_or_symbol_helpers() {
    let source = catalogue();
    for field in ["error", MARKER, ICON] {
        let (_temp, mut build) = crate::regressions_tests::fixture(&declare(&source, field));
        build.development = false;
        let site = crate::prepare(&build).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("function startupBoundary("), "{field}");
        // The document starts its own request. A field adds no second script.
        assert_eq!(html.matches(MARKER).count(), 1, "{field}");
        assert!(!html.contains("const $symbols="), "{field}");
        let (_temp, mut build) = crate::regressions_tests::fixture(&declare(SMALL, field));
        build.development = false;
        let site = crate::prepare(&build).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(!html.contains(MARKER), "small page: {field}");
    }
}

#[test]
fn embedded_refusal_fields_are_escaped() {
    let field = "scrollTo(routeURL(routeAddress(),true)";
    let (_temp, mut build) = crate::regressions_tests::fixture(&declare(SMALL, field));
    build.development = false;
    let result = crate::build_embed(&build, &Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let module = fs::read_to_string(build.out.join("index.js")).unwrap();
    let escaped = field
        .encode_utf16()
        .map(|u| format!("\\u{u:04x}"))
        .collect::<String>();
    assert!(!module.contains(field));
    assert_eq!(module.matches(&escaped).count(), 1);
}

const SMALL: &str = r#"source inventory() -> string:
  url "https://delivery.example/inventory"

component App:
  resource loaded = inventory() as shape string
  view:
    text(match failure(loaded) { case some(f) => `${f.code}|${f.reason}`, case none => "$symbolRow(" }, testId="why")
"#;

#[test]
#[ignore = "Chromium checks complete sites, including deferred scripts and development data"]
fn refusal_fields_in_published_sites() {
    let web = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = web.join("../apps/web-fixture/delivery-turn/startup/app.json");
    let temp = tempfile::tempdir().unwrap();
    let tx = SMALL.replace(
        "  resource loaded",
        "  mutation added as shape string\n  resource loaded",
    );
    let routed = catalogue();
    let mut sites = vec![];
    for (kind, source) in [("small", SMALL), ("tx", &tx), ("routed", &routed)] {
        let app = temp.path().join(kind);
        fs::create_dir(&app).unwrap();
        fs::copy(&manifest, app.join("app.json")).unwrap();
        let entry = app.join("app.contract");
        for development in [false, true] {
            let mode = if development { "dev" } else { "release" };
            for field in [
                "",
                "error",
                "orchard",
                "FallbackIdentifier",
                "catch{kind='Shape'}",
                "function snapshot(",
                MARKER,
                ICON,
                "</script>",
                r#"a"quoted\field"#,
                &"é".repeat(64),
                &"🍐".repeat(32),
                "/error/code",
                "/errors/0/*}refusal-path*/</script>",
            ] {
                let out = temp.path().join(sites.len().to_string());
                let mut build = crate::tests::options(&app, &out);
                build.development = development;
                let declared = declare(source, field);
                let site = if field == "</script>" {
                    // A name with a slash is refused. Exercise the publisher through a compiled plan.
                    assert!(contract::compile(&declared).is_err());
                    fs::write(&entry, declare(source, "placeholder")).unwrap();
                    let mut census = crate::census::Census::default();
                    census.development = development;
                    let path = entry.canonicalize().unwrap();
                    let (mut plan, map) = crate::compile_publication(&path, &mut census).unwrap();
                    let id = plan.refusals[0].field;
                    plan.strings.set(id.0 as usize, field);
                    crate::prepare_checked(&build, &mut census, Some(&(plan, map)))
                } else {
                    fs::write(&entry, declared).unwrap();
                    crate::prepare(&build)
                }
                .unwrap_or_else(|e| panic!("{kind} {field:?}: {e:?}"));
                crate::output::publish_with_measure(&out, site.files, crate::Measure::RawOnly)
                    .unwrap();
                sites.push(json!({"build":format!("{kind}-{mode}"), "out":out, "field":field}));
            }
        }
    }
    let path = temp.path().join("sites.json");
    fs::write(&path, serde_json::to_vec(&sites).unwrap()).unwrap();
    let script = web.join("tests/refusal-fields.mjs");
    let status = std::process::Command::new("bun")
        .args([script, path])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn string_calls_on_state_props_or_rows_cannot_prove_a_constant_target() {
    for source in [
        r#"component App:
  state part = "de,tails"
  action change:
    part = "other"
  view:
    column:
      button "Details" aria-controls="details" press=change
      text "Info" id=(part.split(",").join(""))
"#,
        r#"component App:
  view:
    column:
      Target(part="de,tails")
      Target(part="other")
component Target(part: string):
  view:
    column:
      button "Details" aria-controls="details"
      text "Info" id=(part.split(",").join(""))
"#,
        r#"component App:
  view:
    column:
      for part, i in ["de,tails", "other"] key=i:
        column:
          button "Details" aria-controls="details"
          text "Info" id=(part.split(",").join(""))
"#,
    ] {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        for development in [false, true] {
            request.development = development;
            let result = crate::build_unmeasured(&request);
            assert_eq!(result.exit_code, 1, "{source}");
            assert!(
                result.findings.iter().any(|d| d.id == "web.static-required"
                    && d.message.contains(r#"id reference "details""#)
                    && d.message.contains("matches target sites []")),
                "{source}\n{:?}",
                result.findings
            );
        }
    }
}

const SHARED_REFERENCE: &str = r#"component App:
  state current = "front"
  view:
    column:
      for name in ["back"] key=name:
        text name id=name
      Field(label="back")
      Field(label=current)

component Field(label: string):
  view:
    column:
      input aria-labelledby=label
"#;

#[test]
fn shared_references_require_a_rendered_target_for_each_call() {
    let forwarded = SHARED_REFERENCE.replace(
        "      input",
        "      Inner(label=label)\ncomponent Inner(label: string):\n  view:\n    column:\n      input",
    );
    let missing_key = SHARED_REFERENCE.replace(
        "      Field(label=current)",
        "      for other in [\"front\"] key=other:\n        Field(label=other)",
    );
    let choice = SHARED_REFERENCE.replace(
        "aria-labelledby=label",
        "aria-labelledby=(label == \"back\" ? \"back\" : \"front\")",
    );
    let input = "input aria-labelledby=label";
    for (source, expected) in [
        (SHARED_REFERENCE, input),
        (&forwarded, input),
        (&missing_key, input),
        (&choice, "aria-labelledby"),
    ] {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        for development in [false, true] {
            request.development = development;
            let error = crate::regressions_tests::refused(&request, "id reference is not constant");
            let range = error.range.unwrap();
            assert_eq!(&source[range.start..range.end], expected);
        }
    }
}

fn shared_page(source: &str, development: bool) -> String {
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = development;
    let site = crate::prepare(&request).unwrap_or_else(|err| panic!("{source}\n{err:?}"));
    String::from_utf8(site.files["index.html"].clone()).unwrap()
}

#[test]
fn unwritten_state_can_name_a_unique_target_in_each_call() {
    let initial_match = SHARED_REFERENCE
        .replace(
            "Field(label=\"back\")\n      Field(label=current)",
            "Field(label=current)\n      Field(label=\"back\")",
        )
        .replace("[\"back\"]", "[\"back\", \"front\"]");
    check_labels(&initial_match);
}

fn check_labels(source: &str) {
    let html = shared_page(source, false);
    assert!(!html.contains("<script"));
    for name in ["front", "back"] {
        for attr in ["id", "aria-labelledby"] {
            assert_eq!(html.matches(&format!(r#" {attr}="{name}""#)).count(), 1);
        }
    }
}

#[test]
fn a_keyed_row_can_share_the_document_with_component_labels() {
    let source = SHARED_REFERENCE
        .replace("[\"back\"]", "[\"other\"]")
        .replace("label=current", "label=\"front\"")
        .replace("      input", "      text label id=label\n      input");
    check_labels(&source);
    let duplicate = source.replace("[\"other\"]", "[\"front\"]");
    let (_temp, mut request) = crate::regressions_tests::fixture(&duplicate);
    request.development = false;
    crate::regressions_tests::refused(&request, "declared more than once");
}

#[test]
fn keyed_alert_references_include_generated_targets() {
    let source = SHARED_REFERENCE
        .replace(
            "        text name id=name",
            r#"        dialog role="alertdialog":
          text "Title"
          text "Message"
          button "Close""#,
        )
        .replace("input aria-labelledby=label", "text label");
    for development in [false, true] {
        let html = shared_page(&source, development);
        let body = html.split("<script").next().unwrap();
        for attr in ["aria-labelledby", "aria-describedby"] {
            let (_, value) = body.split_once(&format!(r#"{attr}=""#)).unwrap();
            let name = value.split('"').next().unwrap();
            assert_eq!(body.matches(&format!(r#" id="{name}""#)).count(), 1);
        }
    }
}

#[test]
fn static_references_follow_only_reachable_arguments_and_keep_row_keys() {
    let other_prop = SHARED_REFERENCE
        .replace("label=current", "label=\"back\"")
        .replace("Field(label=", "Field(hint=current, label=")
        .replace("Field(label:", "Field(hint: string, label:")
        .replace("      input", "      text hint\n      input");
    let row = SHARED_REFERENCE.replace(
        "      Field(label=\"back\")\n      Field(label=current)",
        "        Field(label=name)\n        Field(label=name)",
    );
    let same = SHARED_REFERENCE.replace(
        "label=current",
        "label=(current == \"back\" ? \"back\" : \"back\")",
    );
    let unused = SHARED_REFERENCE.replace(
        "Field(label=current)",
        "if false:\n        Field(label=current)",
    );
    for (source, count) in [(other_prop, 2), (row, 2), (same, 2), (unused, 1)] {
        let html = shared_page(&source, false);
        assert_eq!(html.matches(r#"aria-labelledby="back""#).count(), count);
        assert_eq!(html.matches(r#" id="back""#).count(), 1);
        assert!(!html.contains("<script"));
    }
}

/// A combobox names its conditional listbox and computes its active option. Both refusals name
/// the manifest key that resolves them in the browser, and the same source publishes with it.
#[test]
fn dynamic_id_references_name_mounted_references() {
    const COMBOBOX: &str = "component App\n  state open = false\n  state chosen = \"a\"\n  action toggle\n    open = !open\n  view\n    column\n      input role=\"combobox\" aria-label=\"Fruit\" focus=toggle aria-controls=\"options\" aria-activedescendant=(open ? `option-${chosen}` : \"\")\n      if open\n        column id=\"options\" role=\"listbox\" aria-label=\"Fruit\"\n          for name in [\"a\", \"b\"] key=name\n            button id=`option-${name}` role=\"option\" tabindex=-1\n              text name\n";
    let (_temp, request) = crate::regressions_tests::fixture(COMBOBOX);
    let result = crate::build(&request);
    let messages: Vec<_> = result.findings.iter().map(|d| d.message.as_str()).collect();
    for refusal in ["target is conditional", "id reference is not constant"] {
        let message = messages.iter().find(|m| m.contains(refusal));
        assert!(
            message.is_some_and(|m| m.contains("\"web_mounted_references\": true")),
            "{refusal}: {messages:?}"
        );
    }
    fs::write(
        request.app.join("app.json"),
        r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"},"web_mounted_references":true}"#,
    )
    .unwrap();
    let result = crate::build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
}

#[test]
fn the_notfound_refusal_says_whether_the_compiler_wrote_the_route() {
    use crate::regressions_tests::{fixture, refused};

    for (notfound, message, fix) in [
        (
            "",
            "The notfound route the compiler adds needs build-time rendering",
            "Add `notfound render=build` to the routes table",
        ),
        (
            "  notfound",
            "Authored notfound route needs build-time rendering",
            "Declare notfound with render=build and a static view",
        ),
    ] {
        // A parameter selects pattern documents. A snapshot forces literal documents. Pages with
        // keys beside a parameter run a session, which also draws an unknown address.
        let item = r#"  item "/items/:id" render=request"#;
        for (pattern, keyed) in [(item, true), (item, false), ("", true)] {
            let (root, page) = match keyed {
                true => (
                    "main navigationKey=`${top(nav).id}`",
                    "column navigationKey=`${e.id}`",
                ),
                false => ("main", "column"),
            };
            let source = format!(
                r#"routes nav:
  home "/" render=build
{pattern}
{notfound}
component App:
  view:
    {root}:
      for e in stack(nav) key=e.id:
        {page}:
          text "Home"
"#
            );
            let (_temp, request) = fixture(&source);
            if pattern.is_empty() {
                fs::write(
                    request.app.join("app.json"),
                    r#"{"app":{"id":"dev.exact.test","name":"Test"},"web":{"url_states":["/"],"snapshots":{}}}"#,
                )
                .unwrap();
            }
            // The compiler adds the route to a view with keyed pages alone.
            if pattern == item && (keyed || notfound.is_empty()) {
                crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
                continue;
            }
            let error = refused(&request, "notfound");
            assert_eq!(error.message, message, "{source}");
            assert_eq!(error.fixes[0].title, fix, "{source}");
        }
    }
}

#[test]
fn a_stack_root_without_a_navigate_handler_publishes_its_live_rows() {
    let about = "  about \"/about\" render=build\n";
    for (route, action, button) in [
        ("", "", ""),
        (about, "", ""),
        (
            about,
            "  action open:\n    nav = go(nav, \"/about\")\n",
            "          button \"About\" press=open\n",
        ),
    ] {
        let source = format!(
            r#"routes nav:
  home "/" render=build
{route}  notfound render=build
component App:
  state n = 0
  action add:
    n = n + 1
{action}  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          button press=add testId="add":
            text `Count ${{n}}`
{button}"#
        );
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("Count 0"), "{html}");
        assert!(!html.contains("navigationKey") && !html.contains("navigationBack"));
        if route.is_empty() {
            assert!(
                !html.contains("data-route-pane"),
                "The only visit stays visible"
            );
        } else {
            let detail = std::str::from_utf8(&site.files["about/index.html"]).unwrap();
            assert_eq!(
                detail.matches("data-route-pane inert").count(),
                1,
                "{source}"
            );
        }
    }
}

/// An `outlet` puts each page under a test of its route's name. A page still covers the one
/// below it when no action goes back, when the app loads a list, and on a nested address.
#[test]
fn an_outlet_covers_the_page_below_without_a_back_action() {
    let push = "  action open:\n    nav = push(nav, \"/far\")\n";
    let list = "source items() -> number[]:\n  url \"https://items.example/items.json\"\n";
    let rows = "      for item in rows key=item:\n        text `${item}`\n";
    for (source_decl, resource, action, button, body) in [
        ("", "", push, "      button \"Open\" press=open\n", ""),
        (
            list,
            "  resource rows = items() as shape number[]\n",
            push,
            "      button \"Open\" press=open\n",
            rows,
        ),
        ("", "", "", "", ""),
    ] {
        let source = format!(
            r#"routes nav:
  home "/" Home render=build
    far "/far" Far render=build
  notfound render=build
{source_decl}component App:
{resource}{action}  view:
    column:
{button}{body}      outlet
component Home:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      text `Count ${{count}}`
component Far:
  view:
    column:
      text "Far"
"#
        );
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        let home = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(home.contains("Count 0"), "{home}");
        assert!(home.contains("[data-route-pane]{"), "{home}");
        let far = std::str::from_utf8(&site.files["far/index.html"]).unwrap();
        // Nothing moves the static page of the last case, so it holds no page below.
        let below = usize::from(!action.is_empty());
        assert_eq!(far.matches("data-route-pane inert").count(), below, "{far}");
        assert_eq!(far.matches("Count 0").count(), below, "{far}");
    }
}

/// Built routes cannot share a client shell, and a release that runs no session ignores the setting.
/// Its development build is published too.
#[test]
fn a_client_shell_beside_built_routes_publishes_alike_in_both_modes() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        r#"routes nav:
  home "/" Home render=build:
    far "/far" Far render=build
component App:
  view:
    main:
      outlet
component Home:
  view:
    link "Far" href=path("far")
component Far:
  view:
    text "Far"
"#,
    );
    let manifest =
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#;
    fs::write(request.app.join("app.json"), manifest).unwrap();
    for development in [false, true] {
        request.development = development;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{development}: {e:?}"));
        assert!(site.files.contains_key("far/index.html"), "{development}");
    }
}

/// The same holds for a page of a tab, a page that a timer opens, a loop with a text key and
/// an action that writes a state after it opens a page.
#[test]
fn a_stack_that_only_grows_covers_the_page_below() {
    let app = |tab: &str, body: &str, view: &str| {
        format!(
            "routes nav:\n  {tab}home \"/\" Home render=build\n  far \"/far\" Far render=build\n  \
             notfound Far render=build\n\
             component App:\n  state on = false\n{body}  view:\n    column:\n{view}\
             component Home:\n  view:\n    column:\n      text \"Home\"\n\
             component Far:\n  view:\n    column:\n      text \"Far\"\n"
        )
    };
    let push = "  action open:\n    nav = push(nav, path(\"far\"))\n";
    let button = "      button \"Open\" press=open\n      outlet\n";
    let timer = format!("{push}  task go when top(nav).name == \"home\":\n    after(500, open)\n");
    let twice = format!("{push}    on = true\n");
    let shown =
        "      button \"Open\" press=open\n      text (on ? \"On\" : \"Off\")\n      outlet\n";
    let keyed = r#"routes nav:
  home "/" render=build
  far "/far" render=build
  notfound render=build
component App:
  action open:
    nav = push(nav, "/far")
  view:
    main navigationKey=`${top(nav).id}`:
      button "Open" press=open
      for e in stack(nav) key=`${e.id}`:
        column navigationKey=`${e.id}`:
          text e.name
"#;
    for source in [
        app("tab ", push, button),
        app("", &timer, "      outlet\n"),
        app("", &twice, shown),
        keyed.to_string(),
    ] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        let home = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(home.contains("[data-route-pane]{"), "{source}\n{home}");
    }
}

#[test]
fn a_row_key_cannot_shadow_a_popover_outside_its_literal_edges() {
    use crate::regressions_tests::{fixture, refused};
    let source = r#"component App:
  view:
    column:
      button "Open" popovertarget="order"
      column id="order" popover="auto":
        text "Details"
      for i in range(2) key=`item-${i}`:
        text "Row" id=`item-${i}`
"#;
    for (row, match_id) in [
        ("item-${i}", "item-0"),
        ("${i}-item", "0-item"),
        ("order${i}order", "order0order"),
    ] {
        let page = |target| source.replace("order", target).replace("item-${i}", row);
        let (_dir, request) = fixture(&page("order"));
        crate::prepare(&request).unwrap();

        let (_dir, collision) = fixture(&page(match_id));
        refused(&collision, "constant id is declared more than once");
    }
}

#[test]
fn publication_checks_an_excluded_link_in_a_live_region() {
    let source = r#"component App:
  state open = false
  action flip:
    open = !open
  view:
    column:
      button "Flip" press=flip
      if open:
        Control(linked=false, url="javascript:alert(1)"):
          text "Choose"
component Control(linked: bool, url: string):
  slot
  view:
    if linked:
      link href=url:
        children
    else:
      button:
        children
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let result = crate::build(&request);
    assert_ne!(result.exit_code, 0);
    assert!(
        result
            .findings
            .iter()
            .any(|d| d.message.contains("href scheme")),
        "{:?}",
        result.findings
    );
}
