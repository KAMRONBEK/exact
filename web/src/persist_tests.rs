//! Where the page keeps the value of a persisted state.
use crate::regressions_tests::fixture;

/// The key prefix of the persisted states on the page that `source` publishes.
fn prefix(source: &str) -> String {
    let (_temp, request) = fixture(source);
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let (_, rest) = html.split_once("PERSIST_PRE=").unwrap();
    rest.split_once(',').unwrap().0.to_owned()
}

const GAMES: &str = r#"type Cell = {
  letter: string,
  by: option<string>,
}
component App:
  state cells: Cell[2] = [] persist
  state last: option<Cell> = none persist
  action play:
    let cell = Cell(letter="a", by=some("b"))
    cells = cells.concat([cell]).slice(0, 2)
    last = some(cell)
  view:
    column:
      text `${cells.length} ${last?.letter ?? ""}`
      button "Play" press=play
"#;

/// Run `check` beside the persistence helpers of the page that `source` publishes, on a
/// device store that holds `kept`. `settings` goes in its `app.json`. Returns what
/// it prints.
fn on_page(source: &str, settings: &str, kept: &str, check: &str) -> String {
    let (_temp, request) = fixture(source);
    let app = format!(r#"{{"app":{{"id":"dev.exact.test","name":"Test"}}{settings}}}"#);
    std::fs::write(request.app.join("app.json"), app).unwrap();
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let start = html.find("const PERSIST_").unwrap();
    let helpers = &html[start..start + html[start..].find("let s0=").unwrap()];
    let script = format!(
        "const store=new Map({kept});globalThis.addEventListener=()=>{{}};\
         globalThis.localStorage={{getItem:k=>store.get(k)??null,setItem:(k,v)=>store.set(k,v)}};\
         let slots=[];const read=()=>slots;{helpers}\n{check}"
    );
    let run = std::process::Command::new("bun")
        .args(["-e", &script])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{error}");
    String::from_utf8(run.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_page_reads_kept_records_only_under_the_same_fields() {
    let kept = on_page(
        GAMES,
        "",
        "[]",
        "persistHydrate(0,[]);persistHydrate(1,null);\
         slots=[[['a','b'],['c',null]],['a','b']];persistSave();\
         console.log(JSON.stringify([...store]))",
    );
    let read = "console.log(JSON.stringify([persistHydrate(0,[]),persistHydrate(1,null)]))";
    assert_eq!(
        on_page(GAMES, "", &kept, read),
        r#"[[["a","b"],["c",null]],["a","b"]]"#
    );
    let renamed = GAMES.replace("letter", "mark");
    let shorter = GAMES.replace("Cell[2] = []", "Cell[1] = []");
    assert_eq!(on_page(&renamed, "", &kept, read), "[[],null]");
    assert_eq!(on_page(&shorter, "", &kept, read), r#"[[],["a","b"]]"#);
}

#[test]
fn a_shared_setting_keeps_its_records_fields_through_an_import_and_a_binding() {
    let key = "exact:persist:v1:dev.exact.test:last";
    let kept = format!(r#"[["{key}","[\"?{{letter:s,by:?s,}}\",[\"a\",null]]"]]"#);
    let settings = format!(
        r#","web_settings":{{"version":1,"slots":{{"last":{{"from":[{{"key":"{key}"}}]}}}}}}"#
    );
    let bound = GAMES.replace(
        "      button \"Play\" press=play\n",
        "      button \"Play\" press=play\n      Edit(bind=last)\ncomponent Edit(shown: option<Cell>, setShown: action(option<Cell>)):\n  bind shown = setShown\n  view:\n    button \"Clear\" press=setShown(none)\n",
    );
    // The page imports the record, then keeps an edit under the shared key. The next
    // page reads that edit.
    let edit = "const first=persistHydrate(1,null);slots=[[],['z','b']];persistSave();\
                console.log(JSON.stringify([first,persistHydrate(1,null),store.get(PERSIST_SLOTS[1][1])]))";
    assert_eq!(
        on_page(&bound, &settings, &kept, edit),
        r#"[["a",null],["z","b"],"[\"?{letter:s,by:?s,}\",[\"z\",\"b\"]]"]"#
    );
    let renamed = bound.replace("letter", "mark");
    let read = "console.log(JSON.stringify(persistHydrate(1,null)))";
    assert_eq!(on_page(&renamed, &settings, &kept, read), "null");
}

#[test]
fn a_publication_reads_what_the_one_before_it_kept() {
    let before = r#"component App:
  state token = "" persist
  action sign:
    token = "t"
  view:
    button "Sign in" press=sign
"#;
    let after = before.replace("Sign in", "Continue");
    for source in [before, &after] {
        assert_eq!(prefix(source), r#""exact:persist:v1:dev.exact.test:""#);
    }
}
