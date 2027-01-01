use super::*;
use crate::tests::form;

const LABELS: &str = include_str!("../../apps/web-fixture/turn-startup/slots/app.contract");
const VISITS: &str = include_str!("../../apps/web-fixture/turn-startup/8/app.contract");

fn selected(source: &str) -> Shapes {
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    Shapes::select(&plan, &Census::default())
}

fn app(source: &str) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"name":"Shapes","app":{"id":"dev.exact.shapes","name":"Shapes"}}"#,
    )
    .unwrap();
    app
}

fn document(app: &tempfile::TempDir, development: bool) -> String {
    let options = crate::Build {
        app: app.path().into(),
        out: app.path().join("unused"),
        development,
        fragment: None,
    };
    let mut built = crate::prepare(&options).unwrap();
    String::from_utf8(built.files.remove("index.html").unwrap()).unwrap()
}

#[test]
fn live_choices_share_their_colours_across_different_conditions() {
    let mut source = String::from(
        r#"component App:
  state query = ""
  derive wide = query != ""
  action edit(next: string):
    query = next
  view:
    column:
      input type="text" value=query input=edit aria-label="Filter"
      for i in range(1) key=i:
        text query width=(wide ? 88 : 70) height=(wide ? 36 : 28)
"#,
    );
    for i in 0..48 {
        source.push_str(&format!(
            "      text \"Row {i}\" color=(query == \"k{i}\" ? \"#113355\" : \"#bbccdd\")\n"
        ));
    }
    let page = document(&app(&source), false);
    let js = crate::component_factories::component_dom::extract_scripts(&page);
    assert!(js.contains(r#""width:88px;"+"height:36px;""#));
    assert!(js.contains(r#""width:70px;"+"height:28px;""#));
    assert_eq!(js.matches("color:#113355").count(), 1);
    assert_eq!(js.matches("color:#bbccdd").count(), 1);
    assert!(js.contains("\"k47\""));
    assert!(!page.contains('\0'));
}

#[test]
fn shared_action_captures_the_event_and_argument_but_not_names_in_text() {
    let source = r#"component App:
  state label = ""
  action pick(row: number, suffix: string, event: MouseEvent):
    label = `Press v or k to change rows. Selected ${row} with ${event.detail} clicks${suffix}`
  view:
    main:
      text label
      for i in range(3) key=i:
        column:
          button "Pick" press=pick(i, "!")
          button "Next" press=pick(i + 1, "!")
"#;
    let page = document(&app(source), false);
    assert_eq!(page.matches("Press v or k").count(), 1);
    assert_eq!(page.matches("(e,p0,p1);").count(), 2);

    let single = source.split_once("          button \"Next\"").unwrap().0;
    let page = document(&app(single), false);
    assert!(page.contains("const p0="));
    assert!(page.contains(r#",p1="!";const p2="#));
}

#[test]
fn seeded_shared_table_follows_the_guard_and_precedes_activation() {
    let marker = r#"</script><script><script type=\"application/json\">"#;
    let source = format!("type Window = {{\n  width: number,\n}}\n{LABELS}")
        .replacen("    column:", r##"    column background-color=(title == "First" ? "#f0b429" : "#102a43"):"##, 1)
        .replace("  state title", "  resource viewport = exactViewport() as shape Window\n  state title")
        .replace("      text `${summary}`", &format!("      text `${{summary}}`\n      text `${{viewport.width}}`\n      text \"{marker}\""))
        .replace("choose(\"North\")", &format!("choose(\"{marker}\")"));
    let app = app(&source);
    let table = "<script type=\"application/json\">";
    let guard = "<script>(()=>{const root=document.currentScript.parentElement,guard=";
    let acceptance = |html: &str| -> Result<(), &'static str> {
        let text = marker.replace("\\\"", "\"");
        if !html.contains(&crate::projection::escape(&text)) {
            return Err("authored text changed");
        }
        let (before, rest) = html.split_once(table).ok_or("missing shared table")?;
        if !before.contains(guard) {
            return Err("shared table must follow the guard");
        }
        let (data, after) = rest.split_once("</script>").ok_or("missing table end")?;
        let (activation, _) = after.split_once("</script>").ok_or("missing activation")?;
        if !activation.starts_with("<script>")
            || !activation.contains("JSON.parse(shapeData.textContent)")
        {
            return Err("shared table must precede activation");
        }
        let groups: Value = serde_json::from_str(data).map_err(|_| "invalid table JSON")?;
        if groups[0][0][6] != text {
            return Err("authored argument changed");
        }
        Ok(())
    };
    for development in [false, true] {
        let html = document(&app, development);
        assert_eq!(acceptance(&html), Ok(()));
        let (_, rest) = html.split_once(table).unwrap();
        let (data, _) = rest.split_once("</script>").unwrap();
        let record = format!("{table}{data}</script>");
        assert_eq!(html.matches(&record).count(), 1);
        assert_eq!(html.matches(guard).count(), 1);
        let seed = html
            .replace(&record, "")
            .replace(guard, &format!("{record}{guard}"));
        assert_eq!(acceptance(&seed), Err("shared table must follow the guard"));
    }
}

#[test]
fn shared_environment_layout_keeps_keyed_lists_on_ordinary_rows() {
    let (prefix, columns) = LABELS.split_once("      column:\n").unwrap();
    let columns = format!("      column:\n{columns}");
    let rows: String = columns.lines().map(|line| format!("  {line}\n")).collect();
    let source = format!("{prefix}      for item in [title] key=1:\n        text item\n{rows}");
    assert_eq!(selected(LABELS).sites.len(), 6);
    assert!(selected(&source).sites.is_empty());
    let shared = app(LABELS);
    let keyed = app(&source);
    for development in [false, true] {
        let html = document(&shared, development);
        assert_eq!(html.matches("(s,k,env){").count(), 4);
        assert!(html.contains("[s[5]],s,shapeEnv)"));
        assert!(html.contains("return env[0]"));
        let html = document(&keyed, development);
        assert!(!html.contains("shapeSites"));
        assert!(html.contains("data-testid=\"north\"") && html.contains("data-testid=\"south\""));
    }
}

#[test]
fn seeded_shared_inputs_repaint_when_the_site_and_key_stay_fixed() {
    for scoped in [false, true] {
        let scoped_form = if scoped { "scoped" } else { "" };
        let bindings = form(
            crate::bindings::RUNTIME,
            &[
                "shaped",
                "frame",
                scoped_form,
                "region",
                "region-cache",
                "derives",
            ],
        );
        let scopes = form(include_str!("binding-scopes.js"), &["shaped", "locals"]);
        let leaf = form(include_str!("leaf-updates.js"), &["shaped"]);
        let program = r#"
const site=['site'],key='fixed',version=()=>[slot];
let calls=0,slot=1;
function compute(s,k,env){
  calls++;
  return {value:[s[0],k,...(env||[])]};
}
function check(read,first,last){
  const before=read(['Before']),after=read(['After']),hit=read(['After']);
  if(JSON.stringify(before.value)!==JSON.stringify(first)||
     JSON.stringify(after.value)!==JSON.stringify(last))throw Error('shared environment did not repaint');
  if(hit!==after)throw Error('equal shared inputs missed the cache');
}
for(const retained of [8,64]){
  bindingCache.clear();
  leafClear();
  for(let i=0;i<retained;i++)kept(i,key,[i],compute,site);
  if(routeSeen.children?.has('0|fixed'))throw Error('value binding owns a scope');
  check(frame=>kept('row',key,[slot,frame],(items,k)=>({value:[items?.[0],k]})),['Before',key],['After',key]);
  slot=1;
  calls=comparisons=0;
  const start=performance.now();
  check(env=>kept('root',key,env,compute,site),['site',key,'Before'],['site',key,'After']);
  if(calls!==2||comparisons>2)throw Error('kept environment work exceeded its bound');
  check(env=>leaf('leaf',key,version,compute,[0],site,env),['site',key,1,'Before'],['site',key,1,'After']);
  slot=2;
  if(JSON.stringify(leafNodes.get('leaf|fixed').refresh().value)!=='["site","fixed",2,"After"]')
    throw Error('leaf refresh dropped the environment');
  if(calls!==5||comparisons>7)throw Error('leaf environment work exceeded its bound');
  console.log(JSON.stringify({retained,calls,comparisons,ms:performance.now()-start}));
}
"#;
        let run = |bindings: &str, scopes: &str, leaf: &str| {
            let script = format!(
                "{}let comparisons=0;const measuredEqual=(a,b)=>{{comparisons++;return cacheEqual(a,b)}};{scopes}let routeSeen=scopeNew();{bindings}{leaf}{program}",
                crate::bindings::EQUALITY
            );
            crate::tests::bun::run(&script)
        };
        let bindings = crate::active::events::replace_once(
            &bindings,
            "cacheEqual(a[i],b[i])",
            "measuredEqual(a[i],b[i])",
        )
        .unwrap();
        let result = run(&bindings, &scopes, &leaf);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        eprintln!(
            "shared environment scoped={scoped}\n{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let drop_input = |source| {
            crate::active::events::replace_once(
                source,
                "compute(site,key,inputs)",
                "compute(site,key)",
            )
            .unwrap()
        };
        let seed = if scoped {
            run(&bindings, &drop_input(&scopes), &leaf)
        } else {
            run(&drop_input(&bindings), &scopes, &leaf)
        };
        let refused = |result: std::process::Output, why: &str| {
            let error = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success() && error.contains(why), "{error}");
        };
        refused(seed, "shared environment did not repaint");
        if scoped {
            let seed = bindings.replace("typeof id==='number'", "false");
            refused(run(&seed, &scopes, &leaf), "value binding owns a scope");
        }
        let excess = crate::active::events::replace_once(
            &bindings,
            "measuredEqual(a[i],b[i])",
            "(measuredEqual(a[i],b[i]),measuredEqual(a[i],b[i]))",
        )
        .unwrap();
        refused(
            run(&excess, &scopes, &leaf),
            "kept environment work exceeded its bound",
        );
        for (from, to, why) in [
            (
                "if(env?.length)inputs.push(...env);",
                "",
                "shared environment did not repaint",
            ),
            (
                "refresh:()=>leaf(id,key,version,compute,slots,site,env)",
                "refresh:()=>leaf(id,key,version,compute,slots,site)",
                "leaf refresh dropped the environment",
            ),
        ] {
            let seed = crate::active::events::replace_once(&leaf, from, to).unwrap();
            refused(run(&bindings, &scopes, &seed), why);
        }
    }
}

#[test]
fn repeated_rows_share_only_the_same_list_comparison() {
    let bindings = form(crate::bindings::RUNTIME, &["shaped"]);
    let lists = form(include_str!("cache-lists.js"), &["lists"]);
    let checks = r#"
let reads=0;
const list=end=>Array.from({length:512},(_,i)=>i===511?end:NaN);
const a=new Proxy(list(0),{get(t,k){if(k==='0')reads++;return t[k]}});
const b=list(0),c=list(-0);
for(let i=0;i<16;i++)if(!cacheEqual(a,b))throw Error('equal lists');
for(let i=0;i<16;i++)if(cacheEqual(a,c))throw Error('changed last element');
if(reads!==2||!cacheEqual(b,a)||cacheEqual(c,b))throw Error('comparison partners');
"#;
    crate::tests::run_js(&format!("{lists}{bindings}{checks}"));
}

#[test]
fn only_explicit_columns_with_matching_operations_and_constant_arguments_share() {
    let controls = selected(LABELS);
    assert_eq!(controls.sites.len(), 6);
    assert_ne!(controls.groups[0][0][5], controls.groups[0][1][5]);
    assert_eq!(selected(VISITS).sites.len(), 24);
    let (prefix, columns) = LABELS.split_once("      column:\n").unwrap();
    for source in [
        LABELS.replace("choose(\"South\")", "choose(label)"),
        LABELS.replace("choose(\"South\")", "rename(\"South\")"),
        LABELS.replace("          text label", "          text (label + title)"),
        format!(
            "{prefix}      for ix in [1] key=ix:\n{}",
            format!("      column:\n{columns}")
                .lines()
                .map(|line| format!("  {line}\n"))
                .collect::<String>()
        ),
        VISITS
            .replace("testId=\"activation-", "testId=`a-${e.name}-")
            .replace(
                "\":\n                  text `${count}`",
                "`:\n                  text `${count}`",
            ),
    ] {
        assert!(selected(&source).sites.is_empty());
    }
}

#[test]
fn seeded_visit_derive_ownership_controls_shape_admission() {
    let source = include_str!("../../apps/web-fixture/turn-startup/owned-visit/app.contract")
        .replace("derive selection = url +", "derive selection = label +")
        .replace("press=select(selection)", "press=select(\"Choose!\")");
    let mut compiled = contract::compile(&source).unwrap();
    let label = compiled
        .slots
        .iter()
        .position(|s| compiled.str(s.name) == "label")
        .unwrap();
    let derive = compiled
        .derives
        .iter()
        .position(|d| {
            d.owner.is_some()
                && exact_plan::bytecode::instructions(compiled.code(d.body))
                    .map(Result::unwrap)
                    .any(|op| op.op == Opcode::LoadSlot && op.args[0] == label as u64)
        })
        .unwrap();
    assert!(compiled.derives[derive].owner.is_some());
    let chosen = compiled
        .slots
        .iter()
        .position(|s| compiled.str(s.name) == "chosen")
        .unwrap();
    let action = compiled.handlers.last().unwrap().action;
    assert_eq!(
        compiled.handlers[compiled.handlers.len() - 2].action,
        action
    );
    // The compiler inlines derives in authored actions. Exercise the selector's
    // action-body guard with the typed plan in addition to the authored handler argument.
    let mut body = exact_plan::asm::Asm::new();
    body.load_derive(exact_plan::DerivesId(derive as u32))
        .store_slot(exact_plan::SlotsId(chosen as u32))
        .simple(Opcode::Return);
    let body = body.finish();
    compiled.actions[action.0 as usize].body = exact_plan::Code {
        offset: compiled.code.len() as u32,
        len: body.len() as u32,
    };
    compiled.code.to_mut().extend(body);
    let admitted = |compiled: &exact_plan::Plan| {
        let plan = Plan::new(compiled);
        plan.facts.binding_graph.set(true);
        Shapes::select(&plan, &Census::default()).sites.len()
    };
    assert_eq!(admitted(&compiled), 0);
    compiled.derives[derive].owner = None;
    assert_eq!(admitted(&compiled), 6);
}

/// The shared function draws a button and its text. A component beside the button would keep what
/// it first showed.
#[test]
fn a_column_that_uses_a_component_draws_itself() {
    assert_eq!(selected(LABELS).sites.len(), 6);
    let badge = "component Badge(label: string):\n  view:\n    text label\n";
    let button = "        button press=choose(";
    let source = LABELS.replace(button, &format!("        Badge(label=title)\n{button}"));
    // Another use keeps the component. The compiler inlines one.
    let source = format!("{source}      Badge(label=\"other\")\n{badge}");
    assert_eq!(selected(&source).sites.len(), 0, "{source}");
}

#[test]
fn only_local_reads_and_forwarded_mouse_records_project_the_point() {
    let source = r#"component App:
  state x = 0
  action place(e: MouseEvent):
    x = e.offsetX
  action pick(e: MouseEvent):
    x = e.clientX
  view:
    column:
      button "Pick" press=pick
      text x.toString()
"#;
    for (body, reads) in [
        ("x = e.clientX", false),
        ("x = e.offsetY", true),
        ("place(e)", true),
    ] {
        let html = document(&app(&source.replace("x = e.clientX", body)), false);
        assert_eq!(html.contains("exactoffset"), reads, "{body}");
    }
}

#[test]
fn listeners_share_the_event_name_and_attachment() {
    let mut source = String::from(
        r#"component App:
  state picked = ""
  action pick(name: string):
    picked = name
  view:
    main:
      for i in range(1) key=i:
        text picked
"#,
    );
    for i in 0..48 {
        source.push_str(&format!(
            "      button \"Row {i}\" press=pick(\"p{i}\") focus=pick(\"f{i}\")\n"
        ));
    }
    let page = document(&app(&source), false);
    let js = crate::component_factories::component_dom::extract_scripts(&page);
    for kind in ["click", "focus"] {
        assert_eq!(js.matches(&format!(r#"["{kind}"]"#)).count(), 1);
    }
    assert!(js.contains("\"p47\"") && js.contains("\"f47\""));
    assert!(!page.contains('\0'));
}

#[test]
fn repeated_converters_keep_each_argument_and_its_own_result() {
    let body = format!(
        r#"const read=()=>[calls++,label];
           send(0,"first",[(v=>({{"id":v[0],"title":v[1]}}))(read())]);
           send(1,"next",[(v=>({{"id":v[0],"title":v[1]}}))(read()),
                          (v=>({{"id":v[0],"title":label}}))(read()),
                          (v=>({{"id":v[0],"title":label}}))(read())]);
           /*{}*/"#,
        "x".repeat(crate::chunk_api::HOIST_THRESHOLD_BYTES)
    );
    let mut functions = ViewFunctions::default();
    let (params, args, run) =
        crate::chunk_api::action_call(&body, &["label"], true, Some(&mut functions)).unwrap();
    let action = functions.declare(&params, &run);
    functions.share_literals(&mut String::new());
    let script = functions.take();
    assert_eq!(script.matches(r#""title":v[1]"#).count(), 1);
    crate::tests::run_js(&format!(
        r#"
        let calls=0,result=[];
        function send(id,source,records){{
            if(id===0) records[0].title='changed';
            result.push(...records);
        }}
        {script}
        for(const label of ['A','B']){action}({args});
        const titles=['changed','A','A','A','changed','B','B','B'];
        if(calls!==8 || result.length!==8 || result.some((v,i)=>v.id!==i || v.title!==titles[i]))
            throw Error(JSON.stringify(result));
    "#
    ));
}

#[test]
fn a_release_page_writes_the_converter_of_its_records_once() {
    let mut source = String::from(
        r#"type Reading = { channel: number, label: string }
component App:
  state tick = 0
  mutation result as shape number
  action update:
    if tick == 0:
      send result = submit(Reading(channel=0, label="Start"))
"#,
    );
    for i in 1..60 {
        source.push_str(&format!(
            "    elif tick == {i}:\n      send result = submit(Reading(channel={i}, label=\"Room {i}\"))\n"
        ));
    }
    // Only a page with at least 48 rows or elements shares its literals.
    source.push_str(
        "  view:\n    column:\n      button \"Send\" press=update\n      \
         for i in range(48) key=i:\n        text i.toString()\n",
    );
    let app = app(&source);
    let submit = "type Reading = { channel: number, label: string };\n\
        export function submit(r: Reading): number { return r.channel; }\n";
    std::fs::write(app.path().join("app.ts"), submit).unwrap();
    let page = document(&app, false);
    assert_eq!(page.matches(r#""label":v[1]"#).count(), 1);
    assert!(page.contains("Room 59") && !page.contains('\0'));
}

#[test]
fn a_shared_action_keeps_its_addresses_beside_deferred_values() {
    let body = format!(
        r#"var $0=routeLocal(7,k).value+1;
           (()=>{{const $1=4;routeWrite(7,k,finite($0,"count#1")+$1+$$0);routeWrite(9,k,$0);}})();
           /*{}*/"#,
        "x".repeat(crate::chunk_api::HOIST_THRESHOLD_BYTES)
    );
    let (params, args, run) =
        crate::chunk_api::action_call(&body, &["k", "$$0"], true, None).unwrap();
    crate::tests::run_js(&format!(
        r#"const k='item',$$0=3,writes=[];
const routeLocal=slot=>({{value:slot}}),finite=(v,label)=>label==='count#1'?v:0;
const routeWrite=(...write)=>writes.push(write);
function action({params}){{{run}}}
action({args});
const wrote=JSON.stringify(writes);
if(wrote!=='[[7,"item",15],[9,"item",8]]')throw Error(wrote);"#
    ));
    // A local, a nested local and a captured name are taken. `$2` is free.
    assert_eq!(params, "$$0,k,$$$0,$$1,$2");
}

#[test]
fn routed_handlers_share_code_without_sharing_state() {
    let padding = "x".repeat(crate::chunk_api::HOIST_THRESHOLD_BYTES);
    let page = document(
        &app(&format!(
            r#"routes nav:
  home "/":
    detail "/studio/:id"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      if top(nav).name == "home":
        First()
        Second()
{flags}{counters}"#,
            flags = (0..FLAG_USES)
                .map(|i| format!("        Flag{i}()\n"))
                .collect::<String>()
                + &(0..FLAG_USES)
                    .map(|i| format!(
                        r#"component Flag{i}:
  state hot = false
  action highlight(value: bool):
    hot = value
  view:
    button "Flag" hover=highlight focus=highlight(true) blur=highlight(false)
    text (hot ? "Active" : "Idle")
"#
                    ))
                    .collect::<String>(),
            counters = ["First", "Second"]
                .map(|name| format!(
                    r#"component {name}:
  state label = "Ready"
  state count = 0
  action mark:
    count = count + 1
    label = label == "Ready" ? "routeWrite(42,k,{padding}" : "Ready"
  view:
    button label press=mark
"#
                ))
                .concat()
        )),
        false,
    );
    assert_eq!(page.matches("routeWrite(42,k,").count(), 1);
    assert_eq!(page.matches("routeWrite($slot,k,p0);").count(), 3);
    for slot in 4..4 + FLAG_USES {
        assert_eq!(page.matches(&format!("(k,{slot}),event:")).count(), 3);
    }
    // Both slots are read before the first write checks its number.
    assert!(page.contains(r#"(k,1,0,"count#1");"#) && page.contains(r#"(k,3,2,"count#2");"#));
}

#[test]
fn buttons_on_a_page_without_regions_share_the_action_but_keep_their_arguments() {
    let source = r#"type Saved = { name: string }
source save(name: string) -> Saved:
  url "https://parts.example/save"
  method "POST"
  body json

component App:
  state draft = "blue"
  state name = ""
  mutation saved as shape Saved
  action pick(row: number):
    if row == 1:
      name = draft + " in the first display case"
    else:
      name = draft + " in the second display case"
  action submit:
    send saved = save(name)
  view:
    column:
      button "First" press=pick(1)
      button "Second" press=pick(2)
      button "Submit" press=submit
      text name
"#;
    for development in [false, true] {
        let page = document(&app(source), development);
        assert_eq!(page.matches("in the first display case").count(), 1);
        assert_eq!(page.matches("(p0);})(1);").count(), 1);
        assert_eq!(page.matches("(p0);})(2);").count(), 1);
    }
}

#[test]
fn version_runs_keep_their_positions_and_read_the_current_snapshot() {
    let compiled = exact_plan::Plan::default();
    let plan = Plan::new(&compiled);
    let scope = crate::expr::Scope::default();
    let deps = [
        "s0", "$bv[0]", "$bv[1]", "$bv[2]", "$bv[3]", "$bv[7]", "$bv[10]", "$bv[11]", "$bv[12]",
        "$bv[13]", "k",
    ];
    let encoded = inputs(&plan, &scope, deps.map(String::from).into());
    let runtime = crate::bindings::scope_runtime(&plan, "", Some(14));
    assert!(!runtime.contains("$br"));
    assert!(encoded.len() < deps.join(",").len());
    let range = inputs(
        &plan,
        &scope,
        deps[6..10].iter().map(|s| s.to_string()).collect(),
    );
    assert_eq!(range, "$bv.slice(10,14)");
    let short = ["$bv[9]", "$bv[10]", "$bv[11]"];
    assert_eq!(
        inputs(&plan, &scope, short.map(String::from).into()),
        format!("[{}]", short.join(","))
    );
    crate::tests::run_js(&format!(
        r#"{runtime}
        const s0=99,k="row",read=()=>{encoded};
        for (let shift of [1,2]) {{
            $bv=$bv.map((_,i)=>10*i+shift);
            const values=read(), expected=[{}];
            if (JSON.stringify(values)!==JSON.stringify(expected)) throw Error(values);
        }}"#,
        deps.join(",")
    ));
}

#[test]
fn only_development_pages_with_multiple_derives_share_the_counter() {
    let source = r#"component App:
  state n = 0
  derive doubled = n * 2
  action bump:
    n = n + 1
  view:
    column:
      button "Bump" press=bump
      text `${doubled}`
"#;
    let single = document(&app(source), true);
    assert!(single.contains("$work.derives[0]") && !single.contains("$wd"));
    let pair = app(&source
        .replace(
            "  action bump:",
            "  derive label = doubled + 1\n  action bump:",
        )
        .replace("${doubled}", "${label}"));
    let dev = document(&pair, true);
    assert_eq!(dev.matches("const $wd=").count(), 1);
    assert!(dev.contains("$wd(0)") && dev.contains("$wd(1)"));
    assert!(!document(&pair, false).contains("$wd"));
}

#[test]
fn inline_lists_share_the_builder_and_keep_their_own_keys() {
    let compiled = contract::compile(include_str!(
        "../../apps/web-fixture/routed-items/app.contract"
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut census = Census::default();
    let view = crate::resource::view(&plan, None, None, &mut census, true).unwrap();
    let helpers = census.view_functions.take();
    let (before, _) = helpers.split_once("(p,r,k)").expect("shared key builder");
    let name = before.rsplit_once("function ").unwrap().1;
    assert_eq!(view.matches(&format!("{name}(parentKey,")).count(), 2);
    crate::tests::run_js(&format!(
        r#"{helpers}
        const key={name}, p=key("",1,'a"b');
        if (key(p,3,'c')!==JSON.stringify([[1,'a"b'],[3,'c']])) throw Error("nested key");
        "#
    ));
}

#[test]
fn view_parts_share_functions_and_keep_their_arguments() {
    let mut census = Census::default();
    let mut local = ViewFunctions::default();
    local.begin_part();
    let name = local.declare("v", "return v");
    let next = local.declare("v,k", &format!("return {name}(v)"));
    let arm = exact_plan::ArmsId(0);
    census.preemitted_arms.insert(arm, local.finish_part(next));
    let shared = census.view_functions.declare("v", "return v");
    assert_eq!(census.view_functions.declare("v", "return v"), shared);
    assert_eq!(census.take_view_part(arm).as_deref(), Some("j1"));
    assert_eq!(
        census.view_functions.take(),
        "function j0(v){return v}function j1(v,k){return j0(v)}"
    );
}

#[test]
fn repeated_symbols_share_their_fixed_fields_but_keep_their_labels() {
    let source = r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    column:
      button "Change" press=flip
      if on:
        image "symbol:add" alt="First"
        image "symbol:add" alt="Second"
"#;
    let page = document(&app(source), false);
    let js = crate::component_factories::component_dom::extract_scripts(&page);
    assert_eq!(js.matches("'data-symbol':").count(), 1);
    assert!(js.contains("First") && js.contains("Second"));
    assert!(!page.contains('\0'));
}

#[test]
fn a_standalone_row_can_leave_its_siblings_out_of_the_frame() {
    let source = r#"type Screen = { width: number }
type Shelf = { id: number, rows: number[] }
component App:
  resource screen = exactViewport() as shape Screen
  state count = 3
  action set(value: number):
    count = value
  view:
    column:
      text screen.width.toString()
      for shelf in [Shelf(id=count, rows=range(count))] key=0:
        for item in shelf.rows key=item:
          button item.toString() press=set(item)
"#;
    let emit = |s: &str| crate::expr_tests::build(s).unwrap();
    assert!(emit(source).contains("[k,undefined]"));
    for read in ["shelf.rows.length", "shelf.id"] {
        let js = emit(&source.replace("set(item)", &format!("set({read})")));
        assert!(js.contains("[k,v]"), "{read}");
    }
    let alias = source
        .replace("for item in", "let id = shelf.id\n        for item in")
        .replace("set(item)", "set(id)");
    assert!(emit(&alias).contains("[k,v]"));
    let by_key = source.replace("key=item", "key=(item + shelf.id)");
    assert!(emit(&by_key).contains("[k,v]"));
    let indexed = source
        .replace("for shelf in", "for shelf, bin in")
        .replace("set(item)", "set(item + bin)");
    assert!(emit(&indexed).contains("[k,[undefined,x]]"));
}

#[test]
fn a_symbol_used_once_keeps_its_fields_in_its_own_record() {
    let source = r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    column:
      button "Change" press=flip
      if on:
        image "symbol:add" alt="Only"
"#;
    let page = document(&app(source), false);
    let js = crate::component_factories::component_dom::extract_scripts(&page);
    assert_eq!(js.matches("'data-symbol':").count(), 1);
    assert!(js.contains("attrs:{viewBox:"), "{js}");
}

#[test]
fn shared_readers_keep_their_own_calls_and_skip_inactive_ones() {
    let mut view = ViewFunctions::default();
    let label = "shade ".repeat(88);
    for (first, second) in [(2, 8), (3, 9)] {
        let body = format!("return ($0=>d{first}(k)?d{second}($0):'d2() {label}')(k)");
        view.declare("_,k", &body);
    }
    view.share_reads();
    let js = view.take();
    assert_eq!(js.matches(&label).count(), 1);
    crate::tests::run_js(&format!(
        r#"
const d2 = k => k === 0, d8 = k => k + 1;
const d3 = k => k === 1, d9 = k => {{if (k !== 1) throw Error("inactive"); return k + 2;}};
{js}
const assert = require("node:assert/strict");
assert.equal(j0(null,0),1);
assert.equal(j1(null,1),3);
assert.equal(j1(null,0),"d2() {label}");
"#
    ));
}

#[test]
fn a_published_page_shares_labels_that_call_different_derives() {
    let mut source = String::from(
        r#"component App:
  state x = 0
  derive first = x % 24
  derive second = (x + 1) % 24
  action step:
    x = x + 1
  view:
    column:
      button "Next" press=step
      for i in range(1) key=i:
        text `Value ${x + i}`
"#,
    );
    // A page this large takes the single-session release path.
    source.push_str(&"      text \"Row\"\n".repeat(48));
    for name in ["first", "second"] {
        let shades: String = (0..23)
            .map(|i| format!("{name} == {i} ? \"Shade {i}\" : "))
            .collect();
        source.push_str(&format!("      text ({shades}\"Shade 23\")\n"));
    }
    let page = document(&app(&source), false);
    let js = crate::component_factories::component_dom::extract_scripts(&page);
    assert_eq!(js.matches("Shade 22").count(), 1);
}

#[test]
fn a_flag_handler_with_few_uses_keeps_its_slots_inline() {
    for (count, shared) in [(1, false), (15, false), (16, true)] {
        let mut view = ViewFunctions::default();
        let mut presses: String = (0..count)
            .map(|slot| view.flag_handler(Some(slot), "e=>routeWrite($slot,k,true)".into()))
            .collect();
        view.share_literals(&mut presses);
        let expected: String = (0..count)
            .map(|slot| match shared {
                true => format!("j0(k,{slot})"),
                false => format!("e=>routeWrite({slot},k,true)"),
            })
            .collect();
        assert_eq!(presses, expected);
        assert_eq!(view.take().is_empty(), !shared);
    }
}

#[test]
fn a_constant_and_a_shared_literal_of_one_value_have_one_name_when_it_follows_the_value() {
    let value = format!("{{color:\"{}\"}}", "a".repeat(80));
    let mut view = ViewFunctions {
        by_content: true,
        ..Default::default()
    };
    let constant = view.constant(&value, None);
    let literal = view.literal(&value);
    let mut page = format!("[{literal},{literal}]");
    view.share_literals(&mut page);
    assert_eq!(page, format!("[{constant},{constant}]"));

    // A later body of the same page, and a constant after the literals.
    let other = value.replace('a', "b");
    let shared = |view: &mut ViewFunctions| {
        let literal = view.literal(&other);
        let mut page = format!("[{literal},{literal}]");
        view.share_literals(&mut page);
        page
    };
    let (first, second) = (shared(&mut view), shared(&mut view));
    assert_eq!(first, second);
    assert_eq!(first, format!("[{0},{0}]", view.constant(&other, None)));

    let script = view.take();
    assert_eq!(script.matches("const ").count(), 2, "{script}");
}
