use super::*;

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
    let root = "use Order, Desk from \"./desk.contract\"\ncomponent App:\n  state selected: Order = Order(id=\"b\")\n  store desk = Desk(Order(id=\"a\"))\n  view:\n    text desk.draft\n";
    let source = "type Order = { id: string }\n\nstore Desk(first: Order):\n  state draft = first.id\n\nstore Idle(only: Order):\n  state one: Order = only\n  action put(to: Order):\n    one = to\n";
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

#[test]
fn a_view_completes_members_of_an_owned_or_injected_store() {
    let dir = tempfile::tempdir().unwrap();
    let app = uri(&dir.path().join("app.contract"));
    std::fs::write(dir.path().join("desk.contract"), "store Desk(first: string):\n  state draft = first\n  derive long = draft.length > 3\n  action clear:\n    draft = \"\"\n").unwrap();
    let top = "use Desk from \"./desk.contract\"\ncomponent App:\n  store desk = Desk(\"a\")\n  provide:\n    desk\n  view:\n    ";
    let reader = "Reader()\ncomponent Reader:\n  inject:\n    desk: Desk\n  view:\n    ";
    let mut editor = Editor::start(json!({}), json!([]));
    for (n, child) in ["", reader].into_iter().enumerate() {
        let items = editor.complete(
            &app,
            2 * n as i32 + 1,
            false,
            &format!("{top}{child}text desk.|"),
        );
        let mut names = labels(&items);
        names.sort();
        assert_eq!(names, ["clear", "draft", "long"]);
        let items = editor.complete(
            &app,
            2 * n as i32 + 2,
            false,
            &format!("{top}{child}text desk.dr|"),
        );
        assert_eq!(labels(&items), ["draft"]);
        assert_eq!(items[0]["textEdit"]["newText"], "draft");
    }
    editor.quit();
}

#[test]
fn a_reader_of_an_unsaved_store_is_formatted() {
    let dir = tempfile::tempdir().unwrap();
    let reader = uri(&dir.path().join("reader.contract"));
    let mut editor = Editor::start(json!({}), json!([]));
    editor.edit(
        &uri(&dir.path().join("counter.contract")),
        1,
        "store Counter:\n  state value = 0\n  action add:\n    value = value + 1\n",
    );
    let source = "use Counter from \"./counter.contract\"\n\ncomponent Reader:\n  inject:\n    counter: Counter\n  action go:\n    counter.add()\n  view:\n    button   \"Add\" press=go\n";
    editor.edit(&reader, 1, source);
    let query = json!({"textDocument":{"uri":reader}});
    let edits = editor.request("textDocument/formatting", query.clone());
    assert_eq!(
        edits[0]["newText"],
        source.replace("button   ", "button "),
        "{edits}"
    );
    editor.edit(&reader, 2, &source.replace("./counter", "./missing"));
    let refused = editor.request("textDocument/formatting", query);
    assert_eq!(refused, Value::Null);
    editor.quit();
}
