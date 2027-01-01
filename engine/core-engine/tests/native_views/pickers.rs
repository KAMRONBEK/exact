use super::*;

// Android draws its own picker button. The other hosts disable the system picker.
const LOCKED: u32 = if cfg!(exact_android_canvas) {
    exact_scene::flag::FIELDREADONLY
} else {
    exact_scene::flag::DISABLED
};

fn locks(scene: &Snapshot, id: u32) -> u32 {
    let flags = exact_scene::flag::FIELDREADONLY | exact_scene::flag::DISABLED;
    scene.item(id).unwrap().node.flags & flags
}

#[test]
fn date_picker_publishes_iso_dates_and_delivers_both_events() {
    check_picker(
        "date",
        Kind::Date,
        "2024-02-29",
        "2024-01-01",
        "2024-12-31",
        (24, 19723., 20088.),
        "2024-03-10",
    );
}

#[test]
fn time_picker_publishes_clock_minutes_and_delivers_both_events() {
    check_picker(
        "time",
        Kind::Time,
        "12:30",
        "00:00",
        "23:59",
        (24, 0., 1439.),
        "00:01",
    );
}

#[test]
fn date_time_picker_publishes_exact_minutes_and_delivers_both_events() {
    // 23:30 on day 20826 and 01:00 on the next day.
    check_picker(
        "datetime-local",
        Kind::DateTimeLocal,
        "2027-01-08T23:45",
        "2027-01-08T23:30",
        "2027-01-09T01:00",
        (24 | 1410 << 10 | 60 << 21, 20826., 20827.),
        "2027-01-09T00:30",
    );
}

fn check_picker(
    control: &str,
    kind: Kind,
    initial: &str,
    min: &str,
    max: &str,
    limits: (u32, f32, f32),
    changed: &str,
) {
    use exact_engine_api::{ShownInput, ShownInputs};
    let plan = contract::compile(&format!(r#"component App:
  state day = "{initial}"
  state log = ""
  action edit(v: string):
    day = v
    log = "input " + v
  action commit(label: string, v: string, e: InputEvent):
    if e.value == v && !e.checked:
      log = log + label + e.value
  view:
    column:
      input type="{control}" value=day min="{min}" max="{max}" input=edit change=commit(" change ") aria-label="Sample date" testId="day"
      input type="{control}" value=day readonly=true aria-label="Fixed" testId="fixed"
      text log testId="log"
"#)).unwrap();
    let mut engine = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        },
    )
    .unwrap();
    let identity = engine.shown_identity();
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| {
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}")
        };
        id
    };
    let day = find("day");
    let log = find("log");
    let fixed = find("fixed");
    let node = scene.item(day).unwrap().node;
    assert_eq!(node.kind, kind as u32);
    assert_eq!(
        scene.row::<exact_scene::Text>(day).map(|r| r.1.as_str()),
        Some(initial)
    );
    assert_eq!((locks(&scene, day), locks(&scene, fixed)), (0, LOCKED));
    let bounds = scene.row::<exact_scene::FormControl>(day).unwrap().0;
    assert_eq!((bounds.flags, bounds.min, bounds.max), limits);
    let target = Target::new(scene.header.revision, day, node.generation);
    assert!(scene.accepts_target(&target));
    assert_eq!(scene.name(day).as_deref(), Some("Sample date"));
    for kind in [NativeEvent::ControlInput, NativeEvent::ControlChange] {
        let event = Event::Native {
            target,
            kind,
            value: changed.into(),
            request: 0,
        };
        assert_eq!(
            engine.post_shown(
                identity,
                target.revision,
                target.generation,
                ShownInput::from(event)
            ),
            Verdict::Queued
        );
    }
    for _ in 0..2 {
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
    assert_eq!(scene.row::<exact_scene::Text>(day).unwrap().1, changed);
    assert_eq!(
        scene.row::<exact_scene::Text>(log).unwrap().1,
        format!("input {changed} change {changed}")
    );
}

/// An `input` for each colour that a person tries, then one `change`. HTML's `readonly` does not
/// apply to a colour.
#[cfg(not(any(exact_android_canvas, target_os = "linux")))]
#[test]
fn a_color_well_publishes_its_value_and_delivers_each_event() {
    let plan = contract::compile(
        r##"component App:
  state tint = "#336699"
  state log = ""
  action preview(v: string):
    tint = v
    log = log + "input " + v + ";"
  action save(v: string, e: InputEvent):
    log = log + "change " + e.value + ";"
  view:
    column align-items="flex-start":
      input type="color" value=tint input=preview change=save readonly=true aria-label="Tint" testId="tint"
      input type="color" alpha=true value="#ffff004d" input=preview change=save aria-label="Highlight" testId="highlight"
      text log testId="log"
"##,
    )
    .unwrap();
    let mut engine = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        },
    )
    .unwrap();
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| {
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}")
        };
        id
    };
    let (tint, log) = (find("tint"), find("log"));
    let highlight = find("highlight");
    assert!(scene.row::<exact_scene::FormControl>(tint).is_none());
    assert_eq!(
        scene
            .row::<exact_scene::FormControl>(highlight)
            .unwrap()
            .0
            .flags,
        exact_scene::FormControl::COLOR_ALPHA
    );
    let text = |scene: &Snapshot, id| scene.row::<exact_scene::Text>(id).unwrap().1.clone();
    let node = scene.item(tint).unwrap().node;
    assert_eq!(node.kind, Kind::Color as u32);
    // An `NSColorWell` is 48 by 24 points.
    let size = if cfg!(exact_host_appkit) {
        (48., 24.)
    } else {
        (36., 36.)
    };
    assert_eq!((node.width, node.height), size);
    assert_eq!(text(&scene, tint), "#336699");
    assert_eq!(scene.name(tint).as_deref(), Some("Tint"));
    for (kind, value) in [
        (NativeEvent::ControlInput, "#336600"),
        (NativeEvent::ControlInput, "#ff6600"),
        (NativeEvent::ControlChange, "#ff6600"),
    ] {
        let target = Target::new(scene.header.revision, tint, node.generation);
        let event = Event::Native {
            target,
            kind,
            value: value.into(),
            request: 0,
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
    assert_eq!(text(&scene, tint), "#ff6600");
    let drag = "input #336600;input #ff6600;change #ff6600;";
    assert_eq!(text(&scene, log), drag);
    let mut typed = |value: &str| {
        let (node, text) = (tint, value.into());
        assert_eq!(engine.post(Event::Text { node, text }), Verdict::Queued);
        engine.run()
    };
    assert_eq!(typed("red"), Verdict::CommitRefused);
    assert_eq!(typed("#ffff0099"), Verdict::CommitRefused);
    assert_eq!(typed("#00ff00"), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    assert_eq!(
        text(&scene, log),
        format!("{drag}input #00ff00;change #00ff00;")
    );
    for (value, verdict) in [
        ("#FFFF0099", Verdict::CommitRefused),
        ("#ffff0", Verdict::CommitRefused),
        ("#ffff0000", Verdict::Accepted),
        ("#ffff00", Verdict::Accepted),
    ] {
        assert_eq!(
            engine.post(Event::Text {
                node: highlight,
                text: value.into()
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), verdict);
    }
    apply_next(&mut engine, &mut scene);
    // Six digits are an opaque colour, and the well answers with eight.
    let faded = "input #ffff0000;change #ffff0000;input #ffff00ff;change #ffff00ff;";
    assert!(text(&scene, log).ends_with(faded));
}

#[test]
fn a_displayed_picker_is_held_to_its_bounds_and_step() {
    let accepts = |kind: Kind, attrs: &str, text: &str| {
        let control = match kind {
            Kind::Time => "time",
            Kind::Date => "date",
            _ => "datetime-local",
        };
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    input type=\"{control}\" {attrs} aria-label=\"At\" testId=\"at\"\n"
        ))
        .unwrap();
        let mut engine = CoreEngine::new(
            plan,
            1,
            HostInputs {
                viewport: exact_engine_api::DEFAULT_VIEWPORT,
                platform: Box::new(FixedMeasure),
                column: StyleColumn::Ios,
            },
        )
        .unwrap();
        let mut scene = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut scene);
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: "at".into(),
        }) else {
            panic!("missing at")
        };
        let bounds = scene.row::<exact_scene::FormControl>(id).unwrap().0;
        (
            <CoreEngine>::picker_accepts(kind, text, &bounds),
            bounds.step,
        )
    };
    let night = r#"min="2027-01-08T23:30" max="2027-01-09T01:00""#;
    let quarters = r#"min="08:00" step="900""#;
    let half_hours = r#"min="1969-12-31T22:30" step="1800""#;
    for (kind, attrs, step, texts) in [
        (
            Kind::DateTimeLocal,
            night,
            0.,
            &[
                ("2027-01-08T23:29", false),
                ("2027-01-08T23:30", true),
                ("2027-01-08T00:30", false),
                ("2027-01-09T00:30", true),
                ("2027-01-09T01:00", true),
                ("2027-01-09T01:01", false),
                ("2027-01-09", false),
                ("", true),
            ][..],
        ),
        (
            Kind::DateTimeLocal,
            r#"min="1970-01-01T00:00""#,
            0.,
            &[("1969-12-31T23:59", false), ("1970-01-01T00:00", true)],
        ),
        (
            Kind::DateTimeLocal,
            r#"max="1969-12-31T23:58""#,
            0.,
            &[("1969-12-31T23:58", true), ("1969-12-31T23:59", false)],
        ),
        (
            Kind::Date,
            r#"min="2024-01-31" max="2024-02-03" step="3""#,
            3.,
            &[
                ("2024-01-31", true),
                ("2024-02-01", false),
                ("2024-02-02", false),
                ("2024-02-03", true),
                ("2024-02-06", false),
            ],
        ),
        (
            Kind::Date,
            r#"step="3""#,
            3.,
            &[
                ("1969-12-29", true),
                ("1969-12-31", false),
                ("1970-01-04", true),
            ],
        ),
        (
            Kind::Time,
            quarters,
            15.,
            &[
                ("08:00", true),
                ("08:07", false),
                ("08:15", true),
                ("07:45", false),
                ("", true),
            ],
        ),
        (
            Kind::Time,
            r#"step="600""#,
            10.,
            &[("08:10", true), ("08:15", false)],
        ),
        // Steps count from `min`, and a step of 90 seconds has a whole minute every third minute.
        (
            Kind::Time,
            r#"min="08:07" step="900""#,
            15.,
            &[("08:07", true), ("08:15", false), ("08:22", true)],
        ),
        (
            Kind::Time,
            r#"min="23:10" max="01:00" step="1800""#,
            30.,
            &[("23:40", true), ("00:10", true), ("00:30", false)],
        ),
        (
            Kind::Time,
            r#"step="90""#,
            3.,
            &[("08:03", true), ("08:01", false)],
        ),
        (
            Kind::Time,
            r#"min="08:00" step="30""#,
            0.,
            &[("08:01", true)],
        ),
        // A step of one day leaves one time, and a longer one is no step.
        (
            Kind::Time,
            r#"min="08:00" step="86400""#,
            1440.,
            &[("08:00", true), ("08:01", false)],
        ),
        (
            Kind::Time,
            r#"min="08:00" step="86460""#,
            0.,
            &[("08:01", true)],
        ),
        // 2^24 minutes after 1970, and a longer step that is held to it.
        (
            Kind::DateTimeLocal,
            r#"step="1006632960""#,
            16_777_216.,
            &[("2001-11-24T20:16", true), ("2001-11-24T20:17", false)],
        ),
        (
            Kind::DateTimeLocal,
            r#"step="1006633020""#,
            16_777_216.,
            &[("2001-11-24T20:16", true), ("2001-11-24T20:17", false)],
        ),
        (
            Kind::DateTimeLocal,
            r#"step="2147483649""#,
            16_777_216.,
            &[("2001-11-24T20:16", true)],
        ),
        (
            Kind::DateTimeLocal,
            half_hours,
            30.,
            &[
                ("1969-12-31T23:00", true),
                ("1969-12-31T23:15", false),
                ("1970-01-01T00:30", true),
            ],
        ),
    ] {
        for &(text, inside) in texts {
            assert_eq!(
                accepts(kind, attrs, text),
                (inside, step),
                "{attrs}: {text}"
            );
        }
    }
}

#[test]
fn events_queued_before_a_picker_locks_are_dropped() {
    use exact_engine_api::{ShownInput, ShownInputs};
    let routed = "routes nav:\n  home \"/\"\n";
    for (routes, change) in [("", "change=late"), ("", ""), (routed, "change=late")] {
        for (control, held, chosen) in [
            ("date", "2024-02-29", "2024-03-10"),
            ("time", "12:30", "00:01"),
            ("datetime-local", "2024-02-29T12:30", "2024-03-10T00:01"),
        ] {
            let plan = contract::compile(&format!(
                r#"{routes}component App:
  state held = "{held}"
  state locked = false
  state opened = false
  action hold(v: string):
    held = v
    locked = true
  action late(v: string):
    held = ""
  action menu:
    opened = true
  view:
    column:
      input type="{control}" value=held readonly=locked input=hold {change} contextmenu=menu aria-label="Held" testId="held"
"#
            ))
            .unwrap();
            let mut engine = CoreEngine::new(
                plan,
                1,
                HostInputs {
                    viewport: exact_engine_api::DEFAULT_VIEWPORT,
                    platform: Box::new(FixedMeasure),
                    column: StyleColumn::Ios,
                },
            )
            .unwrap();
            let identity = engine.shown_identity();
            let mut scene = Snapshot::default();
            engine.open("/").unwrap();
            apply_next(&mut engine, &mut scene);
            let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
                test_id: "held".into(),
            }) else {
                panic!("missing held")
            };
            let generation = scene.item(id).unwrap().node.generation;
            let target = Target::new(scene.header.revision, id, generation);
            for (kind, value) in [
                (NativeEvent::ControlInput, chosen),
                (NativeEvent::ControlChange, chosen),
                (NativeEvent::ControlInput, held),
                (NativeEvent::Contextmenu, ""),
            ] {
                let event = Event::Native {
                    target,
                    kind,
                    value: value.into(),
                    request: 0,
                };
                let input = ShownInput::from(event);
                assert_eq!(
                    engine.post_shown(identity, target.revision, target.generation, input),
                    Verdict::Queued
                );
            }
            // Nothing is published until every event has run.
            assert_eq!(engine.run(), Verdict::Accepted);
            assert_eq!(engine.run(), Verdict::Dropped, "change {control} {routes}");
            assert_eq!(engine.run(), Verdict::Dropped, "input {control} {routes}");
            // A routed app checks its shown target against the revision still to publish.
            let menu = if routes.is_empty() || cfg!(exact_android_canvas) {
                Verdict::Accepted
            } else {
                Verdict::Dropped
            };
            assert_eq!(engine.run(), menu, "{control} {routes}");
            apply_next(&mut engine, &mut scene);
            assert_eq!(scene.row::<exact_scene::Text>(id).unwrap().1, chosen);
            assert_eq!(locks(&scene, id), LOCKED);
        }
    }
}

#[test]
fn date_suggestions_follow_the_list_without_changing_the_day() {
    let plan = contract::compile(r#"component App:
  state day = "2026-03-08"
  state restricted = true
  state history: string[] = ["2026-03-08", "2026-03-12"]
  action add:
    history = ["2026-03-08", "2026-03-12", "2026-03-15"]
    restricted = false
  view:
    column:
      input type="date" bind=day list="sessions" -exact-list-only=restricted aria-label="Day" testId="day"
      datalist id="sessions" testId="list":
        for d in history key=d:
          option value=d
      button "Add" press=add testId="add"
"#).unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["day", "list", "add"]);
    let [day, list, add] = ids[..] else {
        unreachable!()
    };
    for count in [2, 3] {
        for id in [day, list] {
            assert_eq!(
                scene.row::<exact_scene::Suggestion>(id).unwrap().1,
                "sessions"
            );
        }
        assert_eq!(scene.row::<exact_scene::Text>(day).unwrap().1, "2026-03-08");
        let options = &scene.item(list).unwrap().children;
        assert_eq!(options.len(), count);
        let last = scene
            .row::<exact_scene::Label>(*options.last().unwrap())
            .unwrap();
        let flags = scene
            .row::<exact_scene::FormControl>(day)
            .map_or(0, |r| r.0.flags);
        if count == 2 {
            assert_eq!(last.1, "2026-03-12");
            assert_eq!(flags, 1 << 5);
            assert_eq!(engine.post(Event::Press { node: add }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        } else {
            assert_eq!(last.1, "2026-03-15");
            assert_eq!(flags, 0);
        }
    }
}

#[cfg(any(exact_show_picker, not(exact_core_product)))]
#[test]
fn a_press_or_key_opens_one_picker_and_only_its_mount_gets_the_result() {
    use exact_core_engine::HostCommand::{Blur, ShowPicker};
    let plan = contract::compile(
        r#"component App:
  state shown = true
  action remove:
    shown = false
  action key(k: string):
    showPicker("time")
    showPicker("file")
  action files(items: Picked[]):
    blur()
  action choose:
    showPicker("file")
    showPicker("time")
    blur()
  view:
    column:
      button "Choose" press=choose keydown=key testId="choose"
      button "Remove" press=remove testId="remove"
      button "Menu" popovertarget="choices"
      column id="choices" popover="auto" role="menu":
        button "Import" press=choose testId="item" popovertarget="choices" popovertargetaction="hide"
      if shown:
        input type="file" id="file" display="none" change=files cancel=choose aria-label="Attachment" testId="attachment"
      input type="time" id="time" aria-label="Time"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, nodes) = mount(plan, &["choose", "attachment", "remove", "item"]);
    engine.install_key_receiver();
    let file = nodes[1];
    let native = |node, kind, value: &str| Event::Native {
        target: Target::new(
            scene.header.revision,
            node,
            scene.item(node).unwrap().node.generation,
        ),
        kind,
        request: 0,
        value: value.into(),
    };
    let key = |node| native(node, NativeEvent::Key, "Enter\nEnter\nfalse\nfalse");
    let picker = |node, file_only| ShowPicker {
        id: file,
        opener: [node, scene.item(node).unwrap().node.generation],
        file_only,
    };
    for (event, expected) in [
        (key(nodes[0]), vec![picker(nodes[0], true)]),
        (native(file, NativeEvent::FileCancel, ""), vec![Blur]),
        (
            native(nodes[3], NativeEvent::Activate, ""),
            vec![picker(nodes[3], false), Blur],
        ),
        (
            Event::Press { node: nodes[0] },
            vec![picker(nodes[0], false), Blur],
        ),
    ] {
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(engine.take_host_commands(), expected);
    }
    let generation = scene.item(file).unwrap().node.generation;
    for remove in [false, true] {
        if remove {
            assert_eq!(
                engine.post(Event::Press { node: nodes[2] }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
            assert!(scene.item(file).is_none());
        }
        // First try the right number with the wrong generation, then the original after removal.
        let target = Target::new(
            scene.header.revision,
            file,
            if remove { generation } else { generation + 1 },
        );
        let answer = Event::Native {
            target,
            kind: NativeEvent::ControlChange,
            request: 0,
            value: ["app:/tmp/picked/a/0", "one.txt", "text/plain", "1"].join("\0"),
        };
        assert_eq!(engine.post(answer), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Dropped);
        assert!(engine.take_host_commands().is_empty());
    }
}

#[cfg(any(exact_show_picker, not(exact_core_product)))]
#[test]
fn a_command_waits_for_the_projection_of_its_action() {
    use exact_core_engine::HostCommand::ShowPicker;
    for (commands, opens) in [
        (["late", "gone"], "late"),
        (["late", "file"], "late"),
        (["once", "file"], "file"),
    ] {
        let [first, second] = commands;
        let plan = contract::compile(&format!(
            r#"component App:
  state shown = false
  action choose(prefix: string):
    shown = true
    showPicker(prefix + "{first}")
    showPicker(prefix + "{second}")
  view:
    column:
      button "Choose" press=choose("") testId="choose"
      input type="file" id="file" display="none" aria-label="File" testId="file"
      input type="file" id="once" disabled=shown display="none" aria-label="Once" testId="once"
      if shown:
        input type="file" id="late" display="none" aria-label="Late" testId="late"
"#
        ))
        .unwrap();
        let (mut engine, mut scene, nodes) = mount(plan, &["choose"]);
        assert_eq!(
            engine.post(Event::Press { node: nodes[0] }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(engine.take_host_commands(), [], "{commands:?}");
        let revision = engine.take_revision().unwrap().unwrap();
        scene.apply(&revision).unwrap();
        let shown = Acknowledgement {
            session: revision.header.session,
            generation: revision.header.generation,
            revision: revision.header.revision,
        };
        assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
        let test_id = opens.into();
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id }) else {
            panic!("missing {opens}")
        };
        let opened = engine.take_acknowledged_host_commands(shown);
        assert!(
            matches!(opened[..], [ShowPicker { id, .. }] if id == node),
            "{commands:?}: {opened:?}"
        );
    }
}

#[cfg(any(exact_show_picker, not(exact_core_product)))]
const KEYS: &str = r#"component App:
  action inner(k: string, e: KeyboardEvent):
    blur()
  action outer(k: string):
    showPicker(k == "t" ? "time" : "docs")
    showPicker("docs")
  view:
    column keydown=outer keyup=outer testId="page":
      button "Go" keydown=inner testId="go"
      input id="docs" type="file" display="none" aria-label="Document" testId="docs"
      input id="time" type="time" aria-label="Time" testId="time"
"#;

/// The key route of the Linux and Windows hosts.
#[cfg(any(exact_show_picker, not(exact_core_product)))]
#[test]
fn a_display_key_opens_each_picker_as_a_press_does() {
    use exact_core_engine::HostCommand::ShowPicker;
    for event in ["keydown", "keycapture"] {
        let source = KEYS.replace("keydown=outer", &format!("{event}=outer"));
        let plan = contract::compile(&source).unwrap();
        let (mut engine, mut scene, nodes) = mount(plan, &["page", "go", "docs", "time"]);
        let [page, go, docs, time] = nodes[..] else {
            unreachable!()
        };
        let opener = [page, scene.item(page).unwrap().node.generation];
        let mut opened = |engine: &mut CoreEngine| {
            apply_next(engine, &mut scene);
            let commands = engine.take_host_commands().into_iter();
            let pickers = commands.filter(|command| matches!(command, ShowPicker { .. }));
            pickers.collect::<Vec<_>>()
        };
        // On AppKit only the file panel can consume the key, so the second request wins.
        let on_t = if cfg!(exact_host_appkit) { docs } else { time };
        for (key, repeat, opens) in [
            ("Escape", false, None),
            ("o", true, Some(docs)),
            ("o", false, Some(docs)),
            ("t", false, Some(on_t)),
        ] {
            let stroke = Some(([false; 4], repeat));
            let heard = engine.dispatch_display_key(Some(go), None, key, stroke, 0);
            assert_eq!(heard, Ok(true), "{key}");
            let expected = opens.map(|id| ShowPicker {
                id,
                opener,
                file_only: false,
            });
            assert_eq!(opened(&mut engine), Vec::from_iter(expected), "{key}");
        }
        let heard = engine.dispatch_display_release(None, None, "o", [false; 4], 0);
        assert_eq!(heard, Ok(true));
        assert_eq!(opened(&mut engine), []);
    }
}

/// The key route of the iOS, macOS and Android hosts.
#[cfg(any(exact_show_picker, not(exact_core_product)))]
#[test]
fn a_native_key_opens_a_file_picker_unless_it_is_escape() {
    use exact_core_engine::HostCommand::ShowPicker;
    let source = KEYS.replace(" keydown=inner", " keydown=outer");
    let (mut engine, mut scene, nodes) = mount(contract::compile(&source).unwrap(), &["go"]);
    engine.install_key_receiver();
    let go = nodes[0];
    for (stroke, opens) in [
        ("Escape\nEscape\nfalse", false),
        ("Shift+Escape\nEscape\nfalse", false),
        ("o\nKeyO\nfalse", true),
        ("o\nKeyO\ntrue", true),
    ] {
        let generation = scene.item(go).unwrap().node.generation;
        let target = Target::new(scene.header.revision, go, generation);
        assert_eq!(
            engine.post(Event::Native {
                target,
                kind: NativeEvent::Key,
                request: 0,
                value: stroke.into(),
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted, "{stroke:?}");
        apply_next(&mut engine, &mut scene);
        let commands = engine.take_host_commands().into_iter();
        let pickers = commands.filter(|command| matches!(command, ShowPicker { .. }));
        assert_eq!(pickers.count(), usize::from(opens), "{stroke:?}");
    }
}

#[test]
fn multiple_dates_round_trip_local_days_in_range() {
    let plan = contract::compile(r#"component App:
  state days: string[] = []
  view:
    column:
      input type="date" multiple=true min="2026-03-08" max="2026-04-02" bind=days aria-label="Days off" testId="days"
      text days.join("/") testId="chosen"
"#).unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["days", "chosen"]);
    let [field, chosen] = ids[..] else {
        unreachable!()
    };
    assert_eq!(scene.item(field).unwrap().node.height, 360.);
    assert_eq!(
        scene
            .row::<exact_scene::FormControl>(field)
            .unwrap()
            .0
            .flags,
        64 | 24
    );
    for (text, expected) in [
        ("2026-03-07", Verdict::Dropped),
        ("2026-03-08,2026-04-03", Verdict::Dropped),
        ("2026-03-08,2026-03-08", Verdict::Dropped),
        ("2026-03-08,2026-04-02", Verdict::Accepted),
        ("2026-04-02", Verdict::Accepted),
        ("", Verdict::Accepted),
    ] {
        let target = Target::new(
            scene.header.revision,
            field,
            scene.item(field).unwrap().node.generation,
        );
        assert_eq!(
            engine.post(Event::Native {
                target,
                kind: NativeEvent::ControlChange,
                value: text.into(),
                request: 0,
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), expected, "{text}");
        if expected == Verdict::Accepted {
            apply_next(&mut engine, &mut scene);
            assert_eq!(
                scene
                    .row::<exact_scene::Text>(chosen)
                    .map_or("", |r| r.1.as_str()),
                text.replace(',', "/")
            );
        }
    }
}

#[test]
fn multiple_dates_use_the_authored_height() {
    let plan = contract::compile(
        r#"style Tall:
  height=420
component App:
  view:
    column:
      input type="date" multiple=true class=Tall aria-label="Days off" testId="class"
      input type="date" multiple=true class=Tall height=400 aria-label="Work days" testId="inline"
"#,
    )
    .unwrap();
    let (_, scene, ids) = mount(plan, &["class", "inline"]);
    assert_eq!(scene.item(ids[0]).unwrap().node.height, 420.);
    assert_eq!(scene.item(ids[1]).unwrap().node.height, 400.);
}
