#[path = "terminal_companion/tests/carried.rs"]
mod carried;
use super::*;
use exact_engine_api::{Acknowledgement, Engine, Metrics, StyledPlatform, Verdict, Viewport};

struct Cell;
impl StyledPlatform for Cell {
    fn measure(&self, _r: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics {
            width: 24.,
            height: 16.,
            baseline: 12.,
        }
    }
}

/// A hint is drawn in the language of its field, where the same words can take another width.
#[test]
fn a_hint_is_measured_in_the_language_of_its_field() {
    struct Wide;
    impl StyledPlatform for Wide {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
            let wide = r.runs[0].style.language.tag() == "ja";
            Metrics::new(if wide { 200. } else { 50. }, 16., 12.)
        }
    }
    for (language, expected) in [("en", "Search by title"), ("ja", "Find")] {
        let source = format!("component App\n  state note = \"\"\n  view\n    input bind=note lang=\"{language}\" placeholder=[\"Search by title\", \"Find\"] aria-label=\"Note\" width=120\n");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("app.contract");
        std::fs::write(&path, source).unwrap();
        let plan = contract::CompileSession::for_target(Some("linux")).compile_path(&path);
        let viewport = Viewport {
            width: 640.,
            height: 384.,
            font: 16.,
        };
        let links = exact_core_link::terminal();
        let mut engine: CoreEngine =
            CoreEngine::open_terminal(plan.unwrap(), 1, Box::new(Wide), viewport, links).unwrap();
        engine.open("/").unwrap();
        let (_, companion) = engine.take_revision_with_terminal(None).unwrap().unwrap();
        let hint = companion.nodes.values().find_map(|m| m.placeholder.clone());
        assert_eq!(hint.as_deref(), Some(expected), "{language}");
    }
}

fn open_terminal(source: &str) -> CoreEngine {
    let plan = contract::compile(source).unwrap();
    let mut engine: CoreEngine = CoreEngine::open_terminal(
        plan,
        1,
        Box::new(Cell),
        Viewport {
            width: 640.,
            height: 384.,
            font: 16.,
        },
        exact_core_link::terminal(),
    )
    .unwrap();
    engine.open("/").unwrap();
    engine
}

#[test]
fn terminal_companion_emits_paint_opacity_and_boots_typography_with_grid() {
    let source = "\
component App
  state dim = true
  state lift = false
  action onKey(k: string)
    if k == \"t\"
      dim = !dim
    if k == \"z\"
      lift = !lift
  view
    column display=\"grid\" grid-template-columns=\"80px 1fr\" keydown=onKey
      text \"dim\" testId=\"dim\" opacity=(dim ? 0.5 : 0.9) white-space=\"nowrap\"
      view
        view z-index=(lift ? 2 : 1)
          text \"static\"
";
    let mut engine = open_terminal(source);
    let (rev1, comp1) = engine.take_revision_with_terminal(None).unwrap().unwrap();
    let dim1 = comp1
        .nodes
        .values()
        .find(|m| m.test_id.as_deref() == Some("dim"))
        .expect("dim node in terminal companion");
    assert!((dim1.opacity - 0.5).abs() < 1e-3, "got {}", dim1.opacity);
    assert_eq!(dim1.white_space, 1);

    let mut snapshot = exact_scene::Snapshot::default();
    snapshot.apply(&rev1).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement {
            session: rev1.header.session,
            generation: rev1.header.generation,
            revision: rev1.header.revision,
        }),
        Verdict::Accepted
    );

    // Changing only z-index on a statically positioned child leaves scene and opacity equal.
    assert!(engine.dispatch_terminal_key(None, None, "z").unwrap());
    assert!(engine
        .take_revision_with_terminal(Some(&comp1))
        .unwrap()
        .is_none());

    assert!(engine.dispatch_terminal_key(None, None, "t").unwrap());
    let (rev2, comp2) = engine
        .take_revision_with_terminal(Some(&comp1))
        .unwrap()
        .expect("computed opacity change must publish a terminal revision");
    assert!(rev2.header.revision > rev1.header.revision);
    assert_eq!(comp2.revision, rev2.header.revision);
    let dim2 = comp2
        .nodes
        .values()
        .find(|m| m.test_id.as_deref() == Some("dim"))
        .expect("dim node in second terminal companion");
    assert!((dim2.opacity - 0.9).abs() < 1e-3, "got {}", dim2.opacity);

    snapshot.apply(&rev2).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement {
            session: rev2.header.session,
            generation: rev2.header.generation,
            revision: rev2.header.revision,
        }),
        Verdict::Accepted
    );
    assert!(engine
        .take_revision_with_terminal(Some(&comp2))
        .unwrap()
        .is_none());
}

#[test]
fn a_terminal_key_supplies_the_keyboard_event_an_action_declares() {
    use exact_engine_api::{Answered, Question};
    let source = r#"component App:
  state last = ""
  action onKey(label: string, k: string, e: KeyboardEvent):
    if k != "Tab":
      let ctrlShift = (e.ctrlKey ? " control" : "") + (e.shiftKey ? " shift" : "")
      let altMeta = (e.altKey ? " alt" : "") + (e.metaKey ? " meta" : "")
      let detail = e.code + (e.repeat || e.isComposing ? " unexpected" : "")
      last = label + k + "[" + e.key + "]" + ctrlShift + altMeta + detail
  view:
    column keydown=onKey("key "):
      text last testId="last"
"#;
    let mut engine = open_terminal(source);
    let find = Question::Find {
        test_id: "last".into(),
    };
    let Ok(Answered::Node(Some(node))) = engine.sync(find) else {
        panic!("the text must be mounted");
    };
    for (chord, expected) in [
        ("a", "key a[a]"),
        ("Control+c", "key Control+c[c] control"),
        ("Shift+Tab", "key Shift+Tab[Tab] shift"),
        ("Space", "key Space[ ]"),
        ("Control+Space", "key Control+Space[ ] control"),
        ("Control++", "key Control++[+] control"),
        ("Alt+Meta+x", "key Alt+Meta+x[x] alt meta"),
        ("\n", "key \n[\n]"),
    ] {
        assert_eq!(
            engine.dispatch_terminal_key(None, None, chord),
            Ok(true),
            "{chord:?}"
        );
        assert_eq!(
            engine.sync(Question::Text { node }),
            Ok(Answered::Texts(vec![expected.into()]))
        );
    }
    assert_eq!(engine.dispatch_terminal_key(None, None, "Tab"), Ok(false));
}

#[test]
fn a_terminal_key_says_where_the_focus_is_what_came_before_and_which_locks_are_on() {
    use exact_engine_api::{Answered, Question};
    let source = r#"component App:
  state log = ""
  action first(k: string, e: KeyboardEvent):
    if k == "ArrowDown":
      preventDefault()
  action last(k: string, e: KeyboardEvent):
    log = `${log}${k} ${e.target}${e.defaultPrevented ? " prevented" : ""}${e.getModifierState("CapsLock") ? " caps" : ""}${e.getModifierState("NumLock") ? " num" : ""};`
  view:
    column keydown=last:
      column keydown=first:
        input id="title" testId="title" aria-label="Title"
        input testId="unnamed" aria-label="Unnamed"
      text log testId="log"
"#;
    let mut engine = open_terminal(source);
    let mut node = |id: &str| {
        let find = Question::Find { test_id: id.into() };
        let Ok(Answered::Node(node)) = engine.sync(find) else {
            panic!("{id} must be mounted");
        };
        node
    };
    let [title, unnamed, log] = ["title", "unnamed", "log"].map(&mut node);
    for (focus, key, locks) in [
        (title, "a", exact_core_plan::CAPS_LOCK),
        (title, "ArrowDown", 0),
        (unnamed, "b", exact_core_plan::NUM_LOCK),
        (None, "c", 0),
    ] {
        engine
            .dispatch_display_key(focus, None, key, None, locks)
            .unwrap();
    }
    assert_eq!(
        engine.sync(Question::Text { node: log.unwrap() }),
        Ok(Answered::Texts(vec![
            "a title caps;ArrowDown title prevented;b  num;c ;".into()
        ]))
    );
}

#[cfg(exact_lazy_keys)]
#[test]
fn key_delivery_matches_a_fresh_scan_after_edits() {
    use exact_engine_api::{Answered, Question};

    fn find(engine: &mut CoreEngine, id: &str) -> u32 {
        match engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(n))) => n,
            other => panic!("{id}: {other:?}"),
        }
    }

    let mut plain = open_terminal("component App:\n  view:\n    text \"Hello\"\n");
    assert_eq!(plain.dispatch_terminal_key(None, None, "a"), Ok(false));
    assert!(plain.view.sites.key_rules.get().is_none());

    for depth in 0..4 {
        let mut source = String::from(
            r#"component App:
  state log = ""
  state rows: string[4] = ["a", "b"]
  state divisor = 0
  action hear(at: string, k: string, e: KeyboardEvent):
    log = log + at
    if k == at:
      stopPropagation()
  action leaf(at: string, k: string, detail: KeyboardEvent):
    log = log + at
    if k == "insert":
      rows = ["a", "c", "b"]
    if k == "move":
      rows = ["b", "a", "c"]
    if k == "remove":
      rows = ["b", "a"]
    if k == "open":
      showModal("ask")
    if k == "refuse":
      rows = ["b"]
      divisor = 1 / divisor
  view:
    column keydown=hear("P") keycapture=hear("C"):
      text log
      dialog id="ask" testId="ask" aria-label="Ask" keydown=hear("D"):
        button "Yes" testId="yes" keydown=leaf("Y")
"#,
        );
        let mut indent = "      ".to_string();
        for i in 0..depth {
            source.push_str(&format!(
                "{indent}column keycapture=hear(\"in{i}\") keydown=hear(\"out{i}\"):\n"
            ));
            indent.push_str("  ");
        }
        source.push_str(&format!(
            "{indent}for row in rows key=row:\n{indent}  button row testId=row keydown=leaf(row)\n"
        ));
        if depth % 2 == 1 {
            source = source.replace(r#"["a", "c", "b"]"#, r#"["c", "a", "b"]"#);
        }
        let mut cached = open_terminal(&source);
        assert!(cached.view.sites.key_rules.get().is_none());
        let mut scan = open_terminal(&source);
        for (id, key, modal) in [
            ("a", "insert", false),
            ("c", "move", false),
            ("b", "in0", false),
            ("a", "out0", false),
            ("c", "remove", false),
            ("b", "refuse", false),
            ("a", "open", false),
            ("a", "behind", true),
            ("yes", "inside", true),
            ("yes", "reload", true),
        ] {
            if key == "reload" {
                let plan =
                    contract::compile(&source.replace(", detail: KeyboardEvent", "")).unwrap();
                for engine in [&mut cached, &mut scan] {
                    let (next, _, report) = engine
                        .reload_terminal_plan(plan.clone(), 2, &[], Default::default())
                        .unwrap();
                    assert!(report.carried_slots.iter().any(|s| s == "log"));
                    *engine = next;
                }
            }
            // The reference classifies every declaration again, even on a retained row.
            scan.view.sites.key_rules = Box::new(exact_core_plan::bubbling_keys(&scan.plan)).into();
            for engine in [&mut cached, &mut scan] {
                let node = find(engine, id);
                let dialog = modal.then(|| find(engine, "ask"));
                let heard = engine.dispatch_terminal_key(Some(node), dialog, key);
                if key == "refuse" {
                    heard.unwrap_err();
                } else {
                    assert_eq!(heard, Ok(true), "{depth} {id} {key}");
                }
            }
            assert_eq!(
                cached.slot_by_name("log"),
                scan.slot_by_name("log"),
                "{depth} {id} {key}"
            );
            assert!(cached.view.sites.key_rules.get().is_some());
        }
    }
}

/// The rule of `bubbling_keys`: an action that reads the event lets the key go on, and one that
/// takes only its name keeps it.
#[test]
fn seeded_a_key_goes_out_until_an_action_keeps_it() {
    use exact_engine_api::{Answered, Question};
    let source = r#"component App:
  state log = ""
  state shown = true
  action outer(k: string):
    log = `${log}outer `
  action inner(k: string, e: KeyboardEvent):
    log = `${log}inner `
    if k == "r":
      shown = false
  action short(k: string):
    log = `${log}short `
  view:
    column keydown=outer:
      text log testId="log"
      if shown:
        column keydown=inner testId="inner":
          button "Long" keydown=inner testId="long"
          button "Short" keydown=short testId="short"
"#;
    for (from, key, expected) in [
        ("long", "a", "inner inner outer "),
        // The first action removes the element, so the key ends there.
        ("long", "r", "inner "),
        ("short", "a", "short "),
        ("inner", "a", "inner outer "),
    ] {
        let mut engine = open_terminal(source);
        let mut node = |id: &str| match engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("{id}: {other:?}"),
        };
        let (from, log) = (node(from), node("log"));
        assert_eq!(
            engine.dispatch_terminal_key(Some(from), None, key),
            Ok(true)
        );
        assert_eq!(
            engine.sync(Question::Text { node: log }),
            Ok(Answered::Texts(vec![expected.into()])),
            "{key}"
        );
    }
}

/// Each line has the focus, the open dialog, the key and what hears its press and its release.
#[test]
fn seeded_a_key_goes_in_then_out_and_its_release_only_out() {
    use exact_engine_api::{Answered, Question};
    let source = r#"component App:
  state log = ""
  state off = false
  state shown = true
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at} `
    if k == at:
      stopPropagation()
    if at == "inner" && k == "d":
      off = true
    if at == "inner" && k == "r":
      shown = false
    if at == "INNER" && k == "o":
      showModal("ask")
  action short(k: string):
    log = `${log}SHORT `
  view:
    column keycapture=hear("in") keydown=hear("out") keyup=hear("OUT"):
      text log testId="log"
      if shown:
        column keycapture=hear("in2"):
          button "Go" keydown=hear("inner") keyup=hear("INNER") disabled=off testId="go"
          button "Short" keyup=short testId="short"
      dialog id="ask" aria-label="Ask" keycapture=hear("dialog-in") keydown=hear("dialog") keyup=hear("DIALOG") testId="ask":
        button "Yes" keyup=hear("YES") testId="yes"
"#;
    for (focus, modal, key, down, up) in [
        (Some("go"), None, "a", "in in2 inner out ", "INNER OUT "),
        (None, None, "a", "in out ", "OUT "),
        // An action stops the key on its way in, on its way out and as it comes up.
        (Some("go"), None, "in", "in ", "INNER OUT "),
        (Some("go"), None, "inner", "in in2 inner ", "INNER OUT "),
        (Some("go"), None, "INNER", "in in2 inner out ", "INNER "),
        // An action that takes only the name of the key keeps it.
        (Some("short"), None, "a", "in in2 out ", "SHORT "),
        // The press disables the element or removes it. Its release opens a dialog.
        (Some("go"), None, "d", "in in2 inner ", "INNER OUT "),
        (Some("go"), None, "r", "in in2 inner ", ""),
        (Some("go"), None, "o", "in in2 inner out ", "INNER OUT "),
        // The page hears nothing of a key in a dialog.
        (
            Some("yes"),
            Some("ask"),
            "a",
            "dialog-in dialog ",
            "YES DIALOG ",
        ),
    ] {
        let mut engine = open_terminal(source);
        let mut node = |id: &str| match engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("{id}: {other:?}"),
        };
        let (focus, modal, log) = (focus.map(&mut node), modal.map(&mut node), node("log"));
        let owner = focus.map(|node| (node, engine.node_generation(node).unwrap()));
        let said = |engine: &mut CoreEngine| engine.sync(Question::Text { node: log });
        engine
            .dispatch_display_key(focus, modal, key, Some(([false; 4], false)), 0)
            .unwrap();
        assert_eq!(
            said(&mut engine),
            Ok(Answered::Texts(vec![down.into()])),
            "{key} goes down"
        );
        let heard = engine.dispatch_display_release(owner, None, key, [false; 4], 0);
        assert_eq!(heard, Ok(!up.is_empty()), "{key}");
        assert_eq!(
            said(&mut engine),
            Ok(Answered::Texts(vec![format!("{down}{up}")])),
            "{key} comes up"
        );
    }
}

/// Each key goes through one engine, so nothing of an earlier key may stay behind.
#[test]
fn seeded_an_action_ends_the_way_of_a_key() {
    use exact_engine_api::{Answered, Question};
    let source = r#"component App:
  state log = ""
  state off = false
  state still = false
  action outer(k: string):
    log = `${log}outer:${k} `
  action inner(k: string, e: KeyboardEvent):
    log = `${log}inner:${k} `
    if k == "s":
      stopPropagation()
    if k == "d":
      off = true
    if k == "i":
      still = true
    if k == "m":
      off = true
      showModal("ask")
  action capture(k: string, e: KeyboardEvent):
    log = `${log}capture:${e.target} `
  action ask(k: string):
    log = `${log}dialog:${k} `
  action back:
    off = false
    still = false
  view:
    column keydown=outer:
      text log testId="log"
      box inert=still:
        button "Go" id="background" keydown=inner disabled=off testId="go"
      button "Back" press=back testId="back"
      dialog id="ask" aria-label="Ask" keycapture=capture keydown=ask testId="ask":
        text "Ask"
"#;
    let mut engine = open_terminal(source);
    let mut node = |id: &str| match engine.sync(Question::Find { test_id: id.into() }) {
        Ok(Answered::Node(Some(node))) => node,
        other => panic!("{id}: {other:?}"),
    };
    let (go, back, log, ask) = (node("go"), node("back"), node("log"), node("ask"));
    for (key, modal) in [
        ("s", None),
        ("a", None),
        ("d", None),
        ("i", None),
        ("m", None),
        // The focus is still in the page when the next key comes.
        ("n", Some(ask)),
    ] {
        assert_eq!(engine.dispatch_terminal_key(Some(go), modal, key), Ok(true));
        if !matches!(key, "d" | "i") {
            continue;
        }
        assert_eq!(
            engine.post(exact_engine_api::Event::Press { node: back }),
            exact_engine_api::Verdict::Queued
        );
        // Reading runs the press before the next key.
        engine.sync(Question::Text { node: log }).unwrap();
    }
    let heard = "inner:s inner:a outer:a inner:d inner:i inner:m capture: dialog:n ";
    assert_eq!(
        engine.sync(Question::Text { node: log }),
        Ok(Answered::Texts(vec![heard.into()]))
    );
}

/// The page and an open dialog hear a key that no focused element takes.
#[test]
fn seeded_a_disabled_listener_hears_no_key() {
    use exact_engine_api::{Answered, Question};
    let page = |part: &str| {
        format!(
            "component App:\n  state log = \"-\"\n  action hear(k: string):\n    log = k\n  view:\n    {part}\n"
        )
    };
    for (part, id, hears) in [
        ("button log keydown=hear testId=\"go\"", None, true),
        (
            "button log keydown=hear disabled=true testId=\"go\"",
            None,
            false,
        ),
        (
            "button log keydown=hear disabled=true testId=\"go\"",
            Some("go"),
            false,
        ),
        (
            "column keydown=hear inert=true:\n      button log testId=\"go\"",
            None,
            false,
        ),
        (
            "column keycapture=hear inert=true:\n      button log testId=\"go\"",
            Some("go"),
            false,
        ),
    ] {
        let mut engine = open_terminal(&page(part));
        let mut node = |id: &str| match engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(node)) => node,
            other => panic!("{id}: {other:?}"),
        };
        let (label, focus) = (node("go").unwrap(), id.and_then(&mut node));
        assert_eq!(
            engine.dispatch_terminal_key(focus, None, "a"),
            Ok(hears),
            "{part}"
        );
        let want = if hears { "a" } else { "-" };
        assert_eq!(
            engine.sync(Question::Text { node: label }),
            Ok(Answered::Texts(vec![want.into()])),
            "{part}"
        );
    }
}

#[test]
fn terminal_admission_refuses_ordinary_absolute_child_under_constrained_root() {
    let source = "\
component App
  view
    column width=\"100%\" height=\"100%\" max-height=\"10lh\"
      view position=\"absolute\" bottom=0
        text \"foot\"
";
    let plan = contract::compile(source).unwrap();
    let admission = exact_core_link::terminal().admit(&plan).unwrap();
    assert!(
        admission
            .missing
            .contains_key("layout.positioned-viewport-geometry"),
        "expected layout.positioned-viewport-geometry refusal, got {:?}",
        admission.missing
    );
}

#[test]
fn terminal_companion_handles_virtualized_list_without_panicking() {
    let source = "\
component App
  state items = [1, 2, 3, 4, 5]
  view
    column width=300 height=120
      list virtualized=true height=100
        for item in items key=item
          row height=24
            text `Row ${item}` testId=`row-${item}`
";
    let plan = contract::compile(source).unwrap();
    let mut engine: CoreEngine = CoreEngine::open_terminal(
        plan,
        1,
        Box::new(Cell),
        Viewport {
            width: 300.,
            height: 120.,
            font: 16.,
        },
        exact_core_link::terminal(),
    )
    .unwrap();
    engine.open("/").unwrap();
    let (_rev, comp) = engine
        .take_revision_with_terminal(None)
        .unwrap()
        .expect("virtualized list publishes terminal companion without panicking");
    assert!(
        comp.nodes
            .values()
            .any(|m| m.test_id.as_deref() == Some("row-1")),
        "virtualized row must appear in terminal companion"
    );
    #[cfg(debug_assertions)]
    {
        let session = engine.session.as_ref().unwrap();
        let reader = session.reader();
        let items = &engine.view.last.as_ref().unwrap().tables.items;
        for item in items {
            let id = reader.resolve(item.node.node).unwrap();
            if engine.view.sites.authored(id).is_none() {
                let declaration = session.core().declaration(id);
                let name = session.role(id).and_then(|(_, name)| name);
                assert_eq!(session.display_site(id), (declaration, name));
            }
        }
        let sources: Vec<_> = items
            .iter()
            .filter_map(|item| {
                let id = reader.resolve(item.node.node)?;
                session.core().collection(id)
            })
            .collect();
        let rows: usize = sources.iter().map(|source| source.iter().count()).sum();
        assert!(rows >= 5);
        for sparse in [false, true] {
            let before: Vec<_> = sources.iter().map(|c| c.row_reads()).collect();
            let display = if sparse {
                engine.extract_terminal_companion::<true>(comp.revision, None)
            } else {
                engine.extract_terminal_companion::<false>(comp.revision, None)
            };
            for (source, start) in sources.iter().zip(before) {
                assert_eq!(source.row_reads() - start, source.iter().count() as u64);
            }
            if !sparse {
                assert_eq!(display, comp);
            }
            for i in 1..=5 {
                let name = format!("row-{i}");
                assert!(display
                    .nodes
                    .values()
                    .any(|m| m.test_id.as_ref() == Some(&name)));
            }
        }
    }
}

#[test]
fn seeded_only_runs_of_a_paragraph_keep_the_facts_of_an_empty_text() {
    let source = r#"component App:
  view:
    column:
      text "" testId="alone"
      text testId="paragraph":
        text "" testId="first"
        text:
          text "" testId="nested"
          text "a"
        text "" testId="last"
      text "" testId="after"
"#;
    let mut engine = open_terminal(source);
    let (_, display) = engine.take_revision_with_display(None).unwrap().unwrap();
    let mut facts: Vec<_> = display
        .nodes
        .values()
        .filter_map(|m| Some((m.test_id.as_deref()?, m.paragraph.is_some())))
        .collect();
    facts.sort_unstable();
    assert_eq!(
        facts,
        [
            ("after", false),
            ("alone", false),
            ("first", true),
            ("last", true),
            ("nested", true),
            ("paragraph", true),
        ]
    );
}

#[test]
#[cfg(all(
    target_pointer_width = "64",
    not(any(
        feature = "desktop-audio",
        feature = "gtk-video",
        feature = "markdown-pieces"
    ))
))]
fn unsplit_companion_size() {
    let bytes = core::mem::size_of::<TerminalCompanion>();
    assert!(bytes <= 104, "unsplit companion grew to {bytes} bytes");
}

#[test]
fn repeated_display_labels_share_equal_metadata_only() {
    let mut engine = open_terminal(
        r#"component App:
  state dim = true
  action toggle(k: string):
    dim = !dim
  view:
    column keydown=toggle:
      for n in range(12) key=n:
        text `Item ${n}` opacity=(n == 0 ? (dim ? 0.5 : 0.25) : 1)
"#,
    );
    let (rev, display) = engine.take_revision_with_display(None).unwrap().unwrap();
    let mut labels = display.nodes.values().filter(|m| m.paragraph.is_some());
    let first = labels.next().unwrap();
    let second = labels.next().unwrap();
    assert_ne!(first.opacity, second.opacity);
    assert_eq!(labels.filter(|m| Arc::ptr_eq(m, second)).count(), 10);

    let mut stale = display.clone();
    let label = stale
        .nodes
        .values_mut()
        .find(|m| Arc::ptr_eq(m, first))
        .unwrap();
    Arc::make_mut(label).test_id = Some("retired".into());
    assert_eq!(
        engine.extract_terminal_companion::<true>(display.revision, Some(&stale)),
        display
    );

    let h = rev.header;
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    assert!(engine.dispatch_terminal_key(None, None, "t").unwrap());
    let (_, next) = engine
        .take_revision_with_display(Some(&display))
        .unwrap()
        .unwrap();
    let mut updated = next.nodes.values().filter(|m| m.paragraph.is_some());
    assert_eq!(updated.next().unwrap().opacity, 0.25);
    assert_eq!(updated.filter(|m| Arc::ptr_eq(m, second)).count(), 11);
}

#[test]
fn only_the_height_owner_detaches_from_shared_metadata() {
    let mut engine = open_terminal(
        r#"component App:
  state size = 80
  action released(height: number, speed: number):
    size = height
  view:
    column:
      for n in range(3) key=n:
        column id="panel" height=size box-sizing="border-box":
          if n == 1:
            column heightDragFor="panel" heightrelease=released
"#,
    );
    let (_, display) = engine.take_revision_with_display(None).unwrap().unwrap();
    let panels: Vec<_> = display
        .nodes
        .values()
        .filter(|m| m.id.as_deref() == Some("panel"))
        .collect();
    let [first, owner, last] = panels.as_slice() else {
        panic!("expected three panels")
    };
    assert!(owner.height_owner && !first.height_owner && !last.height_owner);
    assert!(!Arc::ptr_eq(first, owner));
    assert!(Arc::ptr_eq(first, last));
}

#[test]
fn a_caption_follows_a_change_of_inherited_direction() {
    let mut engine = open_terminal(
        r#"component App:
  state rtl = false
  action turn(k: string):
    rtl = !rtl
  view:
    column direction=(rtl ? "rtl" : "ltr") keydown=turn:
      text "Outside" text-align="end" testId="outside"
      button text-align="start" testId="button":
        text "Inside" text-align="end" testId="inside"
"#,
    );
    let (rev, before) = engine.take_revision_with_display(None).unwrap().unwrap();
    let id = |name: &str| {
        *before
            .nodes
            .iter()
            .find(|(_, m)| m.test_id.as_deref() == Some(name))
            .unwrap()
            .0
    };
    let aligned =
        |c: &TerminalCompanion| ["button", "inside"].map(|name| c.caption(id(name)).alignment);
    assert_eq!(aligned(&before), [Some(1), Some(3)]);
    engine.acknowledge(Acknowledgement {
        session: rev.header.session,
        generation: rev.header.generation,
        revision: rev.header.revision,
    });
    assert!(engine.dispatch_terminal_key(None, None, "x").unwrap());
    let (_, after) = engine
        .take_revision_with_display(Some(&before))
        .unwrap()
        .unwrap();
    assert_eq!(aligned(&after), [Some(3), Some(1)]);
    assert_eq!(after.caption(id("outside")), CaptionFacts::default());
}
