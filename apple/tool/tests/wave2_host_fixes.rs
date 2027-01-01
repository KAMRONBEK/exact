#![cfg(target_os = "macos")]

//! Automated iOS Simulator regression tests for Wave 2 Apple host fixes (`LLP 1245`):
//! compiles the real production Swift files for `iphonesimulator` and runs them on a real
//! iOS Simulator via `xcrun simctl spawn`, each paired with a W1 negative control seed:
//! 1. `NativeAppearance.swift`: `cssCanTraverse` and `cssCanReceive` safely return `false`
//!    when a view's node was removed from the snapshot instead of force-unwrapping `s.node(id)!`.
//!    An editor takes focus through a pass-through ancestor and no other disabled one.
//! 2. `Observation.swift` + `Accessibility.swift`: `rect(_:)` sanitizes `NaN`/`Infinity` so
//!    `JSONSerialization` never raises `NSInvalidArgumentException`, and `statusProjection`
//!    calls `shouldAnnounceLiveText` to debounce rapid streaming live-region updates.
//! 3. `TextMeasurement.swift` + `TextMeasureTypography.swift` + `Typography.swift`:
//!    `MeasurementFont` preserves `family`, `stretch`, `optical`, `ligatures`, `variations`,
//!    and `features`, resolving matching fonts while preserving the tabular-nums ASCII fast path.
//! 4. `Style.swift`: `SceneScroll` and `SceneBox` apply rounded corner clipping when
//!    `border-radius` + clipping (`overflow: hidden`/`scroll`) are present, and clear corner
//!    clipping when paint/radius is removed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use own_simulator::{acquire_simulator, SimulatorLease};

#[path = "appearance/accent.rs"]
mod accent;
#[path = "navigation/bar_title_arrangement.rs"]
mod bar_title_arrangement;
#[path = "appearance/native_appearance.rs"]
mod native_appearance;
#[path = "support/own_simulator.rs"]
mod own_simulator;
#[path = "navigation/readout_bar_seeds.rs"]
mod readout_bar_seeds;
#[path = "navigation/spring_link.rs"]
mod spring_link;
#[path = "typography/text_measurement.rs"]
mod text_measurement;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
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

fn run_on_sim(sim: &SimulatorLease, bin: &Path) -> std::process::Output {
    Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .output()
        .expect("simctl spawn")
}

fn compile_swift(files: &[&Path], defines: &[&str], out_bin: &Path) {
    let sdk = sim_sdk();
    let triple = sim_target();
    let mut args = vec![
        "swiftc".to_owned(),
        "-parse-as-library".to_owned(),
        "-sdk".to_owned(),
        sdk,
        "-target".to_owned(),
        triple,
        "-swift-version".to_owned(),
        "5".to_owned(),
    ];
    for def in defines {
        args.push("-D".to_owned());
        args.push((*def).to_owned());
    }
    for file in files {
        args.push(file.to_str().unwrap().to_owned());
    }
    args.push("-o".to_owned());
    args.push(out_bin.to_str().unwrap().to_owned());
    let out = Command::new("xcrun")
        .args(&args)
        .output()
        .expect("run swiftc");
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---------------------------------------------------------------------------
// 2. Observation.swift non-finite rect JSON guard + Accessibility.swift
//    live-region debounce wiring (shouldAnnounceLiveText) & safe frame guard
// ---------------------------------------------------------------------------

const ACCESS_OBS_HARNESS: &str = include_str!("accessibility/LiveRegion.swift");

#[test]
fn nonfinite_rect_json_guard_and_live_region_debounce_pass_with_w1_seeds() {
    let obs_src = fs::read_to_string(repo_root().join("apple/swift/Observation.swift")).unwrap();
    let acc_src =
        fs::read_to_string(repo_root().join("apple/accessibility/Accessibility.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let obs_path = tmp.path().join("Observation.swift");
    let acc_path = tmp.path().join("Accessibility.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("access_obs_fix");
    let separator = repo_root().join("apple/accessibility/Separator.swift");
    let identifiers = repo_root().join("apple/swift/NoTestIdentifiers.swift");

    fs::write(&obs_path, &obs_src).unwrap();
    fs::write(&acc_path, &acc_src).unwrap();
    fs::write(&harness_path, ACCESS_OBS_HARNESS).unwrap();
    let defines = [
        "ACCESSIBILITY",
        "STATUS_ANNOUNCEMENTS",
        "STATUS_OBSERVATION",
    ];
    let compile = |observation: &Path, access: &Path, output: &Path| {
        compile_swift(
            &[observation, access, &separator, &identifiers, &harness_path],
            &defines,
            output,
        );
    };
    compile(&obs_path, &acc_path, &bin);

    // W1 seed 1: raw Double.init in Observation.swift must fail non-finite rect test.
    let seeded_obs = obs_src.replacen(
        "  guard !r.isNull else { return [0.0, 0.0, 0.0, 0.0] }\n  return [r.minX, r.minY, r.width, r.height].map { $0.isFinite ? Double($0) : 0.0 }",
        "  [r.minX, r.minY, r.width, r.height].map(Double.init)",
        1,
    );
    assert_ne!(
        seeded_obs, obs_src,
        "W1 rect() anchor must exist in Observation.swift"
    );
    let seeded_obs_path = tmp.path().join("ObservationSeed.swift");
    let seeded_obs_bin = tmp.path().join("access_obs_seed_rect");
    fs::write(&seeded_obs_path, &seeded_obs).unwrap();
    compile(&seeded_obs_path, &acc_path, &seeded_obs_bin);

    // W1 seed 2: bypassing shouldAnnounceLiveText in Accessibility.swift must fail debounce test.
    let seeded_acc = acc_src.replacen(
        "return self.shouldAnnounceLiveText(",
        "return true || self.shouldAnnounceLiveText(",
        1,
    );
    assert_ne!(
        seeded_acc, acc_src,
        "W1 shouldAnnounceLiveText call site anchor must exist in Accessibility.swift"
    );
    let seeded_acc_path = tmp.path().join("AccessibilitySeed.swift");
    let seeded_acc_bin = tmp.path().join("access_obs_seed_live");
    fs::write(&seeded_acc_path, &seeded_acc).unwrap();
    compile(&obs_path, &seeded_acc_path, &seeded_acc_bin);

    let dropped = acc_src.replacen("holdLiveText(id, for: 0.35 - elapsed)", "", 1);
    assert_ne!(dropped, acc_src);
    let dropped_path = tmp.path().join("Dropped.swift");
    let dropped_bin = tmp.path().join("dropped");
    fs::write(&dropped_path, dropped).unwrap();
    compile(&obs_path, &dropped_path, &dropped_bin);

    let ungrouped = acc_src.replace("return changed + groups", "return changed");
    assert_ne!(ungrouped, acc_src);
    let ungrouped_path = tmp.path().join("Ungrouped.swift");
    let ungrouped_bin = tmp.path().join("ungrouped");
    fs::write(&ungrouped_path, ungrouped).unwrap();
    compile(&obs_path, &ungrouped_path, &ungrouped_bin);

    let group_seeds = [
        (
            "if passive { return [element] }",
            "if passive && !forAutomation { return [element] }",
            "empty tabs, automation true",
        ),
        (
            "covered?.contains(child) != true, accessExposed(child",
            "accessExposed(child",
            "covered button",
        ),
        (
            "silentDivider || spokenByParagraph",
            "false && silentDivider || spokenByParagraph",
            "silent divider",
        ),
        (
            "spokenByParagraph(self, child, false)",
            "false",
            "paragraph text",
        ),
        (
            "role.access?.element == false && !named(child, role)",
            "false",
            "empty tabs, automation false",
        ),
    ];
    let seeded_groups = group_seeds
        .iter()
        .enumerate()
        .map(|(i, (old, new, failure))| {
            let changed = acc_src.replacen(old, new, 1);
            assert_ne!(changed, acc_src, "missing group seed {old}");
            let output = tmp.path().join(format!("group_{i}"));
            fs::write(&seeded_acc_path, changed).unwrap();
            compile(&obs_path, &seeded_acc_path, &output);
            (output, failure)
        })
        .collect::<Vec<_>>();

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("OBSERVATION_AND_LIVE_REGION_PASSED"),
        "Observation + Accessibility test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    for (binary, failure) in seeded_groups {
        let result = run_on_sim(&sim, &binary);
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(*failure),
            "expected {failure}, got {error}"
        );
    }

    let silent = run_on_sim(&sim, &dropped_bin);
    assert!(
        !silent.status.success()
            && String::from_utf8_lossy(&silent.stderr)
                .contains("the last quick update must be heard once"),
        "expected a lost last update, got {silent:?}"
    );
    let missing = run_on_sim(&sim, &ungrouped_bin);
    assert!(
        !missing.status.success()
            && String::from_utf8_lossy(&missing.stderr)
                .contains("alert lost or duplicated its message"),
        "expected a missing grouped alert, got {missing:?}"
    );
    let res_obs = run_on_sim(&sim, &seeded_obs_bin);
    assert!(
        !res_obs.status.success(),
        "W1 seeded Observation.swift without finite guard MUST fail"
    );
    let res_acc = run_on_sim(&sim, &seeded_acc_bin);
    assert!(
        !res_acc.status.success(),
        "W1 seeded Accessibility.swift bypassing shouldAnnounceLiveText MUST fail"
    );
    assert!(
        String::from_utf8_lossy(&res_acc.stderr)
            .contains("rapid mid-sentence tokens must be debounced"),
        "unexpected live-region seed stderr: {}",
        String::from_utf8_lossy(&res_acc.stderr)
    );
}

// ---------------------------------------------------------------------------
// 4. Style.swift: rounded corner clipping on SceneScroll and SceneBox
// ---------------------------------------------------------------------------

#[path = "navigation/style_harness.rs"]
mod style_harness;

#[test]
fn style_rounded_corner_clipping_on_scene_scroll_and_box_with_w1_seed() {
    let style_src = fs::read_to_string(repo_root().join("apple/swift/Style.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let style_path = tmp.path().join("Style.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("style_corner_clip");

    fs::write(&style_path, &style_src).unwrap();
    fs::write(&harness_path, style_harness::source()).unwrap();
    let modes = &["BOX_PAINT", "NAV_CHROME", "VIEWPORT", "SCROLL"];
    let contained_modes = &["BOX_PAINT", "NAV_CHROME", "SCROLL"];
    let visibility = repo_root().join("apple/development/Visibility.swift");
    let label = repo_root().join("apple/controls/ControlLabel.swift");
    let snap = tmp.path().join("Snap.swift");
    let reveal = tmp.path().join("Reveal.swift");
    fs::write(&snap, include_str!("../../swift/Snap.swift")).unwrap();
    fs::write(&reveal, include_str!("../../swift/Reveal.swift")).unwrap();
    let offset = repo_root().join("apple/reveal/RevealOffset.swift");
    let compile = |style: &Path, out: &Path, modes: &[&str]| {
        compile_swift(
            &[
                style,
                &visibility,
                &label,
                &harness_path,
                &snap,
                &reveal,
                &offset,
            ],
            modes,
            out,
        );
    };
    compile(&style_path, &bin, modes);
    let contained = tmp.path().join("contained");
    compile(&style_path, &contained, contained_modes);

    let seeded_style = style_src.replacen(
        "let rounded = radii.contains(where: isRounded)",
        "let rounded = false",
        1,
    );
    assert_ne!(
        seeded_style, style_src,
        "W1 Style rounded clip anchor must exist"
    );
    let seeded_path = tmp.path().join("StyleSeed.swift");
    let seeded_bin = tmp.path().join("style_corner_clip_seed");
    fs::write(&seeded_path, &seeded_style).unwrap();
    compile(&seeded_path, &seeded_bin, modes);

    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    for binary in [&bin, &contained] {
        let res = run_on_sim(&sim, binary);
        let stdout = String::from_utf8_lossy(&res.stdout);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            res.status.success() && stdout.contains("STYLE_ROUNDED_CORNER_CLIP_PASSED"),
            "Style rounded corner clip failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
    }
    let seeded_res = run_on_sim(&sim, &seeded_bin);
    assert!(
        !seeded_res.status.success(),
        "W1 seeded Style.swift omitting rounded corner clipping MUST fail"
    );
    for (name, anchor, replacement, expected) in [
        (
            "outer_port",
            "portBorder = CGFloat(b)",
            "portBorder = 0",
            "port missed its padding edge",
        ),
        (
            "border_hit",
            "return bounds.insetBy(dx: -portBorder, dy: -portBorder).contains(point)",
            "return bounds.contains(point)",
            "border lost its pan",
        ),
        (
            "row_hit",
            "&& !view.bounds.contains(point)",
            "&& false",
            "border lost its pan",
        ),
        (
            "exact_column",
            "size == port || placement(id)?.1.insetBy(dx: border, dy: border).size == port",
            "size == port",
            "snapped width added a mask",
        ),
        (
            "glass_resize",
            "border > 0 ? snapshot?.node(id)?.frame.size ?? bounds.size : bounds.size",
            "bounds.size",
            "glass clip used stale height",
        ),
        (
            "resizing",
            "size == port || placement(id)?.1.insetBy(dx: border, dy: border).size == port",
            "abs(size.width - width) < 1, abs(size.height - view.bounds.height) < 1",
            "resized border used the wrong bounds",
        ),
        (
            "paint_grid",
            "b * 64 == (Float(layer.borderWidth) * 64).rounded()",
            "CGFloat(b) == layer.borderWidth",
            "fractional border masked",
        ),
        (
            "paging",
            "origin: scrollBorder(scroll)",
            "origin: 0",
            "border disabled paging",
        ),
        (
            "snap",
            "inset.left + credit.left + border",
            "inset.left + credit.left",
            "border shifted snap",
        ),
        (
            "reveal",
            "let local = rect.offsetBy(dx: -border, dy: -border)",
            "let local = rect",
            "border shifted reveal",
        ),
        (
            "lost_title",
            "return CGRect(x: original.minX, y: 0, width: original.width, height: edge)",
            "return original",
            "selected list stopped below the large title",
        ),
        (
            "short_sheet",
            "sheet || !chromeCoversWindow",
            "!chromeCoversWindow",
            "sheet list tracked the collapsed safe top",
        ),
        (
            "sheet_sibling",
            "snapshot.children(route).filter({ $0 != row.header }) == [id]",
            "true",
            "sheet moved a sibling under the bar",
        ),
        (
            "short_clip",
            "fullListClip(id, r)",
            "false",
            "logical clip cut off the last rows",
        ),
        (
            "wrong_reader",
            "row.title_mode == 1, row.scroll == id, row.bar != 2",
            "row.title_mode == 1, row.bar != 2",
            "unselected list moved under the bar",
        ),
        (
            "missed_policy",
            "for row in revision.scroll_policies { candidate(row.node) }",
            "",
            "policy edit missed the selected list",
        ),
        (
            "ignored_gap",
            "rect.minY == parent.safeAreaInsets.top,",
            "true,",
            "authored gap was removed",
        ),
        (
            "rounded_title",
            "paintRadii(paint).contains(where: isRounded)",
            "false",
            "rounded list lost its boundary",
        ),
        (
            "snapped_clip",
            "fullListClip(id, clip)",
            "fullListClip(id, clip), CGFloat(clip.height) == rect.height",
            "pixel rounding interrupted the title transition",
        ),
        (
            "retained_mask",
            "fullListClip(id, r)",
            "fullListClip(id, r), r.height.rounded() == r.height",
            "retained bounds kept a short mask",
        ),
        (
            "pending_resize",
            "snapshot?.node(route)?.height == clip.height",
            "rect.height == viewport.height",
            "pending resize interrupted the bounce",
        ),
        (
            "short_bottom",
            "? bottom : rect.maxY",
            "? rect.maxY : rect.maxY",
            "list stopped above the home indicator",
        ),
        (
            "fractional_bottom",
            "abs(rect.maxY - safeBottom) <= bottom.ulp",
            "rect.maxY == safeBottom",
            "fractional safe bottom interrupted the title transition",
        ),
        (
            "bottom_gap",
            "? bottom : rect.maxY",
            "? bottom : bottom",
            "authored bottom gap was removed",
        ),
    ] {
        let path = match name {
            "snap" | "paging" => &snap,
            "reveal" => &reveal,
            _ => &style_path,
        };
        let src = fs::read_to_string(path).unwrap();
        assert_eq!(src.matches(anchor).count(), 1, "missing {name} anchor");
        fs::write(path, src.replace(anchor, replacement)).unwrap();
        let mutant = tmp.path().join(name);
        let flags: &[&str] = match name {
            "pending_resize" | "lost_title" | "missed_policy" => contained_modes,
            _ => modes,
        };
        compile(&style_path, &mutant, flags);
        fs::write(path, src).unwrap();
        let result = run_on_sim(&sim, &mutant);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && stderr.contains(expected),
            "unexpected {name} result: {stderr}"
        );
    }
}

#[path = "navigation/bar_item_seeds.rs"]
mod bar_item_seeds;
#[path = "navigation/panes.rs"]
mod panes;
#[path = "navigation/scene_settings.rs"]
mod scene_settings;
#[path = "navigation/shortcuts.rs"]
mod shortcuts;
#[path = "navigation/sidebar.rs"]
mod sidebar;

const CHROME_BAR_ITEMS_HARNESS: &str = concat!(
    include_str!("../../glass/ButtonConfiguration.swift"),
    include_str!("navigation/BackTransition.swift"),
    include_str!("../../swift/ClockScreen.swift"),
    include_str!("../../accessibility/BarActions.swift"),
    include_str!("navigation/BarItemScene.swift"),
    include_str!("navigation/BarTitles.swift"),
    include_str!("navigation/BottomBarTitles.swift"),
);

fn chrome_bar_sources() -> (String, String, Vec<PathBuf>) {
    let swift = repo_root().join("apple/swift");
    let navigation = fs::read_to_string(swift.join("Navigation.swift")).unwrap();
    let start = navigation.find("  func layoutEntries(").unwrap();
    let end = start + navigation[start..].find("\n  }").unwrap() + 4;
    let join = |line: &&str| line.starts_with("private func joinLayout(");
    let join = navigation.lines().find(join).unwrap();
    let search = include_str!("../../search/HeaderSearch.swift");
    let start_place = search.find("@MainActor\nfunc searchToolbarItem(").unwrap();
    let end_place = start_place + search[start_place..].find("\n}").unwrap() + 2;
    let commands = include_str!("../../keyboard/Shortcuts.swift")
        .replace(
            "UIDevice.current.userInterfaceIdiom",
            "UIUserInterfaceIdiom.pad",
        )
        .replace(
            "UIWindow.didBecomeKeyNotification",
            "MenuWindow.didBecomeKey",
        );
    let chrome_src = format!(
        "{}\n{}\n{}\nextension SessionView {{\n{}\n}}\n{join}\n{commands}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        fs::read_to_string(swift.join("Chrome.swift")).unwrap(),
        &search[start_place..end_place],
        include_str!("../../swift/ChromeProminence.swift"),
        &navigation[start..end],
        include_str!("../../system-bars/MenuCommands.swift"),
        include_str!("navigation/BarCommands.swift"),
        include_str!("../../swift/SheetBar.swift"),
        include_str!("../../system-bars/BarScheme.swift"),
        include_str!("../../swift/BarInk.swift"),
        include_str!("../../toolbar/BottomAction.swift"),
    );
    let style = exact_core_plan::measured_button_style("bordered-prominent").unwrap();
    let harness =
        format!("let borderedProminentStyle: UInt32 = {style}\n{CHROME_BAR_ITEMS_HARNESS}");
    let support = [
        "../panes/BarCommands.swift",
        "../panes/BarGroups.swift",
        "../panes/BarPlacement.swift",
        "../panes/BarPriority.swift",
        "../panes/BarAxis.swift",
        "../panes/ArrangementBar.swift",
        "ChromeReadout.swift",
        "../confirmation/BarConfirmation.swift",
        "../scroll-edge/ClearBar.swift",
        "LeadingTitle.swift",
        "../title/TitleView.swift",
        "../title/Wordmark.swift",
        "../title/TitleGroup.swift",
        "../controls/RepeatTap.swift",
        "../controls/BarSelect.swift",
        "../title/TitleEditor.swift",
        "../title/TitleMenu.swift",
        "../title/TitleSegments.swift",
        "../keyboard/CommandTarget.swift",
        "../title/BackTitle.swift",
        "Control.swift",
        "NoTestIdentifiers.swift",
    ]
    .map(|file| swift.join(file));
    (chrome_src, harness, support.into())
}

#[test]
fn chrome_projects_header_bar_buttons_and_refuses_drop_seed() {
    let (chrome_src, harness, support) = chrome_bar_sources();
    let tmp = tempfile::tempdir().unwrap();
    let chrome_path = tmp.path().join("Chrome.swift");
    fs::write(&chrome_path, &chrome_src).unwrap();
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("chrome_bar_items");

    fs::write(&harness_path, &harness).unwrap();
    let badge_path = repo_root().join("apple/swift/ChromeBadge.swift");
    let compile_chrome = |a: &Path, b: &Path, out: &Path| {
        let mut files = vec![a, b];
        files.extend(support.iter().map(PathBuf::as_path));
        files.push(&harness_path);
        compile_swift(&files, &["TEXT_STYLES", "BUTTON", "ALERTS"], out);
    };
    compile_chrome(&chrome_path, &badge_path, &bin);

    let seeded_chrome = chrome_src.replacen(
        "applyChromeBarItems(c, routeNode: entry.node, chrome: r, in: s)",
        "let _ = (c, entry.node, r, s)",
        2,
    );
    assert_ne!(seeded_chrome, chrome_src, "missing bar item seed anchor");
    let seed = tmp.path().join("ChromeSeed.swift");
    let mutant = tmp.path().join("chrome_bar_items_seed");
    fs::write(&seed, &seeded_chrome).unwrap();
    compile_chrome(&seed, &badge_path, &mutant);

    let Some(sim) = own_simulator::acquire_duo_or_ios_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("CHROME_BAR_ITEMS_PASSED"),
        "Chrome bar items test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let seeded_res = run_on_sim(&sim, &mutant);
    let seeded_err = String::from_utf8_lossy(&seeded_res.stderr);
    assert!(
        !seeded_res.status.success()
            && (seeded_err.contains("leading items must supplement Back button")
                || seeded_err.contains("expected 1 leading item")),
        "expected missing bar items to fail: {seeded_err}"
    );
    let badge_src = fs::read_to_string(&badge_path).unwrap();
    let mut seeds = bar_item_seeds::SEEDS.to_vec();
    if stdout.contains("CHROME_SHEET") {
        seeds.extend_from_slice(bar_item_seeds::SHEET_SEEDS);
    }
    if !stdout.contains("CHROME_PRIORITY") {
        seeds.retain(|(_, _, failure)| *failure != "stale bar priority");
    }
    seeds.push(if stdout.contains("CHROME_AUTOMATIC_CLOCK") {
        (
            "if #available(iOS 27, *) { return inherited }",
            "",
            "the bar disabled automatic clock contrast",
        )
    } else {
        (
            "return under > 0.18 ? .darkContent : .lightContent",
            "return under > 0.18 ? .lightContent : .darkContent",
            "a dark page hid the clock on a light strip",
        )
    });
    if stdout.contains("PLACED_COMMANDS_PASSED") {
        seeds.extend_from_slice(bar_item_seeds::MENU_SEEDS);
    }
    readout_bar_seeds::run_seeds(
        &seeds,
        &stdout,
        &chrome_src,
        &badge_src,
        &chrome_path,
        &badge_path,
        &seed,
        &mutant,
        compile_chrome,
        |bin| run_on_sim(&sim, bin),
    );
    let mut sources = vec![chrome_path.as_path(), badge_path.as_path()];
    sources.extend(support.iter().map(PathBuf::as_path));
    bar_title_arrangement::verify(
        &repo_root(),
        tmp.path(),
        &stdout,
        &harness,
        &sources,
        &mutant,
        compile_swift,
        |bin| run_on_sim(&sim, bin),
    );
    sources.push(&harness_path);
    compile_swift(&sources, &["TEXT_STYLES", "ALERTS"], &bin);
    let res = run_on_sim(&sim, &bin);
    assert!(
        res.status.success(),
        "confirmation without a native button: {res:?}"
    );
    assert!(String::from_utf8_lossy(&res.stdout).contains("CONFIRMATION_PASSED"));
}

#[test]
fn detail_search_keeps_a_push_visible_across_result_replacement() {
    let root = repo_root();
    let source = root.join("apple/search/SearchResults.swift");
    let probe = root.join("apple/tool/tests/navigation/DetailSearch.swift");
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("detail_search");
    let header = root.join("apple/search/HeaderSearch.swift");
    let controls = root.join("apple/controls/SearchControls.swift");
    let options = root.join("apple/scene/SearchOptions.swift");
    let segments = root.join("apple/controls/SearchSegments.swift");
    let scopes = root.join("apple/controls/HeaderScopes.swift");
    let filters = root.join("apple/scene/SearchFilters.swift");
    let tokens = root.join("apple/search/SearchTokens.swift");
    let field = include_str!("../../swift/Field.swift");
    let offsets = &field[field.find("extension TextInputView {").unwrap()
        ..field.find("extension Snapshot {").unwrap()];
    let navigation = fs::read_to_string(root.join("apple/swift/Navigation.swift")).unwrap();
    let start = navigation
        .find("  private func isInteractiveTransition(")
        .unwrap();
    let detach = &navigation[navigation.find("@MainActor func detachStack(").unwrap()
        ..navigation.find("extension SessionView:").unwrap()];
    let bars = navigation.find("  func barsMoving(").unwrap();
    let end = bars + navigation[bars..].find("\n  }").unwrap() + 4;
    let applier = fs::read_to_string(root.join("apple/swift/ApplierApply.swift")).unwrap();
    let gates = &applier[applier.find("  typealias HiddenProjection").unwrap()
        ..applier.find("  @discardableResult").unwrap()];
    let retire = &field[field
        .find("    if let field = input as? UITextField {\n      retireSuggestions")
        .unwrap()
        ..field
            .find("    (fieldValues[id], dirtyFields[id], composingFields[id])")
            .unwrap()];
    let search = applier.find("    prepareHeaderSearch(").unwrap();
    let after = search + applier[search..].find("\n    var ancestors").unwrap();
    let text = format!(
        r#"{}
{detach}
typealias TextInputView = UITextField
extension UITextField {{ var textInputText: String {{ text ?? "" }} }}
{offsets}
{}
extension SessionView {{
{}
{gates}
  func retireEditor(_ input: UIView) {{
{retire}
  }}
  func applySearchRemoval(_ snapshot: Snapshot) {{
    let navChanged = false, generations: Set<UInt32> = [], itemRoutes: Set<UInt32> = [10]
    var revision = Revision()
    revision.header.whole = 0
    revision.removals = [.init(table: SceneTable.node.rawValue)]
    var touched = Set<UInt32>(), gates = Set<UInt32>(), geometry = [UInt32]()
{}
  }}
}}
@inline(__always) private func isRefreshControlHook<T: UIView>(_: T, _: UIView) -> Bool {{ false }}
"#,
        fs::read_to_string(&source).unwrap(),
        exact_apple_tool::build::HEADER_SELECTION,
        &navigation[start..end],
        &applier[search..after]
    );
    // Exercise the mounted child without requiring the arrangement container SDK.
    let arrangement = include_str!("../../panes/ArrangementHost.swift");
    let pane = arrangement.find("func reportArrangedOwners(").unwrap();
    let end = arrangement[pane..].find("@available(iOS 27.1, *)").unwrap() + pane;
    let sidebar = include_str!("../../panes/TabSidebar.swift");
    let report = sidebar.find("@MainActor func reportTabOwners(").unwrap();
    let (owner_report, _) = include_str!("../../swift/ContentOwners.swift")
        .split_once("\nextension OwnerReport")
        .unwrap();
    let text = format!(
        r#"{text}
{owner_report}
{}
@MainActor
{}
@MainActor func arrangedPane(_ host: SessionView) -> UIViewController {{
  ContentPane(host, 30, 1, mounted: arrangedParent)
}}
@MainActor private struct Arrangements {{
  let roots: [UInt32: ContentPane]
  static func installed(_ host: SessionView) -> Arrangements? {{
    guard let pane = host.views[30]?.next as? ContentPane else {{ return nil }}
    return Arrangements(roots: [30: pane])
  }}
}}
{}
"#,
        include_str!("../../panes/ContentPane.swift"),
        &arrangement[pane..end],
        &sidebar[report..]
    );
    let seed = tmp.path().join("SearchResults.swift");
    fs::write(&seed, &text).unwrap();
    let margins = root.join("apple/swift/ControllerMargins.swift");
    let build = |field: &Path| {
        compile_swift(
            &[
                &seed, field, &controls, &options, &segments, &scopes, &filters, &tokens, &margins,
                &probe,
            ],
            &[],
            &bin,
        );
    };
    build(&header);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let out = run_on_sim(&sim, &bin);
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stdout).contains("Search replacement passed"),
        "{out:?}"
    );
    let check_seed = |field: &Path, from: &str, failure: &str| {
        build(field);
        let result = run_on_sim(&sim, &bin);
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(failure),
            "search seed {from:?} should fail at {failure}: {error}"
        );
    };
    let defaults = fs::read_to_string(&header).unwrap();
    let changed = tmp.path().join("HeaderSearch.swift");
    for (from, to, failure) in [
        (
            "flags & (1 << 27) == 0",
            "true",
            "search ignored the visible bar",
        ),
        (
            "row.flags & (1 << 8) == 0",
            "false",
            "plain search stayed pinned",
        ),
        (
            "if item.hidesSearchBarWhenScrolling != hides",
            "if old == nil",
            "retained search ignored sticky",
        ),
        (
            "bottomToolbar(entry.node, chrome, in: scene) ?? 0",
            "0",
            "search missed the bottom toolbar",
        ),
        (
            "item.flags & 8 == 0",
            "true",
            "search replaced the keyboard",
        ),
        (
            "item.flags & 16 == 0",
            "true",
            "search replaced autocorrection",
        ),
        (
            "controller.scopeBarActivation = .manual\n      bar.showsScopeBar = false",
            "",
            "a closed search showed its scopes",
        ),
        (
            "preserveDisabledSearch(view, disabled)",
            "",
            "sidebar enabled a disabled search field",
        ),
        (
            "    disabledObservation = nil",
            "",
            "retired editor still enforced its disabled state",
        ),
        (
            "exact_snapshot_native_chrome_control_exposed(scene.raw, node.node)",
            "true",
            "search exposure ignored coverage",
        ),
        (
            "item.searchBarPlacementAllowsToolbarIntegration = true",
            "",
            "the search kept its old place",
        ),
        (
            "if let search { _ = search.events.current(search.searchBar) }",
            "",
            "the search lost its editor on the way",
        ),
        ("search?.isActive != true", "true", "an open search moved"),
        (
            "placement = .integratedButton",
            "placement = .automatic",
            "dismissal lost the button request",
        ),
        (
            "search?.isActive != true",
            "search?.isActive != true || row.flags & (1 << 28) != 0",
            "an open button search moved",
        ),
        (
            "    cancelled = true\n    controller.isActive = false\n",
            "",
            "the command left the search open",
        ),
        (
            "defer { self.report(false, host) }",
            "self.report(false, host)",
            "the search closed before its query was kept or cleared",
        ),
        (
            "if let host { events.report(false, host) }",
            "",
            "a header closed its search without a report",
        ),
        (
            "      self.report(false, host)\n    }\n",
            "    }\n",
            "a replaced search never reported its close",
        ),
    ] {
        assert_eq!(defaults.matches(from).count(), 1);
        fs::write(&changed, defaults.replace(from, to)).unwrap();
        check_seed(&changed, from, failure);
    }
    for (from, to, failure) in [
        (
            "mounted(host, root) === view",
            "true",
            "a replaced pane reported its old safe area",
        ),
        (
            "mounted(host, id.node) == nil",
            "true",
            "a remount lost its safe area",
        ),
        (
            "host.snapshot?.node(id.node)?.generation == id.generation,",
            "",
            "a retired generation cleared a new owner",
        ),
        (
            "    releaseOwner()",
            "",
            "retiring a live result must withdraw its safe area once",
        ),
        (
            "watchOwnerEdge(view) { [weak self] in self?.report() }",
            "if !(self is ResultPane) { watchOwnerEdge(view) { [weak self] in self?.report() } }",
            "missing results observer",
        ),
        (
            "watchOwnerEdge(view) { [weak self] in self?.report() }",
            "if self is ResultPane { watchOwnerEdge(view) { [weak self] in self?.report() } }",
            "missing arrangement observer",
        ),
        (
            "  override func viewSafeAreaInsetsDidChange() {\n    super.viewSafeAreaInsetsDidChange()\n    view.setNeedsLayout()\n  }",
            "  override func viewSafeAreaInsetsDidChange() {\n    super.viewSafeAreaInsetsDidChange()\n  }",
            "pane safe area change missed layout request",
        ),
        (
            "  override func viewLayoutMarginsDidChange() {\n    super.viewLayoutMarginsDidChange()\n    view.setNeedsLayout()\n  }",
            "  override func viewLayoutMarginsDidChange() {\n    super.viewLayoutMarginsDidChange()\n  }",
            "pane margins change missed layout request",
        ),
        (
            "if pane.ownerReport.keyboard != host.ownerKeyboardDepth(view)",
            "if false",
            "pane keyboard change missed measure",
        ),
        (
            "_ = applyControllerMinimum(host, root, pane)",
            "",
            "search ignored its root minimum",
        ),
        (
            "where applyControllerMinimum(host, root, pane)",
            "where false",
            "unset left results opted out",
        ),
        (
            "reportSearchOwners(host, in: tabs)",
            "",
            "sidebar skipped a mounted pane",
        ),
        (
            "reportSearchOwners(host, in: tabs)",
            "reportSearchOwners(host)",
            "another tab controller refreshed the panes",
        ),
        (
            "return [pane] + pages.dropFirst(index + 1)",
            "return [pane] + pages",
            "Back lost its native search destination",
        ),
        (
            "if base == 0 { return [pane] + pages }",
            "if base == 0 { return pages }",
            "an empty detail became a Back step",
        ),
        (
            "nav.viewControllers.first as? ResultPane\n}",
            "nav.topViewController as? ResultPane\n}",
            "a push lost the large-title root",
        ),
        (
            "return pane.route",
            "return nil",
            "results lost their search route",
        ),
        (
            "navigationItem.largeTitleDisplayMode = .always",
            "navigationItem.largeTitleDisplayMode = .never",
            "missing native results title",
        ),
        (
            "host?.refreshChromeTitles(nil, restored: nav)",
            "",
            "dismissal skipped the restored title",
        ),
        (
            "nav.setNavigationBarHidden(priorBar.hidden, animated: false)",
            "nav.setNavigationBarHidden(false, animated: false)",
            "dismissal changed the covered page",
        ),
        (
            "if changing, p.position",
            "if p.position",
            "a resized bar held the next scene",
        ),
        (
            "if changing || !keys.isEmpty,",
            "if changing,",
            "a resize released an outgoing item",
        ),
        (
            "if top != 0, base == top,",
            "if false,",
            "early fold restored the covered selection",
        ),
        (
            "if search.isBeingDismissed { return }",
            "",
            "dismissal restored the covered page before UIKit finished",
        ),
        ("bar.window != nil", "true", "detached bar held publication"),
        (
            "bar.window != nil",
            "bar.window == nil",
            "visible bar released publication",
        ),
        (
            " || !itemRoutes.isEmpty",
            "",
            "a removed field retained its search controller",
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        fs::write(&seed, text.replace(from, to)).unwrap();
        check_seed(&header, from, failure);
    }
}

#[test]
fn grouped_row_lines_follow_the_label_and_card_lifetime() {
    // The image build links the leading-symbol test beside the painter.
    let source = [
        "swift/GroupedLines",
        "swift/SheetBar",
        "swift/BarInk",
        "image-pipeline/GroupedSymbol",
        "image-pipeline/SymbolVariant",
        "list-placement/GroupedTitle",
        "list-placement/ReadableLines",
        "panes/SidebarCount",
        "panes/SidebarSelection",
    ]
    .map(|name| fs::read_to_string(repo_root().join(format!("apple/{name}.swift"))).unwrap())
    .concat();
    let tmp = tempfile::tempdir().unwrap();
    let harness = repo_root().join("apple/tool/tests/appearance/GroupedLineProbe.swift");
    let geometry = fs::read_to_string(repo_root().join("apple/swift/ViewGeometry.swift")).unwrap();
    let (guide, _) = geometry.split_once("// Use the same settled").unwrap();
    let source = source
        + "\n"
        + &fs::read_to_string(repo_root().join("apple/panes/SidebarList.swift")).unwrap()
        + guide;
    let file = tmp.path().join("Lines.swift");
    let sim = own_simulator::create(Path::new("xcrun"), "iPad");
    for (name, before, after) in [
        ("positive", "", ""),
        (
            "rotor-start",
            "item?.targetElement === (forward ? row : control)",
            "true",
        ),
        ("rotor-target", "forward ? control : row", "row"),
        (
            "rotor-edit",
            "area.isEditable && area.isUserInteractionEnabled",
            "true",
        ),
        ("rotor-picker", "return table.visibleCells", "return []"),
        (
            "rotor-hidden",
            "$0.isHidden || $0.accessibilityElementsHidden",
            "false",
        ),
        (
            "rotor-detach",
            "detail?.viewIfLoaded?.accessibilityCustomRotorsBlock = nil",
            "",
        ),
        (
            "rotor-modal",
            "primary.presentedViewController == nil, detail.presentedViewController == nil",
            "true",
        ),
        (
            "sheet",
            "return GroupedLines.pageColour",
            "return .systemGroupedBackground",
        ),
        (
            "ground",
            "? .systemGroupedBackground : GroupedLines.pageColour",
            "? .systemBackground : GroupedLines.pageColour",
        ),
        (
            "page",
            ": GroupedLines.pageColour",
            ": .systemGroupedBackground",
        ),
        ("bar", "ground != groupedPageColour(host)", "true"),
        (
            "surface",
            "? .secondarySystemGroupedBackground : nil",
            "? .white : nil",
        ),
        ("edge", "? .separator : nil", "? .opaqueSeparator : nil"),
        ("direction", "row.flags & SceneFlag.layoutRtl != 0", "false"),
        ("symbol", "?.kind == 2", "?.kind != 0"),
        ("title", "site.grouped_edges >> 31 != 0", "false"),
        ("box", "frame.width == width ? 0 : frame.minX", "CGFloat(0)"),
        (
            "swipe",
            "frame.width == width ? 0 : frame.minX",
            "frame.minX",
        ),
        ("top", "site.grouped_edges & 2 == 0", "true"),
        ("bottom", "site.grouped_edges & 4 == 0", "true"),
        ("cell", "row.flags & SceneFlag.scrolls != 0", "false"),
        ("readable", "site.grouped_edges & 8 == 0", "true"),
        (
            "window",
            "readableGuideInsets(p.list)",
            "readableGuideInsets(host)",
        ),
        ("section", "frame.origin.x += node.frame.minX", "_ = frame"),
        ("guide", "lines.draw(host, scene, Set(cards))", "_ = cards"),
        (
            "site",
            "for site in revision.sites { changed(site.node) }",
            "",
        ),
        ("retire", "old?.removeFromSuperlayer()", "_ = old"),
        ("offset", "force: descendants", "force: true"),
        ("source", "if source == id", "if false"),
        (
            "remount",
            "revision.route_sources.contains(where: { $0.node == node })",
            "false",
        ),
        ("ambiguous", "matches == 1", "matches > 0"),
        (
            "restore",
            "content?.isOpaque = saved.1",
            "content?.isOpaque = false",
        ),
        ("card", "if sidebarCard(host, card)", "if false"),
        (
            "inspector",
            "plate.backgroundColor = .secondarySystemGroupedBackground",
            "plate.backgroundColor = .white",
        ),
        ("detach", "plate.removeFromSuperview()", "_ = plate"),
        ("recycle", "plate.superview === view", "false"),
        ("radius", "CGFloat(paint.top_left_x)", "0"),
        (
            "resize",
            "[.flexibleWidth, .flexibleHeight]\n      plate.backgroundColor = .secondary",
            "[]\n      plate.backgroundColor = .secondary",
        ),
        (
            "replace",
            "ancestors.contains(lists.inspectorScroll)",
            "false",
        ),
    ] {
        let changed = source.replacen(before, after, 1);
        assert_eq!(changed == source, name == "positive", "{name}");
        fs::write(&file, changed).unwrap();
        let binary = tmp.path().join(name);
        compile_swift(&[&file, &harness], &["ACCESSIBILITY"], &binary);
        if let Some(sim) = &sim {
            let result = run_on_sim(sim, &binary);
            let error = String::from_utf8_lossy(&result.stderr);
            if name == "positive" {
                assert!(result.status.success(), "{error}");
                assert!(String::from_utf8_lossy(&result.stdout).contains("grouped rows passed"));
            } else {
                assert!(
                    !result.status.success() && error.contains("Precondition failed"),
                    "{name}: {error}"
                );
            }
        }
    }
}

#[test]
fn arrangement_options_apply_to_the_navigation_item_and_its_own_scrollers() {
    let root = repo_root();
    let source = root.join("apple/panes/ArrangementBar.swift");
    let host_source = root.join("apple/panes/ArrangementHost.swift");
    let route = root.join("apple/panes/RouteBar.swift");
    let pane_source = root.join("apple/panes/ContentPane.swift");
    let clock = root.join("apple/tool/tests/navigation/FoldClock.swift");
    let probe = root.join("apple/tool/tests/navigation/ArrangementChecks.swift");
    let tmp = tempfile::tempdir().unwrap();
    let joins = include_str!("../../keyboard/LayoutAnimation.swift");
    let (owner_report, _) = include_str!("../../swift/ContentOwners.swift")
        .split_once("\nextension OwnerReport")
        .unwrap();
    let join_path = tmp.path().join("JoinLayout.swift");
    fs::write(&join_path, format!("{owner_report}\n{joins}\n")).unwrap();
    let mount_path = tmp.path().join("Mount.swift");
    let (_, placement) = include_str!("../../swift/ApplierMount.swift")
        .split_once("  func placement(")
        .unwrap();
    let (_, stack) = include_str!("../../appearance/SessionAppearance.swift")
        .split_once("  func stackLayer(")
        .unwrap();
    let (stack, _) = stack.split_once("\n  }").unwrap();
    let mount = format!("import UIKit\nextension SessionView {{\n  func stackLayer({stack}\n  }}\n  func placement({placement}");
    fs::write(&mount_path, &mount).unwrap();
    let bin = tmp.path().join("arrangement");
    compile_swift(
        &[
            &source,
            &host_source,
            &pane_source,
            &route,
            &join_path,
            &mount_path,
            &clock,
            &probe,
        ],
        &["NAVIGATION", "APPEARANCE"],
        &bin,
    );
    let Some(sim) = own_simulator::acquire_duo_or_ios_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let result = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success(), "{result:?}");
    if stdout.contains("Requires iOS 27.1") {
        eprintln!("arrangement controllers require iOS 27.1");
        return;
    }
    assert!(stdout.contains("Arrangement settings passed"), "{result:?}");
    let text = fs::read_to_string(&source).unwrap();
    let seed = tmp.path().join("ArrangementBar.swift");
    for (from, to, failure) in [
        (
            "prefersLargeTitles = true",
            "prefersLargeTitles = false",
            "large title",
        ),
        (
            "minimizationBehavior = .onScrollDown",
            "minimizationBehavior = .never",
            "minimization",
        ),
        (
            "safeAreaAdjustment = .disabled",
            "safeAreaAdjustment = .automatic",
            "safe area",
        ),
        ("scroll = secondary", "scroll = primary", "secondary scroll"),
        ("words.first", "words.last", "lost its first word"),
        (
            "bar.restorationBehavior = .atScrollEdge",
            "",
            "on-scroll-down at-scroll-edge over",
        ),
        (
            "if restoration == nil { restoration = bar.restorationBehavior.rawValue }",
            "restoration = bar.restorationBehavior.rawValue",
            "on-scroll-down over",
        ),
        (
            "bar.restorationBehavior = .init(rawValue: own) ?? .automatic",
            "",
            "on-scroll-down over",
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        fs::write(&seed, text.replace(from, to)).unwrap();
        let mutant = tmp.path().join("mutant");
        compile_swift(
            &[
                &seed,
                &host_source,
                &pane_source,
                &route,
                &join_path,
                &mount_path,
                &clock,
                &probe,
            ],
            &["NAVIGATION", "APPEARANCE"],
            &mutant,
        );
        let result = run_on_sim(&sim, &mutant);
        assert!(
            !result.status.success() && String::from_utf8_lossy(&result.stderr).contains(failure),
            "{from}: {result:?}"
        );
    }
    let host_text = fs::read_to_string(&host_source).unwrap();
    let host_seed = tmp.path().join("ArrangementHost.swift");
    for (from, to, failure) in [
        (
            "    routeBars()\n    for (pair, settings) in bars",
            "    for (pair, settings) in bars",
            "route defaults lost during release",
        ),
        (
            "joinLayout(host) { controller.view.frame = frame }",
            "controller.view.frame = frame",
            "retained arrangement snapped",
        ),
        (
            "state.mount(host, pair.panes)",
            "for child in children { host.mount(child) }",
            "pane descendants",
        ),
        (
            "arrangedParent(self, UInt32(at)) ?? ",
            "",
            "pane descendants",
        ),
        (
            "      if controller.view.superview !== target {\n        target.addSubview(controller.view)\n        controller.view.frame = frame\n      }",
            "      if controller.view.superview !== target {\n        target.addSubview(controller.view)\n        joinLayout(host) { controller.view.frame = frame }\n      }",
            "initial arrangement animated",
        ),
    ] {
        assert_eq!(host_text.matches(from).count() + mount.matches(from).count(), 1, "{from}");
        fs::write(&mount_path, mount.replace(from, to)).unwrap();
        let mut mutated = host_text.replace(from, to);
        if from.contains("routeBars()") {
            mutated = mutated.replace("    var bars:", "    routeBars()\n    var bars:");
        }
        fs::write(&host_seed, mutated).unwrap();
        let mutant = tmp.path().join("mutant_host");
        compile_swift(
            &[&source, &host_seed, &pane_source, &route, &join_path, &mount_path, &clock, &probe],
            &["NAVIGATION", "APPEARANCE"],
            &mutant,
        );
        let result = run_on_sim(&sim, &mutant);
        assert!(
            !result.status.success() && String::from_utf8_lossy(&result.stderr).contains(failure),
            "{from}: {result:?}"
        );
    }
}

#[test]
fn pad_accessory_follows_return_hint_and_one_time_code_on_reused_fields() {
    let root = repo_root();
    let source = fs::read_to_string(root.join("apple/keyboard/FieldAccessory.swift")).unwrap();
    let start = source.find("  func updateFieldAccessory(").unwrap();
    let end = start + source[start..].find("\n  }").unwrap() + 4;
    let tmp = tempfile::tempdir().unwrap();
    let method = tmp.path().join("Accessory.swift");
    fs::write(
        &method,
        format!(
            "import UIKit\nextension SessionView {{\n{}\n}}\n",
            &source[start..end]
        ),
    )
    .unwrap();
    let title = root.join("apple/swift/FieldNext.swift");
    let sign = root.join("apple/keyboard/NumberSign.swift");
    let probe = root.join("apple/tool/tests/fields/PadAccessory.swift");
    let bin = tmp.path().join("pad-accessory");
    compile_swift(&[&method, &title, &sign, &probe], &[], &bin);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator available");
        return;
    };
    let check = |language: &str, next: &str, minus: &str, expected: &str| {
        let out = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(&bin)
            .args(["-AppleLanguages", language, next, minus])
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains(expected),
            "{language}: {out:?}"
        );
    };
    check("(en)", "Next", "Minus", "accessory-ok");
    check("(fr-CA)", "Suivant", "Moins", "accessory-ok");
    let original = fs::read_to_string(&method).unwrap();
    for (from, to, failure) in [
        (
            "field.textContentType != .oneTimeCode,",
            "",
            "unexpected OTP toolbar",
        ),
        (
            "field.returnKeyType == .next",
            "false",
            "missing localized Next",
        ),
        ("item.title != title", "false", "missing focused Done"),
    ] {
        let seeded = original.replace(from, to);
        assert_ne!(original, seeded);
        fs::write(&method, seeded).unwrap();
        compile_swift(&[&method, &title, &sign, &probe], &[], &bin);
        check("(fr)", "Suivant", "Moins", failure);
    }
}

#[test]
#[ignore = "runs a host-owned navigation controller on an iOS simulator"]
fn host_visits_commit_back_once() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("HostVisits");
    let source = dir.path().join("HostVisits.swift");
    let original = fs::read_to_string(root.join("apple/embedding/HostVisits.swift")).unwrap();
    let navigation = root.join("apple/tool/tests/navigation");
    let probe = navigation.join("HostVisitsProbe.swift");
    let animator = navigation.join("ModalBoundsAnimator.swift");
    let sim = exact_apple_tool::simulator::Simulator::fresh_named("w2-embedding-ios").unwrap();
    let run = |swift: &str| {
        fs::write(&source, swift).unwrap();
        compile_swift(&[&source, &probe, &animator], &[], &bin);
        sim.run_probe(&bin).unwrap()
    };
    let out = run(&original);
    assert!(out.status.success(), "{out:?}");
    for (from, to, failure) in [
        ("pending === request", "pending != nil", "stale request"),
        ("pending = nil", "pending = request", "double use"),
        (
            "self.transitioning = false",
            "self.transitioning = true",
            "lost request after cancel",
        ),
    ] {
        let seeded = original.replacen(from, to, 1);
        assert_ne!(original, seeded);
        let out = run(&seeded);
        assert!(
            !out.status.success() && String::from_utf8_lossy(&out.stdout).contains(failure),
            "{out:?}"
        );
    }
}
