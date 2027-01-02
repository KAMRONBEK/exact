use super::super::{decode_reply, helpers, skipped::Marks};
use crate::plan::Plan;

const APP: &str = r#"
type Author = { id: string, name: string, bio: string?, avatar: string?, followers: number }
type Post = { id: string, author: Author, kind: enum<"text", "image">, tags: string[2], parts: Author[] skip invalid, likes: number }
type Page = { cursor: string?, feed: Post[] }
source home() -> Page:
  url "https://a.test/home"
source likes() -> Page:
  url "https://a.test/likes"
source post() -> Post:
  url "https://a.test/post"
component App:
  resource home = home() as shape Page
  resource likes = likes() as shape Page
  resource post = post() as shape Post
  view:
    text "{home.feed.length} {likes.feed.length} {post.likes}"
"#;

/// The values, the message of a refusal and the warnings are those of a reader written in place.
#[test]
fn a_shared_reader_reads_as_one_written_in_place() {
    let compiled = contract::compile(APP).unwrap();
    let plan = Plan::new(&compiled);
    let helpers = helpers(&plan);
    let mut shared_bytes = helpers.len() - helpers.find("const $read").unwrap();
    let mut inline_bytes = 0;
    let mut decoders = String::new();
    for row in &plan.resources {
        let name = plan.str(row.source);
        let marks = Marks::of(&plan, name);
        let [shared, own] = [true, false].map(|shares| {
            decode_reply(&plan, row.ty, "v", Some(name), false, None, marks, shares).unwrap()
        });
        assert!(shared.contains("$read"), "{name}: {shared}");
        if name == "post" {
            assert!(!shared.contains("const $f"), "{shared}");
        }
        assert!(!own.contains("$read"), "{name}: {own}");
        shared_bytes += shared.len();
        inline_bytes += own.len();
        decoders.push_str(&format!("{name}:[v=>{shared},v=>{own}],"));
    }
    assert!(
        shared_bytes < inline_bytes,
        "{shared_bytes} >= {inline_bytes}"
    );
    let maximum =
        crate::list_maximum::runtime(&plan, false, crate::list_maximum::Carrier::Transaction);
    crate::tests::run_js(&format!(
        r#"{helpers}{maximum}
        const decoders={{{decoders}}},said=[];console.warn=line=>said.push(line);
        const ann={{id:'u',name:'Ann',bio:null,avatar:'a',followers:3}};
        const good={{id:'p',author:ann,kind:'text',tags:['a','b'],parts:[ann],likes:1}};
        const posts=[good,
          {{...good,parts:[ann,{{...ann,name:4}},ann]}},
          {{...good,tags:['a','b','c']}},
          {{...good,author:{{...ann,followers:'3'}}}},
          {{...good,kind:'video'}},
          {{...good,likes:undefined}},
          null];
        let refused=new Set(),warned=0;
        for(const [name,pair] of Object.entries(decoders))for(const post of posts){{
          const answer=JSON.stringify(name==='post'?post:{{cursor:null,feed:[good,post]}});
          const results=[];
          for(const decode of pair){{
            let read;try{{read=JSON.stringify(decode(JSON.parse(answer)))}}catch(e){{read='refused '+e.message;refused.add(e.message)}}
            await null;
            results.push([read,said.splice(0)]);
          }}
          const [shared,own]=results;
          if(JSON.stringify(shared)!==JSON.stringify(own))throw Error(name+': '+shared+' not '+own);
          const lines=shared[1];
          if(post===posts[1]){{
            const total=name==='post'?3:4;
            if(lines.length!==1||!lines[0].startsWith('Post.parts left out 1 of '+total+' items. The first was item 1: '))throw Error(name+': '+lines);
            warned++;
          }}else if(lines.length)throw Error(name+': '+lines);
        }}
        if(warned!==3)throw Error('no item was left out');
        if(![...refused].some(m=>m.includes('likes.feed[].tags')))throw Error('paths: '+[...refused]);
        "#
    ));
}

#[test]
fn paginated_answers_keep_only_their_budgeted_readers() {
    let source = r#"type Page = { token: string?, title: string, count: number }
component App:
  resource feed = read(cursor)
    pages cursor: string
    next p => p.token
    limit 2
    as shape Page
  resource other = load(cursor)
    pages cursor: string
    next p => p.token
    limit 2
    as shape Page
  view:
    text "{feed.length} {other.length}"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    assert!(!helpers(&plan).contains("const $read"));
}

#[test]
fn sibling_lists_share_readers_without_visiting_every_path() {
    let mut source = String::from("type T0 = { enabled: bool, name: string, id: number }\n");
    for level in 1..=31 {
        let below = level - 1;
        source += &format!("type T{level} = {{ first: T{below}[], last: T{below}[] }}\n");
    }
    source += "component App:\n  resource tree = load() as shape T31\n  view:\n    text tree.first.length.toString()\n";
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        done.send(helpers(&plan))
    });
    let script = result
        .recv_timeout(std::time::Duration::from_secs(30))
        .unwrap();
    assert_eq!(script.matches("const $read").count(), 31);
}

#[test]
fn mutations_share_only_readers_that_match_their_warning_policy() {
    for sends in [2, 1, 0] {
        let second = if sends == 2 {
            "send second = save()"
        } else {
            ""
        };
        let first = if sends > 0 {
            "send first = save()"
        } else {
            "count = count + 1"
        };
        let source = format!(
            r#"type Batch = {{ items: string[2] skip invalid, name: string, active: bool }}
source save() -> Batch:
  url "https://a.test/save"
  method "POST"
component App:
  state count = 0
  mutation first as shape Batch
  mutation second as shape Batch
  action submit:
    {first}
    {second}
  view:
    button "Save" press=submit
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let script = helpers(&plan);
        for (i, row) in plan.mutations.iter().enumerate() {
            let marks = Marks::sent(&plan, i).unwrap();
            let decode =
                super::super::decode_app(&plan, row.ty, plan.str(row.name), None, marks).unwrap();

            assert_eq!(decode.contains("$told"), i < sends);
            assert_eq!(decode.contains("$read"), sends == 2);
        }
        assert_eq!(script.contains("const $read"), sends == 2);
    }
}

#[test]
fn small_bounded_records_save_bytes_including_their_calls() {
    for n in [1, 10, 20, 30] {
        let source = format!(
            r#"type Row = {{ {}: bool[2] }}
component App:
  resource first = load() as shape Row
  resource second = load() as shape Row
  view:
    text "Rows"
"#,
            "x".repeat(n)
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let script = helpers(&plan);
        let Some((_, reader)) = script.split_once("const $read") else {
            assert!(!plan.facts.list_maximum.get());
            continue;
        };
        let [shared, inline] = [true, false].map(|shares| {
            plan.resources
                .iter()
                .map(|r| {
                    decode_reply(
                        &plan,
                        r.ty,
                        "v",
                        Some(plan.str(r.name)),
                        false,
                        None,
                        Marks::Strict,
                        shares,
                    )
                    .unwrap()
                    .len()
                })
                .sum::<usize>()
        });
        let size = shared + reader.len() + "const $read".len();
        assert!(size < inline, "{n}: {size} >= {inline} {reader}");
    }
}

#[test]
fn shared_records_obey_the_remaining_depth_and_the_callers_warning_policy() {
    let compiled = contract::compile(APP).unwrap();
    let plan = Plan::new(&compiled);
    helpers(&plan);
    let ty = plan.resources[2].ty;
    let read = |marks, depth| {
        let mut reply = super::Reply {
            strict: true,
            marks,
            shares: true,
            ..Default::default()
        };
        super::super::at(&plan, ty, "v", Some("post"), depth, false, None, &mut reply)
    };
    let strict = read(false, 0).unwrap();
    assert!(
        !strict.contains("$skip") && !strict.starts_with("$read"),
        "{strict}"
    );
    let height = plan.facts.shared_readers.borrow()[&ty.0].height;
    assert!(read(true, 64 - height).unwrap().starts_with("$read"));
    assert_eq!(
        read(true, 65 - height).unwrap_err(),
        "a shape nests deeper than 64"
    );
}
