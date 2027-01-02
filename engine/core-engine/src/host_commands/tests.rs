use super::*;

#[test]
fn page_zoom_bounds_and_menu_steps_preserve_custom_factors() {
    for (value, expected) in [
        (f64::MIN_POSITIVE, 0.25),
        (0.75, 0.75),
        (1.0, 1.0),
        (1.25, 1.25),
        (1. + 9e-10, 1.),
        (1. - 2e-9, 1. - 2e-9),
        (1.15 - 1e-12, 1.15),
        (f64::MAX, 5.0),
    ] {
        assert_eq!(f64::from_bits(page_zoom(value)), expected);
    }
    for invalid in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(f64::from_bits(page_zoom(invalid)).is_nan());
    }
}

#[test]
fn only_sharing_requires_a_unique_command_target() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App
  view
    column
      button id="shared" testId="first"
        text "First"
      button id="shared" testId="second"
        text "Second"
      image "symbol:star" id="anchor" testId="anchor"
      for i in range(64) key=i
        text `Choice ${i}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    let position = RevealPosition::Align {
        block: 0,
        inline: 0,
        smooth: false,
    };
    let first = host.node("first");
    let anchor = host.node("anchor");
    let share = |id: &str, preview: Option<&str>| {
        HostCommand::Share(Some(Box::new(ShareRequest {
            origin: None,
            title: String::new(),
            text: "item".into(),
            url: None,
            pictures: vec![id.into()],
            paths: vec![],
            html: "<b>item</b>".into(),
            preview: preview.map(str::to_owned),
        })))
    };
    let name = |id| ElementName::new(id, &[]);
    host.engine.window.pending_host_commands.extend([
        HostCommand::Focus(name("shared")),
        Reveal(RevealTarget::Element(name("shared")), position),
        share("shared", None),
        share("anchor", Some("shared")),
        share("anchor", Some("absent")),
        share("anchor", None),
        share("anchor", Some("anchor")),
    ]);
    #[cfg(debug_assertions)]
    let reads = |h: &Host| {
        h.engine
            .session
            .as_ref()
            .unwrap()
            .core()
            .counters()
            .reader_row_reads
    };
    #[cfg(debug_assertions)]
    let before = reads(&host);
    let commands = host.engine.take_host_commands();
    #[cfg(debug_assertions)]
    assert!(reads(&host) - before < 32, "looked up unrelated rows");
    assert_eq!(commands.len(), 7);
    assert_eq!(commands[0], HostCommand::Focus(first));
    assert_eq!(commands[1], Reveal(first, position));
    // A picture or a preview without one element of its own refuses the whole request.
    assert!(commands[2..5]
        .iter()
        .all(|c| *c == HostCommand::Share(None)));
    for (command, preview) in [(&commands[5], None), (&commands[6], Some(anchor))] {
        assert!(
            matches!(command, HostCommand::Share(Some(item)) if item.pictures == [anchor] && item.html == "<b>item</b>" && item.preview == preview)
        );
    }
}

#[test]
fn a_row_focuses_its_own_element_in_a_shared_body() {
    use crate::failure_tests::{Host, Op};
    let source = r#"component App:
  action go:
    focus("field")
  view:
    column:
      for row in ["one", "two"] key=row:
        column:
          button "Go" press=go testId=`go-${row}`
          Entry(name=`${row}-other`, id="other")
          Entry(name=row, id="field")
component Entry(name: string, id: string):
  view:
    button id=id testId=name appearance="none":
      text name
"#;
    for (tier, shared) in [
        (contract::ComponentTier::Frames, 2),
        (contract::ComponentTier::Inline, 0),
    ] {
        let plan = contract::compile_at_tier(source, tier).unwrap();
        assert_eq!(plan.component_uses.len(), shared);
        let mut host = Host::new(&plan);
        host.apply(&Op::Open("/"));
        host.apply(&Op::Present);
        for (go, row) in [("go-two", "two"), ("go-one", "one")] {
            let target = host.node(row);
            host.apply(&Op::Press(go));
            assert_eq!(
                host.engine.take_host_commands(),
                [HostCommand::Focus(target)],
                "{row}"
            );
        }
    }
}

#[test]
fn a_share_keeps_paths_between_their_pictures() {
    let files = |path: &str| {
        let none = || Value::Option(None);
        let list = ["#first", path, "#second"].map(Value::str);
        share(
            &[none(), Value::str("CSV"), none(), Value::list(list.into())],
            None,
        )
    };
    for bad in [
        "",
        "#",
        "file:///words.csv",
        "/data/words.csv",
        "app:/data/x\0y",
    ] {
        assert!(files(bad).is_none(), "{bad:?}");
    }
    let request = files("app:/data/words.csv").unwrap();
    assert_eq!(request.pictures, ["first", "second"]);
    assert_eq!(request.paths, [(1, "app:/data/words.csv".to_owned())]);

    let path = |bytes: usize| format!("app:/data/{}", "a".repeat(bytes - "app:/data/".len()));
    assert!(files(&path(4096)).is_some());
    assert!(files(&path(4097)).is_none());
    let copies = |count| {
        let none = || Value::Option(None);
        let list = vec![Value::str("app:/data/words.csv"); count];
        share(&[none(), none(), none(), Value::list(list.into())], None)
    };
    assert_eq!(copies(20).unwrap().paths.len(), 20);
    assert!(copies(21).is_none());
}

#[test]
fn a_share_reads_its_preview_from_one_element_reference() {
    let request = |preview: Option<Value>| {
        let none = || Value::Option(None);
        let mut args = vec![none(), Value::str("item"), none(), none(), none()];
        args.extend(preview);
        super::share(&args, None)
    };
    assert_eq!(request(None).unwrap().preview, None);
    let named = request(Some(Value::str("#chart"))).unwrap();
    assert_eq!(named.preview.as_deref(), Some("chart"));
    assert!(named.pictures.is_empty() && named.html.is_empty());
    for refused in ["", "#", "chart", "app:/chart.png"] {
        assert!(request(Some(Value::str(refused))).is_none(), "{refused:?}");
    }
}

#[test]
fn seeded_text_export_checks_the_overload_name_and_utf8_byte_limit() {
    let export = |name: &str, body: &str| {
        text_export(&[
            Value::str("copy"),
            Value::Option(None),
            Value::str(name),
            Value::str(body),
        ])
    };
    let full = "🍵".repeat(16 * 1024);
    for name in ["Tea.tsv", "Read.md", "Tea.TXT", "茶.json"] {
        let result = export(name, &full).unwrap();
        assert_eq!(result.0, format!("{name}\0copy"));
        assert_eq!(result.1.as_bytes(), full.as_bytes());
    }
    for bad in [
        "dir/name.txt",
        "app:/a.md",
        ".tsv",
        "a\0.txt",
        "a.pdf",
        "file",
        "a\\b.md",
        "playlist.m3u8",
    ] {
        assert!(export(bad, "x").is_none(), "{bad:?}");
    }
    assert!(export("Tea.txt", "").is_some());
    assert!(export("Tea.txt", "x\0y").is_none());
    assert!(export("Tea.txt", &(full + "!")).is_none());
    assert!(text_export(&[
        Value::str("copy"),
        Value::str("app:/a.md"),
        Value::str("a.md"),
        Value::str("data")
    ])
    .is_none());
}

#[cfg(not(exact_host_appkit))]
mod modal_blur {
    use super::*;
    use crate::failure_tests::{Host, Op};
    #[cfg(exact_native)]
    use exact_engine_api::DialogCommands;

    #[test]
    fn a_timer_cannot_use_a_press_to_open_another_picker() {
        let mut host = open("showPicker(\"clock\")\n    showPicker(\"clock\")\n    blur()");
        let target = host.node("clock");
        let opener = host.node("open");
        let generation = host.scene.item(opener).unwrap().node.generation;
        host.apply(&Op::Press("open"));
        assert_eq!(
            settled(&mut host),
            [
                ShowPicker {
                    id: target,
                    opener: [opener, generation],
                    file_only: false
                },
                Blur
            ]
        );
        assert_eq!(host.engine.clock_due(Some(16.)), Some(Verdict::Accepted));
        assert_eq!(settled(&mut host), [Blur]);
    }

    #[test]
    fn a_file_picker_needs_an_unspent_activation_within_five_seconds() {
        for delay in [4999, 5000, 10000] {
            let mut host = open_after(r#"showPicker("files")"#, delay);
            let target = host.node("files");
            let opener = host.node("prime");
            let generation = host.scene.item(opener).unwrap().node.generation;
            host.apply(&Op::Press("prime"));
            assert_eq!(settled(&mut host), [Blur]);
            assert_eq!(
                host.engine.clock_due(Some(delay as f64)),
                Some(Verdict::Accepted)
            );
            let commands = settled(&mut host);
            if delay < 5000 {
                assert_eq!(
                    commands,
                    [ShowPicker {
                        id: target,
                        opener: [opener, generation],
                        file_only: true
                    }]
                );
            } else {
                assert!(commands.is_empty());
            }
        }
    }

    #[test]
    fn a_captured_key_expires_even_when_the_session_clock_stops() {
        for idle in [false, true] {
            let mut host = open(r#"showPicker("files")"#);
            let query = host.engine.command_targets()["query"].slot;
            host.engine
                .collect_host_commands(Some((query, exact_plan::EventKind::Keycapture)));
            if idle {
                host.engine.window.picker.as_mut().unwrap().received -=
                    std::time::Duration::from_secs(5);
            }
            assert_eq!(host.engine.clock_due(Some(16.)), Some(Verdict::Accepted));
            let commands = settled(&mut host);
            assert_eq!(
                matches!(
                    &commands[..],
                    [ShowPicker {
                        file_only: true,
                        ..
                    }]
                ),
                !idle
            );
        }
    }

    #[test]
    #[cfg(any(exact_native, exact_engine_development))]
    fn escape_is_no_press_and_can_use_an_earlier_one() {
        for pressed in [false, true] {
            let mut host = open(r#"showPicker("files")"#);
            if pressed {
                host.apply(&Op::Press("prime"));
                assert_eq!(settled(&mut host), [Blur]);
            }
            let query = host.engine.command_targets()["query"].slot;
            let escape = ("Escape".to_owned(), exact_plan::Value::NONE);
            let heard = exact_plan::EventKind::Key;
            let verdict = host
                .engine
                .deliver_key(query, heard, escape, &mut Vec::new());
            assert_eq!(verdict, Verdict::Accepted);
            assert_eq!(settled(&mut host).len(), usize::from(pressed));
        }
    }

    #[test]
    fn only_an_eligible_picker_spends_the_activation() {
        for (button, first) in [("open", "missing"), ("open", "locked"), ("prime", "clock")] {
            let mut host = open(&format!(
                "showPicker(requested ? \"files\" : \"{first}\")\n    showPicker(\"files\")"
            ));
            let file = host.node("files");
            host.apply(&Op::Press(button));
            if button == "prime" {
                assert_eq!(settled(&mut host), [Blur]);
                assert_eq!(host.engine.clock_due(Some(16.)), Some(Verdict::Accepted));
            }
            let commands = settled(&mut host);
            assert!(
                matches!(&commands[..], [ShowPicker { id, .. }] if *id == file),
                "{first}: {commands:?}"
            );
        }
    }

    /// The commands of a turn that changes nothing the host shows.
    fn settled(host: &mut Host) -> Vec<HostCommand> {
        assert!(host.engine.take_revision().unwrap().is_none());
        host.engine.take_host_commands()
    }

    fn open(action: &str) -> Host {
        open_after(action, 16)
    }

    fn open_after(action: &str, delay: u32) -> Host {
        let plan = contract::compile(&format!(
            r#"source fetch() -> number:
  url "https://data.example/value"

component App:
  state requested = false
  resource value = fetch() when requested as shape number else empty()
  task ready when current(value):
    after(1, pick)
  action load:
    requested = true
  mutation result as shape number then pick
  action request:
    send result = fetch()
  action pick:
    {action}
  action typed(key: string):
    {action}
  action prime:
    blur()
  task later mount:
    after({delay}, pick)
  view:
    column:
      button "Prime" testId="prime" press=prime
      input id="locked" type="file" disabled=true aria-label="Locked"
      input id="files" type="file" display="none" aria-label="Documents" testId="files"
      input id="query" keydown=typed aria-label="Query" testId="query"
      input type="time" id="clock" testId="clock" aria-label="Time"
      button "Open" testId="open" press=pick
      button "Load" testId="load" press=load
      button "Request" testId="request" press=request
      dialog id="pick" testId="pick":
        text "Pick"
"#
        ))
        .unwrap();
        let mut inputs = crate::failure_tests::test_host(Viewport {
            width: 320.,
            height: 640.,
            font: 16.,
        });
        inputs.column = exact_core_plan::StyleColumn::Ios;
        let mut links = exact_core_link::dynamic(inputs.column);
        links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
        let mut host = Host {
            engine: CoreEngine::selected(&plan, 1, inputs, links).unwrap(),
            scene: Default::default(),
            last: None,
        };
        #[cfg(exact_native)]
        assert_eq!(
            host.engine.select_dialog_commands().unwrap(),
            action.contains("showModal(")
        );
        host.engine.open("/").unwrap();
        #[cfg(not(exact_native))]
        host.engine
            .session
            .as_mut()
            .unwrap()
            .select_dialog_commands(&links);
        assert!(host.apply(&Op::Present).starts_with("taken"));
        host
    }

    #[cfg(exact_native)]
    fn commands(host: &mut Host) -> Vec<HostCommand> {
        let target = host.node("pick");
        let h = host
            .engine
            .take_revision()
            .unwrap()
            .expect("modal frame")
            .header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        let dialogs = host.engine.acknowledge_dialogs(ack).unwrap();
        assert_eq!(dialogs.len(), 1);
        assert_eq!(dialogs[0].target, target);
        host.engine.take_acknowledged_host_commands(ack)
    }

    #[cfg(not(exact_native))]
    fn commands(host: &mut Host) -> Vec<HostCommand> {
        host.engine.take_host_commands()
    }

    const PICK: &str = "blur()\n    showModal(\"pick\")";

    #[test]
    fn timer() {
        let mut host = open(PICK);
        assert_eq!(host.engine.clock_due(Some(16.)), Some(Verdict::Accepted));
        let target = host.node("pick");
        assert_eq!(commands(&mut host), [BlurBeforeModal(target)]);
    }

    #[test]
    fn reply() {
        for button in ["request", "load"] {
            let mut host = open(PICK);
            host.apply(&Op::Press(button));
            let work = host.engine.take_work();
            assert_eq!(work.len(), 1);
            assert_eq!(
                host.engine.deliver(
                    &work[0].capability,
                    Reply::Response {
                        status: 200,
                        headers: vec![],
                        body: b"1".to_vec(),
                    }
                ),
                Verdict::Accepted
            );
            if button == "load" {
                assert_eq!(host.engine.clock_due(Some(1.)), Some(Verdict::Accepted));
            }
            let target = host.node("pick");
            assert_eq!(commands(&mut host), [BlurBeforeModal(target)]);
        }
    }

    #[test]
    fn press_pairs_only_the_last_blur_before_the_modal() {
        let mut host = open("blur()\n    blur()\n    showModal(\"pick\")\n    blur()");
        host.apply(&Op::Press("open"));
        let target = host.node("pick");
        assert_eq!(commands(&mut host), [Blur, BlurBeforeModal(target), Blur]);
    }

    #[test]
    fn window_focus_and_selection_do_not_refocus_a_blurred_editor() {
        for call in ["focus()", r#"setSelectionRange("query", 0, 1)"#] {
            let mut host = open(&format!("blur()\n    {call}\n    showModal(\"pick\")"));
            host.apply(&Op::Press("open"));
            let target = host.node("pick");
            let result = commands(&mut host);
            assert_eq!(result[0], BlurBeforeModal(target), "{call}: {result:?}");
        }
    }

    #[test]
    fn intervening_editor_command() {
        for call in [
            r#"focus("query")"#,
            r#"selectText("query")"#,
            r#"setRangeText("query", "x")"#,
        ] {
            let mut host = open(&format!("blur()\n    {call}\n    showModal(\"pick\")"));
            host.apply(&Op::Press("open"));
            let result = commands(&mut host);
            assert_eq!(result[0], Blur, "{call}: {result:?}");
            assert_eq!(result.len(), 2);
        }
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn appkit_passes_over_a_picker_that_is_no_file_input() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  action pick:
    showPicker("clock")
    showPicker("files")
  view:
    column:
      input id="clock" type="time" aria-label="Time" testId="clock"
      input id="files" type="file" aria-label="Documents" testId="files"
      button "Open" press=pick testId="open"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    let target = host.node("files");
    host.apply(&Op::Press("open"));
    assert!(host.engine.take_revision().unwrap().is_none());
    let commands = host.engine.take_host_commands();
    assert!(
        matches!(&commands[..], [ShowPicker { id, .. }] if *id == target),
        "{commands:?}"
    );
}

#[test]
fn local_id_focuses_back_from_the_second_entry() {
    use crate::failure_tests::{Host, Op};
    let source = r#"component App:
  view:
    column:
      Entry(title="Front")
      Entry(title="Back")

component Entry(title: string):
  derive fieldID = localId("field")
  action edit:
    focus(fieldID)
  view:
    column:
      input id=fieldID aria-label=title testId=title
      button "Edit" press=edit testId=`edit${title}`
"#;
    for (id, target) in [("\"field\"", "Front"), ("localId(\"field\")", "Back")] {
        let plan = contract::compile(&source.replace("localId(\"field\")", id)).unwrap();
        let mut host = Host::new(&plan);
        host.apply(&Op::Open("/"));
        host.apply(&Op::Present);
        let field = host.node(target);
        host.apply(&Op::Press("editBack"));
        assert_eq!(
            host.engine.take_host_commands(),
            [HostCommand::Focus(field)]
        );
    }
}

#[test]
fn local_id_follows_the_mounted_row_and_expires_on_removal() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state rows = ["a", "b"]
  action swap:
    rows = ["b", "a"]
  action remove:
    rows = ["a"]
  view:
    column:
      button "Swap" press=swap testId="swap"
      for row in rows key=row:
        Entry(tag=row, remove=remove)

component Entry(tag: string, remove: action()):
  derive fieldID = localId("field")
  action edit:
    focus(fieldID)
  action discard:
    remove()
    focus(fieldID)
  view:
    column:
      input id=fieldID aria-label="Same" testId=tag
      button "Edit" press=edit testId=`edit${tag}`
      button "Discard" press=discard testId=`discard${tag}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    let b = host.node("b");
    for button in ["swap", "discardb"] {
        host.apply(&Op::Press("editb"));
        assert_eq!(host.engine.take_host_commands(), [HostCommand::Focus(b)]);
        host.apply(&Op::Press(button));
        host.apply(&Op::Present);
        assert!(host.engine.take_host_commands().is_empty());
    }
    host.apply(&Op::Press("edita"));
    assert_eq!(
        host.engine.take_host_commands(),
        [HostCommand::Focus(host.node("a"))]
    );
}

#[test]
fn local_id_follows_each_slot_yield() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      Pair(tag="front"):
        Entry()
      Pair(tag="back"):
        Entry()

component Pair(tag: string):
  slot
  view:
    column testId=tag:
      for row in ["a", "b"] key=row:
        for row in [1] key=row:
          children
          children

component Entry:
  derive fieldID = localId("field")
  action edit:
    focus(fieldID)
  view:
    column:
      input id=fieldID aria-label="Same"
      button "Edit" press=edit
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    for name in ["front", "back"] {
        let pair = host.node(name);
        let entries = host.scene.item(pair).unwrap().children.clone();
        assert_eq!(entries.len(), 4);
        for entry in entries {
            let controls = &host.scene.item(entry).unwrap().children;
            let (field, edit) = (controls[0], controls[1]);
            host.apply(&Op::PressNode(edit));
            assert_eq!(
                host.engine.take_host_commands(),
                [HostCommand::Focus(field)]
            );
        }
    }
}

#[test]
fn local_id_distinguishes_equal_keys() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state rows = ["a", "a"]
  action remove:
    rows = ["a"]
  view:
    column:
      for row, i in rows key=row:
        Entry(tag=`${i}`, remove=remove)
component Entry(tag: string, remove: action()):
  derive fieldID = localId("field")
  action edit:
    focus(fieldID)
  action discard:
    remove()
    focus(fieldID)
  view:
    column:
      input id=fieldID aria-label="Same" testId=tag
      button "Edit" press=edit testId=`edit${tag}`
      button "Discard" press=discard testId=`discard${tag}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    let second = host.node("1");
    host.apply(&Op::Press("edit1"));
    let focus = host.engine.take_host_commands();
    host.apply(&Op::Press("discard1"));
    host.apply(&Op::Present);
    let stale = host.engine.take_host_commands();
    assert_eq!((focus, stale), (vec![HostCommand::Focus(second)], vec![]));
}

#[cfg(exact_apple_motion)]
#[test]
fn only_the_committed_restore_skips_transitions() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state picked = false
  state divisor = 0
  action restore:
    motion(transition="none")
    picked = true
  action refuse:
    motion(transition="none")
    divisor = 1 / divisor
  action reset:
    picked = false
  view:
    column:
      button "Restore" press=restore testId="restore"
      button "Reset" press=reset testId="reset"
      button "Refuse" press=refuse testId="refuse"
      text `${picked} ${divisor}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    for (id, expected) in [
        ("restore", Some(true)),
        ("restore", None),
        ("reset", Some(false)),
        ("restore", Some(true)),
        ("refuse", None),
        ("reset", Some(false)),
    ] {
        let node = host.node(id);
        host.engine.post(Event::Press { node });
        assert_eq!(host.engine.run() == Verdict::Accepted, id != "refuse");
        let revision = host.engine.take_revision().unwrap();
        assert_eq!(
            revision.as_ref().map(|r| r.still_transitions),
            expected,
            "{id}"
        );
        if let Some(revision) = revision {
            let h = revision.header;
            let shown = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(host.engine.acknowledge(shown), Verdict::Accepted);
        }
    }
}

#[cfg(exact_native)]
#[test]
fn focus_follows_moved_and_renamed_rows_before_and_after_publication() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state rows = ["a", "b"]
  state rename = false
  state hide = false
  action toggle:
    hide = !hide
  action swap:
    rows = ["b", "a"]
  action change:
    rename = true
  view:
    column:
      dialog id="help":
        text "Help"
      column inert=true:
        button "First" id="field" testId="first"
        button "Second" id="field" testId="second"
      button "Toggle" press=toggle testId="toggle"
      button "Swap" press=swap testId="swap"
      button "Rename" press=change testId="rename"
      for row in rows key=row:
        column inert=(hide && row == "a"):
          input id=(rename && row=="b" ? "other" : "field") testId=row aria-label=row
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    let a = host.node("a");
    let b = host.node("b");
    let check = |h: &Host, node, unique| {
        let target = h.engine.command_target("field", &[]).unwrap();
        assert_eq!((target.node, target.unique), (node, unique));
        let target = &h.engine.command_targets()["field"];
        assert_eq!((target.node, target.unique), (node, unique));
    };
    check(&host, a, false);
    #[cfg(debug_assertions)]
    {
        let work = core::cell::Cell::new([0; 3]);
        let help = host.engine.targets(Some("help"), &[], |scene, node| {
            scene.counted_inert(node, &work)
        });
        assert!(help["help"].unique);
        assert_eq!(work.get(), [0; 3]);

        for candidate in [host.node("first"), host.node("second"), a, b] {
            let fields = host.engine.targets(Some("field"), &[], |scene, node| {
                if node == candidate {
                    scene.counted_inert(node, &work)
                } else {
                    scene.inert(node)
                }
            });
            assert_eq!(fields["field"].node, a);
            let actual = work.replace([0; 3]);
            host.scene.counted_inert(candidate, &work);
            let once = work.replace([0; 3]);
            assert!(once[2] > 0);
            assert_eq!(actual, once, "node {candidate}");
        }
    }
    let slot = host.engine.test_target("b").unwrap();
    let scope = row_scope(host.engine.session.as_ref().unwrap().core(), slot);
    let scoped = &host.engine.targets_in_scope(&scope)["field"];
    assert_eq!((scoped.node, scoped.unique), (b, false));
    for (node, unique) in [(b, true), (a, false)] {
        host.apply(&Op::Press("toggle"));
        host.apply(&Op::Present);
        check(&host, node, unique);
    }
    for (action, node, unique) in [("swap", b, false), ("rename", a, true)] {
        host.apply(&Op::Press(action));
        check(&host, node, unique);
        host.apply(&Op::Present);
        check(&host, node, unique);
    }
}

#[cfg(exact_native)]
#[test]
fn element_commands_name_the_row_whose_action_ran() {
    use crate::failure_tests::{Host, Op};
    let field = cfg!(any(exact_host_appkit, exact_field_commands));
    let picker = cfg!(any(exact_host_appkit, exact_show_picker));
    let mut calls = vec!["focus(\"field\")"];
    if picker {
        calls.push("showPicker(\"file\")");
    }
    if field {
        calls.extend([
            "selectText(\"field\")",
            "setSelectionRange(\"field\", 0, 1)",
            "blur(\"field\")",
        ]);
    }
    if cfg!(exact_host_appkit) {
        calls.extend([
            "setRangeText(\"field\", \"x\")",
            "format(\"field\", \"bold\")",
            "scrollIntoView(\"field\")",
        ]);
    }
    let plan = contract::compile(&format!(
        r#"component App:
  action all:
    {}
  view:
    column:
      for row in ["a", "b"] key=row:
        column:
          input id="field" testId=`field-${{row}}` value="ab" aria-label=row
          input id="file" type="file" testId=`file-${{row}}` aria-label=row
          button "All" press=all testId=`all-${{row}}`
"#,
        calls.join("\n    ")
    ))
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Present);
    for (row, button) in [("b", "all-b"), ("a", "all-a")] {
        let [field, file] = ["field", "file"].map(|id| host.node(&format!("{id}-{row}")));
        host.apply(&Op::Press(button));
        assert!(host.engine.take_revision().unwrap().is_none());
        let commands = host.engine.take_host_commands();
        // AppKit's `blur(id)` takes the focus from any field, and the insets go with the reveal.
        let commands = commands
            .iter()
            .filter(|c| !matches!(c, Blur | RevealInsets(..)));
        let named: Vec<_> = commands
            .map(|command| match command {
                Focus(n) | SelectText(n) | ReplaceText(n, _) | Format(n, _) => *n,
                TextRange(n, _) | Reveal(n, _) | ShowPicker { id: n, .. } => *n,
                #[cfg(exact_field_commands)]
                BlurField(n) => *n,
                other => panic!("{other:?}"),
            })
            .collect();
        let mut expected = vec![field; calls.len() - usize::from(cfg!(exact_host_appkit))];
        if picker {
            expected[1] = file;
        }
        assert_eq!(named, expected, "{row}: {calls:?}");
    }
}

#[test]
fn fade_time_is_finite_and_zero_is_immediate() {
    let duration = |ms| fade_duration(&[Value::Number(ms)]);
    for invalid in [-1., f64::INFINITY, f64::MAX, f64::NAN] {
        assert!(duration(invalid).is_nan(), "{invalid}");
    }
    assert_eq!(duration(-0.).to_bits(), 0);
    assert_eq!(duration(200.), 200.);
}

#[test]
fn share_template_uses_the_report_width_and_current_data() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r##"component Results:
  state count = 12
  action add:
    count = count + 1
  view:
    column width=240:
      template id="report" width=360 scale=2:
        Report(count=count)
      button "Add" press=add testId="add"

component Report(count: number):
  view:
    column background-color="white":
      text `${count} completed` height=30 testId="count"
      view height=970 background-color="blue"
      text "Last row" height=30 background-color="red" testId="last"
"##,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    for op in [Op::Open("/"), Op::Present, Op::Press("add"), Op::Present] {
        host.apply(&op);
    }
    let none = || Value::Option(None);
    let files = Value::list(vec![Value::str("#report")]);
    let request = share(&[none(), Value::str("Today"), none(), files], None);
    host.engine
        .window
        .pending_host_commands
        .push(HostCommand::Share(request));
    let commands = host.engine.take_host_commands();
    let [HostCommand::Share(Some(request))] = &commands[..] else {
        panic!("{commands:?}")
    };
    let [report] = request.pictures[..] else {
        panic!("expected one picture")
    };
    let count = host.node("count");
    let last = host.node("last");
    let add = host.node("add");
    let scene = &host.scene;
    let size = &scene.item(report).unwrap().node;
    assert_eq!((size.width, size.height), (360., 1030.));
    assert_eq!(scene.item(add).unwrap().node.y, 0.);
    assert_eq!(
        scene.row::<exact_scene::Text>(count).unwrap().1,
        "13 completed"
    );
    assert_eq!(scene.item(last).unwrap().node.y, 1000.);
    assert!(scene.inert(last));
}

#[test]
fn share_template_has_its_own_layout_inside_a_hidden_box_or_scroll() {
    use crate::failure_tests::{Host, Op};
    for parent in [
        r#"column opacity=0"#,
        r#"column display="none""#,
        "scroll height=100",
    ] {
        let source = format!(
            r#"component App:
  view:
    column width=240:
      {parent} testId="parent":
        template id="report" width=360:
          view height=1030 testId="row"
      button "Share"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut host = Host::new(&plan);
        host.apply(&Op::Open("/"));
        host.apply(&Op::Present);
        let row = host.node("row");
        let outer = host.node("parent");
        let report = host.scene.parent(row).unwrap();
        let bounds = &host.scene.item(report).unwrap().node;
        assert_eq!((bounds.width, bounds.height), (360., 1030.), "{parent}");
        if let Some((extent, _)) = host.scene.row::<exact_scene::ScrollExtent>(outer) {
            assert!(extent.height <= 100. && extent.width <= 240., "{extent:?}");
        }
    }
}

#[test]
fn caret_affinity_checks_offsets_before_conversion() {
    let range = |a, b| {
        let args = [
            Value::str("note"),
            Value::Number(a),
            Value::Number(b),
            Value::NONE,
            Value::str("upstream"),
        ];
        assert!(EditorCommand::read("setSelectionRange", &args).is_none());
        element_command("setSelectionRange", &args, &[])
    };
    assert!(range(1.2, 1.8).is_none());
    let Some(TextRange(_, caret)) = range(-1., -1.) else {
        panic!()
    };
    let expected = if cfg!(exact_host_appkit) { u32::MAX } else { 0 };
    assert_eq!(caret.offsets, [expected; 2]);
}
