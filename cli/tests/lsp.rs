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

    fn diagnostics(&self, uri: &str) -> Value {
        let msg = self.1.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(msg["method"], "textDocument/publishDiagnostics");
        assert_eq!(msg["params"]["uri"], uri, "{msg}");
        msg["params"].clone()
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
    std::fs::create_dir_all(module.join("ios")).unwrap();
    std::fs::write(module.join("ios/Probe.swift"), "").unwrap();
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
    let mut editor = Editor::start(json!({"hosts":["ios"]}), json!([]));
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
        "inline-image",
        "list-construction",
        "lists",
        "motion",
        "now-screen",
        "search",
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
    let video = "component App:\n  view:\n    video src=\"https://example.com/movie.mp4\" controls=true width=320 height=180 poster=\"https://example.com/cover.jpg\"\n";
    editor.edit(&uri, 2, video);
    let refusal = editor.diagnostics(&uri);
    assert!(refusal["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["message"].as_str().unwrap().contains("[ios]")
            && d["message"].as_str().unwrap().contains("poster")));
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
    editor.send(json!({"method":"shutdown","id":"last"}));
    editor.send(json!({"method":"exit"}));
    editor.2.join().unwrap();
    assert!(editor.0.wait().unwrap().success());
}

#[test]
fn exit_without_shutdown_reports_an_error() {
    let mut editor = Editor::start(json!({}), json!([]));
    editor.send(json!({"method":"exit"}));
    editor.2.join().unwrap();
    assert_eq!(editor.0.wait().unwrap().code(), Some(1));
}
