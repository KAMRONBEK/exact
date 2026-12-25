use crate::{component_factories::component_dom, regressions_tests::fixture};

fn source(read: &str) -> String {
    format!(
        r#"routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      button "Show" press=show
      if shown:
        text {read}
"#
    )
}

fn alias(read: &str) -> String {
    source(read).replace("  action show:", "  derive history = nav\n  action show:")
}

fn script(source: &str, path: &str, development: bool) -> String {
    let (_temp, mut request) = fixture(source);
    request.development = development;
    let site = crate::prepare(&request).unwrap();
    let file = format!("{}index.html", path.trim_start_matches('/'));
    let html = std::str::from_utf8(&site.files[&file]).unwrap();
    component_dom::extract_scripts(html)
}

fn page(source: &str, start: &str, dev: bool) -> String {
    let setup = r#"(()=>{
const location=new URL('https://example.orgPATH');
const history={replaceState(){},pushState(_,title,url){location.href=new URL(url,location)}};
globalThis.address=location;"#;
    script(source, start, dev).replacen("(()=>{", &setup.replace("PATH", start), 1)
}

fn press(source: &str, start: &str, expected: &str, destination: &str, dev: bool) {
    component_dom::run(
        &page(source, start, dev),
        &format!(
            r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Show']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['Show', '{expected}']);
assert.equal(address.pathname, '{destination}');
"#
        ),
    );
}

#[test]
fn reads_top_through_a_router_alias() {
    press(&alias("top(history).name"), "/", "home", "/", false);
}

#[test]
fn reads_router_fields_through_an_action_argument_and_a_saved_value() {
    let argument = source("title")
        .replace(
            "  action show:",
            r#"  state title = ""
  action show(history: Router):"#,
        )
        .replace(
            "shown = true",
            "shown = true\n    title = `${history.tab} ${history.tabs.length} ${history.next}`",
        )
        .replace("press=show", "press=show(nav)");
    let saved = source("`${saved.tab} ${saved.tabs.length} ${saved.next}`")
        .replace("  action show:", "  state saved = nav\n  action show:");
    for app in [argument, saved] {
        press(&app, "/", "home 1 1", "/", false);
        press(
            &app.replace("  about ", "    about "),
            "/",
            "home 1 1",
            "/",
            true,
        );
    }
}

#[test]
fn reads_selected_tab() {
    press(&source("nav.tab"), "/", "home", "/", false);
}

#[test]
fn reads_tabs() {
    press(&source("nav.tabs.length.toString()"), "/", "1", "/", false);
}

#[test]
fn reads_top_after_navigation() {
    let app = source("top(nav).name").replace(
        "shown = true",
        "shown = true\n    nav = go(nav, \"/about\")",
    );
    for dev in [false, true] {
        press(&app, "/", "about", "/about", dev);
    }
}

#[test]
fn reads_tab_fields_in_a_single_stack_session() {
    let app = source("`${nav.tab} ${nav.tabs.length}`").replace("  about ", "    about ");
    for dev in [false, true] {
        press(&app, "/", "home 1", "/", dev);
    }
}

#[test]
fn a_fixed_visit_needs_no_covering_rule() {
    let app = r#"routes nav:
  home "/" Home
  notfound render=build
component App:
  action follow(url: string):
    nav = nav
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      outlet
component Home:
  view:
    column:
      text "Home"
"#;
    assert!(!script(app, "/", false).contains("data-route-pane"));
    let only_home = app.replace("  notfound render=build\n", "");
    for verb in ["go", "push"] {
        let source = only_home.replace("= nav", &format!(r#"= {verb}(nav, "/")"#));
        let js = script(&source, "/", false);
        assert!(!js.contains("data-route-pane"), "{verb}");
        assert!(!js.contains("data-route-frame"), "{verb}");
    }
}

#[test]
fn a_loop_over_the_top_visit_keeps_its_frame_without_a_covering_rule() {
    let app = r#"routes nav:
  home "/"
  about "/about"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      for visit in [top(nav)] key=visit.id:
        column navigationKey=`${visit.id}`:
          text visit.name
          input value="" aria-label="Name"
"#;
    let js = script(app, "/", false);
    assert!(js.contains("'data-route-frame':k"));
    assert!(!js.contains("data-route-pane"));
}

#[test]
fn a_list_beside_a_stack_read_is_not_a_visit_stack() {
    let app = r#"routes nav:
  home "/":
    about "/about"
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      text stack(nav).length
      for item in ["A", "B"] key=item:
        if item != "":
          column navigationKey=item:
            text item
"#;
    let js = script(app, "/", false);
    assert!(!js.contains("data-route-pane"));
    assert!(!js.contains("function routeOwner("));
}

#[test]
fn a_page_with_its_own_pane_is_inert_below_another() {
    let routed = |routes: &str, pages: &str| {
        format!(
            r#"routes nav:
{routes}  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${{top(nav).id}}` navigate=follow:
{pages}component Home(visitId: string):
  view:
    column navigationKey=visitId:
      link "About" href="/about"
component About(visitId: string):
  view:
    column navigationKey=visitId:
      text "About"
"#
        )
    };
    // Both keys pass through a component prop, which the compiler keeps as a derive.
    let looped = routed(
        "  home \"/\"\n  about \"/about\"\n",
        r#"      for e in stack(nav) key=e.id:
        if e.name == "home":
          Home(visitId=`${e.id}`)
        else:
          About(visitId=`${e.id}`)
"#,
    );
    let named_stack = looped.replace(
        "for e in stack(nav)",
        "let visits = stack(nav)\n      for e in visits",
    );
    let text_key = looped.replace("key=e.id:", "key=e.id.toString():");
    let outlet = routed(
        "  home \"/\" Home\n  about \"/about\" About\n",
        "      outlet\n",
    );
    let alias = routed(
        "  tab home \"/\"\n  tab about \"/about\"\n",
        r#"      let r = nav
      for t in r.tabs key=t.name:
        for e in t.stack key=e.id:
          let id = e.id.toString()
          if e.name != "":
            column navigationKey=id:
              text e.name
"#,
    );
    let named_tabs = alias.replace("for t in r.tabs", "let tabs = r.tabs\n      for t in tabs");
    let tabs = include_str!("../tests/routes/tab-outlet.contract");
    for (source, home, about) in [
        (looped.as_str(), 0, 1),
        (&named_stack, 0, 1),
        (&text_key, 0, 1),
        (&outlet, 0, 1),
        (&alias, 1, 1),
        (&named_tabs, 1, 1),
        (tabs, 1, 2),
    ] {
        let (_temp, mut request) = fixture(source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        for (file, inert) in [("index.html", home), ("about/index.html", about)] {
            let html = std::str::from_utf8(&site.files[file]).unwrap();
            assert_eq!(
                html.matches("data-route-pane inert").count(),
                inert,
                "{file}\n{source}"
            );
            // The visit that owns a node is read from its frame, or from the pane that is one.
            let frame = ["'data-route-frame':k", "node.matches('[data-route-pane]')"];
            assert!(frame.iter().any(|f| html.contains(f)), "{file}\n{source}");
        }
    }
}

#[test]
fn a_second_document_binds_its_own_stack_and_tab() {
    let app = alias("`${top(history).name} ${history.tab} ${history.tabs.length} ${depth(nav)} ${stack(nav).length}`");
    press(&app, "/about/", "about home 1 2 2", "/about/", false);
}

#[test]
fn local_actions_can_run_as_turns_on_both_build_routes() {
    let counter = "state count = 0";
    let conditional = "action run:\n    if count < 3:\n      count = count + 1";
    let pair = "action run(a: number, b: number):\n    count = a + b";
    let record = "action run:\n    p = p with { n: p.n + 1 }";
    for (state, action, call, value, values) in [
        (counter, conditional, "run", "count", "[1,2,3,3]"),
        (counter, pair, "run(1, 2)", "count", "[3]"),
        ("state p = P(n=0)", record, "run", "p.n", "[1,2]"),
    ] {
        let app = format!(
            r#"type P = {{ n: number }}
routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  {state}
  {action}
  view:
    column:
      button "Run" press={call}
      text {value}.toString()
"#
        );
        for path in ["/", "/about/"] {
            component_dom::run(
                &page(&app, path, false),
                &format!(
                    r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Run', '0']);
for (const value of {values}) {{
    buttons(root)[0].onclick(ev());
    assert.deepEqual(walk(root), ['Run', String(value)]);
}}
"#
                ),
            );
        }
    }
}

const MIXED: &str = r#"routes nav:
  home "/" render=build
  counter "/counter" render=build
  about "/about" render=build
component App:
  state count = 0
  action run:
    if count < 3:
      count = count + 1
  action add:
    count = count + 1
  view:
    column:
      if top(nav).name == "home":
        button "Run" press=run
        text count.toString()
      elif top(nav).name == "counter":
        button "Add" press=add
        text count.toString()
      else:
        text "About"
"#;

#[test]
fn a_local_turn_only_ships_on_the_route_that_needs_it() {
    component_dom::run(
        &page(MIXED, "/", false),
        r#"
buttons(root)[0].onclick(ev());
require('node:assert/strict').deepEqual(walk(root), ['Run', '1']);
"#,
    );
    assert!(script(MIXED, "/about/", false).is_empty());
    let simple = MIXED.replace("if count < 3:\n      ", "");
    assert_eq!(
        script(MIXED, "/counter/", false),
        script(&simple, "/counter/", false)
    );
}

fn sibling_read(init: &str, action: &str, label: &str) -> String {
    let source = MIXED
        .replace(
            "  action run:",
            &format!("  state other = {init}\n  action run:"),
        )
        .replace("if count < 3:\n      count = count + 1", action)
        .replace("      else:", &format!("        text {label}\n      else:"));
    format!("type P = {{ n: number }}\n{source}")
}

fn check_fixed_label(app: &str) {
    let (_temp, mut request) = fixture(app);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["counter/index.html"]).unwrap();
    assert!(html.contains(">7<"));
    assert_eq!(
        component_dom::extract_scripts(html),
        script(MIXED, "/counter/", false)
    );
}

const RECORD_WRITE: &str = "other = other with { n: other.n + 1 }";

#[test]
fn a_direct_sibling_keeps_a_record_field_in_markup() {
    check_fixed_label(&sibling_read("P(n=7)", RECORD_WRITE, "other.n.toString()"));
}

#[test]
fn a_direct_sibling_keeps_a_scalar_written_elsewhere_in_markup() {
    check_fixed_label(&sibling_read(
        "7",
        "if other < 9:\n      other = other + 1",
        "other.toString()",
    ));
}

#[test]
fn a_sibling_can_need_turns_for_its_label() {
    for (app, before, after) in [
        (
            MIXED.replace("      else:", "        text count.toFixed(2)\n      else:"),
            "0.00",
            "1.00",
        ),
        (
            sibling_read("P(n=7)", RECORD_WRITE, "(other.n + count).toString()"),
            "7",
            "8",
        ),
    ] {
        component_dom::run(
            &page(&app, "/counter/", false),
            &format!(
                r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Add', '0', '{before}']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['Add', '1', '{after}']);
"#
            ),
        );
    }
}

#[test]
fn direct_siblings_still_refuse_repeated_buttons() {
    let button = r#"button "Add" press=add"#;
    let app = MIXED.replace(
        button,
        &format!("for i in [1, 2] key=i:\n          {button}"),
    );
    let (_temp, mut request) = fixture(&app);
    request.development = false;
    let errors = crate::prepare(&request)
        .err()
        .expect("two buttons share one site");
    assert_eq!(errors[0].id, "web.repeated-active-site");
    let range = errors[0].range.as_ref().unwrap();
    assert_eq!(&app[range.start..range.end], button);
}

#[test]
fn direct_siblings_still_check_route_lengths() {
    let app = MIXED
        .replace("about \"/about\"", "auto \"/about\"")
        .replace("text \"About\"", "box width=top(nav).name");
    let (_temp, mut request) = fixture(&app);
    request.development = false;
    let error = crate::regressions_tests::refused(&request, "finite constant alternatives");
    let range = error.range.unwrap();
    assert_eq!(&app[range.start..range.end], "width");
}

#[test]
fn an_unreachable_fallback_does_not_block_local_actions() {
    let app = MIXED
        .replace("  about \"/about\" render=build\n", "")
        .replace("press=add", "press=run")
        .replace("text \"About\"", "button \"Fallback\" press=run");
    for app in [
        app.replace("column:", "column:\n      box width=count"),
        app,
    ] {
        let (_temp, mut request) = fixture(&app);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        for (file, label) in [("index.html", "Run"), ("counter/index.html", "Add")] {
            let html = std::str::from_utf8(&site.files[file]).unwrap();
            assert!(html.contains(label));
            assert!(!html.contains(">Fallback<"));
        }
    }
}

#[test]
fn a_route_name_predicate_keeps_local_actions_on_their_own_page() {
    let counter = script(MIXED, "/counter/", false);
    for test in [r#"name.startsWith("ho")"#, r#"name.endsWith("me")"#] {
        let app = MIXED.replace(r#"name == "home""#, test);
        assert!(script(&app, "/about/", false).is_empty());
        assert_eq!(script(&app, "/counter/", false), counter);
    }
}

#[test]
fn a_read_only_sibling_keeps_the_initial_value_in_markup() {
    let app = MIXED
        .replace(r#"name == "home""#, r#"name.startsWith("home")"#)
        .replace(r#"text "About""#, "text count.toString()");
    let record = format!(
        "type P = {{ n: number }}\n{}",
        app.replace("count = 0", "count = P(n=0)")
            .replace("count < 3", "count.n < 3")
            .replace("count + 1", "count with { n: count.n + 1 }")
            .replace("count.toString()", "count.n.toString()")
    );
    for app in [app, record] {
        let (_temp, mut request) = fixture(&app);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["about/index.html"]).unwrap();
        assert!(html.contains(">0<"));
        assert!(!html.contains("<script"));
    }
}

#[test]
fn an_unsupported_local_action_identifies_its_button() {
    let app = MIXED.replacen("count + 1", "formatDecimal(count, 0).length", 1);
    let (_temp, mut request) = fixture(&app);
    request.development = false;
    let error = crate::regressions_tests::refused(&request, "FormatDecimal");
    let range = error.range.unwrap();
    assert_eq!(&app[range.start..range.end], r#"button "Run" press=run"#);
}

#[test]
fn unused_router_reads_and_moves_do_not_change_a_local_script() {
    let baseline = source("\"visible\"");
    let dead = baseline.replace(
        "  action show:",
        r#"  derive history = nav
  derive label = top(history).name
  derive tabs = nav.tabs
  action unused:
    nav = back(nav)
  action show:"#,
    );
    assert_eq!(script(&baseline, "/", false), script(&dead, "/", false));
    for body in [
        "if false:\n      nav = go(nav, \"/about\")",
        "let unused = go(nav, \"/about\")",
    ] {
        let app = baseline.replace("shown = true", &format!("shown = true\n    {body}"));
        assert!(!script(&app, "/", false).contains("function routeMove("));
    }
}

#[test]
fn a_push_with_no_back_button_commits_the_route() {
    let app = r#"routes nav:
  home "/"
    item "/item/:id"
component App:
  action more:
    nav = push(nav, "/item/7")
  action back:
    nav = back(nav)
  view:
    column:
      button "Show" press=more
      text top(nav).name
"#;
    for app in [
        app.to_owned(),
        app.replace("component App:", "  notfound\ncomponent App:"),
    ] {
        component_dom::run(
            &page(&app, "/", false),
            r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Show', 'home']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['Show', 'item']);
assert.equal(address.pathname, '/item/7');
"#,
        );
    }
}

#[test]
fn selecting_route_bindings_does_not_reenter_row_pruning() {
    let app = r#"routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state size = 20
  action grow:
    size = size + 1
  view:
    column:
      button "Show" press=grow width=size
      for x in [1] key=x:
        if x == 1:
          Value(size=size)
          Value(size=size)
component Value(size: number):
  view:
    text "Ready"
"#;
    component_dom::run(
        &page(app, "/", false),
        r#"
const assert = require('node:assert/strict');
const button = buttons(root)[0];
assert.equal(button.getAttribute('style'), 'width:20px;');
button.onclick(ev());
assert.equal(button.getAttribute('style'), 'width:21px;');
assert.deepEqual(walk(root), ['Show', 'Ready', 'Ready']);
"#,
    );
}

#[test]
fn cold_split_only_sizes_the_last_visit_in_the_first_column() {
    use super::{split::append_cold_split_attrs, Plan};
    use exact_core_engine::project_static_snapshot_at;

    let source = r#"routes nav:
  folders "/" ?folder: uint = 1 split width=240 minWidth=600:
    note "/note"
component App:
  view:
    text top(nav).url
"#;
    let raw = contract::compile(source).unwrap();
    let routes = exact_core_route::Routes::new(&raw).unwrap();
    let table = &routes.table;
    let (mut router, _) = table.launch("/", false);
    for url in ["/?folder=2", "/note"] {
        let (next, refusal) = exact_route::push(table, router, url);
        assert!(refusal.is_none());
        router = next;
    }
    let slots = [("nav", routes.value(&router))];
    let snapshot = project_static_snapshot_at(&raw, "/note", None, &slots).unwrap();
    let plan = Plan::new(&raw);
    for (visit, col, list) in [("0", 0, false), ("1", 0, true), ("2", 1, false)] {
        let mut attrs = String::new();
        append_cold_split_attrs(
            &plan,
            &snapshot,
            Some(visit),
            false,
            col == 0,
            None,
            &mut attrs,
        );
        let column = format!(r#"data-route-col="{col}""#);
        assert!(attrs.contains(&column), "{attrs}");
        assert_eq!(attrs.contains("data-route-list"), list, "{attrs}");
    }
}

#[test]
fn shared_buttons_read_their_arguments_only_on_the_selected_route() {
    let source = r#"routes nav:
  home "/" render=build
  stats "/stats" render=request
  item "/items/:id" render=request
component App:
  state count = 1
  state saved = 0
  derive current = top(nav)
  action keep(value: number):
    saved = value
  action bump:
    count = count + 1
  view:
    column:
      link "Stats" href=path("stats")
      if current.name == "stats":
        Press(name="One", hit=keep(count))
        Press(name="Two", hit=keep(count))
        button "Change" press=bump
        text saved.toString()
component Press(name: string, hit: action()):
  view:
    button name press=hit
"#;
    component_dom::run(
        &page(source, "/stats/", false),
        r#"
const assert = require('node:assert/strict');
const press = index => buttons(root)[index].onclick(ev());
assert.deepEqual(walk(root), ['Stats', 'One', 'Two', 'Change', '0']);
press(0);
assert.equal(walk(root).at(-1), '1');
press(2);
press(1);
assert.equal(walk(root).at(-1), '2');
press(2);
press(0);
assert.equal(walk(root).at(-1), '3');
"#,
    );
}

// The key on a page's root element lets the script cover the page below, so the script is the
// one that separate components get.
#[test]
fn two_routes_can_name_one_page_component() {
    let shared = r#"routes nav
  home "/" Page
    render=build
  far "/far" Page
    render=build
  notfound Page
    render=build
component App
  action open
    nav = push(nav, path("far"))
  action leave
    nav = back(nav)
  view
    column
      button "Open" press=open
      button "Leave" press=leave
      outlet
component Page
  state count = 0
  action more
    count = count + 1
  view
    column
      button "More" press=more
      text `Count ${count}`
"#;
    let (app, body) = shared.split_once("component Page").unwrap();
    let app = app
        .replace("\"/\" Page", "\"/\" Home")
        .replace("\"/far\" Page", "\"/far\" Far");
    let separate = ["Home", "Far", "Page"].map(|name| format!("component {name}{body}"));
    let separate = format!("{app}{}", separate.concat());
    for path in ["/", "/far/"] {
        assert!(
            page(shared, path, false) == page(&separate, path, false),
            "{path}"
        );
    }
}

// A component that a route names can also stand under a key, where it keeps a frame.
#[test]
fn a_page_component_reads_the_router_in_a_keyed_frame() {
    let app = r#"routes nav
  home "/" Place
    render=build
  far "/far" Place
    render=build
  notfound render=build
component App
  state selected = 1
  action other
    selected = selected + 1
  view
    column
      button "Other" press=other
      Place() key=selected
      outlet
component Place
  state count = 0
  action more
    count = count + 1
  view
    column
      button "More" press=more
      text `${top(nav).name} ${count}`
"#;
    // The script also adds a style, which the check does not read.
    let head = "(()=>{document.head={insertAdjacentHTML(){}};";
    for dev in [false, true] {
        component_dom::run(
            &page(app, "/", dev).replacen("(()=>{", head, 1),
            r#"
const assert = require('node:assert/strict');
const press = name => buttons(root).find(b => walk(b).includes(name)).onclick(ev());
const lines = () => walk(root).filter(t => /\d$/.test(t));
assert.deepEqual(lines(), ['home 0', 'home 0']);
press('More');
assert.deepEqual(lines(), ['home 1', 'home 0']);
press('Other');
assert.deepEqual(lines(), ['home 0', 'home 0']);
"#,
        );
    }
}
