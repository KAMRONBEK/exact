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
