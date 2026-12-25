use super::*;
fn covered_view() -> String {
    let compiled = contract::compile(
        "component App\n  state count = 0\n  view\n    column\n      text `${count}`\n",
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.binding_graph.set(true);
    hidden(
        &plan,
        0,
        &Scope::default(),
        ",inert:covered",
        false,
        "sample()".into(),
        &mut Default::default(),
    )
    .unwrap()
}

/// The cache of a view without scopes, with every store.
pub(crate) fn plain_runtime() -> String {
    crate::tests::form(RUNTIME, &["region", "region-cache", "derives"])
}

fn covered_runtime(seed: &str) -> String {
    let runtime = plain_runtime();
    if seed == "excess" {
        assert_eq!(runtime.matches("const value=compute();").count(), 2);
        runtime.replace(
            "const value=compute();",
            "const value=(compute(),compute());",
        )
    } else {
        runtime
    }
}

#[test]
fn covered_token_edits_match_fresh_rows_and_refuse_stale_and_excess_work() {
    let view = covered_view();
    for seed in ["", "stale", "excess", "cold-mount"] {
        let view = if seed == "cold-mount" {
            crate::events::replace_once(&view, "visible||", "visible||!regionCache.size||").unwrap()
        } else {
            view.clone()
        };
        let runtime = covered_runtime(seed);
        let edit = include_str!("host-edit.js");
        let edit = if seed == "stale" {
            crate::events::replace_once(
                edit,
                "node.setAttribute('style',value+node._hostStyleSuffix);",
                "",
            )
            .unwrap()
        } else {
            edit.into()
        };
        let script = format!(
            r#"{EQUALITY}{runtime}
const $work={{}},hostStyles={{0:'blue'}},hidden=false;let hostSites=[],covered=false,k='',n=0,s0=0,visits=0,writes=0;
let nodes,hostApplied=0,hostStamp=1;
const self={{}},r={{contains:node=>node.isConnected,querySelectorAll:()=>nodes}};
{edit}
function hostAdvance(){{hostApplied++;}}
function sample(){{return Array.from({{length:n}},(_,id)=>{{visits++;return {{id,text:'row '+id,attrs:{{'data-site':0,style:'!'}}}};}});}}
const view=()=>{{s0=n;return {view};}};
for(const size of [8,64])for(const phase of ['warm','cold','delayed']){{bindingCache.clear();regionCache.clear();hostStyles[0]='blue';visits=0;covered=phase!=='warm';
 n=phase==='delayed'?0:size;if(view().length!==(covered?0:n))process.exit(3);
 n=size;if(covered&&view().length)process.exit(3);covered=false;
 if(view().length!==n)process.exit(3);covered=true;
 const rows=view();nodes=rows.map(row=>{{
   const node={{isConnected:true,dataset:{{site:'0'}},style:'',getAttribute(){{return this.style}},setAttribute(_,value){{this.style=value;writes++}}}};
   hostBindStyle(node,0,row.attrs.style);return node;
 }});
 const start=performance.now(),before=visits;writes=0;hostSetTokens({{0:'red'}},[]);
 if(nodes.some(node=>node.style!=='red!'))process.exit(1);
 for(let i=0;i<8;i++)view();
 if(before!==n||visits!==before||writes!==n)process.exit(2);
 console.log(JSON.stringify({{n,phase,visits:visits-before,writes,ms:performance.now()-start}}));
 for(const node of nodes)node.isConnected=false;}}
"#
        );
        let output = crate::tests::bun::run(&script);
        assert_eq!(
            output.status.code(),
            Some(match seed {
                "" => 0,
                "stale" => 1,
                "excess" => 2,
                _ => 3,
            }),
            "{seed}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "covered token acceptance {seed:?}: {}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
#[test]
fn covered_text_read_matches_fresh_with_one_changed_walk_and_no_repeat_work() {
    let view = covered_view();
    for seed in ["", "stale-read", "excess"] {
        let hook = "||(typeof hostReading!=='undefined'&&hostReading&&regionCache.has(id+'|'+key))";
        assert_eq!(view.matches(hook).count(), 1);
        let view = if seed == "stale-read" {
            view.replace(hook, "")
        } else {
            view.clone()
        };
        let runtime = covered_runtime(seed);
        let script = format!(
            r#"{EQUALITY}{runtime}
const $work={{}},hostStyles={{0:''}},k='';let covered=false,hostReading=false,s0=0,n=0,visits=0;
function sample(){{return Array.from({{length:n}},(_,id)=>{{visits++;return {{text:String(s0),attrs:{{'data-site':0,style:''}}}};}});}}
const view=()=>{view};
for(n of [8,64]){{bindingCache.clear();regionCache.clear();covered=false;s0=0;view();covered=true;s0=1;
 const start=performance.now(),before=visits;view();if(visits!==before)process.exit(3);
 hostReading=true;const actual=view(),changed=visits-before;
 const fresh=sample();if(JSON.stringify(actual)!==JSON.stringify(fresh))process.exit(1);
 const after=visits;for(let i=0;i<8;i++)view();hostReading=false;
 if(changed>n||visits!==after)process.exit(2);
 console.log(JSON.stringify({{n,changed,repeat:visits-after,ms:performance.now()-start}}));}}
"#
        );
        let output = crate::tests::bun::run(&script);
        assert_eq!(
            output.status.success(),
            seed.is_empty(),
            "{seed}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "covered read law {seed:?}: {} {}",
            output.status,
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

#[test]
fn a_media_rule_can_drop_the_viewport_and_keep_the_row_index() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let raw = source.replace("i == current", "i < current");
    for (app, indexed) in [(source, true), (raw.as_str(), false)] {
        let (_temp, mut request) = crate::regressions_tests::fixture(app);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("@media (width >= 840px)"));
        assert!(!html.contains("platformSample"));
        assert_eq!(html.contains("function viewportEach("), indexed);
    }
}

#[test]
fn split_navigation_omits_the_row_index_only_when_active() {
    let source = include_str!("../tests/routes/declared-split.contract")
        .replace(
            r#"tab home "/" "#,
            r#"tab home "/" split width=280 minWidth=600 "#,
        )
        .replace(" navigationSplit=280", "")
        .replace(
            "  state label",
            "  state picked = 0\n  action pick(i: number):\n    picked = i\n  state label",
        )
        .replace(
            "      for visit in stack",
            r#"      column:
        for i in [1,2] key=i:
          row:
            text (i == picked ? "Selected" : "Available")
            button `Pick ${i}` press=pick(i)
      for visit in stack"#,
        );
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    for fragment in [false, true] {
        request.fragment = fragment.then(|| "mount".into());
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("Pick 1"));
        assert_eq!(html.contains("function viewportList("), fragment);
        assert_eq!(html.contains("function viewportEach("), fragment);
    }
}

#[test]
fn viewport_rollback_leaves_list_captions_intact() {
    let caption =
        "const saved=snapshot();function cacheRefuse(){turn.error=error;}return verdict;}";
    let source =
        include_str!("../tests/route-loading/search/app.contract").replace("Pick", caption);
    let (_temp, mut request) = crate::regressions_tests::fixture(&source);
    for development in [false, true] {
        request.development = development;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains(&format!(">{caption}<")));
        let emitted = |code: &str| {
            site.files
                .values()
                .any(|bytes| std::str::from_utf8(bytes).is_ok_and(|s| s.contains(code)))
        };
        assert!(emitted(&format!(r#"text:"{caption}""#)));
        assert!(emitted("const saved=snapshot();viewportBegin();"));
        assert!(emitted("function cacheRefuse(){viewportRollback();"));
        assert!(emitted("turn.error=error;}viewportEnd();return verdict;}"));
    }
}

#[test]
fn cache_refusal_requires_one_rollback_anchor() {
    assert!(rollback("function putBack(saved){", false).is_ok());
    assert!(rollback("restore(saved);turn.error=error;", true).is_ok());
    for source in ["", "function putBack(saved){function putBack(saved){"] {
        assert!(rollback(source, false).is_err());
        assert!(rollback(source, true).is_err());
    }
}
#[test]
fn seeded_binding_hooks_require_each_anchor_once() {
    let source = crate::control_emission::row_runtime();
    let pins = "if(row.pins)pinChildren(node,row);";
    let placement = crate::control_emission::ROW_PLACEMENT;
    assert!(dom(&source, true, pins, true, placement).is_ok());
    for from in [
        crate::control_emission::CLAIM,
        "function patch(parent,rows){",
        "for(const row of rows){let node=",
        "old.delete(row.key);if(!node)",
        "node._press=row.press;",
    ] {
        for to in [String::new(), from.repeat(2)] {
            assert!(dom(&source.replace(from, &to), true, pins, true, placement).is_err());
        }
    }
}

pub(crate) const TEXT_BUTTON: &str = r#"component App:
  state name = "Apple"
  action clear:
    name = ""
  view:
    column:
      text (name.startsWith("Ap") ? "starts" : "other") testId="start"
      text (name.endsWith("le") ? "ends" : "other") testId="end"
      text (name.isEmpty() ? "empty" : name) testId="empty"
      button "Clear" press=clear testId="run"
"#;

#[test]
fn live_text_predicates_publish_with_the_runners_labels() {
    use crate::expr_tests::{build, days::BUILD_ROUTE, engine};

    let ids = ["start", "end", "empty"].map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{TEXT_BUTTON}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["start"], "starts");
        assert_eq!(labels["end"], "ends");
        assert_eq!(labels["empty"], "Apple");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        for call in [".startsWith(", ".endsWith(", ".length===0"] {
            assert!(html.contains(call), "{call} missing for {source}");
        }
    }
}

const BUILD_ROUTES: &str =
    "routes nav:\n  home \"/\" render=build\n  about \"/about\" render=build\n";

fn counter(routes: &str, attribute: &str, sibling: &str, fragment: bool) -> String {
    let source = format!(
        r#"{routes}component App:
  state count = 3
  state total = 10
  action dec:
    count = count - 1
  view:
    column:
      button "Minus" press=dec {attribute}
      text count.toString()
      {sibling}
"#
    );
    let (_dir, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    request.fragment = fragment.then(|| "host".into());
    let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
    let path = if routes.is_empty() {
        "index.html"
    } else {
        "about/index.html"
    };
    String::from_utf8(site.files[path].clone()).unwrap()
}

fn press_counter(html: &str, check: &str) {
    assert!(!html.contains("function turn("));
    let js = crate::component_factories::component_dom::extract_scripts(html);
    crate::tests::run_js(&format!(
        r#"import assert from 'node:assert/strict';
const nodes = new Map(), root = {{querySelector: key => nodes.get(key)}};
const script = {{parentElement:root, parentNode:root, remove(){{}}, replaceWith(){{}}}};
const document = {{currentScript:script, head:{{querySelector(){{}}}}, title:'Host'}};
new HTMLRewriter().on('[data-x]', {{element(e) {{
  const attrs = new Map(e.attributes);
  nodes.set('[data-x="' + attrs.get('data-x') + '"]', {{
    firstChild:{{}},
    getAttribute: key => attrs.get(key),
    setAttribute: (key, value) => attrs.set(key, String(value))
  }});
}}}}).transform({html});
{js}
const [button, label, progress] = nodes.values();
for (const count of [2,1]) {{
  button.onclick({{stopPropagation(){{}}}});
  assert.equal(label.firstChild.data, String(count));
  {check}
}}"#,
        html = crate::resource::quote(html),
    ));
}

#[test]
fn counter_title_uses_turns_when_the_scalar_emitter_cannot_format_it() {
    use crate::component_factories::component_dom;
    let title = "title=count.toFixed(2)";
    let plain = counter("", title, "", false);
    press_counter(
        &plain,
        "assert.equal(button.getAttribute('title'), count.toFixed(2))",
    );
    let routed = counter(BUILD_ROUTES, title, "", false);
    assert!(routed.contains("function turn("));
    component_dom::run(
        &component_dom::extract_scripts(&routed),
        r#"
for (const title of ['2.00', '1.00']) {
  buttons(root)[0].onclick(ev());
  if (buttons(root)[0].getAttribute('title') !== title) throw Error(title);
}"#,
    );
}

#[test]
fn counter_progress_keeps_a_fixed_maximum_in_the_markup() {
    let html = counter("", "", "progress value=count max=total", false);
    assert_eq!(html, counter("", "", "progress value=count max=10", false));
    press_counter(
        &html,
        r#"
  assert.equal(progress.getAttribute('value'), String(count));
  assert.equal(progress.getAttribute('max'), '10');"#,
    );
}

#[test]
fn counter_skips_a_binding_in_an_unreachable_arm() {
    let html = counter(
        "",
        "",
        "if false:\n        input aria-label=\"Note\" disabled=(count > 2)",
        false,
    );
    assert!(!html.contains("<input") && !html.contains("toggleAttribute"));
    press_counter(&html, "");
}

#[test]
fn counter_updates_its_own_title_and_leaves_a_host_title_alone() {
    let head = "head title=count.toString()";
    let html = counter("", "", head, true);
    assert_eq!(html, counter("", "", "", true));
    press_counter(&html, "assert.equal(document.title, 'Host')");
    press_counter(
        &counter("", "", head, false),
        "assert.equal(document.title, String(count))",
    );
}

#[test]
fn a_scalar_press_can_update_each_control_property_on_its_own() {
    for (attribute, sibling) in [
        ("disabled=(count == 0)", ""),
        ("aria-expanded=(count > 0)", ""),
        ("aria-label=count.toString()", ""),
        ("title=count.toString()", ""),
        (
            "",
            r#"input aria-label="Note" placeholder=count.toString()"#,
        ),
        ("", r#"input aria-label="Note" disabled=(count == 0)"#),
        ("", "progress value=count max=10"),
    ] {
        for routes in ["", BUILD_ROUTES] {
            let html = counter(routes, attribute, sibling, false);
            assert!(html.contains("<script"), "{attribute} {sibling}");
            assert!(!html.contains("function turn("), "{attribute} {sibling}");
        }
    }
}

#[test]
fn a_reference_outside_the_small_script_needs_a_finite_target() {
    let source = r#"component App:
  state id = "a"
  action change:
    id = "b"
  view:
    column:
      text "Alpha" id="a"
      text "Beta" id="b"
      button "Change" press=change aria-controls=id
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let d = crate::regressions_tests::refused(&request, "id reference is not constant");
    let range = d.range.unwrap();
    assert_eq!(&source[range.start..range.end], "aria-controls");

    let finite = source.replace(
        "aria-controls=id",
        r#"aria-controls=(id == "a" ? "a" : "b")"#,
    );
    let (_dir, mut request) = crate::regressions_tests::fixture(&format!("{BUILD_ROUTES}{finite}"));
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    for path in ["index.html", "about/index.html"] {
        let html = std::str::from_utf8(&site.files[path]).unwrap();
        assert!(html.contains("function turn("), "{path}");
    }
}

#[test]
fn scalar_handlers_check_the_division_once_before_writing() {
    let (_dir, mut request) = crate::regressions_tests::fixture(
        r#"component App:
  state denom = 1
  derive ratio = 10 / denom
  derive label = ratio == 5 ? "five" : "other"
  action zero:
    denom = 0
  view:
    column:
      button "Zero" press=zero
      text label
"#,
    );
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert_eq!(html.matches("10/v0").count(), 1, "{html}");
}

#[test]
fn scroll_and_view_timeline_rows_print_as_css() {
    let (_dir, mut req) = crate::regressions_tests::fixture(
        r#"keyframes grow:
  from scale=0.5
  to scale=1

component App:
  view:
    column timeline-scope="--feed":
      scroll height=100 scroll-timeline-name="--feed":
        view height=400 view-timeline="--card y 10% auto"
      view animation="grow 1s linear both" animation-timeline="--feed" animation-range="0% 50%" width=10 height=10
"#,
    );
    req.development = false;
    let site = crate::prepare(&req).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(!html.contains("<script"), "{html}");
    for css in [
        "timeline-scope:--feed;",
        "scroll-timeline-name:--feed;",
        "view-timeline-name:--card;",
        "view-timeline-axis:y;",
        "view-timeline-inset:10% auto;",
        "animation-timeline:--feed;",
        "animation-range:normal 50%;",
    ] {
        assert!(html.contains(css), "{css}: {html}");
    }
}

#[test]
fn named_clock_timelines_cannot_be_published_as_css() {
    let (_dir, req) = crate::regressions_tests::fixture(
        r#"timeline Pending
component App:
  view:
    view animation-timeline=Pending
"#,
    );
    let result = crate::build(&req);
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Findings,
        "{:?}",
        result.findings
    );
    let diagnostic = &result.findings[0];
    assert_eq!(diagnostic.id, "web.static-required");
    assert!(
        diagnostic.message.contains("-exact-clock(Pending)"),
        "{diagnostic:?}"
    );
    assert!(!req.out.exists());
}

#[test]
fn a_scroll_timeline_range_can_change_without_changing_the_animation() {
    let (_dir, mut req) = crate::regressions_tests::fixture(
        r#"keyframes grow:
  from scale=0.5
  to scale=1
component App:
  state short = true
  action toggle:
    short = !short
  view:
    scroll height=100:
      button "Toggle" press=toggle
      view height=400 animation="grow 1s linear both" animation-timeline="scroll()" animation-range=(short ? "0% 50%" : "0% 100%")
"#,
    );
    req.development = false;
    let site = crate::prepare(&req).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains("animation-range:normal 50%;"), "{html}");
    assert!(html.contains("animation-range:normal;"), "{html}");
}

#[test]
fn a_routed_link_takes_a_live_authored_colour() {
    let app = r##"theme:
  ink="#771177"
routes nav:
  home "/"
    about "/about"
component App:
  state c = "#ff0000"
  action follow(u: string):
    nav = go(nav, u)
    c = "#0000ff"
  view:
"##;
    let root = r#"    link navigationKey=top(nav).id.toString() navigate=follow href=path("about") color=c:
      text "About"
"#;
    let nested = r#"    column color="ink" navigationKey=top(nav).id.toString() navigate=follow:
      link href=path("about") color=c:
        text "About"
      link href=path("about") color=c:
        text "About" color-scheme="dark"
"#;
    let html = crate::expr_tests::build(&format!("{app}{nested}")).unwrap();
    let (snapshot, _) = html.rsplit_once("<script>").unwrap();
    assert!(snapshot.contains("color:#ff0000ff;"), "{snapshot}");

    let view = |body: &str| {
        let compiled = contract::compile(&format!("{app}{body}")).unwrap();
        crate::resource::children(&Plan::new(&compiled), None, None, &mut Default::default())
            .unwrap()
    };
    let root = view(root);
    let nested = view(nested);
    let probe = format!(
        r#"import assert from 'node:assert/strict';
const k = '';
const links = s0 => [({root})[0], ...({nested})[0].children];
for (const colour of ['#ff0000', '#0000FF']) {{
  const rows = links(colour);
  for (const link of rows) assert(link.attrs.style.includes('color:' + colour + ';'));
  assert(rows[2].attrs.style.includes('--exact-mode-c:initial;'));
}}
assert.throws(() => links('blue'), /Expected #RRGGBB/);
"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn rows_of_a_shared_component_follow_its_parameters() {
    let compiled = contract::compile(
        r#"component App:
  state n = 0
  action add(by: number):
    n = n + by
  view:
    column:
      Card(label=`p${n}`, add=add(n)):
        Caption(value=`c${n}`)
      Card(label="x", add=add(1)):
        Caption(value="y")
component Caption(value: string):
  view:
    text value
component Card(label: string, add: action):
  slot
  view:
    column:
      text label
      button "Add" press=add
      children
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let mut census = Default::default();
    let view = crate::resource::children(&plan, None, None, &mut census).unwrap();
    let functions = census.view_functions.take();
    let runtime = plain_runtime();
    crate::tests::run_js(&format!(
        r#"import assert from 'node:assert/strict';
{EQUALITY}{runtime}{functions}
const k='',turn=run=>run();
let s0=0;
const rows=()=>{view};
const leaves=row=>row.children ? row.children.flatMap(leaves) : [row];
const read=()=>rows().flatMap(leaves);
const text=rows=>rows.map(row=>row.text).join(' ');
const first=read();
assert.equal(text(first), 'p0 Add c0 x Add y');
s0=3;
const next=read();
assert.equal(text(next), 'p3 Add c3 x Add y');
assert.strictEqual(next.at(-1), first.at(-1), 'reuse the unchanged caption');
"#
    ));
}

#[test]
fn a_shared_root_can_declare_one_document_fit() {
    let source = r#"component App:
  state full = false
  view:
    column viewport-fit=(full ? "cover" : "auto") interactive-widget="resizes-content" padding-top="env(safe-area-inset-top)":
      text "Title"
"#;
    let manifest =
        r#"{"app":{"id":"dev.exact.shared","name":"Shared"},"web_viewport_fit":"contain"}"#;
    let unset = r#"{"app":{"id":"dev.exact.shared","name":"Shared"}}"#;
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    std::fs::write(request.app.join("app.json"), manifest).unwrap();
    let entry = request.app.join("app.contract");
    for development in [false, true] {
        request.development = development;
        request.fragment = None;
        std::fs::write(&entry, source).unwrap();
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.matches(r#"<meta name="viewport""#).count(), 1);
        assert_eq!(html.matches("viewport-fit=").count(), 1);
        assert!(!std::str::from_utf8(&site.files["404.html"])
            .unwrap()
            .contains("viewport-fit"));
        assert!(html.contains(r#"viewport-fit=contain,interactive-widget=resizes-content""#));
        assert!(html.contains("env(safe-area-inset-top)"));
        if !development {
            assert!(!html.contains("<script"));
        }

        request.fragment = Some("mount".into());
        let refused = crate::prepare(&request).err().unwrap();
        assert!(refused
            .iter()
            .any(|d| d.message.contains("interactive-widget")));
        std::fs::write(
            &entry,
            source.replace(r#" interactive-widget="resizes-content""#, ""),
        )
        .unwrap();
        let site = crate::prepare(&request).unwrap();
        let fragment = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(!fragment.contains("viewport-fit"));
        std::fs::write(request.app.join("app.json"), unset).unwrap();
        let without = crate::prepare(&request).unwrap();
        // The provenance names the sources by their digest, `app.json` among them.
        for (name, bytes) in site.files.iter().filter(|(n, _)| *n != "provenance.json") {
            assert_eq!(
                String::from_utf8_lossy(bytes),
                String::from_utf8_lossy(&without.files[name]),
                "{development} {name}"
            );
        }
        std::fs::write(request.app.join("app.json"), manifest).unwrap();

        // The page around a fragment owns the fit, so only a standalone document can conflict.
        let fixed = "component App:\n  view:\n    column viewport-fit=\"cover\"\n";
        std::fs::write(&entry, fixed).unwrap();
        assert!(crate::prepare(&request).is_ok());
        request.fragment = None;
        let refused = crate::prepare(&request).err().unwrap();
        assert!(refused.iter().any(|d| d.message.contains("conflicts")));
        std::fs::write(&entry, fixed.replace(r#" viewport-fit="cover""#, "")).unwrap();
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains(r#",viewport-fit=contain""#), "{html}");
    }
}

#[test]
fn test_hooks_keep_a_derive_that_only_the_fit_reads() {
    let source = r#"component App:
  state full = false
  derive fit = full ? "cover" : "auto"
  view:
    column viewport-fit=fit:
      text "Title"
"#;
    let manifest =
        r#"{"app":{"id":"dev.exact.shared","name":"Shared"},"web_viewport_fit":"contain"}"#;
    let (temp, mut request) = crate::regressions_tests::fixture(source);
    std::fs::write(request.app.join("app.json"), manifest).unwrap();
    for (hooks, kept) in [(false, false), (true, true)] {
        request.out = temp.path().join(if hooks { "hooked" } else { "site" });
        let result = if hooks {
            crate::build_with_test_hooks(&request)
        } else {
            crate::build(&request)
        };
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(html.contains("viewport-fit=contain"));
        assert_eq!(html.contains("cover"), kept, "{html}");
    }
}

#[test]
fn a_document_fit_only_overrides_a_dynamic_root_binding() {
    let source = r#"component App:
  state full = false
  derive fixed = "cover"
  derive layout = "edge"
  derive chosen = layout == "edge" ? "cover" : "auto"
  action toggle:
    full = !full
  view:
    let local = layout == "edge" ? "cover" : "auto"
    let literal = "cover"
    main ROOT:
      button press=toggle CHILD:
        text (full ? "Full" : "Normal")
"#;
    let dynamic = r#"viewport-fit=(full ? "cover" : "auto")"#;
    let widget = r#"interactive-widget=(full ? "resizes-content" : "resizes-visual")"#;
    let both = format!("{dynamic} {widget}");
    for development in [false, true] {
        let contract = source.replace("ROOT", dynamic).replace("CHILD", "");
        let build = |setting: Option<&str>, contract: &str| {
            let mut manifest = serde_json::json!({"app":{"id":"dev.exact.shared","name":"Shared"}});
            if let Some(fit) = setting {
                manifest["web_viewport_fit"] = fit.into();
            }
            crate::tests::build_app(&manifest.to_string(), contract, development)
        };
        for fit in ["auto", "cover"] {
            let (dir, result) = build(Some(fit), &contract);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
            assert!(html.contains(&format!(r#"viewport-fit={fit}""#)));
        }
        // A resource that only the fit reads leaves the page.
        for (resources, facts, text) in [
            ("page = exactPage() as shape Page", "page.hasFocus", ""),
            (
                "clock = exactTime() as shape Clock\n  resource device = exactViewport() as shape Device",
                r#"device.pointer == "coarse""#,
                "clock.locale",
            ),
        ] {
            let text = if text.is_empty() { r#""Title""# } else { text };
            let inline = format!(r#"({facts} ? "cover" : "auto")"#);
            let edge = format!("  derive edge = {facts}\n");
            let named = "  derive fit = edge ? \"cover\" : \"auto\"\n";
            for (derives, fit) in [
                (String::new(), inline.as_str()),
                (format!("{edge}{named}"), "fit"),
                (format!("{named}{edge}"), "fit"),
            ] {
                let contract = format!(
                    r#"type Page = {{hasFocus: bool}}
type Clock = {{locale: string}}
type Device = {{pointer: string}}
component App:
  resource {resources}
{derives}  view:
    main viewport-fit={fit}:
      text {text}
"#
                );
                let (_, result) = build(None, &contract);
                assert_ne!(result.exit_code, 0, "{facts}");
                let (dir, result) = build(Some("cover"), &contract);
                assert_eq!(result.exit_code, 0, "{facts}: {:?}", result.findings);
                let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
                assert!(html.contains(r#"viewport-fit=cover""#));
                if !development {
                    assert_eq!(html.contains("<script"), text != r#""Title""#, "{html}");
                    assert!(!html.contains("matchMedia"), "{html}");
                }
            }
        }
        for (setting, root, child, reason) in [
            (None, dynamic, "", "viewport-fit"),
            (Some("stretch"), dynamic, "", "web_viewport_fit"),
            (Some("auto"), r#"viewport-fit="cover""#, "", "conflicts"),
            (Some("auto"), "viewport-fit=fixed", "", "conflicts"),
            (Some("auto"), "viewport-fit=chosen", "", "conflicts"),
            (Some("auto"), "viewport-fit=literal", "", "conflicts"),
            (Some("auto"), "viewport-fit=local", "", "viewport-fit"),
            (
                None,
                r#"interactive-widget=(true ? "resizes-content" : "resizes-visual")"#,
                "",
                "interactive-widget",
            ),
            (Some("auto"), dynamic, dynamic, "viewport-fit"),
            (Some("auto"), dynamic, widget, "interactive-widget"),
            (Some("auto"), both.as_str(), "", "interactive-widget"),
        ] {
            let contract = source.replace("ROOT", root).replace("CHILD", child);
            let (_, result) = build(setting, &contract);
            assert!(
                result.exit_code != 0 && result.findings.iter().any(|d| d.message.contains(reason)),
                "{development} {setting:?} {root} {child}: {:?}",
                result.findings
            );
        }
        // An embedded module takes no setting, also in an arm that a caller excludes.
        let fixed = r#"component App:
  view:
    main viewport-fit="cover":
      Card(shown=false)
component Card(shown: bool):
  view:
    column:
      if shown:
        text "Shown"
"#;
        let (_dir, mut request) = crate::regressions_tests::fixture(fixed);
        let manifest =
            r#"{"app":{"id":"dev.exact.shared","name":"Shared"},"web_viewport_fit":"auto"}"#;
        std::fs::write(request.app.join("app.json"), manifest).unwrap();
        request.development = development;
        let result = crate::build_embed(&request, &Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        // The page that mounts a fragment or a module owns the tag.
        for (setting, fragment) in [(None, true), (Some("auto"), true), (Some("auto"), false)] {
            let mut manifest = serde_json::json!({"app":{"id":"dev.exact.shared","name":"Shared"}});
            if let Some(fit) = setting {
                manifest["web_viewport_fit"] = fit.into();
            }
            let root = if fragment { "" } else { dynamic };
            let child = if fragment { dynamic } else { "" };
            let contract = source.replace("ROOT", root).replace("CHILD", child);
            let (_dir, mut request) = crate::regressions_tests::fixture(&contract);
            std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
            request.development = development;
            request.fragment = fragment.then(|| "mount".into());
            let result = if fragment {
                crate::build(&request)
            } else {
                crate::build_embed(&request, &Default::default())
            };
            // A fragment carries the binding and leaves it without an effect.
            assert_eq!(
                result.exit_code == 0,
                fragment,
                "{development} {setting:?} {fragment}: {:?}",
                result.findings
            );
        }
    }
}

/// Each use of a component starts its own state, so only a literal start value stands for the slot
/// on the whole page. A state that starts from another keeps its value once it has started, but its
/// owner can mount after that other one changed.
#[test]
fn a_state_is_fixed_by_its_writers_its_start_value_and_its_owner() {
    let compiled = contract::compile(
        r#"component App:
  state hue = "red"
  state first = hue
  state kept = "red" persist
  state shown = false
  action change:
    hue = "green"
    shown = true
  view:
    column:
      button "Change" press=change
      text hue
      text first
      text kept
      Dot(name="red", tone=hue)
      if shown:
        Dot(name="blue", tone=hue)

component Dot(name: string, tone: string):
  state plain = "red"
  state named = name
  state toned = tone
  view:
    column:
      text plain
      text named
      text toned
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let found: Vec<_> = plan
        .nodes
        .iter()
        .flat_map(|node| crate::plan::bindings(&plan, &node).map(move |row| (node.arm, row.expr)))
        .filter_map(|(arm, code)| match stops::direct_read(&plan, code) {
            Some((Opcode::LoadSlot, slot)) => {
                let name = plan.str(plan.slots[slot as usize].name);
                Some((name, fixed_slot(&plan, slot), settled(&plan, code, arm)))
            }
            _ => None,
        })
        .collect();
    let expected = [
        ("hue", false, false),
        ("first", true, true),
        ("kept", false, false),
        ("Dot::plain", true, true),
        ("Dot::named", false, true),
        ("Dot::toned", false, false),
    ];
    assert_eq!(found, expected);
}
