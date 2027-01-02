use super::*;

fn compile(dir: &tempfile::TempDir, source: &str) -> Compiled {
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    Compiled::new(&entry).unwrap()
}

fn find(engine: &mut CoreEngine, id: &str) -> u32 {
    match engine.sync(Question::Find { test_id: id.into() }).unwrap() {
        Answered::Node(Some(node)) => node,
        _ => panic!("{id} missing"),
    }
}

#[cfg(debug_assertions)]
#[test]
fn design_edits_reclaim_the_previous_projection_at_commit() {
    let notes = Path::new("../../apps/notes").canonicalize().unwrap();
    let app = Compiled::new(&notes.join("app.contract")).unwrap();
    let original = app.plan().encode();
    let mut engine = CoreEngine::compiled_for_verification(&app, 1).unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let mut reclaims = Vec::new();
    let mut present = |engine: &mut CoreEngine| {
        reclaims.push(engine.table_work().unwrap().commit_reclaims);
        let revision = engine.take_revision().unwrap().unwrap();
        scene.apply(&revision).unwrap();
        let h = revision.header;
        let shown = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
    };

    engine.open("/").unwrap();
    present(&mut engine);
    let work = engine.take_work().pop().unwrap();
    let reply = Reply::Response {
        status: 200,
        headers: Vec::new(),
        body: br#"[{"id":1,"title":"A"}]"#.to_vec(),
    };
    assert_eq!(engine.deliver(&work.capability, reply), Verdict::Accepted);
    present(&mut engine);

    let file = notes.join("app.forma");
    let source = std::fs::read_to_string(&file).unwrap();
    for color in ["#123456", "#772233"] {
        let mut design = contract::CompileSession::new();
        design.set_design_overlay(Some((file.clone(), source.as_str().into())));
        engine
            .replay_design_token(&mut design, "note.ink", color)
            .unwrap();
        present(&mut engine);
        engine.replace_design_plan(&original).unwrap();
        present(&mut engine);
    }
    assert_eq!(reclaims, [0, 5, 6, 7, 8, 9]);
}

#[test]
fn removing_a_dialog_exposes_the_one_below_it_then_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state step = 0
  action open:
    showModal("first")
    showModal("second")
  action advance:
    step = step + 1
  view:
    column:
      button "Open" press=open testId="open"
      button "Save" press=advance testId="page"
      if step < 2:
        dialog id="first" aria-label="First":
          button "Next" press=advance testId="next"
      if step < 1:
        dialog id="second" aria-label="Second":
          button "Remove" press=advance testId="remove"
      else:
        text "Removed" id="second"
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let mut press = |id| {
        let node = find(&mut engine, id);
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        engine.run()
    };
    assert_eq!(press("open"), Verdict::Accepted);
    assert_eq!(press("remove"), Verdict::Accepted);
    assert_eq!(press("page"), Verdict::Dropped);
    assert_eq!(press("next"), Verdict::Accepted);
    assert_eq!(press("page"), Verdict::Accepted);
    assert_eq!(engine.state(&["step".into()]).unwrap(), ["3"]);
}

/// A design edit must leave menu choices available to the hostless runner.
#[test]
fn an_authored_menu_survives_a_design_edit() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    main:
      button "Open" popovertarget="choices" testId="open"
      column id="choices" role="menu" popover="auto":
        button "Pick" press=pick testId="choice"
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "open");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    engine.replace_design_plan(&app.plan().encode()).unwrap();
    let h = engine.take_revision().unwrap().unwrap().header;
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let node = find(&mut engine, "choice");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["picked".into()]).unwrap(), ["true"]);
}

#[test]
fn compiled_engine_reads_screen_state_scene_and_exclusions() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(
        &dir,
        r#"component App
  state count = 0
  state open = false
  action inc
    count = count + 1
    open = true
  view
    column
      text "Count: " + count.toString() testId="label"
      button "Bump" testId="bump" press=inc
      if open
        text "Opened" testId="opened"
"#,
    );
    let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
    engine.open("/").unwrap();
    assert_eq!(engine.screen().unwrap(), ["Count: 0", "Bump"]);
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["0"]);
    assert!(engine.declared(Declaration::Slot, "count").is_some());
    assert!(engine.declared(Declaration::Action, "inc").is_some());
    assert!(engine
        .scene()
        .iter()
        .any(|m| m.test_id.as_deref() == Some("bump")));
    let excluded = engine.excluded("opened").unwrap();
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].kind, "condition");
    assert_eq!(excluded[0].now, "false");
    assert_eq!(excluded[0].reads, ["open"]);

    let bump = find(&mut engine, "bump");
    let turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node: bump }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.screen().unwrap(), ["Count: 1", "Bump", "Opened"]);
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["1"]);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("bump"));
    assert_eq!(detail.handler.as_deref(), Some("inc"));
    assert_eq!(detail.old[0].as_deref(), Some("0"));
    assert!(engine.excluded("opened").unwrap().is_empty());
}

#[test]
fn hostless_engines_record_clipboard_writes_and_url_requests() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state label = "First"
  action copy:
    copyText(label)
    openURL("https://example.org/clip")
    copyText("Second")
  view:
    column:
      video src="https://example.org/clip.mp4" controls=true width=240 height=120
      button "Copy" press=copy testId="copy"
"#,
    );
    let ordinary = exact_core_link::dynamic(exact_core_plan::StyleColumn::Web)
        .with_clipboard_writer(true)
        .admit_on(
            exact_core_plan::AdmissionHost::Portable,
            app.plan(),
            |_, _| {},
        )
        .unwrap();
    assert!(!ordinary.missing.contains_key("command.copyText"));
    for key in ["command.openURL", "value.prop.controls"] {
        assert!(ordinary.missing.contains_key(key), "{key}");
    }
    let refusal = CoreEngine::compiled(&app, 1).err().unwrap();
    assert!(refusal.contains("clipboard.write"), "{refusal}");
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.clip","name":"Clip"},"grants":["clipboard.write"]}"#,
    )
    .unwrap();
    assert_eq!(app.clipboard_writer().unwrap_err(), refusal);
    let app = Compiled::new(&dir.path().join("app.contract")).unwrap();
    for mut engine in [
        CoreEngine::compiled(&app, 1).unwrap(),
        CoreEngine::compiled_for_test(&app, 2, false).unwrap(),
        CoreEngine::compiled_with_accounts(&app, 3).unwrap(),
    ] {
        engine.open("/").unwrap();
        let node = find(&mut engine, "copy");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let mut writes = Vec::new();
        engine.take_clipboard_writes(|text| writes.push(text.to_owned()));
        assert_eq!(writes, ["First", "Second"]);
        engine.take_clipboard_writes(|_| panic!("delivered twice"));
        let url = "https://example.org/clip";
        if cfg!(any(exact_host_appkit, target_os = "ios")) || exact_core_plan::ANDROID_URL_BRIDGE {
            assert_eq!(
                engine.take_host_commands(),
                [HostCommand::OpenUrl(url.into())]
            );
        } else {
            assert_eq!(
                engine.drain_session_commands(),
                [("openURL".into(), vec![exact_plan::Value::str(url)])]
            );
        }
    }
}

#[test]
fn verification_preserves_a_boot_error_after_portable_admission() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(&dir, "component App:\n  view:\n    text \"Diary\"\n");
    let refusal = CoreEngine::compiled_for_verification(&app, 0)
        .err()
        .unwrap();
    assert!(refusal.contains("nonzero identities"), "{refusal}");
    assert!(matches!(app.portable[0].get(), Some(Ok(_))));
    assert!(app.native[0].get().is_none());
}

#[test]
#[cfg(not(any(exact_host_appkit, target_os = "ios")))]
fn preview_cannot_answer_a_url_request_or_present_a_share_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  action go:
    openURL("https://example.org", "status")
    share(text="Clip")
  view:
    button id="status" press=go:
      text "Open"
"#,
    );
    let refusal = CoreEngine::compiled(&app, 1).err().unwrap();
    for call in ["`openURL` (app.contract:3)", "`share` (app.contract:4)"] {
        assert!(refusal.contains(call), "{refusal}");
    }
    assert!(!refusal.contains("command."), "{refusal}");
}

#[test]
fn hostless_engines_carry_a_layout_transition() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column padding=16 gap=8:
      button "Toggle" press=toggle testId="toggle"
      box testId="tile" width=48 height=48 margin-left=(shown ? 0 : 100)
        -exact-layout-transition="320ms ease"
"#,
    );
    let tile = |engine: &CoreEngine| {
        let session = engine.session.as_ref().unwrap();
        let id = session.target("tile").unwrap();
        let row = session.reader().get(id).unwrap();
        let site = session.node_site(id).unwrap().0;
        let duration = session
            .style_reader()
            .paint(site, &row, [0.; 2])
            .and_then(|paint| paint.layout_duration);
        (row.frame()[0], duration)
    };
    let mut engine = CoreEngine::compiled(&app, 1).unwrap();
    engine.open("/").unwrap();
    assert_eq!(tile(&engine), (16., Some(0.32)));
    let node = find(&mut engine, "toggle");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(tile(&engine), (116., Some(0.32)));
}

#[test]
fn hostless_engines_carry_a_gradient_background() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state warm = true
  action flip:
    warm = !warm
  view:
    main width="100%" height="100%":
      column testId="fixed" background-image="linear-gradient(90deg, #c8102e, #1d4ed8)":
        button "Flip" press=flip testId="flip"
      column testId="bound" background-image=(warm ? "linear-gradient(#f97316, #facc15)" : "none"):
        text "Two"
"#,
    );
    let first_stop = |engine: &CoreEngine, name: &str| {
        let session = engine.session.as_ref().unwrap();
        let id = session.target(name).unwrap();
        let row = session.reader().get(id).unwrap();
        let declaration = session.node_site(id).unwrap();
        session
            .style_reader()
            .paint(declaration.0, &row, [0.; 2])
            .and_then(|paint| paint.gradient)
            .map(|fill| fill.ramps[0][0][1])
    };
    let mut engine = CoreEngine::compiled(&app, 1).unwrap();
    engine.open("/").unwrap();
    assert_eq!(first_stop(&engine, "fixed"), Some(0xc8102eff));
    assert_eq!(first_stop(&engine, "bound"), Some(0xf97316ff));
    let node = find(&mut engine, "flip");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(first_stop(&engine, "fixed"), Some(0xc8102eff));
    assert_eq!(first_stop(&engine, "bound"), None);
}

#[test]
fn clipboard_package_writes_share_the_committed_command_order() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    use exact_core_plan::clipboard_identity::PACKAGE_ID;
    let manifest = serde_json::json!({
        "name": "Notes", "app": {"name":"Notes","id":"org.example.notes"},
        "packages": [PACKAGE_ID], "grants": ["clipboard.write"]
    });
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(
        &entry,
        format!(
            r#"use writeText as copy from "{PACKAGE_ID}"

component App:
  state message = "second"
  action save:
    copyText("first")
    copy(text=message)
    copyText("third")
  view:
    button "Copy" press=save testId="copy"
"#
        ),
    )
    .unwrap();
    let app = Compiled::new(&entry).unwrap();
    let links = exact_core_link::emit_uikit(app.plan(), false, false, false, false).unwrap();
    assert!(links.contains("clipboard: Some(exact_core_plan::admit_clipboard::<true>)"));
    let mut other = app.plan().clone();
    assert!(exact_core_plan::clipboard_command(&other, "writeText"));
    let row = other.modules.first_mut().unwrap();
    row.package = row.extension;
    assert!(!exact_core_plan::clipboard_command(&other, "writeText"));
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "copy");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let mut writes = Vec::new();
    engine.take_clipboard_writes(|text| writes.push(text.to_owned()));
    assert_eq!(writes, ["first", "second", "third"]);
    engine.take_clipboard_writes(|_| panic!("delivered twice"));

    let unused = std::fs::read_to_string(&entry)
        .unwrap()
        .replace(" press=save", "");
    std::fs::write(&entry, unused).unwrap();
    let dormant = Compiled::new(&entry).unwrap();
    assert!(!exact_core_plan::clipboard_writer_required(dormant.plan()));
    let links = exact_core_link::emit_uikit(dormant.plan(), false, false, false, false).unwrap();
    assert!(links.contains("clipboard: Some(exact_core_plan::admit_clipboard::<true>)"));
}

const SWITCH: &str = r#"component App:
  state shared = false
  action toggle(next: bool):
    shared = next
  view:
    column:
      input type="checkbox" switch aria-label="Share" checked=shared change=toggle testId="toggle"
"#;

// A session without a host has no picture to copy, so AppKit's rules admit this plan.
#[cfg(exact_host_appkit)]
#[test]
fn copied_elements_keep_the_action_order_and_name_one_mounted_node() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.clip","name":"Clip"},"grants":["clipboard.write"]}"#,
    )
    .unwrap();
    let app = compile(
        &dir,
        r##"component App:
  state rows = ["one"]
  action copy:
    copyText("before")
    copyImage("#chart")
    copyText("after")
  action add:
    rows = ["one", "two"]
  action clear:
    rows = []
  view:
    column:
      button "Copy" press=copy testId="copy"
      button "Add" press=add testId="add"
      button "Clear" press=clear testId="clear"
      for row in rows key=row:
        column id="chart" testId=`chart-${row}` width=10 height=10
"##,
    );
    let mut engine = CoreEngine::compiled(&app, 1).unwrap();
    engine.open("/").unwrap();
    let press = |engine: &mut CoreEngine, id: &str| {
        let node = find(engine, id);
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    };
    let copied = |engine: &mut CoreEngine| {
        press(engine, "copy");
        let mut items = Vec::new();
        engine.take_clipboard_items(|text, node, generation| {
            items.push((text.map(str::to_owned), node, generation));
        });
        engine.take_clipboard_items(|_, _, _| panic!("delivered twice"));
        items
    };
    let text = |value: &str| (Some(value.to_owned()), 0, 0);
    let chart = find(&mut engine, "chart-one");
    let reader = engine.session.as_ref().unwrap().reader();
    let slot = engine.view.numbers.resolve(&reader, chart).unwrap();
    let image = (None, chart, engine.slot_generation(slot).unwrap());
    assert_eq!(copied(&mut engine), [text("before"), image, text("after")]);
    // The ID must name one mounted element.
    for change in ["add", "clear"] {
        press(&mut engine, change);
        assert_eq!(copied(&mut engine), [text("before"), text("after")]);
    }
}

#[test]
fn repeated_control_edits_record_only_the_handlers_that_ran() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state color = "red"
  action choose(value: string):
    color = value
  view:
    column:
      input type="radio" value="red" checked=(color == "red") change=choose aria-label="Red" testId="red"
      input type="radio" value="green" change=choose aria-label="Green" testId="green"
      input type="radio" value="blue" change=choose display="none" aria-label="Blue" testId="blue"
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let red = find(&mut engine, "red");
    let green = find(&mut engine, "green");
    for (event, handler) in [
        (Event::Press { node: red }, None),
        (
            Event::Text {
                node: red,
                text: "red".into(),
            },
            None,
        ),
        (Event::Press { node: green }, Some("choose")),
        // The unbound radio runs choose even when the second assignment changes nothing.
        (Event::Press { node: green }, Some("choose")),
    ] {
        let turn = engine.next_turn_index();
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.detail(turn).unwrap().handler.as_deref(), handler);
    }
    let blue = find(&mut engine, "blue");
    let turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node: blue }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Dropped);
    assert_eq!(engine.detail(turn).unwrap().handler, None);
}

#[test]
fn a_test_presses_a_command_that_only_the_menu_shows() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    let check = |source: &str, presses: &[(&str, Verdict)]| {
        std::fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&entry, "macos");
        let Ok(contract::PortCompiled::Ordinary(plan, map)) = compiled else {
            panic!("the app is not compiled");
        };
        let app = Compiled::mapped(plan, &map, dir.path()).unwrap();
        let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
        engine.open("/").unwrap();
        for (name, verdict) in presses {
            let node = find(&mut engine, name);
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(&engine.run(), verdict, "{name}");
        }
        assert_eq!(engine.state(&["size".into()]).unwrap(), ["2"]);
    };
    check(
        r#"component App:
  state size = 1
  action grow:
    size = size + 1
  view:
    button "Larger" -exact-menu="view only" press=grow testId="grow"
"#,
        &[("grow", Verdict::Accepted)],
    );
    // A hidden part of the page takes its commands away.
    check(
        r#"component App:
  state size = 1
  state open = true
  action grow:
    size = size + 1
  action fold:
    open = false
  view:
    column:
      column display=(open ? "flex" : "none"):
        button "Larger" -exact-menu="view only" press=grow testId="grow"
      button "Fold" press=fold testId="fold"
"#,
        &[
            ("grow", Verdict::Accepted),
            ("fold", Verdict::Accepted),
            ("grow", Verdict::Dropped),
        ],
    );
}

#[test]
fn change_only_switch_press_toggles_and_records_handler_detail() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(&dir, SWITCH);
    let mut engine = if cfg!(exact_native) {
        CoreEngine::compiled_for_test(&compiled, 1, false)
    } else {
        CoreEngine::compiled(&compiled, 1)
    }
    .unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "toggle");
    let turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("toggle"));
    assert_eq!(detail.handler.as_deref(), Some("toggle"));

    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["false"]);
}

#[cfg(exact_native)]
#[test]
fn change_only_switch_press_does_not_toggle_back_under_exact_native() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(&dir, SWITCH);
    let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
    let identity = engine.shown_identity();
    engine.open("/").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let sync_scene = |engine: &mut CoreEngine, scene: &mut exact_scene::Snapshot| {
        if let Some(rev) = engine.take_revision().unwrap() {
            scene.apply(&rev).unwrap();
            assert_eq!(
                engine.acknowledge(Acknowledgement::new(
                    rev.header.session,
                    rev.header.revision,
                    rev.header.generation,
                )),
                Verdict::Accepted
            );
        }
    };
    sync_scene(&mut engine, &mut scene);
    let node = find(&mut engine, "toggle");
    let generation = scene.item(node).expect("switch in scene").node.generation;
    let target = Target::new(scene.header.revision, node, generation);
    // UIKit `UISwitch` fires `.valueChanged` (`ControlInput`/`ControlChange`) and then
    // `.touchUpInside` (`Event::Shown { Press }`). The trailing press must not flip it back.
    for kind in [
        exact_scene::NativeEvent::ControlInput,
        exact_scene::NativeEvent::ControlChange,
    ] {
        assert_eq!(
            engine.post_shown(
                identity,
                target.revision,
                target.generation,
                ShownInput::from(Event::Native {
                    target,
                    kind,
                    value: "true".into(),
                    request: 0,
                }),
            ),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_scene(&mut engine, &mut scene);
    }
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);

    let turn = engine.next_turn_index();
    assert_eq!(
        engine.post_shown(
            identity,
            scene.header.revision,
            scene.item(node).unwrap().node.generation,
            ShownInput::from(Event::Press { node }),
        ),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Dropped);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    assert_eq!(engine.detail(turn).unwrap().handler, None);

    let direct_turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Dropped);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    assert_eq!(engine.detail(direct_turn).unwrap().handler, None);
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn native_toggle_records_the_popover_handler() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(
        &entry,
        r#"component App:
  state visible = false
  action changed(e: ToggleEvent):
    visible = e.newState == "open"
  view:
    column:
      column id="options" popover="auto" toggle=changed testId="options":
        text "Options"
      text (visible ? "Open" : "Closed")
"#,
    )
    .unwrap();
    let mut engine = CoreEngine::from_app(&entry, 1).unwrap();
    engine.open("/").unwrap();
    let revision = engine.take_revision().unwrap().unwrap();
    let h = revision.header;
    let mut scene = exact_scene::Snapshot::default();
    scene.apply(&revision).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
        test_id: "options".into(),
    }) else {
        panic!("missing popover");
    };
    let generation = scene.item(node).unwrap().node.generation;
    let turn = engine.next_turn_index();
    let identity = engine.shown_identity();
    let event = Event::Native {
        target: Target::new(h.revision, node, generation),
        kind: exact_scene::NativeEvent::Toggle,
        value: "closed,open".into(),
        request: 0,
    };
    assert_eq!(
        engine.post_shown(identity, h.revision, generation, event),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("options"));
    assert_eq!(detail.handler.as_deref(), Some("changed"));
    assert_eq!(engine.state(&["visible".into()]).unwrap(), ["true"]);
}

#[cfg(exact_native)]
#[test]
fn a_design_edit_keeps_what_it_knows_about_a_password() {
    use crate::input::fields::tests::{Fields, SIGN_IN};
    let mut fields = Fields::open(SIGN_IN);
    assert_eq!(fields.edit("field", "sample secret"), Verdict::Accepted);
    let plan = fields.engine.plan().encode();
    fields.engine.replace_design_plan(&plan).unwrap();
    fields.present();
    fields.press("send");
    let turn = fields.engine.latest_turn().unwrap();
    let old = &fields.engine.detail(turn.index).unwrap().old;
    let record = format!("{turn:?} {old:?}");
    assert!(!record.contains("secret"), "{record}");
}

#[test]
fn enabling_a_field_does_not_restore_its_previous_focus() {
    let app = compile(
        &tempfile::tempdir().unwrap(),
        r#"component App:
  state locked = false
  state visits = 0
  action toggle:
    locked = !locked
  action enter:
    visits = visits + 1
  view:
    column:
      input aria-label="Name" testId="name" autofocus=true focus=enter disabled=locked
      button "Toggle" testId="toggle" press=toggle retainFocus=true
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let field = find(&mut engine, "name");
    let toggle = find(&mut engine, "toggle");
    assert_eq!(engine.authored_focus(), Some(field));
    for (node, focused) in [(toggle, None), (toggle, None), (field, Some(field))] {
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.authored_focus(), focused);
    }
    assert_eq!(engine.state(&["visits".into()]).unwrap(), ["2"]);
}

#[cfg(exact_native)]
#[test]
fn a_password_replaced_by_autofocus_stays_out_of_the_first_record() {
    let source = r#"component App:
  state draft = "stored secret"
  action edit(value: string):
    draft = value
  action replace:
    draft = "next secret"
  view:
    column:
      input type="password" value=draft input=edit focus=replace autofocus=true aria-label="Password" testId="field"
"#;
    let app = compile(&tempfile::tempdir().unwrap(), source);
    let mut engine = CoreEngine::compiled_for_test(&app, 7, false).unwrap();
    engine.open("/").unwrap();
    assert_eq!(
        engine.state(&["draft".into()]).unwrap(),
        ["\"next secret\""]
    );
    let record = format!("{:?}", engine.turns(0));
    assert!(!record.contains("secret"), "{record}");
}

#[test]
fn a_live_scroll_arms_new_rows_at_the_turn_sample() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  view:
    list virtualized=true width=160 height=96 estimated-item-height=24 testId="port":
      for id in range(100) key=id:
        Avatar(id=id)
component Avatar(id: number):
  state late = false
  task fallback mount:
    after(600, show)
  action show:
    late = true
  view:
    text (late ? "late" : "early") height=24 testId=`row-${id}`
"#,
    )
    .unwrap();
    let mut h = Host::new(&plan);
    h.engine.open("/").unwrap();
    assert!(h.apply(&Op::Present).starts_with("taken"));
    assert_eq!(h.engine.deadline().unwrap().at_ms, 600.);
    h.engine.live_clock(Box::new(|| 300.));
    assert_eq!(h.apply(&Op::Scroll("port")), "(Queued, Accepted)");
    h.node("row-99");
    assert_eq!(h.engine.deadline().unwrap().at_ms, 900.);
}

#[test]
fn row_timer_limit_names_the_task_and_its_instances() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  view:
    column:
      for id in range(1) key=id:
        Avatar()
      view id="tip" popover="manual":
        for id in range(5000) key=id:
          Avatar()
component Avatar:
  state late = false
  task fallback mount:
    after(600, show)
  action show:
    late = true
  view:
    text "row"
"#,
    );
    let mut engine = CoreEngine::compiled(&app, 1).unwrap();
    engine.open("/").unwrap();
    assert_eq!(engine.session.as_ref().unwrap().armed_timers().len(), 5001);
    let error = engine.test_clock(TestClock::Advance(600.)).unwrap_err();
    assert!(
        error.contains("4096")
            && error.contains("Avatar.fallback")
            && error.contains("5001 mounted instances"),
        "{error}"
    );
}

/// A virtualized list that starts at its end needs no host in a test, so an app that also
/// hides something keeps the strict admission.
#[test]
fn an_app_that_hides_something_beside_a_list_ignores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  derive ids = ["a"]
  view:
    column:
      text "x" visibility="hidden"
      list virtualized=true height=200 estimated-item-height=20 scroll-start="end":
        for id in ids key=id:
          text id
"#,
    );
    let engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    assert!(engine.admitted.links().authored());
    assert!(matches!(app.portable[3].get(), Some(Ok(_))));
    assert!(app.portable[4].get().is_none());
}

#[test]
fn an_app_without_state_hides_what_it_hides() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  view:
    column visibility="hidden":
      text "hidden"
      text "shown" visibility="visible"
      text "unset" visibility="unset"
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let reader = engine.session.as_ref().unwrap().reader();
    let texts = (0..reader.len()).filter_map(|i| reader.node_at(i));
    let seen: Vec<_> = texts
        .filter(|row| !row.text.with_str(str::is_empty))
        .map(|row| {
            (
                row.text.with_str(str::to_owned),
                !engine.unseen(&reader, row.id),
            )
        })
        .collect();
    let expected = [("hidden", false), ("shown", true), ("unset", false)];
    assert_eq!(seen, expected.map(|(text, shows)| (text.to_owned(), shows)));
}

#[test]
fn a_reply_past_the_step_limit_names_the_derive_and_its_line_once() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(
        &dir,
        r#"type Catch = { id: string, boat: string }

source loadCatches() -> Catch[]:
  url "https://api.example.com/catches"

component App:
  resource catches = loadCatches() as shape Catch[] else empty()
  derive twins = catches.filter(c => catches.filter(d => d.boat == c.boat).length > 1)
  action again():
    refresh catches
  view:
    column:
      text `${twins.length}`
      button "Again" press=again testId="again"
      Boats(catches=catches)

component Boats(catches: Catch[]):
  derive twins = catches.length
  view:
    text `${twins}`
"#,
    );
    let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
    engine.open("/").unwrap();
    let mut logged = Vec::new();
    for _ in 0..2 {
        let work = engine.take_work().pop().unwrap();
        let rows = (0..300).map(|i| format!(r#"{{"id":"c{i}","boat":"A"}}"#));
        let reply = Reply::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: format!("[{}]", Vec::from_iter(rows).join(",")).into_bytes(),
        };
        let turn = engine.next_turn_index();
        assert_eq!(
            engine.deliver(&work.capability, reply),
            Verdict::CommitRefused
        );
        let refusal = engine.detail(turn).unwrap().refusal.clone().unwrap();
        assert!(refusal.ends_with("app.contract:8:3)"), "{refusal}");
        let shown = engine.turn_error(Verdict::CommitRefused);
        assert!(
            shown.starts_with("turn CommitRefused. derive `twins` refused because "),
            "{shown}"
        );
        logged.extend(std::iter::from_fn(|| engine.next_limit()).take(2));
        let node = find(&mut engine, "again");
        engine.post(Event::Press { node });
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(
        logged[0].contains("twins") && logged[0].contains("65,536 list steps"),
        "{logged:?}"
    );
}

#[test]
fn a_live_session_finds_the_element_of_the_open_tab() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(
        &entry,
        r#"routes nav:
  tab first "/" First
  tab second "/second" Second
  notfound render=build

component App:
  action openSecond:
    nav = select(nav, "second")
  view:
    column:
      outlet
      button "Second" press=openSecond testId="open"

component First:
  view:
    column:
      text "First" testId="page"
      text "Only here" testId="only"

component Second:
  view:
    text "Second" testId="page"
"#,
    )
    .unwrap();
    let mut engine = CoreEngine::from_app(&entry, 1).unwrap();
    engine.open("/").unwrap();
    let first = find(&mut engine, "page");
    let only = find(&mut engine, "only");
    let node = find(&mut engine, "open");
    engine.post(Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    let second = find(&mut engine, "page");
    assert_ne!(second, first);
    assert_eq!(engine.texts(second).unwrap(), ["Second"]);
    assert_eq!(
        find(&mut engine, "only"),
        only,
        "a hidden element is still found"
    );
}

#[test]
fn a_fault_of_the_engine_says_that_it_is_not_the_apps() {
    use exact_core_plan::{ActionError, ReadSite, Trap};
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(
        &dir,
        "source one() -> string:\n  url \"https://notes.example/one\"\ncomponent App:\n  resource note = one()\n  view:\n    text note\n",
    );
    let trap = Trap::Malformed { pc: 0 }.at(ReadSite::Resource(0));
    let refusal = crate::refusal::ActionRefusal::new(None, ActionError::Trap(trap), false);
    assert_eq!(
        refusal.message(compiled.plan()),
        "resource `note` refused because Malformed { pc: 0 }. This is a fault in Exact, not in the app: report it"
    );
}

#[test]
fn notification_click_records_the_root_handler() {
    use exact_plan::Value;
    let dir = Path::new("../../modules/packages/notifications/tests/clicks");
    let entry = dir.join("app.contract");
    let contract::PortCompiled::Ordinary(plan, map) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let app = Compiled::mapped(plan, &map, dir).unwrap();
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let turn = engine.next_turn_index();
    let package = app.plan().str(app.plan().module_events[0].package);
    let verdict = engine.module_activation(package, "notificationclick", |_, _| {
        Some(Value::Record(
            ["", "At the gate", "{}", "gate", "", "Visitor"]
                .map(Value::str)
                .into(),
        ))
    });
    assert_eq!(verdict, Verdict::Accepted);
    assert_eq!(
        engine.detail(turn).unwrap().handler.as_deref(),
        Some("receive")
    );
}

#[test]
fn appending_needs_an_authored_test() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state note = "a"
  view:
    input bind=note aria-label="Note" testId="note"
"#,
    );
    let mut engine = CoreEngine::compiled_for_verification(&app, 1).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "note");
    let text = "b".to_string();
    assert_eq!(engine.post(Event::Append { node, text }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::AppRefused);
}
