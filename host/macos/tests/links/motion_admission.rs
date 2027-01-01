use std::fs;

#[test]
fn macos_accepts_press_feedback_and_refuses_unsupported_keyframes() {
    let press_src = r#"component App:
  view:
    column opacity=0.9 box-shadow="0 2px 6px rgba(0, 0, 0, 0.12)":
      button -exact-press-opacity=0.72:
        text "Tap"
"#;
    let anim_src = r#"keyframes fadeIn:
  from background-color="blue"
  to opacity=1

component App:
  view:
    column opacity=0.9 box-shadow="0 2px 6px rgba(0, 0, 0, 0.12)":
      box animation="fadeIn 200ms linear forwards":
        text "Fade"
"#;
    let inert_src = r#"component App:
  view:
    column opacity=0.9 box-shadow="0 2px 6px rgba(0, 0, 0, 0.12)":
      box animation="none":
        button -exact-press-opacity=1:
          text "Inert"
"#;

    let tmp =
        std::env::temp_dir().join(format!("exact-macos-motion-refuse-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let inert_plan = contract::compile(inert_src).unwrap();
    exact_macos::admit::admit_plan(&inert_plan, &tmp, false)
        .expect("static animation=none and -exact-press-opacity=1 must stay admitted on macOS");
    let press_plan = contract::compile(press_src).unwrap();
    exact_macos::admit::admit_plan(&press_plan, &tmp, false)
        .expect("macOS draws the press feedback of a button");

    let dir = tmp.join("anim");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("app.contract"), anim_src).unwrap();
    let plan = contract::compile(anim_src).unwrap();
    let refusals = exact_macos::admit::admit_plan(&plan, &dir, false).unwrap_err();
    let needle = "Table::KeyframeAnim";
    assert!(
        refusals.iter().any(
            |r| r.key.as_deref() == Some("host.macos.keyframe-animations")
                && r.message.contains(needle)
                && r.guidance
                    .as_deref()
                    .is_some_and(|g| g.ends_with("or target iOS") && !g.contains("/ web"))
        ),
        "admit_plan must refuse the keyframes, got: {refusals:?}"
    );
    // Admission is portable. Both build commands check the host SDK first.
    if cfg!(target_os = "macos") {
        let build = exact_macos::build::build_app(&dir, &Default::default()).map(drop);
        let dev = exact_macos::build::build_or_stamp_dev_host(&dir, &tmp.join("cache")).map(drop);
        for refused in [build.unwrap_err(), dev.unwrap_err()] {
            assert!(
                refused.contains(needle) && refused.contains("fix:"),
                "a build must refuse the keyframes and name the fix, got: {refused}"
            );
        }
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn macos_plays_opacity_keyframes_only_when_selected() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    let source = r#"keyframes appear:
  from opacity=0
keyframes vanish:
  to opacity=0
component App:
  state returning = ["park"]
  view:
    column animation=(returning.includes("park") ? "appear 200ms ease both" : "none") -exact-exit-animation="vanish 350ms ease both":
      text "Card"
"#;
    let dir = tempfile::tempdir().unwrap();
    let config = MacosAppConfig::defaults_for("Favorites");
    for (src, expected) in [
        (source, true),
        (
            "component App:\n  view:\n    view animation=\"none\"\n",
            false,
        ),
    ] {
        let plan = contract::compile(src).unwrap();
        exact_macos::admit::admit_plan(&plan, dir.path(), false).unwrap();
        let (_, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(swift.contains("enum MotionWire"), expected);
        assert!(swift.contains("let macScaleKeyframes: Bool = false"));
        assert_eq!(swift.contains("CAKeyframeAnimation"), expected);
        assert_eq!(swift.contains("var factors: CGPoint {"), expected);
        assert!(!swift.contains("var planarAngle: CGFloat"));
    }
    for exits in [false, true] {
        let src = if exits {
            source.to_owned()
        } else {
            source.replace(r#" -exact-exit-animation="vanish 350ms ease both""#, "")
        };
        let plan = contract::compile(&src).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let flags = exact_macos::build::swift_defines(&selected);
        assert_eq!(flags.iter().any(|flag| flag == "MAC_EXITS"), exits);
        let (_, swift) = emit_links(&selected);
        assert!(swift.contains("#if MAC_EXITS\n      var turn: Turn?"));
    }
    for attr in ["", " -exact-animation-start-time=250"] {
        let timed = source.replace("column animation", &format!("column{attr} animation"));
        let plan = contract::compile(&timed).unwrap();
        exact_macos::admit::admit_plan(&plan, dir.path(), false).unwrap();
        let (header, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(header.contains("clock_origin("), !attr.is_empty());
        assert_eq!(swift.contains("resumeTimedAnimations"), !attr.is_empty());
    }
    for (opacity, play, expected) in [
        ("", "reverse both", false),
        (" opacity=0", "reverse both", true),
        (" opacity=0", "both", false),
    ] {
        let plan = contract::compile(&format!(
            r#"keyframes fadeAway:
  from visibility="visible"
  to visibility="hidden"{opacity}
component App:
  view:
    box animation="fadeAway 600ms {play}"
"#
        ))
        .unwrap();
        let (header, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(
            header.contains("clock_origin("),
            expected,
            "{opacity} {play}"
        );
        assert_eq!(swift.contains("resumeTimedAnimations"), expected);
    }
    let bad = contract::compile(
        &source.replace("from opacity=0", "from opacity=0 background-color=\"blue\""),
    )
    .unwrap();
    let errors = exact_macos::admit::admit_plan(&bad, dir.path(), false).unwrap_err();
    assert!(errors
        .iter()
        .any(|r| r.key.as_deref() == Some("host.macos.keyframe-animations")));
}

#[test]
fn macos_admits_scale_alongside_planar_rotate_and_translate_keyframes() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    let source = r#"keyframes spin:
  from rotate="0deg" scale=0.5
  to rotate="360deg"
keyframes toast:
  from opacity=0 translate="0px 8px"
  to opacity=1 translate="0px 0px"
keyframes away:
  to opacity=0 translate="0% 50%" scale=0
component App:
  view:
    column:
      view width=20 height=20 animation="spin 800ms linear infinite"
      view width=120 height=40 animation="toast 200ms ease-out both" -exact-exit-animation="away 150ms ease-in forwards"
"#;
    let dir = tempfile::tempdir().unwrap();
    let plan = contract::compile(source).unwrap();
    exact_macos::admit::admit_plan(&plan, dir.path(), false)
        .expect("scale, planar rotate and translate keyframes must be admitted on macOS");
    let (_, swift) = emit_links(&select_for_plan(
        &plan,
        &MacosAppConfig::defaults_for("Motion"),
        true,
    ));
    assert!(
        swift.contains("CAValueFunction(name: axis ?? .rotateZ)")
            && swift.contains("CAKeyframeAnimation")
    );
    assert!(swift.contains("let macScaleKeyframes: Bool = true"));
    assert!(swift.contains("let macScalePairs: Bool = false"));
    let pair = contract::compile(&source.replace("scale=0.5", "scale=\"0.4 0.55\"")).unwrap();
    exact_macos::admit::admit_plan(&pair, dir.path(), false).unwrap();
    let config = MacosAppConfig::defaults_for("Motion");
    let (_, swift) = emit_links(&select_for_plan(&pair, &config, true));
    assert!(swift.contains("let macScalePairs: Bool = true"));
    // A keyframe with one factor still takes the box's own two.
    for (scale, pairs) in [("0.5", false), ("\"1 1\"", false), ("\"1 0.5\"", true)] {
        let plan = contract::compile(
            &source.replace("view width=20", &format!("view scale={scale} width=20")),
        )
        .unwrap();
        let (_, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert!(
            swift.contains(&format!("let macScalePairs: Bool = {pairs}")),
            "{scale}"
        );
        assert_eq!(
            swift.matches("var factors: CGPoint {").count(),
            1,
            "{scale}"
        );
    }
    for unsupported in [
        source.replace("scale=0.5", "background-color=\"green\""),
        source.replace("to opacity=0", "to opacity=0 background-color=\"red\""),
    ] {
        let plan = contract::compile(&unsupported).unwrap();
        let errors = exact_macos::admit::admit_plan(&plan, dir.path(), false).unwrap_err();
        assert!(errors
            .iter()
            .any(|r| r.key.as_deref() == Some("host.macos.keyframe-animations")));
    }
    // Keyframes carry only planar angles. Contract refuses an axis before any host.
    for axis in ["rotate=\"x 360deg\"", "transform=\"rotateX(360deg)\""] {
        let source = source.replace("rotate=\"360deg\"", axis);
        assert!(
            contract::compile(&source).is_err(),
            "{axis} must stay refused"
        );
    }
}

#[test]
fn macos_refuses_a_mirrored_box() {
    let dir = tempfile::tempdir().unwrap();
    for (scale, admitted) in [
        ("\"1 0.5\"", true),
        ("-1", true),
        ("\"-1 -0.5\"", true),
        ("\"0 1\"", true),
        ("\"-1 1\"", false),
        ("(on ? \"1 -1\" : \"1\")", false),
    ] {
        let source = format!("component App:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    button aria-label=\"Flip\" press=flip:\n      box width=20 height=20 scale={scale}\n");
        let plan = contract::compile(&source).unwrap();
        let result = exact_macos::admit::admit_plan(&plan, dir.path(), false);
        assert_eq!(result.is_ok(), admitted, "{scale}: {result:?}");
        if let Err(errors) = result {
            assert_eq!(errors[0].key.as_deref(), Some("host.macos.mirrored-scale"));
        }
    }
}

/// AppKit's materials are uniform, so a fading blur must not turn into one of them.
#[test]
fn macos_refuses_a_progressive_blur_and_keeps_the_other_materials() {
    let admit = |material: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    column:\n      button \"Flip\" press=flip\n      row backgroundMaterial={material}:\n        text \"Bar\"\n"
        ))
        .unwrap();
        exact_macos::admit::admit_plan(&plan, std::path::Path::new("."), false)
    };
    for material in ["\"thin\"", "\"none\"", "(on ? \"glass\" : \"sidebar\")"] {
        admit(material).unwrap();
    }
    // The compiler cannot list the words a conditional write leaves in a state.
    let written = "component App:\n  state bar = \"thin\"\n  action flip:\n    bar = bar == \"thin\" ? \"regular\" : \"thin\"\n  view:\n    column:\n      button \"Flip\" press=flip\n      row backgroundMaterial=bar:\n        text \"Bar\"\n";
    let admit_state = |source: &str| {
        let plan = contract::compile(source).unwrap();
        exact_macos::admit::admit_plan(&plan, std::path::Path::new("."), false)
    };
    admit_state(written).unwrap();
    let blurs = written.replace("\"regular\"", "\"progressive-blur\"");
    assert_eq!(admit_state(&blurs).unwrap_err().len(), 1);
    for material in [
        "\"progressive-blur\"",
        "(on ? \"progressive-blur\" : \"thin\")",
    ] {
        let refusals = admit(material).unwrap_err();
        assert_eq!(refusals.len(), 1, "{refusals:?}");
        assert_eq!(
            refusals[0].key.as_deref(),
            Some("host.macos.progressive-blur")
        );
        assert_eq!(refusals[0].sites.len(), 1);
        assert!(refusals[0].guidance.as_deref().unwrap().contains("`thin`"));
    }
}

#[test]
fn macos_follows_horizontal_swipes_only() {
    use exact_macos::{
        admit_plan,
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    let source = r#"keyframes grade:
  from opacity=0
  to opacity=1
component App:
  view:
    box gesture="swipe(both)" -exact-drag-timeline="--grade x":
      text "Good" animation="grade 1s linear both" animation-timeline="--grade" animation-range="0px 64px"
"#;
    let dir = tempfile::tempdir().unwrap();
    let config = MacosAppConfig::defaults_for("Cards");
    for (timeline, enabled) in [("--grade", true), ("auto", false)] {
        let plan = contract::compile(
            &source.replace("timeline=\"--grade\"", &format!("timeline=\"{timeline}\"")),
        )
        .unwrap();
        admit_plan(&plan, dir.path(), false).unwrap();
        let (_, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(swift.contains("class MacTimelines"), enabled);
        assert_eq!(swift.contains("class MacSwipeInput"), enabled);
        if enabled {
            // A swipe and its return need only the consumers of the card that moved.
            let follow = swift.split_once("func follow(_ source:").unwrap().1;
            let body = follow.split_once("\n  }").unwrap().0;
            assert!(!body.contains("rows[source]"), "{body}");
            assert!(!swift.contains("view: ViewTimeline?)]]"));
            assert!(!swift.contains("timelineMotionChanged"));
        }
    }
    for (before, after, key) in [
        ("--grade x", "--grade y", "drag-timeline"),
        ("swipe(both)", "photo-transform()", "drag-timeline"),
        ("0px 64px", "0px 50%", "drag-timeline-range"),
        (
            "timeline=\"--grade\"",
            "timeline=\"view(10%)\"",
            "animation_timeline",
        ),
    ] {
        let plan = contract::compile(&source.replace(before, after)).unwrap();
        let errors = admit_plan(&plan, dir.path(), false).unwrap_err();
        assert!(errors.iter().any(|r| r.key.as_deref().is_some_and(|k| k.ends_with(key)) && r.guidance.is_some()), "{errors:?}");
    }
}

#[test]
fn macos_links_only_the_timeline_sources_an_animation_can_read() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    let config = MacosAppConfig::defaults_for("Strip");
    for (name, clock, view) in [
        ("auto", false, false),
        ("--strip", true, false),
        ("--card", true, true),
        ("view(x)", true, true),
    ] {
        let source = format!(
            r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    scroll height=100 scroll-timeline="--strip x":
      box view-timeline="--card x" animation="fade 1s linear both" animation-timeline="{name}"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let (_, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(swift.contains("class MacTimelines"), clock, "{name}");
        assert_eq!(
            swift.contains("let named = ScrollProgress("),
            clock,
            "{name}"
        );
        assert_eq!(swift.contains("struct ViewTimeline {"), view, "{name}");
        assert_eq!(swift.contains("view = MotionViewSource("), view, "{name}");
        assert!(!swift.contains("class MacSwipeInput"));
    }
}

#[test]
fn text_shadow_refusals_name_a_label_with_visible_overflow() {
    let dir = tempfile::tempdir().unwrap();
    for (element, key) in [
        (r#"text "7" overflow="hidden""#, "value.style.shadow_clip"),
        ("column", "value.style.text_shadow"),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    {element} text-shadow=\"0 1px 3px black\"\n"
        ))
        .unwrap();
        let errors = exact_macos::admit_plan(&plan, dir.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|e| {
                e.key.as_deref() == Some(key)
                    && e.guidance.as_deref()
                        == Some(
                            "Apply `text-shadow` to a standalone text label with visible overflow.",
                        )
            }),
            "{errors:?}"
        );
    }
}

#[test]
fn text_shadow_requires_static_digits() {
    let dir = tempfile::tempdir().unwrap();
    for mode in ["numeric", "numeric-countdown"] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    text "78" -exact-content-transition="{mode}" text-shadow="0 1px 3px black"
"#
        ))
        .unwrap();
        let errors = exact_macos::admit_plan(&plan, dir.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|e| {
                e.key.as_deref() == Some("style.content_transition")
                    && e.guidance.as_deref().is_some_and(|hint| {
                        hint.contains("-exact-content-transition") && hint.contains("text-shadow")
                    })
            }),
            "{errors:?}"
        );
    }
}
