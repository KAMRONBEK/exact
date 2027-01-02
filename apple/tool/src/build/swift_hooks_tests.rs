use super::{DeliveryHooks, SwiftHooks, DELIVERY_HOOKS, ORIGIN_DELIVERY_HOOKS};

#[path = "header_hooks_tests.rs"]
mod header;

#[path = "drag_hooks_tests.rs"]
mod drag;

fn host_hooks(hooks: SwiftHooks) -> String {
    let mut out = String::new();
    hooks.emit_host_hooks(&mut out);
    out
}

#[test]
fn a_resident_session_is_not_asked_to_keep_turn_records() {
    let created = |resident| super::create_app_session("create", "measure", resident);
    assert!(created(false).contains("keepTurnRecords(made)"));
    assert!(!created(true).contains("keepTurnRecords"));
}

#[test]
fn the_label_fallback_uses_foundation_literal_equality() {
    let mut links = String::new();
    SwiftHooks::default().emit(&mut links);
    assert!(links.contains("(label.text as NSString?)?.isEqual(to: t)"));
}

#[test]
fn a_label_defers_only_to_the_controls_a_product_selects() {
    let hook = |hooks: SwiftHooks| {
        host_hooks(hooks)
            .lines()
            .find(|line| line.contains("func drawsItsOwnText"))
            .map(str::to_owned)
    };
    let typography = || SwiftHooks {
        typography: true,
        ..SwiftHooks::default()
    };
    assert_eq!(hook(typography()), None);
    assert_eq!(
        hook(SwiftHooks {
            button: true,
            ..SwiftHooks::default()
        }),
        None
    );
    let button = hook(SwiftHooks {
        button: true,
        ..typography()
    })
    .unwrap();
    assert!(button.contains("view is UIButton") && !button.contains("UITextField"));
    let both = hook(SwiftHooks {
        button: true,
        field: true,
        ..typography()
    })
    .unwrap();
    assert!(both.contains("view is UIButton || view is UITextField"));
    let select = |captured_shown| SwiftHooks {
        select_control: true,
        captured_shown,
        ..typography()
    };
    let select_only = hook(select(false)).unwrap();
    assert!(select_only.contains("view is UIButton") && !select_only.contains("UITextField"));

    let shown = host_hooks(select(true));
    assert!(shown.contains("guard let shown = snapshot.shown(target) else { return false }"));
    assert!(!shown.contains("snapshot?.shown(target)"));
    assert!(shown.contains("shown.authority.raw, $0.baseAddress, $0.count, &queued"));
    assert!(shown.contains(
        "if queued { runPosted(shown: true, activation: true, completion: completion) }\n    return queued"
    ));
    let direct = host_hooks(select(false));
    assert!(direct.contains("exact_session_text(session, &t, $0.baseAddress, $0.count)"));
    assert!(direct.contains("runPosted(activation: true, completion: completion)\n    return true"));
}

#[test]
fn only_a_product_with_a_drive_caller_keeps_turn_records() {
    let keeps = |hooks| host_hooks(hooks).contains("exact_session_keep_turns(session)");
    let default = SwiftHooks::default;
    assert!(!keeps(default()));
    assert!(keeps(SwiftHooks {
        development: true,
        ..default()
    }));
    assert!(keeps(SwiftHooks {
        list_acceptance: true,
        ..default()
    }));
}

#[test]
fn row_recycle_hooks_are_void_without_lists_and_stub_only_unselected_features() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(plain.contains("typealias RowRecyclePlan = Void"));
    assert!(plain.contains("func prepareRowRecycle("));
    assert!(plain.contains("func viewShapeFlags("));
    assert!(!plain.contains("SceneFlag.nativeHover"));

    let mut list = String::new();
    SwiftHooks {
        row_recycle: true,
        images: true,
        hover: true,
        ..SwiftHooks::default()
    }
    .emit(&mut list);
    assert!(!list.contains("typealias RowRecyclePlan = Void"));
    assert!(list.contains("SceneFlag.nativeHover"));
    assert!(!list.contains("func resetRecycledImage("));
    assert!(!list.contains("func resetRecycledHover("));
    assert!(!list.contains("func resetRecycledLabel("));
    assert!(!list.contains("func clearAttributedForTypography("));
    let input_stub = "func resetRecycledInput(_ id: UInt32, _ view: UIView) {}";
    assert!(list.contains(input_stub));
    assert!(!list.contains("clearImageLoadFailure"));

    let mut list_with_fields_and_typography = String::new();
    SwiftHooks {
        row_recycle: true,
        typography: true,
        field: true,
        ..SwiftHooks::default()
    }
    .emit(&mut list_with_fields_and_typography);
    assert!(!list_with_fields_and_typography.contains("func resetRecycledInput("));
    assert!(list_with_fields_and_typography.contains(
        "func clearAttributedForTypography(_ view: SessionView, _ label: UILabel) { view.clearAttributedWithoutKernScan(label) }"
    ));
    assert!(list_with_fields_and_typography.contains(
        "func resetRecycledLabel(_ view: SessionView, _ child: UIView) { view.resetRecycledTypography(child) }"
    ));
}

#[test]
fn ibex_carrier_hooks_are_empty_stubs_until_opted_in() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(plain.contains("@inline(__always) func prepareIbexCarrier() -> AnyObject? { nil }"));
    assert!(!plain.contains("IbexCarrierHost"));
    assert!(!plain.contains("installIbexCarrier"));
    assert!(!plain.contains("pumpIbexCarrier"));

    let mut hooks = SwiftHooks {
        ibex_carrier: true,
        ..SwiftHooks::default()
    };
    let mut wired = String::new();
    hooks.emit(&mut wired);
    assert!(wired.contains("IbexCarrierHost.loadBundled(plan: $0)"));
    assert!(!wired.contains("DeliveryHost"));
    assert!(!wired.contains("LiveDevReloader"));

    assert!(!wired.contains("useWindowPlan"));
    hooks.window_host = true;
    hooks.in_app_abi = true;
    for delivery in [DeliveryHooks::None, DeliveryHooks::View] {
        hooks.delivery = delivery;
        let mut window = String::new();
        hooks.emit(&mut window);
        assert!(window.contains("carrier?.useWindowPlan { (UIApplication.shared.delegate as? AppDelegate)?.loadedExactApp }"));
    }
    let mut resident_wired = String::new();
    SwiftHooks {
        ibex_carrier: true,
        resident: true,
        ..SwiftHooks::default()
    }
    .emit(&mut resident_wired);
    assert!(resident_wired.contains("LiveDevReloader.attached(to: self)?.currentRevision"));
    assert!(wired.contains("(carrier as? IbexCarrierHost)?.close()"));
    assert!(wired.contains("func installIbexCarrier("));
    assert!(wired.contains("func pumpIbexCarrier("));
    assert!(wired.contains("func closeIbexCarrierHost("));

    // Both snapshot installation and live sampling use the same viewport query.
    assert!(super::GESTURE_BRIDGE_C_HEADER.contains(
        "bool exact_gesture_reorder_refresh(void *, double, uint64_t, void *, ExactReorderListQuery);"
    ));
    assert!(super::GESTURE_BRIDGE_C_HEADER
        .contains("typedef void (*ExactReorderVisit)(const void *, void *, ExactReorderRowEmit);"));
    assert!(super::GESTURE_BRIDGE_C_HEADER.contains(
        "bool exact_gesture_reorder_sync_snapshot(void *, const void *, ExactReorderVisit, double, void *, ExactReorderListQuery, ExactReorderHandleEmit);"
    ));

    let mut delivered = String::new();
    SwiftHooks {
        ibex_carrier: true,
        delivery: DeliveryHooks::View,
        ..SwiftHooks::default()
    }
    .emit(&mut delivered);
    assert!(delivered.contains(
        "DeliveryHost.loadPlanAndAsset(attachedTo: view, planName: \"hello.plan\", assetName: \"app.ibc\")"
    ));
    assert!(delivered.contains("exact_ibex_update_loads("));
    assert!(!wired.contains("exact_ibex_update_loads("));
    assert!(delivered.contains("host.onDemoted"));
    assert!(delivered.contains("carrier.reload(plan: p, ibc: b)"));

    let mut origin_delivered = String::new();
    SwiftHooks {
        ibex_carrier: true,
        delivery: DeliveryHooks::Origin,
        ..SwiftHooks::default()
    }
    .emit(&mut origin_delivered);
    assert!(origin_delivered.contains("planName: \"origin.plan\", assetName: \"app.ibc\""));
}

#[test]
fn rust_queries_and_module_views_share_one_pump() {
    let queries = include_str!("../../../queries/Queries.swift");
    assert!(queries.contains("if refused { return refuse("));
    for app_modules in [true, false] {
        let mut hooks = String::new();
        SwiftHooks {
            rust_queries: true,
            app_modules,
            ..SwiftHooks::default()
        }
        .emit(&mut hooks);
        let linked = format!("{hooks}{queries}");
        assert_eq!(linked.matches("func pumpIbexCarrier(").count(), 1);
        assert_eq!(linked.contains("view.pumpAppModules()"), app_modules);
        // An answer that leads to a module's call needs the second pass.
        assert_eq!(hooks.contains("for _ in 0..<2 {"), app_modules);
        assert!(hooks.contains("pumpQueries(view)"));
    }
}

#[test]
fn app_code_alone_uses_queries_worker_without_javascript_and_mixed_uses_ibex_carrier() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let dir = tempfile::tempdir().unwrap();

    // Plain app without app.rs emits no app-code hook or worker bridge.
    let mut plain_hooks = SwiftHooks::default();
    let (mut plain_header, mut plain_sources, mut plain_swift) =
        (String::new(), Vec::new(), String::new());
    plain_hooks.attach_optional_bridges(
        dir.path(),
        true,
        &plan,
        false,
        &mut plain_header,
        &mut plain_sources,
    );
    plain_hooks.emit(&mut plain_swift);
    assert!(!plain_header.contains("exact_app_libraries"));
    assert!(!plain_swift.contains("installAppCode"));
    assert!(!plain_sources
        .iter()
        .any(|p| p.ends_with("AppWorker.swift") || p.ends_with("IbexCarrier.swift")));

    // Standalone app.rs release links statically through Queries.swift with zero IbexCarrier.
    let mut rust_only = SwiftHooks {
        app_code: true,
        app_code_loaded: false,
        ..SwiftHooks::default()
    };
    let (mut header, mut sources, mut swift) = (String::new(), Vec::new(), String::new());
    rust_only.attach_optional_bridges(dir.path(), false, &plan, false, &mut header, &mut sources);
    rust_only.emit(&mut swift);
    assert!(header.contains("exact_app_libraries_install"));
    assert!(header.contains("exact_mac_calls_start"));
    assert!(!header.contains("exact_ibex_carrier_create"));
    assert!(sources.iter().any(|p| p.ends_with("AppWorker.swift")));
    assert!(sources.iter().any(|p| p.ends_with("Queries.swift")));
    assert!(!sources.iter().any(|p| p.ends_with("IbexCarrier.swift")));
    assert!(swift
        .contains("func loadAppCodeLibraries() -> UnsafeRawPointer? { exact_app_libraries() }"));
    assert!(swift.contains("exact_app_libraries_install(worker, loadAppCodeLibraries())"));
    assert!(!sources.iter().any(|p| p.ends_with("LibraryServices.swift")));
    assert!(!swift.contains("ExactLibraryServicesHost"));
    assert!(swift.contains("{ pumpQueries(view) }"));
    assert!(!swift.contains("IbexCarrierHost"));
    assert!(!swift.contains("dlopen("));

    // Simulator dev with app.rs + app.ts loads AppCode.dylib dynamically beside IbexCarrier.
    let mut mixed_dev = SwiftHooks {
        app_code: true,
        app_code_loaded: true,
        ibex_carrier: true,
        ..SwiftHooks::default()
    };
    let (mut header, mut sources, mut swift) = (String::new(), Vec::new(), String::new());
    mixed_dev.attach_optional_bridges(dir.path(), true, &plan, false, &mut header, &mut sources);
    mixed_dev.emit(&mut swift);
    assert!(sources.iter().any(|p| p.ends_with("AppWorker.swift")));
    assert!(sources.iter().any(|p| p.ends_with("IbexCarrier.swift")));
    assert!(!sources.iter().any(|p| p.ends_with("Queries.swift")));
    assert!(swift.contains("dlopen(appCode, RTLD_NOW)"));
    assert!(swift.contains("IbexCarrierHost.loadBundled(plan: $0)"));
}

#[test]
fn delivery_hooks_are_emitted_only_when_opted_in() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(
        !plain.contains("Delivery"),
        "an app without delivery.json names no hook"
    );

    let mut wired = String::new();
    SwiftHooks {
        delivery: DeliveryHooks::View,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert_eq!(wired.matches(DELIVERY_HOOKS).count(), 1);
    assert!(
        !DELIVERY_HOOKS.contains("try"),
        "a refused launch must fall back, not throw"
    );
    assert!(!wired.contains("OriginStartup"));

    let mut origin = String::new();
    SwiftHooks {
        delivery: DeliveryHooks::Origin,
        ..SwiftHooks::default()
    }
    .emit(&mut origin);
    assert_eq!(origin.matches(ORIGIN_DELIVERY_HOOKS).count(), 1);
    assert!(origin.contains("DeliveryHost.originPlanPath(attachedTo: startup)"));
    assert!(origin.contains("DeliveryHost.transfer(from: startup, to: view)"));
}

/// The origin start reads the delivered envelope, so the plan is resolved before
/// `exact_origin_begin`, and the host reaches the mounted view before it opens.
#[test]
fn origin_startup_resolves_delivery_before_its_start_and_hands_the_host_to_its_view() {
    let source = include_str!("../../../swift/OriginStartup.swift");
    let at = |needle: &str| {
        source
            .find(needle)
            .unwrap_or_else(|| panic!("OriginStartup.swift names {needle}"))
    };
    assert!(at("originDeliveryPlan(self)") < at("start = exact_origin_begin("));
    assert!(at("transferOriginDelivery(self, to: host)") < at("host.open("));
    assert!(source[at("func sceneDidDisconnect")..].contains("closeOriginDelivery(self)"));
}

#[path = "gesture_hooks_tests.rs"]
mod gesture;

#[test]
fn gesture_bridge_hooks_are_empty_stubs_until_opted_in() {
    let mut plain = String::new();
    SwiftHooks {
        appearance: true,
        ..SwiftHooks::default()
    }
    .emit(&mut plain);
    assert!(
        plain.contains("@inline(__always) func hasGestureBridge(_ view: UIView) -> Bool { false }")
    );
    assert!(!plain.contains("func attachGestureBridge("));
    assert!(plain.contains("@inline(__always) func gestureFace(_ id: UInt32) {}"));
    assert!(plain.contains("@inline(__always) func resetRecycledGesture(_ view: UIView) {}"));
    assert!(!plain.contains("func syncGestureBridge("));
    assert!(plain.contains("@inline(__always) func detachAllGestureBridges() {}"));
    assert!(!plain.contains("ExactGestureBridge"));
    assert!(!plain.contains("ScrollPolicyPan"));
    let mut pans = String::new();
    SwiftHooks {
        appearance: true,
        transform: true,
        ..Default::default()
    }
    .emit(&mut pans);
    assert!(pans.contains("$0 is ScrollPolicyPan"));
    assert!(!pans.contains("ExactGestureBridge"));

    let mut wired = String::new();
    SwiftHooks {
        appearance: true,
        gestures: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(!wired.contains("func attachGestureBridge("));
    assert!(wired.contains("func hasGestureBridge(_ view: UIView) -> Bool { view.gestureRecognizers?.contains(where: { $0 is ExactGestureBridge || $0 is ExactReorderRecognizer || $0 is ExactHeightDrag }) == true }"));
    assert!(wired.contains("SceneTable.gesture.rawValue"));
    assert!(wired.contains("ExactGestureBridge.sync(view, in: self, row: row, dsl: dsl)"));
    assert!(wired.contains("ExactGestureBridge.detach(view, returningTo: self)"));
    assert!(wired.contains("GestureSessionHost.closeHost(self)"));
    assert!(wired.contains("ExactGestureBridge.detach(view)"));
    assert!(!wired.contains("func syncGestureBridge("));
    assert!(!wired.contains("func detachGestureBridge(_ bridge:"));
    assert!(super::GESTURE_BRIDGE_C_HEADER.contains("exact_gesture_sample_transform"));
    assert!(super::GESTURE_BRIDGE_C_HEADER
        .contains("ExactGestureRegistration exact_gesture_register_dsl"));
    assert_eq!(
        super::scene_catalogue(false, false, true, true, false),
        "rust-native"
    );
    assert_eq!(
        super::scene_catalogue(true, false, true, true, true),
        "rust-vectors-native-images"
    );
}

#[test]
fn sdui_hooks_are_void_without_surfaces_and_bind_session_bridge_when_selected() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(plain.contains("typealias ExactSduiHostRef = Void"));
    assert!(plain.contains("func hasSduiBridge() -> Bool { false }"));
    assert!(plain.contains("func attachSduiBridgeIfSelected("));
    assert!(!plain.contains("ExactSduiSessionBridge"));

    let mut enabled = String::new();
    SwiftHooks {
        sdui: true,
        ..SwiftHooks::default()
    }
    .emit(&mut enabled);
    assert!(enabled.contains("typealias ExactSduiHostRef = ExactSduiSessionBridge"));
    assert!(enabled.contains("ExactSduiSessionBridge(sessionId: sessionId"));
    assert!(enabled.contains("viewportHeight: bounds.height"));
    assert!(enabled.contains("func hasSduiBridge() -> Bool { true }"));
}

#[test]
fn fold_env_selection_omits_hello_and_selects_fold_regions_1245() {
    let hello = contract::compile_path(&crate::root().join("apps/hello/app.contract")).unwrap();
    assert!(
        !crate::selection::fold_env(&hello),
        "P9: apps/hello must never select FoldHost.swift"
    );

    let notes = contract::compile_path(&crate::root().join("apps/notes/app.contract")).unwrap();
    assert!(
        !crate::selection::fold_env(&notes),
        "P9: apps/notes must not select FoldHost.swift"
    );

    let keyboard = contract::compile("component App:\n  action ping():\n    let x = 1\n  view:\n    main keyboardgeometrychange=ping\n").unwrap();
    assert!(crate::selection::fold_env(&keyboard));
    assert!(crate::selection::keyboard_geometry(&keyboard));
    assert!(!crate::selection::keyboard_geometry(&hello));
    let mut links = String::new();
    SwiftHooks {
        fold_env: true,
        keyboard_geometry: true,
        ..SwiftHooks::default()
    }
    .emit(&mut links);
    assert!(links.contains("exact_session_keyboard_settled"));
    let segments = contract::compile(include_str!(
        "../../../../contract/corpus/segments.contract"
    ))
    .unwrap();
    assert!(crate::selection::fold_env(&segments));

    let regions_only = contract::compile(
        "component App\n  view\n    view padding-top=\"env(-exact-layout-margins-inset-top)\"\n      text \"Hi\"\n",
    )
    .unwrap();
    assert!(crate::selection::fold_env(&regions_only));

    let segment_style_only = contract::compile(
        "component App\n  view\n    view width=\"env(viewport-segment-width 0 0)\"\n      text \"Hi\"\n",
    )
    .unwrap();
    assert!(crate::selection::fold_env(&segment_style_only));

    for (name, ty, selected) in [
        ("pointer", "string", false),
        ("differentiateWithoutColor", "bool", true),
        ("showBorders", "bool", true),
        ("prefersReducedResourceUsage", "bool", true),
        ("prefersReducedMotion", "bool", true),
        ("prefersReducedTransparency", "bool", true),
        ("prefersContrast", "string", true),
        ("prefersColorScheme", "string", true),
        ("screenReader", "string", true),
    ] {
        let source = format!(
            "type V = {{ {name}: {ty} }}\ncomponent App:\n  resource v = exactViewport() as shape V\n  view:\n    text `${{v.{name}}}`\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            crate::selection::viewport_preferences(&plan),
            selected,
            "{name}"
        );
        assert_eq!(crate::selection::fold_env(&plan), selected, "{name}");
        // Only a reader links the setting and its notification.
        let color = crate::selection::color_differentiation(&plan);
        assert_eq!(color, name == "differentiateWithoutColor", "{name}");
        let borders = crate::selection::show_borders(&plan);
        assert_eq!(borders, name == "showBorders", "{name}");
        assert_eq!(
            crate::selection::resource_usage(&plan),
            name == "prefersReducedResourceUsage",
            "{name}"
        );
    }
}

/// The stand-in of a linked setting is made unavailable, so a sampler that still calls it is refused.
#[cfg(target_os = "macos")]
#[test]
fn a_linked_display_setting_takes_the_place_of_its_stand_in() {
    let root = crate::root();
    let sampler = root.join("apple/swift/ViewportPreferences.swift");
    let sampler = std::fs::read_to_string(sampler).unwrap();
    let view =
        "import UIKit\nfinal class SessionView: UIView { func scheduleViewportUpdate() {} }\n";
    let settings = [
        ("colorDifferentiation", "ColorDifferentiation"),
        ("visibleBorders", "VisibleBorders"),
    ];
    for linked in 0..4 {
        let dir = tempfile::tempdir().unwrap();
        let mut source = sampler.clone();
        let mut files = vec![
            dir.path().join("Sampler.swift"),
            dir.path().join("View.swift"),
        ];
        for (bit, (name, file)) in settings.iter().enumerate() {
            if linked & (1 << bit) != 0 {
                let stand_in = format!("@inline(__always) private func {name}<");
                assert!(source.contains(&stand_in), "{name}");
                let refused = format!("@available(*, unavailable) {stand_in}");
                source = source.replace(&stand_in, &refused);
                files.push(root.join(format!("apple/swift/{file}.swift")));
            }
        }
        std::fs::write(&files[0], source).unwrap();
        std::fs::write(&files[1], view).unwrap();
        let out = std::process::Command::new("xcrun")
            .args(["--sdk", "iphonesimulator", "swiftc", "-typecheck"])
            .args(["-target", "arm64-apple-ios16.0-simulator", "-swift-version"])
            .arg("5")
            .args(&files)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "linked={linked}:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn view_types_follow_the_linked_hosts() {
    for (images, vectors) in [(true, false), (false, true), (false, false), (true, true)] {
        let links = host_hooks(SwiftHooks {
            images,
            vectors,
            tier2_text: images,
            ..SwiftHooks::default()
        });
        assert_eq!(links.contains("return SceneImageView.self"), images);
        assert_eq!(links.contains("return SceneVectorView.self"), vectors);
        assert_eq!(links.contains("func isVectorViewHook"), vectors);
        assert_eq!(links.contains("func isGlyphTextHook"), images);
        assert!(!links.contains("func installEditor"));
    }
}

#[test]
fn textarea_hooks_are_absent_by_default_and_selected_only_for_textarea_plans_1245_s2() {
    let mut plain = String::new();
    SwiftHooks {
        field: true,
        native_hints: true,
        text_styles: true,
        typography: true,
        ..SwiftHooks::default()
    }
    .emit(&mut plain);
    assert!(
        !plain.contains("SceneTextArea"),
        "P9: field-only Links.swift must not mention SceneTextArea"
    );
    assert!(plain.contains("case SceneKind.field.rawValue:"));
    assert!(plain.contains("SessionView.PlatformTextField.self"));
    assert!(plain.contains("view.installField(field)"));
    assert!(!plain.contains("UITextView"));

    let mut wired = String::new();
    SwiftHooks {
        field: true,
        textarea: true,
        typography: true,
        native_hints: true,
        text_styles: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(wired.contains("SceneFlag.fieldMultiline"));
    assert!(wired.contains("return SceneTextArea.self"));
    assert!(wired.contains("view.installTextArea(area)"));
    assert!(wired.contains("func applyTextAreaGate(_ view: SessionView"));
    for editor in [&plain, &wired] {
        assert!(!editor.contains("func retireTextArea("));
        assert!(!editor.contains("func disposeTextArea("));
        assert!(editor.contains(&super::text_input_hints(false, false, false)));
        assert!(editor.contains(super::TEXT_INPUT_ALIGNMENT));
        assert!(editor.contains(super::TEXT_INPUT_DIRECTION));
    }
    assert!(wired.contains("view is UITextView"));

    // P9: apps/hello, apps/shop, apps/caltrain, and apps/notes (input-only) must NOT select TextArea.swift.
    for app in ["hello", "shop", "caltrain", "notes"] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        assert!(
            !crate::selection::textarea(&plan),
            "P9: apps/{app} must not select TextArea.swift (0 B)"
        );
    }

    // A plan declaring `textarea` MUST select TextArea.swift.
    let multiline = contract::compile(
        "component App\n  state body = \"\"\n  action edit(v: string)\n    body = v\n  view\n    textarea value=body input=edit aria-label=\"Body\"\n",
    )
    .unwrap();
    assert!(crate::selection::textarea(&multiline));
    assert!(crate::selection::native(&multiline, "Field"));

    // Single-line `input` must NOT select TextArea.swift.
    let single = contract::compile(
        "component App\n  state title = \"\"\n  action edit(v: string)\n    title = v\n  view\n    input value=title input=edit aria-label=\"Title\"\n",
    )
    .unwrap();
    assert!(!crate::selection::textarea(&single));
    assert!(crate::selection::native(&single, "Field"));
}

#[test]
fn a_page_continues_its_colour_only_in_an_app_that_paints_one() {
    let source = "routes nav:\n  home \"/\"\ncomponent App:\n  view:\n    main width=\"100%\" height=\"100%\" background-color=\"#168acd\" navigationBack=\"back\":\n      for e in stack(nav) key=e.id:\n        column navigationKey=`${e.id}` width=\"100%\":\n          text \"Home\"\n";
    let painted = source.replace("column ", "column background-color=\"#be296d\" ");
    for (source, development, wanted) in [
        (source, false, false),
        (&painted, false, true),
        (source, true, true),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut hooks = SwiftHooks::default();
        hooks.configure_window_hosts(&plan, true, false, false, development, development);
        assert_eq!(hooks.page_grounds, wanted, "{source}");
    }
}

#[test]
fn modal_sheet_layout_hook_is_emitted_only_for_sheet_products() {
    let push_only = contract::compile(
        "routes nav\n  home \"/\" Home\n    detail \"/detail\" Detail\n  notfound NotFound\ncomponent App\n  view\n    column\n      outlet\ncomponent Home\n  view\n    text \"Home\"\ncomponent Detail\n  view\n    text \"Detail\"\ncomponent NotFound\n  view\n    text \"404\"\n",
    )
    .unwrap();
    let mut push_hooks = SwiftHooks::default();
    push_hooks.configure_window_hosts(&push_only, true, false, false, false, false);
    assert!(!push_hooks.modal_sheets && !push_hooks.page_grounds);
    let mut push_out = String::new();
    push_hooks.emit(&mut push_out);
    assert!(!push_out.contains("func sceneContentDidLayoutHook("));
    assert!(!push_out.contains("func scheduleModalBoundsSyncHook("));

    let with_sheet = contract::compile(
        "routes nav\n  home \"/\" Home\n    edit \"/edit\" modal Edit\n  notfound NotFound\ncomponent App\n  view\n    column\n      outlet\ncomponent Home\n  view\n    text \"Home\"\ncomponent Edit\n  view\n    text \"Edit\"\ncomponent NotFound\n  view\n    text \"404\"\n",
    )
    .unwrap();
    let mut sheet_hooks = SwiftHooks::default();
    sheet_hooks.configure_window_hosts(&with_sheet, true, false, false, false, false);
    assert!(sheet_hooks.modal_sheets);
    let mut sheet_out = String::new();
    sheet_hooks.emit(&mut sheet_out);
    assert!(sheet_out
        .contains("func sceneContentDidLayoutHook(_ view: SessionView, _ content: UIView)"));
    assert!(sheet_out.contains("func scheduleModalBoundsSyncHook(_ view: SessionView)"));

    // A page can ask for the sheet where its route does not declare one.
    for (request, sheets) in [("modal", true), ("fullscreen", false)] {
        let plan = contract::compile(&format!("routes nav\n  home \"/\"\n    edit \"/edit\"\ncomponent App\n  view\n    main navigationKey=`${{top(nav).id}}` navigationBack=\"back\"\n      for e in stack(nav) key=e.id\n        column navigationKey=`${{e.id}}` navigationPresentation=(e.name == \"edit\" ? \"{request}\" : \"\")\n          text e.name\n"))
            .unwrap();
        let mut hooks = SwiftHooks::default();
        hooks.configure_window_hosts(&plan, true, false, false, false, false);
        assert_eq!(hooks.modal_sheets, sheets, "{request}");
    }
}

#[test]
fn nearby_photos_require_the_image_session_and_list_reports() {
    for (images, row_recycle, image_companion, expected) in [
        (true, true, false, false),
        (true, true, true, true),
        (true, false, true, false),
        (false, true, true, false),
    ] {
        let mut out = String::new();
        SwiftHooks {
            images,
            row_recycle,
            image_companion,
            ..Default::default()
        }
        .emit(&mut out);
        for name in [
            "startNearbyImagesHook(",
            "renewNearbyImagesHook(",
            "exact_images_ahead(",
        ] {
            assert_eq!(
                out.contains(name),
                expected,
                "{name} for {image_companion:?}"
            );
        }
    }
}

#[test]
fn scroll_image_rebalance_hook_emits_for_images_and_appearance_only() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("func notifyScrollRebalanceImages("));

    let mut images_only = String::new();
    SwiftHooks {
        images: true,
        appearance: true,
        ..SwiftHooks::default()
    }
    .emit(&mut images_only);
    assert!(images_only.contains(
        "@MainActor @inline(__always) func notifyScrollRebalanceImages(_ view: SessionView) { view.scheduleImagePriorityRebalance() }"
    ));
}

#[test]
fn content_owner_links_follow_keyboard_policy_and_local_reads() {
    let routed = contract::compile(
        r#"
routes nav
  home "/"
component App
  action goBack
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="goBack" interactive-widget="resizes-visual"
      text "Title"
"#,
    )
    .unwrap();
    let policy = super::owner_policy(&routed);
    assert!(policy.insets.routed && policy.enabled && policy.keep_height);
    let label = contract::compile(
        r#"
component App
  view
    text "var(--exact-safe-area-inset-top)"
"#,
    )
    .unwrap();
    assert!(!super::owner_policy(&label).enabled);
    assert!(!super::owner_policy(&label).insets.padding);
    for (attribute, enabled, keeps) in [
        ("", false, false),
        (
            "padding-bottom=\"max(12px, var(--exact-keyboard-inset-bottom, 0px))\"",
            true,
            false,
        ),
        (
            "padding-top=\"var(--exact-safe-area-corners-inset-top, 0px)\"",
            true,
            false,
        ),
        (
            "padding-left=\"max(16px, var(--exact-layout-margins-inset-left))\"",
            true,
            false,
        ),
        ("interactive-widget=\"resizes-content\"", true, false),
        ("interactive-widget=\"resizes-visual\"", true, true),
        ("interactive-widget=\"overlays-content\"", true, true),
        (
            "padding-top=\"var(--exact-safe-area-inset-top)\"",
            true,
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    main {attribute}\n      text \"Test\"\n"
        ))
        .unwrap();
        let mut out = String::new();
        SwiftHooks {
            owner: super::owner_policy(&plan),
            viewport: true,
            window_host: true,
            scroll: true,
            ..Default::default()
        }
        .emit(&mut out);
        assert_eq!(
            out.contains("func usesOwnerRegions("),
            attribute.contains("corners-") || attribute.contains("layout-margins-"),
            "{attribute}"
        );
        assert_eq!(
            out.contains("exact_session_scroll_clearance"),
            attribute.contains("var("),
            "{attribute}"
        );
        assert!(!out.contains("refreshUnpublishedPadding"), "{attribute}");
        for hook in [
            "scheduleOwnerReport",
            "refreshMountedOwners",
            "view.applyReportedInsets(within: owner)",
            "exact_session_scroll_terms",
        ] {
            assert_eq!(out.contains(hook), enabled, "{attribute} selects {hook}");
        }
        assert_eq!(out.contains("keepsViewportHeight"), keeps, "{attribute}");
    }
}

#[test]
fn window_padding_refreshes_for_viewport_samples_without_a_controller_report() {
    let source = include_str!("../../tests/navigation/window_padding.contract");
    // Naming the route's scroll adds local side insets beside the window padding.
    let named = super::owner_policy(&contract::compile(source).unwrap());
    assert!(named.enabled && named.insets.padding && !named.insets.dynamic_padding);
    let unnamed = source.replace(r#" navigationScroll="places""#, "");
    let policy = super::owner_policy(&contract::compile(&unnamed).unwrap());
    assert!(policy.insets.padding && !policy.enabled && !policy.insets.dynamic_padding);
    for (scroll, viewport) in [(true, true), (false, true), (true, false)] {
        let mut out = String::new();
        SwiftHooks {
            owner: policy,
            viewport,
            scroll,
            ..Default::default()
        }
        .emit(&mut out);
        assert_eq!(out.contains("func refreshScrollTerms("), scroll && viewport);
        assert!(!out.contains("refreshUnpublishedPadding"));
        assert!(!out.contains("exact_session_scroll_terms"));
        assert!(!out.contains("scheduleOwnerReport"));
    }
}

#[test]
fn only_dynamic_padding_selects_clearance_without_a_new_scene() {
    for (attribute, selected) in [
        (
            r#"padding-top=(paid ? "env(safe-area-inset-top)" : "50px")"#,
            true,
        ),
        (
            r#"padding-bottom=(paid ? "max(40px, var(--exact-keyboard-inset-bottom, 0px))" : "40px")"#,
            true,
        ),
        (
            r#"padding-right=(paid ? "max(10px, var(--exact-safe-area-inset-right, 0px))" : "10px")"#,
            true,
        ),
        (r#"padding-top="env(safe-area-inset-top)""#, false),
        (
            r#"padding-left=(paid ? "16px" : "17px") padding-top="env(safe-area-inset-top)""#,
            false,
        ),
        (
            r#"margin-left=(paid ? "env(safe-area-inset-left)" : "1px")"#,
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  state paid = false\n  action toggle\n    paid = !paid\n  view\n    scroll height=120 {attribute}\n      button press=toggle\n        text \"Test\"\n"
        )).unwrap();
        let mut out = String::new();
        SwiftHooks {
            owner: super::owner_policy(&plan),
            viewport: true,
            scroll: true,
            ..Default::default()
        }
        .emit(&mut out);
        assert_eq!(
            out.contains("refreshUnpublishedPadding"),
            selected,
            "{attribute}"
        );
    }
}

#[test]
fn keyboard_host_hooks_are_absent_by_default_and_emitted_only_by_use() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("KeyboardHost"));
    assert!(!plain.contains("func prepareKeyboardHost("));
    assert!(!plain.contains("func recordKeyboardLayout("));
    assert!(!plain.contains("func observedKeyboardOverlap("));

    for hooks in [
        SwiftHooks {
            field: true,
            ..SwiftHooks::default()
        },
        SwiftHooks {
            fold_env: true,
            ..SwiftHooks::default()
        },
        SwiftHooks {
            native_views: true,
            ..SwiftHooks::default()
        },
        SwiftHooks {
            canvas_keyboard: true,
            ..SwiftHooks::default()
        },
    ] {
        let mut wired = String::new();
        hooks.emit(&mut wired);
        assert!(wired.contains("func prepareKeyboardHost(_ screen: ScreenController)"));
        assert!(wired.contains(
            "func recordKeyboardLayout(_ screen: ScreenController, _ base: CGRect, _ minY: CGFloat?)"
        ));
        assert!(wired.contains("func observedKeyboardOverlap(_ host: UIView) -> CGRect?"));
    }
}

#[test]
fn a_page_without_keyup_gets_the_release_stubs_with_or_without_a_field() {
    for (field, field_keys, key_releases, stubs) in [
        (false, true, false, 1),
        (true, true, false, 1),
        (false, true, true, 0),
        (true, false, false, 0),
    ] {
        let hooks = SwiftHooks {
            field,
            field_keys,
            key_releases,
            ..SwiftHooks::default()
        };
        let mut swift = String::new();
        hooks.emit(&mut swift);
        for name in ["func releaseKey(", "func releaseKeysWhenInactive("] {
            assert_eq!(swift.matches(name).count(), stubs, "{name}");
        }
    }
}

#[test]
fn image_load_hooks_ignore_iframes_and_unbound_images() {
    // An iframe load handler must not pull in image callbacks.
    let plain_image = contract::compile(
        "component App\n  view\n    column\n      image \"symbol:star\" aria-label=\"Star\"\n",
    )
    .unwrap();
    assert!(!crate::build::plan_uses_image_load(&plain_image));

    let iframe_load = contract::compile(
        "component App\n  state ok = false\n  action loaded\n    ok = true\n  view\n    column\n      iframe src=\"/deck\" load=loaded\n      image \"symbol:star\" aria-label=\"Star\"\n",
    )
    .unwrap();
    assert!(!crate::build::plan_uses_image_load(&iframe_load));

    for app in ["hello", "caltrain"] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        assert!(
            !crate::build::plan_uses_image_load(&plan),
            "P9: apps/{app} must not select ImageLoad.swift"
        );
    }

    let image_with_load = contract::compile(
        "component App\n  state shown = false\n  action onLoaded\n    shown = true\n  view\n    column\n      image \"symbol:star\" load=onLoaded aria-label=\"Star\"\n      text (shown ? \"loaded\" : \"pending\")\n",
    )
    .unwrap();
    assert!(crate::build::plan_uses_image_load(&image_with_load));

    let mut plain_links = String::new();
    SwiftHooks {
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut plain_links);
    assert!(!plain_links.contains("ImageLoadHost"));
    assert!(!plain_links.contains("notifyImageLoadedHook"));
    assert!(!plain_links.contains("syncImageLoadSourceHook"));
    assert!(!plain_links.contains("resetImageLoadHook"));
    assert!(!plain_links.contains("resumeImageLoadHost"));
    assert!(!plain_links.contains("closeImageLoadHost"));

    let mut wired_links = String::new();
    SwiftHooks {
        images: true,
        image_events: crate::build::images::ImageEvents::select(&image_with_load, true, false),
        ..SwiftHooks::default()
    }
    .emit(&mut wired_links);
    assert!(wired_links.contains("func syncImageLoadSourceHook("));
    assert!(wired_links.contains("func notifyImageLoadedHook("));
    assert!(wired_links.contains("func resetImageLoadHook("));
    assert!(wired_links.contains("func resumeImageLoadHost("));
    assert!(wired_links.contains("func closeImageLoadHost("));
    assert!(wired_links.contains("ImageLoadHost.notify("));
}

#[test]
fn fit_sheet_keeps_owner_and_refreshes_its_measurement_only_on_selected_routes() {
    let mut hooks = SwiftHooks {
        window_host: true,
        modal_sheets: true,
        route_detents: vec![(2, vec!["large".into()])],
        ..Default::default()
    };
    hooks.owner.enabled = true;
    let mut output = String::new();
    hooks.emit(&mut output);
    assert!(!output.contains("refreshFitDetents"));
    hooks
        .route_detents
        .push((3, vec!["fit-content".into(), "large".into()]));
    output.clear();
    hooks.emit(&mut output);
    assert!(output.contains("refreshFitDetents") && output.contains("invalidateDetents()"));
    assert!(output.contains("[3] as [UInt32]") && output.contains("Bool { route != 0 }"));
    assert!(!output.contains("paintFitSheet"));
    hooks.appearance = true;
    output.clear();
    hooks.emit(&mut output);
    assert!(output.contains("paintFitSheet") && output.contains("applyFitSheetGround"));
    assert!(output.contains("root.presentation != ScenePresentation.inspector.rawValue || ("));
}

#[test]
fn images_select_native_extension_and_symbol_colors_independently() {
    for attr in [
        "",
        " decoding=\"sync\"",
        " -exact-symbol-rendering=\"multicolor\"",
        " -exact-symbol-variable-value-mode=\"draw\"",
        " -exact-symbol-color-rendering-mode=\"gradient\"",
        " -exact-symbol-scale=\"large\"",
        " -exact-safe-area-extend=\"top start end\"",
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    image \"symbol:star\"{attr}\n"
        ))
        .unwrap();
        let mut links = String::new();
        let mut hooks = SwiftHooks {
            images: true,
            ..Default::default()
        };
        hooks.select_image_readers(&plan, false);
        hooks.emit(&mut links);
        for boxes in [false, true] {
            let mut swift = links.clone();
            let config = crate::build::CoreArchivePlan {
                box_edges: boxes,
                ..Default::default()
            };
            hooks
                .link_images(&config, false, false, &mut String::new(), &mut swift)
                .unwrap();
            assert_eq!(
                swift.matches("func bindEdgeBands(").count(),
                usize::from(boxes || attr.contains("extend"))
            );
            assert_eq!(swift.contains("class BoxMirror"), boxes);
            assert_eq!(
                swift.contains("UIBackgroundExtensionView()"),
                attr.contains("extend")
            );
        }
        assert_eq!(
            links.contains("nativeSymbolInk"),
            attr.contains("symbol-rendering") || attr.contains("-mode")
        );
        assert_eq!(
            links.contains("SymbolConfig(variableValueMode:"),
            attr.contains("-mode")
        );
        assert_eq!(
            links.contains("func symbolScale("),
            attr.contains("symbol-scale")
        );
    }
}

#[test]
fn route_clearance_selects_keyboard_reports_even_without_an_explicit_widget() {
    let plan = contract::compile(
        r#"
routes nav
  home "/"
component App
  action goBack
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="goBack"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` -exact-safe-area-ignore="keyboard"
          text "Title"
"#,
    )
    .unwrap();
    let mut out = String::new();
    SwiftHooks {
        owner: super::owner_policy(&plan),
        viewport: true,
        window_host: true,
        ..Default::default()
    }
    .emit(&mut out);
    for hook in [
        "usesOwnerViewport",
        "usesOwnerKeyboard",
        "keepsViewportHeight",
        "refreshOwnerKeyboards",
    ] {
        assert!(out.contains(hook), "{hook}");
    }
}

#[test]
fn scroll_indicator_settings_select_the_native_writer() {
    for attr in [
        "",
        r#" scrollbar-width="none""#,
        r#" scrollbar-width="thin""#,
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    scroll height=140{attr}\n      text \"Title\"\n"
        ))
        .unwrap();
        assert!(crate::selection::style_refusals(&plan).is_empty());
        let mut out = String::new();
        SwiftHooks {
            scroll: true,
            owner: super::owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut out);
        assert_eq!(
            out.contains("scroll.showsVerticalScrollIndicator"),
            !attr.is_empty()
        );
    }
}

#[test]
fn scroll_status_links_only_for_snapping_statuses() {
    let source = include_str!("../../tests/accessibility/scroll-status.contract");
    for (app, expected) in [
        (source.to_owned(), true),
        (source.replace("off", "polite"), false),
        (source.replace(" scroll-snap-align=\"start\"", ""), false),
        (source.replace(" role=\"status\"", ""), false),
        (source.replace(" aria-live=\"off\"", ""), false),
    ] {
        let plan = contract::compile(&app).unwrap();
        let mut out = String::new();
        SwiftHooks {
            snap: crate::selection::snap(&plan),
            accessibility: crate::selection::accessibility(&plan),
            owner: super::owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut out);
        assert_eq!(out.contains("UIScrollViewAccessibilityDelegate"), expected);
    }
}

#[test]
fn a_strip_without_a_listener_keeps_the_published_axis() {
    let plan = contract::compile(
        r#"component App
  view
    list virtualized=true display="flex" height=96 estimated-item-width=96
      for i in range(2000) key=i
        view width=96 height=96
"#,
    )
    .unwrap();
    let mut out = String::new();
    SwiftHooks {
        row_recycle: crate::selection::reports(&plan),
        owner: super::owner_policy(&plan),
        ..Default::default()
    }
    .emit(&mut out);
    assert!(out.contains("typealias PlatformScroll = CompletionScroll"));
    assert!(out.contains("func listAcross("));
}

#[test]
fn plain_scroll_selects_reports_only_with_a_listener() {
    for (attr, base) in [
        ("", "UIScrollView"),
        (" scroll=moved", "ReportingScroll"),
        (" scrollend=settled", "CompletionScroll"),
    ] {
        let plan = contract::compile(&format!(
            r#"component App
  state seen = 0
  action moved(x: number, y: number)
    seen = y
  action settled
    seen = 0
  view
    scroll height=100{attr}
      text "Body"
"#
        ))
        .unwrap();
        assert_eq!(crate::selection::reports(&plan), !attr.is_empty(), "{attr}");
        let mut out = String::new();
        SwiftHooks {
            row_recycle: crate::selection::reports(&plan),
            owner: super::owner_policy(&plan),
            ..Default::default()
        }
        .emit(&mut out);
        let expected = format!("typealias PlatformScroll = {base}");
        assert!(out.contains(&expected), "{attr}");
    }
}

/// LLP 1263.004 D14: a swipe that no `toggle` hears links nothing for it.
#[test]
fn only_a_heard_swipe_links_the_report_of_its_rest() {
    let grouped = "list listStyle=\"inset-grouped\":\n      section:\n        row delete=go";
    for (row, base) in [
        ("scroll height=100:\n      row delete=go", "SwipeScroll"),
        (grouped, "DeleteScroll"),
    ] {
        for toggle in ["", " toggle=changed"] {
            let source = format!(
                "component App:\n  state shown = false\n  action go:\n    shown = false\n  action changed(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    {row}{toggle}:\n          text \"Eggs\"\n"
            );
            let plan = contract::compile(&source).unwrap();
            crate::admit::admit_ios_plan(&plan, &crate::root(), false).unwrap();
            let heard = !toggle.is_empty();
            let mut hooks = SwiftHooks {
                appearance: true,
                snap: crate::selection::snap(&plan),
                row_recycle: crate::selection::reports(&plan),
                owner: super::owner_policy(&plan),
                ..Default::default()
            };
            let mut sources = vec![];
            hooks.select_list_paint(&plan, false, &mut sources);
            assert_eq!(
                sources.iter().any(|s| s.ends_with("SwipeRest.swift")),
                heard && row != grouped
            );
            let mut out = String::new();
            hooks.emit(&mut out);
            assert!(
                out.contains(&format!("typealias SceneScrollBase = {base}")),
                "{row}"
            );
            // An animated close sends its end only from this class.
            let completes = out.contains(&format!("typealias {base}Base = CompletionScroll"));
            assert_eq!(completes, heard, "{row}");
        }
    }
}

#[path = "pan_tests.rs"]
mod pan;

#[test]
fn container_automation_hooks_prune_all_uiview_containers_and_support_scroll_only_seed() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("containerAutomationList"));
    assert!(!plain.contains("viewlessAutomationList"));
    assert!(!plain.contains("rootAutomationList"));
    assert!(!plain.contains("automationList"));

    let mut prod = String::new();
    SwiftHooks {
        test_identifiers: true,
        scene_content: true,
        scroll: true,
        ..Default::default()
    }
    .emit(&mut prod);
    assert!(prod.contains("extension UIView {\n  func rootAutomationList("));
    assert!(prod.contains(
        "@MainActor\n@inline(__always)\nfunc containerAutomationList(_ view: UIView, _ elements: [Any]) -> [Any]"
    ));
    assert!(prod.contains("func viewlessAutomationList("));
    assert!(prod.contains("view is SceneContent"));
    assert!(
        !prod.contains("func automationList("),
        "production builds must not emit unused AutomationScroll.swift"
    );

    let mut seed_scroll = String::new();
    SwiftHooks {
        test_identifiers: true,
        scene_content: true,
        scroll: true,
        scroll_only_automation_seed: true,
        ..Default::default()
    }
    .emit(&mut seed_scroll);
    assert!(seed_scroll.contains("extension UIView {\n  func rootAutomationList("));
    assert!(seed_scroll.contains("view is SceneContent"));
    assert!(seed_scroll.contains(
        "@available(iOS 17.0, *) @MainActor @inline(__always) func containerAutomationList(_ view: UIView, _ elements: [Any]) -> [Any] { isSceneContentPublisher(view) ? view.automationList(elements) : elements }"
    ));
    assert!(!seed_scroll.contains("viewlessAutomationList"));
    assert!(seed_scroll.contains("func automationList(_ elements: [Any]) -> [Any] {\n"));

    let mut seed_no_scroll = String::new();
    SwiftHooks {
        test_identifiers: true,
        scroll: false,
        scroll_only_automation_seed: true,
        ..Default::default()
    }
    .emit(&mut seed_no_scroll);
    assert!(
        seed_no_scroll.contains("func isSceneContentPublisher(_ view: UIView) -> Bool { false }")
    );
    assert!(seed_no_scroll.contains(
        "@available(iOS 17.0, *) @MainActor @inline(__always) func containerAutomationList(_ view: UIView, _ elements: [Any]) -> [Any] { isSceneContentPublisher(view) ? view.automationList(elements) : elements }"
    ));
    assert!(!seed_no_scroll.contains("viewlessAutomationList"));
    assert!(seed_no_scroll.contains(
        "@inline(__always) func automationList(_ elements: [Any]) -> [Any] { elements }"
    ));
}

#[path = "scroll_hooks_tests.rs"]
mod scroll;

#[test]
fn motion_hooks_are_emitted_only_when_selected() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("syncMotionApplyHook"));
    assert!(!plain.contains("restoreExitOrderHook"));
    assert!(!plain.contains("MotionHost"));
    assert!(!plain.contains("CATransform3DIsIdentity"));

    let mut wired = String::new();
    SwiftHooks {
        motion: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(wired.contains("func syncMotionApplyHook("));
    assert!(wired.contains("func restoreExitOrderHook("));
    assert!(wired.contains("func reapplyMotionTransformsHook("));
    assert!(wired.contains("func prepareExitMotionHook("));
    assert!(wired.contains("func retireMotionHook("));
    assert!(wired.contains("func resetRecycledMotion("));
    assert!(wired.contains("func resetPooledLayerMotion("));
    assert!(wired.contains("func refreshMotionAppearanceHook("));
    assert!(wired.contains("func closeMotionHost("));
    assert!(wired.contains("CATransform3DIsIdentity(v.layer.transform)"));
}

#[test]
fn the_launch_hooks_open_a_session_only_through_the_part_the_reference_app_omits() {
    let hooks = super::launch_hooks(false, false, false, false, false);
    assert!(hooks.contains("exact_session_open(session"));
    let reference = hooks.replace(super::OPEN_APP_SESSION, "");
    assert!(reference.contains("func prepareAppTransport"));
    assert!(!reference.contains("exact_session_"), "{reference}");
}

#[test]
fn viewport_scroll_selects_the_gesture_base_and_editor_reveal() {
    for (scroll, viewport, touch) in [
        (false, true, false),
        (true, false, true),
        (true, true, true),
        (true, true, false),
    ] {
        for field in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                scroll,
                viewport,
                field,
                button: true,
                scroll_touch: touch,
                ..Default::default()
            }
            .emit(&mut links);
            for alias in ["SceneControlBase = UIControl", "SceneButtonBase = UIButton"] {
                assert_eq!(links.contains(alias), !touch, "{alias}");
            }
            let base = if touch {
                "SceneTapScroll"
            } else {
                "UIScrollView"
            };
            let active = scroll && viewport;
            assert_eq!(links.contains("typealias ViewportScrollBase"), active);
            let reveal = links.contains("KeyboardHost.prepareCaretReveal");
            assert_eq!(reveal, active && field);
            if active {
                assert!(links.contains(&format!("typealias ViewportScrollBase = {base}")));
            }
            let expected = if active { "ViewportScroll" } else { base };
            assert!(links.contains(&format!("typealias PlatformScroll = {expected}")));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_batch_between_display_frames_keeps_the_next_rows_coming() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Later.swift");
    let fixture = include_str!("../../tests/navigation/Later.swift");
    std::fs::write(&source, format!("{fixture}\n{}", super::LATER_ROWS_HOOK)).unwrap();
    let bin = dir.path().join("later");
    assert!(std::process::Command::new("xcrun")
        .args(["swiftc", "-parse-as-library"])
        .arg(source)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap()
        .success());
    assert!(std::process::Command::new(bin).status().unwrap().success());
}

#[test]
fn linked_live_hosts_select_the_reloader_and_keep_the_bundled_launch_path() {
    use crate::build::swift_link;
    for (linked_live, phone_live) in [(false, false), (true, false), (true, true)] {
        let hooks = SwiftHooks {
            linked_live,
            phone_live,
            ibex_carrier: true,
            window_host: true,
            in_app_abi: true,
            ..SwiftHooks::default()
        };
        use crate::build::{core_product::Selected, BuildAction};
        let mut host = Selected::of(&BuildAction::LinkInteractive(std::path::Path::new("out")));
        let mut files = Vec::new();
        let mut header = String::new();
        hooks.link_saves(&mut host, true, &mut files, &mut header);
        let has = |name: &str| files.iter().any(|file| file.ends_with(name));
        assert_eq!(has("LiveReload.swift"), linked_live);
        assert_eq!(header.contains("exact_live_scroll_pairs"), linked_live);
        assert_eq!(has("SimulatorSaves.swift"), !linked_live);
        assert_eq!(has("LiveServer.swift"), linked_live && !phone_live);
        assert_eq!(has("PhoneRevisions.swift"), phone_live);
        let flags = host.config.product_rustflags();
        assert_eq!(flags.contains(&"exact_phone_revisions"), phone_live);
        assert_eq!(header.contains("exact_phone_open_status"), phone_live);
        assert_eq!(has("SimulatorLaunch.swift"), !phone_live);
        assert_eq!(header.contains("exact_phone_save"), !linked_live);
        assert_eq!(flags.contains(&"exact_phone_saves"), !linked_live);
        let flags = swift_link::host_defines(&hooks, &Default::default());
        assert_eq!(
            flags
                .into_iter()
                .any(|(on, name)| on && name == "LINKED_LIVE"),
            linked_live
        );
        let swift = host_hooks(hooks);
        assert_eq!(
            swift.contains("LiveDevReloader.attached(to: self)?.currentRevision"),
            linked_live
        );
        assert!(swift.contains("#if LINKED_LIVE"));
        let bypass = swift
            .find("if followsLiveRevisions() { return nil }")
            .unwrap();
        assert!(swift[bypass..].contains("#endif\n  if let existing = slot"));
    }
}
