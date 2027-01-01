use crate::list_window::Selection;
use crate::plan::Plan;

#[test]
fn windows_reuse_only_local_keys_and_complete_page_projections() {
    let source = r#"type Page = { items: number[64], after: number? }
component App:
  state offset = 0
  state stable = [3, 4]
  resource feed = read(cursor)
    pages cursor: number
    next page => page.after
    limit 10
    as shape Page
  derive rows = feed.map(page => page.items).flat()
  view:
    list listStyle="none" virtualized=true height=96 width=120:
      for item, i in SUBJECT key=KEY:
        view height=24 testId=`row-${i}`
"#;
    for (subject, key, field) in [
        ("rows", "item", Some(0)),
        ("rows", "(i + 1)", Some(0)),
        ("rows", "item.toString()", Some(0)),
        ("feed.map(page => page.items).flat()", "item", Some(0)),
        ("feed", "i", Some(-1)),
        ("rows.slice(0, rows.length)", "item", None),
        ("rows", "(offset + i)", None),
    ] {
        let source = source.replace("SUBJECT", subject).replace("KEY", key);
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        plan.facts.flat_view.set(true);
        let mut census = crate::census::Census::default();
        let region = &plan.regions[0];
        let rows =
            crate::resource::children(&plan, region.parent, region.arm, &mut census).unwrap();
        assert_eq!(census.list_windows.pages, field.is_some(), "{source}");
        if let Some(field) = field {
            assert!(
                rows.starts_with(&format!("windowEach(pageView(resources[0],{field}),")),
                "{rows}"
            );
        }
    }
    let (declarations, _) = source.split_once("  view:").unwrap();
    for (subject, key) in [
        ("rows", "(item + outer)"),
        ("rows", "outerIndex"),
        ("stable", "(item + outer)"),
        ("stable", "outerIndex"),
    ] {
        let nested = format!(
            r#"{declarations}  view:
    column:
      for outer, outerIndex in [1, 2] key=outer:
        list listStyle="none" virtualized=true height=96 width=120:
          for item in {subject} key={key}:
            column height=24:
              text item.toString()
"#
        );
        let compiled = contract::compile(&nested).unwrap();
        let plan = Plan::new(&compiled);
        let window = crate::list_window::windows(&plan).values().next().unwrap();
        assert!(!window.item_only_key, "{nested}");
    }
}

#[test]
fn a_key_that_chooses_by_its_own_row_is_reused() {
    for (key, own) in [
        ("item", true),
        ("(item > 3 ? item : i)", true),
        ("(item > 3 && i > 2)", true),
        ("([\"a\"].at(i) ?? \"none\")", true),
        ("(words.at(i) ?? \"none\")", false),
        ("tag(item)", true),
        ("(item > 3 ? item : offset)", false),
        ("(outer > 3 ? item : i)", false),
        ("(item > 3 ? item : outerIndex)", false),
    ] {
        let source = format!(
            r#"fn tag(n: number) -> string = `t${{n}}`
component App:
  state offset = 0
  state words = ["a"]
  state rows = [3, 4]
  view:
    column:
      for outer, outerIndex in [1, 2] key=outer:
        list listStyle="none" virtualized=true height=96 width=120:
          for item, i in rows key={key}:
            column height=24:
              text item.toString() id=`t${{item}}`
"#
        );
        let compiled = contract::compile(&source).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let plan = Plan::new(&compiled);
        let window = crate::list_window::windows(&plan).values().next().unwrap();
        assert!(window.fragments);
        // Rows with ids wait for their key, so they are built on demand only when it is reused.
        assert_eq!((window.item_only_key, window.lazy), (own, own), "{key}");
    }
}

#[test]
fn lazy_rows_restore_the_parent_id_suffix_on_return_and_throw() {
    let runtime = super::super::runtime(
        false,
        (false, false),
        false,
        Selection {
            element: true,
            proven: true,
            lazy: true,
            ..Selection::default()
        },
        false,
        Default::default(),
        false,
        (false, false),
        (false, false, true, true),
    )
    .unwrap();
    let check = r#"
const $ids=['outer'];
$ids.suffix='parent';
const rows=windowEach([1,2],v=>v,(v,key)=>{
  if($ids.suffix!=null||$ids.join('/')!=='outer/'+key)throw Error('wrong row scope');
  $ids.suffix='child';
  if(v===2)throw 'stop';
  return [v];
},[''],'n1',0,false);
for(const [i,expected] of [1,'stop'].entries()){
  let value;
  try{value=windowResolve(null,rows[i])}catch(error){value=error}
  if(value!==expected)throw Error('unexpected result '+value);
  if($ids.suffix!=='parent'||$ids.join('/')!=='outer')throw Error('lost parent');
}
"#;
    crate::tests::run_js(&format!(
        "const r={{addEventListener(){{}}}};{runtime}{check}"
    ));
}

#[test]
fn numeric_windows_index_unread_keys_and_keep_duplicate_ordinals() {
    for qualified in [false, true] {
        let runtime = super::super::runtime(
            false,
            (false, false),
            false,
            Selection {
                element: true,
                proven: true,
                estimated: true,
                lazy: true,
                ..Selection::default()
            },
            false,
            Default::default(),
            false,
            (false, false),
            (false, qualified, false, false),
        )
        .unwrap();
        let check = r#"
const node={},state={keys:new Map(),slots:new Map(),rail:{style:{}},queue(){}};
windowLists.set(node,state);
let changes,reads=0;
state.markKeys=indices=>{changes=indices};
const key=v=>{reads++;return v},row=(item,id,site)=>[{text:id+'/'+site[1]}];
function show(list,label='a'){
  const rows=windowEach(list,key,row,['',label],'n1',2,1);
  windowRows(node,{windowPitch:24,children:rows});
  return rows;
}
const dense=show([-10,-9,-8]);
const id=qualified?'n1[[2,"-9:0"]]':'n1r2:-9:0';
if(dense._same.raw.length||Object.hasOwn(dense,1))throw Error('allocated unread keys');
if(state.keys.get(id)!==1||state.keys.has(id.replace('-9','-9.5')))throw Error('dense lookup');
if(state.keys.findItem(-9)!==1||state.keys.findItem('-9')!==undefined)throw Error('item lookup');
if(windowResolve(null,dense[1]).text!=='-9:0/a')throw Error('dense scope');
show([-10,-9]);
if(changes.join()!=='2')throw Error('missed shrink');
show([-10,-9,2]);
if(changes.join()!=='2'||state.keys.get(id)!==1)throw Error('lost sparse prefix');
const repeated=show([-10,-9,-8,-9]);
if(state.keys.get(repeated[3].key)!==3||repeated[3].key===id)throw Error('late duplicate');
if(reads!==12)throw Error('repeated key evaluation');
const edge=Number.MAX_SAFE_INTEGER;
const large=show([edge-1,edge,edge+1]);
if(state.keys.get(large[2].key)!==2||large._same.index)throw Error('unsafe key');
const zero=show([-1,-0,1]);
if(state.keys.get(zero[1].key)!==1||state.keys.has(zero[1].key.replace('0:0','-0:0')))throw Error('negative zero');
show([]);
if(state.keys.has(id)||state.keys.size)throw Error('empty range');
const list=[4,-9,5000000000], first=show(list);
if(Object.hasOwn(first,1))throw Error('indexed by building unread row');
if(state.keys.get(id)!==1||state.keys.has(id.replace('n1','n2'))||state.keys.has(id.replace('-9','-09')))throw Error('wrong index');
if(first[1].key!==id||windowResolve(null,first[1]).text!=='-9:0/a')throw Error('wrong key');
const fresh=show(list,'b');
if(windowResolve(null,fresh[1]).text!=='-9:0/b')throw Error('stale site');
const moved=show([-9,4]);
if(Object.hasOwn(moved,1)||Object.hasOwn(fresh,0))throw Error('built rows on reorder');
if(state.keys.get(id)!==0||state.keys.has(first[2].key))throw Error('stale position');
const mixed=show([-9,-9,'-9']);
if(state.keys.get(id)!==0||state.keys.get(mixed[1].key)!==1||state.keys.get(mixed[2].key)!==2)throw Error('duplicate');
const alias=show([0,-0]);
if(alias[1].key===alias[0].key||state.keys.get(alias[1].key)!==1)throw Error('zero ordinal');
show([4,-9]);
if(state.keys.get(id)!==1||state.keys.has(mixed[1].key))throw Error('stale duplicate');
"#;
        crate::tests::run_js(&format!(
            "const r={{addEventListener(){{}}}},qualified={qualified};{runtime}{check}"
        ));
    }
}

#[test]
fn indexed_reveals_and_pins_skip_unrequested_rows() {
    let page = crate::expr_tests::build(
        r#"component App:
  action jump:
    scrollIntoView("rows", 70)
  view:
    column:
      button "Jump" press=jump
      list id="rows" virtualized=true height=200 keep-mounted=[70]:
        for i in range(100) key=i:
          column height=40:
            text i.toString()
"#,
    )
    .unwrap();
    let (_, seek) = page.split_once("const seekByKey=").unwrap();
    let (seek, _) = seek.split_once("return seek;})();").unwrap();
    let runtime = super::super::runtime(
        false,
        (false, false),
        false,
        Selection {
            element: true,
            proven: true,
            lazy: true,
            keep: true,
            ..Selection::default()
        },
        false,
        Default::default(),
        false,
        (false, false),
        (false, true, false, false),
    )
    .unwrap();
    let check = r#"
const node={};
function focusById(id,key,visit){visit(node)}
function goal(next,item){
  // Stop when the command hands its goal to layout.
  let found;
  windowLists.set(node,{next,set goal(key){found=key;throw node}});
  try{seekByKey(['rows',item])}catch(e){if(e!==node)throw e}
  return found;
}
const rows=list=>windowEach(list,x=>x,()=>[],[''],'n1',2,1);
const first=rows([-2,-1,0,1,2]);
if(goal(first,2)!==first[4].key||goal(first,'2')!==undefined||goal(first,3)!==undefined)throw Error('wrong reveal');
if(Object.hasOwn(first,1))throw Error('reveal read an intervening row');
const state={next:first,slots:new Map()},next=rows([2,7,0,8,-2]);
windowKeep(state,next,[-2,null,2,-2,6,-0,0,'8']);
if(state.authoredPins.join()!=='0,2,4'||!state.requestPins)throw Error('wrong pins');
if(Object.hasOwn(next,1))throw Error('pin read an intervening row');
const mixed=rows([2,'2',2]);
if(goal(mixed,'2')!==mixed[1].key||goal(mixed,2)!==mixed[0].key)throw Error('wrong ordinal');
windowKeep(state,mixed,['2',2]);
if(state.authoredPins.join()!=='0,1')throw Error('wrong ordinal pins');
"#;
    crate::tests::run_js(&format!(
        "const r={{addEventListener(){{}}}};{runtime}const seekByKey={seek}return seek;}})();{check}"
    ));
}

#[test]
fn page_windows_key_and_discover_only_the_appended_rows() {
    let selection = Selection {
        element: true,
        proven: true,
        lazy: true,
        pages: true,
        indexed: true,
        ..Selection::default()
    };
    let runtime = super::super::runtime(
        true,
        (false, false),
        false,
        selection,
        false,
        Default::default(),
        false,
        (false, false),
        (false, false, false, false),
    )
    .unwrap();
    let check = r#"
const node={windowRowWork:{discovered:0}};
const state={keys:new Map(),slots:new Map(),rail:{style:{}},queue(){}};
windowLists.set(node,state);
let reads=0,keys=0,values=[],chain={},version={};
const key=([item])=>{keys++;return item;};
const row=([item,i],rk,site)=>[{text:[item,i,site[1]].join('/')}];
function draft(extra, label='ok'){
  const items=values.concat(extra),next={};
  const src={chain,version:next,previous:version,length:items.length,at(i){reads++;return items[i]}};
  return {items,next,rows:windowEach(src,key,row,['',label],'n1',2,1)};
}
function commit({items,next,rows},work){
  windowRows(node,{windowPitch:24,children:rows});
  if(reads!==work||keys!==work||node.windowRowWork.discovered!==work)throw Error('retained prefix visited');
  reads=keys=node.windowRowWork.discovered=0;
  values=items;version=next;
  if(state.keys.size!==values.length)throw Error('missing keys');
  return rows;
}
const list=[3,3],build=label=>windowEach(list,key,row,['',label],'n1',2,1);
const old=build('old'),updated=build('new');
if(Object.hasOwn(updated,0))throw Error('built an unread row on a cache hit');
if(keys!==2||updated[1].key!=='n1r2:3:1'||updated._same!==old._same)throw Error('rebuilt keys');
if(windowResolve(null,updated[1]).text!=='3/1/new'||windowResolve(null,old[1]).text!=='3/1/old')throw Error('stale indexed site');
if(updated.at(-1)!==updated[1]||updated[2]||Object.hasOwn(updated,0))throw Error('wrong window bounds');
keys=0;
const first=commit(draft([0,1,2]),3);
const unchanged={chain,version,previous:null,length:first.length,at(){throw Error('same version read')}};
const same=windowEach(unchanged,key,row,['','same'],'n1',2,1);
windowRows(node,{windowPitch:24,children:same});
if(windowResolve(null,same[1]).text!=='1/1/same')throw Error('same version kept the old site');
const rejected=draft([1,7,8]);
reads=keys=0;
const second=commit(draft([1,3],'new'),2);
if(first.length!==3||first[3]||first.at(-1).key!=='n1r2:2:0')throw Error('old window changed');
if(second[3].key!=='n1r2:1:1'||second[4].key!=='n1r2:3:0')throw Error('rejected draft leaked into ordinal counts');
if(windowResolve(null,first[1]).text!=='1/1/ok'||windowResolve(null,second[1]).text!=='1/1/new')throw Error('stale site');
commit(draft([]),0);
for(let i=2;i<10;i++)commit(draft([i+2,i+3]),2);
chain={};values=[];version=null;
const fresh=commit(draft([1]),1);
if(fresh[0].key!=='n1r2:1:0'||state.keys.size!==1)throw Error('refresh retained the old keys');
const table=fresh._page;
if(table.bytes!==24)throw Error('numeric key charge');
commit(draft(['é🛒']),1);
if(table.bytes!==54)throw Error('UTF-8 key charge');
draft(['discard']);
reads=keys=0;
if(table.bytes!==54)throw Error('discarded draft charged');
table.bytes=limit-23;
let trap;
try{draft([2]);}catch(error){trap=error.message;}
if(trap!=='ValueTooLarge'||table.bytes!==limit-23||table.entries.length!==2)throw Error('prefix budget');
reads=keys=0;
table.bytes=limit-24;
commit(draft([2]),1);
if(table.bytes!==limit)throw Error('exact key budget');
"#;
    for (seed, code) in [
        ("", runtime.clone()),
        (
            "rescan",
            runtime.replace("rows._publish?.(before)??0", "(rows._publish(before),0)"),
        ),
        ("pairs", runtime.replace("windowKeyCache.get(src)", "null")),
        ("eager", runtime.replace("if(!hit&&!index)for", "for")),
        ("ordinals", runtime.replace("counts.get(id)??0", "0")),
        ("length", runtime.replace("i<0||i>=length", "i<0")),
        (
            "budget",
            runtime.replace("let bytes=table.bytes", "let bytes=0"),
        ),
    ] {
        let output = std::process::Command::new("bun")
            .args([
                "-e",
                &format!(
                    "const r={{addEventListener(){{}}}},limit={};{}{code}{check}",
                    exact_plan::strings::MAX_STRING,
                    crate::resource::sources::page_helpers(false)
                ),
            ])
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            seed.is_empty(),
            "{seed}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn stateless_rows_with_buttons_recycle_but_a_checkbox_only_allows_lazy_rendering() {
    let routed = r##"
routes nav:
  tab feed "/"
  tab other "/other"
  notfound

type Item = { id: string, title: string }

source fetchItems() -> Item[100]:
  url "http://127.0.0.1:8787/items"

component App:
  resource items = fetchItems() as shape Item[100] else empty()
  state liked = "|"
  action toggle(id: string):
    liked = liked == "|" ? `|${id}|` : "|"
  view:
    column width="100%" height="100%":
      list virtualized=true flex=1 min-height=0 width="100%" estimated-item-height=120 listStyle="none" testId="list":
        for item in items key=item.id:
          Row(item=item, active=liked.includes(item.id), onToggle=toggle)

component Row:
  props:
    item: Item
    active: bool
    onToggle: action
  view:
    column width="100%" padding=8:
      text item.title
      button appearance="none" press=onToggle(item.id):
        text (active ? "On" : "Off")
"##;
    let window = |source: &str| {
        let compiled = contract::compile(source).unwrap();
        let plan = Plan::new(&compiled);
        (0..plan.nodes.len())
            .find_map(|i| crate::list_window::pitch(&plan, exact_plan::NodesId(i as u32)))
            .expect("window admitted")
    };
    let targets = routed.replace("text item.title", "text item.title id=item.id");
    let native = routed.replace(" appearance=\"none\"", "");
    for (source, fragments) in [
        (routed, false),
        (native.as_str(), false),
        (targets.as_str(), true),
    ] {
        let w = window(source);
        assert_eq!(w.fragments, fragments);
        assert!(w.lazy, "stateless rows must be lazy");
        assert!(
            w.recycle,
            "rows of boxes, text and buttons must admit slot recycling"
        );
        assert!(w.item_only_key, "item.id key must be item-only");
    }

    let separate_timer = r#"component App:
  view:
    column:
      Clock() key=1
      list virtualized=true height=144 estimated-item-height=48 listStyle="none":
        for i in range(200) key=i:
          column:
            text i.toString()
            Label()
            Label()
component Label:
  view:
    text "item"
component Clock:
  state n = 0
  task refresh mount:
    every(1000, tick)
  action tick:
    n = n + 1
  view:
    text n.toString()
"#;
    let other = window(separate_timer);
    assert!(other.lazy);
    assert!(other.recycle);

    let html = crate::expr_tests::build(routed).unwrap();
    for helper in ["windowEach(", "windowTakePool("] {
        assert!(html.contains(helper), "missing {helper}");
    }

    let indexed = routed
        .replace("for item in", "for item, i in")
        .replace("key=item.id", "key=i");
    let html = crate::expr_tests::build(&indexed).unwrap();
    assert!(html.contains("windowEach(resources[0].value,"));

    // Seeded check: adding a native checkbox control disables slot recycling while keeping lazy evaluation.
    let with_control = routed.replace(
        "text item.title",
        "input type=\"checkbox\" checked=active aria-label=\"Check\"\n      text item.title",
    );
    let w2 = window(&with_control);
    assert!(w2.lazy, "checkbox row still admits lazy evaluation");
    assert!(!w2.recycle, "checkbox row must refuse slot recycling");
}

#[test]
fn parts_of_a_view_agree_on_the_margins_of_its_lists() {
    use crate::events::reach::EdgeMargin;
    let selection = |margin: &str, end: bool| crate::list_window::Selection {
        reach: true,
        end,
        margin: Some(match EdgeMargin::parse(margin) {
            uniform if end => uniform.unwrap(),
            uniform => EdgeMargin::start_only(uniform),
        }),
        ..Default::default()
    };
    let merged = |mut a: crate::list_window::Selection, b: crate::list_window::Selection| {
        a.merge_from(&b);
        a.margin
    };
    let (near, far) = (selection("20px", true), selection("40px", true));
    assert!(merged(near, near) == near.margin);
    assert!(merged(near, Default::default()) == near.margin);
    assert!(merged(Default::default(), far) == far.margin);
    // Two different margins leave each list to read its own.
    assert!(merged(near, far).is_none());
    assert!(merged(near, selection("20px", false)) == near.margin);
}
