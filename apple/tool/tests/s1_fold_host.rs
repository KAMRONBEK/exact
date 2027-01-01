#![cfg(target_os = "macos")]

//! LLP 1245.000 S1 and S3 on the iOS simulator, preferring Duo.
//! Compile the fold, controller and scroll hosts with navigation chrome.
//! Check segment and region changes at fixed size, controller-local insets,
//! route moves, keyboard overlap and native scroll adjustment. Negative
//! controls remove region presence, horizontal folds or local sampling.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sim_sdk() -> String {
    let out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --sdk iphonesimulator --show-sdk-path");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

fn compile_with_bridge(stubs: &Path, sdk: &str, files: &[&Path], out_bin: &Path) {
    let triple = sim_target();
    let root = repo_root();
    let dir = stubs.parent().unwrap();
    let probe_h = dir.join("ProbeBridge.h");

    let mut swift = Command::new("xcrun");
    swift
        .args(["--sdk", "iphonesimulator", "swiftc", "-parse-as-library"])
        .arg("-whole-module-optimization")
        .args(["-sdk", sdk, "-target", &triple, "-swift-version", "5"])
        .args(["-Xcc", "-DNATIVE_HINTS", "-I"])
        .arg(dir)
        .arg("-I")
        .arg(root.join("apple/include"))
        .arg("-import-objc-header")
        .arg(&probe_h);
    for flag in [
        "VIEWPORT",
        "REFERENCE",
        "NAVIGATION",
        "SCROLL",
        "NAV_CHROME",
    ] {
        swift.args(["-D", flag]);
    }
    let out = swift
        .args(files)
        .arg(stubs)
        .arg("-o")
        .arg(out_bin)
        .output()
        .expect("run swiftc");
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_on_sim(sim: &SimulatorLease, bin: &Path, case: Option<&str>) -> std::process::Output {
    Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .args(case)
        .output()
        .expect("simctl spawn")
}

const FOLD_HOST_HARNESS: &str = include_str!("navigation/FoldHostProbe.swift");

#[path = "navigation/applier_helpers.rs"]
mod applier_helpers;
#[path = "navigation/fold_seeds.rs"]
mod fold_seeds;
#[path = "support/own_simulator.rs"]
mod own_simulator;
use own_simulator::{acquire_duo_or_ios_simulator, SimulatorLease};

#[test]
fn fold_host_and_viewport_verify_regions_segments_and_w1_seeds_on_simulator_1245() {
    fold_host_probe(FOLD_HOST_HARNESS, None);
}

#[test]
fn screen_turns_match_safari_on_phone_and_pad() {
    let plan = contract::compile(
        r#"type Screen = { orientationType: string, orientationAngle: number }
component App:
  resource screen = exactViewport() as shape Screen
  view:
    text `${screen.orientationType} ${screen.orientationAngle}°`
"#,
    )
    .unwrap();
    let embedded = exact_apple_tool::build::native_session::Host::default()
        .viewport()
        .fold_env()
        .native_hints()
        .screen_orientation()
        .emit(&plan)
        .unwrap();
    let reader = embedded
        .required_sources
        .iter()
        .find(|p| p.ends_with("ScreenOrientation.swift"))
        .unwrap();
    let opening = embedded
        .swift
        .lines()
        .find(|line| line.contains("func readsOpeningDisplay("))
        .unwrap();
    // The app owns the delegate. Its callbacks forward to the mounted view.
    let probe = [
        include_str!("../../glass/Availability.swift"),
        &fs::read_to_string(reader).unwrap(),
        opening,
        include_str!("../../screen-turn/SceneGeometry.swift"),
        include_str!("navigation/ScreenTurnProbe.swift"),
    ]
    .join("\n");
    let harness = FOLD_HOST_HARNESS.replacen("@main", &probe, 1);
    fold_host_probe(&harness, Some("Screen turns passed"));
}

#[test]
fn glass_alone_reaches_the_session_before_open() {
    let applier = include_str!("../../swift/Applier.swift");
    let open = &applier
        [applier.find("  func open(").unwrap()..applier.find("  func refuse(_ message:").unwrap()];
    let probe = concat!(
        include_str!("../../glass/Availability.swift"),
        include_str!("navigation/GlassOpening.swift"),
    );
    let harness = FOLD_HOST_HARNESS
        .replace(
            "  func open(_ location: String, launching: Bool = false) {}",
            open,
        )
        .replace("  var takes = 0", "  var failure: String?\n  var takes = 0")
        .replacen("@main", probe, 1);
    fold_host_probe(&harness, Some("Glass opening passed"));
}

fn fold_host_probe(harness: &str, expected: Option<&str>) {
    let root = repo_root();
    let app_src = fs::read_to_string(root.join("apple/swift/App.swift"))
        .unwrap()
        .replacen(
            "@main\nfinal class AppDelegate",
            "final class AppDelegate",
            1,
        );
    let fold_src = fs::read_to_string(root.join("apple/fold/FoldHost.swift")).unwrap();
    let vp_src = fs::read_to_string(root.join("apple/swift/Viewport.swift")).unwrap();
    let search = include_str!("../../search/HeaderSearch.swift")
        .split_once("\n#if SCROLL && VIEWPORT\n")
        .unwrap()
        .1
        .split_once("\n  @MainActor\n  private func headerSearchOrigin")
        .unwrap()
        .0;
    let probe = include_str!("navigation/HeaderSearchOrigin.swift");
    let bounds = include_str!("../../swift/Style.swift")
        .split_once("final class SceneScroll: SceneScrollBase {")
        .unwrap()
        .1
        .split_once("  override func layoutSubviews()")
        .unwrap()
        .0;
    use fold_seeds::{CLOCK, STRIPS};
    // The viewport and the scroll position probes use different scene doubles.
    let strips = STRIPS.replace(
        "_: Snapshot, _: UInt32, _ point:",
        "_: ProbeSnapshot, _: UInt32, _ point:",
    );
    let reports = include_str!("../../swift/Reports.swift");
    let axis = &reports[reports.find("struct ScrollOrigins").unwrap()
        ..reports.find("@MainActor func reportDirectOffset").unwrap()];
    let hooks = include_str!("../src/build/window_hooks.rs");
    let clip = &hooks[hooks.find("@MainActor func stripBacking").unwrap()..];
    let clip = clip.split_once("\n\"#").unwrap().0;
    let completion = &reports[..reports.find("struct ScrollReport").unwrap()];
    let axis =
        format!("typealias ReportingScrollBase = EndRevealScroll\n\n{completion}\n{clip}\n{axis}");
    let backing = axis.replace("stripClipWidth(s as UIView, port.width)", "port.width");
    assert_ne!(backing, axis);
    let fitted = exact_apple_tool::build::emit_fitted_axis("entry.route == 3", true);
    let sheets = include_str!("navigation/SheetInsets.swift");
    let title = include_str!("navigation/TitleMotion.swift");
    let short = include_str!("navigation/ShortPages.swift");
    let chain = concat!(
        include_str!("navigation/BackTransition.swift"),
        include_str!("navigation/NativeChain.swift"),
        include_str!("navigation/ScrollPhases.swift"),
        include_str!("../../keyboard/KeyboardEdges.swift"),
        include_str!("../../swift/ScrollGeometry.swift"),
        include_str!("../../scroll/ScrollPhase.swift"),
        "extension SessionView: UIScrollViewDelegate {}\ntypealias EndRevealScrollBase = GeometryScroll\n",
        include_str!("../../reveal/EndReveal.swift"),
        include_str!("../../scroll/StatusBar.swift"),
    );
    let anim = include_str!("navigation/FoldLayoutAnimation.swift");
    let (geometry, _) = include_str!("../../motion/ReorderGesture.swift")
        .split_once("@MainActor\nclass ReorderGrip")
        .unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let classes = include_str!("../../swift/SizeClasses.swift");
    let classes_path = tmp.path().join("SizeClasses.swift");
    fs::write(&classes_path, classes).unwrap();
    let app_path = tmp.path().join("App.swift");
    let fold_path = tmp.path().join("FoldHost.swift");
    let vp_path = tmp.path().join("Viewport.swift");
    let owner_path = tmp.path().join("ContentOwners.swift");
    let pane_path = tmp.path().join("ContentPane.swift");
    let owners = concat!(
        include_str!("../../swift/ControllerSample.swift"),
        include_str!("../../swift/ContentOwners.swift")
    );
    fs::write(&owner_path, owners).unwrap();
    fs::write(&pane_path, include_str!("../../panes/ContentPane.swift")).unwrap();
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("s1_fold_host_bin");

    fs::write(&app_path, &app_src).unwrap();
    fs::write(&fold_path, &fold_src).unwrap();
    fs::write(&vp_path, &vp_src).unwrap();
    let sdk = sim_sdk();
    let source = exact_apple_tool::build::fold_sdk_source(&sdk).unwrap();
    let hinge = source.ends_with("FoldHinge.swift");
    let sidebar = if hinge {
        concat!(
            include_str!("../../panes/TabSidebar.swift"),
            include_str!("../../tabs/SidebarDelegate.swift"),
            include_str!("../../swift/ControllerBar.swift")
        )
    } else {
        ""
    };
    fs::write(
        &harness_path,
        format!("{geometry}\n{harness}\n{search}\n{probe}\n{axis}\nclass MountedScroll: ViewportScroll {{{bounds}}}\n{strips}\n{CLOCK}\n{fitted}\n{sheets}\n{title}\n{short}\n{chain}\n{sidebar}\n{anim}\nprivate let hasHingeSDK = {hinge}\n"),
    )
    .unwrap();
    let visibility = exact_apple_tool::build::wakelock::visibility_sources();
    let triple = sim_target();
    let stubs = fold_seeds::prepare_fold_bridge(tmp.path(), &root, &sdk, &triple);
    let compile = |fold: &Path, out: &Path| {
        compile_with_bridge(
            &stubs,
            &sdk,
            &[
                &source,
                &app_path,
                fold,
                &vp_path,
                &visibility[0],
                &visibility[1],
                &owner_path,
                &pane_path,
                &root.join("apple/swift/SessionChain.swift"),
                &root.join("apple/swift/NativeChain.swift"),
                &root.join("apple/panes/AdjacentBar.swift"),
                &root.join("apple/swift/ViewGeometry.swift"),
                &classes_path,
                &root.join("apple/swift/ViewMargins.swift"),
                &root.join("apple/swift/ControllerMargins.swift"),
                &harness_path,
            ],
            out,
        );
    };
    compile(&fold_path, &bin);
    if let Some(marker) = expected {
        return run_preference_probe(&bin, marker);
    }
    let (applier_bin, applier_seeds) =
        fold_seeds::compile_applier_probe(tmp.path(), &root, &sdk, &triple, &fold_path);
    let harness = fs::read_to_string(&harness_path).unwrap();
    fs::write(&harness_path, harness.replace(&axis, &backing)).unwrap();
    let backing_bin = tmp.path().join("backing_axis");
    compile(&fold_path, &backing_bin);
    let stale = harness
        .replace(
            "pendingSample = true",
            "let queued = readerRevision\n    pendingSample = true",
        )
        .replace(
            "let host = self.readerHost,",
            "let host = self.readerHost, self.readerRevision == queued,",
        );
    fs::write(&harness_path, stale).unwrap();
    let remount_bin = tmp.path().join("scroll_remount");
    compile(&fold_path, &remount_bin);
    fs::write(&harness_path, harness).unwrap();

    let seed = |file: &Path, source: &str, name: &str, target: &str, replacement: &str| {
        let changed = source.replace(target, replacement);
        assert_ne!(changed, source, "missing {name} mutation");
        fs::write(file, changed).unwrap();
        let path = tmp.path().join(name);
        compile(&fold_path, &path);
        fs::write(file, source).unwrap();
        path
    };
    let viewport_seed = |name: &str, target: &str, replacement: &str| {
        seed(&vp_path, &vp_src, name, target, replacement)
    };
    // Credited content can have zero insets underneath an obstructing keyboard.
    let mut inline_seeds: Vec<_> = [
        (
            "stale_origin",
            "shift.y += position.leading.y - before.top",
            "",
            "trailing clearance undid the native adjustment",
        ),
        (
            "double_bar",
            "if followTop {",
            "if followTop && shift.y == 0 {",
            "top padding counted the bar twice",
        ),
        (
            "lost_end",
            "prior.bottom ? !live.bottom",
            "prior.bottom ? false",
            "the returning bar lost the end",
        ),
        (
            "follow_rows",
            "if position.bottom && scroll.contentSize.height > height",
            "if false && scroll.contentSize.height > height",
            "clearance followed appended rows",
        ),
        (
            "interim_band",
            "prior == next || (paid == 0 && prior >= 0 && next >= 0)",
            "prior == next",
            "an interim owner band undid UIKit's move",
        ),
        (
            "credited_accessibility",
            "owner.scrollInsets.applied[id]?.indicators",
            "owner.scrollInsets.applied[id]?.content",
            "accessibility entered covered space",
        ),
        (
            "clipped_strip",
            "let sides = stripSides(port, lists, page)",
            "let sides = UIEdgeInsets.zero",
            "the safe-width strip clipped the next card",
        ),
        (
            "clamped_strip",
            "port.stripPosition(sides, &returning)",
            "",
            "the interim strip width became the reading position",
        ),
        (
            "late_strip",
            "rememberStripReader(.init(self))",
            "",
            "a simultaneous width change lost the reader",
        ),
        (
            "replayed_strip",
            "abs(contentOffset.x + inset.left - saved.expected) <= halfPixel",
            "true",
            "a new scroll lost to an earlier position",
        ),
        (
            "compact_strip",
            "guard moved || previous != nil else { return }",
            "_ = moved\n          return",
            "compact strip lost the reader",
        ),
        (
            "cards",
            "position.right = false",
            "position.right = true",
            "clearance followed appended cards",
        ),
        (
            "short_page",
            "&& abs(contentSize.height - bounds.height) > halfPixel",
            "&& false",
            "a short page left its bar",
        ),
        (
            "clamped_page",
            "if settle, atTop, canRestoreReader { contentOffset.y = -adjustedContentInset.top }",
            "_ = (settle, atTop)",
            "a short page left its bar, fitted sheet",
        ),
        (
            "late_page_bar",
            "clearBar(settle: false)",
            "",
            "a short page left its bar, mounted",
        ),
        (
            "moved_twice",
            "clearBar(settle: false)",
            "clearBar()",
            "a short page left its bar, mounted",
        ),
        (
            "fitting_card",
            "&& abs(contentSize.height - bounds.height) > halfPixel",
            "",
            "a fitting card moved below the bar",
        ),
        (
            "covered_strip",
            "&& safeAreaInsets.top < bounds.height / 2",
            "",
            "a strip that the bar covers moved below it",
        ),
        (
            "nested_box",
            "&& safeAreaInsets.top > 0",
            "",
            "a short box inside a page bounced",
        ),
        (
            "refresh_bounce",
            "keyboardDismissMode != .none || refreshControl != nil",
            "keyboardDismissMode != .none",
            "leaving a fitted sheet disabled refresh",
        ),
        (
            "taller_port",
            "super.frame = newValue\n        clearBar()",
            "super.frame = newValue",
            "a taller port left its page under the bar",
        ),
        (
            "missing_fitted_bounce",
            "return fittedAxis(host, route, id) == 2",
            "return false",
            "a painted fitted sheet swallowed upward drags",
        ),
        (
            "retired_bounce",
            "port?.clearsBar = false",
            "",
            "a retired page kept its bounce",
        ),
        (
            "uncovered_bounce",
            "affected.formUnion(scrollInsets.routes.keys)",
            "for (route, ids) in scrollInsets.scrolls where !hasScrollInsetBar(route) {
          affected.formUnion(ids)
        }",
            "an uncovered page kept its bounce",
        ),
    ]
    .into_iter()
    .map(|(n, o, r, e)| (viewport_seed(n, o, r), e, false, None))
    .collect();
    inline_seeds.extend(
        [
            (
                "endless_title",
                "if barMoves <= 20 { setNeedsLayout() }",
                "setNeedsLayout()",
                "a page chased its title without end",
            ),
            (
                "unreported_bar",
                "if unreported { reportLayout() }",
                "_ = unreported",
                "the title's last position went unreported",
            ),
            (
                "departed_page",
                "barMoves > 20 && window != nil",
                "barMoves > 20",
                "a page that left its window reported",
            ),
        ]
        .map(|(n, o, r, e)| (seed(&app_path, &app_src, n, o, r), e, false, None)),
    );
    for (name, target, replacement, message) in [
        (
            "missing_class",
            "traits.horizontalSizeClass.rawValue",
            "0",
            "wrong initial size classes",
        ),
        (
            "unobserved_flattened_box",
            "if #available(iOS 17, *) {",
            "if #available(iOS 17, *), host.views[node] != nil {",
            "stale horizontal size class",
        ),
    ] {
        let path = seed(&classes_path, classes, name, target, replacement);
        inline_seeds.push((path, message, false, None));
    }
    let viewport_seeds = fold_seeds::viewport_seeds(&viewport_seed);
    let animated = fold_seeds::animated_scroll_seeds(&viewport_seed);

    let mut seeds = fold_seeds::compile_seeds(
        tmp.path(),
        &fold_src,
        &fold_path,
        owners,
        &owner_path,
        &compile,
    );
    seeds.extend(viewport_seeds.into_iter().map(|(b, e, i)| (b, e, i, None)));
    inline_seeds.push((
        backing_bin,
        "the wider backing hid horizontal travel",
        false,
        None,
    ));
    inline_seeds.push((
        remount_bin,
        "pending adjustment masked the new mount",
        false,
        None,
    ));
    seeds.extend(inline_seeds);

    seeds.extend(applier_seeds.into_iter().map(|(b, e, i)| (b, e, i, None)));

    let Some(sim) = acquire_duo_or_ios_simulator() else {
        eprintln!("no iOS Simulator runtime available; verified compilation only");
        return;
    };

    let check = |path: &Path, markers: &[&str]| {
        let result = run_on_sim(&sim, path, None);
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success() && markers.iter().all(|&s| stdout.contains(s)),
            "{path:?} expected {markers:?}, got {}:\n{stdout}\n{stderr}",
            result.status
        );
        stdout.into_owned()
    };
    let stdout = check(&bin, &["S1_FOLD_HOST_SIM_PASSED", "COMPACT_SPLIT_PASSED"]);
    eprintln!("s1_fold_host stdout:\n{stdout}");
    let has_ios_27_1 = stdout.contains("IOS_27_1_APIS_EXECUTED=true");
    if stdout.contains("ANIMATED_SCROLL_EXECUTED") {
        seeds.extend(animated.into_iter().map(|(b, e, i)| (b, e, i, None)));
    }
    let markers = [
        "DIRECT_ROWS_PASSED",
        "MOVED_BOXES_PASSED",
        "FOLD_APPLIER_PASSED",
    ];
    let required = if has_ios_27_1 { 3 } else { 2 };
    check(&applier_bin, &markers[..required]);
    let mut failures = 0;
    for (seed, expected, ios_27_1_only, case) in seeds {
        if ios_27_1_only && !has_ios_27_1 {
            continue;
        }
        let result = run_on_sim(&sim, &seed, case);
        let stderr = String::from_utf8_lossy(&result.stderr);
        if result.status.success() || !stderr.contains(expected) {
            eprintln!(
                "{seed:?} expected {expected:?}, got {}: {stderr}",
                result.status
            );
            failures += 1;
        }
    }
    assert_eq!(failures, 0, "unexpected fold probe results");
}

#[test]
fn configured_hatched_buttons_stay_stable_across_fold_and_reversal() {
    let root = repo_root();
    let sdk = sim_sdk();
    let triple = sim_target();
    let tmp = tempfile::tempdir().unwrap();
    let _stubs_o = fold_seeds::prepare_fold_bridge(tmp.path(), &root, &sdk, &triple);
    let fold_path = root.join("apple/fold/FoldHost.swift");
    let (probe_bin, seeds) =
        fold_seeds::compile_button_hatch_fold_probe(tmp.path(), &root, &sdk, &triple, &fold_path);

    let Some(sim) = acquire_duo_or_ios_simulator() else {
        eprintln!("no iOS Simulator runtime available; verified compilation only");
        return;
    };
    let result = run_on_sim(&sim, &probe_bin, None);
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success() && stdout.contains("FOLD_BUTTON_HATCH_PASSED"),
        "FoldButtonHatchProbe failed ({}):\n{stdout}\n{stderr}",
        result.status
    );
    let has_ios_27_1 = stdout.contains("IOS_27_1_APIS_EXECUTED=true");
    for (seed, expected, ios_27_1_only) in seeds {
        if ios_27_1_only && !has_ios_27_1 {
            continue;
        }
        let res = run_on_sim(&sim, &seed, None);
        let err = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && err.contains(expected),
            "{seed:?} expected {expected:?}, got {}:\n{err}",
            res.status
        );
    }
}

#[test]
fn resource_preference_follows_trait_changes_at_fixed_size() {
    let sdk = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-version"])
        .output()
        .unwrap();
    assert!(sdk.status.success());
    let version = String::from_utf8(sdk.stdout).unwrap();
    if version
        .trim()
        .split('.')
        .next()
        .unwrap()
        .parse::<u32>()
        .unwrap()
        < 27
    {
        eprintln!("the resource usage trait requires the iOS 27 SDK");
        return;
    }
    preference_probe(
        &[
            "swift/ViewportPreferences.swift",
            "resource-usage/ResourceUsage.swift",
            "tool/tests/navigation/ResourceUsageProbe.swift",
        ],
        "Reduced resource usage passed",
    );
}

fn preference_probe(files: &[&str], expected: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let binary = tmp.path().join("PreferenceProbe");
    let compiled = Command::new("xcrun")
        .current_dir(repo_root().join("apple"))
        .args(["--sdk", "iphonesimulator", "swiftc", "-parse-as-library"])
        .args(["-swift-version", "5", "-target", &sim_target()])
        .args(files)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    run_preference_probe(&binary, expected);
}

fn run_preference_probe(binary: &Path, expected: &str) {
    let owned;
    let id = match std::env::var("EXACT_TEST_BOOTED_SIMULATOR") {
        Ok(id) => id,
        Err(_) => {
            let Some(device) = own_simulator::create(Path::new("xcrun"), "iPhone 18 Pro") else {
                eprintln!("no iOS simulator runtime available, verified compilation only");
                return;
            };
            owned = device;
            owned.udid.clone()
        }
    };
    let result = exact_apple_tool::simulator::simctl_output(
        &["spawn", &id, binary.to_str().unwrap()],
        std::time::Duration::from_secs(60),
    )
    .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && stdout.contains(expected),
        "{stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
