use super::super::SwiftHooks;

#[test]
fn list_buttons_that_read_press_detail_keep_their_touch() {
    let plan = contract::compile(
        r#"component App:
  state clicks = -1
  action pick(e: MouseEvent):
    clicks = e.detail
  view:
    column:
      text `Counts ${clicks}` testId="counts"
      list virtualized=true height=144 estimated-item-height=48:
        for i in range(20) key=i:
          row height=48:
            button "Talk" press=pick width="100%" height=48 testId=`talk-${i}`
"#,
    )
    .unwrap();
    let mut hooks = SwiftHooks {
        row_recycle: crate::selection::reports(&plan),
        press_detail: plan.takes_mouse_record(),
        ..Default::default()
    };
    assert!(hooks.row_recycle && hooks.press_detail);
    let mut sources = Vec::new();
    hooks.attach_optional_bridges(
        std::path::Path::new("."),
        false,
        &plan,
        false,
        &mut String::new(),
        &mut sources,
    );
    assert!(!hooks.row_raster);
    assert!(!sources
        .iter()
        .any(|path| path.ends_with("RowRasterHost.swift")));
}

#[test]
fn row_raster_hooks_are_absent_unless_opted_in() {
    let mut default_list = String::new();
    SwiftHooks {
        row_recycle: true,
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut default_list);
    assert!(
        !default_list.contains("RowRasterHost"),
        "default list apps stay off row raster until opted in (P9)"
    );
    assert!(!default_list.contains("func reportNaturalImageSize("));
    assert!(!default_list.contains("func reportImageFailure("));

    let mut opted_in = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        images: true,
        ..SwiftHooks::default()
    }
    .emit(&mut opted_in);
    assert!(!opted_in.contains("func rowRasterNeedsImageView("));
    assert!(!opted_in.contains("style?.extend"));
    assert!(opted_in.contains("RowRasterHost.prepareApply("));
    assert!(opted_in.contains("RowRasterHost.detach(from: view)"));
    assert!(opted_in.contains("coordinateImageDecodedBudget"));
    assert!(opted_in.contains("trimImageDecodedCache"));
    assert!(opted_in.contains("func reportNaturalImageSize("));
    assert!(opted_in.contains("func reportImageFailure("));

    let mut typo = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        typography: true,
        ..SwiftHooks::default()
    }
    .emit(&mut typo);
    assert!(typo.contains("row.family <= 2 || row.family == 5 || row.family == 6"));
    assert!(typo.contains("let mono = row.family == 5 || row.family == 6"));
    assert!(typo.contains("row.whitespace <= 4"));
    assert!(typo.contains("row.hyphens != SceneKernelHyphens.auto.rawValue"));
    assert!(typo.contains("whiteSpace: UInt8(row.whitespace)"));
    assert!(!typo.contains("cutsMiddle") && !typo.contains("line_height >= 0"));
    assert!(!typo.contains("row.family <= 4"));
    assert!(!typo.contains("monospace: row.family == 4"));
    assert!(!typo.contains("rowRasterHeadingSpec"));
    assert!(!typo.contains("func reportNaturalImageSize("));
    assert!(!typo.contains("func reportImageFailure("));

    let mut leading = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        typography: true,
        font_leading: true,
        ..SwiftHooks::default()
    }
    .emit(&mut leading);
    assert!(leading.contains("row.line_height >= 0"));

    let mut full = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        heading: true,
        text_styles: true,
        typography: true,
        middle_ellipsis: true,
        line_room: true,
        images: true,
        image_edges: true,
        ..SwiftHooks::default()
    }
    .emit(&mut full);
    assert!(
        full.contains("&& !cutsMiddle(row.overflow) && row.line_height >= 0 else { return nil }")
    );
    assert!(full.contains("func rowRasterHeadingTableMask(_: Snapshot.Type) -> UInt64"));
    assert!(full.contains("return (h.size, h.weight)"));
    assert!(full.contains("guard (style?.extend ?? 0) == 0 else { return nil }"));
    assert!(full.contains("guard fit <= 3 else { return nil }"));
    assert!(full.contains("cachedRemoteLoaded(url: url, pixels: pixels, fit: fit, scale: scale)"));
    assert!(full.contains(
        "loadRemoteForRaster(url, pixels: asset.pixels, fit: asset.fit, scale: asset.scale, priority: priority"
    ));
    assert!(full.contains("rowRasterReportNaturalSize("));
    assert!(full.contains("rowRasterUpdateAssetPriority("));
    assert!(full.contains("Exact refused image:"));

    let mut heading_no_styles = String::new();
    SwiftHooks {
        row_recycle: true,
        row_raster: true,
        heading: true,
        text_styles: false,
        ..SwiftHooks::default()
    }
    .emit(&mut heading_no_styles);
    assert!(heading_no_styles.contains("return (h.size, h.weight >= 600 ? 700 : 400)"));
}

#[test]
fn row_cull_only_links_for_opted_in_scroll_views() {
    for (scroll, config, expected) in [
        (true, "{}", false),
        (true, r#"{"apple":{"cullRows":false}}"#, false),
        (false, r#"{"apple":{"cullRows":true}}"#, false),
        (true, r#"{"apple":{"cullRows":true}}"#, true),
    ] {
        let manifest = serde_json::from_str(config).unwrap();
        let mut hooks = SwiftHooks::default();
        let mut sources = Vec::new();
        hooks.select_row_cull(&manifest, scroll, &mut sources);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            sources
                .iter()
                .any(|p| p.ends_with("row-cull/RowCull.swift")),
            expected
        );
        for name in [
            "cullAfterApply",
            "cullRows",
            "releaseRowCull",
            "pauseRowCull",
            "hiddenForHit",
        ] {
            assert_eq!(links.contains(name), expected, "{name} in {config}");
        }
    }
}

#[test]
fn row_cull_uses_the_resolved_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join(".shells");
    std::fs::create_dir(&shell).unwrap();
    std::fs::write(shell.join("app-source.sha256"), "none\n").unwrap();
    std::fs::write(
        shell.join("app.json"),
        include_str!("../../tests/row_cull/app.json"),
    )
    .unwrap();
    let manifest = contract::Manifest::read(dir.path()).unwrap();
    assert_eq!(manifest.json["apple"]["cullRows"], true);
    let mut hooks = SwiftHooks::default();
    hooks.select_row_cull(&manifest.json, true, &mut Vec::new());
    assert!(hooks.cull_rows, "ignored the active shell manifest");
}

#[test]
fn row_cull_requires_a_boolean() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        include_str!("../../tests/row_cull/app.json").replace("true", "\"true\""),
    )
    .unwrap();
    let error = contract::Manifest::read(dir.path()).err().unwrap();
    assert!(
        error.contains("/apple/cullRows") && error.contains("boolean"),
        "{error}"
    );
}

#[test]
fn launch_hooks_use_transport_app_delegate_and_delivery_hooks_transfer_single_open_1240_002() {
    let release_transport = super::super::launch_hooks(false, false, true, false, false);
    assert!(release_transport.contains("typealias LaunchAppDelegate = TransportAppDelegate"));
    assert!(!release_transport.contains("class LaunchAppDelegate"));

    let release_plain = super::super::launch_hooks(false, false, false, false, false);
    assert!(release_plain.contains("typealias LaunchAppDelegate = UIResponder"));
    assert!(!release_plain.contains("TransportAppDelegate"));
    assert!(release_plain.contains("func observeLaunchForeground(_ screen: ScreenController) {}"));
    // Leave the foreground hook to `LaunchObservation.swift` when launch marks are on
    let marked = super::super::launch_hooks(true, false, true, false, true);
    assert!(!marked.contains("observeLaunchForeground"));

    let mut deliv = String::new();
    SwiftHooks {
        delivery: super::super::DeliveryHooks::View,
        ..SwiftHooks::default()
    }
    .emit(&mut deliv);
    assert!(deliv.contains("func prepareScreenDeliveryPlan(_ screen: ScreenController) -> Data?"));
    assert!(deliv.contains("DeliveryHost.transfer(from: screen, to: view)"));
}

#[test]
fn worker_engine_disqualifies_incompatible_companion_features() {
    let worker = |hooks: &SwiftHooks| {
        hooks.worker_engine_enabled(std::path::Path::new("."), true, false, false)
    };
    let list = || SwiftHooks {
        text_styles: true,
        row_recycle: true,
        ..Default::default()
    };
    assert!(worker(&list()));
    assert!(worker(&SwiftHooks {
        row_recycle: false,
        uses_transform: true,
        clock: true,
        ..list()
    }));
    let hinted = SwiftHooks {
        native_hints: true,
        ..list()
    };
    assert!(!worker(&hinted));
    let face = contract::compile(
        r#"component App:
  state inside = false
  action seen(e: IntersectionObserverEntry):
    inside = e.isIntersecting
  view:
    scroll height=200:
      column intersect=seen
      button "More" padding=6
"#,
    )
    .unwrap();
    assert!(!crate::selection::native_hints(&face));
    assert!(!crate::build::button_metrics::sized(&face));
    let observes = exact_apple_stamp::classify::unlinked_geometry(&face).is_some();
    let mut observed = list();
    assert!(observed.select_native_hints(false, observes));
    assert!(worker(&observed));
    assert!(observed.select_native_hints(exact_core_link::plan_uses_button_face(&face), observes));
    assert!(!worker(&observed));
    assert!(hinted.worker_engine_enabled(std::path::Path::new("."), true, true, false));
    assert!(!worker(&SwiftHooks {
        window_host: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        row_recycle: false,
        uses_transform: true,
        ..list()
    }));
    // These companions cast a handle to Session instead of WorkerSession.
    assert!(!worker(&SwiftHooks {
        field: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        ibex_carrier: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        rust_queries: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        tier2_text: true,
        ..list()
    }));
    assert!(!worker(&SwiftHooks {
        worlds: true,
        ..list()
    }));
}

#[test]
fn pinned_rows_keep_native_views() {
    for pins in ["", " keep-mounted=[50]"] {
        let source = format!(
            r#"component App:
  view:
    list virtualized=true height=96{pins}:
      for i in range(100) key=i:
        text `Row ${{i}}`
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut hooks = SwiftHooks {
            row_recycle: crate::selection::reports(&plan),
            ..Default::default()
        };
        hooks.attach_optional_bridges(
            std::path::Path::new("."),
            false,
            &plan,
            false,
            &mut String::new(),
            &mut Vec::new(),
        );
        assert_eq!(hooks.row_raster, pins.is_empty());
    }
}

#[test]
fn a_stream_frame_pump_belongs_to_its_session() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.cpp"),
        r#"struct Rooms {
    exact::Task<std::string> title() { co_return "Room"; }
    exact::Task<void> caption(exact::Stream<std::string> out) { co_await out.send("Room"); }
};
EXACT_EXPORT(Rooms, title, caption);
"#,
    )
    .unwrap();
    for (account_view, local_collection, method, pump) in [
        (false, false, "caption", "exact_mac_calls_pump_frame"),
        (false, true, "caption", "exact_origin_app_calls_pump_frame"),
        (false, true, "title", ""),
        (
            true,
            false,
            "caption",
            "exact_account_view_calls_pump_frame",
        ),
        (true, false, "title", ""),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  resource v = {method}() as shape string\n  view:\n    text v\n"
        ))
        .unwrap();
        let mut hooks = SwiftHooks {
            account_view,
            local_collection,
            app_code: true,
            ..Default::default()
        };
        hooks.app_services = exact_library_build::services_for_plan(
            app.path(),
            &serde_json::Value::Null,
            &plan,
            "aarch64-apple-darwin",
        )
        .unwrap();
        let mut sources = Vec::new();
        let mut header = String::new();
        hooks.attach_optional_bridges(
            std::path::Path::new("."),
            true,
            &plan,
            false,
            &mut header,
            &mut sources,
        );
        let pacer = sources
            .iter()
            .any(|path| path.ends_with("StreamFramePacer.swift"));
        assert_eq!(pacer, !pump.is_empty());
        assert_eq!(header.contains("calls_pump_frame("), !pump.is_empty());
        if !pump.is_empty() {
            assert!(header.contains(&format!("bool {pump}(")));
        }
    }
}
