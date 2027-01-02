use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const EXACT: &str = env!("CARGO_BIN_EXE_exact");
const TIMEOUT: Duration = Duration::from_secs(20);

struct Editor(Child, Receiver<Value>, std::thread::JoinHandle<()>);

impl Editor {
    fn start(options: Value, encodings: Value) -> Self {
        let mut child = Command::new(EXACT)
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = BufReader::new(child.stdout.take().unwrap());
        let (send, receive) = channel();
        let reader = std::thread::spawn(move || {
            let mut line = String::new();
            while input.read_line(&mut line).unwrap() != 0 {
                let size = line
                    .strip_prefix("Content-Length: ")
                    .unwrap()
                    .trim()
                    .parse()
                    .unwrap();
                let mut bytes = vec![0; size];
                line.clear();
                input.read_line(&mut line).unwrap();
                assert_eq!(line, "\r\n");
                line.clear();
                input.read_exact(&mut bytes).unwrap();
                send.send(serde_json::from_slice(&bytes).unwrap()).unwrap();
            }
        });
        let mut editor = Self(child, receive, reader);
        let caps = editor.request("initialize", json!({
            "initializationOptions":options, "capabilities":{"general":{"positionEncodings":encodings}}
        }));
        assert_eq!(caps["capabilities"]["textDocumentSync"], 1);
        assert!(caps["capabilities"]["completionProvider"].is_object());
        assert_eq!(caps["capabilities"]["hoverProvider"], true);
        assert!(caps["capabilities"]["signatureHelpProvider"].is_object());
        editor
    }

    fn frame(mut msg: Value) -> String {
        msg["jsonrpc"] = json!("2.0");
        let body = msg.to_string();
        format!("Content-Length: {}\r\n\r\n{body}", body.len())
    }

    fn send(&mut self, msg: Value) {
        self.0
            .stdin
            .as_mut()
            .unwrap()
            .write_all(Self::frame(msg).as_bytes())
            .unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.send(json!({"method":method,"params":params,"id":"query"}));
        self.response()
    }

    fn response(&self) -> Value {
        let mut reply = self.1.recv_timeout(TIMEOUT).unwrap();
        while reply.get("method").is_some() {
            reply = self.1.recv_timeout(TIMEOUT).unwrap();
        }
        assert_eq!(reply["id"], "query", "{reply}");
        assert!(reply.get("result").is_some(), "{reply}");
        reply["result"].take()
    }

    fn edit(&mut self, uri: &str, version: i32, text: &str) {
        let mut doc = json!({"uri":uri,"version":version});
        let method = match version {
            0 => "didClose",
            1 => {
                doc["text"] = json!(text);
                "didOpen"
            }
            _ => "didChange",
        };
        self.send(json!({"method":format!("textDocument/{method}"),
            "params":{"textDocument":doc,"contentChanges":[{"text":text}]}}));
    }

    /// Send `marked` without its `|` and ask for completion there.
    fn complete(&mut self, uri: &str, version: i32, utf8: bool, marked: &str) -> Value {
        self.at("completion", uri, version, utf8, marked)
    }

    fn at(&mut self, method: &str, uri: &str, version: i32, utf8: bool, marked: &str) -> Value {
        let (before, after) = marked.split_once('|').unwrap();
        self.edit(uri, version, &format!("{before}{after}"));
        let row = before.rsplit('\n').next().unwrap();
        self.send(
            json!({"method":format!("textDocument/{method}"),"id":"query","params":{
                "textDocument":{"uri":uri},
                "position":{"line":before.matches('\n').count(),"character":units(row, utf8)}
            }}),
        );
        self.response()
    }

    fn diagnostics(&self, uri: &str) -> Value {
        let msg = self.1.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(msg["method"], "textDocument/publishDiagnostics");
        assert_eq!(msg["params"]["uri"], uri, "{msg}");
        msg["params"].clone()
    }

    /// Exit whatever diagnostics are still on their way.
    fn quit(mut self) {
        self.send(json!({"method":"shutdown","id":"last"}));
        self.send(json!({"method":"exit"}));
        self.2.join().unwrap();
        assert!(self.0.wait().unwrap().success());
    }

    fn finish(mut self) {
        drop(self.0.stdin.take());
        assert_eq!(
            self.1.recv_timeout(TIMEOUT),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
        self.2.join().unwrap();
        assert!(self.0.wait().unwrap().success());
    }
}

fn units(text: &str, utf8: bool) -> usize {
    if utf8 {
        text.len()
    } else {
        text.encode_utf16().count()
    }
}

fn labels(items: &Value) -> Vec<String> {
    let label = |item: &Value| item["label"].as_str().unwrap().to_string();
    items.as_array().unwrap().iter().map(label).collect()
}

#[test]
fn opening_and_closing_an_unsaved_app_moves_the_open_member() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let part = uri(&dir.path().join("more.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&part, 1, "members App:\n  state count = 1\n");
    let alone = editor.diagnostics(&part);
    assert!(alone["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("contract-members-unlisted"));
    editor.edit(
        &app,
        1,
        "component App:\n  members \"./more.contract\"\n  view:\n    text `${count} ${missing}`\n",
    );
    let error = editor.diagnostics(&app);
    assert!(error["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("missing"));
    assert_eq!(editor.diagnostics(&part)["diagnostics"], json!([]));
    editor.edit(&app, 0, "");
    assert_eq!(editor.diagnostics(&app)["diagnostics"], json!([]));
    assert_eq!(editor.diagnostics(&part), alone);
    editor.finish();
}

#[test]
fn relative_module_diagnostics_use_the_app_directory() {
    let dir = tempfile::tempdir().unwrap();
    let module = dir.path().join("modules/probe");
    std::fs::create_dir_all(module.join("macos")).unwrap();
    std::fs::write(module.join("macos/Probe.swift"), "").unwrap();
    let declaration = module.join("module.contract");
    std::fs::write(&declaration, "module:\n  requires notifications.push\n  view probe-view:\n    prop title: string = \"APNs\"\n").unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        json!({
            "name":"Probe", "app":{"name":"Probe","id":"com.example.probe"},
            "packages":["local/probe"], "grants":["notifications.push"]
        })
        .to_string(),
    )
    .unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({"hosts":["macos"]}), json!([]));
    editor.edit(&app, 1, "use probe-view from \"local/probe\"\ncomponent App:\n  view:\n    probe-view(width=350, height=140)\n");
    assert_eq!(editor.diagnostics(&app)["diagnostics"], json!([]));
    let refusal = editor.diagnostics(&uri(&declaration));
    assert_eq!(
        refusal["diagnostics"][0]["range"]["start"],
        json!({"line":1,"character":2})
    );
    let symbols = editor.request(
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":app}}),
    );
    assert!(symbols
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["name"] == "App"));
    editor.finish();
}

#[test]
fn a_quick_fix_can_be_requested_in_the_same_write_as_the_edit() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&app, 1, "component App:\n  view:\n    text \"hi\"\n");
    editor.diagnostics(&app);
    let change = Editor::frame(json!({"method":"textDocument/didChange","params":{
        "textDocument":{"uri":app,"version":2},
        "contentChanges":[{"text":"component App:\n  view:\n    vstack:\n      text \"hi\"\n"}]
    }}));
    let at = json!({"line":2,"character":5});
    let action = Editor::frame(
        json!({"method":"textDocument/codeAction","id":"query","params":{
            "textDocument":{"uri":app},"range":{"start":at,"end":at},"context":{"diagnostics":[]}
        }}),
    );
    editor
        .0
        .stdin
        .as_mut()
        .unwrap()
        .write_all((change + &action).as_bytes())
        .unwrap();
    let actions = editor.response();
    assert_eq!(
        actions[0]["edit"]["changes"][&app][0]["newText"], "column",
        "{actions}"
    );
    editor.finish();
}

#[test]
fn component_rename_includes_the_import_and_members_header_after_a_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let row = dir.path().join("row.contract");
    let part = dir.path().join("more.contract");
    let root = "use Row from \"./row.contract\"\ncomponent App:\n  view:\n    Row()\n";
    let source = "component Row:\n  members \"./more.contract\"\n  view:\n    text label\n";
    let member = "members Row:\n  state label = \"Hello\"\n";
    std::fs::write(&row, source).unwrap();
    std::fs::write(&part, member).unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&uri(&app), 1, root);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let mut rename = |name: &str| {
        let position = json!({"line":3, "character":5});
        editor.request(
            "textDocument/rename",
            json!({"textDocument":{"uri":uri(&app)}, "position":position,"newName":name}),
        )
    };
    assert_eq!(rename("App"), Value::Null);
    let edits = rename("Item");
    assert_eq!(edits["changes"][uri(&app)].as_array().unwrap().len(), 2);
    let alias = root
        .replace("Row from", "Row as Card from")
        .replace("Row()", "Card()");
    editor.edit(&uri(&app), 2, &alias);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let edits = editor.request(
        "textDocument/rename",
        json!({"textDocument":{"uri":uri(&app)},"position":{"line":0,"character":5},"newName":"Item"}),
    );
    for (file, src) in [(&app, alias.as_str()), (&row, source), (&part, member)] {
        apply_rename(&edits, file, src, "Row", "Item");
    }
    contract::compile_path(&app).unwrap();
    editor.finish();
}

#[test]
fn a_store_is_renamed_in_every_file_and_its_members_complete_in_a_test() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let desk = dir.path().join("desk.contract");
    let root = "use Desk, Field from \"./desk.contract\"\ncomponent App:\n  store desk = Desk(\"Hi\")\n  provide:\n    desk\n  view:\n    Field()\n";
    let source = "store Desk(first: string):\n  state draft = first\n  members \"./more.contract\"\n\ncomponent Field:\n  inject:\n    desk: Desk\n  view:\n    text desk.draft\n";
    let more = dir.path().join("more.contract");
    let members = "members Desk\n  derive long = draft.length > 3\n";
    std::fs::write(&desk, source).unwrap();
    std::fs::write(&more, members).unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&uri(&app), 1, root);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let tests = uri(&dir.path().join("app.test.contract"));
    let items = editor.complete(&tests, 1, false, "test \"draft\":\n  expect state des|");
    assert_eq!(labels(&items), ["desk.draft", "desk.long"]);
    let edits = editor.request(
        "textDocument/rename",
        json!({"textDocument":{"uri":uri(&app)},"position":{"line":2,"character":16},"newName":"Bench"}),
    );
    for (file, src) in [(&app, root), (&desk, source), (&more, members)] {
        apply_rename(&edits, file, src, "Desk", "Bench");
    }
    contract::compile_path(&app).unwrap();
    editor.quit();
}

#[test]
fn a_file_with_only_a_store_shows_its_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    let alone = uri(&dir.path().join("alone.contract"));
    editor.edit(&alone, 1, "store Alone():\n  state count = missing\n");
    let refused = editor.diagnostics(&alone);
    let wrong = json!("[type-unknown-name] unknown name `missing`");
    let all = refused["diagnostics"].as_array().unwrap();
    let wrong = all.iter().find(|d| d["message"] == wrong);
    let wrong = wrong.unwrap_or_else(|| panic!("{refused}"));
    assert_eq!(wrong["range"]["start"], json!({"line":1,"character":16}));
    editor.edit(&alone, 2, "store Alone():\n  state count = 1\n");
    // Any file without a component gets this one when it is opened by itself.
    let left = editor.diagnostics(&alone);
    assert_eq!(left["diagnostics"].as_array().unwrap().len(), 1, "{left}");
    assert_eq!(
        left["diagnostics"][0]["message"],
        "[analyze-no-component] a file needs a component"
    );
    editor.quit();
}

#[test]
fn a_shape_is_renamed_in_the_parameters_of_a_store() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let desk = dir.path().join("desk.contract");
    let root = "use Order, Desk from \"./desk.contract\"\ncomponent App:\n  store desk = Desk(Order(id=\"a\"))\n  view:\n    text desk.draft\n";
    let source = "type Order = { id: string }\n\nstore Desk(first: Order):\n  state draft = first.id\n\nstore Idle(only: Order):\n  state one = only\n  action put(to: Order):\n    one = to\n";
    std::fs::write(&app, root).unwrap();
    std::fs::write(&desk, source).unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&uri(&app), 1, root);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let edits = editor.request(
        "textDocument/rename",
        json!({"textDocument":{"uri":uri(&app)},"position":{"line":0,"character":5},"newName":"Ticket"}),
    );
    for (file, src) in [(&app, root), (&desk, source)] {
        apply_rename(&edits, file, src, "Order", "Ticket");
    }
    contract::compile_path(&app).unwrap();
    editor.quit();
}

#[test]
fn a_store_keeps_apart_its_parameter_and_the_argument_of_its_owner() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let source = "component App:\n  state title = \"Hi\"\n  store desk = Desk(title)\n  store loud = Desk(title + \"!\")\n  view:\n    text desk.draft + loud.draft\n\nstore Desk(first: string):\n  state draft = first\n  derive long = first.length > 3\n  action reset(to: string):\n    requires first != \"\"\n    draft = to == first ? to : first\n";
    let mut editor = Editor::start(json!({}), json!([]));
    std::fs::write(&app, source).unwrap();
    editor.edit(&uri(&app), 1, source);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    for (line, character, old, new) in [
        (1, 9, "title", "label"),
        (2, 20, "title", "label"),
        (7, 12, "first", "start"),
        (8, 17, "first", "start"),
    ] {
        let edits = editor.request(
            "textDocument/rename",
            json!({"textDocument":{"uri":uri(&app)},"position":{"line":line,"character":character},"newName":new}),
        );
        apply_rename(&edits, &app, source, old, new);
        contract::compile_path(&app).unwrap();
    }
    editor.quit();
}

/// A parameter of a store can stand in every expression, and as a bare name only after `refreshes`.
/// Each such place is renamed with it. Any other bare name is refused.
#[test]
fn a_parameter_of_a_store_is_renamed_wherever_it_stands() {
    let app = |members: &str| {
        format!("source load(n: number) -> string:\n  url \"https://a.example/{{n}}\"\nsource save(n: number) -> string:\n  method \"POST\"\n  url \"https://a.example/{{n}}\"\n\ncomponent App:\n  resource other = load(1) as shape string else empty()\n  store desk = Desk(other)\n  view:\n    text other\n\nstore Inner(first: string):\n  mutation kept as shape string refreshes first\n  action go:\n    send kept = save(1)\n\nstore Desk(order: string):\n  state n = 0\n  mutation sent as shape string\n  action go:\n    n = n + 1\n{members}")
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let mut editor = Editor::start(json!({}), json!([]));
    for (version, members) in [
        "  mutation again as shape string refreshes order\n",
        "  mutation again as shape string refreshes order, mine\n  resource mine = load(2) as shape string else empty()\n",
        "  store inner = Inner(order)\n  action run:\n    inner.go()\n",
        "  task t when order != \"\":\n    after(1, go)\n",
        "  task t key=order:\n    change(go)\n",
        "  resource mine = load(order.length) when order != \"\" as shape string else empty()\n",
        "  action run:\n    requires order != \"\"\n    send sent = save(order.length)\n",
    ]
    .iter()
    .enumerate()
    {
        let source = app(members);
        std::fs::write(&path, &source).unwrap();
        editor.edit(&uri(&path), version as i32 + 1, &source);
        assert_eq!(
            editor.diagnostics(&uri(&path))["diagnostics"],
            json!([]),
            "{members}"
        );
        let at = |line: &str| source.lines().position(|l| l.starts_with(line)).unwrap();
        for (line, character, old, new) in [
            (at("store Desk("), 11, "order", "ticket"),
            (at("  resource other"), 11, "other", "latest"),
            (at("store Inner("), 12, "first", "start"),
        ] {
            let edits = editor.request(
                "textDocument/rename",
                json!({"textDocument":{"uri":uri(&path)},"position":{"line":line,"character":character},"newName":new}),
            );
            apply_rename(&edits, &path, &source, old, new);
            contract::compile_path(&path).unwrap_or_else(|e| panic!("{members}{old}: {e}"));
        }
    }
    for line in [
        "  action run:\n    refresh order\n",
        "  action run:\n    retry order\n",
        "  action run:\n    more order\n",
        "  action run:\n    forget order\n",
        "  action run:\n    order = \"a\"\n",
        "  action run:\n    send order = save(1)\n",
        "  mutation again as shape string then order\n",
        "  task t mount:\n    after(1, order)\n",
        "  provide:\n    order\n",
    ] {
        let accepted = contract::compile(&app(line)).is_ok();
        assert!(!accepted, "{line}");
    }
    editor.quit();
}

#[test]
fn a_store_inside_another_store_is_renamed_with_its_parameter() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let source = r#"store Session:
  state beats = 0
  action beat(by: number):
    beats = beats + by
store Clock(step: number):
  inject:
    session: Session
  action tick:
    session.beat(step)
  task run mount:
    every(1000, tick)

store Desk:
  store clock = Clock(2)

component App:
  store session = Session()
  provide:
    session
  view:
    Board()

component Board:
  store desk = Desk()
  view:
    text "Board"
"#;
    let mut editor = Editor::start(json!({}), json!([]));
    std::fs::write(&app, source).unwrap();
    editor.edit(&uri(&app), 1, source);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    for (line, character, old, new) in [
        (6, 13, "Session", "Account"),
        (13, 17, "Clock", "Timer"),
        (8, 18, "step", "pace"),
    ] {
        let edits = editor.request(
            "textDocument/rename",
            json!({"textDocument":{"uri":uri(&app)},"position":{"line":line,"character":character},"newName":new}),
        );
        apply_rename(&edits, &app, source, old, new);
        contract::compile_path(&app).unwrap();
    }
    editor.quit();
}

fn apply_rename(edits: &Value, file: &Path, src: &str, old: &str, new: &str) {
    let changes = edits["changes"][uri(file)]
        .as_array()
        .unwrap_or_else(|| panic!("{} missing from {edits}", file.display()));
    let mut text = src.to_owned();
    let mut spans = Vec::new();
    for change in changes {
        spans.push((
            byte_offset(src, &change["range"]["start"]),
            byte_offset(src, &change["range"]["end"]),
            change["newText"].as_str().unwrap(),
        ));
    }
    spans.sort();
    for (start, end, new) in spans.into_iter().rev() {
        text.replace_range(start..end, new);
    }
    assert_eq!(text, src.replace(old, new));
    std::fs::write(file, text).unwrap();
}

fn byte_offset(src: &str, pos: &Value) -> usize {
    src.split_inclusive('\n')
        .take(pos["line"].as_u64().unwrap() as usize)
        .map(str::len)
        .sum::<usize>()
        + pos["character"].as_u64().unwrap() as usize
}

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().into()
}

#[test]
fn edits_and_close_recheck_the_importer_without_saving() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let row = dir.path().join("a row.contract");
    let root = "use Row from \"./a row.contract\"\ncomponent App:\n  view:\n    Row()\n";
    let good = "component Row:\n  view:\n    text \"ok\"\n";
    let bad = "component App:\n  view:\n    text `é😀 ${missing}`\n";
    std::fs::write(&app, bad).unwrap();
    std::fs::write(&row, good).unwrap();
    let mut editor = Editor::start(json!({}), json!(["utf-16"]));
    editor.edit(&uri(&app), 1, bad);
    let error = editor.diagnostics(&uri(&app));
    assert_eq!(
        error["diagnostics"][0]["range"]["start"],
        json!({"line":2,"character":16}),
        "{error}"
    );
    editor.edit(&uri(&app), 2, root);
    let cleared = editor.diagnostics(&uri(&app));
    assert_eq!(cleared["version"], 2);
    assert_eq!(cleared["diagnostics"], json!([]));
    editor.edit(&uri(&row), 1, &good.replace("Row", "Other"));
    assert_eq!(editor.diagnostics(&uri(&row))["diagnostics"], json!([]));
    let refused = editor.diagnostics(&uri(&app));
    assert!(refused["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("Row"));
    editor.edit(&uri(&row), 0, "");
    assert_eq!(editor.diagnostics(&uri(&row))["diagnostics"], json!([]));
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    editor.finish();
    assert_eq!(std::fs::read_to_string(app).unwrap(), bad);
    assert_eq!(std::fs::read_to_string(row).unwrap(), good);
}

#[test]
fn ten_corpus_files_match_check_json() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contract/corpus")
        .canonicalize()
        .unwrap();
    let mut editor = Editor::start(json!({}), json!(["utf-8"]));
    for name in [
        "accessibility",
        "canvas",
        "empty-list",
        "grouped-touch",
        "list-construction",
        "lists",
        "motion",
        "now-screen",
        "search",
        "tabs",
    ] {
        let file = fixtures.join(format!("{name}.contract"));
        let src = std::fs::read_to_string(&file).unwrap();
        let check = Command::new(EXACT)
            .args(["check", "--json"])
            .arg(&file)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&check.stdout).unwrap();
        editor.edit(&uri(&file), 1, &src);
        let result = editor.diagnostics(&uri(&file));
        let got = result["diagnostics"].as_array().unwrap();
        let want = report["findings"].as_array().unwrap();
        assert!(!want.is_empty(), "{name}");
        assert_eq!(got.len(), want.len(), "{name}");
        for (d, finding) in got.iter().zip(want) {
            assert_eq!(d["code"], finding["id"]);
            assert_eq!(d["message"], finding["message"]);
            assert_eq!(d["data"], finding["range"]);
            for key in ["start", "end"] {
                let pos = &d["range"][key];
                assert_eq!(
                    byte_offset(&src, pos),
                    finding["range"][key].as_u64().unwrap() as usize
                );
            }
        }
    }
    editor.finish();
}

#[test]
fn symbols_survive_a_broken_member_and_rename_edits_compile() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let member = dir.path().join("more.contract");
    let root = "component App:\n  state count = 1\n  members \"./more.contract\"\n  view:\n    text `${count} ${doubled}`\n";
    let part = "members App:\n  derive doubled = count * 2\n";
    std::fs::write(&app, root).unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    let doc = json!({"uri":uri(&member)});
    let query = json!({"textDocument":doc,"position":{"line":1,"character":21},"context":{"includeDeclaration":false}});
    editor.edit(&uri(&member), 1, part);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    assert_eq!(editor.diagnostics(&uri(&member))["diagnostics"], json!([]));
    let defs = editor.request("textDocument/documentSymbol", json!({"textDocument":doc}));
    assert!(defs
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["name"] == "doubled"));
    let def = editor.request("textDocument/definition", query.clone());
    assert_eq!(def["uri"], uri(&app));
    assert_eq!(def["range"]["start"], json!({"line":1,"character":8}));
    let refs = editor.request("textDocument/references", query.clone());
    assert_eq!(refs.as_array().unwrap().len(), 2);
    let mut rename = query.clone();
    rename["newName"] = json!("amount");
    let edits = editor.request("textDocument/rename", rename.clone());
    rename["newName"] = json!("doubled");
    assert_eq!(editor.request("textDocument/rename", rename), Value::Null);
    for (file, src) in [(&app, root), (&member, part)] {
        apply_rename(&edits, file, src, "count", "amount");
    }
    contract::compile_path(&app).unwrap();
    std::fs::write(&app, root).unwrap();
    editor.edit(
        &uri(&member),
        2,
        "members App:\n  derive doubled = count *\n",
    );
    let first = editor.diagnostics(&uri(&app));
    let second = editor.diagnostics(&uri(&member));
    assert!(first["diagnostics"][0].is_object() || second["diagnostics"][0].is_object());
    assert_eq!(editor.request("textDocument/definition", query), def);
    editor.finish();
}

#[test]
fn fixes_formatting_and_host_settings_use_the_open_buffer() {
    let dir = tempfile::tempdir().unwrap();
    let uri = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({"hosts":["ios"]}), json!(["utf-8"]));
    let doc = json!({"uri":uri});
    editor.edit(
        &uri,
        1,
        "component App:\n  view:\n    vstack:\n      text \"hi\"\n",
    );
    let d = editor.diagnostics(&uri)["diagnostics"][0].clone();
    let actions = editor.request(
        "textDocument/codeAction",
        json!({"textDocument":doc,"range":d["range"],"context":{"diagnostics":[d]}}),
    );
    let edit = &actions[0]["edit"]["changes"][&uri][0];
    assert_eq!(edit["range"], d["range"]);
    assert_eq!(edit["newText"], "column");
    let video = "component App:\n  view:\n    video src=\"https://example.com/movie.mp4\" controls=true width=320 height=180 crossorigin=\"anonymous\"\n";
    editor.edit(&uri, 2, video);
    let refusal = editor.diagnostics(&uri);
    assert!(refusal["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["message"].as_str().unwrap().contains("[ios]")
            && d["message"].as_str().unwrap().contains("crossorigin")));
    let unformatted = "component App:\n  view:\n    text     \"Hello\"   \n";
    editor.edit(&uri, 3, unformatted);
    editor.diagnostics(&uri);
    let formatting = editor.request("textDocument/formatting", json!({"textDocument":doc}));
    assert_eq!(
        formatting[0]["newText"],
        "component App:\n  view:\n    text \"Hello\"\n"
    );
    assert_eq!(editor.request("shutdown", Value::Null), Value::Null);
    editor.send(json!({"method":"exit"}));
    editor.finish();
}

#[test]
fn utf8_and_out_of_order_changes_use_the_latest_text() {
    let dir = tempfile::tempdir().unwrap();
    let uri = uri(&dir.path().join("draft.contract"));
    let mut editor = Editor::start(json!({}), json!(["utf-16", "utf-8"]));
    let good = "component App:\n  view:\n    text \"ok\"\n";
    editor.edit(&uri, 1, good);
    assert_eq!(editor.diagnostics(&uri)["diagnostics"], json!([]));
    let bad = "component App:\n  view:\n    text `é😀 ${missing}`\n";
    editor.edit(&uri, 3, bad);
    editor.edit(&uri, 2, good);
    let error = editor.diagnostics(&uri);
    assert_eq!(error["version"], 3);
    assert_eq!(
        error["diagnostics"][0]["range"]["start"],
        json!({"line":2,"character":19})
    );
    let doc = json!({"uri":uri});
    assert_eq!(
        editor.request("textDocument/documentSymbol", json!({"textDocument":doc}))[0]["name"],
        "App"
    );
    editor.finish();
}

#[test]
fn files_the_app_does_not_use_are_checked_on_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let root = "component App:\n  view:\n    text \"ok\" testId=\"greeting\"\n";
    std::fs::write(&app, root).unwrap();
    let test = uri(&dir.path().join("app.test.contract"));
    let row = uri(&dir.path().join("row.contract"));
    let mut editor = Editor::start(json!({}), json!([]));

    let good = "test \"greets\":\n  expect text \"greeting\" == \"ok\"\n";
    editor.edit(&test, 1, good);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    assert_eq!(editor.diagnostics(&test)["diagnostics"], json!([]));
    editor.edit(
        &test,
        2,
        "test \"greets\":\n  expect text \"greeting\" ==\n",
    );
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let found = editor.diagnostics(&test);
    assert_eq!(found["diagnostics"].as_array().unwrap().len(), 1, "{found}");
    editor.edit(&test, 0, "");
    editor.diagnostics(&uri(&app));
    editor.diagnostics(&test);

    let part = "component Row(title: string):\n  view:\n    text `${title} ${missing}`\n";
    editor.edit(&row, 1, part);
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    let found = editor.diagnostics(&row);
    let found = found["diagnostics"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0]["message"].as_str().unwrap().contains("missing"));
    editor.edit(&row, 2, &part.replace(" ${missing}", ""));
    assert_eq!(editor.diagnostics(&uri(&app))["diagnostics"], json!([]));
    assert_eq!(editor.diagnostics(&row)["diagnostics"], json!([]));
    let symbols = editor.request(
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":row}}),
    );
    assert_eq!(symbols[0]["name"], "Row");

    // The app may also use an imported name, so only a file's own names can change here.
    let root = "use Row from \"./row.contract\"\ncomponent App:\n  view:\n    Row(title=\"ok\")\n";
    editor.edit(&uri(&app), 1, root);
    let other = uri(&dir.path().join("other.contract"));
    editor.edit(&other, 1, &root.replace("App", "Other"));
    let mut rename = |line, character| {
        editor.request(
            "textDocument/rename",
            json!({"textDocument":{"uri":other},"newName":"Item",
                "position":{"line":line,"character":character}}),
        )
    };
    assert_eq!(rename(3, 4), Value::Null);
    assert_eq!(rename(1, 10)["changes"].as_object().unwrap().len(), 1);
    editor.quit();
}

#[test]
fn exit_without_shutdown_reports_an_error() {
    let mut editor = Editor::start(json!({}), json!([]));
    editor.send(json!({"method":"exit"}));
    editor.2.join().unwrap();
    assert_eq!(editor.0.wait().unwrap().code(), Some(1));
}

#[test]
fn completions_follow_the_unsaved_view_and_expression_scope() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let row = uri(&dir.path().join("row.contract"));
    editor.edit(&row, 1, "component Row:\n  view:\n    text \"row\"\n");
    editor.diagnostics(&row);
    std::fs::write(
        dir.path().join("app.forma"),
        "forma palette\ntheme\n  tone.brand = #123456\n  size.step = 4px\n",
    )
    .unwrap();
    let mut version = 0;
    let mut complete = |marked: &str| {
        version += 1;
        let items = editor.complete(&app, version, false, marked);
        labels(&items)
    };
    let view = "use Row as Tile from \"./row.contract\"\ncomponent App:\n  view:\n    ";
    let heads = complete(&format!("{view}|\n"));
    assert!(heads.contains(&"button".into()) && heads.contains(&"Tile".into()));
    assert!(!heads.contains(&"Row".into()));
    assert_eq!(complete(&format!("{view}but|")), ["button"]);
    assert_eq!(
        complete(&format!("{view}select:\n      |")),
        ["optgroup", "option"]
    );
    assert_eq!(complete(&format!("{view}video:\n      |")), ["source"]);
    let bare = complete(&format!("{view}button | "));
    assert!(bare.contains(&"press".into()) && !bare.contains(&"href".into()));
    assert_eq!(complete(&format!("{view}input type=\"em|\"")), ["email"]);
    assert_eq!(complete(&format!("{view}button \"🪴\" pr|=act")), ["press"]);
    let attrs = complete(&format!("{view}button \"🪴\" | disabled=true\n"));
    assert!(attrs.contains(&"press".into()));
    for refused in ["href", "disabled", "alt", "onPress", "rows", "src"] {
        assert!(!attrs.contains(&refused.into()), "{refused}");
    }
    assert_eq!(complete(&format!("{view}button disabled=f|")), ["false"]);
    assert!(complete("style Card:\n  padding=8 border-r|").contains(&"border-radius".into()));
    assert!(complete("style Card:\n  display=\"fl|\"").contains(&"flex".into()));
    assert_eq!(complete("style Card:\n  color=\"|\""), ["tone.brand"]);
    let data = "type User = { name: string, age: number }\ncomponent App:\n  state username = \"Sam\"\n  state user = User(name=\"Sam\", age=3)\n  view:\n    text ";
    assert_eq!(complete(&format!("{data}user.|")), ["name", "age"]);
    assert!(complete(&format!("{data}ua|")).is_empty());
    assert!(complete(&format!("{data}`Hi ${{us|}}`")).contains(&"username".into()));
    assert!(complete(&format!("{data}\"user.|\"")).is_empty());
    editor.quit();
}

#[test]
fn completion_edits_replace_the_word_in_either_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    std::fs::write(
        dir.path().join("app.forma"),
        "forma palette\ntheme\n  tone.brand = #123456\n",
    )
    .unwrap();
    let view = "component App:\n  state username = \"Sam\"\n  view:\n    ";
    for utf8 in [true, false] {
        let encodings = if utf8 { json!(["utf-8"]) } else { json!([]) };
        let mut editor = Editor::start(json!({}), encodings);
        for (i, (marked, label, expected)) in [
            ("button \"🪴\" pr|=act", "press", "button \"🪴\" press=act"),
            (
                "button \"🪴\" color=\"tone.b|",
                "tone.brand",
                "button \"🪴\" color=\"tone.brand\"",
            ),
            (
                "button \"🪴\" color=\"to|ne.old\"",
                "tone.brand",
                "button \"🪴\" color=\"tone.brand\"",
            ),
            (
                "button \"🪴\" display=fl|",
                "flex",
                "button \"🪴\" display=\"flex\"",
            ),
            ("text `🪴 ${us|}`", "username", "text `🪴 ${username}`"),
        ]
        .into_iter()
        .enumerate()
        {
            let items = editor.complete(&app, i as i32 + 1, utf8, &format!("{view}{marked}"));
            let list = items.as_array().unwrap();
            let edit = &list.iter().find(|item| item["label"] == label).unwrap()["textEdit"];
            let row = format!("    {}", marked.replace('|', ""));
            let at = |end: &str| {
                assert_eq!(edit["range"][end]["line"], 3);
                let col = edit["range"][end]["character"].as_u64().unwrap() as usize;
                let ends = row.char_indices().map(|(n, _)| n).chain([row.len()]);
                ends.into_iter()
                    .find(|n| units(&row[..*n], utf8) == col)
                    .unwrap()
            };
            let mut edited = row.clone();
            edited.replace_range(at("start")..at("end"), edit["newText"].as_str().unwrap());
            assert_eq!(edited.trim_start(), expected, "utf8 {utf8}");
        }
        editor.quit();
    }
}

#[test]
fn completions_reach_wrapped_nested_broken_and_unused_sources() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    std::fs::write(
        dir.path().join("app.forma"),
        "forma palette\ntheme\n  tone.brand = #123456\n",
    )
    .unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    let mut version = 0;
    let mut complete = |marked: &str| {
        version += 1;
        labels(&editor.complete(&app, version, false, marked))
    };
    let view = "component App:\n  state username = \"Sam\"\n  view:\n    ";
    // Arguments on the lines after the element's name.
    let wrapped = format!("{view}button(\n      press=retry,\n      ");
    assert_eq!(
        complete(&format!("{wrapped}appearance=\"n|\"\n    )")),
        ["none"]
    );
    assert_eq!(complete(&format!("{wrapped}disabled=f|\n    )")), ["false"]);
    assert_eq!(
        complete(&format!("{wrapped}color=\"|\"\n    )")),
        ["tone.brand"]
    );
    assert_eq!(
        complete(&format!("{view}button(\"Save\",\n      disa|\n    )")),
        ["disabled"]
    );
    assert_eq!(
        complete(&format!("{view}text(\n      usern|\n    )")),
        ["username"]
    );
    // Control flow and wrapped arguments keep the element that holds the line.
    for block in [
        "if username == \"Sam\":\n        ",
        "for n in [1] key=n:\n        ",
        "match username:\n        case \"Sam\":\n          ",
        "with style(color=\"red\"):\n        view:\n          ",
    ] {
        assert_eq!(
            complete(&format!("{view}select:\n      {block}|")),
            ["optgroup", "option"],
            "{block}"
        );
    }
    let svg = format!("{view}svg(\n      viewBox=\"0 0 1 1\"\n    ):\n      ");
    assert_eq!(complete(&format!("{svg}pat|")), ["path", "pattern"]);
    // A syntax error in another member or declaration.
    let broken = "component App:\n  state n =\n  view:\n    ";
    assert_eq!(
        complete(&format!("{broken}button \"Save\" disa|")),
        ["disabled"]
    );
    let tile = "\ncomponent Tile:\n  view:\n    text \"tile\"\n";
    assert_eq!(complete(&format!("{broken}Ti|{tile}")), ["Tile"]);

    // A component that the app does not use yet.
    editor.edit(&app, version + 1, &format!("{view}text username\n"));
    let row = uri(&dir.path().join("row.contract"));
    let part = "type User = { name: string, age: number }\ncomponent Row(user: User, title: string):\n  view:\n    text ";
    let names = labels(&editor.complete(&row, 1, false, &format!("{part}titl|")));
    assert_eq!(names, ["title"]);
    let fields = labels(&editor.complete(&row, 2, false, &format!("{part}user.|")));
    assert_eq!(fields, ["name", "age"]);
    editor.quit();
}

#[test]
fn hover_and_definition_read_the_same_unsaved_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let lib = uri(&dir.path().join("row.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(&lib, 1, "type Item = { name: string }\nstyle Card:\n  padding=8\ncomponent Row(item: Item):\n  view:\n    text item.name\n");
    let source = "use Row, Card, Item from \"./row.contract\"\ncomponent App:\n  state entry = Item(name=\"ok\")\n  view:\n    column:\n      text entry.name class=Card\n      Row(item=entry)\n";
    let mut version = 0;
    for (name, expected, target, line, col) in [
        ("Row", "component Row(item: Item)", &lib, 3, 10),
        ("item", "prop item: Item", &lib, 3, 14),
        ("entry", "state entry: Item", &app, 2, 8),
        ("Item", "type Item", &lib, 0, 5),
        ("Card", "style Card", &lib, 1, 6),
    ] {
        let mut marked = source.to_string();
        marked.insert(source.rfind(name).unwrap() + 1, '|');
        version += 1;
        let hover = editor.at("hover", &app, version, false, &marked);
        let text = hover["contents"]["value"].as_str().unwrap();
        assert!(text.contains(expected), "{text}");
        if name == "Item" {
            assert!(text.contains("name: string"), "{text}");
        }
        version += 1;
        let dest = editor.at("definition", &app, version, false, &marked);
        assert_eq!(dest["uri"], *target, "{name}");
        assert_eq!(dest["range"]["start"], json!({"line":line,"character":col}));
    }
    let changed = source.replace("item=entry", "item=ent|ryNew.");
    assert!(editor
        .at("hover", &app, version + 1, false, &changed)
        .is_null());
    editor.quit();
}

#[test]
fn vocabulary_hover_and_design_token_locations_follow_the_live_line() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let design = dir.path().join("app.forma");
    std::fs::write(&design, "forma palette\ntheme\n  tone.brand = #123456\n").unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    let view = "component App:\n  view:\n    ";
    let style = "style Card:\n  color=\"tone.br|and\"";
    for (i, (marked, expected)) in [
        (format!("{view}bu|tton \"Save\""), "An unstyled button"),
        (
            format!("{view}button \"🪴\" dis|abled=true"),
            "disabled: bool",
        ),
        ("style Card:\n  dis|play=\"flex\"".into(), "flex"),
        (style.into(), "tone.brand: color"),
    ]
    .into_iter()
    .enumerate()
    {
        let hover = editor.at("hover", &app, i as i32 + 1, false, &marked);
        assert!(
            hover["contents"]["value"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{hover}"
        );
    }
    let var = style.replace("tone.br|and", "var(--tone.br|and)");
    let dest = editor.at("definition", &app, 5, false, &var);
    assert_eq!(dest["uri"], uri(&design));
    assert_eq!(
        dest["range"],
        json!({"start":{"line":2,"character":2},"end":{"line":2,"character":12}})
    );
    assert!(editor
        .at("hover", &app, 6, false, &format!("{view}text \"bu|tton\""))
        .is_null());
    for (i, line) in [
        "Broken(co|lor=x)",
        "Broken(\n      ti|tle=x)",
        "text Item(co|lor=x)",
        "Broken(color=`tone.br|and`)",
        "text Item(color=`${n} tone.br|and`)",
    ]
    .into_iter()
    .enumerate()
    {
        let hover = editor.at("hover", &app, 7 + i as i32, false, &format!("{view}{line}"));
        assert!(hover.is_null(), "{hover}");
    }
    let button = format!("{view}button(\n      co|lor=\"red\")");
    let hover = editor.at("hover", &app, 12, false, &button);
    assert!(hover["contents"]["value"]
        .as_str()
        .unwrap()
        .starts_with("style property color"));
    let button = format!("{view}button(\n      color=`tone.br|and`)");
    let hover = editor.at("hover", &app, 13, false, &button);
    assert_eq!(
        hover["contents"]["value"],
        "token tone.brand: color = #123456"
    );
    editor.quit();
}

#[test]
fn a_token_in_a_composite_style_shows_its_unsaved_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("node_modules/@acme/reading");
    std::fs::create_dir_all(&package).unwrap();
    for (name, text) in [
        (
            "package.json",
            r#"{"name":"@acme/reading","version":"1.0.0","exports":{".":"./index.contract"}}"#,
        ),
        (
            "index.contract",
            "component Card:\n  view:\n    text \"x\" color=\"reading.ink\"\n",
        ),
        (
            "reading.forma",
            "forma reading\n\ntheme\n  reading.ink = #111111\n",
        ),
    ] {
        std::fs::write(package.join(name), text).unwrap();
    }
    let design = dir.path().join("app.forma");
    std::fs::write(&design, "forma palette\ntheme\n  tone.brand = #123456\n").unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let used = "use Card from \"@acme/reading\"\n";
    let view = "component App:\n  view:\n    column";
    let mut editor = Editor::start(json!({}), json!([]));
    let mut version = 0;
    // Each file's text on disk is out of date.
    editor.edit(
        &uri(&design),
        1,
        "forma palette\ntheme\n\n  tone.brand = #abcdef\n  size.step = 4px\n",
    );
    editor.edit(
        &uri(&package.join("reading.forma")),
        1,
        "forma reading\n\ntheme\n\n\n  reading.ink = #222222\n",
    );
    let mut ask = |editor: &mut Editor, method: &str, source: &str| {
        version += 1;
        editor.at(method, &app, version, false, source)
    };
    for (style, hover, line, file) in [
        (
            "border=\"1px solid tone.br|and\"",
            "token tone.brand: color = #abcdef",
            3,
            &design,
        ),
        (
            "border=\"size.step solid var( --tone.br|and )\"",
            "token tone.brand: color = #abcdef",
            3,
            &design,
        ),
        (
            "border=\"size.st|ep solid var(--tone.brand)\"",
            "token size.step: length = 4px",
            4,
            &design,
        ),
        (
            "border=`${4}px solid reading.i|nk`",
            "token reading.ink: color = #222222",
            5,
            &package.join("reading.forma"),
        ),
    ] {
        let source = format!("{used}{view} {style}\n");
        let shown = ask(&mut editor, "hover", &source);
        assert_eq!(shown["contents"]["value"], hover, "{style}");
        let found = ask(&mut editor, "definition", &source);
        assert_eq!(found["uri"], uri(file), "{style}");
        assert_eq!(found["range"]["start"], json!({"line":line,"character":2}));
    }
    for other in [
        "border=\"1px so|lid tone.brand\"",
        "border=`${tone.br|and}px solid red`",
    ] {
        let source = format!("{used}{view} {other}\n");
        assert!(ask(&mut editor, "hover", &source).is_null(), "{other}");
    }

    // Without a design, the app's inline theme declares its tokens.
    std::fs::remove_file(&design).unwrap();
    editor.edit(&uri(&design), 0, "");
    let source = format!(
        "{used}theme:\n  ink=\"#333333\"\n{view} border=\"1px solid i|nk\" color=\"reading.ink\"\n"
    );
    let shown = ask(&mut editor, "hover", &source);
    assert_eq!(shown["contents"]["value"], "token ink: color = #333333");
    let found = ask(&mut editor, "definition", &source);
    assert_eq!(found["uri"], app);
    assert_eq!(
        found["range"],
        json!({"start":{"line":2,"character":2},"end":{"line":2,"character":5}})
    );
    // The declaration moves with the text also while the file has a syntax error.
    let source = format!("\n\n{source}    text color=\n");
    let found = ask(&mut editor, "definition", &source);
    assert_eq!(
        found["range"],
        json!({"start":{"line":4,"character":2},"end":{"line":4,"character":5}})
    );

    // Only a `theme` line starts the block, also after a byte order mark.
    for (before, line) in [("\u{feff}", 1), ("themes\n\n", 3)] {
        let source =
            format!("{before}theme:\n  ink=\"#444444\"\n{view} color=\"i|nk\"\n    text color=\n");
        let shown = ask(&mut editor, "hover", &source);
        assert_eq!(shown["contents"]["value"], "token ink: color = #444444");
        let found = ask(&mut editor, "definition", &source);
        assert_eq!(found["range"]["start"], json!({"line":line,"character":2}));
    }

    // The last theme that parsed serves while its block is edited, but its
    // lines may have moved since.
    let whole = format!("{used}theme:\n  ink=\"#333333\"\n{view} color=\"i|nk\"\n");
    ask(&mut editor, "hover", &whole);
    let source = format!("\n\n{used}theme:\n  ink=\n{view} color=\"i|nk\"\n");
    let shown = ask(&mut editor, "hover", &source);
    assert_eq!(shown["contents"]["value"], "token ink: color = #333333");
    let found = ask(&mut editor, "definition", &source);
    assert!(found.is_null(), "{found}");

    // The app does not use this file, whose package tokens still apply.
    let part = uri(&dir.path().join("part.contract"));
    editor.edit(&app, 100, "component App:\n  view:\n    text \"x\"\n");
    let source = format!("{used}component Part:\n  view:\n    column color=\"|\"\n");
    let offered = labels(&editor.complete(&part, 1, false, &source));
    assert!(offered.iter().any(|l| l == "reading.ink"), "{offered:?}");
    editor.quit();
}

#[test]
fn a_design_edit_rechecks_the_contract_files_that_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let design = dir.path().join("app.forma");
    std::fs::write(
        &design,
        "forma palette\ntheme\n  tone.old = #123456 scheme=fixed\n",
    )
    .unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(
        &app,
        1,
        "component App:\n  view:\n    text \"x\" color=\"var(--tone.new)\"\n",
    );
    let refused = editor.diagnostics(&app);
    assert!(refused["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("tone.new"));
    editor.edit(
        &uri(&design),
        1,
        "forma palette\ntheme\n  tone.new = #123456 scheme=fixed\n",
    );
    assert_eq!(editor.diagnostics(&app)["diagnostics"], json!([]));
    // Closing without saving brings the file on disk back.
    editor.edit(&uri(&design), 0, "");
    assert_eq!(editor.diagnostics(&app), refused);
    editor.quit();
}

#[test]
fn a_shared_design_edit_rechecks_each_open_app_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let design = shared.join("app.forma");
    let palette = |name: &str| format!("forma palette\ntheme\n  {name} = #123456 scheme=fixed\n");
    std::fs::write(&design, palette("tone.old")).unwrap();
    let mut editor = Editor::start(json!({}), json!([]));
    let apps = ["one", "two"].map(|name| {
        let folder = dir.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(
            folder.join("app.json"),
            r#"{"app":{"id":"com.acme.shared","name":"Shared"},"forma":"../shared/app.forma"}"#,
        )
        .unwrap();
        uri(&folder.join("app.contract"))
    });
    let source = "component App:\n  view:\n    text \"x\" color=\"var(--tone.new)\"\n";
    for app in &apps {
        editor.edit(app, 1, source);
        assert_ne!(editor.diagnostics(app)["diagnostics"], json!([]));
    }
    // Each app is checked again when the design opens, changes and closes.
    for (version, text, clean) in [
        (1, palette("tone.new"), true),
        (2, palette("tone.other"), false),
        (3, palette("tone.new"), true),
        (0, String::new(), false),
    ] {
        editor.edit(&uri(&design), version, &text);
        for app in &apps {
            let found = editor.diagnostics(app);
            assert_eq!(
                found["diagnostics"] == json!([]),
                clean,
                "{version}: {found}"
            );
        }
    }
    editor.quit();
}

#[test]
fn signature_help_tracks_nested_and_named_arguments_before_the_call_parses() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let lib = uri(&dir.path().join("row.contract"));
    editor.edit(
        &lib,
        1,
        "component Row(title: string, count: number):\n  view:\n    text title\n",
    );
    let view = "use Row as Tile from \"./row.contract\"\nfn label(s: string, n: number) -> string = s\ncomponent App:\n  view:\n    ";
    let incomplete = format!(
        "{view}Local(count=|\ncomponent Local(count: number):\n  view:\n    text \"Count\"\n"
    );
    let help = editor.at("signatureHelp", &app, 1, false, &incomplete);
    assert_eq!(
        help["signatures"][0]["label"], "Local(count: number)",
        "{help}"
    );
    editor.edit(
        &app,
        2,
        &format!("{view}Tile(title=label(\"x\", 2), count=1)\n"),
    );
    for (i, (line, param, index)) in [
        ("text label(\"a,b\", |", "n: number", 1),
        ("text label(formatNumber(1, |", "decimal", 1),
        ("Tile(\n      count=|", "count: number", 1),
        ("Tile(count=round(4), title=|)", "title: string", 0),
        ("Tile(count=round(4), |", "title: string", 0),
        ("text `Total ${formatNumber(42, |", "decimal", 1),
        ("text \"abc\".slice(0, |", "number", 1),
        ("text label(`${round(1)}, ${round(2)}`, |", "n: number", 1),
        ("text label(`${formatNumber(1, |", "decimal", 1),
        ("text `${label(`a, ${round(1)}`, |", "n: number", 1),
        ("text label(`${\"}\"} \\${round(`, |", "n: number", 1),
        ("text path(\"item\", 1, |", "args…", 1),
        ("text `${some(|", "expr", 0),
    ]
    .into_iter()
    .enumerate()
    {
        let help = editor.at(
            "signatureHelp",
            &app,
            i as i32 + 3,
            false,
            &format!("{view}{line}"),
        );
        assert_eq!(help["activeParameter"], index, "{help}");
        let sig = &help["signatures"][0];
        let label = sig["parameters"][index]["label"].as_str().unwrap();
        assert!(
            label.contains(param) && sig["label"].as_str().unwrap().contains(label),
            "{sig}"
        );
    }
    assert!(editor
        .at(
            "signatureHelp",
            &app,
            20,
            false,
            &format!("{view}text label(\"a,b\", 2)|")
        )
        .is_null());
    editor.quit();
}

#[test]
fn test_steps_complete_names_from_the_unsaved_app() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let tests = uri(&dir.path().join("app.test.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(
        &app,
        1,
        "component App:\n  state draft = \"Hi\"\n  view:\n    text draft testId=\"draft-name\"\n",
    );
    editor.edit(&app, 2, "component App:\n  state draft =\n");
    for (i, (step, name)) in [
        ("tap \"dra|", "draft-name"),
        ("expect tree has dra|", "draft-name"),
        ("remember layout dra|", "draft-name"),
        ("remember screenshot dra|", "draft-name"),
        ("expect state dra|", "draft"),
    ]
    .into_iter()
    .enumerate()
    {
        let items = editor.complete(
            &tests,
            i as i32 + 1,
            false,
            &format!("test \"draft\":\n  {step}"),
        );
        assert_eq!(labels(&items), [name]);
    }
    let edits = editor.request(
        "textDocument/formatting",
        json!({"textDocument":{"uri":app}}),
    );
    assert!(edits.is_null(), "{edits}");
    editor.quit();
}

#[test]
fn attribute_completion_ignores_an_unfinished_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let view = "component App:\n  view:\n    column:\n      text user.\n      ";
    let items = editor.complete(
        &app,
        1,
        false,
        &format!("{view}button \"Save\" pr| disabled=true"),
    );
    assert_eq!(labels(&items), ["press"]);
    let items = editor.complete(
        &app,
        2,
        false,
        &format!("{view}button \"Save\" disa| disabled=true"),
    );
    assert!(labels(&items).is_empty());
    editor.quit();
}

#[test]
fn app_signatures_take_precedence_over_standard_names() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let view = "fn round(value: string) -> string = value\ncomponent App:\n  view:\n    ";
    let filter = "\ncomponent filter(title: string):\n  view:\n    text title\n";
    editor.edit(&app, 1, &format!("{view}text round(\"x\"){filter}"));
    for (i, (call, label)) in [
        ("filter(|", "filter(title: string)"),
        ("text round(|", "round(value: string)"),
    ]
    .into_iter()
    .enumerate()
    {
        let help = editor.at(
            "signatureHelp",
            &app,
            i as i32 + 2,
            false,
            &format!("{view}{call}{filter}"),
        );
        assert_eq!(help["signatures"][0]["label"], label, "{help}");
    }
    editor.quit();
}

#[test]
fn imported_rows_keep_their_own_names_and_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let view = "use Row as First from \"./a.contract\"\nuse Row as Second from \"./b.contract\"\ncomponent App:\n  view:\n    column:\n      ";
    let rows = [("a", "First", "title"), ("b", "Second", "subtitle")];
    for (file, _, prop) in rows {
        editor.edit(
            &uri(&dir.path().join(format!("{file}.contract"))),
            1,
            &format!("component Row({prop}: string):\n  view:\n    text {prop}\n"),
        );
    }
    let source = format!("{view}First(title=\"a\")\n      Second(subtitle=\"b\")\n");
    for (i, (_, alias, prop)) in rows.into_iter().enumerate() {
        let version = i as i32 * 2 + 1;
        let marked = source.replace(&format!("{alias}("), &format!("|{alias}("));
        let hover = editor.at("hover", &app, version, false, &marked);
        assert_eq!(
            hover["contents"]["value"],
            format!("component Row({prop}: string)"),
            "{hover}"
        );
        let help = editor.at(
            "signatureHelp",
            &app,
            version + 1,
            false,
            &format!("{view}{alias}(|"),
        );
        assert_eq!(
            help["signatures"][0]["label"],
            format!("{alias}({prop}: string)"),
            "{help}"
        );
    }
    editor.quit();
}

#[test]
fn signature_help_survives_unknown_and_exhausted_props() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    let view = "component Tile(title: string, count: number):\n  view:\n    text title\ncomponent App:\n  state count = 1\n  view:\n    Tile(";
    editor.edit(&app, 1, &format!("{view}title=\"a\", count)\n"));
    for (i, args) in [
        "count=1, titl=",
        "unknown=",
        "title=\"a\", count=1, ",
        "count, ",
    ]
    .into_iter()
    .enumerate()
    {
        let help = editor.at(
            "signatureHelp",
            &app,
            i as i32 + 2,
            false,
            &format!("{view}{args}|"),
        );
        assert_eq!(
            help["signatures"][0]["label"], "Tile(title: string, count: number)",
            "{args} {help}"
        );
        if args == "count, " {
            assert_eq!(help["activeParameter"], 0, "{help}");
        } else {
            assert!(help.get("activeParameter").is_none(), "{help}");
        }
    }
    editor.quit();
}

#[test]
fn members_signature_help_reads_app_imports_and_standalone_files_use_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(
        &uri(&dir.path().join("row.contract")),
        1,
        "component Row(title: string):\n  view:\n    text title\n",
    );
    editor.edit(&app, 1, "use Row as Tile from \"./row.contract\"\ncomponent App:\n  members \"./more.contract\"\n  view:\n    Tile(title=label)\n");
    let part = uri(&dir.path().join("more.contract"));
    editor.edit(&part, 1, "members App:\n  derive label = \"Hello\"\n");
    let help = editor.at(
        "signatureHelp",
        &part,
        2,
        false,
        "members App:\n  derive label = Tile(|",
    );
    assert_eq!(
        help["signatures"][0]["label"], "Tile(title: string)",
        "{help}"
    );
    let other = uri(&dir.path().join("other.contract"));
    let help = editor.at(
        "signatureHelp",
        &other,
        1,
        false,
        "fn label(n: number) -> number = n\ncomponent Other:\n  view:\n    text label(|",
    );
    assert_eq!(help["signatures"][0]["label"], "label(n: number)", "{help}");
    editor.quit();
}
