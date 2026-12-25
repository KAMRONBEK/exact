//! The package and its admission (LLP 1271.000).
use exact_plan::Plan;
use exact_windows_api::{admit, decode, describe, encode, keeps, App, Art, Runner, WindowKind};
use sha2::{Digest, Sha256};
use std::path::Path;

fn plan(source: &str) -> Plan {
    contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"))
}

fn view(body: &str) -> Plan {
    plan(&format!(
        "component App:\n  view:\n    column:\n      {body}\n"
    ))
}

fn refused(plan: &Plan) -> String {
    admit(plan, &App::default())
        .err()
        .unwrap_or_default()
        .iter()
        .map(|r| r.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn hello() -> (exact_windows_api::App, Plan) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-text");
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    (describe(&root, false).unwrap(), plan(&source))
}

#[test]
fn a_text_app_uses_the_smallest_program() {
    assert_eq!(admit(&hello().1, &hello().0).unwrap(), Runner::Plain);
}

/// The plain program never asks Windows for the person's languages.
#[test]
fn a_text_app_with_a_translation_uses_the_standard_program() {
    let folder = tempfile::tempdir().unwrap();
    let entry = folder.path().join("app.contract");
    let write = |name: &str, text: &str| std::fs::write(folder.path().join(name), text).unwrap();
    let runner = || admit(&contract::compile_path(&entry).unwrap(), &App::default()).unwrap();
    std::fs::create_dir(folder.path().join("strings")).unwrap();
    write(
        "app.contract",
        "component App:\n  view:\n    text(t(\"greeting\", name=\"Exact\"))\n",
    );
    write("strings/en.json", r#"{"greeting":"Hello, {name}"}"#);
    assert_eq!(runner(), Runner::Plain);
    write("strings/de.json", r#"{"greeting":"Hallo, {name}"}"#);
    assert_eq!(runner(), Runner::Standard);
    let page = |text: &str| format!("component App:\n  view:\n    text({text})\n");
    write(
        "app.contract",
        &page("formatNumber(1234.5, \"decimal\", 1)"),
    );
    assert_eq!(runner(), Runner::Standard);
    write("app.contract", &page("\"Hello\""));
    assert_eq!(runner(), Runner::Plain);

    // One table leaves nothing to choose, whatever its language.
    write(
        "app.json",
        r#"{"app":{"id":"org.example.hi","name":"Hi"},"strings":{"base":"de"}}"#,
    );
    std::fs::remove_file(folder.path().join("strings/en.json")).unwrap();
    write(
        "app.contract",
        &page("formatNumber(1234.5, \"decimal\", 1)"),
    );
    assert_eq!(runner(), Runner::Plain);
}

#[test]
fn a_package_round_trips() {
    let (app, plan) = hello();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let (read, back, _) = decode(&bytes, Runner::Plain).unwrap();
    assert_eq!((read, back.encode()), (app, plan.encode()));
}

#[test]
fn seeded_a_changed_byte_is_refused_everywhere() {
    let (app, plan) = hello();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    for index in (0..bytes.len()).step_by(97) {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        let error = decode(&bad, Runner::Plain).unwrap_err();
        assert!(error.contains("damaged"), "{index}: {error}");
    }
}

#[test]
fn seeded_another_protocol_is_refused_before_the_plan() {
    let (app, plan) = hello();
    let mut bytes = encode(&app, &plan, &Art::default()).unwrap();
    let split = bytes[32..].iter().position(|&b| b == b'\n').unwrap() + 32;
    // Neither a wrong plan nor a wrong protocol may reach the plan decoder.
    bytes.truncate(split + 1);
    let digest = Sha256::digest(&bytes[32..]);
    bytes[..32].copy_from_slice(&digest);
    let error = decode(&bytes, Runner::Standard).unwrap_err();
    assert!(error.contains("another version"), "{error}");
}

#[test]
fn the_page_scroller_of_the_web_is_an_ordinary_scroller() {
    let page = view("scroll document height=90:\n        text \"Long\"");
    assert_eq!(refused(&page), "");
}

/// Each construct used to be accepted without being performed.
#[test]
fn seeded_what_the_window_does_not_perform_is_refused() {
    for (body, reason) in [
        (
            "text \"a\" text-transform=\"uppercase\"",
            "`text-transform`",
        ),
        // Decoration reaches only the text it is written on.
        (
            "column text-decoration-line=\"underline\"",
            "`text-decoration-line` on this element",
        ),
        (
            "column border-top-style=\"dashed\" border-top-width=1",
            "`border-style-top` only as a literal `solid`, `none`",
        ),
        ("text \"a\" box-shadow=\"0 1px 2px #000\"", "`box-shadow`"),
        ("text \"Photo\" rotate=5", "Remove `rotate`"),
        ("text \"a\" font-family=\"Inter, serif\"", "generic font"),
        ("column overflow-y=\"auto\"", "`scroll` or a list"),
        ("input type=\"date\" aria-label=\"Day\"", "`date`"),
        ("textarea aria-label=\"Letter\"", "`textarea`"),
        ("input type=\"radio\" aria-label=\"Yes\"", "`radio`"),
        ("column transition=\"opacity 1s\"", "`transition"),
    ] {
        let found = refused(&view(body));
        assert!(found.contains(reason), "{body}: {found:?}");
    }
    let family = |value: &str| {
        refused(&plan(&format!(
            r#"component App:
  state on = true
  state name = "Georgia"
  state choice: string? = none
  derive derived = on ? "serif" : "initial"
  derive held = on ? "revert" : "system-ui, Arial, sans-serif"
  derive layered = on ? "revert-layer" : "serif"
  derive listed = on ? "serif" : "system-ui, monospace"
  derive matched = match choice {{ case some(v) => "serif", case none => "monospace" }}
  derive named = on ? "Georgia" : "serif"
  action go:
    on = !on
    choice = some("a")
  view:
    button press=go:
      text "Go" font-family={value}
      text "Held" font-family="system-ui, Arial, sans-serif"
"#
        )))
    };
    for value in [
        r#"(on ? "serif" : "monospace")"#,
        r#"(name.length > 0 ? "serif" : on && name != "a" ? "monospace" : "inherit")"#,
        r#"(match choice { case some(v) => "serif", case none => on ? "ui-serif" : "monospace" })"#,
        // The first name is the font in use.
        r#""system-ui, Roboto, sans-serif""#,
        "derived",
        "held",
        "layered",
        "matched",
    ] {
        assert_eq!(family(value), "", "{value}");
    }
    for value in [
        "name",
        "named",
        // The engine drops a list that the plan does not hold.
        "listed",
        "(on ? name : \"serif\")",
        r#"(match choice { case some(v) => v, case none => "serif" })"#,
        r#"(match choice { case some(v) => "Georgia", case none => "serif" })"#,
        // The painter would draw this list in the system font.
        r#""ui-monospace, monospace""#,
    ] {
        assert!(family(value).contains("generic font"), "{value}");
    }
}

#[test]
fn seeded_a_theme_names_only_families_that_are_drawn() {
    let page = |token: &str, style: &str| {
        let folder = tempfile::tempdir().unwrap();
        let entry = folder.path().join("app.contract");
        let source = format!("component App:\n  view:\n    text \"Title\" {style}\n");
        std::fs::write(&entry, source).unwrap();
        let design = format!("forma t\n\ntheme\n  {token}\n");
        std::fs::write(folder.path().join("app.forma"), design).unwrap();
        refused(&contract::compile_path(&entry).unwrap_or_else(|e| panic!("{e}")))
    };
    for (family, drawn) in [
        ("serif", true),
        ("system-ui, sans-serif", true),
        ("Georgia, serif", false),
        ("ui-monospace, monospace", false),
    ] {
        let found = page(
            &format!("family.title: family = {family}"),
            "font-family=\" family.title \"",
        );
        assert_eq!(found.contains("generic font"), !drawn, "{family}: {found}");
        assert_eq!(found.is_empty(), drawn, "{family}: {found}");
        // The engine refuses every `type` token here. The family must not get the blame.
        let found = page(
            &format!("type.title = 16px/1.4 {family}"),
            "font=\"type.title\"",
        );
        assert_eq!(found.contains("generic font"), !drawn, "{family}: {found}");
    }
}

#[test]
fn seeded_the_title_comes_from_one_permanent_head() {
    let page = |head: &str| {
        let source = "component App:\n  state on = true\n  action turn:\n    on = !on\n  view:\n    column:\n      HEAD\n      button press=turn:\n        text \"Go\"\n";
        refused(&plan(&source.replace("HEAD", head)))
    };
    assert_eq!(page("head title=`Mail ${on}`"), "");
    for head in [
        "head title=\"A\"\n      head title=\"B\"",
        "if on:\n        head title=\"A\"",
        "row:\n        head title=\"A\"",
        "head title=\"A\" description=\"B\"",
    ] {
        assert!(page(head).contains("one `head`"), "{head}");
    }
}

#[test]
fn seeded_an_app_name_is_always_a_safe_file_name() {
    for (name, file) in [
        ("Notes", "Notes"),
        ("a/b: c?", "a-b- c-"),
        ("Notes. ", "Notes"),
        ("...", "app"),
        ("-", "app"),
        ("--exclude=x", "exclude=x"),
        ("@list", "list"),
        ("CON", "CON-app"),
        ("aux.Tools", "aux-app.Tools"),
        ("COM¹.Tools", "COM¹-app.Tools"),
        ("Console", "Console"),
    ] {
        let app = App {
            name: name.into(),
            ..App::default()
        };
        assert_eq!(app.file_name(), file, "{name}");
    }
}

#[test]
fn seeded_a_command_is_accepted_only_in_the_forms_that_run() {
    let using = |call: &str| {
        refused(&plan(&format!(
            "component App:\n  action go:\n    {call}\n  view:\n    column:\n      button press=go testId=\"a\":\n        text \"Go\"\n      list virtualized=true id=\"rows\" height=80:\n        for i in range(9) key=i:\n          row height=20:\n            text `${{i}}`\n"
        )))
    };
    assert_eq!(using("scrollIntoView(\"a\")"), "");
    // The smallest program has no commands that reach past the page.
    let runner = |call: &str| {
        let page = format!("component App:\n  action go:\n    {call}\n  view:\n    button press=go id=\"a\":\n      text \"Go\"\n");
        admit(&plan(&page), &App::default()).unwrap()
    };
    assert_eq!(runner("focus(\"a\")"), Runner::Plain);
    for call in ["blur()", "focus()", "close()"] {
        assert_eq!(runner(call), Runner::Standard, "{call}");
    }
    let row = using("scrollIntoView(\"rows\", 4, block=\"nearest\")");
    assert_eq!(
        row,
        "Windows does not run `scrollIntoView` with these arguments yet."
    );
    // Nobody could bring back the window of an app that does not keep running.
    let hidden = using("hideWindow()");
    assert!(hidden.contains("requires a primary window with keepRunning or a status item"));
    let window = using("reload()");
    assert_eq!(window, "Windows does not run the command `reload` yet.");
}

/// The runner sends these with the rules of LLP 1271.004 D3, and no others.
#[test]
fn seeded_only_json_writes_to_a_safe_address_are_accepted() {
    let request = |url: &str, options: &str| {
        plan(&format!(
            "source change(id: number) -> number:\n  url \"{url}\"\n{options}\ncomponent App:\n  mutation saved as shape number\n  action save:\n    send saved = change(1)\n  view:\n    button press=save:\n      text \"Save\"\n"
        ))
    };
    let app = App::default();
    for method in ["POST", "PATCH"] {
        let plan = request(
            "https://a.example/x",
            &format!("  method \"{method}\"\n  body json\n"),
        );
        assert_eq!(refused(&plan), "", "{method}");
        assert!(keeps(&app, &plan));
    }
    for (url, options) in [
        ("https://a.example/x", "  method \"PUT\"\n  body json\n"),
        ("https://a.example/x", "  method \"DELETE\"\n"),
        ("http://a.example/x", "  method \"POST\"\n"),
    ] {
        let found = refused(&request(url, options));
        assert!(
            found.contains("Windows cannot send"),
            "{options}: {found:?}"
        );
    }
    assert!(!keeps(&app, &hello().1));
}

#[test]
fn changing_options_name_the_select_once_and_offer_fixed_options() {
    let menu = |options| view(&format!("select aria-label=\"Plan\":\n        {options}"));
    assert_eq!(refused(&menu("option \"Team\"")), "");
    let changing = menu(
        "if true:\n          option \"Team\"\n        for id in [\"pro\"] key=id:\n          option id",
    );
    let refusals = admit(&changing, &App::default()).unwrap_err();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert!(refusals[0].message.contains("select.options"));
    assert!(refusals[0].message.contains("Use fixed options"));
    let parent = changing.regions[0].parent.unwrap();
    assert_eq!(
        refusals[0].sites,
        [exact_core_plan::AdmissionSite::Node(parent)]
    );
}

#[test]
fn a_refusal_names_each_place_once() {
    let plan = plan(
        "component App:\n  view:\n    column:\n      text \"a\" box-shadow=\"0 1px 2px #000\"\n      text \"b\" box-shadow=\"none\"\n",
    );
    let refusals = admit(&plan, &App::default()).unwrap_err();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].sites.len(), 2);
}

#[test]
fn a_window_reads_its_size_and_rejects_nonsense() {
    let dir = tempfile::tempdir().unwrap();
    let write = |window: &str| {
        let json = format!(
            r#"{{"app":{{"id":"a.b","name":"A"}},"host":{{"windows":{{"window":{window}}}}}}}"#
        );
        std::fs::write(dir.path().join("app.json"), json).unwrap();
        describe(dir.path(), false)
    };
    let app = write(r#"{"width":400,"minWidth":500}"#).unwrap();
    assert_eq!((app.window.width, app.window.min_width), (500., 500.));
    let kept = write(r#"{"keepRunning":true}"#).unwrap();
    assert!(kept.window.keep_running && !app.window.keep_running);
    let hides = plan("component App:\n  action go:\n    hideWindow()\n  view:\n    button press=go:\n      text \"Go\"\n");
    assert_eq!(admit(&hides, &kept).unwrap(), Runner::Standard);
    // A second start has to find the window, so the smallest program will not do.
    assert_eq!(admit(&hello().1, &kept).unwrap(), Runner::Standard);
    assert!(write(r#"{"keepRunning":"yes"}"#)
        .unwrap_err()
        .contains("boolean"));
    assert!(write(r#"{"width":0}"#).unwrap_err().contains("width"));
    assert!(write(r#"{"depth":3}"#).unwrap_err().contains("depth"));
}

#[test]
fn seeded_an_overlay_has_no_size_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let write = |window: &str| {
        let json = format!(
            r#"{{"app":{{"id":"a.b","name":"A"}},"host":{{"windows":{{"window":{window}}}}}}}"#
        );
        std::fs::write(dir.path().join("app.json"), json).unwrap();
        describe(dir.path(), false)
    };
    let app = write(r#"{"kind":"overlay","keepRunning":true}"#).unwrap();
    assert_eq!(app.window.kind, WindowKind::Overlay);
    // It has no taskbar button, so a second start has to find it.
    let over = write(r#"{"kind":"overlay"}"#).unwrap();
    let plan = hello().1;
    assert!(keeps(&over, &plan));
    let runner = admit(&plan, &over).unwrap();
    assert_eq!(runner, Runner::Standard);
    let art = Art::collect(dir.path(), &plan).unwrap();
    let bytes = encode(&over, &plan, &art).unwrap();
    assert_eq!(decode(&bytes, runner).unwrap().0, over);

    for size in ["width", "height", "minWidth", "minHeight"] {
        let refused = write(&format!(r#"{{"kind":"overlay","{size}":960}}"#)).unwrap_err();
        let named = format!("Remove host.windows.window.{size}.");
        assert!(refused.starts_with(&named), "{refused}");
    }
    let refused = write(r#"{"kind":"framed"}"#).unwrap_err();
    assert!(refused.contains("expected `overlay`"), "{refused}");
    // Every other app's package stays as it was.
    let framed = serde_json::to_value(write(r#"{"width":960}"#).unwrap()).unwrap();
    assert!(framed["window"].get("kind").is_none(), "{framed}");
}

#[test]
fn seeded_an_app_id_cannot_leave_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    for id in ["..", "a/b.c", "a..b", "con.app", "a.b ", "plain"] {
        let json = serde_json::json!({"app": {"id": id, "name": "A"}});
        std::fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        assert!(describe(dir.path(), false).is_err(), "{id}");
    }
}

#[test]
fn seeded_an_app_that_keeps_data_needs_its_own_id() {
    let plan = plan("component App:\n  state n = 0 persist\n  view:\n    text `${n}`\n");
    let folder = tempfile::tempdir().unwrap();
    let app = describe(folder.path(), false).unwrap();
    let refusals = admit(&plan, &app).unwrap_err();
    assert!(refusals[0].message.contains("app.id"), "{refusals:?}");
    assert!(admit(&hello().1, &app).is_ok());
    let app = App {
        id: "com.example.counter".into(),
        ..app
    };
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Standard);
}

#[test]
fn seeded_the_app_must_start_on_a_page_it_has() {
    let (app, plan) = hello();
    let app = App {
        start: "/settings".into(),
        ..app
    };
    let refusals = admit(&plan, &app).unwrap_err();
    assert!(refusals[0].message.contains("start_url"), "{refusals:?}");
}

#[test]
fn seeded_a_post_that_loads_a_page_is_refused() {
    let source = |use_it: &str| {
        plan(&format!(
            r#"source search(tag: string) -> string:
  url "https://example.com/search"
  method "POST"
  body json

component App:
{use_it}
"#
        ))
    };
    let app = App {
        id: "com.example.search".into(),
        start: "/".into(),
        ..App::default()
    };
    let read = source("  resource found = search(\"a\")\n  view:\n    text found");
    let refusals = admit(&read, &app).unwrap_err();
    assert!(refusals[0].message.contains("send"), "{refusals:?}");
    // The carrier sends only a GraphQL document that reads.
    let query = |argument: &str, body: &str| {
        let app_reads = format!("  state typed = \"{{ me }}\"\n  state on = true\n  resource found = search({argument})\n  view:\n    text found");
        let text = format!("source search(query: string) -> string:\n  url \"https://example.com/search\"\n  method \"POST\"\n{body}\ncomponent App:\n{app_reads}\n");
        admit(&plan(&text), &app).is_ok()
    };
    let json = "  body json\n";
    for argument in [
        "\"query { me }\"",
        "(on ? \"query { me }\" : \"query { you }\")",
    ] {
        assert!(query(argument, json), "{argument}");
    }
    assert!(!query("\"query { me }\"", ""));
    for argument in [
        "\"cats\"",
        "\"mutation { like }\"",
        "typed",
        "(on ? \"query { me }\" : \"mutation { like }\")",
    ] {
        assert!(!query(argument, json), "{argument}");
    }
    let write = source("  mutation found as shape string\n  action go:\n    send found = search(\"a\")\n  view:\n    button press=go:\n      text \"Go\"");
    assert_eq!(admit(&write, &app).unwrap(), Runner::Standard);
}

/// A popover that is not a menu of the notification area would never open.
#[test]
fn seeded_a_status_item_is_accepted_with_its_menu_alone() {
    const PAGE: &str = r#"component App:
  action hide:
    hideWindow()
  view:
    column -exact-menu-remove="status-quit":
      button -exact-menu="status" aria-label="Tools" title="Tools" popovertarget="tools" press=hide:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=hide popovertarget="tools" popovertargetaction="hide":
          text "Hide"
        hr
"#;
    let app = App::default();
    let accepted = plan(PAGE);
    assert_eq!(admit(&accepted, &app).unwrap(), Runner::Standard);
    // A second start has to find the hidden window.
    assert!(keeps(&app, &accepted));
    for (from, to, reason) in [
        ("\"status\" aria", "\"file\" aria", "only for a button with"),
        ("-exact-menu=\"status\" ", "", "only for a button with"),
        (
            "popovertarget=\"tools\" press",
            "press",
            "opens a popover only as the menu",
        ),
        (
            "role=\"menu\"",
            "role=\"dialog\"",
            "opens a popover only as the menu",
        ),
        (
            "popovertarget=\"tools\" popovertargetaction=\"hide\"",
            "popovertarget=\"tools\"",
            "opens a popover only as the menu",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replace(from, to)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// The plain program has no menu bar, and no program receives the Windows key.
#[test]
fn seeded_a_menu_bar_needs_the_standard_program_and_keys_that_windows_sends() {
    let app = App::default();
    let page = |attributes: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    column -exact-menu-keys=\"close-window=none\":\n      button \"Go\" {attributes} press=go\n"
        );
        plan(&source)
    };
    for (attributes, runner) in [
        ("", Runner::Plain),
        ("-exact-menu=\"file separator\"", Runner::Standard),
        ("-exact-menu=\"menu(Tools)\"", Runner::Standard),
        ("aria-keyshortcuts=\"Meta+S Control+S\"", Runner::Standard),
        ("aria-keyshortcuts=\"Alt+ArrowLeft\"", Runner::Standard),
    ] {
        assert_eq!(admit(&page(attributes), &app).unwrap(), runner);
    }
    for keys in [
        "\"Meta+S\"",
        "\"Alt+S\"",
        "\"F10\"",
        "(n == 0 ? \"Control+S\" : \"Meta+S\")",
    ] {
        let message = refused(&page(&format!("aria-keyshortcuts={keys}")));
        assert!(message.contains("Write `Mod`"), "{message}");
    }
}
