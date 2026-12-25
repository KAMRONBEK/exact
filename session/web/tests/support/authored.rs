//! `exact test web` over a stand-in for the browser helper: no browser starts.
use super::*;
use serde_json::{json, Value};

/// Records each launch, opens any URL, shows "new" and exits without an answer on a press.
const HELPER: &str = r#"
import {appendFileSync} from 'node:fs';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
const at={applied:1,presented:1};
const emit=value=>process.stdout.write(JSON.stringify(value)+'\n');
const server=Bun.serve({port:0,hostname:'127.0.0.1',fetch:()=>new Response()});
emit({port:server.port,authored:true});
for await(const line of createInterface({input:process.stdin})){
  const record=JSON.parse(line);
  if(record.launch){
    const {launch}=record,refused=launch.locale==='xx';
    appendFileSync(join(process.argv[2],'../../launches'),JSON.stringify(launch)+'\n');
    emit(refused?{error:'Error: the browser refused locale "xx"',setting:'Locale'}:{configured:true});
  }
  else if(record==='close'){server.stop(true);emit({at,result:{Ok:'closed'}});break;}
  else if(record.press)process.exit(1);
  else if(record.open)emit({at,result:{Ok:{opened:{Ok:record.open}}}});
  else emit({at,result:{Ok:{texts:['new']}}});
}
"#;

const APP: &str = r#"component App:
  state draft = "new" persist
  state panel = "open" persist
  view:
    column:
      text draft testId="draft"
      text panel testId="panel"
"#;

struct Ran {
    rows: Vec<Value>,
    launches: Vec<Value>,
    publications: usize,
}

fn run(app: &str, manifest: Value, suite: &str) -> Ran {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("app");
    std::fs::create_dir(&root).unwrap();
    let helper = scratch.path().join("helper.mjs");
    for (path, text) in [
        (helper.clone(), HELPER),
        (root.join("app.contract"), app),
        (root.join("app.json"), &manifest.to_string()),
        (root.join("app.test.contract"), suite),
    ] {
        std::fs::write(path, text).unwrap();
    }
    let publications = std::cell::Cell::new(0);
    let publish = |app: &Path, _: &Path| {
        let work = scratch.path().join("work");
        std::fs::create_dir(&work).map_err(|e| format!("a second publication: {e}"))?;
        publications.set(publications.get() + 1);
        let cancel = Some(Arc::default());
        let web = Web::start_with(app, &work, "web", &helper, cancel)?;
        Ok(Box::new(web) as Box<dyn exact_session::cli::web_test::Browser>)
    };
    let request = exact_op::Request {
        verb: "test",
        host: Some("web"),
        target: None,
        flags: Default::default(),
        args: Default::default(),
        argv: Vec::new(),
        cwd: root,
    };
    let out = exact_session::cli::web_test(&request, &publish);
    let read = std::fs::read_to_string(scratch.path().join("launches")).unwrap_or_default();
    Ran {
        rows: out.result["tests"].as_array().expect("test rows").clone(),
        launches: read
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        publications: publications.get(),
    }
}

fn manifest() -> Value {
    json!({"name":"Test","app":{"id":"example.test","name":"Test"},
        "web_settings":{"version":1,"slots":{"panel":{"scope":"window"}}}})
}

fn unknown(row: &Value) -> &str {
    row["unknown"].as_str().unwrap_or_else(|| panic!("{row}"))
}

#[test]
fn a_file_publishes_once_and_a_lost_browser_costs_one_case() {
    let ran = run(
        APP,
        manifest(),
        r#"test "first":
  expect text "draft" == "new"
test "lost":
  tap "draft"
test "third":
  expect text "draft" == "new"
test "language":
  size 300x300
  locale "xx"
test "last":
  expect text "draft" == "old"
"#,
    );
    assert_eq!(ran.publications, 1);
    assert_eq!(ran.launches.len(), 5);
    let [first, lost, third, language, last] = &ran.rows[..] else {
        panic!("{:?}", ran.rows)
    };
    for row in [first, third] {
        assert!(
            row["unknown"].is_null() && row["failures"] == json!([]),
            "{row}"
        );
        assert!(row["checkpoint"].is_string(), "{row}");
    }
    assert!(
        unknown(lost).contains("app.test.contract:4:3: Browser press draft"),
        "{lost}"
    );
    let refusal = unknown(language);
    assert!(
        refusal.contains(":9:3: ") && refusal.ends_with(r#"refused locale "xx""#),
        "{refusal}"
    );
    assert_eq!(last["failures"].as_array().unwrap().len(), 1, "{last}");
}

#[test]
fn each_case_hands_its_own_launch_settings_to_the_browser() {
    // The JSON text has two quotes around the value.
    let (panel, draft) = ("p".repeat(16_382), "d".repeat(65_534));
    let suite = format!(
        r#"test "all":
  size 390x844
  prefer prefers-color-scheme dark
  prefer prefers-reduced-motion reduce
  epoch "2026-03-08T06:59:59Z"
  time-zone "America/New_York"
  locale "fr-FR"
  stored draft "saved"
  stored panel "closed"
  before data
test "none":
  expect text "draft" == "new"
test "limits":
  stored draft "{draft}"
  stored panel "{panel}"
test "long setting":
  stored panel "{panel}p"
test "long state":
  stored draft "{draft}d"
"#
    );
    let ran = run(APP, manifest(), &suite);
    let draft_key = "exact:persist:v1:example.test:draft";
    let panel_key = "exact:settings:example.test:1:panel";
    assert_eq!(ran.launches.len(), 3, "{:?}", ran.rows);
    assert_eq!(
        ran.launches[0],
        json!({
            "size": {"width":390,"height":844},
            "media": [
                {"name":"prefers-color-scheme","value":"dark"},
                {"name":"prefers-reduced-motion","value":"reduce"},
            ],
            "epoch": 1_772_953_199_000_i64, "zone": "America/New_York", "locale": "fr-FR",
            "stored": [[draft_key, false, "\"saved\""], [panel_key, true, "\"closed\""]],
            "hold": true,
        })
    );
    assert_eq!(ran.launches[1], json!({"media":[],"stored":[]}));
    assert_eq!(
        ran.launches[2]["stored"][0][2].as_str().unwrap().len(),
        65_536
    );
    assert_eq!(
        ran.launches[2]["stored"][1][2].as_str().unwrap().len(),
        16_384
    );
    for (row, limit) in [(3, "16,384 bytes"), (4, "65,536 UTF-16 code units")] {
        let why = ran.rows[row]["failures"][0].as_str().unwrap();
        assert!(why.contains(limit), "{why}");
    }
}

#[test]
fn a_stored_line_on_an_account_setting_is_refused_before_the_browser_starts() {
    let app = r#"type Account = { state: string }
component App:
  resource account = exactAccount() as shape Account
  state draft = "new" persist
  view:
    column:
      text draft testId="draft"
      text account.state
"#;
    let mut manifest = manifest();
    manifest.as_object_mut().unwrap().remove("web_settings");
    let auth: Value =
        serde_json::from_str(include_str!("../../../../web/tests/auth-cookie/app.json")).unwrap();
    manifest["auth"] = auth["auth"].clone();
    let suite =
        "test \"stored\":\n  stored draft \"saved\"\n  expect text \"draft\" == \"saved\"\n";
    let ran = run(app, manifest, suite);
    let why = unknown(&ran.rows[0]);
    assert!(
        why.contains(":2:3: `stored draft`") && why.contains("signed-in account"),
        "{why}"
    );
    assert_eq!(ran.launches, [] as [Value; 0]);
}

/// The real helper serves a test publication without a browser until its first launch.
#[test]
fn a_missing_text_file_answers_404() {
    use std::io::Read;
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.contract",
        "component App:\n  view:\n    text t(\"hi\")\n",
    );
    write(
        "app.json",
        r#"{"name":"Test","app":{"id":"example.test","name":"Test"}}"#,
    );
    std::fs::create_dir(app.path().join("strings")).unwrap();
    write("strings/en.json", r#"{"hi":"Hello"}"#);
    write("strings/fr.json", r#"{"hi":"Bonjour"}"#);
    let scratch = tempfile::tempdir().unwrap();
    let helper = installed_helper().unwrap();
    let cancel = Some(Arc::default());
    let mut web = Web::start_with(app.path(), scratch.path(), "web", &helper, cancel).unwrap();
    let resources: Value =
        serde_json::from_slice(&std::fs::read(web.dir.join("resources.json")).unwrap()).unwrap();
    assert!(resources["browser"].is_null(), "{resources}");
    let status = |tag: &str| {
        let port = resources["port"].as_u64().unwrap() as u16;
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /exact-texts/{tag}.json HTTP/1.0\r\n\r\n").unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply.split(' ').nth(1).unwrap().to_owned()
    };
    assert_eq!([status("fr"), status("de")], ["200", "404"]);
    let closed = web.send(Record::Close).result;
    assert!(matches!(closed, Ok(Answered::Closed)), "{closed:?}");
}
