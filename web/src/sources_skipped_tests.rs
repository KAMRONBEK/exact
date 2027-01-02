use super::super::{
    app_fields, decode_answer, decode_app, decode_reply, helpers, keyed_row, scalar_row,
};
use super::Marks;
use crate::plan::Plan;

/// `pageList` as a page of `plan` has it.
fn page_list(plan: &Plan) -> String {
    let mut pages = include_str!("sources-pages.js").to_owned();
    super::page_lists(plan, &mut pages).unwrap();
    let list = &pages[pages.find("function pageList(").unwrap()..];
    list[..list.find("/*page-app{*/").unwrap()].into()
}

/// LLP 1016.005 D6, for an answer of HTTP, of app.ts and of a page of rows.
#[test]
fn a_marked_list_leaves_out_the_items_that_do_not_match() {
    let table = include_str!("../../plan/tests/skipped_lists.json");
    let json: serde_json::Value = serde_json::from_str(table).unwrap();
    let compiled = contract::compile(json["contract"].as_str().unwrap()).unwrap();
    let plan = Plan::new(&compiled);
    let mut decoders = String::new();
    for row in &plan.resources {
        let name = plan.str(row.source);
        let marks = Marks::of(&plan, name);
        let first = decode_answer(&plan, row, "v", Some(name)).unwrap();
        let http = scalar_row(&plan, row, false).unwrap();
        let keyed = keyed_row(&plan, row).unwrap();
        let app = crate::app_data::esm::resource_row(&plan, row).unwrap();
        let object = decode_app(&plan, row.ty, name, Some("1"), marks).unwrap();
        let page = decode_reply(&plan, row.ty, "v", Some(name), true, None, marks, false).unwrap();
        decoders.push_str(&format!(
            "{name}:[v=>{first},{http}.decode,{keyed}.decode,{app}.decode,v=>{object},
            (v,charge=()=>{{}},text=v=>v)=>{page}],"
        ));
    }
    let maximum =
        crate::list_maximum::runtime(&plan, false, crate::list_maximum::Carrier::Transaction);
    let page_list = page_list(&plan);
    crate::tests::run_js(&format!(
        r#"{}{}{maximum}{page_list}
        const table={table},decoders={{{decoders}}};
        const said=[];console.warn=line=>said.push(line);
        for(const c of table.cases)for(const [i,decode] of decoders[c.source].entries()){{
          const read=text=>{{try{{return JSON.stringify(decode(JSON.parse(text)))}}catch{{return null}}}};
          const at=c.name+' '+i,answer=read(c.answer);
          await null;
          const lines=said.splice(0),kept=c.kept&&read(c.kept);
          await null;
          if(answer!==kept)throw Error(at+': '+answer+' not '+kept);
          if(kept===null)continue;
          if(lines.length!==c.warnings.length)throw Error(at+': '+lines);
          c.warnings.forEach((w,n)=>{{
            const line=lines[n],start=w.list+' left out '+w.left_out+' of '+w.of+' items. The first was item '+w.first+': ';
            if(!line.startsWith(start))throw Error(at+': '+line);
            if(line.endsWith(' The declared type is probably wrong.')!==w.every)throw Error(at+': '+line);
            if(line.includes('hunter2'))throw Error(at+': '+line);
          }});
        }}"#,
        helpers(&plan),
        app_fields(&plan),
    ));
}

/// An exception is the app's own failure, wherever it is thrown (LLP 1016.005 D2).
#[test]
fn an_exception_inside_an_item_fails_the_answer() {
    let table = include_str!("../../plan/tests/skipped_lists.json");
    let json: serde_json::Value = serde_json::from_str(table).unwrap();
    let compiled = contract::compile(json["contract"].as_str().unwrap()).unwrap();
    let plan = Plan::new(&compiled);
    let row = (plan.resources.iter())
        .find(|row| plan.str(row.source) == "posts")
        .unwrap();
    let marks = Marks::of(&plan, "posts");
    let decode = decode_app(&plan, row.ty, "posts", Some("1"), marks).unwrap();
    let page = decode_reply(
        &plan,
        row.ty,
        "v",
        Some("posts"),
        true,
        Some("1"),
        marks,
        false,
    )
    .unwrap();
    let maximum =
        crate::list_maximum::runtime(&plan, false, crate::list_maximum::Carrier::Transaction);
    let page_list = page_list(&plan);
    crate::tests::run_js(&format!(
        r#"{}{}{maximum}{page_list}
        const decoders=[v=>{decode},(v,charge=()=>{{}},text=v=>v)=>{page}],said=[];
        console.warn=line=>said.push(line);
        const post=(rest)=>({{id:'a',kind:'text',score:1,embed:null,tags:[],labels:[],...rest}});
        const throws=(object,name,error)=>Object.defineProperty(object,name,{{enumerable:true,get(){{throw error}}}});
        const secret=Error('hunter2');
        for(const [i,decode] of decoders.entries())for(const [n,answer] of [
          [throws(post(),'id',secret)],
          [post(),post({{embed:throws({{}},'uri',secret)}})],
          [throws(post(),'id','hunter2')],
          throws([post()],1,secret),
          [post({{tags:throws(['a'],1,secret)}})],
          [post({{labels:throws(['a'],1,secret)}})],
          [{{id:1}},post({{tags:throws([1],1,secret)}})],
        ].entries()){{
          const at=i+' '+n;
          let kept;
          try{{kept=decode(answer)}}catch{{}}
          if(kept)throw Error(at+': read '+JSON.stringify(kept));
          await null;
          if(said.length)throw Error(at+': '+said);
          // The next answer starts anew.
          if(decode([{{id:1}},post()]).length!==1)throw Error(at+': the next answer');
          await null;
          if(said.splice(0).length!==1)throw Error(at+': the next warning');
        }}"#,
        helpers(&plan),
        app_fields(&plan),
    ));
}

/// One chunk of a stream can hold several answers, which are read in one turn.
#[test]
fn a_marked_list_warns_for_each_answer() {
    let source = r#"source names() -> string[] skip invalid:
  url "https://a.test/names"
component App:
  resource names = names() as shape string[]
  view:
    text "{names.length}"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let decode = decode_answer(&plan, &plan.resources[0], "v", None).unwrap();
    crate::tests::run_js(&format!(
        r#"{}
        const decode=v=>{decode},said=[];console.warn=line=>said.push(line);
        decode([1]);decode(['a',1]);decode(['a']);
        await null;
        const want=['names left out 1 of 1 items. The first was item 0: expected a string, got a number. The declared type is probably wrong.',
          'names left out 1 of 2 items. The first was item 1: expected a string, got a number.'];
        if(JSON.stringify(said)!==JSON.stringify(want))throw Error(said.join());"#,
        helpers(&plan),
    ));
}

/// One reader serves every send of a mutation, so the answers must be read alike.
#[test]
fn the_sources_of_a_mutation_agree_on_the_mark() {
    let app = |first: &str, second: &str| {
        let source = format!(
            r#"type Post = {{ id: string }}
source one() -> Post[]{first}:
  method POST
  url "https://a.test/one"
source two() -> Post[]{second}:
  method POST
  url "https://a.test/two"
component App:
  mutation saved as shape Post[]
  action a:
    send saved = one()
  action b:
    send saved = two()
  view:
    row:
      button press=a:
        text "a"
      button press=b:
        text "b"
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        Marks::sent(&plan, 0).map(|marks| matches!(marks, Marks::Of(_)))
    };
    let mark = " skip invalid";
    assert_eq!(app("", ""), Ok(false));
    assert_eq!(app(mark, mark), Ok(true));
    for (first, second) in [(mark, ""), ("", mark)] {
        let refused = app(first, second).unwrap_err();
        assert!(refused.contains("mutation `saved`"), "{refused}");
    }
}
