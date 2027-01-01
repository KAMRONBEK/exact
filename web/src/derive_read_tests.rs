use super::*;

#[test]
fn a_row_with_an_item_does_not_read_its_fallback() {
    for fallback in ["current", "viewport"] {
        let compiled = contract::compile(&format!(
            r#"type Window = {{ width: number }}
component App:
  resource viewport = exactViewport() as shape Window
  derive current = viewport
  state fixed: Window? = none
  view:
    column:
      for item, index in [fixed] key=index:
        let shown = item ?? {fallback}
        text shown.width.toString()
        text (current.width + 1).toString()
"#
        ))
        .unwrap();
        for joined in [false, true] {
            let plan = Plan::new(&compiled);
            plan.facts.derive_cache.set(true);
            plan.facts.joined.set(joined).unwrap();
            define(&plan, 1).unwrap();
            crate::tests::run_js(&format!(
                r#"{}{}
let width;
const resources=[{{get value(){{if(width===null)throw Error('unused {fallback}');return [width]}}}}];
function check(item,next,want){{
  width=item?null:next;
  if(d1('row',{joined}?[item]:item)[0]!==want)throw Error('width '+want);
  if(deriveCache.has('d|1|row'))throw Error('cached the selection');
}}
check([30],10,30);
check([30],11,30);
check(null,11,11);
check(null,12,12);
check([12],12,12);
check(null,15,15);"#,
                prelude(&plan),
                runtime(false, false, false),
            ));
        }
    }
}

#[test]
fn callback_membership_indexes_repeated_reads_during_one_evaluation() {
    let source = r#"component App:
  state items = [0,1,2,3]
  state allow = [1,2]
  derive selected = allow
  derive found = items.filter(x => x > 0 && selected.includes(x) && allow.includes(x))
  view:
    text found.length.toString()
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let read = call(&plan, 1, &Scope::default()).unwrap();
    let script = format!(
        r#"let s0=[0],s1=Array(100).fill(1);
const read=()=>{read};
let builds=0;
class Set extends globalThis.Set {{
    constructor(values) {{super(values); if(values===s1)builds++}}
}}
{}{}
if(read().length || builds)throw Error("early");
s0=[1,2,1];
if(read().join()!=="1,1" || builds)throw Error("short");
s0=Array(40).fill(1).concat([2,3,1]);
if(read().length!==41 || builds!==2)throw Error("repeated");
s1=Array(100).fill(2);
if(read().join()!=="2" || builds!==3)throw Error("stale");
s1=[3];
if(read().join()!=="3" || builds!==3)throw Error("small");
"#,
        prelude(&plan),
        runtime(false, false, false)
    );
    let repeated = script.replace("$membersd0??=$membership", "$membersd0=$membership");
    let stale = format!("let $membersd0;{}", script.replace("let $membersd0;", ""));
    for (fault, code) in [("", script), ("repeated", repeated), ("stale", stale)] {
        let output = crate::tests::bun::run(&code);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), fault.is_empty(), "{error}");
        assert!(error.contains(fault), "{fault}: {error}");
    }
}

#[test]
fn action_reads_the_root_once_per_nonempty_scan_that_needs_it() {
    let compiled = contract::compile(
        r#"component App:
  state items = [0, 1, 2, 3]
  state wanted = 2
  state found = 0
  derive picked = wanted + 0
  action count:
    found = items.filter(x => x > 0 && x <= picked).length
    found = items.filter(x => x > 0 && x > picked).length
  view:
    button "Count" press=count
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::default();
    scope.turns = true;
    let action = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    let check = |action: &str| {
        format!(
            r#"{}
let s0, s1, reads, counts;
function d0() {{ reads++; return s1; }}
function write(_, value) {{ counts.push(value); }}
function count() {{ {action} }}
for (const [items, wanted, expected, n] of [
    [[], 1, '0,0', 0], [[0,0], 2, '0,0', 0],
    [[1,1,2], 1, '2,1', 2], [[1,1,2], 2, '3,0', 2]
]) {{
    s0=items; s1=wanted; reads=0; counts=[];
    count();
    if (counts.join()!==expected || reads!==n) throw Error([counts, reads]);
}}"#,
            include_str!("finite.js")
        )
    };
    crate::tests::run_js(&check(&action));
    assert!(!execute(&check(&action.replace("??=", "="))));
}

#[test]
fn a_projected_flag_tracks_the_row_while_an_equal_list_keeps_its_identity() {
    let compiled = contract::compile(
        r#"type Product = { sale: bool, tags: string[] }
component App:
  state products = [Product(sale=true, tags=["a"])]
  view:
    column:
      for p, i in products key=i:
        Price(sale=p.sale, tags=p.tags)
component Price(sale: bool, tags: string[]):
  view:
    text `${sale ? "sale" : "stock"} ${tags.length}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let mut scope = Scope::at_arm(&plan, plan.derives[0].owner.unwrap());
    scope.turns = true;
    let sale = call(&plan, 0, &scope).unwrap();
    let tags = call(&plan, 1, &scope).unwrap();
    let script = format!(
        r#"{}{}
function read(s){{const k="x",items=[[s,["a"]],0];return [{sale},{tags}];}}
const [before,first]=read(false), [after,second]=read(true);
if(before||!after||first!==second||deriveCache.size!==1)throw Error("projection");
"#,
        runtime(false, false, false),
        prelude(&plan),
    );
    crate::tests::run_js(&script);
}

#[test]
fn present_item_skips_the_inputs_of_its_fallback() {
    let compiled = contract::compile(
        r#"type Row = { id: number, title: string }
component App:
  state title = "Unknown"
  derive missing = Row(id=0, title=title)
  view:
    column:
      for entry, index in [some(Row(id=1, title="First")), none] key=index:
        let item = entry ?? missing
        text item.title
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    plan.facts.indexed.set(true).unwrap();
    define(&plan, 1).unwrap();
    let script = format!(
        r#"{}{}
function read(entry){{return d1('row',[entry,0])[1];}}
if(read([1,'First'])!=='First')throw Error('present');
let s0='Unknown';
if(read(null)!=='Unknown')throw Error('missing');
s0='New';
if(read(null)!=='New'||read([2,'Other'])!=='Other')throw Error('changed');
"#,
        prelude(&plan),
        runtime(false, false, false)
    );
    crate::tests::run_js(&script);
}

#[test]
fn comparing_a_record_covers_its_fields_and_keeps_siblings() {
    let compiled = contract::compile(
        r#"type Size = { width: number, height: number }
type Card = { size: Size, label: string, hidden: bool }
component App:
  state card = Card(size=Size(width=1, height=2), label="new", hidden=false)
  derive textLabel = card.size == Size(width=1, height=2) ? card.label : `${card.size.width} x ${card.size.height}`
  view:
    text textLabel
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    let deps = inputs(&plan, plan.derives[0].body, &Scope::default()).unwrap();
    assert_eq!(deps, ["s0?.[0]", "s0?.[1]"]);
    plan.facts.development = true;
    let deps = inputs(&plan, plan.derives[0].body, &Scope::default()).unwrap();
    assert_eq!(deps.len(), 4);
}

#[test]
fn release_reads_status_flags_without_cache_entries() {
    let compiled = contract::compile(
        r#"source stock() -> string:
  url "https://stock.example/inventory"
component App:
  resource reply = stock() as shape string
  mutation saved as shape string
  derive reading = pending(reply) || failed(reply)
  derive writing = pending(saved) || failed(saved)
  derive label = pending(reply) ? "wait" : reply
  derive many = pending(reply) || failed(reply) || pending(saved) || failed(saved) || failed(reply) || pending(saved)
  view:
    column:
      text label
      Status(broken=failed(reply))
component Status(broken: bool):
  view:
    text broken.toString()
"#,
    )
    .unwrap();
    for (development, hooks, joined) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (false, false, false),
    ] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.release_single_session = !joined;
        plan.facts.joined.set(joined).unwrap();
        plan.facts.test_hooks = hooks;
        plan.facts.derive_cache.set(true);
        for id in 0..4 {
            call(&plan, id, &Scope::default()).unwrap();
        }
        assert!(instructions(plan.code(plan.derives[3].body)).count() > 16);
        assert!(plan.derives[4].unsettled);
        define(&plan, 4).unwrap();
        let js = prelude(&plan);
        for id in 0..5 {
            assert_eq!(
                js.contains(&format!("derived('d|{id}|'")),
                development || hooks || matches!(id, 2 | 3),
                "{js}"
            );
        }
        assert!(execute(&format!(
            r#"{js}{}
const $work={{derives:{{}}}},resources=[{{}}],mutations=[{{}}];
for(const pending of [false,true,false])for(const failed of [true,false]){{
  resources[0]={{pending,failed,value:"item"}};
  mutations[0]={{pending:!pending,failure:failed?null:"bad"}};
  if(d0('')!==(pending||failed)||d1('')!==(!pending||!failed)||
    d2('')!==(pending?"wait":"item")||d3('')!==true||d4('')!==failed)throw Error("status");
}}"#,
            runtime(false, false, false)
        )));
    }
}

#[test]
fn field_inputs_read_the_current_answer_in_order() {
    let compiled = contract::compile(
        r#"type Item = { count: number }
type Stock = { a: number, b: number, c: number, d: Item }
component App:
  resource stock = read() as shape Stock
  derive part = stock.a + stock.b + stock.c + stock.a
  derive size = stock.a + stock.b + stock.c + stock.d.count
  view:
    text size.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let read = |i: usize| inputs(&plan, plan.derives[i].body, &Scope::default()).unwrap();
    let reader = crate::expr::Helper::ResourceField;
    assert_eq!(read(0).len(), 3);
    assert!(!reader.needed(&plan));
    binding_inputs(&plan, plan.derives[1].body, &Scope::default(), false).unwrap();
    assert!(!reader.needed(&plan), "comparing the inputs prints none");
    let deps = read(1).join(",");
    assert!(
        reader.source().len() + deps.len() < "resources[0].value?.[0]".len() * 4,
        "{deps}"
    );
    let helpers = prelude(&plan);
    crate::tests::run_js(&format!(
        r#"
{helpers}
const resources=[{{value:null}}], read=()=>[{deps}];
if (read().some(x=>x!==undefined)) throw Error("empty");
let n=0;
resources[0]={{get value(){{n++;return [n,10*n,100*n,[1000*n]];}}}};
if (read().join()!=="1,20,300,4000") throw Error("order");
resources[0]={{value:[1,2,3,null]}};
if (read().join()!=="1,2,3,") throw Error("replacement");
"#
    ));
}

#[test]
fn a_computed_index_already_tracks_the_entire_list() {
    let compiled = contract::compile(
        r#"component App:
  state values = [2, 3]
  state index = 1
  derive sum = (values.at(index + 1) ?? 0) + values.length + (values.at(0) ?? 0)
  derive head = values.at(0) ?? 0
  derive selected = values.at(index) ?? 0
  view:
    text sum.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let deps = |id: usize| inputs(&plan, plan.derives[id].body, &Scope::default()).unwrap();
    assert_eq!(deps(0), ["s0", "s1"]);
    assert_eq!(deps(1), ["s0?.[0]"]);
    assert_eq!(deps(2), ["s0?.at(s1)", "s1"]);
}

#[test]
fn each_shelf_keeps_its_own_unchanged_cards() {
    let compiled = contract::compile(
        r#"type Group = { cards: number[], stamp: number }
component App:
  state stamp = 0
  action tick:
    stamp = stamp + 1
  view:
    column:
      for shelf in [1, 2] key=shelf:
        let groups = range(2).map(g => Group(cards=[shelf, g * stamp], stamp=stamp))
        button `${groups.length}` press=tick
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    let scope = Scope::at_arm(&plan, plan.derives[0].owner);
    let expr = call(&plan, 0, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
let s0=0;
const read=(k,items)=>{expr}, first=read('a',[1]), second=read('b',[2]);
s0++;
const next=read('a',[1]);
if(next[0][0]!==first[0][0]||read('b',[2])[0][0]!==second[0][0])throw Error('lost cards');
if(first[0][1]!==0||next[0][1]!==1||next[1][0][1]!==1)throw Error('stale group');
"#,
        for_page(&plan, false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn repeated_checked_reads_stay_inside_the_selected_arm() {
    let compiled = contract::compile(
        r#"component App:
  state show = false
  state divisor = 2
  derive amount = 10 / divisor
  derive total = show ? amount + amount + amount : 0
  view:
    text total.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let invoke = call(&plan, 1, &Scope::default()).unwrap();
    let script = format!(
        r#"{}{}
let s0 = false, s1 = 0, reads = 0;
const source = d0;
d0 = (...args) => {{ reads++; return source(...args) }};
const read = () => {invoke};
if (read() !== 0 || reads) throw Error("unselected");
s0 = true;
let failed = false;
try {{ read() }} catch (error) {{ failed = error.message.includes("amount") }}
if (!failed || reads !== 1) throw Error("refusal " + reads);
s1 = 2;
if (read() !== 15 || reads !== 2) throw Error("repeated " + reads);
s1 = 5;
if (read() !== 6 || reads !== 3) throw Error("stale " + reads);
"#,
        prelude(&plan),
        runtime(false, false, false),
    );
    crate::tests::run_js(&script);
}

#[test]
fn changing_one_price_updates_only_the_rows_that_read_it() {
    let compiled = contract::compile(
        r#"component App:
  state prices = [1, 2, 3]
  view:
    column:
      for product, i in [4, 5, 6] key=product:
        let prior = prices.at(i - 1) ?? 0
        let spread = (prices.at(i + 1) ?? 0) - prior
        text spread.toString()
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    let arm = plan.derives[0].owner;
    let mut scope = Scope::at_arm(&plan, arm);
    scope.flat = true;
    let (codes, _) = crate::bindings::codes(&plan, None, arm);
    let row = crate::bindings::inputs(&plan, codes, &scope).unwrap();
    assert_eq!(row, ["s0?.at(items[1]+1)", "s0?.at(items[1]-1)"]);
    plan.facts.development = true;
    plan.facts.derive_cache.set(true);
    define(&plan, 1).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
const $work={{derives:{{}}}};
let s0=[1,2,3];
function check(i,want) {{
    if(d1('item',[4,i])!==want)throw Error('stale spread');
}}
check(0,-1);
s0=[7,2,3];
check(0,-1);
s0=[7,2,4];
check(0,-2);
check(2,-2);
s0=[7,2,4,9];
check(2,7);
if($work.derives[1]!==4)throw Error('compared an unused price');
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn a_shared_body_reads_the_list_at_each_of_its_own_rows() {
    let compiled = contract::compile(
        r#"component App:
  state prices = [1, 2, 3]
  view:
    column:
      for outer, i in [4, 5] key=outer:
        let left = prices.at(i + 1) ?? 0
        text left.toString()
        for inner, j in [6, 7] key=inner:
          let right = prices.at(j + 1) ?? 0
          text right.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    let inner = plan.derives[1].owner;
    let mut scope = Scope::at_arm(&plan, inner);
    scope.flat = true;
    // Both bodies count from the row that declares them. The inner row reads each at its own depth.
    let codes = [0, 1].map(|id| {
        let read = |c: &Code| {
            instructions(plan.code(*c))
                .any(|i| i.is_ok_and(|i| i.op == Opcode::LoadDerive && i.args[0] == id))
        };
        let mut all = crate::bindings::codes(&plan, None, plan.derives[id as usize].owner).0;
        all.retain(read);
        all[0]
    });
    let row = crate::bindings::inputs(&plan, codes.to_vec(), &scope).unwrap();
    assert_eq!(row, ["s0?.at(items[1]+1)", "s0?.at(items[3]+1)"]);
}

#[test]
fn nested_rows_read_scalar_fields_from_the_parent_frame() {
    let compiled = contract::compile(
        r#"type Group = { title: string, enabled: bool }
component App:
  state groups = [Group(title="Fruit", enabled=true)]
  view:
    column:
      for group in groups key=group.title:
        let title = group.title
        let enabled = group.enabled
        if group.title != "":
          for item in ["a","b"] key=item:
            let label = enabled ? title : item
            text label
"#,
    )
    .unwrap();
    for indexed in [false, true] {
        let plan = Plan::new(&compiled);
        plan.facts.joined.set(true).unwrap();
        plan.facts.indexed.set(indexed).unwrap();
        plan.facts.derive_cache.set(true);
        let scope = Scope::at_arm(&plan, plan.derives[2].owner);
        let title = call(&plan, 0, &scope).unwrap();
        let enabled = call(&plan, 1, &scope).unwrap();
        let offset = if indexed { 2 } else { 1 };
        assert_eq!(title, format!("items[{offset}][0]"));
        assert_eq!(enabled, format!("items[{offset}][1]"));
        let label = call(&plan, 2, &scope).unwrap();
        crate::tests::run_js(&format!(
            r#"{}{}
function read(row) {{
    const k = 'row', items = ['a',{}row];
    return {label};
}}
if (read(['Fruit', true]) !== 'Fruit' || read(['Veg', true]) !== 'Veg'
    || read(['Veg', false]) !== 'a') throw Error('stale field');
"#,
            runtime(false, false, false),
            prelude(&plan),
            if indexed { "0," } else { "" },
        ));
    }
}

#[test]
fn a_nested_row_reads_only_the_rows_its_label_names() {
    let compiled = contract::compile(
        r#"type Group = { title: string, notes: string[] }
component App:
  state groups = [Group(title="Fruit", notes=["ripe"])]
  view:
    column:
      for group in groups key=group.title:
        match first(group.notes):
          some(note):
            let caption = `${note}: ${group.title}`
            text caption
          none:
            text "None"
        for item in ["a"] key=item:
          let label = `${group.title}!`
          text label
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 0).unwrap();
    define(&plan, 1).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
for(const title of ['Fruit','Veg']) {{
    const inner=[,[title]];
    Object.defineProperty(inner,0,{{get(){{throw Error('read an unused row');}}}});
    if(d1('k',inner)!==title+'!')throw Error('stale label');
    for(const note of ['ripe','new'])
        if(d0('k',[note,[title]])!==note+': '+title)throw Error('stale caption');
}}
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn rows_test_a_short_text_without_a_cache_entry() {
    let compiled = contract::compile(
        r#"type Product = { code: string, label: string, hidden: bool }
component App:
  state products = [Product(code="P", label="Apple", hidden=false)]
  view:
    column:
      for p in products key=p.code:
        let code = p.code
        let width = code.startsWith("P") ? 32 : 16
        let fresh = !p.hidden && p.label.endsWith("le")
        let chosen = p.label.startsWith(p.hidden ? p.code : "A")
        text `${width} ${fresh} ${chosen}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    for id in 0..4 {
        define(&plan, id).unwrap();
    }
    crate::tests::run_js(&format!(
        r#"{}{}
function check(row, width, fresh, chosen) {{
    if(d1('p',[row])!==width||d2('p',[row])!==fresh)throw Error('wrong text');
    if(deriveCache.size)throw Error('cached a short test');
    // The prefix can be the whole code, so its length has no bound.
    if(d3('p',[row])!==chosen||deriveCache.size!==1)throw Error('compared an unbounded text');
    deriveCache.clear();
}}
check(['P','Apple',false],32,true,true);
check(['C','Berry',true],16,false,false);
check(['','',false],16,false,false);
check(['P','\u05d0le',false],32,true,false);
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn rows_compare_a_short_tag_without_a_cache_entry() {
    let long = "x".repeat(33);
    let compiled = contract::compile(&format!(
        r#"type Product = {{ code: string, count: number }}
component App:
  state products = [Product(code="Sale", count=2)]
  view:
    column:
      for p in products key=p.code:
        let standard = p.code != "Sale" && p.count > 1
        let long = p.code == "{long}"
        let pair = p.code == (p.count > 1 ? p.code : "Sale")
        text `${{standard}} ${{long}} ${{pair}}`
"#
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    for id in 0..3 {
        define(&plan, id).unwrap();
    }
    assert!(emit_definitions(&plan).contains("derived('d|1|"));
    crate::tests::run_js(&format!(
        r#"{}{}
if(d0('p',[['Sale',2]])||!d0('p',[['New',2]])||d0('p',[['New',1]]))throw Error('wrong tag');
if(deriveCache.size)throw Error('cached a short comparison');
if(!d2('p',[['New',2]])||d2('p',[['New',1]])||deriveCache.size!==1)throw Error('unbounded text');
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn joined_resource_reads_track_the_reply_without_a_second_cache() {
    let compiled = contract::compile(
        r#"type Shelf = { books: string[] }
source library() -> Shelf:
  url "https://example.org/books"
component App:
  resource answer = library() as shape Shelf else empty()
  derive shelf = answer
  derive busy = pending(answer)
  derive offline = failed(answer)
  view:
    text (busy ? "Loading" : (offline ? "Offline" : shelf.books.at(0) ?? ""))
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    for id in 0..3 {
        define(&plan, id).unwrap();
    }
    crate::tests::run_js(&format!(
        r#"{}{}
const answer={{value:[[]],pending:true,failed:false}},resources=[answer];
function check(title,pending,failed){{
  if(d0('')[0][0]!==title||d1('')!==pending||d2('')!==failed)throw Error("stale reply");
}}
check(undefined,true,false);
answer.pending=false;
answer.value=[["Poems"]];
check("Poems",false,false);
answer.value=[["Poems"]];
answer.failed=true;
check("Poems",false,true);
if(deriveCache.size)throw Error("extra resource cache");
"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn a_small_state_test_needs_no_row_cache() {
    let compiled = contract::compile(
        r#"type Filter = { category: string, tags: string[] }
component App:
  state selected = Filter(category="All", tags=[])
  state other = Filter(category="Sale", tags=[])
  derive sale = selected.category == "Sale"
  derive clear = selected == Filter(category="All", tags=[])
  derive same = selected == other
  view:
    text (clear ? "All" : (sale || same ? "Sale" : "Other"))
"#,
    )
    .unwrap();
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.joined.set(true).unwrap();
        plan.facts.derive_cache.set(true);
        for id in 0..3 {
            define(&plan, id).unwrap();
        }
        let script = format!(
            r#"{}{}
const $work={{derives:{{}}}}, s1=["Sale",[]];
let s0;
function check(filter, sale, clear, same) {{
    s0=filter;
    if(d0('')!==sale||d1('')!==clear||d2('')!==same) process.exit(1);
}}
check(["All",[]],false,true,false);
check(["All",["new"]],false,false,false);
check(["Sale",[]],true,false,true);
if(deriveCache.size!=={}) process.exit(2);
"#,
            prelude(&plan),
            runtime(false, false, false),
            if development { 3 } else { 1 },
        );
        assert!(execute(&script), "{script}");
    }
}

#[test]
fn typing_past_empty_keeps_only_the_reads_that_see_the_text() {
    let compiled = contract::compile(
        r#"type Answer = { label: string }
component App:
  state draft = ""
  resource reply = suggest(draft) as shape Answer
  derive total = draft == "" ? 0 : range(12).filter(i => i > 2).length
  derive hasLabel = reply.label != ""
  derive caption = draft == "" ? "Title" : draft
  action edit(word: string):
    draft = word
  view:
    column:
      input aria-label="Title" input=edit value=draft
      text `${total} ${hasLabel} ${caption}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let read = |id: usize| inputs(&plan, plan.derives[id].body, &Scope::default()).unwrap();
    assert_eq!(read(0), [r#"s0==="""#]);
    assert_eq!(read(1), [r#"resources[0].value?.[0]==="""#]);
    assert_eq!(read(2), ["s0"]);
}

#[test]
fn a_pending_group_changes_only_when_its_answer_changes() {
    let compiled = contract::compile(
        r#"component App:
  mutation added as shape string
  mutation saved as shape string
  mutation removed as shape string
  derive editing = pending(added) || pending(saved)
  derive busy = editing || pending(removed)
  derive label = busy ? "Wait" : "Ready"
  derive details = (busy && pending(added)) ? "New" : "List"
  view:
    text label
"#,
    )
    .unwrap();
    for (development, hooks) in [(false, false), (true, false), (false, true)] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.test_hooks = hooks;
        plan.facts.derive_cache.set(true);
        for id in [2, 3] {
            define(&plan, id).unwrap();
        }
        crate::tests::run_js(&format!(
            r#"{}{}
const $work={{derives:{{}}}}, mutations = [{{}},{{}},{{}}];
let changes = 0;
function check(flags) {{
  mutations.forEach((m,i)=>m.pending=!!(flags & (1<<i)));
  const before = deriveCache.get('d|2|');
  if(d2('') !== (flags ? 'Wait' : 'Ready') || d3('') !== (flags&1?'New':'List')) throw Error(flags);
  if(before !== deriveCache.get('d|2|')) changes++;
}}
[0,1,3,2,6,4,0].forEach(check);
if(changes!=={}) throw Error('label recomputed '+changes+' times');"#,
            prelude(&plan),
            runtime(false, false, false),
            if development || hooks { 7 } else { 3 },
        ));
    }
}

#[test]
fn only_settled_literal_lists_can_skip_the_read_check() {
    let raw = contract::compile(
        r#"component App:
  state n = 2
  derive fixed = [1, 2]
  derive alias = fixed
  derive pair = [1, n]
  derive generated = range(n)
  view:
    text "Values"
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    assert_eq!(
        [0, 1, 2, 3].map(|id| read_may_refuse(&plan, id)),
        [false, false, true, true]
    );
}

#[test]
fn effects_reach_both_sides_of_a_cycle_before_reuse() {
    let mut raw = contract::compile(
        r#"component App:
  state n = 2
  derive seed = [n]
  derive next = seed
  derive values = range(n)
  derive pick = n > 0 ? values : next
  view:
    text "Values"
"#,
    )
    .unwrap();
    // Close the cycle after compilation. The alias reads the selection, which
    // in turn reads the alias and the independent range.
    let pick = raw.derives[3].body;
    let alias = raw.derives[1].body;
    raw.derives[0].body = pick;
    let plan = Plan::new(&raw);
    assert!(effects(&plan, pick).range);
    assert!(plan.facts.effects.borrow()[&alias].range);
}

#[test]
fn scalar_resource_reads_follow_replies_without_cache_entries() {
    let compiled = contract::compile(
        r#"type Gauge = { reading: number }
source sample() -> Gauge:
  url "https://example.org/sample"
component App:
  resource gauge = sample() as shape Gauge else empty(reading=0)
  derive level = gauge.reading
  derive ready = !pending(gauge)
  derive adjusted = level + 1
  view:
    column:
      if ready:
        text adjusted.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    for id in 0..3 {
        define(&plan, id).unwrap();
    }
    crate::tests::run_js(&format!(
        r#"{}{}
const resources = [{{value:[-0],pending:true}}];
if (!Object.is(d0(''),-0) || d1('')) throw Error('initial');
resources[0] = {{value:[42],pending:false}};
if (d0('')!==42 || !d1('') || d2('')!==43) throw Error('reply');
if (deriveCache.size!==1) throw Error('cached resource field');
resources[0].value = [Infinity];
let failure;
try {{ d0(''); }} catch(e) {{ failure = e; }}
if (!failure?.message.includes('NonFiniteValue')) throw Error('unchecked number');
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn a_shared_flag_can_short_circuit_a_row() {
    let compiled = contract::compile(
        r#"type Stock = { ready: bool, reserved: bool }
type Settings = { show: bool }
component App:
  state settings = Settings(show=true)
  state stock = [Stock(ready=true, reserved=false)]
  resource reply = load() as shape Settings else empty()
  derive visible = settings.show
  derive ready = reply.show
  action toggle:
    settings = Settings(show=!visible)
  view:
    column:
      button "Toggle" press=toggle
      for item, i in stock key=i:
        let available = item.ready && !item.reserved
        let display = visible && available
        let listed = ready && available
        text (display ? "Available" : "")
        text (listed ? "Listed" : "")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 3).unwrap();
    define(&plan, 4).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
let s0=[true];
const resources=[{{value:[true]}}];
for (const [read, set] of [
  [d3, value => s0=[value]],
  [d4, value => resources[0].value=[value]],
]) {{
  const show = (key, ready, reserved) => read(key, [[ready, reserved], 0]);
  if (!show("a", true, false) || show("b", true, true)) throw Error("bad initial row");
  set(false);
  if (read("a", [null])) throw Error("stale flag");
  set(true);
  if (show("a", false, false) || !show("b", true, false)) throw Error("stale row");
}}
if (deriveCache.size) throw Error("unexpected cache entry");
"#,
        prelude(&plan),
        runtime(false, false, false),
    ));
}

#[test]
fn row_fallback_inputs_follow_only_missing_items() {
    let compiled = contract::compile(
        r#"type Card = { title: string }
component App:
  resource latest = load() as shape Card else empty()
  derive fallback = latest
  state cards = [some(Card(title="A")), none]
  view:
    column:
      for card, i in cards key=i:
        let chosen = card ?? fallback
        let label = i == 0 ? chosen.title : "Other"
        text label
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    plan.facts.indexed.set(true).unwrap();
    define(&plan, 2).unwrap();
    let label = &plan.derives[2];
    let mut scope = Scope::at_arm(&plan, label.owner);
    scope.flat = true;
    let inputs = printed_inputs(&plan, label.body, &scope, true)
        .unwrap()
        .values
        .join(",");
    crate::tests::run_js(&format!(
        r#"{}{}
let reads = 0, title = "B";
const resources = [{{get value(){{reads++;return [title]}}}}];
const row = ["A"], read = value => {{
    const items = [value,0], k = "row";
    return derived("outer",[{inputs}],()=>d2(k,items));
}};
if(read(row)!=="A" || reads) throw Error("read of an unused fallback");
if(read(null)!=="B") throw Error("missing fallback");
title = "C";
if(read(null)!=="C" || read(row)!=="A") throw Error("stale label");
"#,
        prelude(&plan),
        runtime(false, false, false),
    ));
}

#[test]
fn a_flat_row_binding_compares_its_item_once() {
    let compiled = contract::compile(
        r#"type Card = { title: string }
component App:
  resource latest = load() as shape Card else empty()
  state cards = [some(Card(title="A")), none]
  view:
    column:
      for card, i in cards key=i:
        let chosen = card ?? latest
        text chosen.title
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let chosen = &plan.derives[0];
    let mut scope = Scope::at_arm(&plan, chosen.owner);
    scope.flat = true;
    let values = printed_inputs(&plan, chosen.body, &scope, true)
        .unwrap()
        .values;
    assert_eq!(
        crate::shapes::inputs(&plan, &scope, values),
        "[v===null&&resources[0].value,v,x]"
    );
}

#[test]
fn only_complete_row_projections_use_the_item_as_an_input() {
    let compiled = contract::compile(
        r#"type Entry = { a: number, b: number, c: number, d: number, e: number, f: number, g: number }
component App:
  state entries = [Entry(a=1,b=2,c=3,d=4,e=5,f=6,g=7)]
  view:
    column:
      for row in entries key=row.a:
        let sum = row.a / 1 + row.b + row.c + row.d + row.e + row.f + row.g
        let difference = row.a / 1 - row.b - row.c - row.d - row.e - row.f - row.g
        let partial = row.a / 1 + row.g
        text partial.toString()
        text sum.toString()
        text difference.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 0).unwrap();
    define(&plan, 1).unwrap();
    define(&plan, 2).unwrap();
    let script = prelude(&plan);
    crate::tests::run_js(&format!(
        r#"{script}{}
let reads=0;
const row=new Proxy([1,2,3,4,5,6,7],{{get(a,i){{reads++;return a[i]}}}});
function check(key,row) {{
    if(d0(key,[row])!==21+row[6] || d1(key,[row])!==-19-row[6]) throw Error("stale row");
}}
check("a",row);
check("b",[1,2,3,4,5,6,8]);
reads=0;
if(d0("a",[row])!==28 || d1("a",[row])!==-26 || reads) throw Error("reread the retained row");
check("a",[1,2,3,4,5,6,9]);
if(d2("a",[row])!==8) throw Error("partial sum");
reads=0;
if(d2("a",[row])!==8 || reads!==2) throw Error("partial input");
"#,
        runtime(false, false, false)
    ));
}

#[test]
fn a_binding_reads_each_settled_record_once() {
    let compiled = contract::compile(
        r#"type Box = { x: number, y: number, w: number, h: number, z: number }
component App:
  state n = 2
  state depth = 4
  derive frame = Box(x=n, y=3, w=5, h=7, z=depth)
  derive total = frame.y + frame.x + frame.w + frame.h + frame.z
  derive edges = frame.y + frame.x + frame.h + frame.w + frame.x
  derive same = (frame == Box(x=0, y=3, w=5, h=7, z=4)) == (frame.x == frame.y)
  view:
    text `${total} ${edges} ${same}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let deps = |i: usize| inputs(&plan, plan.derives[i].body, &Scope::default()).unwrap();
    assert_eq!(deps(1), ["d0('')"]);
    assert_eq!(deps(3), ["d0('')"]);
    let fields = deps(2).join(",");
    assert_eq!(fields.matches("d0('')").count(), 1);
    crate::tests::run_js(&format!(
        r#"{}{}
let s0=2,s1=4;
const read=()=>[{fields}],before=read();
s1=9;
if(!cacheEqual(before,read()))throw Error('read depth');
s0=3;
if(cacheEqual(before,read()))throw Error('missed x');
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn optional_row_labels_share_the_record_cache() {
    let source = r#"type Entry = { id: number, label: string, tags: string[] }
component App:
  state entries = [Entry(id=1, label="One", tags=[])]
  view:
    column:
      for n in [1, 2] key=n:
        let chosen = entries.find(x => x.id == n)
        let title = match chosen { case some(x) => x.label, case none => "Empty" }
        let short = chosen?.label ?? "Empty"
        let id = chosen?.id ?? 0
        let next = chosen?.label ?? `Row ${n}`
        text `${title} ${short} ${id} ${next}`
"#;
    let compiled = contract::compile(source).unwrap();
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.derive_cache.set(true);
        plan.facts.joined.set(true).unwrap();
        for id in 1..5 {
            define(&plan, id).unwrap();
        }
        let labels = if development { 3 } else { 0 };
        crate::tests::run_js(&format!(
            r#"import assert from 'node:assert/strict';
{}{}
const $work = {{derives: {{}}}};
let s0 = [[1, "One", []]];
const read = (key, n) => [d1, d2, d3].map(f => f(key, [n]));
assert.deepEqual([read('a', 1), read('b', 2)], [["One", "One", 1], ["Empty", "Empty", 0]]);
s0 = [[2, "", []]];
assert.deepEqual([read('a', 1), read('b', 2)], [["Empty", "Empty", 0], ["", "", 2]]);
s0 = [];
assert.deepEqual(read('b', 2), ["Empty", "Empty", 0]);
assert.equal(deriveCache.size, 2 + 2 * {labels});
// A fallback that reads the row keeps its own entry.
assert.equal(d4('a', [1]), "Row 1");
assert.equal(deriveCache.size, 3 + 2 * {labels});
s0 = [[1, "One", []], [1, "Two", []]];
s0[0][0] = NaN;
assert.deepEqual(read('a', 1), ["Two", "Two", 1]);
"#,
            prelude(&plan),
            runtime(false, false, false),
        ));
    }
}

#[test]
fn rows_compare_a_one_field_record_without_a_cache_entry() {
    let long = "x".repeat(33);
    let compiled = contract::compile(&format!(
        r#"type Tag = {{ name: string }}
type Product = {{ hidden: bool, label: string, tag: Tag }}
component App:
  state products = [Product(hidden=false, label="Apple", tag=Tag(name="Sale"))]
  view:
    column:
      for p in products key=p.label:
        let badge = !p.hidden && p.tag == Tag(name="Sale") ? p.label : ""
        let long = p.tag == Tag(name="{long}")
        let other = p.tag != (p.hidden ? p.tag : Tag(name="Sale"))
        text `${{badge}} ${{long}} ${{other}}`
"#
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    for id in 0..3 {
        define(&plan, id).unwrap();
    }
    assert!(emit_definitions(&plan).contains("derived('d|1|"));
    crate::tests::run_js(&format!(
        r#"import assert from 'node:assert/strict';
{}{}
const item = (hidden, name) => [[hidden, "Apple", [name]]];
const badge = (...p) => d0('p', item(...p));
assert.deepEqual([badge(false, "Sale"), badge(false, "New"), badge(true, "Sale")], ["Apple", "", ""]);
assert.equal(deriveCache.size, 0);
// An operand that a branch supplies keeps its entry.
assert.deepEqual([d2('p', item(true, "New")), d2('p', item(false, "New"))], [false, true]);
assert.equal(deriveCache.size, 1);
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn only_a_complete_set_of_record_fields_compares_the_whole_slot() {
    let compiled = contract::compile(
        r#"type Range = { start: number, end: number, scale: number }
component App:
  state span = Range(start=3, end=8, scale=2)
  derive length = span.end - span.start
  derive width = (span.end - span.start) * span.scale
  view:
    text `${length} ${width}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let deps = |i: usize| inputs(&plan, plan.derives[i].body, &Scope::default()).unwrap();
    assert_eq!(deps(0), ["s0?.[0]", "s0?.[1]"]);
    assert_eq!(deps(1), ["s0"]);
}

#[test]
fn conditional_field_inputs_follow_the_selected_resource() {
    let source = r#"type Catalog = { prices: number[], name: string, code: string }
type Bundle = { catalog: Catalog }
component App:
  state visible = true
  resource current = readCurrent() as shape Catalog
  resource saved = readSaved() as shape Bundle
  derive choice = SELECT ? current : saved.catalog
  derive label = visible ? choice.name : OTHERWISE
  view:
    text label
"#;
    for (test, otherwise, expected) in [
        ("true", "\"\"", vec!["resources[0].value?.[1]", "s0"]),
        ("false", "\"\"", vec!["resources[1].value?.[0]?.[1]", "s0"]),
        ("true", "choice.code", vec!["resources[0].value", "s0"]),
        (
            "false",
            "choice.code",
            vec!["resources[1].value?.[0]", "s0"],
        ),
        (
            "visible",
            "\"\"",
            vec!["resources[0].value", "resources[1].value?.[0]", "s0"],
        ),
    ] {
        let source = source
            .replace("SELECT", test)
            .replace("OTHERWISE", otherwise);
        let compiled = contract::compile(&source).unwrap();
        for development in [false, true] {
            let mut plan = Plan::new(&compiled);
            plan.facts.development = development;
            let keys = inputs(&plan, plan.derives[1].body, &Scope::default()).unwrap();
            assert_eq!(keys, expected);
        }
    }
}

#[test]
fn a_field_of_a_row_alias_reads_the_declaring_frame() {
    let mut compiled = contract::compile(
        r#"type Product = { title: string, price: number }
type Offer = { product: Product }
component App:
  state offers = [Offer(product=Product(title="Mug", price=4))]
  view:
    column:
      for offer in offers key=offer.product.title:
        let product = offer.product
        for size in ["S", "L"] key=size:
          let caption = product.title
          text caption
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    plan.facts.flat_view.set(true);
    let label = &plan.derives[1];
    let mut scope = Scope::at_arm(&plan, label.owner);
    scope.flat = true;
    let body = crate::expr::lower(&plan, label.body, &scope).unwrap();
    let deps = inputs(&plan, label.body, &scope).unwrap();
    assert_eq!(deps, ["items[1][0]?.[0]"]);
    let outer = scope.frame_region(1).unwrap();
    let inner = scope.frame_region(0).unwrap();
    assert!(plan.facts.outer_item_reads.borrow()[&(outer, inner)].contains(&Some(0)));
    assert_eq!(body, "items[1][0][0]");
    assert!(crate::binding_elide::elide_value_binding(&plan, label.body, &scope, false).unwrap());
    assert!(!crate::binding_elide::elide_value_binding(&plan, label.body, &scope, true).unwrap());
    assert!(call(&plan, 0, &scope).unwrap().starts_with("d0("));

    // A settled record without a proof of finite prices must check every field.
    compiled.derives[0].unsettled = false;
    let checked = Plan::new(&compiled);
    checked.facts.joined.set(true).unwrap();
    checked.facts.derive_cache.set(true);
    checked.facts.guarded.set(true).unwrap();
    assert!(checked.facts.view.analysis.finite_writes.set(None).is_ok());
    assert!(finite_writes::needs_derive_check(&checked, 0));
    let code = checked.derives[1].body;
    let expr = crate::expr::lower(&checked, code, &scope).unwrap();
    assert!(expr.starts_with("d0("));
    assert!(inputs(&checked, code, &scope).unwrap()[0].starts_with("d0("));
}

#[test]
fn a_nested_reader_passes_just_the_item_to_its_parent() {
    let compiled = contract::compile(
        r#"type Product = { name: string, price: number }
component App:
  state products = [Product(name="Tea", price=4)]
  view:
    column:
      for product, position in products key=product.name:
        let prices = [product.price, product.price * 2]
        if product.price > 0:
          for size in [0, 1] key=size:
            let price = (prices.at(size) ?? 0) + position
            text price.toString()
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.release_single_session = true;
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    let price = call(&plan, 1, &Scope::at_arm(&plan, plan.derives[1].owner)).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
function read(size, amount, position) {{
    const k='a', items=[size, 0, ['Tea', amount], position];
    items.slice=()=>{{throw Error('copied frame')}};
    return {price};
}}
if(read(1,4,0)!==8||read(0,4,1)!==5||read(1,5,1)!==11)throw Error('stale price');
"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn a_false_row_field_skips_the_remaining_cache_inputs() {
    let compiled = contract::compile(
        r#"type Product = { active: bool, label: string, code: string }
component App:
  state enabled = true
  state products = [Product(active=true, label="Apple", code="P")]
  view:
    column:
      for p in products key=p.code:
        let listed = p.active && p.label < p.code && enabled
        text (listed ? "Listed" : "Hidden")
"#,
    )
    .unwrap();
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.joined.set(true).unwrap();
        plan.facts.derive_cache.set(true);
        define(&plan, 0).unwrap();
        crate::tests::run_js(&format!(
            r#"{}{}
const $work={{derives:{{}}}};
let s0=false;
const listed=active=>d0('p',[[active,"Apple","P"]]);
if(listed(false)||deriveCache.size!=={})throw Error('inactive');
if(listed(true)||deriveCache.size!==1)throw Error('enabled');
s0=true;
if(!listed(true)||listed(false))throw Error('stale');
"#,
            prelude(&plan),
            runtime(false, false, false),
            usize::from(development),
        ));
    }
}

#[test]
fn wide_slot_reads_are_shared_only_during_a_view() {
    let states: String = (0..32).map(|i| format!("  state count{i} = 0\n")).collect();
    let sum = (0..32)
        .map(|i| format!("count{i}"))
        .collect::<Vec<_>>()
        .join(" + ");
    let app = contract::compile(&format!(
        r#"component App:
{states}  state fees = [1, 3]
  view:
    column:
      for item, i in [1, 2] key=item:
        let total = item + {sum} + (fees.at(i) ?? 0)
        text total.toString()
"#
    ))
    .unwrap();
    let mut plan = Plan::new(&app);
    plan.facts.release_single_session = true;
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 0).unwrap();
    let bindings: String = (0..32).map(|i| format!("let s{i}=0;")).collect();
    crate::tests::run_js(&format!(
        r#"{bindings}let s32=[1,3];{}{}
function check(ok){{if(!ok)throw Error('unexpected slot value')}}
function read(a,b){{
  check(d0('a',[1,0])===a && d0('b',[2,1])===b);
  const inputs=k=>deriveCache.get('d|0|'+k).inputs;
  const shared=inputs('a').find(Array.isArray);
  check(shared?.length===32 && inputs('b').includes(shared));
}}
$withSlots(()=>read(2,5));
s31=5;
try{{$withSlots(()=>{{read(7,10);throw 1}})}}catch(e){{check(e===1)}}
s0=7;
check(d0('a',[1,0])===14);
s31=1;
s32=[4,2];
$withSlots(()=>read(13,12));
"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn wide_slot_reads_outside_a_list_stay_in_the_reader() {
    let states: String = (0..32).map(|i| format!("  state count{i} = 0\n")).collect();
    let sum = (0..32)
        .map(|i| format!("count{i}"))
        .collect::<Vec<_>>()
        .join(" + ");
    for (list, shared) in [("", false), ("      for line in [1, 2] key=line:\n", true)] {
        let pad = if shared { "  " } else { "" };
        let app = contract::compile(&format!(
            r#"component App:
{states}  state orders = [1, 3]
  view:
    column:
{list}{pad}      match first(orders):
{pad}        case some(order):
{pad}          let total = order + {sum}
{pad}          text total.toString()
{pad}        case none:
{pad}          text "No orders"
"#
        ))
        .unwrap();
        let mut plan = Plan::new(&app);
        plan.facts.release_single_session = true;
        plan.facts.joined.set(true).unwrap();
        plan.facts.derive_cache.set(true);
        define(&plan, 0).unwrap();
        assert_eq!(prelude(&plan).contains("$readSlots("), shared);
        assert_eq!(crate::expr::Helper::SlotGroup.needed(&plan), shared);
    }
}
