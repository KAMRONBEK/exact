#[test]
fn advisory_updates_use_the_selected_property() {
    let plan = contract::compile(
        r#"component App:
  state count = 0
  state hint = "First"
  state enabled = true
  action step:
    hint = count == 0 ? "Second" : ""
    count = count + 1
  view:
    column:
      button "Share" testId="button" title=(count == 0 ? "Share" : "Send") aria-description=hint press=step
      input aria-label="Name" testId="field" title="Editor" aria-description=hint
      input type="checkbox" switch bind=enabled aria-label="Daily reminder" testId="switch" aria-description=hint
      text "Guide" href="/guide" testId="link" aria-description=hint
      column role="img" aria-label="Chart" testId="image" aria-description=hint
      image "symbol:star" alt="Star" testId="star" aria-description=hint
      image "symbol:star" alt="" testId="decoration" aria-description=hint
"#,
    )
    .unwrap();
    let names = [
        "button",
        "field",
        "switch",
        "link",
        "image",
        "star",
        "decoration",
    ];
    let (mut engine, mut scene, nodes) = mount(plan, &names);
    for (step, hint) in [Some("First"), Some("Second"), None]
        .into_iter()
        .enumerate()
    {
        if step > 0 {
            assert_eq!(
                engine.post(Event::Press { node: nodes[0] }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        for (&node, name) in nodes.iter().zip(names) {
            let title = match name {
                "button" => Some(if step == 0 { "Share" } else { "Send" }),
                "field" => Some("Editor"),
                _ => None,
            };
            let expected = if !cfg!(exact_advisory) {
                title.map(str::to_owned)
            } else if cfg!(exact_host_appkit) || cfg!(exact_pointer_titles) && name != "decoration"
            {
                let both = hint.map(|hint| format!("{}\0{hint}", title.unwrap_or_default()));
                both.or(title.map(str::to_owned))
            } else {
                hint.filter(|_| name != "decoration").map(str::to_owned)
            };
            let actual = scene
                .row::<exact_scene::AdvisoryTitle>(node)
                .map(|r| r.1.as_str());
            assert_eq!(actual, expected.as_deref(), "{name} at step {step}");
        }
    }
}

#[cfg(exact_access_options)]
#[test]
fn the_other_names_of_a_button_follow_its_description() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/input-labels.contract"
    ))
    .unwrap();
    let names = ["play", "clear", "next"];
    let (mut engine, mut scene, nodes) = mount(plan, &names);
    let hint = if cfg!(any(exact_host_appkit, exact_pointer_titles)) {
        "\0Word audio"
    } else {
        "Word audio"
    };
    let first = "\u{1}Play%20pronunciation\nListen%2C%20now%3A%20100%25\n\
        %E3%82%82%E3%81%86%E4%B8%80%E5%BA%A6\n";
    for (press, labels) in [(None, first), (Some(0), "\u{1}Stop\n"), (Some(1), "")] {
        if let Some(button) = press {
            let press = Event::Press {
                node: nodes[button],
            };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        assert_eq!(row(nodes[0]), Some(format!("{hint}{labels}")));
        assert_eq!(row(nodes[1]).as_deref(), Some("\u{1}Plain%20names\n"));
        assert_eq!(row(nodes[2]), None);
    }
}

#[cfg(exact_access_options)]
#[test]
fn the_value_of_a_button_leaves_its_name_alone() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/button-value.contract"
    ))
    .unwrap();
    let (mut engine, mut scene, nodes) = mount(plan, &["edit", "meaning", "next"]);
    for (value, meaning) in [("せい", "raw"), ("なま, 100%", ""), ("", "")] {
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        // An empty value keeps its part, so that a host drops the last one.
        assert_eq!(row(nodes[0]), Some(format!("\u{1}\u{1}\u{1}{value}")));
        assert_eq!(row(nodes[1]), Some(format!("\u{1}\u{1}\u{1}{meaning}")));
        assert_eq!(row(nodes[2]), None);
        let label = scene.row::<exact_scene::Label>(nodes[0]);
        assert_eq!(label.unwrap().1, "Edit reading for 生");
        if !value.is_empty() {
            let press = Event::Press { node: nodes[0] };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[cfg(all(exact_access_options, not(exact_host_appkit)))]
#[test]
fn the_start_of_a_touch_follows_the_page() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/activation-point.contract"
    ))
    .unwrap();
    let (mut engine, mut scene, nodes) = mount(plan, &["wave", "marker", "back", "take", "clip"]);
    for share in ["0.8", "0.25"] {
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        let drags = if share == "0.8" {
            "\ndrag 0.5 0 0.5 0 Clip\ndrag 0.5 0 0 0 Handle"
        } else {
            ""
        };
        let wave = format!(
            "\u{1}\u{1}{share} 0 0.4 0{drags}\ndrop 0.05 0 0.5 0 Insert before\ndrop 0.95 0 0.5 0 Insert after"
        );
        assert_eq!(row(nodes[0]), Some(wave));
        let clip = (share == "0.8").then_some(
            "\u{1}\u{1}\ndrag 0.5 0 0.5 0 Lift\ndrop 0.05 0 0.5 0 Before\ndrop 0.95 0 0.5 0 After",
        );
        assert_eq!(row(nodes[4]).as_deref(), clip);
        assert_eq!(row(nodes[1]).as_deref(), Some("\u{1}\u{1}1 0 0 8"));
        assert_eq!(row(nodes[2]), None);
        // A plain text has its own access row, and a place that is no point leaves the middle.
        let take = (share == "0.8").then_some("\u{1}\u{1}0 0 1 0");
        assert_eq!(row(nodes[3]).as_deref(), take);
        assert!(scene.row::<exact_scene::Authored>(nodes[3]).is_some());
        if share == "0.8" {
            let press = Event::Press { node: nodes[2] };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[test]
fn a_stepper_moves_by_whole_steps_and_stops_at_the_last() {
    use exact_scene::{FormControl, Text};
    let plan = contract::compile(
        r#"component Deck:
  state perDay = 10
  state log = ""
  action choose(n: number):
    perDay = n
  action commit(n: number):
    log = `${log}${n} `
  view:
    column:
      input type="range" appearance="-exact-stepper" min=5 max=32 step=5 value=perDay input=choose change=commit aria-label="New cards" aria-valuetext=`${perDay} cards` testId="deck"
      text log testId="log"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["deck", "log"]);
    let deck = scene.item(ids[0]).unwrap().node;
    assert_eq!(Kind::of(deck.kind), Some(Kind::Stepper));
    for (sent, kept, spoken) in [("15", 15., "15 cards"), ("32", 30., "30 cards")] {
        for kind in [NativeEvent::ControlInput, NativeEvent::ControlChange] {
            let event = Event::Native {
                target: Target::new(scene.header.revision, deck.node, deck.generation),
                kind,
                request: 0,
                value: sent.into(),
            };
            assert_eq!(engine.post(event), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        let row = scene.row::<FormControl>(deck.node).unwrap().0;
        assert_eq!((row.value, row.min, row.max, row.step), (kept, 5., 32., 5.));
        assert_eq!(scene.row::<Text>(deck.node).unwrap().1, spoken);
    }
    assert_eq!(scene.row::<Text>(ids[1]).unwrap().1, "15 30 ");
}

#[cfg(exact_access_focus)]
#[test]
fn a_group_hears_when_voiceover_comes_and_goes() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/access-focus.contract"
    ))
    .unwrap();
    let names = ["previous", "next", "page", "article", "note", "log"];
    let (mut engine, mut scene, ids) = mount(plan, &names);
    let node = |scene: &Snapshot, name: &str| {
        let at = names.iter().position(|n| *n == name).unwrap();
        scene.item(ids[at]).map(|item| item.node)
    };
    let previous = node(&scene, "previous").unwrap();
    let visit = |target, value: &str| Event::Native {
        target,
        kind: NativeEvent::AccessibilityFocus,
        request: 0,
        value: value.into(),
    };
    let mut heard = String::new();
    for (place, change) in [
        ("previous", "reader+ bar+ "),
        ("next", ""),
        ("page", ""),
        ("article", "bar- "),
        ("next", "bar+ "),
        ("note", "bar- reader- "),
        ("previous", "reader+ bar+ "),
        // VoiceOver stopped.
        ("", "bar- reader- "),
    ] {
        let on = node(&scene, if place.is_empty() { "log" } else { place }).unwrap();
        let revision = scene.header.revision;
        let target = Target::new(revision, on.node, on.generation);
        let event = visit(target, if place.is_empty() { "none" } else { "" });
        assert_eq!(engine.post(event), Verdict::Queued);
        engine.run();
        apply_next(&mut engine, &mut scene);
        if change.is_empty() {
            assert_eq!(scene.header.revision, revision);
        }
        heard.push_str(change);
        assert_eq!(
            scene.row::<exact_scene::Text>(ids[5]).unwrap().1,
            heard,
            "{place}"
        );
    }
    // A listener that left the page hears nothing more, and the one around it still does.
    let target = Target::new(scene.header.revision, previous.node, previous.generation);
    assert_eq!(engine.post(visit(target, "")), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    assert_eq!(
        engine.post(Event::Press {
            node: previous.node
        }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    assert!(node(&scene, "previous").is_none());
    // A stop report may still name the removed button as its carrier.
    let target = Target::new(scene.header.revision, previous.node, previous.generation);
    assert_eq!(engine.post(visit(target, "none")), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    heard.push_str("reader+ bar+ reader- ");
    assert_eq!(scene.row::<exact_scene::Text>(ids[5]).unwrap().1, heard);
}

/// A host has no native control to read the number of a spinbutton that the app draws.
#[test]
fn an_own_spinbutton_speaks_its_text_or_its_number() {
    use exact_scene::Text;
    let plan = contract::compile(
        r#"component Order:
  state quantity = 1
  action adjust(key: string):
    quantity = key == "ArrowUp" ? quantity + 1 : quantity - 1
  view:
    column:
      column role="spinbutton" tabindex=0 keydown=adjust aria-label="Boxes" aria-valuenow=quantity aria-valuetext=(quantity == 1 ? "1 box" : "") testId="boxes":
        text "Boxes"
      column role="group" aria-valuetext="Other" testId="group":
        text "Other"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["boxes", "group"]);
    engine.install_key_receiver();
    let boxes = scene.item(ids[0]).unwrap().node;
    assert_eq!(scene.row::<Text>(boxes.node).unwrap().1, "1 box");
    assert!(scene.row::<Text>(ids[1]).is_none());
    for (key, spoken) in [("ArrowUp", "2"), ("ArrowUp", "3"), ("ArrowDown", "2")] {
        let event = Event::Native {
            target: Target::new(scene.header.revision, boxes.node, boxes.generation),
            kind: NativeEvent::Key,
            request: 0,
            value: format!("{key}\n{key}\nfalse\nfalse"),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.row::<Text>(boxes.node).unwrap().1, spoken);
    }
}

#[test]
fn only_an_alert_that_asks_for_it_is_critical() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      dialog id="plain" role="alertdialog" aria-label="Delete?" testId="plain":
        text "The row goes."
        button "Cancel" commandfor="plain" command="close"
      dialog id="lost" role="alertdialog" -exact-severity="critical" aria-label="Quit?" testId="lost":
        text "The last save failed."
        button "Cancel" commandfor="lost" command="close"
"#,
    )
    .unwrap();
    let (_, scene, nodes) = mount(plan, &["plain", "lost"]);
    let critical = |node: u32| {
        let row = scene.row::<exact_scene::Authored>(node).unwrap().0;
        row.state & exact_scene::state::CRITICAL != 0
    };
    assert_eq!([0, 1].map(|i| critical(nodes[i])), [false, true]);
}

/// Bit 9 says that there is a neutral value, and bits 10 to 31 say where on the track it is.
#[test]
fn slider_neutral_value_follows_its_bounds_and_clears_without_moving_the_thumb() {
    use exact_scene::FormControl;
    let plan = contract::compile(
        r#"component Player:
  state slowest = 0.5
  state anchor = "1"
  action widen:
    slowest = 0
  action leave:
    anchor = "5"
  action clear:
    anchor = ""
  view:
    column:
      input type="range" min=slowest max=2 step=0.25 value=1.25 -exact-neutral-value=anchor aria-label="Speed" testId="speed"
      button "Widen" press=widen testId="widen"
      button "Leave" press=leave testId="leave"
      button "Clear" press=clear testId="clear"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["speed", "widen", "leave", "clear"]);
    let neutral = |scene: &Snapshot| {
        let row = scene.row::<FormControl>(ids[0]).unwrap().0;
        assert_eq!((row.value, row.max, row.step), (1.25, 2., 0.25));
        assert_eq!(row.flags & 511, 4);
        let part = f64::from(row.flags >> 10) / f64::from(u32::MAX >> 10);
        (row.flags & (1 << 9) != 0).then_some((part * 1e6).round())
    };
    assert_eq!(neutral(&scene), Some(333_333.));
    for (button, expected) in [(1, Some(500_000.)), (2, Some(1_000_000.)), (3, None)] {
        assert_eq!(
            engine.post(Event::Press { node: ids[button] }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(neutral(&scene), expected);
    }
}

#[test]
fn a_select_says_that_its_options_open_as_a_page_or_show_on_a_wheel() {
    use exact_scene::FormControl;
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(
        path,
        r#"component App:
  state voice = "Alto"
  view:
    column:
      select bind=voice navigationPresentation="push" aria-label="Voice" testId="page":
        option "Alto" value="Alto"
      select bind=voice appearance="-exact-wheel" aria-label="Voice" testId="wheel":
        option "Alto" value="Alto"
      select bind=voice aria-label="Voice" testId="menu":
        option "Alto" value="Alto"
"#,
    );
    let checked = session.check_target(path, Some("ios"), &mut Default::default());
    let Ok(contract::PortCompiled::Ordinary(plan, _)) = checked else {
        panic!("the app compiles for iOS")
    };
    let (_, scene, ids) = mount(plan, &["page", "menu", "wheel"]);
    let flags = |id| scene.row::<FormControl>(id).map(|row| row.0.flags);
    assert_eq!(flags(ids[0]), Some(1 << 9));
    assert_eq!(flags(ids[1]), None);
    assert_eq!(flags(ids[2]), Some(1 << 10));
    assert_eq!(scene.window_frame(ids[2]).unwrap().3, 216.);
}

#[test]
fn slider_value_text_follows_the_page_and_clears_without_moving_the_thumb() {
    use exact_scene::{FormControl, Text};
    let plan = contract::compile(
        r#"component Seek:
  state page = 2
  state describe = true
  action choose(n: number):
    page = n
  action clear:
    describe = false
  view:
    column:
      input type="range" min=1 max=5 step=1 value=page input=choose aria-label="Page" aria-valuetext=(describe ? `${page} of 5` : "") testId="page"
      button "Clear" press=clear testId="clear"
"#,
    ).unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["page", "clear"]);
    let page = scene.item(ids[0]).unwrap().node;
    assert_eq!(scene.row::<Text>(page.node).unwrap().1, "2 of 5");
    let choose = Event::Native {
        target: Target::new(scene.header.revision, page.node, page.generation),
        kind: NativeEvent::ControlInput,
        request: 0,
        value: "3".into(),
    };
    let clear = Event::Press { node: ids[1] };
    for (event, expected) in [(choose, Some("3 of 5")), (clear, None)] {
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        let text = scene.row::<Text>(page.node).map(|r| r.1.as_str());
        assert_eq!(text, expected);
        assert_eq!(scene.row::<FormControl>(page.node).unwrap().0.value, 3.);
    }
}

#[cfg(exact_access_focus)]
#[test]
fn a_refused_focus_change_retries_only_the_listeners_still_waiting() {
    let plan = contract::compile(
        r#"component App:
  state n = 0.5
  state log = ""
  action toggle:
    n = n == 1 ? 0.5 : 1
  action visit(place: string, within: bool):
    log = `${log}${place}${within ? "+" : "-"}`
  view:
    column:
      column accessibilityfocuschange=visit("outer"):
        button "Toggle" press=toggle testId="inside" accessibilityfocuschange=visit(range(n).join(","))
      text log testId="outside"
"#,
    ).unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["inside", "outside"]);
    for (at, verdict, heard) in [
        (0, Verdict::CommitRefused, "outer+"),
        (0, Verdict::Accepted, "outer+0+"),
        (1, Verdict::CommitRefused, "outer+0+"),
        (1, Verdict::Accepted, "outer+0+0-outer-"),
    ] {
        let node = scene.item(ids[at]).unwrap().node;
        assert_eq!(
            engine.post(Event::Native {
                target: Target::new(scene.header.revision, node.node, node.generation),
                kind: NativeEvent::AccessibilityFocus,
                request: 0,
                value: "".into(),
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), verdict);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.row::<exact_scene::Text>(ids[1]).unwrap().1, heard);
        if at == 0 || verdict == Verdict::CommitRefused {
            assert_eq!(engine.post(Event::Press { node: ids[0] }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[cfg(exact_access_focus)]
#[test]
fn a_refused_frame_moves_no_accessibility_focus() {
    use exact_engine_api::ShownInputs;
    let plan = contract::compile(
        r#"component App:
  state n = 0
  state log = ""
  action next:
    n = n + 1
  action visit(within: bool):
    log = `${log}${within ? "+" : "-"}`
  view:
    column:
      column accessibilityfocuschange=visit:
        button "Next" press=next testId="inside"
      text log testId="log"
      text `${n}`
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["inside", "log"]);
    let identity = engine.shown_identity();
    assert_eq!(engine.post(Event::Press { node: ids[0] }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let refused = engine.take_revision().unwrap().unwrap().header;
    let receipt = Acknowledgement::new(refused.session, refused.revision, refused.generation);
    assert_eq!(engine.refuse(receipt), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    let generation = scene.item(ids[0]).unwrap().node.generation;
    for (revision, verdict, heard) in [
        (refused.revision, Verdict::Dropped, ""),
        (scene.header.revision, Verdict::Accepted, "+"),
    ] {
        let event = Event::Native {
            target: Target::new(revision, ids[0], generation),
            kind: NativeEvent::AccessibilityFocus,
            request: 0,
            value: "".into(),
        };
        assert_eq!(
            engine.post_shown(identity, revision, generation, event),
            Verdict::Queued
        );
        assert_eq!(engine.run(), verdict);
        assert_eq!(engine.slot_by_name("log").unwrap().as_str(), Some(heard));
    }
}

#[cfg(exact_access_focus)]
#[test]
fn a_sibling_fence_forgets_the_accessibility_cursor() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/access-focus.contract"
    ))
    .unwrap();
    let app = exact_core_engine::ExactApp::new(plan.clone());
    let (mut engine, mut scene, ids) = mount(plan, &["article", "log"]);
    engine.attach_app(app.clone(), false, || {});
    for count in 1..=2 {
        let on = scene.item(ids[0]).unwrap().node;
        let event = Event::Native {
            target: Target::new(scene.header.revision, on.node, on.generation),
            kind: NativeEvent::AccessibilityFocus,
            request: 0,
            value: "".into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(
            scene.row::<exact_scene::Text>(ids[1]).unwrap().1,
            "reader+ ".repeat(count)
        );
        if count == 1 {
            app.broadcast_fence(0, "/".into());
            assert!(engine.sync_auth_fence());
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[test]
fn slider_appearance_changes_without_moving_the_playhead() {
    use exact_scene::FormControl;
    let plan = contract::compile(
        r#"component Player:
  state seconds = 30
  state compact = false
  action toggle:
    compact = !compact
  view:
    column:
      input type="range" max=120 bind=seconds aria-label="Playback" testId="seek" appearance=(compact ? "-exact-thumbless" : "auto")
      Seek(look=(compact ? some("-exact-thumbless") : none))
      button "Toggle" press=toggle testId="toggle"
component Seek(look: string?):
  view:
    input type="range" max=120 value=30 aria-label="Preview" testId="preview" appearance=(look ?? "auto")
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["seek", "toggle", "preview"]);
    let plain = scene.row::<FormControl>(ids[0]).unwrap().0;
    assert_eq!((plain.flags, plain.value), (4, 30.));
    for flags in [4 | (1 << 3), 4] {
        assert_eq!(engine.post(Event::Press { node: ids[1] }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        let row = scene.row::<FormControl>(ids[0]).unwrap().0;
        let preview = scene.row::<FormControl>(ids[2]).unwrap().0;
        assert_eq!((preview.flags, preview.value), (flags, 30.));
        assert_eq!(
            (row.flags, row.value, row.max, row.step),
            (flags, 30., 120., 1.)
        );
    }
}

#[test]
fn slider_limits_follow_downloads_and_snap_inward_on_the_original_grid() {
    use exact_scene::{FormControl, SliderLimits};
    let plan = contract::compile(
        r#"component Player:
  state position = 120
  state available = 183
  action extend:
    available = 240
  view:
    column:
      input type="range" min=0 max=600 step=5 bind=position -exact-enabled-min=12 -exact-enabled-max=available aria-label="Position" testId="position"
      button "Extend" press=extend testId="extend"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["position", "extend"]);
    let slider = scene.item(ids[0]).unwrap().node;
    let check = |scene: &Snapshot, value, available| {
        let track = scene.row::<FormControl>(slider.node).unwrap().0;
        let limits = scene.row::<SliderLimits>(slider.node).unwrap().0;
        assert_eq!((track.min, track.max, track.value), (0., 600., value));
        assert_eq!((limits.min, limits.max), (15., available));
    };
    check(&scene, 120., 180.);
    assert_eq!(engine.post(Event::Press { node: ids[1] }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    check(&scene, 120., 240.);
    for (sent, kept) in [("500", 240.), ("0", 15.)] {
        let event = Event::Native {
            target: Target::new(scene.header.revision, slider.node, slider.generation),
            kind: NativeEvent::ControlInput,
            request: 0,
            value: sent.into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        check(&scene, kept, 240.);
    }
}

#[test]
fn slider_drops_input_when_no_step_is_available() {
    use exact_scene::SliderLimits;
    for bounds in [
        "min=0 max=600 step=5 -exact-enabled-min=11 -exact-enabled-max=14",
        "min=0 max=600 step=\"any\" -exact-enabled-min=14 -exact-enabled-max=11",
        "min=120 max=120 step=5 -exact-enabled-max=110",
    ] {
        let plan = contract::compile(&format!(
            r#"component Player:
  state position = 120
  view:
    input type="range" {bounds} bind=position aria-label="Position" testId="position"
"#
        ))
        .unwrap();
        let (mut engine, scene, ids) = mount(plan, &["position"]);
        let slider = scene.item(ids[0]).unwrap().node;
        let limits = scene.row::<SliderLimits>(slider.node).unwrap().0;
        assert!(limits.min > limits.max);
        let event = Event::Native {
            target: Target::new(scene.header.revision, slider.node, slider.generation),
            kind: NativeEvent::ControlInput,
            request: 0,
            value: "500".into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Dropped);
        assert!(engine.take_revision().unwrap().is_none());
    }
}

#[test]
fn a_slider_beyond_f32_keeps_finite_numbers() {
    use exact_scene::{FormControl, SliderLimits};
    let plan = contract::compile(
        r#"component App:
  view:
    input type="range" min=-1e50 max=1e50 step=1e45 value=1e48 -exact-enabled-max=1e49 aria-label="Level" testId="level"
"#,
    )
    .unwrap();
    let (_, scene, ids) = mount(plan, &["level"]);
    let row = scene.row::<FormControl>(ids[0]).unwrap().0;
    let most = f32::MAX / 2.;
    assert_eq!(
        (row.min, row.max, row.value, row.step),
        (-most, most, most, most)
    );
    assert!((row.max - row.min).is_finite());
    let limits = scene.row::<SliderLimits>(ids[0]).unwrap().0;
    assert_eq!((limits.min, limits.max), (-most, most));
}

#[test]
fn slider_limits_reject_nonfinite_endpoints() {
    use exact_scene::{Side, SliderLimits};
    assert!(SliderLimits::new(1, f32::NAN, 5.).validate().is_err());
    assert!(SliderLimits::new(1, 0., f32::INFINITY).validate().is_err());
}
