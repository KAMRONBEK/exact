use super::*;

fn request(cwd: &Path) -> Request {
    let (_, request) = crate::parse::parse(&crate::grammar(), &["lsp".into()], cwd).unwrap();
    request
}

fn message(method: &str, file: &Path, version: i64, text: &str) -> Value {
    json!({"method":format!("textDocument/{method}"),"params":{
        "textDocument":{"uri":Url::from_file_path(file).unwrap().as_str(),"version":version,"text":text},
        "contentChanges":[{"text":text}]
    }})
}

#[test]
fn an_edit_sent_during_the_work_overtakes_checks_and_replies() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let (app, row) = (cwd.join("app.contract"), cwd.join("row.contract"));
    let text = "component App:\n  view:\n    text  \"ok\"\n";
    let request = request(&cwd);
    let mut server = Server::default();
    let mut queue = Queue::new();
    let (tx, rx) = mpsc::sync_channel(8);
    server.edit(&message("didOpen", &app, 1, text)).unwrap();

    // Requests and other notifications leave the check current.
    let mut format = message("formatting", &app, 1, "");
    format["id"] = json!(1);
    tx.send(Ok(format.clone())).unwrap();
    tx.send(Ok(message("didSave", &app, 1, ""))).unwrap();
    let checked = server.check_latest(&request, &app, &mut queue, &rx);
    assert_eq!(checked.unwrap()[&app], Vec::<Value>::new());
    let reply = server.reply(&format, &cwd, &mut queue, &rx);
    assert!(reply["result"][0].is_object(), "{reply}");

    // An edit to another file of the app counts, also behind other messages.
    tx.send(Ok(message("didOpen", &row, 1, text))).unwrap();
    assert!(server
        .check_latest(&request, &app, &mut queue, &rx)
        .is_none());
    let reply = server.reply(&format, &cwd, &mut queue, &rx);
    assert_eq!(reply["error"]["code"], -32801, "{reply}");
    assert_eq!(queue.len(), 3);
}

#[test]
fn an_unsaved_design_in_another_folder_belongs_to_the_app_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let (folder, shared) = (dir.join("app"), dir.join("shared"));
    for path in [&folder, &shared] {
        std::fs::create_dir(path).unwrap();
    }
    std::fs::write(
        folder.join("app.json"),
        r#"{"forma":"../shared/app.forma"}"#,
    )
    .unwrap();
    let (app, design) = (folder.join("app.contract"), shared.join("app.forma"));
    let mut server = Server::default();
    let mut queue = Queue::new();
    let (_tx, rx) = mpsc::sync_channel(8);
    let opened = message("didOpen", &design, 1, "forma palette\n");
    queue.push_back(Ok(opened.clone()));
    assert!(server.overtaken(&app, &mut queue, &rx));

    // A diagnostic may name the design from the app's folder.
    server.edit(&opened).unwrap();
    let found = server.reported_file(&app, &dir, "../shared/app.forma");
    assert_eq!(found, Some(design));
}

#[test]
fn an_unsaved_app_overtakes_a_standalone_check() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let (app, row) = (cwd.join("app.contract"), cwd.join("row.contract"));
    let mut server = Server::default();
    server
        .edit(&message(
            "didOpen",
            &row,
            1,
            "members App:\n  state count = 1\n",
        ))
        .unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    tx.send(Ok(message("didOpen", &app, 1, ""))).unwrap();
    assert!(server
        .check_latest(&request(&cwd), &row, &mut Queue::new(), &rx)
        .is_none());
}

#[test]
fn a_refused_rename_preserves_the_compiler_overlays() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    let text = "component App:\n  state count = 1\n  derive doubled = count * 2\n  view:\n    text `${doubled}`\n";
    let mut server = Server::default();
    let msg = message("didOpen", &app, 1, text);
    server.edit(&msg).unwrap();
    let mut params = msg["params"].clone();
    params["position"] = json!({"line":1,"character":9});
    params["newName"] = json!("doubled");
    assert!(server
        .feature("textDocument/rename", &params, &app, &cwd)
        .is_none());
    assert_eq!(server.compiler.contract_overlay(&app), Some(text));
}

#[cfg(unix)]
#[test]
fn findings_and_fixes_reach_the_buffer_when_the_directory_has_another_name() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap().join("real");
    let alias = dir.path().join("alias");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    let app = real.join("app.contract");
    std::fs::write(&app, "component App:\n  view:\n    text \"saved\"\n").unwrap();
    let text = "component App:\n  view:\n    vstack:\n      text \"hi\"\n";
    let mut server = Server::default();
    let mut action = message("didOpen", &app, 1, text);
    server.edit(&action).unwrap();
    let files = server.check(&request(&alias), &app);
    assert_eq!(files.keys().collect::<Vec<_>>(), [&app]);
    let range = &files[&app][0]["range"];
    assert_eq!(range["start"], json!({"line":2,"character":4}));
    action["params"]["range"] = range.clone();
    let actions = server
        .feature("textDocument/codeAction", &action["params"], &app, &alias)
        .unwrap();
    assert!(actions[0]["edit"].is_object(), "{actions}");
}

#[test]
fn each_suggested_attribute_checks_on_a_host() {
    use contract_lower::{
        tags::{self, AttrTarget},
        vocab,
    };
    fn example(tag: &str, name: &str) -> String {
        let extra = match (tag, name) {
            ("input" | "textarea" | "select" | "dialog", "aria-label") => "",
            ("input" | "textarea" | "select" | "dialog", _) => " aria-label=\"Field\"",
            ("datalist", "id") => "",
            ("datalist", _) => " id=\"goals\"",
            ("template", "id") => " width=300",
            ("template", "width") => " id=\"card\"",
            ("template", _) => " id=\"chart\" width=300",
            ("image", "alt") => " \"symbol:add\"",
            ("image", "placeholder" | "fadeDuration") => " \"https://example.org/a.png\" alt=\"A\"",
            ("image", _) => " \"symbol:add\" alt=\"Add\"",
            ("link", "rel" | "target") => " \"Link\" href=\"https://example.org\"",
            ("button" | "link", "longpress") => " \"Hold\" gesture=\"long-press(duration=0.4)\"",
            ("button" | "link" | "text" | "p" | "strong" | "em", _) => " \"Text\"",
            ("iframe", name) if name.starts_with("scroll-padding") => {
                " \"data:text/html,Text\" sandbox=\"\""
            }
            ("iframe", _) => " \"https://example.org\" sandbox=\"\"",
            ("list", "height") => " listStyle=\"none\"",
            ("list", _) => " listStyle=\"none\" height=100",
            ("audio" | "video", _) => " \"https://example.org\"",
            ("time", "datetime") | ("scroll", "height") => "",
            ("time", _) => " datetime=1",
            ("scroll", _) => " height=100",
            _ => "",
        };
        let value = match name {
            "press" | "longpress" => "act",
            "change" | "input" => "edit",
            "disabled" | "muted" | "autoplay" | "controls" | "loop" | "edited" | "readonly"
            | "autofocus" => "true",
            "value" if tag == "progress" => "1",
            "type" => "\"text\"",
            "format" => "\"date-short\"",
            "status" => "404",
            "fadeDuration" => "250",
            "href" => "\"https://example.org\"",
            "target" => "\"_self\"",
            "rel" => "\"help\"",
            "role" => "\"group\"",
            "font-family" => "\"system-ui\"",
            "font-variation-settings" | "font-feature-settings" | "font-stretch" => "\"normal\"",
            "corner-shape" => "\"round\"",
            "translate" => "\"1px\"",
            "color-scheme" => "\"light\"",
            "column-count" | "column-rule-width" | "datetime" | "maxlength" | "rows" => "1",
            "box-shadow"
            | "text-shadow"
            | "filter"
            | "backdrop-filter"
            | "mask-image"
            | "background-image"
            | "clip-path"
            | "transition"
            | "transform"
            | "grid-template-columns"
            | "grid-template-rows"
            | "text-fit" => "\"none\"",
            _ => match tags::attr(name) {
                Some(AttrTarget::Styles([r, ..])) if vocab::takes_roles(*r) => "\"red\"",
                Some(AttrTarget::Styles([r, ..])) if !vocab::authored_names(*r).is_empty() => {
                    return format!(
                        "      {tag}{extra} {name}={:?}\n",
                        vocab::authored_names(*r)[0]
                    )
                }
                Some(AttrTarget::Shorthand) => "\"none\"",
                _ if tags::style(name) => "1",
                _ => "\"x\"",
            },
        };
        format!("      {tag}{extra} {name}={value}\n")
    }
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    std::fs::write(
        cwd.join("app.json"),
        r#"{"name":"Probe","app":{"name":"Probe","id":"com.example.probe"}}"#,
    )
    .unwrap();
    let request = request(&cwd);
    let mut server = Server::default();
    let mut check = |tag: &str, host: &'static str, names: Vec<&str>| {
        let mut src = String::from(
            r#"component App:
  state n = 0
  state s = ""
  action act:
    n = n + 1
  action edit(value: string):
    s = value
  view:
    column:
"#,
        );
        for name in names {
            let line = example(tag, name);
            src.push_str(line.trim_end());
            src.push_str(match tag {
                "details" => ":\n        summary \"Text\"\n",
                "template" => ":\n        text \"Text\"\n",
                _ => "\n",
            });
        }
        server.compiler.set_contract_overlay(&app, src);
        server
            .findings(&request, &app, &[host])
            .0
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.message)
            .collect::<BTreeSet<_>>()
    };
    assert!(!check("button", "web", vec!["onPress"]).is_empty());
    assert_eq!(
        vocab::attributes("datalist", &[]).collect::<Vec<_>>(),
        ["id", "testId"]
    );
    let mut failures = Vec::new();
    let mut count = 0;
    for (tag, _) in vocab::tags() {
        let names = vocab::attributes(tag, &[]).collect::<Vec<_>>();
        if names.is_empty() {
            continue;
        }
        count += names.len();
        // A frame on the web keeps no edge of its page clear; a reader on the Mac does.
        let (mac, rest): (Vec<_>, Vec<_>) = (names.into_iter())
            .partition(|name| tag == "iframe" && name.starts_with("scroll-padding"));
        let host = if matches!(tag, "head" | "template") {
            "ios"
        } else {
            "web"
        };
        for (host, names) in [(host, rest), ("macos", mac)] {
            if names.is_empty() {
                continue;
            }
            let errors = check(tag, host, names);
            if !errors.is_empty() {
                failures.push((tag, errors));
            }
        }
    }
    assert!(count > 0);
    eprintln!("{count} offers");
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn each_suggested_token_checks_in_its_property() {
    use contract_lower::{tags, var_tokens::Tokens, vocab};
    use contract_syntax::{Attr, Expr, Span};
    let design = "forma palette
theme
  tone.brand = #123456
  size.step = 4px
  level.one = 1
  time.fast = 200ms
";
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    std::fs::write(
        cwd.join("app.json"),
        r#"{"name":"Probe","app":{"name":"Probe","id":"com.example.probe"}}"#,
    )
    .unwrap();
    std::fs::write(cwd.join("app.forma"), design).unwrap();
    let tokens = Tokens::of(Some(design), &[], None);
    let span = Span::default();
    let mut offers = Vec::new();
    for (name, _) in vocab::attrs().into_iter().filter(|(n, _)| tags::style(n)) {
        let attr = Attr {
            name: name.into(),
            span,
            written: true,
            value: Expr::Str(String::new(), span),
        };
        for token in tokens.for_attribute(&attr) {
            offers.push(format!("{name}=\"{token}\""));
        }
    }
    for kept in [
        "color=\"tone.brand\"",
        "padding=\"size.step\"",
        "opacity=\"level.one\"",
        "transition=\"time.fast\"",
    ] {
        assert!(offers.iter().any(|o| o == kept), "{kept}");
    }
    let request = request(&cwd);
    let mut server = Server::default();
    let mut check = |offers: &[String]| {
        let mut src = String::from("component App:\n  view:\n    column:\n");
        for offer in offers {
            src.push_str(&format!("      text \"T\" {offer}\n"));
        }
        server.compiler.set_contract_overlay(&app, src);
        // Some properties belong to another element, whatever their value.
        server
            .findings(&request, &app, &["web"])
            .0
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.message)
            .filter(|m| !m.starts_with("[lower-attr-tag]"))
            .filter(|m| !m.starts_with("[lower-material-placement]"))
            .collect::<Vec<_>>()
    };
    assert!(!check(&["display=\"size.step\"".into()]).is_empty());
    // One check reports a limited number of findings.
    let refused: Vec<_> = offers.chunks(15).flat_map(check).collect();
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn editor_queries_restore_every_live_overlay_before_formatting() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    let test = cwd.join("app.test.contract");
    let mut server = Server::default();
    let valid =
        "component App:\n  state draft = 1\n  view:\n    text \"Hi\" testId=\"draft-name\"\n";
    let live = "component App:\n  state draft =\n  view:\n    text \"New\"\n";
    let steps = "test \"draft\":\n  tap \"dra";
    server.edit(&message("didOpen", &app, 1, valid)).unwrap();
    server.edit(&message("didOpen", &test, 1, steps)).unwrap();
    server.edit(&message("didChange", &app, 2, live)).unwrap();
    let pos = json!({"position":{"line":1,"character":10}});
    for method in ["completion", "hover", "signatureHelp"] {
        let answer = server.feature(&format!("textDocument/{method}"), &pos, &test, &cwd);
        if method == "completion" {
            assert_eq!(answer.unwrap()[0]["label"], "draft-name");
        }
        assert_eq!(
            server.compiler.contract_overlay(&app),
            Some(live),
            "{method}"
        );
        assert_eq!(server.compiler.contract_overlay(&test), Some(steps));
    }
    assert!(server
        .feature("textDocument/formatting", &json!({}), &app, &cwd)
        .is_none());
}

#[test]
fn kept_mutation_navigation_uses_authored_names() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    let text = "source close() -> string?:\n  url \"https://shop.example/{operation}\"\n  method \"POST\"\ncomponent App:\n  state accountId = \"account\"\n  mutation bought as shape string keep 5m for accountId closes close within 30d\n  derive reference = operation(bought)?.id ?? \"\"\n  view:\n    text reference\n";
    let api = text.replace("source close() -> string?:\n  url \"https://shop.example/{operation}\"\n  method \"POST\"", "api shop:\n  url \"https://shop.example\"\n  source close() -> string?:\n    post \"/{operation}\"").replace("closes close", "closes shop.close");
    for (text, offset, close_at) in [(text, 0, (0, 8)), (api.as_str(), 1, (2, 10))] {
        let mut server = Server::default();
        let open = message("didOpen", &app, 1, text);
        server.edit(&open).unwrap();
        let mut params = open["params"].clone();
        params["position"] = json!({"line":5 + offset,"character":12});
        let hover = server
            .feature("textDocument/hover", &params, &app, &cwd)
            .unwrap();
        assert!(
            hover["contents"]["value"]
                .as_str()
                .unwrap()
                .starts_with("mutation bought"),
            "{hover}"
        );
        let outline = server
            .feature("textDocument/documentSymbol", &params, &app, &cwd)
            .unwrap();
        assert!(!outline
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"].as_str().unwrap().starts_with("@operation:")));
        for (line, character, name) in [
            (5 + offset, 12, "paid"),
            (4 + offset, 9, "owner"),
            (close_at.0, close_at.1, "finish"),
        ] {
            params["position"] = json!({"line":line,"character":character});
            params["newName"] = json!(name);
            let rename = server
                .feature("textDocument/rename", &params, &app, &cwd)
                .unwrap_or_else(|| panic!("rename {name}"));
            let edits = rename["changes"]
                .as_object()
                .unwrap()
                .values()
                .next()
                .unwrap()
                .as_array()
                .unwrap();
            assert_eq!(edits.len(), 2, "{name}: {rename}");
        }
    }
}

#[test]
fn a_bare_provide_in_a_members_file_reads_the_state_and_keeps_its_public_name() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    let part = cwd.join("domain.contract");
    let source = r#"component App:
  state x = 1
  members "./domain.contract"
  view:
    Child()
component Child:
  inject:
    x: number
  view:
    text x.toString()
"#;
    let mut server = Server::default();
    server.edit(&message("didOpen", &app, 1, source)).unwrap();
    server
        .edit(&message(
            "didOpen",
            &part,
            1,
            "members App:\n  provide:\n    x\n",
        ))
        .unwrap();
    let params = json!({"position":{"line":2,"character":4},"newName":"count"});
    let definition = server
        .feature("textDocument/definition", &params, &part, &cwd)
        .unwrap();
    let app_uri = server.uri(&app).unwrap();
    assert_eq!(definition["uri"], app_uri);
    assert_eq!(
        definition["range"]["start"],
        json!({"line":1,"character":8})
    );
    let edits = server
        .feature("textDocument/rename", &params, &part, &cwd)
        .unwrap();
    assert_eq!(edits["changes"][&app_uri][0]["newText"], "count");
    let part_uri = server.uri(&part).unwrap();
    assert_eq!(edits["changes"][&part_uri][0]["newText"], "x = count");
}

#[test]
fn a_bare_slot_binding_reads_the_state_and_keeps_its_public_name() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let app = cwd.join("app.contract");
    let source = r#"component App:
  view:
    Group():
      Child()
component Group:
  state x = 1
  slot:
    x
  view:
    children
component Child:
  inject:
    x: number
  view:
    text x.toString()
"#;
    let mut server = Server::default();
    server.edit(&message("didOpen", &app, 1, source)).unwrap();
    let params = json!({"position":{"line":7,"character":4},"newName":"count"});
    let definition = server
        .feature("textDocument/definition", &params, &app, &cwd)
        .unwrap();
    assert_eq!(
        definition["range"]["start"],
        json!({"line":5,"character":8})
    );
    let edits = server
        .feature("textDocument/rename", &params, &app, &cwd)
        .unwrap();
    let edits = edits["changes"][server.uri(&app).unwrap()]
        .as_array()
        .unwrap();
    let text_at = |line: u32| {
        let on_line = |edit: &&serde_json::Value| edit["range"]["start"]["line"] == line;
        edits.iter().find(on_line).unwrap()["newText"].clone()
    };
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(text_at(5), "count");
    assert_eq!(text_at(7), "x = count");
}
