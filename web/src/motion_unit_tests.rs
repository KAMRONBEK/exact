use super::*;

#[test]
fn a_recognizer_edit_gets_a_new_wasm_target() -> std::io::Result<()> {
    use std::{ffi::OsStr, fs};

    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for package in ["web/motion", "motion", "color", "num"] {
        fs::create_dir_all(root.join(package).join("src"))?;
        fs::write(root.join(package).join("Cargo.toml"), "")?;
    }
    for file in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
        fs::write(root.join(file), "")?;
    }
    fs::create_dir(root.join("motion/src/gesture"))?;
    let file = root.join("motion/src/gesture/runtime.rs");
    fs::write(&file, "old")?;
    let (first, _) = motion_build(root, root)?;
    fs::write(&file, "new")?;
    let (second, cargo) = motion_build(root, root)?;
    assert_ne!(second, first);
    let env: BTreeMap<_, _> = cargo.get_envs().collect();
    for key in ["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"] {
        assert_eq!(env[OsStr::new(key)], Some(second.as_os_str()), "{key}");
    }
    fs::write(file, "old")?;
    assert_eq!(motion_build(root, root)?.0, first);
    fs::write(root.join("rust-toolchain.toml"), "new pin")?;
    assert_ne!(motion_build(root, root)?.0, first);
    Ok(())
}

#[test]
fn a_page_measures_its_elements_or_keeps_the_rules_of_a_swipe_only_when_it_says_so() {
    for (gesture, measures, cancels, cues) in [
        ("swipe(both, knee=25%, commit=200)", true, false, false),
        ("swipe(both, knee=64, commit=200)", false, false, false),
        ("swipe(both, cancel-press=knee)", false, true, false),
        ("swipe(both, haptic=none)", false, false, true),
        ("pan(x)", false, false, false),
    ] {
        let source =
            format!("component App:\n  view:\n    box gesture=\"{gesture}\" width=\"50%\"\n");
        let plan = contract::compile(&source).unwrap();
        let motion = Motion::admit(&Plan::new(&plan), &mut Default::default());
        assert!(motion.surface);
        assert!(!motion.retune, "{gesture}");
        assert_eq!(motion.percent_knee, measures, "{gesture}");
        assert_eq!(motion.cancel_press, cancels, "{gesture}");
        assert_eq!(motion.swipe_haptic, cues, "{gesture}");
    }
}

#[test]
fn a_page_finds_the_centre_of_a_photo_only_for_its_gesture() {
    for (gesture, centered) in [
        (r#""photo-transform""#, true),
        (r#""tap(taps=2); photo-transform(max-scale=3)""#, true),
        (r#"(n > 1 ? "photo-transform" : "pan(x)")"#, true),
        ("`photo-transform(max-scale=${n})`", true),
        (r#""swipe(both, knee=64, commit=200)""#, false),
    ] {
        let source = format!(
            "component App:\n  state n = 1\n  action more:\n    n = n + 1\n  view:\n    column:\n      button \"Try photo-transform\" press=more\n      box gesture={gesture} width=50\n"
        );
        let plan = contract::compile(&source).unwrap();
        let motion = Motion::admit(&Plan::new(&plan), &mut Default::default());
        assert!(motion.surface);
        assert_eq!(motion.centered, centered, "{gesture}");
    }
}

#[test]
fn a_fixed_swipe_beside_a_changing_sheet_needs_no_retune_module() {
    for (gesture, retune) in [
        (
            r#"(n > 0 ? "detents(height, 60, 200)" : "detents(height, 60, 300)")"#,
            false,
        ),
        ("spec", true),
        ("`swipe(right, knee=${n})`", true),
    ] {
        let source = format!(
            r#"component App:
  state n = 40
  state spec = "swipe(left)"
  view:
    column:
      box gesture="swipe(right)"
      box gesture={gesture}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let motion = Motion::admit(&Plan::new(&plan), &mut Default::default());
        assert_eq!(motion.retune, retune, "{gesture}");
    }
}

#[test]
fn only_a_page_with_a_drag_timeline_pays_for_one() {
    let source = r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    column timeline-scope="--grade":
      box gesture="swipe(right)"@drag:
        text "Good" animation="fade 1s linear both" animation-timeline="--grade" animation-range="0px 64px"
"#;
    let publish = |drag: &str| {
        let source = source.replace("@drag", drag);
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let files = crate::prepare(&request).unwrap().files.into_values();
        files
            .map(|file| String::from_utf8_lossy(&file).into_owned())
            .collect::<String>()
    };
    let named = publish(r#" -exact-drag-timeline="--grade x""#);
    let plain = publish("");
    for part in [
        "--exact-at",
        "--exact-progress",
        "--exact-scope",
        "resolveDrags",
        "exact-scope",
    ] {
        assert!(named.contains(part), "{part}");
        assert!(!plain.contains(part), "{part}");
    }
    assert!(plain.contains("animation-timeline:--grade"));
}

#[test]
fn a_drag_timeline_on_the_web_needs_a_drag_and_a_range_in_pixels() {
    let source = r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    box gesture="swipe(right)" -exact-drag-timeline="--grade x":
      text "Good" animation="fade 1s linear both" animation-timeline="--grade" animation-range="0px 64px"
"#;
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let check = |from: &str, to: &str| {
        assert!(source.contains(from));
        crate::check_source(&request.app.join("app.contract"), &source.replace(from, to))
    };
    assert!(check("", "").is_empty(), "{:?}", check("", ""));
    for same in ["--grade inline", "--grade X", "NONE"] {
        let found = check("--grade x", same);
        assert!(found.is_empty(), "{same}: {found:?}");
    }
    for (from, to, message) in [
        ("swipe(right)", "tap(taps=2)", "would stand still"),
        ("--grade x", "--grade y", "would stand still"),
        ("0px 64px", "0% 50%", "two lengths"),
        ("box gesture", "box animation=\"fade 1s\" animation-timeline=\"--grade\" animation-range=\"0px 9px\" gesture", "on its own drag"),
    ] {
        let found = check(from, to);
        let said = found.iter().any(|d| d.message.contains(message));
        assert!(said && found[0].range.is_some(), "{to}: {found:?}");
    }
}

#[test]
fn apple_gestures_builds_on_static_web_with_motion_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("apple-gestures");
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/apple-gestures");
    let html = crate::tests::publish(&app, &output);
    let engine = crate::tests::addressed(&output, "motion.*.wasm").unwrap();
    let module = crate::tests::addressed(&output, "exact-motion.*.mjs").unwrap();
    let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
    assert!(
        html.contains(&format!("import('/{}')", name(&module))),
        "{html}"
    );
    assert!(html.contains(&format!(
        r#"<link rel="preload" as="fetch" href="/{}" crossorigin>"#,
        name(&engine)
    )));
    let source = std::fs::read_to_string(&module).unwrap();
    assert!(source.contains(&format!("URL('{}'", name(&engine))));
    for gesture in [
        "swipe(both, knee=64, commit=110, resistance=0.2)",
        "detents(translate, -220, -110, 0, resistance=0.2, scroll=handoff)",
    ] {
        assert!(html.contains(gesture), "{html}");
    }
    assert!(
        html.contains("data-reorderfor") || html.contains("single-list"),
        "{html}"
    );
}

#[test]
fn gestures_stand_beside_an_embedded_module() {
    let compiled = contract::compile("component App:\n  view:\n    text \"A\"\n").unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.facts.motion.wasm = true;
    plan.facts.motion.module = "motion.mjs".into();
    assert!(super::runtime(&plan).contains("import('/motion.mjs')"));
    plan.facts.route_options.embedded = true;
    let folder = crate::embed_build::root(&plan);
    assert_ne!(folder, "/");
    assert!(super::runtime(&plan).contains(&format!("import('{folder}motion.mjs')")));
}
