use super::super::swift_hooks::SwiftHooks;
use super::native_views::{calls, local};
use super::{entitle_simulator, select_opt_in_hosts};
use exact_apple_stamp::{plist::Entitlements, SdkTarget};
use std::fs;
use std::path::Path;

#[path = "simulator_link_tests.rs"]
mod simulator;

#[path = "tab_link_tests.rs"]
mod tabs;

fn requirements(packages: &local::Packages, account: bool) -> Entitlements {
    packages.ios_entitlements(
        &Default::default(),
        "dev.exact.vault",
        SdkTarget::Simulator,
        true,
        account,
    )
}

#[test]
fn macos_release_keeps_reflection_for_swift_compiled_with_the_host() {
    let mut packages = local::Packages::default();
    let trims_fields = |packages: &local::Packages, launch| {
        let compile = super::macos_release_swift_flags(super::has_app_swift(packages, launch));
        compile
            .windows(2)
            .any(|pair| pair == ["-Xfrontend", "-disable-reflection-metadata"])
    };
    assert!(trims_fields(&packages, false));
    assert!(!trims_fields(&packages, true));
    packages.legacy.push("Panel.swift".into());
    assert!(!trims_fields(&packages, false));
}

#[test]
fn macos_release_passes_options_to_the_right_driver_stage() {
    for unsigned in [true, false] {
        let compile = super::macos_release_swift_flags(false);
        let link = super::macos_release_link_flags(unsigned, &[]).unwrap();
        for flag in ["-internalize-at-link", "-mergeable-traps"] {
            assert!(
                compile.windows(2).any(|pair| pair == ["-Xfrontend", flag]),
                "{compile:?}"
            );
        }
        assert!(!compile.iter().any(|arg| arg == "-mergeable-symbols"));
        let own_swift = super::macos_release_swift_flags(true);
        for flags in [&compile, &own_swift] {
            assert!(!flags.contains(&"-conditional-runtime-records".into()));
        }
        assert!(link.iter().any(|arg| arg == "-no-stdlib-rpath"));
        let passes = |flag: &str| link.windows(2).any(|pair| pair == ["-Xlinker", flag]);
        for flag in [
            "-dead_strip_dylibs",
            "-no_exported_symbols",
            "-no_function_starts",
        ] {
            assert!(passes(flag), "{link:?}");
        }
        assert!(!passes("-objc_stubs_small"), "{link:?}");
        assert_eq!(passes("-no_adhoc_codesign"), !unsigned);
        // Preserve DWARF for dsymutil and the Rust thread-local zero-fill layout.
        assert!(!link
            .iter()
            .any(|arg| matches!(arg.as_str(), "-S" | "-merge_zero_fill_sections")));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_release_exports_only_compiled_app_and_provider_hooks() {
    use super::*;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let app = dir.join("App.swift");
    fs::write(
        &app,
        r#"import Foundation
@_cdecl(/* callback */ "app_hook")
public func appHook() -> Int32 { 42 }
@_cdecl("exact_mac_bundled_plan")
public func hostCallback() {}
@_cdecl("private_hook")
private func hidden() -> Int32 { 99 }
#if os(iOS)
@_cdecl("ios_only")
public func inactive() -> Int32 { 23 }
#endif

struct Entry { let price: Int }

private final class Pane: NSObject {
  @objc dynamic var inset = 0
}

@main struct App {
  static func main() {
    let pane = Pane()
    print(NSClassFromString(NSStringFromClass(type(of: pane))) === Pane.self)
    let watch = pane.observe(\.inset, options: .new) { _, change in
      print(change.newValue ?? -1)
    }
    withExtendedLifetime(watch) { pane.inset = 34 }
    let fields = Mirror(reflecting: Entry(price: 13)).children
    print(fields.first?.label ?? "missing")
    for name in ["app_hook", "_provider_hook"] {
      guard let address = dlsym(UnsafeMutableRawPointer(bitPattern: -5), name) else {
        print("missing", name)
        continue
      }
      let f = unsafeBitCast(address, to: (@convention(c) () -> Int32).self)
      print(f())
    }
  }
}
"#,
    )
    .unwrap();

    let provider = dir.join("Provider.swift");
    fs::write(
        &provider,
        r#"@_cdecl("_provider_hook")
public func providerHook() -> Int32 { 77 }
public func deadModuleHelper() -> Int32 { 88 }
"#,
    )
    .unwrap();
    let archive = dir.join("libLocalHook.a");
    let mut compile = strings(&[
        "swiftc",
        "-parse-as-library",
        "-whole-module-optimization",
        "-Osize",
    ]);
    let mut module = compile.clone();
    module.extend(strings(&[
        "-emit-library",
        "-static",
        provider.to_str().unwrap(),
        "-o",
        archive.to_str().unwrap(),
    ]));
    run_swift(&module, dir).unwrap();
    let obj = dir.join("host_swift.o");
    compile.extend(strings(&[
        "-g",
        "-emit-object",
        app.to_str().unwrap(),
        "-o",
        obj.to_str().unwrap(),
    ]));
    compile.extend(macos_release_swift_flags(true));
    run_swift(&compile, dir).unwrap();
    let bin = dir.join("release_app");
    let mut link = strings(&["swiftc", obj.to_str().unwrap(), "-Xlinker", "-dead_strip"]);
    link.extend(macos_release_link_flags(false, &[obj, archive.clone()]).unwrap());
    link.extend(strings(&[
        archive.to_str().unwrap(),
        "-o",
        bin.to_str().unwrap(),
    ]));
    run_swift(&link, dir).unwrap();

    let path = bin.to_str().unwrap();
    run("/usr/bin/strip", &strings(&["-S", "-x", path])).unwrap();
    run("codesign", &strings(&["--force", "--sign", "-", path])).unwrap();
    let exports = run("/usr/bin/nm", &strings(&["-gUj", path])).unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        ["__provider_hook", "_app_hook", "_main"]
    );
    assert_eq!(run(path, &[]).unwrap(), "true\n34\nprice\n42\n77");
}

#[test]
fn the_module_worker_wake_forwards_imports_before_requesting_a_take() {
    assert!(calls::WORKER.contains("bool exact_mac_calls_transfer(void *, void *);"));
    assert!(!calls::HEADER.contains("exact_mac_calls_transfer"));
    let imports = include_str!("../../../native-views/ModuleCarrier.swift");
    let (guard, forward) = imports.split_once("exact_mac_calls_transfer(").unwrap();
    assert!(guard.contains("acknowledgement != nil"));
    assert!(forward.contains("pumpAppModules()"));
    let carrier = include_str!("../../../swift/IbexCarrier.swift");
    let wake = carrier.split_once("func workerDidWake(").unwrap().1;
    let (guard, transfer) = wake.split_once("owner.transferIbexImports(").unwrap();
    assert!(guard.contains("Self.attached(to: owner) === self"));
    assert!(guard.contains("worker.wake === wake"));
    let (forward, _) = transfer.split_once("owner.take()").unwrap();
    assert!(forward.contains("owner.dispatchIbexImports()"));
    assert!(!forward.contains("exact_mac_calls_pump("));
}

#[test]
fn ios_deployment_target_agrees_with_the_bundle_minimum() {
    use super::deployment_target;
    let dir = tempfile::tempdir().unwrap();
    let mut app = contract::Manifest::read(dir.path()).unwrap();
    let host = (super::prebuilt::TRIPLE.to_string(), "16.0".to_string());
    assert_eq!(deployment_target(true, None).unwrap(), host);
    assert_eq!(deployment_target(true, Some(&app)).unwrap(), host);
    app.json["host"] = serde_json::json!({"ios": {"minimumOS": "17.1.2"}});
    for (simulator, suffix) in [(true, "-simulator"), (false, "")] {
        let (triple, minimum) = deployment_target(simulator, Some(&app)).unwrap();
        assert_eq!(minimum, "17.1.2");
        assert_eq!(triple, format!("arm64-apple-ios17.1.2{suffix}"));
    }
    for invalid in ["15.9", "17.0-simulator", "", "17.0.0.1"] {
        app.json["host"]["ios"]["minimumOS"] = invalid.into();
        assert!(deployment_target(true, Some(&app)).is_err(), "{invalid}");
    }
}

#[test]
fn status_bar_declarations_select_only_the_optional_controller_source() {
    for (attr, reloadable, selected) in [
        ("", false, false),
        (r#"status-bar-animation="fade""#, false, false),
        (r#"status-bar-style="auto""#, false, true),
        (r#"-exact-defer-system-gestures="bottom""#, false, true),
        ("system-bars-hidden=false", false, true),
        ("", true, true),
    ] {
        let plan =
            contract::compile(&format!("component App:\n  view:\n    column {attr}\n")).unwrap();
        let mut sources = Vec::new();
        super::select_system_bars(&mut sources, &plan, reloadable);
        assert_eq!(sources.len(), usize::from(selected), "{attr}");
        if let Some(path) = sources.first() {
            assert!(path.ends_with("system-bars/SystemBars.swift") && path.is_file());
        }
    }
}

#[test]
fn position_alone_links_paint_order() {
    for (position, linked) in [
        (r#""static""#, false),
        (r#""relative""#, true),
        (r#""absolute""#, true),
        (r#"(raised ? "relative" : "static")"#, true),
    ] {
        let source = format!(
            "component App:\n  state raised = true\n  view:\n    column:\n      box position={position}:\n        text \"Front\"\n      text \"Back\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut sources = Vec::new();
        let enabled = SwiftHooks::default().select_appearance(&plan, false, &mut sources);
        assert_eq!(enabled, linked, "{position}");
        assert_eq!(sources.iter().any(|p| p.ends_with("Style.swift")), linked);
    }
}

#[test]
fn blur_links_only_the_renderers_the_product_can_use() {
    let active = r#"(q.trim().isEmpty() ? "none" : "blur(2px)")"#;
    let quiet = r#"(q.trim().isEmpty() ? "none" : "blur(0px)")"#;
    for (filter, tier2, label, glyph) in [
        (r#""none""#, false, false, false),
        (r#""blur(0px)""#, true, false, false),
        (r#""blur(2px)""#, false, true, false),
        (r#""blur(2px)""#, true, true, true),
        (quiet, true, false, false),
        (active, true, true, true),
    ] {
        let source = format!(
            "component App:\n  state q = \" \"\n  view:\n    text \"Meal\" filter={filter}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut sources = Vec::new();
        let hooks = super::swift_hooks::SwiftHooks {
            tier2_text: tier2,
            ..Default::default()
        };
        let mut links = String::new();
        hooks.select_foreground_blur(&plan, false, &mut links, &mut sources);
        assert!(!links.contains("ImageBlurSurface"));
        let images = super::swift_hooks::SwiftHooks {
            images: true,
            ..hooks
        };
        images.select_foreground_blur(&plan, false, &mut links, &mut Vec::new());
        assert_eq!(links.contains("ImageBlurSurface"), label);
        let selected = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(
            selected("ForegroundBlur.swift"),
            label,
            "{filter}, tier2={tier2}"
        );
        assert_eq!(
            selected("BlurredGlyphTextView.swift"),
            glyph,
            "{filter}, tier2={tier2}"
        );
    }
}

fn emitted(hooks: SwiftHooks) -> String {
    let mut out = String::new();
    hooks.emit(&mut out);
    out
}

#[test]
fn video_retirement_forwards_the_departure_only_when_video_is_linked() {
    for video in [false, true] {
        let out = emitted(SwiftHooks {
            video,
            ..SwiftHooks::default()
        });
        let hook = out.lines().find(|line| line.contains("func retireVideo("));
        assert_eq!(hook.is_some(), video);
        if let Some(hook) = hook {
            assert!(hook.contains("view.retireVideoView(child, keepingDisplay: keepingDisplay)"));
            let moments = crate::build::moments::moments([hook]);
            assert!(moments.contains("retireVideo(host, view, keepingDisplay: departing)"));
        }
    }
}

#[test]
fn list_and_symbol_hooks_follow_grouped_rows_and_images() {
    for images in [false, true] {
        for grouped_rows in [false, true] {
            let out = emitted(SwiftHooks {
                images,
                appearance: true,
                grouped_rows,
                ..SwiftHooks::default()
            });
            assert_eq!(
                out.contains("func listSymbolConfiguration"),
                images && !grouped_rows
            );
            assert_eq!(out.contains("func groupedSymbol"), grouped_rows);
            assert!(!out.contains("UIListContentConfiguration"));
        }
    }
}

#[test]
fn colour_scopes_use_loaded_controllers_only_for_routed_apps() {
    for colour_scopes in [false, true] {
        for window_host in [false, true] {
            let out = emitted(SwiftHooks {
                colour_scopes,
                window_host,
                ..SwiftHooks::default()
            });
            let root = out
                .lines()
                .find(|line| line.contains("func routeScopeRoot"));
            assert_eq!(root.is_some(), colour_scopes);
            if let Some(root) = root {
                assert_eq!(
                    root.contains("host.controllers[visit]?.viewIfLoaded"),
                    window_host
                );
                assert_eq!(root.contains("{ nil }"), !window_host);
            }
            assert_eq!(
                out.contains("func barLuminance("),
                colour_scopes && window_host
            );
            // An app without scheme scopes or without routes has no code for them.
            assert_eq!(
                out.contains("func refreshBarSchemes"),
                colour_scopes && window_host
            );
        }
    }
    for (colour_scopes, owner) in [(false, "host"), (true, "placed.0")] {
        let mut hooks = SwiftHooks {
            window_host: true,
            modal_sheets: true,
            appearance: true,
            colour_scopes,
            route_detents: vec![(3, vec!["fit-content".into()])],
            ..SwiftHooks::default()
        };
        hooks.owner.enabled = true;
        let ground = format!("pageGround(placed.1, paint, {owner}.traitCollection, in: area)");
        assert!(emitted(hooks).contains(&ground));
    }
}

#[test]
fn only_sized_menus_read_the_button_face() {
    for (attr, sized) in [("", false), (r#"-exact-control-size="mini""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    select aria-label=\"Status\" {attr}:\n      option \"Open\"\n"
        )).unwrap();
        let hooks = select_opt_in_hosts(
            &plan,
            &super::root().join("apps/hello"),
            false,
            false,
            false,
            &mut Vec::new(),
            &super::core_product::Selected::of(&super::BuildAction::Link),
        )
        .unwrap();
        let links = emitted(hooks);
        assert_eq!(
            links.contains("snapshot.row(id, .buttonface)")
                || include_str!("../../../swift/Select.swift").contains(".buttonface"),
            sized
        );
    }
}

#[test]
fn button_and_select_construct_only_their_own_system_controls() {
    for (button, select_control) in [(true, false), (false, true), (true, true), (false, false)] {
        let links = emitted(SwiftHooks {
            button,
            select_control,
            ..SwiftHooks::default()
        });
        for (class, enabled) in [("Button", button), ("Select", select_control)] {
            assert_eq!(
                links.contains(&format!("return Scene{class}.self")),
                enabled
            );
            assert_eq!(
                links.contains(&format!("Scene{class}(type: .system)")),
                enabled
            );
        }
        assert!(!links.contains("isSystemPicker"));
    }
}

#[test]
fn only_a_product_with_a_switch_reaches_scene_switch() {
    assert!(!emitted(SwiftHooks::default()).contains("SceneSwitch"));
    let switch = emitted(SwiftHooks {
        switch_control: true,
        ..SwiftHooks::default()
    });
    assert!(
        switch.contains("let control = SceneSwitch()") && switch.contains("syncSwitchFace(id)")
    );
    assert!(!switch.contains(".colourscope"));
    let accented = emitted(SwiftHooks {
        switch_control: true,
        colour_scopes: true,
        ..SwiftHooks::default()
    });
    assert!(accented.contains("snapshot.row(UInt32(at), .colourscope)"));
}

#[test]
fn a_pooled_layer_drops_the_traits_of_its_last_box() {
    let scoped = emitted(SwiftHooks {
        colour_scopes: true,
        row_recycle: true,
        ..SwiftHooks::default()
    });
    assert!(scoped.contains("s.traitOwner = nil; s.paintedTraits = nil; return true"));
}

#[test]
fn grouped_switch_leaves_button_metrics_to_authored_buttons() {
    use super::super::button_metrics;
    let source = r#"component App:
  view:
    column:
      list listStyle="inset-grouped":
        section:
          row:
            text "Planned"
            input type="checkbox" switch checked=true disabled=true aria-label="Planned"
"#;
    let plan = contract::compile(source).unwrap();
    let admission = exact_core_link::admit_ios(&plan, false).unwrap();
    assert!(!admission.used.contains_key("style.control_size"));
    exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
    assert!(!button_metrics::sized(&plan));
    assert!(!exact_core_link::plan_uses_material(&plan));

    let mixed = contract::compile(&format!(
        "{source}      button \"Save\" -exact-control-size=\"small\"\n"
    ))
    .unwrap();
    exact_core_link::emit_uikit(&mixed, false, false, true, false).unwrap();
    let admission = exact_core_link::admit_ios(&mixed, false).unwrap();
    assert_eq!(admission.used["style.control_size"], 1);
    assert!(button_metrics::sized(&mixed));
    assert!(!exact_core_link::plan_uses_material(&mixed));
    assert!(exact_core_link::plan_uses_button_face(&mixed));
    assert_eq!(
        button_metrics::content(&mixed)
            .titles
            .into_keys()
            .collect::<Vec<_>>(),
        [(1, 2)]
    );
    let child_text_face = contract::compile(
        "component App:\n  view:\n    button appearance=\"auto\":\n      text \"OnlyChild\" text-align=\"start\" line-clamp=1\n",
    )
    .unwrap();
    assert!(exact_core_link::plan_uses_button_face(&child_text_face));

    let size = plan
        .bindings
        .iter()
        .position(|b| exact_core_plan::implicit_control_size(&b))
        .unwrap();
    let code = plan.code(plan.bindings.get(size).unwrap().expr);
    let id = exact_core_plan::direct(code, exact_plan::Opcode::Str).unwrap() as usize;
    let row = exact_schema::metrics::named(plan.strings.get(id).unwrap()).unwrap();
    assert_eq!(row.ios, exact_schema::MetricValue::Text("unset"));
    assert_eq!(row.web, row.ios);
    assert_eq!(row.macos, exact_schema::MetricValue::Text("mini"));

    let mut authored = plan.clone();
    authored.bindings.to_mut()[size].written = true;
    let mut wrong_word = plan;
    wrong_word.strings.set(id, "small");
    for invalid in [authored, wrong_word] {
        assert!(exact_core_link::admit_ios(&invalid, false)
            .unwrap_err()
            .contains("value.style.control_size"));
    }
}

#[test]
fn a_switch_without_handlers_posts_through_the_shown_native_entry() {
    use super::super::captured_inputs::CapturedInputs;
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"checkbox\" switch checked=true disabled=true aria-label=\"Locked\"\n",
    )
    .unwrap();
    let scrolled = CapturedInputs::for_plan(&plan, false, true, false, false).unwrap();
    assert!(
        scrolled.shown,
        "Switch.swift posts native input with the shown authority"
    );
}

#[test]
fn video_controls_are_admitted_on_both_apple_hosts() {
    use exact_core_plan::{AdmissionHost, StyleColumn};
    let links = exact_core_link::dynamic(StyleColumn::Web);
    for (props, controls) in [
        ("", false),
        ("controls=false", false),
        ("controls=true", true),
        ("controls=shown", true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  state shown = false\n  view\n    video \"demo.mp4\" {props} width=160 height=90\n"
        )).unwrap();
        for host in [
            AdmissionHost::Portable,
            AdmissionHost::Gtk,
            AdmissionHost::AndroidCanvas,
            AdmissionHost::AppKit,
            AdmissionHost::UIKit,
        ] {
            let admission = links.admit_on(host, &plan, |_, _| {}).unwrap();
            let refuses = matches!(host, AdmissionHost::Portable | AdmissionHost::Gtk);
            assert_eq!(
                admission.missing.contains_key("value.prop.controls"),
                controls && refuses,
                "{props}: {:?}",
                admission.missing
            );
        }
        exact_core_link::admit_ios(&plan, false).unwrap();
    }
    let audio =
        contract::compile("component App\n  view\n    audio \"demo.mp3\" controls=true\n").unwrap();
    assert!(links
        .admit_on(AdmissionHost::UIKit, &audio, |_, _| {})
        .unwrap()
        .missing
        .contains_key("node.Audio"));
}

#[test]
fn video_controls_link_only_when_reachable() {
    let dir = tempfile::tempdir().unwrap();
    for (props, resident, expected) in [
        ("", false, false),
        ("controls=false", false, false),
        ("controls=true", false, true),
        ("controls=shown", false, true),
        ("", true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  state shown = false\n  view\n    video \"demo.mp4\" {props} width=160 height=90\n"
        )).unwrap();
        let mut sources = vec![];
        let own = super::core_product::Selected::of(&super::BuildAction::Link);
        let selection = super::select_opt_in_hosts(
            &plan,
            dir.path(),
            false,
            resident,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        assert!(selection.video);
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("video/PlaybackControls.swift")),
            expected,
            "{props}, resident={resident}"
        );
    }
}

#[test]
fn navigation_observers_follow_module_selection_without_pulling_in_views() {
    for (native_views, app_modules) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let swift = emitted(SwiftHooks {
            native_views,
            app_modules,
            ..SwiftHooks::default()
        });
        assert_eq!(
            swift.matches("func projectNativeNavigationItem(").count(),
            usize::from(native_views || app_modules),
            "native_views={native_views} app_modules={app_modules}"
        );
        assert_eq!(swift.contains("SceneNativeViewContainer"), native_views);
    }
}

#[test]
fn product_names_derive_from_manifest_and_keep_shared_hosts_fixed() {
    use super::publication::ProductNames;

    let mut manifest = contract::Manifest::default();
    let unnamed = ProductNames::for_build(&manifest, false).unwrap();
    assert_eq!(
        (unnamed.product.as_str(), unnamed.module.as_str()),
        ("Hello", "ExactHello")
    );

    for name in ["Symbols", "Charts", "Plant Life"] {
        manifest.name = name.into();
        let app = ProductNames::for_build(&manifest, false).unwrap();
        assert_eq!(app.product, name);
        assert_eq!(app.bundle_dir(), format!("{name}.app"));
        assert_eq!(app.module, "ExactHost");
        assert_eq!(app.display_name, None);
    }

    let shared = ProductNames::for_build(&manifest, true).unwrap();
    assert_eq!(
        (shared.product.as_str(), shared.module.as_str()),
        ("Hello", "ExactHello")
    );
    assert_eq!(shared.display_name, None);

    manifest.name = "24x7: App".into();
    let sanitized = ProductNames::for_build(&manifest, false).unwrap();
    assert_eq!(
        (sanitized.product.as_str(), sanitized.module.as_str()),
        ("24x7 App", "ExactHost")
    );
    assert_eq!(sanitized.display_name.as_deref(), Some("24x7: App"));

    manifest.json["short_name"] = "24x7".into();
    let short = ProductNames::for_build(&manifest, false).unwrap();
    assert_eq!(short.display_name.as_deref(), Some("24x7"));

    // XML-illegal short_name fails before bundle creation (P13).
    let mut bad_manifest = contract::Manifest::default();
    bad_manifest.name = "Notes".into();
    bad_manifest.json["short_name"] = "N\u{0001}otes".into();
    let bad_dir = tempfile::tempdir().unwrap();
    let bad_out = bad_dir.path().join("never-created");
    let failure = ProductNames::prepare(&bad_out, &bad_manifest, false, None)
        .err()
        .expect("illegal XML scalar in short_name must fail");
    assert_eq!(failure.class(), exact_diag::Class::Finding);
    let err = failure.to_string();
    assert!(err.contains("short_name") && err.contains("U+0001"));
    let argv: Vec<String> = [
        "exact-apple-tool",
        "build",
        "simulator",
        "core",
        "--app",
        "/tmp/Notes/app.contract",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let outcome = failure.outcome_of(argv.clone());
    assert_eq!(outcome.findings.len(), 1);
    assert_eq!(outcome.findings[0].id, crate::failure::CHECK_FAILED.name);
    assert_eq!(
        outcome.findings[0].fixes[0].action,
        exact_diag::Action::Command { argv }
    );
    assert!(
        !bad_out.exists(),
        "must not create output directory on refusal"
    );

    // Resident plist options keep prebuilt Hello/ExactHello defaults for any app name.
    let mut notes = contract::Manifest::default();
    notes.name = "Notes".into();
    let resident_opts = super::publication::plist_options(
        "org.exact.notes",
        &notes.name,
        false,
        false,
        Vec::new(),
        &notes,
    )
    .unwrap();
    let resident_xml = exact_apple_stamp::plist::render_info_plist(&resident_opts);
    assert!(resident_xml.contains("<key>CFBundleExecutable</key><string>Hello</string>"));
    assert!(resident_xml.contains("<key>CFBundleName</key><string>Notes</string>"));
    assert!(resident_xml
        .contains("<key>UISceneDelegateClassName</key><string>ExactHello.SceneDelegate</string>"));

    // Shared hosts include dev-device (Own::DynamicCore) and ModuleHost.
    let dev_device = super::core_product::Selected::of(&super::BuildAction::LinkOwn(
        super::core_product::Own::DynamicCore,
    ));
    assert!(dev_device.is_shared_host());
    let module_host = super::core_product::Selected::of(&super::BuildAction::ModuleHost(
        Path::new("/tmp/host"),
        false,
    ));
    assert!(module_host.is_shared_host());
    let core_app = super::core_product::Selected::of(&super::BuildAction::LinkOwn(
        super::core_product::Own::Core,
    ));
    assert!(!core_app.is_shared_host());

    // Dotted product names append `.dSYM` rather than replacing the suffix after `.`.
    assert_eq!(
        super::dsym_path(Path::new("/out/App 2.0.app/App 2.0")),
        Path::new("/out/App 2.0.app/App 2.0.dSYM")
    );

    // Local provider module collisions resolve once into ProductNames and flow to Info.plist.
    let mut local_manifest = contract::Manifest::default();
    local_manifest.name = "LocalFoo".into();
    local_manifest.json["short_name"] = "Foo Short".into();
    let resolved = ProductNames::for_build(&local_manifest, false)
        .unwrap()
        .with_resolved_module(|m| matches!(m, "ExactHost" | "ExactHostApp"));
    assert_eq!(resolved.module, "ExactHostAppApp");
    let mut local_opts = super::publication::plist_options(
        "org.exact.localfoo",
        &resolved.product,
        false,
        false,
        Vec::new(),
        &local_manifest,
    )
    .unwrap();
    resolved.apply(&mut local_opts);
    let local_xml = exact_apple_stamp::plist::render_info_plist(&local_opts);
    assert!(local_xml.contains("<key>CFBundleDisplayName</key><string>Foo Short</string>"));
    assert!(local_xml.contains(
        "<key>UISceneDelegateClassName</key><string>ExactHostAppApp.SceneDelegate</string>"
    ));
}

#[test]
fn quick_look_needs_app_files_without_an_image_loader() {
    let mut config = super::super::CoreArchivePlan::default();
    config.uikit.show_file = true;
    let mut sources = Vec::new();
    SwiftHooks::default().attach_image_sources(&mut sources, &config);
    assert_eq!(sources.len(), 1);
    assert!(sources[0].ends_with("ExactAppFiles.swift"));
}

#[test]
fn a_picture_source_alone_links_only_the_pixel_reader() {
    let pixels = crate::selection::SymbolIndex::parse("0000 T _ImagePixels\n").unwrap();
    let mut hooks = SwiftHooks::default();
    assert!(super::product::check_image_roots(&hooks, &pixels).is_err());
    hooks.source_pictures = true;
    let mut sources = Vec::new();
    hooks.attach_image_sources(&mut sources, &Default::default());
    assert!(sources.is_empty(), "{sources:?}");
    assert!(!hooks.needs_app_files(&Default::default()));
    super::product::check_image_roots(&hooks, &pixels).unwrap();
    let loader = crate::selection::SymbolIndex::parse("0000 T _ImageLoader\n").unwrap();
    assert!(super::product::check_image_roots(&hooks, &loader).is_err());
    hooks.images = true;
    hooks.attach_image_sources(&mut sources, &Default::default());
    for file in [
        "ExactAppFiles.swift",
        "ImageLoader.swift",
        "ImagePixels.swift",
    ] {
        assert!(sources.iter().any(|path| path.ends_with(file)), "{file}");
    }
}

#[test]
fn image_constructor_roots_require_a_name_boundary() {
    const ENTRY: &str = "exact_images_clock_shown_create";
    for suffix in ["", "_styled_inputs", "_guarded_dialogs", "Extra"] {
        let nm = format!("T _{ENTRY}{suffix}\n");
        let roots = crate::selection::image_roots(&nm).unwrap();
        if suffix == "Extra" {
            assert!(roots.is_empty());
        } else {
            assert_eq!(roots, [ENTRY]);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn symbol_index_ignores_module_prefix_and_catches_real_swift_declarations() {
    fn parse(nm: &str) -> crate::selection::SymbolIndex<'_> {
        crate::selection::SymbolIndex::parse(nm).unwrap()
    }

    // App named SceneSliderDemo or EchoEchoSceneSlider with only AppDelegate must not trigger SceneSlider audit.
    let clean_nm = "\
0000000000000060 T _$s15SceneSliderDemo11AppDelegateCACycfC
0000000000000120 D _$s15SceneSliderDemo11AppDelegateCN
0000000000000120 D _$s04EchoA11SceneSlider11AppDelegateCN
00000000000001f0 s __DATA__TtC15SceneSliderDemo11AppDelegate
0000000000000258 S _$s15SceneSliderDemoMXM
0000000000000060 T _$s11ImageLoader11AppDelegateCN
0000000000000060 T _$s12revisionWork11AppDelegateCN
";
    let clean = parse(clean_nm);
    assert!(!clean.has_root("SceneSlider"));
    assert!(!clean.has_root("ImageLoader"));
    assert!(!clean.has_root("revisionWork"));
    assert!(clean.has_root("AppDelegate"));
    assert!(clean.image_roots().is_empty());

    let selection = "T _$s4Demo17syncListSelectionyyF\nT _$s4Demo12SelectionPanCMa\n";
    let found = parse(selection).matching(&[super::SELECTION_GESTURE]);
    assert!(
        found.len() == 1 && found[0].contains("SelectionPan"),
        "{found:?}"
    );

    let zero_mod = parse("0000000000000120 D _$s04EchoA11SceneSlider11AppDelegateCN\n");
    assert!(!zero_mod.has_root("SceneSlider"));
    assert!(zero_mod.has_root("AppDelegate"));

    // Swift acronym word rules keep uppercase+lowercase together (`URLDemo` + `Motion` -> `B` = `Motion`,
    // `URLDemo` + `own` -> `B` = `own`), plus `AA` same-as-module nominal and member declarations.
    let acronym_motion = parse("0000000000000120 D _$s13URLDemoMotion0B4PoseVN\n");
    assert!(acronym_motion.has_root("MotionPose"));
    assert!(!acronym_motion.has_root("DemoPose"));
    let acronym_own = parse("00000000000001f0 D _$s11URLDemo_own13SceneDelegateC0B3URLSSSgvpWvd\n");
    assert!(acronym_own.has_root("ownURL"));
    assert!(!acronym_own.has_root("DemoURL"));
    let aa_decl = parse("0000000000000120 D _$s10MotionPoseAAVN\n");
    assert!(aa_decl.has_root("MotionPose"));

    // Exact module-name members use `AA` after the nominal context (`ownURL.SceneDelegate.ownURL`,
    // `revisionWork.SessionView.revisionWork`) while type metadata does not.
    let own_url_meta = parse("0000000000000120 D _$s6ownURL13SceneDelegateCN\n");
    assert!(!own_url_meta.has_root("ownURL"));
    let own_url_field = parse("00000000000001f0 D _$s6ownURL13SceneDelegateCAASSSgvpWvd\n");
    assert!(own_url_field.has_root("ownURL"));
    let rev_work_meta = parse("0000000000000120 D _$s12revisionWork11SessionViewCN\n");
    assert!(!rev_work_meta.has_root("revisionWork"));
    let rev_work_field =
        parse("00000000000001f0 D _$s12revisionWork11SessionViewCAASDySSSays6UInt32VGGvpWvd\n");
    assert!(rev_work_field.has_root("revisionWork"));

    // Conformance descriptors, protocol witness tables, function signatures, and argument labels
    // where `AA` qualifies the module or sits under `LabelList` must not emit the module/label as a root.
    let witness_own_url =
        parse("0000000000000120 D _$s6ownURL13SceneTextAreaCAA0D9InputViewAAWP\n");
    assert!(!witness_own_url.has_root("ownURL"));
    assert!(witness_own_url.has_root("SceneTextArea"));
    assert!(witness_own_url.has_root("TextInputView"));

    let conformance_slider =
        parse("0000000000000120 D _$s11SceneSlider0A8TextAreaCAA0C9InputViewAAMc\n");
    assert!(!conformance_slider.has_root("SceneSlider"));
    assert!(conformance_slider.has_root("SceneTextArea"));
    assert!(conformance_slider.has_root("TextInputView"));

    let fn_sig_own_url = parse(
        "0000000000000120 T _$s6ownURL13shareCommandsyAA17AppleShareDecoderVAA11SessionViewCF\n",
    );
    assert!(!fn_sig_own_url.has_root("ownURL"));
    assert!(fn_sig_own_url.has_root("shareCommands"));
    assert!(fn_sig_own_url.has_root("AppleShareDecoder"));
    assert!(fn_sig_own_url.has_root("SessionView"));

    let label_list = parse("0000000000000120 T _$s5Notes7perform6ownURLySS_tF\n");
    assert!(label_list.has_root("perform"));
    assert!(label_list.has_root("String"));
    assert!(!label_list.has_root("ownURL"));

    // Live SceneSlider inside module SceneSliderDemo uses Swift word substitution (`0aB0`),
    // MotionPose inside Motion uses trailing literal (`0A4Pose`), revisionWork inside Work
    // uses subsequent member substitution (`08revisionA0`), and ownURL inside ownURLDemo
    // uses trailing literal (`0A3URL`).
    let seeded_nm = "\
0000000000000120 D _$s15SceneSliderDemo0aB0CN
0000000000000120 D _$s6Motion0A4PoseVN
0000000000000120 D _$s4Work11SessionViewC08revisionA033_0123456789ABCDEF0123456789ABCDEFLLSDySSSiGvpfi
0000000000000120 D _$s10ownURLDemo13SceneDelegateC0A3URLSSSgvpWvd
0000000000000120 D _$s5Notes11ImageLoaderCN
0000000000000120 T _exact_host_create
                 U _OBJC_CLASS_$_UIRefreshControl
";
    let seeded = parse(seeded_nm);
    assert!(seeded.has_root("SceneSlider"));
    assert!(seeded.has_root("MotionPose"));
    assert!(seeded.has_root("revisionWork"));
    assert!(seeded.has_root("ownURL"));
    assert!(seeded.has_root("ImageLoader"));
    assert!(seeded.has_c_symbol("exact_host_create"));
    assert!(seeded.has_root("UIRefreshControl"));
    assert_eq!(seeded.image_roots(), ["ImageLoader"]);

    assert!(crate::selection::image_roots(
        "T _exact_images_clock_shown_createExtra\n0000000000000060 T _$s31exact_images_clock_shown_create11AppDelegateCN\n"
    )
    .unwrap()
    .is_empty());

    // Release marker audit accepts a module named ownURLDemo and rejects a live ownURL member.
    let release_own_url_demo = parse("0000000000000060 T _$s10ownURLDemo13SceneDelegateCN\n");
    let release_expect = || super::publication::MarkerExpectations {
        flavor: "release",
        platform: "device",
        development: false,
        reference: false,
        resident: false,
        launch_marks: false,
        notes_checks: false,
        observed: false,
        own_observed: false,
        admits_canvas: false,
        sites_symbol: "exact_session_development_sites",
    };
    super::publication::verify_executable_markers(
        &release_own_url_demo,
        b"10ownURLDemo13SceneDelegateCN",
        release_expect(),
    )
    .unwrap();
    super::publication::verify_executable_markers(&witness_own_url, b"", release_expect()).unwrap();
    super::publication::verify_executable_markers(&fn_sig_own_url, b"", release_expect()).unwrap();
    let leaked_own_url =
        parse("00000000000001f0 D _$s10ownURLDemo13SceneDelegateC0A3URLSSSgvpWvd\n");
    for leaked in [&leaked_own_url, &own_url_field] {
        assert!(
            super::publication::verify_executable_markers(leaked, b"", release_expect())
                .unwrap_err()
                .to_string()
                .contains("ownURL")
        );
    }
}

#[cfg(unix)]
#[test]
fn demangler_errors_and_short_reads_refuse_the_index() {
    // Demangler failures surface as typed envelopes (never panicking or returning an empty index).
    let mut missing = std::process::Command::new("/bin/sh");
    missing.args([
        "-c",
        "echo 'xcrun: error: unable to find utility swift-demangle' >&2; exit 72",
    ]);
    let missing_err = crate::selection::symbols::run_demangler(
        &mut missing,
        &["_$s6ownURL13SceneDelegateCN".into()],
    )
    .unwrap_err();
    assert_eq!(missing_err.class(), exact_diag::Class::Environment);
    let env = exact_op::Envelope::new(
        Some("build"),
        missing_err.outcome_of(vec!["exact-apple-tool".into()]),
        exact_op::Receipt {
            tool: "exact-apple-tool".into(),
            version: "0".into(),
            argv: Vec::new(),
            input: serde_json::Value::Null,
            elapsed_ms: 0,
        },
        false,
    );
    assert_eq!(env.exit_code, 3);
    assert_eq!(env.findings[0].id, crate::failure::ENVIRONMENT.name);
    assert!(env.findings[0].message.contains("unable to find utility"));

    // A tool that closes stdin early and exits 0 must still fail rather than silently truncating.
    let mut early_close = std::process::Command::new("/bin/sh");
    early_close.args(["-c", "exec 0<&-; exit 0"]);
    let big_batch: Vec<String> = (0..8000)
        .map(|i| format!("_$s6ownURL13SceneDelegateC{i:06}CN"))
        .collect();
    let pipe_err = crate::selection::symbols::run_demangler(&mut early_close, &big_batch)
        .expect_err("early stdin close must fail instead of returning a partial index");
    assert!(pipe_err.to_string().contains("closed stdin"));
}

#[test]
fn forma_accent_reaches_the_window_only_for_themed_or_stampable_hosts() {
    let app = super::root().join("apple/tool/tests/accessibility/tint");
    let source = app.join("app.contract");
    let (themed, _) = super::origin::compile(&source, super::origin::Target::Core, |errors| {
        panic!("{errors:?}")
    })
    .unwrap();
    let plain = contract::compile(&fs::read_to_string(source).unwrap()).unwrap();
    for (plan, resident, dynamic, accent) in [
        (&themed, false, false, Some([0xc8102eff, 0xff453aff])),
        (&plain, false, false, None),
        (&plain, true, false, None),
        (&plain, false, true, None),
    ] {
        exact_core_link::admit_ios(plan, false).unwrap();
        let hosts = select_opt_in_hosts(
            plan,
            &app,
            false,
            resident,
            dynamic,
            &mut Vec::new(),
            &super::core_product::Selected::of(&super::BuildAction::Link),
        )
        .unwrap();
        assert!(hosts.radio_segments);
        assert_eq!(hosts.app_accent, accent);
        let expected = resident || dynamic || accent.is_some();
        let links = emitted(hosts);
        for read in [
            "ExactAccentColor",
            "window.tintColor =",
            "selectedSegmentTintColor =",
            "contrastingForeground(",
        ] {
            assert_eq!(
                links.contains(read),
                expected,
                "{read} resident={resident} dynamic={dynamic}"
            );
        }
    }
}

const HELLO: &str = include_str!("../../../../apps/hello/app.contract");

#[test]
fn radio_segments_follow_the_plan_and_reloadable_host() {
    let source = r#"component App:
  state current = "A"
  action choose(value: string):
    current = value
  view:
    row role="radiogroup" aria-label="Mode":
      for item in ["A", "B"] key=item:
        button role="radio" aria-checked=(current == item) press=choose(item) flex-grow=1 flex-basis=0:
          text item
"#;
    let selects = |source: &str, reloadable| {
        let plan = contract::compile(source).unwrap();
        let mut sources = Vec::new();
        let own = super::core_product::Selected::of(&super::BuildAction::Link);
        let hosts = select_opt_in_hosts(
            &plan,
            &super::root().join("apps/hello"),
            false,
            false,
            reloadable,
            &mut sources,
            &own,
        )
        .unwrap();
        let selected = sources.iter().any(|s| s.ends_with("RadioSegments.swift"));
        assert_eq!(selected, hosts.radio_segments);
        let links = emitted(SwiftHooks {
            radio_segments: selected,
            scroll_touch: true,
            ..Default::default()
        });
        assert_eq!(links.contains("struct RadioGroups"), !selected);
        assert_eq!(
            links.contains("extension RadioSegments: SceneTapTarget"),
            selected
        );
        selected
    };
    assert!(selects(source, false));
    let mixed = include_str!("../../tests/accessibility/radio.contract");
    assert!(selects(mixed, false));
    exact_core_link::admit_ios(&contract::compile(mixed).unwrap(), false).unwrap();
    for role in ["radio", "radiogroup"] {
        let custom = source.replace(
            &format!("role=\"{role}\""),
            &format!("role=\"{role}\" appearance=\"none\""),
        );
        assert!(!selects(&custom, false), "{role}");
    }
    let plain = source.replace("radiogroup", "group");
    assert!(!selects(&plain, false));
    assert!(selects(&plain, true));
    assert!(!selects(HELLO, false));
}

fn shelf(files: bool) -> exact_plan::Plan {
    let target = if files {
        r#"dropAccept="image/*, .csv" drop=receive"#
    } else {
        ""
    };
    contract::compile(&format!(
        r#"component App:
  state count = 0
  action receive(e: DragEvent):
    count = e.files.length
  view:
    column {target}:
      text `Count ${{count}}`
"#
    ))
    .unwrap()
}

#[test]
fn file_drops_require_a_uikit_host() {
    use crate::build::{core_product::Selected, BuildAction};
    let plan = shelf(true);
    for host in [(true, false, false), (false, false, true)] {
        let mut own = Selected::of(&BuildAction::Link);
        let error = own
            .configure_plan_providers(&plan, &serde_json::json!({}), host)
            .unwrap_err();
        assert!(error.to_string().contains("x-exact/file"));
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.books","name":"Books"}}"#,
    )
    .unwrap();
    let errors = crate::admit::admit_ios_plan(&plan, dir.path(), true).unwrap_err();
    assert!(errors.iter().any(|r| r.message.contains("x-exact/file")));
}

#[test]
fn file_drop_archives_match_the_swift_receiver() {
    use crate::build::{core_archive_recipe, core_product::Selected, BuildAction};
    let target = "aarch64-apple-ios";
    for files in [false, true] {
        let plan = shelf(files);
        let mut sources = Vec::new();
        let mut own = Selected::of(&BuildAction::Link);
        let hooks = select_opt_in_hosts(
            &plan,
            &super::root().join("apps/hello"),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        assert_eq!(
            sources.iter().any(|s| s.ends_with("motion/FileDrop.swift")),
            files
        );
        own.config.select_controls(&hooks);
        let core = own.ios_plan(false, ("rust-native", target, "shown"), false);
        let fixed = core_archive_recipe("out", &core, None).unwrap();
        let (_, session) = own.select_session_archive(Some(&plan), false, false, None);
        let ordinary = session
            .map(|a| a.recipe("out", target, "rust-native", "shown").2)
            .unwrap_or_default();
        for args in [fixed, ordinary] {
            assert_eq!(
                args.iter().any(|a| a.contains("exact_mac_file_drops")),
                files
            );
        }
    }
}

#[test]
fn a_native_bar_links_the_menus_and_drops_of_its_tabs_alone() {
    let page = |page: &str, tab: &str| {
        format!(
            r#"
routes nav:
  tab home "/"
  tab more "/more"
component App:
  state log = ""
  action pick(tab: string):
    nav = select(nav, tab)
  action receive(e: DragEvent):
    log = e.items.slice(0, 1).map((item) => item.data).join(",")
  view:
    column width="100%" height="100%" navigationKey=`${{top(nav).id}}`:
      link href="/more" draggable=true dataTransfer=DataTransfer(text="Rain", type="x-exact/card", data="c1") {page}:
        text log
      column id="options" popover="auto" role="menu":
        button "More" press=pick("more") popovertarget="options" popovertargetaction="hide"
      row role="tablist":
        for tab in ["home", "more"] key=tab:
          button role="tab" aria-selected=(nav.tab == tab) press=pick(tab) flex=1 {tab}:
            image "symbol:book"
            text tab
"#
        )
    };
    let selects = |source: &str| {
        let mut sources = Vec::new();
        let plan = contract::compile(source).unwrap();
        let mut own = super::core_product::Selected::of(&super::BuildAction::Link);
        own.config.uikit.bar_menus = true;
        select_opt_in_hosts(
            &plan,
            &super::root().join("apps/hello"),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        assert!(!sources
            .iter()
            .any(|s| s.ends_with("SidebarVisibility.swift")));
        ["TabMenus", "TabDrops", "TabContext"].map(|name| {
            let file = format!("tabs/{name}.swift");
            sources.iter().any(|s| s.ends_with(&file))
        })
    };
    let menu = r#"contextPopover="options""#;
    let action = r#"contextmenu=pick("more")"#;
    let drop = r#"dropAccept="x-exact/card" drop=receive"#;
    assert_eq!(selects(&page("", "")), [false; 3]);
    let elsewhere = page(&format!("{menu} {action}"), "");
    assert_eq!(selects(&elsewhere), [false; 3]);
    assert_eq!(selects(&page("", menu)), [true, false, true]);
    assert_eq!(selects(&page("", action)), [false, false, true]);
    assert_eq!(selects(&page("", drop)), [false, true, true]);
    assert_eq!(selects(&page("", "drop=receive")), [false, true, true]);
    let files = page("", r#"dropAccept="x-exact/file" drop=receive"#).replace(
        r#"draggable=true dataTransfer=DataTransfer(text="Rain", type="x-exact/card", data="c1")"#,
        "",
    );
    assert_eq!(selects(&files), [false; 3]);
    let filtered = contract::compile(&files.replace("x-exact/file", "image/*, .csv")).unwrap();
    let errors = crate::admit::admit_ios_plan(&filtered, &super::root().join("apps/hello"), false)
        .unwrap_err();
    assert!(
        errors.iter().any(|r| r.message.contains("native iOS tab")),
        "{errors:?}"
    );
}

#[test]
fn only_observed_editors_link_selection_beside_a_search_field() {
    for editor in ["input", "textarea"] {
        for (handler, observed) in [("", false), ("selectionchange=moved", true)] {
            let source = format!(
                r#"component App:
  state report = ""
  action moved(e: InputEvent):
    report = e.value
  view:
    column:
      input type="search" aria-label="Search"
      {editor} aria-label="Draft" {handler}
"#
            );
            let plan = contract::compile(&source).unwrap();
            let mut hooks = SwiftHooks {
                field: true,
                textarea: crate::selection::textarea(&plan),
                field_selection: crate::selection::field_selection(&plan),
                native_hints: true,
                ..Default::default()
            };
            hooks.configure_window_hosts(&plan, true, false, false, false, false);
            let mut sources = Vec::new();
            hooks.select_editors(true, true, &mut sources);
            let linked = |name: &str| sources.iter().any(|p| p.ends_with(name));
            assert!(linked("SearchField.swift"));
            assert_eq!(linked("TextArea.swift"), editor == "textarea");
            assert_eq!(linked("TextAreaSelection.swift"), observed);
            let links = emitted(hooks);
            assert_eq!(links.contains("struct TextAreaSelections"), !observed);
            assert_eq!(links.contains("extension SearchClear"), observed);
            assert_eq!(links.contains("r.editor_events"), observed);
        }
    }
}

#[test]
fn only_search_inputs_select_the_search_editor() {
    let hello = contract::compile(HELLO).unwrap();
    let mut sources = Vec::new();
    let mut hello_hooks = SwiftHooks {
        field: crate::selection::native(&hello, "Field"),
        ..Default::default()
    };
    hello_hooks.configure_window_hosts(&hello, false, false, false, false, false);
    hello_hooks.select_editors(false, false, &mut sources);
    assert!(!hello_hooks.search_field && sources.is_empty());

    for (ty, padded, reloadable, selected) in [
        (r#""text""#, false, false, false),
        (r#"(secure ? "password" : "text")"#, true, false, false),
        (r#""search""#, false, false, true),
        (r#""SEARCH""#, false, false, true),
        (r#"(secure ? "text" : "search")"#, true, false, true),
        (r#""text""#, true, true, true),
    ] {
        let padding = if padded { " padding=8" } else { "" };
        let plan = contract::compile(&format!(
            r#"component App:
  state secure = false
  view:
    input type={ty}{padding} placeholder="Code" aria-label="Code"
"#,
        ))
        .unwrap();
        let mut hooks = SwiftHooks {
            field: crate::selection::native(&plan, "Field"),
            native_hints: crate::selection::native_hints(&plan),
            padded_fields: crate::selection::field_insets(&plan),
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.configure_window_hosts(&plan, false, false, false, false, reloadable);
        hooks.select_editors(false, true, &mut sources);
        let links = emitted(hooks);
        let linked = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert!(links.contains("func applyTextInputHints("));
        assert_eq!(linked("SearchField.swift"), selected, "{ty}");
        assert_eq!(
            linked("InsetSearchTextField.swift"),
            selected && padded,
            "{ty}"
        );
        assert_eq!(
            links.contains("return singleLineFieldType("),
            selected,
            "{ty}"
        );
        assert_eq!(
            links.contains("typealias PlatformSearchField"),
            selected && !padded,
            "{ty}"
        );
    }
}

#[test]
fn device_push_entitlement_tracks_the_signing_environment() {
    for (debug, expected) in [(true, "development"), (false, "production")] {
        let mut grants = Entitlements::new(
            &Default::default(),
            "dev.exact.alerts",
            SdkTarget::Device,
            debug,
            true,
            false,
        );
        assert!(!grants.plist(false).contains("aps-environment"));
        grants.enable_push(debug);
        assert_eq!(
            serde_json::to_value(&grants).unwrap()["aps-environment"],
            expected
        );
        assert!(grants
            .plist(false)
            .contains(&format!("<string>{expected}</string>")));
    }
}

#[test]
fn activity_press_parameters_keep_reflection_in_release() {
    use crate::build::{core_product::Selected, BuildAction};
    let mut own = Selected::of(&BuildAction::Link);
    own.activity_presses = true;
    let flags = super::macos_release_swift_flags(own.has_intent_parameters());
    assert!(!flags
        .iter()
        .any(|flag| flag == "-disable-reflection-metadata"));
}

#[test]
fn label_ink_has_one_provider_for_each_unguarded_reader() {
    for appearance in [false, true] {
        let hooks = SwiftHooks {
            accessibility: true,
            appearance,
            ..Default::default()
        };
        assert_ne!(appearance, emitted(hooks).contains("func labelInk("));
    }
    for (attributes, reader) in [
        (r#"text-wrap-style="balance""#, "GlyphTextView.swift"),
        (
            r#"text-wrap-style="balance" color="red""#,
            "GlyphTextView.swift",
        ),
        (r#"user-select="text""#, "SelectableParagraph.swift"),
        (
            r#"user-select="text" writing-mode="vertical-rl""#,
            "ColumnReader.swift",
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    text \"Shaped\" {attributes} width=200\n"
        ))
        .unwrap();
        let (tier2_text, _, _, _, mut sources) = crate::build::core_product_tier2_plan_check(&plan);
        let mut hooks = SwiftHooks {
            tier2_text,
            ..Default::default()
        };
        super::super::swift_hooks::window_hooks::attach_text_selection(
            &mut hooks,
            &plan,
            false,
            &mut sources,
        );
        hooks.appearance = hooks.select_appearance(&plan, false, &mut sources);
        assert!(
            sources.iter().any(|path| path.ends_with(reader)),
            "{attributes}"
        );
        let style = sources.iter().any(|path| path.ends_with("Style.swift"));
        assert_eq!(
            style,
            attributes.contains("color") || !tier2_text,
            "{attributes}"
        );
        assert_ne!(
            style,
            emitted(hooks).contains("func labelInk("),
            "{attributes}"
        );
    }
}

#[test]
fn a_phone_link_token_is_always_a_signable_resource() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(crate::build::actor::EDIT_LINK);
    for token in [*b"#!0123456789abcd", *b"\xcf\xfa\xed\xfe0123456789ab"] {
        super::write_edit_link(dir.path(), token).unwrap();
        assert!(
            exact_toolchain::payload::unsigned_ios_file(&file, false),
            "{token:?}"
        );
    }
}
