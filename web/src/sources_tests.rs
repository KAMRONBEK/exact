#[test]
fn the_family_starts_empty_and_each_visit_gets_its_own_placeholder() {
    let compiled = contract::compile(
        r#"routes nav:
  home "/" Home
type Meta = { id: string }
type Item = { meta: Meta, previous: option<Meta>, tags: Meta[] }
source load() -> Item:
  url "https://notes.example/id"
source details(id: string) -> string:
  url "https://notes.example/details/{id}"
component App:
  view:
    main:
      outlet
component Home:
  resource item = load() as shape Item else empty(meta=empty(id="loading"), previous=some(empty(id="old")), tags=[empty(id="tag")])
  resource detail = details(item.meta.id) when item.meta.id != "loading" as shape string
  view:
    text detail
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let family = &plan.resources[0];
    let member = super::family_member(&plan, family).unwrap();
    assert_eq!(super::resource(&plan, family).unwrap(), "[]");
    assert_eq!(
        super::resource(&plan, &member).unwrap(),
        r#"[["loading"],["old"],[["tag"]]]"#
    );
}

/// Static data lowers to a derive in a component. The first request needs its value before the
/// first view.
#[test]
fn a_request_starts_with_state_from_static_data() {
    let source = r#"data steps: number[] = [4, 8]
source loadRows(page: number) -> number:
  url "https://initializers.example/rows?page={page}"
component App:
  view:
    Rows()
component Rows:
  state page = steps.length
  resource rows = loadRows(page) as shape number else empty()
  action next:
    page = page + 1
  view:
    column:
      text rows.toString()
      button "Next" press=next
"#;
    let compiled = contract::compile(source).unwrap();
    assert!(!compiled.slots[0].late && !compiled.derives.is_empty());
    let plan = crate::plan::Plan::new(&compiled);
    let mut census = crate::census::Census::default();
    let init = super::initial(&plan, 0, &mut census);
    assert!(census.refusals.is_empty(), "{:?}", census.refusals);
    let output = crate::tests::run_js(&format!("console.log({init})"));
    assert_eq!(String::from_utf8(output).unwrap().trim(), "2");
    assert!(super::root_initializers(&plan, &mut census).is_none());
}

#[test]
fn root_initializers_read_ready_inputs_once_in_declaration_order() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, TypeKind, Value};

    let mut b = PlanBuilder::new(0, 1);
    let number = b.primitive(TypeKind::Number);
    let source = b.resource("answer", "load", &[], number, None);
    let mut read = Asm::new();
    read.load_resource(source);
    let answer = b.code(read);
    let snapshot = b.slot("snapshot", number, answer);
    let mut read = Asm::new();
    read.load_slot(snapshot);
    let copy = b.code(read);
    b.slot("copy", number, copy);
    let derive = b.derive("current", number, answer);
    let mut read = Asm::new();
    read.load_derive(derive);
    let derived = b.code(read);
    b.slot("derived", number, derived);
    let literal = b.constant(&Value::Number(7.0));
    let forward = b.slot("forward", number, literal);
    let later = b.slot("later", number, literal);
    b.set_slot_persist(later, true);
    let mut read = Asm::new();
    read.load_slot(later);
    let read = b.code(read);
    b.set_slot_init(forward, read);
    b.resource("asked", "load", &[read], number, None);

    let mut compiled = b.finish().unwrap();
    let unused = crate::plan::Plan::new(&compiled);
    let mut census = crate::census::Census::default();
    assert!(super::root_initializers(&unused, &mut census).is_none());
    let view = crate::resource::view(&unused, None, None, &mut census, false).unwrap();
    assert!(!view.contains("initialize()"), "{view}");

    // Test hooks make all root slots visible on the same page.
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.facts.test_hooks = true;
    // Adoption restores the published default of `later`. The view computes `forward`.
    let adoption = crate::viewport_list::select(&plan, true, false);
    assert!(adoption.initialize);
    assert_eq!(adoption.defaults, [later.0].into());
    let mut census = crate::census::Census::default();
    let reached = crate::resource::slots(&plan);
    let mut js = String::new();
    for (i, &id) in reached.iter().enumerate() {
        let init = super::initial(&plan, id, &mut census);
        js.push_str(&format!("let s{i}={init};"));
    }
    assert!(census.refusals.is_empty(), "{:?}", census.refusals);
    js.push_str(&super::root_initializers(&plan, &mut census).unwrap());
    let view = crate::resource::view(&plan, None, None, &mut census, false).unwrap();
    assert!(census.refusals.is_empty(), "{:?}", census.refusals);
    js.push_str(&format!(
        "const resources=[{{value:42}}],view=()=>{view};
         view();
         resources[0].value=9;
         view();
         console.log(JSON.stringify([s0,s1,s2,s3,s4]));"
    ));
    let output = String::from_utf8(crate::tests::run_js(&js)).unwrap();
    assert_eq!(output.trim(), "[42,42,42,7,7]");

    let mut saved = compiled.clone();
    saved.slots[snapshot.0 as usize].persist = true;
    let saved = crate::plan::Plan::new(&saved);
    let refusal = super::state(&saved, snapshot.0).unwrap_err();
    assert!(refusal.contains("`snapshot` persists"), "{refusal}");

    compiled.slots[later.0 as usize].persist = false;
    compiled.slots[later.0 as usize].init = answer;
    let invalid = crate::plan::Plan::new(&compiled);
    let refusal = super::state(&invalid, forward.0).unwrap_err();
    assert!(refusal.contains("reads state `later`"), "{refusal}");
    let refusal = super::state(&invalid, later.0).unwrap_err();
    assert!(
        refusal.contains("`later` is read by a request"),
        "{refusal}"
    );
}

#[test]
fn seeded_keyed_resource_hooks_require_exactly_one_anchor() {
    let plan = contract::compile(include_str!(
        "../../apps/web-fixture/src3-items/app.contract"
    ))
    .unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let runtime = crate::mutation::plan_transaction(&plan);
    let wire = |runtime| super::wire(&plan, runtime, &Default::default(), false, false);
    let wired = wire(runtime.clone()).unwrap();
    assert!(wired.contains("familyRows(resources[row?.family])"));
    assert!(!wired.contains("before=state()"));
    assert!(!wired.contains("mutation.due=sample()"));
    assert!(!wired.contains("scan("));
    for anchor in [
        "function gates(){",
        super::GATES_END,
        "turn(apply({failure:['error',turn.error.message,'']}))",
    ] {
        for replacement in [String::new(), anchor.repeat(2)] {
            assert!(wire(runtime.replace(anchor, &replacement)).is_err());
        }
    }
}
#[test]
fn seeded_source_runtime_hooks_refuse_missing_text() {
    let plan =
        contract::compile(include_str!("../../apps/web-fixture/sources/app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let runtime = crate::mutation::full_transaction();
    let wire = |runtime| super::wire(&plan, runtime, &Default::default(), false, false);
    assert!(wire(runtime.clone()).is_ok());
    for hook in [
        "release();scan(true);verdict='Accepted';",
        "forced.clear();scan(false);verdict=",
        "}schedule();return verdict;",
        "turn(apply({failure:['error',turn.error.message,'']}))",
        "function scalar(",
        "function snapshot(",
    ] {
        assert!(runtime.contains(hook));
        assert!(wire(runtime.replace(hook, "missing")).is_err(), "{hook}");
    }
}

#[test]
fn a_page_that_tells_what_is_current_needs_a_turn_with_its_scene() {
    let source = include_str!("../../apps/web-fixture/turn-shop/app.contract")
        .replace("${pending(products)}", "${current(products)}");
    let compiled = contract::compile(&source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let turn = crate::mutation::plan_transaction(&plan);
    let wire = |turn| super::wire(&plan, turn, &Default::default(), false, false);
    // This page updates the leaves of its rows, so it has a statement of its own.
    let error = wire(turn.clone()).unwrap_err();
    assert_eq!(error, "The turn prepares no scene");
    let wired = wire(crate::leaf_updates::turn(&plan, turn).unwrap()).unwrap();
    assert!(wired.contains("$settled();prepared=leafPrepare(saved.slots,view);"));

    // The turn of a page that recovers without its gates takes a second argument.
    let source = r#"source report() -> bool:
  url "https://rows.example/report"
source save() -> bool:
  url "https://rows.example/save"
  method "POST"
component App:
  resource ready = report()
  mutation saved as shape bool
  action keep:
    send saved = save()
  view:
    column:
      text (current(ready) ? "current" : "old")
      button "Save" press=keep
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    plan.facts.covered_regions.set(true);
    let helpers = super::helpers(&plan);
    assert!(helpers.contains("function $scalar("));
    assert!(!helpers.contains("function $record("));
    let turn = crate::mutation::plan_transaction(&plan);
    let wired = super::wire(&plan, turn, &Default::default(), false, false).unwrap();
    let turn = wired.split_once("function turn(body,retry){").unwrap().1;
    assert!(turn.contains("$settled();prepared=view();"));
}

#[test]
fn field_defaults_project_only_declared_own_module_properties() {
    let source = r#"type Row = { __proto__: string = "ok", pin: bool = true }
component App:
  resource item = load() as shape Row
  view:
    text item.__proto__
"#;
    let compiled = contract::compile(source).unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    let [module, plain] = ["app.mjs", ""].map(|asset| {
        plan.facts.app_module.asset_path = asset.into();
        super::decode(&plan, plan.resources[0].ty, "item", None).unwrap()
    });
    let script = format!(
        r#"{}
        for (const decode of [item=>{module}, item=>{plain}]) {{
          let reads=0;
          const item={{
            get extra(){{throw Error('unrequested getter')}},
            get pin(){{if(++reads>1)throw Error('read twice');return false}}
          }};
          const first=decode(item);
          if(first[0]!=='ok'||first[1]!==false||reads!==1)throw Error(first);
          Object.defineProperty(item,'__proto__',{{value:'own'}});
          Object.defineProperty(item,'pin',{{value:undefined}});
          const second=decode(item);
          if(second[0]!=='own'||second[1]!==true)throw Error(second);
          const json=decode(JSON.parse('{{"__proto__":"json"}}'));
          if(json[0]!=='json'||json[1]!==true)throw Error(json);
          let late=false, rejected=false;
          try {{decode({{['__proto__']:0,get pin(){{late=true;return true}}}})}}
          catch {{rejected=true}}
          if(!rejected||late)throw Error('expected decoding to stop at the first invalid field');
        }}"#,
        super::helpers(&plan),
    );
    crate::tests::run_js(&script);
}

#[test]
fn each_record_in_a_list_uses_the_same_field_decoders() {
    let compiled = contract::compile(
        r#"type Label = { text: string }
type Item = { label: Label, other: Label, visible: bool = true }
component App:
  resource items = load() as shape Item[]
  view:
    text items.length.toString()
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let ty = plan.resources[0].ty;
    let app = super::decode_app(&plan, ty, "items", Some("1"), super::Marks::Strict).unwrap();
    let json = super::decode(&plan, ty, "v", None).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
        const fields = new Set();
        const count = read => (value, table, app, ...rest) => {{
          fields.add(rest[0] ?? table);
          return read(value, table, app, ...rest);
        }};
        $fields = count($fields);
        $record = count($record);
        for (const decode of [v=>{app},v=>{json}]) {{
          fields.clear();
          const rows = decode([
            {{label:{{text:'a'}},other:{{text:'b'}}}},
            {{label:{{text:'c'}},other:{{text:'d'}},visible:false}}
          ]);
          if (JSON.stringify(rows) !== '[[["a"],["b"],true],[["c"],["d"],false]]') throw Error(rows);
          if (fields.size !== 2) throw Error('field tables: ' + fields.size);
        }}"#,
        super::helpers(&plan),
        super::app_fields(&plan),
    ));
}

#[test]
fn sibling_lists_share_a_reader_but_read_every_record_in_order() {
    let source = r#"type Item = { label: string, enabled: bool = true, rank: number = 0 }
type Group = { first: Item[], last: Item[] }
component App:
  resource group = load() as shape Group
  view:
    text group.first.length.toString()
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let decoder = super::decode_app(
        &plan,
        plan.resources[0].ty,
        "group",
        Some("app"),
        super::Marks::Strict,
    )
    .unwrap();
    assert_eq!(
        decoder.matches(r#"["label","enabled","rank"]"#).count(),
        1,
        "{decoder}"
    );
    crate::tests::run_js(&format!(
        r#"{}{}
        const decode=(v,app)=>{decoder};
        let n=0;
        const item=Object.create({{get label(){{return String(++n)}}}});
        const reply={{first:[item],last:[item,{{label:'3',enabled:false}}]}};
        if(JSON.stringify(decode(reply,1))!=='[[["1",true,0]],[["2",true,0],["3",false,0]]]')throw Error('record order');
        let error;
        try{{decode(reply,0)}}catch(e){{error=e.message}}
        if(error!=='field `first`: field `label` is missing'||n!==2)throw Error(error);
        "#,
        super::helpers(&plan),
        super::app_fields(&plan),
    ));
}

#[test]
fn a_deep_tree_of_sibling_lists_reads_each_type_once() {
    // Two lists at each of 31 levels have 2^31 paths. Reading every path would never end.
    let mut source = String::from("type T0 = { enabled: bool }\n");
    for level in 1..=31 {
        let below = level - 1;
        source += &format!("type T{level} = {{ first: T{below}[], last: T{below}[] }}\n");
    }
    source += "component App:\n  resource tree = load() as shape T31\n  view:\n    text tree.first.length.toString()\n";
    let (done, decoded) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let compiled = contract::compile(&source).unwrap();
        let plan = crate::plan::Plan::new(&compiled);
        let ty = plan.resources[0].ty;
        done.send(super::decode_app(
            &plan,
            ty,
            "tree",
            Some("app"),
            super::Marks::Strict,
        ))
    });
    let limit = std::time::Duration::from_secs(30);
    let decoder = decoded.recv_timeout(limit).expect("a finished reader");
    assert_eq!(decoder.unwrap().matches(r#"["enabled"]"#).count(), 1);
}

#[test]
fn each_mutation_keeps_its_own_reply_sources() {
    let raw = contract::compile(
        r#"component App:
  mutation first as shape string
  mutation second as shape string
  mutation third as shape string
  action save:
    send first = local()
    send second = remote()
    send third = remote()
  action retry:
    send third = local()
  view:
    column:
      button "Save" press=save
      button "Retry" press=retry
"#,
    )
    .unwrap();
    let mut plan = crate::plan::Plan::new(&raw);
    plan.facts.app_module.exports.insert("local".into());
    assert_eq!(
        [2, 1, 0].map(|i| super::sends_app(&plan, i)),
        [true, false, true]
    );
}

#[test]
fn app_records_give_inherited_fields_and_json_gives_only_its_own() {
    let source = r#"type Row = { id: string, constructor: string, toString: string?, pin: bool = true, last: string }
component App:
  resource item = load() as shape Row
  view:
    text `${item.last} ${match failure(item) { case some(f) => f.message, case none => "" }}`
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let ty = plan.resources[0].ty;
    let decoder = super::decode_app(&plan, ty, "item", Some("app"), super::Marks::Strict).unwrap();
    // Required scalars share the validator even beside an optional field and a default.
    assert!(!decoder.contains("v=>$scalar("), "{decoder}");
    let json = super::decode(&plan, ty, "v", None).unwrap();
    let script = format!(
        r#"{}{}
        const app=(v,app=1)=>{decoder}, http=v=>app(v,0), plain=v=>{json};
        const trace=[], read=name=>(trace.push(name),name);
        const base={{get id(){{return read('id')}},get pin(){{throw Error('not its own')}}}};
        const item={{__proto__:base,get last(){{return read('last')}},
          get toString(){{return read('toString')}},get constructor(){{return read('constructor')}}}};
        const row=JSON.stringify(app(item));
        if(row!=='["id","constructor","toString",true,"last"]')throw Error(row);
        if(trace.join()!=='id,constructor,toString,last')throw Error(trace);
        for(const decode of [http,plain]){{
          const full=decode({{id:'a',constructor:'b',last:'c'}});
          if(JSON.stringify(full)!=='["a","b",null,true,"c"]')throw Error(full);
          let error;
          try{{decode({{id:'a',last:'c'}})}}catch(e){{error=e.message}}
          if(error!=='field `constructor` is missing')throw Error(error);
        }}
        // The engine's words for what only a script can answer.
        const refuses=(value,words)=>{{
          let error;
          try{{app(value)}}catch(e){{error=e.message}}
          if(error!==words)throw Error(error);
        }};
        refuses({{}},'field `id`: expected a string, got undefined');
        refuses({{id:undefined}},'field `id`: expected a string, got undefined');
        refuses({{id:'a',last:'c'}},'field `constructor`: expected a string, got a function');
        refuses({{id:1n}},'field `id`: expected a string, got a bigint');
        refuses(()=>1,'expected an object, got a function');"#,
        super::helpers(&plan),
        super::app_fields(&plan),
    );
    crate::tests::run_js(&script);
}

/// A page takes the larger script only when it can show the message of a failure.
#[test]
fn a_page_shows_a_message_only_where_it_reads_one_from_a_failure() {
    let failed = "      match failure(items):\n        some(f):\n          ";
    let chosen =
        "      match (open ? failure(items) : failure(other)):\n        some(f):\n          ";
    let item = "      match first:\n        some(i):\n          text i.title\n";
    for (reads, view) in [
        (true, format!("{failed}text f.message\n")),
        (true, format!("{failed}button \"Keep\" press=keep(f.message)\n")),
        (true, format!("{failed}Why(why=f.message)\n")),
        (true, format!("{chosen}text f.message\n")),
        (true, "      match reason:\n        some(f):\n          text f.message\n".into()),
        (true, "      text (match reason { case some(f) => f.message, case none => \"\" })\n".into()),
        (true, "      text (reason?.message ?? \"\")\n".into()),
        (true, "      text (stored?.message ?? \"\")\n".into()),
        (true, "      match stored:\n        some(f):\n          text f.message\n".into()),
        (true, format!("{failed}button \"Keep\" press=keep_failure(f)\n")),
        (true, format!("{failed}Shown(f=f)\n")),
        (false, format!("{failed}text f.code\n{item}")),
        (false, "      text `${failure(items)?.code ?? \"\"} ${first?.title ?? \"\"}`\n".into()),
        (false, "      text `${stored?.code ?? \"\"} ${(open ? first : last)?.title ?? \"\"}`\n".into()),
        (false, "      text `${stored?.code ?? \"\"} ${match first { case some(i) => i.title, case none => \"\" }}`\n".into()),
        (false, "      text `${failure(items)?.code ?? \"\"} ${items.map((i) => i.title).join(\",\")}`\n".into()),
        (false, format!("{failed}for i in items key=i.id:\n            text `${{f.code}} ${{i.title}}`\n")),
        (false, format!("{failed}match first:\n            some(i):\n              text `${{f.code}} ${{i.title}}`\n")),
    ] {
        let keep_failure = if view.contains("keep_failure") {
            "  action keep_failure(f: Failure):\n    kept = f.message\n"
        } else {
            ""
        };
        let shown = if view.contains("Shown") {
            "component Shown(f: Failure):\n  view:\n    text f.message\n"
        } else {
            ""
        };
        let compiled = contract::compile(&format!(
            r#"type Item = {{ id: string, title: string }}
source read(id: string) -> Item[]:
  url "https://feed.example/{{id}}"
component App:
  state open = false
  state kept = ""
  state stored: Failure? = none
  state list: Item[] = []
  resource items = read("a") as shape Item[] else empty()
  resource other = read("b") as shape Item[] else empty()
  resource rows = read(i.title) for i in list key=i.id as shape Item[]
  derive first = items.find((i) => i.id == "a")
  derive last = items.find((i) => i.id == "z")
  derive reason = open ? failure(items) : failure(other)
  action keep(why: string):
    kept = why
  action measure:
    let box = frame("measure")
    kept = `${{box.y}}`
  action store:
    stored = failure(items)
{keep_failure}  view:
    column:
      button "Measure" press=measure testId="measure"
{view}component Why(why: string):
  view:
    text why
{shown}"#
        ))
        .unwrap();
        let plan = crate::plan::Plan::new(&compiled);
        assert_eq!(super::failures(&plan).message, reads, "{view}");
    }
}

/// The second field of another record costs a page what its first field does.
#[test]
fn a_title_beside_a_failures_code_keeps_the_smaller_script() {
    let size = |field: &str| {
        let (_temp, mut request) = crate::regressions_tests::fixture(&format!(
            r#"type Item = {{ id: string, title: string }}
source read() -> Item[]:
  url "https://feed.example/items"
component App:
  resource items = read() as shape Item[] else empty()
  derive first = items.find((i) => i.id == "a")
  view:
    text `${{failure(items)?.code ?? ""}} ${{first?.{field} ?? ""}}`
"#
        ));
        request.development = false;
        let result = crate::build(&request);
        assert!(result.findings.is_empty(), "{:?}", result.findings);
        (std::fs::read_dir(&request.out).unwrap())
            .map(|file| file.unwrap().metadata().unwrap().len())
            .sum::<u64>()
    };
    assert_eq!(size("title"), size("id"));
}

#[test]
fn a_reply_without_fields_is_refused_in_the_engines_words() {
    let source = r#"type Empty = {}
source keep() -> Empty[]:
  url "https://feed.example/keep"
  method "POST"
component App:
  mutation kept as shape Empty[]
  view:
    text (match failure(kept) { case some(f) => f.message, case none => "" })
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let decode = super::decode(&plan, plan.mutations[0].ty, "v", None).unwrap();
    let array = "const array=v=>v;";
    crate::tests::run_js(&format!(
        r#"{array}const decode=v=>{decode};
        if(JSON.stringify(decode([{{}}]))!=='[[]]')throw Error('refused an empty record');
        let error;
        try{{decode([true])}}catch(e){{error=e.message}}
        if(error!=='expected an object, got a bool')throw Error(error);"#
    ));
}

#[test]
fn a_gate_that_reads_an_item_answer_through_a_derive_checks_for_changes() {
    let source = include_str!("../../apps/web-fixture/src3-items/app.contract").replace(
        "  action remove:",
        "  derive joined = answers.join(\",\")\n  resource next = read(joined) as shape string\n  action remove:",
    );
    let compiled = contract::compile(&source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let runtime = crate::mutation::plan_transaction(&plan);
    let wired = super::wire(&plan, runtime, &Default::default(), false, false).unwrap();
    assert!(wired.contains("before=state()"));
}

#[test]
fn bindings_keep_a_keyed_answer_until_its_values_change() {
    let compiled = contract::compile(include_str!(
        "../../apps/web-fixture/src3-items/app.contract"
    ))
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let runtime = crate::mutation::plan_transaction(&plan);
    let wired = super::wire(&plan, runtime, &Default::default(), false, false).unwrap();
    let gates = &wired
        [wired.find("function resourceKey(").unwrap()..wired.find("function commitView(").unwrap()];
    let check = r#"
const keys=['a','b','a'],forced=new Set();
const family={members:[],each:true,value:[],initial:()=>0,entries:()=>keys.map(k=>[k,k]),
  gate:()=>true,args:k=>[k],request:args=>args};
const resources=[family];
gates();
const [a,b]=family.members.map(i=>resources[i]);
a.value=1;
gates();
const answer=family.value;
a.pending=b.pending=false;
b.failed=true;
b.failure=['offline'];
gates();
if(family.pending||family.failure!==b.failure||family.value!==answer)throw Error('status');
keys.pop();
gates();
if(String(family.value)!=='1,0'||String(answer)!=='1,0,1')throw Error('length');
b.value=-0;
gates();
if(!Object.is(family.value[1],-0))throw Error('changed answer');
"#;
    crate::tests::run_js(&format!("{gates}{check}"));
}

#[test]
fn page_source_decoder_refuses_unknown_checked_enum_members() {
    let source = r#"type Reply = {
  status: enum<"open", "closed">,
  verified: bool,
}

source getReply() -> Reply:
  url "https://sources.example/reply"

component App:
  resource reply = getReply() as shape Reply
  view:
    text reply.status
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    assert!(super::extended(&plan));
    let ty = plan.resources[0].ty;
    let status = plan.fields[plan.type_(ty).fields.iter().next().unwrap().0 as usize].ty;
    assert!(exact_plan::Value::str("open").conforms(&compiled, status));
    assert!(!exact_plan::Value::str("outside").conforms(&compiled, status));
    for status in ["\"outside\"", "42"] {
        let answer = exact_data_seam::Outcome::Response(exact_data_seam::Response {
            status: 200,
            headers: vec![],
            body: format!("{{\"status\":{status},\"verified\":true}}").into_bytes(),
        });
        let error =
            exact_data_seam::fetches::decode_source_reply(&compiled, ty, "getReply", answer)
                .unwrap_err();
        assert!(
            matches!(error, exact_data_seam::DataError::Failed(code, _, _) if code.name() == "shape"),
            "{error:?}"
        );
    }
    let decoder = super::decode(&plan, ty, "answer", Some("reply")).unwrap();
    let script = format!(
        "{}\nconst decode = answer => {decoder};
        const good = decode({{status:'open',verified:true}});
        if(good[0]!=='open' || good[1]!==true) throw Error('control did not decode');
        for(const status of ['outside',42]) {{
            let refused=false;
            try {{
                decode({{status,verified:true}});
            }} catch(error) {{
                if(!error.message.includes('status')) throw error;
                refused=true;
            }}
            if(!refused)throw Error('accepted an invalid enum member: '+status);
        }}
        ",
        super::helpers(&plan)
    );
    crate::tests::run_js(&script);
}

#[test]
fn scalar_record_fields_reuse_the_reader_and_fail_in_order() {
    let page = crate::expr_tests::build(
        r#"routes nav:
  home "/"

type Item = { id: number, title: string, rank: number = 3 }
source load() -> Item[]:
  url "https://messages.example/list"

component App:
  resource items = load() as shape Item[] else empty()
  state saved = 0
  action save(id: number):
    saved = id
  view:
    column:
      text saved.toString()
      for item in items key=item.id:
        button item.title press=save(item.id)
"#,
    )
    .unwrap();
    let fields =
        &page[page.find("function scalar(").unwrap()..page.find("function snapshot(").unwrap()];
    let (_, row) = page.split_once("decode:v=>").unwrap();
    let (row, _) = row.split_once(",source:").unwrap();
    let check = r#"
const read=field;
let count=0;
field=(row,key,decode,...args)=>{
  if(decode===scalar)count++;
  return read(row,key,decode,...args);
};
const seen=[];
const row={get id(){seen.push('id');return 7},get title(){seen.push('title');return 'a'}};
const result=decode([row,{id:2,title:'b',rank:8}]);
if(JSON.stringify(result)!=='[[7,"a",3],[2,"b",8]]'||seen.join()!=='id,title')throw Error('record order');
if(count!==4)throw Error('expected four direct scalar reads, got '+count);
for(const id of [Infinity,'7']){
  let failure;
  try{decode([row,{id,get title(){throw Error('late')}}])}catch(e){failure=e.message}
  if(!failure?.includes('id')||!failure.includes('number')||failure.includes('late'))throw Error('wrong refusal '+failure);
}
"#;
    crate::tests::run_js(&format!("{fields}\nconst decode=v=>{row};\n{check}"));
}
