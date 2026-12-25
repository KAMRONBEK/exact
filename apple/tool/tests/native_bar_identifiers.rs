#![cfg(target_os = "macos")]

//! Native bar identifiers and search editors (LLP 1172.007 E7, LLP 1172.015 E9).

use exact_apple_tool::{
    build::{self, Options},
    run_swift_in, sdk_tool,
    simulator::{simctl_output, Simulator},
    strings,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "native_bar_identifiers/menus.rs"]
mod menus;
#[path = "support/ui.rs"]
mod ui;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn a_bound_back_can_select_its_own_replacement() {
    let selects = |id: &str, attrs: &str| {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
  book "/book"
component App:
  state named = false
  action previous:
    nav = back(nav)
  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            button id="{id}" press=previous {attrs}:
              text "Library"
            h1 "Book"
"#
        ))
        .unwrap();
        exact_apple_tool::selection::navigation_chrome(&plan)
    };
    assert!(!selects("back", ""));
    assert!(!selects("back", "disabled=false"));
    assert!(!selects("back", r#"aria-label=" ""#));
    for attrs in [
        r#"aria-label="Return to Library""#,
        r#"aria-label=(named ? "Return" : "")"#,
        r#"testId="return""#,
        "disabled=true",
    ] {
        assert!(selects("back", attrs), "{attrs}");
        assert!(!selects("other", attrs), "{attrs}");
    }
}

struct Mutation {
    file: &'static str,
    anchor: &'static str,
    /// The harness substitutes a command-line guard for each '$active'.
    replacement: &'static str,
    failure: &'static str,
}

struct Probe {
    name: &'static str,
    binaries: tempfile::TempDir,
    success: &'static str,
    failures: Vec<&'static str>,
    hosted_failures: Vec<&'static str>,
}

fn prepare(
    name: &'static str,
    sources: &[&Path],
    defines: &[&str],
    success: &'static str,
    mutations: &[Mutation],
    hosted: &[Mutation],
) -> Probe {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let compile = |files: &[&Path], output: &str| {
        let binary = dir.join(output);
        let mut args = strings(&[
            "swiftc",
            "-parse-as-library",
            "-whole-module-optimization",
            "-swift-version",
            "5",
            "-sdk",
            &sdk,
            "-target",
            &format!("{arch}-apple-ios17.0-simulator"),
            "-framework",
            "UIKit",
            "-framework",
            "Foundation",
        ]);
        for flag in defines {
            args.extend(strings(&["-D", flag]));
        }
        args.extend(files.iter().map(|file| file.to_str().unwrap().to_owned()));
        args.extend(strings(&["-o", binary.to_str().unwrap()]));
        run_swift_in(dir, &args, dir).unwrap();
    };
    compile(sources, name);
    // One binary serves all mutations. Its clean run checks that the guards are inert.
    assert!(!mutations.is_empty());
    let mut inputs = sources
        .iter()
        .map(|path| path.to_path_buf())
        .collect::<Vec<_>>();
    let spawned = mutations
        .iter()
        .enumerate()
        .map(|(i, m)| (i.to_string(), m));
    let foreground = hosted
        .iter()
        .enumerate()
        .map(|(i, m)| (format!("hosted-{i}"), m));
    for (case, mutation) in spawned.chain(foreground) {
        let Mutation {
            file,
            anchor,
            replacement,
            ..
        } = *mutation;
        let input = inputs.iter_mut().find(|path| path.ends_with(file)).unwrap();
        let text = fs::read_to_string(&*input).unwrap();
        assert_eq!(text.matches(anchor).count(), 1, "{file}: {anchor}");
        assert!(replacement.contains("$active"));
        let test = format!("(CommandLine.arguments.last == \"{case}\")");
        let changed = text.replace(anchor, &replacement.replace("$active", &test));
        *input = dir.join(file);
        fs::write(&*input, changed).unwrap();
    }
    let files = inputs.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    compile(&files, "seeded");
    Probe {
        name,
        binaries: tmp,
        success,
        failures: mutations.iter().map(|m| m.failure).collect(),
        hosted_failures: hosted.iter().map(|m| m.failure).collect(),
    }
}

fn install_bar(device: &Simulator, program: &Path, case: &str) -> &'static str {
    let identifier = "org.exact.native-bars";
    let bundle = program.with_extension(format!("{case}.app"));
    fs::create_dir(&bundle).unwrap();
    let executable = bundle.join("Bars");
    fs::copy(program, &executable).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Bars</string>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleName</key><string>Bars</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>ja</string><string>ar</string></array>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>MinimumOSVersion</key><string>17.0</string>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict>
<key>UIApplicationSupportsMultipleScenes</key><false/>
</dict></dict></plist>"#
    );
    fs::write(bundle.join("Info.plist"), plist).unwrap();
    exact_apple_tool::run(
        "/usr/bin/codesign",
        &strings(&["--force", "--sign", "-", bundle.to_str().unwrap()]),
    )
    .unwrap();
    observer::install(&device.id, &bundle).unwrap();
    identifier
}

// A spawned process reports its exit status for the mutations, but only a
// foreground scene drives UIKit's animated transition to completion.
fn hosted_bar(device: &Simulator, program: &Path, case: &str) -> std::process::Output {
    let identifier = install_bar(device, program, case);
    let output = simctl_output(
        &["launch", "--console", &device.id, identifier, case],
        Duration::from_secs(60),
    )
    .unwrap();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if line.starts_with("Tab transition sampled ") {
            eprintln!("{case} {line}");
        }
    }
    output
}

#[path = "support/automation.rs"]
mod automation;
#[path = "navigation_forms/observer.rs"]
mod observer;

fn exercise(probe: Probe) {
    automation::with_simulator(probe.name, |device| check_probe(device, probe));
}

fn check_probe(device: &Simulator, probe: Probe) {
    let Probe {
        name,
        binaries,
        success,
        failures,
        hosted_failures,
    } = probe;
    let clean = binaries.path().join(name);
    let seeded = binaries.path().join("seeded");
    let run = |path: &Path, case: &str, seconds| {
        simctl_output(
            &["spawn", &device.id, path.to_str().unwrap(), case],
            Duration::from_secs(seconds),
        )
        .unwrap()
    };
    let check = |output: std::process::Output, expected: &str| {
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line == expected),
            "{name}: {output:?}"
        );
    };
    // The first UIKit process may wait for services that start after SpringBoard.
    check(run(&clean, "clean", 120), success);
    check(run(&seeded, "clean", 30), success);
    if !hosted_failures.is_empty() {
        for program in [&clean, &seeded] {
            check(
                hosted_bar(device, program, "hosted"),
                "NATIVE_BAR_WINDOW_PASSED",
            );
        }
    }
    for (index, failure) in hosted_failures.into_iter().enumerate() {
        let case = format!("hosted-{index}");
        // launch --console reports simctl's status. The app reports its refusal on stderr.
        let output = hosted_bar(device, &seeded, &case);
        assert!(output.status.success(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut errors = stderr
            .lines()
            .filter_map(|line| line.strip_prefix("FAIL: "));
        assert_eq!(errors.next(), Some(failure), "{output:?}");
        assert_eq!(errors.next(), None, "{output:?}");
        eprintln!("{name} refused: {failure} ({case})");
    }
    for (index, failure) in failures.into_iter().enumerate() {
        let output = run(&seeded, &index.to_string(), 30);
        assert_eq!(output.status.code(), Some(2), "{name} {index}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let observed = stderr.lines().find_map(|line| line.strip_prefix("FAIL: "));
        assert_eq!(observed, Some(failure), "{name} {index}: {output:?}");
        eprintln!("{name} refused: {failure} ({index})");
    }
}

#[test]
fn failed_startup_and_assertions_keep_the_cleanup_error_and_retry_deletion() {
    automation::check_cleanup(|| {
        exercise(Probe {
            name: "cleanup",
            binaries: tempfile::tempdir().unwrap(),
            success: "clean",
            failures: Vec::new(),
            hosted_failures: Vec::new(),
        });
    });
}

#[test]
#[ignore = "runs the search editor on a reserved iOS simulator"]
fn search_font_survives_editor_changes_and_style_removal() {
    exercise(search_fonts());
}

fn search_fonts() -> Probe {
    let root = repo_root();
    let probe = root.join("apple/tool/tests/navigation/SearchFontProbe.swift");
    let source = root.join("apple/search/SearchFont.swift");
    let mutations = [
        ("return true\n}", "return !$active\n}", "native default"),
        (
            "guard let editor = field as? UISearchTextField else { return false }",
            "guard let editor = field as? UISearchTextField else { return $active }",
            "ordinary field",
        ),
        ("$0.weight != 0", "($active ? $0.alignment : $0.weight) != 0", "alignment alone"),
        ("$0.family != 0", "(!$active && $0.family != 0)", "authored face"),
        ("if previous == nil {", "if $active || previous == nil {", "restore first"),
        ("editor.font = previous.font", "editor.font = $active ? nil : previous.font", "restore first"),
        (
            "editor.adjustsFontForContentSizeCategory = false",
            "if !$active { editor.adjustsFontForContentSizeCategory = false }",
            "restore current size",
        ),
        (
            "editor.adjustsFontForContentSizeCategory = previous.scales",
            "editor.adjustsFontForContentSizeCategory = $active || previous.scales",
            "restore replacement",
        ),
        (
            "objc_setAssociatedObject(editor, SearchFont.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)",
            "if !$active { objc_setAssociatedObject(editor, SearchFont.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }",
            "live change",
        ),
    ];
    prepare(
        "search_font",
        &[&source, &probe],
        &[],
        "Search fonts passed",
        &mutations.map(|(anchor, replacement, failure)| Mutation {
            file: "SearchFont.swift",
            anchor,
            replacement,
            failure,
        }),
        &[],
    )
}

#[test]
#[ignore = "runs native Back and tab identifiers on a reserved iOS simulator"]
fn native_back_and_tab_bar_identifiers_bind_rename_clear_with_w1_seeds() {
    let (native, shared) = bar_identifiers();
    automation::with_simulator(native.name, |device| {
        let dir = native.binaries.path();
        install_bar(device, &dir.join(native.name), "localized");
        observer::observe(
            &device.id,
            dir,
            include_str!("navigation/BackLabel.swift"),
            "Back label",
        )
        .unwrap();
        check_probe(device, native);
        check_probe(device, shared);
    });
}

fn bar_identifiers() -> (Probe, Probe) {
    let root = repo_root();
    let sources: &[&Path] = &[
        &root.join("apple/swift/Chrome.swift"),
        &root.join("apple/accessibility/TestIdentifiers.swift"),
        &root.join("apple/tabs/TabBarHost.swift"),
        &root.join("apple/tool/tests/navigation/BarStandIns.swift"),
        &root.join("apple/tool/tests/navigation/BarIdentifiers.swift"),
    ];
    let success = "NATIVE_BAR_IDENTIFIERS_SIM_PASSED";
    // Native tabs ship with hints. Also exercise the shared-outlet fallback.
    let shared = prepare(
        "shared_bar_ids",
        sources,
        &["NAVIGATION", "NAV_CHROME", "TEST_IDENTIFIERS"],
        success,
        &[Mutation {
            file: "TabBarHost.swift",
            anchor: "guard #available(iOS 26.0, *), !UIAccessibility.isReduceMotionEnabled,",
            replacement:
                "guard #available(iOS 26.0, *), !$active, !UIAccessibility.isReduceMotionEnabled,",
            failure: "a glass tap must continue the native animation when motion is enabled",
        }],
        &[],
    );
    let native = prepare(
        "native_bar_ids",
        sources,
        &["NAVIGATION", "NAV_CHROME", "NATIVE_HINTS", "TEST_IDENTIFIERS"],
        success,
        &[
            Mutation {
                file: "Chrome.swift",
                anchor: "if buttons[item.id] == item { continue }",
                replacement: "if buttons[item.id] == item && (!$active || itemsByNode[item.id]?.accessibilityIdentifier == nil) { continue }",
                failure: "the first edit after identifier delivery interrupted the pending Done press",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "let prior = old.signature",
                replacement: "let prior = old.signature\n      if $active && prior.trailing.first?.generation != next?.trailing.first?.generation { return false }",
                failure: "a pending press crossed generations",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "backButton.accessibilityIdentifier = back.testId",
                replacement: "if !$active { backButton.accessibilityIdentifier = back.testId }",
                failure: "native Back item must bind authored-back; got nil",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "localizedString(forKey: \"Back\"",
                replacement: "localizedString(forKey: $active ? \"Wrong key\" : \"Back\"",
                failure: "native Back lost its localized name",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "controller.navigationItem.leftBarButtonItem === backButton,",
                replacement: "($active || controller.navigationItem.leftBarButtonItem === backButton),",
                failure: "a stale Back item must not pop the active route",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "if old.controller === controller, prior == next,",
                replacement: "if old.controller === controller, prior == next || ($active && prior.back?.testId != nil),",
                failure: "native Back item must live-rename to renamed-back; got Optional(\"authored-back\")",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "tab.accessibilityIdentifier = spec.identifier\n          vc.tabBarItem.accessibilityIdentifier",
                replacement: "if !$active { tab.accessibilityIdentifier = spec.identifier }\n          vc.tabBarItem.accessibilityIdentifier",
                failure: "UITab[0] must bind home-tab; got nil",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "if let session = sessionView {\n        rebuildTabController(on: session)",
                replacement: "if !$active, let session = sessionView {\n        rebuildTabController(on: session)",
                failure: "live tab testId update on iOS 18+ must rebuild UITabBarController before mounting",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "      adoptOne(nav)",
                replacement: "      if !$active || container === slotControllers[0] { adoptOne(nav) }",
                failure: "the committed tab must immediately own the navigation stack",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "      !UIAccessibility.isReduceMotionEnabled\n    {",
                replacement: "      UIAccessibility.isReduceMotionEnabled == $active\n    {",
                failure: "a visible tab change must respect the system motion preference",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "    return chrome\n",
                replacement: "    return $active ? [tbc.tabBar] : chrome\n",
                failure: "publish the tab controller's separate strip exactly once",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "if changed || nodesRemoved || !itemRoutes.isEmpty {",
                replacement: "if $active || changed || nodesRemoved || !itemRoutes.isEmpty {",
                failure: "a flag change must use the retained Back binding",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "if bound != nil && backAction != nil { backAction = nil }",
                replacement: "if !$active && bound != nil && backAction != nil { backAction = nil }",
                failure: "a second UIKit Back action must not synthesize a duplicate",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "route == back.routeNode",
                replacement: "($active ? route != nil : route == back.routeNode)",
                failure: "inactive Back retained the retagged controller",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "if !keep { ui.projectBackTestIdentifier(id, native: false) }",
                replacement: "if !$active && !keep { ui.projectBackTestIdentifier(id, native: false) }",
                failure: "root lost its former Back identifier",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "for node in touched where !gates.contains(node)",
                replacement: "for node in touched where !$active && !gates.contains(node)",
                failure: "Back missed the authored label",
            },
            Mutation {
                file: "Chrome.swift",
                anchor: "backButton.isEnabled = !back.disabled",
                replacement: "backButton.isEnabled = $active || !back.disabled",
                failure: "a disabled Back control must disable the bar item",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "guard let session = sessionView, let snapshot = session.snapshot,\n        let node = snapshot.node(currentItems[index].node),",
                replacement: "if $active { return true }\n      guard let session = sessionView, let snapshot = session.snapshot,\n        let node = snapshot.node(currentItems[index].node),",
                failure: "a lazy tab must wait for its stack",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "session.acknowledgement == nil,",
                replacement: "!$active, session.acknowledgement == nil,",
                failure: "a realized tab must select directly and send one press",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "session.switchPrimaryNavigation(outlet: outletNode, to: nav)",
                replacement: "if !$active { session.switchPrimaryNavigation(outlet: outletNode, to: nav) }",
                failure: "the first visit must install a separate tab stack",
            },
        ],
        &[
            Mutation {
                file: "TabBarHost.swift",
                anchor: "syncAccessory(accessoryId: bar.accessory, tbc: tbc, on: session)",
                replacement: r#"syncAccessory(accessoryId: bar.accessory, tbc: tbc, on: session)
    if $active, selectedTabIndex == 1, let nav = adoptedNav {
      tbc.transitionCoordinator?.animate(alongsideTransition: nil) { _ in
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 0
        fade.duration = 60
        nav.view.layer.add(fade, forKey: "hidden-stack")
      }
    }"#,
                failure: "the navigation stack must be visible when the tab transition finishes",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "syncHidden(tbc: tbc, isHidden: bar.hidden != 0)",
                replacement: r#"syncHidden(tbc: tbc, isHidden: bar.hidden != 0)
    if $active, let transition = tbc.transitionCoordinator, transition.isAnimated {
      let curtain = UIView(frame: tbc.view.bounds)
      curtain.backgroundColor = .black
      tbc.view.addSubview(curtain)
      transition.animate(alongsideTransition: nil, completion: { _ in curtain.removeFromSuperview() })
    }"#,
                failure: "a tab change must keep page content visible throughout the transition",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "transition.animate(alongsideTransition: nil)",
                replacement: r#"if $active {
        transition.animate(alongsideTransition: nil) { _ in destination.view.isHidden = true }
      }
      transition.animate(alongsideTransition: nil)"#,
                failure: "the transferred stack must be visible after the handoff",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "for child in container.children {",
                replacement: "for child in container.children where !$active {",
                failure: "the destination must own only the live stack before selection",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "preview.removeFromSuperview()",
                replacement: "if !$active { preview.removeFromSuperview() }",
                failure: "the outgoing tab must release the handoff preview",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "let preview = preview(of: source, in: source)",
                replacement: "!$active, let preview = preview(of: source, in: source)",
                failure: "the visible tab needs one preview during the handoff",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "self.selectTab(tbc: tbc, index: self.selectedTabIndex)",
                replacement: "self.selectTab(tbc: tbc, index: self.selectedTabIndex)\n          if $active { self.adoptedNav?.view.isHidden = true }",
                failure: "the restored stack must be visible after a refused press",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "!activeNavs.contains(where: { $0 === existing })",
                replacement: "(!$active || nav.parent === container), !activeNavs.contains(where: { $0 === existing })",
                failure: "the destination must own only the live stack before selection",
            },
            Mutation {
                file: "TabBarHost.swift",
                anchor: "self.pendingSelectionToken == token,",
                replacement: "!$active, self.pendingSelectionToken == token,",
                failure: "a refused press must restore the original tab and its content",
            },
        ],
    );
    (native, shared)
}

#[test]
fn native_bar_probes_and_mutations_compile_without_a_simulator() {
    search_fonts();
    bar_identifiers();
    menus::link_menu();
}

#[test]
fn page_menu_compiles_without_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    column:
      button "Choose" popovertarget="options"
      column id="options" popover="auto" role="menu":
        button "Save" press=pick popovertarget="options" popovertargetaction="hide"
"#,
    )
    .unwrap();
    build::compile_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "page-menu",
        &source,
    )
    .unwrap();
}

#[test]
fn test_identifiers_fixture_compiles_for_ios_in_development_and_release() {
    let fixture = repo_root().join("apple/tool/tests/test_identifiers/app.contract");
    for development in [false, true] {
        build::compile_app_from(
            Options {
                simulator: true,
                development,
                reference: false,
            },
            "test-identifiers",
            &fixture,
        )
        .unwrap_or_else(|e| panic!("test-identifiers development={development}: {e}"));
    }
}
