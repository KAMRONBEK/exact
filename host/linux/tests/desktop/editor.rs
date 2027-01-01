use exact_linux::{host::Editor, Host};

// A delayed blur for the same field must not dismiss a newer edit.
#[test]
fn seeded_focus_cycles_deliver_the_final_edit_once() {
    let source = r#"component App:
  state draft = ""
  state trace = ""
  action entered:
    trace = trace + "in "
  action write(value: string):
    draft = value
  action committed(value: string):
    trace = trace + "commit[" + value + "] "
  action left:
    trace = trace + "out[" + draft + "] "
  action dismiss:
    blur()
  action refocus:
    focus("editor")
  view:
    column:
      button "Refocus" press=refocus width=220 height=60
      input id="editor" aria-label="Editor" focus=entered blur=left input=write change=committed value=draft width=280 height=50
      button "Dismiss" press=dismiss testId="dismiss" retainFocus=true width=220 height=60
      text `Log ${trace}(${draft})` testId="trace"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host: Host = Host::boot_product(
        plan,
        "/",
        (),
        (),
        (420, 300),
        exact_linux_api::desktop_links(),
    )
    .unwrap();
    host.frame().unwrap();
    host.take_native_aim();
    let node = host.find("editor").unwrap();
    let first = Editor {
        node,
        generation: host.snapshot().item(node).unwrap().node.generation,
        serial: 1,
    };
    let stale = Editor {
        generation: first.generation + 1,
        ..first
    };
    let second = Editor { serial: 2, ..first };
    host.editor_focus(stale, true, None).unwrap();
    host.editor_focus(first, true, None).unwrap();
    host.editor_focus(first, true, None).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("trace").as_deref(), Some("Log in ()"));
    host.enter(node, "a".into()).unwrap();
    host.frame().unwrap();
    host.press(host.find("dismiss").unwrap()).unwrap();
    host.frame().unwrap();
    assert_eq!(host.take_native_blur(), Some(first));
    assert_eq!(host.take_native_blur(), None);
    host.editor_focus(first, false, None).unwrap();
    host.frame().unwrap();
    assert_eq!(
        host.text("trace").as_deref(),
        Some("Log in commit[a] out[a] (a)")
    );
    host.editor_focus(second, true, None).unwrap();
    host.editor_focus(first, false, None).unwrap();
    host.frame().unwrap();
    assert_eq!(
        host.text("trace").as_deref(),
        Some("Log in commit[a] out[a] in (a)")
    );
    host.press(host.find("dismiss").unwrap()).unwrap();
    assert_eq!(host.take_native_blur(), Some(second));
    for text in ["ab", "a"] {
        host.enter(node, text.into()).unwrap();
        host.frame().unwrap();
    }
    host.editor_focus(second, false, None).unwrap();
    host.frame().unwrap();
    assert_eq!(
        host.text("trace").as_deref(),
        Some("Log in commit[a] out[a] in out[a] (a)")
    );
}

#[test]
fn seeded_field_groups_receive_the_original_target_in_order() {
    let source = r#"component App
  state log = ""
  state show = true
  action note(tag: string)
    log = log + tag
  action visit(tag: string, e: FocusEvent)
    log = log + tag + e.target + match e.relatedTarget { case some(id) => id, case none => "-" }
  action retire
    show = false
  view
    column
      column focusin=note("I") focusout=note("O")
        column focusin=visit("in") focusout=visit("out")
          input id="a" aria-label="First"
          input id="b" aria-label="Second" focus=note("F") blur=note("B")
          if show
            column focusin=note("retired")
              input id="c" aria-label="Third" focus=retire
      input testId="anonymous" aria-label="Unnamed" focusout=visit("self")
      text log testId="log"
"#;
    let mut host: Host = Host::boot_product(
        contract::compile(source).unwrap(),
        "/",
        (),
        (),
        (420, 400),
        exact_linux_api::desktop_links(),
    )
    .unwrap();
    host.frame().unwrap();
    let mut expected = String::new();
    for (i, (name, entered, left)) in [
        ("a", "ina-I", "outa-O"),
        ("b", "Finb-I", "Boutb-O"),
        ("c", "inc-I", ""),
        ("anonymous", "", "self-"),
    ]
    .into_iter()
    .enumerate()
    {
        let node = host.find(name).unwrap();
        let field = Editor {
            node,
            generation: host.snapshot().item(node).unwrap().node.generation,
            serial: i as u64 + 1,
        };
        for (entering, suffix) in [(true, entered), (false, left)] {
            host.editor_focus(field, entering, None).unwrap();
            host.frame().unwrap();
            expected.push_str(suffix);
            assert_eq!(host.text("log").as_deref(), Some(expected.as_str()));
        }
    }
}

/// A column that hears the focus of its two fields, beside a field and a button of the page.
const PAIRS: &str = r#"component App
  state log = ""
  action left(e: FocusEvent)
    log = log + " -" + e.target + ">" + (e.relatedTarget ?? "none") + (e.within ? "+" : "")
  action entered(e: FocusEvent)
    log = log + " +" + e.target + "<" + (e.relatedTarget ?? "none") + (e.within ? "+" : "")
  view
    column
      column focusin=entered focusout=left
        input id="a" aria-label="First"
        input id="b" aria-label="Second"
        button id="in" "Inside"
      input id="c" aria-label="Third"
      button id="out" "Outside"
      text `Log${log}` testId="log"
"#;

#[test]
fn seeded_a_group_hears_whether_the_focus_stays_inside_it() {
    let plan = contract::compile(PAIRS).unwrap();
    let links = exact_linux_api::desktop_links();
    let mut host: Host = Host::boot_product(plan, "/", (), (), (420, 400), links).unwrap();
    host.frame().unwrap();
    let mut serial = 0;
    let mut log = "Log".to_string();
    // Each move is a loss by a field, a gain by a field, or both in this order.
    for (from, to, heard) in [
        ("", "a", " +a<none"),
        ("a", "b", " -a>b+ +b<a+"),
        ("b", "in", " -b>in+"),
        ("in", "a", " +a<in+"),
        ("a", "c", " -a>c"),
        ("c", "b", " +b<c"),
        ("b", "out", " -b>out"),
        ("out", "b", " +b<out"),
        ("b", "", " -b>none"),
    ] {
        let node = |host: &Host, id: &str| {
            let node = host.find(id)?;
            Some((node, host.snapshot().item(node).unwrap().node.generation))
        };
        let ends = [node(&host, from), node(&host, to)];
        for (entered, id) in [(false, from), (true, to)] {
            let own = ends[entered as usize];
            if let Some((node, generation)) = own.filter(|_| id.len() == 1) {
                serial += entered as u64;
                let field = Editor {
                    node,
                    generation,
                    serial,
                };
                host.editor_focus(field, entered, ends[!entered as usize])
                    .unwrap();
            }
        }
        host.frame().unwrap();
        log.push_str(heard);
        assert_eq!(host.text("log").unwrap(), log, "{from} to {to}");
    }
}

#[test]
fn seeded_the_other_element_requires_a_presenter_that_names_it() {
    use exact_linux_api::{decode, describe, encode};
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let package = |source: &str| {
        let plan = contract::compile(source).unwrap();
        encode(&describe(root.path(), &plan, false).unwrap(), &plan).unwrap()
    };
    let marker = br#""focus_pairs":true,"#;
    let marked = |bytes: &[u8]| bytes.windows(marker.len()).position(|w| w == marker);
    let related = PAIRS.replace("e.within", "false");
    let within = PAIRS.replace(r#"(e.relatedTarget ?? "none")"#, r#""""#);
    for source in [PAIRS, &related, &within] {
        let mut bytes = package(source);
        decode(&bytes).unwrap();
        let at = marked(&bytes).expect(source);
        bytes.drain(at..at + marker.len());
        let digest = Sha256::digest(&bytes[32..]);
        bytes[..32].copy_from_slice(&digest);
        assert_eq!(
            decode(&bytes).err().unwrap(),
            "incompatible Linux application"
        );
    }
    let neither = related.replace(r#"(e.relatedTarget ?? "none")"#, r#""""#);
    assert_eq!(marked(&package(&neither)), None);
}

#[test]
fn seeded_a_field_of_a_press_requires_a_presenter_that_sends_it() {
    use exact_linux_api::{describe, encode};
    let root = tempfile::tempdir().unwrap();
    let marked = |read: &str| {
        let source = format!(
            "component App\n  state seen = \"\"\n  action pressed(e: MouseEvent)\n    seen = `${{{read}}}`\n  view\n    button \"Go\" press=pressed\n"
        );
        let plan = contract::compile(&source).unwrap();
        let bytes = encode(&describe(root.path(), &plan, false).unwrap(), &plan).unwrap();
        let marker = br#""event_facts":true,"#;
        bytes.windows(marker.len()).any(|w| w == marker)
    };
    assert!(marked("e.pointerType") && marked("e.target"));
    assert!(!marked("e.shiftKey"));
}

#[test]
fn seeded_the_pointer_of_a_context_menu_requires_a_presenter_that_sends_it() {
    use exact_linux_api::describe;
    let root = tempfile::tempdir().unwrap();
    let protocol = |params: &str| {
        let source = format!(
            "component App\n  state seen = false\n  action ask{params}\n    seen = true\n  view\n    box contextmenu=ask\n"
        );
        let plan = contract::compile(&source).unwrap();
        let bytes =
            exact_linux_api::encode(&describe(root.path(), &plan, false).unwrap(), &plan).unwrap();
        exact_linux_api::decode(&bytes).unwrap();
        let header = bytes[32..].split(|b| *b == b'\n').next().unwrap();
        let header: serde_json::Value = serde_json::from_slice(header).unwrap();
        header["protocol"].as_str().unwrap().to_owned()
    };
    // An older presenter runs the action without a place, so the package must not name its protocol.
    assert_ne!(protocol("(e: PointerEvent)"), protocol(""));
}

#[test]
fn seeded_field_groups_require_a_capable_presenter() {
    use exact_linux_api::{decode, describe, encode};
    use sha2::{Digest, Sha256};

    let (root, plain) = super::app("hello");
    let app = describe(&root, &plain, false).unwrap();
    let source = r#"component App
  state show = false
  action dismiss
    show = false
  view
    column
      if show
        column focusout=dismiss
          input aria-label="Search"
"#;
    let plan = contract::compile(source).unwrap();
    let bundle = encode(&app, &plan).unwrap();
    decode(&bundle).unwrap();
    let header = |bytes: &[u8]| bytes[32..].split(|b| *b == b'\n').next().unwrap().to_vec();
    let legacy = encode(&app, &plain).unwrap();
    assert_ne!(header(&bundle), header(&legacy));
    let mut old = legacy[..33 + header(&legacy).len()].to_vec();
    old.extend_from_slice(&plan.encode());
    let digest = Sha256::digest(&old[32..]);
    old[..32].copy_from_slice(&digest);
    assert_eq!(
        decode(&old).err().unwrap(),
        "incompatible Linux application"
    );
}

#[test]
fn seeded_text_commands_require_the_command_presenter() {
    use exact_linux_api::{decode_desktop, describe, encode, Provider};
    let dir = tempfile::tempdir().unwrap();
    for command in [
        r#"selectText("note")"#,
        r#"setSelectionRange("note", 1, 3, "backward")"#,
        r#"setRangeText("note", "new")"#,
        r#"setRangeText("note", "", 1, 3, "end")"#,
        r#"format("note", "bold")"#,
        r#"focus("note")"#,
    ] {
        let source = format!(
            r#"component App:
  action apply:
    {command}
  view:
    column:
      input id="note" aria-label="Note" value="a😀b"
      button "Apply" press=apply
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = describe(dir.path(), &plan, false).unwrap();
        let expected = if command.starts_with("focus") {
            Provider::Plain
        } else {
            Provider::Commands
        };
        assert_eq!(app.provider(&plan), expected, "{command}");
        let bytes = encode(&app, &plan).unwrap();
        let (app, loaded) = decode_desktop::<false, false>(&bytes).unwrap();
        assert_eq!(app.provider(&loaded), expected, "{command}");
    }
}

/// The bytes name a presenter that answers. No window that shows a collection does.
#[test]
fn seeded_selection_answers_need_a_presenter_that_gives_them() {
    use exact_linux_api::{describe, encode, origin, Provider};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let actions = |call: &str| {
        format!(
            r#"  action selected(outcome: string, start: number, end: number):
    said = outcome
  action choose:
    {call}
"#
        )
    };
    let plain = r#"setSelectionRange("note", 1, 3)"#;
    let asking = [
        r#"setSelectionRange("note", 1, 3, then=selected)"#,
        r#"said = `${rangeFrame("note", 1, 3).x}`"#,
    ];
    let field = r#"input id="note" aria-label="Note" value="tea" submit=choose"#;
    let answers = |call: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state said = \"\"\n{}  view:\n    column:\n      {field}\n      text said\n",
            actions(call)
        ))
        .unwrap();
        let app = describe(dir, &plan, false).unwrap();
        assert_eq!(app.provider(&plan), Provider::Commands);
        let bytes = encode(&app, &plan).unwrap();
        String::from_utf8_lossy(&bytes).contains("-answers")
    };
    assert!(!answers(plain));
    assert!(asking.into_iter().all(answers));

    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/notes/fixtures/local");
    std::fs::copy(root.join("app.json"), dir.join("app.json")).unwrap();
    let collection = |call: &str| {
        let path = dir.join("app.contract");
        let source = include_str!("../../../../apps/notes/fixtures/local/app.contract")
            .replacen(
                "  view:\n",
                &format!("  state said = \"\"\n{}  view:\n", actions(call)),
                1,
            )
            .replace(
                "    column gap=8:",
                &format!("    column gap=8:\n      {field}\n      text said"),
            );
        std::fs::write(&path, source).unwrap();
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        origin::describe(dir, compiled.envelope, false).map(drop)
    };
    collection(plain).unwrap();
    for call in asking {
        let refusal = collection(call).unwrap_err();
        assert!(refusal.contains("Remove `then=`"), "{refusal}");
    }
}

/// A native editor reads `maxlength` from the companion, applies it and supplies the result.
#[test]
fn seeded_maxlength_reaches_the_native_editor() {
    let plan = contract::compile(
        r#"component App
  state limit = 5
  action widen
    limit = 9
  view
    column
      input maxlength=limit aria-label="Title" testId="field"
      textarea maxlength=3 aria-label="Body" testId="area"
      input type="number" maxlength=3 aria-label="Count" testId="count"
      button press=widen testId="widen"
        text "Widen"
"#,
    )
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    exact_linux_api::describe(root.path(), &plan, false).unwrap();
    let links = exact_linux_api::desktop_links();
    let mut host: Host = Host::boot_product(plan, "/", (), (), (440, 520), links).unwrap();
    host.frame().unwrap();
    let limit = |host: &Host, id: &str| {
        let node = host.find(id).unwrap();
        host.companion().nodes[&node].maxlength()
    };
    assert_eq!(limit(&host, "field"), Some(5));
    assert_eq!(limit(&host, "area"), Some(3));
    assert_eq!(limit(&host, "count"), None);
    host.press(host.find("widen").unwrap()).unwrap();
    host.frame().unwrap();
    assert_eq!(limit(&host, "field"), Some(9));
}

/// The size of a hint is in the dataset, where most of the names that start with `exact-` ask for
/// something that a Linux window does not do.
#[test]
fn a_field_with_a_sized_hint_is_admitted() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("app.contract");
    for tag in ["input", "textarea"] {
        let source = format!(
            r#"component App:
  state query = ""
  action change(value: string):
    query = value
  view:
    {tag} value=query input=change placeholder="Search by title or author" aria-label="Search" font="-exact-body":
      ::placeholder:
        font-size=16
"#
        );
        std::fs::write(&path, source).unwrap();
        let plan = contract::compile_path_ported_for_target(&path, "linux").unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = plan else {
            panic!("no collection is declared")
        };
        exact_linux_api::describe(root.path(), &plan, false).unwrap();
    }
}

/// GTK paints ranges in its editors. A `text` has no place for them.
#[cfg(feature = "commands")]
#[test]
fn seeded_decorations_are_admitted_on_fields_alone() {
    let describe = |view: &str| {
        let area = view.starts_with("textarea");
        let style = if area { " font-style=\"italic\"" } else { "" };
        let source = format!(
            r##"decoration comment color="#15803d"{style}
component App
  state draft = "// note"
  derive marks = TextDecorations(value=draft, spans=[TextDecorationSpan(name="comment", start=0, end=7)])
  action edit(next: string)
    draft = next
  view
    {view} aria-label="Source"
"##
        );
        let plan = contract::compile(&source).unwrap();
        let root = tempfile::tempdir().unwrap();
        exact_linux_api::describe(root.path(), &plan, false).map(drop)
    };
    describe("textarea value=draft input=edit decorations=marks").unwrap();
    describe("input value=draft input=edit decorations=marks").unwrap();
    // A field that Linux draws is no place of the refusal beside it.
    let field = "textarea value=draft input=edit decorations=marks aria-label=\"Good\"\n      ";
    for (view, reason) in [
        (
            "text draft decorations=marks",
            "Linux draws `decorations` only on fields",
        ),
        ("textarea value=draft decorations=marks", "`input` handler"),
    ] {
        let alone = describe(view).unwrap_err();
        assert!(alone.contains(reason), "{}", &*alone);
        assert_eq!(alone.list()[0].sites.len(), 1);
        let beside = describe(&format!("column\n      {field}{view}")).unwrap_err();
        assert_eq!(beside.list()[0].sites.len(), 1, "{view}");
    }
}

/// Each file has its own `decoration` declarations. A style that Linux cannot draw is wrong for
/// the fields of its file alone.
#[cfg(feature = "commands")]
#[test]
fn seeded_a_decoration_style_is_refused_where_a_field_can_name_it() {
    let field = |name: &str, style: &str| {
        format!(
            r##"decoration comment {style}
component {name}:
  state draft = "// note"
  action edit(next: string):
    draft = next
  view:
    textarea aria-label="{name}" value=draft input=edit decorations=TextDecorations(value=draft, spans=[TextDecorationSpan(name="comment", start=0, end=7)])
"##
        )
    };
    let root = tempfile::tempdir().unwrap();
    let bad = r#"background-color="currentcolor""#;
    std::fs::write(root.path().join("Bad.contract"), field("Bad", bad)).unwrap();
    let good = field("Good", r##"color="#15803d""##);
    std::fs::write(root.path().join("Good.contract"), good).unwrap();
    let app = root.path().join("app.contract");
    let source = "use Bad from \"./Bad.contract\"\nuse Good from \"./Good.contract\"\ncomponent App:\n  view:\n    column:\n      Bad()\n      Good()\n";
    std::fs::write(&app, source).unwrap();
    let plan = contract::compile_path(&app).unwrap();
    let refused = exact_linux_api::describe(root.path(), &plan, false)
        .map(drop)
        .unwrap_err();
    assert!(
        refused.contains("needs an explicit `color`"),
        "{}",
        &*refused
    );
    assert_eq!(refused.list()[0].sites.len(), 1);
}

/// Only a presenter with commands links what paints ranges.
#[test]
fn seeded_decorations_select_the_command_presenter() {
    use exact_linux_api::{decode_desktop, describe, encode, Provider};
    let dir = tempfile::tempdir().unwrap();
    for (decorations, expected) in [
        ("", Provider::Plain),
        (
            " decorations=TextDecorations(value=draft, spans=[])",
            Provider::Commands,
        ),
    ] {
        let source = format!(
            r##"decoration comment color="#15803d"
component App:
  state draft = "// note"
  action edit(next: string):
    draft = next
  view:
    textarea aria-label="Source" value=draft input=edit{decorations}
"##
        );
        let plan = contract::compile(&source).unwrap();
        let app = describe(dir.path(), &plan, false).unwrap();
        assert_eq!(app.provider(&plan), expected);
        let bytes = encode(&app, &plan).unwrap();
        let (app, loaded) = decode_desktop::<false, false>(&bytes).unwrap();
        assert_eq!(app.provider(&loaded), expected);
    }
}
