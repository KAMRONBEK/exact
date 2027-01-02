use super::{SwiftFiles, SwiftHooks, SwiftSource};
use std::path::{Path, PathBuf};

/// C header declarations for the opt-in `ibex3` app carrier (`exact-apple-session --features ibex-carrier`).
pub(in crate::build) const IBEX_CARRIER_C_HEADER: &str = "\
void *exact_ibex_carrier_create(const uint8_t *, size_t, const uint8_t *, size_t);\n\
bool exact_ibex_carrier_call(void *, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t **, size_t *);\n\
const uint8_t *exact_ibex_carrier_error(void *, size_t *);\n\
void exact_ibex_carrier_free(void *);\n";
pub(in crate::build) const APP_WORKER_HEADER: &str = "void *exact_mac_calls_start(const uint8_t *, size_t, const uint8_t *, size_t, const char *, void *, void (*)(void *, bool), void (*)(void *));\n\
void *exact_mac_calls_start_in_app(void *, const uint8_t *, size_t, const uint8_t *, size_t, const char *, void *, void (*)(void *, bool), void (*)(void *));\n\
bool exact_mac_calls_pump(void *, void *);\n\
void exact_mac_calls_close(void *);\n";
const ORIGIN_WORKER_HEADER: &str = "void *exact_origin_calls_start(void *, const uint8_t *, size_t, const uint8_t *, size_t, const char *, void *, void (*)(void *, bool), void (*)(void *));\n\
bool exact_origin_app_calls_pump(void *, void *);\n\
void exact_mac_calls_close(void *);\n";

/// Off-main `CoreEngine` worker C header declarations (`LLP 1250.001`, `P2`, `P9`).
pub const WORKER_ENGINE_C_HEADER: &str = "\
typedef void *(*ExactWorkerCtxCreate)(void);\n\
typedef void (*ExactWorkerCtxDrop)(void *);\n\
typedef void (*ExactWorkerStyledMeasure)(void *, const ExactSceneMeasureRun *, size_t, const ExactSceneMeasureParagraph *, const uint8_t *, size_t, float, ExactSceneMetrics *);\n\
void *exact_worker_create_styled_ctx_inputs(const uint8_t *, size_t, uint64_t, float, float, float, ExactWorkerCtxCreate, ExactWorkerCtxDrop, ExactWorkerStyledMeasure, void *);\n\
void exact_worker_set_wake(void *, void *, void (*)(void *), void (*)(void *));\n\
void exact_worker_set_ahead(void *, void *, void *, void (*)(void *, const void *), void (*)(void *));\n";

/// Off-main `CoreEngine` worker Swift lifecycle hooks (`LLP 1250.001`, `P9`).
pub(super) const WORKER_ENGINE_HOOKS: &str = "\
func attachWorkerHost(_ view: SessionView, _ session: UnsafeMutableRawPointer) { WorkerSessionHost.attach(to: view, session: session) }
func closeWorkerHost(_ view: SessionView) { WorkerSessionHost.detach(from: view) }
";

// An explicit environment setting takes precedence over the app manifest.
// Only release device builds opt in by default.
fn enabled(app_dir: &Path, variable: &str, pointer: &str, default: bool) -> bool {
    if let Some(value) = std::env::var_os(variable) {
        return value == "1";
    }
    std::fs::read_to_string(app_dir.join("app.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.pointer(pointer)?.as_bool())
        .unwrap_or(default)
}

impl SwiftHooks {
    // Intersection posts need the native catalogue but no synchronous session queries.
    pub(crate) fn select_native_hints(&mut self, other: bool, geometry: bool) -> bool {
        self.geometry_only = geometry && !other;
        self.native_hints = other || geometry;
        self.native_hints
    }

    /// Returns whether a list, measured button or animated app should run the off-main `CoreEngine` worker (`LLP 1250.001`).
    ///
    /// Automatically enabled on release Core products with lists or button measurements,
    /// keeping `apps/hello` at 0 B delta (P9), unless explicitly disabled via
    /// `EXACT_APPLE_WORKER=0` or `/apple/workerEngine: false` in `app.json`, or when an
    /// unsupported companion would cast the worker handle to `*mut Session<CoreEngine>` (`P13`).
    pub(crate) fn worker_engine_enabled(
        &self,
        app_dir: &Path,
        core: bool,
        button_metrics: bool,
        simulator: bool,
    ) -> bool {
        let animated = self.uses_transform && self.clock;
        let unsupported_hints =
            self.native_hints && !self.geometry_only && !self.uses_transform && !button_metrics;
        core && self.text_styles
            && (self.row_recycle || button_metrics || animated)
            && !self.window_host
            && !self.state_only_scene
            && !unsupported_hints
            && !self.field
            && !self.owner.view_geometry
            && !self.owner.scroll_geometry
            && !self.ibex_carrier
            && !self.app_code
            && !self.rust_queries
            && !self.tier2_text
            && !self.worlds
            && enabled(
                app_dir,
                "EXACT_APPLE_WORKER",
                "/apple/workerEngine",
                !self.development && !simulator,
            )
    }
}

/// Off-main list-row raster hooks for an opted-in list app (`LLP 1238.000` D4, P9).
/// They outrank `SessionView`'s private generic fallbacks without adding stored properties.
pub(super) const ROW_RASTER_HOOKS: &str = "\
func prepareRowRasterApply(_ view: SessionView, _ snapshot: Snapshot, _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32], _ replaced: inout [UInt32], _ reordered: inout [UInt32], _ moved: inout [UInt32], _ removed: [UInt32]) { RowRasterHost.prepareApply(view, snapshot: snapshot, touched: &touched, gates: &gates, geometry: &geometry, replaced: &replaced, reordered: &reordered, moved: &moved, removed: removed) }
func finishRowRasterApply(_ view: SessionView, _ snapshot: Snapshot) { RowRasterHost.finishApply(view, snapshot: snapshot) }
@MainActor func rowAccessElement(_ view: SessionView, _ node: ExactSceneNode, _ parent: UIView) -> UIAccessibilityElement { RowRasterHost.ensure(on: view).accessElement(node, parent) }
func setRowRasterScrollerActive(_ view: SessionView, _ scrollId: UInt32, _ active: Bool) { RowRasterHost.setScrollerActive(view, scrollId: scrollId, active: active) }
func checkRowRasterPendingScroll(_ view: SessionView, _ scroll: UIScrollView) { RowRasterHost.materializeApproachingRows(view, scroll: scroll) }
func refreshRowRasterTraits(_ view: SessionView) { RowRasterHost.refreshTraits(view) }
func closeRowRasterHost(_ view: SessionView) { RowRasterHost.detach(from: view) }
";

pub(super) fn emit_row_raster_hooks(out: &mut String, hooks: &SwiftHooks) {
    out.push_str(ROW_RASTER_HOOKS);
    if hooks.heading {
        let weight_expr =
            super::swift(hooks.text_styles, "h.weight", "h.weight >= 600 ? 700 : 400");
        out.push_str(
            "func rowRasterHeadingTableMask(_: Snapshot.Type) -> UInt64 { 1 << SceneTable.heading.rawValue }\n\
             func rowRasterHeadingSpec(_ snapshot: Snapshot, _ id: UInt32) -> (size: Float, weight: UInt32)? {\n\
             \x20 guard let h: ExactSceneHeading = snapshot.row(id, .heading) else { return nil }\n\
             \x20 return (h.size, ",
        );
        out.push_str(weight_expr);
        out.push_str(")\n}\n");
    }
    if hooks.typography {
        out.push_str(
            "func rowRasterTextStyle(_ snapshot: Snapshot, _ id: UInt32) -> RowRasterTextStyle? {\n\
             \x20 guard let row: ExactSceneTextStyle = snapshot.row(id, .textstyle) else { return RowRasterTextStyle() }\n\
             \x20 guard row.hyphens != SceneKernelHyphens.auto.rawValue && (row.family <= 2 || row.family == 5 || row.family == 6) && row.spacing == 0 && row.decoration == 0 && row.direction <= 2 && row.whitespace <= 4",
        );
        // The painter cuts lines at their end only.
        out.when(hooks.middle_ellipsis, " && !cutsMiddle(row.overflow)");
        // It draws no small capitals and tightens no line.
        out.when(hooks.face_options || hooks.numerals, " && row.numeric <= 1");
        // The painter only understands ordinary line heights.
        out.when(
            hooks.line_room || hooks.font_leading,
            " && row.line_height >= 0",
        );
        out.push_str(
            " else { return nil }\n\
             \x20 let align: UInt8 = row.alignment == 1 ? 4 : (row.alignment == 2 ? 1 : (row.alignment == 3 ? 2 : (row.alignment == 4 ? 3 : 0)))\n\
             \x20 let lines = row.whitespace == 2 ? 1 : row.clamp\n\
             \x20 let ellipsis = lines > 0 && row.overflow == 1\n\
             \x20 let lh = row.line_height_set != 0 ? CGFloat(row.line_height) : nil\n\
             \x20 let rtl = row.direction == 2 || ((snapshot.node(id)?.flags ?? 0) & SceneFlag.layoutRtl != 0)\n\
             \x20 let mono = row.family == 5 || row.family == 6\n\
             \x20 return RowRasterTextStyle(weight: row.weight, italic: row.slant == 1, alignment: align, clamp: lines, ellipsis: ellipsis, tabularNums: row.numeric == 1, lineHeight: lh, rtl: rtl, monospace: mono, whiteSpace: UInt8(row.whitespace))\n\
             }\n",
        );
    } else if hooks.text_styles {
        out.push_str(
            "func rowRasterTextStyle(_ snapshot: Snapshot, _ id: UInt32) -> RowRasterTextStyle? {\n\
             \x20 guard let row: ExactSceneTextStyle = snapshot.row(id, .textstyle) else { return RowRasterTextStyle() }\n\
             \x20 guard row.alignment <= 5 else { return nil }\n\
             \x20 let align: UInt8 = row.alignment == 1 ? 4 : (row.alignment == 2 ? 1 : (row.alignment == 3 ? 2 : (row.alignment == 4 ? 3 : 0)))\n\
             \x20 let rtl = ((snapshot.node(id)?.flags ?? 0) & SceneFlag.layoutRtl) != 0\n\
             \x20 return RowRasterTextStyle(weight: row.weight, alignment: align, rtl: rtl)\n\
             }\n",
        );
    }
    if hooks.image_cache_only || hooks.image_fade {
        out.push_str("func rowRasterNeedsImageView(_ view: SessionView, _ scene: Snapshot, _ id: UInt32) -> Bool {\n");
        out.when(hooks.image_fade, "  let (name, fade) = imageStandIn(scene, id)\n  if !name.isEmpty || fade > 0 { return true }\n");
        out.push_str(
            r#"  let source: ExactSceneImageSource? = scene.row(id, .imagesource)
  return cacheOnlyImage(source?.kind ?? 0) || cacheOnlyImage((view.views[id] as? SceneImageView)?.loadedKind ?? 0)
}
"#,
        );
    }
    if hooks.images {
        out.push_str(include_str!("../../../row-raster/RowRasterImages.swift"));
        out.push_str(
            "func coordinateImageDecodedBudget(_ view: SessionView, limitBytes: Int) { view.imageLoader.setDecodedLimit(limitBytes) }\n\
             func trimImageDecodedCache(_ view: SessionView, to targetBytes: Int) { view.imageLoader.trimDecodedCache(to: targetBytes) }\n\
             func rowRasterCachedAsset(_ view: SessionView, _ asset: RowRasterPendingAsset) -> (CGImage, CGSize)? {\n\
             \x20 let loaded: LoadedImage?\n\
             \x20 let (name, pixels, fit, scale) = (asset.name, asset.pixels, asset.fit, asset.scale)\n\
             \x20 if asset.kind == 1 {\n\
             \x20   loaded = view.imageLoader.cachedAssetLoaded(named: name, pixels: pixels, fit: fit)\n\
             \x20 } else if let url = URL(string: name) {\n\
             \x20   loaded = view.imageLoader.cachedRemoteLoaded(url: url, pixels: pixels, fit: fit, scale: scale)\n\
             \x20 } else { return nil }\n\
             \x20 guard let loaded, let cg = loaded.image.cgImage else { return nil }\n\
             \x20 return (cg, loaded.natural)\n\
             }\n\
             func rowRasterReportNaturalSize(_ view: SessionView, _ asset: RowRasterPendingAsset, _ natural: CGSize) {\n\
             \x20 view.reportNaturalImageSize(id: asset.nodeId, generation: asset.nodeGeneration, kind: asset.kind, source: asset.name, size: natural)\n\
             }\n\
             func rowRasterReportFailure(_ view: SessionView, _ asset: RowRasterPendingAsset, _ error: Error) {\n\
             \x20 view.reportImageFailure(id: asset.nodeId, generation: asset.nodeGeneration, kind: asset.kind, source: asset.name)\n\
             \x20 NSLog(\"Exact refused image: %@; check the source and response\", error.localizedDescription)\n\
             }\n\
             func rowRasterBackedOff(_ view: SessionView, _ asset: RowRasterPendingAsset) -> Bool {\n\
             \x20 guard asset.kind == 0, let url = URL(string: asset.name) else { return false }\n\
             \x20 return view.imageLoader.failureBackoff.remainingSeconds(for: url, now: ProcessInfo.processInfo.systemUptime) != nil\n\
             }\n\
             func rowRasterPendingAsset(_ view: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ generation: UInt32, _ rect: CGRect, _ scale: CGFloat) -> RowRasterPendingAsset? {\n\
             \x20 guard let src: ExactSceneImageSource = snapshot.row(id, .imagesource), src.kind == 0 || src.kind == 1 else { return nil }\n\
             \x20 let style: ExactSceneImageStyle? = snapshot.row(id, .imagestyle)\n",
        );
        // A flat tile cannot follow the safe area or keep the live photo under a bar.
        out.when(
            hooks.image_edges,
            "  guard (style?.extend ?? 0) == 0 else { return nil }\n",
        );
        out.push_str(
            "  guard (style?.tint ?? 0) == 0 else { return nil }\n\
             \x20 let fit = style?.fit ?? 0\n\
             \x20 guard fit <= 3 else { return nil }\n\
             \x20 guard rect.width > 0, rect.height > 0 else { return nil }\n\
             \x20 let name = stringBytes { exact_images_snapshot_source(snapshot.raw, id, $0) }\n\
             \x20 guard !name.isEmpty else { return nil }\n\
             \x20 if src.kind == 0 {\n\
             \x20   guard let url = URL(string: name), let scheme = url.scheme?.lowercased(), scheme == \"http\" || scheme == \"https\" else { return nil }\n\
             \x20 }\n\
             \x20 let pixels = CGSize(width: max(1, ceil(rect.width * scale)), height: max(1, ceil(rect.height * scale)))\n\
             \x20 let mode: RowRasterImageContentMode = fit == 2 ? .aspectFit : (fit == 3 ? .aspectFill : .fill)\n\
             \x20 let paint: ExactScenePaint? = snapshot.row(id, .paint)\n\
             \x20 let r = paint.map { CGFloat(max(0, $0.top_left_x)) } ?? 0\n\
             \x20 return RowRasterPendingAsset(nodeId: id, nodeGeneration: generation, kind: src.kind, name: name, pixels: pixels, fit: fit, scale: scale, mode: mode, cornerRadius: r)\n\
             }\n\
             func rowRasterWarmAsset(_ view: SessionView, _ asset: RowRasterPendingAsset, onScreen: Bool, _ done: @escaping (RowRasterReply) -> Void) -> (NSString, UUID)? {\n\
             \x20 let priority: ImagePriority = onScreen ? .visible : .lookahead\n\
             \x20 let finish: (Result<LoadedImage, Error>) -> Void = { result in\n\
             \x20   done(result.map { ($0.image.cgImage, $0.natural) })\n\
             \x20 }\n\
             \x20 if asset.kind == 0, let url = URL(string: asset.name) {\n\
             \x20   return view.imageLoader.loadRemoteForRaster(url, pixels: asset.pixels, fit: asset.fit, scale: asset.scale, priority: priority, done: finish)\n\
             \x20 }\n\
             \x20 return view.imageLoader.loadAsset(asset.name, pixels: asset.pixels, fit: asset.fit, priority: priority, done: finish)\n\
             }\n\
             func rowRasterUpdateAssetPriority(_ view: SessionView, _ key: NSString, _ ticket: UUID, onScreen: Bool) {\n\
             \x20 view.imageLoader.updateRemotePriorityForRaster(key, ticket, to: onScreen ? .visible : .lookahead)\n\
             }\n\
             func rowRasterCancelAsset(_ view: SessionView, _ key: NSString, _ ticket: UUID) {\n\
             \x20 if view.imageLoader.cancelRemoteForRaster(key, ticket) { return }\n\
             \x20 view.imageLoader.cancelAsset(key, ticket)\n\
             }\n",
        );
    }
}

impl super::LayoutPan {
    pub(in crate::build) fn companions(self, sources: &mut Vec<PathBuf>) {
        sources.swift(self.axis, "transform/AxisLayoutPan");
        sources.swift(self.disabled_boundary, "transform/DisabledPan");
        sources.swift(self.selection, "transform/PanSelection");
    }
}

impl SwiftHooks {
    pub(in crate::build) fn select_row_cull(
        &mut self,
        manifest: &serde_json::Value,
        scroll: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.cull_rows = scroll && manifest["apple"]["cullRows"] == true;
        sources.swift(self.cull_rows, "row-cull/RowCull");
    }

    pub(super) fn emit_row_cull(&self, out: &mut String) {
        if self.cull_rows {
            out.push_str(include_str!("../../../row-cull/Hooks.swift"));
            out.push_str(if self.development {
                "let rowCullDevelopment = true\n"
            } else {
                "let rowCullDevelopment = false\n"
            });
        }
    }

    pub(in crate::build) fn gesture_companions(
        &self,
        plan: &exact_plan::Plan,
        reloadable: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        return_if!(!self.gestures);
        sources.swift(true, "motion/GestureEvents");
        sources.swift(
            true,
            if reloadable || exact_core_plan::pinches(plan) {
                "motion/PinchFrames"
            } else {
                "motion/NoPinchFrames"
            },
        );
        if reloadable || exact_apple_stamp::gesture::needs_reorder(plan) {
            sources.group("motion", &["AppleReorder", "ReorderGesture"]);
            sources.swift(!self.transform, "transform/PanDirections");
            sources.swift(
                reloadable || exact_core_plan::lists::uses_tile_reorder(plan),
                "motion/ReorderTiles",
            );
            let group = reloadable || exact_core_plan::lists::lifts_selections(plan);
            sources.swift(group, "motion/ReorderSelection");
        } else {
            sources.swift(true, "motion/NoReorder");
        }
    }

    /// Select the bridges and their Swift hosts together (LLP 1238.000 D4).
    pub(crate) fn attach_optional_bridges(
        &mut self,
        app_dir: &Path,
        simulator: bool,
        plan: &exact_plan::Plan,
        reloadable: bool,
        header: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        if let Some(pan) = self.layout_pan {
            sources.swift(true, "transform/LayoutPan");
            sources.swift(self.native_views, "transform/TouchOwner");
            pan.companions(sources);
        }
        let (worker, queries) = self.worker_links();
        header.when(self.ibex_carrier, IBEX_CARRIER_C_HEADER);
        header.when(
            worker,
            if self.local_collection {
                ORIGIN_WORKER_HEADER
            } else {
                APP_WORKER_HEADER
            },
        );
        header.when(worker && self.app_code, super::super::app_code::HEADER);
        header.when(
            self.account_view && self.app_code,
            super::super::app_code::ACCOUNT_HEADER,
        );
        sources.swift(worker, "native-views/AppWorker");
        sources.swift(queries, "queries/Queries");
        sources.swift(self.ibex_carrier, "swift/IbexCarrier");
        header.when(self.secret_unlocks, "const void *exact_secret_begin(const void *, const uint8_t *, size_t, bool, const void **);\n\
            bool exact_secret_set(const void *, const uint8_t *, size_t, bool, const void *, void (*)(const void *), const void **);\n");
        sources.swift(self.secret_unlocks, "native-views/SecretUnlocks");
        let ibex_http = self.ibex_http();
        let library_http = self.app_http && self.app_code;
        let library_transfers = library_http && self.app_services.transfers;
        let library_sockets = self.app_services.sockets && self.app_code;
        let library_services = !self.account_view && self.app_code && self.app_services.any();
        let library_streams =
            (worker || self.account_view) && self.app_code && self.app_services.streams;
        header.when(ibex_http, super::super::APP_HTTP_HEADER);
        sources.swift(ibex_http, "native-views/HttpSender");
        header.when(library_http, super::super::LIBRARY_HTTP_HEADER);
        header.when(
            library_transfers,
            super::super::LIBRARY_TRANSFER_WAKE_HEADER,
        );
        header.when(
            self.account_view && library_http,
            super::super::app_code::ACCOUNT_HTTP_HEADER,
        );
        sources.swift(library_http, "native-views/LibraryHttp");
        sources.swift(library_http && !self.account_view, "transport/RequestProof");
        sources.swift(library_transfers, "native-views/LibraryHttpTransfers");
        header.when(library_sockets, super::super::LIBRARY_SOCKETS_HEADER);
        sources.swift(library_sockets, "native-views/LibrarySockets");
        header.when(library_services, super::super::LIBRARY_SERVICES_HEADER);
        sources.swift(library_services, "native-views/LibraryServices");
        header.when(
            library_streams && worker,
            super::super::library_streams_header(self.local_collection),
        );
        header.when(
            library_streams && self.account_view,
            super::super::app_code::ACCOUNT_STREAM_HEADER,
        );
        sources.swift(library_streams, "native-views/StreamFramePacer");
        sources.swift(library_streams && worker, "native-views/WorkerStreamFrames");
        sources.swift(
            library_streams && self.account_view,
            "account-origin/swift/AccountStreamFrames",
        );
        header.when(self.app_upload, super::super::APP_UPLOAD_HEADER);
        sources.swift(self.app_upload, "native-views/HttpUpload");
        header.when(self.app_download, super::super::APP_DOWNLOAD_HEADER);
        sources.swift(self.app_download, "native-views/HttpDownload");
        header.when(self.app_socket, super::super::APP_SOCKET_HEADER);
        sources.swift(self.app_socket, "streams/ActorSocket");
        header.when(self.gestures, super::GESTURE_BRIDGE_C_HEADER);
        self.gesture_companions(plan, reloadable, sources);
        sources.swift(self.gestures, "swift/GestureBridge");
        // Raster rows dispatch a node id without the touch that ended on the button, and hold no
        // view that could fly to another page.
        self.row_raster = self.row_recycle
            && !self.press_detail
            && !exact_core_plan::shared_elements(plan)
            && !exact_core_plan::lists::uses_selection(plan)
            && !exact_core_plan::lists::uses_pins(plan)
            && enabled(
                app_dir,
                "EXACT_APPLE_ROW_RASTER",
                "/apple/rowRaster",
                !self.development && !simulator,
            );
        if self.row_raster {
            let root = crate::root();
            sources.extend([
                root.join("apple/row-raster/RowRasterShelf.swift"),
                root.join("apple/row-raster/RowRasterPainter.swift"),
                root.join("apple/row-raster/RasterRowHostView.swift"),
                root.join("apple/row-raster/RowRasterHost.swift"),
            ]);
        }
    }
}

/// Emit `Links.swift` for a list app with or without off-main row raster (`LLP 1238.000` D4).
pub fn emit_row_raster_list_links(row_raster: bool, appearance: bool) -> String {
    let mut out = super::launch_hooks(false, false, false, false, false);
    out += "func appLinks(_ openAtCreation: Bool) -> UnsafeMutableRawPointer? { nil }\n";
    out += "func installAppInputs(_ session: UnsafeMutableRawPointer) -> Bool { true }\n";
    out += &super::create_app_session("exact_session_create", "measureText", false);
    let mut hooks = SwiftHooks {
        row_recycle: true,
        row_raster,
        appearance,
        scroll: true,
        ..Default::default()
    };
    hooks.select_menus(&mut out, &mut Vec::new(), false, false, false);
    hooks.emit(&mut out);
    out += include_str!("../../../accessibility/FlatAccessibility.swift");
    out += include_str!("../../../list-placement/ReadingPosition.swift");
    out += include_str!("../../../scroll/ScrollExtents.swift");
    out
}

#[cfg(test)]
#[path = "row_raster_tests.rs"]
mod tests;
