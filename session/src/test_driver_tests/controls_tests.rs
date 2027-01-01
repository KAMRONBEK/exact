use super::*;

#[path = "typed_control_tests.rs"]
mod typed_control_tests;

#[test]
fn hostless_test_drives_select_range_dialog_modal_route_svg_role_and_app_ts() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.wave9","name":"Wave 9"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.ts"),
        r#"export function doubleVal(n: number): { doubled: number; label: string } {
  return { doubled: n * 2, label: "x2=" + (n * 2) };
}
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"routes nav:
  home "/" render=build
  detail "/detail" render=build

type Calc = {
  doubled: number,
  label: string,
}

component App:
  state city = "sf"
  state level = 2
  state cleared = false
  state opens = 0
  resource calc = doubleVal(level) as shape Calc else empty(doubled=0, label="empty")

  action setCity(v: string):
    city = v
  action setLevel(v: number):
    level = v
  action showConfirm:
    showModal("confirm")
  action doClear:
    cleared = true
    close("confirm")
  action openDetail:
    opens = opens + 1
    nav = push(nav, "detail")

  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}`:
            svg viewBox="0 0 24 24" width=24 height=24 role="img" aria-label="Icon":
              circle cx=12 cy=12 r=8
            select value=city change=setCity aria-label="City" testId="city":
              option value="sf" "San Francisco"
              option value="ny" "New York"
            text city testId="city-out"
            input type="range" value=level min=0 max=10 input=setLevel aria-label="Level" testId="level"
            text calc.label testId="calc-out"
            button press=showConfirm testId="open-action-modal":
              text "Show"
            button commandfor="confirm" command="show-modal" testId="open-cmd-modal":
              text "Cmd Show"
            button press=openDetail disabled=(city != "ny") testId="go-detail":
              text "Detail"
            text (cleared ? "cleared" : "active") testId="cleared-out"
            dialog id="confirm" role="alertdialog" aria-label="Confirm":
              text "Confirm reset?"
              button commandfor="confirm" command="close" testId="cancel-clear":
                text "Cancel"
              button commandfor="confirm" command="close" press=doClear testId="confirm-clear":
                text "Confirm"
        else:
          column navigationKey=`${e.id}` navigationPresentation="modal":
            text "Detail sheet" testId="detail-out"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "drives select, range, app.ts, dialog, svg role=img, and modal route":
  at "/"
  expect text "city-out" == "sf"
  expect text "calc-out" == "x2=4"
  expect disabled "go-detail"
  type "city" "ny"
  expect enabled "go-detail"
  expect text "city-out" == "ny"
  type "level" "7"
  expect text "calc-out" == "x2=14"
  tap "open-action-modal"
  tap "go-detail" expect refusal
  expect state opens == 0
  tap "cancel-clear"
  tap "open-cmd-modal"
  tap "confirm-clear"
  expect text "cleared-out" == "cleared"
  tap "go-detail"
  expect text "detail-out" == "Detail sheet"
  tap "go-detail" expect refusal
  expect state opens == 1
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(
        outcome.findings.is_empty(),
        "select/range/dialog/svg/modal/app.ts test must pass under exact test: {:?}",
        outcome.findings
    );
    assert_eq!(outcome.text, "1 tests, 0 failed");
}

#[test]
fn hostless_test_suggests_near_match_testid_and_explains_missing_request_body() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.r8-hints","name":"Hints"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Item = {
  id: string,
}

source save(id: string) -> Item:
  url "http://127.0.0.1:43210/items/{id}"
  method "PATCH"
  body json

component App:
  mutation saved as shape Item
  action go:
    send saved = save("1")
  view:
    main:
      text "Hello" testId="Detail-name"
      button press=go testId="save-btn":
        text "Save"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "case typo suggests real testId":
  at "/"
  expect text "detail-name" == "Hello"

test "missing request body explains JSON body":
  at "/"
  tap "save-btn"
  expect request PATCH "http://127.0.0.1:43210/items/1"

test "wrong control state":
  expect disabled "save-btn"
test "missing control":
  expect enabled "absent"
  expect disabled "save-btn"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "4 tests, 4 failed");
    let rows = failures(&outcome);
    assert!(rows[2].1[0].contains("expected disabled"));
    // The missing element does not hide the line after it.
    assert!(rows[3].1[0].contains("no node has test ID"));
    assert!(rows[3].1[1].contains("expected disabled"), "{rows:?}");
    assert!(
        outcome
            .findings
            .iter()
            .any(|f| f.message.contains(r#"(did you mean "Detail-name"?)"#)),
        "expected near-match testId hint: {:?}",
        outcome.findings
    );
    assert!(
        outcome.findings.iter().any(|f| f
            .message
            .contains("request carried a JSON body; include the expected body after the URL")),
        "expected request body hint: {:?}",
        outcome.findings
    );
}

#[test]
fn seeded_expect_name_reads_only_the_target_controls_current_name() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state opened = false
  action toggle:
    opened = !opened
  view:
    column:
      button "View" press=toggle aria-label=(opened ? "Close photo" : "Open photo") testId="photo"
      button press=toggle disabled=true testId="save":
        text "Save"
        text "›" aria-hidden=true
      input aria-label="View" testId="field"
      text "Caption" testId="caption"
      column display="none":
        button "Hidden" press=toggle testId="hidden"
      column aria-hidden=true:
        button "Private" press=toggle testId="private"
      input aria-label=(opened ? "Title" : "  ") testId="blank"
"#,
    )
    .unwrap();
    let script = r#"test "read the name":
  expect text "photo" == "View"
  expect name "photo" == "Open photo"
  expect name "save" == "Save"
  expect name "field" == "View"
  expect state opened == false
  expect name "photo" == "View"
  expect name "Open photo" == "Open photo"
  expect name "caption" == "Caption"
  expect name "hidden" == "Hidden"
  expect name "private" == "Private"
  expect name "blank" == "Title"
  tap "photo"
  expect name "photo" == "Close photo"
"#;
    let mode = CompileMode::Authored;
    let tests = parse(&dir.0, script, mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &tests[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            assert_eq!(
                messages(result.assertions),
                [
                    r#"expected name "photo" to be "View", got "Open photo""#,
                    r#"no node has test ID "Open photo""#,
                    r#"no accessible control has test ID "caption""#,
                    r#"no accessible control has test ID "hidden""#,
                    r#"no accessible control has test ID "private""#,
                    r#"expected name "blank" to be "Title", got "  ""#,
                ]
            );
            let before = client.checkpoint();
            assert!(matches!(
                call(client, Op::TestName("photo".into()))?,
                Answer::TestName(Ok(name)) if name == "Close photo"
            ));
            assert_eq!(client.checkpoint(), before);
            Ok(())
        },
    )
    .unwrap();
    for blank in ["", "  "] {
        let test = format!("test \"blank\":\n  expect name \"photo\" == {blank:?}\n");
        assert!(parse(&dir.0, &test, mode).unwrap_err().contains("nonblank"));
    }
}

#[test]
fn authored_field_text_and_incoming_locations_have_distinct_targets() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"routes nav:
  home "/"
  detail "/detail/:id"
component App:
  state link = ""
  state value = ""
  action follow(path: string):
    link = path
  action edit(v: string):
    value = v
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow testId="window":
      input aria-label="Title" value=value input=edit testId="title"
      text "No handler" testId="label"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "incoming location"
  type "title" "/detail/1"
  expect state link == ""
  type "window" "/detail/2"
  expect state value == "/detail/1"
  expect state link == "/detail/2"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "no implicit link"
  type "label" "/detail/2"
"#,
    )
    .unwrap();
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(outcome
        .findings
        .iter()
        .any(|f| f.message.contains("Type was refused")));
}

#[test]
fn authored_paste_appends_plain_text_and_identifies_the_edit() {
    let out = run_inline(
        r#"component App:
  state query = ""
  state draft = "🫖 "
  state seen = ""
  action pasted(e: ClipboardEvent):
    seen = `${draft}|${e.text}|${e.files.length}|${e.html ?? "plain"}`
  state code = "old"
  action clear(_e: ClipboardEvent):
    code = "-"
  action enter(text: string):
    code = text
  state source = ""
  state inserted = ""
  state caret = 0
  action edit(value: string):
    query = value
  action compose(value: string, event: InputEvent):
    draft = value
    source = event.inputType
    inserted = event.data ?? ""
    caret = event.selectionEnd
  view:
    column:
      input value=query input=edit aria-label="Search" testId="search"
      textarea value=draft paste=pasted input=compose aria-label="Draft" testId="draft"
      input value=code paste=clear input=enter aria-label="Code" testId="code"

test "paste into a field after typing":
  type "search" "a"
  type "search" paste "b"
  expect state query == "ab"
test "paste a URL":
  type "draft" paste "https://example.com"
  expect state seen == "🫖 |https://example.com|0|plain"
  expect state draft == "🫖 https://example.com"
  expect state source == "insertFromPaste"
  expect state inserted == "https://example.com"
  expect state caret == 22
test "edit after the paste handler":
  type "code" paste "123"
  expect state code == "-123"
test "type the same URL":
  type "draft" "https://example.com"
  expect state draft == "https://example.com"
  expect state seen == ""
  expect state source == "insertText"
"#,
    );
    assert_eq!(out.text, "4 tests, 0 failed", "{:?}", out.findings);
    assert_eq!(
        out.result["tests"][0]["inputs"],
        serde_json::json!(["open /", r#"type search "a""#, r#"type search paste "b""#])
    );
}

#[test]
fn authored_paste_requires_an_editable_field_and_replays_the_insert() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state draft = "a"
  action edit(text: string):
    draft = text
  view:
    column:
      input value=draft change=edit aria-label="Title" testId="title"
      input value=draft input=edit readonly=true aria-label="Locked" testId="locked"
      input value=draft input=edit disabled=true aria-label="Disabled" testId="disabled"
      input value=draft input=edit display="none" aria-label="Hidden" testId="hidden"
      text draft testId="label"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let test = parse(
        &dir.0,
        "test \"paste\"\n  type \"title\" paste \"b\"\n",
        mode,
    )
    .unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let after = client.checkpoint();
            let node = find(client, "title")?.unwrap();
            for target in ["locked", "disabled", "hidden", "label"] {
                let step = Step::Clipboard {
                    target: target.into(),
                    edit: "paste".into(),
                    text: "x".into(),
                    span: Default::default(),
                };
                let error = run_step(client, &step).expect_err(target);
                assert!(error.contains("was refused"), "{target}: {error}");
            }
            assert_eq!(read_text(client, node, "title")?, "ab");
            assert!(matches!(call(client, Op::Reopen(after))?, Answer::Url(_)));
            let node = find(client, "title")?.unwrap();
            assert_eq!(read_text(client, node, "title")?, "ab");
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn seeded_enter_submits_the_edited_value_and_replays_the_handler() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state query = ""
  state sent = ""
  action edit(value: string):
    query = value
  action send:
    sent = sent + query + "!"
    query = ""
  view:
    main:
      input value=query input=edit submit=send aria-label="Search" testId="search"
      button "Send" press=send testId="button"
      input aria-label="Other" testId="other"
      input keydown=edit submit=send aria-label="Custom" testId="custom"
      input disabled=true submit=send aria-label="Disabled" testId="disabled"
      column inert=true:
        input submit=send aria-label="Inert" testId="inert"
      column display="none":
        input submit=send aria-label="Hidden" testId="hidden"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let cases = parse(
        &dir.0,
        r#"test "send":
  type "search" "Tea"
  type "search" key "Enter"
  expect state sent == "Tea!"
  expect state query == ""
test "unavailable":
  type "button" key "Enter"
  type "other" key "Enter"
  type "custom" key "Enter"
  type "disabled" key "Enter"
  type "inert" key "Enter"
  type "hidden" key "Enter"
  type "missing" key "Enter"
  type "search" key "Escape"
  type "search" key "Enter" down
  type "search" key "Enter" up
  type "search" key "Enter" for 10
"#,
        mode,
    )
    .unwrap();
    use exact_engine_api::Engine;
    let mut live = CompileMode::Development.engine(&dir.0).unwrap();
    live.open("/").unwrap();
    let Answered::Node(Some(node)) = live
        .sync(Question::Find {
            test_id: "search".into(),
        })
        .unwrap()
    else {
        panic!("missing search field")
    };
    assert_eq!(
        live.post(Event::Key {
            node,
            key: "j".into()
        }),
        Verdict::Queued
    );
    assert_eq!(live.run(), Verdict::AppRefused);
    assert_eq!(live.post(Event::Enter { node }), Verdict::Queued);
    assert_eq!(live.run(), Verdict::AppRefused);

    run(
        &dir.0,
        crate::built_carrier(),
        &cases[0],
        mode,
        |client, result| {
            assert!(
                result.failures.is_empty() && result.assertions.is_empty(),
                "{result:?}"
            );
            let Answer::Record(turns) = call(client, Op::Record(Range::Last))? else {
                panic!("missing submit turn")
            };
            assert_eq!(turns[0].input.to_string(), "enter search");
            assert!(matches!(
                &turns[0].handler,
                crate::api::Handler::Action { name, .. } if name == "send"
            ));
            let after = client.checkpoint();
            for step in &cases[1].steps {
                assert!(run_step(client, step).is_err(), "{step:?}");
            }
            let check_sent = || {
                let answer = call(client, Op::TestValue("sent".into())).unwrap();
                assert!(matches!(
                    answer,
                    Answer::TestValue(Ok(crate::api::TestValue::Text(s))) if s == "Tea!"
                ));
            };
            check_sent();
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert_eq!(client.checkpoint(), after);
            check_sent();
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn authored_keyboard_settles_the_committed_overlap_once_and_replays() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Viewport = { keyboardHeight: number, width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  state events = ""
  state editing = false
  action start:
    editing = true
  action report(e: KeyboardGeometryEvent):
    if editing:
      events = `${events}${e.height}/${viewport.keyboardHeight}/${viewport.width};`
  view:
    main keyboardgeometrychange=report interactive-widget="overlays-content":
      input type="search" aria-label="Search" focus=start testId="search"
      text events testId="events"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let test = parse(
        &dir.0,
        r#"test "resting edge"
  size 390x844
  tap "search"
  keyboard height 0
  expect state events == ""
  keyboard height 291.5
  keyboard height 291.5
  expect state events == "291.5/291.5/390;"
  keyboard height 300
  keyboard height clear
  keyboard height clear
  expect state events == "291.5/291.5/390;300/300/390;0/0/390;"
"#,
        mode,
    )
    .unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(
                result.failures.is_empty() && result.assertions.is_empty(),
                "{result:?}"
            );
            let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                panic!("missing keyboard journal")
            };
            let reports: Vec<_> = turns
                .iter()
                .filter(|t| t.handler.to_string().contains("report"))
                .map(|t| t.input.to_string())
                .collect();
            assert_eq!(
                reports,
                [
                    "keyboard height 291.5",
                    "keyboard height 300",
                    "keyboard height clear"
                ]
            );
            assert!(turns
                .iter()
                .any(|t| t.input.to_string() == "keyboard height 0"));
            let after = client.checkpoint();
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert_eq!(after, client.checkpoint());
            let Answer::TestValue(Ok(crate::api::TestValue::Text(log))) =
                call(client, Op::TestValue("events".into()))?
            else {
                panic!("missing keyboard events after replay")
            };
            assert_eq!(log, "291.5/291.5/390;300/300/390;0/0/390;");
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn authored_keyboard_preserves_the_viewport_and_order_and_cannot_drive_a_live_session() {
    use exact_engine_api::Engine;
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        "component App:\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    let keyboard = |height| Event::KeyboardHeight {
        points: Some(height),
    };
    let mut live = CompileMode::Development.engine(&dir.0).unwrap();
    live.open("/").unwrap();
    let original = live.viewport_sample();
    assert_eq!(live.post(keyboard(240.)), Verdict::Queued);
    assert_eq!(live.run(), Verdict::AppRefused);
    assert_eq!(live.viewport_sample(), original);

    let mut engine = CompileMode::Authored.engine(&dir.0).unwrap();
    engine.open("/").unwrap();
    let mut sample = engine.viewport_sample();
    sample.safe_area.top = 47.;
    sample.safe_area.bottom = 34.;
    assert_eq!(engine.resize_with_sample(sample), Verdict::Idle);
    for height in [220., 245., -1.] {
        assert_eq!(engine.post(keyboard(height)), Verdict::Queued);
    }
    for height in [220., 245.] {
        assert_eq!(engine.run(), Verdict::Accepted);
        sample.keyboard_height = height;
        assert_eq!(engine.viewport_sample(), sample);
    }
    assert_eq!(engine.run(), Verdict::AppRefused);
    assert_eq!(engine.viewport_sample(), sample);
}

#[test]
fn unavailable_hosts_stay_unknown_beside_a_pass_and_a_failed_check() {
    let dir = card_app(CARD);
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "side strip" on ios, macos
  tap "title" at 3 5
test "present"
  expect tree has "title"
test "absent"
  expect tree missing "title"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "3 tests, 1 failed, 1 unknown");
    let rows = &out.result["tests"];
    assert_eq!(rows[0]["unknown"], "requires a host from ios, macos");
    assert!(rows[0]["checkpoint"].is_null());
    assert!(rows[0]["inputs"].as_array().unwrap().is_empty());
    assert!(rows[1]["failures"].as_array().unwrap().is_empty());
    assert!(rows[2]["failures"][0].is_string());
    assert_eq!(out.findings[0].id, "verify.incomplete");
    assert_eq!(out.findings[1].id, "verify.false");
    assert_eq!(out.findings[0].lost.as_deref(), Some("Nothing ran."));
    assert!(out.findings[0].actual.is_none());
    assert_eq!(out.findings[1].lost.as_deref(), Some("The test failed."));
    let checkpoint = rows[2]["checkpoint"].as_str().unwrap();
    let trace = format!("open / -> checkpoint {checkpoint}");
    assert_eq!(out.findings[1].actual.as_ref(), Some(&trace));
}

#[test]
fn a_hostless_pointer_step_cannot_earn_a_refusal_or_a_press() {
    let dir = card_app(CARD);
    let file = "app.test.contract";
    for (input, kind) in [
        ("at 1 2", "a press at a point"),
        ("modifiers \"Shift+Meta\"", "a modified press"),
        ("modifiers \"Alt\" expect refusal", "a modified press"),
        ("hover", "pointer hover"),
        ("dblclick", "a double click"),
        ("into \"key\"", "a keyed row reveal"),
        ("pinch 1.2", "a pinch"),
        ("wheel 0 40", "wheel input"),
        ("history -1", "browser history navigation"),
        ("mediasession \"play\"", "a media session action"),
        ("drop text \"text\" refused", "a drop"),
        ("dragenter item \"x-exact/id\" \"42\"", "drag entry"),
        ("drag 1 0 then -1 0", "a drag"),
    ] {
        std::fs::write(
            dir.0.join(file),
            format!("test \"pointer\"\n  expect tree has \"title\"\n  tap \"title\" {input}\n"),
        )
        .unwrap();
        let out = exact_test(&dir.0, file);
        let row = &out.result["tests"][0];
        assert_eq!(row["unknown"], format!("line 3 requires a host for {kind}"));
        assert!(row["checkpoint"].is_null());
        assert!(row["inputs"].as_array().unwrap().is_empty());
        assert_eq!(out.findings[0].id, "verify.incomplete");
        assert_eq!(out.findings[0].range.as_ref().unwrap().line, 3);
    }
}

#[test]
fn seeded_pick_delivers_fixture_metadata_only_to_a_live_file_input() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state selected: Picked[] = []
  state live = true
  state log = ""
  action hide(files: Picked[]):
    live = false
  action preview(files: Picked[]):
    log = log + "input "
  action picked(files: Picked[]):
    selected = files
    log = log + "change "
  action cancelled:
    log = log + "cancel"
  view:
    column:
      input aria-label="Photo" type="file" testId="photo-picker"
      input aria-label="Album" type="file" multiple=true accept="image/*" input=preview change=picked cancel=cancelled testId="album"
      input aria-label="Disabled" type="file" disabled=true testId="disabled"
      column display="none":
        input aria-label="Hidden" type="file" testId="hidden"
      input aria-label="Title" testId="title"
      if live:
        input aria-label="Once" type="file" testId="once" input=hide change=picked
"#,
    )
    .unwrap();
    let root = dir.0.join("cases");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("photo.jpg"), [0xff, 0xd8, 0xff, 0xd9]).unwrap();
    std::fs::write(root.join("cover.PNG"), b"cover").unwrap();
    std::fs::write(root.join("empty.jpg"), b"").unwrap();
    std::fs::write(root.join("other.txt"), b"other").unwrap();
    std::fs::write(dir.0.join("outside.jpg"), b"outside").unwrap();
    std::fs::write(
        root.join("photos.test.contract"),
        r#"test "attach":
  pick "photo-picker" "photo.jpg"
  pick "album" "cover.PNG" "photo.jpg"
  expect state log == "input change "
  expect state selected.length == 2
  expect state selected.0.name == "cover.PNG"
  expect state selected.0.type == "image/png"
  expect state selected.1.name == "photo.jpg"
  expect state selected.1.type == "image/jpeg"
  expect state selected.1.size == 4
  expect state selected.1.width == none
  pick "album" cancel
  expect state log == "input change cancel"
  expect state selected.length == 2
  pick "once" "photo.jpg"
  expect state live == false
  expect state log == "input change cancel"
test "missing":
  pick "album" "photo.jpg" "missing.jpg"
test "outside":
  pick "album" "../outside.jpg"
test "wrong kind":
  pick "title" cancel
test "disabled":
  pick "disabled" "photo.jpg"
test "single":
  pick "photo-picker" "cover.PNG" "photo.jpg"
test "hidden":
  pick "hidden" "photo.jpg"
test "empty":
  pick "album" "empty.jpg"
test "unsupported":
  pick "album" "other.txt"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "cases/photos.test.contract");
    let rows = failures(&out);
    assert_eq!(out.text, "9 tests, 8 failed", "{rows:?} {:?}", out.findings);
    assert!(rows[0].1.is_empty(), "{rows:?}");
    for (row, detail) in rows[1..].iter().zip([
        "missing.jpg",
        "../outside.jpg",
        r#""title" needs a visible, enabled file input"#,
        r#""disabled" needs a visible, enabled file input"#,
        r#""photo-picker" requires multiple"#,
        "hidden",
        "empty.jpg",
        "other.txt",
    ]) {
        assert!(row.1[0].contains(detail), "{row:?}");
    }
}

#[test]
fn authored_pick_reopens_without_the_fixture_and_cannot_drive_a_live_session() {
    use exact_engine_api::Engine;
    let dir = Dir::fresh().unwrap();
    let file = dir.0.join("fruit.jpeg");
    std::fs::write(&file, b"photo").unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state name = ""
  action attach(files: Picked[]):
    name = match files.at(0) { case some(x) => x.name, case none => "" }
  view:
    input aria-label="Photo" type="file" change=attach testId="photo"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let tests = parse(
        &dir.0,
        r#"test "attach":
  pick "photo" "fruit.jpeg"
  expect state name == "fruit.jpeg"
"#,
        mode,
    )
    .unwrap();
    let node = run(
        &dir.0,
        crate::built_carrier(),
        &tests[0],
        mode,
        |client, result| {
            assert!(
                result.failures.is_empty() && result.assertions.is_empty(),
                "{result:?}"
            );
            let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                panic!("missing journal")
            };
            assert!(
                turns.iter().any(|turn| {
                    turn.input.to_string() == "pick photo"
                        && turn.handler.to_string().contains("attach")
                }),
                "{turns:?}"
            );
            let after = client.checkpoint();
            std::fs::remove_file(&file).unwrap();
            assert!(matches!(
                call(client, Op::Reopen(after.clone()))?,
                Answer::Url(_)
            ));
            assert_eq!(client.checkpoint(), after);
            assert!(matches!(
                call(client, Op::TestValue("name".into()))?,
                Answer::TestValue(Ok(crate::api::TestValue::Text(name))) if name == "fruit.jpeg"
            ));
            Ok(find(client, "photo")?.unwrap())
        },
    )
    .unwrap()
    .0;
    let mut live = CompileMode::Development.engine(&dir.0).unwrap();
    live.open("/").unwrap();
    assert_eq!(live.post(Event::Pick { node, wire: None }), Verdict::Queued);
    assert_eq!(live.run(), Verdict::AppRefused);
}

#[test]
fn a_step_that_changes_the_surroundings_runs_the_resize_handlers() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Media = { prefersReducedMotion: bool }
component App:
  resource v = exactViewport() as shape Media
  state seen = ""
  state runs = 0
  action sized(width: number, height: number):
    seen = `${width}x${height}`
    runs = runs + 1
  view:
    column width="100%" box-sizing="border-box" padding-left="env(safe-area-inset-left)":
      box resize=sized width="100%" height=(v.prefersReducedMotion ? "3rem" : "2rem")
"#,
    )
    .unwrap();
    let tests = r#"test "rotate after a safe area":
  size 400x800
  prefer safe-area "10 0 0 0"
  expect state seen == "400x34"
  rotate landscapeLeft
  expect state seen == "790x34"
  expect state runs == 2
  rotate landscapeRight
  expect state seen == "800x34"
  expect state runs == 3
test "resize after a safe area":
  size 400x800
  prefer safe-area "0 0 0 20"
  expect state seen == "380x34"
  resize 500x800
  expect state seen == "480x34"
  expect state runs == 2
test "prefer":
  size 400x800
  prefer root-font-size "20px"
  prefer visibility-state visible
  expect state seen == "400x40"
  prefer prefers-reduced-motion reduce
  expect state seen == "400x60"
  prefer pointer coarse
  expect state runs == 2
test "prefer between steps":
  size 400x800
  expect state seen == "400x34"
  prefer root-font-size "20px"
  expect state seen == "400x40"
  prefer prefers-reduced-motion reduce
  expect state seen == "400x60"
  prefer pointer coarse
  expect state runs == 3
"#;
    std::fs::write(dir.0.join("app.test.contract"), tests).unwrap();
    let out = crate::cli::authored_test(&request(&dir.0, "app.test.contract"));
    assert_eq!(out.findings, [], "{}", out.text);
    assert!(out.text.contains("4 tests, 0 failed"), "{}", out.text);
}

#[test]
fn seeded_rotation_commits_the_viewport_and_safe_edges_together() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Bounds = {
  width: number, height: number, keyboardHeight: number,
  safeAreaTop: number, safeAreaRight: number, safeAreaBottom: number, safeAreaLeft: number
}
component App:
  resource v = exactViewport() as shape Bounds
  view:
    column testId="page" padding-left="env(safe-area-inset-left)":
      text `${v.width}x${v.height} ${v.safeAreaTop},${v.safeAreaRight},${v.safeAreaBottom},${v.safeAreaLeft} ${v.keyboardHeight}` testId="bounds"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let tests = parse(
        &dir.0,
        r#"test "phone":
  rotate landscapeLeft
  expect layout "page" width == 844
  rotate landscapeLeft
  expect layout "page" width == 844
  rotate portrait
  expect layout "page" width == 390
test "landscape launch":
  size 800x500
  prefer safe-area "1 2 3 4"
  rotate landscapeLeft
  expect text "bounds" == "800x500 1,2,3,4 0"
  rotate portrait
  expect text "bounds" == "500x800 4,1,2,3 0"
  resize 800x500
  rotate landscapeLeft
  expect text "bounds" == "800x500 1,2,3,4 0"
test "edges":
  prefer safe-area "47 3 34 5"
  size 320x600
  expect text "bounds" == "320x600 47,3,34,5 0"
  keyboard height 100
  rotate landscapeLeft
  expect text "bounds" == "600x320 3,34,5,47 100"
  expect layout "bounds" left == 47
  rotate landscapeRight
  expect layout "page" width == 600
  expect text "bounds" == "600x320 5,47,3,34 100"
  expect layout "bounds" left == 34
  rotate portraitUpsideDown
  expect text "bounds" == "320x600 34,5,47,3 100"
  rotate portrait
  expect text "bounds" == "320x600 47,3,34,5 100"
  resize 400x720
  expect text "bounds" == "400x720 47,3,34,5 100"
  rotate landscapeRight
  reload
  expect text "bounds" == "720x400 5,47,3,34 0"
  prefer safe-area "1 2 3 4"
  rotate portrait
  expect text "bounds" == "400x720 2,3,4,1 0"
test "wrong width":
  rotate landscapeLeft
  expect layout "page" width == 390
"#,
        mode,
    )
    .unwrap();
    for test in tests {
        run(
            &dir.0,
            crate::built_carrier(),
            &test,
            mode,
            |client, result| {
                assert!(result.failures.is_empty(), "{result:?}");
                if test.name == "wrong width" {
                    assert_eq!(result.assertions.len(), 1, "{result:?}");
                    assert!(
                        result.assertions[0].1.contains("measured 844"),
                        "{result:?}"
                    );
                } else {
                    assert!(result.assertions.is_empty(), "{result:?}");
                }
                if test.name == "edges" {
                    let checkpoint = client.checkpoint();
                    assert!(matches!(
                        call(client, Op::Reopen(checkpoint.clone()))?,
                        Answer::Url(_)
                    ));
                    assert_eq!(checkpoint, client.checkpoint());
                    let node = find(client, "bounds")?.unwrap();
                    assert_eq!(read_text(client, node, "bounds")?, "400x720 2,3,4,1 0");
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn rotation_names_the_position_of_the_screen_with_its_size() {
    let screen = r#"type Screen = { orientationType: string, orientationAngle: number, width: number }
component App:
  resource screen = exactViewport() as shape Screen
  view:
    text `${screen.orientationType} ${screen.orientationAngle} ${screen.width}` testId="screen"

"#;
    let test = r#"test "a phone":
  expect text "screen" == "portrait-primary 0 390"
  rotate landscapeLeft
  expect text "screen" == "landscape-primary 90 844"
  rotate landscapeRight
  expect text "screen" == "landscape-secondary 270 844"
  reload
  expect text "screen" == "landscape-secondary 270 844"
  rotate portraitUpsideDown
  expect text "screen" == "portrait-secondary 180 390"
  reload
  expect text "screen" == "portrait-secondary 180 390"
  resize 800x500
  expect text "screen" == "portrait-secondary 180 800"
  rotate portrait
  expect text "screen" == "portrait-primary 0 500"
test "a phone on its side":
  size 844x390
  expect text "screen" == "landscape-primary 90 844"
"#;
    let out = run_inline(&format!("{screen}{test}"));
    assert_eq!(out.text, "2 tests, 0 failed", "{:?}", out.findings);
    // Exchanging the two landscapes fails.
    let swapped = (test.replace("landscapeLeft", "?"))
        .replace("landscapeRight", "landscapeLeft")
        .replace('?', "landscapeRight");
    let out = run_inline(&format!("{screen}{swapped}"));
    assert_eq!(out.text, "2 tests, 1 failed", "{:?}", out.findings);
}

#[test]
fn rotation_on_a_collection_updates_insets_even_at_a_fixed_size() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.json"),
        r#"{"app":{"id":"dev.exact.edges","name":"Edges"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
type Bounds = { safeAreaTop: number, width: number }
component App:
  resource v = exactViewport() as shape Bounds
  view:
    column:
      text `${v.width} ${v.safeAreaTop}` testId="bounds"
      list virtualized=true height=200 estimated-item-height=40:
        for note in notes:
          text note.id
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "half turn":
  prefer safe-area "47 0 34 0"
  rotate portraitUpsideDown
  expect text "bounds" == "390 34"
  rotate landscapeLeft
  expect text "bounds" == "844 0"
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "1 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn rotation_refuses_invalid_insets_before_layout() {
    for value in ["1 2 3", "1 2 3 4 5", "1 -2 3 4", "1 2 NaN 4", "1 2 3 inf"] {
        assert!(insets(value).is_err(), "{value}");
    }
    assert_eq!(insets("47.5 0 34 0").unwrap(), [47.5, 0., 34., 0.]);
}

#[test]
fn authored_duo_postures_drive_segment_layout_across_rotation_and_reload() {
    let out = run_inline(
        r#"type Display = { devicePosture: string, horizontalViewportSegments: number, verticalViewportSegments: number }
component App:
  resource v = exactViewport() as shape Display
  derive book = v.horizontalViewportSegments == 2
  derive laptop = v.verticalViewportSegments == 2
  view:
    column:
      text `${v.devicePosture} ${v.horizontalViewportSegments}x${v.verticalViewportSegments}` testId="status"
      column testId="pane" position="absolute" left=(book ? "env(viewport-segment-left 1 0)" : "0px") top=(laptop ? "env(viewport-segment-top 0 1)" : "0px") right=0 bottom=0:
        text "Reply"

test "fold":
  size 440x680
  prefer safe-area "19 3 12 7"
  fold 0
  expect text "status" == "continuous 1x1"
  expect layout "pane" width == 440
  resize 640x960
  fold 130
  expect layout "pane" top == 480
  prefer hinge "390 24"
  expect text "status" == "folded 1x2"
  expect layout "pane" top == 414
  rotate landscapeLeft
  expect text "status" == "folded 2x1"
  expect layout "pane" left == 414
  rotate portraitUpsideDown
  expect layout "pane" top == 570
  rotate landscapeRight
  expect layout "pane" left == 570
  reload
  expect layout "pane" width == 390
  rotate portrait
  expect layout "pane" top == 414
  fold 180
  expect text "status" == "continuous 1x1"
  expect layout "pane" height == 960

test "square":
  size 600x600
  fold 130
  expect text "status" == "folded 1x2"
  expect layout "pane" top == 300
  rotate landscapeLeft
  expect text "status" == "folded 2x1"
  expect layout "pane" left == 300
  prefer hinge "210 24"
  rotate portraitUpsideDown
  expect layout "pane" top == 390
  reload
  expect layout "pane" top == 390
  rotate landscapeRight
  expect layout "pane" left == 390
  rotate portrait
  expect layout "pane" top == 234
  fold 180
  expect layout "pane" height == 600
  rotate landscapeRight
  reload
  fold 130
  expect layout "pane" left == 390
  expect layout "pane" width == 210
"#,
    );
    assert_eq!(out.text, "2 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn authored_reserved_regions_follow_the_page_at_fixed_bounds() {
    let out = run_inline(
        r#"type Rect = { x: number, y: number, width: number, height: number }
type Margins = { top: number, right: number, bottom: number, left: number }
type Region = { id: number, kind: string, frame: Rect?, active: bool, margins: Margins }
type Box = { regions: Region[]? }
fn describe(r: Region) -> string = match r.frame { case some(f) => `${r.id} ${r.kind} ${r.active} ${f.x} ${f.y} ${f.width} ${f.height} ${r.margins.top} ${r.margins.right} ${r.margins.bottom} ${r.margins.left}`, case none => "missing" }
fn textOf(b: Box) -> string = match b.regions { case some(all) => all.length == 0 ? "empty" : all.map(r => describe(r)).join(";"), case none => "absent" }
fn blocked(b: Box) -> bool = match b.regions { case some(all) => all.filter(r => r.active && r.kind == "occlusion").length > 0, case none => false }
routes nav
  home "/"
type Display = { devicePosture: string, horizontalViewportSegments: number }
component App
  resource v = exactViewport() as shape Display
  resource box = exactGeometry("target") as shape Box
  resource doc = exactGeometry("document") as shape Box
  view
    main width="100%" height="100%"
      text `${v.devicePosture} ${v.horizontalViewportSegments}` testId="folded"
      column testId="safe" position="absolute" top="env(safe-area-inset-top)" width=10 height=10
      text textOf(doc) id="document" testId="doc" position="absolute" top=20
      for page in stack(nav) key=page.id
        column position="absolute" inset=0 testId="owner" navigationKey=`${page.id}`
          column id="target" position="absolute" inset=0
          text textOf(box) testId="result"
          button "Save" position="absolute" right=8 top=(blocked(box) ? 124 : 8) testId="save"

test "camera"
  size 951x669
  prefer safe-area "16 0 12 0"
  prefer hinge "455 40"
  fold 130
  expect text "folded" == "folded 2"
  expect text "result" == "absent"
  prefer reserved-regions.owner "2 occlusion inactive 867 0 84 124"
  expect text "result" == "2 occlusion false 867 0 84 124 0 0 0 0"
  expect layout "save" top == 8
  expect text "folded" == "folded 2"
  expect layout "safe" top == 16
  expect layout "doc" top == 20
  prefer reserved-regions.owner "2 occlusion active 867 0 84 124"
  expect text "result" == "2 occlusion true 867 0 84 124 0 0 0 0"
  expect layout "save" top == 124
  expect text "folded" == "folded 2"
  expect layout "safe" top == 16
  expect layout "doc" top == 20
  expect text "doc" == "absent"
  fold 130
  expect layout "save" top == 124
  prefer reserved-regions.owner "2 occlusion inactive 867 0 84 124"
  expect layout "save" top == 8
  expect text "folded" == "folded 2"
  expect layout "safe" top == 16
  expect layout "doc" top == 20
  prefer reserved-regions.owner empty
  expect text "result" == "empty"
  prefer reserved-regions.owner absent
  expect text "result" == "absent"

test "page follows viewport"
  size 951x669
  prefer reserved-regions.owner empty
  resize 640x960
  expect layout "owner" width == 640
  rotate landscapeLeft
  expect layout "owner" width == 960
  expect layout "owner" height == 640
  fold 130
  expect text "folded" == "folded 2"
  expect text "result" == "empty"

test "page sample after mount"
  prefer reserved-regions.owner "1 division inactive -3 0 8 600 1 2 3 4, 2 occlusion active 867 0 84 124"
  expect text "result" == "1 division false -3 0 8 600 1 2 3 4;2 occlusion true 867 0 84 124 0 0 0 0"
  prefer reserved-regions.owner empty
  reload
  expect text "result" == "empty"
"#,
    );
    assert_eq!(out.text, "3 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn reserved_regions_refuse_duplicate_ids_and_malformed_frames() {
    let out = run_inline(
        r#"routes nav
  home "/"
component App
  view
    main
      for page in stack(nav) key=page.id
        column testId="owner" navigationKey=`${page.id}`
          text "Home"

test "duplicate"
  prefer reserved-regions.owner "2 division inactive 10 0 2 300, 2 occlusion active 10 0 8 20"
test "incomplete"
  prefer reserved-regions.owner "2 occlusion active 10 0 8"
"#,
    );
    assert_eq!(out.text, "2 tests, 2 failed", "{:?}", out.findings);
    for finding in out.findings {
        assert!(
            finding.message.contains("unique positive region IDs"),
            "{finding:?}"
        );
    }
}

#[test]
fn reserved_regions_stay_in_the_detail_pane_until_reload() {
    let out = run_inline(
        r#"type Region = { id: number }
type Box = { regions: Region[]? }
fn count(b: Box) -> string = match b.regions { case some(all) => `${all.length}`, case none => "absent" }
routes nav:
  home "/" split width=320 minWidth=700:
    detail "/detail"
component App:
  resource box = exactGeometry("detailBox") as shape Box
  action showDetail:
    nav = push(nav, "detail")
  view:
    main navigationBack="back" navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            button "Open" press=showDetail testId="open"
        if e.name == "detail":
          column navigationKey=`${e.id}` position="absolute" inset=0 left=120 testId="right-pane2":
            text count(box) id="detailBox" testId="count"

test "right pane"
  size 1000x700
  tap "open"
  expect layout "right-pane2" width == 680
  prefer reserved-regions.right-pane2 "2 occlusion active 0 0 80 40"
  expect layout "right-pane2" width == 680
  expect text "count" == "1"
  resize 1100x700
  expect layout "right-pane2" width == 780
  expect text "count" == "1"

test "reload home"
  size 600x800
  tap "open"
  expect layout "right-pane2" left == 120
  prefer reserved-regions.right-pane2 empty
  expect layout "right-pane2" left == 120
  reload
  expect tree has "open"
  tap "open"
  expect text "count" == "absent"
"#,
    );
    assert_eq!(out.text, "2 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn reserved_regions_require_a_mounted_page() {
    let out = run_inline(
        r#"component App
  view
    main
      text "Home" testId="label"

test "missing"
  prefer reserved-regions.missing empty
test "non-page"
  prefer reserved-regions.label empty
"#,
    );
    assert_eq!(out.text, "2 tests, 2 failed", "{:?}", out.findings);
    for finding in out.findings {
        assert!(
            finding.message.contains("is not a mounted page"),
            "{finding:?}"
        );
    }
}
