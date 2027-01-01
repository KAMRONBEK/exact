#![cfg(target_os = "macos")]

//! End-to-end iOS compile, P9 symbol-isolation, and real iOS Simulator runtime probe tests for
//! native tactile press feedback (`Table::PressFeedback`) and CSS keyframe / exit animations
//! (`Table::KeyframeAnim`, `apple/motion/MotionHost.swift`, generated `MotionWire.swift`).

#[path = "motion_ios/probe.rs"]
mod probe;

use exact_apple_tool::build::{self, Options};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn apple_list_pixels_and_press_bounds_follow_the_top_hinge() {
    let dir = tempfile::tempdir().unwrap();
    let header = dir.path().join("Scene.h");
    let app = dir.path().join("main.swift");
    let host = dir.path().join("Mac.swift");
    let probe = dir.path().join("probe");
    fs::write(&header, exact_scene::NATIVE_C_HEADER).unwrap();
    fs::write(
        &app,
        concat!(
            include_str!("motion_ios/ListPixels.swift"),
            "\ncheckListPixels()\n"
        ),
    )
    .unwrap();
    fs::write(
        &host,
        concat!(
            "import AppKit\nlet macListTransitions = false\n",
            include_str!("../../../host/macos/swift/ScaleFactors.swift"),
            include_str!("../../../host/macos/swift/BoxList.swift")
        ),
    )
    .unwrap();
    let status = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "6",
            "-Xcc",
            "-DEXACT_BOX_TRANSFORMS",
            "-import-objc-header",
        ])
        .arg(header)
        .arg(repo_root().join("apple/transform/BoxList.swift"))
        .arg(host)
        .arg(app)
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(probe).status().unwrap().success());
}

fn list_midpoints() -> String {
    use exact_kernel_style::svg::TransformList;
    [
        ("none", "skewX(-3deg) scaleY(1.06)"),
        ("translateX(12px) rotate(1turn) scaleX(3)", "none"),
        (
            "skew(14deg, 6deg) skewY(30deg)",
            "skew(4deg, -2deg) skewY(-10deg)",
        ),
        ("matrix(-2, 0, 1, 1, 4, 0)", "matrix(0, 1, -1, 0, 6, 12)"),
    ]
    .map(|(from, to)| {
        let from = TransformList::parse(from).unwrap();
        let to = TransformList::parse(to).unwrap();
        let m = from.between(&to, 0.5).matrix();
        format!("({:?}, {:?}, {m:?})", from.css(), to.css())
    })
    .join(", ")
}

fn nm_symbols(binary: &Path) -> String {
    let out = Command::new("xcrun")
        .args(["nm", binary.to_str().unwrap()])
        .output()
        .expect("xcrun nm");
    assert!(
        out.status.success(),
        "xcrun nm failed on {}: {}",
        binary.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

// Swift can abbreviate Motion in MotionWire and MotionHost when the module
// name starts with Motion. Keep both names visible in nm and the link map.
const MOTION_APP_NAME: &str = "press-keyframes";
const MOTION_APP_SOURCE: &str = r##"keyframes onboardingIn
  from opacity=0 translate="0 12px"
  to opacity=1 translate="0 0"

keyframes cardExit
  from opacity=1 scale=1
  to opacity=0 scale=0.92

component App
  state still = false
  state show = true
  action toggle
    still = !still
    show = !show
  view
    column width=320 height=480 background-color="#ffffff"
      box animation-timeline="auto" animation=(still ? "none" : "onboardingIn 400ms ease-out 120ms both") width=280 height=80 background-color="#f3f4f6" border-radius=12
        text "Welcome"
      if show
        box -exact-exit-animation="cardExit 200ms ease-in forwards" width=280 height=60 background-color="#dbeafe" border-radius=8
          text "Leaving card"
      button press=toggle -exact-press-opacity=0.72 width=200 height=48 background-color="#2563eb" border-radius=10
        :active
          scale=0.96
          background-color="light-dark(#1d4ed8, #1e40af)"
        text "Continue" color="#ffffff"
"##;

fn compile_contract(name: &str, source: &str) -> exact_apple_tool::Result<PathBuf> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let app_dir = tmp.path().join(name);
    fs::create_dir_all(&app_dir).map_err(|e| e.to_string())?;
    let contract_path = app_dir.join("app.contract");
    fs::write(&contract_path, source).map_err(|e| e.to_string())?;
    build::compile_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        &contract_path,
    )?;
    Ok(build::product_directory("compile-only")
        .join(format!("simulator-{name}-release"))
        .join("ExactHello.o"))
}

#[test]
fn applier_remove_captures_exit_motion_before_retiring_navigation_or_image() {
    let applier_apply =
        fs::read_to_string(repo_root().join("apple/swift/ApplierMount.swift")).unwrap();
    let (_, remove_body) = applier_apply
        .split_once("func remove(_ id: UInt32,")
        .expect("func remove in ApplierMount.swift");
    let (remove_body, _) = remove_body
        .split_once("private func namesItself(")
        .expect("the method after removePresentation in ApplierMount.swift");
    let prep = remove_body
        .find("prepareExitMotionHook(")
        .expect("prepareExitMotionHook call in remove()");
    let cancel_img = remove_body
        .find("cancelImage()")
        .expect("cancelImage call in remove()");
    let retire_nav = remove_body
        .find("retireNavigationView(")
        .expect("retireNavigationView call in remove()");
    let retire_motion = remove_body
        .find("retireMotionHook(")
        .expect("retireMotionHook call in remove()");
    assert!(
        prep < cancel_img && prep < retire_nav && retire_nav < retire_motion,
        "prepareExitMotionHook ({prep}) must run before cancelImage ({cancel_img}) and retireNavigationView ({retire_nav}), before retireMotionHook ({retire_motion})"
    );
    let row_recycle = fs::read_to_string(repo_root().join("apple/swift/RowRecycle.swift")).unwrap();
    assert!(
        !row_recycle.contains("layer.removeAllAnimations()"),
        "RowRecycle.swift must not unconditionally call layer.removeAllAnimations() for non-motion list apps"
    );
    assert!(
        row_recycle.contains("resetPooledLayerMotion("),
        "RowRecycle.swift must delegate pooled layer animation cleanup to opt-in resetPooledLayerMotion"
    );
}

#[test]
fn ios_admits_scroll_driven_motion_without_a_scroll_handler() {
    let plan = contract::compile(r#"keyframes fade
  from opacity=0
  to opacity=1
component App
  view
    column timeline-scope="--swipe"
      scroll height=100 scroll-timeline="--swipe x"
        text "Food" animation="fade 1s linear both" animation-timeline="--swipe" animation-range="0px 16px"
        box view-timeline="--card x 10% 4px" animation="fade 1s linear both" animation-timeline="--card" animation-range="entry 0% entry 100%"
      box animation="fade 1s linear(0, .8 50%, 1) both" animation-timeline="--swipe"
"#).unwrap();
    exact_apple_tool::admit_ios_plan(&plan, &repo_root().join("apps/hello"), false).unwrap();
    assert!(!exact_apple_tool::selection::reports(&plan));
    for key in ["style.scroll_timeline_name", "style.scroll_timeline_axis"] {
        let (actual, hint) = exact_apple_tool::admit::format_refusal_guidance(key);
        assert_eq!(actual.as_deref(), Some(key));
        assert!(hint.unwrap().contains("iOS"));
    }
    let guidance = exact_apple_tool::admit::format_refusal_guidance;
    let hint = guidance("value.style.animation_timeline").1.unwrap();
    assert!(hint.contains("view-timeline-inset"), "{hint}");
    for key in [
        "style.view_timeline_name",
        "style.view_timeline_axis",
        "style.view_timeline_inset",
    ] {
        let (actual, hint) = guidance(key);
        assert_eq!(actual.as_deref(), Some(key));
        assert!(hint.unwrap().contains("scroll"));
    }
}

#[test]
fn ios_press_feedback_and_keyframes_app_compiles_with_motion_symbols() {
    let obj = compile_contract(MOTION_APP_NAME, MOTION_APP_SOURCE).expect(
        "iOS app with press feedback, conditional keyframes, and exit animation must compile",
    );
    let syms = nm_symbols(&obj);
    assert!(syms.contains("Departure"), "exit app lost its presenter");
    let host_count = syms.lines().filter(|l| l.contains("MotionHost")).count();
    let wire_count = syms.lines().filter(|l| l.contains("MotionWire")).count();
    assert!(
        host_count > 0 && wire_count > 0,
        "motion app object must link MotionHost (>0, got {host_count}) and MotionWire (>0, got {wire_count})"
    );
    let capture = b"drawViewHierarchyInRect:afterScreenUpdates:";
    let bytes = fs::read(obj).unwrap();
    assert!(
        !bytes.windows(capture.len()).any(|word| word == capture),
        "motion without box shadows must omit hierarchy capture"
    );
}

#[test]
fn a_gesture_compiles_beside_a_scroll_timeline_with_and_without_a_drag_timeline() {
    let source = r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  state on = true
  view:
    column:
      scroll height=100 scroll-timeline="--feed y":
        text "Row" animation="fade 1s linear both" animation-timeline="--feed" animation-range="0px 16px"
      box DRAG:
        text "Card"
"#;
    for (name, drag) in [
        ("swipe-beside-scroll", r#"gesture="swipe(right)""#),
        (
            "disabled-drag",
            r#"-exact-drag-timeline=(on ? "none" : "none")"#,
        ),
        (
            "drag-beside-scroll",
            r#"gesture="swipe(right)" -exact-drag-timeline="--card x""#,
        ),
    ] {
        let source = source.replace("DRAG", drag);
        let object =
            compile_contract(name, &source).unwrap_or_else(|error| panic!("{name}: {error}"));
        let symbols = nm_symbols(&object);
        assert!(symbols.contains("MotionHost"), "{name} lost motion");
        assert!(
            !symbols.contains("Departure"),
            "{name} linked the exit presenter"
        );
    }
}

#[test]
fn ios_hello_compiles_without_motion_host_symbols() {
    let hello = repo_root().join("apps/hello/app.contract");
    build::compile_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "hello-no-motion",
        &hello,
    )
    .expect("apps/hello compiles cleanly");
    let obj = build::product_directory("compile-only")
        .join("simulator-hello-no-motion-release")
        .join("ExactHello.o");
    let syms = nm_symbols(&obj);
    for forbidden in [
        "MotionHost",
        "MotionWire",
        "ScrollTimelines",
        "syncMotionApplyHook",
        "reapplyMotionTransformsHook",
        "prepareExitMotionHook",
        "retireMotionHook",
        "resetPooledLayerMotion",
    ] {
        let count = syms.lines().filter(|l| l.contains(forbidden)).count();
        assert_eq!(
            count, 0,
            "P9 violation: apps/hello compiled object contains {count} `{forbidden}` symbols"
        );
    }
}

#[test]
fn ios_linked_products_verify_p9_motion_symbol_isolation() {
    let opts = Options {
        simulator: true,
        development: false,
        reference: false,
    };

    // 1. Linked release Mach-O product + ld64 link.map for apps/hello MUST contain 0 motion symbols.
    let hello_contract = repo_root().join("apps/hello/app.contract");
    let hello_product = build::build_app_core_from(opts, "hello-p9-motion", &hello_contract)
        .expect("link apps/hello core product");
    let hello_syms = nm_symbols(&hello_product.executable);
    let hello_bytes = fs::read(&hello_product.executable).unwrap();
    for name in [
        "style.scroll_timeline_name",
        "style.animation_timeline",
        "style.timeline_scope",
        "style.scroll_timeline_axis",
        "style.view_timeline_name",
        "style.view_timeline_axis",
        "style.view_timeline_inset",
        "style.animation_range",
        "style.drag_timeline",
        "navigationDetent.page-height",
    ] {
        assert!(
            !hello_bytes
                .windows(name.len())
                .any(|w| w == name.as_bytes()),
            "Hello retained {name} in its admission table"
        );
    }
    let hello_map = String::from_utf8_lossy(
        &fs::read(hello_product.bundle.parent().unwrap().join("link.map"))
            .expect("read apps/hello link.map"),
    )
    .into_owned();
    for forbidden in [
        "MotionHost",
        "MotionWire",
        "MotionList",
        "ScrollTimelines",
        "ViewTimeline",
        "MotionViewSource",
        "MotionAnimSpec",
        "LocalLinkTransfer",
        "fittedRouteDetent",
        "CAKeyframeAnimation",
        "UIAccessibilityIsReduceMotionEnabled",
    ] {
        let nm_count = hello_syms.lines().filter(|l| l.contains(forbidden)).count();
        assert_eq!(
            nm_count,
            0,
            "P9 violation: linked apps/hello executable {} contains {nm_count} `{forbidden}` nm symbols",
            hello_product.executable.display()
        );
        let map_count = hello_map.lines().filter(|l| l.contains(forbidden)).count();
        assert_eq!(
            map_count, 0,
            "P9 violation: apps/hello link.map contains {map_count} `{forbidden}` linked symbols"
        );
    }

    // 2. Linked release Mach-O product + ld64 link.map for a motion app MUST link MotionHost & MotionWire.
    let tmp = tempfile::tempdir().expect("tempdir");
    let app_dir = tmp.path().join(MOTION_APP_NAME);
    // A reachable hatch keeps Swift reflection metadata for the MotionList stub.
    let playback = repo_root().join("apple/tool/tests/hatches/playback");
    fs::create_dir_all(app_dir.join("modules/apple")).unwrap();
    for path in ["app.json", "modules/apple/Playback.swift"] {
        fs::copy(playback.join(path), app_dir.join(path)).unwrap();
    }
    let motion_contract = app_dir.join("app.contract");
    let source = MOTION_APP_SOURCE.replace("press=toggle", r#"press=toggle hatch="playback""#);
    fs::write(&motion_contract, source).unwrap();
    let motion_product = build::build_app_core_from(opts, "motion-p9-linked", &motion_contract)
        .expect("link motion core product");
    let motion_syms = nm_symbols(&motion_product.executable);
    let motion_bytes = fs::read(&motion_product.executable).unwrap();
    for marker in ["style.view_timeline_", "invalid view axis"] {
        assert!(
            !motion_bytes
                .windows(marker.len())
                .any(|b| b == marker.as_bytes()),
            "timed keyframes retained the view timeline reader ({marker})"
        );
    }
    assert!(
        !motion_syms.contains("ScrollTimelines"),
        "timed keyframes pulled in the scroll driver"
    );
    let ca_count = motion_syms
        .lines()
        .filter(|l| l.contains("CAKeyframeAnimation"))
        .count();
    let rm_count = motion_syms
        .lines()
        .filter(|l| l.contains("UIAccessibilityIsReduceMotionEnabled"))
        .count();
    assert!(
        ca_count > 0 && rm_count > 0,
        "linked motion executable {} must reference CAKeyframeAnimation (>0, got {ca_count}) and UIAccessibilityIsReduceMotionEnabled (>0, got {rm_count})",
        motion_product.executable.display()
    );
    let motion_map = String::from_utf8_lossy(
        &fs::read(motion_product.bundle.parent().unwrap().join("link.map"))
            .expect("read motion link.map"),
    )
    .into_owned();
    assert!(
        motion_map.contains("MotionList"),
        "the release fixture must retain the MotionList stub metadata"
    );
    for marker in ["boxListMatrix", "boxPoint"] {
        for symbols in [&hello_syms, &hello_map, &motion_syms, &motion_map] {
            assert!(
                !symbols.contains(marker),
                "unused transform list reader {marker}"
            );
        }
    }
    let host_count = motion_map
        .lines()
        .filter(|l| l.contains("MotionHost"))
        .count();
    let wire_count = motion_map
        .lines()
        .filter(|l| l.contains("MotionWire"))
        .count();
    assert!(
        host_count > 0 && wire_count > 0,
        "linked motion product link.map must contain MotionHost (>0, got {host_count}) and MotionWire (>0, got {wire_count})"
    );
}

#[test]
#[ignore = "requires macOS iOS Simulator runtime"]
fn ios_simulator_motion_host_runtime_probe() {
    probe::run_ios_simulator_motion_host_probe();
}
